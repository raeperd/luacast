// What VoiceOver is told of the launcher, and what a click does in its menus.

mod support;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use serde_json::{Value, json};
use support::*;

const SQUARES: &str = r#"return {
  keyword = "square",
  view = { title = "Search Squares", layout = "grid", columns = 2, filters = { "All", "Odd" } },
  search = function(_, view)
    local rows = {}
    for i = 1, 4 do
      rows[i] = {
        title = "Square " .. i, glyph = "■", keep_open = true, run = function() end,
        actions = {
          { title = "Plain", keep_open = true, run = function() error("ran plain " .. i, 0) end },
          { title = "Guarded", keep_open = true, confirm = "Sure?", run = function() error("ran guarded " .. i, 0) end },
        },
      }
    end
    return rows
  end,
}"#;

#[test]
fn the_field_names_the_item_the_arrows_are_on_and_that_item_alone_is_selected() {
    let (mut launcher, mut inspector) = start("tree");
    launcher.type_text("cal");
    launcher.listed("Calendar");
    let first = inspector.active();
    assert_eq!(first["role"], "list-box-option");
    launcher.send("key down");
    launcher.wait_for("the second row", |s| s.selected == 1);
    assert_ne!(inspector.active()["name"], first["name"]);

    open_squares(&mut launcher);
    assert_eq!(inspector.active()["name"], "Square 1", "a cell is named by its title, not its glyph");
    launcher.send("key down");
    launcher.wait_for("the cell below", |s| s.selected == 2);
    assert_eq!(inspector.active()["name"], "Square 3");
    assert!(inspector.nodes().iter().any(|n| n["role"] == "button" && n["name"] == "Back"));

    launcher.send("key cmd+k");
    launcher.wait_for("the actions menu", |s| s.menu == Some(0));
    assert_eq!(inspector.active()["name"], "Plain");
    launcher.send("key escape");
    launcher.send("key cmd+p");
    launcher.send("key down");
    launcher.snapshot();
    assert_eq!(inspector.active()["name"], "Odd");
}

#[test]
fn a_click_on_a_menu_item_does_what_enter_does() {
    let (mut launcher, mut inspector) = start("click");
    open_squares(&mut launcher);
    launcher.send("key right");
    launcher.send("key cmd+k");
    let before = launcher.wait_for("the actions menu", |s| s.menu == Some(0)).runs_finished;
    inspector.click("action-0");
    let ran = launcher.ran(before);
    assert_eq!((ran.status.as_str(), ran.menu), ("Error in squares.lua: ran plain 2", None));

    launcher.send("key cmd+k");
    launcher.wait_for("the actions menu", |s| s.menu == Some(0));
    inspector.click("action-1");
    let asked = launcher.wait_for("the question", |s| s.confirming.as_deref() == Some("Sure?"));
    assert_eq!(asked.runs_finished, ran.runs_finished, "nothing runs before the answer");
    // Enter goes through the window, so it answers only if the click left the keyboard in the field.
    inspector.input(json!({ "t": 0, "type": "key", "name": "Enter" }));
    assert_eq!(launcher.ran(ran.runs_finished).status, "Error in squares.lua: ran guarded 2");

    launcher.send("key cmd+p");
    launcher.snapshot();
    inspector.click("filter-1");
    launcher.wait_for("the clicked filter", |s| s.view.as_ref().is_some_and(|v| v.filter == 1));
}

fn start(name: &str) -> (Launcher, Inspector) {
    let socket = std::env::temp_dir().join(format!("luacast-{name}-{}", std::process::id()));
    let mut launcher = Launcher::builder().bundled(&[("squares.lua", SQUARES)]).inspector(&socket).start();
    launcher.send("toggle");
    launcher.wait_for("the launcher to show", |s| s.visible);
    let stream = BufReader::new(UnixStream::connect(&socket).unwrap());
    (launcher, Inspector { stream, socket })
}

fn open_squares(launcher: &mut Launcher) {
    launcher.type_text("Search Squares");
    launcher.listed("Search Squares");
    launcher.send("enter");
    launcher.wait_for("the squares", |s| s.view.is_some() && s.rows.len() == 4);
}

struct Inspector {
    stream: BufReader<UnixStream>,
    socket: PathBuf,
}

impl Inspector {
    /// The item the search field names as active, checked to be the selected one of its list.
    fn active(&mut self) -> Value {
        let nodes = self.nodes();
        let field = nodes.iter().find(|n| n["key"] == "query").unwrap();
        assert_eq!(field["role"], "editable-combo-box");
        let active = &field["activeDescendant"];
        let list = nodes.iter().find(|n| n["key"] == field["controls"][0]).unwrap();
        let selected: Vec<_> =
            list["children"].as_array().unwrap().iter().filter(|n| has_state(n, "selected")).collect();
        assert_eq!(selected.iter().map(|n| &n["key"]).collect::<Vec<_>>(), [active]);
        selected[0].clone()
    }

    fn nodes(&mut self) -> Vec<Value> {
        // The frame that shows the last command's change.
        self.call("wait", json!({ "idle": true }));
        let mut nodes = vec![self.call("tree", json!({}))["tree"]["accessibility"].clone()];
        let mut next = 0;
        while next < nodes.len() {
            let children = nodes[next]["children"].as_array().cloned().unwrap_or_default();
            nodes.extend(children);
            next += 1;
        }
        nodes
    }

    fn click(&mut self, key: &str) {
        self.input(json!({ "t": 0, "type": "tap", "key": key }));
    }

    fn input(&mut self, event: Value) {
        self.call("input", json!({ "events": [event] }));
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(self.stream.get_mut(), "{request}").unwrap();
        let mut reply = String::new();
        self.stream.read_line(&mut reply).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply["error"].is_null(), "{method} {params}: {reply}");
        reply["result"].clone()
    }
}

impl Drop for Inspector {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.socket);
    }
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"].as_array().is_some_and(|states| states.iter().any(|s| s == state))
}
