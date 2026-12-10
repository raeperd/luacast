mod support;
use support::*;

/// An extension that answers with `title`, scored by `luacast.match`, after `delay` milliseconds.
fn named(title: &str, delay: u64) -> String {
    format!(
        r#"return {{ search = function(q)
            luacast.sleep({delay})
            return {{ {{ title = "{title}", score = luacast.match(q, "{title}") }} }}
        end }}"#
    )
}

#[test]
fn a_prefix_match_is_listed_above_a_substring_match_whichever_returns_first() {
    for (prefix_delay, substring_delay) in [(0, 300), (300, 0)] {
        let mut launcher = Launcher::start();
        launcher.install("prefix.lua", &named("Notepad", prefix_delay));
        launcher.install("substring.lua", &named("Keynote", substring_delay));
        launcher.type_text("note");
        let snapshot = launcher.results("note");
        assert_eq!(snapshot.titles(), vec!["Notepad", "Keynote"]);
        assert_eq!(snapshot.rows.iter().map(|row| row.score).collect::<Vec<_>>(), vec![80., 40.]);
        assert_eq!(snapshot.selected, 0);
    }
}

#[test]
fn a_row_without_a_score_gets_50() {
    let mut launcher = Launcher::start();
    launcher.install("plain.lua", &echo("plain"));
    launcher.type_text("x");
    assert_eq!(launcher.listed("plain x").rows[0].score, 50.);
}

#[test]
fn match_returns_the_tier_of_the_best_match() {
    let mut launcher = Launcher::start();
    launcher.install(
        "tiers.lua",
        r#"return { search = function(q)
            local words = { "editor", "plain" }
            local scores = {}
            for _, text in ipairs({ "text edit", "TEXT", "edit", "plai", "xt e", "zzz" }) do
                scores[#scores + 1] = tostring(luacast.match(text, "Text Edit", words))
            end
            -- The letters in order count only when asked for.
            scores[#scores + 1] = tostring(luacast.match("txdt", "Text Edit", words, true))
            return { { title = table.concat(scores, " ") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("100 80 60 55 40 nil 20");
}

#[test]
fn a_last_syllable_still_being_typed_matches_one_tier_lower() {
    let mut launcher = Launcher::start();
    launcher.install(
        "half.lua",
        r#"return { search = function(q)
            local scores = {}
            for _, pair in ipairs({
                { "당ㄱ", "당근" }, { "카카오토", "카카오톡" }, { "그", "근" }, { "달", "닭" },
                { "톳", "토스" }, { "배달의믽", "배달의민족" }, { "당ㄱ", "당구장" }, { "배달으", "배달의민족" },
                { "지ㄷ", "네이버 지도" }, { "옽", "카카오톡" }, { "카카오톡", "카카오톡" }, { "카카", "카카오톡" },
                { "ㅋㅋㅇ", "카카오톡" }, { "당ㄴ", "당근" },
            }) do
                scores[#scores + 1] = tostring(luacast.match(pair[1], pair[2]))
            end
            scores[#scores + 1] = tostring(luacast.match("옽", "카카오톡", nil, true))
            return { { title = table.concat(scores, " ") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("80 80 80 80 80 80 60 60 55 nil 100 80 80 nil 20");
}

#[test]
fn best_keeps_the_rows_the_list_puts_first() {
    let mut launcher = Launcher::start();
    launcher.install(
        "best.lua",
        r#"return { search = function(q)
            return luacast.best({
                { title = "low", score = 40 },
                { title = "first tie", score = 60 },
                { title = "unscored" },
                { title = "second tie", score = 60 },
                { title = "top", score = 80 },
            }, 4)
        end }"#,
    );
    launcher.type_text("x");
    assert_eq!(launcher.results("x").titles(), ["top", "first tie", "second tie", "unscored"]);
}

#[test]
fn an_app_and_an_extension_row_with_the_same_name_get_the_same_score() {
    let mut launcher = Launcher::start();
    for name in ["QuickTime", "My iPhone", "Photo (Beta)", "Don't Starve", "카카오톡"] {
        std::fs::create_dir(launcher.home.join(format!("apps/{name}.app"))).unwrap();
        launcher.install(&format!("{name}.lua"), &named(name, 0));
    }
    for (query, name, score) in [
        ("time", "QuickTime", 60.),
        ("qt", "QuickTime", 50.),
        ("iph", "My iPhone", 60.),
        ("beta", "Photo (Beta)", 60.),
        ("(beta", "Photo (Beta)", 60.),
        ("ds", "Don't Starve", 50.),
        ("ㅋㅋㅇ", "카카오톡", 80.),
    ] {
        launcher.type_text(query);
        let rows = launcher.results(query).rows;
        let scores: Vec<f64> = rows.iter().filter(|row| row.title == name).map(|row| row.score).collect();
        assert_eq!(scores, [score, score], "{query}");
    }
}

#[test]
fn a_direct_answer_ranks_above_an_exact_name_match() {
    let mut launcher = Launcher::start();
    launcher.install("exact.lua", &named("example.com", 0));
    launcher.install_bundled("browser");
    launcher.type_text("example.com");
    assert_eq!(launcher.results("example.com").titles(), vec!["Open in Browser", "example.com"]);
}
