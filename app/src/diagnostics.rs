use crate::model::{Bounds, GroupId, WindowId};
use serde_json::{json, Value};
use std::{
    backtrace::Backtrace,
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: u64 = 512 * 1024;
const ARCHIVES: usize = 3;
const RECENT: usize = 12;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: &str = if cfg!(debug_assertions) { "debug" } else { "release" };

static TRACE_LAYOUT: OnceLock<bool> = OnceLock::new();
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

struct Log {
    folder: PathBuf,
    session: u128,
    recent: VecDeque<Value>,
}

fn now() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

fn lock() -> Option<std::sync::MutexGuard<'static, Log>> {
    Some(LOG.get()?.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

pub fn folder(config: &Path) -> PathBuf {
    let directory = config.parent().unwrap_or_else(|| Path::new(".")).join("logs");
    match config.file_name().and_then(|file| file.to_str()) {
        Some("settings.json" | "window-weave.json") | None => directory,
        Some(file) => directory.join(file),
    }
}

impl Log {
    fn append(&self, entry: &Value) -> io::Result<()> {
        let _timing = Timing::start(Phase::LogWrite);
        let mut line = serde_json::to_vec(entry)?;
        line.push(10);
        let current = self.folder.join("window-weave.jsonl");
        if fs::metadata(&current).is_ok_and(|info| info.len() + line.len() as u64 > MAX_BYTES) {
            for index in (1..ARCHIVES).rev() {
                let source = self.folder.join(format!("window-weave.{index}.jsonl"));
                if source.exists() {
                    fs::rename(source, self.folder.join(format!("window-weave.{}.jsonl", index + 1)))?;
                }
            }
            fs::rename(&current, self.folder.join("window-weave.1.jsonl"))?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(current)?;
        file.write_all(&line)
    }

    fn record(&mut self, action: &'static str, phase: &'static str, result: &'static str,
              group: Option<GroupId>, window: Option<WindowId>, metrics: Value, include_recent: bool) {
        let mut entry = json!({
            "time_unix_ms": now(), "version": VERSION, "build": BUILD, "session": self.session,
            "pid": std::process::id(), "action": action, "phase": phase, "result": result,
            "group": group, "hwnd": window, "metrics": metrics,
        });
        if include_recent {
            entry["recent"] = json!(self.recent);
        }
        let _ = self.append(&entry);
        let summary = json!({
            "time_unix_ms": entry["time_unix_ms"], "action": action, "phase": phase,
            "result": result, "group": group, "hwnd": window,
        });
        self.recent.push_back(summary);
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }
    }
}

pub fn start(config: &Path) {
    let _ = TRACE_LAYOUT.set(std::env::var_os("WINDOW_WEAVE_TRACE_LAYOUT").as_deref() == Some(std::ffi::OsStr::new("1")));
    let folder = folder(config);
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let marker = folder.join("session.active");
    let previous = fs::read_to_string(&marker).ok().and_then(|value| value.parse::<u64>().ok());
    let log = Log { folder, session: now(), recent: VecDeque::new() };
    let _ = fs::write(&marker, log.session.to_string());
    if LOG.set(Mutex::new(log)).is_err() {
        return;
    }
    if let (Some(previous), Some(mut log)) = (previous, lock()) {
        log.record("session", "previous_exit", "unexpected", None, None, json!({"previous_session": previous}), false);
    }
    if let Some(mut log) = lock() {
        log.record("session", "start", "ok", None, None,
            json!({"executable": std::env::current_exe().ok()}), false);
    }
    if std::env::var_os("WINDOW_WEAVE_PROFILE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        PROFILE.set(Some(Profile::default()));
    }
    std::panic::set_hook(Box::new(|panic| {
        if let Some(mut log) = LOG.get().and_then(|log| log.try_lock().ok()) {
            let location = panic.location().map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
            // Panic payloads can contain user-provided strings.
            let trace: String = Backtrace::force_capture().to_string().chars().take(32_768).collect();
            log.record("panic", "rust", "fatal", None, None, json!({"location": location, "backtrace": trace}), true);
        }
    }));
}

pub fn finish(ok: bool) {
    if let Some(mut log) = lock() {
        if let Some(profile) = PROFILE.take() {
            let metrics = PHASES.into_iter().zip(profile).map(|(name, sample)| {
                (name.to_owned(), json!({"count": sample.count, "elapsed_us": sample.elapsed.as_micros()}))
            }).collect::<serde_json::Map<_, _>>();
            log.record("performance", "summary", "ok", None, None, Value::Object(metrics), false);
        }
        log.record("session", "exit", if ok { "normal" } else { "framework_error" }, None, None, Value::Null, true);
        let _ = fs::remove_file(log.folder.join("session.active"));
    }
}

pub fn event(action: &'static str, phase: &'static str, result: &'static str,
             group: Option<GroupId>, window: Option<WindowId>) {
    if let Some(mut log) = lock() {
        log.record(action, phase, result, group, window, Value::Null, result == "failed");
    }
}

pub fn transition(source: &'static str, group: GroupId, selected: WindowId, target: WindowId, foreground: WindowId) {
    if let Some(mut log) = lock() {
        log.record("focus", source, "observed", Some(group), Some(target),
            json!({"foreground": foreground, "selected": selected, "target": target}), false);
    }
}

pub fn selection_snapshot(phase: &'static str, group: GroupId, from: WindowId, to: WindowId) {
    if !TRACE_LAYOUT.get().copied().unwrap_or(false) { return; }
    let metrics = json!({
        "foreground": crate::platform::foreground(),
        "source": crate::platform::transition_window(from),
        "destination": crate::platform::transition_window(to),
    });
    if let Some(mut log) = lock() {
        log.record("selection_layout", phase, "observed", Some(group), Some(to), metrics, false);
    }
}

pub fn bar(phase: &'static str, view: &crate::platform::BarView, window: WindowId, visible: bool, z_order_changed: bool) {
    if !TRACE_LAYOUT.get().copied().unwrap_or(false) { return; }
    if let Some(mut log) = lock() {
        log.record("bar", phase, "observed", Some(view.group), Some(window),
            json!({"foreground": crate::platform::foreground(), "selected": view.selected, "anchor": view.anchor,
                "visible": visible, "topmost": view.topmost, "z_order_changed": z_order_changed,
                "bar": view.area, "anchor_frame": crate::platform::frame(view.anchor),
                "alphas": view.chips.iter().map(|chip| chip.alpha).collect::<Vec<_>>() }), false);
    }
}

pub fn geometry(phase: &'static str, group: GroupId, window: WindowId,
                before: Option<Bounds>, requested: Option<Bounds>, after: Option<Bounds>) {
    if let Some(mut log) = lock() {
        log.record("layout", phase, "observed", Some(group), Some(window),
                   json!({"before": before, "requested": requested, "after": after}), false);
    }
}

const PHASES: [&str; 6] = ["tick", "scan", "bars", "bar_paint", "log_write", "settings"];
type Profile = [Sample; PHASES.len()];

#[derive(Clone, Copy, Default)]
struct Sample {
    count: u64,
    elapsed: std::time::Duration,
}

#[derive(Clone, Copy)]
pub enum Phase { Tick, Scan, Bars, BarPaint, LogWrite, Settings }

thread_local! {
    static PROFILE: std::cell::Cell<Option<Profile>> = const { std::cell::Cell::new(None) };
}

pub struct Timing(Phase, Option<std::time::Instant>);

impl Timing {
    pub fn start(phase: Phase) -> Self {
        Self(phase, PROFILE.with(|profile| profile.get().is_some()).then(std::time::Instant::now))
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            PROFILE.with(|slot| {
                if let Some(mut profile) = slot.get() {
                    let sample = &mut profile[self.0 as usize];
                    sample.count += 1;
                    sample.elapsed += start.elapsed();
                    slot.set(Some(profile));
                }
            });
        }
    }
}
