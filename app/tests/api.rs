mod support;
use support::*;

#[test]
fn exec_returns_stdout_and_status() {
    let mut launcher = Launcher::start();
    launcher.install(
        "exec.lua",
        r#"return { search = function(q)
            local out, status = luacast.exec("/bin/echo", { q })
            local _, failed, err = luacast.exec("/bin/sh", { "-c", "echo oops >&2; exit 3" })
            return { { title = out:gsub("\n", "") .. " " .. status .. " " .. failed .. " " .. err:gsub("\n", "") } }
        end }"#,
    );
    launcher.type_text("hello");
    launcher.listed("hello 0 3 oops");
}

#[test]
fn exec_returns_when_the_program_ends_though_one_it_left_running_holds_its_error_output() {
    let mut launcher = Launcher::start();
    launcher.install(
        "leave.lua",
        r#"return { search = function(q)
            local out = luacast.exec("/bin/sh", { "-c", "sleep 6 >/dev/null & echo left" })
            return { { title = out:gsub("\n", "") .. " " .. q } }
        end }"#,
    );
    launcher.type_text("running");
    launcher.listed("left running");
}

#[test]
fn exec_tells_a_missing_program_from_one_a_signal_ended() {
    let mut launcher = Launcher::start();
    launcher.install(
        "ends.lua",
        r#"return { search = function(q)
            local out, missing, err = luacast.exec("luacast-no-such-program")
            local _, killed = luacast.exec("/bin/sh", { "-c", "kill -9 $$" })
            return { { title = q .. " [" .. out .. "] " .. missing .. " " .. tostring(killed) .. " " .. err } }
        end }"#,
    );
    launcher.type_text("ends");
    launcher.listed("ends [] 127 nil luacast-no-such-program: No such file or directory");
}

#[test]
fn bundled_extension_loads_and_a_user_one_replaces_it() {
    let mut launcher = Launcher::builder().bundled(&[("greet.lua", &echo("bundled"))]).start();
    launcher.type_text("hi");
    launcher.listed("bundled hi");
    launcher.install("greet.lua", &echo("user"));
    launcher.type_text("hey");
    let snapshot = launcher.results("hey");
    assert_eq!(snapshot.titles(), vec!["user hey"]);
}

