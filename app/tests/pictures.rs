// Pictures shown as icons: drawn whatever their format, and kept at the size they are drawn.

mod support;

use std::path::Path;
use std::process::Command;

use support::*;

/// A red square as `red.<format>` in the launcher's home, `side` pixels a side.
fn red(launcher: &Launcher, format: &str, side: u32) {
    let png = launcher.home.join("3x2.png");
    std::fs::write(&png, RED_PNG).unwrap();
    sips(
        &["-z", &side.to_string(), &side.to_string(), "-s", "format", format],
        &png,
        &launcher.home.join(format!("red.{format}")),
    );
}

fn sips(options: &[&str], from: &Path, to: &Path) {
    let run = Command::new("sips").args(options).arg(from).arg("--out").arg(to).output().unwrap();
    assert!(run.status.success() && to.exists(), "{run:?}");
}

/// Lists a row for each of `formats` whose icon is that red square.
fn list(launcher: &mut Launcher, formats: &[&str]) {
    let rows: Vec<_> = formats
        .iter()
        .map(|f| format!(r#"{{ title = "red {f}", icon = "{}/red.{f}", score = 100 }}"#, launcher.home.display()))
        .collect();
    let source = format!("return {{ search = function() return {{ {} }} end }}", rows.join(", "));
    launcher.install("red.lua", &source);
    launcher.send("toggle");
    launcher.type_text("red");
    launcher.listed(&format!("red {}", formats[0]));
}

#[test]
fn heic_and_tiff_pictures_are_drawn_as_png_ones_are() {
    let shot = std::env::temp_dir().join(format!("luacast-pictures-{}.png", std::process::id()));
    let mut launcher = Launcher::builder().command(|c| _ = c.arg("--snap").arg(&shot).arg("--settle")).start();
    let formats = ["png", "heic", "tiff"];
    formats.iter().for_each(|f| red(&launcher, f, 400));
    let apps = launcher.snapshot().icons_loaded;
    list(&mut launcher, &formats);
    launcher.wait_for("the three icons to load", |s| s.icons_loaded == apps + 3);
    launcher.send("capture");
    launcher.wait_for_exit();

    let bmp = shot.with_extension("bmp");
    sips(&["-s", "format", "bmp"], &shot, &bmp);
    let pixels = std::fs::read(&bmp).unwrap();
    // Blue, green, red, alpha, after a header whose length is at byte 10. HEIC changes the red a little.
    let start = u32::from_le_bytes(pixels[10..14].try_into().unwrap()) as usize;
    let red = pixels[start..].as_chunks::<4>().0.iter().filter(|p| p[0] < 30 && p[1] < 30 && p[2] > 225).count();
    // An icon is 28 points, 56 pixels a side; the last pixels at an edge may be blended.
    assert!((3 * 54 * 54..=3 * 56 * 56).contains(&red), "{red} red pixels");
    _ = std::fs::remove_file(shot);
    _ = std::fs::remove_file(bmp);
}

#[test]
fn a_large_picture_takes_no_more_memory_than_its_icon() {
    let mut launcher = Launcher::start();
    // 64 MB once decoded.
    red(&launcher, "png", 4000);
    let (apps, before) = (launcher.snapshot().icons_loaded, launcher.resident_mb());
    list(&mut launcher, &["png"]);
    launcher.wait_for("the icon to load", |s| s.icons_loaded > apps);
    let grown = launcher.resident_mb() - before;
    assert!(grown < 40, "grew by {grown} MB");
}
