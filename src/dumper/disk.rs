//! Pre-flight free-space check against conservative dump size estimates.

use std::path::Path;

use nix::sys::statvfs::statvfs;

use crate::core::DumpError;

/// Extra bytes reserved for sidecar JSON, SHA-256 buffering, and filesystem alignment.
const DUMP_OVERHEAD_BYTES: u64 = 8 * 1024 * 1024;

/// Bytes available for creating/replacing `output_path` on its filesystem (POSIX `f_bavail * f_frsize`).
pub fn available_bytes_for_output(output_path: &Path) -> Result<u64, DumpError> {
    let dir = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let stat = statvfs(dir).map_err(|e| {
        DumpError::Message(format!("cannot query free space on {}: {e}", dir.display()))
    })?;

    let fr = stat.fragment_size() as u64;
    let avail_blks = stat.blocks_available() as u64;
    let space = avail_blks
        .checked_mul(fr)
        .ok_or_else(|| DumpError::Message("free space calculation overflow".into()))?;

    let reclaim = if output_path.exists() {
        output_path.metadata().map_err(DumpError::Io)?.len()
    } else {
        0
    };

    Ok(space.saturating_add(reclaim))
}

pub fn estimate_process_dump_bytes(planned_readable: u64) -> u64 {
    planned_readable.saturating_add(DUMP_OVERHEAD_BYTES)
}

/// `/dev/mem` capture is bounded to `total_memory_bytes` (see `dumper::physical`).
pub fn estimate_physical_dump_bytes(total_memory_bytes: u64) -> u64 {
    total_memory_bytes.saturating_add(DUMP_OVERHEAD_BYTES)
}

/// Abort before writing if the target filesystem likely cannot hold the dump.
pub fn ensure_dump_space(
    output_path: &Path,
    required_bytes: u64,
    estimate_label: &str,
) -> Result<(), DumpError> {
    let available = available_bytes_for_output(output_path)?;
    if available >= required_bytes {
        tracing::debug!(
            label = estimate_label,
            need = format_binary_bytes(required_bytes),
            free = format_binary_bytes(available),
            path = %output_path.display(),
            "disk space check passed for dump output"
        );
        return Ok(());
    }

    let msg = format!(
        "Insufficient disk space ({estimate_label}): estimated need ~{}, \
{} free on target filesystem for output {}. Free space or choose another path.",
        format_binary_bytes(required_bytes),
        format_binary_bytes(available),
        output_path.display()
    );
    tracing::warn!("{}", msg);
    Err(DumpError::InsufficientDiskSpace(msg))
}

pub(crate) fn format_binary_bytes(n: u64) -> String {
    const UNIT: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut i = 0usize;
    while v >= 1024.0 && i + 1 < UNIT.len() {
        v /= 1024.0;
        i += 1;
    }
    format!("{:.2} {}", v, UNIT[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_bytes_zero() {
        assert_eq!(format_binary_bytes(0), "0 B");
    }

    #[test]
    fn format_bytes_sub_kib() {
        assert_eq!(format_binary_bytes(512), "512 B");
        assert_eq!(format_binary_bytes(1023), "1023 B");
    }

    #[test]
    fn format_bytes_kib() {
        let s = format_binary_bytes(2048);
        assert!(s.contains("KiB"), "expected KiB, got: {s}");
    }

    #[test]
    fn format_bytes_mib() {
        let s = format_binary_bytes(2 * 1024 * 1024);
        assert!(s.contains("MiB"), "expected MiB, got: {s}");
    }

    #[test]
    fn format_bytes_gib() {
        let s = format_binary_bytes(8 * 1024 * 1024 * 1024);
        assert!(s.contains("GiB"), "expected GiB, got: {s}");
    }

    #[test]
    fn estimate_includes_overhead() {
        let raw = 1_000_000;
        assert!(estimate_process_dump_bytes(raw) > raw);
        assert!(estimate_physical_dump_bytes(raw) > raw);
    }
}
