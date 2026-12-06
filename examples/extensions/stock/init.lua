-- Copy this folder to ~/.luacast/extensions/. Try `stock 삼성`, or `삼전` through the query hook.
return {
  keyword = "stock",
  -- Without this every plain search would send what is typed to the server.
  keyword_only = true,

  -- The search it writes starts with the keyword, or it would not reach this extension.
  query = function(query)
    if query == "삼전" then
      return "stock 삼성전자"
    end
  end,

  search = function(query)
    local body = luacast.http.get("https://ac.stock.naver.com/ac?target=stock&q=" .. luacast.url.encode(query))
    local results = {}
    for _, item in ipairs(luacast.json.decode(body).items) do
      results[#results + 1] = {
        title = item.name,
        subtitle = item.code .. " · " .. item.typeName,
        url = "https://m.stock.naver.com" .. item.url,
        icon = "icon.svg",
      }
    end
    return results
  end,
}
