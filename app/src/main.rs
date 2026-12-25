// Thin Rune UI shell: a non-activating launcher panel forwarding input to the extension engine.

mod config;
mod extensions;
mod mac;
mod picks;
mod shortcut_page;
mod snapshot;
mod updates;
mod watch;

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::BufRead;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use rune::{
    App, AppHandle, AppSpec, AutoComplete, Color, Current, Cx, El, GrowthSpec, HasPopup, Icon, Image, ImageCache,
    ImageError, ImageId, Ime, Key, KeyEvent, MacWindowOptions, Mods, RunOptions, ScrollSpec, Shortcut, ShortcutError,
    ShortcutId, SurfaceFit, TextEdit, TextStyle, Tx, Waker, WindowOptions, WindowSpec, col, el, icon, row, text,
    text_input,
};
use serde_json::{Value, json};

use config::Theme;
use extensions::Engine;
use mac::Placement;
use snapshot::{Layout, Row, Snapshot};

const ICON: f32 = 28.;
const PREVIEW: f32 = 96.;
/// Pixels per point of a Retina display at the largest `size` setting, 1.2: a picture decoded for less blurs there.
const PICTURE_SCALE: f32 = 2.4;

pub enum Event {
    Status(Option<u64>, String),
    RunFinished,
    Search(u64, Search),
    Config,
    Hide,
    Link(String),
    SetQuery(String),
    Refresh,
    /// The extension of this name was reloaded, disabled or removed, or an update it asked about moved on.
    Replaced(String),
    PreloadIcons(Vec<String>),
    OpenView(String),
    RecordHotkey(String),
    Relaunch,
}

/// What became of the live search with that sequence number. The rows are all it has found so
/// far, best first.
pub enum Search {
    Partial(Vec<Row>),
    Finished(Vec<Row>),
}

pub fn emit(event: Event) {
    if let Some(app) = APP.get() {
        app.update(move |l, _| l.on_event(event));
    }
}

static APP: OnceLock<AppHandle<Launcher>> = OnceLock::new();

struct PendingConfirm {
    message: String,
    source: String,
    id: usize,
    extra: usize,
    keep_open: bool,
    /// When an early Enter asked: the next Enter may be the same impatient press again, not an answer.
    asked_early: Option<Instant>,
}

/// An Enter pressed later than this before its row could run is forgotten: by then the user has moved on.
const EARLY_ENTER: Duration = Duration::from_secs(1);

/// An Enter this soon after a search's first rows is not a choice among them: nobody reads that fast.
const UNREAD: Duration = Duration::from_millis(150);

/// An Enter pressed before the user could see the search's rows. It waits for the search to finish,
/// as the first rows to arrive may still move down.
struct EarlyEnter {
    at: Instant,
    /// The row when the user saw the one they meant; otherwise the top row is meant.
    row: Option<Row>,
}

/// An extension's view, open in place of the root search.
struct OpenView {
    spec: snapshot::View,
    /// What the root search held when the view opened, typed again when it closes.
    root_query: String,
    /// Opened while the launcher was hidden, so Esc hides it again instead of going to the root search.
    alone: bool,
}

/// The launcher waits for the keys that will open `source`'s view, or itself without one.
struct Recording {
    source: Option<String>,
    title: String,
    /// The keycaps the page lights: the modifiers held, or all of the keys it refused.
    pressed: Vec<String>,
    held_at: Instant,
    /// Why the last keys pressed cannot be used.
    refused: Option<String>,
    taken: Option<Taken>,
    /// None while another app is in front: the user may be there to free the keys.
    others_off: Option<mac::HotkeysOff>,
}

/// Keys refused because something else holds them. They are used as soon as it lets go.
struct Taken {
    shortcut: Shortcut,
    /// The macOS feature that holds them, such as "Spotlight". Another app's name is not known.
    owner: Option<String>,
    /// The user went to System Settings to free them.
    freeing: bool,
}

struct Launcher {
    me: AppHandle<Launcher>,
    engine: Arc<Engine>,
    input: TextEdit,
    images: Option<ImageCache>,
    icons: HashMap<String, Image>,
    /// Detail panes' images, by path: larger than `icons`.
    previews: HashMap<String, Image>,
    status: String,
    status_events: u64,
    search_error: bool,
    runs_finished: u64,
    /// The query the engine was last asked for, which trails what the input shows.
    searched: String,
    searching: bool,
    /// When `search` last started, and how long its first rows and its settled list took, for `snapshot`.
    searched_at: Instant,
    first_row_ms: Option<f64>,
    settled_ms: Option<f64>,
    rows: Vec<Row>,
    /// `rows` are the previous query's, left on screen until the new search finds its first rows,
    /// so typing does not flash an empty list. They cannot be run.
    stale: bool,
    /// The `stale` rows are from the same search, which `refresh` does again.
    refreshing: bool,
    /// An arrow was pressed since the search started, so Enter does not mean the top row, even if no
    /// row was there to move to.
    moved: bool,
    early_enter: Option<EarlyEnter>,
    /// The search that finished without a row, named in the list's place until another search answers,
    /// so typing on does not flash it.
    found_nothing: Option<String>,
    selected: usize,
    menu: Option<usize>,
    confirming: Option<PendingConfirm>,
    recording: Option<Recording>,
    /// The launcher's new shortcut, until it is pressed once: registering one does not prove that
    /// it arrives, as another app may take the keys first.
    trying: Option<Shortcut>,
    visible: bool,
    active: bool,
    hidden_at: Option<Instant>,
    expanded: bool,
    placed: Option<Placement>,
    welcome: bool,
    /// The theme `view` last drew. Only `view` can read the system's appearance, so it records
    /// the result here for `snapshot`.
    dark: Cell<bool>,
    applied: Option<Arc<config::Settings>>,
    shortcuts: Vec<ShortcutId>,
    hotkey: Option<String>,
    hotkeys: Vec<String>,
    // A shortcut that failed to register, kept for the status line: the "Ready" that ends loading
    // the extensions comes after the first registration and would hide it.
    hotkey_error: Option<String>,
    view: Option<OpenView>,
    /// The highlighted choice while the view's filter dropdown is open.
    filter_menu: Option<usize>,
    /// The `capture` command came, which a headless `--snap --settle` run waits for to draw.
    capture: bool,
}

const TRY_USAGE: &str = "usage: luacast try <file.lua or folder> \"<query>\"

Loads one extension without the launcher, runs one search and prints {rows, effects} as JSON.
print() output and errors with their traceback go to stderr. Exits 1 after an error or an unknown field.
Printed as effects, not done: the clipboard, opening, notifications, dialogs, quitting, config and store writes.
Done for real: programs run by luacast.exec, HTTP requests, and files the extension writes itself.
A row's run is not called.";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "try") {
        let [_, _, file, query] = &args[..] else {
            eprintln!("{TRY_USAGE}");
            std::process::exit(2);
        };
        std::process::exit(if extensions::try_file(file, query) { 0 } else { 1 });
    }
    rune::run_windows_with_args(RunOptions { accessory: true }, std::env::args().skip(1), |_| {
        let spec = AppSpec::<Launcher> {
            setup: Some(|l, waker: Waker| l.images = Some(ImageCache::new(waker))),
            poll: Some(|l, _, _| l.search_typed()),
            ..AppSpec::new("luacast", (640., 420.), || unreachable!(), view)
        };
        let app = App::new(spec).windowless();
        let me = app.handle();
        _ = APP.set(me.clone());
        let controlled = std::env::var_os("LUACAST_CONTROL").is_some();
        let asks = !controlled || std::env::var_os("LUACAST_FIRST_RUN").is_some();
        let engine = Engine::start();
        let clip = engine.clone();
        mac::watch_clipboard(move |read| clip.copied(read));
        let state = Launcher {
            me: me.clone(),
            engine,
            input: TextEdit::new(""),
            images: None,
            icons: HashMap::new(),
            previews: HashMap::new(),
            status: "Loading extensions…".into(),
            status_events: 0,
            search_error: false,
            runs_finished: 0,
            searched: String::new(),
            searching: false,
            searched_at: Instant::now(),
            first_row_ms: None,
            settled_ms: None,
            rows: Vec::new(),
            stale: false,
            refreshing: false,
            moved: false,
            early_enter: None,
            found_nothing: None,
            selected: 0,
            menu: None,
            confirming: None,
            recording: None,
            trying: None,
            visible: false,
            active: false,
            hidden_at: None,
            expanded: false,
            placed: None,
            welcome: false,
            dark: Cell::new(true),
            applied: None,
            shortcuts: Vec::new(),
            hotkey: None,
            hotkeys: Vec::new(),
            hotkey_error: None,
            view: None,
            filter_menu: None,
            capture: false,
        };
        if controlled {
            let control = me.clone();
            std::thread::spawn(move || {
                for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                    control.update(move |l, tx| l.control(&line, tx));
                }
            });
        }
        me.update(move |l, _| {
            l.apply_config();
            if asks && config::get().hotkey.is_none() {
                l.open();
            }
        });
        let app = app.init(move || state).on_focus(Launcher::on_focus).on_modifiers(|l, mods, _| l.hold(mods));
        let app = app.on_open_url(|l, u, _| l.open_url(u)).on_reopen(|l, _, _| {
            l.open();
            true
        });
        // A headless test never sends `capture`: its app runs until killed, so this outlasts any test.
        let app = app.settle_ready(Duration::from_secs(1800), |l| l.capture);
        let panel = WindowOptions::launcher_panel().macos(|n: MacWindowOptions| n.corner_radius(12.).level(101));
        vec![WindowSpec::from_app("launcher", app).options(panel).into()] as Vec<rune::AnyWindowSpec>
    });
}

