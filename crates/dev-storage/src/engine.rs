//! Convert a scanned tree into a review-only developer storage report.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use timberstat_filesystem::{EntryKind, FileTree, NodeId};
use timberstat_storage_insights::{
    Category, InsightAction, InsightItem, ReclaimableBasis, default_risk,
};

use crate::{
    DevLocationSet, DevStorageReport, HistoryStatus, IssueKind, ReportIssue,
    model::{CategoryTotal, DirectoryDistribution},
    patterns,
    tree::TreeIndex,
};

/// Analyse with the current platform's known cache and Docker/WSL locations.
pub fn analyse(tree: &FileTree, scan_root: &Path) -> DevStorageReport {
    analyse_with_locations(tree, scan_root, &DevLocationSet::platform_defaults())
}

/// Analyse with explicit locations for deterministic synthetic-tree use.
/// The tree must already be rolled up by the scanner. No disk traversal occurs.
///
/// One depth-first pass: each folder carries its own path, so a path is built once per folder
/// and only for the few files a rule could match. A claimed folder (a build output, cache or
/// known location) is one report item; its contents are only checked for unreadable entries.
pub fn analyse_with_locations(
    tree: &FileTree,
    scan_root: &Path,
    locations: &DevLocationSet,
) -> DevStorageReport {
    let index = TreeIndex::new(tree, scan_root);
    let mut found = Found::default();
    let mut pending: Vec<(NodeId, PathBuf)> = vec![(index.root(), scan_root.to_path_buf())];
    while let Some((id, path)) = pending.pop() {
        if index.node(id).is_unreadable() {
            found.unreadable(path.clone());
        }
        if classify_directory(&index, id, &path, locations, &mut found) {
            for below in index.unreadable_below(id) {
                found.unreadable(index.path_of(below));
            }
            continue;
        }
        for child in index.children(id) {
            let node = index.node(child);
            match node.kind() {
                EntryKind::Directory => pending.push((child, path.join(index.name(child)))),
                kind => {
                    if node.is_unreadable() {
                        found.unreadable(path.join(index.name(child)));
                    }
                    if kind == EntryKind::File {
                        classify_file(&index, child, &path, locations, &mut found);
                    }
                }
            }
        }
    }

    let Found {
        mut items,
        mut issues,
        covered_locations,
    } = found;
    for (position, location) in locations.locations().iter().enumerate() {
        if !covered_locations.contains(&position) {
            issues.push(ReportIssue {
                kind: IssueKind::UnknownLocation,
                path: location.display_path.clone(),
                message: format!(
                    "{} was not represented in the scanned tree; existence and size are unknown",
                    location.label
                ),
            });
        }
    }

    items.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.category.cmp(&right.category))
    });
    issues.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.kind.cmp(&right.kind))
    });
    let category_totals = category_totals(&items);
    let directory_distribution = directory_distribution(&index);
    DevStorageReport {
        scan_root: scan_root.to_path_buf(),
        items,
        category_totals,
        directory_distribution,
        issues,
        historical_growth: HistoryStatus::NotAvailable,
    }
}

/// What the pass has found so far.
#[derive(Default)]
struct Found {
    items: Vec<InsightItem>,
    issues: Vec<ReportIssue>,
    covered_locations: BTreeSet<usize>,
}

impl Found {
    fn unreadable(&mut self, path: PathBuf) {
        self.issues.push(ReportIssue {
            kind: IssueKind::Unreadable,
            path,
            message:
                "the scanner could not completely read this location; its size may be incomplete"
                    .to_string(),
        });
    }
}

/// Classifies one folder. Returns true when the folder is claimed as a single item, so the
/// pass does not look inside it again.
fn classify_directory(
    index: &TreeIndex<'_>,
    id: NodeId,
    path: &Path,
    locations: &DevLocationSet,
    found: &mut Found,
) -> bool {
    if index.has_marker(id, ".git") {
        found.items.push(directory_item(
            index,
            id,
            path,
            Category::GitRepositories,
            "directory contains a .git directory or worktree file; repository size is informational".to_string(),
            true,
        ));
    }

    if let Some((position, location)) = locations.directory_match(path) {
        found.covered_locations.insert(position);
        found.items.push(directory_item(
            index,
            id,
            path,
            location.role.category(),
            format!("inside or at {}", location.label),
            false,
        ));
        return true;
    }

    let Some((category, reason)) = directory_match(index, id, path) else {
        return false;
    };
    // A detected build/cache root is one atomic report item. Nested output is
    // sized by that root rather than emitted again as duplicate candidates.
    found
        .items
        .push(directory_item(index, id, path, category, reason, false));
    true
}

