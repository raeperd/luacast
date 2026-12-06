-- The `luacast` API and one-way JSON-lines worker runtime. Runs inside a standalone Lua 5.4
-- process spawned by extensions.rs: Rust sends requests on stdin; Lua replies with JSON + effects.

local proto_in, proto_out = io.stdin, io.stdout
local devnull = io.open("/dev/null", "r")
if devnull then
  io.input(devnull)
  io.stdin = devnull
end
io.output(io.stderr)
io.stdout = io.stderr
local sys = _sys
_sys = nil
function print(...)
  local parts = {}
  for i = 1, select("#", ...) do
    parts[i] = tostring(select(i, ...))
  end
  io.stderr:write(table.concat(parts, "\t"), "\n")
end

local byte, sub, find = string.byte, string.sub, string.find
local MAX_DEPTH = 128
local JSON_NULL = setmetatable({}, {
  __newindex = function()
    error("luacast.json.null is read-only", 0)
  end,
  __tostring = function()
    return "null"
  end,
  __metatable = false,
})
local JSON_OBJECTS = setmetatable({}, { __mode = "k" })

local ESC = { ['"'] = '\\"', ["\\"] = "\\\\", ["\b"] = "\\b", ["\f"] = "\\f", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
for b = 0, 31 do
  local c = string.char(b)
  if not ESC[c] then
    ESC[c] = string.format("\\u%04x", b)
  end
end

local INDENTS = setmetatable({}, {
  __index = function(t, depth)
    local s = "\n" .. string.rep("  ", depth)
    t[depth] = s
    return s
  end,
})

local function sanitize_utf8(s)
  local out, n, i, len = {}, 0, 1, #s
  while i <= len do
    local ok, err = utf8.len(s, i)
    if ok then
      n = n + 1
      out[n] = sub(s, i)
      break
    end
    if err > i then
      n = n + 1
      out[n] = sub(s, i, err - 1)
    end
    n = n + 1
    out[n] = "\239\191\189"
    i = err + 1
  end
  return table.concat(out, "", 1, n)
end

local function encode_str_into(s, buf, n)
  local escaped = s:gsub('[%z\1-\31\\"]', ESC)
  buf[n + 1] = '"'
  buf[n + 2] = escaped
  buf[n + 3] = '"'
  return n + 3
end

local function encode_val(v, pretty, depth, buf, n, visiting)
  local t = type(v)
  if v == nil or v == JSON_NULL then
    buf[n + 1] = "null"
    return n + 1
  elseif t == "boolean" then
    buf[n + 1] = v and "true" or "false"
    return n + 1
  elseif t == "number" then
    if v ~= v or v == math.huge or v == -math.huge then
      error("cannot encode non-finite number as JSON", 0)
    end
    if math.type(v) == "integer" then
      buf[n + 1] = string.format("%d", v)
    else
      local s = tostring(v)
      if tonumber(s) ~= v then
        s = string.format("%.17g", v)
      end
      if find(s, ",", 1, true) then
        s = (s:gsub(",", "."))
      end
      buf[n + 1] = s
    end
    return n + 1
  elseif t == "string" then
    return encode_str_into(v, buf, n)
  elseif t ~= "table" then
    error("cannot encode " .. t .. " as JSON", 0)
  end
  if visiting[v] then
    error("cannot encode cyclic table as JSON", 0)
  end
  if depth >= MAX_DEPTH then
    error("JSON nesting depth exceeded", 0)
  end
  local count, max_i, all_int, all_str, keys = 0, 0, true, true, nil
  for k in pairs(v) do
    count = count + 1
    if type(k) == "string" then
      all_int = false
      if all_str then
        if not keys then keys = {} end
        keys[count] = k
      end
    elseif math.type(k) == "integer" and k >= 1 then
      if k > max_i then max_i = k end
      all_str = false
    else
      all_int, all_str = false, false
    end
  end
  if count == 0 then
    buf[n + 1] = JSON_OBJECTS[v] and "{}" or "[]"
    return n + 1
  end
  visiting[v] = true
  local pad = pretty and INDENTS[depth + 1] or ""
  local close = pretty and INDENTS[depth] or ""
  local sep = pretty and ("," .. pad) or ","
  if all_int and max_i == count then
    n = n + 1
    buf[n] = pretty and ("[" .. pad) or "["
    for i = 1, count do
      if i > 1 then
        n = n + 1
        buf[n] = sep
      end
      n = encode_val(v[i], pretty, depth + 1, buf, n, visiting)
    end
    n = n + 1
    buf[n] = pretty and (close .. "]") or "]"
    visiting[v] = nil
    return n
  elseif all_str then
    if pretty then
      table.sort(keys)
    end
    local colon = pretty and ": " or ":"
    n = n + 1
    buf[n] = pretty and ("{" .. pad) or "{"
    for i = 1, count do
      if i > 1 then
        n = n + 1
        buf[n] = sep
      end
      local k = keys[i]
      n = encode_str_into(k, buf, n)
      n = n + 1
      buf[n] = colon
      n = encode_val(v[k], pretty, depth + 1, buf, n, visiting)
    end
    n = n + 1
    buf[n] = pretty and (close .. "}") or "}"
    visiting[v] = nil
    return n
  end
  visiting[v] = nil
  error("cannot encode table with mixed or sparse keys as JSON", 0)
end

local function json_encode(v, pretty)
  local buf = {}
  local n = encode_val(v, pretty, 0, buf, 0, {})
  local out = table.concat(buf, "", 1, n)
  if not utf8.len(out) then
    out = sanitize_utf8(out)
  end
  return out
end

local UNESC_BYTE = { [34] = '"', [92] = "\\", [47] = "/", [98] = "\b", [102] = "\f", [110] = "\n", [114] = "\r", [116] = "\t" }

local function skip_ws(s, i)
  local b = byte(s, i)
  while b == 32 or b == 9 or b == 10 or b == 13 do
    i = i + 1
    b = byte(s, i)
  end
  return i
end

local function parse_str(s, i)
  i = i + 1
  local j = find(s, '[%z\1-\31\\"]', i)
  if not j then
    error("unterminated JSON string", 0)
  end
  if byte(s, j) == 34 then
    return sub(s, i, j - 1), j + 1
  end
  local out, n = {}, 0
  while true do
    if j > i then
      n = n + 1
      out[n] = sub(s, i, j - 1)
    end
    local b = byte(s, j)
    if b == 34 then
      return table.concat(out, "", 1, n), j + 1
    elseif b == 92 then
      local eb = byte(s, j + 1)
      local un = UNESC_BYTE[eb]
      if un then
        n = n + 1
        out[n] = un
        i = j + 2
      elseif eb == 117 then
        if not find(s, "^%x%x%x%x", j + 2) then
          error("invalid unicode escape", 0)
        end
        local cp = tonumber(sub(s, j + 2, j + 5), 16)
        i = j + 6
        if cp >= 0xD800 and cp <= 0xDBFF then
          if byte(s, i) ~= 92 or byte(s, i + 1) ~= 117 or not find(s, "^%x%x%x%x", i + 2) then
            error("unpaired high surrogate in JSON string", 0)
          end
          local lo = tonumber(sub(s, i + 2, i + 5), 16)
          if lo < 0xDC00 or lo > 0xDFFF then
            error("unpaired high surrogate in JSON string", 0)
          end
          cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00)
          i = i + 6
        elseif cp >= 0xDC00 and cp <= 0xDFFF then
          error("unpaired low surrogate in JSON string", 0)
        end
        n = n + 1
        out[n] = utf8.char(cp)
      else
        error("invalid escape \\" .. (eb and string.char(eb) or ""), 0)
      end
    else
      error("unescaped control character in JSON string", 0)
    end
    j = find(s, '[%z\1-\31\\"]', i)
    if not j then
      error("unterminated JSON string", 0)
    end
  end
