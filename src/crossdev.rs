use std::io;
use std::path::Path;

#[cfg(unix)]
pub fn init(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;

    std::fs::symlink_metadata(path).map(|m| m.dev())
}

#[cfg(unix)]
pub fn is_same_device(device_id: u64, metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    metadata.dev() == device_id
}

#[cfg(not(unix))]
pub fn init(_path: &Path) -> io::Result<u64> {
    Ok(0)
}

#[cfg(not(unix))]
pub fn is_same_device(_device_id: u64, _metadata: &std::fs::Metadata) -> bool {
    true
}
