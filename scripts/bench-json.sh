#!/bin/sh
# Runs the luacast.json RFC 8259 conformance checks and 1 KB / 56 KB / 1.1 MB
# decode/encode benchmark against app/src/api.lua, in the Lua 5.4 a release build links in.
set -eu
cd "$(dirname "$0")/.."

lua=$(cargo build --release --manifest-path app/Cargo.toml --message-format=json-render-diagnostics | python3 -c '
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "build-script-executed" and "static=luacast_lua" in m["linked_libs"]:
        print(m["out_dir"])
' | tail -n 1)

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cat > "$tmp/bench.lua" <<'LUA'
local j = luacast.json

local function check(name, ok, detail)
  if not ok then
    error("FAIL [" .. name .. "]: " .. tostring(detail or ""), 0)
  end
end

local function run_conformance()
  local passed = 0
  local function ok(name, fn)
    local s, err = pcall(fn)
    check(name, s, err)
    passed = passed + 1
  end

  ok("surrogate pair", function() assert(j.decode([["\uD83D\uDE00"]]) == "😀") end)
  ok("nul and slash escape", function() assert(j.decode([["\u0000\/"]]) == "\0/") end)
  ok("control char escapes lowercase", function() assert(j.encode("\0\1\31") == [["\u0000\u0001\u001f"]]) end)
  ok("null sentinel", function() assert(j.decode("null") == j.null and tostring(j.null) == "null") end)
  ok("null read-only", function() assert(not pcall(function() j.null.x = 1 end)) end)
  ok("empty object round-trip", function() assert(j.encode(j.decode([[{"a":{}}]])) == "{\n  \"a\": {}\n}") end)
  ok("json.object()", function() assert(j.encode(j.object()) == "{}") end)
  ok("empty table as array", function() assert(j.encode({}) == "[]") end)
  ok("sorted pretty keys", function() assert(j.encode({ b = 2, a = 1 }) == "{\n  \"a\": 1,\n  \"b\": 2\n}") end)
  ok("float precision", function()
    local v = 1.00000000000001
    assert(j.decode(j.encode(v)) == v)
  end)
  ok("maxinteger precision", function()
    assert(j.decode(j.encode(math.maxinteger)) == math.maxinteger)
  end)
  ok("rejects function", function() assert(not pcall(j.encode, { print })) end)
  ok("rejects sparse array", function() assert(not pcall(j.encode, { [10] = "ten" })) end)
  ok("rejects NaN and Inf", function()
    assert(not pcall(j.encode, 0 / 0))
    assert(not pcall(j.encode, math.huge))
  end)
  ok("rejects cycle", function()
    local c = {}
    c.self = c
    assert(not pcall(j.encode, c))
  end)
  ok("rejects deep encode", function()
    local d = {}
    local cur = d
    for _ = 1, 200 do cur[1] = {}; cur = cur[1] end
    assert(not pcall(j.encode, d))
  end)

  local bad = {
    "", "   ", "01", "1.", "+1", "-", "1e", "1e999", "-1e999",
    '"\\uD800"', '"\\uD800\\u0041"', '"\\uDC00"',
    '"\\u  41"', '"\\u+041"', '"\\u-001"',
    '"a\nb"', '"a\0b"', '"\255"', "[1,]", '{"a":1,}',
    string.rep("[", 200) .. string.rep("]", 200),
  }
  for _, sample in ipairs(bad) do
    ok("rejects " .. string.format("%q", sample:sub(1, 24)), function()
      assert(not pcall(j.decode, sample))
    end)
  end
  print(string.format("Conformance: %d/%d checks passed", passed, passed))
end

local function make_items(count)
  local items = {}
  for i = 1, count do
    items[i] = {
      title = "Item " .. i,
      subtitle = 'Subtitle "quoted" line\n2',
      score = 80.5,
      active = true,
      tags = { "alpha", "beta" },
    }
  end
  return items
end

local function median3(fn, iters)
  local runs = {}
  for r = 1, 3 do
    collectgarbage("collect")
    local t0 = os.clock()
    for _ = 1, iters do fn() end
    runs[r] = (os.clock() - t0) * 1000 / iters
  end
  table.sort(runs)
  return runs[2]
end

return {
  search = function()
    run_conformance()
    print(string.format("\n%-18s %10s %12s %12s", "Tier", "Payload", "Decode (ms)", "Encode (ms)"))
    print(string.rep("-", 56))
    for _, tier in ipairs({
      { "Small (10)", 10, 500 },
      { "Medium (500)", 500, 50 },
      { "Large (10,000)", 10000, 5 },
    }) do
      local label, count, iters = tier[1], tier[2], tier[3]
      local data = make_items(count)
      local encoded = j.encode(data)
      local dec_ms = median3(function() j.decode(encoded) end, iters)
      local enc_ms = median3(function() j.encode(data) end, iters)
      print(string.format("%-18s %8d B %12.4f %12.4f", label, #encoded, dec_ms, enc_ms))
    end
    return {}
  end,
}
LUA

# luacast's own calls into lua.c, from a program that takes api.lua and the messages to send it.
cat > "$tmp/main.c" <<'C'
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void *lc_new(const char *api, size_t len);
int lc_call(void *lua, const char *arg, size_t len, const uint64_t *current, uint64_t seq, uint32_t limit_ms,
            const char **out, size_t *out_len);

int main(int argc, char **argv) {
    FILE *file = fopen(argv[1], "rb");
    fseek(file, 0, SEEK_END);
    size_t size = (size_t)ftell(file);
    rewind(file);
    char *api = malloc(size);
    if (fread(api, 1, size, file) != size) return 1;
    void *lua = lc_new(api, size);
    uint64_t current = 0;
    for (int i = 2; i < argc; i++) {
        const char *out = "stopped";
        size_t len = strlen(out);
        // Ten minutes, where luacast gives a search five seconds.
        if (lc_call(lua, argv[i], strlen(argv[i]), &current, 0, 600000, &out, &len) != 0 || !strstr(out, "\"ok\":true")) {
            fprintf(stderr, "%.*s\n", (int)len, out);
            return 1;
        }
    }
    return 0;
}
C
# -Wl,-w: the linker warns once for each object of Lua, which cargo built for a newer macOS than cc links for.
cc -O2 -Wl,-w -I "$lua/include" app/lua.c "$tmp/main.c" "$lua/lib/liblua5.4.a" -framework CoreFoundation -lm -o "$tmp/bench"
"$tmp/bench" app/src/api.lua \
  "{\"name\":\"bench\",\"entry\":\"$tmp/bench.lua\",\"dir\":\"$tmp\",\"config\":{}}" \
  '{"op":"search","query":"","keyword":false,"config":{}}'
