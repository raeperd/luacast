// Search-quality benchmark: real queries through the real app, every bundled extension loaded.
// The gate is `search_quality_known_failing.txt`: the test fails when a case not on it fails,
// when a case on it passes, or when it names an id no case has.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use support::*;

/// (group, query, title, below): with `below` empty, `title` must be the first row; otherwise
/// `title` must be listed above `below`, which passes too when `below` is absent.
type Case = (&'static str, &'static str, &'static str, &'static str);

const CASES: &[Case] = &[
    ("default", "term", "Terminal", ""),
    ("default", "calc", "Calculator", ""),
    ("default", "cale", "Calendar", ""),
    ("default", "act", "Activity Monitor", ""),
    ("default", "am", "Activity Monitor", ""),
    ("default", "monitor", "Activity Monitor", "Displays"),
    ("default", "disk", "Disk Utility", ""),
    ("default", "du", "Disk Utility", ""),
    ("default", "font", "Font Book", ""),
    ("default", "qt", "QuickTime Player", ""),
    ("default", "photo", "Photos", ""),
    ("default", "sys info", "System Information", ""),
    ("default", "settings", "System Settings", ""),
    ("default", "dcm", "Digital Color Meter", ""),
    ("default", "midi", "Audio MIDI Setup", ""),
    ("default", "msg", "Messages", ""),
    ("default", "sticky", "Stickies", ""),
    ("default", "mail", "Mail", "Internet Accounts"),
    ("default", "blue", "Bluetooth", ""),
    ("default", "wifi", "Wi-Fi", ""),
    ("default", "brightness", "Displays", ""),
    ("default", "batt", "Battery", ""),
    ("default", "keyb", "Keyboard", ""),
    ("default", "acc", "Accessibility", ""),
    ("default", "came", "Privacy & Security › Camera", ""),
    ("default", "privacy", "Privacy & Security", "Privacy & Security › Camera"),
    ("default", "appear", "Appearance", "Toggle System Appearance"),
    ("default", "sound", "Sound", "Toggle Mute"),
    ("default", "lock", "Lock Screen", ""),
    ("default", "sleep", "Sleep", ""),
    ("default", "shutdown", "Shut Down", ""),
    ("default", "mute", "Toggle Mute", ""),
    ("default", "vol up", "Turn Volume Up", ""),
    ("default", "trash", "Open Trash", "Empty Trash"),
    ("default", "screen saver", "Show Screen Saver", "Wallpaper"),
    ("default", "quit luacast", "Quit luacast", ""),
    ("default", "config", "Open Config File", ""),
    ("default", "act mon", "Activity Monitor", ""),
    ("default", "vol down", "Turn Volume Down", "Turn Volume Up"),
    ("korean", "카카오톡", "카카오톡", ""),
    ("korean", "카카", "카카오톡", ""),
    ("korean", "지도", "네이버 지도", ""),
    ("korean", "ㅋㅋㅇㅌ", "카카오톡", ""),
    ("korean", "ㄴㅇㅂ", "네이버 지도", ""),
    ("korean", "ㅂㄷㅇㅁㅈ", "배달의민족", ""),
    ("korean", "카카옽", "카카오톡", ""),
    ("korean", "배달의밎", "배달의민족", ""),
    ("korean", "배달의믽", "배달의민족", ""),
    ("korean", "당ㄱ", "당근", ""),
    ("korean", "톳", "토스", ""),
    ("korean", "zkzkdhxhr", "카카오톡", ""),
    ("korean", "ekdrms", "당근", ""),
    ("korean", "qoekfdmlalswhr", "배달의민족", ""),
    ("korean", "ㅅㄷ그ㅑㅜ미", "Terminal", ""),
    ("korean", "ㅡ먀ㅣ", "Mail", ""),
    ("korean", "ㅠㅣㅕㄷ", "Bluetooth", ""),
    // `er` is ㄷㄱ, the 초성 of 당근, and `sp` is 네 in 2-set Korean: a guess that ranks under a match as typed.
    ("korean", "er", "Reminders", "당근"),
    ("korean", "sp", "Displays", "네이버 지도"),
    ("korean", "계산기", "Calculator", ""),
    ("korean", "ㄱㅅㄱ", "Calculator", ""),
    ("korean", "블루투스", "Bluetooth", ""),
    ("korean", "미리보기", "Preview", ""),
    ("korean", "디스플레이", "Displays", ""),
    ("korean", "디스크", "Disk Utility", ""),
    ("korean", "스크린", "Screenshot", ""),
    ("korean", "시스템", "System Settings", ""),
    ("korean", "암호", "Passwords", ""),
    ("file", "file budget 2025", "Budget 2025.numbers", ""),
    ("file", "file quarterly", "Quarterly Report.pdf", ""),
    ("file", "file report", "report-template.docx", "Quarterly Report.pdf"),
    ("file", "file readme", "README.md", "readme-old.md"),
    ("file", "file launcher", "launcher-design.md", ""),
    // Spotlight hands names back decomposed (NFD), and the row shows them so.
    ("file", "file resume", "Re\u{301}sume\u{301}.pdf", ""),
    ("file", "file 회의록", "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8} 2025.txt", ""),
    ("file", "file ㅎㅇㄹ", "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8} 2025.txt", ""),
    ("file", "file quartrly", "Quarterly Report.pdf", ""),
    ("file", "file qr", "Quarterly Report.pdf", ""),
    ("file", "file inv", "invoices 2026.pdf", "invoice.pdf"),
    ("file", "file changel", "changelog notes.md", "changelog.md"),
    ("file", "file projects", "Projects", "projects"),
    ("emoji", "emoji rocket", "🚀 rocket", ""),
    ("emoji", "emoji fire", "🔥 fire", ""),
    ("emoji", "emoji thumbs", "👍 thumbs up", ""),
    ("emoji", "emoji red heart", "❤️ red heart", ""),
    ("emoji", "emoji cat", "🐈 cat", "🐱 cat face"),
    ("emoji", "emoji check", "✔️ check mark", "✅ check mark button"),
    ("emoji", "emoji thumbsup", "👍 thumbs up", ""),
    ("emoji", "emoji tada", "🎉 party popper", ""),
    ("emoji", "emoji rocekt", "🚀 rocket", ""),
    ("emoji", "emoji +1", "👍 thumbs up", ""),
    ("emoji", "emoji sob", "😭 loudly crying face", ""),
    ("clipboard", "clip roadmap", "Meeting notes: roadmap review on Friday", ""),
    ("clipboard", "clip orders", "SELECT * FROM orders WHERE id = 42", ""),
    ("clipboard", "clip invoices", "https://example.com/invoices/2025-03", ""),
    ("clipboard", "clip ff8800", "#ff8800", ""),
    ("clipboard", "clip git push", "git push origin main", ""),
    ("clipboard", "clip deploy", "ssh deploy@build-server", "git push origin main"),
    ("clipboard", "clip roadmp", "Meeting notes: roadmap review on Friday", ""),
    ("clipboard", "clip meeting friday", "Meeting notes: roadmap review on Friday", ""),
];

