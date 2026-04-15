//! High-level helpers built on `procfs` and minimal extra `/proc` reads.

use procfs::Current;
use serde::Serialize;

use super::{KernelError, Result};

/// Snapshot of useful live system information for CLI `info` and future reporting.
#[derive(Debug, Clone, Serialize)]
pub struct SystemSnapshot {
    pub hostname: String,
    pub kernel_version: String,
    pub os_release: String,
    pub uptime_seconds: f64,
    /// Total physical RAM (bytes), from `/proc/meminfo`.
    pub total_memory_bytes: u64,
    pub free_memory_bytes: u64,
    pub load_average_one: f32,
    pub boot_time_epoch: Option<u64>,
}

pub fn read_system_snapshot() -> Result<SystemSnapshot> {
    let kernel_version = std::fs::read_to_string("/proc/version")
        .map_err(|e| KernelError::ReadFailed {
            path: "/proc/version".into(),
            source: e,
        })?
        .lines()
        .next()
        .unwrap_or("")
        .to_string();

    let un = procfs::Uptime::current().map_err(KernelError::Procfs)?;
    let uptime_seconds = un.uptime;

    let meminfo = procfs::Meminfo::current().map_err(KernelError::Procfs)?;
    let total_memory_bytes = meminfo.mem_total;
    let free_memory_bytes = meminfo.mem_free;

    let hostname = nix::unistd::gethostname().map_or_else(
        |_| "<unknown>".to_string(),
        |h| h.to_string_lossy().into_owned(),
    );

    let os_release =
        std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_else(|_| String::new());

    let loadavg = procfs::LoadAverage::current().map_err(KernelError::Procfs)?;

    let boot_time_epoch = procfs::boot_time_secs().ok();

    Ok(SystemSnapshot {
        hostname,
        kernel_version,
        os_release: os_release.trim().to_string(),
        uptime_seconds,
        total_memory_bytes,
        free_memory_bytes,
        load_average_one: loadavg.one,
        boot_time_epoch,
    })
}
