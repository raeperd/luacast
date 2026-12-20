// The launcher's page for choosing a shortcut, in place of the results: every modifier as a keycap
// that lights while it is held, then the new keys to try once.

use rune::{Color, El, Shortcut, TextStyle, col, row, text};

use crate::{Launcher, Recording};

// Spotlight holds the first until the user frees it, which `guide` walks through.
const SUGGESTED: [&str; 3] = ["cmd+space", "alt+space", "cmd+shift+space"];

impl Recording {
    pub fn heading(&self) -> String {
        format!("Press the keys to open {}", self.title)
    }
}

pub fn build(launcher: &Launcher, palette: &[Color; 7]) -> Option<El> {
    let [_, _, rule, fg, muted, placeholder, danger] = *palette;
    let small = TextStyle::new(12., 400.).lh(16.);
    let line = |s: String, font, color| text(s).font(font).color(color);
    let cap = |glyph: &str, name: &str, width, lit: Option<Color>| {
        let cap = col().size(width, 64.).radius(12.).center().gap(2.);
        let cap = cap.border(1.5, lit.unwrap_or(rule)).fill(lit.map_or(rule.alpha(0.3), |c| c.alpha(0.12)));
        let size = if glyph.chars().count() > 1 { 16. } else { 24. };
        let color = if lit.is_some() { fg } else { muted };
        let cap = cap.child(line(glyph.into(), TextStyle::new(size, 500.).lh(28.), color));
        if name.is_empty() { cap } else { cap.child(line(name.into(), TextStyle::new(10., 400.).lh(12.), muted)) }
    };
    let modifiers = [("⌃", "control"), ("⌥", "option"), ("⇧", "shift"), ("⌘", "command")];
    let page = |heading: String, about: &str, caps: El| {
        let title = line(heading, TextStyle::new(20., 600.).lh(28.), fg);
        let about = line(about.into(), TextStyle::new(14., 400.).lh(20.), muted);
        col().w_full().grow(1.).min_h(0.).center().child(title).child(about.mt(4.)).child(caps.mt(28.))
    };
    if let Some(shortcut) = &launcher.trying {
        let caps = shortcut.keycaps().iter().fold(row().gap(8.), |caps, key| {
            let name = modifiers.iter().find(|(glyph, _)| glyph == key).map_or("", |(_, name)| name);
            caps.child(cap(key, name, if name.is_empty() { 96. } else { 64. }, Some(fg)))
        });
        return Some(page("Now press them to try".into(), "They open and close luacast from any app.", caps));
    }
    let recording = launcher.recording.as_ref()?;
    let lit = if recording.refused.is_some() { danger } else { fg };
    let held = |glyph: &str| recording.pressed.iter().any(|k| k == glyph).then_some(lit);
    let caps =
        modifiers.iter().fold(row().gap(8.), |caps, (glyph, name)| caps.child(cap(glyph, name, 64., held(glyph))));
    let key = recording.pressed.last().filter(|k| modifiers.iter().all(|(glyph, _)| glyph != k));
    let caps = caps.child(match key {
        Some(key) => cap(key, "", 96., Some(lit)),
        None => cap("any key", "", 96., None),
    });
    if let Some((owner, item)) = guide(launcher) {
        let heading = format!("{owner} uses {}", recording.pressed.concat());
        let open = row().h(24.).px(10.).radius(6.).border(1., rule).center_y().child(line("Open ↵".into(), small, fg));
        let open = open.on_press(Launcher::free_keys);
        let step = |n: &str, what: String| {
            let number = row().size(20., 20.).radius(10.).center().fill(rule).child(line(n.into(), small, fg));
            let what = line(what, TextStyle::new(13., 400.).lh(20.), fg);
            row().w_full().h(28.).gap(10.).center_y().child(number).child(what)
        };
        let steps = col().w(460.).mt(20.).gap(2.);
        let steps = steps.child(step("1", "Open Keyboard Shortcuts in System Settings".into()).child(open));
        let steps = steps.child(step("2", "Choose Spotlight in the list".into()));
        let steps = steps.child(step("3", format!("Turn off {item}, or double-click its keys to move it")));
        return Some(page(heading, "Free the keys in System Settings, and luacast takes them.", caps).child(steps));
    }
    let about = "Hold ⌘, ⌃ or ⌥, then press another key. It works from any app.";
    // The line keeps its height while empty, so a refusal moves nothing.
    let refused = line(recording.refused.clone().unwrap_or_default(), small, danger);
    let page = page(recording.heading(), about, caps).child(row().h(16.).mt(16.).child(refused));
    if recording.source.is_some() {
        return Some(page);
    }
    let chips = row().gap(8.).mt(20.).center_y().child(line("Or pick".into(), small, placeholder));
    Some(page.child(SUGGESTED.iter().fold(chips, |chips, keys| {
        let shortcut: Shortcut = keys.parse().expect("a suggested shortcut");
        let label = line(shortcut.keycaps().concat(), small, fg);
        let chip = row().h(28.).px(12.).radius(8.).border(1., rule).center_y().child(label);
        chips.child(chip.on_press(move |l: &mut Launcher| l.record(shortcut.clone())))
    })))
}

/// The macOS feature that holds the keys pressed, and its name in System Settings under Spotlight.
pub fn guide(launcher: &Launcher) -> Option<(&str, &'static str)> {
    let owner = launcher.recording.as_ref()?.taken.as_ref()?.owner.as_deref()?;
    let item = match owner {
        "Spotlight" => "Show Spotlight search",
        "Finder search" => "Show Finder search window",
        _ => return None,
    };
    Some((owner, item))
}

/// The bar that stays in view over System Settings.
pub fn aside(launcher: &Launcher, palette: &[Color; 7]) -> El {
    let [_, _, _, fg, muted, ..] = *palette;
    let keys = launcher.recording.as_ref().map(|r| r.pressed.concat()).unwrap_or_default();
    let item = guide(launcher).map_or("its keys", |(_, item)| item);
    let line = |s: String, size, color| text(s).font(TextStyle::new(size, 500.).lh(20.)).color(color);
    let bar = row().w_full().h(54.).px(20.).gap(12.).center_y().justify_between();
    bar.child(line(format!("Choose Spotlight, then turn off {item}"), 15., fg)).child(line(
        format!("luacast then takes {keys}"),
        12.,
        muted,
    ))
}

/// What the bottom bar says under the page, and its keys.
pub fn bar(launcher: &Launcher) -> Option<(String, &'static str)> {
    if launcher.trying.is_some() {
        return Some(("Nothing happens? Another app takes these keys.".into(), "⌫ Change · ↵ Done"));
    }
    let recording = launcher.recording.as_ref()?;
    if guide(launcher).is_some() {
        return Some(("Or press other keys.".into(), "↵ Open System Settings · Esc Cancel"));
    }
    Some(if launcher.welcome && recording.source.is_none() {
        ("To change it later, search for Set luacast Shortcut.".into(), "Esc Not Now")
    } else {
        (String::new(), "Esc Cancel")
    })
}
