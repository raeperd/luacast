// JSON state printed by `snapshot` and included by `app/tests/support/mod.rs`.
// Key names and order are grepped by `scripts/verify-hotkey-focus.sh`.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub status: String,
    pub status_events: u64,
    pub runs_finished: u64,
    pub query: String,
    pub composing: bool,
    pub searching: bool,
    pub visible: bool,
    pub active: Option<bool>,
    pub rows: Vec<Row>,
    pub selected: usize,
    pub menu: Option<usize>,
    pub actions_hint: bool,
    pub scale: f32,
    pub expanded: bool,
    pub position: Option<[f32; 2]>,
    pub welcome: bool,
    pub theme: String,
    pub hotkey: Option<String>,
    pub hotkeys: Vec<String>,
    pub config: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct ActionMeta {
    #[serde(default)]
    pub keep_open: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Row {
    pub source: String,
    #[serde(default, skip_serializing)]
    pub id: usize,
    pub title: String,
    pub subtitle: String,
    pub icon: Option<String>,
    pub actions: Vec<String>,
    #[serde(default, skip_serializing)]
    pub keep_open: bool,
    #[serde(default, skip_serializing)]
    pub action_meta: Vec<ActionMeta>,
    pub score: f64,
}
