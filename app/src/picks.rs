// The rows the user ran for a typed query, in `learned.json`, so the engine ranks them higher when
// that query, or a prefix of it, is typed again.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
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
struct Pick {
    count: f64,
    at: f64,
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
type Tree<T> = BTreeMap<String, BTreeMap<String, BTreeMap<String, T>>>;
type Store = Tree<Pick>;

pub struct Picks {
    path: PathBuf,
    store: Arc<Mutex<Store>>,
    writing: Arc<Mutex<()>>,
}

/// The boost for each (extension, identity) the typed query has learned.
pub type Boosts = HashMap<(String, String), f64>;

impl Picks {
    pub fn load() -> Self {
        let path = config::data_dir().join("learned.json");
        let file: Tree<serde_json::Value> =
            std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // A pick that does not parse, such as the `null` count an earlier build wrote, decays to 0, so
        // `prune` drops it alone and keeps the rest of the file.
        let mut store = file
            .into_iter()
            .map(|(query, sources)| {
                let sources = sources.into_iter().map(|(source, rows)| {
                    let rows = rows
                        .into_iter()
                        .map(|(id, pick)| (id, serde_json::from_value(pick).unwrap_or(Pick { count: 0., at: 0. })));
                    (source, rows.collect())
                });
                (query, sources.collect())
            })
            .collect();
        let dropped = prune(&mut store, now());
        let picks = Self { path, store: Arc::new(Mutex::new(store)), writing: Arc::default() };
        // The dropped queries leave the disk now, not at the next pick, which may never come.
        if dropped {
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

    fn save(&self) {
        let (path, store, writing) = (self.path.clone(), self.store.clone(), self.writing.clone());
        // Each write serializes the store as it is once the previous write is done, so the last
        // write to finish holds every pick.
        std::thread::spawn(move || {
            let _writing = writing.lock().unwrap();
            let json = serde_json::to_vec(&*store.lock().unwrap()).unwrap();
            let staged = path.with_extension("json.new");
            if std::fs::write(&staged, json).is_ok() {
                _ = std::fs::rename(staged, path);
            }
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
                for (id, pick) in rows {
                    *boosts.entry((source.clone(), id.clone())).or_default() += weight * pick.decayed(now);
                }
            }
        }
        boosts.values_mut().for_each(|b| *b = (BOOST_PER_PICK * *b).min(BOOST_MAX));
        boosts
    }
}

/// Adds each row's learned boost to its score.
pub fn apply(boosts: &Boosts, mut rows: Vec<Row>) -> Vec<Row> {
    if !boosts.is_empty() {
        for row in rows.iter_mut().filter(|row| !row.no_learn) {
            row.boost = boosts.get(&(row.source.clone(), identity(row).to_string())).copied().unwrap_or(0.);
            row.score += row.boost;
        }
    }
    rows
}

fn identity(row: &Row) -> &str {
    &row.title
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
