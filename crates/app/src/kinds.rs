//! What a file or folder *is*, for colouring the graphs by kind: source code, toolchains,
//! caches, build output, media and so on. Pure data, no GPUI, so it tests without a window.
//!
//! A folder's own name decides first (`node_modules` is a cache, `.git` is Git, `OneDrive` is
//! synced). Anything inside a recognised folder takes that folder's kind, so a whole cache
//! reads as one colour. Outside them, a file's extension decides, and an unrecognised folder
//! stays neutral so the files inside it carry the colour.

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use crate::insights::Category;

/// Declaration order is legend order (`Ord`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Code,
    BuildOutput,
    Cache,
    Toolchain,
    Git,
    Synced,
    Video,
    Images,
    Audio,
    Documents,
    Archives,
    Programs,
    DiskImages,
    Data,
    System,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Code => "Code",
            Kind::BuildOutput => "Build output",
            Kind::Cache => "Caches",
            Kind::Toolchain => "Toolchains",
            Kind::Git => "Git",
            Kind::Synced => "Cloud synced",
            Kind::Video => "Video",
            Kind::Images => "Images",
            Kind::Audio => "Audio",
            Kind::Documents => "Documents",
            Kind::Archives => "Archives",
            Kind::Programs => "Programs",
            Kind::DiskImages => "Disk images",
            Kind::Data => "Data",
            Kind::System => "System",
            Kind::Other => "Other",
        }
    }

    /// Hue (0-1) and saturation. Neutral kinds are near grey so the coloured ones stand out.
    pub fn hue_sat(self) -> (f32, f32) {
        match self {
            Kind::Code => (0.58, 0.60),
            Kind::BuildOutput => (0.08, 0.65),
            Kind::Cache => (0.13, 0.70),
            Kind::Toolchain => (0.40, 0.50),
            Kind::Git => (0.97, 0.55),
            Kind::Synced => (0.52, 0.55),
            Kind::Video => (0.76, 0.55),
            Kind::Images => (0.86, 0.50),
            Kind::Audio => (0.68, 0.45),
            Kind::Documents => (0.62, 0.15),
            Kind::Archives => (0.30, 0.40),
            Kind::Programs => (0.02, 0.45),
            Kind::DiskImages => (0.92, 0.35),
            Kind::Data => (0.20, 0.30),
            Kind::System => (0.60, 0.08),
            Kind::Other => (0.60, 0.05),
        }
    }

    /// Space that its owner can get back by rebuilding or re-downloading.
    pub fn is_reclaimable(self) -> bool {
        matches!(self, Kind::BuildOutput | Kind::Cache)
    }
}

/// The kind a folder's name alone says it is, if any. Case-insensitive.
pub fn folder_kind(name: &str) -> Option<Kind> {
    let name = name.to_ascii_lowercase();
    let kind = match name.as_str() {
        ".git" | ".hg" | ".svn" => Kind::Git,
        "node_modules" | ".cache" | "cache" | "caches" | "__pycache__" | ".pytest_cache"
        | ".mypy_cache" | ".gradle" | "temp" | "tmp" | "$recycle.bin" | ".trash"
        | "deriveddata" | "inetcache" | "code cache" | "gpucache" | "shadercache" | "dxcache"
        | ".npm" | "pnpm-store" | ".pnpm-store" | ".yarn" | "packages" | ".nuget" => Kind::Cache,
        "target"
        | "build"
        | "dist"
        | "out"
        | "obj"
        | ".next"
        | ".turbo"
        | "cmake-build-debug"
        | "cmake-build-release" => Kind::BuildOutput,
        ".cargo"
        | ".rustup"
        | ".dotnet"
        | ".jdks"
        | ".sdkman"
        | ".nvm"
        | ".pyenv"
        | ".bun"
        | ".deno"
        | "go"
        | "android"
        | "sdk"
        | ".vscode"
        | ".vs"
        | "microsoft visual studio"
        | "windows kits"
        | "jetbrains" => Kind::Toolchain,
        "src" | "source" | "code" | "repos" | "projects" | "dev" | "workspace" | "workspaces"
        | "github" | "git" => Kind::Code,
        "onedrive" | "dropbox" | "google drive" | "icloud drive" | "iclouddrive" | "nextcloud"
        | "mega" | "box" | "sync" => Kind::Synced,
        "windows"
        | "program files"
        | "program files (x86)"
        | "programdata"
        | "system32"
        | "winsxs"
        | "$windows.~bt"
        | "$windows.~ws"
        | "recovery"
        | "usr"
        | "etc"
        | "var"
        | "boot"
        | "lib"
        | "lib64"
        | "opt" => Kind::System,
        "videos" | "movies" => Kind::Video,
        "pictures" | "photos" | "screenshots" => Kind::Images,
        "music" => Kind::Audio,
        "documents" | "desktop" | "downloads" => return None,
        _ if name.starts_with("onedrive - ") => Kind::Synced,
        _ => return None,
    };
    Some(kind)
}

