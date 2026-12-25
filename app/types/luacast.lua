---@meta

---@class LuacastSearchContext
---@field keyword boolean `true` when the search matched one of this extension's keywords.
---@field trigger? string The matched keyword when `keyword` is `true`.
---@field picks table<string, number> The boost luacast adds to each row the user picked for this text, by the row's `id` as a string, else its title; empty when nothing was learned.
---@field view boolean `true` when the search comes from this extension's open view; `keyword` is then `true` too.
---@field filter? string In a view with `filters`, the chosen one.

---@class LuacastCopy
---@field kind "text" | "file" | "image"
---@field text string Copied text, newline-separated file paths, or PNG file path.
---@field size? { width: integer, height: integer } Image dimensions when `kind` is `"image"`.

---@class LuacastAction
---@field title string
---@field run? fun()
---@field url? string Path or URL opened as `luacast.open` does.
---@field copy? string Text copied to the clipboard.
---@field keep_open? boolean Keep the launcher open after running this action.
---@field confirm? string Prompt shown in the launcher status bar before running (`Enter` confirms, `Esc` cancels).
---@field key? string Keyboard shortcut chord (e.g. `"cmd+backspace"`, `"cmd+p"`, `"ctrl+d"`).

---@class LuacastRow
---@field title string
---@field subtitle? string
---@field id? string | number Names the row for learned picks in place of `title`.
---@field icon? string Path to an image, or to any other file or folder for its Finder icon, absolute or relative to the extension folder.
---@field score? number Ranking score (highest first; defaults to `50`). Under `0` the row is listed only once every extension has answered.
---@field run? fun()
---@field url? string Path or URL opened as `luacast.open` does.
---@field copy? string Text copied to the clipboard.
---@field keep_open? boolean Keep the launcher open after running the primary action.
---@field confirm? string Prompt shown in the launcher status bar before running (`Enter` confirms, `Esc` cancels).
---@field learn? boolean `false` keeps the row out of learned picks: running it records nothing and it gets no boost.
---@field actions? LuacastAction[] Extra actions shown in the `⌘K` menu.
---@field primary? string What Enter does, such as `"Paste"`, shown beside ↵ in the bottom bar; without it the bar leaves ↵ out.
---@field detail? LuacastDetail What a `"detail"` view's pane shows while the row is selected.
---@field button? string Text of a button that runs the row, at the end of the search bar while nothing is typed. For a row the extension's `empty` search returns.
---@field glyph? string A character or two, such as an emoji, drawn large in place of the icon and in a grid cell.
---@field shortcut? string Keys shown at the row's end, written as the config writes a hotkey (e.g. `"cmd+shift+v"`). Only shown: the row does not bind them.
---@field section? string In a view, the header above this row and the rows after it that share it.

---@class LuacastDetail
---@field image? string An image file, shown as it is, or any other path, shown by its Finder icon.
---@field text? string Text shown in place of the image, such as a copied note.
---@field metadata? string[][] `{ label, value }` lines under the image.

---@class LuacastView
---@field title string The command's name: the root search lists it as a row, and Enter on that row opens the view. Its `⌘K` menu sets a shortcut that opens the view from any app.
---@field names? string[] What the command is called in other languages: the root search finds it by these too, and ranks it under an app or a System Settings pane they find.
---@field placeholder? string The search field's hint in the view (default: `title .. "…"`).
---@field filters? string[] Choices of a dropdown beside the search field, opened with `⌘P`; the first, chosen when the view opens, should list everything. The search gets the chosen one as `context.filter`.
---@field layout? "list" | "detail" | "grid" `"detail"` puts a pane beside the list that shows the selected row's `detail`; `"grid"` shows rows as square cells of their `glyph`, `columns` to a line, with each section's size beside its header (default `"list"`).
---@field columns? integer How many cells a `"grid"` puts on a line, 1 to 12 (default `8`); they grow or shrink to fill it.

---@class LuacastExtension
---@field keyword? string Single keyword that routes matching searches exclusively to this extension; typed alone it is also searched as a plain word, whose rows are listed below this extension's, unless `keyword_only`.
---@field keywords? string[] List of keywords that route matching searches to this extension.
---@field keyword_only? boolean Skip plain searches that do not start with one of this extension's keywords, and keep its keywords typed alone out of the plain search.
---@field empty? boolean Also call `search("")` when the search field is empty.
---@field debounce? number Milliseconds to wait before calling `search`; cancelled when a newer search starts.
---@field search? fun(query: string, context: LuacastSearchContext): LuacastRow[]
---@field view? LuacastView A view of its own inside the launcher, searched by `search` alone; Esc or Backspace on an empty query goes back.
---@field query? fun(query: string): string?
---@field copied? fun(copy: LuacastCopy)
---@field settings? fun()
---@field loaded? fun(): LuacastLoaded? Called in the background once the extension has loaded.
---@field unload? fun()

