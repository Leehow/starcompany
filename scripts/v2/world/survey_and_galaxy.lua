-- StarCompany V2 深空勘探署、行星板块气候与 14 类地表生态区生成、星系丰度与公平性校验脚本 (`scripts/v2/world/survey_and_galaxy.lua`)
-- 100% 纯整数确定性（零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`）。

local M = {}

local function trunc_div(a, b)
  if b == 0 then
    return 0
  end
  if (a < 0) ~= (b < 0) then
    return -((-a) // math.abs(b))
  end
  return a // b
end

-- 无符号 64 位随机数 (`[hi32, lo32]`) 对 `span` (`1..=1000000`) 精确取模，与 Rust `u64 % span` 100% 位级一致！
local function u64_mod(pair, span)
  if span <= 1 or pair == nil then
    return 0
  end
  local hi = pair[1] or 0
  local lo = pair[2] or 0
  local two32_mod = 4294967296 % span
  return ((hi % span) * two32_mod + (lo % span)) % span
end

local function draw_range(draws, cursor, lo, hi)
  if hi <= lo then
    return lo, cursor
  end
  local span = hi - lo + 1
  local val = lo + u64_mod(draws[cursor], span)
  return val, cursor + 1
end

local function draw_pick(draws, cursor, items)
  local n = #items
  if n == 0 then
    return "", cursor
  end
  local idx = u64_mod(draws[cursor], n) + 1
  return items[idx], cursor + 1
end

local function draw_chance_bp(draws, cursor, bp)
  local ok = u64_mod(draws[cursor], 10000) < bp
  return ok, cursor + 1
end

local function sag_root()
  if DATA and DATA.world and DATA.world.survey_and_galaxy then
    return DATA.world.survey_and_galaxy
  end
  return {}
end

local function compute_survey_rate_inner(sv, ship_cap, skill_bp, funding_mult_bp)
  local base = sv.base_daily_rate_bp or 700
  local s_bp = math.max(sv.min_ship_cap_bp or 5000, ship_cap)
  local k_bp = math.max(sv.min_skill_bp or 5000, skill_bp)
  local f_bp = math.max(10000, funding_mult_bp)
  local r1 = (base * s_bp) // 10000
  local r2 = (r1 * k_bp) // 10000
  local r3 = (r2 * f_bp) // 10000
  return CTX.clamp(r3, sv.min_daily_rate_bp or 250, sv.max_daily_rate_bp or 5000)
end

-- 1. 深空勘探三档报价与委托工期/费用核算 (`evaluate_survey_quotes_and_order`)
function M.evaluate_survey_quotes_and_order(ctx)
  local sv = sag_root().survey or {}
  local tiers = sv.tiers or {}
  local has_beacon = ctx.has_astral_beacon == true
  local ship_cap = ctx.ship_cap_bp or (sv.initial_ship_cap_bp or 10000)
  local skill_bp = ctx.crew_skill_bp or (sv.initial_crew_skill_bp or 10000)

  local function fee_for_base_cr(base_cr)
    local raw = base_cr * 1000
    if has_beacon then
      local disc = CTX.mul_bp(raw, sv.astral_beacon_fee_mult_bp or 6000)
      return math.max((sv.astral_beacon_min_fee_cr or 10) * 1000, disc)
    end
    return raw
  end

  if (ctx.op or "quotes") == "quotes" then
    local keys = { "standard", "expedited", "royal_rush" }
    local defaults = {
      standard = { label_zh = "标准测绘", base_fee_cr = 40, funding_mult_bp = 10000 },
      expedited = { label_zh = "加急勘探", base_fee_cr = 100, funding_mult_bp = 16000 },
      royal_rush = { label_zh = "皇家特快", base_fee_cr = 200, funding_mult_bp = 24000 },
    }
    local out = {}
    for i = 1, #keys do
      local k = keys[i]
      local t = tiers[k] or defaults[k]
      local fee_milli = fee_for_base_cr(t.base_fee_cr or 40)
      local mult_bp = t.funding_mult_bp or 10000
      local rate_bp = compute_survey_rate_inner(sv, ship_cap, skill_bp, mult_bp)
      local est_days = (10000 + rate_bp - 1) // math.max(1, rate_bp)
      out[i] = {
        tier = k,
        label_zh = t.label_zh or k,
        fee_milli = fee_milli,
        funding_mult_bp = mult_bp,
        daily_rate_bp = rate_bp,
        est_days = est_days,
      }
    end
    return { quotes = out }
  else
    local req = ctx.tier or "standard"
    if req == "" then
      req = "standard"
    end
    local t = tiers[req]
    if t == nil then
      return { valid_tier = false }
    end
    local extra_cap = (sv.extra_funding_cap_cr or 500) * 1000
    local extra_milli = math.min(extra_cap, math.max(0, ctx.extra_funding_milli or 0))
    local extra_boost = math.min(
      sv.extra_boost_cap_bp or 8000,
      (extra_milli * (sv.extra_boost_num or 16)) // 1000
    )
    local mult_bp = math.min(
      sv.max_funding_mult_bp or 32000,
      (t.funding_mult_bp or 10000) + extra_boost
    )
    local base_fee_milli = fee_for_base_cr(t.base_fee_cr or 40)
    local total_fee_milli = base_fee_milli + extra_milli
    local rate_bp = compute_survey_rate_inner(sv, ship_cap, skill_bp, mult_bp)
    local est_days = (10000 + rate_bp - 1) // math.max(1, rate_bp)
    return {
      valid_tier = true,
      tier_key = req,
      tier_label = t.label_zh or req,
      funding_mult_bp = mult_bp,
      total_fee_milli = total_fee_milli,
      daily_rate_bp = rate_bp,
      est_days = est_days,
    }
  end
end

-- 2. 蓝图测绘能力评分公式 (`compute_blueprint_survey_capability`)
function M.compute_blueprint_survey_capability(ctx)
  local sv = sag_root().survey or {}
  local bc = sv.blueprint_capability or {}
  local base_bp = bc.base_bp or 10500
  local max_bp = bc.max_bp or 18000
  local dv_bonus = math.min(
    bc.dv_cap_bp or 3000,
    math.max(0, (ctx.delta_v_milli or 0) - (bc.dv_floor_milli or 3500)) // math.max(1, bc.dv_div or 2)
  )
  local accel_bonus = math.min(
    bc.accel_cap_bp or 1500,
    math.max(0, (ctx.accel_milli or 0) - (bc.accel_floor_milli or 1200)) // math.max(1, bc.accel_div or 2)
  )
  local ew_bonus = math.min(
    bc.ew_cap_bp or 1500,
    math.max(0, ctx.ew_power_bp or 0) // math.max(1, bc.ew_div or 2)
  )
  local rel_bonus = math.min(
    bc.rel_cap_bp or 1500,
    math.max(0, (ctx.reliability_bp or 0) - (bc.rel_floor_bp or 8000)) // math.max(1, bc.rel_div or 2)
  )
  return {
    capability_bp = CTX.clamp(base_bp + dv_bonus + accel_bonus + ew_bonus + rel_bonus, base_bp, max_bp),
  }
end

local function classify_terrain_inner(cd, cls, elev_bp, sea_bp, temp_c, moist_bp, vulc_bp)
  if cls == "gas_giant" then
    return "gas_vortex"
  elseif cls == "molten" then
    if elev_bp < (cd.molten_rift_elev_bp or 4600) or vulc_bp >= (cd.molten_rift_vulcan_bp or 8200) then
      return "volcanic_rift"
    end
    return "highland_mesa"
  elseif cls == "barren" or cls == "asteroid" then
    if elev_bp >= (cd.barren_alpine_elev_bp or 7200) then
      return "alpine_mountains"
    elseif elev_bp >= (cd.barren_mesa_elev_bp or 5000) then
      return "highland_mesa"
    end
    return "barren_crater"
  elseif cls == "toxic" then
    if elev_bp >= (cd.toxic_alpine_elev_bp or 7000) then
      return "alpine_mountains"
    elseif elev_bp < (cd.toxic_rift_elev_bp or 3600) then
      return "volcanic_rift"
    end
    return "highland_mesa"
  end

  if sea_bp > 0 and elev_bp < sea_bp then
    if temp_c <= (cd.sea_freeze_temp_deci_c or -140) then
      return "glacial_ice"
    end
    if (sea_bp - elev_bp) <= (cd.coastal_shelf_max_depth_bp or 1450) then
      return "coastal_shelf"
    end
    return "deep_ocean"
  end

  local above_sea = math.max(0, elev_bp - sea_bp)
  if above_sea >= (cd.alpine_above_sea_bp or 3700) or elev_bp >= (cd.alpine_abs_elev_bp or 8400) then
    if temp_c <= (cd.alpine_freeze_temp_deci_c or -120) then
      return "glacial_ice"
    end
    return "alpine_mountains"
  end
  if above_sea >= (cd.mesa_above_sea_bp or 2550) or elev_bp >= (cd.mesa_abs_elev_bp or 7300) then
    if temp_c <= (cd.glacial_temp_deci_c or -130) then
      return "frozen_tundra"
    end
    return "highland_mesa"
  end

  if temp_c <= (cd.glacial_temp_deci_c or -130) then
    return "glacial_ice"
  elseif temp_c <= (cd.boreal_temp_max_deci_c or 20) then
    if moist_bp >= (cd.boreal_forest_moist_bp or 5800) and temp_c >= (cd.boreal_forest_min_temp_deci_c or -30) then
      return "temperate_forest"
    end
    return "frozen_tundra"
  elseif temp_c <= (cd.temperate_temp_max_deci_c or 195) then
    if moist_bp < (cd.temperate_desert_moist_bp or 2600) then
      return "arid_desert"
    elseif moist_bp < (cd.temperate_savanna_moist_bp or 4600) then
      return "savanna_grass"
    elseif moist_bp < (cd.temperate_plains_moist_bp or 6700) then
      return "fertile_plains"
    end
    return "temperate_forest"
  else
    if moist_bp < (cd.tropical_desert_moist_bp or 2700) then
      return "arid_desert"
    elseif moist_bp < (cd.tropical_savanna_moist_bp or 5200) then
      return "savanna_grass"
    elseif moist_bp < (cd.tropical_plains_moist_bp or 7100) then
      return "fertile_plains"
    end
    return "rainforest"
  end
end

-- 3. 行星板块、气候、12 球面分区生态分类与产出阻尼聚合 (`evaluate_planet_surface`)
function M.evaluate_planet_surface(ctx)
  local ps = sag_root().planet_surface or {}
  local pclasses = ps.planet_classes or {}
  local tmods = ps.terrain_base_mods_bp or {}
  local cd = ps.classification_and_damping or {}
  local seeds = ps.fib12_seeds_mrad or {}
  local dirs = ps.region_directions or {}

  local cls = ctx.planet_class or "barren"
  local habitable = ctx.habitable == true
  local draws = ctx.rng_draws or {}
  local cur = 1

  local lf = "cratered_rock"
  local cl = "barren_vacuum"
  local plate_count = 8
  local sea_bp = 0
  local temp_c = 0
  local moist_bp = 0
  local clouds_bp = 0
  local ice_bp = 0
  local tilt_deg = 100
  local vulc_bp = 3000
  local has_ring = false

  if cls == "continental" then
    local cfg = pclasses.continental or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "continents", "twin_continents", "pangaea", "archipelago", "inland_sea" })
    cl, cur = draw_pick(draws, cur, cfg.climates or { "temperate_humid", "oceanic_mild", "tropical_lush", "savanna_warm", "boreal_cold" })
    local t_lo, t_hi, m_lo, m_hi = 100, 175, 4800, 7200
    if cl == "tropical_lush" then
      t_lo, t_hi, m_lo, m_hi = 175, 240, 6200, 8400
    elseif cl == "oceanic_mild" then
      t_lo, t_hi, m_lo, m_hi = 115, 185, 6000, 8000
    elseif cl == "savanna_warm" then
      t_lo, t_hi, m_lo, m_hi = 155, 225, 3600, 5600
    elseif cl == "boreal_cold" then
      t_lo, t_hi, m_lo, m_hi = 45, 115, 4400, 6600
    end
    temp_c, cur = draw_range(draws, cur, t_lo, t_hi)
    moist_bp, cur = draw_range(draws, cur, m_lo, m_hi)
    if lf == "archipelago" then
      sea_bp, cur = draw_range(draws, cur, 5800, 7100)
    elseif lf == "pangaea" then
      sea_bp, cur = draw_range(draws, cur, 4200, 5400)
    elseif lf == "inland_sea" then
      sea_bp, cur = draw_range(draws, cur, 4600, 5900)
    else
      sea_bp, cur = draw_range(draws, cur, 4800, 6400)
    end
    local c_jit
    c_jit, cur = draw_range(draws, cur, -600, 700)
    clouds_bp = CTX.clamp(trunc_div(moist_bp * 72, 100) + c_jit, 2200, 7200)
    local i_jit
    i_jit, cur = draw_range(draws, cur, -300, 400)
    ice_bp = CTX.clamp((230 - temp_c) * 18 + i_jit, 500, 4200)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 14)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 60, cfg.tilt_max or 310)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 2800, cfg.vulcan_max or 6600)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 700)
  elseif cls == "ocean" then
    local cfg = pclasses.ocean or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "archipelago", "inland_sea", "twin_continents" })
    cl, cur = draw_pick(draws, cur, cfg.climates or { "oceanic_mild", "tropical_lush", "temperate_humid" })
    if cl == "tropical_lush" then
      temp_c, cur = draw_range(draws, cur, 185, 255)
    elseif cl == "temperate_humid" then
      temp_c, cur = draw_range(draws, cur, 105, 175)
    else
      temp_c, cur = draw_range(draws, cur, 125, 200)
    end
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 7200, cfg.moist_max or 9400)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 7100, cfg.sea_max or 8700)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 4400, cfg.cloud_max or 7600)
    ice_bp = CTX.clamp((230 - temp_c) * 16, 400, 3600)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 13)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 50, cfg.tilt_max or 290)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 3200, cfg.vulcan_max or 7000)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 900)
  elseif cls == "tropical" or cls == "gaia" then
    local cfg = pclasses.tropical or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "continents", "archipelago", "twin_continents" })
    cl = cfg.climate or "tropical_lush"
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or 185, cfg.temp_max or 265)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 6800, cfg.moist_max or 9200)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 4800, cfg.sea_max or 6600)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 4200, cfg.cloud_max or 7400)
    ice_bp, cur = draw_range(draws, cur, cfg.ice_min or 300, cfg.ice_max or 1400)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 9, cfg.plate_max or 14)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 40, cfg.tilt_max or 220)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 2600, cfg.vulcan_max or 5800)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 1000)
  elseif cls == "savanna" then
    local cfg = pclasses.savanna or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "continents", "pangaea", "inland_sea" })
    cl = cfg.climate or "savanna_warm"
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or 185, cfg.temp_max or 275)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 2800, cfg.moist_max or 4900)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 2400, cfg.sea_max or 4400)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 1800, cfg.cloud_max or 4000)
    ice_bp, cur = draw_range(draws, cur, cfg.ice_min or 200, cfg.ice_max or 1200)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 13)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 80, cfg.tilt_max or 320)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 3400, cfg.vulcan_max or 6500)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 600)
  elseif cls == "arid" or cls == "desert" then
    local cfg = pclasses[cls] or pclasses.arid or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "rift_canyons", "pangaea", "inland_sea" })
    if cls == "desert" then
      cl = cfg.climate or "scorching_desert"
    else
      cl, cur = draw_pick(draws, cur, cfg.climates or { "arid_steppe", "scorching_desert" })
    end
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or 205, cfg.temp_max or 330)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 1400, cfg.moist_max or 3100)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 700, cfg.sea_max or 2500)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 600, cfg.cloud_max or 2400)
    ice_bp, cur = draw_range(draws, cur, cfg.ice_min or 0, cfg.ice_max or 700)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 13)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 90, cfg.tilt_max or 340)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 4200, cfg.vulcan_max or 7600)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 700)
  elseif cls == "tundra" or cls == "arctic" or cls == "frozen" then
    local cfg = pclasses[cls] or pclasses.tundra or {}
    if cls == "frozen" then
      lf = cfg.landform or "ice_shell"
    else
      lf, cur = draw_pick(draws, cur, cfg.landforms or { "continents", "rift_canyons", "inland_sea" })
    end
    cl = cfg.climate or "boreal_cold"
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or -120, cfg.temp_max or 45)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 2600, cfg.moist_max or 5600)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 3200, cfg.sea_max or 5500)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 1800, cfg.cloud_max or 4800)
    ice_bp, cur = draw_range(draws, cur, cfg.ice_min or 3200, cfg.ice_max or 5600)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 12)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 100, cfg.tilt_max or 380)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 2800, cfg.vulcan_max or 6200)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 1600)
  elseif cls == "alpine" then
    local cfg = pclasses.alpine or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "rift_canyons", "continents" })
    cl = cfg.climate or "boreal_cold"
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or -40, cfg.temp_max or 85)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 3400, cfg.moist_max or 5800)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 2400, cfg.sea_max or 4400)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 2600, cfg.cloud_max or 5200)
    ice_bp, cur = draw_range(draws, cur, cfg.ice_min or 2600, cfg.ice_max or 4800)
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 10, cfg.plate_max or 14)
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 80, cfg.tilt_max or 320)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 6400, cfg.vulcan_max or 9200)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 800)
  elseif cls == "molten" then
    local cfg = pclasses.molten or {}
    lf = cfg.landform or "magma_crust"
    cl = cfg.climate or "volcanic_torrid"
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 10, cfg.plate_max or 14)
    sea_bp = 0
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or 1800, cfg.temp_max or 4200)
    moist_bp = 0
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 1600, cfg.cloud_max or 4400)
    ice_bp = 0
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 20, cfg.tilt_max or 260)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 8000, cfg.vulcan_max or 9800)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 500)
  elseif cls == "gas_giant" then
    local cfg = pclasses.gas_giant or {}
    lf = cfg.landform or "gas_bands"
    cl = cfg.climate or "gas_storm"
    plate_count = cfg.plate_fixed or 8
    sea_bp = 0
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or -1450, cfg.temp_max or -350)
    moist_bp = 0
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 8800, cfg.cloud_max or 10000)
    ice_bp = 0
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 30, cfg.tilt_max or 360)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 4000, cfg.vulcan_max or 8500)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 5800)
  elseif cls == "toxic" then
    local cfg = pclasses.toxic or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "rift_canyons", "cratered_rock" })
    cl = cfg.climate or "toxic_haze"
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 12)
    sea_bp, cur = draw_range(draws, cur, cfg.sea_min or 500, cfg.sea_max or 2800)
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or 450, cfg.temp_max or 1850)
    moist_bp, cur = draw_range(draws, cur, cfg.moist_min or 1500, cfg.moist_max or 4500)
    clouds_bp, cur = draw_range(draws, cur, cfg.cloud_min or 6500, cfg.cloud_max or 9200)
    ice_bp = 0
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 30, cfg.tilt_max or 300)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 5200, cfg.vulcan_max or 8400)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 800)
  else
    local cfg = pclasses.barren or {}
    lf, cur = draw_pick(draws, cur, cfg.landforms or { "cratered_rock", "rift_canyons" })
    cl = cfg.climate or "barren_vacuum"
    plate_count, cur = draw_range(draws, cur, cfg.plate_min or 8, cfg.plate_max or 11)
    sea_bp = 0
    temp_c, cur = draw_range(draws, cur, cfg.temp_min or -950, cfg.temp_max or 250)
    moist_bp = 0
    clouds_bp = 0
    ice_bp = 0
    tilt_deg, cur = draw_range(draws, cur, cfg.tilt_min or 10, cfg.tilt_max or 300)
    vulc_bp, cur = draw_range(draws, cur, cfg.vulcan_min or 2000, cfg.vulcan_max or 5500)
    has_ring, cur = draw_chance_bp(draws, cur, cfg.ring_chance_bp or 1200)
  end

  local macro_lon
  macro_lon, cur = draw_range(draws, cur, -3140, 3140)
  local regions = {}
  local sum_agri = 0
  local sum_min = 0
  local sum_en = 0
  local sum_hab = 0
  local mod_jit = cd.mod_jitter_bp or 350

  for idx = 1, 12 do
    local sp = seeds[idx] or { 0, 0 }
    local lat_mrad = sp[1] or 0
    local lon_mrad = sp[2] or 0
    local abs_lat_bp = CTX.clamp((math.abs(lat_mrad) * 10000) // 1571, 0, 10000)
    local dlon = math.abs(lon_mrad - macro_lon)
    if dlon > 3142 then
      dlon = math.max(0, 6283 - dlon)
    end

    local lf_bias = 0
    if lf == "pangaea" then
      lf_bias = 1800 - trunc_div(dlon * 3400, 3142)
    elseif lf == "twin_continents" then
      local d2 = math.abs(dlon - 1571)
      lf_bias = 1400 - trunc_div(d2 * 2600, 1571)
    elseif lf == "inland_sea" then
      lf_bias = trunc_div(abs_lat_bp - 4500, 3)
    elseif lf == "archipelago" then
      local jb
      jb, cur = draw_range(draws, cur, -1400, 2200)
      lf_bias = -900 + jb
    elseif lf == "rift_canyons" then
      local jb
      jb, cur = draw_range(draws, cur, -2000, 1800)
      lf_bias = 900 + jb
    end

    local has_spike
    has_spike, cur = draw_chance_bp(draws, cur, (vulc_bp // 2) + 800)
    local spike = 0
    if has_spike then
      spike, cur = draw_range(draws, cur, 900, 2400)
    end
    local raw_elev
    raw_elev, cur = draw_range(draws, cur, 1600, 8200)
    local elev_bp = CTX.clamp(raw_elev + lf_bias + spike, 200, 9800)

    local lat_drop = (abs_lat_bp * (220 + (tilt_deg // 3))) // 10000
    local elev_above = math.max(0, elev_bp - sea_bp)
    local lapse = (elev_above * 115) // 10000
    local t_jit
    t_jit, cur = draw_range(draws, cur, -35, 35)
    local reg_temp = CTX.clamp(temp_c + 110 - lat_drop - lapse + t_jit, -2000, 4800)

    local itcz = 0
    if abs_lat_bp < 2400 then
      itcz = 900
    end
    local sub_dry = 0
    if abs_lat_bp >= 2600 and abs_lat_bp <= 5400 then
      sub_dry = -850
    end
    local rain_shadow = 0
    if elev_above > 2800 then
      rain_shadow = -700
    elseif elev_bp < sea_bp then
      rain_shadow = 1100
    end
    local reg_moist = 0
    if moist_bp > 0 then
      local m_jit
      m_jit, cur = draw_range(draws, cur, -1100, 1100)
      reg_moist = CTX.clamp(moist_bp + itcz + sub_dry + rain_shadow + m_jit, 200, 9800)
    end

    local terrain = classify_terrain_inner(cd, cls, elev_bp, sea_bp, reg_temp, reg_moist, vulc_bp)
    local tm = tmods[terrain] or {}
    local ja, ju, jm, je
    ja, cur = draw_range(draws, cur, -mod_jit, mod_jit)
    ju, cur = draw_range(draws, cur, -mod_jit, mod_jit)
    jm, cur = draw_range(draws, cur, -mod_jit, mod_jit)
    je, cur = draw_range(draws, cur, -mod_jit, mod_jit)

    local agri_mod = CTX.clamp((tm.agri_bp or 10000) + ja, 5500, 13200)
    local urban_mod = CTX.clamp((tm.urban_bp or 10000) + ju, 6000, 13000)
    local min_mod = CTX.clamp((tm.mineral_bp or 10000) + jm, 7000, 14000)
    local en_mod = CTX.clamp((tm.energy_bp or 10000) + je, 7500, 13500)

    sum_agri = sum_agri + agri_mod
    sum_min = sum_min + min_mod
    sum_en = sum_en + en_mod
    if habitable then
      sum_hab = sum_hab + (tm.habitability_bp or 4800)
    end

    regions[idx] = {
      direction_zh = dirs[idx] or "",
      terrain = terrain,
      seed_lat_mrad = lat_mrad,
      seed_lon_mrad = lon_mrad,
      elevation_bp = elev_bp,
      temp_deci_c = reg_temp,
      moisture_bp = reg_moist,
      agri_mod_bp = agri_mod,
      urban_mod_bp = urban_mod,
      mineral_mod_bp = min_mod,
    }
  end

  local damp_num = cd.damp_num or 65
  local damp_den = math.max(1, cd.damp_den or 100)
  local min_y = cd.min_yield_bp or 8800
  local max_y = cd.max_yield_bp or 11400

  local function damp_yield(total)
    local avg = trunc_div(total, 12)
    local damped = 10000 + trunc_div((avg - 10000) * damp_num, damp_den)
    return CTX.clamp(damped, min_y, max_y)
  end

  local hab_bp = 0
  if habitable then
    hab_bp = CTX.clamp(sum_hab // 12, cd.min_hab_bp or 3500, cd.max_hab_bp or 10000)
  end

  return {
    landform = lf,
    climate = cl,
    plate_count = plate_count,
    sea_level_bp = sea_bp,
    mean_temp_deci_c = temp_c,
    moisture_bp = moist_bp,
    cloud_cover_bp = clouds_bp,
    ice_cap_bp = ice_bp,
    axial_tilt_deci_deg = tilt_deg,
    vulcanism_bp = vulc_bp,
    has_ring = has_ring,
    agri_yield_bp = damp_yield(sum_agri),
    mineral_yield_bp = damp_yield(sum_min),
    energy_yield_bp = damp_yield(sum_en),
    habitability_bp = hab_bp,
    regions = regions,
  }
end

-- 4. 星系生成参数、生态区最大城区上限与资源公平性（离散度与基尼系数）校验 (`evaluate_galaxy_params_and_fairness`)
function M.evaluate_galaxy_params_and_fairness(ctx)
  local gal = sag_root().galaxy or {}
  local op = ctx.op or "params"

  if op == "params" then
    local n = math.max(0, ctx.system_count or 48)
    local feas = gal.feasibility or {}
    local brackets = feas.brackets or { { 23, 0 }, { 39, 3 }, { 59, 4 }, { 89, 6 }, { 9999, 7 } }
    local max_emp = 7
    for i = 1, #brackets do
      local b = brackets[i]
      if n <= b[1] then
        max_emp = b[2]
        break
      end
    end
    local min_hops = feas.min_hops_40_plus or 5
    if n < 40 then
      min_hops = feas.min_hops_below_40 or 4
    end

    local cv = gal.canvas or {}
    local arms = cv.large_spiral_arms or 4
    if n < (cv.small_galaxy_cutoff or 40) then
      arms = cv.small_spiral_arms or 3
    end
    local target_edges = (n * (cv.target_edge_ratio_num or 285)) // math.max(1, cv.target_edge_ratio_den or 200)

    return {
      max_empires = max_emp,
      min_capital_hops = min_hops,
      spiral_arms = arms,
      target_edges = target_edges,
    }
  else
    -- fairness gate: per-basic-resource spread <= max_per_res_spread_bp AND composite Gini <= max_gini_bp
    local fair = gal.fairness or {}
    local scores = ctx.empire_res_scores or {}
    local k = #scores
    if k <= 1 then
      return { valid = true, max_spread_bp = 0, gini_bp = 0, passes = true }
    end

    local max_spread_bp = 0
    for r_i = 1, 3 do
      local sum = 0
      for e = 1, k do
        sum = sum + (scores[e][r_i] or 0)
      end
      local mean = sum // k
      if mean <= 0 then
        return { valid = false, max_spread_bp = 10000, gini_bp = 10000, passes = false }
      end
      for e = 1, k do
        local v = scores[e][r_i] or 0
        local sp = (math.abs(v - mean) * 10000) // mean
        if sp > max_spread_bp then
          max_spread_bp = sp
        end
      end
    end

    local wts = fair.composite_weights or { 3, 3, 2 }
    local comp = {}
    local comp_sum = 0
    for e = 1, k do
      local s = scores[e]
      local c = math.max(0, (s[1] or 0) * (wts[1] or 3) + (s[2] or 0) * (wts[2] or 3) + (s[3] or 0) * (wts[3] or 2))
      comp[e] = c
      comp_sum = comp_sum + c
    end

    local gini_bp = 0
    if comp_sum > 0 then
      local diff_sum = 0
      for a = 1, k do
        for b = 1, k do
          diff_sum = diff_sum + math.abs(comp[a] - comp[b])
        end
      end
      gini_bp = CTX.clamp((diff_sum * 10000) // (2 * k * comp_sum), 0, 10000)
    end

    local max_allowed_spread = fair.max_per_res_spread_bp or 800
    local max_allowed_gini = fair.max_gini_bp or 300
    local passes = (max_spread_bp <= max_allowed_spread) and (gini_bp <= max_allowed_gini)
    return {
      valid = true,
      max_spread_bp = max_spread_bp,
      gini_bp = gini_bp,
      passes = passes,
    }
  end
end

return M
