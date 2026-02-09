use crate::delete::{delete_nodes, DeleteFailure};
use crate::errors::ScanErrorKind;
use crate::scanner::{ScanResult, ScanStats};
use crate::tree::{EntryType, FileTree, NodeId};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

pub type StableId = u128;

#[derive(Debug, Clone)]
pub struct UiSnapshot {
    tree: FileTree,
    id_map: HashMap<StableId, NodeId>,
    reverse_map: HashMap<NodeId, StableId>,
    root_ids: Vec<StableId>,
    generated_at: SystemTime,
    stats: ScanStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSnapshotMeta {
    pub root_ids: Vec<StableId>,
    pub total_size: u128,
    pub entries_scanned: u64,
    pub error_count: u64,
    pub generated_at_unix_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiNodeRef {
    pub id: StableId,
    pub name: String,
    pub size_bytes: u128,
    pub entry_type: EntryTypeDto,
    pub child_count: u32,
    pub is_hard_link: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiNodeDto {
    pub id: StableId,
    pub parent_id: Option<StableId>,
    pub name: String,
    pub path: String,
    pub size_bytes: u128,
    pub entry_type: EntryTypeDto,
    pub child_count: u32,
    pub is_hard_link: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct UiListOptions {
    pub sort: UiSortKey,
    pub order: UiOrder,
    pub limit: Option<usize>,
    pub offset: usize,
    pub include_files: bool,
    pub include_dirs: bool,
    pub include_symlinks: bool,
}

impl Default for UiListOptions {
    fn default() -> Self {
        Self {
            sort: UiSortKey::Size,
            order: UiOrder::Desc,
            limit: None,
            offset: 0,
            include_files: true,
            include_dirs: true,
            include_symlinks: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum UiSortKey {
    Size,
    Name,
    ChildrenCount,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum UiOrder {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EntryTypeDto {
    File,
    Directory,
    Symlink,
    BrokenSymlink,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum UiErrorKind {
    InvalidInput,
    PermissionDenied,
    Io,
    Cancelled,
    Panic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiErrorItem {
    pub kind: UiErrorKind,
    pub path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct UiDeleteSummary {
    pub deleted: u64,
    pub failed: Vec<DeleteFailure>,
    pub affected_ancestors: Vec<StableId>,
}

impl UiSnapshot {
    pub fn tree(&self) -> &FileTree {
        &self.tree
    }

    pub fn stats(&self) -> &ScanStats {
        &self.stats
    }

    pub fn root_ids(&self) -> &[StableId] {
        &self.root_ids
    }

    pub fn generated_at(&self) -> SystemTime {
        self.generated_at
    }

    pub fn meta(&self) -> UiSnapshotMeta {
        let generated_at_unix_seconds = self
            .generated_at
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());

        UiSnapshotMeta {
            root_ids: self.root_ids.clone(),
            total_size: self.stats.total_size,
            entries_scanned: self.stats.entries_scanned,
            error_count: self.stats.error_count,
            generated_at_unix_seconds,
        }
    }
}

pub fn build_ui_snapshot(scan: &ScanResult) -> UiSnapshot {
    let tree = scan.tree.clone();
    let mut id_map = HashMap::<StableId, NodeId>::new();
    let mut reverse_map = HashMap::<NodeId, StableId>::new();
    let mut root_ids = Vec::<StableId>::new();

    for node in tree.iter() {
        let path = tree.resolve_path(node.id).unwrap_or_default();
        let stable_id = stable_id_for_path(&path, &node.entry_type);

        id_map.insert(stable_id, node.id);
        reverse_map.insert(node.id, stable_id);

        if node.parent == Some(tree.root_id()) {
            root_ids.push(stable_id);
        }
    }

    UiSnapshot {
        tree,
        id_map,
        reverse_map,
        root_ids,
        generated_at: SystemTime::now(),
        stats: scan.stats.clone(),
    }
}

pub fn list_children(snapshot: &UiSnapshot, parent: StableId, opts: &UiListOptions) -> Vec<UiNodeRef> {
    let Some(parent_id) = snapshot.id_map.get(&parent).copied() else {
        return Vec::new();
    };

    let Some(children) = snapshot.tree.children_of(parent_id) else {
        return Vec::new();
    };

    let mut rows = children
        .iter()
        .filter_map(|child| {
            let node = snapshot.tree.node(*child)?;
            if !matches_filters(&node.entry_type, opts) {
                return None;
            }
            let stable_id = snapshot.reverse_map.get(child).copied()?;
            Some(UiNodeRef {
                id: stable_id,
                name: node.name.to_string_lossy().to_string(),
                size_bytes: node.size,
                entry_type: (&node.entry_type).into(),
                child_count: node.children.len() as u32,
                is_hard_link: node.is_hard_link,
            })
        })
        .collect::<Vec<_>>();

    rows.sort_by(|a, b| compare_refs(a, b, opts.sort, opts.order));

    let iter = rows.into_iter().skip(opts.offset);
    match opts.limit {
        Some(limit) => iter.take(limit).collect(),
        None => iter.collect(),
    }
}

pub fn get_node(snapshot: &UiSnapshot, id: StableId) -> Option<UiNodeDto> {
    let node_id = snapshot.id_map.get(&id).copied()?;
    let node = snapshot.tree.node(node_id)?;
    let path = snapshot.tree.resolve_path(node_id).unwrap_or_default();

    Some(UiNodeDto {
        id,
        parent_id: node
            .parent
            .and_then(|parent| snapshot.reverse_map.get(&parent).copied()),
        name: node.name.to_string_lossy().to_string(),
        path: path.to_string_lossy().to_string(),
        size_bytes: node.size,
        entry_type: (&node.entry_type).into(),
        child_count: node.children.len() as u32,
        is_hard_link: node.is_hard_link,
    })
}

pub fn resolve_stable_id(snapshot: &UiSnapshot, id: StableId) -> Option<NodeId> {
    snapshot.id_map.get(&id).copied()
}

pub fn delete_by_stable_ids(ids: &[StableId], snapshot: &mut UiSnapshot) -> Result<UiDeleteSummary, crate::DeleteError> {
    let selected = normalize_selection(&snapshot.tree, &snapshot.id_map, ids);
    if selected.is_empty() {
        return Ok(UiDeleteSummary {
            deleted: 0,
            failed: Vec::new(),
            affected_ancestors: Vec::new(),
        });
    }

    let selected_paths = selected
        .iter()
        .filter_map(|node_id| snapshot.tree.resolve_path(*node_id).map(|path| (*node_id, path)))
        .collect::<Vec<_>>();

    let delete_result = delete_nodes(&selected, &snapshot.tree)?;
    let failed_paths = delete_result
        .failed
        .iter()
        .map(|f| f.path.clone())
        .collect::<HashSet<_>>();

    let successful_nodes = selected_paths
        .into_iter()
        .filter_map(|(node_id, path)| {
            if failed_paths.contains(&path) {
                None
            } else {
                Some(node_id)
            }
        })
        .collect::<Vec<_>>();

    let mut affected = BTreeSet::<StableId>::new();

    for node_id in successful_nodes {
        if snapshot.tree.node(node_id).is_none() {
            continue;
        }

        if let Some(removed) = snapshot.tree.remove_subtree(node_id) {
            for removed_id in removed.removed_node_ids {
                if let Some(stable_id) = snapshot.reverse_map.remove(&removed_id) {
                    snapshot.id_map.remove(&stable_id);
                }
            }

            if let Some(parent_id) = removed.parent {
                if let Some(stable_id) = snapshot.reverse_map.get(&parent_id).copied() {
                    affected.insert(stable_id);
                }
            }
        }
    }

    snapshot.root_ids = snapshot
        .tree
        .children_of(snapshot.tree.root_id())
        .map(|children| {
            children
                .iter()
                .filter_map(|id| snapshot.reverse_map.get(id).copied())
                .collect()
        })
        .unwrap_or_default();

    recalculate_stats(snapshot);

    Ok(UiDeleteSummary {
        deleted: delete_result.deleted_count,
        failed: delete_result.failed,
        affected_ancestors: affected.into_iter().collect(),
    })
}

pub fn scan_errors_for_ui(scan: &ScanResult, max: usize) -> Vec<UiErrorItem> {
    scan.errors
        .iter()
        .take(max)
        .map(|err| UiErrorItem {
            kind: err.kind().into(),
            path: err.path().map(|p| p.to_string_lossy().to_string()),
            message: err.to_string(),
        })
        .collect()
}

fn recalculate_stats(snapshot: &mut UiSnapshot) {
    let mut file_count = 0_u64;
    let mut dir_count = 0_u64;
    let mut symlink_count = 0_u64;
    let mut broken_symlink_count = 0_u64;

    for node in snapshot.tree.iter() {
        if node.id == snapshot.tree.root_id() {
            continue;
        }

        match node.entry_type {
            EntryType::File => file_count += 1,
            EntryType::Directory => dir_count += 1,
            EntryType::Symlink { .. } => symlink_count += 1,
            EntryType::BrokenSymlink => broken_symlink_count += 1,
        }
    }

    snapshot.stats.total_size = snapshot.tree.total_size();
    snapshot.stats.entries_scanned = snapshot.tree.node_count().saturating_sub(1) as u64;
    snapshot.stats.file_count = file_count;
    snapshot.stats.dir_count = dir_count;
    snapshot.stats.symlink_count = symlink_count;
    snapshot.stats.broken_symlink_count = broken_symlink_count;
}

fn normalize_selection(
    tree: &FileTree,
    id_map: &HashMap<StableId, NodeId>,
    ids: &[StableId],
) -> Vec<NodeId> {
    let mut selected = ids
        .iter()
        .filter_map(|stable| id_map.get(stable).copied())
        .collect::<Vec<_>>();

    selected.sort_by_key(|id| depth_of(tree, *id));
    selected.dedup();

    let mut roots = Vec::<NodeId>::new();
    for candidate in selected {
        if roots
            .iter()
            .any(|existing| is_ancestor(tree, *existing, candidate))
        {
            continue;
        }
        roots.push(candidate);
    }

    roots
}

fn depth_of(tree: &FileTree, mut id: NodeId) -> usize {
    let mut depth = 0;
    while let Some(node) = tree.node(id) {
        if let Some(parent) = node.parent {
            depth += 1;
            id = parent;
        } else {
            break;
        }
    }
    depth
}

fn is_ancestor(tree: &FileTree, ancestor: NodeId, mut node: NodeId) -> bool {
    while let Some(current) = tree.node(node) {
        if current.parent == Some(ancestor) {
            return true;
        }
        let Some(parent) = current.parent else {
            return false;
        };
        node = parent;
    }
    false
}

fn compare_refs(a: &UiNodeRef, b: &UiNodeRef, sort: UiSortKey, order: UiOrder) -> Ordering {
    let ordering = match sort {
        UiSortKey::Size => a.size_bytes.cmp(&b.size_bytes),
        UiSortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        UiSortKey::ChildrenCount => a.child_count.cmp(&b.child_count),
    };

    match order {
        UiOrder::Asc => ordering,
        UiOrder::Desc => ordering.reverse(),
    }
}

fn matches_filters(entry_type: &EntryType, opts: &UiListOptions) -> bool {
    match entry_type {
        EntryType::File => opts.include_files,
        EntryType::Directory => opts.include_dirs,
        EntryType::Symlink { .. } | EntryType::BrokenSymlink => opts.include_symlinks,
    }
}

fn stable_id_for_path(path: &Path, entry_type: &EntryType) -> StableId {
    const FNV_OFFSET: u128 = 0x6c62272e07bb014262b821756295c58d;
    const FNV_PRIME: u128 = 0x0000000001000000000000000000013b;

    let mut hash = FNV_OFFSET;

    for b in path.as_os_str().as_encoded_bytes() {
        hash ^= *b as u128;
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    hash ^= 0xff;
    hash = hash.wrapping_mul(FNV_PRIME);

    let type_tag = match entry_type {
        EntryType::File => 1_u8,
        EntryType::Directory => 2_u8,
        EntryType::Symlink { .. } => 3_u8,
        EntryType::BrokenSymlink => 4_u8,
    };

    hash ^= type_tag as u128;
    hash = hash.wrapping_mul(FNV_PRIME);

    if hash == 0 { 1 } else { hash }
}

impl From<&EntryType> for EntryTypeDto {
    fn from(value: &EntryType) -> Self {
        match value {
            EntryType::File => Self::File,
            EntryType::Directory => Self::Directory,
            EntryType::Symlink { .. } => Self::Symlink,
            EntryType::BrokenSymlink => Self::BrokenSymlink,
        }
    }
}

impl From<ScanErrorKind> for UiErrorKind {
    fn from(value: ScanErrorKind) -> Self {
        match value {
            ScanErrorKind::InvalidInput => Self::InvalidInput,
            ScanErrorKind::PermissionDenied => Self::PermissionDenied,
            ScanErrorKind::Io => Self::Io,
            ScanErrorKind::Cancelled => Self::Cancelled,
            ScanErrorKind::Panic => Self::Panic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scan, ScanOptions};

    #[test]
    fn stable_ids_are_deterministic_for_same_tree() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::write(root.join("a.txt"), b"x").expect("write");

        let roots = vec![root.as_path()];
        let first = scan(
            &roots,
            ScanOptions {
                apparent_size: true,
                include_dir_inode_size: false,
                ..ScanOptions::default()
            },
        )
        .result
        .join()
        .expect("join")
        .expect("scan");

        let second = scan(
            &roots,
            ScanOptions {
                apparent_size: true,
                include_dir_inode_size: false,
                ..ScanOptions::default()
            },
        )
        .result
        .join()
        .expect("join")
        .expect("scan");

        let snap_a = build_ui_snapshot(&first);
        let snap_b = build_ui_snapshot(&second);

        let a = snap_a
            .tree
            .find_by_name("a.txt")
            .and_then(|n| snap_a.reverse_map.get(&n.id).copied())
            .expect("a id");
        let b = snap_b
            .tree
            .find_by_name("a.txt")
            .and_then(|n| snap_b.reverse_map.get(&n.id).copied())
            .expect("b id");

        assert_eq!(a, b);
    }
}
