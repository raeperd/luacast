mod support;

use support::*;

const OFFER: &str = r#"return { empty = true, search = function(q)
    return { { title = "Offer", button = "Take it", keep_open = true, run = function() error("taken", 0) end } }
end }"#;

#[test]
fn the_empty_search_bar_shows_a_rows_button_which_runs_the_row() {
    let mut launcher = Launcher::builder().bundled(&[("offer.lua", OFFER)]).start();
    launcher.send("toggle");
    let shown = launcher.wait_for("the button", |s| s.button.as_deref() == Some("Take it"));
    assert!(!shown.expanded);

    launcher.type_text("offer");
    assert_eq!(launcher.listed("Offer").button, None, "the button gives way to what is typed");

    launcher.type_text("");
    let after = launcher.wait_for("the button", |s| s.button.is_some()).runs_finished;
    launcher.send("button");
    let ran = launcher.ran(after);
    assert_eq!(ran.status, "Error in offer.lua: taken");
    assert!(ran.expanded, "the list opens, as its bottom bar shows the error");
}
