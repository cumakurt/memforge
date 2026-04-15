use std::fs::File;
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Stable identifier for the [`MemoryInterchange`] JSON block (third-party tools may key on this).
pub const MEMORY_INTERCHANGE_SCHEMA_ID: &str = "memforge.dump.interchange.v1";

/// High-level classification for interchange with common forensic stacks (Volatility-style raw,
/// `MemForge` KAC containers, process capture).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryImageClassification {
    /// Legacy manifests or unknown layout.
    #[default]
    Unknown,
    /// Linux physical RAM: after decompression (if any), file offset equals physical address
    /// (dd-style / raw linear physical). Widely accepted by tools expecting a flat physical image.
    LinuxRawLinearPhysical,
    /// Same semantics as [`MemoryImageClassification::LinuxRawLinearPhysical`] after zstd decompression.
    LinuxRawLinearPhysicalZstdWrapped,
    /// `memforge_kac` MFK1: 8-byte header + PFN-ordered page stream (not a contiguous physical map).
    MemforgeKacMfk1,
    /// `memforge_kac` MFK2: MFK2 header + LZ4-compressed chunks (`MemForge`-specific).
    MemforgeKacMfk2,
    /// Single-process VMA capture (virtual layout; not system physical RAM).
    ProcessAddressSpace,
}

impl MemoryImageClassification {
    /// Stable `snake_case` label matching JSON serialization.
    pub fn interchange_label(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::LinuxRawLinearPhysical => "linux_raw_linear_physical",
            Self::LinuxRawLinearPhysicalZstdWrapped => "linux_raw_linear_physical_zstd_wrapped",
            Self::MemforgeKacMfk1 => "memforge_kac_mfk1",
            Self::MemforgeKacMfk2 => "memforge_kac_mfk2",
            Self::ProcessAddressSpace => "process_address_space",
        }
    }
}

/// First-byte sniff result for physical capture files (MFK1/MFK2 from `memforge_kac`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalContainerKind {
    #[default]
    Unknown,
    MemforgeMfk1,
    MemforgeMfk2,
}

impl PhysicalContainerKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::MemforgeMfk1 => "memforge_mfk1",
            Self::MemforgeMfk2 => "memforge_mfk2",
        }
    }
}

/// Open interchange metadata so other tools can classify the artifact without MemForge-specific logic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryInterchange {
    #[serde(default = "default_interchange_schema_id")]
    pub schema_id: String,
    #[serde(default)]
    pub classification: MemoryImageClassification,
    /// Linux page size used for PFN-oriented layouts (typically 4096).
    #[serde(default = "default_page_size")]
    pub page_size_bytes: u32,
    #[serde(default = "default_byte_order")]
    pub byte_order: String,
    /// When true, offset in the logical (uncompressed) image equals physical address starting at 0.
    #[serde(default)]
    pub linear_physical_offset_equals_pa: bool,
    /// Optional container sniff (MFK1/MFK2) for kernel-produced files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_container: Option<PhysicalContainerKind>,
    /// Short hints for external tooling (Volatility 3, Rekall, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub third_party_notes: Vec<String>,
}

fn default_interchange_schema_id() -> String {
    MEMORY_INTERCHANGE_SCHEMA_ID.to_string()
}

fn default_page_size() -> u32 {
    4096
}

fn default_byte_order() -> String {
    "little-endian".to_string()
}

impl Default for MemoryInterchange {
    fn default() -> Self {
        Self {
            schema_id: default_interchange_schema_id(),
            classification: MemoryImageClassification::Unknown,
            page_size_bytes: default_page_size(),
            byte_order: default_byte_order(),
            linear_physical_offset_equals_pa: false,
            physical_container: None,
            third_party_notes: Vec::new(),
        }
    }
}

impl MemoryInterchange {
    /// `/dev/mem` capture: standard raw linear physical (optionally zstd-wrapped on disk).
    pub fn linux_devmem(compress: bool) -> Self {
        if compress {
            Self {
                classification: MemoryImageClassification::LinuxRawLinearPhysicalZstdWrapped,
                linear_physical_offset_equals_pa: true,
                third_party_notes: vec![
                    "Interchange: decompress with zstd; result is dd-style raw linear physical RAM (offset == physical address)."
                        .into(),
                    "Third-party: use the decompressed stream as the memory file; supply Linux kernel metadata / ISF as required by your framework (e.g. Volatility 3 linux plugin family)."
                        .into(),
                ],
                ..Self::default()
            }
        } else {
            Self {
                classification: MemoryImageClassification::LinuxRawLinearPhysical,
                linear_physical_offset_equals_pa: true,
                third_party_notes: vec![
                    "Interchange: raw linear physical memory image (common forensic 'dd' / flat RAM dump)."
                        .into(),
                    "Third-party: compatible with typical Linux physical memory workflows when full /dev/mem access is available."
                        .into(),
                ],
                ..Self::default()
            }
        }
    }

