-- StarCompany V2 零重编译动态玩家/AI 交互命令执行器 (`scripts/v2/commands/custom_actions.lua`)
-- 新增玩家交互命令无需修改或重编译 Rust：
-- 1. 在 `data/v2/commands/custom_commands.json` 声明命令名、席位权限与字段说明；
-- 2. 在本文件实现 `M.execute_action(ctx)`，返回受引擎守恒不变量校验的原子效果列表 (`effects`)；
-- 3. 执行 `sc-cli lua-reload`，Web UI、`sc-cli schema` 与 `sc-cli cmd` 即刻热生效！

local M = {}

function M.execute_action(ctx)
  local action_id = ctx.action_id or ""
  local seat_role = ctx.seat_role or "lord"
  local params = ctx.params or {}
  local specs = DATA.commands.custom_commands.commands
  local spec = specs[action_id]
  if spec == nil then
    return {
      ok = false,
      error = "未注册的动态命令 `" .. tostring(action_id) .. "`（请在 data/v2/commands/custom_commands.json 中声明）",
    }
  end

  if spec.seat ~= "shared" and spec.seat ~= seat_role then
    return {
      ok = false,
      error = "席位权限不匹配：命令 `" .. tostring(action_id) .. "` 仅限 `" .. tostring(spec.seat) .. "` 席位执行",
    }
  end

  if action_id == "set_seat_custom_note" then
    local tag = tostring(params.tag or "note")
    local val = tostring(params.value or "")
    if tag == "" then
      return { ok = false, error = "tag 不能为空" }
    end
    local scope = "lord:" .. tostring(ctx.polity_id or "")
    if seat_role == "corp" then
      scope = "corp:" .. tostring(ctx.corp_id or "")
    end
    return {
      ok = true,
      message = "已更新自定义战术标签 [" .. tag .. "] = " .. val,
      effects = {
        { kind = "set_custom_state", scope = scope, key = tag, value = val },
      },
    }
  end

  if action_id == "grant_civilian_festival_bounty" then
    local amount_cr = tonumber(params.amount_cr) or 0
    if amount_cr < 10 or amount_cr > 5000 then
      return { ok = false, error = "amount_cr 须在 10..=5000 Cr 范围内" }
    end
    local amount_milli = amount_cr * 1000
    if (ctx.treasury_milli or 0) < amount_milli then
      return { ok = false, error = "国库余额不足以发放庆典抚恤金" }
    end
    local stab_gain_bp = CTX.clamp(amount_cr * 4, 40, 800)
    local pid = tostring(ctx.polity_id or "")
    return {
      ok = true,
      message = "御准向首都民众发放庆典抚恤金 " .. tostring(amount_cr) .. " Cr（首都稳定度 +" .. tostring(stab_gain_bp) .. " bp）",
      effects = {
        {
          kind = "ledger_transfer_polity_to_households",
          polity_id = pid,
          amount_milli = amount_milli,
          memo = "皇家庆典民生抚恤金",
        },
        {
          kind = "adjust_capital_stability_bp",
          polity_id = pid,
          delta_bp = stab_gain_bp,
        },
        {
          kind = "set_custom_state",
          scope = "lord:" .. pid,
          key = "last_festival_bounty_cr",
          value = amount_cr,
        },
      },
    }
  end

  if action_id == "set_corp_rd_custom_banner" then
    local banner = tostring(params.banner or "")
    local cid = tostring(ctx.corp_id or "")
    return {
      ok = true,
      message = "已更新造船巨企看板标记：" .. banner,
      effects = {
        { kind = "set_custom_state", scope = "corp:" .. cid, key = "rd_banner", value = banner },
      },
    }
  end

  return {
    ok = false,
    error = "动态命令 `" .. tostring(action_id) .. "` 已在 JSON 声明，但尚未在 custom_actions.lua 实现处理分支",
  }
end

return M
