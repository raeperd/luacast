mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use support::*;

#[test]
#[should_panic(expected = "unknown control command: togle now")]
fn an_unknown_control_command_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("togle now");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: action abc")]
fn an_action_that_is_not_a_number_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("action abc");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: action 2")]
fn an_action_the_selected_row_does_not_have_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.install("drop.lua", &echo("dropped"));
    launcher.send("toggle");
    launcher.type_text("one");
    launcher.listed("dropped one");
    launcher.send("action 2");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: hotkey ctrl+alt+shift+3")]
fn a_hotkey_the_config_does_not_have_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("hotkey ctrl+alt+shift+3");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: key dwon")]
fn a_key_that_is_not_named_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("key dwon");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: key ctl+n")]
fn a_key_with_an_unknown_modifier_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("key ctl+n");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: toggle now")]
fn an_argument_to_a_command_that_takes_none_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("toggle now");
    launcher.snapshot();
}

#[test]
#[should_panic(expected = "bad control argument: drag 140")]
fn a_drag_that_is_not_two_numbers_fails_the_test_at_the_next_snapshot() {
    let mut launcher = Launcher::start();
    launcher.send("drag 140");
    launcher.snapshot();
}

#[test]
fn a_dropped_extension_shows_results() {
    let mut launcher = Launcher::start();
    launcher.install("drop.lua", &echo("dropped"));
    launcher.type_text("one");
    launcher.listed("dropped one");
}

#[test]
fn editing_an_extension_changes_the_next_search() {
    let mut launcher = Launcher::start();
    launcher.install("edit.lua", &echo("before"));
    launcher.type_text("two");
    launcher.listed("before two");
    launcher.install("edit.lua", &echo("after"));
    launcher.type_text("three");
    launcher.listed("after three");
}

#[test]
fn a_broken_extension_shows_an_error_leaves_others_working_and_recovers() {
    let mut launcher = Launcher::start();
    launcher.install("good.lua", &echo("good"));
    let after = launcher.snapshot().status_events;
    std::fs::write(launcher.home.join("broken.lua"), "return {").unwrap();
    std::fs::rename(launcher.home.join("broken.lua"), launcher.extensions().join("broken.lua")).unwrap();
    launcher.status("Error in broken.lua", after);
    launcher.type_text("four");
    launcher.listed("good four");
    launcher.install("broken.lua", &echo("fixed"));
    launcher.type_text("five");
    launcher.wait_for("both results", |s| s.titles().contains(&"good five") && s.titles().contains(&"fixed five"));
}

#[test]
fn an_error_while_searching_names_the_extension() {
    let mut launcher = Launcher::start();
    launcher.install("fails.lua", r#"return { search = function(q) error("no network") end }"#);
    let after = launcher.snapshot().status_events;
    launcher.type_text("six");
    let failed = launcher.status("Error in fails.lua", after);
    assert!(failed.status.contains("no network"), "{}", failed.status);
}

#[test]
fn deleting_an_extension_removes_its_results() {
    let mut launcher = Launcher::start();
    launcher.install("gone.lua", &echo("gone"));
    launcher.install("stays.lua", &echo("stays"));
    launcher.type_text("six");
    launcher.listed("gone six");
    launcher.uninstall("gone.lua");
    launcher.type_text("seven");
    assert_eq!(launcher.results("seven").titles(), ["stays seven"]);
}

#[test]
fn a_query_hook_rewrites_the_search_for_other_extensions() {
    let mut launcher = Launcher::start();
    launcher.install("alias.lua", r#"return { query = function(q) if q == "삼전" then return "삼성전자" end end }"#);
    launcher.install("echo.lua", &echo("echo"));
    launcher.type_text("삼전");
    launcher.listed("echo 삼성전자");
}

#[test]
fn a_keyword_runs_only_the_matching_source() {
    let mut launcher = Launcher::start();
    launcher.install("all.lua", &echo("all"));
    launcher.install(
        "stock.lua",
        r#"return { keyword = "stock", search = function(q) return { { title = "stock " .. q } } end }"#,
    );
    launcher.type_text("stock 삼성");
    assert_eq!(launcher.results("stock 삼성").titles(), ["stock 삼성"]);
}

#[test]
fn a_keyword_only_extension_is_not_called_on_a_plain_search() {
    let mut launcher = Launcher::start();
    let log = launcher.home.join("called.log");
    launcher.install("all.lua", &echo("all"));
    launcher.install(
        "only.lua",
        &format!(
            r#"return {{ keyword = "only", keyword_only = true, search = function(q)
                 local log = io.open({log:?}, "a") log:write(q, "\n") log:close()
                 return {{ {{ title = "only " .. q }} }}
               end }}"#
        ),
    );
    launcher.type_text("plain");
    assert_eq!(launcher.results("plain").titles(), ["all plain"]);
    launcher.type_text("only this");
    assert_eq!(launcher.results("only this").titles(), ["only this"]);
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "this\n");
}

