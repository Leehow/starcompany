//! Compact, token-efficient Agent & terminal renderers for authoritative `SeatView` snapshots.
//!
//! Strict invariant: ZERO game calculation in CLI — every number, efficiency, GDP, balance,
//! and price comes verbatim from Rust `sc-core` via `sc-server`.

use serde_json::Value;

fn s<'a>(v: &'a Value, ptr: &str) -> &'a str {
    v.pointer(ptr).and_then(Value::as_str).unwrap_or("-")
}

fn f(v: &Value, ptr: &str) -> f64 {
    v.pointer(ptr).and_then(Value::as_f64).unwrap_or(0.0)
}

fn i(v: &Value, ptr: &str) -> i64 {
    v.pointer(ptr).and_then(Value::as_i64).unwrap_or(0)
}

fn b(v: &Value, ptr: &str) -> bool {
    v.pointer(ptr).and_then(Value::as_bool).unwrap_or(false)
}

fn fmt_bp(bp: i64) -> String {
    format!("{:.1}%", (bp as f64) / 100.0)
}

fn fmt_pop(persons: i64) -> String {
    let a = persons.abs();
    if a >= 100_000_000 {
        format!("{:.2}亿", (persons as f64) / 100_000_000.0)
    } else if a >= 10_000 {
        format!("{:.1}万", (persons as f64) / 10_000.0)
    } else if a >= 1_000 {
        format!("{:.1}k", (persons as f64) / 1_000.0)
    } else {
        persons.to_string()
    }
}

fn stage_str(stage: &Value) -> String {
    if let Some(st) = stage.as_str() {
        return st.to_string();
    }
    if let Some(m) = stage.pointer("/colony/months_left").and_then(Value::as_i64) {
        return format!("colony({m}m)");
    }
    "unknown".to_string()
}

pub fn render_state(snap: &Value, section: &str) -> String {
    let view = snap.get("view").unwrap_or(snap);
    let clock = snap.get("clock").unwrap_or(&Value::Null);
    let role = if snap.pointer("/seat/kind").and_then(Value::as_str) == Some("corp")
        || view.pointer("/seat/kind").and_then(Value::as_str) == Some("corp")
    {
        "corp"
    } else {
        "lord"
    };

    let mut out = String::new();
    let date = s(snap, "/date");
    let day = i(snap, "/day");
    let rev = i(snap, "/rev");
    let room_id = s(snap, "/room_id");
    let paused = b(clock, "/paused");
    let speed = i(clock, "/effective_speed");
    let lord_conn = b(clock, "/lord_connected");
    let corp_conn = b(clock, "/corp_connected");
    let lord_ai = b(clock, "/lord_is_ai");
    let corp_ai = b(clock, "/corp_is_ai");

    out.push_str(&format!(
        "=== ROOM {room_id} | role={role} | {date} (day {day}, rev {rev}) | clock={} {speed}x | lord={}/{} corp={}/{} ===\n",
        if paused { "PAUSED" } else { "RUNNING" },
        if lord_conn { "UI" } else { "off" },
        if lord_ai { "AI" } else { "human" },
        if corp_conn { "UI" } else { "off" },
        if corp_ai { "AI" } else { "human" },
    ));

    if let Some(hud) = view.get("hud_pulse").and_then(|raw|
        serde_json::from_value::<sc_core::v2::projection::ViewHudPulse>(raw.clone()).ok()) {
        for k in hud.kpis {
            let context = match k.id.as_str() {
                "cash" => "c_safe ",
                "treasury" => "月净 ",
                "population" => "年化 ",
                "fleet" => "兵员 ",
                _ => "",
            };
            out.push_str(&format!("{} [{}] {} {context}{}\n", k.label, k.id, k.value_text, k.delta_text));
        }
        for a in hud.alerts {
            out.push_str(&format!("{:?} [{}] {} → {}/{} {} {}\n", a.severity, a.id, a.title,
                a.target.domain, a.target.subtab, a.target.focus.map(|f| format!("{}/{}", f.kind, f.id)).unwrap_or_default(),
                a.target.lens.unwrap_or_default()));
        }
    }
    if let Some(reason) = view.get("game_over_reason").and_then(Value::as_str) {
        out.push_str(&format!("!!! GAME OVER: {reason}\n"));
    }

    if matches!(section, "summary" | "contracts" | "charter" | "workshops" | "shipyard" | "blueprints" | "all") {
        if let Some(cards) = view.pointer("/fiscal/demos").and_then(Value::as_array) {
            for card in cards {
                out.push_str(&format!("Showcase {card}\n"));
            }
            if role == "corp" {
                if let Some(quotes)=view.pointer("/fiscal/demo_quotes") {
                    out.push_str(&format!("Demonstrator quotes {quotes}\n"));
                }
                if let Some(trials) = view.pointer("/fiscal/demo_trials") {
                    out.push_str(&format!("Demonstrators (blueprint → ready day) {trials}\n"));
                }
                out.push_str("build_demonstrator blueprint_id=<id> | showcase_blueprint blueprint_id=<id> audience=<lord|houses|foreign|all|withdraw> price=<credits> lead_days=<days>\n");
            }
        }
    }
    if matches!(section,"summary"|"all"|"corp"|"workshops"|"shipyard"|"logistics"|"planets"|"contracts"|"fleets"|"military"|"science"|"map"|"society"|"academy"|"rd") {
        render_orders(&mut out,view,role);
    }
    match section {
        "summary" => render_summary(&mut out, view, role),
        "map" | "galaxy" | "systems" => render_map(&mut out, view),
        "planets" => render_planets(&mut out, view),
        "court" | "parliament" | "regime" => render_court(&mut out, view),
        "society" | "ideology" | "council" | "academy" => render_society(&mut out, view),
        "fiscal" | "markets" | "tariffs" => render_markets(&mut out, view),
        "fleets" | "military" => render_fleets(&mut out, view),
        "contracts" | "charter" => render_contracts(&mut out, view),
        "corp" => render_corp(&mut out, view),
        "science" | "rd" | "patents" => render_corp_science(&mut out, view),
        "workshops" | "shipyard" | "blueprints" => render_corp_workshops(&mut out, view),
        "logistics" | "supply" | "warehouses" => render_corp_logistics(&mut out, view),
        "diplomacy" => render_diplomacy(&mut out, view),
        "tutorial" => render_tutorial(&mut out, view),
        "logs" => render_logs(&mut out, view),
        _ => {
            render_summary(&mut out, view, role);
            out.push('\n');
            if role == "corp" {
                render_corp_science(&mut out, view);
                out.push('\n');
                render_corp_workshops(&mut out, view);
                out.push('\n');
                render_corp_logistics(&mut out, view);
                out.push('\n');
                render_markets(&mut out, view);
            } else {
                render_planets(&mut out, view);
                out.push('\n');
                render_markets(&mut out, view);
            }
        }
    }
    out
}

fn render_orders(out: &mut String, view: &Value, role: &str) {
    fn rows<'a>(v: &'a Value, path: &str) -> impl Iterator<Item = &'a Value> {
        v.pointer(path)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }
    if role == "corp" {
        for j in rows(view, "/corp/infra_build_queue") {
            out.push_str(&format!(
                "施工 {} {}/{}天 ETA {}天 可退 {:.3} Cr | cancel_corp_infra_build job_id={}\n",
                s(j, "/label_zh"),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                i(j, "/eta_days"),
                f(j, "/refundable"),
                s(j, "/id")
            ));
        }
        for j in rows(view, "/corp/shipyard_jobs") {
            out.push_str(&format!(
                "{}{}\n",
                if b(j, "/can_cancel") {
                    "cancel_ship_build job_id="
                } else {
                    "已签约 · 不可单方撤单 "
                },
                s(j, "/id")
            ));
        }
        for c in rows(view, "/corp/science/components")
            .filter(|c| s(c, "/stage/state") == "bench_testing")
        {
            out.push_str(&format!(
                "cancel_component_bench_test component_id={} 剩{}天\n",
                s(c, "/id"),
                i(c, "/stage/days_left")
            ));
        }
    } else {
        for p in collect_all_planets(view) {
            for j in rows(p, "/queue").chain(rows(p, "/civic_queue")) {
                let id = s(j, "/id");
                if let Some(refund) = p["construction_refunds"].get(id) {
                    out.push_str(&format!("施工 剩{}/{}月 可退 {} Cr | cancel_planet_construction planet_id={} job_id={}\n",
                        i(j,"/months_left"),i(j,"/total_months"),refund,s(p,"/id"),id));
                }
            }
        }
        for p in rows(view, "/military/pop_pools") {
            for j in rows(p, "/demob_queue") {
                out.push_str(&format!(
                    "复员 {}人 剩{}天 | cancel_demobilization planet_id={} cohort_id={}\n",
                    i(j, "/persons"),
                    i(j, "/days_left"),
                    s(p, "/planet_id"),
                    s(j, "/id")
                ));
            }
            for j in rows(p, "/training_queue") {
                out.push_str(&format!(
                    "{} {}人 {}/{}天 | cancel_ground_training planet_id={} job_id={}\n",
                    s(j, "/label_zh"),
                    i(j, "/persons"),
                    i(j, "/completed_days"),
                    i(j, "/total_days"),
                    s(p, "/planet_id"),
                    s(j, "/id")
                ));
            }
        }
        for j in rows(view, "/fiscal/wonders").filter(|j| !b(j, "/completed")) {
            out.push_str(&format!(
                "cancel_empire_wonder wonder={} 剩{}月\n",
                s(j, "/kind"),
                i(j, "/months_left")
            ));
        }
        for j in rows(view, "/galaxy/systems").filter(|j| j["survey_order"].is_object()) {
            out.push_str(&format!(
                "cancel_survey_expedition system_id={}\n",
                s(j, "/id")
            ));
        }
        for j in rows(view, "/society/surveys").filter(|j| !b(j, "/completed")) {
            out.push_str(&format!(
                "cancel_social_survey survey_id={}\n",
                s(j, "/survey_id")
            ));
        }
        for j in rows(view, "/military/vanguard/recruit_queue") {
            out.push_str(&format!(
                "试炼 {} {}/{}天 可退 {:.1} Cr | cancel_vanguard_recruit job_id={}\n",
                s(j, "/custom_name"),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                f(j, "/refundable"),
                s(j, "/job_id")
            ));
        }
        for j in rows(view, "/military/vanguard/forge_queue") {
            out.push_str(&format!(
                "单兵研造 {} {}/{}天 可退 {:.1} Cr | cancel_wargear_job job_id={}\n",
                s(j, "/label_zh"),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                f(j, "/refundable"),
                s(j, "/job_id")
            ));
        }
        for j in rows(view, "/military/vanguard/refit_queue") {
            out.push_str(&format!(
                "战甲换装 {} {}/{}天 | cancel_vanguard_refit job_id={}\n",
                s(j, "/warrior_name"),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                s(j, "/job_id")
            ));
        }
        for j in rows(view, "/military/vanguard/revival_queue") {
            out.push_str(&format!(
                "英雄复活 {} 成功率{} {}/{}天 可退 {:.1} Cr | cancel_vanguard_revival job_id={}\n",
                s(j, "/warrior_name"),
                fmt_bp(i(j, "/success_chance_bp")),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                f(j, "/refundable"),
                s(j, "/job_id")
            ));
        }
    }
    if role == "corp" {
        for j in rows(view, "/corp/vanguard_workshop/forge_queue") {
            out.push_str(&format!(
                "巨企单兵研造 {} {}/{}天 可退 {:.1} Cr | cancel_wargear_job job_id={}\n",
                s(j, "/label_zh"),
                i(j, "/completed_days"),
                i(j, "/total_days"),
                f(j, "/refundable"),
                s(j, "/job_id")
            ));
        }
    }
    for j in rows(view, "/timed_ops") {
        let cmd = s(j, "/cancel_command");
        let arg = match cmd {
            "cancel_system_claim" => format!("system_id={}", s(j, "/target_id")),
            "cancel_colonization" => format!("planet_id={}", s(j, "/target_id")),
            "cancel_science_probe" => format!("probe_id={}", s(j, "/job_id")),
            "cancel_imperial_dispatch" => format!("dispatch_id={}", s(j, "/job_id")),
            "cancel_institution_rollout" => format!("runtime_id={}", s(j, "/job_id")),
            _ => format!("job_id={}", s(j, "/job_id")),
        };
        out.push_str(&format!(
            "在途工单 {} {}/{}天 可退 {:.1} Cr | {cmd} {arg}\n",
            s(j, "/label_zh"),
            i(j, "/completed_days"),
            i(j, "/total_days"),
            f(j, "/refundable")
        ));
    }
    for t in rows(view, "/contracts/tenders")
        .filter(|t| matches!(s(t, "/status"), "open" | "corp_quoted"))
    {
        if role == "lord" {
            out.push_str(&format!("cancel_rfq contract_id={}\n", s(t, "/id")));
        } else if s(t, "/corp_quote_seller_id") == s(view, "/corp/id") {
            out.push_str(&format!("withdraw_rfq_quote contract_id={}\n", s(t, "/id")));
        }
    }
}

fn find_player_polity(view: &Value) -> Option<&Value> {
    view.get("polities")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|p| b(p, "/is_player_lord")))
}

fn collect_all_planets(view: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    if let Some(systems) = view.pointer("/galaxy/systems").and_then(Value::as_array) {
        for sy in systems {
            if let Some(pls) = sy.get("planets").and_then(Value::as_array) {
                for p in pls {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn render_watch(out: &mut String, sh: &Value, cut: &Value) {
    out.push_str(&format!(
        "  [WATCH] ship_id={} crew={}/{} marines={}/{} civilians={}/{}\n",
        s(sh, "/id"),
        i(cut, "/staff_assigned_total"),
        i(cut, "/staff_required_total"),
        i(cut, "/marine_persons"),
        i(cut, "/marine_capacity_total"),
        i(cut, "/civilian_persons"),
        i(cut, "/civilian_capacity_total")
    ));
    for cell in cut["cells"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "    #{} {} crew={}/{} {} {}/{}\n",
            i(cell, "/cell_id"),
            s(cell, "/fitout_label_zh"),
            i(cell, "/staff_assigned_persons"),
            i(cell, "/staff_required_persons"),
            s(cell, "/embark_role_zh"),
            i(cell, "/embark_assigned_persons"),
            i(cell, "/embark_capacity_persons")
        ));
    }
    for blk in sh
        .pointer("/interior_refit/blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if b(blk, "/locked_core") {
            continue;
        }
        let options = blk["compatible_fitouts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|pair| pair[0].as_str())
            .collect::<Vec<_>>();
        out.push_str(&format!(
            "    refit anchor={} options={}\n",
            i(blk, "/anchor_cell"),
            options.join("|")
        ));
    }
    for opt in cut["embark_options"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "    embark_ground_forces ship_id={} planet_id={} unit_kind={} heads={}\n",
            s(sh, "/id"),
            s(opt, "/planet_id"),
            s(opt, "/unit_kind"),
            i(opt, "/heads")
        ));
    }
}

fn render_summary(out: &mut String, view: &Value, role: &str) {
    // --- [lord-social-science] ---
    if let Some(soc) = view.get("society").filter(|v| v.is_object()) {
        let title = s(soc, "/sovereign_grand_title_zh");
        let regime = s(soc, "/emergent_regime_zh");
        if title != "-" && !title.is_empty() {
            out.push_str(&format!(
                "[SOVEREIGN] {title} | 涌现政体={regime} | 活神={} | 议会={} | {}\n",
                b(soc, "/living_deity_proclaimed"),
                b(soc, "/has_parliament"),
                s(soc, "/active_compact_summary_zh"),
            ));
        }
    }
    // --- [p4c-rebellion-parliament] ---
    if let Some(rp) = view.get("regime_and_parliament").filter(|v| v.is_object()) {
        let regent = rp.get("regent_house_name").and_then(Value::as_str).unwrap_or("-");
        out.push_str(&format!(
            "Regime {} ({}) | title={} | house={} | turmoil={} puppet={} regent={} (coups={} purged={} strongman={}) | crisis={} | open_procurement={} (yard_pref_cap={})\n",
            s(rp, "/regime_label_zh"),
            s(rp, "/regime"),
            s(rp, "/ruler_title_zh"),
            s(rp, "/dynasty_name"),
            s(rp, "/turmoil_stage"),
            b(rp, "/puppet_monarch_active"),
            regent,
            i(rp, "/turmoil_coup_count"),
            i(rp, "/purged_houses_count"),
            i(rp, "/strongman_consolidations"),
            b(rp, "/legitimacy_crisis"),
            b(rp, "/open_procurement_mandate"),
            fmt_bp(i(rp, "/imperial_yard_preference_cap_bp")),
        ));
    }
    // --- [p5a-swarm-multicorp] ---
    if let Some(vs) = view.get("void_swarm").filter(|v| v.is_object()) {
        let stg = s(vs, "/stage");
        if stg != "dormant" {
            out.push_str(&format!(
                "[VOID SWARM] {} ({stg}) | threat={} hops={} | waves={} fleets={} ships={} (ripper={} acid={} leviathan={}) | hives={} biomass={}/{} ({}%) | devoured={} kills={}\n",
                s(vs, "/stage_label_zh"),
                fmt_bp(i(vs, "/viewer_threat_bp")),
                i(vs, "/viewer_nearest_hops"),
                i(vs, "/brood_waves_spawned"),
                i(vs, "/active_brood_fleets"),
                i(vs, "/active_brood_ships"),
                i(vs, "/ripper_count"),
                i(vs, "/acid_spitter_count"),
                i(vs, "/leviathan_count"),
                vs.get("hive_system_ids").and_then(Value::as_array).map_or(0, Vec::len),
                i(vs, "/hive_biomass_units"),
                i(vs, "/next_wave_biomass_threshold"),
                i(vs, "/next_wave_progress_pct"),
                i(vs, "/planets_devoured"),
                i(vs, "/brood_ships_destroyed_by_civs"),
            ));
        }
    }
    if let Some(h) = view.pointer("/fiscal/exchange") { out.push_str(&format!("Exchange {} shares, founder {} | {}\n",h["total"],h["control"],h["choices"])); out.push_str(&format!("Owners {} | Houses {} | Tax right {} | Land {}\n",h["positions"],h["families"],h["right"],h["districts"])); }
    if let Some(rows)=view.pointer("/fiscal/exchange/nobles").and_then(Value::as_array){ for r in rows {out.push_str(&format!("Noble {} {} | planet {} | wealth {} | income {} | firms {}\n",r["name"],r["rank"],r["planet"],r["net_worth"],r["monthly_income"],r["firm_count"]));} }
    if let Some(p) = view.pointer("/fiscal/policy").filter(|p| p.is_object()) {
        if let Some(sentiment) = p.get("sentiment").filter(|v| v.is_object()) {
            out.push_str(&format!(
                "War support {} | today {:+} bp | target {} | homeland_threatened={} | defense_limit={} Cr (drawn={} Cr x{}, reason={})\n",
                fmt_bp(i(p, "/support_bp")),
                i(sentiment, "/change_bp"),
                fmt_bp(i(sentiment, "/target_bp")),
                b(p, "/homeland_threatened"),
                p["defense_limit"],
                p.get("defense_credit_drawn").unwrap_or(&Value::from(0)),
                i(p, "/defense_credit_draws"),
                s(p, "/defense_credit_reason"),
            ));
        }
        if let Some(previews) = p.get("previews").and_then(Value::as_array) {
            let parts: Vec<String> = previews
                .iter()
                .map(|pv| {
                    format!(
                        "{}(net={:+.1}Cr,corp={:+.1}Cr,ship={:+}bp,life={:+}bp,fat={:+}bp)",
                        s(pv, "/mode"),
                        f(pv, "/treasury_net_delta"),
                        f(pv, "/corp_profit_delta"),
                        i(pv, "/ship_cost_delta_bp"),
                        i(pv, "/living_price_delta_bp"),
                        i(pv, "/projected_max_fatigue_delta_bp"),
                    )
                })
                .collect();
            out.push_str(&format!("Policy previews: {}\n", parts.join(" | ")));
        }
        if let Some(planets) = p.get("planets").and_then(Value::as_object) {
            for (pid, pr) in planets {
                let drivers: Vec<String> = pr
                    .get("top_drivers")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|d| {
                                let arr2 = d.as_array()?;
                                Some(format!("{}:{}bp", arr2.first()?.as_str()?, arr2.get(1)?.as_i64()?))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "  planet_fatigue {pid}: fat={}bp stage={} risk={}bp pp_loss={}bp cas={}/{} birth_trend={} rec={}m sec={:.1}/{:.1}Cr drivers=[{}]\n",
                    i(pr, "/fatigue_bp"),
                    s(pr, "/stage"),
                    i(pr, "/risk_bp"),
                    i(pr, "/purchasing_power_loss_bp"),
                    i(pr, "/last_monthly_casualties"),
                    i(pr, "/cumulative_casualties"),
                    fmt_bp(i(pr, "/birth_trend_bp")),
                    i(pr, "/recovery_months_est"),
                    f(pr, "/paid"),
                    f(pr, "/need"),
                    drivers.join(","),
                ));
            }
        }
        out.push_str(&format!("Economic policy mode={} applied_month={} custom={} | set_economic_policy mode=peace|mobilization|war security=<credits> defense_credit=false\n",
            s(p, "/active/mode"), i(p, "/applied_month"), b(p, "/custom")));
    }
    if let Some(wars) = view.pointer("/fiscal/active_wars").and_then(Value::as_array) {
        for w in wars {
            let hint = if b(w, "/can_switch_goal") {
                format!(" | set_war_goal target_polity={} goal=annex|vassalize", s(w, "/other_polity"))
            } else {
                String::new()
            };
            out.push_str(&format!(
                "[WAR] vs {} | initiator={} start_day={} | my_goal={} enemy_goal={} | home_safe={} counter_off={} occ_own={} occ_enemy={}{hint}\n",
                s(w, "/other_polity"),
                s(w, "/initiator"),
                i(w, "/start_day"),
                s(w, "/my_goal"),
                s(w, "/enemy_goal"),
                b(w, "/defender_homeland_safe"),
                b(w, "/defender_counter_offensive"),
                i(w, "/occupied_own_systems"),
                i(w, "/occupied_enemy_systems"),
            ));
        }
    }
    if let Some(m) = view.pointer("/fiscal/mobilization").filter(|m|m.is_object()) {
        out.push_str(&format!("Freight & household finance {m} | set_payroll_plan tax_bp={} monthly_offer={} | issue_war_bond amount=<credits>\n",m["tax_bp"],m["monthly_offer"]));
    }
    if let Some(bank) = view.pointer("/fiscal/bank") { out.push_str(&format!("Bank {bank}\n")); }
    if let Some(pol) = find_player_polity(view) {
        let used = i(pol, "/direct_domain_used");
        let lim = i(pol, "/direct_domain_limit");
        let over_flag = if used > lim { " [OVER DOMAIN LIMIT!]" } else { "" };
        out.push_str(&format!(
            "[LORD] {} ({}) | credits={:.1} | domain={}/{}{} | systems={} | planets={} | pop={} | troops={} | warships={} | city_tax={:.1}/m | corp_tax={:.1}/m | tariff={:.1}/m\n",
            s(pol, "/name"),
            s(pol, "/id"),
            f(pol, "/treasury"),
            used,
            lim,
            over_flag,
            i(pol, "/owned_system_count"),
            i(pol, "/operational_planet_count"),
            fmt_pop(i(pol, "/total_population") * 1_000_000),
            fmt_pop(i(pol, "/total_military_persons")),
            i(pol, "/warship_count"),
            f(view, "/fiscal/last_city_consumption_tax"),
            f(view, "/fiscal/last_domestic_corp_tax"),
            f(view, "/fiscal/last_monthly_tariff_revenue"),
        ));
    }

    if let Some(corp) = view.get("corp").filter(|v| !v.is_null()) {
        out.push_str(&format!(
            "[CORP] {} ({}) | cash={:.1} | bays={}/{} | wf={} | doctrine={} | patents={} | bonds={:.0} | smug={}/{} | wages_due={:.1} | div_due={:.1} | receivership={}\n",
            s(corp, "/name"),
            s(corp, "/id"),
            f(corp, "/cash"),
            corp.get("shipyard_jobs").and_then(Value::as_array).map_or(0, Vec::len),
            i(corp, "/shipyard_bays"),
            fmt_bp(i(corp, "/workforce_eff_bp")),
            s(corp, "/doctrine"),
            i(corp, "/patent_count"),
            f(corp, "/corp_bonds_issued"),
            s(corp, "/smuggling_level"),
            fmt_bp(i(corp, "/smuggling_heat_bp")),
            f(corp, "/wages_payable"),
            f(corp, "/dividend_payable"),
            b(corp, "/receivership_active"),
        ));
    }

    if let Some(ui_ext) = view
        .get("ui_ext")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty())
    {
        if let Ok(compact) = serde_json::to_string(ui_ext) {
            out.push_str(&format!("[UI-EXT] {compact}\n"));
        }
    }

    // Actionable alerts for Agents
    if role == "lord" {
        if let Some(ag) = view.get("survey_agency").filter(|v| !v.is_null()) {
            let ships_n = ag.get("ships").and_then(Value::as_array).map_or(0, Vec::len);
            let orders = ag.get("orders").and_then(Value::as_array);
            let orders_n = orders.map_or(0, Vec::len);
            out.push_str(&format!(
                "[SURVEY AGENCY] {} | cash={:.1} | ships={} | skill={} | completed={} | active_orders={} | pending_yard={}\n",
                s(ag, "/name"),
                f(ag, "/cash"),
                ships_n,
                fmt_bp(i(ag, "/crew_skill_bp")),
                i(ag, "/completed_surveys"),
                orders_n,
                i(ag, "/pending_shipyard_orders"),
            ));
            if let Some(ords) = orders {
                for ord in ords {
                    out.push_str(&format!(
                        "  survey_order {} sys={}({}) tier={} prog={} rate={}/d eta={}d ship={}{}\n",
                        s(ord, "/id"),
                        s(ord, "/system_id"),
                        s(ord, "/system_name"),
                        s(ord, "/tier"),
                        fmt_bp(i(ord, "/progress_bp")),
                        fmt_bp(i(ord, "/daily_rate_bp")),
                        i(ord, "/eta_days"),
                        ord.get("assigned_ship_name")
                            .and_then(Value::as_str)
                            .unwrap_or("queued"),
                        if b(ord, "/queued") { " [QUEUED]" } else { "" },
                    ));
                }
            }
        }
        if let Some(systems) = view.pointer("/galaxy/systems").and_then(Value::as_array) {
            let surveyable: Vec<&str> = systems
                .iter()
                .filter(|sy| b(sy, "/can_survey"))
                .filter_map(|sy| sy.get("id").and_then(Value::as_str))
                .collect();
            let claimable: Vec<&str> = systems
                .iter()
                .filter(|sy| {
                    s(sy, "/visibility") == "surveyed"
                        && sy.get("owner_polity").is_none_or(Value::is_null)
                })
                .filter_map(|sy| sy.get("id").and_then(Value::as_str))
                .collect();
            out.push_str(&format!(
                "[MAP] surveyed={}/{} | can_survey({}): [{}] | neutral_surveyed({}): [{}]\n",
                i(view, "/galaxy/surveyed_count"),
                i(view, "/galaxy/system_count"),
                surveyable.len(),
                surveyable.iter().take(6).copied().collect::<Vec<_>>().join(", "),
                claimable.len(),
                claimable.iter().take(6).copied().collect::<Vec<_>>().join(", "),
            ));
        }
        let my_id = find_player_polity(view).map(|p| s(p, "/id")).unwrap_or("");
        for p in collect_all_planets(view) {
            if s(p, "/owner_polity") != my_id {
                continue;
            }
            out.push_str(&format!(
                "  planet {} ({}) sys={} stage={} gov={} eff={} gdp={:.0} dist={}/{} bldg={}/{} q={} ai=\"{}\"\n",
                s(p, "/id"),
                s(p, "/name"),
                s(p, "/system_id"),
                stage_str(p.get("stage").unwrap_or(&Value::Null)),
                s(p, "/governance_mode"),
                fmt_bp(i(p, "/direct_rule_eff_bp")),
                f(p, "/economy/monthly_gdp"),
                i(p, "/used_districts"),
                i(p, "/max_districts"),
                i(p, "/used_building_slots"),
                i(p, "/max_building_slots"),
                p.get("queue").and_then(Value::as_array).map_or(0, Vec::len),
                s(p, "/last_ai_note"),
            ));
        }
    } else {
        render_corp(out, view);
    }

    if let Some(logs) = view.get("recent_logs").and_then(Value::as_array) {
        out.push_str("[RECENT LOGS]\n");
        for line in logs.iter().rev().take(6).rev() {
            if let Some(txt) = line.as_str() {
                out.push_str(&format!("  - {txt}\n"));
            }
        }
    }
}

