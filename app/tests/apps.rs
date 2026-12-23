mod support;
use support::*;

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[test]
fn the_default_scopes_find_finder_core_services_apps_and_safari_once() {
    let mut launcher = Launcher::builder().command(|command| _ = command.env_remove("LUACAST_APP_DIRS")).start();
    for (query, path) in [
        ("Finder", "/System/Library/CoreServices/Finder.app"),
        ("Keychain Access", "/System/Library/CoreServices/Applications/Keychain Access.app"),
    ] {
        launcher.type_text(query);
        // A row shows its icon, the app's path, only once loaded, and right after launch that waits behind
        // every app's preloaded icon.
        launcher.wait_for(&format!("{query} at {path}"), |s| {
            s.query == query && s.rows.iter().any(|row| row.title == query && row.icon.as_deref() == Some(path))
        });
    }
    launcher.type_text("Safari");
    let safari: Vec<String> = launcher
        .wait_for("every Safari row's icon", |s| {
            s.query == "Safari"
                && !s.searching
                && s.rows.iter().filter(|r| r.title == "Safari").all(|r| r.icon.is_some())
        })
        .rows
        .into_iter()
        .filter(|row| row.title == "Safari")
        .filter_map(|row| row.icon)
        .collect();
    assert_eq!(safari, ["/Applications/Safari.app"]);
}

#[test]
fn an_app_picked_for_a_text_ranks_higher_for_the_start_of_that_text_only() {
    // Calendar was opened three times from other searches.
    let mut launcher = Launcher::builder()
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            let calendar = home.join("apps/Calendar.app");
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64;
            let seeded = serde_json::json!({ calendar.display().to_string(): { "count": 3, "at": now } });
            std::fs::write(home.join("usage.json"), serde_json::to_vec(&seeded).unwrap()).unwrap();
        })
        .start();
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calendar", "Calculator"]);
    launcher.send("next");
    open_selected(&mut launcher, "Calculator");
    let calculator = launcher.home.join("apps/Calculator.app").display().to_string();
    wait_until("the pick to be saved", || learned(&launcher)["cal"]["apps"][&calculator]["count"] == 1.);

    for query in ["c", "ca", "cal"] {
        launcher.type_text(query);
        assert_eq!(launcher.results(query).titles()[..2], ["Calculator", "Calendar"], "{query}");
    }
    launcher.type_text("a");
    assert_eq!(launcher.results("a").titles(), ["Activity Monitor", "Calendar", "Calculator"]);
}

#[test]
fn opening_from_an_empty_search_teaches_no_text() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app"]).start();
    launcher.type_text("x");
    launcher.results("x");
    launcher.type_text("");
    assert_eq!(launcher.results("").titles(), ["Calculator"]);
    launcher.send("key down");
    open_selected(&mut launcher, "Calculator");
    let usage = launcher.home.join("usage.json");
    launcher.wait_for("the open to be counted", |_| {
        let usage =
            std::fs::read(&usage).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        usage.is_some_and(|usage| usage.as_object().unwrap().values().any(|used| used["count"].as_f64().unwrap() > 1.5))
    });
    assert_eq!(learned(&launcher), serde_json::Value::Null);
}

/// `learned.json`, or null when it is missing or unreadable.
fn learned(launcher: &Launcher) -> serde_json::Value {
    let read = std::fs::read(launcher.home.join("learned.json")).ok();
    read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// A launcher started with these files in its data folder; `{calculator}` and `{calendar}` stand for
/// the apps' paths.
fn with_files(files: &[(&str, &str)]) -> Launcher {
    Launcher::builder()
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
            for (name, text) in files {
                let text = text
                    .replace("{calculator}", &home.join("apps/Calculator.app").display().to_string())
                    .replace("{calendar}", &home.join("apps/Calendar.app").display().to_string())
                    .replace("{now}", &now.to_string());
                std::fs::write(home.join(name), text).unwrap();
            }
        })
        .start()
}

