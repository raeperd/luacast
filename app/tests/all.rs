// The launcher as a user gets it: every extension in app/extensions loaded at once.
mod support;
use support::*;

use std::time::{Duration, Instant};

#[test]
fn every_bundled_extension_loads_without_an_error() {
    let mut launcher = Launcher::builder().every_bundled().start();
    // The status line keeps only the last message, so each extension is loaded once more, as a
    // user extension of the same name, where a load error would show.
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/extensions")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if !name.starts_with('.') {
            launcher.install_bundled(&name);
        }
    }
}

#[test]
fn an_app_name_lists_the_app_above_every_extension_row() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for app in ["Calculator", "Calendar", "Activity Monitor"] {
        launcher.type_text(app);
        let snapshot = launcher.results(app);
        assert_eq!((snapshot.rows[0].source.as_str(), snapshot.rows[0].title.as_str()), ("apps", app), "{snapshot:?}");
    }
}

#[test]
fn direct_answers_come_first() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for (query, source, title) in [("2+2", "calculator", "4"), ("github.com", "browser", "Open in Browser")] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert_eq!(
            (snapshot.rows[0].source.as_str(), snapshot.rows[0].title.as_str()),
            (source, title),
            "{snapshot:?}"
        );
    }
}

#[test]
fn settings_and_system_rows_are_listed() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for (query, source, title) in [("blue", "settings", "Bluetooth"), ("lock", "system", "Lock Screen")] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert!(snapshot.rows.iter().any(|row| row.source == source && row.title == title), "{query}: {snapshot:?}");
    }
}

#[test]
fn a_keyword_lists_only_its_extension_rows() {
    let mut launcher = Launcher::builder().every_bundled().start();
    let _clipboard = SavedClipboard::save();
    set_clipboard("all.rs clipboard entry");
    // The recorder saves a copy to clipboard.json within a moment.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(launcher.home.join("clipboard.json"))
        .unwrap_or_default()
        .contains("all.rs clipboard entry")
    {
        assert!(Instant::now() < deadline, "the copy was not recorded");
        std::thread::sleep(Duration::from_millis(50));
    }
    for (query, source) in [("emoji rocket", "emoji"), ("clip", "clipboard")] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert!(!snapshot.rows.is_empty(), "{query}: no rows");
        assert!(snapshot.rows.iter().all(|row| row.source == source), "{query}: {snapshot:?}");
    }
}

#[test]
fn a_bundle_identifier_is_not_taken_for_a_web_address() {
    let mut launcher = Launcher::builder().every_bundled().start();
    launcher.type_text("apple.Calculator");
    let snapshot = launcher.results("apple.Calculator");
    assert_eq!(
        (snapshot.rows[0].source.as_str(), snapshot.rows[0].title.as_str()),
        ("apps", "Calculator"),
        "{snapshot:?}"
    );
    assert!(snapshot.rows.iter().all(|row| row.source != "browser"), "{snapshot:?}");
}

#[test]
fn the_next_search_clears_an_error_from_the_last_one() {
    let mut launcher = Launcher::builder().every_bundled().start();
    launcher.install(
        "broken.lua",
        r#"return { search = function(q) if q == "boom" then error("bad search") end return {} end }"#,
    );
    launcher.type_text("boom");
    launcher.wait_for("the error", |s| s.status.starts_with("Error in broken.lua: "));
    launcher.type_text("calc");
    assert_eq!(launcher.results("calc").status, "Ready");
}

#[test]
fn an_ordinary_search_finishes_within_a_second() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for query in ["cal", "not", "saf"] {
        let started = Instant::now();
        launcher.type_text(query);
        launcher.results(query);
        assert!(started.elapsed() < Duration::from_secs(1), "{query} took {:?}", started.elapsed());
    }
}

#[test]
fn extension_rows_draw_their_extension_icon() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for query in ["2+2", "github.com", "blue", "lock", "emoji rocket"] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert!(snapshot.rows.iter().any(|row| row.source != "apps"), "{query}: {snapshot:?}");
        for row in snapshot.rows.iter().filter(|row| row.source != "apps") {
            let icon = row.icon.as_deref().unwrap_or_default();
            assert!(icon.ends_with(&format!("/{}/icon.svg", row.source)), "{query}: {row:?}");
        }
    }
}

#[test]
fn a_run_hotkey_performs_a_bundled_command_without_showing_the_launcher() {
    let mut launcher = Launcher::builder()
        .every_bundled()
        .config(r#"{ "hotkeys": { "ctrl+alt+shift+f12": { "run": "luacast settings" } } }"#)
        .start();
    launcher.send("hotkey ctrl+alt+shift+f12");
    assert_eq!(launcher.opened(), ["-t", launcher.home.join("config.json").to_str().unwrap()]);
    assert!(!launcher.snapshot().visible);
}
