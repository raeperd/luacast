-- Answers arithmetic, percent phrases, unit and currency conversions, dates and time zones as you type.
-- Text that is not a calculation returns nothing, so app searches stay untouched.
-- The Calculator History view lists past answers by when they were copied, and calculates what is typed above them.

local units = {
  mm = { "length", 0.001 }, cm = { "length", 0.01 }, m = { "length", 1 }, km = { "length", 1000 },
  ["in"] = { "length", 0.0254 }, ft = { "length", 0.3048 }, yd = { "length", 0.9144 }, mi = { "length", 1609.344 },
  g = { "mass", 1 }, kg = { "mass", 1000 }, oz = { "mass", 28.349523125 }, lb = { "mass", 453.59237 },
  b = { "data", 1 }, kb = { "data", 1e3 }, mb = { "data", 1e6 }, gb = { "data", 1e9 }, tb = { "data", 1e12 },
  s = { "time", 1 }, min = { "time", 60 }, h = { "time", 3600 }, day = { "time", 86400 },
  c = { "temperature" }, f = { "temperature" }, k = { "temperature" },
}
local to_k = { c = function(v) return v + 273.15 end, f = function(v) return (v - 32) * 5 / 9 + 273.15 end, k = function(v) return v end }
local from_k = { c = function(v) return v - 273.15 end, f = function(v) return (v - 273.15) * 9 / 5 + 32 end, k = function(v) return v end }

local currency, dates, timezones = require("currency"), require("dates"), require("timezones")
local constants = { pi = math.pi, e = math.exp(1) }
local functions = {
  sqrt = math.sqrt, abs = math.abs, floor = math.floor, ceil = math.ceil,
  round = function(v) return math.floor(v + 0.5) end,
  min = math.min, max = math.max, sin = math.sin, cos = math.cos, tan = math.tan,
  log = function(v) return math.log(v, 10) end, ln = math.log,
}

-- Groups numbers of 10,000+ with the configured decimal mark (`1.234,56` or `1,234.56`).
local function format_number(text)
  local sign, whole, frac = text:match("^(%-?)(%d+)%.?(%d*)$")
  if not sign then return text end
  local group, mark = ",", "."
  if luacast.config.number_format == "1.234,56" then group, mark = ".", "," end
  if #whole >= 5 then whole = whole:reverse():gsub("%d%d%d", "%0" .. group):reverse():gsub("^%" .. group, "") end
  return sign .. whole .. (frac ~= "" and mark .. frac or "")
end