#[test]
fn a_folder_extension_can_require_its_own_modules() {
    let mut launcher = Launcher::start();
    let staged = launcher.home.join("greeter");
    std::fs::create_dir_all(staged.join("lib")).unwrap();
    std::fs::write(staged.join("lib/greeting.lua"), r#"return { greet = function(q) return "greeted " .. q end }"#)
        .unwrap();
    std::fs::write(
        staged.join("init.lua"),
        r#"local greeting = require("lib.greeting")
           return { search = function(q) return { { title = greeting.greet(q) } } end }"#,
    )
    .unwrap();
    launcher.move_in(&staged, "greeter");
    launcher.type_text("eight");
    launcher.listed("greeted eight");
}

#[test]
fn an_extension_can_fetch_json_over_http() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap();
            let path = String::from_utf8_lossy(&request[..read]).split(' ').nth(1).unwrap_or_default().to_string();
            let body = serde_json::json!({ "items": [{ "name": format!("fetched {path}") }] }).to_string();
            let response =
                format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let mut launcher = Launcher::start();
    launcher.install(
        "fetch.lua",
        &format!(
            r#"return {{ search = function(q)
                 local body, status = luacast.http.get("http://127.0.0.1:{port}/?q=" .. luacast.url.encode(q))
                 local item = luacast.json.decode(body).items[1]
                 return {{ {{ title = item.name .. " " .. status }} }}
               end }}"#
        ),
    );
    launcher.type_text("삼성 전자");
    launcher.listed("fetched /?q=%EC%82%BC%EC%84%B1%20%EC%A0%84%EC%9E%90 200");
}

#[test]
fn a_fast_source_shows_before_a_slow_one_finishes() {
    let mut launcher = Launcher::start();
    launcher.install("fast.lua", &echo("fast"));
    launcher.install(
        "slow.lua",
        r#"return { search = function(q) luacast.sleep(2000) return { { title = "slow " .. q } } end }"#,
    );
    launcher.type_text("nine");
    assert!(!launcher.listed("fast nine").titles().contains(&"slow nine"));
    launcher.listed("slow nine");
}

#[test]
fn typing_on_cancels_earlier_searches_without_reporting_an_error() {
    let mut launcher = Launcher::start();
    let log = launcher.home.join("cancelled.log");
    launcher.install(
        "cancel.lua",
        &format!(
            r#"return {{ search = function(q, ctx)
                 if not luacast.sleep(800) then
                   local log = io.open({log:?}, "a") log:write(q, "\n") log:close()
                   return {{}}
                 end
                 return {{ {{ title = "cancel " .. q }} }}
               end }}"#
        ),
    );
    for query in ["t", "te", "ten"] {
        launcher.type_text(query);
    }
    let finished = launcher.results("ten");
    assert_eq!(finished.titles(), ["cancel ten"]);
    assert!(finished.status.starts_with("Loaded cancel.lua"), "{}", finished.status);
    // A search that was already stale when its turn came is skipped without running.
    let cancelled = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(cancelled.lines().all(|query| query == "t" || query == "te"), "{cancelled:?}");
}

#[test]
fn a_busy_loop_stops_when_the_user_types_again() {
    let mut launcher = Launcher::start();
    launcher.install(
        "spin.lua",
        r#"return { search = function(q) if q == "spin" then while true do end end return { { title = "ok " .. q } } end }"#,
    );
    launcher.type_text("spin");
    thread::sleep(Duration::from_millis(200));
    launcher.type_text("after");
    let finished = launcher.results("after");
    assert_eq!(finished.titles(), ["ok after"]);
    assert!(finished.status.starts_with("Loaded spin.lua"), "{}", finished.status);
}

