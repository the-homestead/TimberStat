//! Handler catalog: which archive executables actually exist on this host.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::detect::detect_handlers;
use crate::format::ArchiveFormat;

pub use crate::detect::SearchPaths;

/// Families of archive programs sharing a command-line surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandlerFamily {
    SevenZip,
    Tar,
    Unzip,
    Zip,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    UnRar,
}

impl HandlerFamily {
    /// Every family, in the order used for id lookup.
    pub const ALL: [HandlerFamily; 9] = [
        HandlerFamily::SevenZip,
        HandlerFamily::Tar,
        HandlerFamily::Unzip,
        HandlerFamily::Zip,
        HandlerFamily::Gzip,
        HandlerFamily::Bzip2,
        HandlerFamily::Xz,
        HandlerFamily::Zstd,
        HandlerFamily::UnRar,
    ];

    /// Stable settings id, e.g. `"sevenzip"`. Inverse of [`HandlerFamily::from_id`].
    pub fn id(self) -> &'static str {
        match self {
            HandlerFamily::SevenZip => "sevenzip",
            HandlerFamily::Tar => "tar",
            HandlerFamily::Unzip => "unzip",
            HandlerFamily::Zip => "zip",
            HandlerFamily::Gzip => "gzip",
            HandlerFamily::Bzip2 => "bzip2",
            HandlerFamily::Xz => "xz",
            HandlerFamily::Zstd => "zstd",
            HandlerFamily::UnRar => "unrar",
        }
    }

    /// Parse a settings id (case-insensitive). `None` for unknown ids.
    pub fn from_id(id: &str) -> Option<HandlerFamily> {
        let wanted = id.trim().to_ascii_lowercase();
        HandlerFamily::ALL
            .into_iter()
            .find(|family| family.id() == wanted)
    }

    pub fn label(self) -> &'static str {
        match self {
            HandlerFamily::SevenZip => "7-Zip",
            HandlerFamily::Tar => "tar",
            HandlerFamily::Unzip => "unzip",
            HandlerFamily::Zip => "zip",
            HandlerFamily::Gzip => "gzip",
            HandlerFamily::Bzip2 => "bzip2",
            HandlerFamily::Xz => "xz",
            HandlerFamily::Zstd => "zstd",
            HandlerFamily::UnRar => "unrar",
        }
    }

    pub fn read_formats(self) -> &'static [ArchiveFormat] {
        match self {
            HandlerFamily::SevenZip => &ArchiveFormat::ALL,
            HandlerFamily::Tar => &[
                ArchiveFormat::Tar,
                ArchiveFormat::TarGz,
                ArchiveFormat::TarXz,
                ArchiveFormat::TarZst,
            ],
            HandlerFamily::Unzip => &[ArchiveFormat::Zip],
            HandlerFamily::Zip => &[],
            HandlerFamily::Gzip => &[ArchiveFormat::Gzip],
            HandlerFamily::Bzip2 => &[ArchiveFormat::Bzip2],
            HandlerFamily::Xz => &[ArchiveFormat::Xz],
            HandlerFamily::Zstd => &[ArchiveFormat::Zstandard],
            HandlerFamily::UnRar => &[ArchiveFormat::Rar],
        }
    }

    pub fn create_formats(self) -> &'static [ArchiveFormat] {
        match self {
            HandlerFamily::SevenZip => &[
                ArchiveFormat::Zip,
                ArchiveFormat::SevenZip,
                ArchiveFormat::Tar,
                ArchiveFormat::Gzip,
                ArchiveFormat::Bzip2,
                ArchiveFormat::Xz,
                ArchiveFormat::Zstandard,
            ],
            HandlerFamily::Tar => &[
                ArchiveFormat::Tar,
                ArchiveFormat::TarGz,
                ArchiveFormat::TarXz,
                ArchiveFormat::TarZst,
            ],
            HandlerFamily::Zip => &[ArchiveFormat::Zip],
            _ => &[],
        }
    }

    pub fn can_test(self) -> bool {
        !matches!(self, HandlerFamily::Zip)
    }

    pub fn can_add(self) -> bool {
        matches!(
            self,
            HandlerFamily::SevenZip | HandlerFamily::Tar | HandlerFamily::Zip
        )
    }

    pub fn can_read(self, format: ArchiveFormat) -> bool {
        self.read_formats().contains(&format)
    }

    pub fn can_create(self, format: ArchiveFormat) -> bool {
        self.create_formats().contains(&format)
    }
}

/// Whether a program may be launched by the app at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerKind {
    /// Console program, safe to run headless.
    Console,
    /// GUI program (NanaZip file manager, WinRAR). Detected only; never launched.
    GuiOnly,
}

/// One program that was found and verified on this host.
#[derive(Debug, Clone)]
pub struct HandlerSpec {
    pub family: HandlerFamily,
    pub kind: HandlerKind,
    pub program: PathBuf,
    pub name: String,
    pub banner: Option<String>,
}

impl HandlerSpec {
    pub fn id(&self) -> &'static str {
        self.family.id()
    }

    pub fn usable(&self) -> bool {
        self.kind == HandlerKind::Console
    }

    pub fn describe(&self) -> String {
        format!("{} [{}]", self.name, self.program.display())
    }
}

