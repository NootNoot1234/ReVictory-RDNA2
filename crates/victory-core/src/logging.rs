//! One tracing setup for every binary.
//!
//! Format: `HH:MM:SS.mmm LEVEL [tag] message fields...`
//!
//! Filter with `VICTORY_LOG` (falls back to `RUST_LOG`), e.g.
//! `VICTORY_LOG=victory_loader=trace,info`. Verbose periodic profiler dumps
//! use target [`STATS_TARGET`] (`victory::stats`) and are suppressed by
//! default; enable them with `VICTORY_STATS_LOG=1` or
//! `VICTORY_LOG=victory::stats=info,info`. Debug and trace output exist
//! only in builds with the `diagnostics` feature; a plain release build
//! logs info and above whatever the filter asks for.

use std::fmt;
use std::io::{IsTerminal, Write as _};
use std::sync::OnceLock;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;

/// Tracing target for verbose periodic profiler/telemetry dumps.
/// Hidden by default; opt in with `VICTORY_STATS_LOG=1` or
/// `VICTORY_LOG=victory::stats=info`.
pub const STATS_TARGET: &str = "victory::stats";

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// Whether verbose periodic profiler telemetry (`VICTORY_STATS_LOG=1` or an
/// explicit `victory::stats` directive in `VICTORY_LOG`/`RUST_LOG`) is active.
pub fn stats_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        stats_enabled_from(
            std::env::var("VICTORY_STATS_LOG").ok().as_deref(),
            std::env::var("VICTORY_LOG")
                .or_else(|_| std::env::var("RUST_LOG"))
                .ok()
                .as_deref(),
        )
    })
}

fn stats_enabled_from(stats_env: Option<&str>, log_env: Option<&str>) -> bool {
    if let Some(v) = stats_env {
        let v = v.trim();
        if v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes") || v.eq_ignore_ascii_case("on") {
            return true;
        }
        if v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("no") || v.eq_ignore_ascii_case("off") {
            return false;
        }
    }
    if let Some(filter) = log_env {
        return filter_mentions_stats(filter) && !filter.contains("victory::stats=off");
    }
    false
}

fn filter_mentions_stats(filter: &str) -> bool {
    filter.split(',').any(|part| {
        let target = part.trim().split('=').next().unwrap_or("");
        target == STATS_TARGET || target == "victory::stats"
    })
}

fn build_filter(default_level: &str, log_env: Option<&str>, stats: bool) -> EnvFilter {
    let base = log_env
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_level);
    let spec = if !stats && !filter_mentions_stats(base) {
        format!("{base},{STATS_TARGET}=off")
    } else {
        base.to_owned()
    };
    EnvFilter::try_new(&spec).unwrap_or_else(|_| {
        let fallback = if stats {
            default_level.to_owned()
        } else {
            format!("{default_level},{STATS_TARGET}=off")
        };
        EnvFilter::new(fallback)
    })
}

pub fn init(default_level: &str) {
    let log_env = std::env::var("VICTORY_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok();
    let stats = stats_enabled();
    let filter = build_filter(default_level, log_env.as_deref(), stats);
    let stderr_ansi = std::io::stderr().is_terminal();

    let file = log_file();
    let ansi = stderr_ansi && file.is_none();
    let _ = OUTPUTS.set(std::sync::Mutex::new(Outputs { file, closed: false }));
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .event_format(CompactFormat)
                .with_ansi(ansi)
                .with_writer(output_writer),
        )
        .try_init();
}

// One guard spans a whole formatted event, not each fragment. Shutdown
// takes the same lock, waits for an in-flight line, and seals both sinks so
// background producers cannot start another partial line during termination.
struct Outputs {
    file: Option<std::fs::File>,
    closed: bool,
}
impl Outputs {
    fn seal(&mut self) {
        self.closed = true;
        if let Some(file) = self.file.take() { let _ = file.sync_all(); }
    }
}
static OUTPUTS: OnceLock<std::sync::Mutex<Outputs>> = OnceLock::new();

struct OutputWriter<'a>(std::sync::MutexGuard<'a, Outputs>);

fn output_writer() -> OutputWriter<'static> {
    OutputWriter(OUTPUTS.get_or_init(|| std::sync::Mutex::new(Outputs {
        file: None, closed: false,
    })).lock().unwrap_or_else(|e| e.into_inner()))
}

