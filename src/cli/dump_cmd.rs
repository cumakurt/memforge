//! `memforge dump` — physical and process memory capture.

use std::path::{Path, PathBuf};

use crate::core::{DumpError, MemForgeError};

use super::args::{DumpArgs, DumpType, PhysicalBackend};

fn sanitize_hostname(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().take(48) {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "host".into()
    } else {
        out
    }
}

fn dump_path_is_directory(p: &Path) -> bool {
    if p.as_os_str().is_empty() {
        return false;
    }
    let s = p.to_string_lossy();
    if s.ends_with('/') || s.ends_with('\\') {
        return true;
    }
    if let Ok(m) = std::fs::metadata(p) {
        return m.is_dir();
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    !matches!(
        ext,
        "zst" | "raw" | "bin" | "mem" | "html" | "htm" | "json" | "csv"
    )
}

fn default_dump_basename(args: &DumpArgs) -> Result<String, MemForgeError> {
    use crate::kernel::proc;
    let snap = proc::read_system_snapshot().map_err(MemForgeError::Kernel)?;
    let host = sanitize_hostname(&snap.hostname);
    let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let mid = match args.kind {
        DumpType::Physical => "phys".to_string(),
        DumpType::Process => {
            let pid = args.pid.ok_or_else(|| {
                MemForgeError::Config(
                    "--pid is required for process memory dump (--type process)".into(),
                )
            })?;
            format!("proc{pid}")
        }
    };
    let ext = match args.kind {
        DumpType::Physical => {
            if args.compress {
                "zst"
            } else {
                "raw"
            }
        }
        DumpType::Process => {
            if args.no_compress {
                "raw"
            } else {
                "zst"
            }
        }
    };
    Ok(format!("{host}_{ts}_{mid}.{ext}"))
}

fn resolve_dump_output(args: &DumpArgs) -> Result<PathBuf, MemForgeError> {
    let base = default_dump_basename(args)?;
    match &args.output {
        None => Ok(std::env::current_dir()
            .map_err(|e| MemForgeError::Config(format!("current directory: {e}")))?
            .join(&base)),
        Some(p) => {
            if dump_path_is_directory(p) {
                std::fs::create_dir_all(p)
                    .map_err(|e| MemForgeError::Config(format!("create output directory: {e}")))?;
                Ok(p.join(&base))
            } else {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            MemForgeError::Config(format!("create parent dir: {e}"))
                        })?;
                    }
                }
                Ok(p.clone())
            }
        }
    }
}

pub fn run_dump(args: &DumpArgs) -> Result<(), MemForgeError> {
    use crate::dumper::{
        self, dump_physical_auto, dump_physical_kac, dump_physical_memory, dump_process_memory,
        write_manifest,
    };

    let output_path = resolve_dump_output(args)?;
    let compress = match args.kind {
        DumpType::Physical => args.compress,
        DumpType::Process => !args.no_compress,
    };

    tracing::debug!(
        dump_kind = ?args.kind,
        output = %output_path.display(),
        pid = ?args.pid,
        compress,
        zstd_level = args.zstd_level,
        physical_backend = ?args.physical_backend,
        "starting memory capture"
    );

    let manifest = match args.kind {
        DumpType::Process => {
            let pid = args.pid.ok_or(DumpError::MissingPid)?;
            dump_process_memory(pid, &output_path, compress, args.zstd_level)?
        }
        DumpType::Physical => match args.physical_backend {
            PhysicalBackend::Auto => dump_physical_auto(&output_path, compress, args.zstd_level)?,
            PhysicalBackend::Devmem => {
                dump_physical_memory(&output_path, compress, args.zstd_level)?
            }
            PhysicalBackend::Kac => dump_physical_kac(&output_path, compress)?,
        },
    };

    let sidecar = dumper::manifest_path_for_output(&output_path);
    write_manifest(&sidecar, &manifest)?;
    tracing::debug!(
        path = %output_path.display(),
        meta = %sidecar.display(),
        sha256 = %manifest.metadata.sha256_hex,
        bytes = manifest.metadata.dump_size,
        "dump finished"
    );
    eprintln!(
        "  {} · sha256 {}",
        crate::dumper::format_binary_bytes(manifest.metadata.dump_size),
        manifest.metadata.sha256_hex
    );
    println!("{}", output_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_hostname_preserves_alphanumeric() {
        assert_eq!(sanitize_hostname("myhost"), "myhost");
        assert_eq!(sanitize_hostname("host-01_prod"), "host-01_prod");
    }

    #[test]
    fn sanitize_hostname_replaces_special_chars() {
        assert_eq!(sanitize_hostname("my.host.com"), "my_host_com");
        assert_eq!(sanitize_hostname("host name!@#"), "host_name___");
    }

    #[test]
    fn sanitize_hostname_empty_returns_fallback() {
        assert_eq!(sanitize_hostname(""), "host");
    }

    #[test]
    fn sanitize_hostname_truncates_at_48_chars() {
        let long = "a".repeat(100);
        assert_eq!(sanitize_hostname(&long).len(), 48);
    }

    #[test]
    fn dump_path_trailing_slash_is_directory() {
        assert!(dump_path_is_directory(Path::new("/tmp/")));
        assert!(dump_path_is_directory(Path::new("output/")));
    }

    #[test]
    fn dump_path_known_extensions_are_files() {
        assert!(!dump_path_is_directory(Path::new("dump.raw")));
        assert!(!dump_path_is_directory(Path::new("dump.zst")));
        assert!(!dump_path_is_directory(Path::new("dump.json")));
    }

    #[test]
    fn dump_path_empty_is_not_directory() {
        assert!(!dump_path_is_directory(Path::new("")));
    }
}
