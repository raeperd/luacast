// Clipboard history: the recorder in the app and the bundled extension.

mod support;

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use support::*;

#[test]
fn clip_lists_copies_newest_first() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip first");
    copy(&launcher, "luacast clip second");
    launcher.type_text("clip luacast clip");
    let results = launcher.results("clip luacast clip");
    assert_eq!(results.titles(), ["luacast clip second", "luacast clip first"]);
    assert!(results.rows[0].subtitle.starts_with("just now · 1 line"), "{results:?}");
}

#[test]
fn a_typo_or_words_apart_find_an_entry_listed_below_exact_matches() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast roadmp sketch");
    copy(&launcher, "Meeting notes: roadmap review on Friday");
    launcher.type_text("clip roadmp");
    let results = launcher.results("clip roadmp");
    assert_eq!(results.titles(), ["luacast roadmp sketch", "Meeting notes: roadmap review on Friday"]);
    launcher.type_text("clip meeting friday");
    let results = launcher.results("clip meeting friday");
    assert_eq!(results.titles(), ["Meeting notes: roadmap review on Friday"]);
}

#[test]
fn initials_letters_or_one_letter_words_find_no_entry_but_a_half_typed_or_wrong_layout_start_does() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let seeded = [
        "회의 자동 저장 설정을 확인해 주세요",
        "here is the link",
        "I sent the invoice to accounting yesterday",
        "Meeting notes: roadmap review on Friday",
        "안녕하세요 회의 내용",
    ];
    let entries: Vec<_> = seeded.iter().map(|text| serde_json::json!({ "text": text, "at": 0 })).collect();
    std::fs::write(launcher.home.join("clipboard.json"), serde_json::to_vec(&entries).unwrap()).unwrap();
    for query in ["clip we", "clip hi", "clip i a", "clip rk"] {
        launcher.type_text(query);
        let results = launcher.results(query);
        let titles = results.titles();
        assert!(seeded.iter().all(|text| !titles.contains(text)), "{query}: {titles:?}");
    }
    for (query, text) in [
        ("clip roadmp", seeded[3]),
        ("clip meeting friday", seeded[3]),
        ("clip 회ㅇ", seeded[0]),
        ("clip dkssud", seeded[4]),
    ] {
        launcher.type_text(query);
        let results = launcher.results(query);
        assert!(results.titles().contains(&text), "{query}: {results:?}");
    }
}

#[test]
fn a_typo_past_the_first_2000_bytes_is_not_found_but_the_exact_word_is() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let text = format!("{}roadmap", "luacast ".repeat(300));
    copy(&launcher, &text);
    launcher.type_text("clip roadmp");
    assert_eq!(launcher.results("clip roadmp").rows.len(), 0);
    launcher.type_text("clip roadmap");
    assert_eq!(launcher.results("clip roadmap").titles(), [text.as_str()]);
}

#[test]
fn copying_an_entry_again_moves_it_to_the_top() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip first");
    copy(&launcher, "luacast clip second");
    copy(&launcher, "luacast clip first");
    launcher.type_text("clip luacast clip");
    let results = launcher.results("clip luacast clip");
    assert_eq!(results.titles(), ["luacast clip first", "luacast clip second"]);
}

#[test]
#[ignore = "needs the desktop"]
fn enter_pastes_the_entry_into_the_app_in_front() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let window = TestWindow::open("clipboard");
    copy(&launcher, "luacast clip first\nsecond line");
    copy(&launcher, "luacast clip second");
    launcher.send("toggle");
    launcher.type_text("clip clip first");
    let results = launcher.results("clip clip first");
    assert_eq!(results.titles(), ["luacast clip first"]);
    assert!(results.rows[0].subtitle.ends_with("2 lines"), "{results:?}");
    launcher.send("enter");
    wait_until("the entry to be pasted", || window.text() == "luacast clip first\nsecond line");
    wait_until("the entry to be the newest", || {
        newest(&launcher).as_deref() == Some("luacast clip first\nsecond line")
    });
}

#[test]
fn copy_to_clipboard_copies_the_entry() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip first");
    copy(&launcher, "luacast clip second");
    launcher.type_text("clip clip first");
    let results = launcher.results("clip clip first");
    assert_eq!(results.rows[0].actions, ["Copy to Clipboard", "Paste as Plain Text", "Pin", "Delete Entry"]);
    launcher.send("action 1");
    wait_until("the entry to be the newest", || newest(&launcher).as_deref() == Some("luacast clip first"));
    assert_eq!(clipboard(), "luacast clip first");
}

