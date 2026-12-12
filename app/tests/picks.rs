mod support;
use support::*;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY_MS: f64 = 24. * 60. * 60. * 1000.;

/// An extension with one row, `title`, scored `score` for any query, whose action does nothing.
fn fixed(title: &str, score: u32) -> String {
    format!(
        r#"return {{ search = function() return {{ {{ title = "{title}", score = {score}, run = function() end }} }} end }}"#
    )
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64
}

/// A launcher listing Alpha (60, from `alpha.lua`) and Beta (50, from `beta.lua`), with `learned` as
/// `learned.json` when given.
fn launcher(config: &str, learned: Option<serde_json::Value>) -> Launcher {
    let files: Vec<_> = learned.iter().map(|learned| ("learned.json", learned.to_string())).collect();
    launcher_with(config, &files)
}

/// `launcher`, with each (name, text) written to the data folder before the start.
fn launcher_with(config: &str, files: &[(&str, String)]) -> Launcher {
    let mut launcher = Launcher::builder()
        .config(config)
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            for (name, text) in files {
                std::fs::write(home.join(name), text).unwrap();
            }
        })
        .start();
    launcher.install("alpha.lua", &fixed("Alpha", 60));
    launcher.install("beta.lua", &fixed("Beta", 50));
    launcher
}

fn scores(launcher: &mut Launcher, query: &str) -> Vec<(String, f64)> {
    launcher.type_text(query);
    let rows = launcher.results(query).rows;
    rows.into_iter().map(|row| (row.title, (row.score * 100.).round() / 100.)).collect()
}

fn pick_beta(launcher: &mut Launcher, query: &str) {
    assert_eq!(scores(launcher, query)[1].0, "Beta");
    let after = launcher.snapshot().runs_finished;
    launcher.send("next");
    launcher.send("enter");
    launcher.ran(after);
}

fn beta_pick(at: f64, count: f64) -> serde_json::Value {
    serde_json::json!({ "term": { "beta.lua": { "Beta": { "count": count, "at": at } } } })
}

#[test]
fn a_picked_row_ranks_higher_for_its_query_and_less_for_a_prefix_of_it() {
    let mut launcher = launcher("{}", None);
    assert_eq!(scores(&mut launcher, "Term"), [("Alpha".into(), 60.), ("Beta".into(), 50.)]);
    pick_beta(&mut launcher, " Term ");
    assert_eq!(scores(&mut launcher, "term"), [("Beta".into(), 65.), ("Alpha".into(), 60.)]);
    assert_eq!(scores(&mut launcher, "te"), [("Alpha".into(), 60.), ("Beta".into(), 57.5)]);
    assert_eq!(scores(&mut launcher, "terms"), [("Alpha".into(), 60.), ("Beta".into(), 50.)]);
}

#[test]
fn a_pick_counts_half_after_ten_days_and_never_adds_more_than_20() {
    let learned = serde_json::json!({ "term": {
        "alpha.lua": { "Alpha": { "count": 1000, "at": now() } },
        "beta.lua": { "Beta": { "count": 1, "at": now() - 10. * DAY_MS } },
    } });
    let mut launcher = launcher("{}", Some(learned));
    assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 80.), ("Beta".into(), 57.5)]);
}

#[test]
fn a_learned_row_ranks_above_another_extension_s_row_with_the_same_score() {
    let mut launcher = launcher("{}", Some(beta_pick(now(), 1000.)));
    // Equal scores without a boost list in the order of the extensions' names.
    launcher.install("aaa.lua", &fixed("Tie", 70));
    let expected = [("Beta".into(), 70.), ("Tie".into(), 70.), ("Alpha".into(), 60.)];
    assert_eq!(scores(&mut launcher, "term"), expected);
}

#[test]
fn with_learn_picks_off_picks_are_neither_used_nor_recorded() {
    let seeded = beta_pick(now(), 1.);
    let mut launcher = launcher(r#"{ "learn_picks": false }"#, Some(seeded.clone()));
    assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 60.), ("Beta".into(), 50.)]);
    pick_beta(&mut launcher, "term");
    let learned = std::fs::read(launcher.home.join("learned.json")).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&learned).unwrap(), seeded);
    launcher.write_config(r#"{ "learn_picks": true }"#);
    assert_eq!(scores(&mut launcher, "Term"), [("Beta".into(), 65.), ("Alpha".into(), 60.)]);
}

