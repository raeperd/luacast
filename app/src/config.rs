// Settings in <data dir>/config.json: parsed into `Settings` on load and on every file change.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use std::time::Duration;

use serde_json::{Map, Value, json};

pub type Raw = Map<String, Value>;

// `config_valid` in api.lua matches these names as serialized; `string` and `boolean` are also Lua's type names.
#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    String,
    Boolean,
    Uint,
    OneOf(&'static [&'static str]),
    Strings,
    StringMap,
    // A map to what a hotkey presses: a query to type, `{ "run": query }` or `{ "open": extension }`.
    Actions,
}

// A key that is not listed takes any value: extensions keep their own settings here.
const SCHEMA: &[(&str, Kind)] = &[
    ("hotkey", Kind::String),
    ("theme", Kind::OneOf(&["dark", "light", "system"])),
    ("size", Kind::OneOf(&["default", "large", "larger"])),
    ("keep_query_seconds", Kind::Uint),
    ("launch_at_login", Kind::Boolean),
    ("drag_to_move", Kind::Boolean),
    ("app_dirs", Kind::Strings),
    ("hidden", Kind::Strings),
    ("favorites", Kind::Strings),
    ("disabled", Kind::Strings),
    ("aliases", Kind::StringMap),
    ("hotkeys", Kind::Actions),
    ("learn_picks", Kind::Boolean),
];

#[derive(Clone)]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Clone)]
pub struct Settings {
    /// Why the file could not be read or written. The other settings are then the last good ones.
    pub error: Option<String>,
    pub hotkey: Option<String>,
    pub hotkeys: Raw,
    pub theme: Theme,
    pub scale: f32,
    pub keep_query: Duration,
    pub launch_at_login: bool,
    pub drag_to_move: bool,
    pub clipboard_history: bool,
    pub learn_picks: bool,
    pub disabled: HashSet<String>,
    raw: Arc<Raw>,
}

static CURRENT: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(|| RwLock::new(load()));
static VERSION: AtomicU64 = AtomicU64::new(1);
// Held from reading the file until its settings are stored: extensions write from their own threads
// while the watcher reloads, and each would undo the other.
static FILE: Mutex<()> = Mutex::new(());

pub fn get() -> Arc<Settings> {
    CURRENT.read().unwrap().clone()
}
// The whole file, for the keys only extensions know.
pub fn raw() -> Arc<Raw> {
    get().raw.clone()
}
pub fn version() -> u64 {
    VERSION.load(Ordering::Acquire)
}
pub fn reload() {
    let _file = FILE.lock().unwrap();
    store(read());
}
// What a worker checks a `luacast.config` write against, before the write reaches `set`.
pub fn schema() -> Value {
    SCHEMA.iter().map(|(field, kind)| (field.to_string(), json!(kind))).collect::<Raw>().into()
}

fn parse(raw: Raw) -> Settings {
    let str = |k: &str| raw.get(k).and_then(Value::as_str);
    let flag = |k: &str, default| raw.get(k).and_then(Value::as_bool).unwrap_or(default);
    let disabled = raw.get("disabled").and_then(Value::as_array).into_iter().flatten();
    Settings {
        error: None,
        hotkey: str("hotkey").map(Into::into),
        hotkeys: raw.get("hotkeys").and_then(Value::as_object).cloned().unwrap_or_default(),
        theme: match str("theme") {
            Some("light") => Theme::Light,
            Some("system") => Theme::System,
            _ => Theme::Dark,
        },
        scale: match str("size") {
            Some("large") => 1.1,
            Some("larger") => 1.2,
            _ => 1.,
        },
        keep_query: Duration::from_secs(raw.get("keep_query_seconds").and_then(Value::as_u64).unwrap_or(0)),
        launch_at_login: flag("launch_at_login", false),
        drag_to_move: flag("drag_to_move", false),
        clipboard_history: flag("clipboard_history", true),
        learn_picks: flag("learn_picks", true),
        disabled: disabled.filter_map(|v| v.as_str().map(str::to_string)).collect(),
        raw: Arc::new(raw),
    }
}