fn render_map(out: &mut String, view: &Value) {
    out.push_str(&format!(
        "[GALAXY MAP] surveyed={}/{} arms={} fold=G{} ({:.1}c cruise, {:.1}c direct_comm, {:.1}c relay) costs: survey={:.0} claim={:.0} colonize={:.0}\n",
        i(view, "/galaxy/surveyed_count"),
        i(view, "/galaxy/system_count"),
        i(view, "/galaxy/spiral_arms"),
        i(view, "/galaxy/fold_gen").max(1),
        (i(view, "/galaxy/fold_cruise_milli_c") as f64) / 1000.0,
        (i(view, "/galaxy/direct_comm_milli_c") as f64) / 1000.0,
        (i(view, "/galaxy/relay_comm_milli_c") as f64) / 1000.0,
        f(view, "/galaxy/survey_cost"),
        f(view, "/galaxy/claim_cost"),
        f(view, "/galaxy/colonize_cost"),
    ));
    if let Some(ag) = view.get("survey_agency").filter(|v| !v.is_null()) {
        let ships = ag.get("ships").and_then(Value::as_array);
        let orders = ag.get("orders").and_then(Value::as_array);
        out.push_str(&format!(
            "  [SURVEY AGENCY] {} | cash={:.1} | skill={} | completed={} | ships={} | orders={}\n",
            s(ag, "/name"),
            f(ag, "/cash"),
            fmt_bp(i(ag, "/crew_skill_bp")),
            i(ag, "/completed_surveys"),
            ships.map_or(0, Vec::len),
            orders.map_or(0, Vec::len),
        ));
        if let Some(sh_arr) = ships {
            for sh in sh_arr {
                out.push_str(&format!(
                    "    ship {} ({}) cap={} origin={} assigned={}\n",
                    s(sh, "/id"),
                    s(sh, "/name"),
                    fmt_bp(i(sh, "/capability_bp")),
                    s(sh, "/origin"),
                    sh.get("assigned_system_id")
                        .and_then(Value::as_str)
                        .unwrap_or("idle"),
                ));
            }
        }
        if let Some(ord_arr) = orders {
            for ord in ord_arr {
                out.push_str(&format!(
                    "    order {} sys={}({}) tier={} prog={} eta={}d ship={}{}\n",
                    s(ord, "/id"),
                    s(ord, "/system_id"),
                    s(ord, "/system_name"),
                    s(ord, "/tier"),
                    fmt_bp(i(ord, "/progress_bp")),
                    i(ord, "/eta_days"),
                    ord.get("assigned_ship_name")
                        .and_then(Value::as_str)
                        .unwrap_or("queued"),
                    if b(ord, "/queued") { " [QUEUED]" } else { "" },
                ));
            }
        }
    }
    if let Some(systems) = view.pointer("/galaxy/systems").and_then(Value::as_array) {
        for sy in systems {
            let vis = s(sy, "/visibility");
            if vis == "unexplored" {
                continue;
            }
            let owner = sy
                .get("owner_polity")
                .and_then(Value::as_str)
                .unwrap_or("neutral");
            let res: Vec<String> = sy
                .get("resource_summary")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|r| format!("{}:{:.0}", s(r, "/resource_id"), f(r, "/total_capacity")))
                        .collect()
                })
                .unwrap_or_default();
            let mut imperial_parts = Vec::new();
            if let Some(tax) = sy.get("monthly_tax").and_then(Value::as_f64) {
                imperial_parts.push(format!("tax={tax:.1}/m"));
            }
            let pop = i(sy, "/total_population_persons");
            if pop > 0 {
                imperial_parts.push(format!("pop={pop}"));
            }
            if let Some(troops) = sy.get("military_persons").and_then(Value::as_i64) {
                if troops > 0 {
                    imperial_parts.push(format!("troops={troops}"));
                }
            }
            let ships = i(sy, "/stationed_ship_count");
            if ships > 0 {
                imperial_parts.push(format!("ships={ships}"));
            }
            let imp_str = if imperial_parts.is_empty() {
                String::new()
            } else {
                format!(" imp=[{}]", imperial_parts.join(" "))
            };
            let ord_str = sy
                .get("survey_order")
                .filter(|v| !v.is_null())
                .map(|ord| {
                    format!(
                        " survey=[{} {} eta={}d{}]",
                        s(ord, "/tier"),
                        fmt_bp(i(ord, "/progress_bp")),
                        i(ord, "/eta_days"),
                        if b(ord, "/queued") { " queued" } else { "" }
                    )
                })
                .unwrap_or_default();
            // --- [gov-charter-dev] ---
            let settle_str = sy
                .get("settle_quote")
                .filter(|v| !v.is_null() && b(v, "/can_settle"))
                .map(|sq| {
                    format!(
                        " settle=[direct={:.0}Cr({}) gov={}..{} feudal_charter=+{:.0}Cr(phys={:.0}Cr,{})]",
                        f(sq, "/direct_total_cost"),
                        fmt_bp(i(sq, "/direct_eff_bp")),
                        fmt_bp(i(sq, "/gov_min_eff_bp")),
                        fmt_bp(i(sq, "/gov_max_eff_bp")),
                        f(sq, "/feudal_charter_fee_to_lord"),
                        f(sq, "/feudal_noble_physical_cost"),
                        fmt_bp(i(sq, "/feudal_eff_bp")),
                    )
                })
                .unwrap_or_default();
            let occ_str = if let Some(occ) = sy.get("occupied_by").and_then(Value::as_str) {
                format!(" occ={occ}")
            } else if let Some(orb) = sy.get("orbital_control_by").and_then(Value::as_str) {
                let st = sy
                    .get("orbital_stance")
                    .and_then(Value::as_str)
                    .unwrap_or("blockade_only");
                format!(" orbital={orb}({st})")
            } else {
                String::new()
            };
            out.push_str(&format!(
                "  {} ({}) vis={} owner={}{} hops={} can_survey={} hab={}{}{}{} res=[{}]\n",
                s(sy, "/id"),
                s(sy, "/name"),
                vis,
                owner,
                occ_str,
                sy.get("capital_hops")
                    .and_then(Value::as_i64)
                    .map(|h| h.to_string())
                    .unwrap_or_else(|| "-".into()),
                b(sy, "/can_survey"),
                i(sy, "/uncolonized_habitable_count"),
                imp_str,
                ord_str,
                settle_str,
                res.join(", "),
            ));
        }
    }
}

fn render_planets(out: &mut String, view: &Value) {
    let my_id = find_player_polity(view).map(|p| s(p, "/id")).unwrap_or("");
    let gov_planets = view.pointer("/governance/planets").and_then(Value::as_array);
    out.push_str("[PLANETS · PURE-CREDIT FISCAL TAX & 8-SECTOR DOMESTIC FIRMS]\n");
    for p in collect_all_planets(view) {
        let owner = p.get("owner_polity").and_then(Value::as_str).unwrap_or("");
        let stg = stage_str(p.get("stage").unwrap_or(&Value::Null));
        if owner != my_id && !(b(p, "/habitable") && stg == "claimed") {
            continue;
        }
        let pgov = gov_planets.and_then(|arr| arr.iter().find(|pg| s(pg, "/planet_id") == s(p, "/id")));
        let can_manage = pgov
            .and_then(|pg| pg.get("lord_can_manage").and_then(Value::as_bool))
            .unwrap_or_else(|| !matches!(s(p, "/governance_mode"), "appointed_gov" | "feudal_fief" | "revolt"));
        let local_tr_str = pgov
            .and_then(|pg| pg.get("local_treasury").and_then(Value::as_f64))
            .map(|v| format!(" local_treasury={v:.2}"))
            .unwrap_or_default();
        let civic_str: Vec<String> = p
            .get("civic_projects")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let lv = v.as_i64().unwrap_or(0);
                        if lv > 0 { Some(format!("{k}:Lv{lv}")) } else { None }
                    })
                    .collect()
            })
            .unwrap_or_default();
        // --- [gov-charter-dev] ---
        let charter_preview_str = {
            let enf_fee = f(p, "/enfeoff_charter_fee_to_lord");
            if enf_fee > 0.0 {
                format!(" enfeoff_charter=+{enf_fee:.0}Cr")
            } else {
                String::new()
            }
        };
        let dr_dev_str = if s(p, "/governance_mode") == "direct_rule" {
            let dev_eff = i(p, "/direct_rule_dev_eff_bp");
            let lag_m = i(p, "/direct_rule_approval_lag_months");
            let fr_bp = i(p, "/direct_rule_build_freight_bp");
            if dev_eff > 0 && (lag_m > 0 || fr_bp > 0 || dev_eff < 10_000) {
                format!(
                    " dev_eff={} build_freight=+{} lag=+{}m",
                    fmt_bp(dev_eff),
                    fmt_bp(fr_bp),
                    lag_m
                )
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        out.push_str(&format!(
            "  {} ({}) sys={} stage={} gov={} manageable={}{}{} eff={}{} admin_est={:.1}Cr | wage={:.1}Cr/100w\n    endowment: min_rem={:.0}/{:.0}(g={}) gas_rem={:.0}/{:.0}(g={}) en_cap={:.0} food_cap={:.0}\n    local_policy: barrier={} pref={} anti_takeover={} focus_rebate={}\n    city_tax_rate={} spend={:.1}Cr -> city_tax={:.1}Cr/m | corp_tax_total={:.1}Cr/m | gdp={:.1}Cr/m | pop={} stability={}\n    civic=[{}] civic_queue={} ai_note=\"{}\"\n",
            s(p, "/id"),
            s(p, "/name"),
            s(p, "/system_id"),
            stg,
            s(p, "/governance_mode"),
            if can_manage { "yes" } else { "no(delegated)" },
            local_tr_str,
            charter_preview_str,
            fmt_bp(i(p, "/direct_rule_eff_bp")),
            dr_dev_str,
            f(p, "/direct_rule_admin_est"),
            f(p, "/local_wage_milli"),
            (f(p, "/endowment/mineral_recoverable") - f(p, "/endowment/mineral_extracted")).max(0.0),
            f(p, "/endowment/mineral_recoverable"),
            fmt_bp(i(p, "/endowment/mineral_grade_bp")),
            (f(p, "/endowment/rare_gas_recoverable") - f(p, "/endowment/rare_gas_extracted")).max(0.0),
            f(p, "/endowment/rare_gas_recoverable"),
            fmt_bp(i(p, "/endowment/rare_gas_grade_bp")),
            f(p, "/endowment/energy_flow_cap"),
            f(p, "/endowment/agri_flow_cap"),
            fmt_bp(i(p, "/industry_policy/import_barrier_bp")),
            fmt_bp(i(p, "/industry_policy/local_preference_bp")),
            b(p, "/anti_takeover_active"),
            p.pointer("/industry_policy/protected_sector")
                .and_then(Value::as_str)
                .unwrap_or("none"),
            fmt_bp(i(p, "/effective_city_consumption_tax_bp")),
            f(p, "/economy/city_consumption_spend"),
            f(p, "/economy/city_consumption_tax"),
            f(p, "/economy/corporate_tax_total"),
            f(p, "/economy/monthly_gdp"),
            fmt_pop(i(p, "/population") * 1_000_000),
            fmt_bp(i(p, "/stability_bp")),
            civic_str.join(", "),
            p.get("civic_queue").and_then(Value::as_array).map_or(0, Vec::len),
            s(p, "/last_ai_note"),
        ));
        if let Some(d) = p.pointer("/economy/demographics").and_then(Value::as_object) {
            let ann_pct = d.get("annualized_natural_bp").and_then(Value::as_i64).unwrap_or(0) as f64 / 100.0;
            let ppm_to_ann = |k: &str| -> f64 {
                d.get(k).and_then(Value::as_i64).unwrap_or(0) as f64 * 12.0 / 10_000.0
            };
            let mat = d.get("last_maturing_persons").and_then(Value::as_i64).unwrap_or(0);
            let exits = d.get("last_exits_persons").and_then(Value::as_i64).unwrap_or(0);
            let mig = d.get("last_migration_persons").and_then(Value::as_i64).unwrap_or(0);
            let net = d.get("net_change_persons").and_then(Value::as_i64).unwrap_or(0);
            out.push_str(&format!(
                "    demographics: working_age_ann={:+.2}%/yr [base={:+.2}% rearing(skill={})={:+.2}% housing(occ={})={:+.2}% food={:+.2}% happy={:+.2}% tax={:+.2}% war(fat={})={:+.2}% | retire({}m)=-{:.2}% mort=-{:.2}% | lag={}m mat=+{} exit=-{} mig={:+} net={:+}]\n",
                ann_pct,
                ppm_to_ann("base_entry_ppm"),
                fmt_bp(d.get("weighted_skill_bp").and_then(Value::as_i64).unwrap_or(0)),
                -ppm_to_ann("rearing_drag_ppm"),
                fmt_bp(d.get("housing_occupancy_bp").and_then(Value::as_i64).unwrap_or(0)),
                ppm_to_ann("housing_effect_ppm"),
                ppm_to_ann("food_effect_ppm"),
                ppm_to_ann("happiness_effect_ppm"),
                ppm_to_ann("city_tax_effect_ppm"),
                fmt_bp(d.get("war_fatigue_bp").and_then(Value::as_i64).unwrap_or(0)),
                -ppm_to_ann("war_fatigue_drag_ppm"),
                d.get("working_career_months").and_then(Value::as_i64).unwrap_or(480),
                ppm_to_ann("retirement_outflow_ppm"),
                ppm_to_ann("excess_mortality_ppm"),
                d.get("lag_months").and_then(Value::as_i64).unwrap_or(24),
                fmt_pop(mat),
                fmt_pop(exits),
                mig,
                net,
            ));
        }
        if let Some(surf) = p.get("surface").and_then(Value::as_object) {
            let temp_c = surf.get("mean_temp_deci_c").and_then(Value::as_i64).unwrap_or(0) as f64 / 10.0;
            out.push_str(&format!(
                "    surface: landform={} climate={} temp={:.1}C sea={} cloud={} ice={} ring={} yield(agri={} min={} en={})\n",
                surf.get("landform").and_then(Value::as_str).unwrap_or("-"),
                surf.get("climate").and_then(Value::as_str).unwrap_or("-"),
                temp_c,
                fmt_bp(surf.get("sea_level_bp").and_then(Value::as_i64).unwrap_or(0)),
                fmt_bp(surf.get("cloud_cover_bp").and_then(Value::as_i64).unwrap_or(0)),
                fmt_bp(surf.get("ice_cap_bp").and_then(Value::as_i64).unwrap_or(0)),
                surf.get("has_ring").and_then(Value::as_bool).unwrap_or(false),
                fmt_bp(surf.get("agri_yield_bp").and_then(Value::as_i64).unwrap_or(10_000)),
                fmt_bp(surf.get("mineral_yield_bp").and_then(Value::as_i64).unwrap_or(10_000)),
                fmt_bp(surf.get("energy_yield_bp").and_then(Value::as_i64).unwrap_or(10_000)),
            ));
        }
        if let Some(firms) = p.get("firms").and_then(Value::as_array) {
            for fm in firms {
                let corp_bp = i(fm, "/ownership/player_corp_bp");
                let parent_bp = i(fm, "/ownership/parent_firm_bp");
                let own_tag = if corp_bp > 5000 {
                    format!("B控股{}%", corp_bp / 100)
                } else if corp_bp > 0 {
                    format!("B参股{}%", corp_bp / 100)
                } else if parent_bp > 0 {
                    format!("集团控股{}%", parent_bp / 100)
                } else {
                    "独立".to_string()
                };
                out.push_str(&format!(
                    "      [{:<14}] {} ({}) scale={:.1} eff={}(+{}) spec={}m cap={:.0} val={:.0} | share={} util={} | rev={:.1} cost={:.1} tax({})={:.1} net={:+.1} cash={:.0} | {} [{}]\n",
                    s(fm, "/sector"),
                    s(fm, "/name"),
                    s(fm, "/id"),
                    f(fm, "/installed_scale"),
                    fmt_bp(i(fm, "/efficiency_bp")),
                    fmt_bp(i(fm, "/learning_bonus_bp")),
                    i(fm, "/specialization_months"),
                    f(fm, "/capital_stock"),
                    f(fm, "/valuation"),
                    fmt_bp(i(fm, "/last_sales_share_bp")),
                    fmt_bp(i(fm, "/last_utilization_bp")),
                    f(fm, "/last_revenue"),
                    f(fm, "/last_input_cost"),
                    fmt_bp(i(fm, "/last_tax_rate_bp")),
                    f(fm, "/last_tax_paid"),
                    f(fm, "/last_net_profit"),
                    f(fm, "/cash"),
                    s(fm, "/last_status"),
                    own_tag,
                ));
            }
        }
    }
    if let Some(wonders) = view.pointer("/fiscal/wonders").and_then(Value::as_array) {
        if !wonders.is_empty() {
            out.push_str("  [EMPIRE WONDERS]\n");
            for w in wonders {
                out.push_str(&format!(
                    "    {} completed={} months_left={}/{}\n",
                    s(w, "/kind"),
                    b(w, "/completed"),
                    i(w, "/months_left"),
                    i(w, "/total_months"),
                ));
            }
        }
    }
}

