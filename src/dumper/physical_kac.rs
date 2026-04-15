//! Physical RAM via the loaded `memforge_kac` kernel module (not `/dev/mem`).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;

use super::{disk, progress};
use crate::core::paths::{
    MEMFORGE_KAC_CONTROL as KAC_CONTROL, MEMFORGE_KAC_SYSFS_HASH as SYSFS_HASH,
    MEMFORGE_KAC_SYSFS_OUT as SYSFS_OUT,
};
use crate::core::DumpError;
use crate::dumper::metadata::{
    sniff_physical_container, Compression, DumpManifest, DumpMetadata, DumpMethod,
    MemoryInterchange, RegionRecord,
};
use crate::kernel::proc;

pub(crate) fn kac_control_exists() -> bool {
    Path::new(KAC_CONTROL).exists()
}

fn read_sysfs_trimmed(path: &str) -> Result<String, DumpError> {
    let s = fs::read_to_string(path).map_err(|e| {
        DumpError::Message(format!("cannot read {path} (is memforge_kac loaded?): {e}"))
    })?;
    Ok(s.trim().trim_end_matches('\0').to_string())
}

/// Resolve `--output` to an absolute path for comparison with the module `out_path` string.
pub(crate) fn resolve_output_path(output: &Path) -> Result<PathBuf, DumpError> {
    let cwd = std::env::current_dir().map_err(DumpError::Io)?;
    let combined = if output.is_absolute() {
        output.to_path_buf()
    } else {
        cwd.join(output)
    };
    if combined.exists() {
        return fs::canonicalize(&combined).map_err(DumpError::Io);
    }
    let parent = combined
        .parent()
        .ok_or_else(|| DumpError::Message(format!("invalid output path: {}", output.display())))?;
    if !parent.exists() {
        return Err(DumpError::Message(format!(
            "output directory does not exist: {}",
            parent.display()
        )));
    }
    let name = combined
        .file_name()
        .ok_or_else(|| DumpError::Message(format!("invalid output path: {}", output.display())))?;
    let pc = fs::canonicalize(parent).map_err(DumpError::Io)?;
    Ok(pc.join(name))
}

fn normalize_sysfs_path(raw: &str) -> Result<PathBuf, DumpError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(DumpError::Message(
            "memforge_kac out_path is empty in sysfs".into(),
        ));
    }
    let path = Path::new(raw);
    if path.exists() {
        return fs::canonicalize(path).map_err(DumpError::Io);
    }
    let parent = path.parent().ok_or_else(|| {
        DumpError::Message("memforge_kac out_path has no parent directory".into())
    })?;
    let name = path
        .file_name()
        .ok_or_else(|| DumpError::Message("memforge_kac out_path has no file name".into()))?;
    if !parent.exists() {
        return Err(DumpError::Message(format!(
            "memforge_kac out_path parent does not exist: {}",
            parent.display()
        )));
    }
    let pc = fs::canonicalize(parent).map_err(DumpError::Io)?;
    Ok(pc.join(name))
}

/// True when the module is loaded and `out_path` matches `output` (absolute resolution).
pub(crate) fn kac_paths_match_output(output: &Path) -> Result<bool, DumpError> {
    if !kac_control_exists() {
        return Ok(false);
    }
    let requested = resolve_output_path(output)?;
    let mo = read_sysfs_trimmed(SYSFS_OUT)?;
    let module_path = match normalize_sysfs_path(&mo) {
        Ok(p) => p,
        Err(e) => {
            tracing::debug!(
                target: "memforge::kac",
                error = %e,
                module_out = %mo,
                "kac out_path is not usable; treating as mismatch and reloading module"
            );
            return Ok(false);
        }
    };
    Ok(requested == module_path)
}

/// `MEMFORGE_AUTOLOAD_KAC=0` / `false` disables automatic `insmod` of `memforge_kac`.
pub(crate) fn autoload_kac_enabled() -> bool {
    !matches!(
        std::env::var("MEMFORGE_AUTOLOAD_KAC").as_deref(),
        Ok("0" | "false" | "no")
    )
}

fn memforge_ko_path() -> Result<PathBuf, DumpError> {
    if let Ok(p) = std::env::var("MEMFORGE_KAC_KO") {
        let pb = PathBuf::from(p.trim());
        if pb.is_file() {
            return Ok(pb);
        }
    }
    let prefix = std::env::var("MEMFORGE_PREFIX").unwrap_or_else(|_| "/usr/local".into());
    let installed = PathBuf::from(&prefix).join("lib/memforge/memforge_kac.ko");
    if installed.is_file() {
        return Ok(installed);
    }
    let build = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("memforge-kac/memforge_kac.ko");
    if build.is_file() {
        return Ok(build);
    }
    Err(DumpError::Message(format!(
        "memforge_kac.ko not found (build memforge-kac, run install.sh, or set MEMFORGE_KAC_KO). Expected: {}",
        installed.display()
    )))
}

