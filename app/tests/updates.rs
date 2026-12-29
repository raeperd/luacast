// The app runs from a bundle in a temporary folder, and a server on localhost stands in for the
// repository's releases on GitHub.

mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use support::*;

const SIGNER: &str = "dev.luacast.test";

#[test]
fn a_new_release_downloads_by_itself_and_replaces_the_app_once_the_user_agrees() {
    let test = Test::new("replaces");
    test.release("99.0.0", "99.0.0", SIGNER);
    let mut launcher = test.start();
    launcher.type_text("check for updates");
    let ready = launcher.wait_within(Duration::from_secs(60), "the offer", |s| s.titles() == ["Restart to Update"]);
    assert_eq!(ready.rows[0].subtitle, "luacast 99.0.0 is ready");
    assert_eq!(version(&test.app), "0.0.1", "nothing is replaced before the user agrees");

    launcher.type_text("");
    launcher.wait_for("the button", |s| s.button.as_deref() == Some("Restart to update"));
    launcher.send("button");
    wait_until("the new app to take the old one's place", || version(&test.app) == "99.0.0");
    wait_until("the old app to be deleted", || {
        !test.staged().exists() && !test.staged().with_extension("old").exists()
    });
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&test.app));
}

#[test]
fn a_download_changed_while_it_waited_is_not_installed() {
    let test = Test::new("changed");
    test.release("99.0.0", "99.0.0", SIGNER);
    let mut launcher = test.start();
    launcher.type_text("check for updates");
    launcher.wait_within(Duration::from_secs(60), "the offer", |s| s.titles() == ["Restart to Update"]);
    std::fs::copy("/usr/bin/false", test.staged().join("Contents/MacOS/luacast")).unwrap();
    let after = launcher.snapshot().status_events;
    launcher.send("enter");
    launcher.status("Error: could not update", after);
    assert_eq!(version(&test.app), "0.0.1");
}

#[test]
fn a_release_that_someone_else_signed_or_with_another_version_inside_is_refused() {
    let refused = |name, inside, signer, why| {
        let test = Test::new(name);
        test.release("99.0.0", inside, signer);
        let mut launcher = test.start();
        launcher.type_text("check for updates");
        says(&mut launcher, why);
        assert_eq!(version(&test.app), "0.0.1");
        assert!(!test.staged().exists());
    };
    // Together, as making and mounting an image takes macOS seconds.
    std::thread::scope(|scope| {
        scope.spawn(|| refused("signer", "99.0.0", "dev.someone.else", "requirement"));
        scope.spawn(|| refused("version", "0.0.1", SIGNER, "Could not update: the download is not version 99.0.0"));
    });
}

#[test]
fn check_for_updates_finds_a_release_made_since_the_last_check() {
    let test = Test::new("latest");
    let latest = test.dir.join("releases/latest");
    std::fs::write(&latest, env!("CARGO_PKG_VERSION")).unwrap();
    let mut launcher = test.start();
    launcher.type_text("check for updates");
    says(&mut launcher, concat!("luacast ", env!("CARGO_PKG_VERSION"), " is the latest version"));
    std::fs::write(&latest, "not-a-version").unwrap();
    launcher.send("enter");
    says(&mut launcher, "Could not update: release \"not-a-version\" is not a version");
}

#[test]
fn a_build_from_source_opens_the_releases_page_instead() {
    let mut launcher = Launcher::start();
    launcher.install_bundled("updates");
    launcher.type_text("check for updates");
    launcher.listed("Check for Updates");
    launcher.send("enter");
    assert_eq!(launcher.opened(), ["https://github.com/raeperd/luacast/releases"]);
}

/// Waits for the row to say it by itself, as long as macOS may take to mount an image.
fn says(launcher: &mut Launcher, what: &str) {
    launcher.wait_within(Duration::from_secs(60), what, |s| {
        s.rows.first().is_some_and(|row| row.title == "Check for Updates" && row.subtitle.contains(what))
    });
}

struct Test {
    dir: PathBuf,
    app: PathBuf,
    releases: String,
}

impl Test {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("luacast-updates-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        std::fs::create_dir_all(dir.join("releases")).unwrap();
        // The app finds its own path with links resolved, and opens itself by that.
        let dir = dir.canonicalize().unwrap();
        let app = dir.join("luacast.app");
        bundle(&app, Path::new(env!("CARGO_BIN_EXE_luacast")), "0.0.1", SIGNER);
        let releases = serve(dir.join("releases"));
        Self { dir, app, releases }
    }

    fn staged(&self) -> PathBuf {
        self.dir.join(".luacast.app.update")
    }

    /// Publishes the release `tag`, whose image holds an app of version `inside`.
    fn release(&self, tag: &str, inside: &str, signer: &str) {
        let (image, folder) = (self.dir.join("image"), self.dir.join(format!("releases/download/v{tag}")));
        std::fs::create_dir_all(&folder).unwrap();
        bundle(&image.join("luacast.app"), Path::new("/usr/bin/true"), inside, signer);
        run(Command::new("hdiutil")
            .args(["create", "-volname", "luacast", "-format", "ULMO", "-srcfolder"])
            .arg(image)
            .arg(folder.join("luacast.dmg")));
        std::fs::write(self.dir.join("releases/latest"), tag).unwrap();
    }

    fn start(&self) -> Launcher {
        let environment = |command: &mut Command| {
            command.env("LUACAST_RELEASES", &self.releases).env("TMPDIR", self.dir.join("tmp"));
        };
        let mut launcher =
            Launcher::builder().program(self.app.join("Contents/MacOS/luacast")).command(environment).start();
        launcher.install_bundled("updates");
        launcher
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// An app signed as a release is: its signature's requirement holds for every build by `signer`.
fn bundle(app: &Path, program: &Path, version: &str, signer: &str) {
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    std::fs::copy(program, app.join("Contents/MacOS/luacast")).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{signer}</string><key>CFBundleExecutable</key><string>luacast</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    let requirement = format!(r#"-r=designated => identifier "{signer}""#);
    run(Command::new("codesign").args(["--force", "--sign", "-", &requirement]).arg(app));
}

fn version(app: &Path) -> String {
    let print = ["-c", "Print :CFBundleShortVersionString"];
    let read = Command::new("/usr/libexec/PlistBuddy").args(print).arg(app.join("Contents/Info.plist")).output();
    String::from_utf8(read.unwrap().stdout).unwrap().trim().into()
}

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {}", String::from_utf8_lossy(&output.stderr));
}

/// Serves the files in `folder` and, as GitHub does, redirects /latest to the page of the tag the file `latest` names.
fn serve(folder: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let base = url.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, mut request) = (stream.unwrap(), [0; 4096]);
            let read = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let file = request.split(' ').nth(1).unwrap().trim_start_matches('/');
            let body = std::fs::read(folder.join(file)).unwrap();
            let (head, body) = if file == "latest" {
                let tag = String::from_utf8(body).unwrap();
                (format!("302 Found\r\nLocation: {base}/tag/v{tag}"), Vec::new())
            } else {
                ("200 OK".into(), body)
            };
            let length = body.len();
            write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    url
}
