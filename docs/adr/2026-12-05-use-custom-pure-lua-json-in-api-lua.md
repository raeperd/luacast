# Use custom pure-Lua JSON, not C JSON or a Lua library, in api.lua

## Context

Removing `mlua` drops `serde_json` from extensions, yet web APIs, CLI `--json` tools, `luacast.store`, and the stdin/stdout worker protocol all need JSON. Standard Lua 5.4 has no built-in JSON parser.

The options are custom pure-Lua JSON in `app/src/api.lua`, custom C JSON in the bundled `lua` binary (`app/json.c`), or an MIT pure-Lua library (`actboy168/json.lua`, `lunajson` 1.2.4, `rxi/json.lua`, `dkjson` 2.8). All keep `luacast` free of Lua linkage and preserve `luacast.json.decode` / `encode`.

## Decision

Use custom pure-Lua JSON, not C JSON or a Lua library.

| | Custom pure-Lua (`api.lua`) | C JSON (`app/json.c`) | `actboy168/json.lua` + wrapper | `lunajson` / `rxi` / `dkjson` |
|---|---|---|---|---|
| Contract checks (of 33) | 33 / 33 | 33 / 33 | 26 / 33 shipped; 33 / 33 wrapped | 24 / 15 / 8 of 33 |
| 1.1 KB decode / pretty encode | 0.062 / 0.054 ms | 0.010 / 0.007 ms | 0.082 / 0.076 ms | 0.046–0.104 ms (only `dkjson` has pretty) |
| 56 KB decode / pretty encode | 3.15 / 2.62 ms | 0.36 / 0.33 ms | 3.50 / 3.58 ms | 2.31–5.19 ms decode |
| 1.1 MB decode | 62.5 ms | 7.21 ms | 70.7 ms | 46.5–103 ms |
| Memory safety | Safe Lua | Manual Lua C API (POC hit live `__gc` UAF) | Safe Lua | Safe Lua |
| Stock `lua` 5.4 (`LUACAST_LUA`) | Yes | No (needs `_sys.json_*`) | Yes (multi-file) | Yes |
| Code footprint | ~380 Lua lines | 865 C lines (+912 B binary) | 741 + ~80 wrapper lines | 388–788 lines + custom pretty encoder |

- Passing all 33 `luacast.json` checks in ~380 lines of memory-safe Lua, with sub-millisecond 1 KB latency and stock Lua 5.4 portability, decided it.
- C JSON wins speed by 6–8.6×, but typical launcher payloads (1–56 KB) are already 0.06–3.2 ms in Lua, and owning 865 lines of manual Lua-C glue introduced a live `__gc` use-after-free and `os.setlocale` float corruption during review.
- We built, code-reviewed, and benchmarked both custom pure-Lua (PR #198) and custom C JSON (PR #199), and ran all four open-source Lua libraries against the same release Lua 5.4 binary and 33-check harness.

## Consequences

- `luacast.json` semantics (sorted 2-space pretty output, `luacast.json.null`, `luacast.json.object()`, RFC 8259 limits) live in `app/src/api.lua` and are guarded by `app/tests/api.rs` and `scripts/bench-json.sh`.
- Changing JSON implementations touches only `app/src/api.lua` (and `app/lua.c` / `app/build.rs` if moving to C).
- Stock Lua 5.4 portability no longer applies. Since #219 (merged 2026-12-06), `api.lua` runs only inside luacast and `LUACAST_LUA` is gone.
- Revisit if extensions routinely parse >1 MB JSON per keystroke; if so, wrap a battle-tested single-file C library like `yyjson` rather than hand-written C.
