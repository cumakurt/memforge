//! CLI entry point and subcommand dispatch.

mod args;
mod doctor_cmd;
mod dump_cmd;
mod kac_cmd;

use clap::Parser;

use crate::core::utils::is_effective_root;
use crate::core::{Config, MemForgeError};
use crate::kernel::proc;

use args::DumpType;
pub use args::{Cli, Commands, DumpArgs, KacArgs, PhysicalBackend};

/// Entry point for the `memforge` binary.
pub fn run() -> Result<(), MemForgeError> {
    let cli = Cli::parse();

    let mut config = Config::load_user_overrides();
    if let Some(ref level) = cli.log_level {
        config.log_filter.clone_from(level);
    }
    config.init_tracing();

    tracing::debug!(?cli, "parsed CLI");

    match cli.command {
        Commands::Info => {
            let snap = proc::read_system_snapshot().map_err(MemForgeError::Kernel)?;
            let envelope = crate::credits::info_envelope(snap);
            let json = serde_json::to_string_pretty(&envelope)
                .map_err(|e| MemForgeError::Config(format!("serialize system snapshot: {e}")))?;
            println!("{json}");
            Ok(())
        }
        Commands::Credits => {
            println!("{}", crate::credits::CREDITS_TEXT);
            Ok(())
        }
        Commands::Dump(ref args) => {
            match args.kind {
                DumpType::Physical if !is_effective_root() => {
                    tracing::warn!("`/dev/mem` physical RAM capture requires root");
                }
                DumpType::Process => {
                    let self_pid = std::process::id();
                    if args.pid != Some(self_pid) && !is_effective_root() {
                        tracing::warn!(
                            "capturing another PID often requires root or ptrace permissions"
                        );
                    }
                }
                DumpType::Physical => {}
            }
            dump_cmd::run_dump(args)
        }
        Commands::Doctor => doctor_cmd::run_doctor(),
        Commands::Kac(ref args) => kac_cmd::run_kac(args),
    }
}
