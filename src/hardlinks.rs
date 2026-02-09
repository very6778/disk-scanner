use std::collections::HashSet;
use std::fs::Metadata;

#[derive(Debug, Default)]
pub struct HardLinkTracker {
    seen: HashSet<(u64, u64)>,
}

impl HardLinkTracker {
    pub fn mark_and_should_count(
        &mut self,
        metadata: &Metadata,
        count_hard_links: bool,
    ) -> (bool, bool) {
        if count_hard_links {
            return (false, true);
        }

        let Some((inode, device)) = file_identity(metadata) else {
            return (false, true);
        };

        if self.seen.insert((inode, device)) {
            (false, true)
        } else {
            (true, false)
        }
    }
}

#[cfg(unix)]
fn file_identity(metadata: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    Some((metadata.ino(), metadata.dev()))
}

#[cfg(not(unix))]
fn file_identity(_metadata: &Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn tracker_counts_when_identity_is_unknown() {
        #[cfg(not(unix))]
        {
            use super::HardLinkTracker;
            let mut tracker = HardLinkTracker::default();
            let tmp = tempfile::NamedTempFile::new().expect("tempfile");
            let metadata = std::fs::symlink_metadata(tmp.path()).expect("metadata");
            let (_, should_count) = tracker.mark_and_should_count(&metadata, false);
            assert!(should_count);
        }
    }
}