fn render_court(out: &mut String, view: &Value) {
    out.push_str("[IMPERIAL COURT]\n");
    let gov_planets = view.pointer("/governance/planets").and_then(Value::as_array);
    if let Some(houses) = view.pointer("/governance/houses").and_then(Value::as_array) {
        out.push_str(&format!("  Noble Houses ({}):\n", houses.len()));
        for h in houses {
            let pid = s(h, "/planet_id");
            let due_bp = gov_planets
                .and_then(|arr| arr.iter().find(|pg| s(pg, "/planet_id") == pid))
                .and_then(|pg| pg.get("due_bp").and_then(Value::as_i64))
                .unwrap_or_else(|| i(h, "/feudal_due_bp"));
            let stance = {
                let st = s(h, "/stance_label");
                if st == "-" { s(h, "/stance") } else { st }
            };
            out.push_str(&format!(
                "    {} ({}) gen={} loyalty={} influence={} due={} fief_gdp={:.1} stance={} ai=\"{}\"\n",
                s(h, "/id"),
                s(h, "/name"),
                i(h, "/generation"),
                fmt_bp(i(h, "/loyalty_bp")),
                fmt_bp(i(h, "/influence_bp")),
                fmt_bp(due_bp),
                f(h, "/fief_gdp"),
                stance,
                s(h, "/ai_note"),
            ));
        }
    }
    if let Some(govs) = view.pointer("/governance/governors").and_then(Value::as_array) {
        out.push_str(&format!("  Governors ({}):\n", govs.len()));
        for g in govs {
            let pid = s(g, "/planet_id");
            let pgov = gov_planets
                .and_then(|arr| arr.iter().find(|pg| s(pg, "/planet_id") == pid));
            if let Some(pg) = pgov {
                out.push_str(&format!("    local treasury={:.3} rent and taxes remitted={:.3}\n",
                    f(pg, "/local_treasury"), f(pg, "/last_tax_remitted")));
            }
            let ret_str = pgov
                .and_then(|pg| pg.get("local_retention_bp").and_then(Value::as_i64))
                .map(fmt_bp)
                .unwrap_or_else(|| "-".into());
            let eff_str = pgov
                .and_then(|pg| pg.get("gov_eff_bp").and_then(Value::as_i64))
                .map(fmt_bp)
                .unwrap_or_else(|| "-".into());
            let cap_str = pgov
                .and_then(|pg| pg.get("gov_capital_take_bp").and_then(Value::as_i64))
                .map(fmt_bp)
                .unwrap_or_else(|| "-".into());
            out.push_str(&format!(
                "    {} ({}) planet={} term_end=m{} ability={} retention={} eff={} cap_take={} gdp={:.1} proven_illicit={:.1} ai=\"{}\"\n",
                s(g, "/id"),
                s(g, "/name"),
                pid,
                i(g, "/term_end_month"),
                fmt_bp(i(g, "/ability_bp")),
                ret_str,
                eff_str,
                cap_str,
                f(g, "/planet_gdp"),
                f(g, "/proven_illicit"),
                s(g, "/ai_note"),
            ));
        }
    }
    if let Some(nobles) = view.pointer("/fiscal/exchange/nobles").and_then(Value::as_array) {
        let unlanded: Vec<&Value> = nobles
            .iter()
            .filter(|n| n.get("planet").is_none_or(Value::is_null))
            .collect();
        if !unlanded.is_empty() {
            out.push_str(&format!("  Unlanded Capital Families ({}):\n", unlanded.len()));
            for n in unlanded {
                out.push_str(&format!(
                    "    {} ({}) rank={} influence={} cash={:.1} net_worth={:.1} shares={}\n",
                    s(n, "/id"),
                    s(n, "/name"),
                    s(n, "/rank"),
                    fmt_bp(i(n, "/influence_bp")),
                    f(n, "/cash"),
                    f(n, "/net_worth"),
                    i(n, "/shares"),
                ));
            }
        }
    }
    if let Some(cands) = view.pointer("/governance/candidates").and_then(Value::as_array) {
        out.push_str(&format!("  Candidate Pool ({}):\n", cands.len()));
        for c in cands {
            out.push_str(&format!(
                "    {} ({}) ability={} trait=\"{}\"\n",
                s(c, "/id"),
                s(c, "/name"),
                fmt_bp(i(c, "/ability_bp")),
                s(c, "/trait_hint"),
            ));
        }
    }
    // --- [phase2-voyager-nomads] Chartered Voyager Houses & Imperial Voyage Charters ---
    if let Some(vb) = view.pointer("/governance/voyager_book").filter(|v| v.is_object()) {
        let charters = vb.get("charters").and_then(Value::as_array);
        let cands = vb.get("eligible_candidates").and_then(Value::as_array);
        out.push_str(&format!(
            "  [特许远洋行商世家 / 星海行商皇状] capital_ark_unlocked={} berths={}/{} est_ark={:.1} Cr | charters={} eligible={}\n",
            b(vb, "/capital_ark_unlocked"),
            i(vb, "/capital_berths_free"),
            i(vb, "/capital_berths_total"),
            f(vb, "/estimated_capital_ark_price"),
            charters.map_or(0, Vec::len),
            cands.map_or(0, Vec::len),
        ));
        if let Some(arr) = charters {
            for ch in arr {
                let patents_tag = ch
                    .get("published_patent_ids")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map(|a| {
                        let ids: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
                        format!(" patents=[{}]", ids.join(","))
                    })
                    .unwrap_or_default();
                let chassis_tag = match (
                    ch.get("flagship_chassis").and_then(Value::as_str),
                    ch.get("flagship_cell_count").and_then(Value::as_u64),
                ) {
                    (Some(cs), Some(cc)) => format!("[{cs}:{cc}c·Blk{}]", i(ch, "/flagship_block_number").max(1)),
                    _ => String::new(),
                };
                out.push_str(&format!(
                    "    {} ({}) stage={}({}) due={} fee_paid={:.1} flagship={}{}({}p) tech=Gen.{}(RD:{}/{} self_up={}) sys={}->{}({}d) trib_paid={:.1} loss_carry={:.1}{} note=\"{}\"\n",
                    s(ch, "/house_id"),
                    s(ch, "/house_name"),
                    s(ch, "/stage_kind"),
                    s(ch, "/stage_label"),
                    fmt_bp(i(ch, "/voyage_due_bp")),
                    f(ch, "/charter_fee_paid"),
                    s(ch, "/flagship_name"),
                    chassis_tag,
                    i(ch, "/embarked_persons"),
                    i(ch, "/voyager_tech_gen").max(1),
                    i(ch, "/voyager_rd_points"),
                    i(ch, "/voyager_rd_threshold"),
                    i(ch, "/self_upgraded_blocks"),
                    s(ch, "/current_system_name"),
                    s(ch, "/dest_system_name"),
                    i(ch, "/travel_days_left"),
                    f(ch, "/cumulative_tribute_paid"),
                    f(ch, "/loss_carry"),
                    patents_tag,
                    s(ch, "/last_status_note"),
                ));
            }
        }
        out.push_str("    cmd: review_voyage_charter house_id=<id> approve=<true|false> voyage_due_bp=<1500..5500>\n");
    }
    // --- [p4c-rebellion-parliament] Regime, PeacePetitions, UndergroundPacts & 1A Parliament ---
    if let Some(rp) = view.get("regime_and_parliament").filter(|v| v.is_object()) {
        let regent = rp.get("regent_house_name").and_then(Value::as_str).unwrap_or("-");
        out.push_str(&format!(
            "  [政体宪制与朝野局势] regime={}({}) ruler={} dynasty={} turmoil={} puppet={} regent={} coups={} purged={} strongman={} crisis={} open_procurement={} pref_cap={}\n",
            s(rp, "/regime_label_zh"),
            s(rp, "/regime"),
            s(rp, "/ruler_title_zh"),
            s(rp, "/dynasty_name"),
            s(rp, "/turmoil_stage"),
            b(rp, "/puppet_monarch_active"),
            regent,
            i(rp, "/turmoil_coup_count"),
            i(rp, "/purged_houses_count"),
            i(rp, "/strongman_consolidations"),
            b(rp, "/legitimacy_crisis"),
            b(rp, "/open_procurement_mandate"),
            fmt_bp(i(rp, "/imperial_yard_preference_cap_bp")),
        ));
        if s(rp, "/regime") == "parliamentary_republic" {
            out.push_str(&format!(
                "    [联省议会] total_seats={} majority={}\n",
                i(rp, "/total_parliament_seats"),
                i(rp, "/majority_parliament_seats"),
            ));
            if let Some(bills) = rp.get("active_bills").and_then(Value::as_array) {
                for bl in bills {
                    out.push_str(&format!(
                        "      bill {} [{} / {}] {} | yea={}/{} nay={} undecided={} grants={:.1}Cr expires=D{}\n",
                        s(bl, "/bill_id"),
                        s(bl, "/bill_kind"),
                        s(bl, "/status_label_zh"),
                        s(bl, "/title_zh"),
                        i(bl, "/yea_seats"),
                        i(bl, "/majority_seats"),
                        i(bl, "/nay_seats"),
                        i(bl, "/undecided_seats"),
                        f(bl, "/grants_disbursed"),
                        i(bl, "/expires_day"),
                    ));
                }
            }
            out.push_str("    cmd: propose_parliament_bill bill_kind=<declare_war|tax_reform|emergency_defense_budget|shipyard_regulation> target_id=<polity_id> param_bp=<bp>\n");
            out.push_str("    cmd: whip_parliament_vote bill_id=<id> tactic=<infra_grant|fiscal_concession|defense_pork> grant_amount=<credits>\n");
        }
        if let Some(pets) = rp.get("peace_petitions").and_then(Value::as_array) {
            if !pets.is_empty() {
                for pt in pets {
                    out.push_str(&format!(
                        "    [停战请愿书] {} vs {} status={} support={} max_fatigue={} expires=D{}\n",
                        s(pt, "/petition_id"),
                        s(pt, "/war_target_name"),
                        s(pt, "/status_label_zh"),
                        fmt_bp(i(pt, "/support_bp_snapshot")),
                        fmt_bp(i(pt, "/max_planet_fatigue_bp")),
                        i(pt, "/expires_day"),
                    ));
                }
                out.push_str("    cmd: respond_peace_petition petition_id=<id> accept=<true|false>\n");
            }
        }
        if let Some(griev) = rp.get("grievances").and_then(Value::as_array) {
            for gv in griev.iter().filter(|g| i(g, "/grievance_bp") > 0).take(8) {
                out.push_str(&format!(
                    "    [不满度] {} ({} @ {}) grievance={} yard_shutdown={}\n",
                    s(gv, "/subject_name"),
                    s(gv, "/subject_kind"),
                    s(gv, "/planet_id"),
                    fmt_bp(i(gv, "/grievance_bp")),
                    b(gv, "/shipyard_shutdown"),
                ));
            }
        }
        if let Some(pacts) = rp.get("visible_underground_pacts").and_then(Value::as_array) {
            for pc in pacts {
                out.push_str(&format!(
                    "    [侦破地下同盟] {} goal={} stage={} leader={} planets={:?} loop=[raw={} ind={} yard={} army={}]\n",
                    s(pc, "/pact_id"),
                    s(pc, "/goal_label_zh"),
                    s(pc, "/stage_label_zh"),
                    s(pc, "/leader_label_zh"),
                    pc.get("member_planets").unwrap_or(&Value::Null),
                    b(pc, "/closed_loop_checklist/has_raw_subsistence"),
                    b(pc, "/closed_loop_checklist/has_refined_industry"),
                    b(pc, "/closed_loop_checklist/has_shipbuilding_capacity"),
                    b(pc, "/closed_loop_checklist/has_armed_forces"),
                ));
            }
        }
    }
    // --- [p4b-regional-yards] Regional Shipyards, Local Fleets & 2A Tech Sharing (Lord View) ---
    if let Some(rsb) = view.get("regional_shipyards").filter(|v| v.is_object()) {
        let yards = rsb.get("yards").and_then(Value::as_array);
        let forces = rsb.get("local_forces").and_then(Value::as_array);
        out.push_str(&format!(
            "  [地方舰船公司竞争 · 地方驻军舰队 · 帝国2A技术共享池] active_yards={} shutdown={} bays={} | imp_pref={} imp_atrophy={}({}) | shared_tech={} (entries={} unlocked={} excl={}) royalties(imp={:.1} / reg={:.1})\n",
            i(rsb, "/active_regional_yard_count"),
            i(rsb, "/shutdown_regional_yard_count"),
            i(rsb, "/total_regional_slipway_bays"),
            fmt_bp(i(rsb, "/imperial_yard_preference_bp")),
            s(rsb, "/imperial_health/atrophy_stage"),
            s(rsb, "/imperial_health/atrophy_label_zh"),
            fmt_bp(i(rsb, "/tech_sharing/empire_shared_tech_level_bp")),
            i(rsb, "/tech_sharing/total_shared_entries"),
            i(rsb, "/tech_sharing/unlocked_shared_entries"),
            i(rsb, "/tech_sharing/exclusive_window_entries"),
            f(rsb, "/tech_sharing/cumulative_royalties_to_imperial_corp"),
            f(rsb, "/tech_sharing/cumulative_royalties_to_regional_yards"),
        ));
        if let Some(yarr) = yards {
            for y in yarr {
                out.push_str(&format!(
                    "    [REG_YARD] {} ({}) planet={}({}) sponsor={} scale={} bays={} jobs={} deliv={} prof(S/M/C)={}/{}/{} spec={} shutdown={} grievance={} rd_innov={} royalties(in={:.1}/out={:.1})\n",
                    s(y, "/yard_id"),
                    s(y, "/name_zh"),
                    s(y, "/planet_name"),
                    s(y, "/planet_id"),
                    s(y, "/sponsor_kind"),
                    s(y, "/max_yard_scale"),
                    i(y, "/slipway_bays"),
                    i(y, "/active_job_count"),
                    i(y, "/completed_deliveries"),
                    fmt_bp(i(y, "/small_proficiency_bp")),
                    fmt_bp(i(y, "/medium_proficiency_bp")),
                    fmt_bp(i(y, "/capital_proficiency_bp")),
                    s(y, "/specialization"),
                    b(y, "/is_shutdown_by_crown"),
                    fmt_bp(i(y, "/shutdown_grievance_bp")),
                    i(y, "/innovations_count"),
                    f(y, "/royalties_earned"),
                    f(y, "/royalties_paid"),
                ));
            }
            if !yarr.is_empty() {
                out.push_str("    cmd: set_governor_shipyard_shutdown planet_id=<pl_id> shutdown=<true|false>\n");
            }
        }
        if let Some(farr) = forces {
            for lf in farr {
                out.push_str(&format!(
                    "    [LOCAL_FORCE] planet={}({}) fleet={}({}) ships={} crew={}p marines={}p reserve={}p training={}p orders(reg={}/imp={})\n",
                    s(lf, "/planet_name"),
                    s(lf, "/planet_id"),
                    s(lf, "/fleet_name"),
                    s(lf, "/fleet_id"),
                    i(lf, "/ship_count"),
                    i(lf, "/embarked_crew_persons"),
                    i(lf, "/embarked_marine_persons"),
                    i(lf, "/local_trained_reserve_persons"),
                    i(lf, "/local_training_persons"),
                    i(lf, "/orders_placed_regional"),
                    i(lf, "/orders_placed_imperial_corp"),
                ));
            }
        }
    }
}

fn render_markets(out: &mut String, view: &Value) {
    if view.pointer("/fiscal/recurring_estimate").is_some_and(Value::is_number) {
        out.push_str(&format!(
            "[FISCAL] monthly_tax={:.1} recorded_expense={:.1} recurring_est={:.1} incl_sla_est={:.1} industrial_procurement_cumulative={:.1}\n",
            f(view, "/fiscal/last_monthly_tax_revenue"), f(view, "/fiscal/last_monthly_expense"),
            f(view, "/fiscal/recurring_estimate"), f(view, "/fiscal/sla_estimate"),
            f(view, "/fiscal/mobilization/procurement_spent")
        ));
    }
    let intl_open = b(view, "/markets/interstellar_market_open");
    let partners: Vec<String> = view
        .pointer("/markets/open_market_partners")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| {
                    let tag = if b(p, "/is_trade_pact") {
                        "通商条约"
                    } else {
                        "相遇通商"
                    };
                    format!("{}({}/{})", s(p, "/polity_name"), s(p, "/polity_id"), tag)
                })
                .collect()
        })
        .unwrap_or_default();
    out.push_str(&format!(
        "[DOMESTIC & INTERSTELLAR MARKETS] city_tax={} rd_subsidy={:.1}/m | interstellar={} partners=[{}]\n",
        fmt_bp(i(view, "/fiscal/city_consumption_tax_bp")),
        f(view, "/fiscal/rd_monthly_subsidy"),
        if intl_open { "OPEN" } else { "CLOSED (make first contact with another polity)" },
        if partners.is_empty() { "none".to_string() } else { partners.join(", ") },
    ));
    let tariffs = view.pointer("/fiscal/tariffs").and_then(Value::as_array);
    if let Some(rows) = view.pointer("/markets/rows").and_then(Value::as_array) {
        for r in rows {
            let rid = s(r, "/resource_id");
            let t_row = tariffs.and_then(|arr| arr.iter().find(|t| s(t, "/resource_id") == rid));
            let imp_bp = if r.pointer("/import_tariff_bp").is_some() {
                i(r, "/import_tariff_bp")
            } else {
                t_row.map(|t| i(t, "/import_bp")).unwrap_or(0)
            };
            let exp_bp = if r.pointer("/export_tariff_bp").is_some() {
                i(r, "/export_tariff_bp")
            } else {
                t_row.map(|t| i(t, "/export_bp")).unwrap_or(0)
            };
            let imp_emb = if b(r, "/import_embargo") { "EMBARGO" } else { "" };
            let exp_emb = if b(r, "/export_embargo") { "EMBARGO" } else { "" };
            let chg_bp = i(r, "/domestic_change_bp");
            let chg_str = format!("{:+.1}%", chg_bp as f64 / 100.0);
            let min_ask_str = if r.pointer("/cheapest_firm_ask").is_some_and(|v| !v.is_null()) {
                format!("min_ask={:.2}({})", f(r, "/cheapest_firm_ask"), s(r, "/cheapest_firm_name"))
            } else {
                "min_ask=n/a".to_string()
            };
            let intl_str = if intl_open {
                let spread_bp = i(r, "/dom_vs_intl_spread_bp");
                format!(
                    "intl={:.2} (spread={:+.1}%) | imp={} (landed={:.2} {}) | exp={} (net={:.2} {})",
                    f(r, "/international_price"),
                    spread_bp as f64 / 100.0,
                    fmt_bp(imp_bp),
                    f(r, "/corp_landed_import_price"),
                    imp_emb,
                    fmt_bp(exp_bp),
                    f(r, "/corp_net_export_price"),
                    exp_emb,
                )
            } else {
                format!(
                    "interstellar=CLOSED | tariff_preset imp={} exp={} {}",
                    fmt_bp(imp_bp),
                    fmt_bp(exp_bp),
                    if !imp_emb.is_empty() || !exp_emb.is_empty() { "[EMBARGO]" } else { "" }
                )
            };
            out.push_str(&format!(
                "  {:<16} cat={:<10} dom={:.2}({:>6}) sup={:.0}/dem={:.0} net={:+.1} stock={:.0} {} | {intl_str}\n",
                rid,
                s(r, "/category"),
                f(r, "/domestic_price"),
                chg_str,
                f(r, "/domestic_supply"),
                f(r, "/domestic_demand"),
                f(r, "/domestic_net"),
                f(r, "/domestic_firm_stock"),
                min_ask_str,
            ));
        }
    }
    if intl_open {
        if let Some(p_arr) = view.pointer("/markets/open_market_partners").and_then(Value::as_array) {
            if !p_arr.is_empty() {
                out.push_str("  [BILATERAL OPEN-MARKET PARTNER QUOTES]\n");
                for p in p_arr {
                    let pname = s(p, "/polity_name");
                    let pid = s(p, "/polity_id");
                    let sample_prices: Vec<String> = ["minerals", "energy", "alloys", "composites", "consumer_goods", "luxury_goods"]
                        .iter()
                        .filter_map(|res| {
                            p.pointer(&format!("/prices/{res}"))
                                .and_then(Value::as_f64)
                                .map(|v| format!("{res}={v:.2}"))
                        })
                        .collect();
                    out.push_str(&format!("    {pname} ({pid}): {}\n", sample_prices.join(" ")));
                }
            }
        }
    }
    if let Some(firms) = view.pointer("/markets/domestic_firms").and_then(Value::as_array) {
        if !firms.is_empty() {
            out.push_str(&format!("  [DOMESTIC COMPETING FIRMS ({}) — Equity / Direct Supply]\n", firms.len()));
            for fm in firms.iter().take(24) {
                let shield = if b(fm, "/anti_takeover_active") { " [SHIELD]" } else { "" };
                let supply = if b(fm, "/supply_contract_player_corp") { " [DIRECT-40%]" } else { "" };
                out.push_str(&format!(
                    "    {} ({} @ {}) sec={} ask={:.2} cost={:.2} spec=+{}({}m) share={} val={:.0} B_stake={} parent={}{}{} | {}\n",
                    s(fm, "/firm_id"),
                    s(fm, "/name"),
                    s(fm, "/planet_name"),
                    s(fm, "/sector"),
                    f(fm, "/ask_price"),
                    f(fm, "/unit_cost"),
                    fmt_bp(i(fm, "/learning_bonus_bp")),
                    i(fm, "/specialization_months"),
                    fmt_bp(i(fm, "/sales_share_bp")),
                    f(fm, "/valuation"),
                    fmt_bp(i(fm, "/player_corp_bp")),
                    fmt_bp(i(fm, "/parent_firm_bp")),
                    shield,
                    supply,
                    s(fm, "/status"),
                ));
            }
        }
    }
}