impl std::io::Write for OutputWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.0.closed {
            if let Some(file) = &mut self.0.file { file.write_all(bytes)?; }
            std::io::stderr().lock().write_all(bytes)?;
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(file) = &mut self.0.file { file.flush()?; }
        std::io::stderr().lock().flush()
    }
}

/// Finish the current event, seal tracing's sinks and flush the run log.
/// Call before forcibly ending threads, never from an exception handler or
/// while holding another logging guard. A separate hard-exit watchdog must
/// cover a producer/I/O that never releases the lock.
pub fn shutdown() {
    if let Some(outputs) = OUTPUTS.get() {
        let mut outputs = outputs.lock().unwrap_or_else(|e| e.into_inner());
        outputs.seal();
        let _ = std::io::stderr().lock().flush();
        let _ = std::io::stdout().lock().flush();
    }
}

/// Compact human-readable log formatter:
/// `HH:MM:SS.mmm INFO  [gpu] message key=value`
struct CompactFormat;

impl<S, N> FormatEvent<S, N> for CompactFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let ansi = writer.has_ansi_escapes();
        let (h, m, s, ms) = local_hms_ms();
        let tag = short_target(meta.target());
        let level = *meta.level();

        if ansi {
            let level_color = match level {
                Level::ERROR => "\x1b[1;31m",
                Level::WARN => "\x1b[33m",
                Level::INFO => "\x1b[32m",
                Level::DEBUG => "\x1b[34m",
                Level::TRACE => "\x1b[35m",
            };
            write!(
                writer,
                "\x1b[2m{h:02}:{m:02}:{s:02}.{ms:03}\x1b[0m {level_color}{:<5}\x1b[0m \x1b[36m[{tag}]\x1b[0m ",
                level.as_str()
            )?;
        } else {
            write!(
                writer,
                "{h:02}:{m:02}:{s:02}.{ms:03} {:<5} [{tag}] ",
                level.as_str()
            )?;
        }

        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// Maps verbose Rust module targets to concise subsystem tags.
pub fn short_target(target: &str) -> &str {
    if target == STATS_TARGET {
        return "stats";
    }
    if target == "victory_gpu::vram"
        || target.starts_with("victory_gpu::vram::")
        || target == "victory_gpu::pool"
        || target.starts_with("victory_gpu::pool::")
        || target == "victory_gpu::residency"
    {
        return "vram";
    }
    if target == "victory_gpu::pipeline" || target.starts_with("victory_gpu::pipeline::") {
        return "pipe";
    }
    if target == "victory_gpu::shader_cache" || target == "victory_shader" || target.starts_with("victory_shader::") {
        return "shader";
    }
    if target == "victory_gpu::framegen" || target.starts_with("victory_gpu::framegen::") {
        return "fg";
    }
    if target == "victory_gpu::dlss" || target.starts_with("victory_gpu::dlss::") {
        return "dlss";
    }
    if target == "victory_gpu::overlay" || target.starts_with("victory_gpu::overlay::") {
        return "ui";
    }
    if target == "victory_gpu::replay" || target.starts_with("victory_gpu::replay::") || target == "victory_replay" || target.starts_with("victory_replay::") {
        return "replay";
    }
    if target == "victory_gpu" || target.starts_with("victory_gpu::") {
        return "gpu";
    }
    if target.starts_with("victory_hle::modules::dstorage")
        || target.starts_with("victory_hle::title_stream")
        || target.starts_with("victory_hle::title_pump")
    {
        return "stream";
    }
    if target.starts_with("victory_hle::modules::audio")
        || target.starts_with("victory_hle::bink")
        || target.starts_with("victory_hle::modules::apu")
        || target.starts_with("victory_hle::modules::dsp")
    {
        return "audio";
    }
    if target.starts_with("victory_hle::modules::fidelityfx") {
        return "fsr";
    }
    if target.starts_with("victory_hle::modules::xmem") {
        return "mem";
    }
    if target.starts_with("victory_hle::modules::gameinput") {
        return "input";
    }
    if target.starts_with("victory_hle::modules::lifecycle") {
        return "life";
    }
    if target == "victory_hle" || target.starts_with("victory_hle::") {
        return "hle";
    }
    if target == "victory_loader" || target.starts_with("victory_loader::") {
        return "loader";
    }
    if target == "victory_formats" || target.starts_with("victory_formats::") {
        return "fmt";
    }
    if target == "victory_pipeline" || target.starts_with("victory_pipeline::") {
        return "cache";
    }
    if target == "victory_game" || target.starts_with("victory_game::") {
        return "game";
    }
    if target == "victory_core" || target.starts_with("victory_core::") {
        return "core";
    }
    if target == "victory" || target.starts_with("victory::") {
        return "app";
    }
    target.rsplit("::").next().unwrap_or(target)
}

