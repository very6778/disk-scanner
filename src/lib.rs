mod crossdev;
mod delete;
mod errors;
mod hardlinks;
mod platform;
mod progress;
mod scanner;
mod size;
mod symlinks;
mod tree;
mod ui;
mod volume;

pub use crate::delete::{delete_nodes, DeleteFailure, DeleteResult};
pub use crate::errors::{install_panic_log_hook, DeleteError, ScanError, ScanErrorKind};
pub use crate::progress::ScanProgress;
pub use crate::scanner::{scan, ScanHandle, ScanOptions, ScanResult, ScanStats};
pub use crate::tree::{EntryType, FileNode, FileTree, NodeId};
pub use crate::ui::{
    build_ui_snapshot, delete_by_stable_ids, get_node, list_children, resolve_stable_id,
    scan_errors_for_ui, EntryTypeDto, StableId, UiDeleteSummary, UiErrorItem, UiErrorKind,
    UiListOptions, UiNodeDto, UiNodeRef, UiOrder, UiSnapshot, UiSnapshotMeta, UiSortKey,
};
pub use crate::volume::{compare_usage, get_volume_info, UsageBreakdown, VolumeError, VolumeInfo};
