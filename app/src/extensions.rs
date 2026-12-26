// Each extension runs on its own thread with its own Lua 5.4 state, linked in from lua.c and driven
// by one-way JSON strings, so Lua never calls back into Rust. Only the latest foreground search
// counts.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_int, c_void};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use serde_json::{Value, json};

use crate::{Event, Search, config, picks, snapshot, updates};

const TIMEOUT: Duration = Duration::from_secs(5);
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(1);
/// How long a search waits for one `query` hook before it goes on with the text as it is.
const QUERY_WAIT: Duration = Duration::from_millis(200);
/// Lua stops a call at its limit, but not inside a C function such as `string.find`. A call this far
/// past its limit is stuck in one, and nothing can end it: killing the thread could leave a lock held.
const GRACE: Duration = Duration::from_secs(1);
/// How often a wait for extensions looks for stuck ones.
const TICK: Duration = Duration::from_millis(100);
const API_LUA: &str = include_str!("api.lua");
const TYPES_LUA: &str = include_str!("../types/luacast.lua");

// lua.c says what the first two do; the third is Lua's own.
unsafe extern "C" {
    fn lc_new(api: *const c_char, len: usize) -> *mut c_void;
    fn lc_call(
        lua: *mut c_void,
        arg: *const c_char,
        len: usize,
        current: *const u64,
        seq: u64,
        limit_ms: u32,
        out: *mut *const c_char,
        out_len: *mut usize,
    ) -> c_int;
    fn lua_close(lua: *mut c_void);
}

/// One start of an extension's file, shared by its thread and the engine.
struct Load {
    name: String,
    source: &'static str,
    entry: PathBuf,
    /// An extension of this name ran before, so a row listed from it can no longer run.
    replaced: bool,
    started: Instant,
    /// When the call its thread is in counts as stuck.
    due: Mutex<Option<Instant>>,
    reported: AtomicBool,
}

impl Load {
    fn new(name: &str, source: &'static str, entry: PathBuf, replaced: bool) -> Self {
        let (name, started, due) = (name.into(), Instant::now(), Mutex::new(None));
        Self { name, source, entry, replaced, started, due, reported: AtomicBool::new(false) }
    }

    fn stuck(&self) -> bool {
        self.due.lock().unwrap().is_some_and(|due| Instant::now() > due)
    }

    fn info(&self, status: &'static str) -> ExtensionInfo {
        ExtensionInfo {
            name: self.name.clone(),
            source: self.source,
            path: self.entry.display().to_string(),
            keywords: Vec::new(),
            view: None,
            status,
            load_ms: None,
            error: None,
        }
    }
}

type Rows = mpsc::Sender<Vec<snapshot::Row>>;

/// A search's rows, a batch as each extension answers. It ends once all have but the stuck ones.
struct Answers {
    rx: mpsc::Receiver<Vec<snapshot::Row>>,
    /// The extensions asked. The sender is gone once that one has answered.
    asked: Vec<(Arc<Load>, Weak<Rows>)>,
}

impl Iterator for Answers {
    type Item = Vec<snapshot::Row>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.rx.recv_timeout(TICK) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                answer => return answer.ok(),
            }
            let waiting = self.asked.iter().any(|(load, tx)| tx.strong_count() > 0 && !load.stuck());
            // One may have answered since the timeout.
            match self.rx.try_recv() {
                Err(_) if waiting => {}
                answer => return answer.ok(),
            }
        }
    }
}

#[derive(Clone)]
struct Extension {
    jobs: mpsc::Sender<Job>,
    declared: Declared,
    load: Arc<Load>,
}

impl Extension {
    fn send(&self, f: impl FnOnce(&Vm) + Send + 'static) {
        _ = self.jobs.send(Box::new(f));
    }

    /// Asks for rows, which go to `tx`, unless a newer search starts first. `seq` is as in `Vm::call`.
    fn ask(&self, seq: Option<u64>, req: Value, tx: &Rows) -> (Arc<Load>, Weak<Rows>) {
        let tx = Arc::new(tx.clone());
        let asked = (self.load.clone(), Arc::downgrade(&tx));
        self.send(move |vm| {
            if seq.is_some_and(|s| !vm.is_current(s)) {
                return;
            }
            if let Some(found) = vm.call(seq, req) {
                _ = tx.send(found);
            }
        });
        asked
    }
}

#[derive(Clone, serde::Deserialize)]
struct Declared {
    /// Fields it has that luacast does not know, one a line.
    warning: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    keyword_only: bool,
    query: bool,
    empty: bool,
    copied: bool,
    settings: bool,
    #[serde(default)]
    unload: bool,
    #[serde(default)]
    loaded: bool,
    view: Option<snapshot::View>,
}

