//! Centralised filesystem paths used across `MemForge` modules.
//!
//! Keeping these in one place eliminates duplicate `const` definitions
//! that previously lived in both CLI and dumper code.

/// Character device for direct physical memory access (requires root + kernel config).
pub const DEV_MEM: &str = "/dev/mem";

/// procfs control file exposed by the `memforge_kac` kernel module.
pub const MEMFORGE_KAC_CONTROL: &str = "/proc/memforge_kac/control";

/// sysfs parameter: output file path configured when loading `memforge_kac`.
pub const MEMFORGE_KAC_SYSFS_OUT: &str = "/sys/module/memforge_kac/parameters/out_path";

/// sysfs parameter: SHA-256 hash file path configured when loading `memforge_kac`.
pub const MEMFORGE_KAC_SYSFS_HASH: &str = "/sys/module/memforge_kac/parameters/hash_path";
