// Search latency as a user feels it: queries typed one keystroke at a time through the real app,
// every bundled extension loaded, timed inside the app from the search's start to its first rows
// and to its settled list. The budgets sit about ten times over the slowest quiet run measured
// (0.78 ms median, 8.7 ms p95) and three to five times over a run on a busy machine, so a slowdown
// of that size fails and a smaller one shows only in the printed report.

mod support;

use std::io::Write;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use support::*;

/// (group, keystrokes): a query without `|` is typed a character at a time; with `|`, each part
/// is one keystroke's text, as the 2-set IME composes Hangul.
const QUERIES: &[(&str, &str)] = &[
    ("default", "term"),
    ("default", "calc"),
    ("default", "activity monitor"),
    ("default", "sys info"),
    ("default", "settings"),
    ("default", "disk"),
    ("default", "qt"),
    ("default", "shutdown"),
    ("default", "vol up"),
    ("default", "blue"),
    ("default", "wifi"),
    ("default", "privacy"),
    ("default", "12*34"),
    ("default", "ㅋ|카|캌|카카|카캉|카카오|카카옽|카카오토|카카오톡"),
    ("default", "ㅋㅋㅇㅌ"),
    ("default", "ㅂㄷㅇㅁㅈ"),
    ("default", "zkzkdhxhr"),
    ("default", "ekdrms"),
    ("default", "ㅅ|ㅅㄷ|ㅅㄷㄱ|ㅅㄷ그|ㅅㄷ그ㅑ|ㅅㄷ그ㅑㅜ|ㅅㄷ그ㅑㅜㅁ|ㅅㄷ그ㅑㅜ미"),
    ("default", "temrinal"),
    ("default", "calulator"),
    ("default", "blietooth"),
    ("default", "zzzzqqq"),
    ("keyword", "emoji rocket"),
    ("keyword", "clip roadmap"),
];
const ROUNDS: usize = 3;
/// Typed once more after the rounds, a keystroke every `PACE` as a person types: what an extension
/// does once a second then falls on one keystroke in ten, in the rounds on one in hundreds.
const PACED: &[(&str, &str)] = &[
    ("default", "term"),
    ("default", "activity monitor"),
    ("default", "settings"),
    ("default", "shutdown"),
    ("default", "calculator"),
    ("default", "disk utility"),
];
const PACE: Duration = Duration::from_millis(100);
const MEDIAN_BUDGET_MS: f64 = 8.;
const P95_BUDGET_MS: f64 = 90.;

// The catalogue of `search_quality.rs`; the harness adds Calculator, Calendar and Activity Monitor.
const APPS: &str = "Mail|Maps|Notes|Reminders|Music|Photos|Preview|TextEdit|Font Book|System Settings|App Store|Books|\
    Contacts|FaceTime|Messages|Podcasts|Stocks|Photo Booth|Image Capture|QuickTime Player|Chess|Dictionary|Automator|\
    Stickies|Utilities/Terminal|Utilities/Disk Utility|Utilities/Console|Utilities/System Information|\
    Utilities/Script Editor|Utilities/Digital Color Meter|Utilities/Audio MIDI Setup|Utilities/Screenshot";
const KOREAN_APPS: [&str; 5] = ["카카오톡", "네이버 지도", "배달의민족", "당근", "토스"];
const CLIPS: &str = "git push origin main|https://example.com/invoices/2025-03|\
    Meeting notes: roadmap review on Friday|SELECT * FROM orders WHERE id = 42|#ff8800|ssh deploy@build-server";