#[test]
fn delete_entry_removes_it_from_the_history() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip first");
    copy(&launcher, "luacast clip second");
    launcher.type_text("clip clip first");
    launcher.results("clip clip first");
    launcher.send("action 4");
    wait_until("the entry to be deleted", || {
        std::fs::read_to_string(launcher.home.join("clipboard.json")).is_ok_and(|file| !file.contains("clip first"))
    });
    launcher.type_text("clip luacast clip");
    let results = launcher.results("clip luacast clip");
    assert_eq!(results.titles(), ["luacast clip second"]);
}

#[test]
#[ignore = "needs the desktop"]
fn paste_as_plain_text_trims_and_normalises_line_endings() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let window = TestWindow::open("clipboard");
    copy(&launcher, "  luacast plain\r\nline two \n");
    launcher.send("toggle");
    launcher.type_text("clip luacast plain");
    launcher.results("clip luacast plain");
    launcher.send("action 2");
    wait_until("the plain text to be pasted", || window.text() == "luacast plain\nline two");
}

#[test]
fn pinned_entries_are_listed_first_until_unpinned() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip a");
    copy(&launcher, "luacast clip b");
    launcher.type_text("clip clip a");
    launcher.results("clip clip a");
    launcher.send("action 3");
    copy(&launcher, "luacast clip c");
    launcher.type_text("clip luacast clip");
    let pinned = launcher.results("clip luacast clip");
    launcher.type_text("clip clip a");
    launcher.results("clip clip a");
    launcher.send("action 3");
    launcher.type_text("clip luacast clip");
    let unpinned = launcher.results("clip luacast clip");
    assert_eq!(pinned.titles(), ["luacast clip a", "luacast clip c", "luacast clip b"]);
    assert_eq!(pinned.rows[0].actions[2], "Unpin");
    assert!(pinned.rows[0].subtitle.starts_with("Pinned · "), "{pinned:?}");
    assert_eq!(unpinned.titles(), ["luacast clip c", "luacast clip b", "luacast clip a"]);
}

#[test]
fn the_limit_drops_the_oldest_unpinned_entry_and_keeps_pinned_ones() {
    let _clipboard = SavedClipboard::save();
    let launcher = with_clipboard();
    let mut entries: Vec<serde_json::Value> =
        (0..200).map(|n| serde_json::json!({ "text": format!("old {n}"), "at": 0 })).collect();
    entries.push(serde_json::json!({ "text": "pinned", "at": 0, "pinned": true }));
    std::fs::write(launcher.home.join("clipboard.json"), serde_json::to_vec(&entries).unwrap()).unwrap();
    copy(&launcher, "luacast clip new");
    let file = std::fs::read_to_string(launcher.home.join("clipboard.json")).unwrap();
    let texts: Vec<serde_json::Value> = serde_json::from_str(&file).unwrap();
    assert_eq!(texts.len(), 201);
    assert!(file.contains("\"pinned\"") && file.contains("old 198") && !file.contains("old 199"), "{file}");
}

#[test]
fn with_history_off_nothing_is_recorded_or_listed() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = Launcher::builder().config(r#"{ "clipboard_history": false }"#).start();
    launcher.install_bundled("clipboard");
    let kept = r#"[{"text":"luacast clip kept","at":0}]"#;
    std::fs::write(launcher.home.join("clipboard.json"), kept).unwrap();
    set_clipboard("luacast clip off");
    thread::sleep(Duration::from_millis(1500));
    launcher.type_text("clip luacast clip");
    let results = launcher.results("clip luacast clip");
    assert!(results.rows.iter().all(|row| row.source != "clipboard"), "{results:?}");
    assert_eq!(std::fs::read_to_string(launcher.home.join("clipboard.json")).unwrap(), kept);
}

#[test]
fn copied_files_are_listed_by_name_and_folder() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let (a, b) = make_files(&launcher);
    copy_files(&launcher, &[&a]);
    copy_files(&launcher, &[&a, &b]);
    copy(&launcher, "luacast clip text");
    launcher.type_text("clip file");
    let files = launcher.results("clip file");
    launcher.type_text("clip text luacast");
    let texts = launcher.results("clip text luacast");
    assert_eq!(files.titles(), ["2 files", "a.txt"]);
    let folder = launcher.home.join("files").display().to_string();
    assert!(files.rows.iter().all(|row| row.subtitle.ends_with(&folder)), "{files:?}");
    assert_eq!(texts.titles(), ["luacast clip text"]);
}