#[cfg(windows)]
fn local_hms_ms() -> (u16, u16, u16, u16) {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut st = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    // SAFETY: `st` is a valid writable SYSTEMTIME struct.
    unsafe { GetLocalTime(&mut st) };
    (st.wHour, st.wMinute, st.wSecond, st.wMilliseconds)
}

#[cfg(not(windows))]
fn local_hms_ms() -> (u16, u16, u16, u16) {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs() % 86_400;
    let h = (secs / 3600) as u16;
    let m = ((secs % 3600) / 60) as u16;
    let s = (secs % 60) as u16;
    let ms = dur.subsec_millis() as u16;
    (h, m, s, ms)
}

/// `VICTORY_LOG_FILE=<path>`: the same lines also go to that file (created
/// or truncated), so a run's numbers can be read afterwards. Logs carry game
/// data, so the path must be outside the repository (`policy`); a refused or
/// unopenable path is reported on stderr and the run goes on without it.
fn log_file() -> Option<std::fs::File> {
    let path = std::path::PathBuf::from(std::env::var_os("VICTORY_LOG_FILE")?);
    if let Err(e) = crate::policy::ensure_outside_repo(&path) {
        eprintln!("VIctory: VICTORY_LOG_FILE refused: {e}");
        return None;
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(dir);
    }
    // Emptied, then written at its end: `last_words` appends to it through a
    // handle of its own, and a handle that writes at its own position would
    // write over those lines.
    std::fs::File::create(&path)
        .and_then(|_| std::fs::OpenOptions::new().append(true).open(&path))
        .map_err(|e| eprintln!("VIctory: VICTORY_LOG_FILE {}: {e}", path.display()))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_writer_keeps_complete_lines_and_rejects_late_producers() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shutdown.log");
        let outputs = std::sync::Mutex::new(Outputs {
            file: Some(std::fs::File::create(&path).unwrap()), closed: false,
        });
        {
            let mut writer = OutputWriter(outputs.lock().unwrap());
            writer.write_all(b"shutdown test: ").unwrap();
            writer.write_all(b"complete event\n").unwrap();
        }
        outputs.lock().unwrap().seal();
        OutputWriter(outputs.lock().unwrap()).write_all(b"late partial event").unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"shutdown test: complete event\n");
    }

    #[test]
    fn maps_verbose_targets_to_short_tags() {
        assert_eq!(short_target("victory::stats"), "stats");
        assert_eq!(short_target("victory_gpu::host"), "gpu");
        assert_eq!(short_target("victory_gpu::vram"), "vram");
        assert_eq!(short_target("victory_gpu::pipeline::make"), "pipe");
        assert_eq!(short_target("victory_shader::emit"), "shader");
        assert_eq!(short_target("victory_hle::modules::dstorage"), "stream");
        assert_eq!(short_target("victory_hle::modules::lifecycle"), "life");
        assert_eq!(short_target("victory_hle::modules::fidelityfx"), "fsr");
        assert_eq!(short_target("victory_loader::windows"), "loader");
        assert_eq!(short_target("victory::run"), "app");
        assert_eq!(short_target("some_other::module"), "module");
    }

    #[test]
    fn stats_disabled_by_default_and_enabled_by_env_or_filter() {
        assert!(!stats_enabled_from(None, None));
        assert!(!stats_enabled_from(Some("0"), None));
        assert!(!stats_enabled_from(Some("off"), Some("victory::stats=info")));
        assert!(stats_enabled_from(Some("1"), None));
        assert!(stats_enabled_from(Some("true"), None));
        assert!(stats_enabled_from(None, Some("info,victory::stats=info")));
        assert!(!stats_enabled_from(None, Some("info,victory::stats=off")));
        assert!(!stats_enabled_from(None, Some("debug")));
    }

    #[test]
    fn filter_suppresses_stats_target_unless_enabled() {
        let f_off = build_filter("info", None, false).to_string();
        assert!(f_off.contains("victory::stats=off"), "{f_off}");
        let f_on = build_filter("info", None, true).to_string();
        assert!(!f_on.contains("victory::stats=off"), "{f_on}");
    }
}