end

local function parse_num(s, i)
  local start = i
  local b = byte(s, i)
  if b == 45 then
    i = i + 1
    b = byte(s, i)
  end
  if b == 48 then
    i = i + 1
    b = byte(s, i)
  elseif b and b >= 49 and b <= 57 then
    i = i + 1
    b = byte(s, i)
    while b and b >= 48 and b <= 57 do
      i = i + 1
      b = byte(s, i)
    end
  else
    error("invalid JSON at byte " .. start, 0)
  end
  if b == 46 then
    i = i + 1
    b = byte(s, i)
    if not (b and b >= 48 and b <= 57) then
      error("invalid JSON number at byte " .. start, 0)
    end
    i = i + 1
    b = byte(s, i)
    while b and b >= 48 and b <= 57 do
      i = i + 1
      b = byte(s, i)
    end
  end
  if b == 101 or b == 69 then
    i = i + 1
    b = byte(s, i)
    if b == 43 or b == 45 then
      i = i + 1
      b = byte(s, i)
    end
    if not (b and b >= 48 and b <= 57) then
      error("invalid JSON number at byte " .. start, 0)
    end
    i = i + 1
    b = byte(s, i)
    while b and b >= 48 and b <= 57 do
      i = i + 1
      b = byte(s, i)
    end
  end
  local raw = sub(s, start, i - 1)
  local num = tonumber(raw)
  if not num and find(raw, ".", 1, true) then
    num = tonumber((raw:gsub("%.", ",")))
  end
  if not num or num == math.huge or num == -math.huge then
    error("JSON number out of range at byte " .. start, 0)
  end
  return num, i