impl Launcher {
    fn set_status(&mut self, message: String, search_error: bool) {
        (self.status, self.search_error) = (message, search_error);
        self.status_events += 1;
    }

    fn bind(&mut self, acc: &str, f: impl Fn(&mut Launcher, &mut Tx) + Send + Sync + 'static) -> bool {
        acc.parse()
            .and_then(|s| self.me.register_shortcut(s, f))
            .map(|id| self.shortcuts.push(id))
            .map_err(|e| {
                let message = format!("Error in config: hotkey {acc:?}: {e}");
                self.hotkey_error = Some(message.clone());
                self.set_status(message, false)
            })
            .is_ok()
    }

    fn apply_config(&mut self) {
        let (cfg, prev) = (config::get(), self.applied.as_deref());
        // Started on a broken file, the login item stays as it is until the file says what it should be.
        let login_changed = prev.is_none_or(|p| p.error.is_some() || p.launch_at_login != cfg.launch_at_login);
        if cfg.error.is_none() && login_changed {
            mac::launch_at_login(cfg.launch_at_login);
        }
        let error_changed = prev.is_some_and(|p| p.error.is_some()) != cfg.error.is_some();
        let changed = prev.is_none_or(|p| p.hotkey != cfg.hotkey || p.hotkeys != cfg.hotkeys);
        if self.recording.is_none() && (changed || self.shortcuts.is_empty()) {
            self.shortcuts.drain(..).for_each(|id| _ = self.me.unregister_shortcut(id));
            self.hotkey_error = None;
            let hotkey = cfg.hotkey.clone().filter(|h| self.bind(h, |l, _| l.toggle()));
            (self.hotkey, self.hotkeys) = (hotkey, Vec::new());
            for (acc, val) in &cfg.hotkeys {
                let val = val.clone();
                if self.bind(acc, move |l, _| l.press(&val)) {
                    self.hotkeys.push(acc.clone());
                }
            }
            self.hotkeys.sort();
        }
        self.applied = Some(cfg);
        if error_changed {
            self.fit();
        }
    }

    /// Releases every shortcut first: macOS would keep the keys of a registered one from the launcher.
    fn start_recording(&mut self, source: Option<String>) {
        let title = source.as_ref().map_or(Some("luacast".into()), |s| self.engine.view(s).map(|v| v.title));
        let Some(title) = title.filter(|_| self.visible) else { return };
        self.shortcuts.drain(..).for_each(|id| _ = self.me.unregister_shortcut(id));
        let others_off = (!rune::is_headless()).then(mac::HotkeysOff::new);
        let (pressed, held_at, refused, taken) = (Vec::new(), Instant::now(), None, None);
        self.recording = Some(Recording { source, title, pressed, held_at, refused, taken, others_off });
        self.trying = None;
        self.fit();
    }

    fn stop_recording(&mut self) {
        if self.recording.take().is_some() {
            self.apply_config();
            self.fit();
        }
    }

    fn hold(&mut self, mods: Mods) {
        let Some(recording) = &mut self.recording else { return };
        let now = rune::modifier_keycaps(mods);
        if recording.refused.is_some() {
            // Refused keys stay on the page while they are let go, until another modifier is pressed.
            if now.iter().all(|k| recording.pressed.contains(k)) {
                return;
            }
            (recording.refused, recording.taken) = (None, None);
        } else if now.len() < recording.pressed.len() && mac::since_key_down() < recording.held_at.elapsed() {
            return self.stolen();
        }
        (recording.pressed, recording.held_at) = (now, Instant::now());
    }

    /// A key was pressed with the modifiers now let go, and the page did not get it: macOS lets
    /// `HotkeysOff` hold other hotkeys back only with Accessibility, which a first launch lacks.
    /// Which key it was is not known, so one that would open Spotlight is taken to be Space.
    fn stolen(&mut self) {
        let Some(recording) = &mut self.recording else { return };
        let mut spotlights = ["cmd+space", "cmd+alt+space"].iter().filter_map(|k| k.parse::<Shortcut>().ok());
        let space = spotlights.find(|k| k.keycaps().split_last().is_some_and(|(_, mods)| mods == recording.pressed));
        match space.filter(|k| self.me.shortcut_owner(k).is_some()) {
            Some(shortcut) => {
                self.record(shortcut);
                self.me.focus();
            }
            None => recording.refused = Some("Another app took those keys. Press other keys".into()),
        }
    }

    fn record(&mut self, shortcut: Shortcut) {
        let free = self.claim(&shortcut);
        let Some(recording) = &mut self.recording else { return };
        let cfg = config::get();
        let mut hotkeys = cfg.hotkeys.clone();
        if let Some(source) = &recording.source {
            hotkeys.retain(|_, action| action["open"] != source.as_str());
        }
        let others = hotkeys.keys().chain(cfg.hotkey.as_ref().filter(|_| recording.source.is_some()));
        let taken = others.into_iter().any(|k| k.parse().is_ok_and(|k: Shortcut| k == shortcut));
        let mut held = None;
        let free = if shortcut.require_modifier().is_err() {
            Err("a shortcut needs ⌘, ⌃ or ⌥. Press other keys".into())
        } else if taken {
            Err("luacast already uses it. Press other keys".into())
        } else {
            free.map_err(|e| match e {
                ShortcutError::Conflict => {
                    let owner = self.me.shortcut_owner(&shortcut);
                    let why = format!(
                        "{} already uses it. Free it there, or press other keys",
                        owner.as_deref().unwrap_or("another app")
                    );
                    held = Some(Taken { shortcut: shortcut.clone(), owner, freeing: false });
                    why
                }
                e => format!("{e}. Press other keys"),
            })
        };
        let keys = shortcut.keycaps().concat();
        if let Err(why) = free {
            (recording.pressed, recording.refused) = (shortcut.keycaps(), Some(format!("{keys}: {why}")));
            let before = std::mem::replace(&mut recording.taken, held);
            if recording.taken.is_some() && before.is_none_or(|t| t.shortcut != shortcut) {
                self.wait_for(shortcut);
            }
            return;
        }
        let (title, accelerator) = (recording.title.clone(), shortcut.to_string().replace("super+", "cmd+"));
        if let Some(source) = &recording.source {
            hotkeys.insert(accelerator.clone(), json!({ "open": source }));
            config::set("hotkeys", hotkeys.into());
        } else {
            config::set("hotkey", accelerator.clone().into());
            self.trying = Some(shortcut);
        }
        self.stop_recording();
        // Keys that were not saved or bound have nothing to try.
        self.trying.take_if(|_| self.hotkey.as_ref() != Some(&accelerator));
        // The row shows its new keys, and the search it takes would clear the message.
        self.refresh();
        self.set_status(
            if self.hotkeys.iter().chain(&self.hotkey).any(|k| *k == accelerator) {
                format!("{keys} opens {title}")
            } else {
                format!("Error: {keys} could not be saved to config.json")
            },
            true,
        );
    }

