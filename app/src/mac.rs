// macOS platform glue: pasteboard, Cmd+V paste, LaunchAgent, and window placement.

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{self, NonNull};
use std::thread;
use std::time::{Duration, Instant};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF, NSScreen, NSWindow,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSNumber, NSPoint, NSString, NSURL};
use rune::{DisplayId, DisplayTarget, OverlayPlacement};
use serde_json::{Value, json};

use crate::config;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut CFType;
    fn CGEventSetFlags(event: &CFType, flags: u64);
    fn CGEventPost(tap: u32, event: &CFType);
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn PushSymbolicHotKeyMode(options: u32) -> *mut c_void;
    fn PopSymbolicHotKeyMode(token: *mut c_void);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static NSString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static NSString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static NSString;
    fn CGImageSourceCreateWithURL(url: &NSURL, options: *const c_void) -> *mut CFType;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: &CFType,
        index: usize,
        options: &NSDictionary<NSString, NSNumber>,
    ) -> *mut CGImage;
}

/// While it lives, macOS's and other apps' hotkeys reach the launcher as plain keys. macOS allows
/// it only with Accessibility; without it they keep firing. Holds macOS's token for the mode.
pub struct HotkeysOff(usize);

impl HotkeysOff {
    pub fn new() -> Self {
        // kHIHotKeyModeAllDisabled
        Self(unsafe { PushSymbolicHotKeyMode(1) } as usize)
    }
}

impl Drop for HotkeysOff {
    fn drop(&mut self) {
        unsafe { PopSymbolicHotKeyMode(self.0 as *mut c_void) };
    }
}

/// How long ago a key other than a modifier was pressed, in any app. It needs no permission.
pub fn since_key_down() -> Duration {
    // kCGEventSourceStateCombinedSessionState, kCGEventKeyDown
    Duration::try_from_secs_f64(unsafe { CGEventSourceSecondsSinceLastEventType(0, 10) }).unwrap_or(Duration::MAX)
}

/// The system's clipboard, or the one LUACAST_PASTEBOARD names: each headless test has its own.
fn pasteboard() -> Retained<NSPasteboard> {
    match std::env::var("LUACAST_PASTEBOARD") {
        Ok(name) => NSPasteboard::pasteboardWithName(&NSString::from_str(&name)),
        Err(_) => NSPasteboard::generalPasteboard(),
    }
}

pub fn clipboard(text: &str, kind: Option<&str>, do_paste: bool) {
    autoreleasepool(|_| {
        let pb = pasteboard();
        pb.clearContents();
        match kind {
            Some("file") => {
                let urls: Vec<_> = text
                    .lines()
                    .map(|p| ProtocolObject::from_retained(NSURL::fileURLWithPath(&NSString::from_str(p))))
                    .collect();
                pb.writeObjects(&NSArray::from_retained_slice(&urls));
            }
            Some("image") => {
                let data = NSData::with_bytes(&std::fs::read(text).unwrap_or_default());
                pb.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG });
            }
            _ => _ = pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }),
        }
    });
    // Without a window of its own, a headless run would type into whatever the user has in front.
    if !do_paste || rune::is_headless() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    while dispatch2::run_on_main(|m| NSApplication::sharedApplication(m).keyWindow().is_some())
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(10));
    }
    for down in [true, false] {
        let Some(ev) = NonNull::new(unsafe { CGEventCreateKeyboardEvent(ptr::null(), 9, down) }) else { return };
        let ev = unsafe { CFRetained::from_raw(ev) };
        unsafe {
            CGEventSetFlags(&ev, 1 << 20);
            CGEventPost(0, &ev);
        }
    }
}

/// Presses the media key `code`, an NX_KEYTYPE constant, as the hardware key does.
pub fn media_key(code: isize) {
    autoreleasepool(|_| {
        // NX_KEYDOWN and NX_KEYUP; 8 is NX_SUBTYPE_AUX_CONTROL_BUTTONS.
        for state in [0xa, 0xb] {
            let event =
                NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                    NSEventType::SystemDefined,
                    NSPoint::ZERO,
                    NSEventModifierFlags(state << 8),
                    0.,
                    0,
                    None,
                    8,
                    code << 16 | (state as isize) << 8,
                    -1,
                );
            if let Some(event) = event.and_then(|event| event.CGEvent()) {
                unsafe { CGEventPost(0, &event) };
            }
        }
    });
}