fn directory_match(index: &TreeIndex<'_>, id: NodeId, path: &Path) -> Option<(Category, String)> {
    let node = index.node(id);
    let name = index.name(id);
    if patterns::name_is(name, "node_modules") {
        return Some((
            Category::NodeModules,
            "directory is named node_modules".to_string(),
        ));
    }
    if patterns::name_is(name, "target")
        && index.has_file_marker(id, "CACHEDIR.TAG")
        && node
            .parent()
            .is_some_and(|parent| index.has_file_marker(parent, "Cargo.toml"))
    {
        return Some((
            Category::CargoTargetDirectories,
            "target contains CACHEDIR.TAG and its sibling Cargo.toml identifies the Cargo workspace".to_string(),
        ));
    }
    if index.has_file_marker(id, "pyvenv.cfg") {
        return Some((
            Category::PythonVirtualEnvironments,
            "directory contains pyvenv.cfg".to_string(),
        ));
    }
    if index.has_file_marker(id, "CMakeCache.txt") {
        return Some((
            Category::CMakeBuildDirectories,
            "directory contains CMakeCache.txt".to_string(),
        ));
    }
    if patterns::is_yarn_project_cache(path) {
        return Some((
            Category::YarnCaches,
            "directory is the cache inside a .yarn directory".to_string(),
        ));
    }
    if patterns::is_visual_studio_directory(name) && index.has_visual_studio_context(id) {
        return Some((
            Category::VisualStudioBuildArtifacts,
            "Visual Studio output directory with a solution or project marker in its parent or grandparent".to_string(),
        ));
    }
    if patterns::is_rust_artifact_directory(name) && index.contains_rust_artifact(id) {
        return Some((
            Category::RustBuildArtifacts,
            "Rust build-output directory contains .rlib or .rmeta artifacts and is outside a recognized Cargo target".to_string(),
        ));
    }
    None
}

/// Classifies one file in `dir`. The file's path is built only when a rule matched or a
/// path rule could: known file locations and Docker/WSL disks are checked by name first.
fn classify_file(
    index: &TreeIndex<'_>,
    id: NodeId,
    dir: &Path,
    locations: &DevLocationSet,
    found: &mut Found,
) {
    let name = index.name(id);
    if locations.may_name_file(name) || patterns::extension_in(name, &["vhdx"]) {
        let path = dir.join(name);
        if let Some((position, location)) = locations.file_match(&path) {
            found.covered_locations.insert(position);
            let reason = format!("exactly matches {}", location.label);
            let category = location.role.category();
            found
                .items
                .push(file_item(index, id, path, category, reason));
            return;
        }
        if patterns::is_docker_or_wsl_disk(&path) {
            found.items.push(file_item(
                index,
                id,
                path,
                Category::DockerStorage,
                "VHDX path has Docker Desktop or WSL package markers; size is read from the scan only"
                    .to_string(),
            ));
            return;
        }
    }
    if patterns::is_vm_image(name) {
        found.items.push(file_item(
            index,
            id,
            dir.join(name),
            Category::VmImages,
            "file has a virtual-machine disk extension".to_string(),
        ));
    } else if patterns::is_rust_artifact(name) {
        found.items.push(file_item(
            index,
            id,
            dir.join(name),
            Category::RustBuildArtifacts,
            "standalone .rlib or .rmeta Rust build artifact".to_string(),
        ));
    }
}

fn directory_item(
    index: &TreeIndex<'_>,
    id: NodeId,
    path: &Path,
    category: Category,
    reason: String,
    informational: bool,
) -> InsightItem {
    let totals = index.node(id).totals();
    let allocated = totals.physical_known.then_some(totals.physical);
    make_item(
        id,
        path.to_path_buf(),
        category,
        reason,
        totals.logical,
        allocated,
        informational,
    )
}

fn file_item(
    index: &TreeIndex<'_>,
    id: NodeId,
    path: PathBuf,
    category: Category,
    reason: String,
) -> InsightItem {
    let node = index.node(id);
    make_item(
        id,
        path,
        category,
        reason,
        node.logical_size(),
        node.physical_size(),
        false,
    )
}

fn make_item(
    id: NodeId,
    path: PathBuf,
    category: Category,
    reason: String,
    logical: u64,
    allocated: Option<u64>,
    informational: bool,
) -> InsightItem {
    let (reclaimable, basis) = if informational {
        (0, ReclaimableBasis::InformationalOnly)
    } else {
        allocated.map_or(
            (logical, ReclaimableBasis::LogicalUpperBound),
            |allocated| (allocated, ReclaimableBasis::Allocated),
        )
    };
    InsightItem {
        category,
        path,
        node_id: id,
        reason,
        logical_size: logical,
        allocated_size: allocated,
        reclaimable_size: reclaimable,
        reclaimable_basis: basis,
        risk: default_risk(category),
        action: InsightAction::ReviewOnly,
    }
}

fn category_totals(items: &[InsightItem]) -> BTreeMap<Category, CategoryTotal> {
    let mut totals = BTreeMap::new();
    for item in items {
        let total: &mut CategoryTotal = totals.entry(item.category).or_default();
        total.item_count = total.item_count.saturating_add(1);
        total.logical_size = total.logical_size.saturating_add(item.logical_size);
        total.allocated_size = match (total.allocated_size, item.allocated_size) {
            (Some(current), Some(additional)) => Some(current.saturating_add(additional)),
            _ => None,
        };
    }
    totals
}

fn directory_distribution(index: &TreeIndex<'_>) -> Vec<DirectoryDistribution> {
    let mut distribution: Vec<_> = index
        .children(index.root())
        .filter(|id| index.node(*id).kind() == EntryKind::Directory)
        .map(|id| {
            let node = index.node(id);
            let totals = node.totals();
            DirectoryDistribution {
                path: index.scan_root().join(index.name(id)),
                logical_size: totals.logical,
                allocated_size: totals.physical_known.then_some(totals.physical),
                complete: totals.complete,
            }
        })
        .collect();
    distribution.sort_by(|left, right| {
        right
            .logical_size
            .cmp(&left.logical_size)
            .then_with(|| left.path.cmp(&right.path))
    });
    distribution
}
