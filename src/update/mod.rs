mod github;
mod install;
mod package;

use crate::config::Home;
use anyhow::{Context, Result, ensure};
use github::Release;
use semver::Version;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, clap::Subcommand)]
pub enum Action {
    /// GitHub の最新安定版を確認（通信あり）
    Check,
    /// 新しい安定版を検証して保存（通信あり）
    Fetch,
    /// 保存済みの ZIP を GitHub と再照合して入れ替え（通信あり）
    Apply,
    /// 保管した前の実行ファイルを復元
    Rollback,
    /// この版の配布 ZIP と指定した SHA-256 をオフラインで検査
    Verify {
        zip: PathBuf,
        #[arg(long)]
        sha256: String,
    },
}

fn installed() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version")
}

fn staged(home: &Home) -> Result<PathBuf> {
    home.local(Path::new(&format!("updates/{}", github::ASSET)))
}

fn image(zip: &[u8], release: &Release) -> Result<Vec<u8>> {
    ensure!(
        release.version > installed(),
        "現在より新しい版が必要です。"
    );
    ensure!(
        zip.len() as u64 == release.size,
        "配布サイズと一致しません。"
    );
    package::verify(zip, &release.version, &release.sha256)
}

fn fetch(
    home: &Home,
    release: &Release,
    download: impl FnOnce(&Release) -> Result<Vec<u8>>,
) -> Result<()> {
    let path = staged(home)?;
    if let Ok(bytes) = install::read(&path, package::ZIP_LIMIT)
        && image(&bytes, release).is_ok()
    {
        return Ok(());
    }
    let zip = download(release)?;
    image(&zip, release)?;
    install::publish(&path, &zip)
}

pub fn run(home: &Home, action: Action) -> Result<String> {
    match action {
        Action::Verify { zip, sha256 } => {
            let bytes = install::read(&zip, package::ZIP_LIMIT)?;
            package::verify(&bytes, &installed(), &sha256.to_ascii_lowercase())?;
            Ok(format!(
                "TokTock {} Windows x64   SHA-256 一致",
                installed()
            ))
        }
        Action::Rollback => {
            install::require_portable_windows(home)?;
            let _lock = home.lock("updates/update.lock")?;
            install::swap(home, &install::previous(home)?, false)?;
            Ok("前の版を復元しました。次回の起動から使えます。".into())
        }
        Action::Check | Action::Fetch | Action::Apply => {
            if matches!(action, Action::Apply) {
                install::require_portable_windows(home)?;
            }
            let release = github::latest()?;
            if release.version <= installed() {
                return Ok(format!("更新はありません。使用中 v{}", installed()));
            }
            if matches!(action, Action::Check) {
                return Ok(format!(
                    "v{} が利用できます。toktock update fetch で取得できます。",
                    release.version
                ));
            }
            let _lock = home.lock("updates/update.lock")?;
            if matches!(action, Action::Fetch) {
                fetch(home, &release, github::download)?;
                return Ok(format!(
                    "v{} を取得しました。toktock update apply で適用できます。",
                    release.version
                ));
            }
            let bytes = install::read(&staged(home)?, package::ZIP_LIMIT)
                .context("先に toktock update fetch で更新を取得してください。")?;
            let verified = image(&bytes, &release)?;
            install::swap(home, &verified, true)?;
            Ok(format!(
                "v{} を適用しました。次回の起動から使えます。",
                release.version
            ))
        }
    }
}

#[derive(Default)]
pub struct Automatic {
    request: Option<Receiver<String>>,
    next: Option<Instant>,
}

impl Automatic {
    pub fn poll(&mut self, home: &Home, on: bool) -> Option<String> {
        if let Some(rx) = &self.request {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                result => {
                    self.request = None;
                    if on {
                        return Some(
                            result.unwrap_or_else(|_| "更新を確認できませんでした。".into()),
                        );
                    }
                }
            }
        }
        if !on {
            self.next = None;
            return None;
        }
        let now = Instant::now();
        if self.next.is_some_and(|next| now < next) {
            return None;
        }
        self.next = Some(now + Duration::from_secs(24 * 60 * 60));
        let home = home.clone();
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        let _ = thread::Builder::new().name("update".into()).spawn(move || {
            let result = run(&home, Action::Fetch).unwrap_or_else(|e| e.to_string());
            let _ = tx.send(result);
        });
        Some("GitHub で更新を確認しています。".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use package::{digest, sample_image, sample_zip};
    #[test]
    fn verified_staging_is_reused_and_failed_download_preserves_it() {
        let dir = tempfile::tempdir().unwrap();
        let h = Home::at(dir.path().into()).unwrap();
        let _lock = h.lock("updates/update.lock").unwrap();
        let exe = sample_image(2);
        let bytes = sample_zip("toktock.exe", &exe, &exe);
        let mut release = Release {
            version: Version::new(0, 2, 0),
            asset_id: 100,
            size: bytes.len() as u64,
            sha256: digest(&bytes),
        };
        fetch(&h, &release, |_| Ok(bytes.clone())).unwrap();
        fetch(&h, &release, |_| panic!("already staged")).unwrap();
        assert_eq!(image(&bytes, &release).unwrap(), exe);
        release.sha256 = "a".repeat(64);
        assert!(fetch(&h, &release, |_| Ok(bytes.clone())).is_err());
        assert_eq!(std::fs::read(staged(&h).unwrap()).unwrap(), bytes);
        assert!(!h.config_path().exists());
        assert!(!h.root().join("data").exists());
        release.version = Version::new(0, 0, 1);
        release.sha256 = digest(&bytes);
        assert!(image(&bytes, &release).is_err());
    }
    #[test]
    fn automatic_checks_require_consent() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().into()).unwrap();
        let mut task = Automatic::default();
        for _ in 0..10 {
            assert!(
                task.poll(&home, home.read().unwrap().update.auto_download)
                    .is_none()
            );
        }
        assert!(task.request.is_none() && task.next.is_none());
        assert_eq!(std::fs::read_dir(home.root()).unwrap().count(), 0);
    }
}
