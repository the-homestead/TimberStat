//! File operations for TimberStat: delete, copy, move and rename.
//!
//! Everything here is GPUI-independent and split into a plan step and an
//! execute step. Planning reads only the in-memory tree. Execution touches
//! the disk and is meant for a worker thread. Results are reports that list
//! every failed path. A partial run is never reported as success.
//!
//! No `unsafe`. The Recycle Bin call goes through the `trash` crate.

mod attributes;
mod copy;
mod create;
mod delete;
mod delete_plan;
mod disk;
mod drop;
mod duplicate;
mod link;

mod model;
mod preview;
mod rename;
mod restore;
mod shortcut;
mod sync;
mod transfer;
mod transfer_plan;

pub use attributes::{AttributeChange, Attributes, read_attributes, set_attributes};
pub use create::{create_file, create_folder, first_free_name};
pub use delete::{DeleteReport, execute_delete, execute_delete_with};
pub use delete_plan::{
    ConfirmedDelete, DeleteMode, DeletePlan, build_delete_plan, build_delete_plan_capped,
};
pub use drop::{DropRefusal, check_drop, drop_kind};
pub use duplicate::duplicate_path;
pub use link::{LinkOutcome, create_symlink};
pub use model::{Control, Failure, FailureReason, PlanError, Preview, WorkItem, classify_io};
pub use preview::{DEFAULT_PREVIEW_CAP, tree_base};
pub use rename::{RenameOutcome, rename_path, validate_name};
pub use restore::{
    BinItem, RestoreReport, execute_restore, execute_restore_with, list_recycle_bin,
};
pub use shortcut::{
    MAX_DESCRIPTION_CHARS, ShortcutOutcome, ShortcutSpec, create_shortcut, encode_lnk,
};
pub use sync::{apply_create, apply_delete, apply_duplicate, apply_moves, apply_rename};

pub use transfer::{SkipReason, Skipped, TransferReport, execute_transfer};
pub use transfer_plan::{Collision, TransferKind, TransferPlan, plan_transfer};
