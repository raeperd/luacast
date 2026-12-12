// Settings in <data dir>/config.json: parsed into `Settings` on load and on every file change.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Duration;

use serde_json::{Map, Value, json};

pub type Raw = Map<String, Value>;

const HOTKEY: &str = "ctrl+alt+space";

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
    // A map to what a hotkey presses: a query to type, or `{ "run": id }`.
    Actions,
}

// A key that is not listed takes any value: extensions keep their own settings here.
const SCHEMA: &[(&str, Kind)] = &[
    ("hotkey", Kind::String),
    ("theme", Kind::OneOf(&["dark", "light", "system"])),
    ("size", Kind::OneOf(&["default", "large", "larger"])),
    ("window_mode", Kind::OneOf(&["expanded", "compact"])),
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

pub enum Theme {
    Dark,
    Light,
    System,
}

pub struct Settings {
    pub hotkey: String,
    pub hotkeys: Raw,
    pub theme: Theme,
    pub scale: f32,
    pub compact: bool,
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
    *CURRENT.write().unwrap() = load();
    VERSION.fetch_add(1, Ordering::Release);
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
        hotkey: str("hotkey").unwrap_or(HOTKEY).into(),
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
        compact: str("window_mode") == Some("compact"),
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
            .is_some_and(|o| o.values().all(|v| v.is_string() || v.get("run").and_then(Value::as_str).is_some())),
        None => true,
    }
}

pub fn set(field: &str, value: Value) {
    let path = data_dir().join("config.json");
    let Ok(mut file) = std::fs::read(&path).map_or_else(|_| Ok(Raw::new()), |b| serde_json::from_slice::<Raw>(&b))
    else {
        return;
    };
    if !valid(field, &value) {
        return;
    }
    file.insert(field.into(), value);
    _ = std::fs::create_dir_all(path.parent().unwrap());
    _ = std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap() + "\n");
    *CURRENT.write().unwrap() = Arc::new(parse(file));
    VERSION.fetch_add(1, Ordering::Release);
}

pub fn create() -> bool {
    let path = data_dir().join("config.json");
    if path.exists() {
        return false;
    }
    _ = std::fs::create_dir_all(path.parent().unwrap());
    _ = std::fs::write(&path, format!("{{\n  \"hotkey\": \"{HOTKEY}\"\n}}\n"));
    true
}

fn load() -> Arc<Settings> {
    let bytes = std::fs::read(data_dir().join("config.json")).ok();
    Arc::new(parse(bytes.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LUACAST_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".luacast"))
}