fn render_fleets(out: &mut String, view: &Value) {
    out.push_str("[FLEETS & MILITARY]\n");
    if let Some(fleets) = view.pointer("/military/fleets").and_then(Value::as_array) {
        for fl in fleets {
            let house_tag = fl
                .get("owner_house")
                .and_then(Value::as_str)
                .map(|hid| format!(" owner_house={hid} [NOBLE_PRIVATE]"))
                .unwrap_or_default();
            // --- [p3-damage-limphome] ---
            let aim_str = fl
                .get("target_region_doctrine")
                .and_then(Value::as_str)
                .filter(|x| !x.is_empty())
                .unwrap_or("balanced");
            out.push_str(&format!(
                "  {} ({}) sys={} ships={} doctrine={} aim={} travel_days={}{}\n",
                s(fl, "/id"),
                s(fl, "/name"),
                s(fl, "/system_id"),
                fl.get("ship_ids").and_then(Value::as_array).map_or(0, Vec::len),
                s(fl, "/doctrine"),
                aim_str,
                i(fl, "/travel_days_left"),
                house_tag,
            ));
        }
    }
    if let Some(battles) = view.pointer("/military/active_battles").and_then(Value::as_array) {
        if !battles.is_empty() {
            out.push_str(&format!("  [ACTIVE SPACE BATTLES ({})]\n", battles.len()));
            for b in battles {
                out.push_str(&format!(
                    "    {} @ {} ({}) round={} {}({} ships, hp={}%, fp={}k, lost={}) vs {}({} ships, hp={}%, fp={}k, lost={}) | {} | rec_aim={} ({})\n",
                    s(b, "/id"),
                    s(b, "/system_name"),
                    s(b, "/system_id"),
                    i(b, "/rounds"),
                    s(b, "/attacker_name"),
                    i(b, "/attacker_ship_count"),
                    i(b, "/attacker_hp_pct"),
                    i(b, "/attacker_firepower_k"),
                    i(b, "/attacker_losses"),
                    s(b, "/defender_name"),
                    i(b, "/defender_ship_count"),
                    i(b, "/defender_hp_pct"),
                    i(b, "/defender_firepower_k"),
                    i(b, "/defender_losses"),
                    s(b, "/intel_mult_summary_zh"),
                    s(b, "/recommended_aim_region"),
                    s(b, "/recommended_aim_label_zh"),
                ));
            }
        }
    }
    // --- [peacetime-dual-use-ops] ---
    if let Some(po) = view
        .pointer("/military/peacetime_ops")
        .filter(|v| v.is_object() && i(v, "/eligible_ship_count") > 0)
    {
        out.push_str(&format!(
            "  [PEACETIME DUAL-USE OPS] eligible={} active_commercial={} rolling_refit_coexisting={} last_month=(rent={:.1}Cr offset={:.1}Cr) cum_benefit={:.1}Cr rec_preset={}\n",
            i(po, "/eligible_ship_count"),
            i(po, "/active_commercial_count"),
            i(po, "/rolling_refit_coexisting_count"),
            f(po, "/total_last_month_rent"),
            f(po, "/total_last_month_upkeep_offset"),
            f(po, "/total_cumulative_benefit"),
            s(po, "/recommended_preset_id"),
        ));
        if let Some(presets) = po.get("presets").and_then(Value::as_array) {
            for pr in presets {
                let star = if b(pr, "/recommended") { "★推荐 " } else { "" };
                out.push_str(&format!(
                    "    [PRESET] {star}{} ({}) ships={} est_monthly=+{:.1}Cr max_mob={}d | {}\n",
                    s(pr, "/preset_id"),
                    s(pr, "/title_zh"),
                    i(pr, "/affected_ship_count"),
                    f(pr, "/estimated_monthly_benefit"),
                    i(pr, "/max_mobilization_days"),
                    s(pr, "/reason_zh"),
                ));
            }
            out.push_str("    cmd: apply_fleet_peacetime_preset preset_id=<trade_finances_war|frontier_build_and_science|imperial_vigilance|full_war_mobilization>\n");
        }
        if let Some(pships) = po.get("ships").and_then(Value::as_array) {
            for ps in pships {
                let conv = if i(ps, "/conversion_days_left") > 0 {
                    format!(
                        " -> {}({}d)",
                        s(ps, "/converting_to_mode"),
                        i(ps, "/conversion_days_left")
                    )
                } else {
                    String::new()
                };
                let roll = if b(ps, "/rolling_refit_active") {
                    " [局部轮改中·不停租不停训]"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "    [SHIP-OP] {} ({}, {}) mode={}({}){conv}{roll} mob={}d rel={} trn={} last_benefit={:.1}Cr\n",
                    s(ps, "/ship_id"),
                    s(ps, "/ship_name"),
                    s(ps, "/yard_scale"),
                    s(ps, "/mode"),
                    s(ps, "/mode_label_zh"),
                    i(ps, "/mobilization_days"),
                    fmt_bp(i(ps, "/reliability_bp")),
                    fmt_bp(i(ps, "/training_bp")),
                    f(ps, "/last_month_rent_income") + f(ps, "/last_month_upkeep_offset"),
                ));
            }
            out.push_str("    cmd: set_ship_peacetime_mode ship_id=<id> mode=<combat_standby|port_lease_and_drill|armed_merchant_charter|deep_space_science_and_survey|orbital_mobile_factory|royal_circuit_inspection|orbital_mothball>\n");
        }
    }
    // --- [spear-shield-combat-intel] ---
    if let Some(cintel) = view
        .pointer("/military/combat_intel")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        out.push_str(&format!(
            "  [COMBAT INTEL & WRECKAGE SALVAGE ({} enemies)]\n",
            cintel.len()
        ));
        for ci in cintel {
            out.push_str(&format!(
                "    {} ({}) depth={} battles={} samples={} enemy_mix=[kin:{} thm:{} mis:{}] dmg_mult=[kin:{} thm:{} mis:{}] -> {}\n",
                s(ci, "/enemy_polity"),
                s(ci, "/enemy_name"),
                fmt_bp(i(ci, "/intel_depth_bp")),
                i(ci, "/battles_analyzed"),
                i(ci, "/wreckage_samples"),
                fmt_bp(i(ci, "/observed_kinetic_bp")),
                fmt_bp(i(ci, "/observed_thermal_bp")),
                fmt_bp(i(ci, "/observed_missile_bp")),
                fmt_bp(i(ci, "/effective_kinetic_mult_bp")),
                fmt_bp(i(ci, "/effective_thermal_mult_bp")),
                fmt_bp(i(ci, "/effective_missile_mult_bp")),
                s(ci, "/recommended_counter_zh"),
            ));
        }
    }
    if let Some(vg) = view.pointer("/military/vanguard").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "\n--- VANGUARD ELITE & 6-SLOT WARGEAR ({} | Lv.{} {}) ---\n",
            s(vg, "/doctrine_label_zh"),
            i(vg, "/evolution/level"),
            s(vg, "/evolution/stage_label_zh")
        ));
        out.push_str(&format!(
            "  [VANGUARD GATES & UPKEEP] active_route={} warrior_unlocked={} next_cost={}Cr ({}d/{}p, upkeep={}Cr/m) | champion_unlocked={} (subject={}Cr / monarch_self={}Cr, upkeep={}Cr/m) | total_upkeep={}Cr/m\n",
            s(vg, "/active_route_key"),
            b(vg, "/warrior_eligible"),
            i(vg, "/next_warrior_cost_cr"),
            i(vg, "/warrior_recruit_days"),
            i(vg, "/warrior_manpower_draft"),
            i(vg, "/warrior_monthly_upkeep_cr"),
            b(vg, "/apex_eligible"),
            i(vg, "/apex_cost_cr"),
            i(vg, "/apex_monarch_self_cost_cr"),
            i(vg, "/apex_monthly_upkeep_cr"),
            i(vg, "/total_vanguard_monthly_upkeep_cr"),
        ));
        if b(vg, "/monarch_away_direct_rule_locked") {
            out.push_str(&format!(
                "  [MONARCH CAMPAIGN LOCK] {}\n",
                s(vg, "/monarch_away_reason_zh")
            ));
        }
        if let Some(apex) = vg.get("apex").filter(|v| v.is_object()) {
            out.push_str(&format!(
                "  [APEX] id={} 「{}」{} ({}) monarch_self={} status={} armor={} pen={} fp={} hp={} ready={}\n",
                s(apex, "/id"),
                s(apex, "/honorific_title"),
                s(apex, "/name"),
                s(apex, "/title_zh"),
                b(apex, "/is_monarch_self"),
                s(apex, "/status_kind"),
                i(apex, "/stats/armor_tier"),
                i(apex, "/stats/penetration"),
                i(apex, "/stats/firepower"),
                fmt_bp(i(apex, "/hp_bp")),
                fmt_bp(i(apex, "/readiness_bp")),
            ));
        }
        if let Some(ws) = vg.get("warriors").and_then(Value::as_array) {
            for w in ws {
                out.push_str(&format!(
                    "  [WARRIOR] id={} 「{}」{} status={} loc={} armor={} pen={} fp={} hp={} ready={} kills={}\n",
                    s(w, "/id"),
                    s(w, "/honorific_title"),
                    s(w, "/name"),
                    s(w, "/status_kind"),
                    s(w, "/location_id"),
                    i(w, "/stats/armor_tier"),
                    i(w, "/stats/penetration"),
                    i(w, "/stats/firepower"),
                    fmt_bp(i(w, "/hp_bp")),
                    fmt_bp(i(w, "/readiness_bp")),
                    i(w, "/kills_total"),
                ));
            }
        }
        out.push_str("  cmds: consolidate_strike_fleets | set_force_doctrine | start_vanguard_recruit | customize_vanguard_warrior | start_wargear_forge_or_rd | start_vanguard_equip_refit | embark_vanguard_warrior | start_vanguard_revival\n");
    }
    if let Some(gw) = view.pointer("/military/ground_warfare").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [GROUND WARFARE & BOARDING CORPS] doctrine=[rigor:{} env_kit:{} lineage:{}] paladin_supply_ok={} standing={} embarked={} gene_paladins={}\n",
            s(gw, "/doctrine/training_rigor"),
            s(gw, "/doctrine/env_kit"),
            s(gw, "/doctrine/paladin_lineage"),
            b(gw, "/paladin_supply_ok"),
            i(gw, "/total_standing_heads"),
            i(gw, "/total_embarked_heads"),
            i(gw, "/total_gene_paladins"),
        ));
        if let Some(gars) = gw.get("garrisons").and_then(Value::as_array) {
            for g in gars.iter().take(8) {
                out.push_str(&format!(
                    "    garrison {} ({}) theater={} W={} vacuum={} fort=Lv.{} heads={} [{}] readiness={} rec={}({}) training={} reserve={}\n",
                    s(g, "/planet_id"),
                    s(g, "/planet_name"),
                    s(g, "/theater"),
                    i(g, "/frontage_limit"),
                    b(g, "/vacuum_toxic"),
                    i(g, "/fort_level"),
                    i(g, "/total_garrison_heads"),
                    s(g, "/units_summary_zh"),
                    s(g, "/readiness_label_zh"),
                    s(g, "/recommended_unit_kind"),
                    fmt_bp(i(g, "/recommended_adapt_bp")),
                    i(g, "/training_count"),
                    i(g, "/free_reserve_persons"),
                ));
            }
        }
        if let Some(previews) = gw.get("invasion_previews").and_then(Value::as_array) {
            if !previews.is_empty() {
                out.push_str(&format!("    [INVASION TARGET PREVIEWS ({})]\n", previews.len()));
                for pv in previews.iter().take(6) {
                    out.push_str(&format!(
                        "      target={} ({}) def={}({}) theater={} W={} vac={} def_heads={} fleet={} in_orbit={} emb={} win={} ({}) rec_counter={} can_launch={}\n",
                        s(pv, "/planet_id"),
                        s(pv, "/planet_name"),
                        s(pv, "/defender_name"),
                        s(pv, "/defender_polity"),
                        s(pv, "/theater_label_zh"),
                        i(pv, "/frontage_limit"),
                        b(pv, "/vacuum_toxic"),
                        i(pv, "/defender_heads"),
                        s(pv, "/best_fleet_name"),
                        b(pv, "/fleet_in_orbit"),
                        i(pv, "/attacker_embarked_heads"),
                        fmt_bp(i(pv, "/estimated_win_bp")),
                        s(pv, "/win_verdict_zh"),
                        s(pv, "/recommended_counter_branch"),
                        b(pv, "/can_launch_now"),
                    ));
                }
            }
        }
        if let Some(camps) = gw.get("active_campaigns").and_then(Value::as_array) {
            for c in camps {
                out.push_str(&format!(
                    "    invasion {} planet={} ({}) {} vs {} theater={} vac={} day+{} progress={}% losses=[att:{} def:{}]\n",
                    s(c, "/campaign_id"),
                    s(c, "/planet_id"),
                    s(c, "/planet_name"),
                    s(c, "/attacker_polity"),
                    s(c, "/defender_polity"),
                    s(c, "/theater_label_zh"),
                    b(c, "/vacuum_toxic"),
                    i(c, "/days_elapsed"),
                    i(c, "/occupation_progress_pct"),
                    i(c, "/attacker_casualties"),
                    i(c, "/defender_casualties"),
                ));
            }
        }
        out.push_str("    cmd: configure_ground_doctrine training_rigor=<standard|hardened|crucible> env_kit=<balanced|zero_g_boarding|cryo_thermal|subterranean_siege> paladin_lineage=<boarding_vanguard|relic_slayer|iron_bastion>\n");
        out.push_str("    cmd: recruit_ground_regiment planet_id=<pid> unit_kind=<line_infantry|void_breacher|mechanized_armor|siege_artillery|subterranean_sapper|exo_hazmat_ranger|gene_paladin> count_k=<1..5>\n");
        out.push_str("    cmd: embark_ground_forces planet_id=<pid> ship_id=<sid> unit_kind=<kind> heads=<100|1000> | launch_planetary_invasion attacker_fleet_id=<fid> planet_id=<pid>\n");
    }
    // --- [p3-boarding-cutaway] ---
    if let Some(targets) = view.pointer("/military/boarding_targets").and_then(Value::as_array) {
        if !targets.is_empty() {
            out.push_str(&format!(
                "  [BOARDING ASSAULT TARGETS ({})] | launch_marine_boarding_assault attacker_fleet_id=<fid> target_ship_id=<sid> | infiltrate_ship_intel target_ship_id=<sid> deep_core_probe=<false|true>\n",
                targets.len()
            ));
            for t in targets {
                let allowed_str = t
                    .get("allowed_plans")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "    fleet={} ({}) -> target={} ({}, style={}, capture={}, default_plan={}, hp={}%, sys={}) marines={} shuttles={} allowed=[{}] reason={}\n",
                    s(t, "/attacker_fleet_id"),
                    s(t, "/attacker_fleet_name"),
                    s(t, "/target_ship_id"),
                    s(t, "/target_ship_name"),
                    s(t, "/architecture_style"),
                    b(t, "/can_capture_hull"),
                    s(t, "/default_mission_plan"),
                    i(t, "/target_hp_pct"),
                    s(t, "/system_name"),
                    i(t, "/attacker_marines_available"),
                    i(t, "/shuttle_hangar_count"),
                    allowed_str,
                    s(t, "/breach_reason_zh"),
                ));
            }
        }
    }
    if let Some(boardings) = view.pointer("/military/active_boardings").and_then(Value::as_array) {
        if !boardings.is_empty() {
            out.push_str(&format!(
                "  [ACTIVE CORRIDOR BOARDING CAMPAIGNS ({})]\n",
                boardings.len()
            ));
            for bc in boardings {
                let style_str = s(bc, "/architecture_style");
                let allowed_str = bc
                    .get("allowed_plans")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "    {} target={} ({}, style={}, capture={}) sys={} phase={} plan={} allowed=[{}] intel={}% day+{}/{} 3d={} att_mar={} def=[mar:{},crew:{},civ:{}] cells={}/{} (contested={}) bridge_cap={} reactor_cap={} waves=[att:{},def:{},pending:{}] losses=[att:{},def_mil:{},civ:{}]\n",
                    s(bc, "/campaign_id"),
                    s(bc, "/target_ship_id"),
                    s(bc, "/target_ship_name"),
                    style_str,
                    b(bc, "/can_capture_hull"),
                    s(bc, "/system_name"),
                    s(bc, "/phase"),
                    s(bc, "/mission_plan"),
                    allowed_str,
                    i(bc, "/intel_coverage_pct"),
                    i(bc, "/days_elapsed"),
                    i(bc, "/max_duration_days"),
                    b(bc, "/uses_3d_multideck"),
                    i(bc, "/active_attacker_marines"),
                    i(bc, "/active_defender_marines"),
                    i(bc, "/active_defender_crew"),
                    i(bc, "/active_defender_civilians"),
                    i(bc, "/seized_cell_count"),
                    i(bc, "/total_cells"),
                    i(bc, "/contested_cell_count"),
                    b(bc, "/bridge_captured"),
                    b(bc, "/reactor_captured"),
                    i(bc, "/ext_waves_landed_att"),
                    i(bc, "/ext_waves_landed_def"),
                    i(bc, "/pending_waves_count"),
                    i(bc, "/attacker_casualties_total"),
                    i(bc, "/defender_military_casualties_total"),
                    i(bc, "/defender_civilian_casualties_total"),
                ));
                if style_str != "imperial_modular" && !style_str.is_empty() {
                    let blocked_cnt = bc
                        .get("visible_blocked_edges")
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let rift_cnt = bc
                        .get("visible_rift_fold_edges")
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0);
                    out.push_str(&format!(
                        "      [ALIEN-ARCH] style={} immune={}% sample_cell={:?} sample_extracted={} demo_day={:?} rift_phase={:?}(days_left={:?}) blocked_edges={} rift_fold_edges={}\n",
                        s(bc, "/style_label_zh"),
                        i(bc, "/immune_escalation_pct"),
                        bc.get("sample_carrier_cell").and_then(Value::as_u64),
                        b(bc, "/sample_extracted"),
                        bc.get("pending_demo_detonation_day").and_then(Value::as_u64),
                        bc.get("rift_phase_index").and_then(Value::as_u64),
                        bc.get("rift_phase_days_left").and_then(Value::as_u64),
                        blocked_cnt,
                        rift_cnt,
                    ));
                }
                if let Some(rfs) = bc
                    .get("available_reinforcement_fleets")
                    .and_then(Value::as_array)
                {
                    for rf in rfs.iter().take(4) {
                        out.push_str(&format!(
                            "      reinforce_fleet={} ({}) side={} heads={} cap/d={} est_pd_loss={}% ally={}\n",
                            s(rf, "/fleet_id"),
                            s(rf, "/fleet_name"),
                            s(rf, "/side"),
                            i(rf, "/available_heads"),
                            i(rf, "/shuttle_cap_per_day"),
                            i(rf, "/est_pd_loss_pct"),
                            b(rf, "/is_ally"),
                        ));
                    }
                }
            }
            out.push_str("    cmd: dispatch_boarding_wave campaign_id=<cid> target_ship_id=<sid> source_fleet_id=<fid> side=<attack|defend> heads=<n> | request_boarding_support ... | set_boarding_mission_plan ... | trigger_boarding_emergency action=<vent_frontline|seal_core|scuttle_charge> | set_orbital_operation system_id=<sys> stance=<blockade_only|selective_bombard|heavy_siege>\n");
        }
    }
    if let Some(ships) = view.pointer("/military/ships").and_then(Value::as_array) {
        for sh in ships {
            if let Some(cut) = sh.get("cutaway_summary").filter(|v| v.is_object()) {
                render_watch(out, sh, cut);
                let pris = i(cut, "/prisoner_persons");
                let can_re = b(cut, "/can_reverse_engineer");
                let is_prize = b(cut, "/is_captured_foreign_prize");
                if pris > 0 || is_prize {
                    out.push_str(&format!(
                        "  [CAPTURED PRIZE / PRISONERS] {} ({}) prisoners={} ransom_quote={:.1}Cr reverse_eng_ready={} | manage_ship_prisoners ship_id={} action=ransom|repatriate ; reverse_engineer_captured_ship ship_id={}\n",
                        s(sh, "/id"),
                        s(sh, "/name"),
                        pris,
                        f(cut, "/suggested_ransom_price"),
                        can_re,
                        s(sh, "/id"),
                        s(sh, "/id"),
                    ));
                }
            }
        }
    }
    // --- [p3-damage-limphome] ---
    out.push_str("  cmd: set_fleet_target_region_doctrine fleet_id=<id> target_region=balanced|thruster_nozzles|point_defense_airlocks|weapon_mounts|thermal_power_trunk|command_bridge_sensors\n");
    if let Some(ships) = view.pointer("/military/ships").and_then(Value::as_array) {
        let reg_damaged_ships: Vec<&Value> = ships
            .iter()
            .filter(|sh| {
                sh.get("regional_damage").is_some_and(|rd| {
                    i(rd, "/keel_integrity_bp") < 10_000
                        || i(rd, "/thruster_nozzles_bp") < 10_000
                        || i(rd, "/weapon_mounts_bp") < 10_000
                        || i(rd, "/point_defense_airlocks_bp") < 10_000
                        || i(rd, "/thermal_power_trunk_bp") < 10_000
                        || i(rd, "/command_bridge_sensors_bp") < 10_000
                        || b(rd, "/immobilized_for_boarding")
                        || b(rd, "/airlock_breached_for_boarding")
                        || rd.get("limp_home").is_some_and(Value::is_object)
                        || b(rd, "/prime_for_modernization")
                        || i(rd, "/starvation_zero_days") > 0
                })
            })
            .collect();
        if !reg_damaged_ships.is_empty() {
            out.push_str(&format!(
                "  [FIVE-REGION DAMAGE & LIMP-HOME STATUS ({} hulls)]\n",
                reg_damaged_ships.len()
            ));
            for sh in reg_damaged_ships {
                if let Some(rd) = sh.get("regional_damage") {
                    let limp_tag = rd
                        .get("limp_home")
                        .filter(|v| v.is_object())
                        .map(|lh| {
                            format!(
                                " [LIMP_HOME -> {}({}) {}d]",
                                s(lh, "/target_port_name"),
                                s(lh, "/target_port_system_id"),
                                i(lh, "/hop_days_left")
                            )
                        })
                        .unwrap_or_default();
                    let flags = format!(
                        "{}{}{}{}",
                        if b(rd, "/immobilized_for_boarding") { " [IMMOBILIZED]" } else { "" },
                        if b(rd, "/airlock_breached_for_boarding") { " [AIRLOCK_BREACHED]" } else { "" },
                        if b(rd, "/prime_for_modernization") { " [PRIME_REFIT]" } else { "" },
                        if i(rd, "/starvation_zero_days") > 0 {
                            format!(" [STARVATION:{}d/15d]", i(rd, "/starvation_zero_days"))
                        } else {
                            String::new()
                        },
                    );
                    out.push_str(&format!(
                        "    {} ({}) hp={}/{} keel={} regions=[thr:{} wpn:{} pd:{} thm:{} cmd:{}] breached={:?} depress={:?}{}{}\n",
                        s(sh, "/id"),
                        s(sh, "/name"),
                        i(sh, "/hp_milli") / 1000,
                        i(sh, "/max_hp_milli") / 1000,
                        fmt_bp(i(rd, "/keel_integrity_bp")),
                        fmt_bp(i(rd, "/thruster_nozzles_bp")),
                        fmt_bp(i(rd, "/weapon_mounts_bp")),
                        fmt_bp(i(rd, "/point_defense_airlocks_bp")),
                        fmt_bp(i(rd, "/thermal_power_trunk_bp")),
                        fmt_bp(i(rd, "/command_bridge_sensors_bp")),
                        rd.get("breached_cells").unwrap_or(&Value::Null),
                        rd.get("depressurized_cells").unwrap_or(&Value::Null),
                        limp_tag,
                        flags,
                    ));
                }
            }
        }
    }
    // --- [phase2-space-city] ---
    if let Some(ships) = view.pointer("/military/ships").and_then(Value::as_array) {
        let city_ships: Vec<&Value> = ships
            .iter()
            .filter(|sh| sh.get("space_city").is_some_and(Value::is_object))
            .collect();
        if !city_ships.is_empty() {
            out.push_str(&format!(
                "  [SPACE-CITY ECOLOGY & PORT-CALL RESUPPLY ({} hulls)] | configure_ship_space_city ship_id=<id> resupply_policy=standard|expedition_max|minimal|hold_purchase|emergency_cargo_draw promenade_rent_bp=<0..5000> onboard_factory_mode=auto|overdrive|conservation|standby\n",
                city_ships.len()
            ));
            for sh in city_ships {
                if let Some(sc) = sh.get("space_city").filter(|v| v.is_object()) {
                    let pc_tag = match sc.get("last_port_call_planet_name").and_then(Value::as_str) {
                        Some(pnm) => format!(
                            "last_port={pnm}(spent={:.1}Cr,dues={:.1}Cr{}{}{})",
                            f(sc, "/last_port_call_spent"),
                            f(sc, "/last_port_call_harbour_dues"),
                            if b(sc, "/starport_bottlenecked") { ",BERTH_CAP" } else { "" },
                            if b(sc, "/subsistence_floor_hit") { ",SUBSISTENCE_FLOOR" } else { "" },
                            if b(sc, "/cash_constrained") { ",CASH_LOW" } else { "" },
                        ),
                        None => "last_port=none".to_string(),
                    };
                    out.push_str(&format!(
                        "    {} ({}) pop={} [crew={} mar={} civ={} pax={} pris={}] sup_left={}d morale={} hold=[food:{:.1} cg:{:.1} prop:{:.1} spares:{:.1} ord:{:.1} | cargo:{:.1}] prom_inc={:.1}Cr/m spares_out={:.1}t/m pol={}/{}bp/{} | {}\n",
                        s(sh, "/id"),
                        s(sh, "/name"),
                        i(sc, "/total_persons"),
                        i(sc, "/role_breakdown/naval_crew"),
                        i(sc, "/role_breakdown/marine"),
                        i(sc, "/role_breakdown/civilian"),
                        i(sc, "/role_breakdown/passenger"),
                        i(sc, "/role_breakdown/prisoner"),
                        i(sc, "/supply_days_left"),
                        fmt_bp(i(sc, "/morale_bp")),
                        f(sc, "/supply_hold/food_days_milli"),
                        f(sc, "/supply_hold/consumer_goods_milli"),
                        f(sc, "/supply_hold/propellant_milli"),
                        f(sc, "/supply_hold/repair_spares_milli"),
                        f(sc, "/supply_hold/ordnance_milli"),
                        f(sc, "/trade_cargo_loaded_milli"),
                        f(sc, "/promenade_monthly_income"),
                        f(sc, "/factory_spares_output"),
                        s(sc, "/resupply_policy"),
                        i(sc, "/promenade_rent_bp"),
                        s(sc, "/onboard_factory_mode"),
                        pc_tag,
                    ));
                    if let Some(drt) = sh.get("deck_runtime").filter(|v| v.is_object()) {
                        let ch = s(drt, "/layout/chassis");
                        let n_blocks = drt
                            .get("layout")
                            .and_then(|l| l.get("blocks"))
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(0);
                        let n_surf = drt
                            .get("layout")
                            .and_then(|l| l.get("surface_mounts"))
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(0);
                        let n_ext = drt
                            .get("layout")
                            .and_then(|l| l.get("external_mounts"))
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(0);
                        let shield_cur = f(drt, "/shield_pool_milli");
                        let shield_max = f(drt, "/max_shield_pool_milli");
                        let thrust_bp = i(drt, "/mobility/effective_thrust_bp");
                        let gear = s(drt, "/weapon_gear");
                        out.push_str(&format!(
                            "      [MULTI-DECK] chassis={ch} cells={n_blocks} armor_faces={n_surf} ext_mounts={n_ext} shield={shield_cur:.0}/{shield_max:.0} thrust={} gear={gear}\n",
                            fmt_bp(thrust_bp),
                        ));
                    }
                    // --- [p4a-workshop-voyager] ---
                    let ws_cells = i(sc, "/component_workshop_cells");
                    let has_comp_stock = sc
                        .get("shipboard_component_stock")
                        .and_then(Value::as_object)
                        .is_some_and(|m| !m.is_empty());
                    if ws_cells > 0 || has_comp_stock {
                        let comp_str = sc
                            .get("shipboard_component_stock")
                            .and_then(Value::as_object)
                            .map(|m| {
                                m.iter()
                                    .map(|(k, v)| format!("{k}:{}", v.as_u64().unwrap_or(0)))
                                    .collect::<Vec<_>>()
                                    .join(",")
                            })
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "none".to_string());
                        let fab_m = i(sc, "/workshop_daily_fab_milli").max(0);
                        out.push_str(&format!(
                            "      [ONBOARD-WORKSHOP] cells={}/{} enabled={} target={} fab_rate={}.{:02}/d prog={}/1000 stock=[{}] bom_saved={:.1}Cr | configure_shipboard_workshop ship_id={} target_component_kind=<auto|propulsion_kit|fire_control_module|turret_assembly|specialty_hold_rig> enabled=<true|false>\n",
                            i(sc, "/intact_workshop_cells"),
                            ws_cells,
                            b(sc, "/workshop_enabled"),
                            s(sc, "/workshop_target_component"),
                            fab_m / 1000,
                            (fab_m % 1000) / 10,
                            i(sc, "/workshop_progress_milli"),
                            comp_str,
                            f(sc, "/cumulative_refit_bom_saved"),
                            s(sh, "/id"),
                        ));
                    }
                }
            }
        }
    }
    // --- [lifecycle-sla-maintenance] ---
    if let Some(ships) = view.pointer("/military/ships").and_then(Value::as_array) {
        let maint_ships: Vec<&Value> = ships
            .iter()
            .filter(|sh| sh.get("maintenance").is_some_and(Value::is_object))
            .collect();
        if !maint_ships.is_empty() {
            out.push_str(&format!(
                "  [FLEET SLA & PART MAINTENANCE ({} hulls)]\n",
                maint_ships.len()
            ));
            for sh in maint_ships {
                if let Some(mt) = sh.get("maintenance").filter(|v| v.is_object()) {
                    if let Some(margin) = mt.get("service_margin") {
                        out.push_str(&format!("    {} SLA net={margin} Cr\n", s(sh, "/id")));
                    }
                    let parts_len = mt
                        .get("parts")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    out.push_str(&format!(
                        "    {} ({}) builder={} hull_rel={} mult={:.2}x sla_due={:.1}/m paid={:.1} (tot {:.1}) deferred={}m parts={} destroyed={} scrapped={} malfunctions={}\n",
                        s(sh, "/id"),
                        s(sh, "/name"),
                        s(mt, "/builder_corp_id"),
                        fmt_bp(i(mt, "/hull_reliability_bp")),
                        i(mt, "/upkeep_mult_bp") as f64 / 10_000.0,
                        f(mt, "/last_month_sla_due"),
                        f(mt, "/last_month_sla_paid"),
                        f(mt, "/cumulative_sla_paid"),
                        i(mt, "/deferred_months"),
                        parts_len,
                        i(mt, "/destroyed_parts_count"),
                        i(mt, "/retired_parts_count"),
                        i(mt, "/combat_malfunctions_suffered"),
                    ));
                }
            }
        }
    }
}

