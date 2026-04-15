//! Integration-style checks for the `memforge` binary (requires `cargo test`).

use std::process::Command;

fn memforge_exe() -> std::ffi::OsString {
    std::env::var_os("CARGO_BIN_EXE_memforge").expect(
        "CARGO_BIN_EXE_memforge must be set — run tests with `cargo test` from the memforge crate",
    )
}

#[test]
fn help_exits_zero() {
    let status = Command::new(memforge_exe())
        .arg("--help")
        .status()
        .expect("spawn memforge");
    assert!(status.success(), "--help should exit 0");
}

#[test]
fn help_mentions_memforge() {
    let out = Command::new(memforge_exe())
        .arg("--help")
        .output()
        .expect("spawn memforge");
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.to_lowercase().contains("memforge"),
        "help output should mention MemForge"
    );
}

#[test]
fn credits_runs() {
    let out = Command::new(memforge_exe())
        .arg("credits")
        .output()
        .expect("spawn memforge credits");
    assert!(
        out.status.success(),
        "credits stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
