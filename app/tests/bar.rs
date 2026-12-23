// The root search's bottom bar: the selected row's name, what Enter does, and the messages that take the name's place.

mod support;

use support::*;

fn bar(snapshot: &Snapshot) -> (&str, Option<&str>) {
    (&snapshot.bar, snapshot.enter_hint.as_deref())
}

#[test]
fn it_names_the_selected_app_and_says_enter_opens_it() {
    let mut launcher = Launcher::builder().every_bundled().start();
    launcher.send("toggle");
    launcher.type_text("cal");
    let snapshot = launcher.results("cal");
    assert_eq!(bar(&snapshot), (snapshot.rows[0].title.as_str(), Some("Open Application")));
    assert!(snapshot.actions_hint);
    launcher.send("next");
    let snapshot = launcher.wait_for("the second row", |s| s.selected == 1);
    assert_eq!(bar(&snapshot), (snapshot.rows[1].title.as_str(), Some("Open Application")));
}

#[test]
fn every_bundled_extension_says_what_enter_does() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for (query, source, primary) in [
        ("github.com", "browser", "Open Link"),
        ("2+2", "calculator", "Copy Answer"),
        ("emoji rocket", "emoji", "Paste"),
        ("blue", "settings", "Open in System Settings"),
        ("lock", "system", "Run System Action"),
        ("quit luacast", "app", "Run Command"),
        ("theme: dark", "app", "Apply Setting"),
        ("search files", "files", "Open Command"),
    ] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert!(
            snapshot.rows.iter().any(|r| r.source == source && r.primary.as_deref() == Some(primary)),
            "{query}: {snapshot:?}"
        );
        assert!(snapshot.rows.iter().all(|r| r.primary.is_some()), "{query}: {snapshot:?}");
    }
}

#[test]
fn a_row_that_does_not_say_what_enter_does_gets_no_enter_hint() {
    let mut launcher = Launcher::builder()
        .bundled(&[(
            "plain.lua",
            r#"return { search = function(q) return { { title = "plain " .. q }, { title = "empty " .. q, primary = "" } } end }"#,
        )])
        .start();
    launcher.send("toggle");
    launcher.type_text("xyz");
    let snapshot = launcher.results("xyz");
    assert_eq!(bar(&snapshot), ("plain xyz", None));
    launcher.send("next");
    let snapshot = launcher.wait_for("the second row", |s| s.selected == 1);
    assert_eq!(bar(&snapshot), ("empty xyz", None));
}

#[test]
fn a_search_with_no_rows_says_ready() {
    let mut launcher = Launcher::start();
    launcher.send("toggle");
    launcher.type_text("zzzzzz");
    let snapshot = launcher.results("zzzzzz");
    assert!(snapshot.rows.is_empty(), "{snapshot:?}");
    assert_eq!(bar(&snapshot), ("Ready", None));
}

#[test]
fn a_search_error_takes_the_rows_name_until_the_next_search() {
    let mut launcher = Launcher::builder()
        .bundled(&[(
            "broken.lua",
            r#"return { search = function(q) if q == "cal" then error("bad search") end return {} end }"#,
        )])
        .start();
    launcher.send("toggle");
    launcher.type_text("cal");
    let snapshot = launcher.wait_for("the error", |s| s.bar.starts_with("Error in broken.lua: ") && !s.searching);
    assert!(!snapshot.rows.is_empty(), "{snapshot:?}");
    launcher.type_text("calc");
    assert_eq!(launcher.results("calc").bar, "Calculator");
}

#[test]
#[ignore = "needs the desktop"]
fn a_shortcut_macos_refused_stays_named_beside_a_selected_row() {
    let config = r#"{ "hotkey": "alt+space" }"#;
    let mut holder = Launcher::builder().config(config).start();
    holder.wait_for("the hotkey", |s| s.hotkey.is_some());
    let mut launcher = Launcher::builder().config(config).start();
    launcher.send("toggle");
    launcher.type_text("calc");
    let snapshot = launcher.results("calc");
    assert_eq!(snapshot.rows[0].title, "Calculator");
    assert_eq!(snapshot.bar, r#"Error in config: hotkey "alt+space": shortcut is already registered"#);
}
