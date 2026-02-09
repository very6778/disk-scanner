use crate::crossdev;
use crate::errors::{PanicDetails, ScanError};
use crate::hardlinks::HardLinkTracker;
use crate::platform::default_threads;
use crate::progress::{ProgressTicker, ScanProgress};
use crate::size::compute_entry_size;
use crate::symlinks;
use crate::tree::{EntryType, FileTree, NodeId};
use crossbeam_channel::{Receiver, Sender};
use jwalk::WalkDirGeneric;
use rayon::ThreadPoolBuilder;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub threads: Option<usize>,
    pub apparent_size: bool,
    pub count_hard_links: bool,
    pub cross_filesystems: bool,
    pub ignore_dirs: Vec<PathBuf>,
    pub include_dir_inode_size: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            threads: None,
            apparent_size: false,
            count_hard_links: false,
            cross_filesystems: false,
            ignore_dirs: Vec::new(),
            include_dir_inode_size: true,
        }
    }
}

#[derive(Debug)]
pub struct ScanHandle {
    pub progress: Receiver<ScanProgress>,
    pub result: JoinHandle<Result<ScanResult, ScanError>>,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanStats {
    pub total_size: u128,
    pub entries_scanned: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub symlink_count: u64,
    pub broken_symlink_count: u64,
    pub error_count: u64,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub struct ScanResult {
    pub tree: FileTree,
    pub stats: ScanStats,
    pub errors: Vec<ScanError>,
}

type WalkDir = WalkDirGeneric<((), Option<Result<std::fs::Metadata, io::Error>>)>;

type WalkEntry =
    Result<jwalk::DirEntry<((), Option<Result<std::fs::Metadata, io::Error>>)>, jwalk::Error>;

pub fn scan(paths: &[&Path], options: ScanOptions) -> ScanHandle {
    let (progress_tx, progress_rx) = crossbeam_channel::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_flag = Arc::clone(&cancel);
    let roots = paths.iter().map(|p| p.to_path_buf()).collect::<Vec<_>>();

    let result = std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_scan(roots, options, progress_tx, cancel_flag)
        }));

        match outcome {
            Ok(scan_result) => scan_result,
            Err(payload) => {
                let details = PanicDetails::from_payload(payload);
                Err(ScanError::Panic(details.message))
            }
        }
    });

    ScanHandle {
        progress: progress_rx,
        result,
        cancel,
    }
}

fn run_scan(
    roots: Vec<PathBuf>,
    options: ScanOptions,
    progress_tx: Sender<ScanProgress>,
    cancel_flag: Arc<AtomicBool>,
) -> Result<ScanResult, ScanError> {
    if roots.is_empty() {
        return Err(ScanError::InvalidInput(
            "at least one root path is required",
        ));
    }

    let start = Instant::now();
    let mut ticker = ProgressTicker::new(Duration::from_millis(250));
    let mut tree = FileTree::new();
    let mut hard_links = HardLinkTracker::default();
    let mut errors = Vec::new();
    let mut stats = ScanStats::default();

    let base_ignore_dirs = canonicalize_ignore_dirs(&options.ignore_dirs);

    for root in roots {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }

        let canonical_root = canonicalize_root_path(&root).map_err(|source| ScanError::Io {
            path: root.clone(),
            source,
        })?;

        let root_device_id = crossdev::init(&canonical_root).map_err(|source| ScanError::Io {
            path: canonical_root.clone(),
            source,
        })?;

        let mut ignore_dirs = base_ignore_dirs.clone();
        add_platform_implicit_ignores(&canonical_root, &options, &mut ignore_dirs);

        let mut stack: Vec<NodeId> = Vec::new();
        for entry in
            build_walker(&canonical_root, root_device_id, &options, &ignore_dirs).into_iter()
        {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(ScanError::Cancelled);
            }

            if let Some(path) = process_entry(
                entry,
                &canonical_root,
                &mut tree,
                &mut stack,
                &mut hard_links,
                &mut stats,
                &mut errors,
                &options,
            ) {
                let now = Instant::now();
                if ticker.should_emit(now) {
                    let _ = progress_tx.send(ScanProgress {
                        entries_scanned: stats.entries_scanned,
                        total_size: tree.total_size(),
                        current_path: path,
                        errors: errors.len() as u64,
                        elapsed: now.duration_since(start),
                    });
                }
            }
        }
    }

    stats.total_size = tree.total_size();
    stats.elapsed = start.elapsed();
    stats.error_count = errors.len() as u64;

    let _ = progress_tx.send(ScanProgress {
        entries_scanned: stats.entries_scanned,
        total_size: stats.total_size,
        current_path: PathBuf::new(),
        errors: stats.error_count,
        elapsed: stats.elapsed,
    });

    Ok(ScanResult {
        tree,
        stats,
        errors,
    })
}

