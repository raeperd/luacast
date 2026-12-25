# luacast

A minimal launcher for macOS. Bring your own features.

- A Rust core of about 1,400 lines
- Most features are Lua files you can read and change
- Save a `.lua` file in `~/.luacast/extensions/` and it loads at once
- Settings are one JSON file, `~/.luacast/config.json`. A mistake in it keeps the last good settings, and the launcher names its line
- The first launch asks for the keys that open it and has you try them once, then lists the settings. ⌘, opens that list later, with every shortcut. The keys are `"hotkey"` in that file
- Open an extension from any app with keys of your own: find it, such as Clipboard History, press ⌘K and choose Set Shortcut. They are saved as `"hotkeys": { "cmd+shift+v": { "open": "clipboard" } }` in that file

## Features

- Open apps, also by their names in the languages you type (계산기 finds Calculator)
- Calculate, and convert units, currencies and time zones
- Search emoji, clipboard history and files
- Open System Settings panes, by their English or Korean names, lock the screen and uninstall apps
- Find its own commands by Korean names too, such as 클립보드 for Clipboard History
- Open a web address in the browser, or search the web: the last row of every search, or a first word such as `g`, `nv` (Naver) or `tr` (translate). `"web_searches"` in the config file sets the sites, and `"disabled": ["web"]` turns it off
- Update itself: a new release downloads in the background, and the search bar then offers Restart to update

## Opening it with Command+Space

Choose ⌘Space on the first launch, or later in luacast Settings. Spotlight holds it, so luacast opens Spotlight's shortcuts in System Settings and says what to turn off or move there. It takes the keys once they are free.

## Updating

- luacast looks for a new release on GitHub when it starts, and when you open the launcher an hour or more later, and downloads it beside the app
- Nothing changes until you agree: click Restart to update in the search bar, or type `update` and pick Restart to Update
- It installs only a release signed with the same Developer ID as the app you run
- A build from source does not update itself, and Check for Updates opens the releases page there
- `"disabled": ["updates"]` in the config file turns all of it off

## Building

- Needs macOS on Apple silicon, Rust and the Xcode command line tools
- Release: bump `version` in `app/Cargo.toml` and push the tag `v<version>`
- The [Release workflow](.github/workflows/release.yml) signs with Developer ID when its secrets are set, and ad hoc otherwise
- Run the Release workflow by hand to sign and notarize the DMG without publishing it

```sh
make run                        # builds and opens app/dist/luacast.app, which asks for its shortcut
make dev                        # debug build, run straight from cargo
make lint                       # cargo fmt --check and clippy, as CI runs them
make test                       # end-to-end tests against the real app; NAME=calculator for one file
make build                      # the app and the website, which needs Node and pnpm
make release                    # the app and app/dist/luacast.dmg, as the Release workflow builds them
scripts/verify-hotkey-focus.sh  # the real shortcut and Korean IME, on an unlocked screen
```

`app/Makefile` takes the same app targets from `app/`.

## Extensions

- A file `~/.luacast/extensions/<name>.lua`, or a folder with `init.lua`, returning a table with `search`
- `keyword_only = true` beside `keyword` keeps the extension out of every search that does not start with its keyword, and its keyword typed alone out of the plain search
- The `luacast` table gives HTTP, JSON, `exec`, files, a store and the clipboard
- Check one without the launcher, as a coding agent can: `/Applications/luacast.app/Contents/MacOS/luacast try <file.lua> "<query>"` runs one search and prints its rows as JSON, what `print` wrote, and each error with its line and traceback, and exits 1 after an error or an unknown field
- `luacast try` writes nothing to `~/.luacast` and calls no row's `run`. It lists clipboard writes, opens, notifications and the like under `effects` in place of doing them, but `luacast.exec`, HTTP requests and files the extension writes itself are real
- Example: copy `examples/extensions/stock` to `~/.luacast/extensions/` and type `stock 삼성`

```lua
return {
  keyword = "say",  -- optional: `say hello` runs only this extension
  search = function(q)
    return { { title = "Say " .. q, run = function() luacast.exec("/usr/bin/say", { q }) end } }
  end,
}
```

### What a file returns

A table with `search`, `query` or both. Every other field is optional. A call is stopped after 5 seconds, or after 30 for `settings` and a row's `run`, and a search is stopped when a newer one starts. A single long `string.find` or other C function cannot be stopped: a second past the limit luacast lists the extension as `"not responding"` and leaves it out of searches until the call returns or you save a fixed file. The stuck call keeps a core busy until it returns or luacast quits.

