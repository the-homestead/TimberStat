//! What a file or folder *is*, for coloring the treemap by kind. Pure data, no GPUI, so it
//! tests without a window.
//!
//! Two rules:
//! - **Opaque folders** color everything inside them: caches, build output, installed
//!   packages and modules, Git stores, toolchains and the operating system. A whole
//!   `node_modules` or Rust `target` reads as one block of one color.
//! - **Everywhere else a file is colored by its type**: images, video, audio, documents,
//!   code, archives, programs, disk images, 3D and assets, fonts, data. A folder named
//!   `src` or `projects` only colors its own name strip; the files inside keep their types.
//!
//! A folder that names no kind takes the kind of its largest content ([`display_kind`]).

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

/// Declaration order is legend order (`Ord`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    // Folder roles.
    Dependencies,
    BuildOutput,
    Cache,
    Toolchain,
    Git,
    System,
    Synced,
    // File types (a folder can carry one too, from its name or contents).
    Code,
    Documents,
    Images,
    Video,
    Audio,
    Models,
    Fonts,
    Archives,
    Programs,
    DiskImages,
    Data,
    Other,
}

impl Kind {
    /// Every kind, in legend order.
    pub const ALL: [Kind; 19] = [
        Kind::Dependencies,
        Kind::BuildOutput,
        Kind::Cache,
        Kind::Toolchain,
        Kind::Git,
        Kind::System,
        Kind::Synced,
        Kind::Code,
        Kind::Documents,
        Kind::Images,
        Kind::Video,
        Kind::Audio,
        Kind::Models,
        Kind::Fonts,
        Kind::Archives,
        Kind::Programs,
        Kind::DiskImages,
        Kind::Data,
        Kind::Other,
    ];

    /// The stable id stored in config.json (`build_output`, `images`).
    pub fn id(self) -> &'static str {
        match self {
            Kind::Dependencies => "dependencies",
            Kind::BuildOutput => "build_output",
            Kind::Cache => "cache",
            Kind::Toolchain => "toolchain",
            Kind::Git => "git",
            Kind::System => "system",
            Kind::Synced => "synced",
            Kind::Code => "code",
            Kind::Documents => "documents",
            Kind::Images => "images",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Models => "models",
            Kind::Fonts => "fonts",
            Kind::Archives => "archives",
            Kind::Programs => "programs",
            Kind::DiskImages => "disk_images",
            Kind::Data => "data",
            Kind::Other => "other",
        }
    }

    /// The kind with this config id, if any.
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Dependencies => "Packages & modules",
            Kind::BuildOutput => "Build output",
            Kind::Cache => "Caches",
            Kind::Toolchain => "Toolchains & SDKs",
            Kind::Git => "Git",
            Kind::System => "System",
            Kind::Synced => "Cloud synced",
            Kind::Code => "Code",
            Kind::Documents => "Documents & text",
            Kind::Images => "Images",
            Kind::Video => "Video",
            Kind::Audio => "Audio",
            Kind::Models => "3D & assets",
            Kind::Fonts => "Fonts",
            Kind::Archives => "Archives",
            Kind::Programs => "Programs & libraries",
            Kind::DiskImages => "Disk images & VMs",
            Kind::Data => "Data & game packs",
            Kind::Other => "Other",
        }
    }

    /// Hue (0-1) and saturation. Neutral kinds sit near gray so the colored ones stand out.
    pub fn hue_sat(self) -> (f32, f32) {
        match self {
            Kind::Dependencies => (0.05, 0.60),
            Kind::BuildOutput => (0.09, 0.70),
            Kind::Cache => (0.14, 0.70),
            Kind::Toolchain => (0.40, 0.45),
            Kind::Git => (0.97, 0.55),
            Kind::System => (0.60, 0.06),
            Kind::Synced => (0.52, 0.55),
            Kind::Code => (0.58, 0.60),
            Kind::Documents => (0.64, 0.22),
            Kind::Images => (0.88, 0.55),
            Kind::Video => (0.77, 0.55),
            Kind::Audio => (0.70, 0.45),
            Kind::Models => (0.47, 0.50),
            Kind::Fonts => (0.20, 0.35),
            Kind::Archives => (0.30, 0.45),
            Kind::Programs => (0.01, 0.50),
            Kind::DiskImages => (0.93, 0.30),
            Kind::Data => (0.24, 0.30),
            Kind::Other => (0.60, 0.04),
        }
    }

    /// Space its owner can get back by rebuilding, reinstalling or re-downloading.
    pub fn is_reclaimable(self) -> bool {
        matches!(self, Kind::BuildOutput | Kind::Cache | Kind::Dependencies)
    }

    /// Folder roles that color everything inside them.
    pub fn is_opaque(self) -> bool {
        matches!(
            self,
            Kind::Dependencies
                | Kind::BuildOutput
                | Kind::Cache
                | Kind::Toolchain
                | Kind::Git
                | Kind::System
        )
    }
}

