// The app runs with LUACAST_CONTROL, so it reads test commands on stdin and
// prints its state as JSON on `snapshot`. Each test starts its own app in its
// own folder.

// Each test file uses only some of these helpers.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};

#[path = "../../src/snapshot.rs"]
mod snapshot;
pub use snapshot::*;

impl Snapshot {
    pub fn titles(&self) -> Vec<&str> {
        self.rows.iter().map(|row| row.title.as_str()).collect()
    }

    pub fn rows_from(&self, source: &str) -> Vec<&Row> {
        self.rows.iter().filter(|row| row.source == source).collect()
    }
}

pub struct Launcher {
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    pub home: PathBuf,
    /// How many of the app's opens `opened` has returned.
    opens: usize,
}

impl Launcher {
    pub fn start() -> Self {
        Self::builder().start()
    }

    pub fn builder<'a>() -> Launch<'a> {
        Launch {
            program: env!("CARGO_BIN_EXE_luacast").into(),
            opened: &[],
            bundled: &[],
            every_bundled: false,
            config: None,
            inspector: None,
            command: Box::new(|_| {}),
        }
    }
}

/// What a test's app starts with; `start` starts it.
pub struct Launch<'a> {
    program: PathBuf,
    opened: &'a [&'a str],
    bundled: &'a [(&'a str, &'a str)],
    every_bundled: bool,
    config: Option<&'a str>,
    inspector: Option<&'a Path>,
    command: Box<dyn FnOnce(&mut Command) + 'a>,
}

impl<'a> Launch<'a> {
    /// A copy of the app, such as one inside a bundle.
    pub fn program(self, program: PathBuf) -> Self {
        Self { program, ..self }
    }