fn render_contracts(out: &mut String, view: &Value) {
    out.push_str(&format!(
        "[CHARTER & CONTRACTS] corp_tax={} profit_share={} audit={} arms_export={}\n",
        fmt_bp(i(view, "/charter/corp_tax_bp")),
        fmt_bp(i(view, "/charter/profit_share_bp")),
        b(view, "/charter/audit_right"),
        b(view, "/charter/arms_export"),
    ));
    if let Some(corp) = view.get("corp") {
        let cname = s(corp, "/name");
        if !cname.is_empty() {
            let cash_str = corp
                .get("cash")
                .and_then(Value::as_f64)
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "hidden".into());
            let wages_due = f(corp, "/wages_payable");
            let overdue = f(corp, "/bank_overdue");
            let floor = f(corp, "/recovery_cash_floor");
            let distress_m = i(corp, "/distress_months");
            let recv = b(corp, "/receivership_active");
            out.push_str(&format!(
                "  [HOST MEGACORP] {} ({}) cash={} wages_due={:.1} overdue={:.1} recovery_floor={:.1} distress={}m receivership={}",
                cname,
                s(corp, "/id"),
                cash_str,
                wages_due,
                overdue,
                floor,
                distress_m,
                recv,
            ));
            if recv || distress_m > 0 || wages_due > 0.0 {
                out.push_str(" | rescue: subsidize_player_corp amount=600");
                if recv {
                    out.push_str(" OR resolve_receivership branch=1|2|3");
                }
            }
            out.push('\n');
        }
    }
    if let Some(rfqs) = view.pointer("/contracts/tenders").and_then(Value::as_array) {
        out.push_str(&format!("  Tenders/RFQs ({}) · 授标或征用时支付全款\n", rfqs.len()));
        for r in rfqs {
            let buyer_lbl = if !s(r, "/buyer_polity_name").is_empty() {
                format!("{}({})", s(r, "/buyer_polity_name"), s(r, "/buyer_polity"))
            } else {
                s(r, "/buyer_polity").to_string()
            };
            let seller_lbl = if !s(r, "/corp_quote_seller_name").is_empty() {
                let sp = s(r, "/corp_quote_seller_polity_name");
                let tag = if s(r, "/corp_quote_seller_polity_id") == s(r, "/buyer_polity") {
                    "本国巨企"
                } else {
                    "跨国巨企"
                };
                format!("{}[{tag}·{sp}]", s(r, "/corp_quote_seller_name"))
            } else {
                "巨企报价".to_string()
            };
            out.push_str(&format!(
                "    {} ({}) buyer={} hull={} qty={} status={} deadline=d{}\n",
                s(r, "/id"),
                s(r, "/title"),
                buyer_lbl,
                s(r, "/hull_class"),
                i(r, "/quantity"),
                s(r, "/status"),
                i(r, "/deadline_day"),
            ));
            out.push_str(&format!(
                "    {}={} · {} 报价={} 可选={}\n",
                seller_lbl,
                r["corp_quote_unit_price"],
                s(r, "/npc_anchor_name"),
                r["npc_anchor_unit_price"],
                r["partner_available"]
            ));
        }
    }
    if let Some(contracts) = view.pointer("/contracts/procurements").and_then(Value::as_array) {
        for contract in contracts {
            // --- [phase0-clock-ledger] ---
            let mode_tag = match contract.get("settlement_mode").and_then(Value::as_str) {
                Some("rolling_milestone") => {
                    let cur = contract.pointer("/milestone_schedule/current_stage").and_then(Value::as_u64).unwrap_or(0) + 1;
                    let tot = contract.pointer("/milestone_schedule/stages").and_then(Value::as_array).map_or(0, Vec::len);
                    let hold = contract.pointer("/milestone_schedule/funding_hold_days").and_then(Value::as_u64).unwrap_or(0);
                    let layup = contract.pointer("/milestone_schedule/in_layup_mooring").and_then(Value::as_bool).unwrap_or(false);
                    if layup {
                        format!(" [RollingMilestone S{cur}/{tot} · 轨道封存 {hold}d]")
                    } else if hold > 0 {
                        format!(" [RollingMilestone S{cur}/{tot} · 断供待资 {hold}d]")
                    } else {
                        format!(" [RollingMilestone S{cur}/{tot}]")
                    }
                }
                _ => String::new(),
            };
            out.push_str(&format!(
                "  军购 {} buyer={} seller={} status={} total={:.3} deadline=d{}{}\n",
                s(contract, "/id"), s(contract, "/buyer_polity"), s(contract, "/seller_id"),
                s(contract, "/status"), f(contract, "/total_price"), i(contract, "/deadline_day"),
                mode_tag,
            ));
            for lot in contract["lots"].as_array().into_iter().flatten() {
                let paid = b(lot, "/advance_released") && b(lot, "/progress_released")
                    && b(lot, "/retention_released");
                out.push_str(&format!(
                    "    {} {} {} job={} ship={}\n", s(lot, "/lot_id"), s(lot, "/status"),
                    if paid { "已付全款" } else { "待结清" },
                    s(lot, "/build_job_id"), s(lot, "/delivered_ship_id"),
                ));
            }
        }
    }
    if let Some(aucs) = view.pointer("/contracts/auctions").and_then(Value::as_array) {
        if !aucs.is_empty() {
            out.push_str(&format!("  Concession Auctions ({}):\n", aucs.len()));
            for a in aucs {
                out.push_str(&format!(
                    "    {} planet={} res={} min_upfront={:.0} royalty={}\n",
                    s(a, "/id"),
                    s(a, "/planet_id"),
                    s(a, "/resource_id"),
                    f(a, "/min_upfront"),
                    fmt_bp(i(a, "/royalty_bp")),
                ));
            }
        }
    }
    if let Some(sv_ords) = view.pointer("/contracts/survey_ship_orders").and_then(Value::as_array) {
        if !sv_ords.is_empty() {
            out.push_str(&format!("  Survey Ship Orders ({}) · 接单收全款\n", sv_ords.len()));
            for so in sv_ords {
                out.push_str(&format!(
                    "    {} agency={} hull={} min_cap={} reward={:.1} expires=d{}\n",
                    s(so, "/id"),
                    s(so, "/agency_name"),
                    s(so, "/hull_class"),
                    fmt_bp(i(so, "/min_capability_bp")),
                    f(so, "/reward_trade"),
                    i(so, "/expires_day"),
                ));
            }
        }
    }
    // --- [prototype-pitch-ai] Blueprint Pitch, Max-3-Round Negotiation & Sea-Trial Calibration ---
    if let Some(pb) = view.pointer("/contracts/pitch_book").filter(|v| v.is_object()) {
        let cred = i(pb, "/corp_credibility_bp");
        let props = pb.get("proposals").and_then(Value::as_array);
        let refits = pb.get("active_refit_jobs").and_then(Value::as_array);
        let testbeds = pb.get("testbed_ships").and_then(Value::as_array);
        let outfits = pb.get("active_outfitting_jobs").and_then(Value::as_array);
        out.push_str(&format!(
            "  [BLUEPRINT PITCH & SEA-TRIAL CALIBRATION] corp_credibility={} | proposals={} | testbeds={} | outfitting={} | active_refits={}\n",
            fmt_bp(cred),
            props.map_or(0, Vec::len),
            testbeds.map_or(0, Vec::len),
            outfits.map_or(0, Vec::len),
            refits.map_or(0, Vec::len),
        ));
        if let Some(tarr) = testbeds {
            for tb in tarr {
                out.push_str(&format!(
                    "    [TESTBED] {} ({}) mounted={}({}) test_mo={} rel_gain=+{} {}\n",
                    s(tb, "/ship_name"),
                    s(tb, "/ship_id"),
                    s(tb, "/mounted_component_name"),
                    s(tb, "/mounted_component_id"),
                    i(tb, "/cumulative_test_months"),
                    fmt_bp(i(tb, "/cumulative_reliability_gain_bp")),
                    if tb.get("was_secondhand").and_then(Value::as_bool).unwrap_or(false) { "[二手改装]" } else { "" },
                ));
            }
        }
        if let Some(oarr) = outfits {
            for oj in oarr {
                out.push_str(&format!(
                    "    [OUTFIT-LEAD] {} ship={} bp={} progress={}% ({}/{}h) rev={}\n",
                    s(oj, "/id"),
                    s(oj, "/ship_id"),
                    s(oj, "/blueprint_name"),
                    i(oj, "/progress_pct"),
                    i(oj, "/completed_labor"),
                    i(oj, "/total_labor"),
                    s(oj, "/revision_directive"),
                ));
            }
        }
        if let Some(econs) = pb.get("slipway_economics").and_then(Value::as_array) {
            if !econs.is_empty() {
                let parts: Vec<String> = econs
                    .iter()
                    .map(|ec| {
                        format!(
                            "{}({:.1}Cr/d,{:.2}x,refit={:.1}Cr/d)",
                            s(ec, "/yard_scale"),
                            f(ec, "/net_profit_per_slipway_day"),
                            (i(ec, "/margin_ratio_vs_small_bp") as f64) / 10_000.0,
                            f(ec, "/refit_net_profit_per_slipway_day"),
                        )
                    })
                    .collect();
                out.push_str(&format!("    Slipway Net Profit/Day: {}\n", parts.join(" | ")));
            }
        }
        if let Some(arr) = props {
            for p in arr {
                let pid = s(p, "/id");
                let st = s(p, "/stage_kind");
                let rnd = i(p, "/negotiation_round");
                let unc = fmt_bp(i(p, "/uncertainty_bp"));
                let pred = format!(
                    "pred[fire={:.1} dv={} arm={:.1}]",
                    f(p, "/predicted_firepower_milli") / 1000.0,
                    i(p, "/predicted_dv_milli"),
                    f(p, "/predicted_armor_milli") / 1000.0,
                );
                let meas = if p.get("measured_firepower_milli").is_some_and(|v| !v.is_null()) {
                    format!(
                        " -> meas[fire={:.1}({:+}) dv={}({:+}) arm={:.1}({:+}) cost_d={:+} out={}]",
                        f(p, "/measured_firepower_milli") / 1000.0,
                        fmt_bp(i(p, "/firepower_delta_bp")),
                        i(p, "/measured_dv_milli"),
                        fmt_bp(i(p, "/dv_delta_bp")),
                        f(p, "/measured_armor_milli") / 1000.0,
                        fmt_bp(i(p, "/armor_delta_bp")),
                        fmt_bp(i(p, "/real_cost_delta_bp")),
                        s(p, "/sea_trial_outcome"),
                    )
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "    {pid} bp={}({}) kind={} target={} stage={st}(r{rnd}/3) ask={:.1} offer={:.1} agreed={:.1} unc=±{unc} | {pred}{meas}\n",
                    s(p, "/blueprint_name"),
                    s(p, "/blueprint_id"),
                    s(p, "/pitch_kind"),
                    s(p, "/target_polity_id"),
                    f(p, "/current_ask_price"),
                    f(p, "/lord_counter_price"),
                    f(p, "/agreed_prototype_price"),
                ));
                if let Some(last_note) = p
                    .get("admiralty_notes")
                    .and_then(Value::as_array)
                    .and_then(|a| a.last())
                    .and_then(Value::as_str)
                {
                    out.push_str(&format!("      note: {last_note}\n"));
                }
            }
        }
        if let Some(rarr) = refits {
            for r in rarr {
                let style = s(r, "/execution_style_zh");
                let phase = if i(r, "/recall_transit_days_remaining") > 0 {
                    format!("召回航行余{}d", i(r, "/recall_transit_days_remaining"))
                } else if s(r, "/execution_style") == "rolling_zone_exterior" {
                    format!("局部轮流改装 {}%", i(r, "/progress_pct"))
                } else {
                    format!("船坞扣留改装 {}%", i(r, "/progress_pct"))
                };
                out.push_str(&format!(
                    "    [REFIT] {} ship={}({}) -> {} [{}] price={:.1}(旧件抵扣-{:.1}) {} ({}/{} labor) vet_rel={}\n",
                    s(r, "/id"),
                    s(r, "/ship_name"),
                    s(r, "/ship_id"),
                    s(r, "/target_blueprint_name"),
                    style,
                    f(r, "/contract_price"),
                    f(r, "/old_parts_salvage_credit"),
                    phase,
                    i(r, "/completed_labor"),
                    i(r, "/total_labor"),
                    fmt_bp(i(r, "/inherited_reliability_bp")),
                ));
            }
        }
    }
    // --- [phase2-voyager-nomads] Voyager & Nomad Capital Ark Commissions ---
    if let Some(vb) = view.pointer("/governance/voyager_book").filter(|v| v.is_object()) {
        let comms = vb.get("open_commissions").and_then(Value::as_array);
        let nomads = vb.get("nomad_guilds").and_then(Value::as_array);
        out.push_str(&format!(
            "  [远洋特许巨轮与星海自由游商船团] open_commissions={} | nomad_guilds={} | capital_berths_free={}/{}\n",
            comms.map_or(0, Vec::len),
            nomads.map_or(0, Vec::len),
            i(vb, "/capital_berths_free"),
            i(vb, "/capital_berths_total"),
        ));
        if let Some(carr) = comms {
            for c in carr {
                out.push_str(&format!(
                    "    [COMMISSION] {} ({}) client={} price={:.1} (75% adv={:.1} + 25% ret={:.1}) scale={} left={}d\n",
                    s(c, "/commission_id"),
                    s(c, "/title_zh"),
                    s(c, "/client_name"),
                    f(c, "/offered_price"),
                    f(c, "/advance_tranche"),
                    f(c, "/delivery_retention"),
                    s(c, "/yard_scale"),
                    i(c, "/days_left"),
                ));
            }
            if !carr.is_empty() {
                out.push_str("    cmd: accept_voyager_or_nomad_commission commission_id=<id> [blueprint_id=<bp_id>] [existing_ship_id=<ship_id>]\n");
            }
        }
        if let Some(narr) = nomads {
            for g in narr {
                out.push_str(&format!(
                    "    [NOMAD] {} ({}) cash={:.1}/{:.0}({}%) ships={}({}p) sys={}->{}({}d) profit={:.1} dues={:.1}\n",
                    s(g, "/guild_id"),
                    s(g, "/name"),
                    f(g, "/cash"),
                    f(g, "/commission_threshold"),
                    i(g, "/threshold_progress_pct"),
                    i(g, "/ship_count"),
                    i(g, "/embarked_persons"),
                    s(g, "/current_system_name"),
                    s(g, "/dest_system_name"),
                    i(g, "/travel_days_left"),
                    f(g, "/cumulative_arbitrage_profit"),
                    f(g, "/cumulative_tariffs_and_dues_paid"),
                ));
            }
        }
        if let Some(ch_arr) = vb.get("charters").and_then(Value::as_array) {
            for ch in ch_arr {
                if i(ch, "/voyager_tech_gen") >= 1
                    && matches!(s(ch, "/stage_kind"), "operating" | "distressed" | "shipbuilding")
                {
                    let pat_str = ch
                        .get("published_patent_ids")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","))
                        .filter(|x| !x.is_empty())
                        .unwrap_or_else(|| "-".to_string());
                    out.push_str(&format!(
                        "    [VOYAGER-R&D] {} ({}) Gen.{} RD={}/{} self_upgraded_blocks={} Block={} patents=[{}]\n",
                        s(ch, "/house_id"),
                        s(ch, "/house_name"),
                        i(ch, "/voyager_tech_gen").max(1),
                        i(ch, "/voyager_rd_points"),
                        i(ch, "/voyager_rd_threshold"),
                        i(ch, "/self_upgraded_blocks"),
                        i(ch, "/flagship_block_number").max(1),
                        pat_str,
                    ));
                }
            }
        }
    }
    // --- [p3-blindbox-century] Deep-Space Mystery BlindBoxEncounter & Relic R&D ---
    let bb_opt = view
        .get("blind_box")
        .filter(|v| v.is_object())
        .or_else(|| view.pointer("/contracts/blind_box_book").filter(|v| v.is_object()));
    if let Some(bb) = bb_opt {
        let pend = bb.get("pending_anomalies").and_then(Value::as_array);
        let samples = bb.get("relic_samples").and_then(Value::as_array);
        let reps = bb.get("recent_reports").and_then(Value::as_array);
        let pend_len = pend.map_or(0, Vec::len);
        let unredeemed = i(bb, "/unredeemed_sample_count");
        let tot_trig = i(bb, "/total_encounters_triggered");
        if pend_len > 0 || unredeemed > 0 || tot_trig > 0 {
            out.push_str(&format!(
                "  [深空神秘盲盒预警与异星科研样本库] pending_alerts={} unredeemed_samples={} | triggered={} detours={} harvested={} redeemed={}\n",
                pend_len,
                unredeemed,
                tot_trig,
                i(bb, "/total_detours_taken"),
                i(bb, "/total_relics_harvested"),
                i(bb, "/total_relics_redeemed"),
            ));
            if let Some(parr) = pend {
                for a in parr {
                    out.push_str(&format!(
                        "    [ALERT] {} ship={}({}) leg={}->{} rem={} sensor={} sig=\"{}\" detour_cost=+{}fuel/+{}d(ok={}) exp=D{}\n",
                        s(a, "/id"),
                        s(a, "/primary_ship_name"),
                        s(a, "/primary_ship_id"),
                        s(a, "/from_system_name"),
                        s(a, "/to_system_name"),
                        fmt_bp(i(a, "/route_remoteness_bp")),
                        fmt_bp(i(a, "/sensor_rating_bp")),
                        s(a, "/fuzzy_signature_title_zh"),
                        fmt_bp(i(a, "/detour_extra_fuel_bp")),
                        i(a, "/detour_extra_days"),
                        b(a, "/can_afford_detour_fuel"),
                        i(a, "/expires_day"),
                    ));
                }
                if !parr.is_empty() {
                    out.push_str("    cmd: resolve_blind_box_anomaly anomaly_id=<id> tactic=<investigate_and_engage|evasive_detour|seal_bulkheads_and_brace>\n");
                }
            }
            if let Some(sarr) = samples {
                for sp in sarr.iter().filter(|x| !b(x, "/redeemed")) {
                    out.push_str(&format!(
                        "    [RELIC] {} ({}) ship={} rd_bonus=+{:.0} rec_frontier={}({})\n",
                        s(sp, "/id"),
                        s(sp, "/label_zh"),
                        s(sp, "/source_ship_name"),
                        f(sp, "/rd_work_bonus"),
                        s(sp, "/recommended_frontier"),
                        s(sp, "/recommended_frontier_label_zh"),
                    ));
                }
                if unredeemed > 0 {
                    out.push_str("    cmd: redeem_blind_box_sample_for_rd sample_id=<id> target_frontier=<KeelGravityMaterials|MagneticTorchPropulsion|ThermalSuperconductors|FireControlSupercomputing|HeavyNavalOrdnance|ClosedLoopBiosphere|SpaceFoldAndComms>\n");
                }
            }
            if let Some(rarr) = reps {
                for r in rarr.iter().take(3) {
                    out.push_str(&format!(
                        "    [LOG] D{} {} [{} / {}] stress={} hp_lost={:.0} cas={} bounty={:.1}\n",
                        i(r, "/day"),
                        s(r, "/primary_ship_name"),
                        s(r, "/archetype_title_zh"),
                        s(r, "/tactic_label_zh"),
                        fmt_bp(i(r, "/post_impact_edge_util_bp")),
                        f(r, "/hull_damage_milli") / 1000.0,
                        i(r, "/casualties_persons"),
                        f(r, "/bounty_cash_awarded"),
                    ));
                }
            }
        }
    }
    // --- [p4b-regional-yards] Competing Regional Shipyards, 2A Shared Techs & Imperial Atrophy (Corp View) ---
    if let Some(rsb) = view.get("regional_shipyards").filter(|v| v.is_object()) {
        let yards = rsb.get("yards").and_then(Value::as_array);
        let shared = rsb
            .pointer("/tech_sharing/entries")
            .and_then(Value::as_array);
        out.push_str(&format!(
            "  [国内地方船厂竞争态势与2A法定技术共享池] active_regional_yards={} bays={} | imp_pref={} prof(S/M/C)={}/{}/{} stage={}({}) | royalties(earned={:.1} / paid_to_reg={:.1})\n",
            i(rsb, "/active_regional_yard_count"),
            i(rsb, "/total_regional_slipway_bays"),
            fmt_bp(i(rsb, "/imperial_yard_preference_bp")),
            fmt_bp(i(rsb, "/imperial_health/small_proficiency_bp")),
            fmt_bp(i(rsb, "/imperial_health/medium_proficiency_bp")),
            fmt_bp(i(rsb, "/imperial_health/capital_proficiency_bp")),
            s(rsb, "/imperial_health/atrophy_stage"),
            s(rsb, "/imperial_health/atrophy_label_zh"),
            f(rsb, "/tech_sharing/cumulative_royalties_to_imperial_corp"),
            f(rsb, "/tech_sharing/cumulative_royalties_to_regional_yards"),
        ));
        if let Some(yarr) = yards {
            for y in yarr {
                out.push_str(&format!(
                    "    [COMPETITOR_YARD] {} ({}) planet={} scale={} bays={} prof(S/M/C)={}/{}/{} spec={} shutdown={} deliv={}\n",
                    s(y, "/yard_id"),
                    s(y, "/name_zh"),
                    s(y, "/planet_name"),
                    s(y, "/max_yard_scale"),
                    i(y, "/slipway_bays"),
                    fmt_bp(i(y, "/small_proficiency_bp")),
                    fmt_bp(i(y, "/medium_proficiency_bp")),
                    fmt_bp(i(y, "/capital_proficiency_bp")),
                    s(y, "/specialization_label_zh"),
                    b(y, "/is_shutdown_by_crown"),
                    i(y, "/completed_deliveries"),
                ));
            }
        }
        if let Some(sarr) = shared {
            for e in sarr.iter().take(6) {
                out.push_str(&format!(
                    "    [2A_SHARED] {} \"{}\" creator=\"{}\" unlocked={}(unlock=D{}) bp_id={} royalty={} uses={} paid={:.1}\n",
                    s(e, "/entry_id"),
                    s(e, "/title_zh"),
                    s(e, "/creator_label_zh"),
                    b(e, "/is_unlocked"),
                    i(e, "/shared_unlock_day"),
                    s(e, "/diffused_corp_blueprint_id"),
                    fmt_bp(i(e, "/royalty_bp")),
                    i(e, "/times_licensed_builds"),
                    f(e, "/cumulative_royalties_paid"),
                ));
            }
        }
    }
}

