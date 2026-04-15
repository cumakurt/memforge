//! Live progress on stderr (TTY) for long-running dumps; `tracing` when not interactive.

use std::io::IsTerminal;
use std::time::{Duration, Instant};

use indicatif::{ProgressBar, ProgressStyle};

use super::disk;

pub fn stderr_is_tty() -> bool {
    std::io::stderr().is_terminal()
}

/// Known total size (e.g. physical RAM cap): binary bytes, throughput, ETA on TTY.
pub fn physical_bytes_bar(total_bytes: u64, msg: &str) -> Option<ProgressBar> {
    if !stderr_is_tty() {
        return None;
    }
    let pb = ProgressBar::new(total_bytes.max(1));
    let style = match ProgressStyle::with_template(
        "{spinner:.cyan.bold} [{elapsed_precise}] [{wide_bar:.cyan/blue}] {binary_bytes}/{binary_total_bytes} ({percent_precise}%) · {binary_bytes_per_sec} · ETA {eta} · {msg}",
    ) {
        Ok(s) => s.progress_chars("█▉▊▋▌▍▎▏  "),
        Err(e) => {
            tracing::warn!(error = %e, "invalid progress template; using default bar");
            ProgressStyle::default_bar()
        }
    };
    pb.set_style(style);
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(Duration::from_millis(100));
    Some(pb)
}

pub fn physical_bytes_set(pb: Option<&ProgressBar>, current: u64, total: u64) {
    if let Some(pb) = pb {
        pb.set_position(current.min(total));
    }
}

pub fn physical_bytes_finish(
    pb: Option<ProgressBar>,
    read_bytes: u64,
    expected_total: u64,
    elapsed: Duration,
) {
    let Some(pb) = pb else {
        return;
    };
    pb.disable_steady_tick();
    pb.set_position(read_bytes.min(expected_total));
    let secs = elapsed.as_secs_f64().max(1e-9);
    let mib = read_bytes as f64 / (1024.0 * 1024.0);
    let mib_s = mib / secs;
    let msg = format!(
        "Done · {} · {:.1}s · ~{:.1} MiB/s",
        disk::format_binary_bytes(read_bytes),
        elapsed.as_secs_f64(),
        mib_s
    );
    if read_bytes < expected_total {
        pb.abandon_with_message(format!(
            "{} (partial: expected {})",
            msg,
            disk::format_binary_bytes(expected_total)
        ));
    } else {
        pb.finish_with_message(msg);
    }
}

/// Non-TTY: periodic line with size, rate, ETA toward `total_bytes`.
pub fn physical_non_tty_log(
    current: u64,
    total_bytes: u64,
    started: Instant,
    last_log: &mut Instant,
) {
    if stderr_is_tty() {
        return;
    }
    if last_log.elapsed() < Duration::from_secs(2) {
        return;
    }
    *last_log = Instant::now();
    let secs = started.elapsed().as_secs_f64().max(1e-9);
    let rate = current as f64 / secs;
    let eta_s = if current > 0 && current < total_bytes {
        let remain = (total_bytes - current) as f64;
        remain / rate
    } else {
        0.0
    };
    let pct = if total_bytes > 0 {
        100.0 * (current as f64 / total_bytes as f64)
    } else {
        0.0
    };
    let eta_str = if eta_s > 0.0 && eta_s < 86400.0 {
        format!(" · ETA ~{eta_s:.0}s")
    } else {
        String::new()
    };
    let mib_s = rate / (1024.0 * 1024.0);
    eprintln!(
        "  {} / {} ({:.1}%) · {:.1} MiB/s{}",
        disk::format_binary_bytes(current),
        disk::format_binary_bytes(total_bytes),
        pct,
        mib_s,
        eta_str
    );
}

pub fn process_bar(total: u64) -> Option<ProgressBar> {
    if !stderr_is_tty() {
        return None;
    }
    let pb = ProgressBar::new(total.max(1));
    let style = match ProgressStyle::with_template(
        "{spinner:.green.bold}[{elapsed_precise}] [{wide_bar:.cyan/blue}] {human_pos} / {human_len} ({eta})",
    ) {
        Ok(s) => s.progress_chars("█▉▊▋▌▍▎▏  "),
        Err(e) => {
            tracing::warn!(error = %e, "invalid process progress template; using default bar");
            ProgressStyle::default_bar()
        }
    };
    pb.set_style(style);
    pb.set_message("capturing process memory");
    Some(pb)
}

pub fn process_inc(pb: Option<&ProgressBar>, n: u64) {
    if let Some(pb) = pb {
        pb.inc(n);
    }
}

pub fn process_finish(pb: Option<ProgressBar>, total: u64, elapsed: std::time::Duration) {
    let Some(pb) = pb else {
        return;
    };
    let mib = total as f64 / (1024.0 * 1024.0);
    let secs = elapsed.as_secs_f64();
    pb.finish_with_message(format!("Finished: {mib:.1} MiB in {secs:.1}s"));
}

pub fn process_log_non_tty(done: u64, planned: u64, last_log: &mut Instant) {
    if stderr_is_tty() {
        return;
    }
    if last_log.elapsed() < Duration::from_secs(2) {
        return;
    }
    *last_log = Instant::now();
    let pct = if planned > 0 {
        100.0 * (done as f64 / planned as f64)
    } else {
        0.0
    };
    tracing::info!(
        done = done,
        planned = planned,
        percent = format!("{pct:.1}"),
        "process dump progress"
    );
}