| Field | What it does |
| --- | --- |
| `search(query, context)` | Called as you type. Returns a list of rows. `context.keyword` is true when a keyword was typed (`context.trigger` names which one), and `query` is then the text after it. `context.picks` maps the identity of each row the user picked for this text (its `id` as a string, else its title) to the boost luacast will add to its score, so a cut can keep it; it is empty when nothing was learned |
| `query(query)` | Called before every search. Returns the text to search for in place of `query`, or nil to keep it. A search waits 200 ms for it, then goes on with the text as it is |
| `keyword` | A first word that sends the search to this extension alone. Typed alone, it is also searched as a plain word, whose rows are listed below this extension's, unless `keyword_only` |
| `keywords` | A list of keywords (in addition to or in place of `keyword`) that route to this extension |
| `keyword_only` | `true` keeps the extension out of every search that does not start with `keyword`, and `keyword` typed alone out of the plain search |
| `empty` | `true` also calls `search` when nothing is typed |
| `debounce` | Milliseconds to wait before running `search`; cancelled automatically when a newer search starts |
| `copied(copy)` | Called when the clipboard changes, unless `clipboard_history` is off. `copy.kind` is `"text"`, `"file"` or `"image"`, and `copy.text` the text, the paths one a line, or the path of a PNG |
| `settings()` | Called when ⌘, is pressed in the launcher, which also opens luacast Settings |
| `loaded()` | Called in the background (5 s limit) once the extension has loaded, for slow work the first search should not wait for. It may return `{ icons = paths }`, icons named as a row's `icon`, which then load before a row shows them |
| `unload()` | Called (1 s limit) before the extension's Lua state closes on reload, disable or removal |

### Rows

`search` returns a list of these. Return runs the first of `run`, `url` and `copy` a row has, and copies the title when it has none.

| Field | What it is |
| --- | --- |
| `title` | The row's text, and the only field a row needs |
| `subtitle` | Smaller text under the title |
| `icon` | The path of an image or an app, absolute or from the file's folder. A folder's `icon.svg` is the icon of its rows that name none |
| `id` | A string or number that names the row when luacast learns which row you ran for what you typed. Set it when the title changes, repeats or is private. The title when left out |
| `score` | Where the row ranks among every extension's rows, highest first. 50 when left out. Under 0 is a last resort: the row is listed only once every extension has answered, and a `"run"` hotkey never runs it |
| `run` | A function to call |
| `url` | A path or URL to open, as `luacast.open` does |
| `copy` | Text to copy |
| `keep_open` | `true` keeps the launcher open when the row or action runs |
| `confirm` | Prompt shown in the launcher's status bar before the row or action runs (`↵` confirms, `Esc` cancels) |
| `learn` | `false` keeps the row out of learned picks: running it records nothing, and it gets no boost. Set it when the typed text is content, not a search, such as a URL or a sum |
| `primary` | What Return does, such as `"Open Article"`, shown beside ↵ in the launcher's bottom bar. Without it the bar leaves ↵ out |
| `shortcut` | Keys shown at the row's end, such as `"cmd+shift+v"`. Only shown: the row does not bind them |
| `button` | Text of a button that runs the row, at the end of the search bar while nothing is typed. For a row that the `empty` search returns |
| `actions` | More actions for the ⌘K menu: a list of tables with a `title`, one of `run`, `url` and `copy`, and optionally `keep_open`, `confirm` and `key` (such as `"cmd+backspace"`) |

### The `luacast` table

A global in every extension, beside Lua 5.4's standard library. An error raised in `search` or in a row's `run` shows in the launcher's status bar with your file and line, and so does a field that is not listed here, such as `subtitel`.

