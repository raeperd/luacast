-- Clock times in other places: `time in tokyo`, `3pm seoul in new york`. Cities map to system time
-- zones; abbreviations other than `ist` (no DST) are fixed offsets (`est` is always UTC-5).
local zones = {
  tokyo = "Asia/Tokyo", osaka = "Asia/Tokyo", seoul = "Asia/Seoul", busan = "Asia/Seoul",
  beijing = "Asia/Shanghai", shanghai = "Asia/Shanghai", ["hong kong"] = "Asia/Hong_Kong",
  taipei = "Asia/Taipei", singapore = "Asia/Singapore", bangkok = "Asia/Bangkok", jakarta = "Asia/Jakarta",
  manila = "Asia/Manila", ["kuala lumpur"] = "Asia/Kuala_Lumpur", hanoi = "Asia/Ho_Chi_Minh",
  ["ho chi minh"] = "Asia/Ho_Chi_Minh", delhi = "Asia/Kolkata", mumbai = "Asia/Kolkata",
  bangalore = "Asia/Kolkata", karachi = "Asia/Karachi", dhaka = "Asia/Dhaka", kathmandu = "Asia/Kathmandu",
  dubai = "Asia/Dubai", riyadh = "Asia/Riyadh", tehran = "Asia/Tehran", jerusalem = "Asia/Jerusalem",
  ["tel aviv"] = "Asia/Jerusalem", istanbul = "Europe/Istanbul", moscow = "Europe/Moscow",
  london = "Europe/London", dublin = "Europe/Dublin", lisbon = "Europe/Lisbon", paris = "Europe/Paris",
  berlin = "Europe/Berlin", madrid = "Europe/Madrid", rome = "Europe/Rome", amsterdam = "Europe/Amsterdam",
  brussels = "Europe/Brussels", zurich = "Europe/Zurich", vienna = "Europe/Vienna",
  stockholm = "Europe/Stockholm", oslo = "Europe/Oslo", copenhagen = "Europe/Copenhagen",
  helsinki = "Europe/Helsinki", warsaw = "Europe/Warsaw", prague = "Europe/Prague", athens = "Europe/Athens",
  kyiv = "Europe/Kyiv", cairo = "Africa/Cairo", lagos = "Africa/Lagos", nairobi = "Africa/Nairobi",
  johannesburg = "Africa/Johannesburg", ["new york"] = "America/New_York", boston = "America/New_York",
  washington = "America/New_York", toronto = "America/Toronto", chicago = "America/Chicago",
  denver = "America/Denver", ["los angeles"] = "America/Los_Angeles", ["san francisco"] = "America/Los_Angeles",
  seattle = "America/Los_Angeles", vancouver = "America/Vancouver", ["mexico city"] = "America/Mexico_City",
  ["sao paulo"] = "America/Sao_Paulo", ["buenos aires"] = "America/Argentina/Buenos_Aires",
  bogota = "America/Bogota", lima = "America/Lima", santiago = "America/Santiago",
  honolulu = "Pacific/Honolulu", anchorage = "America/Anchorage", sydney = "Australia/Sydney",
  melbourne = "Australia/Melbourne", brisbane = "Australia/Brisbane", perth = "Australia/Perth",
  auckland = "Pacific/Auckland",
  -- Etc/GMT zones count the other way: Etc/GMT+5 is UTC-5.
  utc = "Etc/UTC", gmt = "Etc/GMT", wet = "Etc/GMT", cet = "Etc/GMT-1", cest = "Etc/GMT-2",
  eet = "Etc/GMT-2", eest = "Etc/GMT-3", msk = "Etc/GMT-3", ist = "Asia/Kolkata", sgt = "Etc/GMT-8",
  hkt = "Etc/GMT-8", kst = "Etc/GMT-9", jst = "Etc/GMT-9", aest = "Etc/GMT-10", aedt = "Etc/GMT-11",
  nzst = "Etc/GMT-12", nzdt = "Etc/GMT-13", est = "Etc/GMT+5", edt = "Etc/GMT+4", cst = "Etc/GMT+6",
  cdt = "Etc/GMT+5", mst = "Etc/GMT+7", mdt = "Etc/GMT+6", pst = "Etc/GMT+8", pdt = "Etc/GMT+7",
}

local function date(zone, args)
  local argv = { "TZ=" .. zone, "/bin/date" }
  table.move(args, 1, #args, 3, argv)
  local out, status, err = luacast.exec("/usr/bin/env", argv)
  if status ~= 0 then error(err, 0) end
  return (out:gsub("%s+$", ""))
end

local function clock(zone, args)
  args[#args + 1] = "+%H:%M|%a %e %b %Z"
  local time, rest = date(zone, args):match("^(.-)|(.*)$")
  return time, (rest:gsub("%s+", " "))
end

local function place(name)
  return (zones[name]:match("^Etc/") or name == "ist") and name:upper() or (name:gsub("%f[%a]%a", string.upper))
end

return function(text)
  local q = text:lower():match("^%s*(.-)%s*$")
  local name = q:match("^time%s+in%s+(.+)$")
  if name and zones[name] then
    local time, rest = clock(zones[name], {})
    return time, "Time in " .. place(name) .. " · " .. rest
  end
  local typed, from, to = q:match("^(%d[%d:]*%s*%a*)%s+(.-)%s+in%s+(.+)$")
  if not (typed and zones[from] and zones[to]) then return nil end
  local h, m, half = typed:match("^(%d%d?):(%d%d)%s*(%a*)$")
  if not h then h, half = typed:match("^(%d%d?)%s*(%a*)$") end
  h, m = tonumber(h), tonumber(m or 0)
  if not (h and m < 60 and (half == "" and h < 24 or (half == "am" or half == "pm") and h >= 1 and h <= 12)) then return nil end
  h = half == "" and h or h % 12 + (half == "pm" and 12 or 0)
  local epoch = date(zones[from], { "-j", "-f", "%H:%M:%S", string.format("%02d:%02d:00", h, m), "+%s" })
  local time, rest = clock(zones[to], { "-r", epoch })
  return time, typed .. " " .. place(from) .. " in " .. place(to) .. " · " .. rest
end