#[test]
fn picks_are_kept_in_the_data_folder_for_the_next_start() {
    let learned = {
        let mut launcher = launcher("{}", None);
        pick_beta(&mut launcher, "term");
        pick_beta(&mut launcher, "other");
        let file = launcher.home.join("learned.json");
        wait_until("both picks on disk", || std::fs::read_to_string(&file).is_ok_and(|s| s.contains("other")));
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(file).unwrap()).unwrap()
    };
    assert_eq!(learned["term"]["beta.lua"]["Beta"]["count"], 1.);
    let mut launcher = launcher("{}", Some(learned));
    assert_eq!(scores(&mut launcher, "term"), [("Beta".into(), 65.), ("Alpha".into(), 60.)]);
}

/// High (70), Mid (65) and Low (55, id 7), cut to the best two as the list would rank them.
const CUT: &str = r#"return { search = function(q, context) return luacast.best({
  { title = "High", score = 70, run = function() end },
  { title = "Mid", score = 65, run = function() end },
  { title = "Low", id = 7, score = 55, run = function() end },
}, 2, context.picks) end }"#;

#[test]
fn a_learned_row_below_an_extension_s_cut_is_kept_and_boosted_once() {
    let learned = serde_json::json!({ "term": { "cut.lua": { "7": { "count": 1000, "at": now() } } } });
    for (config, expected) in [
        ("{}", [("Low", 75.), ("High", 70.), ("Alpha", 60.), ("Beta", 50.)]),
        (r#"{ "learn_picks": false }"#, [("High", 70.), ("Mid", 65.), ("Alpha", 60.), ("Beta", 50.)]),
    ] {
        let mut launcher = launcher(config, Some(learned.clone()));
        launcher.install("cut.lua", CUT);
        assert_eq!(scores(&mut launcher, "term"), expected.map(|(title, score)| (title.into(), score)), "{config}");
    }
}

/// High (70), Mid (65) and Low (55, with `low` as its other fields), cut to the best two.
fn cut(low: &str) -> String {
    format!(
        r#"return {{ search = function(q, context) return luacast.best({{
  {{ title = "High", score = 70, run = function() end }},
  {{ title = "Mid", score = 65, run = function() end }},
  {{ title = "Low", score = 55, {low}, run = function() end }},
}}, 2, context.picks) end }}"#
    )
}

#[test]
fn a_row_whose_id_cannot_name_it_is_kept_by_its_title_in_the_cut() {
    let learned = serde_json::json!({ "term": { "cut.lua": { "Low": { "count": 1000, "at": now() } } } });
    for id in [r#"id = """#, "id = true", "id = {}"] {
        let mut launcher = launcher("{}", Some(learned.clone()));
        launcher.install("cut.lua", &cut(id));
        let expected = [("Low", 75.), ("High", 70.), ("Alpha", 60.), ("Beta", 50.)];
        assert_eq!(scores(&mut launcher, "term"), expected.map(|(title, score)| (title.into(), score)), "{id}");
    }
}

#[test]
fn a_row_with_learn_false_is_not_lifted_into_the_cut() {
    let learned = serde_json::json!({ "term": { "cut.lua": { "Low": { "count": 1000, "at": now() } } } });
    let mut launcher = launcher("{}", Some(learned));
    launcher.install("cut.lua", &cut("learn = false"));
    let expected = [("High", 70.), ("Mid", 65.), ("Alpha", 60.), ("Beta", 50.)];
    assert_eq!(scores(&mut launcher, "term"), expected.map(|(title, score)| (title.into(), score)));
}

/// A launcher with only `name` installed from `source`.
fn with(name: &str, source: &str) -> Launcher {
    let mut launcher = Launcher::start();
    launcher.install(name, source);
    launcher
}

fn rows(launcher: &mut Launcher, query: &str) -> Vec<(String, String, f64)> {
    launcher.type_text(query);
    let rows = launcher.results(query).rows;
    rows.into_iter().map(|row| (row.title, row.subtitle, (row.score * 100.).round() / 100.)).collect()
}

fn pick_second(launcher: &mut Launcher, query: &str) {
    rows(launcher, query);
    let after = launcher.snapshot().runs_finished;
    launcher.send("next");
    launcher.send("enter");
    launcher.ran(after);
}

#[test]
fn a_row_with_an_id_keeps_its_boost_when_its_title_changes() {
    let source = r#"return { search = function(q) return {
  { title = "Alpha", score = 60, run = function() end },
  { title = "Tab " .. q, id = "tab-1", score = 50, run = function() end },
} end }"#;
    let mut launcher = with("tabs.lua", source);
    pick_second(&mut launcher, "Term");
    let expected = [("Tab term".into(), "".into(), 65.), ("Alpha".into(), "".into(), 60.)];
    assert_eq!(rows(&mut launcher, "term"), expected);
}