/// The kind a file's extension says it is.
pub fn file_kind(name: &str) -> Kind {
    let lower = name.to_ascii_lowercase();
    let ext = lower
        .rsplit_once('.')
        .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
        .map_or("", |(_, ext)| ext);
    match Category::of_extension(ext) {
        Category::Video => Kind::Video,
        Category::Images => Kind::Images,
        Category::Audio => Kind::Audio,
        Category::Documents => Kind::Documents,
        Category::Archives => Kind::Archives,
        Category::Code => Kind::Code,
        Category::Programs => Kind::Programs,
        Category::DiskImages => Kind::DiskImages,
        Category::Data => Kind::Data,
        Category::Other => Kind::Other,
    }
}

/// The kind of `node`: the nearest recognised folder at or above it wins; otherwise a file's
/// extension, and `None` for an unrecognised folder (drawn neutral).
///
/// Generic names such as `build`, `out` or `packages` count only inside something that looks
/// like a project (a `Cargo.toml`, `package.json`, `.sln` or `CMakeLists.txt` beside them), so a
/// folder of photos called `Build` is not painted as build output.
pub fn kind_of(tree: &FileTree, node: NodeId) -> Option<Kind> {
    let mut at = Some(node);
    while let Some(id) = at {
        let entry = tree.node(id)?;
        if entry.kind() == EntryKind::Directory
            && let Some(kind) = folder_kind(&entry.name().to_string_lossy())
            && (!needs_project(&entry.name().to_string_lossy())
                || entry
                    .parent()
                    .is_some_and(|parent| looks_like_project(tree, parent)))
        {
            return Some(kind);
        }
        at = entry.parent();
    }
    let entry = tree.node(node)?;
    (entry.kind() != EntryKind::Directory).then(|| file_kind(&entry.name().to_string_lossy()))
}

/// The colour kind of `node`: [`kind_of`], or for a folder that names no kind, the kind of its
/// largest content (followed down the largest child, a few levels deep). A folder of game
/// archives then reads as Data, not grey.
pub fn display_kind(tree: &FileTree, node: NodeId) -> Option<Kind> {
    if let Some(kind) = kind_of(tree, node) {
        return Some(kind);
    }
    let mut at = node;
    for _ in 0..8 {
        let largest = tree.children(at).max_by_key(|child| {
            tree.node(*child).map_or(0, |entry| match entry.kind() {
                EntryKind::Directory => entry.totals().logical,
                _ => entry.logical_size(),
            })
        })?;
        if let Some(kind) = kind_of(tree, largest) {
            return Some(kind);
        }
        at = largest;
    }
    None
}

fn needs_project(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "build" | "out" | "dist" | "obj" | "target" | "packages" | "go" | "sdk" | "lib"
    )
}

