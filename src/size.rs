use std::fs::Metadata;
use std::path::Path;

const DEFAULT_DIR_INODE_SIZE: u128 = 4096;
#[cfg(windows)]
const DEFAULT_WINDOWS_CLUSTER_SIZE: u128 = 4096;

pub fn compute_entry_size(
    path: &Path,
    metadata: &Metadata,
    apparent_size: bool,
    include_dir_inode_size: bool,
) -> u128 {
    if metadata.file_type().is_dir() {
        return if include_dir_inode_size {
            directory_inode_size(path, metadata)
        } else {
            0
        };
    }

    if apparent_size {
        return metadata.len() as u128;
    }

    size_on_disk(path, metadata)
}

#[cfg(unix)]
fn size_on_disk(_path: &Path, metadata: &Metadata) -> u128 {
    use std::os::unix::fs::MetadataExt;

    (metadata.blocks() as u128) * 512
}

#[cfg(windows)]
fn size_on_disk(_path: &Path, metadata: &Metadata) -> u128 {
    let size = metadata.len() as u128;
    if size == 0 {
        0
    } else {
        round_up(size, DEFAULT_WINDOWS_CLUSTER_SIZE)
    }
}

#[cfg(not(any(unix, windows)))]
fn size_on_disk(_path: &Path, metadata: &Metadata) -> u128 {
    metadata.len() as u128
}

fn directory_inode_size(_path: &Path, metadata: &Metadata) -> u128 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        let by_blocks = (metadata.blocks() as u128) * 512;
        return by_blocks.max(DEFAULT_DIR_INODE_SIZE);
    }

    #[cfg(windows)]
    {
        let size = metadata.len() as u128;
        return size.max(DEFAULT_DIR_INODE_SIZE);
    }

    #[cfg(not(any(unix, windows)))]
    {
        DEFAULT_DIR_INODE_SIZE
    }
}

#[cfg(windows)]
fn round_up(value: u128, base: u128) -> u128 {
    if value == 0 {
        return 0;
    }
    ((value + base - 1) / base) * base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_inode_size_is_non_zero_when_enabled() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let metadata = std::fs::symlink_metadata(temp_dir.path()).expect("metadata");

        let size = compute_entry_size(temp_dir.path(), &metadata, false, true);
        assert!(size > 0);
    }

    #[test]
    fn directory_inode_size_is_zero_when_disabled() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let metadata = std::fs::symlink_metadata(temp_dir.path()).expect("metadata");

        let size = compute_entry_size(temp_dir.path(), &metadata, false, false);
        assert_eq!(size, 0);
    }
}
