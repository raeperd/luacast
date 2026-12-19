// Looks for the Downloads folder, which every home folder has and Spotlight already knows.

mod support;

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use support::*;

#[test]
fn the_keyword_lists_matching_files_in_the_home_folder() {
    let rows = files("{}", "file Downloads");
    assert!(rows.len() <= 20, "{rows:?}");
    assert_eq!(rows.first(), Some(&("Downloads".to_string(), "~".to_string())), "{rows:?}");
}

#[test]
fn an_ordinary_search_lists_no_files_by_default() {
    assert_eq!(files("{}", "Downloads"), []);
}

#[test]
fn with_files_in_launcher_an_ordinary_search_lists_a_few_files_under_the_apps() {
    let rows = files(r#"{ "files_in_launcher": true }"#, "Downloads");
    assert!(rows.len() <= 5, "{rows:?}");
    assert!(rows.contains(&("Downloads".to_string(), "~".to_string())), "{rows:?}");
}

#[test]
fn enter_opens_the_file() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("files");
    launcher.type_text("file Downloads");
    assert_eq!(launcher.results("file Downloads").titles().first(), Some(&"Downloads"));
    launcher.send("enter");
    assert_eq!(launcher.opened(), [format!("{}/Downloads", std::env::var("HOME").unwrap())]);
}

#[test]
fn the_view_shows_the_selected_file_beside_the_list_and_enter_opens_it() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("files");
    launcher.send("toggle");
    launcher.type_text("search files");
    assert_eq!(launcher.results("search files").titles().first(), Some(&"Search Files"));
    launcher.send("enter");
    let snapshot = launcher.wait_for("the files view", |s| s.view.is_some() && !s.searching);
    assert_eq!(snapshot.view.as_ref().unwrap().layout, Layout::Detail);

    launcher.type_text("Downloads");
    let snapshot = launcher.results("Downloads");
    let downloads = &snapshot.rows[0];
    assert_eq!((downloads.title.as_str(), downloads.primary.as_deref()), ("Downloads", Some("Open")));
    let metadata = &downloads.detail.as_ref().unwrap().metadata;
    let line = |label: &str| metadata.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str());
    assert_eq!((line("Name"), line("Where"), line("Type")), (Some("Downloads"), Some("~"), Some("Folder")));

    launcher.send("enter");
    assert_eq!(launcher.opened(), [format!("{}/Downloads", std::env::var("HOME").unwrap())]);
}

#[test]
fn a_folder_in_the_home_folder_ranks_above_a_newer_one_of_the_same_name_deeper() {
    let home = Home::with("top-folder", &["Reports/a.txt", "work/reports/b.txt"]);
    let old = std::fs::File::open(home.0.join("Reports")).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_546_300_800)).unwrap();
    wait_until("Spotlight to see the old date of Reports", || {
        let old = "kMDItemFSContentChangeDate < $time.iso(2020-01-01)";
        !Command::new("mdfind").arg("-onlyin").arg(&home.0).arg(old).output().unwrap().stdout.is_empty()
    });
    let rows = home.files("file reports");
    let expected = [("Reports", "~"), ("reports", "~/work")];
    assert_eq!(rows, expected.map(|(title, folder)| (title.to_string(), folder.to_string())));
}

#[test]
fn a_recent_file_ranks_above_an_old_one_and_a_copy_under_node_modules_below_both() {
    let home = Home::with("recent", &["notes 2026.md", "notes.md", "node_modules/notes.md"]);
    let old = std::fs::File::options().write(true).open(home.0.join("notes.md")).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_546_300_800)).unwrap();
    wait_until("Spotlight to see the old date of notes.md", || {
        let old = "kMDItemFSContentChangeDate < $time.iso(2020-01-01)";
        !Command::new("mdfind").arg("-onlyin").arg(&home.0).arg(old).output().unwrap().stdout.is_empty()
    });
    let rows = home.files("file note");
    let expected = [("notes 2026.md", "~"), ("notes.md", "~"), ("notes.md", "~/node_modules")];
    assert_eq!(rows, expected.map(|(title, folder)| (title.to_string(), folder.to_string())));
}

#[test]
fn a_file_changed_today_ranks_above_one_last_opened_years_ago() {
    let home = Home::with("last-used", &["plan.md", "drafts/plan.md"]);
    // Spotlight reads the last-used date from this attribute: a timespec, seconds then nanoseconds,
    // little-endian. 0x5c2ae000 is 2019-01-01.
    let status = Command::new("xattr")
        .args(["-wx", "com.apple.lastuseddate#PS", "00e02a5c000000000000000000000000"])
        .arg(home.0.join("plan.md"))
        .status()
        .unwrap();
    assert!(status.success());
    let old = std::fs::File::options().write(true).open(home.0.join("plan.md")).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_546_300_800)).unwrap();
    wait_until("Spotlight to see the old dates of plan.md", || {
        let old = "kMDItemLastUsedDate < $time.iso(2020-01-01) && kMDItemFSContentChangeDate < $time.iso(2020-01-01)";
        !Command::new("mdfind").arg("-onlyin").arg(&home.0).arg(old).output().unwrap().stdout.is_empty()
    });
    let rows = home.files("file plan");
    let expected = [("plan.md", "~/drafts"), ("plan.md", "~")];
    assert_eq!(rows, expected.map(|(title, folder)| (title.to_string(), folder.to_string())));
}

