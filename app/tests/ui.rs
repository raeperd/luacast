// The launcher window and the config that shapes it.

mod support;
use std::process::Command;

use support::*;

#[test]
#[ignore = "needs the desktop"]
fn option_space_set_in_the_config_opens_the_launcher() {
    let mut launcher = Launcher::builder().config(r#"{ "hotkey": "alt+space" }"#).start();
    // The hotkey registers once the app's loop runs, a moment after start.
    let snapshot = launcher.wait_for("the hotkey", |s| s.hotkey.is_some());
    assert_eq!(snapshot.hotkey.as_deref(), Some("alt+space"));
    // A real key press, which needs Accessibility for the terminal that runs the tests.
    let press = r#"tell application "System Events" to key code 49 using {option down}"#;
    let status = Command::new("osascript").args(["-e", press]).status().unwrap();
    assert!(status.success(), "osascript could not press Option+Space: {status}");
    let snapshot = launcher.wait_for("Option+Space to show the launcher", |s| s.visible);
    assert_eq!(snapshot.theme, "dark");
}

#[test]
#[ignore = "needs the desktop"]
fn a_hotkey_another_app_holds_names_the_error_once_the_extensions_load() {
    let config = r#"{ "hotkey": "alt+space" }"#;
    let mut holder = Launcher::builder().config(config).start();
    holder.wait_for("the hotkey", |s| s.hotkey.is_some());
    let mut launcher = Launcher::builder().config(config).start();
    let snapshot = launcher.snapshot();
    assert_eq!(snapshot.hotkey, None);
    assert_eq!(snapshot.status, r#"Error in config: hotkey "alt+space": shortcut is already registered"#);
}

#[test]
fn the_config_file_sets_theme_and_hotkey_and_changes_apply_while_running() {
    let mut launcher = Launcher::builder().config(r#"{ "theme": "light", "hotkey": "ctrl+alt+shift+space" }"#).start();
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the light theme", |s| s.visible && s.theme == "light" && s.hotkey.is_some());
    assert_eq!(snapshot.hotkey.as_deref(), Some("ctrl+alt+shift+space"));

    launcher.write_config(r#"{ "theme": "dark" }"#);
    let snapshot = launcher.wait_for("the dark theme", |s| s.theme == "dark");
    assert_eq!(snapshot.hotkey, None, "{snapshot:?}");
}

#[test]
fn ctrl_n_and_ctrl_p_move_the_selection() {
    let mut launcher = Launcher::start();
    let rows = ["a", "b", "c"].map(|name| format!(r#"{{ title = "{name} " .. q, copy = "{name}" }}"#)).join(", ");
    launcher.install("rows.lua", &format!("return {{ search = function(q) return {{ {rows} }} end }}"));
    launcher.type_text("x");
    launcher.wait_for("three rows", |s| s.rows.len() == 3 && !s.searching);
    launcher.send("key ctrl+n");
    launcher.send("key ctrl+n");
    launcher.wait_for("the third row", |s| s.selected == 2);
    launcher.send("key ctrl+p");
    launcher.wait_for("the second row", |s| s.selected == 1);
}

#[test]
fn escape_closes_the_launcher_with_a_search_typed() {
    let mut launcher = Launcher::start();
    launcher.send("toggle");
    launcher.type_text("calc");
    launcher.results("calc");
    launcher.send("key escape");
    launcher.wait_for("the launcher to close", |s| !s.visible);
    // The app keeps running, so the hotkey opens it again on an empty search.
    launcher.send("toggle");
    launcher.wait_for("an empty search", |s| s.visible && s.query.is_empty());
}

#[test]
fn cmd_comma_opens_the_settings_and_calls_the_extensions_hooks() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("app");
    launcher.install(
        "hook.lua",
        r#"return { search = function() return {} end, settings = function() luacast.open("/hook") end }"#,
    );
    launcher.send("toggle");
    launcher.type_text("theme");
    launcher.results("theme");
    launcher.send("key cmd+,");
    let snapshot = launcher.wait_for("the settings", |s| s.view.is_some() && !s.searching && !s.rows.is_empty());
    assert_eq!(snapshot.view.unwrap().title, "luacast Settings");
    assert_eq!(launcher.opened(), ["/hook"]);
    launcher.send("key escape");
    launcher.wait_for("the search typed before", |s| s.visible && s.view.is_none() && s.query == "theme");
}

#[test]
fn cmd_digit_opens_that_row_of_an_empty_search() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app", "Activity Monitor.app"]).start();
    launcher.send("toggle");
    launcher.wait_for("two suggestions", |s| s.rows.len() == 2 && !s.searching);
    launcher.send("key down");
    let snapshot = launcher.wait_for("the suggestions listed", |s| s.expanded);
    launcher.send("key cmd+2");
    launcher.wait_for("the launcher to close", |s| !s.visible);
    let opened = launcher.opened();
    assert!(opened[0].ends_with(&format!("/{}.app", snapshot.rows[1].title)), "{opened:?}");
}

const TWO_ACTIONS: &str = r#"return { search = function(q)
    return { { title = "row " .. q, copy = "main", actions = {
        { title = "First", copy = "first" },
        { title = "Second", copy = "second" },
    } } }
end }"#;

#[test]
fn cmd_k_opens_the_action_menu_and_enter_performs_the_chosen_action() {
    let mut launcher = Launcher::start();
    launcher.install("actions.lua", TWO_ACTIONS);
    launcher.send("toggle");
    launcher.type_text("x");
    assert!(launcher.listed("row x").actions_hint);
    launcher.send("key cmd+k");
    launcher.wait_for("the menu", |s| s.menu == Some(0));
    launcher.send("key escape");
    let snapshot = launcher.wait_for("the menu to close", |s| s.menu.is_none());
    assert!(snapshot.visible && snapshot.query == "x");

    set_clipboard("");
    launcher.send("key cmd+k");
    launcher.send("key ctrl+n");
    launcher.wait_for("the second action", |s| s.menu == Some(1));
    launcher.send("key enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the second action's copy", || clipboard() == "second");
}

#[test]
fn cmd_enter_performs_the_first_action() {
    let mut launcher = Launcher::start();
    launcher.install("actions.lua", TWO_ACTIONS);
    launcher.send("toggle");
    launcher.type_text("zq");
    launcher.listed("row zq");
    set_clipboard("");
    launcher.send("key cmd+enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the first action's copy", || clipboard() == "first");
}

#[test]
fn a_search_hotkey_opens_its_search_and_closes_it_again() {
    let mut launcher = Launcher::builder().config(r#"{ "hotkeys": { "ctrl+alt+shift+9": "zq " } }"#).start();
    launcher.install(
        "zq.lua",
        r#"return { keyword = "zq", search = function(q) return { { title = "zq list", copy = "zq" } } end }"#,
    );
    launcher.wait_for("the hotkey to register", |s| s.hotkeys == ["ctrl+alt+shift+9"]);
    launcher.send("hotkey ctrl+alt+shift+9");
    let snapshot = launcher.wait_for("the search", |s| s.visible && s.query == "zq " && !s.searching);
    assert_eq!(snapshot.titles(), ["zq list"]);
    launcher.send("hotkey ctrl+alt+shift+9");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
}

#[test]
#[ignore = "needs the desktop"]
fn size_scales_the_launcher() {
    let mut launcher = Launcher::builder().config(r#"{ "size": "larger" }"#).start();
    launcher.send("toggle");
    launcher.wait_for("the larger size", |s| s.visible && s.scale == 1.2);
    // A new size applies the next time the launcher opens, so window and text stay in step.
    // The hotkey change shows when the new file is loaded.
    launcher.write_config(r#"{ "size": "large", "hotkey": "ctrl+alt+shift+space" }"#);
    launcher.wait_for("the new config", |s| s.hotkey.as_deref() == Some("ctrl+alt+shift+space"));
    launcher.send("toggle");
    launcher.send("toggle");
    launcher.wait_for("the large size", |s| s.visible && s.scale == 1.1);
}

#[test]
fn reopening_soon_keeps_the_last_search_when_configured() {
    let mut launcher = Launcher::builder().config(r#"{ "keep_query_seconds": 60 }"#).start();
    launcher.send("toggle");
    launcher.type_text("calc");
    launcher.listed("Calculator");
    launcher.send("toggle");
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the launcher to show", |s| s.visible);
    assert_eq!(snapshot.query, "calc");
    assert_eq!(snapshot.titles(), ["Calculator"]);
}

#[test]
fn a_search_link_opens_the_launcher_with_its_text() {
    let mut launcher = Launcher::start();
    launcher.send("open luacast://search?text=activity%20mon");
    let snapshot = launcher.listed("Activity Monitor");
    assert!(snapshot.visible);
    assert_eq!(snapshot.query, "activity mon");
    launcher.send("open luacast://search?text=%EA%B3%84%EC%82%b0+1%2B1+100%");
    launcher.wait_for("the decoded text", |s| s.query == "계산 1+1 100%");
}

#[test]
fn a_setting_set_while_running_is_written_and_applied() {
    let mut launcher = Launcher::builder().config(r#"{ "favorites": ["Calculator"] }"#).start();
    let file = launcher.home.join("config.json");
    launcher.send("set theme light");
    launcher.send("set drag_to_move true");
    launcher.send("set keep_query_seconds 5");
    launcher.wait_for("the settings applied", |s| s.config.get("keep_query_seconds") == Some(&5.into()));
    let config: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(config["theme"], "light");
    assert_eq!(config["drag_to_move"], true);
    assert_eq!(config["keep_query_seconds"], 5);
    assert_eq!(config["favorites"], serde_json::json!(["Calculator"]));
    // A value of the wrong type is refused and leaves the file as it was.
    launcher.send("set size huge");
    launcher.snapshot();
    assert_eq!(
        std::fs::read(&file).unwrap(),
        serde_json::to_vec_pretty(&config).unwrap().into_iter().chain(*b"\n").collect::<Vec<_>>()
    );
    launcher.send("toggle");
    launcher.wait_for("the light theme", |s| s.visible && s.theme == "light");
}

#[test]
fn search_hotkeys_set_while_running_register_and_go() {
    let mut launcher = Launcher::start();
    launcher.send(r#"set hotkeys { "ctrl+alt+shift+8": "zq ", "ctrl+alt+shift+5": { "run": "lock screen" } }"#);
    launcher.wait_for("the hotkeys to register", |s| s.hotkeys == ["ctrl+alt+shift+5", "ctrl+alt+shift+8"]);
    launcher.send("set hotkeys {}");
    launcher.wait_for("the hotkeys to go", |s| s.hotkeys.is_empty());
}

#[test]
fn a_launcher_with_nothing_to_suggest_is_just_its_search_field() {
    // A first launch: no favorites and no apps opened yet, so an empty search lists nothing.
    let mut launcher = Launcher::start();
    launcher.send("toggle");
    assert!(!launcher.snapshot().expanded);
    launcher.wait_for("the empty search", |s| s.visible && !s.searching && s.rows.is_empty() && !s.expanded);
    launcher.type_text("calc");
    launcher.wait_for("the full list", |s| s.expanded && s.titles().contains(&"Calculator"));
    launcher.type_text("");
    launcher.wait_for("just the search field again", |s| s.query.is_empty() && !s.searching && !s.expanded);
}

#[test]
fn a_launcher_with_suggestions_opens_as_its_search_field_until_text_or_down() {
    let mut launcher = Launcher::builder().opened(&["Calendar.app"]).start();
    launcher.send("toggle");
    let opened = launcher.wait_for("the suggestions", |s| s.visible && !s.searching && s.titles() == ["Calendar"]);
    assert!(!opened.expanded);
    launcher.type_text("calc");
    let grown = launcher.wait_for("the full list", |s| s.expanded && s.titles().contains(&"Calculator"));
    assert_eq!(grown.position, opened.position, "the bar keeps its place as the list opens under it");
    launcher.type_text("");
    launcher.wait_for("just the search field again", |s| s.query.is_empty() && !s.searching && !s.expanded);
    launcher.send("key down");
    let listed = launcher.wait_for("the suggestions listed", |s| s.expanded);
    assert_eq!((listed.titles(), listed.selected), (vec!["Calendar"], 0), "down shows the list from its first row");
}

#[test]
fn a_run_hotkey_performs_the_top_row_without_showing_the_launcher() {
    let mut launcher = Launcher::builder().config(
        r#"{ "hotkeys": { "ctrl+alt+shift+7": { "run": "zz go" }, "ctrl+alt+shift+6": { "run": "nothing matches" } } }"#,
    ).start();
    let marker = launcher.home.join("ran");
    launcher.install(
        "zz.lua",
        &format!(
            r#"return {{ keyword = "zz", search = function(q)
                return {{ {{ title = "zz " .. q, run = function() luacast.exec("/usr/bin/touch", {{ "{}" }}) end }} }}
            end }}"#,
            marker.display()
        ),
    );
    launcher.wait_for("the hotkeys to register", |s| s.hotkeys.len() == 2);
    launcher.send("hotkey ctrl+alt+shift+6");
    launcher.send("hotkey ctrl+alt+shift+7");
    wait_until("the row's run callback to run", || marker.exists());
    assert!(!launcher.snapshot().visible);
}

#[test]
fn a_run_hotkey_on_a_bare_keyword_asks_only_the_extensions_that_declare_it() {
    let mut launcher = Launcher::builder()
        .config(r#"{ "hotkeys": { "ctrl+alt+shift+7": { "run": "zw" }, "ctrl+alt+shift+6": { "run": "zn" } } }"#)
        .start();
    let (keyword, plain) = (launcher.home.join("keyword"), launcher.home.join("plain"));
    let touch = |marker: &std::path::Path| {
        format!(r#"run = function() luacast.exec("/usr/bin/touch", {{ "{}" }}) end"#, marker.display())
    };
    for (name, fields, row) in [
        ("zw", r#"keyword = "zw","#, format!(r#"{{ title = "zw", {} }}"#, touch(&keyword))),
        ("zn", r#"keyword = "zn","#, String::new()),
        ("plain", "", format!(r#"{{ title = "plain", score = 100, {} }}"#, touch(&plain))),
    ] {
        launcher.install(
            &format!("{name}.lua"),
            &format!("return {{ {fields} search = function() return {{ {row} }} end }}"),
        );
    }
    launcher.wait_for("the hotkeys to register", |s| s.hotkeys.len() == 2);
    launcher.send("hotkey ctrl+alt+shift+6");
    launcher.send("hotkey ctrl+alt+shift+7");
    wait_until("the keyword row's run callback to run", || keyword.exists());
    assert!(!plain.exists());
}

#[test]
fn launch_at_login_writes_and_removes_the_launch_agent() {
    let mut launcher = Launcher::start();
    let agent = launcher.home.join("LaunchAgents/dev.luacast.app.plist");
    launcher.send("set launch_at_login true");
    wait_until("the LaunchAgent", || agent.exists());
    let plist = std::fs::read_to_string(&agent).unwrap();
    assert!(plist.contains(env!("CARGO_BIN_EXE_luacast")), "{plist}");
    assert!(plist.contains("<key>RunAtLoad</key><true/>"));
    launcher.send("set launch_at_login false");
    wait_until("the LaunchAgent to go", || !agent.exists());
}

#[test]
#[ignore = "needs the desktop"]
fn a_dragged_launcher_opens_where_it_was_left() {
    let mut launcher = Launcher::builder().config(r#"{ "drag_to_move": true }"#).start();
    std::fs::write(launcher.home.join("position.json"), r#"{ "x": 100, "y": 120 }"#).unwrap();
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the launcher to show", |s| s.visible);
    assert_eq!(snapshot.position, Some([100., 120.]));
    // Hiding where it opened is not a drag, so the saved place stays as it was.
    launcher.send("toggle");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(launcher.home.join("position.json")).unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({ "x": 100, "y": 120 }));
}

#[test]
#[ignore = "needs the desktop"]
fn a_launcher_dragged_then_grown_opens_where_it_was_left() {
    let mut launcher = Launcher::builder().config(r#"{ "drag_to_move": true }"#).start();
    launcher.send("toggle");
    let opened = launcher.wait_for("the search field alone", |s| s.visible && !s.expanded);
    assert_ne!(opened.position, Some([140., 160.]));
    launcher.send("drag 140 160");
    launcher.type_text("calc");
    // It grows where the drag left it.
    let grown = launcher.wait_for("the full list", |s| s.expanded);
    assert_eq!(grown.position, Some([140., 160.]));
    launcher.send("toggle");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the launcher to show", |s| s.visible);
    assert_eq!(snapshot.position, Some([140., 160.]));
}

#[test]
#[ignore = "needs the desktop"]
fn a_position_no_display_shows_is_forgotten() {
    let mut launcher = Launcher::builder().config(r#"{ "drag_to_move": true }"#).start();
    let file = launcher.home.join("position.json");
    std::fs::write(&file, r#"{ "x": -99999, "y": -99999 }"#).unwrap();
    launcher.send("toggle");
    let snapshot = launcher.wait_for("the launcher to show", |s| s.visible);
    assert_ne!(snapshot.position, Some([-99999., -99999.]));
    assert!(!file.exists());
}

#[test]
fn action_shortcuts_and_inline_confirm_work_from_the_keyboard() {
    let mut launcher = Launcher::start();
    launcher.install(
        "chords.lua",
        r#"return {
            keyword = "ch",
            keyword_only = true,
            search = function(q)
                return { {
                    title = "item " .. q,
                    confirm = "Run " .. q .. "?",
                    copy = "confirmed-" .. q,
                    actions = {
                        { title = "Pin", key = "cmd+p", keep_open = true, run = function() luacast.notify("Pinned " .. q) end },
                        { title = "Delete", key = "cmd+backspace", confirm = "Delete " .. q .. "?", copy = "deleted-" .. q },
                    },
                } }
            end,
        }"#,
    );
    launcher.send("toggle");
    launcher.type_text("ch one");
    let before = launcher.listed("item one").runs_finished;

    // Action shortcut runs directly without opening ⌘K.
    launcher.send("key cmd+p");
    launcher.ran(before);
    let pinned = launcher.wait_for("pin status", |s| s.status == "Pinned one");
    assert!(pinned.visible);

    // Inline confirmation cancels on Escape and runs on Enter.
    set_clipboard("");
    launcher.send("key cmd+backspace");
    launcher.wait_for("delete confirm", |s| s.confirming.as_deref() == Some("Delete one?"));
    launcher.send("key escape");
    launcher.wait_for("confirm dismissed", |s| s.confirming.is_none());
    assert_eq!(clipboard(), "");

    launcher.send("enter");
    launcher.wait_for("row confirm", |s| s.confirming.as_deref() == Some("Run one?"));
    launcher.send("key enter");
    launcher.wait_for("launcher to hide", |s| !s.visible);
    wait_until("confirmed copy", || clipboard() == "confirmed-one");
}

#[test]
fn typing_keeps_the_last_rows_on_screen_until_the_new_search_finds_some() {
    let mut launcher = Launcher::start();
    launcher.install(
        "slow.lua",
        r#"return { search = function(q) if q == "ab" then luacast.sleep(1500) end return { { title = "row " .. q } } end }"#,
    );
    launcher.send("toggle");
    launcher.type_text("a");
    let before = launcher.results("a").rows.len();
    launcher.type_text("ab");
    let typing = launcher.wait_for("the new search", |s| s.query == "ab");
    assert!(typing.searching && typing.rows.is_empty() && typing.shown == before, "{typing:?}");
    // The previous query's rows are only on show: Enter cannot run them.
    launcher.send("enter");
    assert!(launcher.snapshot().visible);
    let after = launcher.results("ab");
    assert_eq!(after.shown, after.rows.len());
}
