//! File-name and path heuristics used after structural marker checks. Every test compares the
//! name in place, ignoring ASCII case, so no lowercase copy is made per entry.

use std::{ffi::OsStr, path::Path};

/// True when `name` equals `wanted`, ignoring ASCII case.
pub(crate) fn name_is(name: &OsStr, wanted: &str) -> bool {
    name.to_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
}

/// True when `name` is one of `wanted`, ignoring ASCII case.
fn name_in(name: &OsStr, wanted: &[&str]) -> bool {
    name.to_str()
        .is_some_and(|name| wanted.iter().any(|w| name.eq_ignore_ascii_case(w)))
}

/// True when the extension of `name` (without its dot) is one of `wanted`, ignoring ASCII case.
pub(crate) fn extension_in(name: &OsStr, wanted: &[&str]) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| name_in(extension, wanted))
}

pub(crate) fn is_vm_image(name: &OsStr) -> bool {
    extension_in(name, &["vhd", "vhdx", "vmdk", "qcow2", "vdi"])
}

pub(crate) fn is_rust_artifact(name: &OsStr) -> bool {
    extension_in(name, &["rlib", "rmeta"])
}

pub(crate) fn is_rust_artifact_directory(name: &OsStr) -> bool {
    name_in(
        name,
        &["debug", "release", "deps", "incremental", ".fingerprint"],
    )
}

pub(crate) fn is_visual_studio_directory(name: &OsStr) -> bool {
    name_in(
        name,
        &[".vs", "bin", "obj", "debug", "release", "x64", "win32"],
    )
}

pub(crate) fn has_visual_studio_project_extension(name: &OsStr) -> bool {
    extension_in(name, &["sln", "csproj", "vcxproj", "fsproj"])
}

pub(crate) fn is_yarn_project_cache(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name_is(name, "cache"))
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name_is(name, ".yarn"))
}

/// Recognize Docker Desktop and WSL virtual disks by path as well as by the
/// explicitly registered known locations. No file is opened by this check.
pub(crate) fn is_docker_or_wsl_disk(path: &Path) -> bool {
    if !path
        .file_name()
        .is_some_and(|name| extension_in(name, &["vhdx"]))
    {
        return false;
    }
    let has = |wanted: &str| {
        path.components()
            .any(|component| name_is(component.as_os_str(), wanted))
    };
    let docker_wsl = has("docker") && has("wsl");
    let wsl_package = has("packages") && has("localstate");
    let named_docker_disk = path
        .file_name()
        .is_some_and(|name| name_in(name, &["docker_data.vhdx", "dockerdesktop.vhdx"]));
    docker_wsl || wsl_package || (named_docker_disk && has("dockerdesktop"))
}