#[test]
fn fs_lists_folders() {
    let mut launcher = Launcher::start();
    std::fs::create_dir_all(launcher.home.join("files")).unwrap();
    std::fs::write(launcher.home.join("files/a.txt"), "").unwrap();
    std::fs::write(launcher.home.join("files/b.txt"), "").unwrap();
    launcher.install(
        "files.lua",
        r#"return { search = function(q)
            local dir = luacast.dir .. "/files"
            return { { title = table.concat(luacast.fs.list(dir), ",") .. " " .. #luacast.fs.list(dir .. "/none") } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("a.txt,b.txt 0");
}

#[test]
fn fs_expands_the_home_folder() {
    let mut launcher = Launcher::start();
    launcher.install(
        "expand.lua",
        r#"return { search = function(q)
            local expand = luacast.fs.expand
            return { { title = expand("~/a") .. " " .. expand("~") .. " " .. expand("/b/~/c") } }
        end }"#,
    );
    launcher.type_text("x");
    let home = std::env::var("HOME").unwrap();
    launcher.listed(&format!("{home}/a {home} /b/~/c"));
}

#[test]
fn fs_lists_the_entry_modified_last_first_when_asked() {
    let mut launcher = Launcher::start();
    let files = launcher.home.join("files");
    std::fs::create_dir_all(&files).unwrap();
    for (name, hours_ago) in [("a.txt", 1), ("b.txt", 2), ("c.txt", 0)] {
        std::fs::write(files.join(name), "").unwrap();
        std::fs::File::options()
            .write(true)
            .open(files.join(name))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(hours_ago * 3600))
            .unwrap();
    }
    launcher.install(
        "newest.lua",
        r#"return { search = function(q)
            local dir = luacast.dir .. "/files"
            return { { title = table.concat(luacast.fs.list(dir, "newest"), ",")
                .. " " .. #luacast.fs.list(dir .. "/none", "newest")
                .. " " .. tostring(pcall(luacast.fs.list, dir, "oldest")) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("c.txt,a.txt,b.txt 0 false");
}

#[test]
fn json_encodes_tables_with_sorted_keys() {
    let mut launcher = Launcher::start();
    launcher.install(
        "encode.lua",
        r#"return { search = function(q)
            local value = luacast.json.decode([[{"zeta": [1, 2.5, "a \"b\"\n"], "alpha": {"on": true, "none": null}}]])
            value.empty = {}
            value.added = { { name = q } }
            local file = io.open(luacast.dir .. "/encoded.json", "w")
            file:write(luacast.json.encode(value), "\n")
            file:close()
            return { { title = "encoded " .. tostring(pcall(luacast.json.encode, { print }))
                .. " " .. tostring(pcall(luacast.json.encode, { [10] = "ten" })) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("encoded false false");
    assert_eq!(
        std::fs::read_to_string(launcher.home.join("encoded.json")).unwrap(),
        r#"{
  "added": [
    {
      "name": "x"
    }
  ],
  "alpha": {
    "none": null,
    "on": true
  },
  "empty": [],
  "zeta": [
    1,
    2.5,
    "a \"b\"\n"
  ]
}
"#
    );
}

#[test]
fn json_enforces_rfc8259_edge_cases_and_limits() {
    let mut launcher = Launcher::start();
    launcher.install(
        "json_edges.lua",
        r#"return { search = function(q)
            local j = luacast.json
            assert(j.decode([["\uD83D\uDE00"]]) == "😀")
            assert(j.decode([["\u0000\/"]]) == "\0/")
            assert(j.encode("\0\1\31") == [["\u0000\u0001\u001f"]])
            assert(j.decode("null") == j.null)
            assert(not pcall(function() j.null.x = 1 end))
            assert(j.encode(j.decode([[{"a":{}}]])) == "{\n  \"a\": {}\n}")
            assert(j.encode(j.object()) == "{}")
            local precise = 1.00000000000001
            assert(j.decode(j.encode(precise)) == precise)
            local bad_json = {
                "", "   ", "01", "1.", "+1", "-", "1e", "1e999", "-1e999",
                "\"\\uD800\"", "\"\\uD800\\u0041\"", "\"\\uDC00\"",
                "\"\\u  41\"", "\"\\u+041\"", "\"\\u-001\"",
                "\"a\nb\"", "\"a\0b\"", "\"\255\"", "[1,]", "{\"a\":1,}",
                string.rep("[", 200) .. string.rep("]", 200),
            }
            for _, sample in ipairs(bad_json) do
                assert(not pcall(j.decode, sample), "should reject: " .. string.format("%q", sample))
            end
            local cyc = {}
            cyc.self = cyc
            assert(not pcall(j.encode, cyc))
            assert(not pcall(j.encode, 0 / 0))
            assert(not pcall(j.encode, math.huge))
            local deep = {}
            local cur = deep
            for _ = 1, 200 do cur[1] = {}; cur = cur[1] end
            assert(not pcall(j.encode, deep))
            return { { title = "ok " .. q } }
        end }"#,
    );
    launcher.type_text("edge");
    launcher.listed("ok edge");
}

#[test]
fn json_worker_survives_invalid_utf8_and_unencodable_rows_and_clears_object_config() {
    let mut launcher = Launcher::builder().config(r#"{ "aliases": { "Safari": "sf" } }"#).start();
    launcher.install(
        "resilient.lua",
        r#"return { search = function(q)
            if q == "clear" then
                luacast.config.aliases = {}
                return { { title = "cleared" } }
            elseif q == "utf8" then
                return { { title = "bad:" .. ("한글"):sub(1, 2) } }
            elseif q == "nan" then
                return { { title = "bad", score = 0 / 0 } }
            end
            return { { title = "alive " .. q } }
        end }"#,
    );
    launcher.type_text("clear");
    launcher.listed("cleared");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap();
    assert_eq!(saved["aliases"], serde_json::json!({}));

    launcher.type_text("utf8");
    let row = launcher.results("utf8").rows.swap_remove(0);
    assert!(row.title.starts_with("bad:\u{FFFD}"), "unexpected title: {}", row.title);

    launcher.type_text("nan");
    launcher.wait_for("non-finite JSON error status", |s| s.status.contains("non-finite"));

    launcher.type_text("after");
    launcher.listed("alive after");
}

#[test]
fn store_keeps_values_in_the_extension_json_file() {
    let mut launcher = Launcher::start();
    launcher.install(
        "counter.lua",
        r#"return { search = function(q)
            local count = (luacast.store.get("count") or 0) + 1
            luacast.store.set("count", count)
            return { { title = "count " .. count } }
        end }"#,
    );
    launcher.type_text("a");
    launcher.listed("count 1");
    launcher.type_text("ab");
    launcher.listed("count 2");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(launcher.data().join("counter.json")).unwrap()).unwrap();
    assert_eq!(saved["count"], 2);
}

#[test]
fn clipboard_writes() {
    let mut launcher = Launcher::start();
    set_clipboard("before");
    launcher.install(
        "clip.lua",
        r#"return { search = function(q)
            luacast.clipboard.write("after " .. q)
            return { { title = "wrote " .. q } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("wrote x");
    assert_eq!(clipboard(), "after x");
}

#[test]
fn open_opens_a_path() {
    let mut launcher = Launcher::start();
    launcher.install(
        "opens.lua",
        r#"return { search = function(q) return { { title = "open " .. q, run = function()
            luacast.open("/tmp/a b")
        end } } end }"#,
    );
    launcher.type_text("x");
    launcher.listed("open x");
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["/tmp/a b"]);
}

#[test]
fn open_reveals_a_path_in_finder_or_opens_it_in_the_text_editor() {
    let mut launcher = Launcher::start();
    launcher.install(
        "opens.lua",
        r#"return { search = function(q) return { { title = "open " .. q, run = function()
            luacast.open("/tmp/a b", "reveal")
            luacast.open("/tmp/a b", "edit")
            luacast.open("/tmp/a b", "print")
        end } } end }"#,
    );
    launcher.type_text("x");
    launcher.listed("open x");
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["-R", "/tmp/a b"]);
    assert_eq!(launcher.opened(), ["-t", "/tmp/a b"]);
    launcher.wait_for("the unknown way refused", |s| s.status.contains(r#"open cannot "print""#));
}

#[test]
fn action_performs_the_selected_rows_nth_action() {
    let mut launcher = Launcher::start();
    let marker = launcher.home.join("shown");
    launcher.install(
        "file.lua",
        &format!(
            r#"return {{ keyword = "file", search = function(q)
                return {{ {{ title = "file " .. q, actions = {{
                    {{ title = "Show in Finder", run = function() luacast.exec("/usr/bin/touch", {{ "{}" }}) end }},
                    {{ title = "Copy Path", copy = "/tmp/" .. q }},
                }} }} }}
            end }}"#,
            marker.display()
        ),
    );
    launcher.send("toggle");
    launcher.type_text("file a");
    let snapshot = launcher.listed("file a");
    assert_eq!(snapshot.rows[0].actions, vec!["Show in Finder", "Copy Path"]);
    launcher.send("action 2");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    // The extension copies on its own thread, a moment after the launcher hides.
    wait_until("the path to be copied", || clipboard() == "/tmp/a");

    launcher.send("toggle");
    launcher.type_text("file b");
    launcher.listed("file b");
    launcher.send("action 1");
    launcher.wait_for("the launcher to hide", |s| !s.visible);
    wait_until("the action to run", || marker.exists());
}