/// The kind a folder's name alone says it is, if any. Case-insensitive.
pub fn folder_kind(name: &str) -> Option<Kind> {
    let name = name.to_ascii_lowercase();
    let kind = match name.as_str() {
        "node_modules" | "bower_components" | "jspm_packages" | "vendor" | ".venv" | "venv"
        | "site-packages" | "dist-packages" | ".m2" | ".nuget" | "packages" | ".pub-cache"
        | "pods" | ".yarn" | "pnpm-store" | ".pnpm-store" | ".bundle" | "elm-stuff" | "_deps" => {
            Kind::Dependencies
        }
        "target"
        | "build"
        | "dist"
        | "out"
        | "obj"
        | "bin"
        | ".next"
        | ".nuxt"
        | ".turbo"
        | ".svelte-kit"
        | ".angular"
        | ".output"
        | "cmake-build-debug"
        | "cmake-build-release"
        | "debug"
        | "release"
        | "x64"
        | "intermediate"
        | "binaries"
        | "deriveddata" => Kind::BuildOutput,
        ".cache" | "cache" | "caches" | "__pycache__" | ".pytest_cache" | ".mypy_cache"
        | ".ruff_cache" | ".gradle" | "temp" | "tmp" | "$recycle.bin" | ".trash" | "inetcache"
        | "code cache" | "gpucache" | "shadercache" | "dxcache" | "nvcache" | ".npm"
        | ".sccache" | ".ccache" | ".parcel-cache" | "crashdumps" | "logs" | "saved" => Kind::Cache,
        ".git" | ".hg" | ".svn" => Kind::Git,
        ".cargo"
        | ".rustup"
        | ".dotnet"
        | ".jdks"
        | ".sdkman"
        | ".nvm"
        | ".pyenv"
        | ".bun"
        | ".deno"
        | ".vscode"
        | ".vs"
        | "microsoft visual studio"
        | "windows kits"
        | "jetbrains"
        | "android"
        | "sdk"
        | "go" => Kind::Toolchain,
        "windows"
        | "program files"
        | "program files (x86)"
        | "programdata"
        | "system32"
        | "syswow64"
        | "winsxs"
        | "$windows.~bt"
        | "$windows.~ws"
        | "recovery"
        | "system volume information"
        | "usr"
        | "etc"
        | "var"
        | "boot" => Kind::System,
        "onedrive" | "dropbox" | "google drive" | "icloud drive" | "iclouddrive" | "nextcloud"
        | "mega" | "sync" => Kind::Synced,
        "src" | "source" | "code" | "repos" | "projects" | "dev" | "workspace" | "workspaces"
        | "github" => Kind::Code,
        "videos" | "movies" => Kind::Video,
        "pictures" | "photos" | "screenshots" => Kind::Images,
        "music" => Kind::Audio,
        "documents" => Kind::Documents,
        _ if name.starts_with("onedrive - ") => Kind::Synced,
        _ if name.starts_with("cmake-build-") => Kind::BuildOutput,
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
    match ext {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "heic" | "heif"
        | "avif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "psd" | "psb" | "xcf"
        | "kra" | "svg" | "ico" | "icns" | "dds" | "tga" | "exr" | "hdr" | "jxl" | "ai" => {
            Kind::Images
        }
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg"
        | "m2ts" | "mts" | "3gp" | "vob" | "bik" | "bk2" | "usm" => Kind::Video,
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" | "aif"
        | "mid" | "midi" | "wem" | "bnk" | "fsb" => Kind::Audio,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
        | "rtf" | "txt" | "md" | "markdown" | "rst" | "adoc" | "org" | "tex" | "epub" | "mobi"
        | "pages" | "numbers" | "key" | "one" | "csv" | "tsv" => Kind::Documents,
        "rs" | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "cs" | "java" | "kt" | "kts"
        | "scala" | "py" | "pyi" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "go" | "rb"
        | "php" | "lua" | "luau" | "swift" | "m" | "mm" | "dart" | "zig" | "nim" | "hs" | "ex"
        | "exs" | "erl" | "clj" | "fs" | "vb" | "sql" | "html" | "htm" | "css" | "scss"
        | "sass" | "less" | "vue" | "svelte" | "json" | "jsonc" | "toml" | "yaml" | "yml"
        | "xml" | "ini" | "cfg" | "conf" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1"
        | "bat" | "cmd" | "gradle" | "cmake" | "mk" | "proto" | "graphql" | "glsl" | "hlsl"
        | "wgsl" | "shader" | "ipynb" | "lock" => Kind::Code,
        "fbx" | "obj" | "blend" | "glb" | "gltf" | "usd" | "usda" | "usdz" | "stl" | "3ds"
        | "max" | "ma" | "mb" | "c4d" | "uasset" | "umap" | "unity" | "prefab" | "mat" | "spp"
        | "sbsar" | "vox" | "ydr" | "yft" | "ytd" | "ydd" => Kind::Models,
        "ttf" | "otf" | "woff" | "woff2" | "eot" | "fon" => Kind::Fonts,
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "cab" | "lz4"
        | "lzma" | "z" | "arj" | "jar" | "war" | "nupkg" | "whl" | "crate" => Kind::Archives,
        "exe" | "dll" | "so" | "dylib" | "msi" | "msix" | "appx" | "sys" | "lib" | "a" | "o"
        | "pdb" | "rlib" | "rmeta" | "appimage" | "deb" | "rpm" | "apk" | "aab" | "ipa"
        | "node" | "efi" | "drv" | "ocx" | "com" => Kind::Programs,
        "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "wim" | "esd" | "dmg"
        | "hdd" | "avhdx" | "sav" => Kind::DiskImages,
        "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" | "mdf" | "ldf" | "parquet" | "arrow"
        | "feather" | "h5" | "hdf5" | "npy" | "npz" | "pkl" | "bin" | "dat" | "pak" | "rpf"
        | "pck" | "pack" | "idx" | "log" | "bak" | "vpk" | "ucas" | "utoc" | "big" | "arc"
        | "wad" | "bsa" | "ba2" | "esm" | "esp" | "xvd" | "xvc" | "cache" | "tmp" | "ckpt"
        | "safetensors" | "gguf" | "onnx" | "pt" | "pth" => Kind::Data,
        _ => Kind::Other,
    }
}

/// The kind of `node` for coloring:
/// - inside an opaque folder (cache, build output, packages, Git, toolchain, system), that
///   folder's kind, for files and folders alike;
/// - a folder: its own name's kind, if it names one;
/// - a file: its type.
///
/// Generic names such as `build`, `out`, `bin`, `target` or `packages` count only beside a
/// project file (`Cargo.toml`, `package.json`, a `.sln`...), so a photo folder called `Build`
/// is not painted as build output.
pub fn kind_of(tree: &FileTree, node: NodeId) -> Option<Kind> {
    let entry = tree.node(node)?;
    let mut at = Some(node);
    while let Some(id) = at {
        let folder = tree.node(id)?;
        if folder.kind() == EntryKind::Directory
            && let Some(kind) = role(tree, id)
            && (kind.is_opaque() || id == node)
        {
            return Some(kind);
        }
        at = folder.parent();
    }
    (entry.kind() != EntryKind::Directory)
        .then(|| file_kind(&tree.name(node).unwrap_or_default().to_string_lossy()))
}

/// The role a folder's name gives it, with the project check for generic names.
fn role(tree: &FileTree, folder: NodeId) -> Option<Kind> {
    let entry = tree.node(folder)?;
    let name = tree.name(folder).unwrap_or_default().to_string_lossy();
    let kind = folder_kind(&name)?;
    if needs_project(&name)
        && !entry
            .parent()
            .is_some_and(|parent| looks_like_project(tree, parent))
    {
        return None;
    }
    Some(kind)
}

/// The color kind of `node`: [`kind_of`], or for a folder that names no kind, the kind of its
/// largest content (followed down the largest child, a few levels deep). A folder of game
/// archives then reads as Data, not gray.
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
        "build"
            | "out"
            | "dist"
            | "obj"
            | "bin"
            | "target"
            | "packages"
            | "vendor"
            | "go"
            | "sdk"
            | "debug"
            | "release"
            | "x64"
            | "intermediate"
            | "binaries"
            | "saved"
            | "logs"
            | "android"
    )
}

