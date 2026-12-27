//! Compact storage for node names.
//!
//! Valid UTF-8 names are appended to one shared byte buffer; invalid UTF-8 names
//! (rare on Windows, possible on Unix) live in a small side table. Nodes store
//! only a fixed-size [`NameRef`].

use std::ffi::{OsStr, OsString};

/// Where one node's name lives inside a [`NameArena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameRef {
    /// Byte range in the shared UTF-8 buffer.
    Arena { offset: u32, len: u32 },
    /// Index into the boxed non-UTF-8 side table.
    Owned(u32),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct NameArena {
    utf8: String,
    owned: Vec<Box<OsStr>>,
}

impl NameArena {
    pub(crate) fn push(&mut self, name: OsString) -> NameRef {
        if let (Some(text), Ok(offset), Ok(len)) = (
            name.to_str(),
            u32::try_from(self.utf8.len()),
            u32::try_from(name.len()),
        ) {
            self.utf8.push_str(text);
            return NameRef::Arena { offset, len };
        }
        let index = self.owned.len();
        self.owned.push(name.into_boxed_os_str());
        NameRef::Owned(u32::try_from(index).unwrap_or(u32::MAX))
    }

    pub(crate) fn get(&self, name: NameRef) -> &OsStr {
        match name {
            NameRef::Arena { offset, len } => {
                let start = offset as usize;
                let end = start.saturating_add(len as usize);
                OsStr::new(self.utf8.get(start..end).unwrap_or(""))
            }
            NameRef::Owned(index) => self
                .owned
                .get(index as usize)
                .map_or(OsStr::new(""), |name| name.as_ref()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_names_share_one_buffer() {
        let mut arena = NameArena::default();
        let a = arena.push(OsString::from("alpha.txt"));
        let b = arena.push(OsString::from("beta"));
        assert!(matches!(a, NameRef::Arena { .. }));
        assert!(matches!(b, NameRef::Arena { .. }));
        assert_eq!(arena.get(a), OsStr::new("alpha.txt"));
        assert_eq!(arena.get(b), OsStr::new("beta"));
    }

    #[cfg(windows)]
    #[test]
    fn non_unicode_names_use_the_owned_side_table() {
        use std::os::windows::ffi::OsStringExt;
        let mut arena = NameArena::default();
        let weird = OsString::from_wide(&[0xD800, 0x0061]);
        let r = arena.push(weird.clone());
        assert!(matches!(r, NameRef::Owned(_)));
        assert_eq!(arena.get(r), weird.as_os_str());
    }
}