#[test]
fn search_is_told_whether_its_keyword_was_typed() {
    let mut launcher = Launcher::start();
    launcher.install(
        "probe.lua",
        r#"return { keyword = "probe", search = function(q, ctx)
            return { { title = "[" .. q .. "] " .. tostring(ctx.keyword) } }
        end }"#,
    );
    launcher.install("alias.lua", r#"return { query = function(q) if q == "pb" then return "probe aliased" end end }"#);
    launcher.type_text("probe it");
    assert_eq!(launcher.results("probe it").titles(), ["[it] true"]);
    launcher.type_text("probe");
    assert_eq!(launcher.results("probe").titles(), ["[] true"]);
    // A plain search runs keyword extensions too, with everything typed.
    launcher.type_text("probes it");
    assert_eq!(launcher.results("probes it").titles(), ["[probes it] false"]);
    // The keyword is looked for in the query the hooks rewrote.
    launcher.type_text("pb");
    assert_eq!(launcher.results("pb").titles(), ["[aliased] true"]);
    // The text arrives without the spaces around it, with the keyword or without.
    launcher.type_text("probe   it  ");
    assert_eq!(launcher.results("probe   it  ").titles(), ["[it] true"]);
    launcher.type_text("  probes it ");
    assert_eq!(launcher.results("  probes it ").titles(), ["[probes it] false"]);
}