#[test]
fn a_stopped_search_keeps_what_the_extension_remembers() {
    let mut launcher = Launcher::start();
    let spinning = launcher.home.join("spinning");
    launcher.install(
        "count.lua",
        &format!(
            r#"local searches = 0
               return {{ search = function(q)
                 searches = searches + 1
                 if q == "spin" then
                   io.open({spinning:?}, "w"):close()
                   -- A loop that catches the error that stops it has to end as well.
                   while true do pcall(function() while true do end end) end
                 end
                 return {{ {{ title = "search " .. searches }} }}
               end }}"#
        ),
    );
    launcher.type_text("spin");
    wait_until("the search to spin", || spinning.exists());
    launcher.type_text("after");
    assert_eq!(launcher.results("after").titles(), ["search 2"]);
}

#[test]
fn a_search_out_of_time_ends_and_keeps_what_the_extension_remembers() {
    let mut launcher = Launcher::start();
    launcher.install(
        "slow.lua",
        r#"local searches = 0
           return { search = function(q)
             searches = searches + 1
             if q == "slow" then
               pcall(luacast.sleep, 60000)
               while true do end
             end
             return { { title = "search " .. searches } }
           end }"#,
    );
    launcher.type_text("slow");
    // The app gives a search 5 seconds.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !launcher.snapshot().status.contains("slow.lua: timed out after 5s") {
        assert!(Instant::now() < deadline, "the search did not run out of time");
        thread::sleep(Duration::from_millis(50));
    }
    launcher.type_text("after");
    assert_eq!(launcher.results("after").titles(), ["search 2"]);
}

#[test]
fn a_program_an_extension_runs_stops_when_the_user_types_again() {
    let mut launcher = Launcher::start();
    let caught = launcher.home.join("caught");
    launcher.install(
        "wait.lua",
        &format!(
            r#"return {{ search = function(q)
                 if q == "wait" then
                   pcall(luacast.exec, "/bin/sh", {{ "-c", "sleep 61.23; true" }})
                   io.open({caught:?}, "w"):close()
                 end
                 return {{ {{ title = "ok " .. q }} }}
               end }}"#
        ),
    );
    // The shell is the program and `sleep` one it started: both have to go.
    let sleeping = || Command::new("pgrep").args(["-f", "sleep 61.23"]).output().unwrap().status.success();
    launcher.type_text("wait");
    wait_until("the program to start", sleeping);
    launcher.type_text("after");
    assert_eq!(launcher.results("after").titles(), ["ok after"]);
    wait_until("the program to stop", || !sleeping());
    assert!(!caught.exists(), "the search went on after it caught the error that stopped it");
}

#[test]
fn a_sleeping_search_is_told_when_the_user_has_typed_again() {
    let mut launcher = Launcher::start();
    let log = launcher.home.join("stale.log");
    launcher.install(
        "stale.lua",
        &format!(
            r#"return {{ search = function(q)
                 if q == "first" and not luacast.sleep(5000) then io.open({log:?}, "a"):close() end
                 return {{ {{ title = q }} }}
               end }}"#
        ),
    );
    launcher.type_text("first");
    thread::sleep(Duration::from_millis(100));
    launcher.type_text("then");
    assert_eq!(launcher.results("then").titles(), ["then"]);
    assert!(log.exists(), "the stale search was not told that it was cancelled");
}

#[test]
fn an_extension_cannot_quit_the_app() {
    let mut launcher = Launcher::start();
    launcher.install("quit.lua", r#"return { search = function(q) os.exit(1) end }"#);
    let after = launcher.snapshot().status_events;
    launcher.type_text("bye");
    let failed = launcher.status("Error in quit.lua", after);
    assert!(failed.status.contains("exit"), "{}", failed.status);
}

#[test]
fn an_extension_cannot_start_a_program_outside_luacast_exec() {
    let mut launcher = Launcher::start();
    launcher.install(
        "programs.lua",
        r#"return { search = function(q)
             if q == "execute" then os.execute("true") else io.popen("true") end
           end }"#,
    );
    for removed in ["execute", "popen"] {
        let after = launcher.snapshot().status_events;
        launcher.type_text(removed);
        let failed = launcher.status("Error in programs.lua", after);
        assert!(failed.status.contains(removed), "{}", failed.status);
    }
}

#[test]
fn korean_composition_searches_and_commits() {
    let mut launcher = Launcher::start();
    launcher.install("ime.lua", &echo("ime"));
    launcher.send("compose ㅎ");
    launcher.listed("ime ㅎ");
    launcher.send("compose 하");
    launcher.listed("ime 하");
    launcher.send("compose 한");
    launcher.send("commit");
    let committed = launcher.listed("ime 한");
    assert_eq!(committed.query, "한");
    assert!(!committed.composing);
}

