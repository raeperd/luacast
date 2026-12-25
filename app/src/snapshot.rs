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
    /// The current query's rows: empty while the previous query's are still on screen.
    pub rows: Vec<Row>,
    /// How many rows are on screen, the previous query's included.
    pub shown: usize,
    /// What the list says in place of rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    pub selected: usize,
    pub menu: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirming: Option<String>,
    /// What the page that waits for a new shortcut says: its heading, or why it refused the last keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<String>,
    /// The keycaps that page lights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<String>,
    /// The launcher's new shortcut, while the launcher asks to press it once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trying: Option<String>,
    pub actions_hint: bool,
    /// The bottom bar's text on the left.
    pub bar: String,
    /// The button in the empty search bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    /// What the bottom bar says Enter does.
    pub enter_hint: Option<String>,
    pub scale: f32,
    pub expanded: bool,
    pub position: Option<[f32; 2]>,
    pub welcome: bool,
    pub theme: String,
    pub hotkey: Option<String>,
    pub hotkeys: Vec<String>,
    pub config: serde_json::Map<String, serde_json::Value>,
    /// Milliseconds from the start of the current search to its first rows, and to its settled list.
    pub first_row_ms: Option<f64>,
    pub settled_ms: Option<f64>,
    /// How many of the icons asked for, by rows or an extension's `loaded`, have finished loading.
    pub icons_loaded: usize,
    /// The extension view in place of the root search, when one is open.
    pub view: Option<View>,
}

/// What an extension's `view` table declares, as the window shows it.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct View {
    #[serde(default)]
    pub source: String,
    pub title: String,
    pub placeholder: String,
    pub icon: Option<String>,
    #[serde(default)]
    pub layout: Layout,
    /// How many rows share a line: 1 outside a grid.
    pub columns: usize,
    /// The filter dropdown's choices; the first lists everything.
    #[serde(default)]
    pub filters: Vec<String>,
    /// The chosen filter, an index into `filters`.
    #[serde(default)]
    pub filter: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    List,
    /// The list beside a pane that shows the selected row's `detail`.
    Detail,
    /// Square cells, each showing a row's `glyph`.
    Grid,
}

/// What a detail pane shows of a row: a picture above a table.
#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Detail {
    /// An image file, shown as it is, or any other path, shown by its Finder icon.
    pub image: Option<String>,
    /// Text shown in place of the image, such as a copied note.
    pub text: Option<String>,
    /// (label, value) lines.
    #[serde(default)]
    pub metadata: Vec<(String, String)>,
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct ActionMeta {
    #[serde(default)]
    pub keep_open: bool,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub confirm: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Row {
    pub source: String,
    #[serde(default, skip_serializing)]
    pub id: usize,
    pub title: String,
    /// The extension's `id` for the row, which learned picks key on in place of the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub subtitle: String,
    pub icon: Option<String>,
    pub actions: Vec<String>,
    /// The title of what Enter does, shown beside ↵ in the bottom bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    /// Keys shown at the row's end, written as the config writes a hotkey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    /// Text of a button that runs the row, at the end of the search bar while nothing is typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    /// A character or two drawn large in place of the icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    /// The header a view lists the row under, shared with the rows next to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(default, skip_serializing)]
    pub keep_open: bool,
    #[serde(default, skip_serializing)]
    pub confirm: Option<String>,
    /// `learn = false` in Lua: the row's picks are neither recorded nor used.
    #[serde(default, skip_serializing)]
    pub no_learn: bool,
    #[serde(default, skip_serializing)]
    pub action_meta: Vec<ActionMeta>,
    pub score: f64,
    /// From an extension whose keyword was typed: listed above the plain search's rows, whatever their scores.
    #[serde(default, skip_serializing)]
    pub keyword: bool,
    /// What `score` gained from the user's picks.
    #[serde(default, skip_serializing)]
    pub boost: f64,
}
