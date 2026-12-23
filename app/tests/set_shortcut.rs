// Setting an extension's shortcut in the launcher, from its command row's ⌘K menu.

mod support;

use support::*;

fn with_row(config: &str) -> Launcher {
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("clipboard");
    launcher.send("toggle");
    launcher.type_text("clipboard history");
    launcher.listed("Clipboard History");
    launcher
}

fn row(snapshot: &Snapshot) -> &Row {
    snapshot.rows.iter().find(|r| r.title == "Clipboard History").expect("the command row")
}

fn record(launcher: &mut Launcher) {
    launcher.send("action 1");
    let snapshot = launcher.wait_for("the prompt", |s| s.recording.is_some());
    assert_eq!(snapshot.recording.unwrap(), "Press the keys to open Clipboard History");
}

fn saved(launcher: &Launcher) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap()
}

#[test]
fn the_keys_pressed_are_saved_and_open_the_extension_at_once() {
    let mut launcher = with_row(r#"{ "theme": "light", "hotkeys": { "ctrl+alt+shift+7": "zq " } }"#);
    assert_eq!(row(&launcher.snapshot()).actions, ["Set Shortcut…"]);
    record(&mut launcher);
    launcher.send("key ctrl+alt+shift+9");
    let snapshot =
        launcher.wait_for("the row's new keys", |s| !s.searching && s.rows.iter().any(|r| r.shortcut.is_some()));
    assert_eq!(snapshot.hotkeys, ["ctrl+alt+shift+7", "ctrl+alt+shift+9"]);
    assert!(snapshot.recording.is_none() && snapshot.bar.ends_with("opens Clipboard History"), "{snapshot:?}");
    assert_eq!(row(&snapshot).shortcut.as_deref(), Some("ctrl+alt+shift+9"));
    assert_eq!(row(&snapshot).actions, ["Change Shortcut…", "Remove Shortcut"]);
    let expected = serde_json::json!({
        "theme": "light",
        "hotkeys": { "ctrl+alt+shift+7": "zq ", "ctrl+alt+shift+9": { "open": "clipboard" } },
    });
    assert_eq!(saved(&launcher), expected);
    launcher.send("toggle");
    launcher.send("hotkey ctrl+alt+shift+9");
    launcher.wait_for("the history view", |s| s.visible && s.view.is_some());
}

#[test]
fn a_changed_shortcut_replaces_the_old_one_and_a_removed_one_goes() {
    let mut launcher = with_row(r#"{ "hotkeys": { "ctrl+alt+shift+9": { "open": "clipboard" } } }"#);
    record(&mut launcher);
    launcher.send("key ctrl+alt+shift+8");
    launcher.wait_for("the new keys alone", |s| {
        s.hotkeys == ["ctrl+alt+shift+8"] && !s.searching && s.rows.iter().any(|r| r.shortcut.is_some())
    });
    launcher.send("action 2");
    let snapshot = launcher.wait_for("the shortcut to go", |s| s.hotkeys.is_empty() && !s.searching);
    assert_eq!(row(&snapshot).actions, ["Set Shortcut…"]);
    assert_eq!(saved(&launcher)["hotkeys"], serde_json::json!({}));
}

#[test]
#[ignore = "needs the desktop"]
fn keys_in_use_are_refused_and_escape_keeps_the_old_shortcuts() {
    let holder = r#"{ "hotkeys": { "ctrl+alt+shift+6": "held" } }"#;
    let mut holder = Launcher::builder().config(holder).start();
    holder.wait_for("the held keys", |s| s.hotkeys == ["ctrl+alt+shift+6"]);
    let config = r#"{ "hotkey": "ctrl+alt+shift+space", "hotkeys": { "ctrl+alt+shift+9": { "open": "clipboard" } } }"#;
    let mut launcher = with_row(config);
    record(&mut launcher);
    for (keys, why) in [
        ("shift+ctrl+option+space", "luacast already uses it. Press other keys"),
        ("ctrl+alt+shift+6", "another app already uses it. Free it there, or press other keys"),
    ] {
        launcher.send(&format!("key {keys}"));
        let prompt = launcher.snapshot().recording.unwrap();
        assert!(prompt.ends_with(why), "{keys}: {prompt}");
    }
    launcher.send("key escape");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && snapshot.recording.is_none(), "{snapshot:?}");
    assert_eq!(snapshot.hotkeys, ["ctrl+alt+shift+9"]);
    assert_eq!(snapshot.hotkey.as_deref(), Some("ctrl+alt+shift+space"));
    assert_eq!(saved(&launcher), serde_json::from_str::<serde_json::Value>(config).unwrap());
}

#[test]
fn keys_that_would_type_are_not_recorded() {
    let mut launcher = with_row("{}");
    record(&mut launcher);
    launcher.send("key shift+v");
    launcher.send("key enter");
    let snapshot = launcher.snapshot();
    assert!(snapshot.recording.is_some() && snapshot.hotkeys.is_empty(), "{snapshot:?}");
}
