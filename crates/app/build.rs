//! Embeds the app icon and the file details into `timberstat.exe` on Windows. GPUI loads icon
//! resource 1 for the window and taskbar; Explorer uses the same resource for the file icon.
//! Explorer shows the details under Properties, and Task Manager shows the description as the name.

use std::{env, fs, path::PathBuf};

// The installer has the same two in Cargo.toml, under `package.metadata.packager`.
const COMPANY: &str = "Homestead Systems";
const COPYRIGHT: &str = "Copyright (C) 2026 ItzDabbzz (Homestead Systems)";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let icon = manifest_dir.join("../../assets/favicon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = icon.canonicalize().expect("assets/favicon.ico exists");
    // rc.exe takes the path as a C string literal: forward slashes avoid escaping, and the
    // `\\?\` prefix from canonicalize is stripped.
    let icon = icon.display().to_string().replace('\\', "/");
    let icon = icon.trim_start_matches("//?/");
    let rc = PathBuf::from(env::var("OUT_DIR").expect("set by cargo")).join("timberstat.rc");
    fs::write(&rc, format!("1 ICON \"{icon}\"\n{}", version_info())).expect("write timberstat.rc");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("compile the icon and version resources");
}

/// The VERSIONINFO resource. Its version is the workspace version, so a release needs no edit here.
fn version_info() -> String {
    let part = |name: &str| env::var(format!("CARGO_PKG_VERSION_{name}")).expect("set by cargo");
    let numbers = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let version = env::var("CARGO_PKG_VERSION").expect("set by cargo");
    // 0x40004 is Windows NT, 0x1 an application, 0409 US English and 04b0 (1200) Unicode.
    format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "{COMPANY}"
      VALUE "FileDescription", "TimberStat"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "timberstat"
      VALUE "LegalCopyright", "{COPYRIGHT}"
      VALUE "OriginalFilename", "timberstat.exe"
      VALUE "ProductName", "TimberStat"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}
