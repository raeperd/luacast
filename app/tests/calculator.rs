mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use support::*;

fn launcher_with_calculator() -> Launcher {
    let mut launcher = Launcher::start();
    let staged = launcher.home.join("calculator");
    std::os::unix::fs::symlink(concat!(env!("CARGO_MANIFEST_DIR"), "/extensions/calculator"), &staged).unwrap();
    launcher.move_in(&staged, "calculator");
    launcher
}

fn calculator_rows(snapshot: &Snapshot) -> Vec<(&str, &str)> {
    snapshot.rows_from("calculator").into_iter().map(|row| (row.title.as_str(), row.subtitle.as_str())).collect()
}

#[test]
fn arithmetic_shows_the_result_and_enter_copies_it() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = launcher_with_calculator();
    launcher.type_text("(3 + 4)*2");
    assert_eq!(calculator_rows(&launcher.listed("14")), [("14", "(3 + 4) × 2")]);
    launcher.send("enter");
    let deadline = Instant::now() + Duration::from_secs(5);
    while clipboard() != "14" && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(clipboard(), "14");
}

#[test]
fn a_percent_phrase_is_calculated() {
    let mut launcher = launcher_with_calculator();
    launcher.type_text("12% of 80");
    assert_eq!(calculator_rows(&launcher.listed("9.6")), [("9.6", "12% of 80")]);
}

#[test]
fn a_unit_conversion_is_calculated() {
    let mut launcher = launcher_with_calculator();
    launcher.type_text("5 km to mi");
    assert_eq!(calculator_rows(&launcher.listed("3.106855961 mi")), [("3.106855961 mi", "5 km to mi")]);
}

#[test]
fn a_plain_word_shows_no_calculator_row() {
    let mut launcher = launcher_with_calculator();
    launcher.type_text("calendar");
    let snapshot = launcher.listed("Calendar");
    assert!(calculator_rows(&snapshot).is_empty(), "{snapshot:?}");
}

/// Serves the same exchange rates, per US dollar, to every request; returns the URL.
fn serve_rates() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            _ = stream.read(&mut [0; 4096]).unwrap();
            let body = r#"{"result":"success","rates":{"USD":1,"KRW":1400,"EUR":0.8,"JPY":150}}"#;
            let response =
                format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    format!("http://127.0.0.1:{port}/latest")
}

fn launcher_with_rates_url(url: &str) -> Launcher {
    Launcher::builder().config(&serde_json::json!({ "rates_url": url }).to_string()).start()
}

#[test]
fn currencies_convert_with_fetched_rates() {
    let mut launcher = launcher_with_rates_url(&serve_rates());
    launcher.install_bundled("calculator");
    for (query, title, subtitle) in [
        ("100 usd to krw", "140,000.00 KRW", "100 USD to KRW · rates under an hour old"),
        ("€50 to usd", "62.50 USD", "50 EUR to USD · rates under an hour old"),
        ("1500 jpy in usd", "10.00 USD", "1500 JPY to USD · rates under an hour old"),
    ] {
        launcher.type_text(query);
        assert_eq!(calculator_rows(&launcher.listed(title)), [(title, subtitle)]);
    }
}

#[test]
fn stored_rates_are_used_when_the_fetch_fails() {
    // Nothing listens on a port that was bound and dropped.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut launcher = launcher_with_rates_url(&format!("http://127.0.0.1:{closed}/latest"));
    let three_days_ago = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() - 3 * 86400;
    std::fs::create_dir_all(launcher.data()).unwrap();
    std::fs::write(
        launcher.data().join("calculator.json"),
        serde_json::json!({ "rates": { "fetched": three_days_ago, "rates": { "USD": 1, "KRW": 1400 } } }).to_string(),
    )
    .unwrap();
    launcher.install_bundled("calculator");
    launcher.type_text("₩14000 to usd");
    assert_eq!(calculator_rows(&launcher.listed("10.00 USD")), [("10.00 USD", "14000 KRW to USD · rates 3 days old")]);
}

