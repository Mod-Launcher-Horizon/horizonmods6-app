use crate::{ApplyError, IoContext, Result};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

/// Exclusive advisory lock held for the duration of an apply, recover or reset.
/// The OS drops it if the process dies, so a crash never leaves a stale lock.
pub struct InstallLock {
    _file: File,
}

impl InstallLock {
    pub fn acquire(state_dir: &Path) -> Result<Self> {
        let path = state_dir.join("apply.lock");
        let file = OpenOptions::new().create(true).write(true).truncate(false).open(&path).ctx(|| format!("open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(ApplyError::Busy),
            Err(TryLockError::Error(source)) => Err(ApplyError::Io { what: format!("lock {}", path.display()), source }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_holder_is_refused_until_release() {
        let dir = tempfile::tempdir().unwrap();
        let a = InstallLock::acquire(dir.path()).unwrap();
        assert!(matches!(InstallLock::acquire(dir.path()), Err(ApplyError::Busy)));
        drop(a);
        InstallLock::acquire(dir.path()).unwrap();
    }
}
