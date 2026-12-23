// The bundled uninstall extension, against a fake app and a fake Library built in the test's folder.
// It never points at a real app or the real ~/Library: a confirmed uninstall moves the fake files to this Mac's Trash.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use support::*;

/// What the extension must move to the Trash, the app last.
const OWNED: [&str; 5] = [
    "library/Preferences/dev.luacast.test.fake.plist",
    "library/Caches/dev.luacast.test.fake",
    "library/Group Containers/ABCDE12345.dev.luacast.test.fake",
    "library/Application Support/Fake",
    "apps/Fake.app",
];

/// Near misses it must leave alone.
const KEPT: [&str; 4] = [
    "library/Caches/dev.luacast.test.fakeXtra",
    "library/Preferences/dev.luacast.test.plist",
    "library/Application Support/Fake Reader",
    "library/Preferences/Fake",
];

#[test]
fn the_fake_app_is_listed_with_its_leftovers() {
    let mut launcher = start("no");
    launcher.type_text("uninstall Fake");
    let rows = launcher.listed("Uninstall Fake").rows;
    let row = rows.iter().find(|row| row.title == "Uninstall Fake").unwrap();
    assert_eq!(row.subtitle, "4 leftover items", "{row:?}");
}

#[test]
fn without_the_keyword_nothing_is_listed() {
    let mut launcher = start("no");
    launcher.type_text("Fake");
    let rows = launcher.results("Fake").rows;
    assert!(rows.iter().all(|row| row.source != "uninstall"), "{rows:?}");
}

#[test]
fn declining_moves_nothing() {
    let mut launcher = start("no");
    let after = launcher.snapshot().runs_finished;
    enter(&mut launcher);
    launcher.ran(after);
    for path in OWNED.iter().chain(&KEPT) {
        assert!(launcher.home.join(path).exists(), "{path} was moved");
    }
}

#[test]
fn confirming_moves_the_app_and_its_leftovers_to_the_trash() {
    let mut launcher = start("yes");
    enter(&mut launcher);
    let home = launcher.home.clone();
    launcher.wait_within(Duration::from_secs(10), "the app and leftovers to be trashed", |_| {
        OWNED.iter().all(|path| !home.join(path).exists())
    });
    assert_eq!(existing(&launcher.home, &KEPT).len(), KEPT.len());
}

#[test]
fn a_running_app_quits_before_it_is_trashed() {
    let mut launcher = start("yes");
    let app = launcher.home.join("apps/Fake.app");
    std::fs::remove_dir_all(&app).unwrap();
    // An applet that stays open until it is told to quit, and then leaves a file.
    let quit = launcher.home.join("quit");
    let script = format!("on quit\ndo shell script \"touch '{}'\"\ncontinue quit\nend quit", quit.display());
    let done = |command: &mut Command| assert!(command.output().unwrap().status.success(), "{command:?} failed");
    done(Command::new("osacompile").args(["-s", "-e", &script, "-o"]).arg(&app));
    let plist = app.join("Contents/Info.plist");
    done(
        Command::new("plutil").args(["-replace", "CFBundleIdentifier", "-string", "dev.luacast.test.fake"]).arg(&plist),
    );
    // Keeps it out of the Dock and from taking the focus.
    done(Command::new("plutil").args(["-replace", "LSUIElement", "-bool", "true"]).arg(&plist));
    done(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app));
    done(Command::new("open").arg("-g").arg(&app));
    enter(&mut launcher);
    launcher.wait_within(Duration::from_secs(10), "the app to be trashed", |_| !app.exists());
    assert!(quit.exists(), "the app was trashed without being told to quit");
}

fn start(confirm: &str) -> Launcher {
    let mut launcher = Launcher::builder().command(|command| _ = command.env("LUACAST_CONFIRM", confirm)).start();
    let home = launcher.home.clone();
    let plist = home.join("apps/Fake.app/Contents/Info.plist");
    std::fs::create_dir_all(plist.parent().unwrap()).unwrap();
    std::fs::write(
        &plist,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>dev.luacast.test.fake</string></dict></plist>
"#,
    )
    .unwrap();
    for path in OWNED.iter().chain(&KEPT).filter(|path| path.starts_with("library/")) {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if path.extension().is_some_and(|extension| extension == "plist") {
            std::fs::write(path, "plist").unwrap();
        } else {
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("data"), "data").unwrap();
        }
    }
    launcher.write_config(
        &serde_json::json!({ "app_dirs": [home.join("apps")], "library_dir": home.join("library") }).to_string(),
    );
    launcher.install_bundled("uninstall");
    launcher
}

fn enter(launcher: &mut Launcher) {
    launcher.send("toggle");
    launcher.type_text("uninstall Fake");
    launcher.listed("Uninstall Fake");
    launcher.send("enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
}

fn existing(home: &Path, paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(|path| home.join(path)).filter(|path| path.exists()).collect()
}
