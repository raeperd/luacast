// `luacast try <file.lua> "<query>"`: one search of one extension, without the launcher.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// A home folder of its own, whose `.luacast` holds what the user would have there.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("luacast-try-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(home.join(".luacast/data")).unwrap();
        std::fs::write(home.join(".luacast/config.json"), r#"{ "city": "Seoul" }"#).unwrap();
        std::fs::write(home.join(".luacast/data/try.json"), r#"{ "count": 1 }"#).unwrap();
        Self(home)
    }

    /// Runs `source` as `try.lua` and returns the exit status, the JSON on stdout and stderr.
    fn run(&self, source: &str, query: &str) -> (Option<i32>, Value, String) {
        let file = self.0.join("try.lua");
        std::fs::write(&file, source).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_luacast"));
        command.args(["try", file.to_str().unwrap(), query]).env("HOME", &self.0).env_remove("LUACAST_DATA_DIR");
        let output = command.output().unwrap();
        (
            output.status.code(),
            serde_json::from_slice(&output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        if entry.is_dir() {
            found.extend(files(&entry))
        } else {
            found.push((entry.clone(), std::fs::read(entry).unwrap()))
        }
    }
    found.sort();
    found
}

#[test]
fn it_prints_the_rows_and_the_effects_and_leaves_the_users_folder_alone() {
    let home = Home::new("effects");
    let before = files(&home.0.join(".luacast"));
    let (status, printed, stderr) = home.run(
        r#"return { keyword = "go", keyword_only = true, search = function(q, ctx)
            print("searching", q)
            luacast.clipboard.write("copied")
            luacast.open("https://example.com")
            luacast.notify("told")
            luacast.config.theme = "light"
            local count = luacast.store.update("count", function(n) return n + 1 end)
            local answer = luacast.confirm("Sure?")
            local out = luacast.exec("/bin/echo", { "ran" })
            return { { title = ctx.trigger .. " " .. q .. " in " .. luacast.config.city,
                subtitle = count .. " " .. tostring(answer) .. " " .. out:sub(1, 3) } }
        end }"#,
        "go north",
    );
    assert_eq!((status, stderr.as_str()), (Some(0), "searching\tnorth\n"));
    assert_eq!(printed["rows"][0]["title"], "go north in Seoul");
    assert_eq!(printed["rows"][0]["subtitle"], "2 false ran");
    assert_eq!(
        printed["effects"],
        json!([
            { "kind": "clipboard", "text": "copied", "paste": false },
            { "kind": "open", "target": "https://example.com" },
            { "kind": "notify", "message": "told" },
            { "kind": "config_set", "key": "theme", "value": "light" },
            { "kind": "store", "values": { "count": 2 } },
            { "kind": "confirm", "message": "Sure?" },
        ])
    );
    assert_eq!(files(&home.0.join(".luacast")), before);
}

#[test]
fn an_error_comes_with_its_traceback_and_a_failing_status() {
    let home = Home::new("error");
    let (status, printed, stderr) = home.run(
        "local function parse(body)\n  return body.items.name\nend\nreturn { search = function(q)\n  print('before')\n  local name = parse({})\n  return { { title = name } }\nend }",
        "x",
    );
    assert_eq!((status, &printed), (Some(1), &json!({ "rows": [], "effects": [] })));
    assert_eq!(
        stderr,
        "before\nError in try.lua: try.lua:2: attempt to index a nil value (field 'items')\nstack traceback:\n\ttry.lua:2: in upvalue 'parse'\n\ttry.lua:6: in field 'search'\n"
    );
}

#[test]
fn an_unknown_field_fails_with_the_rows_printed() {
    let home = Home::new("unknown");
    let source = "return { debounse = 1, search = function(q) return { { title = q, subtitel = q } } end }";
    let (status, printed, stderr) = home.run(source, "x");
    assert_eq!((status, &printed["rows"][0]["title"]), (Some(1), &json!("x")));
    assert!(stderr.contains("`debounse`") && stderr.contains("`subtitel`"), "{stderr}");
}

#[test]
fn a_query_that_does_not_reach_the_search_says_so() {
    let home = Home::new("keyword");
    let source = r#"return { keyword = "go", keyword_only = true, search = function() return {} end }"#;
    let (status, _, stderr) = home.run(source, "north");
    assert_eq!(status, Some(1));
    assert!(stderr.contains(r#"`search` is not called without its keyword: "north", keywords ["go"]"#), "{stderr}");
}

#[test]
fn a_call_that_lua_cannot_stop_ends_the_command() {
    let home = Home::new("stuck");
    let source = r#"return { search = function() return ("a"):rep(30000):find((".-"):rep(20) .. "b") end }"#;
    let (status, printed, stderr) = home.run(source, "x");
    assert_eq!((status, &printed["rows"]), (Some(1), &json!([])));
    assert!(stderr.starts_with("Error in try.lua: not responding"), "{stderr}");
}

#[test]
fn a_query_hook_that_a_search_does_not_wait_for_says_so() {
    let home = Home::new("slow");
    let source = "return { query = function(q) luacast.sleep(300) return q end, search = function() return {} end }";
    let (status, _, stderr) = home.run(source, "x");
    assert_eq!(status, Some(1));
    assert!(stderr.contains("and a search waits 200ms for it"), "{stderr}");
}
