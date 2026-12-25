// Runs only harmless actions on this Mac: setting the volume, and declining a confirmed one.
// Show Screen Saver runs too, since the harness opens nothing.

mod support;

use std::fs::File;
use std::process::Command;

use support::*;

#[test]
fn lock_lists_lock_screen() {
    assert_eq!(actions("lock"), ["Lock Screen"]);
}

#[test]
fn vol_lists_the_volume_actions() {
    assert_eq!(
        actions("vol"),
        // A word of the name outranks an extra search word, so Toggle Mute ("volume") falls past the six.
        [
            "Turn Volume Up",
            "Turn Volume Down",
            "Set Volume to 0%",
            "Set Volume to 25%",
            "Set Volume to 50%",
            "Set Volume to 75%"
        ]
    );
}

#[test]
fn set_volume_changes_the_output_volume() {
    let _alone = the_volume_alone();
    let original = output_volume();
    let target = if original == 25 { 50 } else { 25 };
    let _restore = RestoreVolume(original);
    let mut launcher = Launcher::start();
    launcher.install_bundled("system");
    let query = format!("set volume to {target}");
    launcher.type_text(&query);
    assert_eq!(launcher.results(&query).titles(), [format!("Set Volume to {target}%")]);
    launcher.send("enter");
    wait_until(&format!("the volume to reach {target}"), || output_volume() == target);
}

#[test]
fn turning_the_volume_up_and_down_moves_it_to_the_next_multiple_of_five() {
    let _alone = the_volume_alone();
    let _restore = RestoreVolume(output_volume());
    let mut launcher = Launcher::start();
    launcher.install_bundled("system");
    for (from, query, to) in [(25, "turn volume up", 30), (50, "turn volume down", 45)] {
        drop(RestoreVolume(from));
        launcher.send("toggle");
        launcher.type_text(query);
        launcher.results(query);
        launcher.send("enter");
        wait_until(&format!("{query} to go from {from} to {to}"), || output_volume() == to);
    }
}

#[test]
fn open_trash_opens_the_trash_folder() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("system");
    launcher.type_text("open trash");
    assert_eq!(launcher.results("open trash").titles(), ["Open Trash"]);
    launcher.send("enter");
    assert_eq!(launcher.opened(), [format!("{}/.Trash", std::env::var("HOME").unwrap())]);
}

#[test]
fn show_screen_saver_opens_the_screen_saver_app() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("system");
    launcher.type_text("screen saver");
    assert_eq!(launcher.results("screen saver").titles(), ["Show Screen Saver"]);
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["/System/Library/CoreServices/ScreenSaverEngine.app"]);
}

#[test]
fn declining_empty_trash_leaves_the_trash_alone() {
    let mut launcher = Launcher::builder().command(|command| _ = command.env("LUACAST_CONFIRM", "no")).start();
    // Prove the harness declines before running a real confirmed action.
    let declined = launcher.home.join("declined");
    launcher.install(
        "probe.lua",
        &format!(
            r#"return {{ search = function() return {{ {{ title = "probe", run = function()
                if not luacast.confirm("probe?") then luacast.exec("/usr/bin/touch", {{ "{}" }}) end
            end }} }} end }}"#,
            declined.display()
        ),
    );
    launcher.type_text("probe");
    let after = launcher.listed("probe").runs_finished;
    launcher.send("enter");
    launcher.ran(after);
    assert!(declined.exists(), "the probe was not declined");
    launcher.uninstall("probe.lua");

    let marker = std::path::Path::new(&std::env::var("HOME").unwrap()).join(".Trash/luacast-system-test");
    std::fs::write(&marker, "").unwrap();
    launcher.install_bundled("system");
    let after = launcher.snapshot().status_events;
    launcher.send("toggle");
    launcher.type_text("empty trash");
    let listed = launcher.results("empty trash");
    assert_eq!(listed.titles(), ["Empty Trash"]);
    launcher.send("enter");
    let ran = launcher.ran(listed.runs_finished);
    let kept = marker.exists();
    _ = std::fs::remove_file(&marker);
    assert!(kept, "Empty Trash ran although the user declined");
    assert_eq!(ran.status_events, after, "running the action reported a status");
}

fn actions(query: &str) -> Vec<String> {
    let mut launcher = Launcher::start();
    launcher.install_bundled("system");
    launcher.type_text(query);
    let rows = launcher.results(query).rows;
    assert!(rows.iter().all(|row| row.subtitle == "System Action"), "{rows:?}");
    rows.into_iter().map(|row| row.title).collect()
}

/// Until it is dropped, no other test, of any checkout, changes this Mac's one volume.
fn the_volume_alone() -> File {
    let lock = File::create("/tmp/luacast-test-volume.lock").unwrap();
    lock.lock().unwrap();
    lock
}

fn output_volume() -> u32 {
    let out =
        Command::new("/usr/bin/osascript").args(["-e", "output volume of (get volume settings)"]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().parse().unwrap()
}

struct RestoreVolume(u32);

impl Drop for RestoreVolume {
    fn drop(&mut self) {
        _ = Command::new("/usr/bin/osascript").arg("-e").arg(format!("set volume output volume {}", self.0)).status();
    }
}

#[test]
fn a_phrase_of_the_extra_words_finds_the_action() {
    assert_eq!(actions("dark mode"), ["Toggle System Appearance"]);
}