fn valid(field: &str, v: &Value) -> bool {
    match SCHEMA.iter().find(|(f, _)| *f == field).map(|(_, kind)| kind) {
        Some(Kind::String) => v.is_string(),
        Some(Kind::Boolean) => v.is_boolean(),
        Some(Kind::Uint) => v.as_u64().is_some(),
        Some(Kind::OneOf(options)) => v.as_str().is_some_and(|s| options.contains(&s)),
        Some(Kind::Strings) => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
        Some(Kind::StringMap) => v.as_object().is_some_and(|o| o.values().all(Value::is_string)),
        Some(Kind::Actions) => v
            .as_object()
            .is_some_and(|o| o.values().all(|v| v.is_string() || v["run"].is_string() || v["open"].is_string())),
        None => true,
    }
}

pub fn set(field: &str, value: Value) {
    if !valid(field, &value) {
        return;
    }
    let _file = FILE.lock().unwrap();
    let written = read().and_then(|mut file| {
        file.insert(field.into(), value);
        write(&file).map_err(|e| format!("Error in config.json: {e}"))?;
        Ok(file)
    });
    store(written.map_err(|e| format!("Not saved. {e}")));
}

// A refused write counts as a change too: the extension that made it already shows the new value.
fn store(file: Result<Raw, String>) {
    let settings = file.map_or_else(|e| Settings { error: Some(e), ..(*get()).clone() }, parse);
    *CURRENT.write().unwrap() = Arc::new(settings);
    VERSION.fetch_add(1, Ordering::Release);
}

fn load() -> Arc<Settings> {
    // With no good settings to keep, copies stay unrecorded: the file may be the one that turns that off.
    let unknown = |e| Settings { error: Some(e), clipboard_history: false, ..parse(Raw::new()) };
    Arc::new(read().map_or_else(unknown, parse))
}

fn read() -> Result<Raw, String> {
    let bytes = match std::fs::read(data_dir().join("config.json")) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Raw::new()),
        bytes => bytes.map_err(|e| format!("Error in config.json: {e}"))?,
    };
    serde_json::from_slice(&bytes).map_err(|e| {
        let (what, mut line) = (e.to_string(), e.line());
        let what = what.split(" at line ").next().unwrap();
        // An extra or a missing comma is reported where the next token starts, often a line further down.
        if what == "trailing comma" || what.starts_with("expected `,`") {
            let above: usize = bytes.split_inclusive(|b| *b == b'\n').take(line - 1).map(<[u8]>::len).sum();
            let before = bytes[..above + e.column().saturating_sub(1)].trim_ascii_end();
            line = 1 + before.iter().filter(|b| **b == b'\n').count();
        }
        format!("Error in config.json line {line}: {what}")
    })
}

fn write(file: &Raw) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    // Renaming over a link to a dotfile would replace the link. One whose file is not there yet has no canonical path.
    let link = dir.join("config.json");
    let linked = link.canonicalize().or_else(|_| link.read_link().map(|to| dir.join(to)));
    let path = linked.unwrap_or(link);
    let staged = path.with_extension("json.tmp");
    // For the file's permissions, which a new file would not have.
    _ = std::fs::copy(&path, &staged);
    std::fs::write(&staged, serde_json::to_string_pretty(file).unwrap() + "\n")
        .and_then(|()| std::fs::rename(&staged, &path))
        .inspect_err(|_| _ = std::fs::remove_file(&staged))
}

/// The data folder of `luacast try`, set before any other thread runs.
pub static TRIAL_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn data_dir() -> PathBuf {
    TRIAL_DIR
        .get()
        .cloned()
        .or_else(|| std::env::var_os("LUACAST_DATA_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".luacast"))
}