impl Declared {
    /// The search to send for a typed `query`, unless the extension takes no part in it. `plain`: no
    /// other extension has the query to itself.
    fn search(&self, query: &str, plain: bool) -> Option<Value> {
        let (first, rest) = query.split_once(' ').unwrap_or((query, ""));
        if self.keywords.iter().any(|k| k == first) {
            return Some(json!({ "op": "search", "query": rest.trim(), "keyword": true, "trigger": first }));
        }
        let query = query.trim();
        (plain && !self.keyword_only && (!query.is_empty() || self.empty))
            .then(|| json!({ "op": "search", "query": query, "keyword": false }))
    }
}

/// What an extension's `loaded` asks the launcher to have ready.
#[derive(serde::Deserialize)]
struct Loaded {
    icons: Vec<String>,
}

#[derive(Clone, serde::Serialize)]
struct ExtensionInfo {
    name: String,
    source: &'static str,
    path: String,
    keywords: Vec<String>,
    /// Its view's title.
    view: Option<String>,
    status: &'static str,
    load_ms: Option<u64>,
    error: Option<String>,
}

struct Registry {
    entries: Mutex<BTreeMap<String, ExtensionInfo>>,
    version: AtomicU64,
}

impl Registry {
    fn new() -> Self {
        Self { entries: Mutex::default(), version: AtomicU64::new(1) }
    }

    fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn snapshot(&self) -> Value {
        let list: Vec<ExtensionInfo> = self.entries.lock().unwrap().values().cloned().collect();
        serde_json::to_value(list).unwrap_or_else(|_| Value::Array(Vec::new()))
    }

    fn set(&self, info: ExtensionInfo) {
        self.entries.lock().unwrap().insert(info.name.clone(), info);
        self.version.fetch_add(1, Ordering::Release);
    }

    fn set_status(&self, name: &str, status: &'static str) {
        if let Some(info) = self.entries.lock().unwrap().get_mut(name) {
            info.status = status;
            self.version.fetch_add(1, Ordering::Release);
        }
    }

    fn remove(&self, name: &str) {
        if self.entries.lock().unwrap().remove(name).is_some() {
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Effect {
    Clipboard { text: String, media: Option<String>, paste: bool },
    Link { url: String },
    ConfigSet { key: String, value: Value },
    Notify { message: String },
    Warning { message: String },
    SetQuery { text: String },
    Refresh,
    Forget { id: String },
    OpenView { source: String },
    RecordHotkey { source: String },
    MediaKey { code: isize },
    CheckUpdate,
    RestartToUpdate,
}

#[derive(serde::Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default)]
    value: Value,
    error: Option<String>,
    #[serde(default)]
    effects: Vec<Value>,
}

/// What becomes of the effects a call asks for.
enum Effects {
    Apply(picks::Picks),
    /// `luacast try` prints them.
    Keep(RefCell<Vec<Value>>),
}

enum Failure {
    Cancelled,
    Failed(String),
}
use Failure::{Cancelled, Failed};

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        match failure {
            Failed(msg) => msg,
            Cancelled => "cancelled".into(),
        }
    }
}

struct Vm {
    load: Arc<Load>,
    current: Arc<AtomicU64>,
    lua: *mut c_void,
    config_version: Cell<u64>,
    registry: Arc<Registry>,
    registry_version: Cell<u64>,
    effects: Effects,
}

impl Drop for Vm {
    fn drop(&mut self) {
        unsafe { lua_close(self.lua) };
    }
}

impl Vm {
    fn load(
        load: Arc<Load>,
        current: Arc<AtomicU64>,
        registry: Arc<Registry>,
        effects: Effects,
    ) -> (Self, Result<Declared, String>) {
        let vm = Self {
            load,
            current,
            lua: unsafe { lc_new(API_LUA.as_ptr().cast(), API_LUA.len()) },
            config_version: Cell::new(0),
            registry,
            registry_version: Cell::new(0),
            effects,
        };
        let init = json!({
            "name": vm.load.name, "entry": vm.load.entry, "dir": config::data_dir(), "schema": config::schema(),
            "fields": fields(), "trial": matches!(vm.effects, Effects::Keep(_)),
        });
        let declared = vm.invoke(None, TIMEOUT, init).map_err(String::from);
        let declared =
            declared.and_then(|v| serde_json::from_value(v).map_err(|e| format!("invalid extension declaration: {e}")));
        (vm, declared)
    }

    fn is_current(&self, seq: u64) -> bool {
        self.current.load(Ordering::Acquire) == seq
    }

