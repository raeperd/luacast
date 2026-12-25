# Working on luacast

## Commands

Run make from the root or `app/`; `app/Makefile` puts `~/.cargo/bin`, which is not on the default `PATH`, in front. To run cargo directly, `export PATH="$HOME/.cargo/bin:$PATH"` and run it from `app/`.

A change is ready when these pass:

- `make lint`: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`
- `make test NAME=<name>`, for each test file `app/tests/<name>.rs` you touched. `FILTER=<filter>` goes to cargo test. It starts the real app headless, so it takes no focus. Each test has its own clipboard (`on_clipboard` in the harness), so four run at the same time, or `JOBS=<n>`, beside other checkouts' runs. Anything else a test shares with the whole Mac, such as the volume, it locks itself.
- `make test NAME=<name> DESKTOP=1`, when you touched a test marked `#[ignore = "needs the desktop"]` or the code it covers: focus, global shortcuts, pasting, the window's place and size, running apps and quitting. It opens real windows, presses keys, uses the system clipboard and takes the focus of whoever is at this Mac, and needs an unlocked screen, so ask before you run it. It waits for a machine-wide lock and runs one test at a time. The `test` job in CI runs every test this way on GitHub's Mac, so on a pull request read its result instead.

While you change what the window draws, look at it with `make shot DO="'type cal' 'key cmd+k'"`, then Read `app/target/shot.png`. It opens the launcher without a window, sends it the control commands in `DO` (`Launcher::control` in `app/src/main.rs` lists them), and writes the element tree to `app/target/shot.json`.

## Comments

A comment says what the code cannot: why it is written this way, a constraint from outside it, a gotcha, what a magic value or a tuple's fields mean. Whatever a name, a signature, a short body or this file already tells the reader stays out of comments.

## Tests

Tests are integration tests against the real app, driven through the harness in `app/tests/support` (`mod support; use support::*;`). Each feature gets its own file `app/tests/<feature>.rs`; leave other features' test files alone. Test real behaviour end to end: real extension files, real system apps, real HTTP servers on localhost, never mocks. Write a test to pass headless; mark it `#[ignore = "needs the desktop"]` only when it cannot, such as one that opens a `TestWindow`.

## Features

- Write a feature as a Lua extension when the extension API can express it; reach for Rust only when it cannot.
- Keep scripts out of extensions: `luacast.exec` runs a program with plain arguments, never `sh -c`, and gives `osascript` one AppleScript statement at most. Write the rest in Lua, or natively as a `luacast` function.
- Tinycast (`~/ghq/github.com/abue-ammar/tinycast`) is a behaviour reference: read its user docs under `website/content/docs/` and nothing else. It is AGPL and this repo is MIT, so its Swift source stays unread and none of its code, text or assets are copied.

## Website

The landing page is an Astro project in `website/`, styled with Tailwind and built from `.astro` components only, with no UI framework and no client script. Run pnpm from `website/`: `pnpm dev` serves it and `pnpm build` must pass. Its text describes what the app does today, so change it with the feature it describes. `public/og.png`, the image a shared link shows, is a picture of the hero: after a change to the hero, `pnpm og` draws it again. `.github/workflows/website.yml` deploys main to the Cloudflare Worker `luacast`, which serves `dist` as static assets at https://www.1search.app. It runs only when `website/` or `app/Cargo.toml` changed, because the page prints that file's version, and pull requests get no preview. `website/cloudflare.config.ts` holds the Worker's settings, without its domain: the workflow's token can only update that Worker, and a deploy with `domains` set fails with it. Change the domain in the Cloudflare dashboard, under the Worker's domains.

For design work on the page, load `impeccable` to critique, audit or polish it, Emil Kowalski's `emil-design-eng`, `animate`, `review-animations`, `improve-animations`, `animation-performance` and `fix-layout-shift` for motion and layout shift, and `design-taste-frontend` (Taste Skill) for page design. `skills-lock.json` pins them. All are committed except Taste Skill, 37 MB of photos and gitignored: restore it with `pnpm dlx skills install -a claude-code codex`. Bump them with `pnpm dlx skills update -p`.

## Pull requests

Keep a pull request under about 300 changed lines; split larger work into a stack. A pure file move may exceed that.

Open a pull request, and update one after a push, with the `create-pr` skill.
