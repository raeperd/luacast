// The launcher's own shortcut: it has no default, so the first launch asks for it.

mod support;

use support::*;

const PROMPT: &str = "Press the keys to open luacast, with ⌘, ⌃ or ⌥";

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
    // The launcher names the new keys until it hides.
    assert!(snapshot.visible && snapshot.welcome && snapshot.recording.is_none(), "{snapshot:?}");
    assert_eq!(saved(&launcher), serde_json::json!({ "hotkey": "ctrl+alt+shift+space" }));
    launcher.send("toggle");
    launcher.send("toggle");
    launcher.wait_for("the launcher without the welcome", |s| s.visible && !s.welcome);
}

#[test]
fn escape_leaves_the_launcher_without_a_shortcut() {
    let mut launcher = opened(None);
    launcher.wait_for("the prompt", |s| s.recording.is_some());
    launcher.send("key escape");
    let snapshot = launcher.snapshot();
    assert!(snapshot.visible && snapshot.recording.is_none() && snapshot.hotkey.is_none(), "{snapshot:?}");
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
