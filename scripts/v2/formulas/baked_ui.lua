-- StarCompany V2 UI 与新手引导指令分类预烘焙表 (`scripts/v2/formulas/baked_ui.lua`)
-- 在启动与每次 `sc-cli lua-reload` 时由 Lua 求值，输出至 `BakedLutBank.baked_rules` (`/ui_tutorial/*`)，
-- 使 `apply_command_core` 以 0 次实时 Lua VM 调用完成完全同源的新手引导进度判定！

local M = {}

local function add_mask(tbl, cmds, bit_val)
  if cmds == nil then
    return
  end
  for i = 1, #cmds do
    local k = tostring(cmds[i] or "")
    if k ~= "" then
      tbl[k] = (tbl[k] or 0) + bit_val
    end
  end
end

function M.build_baked_rules()
  local cf = DATA.ui.ux_and_tutorials.command_flags
  local lord_masks = {}
  add_mask(lord_masks, cf.lord_fiscal_cmds, 1)
  add_mask(lord_masks, cf.lord_military_cmds, 2)
  add_mask(lord_masks, cf.lord_court_cmds, 4)

  local corp_masks = {}
  add_mask(corp_masks, cf.corp_science_cmds, 1)
  add_mask(corp_masks, cf.corp_proto_cmds, 2)
  add_mask(corp_masks, cf.corp_bp_cmds, 4)
  add_mask(corp_masks, cf.corp_workshop_cmds, 8)
  add_mask(corp_masks, cf.corp_build_cmds, 16)
  add_mask(corp_masks, cf.corp_patent_cmds, 32)

  return {
    ui_tutorial = {
      lord_cmd_mask = lord_masks,
      corp_cmd_mask = corp_masks,
    },
  }
end

return M
