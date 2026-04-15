//! `memforge kac` — helpers for the bundled `memforge_kac` kernel module.

use std::path::{Path, PathBuf};

use crate::core::paths::MEMFORGE_KAC_CONTROL;
use crate::core::utils::is_effective_root;
use crate::core::MemForgeError;

use super::args::{KacArgs, KacSubcommand};

/// Path to `memforge-kac` sources next to this crate
/// (`memforge kac info` prints the resolved path at runtime).
pub fn memforge_kac_source_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("memforge-kac")
}

pub fn run_kac(args: &KacArgs) -> Result<(), MemForgeError> {
    match args.sub {
        KacSubcommand::Status => {
            let p = Path::new(MEMFORGE_KAC_CONTROL);
            if p.exists() {
                println!(
                    "memforge_kac: loaded (control file present: {})",
                    p.display()
                );
            } else {
                println!("memforge_kac: not loaded (missing: {})", p.display());
            }
            Ok(())
        }
        KacSubcommand::Trigger => {
            if !is_effective_root() {
                return Err(MemForgeError::PrivilegeRequired(
                    "writing memforge_kac control requires root",
                ));
            }
            std::fs::write(MEMFORGE_KAC_CONTROL, b"start\n")?;
            println!("wrote start to {MEMFORGE_KAC_CONTROL}");
            Ok(())
        }
        KacSubcommand::Info => {
            let dir = memforge_kac_source_dir();
            println!("{}", dir.display());
            if !dir.join("Makefile").is_file() {
                tracing::warn!(
                    path = %dir.display(),
                    "memforge-kac Makefile not found; expected bundled sources next to the crate"
                );
            }
            Ok(())
        }
    }
}
