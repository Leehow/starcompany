-- StarCompany V2 社会科学实证对比与九维制度蓝图诊断规则 (`scripts/v2/society/studies_and_institutions.lua`)
-- 严守纯整数零浮点、零 `pairs`、零隐藏真值读取（仅消费公开观测与已结算样本！）。

local M = {}

local function div0(num, den)
  if den == 0 then
    return 0
  end
  if num < 0 then
    return -((-num) // den)
  end
  return num // den
end

local function clamp(v, lo, hi)
  if v < lo then return lo end
  if v > hi then return hi end
  return v
end

-- 根据公开轴向配置、已挂载方法质量和基础运行能力，计算制度蓝图预览诊断卡（零隐藏真值！）
function M.evaluate_institution_preview(ctx)
  local cfg = DATA.society.institutional_engineering
  local rr = cfg.reliability_rules
  local scale = rr.scale_bp or 10000
  local domain_id = ctx.domain or "research_and_talent"
  local dom = cfg.domains[domain_id]
  if not dom then
    return {
      ok = false,
      headline_zh = "未知制度业务域",
      red_zh = "所选业务域未在规则库中定义。",
      green_zh = "",
      amber_zh = "",
      white_zh = "",
      series_reliability_bp = 0,
      bottleneck_link_id = "",
      bottleneck_reason_zh = "业务域无效",
    }
  end

  local links = ctx.link_previews or {}
  local series_bp = scale
  local worst_bp = scale + 1
  local worst_id = ""
  local worst_zh = "各执行环节完整"
  local missing_cnt = 0

  for i = 1, #links do
    local lk = links[i]
    local rel = clamp(lk.reliability_bp or 0, 0, scale)
    series_bp = div0(series_bp * rel, scale)
    if rel < worst_bp then
      worst_bp = rel
      worst_id = lk.link_id or ""
      worst_zh = lk.bottleneck_zh or lk.label_zh or ""
    end
    if lk.method_missing then
      missing_cnt = missing_cnt + 1
    end
  end

  local unbounded = ctx.has_unbounded_liability or false
  local audit_gap = ctx.audit_gap_bp or 0
  local green_zh = "理论九维结构自洽，可投入试点积累各环节真实执行经验。"
  local red_zh = ""
  local amber_zh = ""
  local white_zh = "当前预演仅基于公开行政能力与方法质量；民众真实行为响应须经试点或对照实验验证。"

  if unbounded then
    amber_zh = "当前采用连带问责，最大敞口无法封顶，禁止直接进入带止损上限的财政试点。"
  elseif missing_cnt > 0 then
    red_zh = "缺少 " .. tostring(missing_cnt) .. " 项关键组织方法，最薄弱环节：" .. worst_zh
    amber_zh = "制度仍可强行颁布或试行，但缺失环节将在真实运行中按串联概率暴露对应失效风险。"
  elseif audit_gap > 1500 then
    amber_zh = "当前激励/分配组合对监督要求较高，建议持续投入经济学与政治学以提升独立审计质量。"
  else
    amber_zh = "各关键执行环节已挂载配套方法，串联初始可靠度 " .. tostring(series_bp // 100) .. "%，将随真实执行量稳步成熟。"
  end

  return {
    ok = true,
    headline_zh = (dom.label_zh or domain_id) .. " · 串联初始可靠度 " .. tostring(series_bp // 100) .. "%",
    green_zh = green_zh,
    red_zh = red_zh,
    amber_zh = amber_zh,
    white_zh = white_zh,
    series_reliability_bp = series_bp,
    bottleneck_link_id = worst_id,
    bottleneck_reason_zh = worst_zh,
  }
end

-- 根据多学派已结算的公开实证样本，生成零心算对比结论（不读任何隐藏参数）
function M.summarize_competing_study(ctx)
  local arms = ctx.arms or {}
  local best_qual_idx = 0
  local best_qual = -1000000
  local best_qty_idx = 0
  local best_qty = -1000000

  for i = 1, #arms do
    local a = arms[i]
    local q = a.quality_effect_bp or 0
    local n = a.quantity_effect_bp or 0
    if q > best_qual then
      best_qual = q
      best_qual_idx = i
    end
    if n > best_qty then
      best_qty = n
      best_qty_idx = i
    end
  end

  if best_qual_idx == 0 then
    return {
      winner_school_id = "",
      summary_zh = "本次实验未形成有效分组样本，请增加实验周期或经费后重测。",
    }
  end

  local wq = arms[best_qual_idx]
  local wn = arms[best_qty_idx]
  local summary = "实证结论：" .. (wq.label_zh or wq.school_id) .. "在有效创新/质量上表现最佳（"
    .. tostring(div0(best_qual, 100)) .. "% ± " .. tostring(div0(wq.quality_half_width_bp or 0, 100)) .. "%）"
  if best_qty_idx ~= best_qual_idx and wn then
    summary = summary .. "；" .. (wn.label_zh or wn.school_id) .. "虽然报名规模增长更高（"
      .. tostring(div0(best_qty, 100)) .. "%），但质量转化显著偏低，存在明显逆向选择分化。"
  else
    summary = summary .. "，且规模与质量同步占优，可直接一键导入制度蓝图台。"
  end

  return {
    winner_school_id = wq.school_id or "",
    summary_zh = summary,
  }
end

return M
