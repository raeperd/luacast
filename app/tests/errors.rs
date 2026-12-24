// What the launcher says about a mistake in an extension: the author's own file and line.

mod support;
use support::*;

#[test]
fn a_mistake_in_a_search_is_reported_at_the_line_that_makes_it() {
    let mut launcher = Launcher::start();
    for (name, body, expected) in [
        ("untitled.lua", "{ {title = q},\n {name = q} }", "4: row 2 has no `title`, but an unknown field `name`"),
        (
            "typo.lua",
            "{\n {title = q, subtitel = q} }",
            "4: row 1 has an unknown field `subtitel`, did you mean `subtitle`?",
        ),
        ("one.lua", "{ title = q }", "2: `search` returned one row, not a list of rows"),
        ("text.lua", "q", "2: `search` returned a string, not a list of rows"),
        ("score.lua", "{ { title = q,\n score = 'high' } }", "4: the `score` of row 1 is a string, not a number"),
        (
            "action.lua",
            "{ { title = q,\n actions = { { titel = q } } } }",
            "4: action 1 of row 1 has no `title`, but an unknown field `titel`, did you mean `title`?",
        ),
        ("nil.lua", "{ { title = q.items.name } }", "3: attempt to index a nil value (field 'items')"),
        ("json.lua", "{ luacast.json.decode('<html>') }", "3: invalid JSON at byte 1"),
        ("deep.lua", "(function() local function f() return 1 + f() end return f() end)()", "3: stack overflow"),
        ("raised.lua", "error('no network', 0)", "no network"),
    ] {
        let keyword = name.trim_end_matches(".lua");
        let source = format!(
            "return {{ keyword = '{keyword}', keyword_only = true,\nsearch = function(q)\nreturn {body}\nend }}"
        );
        launcher.install(name, &source);
        let after = launcher.snapshot().status_events;
        launcher.type_text(&format!("{keyword} x"));
        let position = if expected.starts_with(char::is_numeric) { format!("{name}:") } else { String::new() };
        let status = launcher.status("Error in", after).status;
        assert!(status.starts_with(&format!("Error in {name}: {position}{expected}")), "{status}");
    }
}

#[test]
fn an_unknown_field_leaves_the_rows_listed_and_is_reported_once_per_load() {
    let mut launcher = Launcher::start();
    let source = "return { search = function(q) return { { title = 'row ' .. q, onclick = q } } end }";
    launcher.install("odd.lua", source);
    let after = launcher.snapshot().status_events;
    launcher.type_text("one");
    launcher.status("Error in odd.lua: odd.lua:1: row 1 has an unknown field `onclick`", after);
    launcher.listed("row one");
    launcher.type_text("two");
    launcher.listed("row two");
    assert_eq!(launcher.results("two").status_events, after + 1);
}

#[test]
fn an_unknown_field_of_the_returned_table_is_reported_when_it_loads() {
    let mut launcher = Launcher::start();
    let after = launcher.snapshot().status_events;
    let staged = launcher.home.join("slow.lua");
    std::fs::write(&staged, "return {\n debounse = 100,\n search = function() return {} end }").unwrap();
    std::fs::rename(staged, launcher.extensions().join("slow.lua")).unwrap();
    assert_eq!(
        launcher.status("Error in", after).status,
        "Error in slow.lua: slow.lua:2: the returned table has an unknown field `debounse`, did you mean `debounce`?"
    );
}

#[test]
fn an_extension_that_does_not_load_is_still_reported_once_the_app_has_started() {
    let mut launcher = Launcher::builder().bundled(&[("syntax.lua", "return {\n search = function( end }")]).start();
    let status = launcher.snapshot().status;
    assert!(status.starts_with("Error in syntax.lua: syntax.lua:2: "), "{status}");
}

#[test]
fn an_extension_that_answers_after_all_does_not_hide_the_error_of_another() {
    let pipe = std::env::temp_dir().join(format!("luacast-errors-{}", std::process::id()));
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    // Opening a pipe waits in C code, where Lua cannot stop it, until something opens its other end.
    let long =
        format!("return {{ search = function(q) if q == 'long' then io.open({pipe:?}):close() end return {{}} end }}");
    let mut launcher = Launcher::builder()
        .bundled(&[("long.lua", &long), ("syntax.lua", "return {\n search = function( end }")])
        .start();
    let wait = std::time::Duration::from_secs(12);
    launcher.type_text("long");
    launcher.wait_within(wait, "the status to say so", |s| s.status == "long.lua is not responding");
    std::fs::write(&pipe, "").unwrap();
    launcher
        .wait_within(wait, "the error to come back", |s| s.status.starts_with("Error in syntax.lua: syntax.lua:2: "));
    std::fs::remove_file(pipe).unwrap();
}
