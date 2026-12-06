mod support;

use support::*;

#[test]
fn a_full_url_is_used_as_typed() {
    assert_eq!(opens("http://example.com/a?b=1"), ["http://example.com/a?b=1"]);
}

#[test]
fn localhost_gets_http() {
    assert_eq!(opens("localhost:3000"), ["http://localhost:3000"]);
}

#[test]
fn an_ordinary_word_is_not_an_address() {
    assert!(opens("calculator").is_empty());
}

#[test]
fn enter_opens_the_address() {
    let (mut launcher, addresses) = search("github.com/user/repo");
    assert_eq!(addresses, ["https://github.com/user/repo"]);
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["https://github.com/user/repo"]);
}

fn opens(query: &str) -> Vec<String> {
    search(query).1
}

/// A launcher with `query` searched, and the subtitles of its `Open in Browser` rows.
fn search(query: &str) -> (Launcher, Vec<String>) {
    let mut launcher = Launcher::start();
    let after = launcher.snapshot().status_events;
    std::os::unix::fs::symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/extensions/browser"),
        launcher.extensions().join("browser"),
    )
    .unwrap();
    launcher.status("Loaded browser", after);
    launcher.type_text(query);
    let rows = launcher.results(query).rows;
    (launcher, rows.into_iter().filter(|row| row.title == "Open in Browser").map(|row| row.subtitle).collect())
}
