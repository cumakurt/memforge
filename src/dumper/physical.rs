//! Stream physical RAM from `/dev/mem` into an artifact (bounded by reported memory size).
//!
//! Kernel-side per-page mapping (`kmap`, PFN walks) cannot run inside this user-space binary.
//! For strict-`devmem` environments, use the optional `memforge-kac` LKM path.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::Instant;

use chrono::Utc;
use sha2::{Digest, Sha256};

use super::{disk, progress};
use crate::core::paths::DEV_MEM;
use crate::core::utils::is_effective_root;
use crate::core::DumpError;
use crate::dumper::metadata::{
    Compression, DumpManifest, DumpMetadata, DumpMethod, MemoryInterchange, RegionRecord,
};
use crate::kernel::proc;
// Larger chunk size improves sequential /dev/mem throughput on fast storage.
const BUF: usize = 4 * 1024 * 1024;

struct DevMemPumpResult {
    bytes: u64,
    stopped_on_permission_denied: bool,
}

/// True when `/dev/mem` almost certainly hit `CONFIG_STRICT_DEVMEM`-style limits (not a full dump).
fn devmem_likely_incomplete_short_read(read: u64, cap: u64, stopped_on_perm: bool) -> bool {
    if !stopped_on_perm || read >= cap {
        return false;
    }
    if cap < 2 * 1024 * 1024 {
        return false;
    }
    let under_five_percent = read.saturating_mul(20) < cap;
    let classic_low_window = read <= 2 * 1024 * 1024 && cap > 4 * 1024 * 1024;
    under_five_percent || classic_low_window
}

/// Acquire physical RAM via `/dev/mem` (capped to `total_memory_bytes` from `/proc`; best-effort).
pub fn dump_physical_memory(
    output_path: &Path,
    compress: bool,
    zstd_level: i32,
) -> Result<DumpManifest, DumpError> {
    if !is_effective_root() {
        return Err(DumpError::PhysicalRequiresRoot);
    }
    if !Path::new(DEV_MEM).exists() {
        return Err(DumpError::Message(format!(
            "{DEV_MEM} not found on this system"
        )));
    }

    let started = Instant::now();
    let sys = proc::read_system_snapshot().map_err(DumpError::Kernel)?;
    let max_bytes = sys.total_memory_bytes.max(1);

    let est = disk::estimate_physical_dump_bytes(max_bytes);
    disk::ensure_dump_space(
        output_path,
        est,
        "physical /dev/mem (capped to total_memory_bytes from /proc)",
    )?;

    let mut src = File::open(DEV_MEM)?;

    let mut hasher = Sha256::new();

    let pump = if compress {
        let dst = File::create(output_path)?;
        let mut enc = zstd::Encoder::new(dst, zstd_level)?;
        let r = pump_devmem(&mut src, max_bytes, &mut hasher, started, |chunk| {
            enc.write_all(chunk)?;
            Ok(())
        })?;
        let mut inner = enc.finish()?;
        inner.flush()?;
        (r, Some(inner.metadata()?.len()))
    } else {
        let mut dst = File::create(output_path)?;
        let r = pump_devmem(&mut src, max_bytes, &mut hasher, started, |chunk| {
            dst.write_all(chunk)?;
            Ok(())
        })?;
        dst.flush()?;
        (r, None)
    };

    let (pump_result, compressed_size) = pump;
    let uncompressed = pump_result.bytes;

    if devmem_likely_incomplete_short_read(
        uncompressed,
        max_bytes,
        pump_result.stopped_on_permission_denied,
    ) {
        let _ = std::fs::remove_file(output_path);
        return Err(DumpError::DevMemAccessLimited {
            read: uncompressed,
            cap: max_bytes,
        });
    }

    let sha256_hex = format!("{:x}", hasher.finalize());
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let ratio = match compressed_size {
        Some(cs) if cs > 0 => uncompressed as f32 / cs as f32,
        _ => 1.0,
    };

    let metadata = DumpMetadata {
        timestamp: Utc::now(),
        hostname: sys.hostname,
        kernel_version: sys.kernel_version,
        total_memory_bytes: sys.total_memory_bytes,
        dump_size: uncompressed,
        compressed_size,
        compression_ratio: ratio,
        sha256_hex,
        dump_method: DumpMethod::PhysicalDevMem,
        duration_ms,
        tool_version: DumpMetadata::tool_version(),
        compression: if compress {
            Compression::Zstd { level: zstd_level }
        } else {
            Compression::None
        },
        interchange: MemoryInterchange::linux_devmem(compress),
    };

    Ok(DumpManifest {
        metadata,
        regions: vec![RegionRecord {
            address_start: 0,
            address_end: 0,
            permissions: "r".into(),
            pathname: DEV_MEM.into(),
            uncompressed_bytes: uncompressed,
            unreadable_pages: 0,
        }],
    })
}

/// Read `/dev/mem` until `max_bytes` or EOF / read error (strict devmem often stops early).
fn pump_devmem<F>(
    src: &mut File,
    max_bytes: u64,
    hasher: &mut Sha256,
    started: Instant,
    mut write_chunk: F,
) -> Result<DevMemPumpResult, DumpError>
where
    F: FnMut(&[u8]) -> Result<(), std::io::Error>,
{
    let pb = progress::physical_bytes_bar(max_bytes, "Physical RAM (/dev/mem)");
    let mut last_log = started;
    let mut buf = vec![0u8; BUF];
    let mut uncompressed: u64 = 0;
    let mut remaining = max_bytes;
    let mut stopped_on_permission_denied = false;

    loop {
        if remaining == 0 {
            break;
        }
        let want = std::cmp::min(buf.len() as u64, remaining) as usize;
        let n = match src.read(&mut buf[..want]) {
            Ok(n) => n,
            Err(e) => {
                stopped_on_permission_denied = e.kind() == ErrorKind::PermissionDenied;
                tracing::debug!(
                    error = %e,
                    stopped_on_permission_denied,
                    "read /dev/mem ended with error (common under CONFIG_IO_STRICT_DEVMEM)"
                );
                break;
            }
        };
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        hasher.update(chunk);
        write_chunk(chunk)?;
        let take = n as u64;
        uncompressed = uncompressed.saturating_add(take);
        remaining = remaining.saturating_sub(take);
        progress::physical_bytes_set(pb.as_ref(), uncompressed, max_bytes);
        progress::physical_non_tty_log(uncompressed, max_bytes, started, &mut last_log);
    }

    progress::physical_bytes_finish(pb, uncompressed, max_bytes, started.elapsed());
    Ok(DevMemPumpResult {
        bytes: uncompressed,
        stopped_on_permission_denied,
    })
}

#[cfg(test)]
mod tests {
    use super::devmem_likely_incomplete_short_read;

    #[test]
    fn detects_strict_devmem_typical_1mib_vs_8gib_ram() {
        assert!(devmem_likely_incomplete_short_read(
            1024 * 1024,
            8 * 1024 * 1024 * 1024u64,
            true
        ));
    }

    #[test]
    fn full_read_no_false_positive() {
        assert!(!devmem_likely_incomplete_short_read(
            16 * 1024 * 1024,
            16 * 1024 * 1024,
            true
        ));
    }
}