/// `copied` is handed a way to read the pasteboard, not what is on it, so that nothing is read
/// when nobody wants it.
pub fn watch_clipboard(copied: impl Fn(&dyn Fn() -> Option<Value>) + Send + 'static) {
    // Counted before the thread starts, or a copy made until then would pass as already seen.
    let mut seen = pasteboard().changeCount();
    thread::spawn(move || {
        let pb = pasteboard();
        loop {
            thread::sleep(Duration::from_millis(500));
            let count = pb.changeCount();
            if count != seen {
                seen = count;
                if config::get().clipboard_history {
                    copied(&|| autoreleasepool(|_| read_pasteboard(&pb)));
                }
            }
        }
    });
}

fn read_pasteboard(pb: &NSPasteboard) -> Option<Value> {
    let private = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType"];
    if pb.types()?.iter().any(|k| private.contains(&k.to_string().as_str())) {
        return None;
    }
    let paths: Vec<String> = pb
        .pasteboardItems()?
        .iter()
        .filter_map(|i| i.stringForType(unsafe { NSPasteboardTypeFileURL }))
        .filter_map(|u| Some(NSURL::URLWithString(&u)?.path()?.to_string()))
        .take(32)
        .collect();
    if !paths.is_empty() {
        return Some(json!({ "text": paths.join("\n"), "kind": "file" }));
    }
    if let Some(text) = pb.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string()) {
        return (!text.is_empty() && text.chars().count() <= 32_000).then(|| json!({ "text": text, "kind": "text" }));
    }
    let (img, png) = match pb.dataForType(unsafe { NSPasteboardTypePNG }) {
        Some(png) => (NSBitmapImageRep::imageRepWithData(&png)?, png),
        None => {
            let img = NSBitmapImageRep::imageRepWithData(&*pb.dataForType(unsafe { NSPasteboardTypeTIFF })?)?;
            let png =
                unsafe { img.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
            (img, png)
        }
    };
    let bytes = png.to_vec();
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    let file = config::data_dir().join("clipboard").join(format!("{hash:016x}.png"));
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(&file, bytes).ok()?;
    let size = json!({ "width": img.pixelsWide(), "height": img.pixelsHigh() });
    Some(json!({ "text": file.display().to_string(), "kind": "image", "size": size }))
}

/// The picture in a file as a PNG no larger than `px` pixels a side, turned the way it was taken.
pub fn thumbnail(path: &str, px: usize) -> Option<Vec<u8>> {
    autoreleasepool(|_| unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let source = CFRetained::from_raw(NonNull::new(CGImageSourceCreateWithURL(&url, ptr::null()))?);
        let options = NSDictionary::from_retained_objects(
            &[
                // Without it, a smaller thumbnail the camera left in the file is returned as it is.
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[NSNumber::new_bool(true), NSNumber::new_bool(true), NSNumber::new_usize(px)],
        );
        let picture = NonNull::new(CGImageSourceCreateThumbnailAtIndex(&source, 0, &options))?;
        let picture = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &CFRetained::from_raw(picture));
        let png = picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
        Some(png.to_vec())
    })
}

pub fn open_spotlight_shortcuts() {
    let open = std::env::var_os("LUACAST_OPEN").unwrap_or_else(|| "/usr/bin/open".into());
    // `?Shortcuts` opens the same sheet at Modifier Keys, and `?spotlight` opens no sheet.
    let sheet = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Spotlight";
    thread::spawn(move || std::process::Command::new(open).arg(sheet).status());
}

pub fn launch_at_login(on: bool) {
    let dir = std::env::var_os("LUACAST_LAUNCH_AGENTS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("Library/LaunchAgents"));
    let file = dir.join("dev.luacast.app.plist");
    if !on {
        _ = std::fs::remove_file(file);
        return;
    }
    let exe = std::env::current_exe().expect("own executable").display().to_string();
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>dev.luacast.app</string><key>ProgramArguments</key><array><string>{exe}</string></array><key>RunAtLoad</key><true/></dict></plist>\n"
    );
    _ = std::fs::create_dir_all(&dir);
    _ = std::fs::write(file, plist);
}