fn process_entry(
    entry: WalkEntry,
    canonical_root: &Path,
    tree: &mut FileTree,
    stack: &mut Vec<NodeId>,
    hard_links: &mut HardLinkTracker,
    stats: &mut ScanStats,
    errors: &mut Vec<ScanError>,
    options: &ScanOptions,
) -> Option<PathBuf> {
    let entry = match entry {
        Ok(entry) => entry,
        Err(err) => {
            errors.push(ScanError::Io {
                path: canonical_root.to_path_buf(),
                source: io::Error::new(io::ErrorKind::Other, err.to_string()),
            });
            return None;
        }
    };

    let entry_path = entry.path();
    let depth = entry.depth;

    while stack.len() > depth {
        stack.pop();
    }

    let metadata = match entry.client_state {
        Some(Ok(metadata)) => metadata,
        Some(Err(source)) => {
            errors.push(ScanError::Io {
                path: entry_path.clone(),
                source,
            });
            return Some(entry_path);
        }
        None => match std::fs::symlink_metadata(&entry_path) {
            Ok(metadata) => metadata,
            Err(source) => {
                errors.push(ScanError::Io {
                    path: entry_path.clone(),
                    source,
                });
                return Some(entry_path);
            }
        },
    };

    let entry_type = if metadata.file_type().is_dir() {
        EntryType::Directory
    } else if metadata.file_type().is_symlink() {
        symlinks::classify(&entry_path)
    } else {
        EntryType::File
    };

    let mut size = match entry_type {
        EntryType::BrokenSymlink => 0,
        _ => compute_entry_size(
            &entry_path,
            &metadata,
            options.apparent_size,
            options.include_dir_inode_size,
        ),
    };

    let mut is_hard_link = false;
    if metadata.file_type().is_file() {
        let (hard_link, should_count) =
            hard_links.mark_and_should_count(&metadata, options.count_hard_links);
        is_hard_link = hard_link;
        if !should_count {
            size = 0;
        }
    }

    let name = if depth == 0 {
        canonical_root.as_os_str().to_os_string()
    } else {
        entry.file_name
    };

    let parent = if depth == 0 {
        tree.root_id()
    } else {
        stack
            .get(depth - 1)
            .copied()
            .unwrap_or_else(|| tree.root_id())
    };

    let id = tree.insert_node(parent, name, entry_type.clone(), size, is_hard_link);
    if matches!(entry_type, EntryType::Directory) {
        stack.push(id);
    }

    stats.entries_scanned += 1;
    match entry_type {
        EntryType::File => stats.file_count += 1,
        EntryType::Directory => stats.dir_count += 1,
        EntryType::Symlink { .. } => stats.symlink_count += 1,
        EntryType::BrokenSymlink => stats.broken_symlink_count += 1,
    }

    Some(entry_path)
}

fn canonicalize_ignore_dirs(ignore_dirs: &[PathBuf]) -> BTreeSet<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    ignore_dirs
        .iter()
        .map(|path| {
            let abs = if path.is_absolute() {
                path.clone()
            } else {
                cwd.join(path)
            };
            canonicalize_best_effort(&abs)
        })
        .collect()
}