    /// Calls into Lua, stopping it once `limit` has passed or the search `seq` is no longer the
    /// current one.
    fn invoke(&self, seq: Option<u64>, limit: Duration, mut req: Value) -> Result<Value, Failure> {
        req["update"] = json!(updates::state());
        let mut sent_config = None;
        let ver = config::version();
        if self.config_version.get() != ver {
            if let Some(obj) = req.as_object_mut() {
                obj.entry("config").or_insert_with(|| Value::Object((*config::raw()).clone()));
            }
            sent_config = Some(ver);
        }
        let mut sent_registry = None;
        let rver = self.registry.version();
        if self.registry_version.get() != rver {
            if let Some(obj) = req.as_object_mut() {
                obj.entry("extensions").or_insert_with(|| self.registry.snapshot());
            }
            sent_registry = Some(rver);
        }
        let (req, mut out, mut len) = (req.to_string(), std::ptr::null(), 0);
        *self.load.due.lock().unwrap() = Some(Instant::now() + limit + GRACE);
        let status = unsafe {
            lc_call(
                self.lua,
                req.as_ptr().cast(),
                req.len(),
                self.current.as_ptr(),
                // Searches count from 1, so 0 is no search.
                seq.unwrap_or(0),
                limit.as_millis() as u32,
                &mut out,
                &mut len,
            )
        };
        *self.load.due.lock().unwrap() = None;
        let text = || unsafe { std::slice::from_raw_parts(out.cast::<u8>(), len) };
        // lua.c's LC_OK, LC_ERROR, LC_CANCELLED and LC_TIMED_OUT.
        match status {
            0 => {
                if let Some(ver) = sent_config {
                    self.config_version.set(ver);
                }
                if let Some(rver) = sent_registry {
                    self.registry_version.set(rver);
                }
                let reply: Reply = serde_json::from_slice(text()).map_err(|e| Failed(e.to_string()))?;
                match &self.effects {
                    Effects::Apply(picks) => {
                        let effects = serde_json::from_value(Value::Array(reply.effects));
                        apply_effects(&self.load.name, picks, effects.map_err(|e| Failed(e.to_string()))?);
                    }
                    Effects::Keep(kept) => kept.borrow_mut().extend(reply.effects),
                }
                if reply.ok {
                    Ok(reply.value)
                } else {
                    Err(Failed(reply.error.unwrap_or_else(|| "extension error".into())))
                }
            }
            1 => Err(Failed(String::from_utf8_lossy(text()).into())),
            2 => Err(Cancelled),
            _ => Err(Failed(format!("timed out after {}s", limit.as_secs()))),
        }
    }

    /// `seq` is the live search the call is part of: the call gives up when a newer search starts,
    /// and its failure shows in the status bar. A background call has none and fails silently.
    fn call<T: serde::de::DeserializeOwned>(&self, seq: Option<u64>, req: Value) -> Option<T> {
        let out =
            self.invoke(seq, TIMEOUT, req).and_then(|v| serde_json::from_value(v).map_err(|e| Failed(e.to_string())));
        match out {
            Ok(v) => Some(v),
            Err(Failed(msg)) if seq.is_some() => {
                self.fail(seq, &msg);
                None
            }
            Err(_) => None,
        }
    }

    fn run(&self, req: Value) {
        match self.invoke(None, RUN_TIMEOUT, req) {
            Ok(Value::Bool(false)) => return,
            Err(Failed(msg)) => self.fail(None, &msg),
            _ => {}
        }
        crate::emit(Event::RunFinished);
    }

    fn fail(&self, seq: Option<u64>, err: &str) {
        let msg = error_line(&self.load.name, err);
        if seq.is_none_or(|s| self.current.load(Ordering::SeqCst) == s) {
            crate::emit(Event::Status(seq, msg));
        }
    }
}

type Job = Box<dyn FnOnce(&Vm) + Send>;

pub struct Engine {
    dir: PathBuf,
    bundled: Option<PathBuf>,
    extensions: Mutex<BTreeMap<String, Extension>>,
    /// The newest load of each name. An older one may still be stuck, and what it does later is ignored.
    loads: Mutex<BTreeMap<String, Arc<Load>>>,
    registry: Arc<Registry>,
    current: Arc<AtomicU64>,
    picks: picks::Picks,
}

