// Finds a newer release of luacast on GitHub, downloads it beside the app and swaps the two, each when
// an extension asks through `luacast.update`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex, mpsc};
use std::thread;

use objc2_foundation::{NSFileManager, NSFileManagerItemReplacementOptions, NSString, NSURL};

use crate::{Event, emit};

enum Ask {
    Check,
    Restart,
}

/// How the last check went.
#[derive(Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Update {
    Checking,
    Downloading {
        version: String,
    },
    /// The version waits beside the app.
    Ready {
        version: String,
    },
    Latest {
        version: &'static str,
    },
    Failed {
        error: String,
    },
}

static STATE: Mutex<Option<Update>> = Mutex::new(None);

/// What is asked for, with the name of the extension that asks.
static ASKS: LazyLock<mpsc::Sender<(Ask, String)>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<(Ask, String)>();
    thread::spawn(move || {
        let Some(updater) = Updater::new() else { return };
        for (ask, source) in rx {
            let update = match ask {
                Ask::Check => {
                    set(Update::Checking, &source);
                    updater.check(&source)
                }
                Ask::Restart => match updater.swap() {
                    Ok(()) => return emit(Event::Relaunch),
                    Err(why) => {
                        // An empty search lists no row that could say it.
                        emit(Event::Status(None, format!("Error: could not update: {why}")));
                        Err(why)
                    }
                },
            };
            set(update.unwrap_or_else(|error| Update::Failed { error }), &source);
        }
    });
    tx
});

/// None before the first check, and always in an app no release can replace.
pub fn state() -> Option<Update> {
    STATE.lock().unwrap().clone()
}

pub fn check(source: &str) {
    // A check under way answers this one too.
    if !matches!(state(), Some(Update::Checking | Update::Downloading { .. })) {
        _ = ASKS.send((Ask::Check, source.into()));
    }
}

pub fn restart(source: &str) {
    if let Some(Update::Ready { .. }) = state() {
        _ = ASKS.send((Ask::Restart, source.into()));
    }
}

fn set(update: Update, source: &str) {
    *STATE.lock().unwrap() = Some(update);
    emit(Event::Replaced(source.into()));
}

struct Updater {
    app: PathBuf,
    /// Beside the app, so both are on one volume and trade places in one step. Its name does not
    /// end in .app, or macOS would list it as a second luacast.
    staged: PathBuf,
    /// The code requirement every release meets, read from the running app's own signature.
    signer: String,
    releases: String,
}

impl Updater {
    /// None outside a bundle, and in an app built from source: its ad hoc signature names only that
    /// build, by hash, so no release carries it.
    fn new() -> Option<Self> {
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let app = exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app"))?.to_path_buf();
        let signature = run("/usr/bin/codesign", &["-d".as_ref(), "-r-".as_ref(), app.as_os_str()]).ok()?;
        let signer = signature.split_once("designated => ")?.1.to_string();
        if signer.starts_with("cdhash") {
            return None;
        }
        let staged = app.with_file_name(format!(".{}.update", app.file_name()?.to_str()?));
        let releases = std::env::var("LUACAST_RELEASES");
        let releases = releases.unwrap_or_else(|_| "https://github.com/raeperd/luacast/releases".into());
        Some(Self { app, staged, signer, releases })
    }