#[test]
fn a_keyword_typed_alone_lists_its_extension_rows_above_the_plain_search_unless_it_is_keyword_only() {
    let mut launcher = Launcher::start();
    for (name, fields, rows) in [
        (
            "qwk",
            r#"keyword = "qwk","#,
            r#"{ title = "qwk [" .. q .. "] " .. tostring(ctx.keyword) }, { title = "qwk second" }"#,
        ),
        (
            "qcmd",
            r#"keyword = "qcmd", keyword_only = true,"#,
            r#"{ title = "qcmd [" .. q .. "] " .. tostring(ctx.keyword) }"#,
        ),
        ("plain", "", r#"{ title = "plain [" .. q .. "] " .. tostring(ctx.keyword), score = 100 }"#),
    ] {
        launcher.install(
            &format!("{name}.lua"),
            &format!("return {{ {fields} search = function(q, ctx) return {{ {rows} }} end }}"),
        );
    }
    launcher.type_text("qwk");
    assert_eq!(launcher.results("qwk").titles(), ["qwk [] true", "qwk second", "plain [qwk] false"]);
    launcher.type_text("qcmd");
    assert_eq!(launcher.results("qcmd").titles(), ["qcmd [] true"]);
    launcher.type_text("qwk ");
    assert_eq!(launcher.results("qwk ").titles(), ["qwk [] true", "qwk second"]);
    launcher.type_text("qwk x");
    assert_eq!(launcher.results("qwk x").titles(), ["qwk [x] true", "qwk second"]);
}

#[test]
fn config_is_the_config_file_as_it_is_now() {
    let mut launcher = Launcher::builder().config(r#"{ "greeting": "hello" }"#).start();
    launcher.install(
        "greet.lua",
        r#"return { search = function(q)
            return { { title = q .. " " .. (luacast.config.greeting or "default") } }
        end }"#,
    );
    launcher.type_text("a");
    launcher.listed("a hello");
    launcher.write_config(r#"{ "greeting": "hi" }"#);
    launcher.type_text("b");
    launcher.listed("b hi");
    // The `set` control command's path: the app writes the file itself.
    launcher.send("set greeting hey");
    launcher.type_text("c");
    launcher.listed("c hey");
    // A file that does not parse reads as an empty one: the extension's own default, not an error.
    launcher.write_config("{ not json");
    launcher.type_text("d");
    launcher.listed("d default");
}

#[test]
fn a_failed_run_shows_its_error_naming_the_extension() {
    let mut launcher = Launcher::start();
    launcher.install(
        "runs.lua",
        r#"return { search = function(q) return { { title = "run " .. q, run = function() error("boom") end } } end }"#,
    );
    launcher.type_text("x");
    let after = launcher.listed("run x").runs_finished;
    launcher.send("enter");
    let status = launcher.ran(after).status;
    assert!(status.starts_with("Error in runs.lua: ") && status.contains("boom"), "{status}");
}

#[test]
fn config_takes_a_value_and_saves_the_file_with_its_other_fields() {
    let mut launcher = Launcher::builder().config(r#"{ "theme": "light", "favorites": ["Calendar"] }"#).start();
    launcher.install(
        "favor.lua",
        r#"return { search = function(q)
            if q == "clear" then
                luacast.config.favorites = {}
            elseif q == "wrong" then
                luacast.config.favorites = "Calculator"
            else
                luacast.config.favorites = { "Calendar", q }
            end
            return { { title = q .. " " .. table.concat(luacast.config.favorites, ",") } }
        end }"#,
    );
    launcher.type_text("Chess");
    launcher.listed("Chess Calendar,Chess");
    let saved = |launcher: &Launcher| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap()
    };
    assert_eq!(saved(&launcher), serde_json::json!({ "theme": "light", "favorites": ["Calendar", "Chess"] }));
    // A value the setting cannot take is refused.
    launcher.type_text("wrong");
    launcher.listed("wrong Calendar,Chess");
    launcher.type_text("clear");
    launcher.listed("clear ");
    assert_eq!(saved(&launcher), serde_json::json!({ "theme": "light", "favorites": [] }));
}

#[test]
fn fs_stat_follows_links_and_tells_when_a_file_changed() {
    let mut launcher = Launcher::start();
    let file = launcher.home.join("stat.txt");
    std::fs::write(&file, "").unwrap();
    std::os::unix::fs::symlink(&file, launcher.home.join("link")).unwrap();
    launcher.install(
        "stat.lua",
        r#"return { search = function(q)
            local stat = luacast.fs.stat(luacast.dir .. "/link")
            local age = os.time() - stat.modified
            local fresh = age >= -1 and age < 60 and stat.added >= stat.modified - 1
            return { { title = stat.real, subtitle = tostring(fresh) .. " " .. tostring(luacast.fs.stat("/none")) } }
        end }"#,
    );
    launcher.type_text("x");
    let row = launcher.results("x").rows.swap_remove(0);
    assert_eq!(row.title, file.canonicalize().unwrap().display().to_string());
    assert_eq!(row.subtitle, "true nil");
}