impl Engine {
    pub fn start() -> Arc<Self> {
        let data = config::data_dir();
        let dir = data.join("extensions");
        _ = std::fs::create_dir_all(&dir);
        let types = data.join("types/luacast.lua");
        if std::fs::read(&types).ok().as_deref() != Some(TYPES_LUA.as_bytes()) {
            _ = std::fs::create_dir_all(types.parent().unwrap());
            _ = std::fs::write(&types, TYPES_LUA);
        }
        let bundled = std::env::var_os("LUACAST_BUILTIN_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("../Resources/extensions")));
        let engine = Arc::new(Self {
            dir,
            bundled,
            extensions: Mutex::default(),
            loads: Mutex::default(),
            registry: Arc::new(Registry::new()),
            current: Arc::new(AtomicU64::new(0)),
            picks: picks::Picks::load(),
        });
        let watcher = engine.clone();
        thread::spawn(move || watcher.boot_and_watch());
        engine
    }

    pub fn is_current(&self, seq: u64) -> bool {
        self.current.load(Ordering::SeqCst) == seq
    }

    /// The view `source` declares, with its name filled in.
    pub fn view(&self, source: &str) -> Option<snapshot::View> {
        let view = self.extensions.lock().unwrap().get(source)?.declared.view.clone()?;
        Some(snapshot::View { source: source.into(), ..view })
    }

    /// The live search: cancels the one before it and streams its rows to the launcher. In a view,
    /// only the extension `view` names searches.
    pub fn search(self: &Arc<Self>, query: String, view: Option<snapshot::View>) {
        let seq = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        let engine = self.clone();
        thread::spawn(move || {
            if !engine.is_current(seq) {
                return;
            }
            let boosts = engine.boosts(&query);
            let mut answers = match view {
                Some(view) => engine.ask_view(&view, query, &boosts, seq),
                None => engine.ask(query, &boosts, Some(seq), true),
            };
            let mut rows: Vec<snapshot::Row> = Vec::new();
            while let Some(first) = answers.next() {
                if !engine.is_current(seq) {
                    return;
                }
                let mut added = !first.is_empty();
                rows.extend(picks::apply(&boosts, first));
                let mut done = false;
                loop {
                    match answers.rx.try_recv() {
                        Ok(more) => {
                            if !more.is_empty() {
                                added = true;
                                rows.extend(picks::apply(&boosts, more));
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            done = true;
                            break;
                        }
                    }
                }
                if !engine.is_current(seq) {
                    return;
                }
                if added {
                    rows.sort_by(rank);
                }
                if done {
                    crate::emit(Event::Search(seq, Search::Finished(rows)));
                    return;
                }
                // A last resort waits for every answer: an Enter must not find it on top while a real row is on its way.
                let real: Vec<_> = rows.iter().filter(|r| r.score >= 0.).cloned().collect();
                if added && !real.is_empty() {
                    crate::emit(Event::Search(seq, Search::Partial(real)));
                }
            }
            engine.report_stuck(answers.asked.iter().map(|(load, _)| load));
            if engine.is_current(seq) {
                crate::emit(Event::Search(seq, Search::Finished(rows)));
            }
        });
    }

    /// Performs the top row of a search in the background, leaving the live search and its rows alone.
    pub fn run_top(self: &Arc<Self>, query: String) {
        let engine = self.clone();
        thread::spawn(move || {
            let boosts = engine.boosts(&query);
            let rows = engine.ask(query, &boosts, None, false).flat_map(|batch| picks::apply(&boosts, batch));
            // A hotkey whose row is gone does nothing, rather than run the last resort.
            if let Some(top) = rows.filter(|r| r.score >= 0.).min_by(rank) {
                engine.run(&top.source, top.id, 0);
            }
        });
    }

    /// The learned boosts for `query`, except for the extensions that declare it as a bare keyword:
    /// those list their rows in an order of their own, such as emoji's pins first, which a pick under
    /// `emoji rocket` must not reorder for the prefix `emoji`.
    fn boosts(&self, query: &str) -> picks::Boosts {
        let mut boosts = self.picks.boosts(query);
        let bare = query.trim();
        let extensions = self.extensions.lock().unwrap();
        boosts.retain(|source, _| {
            !extensions.get(source).is_some_and(|ext| ext.declared.keywords.iter().any(|k| k == bare))
        });
        boosts
    }

    /// Lets the `query` hooks rewrite the query, then asks every extension it matches for rows: one
    /// batch arrives as each extension answers, and each learns its rows' `boosts` so it can keep them
    /// past its own cut. A stuck extension is left out. `seq` is as in `Vm::call`. With `bare_plain`, a
    /// keyword typed alone is also searched as a plain word, unless a declaring extension is `keyword_only`.
    fn ask(&self, mut query: String, boosts: &picks::Boosts, seq: Option<u64>, bare_plain: bool) -> Answers {
        let mut exts: Vec<(String, Extension)> =
            self.extensions.lock().unwrap().iter().map(|(n, e)| (n.clone(), e.clone())).collect();
        self.report_stuck(exts.iter().map(|(_, ext)| &ext.load));
        exts.retain(|(_, ext)| !ext.load.stuck());
        for (_, ext) in exts.iter().filter(|(_, e)| e.declared.query) {
            let ((tx, rx), q) = (mpsc::channel(), query.clone());
            ext.send(move |vm| {
                if seq.is_some_and(|s| !vm.is_current(s)) {
                    return;
                }
                let req = json!({ "op": "query", "query": q });
                _ = tx.send(vm.call::<Option<String>>(seq, req).flatten());
            });
            query = rx.recv_timeout(QUERY_WAIT).ok().flatten().unwrap_or(query);
        }
        let first = query.split(' ').next().unwrap();
        let declares = |e: &Extension| e.declared.keywords.iter().any(|k| k == first);
        let plain = !exts.iter().any(|(_, e)| declares(e))
            || (bare_plain
                && !query.contains(' ')
                && !exts.iter().any(|(_, e)| declares(e) && e.declared.keyword_only));
        let ((tx, rx), mut asked) = (mpsc::channel(), Vec::new());
        for (_, ext) in exts.iter().filter(|(_, e)| e.declared.view.is_some() && !query.trim().is_empty()) {
            asked.push(ext.ask(seq, json!({ "op": "commands", "query": query.trim() }), &tx));
        }
        for (name, ext) in &exts {
            let Some(mut req) = ext.declared.search(&query, plain) else { continue };
            if let Some(picks) = boosts.get(name) {
                req["picks"] = json!(picks);
            }
            asked.push(ext.ask(seq, req, &tx));
        }
        Answers { rx, asked }
    }

    fn ask_view(&self, view: &snapshot::View, query: String, boosts: &picks::Boosts, seq: u64) -> Answers {
        let ((tx, rx), mut asked) = (mpsc::channel(), Vec::new());
        let picks = boosts.get(&view.source).cloned();
        let filter = view.filters.get(view.filter).cloned();
        if let Some(ext) = self.extensions.lock().unwrap().get(&view.source).filter(|ext| !ext.load.stuck()) {
            let req = json!({ "op": "search", "query": query, "keyword": true, "view": true, "filter": filter, "picks": picks });
            asked.push(ext.ask(Some(seq), req, &tx));
        }
        Answers { rx, asked }
    }

    /// Remembers that the user ran `row`'s own action for `query`.
    pub fn picked(&self, query: &str, row: &snapshot::Row) {
        self.picks.record(query, row);
    }

    pub fn copied(&self, copy: impl FnOnce() -> Option<Value>) {
        let hooks: Vec<_> = self.extensions.lock().unwrap().values().filter(|e| e.declared.copied).cloned().collect();
        if let Some(copy) = (!hooks.is_empty()).then(copy).flatten() {
            for ext in hooks {
                let copy = copy.clone();
                ext.send(move |vm| {
                    let req = json!({ "op": "copied", "copy": copy });
                    if let Err(Failed(msg)) = vm.invoke(None, TIMEOUT, req) {
                        vm.fail(None, &msg);
                    }
                });
            }
        }
    }

    pub fn is_loaded(&self, source: &str) -> bool {
        self.extensions.lock().unwrap().contains_key(source)
    }

    pub fn run(&self, source: &str, id: usize, extra: usize) {
        if let Some(ext) = self.extensions.lock().unwrap().get(source) {
            ext.send(move |vm| vm.run(json!({ "op": "run", "id": id, "extra": extra })));
        }
    }

    pub fn open_settings(&self) {
        for ext in self.extensions.lock().unwrap().values().filter(|e| e.declared.settings) {
            ext.send(|vm| vm.run(json!({ "op": "settings" })));
        }
    }

    fn dirs(&self) -> impl Iterator<Item = &Path> {
        [Some(self.dir.as_path()), self.bundled.as_deref()].into_iter().flatten()
    }

    /// "Ready" means that every extension has loaded, failed or is stuck. A search does not wait for it:
    /// it asks the extensions loaded so far.
    fn boot_and_watch(self: &Arc<Self>) {
        let names: BTreeSet<String> = self.dirs().flat_map(list_dir).filter(|n| !n.starts_with('.')).collect();
        let mut seen = BTreeMap::new();
        let loading = self.reload_many(names.iter().map(String::as_str), &mut seen);

        let (data, (tx, rx)) = (config::data_dir(), mpsc::channel());
        let watcher = (|| -> notify::Result<_> {
            let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
                ev.into_iter().flat_map(|e| e.paths).for_each(|p| _ = tx.send(p));
            })?;
            w.watch(&data, RecursiveMode::Recursive)?;
            Ok(w)
        })();
        let watching = watcher.as_ref().map(|_| ()).map_err(|e| format!("Error in extensions: {e}"));
        self.watch_loads(loading, Some(watching));
        if watcher.is_err() {
            return;
        }
        let mut disabled = config::get().disabled.clone();

        let canon = data.canonicalize().unwrap_or_else(|_| data.clone());
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            while let Ok(next) = rx.recv_timeout(Duration::from_millis(50)) {
                batch.push(next);
            }
            let (mut cfg_changed, mut dirty) = (false, Vec::new());
            let mut push_dirty = |name: String| {
                dirty.retain(|existing| existing != &name);
                dirty.push(name);
            };
            for p in batch {
                let Ok(rel) = p.strip_prefix(&data).or_else(|_| p.strip_prefix(&canon)) else { continue };
                let mut parts = rel.components().filter_map(|c| c.as_os_str().to_str());
                match (parts.next(), parts.next()) {
                    (Some("config.json"), None) => cfg_changed = true,
                    (Some("extensions"), Some(n)) if !n.starts_with('.') => push_dirty(n.to_string()),
                    _ => {}
                }
            }
            if cfg_changed {
                config::reload();
                crate::emit(Event::Config);
                let now = config::get().disabled.clone();
                for name in now.symmetric_difference(&disabled) {
                    seen.remove(name);
                    push_dirty(name.clone());
                }
                disabled = now;
            }
            let loading = self.reload_many(dirty.iter().map(String::as_str), &mut seen);
            self.watch_loads(loading, None);
        }
    }

    fn find_entry(&self, name: &str) -> Option<(&'static str, PathBuf)> {
        let candidates = [(Some(self.dir.as_path()), "user"), (self.bundled.as_deref(), "bundled")];
        candidates.into_iter().find_map(|(dir, source)| {
            let path = dir?.join(name);
            let entry = if path.is_dir() { path.join("init.lua") } else { path };
            (entry.is_file() && entry.extension().is_some_and(|e| e == "lua")).then_some((source, entry))
        })
    }

    /// `seen` holds the files each extension had last time. FSEvents can report one change twice,
    /// further apart than a batch, so an extension whose files are still those stays as it is.
    fn reload_many<'a>(
        self: &Arc<Self>,
        names: impl IntoIterator<Item = &'a str>,
        seen: &mut BTreeMap<String, BTreeSet<Stamp>>,
    ) -> Vec<Loading> {
        let disabled = &config::get().disabled;
        let mut loading = Vec::new();
        for name in names {
            let found = self.find_entry(name);
            let mut files = BTreeSet::new();
            if let Some((_, entry)) = &found {
                let root = if entry.ends_with(name) { entry } else { entry.parent().unwrap() };
                stamp(root.into(), root.metadata(), &mut files);
            }
            if seen.get(name) == Some(&files) {
                continue;
            }
            seen.insert(name.into(), files);
            self.loads.lock().unwrap().remove(name);
            // Run the outgoing VM's `unload()` before booting its replacement so flushed state is visible.
            let prev = self.extensions.lock().unwrap().remove(name);
            let had = prev.is_some();
            retire(prev);
            let load = found.map(|(source, entry)| Arc::new(Load::new(name, source, entry, had)));
            if disabled.contains(name) {
                match load {
                    Some(load) => self.registry.set(load.info("disabled")),
                    None => self.registry.remove(name),
                }
                if had {
                    report(name, true, format!("Disabled {name}"));
                }
                continue;
            }
            let Some(load) = load else {
                self.registry.remove(name);
                report(name, had, format!("Removed {name}"));
                continue;
            };
            self.loads.lock().unwrap().insert(name.into(), load.clone());
            let (loaded, wait) = mpsc::channel();
            loading.push((load.clone(), wait));
            let engine = self.clone();
            thread::spawn(move || run_vm(engine, load, loaded));
        }
        loading
    }

    /// Puts an extension in service once its file has run, whatever the others are doing.
    fn loaded(&self, load: &Arc<Load>, jobs: mpsc::Sender<Job>, declared: Result<Declared, String>) {
        let loads = self.loads.lock().unwrap();
        if !is_newest(&loads, load) {
            return;
        }
        load.reported.store(false, Ordering::SeqCst);
        let name = &load.name;
        match declared {
            Ok(declared) => {
                let ms = load.started.elapsed().as_millis() as u64;
                let warning = declared.warning.clone();
                let status = match &warning {
                    Some(warning) => error_line(name, warning),
                    None => format!("Loaded {name} in {ms} ms"),
                };
                self.registry.set(ExtensionInfo {
                    keywords: declared.keywords.clone(),
                    view: declared.view.as_ref().map(|v| v.title.clone()),
                    load_ms: Some(ms),
                    error: warning,
                    ..load.info("ready")
                });
                let ext = Extension { jobs, declared, load: load.clone() };
                if ext.declared.loaded {
                    ext.send(|vm| match vm.invoke(None, TIMEOUT, json!({ "op": "loaded" })) {
                        Ok(found) => match serde_json::from_value::<Loaded>(found) {
                            Ok(found) => crate::emit(Event::PreloadIcons(found.icons)),
                            Err(e) => vm.fail(None, &e.to_string()),
                        },
                        Err(Failed(msg)) => vm.fail(None, &msg),
                        Err(Cancelled) => {}
                    });
                }
                self.extensions.lock().unwrap().insert(name.clone(), ext);
                report(name, load.replaced, status);
            }
            Err(msg) => {
                let status = error_line(name, &msg);
                self.registry.set(ExtensionInfo { error: Some(msg), ..load.info("error") });
                report(name, load.replaced, status);
            }
        }
    }

    /// "Ready", or the error of an extension that did not load, which "Ready" would hide.
    fn ready(&self) -> String {
        let entries = self.registry.entries.lock().unwrap();
        entries.values().find_map(|e| Some(error_line(&e.name, e.error.as_ref()?))).unwrap_or_else(|| "Ready".into())
    }

    /// At boot, shows `ready` or why no file is watched once each has loaded, failed or is stuck. Waits
    /// on a thread of its own, so a file saved meanwhile loads at once, also one that fixes a stuck extension.
    fn watch_loads(self: &Arc<Self>, loading: Vec<Loading>, watching: Option<Result<(), String>>) {
        let engine = self.clone();
        thread::spawn(move || {
            for (load, ended) in &loading {
                while ended.recv_timeout(TICK) == Err(mpsc::RecvTimeoutError::Timeout) && !load.stuck() {}
            }
            if let Some(watching) = watching {
                crate::emit(Event::Status(None, watching.map_or_else(|e| e, |()| engine.ready())));
            }
            // After "Ready", which would hide it.
            engine.report_stuck(loading.iter().map(|(load, _)| load));
        });
    }

    /// Says once, in the status bar and in `luacast.extensions()`, that an extension is stuck.
    fn report_stuck<'a>(&self, loads: impl IntoIterator<Item = &'a Arc<Load>>) {
        let newest = self.loads.lock().unwrap();
        for load in loads {
            if is_newest(&newest, load) && load.stuck() && !load.reported.swap(true, Ordering::SeqCst) {
                if self.extensions.lock().unwrap().contains_key(&load.name) {
                    self.registry.set_status(&load.name, "not responding");
                } else {
                    self.registry.set(load.info("not responding"));
                }
                report(&load.name, load.replaced, format!("{} is not responding", load.name));
            }
        }
    }

    /// A call has returned, so an extension reported as stuck is not any more.
    fn answered(&self, load: &Arc<Load>) {
        let loads = self.loads.lock().unwrap();
        if load.reported.swap(false, Ordering::SeqCst) && is_newest(&loads, load) {
            self.registry.set_status(&load.name, "ready");
            crate::emit(Event::Status(None, self.ready()));
        }
    }
}

