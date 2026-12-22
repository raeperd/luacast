// A `{ "open": … }` hotkey: opens an extension's view from any app, with the launcher hidden.

mod support;

use support::*;

const CONFIG: &str = r#"{ "hotkeys": { "ctrl+alt+shift+9": { "open": "clipboard" } } }"#;

fn with_clipboard(config: &str) -> Launcher {
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("clipboard");
    std::fs::write(launcher.home.join("clipboard.json"), r#"[{ "text": "luacast kept", "at": 0 }]"#).unwrap();
    launcher.wait_for("the hotkeys to register", |s| !s.hotkeys.is_empty());
    launcher
}

fn history(launcher: &mut Launcher) -> Snapshot {
    launcher.wait_for("the history view", |s| {
        s.visible
            && s.view.as_ref().is_some_and(|v| v.title == "Clipboard History")
            && s.titles().contains(&"luacast kept")
    })
}

#[test]
fn an_open_hotkey_opens_the_extension_and_closes_it_again() {
    let mut launcher = with_clipboard(CONFIG);
    launcher.send("hotkey ctrl+alt+shift+9");
    let snapshot = history(&mut launcher);
    assert!(snapshot.expanded && snapshot.query.is_empty(), "{snapshot:?}");
    launcher.send("hotkey ctrl+alt+shift+9");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    launcher.send("hotkey ctrl+alt+shift+9");
    history(&mut launcher);
}

#[test]
fn escape_hides_a_view_its_hotkey_opened_and_the_launcher_then_opens_on_the_root_search() {
    let mut launcher =
        with_clipboard(r#"{ "keep_query_seconds": 60, "hotkeys": { "ctrl+alt+shift+9": { "open": "clipboard" } } }"#);
    launcher.send("hotkey ctrl+alt+shift+9");
    history(&mut launcher);
    launcher.send("key escape");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    launcher.send("toggle");
    launcher.wait_for("the root search", |s| s.visible && s.view.is_none());
}

#[test]
fn over_an_open_launcher_escape_goes_back_to_its_search() {
    let mut launcher = with_clipboard(CONFIG);
    launcher.send("toggle");
    launcher.type_text("calc");
    launcher.listed("Calculator");
    launcher.send("hotkey ctrl+alt+shift+9");
    history(&mut launcher);
    launcher.send("key escape");
    let snapshot = launcher.results("calc");
    assert!(snapshot.visible && snapshot.view.is_none(), "{snapshot:?}");
}

#[test]
fn a_run_hotkey_whose_top_row_opens_a_view_shows_it() {
    let mut launcher = with_clipboard(r#"{ "hotkeys": { "ctrl+alt+shift+9": { "run": "clipboard history" } } }"#);
    launcher.send("hotkey ctrl+alt+shift+9");
    history(&mut launcher);
}

#[test]
fn an_open_hotkey_for_an_extension_without_a_view_says_so() {
    let mut launcher = with_clipboard(r#"{ "hotkeys": { "ctrl+alt+shift+9": { "open": "clipbord" } } }"#);
    launcher.send("hotkey ctrl+alt+shift+9");
    let snapshot = launcher.wait_for("the launcher", |s| s.visible);
    assert_eq!(snapshot.bar, r#"Error: no extension "clipbord" with a view to open"#);
}

#[test]
fn an_extension_can_set_an_open_hotkey() {
    let mut launcher = Launcher::start();
    launcher.install(
        "bind.lua",
        r#"return { keyword = "bind", keyword_only = true, search = function()
            return { { title = "Bind", run = function()
                luacast.config.hotkeys = { ["ctrl+alt+shift+9"] = { open = "clipboard" } }
            end } }
        end }"#,
    );
    launcher.send("toggle");
    launcher.type_text("bind");
    launcher.listed("Bind");
    launcher.send("enter");
    launcher.wait_for("the hotkey to register", |s| s.hotkeys == ["ctrl+alt+shift+9"]);
}