#[test]
fn a_typo_finds_the_name_by_its_letters_in_order() {
    let home = Home::with("typo", &["Quarterly Report.pdf"]);
    assert_eq!(home.files("file quartrly"), [("Quarterly Report.pdf".to_string(), "~".to_string())]);
}

#[test]
fn with_files_in_launcher_an_ordinary_search_does_not_look_for_letters_in_order() {
    let home = Home::with("launcher-typo", &["Quarterly Report.pdf"]);
    let mut launcher = home.launcher(r#"{ "files_in_launcher": true }"#);
    launcher.type_text("quartrly");
    let results = launcher.results("quartrly");
    assert!(results.rows_from("files").is_empty(), "{:?}", results.rows);
}

#[test]
fn a_name_with_a_newline_leaves_the_others_listed() {
    let home = Home::with("newline", &["odd\nline.txt", "odd   kMDItemLastUsedDate = x\ny.txt", "odd.txt"]);
    let mut launcher = home.launcher("{}");
    launcher.type_text("file odd");
    let results = launcher.results("file odd");
    assert!(!results.status.starts_with("Error"), "{}", results.status);
    assert!(results.titles().contains(&"odd.txt"), "{:?}", results.rows);
}

#[test]
fn awkward_characters_are_searched_for_as_themselves() {
    let name = r#"it's a"b 100% *?\.txt"#;
    // -name finds no "-name", "p*t" or "p?t", so those go on to the second Spotlight query too.
    let home = Home::with("awkward", &[name, "pilot.txt"]);
    let mut launcher = home.launcher("{}");
    for (text, found) in [
        ("it's", true),
        ("a\"b", true),
        ("100%", true),
        ("*", true),
        ("?", true),
        ("\\", true),
        ("-name", false),
        ("p*t", false),
        ("p?t", false),
    ] {
        let query = format!("file {text}");
        launcher.type_text(&query);
        let results = launcher.results(&query);
        assert!(!results.status.starts_with("Error"), "{query}: {}", results.status);
        assert_eq!(results.titles(), if found { vec![name] } else { vec![] }, "{query}");
    }
}

#[test]
fn a_learned_pick_lists_a_file_the_cut_would_drop_first_among_the_files() {
    let names =
        ["notes 1.txt", "notes 2.txt", "notes 3.txt", "notes 4.txt", "notes 5.txt", "node_modules/meeting notes.txt"];
    let home = Home::with("picked", &names);
    let picked = home.0.join(names[5]).to_str().unwrap().to_string();
    let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let learned = format!(r#"{{ "notes": {{ "files": {{ "{picked}": {{ "count": 1, "at": {now} }} }} }} }}"#);
    let mut launcher = Launcher::builder()
        .config(r#"{ "files_in_launcher": true }"#)
        .command(|command| {
            let data = command.get_envs().find(|(key, _)| *key == "LUACAST_DATA_DIR").unwrap().1.unwrap();
            std::fs::write(PathBuf::from(data).join("learned.json"), learned).unwrap();
            command.env("HOME", &home.0);
        })
        .start();
    launcher.install_bundled("files");
    launcher.type_text("notes");
    let results = launcher.results("notes");
    let titles: Vec<&str> = results.rows_from("files").iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles.len(), 5, "{titles:?}");
    assert_eq!(titles.first(), Some(&"meeting notes.txt"), "{titles:?}");
}

/// A folder in the real home, as Spotlight skips temporary folders, holding empty `files`. Removed on drop.
struct Home(PathBuf);

impl Home {
    fn with(name: &str, files: &[&str]) -> Self {
        let home = Home(
            PathBuf::from(std::env::var("HOME").unwrap()).join(format!("luacast-files-{}-{name}", std::process::id())),
        );
        for file in files {
            std::fs::create_dir_all(home.0.join(file).parent().unwrap()).unwrap();
            std::fs::write(home.0.join(file), "").unwrap();
        }
        wait_until("Spotlight to index the files", || {
            files.iter().all(|file| {
                let name = file.rsplit('/').next().unwrap();
                !Command::new("mdfind")
                    .args(["-name", name, "-onlyin"])
                    .arg(&home.0)
                    .output()
                    .unwrap()
                    .stdout
                    .is_empty()
            })
        });
        home
    }

    fn launcher(&self, config: &str) -> Launcher {
        let mut launcher =
            Launcher::builder().config(config).command(|command| _ = command.env("HOME", &self.0)).start();
        launcher.install_bundled("files");
        launcher
    }

    fn files(&self, query: &str) -> Vec<(String, String)> {
        let mut launcher = self.launcher("{}");
        launcher.type_text(query);
        launcher.results(query).rows.iter().map(|row| (row.title.clone(), row.subtitle.clone())).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The (title, subtitle) rows the files extension lists for `query` with this config.
fn files(config: &str, query: &str) -> Vec<(String, String)> {
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("files");
    launcher.type_text(query);
    launcher
        .results(query)
        .rows_from("files")
        .into_iter()
        .map(|row| (row.title.clone(), row.subtitle.clone()))
        .collect()
}
