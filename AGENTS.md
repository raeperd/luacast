# Working on luacast

## Commands

Cargo lives in `~/.cargo/bin`, which is not on the default `PATH`: `export PATH="$HOME/.cargo/bin:$PATH"`. Run cargo from `app/`.

A change is ready when these pass:

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `scripts/test-e2e.sh <name>`, for each test file `app/tests/<name>.rs` you touched. Extra arguments go to cargo test as a filter. The script waits for a machine-wide lock, because each test starts the real app with its global shortcut and the system clipboard.

## Comments

A comment says what the code cannot: why it is written this way, a constraint from outside it, a gotcha, what a magic value or a tuple's fields mean. Whatever a name, a signature, a short body or this file already tells the reader stays out of comments.

## Tests

Tests are integration tests against the real app, driven through the harness in `app/tests/support` (`mod support; use support::*;`). Each feature gets its own file `app/tests/<feature>.rs`; leave other features' test files alone. Run only the file you touched. Test real behaviour end to end: real extension files, real system apps, real HTTP servers on localhost, never mocks.

## Features

- Write a feature as a Lua extension when the extension API can express it; reach for Rust only when it cannot.
- Tinycast (`~/ghq/github.com/abue-ammar/tinycast`) is a behaviour reference: read its user docs under `website/content/docs/` and nothing else. It is AGPL and this repo is MIT, so its Swift source stays unread and none of its code, text or assets are copied.

## Website

The landing page is an Astro project in `website/`, styled with Tailwind and built from `.astro` components only, with no UI framework and no client script. Run pnpm from `website/`: `pnpm dev` serves it and `pnpm build` must pass. Its text describes what the app does today, so change it with the feature it describes. `public/og.png`, the image a shared link shows, is a picture of the hero: after a change to the hero, `pnpm og` draws it again. The Vercel project `luacast` (root directory `website/`) deploys main to https://www.1search.app. It builds main, or a pull request's preview, only when `website/` or `app/Cargo.toml` changed, because the page prints that file's version (`ignoreCommand` in `website/vercel.json`). Vercel's own pull request comments are off; `.github/workflows/website-preview.yml` posts the preview link instead.

## Pull requests

Keep a pull request under about 300 changed lines; split larger work into a stack. A pure file move may exceed that.

Open a pull request, and update one after a push, with the `create-pr` skill.