#[test]
fn a_clipboard_row_has_no_id_and_takes_no_boost() {
    let query = "clip luacast clip seeded";
    let pick = serde_json::json!({ "count": 1000, "at": now() });
    let learned = serde_json::json!({ query: { "clipboard": { "luacast clip seeded": pick, "1700000000": pick } } });
    let mut launcher = Launcher::builder()
        .command(move |command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            std::fs::write(home.join("learned.json"), learned.to_string()).unwrap();
            std::fs::write(home.join("clipboard.json"), r#"[{"text":"luacast clip seeded","at":1700000000}]"#).unwrap();
        })
        .start();
    launcher.install_bundled("clipboard");
    launcher.type_text(query);
    let row = launcher.results(query).rows.into_iter().find(|row| row.source == "clipboard").unwrap();
    assert_eq!((row.title.as_str(), row.score, row.key), ("luacast clip seeded", 50., None));
}

#[test]
fn rows_with_one_title_and_different_ids_learn_separately() {
    let source = r#"return { search = function() return {
  { title = "Same", subtitle = "a", id = "a", score = 50, run = function() end },
  { title = "Same", subtitle = "b", id = 2, score = 40, run = function() end },
} end }"#;
    let mut launcher = with("same.lua", source);
    pick_second(&mut launcher, "Term");
    let expected = [("Same".into(), "b".into(), 55.), ("Same".into(), "a".into(), 50.)];
    assert_eq!(rows(&mut launcher, "term"), expected);
    let file = launcher.home.join("learned.json");
    wait_until("the pick on disk", || std::fs::read_to_string(&file).is_ok_and(|s| s.contains("term")));
    let learned: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(learned["term"]["same.lua"]["2"]["count"], 1.);
}

#[test]
fn the_emoji_row_names_itself_by_its_character() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("emoji");
    launcher.type_text("emoji rocket");
    let rocket = launcher.results("emoji rocket").rows.into_iter().next().unwrap();
    assert_eq!((rocket.title.as_str(), rocket.key.as_deref()), ("🚀 rocket", Some("🚀")));
}

fn learned(launcher: &Launcher) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(launcher.home.join("learned.json")).unwrap()).unwrap()
}

/// Picks Beta for "other" and waits for that pick to reach the disk, so any write before it has too.
fn pick_beta_and_save(launcher: &mut Launcher) -> serde_json::Value {
    pick_beta(launcher, "other");
    let file = launcher.home.join("learned.json");
    wait_until("the pick on disk", || std::fs::read_to_string(&file).is_ok_and(|s| s.contains("other")));
    learned(launcher)
}

#[test]
fn a_row_with_learn_false_is_neither_recorded_nor_boosted() {
    let seeded = serde_json::json!({ "count": 1000., "at": now() });
    let mut launcher = launcher("{}", Some(serde_json::json!({ "term": { "gamma.lua": { "Gamma": seeded } } })));
    launcher.install(
        "gamma.lua",
        r#"return { search = function() return { { title = "Gamma", score = 40, learn = false, run = function() end } } end }"#,
    );
    assert_eq!(scores(&mut launcher, "term")[2], ("Gamma".into(), 40.));
    let after = launcher.snapshot().runs_finished;
    launcher.send("next");
    launcher.send("next");
    launcher.send("enter");
    launcher.ran(after);
    assert_eq!(pick_beta_and_save(&mut launcher)["term"]["gamma.lua"]["Gamma"], seeded);
}

#[test]
fn running_a_typed_address_learns_nothing() {
    let mut launcher = launcher("{}", None);
    let after = launcher.snapshot().status_events;
    std::os::unix::fs::symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/extensions/browser"),
        launcher.extensions().join("browser"),
    )
    .unwrap();
    launcher.status("Loaded browser", after);
    let url = "https://example.com/reset?token=abc123";
    assert_eq!(scores(&mut launcher, url)[0].0, "Open in Browser");
    launcher.send("enter");
    assert_eq!(launcher.opened(), [url]);
    assert!(!pick_beta_and_save(&mut launcher).to_string().contains("token"));
}

#[test]
fn a_start_keeps_picks_unused_for_40_days_and_the_next_pick_deletes_them() {
    let pick = |days: f64| serde_json::json!({ "beta.lua": { "Beta": { "count": 1, "at": now() - days * DAY_MS } } });
    let seeded = serde_json::json!({ "term": pick(41.), "stale": pick(100.) });
    let mut launcher = launcher("{}", Some(seeded.clone()));
    assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 60.), ("Beta".into(), 50.87)]);
    let file = launcher.home.join("learned.json");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), seeded.to_string());
    let learned = pick_beta_and_save(&mut launcher);
    assert_eq!(learned.as_object().unwrap().keys().collect::<Vec<_>>(), ["other"]);
}