fn looks_like_project(tree: &FileTree, folder: NodeId) -> bool {
    tree.children(folder).any(|child| {
        tree.node(child).is_some_and(|_entry| {
            let name = tree
                .name(child)
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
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
                || name.ends_with(".vcxproj")
                || name.ends_with(".uproject")
                || name == "composer.json"
                || name == "gemfile"
        })
    })
}

/// Age buckets for coloring by age: label and upper bound in days. The last is "older".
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
    fn files_inherit_the_nearest_recognized_folder() {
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
        assert_eq!(
            kind_of(&tree, js),
            Some(Kind::Dependencies),
            "inside node_modules"
        );
        assert_eq!(kind_of(&tree, movie), Some(Kind::Video));
        assert_eq!(
            kind_of(&tree, plain),
            None,
            "unrecognized folders stay neutral"
        );
        assert!(Kind::Dependencies.is_reclaimable());
        let src = dir(&mut tree, NodeId::ROOT, "src");
        let logo = file(&mut tree, src, "logo.png");
        let notes = file(&mut tree, src, "README.md");
        assert_eq!(
            kind_of(&tree, src),
            Some(Kind::Code),
            "the folder names itself"
        );
        assert_eq!(
            kind_of(&tree, logo),
            Some(Kind::Images),
            "files keep their type in src"
        );
        assert_eq!(kind_of(&tree, notes), Some(Kind::Documents));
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

#[cfg(test)]
mod id_tests {
    use super::Kind;

    #[test]
    fn every_kind_has_a_unique_id_that_round_trips() {
        let mut ids: Vec<&str> = Kind::ALL.iter().map(|kind| kind.id()).collect();
        for kind in Kind::ALL {
            assert_eq!(Kind::from_id(kind.id()), Some(kind));
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Kind::ALL.len());
        assert_eq!(Kind::from_id("not-a-kind"), None);
    }
}
