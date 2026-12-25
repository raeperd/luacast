// A slow extension, or one stuck in C code, which Lua cannot stop, leaves the others working.

mod support;

use support::*;

/// One `string.find` that outlasts any test.
const STUCK: &str = r#"local s = ("a"):rep(30000) s:find((".-"):rep(20) .. "b")"#;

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
