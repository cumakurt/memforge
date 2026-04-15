//! CLI argument definitions for `MemForge`.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

/// Linux memory forensics and analysis (`MemForge`).
#[derive(Parser, Debug)]
#[command(
    name = "memforge",
    version,
    author = crate::credits::AUTHOR_LINE,
    about = crate::credits::SHORT_ABOUT,
    long_about = crate::credits::LONG_ABOUT
)]
pub struct Cli {
    /// Override logging (`RUST_LOG` syntax), e.g. `memforge=debug`.
    #[arg(long, global = true)]
    pub log_level: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Print hostname, kernel, memory, load from `/proc` (no dump), plus maintainer metadata.
    Info,
    /// Show maintainer, repository, and contact (representative) information.
    Credits,
    /// Memory capture: default physical RAM as uncompressed raw in the current directory
    /// (`…_phys.raw`). Use `-o` for a path; `--compress` for zstd.
    Dump(DumpArgs),
    /// Diagnose physical acquisition capability (`/dev/mem` vs `memforge_kac` fallback readiness).
    Doctor,
    /// Helpers for the bundled **memforge-kac** kernel module (GPL; build under `memforge-kac/`).
    Kac(KacArgs),
}

#[derive(Parser, Debug)]
pub struct KacArgs {
    #[command(subcommand)]
    pub sub: KacSubcommand,
}

#[derive(Subcommand, Debug)]
pub enum KacSubcommand {
    /// Report whether `/proc/memforge_kac/control` exists (module loaded).
    Status,
    /// Write `start` to the control file (requires root; starts dump per module policy).
    Trigger,
    /// Print absolute path to bundled `memforge-kac` sources (build with `make` there).
    Info,
}

#[derive(Parser, Debug)]
pub struct DumpArgs {
    /// `physical` (default) or `process` (requires `--pid`).
    #[arg(long = "type", value_enum, default_value_t = DumpType::Physical)]
    pub kind: DumpType,
    /// Output file path, or a **directory** for auto-named
    /// `HOSTNAME_YYYYMMDD_HHMMSS_phys.raw` (physical default) or `…_phys.zst`
    /// with `--compress`; process dumps default to `.zst` unless `--no-compress`.
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Optional process ID when `--type process`.
    #[arg(long)]
    pub pid: Option<u32>,
    /// Process dumps: skip zstd (write `.raw`). Physical dumps default to
    /// uncompressed raw already; conflicts with `--compress`.
    #[arg(
        long = "no-compress",
        action = clap::ArgAction::SetTrue,
        conflicts_with = "compress"
    )]
    pub no_compress: bool,
    /// Physical RAM only: compress with zstd (default off — raw linear physical
    /// for third-party tools).
    #[arg(
        long = "compress",
        action = clap::ArgAction::SetTrue,
        conflicts_with = "no_compress"
    )]
    pub compress: bool,
    /// Zstd compression level (1–22).
    #[arg(long, default_value_t = 3)]
    pub zstd_level: i32,
    /// When `--type physical`: force `/dev/mem`, force KAC, or auto
    /// (`/dev/mem` first, KAC only if restricted).
    #[arg(long, value_enum, default_value_t = PhysicalBackend::Auto)]
    pub physical_backend: PhysicalBackend,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum DumpType {
    Physical,
    Process,
}

/// How to acquire physical RAM when `--type physical` (ignored for process dumps).
#[derive(Clone, Copy, Debug, Default, ValueEnum, Eq, PartialEq)]
pub enum PhysicalBackend {
    /// `/dev/mem` first (raw linear physical); `memforge_kac` only if `/dev/mem`
    /// cannot read full RAM.
    #[default]
    Auto,
    /// Linear read `/dev/mem` only (often truncated on stock kernels).
    Devmem,
    /// Write `start` to `/proc/memforge_kac/control` (module must be loaded;
    /// `out_path` must match `--output`).
    Kac,
}
