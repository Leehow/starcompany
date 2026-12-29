-- StarCompany V2 四大文明飞升相变轨道与因果反噬危机评估脚本 (`scripts/v2/society/ascension.lua`)
-- 纯整数确定性 Lua 5.4（禁浮点、`pairs`、`OP_SETUPVAL`）。
-- 每月每政权 1 次跨 FFI 调用，读取 `DATA.society.compact_and_ascension.ascension_rules` 与 `ascension_routes`。

local M = {}

local function clamp_bp(v)
  return CTX.clamp(v, 0, 10000)
end

function M.evaluate_polity_ascension_month(ctx)
  local rules = DATA.society.compact_and_ascension.ascension_rules
  local routes_cfg = DATA.society.compact_and_ascension.ascension_routes
  local practices_cfg = DATA.society.practices_and_strata.practices
  local str = DATA.society.practices_and_strata.strata_rules

  local order = rules.route_order or { "silicon_forge", "bio_evolution", "noosphere_resonance", "cosmopolitan_ark" }
  local min_adopt = rules.min_practice_adoption_bp or 1200
  local bb_min_layers = rules.blowback_min_layers or 2
  local bb_min_tag_pct = rules.blowback_min_tag_pct or 85
  local bb_min_mat_pct = rules.blowback_min_material_pct or 45
  local bb_gen_offset = rules.blowback_min_corp_gen_offset or 1
  local bb_min_resist = rules.blowback_min_resist_bp or 3200
  local bb_res_offset = rules.blowback_resist_offset_bp or 2500
  local bb_res_div = math.max(1, rules.blowback_resist_divisor or 10)
  local bb_gain_cap = rules.blowback_monthly_gain_cap_bp or 450
  local bb_decay = rules.blowback_monthly_decay_bp or 120
  local bb_post_div = math.max(1, rules.blowback_post_trigger_div or 2)
  local rumor_div = math.max(1, rules.rumor_threshold_div or 2)

  -- 将原始物理指标换算为四条飞升轨道的真实物质承载度（零占位常数！）
  local k_div = math.max(1, str.machinery_intensity_k_divisor or 25)
  local avg_mach_bp = clamp_bp(math.max(0, ctx.avg_mach_k_raw or 0) // k_div)
  local ai_ref = math.max(1, str.ai_cores_ref_milli_per_planet or 15000)
  local avg_ai_bp = clamp_bp((math.max(0, ctx.avg_ai_cores_milli or 0) * 10000) // ai_ref)
  local sil_mach_w = rules.silicon_material_mach_weight_bp or 6000
  local sil_ai_w = rules.silicon_material_ai_weight_bp or 4000
  local silicon_mat_bp = clamp_bp(((avg_mach_bp * sil_mach_w) + (avg_ai_bp * sil_ai_w)) // 10000)
  local avg_lit_bp = clamp_bp(ctx.avg_lit_bp or 0)
  local avg_media_bp = clamp_bp(ctx.avg_media_afford_bp or 0)
  local food_ref = math.max(1, str.food_surplus_ref_milli_per_planet or 25000)
  local avg_food_bp = clamp_bp((math.max(0, ctx.avg_food_stock_milli or 0) * 10000) // food_ref)
  local paladins = math.max(0, ctx.paladin_regiments or 0)

  local bio_food_w = rules.bio_material_food_weight_bp or 6000
  local bio_pal_step = rules.bio_material_paladin_per_regiment_bp or 800
  local bio_mat_bp = clamp_bp(((avg_food_bp * bio_food_w) // 10000) + (paladins * bio_pal_step))

  local noo_lit_w = rules.noosphere_material_lit_weight_bp or 5000
  local noo_med_w = rules.noosphere_material_media_weight_bp or 5000
  local noo_mat_bp = clamp_bp(((avg_lit_bp * noo_lit_w) + (avg_media_bp * noo_med_w)) // 10000)

  local month = ctx.month or 0
  local corp_gens = ctx.corp_gens_by_frontier or {}
  local pr_stats = ctx.practice_stats or {}
  local cur_states = ctx.current_states or {}

  local out_routes = {}
  for r_idx = 1, #order do
    local route_id = order[r_idx]
    local rc = routes_cfg[route_id]
    if rc then
      local label_zh = rc.label_zh or route_id
      local req_layers = rc.required_layers or 3
      local min_tag_cov = rc.min_tag_coverage_bp or 16000
      local min_mat_cov = rc.min_material_intensity_bp or 4000
      local min_frontier = rc.min_corp_frontier or "fire_control_supercomputing"
      local min_gen = rc.min_corp_gen or 4
      local sust_req = rc.sustained_months_required or 12
      local blowback_th = rc.blowback_trigger_bp or 7500
      local wild_faction = rc.wild_faction or ""
      local cooldown = rc.cooldown_months or 48

      local layers_seen = {}
      local layers_count = 0
      local tag_cov_sum = 0
      local max_resist = 0

      for i = 1, #pr_stats do
        local ps = pr_stats[i]
        local pdef = practices_cfg[ps.base_practice_id]
        local tags = pdef and pdef.ascension_tags or nil
        local matched = false
        if tags then
          for t = 1, #tags do
            if tags[t] == route_id then
              matched = true
              break
            end
          end
        end
        if matched then
          local elig = pdef and pdef.eligibility or ""
          local eff_x = ps.mean_x_bp or 0
          if elig == "capital_crown" or elig == "capital_firms" then
            eff_x = ps.capital_x_bp or eff_x
          end
          local mr = ps.max_r_bp or 0
          if mr > max_resist then
            max_resist = mr
          end
          if eff_x >= min_adopt then
            local ly = ps.layer or ""
            if ly ~= "" and not layers_seen[ly] then
              layers_seen[ly] = true
              layers_count = layers_count + 1
            end
            tag_cov_sum = tag_cov_sum + eff_x
          end
        end
      end

      -- Label-free matured institutional engineering signal contribution (closes B5 item #5!)
      local inst_sig = ctx.institutional_signals
      if inst_sig then
        local inst_bp = inst_sig[route_id] or 0
        local enacted_n = inst_sig.enacted_domains or 0
        if inst_bp > 0 then
          tag_cov_sum = tag_cov_sum + inst_bp
          local inst_layers = enacted_n
          if inst_layers > req_layers then inst_layers = req_layers end
          if inst_layers > layers_count then
            layers_count = inst_layers
          end
        end
      end

      local mat_cov = silicon_mat_bp
      if route_id == "cosmopolitan_ark" then
        mat_cov = avg_lit_bp
      elseif route_id == "bio_evolution" then
        mat_cov = bio_mat_bp
      elseif route_id == "noosphere_resonance" then
        mat_cov = noo_mat_bp
      end

      local corp_gen = corp_gens[min_frontier] or 1
      local blockers = {}
      local b_idx = 0
      if layers_count < req_layers then
        b_idx = b_idx + 1
        blockers[b_idx] = "需跨越 " .. tostring(req_layers) .. " 层思潮共振（当前 " .. tostring(layers_count) .. " 层）"
      end
      if tag_cov_sum < min_tag_cov then
        b_idx = b_idx + 1
        blockers[b_idx] = "对应思潮集群累积不足（" .. tostring(tag_cov_sum) .. "/" .. tostring(min_tag_cov) .. " bp）"
      end
      if mat_cov < min_mat_cov then
        b_idx = b_idx + 1
        blockers[b_idx] = "物质/产业承载不足（" .. tostring(mat_cov) .. "/" .. tostring(min_mat_cov) .. " bp）"
      end
      if corp_gen < min_gen then
        b_idx = b_idx + 1
        blockers[b_idx] = "母国巨企前沿未达 Gen." .. tostring(min_gen) .. "（当前 Gen." .. tostring(corp_gen) .. "）"
      end

      local prev = cur_states[route_id] or {}
      local sust = prev.sustained_months or 0
      local eligible = prev.eligible == true
      local bb = prev.blowback_pressure_bp or 0
      local stage = prev.crisis_stage or "dormant"
      local last_cm = prev.last_crisis_month or -1

      local emit_hook = false
      if b_idx == 0 then
        sust = sust + 1
        if sust >= sust_req and not eligible then
          eligible = true
          emit_hook = true
        end
      else
        if sust > 0 then
          sust = sust - 1
        end
        if sust == 0 then
          eligible = false
        end
      end

      local req_bb_tag = (min_tag_cov * bb_min_tag_pct) // 100
      local req_bb_mat = (min_mat_cov * bb_min_mat_pct) // 100
      local req_bb_gen = math.max(2, min_gen - bb_gen_offset)
      if layers_count >= bb_min_layers
        and tag_cov_sum >= req_bb_tag
        and mat_cov >= req_bb_mat
        and corp_gen >= req_bb_gen
        and max_resist >= bb_min_resist
      then
        local delta = math.min(bb_gain_cap, math.max(0, (max_resist - bb_res_offset) // bb_res_div))
        bb = math.min(10000, bb + delta)
      else
        bb = math.max(0, bb - bb_decay)
      end

      local off_cooldown = (last_cm < 0) or ((month - last_cm) >= cooldown)
      local emit_intent = false
      if wild_faction ~= "" and bb >= blowback_th and off_cooldown then
        stage = "outbreak_intent_queued"
        last_cm = month
        bb = bb // bb_post_div
        emit_intent = true
      elseif bb >= (blowback_th // rumor_div) and stage == "dormant" then
        stage = "rumor"
      end

      out_routes[#out_routes + 1] = {
        route_id = route_id,
        label_zh = label_zh,
        covered_layers = layers_count,
        tag_coverage_bp = tag_cov_sum,
        material_coverage_bp = mat_cov,
        blockers_zh = blockers,
        sustained_months = sust,
        sustained_months_required = sust_req,
        eligible = eligible,
        blowback_pressure_bp = bb,
        blowback_trigger_bp = blowback_th,
        crisis_stage = stage,
        last_crisis_month = last_cm,
        wild_faction = wild_faction,
        emit_hook = emit_hook,
        emit_intent = emit_intent,
      }
    end
  end

  return { routes = out_routes }
end

return M