end

local parse_val
function parse_val(s, i, keep_null, depth)
  i = skip_ws(s, i)
  local b = byte(s, i)
  if b == 34 then
    return parse_str(s, i)
  elseif b == 123 then
    if depth >= MAX_DEPTH then
      error("JSON nesting depth exceeded", 0)
    end
    i = skip_ws(s, i + 1)
    local obj = {}
    if byte(s, i) == 125 then
      JSON_OBJECTS[obj] = true
      return obj, i + 1
    end
    while true do
      if byte(s, i) ~= 34 then error("expected string key", 0) end
      local k
      k, i = parse_str(s, i)
      i = skip_ws(s, i)
      if byte(s, i) ~= 58 then error("expected ':'", 0) end
      local v
      v, i = parse_val(s, i + 1, keep_null, depth + 1)
      obj[k] = v
      i = skip_ws(s, i)
      local sep = byte(s, i)
      if sep == 125 then
        return obj, i + 1
      elseif sep ~= 44 then
        error("expected ',' or '}'", 0)
      end
      i = skip_ws(s, i + 1)
    end
  elseif b == 91 then
    if depth >= MAX_DEPTH then
      error("JSON nesting depth exceeded", 0)
    end
    i = skip_ws(s, i + 1)
    local arr = {}
    if byte(s, i) == 93 then
      return arr, i + 1
    end
    local n = 0
    while true do
      local v
      v, i = parse_val(s, i, keep_null, depth + 1)
      n = n + 1
      arr[n] = v
      i = skip_ws(s, i)
      local sep = byte(s, i)
      if sep == 93 then
        return arr, i + 1
      elseif sep ~= 44 then
        error("expected ',' or ']'", 0)
      end
      i = i + 1
    end
  elseif b == 116 and sub(s, i, i + 3) == "true" then
    return true, i + 4
  elseif b == 102 and sub(s, i, i + 4) == "false" then
    return false, i + 5
  elseif b == 110 and sub(s, i, i + 3) == "null" then
    return keep_null and JSON_NULL or nil, i + 4
  else
    return parse_num(s, i)
  end
end

local function json_decode(s, keep_null)
  if type(s) ~= "string" then
    error("expected JSON string", 0)
  end
  if not utf8.len(s) then
    error("invalid UTF-8 in JSON", 0)
  end
  local value, i = parse_val(s, 1, keep_null, 0)
  i = skip_ws(s, i)
  if i <= #s then
    error("trailing JSON at byte " .. i, 0)
  end
  return value
end

local function send(msg)
  local ok, encoded = pcall(json_encode, msg, false)
  if not ok then
    local err = tostring(encoded)
    if not utf8.len(err) then
      err = sanitize_utf8(err)
    end
    encoded = '{"ok":false,"error":"' .. err:gsub('[%z\1-\31\\"]', ESC) .. '","effects":[]}'
  end
  proto_out:write(encoded, "\n")
  proto_out:flush()
end

local init = json_decode(assert(proto_in:read("l")), false)
local name, entry = init.name, init.entry
local current_config, config_schema, effects, call_timeout = init.config or {}, init.schema, {}, 5
local home = os.getenv("HOME")

local function sh_quote(s)
  return "'" .. tostring(s):gsub("'", "'\\''") .. "'"
