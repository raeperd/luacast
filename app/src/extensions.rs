// Each extension runs on its own thread with its own Lua 5.4 state, linked in from lua.c and driven
// by one-way JSON strings, so Lua never calls back into Rust. Only the latest foreground search
// counts.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use serde_json::{Value, json};

use crate::{Event, Search, config, snapshot};

const TIMEOUT: Duration = Duration::from_secs(5);
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const API_LUA: &str = include_str!("api.lua");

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

#[derive(Clone)]
struct Extension {
    jobs: mpsc::Sender<Job>,
    declared: Declared,
    bundled: bool,
}

impl Extension {
    fn send(&self, f: impl FnOnce(&Vm) + Send + 'static) {
        _ = self.jobs.send(Box::new(f));
    }
}

#[derive(Clone, serde::Deserialize)]
struct Declared {
    keyword: Option<String>,
    keyword_only: bool,
    query: bool,
    empty: bool,
    copied: bool,
    settings: bool,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Effect {
    Clipboard { text: String, media: Option<String>, paste: bool },
    Link { url: String },
    ConfigSet { key: String, value: Value },
}

#[derive(serde::Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default)]
    value: Value,
    error: Option<String>,
    #[serde(default)]
    effects: Vec<Effect>,
}

enum Failure {
    Cancelled,
    Failed(String),
}
use Failure::{Cancelled, Failed};

struct Vm {
    name: String,
    current: Arc<AtomicU64>,
    lua: *mut c_void,
}

impl Drop for Vm {
    fn drop(&mut self) {
        unsafe { lua_close(self.lua) };
    }
}

