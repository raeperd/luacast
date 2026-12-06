# Use Lua 5.4 linked into luacast, not a bundled Lua subprocess, to run extensions

## Context

Every extension had a Lua 5.4 child process of its own. A cancelled search killed that process, so the next search started cold: 264 ms for a first `apps` search. This replaces [the subprocess decision](2026-12-05-use-bundled-lua-subprocess-over-mlua.md) of the same day.

The options are Lua 5.4 linked in through `app/lua.c`, the bundled Lua 5.4 subprocess, or `mlua`. All three give each extension its own thread and Lua 5.4 state, and reload an extension by replacing that thread.

## Decision

Use Lua 5.4 linked into luacast, not a bundled Lua subprocess.

| | Linked Lua (`lua.c`) | Bundled Lua subprocess | `mlua` |
|---|---|---|---|
| Processes, 10 bundled extensions | 1 | 11 | 1 |
| Memory footprint after 3 searches | 28.7 MB | 42.8 MB | Not measured |
| Extension state after a cancelled search | Kept | Lost: worker killed | Kept |
| Stop a stuck search | Hook every 1000 instructions | Process-group `SIGKILL` | Hook |
| Stop a stuck `exec` or `sleep` | Polled; `exec` kills its process group | Process-group `SIGKILL` | Polled |
| A crash or runaway extension | Takes luacast down | Ends its worker only | Takes luacast down |
| Lua calling Rust | None: `lua.c` uses no Rust symbol | None: OS-enforced | `native.*` callbacks |
| Helper binary to sign | None | `Contents/MacOS/lua`, 298,720 B | None |
| Cost | `lua.c` 442 lines, 2 functions of its own | `lua.c` 263 lines, pipes, a reader thread | `mlua` crate |

- One process, 14.1 MB less memory, state that survives a cancel and no helper binary decided it.
- The subprocess wins isolation: nothing in Lua could take luacast down, and `SIGKILL` stopped any code. Extensions are files the user chose to install, so they are trusted as [Pi](https://github.com/badlogic/pi-mono) trusts its in-process extensions.
- `footprint` measured release builds of the subprocess (168c08f) and of this change, and all 17 e2e files ran on this change. `mlua` ran on `main` until #195 and was not rebuilt.

## Consequences

- An extension stops only at an instruction count, or inside `luacast.exec` and `luacast.sleep`. A blocking read, such as `file:read` on a FIFO, runs to its end.
- A stopped search may leave the extension's own tables half updated, since its Lua state lives on.
- `os.exit` and `os.setlocale` are removed from extensions, because they would act on the whole app.
- `os.execute` and `io.popen` are removed too, because nothing could stop the program they start. `luacast.exec` replaces both.
- Reversing touches `app/src/extensions.rs`, `app/src/api.lua`, `app/lua.c`, `app/build.rs`, `app/Cargo.toml`, `scripts/package.sh` and `scripts/bench-json.sh`.
- Revisit if an extension crashes or hangs luacast in normal use, or luacast starts installing extensions the user has not read.
