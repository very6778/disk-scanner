use crate::tree::EntryType;
use std::path::{Path, PathBuf};

pub fn classify(path: &Path) -> EntryType {
    let target = std::fs::read_link(path);
    let Ok(target) = target else {
        return EntryType::BrokenSymlink;
    };

    let resolved = resolve_target(path, &target);
    if resolved.exists() {
        EntryType::Symlink { target }
    } else {
        EntryType::BrokenSymlink
    }
}

fn resolve_target(symlink_path: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        target.to_path_buf()
    } else {
        symlink_path
            .parent()
            .map_or_else(|| target.to_path_buf(), |parent| parent.join(target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn classifies_broken_symlink() {
        use std::os::unix::fs::symlink;

        let temp_dir = tempfile::tempdir().expect("tempdir");
        let broken = temp_dir.path().join("broken-link");
        symlink(temp_dir.path().join("does-not-exist"), &broken).expect("create symlink");

        assert_eq!(classify(&broken), EntryType::BrokenSymlink);
    }
}
