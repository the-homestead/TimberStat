//! Refuses archives whose links could reach outside the extraction folder.
//!
//! Every check is on the names alone, so two things that would make a name misleading are refused
//! as well: an entry stored below a link, and a target that climbs after naming a folder.

use std::collections::HashSet;
use std::path::{Component, Path};

use crate::error::{ArchiveError, ArchiveResult};
use crate::parse::{Link, ParsedEntry};

/// Checks the links among `entries`, the ones about to be extracted.
pub(crate) fn check_links(entries: &[&ParsedEntry]) -> ArchiveResult<()> {
    let links: HashSet<Vec<String>> = entries
        .iter()
        .filter(|entry| matches!(entry.link, Some(Link::Symbolic(_))))
        .map(|entry| parts(&entry.path))
        .collect();
    for entry in entries {
        let inside = match &entry.link {
            None => true,
            Some(Link::Symbolic(target)) => symlink_stays_inside(&entry.path, target),
            Some(Link::Hard(target)) => hard_link_stays_inside(target),
        };
        if !inside {
            return Err(ArchiveError::UnsafeEntry(format!(
                "{:?} is a link that could lead outside the destination",
                entry.path
            )));
        }
        if links.is_empty() {
            continue;
        }
        let path = parts(&entry.path);
        if (1..path.len()).any(|length| links.contains(&path[..length])) {
            return Err(ArchiveError::UnsafeEntry(format!(
                "{:?} would be written through a link",
                entry.path
            )));
        }
    }
    Ok(())
}

/// The named folders of a member path. Case is folded because Windows ignores it.
fn parts(path: &str) -> Vec<String> {
    path.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_lowercase)
        .collect()
}

/// A symbolic link resolves from the folder that holds it.
fn symlink_stays_inside(member: &str, target: &str) -> bool {
    // tar prints "name -> target", so a second arrow leaves the real target unknown.
    if target.contains(" -> ") {
        return false;
    }
    let target = target.replace('\\', "/");
    let mut depth = parts(member).len().saturating_sub(1);
    let mut named = false;
    for component in Path::new(&target).components() {
        match component {
            Component::Normal(_) => named = true,
            Component::CurDir => {}
            Component::ParentDir if !named && depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// A hard link names another member, counted from the top of the archive.
fn hard_link_stays_inside(target: &str) -> bool {
    !target.contains(" link to ")
        && Path::new(&target.replace('\\', "/"))
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, link: Option<Link>) -> ParsedEntry {
        ParsedEntry {
            path: path.into(),
            size: None,
            packed: None,
            directory: false,
            encrypted: false,
            link,
        }
    }

    fn symbolic(path: &str, target: &str) -> ParsedEntry {
        entry(path, Some(Link::Symbolic(target.into())))
    }

    fn allowed(entries: &[ParsedEntry]) -> bool {
        check_links(&entries.iter().collect::<Vec<_>>()).is_ok()
    }

    #[test]
    fn links_that_stay_inside_are_allowed() {
        assert!(allowed(&[
            entry("lib/libz.so.1", None),
            symbolic("lib/libz.so", "libz.so.1"),
            symbolic("bin/tool", "../lib/tool"),
            symbolic("./here", "."),
            entry("copy", Some(Link::Hard("lib/libz.so.1".into()))),
        ]));
    }

    #[test]
    fn symbolic_links_that_lead_outside_are_refused() {
        for (path, target) in [
            ("a", "../out"),
            ("./a", "../out"),
            ("d/a", "../../out"),
            ("a", "/etc"),
            ("a", r"..\out"),
            ("d/a", "sub/../../.."),
            ("a", "b -> ../out"),
        ] {
            assert!(!allowed(&[symbolic(path, target)]), "{path} -> {target}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_link_to_another_drive_is_refused() {
        assert!(!allowed(&[symbolic("a", r"C:\Windows")]));
    }

    #[test]
    fn hard_links_that_lead_outside_are_refused() {
        for target in ["../out", "/etc/passwd", "d/../../out"] {
            assert!(!allowed(&[entry("a", Some(Link::Hard(target.into())))]));
        }
    }

    #[test]
    fn an_entry_below_a_link_is_refused_in_any_order_or_case() {
        let link = symbolic("dir", "other");
        let file = entry("DIR/file", None);
        assert!(!allowed(&[link.clone(), file.clone()]));
        assert!(!allowed(&[file, link.clone()]));
        assert!(allowed(&[link, entry("directory/file", None)]));
    }
}