    /// Whether the keys could be registered now.
    fn claim(&self, shortcut: &Shortcut) -> Result<(), ShortcutError> {
        self.me.register_shortcut(shortcut.clone(), |_, _| {}).and_then(|id| self.me.unregister_shortcut(id))
    }

    /// Looks every half second, as nothing reports that keys came free.
    fn wait_for(&self, shortcut: Shortcut) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            me.update(move |l, _| {
                let taken = l.recording.as_mut().map(|r| &mut r.taken);
                let Some(taken) = taken.filter(|t| t.as_ref().is_some_and(|t| t.shortcut == shortcut)) else { return };
                let held = taken.take();
                if l.claim(&shortcut).is_err() {
                    if let Some(recording) = &mut l.recording {
                        recording.taken = held;
                    }
                    return l.wait_for(shortcut);
                }
                l.place();
                l.me.focus();
                l.record(shortcut);
            });
        });
    }

    /// While the user frees keys in System Settings, the launcher keeps to a bar at the top of the
    /// screen that says what to do there.
    fn aside(&self) -> bool {
        let taken = self.recording.as_ref().and_then(|r| r.taken.as_ref());
        !self.active && taken.is_some_and(|t| t.freeing)
    }

    fn free_keys(&mut self) {
        if let Some(taken) = self.recording.as_mut().and_then(|r| r.taken.as_mut()) {
            taken.freeing = true;
            mac::open_spotlight_shortcuts();
        }
    }

    fn on_focus(&mut self, focused: bool, _: &mut Tx) {
        (self.active, self.early_enter) = (focused, None);
        if focused && self.welcome && self.recording.is_none() && config::get().hotkey.is_none() {
            self.start_recording(None);
        }
        if !focused {
            self.hold(Mods::default());
        }
        let Some(recording) = &mut self.recording else { return };
        recording.others_off = (focused && !rune::is_headless()).then(mac::HotkeysOff::new);
        if recording.taken.is_some() {
            return self.place();
        }
        if !focused && !self.welcome {
            self.stop_recording();
            self.set_status("No shortcut set: another app took the keyboard".into(), true);
        }
    }

    fn show_search(&mut self, text: &str) {
        if !self.visible {
            self.show();
        }
        self.input.replace_text(text);
        self.search_typed();
    }

    fn press(&mut self, hotkey: &Value) {
        if let Some(text) = hotkey.as_str() {
            if self.visible && self.typed() == text { self.hide() } else { self.show_search(text) }
        } else if let Some(run) = hotkey.get("run").and_then(Value::as_str) {
            self.engine.run_top(run.into());
        } else if let Some(source) = hotkey.get("open").and_then(Value::as_str) {
            let open = self.view.as_ref().is_some_and(|v| v.spec.source == source);
            if self.visible && open { self.hide() } else { self.open_view(source) }
        }
    }

    fn open_url(&mut self, url: &str) {
        if url == "luacast://quit" {
            self.hide();
            return self.me.quit();
        }
        if let Some(rest) = url.strip_prefix("luacast://set-shortcut") {
            if !self.visible {
                self.show();
            }
            return self.start_recording(rest.strip_prefix("?open=").map(decode));
        }
        let raw =
            url.strip_prefix("luacast://search?").and_then(|q| q.split('&').find_map(|p| p.strip_prefix("text=")));
        if let Some(raw) = raw {
            self.show_search(&decode(raw));
        }
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Search(seq, state) if self.engine.is_current(seq) => {
                let (rows, searching) = match state {
                    Search::Partial(rows) => (rows, true),
                    Search::Finished(rows) => (rows, false),
                };
                let ms = Some(self.searched_at.elapsed().as_secs_f64() * 1000.);
                if !rows.is_empty() && self.first_row_ms.is_none() {
                    self.first_row_ms = ms;
                }
                if !searching {
                    self.settled_ms = ms;
                }
                let chosen = self.selected > 0 || self.menu.is_some() || self.refreshing && self.view.is_some();
                let pinned = self.rows.get(self.selected).filter(|_| chosen).cloned();
                self.load_icons(rows.iter().filter_map(|r| r.icon.as_deref()));
                if let Some(images) = &self.images {
                    for p in rows.iter().filter_map(|r| r.detail.as_ref()?.image.as_deref()) {
                        self.previews.entry(p.into()).or_insert_with(|| load_image(images, p, PREVIEW));
                    }
                }
                // The list keeps the key at its top in place, and a section header put above row 0 would stay out of sight.
                let stale = std::mem::take(&mut self.stale);
                if stale {
                    self.show_selected();
                }
                self.found_nothing =
                    (!searching && rows.is_empty() && !self.searched.trim().is_empty()).then(|| self.searched.clone());
                (self.rows, self.searching) = (rows, searching);
                if let Some(was) = pinned {
                    let same =
                        |r: &Row| if stale { same_row(r, &was) } else { (&r.source, r.id) == (&was.source, was.id) };
                    let gone = if self.refreshing { self.selected.min(self.rows.len().saturating_sub(1)) } else { 0 };
                    self.selected = self.rows.iter().position(same).unwrap_or(gone);
                }
                if !self.searching {
                    self.run_early_enter();
                }
            }
            Event::Status(seq, msg) if seq.is_none_or(|s| self.engine.is_current(s)) => {
                let msg = match &self.hotkey_error {
                    Some(error) if msg == "Ready" => error.clone(),
                    _ => msg,
                };
                self.set_status(msg, seq.is_some());
            }
            Event::RunFinished => self.runs_finished += 1,
            Event::Config => self.apply_config(),
            Event::Hide => self.hide(),
            Event::Link(url) => self.open_url(&url),
            Event::SetQuery(text) => self.show_search(&text),
            // A search still under way may have asked the old extension.
            Event::Replaced(source) if !self.searching && self.rows.iter().all(|r| r.source != source) => {}
            Event::Refresh | Event::Replaced(_) => self.refresh(),
            Event::PreloadIcons(paths) => self.load_icons(paths.iter().map(String::as_str)),
            Event::OpenView(source) => self.open_view(&source),
            Event::RecordHotkey(source) => self.start_recording(Some(source)),
            Event::Relaunch => {
                self.hide();
                self.me.relaunch();
            }
            Event::Search(..) | Event::Status(..) => {}
        }
    }

    /// Each icon is loaded once and kept for the life of the app, keyed by the path a row's `icon` names.
    fn load_icons<'a>(&mut self, paths: impl Iterator<Item = &'a str>) {
        let Some(images) = &self.images else { return };
        for p in paths {
            self.icons.entry(p.into()).or_insert_with(|| load_image(images, p, ICON));
        }
    }

    fn typed(&self) -> String {
        let mut typed = self.input.text.clone();
        if let Some((composing, _)) = self.input.preedit() {
            typed.insert_str(self.input.focus.min(typed.len()), composing);
        }
        typed
    }

    fn search_typed(&mut self) -> bool {
        let typed = self.typed();
        if typed == self.searched {
            return false;
        }
        self.fit();
        self.search(typed);
        true
    }

    /// A view keeps its list open while empty; the root search opens as the bar alone, unless the
    /// status line below it has a broken config to report.
    fn fit(&mut self) {
        let page = self.recording.is_some() || self.trying.is_some();
        let broken = config::get().error.is_some();
        self.set_expanded(self.view.is_some() || page || broken || !self.typed().is_empty());
    }

    fn search(&mut self, query: String) {
        (self.selected, self.menu, self.confirming, self.searched, self.searching, self.stale) =
            (0, None, None, query, true, true);
        (self.searched_at, self.first_row_ms, self.settled_ms) = (Instant::now(), None, None);
        (self.refreshing, self.moved, self.early_enter) = (false, false, None);
        if !self.rows.is_empty() {
            self.show_selected();
        }
        if std::mem::take(&mut self.search_error) {
            self.status = "Ready".into();
        }
        self.engine.search(self.searched.clone(), self.view.as_ref().map(|v| v.spec.clone()));
    }

    fn clear_rows(&mut self) {
        self.rows.clear();
        self.found_nothing = None;
    }

    fn empty(&self) -> Option<String> {
        self.found_nothing.as_ref().map(|query| format!("No results for “{}”", query.trim()))
    }

    /// Runs after the change under way, so it scrolls to where `refresh` kept the selection, else to the top.
    fn show_selected(&self) {
        self.me.update(|l, tx| l.scroll_to_selected(tx));
    }

    /// Searches for the same text again, and keeps the selected row selected.
    fn refresh(&mut self) {
        let (selected, moved, early_enter) = (self.selected, self.moved, self.early_enter.take());
        let refreshing = !self.stale || self.refreshing;
        self.search(self.typed());
        (self.selected, self.moved, self.early_enter, self.refreshing) = (selected, moved, early_enter, refreshing);
    }

    fn open_view(&mut self, source: &str) {
        let alone = !self.visible;
        if alone {
            self.show();
        }
        let Some(spec) = self.engine.view(source) else {
            return self.set_status(format!("Error: no extension {source:?} with a view to open"), true);
        };
        self.load_icons(spec.icon.as_deref().into_iter());
        let root_query = self.view.take().map_or_else(|| self.typed(), |v| v.root_query);
        (self.view, self.filter_menu) = (Some(OpenView { spec, root_query, alone }), None);
        self.set_expanded(true);
        self.input.replace_text("");
        self.clear_rows();
        self.search(String::new());
    }

    fn choose_filter(&mut self, filter: usize) {
        if let Some(view) = &mut self.view {
            (view.spec.filter, self.filter_menu) = (filter, None);
            let query = self.typed();
            self.search(query);
        }
    }

    fn close_view(&mut self) {
        self.filter_menu = None;
        if let Some(view) = self.view.take() {
            self.input.replace_text(&view.root_query);
            self.clear_rows();
            self.fit();
            self.search(view.root_query);
        }
    }

    /// The row whose `button` the empty search bar shows, and the button's text.
    fn button(&self) -> Option<(usize, &str)> {
        let page = self.recording.is_some() || self.trying.is_some();
        if self.stale || page || self.view.is_some() || !self.typed().is_empty() {
            return None;
        }
        self.rows.iter().enumerate().find_map(|(i, r)| Some((i, r.button.as_deref()?)))
    }

    fn press_button(&mut self) {
        if let Some((row, _)) = self.button() {
            self.selected = row;
            // The list shows what comes of it, such as an error or a question to confirm.
            self.set_expanded(true);
            self.perform(0);
        }
    }

    fn scale(&self) -> f32 {
        self.placed.as_ref().map_or(1., |p| p.scale)
    }

    fn toggle(&mut self) {
        match () {
            _ if self.trying.is_some() => self.stop_trying(),
            _ if self.visible => self.hide(),
            _ => self.show(),
        }
    }

    fn stop_trying(&mut self) {
        self.trying = None;
        self.fit();
        if self.welcome {
            self.open_view("app");
        }
    }

    fn place(&self) {
        if let Some((d, r)) =
            self.placed.as_ref().map(|p| if self.aside() { p.aside() } else { p.target(self.expanded) })
        {
            self.me.place(d, r);
        }
    }

    /// Opened as an app, not by its shortcut: asks for one while it has none, as nothing else opens it again.
    fn open(&mut self) {
        if !self.visible {
            self.show();
        }
        // The broken file may well hold a shortcut.
        if config::get().error.is_some() {
            return;
        }
        self.welcome = true;
        if self.recording.is_none() && config::get().hotkey.is_none() {
            self.start_recording(None);
        }
    }

    fn show(&mut self) {
        let cfg = config::get();
        if self.hidden_at.is_none_or(|at| at.elapsed() >= cfg.keep_query) {
            self.view = None;
            self.clear_rows();
            self.input.replace_text("");
            self.search(String::new());
        }
        (self.input.focused, self.visible) = (true, true);
        self.placed = Placement::choose(&cfg);
        self.expanded = cfg.error.is_some() || !self.input.text.is_empty();
        self.place();
        self.me.show();
        self.me.focus();
    }

    fn set_expanded(&mut self, expanded: bool) {
        if self.expanded != expanded {
            self.expanded = expanded;
            if let Some(p) = &mut self.placed {
                p.resized();
            }
            self.place();
        }
    }

    fn hide(&mut self) {
        if let Some(p) = &self.placed {
            p.hidden();
        }
        (self.menu, self.filter_menu, self.confirming, self.hidden_at, self.visible, self.welcome) =
            (None, None, None, Some(Instant::now()), false, false);
        self.early_enter = None;
        self.me.hide();
        self.trying = None;
        self.stop_recording();
    }

    fn on_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.early_enter = None;
        if self.recording.is_some() {
            if ev.key == Key::Escape && ev.mods == Mods::default() {
                self.stop_recording();
            } else if ev.key == Key::Enter && ev.mods == Mods::default() && shortcut_page::guide(self).is_some() {
                self.free_keys();
            } else if let Some(Ok(shortcut)) = tx.physical_key().map(|k| Shortcut::from_physical_key(k, ev.mods)) {
                self.record(shortcut);
            }
            return true;
        }
        if self.trying.is_some() {
            match ev.key {
                Key::Enter | Key::Escape => self.stop_trying(),
                Key::Backspace => self.start_recording(None),
                _ => {}
            }
            return true;
        }
        if self.confirming.is_some() {
            match ev.key {
                Key::Enter => self.approve(),
                Key::Escape => self.confirming = None,
                _ => {}
            }
            return true;
        }
        let ctrl = |c| ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && matches!(&ev.key, Key::Text(t) if t == c);
        let (down, up) = (ev.key == Key::Down || ctrl("n"), ev.key == Key::Up || ctrl("p"));
        self.moved |= down || up || matches!(ev.key, Key::Left | Key::Right);
        let filters = self.view.as_ref().map_or(0, |v| v.spec.filters.len());
        if let Some(i) = self.filter_menu {
            match () {
                _ if down => self.filter_menu = Some((i + 1).min(filters - 1)),
                _ if up => self.filter_menu = Some(i.saturating_sub(1)),
                _ if ev.key == Key::Enter => self.choose_filter(i),
                _ if ev.key == Key::Escape || ev.is_command('p') => self.filter_menu = None,
                _ => return false,
            }
            return true;
        }
        if let Some(i) = self.menu {
            match () {
                _ if down => self.menu = Some((i + 1).min(self.actions().map_or(0, |a| a.len() - 1))),
                _ if up => self.menu = Some(i.saturating_sub(1)),
                _ if ev.key == Key::Enter => self.perform(i + 1),
                _ if ev.key == Key::Escape => self.menu = None,
                _ => return false,
            }
            return true;
        }
        if self.expanded
            && let Some(row) = self.rows.get(self.selected)
            && let Some(i) = row.action_meta.iter().position(|m| m.key.as_deref().is_some_and(|k| matches_chord(ev, k)))
        {
            self.perform(i + 1);
            return true;
        }
        let grid = self.view.as_ref().is_some_and(|v| v.spec.layout == Layout::Grid);
        let bare = !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift);
        match () {
            _ if down && !self.expanded => self.set_expanded(true),
            _ if down => {
                let next = if grid { self.grid_step(1) } else { Some(self.selected + 1) };
                if let Some(next) = next.filter(|&n| n < self.rows.len()) {
                    self.select(next, tx);
                }
            }
            _ if up => {
                let prev = if grid { self.grid_step(-1) } else { Some(self.selected.saturating_sub(1)) };
                if let Some(prev) = prev {
                    self.select(prev, tx);
                }
            }
            _ if grid && bare && ev.key == Key::Left => self.select(self.selected.saturating_sub(1), tx),
            _ if grid && bare && ev.key == Key::Right => {
                if self.selected + 1 < self.rows.len() {
                    self.select(self.selected + 1, tx);
                }
            }
            _ if self.view.is_some()
                && (ev.key == Key::Escape || ev.key == Key::Backspace && self.typed().is_empty()) =>
            {
                let alone = self.view.as_ref().is_some_and(|v| v.alone);
                self.close_view();
                if alone && ev.key == Key::Escape {
                    self.hide();
                }
            }
            _ if ev.key == Key::Escape => self.hide(),
            _ if ev.key == Key::Enter && ev.mods.cmd && !ev.mods.shift => self.perform(1),
            _ if ev.is_command('p') && filters > 0 => {
                (self.menu, self.filter_menu) = (None, self.view.as_ref().map(|v| v.spec.filter));
            }
            _ if ev.is_command('k') => self.menu = (self.expanded && self.actions().is_some()).then_some(0),
            _ if ev.is_command(',') => {
                self.engine.open_settings();
                self.open_view("app");
            }
            _ if self.input.text.is_empty()
                && let Key::Command(c) = ev.key
                && let Some(d) = c.to_digit(10).filter(|&d| d > 0) =>
            {
                if (d as usize) <= self.rows.len() {
                    self.selected = d as usize - 1;
                    self.perform(0);
                }
            }
            _ => return false,
        }
        true
    }

    fn actions(&self) -> Option<&[String]> {
        self.rows.get(self.selected).map(|r| r.actions.as_slice()).filter(|a| !a.is_empty())
    }

    /// The bottom bar's text: what it says on the left, and what Enter does. It describes the row on
    /// screen, the previous query's included, so it does not flash while typing.
    fn bar(&self) -> (String, Option<&str>) {
        let (row, broken) = (self.rows.get(self.selected), config::get().error.clone());
        let said = match (&self.view, row) {
            _ if self.search_error => self.status.clone(),
            _ if broken.is_some() => broken.unwrap_or_default(),
            // A grid cell shows only its glyph, so the bar names it.
            (Some(open), Some(row)) if open.spec.layout == Layout::Grid => {
                format!("{} – {}", open.spec.title, row.title)
            }
            (Some(open), _) => open.spec.title.clone(),
            (None, Some(row)) if self.status == "Ready" => row.title.clone(),
            (None, _) => self.status.clone(),
        };
        (said, row.and_then(|r| r.primary.as_deref()).filter(|p| !p.is_empty()))
    }

    fn select(&mut self, index: usize, tx: &mut Tx) {
        (self.selected, self.menu, self.early_enter) = (index, None, None);
        self.scroll_to_selected(tx);
    }

    fn scroll_to_selected(&self, tx: &mut Tx) {
        let line = self.lines().into_iter().find_map(|l| match l {
            Line::Rows(r) if r.contains(&self.selected) => Some(r.start),
            _ => None,
        });
        // The first row's section header sits above it, and only scrolling to the top shows it.
        match line {
            Some(0) | None => tx.scroll_to("results", 0., 0.),
            Some(start) => tx.scroll_into_view(format!("row-{start}")),
        }
    }

    /// The row `step` lines of the grid away from the selected one, in its column, or the line's
    /// last when that line is shorter.
    fn grid_step(&self, step: isize) -> Option<usize> {
        let rows: Vec<Range<usize>> =
            self.lines().into_iter().filter_map(|l| if let Line::Rows(r) = l { Some(r) } else { None }).collect();
        let at = rows.iter().position(|r| r.contains(&self.selected))?;
        let to = rows.get(at.checked_add_signed(step)?)?;
        Some((to.start + self.selected - rows[at].start).min(to.end - 1))
    }

    /// The result list's lines. In a view a header goes above each run of rows sharing a
    /// section, and a grid puts up to `columns` of a section's rows on a line.
    fn lines(&self) -> Vec<Line> {
        let (sectioned, rows) = (self.view.is_some(), &self.rows);
        let columns = self.view.as_ref().map_or(1, |v| v.spec.columns);
        let (mut lines, mut start) = (Vec::new(), 0);
        while start < rows.len() {
            let section = &rows[start].section;
            let count =
                if sectioned { rows[start..].iter().take_while(|r| &r.section == section).count() } else { rows.len() };
            if sectioned && section.is_some() {
                lines.push(Line::Header { first: start, count });
            }
            let end = start + count;
            lines.extend((start..end).step_by(columns).map(|s| Line::Rows(s..(s + columns).min(end))));
            start = end;
        }
        lines
    }

    fn perform(&mut self, extra: usize) {
        self.early_enter = None;
        let top = self.selected == 0 && !self.moved;
        let read = |ms: f64| self.searched_at.elapsed().as_secs_f64() * 1000. - ms > UNREAD.as_millis() as f64;
        if self.stale || self.searching && top && !self.first_row_ms.is_some_and(read) {
            // An action was chosen from the previous row's list, so it is not kept.
            if extra == 0 && self.expanded && (self.refreshing || top) {
                let row = self.rows.get(self.selected).filter(|_| self.refreshing);
                self.early_enter = Some(EarlyEnter { at: Instant::now(), row: row.cloned() });
            }
            return;
        }
        let Some(row) = self.rows.get(self.selected).filter(|r| self.expanded && extra <= r.actions.len()) else {
            return;
        };
        let (keep_open, confirm) = if extra == 0 {
            (row.keep_open, row.confirm.clone())
        } else {
            let meta = row.action_meta.get(extra - 1);
            (meta.is_some_and(|m| m.keep_open), meta.and_then(|m| m.confirm.clone()))
        };
        if let Some(message) = confirm {
            self.menu = None;
            let (source, id) = (row.source.clone(), row.id);
            self.confirming = Some(PendingConfirm { message, source, id, extra, keep_open, asked_early: None });
            return;
        }
        let (source, id) = (row.source.clone(), row.id);
        self.execute(&source, id, extra, keep_open);
    }

    fn run_early_enter(&mut self) {
        let Some(enter) = self.early_enter.take().filter(|e| e.at.elapsed() < EARLY_ENTER) else { return };
        if self.filter_menu.is_some() || self.recording.is_some() {
            return;
        }
        let row = match enter.row {
            Some(was) => self.rows.iter().position(|r| same_row(r, &was)),
            None => Some(0),
        };
        if let Some(row) = row {
            self.selected = row;
            self.perform(0);
            if let Some(asked) = &mut self.confirming {
                asked.asked_early = Some(Instant::now());
            }
        }
    }

    fn approve(&mut self) {
        let read = |p: &mut PendingConfirm| p.asked_early.is_none_or(|at| at.elapsed() > EARLY_ENTER);
        if let Some(p) = self.confirming.take_if(read) {
            self.execute(&p.source, p.id, p.extra, p.keep_open);
        }
    }

    fn execute(&mut self, source: &str, id: usize, extra: usize, keep_open: bool) {
        // Its files changed and it is loading again, after which `Event::Replaced` refreshes the rows.
        if !self.engine.is_loaded(source) {
            let row = self.rows.iter().find(|r| extra == 0 && r.source == source && r.id == id);
            self.early_enter = row.map(|r| EarlyEnter { at: Instant::now(), row: Some(r.clone()) });
            return;
        }
        if let Some(row) = self.rows.iter().find(|r| extra == 0 && r.source == source && r.id == id) {
            self.engine.picked(&self.searched, row);
        }
        self.engine.run(source, id, extra);
        if keep_open {
            self.menu = None;
        } else {
            self.hide();
        }
    }

    fn icon<'a>(&'a self, row: &'a Row) -> Option<(&'a str, &'a Image)> {
        row.icon.as_deref().and_then(|p| self.icons.get(p).map(|img| (p, img)))
    }

    fn control(&mut self, command: &str, tx: &mut Tx) {
        let (name, arg) = command.split_once(' ').unwrap_or((command, ""));
        let bad = || println!("bad control argument: {command}");
        match name {
            "commit" | "next" | "enter" | "toggle" | "button" | "snapshot" | "capture" if !arg.is_empty() => bad(),
            "type" => self.input.replace_text(arg),
            "compose" => _ = self.input.ime(&Ime::Preedit(arg.into(), None, Vec::new())),
            "commit" => _ = self.input.finish_composition(),
            "next" => _ = self.on_key(&KeyEvent { key: Key::Down, mods: Mods::default() }, tx),
            "enter" => {
                if self.confirming.is_some() {
                    self.approve();
                } else {
                    self.perform(0);
                }
            }
            "action" => match arg.parse() {
                Ok(n) if (1..=self.actions().map_or(0, <[_]>::len)).contains(&n) => self.perform(n),
                _ => bad(),
            },
            "toggle" => self.toggle(),
            "button" => self.press_button(),
            "set" => {
                let (k, v) = arg.split_once(' ').unwrap_or((arg, ""));
                config::set(k, serde_json::from_str::<Value>(v).unwrap_or_else(|_| Value::String(v.into())));
            }
            // A key sent here has no place on the keyboard, which `on_key` records.
            "key" if self.recording.is_some() && arg != "escape" && arg != "return" => match arg.parse() {
                Ok(shortcut) => self.record(shortcut),
                Err(_) => bad(),
            },
            "hold" => match key_event(&format!("{arg}+a")) {
                Some(ev) => self.hold(ev.mods),
                None => bad(),
            },
            "key" => match key_event(arg) {
                Some(ev) => _ = self.on_key(&ev, tx),
                None => bad(),
            },
            "drag" => match arg.split(' ').map(str::parse).collect::<Result<Vec<f32>, _>>().as_deref() {
                Ok([x, y]) => mac::drag(*x, *y),
                _ => bad(),
            },
            "open" => self.open_url(arg),
            "hotkey" => match config::get().hotkeys.get(arg) {
                Some(hk) => self.press(hk),
                None => bad(),
            },
            "capture" => self.capture = true,
            "snapshot" => println!("{}", serde_json::to_string(&self.snapshot()).unwrap()),
            _ => println!("unknown control command: {command}"),
        }
        self.search_typed();
    }

    fn snapshot(&self) -> Snapshot {
        let row_icon =
            |r: &Row| self.icon(r).filter(|(p, i)| !p.ends_with(".app") || i.size().is_some()).map(|(p, _)| p.into());
        Snapshot {
            status: self.status.clone(),
            status_events: self.status_events,
            runs_finished: self.runs_finished,
            query: self.typed(),
            composing: self.input.is_composing(),
            searching: self.searching,
            visible: self.visible,
            active: self.visible.then_some(self.active),
            rows: if self.stale {
                Vec::new()
            } else {
                self.rows.iter().map(|r| Row { icon: row_icon(r), ..r.clone() }).collect()
            },
            shown: self.rows.len(),
            empty: self.empty(),
            selected: self.selected,
            menu: self.menu,
            confirming: self.confirming.as_ref().map(|c| c.message.clone()),
            recording: self.recording.as_ref().map(|r| r.refused.clone().unwrap_or_else(|| r.heading())),
            pressed: self.recording.as_ref().map(|r| r.pressed.concat()),
            trying: self.trying.as_ref().map(|s| s.keycaps().concat()),
            actions_hint: !self.stale && self.actions().is_some(),
            bar: self.bar().0,
            button: self.button().map(|(_, text)| text.into()),
            enter_hint: self.bar().1.map(Into::into),
            scale: self.scale(),
            expanded: self.expanded,
            position: self.placed.as_ref().map(|p| p.at),
            welcome: self.welcome,
            theme: if self.dark.get() { "dark" } else { "light" }.into(),
            hotkey: self.hotkey.clone(),
            hotkeys: self.hotkeys.clone(),
            config: (*config::raw()).clone(),
            // Until `poll` starts the search for newly typed text, the times are the last query's.
            first_row_ms: self.first_row_ms.filter(|_| self.searched == self.typed()),
            settled_ms: self.settled_ms.filter(|_| self.searched == self.typed()),
            icons_loaded: self.icons.values().filter(|i| i.size().is_some()).count(),
            view: self.view.as_ref().map(|v| v.spec.clone()),
        }
    }
}