#[test]
fn fs_lists_a_decomposed_hangul_name_composed() {
    let mut launcher = Launcher::start();
    std::fs::create_dir_all(launcher.home.join("files")).unwrap();
    // 한 as its three jamo, the way Finder names a file.
    std::fs::write(launcher.home.join("files/\u{1112}\u{1161}\u{11ab}.txt"), "").unwrap();
    launcher.install(
        "hangul.lua",
        r#"return { search = function(q)
            local name = luacast.fs.list(luacast.dir .. "/files")[1]
            return { { title = tostring(name == "한.txt") .. " " .. tostring(io.open(luacast.dir .. "/files/" .. name) ~= nil) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("true true");
}

#[test]
fn plist_reads_a_property_list_as_a_table() {
    let mut launcher = Launcher::start();
    let info = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.example.app</string>
<key>LSUIElement</key><true/>
<key>CFBundleDocumentTypes</key><array><dict><key>CFBundleTypeName</key><string>Text</string></dict></array>
</dict></plist>"#;
    std::fs::write(launcher.home.join("Info.plist"), info).unwrap();
    launcher.install(
        "plist.lua",
        r#"return { search = function(q)
            local info = luacast.plist.read(luacast.dir .. "/Info.plist")
            return { { title = info.CFBundleIdentifier .. " " .. tostring(info.LSUIElement)
                .. " " .. info.CFBundleDocumentTypes[1].CFBundleTypeName
                .. " " .. tostring(luacast.plist.read(luacast.dir .. "/none.plist")) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("com.example.app true Text nil");
}

#[test]
fn plist_reads_binary_entities_utf8_numbers_dates_and_data() {
    let mut launcher = Launcher::start();
    let long = "가".repeat(120);
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Amp</key><string>A &amp; B &lt;C&gt;</string>
<key>Hangul</key><string>카카오톡</string>
<key>Long</key><string>{long}</string>
<key>Count</key><integer>42</integer>
<key>Ratio</key><real>1.5</real>
<key>Flag</key><false/>
<key>Stamp</key><date>2026-01-02T03:04:05Z</date>
<key>Blob</key><data>aGVsbG8=</data>
</dict></plist>"#
    );
    let xml_path = launcher.home.join("xml.plist");
    let bin_path = launcher.home.join("bin.plist");
    std::fs::write(&xml_path, xml).unwrap();
    let status = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "binary1", "-o"])
        .arg(&bin_path)
        .arg(&xml_path)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(std::fs::read(&bin_path).unwrap().starts_with(b"bplist"));
    std::fs::write(launcher.home.join("bad.plist"), "not a plist").unwrap();

    launcher.install(
        "plist_rich.lua",
        r#"return { search = function(q)
            local function check(p)
                local v = luacast.plist.read(p)
                return v.Amp == "A & B <C>"
                    and v.Hangul == "카카오톡"
                    and v.Long == string.rep("가", 120)
                    and v.Count == 42 and math.type(v.Count) == "integer"
                    and v.Ratio == 1.5 and math.type(v.Ratio) == "float"
                    and v.Flag == false
                    and v.Stamp == 1767323045
                    and v.Blob == "hello"
            end
            return { { title = tostring(check(luacast.dir .. "/xml.plist"))
                .. " " .. tostring(check(luacast.dir .. "/bin.plist"))
                .. " " .. tostring(luacast.plist.read(luacast.dir .. "/bad.plist")) } }
        end }"#,
    );
    launcher.type_text("x");
    launcher.listed("true true nil");
}

#[test]
fn an_extension_that_asks_for_it_searches_an_empty_text() {
    let mut launcher = Launcher::start();
    launcher.install(
        "always.lua",
        r#"return { empty = true, search = function(q) return { { title = "[" .. q .. "]" } } end }"#,
    );
    launcher.install("typed.lua", &echo("typed"));
    launcher.type_text("x");
    let shown = launcher.results("x");
    let mut typed = shown.titles();
    typed.sort();
    assert_eq!(typed, ["[x]", "typed x"]);
    launcher.type_text("");
    assert_eq!(launcher.results("").titles(), ["[]"]);
}

#[test]
fn loaded_runs_once_an_extension_has_loaded_and_the_icons_it_returns_load_before_any_search() {
    let mut launcher = Launcher::start();
    // The three apps of the harness, which the apps extension's own `loaded` names.
    launcher.wait_for("the apps' icons", |s| s.icons_loaded == 3);
    let staged = launcher.home.join("iconic");
    std::fs::create_dir(&staged).unwrap();
    std::fs::write(
        staged.join("badge.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8"/></svg>"#,
    )
    .unwrap();
    std::fs::write(
        staged.join("init.lua"),
        r#"return { search = function() return {} end, loaded = function() return { icons = { "badge.svg" } } end }"#,
    )
    .unwrap();
    launcher.move_in(&staged, "iconic");
    launcher.wait_for("the icon in the extension's folder", |s| s.icons_loaded == 4);
}

#[test]
fn a_row_whose_icon_is_an_application_shows_that_applications_icon() {
    let mut launcher = Launcher::start();
    launcher.install(
        "chess.lua",
        r#"return { search = function(q) return { { title = "chess " .. q, icon = "/System/Applications/Chess.app" } } end }"#,
    );
    launcher.type_text("x");
    let drawn = launcher.wait_for("the Chess icon", |s| s.rows.first().is_some_and(|row| row.icon.is_some()));
    assert_eq!(drawn.rows[0].icon.as_deref(), Some("/System/Applications/Chess.app"));
}

#[test]
fn exec_accepts_cwd_stdin_env_timeout_and_max_bytes() {
    let mut launcher = Launcher::start();
    let sub = launcher.home.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    launcher.install(
        "exec_opts.lua",
        r#"return { search = function(q)
            local pwd = luacast.exec("/bin/pwd", {}, { cwd = luacast.dir .. "/sub" }):gsub("\n", "")
            local piped, st1 = luacast.exec("/bin/cat", {}, { stdin = "from-" .. q })
            local env_out = luacast.exec("/bin/sh", { "-c", "printf '%s|%s' \"$LC_TEST\" \"$HOME\"" }, {
                env = { LC_TEST = "yes", HOME = false },
            })
            local exact, st2, _, tr2 = luacast.exec("/usr/bin/printf", { "12345" }, { max_bytes = 5 })
            local cut, st3, _, tr3 = luacast.exec("/usr/bin/printf", { "123456789" }, { max_bytes = 5 })
            local _, st4, _, tr4 = luacast.exec("/bin/sleep", { "2" }, { timeout = 0.05 })
            return { {
                title = table.concat({
                    pwd:match("[^/]+$"), piped, tostring(st1), env_out,
                    exact, tostring(st2), tostring(tr2),
                    cut, tostring(st3), tostring(tr3),
                    tostring(st4), tostring(tr4),
                }, " "),
            } }
        end }"#,
    );
    launcher.type_text("ok");
    launcher.listed("sub from-ok 0 yes| 12345 0 false 12345 nil true nil false");
}

#[test]
fn http_request_sends_method_headers_and_json_body() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        let body = r#"{"ok":true}"#;
        let resp = format!("HTTP/1.1 201 Created\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(resp.as_bytes()).unwrap();
        req
    });

    let mut launcher = Launcher::start();
    launcher.install(
        "http_req.lua",
        &format!(
            r#"return {{ keyword = "req", keyword_only = true, search = function(q)
                local body, code = luacast.http.request("http://{addr}/items", {{
                    method = "POST",
                    headers = {{ ["X-Token"] = "secret" }},
                    json = {{ name = q }},
                }})
                return {{ {{ title = code .. " " .. tostring(luacast.json.decode(body).ok) }} }}
            end }}"#
        ),
    );
    launcher.type_text("req demo");
    launcher.listed("201 true");
    let received = server.join().unwrap();
    assert!(received.starts_with("POST /items HTTP/1.1"), "{received}");
    assert!(received.to_ascii_lowercase().contains("x-token: secret"), "{received}");
    assert!(received.to_ascii_lowercase().contains("content-type: application/json"), "{received}");
    assert!(received.ends_with(r#"{"name":"demo"}"#), "{received}");
}

#[test]
fn fs_mkdir_store_update_and_debounce_work() {
    let mut launcher = Launcher::start();
    launcher.install(
        "helpers.lua",
        r#"return {
            keyword = "hlp",
            keyword_only = true,
            debounce = 150,
            search = function(q)
                luacast.fs.mkdir(luacast.dir .. "/deep/nested/dir")
                local hits = luacast.store.update("hits", function(n) return (n or 0) + 1 end)
                return { { title = q .. ":" .. hits .. ":" .. tostring(luacast.fs.stat(luacast.dir .. "/deep/nested/dir") ~= nil) } }
            end,
        }"#,
    );
    // Rapid typing supersedes earlier debounced searches so only the final query runs `search`.
    launcher.type_text("hlp a");
    launcher.type_text("hlp ab");
    launcher.type_text("hlp abc");
    launcher.listed("abc:1:true");
    assert!(!launcher.data().join("helpers.json.tmp").exists());
}