/// Symbols from `lz4_compress` / crypto are linked into `memforge_kac` when the kernel tree has
/// `CONFIG_LZ4_COMPRESS`; plain `insmod` does not pull those in — use `modprobe` first.
fn modprobe_memforge_kac_dependencies() {
    for dep in ["lz4_compress", "sha256_generic"] {
        let Ok(st) = std::process::Command::new("modprobe")
            .args(["-q", dep])
            .status()
        else {
            tracing::warn!(target: "memforge::kac", %dep, "modprobe not found in PATH");
            continue;
        };
        if st.success() {
            tracing::debug!(target: "memforge::kac", %dep, "modprobe ok");
        } else {
            tracing::debug!(
                target: "memforge::kac",
                %dep,
                status = ?st,
                "modprobe exited non-zero (often ok if built-in or different module name)"
            );
        }
    }
}

/// Load or reload `memforge_kac` so `out_path` matches `output` (root + `CAP_SYS_MODULE` required).
pub(crate) fn ensure_memforge_kac_loaded_for(output: &Path) -> Result<(), DumpError> {
    if !autoload_kac_enabled() {
        return Ok(());
    }
    if !crate::core::utils::is_effective_root() {
        tracing::debug!("MEMFORGE_AUTOLOAD_KAC: need root to insmod memforge_kac");
        return Ok(());
    }
    if kac_paths_match_output(output)? {
        return Ok(());
    }
    let out_abs = resolve_output_path(output)?;
    let hash_str = format!("{}.sha256", out_abs.display());
    let ko = memforge_ko_path()?;

    if kac_control_exists() {
        tracing::debug!(target: "memforge::kac", "rmmod memforge_kac (out_path does not match --output)");
        let st = std::process::Command::new("rmmod")
            .arg("memforge_kac")
            .status()
            .map_err(|e| DumpError::Message(format!("rmmod memforge_kac: {e}")))?;
        if !st.success() {
            return Err(DumpError::Message(format!(
                "rmmod memforge_kac failed ({st}); unload the module manually or fix out_path"
            )));
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    modprobe_memforge_kac_dependencies();

    tracing::debug!(
        target: "memforge::kac",
        ko = %ko.display(),
        out_path = %out_abs.display(),
        "insmod memforge_kac"
    );
    let st = std::process::Command::new("insmod")
        .arg(&ko)
        .arg(format!("out_path={}", out_abs.display()))
        .arg(format!("hash_path={hash_str}"))
        .arg("lz4=0")
        .arg("dump_on_load=0")
        .status()
        .map_err(|e| DumpError::Message(format!("insmod: {e}")))?;
    if !st.success() {
        return Err(DumpError::Message(format!(
            "insmod memforge_kac failed ({st}). If dmesg says Unknown symbol, load kernel deps first: \
`sudo modprobe lz4_compress` and `sudo modprobe sha256_generic`. Rebuild the .ko against the running kernel \
(`uname -r`) if vermagic mismatch. dmesg for details."
        )));
    }
    Ok(())
}

/// Prefer `/dev/mem` (linear raw physical, interoperable). Use `memforge_kac` only when `/dev/mem`
/// is restricted and autoload is enabled (MFK container — see manifest `interchange`).
pub fn dump_physical_auto(
    output: &Path,
    compress: bool,
    zstd_level: i32,
) -> Result<DumpManifest, DumpError> {
    match super::physical::dump_physical_memory(output, compress, zstd_level) {
        Ok(manifest) => Ok(manifest),
        Err(DumpError::DevMemAccessLimited { read, cap }) if autoload_kac_enabled() => {
            ensure_memforge_kac_loaded_for(output)?;
            if kac_paths_match_output(output)? {
                tracing::debug!(
                    target: "memforge::kac",
                    path = %output.display(),
                    "using memforge_kac fallback (/dev/mem did not yield a full linear physical read)"
                );
                return dump_physical_kac(output, compress);
            }
            if kac_control_exists() {
                let module_out = read_sysfs_trimmed(SYSFS_OUT).unwrap_or_default();
                let requested =
                    resolve_output_path(output).unwrap_or_else(|_| output.to_path_buf());
                return Err(DumpError::KacOutPathMismatch {
                    module_out,
                    requested: requested.display().to_string(),
                });
            }
            Err(DumpError::DevMemAccessLimited { read, cap })
        }
        Err(DumpError::DevMemAccessLimited { .. }) if kac_control_exists() => {
            let module_out = read_sysfs_trimmed(SYSFS_OUT).unwrap_or_default();
            let requested = resolve_output_path(output).unwrap_or_else(|_| output.to_path_buf());
            Err(DumpError::KacOutPathMismatch {
                module_out,
                requested: requested.display().to_string(),
            })
        }
        other => other,
    }
}

/// Trigger a dump via `/proc/memforge_kac/control` (blocking until the module finishes).
pub fn dump_physical_kac(output: &Path, compress: bool) -> Result<DumpManifest, DumpError> {
    use crate::core::utils::is_effective_root;

    if !is_effective_root() {
        return Err(DumpError::PhysicalRequiresRoot);
    }
    ensure_memforge_kac_loaded_for(output)?;
    if !kac_control_exists() {
        return Err(DumpError::KacModuleNotLoaded);
    }
    if compress {
        tracing::debug!(
            "KAC module controls on-disk layout (optional LZ4 in kernel). MemForge zstd is not applied to this path; use lz4=0 on insmod for raw bytes or rely on MFK2 as built."
        );
    }

    let requested = resolve_output_path(output)?;
    let mo = read_sysfs_trimmed(SYSFS_OUT)?;
    let module_path = normalize_sysfs_path(&mo)?;
    if requested != module_path {
        return Err(DumpError::KacOutPathMismatch {
            module_out: mo,
            requested: requested.display().to_string(),
        });
    }

    let sys = proc::read_system_snapshot().map_err(DumpError::Kernel)?;
    let max_bytes = sys.total_memory_bytes.max(1);
    let est = disk::estimate_physical_dump_bytes(max_bytes);
    disk::ensure_dump_space(
        output,
        est,
        "physical memforge-kac (capped to total_memory_bytes from /proc)",
    )?;

    let started = Instant::now();
    let pb = progress::physical_bytes_bar(max_bytes, "Physical RAM (memforge_kac)");
    let pb_poll = pb.clone();
    let out_poll = output.to_path_buf();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_poll = Arc::clone(&stop);
    let poll_handle = thread::spawn(move || {
        let mut last_log = Instant::now();
        while !stop_poll.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
            if let Ok(m) = fs::metadata(&out_poll) {
                let len = m.len();
                progress::physical_bytes_set(pb_poll.as_ref(), len, max_bytes);
                progress::physical_non_tty_log(len, max_bytes, started, &mut last_log);
            }
        }
    });

    let mut f = fs::OpenOptions::new()
        .write(true)
        .open(KAC_CONTROL)
        .map_err(DumpError::Io)?;
    // The kernel module's ctl_write() is synchronous: run_physical_dump() completes
    // under mutex before the write syscall returns.  When write_all finishes the dump
    // file is fully flushed on disk.
    f.write_all(b"start\n").map_err(DumpError::Io)?;
    f.flush().ok();
    drop(f);

    stop.store(true, Ordering::SeqCst);
    let _ = poll_handle.join();

    // Post-dump sanity: verify the output file was actually created.
    if !output.exists() {
        return Err(DumpError::Message(format!(
            "memforge_kac dump file was not created at {}; check dmesg for kernel errors",
            output.display()
        )));
    }

    let nbytes = fs::metadata(output).map_err(DumpError::Io)?.len();
    progress::physical_bytes_set(pb.as_ref(), nbytes, max_bytes);
    progress::physical_bytes_finish(pb, nbytes, max_bytes, started.elapsed());

    let hash_file = read_sysfs_trimmed(SYSFS_HASH)?;
    let sha256_hex = fs::read_to_string(&hash_file)
        .map_err(|e| DumpError::Message(format!("read memforge_kac hash file {hash_file}: {e}")))?
        .trim()
        .to_string();

    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let container_kind = sniff_physical_container(output).map_err(DumpError::Io)?;

    Ok(DumpManifest {
        metadata: DumpMetadata {
            timestamp: Utc::now(),
            hostname: sys.hostname,
            kernel_version: sys.kernel_version,
            total_memory_bytes: sys.total_memory_bytes,
            dump_size: nbytes,
            compressed_size: None,
            compression_ratio: 1.0,
            sha256_hex,
            dump_method: DumpMethod::PhysicalKac,
            duration_ms,
            tool_version: DumpMetadata::tool_version(),
            compression: Compression::None,
            interchange: MemoryInterchange::memforge_kac(container_kind),
        },
        regions: vec![RegionRecord {
            address_start: 0,
            address_end: 0,
            permissions: "r".into(),
            pathname: "memforge_kac".into(),
            uncompressed_bytes: nbytes,
            unreadable_pages: 0,
        }],
    })
}