/// Whether two searches found the same row, though each gave it an id of its own. Titles repeat, so
/// what the pane shows of the row counts too.
fn same_row(a: &Row, b: &Row) -> bool {
    (&a.source, &a.title) == (&b.source, &b.title)
        && a.detail.as_ref().map(|d| (&d.image, &d.text)) == b.detail.as_ref().map(|d| (&d.image, &d.text))
}

/// An image file, or any other path's Finder icon, to draw `pt` points wide.
fn load_image(images: &ImageCache, path: &str, pt: f32) -> Image {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "svg" => images.file(path, pt, 2.),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => images.file_scaled(path, pt, PICTURE_SCALE),
        // Rune decodes neither format.
        "heic" | "heif" | "tif" | "tiff" => {
            let mut hasher = DefaultHasher::new();
            path.hash(&mut hasher);
            let mut key = ImageId::default();
            key[..8].copy_from_slice(&hasher.finish().to_le_bytes());
            let path = path.to_owned();
            images.fetch_keyed_scaled(key, pt, PICTURE_SCALE, move |_| {
                let png = mac::thumbnail(&path, (pt * PICTURE_SCALE).ceil() as usize);
                png.map(Into::into).ok_or_else(|| ImageError(format!("{path} is not a picture")))
            })
        }
        _ => images.app_icon(path, pt),
    }
}

