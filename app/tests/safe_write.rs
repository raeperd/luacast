// `luacast.fs.write`, and the history and usage files that extensions save with it.

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::*;

#[test]
fn saved_files_are_private_and_replaced_whole() {
    let mut launcher = Launcher::start();
    let (history, usage) = (launcher.home.join("clipboard.json"), launcher.home.join("usage.json"));
    std::fs::write(&history, r#"[{ "text": "/", "kind": "file", "at": 0 }, { "text": "made up", "at": 0 }]"#).unwrap();
    std::fs::set_permissions(&history, PermissionsExt::from_mode(0o644)).unwrap();
    // What a write killed by an older version left, longer than what comes after it.
    let staged = launcher.home.join("clipboard.json.tmp");
    std::fs::write(&staged, "x".repeat(10_000)).unwrap();
    // A second name for the old file shows whether a save writes into it or replaces it.
    let old = launcher.home.join("old.json");
    std::fs::hard_link(&history, &old).unwrap();
    let before = std::fs::read(&old).unwrap();

    launcher.install_bundled("clipboard");
    wait_until("the files of older versions to be private", || mode(&history) == 0o600 && mode(&usage) == 0o600);
    wait_until("the folder of images to be private", || mode(&launcher.home.join("clipboard")) == 0o700);

    launcher.type_text("clip");
    let listed = launcher.results("clip");
    assert_eq!(
        listed.rows_from("clipboard").iter().map(|r| r.title.as_str()).collect::<Vec<_>>()[..2],
        ["/", "made up"]
    );
    let after = launcher.snapshot().runs_finished;
    launcher.send("action 3");
    launcher.ran(after);
    assert!(std::fs::read_to_string(&history).unwrap().contains("\"pinned\": true"));
    assert_eq!(std::fs::read(&old).unwrap(), before);
    assert_eq!(mode(&history), 0o600);
    assert!(!staged.exists());

    launcher.type_text("calculator");
    launcher.listed("Calculator");
    launcher.send("enter");
    wait_until("the open to be counted", || std::fs::read_to_string(&usage).unwrap().contains("Calculator"));
    assert_eq!(mode(&usage), 0o600);
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).map_or(0, |found| found.permissions().mode() & 0o777)
}
