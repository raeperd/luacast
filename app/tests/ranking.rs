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
fn a_query_typed_in_the_wrong_layout_scores_39_down_to_34() {
    let mut launcher = Launcher::start();
    launcher.install(
        "layout.lua",
        r#"return { search = function(q)
            local scores = {}
            for _, case in ipairs({
                { "zkzkdhxhr", "카카오톡" }, { "dhksfy", "완료" }, { "ekfr", "닭" }, { "ekfrrhrl", "닭고기" },
                { "Tkd", "쌍" }, { "zkzk", "카카오톡" }, { "zkzkdhx", "카카오톡" }, { "ekdr", "당근" },
                { "zzd", "카카오톡" }, { "wleh", "네이버 지도" }, { "zkzk", "다음", { "카카오톡" } },
                { "spwl", "네이버 지도" }, { "zkdh", "카카오톡" }, { "ㅡ먀ㅣ", "Mail" }, { "ㅅㄷ그ㅑㅜ미", "Terminal" },
                { "ㅅㄷ그", "Terminal" }, { "ㅠㅣㅕㄷ", "Bluetooth" }, { "ㅁ", "Arc" }, { "z", "카카오톡" },
                { "ㅡ먀ㅣé", "Mail" }, { "term", "Terminal" }, { "카카", "카카오톡" },
            }) do
                scores[#scores + 1] = tostring(luacast.match(case[1], case[2], case[3]))
            end
            scores[#scores + 1] = tostring(luacast.match("zkdh", "카카오톡", nil, true))
            scores[#scores + 1] = tostring(luacast.match("zkxh", "카카오톡", nil, true))
            return { { title = table.concat(scores, " ") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("39 39 39 39 39 38 38 38 38 37 36 35 nil 39 39 38 38 nil nil nil 80 80 34 nil");
}

#[test]
fn a_match_in_the_layout_typed_is_listed_above_a_wrong_layout_match() {
    // `gc` is ㅎㅊ, `er` is ㄷㄱ and 네 is `sp` in the other layout.
    for (query, typed, converted) in
        [("gc", "Google Chrome", "회차별 정리"), ("er", "Docker", "당근"), ("네", "카카오네비", "Spotify")]
    {
        let mut launcher = Launcher::start();
        launcher.install("typed.lua", &named(typed, 0));
        launcher.install("converted.lua", &named(converted, 0));
        launcher.type_text(query);
        let snapshot = launcher.results(query);
        let ours: Vec<&str> =
            snapshot.titles().into_iter().filter(|title| [typed, converted].contains(title)).collect();
        assert_eq!(ours, vec![typed, converted]);
    }
}

#[test]
fn query_words_that_start_words_of_the_name_in_order_match_at_45() {
    let mut launcher = Launcher::start();
    launcher.install(
        "words.lua",
        r#"return { search = function(q)
            local scores = {}
            for _, case in ipairs({
                { "vol up", "Turn Volume Up" }, { "sys info", "System Information" }, { "act mon", "Activity Monitor" },
                { "turn up", "Turn Volume Up" }, { "vol  up", "Turn Volume Up" }, { "text edit", "TextEdit" },
                { "배달 민족", "배달의 민족" }, { "up vol", "Turn Volume Up" }, { "vol dn", "Turn Volume Up" },
                { "s guide", "Today's Guide" }, { "screen saver", "Show Screen Saver" }, { "vol ", "Turn Volume Up" },
                { " vol", "Turn Volume Up" }, { "turn ", "Turn Volume Up" }, { "패ㅣ ㅕㅔ", "Turn Volume Up" },
            }) do
                scores[#scores + 1] = tostring(luacast.match(case[1], case[2]))
            end
            scores[#scores + 1] = tostring(luacast.match("up vol", "Turn Volume Up", nil, true))
            return { { title = table.concat(scores, " ") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("45 45 45 45 45 45 45 nil nil 40 60 nil 40 80 35 nil");
}

#[test]
fn a_query_one_typo_away_from_a_word_start_matches_at_30_when_loose() {
    let mut launcher = Launcher::start();
    launcher.install(
        "typo.lua",
        r#"return { search = function(q)
            local scores = {}
            for _, case in ipairs({
                { "termnal", "Terminal" }, { "termiinal", "Terminal" }, { "termonal", "Terminal" },
                { "temrinal", "Terminal" }, { "chrme", "Google Chrome" }, { "chromme", "Google Chrome" },
                { "chrxme", "Google Chrome" }, { "stuido", "Visual Studio Code" }, { "temri", "Terminal" },
                { "terminall", "Terminal" }, { "temrinal", "Café Terminal" }, { "term", "Terminal" },
                { "rmina", "Terminal" }, { "trmnl", "Terminal" }, { "tremnal", "Terminal" },
                { "temrnal", "Terminal" }, { "temr", "Terminal" }, { "yerminal", "Terminal" },
            }) do
                scores[#scores + 1] = tostring(luacast.match(case[1], case[2], nil, true))
            end
            for _, query in ipairs({ "termnal", "termiinal", "termonal", "temrinal", "stuido" }) do
                scores[#scores + 1] = tostring(luacast.match(query, query == "stuido" and "Visual Studio Code" or "Terminal"))
            end
            return { { title = table.concat(scores, " ") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("30 30 30 30 30 30 30 30 30 30 30 80 40 20 nil nil nil nil nil nil nil nil nil");
}

#[test]
fn a_wrong_layout_substring_scores_above_a_typo_when_loose() {
    let mut launcher = Launcher::start();
    launcher.install(
        "loose.lua",
        r#"return { search = function(q)
            local layout = luacast.match("zkdh", "카카오톡", nil, true)
            local typo = luacast.match("termnal", "Terminal", nil, true)
            return { { title = layout .. " " .. typo .. " " .. tostring(layout > typo) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("34 30 true");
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
