-- Currency conversion. Rates come from a key-less JSON endpoint and are cached for six hours.
local symbols = { ["$"] = "usd", ["€"] = "eur", ["£"] = "gbp", ["¥"] = "jpy", ["₩"] = "krw" }

-- Refetches when older than six hours; waits five minutes after a failure so offline typing stays quick.
local function load_rates(saved)
  if saved and os.time() - saved.fetched < 6 * 3600 then return saved end
  if os.time() - (luacast.store.get("rates_tried") or 0) < 300 then return saved end
  luacast.store.set("rates_tried", os.time())
  local url = type(luacast.config.rates_url) == "string" and luacast.config.rates_url or "https://open.er-api.com/v6/latest/USD"
  local ok, fresh = pcall(function()
    local body, status = luacast.http.get(url)
    if status ~= 200 then error("status " .. status) end
    return { fetched = os.time(), rates = luacast.json.decode(body).rates }
  end)
  if ok and type(fresh.rates) == "table" then
    luacast.store.set("rates", fresh)
    return fresh
  end
  return saved
end

local function age(s)
  return s < 3600 and "under an hour" or s < 2 * 86400 and math.floor(s / 3600) .. " h" or math.floor(s / 86400) .. " days"
end

return function(text, evaluate_amount, format_number)
  for symbol, code in pairs(symbols) do
    local value, tail = text:match("^%s*" .. symbol:gsub("%$", "%%$") .. "(.-)(%s+%a+%s+%a+%s*)$")
    if value then text = value .. " " .. code .. tail end
  end
  local expr, from, word, to = text:match("^(.-)%s*%f[%a](%a%a%a)%s+(%a+)%s+(%a%a%a)%s*$")
  if not expr or (word:lower() ~= "to" and word:lower() ~= "in") then return nil end
  local value, tidied = evaluate_amount(expr)
  if not value then return nil end
  from, to = from:upper(), to:upper()
  local saved = luacast.store.get("rates")
  -- Codes the stored rates lack are not currencies, so they are not worth a fetch.
  if saved and not (saved.rates[from] and saved.rates[to]) then return nil end
  saved = load_rates(saved)
  local rates = saved and saved.rates
  if not (rates and rates[from] and rates[to]) then return nil end
  local answer = format_number(string.format("%.2f", value / rates[from] * rates[to])) .. " " .. to
  return answer, tidied .. " " .. from .. " to " .. to .. " · rates " .. age(os.time() - saved.fetched) .. " old"
end
