// The rows the user ran for a typed query, in `learned.json`, so the engine ranks them higher when
// that query, or a prefix of it, is typed again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{config, snapshot::Row};

const HALF_LIFE_MS: f64 = 10. * 24. * 60. * 60. * 1000.;
const BOOST_PER_PICK: f64 = 15.;
const BOOST_MAX: f64 = 20.;
const PREFIX_WEIGHT: f64 = 0.5;
const MAX_ENTRIES: usize = 1000;
const MAX_QUERY_CHARS: usize = 100;
const MAX_IDENTITY_CHARS: usize = 200;
// A single pick falls below this after four half-lives (40 days unused), when it adds under one point.
const FLOOR: f64 = 1. / 16.;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(from = "serde_json::Value")]
struct Pick {
    count: f64,
    at: f64,
}

// A pick that is not two numbers, such as the `null` count an earlier build wrote, reads as count 0,
// so `prune` drops it alone and the rest of the file loads.
impl From<serde_json::Value> for Pick {
    fn from(pick: serde_json::Value) -> Self {
        Self { count: pick["count"].as_f64().unwrap_or(0.), at: pick["at"].as_f64().unwrap_or(0.) }
    }
}

impl Pick {
    /// A clock behind `at` counts as no age, and a hand-edited pick that would decay to a negative
    /// number, infinity or NaN gives 0.
    fn decayed(&self, now: f64) -> f64 {
        let decayed = self.count * 0.5f64.powf((now - self.at).max(0.) / HALF_LIFE_MS);
        if decayed.is_finite() && decayed > 0. { decayed } else { 0. }
    }
}

/// Query, then extension, then the row's identity.
type Store = BTreeMap<String, BTreeMap<String, BTreeMap<String, Pick>>>;

#[derive(Clone)]
pub struct Picks {
    path: PathBuf,
    store: Arc<Mutex<Store>>,
    writing: Arc<Mutex<()>>,
}

/// The boost for each extension's row identities the typed query has learned.
pub type Boosts = HashMap<String, HashMap<String, f64>>;

impl Picks {
    pub fn load() -> Self {
        let path = config::data_dir().join("learned.json");
        let mut store = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let old = config::data_dir().join("picks.json");
        let migrated = std::fs::read(&old)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .map(|old_picks| migrate(&mut store, old_picks))
            .is_some();
        let dropped = prune(&mut store, now());
        // Removing picks.json is what makes the migration run once; a failed write keeps it for the next start.
        if migrated && write(&path, &store).is_ok() {
            _ = std::fs::remove_file(old);
        }
        let picks = Self { path, store: Arc::new(Mutex::new(store)), writing: Arc::default() };
        // The dropped queries leave the disk now, not at the next pick, which may never come.
        if dropped && !migrated {
            picks.save();
        }
        picks
    }

    pub fn record(&self, query: &str, row: &Row) {
        let (query, id) = (key(query), identity(row));
        let too_long = query.chars().count() > MAX_QUERY_CHARS || id.chars().count() > MAX_IDENTITY_CHARS;
        if !config::get().learn_picks || row.no_learn || query.is_empty() || too_long {
            return;
        }
        let now = now();
        {
            let mut store = self.store.lock().unwrap();
            let rows = store.entry(query).or_default().entry(row.source.clone()).or_default();
            let pick = rows.entry(id.to_string()).or_insert(Pick { count: 0., at: now });
            *pick = Pick { count: pick.decayed(now) + 1., at: now };
            prune(&mut store, now);
        }
        self.save();
    }

    /// Forgets every pick of `source`'s row `identity`, for every query.
    pub fn forget(&self, source: &str, identity: &str) {
        self.store.lock().unwrap().retain(|_, sources| {
            if let Some(rows) = sources.get_mut(source) {
                rows.remove(identity);
                if rows.is_empty() {
                    sources.remove(source);
                }
            }
            !sources.is_empty()
        });
        self.save();
    }

    fn save(&self) {
        let (path, store, writing) = (self.path.clone(), self.store.clone(), self.writing.clone());
        // Each write serializes the store as it is once the previous write is done, so the last
        // write to finish holds every pick.
        std::thread::spawn(move || {
            let _writing = writing.lock().unwrap();
            _ = write(&path, &store.lock().unwrap());
        });
    }

    pub fn boosts(&self, query: &str) -> Boosts {
        let query = key(query);
        let mut boosts = Boosts::new();
        if !config::get().learn_picks || query.is_empty() {
            return boosts;
        }
        let now = now();
        for (stored, sources) in self.store.lock().unwrap().iter() {
            let weight = match stored.strip_prefix(&query) {
                Some("") => 1.,
                Some(_) => PREFIX_WEIGHT,
                None => continue,
            };
            for (source, rows) in sources {
                let ids = boosts.entry(source.clone()).or_default();
                for (id, pick) in rows {
                    *ids.entry(id.clone()).or_default() += weight * pick.decayed(now);
                }
            }
        }
        boosts.values_mut().flat_map(|ids| ids.values_mut()).for_each(|b| *b = (BOOST_PER_PICK * *b).min(BOOST_MAX));
        boosts
    }
}

fn write(path: &Path, store: &Store) -> std::io::Result<()> {
    let staged = path.with_extension("json.new");
    std::fs::write(&staged, serde_json::to_vec(store).unwrap())?;
    std::fs::rename(staged, path)
}

/// Merges the apps extension's own `picks.json`, from before the engine learned picks: query, then
/// app path, then a pick. A pick already in `store` keeps the larger count, so merging twice is harmless.
fn migrate(store: &mut Store, old: BTreeMap<String, BTreeMap<String, Pick>>) {
    for (query, rows) in old {
        let query = key(&query);
        if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
            continue;
        }
        for (path, pick) in rows {
            if path.chars().count() <= MAX_IDENTITY_CHARS {
                let mine = store.entry(query.clone()).or_default().entry("apps".into()).or_default();
                let kept = mine.entry(path).or_insert(pick);
                if pick.count > kept.count {
                    *kept = pick;
                }
            }
        }
    }
}

/// Adds each row's learned boost to its score.
pub fn apply(boosts: &Boosts, mut rows: Vec<Row>) -> Vec<Row> {
    if !boosts.is_empty() {
        for row in rows.iter_mut().filter(|row| !row.no_learn) {
            row.boost = boosts.get(&row.source).and_then(|ids| ids.get(identity(row))).copied().unwrap_or(0.);
            row.score += row.boost;
        }
    }
    rows
}

fn identity(row: &Row) -> &str {
    row.key.as_deref().filter(|k| !k.is_empty()).unwrap_or(&row.title)
}

fn key(query: &str) -> String {
    query.trim().to_lowercase()
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}

/// Drops the picks under `FLOOR`, then the weakest until at most `MAX_ENTRIES` are left, and says
/// whether it dropped any.
fn prune(store: &mut Store, now: f64) -> bool {
    let mut all: Vec<(f64, String, String, String)> = Vec::new();
    for (query, sources) in store.iter() {
        for (source, rows) in sources {
            for (id, pick) in rows {
                all.push((pick.decayed(now), query.clone(), source.clone(), id.clone()));
            }
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let weak = all.partition_point(|a| a.0 < FLOOR).max(all.len().saturating_sub(MAX_ENTRIES));
    for (_, query, source, id) in all.drain(..weak) {
        let sources = store.get_mut(&query).unwrap();
        let rows = sources.get_mut(&source).unwrap();
        rows.remove(&id);
        if rows.is_empty() {
            sources.remove(&source);
        }
        if sources.is_empty() {
            store.remove(&query);
        }
    }
    weak > 0
}