#[test]
fn a_pick_from_the_future_is_saved_as_numbers_and_kept_across_a_restart() {
    let seeded = serde_json::json!({ "term": {
        "alpha.lua": { "Alpha": { "count": 1, "at": now() } },
        "beta.lua": { "Beta": { "count": 1, "at": 1e300 } },
    } });
    let saved = {
        let mut launcher = launcher("{}", Some(seeded));
        pick_beta(&mut launcher, "term");
        wait_until("the pick on disk", || learned(&launcher)["term"]["beta.lua"]["Beta"]["count"] == 2.);
        let text = std::fs::read_to_string(launcher.home.join("learned.json")).unwrap();
        assert!(!text.contains("null"), "{text}");
        learned(&launcher)
    };
    let mut launcher = launcher("{}", Some(saved));
    assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 75.), ("Beta".into(), 70.)]);
}

#[test]
fn a_zero_count_from_the_future_adds_nothing() {
    let mut launcher = launcher("{}", Some(beta_pick(1e300, 0.)));
    assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 60.), ("Beta".into(), 50.)]);
}

#[test]
fn a_pick_that_is_not_a_number_is_dropped_at_the_next_pick_and_the_rest_kept() {
    let seeded = serde_json::json!({
        "term": { "beta.lua": { "Beta": { "count": null, "at": now() } } },
        "other": { "beta.lua": { "Beta": { "count": 1., "at": now() } } },
    });
    let mut launcher = launcher("{}", Some(seeded.clone()));
    assert_eq!(scores(&mut launcher, "other"), [("Beta".into(), 65.), ("Alpha".into(), 60.)]);
    assert_eq!(learned(&launcher), seeded);
    pick_beta(&mut launcher, "new");
    let file = launcher.home.join("learned.json");
    wait_until("the bad pick gone", || std::fs::read_to_string(&file).is_ok_and(|s| !s.contains("null")));
    let learned = learned(&launcher);
    assert_eq!(learned.as_object().unwrap().keys().collect::<Vec<_>>(), ["new", "other"]);
    assert_eq!(learned["other"], seeded["other"]);
}

#[test]
fn a_learned_file_that_does_not_parse_is_moved_aside_and_not_overwritten() {
    let out_of_range = r#"{"term":{"beta.lua":{"Beta":{"count":1e400,"at":0}}}}"#;
    let null_query = format!(r#"{{"term":{{"beta.lua":{{"Beta":{{"count":1000,"at":{}}}}}}},"x":null}}"#, now());
    for (bad, older) in [(out_of_range, Some(r#"{"older":1}"#)), (null_query.as_str(), None)] {
        let mut files = vec![("learned.json", bad.to_string())];
        files.extend(older.map(|older| ("learned.json.bad", older.to_string())));
        let mut launcher = launcher_with("{}", &files);
        let moved = launcher.home.join("learned.json.bad");
        assert_eq!(scores(&mut launcher, "term"), [("Alpha".into(), 60.), ("Beta".into(), 50.)]);
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), bad);
        let learned = pick_beta_and_save(&mut launcher);
        assert_eq!(learned.as_object().unwrap().keys().collect::<Vec<_>>(), ["other"]);
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), bad);
    }
}

#[test]
fn a_learned_boost_does_not_lift_a_plain_row_above_a_bare_keyword_s_own_rows() {
    let mut launcher = launcher("{}", Some(beta_pick(now(), 1000.)));
    let own = r#"return { keyword = "term", search = function() return { { title = "Own", score = 10, run = function() end } } end }"#;
    launcher.install("own.lua", own);
    let expected = [("Own".into(), 10.), ("Beta".into(), 70.), ("Alpha".into(), 60.)];
    assert_eq!(scores(&mut launcher, "term"), expected);
}

#[test]
fn a_keyword_typed_alone_keeps_its_extension_s_own_order_after_a_pick_under_the_keyword() {
    let learned = serde_json::json!({ "kw second": { "kw.lua": { "Second": { "count": 5, "at": now() } } } });
    let mut launcher = launcher("{}", Some(learned));
    launcher.install(
        "kw.lua",
        r#"return {
            keywords = { "kw" },
            search = function()
                return { { title = "First", score = 60, run = function() end }, { title = "Second", score = 50, run = function() end } }
            end,
        }"#,
    );
    assert_eq!(scores(&mut launcher, "kw second")[0].0, "Second");
    assert_eq!(scores(&mut launcher, "kw")[..2], [("First".into(), 60.), ("Second".into(), 50.)]);
}