fn looks_like_project(tree: &FileTree, folder: NodeId) -> bool {
    tree.children(folder).any(|child| {
        tree.node(child).is_some_and(|entry| {
            let name = entry.name().to_string_lossy().to_ascii_lowercase();
            matches!(
                name.as_str(),
                "cargo.toml"
                    | "package.json"
                    | "cmakelists.txt"
                    | "build.gradle"
                    | "pom.xml"
                    | "go.mod"
                    | "pyproject.toml"
                    | "makefile"
                    | "meson.build"
            ) || name.ends_with(".sln")
                || name.ends_with(".csproj")
        })
    })
}

/// Age buckets for colouring by age: label and upper bound in days. The last is "older".
pub const AGE_STEPS: [(&str, i64); 6] = [
    ("This week", 7),
    ("This month", 30),
    ("Six months", 182),
    ("This year", 365),
    ("Five years", 1826),
    ("Older", i64::MAX),
];

/// The age bucket of a modification time, or `None` when it is unknown.
pub fn age_step(modified: Option<i64>, now: i64) -> Option<usize> {
    let days = (now - modified?).max(0) / 86_400;
    AGE_STEPS.iter().position(|(_, limit)| days <= *limit)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use timberstat_filesystem::{Metadata, NewEntry};

    fn dir(tree: &mut FileTree, parent: NodeId, name: &str) -> NodeId {
        tree.add_child(
            parent,
            NewEntry::directory(OsString::from(name), Metadata::default()),
        )
        .unwrap()
    }

    fn file(tree: &mut FileTree, parent: NodeId, name: &str) -> NodeId {
        tree.add_child(
            parent,
            NewEntry {
                name: OsString::from(name),
                kind: EntryKind::File,
                logical_size: 1,
                physical_size: None,
                identity: None,
                hardlink_duplicate: false,
                unreadable: false,
                metadata: Metadata::default(),
            },
        )
        .unwrap()
    }

    #[test]
    fn files_inherit_the_nearest_recognised_folder() {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        let app = dir(&mut tree, NodeId::ROOT, "app");
        file(&mut tree, app, "package.json");
        let modules = dir(&mut tree, app, "node_modules");
        let deep = dir(&mut tree, modules, "react");
        let js = file(&mut tree, deep, "index.js");
        let movie = file(&mut tree, NodeId::ROOT, "trip.MP4");
        let plain = dir(&mut tree, NodeId::ROOT, "stuff");
        assert_eq!(kind_of(&tree, js), Some(Kind::Cache), "inside node_modules");
        assert_eq!(kind_of(&tree, movie), Some(Kind::Video));
        assert_eq!(
            kind_of(&tree, plain),
            None,
            "unrecognised folders stay neutral"
        );
        assert!(Kind::Cache.is_reclaimable());
    }

    #[test]
    fn generic_names_need_a_project_beside_them() {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        let photos = dir(&mut tree, NodeId::ROOT, "holiday");
        let build = dir(&mut tree, photos, "Build");
        let pic = file(&mut tree, build, "a.jpg");
        assert_eq!(
            kind_of(&tree, pic),
            Some(Kind::Images),
            "no project file beside Build"
        );

        let crate_dir = dir(&mut tree, NodeId::ROOT, "tool");
        file(&mut tree, crate_dir, "Cargo.toml");
        let target = dir(&mut tree, crate_dir, "target");
        let obj = file(&mut tree, target, "lib.rlib");
        assert_eq!(kind_of(&tree, obj), Some(Kind::BuildOutput));
    }

    #[test]
    fn age_steps_bucket_by_days() {
        let now = 1_000_000_000;
        assert_eq!(age_step(Some(now - 86_400), now), Some(0));
        assert_eq!(age_step(Some(now - 20 * 86_400), now), Some(1));
        assert_eq!(age_step(Some(now - 4000 * 86_400), now), Some(5));
        assert_eq!(age_step(None, now), None);
    }
}
