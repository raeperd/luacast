// A slow extension, or one stuck in C code, which Lua cannot stop, leaves the others working.

mod support;

use std::process::Command;
use std::time::Duration;

use support::*;

/// One `string.find` that outlasts any test.
const STUCK: &str = r#"local s = ("a"):rep(30000) s:find((".-"):rep(20) .. "b")"#;

/// Lists every extension as `<name>=<status>` for the keyword `list`.
const LIST: &str = r#"return { keyword = "list", keyword_only = true, search = function()
  local rows = {}
  for _, ext in ipairs(luacast.extensions()) do rows[#rows + 1] = { title = ext.name .. "=" .. ext.status } end
  return rows
end }"#;

/// A second past the five a load or a search may take, and some for a busy machine.
const GIVEN_UP: Duration = Duration::from_secs(12);

fn listed_as(launcher: &mut Launcher, entry: &str) {
    launcher.type_text("list");
    launcher.listed(entry);
    launcher.type_text("");
}

#[test]
fn a_file_saved_while_another_is_stuck_loads_at_once() {
    let mut launcher = Launcher::start();
    std::fs::write(launcher.extensions().join("0hang.lua"), STUCK).unwrap();
    launcher.install("echo.lua", &echo("row"));
    launcher.type_text("one");
    assert_eq!(launcher.results("one").titles(), ["row one"]);

    launcher.install("0hang.lua", &echo("fixed"));
    launcher.type_text("two");
    assert_eq!(launcher.results("two").titles(), ["fixed two", "row two"]);
}

#[test]
fn a_slow_query_hook_does_not_hold_the_rows_back() {
    let mut launcher = Launcher::start();
    launcher.install("slow.lua", "return { query = function(q) luacast.sleep(3000) return 'late' end }");
    launcher.install("echo.lua", &echo("row"));
    launcher.type_text("one");
    let first = launcher.listed("row one").first_row_ms.unwrap();
    assert!(first < 2000., "the rows took {first} ms");
}

#[test]
fn an_extension_stuck_while_loading_is_reported_and_its_fixed_file_loads() {
    let hang = format!("{STUCK}\nreturn {{ search = function() return {{}} end }}");
    let mut launcher = Launcher::builder().bundled(&[("0hang.lua", &hang), ("list.lua", LIST)]).start();
    launcher.status("0hang.lua is not responding", 0);
    listed_as(&mut launcher, "0hang.lua=not responding");
    launcher.type_text("calc");
    assert_eq!(launcher.results("calc").titles(), ["Calculator"]);

    launcher.install("0hang.lua", &echo("fixed"));
    launcher.type_text("one");
    assert_eq!(launcher.results("one").titles(), ["fixed one"]);
    listed_as(&mut launcher, "0hang.lua=ready");
}

#[test]
fn a_stuck_query_hook_is_left_out_of_later_searches() {
    let mut launcher = Launcher::start();
    launcher.install("list.lua", LIST);
    launcher.install("echo.lua", &echo("row"));
    launcher.install("hook.lua", &format!("return {{ query = function(q) if q == 'hang' then {STUCK} end end }}"));
    launcher.type_text("hang");
    launcher.listed("row hang");
    let after = launcher.snapshot().status_events;
    launcher.wait_within(GIVEN_UP, "the search to end without the stuck extension", |s| !s.searching);
    launcher.status("hook.lua is not responding", after);
    launcher.type_text("one");
    assert_eq!(launcher.results("one").titles(), ["row one"]);
    listed_as(&mut launcher, "hook.lua=not responding");
}

#[test]
fn a_stuck_extension_does_not_hold_the_web_row_back_for_good() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("web");
    launcher.install(
        "hang.lua",
        &format!("return {{ search = function(q) if q == 'hang' then {STUCK} end return {{}} end }}"),
    );
    launcher.type_text("hang");
    let web = launcher.wait_within(GIVEN_UP, "the web row", |s| !s.rows.is_empty());
    assert_eq!((web.titles(), web.searching), (vec!["Search the web for “hang”"], false));
    assert_eq!(web.status, "hang.lua is not responding");
    // It is left out now, so nothing holds the row back again.
    launcher.type_text("zzz");
    let settled = launcher.results("zzz");
    assert_eq!(settled.titles(), ["Search the web for “zzz”"]);
    assert!(settled.settled_ms.unwrap() < 1000., "{settled:?}");
}

#[test]
fn an_extension_that_answers_after_all_is_searched_again() {
    let mut launcher = Launcher::start();
    launcher.install("list.lua", LIST);
    // Opening a pipe waits, in C code too, until something opens its other end.
    let pipe = launcher.home.join("pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    launcher.install(
        "long.lua",
        &format!(
            r#"return {{ search = function(q)
                 if q == "long" then io.open({pipe:?}):close() end
                 return {{ {{ title = "searched " .. q }} }}
               end }}"#
        ),
    );
    launcher.type_text("long");
    launcher.wait_within(GIVEN_UP, "the status to say so", |s| s.status == "long.lua is not responding");
    std::fs::write(&pipe, "").unwrap();
    launcher.wait_within(GIVEN_UP, "the call to return", |s| s.status == "Ready");
    listed_as(&mut launcher, "long.lua=ready");
    launcher.type_text("one");
    assert_eq!(launcher.results("one").titles(), ["searched one"]);
}