#[test]
fn picks_from_before_the_engine_learned_them_move_into_learned_json_once() {
    let mut launcher = with_files(&[("picks.json", r#"{ "cal": { "{calculator}": { "count": 2, "at": {now} } } }"#)]);
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calculator", "Calendar"]);
    let calculator = launcher.home.join("apps/Calculator.app").display().to_string();
    assert_eq!(learned(&launcher)["cal"]["apps"][&calculator]["count"], 2.);
    assert!(!launcher.home.join("picks.json").exists());
}

#[test]
fn a_migrated_pick_keeps_the_larger_count_of_the_two_files() {
    let launcher = with_files(&[
        (
            "learned.json",
            r#"{ "cal": { "apps": { "{calculator}": { "count": 5, "at": {now} }, "{calendar}": { "count": 1, "at": {now} } } } }"#,
        ),
        (
            "picks.json",
            r#"{ "cal": { "{calculator}": { "count": 2, "at": {now} }, "{calendar}": { "count": 3, "at": {now} } } }"#,
        ),
    ]);
    wait_until("picks.json to be migrated", || !launcher.home.join("picks.json").exists());
    let apps = &learned(&launcher)["cal"]["apps"];
    let path = |app: &str| launcher.home.join(format!("apps/{app}.app")).display().to_string();
    assert_eq!((&apps[path("Calculator")]["count"], &apps[path("Calendar")]["count"]), (&5.0.into(), &3.0.into()));
}

#[test]
fn a_migrated_pick_unused_for_40_days_moves_over_unchanged() {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() - 41 * 24 * 60 * 60 * 1000;
    let old = r#"{ "cal": { "{calculator}": { "count": 1, "at": AT } } }"#.replace("AT", &at.to_string());
    let launcher = with_files(&[("picks.json", &old)]);
    wait_until("picks.json to be migrated", || !launcher.home.join("picks.json").exists());
    let calculator = launcher.home.join("apps/Calculator.app").display().to_string();
    let pick = &learned(&launcher)["cal"]["apps"][&calculator];
    assert_eq!((&pick["count"], &pick["at"]), (&1.0.into(), &(at as f64).into()));
}

#[test]
fn an_unreadable_picks_json_is_left_in_place() {
    let mut launcher = with_files(&[("picks.json", "{ not json")]);
    launcher.type_text("cal");
    launcher.results("cal");
    assert_eq!(std::fs::read_to_string(launcher.home.join("picks.json")).unwrap(), "{ not json");
    assert_eq!(learned(&launcher), serde_json::Value::Null);
}

#[test]
fn with_learn_picks_off_an_open_counts_as_usage_only() {
    let mut launcher = Launcher::builder().config(r#"{ "learn_picks": false }"#).start();
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calendar", "Calculator"]);
    launcher.send("next");
    open_selected(&mut launcher, "Calculator");
    let usage = launcher.home.join("usage.json");
    wait_until("the open to be counted", || std::fs::read_to_string(&usage).is_ok_and(|u| u.contains("Calculator")));
    launcher.type_text("");
    launcher.results("");
    launcher.type_text("cal");
    let scores: Vec<f64> = launcher.results("cal").rows.iter().map(|row| row.score).collect();
    assert!((scores[0] - scores[1] - 6.).abs() < 0.01, "usage alone: {scores:?}");
    assert_eq!(learned(&launcher), serde_json::Value::Null);
}

#[test]
fn an_app_picked_for_a_text_is_kept_past_the_cut_for_the_start_of_that_text() {
    // Eight apps opened more often than Slack fill the cut for `s` ahead of it.
    let others = ["Sa", "Sb", "Sc", "Sd", "Se", "Sf", "Sg", "Sh"];
    let mut launcher = Launcher::builder()
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64;
            let mut usage = serde_json::Map::new();
            for name in others.iter().chain(&["Slack"]) {
                let bundle = home.join(format!("apps/{name}.app"));
                write_bundle(&bundle, &format!("com.example.{name}"), name, "1.0");
                if *name != "Slack" {
                    usage.insert(bundle.display().to_string(), serde_json::json!({ "count": 2, "at": now }));
                }
            }
            std::fs::write(home.join("usage.json"), serde_json::to_vec(&usage).unwrap()).unwrap();
        })
        .start();
    launcher.type_text("s");
    let rows = launcher.results("s").rows;
    assert_eq!(rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), others);
    let matched = rows[0].score - 12.;
    launcher.type_text("sla");
    assert_eq!(launcher.results("sla").titles(), ["Slack"]);
    open_selected(&mut launcher, "Slack");
    let slack = launcher.home.join("apps/Slack.app").display().to_string();
    wait_until("the pick to be saved", || learned(&launcher)["sla"]["apps"][&slack]["count"] == 1.);

    launcher.type_text("s");
    let rows = launcher.results("s").rows;
    assert_eq!((rows.len(), rows[0].title.as_str()), (8, "Slack"));
    assert!((rows[0].score - (matched + 6. + 7.5)).abs() < 0.01, "the match, one open and one boost: {rows:?}");
}

fn open_selected(launcher: &mut Launcher, app: &str) {
    launcher.send("enter");
    assert_eq!(launcher.opened(), [launcher.home.join(format!("apps/{app}.app")).display().to_string()]);
}

#[test]
fn an_app_matches_its_bundle_identifier_plist_names_and_hangul_initials() {
    let mut launcher = Launcher::start();
    let kakao = launcher.home.join("apps/카카오톡.app");
    write_bundle(&kakao, "com.kakao.KakaoTalkMac", "KakaoTalk", "1.0");
    for (query, app) in [
        ("com.apple.calculator", "Calculator"),
        ("apple.calc", "Calculator"),
        ("kakao.kakaotalk", "카카오톡"),
        ("KakaoTalk", "카카오톡"),
        ("ㅋㅋㅇㅌ", "카카오톡"),
    ] {
        launcher.type_text(query);
        assert_eq!(launcher.results(query).titles().first(), Some(&app), "{query}");
    }
    launcher.type_text("aplcalc");
    assert!(!launcher.results("aplcalc").titles().contains(&"Calculator"));

    // An update replaces the bundle, which changes its modification time.
    let staged = launcher.home.join("staged.app");
    write_bundle(&staged, "com.kakao.KakaoTalkMac", "Kakao Messenger", "1.0");
    std::fs::remove_dir_all(&kakao).unwrap();
    std::fs::rename(&staged, &kakao).unwrap();
    launcher.type_text("messenger");
    assert_eq!(launcher.results("messenger").titles(), ["카카오톡"]);
}

#[test]
fn an_app_matches_its_name_in_the_languages_the_user_types() {
    // The harness gives the app no languages, so the second launcher reads only the apps' own names.
    for found in [true, false] {
        let mut launcher = match found {
            true => Launcher::builder().command(|command| _ = command.env("LUACAST_LANGUAGES", "ko")).start(),
            false => Launcher::start(),
        };
        let hanji = launcher.home.join("apps/Hanji.app");
        write_bundle(&hanji, "com.example.hanji", "Hanji", "1.0");
        let strings = hanji.join("Contents/Resources/ko.lproj");
        std::fs::create_dir_all(&strings).unwrap();
        std::fs::write(strings.join("InfoPlist.strings"), "\"CFBundleDisplayName\" = \"한지 편집기\";\n").unwrap();
        for (query, app) in [("hanji", "Hanji"), ("calc", "Calculator")] {
            launcher.type_text(query);
            assert_eq!(launcher.results(query).titles().first(), Some(&app), "{query}");
        }
        for (query, app) in [("계산기", "Calculator"), ("ㄱㅅㄱ", "Calculator"), ("한지", "Hanji")] {
            launcher.type_text(query);
            let results = launcher.results(query);
            if found {
                assert_eq!(results.titles().first(), Some(&app), "{query}");
            } else {
                assert!(!results.titles().contains(&app), "{query}");
            }
        }
    }
}

#[test]
fn opening_an_app_keeps_its_localized_name_under_another_apps_own_name() {
    // Maps, whose Korean name is 지도, was opened twice.
    let mut launcher = Launcher::builder()
        .command(|command| {
            let home = Path::new(command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap());
            let maps = home.join("apps/Maps.app");
            std::os::unix::fs::symlink("/System/Applications/Maps.app", &maps).unwrap();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64;
            let seeded = serde_json::json!({ maps.display().to_string(): { "count": 2, "at": now } });
            std::fs::write(home.join("usage.json"), serde_json::to_vec(&seeded).unwrap()).unwrap();
            command.env("LUACAST_LANGUAGES", "ko");
        })
        .start();
    write_bundle(&launcher.home.join("apps/네이버 지도.app"), "com.example.navermap", "네이버 지도", "1.0");
    launcher.type_text("지도");
    assert_eq!(launcher.results("지도").titles(), ["네이버 지도", "Maps"]);
}

#[test]
fn a_localized_name_never_ranks_an_app_below_where_its_own_name_puts_it() {
    let mut launcher = Launcher::builder().command(|command| _ = command.env("LUACAST_LANGUAGES", "ko")).start();
    let paper = launcher.home.join("apps/Paper Hanji.app");
    write_bundle(&paper, "com.example.paperhanji", "Paper Hanji", "1.0");
    let strings = paper.join("Contents/Resources/ko.lproj");
    std::fs::create_dir_all(&strings).unwrap();
    std::fs::write(strings.join("InfoPlist.strings"), "\"CFBundleDisplayName\" = \"Hanji 편집기\";\n").unwrap();
    write_bundle(&launcher.home.join("apps/Old Hanjibox.app"), "com.example.oldhanjibox", "Old Hanjibox", "1.0");
    // Both own names have `hanji` at a word start; the shorter one ranks first, unless Paper Hanji's Korean name,
    // where `hanji` is a prefix, counts as the better match and takes the localized cap with it.
    launcher.type_text("hanji");
    assert_eq!(launcher.results("hanji").titles(), ["Paper Hanji", "Old Hanjibox"]);
}

fn write_bundle(bundle: &Path, id: &str, display_name: &str, version: &str) {
    std::fs::create_dir_all(bundle.join("Contents")).unwrap();
    let info = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleDisplayName</key><string>{display_name}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
    );
    std::fs::write(bundle.join("Contents/Info.plist"), info).unwrap();
}