/// A file's path, inode, size, modification time in seconds and nanoseconds, and mode.
type Stamp = (PathBuf, u64, u64, i64, i64, u32);

/// Adds the file at `path`, or every file in the folder there. Links inside a folder are not followed, as they may loop.
fn stamp(path: PathBuf, meta: std::io::Result<std::fs::Metadata>, files: &mut BTreeSet<Stamp>) {
    let Ok(meta) = meta else { return };
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            stamp(entry.path(), entry.metadata(), files);
        }
    } else {
        files.insert((path, meta.ino(), meta.size(), meta.mtime(), meta.mtime_nsec(), meta.mode()));
    }
}

/// `replaced` is as in `Load`.
fn report(name: &str, replaced: bool, status: String) {
    if replaced {
        crate::emit(Event::Replaced(name.into()));
    }
    crate::emit(Event::Status(None, status));
}

fn retire(prev: Option<Extension>) {
    let Some(ext) = prev.filter(|e| e.declared.unload) else { return };
    let (tx, rx) = mpsc::channel();
    ext.send(move |vm| {
        _ = vm.invoke(None, UNLOAD_TIMEOUT, json!({ "op": "unload" }));
        _ = tx.send(());
    });
    _ = rx.recv_timeout(UNLOAD_TIMEOUT + Duration::from_millis(200));
}

