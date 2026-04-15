//! Dump-specific error type (shared by CLI and dumper).

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DumpError {
    #[error("procfs error: {0}")]
    Procfs(#[from] procfs::ProcError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("kernel interface error: {0}")]
    Kernel(#[from] crate::kernel::KernelError),

    #[error("process memory dump requires --pid")]
    MissingPid,

    #[error("physical memory acquisition requires root privileges")]
    PhysicalRequiresRoot,

    #[error("insufficient disk space for dump: {0}")]
    InsufficientDiskSpace(String),

    #[error(
        "physical dump via /dev/mem stopped at {read} bytes (permission denied before ~{cap} bytes). \
Most kernels block linear /dev/mem after the low megabytes (CONFIG_IO_STRICT_DEVMEM / STRICT_DEVMEM). \
Load `memforge_kac` with out_path matching your --output, then re-run with `--physical-backend kac`, e.g.: \
`sudo insmod …/memforge_kac.ko out_path=$(realpath OUT.raw) hash_path=$(realpath OUT.raw).sha256 lz4=0` \
then: `memforge dump --type physical -o OUT.raw --physical-backend kac`."
    )]
    DevMemAccessLimited { read: u64, cap: u64 },

    #[error("memforge_kac is not loaded (missing /proc/memforge_kac/control). insmod the module from memforge-kac/ with out_path= and hash_path= matching your dump.")]
    KacModuleNotLoaded,

    #[error(
        "memforge_kac module `out_path` is '{module_out}' but --output resolves to '{requested}'. \
Unload and reload the module so out_path matches this exact output path (see memforge-kac README)."
    )]
    KacOutPathMismatch {
        module_out: String,
        requested: String,
    },

    #[error("{0}")]
    Message(String),
}

impl From<&'static str> for DumpError {
    fn from(s: &'static str) -> Self {
        DumpError::Message(s.to_string())
    }
}
