# Apply learned picks in the engine merge, not per extension in Lua

## Context

luacast should rank the row a user ran for a typed query higher the next time, for every extension. Today only the apps extension learns, in Lua: `app/extensions/apps/init.lua` keeps `usage.json` and `picks.json` and adds its own bonus to its scores.

Two places could add the boost. The engine in Rust merges every extension's rows and sorts them by `score` in `app/src/extensions.rs` (`rank`). Each extension's worker runs `search` in `app/src/api.lua`, which could record and boost the rows of that one extension. Both keep the same formula: decayed counts with a 10-day half-life, capped at 20 points.

## Decision

Apply the boost in the engine merge.

| | Engine merge (`app/src/picks.rs`) | Per extension (`api.lua`) |
|---|---|---|
| Sees which row won across extensions | Yes | No, only its own rows |
| Tie rule against other extensions' rows | Yes, in `rank` | No |
| One file, one bound, one writer | `learned.json`, 1000 picks, a lone pick dropped after 40 days unused | One store per extension, each bounded alone |
| Off switch | One check of `learn_picks` | Every worker reads it |
| Extension authors | Nothing to do | Nothing to do |
| An extension tuning its own learning | Only a row's opt-out, `learn = false` | Yes |
| Cost here | 147 lines of Rust | About the same in Lua, plus a `run` hook per worker |

- The pick is a choice between rows of different extensions, and only the merge sees them all, so the first two rows decided it.
- Per-extension learning lets an extension shape its own boost, as apps does today. That stays possible, but apps has since moved its per-query picks onto the engine; `Picks::load` in `app/src/picks.rs` migrates its `picks.json` once.
- Read the apps extension's learning and `api.lua`'s `search`; built and tested only the engine version (`app/tests/picks.rs`).

## Consequences

- `Row` carries a `boost`, never serialized, so `rank` can break score ties by it.
- A row's identity is its title within its extension, in `picks::identity`; an explicit row id would replace it there.
- Reversing it touches `app/src/picks.rs`, the two `picks::apply` calls in `app/src/extensions.rs`, and `execute` in `app/src/main.rs`.
- Revisit if an extension needs learning that the engine's formula cannot express.
