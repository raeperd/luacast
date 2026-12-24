// The line that stands where the list would be once a search has found nothing.

mod support;
use support::*;

// Only `row` finds a row, and every text of three letters or more takes a while.
const SLOW: &str = r#"return {
    view = { title = "Slow View" },
    search = function(q)
        if #q >= 3 then luacast.sleep(1000) end
        return q == "row" and { { title = "found" } } or {}
    end,
}"#;

#[test]
fn a_search_says_it_found_nothing_only_once_it_is_done() {
    let mut launcher = Launcher::builder().bundled(&[("slow.lua", SLOW)]).start();
    launcher.send("toggle");
    launcher.type_text("zzz");
    let searching = launcher.wait_for("the search", |s| s.query == "zzz" && s.searching);
    assert_eq!(searching.empty, None);
    assert_eq!(launcher.results("zzz").empty.as_deref(), Some("No results for “zzz”"));

    // Typing on keeps the line, as it keeps rows, until the next search answers.
    launcher.type_text("zzzz");
    let searching = launcher.wait_for("the next search", |s| s.query == "zzzz" && s.searching);
    assert_eq!(searching.empty.as_deref(), Some("No results for “zzz”"));
    assert_eq!(launcher.results("zzzz").empty.as_deref(), Some("No results for “zzzz”"));

    launcher.type_text("row");
    let found = launcher.results("row");
    assert_eq!((found.titles(), found.empty.as_deref()), (vec!["found"], None));
}

#[test]
fn a_view_opened_after_a_search_without_rows_starts_without_the_line() {
    let mut launcher = Launcher::builder()
        .bundled(&[("slow.lua", SLOW)])
        .config(r#"{ "hotkeys": { "ctrl+alt+shift+f19": { "open": "slow.lua" } } }"#)
        .start();
    launcher.send("toggle");
    launcher.type_text("zz");
    assert!(launcher.results("zz").empty.is_some());
    launcher.send("hotkey ctrl+alt+shift+f19");
    let opened = launcher.wait_for("the view", |s| s.view.is_some());
    assert_eq!(opened.empty, None);
    // With nothing typed there is nothing to name.
    assert_eq!(launcher.results("").empty, None);
    launcher.type_text("qq");
    assert_eq!(launcher.results("qq").empty.as_deref(), Some("No results for “qq”"));
}