#[test]
#[ignore = "needs the desktop"]
fn files_paste_back_as_files_or_as_their_paths() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let (a, b) = make_files(&launcher);
    copy_files(&launcher, &[&a, &b]);
    copy(&launcher, "luacast clip text");
    let window = TestWindow::open("clipboard");
    launcher.send("toggle");
    launcher.type_text("clip file");
    launcher.results("clip file");
    launcher.send("action 2");
    let paths = format!("{a}\n{b}");
    wait_until("the paths to be pasted", || window.text() == paths);
    launcher.send("toggle");
    launcher.type_text("clip file");
    launcher.results("clip file");
    launcher.send("enter");
    let script = r#"ObjC.import("AppKit");
        $.NSPasteboard.generalPasteboard.pasteboardItems.js.map(item => ObjC.unwrap(item.stringForType("public.file-url"))).join(" ")"#;
    let urls = || {
        let output = Command::new("osascript").args(["-l", "JavaScript", "-e", script]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    wait_until("the files to be on the clipboard", || {
        let urls = urls();
        urls.starts_with("file://") && urls.contains("/a.txt file://") && urls.ends_with("/b.txt")
    });
}

#[test]
#[ignore = "needs the desktop"]
fn a_copied_image_is_listed_with_its_size_and_pastes_back() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let image = copy_image(&launcher);
    copy(&launcher, "luacast clip text");
    // Cmd+V goes to this window, not to whatever app the user has in front.
    let _window = TestWindow::open("clipboard");
    launcher.send("toggle");
    launcher.type_text("clip image");
    let results = launcher.results("clip image");
    assert_eq!(results.titles(), ["Image 3×2"]);
    assert_eq!(results.rows[0].icon.as_deref(), Some(image.as_str()));
    assert_eq!(std::fs::read(&image).unwrap(), RED_PNG);
    launcher.send("enter");
    let script = r#"ObjC.import("AppKit");
        $.NSPasteboard.generalPasteboard.dataForType($.NSPasteboardTypePNG).length"#;
    wait_until("the image to be on the clipboard", || {
        let output = Command::new("osascript").args(["-l", "JavaScript", "-e", script]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim() == RED_PNG.len().to_string()
    });
}

#[test]
fn deleting_an_image_entry_deletes_its_file() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let image = copy_image(&launcher);
    launcher.type_text("clip image");
    launcher.results("clip image");
    launcher.send("action 4");
    wait_until("the image file to be deleted", || !Path::new(&image).exists());
}

#[test]
fn a_copied_colour_shows_its_other_notations_and_a_swatch() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "#FF5733");
    copy(&launcher, "#0f0");
    copy(&launcher, "rgb(0, 128, 255)");
    copy(&launcher, "hsl(210, 100%, 50%)");
    launcher.type_text("clip");
    let results = launcher.results("clip");
    let entries = results.rows.iter().filter(|row| row.title != "Clipboard History");
    let subtitles: Vec<&str> = entries.map(|row| row.subtitle.split_once(" · ").unwrap().1).collect();
    assert_eq!(
        subtitles,
        [
            "#0080FF · rgb(0, 128, 255)",
            "#0080FF · hsl(210, 100%, 50%)",
            "rgb(0, 255, 0) · hsl(120, 100%, 50%)",
            "rgb(255, 87, 51) · hsl(11, 100%, 60%)",
        ]
    );
    let swatch = results.rows[3].icon.clone().unwrap();
    assert!(swatch.starts_with(&launcher.home.display().to_string()), "{swatch}");
    assert!(std::fs::read_to_string(swatch).unwrap().contains(r##"fill="#FF5733""##));
}

#[test]
fn deleting_a_colour_entry_deletes_its_swatch() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "#FF5733");
    launcher.type_text("clip ff5733");
    let swatch = launcher.results("clip ff5733").rows[0].icon.clone().unwrap();
    assert!(Path::new(&swatch).exists());
    launcher.send("action 4");
    wait_until("the entry to be deleted", || {
        std::fs::read_to_string(launcher.home.join("clipboard.json")).is_ok_and(|file| !file.contains("FF5733"))
    });
    // The next listing has no entry of that colour.
    launcher.type_text("clip");
    launcher.results("clip");
    assert!(!Path::new(&swatch).exists());
}

#[test]
fn a_concealed_copy_is_not_recorded() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    let script = r#"ObjC.import("AppKit");
        const board = $.NSPasteboard.generalPasteboard;
        board.clearContents;
        board.setStringForType("luacast clip secret", $.NSPasteboardTypeString);
        board.setStringForType("", "org.nspasteboard.ConcealedType");"#;
    assert!(Command::new("osascript").args(["-l", "JavaScript", "-e", script]).output().unwrap().status.success());
    thread::sleep(Duration::from_secs(1));
    copy(&launcher, "luacast clip after");
    launcher.type_text("clip luacast clip");
    let results = launcher.results("clip luacast clip");
    assert_eq!(results.titles(), ["luacast clip after"]);
}