/// One keystroke's search: (round, group, query, ms to the first row, ms to the settled list).
type Timing = (usize, &'static str, String, Option<f64>, f64);

/// Held by a test that times the app: another one running would slow it.
static ALONE: Mutex<()> = Mutex::new(());

#[test]
fn latency() {
    let _alone = ALONE.lock();
    // An empty HOME, so the files extension and anything else reading the home sees nothing.
    let home = std::env::temp_dir().join(format!("luacast-latency-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut launcher = Launcher::builder().every_bundled().command(|command| _ = command.env("HOME", &home)).start();
    for app in APPS.split('|') {
        let link = launcher.home.join(format!("apps/{}.app", app.rsplit('/').next().unwrap()));
        std::os::unix::fs::symlink(format!("/System/Applications/{app}.app"), link).unwrap();
    }
    for name in KOREAN_APPS {
        std::fs::create_dir(launcher.home.join(format!("apps/{name}.app"))).unwrap();
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let clips: Vec<_> = CLIPS
        .split('|')
        .enumerate()
        .map(|(at, text)| serde_json::json!({ "text": text, "at": now - at as u64 }))
        .collect();
    std::fs::write(launcher.home.join("clipboard.json"), serde_json::to_vec(&clips).unwrap()).unwrap();

    let mut timings: Vec<Timing> = Vec::new();
    for round in 1..=ROUNDS + 1 {
        for &(group, keys) in if round > ROUNDS { PACED } else { QUERIES } {
            let prefixes: Vec<String> = match keys.contains('|') {
                true => keys.split('|').map(String::from).collect(),
                false => keys.char_indices().map(|(at, c)| keys[..at + c.len_utf8()].to_string()).collect(),
            };
            for prefix in prefixes {
                if round > ROUNDS {
                    std::thread::sleep(PACE);
                }
                launcher.type_text(&prefix);
                let sent = Instant::now();
                let snapshot = loop {
                    let snapshot = launcher.snapshot();
                    if snapshot.query == prefix && !snapshot.searching && snapshot.settled_ms.is_some() {
                        break snapshot;
                    }
                    assert!(sent.elapsed() < Duration::from_secs(5), "{prefix:?} did not settle: {snapshot:?}");
                    std::thread::sleep(Duration::from_millis(1));
                };
                let settled = snapshot.settled_ms.unwrap();
                let first = snapshot.first_row_ms.or((!snapshot.rows.is_empty()).then_some(settled));
                if round == ROUNDS {
                    match prefix.as_str() {
                        "term" => assert!(snapshot.titles().contains(&"Terminal"), "term: {:?}", snapshot.titles()),
                        "카카오톡" => {
                            assert!(snapshot.titles().contains(&"카카오톡"), "카카오톡: {:?}", snapshot.titles())
                        }
                        _ => {}
                    }
                }
                timings.push((round, group, prefix, first, settled));
            }
        }
    }
    drop(launcher);
    _ = std::fs::remove_dir_all(&home);

    let stats = |mut ms: Vec<f64>| {
        ms.sort_by(f64::total_cmp);
        let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
        (at(0.5), at(0.95), at(1.))
    };
    let warm: Vec<&Timing> = timings.iter().filter(|t| t.0 > 1 && t.0 <= ROUNDS).collect();
    let cold: Vec<&Timing> = timings.iter().filter(|t| t.0 == 1).collect();
    let (median, p95, max) = stats(warm.iter().map(|t| t.4).collect());
    let (first_median, first_p95, first_max) = stats(warm.iter().filter_map(|t| t.3).collect());
    let (cold_median, cold_p95, cold_max) = stats(cold.iter().map(|t| t.4).collect());
    let paced: Vec<f64> = timings.iter().filter(|t| t.0 > ROUNDS).map(|t| t.4).collect();
    let (paced_n, (paced_median, paced_p95, paced_max)) = (paced.len(), stats(paced));
    let mut report = format!("{} keystrokes a round, {ROUNDS} rounds; rounds 2 to {ROUNDS} are warm\n", cold.len());
    report += &format!("first row (warm): median {first_median:.2} ms, p95 {first_p95:.2} ms, max {first_max:.2} ms\n");
    report += &format!("settled (warm):   median {median:.2} ms, p95 {p95:.2} ms, max {max:.2} ms\n");
    report +=
        &format!("settled (cold, round 1): median {cold_median:.2} ms, p95 {cold_p95:.2} ms, max {cold_max:.2} ms\n");
    report += &format!(
        "settled ({paced_n} keystrokes {} ms apart): median {paced_median:.2} ms, p95 {paced_p95:.2} ms, max {paced_max:.2} ms\n",
        PACE.as_millis()
    );
    report += "first keystroke after launch into each extension, then the same keystroke warm (median):\n";
    for prefix in ["t", "emoji ", "emoji r", "clip ", "clip r"] {
        let cold_ms = cold.iter().find(|t| t.2 == prefix).unwrap().4;
        let (warm_ms, ..) = stats(warm.iter().filter(|t| t.2 == prefix).map(|t| t.4).collect());
        report += &format!("  {prefix:?}: {cold_ms:.2} ms cold, {warm_ms:.2} ms warm\n");
    }
    for group in ["default", "keyword"] {
        let (group_median, ..) = stats(warm.iter().filter(|t| t.1 == group).map(|t| t.4).collect());
        report += &format!("{group}: warm median settled {group_median:.2} ms\n");
    }
    let mut slowest = warm.clone();
    slowest.sort_by(|a, b| b.4.total_cmp(&a.4));
    report += "slowest warm keystrokes (settled, first row):\n";
    for t in &slowest[..10] {
        report += &format!(
            "  {:>7.2} ms  {:>7}  round {}  {:?}\n",
            t.4,
            t.3.map_or("-".into(), |f| format!("{f:.2}")),
            t.0,
            t.2
        );
    }
    // libtest captures println! from a passing test; a write to the stderr handle is not captured.
    _ = std::io::stderr().write_all(report.as_bytes());

    assert!(median <= MEDIAN_BUDGET_MS, "median settled {median:.2} ms is over the {MEDIAN_BUDGET_MS} ms budget");
    assert!(p95 <= P95_BUDGET_MS, "p95 settled {p95:.2} ms is over the {P95_BUDGET_MS} ms budget");
    assert!(paced_p95 <= P95_BUDGET_MS, "paced p95 settled {paced_p95:.2} ms is over the {P95_BUDGET_MS} ms budget");
}

// Throughput of the scorer behind `luacast.match`, the call every extension makes per candidate per
// keystroke. The extension uses only the call shape that commit 0b1b066 already had, so the same
// file times older commits too.
const MATCH_BENCH: &str = r#"
local names = {
  "Mail", "Maps", "Notes", "Reminders", "Music", "Photos", "Preview", "TextEdit", "Font Book", "System Settings",
  "App Store", "Books", "Contacts", "FaceTime", "Messages", "Podcasts", "Stocks", "Photo Booth", "Image Capture",
  "QuickTime Player", "Chess", "Dictionary", "Automator", "Stickies", "Terminal", "Disk Utility", "Console",
  "System Information", "Script Editor", "Digital Color Meter", "Audio MIDI Setup", "Screenshot", "Calculator",
  "Calendar", "Activity Monitor", "카카오톡", "네이버 지도", "배달의민족", "당근", "토스", "계산기", "블루투스",
  "Bluetooth", "Wi-Fi", "Displays", "Battery", "Keyboard", "Accessibility", "Privacy & Security",
  "Privacy & Security › Camera", "Privacy & Security › Microphone", "Appearance", "Sound", "Lock Screen",
  "Shut Down", "Turn Volume Up", "Toggle Mute", "Open Trash", "Show Screen Saver", "Wallpaper",
}
local phrases = {
  ["Bluetooth"] = { "블루투스", "wireless" }, ["Displays"] = { "brightness", "monitor" },
  ["Calculator"] = { "계산기" }, ["Shut Down"] = { "power off", "turn off" }, ["Sound"] = { "volume", "audio" },
}
local queries = {
  "t", "te", "term", "calc", "sys info", "priv", "blue", "wifi", "qt", "카", "카카오", "카카오톡", "ㅋㅋㅇㅌ",
  "ㅂㄷㅇㅁㅈ", "zkzkdhxhr", "ekdrms", "ㅅㄷ그ㅑㅜ미", "temrinal", "calulator", "zzzzqqq",
}
local function bench(loose)
  local start, calls = os.clock(), 0
  for _ = 1, 100 do
    for _, q in ipairs(queries) do
      for _, name in ipairs(names) do
        luacast.match(q, name, phrases[name], loose)
        calls = calls + 1
      end
    end
  end
  return (os.clock() - start) * 1e9 / calls, calls
end
return {
  search = function(query)
    if query ~= "match bench" then return {} end
    local strict, calls = bench(false)
    local loose = bench(true)
    return { { title = string.format("strict %.0f ns/call, loose %.0f ns/call, %d calls", strict, loose, calls) } }
  end,
}
"#;

#[test]
fn match_throughput() {
    let _alone = ALONE.lock();
    let mut launcher = Launcher::start();
    launcher.install("match_bench.lua", MATCH_BENCH);
    launcher.type_text("match bench");
    let snapshot =
        launcher.wait_for("the benchmark's row", |s| s.query == "match bench" && !s.searching && !s.rows.is_empty());
    let title = &snapshot.rows[0].title;
    let numbers: Vec<f64> = title.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    assert!(numbers.len() == 3 && numbers.iter().all(|&n| n > 0.), "unparsable benchmark row: {title:?}");
    _ = std::io::stderr().write_all(format!("luacast.match: {title}\n").as_bytes());
}

// `luacast.running()` as the apps extension calls it, at most once a second during a search: the
// first call, an immediate repeat, then repeats after gaps long enough for AppKit's own cache to
// lapse. Lua has no sub-millisecond wall clock, so each call is timed in process CPU time.
// `rc <step>` answers with Chess's pid in one call, or `none`, and that call's time; `rc kill <pid>
// <step>` first kills that pid and calls until Chess leaves the answer, which comes as soon as the
// process is gone and usually before AppKit drops it from the list.
const RUNNING_BENCH: &str = r#"
local function keys(t)
  local out = {}
  for path, pid in pairs(t) do out[#out + 1] = path .. "=" .. pid end
  table.sort(out)
  return table.concat(out, "\n")
end
return {
  search = function(query)
    local kill = query:match("^rc kill (%d+)")
    if kill or query:match("^rc %d+$") then
      local pid
      if kill then
        luacast.exec("/bin/kill", { "-9", kill })
        for _ = 1, 10000 do
          pid = luacast.running()["/System/Applications/Chess.app"]
          if not pid then break end
        end
      end
      local start = os.clock()
      pid = luacast.running()["/System/Applications/Chess.app"]
      return { { title = string.format("%s %.2f", pid or "none", (os.clock() - start) * 1e3) } }
    end
    if query ~= "running apps" then return {} end
    local times, first, count, same, finder = {}, nil, 0, true, true
    for _, gap in ipairs({ 0, 0, 150, 300, 600, 1100 }) do
      if not luacast.sleep(gap) then return {} end
      local start = os.clock()
      local running = luacast.running()
      times[#times + 1] = string.format("%.2f", (os.clock() - start) * 1e3)
      if not first then
        first = keys(running)
        for _ in pairs(running) do count = count + 1 end
      elseif keys(running) ~= first then
        same = false
      end
      finder = finder and (running["/System/Library/CoreServices/Finder.app"] or 0) > 0
    end
    return { { title = string.format("%d apps, CPU ms per call %s, same %s, finder %s",
      count, table.concat(times, " "), same, finder) } }
  end,
}
"#;

#[test]
#[ignore = "needs the desktop"]
fn running_apps() {
    let mut launcher = Launcher::start();
    launcher.install("running_bench.lua", RUNNING_BENCH);
    launcher.type_text("running apps");
    let snapshot = launcher.wait_within(Duration::from_secs(10), "the benchmark's row", |s| {
        s.query == "running apps" && !s.searching && !s.rows.is_empty()
    });
    let title = &snapshot.rows[0].title;
    _ = std::io::stderr().write_all(format!("luacast.running: {title}\n").as_bytes());
    let count: usize = title.split(' ').next().unwrap().parse().unwrap();
    assert!(count > 0, "no running apps: {title:?}");
    // `same` is printed, not asserted: an app starting or quitting between the calls changes the list.
    assert!(title.ends_with("finder true"), "a call did not list Finder: {title:?}");

    let pgrep = || {
        let out = Command::new("pgrep").args(["-x", "Chess"]).output().unwrap();
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    if pgrep().is_some() {
        eprintln!("skipped: Chess was already running, and this test kills only a Chess it started");
        return;
    }
    let _kill = KillChess;
    let mut step = 0;
    // A cycle misses the stale answer when AppKit drops the dead Chess before the killing call
    // asks, about one in three, so it runs four times.
    for _ in 0..4 {
        // Just after a kill, LaunchServices may still hold the dead Chess and refuse the open with
        // error -600, so it is asked again until Chess runs.
        let deadline = Instant::now() + Duration::from_secs(10);
        while pgrep().is_none() {
            assert!(Instant::now() < deadline, "timed out waiting for Chess to start");
            Command::new("open").args(["-g", "-j", "/System/Applications/Chess.app"]).status().unwrap();
            std::thread::sleep(Duration::from_millis(500));
        }
        let pid = pgrep().unwrap();
        // No call until AppKit lists the new Chess, so none sees the list between the dead app
        // leaving it and the new one joining.
        std::thread::sleep(Duration::from_secs(2));
        wait_for_chess(&mut launcher, &mut step, &pid);
        // Asked straight after the kill, while AppKit still lists the dead app: a call that once
        // left the next Chess, listed in its place, out of every answer.
        step += 1;
        let (after_kill, _) = chess_in_running(&mut launcher, &format!("rc kill {pid} {step}"));
        wait_until("Chess to end", || pgrep().is_none());
        if after_kill != "none" {
            wait_for_chess(&mut launcher, &mut step, "none");
        }
    }
    std::thread::sleep(Duration::from_millis(1500));
    let times: Vec<String> = (0..3)
        .map(|_| {
            step += 1;
            chess_in_running(&mut launcher, &format!("rc {step}")).1.to_string()
        })
        .collect();
    _ = std::io::stderr()
        .write_all(format!("luacast.running after Chess quit: CPU ms per call {}\n", times.join(" ")).as_bytes());
}

struct KillChess;

impl Drop for KillChess {
    fn drop(&mut self) {
        _ = Command::new("pkill").args(["-9", "-x", "Chess"]).status();
    }
}

fn wait_for_chess(launcher: &mut Launcher, step: &mut usize, pid: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        *step += 1;
        let (listed, _) = chess_in_running(launcher, &format!("rc {step}"));
        if listed == pid {
            return;
        }
        assert!(Instant::now() < deadline, "luacast.running() lists Chess as {listed}, pgrep as {pid}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// What `luacast.running()` lists for Chess, a pid or `none`, and that call's CPU ms.
fn chess_in_running(launcher: &mut Launcher, query: &str) -> (String, f64) {
    launcher.type_text(query);
    let snapshot = launcher.wait_for(&format!("results for {query:?}"), |s| {
        s.query == query && !s.searching && !s.rows_from("running_bench.lua").is_empty()
    });
    let (pid, ms) = snapshot.rows_from("running_bench.lua")[0].title.split_once(' ').unwrap();
    (pid.to_owned(), ms.parse().unwrap())
}
