// Tidying the clipboard history without leaving its view.

mod support;

use support::*;

#[test]
fn deleting_and_pinning_keep_the_view_open_and_a_row_selected() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("clipboard");
    // Two entries share a first line, and so a title.
    let texts = ["a", "same\n1", "b", "same\n2", "c", "d"];
    let entries: Vec<_> = texts.iter().map(|text| serde_json::json!({ "text": text, "at": 0 })).collect();
    std::fs::write(launcher.home.join("clipboard.json"), serde_json::to_vec(&entries).unwrap()).unwrap();
    launcher.send("toggle");
    launcher.type_text("clipboard history");
    launcher.listed("Clipboard History");
    launcher.send("enter");
    launcher.wait_for("the history view", |s| s.view.is_some() && s.rows.len() == 6);

    let mut act = |action: &str, titles: &[&str], selected: &str| {
        launcher.send(action);
        let s = launcher.wait_for(&format!("{titles:?} after {action}"), |s| !s.searching && s.titles() == titles);
        assert!(s.visible && s.view.is_some() && s.menu.is_none(), "{s:?}");
        let detail = s.rows[s.selected].detail.as_ref().unwrap();
        assert_eq!(detail.text.as_deref(), Some(selected), "after {action}: {s:?}");
    };
    let (pin, delete) = ("action 3", "action 4");
    act("next", &["a", "same", "b", "same", "c", "d"], "same\n1");
    act("next", &["a", "same", "b", "same", "c", "d"], "b");
    act("next", &["a", "same", "b", "same", "c", "d"], "same\n2");
    // The next entry takes the place of a deleted one, and the last when there is none.
    act(delete, &["a", "same", "b", "c", "d"], "c");
    act(delete, &["a", "same", "b", "d"], "d");
    act(delete, &["a", "same", "b"], "b");
    // The selection follows an entry to where pinning puts it.
    act(pin, &["b", "a", "same"], "b");
    act(pin, &["a", "same", "b"], "b");
}

#[test]
fn an_enter_right_after_a_delete_runs_no_other_row_of_the_same_title() {
    let mut launcher = Launcher::start();
    launcher.install(
        "twins.lua",
        r#"local texts, wait = { "one", "two" }, 0
        return {
            view = { title = "Twins", layout = "detail" },
            search = function()
                luacast.sleep(wait)
                local rows = {}
                for at, text in ipairs(texts) do
                    rows[at] = { title = "Same", detail = { text = text }, run = function() end, actions = {
                        { title = "Delete", keep_open = true, run = function()
                            table.remove(texts, at)
                            wait = 400
                            luacast.ui.refresh()
                        end },
                    } }
                end
                return rows
            end,
        }"#,
    );
    launcher.send("toggle");
    launcher.type_text("twins");
    launcher.listed("Twins");
    launcher.send("enter");
    launcher.wait_for("the view", |s| s.view.is_some() && s.rows.len() == 2);
    launcher.send("next");
    launcher.send("action 1");
    launcher.wait_for("the refresh", |s| s.searching && s.rows.is_empty());
    launcher.send("enter");
    let done = launcher.wait_for("the row left", |s| !s.searching && s.rows.len() == 1);
    // Running a row hides the launcher.
    assert!(done.visible, "{done:?}");
}
