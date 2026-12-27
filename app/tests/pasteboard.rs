// Without `DESKTOP=1` a test has a clipboard of its own, so tests can run at the same time and
// leave the clipboard of whoever is at this Mac alone.

mod support;

use std::thread;

use objc2_app_kit::NSPasteboard;
use objc2_foundation::ns_string;
use support::*;

#[test]
fn a_copy_reaches_neither_another_test_nor_the_system_clipboard() {
    if std::env::var_os("LUACAST_DESKTOP").is_some() {
        return;
    }
    let mut launcher = Launcher::start();
    launcher.install("echo.lua", &echo("mine"));
    set_clipboard("untouched");
    // Another test is another thread.
    thread::spawn(|| {
        let mut launcher = Launcher::start();
        launcher.install("echo.lua", &echo("other"));
        launcher.type_text("x");
        launcher.listed("other x");
        launcher.send("enter");
        wait_until("the other test's copy", || clipboard() == "other copied x");
    })
    .join()
    .unwrap();
    assert_eq!(clipboard(), "untouched");
    launcher.type_text("x");
    launcher.listed("mine x");
    launcher.send("enter");
    wait_until("the copy", || clipboard() == "mine copied x");
    let system = NSPasteboard::generalPasteboard().stringForType(ns_string!("public.utf8-plain-text"));
    assert!(system.is_none_or(|text| !text.to_string().ends_with("copied x")));
}