impl Vm {
    /// Calls into Lua, stopping it once `limit` has passed or the search `seq` is no longer the
    /// current one.
    fn invoke(&self, seq: Option<u64>, limit: Duration, req: Value) -> Result<Value, Failure> {
        let (req, mut out, mut len) = (req.to_string(), std::ptr::null(), 0);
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
        let text = || unsafe { std::slice::from_raw_parts(out.cast::<u8>(), len) };
        // lua.c's LC_OK, LC_ERROR, LC_CANCELLED and LC_TIMED_OUT.
        match status {
            0 => {
                let reply: Reply = serde_json::from_slice(text()).map_err(|e| Failed(e.to_string()))?;
                apply_effects(reply.effects);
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
            Ok(_) => {}
            Err(Failed(msg)) => self.fail(None, &msg),
            Err(Cancelled) => {}
        }
        crate::emit(Event::RunFinished);
    }

    fn fail(&self, seq: Option<u64>, err: &str) {
        let msg = format!("Error in {}: {}", self.name, err.lines().next().unwrap_or_default());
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
    current: Arc<AtomicU64>,
}

impl Engine {
    pub fn start() -> Arc<Self> {
        let dir = config::data_dir().join("extensions");
        _ = std::fs::create_dir_all(&dir);
        let bundled = std::env::var_os("LUACAST_BUILTIN_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("../Resources/extensions")));
        let engine =
            Arc::new(Self { dir, bundled, extensions: Mutex::default(), current: Arc::new(AtomicU64::new(0)) });
        let watcher = engine.clone();
        thread::spawn(move || watcher.boot_and_watch());
        engine
    }

    pub fn is_current(&self, seq: u64) -> bool {
        self.current.load(Ordering::SeqCst) == seq
    }

    /// The live search: cancels the one before it and streams its rows to the launcher.
    pub fn search(self: &Arc<Self>, query: String) {
        let seq = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        let engine = self.clone();
        thread::spawn(move || {
            if !engine.is_current(seq) {
                return;
            }
            crate::emit(Event::Search(seq, Search::Started));
            let mut rows: Vec<snapshot::Row> = Vec::new();
            for batch in engine.ask(query, Some(seq)) {
                if !engine.is_current(seq) {
                    return;
                }
                if batch.is_empty() {
                    continue;
                }
                rows.extend(batch);
                rows.sort_by(rank);
                crate::emit(Event::Search(seq, Search::Partial(rows.clone())));
            }
            if engine.is_current(seq) {
                crate::emit(Event::Search(seq, Search::Finished(rows)));
            }
        });
    }

    /// Performs the top row of a search in the background, leaving the live search and its rows alone.
    pub fn run_top(self: &Arc<Self>, query: String) {
        let engine = self.clone();
        thread::spawn(move || {
            if let Some(top) = engine.ask(query, None).into_iter().flatten().min_by(rank) {
                engine.run(&top.source, top.id, 0);
            }
        });
    }

    /// Lets the `query` hooks rewrite the query, then asks every extension it matches for rows: one
    /// batch arrives as each extension answers. `seq` is as in `Vm::call`.
    fn ask(&self, mut query: String, seq: Option<u64>) -> mpsc::Receiver<Vec<snapshot::Row>> {
        let exts: Vec<Extension> = self.extensions.lock().unwrap().values().cloned().collect();
        for ext in exts.iter().filter(|e| e.declared.query) {
            let ((tx, rx), q) = (mpsc::channel(), query.clone());
            ext.send(move |vm| {
                let req = json!({ "op": "query", "query": q, "config": *config::raw() });
                _ = tx.send(vm.call::<Option<String>>(seq, req).flatten());
            });
            query = rx.recv().ok().flatten().unwrap_or(query);
        }
        let (first, rest) = query.split_once(' ').unwrap_or((&query, ""));
        let kw = exts.iter().any(|e| e.declared.keyword.as_deref() == Some(first)).then_some(first);
        let text = if kw.is_some() { rest.trim() } else { query.trim() };
        let (tx, rx) = mpsc::channel();
        let matching = exts.iter().filter(|e| {
            kw.map_or(!e.declared.keyword_only && (!text.is_empty() || e.declared.empty), |k| {
                e.declared.keyword.as_deref() == Some(k)
            })
        });
        for ext in matching {
            let (q, has_kw, tx) = (text.to_string(), kw.is_some(), tx.clone());
            ext.send(move |vm| {
                let req = json!({ "op": "search", "query": q, "keyword": has_kw, "config": *config::raw() });
                if let Some(found) = vm.call(seq, req) {
                    _ = tx.send(found);
                }
            });
        }
        rx
    }

    pub fn loaded(&self) -> Vec<snapshot::Extension> {
        let map = self.extensions.lock().unwrap();
        map.iter().map(|(n, e)| snapshot::Extension { name: n.clone(), bundled: e.bundled }).collect()
    }

    pub fn copied(&self, copy: impl FnOnce() -> Option<Value>) {
        let hooks: Vec<_> = self.extensions.lock().unwrap().values().filter(|e| e.declared.copied).cloned().collect();
        if let Some(copy) = (!hooks.is_empty()).then(copy).flatten() {
            for ext in hooks {
                let copy = copy.clone();
                ext.send(move |vm| {
                    let req = json!({ "op": "copied", "copy": copy, "config": *config::raw() });
                    if let Err(Failed(msg)) = vm.invoke(None, TIMEOUT, req) {
                        vm.fail(None, &msg);
                    }
                });
            }
        }
    }

    pub fn run(&self, source: &str, id: usize, extra: usize) {
        if let Some(ext) = self.extensions.lock().unwrap().get(source) {
            ext.send(move |vm| vm.run(json!({ "op": "run", "id": id, "extra": extra, "config": *config::raw() })));
        }
    }

    pub fn open_settings(&self) {
        for ext in self.extensions.lock().unwrap().values().filter(|e| e.declared.settings) {
            ext.send(|vm| vm.run(json!({ "op": "settings", "config": *config::raw() })));
        }
    }

    fn boot_and_watch(&self) {
        let names: BTreeSet<String> = [Some(&self.dir), self.bundled.as_ref()]
            .into_iter()
            .flatten()
            .flat_map(|d| list_dir(d))
            .filter(|n| !n.starts_with('.'))
            .collect();
        names.iter().for_each(|n| self.reload(n));

        let (data, (tx, rx)) = (config::data_dir(), mpsc::channel());
        let watch = (|| -> notify::Result<_> {
            let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
                ev.into_iter().flat_map(|e| e.paths).for_each(|p| _ = tx.send(p));
            })?;
            w.watch(&data, RecursiveMode::Recursive)?;
            Ok(w)
        })();
        let Ok(_w) = watch else {
            return crate::emit(Event::Status(None, format!("Error in extensions: {}", watch.unwrap_err())));
        };
        let mut disabled = config::get().disabled.clone();
        crate::emit(Event::Status(None, "Ready".into()));

        let canon = data.canonicalize().unwrap_or_else(|_| data.clone());
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            while let Ok(next) = rx.recv_timeout(Duration::from_millis(50)) {
                batch.push(next);
            }
            let (mut cfg_changed, mut dirty) = (false, HashSet::new());
            for p in batch {
                let Ok(rel) = p.strip_prefix(&data).or_else(|_| p.strip_prefix(&canon)) else { continue };
                let mut parts = rel.components().filter_map(|c| c.as_os_str().to_str());
                match (parts.next(), parts.next()) {
                    (Some("config.json"), None) => cfg_changed = true,
                    (Some("extensions"), Some(n)) if !n.starts_with('.') => _ = dirty.insert(n.to_string()),
                    _ => {}
                }
            }
            if cfg_changed {
                config::reload();
                crate::emit(Event::Config);
                let now = config::get().disabled.clone();
                for n in now.iter().chain(&disabled).filter(|n| now.contains(n) != disabled.contains(n)) {
                    dirty.insert(n.clone());
                }
                disabled = now;
            }
            dirty.iter().for_each(|n| self.reload(n));
        }
    }

