//! Live per-process memory capture via `/proc/<pid>/maps` and `/proc/<pid>/mem`.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;

use chrono::Utc;
use indicatif::ProgressBar;
use procfs::process::{MMPermissions, MMapPath, MemoryMaps, Process};
use sha2::{Digest, Sha256};

use super::{disk, progress};
use crate::core::DumpError;
use crate::dumper::metadata::{
    Compression, DumpManifest, DumpMetadata, DumpMethod, MemoryInterchange, RegionRecord,
};
use crate::kernel::proc;

const PAGE_SIZE: u64 = 4096;
const PAGE_SIZE_USIZE: usize = PAGE_SIZE as usize;

/// Progress reporting for interactive TTY (`bar`) and periodic logs when not a TTY.
struct DumpProgress<'a> {
    bar: Option<&'a ProgressBar>,
    planned: u64,
    last_log: &'a mut Instant,
}

pub fn dump_process_memory(
    pid: u32,
    output_path: &Path,
    compress: bool,
    zstd_level: i32,
) -> Result<DumpManifest, DumpError> {
    let started = Instant::now();
    let pid_i32 = i32::try_from(pid)
        .map_err(|_| DumpError::Message(format!("PID {pid} exceeds i32 range")))?;
    let target_proc = Process::new(pid_i32)?;
    let maps = target_proc.maps()?;

    let planned = planned_readable_bytes(&maps);
    let proc_est = disk::estimate_process_dump_bytes(planned);
    disk::ensure_dump_space(
        output_path,
        proc_est,
        "process VMA read (mapped readable regions + overhead)",
    )?;

    let bar = progress::process_bar(planned);
    let mut last_log = Instant::now();
    let mut prog = DumpProgress {
        bar: bar.as_ref(),
        planned,
        last_log: &mut last_log,
    };

    let mem_path = format!("/proc/{pid}/mem");
    let mut mem = OpenOptions::new().read(true).open(mem_path)?;

    let sys = proc::read_system_snapshot().map_err(DumpError::Kernel)?;
    let mut hasher = Sha256::new();
    let mut uncompressed_total: u64 = 0;
    let mut regions_out: Vec<RegionRecord> = Vec::with_capacity(maps.len());

    let compressed_size = if compress {
        let f = File::create(output_path)?;
        let mut enc = zstd::Encoder::new(f, zstd_level)?;
        dump_maps_to_writer(
            &mut mem,
            &maps,
            &mut enc,
            &mut hasher,
            &mut uncompressed_total,
            &mut regions_out,
            &mut prog,
        )?;
        let mut inner = enc.finish()?;
        inner.flush()?;
        Some(inner.metadata()?.len())
    } else {
        let mut f = File::create(output_path)?;
        dump_maps_to_writer(
            &mut mem,
            &maps,
            &mut f,
            &mut hasher,
            &mut uncompressed_total,
            &mut regions_out,
            &mut prog,
        )?;
        f.flush()?;
        None
    };

    progress::process_finish(bar, uncompressed_total, started.elapsed());

    let sha256_hex = format!("{:x}", hasher.finalize());
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let ratio = match compressed_size {
        Some(cs) if cs > 0 => uncompressed_total as f32 / cs as f32,
        _ => 1.0,
    };

    let metadata = DumpMetadata {
        timestamp: Utc::now(),
        hostname: sys.hostname,
        kernel_version: sys.kernel_version,
        total_memory_bytes: sys.total_memory_bytes,
        dump_size: uncompressed_total,
        compressed_size,
        compression_ratio: ratio,
        sha256_hex,
        dump_method: DumpMethod::Process { pid },
        duration_ms,
        tool_version: DumpMetadata::tool_version(),
        compression: if compress {
            Compression::Zstd { level: zstd_level }
        } else {
            Compression::None
        },
        interchange: MemoryInterchange::process_capture(compress),
    };

    Ok(DumpManifest {
        metadata,
        regions: regions_out,
    })
}

fn planned_readable_bytes(maps: &MemoryMaps) -> u64 {
    maps.iter()
        .filter(|m| m.perms.contains(MMPermissions::READ))
        .map(|m| {
            let (start, end) = m.address;
            end.saturating_sub(start)
        })
        .sum()
}

fn dump_maps_to_writer<W: Write>(
    mem: &mut File,
    maps: &MemoryMaps,
    out: &mut W,
    hasher: &mut Sha256,
    uncompressed_total: &mut u64,
    regions_out: &mut Vec<RegionRecord>,
    prog: &mut DumpProgress<'_>,
) -> Result<(), DumpError> {
    let mut page_buf = [0u8; PAGE_SIZE_USIZE];
    for map in maps {
        if !map.perms.contains(MMPermissions::READ) {
            continue;
        }
        let (start, end) = map.address;
        let len = end.saturating_sub(start);
        if len == 0 {
            continue;
        }

        let mut region_bytes: u64 = 0;
        let mut unreadable_pages = 0u32;

        let mut offset = 0u64;
        while offset < len {
            let remaining = len - offset;
            let chunk_len = (remaining.min(PAGE_SIZE)) as usize;
            let buf = &mut page_buf[..chunk_len];

            mem.seek(SeekFrom::Start(start + offset))?;
            if mem.read_exact(buf).is_err() {
                buf.fill(0);
                if chunk_len == PAGE_SIZE_USIZE {
                    unreadable_pages = unreadable_pages.saturating_add(1);
                }
            }

            hasher.update(&*buf);
            out.write_all(buf)?;
            let n = chunk_len as u64;
            progress::process_inc(prog.bar, n);
            region_bytes = region_bytes.saturating_add(n);
            *uncompressed_total = (*uncompressed_total).saturating_add(n);
            progress::process_log_non_tty(*uncompressed_total, prog.planned, prog.last_log);
            offset = offset.saturating_add(n);
        }

        regions_out.push(RegionRecord {
            address_start: start,
            address_end: end,
            permissions: map.perms.as_str(),
            pathname: mmap_pathname(map),
            uncompressed_bytes: region_bytes,
            unreadable_pages,
        });
    }
    Ok(())
}

fn mmap_pathname(map: &procfs::process::MemoryMap) -> String {
    match &map.pathname {
        MMapPath::Path(p) => p.display().to_string(),
        MMapPath::Heap => "[heap]".into(),
        MMapPath::Stack => "[stack]".into(),
        MMapPath::TStack(tid) => format!("[stack:{tid}]"),
        MMapPath::Vdso => "[vdso]".into(),
        MMapPath::Vvar => "[vvar]".into(),
        MMapPath::Vsyscall => "[vsyscall]".into(),
        MMapPath::Rollup => "[rollup]".into(),
        MMapPath::Anonymous => "[anon]".into(),
        MMapPath::Vsys(k) => format!("[sysv:{k}]"),
        MMapPath::Other(o) => o.clone(),
    }
}