/// A load, and a channel that closes once its file has run.
type Loading = (Arc<Load>, mpsc::Receiver<()>);

fn is_newest(loads: &BTreeMap<String, Arc<Load>>, load: &Arc<Load>) -> bool {
    loads.get(&load.name).is_some_and(|newest| Arc::ptr_eq(newest, load))
}

/// Runs an extension on this thread until it is replaced. `loading` is dropped once its file has run.
fn run_vm(engine: Arc<Engine>, load: Arc<Load>, loading: mpsc::Sender<()>) {
    let effects = Effects::Apply(engine.picks.clone());
    let (vm, declared) = Vm::load(load.clone(), engine.current.clone(), engine.registry.clone(), effects);
    let (jobs, queue) = mpsc::channel::<Job>();
    engine.loaded(&load, jobs, declared);
    drop(loading);
    for job in queue {
        job(&vm);
        engine.answered(&load);
    }
}

/// `luacast try`: loads one extension, runs one search as the launcher would, and prints the rows, and
/// the effects in place of applying them. True when nothing was wrong. It runs without the launcher, on
/// a temporary data folder with a copy of the extension's store.
pub fn try_file(file: &str, query: &str) -> bool {
    let mut entry = std::path::absolute(file).unwrap_or_else(|_| file.into());
    if entry.is_dir() {
        entry.push("init.lua");
    }
    let root = if entry.ends_with("init.lua") { entry.parent().unwrap() } else { &entry };
    let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();

    // Reads the user's config before the folder changes.
    config::get();
    let store = format!("data/{}.json", name.trim_end_matches(".lua"));
    let (user, dir) = (config::data_dir(), std::env::temp_dir().join(format!("luacast-try-{}", std::process::id())));
    _ = std::fs::create_dir_all(dir.join("data"));
    _ = std::fs::copy(user.join(&store), dir.join(&store));
    // No other thread runs yet.
    unsafe { std::env::set_var("LUACAST_DATA_DIR", &dir) };

    let load = Arc::new(Load::new(&name, "user", entry, false));
    let (watched, folder) = (load.clone(), dir.clone());
    thread::spawn(move || {
        while !watched.stuck() {
            thread::sleep(TICK);
        }
        println!("{}", json!({ "rows": [], "effects": [] }));
        eprintln!("Error in {}: not responding, stuck in one long call such as `string.find`", watched.name);
        _ = std::fs::remove_dir_all(folder);
        std::process::exit(1);
    });

    let effects = Effects::Keep(RefCell::default());
    let (vm, declared) = Vm::load(load, Arc::default(), Arc::new(Registry::new()), effects);
    let mut errors: Vec<String> = declared.iter().filter_map(|d| d.warning.clone()).collect();
    let rows = declared.and_then(|declared| search_once(&vm, &declared, query));
    let Effects::Keep(kept) = &vm.effects else { unreachable!() };
    let (warnings, effects): (Vec<_>, Vec<_>) = kept.take().into_iter().partition(|e| e["kind"] == "warning");
    errors.extend(warnings.iter().filter_map(|w| Some(w["message"].as_str()?.into())));
    let rows = rows.unwrap_or_else(|error| {
        errors.push(error);
        Vec::new()
    });
    println!("{}", serde_json::to_string_pretty(&json!({ "rows": rows, "effects": effects })).unwrap());
    for error in &errors {
        eprintln!("Error in {name}: {error}");
    }
    _ = std::fs::remove_dir_all(dir);
    errors.is_empty()
}

