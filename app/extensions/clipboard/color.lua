-- Reads `#RRGGBB`, `#RGB`, `rgb(r, g, b)` or `hsl(h, s%, l%)` and formats the other notations.
local color = {}
local function round(x) return math.floor(x + 0.5) end

local function from_hsl(h, s, l)
  s, l = s / 100, l / 100
  local c = (1 - math.abs(2 * l - 1)) * s
  local function ch(n)
    local k = (n + h / 30) % 12
    return round(255 * (l - c / 2 * math.max(-1, math.min(k - 3, 9 - k, 1))))
  end
  return ch(0), ch(8), ch(4)
end

local function to_hsl(r, g, b)
  r, g, b = r / 255, g / 255, b / 255
  local max, min = math.max(r, g, b), math.min(r, g, b)
  local l, d = (max + min) / 2, max - min
  if d == 0 then return 0, 0, round(l * 100) end
  local s = d / (1 - math.abs(2 * l - 1))
  local h = max == r and ((g - b) / d) % 6 or max == g and (b - r) / d + 2 or (r - g) / d + 4
  return round(h * 60) % 360, round(s * 100), round(l * 100)
end

function color.parse(text)
  text = text:match("^%s*(.-)%s*$"):lower()
  local hex = text:match("^#(%x%x%x%x%x%x)$")
  if not hex and text:match("^#%x%x%x$") then
    hex = text:sub(2, 2):rep(2) .. text:sub(3, 3):rep(2) .. text:sub(4, 4):rep(2)
  end
  if hex then return tonumber(hex:sub(1, 2), 16), tonumber(hex:sub(3, 4), 16), tonumber(hex:sub(5, 6), 16), "hex" end
  local r, g, b = text:match("^rgb%(%s*(%d+)%s*,%s*(%d+)%s*,%s*(%d+)%s*%)$")
  r, g, b = tonumber(r), tonumber(g), tonumber(b)
  if r and r <= 255 and g <= 255 and b <= 255 then return r, g, b, "rgb" end
  local h, s, l = text:match("^hsl%(%s*(%d+)%s*,%s*(%d+)%%%s*,%s*(%d+)%%%s*%)$")
  h, s, l = tonumber(h), tonumber(s), tonumber(l)
  if h and h < 360 and s <= 100 and l <= 100 then
    local red, green, blue = from_hsl(h, s, l)
    return red, green, blue, "hsl"
  end
end

function color.notations(r, g, b)
  return {
    hex = string.format("#%02X%02X%02X", r, g, b),
    rgb = string.format("rgb(%d, %d, %d)", r, g, b),
    hsl = string.format("hsl(%d, %d%%, %d%%)", to_hsl(r, g, b)),
  }
end

return color
