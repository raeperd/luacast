// An extension's view: a command row at the root opens it, and Esc or Backspace goes back.

mod support;

use support::*;

const NOTES: &str = r#"return {
  keyword = "note",
  keyword_only = true,
  view = { title = "Search Notes", placeholder = "Find a note…" },
  search = function(q, ctx)
    local where = ctx.view and "view" or "keyword"
    return { { title = where .. " [" .. q .. "]", primary = "Open Note", copy = q } }
  end,
}"#;

fn with_notes() -> Launcher {
    let mut launcher = Launcher::start();
    launcher.install("notes.lua", NOTES);
    launcher.send("toggle");
    launcher
}

fn open_notes(launcher: &mut Launcher) -> Snapshot {
    launcher.type_text("search no");
    let root = launcher.results("search no");
    let command = root.rows.iter().position(|r| r.title == "Search Notes").expect("the command row");
    for _ in 0..command {
        launcher.send("next");
    }
    launcher.send("enter");
    launcher.wait_for("the notes view", |s| s.view.is_some() && s.rows.first().is_some_and(|r| r.title == "view []"))
}

#[test]
fn the_root_lists_the_command_and_enter_opens_its_view() {
    let mut launcher = with_notes();
    let snapshot = open_notes(&mut launcher);
    let view = snapshot.view.as_ref().unwrap();
    assert_eq!((view.source.as_str(), view.title.as_str()), ("notes.lua", "Search Notes"));
    assert_eq!(view.placeholder, "Find a note…");
    assert_eq!(snapshot.query, "");
    assert!(snapshot.visible && snapshot.expanded);
    assert_eq!(snapshot.rows[0].primary.as_deref(), Some("Open Note"));
}

#[test]
fn typing_in_the_view_searches_only_its_extension() {
    let mut launcher = with_notes();
    open_notes(&mut launcher);
    launcher.type_text("groceries");
    let snapshot = launcher.results("groceries");
    assert_eq!(snapshot.titles(), ["view [groceries]"]);
}

#[test]
fn escape_goes_back_to_the_root_search_as_it_was_and_then_closes_the_launcher() {
    let mut launcher = with_notes();
    open_notes(&mut launcher);
    launcher.type_text("milk");
    launcher.results("milk");
    launcher.send("key escape");
    let snapshot = launcher.results("search no");
    assert!(snapshot.view.is_none() && snapshot.visible);
    assert!(snapshot.titles().contains(&"Search Notes"), "{snapshot:?}");
    launcher.send("key escape");
    launcher.wait_for("the launcher to close", |s| !s.visible);
}

#[test]
fn backspace_goes_back_only_once_the_query_is_empty() {
    let mut launcher = with_notes();
    open_notes(&mut launcher);
    launcher.type_text("m");
    launcher.results("m");
    launcher.send("key backspace");
    assert!(launcher.snapshot().view.is_some());
    launcher.type_text("");
    launcher.results("");
    launcher.send("key backspace");
    let snapshot = launcher.results("search no");
    assert!(snapshot.view.is_none());
}

#[test]
fn the_keyword_still_searches_from_the_root() {
    let mut launcher = with_notes();
    launcher.type_text("note milk");
    let snapshot = launcher.results("note milk");
    assert_eq!(snapshot.titles(), ["keyword [milk]"]);
    assert!(snapshot.view.is_none());
}

#[test]
fn a_row_run_in_the_view_ranks_higher_for_its_query_next_time() {
    let mut launcher = Launcher::start();
    launcher.install(
        "picks.lua",
        r#"return {
  keyword = "pick",
  keyword_only = true,
  view = { title = "Search Picks" },
  search = function(_, ctx)
    local function row(title, score)
      return { title = title, subtitle = tostring(ctx.picks.Beta or 0), score = score, keep_open = true, run = function() end }
    end
    return { row("Alpha", 60), row("Beta", 50) }
  end,
}"#,
    );
    launcher.send("toggle");
    launcher.type_text("search pi");
    launcher.results("search pi");
    launcher.send("enter");
    launcher.wait_for("the view", |s| s.view.is_some() && s.titles() == ["Alpha", "Beta"]);
    launcher.type_text("term");
    assert_eq!(launcher.results("term").titles(), ["Alpha", "Beta"]);
    let after = launcher.snapshot().runs_finished;
    launcher.send("next");
    launcher.send("enter");
    launcher.ran(after);
    launcher.type_text("other");
    launcher.results("other");
    launcher.type_text("term");
    let snapshot = launcher.results("term");
    assert_eq!(snapshot.titles(), ["Beta", "Alpha"]);
    assert_ne!(snapshot.rows[0].subtitle, "0", "the extension gets the boosts");
}

#[test]
fn a_grid_puts_as_many_cells_on_a_line_as_its_view_declares() {
    let mut launcher = Launcher::start();
    launcher.install(
        "squares.lua",
        r#"return {
  keyword = "square",
  keyword_only = true,
  view = { title = "Search Squares", layout = "grid", columns = 3 },
  search = function()
    local rows = {}
    for i = 1, 9 do rows[i] = { title = tostring(i), section = i <= 4 and "Low" or "High", copy = "" } end
    return rows
  end,
}"#,
    );
    launcher.send("toggle");
    launcher.type_text("search sq");
    launcher.results("search sq");
    launcher.send("enter");
    launcher.wait_for("the squares", |s| s.view.is_some() && s.rows.len() == 9);
    // Low is 1 2 3 / 4 and High is 5 6 7 / 8 9.
    for (key, selected) in [("right", 1), ("down", 3), ("down", 4), ("down", 7), ("up", 4)] {
        launcher.send(&format!("key {key}"));
        launcher.wait_for(&format!("cell {selected}"), |s| s.selected == selected);
    }
}
