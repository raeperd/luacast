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

local tz_cache = {}

-- Reads and caches RFC 8536 TZif v2+ data from /usr/share/zoneinfo, avoiding spawning /bin/date.
local function load_tz(zone)
  local cached = tz_cache[zone]
  if cached ~= nil then return cached or nil end
  local file = io.open("/usr/share/zoneinfo/" .. zone, "rb")
  if not file then tz_cache[zone] = false; return nil end
  local data = file:read("a")
  file:close()
  if not data or #data < 44 or data:sub(1, 4) ~= "TZif" then tz_cache[zone] = false; return nil end
  local ver = data:sub(5, 5)
  if ver ~= "2" and ver ~= "3" and ver ~= "4" then tz_cache[zone] = false; return nil end
  local isut, isstd, leap, timecnt, typecnt, charcnt = string.unpack(">I4I4I4I4I4I4", data, 21)
  local pos = 45 + timecnt * 4 + timecnt + typecnt * 6 + charcnt + leap * 8 + isstd + isut
  if data:sub(pos, pos + 3) ~= "TZif" then tz_cache[zone] = false; return nil end
  isut, isstd, leap, timecnt, typecnt, charcnt = string.unpack(">I4I4I4I4I4I4", data, pos + 20)
  pos = pos + 44
  local times, types, infos = {}, {}, {}
  for i = 1, timecnt do times[i], pos = string.unpack(">i8", data, pos) end
  for i = 1, timecnt do types[i], pos = data:byte(pos) + 1, pos + 1 end
  for i = 1, typecnt do
    local utoff, dst, idx
    utoff, dst, idx, pos = string.unpack(">i4BB", data, pos)
    infos[i] = { off = utoff, dst = dst ~= 0, idx = idx + 1 }
  end
  local abbrs = data:sub(pos, pos + charcnt - 1)
  for i = 1, typecnt do
    local z = abbrs:find("\0", infos[i].idx, true)
    infos[i].abbr = abbrs:sub(infos[i].idx, (z or (#abbrs + 1)) - 1)
  end
  local tz = { times = times, types = types, infos = infos }
  tz_cache[zone] = tz
  return tz
end

local function tz_at(tz, epoch)
  local times, n = tz.times, #tz.times
  if n == 0 or epoch < times[1] then return tz.infos[1] end
  local lo, hi = 1, n
  while lo < hi do
    local mid = (lo + hi + 1) // 2
    if times[mid] <= epoch then lo = mid else hi = mid - 1 end
  end
  return tz.infos[tz.types[lo]]
end

local function utc_epoch(y, m, d, h, min)
  if m <= 2 then y = y - 1 end
  local era = y // 400
  local yoe = y - era * 400
  local doy = (153 * (m + (m > 2 and -3 or 9)) + 2) // 5 + d - 1
  local doe = yoe * 365 + yoe // 4 - yoe // 100 + doy
  return (era * 146097 + doe - 719468) * 86400 + h * 3600 + min * 60
end

local function date(zone, args)
  local argv = { "TZ=" .. zone, "/bin/date" }
  table.move(args, 1, #args, 3, argv)
  local out, status, err = luacast.exec("/usr/bin/env", argv)
  if status ~= 0 then error(err, 0) end
  return (out:gsub("%s+$", ""))
end

local function clock_at(zone, epoch)
  local tz = load_tz(zone)
  if tz then
    local info = tz_at(tz, epoch)
    local local_t = epoch + info.off
    return os.date("!%H:%M", local_t), (os.date("!%a %e %b", local_t) .. " " .. info.abbr):gsub("%s+", " ")
  end
  local time, rest = date(zone, { "-r", tostring(epoch), "+%H:%M|%a %e %b %Z" }):match("^(.-)|(.*)$")
  return time, (rest:gsub("%s+", " "))
end

local function wall_epoch(zone, h, m)
  local tz = load_tz(zone)
  if tz then
    local now = os.time()
    local off = tz_at(tz, now).off
    local t = os.date("!*t", now + off)
    local wall = utc_epoch(t.year, t.month, t.day, h, m)
    local epoch = wall - off
    local off2 = tz_at(tz, epoch).off
    return off2 ~= off and wall - off2 or epoch
  end
  return tonumber(date(zone, { "-j", "-f", "%H:%M:%S", string.format("%02d:%02d:00", h, m), "+%s" }))
end

local function place(name)
  return (zones[name]:match("^Etc/") or name == "ist") and name:upper() or (name:gsub("%f[%a]%a", string.upper))
end

return function(text)
  local q = text:lower():match("^%s*(.-)%s*$")
  local name = q:match("^time%s+in%s+(.+)$")
  if name and zones[name] then
    local time, rest = clock_at(zones[name], os.time())
    return time, "Time in " .. place(name) .. " · " .. rest
  end
  local typed, from, to = q:match("^(%d[%d:]*%s*%a*)%s+(.-)%s+in%s+(.+)$")
  if not (typed and zones[from] and zones[to]) then return nil end
  local h, m, half = typed:match("^(%d%d?):(%d%d)%s*(%a*)$")
  if not h then h, half = typed:match("^(%d%d?)%s*(%a*)$") end
  h, m = tonumber(h), tonumber(m or 0)
  if not (h and m < 60 and (half == "" and h < 24 or (half == "am" or half == "pm") and h >= 1 and h <= 12)) then return nil end
  h = half == "" and h or h % 12 + (half == "pm" and 12 or 0)
  local epoch = wall_epoch(zones[from], h, m)
  local time, rest = clock_at(zones[to], epoch)
  return time, typed .. " " .. place(from) .. " in " .. place(to) .. " · " .. rest
end
