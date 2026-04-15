use colored::Colorize;
use memforge::cli;
use memforge::core::MemForgeError;

fn main() {
    if let Err(e) = try_main() {
        eprintln!("{} {e}", "error:".red().bold());
        std::process::exit(1);
    }
}

fn try_main() -> Result<(), MemForgeError> {
    // If the user only asks for `--help` / `-h`, clap exits before subcommands;
    // we still parse to support `memforge info` etc.
    cli::run()
}
