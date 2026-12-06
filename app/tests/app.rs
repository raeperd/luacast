// Check for Updates does not run here: it asks GitHub.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

use support::*;

#[test]
fn config_lists_open_config_file() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    launcher.type_text("config");
    let rows = launcher.results("config").rows;
    let row = rows.iter().find(|row| row.title == "Open Config File").expect("the command is listed");
    assert_eq!(row.subtitle, "luacast");
}

#[test]
fn open_config_file_creates_the_file_and_opens_it_in_the_editor() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    let config = launcher.home.join("config.json");
    assert!(!config.exists());
    launcher.type_text("Open Config File");
    launcher.listed("Open Config File");
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["-t", config.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(config).unwrap(), "{}\n");
}

#[test]
fn the_folder_commands_and_about_open_their_targets() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    let home = launcher.home.display().to_string();
    for (title, target) in [
        ("Open Data Folder", home.clone()),
        ("Open Extensions Folder", format!("{home}/extensions")),
        ("About luacast", "https://github.com/raeperd/luacast".to_string()),
    ] {
        launcher.type_text(title);
        launcher.listed(title);
        launcher.send("enter");
        assert_eq!(launcher.opened(), [target], "{title}");
    }
}

#[test]
fn export_backup_zips_the_data_folder_and_reveals_the_zip() {
    let (mut launcher, backups) = start("no");
    std::fs::write(launcher.home.join("notes.txt"), "kept").unwrap();
    let zip = export(&mut launcher, &backups);
    assert_eq!(launcher.opened(), ["-R", zip.to_str().unwrap()]);
    let listing = std::process::Command::new("/usr/bin/unzip").arg("-l").arg(&zip).output().unwrap().stdout;
    assert!(String::from_utf8(listing).unwrap().contains("notes.txt"));
}

#[test]
fn export_backup_leaves_out_the_clipboard_history() {
    let saved = clipboard();
    let (mut launcher, backups) = start("no");
    launcher.install_bundled("clipboard");
    std::fs::write(launcher.home.join("notes.txt"), "kept").unwrap();
    // A copied image is saved in the data folder, next to the history's list.
    let image = launcher.home.join("image.png");
    std::fs::write(&image, PNG).unwrap();
    let script = r#"ObjC.import("AppKit");
        function run([path]) {
            const board = $.NSPasteboard.generalPasteboard;
            board.clearContents;
            board.setDataForType($.NSData.dataWithContentsOfFile(path), $.NSPasteboardTypePNG);
            // Stays until the recorder has read the copy.
            delay(1);
        }"#;
    let copied = Command::new("osascript").args(["-l", "JavaScript", "-e", script]).arg(&image).status().unwrap();
    set_clipboard(&saved);
    assert!(copied.success());
    assert_eq!(std::fs::read_dir(launcher.home.join("clipboard")).expect("the image was recorded").count(), 1);
    let zip = export(&mut launcher, &backups);
    let names =
        String::from_utf8(Command::new("/usr/bin/unzip").arg("-Z1").arg(&zip).output().unwrap().stdout).unwrap();
    let names: Vec<&str> = names.lines().collect();
    assert!(names.contains(&"notes.txt"), "{names:?}");
    assert_eq!(names.iter().filter(|name| name.starts_with("clipboard")).count(), 0, "{names:?}");
}

#[test]
fn import_backup_restores_only_when_confirmed() {
    for (answer, restored) in [("no", false), ("yes", true)] {
        let (mut launcher, backups) = start(answer);
        let notes = launcher.home.join("notes.txt");
        std::fs::write(&notes, "kept").unwrap();
        export(&mut launcher, &backups);
        std::fs::remove_file(&notes).unwrap();
        run(&mut launcher, "Import Backup");
        assert_eq!(notes.exists(), restored, "LUACAST_CONFIRM={answer}");
    }
}

#[test]
fn settings_opens_the_config_file_in_the_editor() {
    let (mut launcher, _) = start("yes");
    launcher.type_text("settings");
    assert_eq!(launcher.results("settings").titles(), ["luacast Settings"]);
    launcher.type_text("luacast settings");
    assert_eq!(launcher.results("luacast settings").titles(), ["luacast Settings"]);
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["-t", launcher.home.join("config.json").to_str().unwrap()]);
}

