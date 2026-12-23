// Choosing keys that macOS or another app holds: the page says how to free them, and takes them then.

mod support;

use support::*;

fn asked() -> Launcher {
    let first_run = |app: &mut std::process::Command| _ = app.env("LUACAST_FIRST_RUN", "1");
    let mut launcher = Launcher::builder().command(first_run).start();
    launcher.wait_for("the page", |s| s.recording.is_some() && s.active == Some(true));
    launcher
}

// Finder search holds ⌥⌘Space unless the user turned it off, as Spotlight holds ⌘Space. Of the two,
// a Mac that runs a launcher is likely to have kept this one.
#[test]
#[ignore = "needs the desktop"]
fn keys_of_spotlight_lead_to_their_place_in_system_settings() {
    let mut launcher = asked();
    launcher.send("key cmd+alt+space");
    let snapshot = launcher.snapshot();
    assert_eq!(
        snapshot.recording.as_deref(),
        Some("⌥⌘Space: Finder search already uses it. Free it there, or press other keys")
    );
    launcher.send("key return");
    assert_eq!(launcher.opened(), ["x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Spotlight"]);
    let snapshot = launcher.snapshot();
    assert!(snapshot.recording.is_some() && snapshot.hotkey.is_none(), "{snapshot:?}");
    launcher.send("key ctrl+alt+shift+8");
    launcher.wait_for("the other keys", |s| s.trying.as_deref() == Some("⌃⌥⇧8"));
}

#[test]
#[ignore = "needs the desktop"]
fn keys_are_taken_once_the_app_that_holds_them_lets_go() {
    let mut holder = Launcher::builder().config(r#"{ "hotkey": "ctrl+alt+shift+6" }"#).start();
    holder.wait_for("the held keys", |s| s.hotkey.is_some());
    let mut launcher = asked();
    launcher.send("key ctrl+alt+shift+6");
    let refused = launcher.snapshot().recording.unwrap();
    assert!(refused.ends_with("another app already uses it. Free it there, or press other keys"), "{refused}");
    drop(holder);
    let snapshot = launcher.wait_for("the freed keys", |s| s.trying.as_deref() == Some("⌃⌥⇧6"));
    assert_eq!(snapshot.hotkey.as_deref(), Some("ctrl+alt+shift+6"));
}

#[test]
#[ignore = "needs the desktop"]
fn keys_freed_after_others_were_pressed_are_left_alone() {
    let mut holder = Launcher::builder().config(r#"{ "hotkey": "ctrl+alt+shift+6" }"#).start();
    holder.wait_for("the held keys", |s| s.hotkey.is_some());
    let mut launcher = asked();
    launcher.send("key ctrl+alt+shift+6");
    assert_eq!(launcher.snapshot().pressed.as_deref(), Some("⌃⌥⇧6"));
    launcher.send("hold cmd");
    assert_eq!(launcher.snapshot().pressed.as_deref(), Some("⌘"));
    drop(holder);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let snapshot = launcher.snapshot();
    assert!(snapshot.recording.is_some() && snapshot.hotkey.is_none(), "{snapshot:?}");
}
