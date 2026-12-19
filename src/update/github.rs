use anyhow::{Result, anyhow, bail, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsStr,
    io::Read,
    num::NonZeroU64,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const ASSET: &str = "TokTock-Windows-x64.zip";
const REPO: &str = "HirotakaOKA/TokTock";
const MAX_JSON: u64 = 2 * 1024 * 1024;
const MAX_ZIP: u64 = 32 * 1024 * 1024;
const INVALID: &str = "GitHub のリリース情報を確認できません。更新を中止しました。";

#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub asset_id: u64,
    pub size: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
struct Metadata {
    id: NonZeroU64,
    tag_name: String,
    draft: bool,
    prerelease: bool,
    url: String,
    html_url: String,
    assets_url: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: NonZeroU64,
    name: String,
    state: String,
    url: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn valid_digest(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn latest_with(run: impl FnOnce(Request, u64) -> Result<Vec<u8>>) -> Result<Release> {
    let bytes = run(Request::Latest, MAX_JSON)?;
    let metadata: Metadata = serde_json::from_slice(&bytes).map_err(|_| anyhow!(INVALID))?;
    let tag = &metadata.tag_name;
    let version = tag
        .strip_prefix('v')
        .and_then(|v| Version::parse(v).ok())
        .ok_or_else(|| anyhow!(INVALID))?;
    ensure!(
        !metadata.draft
            && !metadata.prerelease
            && version.pre.is_empty()
            && version.build.is_empty()
            && *tag == format!("v{version}"),
        INVALID
    );
    let api = format!("https://api.github.com/repos/{REPO}/releases");
    let web = format!("https://github.com/{REPO}/releases");
    ensure!(
        metadata.url == format!("{api}/{}", metadata.id)
            && metadata.assets_url == format!("{}/assets", metadata.url)
            && metadata.html_url == format!("{web}/tag/{tag}"),
        INVALID
    );
    let asset = metadata
        .assets
        .iter()
        .find(|a| a.name == ASSET)
        .ok_or_else(|| anyhow!(INVALID))?;
    ensure!(
        metadata
            .assets
            .iter()
            .filter(|a| a.id == asset.id || a.name.eq_ignore_ascii_case(ASSET))
            .count()
            == 1
            && asset.state == "uploaded"
            && (1..=MAX_ZIP).contains(&asset.size)
            && asset.url == format!("{api}/assets/{}", asset.id)
            && asset.browser_download_url == format!("{web}/download/{tag}/{ASSET}"),
        INVALID
    );
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|v| v.strip_prefix("sha256:"))
        .filter(|v| valid_digest(v))
        .ok_or_else(|| anyhow!("GitHub の配布ファイルに有効な SHA-256 がありません。"))?;
    Ok(Release {
        version,
        asset_id: asset.id.get(),
        size: asset.size,
        sha256: sha256.to_owned(),
    })
}

pub(super) fn sha256(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn download_with(
    release: &Release,
    run: impl FnOnce(Request, u64) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    ensure!(
        release.asset_id != 0
            && (1..=MAX_ZIP).contains(&release.size)
            && valid_digest(&release.sha256),
        INVALID
    );
    let bytes = run(Request::Asset(release.asset_id), release.size)?;
    ensure!(
        bytes.len() as u64 == release.size && sha256(&bytes) == release.sha256,
        "配布ファイルのサイズまたは SHA-256 が一致しません。更新を中止しました。"
    );
    Ok(bytes)
}

enum Request {
    Latest,
    Asset(u64),
}

impl Request {
    fn command(self, executable: &Path) -> Command {
        let (accept, resource) = match self {
            Self::Latest => ("Accept: application/vnd.github+json", "latest".to_string()),
            Self::Asset(id) => ("Accept: application/octet-stream", format!("assets/{id}")),
        };
        let mut cmd = Command::new(executable);
        cmd.args([
            "api",
            "--hostname",
            "github.com",
            "--method",
            "GET",
            "-H",
            accept,
        ])
        .arg(format!("repos/{REPO}/releases/{resource}"));
        // Only gh's existing login may authorize a download. Never inherit tokens or log roots.
        cmd.env_clear();
        for key in [
            "SystemRoot",
            "WINDIR",
            "SystemDrive",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "HOME",
            "GH_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .env("GIT_TERMINAL_PROMPT", "0");
        cmd
    }
}

pub fn latest() -> Result<Release> {
    latest_with(gh)
}

pub fn download(release: &Release) -> Result<Vec<u8>> {
    download_with(release, gh)
}

const GH_EXE: &str = if cfg!(windows) { "gh.exe" } else { "gh" };
const MISSING: &str =
    "GitHub CLI を起動できません。gh のインストール先と PATH を確認してください。";
const FAILED: &str =
    "GitHub から取得できません。gh のログイン状態とリポジトリの閲覧権限を確認してください。";
const TIMEOUT: &str = "GitHub からの取得がタイムアウトしました。";

fn resolve_gh(path: &OsStr, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().ok()?;
    let in_cwd = |path: &Path| {
        path == cwd || (cfg!(windows) && path.as_os_str().eq_ignore_ascii_case(cwd.as_os_str()))
    };
    env::split_paths(path).find_map(|dir| {
        if !dir.is_absolute() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            if !matches!(dir.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
                return None;
            }
        }
        let dir = dir.canonicalize().ok()?;
        if in_cwd(&dir) {
            return None;
        }
        let exe = dir.join(GH_EXE).canonicalize().ok()?;
        if in_cwd(exe.parent()?) || !exe.is_file() {
            return None;
        }
        #[cfg(windows)]
        if !exe.extension()?.eq_ignore_ascii_case(OsStr::new("exe")) {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if exe.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        Some(exe)
    })
}

fn gh(request: Request, limit: u64) -> Result<Vec<u8>> {
    let path = env::var_os("PATH").ok_or_else(|| anyhow!(MISSING))?;
    let cwd = env::current_dir().map_err(|_| anyhow!(MISSING))?;
    let exe = resolve_gh(&path, &cwd).ok_or_else(|| anyhow!(MISSING))?;
    let mut cmd = request.command(&exe);
    cmd.current_dir(exe.parent().ok_or_else(|| anyhow!(MISSING))?);
    bounded_output(cmd, limit, Duration::from_secs(60))
}

fn bounded_output(mut cmd: Command, limit: u64, timeout: Duration) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| anyhow!(MISSING))?;
    let result = (|| {
        let stdout = child.stdout.take().ok_or_else(|| anyhow!(FAILED))?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let mut bytes = Vec::with_capacity(limit as usize + 1);
                let output = stdout
                    .take(limit + 1)
                    .read_to_end(&mut bytes)
                    .map(|_| bytes);
                let _ = tx.send(output);
            })
            .map_err(|_| anyhow!(FAILED))?;
        let bytes = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(bytes)) => bytes,
            Err(mpsc::RecvTimeoutError::Timeout) => bail!(TIMEOUT),
            _ => bail!(FAILED),
        };
        ensure!(
            bytes.len() as u64 <= limit,
            "GitHub の応答がサイズの上限を超えています。"
        );
        loop {
            ensure!(Instant::now() < deadline, TIMEOUT);
            if let Some(status) = child.try_wait().map_err(|_| anyhow!(FAILED))? {
                ensure!(status.success(), FAILED);
                return Ok(bytes);
            }
            thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const LATEST: &str = "repos/HirotakaOKA/TokTock/releases/latest";
    const ASSET_PATH: &str = "repos/HirotakaOKA/TokTock/releases/assets/97";

    fn metadata() -> Value {
        json!({
            "id": 12, "tag_name": "v1.2.3", "draft": false, "prerelease": false,
            "url": "https://api.github.com/repos/HirotakaOKA/TokTock/releases/12",
            "assets_url": "https://api.github.com/repos/HirotakaOKA/TokTock/releases/12/assets",
            "html_url": "https://github.com/HirotakaOKA/TokTock/releases/tag/v1.2.3",
            "assets": [{
                "name": "TokTock-Windows-x64.zip", "id": 97, "state": "uploaded",
                "size": 3, "digest": format!("sha256:{HASH}"),
                "url": "https://api.github.com/repos/HirotakaOKA/TokTock/releases/assets/97",
                "browser_download_url": "https://github.com/HirotakaOKA/TokTock/releases/download/v1.2.3/TokTock-Windows-x64.zip"
            }]
        })
    }

    fn check_request(request: Request, accept: &str, endpoint: &str) {
        let cmd = request.command(Path::new("mock"));
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                "api",
                "--hostname",
                "github.com",
                "--method",
                "GET",
                "-H",
                accept,
                endpoint
            ]
        );
        let vars = cmd.get_envs().collect::<std::collections::HashMap<_, _>>();
        for key in [
            "GH_HOST",
            "GH_DEBUG",
            "GH_LOG_LEVEL",
            "GH_HTTP_UNIX_SOCKET",
            "GH_FORCE_TTY",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
        ] {
            assert!(!vars.contains_key(std::ffi::OsStr::new(key)));
        }
        for key in [
            "GH_PROMPT_DISABLED",
            "GH_NO_UPDATE_NOTIFIER",
            "GH_NO_EXTENSION_UPDATE_NOTIFIER",
        ] {
            assert_eq!(
                vars.get(std::ffi::OsStr::new(key)),
                Some(&Some(std::ffi::OsStr::new("1")))
            );
        }
    }

    fn mock_latest(data: &Value) -> Result<Release> {
        latest_with(|request, max| {
            check_request(request, "Accept: application/vnd.github+json", LATEST);
            assert_eq!(max, 2 * 1024 * 1024);
            Ok(data.to_string().into_bytes())
        })
    }

    #[test]
    fn download_uses_only_the_release_asset_id_and_verified_bytes() {
        let mut data = metadata();
        let mut notes = data["assets"][0].clone();
        notes["name"] = json!("notes.txt");
        notes["id"] = json!(99);
        notes["digest"] = Value::Null;
        data["assets"].as_array_mut().unwrap().insert(0, notes);
        let release = mock_latest(&data).unwrap();
        assert_eq!(release.version, Version::new(1, 2, 3));
        assert_eq!(release.sha256, HASH);
        assert_eq!(release.asset_id, 97);
        assert_eq!(release.size, 3);
        let bytes = download_with(&release, |request, max| {
            check_request(request, "Accept: application/octet-stream", ASSET_PATH);
            assert_eq!(max, 3);
            Ok(b"abc".to_vec())
        })
        .unwrap();
        assert_eq!(bytes, b"abc");
    }

    #[test]
    fn reject_malformed_or_misdirected_releases_without_echoing_the_response() {
        for (path, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            ("/id", json!(0)),
            ("/id", json!(11)),
            ("/id", json!("12")),
            (
                "/url",
                json!("https://api.github.com/repos/elsewhere/TokTock/releases/12"),
            ),
            (
                "/assets_url",
                json!("https://api.github.com/repos/HirotakaOKA/TokTock/releases/11/assets"),
            ),
            (
                "/html_url",
                json!("https://github.com/HirotakaOKA/TokTock/releases/tag/v0.2.3"),
            ),
            ("/assets", json!([])),
            ("/assets/0/id", json!(0)),
            ("/assets/0/id", json!(-1)),
            ("/assets/0/id", json!(98)),
            ("/assets/0/name", json!("TokTock-Windows-x64.zip.exe")),
            ("/assets/0/state", json!("new")),
            ("/assets/0/size", json!(0)),
            ("/assets/0/size", json!(33554433)),
            (
                "/assets/0/url",
                json!("https://example.invalid/repos/HirotakaOKA/TokTock/releases/assets/97"),
            ),
            (
                "/assets/0/browser_download_url",
                json!("https://github.com/HirotakaOKA/TokTock/releases/download/v1.2.3/other.zip"),
            ),
            ("/assets/0/digest", Value::Null),
            ("/assets/0/digest", json!(format!("sha1:{HASH}"))),
            (
                "/assets/0/digest",
                json!(format!("sha256:{}", "g".repeat(64))),
            ),
            ("/assets/0/digest", json!("sha256:private-marker")),
            ("/assets/0/digest", json!(format!("sha256:{HASH}0"))),
        ] {
            let mut data = metadata();
            *data.pointer_mut(path).unwrap() = value;
            let err = mock_latest(&data).expect_err(path);
            assert!(!format!("{err:#}").contains("private-marker"));
        }
        let mut data = metadata();
        data["assets"][0].as_object_mut().unwrap().remove("digest");
        assert!(mock_latest(&data).is_err());
        let err = latest_with(|_, _| Ok(b"private-marker".to_vec())).unwrap_err();
        assert!(!format!("{err:#}").contains("private-marker"));
    }

    #[test]
    fn accept_exact_size_limits_but_reject_duplicate_metadata_fields() {
        for size in [1, 33_554_432] {
            let mut data = metadata();
            data["assets"][0]["size"] = json!(size);
            assert_eq!(mock_latest(&data).unwrap().size, size);
        }
        let duplicate = metadata().to_string().replacen('{', r#"{"id":12,"#, 1);
        assert!(latest_with(|_, _| Ok(duplicate.into_bytes())).is_err());
    }

    #[test]
    fn only_canonical_stable_tags_are_accepted_even_if_urls_agree() {
        for tag in [
            "1.2.3",
            "v01.2.3",
            "v1.2",
            "v1.2.3-rc.1",
            "v1.2.3+build",
            "v1.2.3/extra",
        ] {
            let data =
                serde_json::from_str(&metadata().to_string().replace("v1.2.3", tag)).unwrap();
            assert!(mock_latest(&data).is_err(), "{tag}");
        }
    }

    #[test]
    fn refuse_ambiguous_assets() {
        for (name, id) in [
            (ASSET, 98),
            ("toktock-windows-x64.zip", 98),
            ("notes.txt", 97),
        ] {
            let mut data = metadata();
            let mut duplicate = data["assets"][0].clone();
            duplicate["name"] = json!(name);
            duplicate["id"] = json!(id);
            data["assets"].as_array_mut().unwrap().push(duplicate);
            assert!(mock_latest(&data).is_err());
        }
    }

    #[test]
    fn never_return_partial_oversized_or_corrupt_downloads() {
        let r = mock_latest(&metadata()).unwrap();
        for body in ["", "ab", "abcd", "abd"] {
            assert!(download_with(&r, |_, _| Ok(body.as_bytes().to_vec())).is_err());
        }
        assert!(download_with(&r, |_, _| anyhow::bail!("offline")).is_err());
        for bad in [
            Release {
                size: 33_554_433,
                ..r.clone()
            },
            Release {
                asset_id: 0,
                ..r.clone()
            },
            Release {
                size: 0,
                ..r.clone()
            },
            Release {
                sha256: String::new(),
                ..r
            },
        ] {
            assert!(download_with(&bad, |_, _| panic!("unexpected download")).is_err());
        }
    }

    #[test]
    fn ignore_relative_and_current_path_entries_and_links_back_to_cwd() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("cwd");
        let safe = root.path().join("bin");
        let alias = root.path().join("alias");
        for dir in [&cwd, &safe, &alias] {
            std::fs::create_dir(dir).unwrap();
        }
        for dir in [&cwd, &safe] {
            let target = dir.join(GH_EXE);
            std::fs::write(&target, b"mock").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(cwd.join(GH_EXE), alias.join(GH_EXE)).unwrap();
        let paths = env::join_paths([Path::new("."), Path::new("bin"), &cwd, &alias]).unwrap();
        assert!(resolve_gh(&paths, &cwd).is_none());
        let paths = env::join_paths([&cwd, &alias, &safe]).unwrap();
        assert_eq!(
            resolve_gh(&paths, &cwd),
            Some(safe.join(GH_EXE).canonicalize().unwrap())
        );
    }

    #[test]
    fn bounded_child_rejects_timeout_oversize_and_nonzero_exit() {
        if env::args_os().any(|arg| arg == "--skip=pending-release") {
            thread::sleep(Duration::from_secs(10));
            return;
        }
        let child = |args: &[&str]| {
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.args(args);
            cmd
        };
        let timeout = Duration::from_secs(5);
        let output = bounded_output(child(&["--list"]), MAX_JSON, timeout).unwrap();
        let size = output.len() as u64;
        assert_eq!(
            bounded_output(child(&["--list"]), size, timeout).unwrap(),
            output
        );
        assert!(bounded_output(child(&["--list"]), size - 1, timeout).is_err());
        let err = bounded_output(child(&["--private-marker"]), MAX_JSON, timeout).unwrap_err();
        assert_eq!(err.to_string(), FAILED);
        assert!(!format!("{err:#}").contains("private-marker"));
        let pending = child(&[
            "--exact",
            "update::github::tests::bounded_child_rejects_timeout_oversize_and_nonzero_exit",
            "--skip=pending-release",
        ]);
        let err = bounded_output(pending, MAX_JSON, Duration::from_millis(150)).unwrap_err();
        assert_eq!(err.to_string(), TIMEOUT);
    }
}
