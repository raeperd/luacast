mod support;
use support::*;

/// Installs an extension whose row runs `body`, picks it, and returns what `body` wrote to `out`.
fn run(launcher: &mut Launcher, body: &str) -> String {
    let out = launcher.home.join("out");
    launcher.install(
        "native.lua",
        &format!(
            r#"local function write(text) local f = io.open("{}", "w") f:write(text) f:close() end
            return {{ keyword = "native", search = function()
                return {{ {{ title = "go", run = function() {body} end }} }}
            end }}"#,
            out.display()
        ),
    );
    launcher.send("toggle");
    launcher.type_text("native go");
    launcher.listed("go");
    launcher.send("enter");
    launcher.wait_for("the run callback to write", |_| out.exists());
    std::fs::read_to_string(out).unwrap()
}

#[test]
#[ignore = "needs the desktop"]
fn paste_types_the_text_into_the_frontmost_window() {
    let mut launcher = Launcher::start();
    let window = TestWindow::open("native-paste");
    run(&mut launcher, r#"luacast.paste("pasted by luacast") write("done")"#);
    wait_until("the text to arrive", || window.text() == "pasted by luacast");
}
