-- StarCompany V2 社会科学院只读沙盒预判、三级试点归因与四色白话诊断卡生成 (`scripts/v2/society/academy.lua`)
-- 仅接收公开观察数据，严禁读取隐藏真值，纯整数确定性 Lua 5.4。

local M = {}

function M.build_pilot_preview_card(ctx)
  local eco = DATA.society.practices_and_strata.ecology_rules
  local label_zh = ctx.practice_label_zh or "候选社会实践"
  local media_cover_bp = CTX.clamp(ctx.media_cover_bp or 5000, 0, 10000)
  local resist_bp = CTX.clamp(ctx.expected_resist_bp or 1500, 0, 10000)
  local resistor = ctx.primary_resistor or "none"
  local skilled_gap = ctx.skilled_shortage_persons or 0
  local months = ctx.months or 3
  local is_war = ctx.at_war == true
  local planet_count = ctx.operational_planets or 1

  local est_hi_mult = eco.pilot_est_hi_mult_bp or 15500
  local est_hi_add = eco.pilot_est_hi_min_add or 50
  local resist_high = eco.pilot_resist_high_bp or 3500
  local resist_mid = eco.pilot_resist_mid_bp or 1800
  local media_warn = eco.pilot_media_warn_bp or 5500
  local cross_min = eco.pilot_cross_planet_min_count or 4

  local est_lo = math.max(0, (skilled_gap * media_cover_bp * (10000 - resist_bp)) // 200000000)
  local est_hi = math.max(est_lo + est_hi_add, (est_lo * est_hi_mult) // 10000)

  local green_zh = "预计在 " .. tostring(months) .. " 个月试点期内提升目标实践履约并缓解人才/效率瓶颈（情景范围 +" .. tostring(est_lo) .. "–" .. tostring(est_hi) .. " 人等效产能）"
  local red_zh = "当前未见明显阶层抵制"
  if resist_bp >= resist_high then
    red_zh = "预计遭遇强抵制（" .. tostring(resist_bp // 100) .. "%，主要受损方：" .. resistor .. "），推广可能停滞或引发怨恨"
  elseif resist_bp >= resist_mid then
    red_zh = "存在局部利益摩擦（" .. tostring(resist_bp // 100) .. "%，相关方：" .. resistor .. "），建议考虑嫁接修订条款"
  end

  local amber_zh = "物质与典籍承载充足，可顺畅试运行"
  if media_cover_bp < media_warn then
    amber_zh = "资讯典籍/配套供给仅覆盖约 " .. tostring(media_cover_bp // 100) .. "%，试点中后期可能停招或降速"
  end

  local white_zh = "建议采用单星分区对照（20% 特区 vs 80% 基线），免疫跨星价格混杂"
  local evidence_grade = "within_planet_split"
  if is_war then
    white_zh = "当前处于战时，市场价格与兵员流动可能干扰对照，结论将标注为描述性证据"
    evidence_grade = "descriptive_only"
  elseif planet_count >= cross_min then
    white_zh = "疆域已达 " .. tostring(planet_count) .. " 星，可选低溢出对照星跑跨星差分，长期结构演化取决于后续税政与商路"
    evidence_grade = "cross_planet_matched"
  end

  return {
    headline_zh = label_zh .. " · " .. tostring(months) .. " 个月试点预演",
    green_zh = green_zh,
    red_zh = red_zh,
    amber_zh = amber_zh,
    white_zh = white_zh,
    evidence_grade = evidence_grade,
    est_gain_lo = est_lo,
    est_gain_hi = est_hi,
    suggest_graft = resist_bp >= (eco.pilot_graft_suggest_resist_bp or 2000),
    suggest_media_share_bp = eco.pilot_media_boost_suggest_bp or 4500,
  }
end

function M.build_compact_preview_card(ctx)
  local cmp = DATA.society.compact_and_ascension.compact_rules
  local max_pref = cmp.max_preferred_pool_bp or 4500
  local high_th = cmp.preview_high_accept_cap_bp or 3000
  local mid_th = cmp.preview_mid_accept_cap_bp or 1800
  local inst_m = cmp.sweetener_installment_months or 12

  local cap = math.min(max_pref, math.max(0, ctx.preferred_pool_cap_bp or 0))
  local invite_count = ctx.invite_count or 0
  local sweet_total = math.max(0, ctx.sweetener_total_cr or 0)

  local band = "公开历史推演：偏低接受区间（< 35% 粗区间，建议提高优先分红池或分期安家金）"
  if cap >= high_th then
    band = "公开历史推演：高概率获多数封臣接受（65%–90% 粗区间，正式签发方获实盘答复）"
  elseif cap >= mid_th then
    band = "公开历史推演：中等接受区间（35%–65% 粗区间，高产封地贵族可能观望）"
  end

  return {
    headline_zh = "首都核心-边缘特许契约预演（优先分红池 " .. tostring(cap) .. " bp）",
    green_zh = "首都特许行业集中高附加值产出与零距离衰减税基，外围保持低工资原料供给",
    red_zh = "外围封地居民购买力与教育转化将长期受压，对邻国启蒙/平等思潮抵抗力脆弱",
    amber_zh = "本次邀约 " .. tostring(invite_count) .. " 位受益人，" .. tostring(inst_m) .. " 期分期安家金总额约 " .. tostring(sweet_total) .. " Cr",
    white_zh = "若首都航道遭封锁，首都生产、贵族分红与外围就业将同步中断并可能催化地下同盟",
    evidence_grade = "scenario_band",
    acceptance_band_zh = band,
  }
end

return M
