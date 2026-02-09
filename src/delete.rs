use crate::errors::DeleteError;
use crate::tree::{FileTree, NodeId};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct DeleteFailure {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Default, Clone)]
pub struct DeleteResult {
    pub deleted_count: u64,
    pub failed: Vec<DeleteFailure>,
}

pub fn delete_nodes(nodes: &[NodeId], tree: &FileTree) -> Result<DeleteResult, DeleteError> {
    #[cfg(not(feature = "trash-support"))]
    {
        let _ = nodes;
        let _ = tree;
        return Err(DeleteError::Unsupported);
    }

    #[cfg(feature = "trash-support")]
    {
        let mut result = DeleteResult::default();

        for node in nodes {
            let path = tree
                .resolve_path(*node)
                .ok_or(DeleteError::NodePathUnavailable)?;

            match trash::delete(&path) {
                Ok(()) => {
                    result.deleted_count += 1;
                }
                Err(err) => {
                    result.failed.push(DeleteFailure {
                        path,
                        message: err.to_string(),
                    });
                }
            }
        }

        Ok(result)
    }
}