fn comp_stage_str(stage: &Value) -> String {
    if let Some(st) = stage.as_str() {
        return st.to_string();
    }
    if let Some(st) = stage.get("state").and_then(Value::as_str) {
        if st == "bench_testing" {
            let left = i(stage, "/days_left");
            let tot = i(stage, "/total_days");
            return format!("bench_testing({left}/{tot}d)");
        }
        return st.to_string();
    }
    "unknown".to_string()
}

fn render_corp_science(out: &mut String, view: &Value) {
    let Some(sci) = view.pointer("/corp/science").filter(|v| !v.is_null()) else {
        out.push_str("[CORP SCIENCE] (not visible from current seat)\n");
        return;
    };
    if let Some(marks) = sci.get("fom_thresholds_bp") {
        out.push_str(&format!("  FoM Gen.2–6 (bp) {marks}\n"));
    }
    let procs: Vec<&str> = sci
        .get("unlocked_processes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    out.push_str(&format!(
        "[CORP SCIENCE & PROTOTYPES] basic={:.0}/m | materials={:.0}/m | unlocked_procs=[{}]\n",
        f(sci, "/basic_monthly_budget"),
        f(sci, "/materials_monthly_budget"),
        procs.join(","),
    ));
    if let Some(ms) = sci.get("maintenance_summary").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [AFTERMARKET FLEET SLA & PART UPKEEP] maintained_hulls={} active_parts={} (vendor_licensed={}) destroyed_or_scrapped_parts={} | sla_rev={:.1}/m (tot {:.1}) | vendor_part_upkeep={:.1}/m (tot {:.1}) | inhouse_service={:.1}/m (tot {:.1})\n",
            i(ms, "/active_maintained_hulls"),
            i(ms, "/active_maintained_parts"),
            i(ms, "/vendor_sourced_active_parts"),
            i(ms, "/destroyed_or_scrapped_parts_total"),
            f(ms, "/last_month_sla_revenue"),
            f(ms, "/cumulative_sla_revenue"),
            f(ms, "/last_month_vendor_part_upkeep"),
            f(ms, "/cumulative_vendor_part_upkeep"),
            f(ms, "/last_month_inhouse_service_cost"),
            f(ms, "/cumulative_inhouse_service_cost"),
        ));
    }
    if let Some(doms) = sci
        .get("cosmic_domains")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        out.push_str(&format!(
            "  [COSMIC PHYSICS DOMAINS (6 · law_epoch={} · probe_cost={} Cr)]\n",
            i(sci, "/law_epoch"),
            i(sci, "/probe_cost_cr"),
        ));
        for d in doms {
            let dom_id = s(d, "/domain_id");
            let mat_id = s(d, "/slice_material_id");
            let slice_x2 = i(d, "/slice/x2_bp");
            let slice_scale = i(d, "/slice/scale_bp");
            let slice_u1 = i(d, "/slice/u1_bp");
            let slice_u2 = i(d, "/slice/u2_bp");
            out.push_str(&format!(
                "    {} ({}) tier={} obs={}/{} MAD={}bp RMS={}bp fail_m={} | slice(x2={} mat={} scale={} u={},{})\n",
                dom_id,
                s(d, "/label_zh"),
                s(d, "/active_tier"),
                i(d, "/n_ok_observations"),
                i(d, "/n_observations"),
                i(d, "/mad_raw_bp"),
                i(d, "/residual_rms_bp"),
                i(d, "/monthly_failures"),
                slice_x2,
                mat_id,
                slice_scale,
                slice_u1,
                slice_u2,
            ));
            if let Some(pt) = d.get("pending_confirmation_target").and_then(Value::as_array) {
                if pt.len() == 2 {
                    out.push_str(&format!(
                        "      [PENDING-CONFIRM {}] target=({}, {})\n",
                        s(d, "/pending_confirmation_tier"),
                        pt[0].as_i64().unwrap_or(0),
                        pt[1].as_i64().unwrap_or(0),
                    ));
                }
            }
            if let Some(cls) = d
                .get("anomaly_clusters")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
            {
                let cl_desc: Vec<String> = cls
                    .iter()
                    .map(|c| {
                        format!(
                            "({},{}) res={:+}bp n={} {}",
                            i(c, "/center_x1_bp"),
                            i(c, "/center_x2_bp"),
                            i(c, "/peak_residual_bp"),
                            i(c, "/member_count"),
                            if b(c, "/confirmed") { "CONFIRMED" } else { "unconfirmed" }
                        )
                    })
                    .collect();
                out.push_str(&format!("      anomalies: {}\n", cl_desc.join(" | ")));
            }
            if let Some(pts) = d.get("curve_points").and_then(Value::as_array) {
                let sample_row: Vec<String> = pts
                    .iter()
                    .step_by(2)
                    .map(|p| {
                        let k = match s(p, "/point_kind") {
                            "fitted" => "F",
                            "cliff_break" => "CLIFF",
                            _ => "UNK",
                        };
                        format!(
                            "{}:{}±{}[{}]",
                            i(p, "/x1_bp"),
                            i(p, "/y_bp"),
                            i(p, "/uncertainty_bp"),
                            k
                        )
                    })
                    .collect();
                out.push_str(&format!("      curve: {}\n", sample_row.join(" ")));
            }
            if let Some(probes) = d.get("recommended_probes").and_then(Value::as_array) {
                for p in probes {
                    out.push_str(&format!(
                        "      probe[{}]: y~{}±{} p_fail={} | cmd: schedule_science_probe domain_id={} intensity_bp={} tuning_bp={} material_family={} scale_bp={}\n",
                        s(p, "/tier"),
                        i(p, "/expected_yield_bp"),
                        i(p, "/uncertainty_bp"),
                        fmt_bp(i(p, "/p_fail_est_bp")),
                        dom_id,
                        i(p, "/x1_bp"),
                        i(p, "/x2_bp"),
                        mat_id,
                        slice_scale,
                    ));
                }
            }
        }
    }
    if let Some(laws) = sci.get("physics_laws").and_then(Value::as_array) {
        out.push_str("  Physics Laws (4):\n");
        for l in laws {
            out.push_str(&format!(
                "    {:<18} fit={} est_sweet={}bp err=+/-{} tests={} weight={}\n",
                s(l, "/domain"),
                fmt_bp(i(l, "/fit_precision_bp")),
                i(l, "/estimated_sweet_spot_bp"),
                fmt_bp(i(l, "/uncertainty_band_bp")),
                i(l, "/empirical_test_count"),
                fmt_bp(i(l, "/allocated_weight_bp")),
            ));
        }
    }
    if let Some(mats) = sci.get("materials").and_then(Value::as_array) {
        out.push_str("  Materials Science (4):\n");
        for m in mats {
            out.push_str(&format!(
                "    {:<18} Mk.{} char={} safe_inten={}bp feed={} tests={} weight={}\n",
                s(m, "/family"),
                i(m, "/grade_unlocked"),
                fmt_bp(i(m, "/characterization_bp")),
                i(m, "/estimated_safe_intensity_bp"),
                s(m, "/feed_resource"),
                i(m, "/empirical_test_count"),
                fmt_bp(i(m, "/allocated_weight_bp")),
            ));
        }
    }
    if let Some(comps) = sci.get("components").and_then(Value::as_array) {
        let custom: Vec<&Value> = comps.iter().filter(|c| !b(c, "/is_baseline_gen0")).collect();
        let gen0_cnt = comps.len().saturating_sub(custom.len());
        out.push_str(&format!(
            "  Components (custom={}, gen0_baseline={}):\n",
            custom.len(),
            gen0_cnt
        ));
        for c in custom {
            let stg = comp_stage_str(c.get("stage").unwrap_or(&Value::Null));
            let specs = c
                .get("measured_specs")
                .filter(|v| !v.is_null())
                .or_else(|| c.get("predicted_specs"));
            let innov = specs.map(|sp| i(sp, "/innovation_score_bp")).unwrap_or(10_000);
            let rel = specs.map(|sp| i(sp, "/reliability_bp")).unwrap_or(9_000);
            out.push_str(&format!(
                "    {} ({}) Rev.{} [{}:{}] mat={} proc={} inten={} tune={} stage={} innov={:.2}x rel={} (teeth={}->target={} upkeep={:.2}x [bench={} trial={} combat={} pm={}]) pat={}\n",
                s(c, "/id"),
                s(c, "/name"),
                i(c, "/revision"),
                s(c, "/category"),
                s(c, "/subtype"),
                s(c, "/material_family"),
                s(c, "/process_id"),
                i(c, "/intensity_bp"),
                i(c, "/tuning_bp"),
                stg,
                innov as f64 / 10_000.0,
                fmt_bp(rel),
                fmt_bp(i(c, "/initial_teething_rel_bp")),
                fmt_bp(i(c, "/target_mature_rel_bp")),
                i(c, "/upkeep_mult_bp") as f64 / 10_000.0,
                i(c, "/bench_test_cycles"),
                i(c, "/sea_trial_cycles"),
                i(c, "/combat_stress_cycles"),
                i(c, "/fleet_operating_part_months"),
                c.get("patent_id").and_then(Value::as_str).unwrap_or("-"),
            ));
            if let Some(rep) = c.get("last_report").filter(|v| !v.is_null()) {
                out.push_str(&format!(
                    "      last_test(Rev.{} d{}): meas={}bp pred={}bp stress_margin={}bp hint=\"{}\" fail=\"{}\"\n",
                    i(rep, "/revision_tested"),
                    i(rep, "/day"),
                    i(rep, "/measured_yield_bp"),
                    i(rep, "/predicted_yield_bp"),
                    i(rep, "/stress_margin_bp"),
                    s(rep, "/tuning_hint"),
                    rep.get("failure_mode").and_then(Value::as_str).unwrap_or("none"),
                ));
            }
        }
    }
    if let Some(pats) = sci.get("patents").and_then(Value::as_array) {
        out.push_str(&format!("  Patents ({}):\n", pats.len()));
        for p in pats {
            out.push_str(&format!(
                "    {} ({}) kind={} target={} policy={} est={:.1}/m earned={:.1}\n",
                s(p, "/id"),
                s(p, "/title"),
                s(p, "/target_kind"),
                s(p, "/target_id"),
                s(p, "/policy"),
                f(p, "/monthly_royalty_est"),
                f(p, "/total_royalties_earned"),
            ));
        }
    }

    // --- [phase2-patent-ecosystem] Multi-Frontier R&D, PatentExchange & 3-Tier Supply Flywheel ---
    if let Some(pe) = view.get("patent_ecosystem").filter(|v| v.is_object()) {
        let keels: Vec<&str> = pe
            .get("unlocked_keel_materials")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        out.push_str(&format!(
            "[UNIFIED R&D, PATENT EXCHANGE & 3-TIER SUPPLY] active_frontiers={} org_mult={}x (zero artificial count fine) budget_per_frontier={:.0}/m req_total={:.0}/m paid_last_m={:.0} keels=[{}] pat_royalties={:.1}/m (tot {:.1}) vendor_div={:.1}/m (tot {:.1}) anti_monopoly_levy={:.1}/m\n",
            i(pe, "/active_count"),
            i(pe, "/org_cost_multiplier"),
            f(pe, "/monthly_budget_per_frontier"),
            f(pe, "/total_monthly_required_cost"),
            f(pe, "/last_month_paid_rd_cost"),
            keels.join(","),
            f(pe, "/last_month_patent_royalties_to_corp"),
            f(pe, "/cumulative_patent_royalties_to_corp"),
            f(pe, "/last_month_vendor_dividends_to_corp"),
            f(pe, "/cumulative_vendor_dividends_to_corp"),
            f(pe, "/last_month_anti_monopoly_levy"),
        ));
        if let Some(pic) = pe.get("private_innovation_climate").filter(|v| v.is_object()) {
            let neglected: Vec<&str> = pic
                .get("monopoly_neglected_frontiers_zh")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            out.push_str(&format!(
                "  [PRIVATE CAPITAL & SOCIAL INNOVATION] tax={} dev={} basic_sci={} priv_cap_idx={} priv_rd_eff={:.2}x neglect_margin=+{} venture={:.1}/m (tot {:.1}) forced_broad_rd={} neglected=[{}]\n",
                fmt_bp(i(pic, "/effective_tax_bp")),
                fmt_bp(i(pic, "/social_development_bp")),
                fmt_bp(i(pic, "/basic_science_foundation_bp")),
                fmt_bp(i(pic, "/private_capital_index_bp")),
                i(pic, "/private_rd_efficiency_bp") as f64 / 10_000.0,
                fmt_bp(i(pic, "/neglect_margin_bonus_bp")),
                f(pic, "/last_month_venture_inflow"),
                f(pic, "/cumulative_venture_inflow"),
                b(pic, "/corp_forced_broad_rd"),
                neglected.join(","),
            ));
        }
        if let Some(fs) = pe.get("frontiers").and_then(Value::as_array) {
            out.push_str("  Frontiers (6 · Metric-Threshold Gen & Focus Ceiling):\n");
            for fr in fs {
                out.push_str(&format!(
                    "    {:<27} ({}) active={} focus={} own=Gen.{}({:.2}x) eff=Gen.{}({:.2}x) ceil={:.2}x(Gen.{}) next_th={:.2}x gal=Gen.{} pub_pool=Gen.{} samples={} route=\"{}\" stalled={}\n",
                    s(fr, "/id"),
                    s(fr, "/label_zh"),
                    b(fr, "/active"),
                    fmt_bp(i(fr, "/focus_share_bp")),
                    i(fr, "/corp_own_gen"),
                    i(fr, "/figure_of_merit_bp") as f64 / 10_000.0,
                    i(fr, "/corp_effective_gen"),
                    i(fr, "/effective_fom_bp") as f64 / 10_000.0,
                    i(fr, "/achievable_ceiling_bp") as f64 / 10_000.0,
                    i(fr, "/achievable_ceiling_gen"),
                    i(fr, "/next_gen_threshold_bp") as f64 / 10_000.0,
                    i(fr, "/galactic_frontier_gen"),
                    i(fr, "/public_pool_gen"),
                    i(fr, "/empirical_samples"),
                    s(fr, "/effective_route_zh"),
                    b(fr, "/stalled_last_month"),
                ));
            }
        }
        if let Some(vs) = pe.get("vendors").and_then(Value::as_array) {
            out.push_str(&format!("  Component Vendors ({}):\n", vs.len()));
            for v in vs {
                out.push_str(&format!(
                    "    {:<19} ({}) home={} domain={} lineage={} Gen.{}({:.2}x) eq={}bp embargo={} learn={} civ_ord={}/m div={:.1}/m quotes[1hull={:.0}, per_hull={:.0}+{:.0}, excl={:.0}, eq30%={:.0}, eq100%={:.0}]\n",
                    s(v, "/id"),
                    s(v, "/name"),
                    s(v, "/home_polity_id"),
                    s(v, "/primary_frontier"),
                    s(v, "/primary_lineage_zh"),
                    i(v, "/tech_gen"),
                    i(v, "/figure_of_merit_bp") as f64 / 10_000.0,
                    i(v, "/corp_equity_bp"),
                    b(v, "/embargo_foreign"),
                    fmt_bp(i(v, "/volume_learning_mult_bp")),
                    i(v, "/last_month_civilian_orders"),
                    f(v, "/last_month_corp_dividend"),
                    f(v, "/quote_single_hull_fee"),
                    f(v, "/quote_per_hull_upfront"),
                    f(v, "/quote_per_hull_royalty"),
                    f(v, "/quote_exclusive_fee"),
                    f(v, "/quote_buy_30pct_cost"),
                    f(v, "/quote_buy_100pct_cost"),
                ));
            }
        }
        if let Some(ls) = pe.get("listings").and_then(Value::as_array) {
            if !ls.is_empty() {
                out.push_str(&format!("  Published Patent Listings ({}):\n", ls.len()));
                for l in ls {
                    out.push_str(&format!(
                        "    {} ({}) frontier={} Gen.{} mode={} active={} pub_pool={} upfront={:.0} roy={:.0}/hull hulls={} earned={:.1}\n",
                        s(l, "/id"),
                        s(l, "/title"),
                        s(l, "/frontier"),
                        i(l, "/tech_gen"),
                        s(l, "/mode"),
                        b(l, "/active"),
                        b(l, "/in_public_pool"),
                        f(l, "/upfront_fee"),
                        f(l, "/per_hull_royalty"),
                        i(l, "/hulls_royalty_collected"),
                        f(l, "/total_royalties_earned"),
                    ));
                }
            }
        }
        if let Some(vls) = pe.get("corp_vendor_licenses").and_then(Value::as_array) {
            if !vls.is_empty() {
                out.push_str(&format!("  Licensed Vendor Patents ({}):\n", vls.len()));
                for vl in vls {
                    out.push_str(&format!(
                        "    {} vendor={} ({}) Gen.{} mode={} active={} upfront={:.0} roy={:.0}/hull\n",
                        s(vl, "/id"),
                        s(vl, "/vendor_id"),
                        s(vl, "/vendor_name"),
                        i(vl, "/licensed_gen"),
                        s(vl, "/mode"),
                        b(vl, "/active"),
                        f(vl, "/upfront_paid"),
                        f(vl, "/per_hull_royalty"),
                    ));
                }
            }
        }
        if let Some(cd) = pe.get("civilian_demand").and_then(Value::as_array) {
            out.push_str(&format!("  CivilianDemandRegistry ({}):\n", cd.len()));
            for d in cd {
                out.push_str(&format!(
                    "    {} ({}) target={} active={} in_build={} net_demand={} ord_m={} vendor_m={} alt_diverted_m={} dom_fallback_m={} built_tot={}\n",
                    s(d, "/polity_id"),
                    s(d, "/polity_name"),
                    i(d, "/target_total_hulls"),
                    i(d, "/active_civilian_hulls"),
                    i(d, "/in_build_civilian_hulls"),
                    i(d, "/net_open_demand"),
                    i(d, "/last_month_hulls_ordered"),
                    i(d, "/last_month_vendor_sourced_hulls"),
                    i(d, "/last_month_alt_lineage_diverted_hulls"),
                    i(d, "/last_month_domestic_fallback_hulls"),
                    i(d, "/cumulative_hulls_built"),
                ));
            }
        }
    }
}

