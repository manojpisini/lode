#![deny(unsafe_code)]

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::PathBuf;

use camino::Utf8Path;

use crate::{LodeError, Result, ValidatedRoot};

const LOCK_REL_PATH: &str = ".lode/project.lock";

/// Advisory OS-level lock guarding `.lode/` mutations and cache writes.
#[derive(Debug)]
pub struct ProjectLock {
    file: File,
    path: PathBuf,
}

impl ProjectLock {
    /// Acquires the advisory project lock, blocking until available.
    pub fn acquire(root: &Utf8Path) -> Result<Self> {
        let (file, path) = open_lock_file(root)?;
        file.lock().map_err(|source| LodeError::Io {
            path: path.clone(),
            source,
        })?;
        let mut guard = Self { file, path };
        guard.write_owner_pid();
        Ok(guard)
    }

    /// Attempts to acquire the advisory project lock without blocking.
    /// Returns `Ok(None)` if another process currently holds the lock.
    pub fn try_acquire(root: &Utf8Path) -> Result<Option<Self>> {
        let (file, path) = open_lock_file(root)?;
        match file.try_lock() {
            Ok(()) => {
                let mut guard = Self { file, path };
                guard.write_owner_pid();
                Ok(Some(guard))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(source)) => Err(LodeError::Io { path, source }),
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn write_owner_pid(&mut self) {
        let _ = self.file.set_len(0);
        let _ = writeln!(self.file, "pid={}", std::process::id());
        let _ = self.file.flush();
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn open_lock_file(root: &Utf8Path) -> Result<(File, PathBuf)> {
    let validated = ValidatedRoot::new(root)?;
    validated.create_dir_all(".lode")?;
    let path = validated.resolve(LOCK_REL_PATH)?;
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| LodeError::Io {
            path: path.clone(),
            source,
        })?;
    Ok((file, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;

    #[test]
    fn try_acquire_respects_active_lock_and_releases_on_drop() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();

        let first = ProjectLock::acquire(&root).expect("acquire first lock");
        assert!(first.path().ends_with("project.lock"));

        let second = ProjectLock::try_acquire(&root).expect("try_acquire");
        assert!(
            second.is_none(),
            "second lock must block while first is held"
        );

        drop(first);

        let third = ProjectLock::try_acquire(&root).expect("try_acquire after drop");
        assert!(third.is_some(), "lock should be available after drop");
    }
}
