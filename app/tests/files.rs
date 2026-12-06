// Looks for the Downloads folder, which every home folder has and Spotlight already knows.

mod support;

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
