-- The `luacast` API and the one-way JSON runtime of one extension. extensions.rs runs this chunk in
-- the extension's own Lua state, inside luacast, with the init message; it answers with what the
-- extension declares and the function that takes each request. Every answer is JSON with effects.

-- Shared process state and unstoppable subprocesses stay out of extensions; use luacast.exec.
os.exit, os.setlocale, os.execute, io.popen = nil, nil, nil, nil
local devnull = io.open("/dev/null", "r")
if devnull then io.input(devnull); io.stdin = devnull end
io.output(io.stderr); io.stdout = io.stderr
local sys = _sys
_sys = nil
function print(...)
  local parts = {}
  for i = 1, select("#", ...) do parts[i] = tostring(select(i, ...)) end
  io.stderr:write(table.concat(parts, "\t"), "\n")
end

local byte, sub, find, format, char = string.byte, string.sub, string.find, string.format, string.char
local concat, sort = table.concat, table.sort
local type, pairs, ipairs, next, tonumber, tostring = type, pairs, ipairs, next, tonumber, tostring
local math_type, math_huge = math.type, math.huge
local utf8_len, utf8_char = utf8.len, utf8.char
local json_escape = sys.json_escape
local MAX_DEPTH = 128
local JSON_NULL = setmetatable({}, {
  __newindex = function() error("luacast.json.null is read-only", 0) end,
  __tostring = function() return "null" end,
  __metatable = false,
})
local JSON_OBJECTS = setmetatable({}, { __mode = "k" })
local function json_object(t)
  t = t or {}
  JSON_OBJECTS[t] = true
  return t
end

local UNESC = { [34] = '"', [92] = "\\", [47] = "/", [98] = "\b", [102] = "\f", [110] = "\n", [114] = "\r", [116] = "\t" }
local INDENTS = setmetatable({}, {
  __index = function(t, d) local s = "\n" .. string.rep("  ", d); t[d] = s; return s end,
})

