// luacast's own commands, found by the names Korean macOS gives such things and by everyday words. Their titles stay English.

mod support;
use support::*;

#[test]
fn a_command_is_the_first_row_for_its_korean_name() {
    let mut launcher = Launcher::builder().every_bundled().start();
    for (query, title) in [
        ("클립보드", "Clipboard History"),
        ("클립ㅂ", "Clipboard History"),
        ("ㅋㄹㅂㄷ", "Clipboard History"),
        // 클립보드 in the other layout, the weakest match a command can have.
        ("zmfflqqhem", "Clipboard History"),
        ("이모지", "Search Emoji & Symbols"),
        ("이모티콘", "Search Emoji & Symbols"),
        ("파일 검색", "Search Files"),
        ("계산기 기록", "Calculator History"),
        ("재시동", "Restart"),
        ("재시작", "Restart"),
        ("전원 끄기", "Shut Down"),
        ("스크린세이버", "Show Screen Saver"),
        ("볼륨", "Turn Volume Up"),
        ("다음 곡", "Next Track"),
        ("잠자기", "Sleep"),
        ("화면 잠금", "Lock Screen"),
        ("화면잠금", "Lock Screen"),
        ("휴지ㅌ", "Open Trash"),
        ("휴지통 비우기", "Empty Trash"),
        ("음소거", "Toggle Mute"),
        ("단축키", "Set luacast Shortcut…"),
        ("테마", "Theme: Dark"),
        ("종료", "Quit luacast"),
        ("업데이트 확인", "Check for Updates"),
    ] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        assert_eq!(snapshot.titles().first(), Some(&title), "{query}: {snapshot:?}");
        assert_eq!(snapshot.rows.last().unwrap().source, "web", "{query}: {snapshot:?}");
    }
}

#[test]
fn an_app_or_a_settings_pane_lists_above_a_command_with_the_same_korean_word() {
    let mut launcher = Launcher::builder().every_bundled().command(|c| _ = c.env("LUACAST_LANGUAGES", "ko")).start();
    // `dl` is 이 in the other layout, so it fits 이모지 too, but only as a guess.
    for (query, above, command) in [
        ("계산기", "Calculator", "Calculator History"),
        ("업데이트", "Software Update", "Check for Updates"),
        ("dl", "Internet Accounts", "Search Emoji & Symbols"),
    ] {
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        let at = |title: &str| snapshot.titles().iter().position(|t| *t == title).unwrap_or_else(|| panic!("{title}"));
        assert!(at(above) < at(command), "{query}: {:?}", snapshot.titles());
    }
}

#[test]
fn the_settings_view_finds_a_setting_by_its_korean_name() {
    let mut launcher = Launcher::builder().every_bundled().start();
    launcher.send("toggle");
    launcher.send("key cmd+,");
    launcher.wait_for("the settings", |s| s.view.is_some() && !s.searching && !s.rows.is_empty());
    launcher.type_text("테마");
    assert_eq!(launcher.results("테마").titles(), ["Theme"]);
}
