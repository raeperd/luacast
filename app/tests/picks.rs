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
    let mut launcher = Launcher::builder()
        .config(config)
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            if let Some(learned) = learned {
                std::fs::write(home.join("learned.json"), learned.to_string()).unwrap();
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
    let source = r#"local n = 0
return { search = function()
  n = n + 1
  return {
    { title = "Alpha", score = 60, run = function() end },
    { title = "Tab " .. n, id = "tab-1", score = 50, run = function() end },
  }
end }"#;
    let mut launcher = with("tabs.lua", source);
    let before = rows(&mut launcher, "te")[1].0.clone();
    pick_second(&mut launcher, "Term");
    let after = rows(&mut launcher, "term");
    assert_ne!(after[0].0, before);
    assert!(after[0].0.starts_with("Tab "));
    assert_eq!((after[0].2, after[1].2), (65., 60.));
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
fn the_emoji_extension_learns_a_pick_by_its_character() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = Launcher::start();
    launcher.install_bundled("emoji");
    let window = TestWindow::open("picks-emoji");
    if !launcher.snapshot().visible {
        launcher.send("toggle");
    }
    launcher.type_text("emoji rocket");
    assert_eq!(launcher.results("emoji rocket").titles().first(), Some(&"🚀 rocket"));
    launcher.send("enter");
    wait_until("the emoji to be pasted", || window.text() == "🚀");
    let file = launcher.home.join("learned.json");
    wait_until("the pick on disk", || std::fs::read_to_string(&file).is_ok_and(|s| s.contains("rocket")));
    let learned: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(learned["emoji rocket"]["emoji"]["🚀"]["count"], 1.);
}
