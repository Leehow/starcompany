-- StarCompany V2 舰船穿甲毁伤、内部跳帮工事与异族生物舰体语法预烘焙脚本
-- (`scripts/v2/formulas/baked_ship_damage.lua`)
-- 在启动与每次 `sc-cli lua-reload` 时执行 `M.build_baked_rules()`，自动合并进 `BakedLutBank.baked_rules`，
-- 使日常舰战射线毁伤、跳帮防御计算与异族舰体生成保持 `DailyLuaCalls == 0` 且 100% 由 JSON + Lua 定义！

local M = {}
local H = {}

function H.plain(v)
  if type(v) ~= "table" then
    return v
  end
  local n = #v
  if n > 0 then
    local arr = {}
    for i = 1, n do
      arr[i] = H.plain(v[i])
    end
    return arr
  end
  local out = {}
  for k, sub in spairs(v) do
    out[k] = H.plain(sub)
  end
  return out
end

function M.build_baked_rules()
  local ad = DATA.shipbuilding.alien_and_damage
  local cat3 = DATA.shipbuilding.modules_3d_catalog
  local sd = ad.ship_damage

  return {
    ship_damage = {
      max_cookoff_secondary_bp_per_round = sd.max_cookoff_secondary_bp_per_round,
      shield_channel_mult_bp = H.plain(sd.shield_channel_mult_bp),
      mount_hit = H.plain(sd.mount_hit),
      armor_hit = H.plain(sd.armor_hit),
      ray_penetration = H.plain(sd.ray_penetration),
      cookoff = H.plain(sd.cookoff),
      depressurization = H.plain(sd.depressurization),
      aim_doctrine_weights = H.plain(sd.aim_doctrine_weights),
      mobility = H.plain(sd.mobility),
      dockyard_repair = H.plain(sd.dockyard_repair),
      networks_3d = H.plain(cat3.networks_3d),
    },
    boarding_defenses = {
      internal_defenses = H.plain(ad.internal_defenses),
      boarding_rules = H.plain(ad.boarding_rules),
    },
    alien_hulls = {
      hull_styles = H.plain(ad.hull_styles),
      polity_to_hull_style = H.plain(ad.polity_to_hull_style),
      alien_cells = H.plain(ad.alien_cells),
      grammar = H.plain(ad.alien_procedural_grammar),
    },
  }
end

return M