/// A URL query's value as the text it stands for. A `%` without two hex digits after it stays.
fn decode(raw: &str) -> String {
    let (raw, mut text, mut at) = (raw.as_bytes(), Vec::new(), 0);
    while let Some(&byte) = raw.get(at) {
        let hex = |n: usize| raw.get(at + n).and_then(|b| (*b as char).to_digit(16));
        let escaped = if byte == b'%' { hex(1).zip(hex(2)) } else { None };
        text.push(match (byte, escaped) {
            (_, Some((high, low))) => (high * 16 + low) as u8,
            (b'+', _) => b' ',
            (byte, _) => byte,
        });
        at += if escaped.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&text).into_owned()
}

fn key_event(name: &str) -> Option<KeyEvent> {
    let lower = name.to_ascii_lowercase();
    let (m, key) = lower.rsplit_once('+').unwrap_or(("", &lower));
    if !m.is_empty() && !m.split('+').all(|h| matches!(h, "cmd" | "ctrl" | "alt" | "shift")) {
        return None;
    }
    let (cmd, ctrl, alt, shift) = (m.contains("cmd"), m.contains("ctrl"), m.contains("alt"), m.contains("shift"));
    let mods = Mods { cmd, ctrl, alt, shift, logo: cmd };
    let key = match key {
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "escape" | "esc" => Key::Escape,
        "enter" | "return" => Key::Enter,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "tab" => Key::Tab,
        k if k.chars().count() == 1 && cmd => Key::Command(k.chars().next()?),
        k if k.chars().count() == 1 => Key::Text(k.into()),
        _ => return None,
    };
    Some(KeyEvent { key, mods })
}