#[test]
fn an_alias_finds_its_app_first_and_shows_in_the_subtitle() {
    let config = r#"{ "aliases": { "Calculator": "ca", "Activity Monitor": "calm" } }"#;
    let mut launcher = Launcher::builder().opened(&["Calendar.app"]).config(config).start();
    launcher.type_text("ca");
    let rows = launcher.results("ca").rows;
    assert_eq!(rows[0].title, "Calculator", "the whole alias beats Calendar's prefix and usage");
    assert_eq!(rows[0].subtitle, "ca");
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calendar", "Activity Monitor", "Calculator"]);
    launcher.type_text("clm");
    assert!(!launcher.results("clm").titles().contains(&"Activity Monitor"));
}

#[test]
fn hidden_apps_never_appear_and_app_dirs_add_scopes() {
    let config = r#"{ "hidden": ["Calendar"], "app_dirs": ["/System/Applications/Chess.app"] }"#;
    let mut launcher = Launcher::builder().opened(&["Calendar.app"]).config(config).start();
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calculator"]);
    launcher.type_text("");
    assert!(launcher.results("").titles().is_empty());
    launcher.type_text("chess");
    assert_eq!(launcher.results("chess").titles(), ["Chess"]);
}

#[test]
fn favorites_come_first_on_an_empty_search_in_their_order() {
    let config = r#"{ "favorites": ["Activity Monitor", "Calculator"] }"#;
    let mut launcher = Launcher::builder().opened(&["Calculator.app", "Calendar.app"]).config(config).start();
    launcher.type_text("x");
    launcher.results("x");
    launcher.type_text("");
    assert_eq!(launcher.results("").titles(), ["Activity Monitor", "Calculator", "Calendar"]);
}

