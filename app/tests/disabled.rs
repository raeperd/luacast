mod support;
use support::*;

#[test]
fn a_disabled_bundled_extension_returns_no_rows_until_it_is_enabled_again() {
    let mut launcher = Launcher::builder().bundled(&[("greet.lua", &echo("bundled"))]).start();
    launcher.type_text("hello");
    launcher.listed("bundled hello");

    let after = launcher.snapshot().status_events;
    launcher.write_config(r#"{ "disabled": ["greet.lua"] }"#);
    launcher.status("Disabled greet.lua", after);
    launcher.type_text("hi");
    let snapshot = launcher.results("hi");
    assert!(snapshot.rows.is_empty(), "{snapshot:?}");

    let after = launcher.snapshot().status_events;
    launcher.write_config("{}");
    launcher.status("Loaded greet.lua", after);
    launcher.type_text("hey");
    launcher.listed("bundled hey");
}

#[test]
fn disabling_the_applications_lists_no_apps() {
    let mut launcher = Launcher::builder().config(r#"{ "disabled": ["apps"] }"#).start();
    launcher.type_text("calcu");
    assert!(launcher.results("calcu").rows.is_empty());
    let after = launcher.snapshot().status_events;
    launcher.write_config("{}");
    launcher.status("Loaded apps", after);
    launcher.type_text("calc");
    assert_eq!(launcher.results("calc").titles(), ["Calculator"]);
}