fn render_corp_workshops(out: &mut String, view: &Value) {
    let Some(corp) = view.get("corp").filter(|v| !v.is_null()) else {
        out.push_str("[CORP WORKSHOPS] (not visible)\n");
        return;
    };
    let tools: Vec<&str> = corp
        .get("unlocked_tooling")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    out.push_str(&format!(
        "[CORP WORKSHOPS & SCALED ASSEMBLY YARDS] total_berths={}/{} overtime={} wf={} tooling=[{}]\n",
        corp.get("shipyard_jobs").and_then(Value::as_array).map_or(0, Vec::len),
        i(corp, "/shipyard_bays"),
        b(corp, "/overtime_shift"),
        fmt_bp(i(corp, "/workforce_eff_bp")),
        tools.join(","),
    ));
    if let Some(yards) = corp.get("assembly_yards").and_then(Value::as_array) {
        out.push_str("  Final Assembly Yards (3 Scales):\n");
        let sjobs = corp.get("shipyard_jobs").and_then(Value::as_array);
        for y in yards {
            let sc = s(y, "/scale");
            let busy = sjobs
                .map(|arr| {
                    arr.iter()
                        .filter(|j| {
                            s(j, "/yard_scale") == sc
                                && j.pointer("/milestone_schedule/in_layup_mooring")
                                    .and_then(Value::as_bool)
                                    != Some(true)
                        })
                        .count()
                })
                .unwrap_or(0);
            out.push_str(&format!(
                "    {:<8} berths={}/{} daily_labor={}h/d/berth\n",
                sc,
                busy,
                i(y, "/berths"),
                i(y, "/daily_labor_per_berth"),
            ));
        }
    }
    if let Some(ws) = corp.get("workshops").and_then(Value::as_array) {
        out.push_str(&format!("  Component Workshops ({}):\n", ws.len()));
        for w in ws {
            let skus: Vec<&str> = w
                .get("assigned_component_ids")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            out.push_str(&format!(
                "    {:<17} ({}) Lv.{} mode={:<19} proc={} retool={}d skus=[{}]\n",
                s(w, "/id"),
                s(w, "/name"),
                i(w, "/level"),
                s(w, "/line_mode"),
                s(w, "/specialized_process"),
                i(w, "/retool_days_left"),
                skus.join(","),
            ));
        }
    }
    if let Some(wtasks) = corp.get("workshop_tasks").and_then(Value::as_array) {
        if !wtasks.is_empty() {
            out.push_str(&format!("  Active Workshop Order Queue ({}):\n", wtasks.len()));
            for t in wtasks {
                out.push_str(&format!(
                    "    {} job={} shop={} comp={} x{} labor={}/{} ded={}\n",
                    s(t, "/id"),
                    s(t, "/ship_job_id"),
                    s(t, "/workshop_id"),
                    s(t, "/component_id"),
                    i(t, "/quantity"),
                    i(t, "/completed_labor"),
                    i(t, "/total_labor"),
                    b(t, "/dedicated_applied"),
                ));
            }
        }
    }
    if let Some(sjobs) = corp.get("shipyard_jobs").and_then(Value::as_array) {
        if !sjobs.is_empty() {
            out.push_str(&format!("  Active Assembly Yard Jobs ({}):\n", sjobs.len()));
            for j in sjobs {
                let waiting = j["materials_due"].as_object()
                    .is_some_and(|due| due.values().any(|qty| qty.as_f64().unwrap_or_default() > 0.0));
                // --- [phase0-clock-ledger] ---
                let in_layup = j
                    .pointer("/milestone_schedule/in_layup_mooring")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let hold_days = j
                    .pointer("/milestone_schedule/funding_hold_days")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let funding_hold = j
                    .pointer("/milestone_schedule/funding_hold")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let stage_lbl = if in_layup {
                    format!("轨道封存锚地(LayupMooring·断供{hold_days}d)")
                } else if funding_hold {
                    format!("断供停工(FundingHold·{hold_days}d)")
                } else {
                    match i(j, "/stage_index") {
                        _ if waiting => "已全款锁价 · 待料 · 齐料自动开工".to_string(),
                        0 => "Stage0:车间备件".to_string(),
                        1 => "Stage1:龙骨合拢".to_string(),
                        2 => "Stage2:舾装联调".to_string(),
                        _ => "Stage3:试航交付".to_string(),
                    }
                };
                out.push_str(&format!(
                    "    {} bp={} scale={} mode={} {} labor={}/{} name={}\n",
                    s(j, "/id"),
                    s(j, "/blueprint_id"),
                    s(j, "/yard_scale"),
                    s(j, "/deployment_mode"),
                    stage_lbl,
                    i(j, "/completed_labor"),
                    i(j, "/total_labor"),
                    j.get("hull_custom_name").and_then(Value::as_str).unwrap_or("-"),
                ));
                if waiting {
                    if j["spot_replacement"].as_bool() == Some(true) {
                        out.push_str("      余料已退，自动补购中\n");
                    }
                    let stage_dl = i(j, "/staging_deadline_day");
                    if stage_dl > 0 {
                        out.push_str(&format!("      最迟备料日=第{stage_dl}天\n"));
                    }
                    if let Some(resources) = j["materials_ordered"].as_object() {
                        for (res, ordered) in resources {
                            let due = j["materials_due"].get(res.as_str())
                                .and_then(Value::as_f64).unwrap_or_default();
                            out.push_str(&format!("      {res} 预订={ordered} 缺口={due:.3}\n"));
                        }
                    }
                }
                if let Some(pos) = j.get("material_orders").and_then(Value::as_array) {
                    for po in pos {
                        let po_id = s(po, "/id");
                        let res = s(po, "/resource_id");
                        let sup_key = s(po, "/supplier_key");
                        let status = s(po, "/status");
                        let orig_due = i(po, "/original_due_day");
                        let eta = i(po, "/latest_eta_day");
                        let recv = po["received_qty"].as_f64().unwrap_or_default();
                        let transit = po["in_transit_qty"].as_f64().unwrap_or_default();
                        let pend = po["pending_qty"].as_f64().unwrap_or_default();
                        let canc = po["cancelled_qty"].as_f64().unwrap_or_default();
                        let ref_paid = po["refund_cash_paid"].as_f64().unwrap_or_default();
                        let rcvb = po["receivable_balance"].as_f64().unwrap_or_default();
                        let repl_tag = if po["is_replacement"].as_bool() == Some(true) {
                            " [补购]"
                        } else {
                            ""
                        };
                        let blk_tag = if po["route_temporarily_blocked"].as_bool() == Some(true) {
                            " [航路暂阻·保留顺位]"
                        } else {
                            ""
                        };
                        out.push_str(&format!(
                            "      PO {} {}{} sup={} status={}{} due=d{} eta=d{} recv={:.3} transit={:.3} pend={:.3} canc={:.3}",
                            po_id, res, repl_tag, sup_key, status, blk_tag, orig_due, eta, recv, transit, pend, canc
                        ));
                        if ref_paid > 0.0 || rcvb > 0.0 {
                            out.push_str(&format!(" refund={:.2} recv_bal={:.2}", ref_paid, rcvb));
                        }
                        out.push('\n');
                    }
                }
                if let Some(gaps) = j.get("material_gaps").and_then(Value::as_array) {
                    for g in gaps {
                        let res = s(g, "/resource_id");
                        let qty = g["gap_qty"].as_f64().unwrap_or_default();
                        let est = g["estimated_cost"].as_f64().unwrap_or_default();
                        let reason = s(g, "/reason");
                        out.push_str(&format!(
                            "      [缺口待补] {res} 缺={qty:.3} 预估={est:.2} 原因={reason}\n"
                        ));
                    }
                }
            }
        }
    }
    if let Some(bps) = corp.get("blueprints").and_then(Value::as_array) {
        out.push_str(&format!("  Blueprints ({}):\n", bps.len()));
        for bp in bps {
            out.push_str(&format!(
                "    {} ({}) Block-{} model={} hull={} scale={} proc={} pwr={:.0}/{:.0}MW heat={:.0}/{:.0}MW duty={} kinR={} thmR={} eva={} ew={}/{} built={} cost={:.0}\n",
                s(bp, "/id"),
                s(bp, "/name"),
                i(bp, "/block_number"),
                s(bp, "/modelKind"),
                s(bp, "/hull_class"),
                s(bp, "/yard_scale"),
                s(bp, "/process_id"),
                i(bp, "/power_gen_milli") as f64 / 1000.0,
                i(bp, "/power_draw_milli") as f64 / 1000.0,
                i(bp, "/heat_diss_milli") as f64 / 1000.0,
                i(bp, "/heat_gen_milli") as f64 / 1000.0,
                fmt_bp(i(bp, "/sustained_duty_bp")),
                fmt_bp(i(bp, "/kinetic_resist_bp")),
                fmt_bp(i(bp, "/thermal_resist_bp")),
                fmt_bp(i(bp, "/evasion_bp")),
                fmt_bp(i(bp, "/ew_power_bp")),
                fmt_bp(i(bp, "/ew_resist_bp")),
                i(bp, "/built_count"),
                f(bp, "/estimated_cost"),
            ));
            // --- [lego-ship-architect] ---
            if let Some(ev) = bp.get("block_eval").filter(|v| v.is_object()) {
                out.push_str(&format!(
                    "      [LEGO {} · {}] pop={} roi_idx={:.2}x stress_max={} hop={}d/{}hops agility={} quotes=[navy:{:.0} merch:{:.0} voy:{:.0}]\n",
                    s(ev, "/chassis"),
                    s(ev, "/dynamic_class_name"),
                    fmt_pop(i(ev, "/population_capacity_persons")),
                    (i(ev, "/cost_efficiency_index_bp") as f64) / 10_000.0,
                    fmt_bp(i(ev, "/structural/max_edge_util_bp")),
                    i(ev, "/single_hop_days"),
                    i(ev, "/max_full_load_hops"),
                    fmt_bp(i(ev, "/angular_agility_bp")),
                    f(ev, "/customer_quotes/navy_quote/willingness_to_pay"),
                    f(ev, "/customer_quotes/merchant_quote/willingness_to_pay"),
                    f(ev, "/customer_quotes/voyager_quote/willingness_to_pay"),
                ));
            }
        }
    }
}

