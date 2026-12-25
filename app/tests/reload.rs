// When an extension's files change it is loaded again, and the rows it has listed keep working.

mod support;

use std::path::Path;
use std::process::Command;

use support::*;

/// Adds a line to `loads.log` each time it loads. Its row, titled `<title> <query>`, runs.
fn counted(title: &str) -> String {
    format!(
        r#"local log = io.open(luacast.dir .. "/loads.log", "a")
log:write("loaded\n")
log:close()
return {{ search = function(q) return {{ {{ title = "{title} " .. q, run = function() end }} }} end }}"#
    )
}

fn loads(launcher: &Launcher) -> usize {
    std::fs::read_to_string(launcher.home.join("loads.log")).unwrap().lines().count()
}

/// The file system reports `file` as changed though a save did not touch it, as macOS also does now
/// and then by reporting one change twice.
fn report_unchanged(file: &Path) {
    assert!(Command::new("xattr").args(["-w", "luacast.test", "1"]).arg(file).status().unwrap().success());
}

#[test]
fn a_reported_change_that_left_the_file_as_it_was_does_not_load_it_again() {
    let mut launcher = Launcher::start();
    launcher.install("counted.lua", &counted("row"));
    launcher.type_text("one");
    launcher.listed("row one");
    report_unchanged(&launcher.extensions().join("counted.lua"));
    // Reported after the change above, so once it has loaded that one was handled.
    launcher.install("later.lua", "return { search = function() return {} end }");
    assert_eq!(loads(&launcher), 1);
    let after = launcher.snapshot().runs_finished;
    launcher.send("enter");
    launcher.ran(after);
}

#[test]
fn enter_runs_a_listed_row_after_its_extension_is_saved() {
    let mut launcher = Launcher::start();
    launcher.install("counted.lua", &counted("before"));
    launcher.type_text("one");
    launcher.listed("before one");
    launcher.install("counted.lua", &counted("after"));
    launcher.results("one");
    let after = launcher.snapshot().runs_finished;
    launcher.send("enter");
    launcher.ran(after);
    assert_eq!(launcher.snapshot().titles(), ["after one"]);
}

#[test]
fn removing_an_extension_takes_its_listed_rows_away() {
    let mut launcher = Launcher::start();
    launcher.install("gone.lua", &echo("gone"));
    launcher.type_text("one");
    launcher.listed("gone one");
    launcher.uninstall("gone.lua");
    assert!(launcher.results("one").rows.is_empty());
}

#[test]
fn saving_a_module_in_a_folder_extension_loads_it_again() {
    let mut launcher = Launcher::start();
    let staged = launcher.home.join("folder");
    std::fs::create_dir_all(staged.join("lib")).unwrap();
    std::fs::write(staged.join("lib/word.lua"), r#"return "before""#).unwrap();
    std::fs::write(
        staged.join("init.lua"),
        r#"local word = require("lib.word")
return { search = function(q) return { { title = word .. " " .. q } } end }"#,
    )
    .unwrap();
    launcher.move_in(&staged, "folder");
    launcher.type_text("one");
    launcher.listed("before one");
    let after = launcher.snapshot().status_events;
    std::fs::write(launcher.extensions().join("folder/lib/word.lua"), r#"return "after!""#).unwrap();
    launcher.status("Loaded folder in", after);
    launcher.listed("after! one");
}

#[test]
fn a_data_folder_that_is_a_link_is_watched() {
    let link = std::env::temp_dir().join(format!("luacast-linked-{}", std::process::id()));
    let mut launcher = Launcher::builder()
        .command(|app| {
            let home = app.get_envs().find(|(name, _)| *name == "LUACAST_DATA_DIR").unwrap().1.unwrap().to_owned();
            std::os::unix::fs::symlink(home, &link).unwrap();
            app.env("LUACAST_DATA_DIR", &link);
        })
        .start();
    launcher.install("counted.lua", &counted("linked"));
    launcher.type_text("one");
    launcher.listed("linked one");
    std::fs::remove_file(link).unwrap();
}