fn search_once(vm: &Vm, declared: &Declared, query: &str) -> Result<Vec<snapshot::Row>, String> {
    if declared.loaded {
        serde_json::from_value::<Loaded>(vm.invoke(None, TIMEOUT, json!({ "op": "loaded" }))?)
            .map_err(|e| e.to_string())?;
    }
    let mut query = query.to_string();
    if declared.query {
        let started = Instant::now();
        let rewritten = vm.invoke(None, TIMEOUT, json!({ "op": "query", "query": query }))?;
        if started.elapsed() > QUERY_WAIT {
            return Err(format!("`query` took {:.0?}, and a search waits {QUERY_WAIT:?} for it", started.elapsed()));
        }
        query = rewritten.as_str().map_or(query, Into::into);
    }
    let Some(search) = declared.search(&query, true) else {
        let why = if declared.keyword_only { "without its keyword" } else { "with nothing typed" };
        return Err(format!("`search` is not called {why}: {query:?}, keywords {:?}", declared.keywords));
    };
    serde_json::from_value(vm.invoke(None, TIMEOUT, search)?).map_err(|e| e.to_string())
}

fn apply_effects(source: &str, picks: &picks::Picks, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::Clipboard { text, media, paste } => {
                if paste {
                    crate::emit(Event::Hide);
                }
                crate::mac::clipboard(&text, media.as_deref(), paste);
            }
            Effect::Link { url } => crate::emit(Event::Link(url)),
            Effect::ConfigSet { key, value } => {
                config::set(&key, value);
                // A refused write changes no file, so the watcher says nothing.
                crate::emit(Event::Config);
            }
            Effect::Notify { message } => crate::emit(Event::Status(None, message)),
            Effect::Warning { message } => crate::emit(Event::Status(None, error_line(source, &message))),
            Effect::SetQuery { text } => crate::emit(Event::SetQuery(text)),
            Effect::Refresh => crate::emit(Event::Refresh),
            Effect::Forget { id } => picks.forget(source, &id),
            Effect::OpenView { source } => crate::emit(Event::OpenView(source)),
            Effect::RecordHotkey { source } => crate::emit(Event::RecordHotkey(source)),
            Effect::MediaKey { code } => crate::mac::media_key(code),
            Effect::CheckUpdate => updates::check(source),
            Effect::RestartToUpdate => updates::restart(source),
        }
    }
}

/// An error as the status bar has room for it: without its traceback.
fn error_line(name: &str, err: &str) -> String {
    format!("Error in {name}: {}", err.lines().next().unwrap_or_default())
}

/// The names of the fields that types/luacast.lua lists, by class.
fn fields() -> Value {
    let (mut classes, mut class) = (json!({}), "");
    for line in TYPES_LUA.lines() {
        if let Some(name) = line.strip_prefix("---@class ") {
            class = name;
        } else if let Some(field) = line.strip_prefix("---@field ") {
            classes[class][field.split(['?', ' ']).next().unwrap()] = true.into();
        }
    }
    classes
}

fn rank(a: &snapshot::Row, b: &snapshot::Row) -> std::cmp::Ordering {
    b.keyword
        .cmp(&a.keyword)
        .then_with(|| b.score.total_cmp(&a.score))
        .then_with(|| b.boost.total_cmp(&a.boost))
        .then_with(|| a.source.cmp(&b.source))
}

fn list_dir(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten();
    entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()
}