fn render_corp_logistics(out: &mut String, view: &Value) {
    let Some(corp) = view.get("corp").filter(|v| !v.is_null()) else {
        out.push_str("[CORP LOGISTICS] (not visible)\n");
        return;
    };
    out.push_str(&format!(
        "[CORP LOGISTICS & GOVERNANCE] hq={} auto_haul={} smug={} heat={} bonds={:.0}/3500 branches={}\n",
        s(corp, "/hq_system_id"),
        b(corp, "/auto_haul_concessions"),
        s(corp, "/smuggling_level"),
        fmt_bp(i(corp, "/smuggling_heat_bp")),
        f(corp, "/corp_bonds_issued"),
        corp.get("branches").and_then(Value::as_array).map_or(0, Vec::len),
    ));
    if let Some(ships) = corp.get("corp_ships").and_then(Value::as_array) {
        out.push_str(&format!("  Corporate Fleet ({}):\n", ships.len()));
        for sh in ships {
            let orig_tag = sh
                .get("origin")
                .filter(|v| !v.is_null())
                .map(|o| {
                    format!(
                        " origin=[{} {} keel=d{} comm=d{}]",
                        s(o, "/hull_serial"),
                        s(o, "/block_label"),
                        i(o, "/keel_laid_day"),
                        i(o, "/commissioned_day")
                    )
                })
                .unwrap_or_default();
            out.push_str(&format!(
                "    {} ({}) hull={} loc={} convoy={} mining_conc={}{}\n",
                s(sh, "/id"),
                s(sh, "/name"),
                s(sh, "/hull_class"),
                s(sh, "/location_label"),
                b(sh, "/in_convoy"),
                sh.get("assigned_concession_id").and_then(Value::as_str).unwrap_or("-"),
                orig_tag,
            ));
            // --- [lego-ship-architect] ---
            if let Some(ev) = sh.get("block_eval").filter(|v| v.is_object()) {
                out.push_str(&format!(
                    "      [LEGO {} · {}] pop={} ammo_rep={} comm_port={:.0} | refit_ship_interior_fit_out ship_id={} cell_fitouts={{...}}\n",
                    s(ev, "/chassis"),
                    s(ev, "/dynamic_class_name"),
                    i(ev, "/population_capacity_persons"),
                    fmt_bp(i(ev, "/underway_ammo_repair_bp")),
                    f(ev, "/commercial_income_per_port_milli") / 1000.0,
                    s(sh, "/id"),
                ));
            }
            // --- [phase2-space-city] ---
            if let Some(sc) = sh.get("space_city").filter(|v| v.is_object()) {
                out.push_str(&format!(
                    "      [SPACE-CITY] pop={} sup_left={}d hold_food={:.1} cargo={:.1} prom_inc={:.1}Cr/m spares_out={:.1}t/m last_port={}({:.1}Cr,cap_hit={}) | configure_ship_space_city ship_id={}\n",
                    i(sc, "/total_persons"),
                    i(sc, "/supply_days_left"),
                    f(sc, "/supply_hold/food_days_milli"),
                    f(sc, "/trade_cargo_loaded_milli"),
                    f(sc, "/promenade_monthly_income"),
                    f(sc, "/factory_spares_output"),
                    sc.get("last_port_call_planet_name").and_then(Value::as_str).unwrap_or("-"),
                    f(sc, "/last_port_call_spent"),
                    b(sc, "/starport_bottlenecked"),
                    s(sh, "/id"),
                ));
                if i(sc, "/component_workshop_cells") > 0
                    || sc
                        .get("shipboard_component_stock")
                        .and_then(Value::as_object)
                        .is_some_and(|m| !m.is_empty())
                {
                    let comp_str = sc
                        .get("shipboard_component_stock")
                        .and_then(Value::as_object)
                        .map(|m| {
                            m.iter()
                                .map(|(k, v)| format!("{k}:{}", v.as_u64().unwrap_or(0)))
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .filter(|x| !x.is_empty())
                        .unwrap_or_else(|| "none".to_string());
                    let fab_m = i(sc, "/workshop_daily_fab_milli").max(0);
                    out.push_str(&format!(
                        "      [WORKSHOP] cells={}/{} target={} fab={}.{:02}/d prog={}/1000 stock=[{}] saved={:.1}Cr | configure_shipboard_workshop ship_id={}\n",
                        i(sc, "/intact_workshop_cells"),
                        i(sc, "/component_workshop_cells"),
                        s(sc, "/workshop_target_component"),
                        fab_m / 1000,
                        (fab_m % 1000) / 10,
                        i(sc, "/workshop_progress_milli"),
                        comp_str,
                        f(sc, "/cumulative_refit_bom_saved"),
                        s(sh, "/id"),
                    ));
                }
            }
            // --- [p3-boarding-cutaway] ---
            if let Some(cut) = sh.get("cutaway_summary").filter(|v| v.is_object()) {
                render_watch(out, sh, cut);
                if b(cut, "/is_captured_foreign_prize") || i(cut, "/prisoner_persons") > 0 {
                    out.push_str(&format!(
                        "      [CUTAWAY PRIZE] keel={}% prisoners={} can_reverse_eng={} chronicles={} | reverse_engineer_captured_ship ship_id={}\n",
                        i(cut, "/keel_integrity_pct"),
                        i(cut, "/prisoner_persons"),
                        b(cut, "/can_reverse_engineer"),
                        sh.get("ship_chronicle").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
                        s(sh, "/id"),
                    ));
                }
            }
            // --- [p3-damage-limphome] ---
            if let Some(rd) = sh.get("regional_damage").filter(|v| v.is_object()) {
                out.push_str(&format!(
                    "      [FIVE-REGION] keel={} thr={} wpn={} pd={} thm={} cmd={} immob={} airlock_breach={}\n",
                    fmt_bp(i(rd, "/keel_integrity_bp")),
                    fmt_bp(i(rd, "/thruster_nozzles_bp")),
                    fmt_bp(i(rd, "/weapon_mounts_bp")),
                    fmt_bp(i(rd, "/point_defense_airlocks_bp")),
                    fmt_bp(i(rd, "/thermal_power_trunk_bp")),
                    fmt_bp(i(rd, "/command_bridge_sensors_bp")),
                    b(rd, "/immobilized_for_boarding"),
                    b(rd, "/airlock_breached_for_boarding"),
                ));
            }
            // --- [lifecycle-sla-maintenance] ---
            if let Some(mt) = sh.get("maintenance").filter(|v| v.is_object()) {
                if let Some(margin) = mt.get("service_margin") {
                    out.push_str(&format!("    {} SLA net={margin} Cr\n", s(sh, "/id")));
                }
                let parts_len = mt
                    .get("parts")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                out.push_str(&format!(
                    "      [SLA-MAINT] builder={} hull_rel={} maint_perf={} budget={} mult={:.2}x sla_due={:.1}/m paid={:.1} (tot {:.1}) deferred={}m parts={} destroyed={} scrapped={} malfunctions={}\n",
                    s(mt, "/builder_corp_id"),
                    fmt_bp(i(mt, "/hull_reliability_bp")),
                    fmt_bp(i(mt, "/deferred_maint_perf_bp")),
                    fmt_bp(i(mt, "/part_maint_budget_ratio_bp")),
                    i(mt, "/upkeep_mult_bp") as f64 / 10_000.0,
                    f(mt, "/last_month_sla_due"),
                    f(mt, "/last_month_sla_paid"),
                    f(mt, "/cumulative_sla_paid"),
                    i(mt, "/deferred_months"),
                    parts_len,
                    i(mt, "/destroyed_parts_count"),
                    i(mt, "/retired_parts_count"),
                    i(mt, "/combat_malfunctions_suffered"),
                ));
            }
        }
    }
    if let Some(convoys) = corp.get("convoys").and_then(Value::as_array) {
        if !convoys.is_empty() {
            out.push_str(&format!("  In-Transit Convoys ({}):\n", convoys.len()));
            for cv in convoys {
                out.push_str(&format!(
                    "    {} {} -> {} item={} x{:.1} left={}/{}d ship={}\n",
                    s(cv, "/id"),
                    s(cv, "/from_system_id"),
                    s(cv, "/to_system_id"),
                    s(cv, "/item/item_id"),
                    f(cv, "/quantity"),
                    i(cv, "/days_left"),
                    i(cv, "/total_days"),
                    cv.get("ship_id").and_then(Value::as_str).unwrap_or("charter"),
                ));
            }
        }
    }
    if let Some(stocks) = corp.get("stocks").and_then(Value::as_array) {
        out.push_str(&format!("  Warehouses ({} lines):\n", stocks.len()));
        for st in stocks {
            let proc = st.get("process_id").and_then(Value::as_str);
            let lien = st.get("lien_contract_id").and_then(Value::as_str);
            out.push_str(&format!(
                "    {} | {} x{:.1}{}{}\n",
                s(st, "/location_label"),
                s(st, "/item_id"),
                f(st, "/quantity"),
                proc.map(|p| format!(" [L2:{p}]")).unwrap_or_default(),
                lien.map(|l| format!(" [LIEN:{l}]")).unwrap_or_default(),
            ));
        }
    }
    if let Some(dmg) = corp.get("damaged_naval_ships").and_then(Value::as_array) {
        if !dmg.is_empty() {
            out.push_str(&format!("  Damaged Naval Ships For Overhaul ({}):\n", dmg.len()));
            for sh in dmg {
                out.push_str(&format!(
                    "    {} ({}) sys={} hp={}/{} parts_dmg={} parts_destroyed={} need=alloys:{:.1},armor:{:.1} | service_naval_overhaul ship_id={}\n",
                    s(sh, "/id"),
                    s(sh, "/name"),
                    s(sh, "/system_id"),
                    i(sh, "/hp_milli") / 1000,
                    i(sh, "/max_hp_milli") / 1000,
                    i(sh, "/damaged_parts_count"),
                    i(sh, "/destroyed_parts_count"),
                    f(sh, "/est_alloys_need"),
                    f(sh, "/est_armor_need"),
                    s(sh, "/id"),
                ));
            }
        }
    }
    if let Some(hdeals) = view.pointer("/governance/active_house_deals").and_then(Value::as_array) {
        if !hdeals.is_empty() {
            out.push_str(&format!("  Noble House Deals ({}) · 接单收全款\n", hdeals.len()));
            for d in hdeals {
                out.push_str(&format!(
                    "    {} house={} hull={} reward={:.1} contraband={}\n",
                    s(d, "/id"),
                    s(d, "/house_name"),
                    s(d, "/hull_class"),
                    f(d, "/reward_trade"),
                    b(d, "/is_arms_contraband"),
                ));
            }
        }
    }
    if let Some(kbs) = view.pointer("/governance/active_kickbacks").and_then(Value::as_array) {
        if !kbs.is_empty() {
            out.push_str(&format!("  Governor Kickbacks ({}):\n", kbs.len()));
            for k in kbs {
                out.push_str(&format!(
                    "    {} gov={} planet={} bribe={:.1}\n",
                    s(k, "/id"),
                    s(k, "/gov_name"),
                    s(k, "/planet_id"),
                    f(k, "/bribe_amount"),
                ));
            }
        }
    }
}

fn render_corp(out: &mut String, view: &Value) {
    if let Some(a) = view.pointer("/corp/advance_purchases").filter(|a|a.is_array()) {
        out.push_str(&format!("累计预订原料 {} 笔，实付 {}\n",a[0],a[1]));
    }
    if let Some(rcvb) = view.pointer("/corp/total_material_receivables").and_then(Value::as_f64) {
        if rcvb > 0.0 {
            out.push_str(&format!("未结材料退单应收款: {rcvb:.2}\n"));
        }
    }
    if view.pointer("/corp/freighter_inquiry").and_then(Value::as_bool) == Some(true) {
        out.push_str("Carrier prepaid in full · automatic build in progress\n");
    }
    if let Some(n) = view.pointer("/corp/unsold_hulls").and_then(Value::as_u64) {
        out.push_str(&format!("Finished hulls awaiting buyers: {n}\n"));
    }
    render_corp_science(out, view);
    out.push('\n');
    render_corp_workshops(out, view);
    out.push('\n');
    render_corp_logistics(out, view);
}

fn render_diplomacy(out: &mut String, view: &Value) {
    out.push_str("[DIPLOMACY]\n");
    // --- [p5a-swarm-multicorp] ---
    if let Some(vs) = view.get("void_swarm").filter(|v| v.is_object() && b(v, "/enabled")) {
        let strain = s(vs, "/active_strain_label_zh");
        let strain_tag = if strain.is_empty() {
            String::new()
        } else {
            format!(" strain={strain}")
        };
        let next_tag = vs
            .get("next_trigger_month")
            .and_then(Value::as_i64)
            .map(|m| format!(" next_cycle_m={m}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  [VOID SWARM CRISIS] cycle={} stage={} ({}) trigger_month={}{}{} scale={} threat={} hives={} peak_sys={} ships={} kills={} autopsy={} (samples={} kin={} thm={}) | {}\n",
            i(vs, "/cycle_count"),
            s(vs, "/stage_label_zh"),
            s(vs, "/stage"),
            i(vs, "/trigger_month"),
            strain_tag,
            next_tag,
            fmt_bp(i(vs, "/dynamic_scale_bp")),
            fmt_bp(i(vs, "/viewer_threat_bp")),
            vs.get("hive_system_ids").and_then(Value::as_array).map_or(0, Vec::len),
            i(vs, "/peak_swarm_systems"),
            i(vs, "/active_brood_ships"),
            i(vs, "/brood_ships_destroyed_by_civs"),
            fmt_bp(i(vs, "/weakness_intel_bp")),
            i(vs, "/wreckage_samples_collected"),
            fmt_bp(i(vs, "/effective_kinetic_mult_bp")),
            fmt_bp(i(vs, "/effective_thermal_mult_bp")),
            s(vs, "/advisory_zh"),
        ));
    }
    if let Some(wf) = view.get("wild_factions").filter(|v| v.is_object() && b(v, "/enabled")) {
        let rot = wf
            .get("rotation_queue")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("->")
            })
            .unwrap_or_default();
        out.push_str(&format!(
            "  [WILD DEEP-SPACE FACTIONS] awakened={} wake_month={} purges={} resurgences={} scale={} rotation=[{}]\n",
            b(wf, "/awakened"),
            i(wf, "/wake_month"),
            i(wf, "/total_purges_performed"),
            i(wf, "/total_resurgences"),
            fmt_bp(i(wf, "/wild_power_scale_bp")),
            rot,
        ));
        if let Some(fs) = wf.get("factions").and_then(Value::as_array) {
            for f in fs {
                let target_tag = f
                    .get("crusade_target_name")
                    .and_then(Value::as_str)
                    .map(|t| format!(" target={t}"))
                    .unwrap_or_default();
                let souls_tag = if s(f, "/faction_id") == "starweave_court" {
                    format!(
                        " souls[free={} com={} lost={}]",
                        i(f, "/ecological_stock"),
                        i(f, "/starweave_souls_committed"),
                        i(f, "/starweave_souls_lost"),
                    )
                } else {
                    String::new()
                };
                let resurg_tag = f
                    .get("resurgence_due_month")
                    .and_then(Value::as_i64)
                    .map(|m| format!(" resurgence_due_m={m}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "    {} ({}) phase={} enclave={} ({}) ships={} held_pl={} garrison={} [{}] stock={} crusades={} resurg={} raids={} contracts={}{}{}{} war={} purged={} primary_action={}\n",
                    s(f, "/faction_id"),
                    s(f, "/name_zh"),
                    s(f, "/invasion_phase"),
                    s(f, "/enclave_system_id"),
                    s(f, "/enclave_planet_id"),
                    i(f, "/active_ships"),
                    i(f, "/held_planets_count"),
                    i(f, "/garrison_heads"),
                    s(f, "/garrison_summary_zh"),
                    i(f, "/ecological_stock"),
                    i(f, "/crusades_launched"),
                    i(f, "/resurgence_count"),
                    i(f, "/raids_launched"),
                    i(f, "/contracts_fulfilled"),
                    target_tag,
                    souls_tag,
                    resurg_tag,
                    b(f, "/at_war_with_viewer"),
                    b(f, "/purged"),
                    s(f, "/primary_action"),
                ));
            }
        }
        if let Some(cps) = wf
            .get("viewer_corrupted_planets")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            for cp in cps {
                out.push_str(&format!(
                    "    corrupted_planet {} ({}) corruption={} cooldown={}d | cmd: purge_rift_corruption planet_id={}\n",
                    s(cp, "/planet_id"),
                    s(cp, "/planet_name"),
                    fmt_bp(i(cp, "/corruption_bp")),
                    i(cp, "/cooldown_days_left"),
                    s(cp, "/planet_id"),
                ));
            }
        }
        out.push_str("    cmd: interact_wild_faction faction_id=<ironfang_holds|starweave_court|silicant_concord|inversewake_covenant> action=<trade_charts|hire_escort|relic_forge_exchange|relic_tribute_truce|redirect_tribute|declare_crusade>\n");
    }
    if let Some(v) = view.pointer("/fiscal/vassal_of").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [VASSAL STATUS] overlord={} tribute={} until_month={}\n",
            s(v, "/overlord"),
            fmt_bp(i(v, "/tribute_bp")),
            i(v, "/until_month"),
        ));
    }
    if let Some(pols) = view.get("polities").and_then(Value::as_array) {
        for p in pols {
            if b(p, "/is_player_lord") {
                continue;
            }
            let vassal_tag = p
                .get("vassal_of")
                .filter(|v| v.is_object())
                .map(|v| format!(" vassal_of={}({})", s(v, "/overlord"), fmt_bp(i(v, "/tribute_bp"))))
                .unwrap_or_default();
            out.push_str(&format!(
                "  {} ({}) contacted={} systems={} warships={} relation={}{vassal_tag}\n",
                s(p, "/id"),
                s(p, "/name"),
                b(p, "/is_contacted"),
                i(p, "/owned_system_count"),
                i(p, "/warship_count"),
                p.get("diplomacy_with_player")
                    .map(Value::to_string)
                    .unwrap_or_else(|| "-".into()),
            ));
            if let Some(w) = p.get("active_war").filter(|v| v.is_object()) {
                out.push_str(&format!(
                    "    war: initiator={} start_day={} my_goal={} enemy_goal={} home_safe={} counter_off={} occ_own={} occ_enemy={} can_switch={}",
                    s(w, "/initiator"),
                    i(w, "/start_day"),
                    s(w, "/my_goal"),
                    s(w, "/enemy_goal"),
                    b(w, "/defender_homeland_safe"),
                    b(w, "/defender_counter_offensive"),
                    i(w, "/occupied_own_systems"),
                    i(w, "/occupied_enemy_systems"),
                    b(w, "/can_switch_goal"),
                ));
                if b(w, "/can_switch_goal") {
                    out.push_str(&format!(
                        " | cmd: set_war_goal target_polity={} goal=annex|vassalize",
                        s(p, "/id")
                    ));
                } else if let Some(reason) = w.get("switch_block_reason").and_then(Value::as_str) {
                    out.push_str(&format!(" ({reason})"));
                }
                out.push('\n');
            }
        }
    }
}

fn render_tutorial(out: &mut String, view: &Value) {
    let is_corp = view.pointer("/seat/kind").and_then(Value::as_str) == Some("corp");
    let t_opt = if is_corp {
        view.pointer("/corp/tutorial")
            .filter(|v| !v.is_null())
            .or_else(|| view.get("lord_tutorial").filter(|v| !v.is_null()))
    } else {
        view.get("lord_tutorial").filter(|v| !v.is_null())
    };
    let Some(t) = t_opt else {
        out.push_str("[TUTORIAL] inactive\n");
        return;
    };
    out.push_str(&format!(
        "[TUTORIAL ({})] active={} step={} all_core_done={} reward_claimed={}\n",
        if is_corp { "corp" } else { "lord" },
        b(t, "/active"),
        i(t, "/current_step") + 1,
        b(t, "/all_core_done"),
        b(t, "/reward_claimed"),
    ));
    if let Some(steps) = t.get("steps").and_then(Value::as_array) {
        for (idx, st) in steps.iter().enumerate() {
            out.push_str(&format!(
                "  {}. [{}] {} — {}\n",
                idx + 1,
                if b(st, "/done") { "x" } else { " " },
                s(st, "/title"),
                s(st, "/hint"),
            ));
        }
    }
}

fn render_society(out: &mut String, view: &Value) {
    let Some(soc) = view.get("society").filter(|v| v.is_object()) else {
        out.push_str("[SOCIETY] unavailable\n");
        return;
    };
    out.push_str(&format!(
        "[SOCIETY] {} | 涌现政体={} | 活神={} | 议会={} | {}\n",
        s(soc, "/sovereign_grand_title_zh"),
        s(soc, "/emergent_regime_zh"),
        b(soc, "/living_deity_proclaimed"),
        b(soc, "/has_parliament"),
        s(soc, "/active_compact_summary_zh"),
    ));
    if !b(soc, "/is_lord_view") {
        return;
    }
    if let Some(c) = soc.get("council").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [ROYAL COUNCIL] crown_channels={} minister_channels={} silicon_coproc={} tasks={} standing_cases={} rules={}\n",
            i(c, "/crown_channels_total"),
            i(c, "/minister_channels_total"),
            b(c, "/silicon_coprocessor_online"),
            c.get("active_tasks").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
            c.get("standing_cases").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
            c.get("contingency_rules").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
        ));
    }
    for (key, label) in [("practice_catalog", "IDEAS"), ("amendment_catalog", "CLAUSES")] {
        if let Some(items) = soc.get(key).and_then(Value::as_array) {
            out.push_str(&format!("  [{label}]\n"));
            for item in items {
                let chips = item["effect_chips_zh"].as_array().map(|rows|
                    rows.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ")
                ).unwrap_or_else(|| s(item, "/summary_zh").to_owned());
                out.push_str(&format!("    {} {} {} {}\n", s(item, "/id"),
                    s(item, "/layer"), s(item, "/label_zh"), chips));
            }
        }
    }
    for key in ["practice_versions", "steer_orders", "active_pilots", "council", "ascension_targets"] {
        if let Some(value) = soc.get(key) {
            out.push_str(&format!("  {key}={value}\n"));
        }
    }
    if let Some(w) = soc.get("wings").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [WINGS] sanctum={} laureate_hall={} self_held_titles={} mode={} brain_drain={} notables={}\n",
            b(w, "/sanctum_unlocked"),
            b(w, "/laureate_hall_unlocked"),
            i(w, "/self_held_title_count"),
            s(w, "/last_self_crown_mode"),
            i(w, "/cumulative_brain_drain_persons"),
            w.get("notable_pool").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
        ));
    }
    if let Some(pls) = soc.get("planets").and_then(Value::as_array) {
        out.push_str("  [PLANET STRATA & IDEOLOGY]\n");
        for pl in pls {
            let st = pl.get("strata").unwrap_or(&Value::Null);
            let adopts = pl
                .get("adoptions")
                .and_then(Value::as_object)
                .map(|m| {
                    let mut pairs: Vec<(&String, i64)> = m
                        .iter()
                        .map(|(k, v)| (k, v.get("x_bp").and_then(Value::as_i64).unwrap_or(0)))
                        .filter(|(_, x)| *x > 0)
                        .collect();
                    pairs.sort_by(|a, b| b.1.cmp(&a.1));
                    pairs
                        .into_iter()
                        .take(4)
                        .map(|(k, x)| format!("{k}:{}", fmt_bp(x)))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            out.push_str(&format!(
                "    {} ({}{}) media={} | U={} L={} S={} R={} | {}\n",
                s(pl, "/planet_id"),
                s(pl, "/planet_name"),
                if b(pl, "/is_capital") { " ★CAP" } else { "" },
                fmt_bp(i(pl, "/cultural_media_share_bp")),
                fmt_pop(i(st, "/unskilled")),
                fmt_pop(i(st, "/literate")),
                fmt_pop(i(st, "/skilled")),
                fmt_pop(i(st, "/researcher")),
                adopts,
            ));
        }
    }
    if let Some(eq) = soc.get("equity_summary").filter(|v| v.is_object()) {
        out.push_str(&format!(
            "  [COMPACT & EQUITY] books={} active_claims={} residual_bp={} max_pref_pool={}\n",
            i(eq, "/total_books"),
            i(eq, "/active_compact_claims"),
            i(eq, "/total_compact_residual_bp"),
            fmt_bp(i(eq, "/max_preferred_pool_bp")),
        ));
    }
    if let Some(asc) = soc.get("ascension_routes").and_then(Value::as_object) {
        if !asc.is_empty() {
            out.push_str("  [ASCENSION SIGNALS]\n");
            for (rid, r) in asc {
                out.push_str(&format!(
                    "    {rid} ({}) layers={} tag_bp={} mat={} sustain={}m eligible={} proclaimed={} blowback={} stage={}\n",
                    s(r, "/label_zh"),
                    i(r, "/covered_layers"),
                    i(r, "/tag_coverage_bp"),
                    fmt_bp(i(r, "/material_coverage_bp")),
                    i(r, "/sustained_months"),
                    b(r, "/eligible"),
                    b(r, "/proclaimed"),
                    fmt_bp(i(r, "/blowback_pressure_bp")),
                    s(r, "/crisis_stage"),
                ));
            }
        }
    }
    if let Some(eng) = soc.get("engineering").filter(|v| v.is_object()) {
        out.push_str("  [SOCIAL SCIENCE & INSTITUTIONAL ENGINEERING]\n");
        if let Some(discs) = eng.get("disciplines").and_then(Value::as_array) {
            let d_str: Vec<String> = discs
                .iter()
                .map(|d| format!("{}={}Cr/xp{}", s(d, "/id"), i(d, "/monthly_budget_cr"), i(d, "/xp")))
                .collect();
            out.push_str(&format!("    disciplines: {}\n", d_str.join(" | ")));
        }
        if let Some(meths) = eng.get("methods_catalog").and_then(Value::as_array) {
            let unlocked: Vec<String> = meths
                .iter()
                .filter(|m| b(m, "/unlocked"))
                .map(|m| format!("{}:{}", s(m, "/id"), fmt_bp(i(m, "/quality_bp"))))
                .collect();
            out.push_str(&format!(
                "    unlocked_methods({}): {}\n",
                unlocked.len(),
                if unlocked.is_empty() { "none".to_string() } else { unlocked.join(", ") }
            ));
        }
        if let Some(studies) = eng.get("active_studies").and_then(Value::as_array) {
            for st in studies {
                out.push_str(&format!(
                    "    active_study={} topic={} schools={} budget={}Cr completes_d{}\n",
                    s(st, "/study_id"),
                    s(st, "/topic_id"),
                    st.get("school_ids").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
                    i(st, "/budget_cr"),
                    i(st, "/completes_day"),
                ));
            }
        }
        if let Some(done) = eng.get("completed_studies").and_then(Value::as_array) {
            for st in done.iter().rev().take(2) {
                out.push_str(&format!(
                    "    completed_study={} topic={} winner={} | {}\n",
                    s(st, "/study_id"),
                    s(st, "/topic_id"),
                    s(st, "/winner_school_id"),
                    s(st, "/summary_zh"),
                ));
            }
        }
        if let Some(bps) = eng.get("blueprints").and_then(Value::as_array) {
            for bp in bps {
                out.push_str(&format!(
                    "    blueprint={} domain={} name={}\n",
                    s(bp, "/version_id"),
                    s(bp, "/domain"),
                    s(bp, "/name_zh"),
                ));
            }
        }
        if let Some(rts) = eng.get("runtimes").and_then(Value::as_array) {
            for rt in rts {
                out.push_str(&format!(
                    "    runtime={} ver={} domain={} state={} rel={} bottleneck={}\n",
                    s(rt, "/runtime_id"),
                    s(rt, "/version_id"),
                    s(rt, "/domain"),
                    s(rt, "/lifecycle"),
                    fmt_bp(i(rt, "/series_reliability_bp")),
                    s(rt, "/bottleneck_reason_zh"),
                ));
            }
        }
        if let Some(tel) = eng.get("research_talent_telemetry").filter(|v| v.is_object()) {
            out.push_str(&format!(
                "    research_talent: pool={} last_recruited={} purity={} megacorp_yield={} rel={}\n",
                fmt_pop(i(tel, "/academy_research_pool")),
                fmt_pop(i(tel, "/recruited_researchers_last_month")),
                fmt_bp(i(tel, "/curiosity_purity_bp")),
                fmt_bp(i(tel, "/realized_research_talent_eff_bp")),
                fmt_bp(i(tel, "/series_reliability_bp")),
            ));
        }
        if let Some(ctel) = eng.get("resource_consortium_telemetry").filter(|v| v.is_object()) {
            if ctel.get("months_operating").and_then(Value::as_i64).unwrap_or(0) > 0 {
                out.push_str(&format!(
                    "    resource_consortium: fiefs={} verified_ore={} ghost_leak={} cum_eq={} rel={}\n",
                    i(ctel, "/participating_fiefs"),
                    i(ctel, "/verified_ore_milli_last_month") / 1000,
                    i(ctel, "/ghost_leakage_milli_last_month") / 1000,
                    fmt_bp(i(ctel, "/cumulative_equity_transferred_bp")),
                    fmt_bp(i(ctel, "/series_reliability_bp")),
                ));
            }
        }
        for (lbl, key) in [
            ("corporate_governance", "corporate_governance_telemetry"),
            ("military_organization", "military_organization_telemetry"),
            ("fiscal_administration", "fiscal_administration_telemetry"),
        ] {
            if let Some(dt) = eng.get(key).filter(|v| v.is_object()) {
                if dt.get("months_operating").and_then(Value::as_i64).unwrap_or(0) > 0 {
                    out.push_str(&format!(
                        "    {lbl}: kpi={} rel={} sec={} fail={}\n",
                        fmt_bp(i(dt, "/primary_kpi_bp")),
                        fmt_bp(i(dt, "/series_reliability_bp")),
                        i(dt, "/secondary_metric_raw"),
                        s(dt, "/active_failure_mode_id"),
                    ));
                }
            }
        }
    }
}

fn render_logs(out: &mut String, view: &Value) {
    out.push_str("[CHRONICLE LOGS]\n");
    if let Some(logs) = view.get("recent_logs").and_then(Value::as_array) {
        for l in logs {
            if let Some(txt) = l.as_str() {
                out.push_str(&format!("  {txt}\n"));
            }
        }
    }
}