    /// `memforge_kac` output (MFK1 or MFK2 container).
    pub fn memforge_kac(kind: PhysicalContainerKind) -> Self {
        let (classification, notes) = match kind {
            PhysicalContainerKind::MemforgeMfk1 => (
                MemoryImageClassification::MemforgeKacMfk1,
                vec![
                    "MemForge KAC MFK1: 8-byte MFK1 header then PFN-ordered pages; not a dense physical-address map (gaps are not zero-filled)."
                        .into(),
                    "Third-party: treat as MemForge-specific unless your stack adds an MFK1 reader; for generic Volatility-style linear physical RAM prefer /dev/mem capture with --no-compress or decompress zstd output."
                        .into(),
                ],
            ),
            PhysicalContainerKind::MemforgeMfk2 => (
                MemoryImageClassification::MemforgeKacMfk2,
                vec![
                    "MemForge KAC MFK2: MFK2 header + LZ4 chunk framing (MemForge-specific)."
                        .into(),
                    "Third-party: requires MFK2 decompression before analysis; not interchangeable with plain raw physical dumps."
                        .into(),
                ],
            ),
            PhysicalContainerKind::Unknown => (
                MemoryImageClassification::Unknown,
                vec!["Could not classify KAC container magic; inspect file manually.".into()],
            ),
        };
        Self {
            classification,
            page_size_bytes: default_page_size(),
            byte_order: default_byte_order(),
            linear_physical_offset_equals_pa: false,
            physical_container: if kind == PhysicalContainerKind::Unknown {
                None
            } else {
                Some(kind)
            },
            third_party_notes: notes,
            ..Self::default()
        }
    }

    pub fn process_capture(compress: bool) -> Self {
        let mut notes = vec![
            "Interchange: process virtual memory concatenation (not system physical RAM).".into(),
            "Third-party: use with tools that accept per-process dumps; not a substitute for full physical RAM analysis.".into(),
        ];
        if compress {
            notes.push(
                "On-disk artifact may be zstd-compressed; decompress before tools that expect an uncompressed layout."
                    .into(),
            );
        }
        Self {
            classification: MemoryImageClassification::ProcessAddressSpace,
            linear_physical_offset_equals_pa: false,
            third_party_notes: notes,
            ..Self::default()
        }
    }
}

/// Read the first bytes of a capture file to detect MFK1/MFK2 headers written by `memforge_kac`.
pub fn sniff_physical_container(path: &Path) -> std::io::Result<PhysicalContainerKind> {
    let mut f = File::open(path)?;
    let mut h = [0u8; 8];
    let n = f.read(&mut h)?;
    if n < 4 {
        return Ok(PhysicalContainerKind::Unknown);
    }
    Ok(match &h[0..4] {
        b"MFK1" => PhysicalContainerKind::MemforgeMfk1,
        b"MFK2" => PhysicalContainerKind::MemforgeMfk2,
        _ => PhysicalContainerKind::Unknown,
    })
}

/// Describes how the capture was taken (aligned with project plan naming).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DumpMethod {
    Process {
        pid: u32,
    },
    /// Physical RAM via `/dev/mem` (size capped to installed RAM; kernel may restrict reads).
    PhysicalDevMem,
    /// Physical RAM via loaded `memforge_kac` LKM (`echo start` to `/proc/memforge_kac/control`).
    PhysicalKac,
}

/// One VMA region as recorded during acquisition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegionRecord {
    /// Virtual address range in tracee (inclusive start, exclusive end in maps file terms — we store raw from `/proc/pid/maps`)
    pub address_start: u64,
    pub address_end: u64,
    pub permissions: String,
    pub pathname: String,
    /// Bytes written to the artifact for this region (after per-page fill).
    pub uncompressed_bytes: u64,
    /// Pages that could not be read (kernel holes / restrictions).
    pub unreadable_pages: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpManifest {
    pub metadata: DumpMetadata,
    pub regions: Vec<RegionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpMetadata {
    pub timestamp: DateTime<Utc>,
    pub hostname: String,
    pub kernel_version: String,
    pub total_memory_bytes: u64,
    /// Sum of uncompressed bytes written to the stream.
    pub dump_size: u64,
    pub compressed_size: Option<u64>,
    /// `dump_size / compressed_size` when compressed, else 1.0
    pub compression_ratio: f32,
    pub sha256_hex: String,
    pub dump_method: DumpMethod,
    pub duration_ms: u64,
    pub tool_version: String,
    pub compression: Compression,
    /// Machine-readable interchange hints for third-party forensic tools (see `MEMORY_INTERCHANGE_SCHEMA_ID`).
    #[serde(default)]
    pub interchange: MemoryInterchange,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compression {
    None,
    Zstd { level: i32 },
}

impl DumpMetadata {
    pub fn tool_version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sniff_detects_mfk_headers() {
        let p = std::env::temp_dir().join(format!("memforge_sniff_{}.bin", std::process::id()));
        fs::write(&p, b"MFK1\x00\x00\x00\x01").unwrap();
        assert_eq!(
            sniff_physical_container(&p).unwrap(),
            PhysicalContainerKind::MemforgeMfk1
        );
        fs::write(&p, b"MFK2\x00\x00\x00\x01").unwrap();
        assert_eq!(
            sniff_physical_container(&p).unwrap(),
            PhysicalContainerKind::MemforgeMfk2
        );
        fs::write(&p, b"ZZZZ").unwrap();
        assert_eq!(
            sniff_physical_container(&p).unwrap(),
            PhysicalContainerKind::Unknown
        );
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn legacy_manifest_deserializes_without_interchange_field() {
        let json = r#"{
            "metadata": {
                "timestamp": "2020-01-01T00:00:00Z",
                "hostname": "h",
                "kernel_version": "1.0",
                "total_memory_bytes": 1,
                "dump_size": 1,
                "compressed_size": null,
                "compression_ratio": 1.0,
                "sha256_hex": "aa",
                "dump_method": "physical_dev_mem",
                "duration_ms": 0,
                "tool_version": "0.0.0",
                "compression": "none"
            },
            "regions": []
        }"#;
        let m: DumpManifest = serde_json::from_str(json).unwrap();
        assert_eq!(
            m.metadata.interchange.classification,
            MemoryImageClassification::Unknown
        );
    }
}
