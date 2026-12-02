//! Throwaway registry keys and values under `HKEY_CURRENT_USER`, for tests. Every guard deletes
//! what it created when it is dropped, so a failing test does not leave anything behind.

use std::sync::atomic::{AtomicU32, Ordering};

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

/// A name no other test (or test run) uses: `TimberStatTest<tag><pid>x<n>`.
pub(crate) fn unique(tag: &str) -> String {
    format!(
        "TimberStatTest{tag}{}x{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// A key under HKCU that is deleted, with everything below it, on drop.
pub(crate) struct KeyGuard {
    pub(crate) path: String,
}

impl KeyGuard {
    /// Creates `path` (and any missing parents) under HKCU.
    pub(crate) fn create(path: &str) -> Self {
        hkcu().create_subkey(path).expect("create test key");
        Self {
            path: path.to_string(),
        }
    }

    /// Sets a string value in this key.
    pub(crate) fn set(&self, name: &str, data: &str) -> &Self {
        let (key, _) = hkcu().create_subkey(&self.path).expect("open test key");
        key.set_value(name, &data.to_string())
            .expect("set test value");
        self
    }

    /// Sets a DWORD value in this key.
    pub(crate) fn set_dword(&self, name: &str, data: u32) -> &Self {
        let (key, _) = hkcu().create_subkey(&self.path).expect("open test key");
        key.set_value(name, &data).expect("set test value");
        self
    }
}

impl Drop for KeyGuard {
    fn drop(&mut self) {
        let _ = hkcu().delete_subkey_all(&self.path);
    }
}

/// One value in an existing HKCU key, deleted on drop. The key itself is left alone.
pub(crate) struct ValueGuard {
    key: String,
    name: String,
}

impl ValueGuard {
    pub(crate) fn set(key: &str, name: &str, data: &str) -> Self {
        let (opened, _) = hkcu().create_subkey(key).expect("open key");
        opened
            .set_value(name, &data.to_string())
            .expect("set test value");
        Self {
            key: key.to_string(),
            name: name.to_string(),
        }
    }
}

impl Drop for ValueGuard {
    fn drop(&mut self) {
        if let Ok(opened) = hkcu().open_subkey_with_flags(&self.key, KEY_WRITE) {
            let _ = opened.delete_value(&self.name);
        }
    }
}

/// True when the HKCU key exists.
pub(crate) fn key_exists(path: &str) -> bool {
    hkcu().open_subkey(path).is_ok()
}

/// True when the HKCU key exists and has the value.
pub(crate) fn value_exists(key: &str, name: &str) -> bool {
    hkcu()
        .open_subkey(key)
        .is_ok_and(|opened| opened.get_raw_value(name).is_ok())
}
