use super::package::{self, EXE_LIMIT};
use crate::config::{Home, WRITABLE, is_link};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MARKER: &str = "updates/previous.sha256";
const INVALID: &str = "The update file is unreadable or has changed.";
const RESTORE: &str = "Could not replace TokTock. Restore the backup in the updates folder.";

pub(super) fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).context(INVALID)?;
    ensure!(
        meta.is_file() && !is_link(&meta) && meta.len() <= max,
        INVALID
    );
    let mut bytes = Vec::new();
    File::open(path)
        .context(INVALID)?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .context(INVALID)?;
    ensure!(bytes.len() as u64 == meta.len(), INVALID);
    Ok(bytes)
}

fn prepared(path: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    let mut temp = NamedTempFile::new_in(path.parent().context(WRITABLE)?).context(WRITABLE)?;
    temp.write_all(bytes).context(WRITABLE)?;
    temp.as_file().sync_all().context(WRITABLE)?;
    ensure!(read(temp.path(), bytes.len() as u64)? == bytes, INVALID);
    Ok(temp)
}

pub(super) fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    prepared(path, bytes)?.persist(path).context(WRITABLE)?;
    Ok(())
}

fn backup(home: &Home, hash: &str) -> Result<PathBuf> {
    ensure!(
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        INVALID
    );
    home.local(Path::new(&format!("updates/backup-{hash}.bin")))
}

pub(super) fn previous(home: &Home) -> Result<Vec<u8>> {
    let hash = read(&home.local(Path::new(MARKER))?, 64)
        .context("No previous version is available to restore.")?;
    let sha = std::str::from_utf8(&hash).context(INVALID)?;
    let bytes = read(&backup(home, sha)?, EXE_LIMIT)?;
    ensure!(
        package::digest(&bytes) == sha && package::windows_x64(&bytes),
        INVALID
    );
    Ok(bytes)
}

pub(super) fn swap(home: &Home, image: &[u8], remember: bool) -> Result<()> {
    ensure!(package::windows_x64(image), INVALID);
    let _collector = home.lock("data/collector.lock")?;
    let exe = home.local(Path::new("toktock.exe"))?;
    let old = read(&exe, EXE_LIMIT)?;
    ensure!(package::windows_x64(&old), INVALID);
    ensure!(old != image, "This executable is already installed.");
    let hash = package::digest(&old);
    let saved = backup(home, &hash)?;
    if saved.try_exists()? {
        ensure!(read(&saved, EXE_LIMIT)? == old, INVALID)
    }
    let next = prepared(&exe, image)?;
    let marker = if remember {
        let path = home.local(Path::new(MARKER))?;
        Some((prepared(&path, hash.as_bytes())?, path))
    } else {
        None
    };
    // Windows can keep a running image open. Rename it on the same volume first.
    fs::rename(&exe, &saved)
        .context("Cannot move the running executable. Close other copies of TokTock.")?;
    if next.persist_noclobber(&exe).is_err() {
        if !exe.try_exists()? {
            fs::rename(&saved, &exe).context(RESTORE)?
        }
        bail!("Update canceled. TokTock kept the previous version.")
    }
    if let Some((temp, path)) = marker
        && temp.persist(path).is_err()
    {
        fs::rename(&saved, &exe).context(RESTORE)?;
        bail!("Cannot save rollback details. TokTock restored the previous version.")
    }
    Ok(())
}

pub(super) fn require_portable_windows(home: &Home) -> Result<()> {
    ensure!(
        cfg!(all(windows, target_arch = "x86_64")),
        "Installing and rolling back updates requires Windows x64."
    );
    let actual = std::env::current_exe()?;
    let expected = home.local(Path::new("toktock.exe"))?;
    ensure!(
        actual.canonicalize()? == expected.canonicalize()?,
        "Run toktock.exe from the extracted folder without --home."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::package::sample_image;
    use super::*;

    #[test]
    fn changes_only_the_binary_and_restores_the_previous_version() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path().into()).unwrap();
        let _lock = home.lock("updates/update.lock").unwrap();
        let cfg = home.init().unwrap();
        let before = fs::read(home.config_path()).unwrap();
        let db = home.database(&cfg).unwrap();
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        fs::write(&db, b"kept").unwrap();
        let exe = temp.path().join("toktock.exe");
        let old = sample_image(1);
        let new = sample_image(2);
        fs::write(&exe, &old).unwrap();
        assert!(swap(&home, b"invalid", true).is_err());
        let collector = home.lock("data/collector.lock").unwrap();
        assert!(swap(&home, &new, true).is_err());
        assert_eq!(fs::read(&exe).unwrap(), old);
        drop(collector);
        swap(&home, &new, true).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), new);
        let verified = previous(&home).unwrap();
        assert_eq!(verified, old);
        swap(&home, &verified, false).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), old);
        swap(&home, &new, true).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), new);
        let path = backup(&home, &package::digest(&old)).unwrap();
        fs::write(path, sample_image(9)).unwrap();
        assert!(previous(&home).is_err());
        assert_eq!(fs::read(home.config_path()).unwrap(), before);
        assert_eq!(fs::read(db).unwrap(), b"kept");
    }

    #[test]
    fn a_failed_backup_marker_write_restores_the_executable() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().into()).unwrap();
        let _lock = home.lock("updates/update.lock").unwrap();
        let exe = home.root().join("toktock.exe");
        let old = sample_image(1);
        fs::write(&exe, &old).unwrap();
        fs::create_dir(home.root().join(MARKER)).unwrap();
        assert!(swap(&home, &sample_image(2), true).is_err());
        assert_eq!(fs::read(&exe).unwrap(), old);
        assert!(home.root().join(MARKER).is_dir());
    }

    #[test]
    fn backup_collision_preserves_existing_files() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::at(root.path().into()).unwrap();
        let _lock = home.lock("updates/update.lock").unwrap();
        let exe = home.root().join("toktock.exe");
        let bytes = sample_image(1);
        fs::write(&exe, &bytes).unwrap();
        let path = backup(&home, &package::digest(&bytes)).unwrap();
        fs::write(&path, b"unrelated").unwrap();
        assert!(swap(&home, &sample_image(2), true).is_err());
        assert_eq!(fs::read(&exe).unwrap(), bytes);
        assert_eq!(fs::read(&path).unwrap(), b"unrelated");
    }
}
