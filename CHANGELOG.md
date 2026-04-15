# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- **Breaking:** Physical dump uses only `/dev/mem` (capped to reported RAM). `/proc/kcore` capture and `--physical-source` were removed; existing `.memforge.json` files that reference `physical_kcore` must be regenerated or edited.
- **Breaking:** Physical RAM dumps default to **uncompressed raw** (use `--compress` for zstd). `auto` backend tries **`/dev/mem` before** `memforge_kac` (KAC is fallback when devmem is restricted). `--compress` replaces the old hidden compatibility flag for enabling zstd on physical captures.
- **Breaking:** Removed the `memforge report` CLI subcommand. Rendering now happens via `memforge analyze` (single input) and `memforge pipeline` (end-to-end flow).
- **Breaking:** Replaced `memforge mount` (loop mount) with `memforge vfs` (FUSE-based read-only virtual forensic filesystem projection). `vfs` requires build feature `vfs-fuse` + system `libfuse`.

### Added

- Dependabot for Cargo and GitHub Actions; `.editorconfig`; GitHub issue templates (bug / feature) and security contact link.
- Sidecar manifest field `metadata.interchange` (schema `memforge.dump.interchange.v1`): classifies the capture for third-party tooling (raw linear physical vs zstd-wrapped vs memforge_kac MFK1/MFK2 vs process); HTML report listed these fields.

### Planned

- Continue simplification and hardening of the dump-first workflow.

## [0.1.0] - 2026-04-14

### Added

- CLI: `info`, `credits`, `dump` (physical RAM via `/dev/mem`, process memory), `analyze` (live, manifest, raw/zstd string skim), `pipeline`
- Dump: Zstandard default, `--no-compress`, SHA-256 sidecar manifest (`.memforge.json`), progress on TTY, disk free-space preflight
- Analysis: live triage (processes, network, modules, mounts, FD leaders, findings, risk score)
- Documentation and sample analysis artifacts, plus `examples/basic_usage.rs`
- Criterion bench `analysis_json`; integration tests (`cli_smoke`, JSON fixture)
- GitHub Actions: CI (`fmt`, `clippy`, build, benches, test) and release workflow on `v*` tags

[Unreleased]: https://github.com/cumakurt/memforge/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/cumakurt/memforge/releases/tag/v0.1.0
