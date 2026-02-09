use disk_scanner::{compare_usage, get_volume_info, scan, ScanOptions};
use std::path::Path;

fn main() {
    let target = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let roots = vec![Path::new(&target)];

    let handle = scan(&roots, ScanOptions::default());
    while let Ok(progress) = handle.progress.recv() {
        eprint!(
            "\rentries={} size={} elapsed={:.2}s errors={}",
            progress.entries_scanned,
            format_size(progress.total_size),
            progress.elapsed.as_secs_f64(),
            progress.errors
        );
    }
    eprintln!();

    let result = handle
        .result
        .join()
        .expect("scan worker should join")
        .expect("scan should succeed");

    println!("Scan completed");
    println!("Scanned size: {}", format_size(result.stats.total_size));
    println!("Files: {}", result.stats.file_count);
    println!("Dirs: {}", result.stats.dir_count);
    println!(
        "Symlinks: {}",
        result.stats.symlink_count + result.stats.broken_symlink_count
    );
    println!("Errors: {}", result.stats.error_count);

    let permission_errors = result
        .errors
        .iter()
        .filter(|e| e.is_permission_denied())
        .count();
    if permission_errors > 0 {
        println!("PermissionDenied: {}", permission_errors);
    }

    for error in result.errors.iter().take(10) {
        if let Some(path) = error.path() {
            println!("  - {}: {}", path.display(), error);
        } else {
            println!("  - {}", error);
        }
    }

    if let Ok(volume) = get_volume_info(Path::new(&target)) {
        let usage = compare_usage(&result, &volume);
        println!("\n=== Volume (OS) ===");
        println!("Volume: {} [{}]", volume.name, volume.mount_point.display());
        println!("FS: {}", volume.file_system);
        println!("OS used: {}", format_size(usage.os_used_bytes));
        println!("Scanned raw: {}", format_size(usage.scanned_bytes));
        println!("Accounted: {}", format_size(usage.accounted_bytes));
        println!(
            "System/Restricted/Purgeable: {}",
            format_size(usage.system_and_restricted_bytes)
        );
        if usage.overlap_bytes > 0 {
            println!(
                "Overlap (alias/firmlink duplicate risk): {}",
                format_size(usage.overlap_bytes)
            );
        }

        if let Some(v) = volume.available_important_bytes {
            println!("Available (important): {}", format_size(v));
        }
        if let Some(v) = volume.available_opportunistic_bytes {
            println!("Available (opportunistic): {}", format_size(v));
        }
    }
}

fn format_size(bytes: u128) -> String {
    // macOS Storage uses decimal units (base-10).
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes as f64;
    for unit in UNITS {
        if size < 1000.0 {
            return format!("{size:.1} {unit}");
        }
        size /= 1000.0;
    }
    format!("{size:.1} EB")
}