fn matches_chord(ev: &KeyEvent, chord: &str) -> bool {
    let Some(target) = key_event(chord) else { return false };
    // Require a modifier so bare letters never hijack typing in the search field.
    if !(target.mods.cmd || target.mods.ctrl || target.mods.alt) {
        return false;
    }
    if ev.mods.cmd != target.mods.cmd
        || ev.mods.ctrl != target.mods.ctrl
        || ev.mods.alt != target.mods.alt
        || ev.mods.shift != target.mods.shift
    {
        return false;
    }
    match (&ev.key, &target.key) {
        (Key::Command(a), Key::Command(b)) => a.eq_ignore_ascii_case(b),
        (Key::Text(a), Key::Text(b)) => a.eq_ignore_ascii_case(b),
        (a, b) => a == b,
    }
}

fn format_chord(chord: &str) -> String {
    let lower = chord.to_ascii_lowercase();
    let (m, key) = lower.rsplit_once('+').unwrap_or(("", &lower));
    let mut out = String::new();
    for (flag, glyph) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if m.contains(flag) {
            out.push_str(glyph);
        }
    }
    match key {
        "enter" | "return" => out.push('↵'),
        "backspace" => out.push('⌫'),
        "delete" => out.push('⌦'),
        "escape" | "esc" => out.push('⎋'),
        "tab" => out.push('⇥'),
        "up" => out.push('↑'),
        "down" => out.push('↓'),
        k => out.push_str(&k.to_ascii_uppercase()),
    }
    out
}