#[test]
fn without_the_keyword_no_entries_are_listed() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = with_clipboard();
    copy(&launcher, "luacast clip first");
    launcher.type_text("luacast clip");
    let results = launcher.results("luacast clip");
    assert!(results.rows.iter().all(|row| row.source != "clipboard"), "{results:?}");
}

#[test]
fn the_history_view_shows_the_entry_beside_the_list_and_filters_by_kind() {
    let mut launcher = with_clipboard();
    let (file, _) = make_files(&launcher);
    let entries = serde_json::json!([
        { "text": "first line\nsecond line", "at": 0 },
        { "text": file, "kind": "file", "at": 0 },
    ]);
    std::fs::write(launcher.home.join("clipboard.json"), entries.to_string()).unwrap();
    launcher.send("toggle");
    launcher.type_text("clipboard history");
    let command = launcher.listed("Clipboard History").titles().iter().position(|t| *t == "Clipboard History");
    (0..command.unwrap()).for_each(|_| launcher.send("next"));
    launcher.send("enter");
    let snapshot = launcher.wait_for("the history view", |s| s.view.is_some() && s.rows.len() == 2);
    let view = snapshot.view.as_ref().unwrap();
    assert_eq!(view.filters, ["All Types", "Text", "Files", "Images"]);
    let detail = snapshot.rows[0].detail.as_ref().unwrap();
    assert_eq!(detail.text.as_deref(), Some("first line\nsecond line"));
    assert!(detail.metadata.contains(&("Lines".into(), "2".into())), "{detail:?}");

    for key in ["key cmd+p", "next", "next", "key enter"] {
        launcher.send(key);
    }
    let snapshot = launcher.wait_for("the files filter", |s| s.view.as_ref().is_some_and(|v| v.filter == 2));
    let snapshot = if snapshot.searching { launcher.results("") } else { snapshot };
    assert_eq!(snapshot.titles(), ["a.txt"]);
    assert_eq!(snapshot.rows[0].detail.as_ref().unwrap().image.as_deref(), Some(file.as_str()));
}

fn with_clipboard() -> Launcher {
    let mut launcher = Launcher::start();
    launcher.install_bundled("clipboard");
    launcher
}

fn copy(launcher: &Launcher, text: &str) {
    set_clipboard(text);
    wait_until(&format!("{text:?} to be recorded"), || newest(launcher).as_deref() == Some(text));
}

/// Two files in the test's folder, as `files/a.txt` and `files/b.txt`.
fn make_files(launcher: &Launcher) -> (String, String) {
    let dir = launcher.home.join("files");
    std::fs::create_dir_all(&dir).unwrap();
    let paths = ["a.txt", "b.txt"].map(|name| {
        std::fs::write(dir.join(name), name).unwrap();
        dir.join(name).display().to_string()
    });
    (paths[0].clone(), paths[1].clone())
}

/// Copies `RED_PNG` as PNG data and waits for the recorder; returns the file it saved it as.
fn copy_image(launcher: &Launcher) -> String {
    assert!(copy_png(&launcher.home.join("red.png")));
    let saved = launcher.home.join("clipboard");
    wait_until("the image to be recorded", || {
        newest(launcher).is_some_and(|text| text.starts_with(&saved.display().to_string()))
    });
    newest(launcher).unwrap()
}

/// Copies files as Finder does, one file URL per pasteboard item, and waits for the recorder.
fn copy_files(launcher: &Launcher, paths: &[&str]) {
    let script = r#"ObjC.import("AppKit");
        function run(paths) {
            const board = $.NSPasteboard.generalPasteboard;
            board.clearContents;
            board.writeObjects($(paths.map(path => $.NSURL.fileURLWithPath(path))));
            // A pasteboard can lose all but the first item once the app that wrote it quits.
            delay(1);
        }"#;
    let status =
        Command::new("osascript").args(["-l", "JavaScript", "-e", script]).args(paths).output().unwrap().status;
    assert!(status.success());
    let text = paths.join("\n");
    wait_until(&format!("{text:?} to be recorded"), || newest(launcher).as_deref() == Some(text.as_str()));
}

fn newest(launcher: &Launcher) -> Option<String> {
    let bytes = std::fs::read(launcher.home.join("clipboard.json")).ok()?;
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&bytes).ok()?;
    Some(entries.first()?["text"].as_str()?.to_string())
}