/// Read preference: 7-Zip first, except for tar containers. 7-Zip lists and
/// extracts a `.tar.gz` as its inner `.tar` only, so tar is tried first there.
const READ_ORDER: [HandlerFamily; 8] = [
    HandlerFamily::SevenZip,
    HandlerFamily::Tar,
    HandlerFamily::Unzip,
    HandlerFamily::Gzip,
    HandlerFamily::Bzip2,
    HandlerFamily::Xz,
    HandlerFamily::Zstd,
    HandlerFamily::UnRar,
];

const READ_ORDER_TAR: [HandlerFamily; 8] = [
    HandlerFamily::Tar,
    HandlerFamily::SevenZip,
    HandlerFamily::Unzip,
    HandlerFamily::Gzip,
    HandlerFamily::Bzip2,
    HandlerFamily::Xz,
    HandlerFamily::Zstd,
    HandlerFamily::UnRar,
];

const CREATE_ORDER: [HandlerFamily; 3] = [
    HandlerFamily::SevenZip,
    HandlerFamily::Tar,
    HandlerFamily::Zip,
];

const CREATE_ORDER_TAR: [HandlerFamily; 3] = [
    HandlerFamily::Tar,
    HandlerFamily::SevenZip,
    HandlerFamily::Zip,
];

fn is_tar_container(format: ArchiveFormat) -> bool {
    matches!(
        format,
        ArchiveFormat::Tar | ArchiveFormat::TarGz | ArchiveFormat::TarXz | ArchiveFormat::TarZst
    )
}

#[derive(Debug, Clone, Default)]
pub struct HandlerCatalog {
    handlers: Vec<HandlerSpec>,
    rejected: Vec<String>,
    preferred_id: Option<&'static str>,
}

impl HandlerCatalog {
    pub fn detect() -> Self {
        Self::detect_with(&SearchPaths::from_env())
    }

    pub fn detect_with(paths: &SearchPaths) -> Self {
        let (handlers, rejected) = detect_handlers(paths);
        Self {
            handlers,
            rejected,
            preferred_id: None,
        }
    }

    /// Build a catalog from already-verified handlers (tests, or a cached probe).
    pub fn from_parts(handlers: Vec<HandlerSpec>, rejected: Vec<String>) -> Self {
        Self {
            handlers,
            rejected,
            preferred_id: None,
        }
    }

    /// Pin reads and creates to one family. `None` restores automatic choice.
    pub fn with_preferred(mut self, id: Option<&'static str>) -> Self {
        self.preferred_id = id;
        self
    }

    pub fn preferred(&self) -> Option<&'static str> {
        self.preferred_id
    }

    pub fn handlers(&self) -> &[HandlerSpec] {
        &self.handlers
    }

    pub fn rejected(&self) -> &[String] {
        &self.rejected
    }

    pub fn usable(&self) -> impl Iterator<Item = &HandlerSpec> {
        self.handlers.iter().filter(|handler| handler.usable())
    }

    pub fn missing_formats(&self) -> Vec<ArchiveFormat> {
        let covered: HashSet<ArchiveFormat> = self
            .usable()
            .flat_map(|handler| handler.family.read_formats().iter().copied())
            .collect();
        ArchiveFormat::ALL
            .iter()
            .copied()
            .filter(|format| !covered.contains(format))
            .collect()
    }

    pub fn missing_summary(&self) -> Option<String> {
        let missing = self.missing_formats();
        if missing.is_empty() {
            return None;
        }
        let labels: Vec<&str> = missing.iter().map(|format| format.label()).collect();
        Some(format!("no handler: {}", labels.join(", ")))
    }

    pub fn missing_message(&self, format: ArchiveFormat) -> Option<String> {
        let covered = self.usable().any(|handler| handler.family.can_read(format));
        if covered {
            None
        } else {
            Some(format!("no handler: {}", format.label()))
        }
    }

    /// Usable handler for reading `format`: the preferred one when set,
    /// otherwise the first in read order.
    pub fn read_handler(&self, format: ArchiveFormat) -> Option<&HandlerSpec> {
        let order: &[HandlerFamily] = if is_tar_container(format) {
            &READ_ORDER_TAR
        } else {
            &READ_ORDER
        };
        self.pick(order, |family| family.can_read(format))
    }

    /// Usable handler for creating or adding to `format`.
    pub fn create_handler(&self, format: ArchiveFormat) -> Option<&HandlerSpec> {
        let order: &[HandlerFamily] = if is_tar_container(format) {
            &CREATE_ORDER_TAR
        } else {
            &CREATE_ORDER
        };
        self.pick(order, |family| family.can_create(format))
    }

    /// True when a preferred handler is set but cannot serve `format`
    /// (missing, or it cannot read/create that format). Preference is strict:
    /// callers get an error, never a silent fallback to another program.
    pub fn preferred_is_missing(&self, format: ArchiveFormat, creating: bool) -> bool {
        let Some(preferred) = self.preferred_id else {
            return false;
        };
        let Some(family) = HandlerFamily::from_id(preferred) else {
            return true;
        };
        let serves = if creating {
            family.can_create(format)
        } else {
            family.can_read(format)
        };
        !(serves && self.usable().any(|handler| handler.family == family))
    }

    fn pick(
        &self,
        order: &[HandlerFamily],
        supports: impl Fn(HandlerFamily) -> bool,
    ) -> Option<&HandlerSpec> {
        if let Some(family) = self.preferred_id.and_then(HandlerFamily::from_id) {
            if !supports(family) {
                return None;
            }
            return self.usable().find(|handler| handler.family == family);
        }
        order.iter().find_map(|family| {
            if !supports(*family) {
                return None;
            }
            self.usable().find(|handler| handler.family == *family)
        })
    }
}