local function sanitize_utf8(s)
  local out, i = {}, 1
  while i <= #s do
    local ok, err = utf8_len(s, i)
    if ok then out[#out + 1] = sub(s, i); break end
    if err > i then out[#out + 1] = sub(s, i, err - 1) end
    out[#out + 1], i = "\239\191\189", err + 1
  end
  return concat(out)
end

local function encode_val(v, pretty, depth, buf, n, visiting)
  local t = type(v)
  if v == nil or v == JSON_NULL then buf[n + 1] = "null"; return n + 1
  elseif t == "boolean" then buf[n + 1] = v and "true" or "false"; return n + 1
  elseif t == "number" then
    if v ~= v or v == math_huge or v == -math_huge then error("cannot encode non-finite number as JSON", 0) end
    if math_type(v) == "integer" then buf[n + 1] = tostring(v); return n + 1 end
    local s = tostring(v)
    buf[n + 1] = tonumber(s) == v and s or format("%.17g", v)
    return n + 1
  elseif t == "string" then
    buf[n + 1], buf[n + 2], buf[n + 3] = '"', json_escape(v), '"'
    return n + 3
  elseif t ~= "table" then error("cannot encode " .. t .. " as JSON", 0)
  elseif visiting[v] then error("cannot encode cyclic table as JSON", 0)
  elseif depth >= MAX_DEPTH then error("JSON nesting depth exceeded", 0) end

  local count, max_i, all_int, all_str, keys = 0, 0, true, true, nil
  for k in pairs(v) do
    count = count + 1
    if type(k) == "string" then
      all_int = false
      if all_str then keys = keys or {}; keys[count] = k end
    elseif math_type(k) == "integer" and k >= 1 then
      if k > max_i then max_i = k end
      all_str = false
    else
      all_int, all_str = false, false
    end
  end
  if count == 0 then buf[n + 1] = JSON_OBJECTS[v] and "{}" or "[]"; return n + 1 end

  visiting[v] = true
  local pad, close = pretty and INDENTS[depth + 1] or "", pretty and INDENTS[depth] or ""
  local sep = pretty and ("," .. pad) or ","
  if all_int and max_i == count then
    n = n + 1; buf[n] = pretty and ("[" .. pad) or "["
    for i = 1, count do
      if i > 1 then n = n + 1; buf[n] = sep end
      n = encode_val(v[i], pretty, depth + 1, buf, n, visiting)
    end
    n = n + 1; buf[n] = pretty and (close .. "]") or "]"
  elseif all_str then
    if pretty then sort(keys) end
    local colon = pretty and ": " or ":"
    n = n + 1; buf[n] = pretty and ("{" .. pad) or "{"
    for i = 1, count do
      if i > 1 then n = n + 1; buf[n] = sep end
      local k = keys[i]
      buf[n + 1], buf[n + 2], buf[n + 3], buf[n + 4] = '"', json_escape(k), '"', colon
      n = encode_val(v[k], pretty, depth + 1, buf, n + 4, visiting)
    end
    n = n + 1; buf[n] = pretty and (close .. "}") or "}"
  else
    visiting[v] = nil
    error("cannot encode table with mixed or sparse keys as JSON", 0)
  end
  visiting[v] = nil
  return n
end

local function json_encode(root, pretty)
  local buf = {}
  local n = encode_val(root, pretty, 0, buf, 0, {})
  local out = concat(buf, "", 1, n)
  return utf8_len(out) and out or sanitize_utf8(out)
end

local function skip_ws(s, i)
  local b = byte(s, i)
  if b == 32 or b == 9 or b == 10 or b == 13 then return find(s, "[^ \t\n\r]", i + 1) or #s + 1 end
  return i
end

local function parse_str(s, i)
  i = i + 1
  local j = find(s, '[%z\1-\31\\"]', i)
  if not j then error("unterminated JSON string", 0) end
  if byte(s, j) == 34 then return sub(s, i, j - 1), j + 1 end
  local out, n = {}, 0
  while true do
    if j > i then n = n + 1; out[n] = sub(s, i, j - 1) end
    local b = byte(s, j)
    if b == 34 then return concat(out, "", 1, n), j + 1
    elseif b ~= 92 then error("unescaped control character in JSON string", 0) end
    local eb = byte(s, j + 1)
    local un = UNESC[eb]
    if un then
      n = n + 1; out[n], i = un, j + 2
    elseif eb == 117 then
      if not find(s, "^%x%x%x%x", j + 2) then error("invalid unicode escape", 0) end
      local cp = tonumber(sub(s, j + 2, j + 5), 16)
      i = j + 6
      if cp >= 0xD800 and cp <= 0xDBFF then
        if byte(s, i) ~= 92 or byte(s, i + 1) ~= 117 or not find(s, "^%x%x%x%x", i + 2) then
          error("unpaired high surrogate in JSON string", 0)
        end
        local lo = tonumber(sub(s, i + 2, i + 5), 16)
        if lo < 0xDC00 or lo > 0xDFFF then error("unpaired high surrogate in JSON string", 0) end
        cp, i = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00), i + 6
      elseif cp >= 0xDC00 and cp <= 0xDFFF then
        error("unpaired low surrogate in JSON string", 0)
      end
      n = n + 1; out[n] = utf8_char(cp)
    else
      error("invalid escape \\" .. (eb and char(eb) or ""), 0)
    end
    j = find(s, '[%z\1-\31\\"]', i)
    if not j then error("unterminated JSON string", 0) end
  end
end

local function parse_num(s, i)
  local _, j = find(s, "^%-?0", i)
  if not j then _, j = find(s, "^%-?[1-9]%d*", i) end
  if not j then error("invalid JSON at byte " .. i, 0) end
  if byte(s, j + 1) == 46 then
    _, j = find(s, "^%.%d+", j + 1)
    if not j then error("invalid JSON number at byte " .. i, 0) end
  end
  local b = byte(s, j + 1)
  if b == 101 or b == 69 then
    _, j = find(s, "^[eE][%+%-]?%d+", j + 1)
    if not j then error("invalid JSON number at byte " .. i, 0) end
  end
  local num = tonumber(sub(s, i, j))
  if not num or num == math_huge or num == -math_huge then error("JSON number out of range at byte " .. i, 0) end
  return num, j + 1
end

local function parse_val(s, i, keep_null, depth)
  i = skip_ws(s, i)
  local b = byte(s, i)
  if b == 34 then return parse_str(s, i)
  elseif b == 123 or b == 91 then
    if depth >= MAX_DEPTH then error("JSON nesting depth exceeded", 0) end
    local close_b, is_obj = b == 123 and 125 or 93, b == 123
    i = skip_ws(s, i + 1)
    local tbl, n = {}, 0
    if byte(s, i) == close_b then
      if is_obj then JSON_OBJECTS[tbl] = true end
      return tbl, i + 1
    end
    while true do
      if is_obj then
        if byte(s, i) ~= 34 then error("expected string key", 0) end
        local k; k, i = parse_str(s, i)
        i = skip_ws(s, i)
        if byte(s, i) ~= 58 then error("expected ':'", 0) end
        tbl[k], i = parse_val(s, i + 1, keep_null, depth + 1)
      else
        n = n + 1
        tbl[n], i = parse_val(s, i, keep_null, depth + 1)
      end
      i = skip_ws(s, i)
      local sep = byte(s, i)
      if sep == close_b then return tbl, i + 1
      elseif sep ~= 44 then error(is_obj and "expected ',' or '}'" or "expected ',' or ']'", 0) end
      i = skip_ws(s, i + 1)
    end
  elseif b == 116 and sub(s, i, i + 3) == "true" then return true, i + 4
  elseif b == 102 and sub(s, i, i + 4) == "false" then return false, i + 5
  elseif b == 110 and sub(s, i, i + 3) == "null" then return keep_null and JSON_NULL or nil, i + 4
  else return parse_num(s, i) end
end

local function json_decode(s, keep_null)
  if type(s) ~= "string" then error("expected JSON string", 0) end
  if not utf8_len(s) then error("invalid UTF-8 in JSON", 0) end
  local value, i = parse_val(s, 1, keep_null, 0)
  i = skip_ws(s, i)
  if i <= #s then error("trailing JSON at byte " .. i, 0) end
  return value
end

local function reply(msg)
  local ok, encoded = pcall(json_encode, msg, false)
  return ok and encoded or json_encode({ ok = false, error = tostring(encoded), effects = {} }, false)
end

local init = json_decode((...), false)
local name, entry, fields = init.name, init.entry, init.fields
-- Under `luacast try`, what would reach outside the extension becomes an effect, which is only printed.
local trial = init.trial
local current_config, config_schema, current_extensions, effects, call_timeout = init.config, init.schema, init.extensions or {}, {}, 5
local current_update
local home = os.getenv("HOME")

local function expand(path)
  return path == "~" and home or (path:sub(1, 2) == "~/" and home .. path:sub(2) or path)
end

local function exec(prog, args, opts)
  local argv = { tostring(prog) }
  for at, arg in ipairs(args or {}) do argv[at + 1] = tostring(arg) end
  if opts ~= nil then
    if type(opts) ~= "table" then error("exec options must be a table", 0) end
    if opts.cwd ~= nil then
      opts = { cwd = expand(opts.cwd), stdin = opts.stdin, env = opts.env, timeout = opts.timeout, max_bytes = opts.max_bytes }
    end
  end
  return sys.exec(argv, opts)
end

local function config_valid(field, v)
  local kind = config_schema[field]
  if kind == nil then return pcall(json_encode, v, false)
  elseif type(kind) == "table" then
    for _, option in ipairs(kind.one_of) do if v == option then return true end end
    return false
  elseif kind == "uint" then return math.type(v) == "integer" and v >= 0
  elseif kind == "string" or kind == "boolean" then return type(v) == kind
  elseif type(v) ~= "table" or v == JSON_NULL then return false
  elseif kind == "strings" then
    local n, max_i = 0, 0
    for k, val in pairs(v) do
      if math.type(k) ~= "integer" or k < 1 or type(val) ~= "string" then return false end
      if k > max_i then max_i = k end
      n = n + 1
    end
    return max_i == n
  end
  for k, val in pairs(v) do
    local action = kind == "actions" and type(val) == "table" and val ~= JSON_NULL
      and (type(val.run) == "string" or type(val.open) == "string")
    if type(k) ~= "string" or not (type(val) == "string" or action) then return false end
  end
  return true
end

local function copy_effect(fn_name, paste)
  return function(text, media)
    if type(text) ~= "string" then error(fn_name .. " expects a string", 0) end
    if media ~= nil and type(media) ~= "string" then error(fn_name .. " media must be a string", 0) end
    effects[#effects + 1] = { kind = "clipboard", text = text, media = media, paste = paste }
  end
end

local function http_request(url, opts)
  if opts ~= nil and type(opts) ~= "table" then error("http.request options must be a table", 0) end
  opts = opts or {}
  local timeout = type(opts.timeout) == "number" and opts.timeout > 0 and opts.timeout or call_timeout
  local args = { "-sS", "-L", "--max-time", tostring(timeout), "-w", "\n%{http_code}" }
  if opts.method ~= nil then
    args[#args + 1] = "-X"
    args[#args + 1] = tostring(opts.method)
  end
  local has_content_type = false
  if type(opts.headers) == "table" then
    for k, v in pairs(opts.headers) do
      if type(k) == "string" then
        if k:lower() == "content-type" then has_content_type = true end
        args[#args + 1] = "-H"
        args[#args + 1] = k .. ": " .. tostring(v)
      end
    end
  end
  local body = opts.body
  if opts.json ~= nil then
    body = json_encode(opts.json, false)
    if not has_content_type then
      args[#args + 1] = "-H"
      args[#args + 1] = "Content-Type: application/json"
    end
  end
  local exec_opts = nil
  if body ~= nil then
    args[#args + 1] = "--data-binary"
    args[#args + 1] = "@-"
    exec_opts = { stdin = tostring(body) }
  end
  args[#args + 1] = "--"
  args[#args + 1] = tostring(url)
  local out, status, err = exec("/usr/bin/curl", args, exec_opts)
  if status ~= 0 then error(err ~= "" and err or ("curl exited with status " .. tostring(status)), 0) end
  local resp, code = out:match("^(.*)\n(%d%d%d)$")
  if not code then error("invalid http response", 0) end
  return resp, tonumber(code)
end

local function clone_val(v)
  if type(v) ~= "table" or v == JSON_NULL then return v end
  local out = {}
  for k, val in pairs(v) do out[k] = clone_val(val) end
  if JSON_OBJECTS[v] then JSON_OBJECTS[out] = true end
  return out
end

local api = {
  dir = init.dir,
  exec = exec,
  sleep = function(ms) return not (ms > 0) or sys.sleep(ms) end,
  http = {
    request = http_request,
    get = function(url, opts) return http_request(url, opts) end,
  },
  json = {
    null = JSON_NULL,
    object = json_object,
    decode = function(s) return json_decode(s, true) end,
    encode = function(v) return json_encode(v, true) end,
  },
  clipboard = { write = copy_effect("clipboard.write", false) },
  paste = copy_effect("paste", true),
  notify = function(message)
    effects[#effects + 1] = { kind = "notify", message = tostring(message) }
  end,
  ui = {
    set_query = function(text)
      if type(text) ~= "string" then error("ui.set_query expects a string", 0) end
      effects[#effects + 1] = { kind = "set_query", text = text }
    end,
    refresh = function()
      effects[#effects + 1] = { kind = "refresh" }
    end,
  },
  fs = {
    expand = expand,
    mkdir = function(path) return sys.fs_mkdir(expand(path)) end,
    stat = function(path)
      local real, modified, added = sys.fs_stat(expand(path))
      return real and { real = real, modified = modified, added = added } or nil
    end,
    list = function(dir, order)
      if order and order ~= "newest" then error("fs.list cannot order by " .. string.format("%q", order), 0) end
      return sys.fs_list(expand(dir), order == "newest")
    end,
    write = function(path, text) sys.fs_write(expand(path), text) end,
  },
  forget = function(id)
    if type(id) ~= "string" and type(id) ~= "number" then error("forget expects a string or number", 0) end
    effects[#effects + 1] = { kind = "forget", id = tostring(id) }
  end,
  update = {
    state = function() return clone_val(current_update) end,
    check = function() effects[#effects + 1] = { kind = "check_update" } end,
    restart = function() effects[#effects + 1] = { kind = "restart_to_update" } end,
  },
  running = sys.running_apps,
  quit = trial and function(pid)
    effects[#effects + 1] = { kind = "quit", pid = pid }
    return false
  end or sys.quit,
  media_key = function(key)
    -- NX_KEYTYPE_PLAY, NX_KEYTYPE_NEXT and NX_KEYTYPE_PREVIOUS
    local code = ({ play_pause = 16, next = 17, previous = 18 })[key]
    if not code then error("media_key cannot press " .. format("%q", tostring(key)), 0) end
    effects[#effects + 1] = { kind = "media_key", code = code }
  end,
  extensions = function() return clone_val(current_extensions) end,
  plist = { read = function(path) return sys.plist_read(expand(path)) end },
  config = setmetatable({}, {
    __index = function(_, key) return current_config[key] end,
    __newindex = function(_, key, value)
      if config_valid(key, value) then
        current_config[key] = value
        local kind = config_schema[key]
        local sent = (kind == "string_map" or kind == "actions") and next(value) == nil and json_object() or value
        effects[#effects + 1] = { kind = "config_set", key = key, value = sent }
      end
    end,
  }),
  url = {
    encode = function(text)
      return (text:gsub("[^%w%-_.~]", function(c) return ("%%%02X"):format(c:byte()) end))
    end,
  },
}
luacast = api

-- The tier of the best match of `query` in `name`, or at the start of a word of one of `phrases`.
-- A wrong-layout substring (34), one typo from a word start (30) and the letters in order (20) count only
-- when `loose` is true.
api.match = sys.match

-- How `query` matches a command: by its `title` and `phrases` as `match` does, or by one of `names`, what it is
-- called in another language. An app or a System Settings pane counts up to 49 by such a name and lists first, so
-- a command counts up to 48. Under 40 the query fits only in the wrong keyboard layout, as `dl` fits 이모지, and
-- a command counts 19, under every other match.
function api.match_names(query, title, names, phrases)
  local best = api.match(query, title, phrases)
  for _, name in ipairs(names or {}) do
    local score = api.match(query, name)
    if score then best = math.max(best or 0, score < 40 and 19 or math.min(score, 48)) end
  end
  return best
end

-- A file that cannot be read or parsed is an error, so `set` never writes over it.
local store = api.dir .. "/data/" .. name:gsub("%.lua$", "") .. ".json"
local store_cache, store_mtime, store_size = nil, nil, nil
local function stored()
  local mtime, size = sys.fs_mtime(store)
  if mtime == nil and size == 2 then store_cache, store_mtime, store_size = {}, nil, nil; return {} end
  if mtime ~= nil and store_cache and mtime == store_mtime and size == store_size then return store_cache end
  local file, message, code = io.open(store)
  if not file then
    -- 2 is ENOENT: no file yet is an empty store.
    if code == 2 then store_cache, store_mtime, store_size = {}, nil, nil; return {} end
    error(message, 0)
  end
  local text = assert(file:read("a"))
  file:close()
  local parsed = json_decode(text, false)
  store_cache, store_mtime, store_size = parsed, mtime, size
  return parsed
end
local function write_store(values)
  if trial then effects[#effects + 1] = { kind = "store", values = values } end
  if next(values) == nil then json_object(values) end
  local encoded = api.json.encode(values)
  api.fs.mkdir(api.dir .. "/data")
  api.fs.write(store, encoded)
  local mtime, size = sys.fs_mtime(store)
  store_cache, store_mtime, store_size = values, mtime, size
end
api.store = {
  get = function(key) return clone_val(stored()[key]) end,
  set = function(key, value)
    local values = clone_val(stored())
    values[key] = clone_val(value)
    write_store(values)
  end,
  update = function(key, fn)
    local values = clone_val(stored())
    local updated = fn(values[key])
    values[key] = clone_val(updated)
    write_store(values)
    return updated
  end,
}

function api.confirm(message)
  if trial then
    effects[#effects + 1] = { kind = "confirm", message = message }
    return false
  end
  -- Tests answer through the environment instead of a dialog.
  if os.getenv("LUACAST_CONTROL") then return os.getenv("LUACAST_CONFIRM") == "yes" end
  local script = { "-e", "on run argv", "-e", "display dialog (item 1 of argv)", "-e", "end run", message }
  return select(2, api.exec("/usr/bin/osascript", script)) == 0
end

-- Opens a path or a URL as Finder would (`how`: "reveal" or "edit"). LUACAST_OPEN stands in during tests.
function api.open(target, how)
  if target:find("^luacast://") then
    effects[#effects + 1] = { kind = "link", url = target }
    return
  end
  local flag = ({ reveal = "-R", edit = "-t" })[how]
  if how and not flag then error("open cannot " .. string.format("%q", how), 0) end
  if trial then
    effects[#effects + 1] = { kind = "open", target = target, how = how }
    return
  end
  if select(2, api.exec(os.getenv("LUACAST_OPEN") or "/usr/bin/open", flag and { flag, target } or { target })) ~= 0 then
    error("could not open " .. target, 0)
  end
end

-- A row's `id` when it can name the row for learned picks: a non-empty string, or a number.
local function row_id(row)
  local id = row.id
  if type(id) == "number" or type(id) == "string" and id ~= "" then return tostring(id) end
end

-- The `n` rows the list would put first, keeping equal scores in their incoming order. With `picks`
-- (a search's `context.picks`) a row ranks by its score plus its learned boost, as the list will.
function api.best(rows, n, picks)
  local total = #rows
  if n <= 0 or total == 0 then return {} end
  -- `context.picks` is empty on most searches, and then no row pays for a lookup.
  if picks and next(picks) == nil then picks = nil end
  -- Keep a size-n min-heap of the worst kept item at index 1 so non-qualifying items reject in O(1).
  if n < total then
    local hs, ha, hr = {}, {}, {}
    local function worse(s1, a1, s2, a2) return s1 < s2 or (s1 == s2 and a1 > a2) end
    local function sift_up(i)
      while i > 1 do
        local p = i // 2
        if not worse(hs[i], ha[i], hs[p], ha[p]) then break end
        hs[i], hs[p], ha[i], ha[p], hr[i], hr[p] = hs[p], hs[i], ha[p], ha[i], hr[p], hr[i]
        i = p
      end
    end
    local function sift_down(i, len)
      while true do
        local l, r, best_i = i * 2, i * 2 + 1, i
        if l <= len and worse(hs[l], ha[l], hs[best_i], ha[best_i]) then best_i = l end
        if r <= len and worse(hs[r], ha[r], hs[best_i], ha[best_i]) then best_i = r end
        if best_i == i then break end
        hs[i], hs[best_i], ha[i], ha[best_i], hr[i], hr[best_i] = hs[best_i], hs[i], ha[best_i], ha[i], hr[best_i], hr[i]
        i = best_i
      end
    end
    for at = 1, n do
      local r = rows[at]
      local s = r.score or 50
      if picks and r.learn ~= false then s = s + (picks[row_id(r) or tostring(r.title)] or 0) end
      hs[at], ha[at], hr[at] = s, at, r
      sift_up(at)
    end
    local min_s, max_a = hs[1], ha[1]
    for at = n + 1, total do
      local r = rows[at]
      local s = r.score or 50
      if picks and r.learn ~= false then s = s + (picks[row_id(r) or tostring(r.title)] or 0) end
      if s > min_s or (s == min_s and at < max_a) then
        hs[1], ha[1], hr[1] = s, at, r
        sift_down(1, n)
        min_s, max_a = hs[1], ha[1]
      end
    end
    local best = {}
    for i = n, 1, -1 do
      best[i] = hr[1]
      hs[1], ha[1], hr[1] = hs[i], ha[i], hr[i]
      sift_down(1, i - 1)
    end
    return best
  end
  local ranked, best = {}, {}
  for at, row in ipairs(rows) do
    local s = row.score or 50
    if picks and row.learn ~= false then s = s + (picks[row_id(row) or tostring(row.title)] or 0) end
    ranked[at] = { row = row, at = at, score = s }
  end
  sort(ranked, function(a, b) return a.score > b.score or (a.score == b.score and a.at < b.at) end)
  for at = 1, total do best[at] = ranked[at].row end
  return best
end

local dir = entry:match("^(.*)/")
package.path = dir .. "/?.lua;" .. dir .. "/?/init.lua;" .. package.path
-- The author's function that the current request calls; nil while the file loads.
local called

-- A file as its author knows it: from the extension's folder.
local function in_folder(path) return sub(path, 1, #dir + 1) == dir .. "/" and sub(path, #dir + 2) or path end

-- "file:line: " of what `called` returned. A table does not know the line it was made on, so this is
-- the only line that sets `field`, or else the one `called` starts on.
local function place(field)
  local info = called and debug.getinfo(called, "S")
  local path, line = entry, nil
  if info and byte(info.source) == 64 then path, line = sub(info.source, 2), info.linedefined end
  local file, at, found = field and io.open(path), 0, {}
  if file then
    local sets = "%f[%w_]" .. field:gsub("%W", "%%%0") .. "%s*=[^=]"
    for text in file:lines() do
      at = at + 1
      if find(text .. " ", sets) then found[#found + 1] = at end
    end
    file:close()
  end
  line = #found == 1 and found[1] or line
  return in_folder(path) .. (line and ":" .. line or "") .. ": "
end

-- The `xpcall` handler of the author's code. The message starts with the author's line when it was
-- raised in luacast's code, and a traceback without luacast's own frames follows it.
local Blame = {}
local function blame(message) error(setmetatable({ message }, Blame)) end
local function explain(err)
  if getmetatable(err) == Blame then return err[1] end
  -- A syntax error names the entry file, which has no frame yet.
  local names = { [debug.getinfo(load("", "@" .. entry), "S").short_src] = in_folder(entry) }
  local author, ours, level = nil, false, 2
  local info = debug.getinfo(level, "Sl")
  -- Finding a level walks the stack, which endless recursion makes 200,000 deep. JSON nests to MAX_DEPTH.
  while info and level < MAX_DEPTH + 50 do
    if byte(info.source) == 64 then
      names[info.short_src] = in_folder(sub(info.source, 2))
      author = author or names[info.short_src] .. ":" .. info.currentline .. ": "
    elseif info.short_src == "api.lua" and not author then
      ours = true
    end
    level = level + 1
    info = debug.getinfo(level, "Sl")
  end
  local function shorten(text)
    for long, short in pairs(names) do
      text = text:gsub(long:gsub("%W", "%%%0"), (short:gsub("%%", "%%%%")))
    end
    return text
  end
  local message, frames = shorten(tostring(err)):gsub("^api%.lua:%d+: ", ""), {}
  if ours and not find(message, "^[^\n:]+%.lua:%d+: ") then message = (author or place()) .. message end
  for frame in shorten(debug.traceback("", 2)):gmatch("\n(\t[^\n]+)") do
    if not find(frame, "^\tapi%.lua:") and not find(frame, "^\t%[C%]:") then frames[#frames + 1] = frame end
  end
  return frames[1] and message .. "\nstack traceback:\n" .. concat(frames, "\n") or message
end

-- Adds a line to `found` for each field of `value` that `class` in types/luacast.lua does not list.
local function find_unknown(found, value, class, what)
  for key in pairs(value) do
    if type(key) == "string" and not fields[class][key] and not found[key] then
      local best, near = 0, nil
      for known in pairs(fields[class]) do
        local score = api.match(key, known, nil, true) or 0
        if score > best then best, near = score, known end
      end
      found[key] = true
      -- 30 is one typo.
      local hint = best >= 30 and ", did you mean `" .. near .. "`?" or ""
      found[#found + 1] = place(key) .. what .. " an unknown field `" .. key .. "`" .. hint
    end
  end
  return found
end
local function no_title(item, class, what)
  if type(item) ~= "table" then blame(place() .. what .. " is a " .. type(item) .. ", not a table") end
  local found = find_unknown({}, item, class, what .. " has no `title`, but")
  blame(found[1] and concat(found, "\n") or place() .. what .. " has no `title`")
end

local unknown = {}
local ok_load, module = xpcall(function()
  local m = dofile(entry)
  if type(m) == "table" then find_unknown(unknown, m, "LuacastExtension", "the returned table has") end
  if type(m) ~= "table" or not (m.search or m.query) then
    table.insert(unknown, 1, place() .. "the returned table has neither `search` nor `query`")
    blame(concat(unknown, "\n"))
  end
  if type(m.view) == "table" then
    if m.view.title == nil then no_title(m.view, "LuacastView", "`view`") end
    find_unknown(unknown, m.view, "LuacastView", "`view` has")
  end
  return m
end, explain)
if not ok_load then return reply({ ok = false, error = tostring(module), effects = effects }) end

-- A folder extension's `icon.svg` is the icon of its rows that name none.
local default_icon = entry:match("/init%.lua$") and api.fs.stat(dir .. "/icon.svg") and dir .. "/icon.svg" or nil
-- Keeping the last 8 searches runnable lets a background `run` search leave the foreground rows alive.
local callbacks, buckets, next_id = {}, {}, 0
-- Only the first rows of each load are searched for unknown fields, so a long list stays fast.
local rows_checked = false

local function make_action(item, title)
  local url, text = item.url, item.copy or title
  return item.run or url and function() api.open(url) end or function() api.clipboard.write(text) end
end

local function search(query, ctx, found)
  if found == nil then
    if type(module.debounce) == "number" and module.debounce > 0 then
      if not api.sleep(module.debounce) then return {} end
    end
    found = module.search(query, ctx)
    if found ~= nil and (type(found) ~= "table" or found[1] == nil and next(found) ~= nil) then
      local what = type(found) ~= "table" and "a " .. type(found) or found.title and "one row" or "a table without a first row"
      blame(place() .. "`search` returned " .. what .. ", not a list of rows")
    end
  end
  -- The bucket is kept before it fills, so a search stopped halfway leaves no callback behind.
  local bucket, rows = {}, {}
  buckets[#buckets + 1] = bucket
  -- The oldest goes only once its callbacks are gone, so a search stopped here forgets none.
  while #buckets > 8 do
    for _, id in ipairs(buckets[1]) do callbacks[id] = nil end
    table.remove(buckets, 1)
  end
  for at, item in ipairs(type(found) == "table" and found or {}) do
    if type(item) ~= "table" or item.title == nil then no_title(item, "LuacastRow", "row " .. at) end
    if item.score and type(item.score) ~= "number" then
      blame(place("score") .. "the `score` of row " .. at .. " is a " .. type(item.score) .. ", not a number")
    end
    local title, actions, action_meta, fns = item.title .. "", {}, {}, {}
    fns[0] = make_action(item, title)
    for n, extra in ipairs(item.actions or {}) do
      if type(extra) ~= "table" or extra.title == nil then
        no_title(extra, "LuacastAction", "action " .. n .. " of row " .. at)
      end
      actions[n], fns[n] = extra.title .. "", make_action(extra, extra.title)
      action_meta[n] = {
        keep_open = extra.keep_open == true,
        key = type(extra.key) == "string" and extra.key or nil,
        confirm = type(extra.confirm) == "string" and extra.confirm or nil,
      }
    end
    next_id = next_id + 1
    callbacks[next_id], bucket[at] = fns, next_id
    local icon = type(item.icon) == "string" and item.icon or default_icon
    local subtitle = (item.subtitle == nil or item.subtitle == JSON_NULL) and "" or (item.subtitle .. "")
    rows[at] = {
      source = name,
      id = next_id,
      title = title,
      key = row_id(item),
      subtitle = subtitle,
      icon = icon and (icon:sub(1, 1) == "/" and icon or dir .. "/" .. icon),
      actions = actions,
      primary = type(item.primary) == "string" and item.primary or nil,
      section = type(item.section) == "string" and item.section or nil,
      shortcut = type(item.shortcut) == "string" and item.shortcut or nil,
      button = type(item.button) == "string" and item.button or nil,
      glyph = type(item.glyph) == "string" and item.glyph or nil,
      detail = type(item.detail) == "table" and {
        image = type(item.detail.image) == "string" and item.detail.image or nil,
        text = type(item.detail.text) == "string" and item.detail.text or nil,
        metadata = item.detail.metadata,
      } or nil,
      keep_open = item.keep_open == true,
      confirm = type(item.confirm) == "string" and item.confirm or nil,
      no_learn = item.learn == false,
      keyword = ctx and ctx.trigger ~= nil or nil,
      action_meta = action_meta,
      score = item.score or 50,
    }
  end
  if called and rows[1] and not rows_checked then
    rows_checked = true
    local odd = {}
    for at, item in ipairs(found) do
      find_unknown(odd, item, "LuacastRow", "row " .. at .. " has")
      for n, extra in ipairs(item.actions or {}) do
        find_unknown(odd, extra, "LuacastAction", "action " .. n .. " of row " .. at .. " has")
      end
    end
    if odd[1] then effects[#effects + 1] = { kind = "warning", message = concat(odd, "\n") } end
  end
  return rows
end

-- The row that opens the view, listed when the root search matches the view's title or one of its `names`.
local view = type(module.view) == "table" and module.view or nil
local function opens_view(action) return type(action) == "table" and action.open == name end
local function commands(query)
  local score = view and query ~= "" and api.match_names(query, view.title, view.names)
  if not score then return {} end
  local open = { title = view.title, primary = "Open Command", score = score, keep_open = true, run = function()
    effects[#effects + 1] = { kind = "open_view", source = name }
  end }
  local keys = {}
  for key, action in pairs(type(current_config.hotkeys) == "table" and current_config.hotkeys or {}) do
    if opens_view(action) then keys[#keys + 1] = key end
  end
  table.sort(keys)
  open.actions = { { title = keys[1] and "Change Shortcut…" or "Set Shortcut…", keep_open = true, run = function()
    effects[#effects + 1] = { kind = "record_hotkey", source = name }
  end } }
  if keys[1] then
    open.actions[2] = { title = "Remove Shortcut", keep_open = true, run = function()
      local rest = {}
      for key, action in pairs(current_config.hotkeys) do
        if not opens_view(action) then rest[key] = action end
      end
      api.config.hotkeys = rest
      api.ui.refresh()
    end }
  end
  open.shortcut = keys[1]
  return search(query, nil, { open })
end

local ops = {
  search = function(req)
    local ctx = {
      keyword = req.keyword, trigger = req.trigger, picks = req.picks or {}, view = req.view == true, filter = req.filter,
    }
    return module.search and search(req.query, ctx) or {}
  end,
  commands = function(req) return commands(req.query) end,
  query = function(req) return module.query and module.query(req.query) or nil end,
  run = function(req)
    local cb = callbacks[req.id] and callbacks[req.id][req.extra]
    if cb then cb() end
    return cb ~= nil
  end,
  copied = function(req) return module.copied and module.copied(req.copy) or nil end,
  settings = function() return module.settings and module.settings() or nil end,
  unload = function() return module.unload and module.unload() or nil end,
  loaded = function()
    local found, icons = module.loaded(), {}
    for at, icon in ipairs(type(found) == "table" and found.icons or {}) do
      icons[at] = icon:sub(1, 1) == "/" and icon or dir .. "/" .. icon
    end
    return { icons = icons }
  end,
}

local keywords, seen_kw = {}, {}
local function add_kw(k)
  if type(k) == "string" and k ~= "" and not seen_kw[k] then
    seen_kw[k] = true
    keywords[#keywords + 1] = k
  end
end
add_kw(module.keyword)
if type(module.keywords) == "table" then
  for _, k in ipairs(module.keywords) do add_kw(k) end
end

local declared = {
  warning = unknown[1] and concat(unknown, "\n"),
  keywords = keywords,
  keyword_only = module.keyword_only == true,
  query = module.query ~= nil,
  empty = module.empty == true,
  copied = module.copied ~= nil,
  settings = module.settings ~= nil,
  unload = module.unload ~= nil,
  loaded = module.loaded ~= nil,
  view = view and {
    title = view.title .. "",
    placeholder = type(view.placeholder) == "string" and view.placeholder or view.title .. "…",
    icon = default_icon,
    layout = (view.layout == "detail" or view.layout == "grid") and view.layout or "list",
    -- Past 12, a cell is too small for its glyph.
    columns = view.layout ~= "grid" and 1
      or math_type(view.columns) == "integer" and math.max(1, math.min(view.columns, 12)) or 8,
    filters = type(view.filters) == "table" and view.filters or {},
  } or nil,
}
return reply({ ok = true, value = declared, effects = effects }), function(request)
  local req = json_decode(request, false)
  if req.config ~= nil then current_config = req.config end
  if req.extensions ~= nil then current_extensions = req.extensions end
  current_update = req.update
  effects, call_timeout = {}, req.op == "run" and 30 or 5
  called = type(module[req.op]) == "function" and module[req.op] or nil
  local ok, result = xpcall(function() return ops[req.op] and ops[req.op](req) end, explain)
  return reply(ok and { ok = true, value = result, effects = effects } or { ok = false, error = tostring(result), effects = effects })
end
