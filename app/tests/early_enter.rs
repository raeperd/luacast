// An Enter pressed before the search has finished is kept, and runs the row the finished search lists.

mod support;

use support::*;

/// Each query's rows arrive `<ms>` after it: the query is `<ms> <word>`. A row copies its title.
const TIMED: &str = r#"return { search = function(q)
    local ms, word = q:match("^(%d+) (%a+)$")
    if not ms then return { { title = "typing", copy = "typing" } } end
    luacast.sleep(tonumber(ms))
    return {
        { title = "top " .. word, copy = "top " .. word, score = 200, confirm = word == "ask" and "Run it?" or nil },
        { title = "second " .. word, copy = "second " .. word, score = 150 },
    }
end }"#;

/// The launcher with `query` typed over the rows of another one, and nothing found for it yet.
fn typed(extensions: &[(&str, &str)], query: &str) -> Launcher {
    let mut launcher = Launcher::start();
    for (name, source) in extensions {
        launcher.install(name, source);
    }
    set_clipboard("");
    launcher.send("toggle");
    launcher.type_text("x");
    launcher.listed("typing");
    launcher.type_text(query);
    launcher
}

#[test]
fn an_early_enter_runs_the_new_top_row() {
    let _saved = SavedClipboard::save();
    let mut launcher = typed(&[("timed.lua", TIMED)], "300 one");
    launcher.send("enter");
    let waiting = launcher.snapshot();
    assert!(waiting.visible && waiting.rows.is_empty(), "{waiting:?}");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the copy", || clipboard() == "top one");
}

#[test]
fn an_early_enter_waits_for_a_better_row_from_a_slower_extension() {
    let _saved = SavedClipboard::save();
    let fast = r#"return { search = function(q) return { { title = "fast", copy = "fast", score = 100 } } end }"#;
    let mut launcher = typed(&[("timed.lua", TIMED), ("fast.lua", fast)], "500 one");
    launcher.send("enter");
    let partial = launcher.listed("fast");
    assert!(partial.visible && partial.searching, "{partial:?}");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the copy", || clipboard() == "top one");
}

#[test]
fn rows_still_arriving_run_once_there_was_time_to_read_them() {
    let _saved = SavedClipboard::save();
    let fast = r#"return { search = function(q) return { { title = "fast", copy = "fast", score = 100 } } end }"#;
    let mut launcher = typed(&[("timed.lua", TIMED), ("fast.lua", fast)], "600 one");
    while launcher.snapshot().rows.is_empty() {}
    launcher.send("enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the finished list's top row", || clipboard() == "top one");

    launcher.send("toggle");
    launcher.type_text("3000 two");
    launcher.listed("fast");
    std::thread::sleep(std::time::Duration::from_millis(200));
    launcher.send("enter");
    let hidden = launcher.wait_for("the launcher to hide", |s| !s.visible);
    assert!(hidden.searching, "{hidden:?}");
    wait_until("the row on screen", || clipboard() == "fast");
}

#[test]
fn an_early_enter_pressed_twice_asks_but_does_not_approve() {
    let _saved = SavedClipboard::save();
    let mut launcher = typed(&[("timed.lua", TIMED)], "300 ask");
    launcher.send("enter");
    let asking = launcher.wait_for("the question", |s| s.confirming.as_deref() == Some("Run it?"));
    assert!(asking.visible);
    for enter in ["enter", "key enter"] {
        launcher.send(enter);
        let asking = launcher.snapshot();
        assert!(asking.visible && asking.confirming.is_some() && asking.runs_finished == 0, "{asking:?}");
    }

    std::thread::sleep(std::time::Duration::from_millis(1100));
    launcher.send("key enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the copy", || clipboard() == "top ask");
}

#[test]
fn another_key_an_edit_a_reopen_or_a_chosen_action_leaves_nothing_to_run() {
    let _saved = SavedClipboard::save();
    let mut launcher = typed(&[("timed.lua", TIMED)], "0 one");
    for keys in [
        &["enter", "key down"][..],
        &["enter", "type 300 two"],
        &["enter", "key escape", "toggle", "type 300 two"],
        // The one row there is keeps selected, though the user asked for the next.
        &["key down", "enter"],
        &["key cmd+enter"],
    ] {
        launcher.type_text("x");
        launcher.listed("typing");
        launcher.type_text("300 one");
        keys.iter().for_each(|key| launcher.send(key));
        let done = launcher.wait_for("the new rows", |s| !s.searching && s.shown == 2 && s.settled_ms.is_some());
        assert!(done.visible && done.runs_finished == 0, "{keys:?}: {done:?}");
    }
    assert_eq!(clipboard(), "");
}

#[test]
fn an_enter_the_search_answers_too_late_is_forgotten() {
    let _saved = SavedClipboard::save();
    let mut launcher = typed(&[("timed.lua", TIMED)], "1500 one");
    launcher.send("enter");
    let late = launcher.listed("top one");
    assert!(late.visible && !late.searching, "{late:?}");
    assert_eq!(clipboard(), "");
}

#[test]
fn enter_while_its_extension_loads_again_runs_the_new_row() {
    let _saved = SavedClipboard::save();
    let mut launcher = typed(&[("timed.lua", TIMED)], "0 one");
    launcher.listed("top one");
    // The file says on its first line that it is loading, then takes its time.
    let slow = format!(
        "io.open(luacast.dir .. '/loading', 'w'):close()\nluacast.sleep(400)\n{}",
        TIMED.replace("copy = \"top \"", "copy = \"new top \"")
    );
    let staged = launcher.home.join("timed.lua");
    std::fs::write(&staged, slow).unwrap();
    std::fs::rename(staged, launcher.extensions().join("timed.lua")).unwrap();
    let loading = launcher.home.join("loading");
    wait_until("the extension to load again", || loading.exists());
    launcher.send("enter");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the copy", || clipboard() == "new top one");
}
