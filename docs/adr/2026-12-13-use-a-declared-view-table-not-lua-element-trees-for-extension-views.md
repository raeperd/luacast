# Use a declared view table, not Lua element trees or Rust-native views, for extension views

## Context

Raycast opens a command such as Search Emoji & Symbols as its own view inside the launcher: a back chevron, its own placeholder, a layout of its own (a list, a sectioned list, a grid, a list beside a detail pane), an optional filter dropdown, and a bar naming the command and what Enter does. Until now an extension was reached only by a keyword typed in the one root search, and every row was drawn the same way.

AGENTS.md asks for features as Lua extensions where the extension API can express them. All three options keep the view stack (open, back, Esc) in Rust, because only the window knows the search field and the keys.

- **Declared view table.** An extension returns `view = { title, placeholder, layout, filters }`; rows gain data fields (`section`, `glyph`, `detail`, `primary`), and Rust draws each layout.
- **Lua element trees.** An extension's `search` returns a tree of boxes, text and images that Rust draws as it is.
- **Rust-native views.** Each view (emoji grid, file detail, calculator history) is written in `main.rs`, and its extension only feeds it rows.

## Decision

Use a declared view table.

| | Declared view table | Lua element trees | Rust-native views |
|---|---|---|---|
| What an extension learns | 1 table, 4 row fields | A layout language | Nothing new; it cannot make a view |
| User extensions get views | Yes, the same 4 layouts | Yes, any layout | No |
| Look stays consistent | Rust draws every view | Each extension draws its own | Rust draws every view |
| JSON per keystroke | Rows, as today | Rows plus their element trees | Rows, as today |
| Keys (arrows in a grid, ⌘K, Esc) | Rust, per layout | Each extension, or a second protocol | Rust, per view |
| Rust per new view | None, unless a new layout | None | A view each |
| A layout Rust lacks | Needs a Rust change | Possible | Needs a Rust change |

- A small interface decided it: one `view` table and four row fields cover the four Raycast layouts, and `search` stays the one function an extension writes, called with `ctx.view` set.
- Element trees win on reach, since an extension could draw a layout Rust never shipped. That needs a layout language in `api.lua`, element JSON on every keystroke, and key handling across the one-way JSON boundary, where Lua never calls back into Rust.
- Neither element trees nor Rust-native views were built; they are compared from reading `main.rs`, `extensions.rs` and `api.lua` at `a47d868`.

## Consequences

- The open view lives in `Launcher::view` in `app/src/main.rs`; `Engine::search` sends a view's searches to its extension alone, through the `commands` and `search` ops in `app/src/api.lua`.
- A new layout is a Rust change in `view()` plus a `layout` value in `app/types/luacast.lua`.
- One view per extension; a second command per extension needs `view` to become a list.
- The root search still routes keywords such as `emoji tada`, so both ways into an extension stay.
- Revisit if extensions ask for a layout the four do not cover, such as a form or a chart.