| Name | What it does | Returns |
| --- | --- | --- |
| `luacast.dir` | The folder luacast keeps its files in | The path, `~/.luacast` |
| `luacast.exec(program, args, opts)` | Runs a program found on `PATH` with a list of arguments, and waits for it. Optional `opts`: `cwd`, `stdin`, `env` (`false` removes a key), `timeout` (seconds), `max_bytes` (default 16 MiB) | Its output, its exit status (nil when ended by a signal, timeout or `max_bytes`), its error output and whether output was truncated |
| `luacast.sleep(ms)` | Waits `ms` milliseconds | `false` when a newer search has started, `true` otherwise |
| `luacast.http.get(url, opts)` | Fetches a URL with `curl`, following redirects (same `opts` as `http.request`) | The body and the status code |
| `luacast.http.request(url, opts)` | Sends an HTTP request with `curl`. `opts`: `method`, `headers`, `body`, `json`, `timeout` | The body and the status code |
| `luacast.json.null` | Stands for a JSON `null`, in what `decode` returns and `encode` takes | A read-only value |
| `luacast.json.object(t)` | Marks `t`, or a new table, to encode as `{}` when it is empty | The table |
| `luacast.json.decode(text)` | Parses JSON. A `null` becomes `luacast.json.null` | The value |
| `luacast.json.encode(value)` | Writes a value as indented JSON with sorted keys | The JSON text |
| `luacast.clipboard.write(text, kind)` | Copies `text`. `kind` `"file"` copies the files at the paths in `text`, one a line, and `"image"` the PNG at that path | Nothing |
| `luacast.paste(text, kind)` | Copies as `clipboard.write` does, hides the launcher and pastes into the app in front | Nothing |
| `luacast.notify(message)` | Shows a message in the launcher's status bar | Nothing |
| `luacast.ui.set_query(text)` | Shows the launcher with `text` in the search field and searches for it | Nothing |
| `luacast.ui.refresh()` | Re-runs the current search in place | Nothing |
| `luacast.fs.expand(path)` | Replaces a leading `~` with your home folder | The path |
| `luacast.fs.mkdir(path)` | Creates a folder and any missing parent folders | `true` |
| `luacast.fs.stat(path)` | Looks up a file or folder | `{ real, modified, added }`, the resolved path and two times in seconds since 1970, or nil when nothing is there |
| `luacast.fs.list(dir, order)` | Lists a folder by name, or newest first when `order` is `"newest"` | A list of names, empty when the folder cannot be read |
| `luacast.fs.write(path, text)` | Replaces a file with `text` in one step, so a crash leaves the old file or the new one. Only your account can read it | Nothing |
| `luacast.plist.read(path)` | Reads a property list file | Its value, or nil when it cannot be read |
| `luacast.update.check()` | Looks for a newer release of luacast and downloads it beside the app, in the background | Nothing |
| `luacast.update.restart()` | Puts the release that is `"ready"` in the app's place and restarts luacast into it. Call it only when the user agreed | Nothing |
| `luacast.update.state()` | How the last check went | A table whose `state` is `"checking"`, `"downloading"`, `"ready"` or `"latest"`, with a `version`, or `"failed"`, with an `error`. nil before the first check, and always in a build from source |
| `luacast.running()` | Lists running applications | A map of bundle path to process ID |
| `luacast.quit(pid)` | Asks the running app with that process ID to quit, as ⌘Q does, without waiting for it | `true` when the app was asked, not when it quit |
| `luacast.media_key(key)` | Presses a media key: `"play_pause"`, `"next"` or `"previous"` | Nothing |
| `luacast.extensions()` | Lists the extensions, also those that failed to load, are disabled or do not respond | A list of `{ name, source, path, keywords, view, status, load_ms, error }` tables |
| `luacast.config` | `~/.luacast/config.json` as a table: read `luacast.config.theme`, or assign to it to write the file. A value of the wrong kind for one of luacast's own keys is dropped, and nothing is written while the file does not parse | The key's value, or nil |
| `luacast.match(query, name, phrases, loose)` | Scores how `query` matches `name`, or the start of a word in the list `phrases` | 100 the whole name, 80 its start, 60 the start of a word, 55 the start of a word in `phrases`, 50 the words' initials, 45 every word of a query of several words starting a word of `name`, in order, with other words allowed between (`vol up` for Turn Volume Up), 40 anywhere inside, 30 one typo (a dropped, extra or wrong letter, or two letters swapped) away from the start of the name or of a word, 20 its letters in order, or nil. 30 and 20 count only when `loose` is `true`, and 30 only for an ASCII query of 5 letters or more whose first letter is right. A last Hangul syllable still being typed matches too, one tier lower: 80, 60, 55, or 20 only when `loose` is `true`. So does a query of 2 keys or more typed in the wrong layout, 2-set Korean for QWERTY or back (`zkzk` for 카카, `ㅡ먀ㅣ` for mail), under 40 and above a typo: 39 the whole name, 38 its start, 37 the start of a word, 36 the start of a word in `phrases`, 35 the words' initials or its several words, 34 anywhere inside (only when `loose` is `true`), and never as a typo or letters in order |
| `luacast.match_names(query, title, names, phrases)` | Scores a command by its `title` and `phrases` as `match` does, and by a list of `names`, what it is called in other languages | As `match`, but a match in `names` counts 48 at most, under an app found by its localized name, and 19 when it is typed in the wrong layout |
| `luacast.store.get(key)` | Reads from the extension's own `~/.luacast/data/<name>.json` | The value, or nil |
| `luacast.store.set(key, value)` | Atomically saves a value there. nil removes the key | Nothing |
| `luacast.store.update(key, fn)` | Calls `fn(current)` and atomically saves its return value | The new value |
| `luacast.url.encode(text)` | Percent-encodes text for a URL | The encoded text |
| `luacast.confirm(message)` | Asks in a dialog with Cancel and OK | `true` for OK |
| `luacast.open(target, how)` | Opens a path or URL as Finder would. `how` `"reveal"` shows a path in Finder and `"edit"` opens it in the text editor. `luacast://search?text=…` shows the launcher with that text, and `luacast://quit` quits | Nothing |
| `luacast.best(rows, n, picks)` | Picks the `n` rows the list would put first, by `score`, plus the boost in `picks` (a search's `context.picks`) when given; the rows' `score` stays as it was | A list of rows |
| `luacast.forget(id)` | Forgets which texts you ran this extension's row `id` (its title when it has no `id`) for, so they no longer rank it higher | Nothing |

`print` writes to luacast's error output, and `require` finds Lua files beside the extension's own. `os.exit`, `os.setlocale`, `os.execute` and `io.popen` are removed: run a program with `luacast.exec`. LuaLS type definitions (`---@meta`) are written to `~/.luacast/types/luacast.lua` on startup for editor completion and coding agents.