fn add_platform_implicit_ignores(
    canonical_root: &Path,
    options: &ScanOptions,
    ignore_dirs: &mut BTreeSet<PathBuf>,
) {
    #[cfg(target_os = "macos")]
    {
        // macOS root traversal can walk both firmlinked namespaces and
        // /System/Volumes/Data directly, which inflates totals.
        if canonical_root == Path::new("/") && !options.cross_filesystems {
            ignore_dirs.insert(canonicalize_best_effort(Path::new("/System/Volumes/Data")));
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = canonical_root;
        let _ = options;
        let _ = ignore_dirs;
    }
}

fn canonicalize_root_path(path: &Path) -> io::Result<PathBuf> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        log::warn!(
            "scan root {:?} is a symlink; canonicalizing to prevent symlink traversal surprises",
            path
        );
    }
    Ok(canonicalize_best_effort(path))
}

fn canonicalize_best_effort(path: &Path) -> PathBuf {
    gix_path::realpath(path)
        .or_else(|_| std::fs::canonicalize(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn is_ignored_directory(path: &Path, ignore_dirs: &BTreeSet<PathBuf>) -> bool {
    let canonical = canonicalize_best_effort(path);
    if let Some(matched) = ignore_dirs
        .iter()
        .find(|ignored| canonical == **ignored || canonical.starts_with(ignored))
    {
        log::debug!(
            "ignoring path {:?} due to ignore rule {:?}",
            canonical,
            matched
        );
        true
    } else {
        false
    }
}

fn build_walker(
    root: &Path,
    root_device_id: u64,
    options: &ScanOptions,
    ignore_dirs: &BTreeSet<PathBuf>,
) -> WalkDir {
    let ignore_dirs = ignore_dirs.clone();
    let cross_filesystems = options.cross_filesystems;

    WalkDir::new(root)
        .follow_links(false)
        .skip_hidden(false)
        .process_read_dir(move |_, _, _, dir_entry_results| {
            for entry_result in dir_entry_results.iter_mut() {
                let Ok(dir_entry) = entry_result else {
                    continue;
                };

                let metadata = std::fs::symlink_metadata(dir_entry.path());
                if let Ok(ref metadata_ok) = metadata {
                    if dir_entry.file_type.is_dir() {
                        let cross_fs_blocked = !cross_filesystems
                            && !crossdev::is_same_device(root_device_id, metadata_ok);
                        let ignore_blocked = is_ignored_directory(&dir_entry.path(), &ignore_dirs);
                        if cross_fs_blocked || ignore_blocked {
                            dir_entry.read_children_path = None;
                        }
                    }
                }

                dir_entry.client_state = Some(metadata);
            }
        })
        .parallelism(parallelism(options.threads.unwrap_or_else(default_threads)))
}

fn parallelism(threads: usize) -> jwalk::Parallelism {
    match threads {
        0 => jwalk::Parallelism::RayonDefaultPool {
            busy_timeout: Duration::from_secs(1),
        },
        1 => jwalk::Parallelism::Serial,
        n => {
            let pool = ThreadPoolBuilder::new()
                .num_threads(n)
                .thread_name(|idx| format!("disk-scanner-jwalk-{idx}"))
                .build()
                .expect("thread pool configuration must be valid")
                .into();
            jwalk::Parallelism::RayonExistingPool {
                pool,
                busy_timeout: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{add_platform_implicit_ignores, canonicalize_best_effort, ScanOptions};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    #[cfg(target_os = "macos")]
    #[test]
    fn adds_data_volume_to_implicit_ignores_for_root_scan() {
        let mut ignore = BTreeSet::<PathBuf>::new();
        add_platform_implicit_ignores(Path::new("/"), &ScanOptions::default(), &mut ignore);
        assert!(ignore.contains(&canonicalize_best_effort(Path::new("/System/Volumes/Data"))));
    }
}