#[test]
fn arrow_selection_and_enter_copy_the_selected_result() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = Launcher::start();
    launcher.install(
        "copy.lua",
        r#"return { search = function(q) return {
             { title = "first " .. q, copy = "first copied" },
             { title = "second " .. q, copy = "second copied" },
           } end }"#,
    );
    launcher.type_text("eleven");
    launcher.listed("second eleven");
    launcher.send("next");
    launcher.send("enter");
    let deadline = Instant::now() + Duration::from_secs(5);
    while clipboard() != "second copied" && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(clipboard(), "second copied");
}

#[test]
fn an_extension_result_shows_the_icon_file_it_names() {
    let mut launcher = Launcher::start();
    let staged = launcher.home.join("iconic");
    std::fs::create_dir(&staged).unwrap();
    std::fs::write(
        staged.join("badge.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8"/></svg>"#,
    )
    .unwrap();
    std::fs::write(
        staged.join("init.lua"),
        r#"return { search = function(q) return { { title = "with icon " .. q, icon = "badge.svg" }, { title = "plain " .. q } } end }"#,
    )
    .unwrap();
    launcher.move_in(&staged, "iconic");
    launcher.type_text("twelve");
    let shown = launcher.results("twelve");
    let icon = launcher.extensions().join("iconic/badge.svg").display().to_string();
    assert_eq!(shown.rows[0].icon.as_deref(), Some(icon.as_str()));
    assert_eq!(shown.rows[1].icon, None);
}

#[test]
fn applications_rank_by_how_well_the_name_matches() {
    let mut launcher = Launcher::start();
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calendar", "Calculator"]);
    launcher.type_text("am");
    assert_eq!(launcher.results("am").titles()[0], "Activity Monitor");
    launcher.type_text("clc");
    assert_eq!(launcher.results("clc").titles(), ["Calculator"]);
}

#[test]
fn applications_show_their_icon() {
    let mut launcher = Launcher::start();
    launcher.type_text("calcu");
    launcher.wait_for("the Calculator icon", |s| s.rows.first().is_some_and(|row| row.icon.is_some()));
}

#[test]
fn an_application_opens_on_enter_and_the_open_is_counted() {
    let running = || Command::new("pgrep").args(["-x", "Calculator"]).output().unwrap().status.success();
    let was_running = running();
    // The one test that opens for real, through /usr/bin/open.
    let mut launcher = Launcher::builder().command(|command| _ = command.env_remove("LUACAST_OPEN")).start();
    launcher.type_text("calcu");
    launcher.listed("Calculator");
    launcher.send("enter");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !running() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(running());
    if !was_running {
        Command::new("pkill").args(["-x", "Calculator"]).status().unwrap();
    }
    let usage: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&std::fs::read(launcher.home.join("usage.json")).unwrap()).unwrap();
    assert_eq!(usage.keys().collect::<Vec<_>>(), [&launcher.home.join("apps/Calculator.app").display().to_string()]);
}

#[test]
fn an_opened_application_ranks_above_an_equal_match() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app"]).start();
    launcher.type_text("cal");
    assert_eq!(launcher.results("cal").titles(), ["Calculator", "Calendar"]);
}

#[test]
fn an_empty_search_suggests_opened_applications() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app"]).start();
    launcher.type_text("x");
    launcher.results("x");
    launcher.type_text("");
    assert_eq!(launcher.results("").titles(), ["Calculator"]);
}

#[test]
fn showing_the_window_starts_from_an_empty_search_and_leaves_the_front_app_in_front() {
    let mut launcher = Launcher::builder().opened(&["Calculator.app"]).start();
    launcher.type_text("am");
    launcher.results("am");
    let front = front_app();
    launcher.send("toggle");
    let shown = launcher.wait_for("the window", |s| s.visible && s.query.is_empty() && !s.searching);
    let front_while_shown = front_app();
    launcher.send("toggle");
    assert_eq!(shown.titles(), ["Calculator"]);
    assert_eq!(shown.active, Some(true));
    assert_eq!(front_while_shown, front);
    launcher.wait_for("the window to hide", |s| !s.visible);
    assert_eq!(front_app(), front);
}

#[test]
fn an_application_added_to_a_subfolder_shows_up_without_a_restart() {
    let mut launcher = Launcher::start();
    std::fs::create_dir(launcher.home.join("apps/Games")).unwrap();
    std::os::unix::fs::symlink("/System/Applications/Chess.app", launcher.home.join("apps/Games/Chess.app")).unwrap();
    launcher.type_text("chess");
    launcher.listed("Chess");
}