    fn check(&self, source: &str) -> Result<Update, String> {
        // The page `latest` redirects to names the version, and unlike GitHub's API has no hourly limit.
        let url = format!("{}/latest", self.releases);
        let ask = ["-sSf", "--max-time", "30", "-o", "/dev/null", "-w", "%{redirect_url}", &url];
        let page = run("/usr/bin/curl", &ask)?;
        let version = page.rsplit_once("/tag/v").ok_or(format!("no release at {url}"))?.1.to_string();
        let numbers = |v: &str| v.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>();
        let released = numbers(&version).ok_or(format!("release {version:?} is not a version"))?;
        let running = env!("CARGO_PKG_VERSION");
        if Some(released) <= numbers(running) {
            return Ok(Update::Latest { version: running });
        }
        if self.verify(&version).is_err() {
            set(Update::Downloading { version: version.clone() }, source);
            _ = std::fs::remove_dir_all(&self.staged);
            // Before the download, as it fails where luacast may not write: an app run from its disk image.
            std::fs::create_dir(&self.staged).map_err(|e| format!("{}: {e}", self.staged.display()))?;
            let work = std::env::temp_dir().join(format!("luacast-update-{}", std::process::id()));
            let staged = self.download(&version, &work).and_then(|_| self.verify(&version));
            _ = std::fs::remove_dir_all(work);
            staged.inspect_err(|_| _ = std::fs::remove_dir_all(&self.staged))?;
        }
        Ok(Update::Ready { version })
    }

    /// Puts the release in the app's place.
    fn swap(&self) -> Result<(), String> {
        // It may have waited for days.
        self.verify(&self.staged_version()?)?;
        let url = |path| NSURL::from_directory_path(path).ok_or("the app's path is not a URL");
        let old = self.staged.with_extension("old");
        // In one step, so at no moment is the app missing. It would delete the old version too, but
        // report a failure when only that failed.
        type Options = NSFileManagerItemReplacementOptions;
        NSFileManager::defaultManager()
            .replaceItemAtURL_withItemAtURL_backupItemName_options_resultingItemURL_error(
                &*url(&self.app)?,
                &*url(&self.staged)?,
                old.file_name().and_then(OsStr::to_str).map(NSString::from_str).as_deref(),
                Options::UsingNewMetadataOnly | Options::WithoutDeletingBackupItem,
                None,
            )
            .map_err(|e| e.localizedDescription().to_string())?;
        _ = std::fs::remove_dir_all(old);
        Ok(())
    }

    fn download(&self, version: &str, work: &Path) -> Result<(), String> {
        std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let (image, mount) = (work.join("luacast.dmg"), work.join("image"));
        let url = format!("{}/download/v{version}/luacast.dmg", self.releases);
        // Gives up on a stalled download, not on a slow one.
        let stall = ["-sSfL", "--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60", "-o"];
        run("/usr/bin/curl", &[&stall.map(AsRef::as_ref)[..], &[image.as_os_str(), url.as_ref()]].concat())?;
        let attach = ["attach", "-nobrowse", "-readonly", "-mountpoint"].map(AsRef::as_ref);
        run("/usr/bin/hdiutil", &[&attach[..], &[mount.as_os_str(), image.as_ref()]].concat())?;
        let copied = run("/usr/bin/ditto", &[mount.join("luacast.app"), self.staged.clone()]);
        run("/usr/bin/hdiutil", &["detach".as_ref(), "-force".as_ref(), mount.as_os_str()])?;
        copied.map(drop)
    }

    /// Whether the staged app is this version, whole, and signed by who signed the running one. An
    /// older release offered under a new tag fails too.
    fn verify(&self, version: &str) -> Result<(), String> {
        if self.staged_version()? != version {
            return Err(format!("the download is not version {version}"));
        }
        let signer = format!("={}", self.signer);
        let check = ["--verify", "--deep", "--strict", "-R", &signer].map(AsRef::as_ref);
        run("/usr/bin/codesign", &[&check[..], &[self.staged.as_os_str()]].concat()).map(drop)
    }

    fn staged_version(&self) -> Result<String, String> {
        let plist = self.staged.join("Contents/Info.plist");
        let print = ["-c", "Print :CFBundleShortVersionString"].map(AsRef::as_ref);
        run("/usr/libexec/PlistBuddy", &[&print[..], &[plist.as_os_str()]].concat())
    }
}

/// What the program wrote, or its error output's last line when it failed.
fn run<A: AsRef<OsStr>>(program: &str, args: &[A]) -> Result<String, String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    if out.status.success() {
        return Ok(text(&out.stdout));
    }
    Err(text(&out.stderr).lines().last().map_or(format!("{program}: {}", out.status), Into::into))
}