// Each name yields three typos at fixed spots: the middle letter dropped, the two letters before
// it swapped, and the middle letter replaced by its right-hand QWERTY neighbour, or its left-hand one
// when it ends its keyboard row.
const TYPO_NAMES: &[&str] =
    &["Terminal", "Calculator", "Calendar", "Reminders", "Preview", "Contacts", "Dictionary", "Bluetooth", "Keyboard"];

// Apps macOS has shipped for years, so the catalogue is the same on any Mac; the harness adds
// Calculator, Calendar and Activity Monitor.
const APPS: &str = "Mail|Maps|Notes|Reminders|Music|Photos|Preview|TextEdit|Font Book|System Settings|App Store|Books|\
    Contacts|FaceTime|Messages|Passwords|Podcasts|Stocks|Photo Booth|Image Capture|QuickTime Player|Chess|Dictionary|Automator|\
    Stickies|Utilities/Terminal|Utilities/Disk Utility|Utilities/Console|Utilities/System Information|\
    Utilities/Script Editor|Utilities/Digital Color Meter|Utilities/Audio MIDI Setup|Utilities/Screenshot";
const FILES: &str = "Budget 2025.numbers|budget-notes.txt|Quarterly Report.pdf|report-template.docx|README.md|\
    readme-old.md|Résumé.pdf|회의록 2025.txt|Projects/launcher-design.md|invoice.pdf|invoices 2026.pdf|\
    node_modules/changelog.md|Projects/Writing/changelog notes.md|Archive/projects/outline.txt";
