pub(super) use super::github::sha256 as digest;
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub(super) const ZIP_LIMIT: u64 = 32 * 1024 * 1024;
pub(super) const EXE_LIMIT: u64 = 48 * 1024 * 1024;
const PREFIX: &str = "TokTock-Windows-x64/";
const INVALID: &str = "Invalid release package. Update canceled.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    product: String,
    target: String,
    version: String,
    exe_sha256: String,
}

pub(super) fn windows_x64(bytes: &[u8]) -> bool {
    if !(1024..=EXE_LIMIT).contains(&(bytes.len() as u64)) || !bytes.starts_with(b"MZ") {
        return false;
    }
    let offset = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
    let Some(header) = bytes.get(offset..) else {
        return false;
    };
    if offset < 64 || header.len() < 136 || !header.starts_with(b"PE\0\0\x64\x86") {
        return false;
    }
    let word = |pos: usize| u16::from_le_bytes([header[pos], header[pos + 1]]);
    let sections = word(6);
    let size = word(20) as usize;
    let flags = word(22);
    (1..=96).contains(&sections)
        && size >= 112
        && 24 + size + 40 * sections as usize <= header.len()
        && flags & 0x2002 == 2
        && word(24) == 0x20b
        && word(24 + 68) == 3
}

pub(super) fn verify(bytes: &[u8], version: &Version, sha256: &str) -> Result<Vec<u8>> {
    ensure!(
        (1..=ZIP_LIMIT).contains(&(bytes.len() as u64)) && digest(bytes) == sha256,
        "ZIP SHA-256 mismatch. Update canceled."
    );
    let mut archive = ZipArchive::new(Cursor::new(bytes)).context(INVALID)?;
    ensure!(
        (2..=20).contains(&archive.len())
            && !archive.has_duplicate_names()
            && !archive.has_overlapping_files().context(INVALID)?,
        INVALID
    );
    let mut manifest = None;
    let mut image = None;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).context(INVALID)?;
        ensure!(
            entry.is_file()
                && !entry.encrypted()
                && !entry.is_symlink()
                && entry.enclosed_name().is_some(),
            INVALID
        );
        let name = std::str::from_utf8(entry.name_raw()).context(INVALID)?;
        ensure!(entry.name().context(INVALID)? == name, INVALID);
        let relative = name.strip_prefix(PREFIX).context(INVALID)?;
        let max = match relative {
            "toktock.exe" => EXE_LIMIT,
            "manifest.json" => 4096,
            "THIRD_PARTY_NOTICES.txt" => 8 * 1024 * 1024,
            "README.md"
            | "documentation.md"
            | "docs/MCP_CONTRACT.md"
            | "docs/UPDATES.md"
            | "docs/LOG_FORMAT_RESEARCH.md"
            | "docs/DESIGN_SYSTEM.md"
            | "docs/ARCHITECTURE.md"
            | "docs/ACCEPTANCE.md"
            | "docs/PERFORMANCE.md" => 512 * 1024,
            _ => anyhow::bail!(INVALID),
        };
        let size = entry.size();
        ensure!((1..=max).contains(&size), INVALID);
        let exe = relative == "toktock.exe";
        let metadata = relative == "manifest.json";
        let mut body = Vec::new();
        entry
            .take(size + 1)
            .read_to_end(&mut body)
            .context(INVALID)?;
        ensure!(body.len() as u64 == size, INVALID);
        if exe {
            image = Some(body)
        } else if metadata {
            manifest = Some(serde_json::from_slice::<Manifest>(&body).context(INVALID)?)
        }
    }
    let m = manifest.context(INVALID)?;
    let exe = image.context(INVALID)?;
    ensure!(
        m.schema_version == 1
            && m.product == "TokTock"
            && m.target == "windows-x64"
            && m.version == version.to_string(),
        "The product, platform or version does not match the release."
    );
    ensure!(
        windows_x64(&exe) && digest(&exe) == m.exe_sha256,
        "The executable format or SHA-256 does not match the release."
    );
    Ok(exe)
}

#[cfg(test)]
pub(super) fn sample_image(marker: u8) -> Vec<u8> {
    let mut image = vec![0; 1024];
    image[..2].copy_from_slice(b"MZ");
    image[60] = 0x80;
    image[128..136].copy_from_slice(b"PE\0\0\x64\x86\x01\x00");
    image[148] = 240;
    image[150] = 2;
    image[152..154].copy_from_slice(&[0x0b, 2]);
    image[220] = 3;
    image[1023] = marker;
    image
}

#[cfg(test)]
pub(super) fn sample_version() -> Version {
    let mut v = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    v.patch += 1;
    v
}

#[cfg(test)]
pub(super) fn sample_zip(name: &str, image: &[u8], claimed_image: &[u8]) -> Vec<u8> {
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.start_file(format!("{PREFIX}{name}"), options).unwrap();
    zip.write_all(image).unwrap();
    zip.start_file(format!("{PREFIX}manifest.json"), options)
        .unwrap();
    let meta = serde_json::json!({"schema_version":1,"product":"TokTock","target":"windows-x64","version":sample_version().to_string(),"exe_sha256":digest(claimed_image)});
    zip.write_all(meta.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_and_image_must_both_match_expected_release() {
        let good = sample_image(2);
        let bytes = sample_zip("toktock.exe", &good, &good);
        let next = sample_version();
        let hash = digest(&bytes);
        assert_eq!(verify(&bytes, &next, &hash).unwrap(), good);
        assert!(verify(&bytes, &Version::new(1, 0, 0), &hash).is_err());
        assert!(verify(&bytes, &next, &"0".repeat(64)).is_err());
        let replaced = sample_zip("toktock.exe", &sample_image(3), &good);
        assert!(verify(&replaced, &next, &digest(&replaced)).is_err());
    }
    #[test]
    fn reject_non_x64_non_console_and_paths_outside_the_product() {
        let good = sample_image(1);
        for (index, value) in [
            (132, 0x86),
            (153, 1),
            (220, 2),
            (151, 0x20),
            (60, 0x7f),
            (63, 0xff),
        ] {
            let mut bad = good.clone();
            bad[index] = value;
            let bytes = sample_zip("toktock.exe", &bad, &bad);
            assert!(verify(&bytes, &sample_version(), &digest(&bytes)).is_err());
        }
        for path in [
            "../toktock.exe",
            "nested/toktock.exe",
            "config/config.toml",
            r"..\toktock.exe",
            "toktock.exe:extra",
            "install.cmd",
        ] {
            let bytes = sample_zip(path, &good, &good);
            assert!(verify(&bytes, &sample_version(), &digest(&bytes)).is_err());
        }
    }
}
