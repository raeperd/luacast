// The launcher's own shortcut: it has no default, so the first launch asks for it.

mod support;

use support::*;

const PROMPT: &str = "Press the keys to open luacast";

/// A launcher opened as the app is, not by the test harness, which starts it hidden.
fn opened(config: Option<&str>) -> Launcher {
    let first_run = |app: &mut std::process::Command| _ = app.env("LUACAST_FIRST_RUN", "1");
    let launch = Launcher::builder().command(first_run);
    if let Some(config) = config { launch.config(config) } else { launch }.start()
}

fn saved(launcher: &Launcher) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap()
}

#[test]
fn the_first_launch_asks_for_the_shortcut_and_sets_none_by_itself() {
    let mut launcher = opened(None);
    let snapshot = launcher.wait_for("the prompt", |s| s.visible && s.recording.is_some());
    assert_eq!(snapshot.recording.as_deref(), Some(PROMPT));
    assert_eq!(snapshot.hotkey, None);
    assert!(!launcher.home.join("config.json").exists());

    launcher.send("key ctrl+alt+shift+space");
    let snapshot = launcher.wait_for("the shortcut", |s| s.hotkey.is_some());
    assert_eq!(snapshot.hotkey.as_deref(), Some("ctrl+alt+shift+space"));
    assert!(snapshot.visible && snapshot.welcome && snapshot.recording.is_none(), "{snapshot:?}");
    assert_eq!(saved(&launcher), serde_json::json!({ "hotkey": "ctrl+alt+shift+space" }));
}

#[test]
#[ignore = "needs the desktop"]
fn the_page_lights_the_keys_held_and_keeps_refused_ones() {
    let mut launcher = opened(None);
    launcher.wait_for("the page", |s| s.recording.is_some() && s.expanded && s.active == Some(true));
    launcher.send("hold alt+shift");
    assert_eq!(launcher.snapshot().pressed.as_deref(), Some("⌥⇧"));
    launcher.send("hold ");
    assert_eq!(launcher.snapshot().pressed.as_deref(), Some(""));

    launcher.send("key shift+space");
    launcher.send("hold ");
    let snapshot = launcher.snapshot();
    assert_eq!(snapshot.pressed.as_deref(), Some("⇧Space"));
    assert_eq!(snapshot.recording.as_deref(), Some("⇧Space: a shortcut needs ⌘, ⌃ or ⌥. Press other keys"));
    launcher.send("hold alt");
    let snapshot = launcher.snapshot();
    assert_eq!((snapshot.pressed.as_deref(), snapshot.recording.as_deref()), (Some("⌥"), Some(PROMPT)));
}

#[test]
fn the_new_shortcut_is_tried_once_before_it_hides_the_launcher() {
    let mut launcher = opened(None);
    launcher.wait_for("the page", |s| s.recording.is_some());
    launcher.send("key ctrl+alt+shift+9");
    launcher.wait_for("the try", |s| s.trying.as_deref() == Some("⌃⌥⇧9") && s.expanded);
    launcher.send("key backspace");
    launcher.wait_for("the page again", |s| s.recording.is_some() && s.trying.is_none());
    launcher.send("key ctrl+alt+shift+8");
    launcher.wait_for("the other keys", |s| s.trying.as_deref() == Some("⌃⌥⇧8"));
    launcher.send("toggle");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && snapshot.trying.is_none() && !snapshot.expanded, "{snapshot:?}");
    launcher.send("toggle");
    assert!(!launcher.snapshot().visible);
    launcher.send("toggle");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && !snapshot.welcome && snapshot.trying.is_none(), "{snapshot:?}");
}

#[test]
fn escape_leaves_the_launcher_without_a_shortcut() {
    let mut launcher = opened(None);
    launcher.wait_for("the prompt", |s| s.recording.is_some());
    launcher.send("key escape");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && snapshot.recording.is_none() && snapshot.hotkey.is_none(), "{snapshot:?}");
    assert!(!snapshot.expanded, "{snapshot:?}");
}

#[test]
fn a_launch_with_a_shortcut_in_the_config_stays_hidden() {
    let mut launcher = opened(Some(r#"{ "hotkey": "ctrl+alt+shift+space" }"#));
    let snapshot = launcher.wait_for("the hotkey", |s| s.hotkey.is_some());
    assert!(!snapshot.visible && snapshot.recording.is_none(), "{snapshot:?}");
}

#[test]
fn a_command_changes_the_shortcut_and_refuses_an_extensions() {
    let config = r#"{ "hotkey": "ctrl+alt+shift+space", "hotkeys": { "ctrl+alt+shift+9": { "open": "clipboard" } } }"#;
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("app");
    launcher.send("toggle");
    launcher.type_text("luacast shortcut");
    launcher.listed("Set luacast Shortcut…");
    launcher.send("enter");
    launcher.wait_for("the prompt", |s| s.recording.as_deref() == Some(PROMPT));
    launcher.send("key ctrl+alt+shift+9");
    let refused = launcher.snapshot().recording.unwrap();
    assert!(refused.ends_with("luacast already uses it. Press other keys"), "{refused}");
    launcher.send("key ctrl+alt+shift+8");
    let snapshot = launcher.wait_for("the new keys", |s| s.hotkey.as_deref() == Some("ctrl+alt+shift+8"));
    assert_eq!(snapshot.hotkeys, ["ctrl+alt+shift+9"]);
    assert!(snapshot.bar.ends_with("opens luacast"), "{snapshot:?}");
    assert_eq!(saved(&launcher)["hotkey"], "ctrl+alt+shift+8");
}
