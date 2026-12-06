# luacast

A minimal launcher for macOS. Bring your own features.

- A Rust core of about 1,350 lines
- Most features are Lua files you can read and change
- Save a `.lua` file in `~/.luacast/extensions/` and it loads at once
- Settings are one JSON file, `~/.luacast/config.json`

## Features

- Open apps
- Calculate, and convert units, currencies and time zones
- Search emoji, clipboard history and files
- Open System Settings panes, lock the screen and uninstall apps
- Open a web address in the browser

## Building

- Needs macOS on Apple silicon, Rust and the Xcode command line tools
- Release: bump `version` in `app/Cargo.toml` and push the tag `v<version>`
- The [Release workflow](.github/workflows/release.yml) signs with Developer ID when its secrets are set, and ad hoc otherwise
- Run the Release workflow by hand to sign and notarize the DMG without publishing it

```sh
scripts/package.sh              # builds dist/luacast.app and dist/luacast.dmg
open dist/luacast.app           # then press Control+Option+Space
scripts/test-e2e.sh             # end-to-end tests against the real app
scripts/verify-hotkey-focus.sh  # the real shortcut and Korean IME, on an unlocked screen
```

## Extensions

- A file `~/.luacast/extensions/<name>.lua`, or a folder with `init.lua`, returning a table with `search`
- `keyword_only = true` beside `keyword` keeps the extension out of every search that does not start with its keyword
- The `luacast` table gives HTTP, JSON, `exec`, files, a store and the clipboard
- Example: copy `examples/extensions/stock` to `~/.luacast/extensions/` and type `stock 삼성`

```lua
return {
  keyword = "say",  -- optional: `say hello` runs only this extension
  search = function(q)
    return { { title = "Say " .. q, run = function() luacast.exec("/usr/bin/say", { q }) end } }
  end,
}
```