end

local function exec(prog, args)
  local parts = { sh_quote(prog) }
  for _, a in ipairs(args or {}) do
    parts[#parts + 1] = sh_quote(a)
  end
  local errfile = os.tmpname()
  local pipe, open_err = io.popen(table.concat(parts, " ") .. " </dev/null 2>" .. sh_quote(errfile), "r")
  if not pipe then
    os.remove(errfile)
    error(open_err, 0)
  end
  local out = pipe:read("a") or ""
  local _, why, code = pipe:close()
  local ef = io.open(errfile, "r")
  local err = ef and ef:read("a") or ""
  if ef then ef:close() end
  os.remove(errfile)
  return out, why == "exit" and code or nil, err
end

local function expand(path)
  if path == "~" then
    return home
  end
  return path:sub(1, 2) == "~/" and home .. path:sub(2) or path
end

-- macOS stores Hangul file names decomposed (NFD); the search text is composed (NFC).
local function nfc(text)
  if not text:find("\225") then
    return text
  end
  local out = {}
  for _, cp in utf8.codes(text) do
    local prev = out[#out]
    if prev and prev >= 0x1100 and prev <= 0x1112 and cp >= 0x1161 and cp <= 0x1175 then
      out[#out] = 0xAC00 + (prev - 0x1100) * 588 + (cp - 0x1161) * 28
    elseif prev and prev >= 0xAC00 and prev <= 0xD7A3 and (prev - 0xAC00) % 28 == 0 and cp >= 0x11A8 and cp <= 0x11C2 then
      out[#out] = prev + (cp - 0x11A7)
    else
      out[#out + 1] = cp
    end
  end
  return utf8.char(table.unpack(out))
end

local function is_str_array(v)
  if type(v) ~= "table" or v == JSON_NULL then return false end
  local n, max_i = 0, 0
  for k, val in pairs(v) do
    if math.type(k) ~= "integer" or k < 1 or type(val) ~= "string" then return false end
    if k > max_i then max_i = k end
    n = n + 1
  end
  return max_i == n
end

local function config_valid(field, v)
  local kind = config_schema[field]
  if kind == nil then
    return pcall(json_encode, v, false)
  elseif type(kind) == "table" then
    for _, option in ipairs(kind.one_of) do
      if v == option then return true end
    end
    return false
  elseif kind == "uint" then
    return math.type(v) == "integer" and v >= 0
  elseif kind == "strings" then
    return is_str_array(v)
  elseif kind == "string" or kind == "boolean" then
    return type(v) == kind
  elseif type(v) ~= "table" or v == JSON_NULL then
    return false
  end
  for k, val in pairs(v) do
    local run = kind == "actions" and type(val) == "table" and val ~= JSON_NULL and type(val.run) == "string"
    if type(k) ~= "string" or not (type(val) == "string" or run) then return false end
  end
  return true
end

local function fs_list_raw(path)
  if sys then
    return sys.fs_list(path)
  end
  local out, status = exec("/bin/ls", { "-A1", "--", path })
  local names = {}
  if status == 0 then
    for line in out:gmatch("[^\n]+") do
      names[#names + 1] = line
    end
  end
  return names
end

local function fs_stat_raw(path)
  if sys then
    return sys.fs_stat(path)
  end
  local real, rcode = exec("/bin/realpath", { path })
  if rcode ~= 0 then return nil end
  local out, scode = exec("/usr/bin/stat", { "-L", "-f", "%Fm %Fc", "--", path })
  if scode ~= 0 then return nil end
  local m, a = out:match("^(%S+)%s+(%S+)")
  return real:gsub("\n$", ""), tonumber(m), tonumber(a)
end

local api = {
  dir = init.dir,
  exec = exec,
  sleep = function(ms)
    if ms > 0 then
      if sys then
        sys.sleep(ms)
      else
        exec("/bin/sleep", { string.format("%.3f", ms / 1000) })
      end
    end
    return true
  end,
  http = {
    get = function(url)
      local out, status, err = exec("/usr/bin/curl", {
        "-sS", "-L", "--max-time", tostring(call_timeout), "-w", "\n%{http_code}", "--", url,
      })
      if status ~= 0 then
        error(err ~= "" and err or ("curl exited with status " .. tostring(status)), 0)
      end
      local body, code = out:match("^(.*)\n(%d%d%d)$")
      if not code then
        error("invalid http response", 0)
      end
      return body, tonumber(code)
    end,
  },
  json = {
    null = JSON_NULL,
    object = function(t)
      t = t or {}
      JSON_OBJECTS[t] = true
      return t
    end,
    decode = function(s)
      return json_decode(s, true)
    end,
    encode = function(v)
      return json_encode(v, true)
    end,
  },
  clipboard = {
    write = function(t, k)
      if type(t) ~= "string" then
        error("clipboard.write expects a string", 0)
      end
      if k ~= nil and type(k) ~= "string" then
        error("clipboard.write media must be a string", 0)
      end
      effects[#effects + 1] = { kind = "clipboard", text = t, media = k, paste = false }
    end,
  },
  paste = function(t, k)
    if type(t) ~= "string" then
      error("paste expects a string", 0)
    end
    if k ~= nil and type(k) ~= "string" then
      error("paste media must be a string", 0)
    end
    effects[#effects + 1] = { kind = "clipboard", text = t, media = k, paste = true }
  end,
  fs = {
    expand = expand,
    stat = function(path)
      local real, modified, added = fs_stat_raw(expand(path))
      if real then
        return { real = real, modified = modified, added = added }
      end
      return nil
    end,
    list = function(dir, order)
      if order and order ~= "newest" then
        error("fs.list cannot order by " .. string.format("%q", order), 0)
      end
      local path = expand(dir)
      local names = fs_list_raw(path)
      for at, file in ipairs(names) do
        names[at] = nfc(file)
      end
      table.sort(names)
      if order == "newest" then
        local times, at = {}, {}
        for i, file in ipairs(names) do
          local real, modified = fs_stat_raw(path .. "/" .. file)
          times[file], at[file] = real and modified or -math.huge, i
        end
        table.sort(names, function(a, b)
          if times[a] ~= times[b] then
            return times[a] > times[b]
          end
          return at[a] < at[b]
        end)
      end
      return names
    end,
  },
  plist = {
    read = function(path)
      return sys.plist_read(expand(path))
    end,
  },
  config = setmetatable({}, {
    __index = function(_, key)
      return current_config[key]
    end,
    __newindex = function(_, key, value)
      if config_valid(key, value) then
        current_config[key] = value
        local sent = value
        local kind = config_schema[key]
        if (kind == "string_map" or kind == "actions") and next(value) == nil then
          sent = {}
          JSON_OBJECTS[sent] = true
        end
        effects[#effects + 1] = { kind = "config_set", key = key, value = sent }
      end
    end,
  }),
}
luacast = api

local INITIALS = {
  "ㄱ", "ㄲ", "ㄴ", "ㄷ", "ㄸ", "ㄹ", "ㅁ", "ㅂ", "ㅃ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅉ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
}

local function is_alnum(cp)
  return (cp >= 0x30 and cp <= 0x39)
    or (cp >= 0x41 and cp <= 0x5A)
    or (cp >= 0x61 and cp <= 0x7A)
    or (cp >= 0x80 and not (cp >= 0x2000 and cp <= 0x206F) and cp ~= 0x00A0)
end

local function score_spelling(needle, wanted, spelling)
  local lower = spelling:lower()
  if lower == needle then
    return 100
  end
  if lower:sub(1, #needle) == needle then
    return 80
  end
  -- A word starts after anything but a letter, a digit or an apostrophe, and at a change to upper case.
  local starts, initials, prev = {}, {}, 0x20
  for pos, cp in utf8.codes(spelling) do
    local prev_lower = prev >= 0x61 and prev <= 0x7A
    local curr_upper = cp >= 0x41 and cp <= 0x5A
    if (not is_alnum(prev) and prev ~= 0x27 and prev ~= 0x2019) or (prev_lower and curr_upper) then
      starts[#starts + 1] = pos
      if is_alnum(cp) then
        initials[#initials + 1] = utf8.char(cp):lower()
      end
    end
    prev = cp
  end
  -- The text may run on past the word it starts in: `aird` matches `Toggle AirDrop` at `Air`.
  for _, pos in ipairs(starts) do
    if lower:sub(pos, pos + #needle - 1) == needle then
      return 60
    end
  end
  if table.concat(initials):sub(1, #needle) == needle then
    return 50
  end
  if lower:find(needle, 1, true) then
    return 40
  end
  local k = 1
  for _, cp in utf8.codes(lower) do
    if cp == wanted[k] then
      k = k + 1
      if k > #wanted then
        return 20
      end
    end
  end
end

-- The tier of the best match of `query` in `name`, or at the start of a word of one of `phrases`.
-- The letters in order (20) count only when `loose` is true.
function api.match(query, name, phrases, loose)
  local needle = nfc(query):lower()
  local wanted = {}
  for _, cp in utf8.codes(needle) do
    wanted[#wanted + 1] = cp
  end
  local composed = nfc(name)
  local best = score_spelling(needle, wanted, composed)
  -- A Hangul name is also matched by its initial consonants (`카카오톡` -> `ㅋㅋㅇㅌ`).
  if composed:find("[\234-\237]") then
    local parts, changed = {}, false
    for _, cp in utf8.codes(composed) do
      if cp >= 0xAC00 and cp <= 0xD7A3 then
        parts[#parts + 1] = INITIALS[(cp - 0xAC00) // 588 + 1]
        changed = true
      else
        parts[#parts + 1] = utf8.char(cp)
      end
    end
    if changed then
      local s = score_spelling(needle, wanted, table.concat(parts))
      if s and (not best or s > best) then
        best = s
      end
    end
  end
  if (not best or best < 55) and phrases then
    for _, phrase in ipairs(phrases) do
      local lower = phrase:lower():match("^%s*(.*)")
      if lower:sub(1, #needle) == needle then
        best = 55
        break
      end
      for pos in lower:gmatch("%s+()") do
        if lower:sub(pos, pos + #needle - 1) == needle then
          best = 55
          break
        end
      end
      if best == 55 then
        break
      end
    end
  end
  if best and (best > 20 or loose == true) then
    return best
  end
  return nil
end

-- A file that cannot be read or parsed is an error, so `set` never writes over it.
local store = api.dir .. "/data/" .. name:gsub("%.lua$", "") .. ".json"
local function stored()
  local file, message, code = io.open(store)
  if not file then
    -- 2 is ENOENT: no file yet is an empty store.
    if code == 2 then
      return {}
    end
    error(message, 0)
  end
  local text = assert(file:read("a"))
  file:close()
  return json_decode(text, false)
end
api.store = {
  get = function(key)
    return stored()[key]
  end,
  set = function(key, value)
    local values = stored()
    values[key] = value
    if next(values) == nil then
      JSON_OBJECTS[values] = true
    end
    local file = io.open(store, "w")
    if not file then
      api.exec("/bin/mkdir", { "-p", api.dir .. "/data" })
      file = assert(io.open(store, "w"))
    end
    assert(file:write(api.json.encode(values)))
    file:close()
  end,
}

api.url = {
  encode = function(text)
    return (text:gsub("[^%w%-_.~]", function(byte)
      return ("%%%02X"):format(byte:byte())
    end))
  end,
}

function api.confirm(message)
  -- Tests answer through the environment instead of a dialog.
  if os.getenv("LUACAST_CONTROL") then
    return os.getenv("LUACAST_CONFIRM") == "yes"
  end
  local script = { "-e", "on run argv", "-e", "display dialog (item 1 of argv)", "-e", "end run", message }
  return select(2, api.exec("/usr/bin/osascript", script)) == 0
end

-- Opens a path or a URL as a double click in Finder would. `how` opens a path another way:
-- "reveal" selects it in a Finder window and "edit" opens it in the default text editor. A test
-- names another program in LUACAST_OPEN, which runs in place of `open` and writes its arguments down.
function api.open(target, how)
  if target:find("^luacast://") then
    effects[#effects + 1] = { kind = "link", url = target }
    return
  end
  local flag = ({ reveal = "-R", edit = "-t" })[how]
  if how and not flag then
    error("open cannot " .. string.format("%q", how), 0)
  end
  if select(2, api.exec(os.getenv("LUACAST_OPEN") or "/usr/bin/open", flag and { flag, target } or { target })) ~= 0 then
    error("could not open " .. target, 0)
  end
end

-- The `n` rows the list would put first, for an extension that lists only its best few. `rows` are
-- any tables with a `score`, so matches can be ranked before their rows are built. Equal scores
-- keep the order they came in, as they do in the list.
function api.best(rows, n)
  local ranked = {}
  for at, row in ipairs(rows) do
    ranked[at] = { row = row, at = at, score = row.score or 50 }
  end
  table.sort(ranked, function(a, b)
    if a.score ~= b.score then
      return a.score > b.score
    end
    return a.at < b.at
  end)
  local best = {}
  for at = 1, math.min(n, #ranked) do
    best[at] = ranked[at].row
  end
  return best
end

local dir = entry:match("^(.*)/")
package.path = dir .. "/?.lua;" .. dir .. "/?/init.lua;" .. package.path
local ok_load, module = pcall(function()
  local m = dofile(entry)
  if type(m) ~= "table" or not (m.search or m.query) then
    error("the returned table has neither `search` nor `query`", 0)
  end
  return m
end)
if not ok_load then
  send({ ok = false, error = tostring(module), effects = effects })
  return
end

-- A folder extension's `icon.svg` is the icon of its rows that name none.
local default_icon = entry:match("/init%.lua$") and api.fs.stat(dir .. "/icon.svg") and dir .. "/icon.svg" or nil

-- What Enter and the row actions do, keyed by opaque row id, keeping the last 8 searches runnable
-- so a background `run` search keeps the foreground launcher's rows alive.
local callbacks, buckets, next_id = {}, {}, 0

local function make_action(item, title)
  local url, text = item.url, item.copy or title
  return item.run
    or url and function() api.open(url) end
    or function() api.clipboard.write(text) end
end

-- The rows the extension lists for `query`, as the launcher takes them: a row that names no
-- score gets 50. `keyword` says the extension's keyword was typed, so `query` is the text after it.
local function search(query, keyword)
  local found = module.search(query, { keyword = keyword })
  local bucket, rows = {}, {}
  for at, item in ipairs(type(found) == "table" and found or {}) do
    local title, actions, fns = item.title .. "", {}, {}
    fns[0] = make_action(item, title)
    for n, extra in ipairs(item.actions or {}) do
      actions[n], fns[n] = extra.title .. "", make_action(extra, extra.title)
    end
    next_id = next_id + 1
    callbacks[next_id], bucket[at] = fns, next_id
    local icon = type(item.icon) == "string" and item.icon or default_icon
    local subtitle = (item.subtitle == nil or item.subtitle == JSON_NULL) and "" or (item.subtitle .. "")
    rows[at] = {
      source = name,
      id = next_id,
      title = title,
      subtitle = subtitle,
      icon = icon and (icon:sub(1, 1) == "/" and icon or dir .. "/" .. icon),
      actions = actions,
      score = item.score or 50,
    }
  end
  buckets[#buckets + 1] = bucket
  if #buckets > 8 then
    for _, id in ipairs(table.remove(buckets, 1)) do
      callbacks[id] = nil
    end
  end
  return rows
end

-- Calls action `extra` (0 = primary, 1.. = extra actions) of row `id`.
local function run(id, extra)
  local callback = callbacks[id] and callbacks[id][extra]
  if callback then
    callback()
  end
  return callback ~= nil and callback ~= false
end

local declared = {
  keyword = type(module.keyword) == "string" and module.keyword or nil,
  keyword_only = module.keyword_only == true,
  query = module.query ~= nil,
  empty = module.empty == true,
  copied = module.copied ~= nil,
  settings = module.settings ~= nil,
}
send({ ok = true, value = declared, effects = effects })

for line in proto_in:lines() do
  local req = json_decode(line, false)
  current_config, effects = req.config or {}, {}
  call_timeout = req.op == "run" and 30 or 5
  local ok, result = pcall(function()
    if req.op == "search" then
      return module.search and search(req.query, req.keyword) or {}
    elseif req.op == "query" then
      return module.query and module.query(req.query) or nil
    elseif req.op == "run" then
      return run(req.id, req.extra)
    elseif req.op == "copied" then
      return module.copied and module.copied(req.copy) or nil
    elseif req.op == "settings" then
      return module.settings and module.settings() or nil
    end
  end)
  if ok then
    send({ ok = true, value = result, effects = effects })
  else
    send({ ok = false, error = tostring(result), effects = effects })
  end
end
