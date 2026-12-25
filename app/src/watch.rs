// Watches a folder tree with FSEvents, which reports each changed file by its path.

use std::ffi::{CStr, CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::Sender;

type Callback = extern "C" fn(*const c_void, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

/// version, info, retain, release, describe.
#[repr(C)]
struct Context(isize, *mut c_void, *const c_void, *const c_void, *const c_void);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *const Context,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> *mut c_void;
    fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
    fn FSEventStreamStart(stream: *mut c_void) -> u8;
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn CFStringCreateWithCString(allocator: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
    fn CFArrayCreate(
        allocator: *const c_void,
        values: *const *const c_void,
        count: isize,
        callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
    static kCFTypeArrayCallBacks: c_void;
}

/// Sends the path of every change under `dir` until the process ends.
pub fn watch(dir: &Path, changed: Sender<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    let path = CString::new(dir.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        // kCFStringEncodingUTF8
        let path = CFStringCreateWithCString(ptr::null(), path.as_ptr(), 0x0800_0100);
        if path.is_null() {
            return Err(format!("{} is not UTF-8", dir.display()));
        }
        let paths = CFArrayCreate(ptr::null(), &path, 1, &raw const kCFTypeArrayCallBacks);
        // The stream is never stopped, so what the callback reads is never freed.
        let context = Context(0, Box::into_raw(Box::new(changed)).cast(), ptr::null(), ptr::null(), ptr::null());
        // kFSEventStreamEventIdSinceNow; NoDefer | WatchRoot | FileEvents
        let stream = FSEventStreamCreate(ptr::null(), report, &context, paths, u64::MAX, 0., 0x2 | 0x4 | 0x10);
        CFRelease(paths);
        CFRelease(path);
        if stream.is_null() {
            return Err("FSEvents made no stream".into());
        }
        FSEventStreamSetDispatchQueue(stream, dispatch_queue_create(c"dev.luacast.watch".as_ptr(), ptr::null()));
        if FSEventStreamStart(stream) == 0 { Err("FSEvents did not start".into()) } else { Ok(()) }
    }
}

extern "C" fn report(
    _: *const c_void,
    changed: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    _: *const u32,
    _: *const u64,
) {
    let changed = unsafe { &*changed.cast::<Sender<PathBuf>>() };
    for n in 0..count {
        let path = unsafe { CStr::from_ptr(*paths.add(n)) };
        _ = changed.send(std::ffi::OsStr::from_bytes(path.to_bytes()).into());
    }
}
