// The headless run behind `make shot`: the app draws itself without a window once told to.

mod support;
use support::*;

#[test]
fn a_headless_run_draws_what_the_commands_before_capture_opened() {
    let png = std::env::temp_dir().join(format!("luacast-shot-{}.png", std::process::id()));
    let tree = png.with_extension("json");
    let mut launcher =
        Launcher::builder().command(|c| _ = c.arg("--snap").arg(&png).arg("--tree").arg(&tree).arg("--settle")).start();
    launcher.send("toggle");
    launcher.type_text("cal");
    launcher.listed("Calendar");
    launcher.send("key cmd+k");
    launcher.wait_for("the actions menu", |s| s.menu == Some(0));
    launcher.send("capture");
    launcher.wait_for_exit();

    let drawn: serde_json::Value = serde_json::from_slice(&std::fs::read(&tree).unwrap()).unwrap();
    let texts: Vec<_> = drawn["elements"].as_array().unwrap().iter().filter_map(|e| e["text"].as_str()).collect();
    assert!(["Calendar", "Show in Finder"].iter().all(|t| texts.contains(t)), "drew {texts:?}");
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
    _ = std::fs::remove_file(png);
    _ = std::fs::remove_file(tree);
}