    fn reload(&self, name: &str) {
        if config::get().disabled.iter().any(|d| d == name) {
            if self.extensions.lock().unwrap().remove(name).is_some() {
                crate::emit(Event::Status(None, format!("Disabled {name}")));
            }
            return;
        }
        let entry = [Some(&self.dir), self.bundled.as_ref()].into_iter().flatten().find_map(|dir| {
            let path = dir.join(name);
            let entry = if path.is_dir() { path.join("init.lua") } else { path };
            (entry.is_file() && entry.extension().is_some_and(|e| e == "lua")).then_some(entry)
        });
        let Some(entry) = entry else {
            self.extensions.lock().unwrap().remove(name);
            return crate::emit(Event::Status(None, format!("Removed {name}")));
        };
        let (bundled, started) = (!entry.starts_with(&self.dir), Instant::now());
        let ((jobs, queue), (loaded, load_result)) = (mpsc::channel(), mpsc::channel());
        let (current, thread_name) = (self.current.clone(), name.to_string());
        thread::spawn(move || run_vm(thread_name, entry, current, loaded, queue));
        match load_result.recv() {
            Ok(Ok(declared)) => {
                self.extensions.lock().unwrap().insert(name.into(), Extension { jobs, declared, bundled });
                crate::emit(Event::Status(None, format!("Loaded {name} in {} ms", started.elapsed().as_millis())));
            }
            Ok(Err(msg)) => {
                self.extensions.lock().unwrap().remove(name);
                let line = msg.lines().next().unwrap_or_default();
                crate::emit(Event::Status(None, format!("Error in {name}: {line}")));
            }
            Err(_) => _ = self.extensions.lock().unwrap().remove(name),
        }
    }
}

fn run_vm(
    name: String,
    entry: PathBuf,
    current: Arc<AtomicU64>,
    loaded: mpsc::Sender<Result<Declared, String>>,
    queue: mpsc::Receiver<Job>,
) {
    let vm = Vm { name, current, lua: unsafe { lc_new(API_LUA.as_ptr().cast(), API_LUA.len()) } };
    let (dir, schema) = (config::data_dir(), config::schema());
    let init = json!({ "name": vm.name, "entry": entry, "dir": dir, "config": *config::raw(), "schema": schema });
    let declared = vm
        .invoke(None, TIMEOUT, init)
        .and_then(|v| serde_json::from_value(v).map_err(|e| Failed(format!("invalid extension declaration: {e}"))));
    let declared = declared.map_err(|failure| match failure {
        Failed(msg) => msg,
        Cancelled => "cancelled".into(),
    });
    let failed = declared.is_err();
    _ = loaded.send(declared);
    if failed {
        return;
    }
    for job in queue {
        job(&vm);
    }
}

fn apply_effects(effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::Clipboard { text, media, paste } => {
                if paste {
                    crate::emit(Event::Hide);
                }
                crate::mac::clipboard(&text, media.as_deref(), paste);
            }
            Effect::Link { url } => crate::emit(Event::Link(url)),
            Effect::ConfigSet { key, value } => config::set(&key, value),
        }
    }
}

fn rank(a: &snapshot::Row, b: &snapshot::Row) -> std::cmp::Ordering {
    b.score.total_cmp(&a.score).then_with(|| a.source.cmp(&b.source))
}

fn list_dir(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten();
    entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()
}