pub struct Placement {
    display: DisplayId,
    origin: [f32; 2],
    opened: [f32; 2],
    pub at: [f32; 2],
    pub scale: f32,
    drag_to_move: bool,
}

impl Placement {
    pub fn choose(cfg: &config::Settings) -> Option<Self> {
        let displays = rune::displays();
        let showing = |x: f32, y: f32| {
            displays.iter().find(move |d| {
                let [l, t, w, h] = d.native_bounds().map(|v| v as f32);
                (l..l + w).contains(&x) && (t..t + h).contains(&y)
            })
        };
        let pos_file = config::data_dir().join("position.json");
        let saved = cfg
            .drag_to_move
            .then(|| serde_json::from_slice::<Value>(&std::fs::read(&pos_file).ok()?).ok())
            .flatten()
            .and_then(|v| Some([v.get("x")?.as_f64()? as f32, v.get("y")?.as_f64()? as f32]));
        let at_saved = saved.and_then(|p| Some((showing(p[0], p[1])?, p)));
        if saved.is_some() && at_saved.is_none() {
            _ = std::fs::remove_file(pos_file);
        }
        let top_h = MainThreadMarker::new().and_then(|m| Some(NSScreen::screens(m).firstObject()?.frame().size.height));
        let (px, py) = top_h.map_or((0., 0.), |h| {
            let p = NSEvent::mouseLocation();
            (p.x as f32, (h - p.y) as f32)
        });
        let d = at_saved.map(|(d, _)| d).or_else(|| showing(px, py)).or_else(|| displays.iter().find(|d| d.primary))?;
        let [left, top, width, height] = d.native_bounds().map(|v| v as f32);
        let (scale, drag_to_move) = (cfg.scale, cfg.drag_to_move);
        let at = at_saved.map_or([left + (width - 640. * scale) / 2., top + (height - 420. * scale) / 2.], |(_, p)| p);
        Some(Self { display: d.id.clone()?, origin: [left, top], opened: at, at, scale, drag_to_move })
    }

    pub fn target(&self, expanded: bool) -> (DisplayTarget, OverlayPlacement) {
        let rect = OverlayPlacement::Rect {
            x: self.at[0] - self.origin[0],
            y: self.at[1] - self.origin[1],
            width: 640. * self.scale,
            height: if expanded { 420. } else { 54. } * self.scale,
        };
        (DisplayTarget::Id(self.display.clone()), rect)
    }

    /// The bar alone, under the menu bar, off the windows in the middle. A launcher that can be
    /// dragged stays where it is, as its window's place is what `dragged` reads.
    pub fn aside(&self) -> (DisplayTarget, OverlayPlacement) {
        let (display, bar) = self.target(false);
        match bar {
            OverlayPlacement::Rect { x, width, height, .. } if !self.drag_to_move => {
                (display, OverlayPlacement::Rect { x, y: 48., width, height })
            }
            bar => (display, bar),
        }
    }

    pub fn resized(&mut self) {
        self.at = self.dragged().unwrap_or(self.at);
    }

    pub fn hidden(&self) {
        if let Some([x, y]) = self.dragged() {
            let file = config::data_dir().join("position.json");
            _ = std::fs::write(file, serde_json::to_vec(&json!({ "x": x, "y": y })).unwrap());
        }
    }

    fn dragged(&self) -> Option<[f32; 2]> {
        let (win, top) = window()?;
        let f = win.frame();
        let now = [f.origin.x as f32, (top - f.origin.y - f.size.height) as f32];
        let moved = (now[0] - self.opened[0]).abs() > 1. || (now[1] - self.opened[1]).abs() > 1.;
        (self.drag_to_move && moved).then_some(now)
    }
}

pub fn drag(x: f32, y: f32) {
    if let Some((win, top)) = window() {
        win.setFrameOrigin(NSPoint::new(x as f64, top - y as f64 - win.frame().size.height));
    }
}

fn window() -> Option<(Retained<NSWindow>, f64)> {
    let mtm = MainThreadMarker::new()?;
    let win = NSApplication::sharedApplication(mtm).windows().iter().find(|w| w.title().to_string() == "luacast")?;
    Some((win, NSScreen::screens(mtm).firstObject()?.frame().size.height))
}