/// A line of the result list: a header naming the section of the `count` rows from `first`, or
/// the rows side by side on it, one in a list.
enum Line {
    Header { first: usize, count: usize },
    Rows(Range<usize>),
}

// The disc of radius 10 at (10, 10) less the one of radius 8.45 at (13.85, 7.95), cut where they cross.
static CRESCENT: Icon = Icon {
    name: "luacast-crescent",
    view: 20.,
    body: r#"<path d="M10.881 0.039A10 10 0 1 0 18.757 14.829A8.45 8.45 0 1 1 10.881 0.039Z" fill="currentColor"/>"#,
};

/// Background, its darker end, rules, text, muted text, placeholder, refusal.
static DARK_PALETTE: LazyLock<[Color; 7]> = LazyLock::new(|| {
    [0x0f172a, 0x020617, 0x1e293b, 0xf8fafc, 0x94a3b8, 0x64748b, 0xf87171]
        .map(|h| rune::color::hex(&format!("#{h:06x}")).unwrap())
});
static LIGHT_PALETTE: LazyLock<[Color; 7]> = LazyLock::new(|| {
    [0xf8fafc, 0xe2e8f0, 0xcbd5e1, 0x111a36, 0x64748b, 0x94a3b8, 0xdc2626]
        .map(|h| rune::color::hex(&format!("#{h:06x}")).unwrap())
});

