// The last row that searches the web, and the first words that search one site.

mod support;

use support::*;

const GOOGLE: &str = "https://www.google.com/search?q=";

fn with_web(config: &str) -> Launcher {
    let mut launcher = Launcher::builder().config(config).start();
    launcher.install_bundled("web");
    launcher.send("toggle");
    launcher
}

/// What Enter opens for `query`.
fn enter(launcher: &mut Launcher, query: &str) -> String {
    if !launcher.snapshot().visible {
        launcher.send("toggle");
    }
    launcher.type_text(query);
    launcher.results(query);
    launcher.send("enter");
    launcher.opened().concat()
}

#[test]
fn text_that_matches_nothing_searches_the_web() {
    let mut launcher = with_web("{}");
    launcher.type_text("김치찌개 100%");
    assert_eq!(launcher.results("김치찌개 100%").titles(), ["Search the web for “김치찌개 100%”"]);
    assert_eq!(enter(&mut launcher, "김치찌개 100%"), format!("{GOOGLE}%EA%B9%80%EC%B9%98%EC%B0%8C%EA%B0%9C%20100%25"));
}

#[test]
fn the_web_row_is_below_every_match() {
    let mut launcher = with_web("{}");
    launcher.type_text("cal");
    let sources: Vec<String> = launcher.results("cal").rows.into_iter().map(|row| row.source).collect();
    assert_eq!(sources, ["apps", "apps", "web"]);
}

#[test]
fn a_first_word_searches_its_site() {
    let mut launcher = with_web("{}");
    let translate =
        |to: &str, text: &str| format!("https://translate.google.com/?sl=auto&tl={to}&op=translate&text={text}");
    for (query, url) in [
        ("g rust", format!("{GOOGLE}rust")),
        ("nv rust", "https://search.naver.com/search.naver?query=rust".into()),
        ("tr hello", translate("ko", "hello")),
        ("tr 밥", translate("en", "%EB%B0%A5")),
        ("gg rust", format!("{GOOGLE}gg%20rust")),
    ] {
        assert_eq!(enter(&mut launcher, query), url, "{query}");
    }
}

#[test]
fn the_config_replaces_the_sites() {
    let mut launcher = with_web(r#"{ "web_searches": { "gh": "https://github.com/search?q=%s" } }"#);
    assert_eq!(enter(&mut launcher, "gh rune"), "https://github.com/search?q=rune");
    launcher.type_text("g rune");
    let snapshot = launcher.results("g rune");
    assert!(snapshot.rows.is_empty(), "{snapshot:?}");
}

#[test]
fn the_web_row_waits_for_slower_extensions() {
    let mut launcher = with_web("{}");
    launcher.install(
        "slow.lua",
        r#"return { search = function(q)
            luacast.sleep(500)
            return { { title = "slow " .. q, url = "slow:" .. q, score = 20 } }
        end }"#,
    );
    launcher.type_text("zzz");
    std::thread::sleep(std::time::Duration::from_millis(250));
    launcher.send("enter");
    let early = launcher.snapshot();
    assert!(early.searching && early.visible && early.rows.is_empty(), "{early:?}");
    assert_eq!(launcher.results("zzz").titles(), ["slow zzz", "Search the web for “zzz”"]);
    assert_eq!(enter(&mut launcher, "zzz"), "slow:zzz");
}

#[test]
fn a_run_hotkey_does_not_search_the_web_for_a_row_that_is_gone() {
    let mut launcher = Launcher::builder()
        .config(r#"{ "hotkeys": { "ctrl+alt+shift+f11": { "run": "no such row" }, "ctrl+alt+shift+f12": { "run": "g rust" } } }"#)
        .start();
    launcher.install_bundled("web");
    launcher.send("hotkey ctrl+alt+shift+f11");
    // The web extension takes one job at a time, so by the end of this search it would have opened the page.
    launcher.type_text("zzz");
    launcher.results("zzz");
    launcher.send("hotkey ctrl+alt+shift+f12");
    assert_eq!(launcher.opened().concat(), format!("{GOOGLE}rust"));
}