-- Splits text into numbers, names and operators; nil when anything else appears.
local function tokenize(text)
  text = text:gsub("×", "*")
  local tokens, i = {}, 1
  while i <= #text do
    local c = text:sub(i, i)
    local number, name = text:match("^%d*%.?%d+", i), text:match("^%a+", i)
    if c:match("%s") then i = i + 1
    elseif number then
      tokens[#tokens + 1] = { kind = "number", value = tonumber(number) + 0.0, text = number }
      i = i + #number
    elseif name then
      name = name:lower()
      local op = name == "x" and "*" or name == "of" and "of"
      tokens[#tokens + 1] = op and { kind = "op", text = op } or { kind = "name", text = name }
      i = i + #name
    elseif c:match("[%+%-%*/%^%%%(%),]") then
      tokens[#tokens + 1] = { kind = "op", text = c }
      i = i + 1
    else return nil end
  end
  -- A `%` that no value follows is a percentage, otherwise it is the remainder.
  for j, tok in ipairs(tokens) do
    local nxt = tokens[j + 1]
    if tok.text == "%" and not (nxt and (nxt.kind ~= "op" or nxt.text == "(")) then tok.kind = "percent" end
  end
  return tokens
end

-- A recursive-descent parser. Each level returns a number and whether it is a percentage.
local function evaluate(tokens)
  local pos = 1
  local function is(t) return tokens[pos] and tokens[pos].text == t end
  local function take(t) if not is(t) then error("expected " .. t, 0) end pos = pos + 1 end
  local expression

  local function primary()
    local tok = tokens[pos]
    if not tok then error("unexpected end", 0) end
    pos = pos + 1
    if tok.kind == "number" then return tok.value end
    if tok.text == "(" then local v = expression(); take(")"); return v end
    if tok.kind == "name" and constants[tok.text] then return constants[tok.text] end
    if tok.kind == "name" and functions[tok.text] then
      take("(")
      local args = { expression() }
      while is(",") do take(","); args[#args + 1] = expression() end
      take(")")
      return functions[tok.text](table.unpack(args))
    end
    error("unexpected " .. tok.text, 0)
  end

  local function unary()
    if is("-") then take("-"); return -unary() end
    if is("+") then take("+") end
    local v = primary()
    if is("^") then take("^"); return v ^ unary() end
    return v
  end

  local function percent()
    local v = unary()
    if tokens[pos] and tokens[pos].kind == "percent" then take("%"); return v / 100, true end
    return v, false
  end

  local function term()
    local v, pct = percent()
    while is("*") or is("/") or is("%") or is("of") do
      local op = tokens[pos].text; pos = pos + 1
      local r = percent()
      v, pct = op == "/" and v / r or op == "%" and math.fmod(v, r) or v * r, false
    end
    return v, pct
  end

  function expression()
    local v = term()
    while is("+") or is("-") do
      local op = tokens[pos].text; pos = pos + 1
      local r, pct = term()
      if pct then r = v * r end
      v = op == "+" and v + r or v - r
    end
    return v
  end

  local ok, v = pcall(expression)
  return ok and pos > #tokens and v or nil
end

-- Rebuilds the expression with one space around binary operators.
local function normalise(tokens)
  local out, prev = {}, nil
  for _, tok in ipairs(tokens) do
    local t = tok.text == "*" and "×" or tok.text
    local after_val = prev and (prev.kind ~= "op" or prev.text == ")")
    out[#out + 1] = (t == "(" or t == ")" or tok.kind == "percent") and t
      or tok.text == "," and ", "
      or (tok.kind == "op" and after_val) and (" " .. t .. " ")
      or t
    prev = tok
  end
  return table.concat(out)
end

local function amount(text)
  local tokens = tokenize(text)
  local v = tokens and evaluate(tokens)
  if v then return v, normalise(tokens) end
end

local function convert(text)
  local expr, from, word, to = text:match("^(.-)%s*(%a+)%s+(%a+)%s+(%a+)%s*$")
  if not expr or (word:lower() ~= "to" and word:lower() ~= "in") then return nil end
  from, to = from:lower(), to:lower()
  local a, b = units[from], units[to]
  if not (a and b and a[1] == b[1]) then return nil end
  local v, tidied = amount(expr)
  if not v then return nil end
  local result = a[1] == "temperature" and from_k[to](to_k[from](v)) or v * a[2] / b[2]
  return result, tidied .. " " .. from .. " to " .. to, to
end

local function calculate(text)
  local result, expr, unit = convert(text)
  if result then return result, expr, unit end
  local tokens = tokenize(text)
  -- A lone number or word is a search, not a calculation.
  if not tokens or #tokens < 2 then return nil end
  return evaluate(tokens), normalise(tokens)
end

-- An answer row. Enter copies the answer and adds it to the history, newest first, 50 at most.
local function answer_row(answer, subtitle)
  return { title = answer, subtitle = subtitle, score = 150, primary = "Copy Answer", learn = false, run = function()
    luacast.clipboard.write(answer)
    local history = luacast.store.get("history") or {}
    -- A currency subtitle's rates age is only true now, so the history leaves it out.
    table.insert(history, 1, { answer = answer, expression = (subtitle:gsub(" · rates .*$", "")), at = os.time() })
    history[51] = nil
    luacast.store.set("history", history)
  end }
end

local function answers(q)
  local result, expr, unit = calculate(q)
  if not result then
    local answer, subtitle = dates(q)
    if not answer then answer, subtitle = timezones(q) end
    if not answer then answer, subtitle = currency(q, amount, format_number) end
    if answer then return { answer_row(answer, subtitle) } end
  end
  if not result or result ~= result or result == math.huge or result == -math.huge then return {} end
  local answer = format_number((string.format("%.10g", result):gsub("^%-0$", "0")))
  return { answer_row(unit and answer .. " " .. unit or answer, expr) }
end

-- The history view's header for an answer copied at `at`; answers from before it was kept have none.
local function age(at, now)
  if not at then return "Earlier" end
  local day, today = os.date("*t", at), os.date("*t", now)
  if day.year == today.year and day.yday == today.yday then return "Today" end
  if now - at < 7 * 86400 then return "This Week" end
  if day.year == today.year and day.month == today.month then return "This Month" end
  return day.year == today.year and "This Year" or "Earlier"
end

-- Text as compared with what is typed: `2+2` finds the stored `2 + 2`, and `3*3` finds `3 × 3`.
local function plain(text) return (text:lower():gsub("×", "*"):gsub("%s", "")) end

-- Past answers whose answer or expression holds `q`, newest first.
local function history(q, sectioned)
  local rows, now, q = {}, os.time(), plain(q)
  for _, entry in ipairs(luacast.store.get("history") or {}) do
    if q == "" or plain(entry.answer):find(q, 1, true) or plain(entry.expression):find(q, 1, true) then
      rows[#rows + 1] = {
        title = entry.answer, subtitle = entry.expression, copy = entry.answer, primary = "Copy Answer",
        section = sectioned and age(entry.at, now) or nil, learn = false,
      }
    end
  end
  return rows
end

return {
  keyword = "calc",
  view = {
    title = "Calculator History",
    names = { "계산기 기록" },
    placeholder = "Do math, convert units, or search your past calculations…",
  },
  search = function(q, ctx)
    if not ctx.view then return q == "" and history("") or answers(q) end
    local rows = q == "" and {} or answers(q)
    for _, row in ipairs(rows) do row.section = "Calculator" end
    for _, row in ipairs(history(q, true)) do rows[#rows + 1] = row end
    return rows
  end,
}
