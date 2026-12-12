mod support;

use support::*;

fn with_settings() -> Launcher {
    let mut launcher = Launcher::start();
    launcher.install_bundled("settings");
    launcher
}

fn panes(snapshot: &Snapshot) -> Vec<&str> {
    snapshot.rows_from("settings").into_iter().map(|row| row.title.as_str()).collect()
}

#[test]
fn part_of_a_pane_name_lists_the_pane() {
    let mut launcher = with_settings();
    launcher.type_text("blue");
    assert_eq!(panes(&launcher.results("blue")), ["Bluetooth"]);
}

#[test]
fn a_korean_name_lists_the_pane() {
    let mut launcher = with_settings();
    for (query, pane) in [("블루투스", "Bluetooth"), ("키보드", "Keyboard"), ("디스플", "Displays")] {
        launcher.type_text(query);
        assert_eq!(panes(&launcher.results(query)), [pane], "{query}");
    }
}

#[test]
fn an_extra_word_lists_the_pane() {
    let mut launcher = with_settings();
    launcher.type_text("monitor");
    assert_eq!(panes(&launcher.results("monitor")), ["Displays"]);
}

#[test]
fn a_later_word_of_an_extra_phrase_lists_the_pane() {
    let mut launcher = with_settings();
    launcher.type_text("disturb");
    assert_eq!(panes(&launcher.results("disturb")), ["Focus"]);
}

#[test]
fn a_pane_name_with_one_typo_lists_the_pane() {
    let mut launcher = with_settings();
    launcher.type_text("keybard");
    assert_eq!(panes(&launcher.results("keybard")), ["Keyboard"]);
}

#[test]
fn one_character_lists_no_pane() {
    let mut launcher = with_settings();
    launcher.type_text("b");
    let results = launcher.results("b");
    assert!(panes(&results).is_empty(), "{results:?}");
}