#[test]
#[ignore = "needs the desktop"]
fn a_running_app_offers_quit_restart_and_force_quit_and_quit_ends_it() {
    let running = || Command::new("pgrep").args(["-x", "Calculator"]).output().unwrap().status.success();
    if running() {
        eprintln!("skipped: Calculator was already running, and this test quits only an app it started");
        return;
    }
    let mut launcher = Launcher::start();
    launcher.type_text("calcu");
    let always = ["Show in Finder", "Copy Path", "Copy Bundle Identifier", "Add to Favorites", "Hide from Search"];
    assert_eq!(launcher.results("calcu").rows[0].actions, always);

    Command::new("open").arg("/System/Applications/Calculator.app").status().unwrap();
    wait_until("Calculator to start", running);
    // The launcher learns of the new app on its next run loop turn, so search until it does.
    let while_running = [
        "Show in Finder",
        "Copy Path",
        "Copy Bundle Identifier",
        "Quit",
        "Restart",
        "Force Quit",
        "Add to Favorites",
        "Hide from Search",
    ];
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut actions = Vec::new();
    for query in ["calc", "calcu"].into_iter().cycle() {
        launcher.type_text(query);
        actions = launcher.results(query).rows.swap_remove(0).actions;
        if actions == while_running || Instant::now() > deadline {
            break;
        }
    }

    launcher.send("action 4");
    let deadline = Instant::now() + Duration::from_secs(5);
    while running() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    let quit = !running();
    if !quit {
        Command::new("pkill").args(["-x", "Calculator"]).status().unwrap();
    }
    assert_eq!(actions, while_running);
    assert!(quit, "Quit did not end Calculator");
    // A text the loop above never typed: typing the one it ended on searches nothing, and the rows
    // from before Quit stay.
    launcher.type_text("calculator");
    assert_eq!(launcher.results("calculator").rows[0].actions, always);
}

