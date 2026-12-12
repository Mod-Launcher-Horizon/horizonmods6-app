use std::io;
use std::path::{Path, PathBuf};

/// Everything the finders need from the machine; tests supply a fake.
pub trait Probe {
    fn read_text(&self, path: &Path) -> io::Result<String>;
    fn list_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>>;
    fn is_file(&self, path: &Path) -> bool;
    /// `key` is `HIVE\sub\path` (HKLM or HKCU); returns None when absent or not a string.
    fn registry_string(&self, key: &str, value: &str) -> Option<String>;
    fn env_var(&self, name: &str) -> Option<String>;
}

pub struct SystemProbe;

impl Probe for SystemProbe {
    fn read_text(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        std::fs::read_dir(path)?.map(|e| e.map(|e| e.path())).collect()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    #[cfg(windows)]
    fn registry_string(&self, key: &str, value: &str) -> Option<String> {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        let (hive, sub) = key.split_once('\\')?;
        let root = match hive {
            "HKLM" => RegKey::predef(HKEY_LOCAL_MACHINE),
            "HKCU" => RegKey::predef(HKEY_CURRENT_USER),
            _ => return None,
        };
        root.open_subkey_with_flags(sub, KEY_READ).ok()?.get_value(value).ok()
    }

    #[cfg(not(windows))]
    fn registry_string(&self, _key: &str, _value: &str) -> Option<String> {
        None
    }

    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct FakeProbe {
        pub files: HashMap<PathBuf, String>,
        pub registry: HashMap<(String, String), String>,
        pub env: HashMap<String, String>,
    }

    impl FakeProbe {
        pub fn file(mut self, p: &str, text: &str) -> Self {
            self.files.insert(PathBuf::from(p), text.into());
            self
        }
        pub fn reg(mut self, key: &str, value: &str, data: &str) -> Self {
            self.registry.insert((key.into(), value.into()), data.into());
            self
        }
        pub fn env(mut self, k: &str, v: &str) -> Self {
            self.env.insert(k.into(), v.into());
            self
        }
    }

    impl Probe for FakeProbe {
        fn read_text(&self, path: &Path) -> io::Result<String> {
            self.files.get(path).cloned().ok_or_else(|| io::ErrorKind::NotFound.into())
        }
        fn list_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
            let mut v: Vec<PathBuf> = self.files.keys().filter(|p| p.parent() == Some(path)).cloned().collect();
            v.sort();
            if v.is_empty() { Err(io::ErrorKind::NotFound.into()) } else { Ok(v) }
        }
        fn is_file(&self, path: &Path) -> bool {
            self.files.contains_key(path)
        }
        fn registry_string(&self, key: &str, value: &str) -> Option<String> {
            self.registry.get(&(key.to_owned(), value.to_owned())).cloned()
        }
        fn env_var(&self, name: &str) -> Option<String> {
            self.env.get(name).cloned()
        }
    }
}
