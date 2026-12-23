mod support;

use support::*;

fn with_emoji() -> Launcher {
    let mut launcher = Launcher::start();
    launcher.install_bundled("emoji");
    launcher
}

#[test]
fn the_keyword_lists_matching_emoji() {
    let mut launcher = with_emoji();
    launcher.type_text("emoji grin");
    launcher.listed("😀 grinning face");
}

#[test]
fn a_shortcode_lists_its_emoji_first() {
    let mut launcher = with_emoji();
    for (query, title) in
        [("emoji tada", "🎉 party popper"), ("emoji +1", "👍 thumbs up"), ("emoji sob", "😭 loudly crying face")]
    {
        launcher.type_text(query);
        assert_eq!(launcher.results(query).titles()[0], title, "{query}");
    }
}

#[test]
fn a_name_with_one_typo_lists_the_emoji() {
    let mut launcher = with_emoji();
    launcher.type_text("emoji rocekt");
    launcher.listed("🚀 rocket");
}

#[test]
#[ignore = "needs the desktop"]
fn enter_pastes_the_emoji_into_the_app_in_front() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_emoji();
    let window = TestWindow::open("emoji-paste");
    choose(&mut launcher, &window, "rocket", "🚀 rocket");
    assert_eq!(window.text(), "🚀");
}

#[test]
fn copy_to_clipboard_copies_the_emoji_alone() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_emoji();
    launcher.type_text("emoji rocket");
    let results = launcher.results("emoji rocket");
    assert_eq!(results.rows[0].actions, ["Copy to Clipboard", "Pin"]);
    launcher.send("action 1");
    wait_until("the emoji to be copied", || clipboard() == "🚀");
}

#[test]
#[ignore = "needs the desktop"]
fn emoji_chosen_twice_are_listed_without_text() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_emoji();
    let window = TestWindow::open("emoji-frequent");
    choose(&mut launcher, &window, "grinning face", "😀 grinning face");
    choose(&mut launcher, &window, "rocket", "🚀 rocket");
    choose(&mut launcher, &window, "rocket", "🚀 rocket");
    launcher.send("toggle");
    launcher.type_text("emoji");
    assert_eq!(launcher.results("emoji").titles(), ["🚀 rocket", "😀 grinning face", "Search Emoji & Symbols"]);
}

#[test]
#[ignore = "needs the desktop"]
fn pinned_emoji_are_listed_first() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_emoji();
    let window = TestWindow::open("emoji-pins");
    choose(&mut launcher, &window, "rocket", "🚀 rocket");
    launcher.send("toggle");
    launcher.type_text("emoji grinning face");
    launcher.results("emoji grinning face");
    launcher.send("action 2");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    launcher.send("toggle");
    launcher.type_text("emoji");
    let results = launcher.results("emoji");
    assert_eq!(results.titles(), ["😀 grinning face", "🚀 rocket", "Search Emoji & Symbols"]);
    assert_eq!(results.rows[0].actions, ["Copy to Clipboard", "Unpin"]);
}

#[test]
fn the_configured_skin_tone_is_applied() {
    let mut launcher = Launcher::builder().config(r#"{ "skin_tone": "medium" }"#).start();
    launcher.install_bundled("emoji");
    launcher.type_text("emoji waving hand");
    launcher.listed("👋🏽 waving hand");
}

#[test]
fn without_the_keyword_no_emoji_are_listed() {
    let mut launcher = with_emoji();
    launcher.type_text("rocket");
    let results = launcher.results("rocket");
    assert!(results.rows.iter().all(|row| !row.title.contains('🚀')), "{results:?}");
}

#[test]
fn the_view_shows_every_emoji_as_a_grid_that_the_arrow_keys_move_through() {
    let mut launcher = with_emoji();
    launcher.type_text("search emoji");
    launcher.listed("Search Emoji & Symbols");
    let command = launcher.results("search emoji").titles().iter().position(|t| *t == "Search Emoji & Symbols");
    for _ in 0..command.unwrap() {
        launcher.send("next");
    }
    launcher.send("enter");
    let snapshot = launcher.wait_for("the emoji view", |s| s.view.is_some() && s.rows.len() > 1000);
    assert_eq!(snapshot.view.as_ref().unwrap().layout, Layout::Grid);
    let first = &snapshot.rows[0];
    assert_eq!((first.title.as_str(), first.glyph.as_deref()), ("Grinning Face", Some("😀")));
    assert_eq!((first.section.as_deref(), first.primary.as_deref()), (Some("Smileys & Emotion"), Some("Paste")));

    for (key, selected) in [("right", 1), ("down", 9), ("left", 8), ("up", 0)] {
        launcher.send(&format!("key {key}"));
        launcher.wait_for(&format!("cell {selected}"), |s| s.selected == selected);
    }
    launcher.type_text("rocket");
    let rocket = &launcher.results("rocket").rows[0];
    assert_eq!((rocket.glyph.as_deref(), rocket.section.as_deref()), (Some("🚀"), Some("Results")));
}

#[test]
fn a_category_from_the_dropdown_lists_only_its_emoji() {
    let mut launcher = with_emoji();
    launcher.type_text("search emoji");
    let command =
        launcher.listed("Search Emoji & Symbols").titles().iter().position(|t| *t == "Search Emoji & Symbols");
    (0..command.unwrap()).for_each(|_| launcher.send("next"));
    launcher.send("enter");
    let snapshot = launcher.wait_for("the emoji view", |s| s.view.is_some() && s.rows.len() > 1000);
    assert_eq!(snapshot.view.as_ref().unwrap().filters[..3], ["All Categories", "Smileys & Emotion", "People & Body"]);
    for key in ["key cmd+p", "next", "next", "key enter"] {
        launcher.send(key);
    }
    let snapshot = launcher.wait_for("people and body alone", |s| {
        s.view.as_ref().is_some_and(|v| v.filter == 2) && !s.searching && !s.rows.is_empty()
    });
    assert!(snapshot.rows.iter().all(|r| r.section.as_deref() == Some("People & Body")), "{snapshot:?}");
    launcher.type_text("waving");
    assert_eq!(launcher.results("waving").titles(), ["Waving Hand"]);
}

/// Shows the launcher, searches `emoji <text>`, presses Enter on the first row, `title`, and
/// waits for the emoji to be pasted into `window`.
fn choose(launcher: &mut Launcher, window: &TestWindow, text: &str, title: &str) {
    let before = window.text();
    if !launcher.snapshot().visible {
        launcher.send("toggle");
    }
    let query = format!("emoji {text}");
    launcher.type_text(&query);
    assert_eq!(launcher.results(&query).titles().first(), Some(&title));
    launcher.send("enter");
    let emoji = title.split(' ').next().unwrap();
    wait_until("the emoji to be pasted", || window.text() == before.clone() + emoji);
}
