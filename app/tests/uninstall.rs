// The bundled uninstall extension, against a fake app and a fake Library built in the test's folder.
// It never points at a real app or the real ~/Library: a confirmed uninstall moves the fake files to this Mac's Trash.

mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    let deadline = Instant::now() + Duration::from_secs(10);
    while OWNED.iter().any(|path| launcher.home.join(path).exists()) {
        assert!(
            Instant::now() < deadline,
            "still there: {:?} ({})",
            existing(&launcher.home, &OWNED),
            launcher.snapshot().status
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(existing(&launcher.home, &KEPT).len(), KEPT.len());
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
