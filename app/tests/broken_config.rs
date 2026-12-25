// A config.json that does not parse: luacast keeps the last good settings, says where the mistake
// is, and writes nothing to the file.

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::*;

const GOOD: &str = r#"{
  "hotkey": "ctrl+alt+shift+f19",
  "launch_at_login": true,
  "theme": "light"
}
"#;

/// The good config with a comma after its last value, on line 4.
fn broken() -> String {
    GOOD.replace("\"light\"\n", "\"light\",\n")
}

fn write(file: &Path, config: &str) {
    std::fs::write(file, config).unwrap();
}

#[test]
fn a_mistake_keeps_the_settings_and_names_its_line_until_it_is_fixed() {
    let mut launcher = Launcher::builder().config(GOOD).start();
    let (file, agent) = (launcher.home.join("config.json"), launcher.home.join("LaunchAgents/dev.luacast.app.plist"));
    launcher.send("toggle");
    launcher.wait_for("the bar alone", |s| s.visible && !s.expanded);

    write(&file, &broken());
    // The bar reads the reloaded file before the window opens to show it.
    let snapshot =
        launcher.wait_for("the mistake", |s| s.expanded && s.bar == "Error in config.json line 4: trailing comma");
    assert_eq!(snapshot.hotkey.as_deref(), Some("ctrl+alt+shift+f19"));
    assert_eq!((snapshot.theme.as_str(), &snapshot.config["launch_at_login"]), ("light", &true.into()));
    assert!(agent.exists());

    write(&file, &GOOD.replace("true,", "true"));
    launcher.wait_for("the missing comma", |s| s.bar == "Error in config.json line 3: expected `,` or `}`");

    write(&file, &GOOD.replace("light", "dark"));
    launcher.wait_for("the fixed file", |s| s.theme == "dark" && !s.expanded && !s.bar.contains("config.json"));
}

#[test]
fn a_change_to_a_broken_file_is_refused_out_loud() {
    let mut launcher = Launcher::builder().config(GOOD).start();
    launcher.install(
        "tint.lua",
        r#"return { search = function(q)
            return { { title = q .. " " .. luacast.config.theme, keep_open = true, run = function()
                luacast.config.theme = "dark"
                luacast.ui.refresh()
            end } }
        end }"#,
    );
    let file = launcher.home.join("config.json");
    launcher.send("toggle");
    launcher.type_text("tint");
    launcher.listed("tint light");
    write(&file, &broken());
    launcher.wait_for("the mistake", |s| s.bar.starts_with("Error in config.json"));

    launcher.send("enter");
    launcher.wait_for("the refusal", |s| s.bar == "Not saved. Error in config.json line 4: trailing comma");
    // The extension goes back to the value in use.
    launcher.listed("tint light");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), broken());
}

#[test]
fn starting_on_a_broken_file_shows_the_mistake_and_leaves_the_login_item() {
    let agents = std::env::temp_dir().join(format!("luacast-broken-config-{}", std::process::id()));
    std::fs::create_dir_all(&agents).unwrap();
    let agent = agents.join("dev.luacast.app.plist");
    std::fs::write(&agent, "kept").unwrap();
    let mut launcher = Launcher::builder()
        .config(&broken())
        .command(|app| _ = app.env("LUACAST_FIRST_RUN", "1").env("LUACAST_LAUNCH_AGENTS_DIR", &agents))
        .start();

    let snapshot = launcher.wait_for("the launcher", |s| s.visible);
    assert_eq!(snapshot.bar, "Error in config.json line 4: trailing comma");
    assert!(snapshot.expanded && !snapshot.welcome && snapshot.recording.is_none(), "{snapshot:?}");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "kept");

    write(&launcher.home.join("config.json"), &GOOD.replace("true", "false"));
    launcher.wait_for("the settings", |s| s.hotkey.is_some());
    assert!(!agent.exists());
    std::fs::remove_dir_all(agents).unwrap();
}

#[test]
fn extensions_writing_at_once_lose_nothing() {
    let mut launcher = Launcher::builder().config(GOOD).start();
    for key in ["a", "bbbbbbbbbb"] {
        launcher.install(
            &format!("{key}.lua"),
            &format!(
                "return {{ settings = function() luacast.config.{key} = (luacast.config.{key} or 0) + 1 end,
                    search = function() return {{}} end }}"
            ),
        );
    }
    for _ in 0..40 {
        launcher.send("key cmd+,");
    }
    launcher.wait_for("every write", |s| s.config.get("a") == Some(&40.into()));
    launcher.wait_for("every write", |s| s.config.get("bbbbbbbbbb") == Some(&40.into()));
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(launcher.home.join("config.json")).unwrap()).unwrap();
    assert_eq!((&saved["a"], &saved["bbbbbbbbbb"], &saved["theme"]), (&40.into(), &40.into(), &"light".into()));
}

#[test]
fn a_linked_config_stays_a_link_and_keeps_its_permissions() {
    let mut launcher = Launcher::start();
    let (link, dotfile) = (launcher.home.join("config.json"), launcher.home.join("dotfiles/luacast.json"));
    std::fs::create_dir(launcher.home.join("dotfiles")).unwrap();
    std::os::unix::fs::symlink("dotfiles/luacast.json", &link).unwrap();
    // The link's file is not there yet.
    launcher.send("set theme light");
    launcher.wait_for("the setting", |s| s.config.get("theme") == Some(&"light".into()));
    std::fs::set_permissions(&dotfile, std::fs::Permissions::from_mode(0o600)).unwrap();
    launcher.send("set size large");
    launcher.wait_for("the setting", |s| s.config.get("size") == Some(&"large".into()));

    assert!(link.is_symlink());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&dotfile).unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({ "theme": "light", "size": "large" }));
    assert_eq!(std::fs::metadata(&dotfile).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_dir(dotfile.parent().unwrap()).unwrap().count(), 1, "a temporary file is left");
}
