-- Open in Browser: when the typed text looks like a web address, offer to open it.
return {
  search = function(q)
    if q:find("%s") then return {} end
    local host, rest = q:match("^([%w.-]+)(.*)$")
    local url = q:match("^https?://.") and q
      or host and (rest == "" or rest:match("^[:/]")) and (
        host == "localhost" and "http://" .. q
        -- Require a TLD-like last label so bundle IDs like `com.apple.Safari` do not match.
        or host:match("^[%w-]+%.") and host:match("%.%l%l+$") and "https://" .. q
      )
    return url and { { title = "Open in Browser", subtitle = url, url = url, primary = "Open Link", score = 150, learn = false } } or {}
  end,
}
