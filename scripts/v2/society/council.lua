-- StarCompany V2 皇家商议厅奏报衰减、硅基协同中枢供电、桂冠殿解锁、《大独裁者》自封与活神反噬脚本 (`scripts/v2/society/council.lua`)
-- 纯整数确定性 Lua 5.4（禁浮点、`pairs`、`OP_SETUPVAL`）。每月每政权 1 次调用。

local M = {}

local function eval_self_crown_outcomes(ctx)
  local eco = DATA.society.practices_and_strata.ecology_rules
  local self_titles = ctx.self_held_titles or 0
  local literate_plus_bp = ctx.literate_plus_bp or 3000
  local media_afford_bp = ctx.media_afford_bp or 5000
  local noble_count = ctx.noble_house_count or 0
  local ascended_bp = ctx.sovereign_ascended_bp or 0

  local low_th = eco.self_crown_low_literacy_threshold_bp or 3500
  local high_th = eco.self_crown_high_literacy_threshold_bp or 5000
  local asc_th = eco.self_crown_ascended_override_bp or 8000

  if self_titles <= 0 then
    return {
      mode = "none",
      brain_drain_bp = 0,
      satire_spark_bp = 0,
      noble_art_buy_cr = 0,
      cult_zeal_bp = 0,
      ascended_override = false,
    }
  end

  if ascended_bp >= asc_th then
    return {
      mode = "ascended_omniscience",
      brain_drain_bp = 0,
      satire_spark_bp = 0,
      noble_art_buy_cr = 0,
      cult_zeal_bp = (eco.self_crown_ascended_cult_zeal_per_title or 600) * self_titles,
      ascended_override = true,
    }
  end

  if literate_plus_bp <= low_th then
    local per_title = eco.noble_art_patronage_cr_per_title or 18
    return {
      mode = "personality_cult_theater",
      brain_drain_bp = (eco.self_crown_low_lit_drain_per_title or 15) * self_titles,
      satire_spark_bp = 0,
      noble_art_buy_cr = per_title * self_titles * math.max(1, noble_count),
      cult_zeal_bp = (eco.self_crown_low_lit_cult_zeal_per_title or 280) * self_titles,
      ascended_override = false,
    }
  end

  local base_drain = eco.brain_drain_base_bp_per_title or 35
  local excess_lit = math.max(0, literate_plus_bp - high_th)
  local excess_div = math.max(1, eco.self_crown_excess_lit_div or 100)
  local brain_drain_bp = base_drain * self_titles + ((excess_lit * self_titles) // excess_div)
  local sat_div = math.max(1, eco.self_crown_satire_media_div or 25)
  local satire_spark_bp = (literate_plus_bp >= high_th)
    and ((self_titles * media_afford_bp) // sat_div)
    or (self_titles * (eco.self_crown_satire_mid_per_title or 80))

  return {
    mode = "satire_and_brain_drain",
    brain_drain_bp = CTX.clamp(brain_drain_bp, 0, 10000),
    satire_spark_bp = CTX.clamp(satire_spark_bp, 0, 10000),
    noble_art_buy_cr = 0,
    cult_zeal_bp = 0,
    ascended_override = false,
  }
end

-- 检查首都硅基神经协同超算网硬件与能源实物是否满足上线要求
function M.evaluate_silicon_online(ctx)
  local cnc = DATA.society.compact_and_ascension.council_rules
  local up = cnc.silicon_coprocessor_monthly_upkeep or {}
  if ctx.has_coprocessor_decree ~= true then
    return { online = false }
  end
  local req_sc = (up.superconductors or 4) * 1000
  local req_mc = (up.machinery or 3) * 1000
  local req_ai = (up.ai_cores or 3) * 1000
  local req_en = (up.energy or 12) * 1000
  local ok = (ctx.superconductors_milli or 0) >= req_sc
    and (ctx.machinery_milli or 0) >= req_mc
    and (ctx.ai_cores_milli or 0) >= req_ai
    and (ctx.energy_milli or 0) >= req_en
  return { online = ok }
end

-- 单政权月度商议厅与礼仪偏殿综合判定
function M.evaluate_polity_council_month(ctx)
  local cnc = DATA.society.compact_and_ascension.council_rules
  local auto_lag = cnc.autocracy_observation_lag_months or 3
  local syc_bp = cnc.autocracy_sycophancy_attenuation_bp or 3500
  local cab_lag = cnc.cabinet_observation_lag_months or 1
  local cab_div = math.max(1, cnc.cabinet_sycophancy_div or 2)
  local cab_max = cnc.cabinet_sycophancy_max_bp or 6000
  local shortage_th = cnc.standing_shortage_fatigue_threshold_bp or 3500
  local laureate_lit_th = cnc.laureate_unlock_literacy_bp or 2400
  local laureate_hum_th = cnc.laureate_unlock_humanist_bp or 500
  local drain_denom = math.max(1, cnc.brain_drain_rate_denom or 100000)
  local drain_max_share_bp = CTX.clamp(cnc.brain_drain_max_share_bp or 25, 1, 1000)
  local deity_cas_th = cnc.living_deity_casualty_shock_threshold or 20000
  local deity_fam_th = cnc.living_deity_famine_fatigue_threshold_bp or 5500
  local deity_defeat_shock = cnc.living_deity_defeat_faith_shock_bp or 1800
  local deity_famine_shock = cnc.living_deity_famine_faith_shock_bp or 1400

  local has_chambers = ctx.has_chambers == true
  local has_cabinet = ctx.has_cabinet == true
  local silicon_online = ctx.silicon_online == true
  local cap_id = ctx.capital_planet_id or ""

  local planets = ctx.planets or {}
  local telemetries = {}
  local standing_cases = {}
  local sc_idx = 0
  local max_fatigue = 0

  for i = 1, #planets do
    local pl = planets[i]
    local fatigue = pl.fatigue_bp or 0
    local skim = pl.skim_milli or 0
    if fatigue > max_fatigue then
      max_fatigue = fatigue
    end
    local is_cap = (pl.planet_id == cap_id)
    local transparent = is_cap or has_chambers or silicon_online
    -- Physical reporting lag derives strictly from interstellar light-speed / courier / relay physics
    -- plus bureaucratic processing time; chambers & independent audits eliminate *sycophancy masking*,
    -- NEVER the physical speed of light!
    local lag = is_cap and 0 or (pl.phys_lag_months or auto_lag)
    local masked = true
    local ru = fatigue
    local rs = skim
    local source = "governor_memorial"
    if transparent then
      masked = false
      if silicon_online then
        source = "silicon_telemetry"
      elseif has_chambers then
        source = "assembly_audit"
      else
        source = "capital_direct"
      end
    elseif has_cabinet then
      local att = CTX.clamp(syc_bp // cab_div, 0, cab_max)
      masked = true
      ru = (fatigue * (10000 - att)) // 10000
      rs = (skim * (10000 - att)) // 10000
      source = "cabinet_dispatch"
    else
      ru = (fatigue * (10000 - syc_bp)) // 10000
      rs = (skim * (10000 - syc_bp)) // 10000
    end

    telemetries[i] = {
      planet_id = pl.planet_id,
      lag_months = lag,
      sycophancy_masked = masked,
      reported_unrest_bp = ru,
      reported_skim_milli = rs,
      source = source,
    }

    if fatigue >= shortage_th then
      sc_idx = sc_idx + 1
      standing_cases[sc_idx] = {
        planet_id = pl.planet_id,
        shortage_bp = CTX.clamp(fatigue, 0, 10000),
        auto_handled = has_chambers or has_cabinet or silicon_online,
      }
    end
  end

  local lit_plus_bp = ctx.literate_plus_bp or 3000
  local max_humanist_bp = ctx.max_humanist_bp or 0
  local laureate_unlocked = (lit_plus_bp >= laureate_lit_th) or (max_humanist_bp >= laureate_hum_th)

  -- 《大独裁者》全衔自封后果
  local self_out = eval_self_crown_outcomes({
    self_held_titles = ctx.self_held_titles or 0,
    literate_plus_bp = lit_plus_bp,
    media_afford_bp = ctx.cap_media_afford_bp or 6500,
    noble_house_count = ctx.noble_house_count or 0,
    sovereign_ascended_bp = ctx.sovereign_ascended_bp or 0,
  })
  local drain_persons = 0
  if (self_out.brain_drain_bp or 0) > 0 then
    local avail_res = math.max(0, ctx.cap_avail_researchers_and_skilled or 0)
    local drain_cap = math.max(1, (avail_res * drain_max_share_bp) // 10000)
    drain_persons = CTX.clamp((avail_res * self_out.brain_drain_bp) // drain_denom, 0, drain_cap)
  end

  -- 活体真神战败/饥荒神性反噬（严格使用配置表中的战败与饥荒冲击参数）
  local deity_shock_bp = 0
  local deity_shock_reason = ""
  if ctx.living_deity_proclaimed == true then
    local cas = ctx.recent_casualties or 0
    if cas >= deity_cas_th then
      deity_shock_bp = deity_shock_bp + deity_defeat_shock
      deity_shock_reason = "defeat"
    end
    if max_fatigue >= deity_fam_th then
      deity_shock_bp = deity_shock_bp + deity_famine_shock
      deity_shock_reason = (deity_shock_reason == "") and "famine" or "defeat_and_famine"
    end
  end

  return {
    telemetries = telemetries,
    standing_cases = standing_cases,
    laureate_hall_unlocked = laureate_unlocked,
    self_crown_mode = self_out.mode,
    noble_art_buy_cr = self_out.noble_art_buy_cr or 0,
    brain_drain_persons = drain_persons,
    cult_zeal_bp = self_out.cult_zeal_bp or 0,
    satire_spark_bp = self_out.satire_spark_bp or 0,
    deity_faith_shock_bp = CTX.clamp(deity_shock_bp, 0, 10000),
    deity_shock_reason = deity_shock_reason,
  }
end

return M