---@class LuacastLoaded
---@field icons? string[] Icon paths, as a row's `icon`, to load before a row shows them.

---@class LuacastExecOpts
---@field cwd? string Working directory (`~` is expanded).
---@field stdin? string Bytes written to the child's standard input.
---@field env? table<string, string | false> Environment overrides (`false` unsets a variable).
---@field timeout? number Per-command timeout in seconds (capped by the current call limit).
---@field max_bytes? integer Maximum combined stdout + stderr bytes before terminating (default 16 MiB).

---@class LuacastHttpOpts
---@field method? string HTTP method (e.g. `"GET"`, `"POST"`, `"PUT"`, `"DELETE"`).
---@field headers? table<string, string> Request headers.
---@field body? string Raw request body.
---@field json? any Value JSON-encoded as the request body (sets `Content-Type: application/json` if absent).
---@field timeout? number Request timeout in seconds.

---@class LuacastStat
---@field real string Canonical resolved path.
---@field modified number Modification time in seconds since the Unix epoch.
---@field added number Added time in seconds since the Unix epoch.

---@class LuacastExtensionInfo
---@field name string
---@field source "user" | "bundled"
---@field path string
---@field keywords string[]
---@field view? string Its view's title.
---@field status "ready" | "error" | "disabled" | "not responding"
---@field load_ms? integer
---@field error? string

---@class LuacastHttp
---@field get fun(url: string, opts?: LuacastHttpOpts): string, integer
---@field request fun(url: string, opts?: LuacastHttpOpts): string, integer

---@class LuacastJson
---@field null table Read-only sentinel representing JSON `null`.
---@field object fun(t?: table): table Marks a table to encode as `{}` when empty.
---@field decode fun(text: string): any
---@field encode fun(value: any): string

---@class LuacastClipboard
---@field write fun(text: string, kind?: "text" | "file" | "image")

---@class LuacastUi
---@field set_query fun(text: string)
---@field refresh fun()

---@class LuacastFs
---@field expand fun(path: string): string
---@field mkdir fun(path: string): boolean
---@field stat fun(path: string): LuacastStat?
---@field list fun(dir: string, order?: "newest"): string[]
---@field write fun(path: string, text: string) Replaces the file in one step, readable by this account only.

---@class LuacastPlist
---@field read fun(path: string): any

---@class LuacastUrl
---@field encode fun(text: string): string

---@class LuacastStore
---@field get fun(key: string): any
---@field set fun(key: string, value: any)
---@field update fun(key: string, fn: fun(current: any): any): any

---@class LuacastUpdate
---@field state "checking" | "downloading" | "ready" | "latest" | "failed"
---@field version? string
---@field error? string Why it failed.

---@class LuacastUpdateApi
---@field check fun() Looks for a newer release of luacast and downloads it beside the app, in the background.
---@field restart fun() Puts the release that is `"ready"` in the app's place and restarts luacast into it. Call it only when the user agreed.
---@field state fun(): LuacastUpdate? How the last check went; nil before the first, and always in a build from source.

---@class luacast
---@field dir string Data folder path (default `~/.luacast`).
---@field exec fun(program: string, args?: string[], opts?: LuacastExecOpts): string, integer?, string, boolean
---@field sleep fun(ms: number): boolean
---@field http LuacastHttp
---@field json LuacastJson
---@field clipboard LuacastClipboard
---@field paste fun(text: string, kind?: "text" | "file" | "image")
---@field notify fun(message: string)
---@field ui LuacastUi
---@field fs LuacastFs
---@field plist LuacastPlist
---@field update LuacastUpdateApi
---@field running fun(): table<string, integer>
---@field quit fun(pid: integer): boolean Asks a running app to quit, as `⌘Q` does, and returns at once: whether the app was asked, not whether it quit.
---@field media_key fun(key: "play_pause" | "next" | "previous") Presses a media key.
---@field forget fun(id: string | number) Forgets the learned picks of this extension's row with that `id` (or title).
---@field extensions fun(): LuacastExtensionInfo[]
---@field config table<string, any>
---@field url LuacastUrl
---@field match fun(query: string, name: string, phrases?: string[], loose?: boolean): integer?
---@field match_names fun(query: string, title: string, names?: string[], phrases?: string[]): integer?
---@field store LuacastStore
---@field confirm fun(message: string): boolean
---@field open fun(target: string, how?: "reveal" | "edit")
---@field best fun(rows: table[], n: integer, picks?: table<string, number>): table[]
luacast = {}
