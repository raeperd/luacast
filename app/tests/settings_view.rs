// The luacast Settings view: the second step of the first launch, and a command after it.

mod support;

use support::*;

fn opened(config: &str) -> Launcher {
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("app");
    launcher.install_bundled("clipboard");
    launcher.send("toggle");
    launcher.type_text("luacast settings");
    launcher.listed("luacast Settings");
    launcher.send("enter");
    launcher.wait_for("the settings", |s| s.view.is_some() && !s.searching && s.rows.len() > 5);
    launcher
}

fn row<'a>(snapshot: &'a Snapshot, title: &str) -> &'a Row {
    snapshot.rows.iter().find(|r| r.title == title).unwrap_or_else(|| panic!("no {title}: {snapshot:?}"))
}

fn select(launcher: &mut Launcher, title: &str) {
    let at = launcher.snapshot().rows.iter().position(|r| r.title == title).expect(title);
    for _ in 0..at {
        launcher.send("next");
    }
    assert_eq!(launcher.snapshot().selected, at);
}

#[test]
fn the_first_launch_goes_on_to_the_settings_once_the_shortcut_is_tried() {
    let first_run = |app: &mut std::process::Command| _ = app.env("LUACAST_FIRST_RUN", "1");
    let mut launcher = Launcher::builder().command(first_run).start();
    launcher.install_bundled("app");
    launcher.wait_for("the page", |s| s.recording.is_some());
    launcher.send("key ctrl+alt+shift+8");
    launcher.wait_for("the try", |s| s.trying.is_some());
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the settings", |s| s.view.is_some() && !s.searching && !s.rows.is_empty());
    assert_eq!(row(&snapshot, "luacast").shortcut.as_deref(), Some("ctrl+alt+shift+8"));
    launcher.send("key escape");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && snapshot.view.is_none() && !snapshot.expanded, "{snapshot:?}");
}

#[test]
fn enter_moves_a_setting_to_its_next_value_and_stays_on_its_row() {
    let mut launcher = opened(r#"{ "theme": "light" }"#);
    assert!(row(&launcher.snapshot(), "Theme").subtitle.starts_with("Light · "));
    select(&mut launcher, "Theme");
    for (primary, value) in [("Switch to System", "System"), ("Switch to Dark", "Dark")] {
        assert_eq!(launcher.snapshot().enter_hint.as_deref(), Some(primary));
        launcher.send("enter");
        let snapshot = launcher.wait_for(value, |s| {
            !s.searching && s.rows.iter().any(|r| r.title == "Theme" && r.subtitle.starts_with(value))
        });
        assert_eq!(snapshot.rows[snapshot.selected].title, "Theme");
        assert_eq!(snapshot.config["theme"], value.to_lowercase());
    }
}

#[test]
fn an_extensions_shortcut_is_set_from_its_row() {
    let mut launcher = opened("{}");
    assert_eq!(row(&launcher.snapshot(), "Clipboard History").subtitle, "No shortcut");
    select(&mut launcher, "Clipboard History");
    launcher.send("enter");
    launcher.wait_for("the page", |s| s.recording.as_deref() == Some("Press the keys to open Clipboard History"));
    launcher.send("key ctrl+alt+shift+9");
    let snapshot = launcher.wait_for("the row's keys", |s| {
        s.view.is_some() && !s.searching && s.rows.iter().any(|r| r.shortcut.as_deref() == Some("ctrl+alt+shift+9"))
    });
    assert_eq!(snapshot.rows[snapshot.selected].title, "Clipboard History");
    assert_eq!(snapshot.hotkeys, ["ctrl+alt+shift+9"]);
}