#[test]
fn favorites_are_added_moved_and_removed_from_the_action_menu() {
    let mut launcher = Launcher::builder().config(r#"{ "theme": "dark", "favorites": ["Activity Monitor"] }"#).start();
    for (action, favorites) in [
        ("Add to Favorites", ["Activity Monitor", "Calculator"].as_slice()),
        ("Move Favorite Up", &["Calculator", "Activity Monitor"]),
        ("Move Favorite Down", &["Activity Monitor", "Calculator"]),
        ("Remove from Favorites", &["Activity Monitor"]),
    ] {
        act_on(&mut launcher, "calcu", action);
        let config = wait_for_config(&launcher, |config| config["favorites"] == serde_json::json!(favorites));
        assert_eq!(config["theme"], "dark", "other fields stay");
        launcher.type_text("x");
        launcher.results("x");
        launcher.type_text("");
        assert_eq!(launcher.results("").titles(), favorites, "after {action}");
    }
}

#[test]
fn hide_from_search_removes_the_app_from_results() {
    let mut launcher = Launcher::builder().config("{}").start();
    act_on(&mut launcher, "calcu", "Hide from Search");
    wait_for_config(&launcher, |config| config["hidden"] == serde_json::json!(["Calculator"]));
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calendar"]);
}

#[test]
fn reset_ranking_forgets_the_app_and_its_picks_and_shows_only_after_learning() {
    let mut launcher = Launcher::start();
    launcher.type_text("calcu");
    let unlearned = launcher.results("calcu").rows[0].score;
    open_selected(&mut launcher, "Calculator");
    wait_until("the pick to be saved", || learned(&launcher)["calcu"]["apps"].is_object());
    launcher.type_text("");
    launcher.results("");
    act_on(&mut launcher, "calcu", "Reset Ranking");
    let usage = launcher.home.join("usage.json");
    launcher.wait_for("the usage to be reset", |_| std::fs::read_to_string(&usage).is_ok_and(|u| u == "{}"));
    wait_until("the pick to be forgotten", || learned(&launcher) == serde_json::json!({}));
    launcher.type_text("");
    assert!(launcher.results("").titles().is_empty());
    launcher.type_text("calcu");
    let calculator = launcher.results("calcu").rows.swap_remove(0);
    assert!(!calculator.actions.contains(&"Reset Ranking".to_string()));
    assert_eq!(calculator.score, unlearned);
}

/// Searches `query` and runs the named action on the first row through `action <n>`.
fn act_on(launcher: &mut Launcher, query: &str, action: &str) {
    launcher.type_text(query);
    let actions = launcher.results(query).rows.swap_remove(0).actions;
    let at = actions.iter().position(|title| title == action).unwrap_or_else(|| panic!("no {action}: {actions:?}"));
    launcher.send(&format!("action {}", at + 1));
}

fn wait_for_config(launcher: &Launcher, check: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
    let file = launcher.home.join("config.json");
    let read = || std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    wait_until("the config", || read().is_some_and(|config| check(&config)));
    read().unwrap()
}

#[test]
fn an_app_added_in_the_last_minutes_is_suggested_on_an_empty_search() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app"]).start();
    write_bundle(&launcher.home.join("apps/Fresh.app"), "com.example.fresh", "Fresh", "1.0");
    launcher.type_text("x");
    launcher.results("x");
    launcher.type_text("");
    assert_eq!(launcher.results("").titles(), ["Fresh", "Calculator"]);
}

#[test]
fn two_copies_with_the_same_name_are_both_listed_with_their_versions_and_paths() {
    let mut launcher = Launcher::start();
    let apps = launcher.home.join("apps");
    write_bundle(&apps.join("Twin.app"), "com.example.twin", "Twin", "1.0");
    write_bundle(&apps.join("Old/Twin.app"), "com.example.twin", "Twin", "0.9");
    launcher.type_text("twin");
    let mut subtitles: Vec<String> = launcher.results("twin").rows.into_iter().map(|row| row.subtitle).collect();
    subtitles.sort();
    assert_eq!(
        subtitles,
        [
            format!("0.9 · {}", apps.join("Old/Twin.app").display()),
            format!("1.0 · {}", apps.join("Twin.app").display())
        ]
    );
    launcher.type_text("calcu");
    assert_eq!(launcher.results("calcu").rows[0].subtitle, "", "a single copy is its name alone, without its path");
}

#[test]
fn every_apps_icon_loads_at_launch_so_the_first_search_shows_it() {
    // Books names its icon in an asset catalog, the kind seen staying blank longest.
    let books = "/System/Applications/Books.app";
    let mut launcher = Launcher::builder().command(|command| _ = command.env("LUACAST_APP_DIRS", books)).start();
    launcher.wait_for("Books' icon to load before any search", |s| s.icons_loaded == 1);
    launcher.type_text("Books");
    let first = launcher.wait_for("the first rows for Books", |s| !s.rows.is_empty());
    assert_eq!(first.rows[0].icon.as_deref(), Some(books), "{first:?}");
}
