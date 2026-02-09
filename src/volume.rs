use crate::scanner::ScanResult;
use std::path::{Path, PathBuf};
use sysinfo::Disks;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub queried_path: PathBuf,
    pub mount_point: PathBuf,
    pub name: String,
    pub file_system: String,
    pub total_bytes: u128,
    pub available_bytes: u128,
    pub used_bytes: u128,
    pub available_important_bytes: Option<u128>,
    pub available_opportunistic_bytes: Option<u128>,
}

#[derive(Debug, Clone)]
pub struct UsageBreakdown {
    pub os_used_bytes: u128,
    pub scanned_bytes: u128,
    pub accounted_bytes: u128,
    pub system_and_restricted_bytes: u128,
    pub overlap_bytes: u128,
}

#[derive(Debug, Error)]
pub enum VolumeError {
    #[error("volume could not be detected for path: {path}")]
    NotFound { path: PathBuf },
}

pub fn get_volume_info(path: &Path) -> Result<VolumeInfo, VolumeError> {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let disks = Disks::new_with_refreshed_list();

    let selected = disks
        .iter()
        .filter(|disk| canonical.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .ok_or_else(|| VolumeError::NotFound {
            path: canonical.clone(),
        })?;

    let total = selected.total_space() as u128;
    let available = selected.available_space() as u128;
    let used = total.saturating_sub(available);

    let (important, opportunistic) = macos_capacity_hints(available);

    Ok(VolumeInfo {
        queried_path: canonical,
        mount_point: selected.mount_point().to_path_buf(),
        name: selected.name().to_string_lossy().to_string(),
        file_system: selected.file_system().to_string_lossy().to_string(),
        total_bytes: total,
        available_bytes: available,
        used_bytes: used,
        available_important_bytes: important,
        available_opportunistic_bytes: opportunistic,
    })
}

pub fn compare_usage(scan: &ScanResult, volume: &VolumeInfo) -> UsageBreakdown {
    let scanned = scan.stats.total_size;
    let os_used = volume.used_bytes;
    let (accounted, system_and_restricted, overlap) = if scanned <= os_used {
        (scanned, os_used - scanned, 0)
    } else {
        (os_used, 0, scanned - os_used)
    };

    UsageBreakdown {
        os_used_bytes: os_used,
        scanned_bytes: scanned,
        accounted_bytes: accounted,
        system_and_restricted_bytes: system_and_restricted,
        overlap_bytes: overlap,
    }
}

#[cfg(target_os = "macos")]
fn macos_capacity_hints(available: u128) -> (Option<u128>, Option<u128>) {
    // V1: sysinfo only gives generic available. Keep the API shape so we can later
    // swap in NSURL-based important/opportunistic capacities without breaking callers.
    (Some(available), Some(available))
}

#[cfg(not(target_os = "macos"))]
fn macos_capacity_hints(_available: u128) -> (Option<u128>, Option<u128>) {
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_volume_for_current_dir() {
        let cwd = std::env::current_dir().expect("cwd");
        let info = get_volume_info(&cwd).expect("volume info");
        assert!(info.total_bytes > 0);
        assert!(info.used_bytes <= info.total_bytes);
    }
}
