# Use Rune, not GPUI, for the launcher UI

## Context

The launcher must take typing while the previous app stays active. Otherwise `luacast.paste` pastes into the wrong app. macOS needs a non-activating `NSPanel` for that.

[Rune](https://github.com/anomalyco/rune) and [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) both have one. Rune has no release. GPUI ships Zed. The UI already runs on Rune.

## Decision

Use Rune, not GPUI.

| | Rune | GPUI |
|---|---|---|
| Launcher panel | `launcher_panel()` preset | `WindowKind::PopUp`, generic |
| Showing it | first frame drawn before it shows | no preset, untested |
| Global shortcut | built in | needs a crate |
| IME | yes | yes |
| Accessibility | AccessKit | AccessKit |
| Release | none, pinned commit | 0.2.2 on crates.io |
| Track record | created 2026-10-22 | ships Zed |
| Cost | none | rewrite about 1,360 lines |

- Rune wins the panel, the show and the shortcut. A launcher needs all three.
- GPUI wins on maturity only. A port adds no feature.
- We read GPUI's source. We did not build a GPUI launcher.

## Consequences

- A Rune bump can break the build. Dependabot opens one a week. CI only builds it, so run `make test` before the merge.
- Only `main.rs` and `placement.rs` call Rune. A port touches only those.
- Revisit if Rune goes three months without a commit or drops the launcher preset.