    /// These apps, as file names in `home/apps`, were opened before.
    pub fn opened(self, opened: &'a [&'a str]) -> Self {
        Self { opened, ..self }
    }

    /// These bundled extensions, as (file name, source).
    pub fn bundled(self, bundled: &'a [(&'a str, &'a str)]) -> Self {
        Self { bundled, ..self }
    }

    /// The way a user gets the app: every extension in the repo's `app/extensions` loaded, in place of `bundled`.
    pub fn every_bundled(self) -> Self {
        Self { every_bundled: true, ..self }
    }

    /// This text in the config file; without it the file does not exist.
    pub fn config(self, config: &'a str) -> Self {
        Self { config: Some(config), ..self }
    }

    /// Never opens a window. Rune answers JSON-RPC on this socket: it gives the element tree and takes clicks.
    pub fn inspector(self, socket: &'a Path) -> Self {
        Self { inspector: Some(socket), ..self }
    }

    /// `command` runs last on the app's command, so it can change the environment set in `start`.
    pub fn command(self, command: impl FnOnce(&mut Command) + 'a) -> Self {
        Self { command: Box::new(command), ..self }
    }

    pub fn start(self) -> Launcher {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "luacast-e2e-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("extensions")).unwrap();
        // Bundled extensions stay out of a test unless it asks for them, all but the applications.
        std::fs::create_dir_all(home.join("bundled")).unwrap();
        std::os::unix::fs::symlink(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("extensions/apps"),
            home.join("bundled/apps"),
        )
        .unwrap();
        for (name, source) in self.bundled {
            std::fs::write(home.join("bundled").join(name), source).unwrap();
        }
        // Links to real system apps, so results do not depend on what this machine has installed.
        std::fs::create_dir_all(home.join("apps")).unwrap();
        for app in ["Calculator", "Calendar", "Utilities/Activity Monitor"] {
            let name = app.rsplit('/').next().unwrap();
            std::os::unix::fs::symlink(
                format!("/System/Applications/{app}.app"),
                home.join(format!("apps/{name}.app")),
            )
            .unwrap();
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64;
        let usage: serde_json::Map<String, serde_json::Value> = self
            .opened
            .iter()
            .map(|app| {
                (home.join("apps").join(app).display().to_string(), serde_json::json!({ "count": 1, "at": now }))
            })
            .collect();
        std::fs::write(home.join("usage.json"), serde_json::to_vec(&usage).unwrap()).unwrap();

        if let Some(config) = self.config {
            std::fs::write(home.join("config.json"), config).unwrap();
        }

        let mut command = Command::new(&self.program);
        command
            .env("LUACAST_LAUNCH_AGENTS_DIR", home.join("LaunchAgents"))
            .env("LUACAST_CONTROL", "1")
            .env("LUACAST_BUILTIN_DIR", home.join("bundled"))
            .env("LUACAST_DATA_DIR", &home)
            .env("LUACAST_APP_DIRS", home.join("apps"))
            // No languages, or the apps extension would read the real user's from their preferences.
            .env("LUACAST_LANGUAGES", "")
            // Run in place of /usr/bin/open: it opens nothing and writes down what it was asked.
            .env("LUACAST_OPEN", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/open"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Headless, the app has no window to take the focus with. `make test DESKTOP=1` opens it.
        if let Some(socket) = self.inspector {
            command.arg("--realtime").arg("--inspect-socket").arg(socket);
        } else if std::env::var_os("LUACAST_DESKTOP").is_none() {
            command.args(["--tree", "/dev/null", "--settle"]);
            command.env("LUACAST_PASTEBOARD", on_clipboard(|board| board.name().to_string()));
        }
        if self.every_bundled {
            command.env("LUACAST_BUILTIN_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("extensions"));
        }
        (self.command)(&mut command);
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut launcher = Launcher { child, stdin, lines, home, opens: 0 };
        // A hotkey that failed to register keeps its error where "Ready" would be: the failure is
        // one status, and the "Ready" it stands in for the next.
        // One stuck extension holds "Ready" back for six seconds, and its own status then takes its place.
        // The error of an extension that did not load stays there too, after one status for each extension.
        let loads = self.bundled.len() as u64 + 1;
        // macOS checks a program it has not run before, for seconds when tests start several at once.
        launcher.wait_within(Duration::from_secs(30), "the extensions to load", |s| {
            s.status == "Ready"
                || s.status.ends_with(" is not responding")
                || s.status.starts_with("Error in config: hotkey") && s.status_events > 1
                || s.status.starts_with("Error in ") && s.status_events > loads
        });
        launcher
    }
}

impl Launcher {
    /// Replaces the config file in one step, as an editor saving it would, and returns once the app has loaded it.
    pub fn write_config(&mut self, config: &str) {
        let staged = self.home.join("config.json.new");
        std::fs::write(&staged, config).unwrap();
        std::fs::rename(staged, self.home.join("config.json")).unwrap();
        let written: serde_json::Map<String, serde_json::Value> = serde_json::from_str(config).unwrap_or_default();
        self.wait_for("the config to load", |s| s.config == written);
    }

    /// Where `luacast.store` keeps each extension's JSON file; `luacast.dir` is `home`.
    pub fn data(&self) -> PathBuf {
        self.home.join("data")
    }

    pub fn extensions(&self) -> PathBuf {
        self.home.join("extensions")
    }

    pub fn send(&mut self, command: &str) {
        writeln!(self.stdin, "{command}").unwrap();
    }

    pub fn snapshot(&mut self) -> Snapshot {
        self.send("snapshot");
        // With an inspector Rune prints where it would place the window.
        let line = self.lines.by_ref().map(Result::unwrap).find(|line| !line.starts_with("rune-placed")).unwrap();
        // A line that is not a snapshot is the app refusing a command sent since the last one.
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{line}\nis not a snapshot: {error}"))
    }

    pub fn wait_for(&mut self, what: &str, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
        self.wait_within(Duration::from_secs(5), what, check)
    }

    pub fn wait_within(&mut self, limit: Duration, what: &str, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let deadline = Instant::now() + limit;
        loop {
            let snapshot = self.snapshot();
            if check(&snapshot) {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}; last state: {snapshot:?}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for the app to open one more thing and returns the arguments it gave `open`, such as
    /// `["-R", "/a/file"]`. Nothing really opens: `tests/support/open` stands in for `/usr/bin/open`.
    pub fn opened(&mut self) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let log = std::fs::read_to_string(self.home.join("opened")).unwrap_or_default();
            if let Some(call) = log.lines().nth(self.opens) {
                self.opens += 1;
                return call.split('\t').map(String::from).collect();
            }
            assert!(Instant::now() < deadline, "the app opened nothing more; so far: {log:?}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn type_text(&mut self, text: &str) {
        self.send(&format!("type {text}"));
    }

    pub fn listed(&mut self, title: &str) -> Snapshot {
        self.wait_for(&format!("row {title:?}"), |s| s.titles().contains(&title))
    }

    pub fn results(&mut self, query: &str) -> Snapshot {
        self.wait_for(&format!("results for {query:?}"), |s| s.query == query && !s.searching)
    }

    pub fn status(&mut self, prefix: &str, after: u64) -> Snapshot {
        self.wait_for(&format!("status {prefix:?}"), |s| s.status_events > after && s.status.starts_with(prefix))
    }

    /// Waits for a run to end, failed or not, past the `runs_finished` read before starting it: a
    /// row's action. A failed run's status is in the snapshot returned.
    pub fn ran(&mut self, after: u64) -> Snapshot {
        // The app gives a `run` callback 30 seconds.
        self.wait_within(Duration::from_secs(35), "a run to finish", |s| s.runs_finished > after)
    }

    /// Built outside and moved in, so the watcher sees one change and loads once.
    pub fn install(&mut self, name: &str, source: &str) {
        let staged = self.home.join(name);
        std::fs::write(&staged, source).unwrap();
        self.move_in(&staged, name);
    }

    pub fn move_in(&mut self, staged: &Path, name: &str) {
        let after = self.snapshot().status_events;
        std::fs::rename(staged, self.extensions().join(name)).unwrap();
        self.status(&format!("Loaded {name} in"), after);
    }

    /// Links `app/extensions/<name>`, a file or a folder, into the user extensions folder.
    pub fn install_bundled(&mut self, name: &str) {
        let after = self.snapshot().status_events;
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("extensions").join(name);
        std::os::unix::fs::symlink(source, self.extensions().join(name)).unwrap();
        self.status(&format!("Loaded {name} in"), after);
    }

    pub fn resident_mb(&self) -> i64 {
        let ps = Command::new("ps").args(["-o", "rss=", "-p", &self.child.id().to_string()]).output().unwrap();
        String::from_utf8(ps.stdout).unwrap().trim().parse::<i64>().unwrap() / 1024
    }

    pub fn wait_for_exit(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "the app did not quit");
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn uninstall(&mut self, name: &str) {
        let after = self.snapshot().status_events;
        let path = self.extensions().join(name);
        if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }.unwrap();
        self.status(&format!("Removed {name}"), after);
    }
}

impl Drop for Launcher {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
        _ = std::fs::remove_dir_all(&self.home);
    }
}

pub fn echo(prefix: &str) -> String {
    format!(
        r#"return {{ search = function(q) return {{ {{ title = "{prefix} " .. q, copy = "{prefix} copied " .. q }} }} end }}"#
    )
}

pub fn front_app() -> String {
    front_app_info("bundlepath")
}

fn front_app_info(field: &str) -> String {
    let asn = String::from_utf8(Command::new("lsappinfo").arg("front").output().unwrap().stdout).unwrap();
    let info = Command::new("lsappinfo").args(["info", "-only", field, asn.trim()]).output().unwrap().stdout;
    String::from_utf8(info).unwrap()
}

/// A 3×2 red PNG.
pub const RED_PNG: [u8; 73] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0, 18, 22, 241,
    77, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 65, 12, 112, 22, 0, 65, 210, 5, 251, 135, 240,
    185, 72, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// The clipboard of the running test and its launchers. Each test has a thread, so each has its own.
/// With `DESKTOP=1` it is the system's, the one that Cmd+V pastes from.
pub fn on_clipboard<T>(work: impl FnOnce(&NSPasteboard) -> T) -> T {
    thread_local! {
        static BOARD: Board = Board(if std::env::var_os("LUACAST_DESKTOP").is_some() {
            NSPasteboard::generalPasteboard()
        } else {
            // Not `pasteboardWithUniqueName`: tests that start together can get the same one.
            let name = format!("luacast-test-{}-{:?}", std::process::id(), thread::current().id());
            NSPasteboard::pasteboardWithName(&NSString::from_str(&name))
        });
    }
    let _alone = PASTEBOARDS.lock();
    BOARD.with(|board| work(&board.0))
}

/// NSPasteboardTypeString's value.
pub const TEXT: &str = "public.utf8-plain-text";

/// AppKit crashes now and then when two threads use pasteboards, even different ones.
static PASTEBOARDS: Mutex<()> = Mutex::new(());

struct Board(Retained<NSPasteboard>);

impl Drop for Board {
    fn drop(&mut self) {
        // A named pasteboard otherwise stays with its text until the user logs out.
        if std::env::var_os("LUACAST_DESKTOP").is_none() {
            // objc2 has no safe `releaseGlobally`, and it works from any process.
            let release = format!(
                "ObjC.import('AppKit'); $.NSPasteboard.pasteboardWithName('{}').releaseGlobally",
                self.0.name()
            );
            _ = Command::new("osascript").args(["-l", "JavaScript", "-e", &release]).output();
        }
    }
}

/// Writes `RED_PNG` to `file` and puts it on the clipboard as PNG data; true when that worked.
pub fn copy_png(file: &Path) -> bool {
    std::fs::write(file, RED_PNG).unwrap();
    on_clipboard(|board| {
        board.clearContents();
        board.setData_forType(Some(&NSData::with_bytes(&RED_PNG)), &NSString::from_str("public.png"))
    })
}

pub fn clipboard() -> String {
    on_clipboard(|board| board.stringForType(&NSString::from_str(TEXT)))
        .map(|text| text.to_string())
        .unwrap_or_default()
}

pub fn set_clipboard(text: &str) {
    assert!(on_clipboard(|board| {
        board.clearContents();
        board.setString_forType(&NSString::from_str(text), &NSString::from_str(TEXT))
    }));
}

/// The clipboard's text as a test found it, put back on drop: also when a wait times out or an
/// assertion fails. Saved on a test's first line, it is put back after the launcher has quit.
pub struct SavedClipboard(String);

impl SavedClipboard {
    pub fn save() -> Self {
        Self(clipboard())
    }
}

impl Drop for SavedClipboard {
    fn drop(&mut self) {
        set_clipboard(&self.0);
    }
}

/// A window in front, in an app of its own: osascript running AppKit through JavaScript, with a
/// text view that Edit > Paste and Cmd+V paste into. Dropping it ends that app, so a test never
/// touches the user's windows.
pub struct TestWindow(Child);

impl TestWindow {
    /// Returns once the window's app is the frontmost one.
    pub fn open(title: &str) -> Self {
        let window =
            Self(Command::new("osascript").args(["-l", "JavaScript", "-e", WINDOW_JS, title]).spawn().unwrap());
        wait_until("the test window to be in front", || window.in_front());
        window
    }

    fn in_front(&self) -> bool {
        front_app_info("pid").trim().rsplit('=').next().unwrap().parse() == Ok(self.0.id())
    }

    pub fn text(&self) -> String {
        let read = format!(
            r#"tell application "System Events" to get value of text area 1 of window 1 of (first process whose unix id is {})"#,
            self.0.id()
        );
        let output = Command::new("osascript").args(["-e", &read]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

const WINDOW_JS: &str = r#"ObjC.import('Cocoa');
function run(argv) {
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
  const window = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer(
    $.NSMakeRect(200, 200, 400, 300), 15, $.NSBackingStoreBuffered, false);
  window.title = argv[0];
  const text = $.NSTextView.alloc.initWithFrame($.NSMakeRect(0, 0, 400, 300));
  window.contentView = text;
  // Cmd+V reaches the text view through a Paste menu item.
  const edit = $.NSMenu.alloc.initWithTitle('Edit');
  edit.addItemWithTitleActionKeyEquivalent('Paste', 'paste:', 'v');
  const item = $.NSMenuItem.new;
  item.title = 'Edit';
  item.submenu = edit;
  app.mainMenu = $.NSMenu.new;
  app.mainMenu.addItem($.NSMenuItem.new);
  app.mainMenu.itemAtIndex(0).submenu = $.NSMenu.new;
  app.mainMenu.addItem(item);
  window.makeKeyAndOrderFront(null);
  window.makeFirstResponder(text);
  app.activateIgnoringOtherApps(true);
  app.run;
}"#;

/// Waits until Spotlight lists everything in `folder`: it can list one file seconds before its neighbour.
pub fn wait_for_index(folder: &Path) {
    let entries = Command::new("find").arg(folder).args(["-mindepth", "1", "-print0"]).output().unwrap().stdout;
    let entries = entries.iter().filter(|&&byte| byte == 0).count();
    // Every file matches a date, whereas `kMDItemFSName == "*"` finds nothing.
    wait_for_spotlight(folder, "kMDItemFSContentChangeDate > $time.iso(2000-01-01)", entries);
}

/// Waits until `count` files and folders in `folder` match `query`.
pub fn wait_for_spotlight(folder: &Path, query: &str, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let found = Command::new("mdfind").args(["-0", "-onlyin"]).arg(folder).arg(query).output().unwrap().stdout;
        let found = found.iter().filter(|&&byte| byte == 0).count();
        if found == count {
            return;
        }
        assert!(Instant::now() < deadline, "Spotlight lists {found} of {count} for {query}");
        // Searches hold up indexing: with 16 tests asking every 100 ms, most still waited after 25 seconds.
        thread::sleep(Duration::from_secs(1));
    }
}

/// Waits for what a snapshot does not show: a file, the clipboard, another app's window.
pub fn wait_until(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(100));
    }
}