#[test]
fn notify_keep_open_refresh_and_set_query_update_launcher_in_place() {
    let mut launcher = Launcher::start();
    launcher.install(
        "stay.lua",
        r#"local count = 0
        return {
            keyword = "stay",
            keyword_only = true,
            search = function(q)
                return { {
                    title = q .. " #" .. count,
                    keep_open = true,
                    run = function()
                        count = count + 1
                        luacast.notify("Bumped to " .. count)
                        luacast.ui.refresh()
                    end,
                    actions = {
                        {
                            title = "Jump",
                            keep_open = true,
                            run = function() luacast.ui.set_query("stay next") end,
                        },
                    },
                } }
            end,
        }"#,
    );
    launcher.send("toggle");
    launcher.type_text("stay top");
    let before = launcher.listed("top #0").runs_finished;
    launcher.send("enter");
    launcher.ran(before);
    let refreshed = launcher.listed("top #1");
    assert!(refreshed.visible);
    assert_eq!(refreshed.status, "Bumped to 1");

    let before_jump = refreshed.runs_finished;
    launcher.send("action 1");
    launcher.ran(before_jump);
    let jumped = launcher.listed("next #1");
    assert!(jumped.visible);
    assert_eq!(jumped.query, "stay next");
}

#[test]
fn keywords_unload_and_extensions_introspection_work() {
    let mut launcher = Launcher::builder().config(r#"{ "disabled": ["off.lua"] }"#).start();
    std::fs::write(launcher.extensions().join("off.lua"), echo("off")).unwrap();
    let after = launcher.snapshot().status_events;
    let staged = launcher.home.join("broken.lua");
    std::fs::write(&staged, "return { nope = true }").unwrap();
    std::fs::rename(&staged, launcher.extensions().join("broken.lua")).unwrap();
    launcher.status("Error in broken.lua:", after);

    launcher.install(
        "multi.lua",
        r#"return {
            keywords = { "gh", "pr" },
            keyword_only = true,
            unload = function() luacast.store.set("unloaded", true) end,
            search = function(q, ctx)
                local summary = {}
                for _, ext in ipairs(luacast.extensions()) do
                    if ext.name == "multi.lua" or ext.name == "broken.lua" or ext.name == "off.lua" then
                        summary[#summary + 1] = ext.name .. "=" .. ext.status .. ":" .. ext.source
                    end
                end
                return { {
                    title = tostring(ctx.trigger) .. ":" .. q .. ":" .. tostring(luacast.store.get("unloaded")),
                    subtitle = table.concat(summary, ","),
                } }
            end,
        }"#,
    );
    launcher.type_text("gh repo");
    let first = launcher.listed("gh:repo:nil");
    assert_eq!(first.rows[0].subtitle, "broken.lua=error:user,multi.lua=ready:user,off.lua=disabled:user");

    launcher.type_text("pr 42");
    launcher.listed("pr:42:nil");

    // Reloading runs the outgoing VM's `unload()` before starting the new one.
    launcher.install(
        "multi.lua",
        r#"return {
            keywords = { "gh", "pr" },
            keyword_only = true,
            search = function(q, ctx)
                return { { title = tostring(ctx.trigger) .. ":" .. q .. ":" .. tostring(luacast.store.get("unloaded")) } }
            end,
        }"#,
    );
    launcher.type_text("pr 99");
    launcher.listed("pr:99:true");
}

#[test]
fn meta_types_file_is_written_on_startup_and_covers_luacast_globals() {
    let mut launcher = Launcher::start();
    let types = std::fs::read_to_string(launcher.home.join("types/luacast.lua")).unwrap();
    assert!(types.starts_with("---@meta\n"));
    launcher.install(
        "keys.lua",
        r#"return { keyword = "keys", keyword_only = true, search = function()
            local names = {}
            for k in pairs(luacast) do names[#names + 1] = k end
            table.sort(names)
            return { { title = table.concat(names, ",") } }
        end }"#,
    );
    launcher.type_text("keys");
    let listed = launcher.results("keys");
    let keys = &listed.rows[0].title;
    for key in keys.split(',') {
        let needle = format!("---@field {key} ");
        assert!(types.contains(&needle), "types/luacast.lua missing {needle}");
    }
}