// Newest first, as the extension keeps them.
const CLIPS: &str = "git push origin main|https://example.com/invoices/2025-03|\
    Meeting notes: roadmap review on Friday|SELECT * FROM orders WHERE id = 42|#ff8800|ssh deploy@build-server";

#[test]
fn search_quality() {
    let mut cases = CASES.to_vec();
    for &name in TYPO_NAMES {
        let word: Vec<char> = name.to_lowercase().chars().collect();
        let middle = word.len() / 2;
        let (mut dropped, mut swapped, mut near) = (word.clone(), word.clone(), word.clone());
        dropped.remove(middle);
        swapped.swap(middle - 2, middle - 1);
        let row = ["qwertyuiop", "asdfghjkl", "zxcvbnm"].into_iter().find(|row| row.contains(word[middle])).unwrap();
        let keys: Vec<char> = row.chars().collect();
        let at = keys.iter().position(|&key| key == word[middle]).unwrap();
        near[middle] = if at + 1 < keys.len() { keys[at + 1] } else { keys[at - 1] };
        for typo in [dropped, swapped, near] {
            cases.push(("typo", typo.into_iter().collect::<String>().leak(), name, ""));
        }
    }
    let ids: Vec<String> = cases
        .iter()
        .map(|&(group, query, title, below)| match below {
            "" => format!("{group}: {query} => {title}"),
            _ => format!("{group}: {query} => {title} > {below}"),
        })
        .collect();
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "two cases share an id");

    // Spotlight skips temporary and hidden folders, so the files live in a visible folder in the real home.
    // A killed run never drops its Fixtures, so clear folders left by ended runs; a live pid's folder may belong
    // to a run from another worktree.
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    for entry in std::fs::read_dir(&home).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap_or_default();
        if let Some(pid) = name.strip_prefix("luacast-sq-")
            && !pid.is_empty()
            && pid.bytes().all(|byte| byte.is_ascii_digit())
            && !Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
        {
            _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let files = Fixtures(home.join(format!("luacast-sq-{}", std::process::id())));
    for file in FILES.split('|') {
        std::fs::create_dir_all(files.0.join(file).parent().unwrap()).unwrap();
        std::fs::write(files.0.join(file), "").unwrap();
    }
    // Last changed in 2019, so the newer `invoices 2026.pdf` ranks above it.
    let old = std::fs::File::options().write(true).open(files.0.join("invoice.pdf")).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_546_300_800)).unwrap();
    // Older than `Archive/projects` too, which it must still rank above.
    let old = std::fs::File::open(files.0.join("Projects")).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_546_300_800)).unwrap();
    wait_until("Spotlight to index the fixture files", || {
        FILES.split('|').all(|file| {
            let name = file.rsplit('/').next().unwrap();
            !Command::new("mdfind").args(["-name", name, "-onlyin"]).arg(&files.0).output().unwrap().stdout.is_empty()
        })
    });
    wait_until("Spotlight to see the old dates of invoice.pdf and Projects", || {
        let old = "kMDItemFSContentChangeDate < $time.iso(2020-01-01)";
        let out = Command::new("mdfind").arg("-onlyin").arg(&files.0).arg(old).output().unwrap().stdout;
        out.split(|&b| b == b'\n').filter(|line| !line.is_empty()).count() == 2
    });
    let mut launcher = Launcher::builder()
        .every_bundled()
        // The files extension searches only HOME, so here only the fixtures.
        // The benchmark's user types Korean; HOME holds no language preferences to find it from.
        .command(|command| _ = command.env("HOME", &files.0).env("LUACAST_LANGUAGES", "ko"))
        .start();
    for app in APPS.split('|') {
        let link = launcher.home.join(format!("apps/{}.app", app.rsplit('/').next().unwrap()));
        std::os::unix::fs::symlink(format!("/System/Applications/{app}.app"), link).unwrap();
    }
    for name in ["카카오톡", "네이버 지도", "배달의민족", "당근", "토스"] {
        std::fs::create_dir(launcher.home.join(format!("apps/{name}.app"))).unwrap();
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let clips: Vec<_> = CLIPS
        .split('|')
        .enumerate()
        .map(|(at, text)| serde_json::json!({ "text": text, "at": now - at as u64 }))
        .collect();
    std::fs::write(launcher.home.join("clipboard.json"), serde_json::to_vec(&clips).unwrap()).unwrap();

    let (mut results, mut first_row) = (BTreeMap::<&str, Vec<String>>::new(), Vec::new());
    for &(_, query, ..) in &cases {
        if results.contains_key(query) {
            continue;
        }
        launcher.type_text(query);
        let (sent, mut first) = (Instant::now(), None);
        // A tight loop, not `wait_for`, whose 50 ms sleeps would swamp the time to the first row.
        let titles = loop {
            let snapshot = launcher.snapshot();
            if snapshot.query == query && !snapshot.rows.is_empty() {
                first.get_or_insert(sent.elapsed());
            }
            if snapshot.query == query && !snapshot.searching {
                break snapshot.titles().into_iter().map(String::from).collect();
            }
            assert!(sent.elapsed() < Duration::from_secs(5), "no results for {query:?}: {snapshot:?}");
        };
        first_row.extend(first);
        results.insert(query, titles);
    }
    drop(launcher);

    // (pass, reciprocal rank): an `above` case counts toward hit@1 as its pass and toward MRR as 1 or 0.
    let outcomes: Vec<(bool, f64)> = cases
        .iter()
        .map(|&(_, query, title, below)| {
            let at = |title: &str| results[query].iter().position(|t| t == title);
            match below {
                "" => (at(title) == Some(0), at(title).map_or(0., |p| 1. / (p + 1) as f64)),
                _ => {
                    let pass = at(title).is_some_and(|a| at(below).is_none_or(|b| a < b));
                    (pass, if pass { 1. } else { 0. })
                }
            }
        })
        .collect();

    let known: BTreeSet<&str> = include_str!("search_quality_known_failing.txt").lines().collect();
    let mut report = String::from("group       cases  hit@1   MRR    known-failing\n");
    let groups: BTreeSet<&str> = cases.iter().map(|case| case.0).collect();
    for group in groups.into_iter().chain(["all"]) {
        let picked: Vec<usize> = (0..cases.len()).filter(|&i| group == "all" || cases[i].0 == group).collect();
        let n = picked.len() as f64;
        let hits = picked.iter().filter(|&&i| outcomes[i].0).count() as f64 / n;
        let mrr = picked.iter().map(|&i| outcomes[i].1).sum::<f64>() / n;
        let listed = picked.iter().filter(|&&i| known.contains(ids[i].as_str())).count();
        report += &format!("{group:<11} {:>5}  {hits:>5.3}  {mrr:>5.3}  {listed:>5}\n", picked.len());
    }
    first_row.sort();
    let ms = |q: f64| first_row[((first_row.len() - 1) as f64 * q).round() as usize].as_secs_f64() * 1000.;
    let (median, p95, n) = (ms(0.5), ms(0.95), first_row.len());
    report += &format!("time to first row over {n} queries: median {median:.1} ms, p95 {p95:.1} ms\n");
    // libtest captures println! from a passing test; a write to the stderr handle is not captured.
    _ = std::io::stderr().write_all(report.as_bytes());

    let mut problems: Vec<String> = known
        .iter()
        .filter(|id| !ids.iter().any(|known| known == *id))
        .map(|id| format!("listed as known-failing, but no case has the id: {id}"))
        .collect();
    for (i, &(_, query, ..)) in cases.iter().enumerate() {
        let top = &results[query][..results[query].len().min(5)];
        match (outcomes[i].0, known.contains(ids[i].as_str())) {
            (false, false) => {
                problems.push(format!("fails, not on the known-failing list: {}\n  top rows: {top:?}", ids[i]))
            }
            (true, true) => {
                problems.push(format!("passes, remove it from the known-failing list: {}\n  top rows: {top:?}", ids[i]))
            }
            _ => {}
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

struct Fixtures(PathBuf);

impl Drop for Fixtures {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}
