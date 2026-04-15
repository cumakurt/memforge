//! Memory acquisition: live process VMAs, physical RAM via `/dev/mem`, metadata.

mod disk;
pub(crate) use disk::format_binary_bytes;
mod metadata;
mod physical;
mod physical_kac;
mod process;
mod progress;

pub use metadata::{
    sniff_physical_container, Compression, DumpManifest, DumpMetadata, DumpMethod,
    MemoryImageClassification, MemoryInterchange, PhysicalContainerKind,
    MEMORY_INTERCHANGE_SCHEMA_ID,
};

use std::fs::File;
use std::path::{Path, PathBuf};

pub use physical::dump_physical_memory;
pub(crate) use physical_kac::dump_physical_auto;
pub use physical_kac::dump_physical_kac;
pub use process::dump_process_memory;

use crate::core::DumpError;

/// Sidecar JSON path beside the raw artifact (`<stem>.memforge.json`).
pub fn manifest_path_for_output(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("memforge-dump");
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}.memforge.json"))
}

pub fn write_manifest(path: &Path, manifest: &DumpManifest) -> Result<(), DumpError> {
    let f = File::create(path)?;
    serde_json::to_writer_pretty(f, manifest)?;
    Ok(())
}