#[test]
fn a_setting_lists_a_row_for_each_value_with_the_current_one_marked() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    let listed = |launcher: &mut Launcher, query: &str| -> Vec<(String, String)> {
        launcher.type_text(query);
        let rows = launcher.results(query).rows;
        rows.into_iter().filter(|row| row.source == "app").map(|row| (row.title, row.subtitle)).collect()
    };
    let row = |title: &str, subtitle: &str| (title.to_string(), subtitle.to_string());
    // Without a config file the default is the current one.
    assert_eq!(
        listed(&mut launcher, "theme"),
        [row("Theme: Dark", "luacast, current"), row("Theme: Light", "luacast"), row("Theme: System", "luacast")]
    );
    assert_eq!(
        listed(&mut launcher, "drag"),
        [row("Drag to Move: Off", "luacast, current"), row("Drag to Move: On", "luacast")]
    );
    launcher.write_config(r#"{ "theme": "system", "drag_to_move": true }"#);
    assert_eq!(
        listed(&mut launcher, "theme"),
        [row("Theme: Dark", "luacast"), row("Theme: Light", "luacast"), row("Theme: System", "luacast, current")]
    );
    assert_eq!(
        listed(&mut launcher, "drag"),
        [row("Drag to Move: Off", "luacast"), row("Drag to Move: On", "luacast, current")]
    );
}

#[test]
fn a_setting_row_saves_its_value_and_applies_it_at_once() {
    let mut launcher = Launcher::builder().config(r#"{ "favorites": ["Calculator"] }"#).start();
    launcher.install_bundled("app");
    for (title, field, value) in [
        ("Theme: Light", "theme", serde_json::json!("light")),
        ("Interface Size: Larger", "size", "larger".into()),
        ("Window Mode: Compact", "window_mode", "compact".into()),
        ("Drag to Move: On", "drag_to_move", true.into()),
        ("Launch at Login: On", "launch_at_login", true.into()),
        ("Launch at Login: Off", "launch_at_login", false.into()),
    ] {
        run(&mut launcher, title);
        launcher.wait_for(title, |s| s.config.get(field) == Some(&value));
    }
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap();
    assert_eq!(
        config,
        serde_json::json!({
            "favorites": ["Calculator"],
            "theme": "light",
            "size": "larger",
            "window_mode": "compact",
            "drag_to_move": true,
            "launch_at_login": false,
        })
    );
    launcher.send("toggle");
    launcher.wait_for("the settings to show", |s| s.visible && s.theme == "light" && s.scale == 1.2 && !s.expanded);
}

#[test]
fn quit_luacast_quits_the_app() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    launcher.send("toggle");
    launcher.type_text("quit luacast");
    launcher.listed("Quit luacast");
    launcher.send("enter");
    launcher.wait_for_exit();
}

/// A launcher whose confirm dialogs answer `answer`, with backups going to a fresh folder.
fn start(answer: &str) -> (Launcher, PathBuf) {
    let mut launcher = Launcher::builder().command(|command| _ = command.env("LUACAST_CONFIRM", answer)).start();
    launcher.install_bundled("app");
    let backups = launcher.home.with_extension("backups");
    _ = std::fs::remove_dir_all(&backups);
    std::fs::create_dir_all(&backups).unwrap();
    launcher.write_config(&serde_json::json!({ "backup_dir": backups }).to_string());
    (launcher, backups)
}

fn export(launcher: &mut Launcher, backups: &Path) -> PathBuf {
    run(launcher, "Export Backup");
    let zip = std::fs::read_dir(backups).unwrap().next().expect("a backup was written").unwrap().path();
    let name = zip.file_name().unwrap().to_str().unwrap().to_string();
    assert!(name.starts_with("luacast-backup-") && name.ends_with(".zip"), "{name}");
    zip
}

/// A 3×2 red PNG.
const PNG: [u8; 73] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0, 18, 22, 241,
    77, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 65, 12, 112, 22, 0, 65, 210, 5, 251, 135, 240,
    185, 72, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn run(launcher: &mut Launcher, title: &str) {
    launcher.type_text(title);
    let after = launcher.listed(title).runs_finished;
    launcher.send("enter");
    launcher.ran(after);
}