/// The output of a shell command, with runs of spaces collapsed, for answers `date` can check.
fn sh(command: &str) -> String {
    let output = std::process::Command::new("/bin/sh").env("LC_ALL", "C").args(["-c", command]).output().unwrap();
    String::from_utf8(output.stdout).unwrap().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Types `query` and returns the calculator row's (title, subtitle).
fn answer(launcher: &mut Launcher, query: &str) -> (String, String) {
    launcher.type_text(query);
    let snapshot = launcher.results(query);
    let (title, subtitle) = calculator_rows(&snapshot)[0];
    (title.to_string(), subtitle.to_string())
}

#[test]
fn dates_are_shifted_and_counted() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("calculator");
    let in_three_weeks = sh("date -v+3w '+%A, %e %B %Y'");
    assert_eq!(answer(&mut launcher, "today + 3 weeks"), (in_three_weeks, "today + 3 weeks".to_string()));
    assert_eq!(answer(&mut launcher, "2026-01-31 + 1 month - 2 days").0, "Thursday, 26 February 2026");
    let (days, _) = answer(&mut launcher, "days between 2026-01-01 and 2026-03-01");
    assert_eq!(days, "59 days");
    // Christmas this year, or next year once it has passed.
    let until_christmas = sh(r#"y=$(date +%Y); noon() { date -j -f '%Y-%m-%d %H:%M' "$1 12:00" +%s; }
        d=$(( ($(noon $y-12-25) - $(noon $(date +%Y-%m-%d))) / 86400 ))
        [ $d -lt 0 ] && d=$(( ($(noon $((y+1))-12-25) - $(noon $(date +%Y-%m-%d))) / 86400 ))
        [ $d -eq 1 ] && echo "1 day" || echo "$d days""#);
    assert_eq!(answer(&mut launcher, "days until 25 dec").0, until_christmas);
}

#[test]
fn unix_time_is_shown_as_a_date_and_now() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("calculator");
    assert_eq!(
        answer(&mut launcher, "1767225600"),
        (sh("date -r 1767225600 '+%A, %e %B %Y %H:%M'"), "Unix time 1767225600 · 2026-01-01 00:00 UTC".to_string())
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let (title, _) = answer(&mut launcher, "unix now");
    assert!(title.parse::<u64>().unwrap().abs_diff(now) < 10, "{title}");
}

#[test]
fn times_are_shown_in_other_time_zones() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("calculator");
    let tokyo = || sh("TZ=Asia/Tokyo date +%H:%M");
    let before = tokyo();
    let (title, subtitle) = answer(&mut launcher, "time in tokyo");
    assert!([before, tokyo()].contains(&title), "{title}");
    assert!(subtitle.starts_with("Time in Tokyo · "), "{subtitle}");
    let new_york = sh("TZ=America/New_York date -r $(TZ=Asia/Seoul date -j -f %H:%M:%S 15:00:00 +%s) +%H:%M");
    let (title, subtitle) = answer(&mut launcher, "3pm seoul in new york");
    assert_eq!(title, new_york);
    assert!(subtitle.starts_with("3pm Seoul in New York · "), "{subtitle}");
    let (title, subtitle) = answer(&mut launcher, "time in est");
    assert_eq!(title, sh("TZ=Etc/GMT+5 date +%H:%M"));
    assert!(subtitle.starts_with("Time in EST · "), "{subtitle}");
}

/// Presses Enter on the selected row and waits for its answer on the clipboard.
fn copy_selected(launcher: &mut Launcher, expected: &str) {
    launcher.send("enter");
    let deadline = Instant::now() + Duration::from_secs(5);
    while clipboard() != expected && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(clipboard(), expected);
}

#[test]
fn copied_answers_are_listed_by_calc_newest_first() {
    let _clipboard = SavedClipboard::save();
    let mut launcher = Launcher::start();
    launcher.install_bundled("calculator");
    for (query, answer) in [("2+2", "4"), ("3*3", "9")] {
        launcher.type_text(query);
        launcher.listed(answer);
        copy_selected(&mut launcher, answer);
    }
    launcher.type_text("calc");
    assert_eq!(calculator_rows(&launcher.results("calc")), [("9", "3 × 3"), ("4", "2 + 2")]);
    set_clipboard("something else");
    launcher.send("enter");
    let deadline = Instant::now() + Duration::from_secs(5);
    while clipboard() != "9" && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(clipboard(), "9");
}

#[test]
fn large_results_are_grouped_in_the_configured_number_format() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("calculator");
    for (query, expected) in [("12345.5 + 1", "12,346.5"), ("9999.5 / 1", "9999.5")] {
        assert_eq!(answer(&mut launcher, query).0, expected);
    }
    launcher.write_config(r#"{ "number_format": "1.234,56" }"#);
    launcher.type_text("12345.5 + 1");
    launcher.listed("12.346,5");
}
