use slotmap::{new_key_type, SlotMap};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

new_key_type! {
    pub struct NodeId;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryType {
    File,
    Directory,
    Symlink { target: PathBuf },
    BrokenSymlink,
}

#[derive(Debug, Clone)]
pub struct FileNode {
    pub name: OsString,
    pub size: u128,
    pub entry_type: EntryType,
    pub children: Vec<NodeId>,
    pub parent: Option<NodeId>,
    pub is_hard_link: bool,
}

#[derive(Debug, Clone)]
pub struct NodeInfo {
    pub id: NodeId,
    pub name: OsString,
    pub size: u128,
    pub entry_type: EntryType,
    pub parent: Option<NodeId>,
    pub is_hard_link: bool,
}

#[derive(Debug, Clone)]
pub struct RemovedSubtree {
    pub removed_node_ids: Vec<NodeId>,
    pub removed_size: u128,
    pub parent: Option<NodeId>,
}

#[derive(Debug, Clone)]
pub struct FileTree {
    nodes: SlotMap<NodeId, FileNode>,
    root: NodeId,
}

impl Default for FileTree {
    fn default() -> Self {
        Self::new()
    }
}

impl FileTree {
    pub fn new() -> Self {
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(FileNode {
            name: OsString::new(),
            size: 0,
            entry_type: EntryType::Directory,
            children: Vec::new(),
            parent: None,
            is_hard_link: false,
        });
        Self { nodes, root }
    }

    pub fn root_id(&self) -> NodeId {
        self.root
    }

    pub fn insert_node(
        &mut self,
        parent: NodeId,
        name: OsString,
        entry_type: EntryType,
        size: u128,
        is_hard_link: bool,
    ) -> NodeId {
        let id = self.nodes.insert(FileNode {
            name,
            size,
            entry_type,
            children: Vec::new(),
            parent: Some(parent),
            is_hard_link,
        });

        if let Some(parent_node) = self.nodes.get_mut(parent) {
            parent_node.children.push(id);
        }
        self.add_size_to_ancestors(Some(parent), size);
        id
    }

    pub fn add_size_to_ancestors(&mut self, mut node: Option<NodeId>, delta: u128) {
        while let Some(id) = node {
            if let Some(current) = self.nodes.get_mut(id) {
                current.size = current.size.saturating_add(delta);
                node = current.parent;
            } else {
                break;
            }
        }
    }

    pub fn subtract_size_from_ancestors(&mut self, mut node: Option<NodeId>, delta: u128) {
        while let Some(id) = node {
            if let Some(current) = self.nodes.get_mut(id) {
                current.size = current.size.saturating_sub(delta);
                node = current.parent;
            } else {
                break;
            }
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&FileNode> {
        self.nodes.get(id)
    }

    pub fn children_of(&self, id: NodeId) -> Option<&[NodeId]> {
        self.nodes.get(id).map(|n| n.children.as_slice())
    }

    pub fn iter(&self) -> impl Iterator<Item = NodeInfo> + '_ {
        self.nodes.iter().map(|(id, node)| NodeInfo {
            id,
            name: node.name.clone(),
            size: node.size,
            entry_type: node.entry_type.clone(),
            parent: node.parent,
            is_hard_link: node.is_hard_link,
        })
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn find_by_name(&self, name: &str) -> Option<NodeInfo> {
        self.iter().find(|node| node.name == OsStr::new(name))
    }

    pub fn resolve_path(&self, id: NodeId) -> Option<PathBuf> {
        let mut segments = Vec::<OsString>::new();
        let mut current = Some(id);
        while let Some(node_id) = current {
            let node = self.nodes.get(node_id)?;
            if node.parent.is_none() {
                break;
            }
            segments.push(node.name.clone());
            current = node.parent;
        }
        segments.reverse();

        let mut out = PathBuf::new();
        for segment in segments {
            out.push(segment);
        }
        Some(out)
    }

    pub fn remove_subtree(&mut self, node: NodeId) -> Option<RemovedSubtree> {
        if node == self.root {
            return None;
        }

        let parent = self.nodes.get(node)?.parent;
        let removed_size = self.nodes.get(node)?.size;

        if let Some(parent_id) = parent {
            if let Some(parent_node) = self.nodes.get_mut(parent_id) {
                parent_node.children.retain(|child| *child != node);
            }
        }

        let mut removed = Vec::new();
        let mut stack = vec![node];
        while let Some(current) = stack.pop() {
            if let Some(current_node) = self.nodes.get(current) {
                stack.extend(current_node.children.iter().copied());
                removed.push(current);
            }
        }

        for id in &removed {
            let _ = self.nodes.remove(*id);
        }

        self.subtract_size_from_ancestors(parent, removed_size);

        Some(RemovedSubtree {
            removed_node_ids: removed,
            removed_size,
            parent,
        })
    }

    pub fn total_size(&self) -> u128 {
        self.nodes.get(self.root).map_or(0, |n| n.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propagates_sizes_to_ancestors() {
        let mut tree = FileTree::new();
        let top = tree.insert_node(
            tree.root_id(),
            OsString::from("root"),
            EntryType::Directory,
            0,
            false,
        );
        let _child = tree.insert_node(top, OsString::from("file"), EntryType::File, 1024, false);

        let top_size = tree.node(top).expect("top node must exist").size;
        assert_eq!(top_size, 1024);
        assert_eq!(tree.total_size(), 1024);
    }

    #[test]
    fn resolves_path_from_name_parent_model() {
        let mut tree = FileTree::new();
        let root = tree.insert_node(
            tree.root_id(),
            OsString::from("/tmp/demo"),
            EntryType::Directory,
            0,
            false,
        );
        let child = tree.insert_node(root, OsString::from("a.txt"), EntryType::File, 1, false);

        let resolved = tree.resolve_path(child).expect("path should resolve");
        assert!(resolved.ends_with("/tmp/demo/a.txt") || resolved.ends_with("\\tmp\\demo\\a.txt"));
    }

    #[test]
    fn remove_subtree_updates_parent_sizes() {
        let mut tree = FileTree::new();
        let root = tree.insert_node(
            tree.root_id(),
            OsString::from("/root"),
            EntryType::Directory,
            10,
            false,
        );
        let child = tree.insert_node(root, OsString::from("a.txt"), EntryType::File, 15, false);

        let removed = tree.remove_subtree(child).expect("remove child");
        assert_eq!(removed.removed_size, 15);
        assert_eq!(tree.node(root).expect("root node").size, 10);
        assert_eq!(tree.total_size(), 10);
    }
}