fn view(launcher: &Launcher, cx: &mut Cx<Launcher>) -> El {
    let cfg = config::get();
    let dark = match cfg.theme {
        Theme::Light => false,
        Theme::System => cx.system_dark(),
        Theme::Dark => true,
    };
    launcher.dark.set(dark);
    cx.zoom(launcher.scale());
    let palette = if dark { &*DARK_PALETTE } else { &*LIGHT_PALETTE };
    let [bg, deep, rule, fg, muted, placeholder, _] = *palette;
    // A tint of the text colour, so the highlight lifts off either theme's background.
    let highlight = fg.alpha(if dark { 0.1 } else { 0.06 });
    let page = shortcut_page::build(launcher, palette);
    let (small, normal) = (TextStyle::new(12., 400.).lh(16.), TextStyle::new(14., 400.).lh(20.));
    let label = |s: &str, f, c| text(s.to_owned()).font(f).color(c).truncate();
    let box_ = |r| col().fill(bg).border(1., rule).radius(r);
    let item_row = move |h, r, on| {
        row().w_full().h(h).px(12.).radius(r).center_y().fill(if on { highlight } else { Color::TRANSPARENT })
    };
    let hint = if let Some(open) = &launcher.view {
        open.spec.placeholder.clone()
    } else if page.is_some() {
        if launcher.welcome { "Welcome to luacast".into() } else { String::new() }
    } else if let Some(hotkey) =
        launcher.hotkey.as_ref().filter(|_| launcher.welcome).and_then(|h| h.parse::<Shortcut>().ok())
    {
        format!("Press {} to open luacast", hotkey.keycaps().concat())
    } else {
        "Search applications and extensions…".into()
    };
    let grid = launcher.view.as_ref().is_some_and(|v| v.spec.layout == Layout::Grid);
    // The keyboard stays in the field, so the field tells VoiceOver which item the arrow keys are on.
    let (list, active) = match (launcher.filter_menu, launcher.menu) {
        (Some(i), _) => ("filters", format!("filter-{i}")),
        (_, Some(i)) => ("actions", format!("action-{i}")),
        _ => ("rows", format!("{}-{}", if grid { "cell" } else { "row" }, launcher.selected)),
    };
    let field = text_input(&launcher.input, TextStyle::new(20., 400.).lh(28.))
        .key("query")
        .role("combobox")
        .label("Search")
        .auto_complete(AutoComplete::List)
        .expanded(launcher.expanded && page.is_none() && !launcher.rows.is_empty())
        .controls(list)
        .active_descendant(active)
        .single_line()
        .grow(1.)
        .color(fg)
        .caret(if page.is_some() { Color::TRANSPARENT } else { fg }, fg.alpha(0.3))
        .placeholder(hint, placeholder)
        .on_edit(|l: &mut Launcher| &mut l.input)
        .on_input_key(Launcher::on_key)
        .on_input_change(|l: &mut Launcher, _| _ = l.search_typed())
        // A press anywhere else takes the focus, and with it the arrow keys and Enter.
        .on_focus_change(|l: &mut Launcher, _, _| l.input.focused = true)
        .on_submit(|l: &mut Launcher, _| l.perform(0));
    // A line's cells, each with a gap of 8, fill the 624 pt between the list's margins.
    let side = 632. / launcher.view.as_ref().map_or(1, |v| v.spec.columns) as f32 - 8.;
    let glyph = move |g: &str, size: f32| text(g.to_owned()).font(TextStyle::new(size, 400.).lh(size * 1.2)).color(fg);
    let cell = move |l: &Launcher, i: usize| {
        let (item, on) = (&l.rows[i], i == l.selected);
        col()
            .key(format!("cell-{i}"))
            .role("option")
            .label(item.title.clone())
            .a11y_selected(on)
            .size(side, side)
            .radius(12.)
            .center()
            .fill(if on { rule } else { rule.alpha(0.4) })
            .border(2., if on { fg.alpha(0.7) } else { Color::TRANSPARENT })
            .on_press(move |l: &mut Launcher, tx: &mut Tx| l.select(i, tx))
            .child(glyph(item.glyph.as_deref().unwrap_or(&item.title), 34.).a11y_hidden())
    };
    let lines = Rc::new(launcher.lines());
    let keys = lines.clone();
    let rows = col().key("rows").role("listbox").label("Results").w_full().growth(GrowthSpec::default()).virtual_rows(
        lines.len(),
        if grid { side + 8. } else { 44. },
        move |_: &Launcher, n| match &keys[n] {
            Line::Header { first, .. } => format!("head-{first}").into(),
            Line::Rows(r) => format!("row-{}", r.start).into(),
        },
        move |l, n| {
            let i = match &lines[n] {
                Line::Header { first, count } => {
                    let title = l.rows[*first].section.as_deref().unwrap_or_default();
                    let header =
                        row().w_full().h(32.).px(12.).pt(8.).gap(12.).center_y().child(label(title, small, muted));
                    return if grid { header.child(label(&count.to_string(), small, muted)) } else { header };
                }
                Line::Rows(r) if grid => {
                    return r
                        .clone()
                        .fold(row().role("none").w_full().gap(8.).pb(8.), |line, i| line.child(cell(l, i)));
                }
                Line::Rows(r) => r.start,
            };
            let item = &l.rows[i];
            let mut icon = el().size(ICON, ICON);
            if let Some(g) = &item.glyph {
                icon = row().size(ICON, ICON).center().child(glyph(g, 22.));
            } else if let Some((_, img)) = l.icon(item).filter(|(_, img)| img.size().is_some()) {
                icon = icon.pixels_fit(img.pixels(), SurfaceFit::Fit);
            }
            let mut titles = col().grow(1.).min_w(0.).child(label(&item.title, normal, fg));
            // An empty subtitle still takes a line's height and would push the title above the row's middle.
            if !item.subtitle.is_empty() {
                titles = titles.child(label(&item.subtitle, small, muted));
            }
            let item_el = item_row(44., 8., i == l.selected)
                .role("option")
                .a11y_selected(i == l.selected)
                .gap(12.)
                .on_press(move |l: &mut Launcher, tx: &mut Tx| l.select(i, tx))
                .child(icon)
                .child(titles);
            // A view's rows all come from its extension, which its bar already names.
            let item_el = match item.shortcut.as_ref().and_then(|s| s.parse::<Shortcut>().ok()) {
                Some(shortcut) => item_el.child(text(shortcut.keycaps().concat()).font(small).color(fg)),
                None => item_el,
            };
            if l.view.is_some() { item_el } else { item_el.child(text(item.source.clone()).font(small).color(muted)) }
        },
    );
    let mut results = col().key("results").px(8.).scroll(ScrollSpec::default());
    if let Some(empty) = launcher.empty() {
        results = results.child(row().w_full().h(44.).px(12.).center_y().child(label(&empty, normal, muted)));
    }
    let results = results.child(rows);
    let mut body = col().w_full().grow(1.).min_h(0.).py(8.);
    if launcher.view.as_ref().is_some_and(|v| v.spec.layout == Layout::Detail) {
        let mut pane =
            col().key("detail").grow(1.).min_w(0.).h_full().px(16.).gap(4.).border_sides([0., 0., 0., 1.], rule);
        let shown = launcher.rows.get(launcher.selected).filter(|_| !launcher.stale);
        if let Some((id, detail)) = shown.and_then(|r| Some((r.id, r.detail.as_ref()?))) {
            if let Some(note) = &detail.text {
                let note = text(note.clone()).font(small).color(fg).wrap();
                // The key starts each row's text at its top, however far the last one was scrolled.
                let note = col().key(format!("note-{id}")).pt(8.).child(note);
                pane = pane.child(note.w_full().grow(1.).min_h(0.).scroll(ScrollSpec::default()));
            } else {
                let preview =
                    detail.image.as_ref().and_then(|p| launcher.previews.get(p)).filter(|i| i.size().is_some());
                let mut picture = el().size(PREVIEW, PREVIEW);
                if let Some(img) = preview {
                    picture = picture.pixels_fit(img.pixels(), SurfaceFit::Fit);
                }
                pane = pane.child(row().w_full().grow(1.).center().child(picture));
            }
            pane = pane.child(row().h(24.).center_y().child(label("Metadata", small, muted)));
            for (i, (key, value)) in detail.metadata.iter().enumerate() {
                let line = row().w_full().h(26.).px(8.).gap(12.).radius(6.).center_y().justify_between();
                let line = line.fill(if i % 2 == 0 { rule.alpha(0.5) } else { Color::TRANSPARENT });
                pane = pane.child(line.child(label(key, small, muted)).child(label(value, small, fg).min_w(0.)));
            }
        }
        body = body.child(row().w_full().grow(1.).min_h(0.).child(results.w(260.).h_full()).child(pane));
    } else {
        body = body.child(results.w_full().grow(1.));
    }
    if let (Some(chosen), Some(open)) = (launcher.filter_menu, &launcher.view) {
        let menu = box_(16.)
            .key("filters")
            .role("listbox")
            .label("Filters")
            .pin(None, Some(0.), Some(16.), None)
            .w(220.)
            .px(4.)
            .py(4.);
        let menu = open.spec.filters.iter().enumerate().fold(menu, |m, (i, f)| {
            let check = if i == open.spec.filter { "✓" } else { "" };
            let mut item = item_row(26., 13., i == chosen).gap(8.).on_press(move |l: &mut Launcher| l.choose_filter(i));
            item = item.key(format!("filter-{i}")).role("option").label(f.clone()).a11y_selected(i == chosen);
            if i == open.spec.filter {
                item = item.current(Current::True);
            }
            m.child(item.child(label(f, small, fg).grow(1.)).child(label(check, small, muted).a11y_hidden()))
        });
        body = body.child(menu);
    }
    let actions = launcher.actions();
    if let (Some(chosen), Some(actions)) = (launcher.menu, actions) {
        let meta = launcher.rows.get(launcher.selected).map(|r| r.action_meta.as_slice()).unwrap_or(&[]);
        let menu = box_(12.)
            .key("actions")
            .role("listbox")
            .label("Actions")
            .pin(None, None, Some(16.), Some(8.))
            .w(260.)
            .px(4.)
            .py(4.);
        let menu = actions.iter().enumerate().fold(menu, |m, (i, a)| {
            let mut item = item_row(32., 8., i == chosen).gap(8.).on_press(move |l: &mut Launcher| l.perform(i + 1));
            item = item.key(format!("action-{i}")).role("option").a11y_selected(i == chosen);
            item = item.child(label(a, normal, fg).grow(1.));
            if let Some(key) = meta.get(i).and_then(|am| am.key.as_deref()) {
                item = item.child(text(format_chord(key)).font(small).color(muted));
            }
            m.child(item)
        });
        body = body.child(menu);
    }
    let mut status = row().w_full().h(30.).px(16.).gap(12.).center_y().border_sides([1., 0., 0., 0.], rule);
    let confirm = launcher.confirming.as_ref().map(|c| (c.message.clone(), "↵ Confirm · Esc Cancel"));
    if let Some((question, keys)) = confirm.or_else(|| shortcut_page::bar(launcher)) {
        status = status.child(label(&question, small, fg).grow(1.)).child(text(keys).font(small).color(muted));
    } else {
        let key = |k: &str| row().h(18.).px(5.).radius(4.).center_y().fill(rule).child(label(k, small, fg));
        let mut left = row().grow(1.).min_w(0.).gap(8.).center_y();
        let view_icon = launcher.view.as_ref().and_then(|v| launcher.icons.get(v.spec.icon.as_ref()?));
        if let Some(img) = view_icon.filter(|i| i.size().is_some()) {
            left = left.child(el().size(16., 16.).pixels_fit(img.pixels(), SurfaceFit::Fit));
        }
        let (said, primary) = launcher.bar();
        status = status.child(left.child(label(&said, small, muted)));
        if let Some(primary) = primary {
            status = status.child(label(primary, small, fg)).child(key("↵"));
        }
        if actions.is_some() {
            status = status.child(label("Actions", small, muted)).child(key("⌘")).child(key("K"));
        }
    }
    let lead = if launcher.view.is_some() {
        let back = text("‹").font(TextStyle::new(26., 300.).lh(28.)).color(muted);
        row().size(28., 28.).center().label("Back").on_press(|l: &mut Launcher| l.close_view()).child(back)
    } else {
        icon(&CRESCENT, 20.).mx(4.).color(muted)
    };
    let mut bar = row().w_full().h(52.).px(20.).gap(12.).center_y().child(lead).child(field);
    if let Some(chosen) = launcher.view.as_ref().and_then(|v| v.spec.filters.get(v.spec.filter)) {
        let open = |l: &mut Launcher| l.filter_menu = l.view.as_ref().map(|v| v.spec.filter);
        let dropdown = row().h(28.).px(10.).gap(6.).radius(8.).border(1., rule).center_y().on_press(open);
        let dropdown = dropdown.label(format!("Filter: {chosen}")).has_popup(HasPopup::Listbox);
        bar = bar.child(dropdown.child(label(chosen, normal, fg)).child(label("⌄", normal, muted)));
    }
    if let Some((_, button)) = launcher.button() {
        let pill = row().h(28.).px(10.).radius(8.).border(1., rule).center_y().on_press(Launcher::press_button);
        bar = bar.child(pill.child(label(button, small, fg)));
    }
    if cfg.drag_to_move {
        bar = bar.window_drag();
    }
    // No border or radius: the panel's corner_radius clips the window, and the system shadow
    // already draws its edge; a border of our own showed as a second ring inside it.
    let window = col().w_full().h_full().gradient(bg, deep);
    if launcher.aside() {
        return window.child(shortcut_page::aside(launcher, palette));
    }
    if launcher.expanded {
        window.child(bar.border_sides([0., 0., 1., 0.], rule)).child(page.unwrap_or(body)).child(status)
    } else {
        window.child(bar)
    }
}
