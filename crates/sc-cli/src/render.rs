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

    if let Some(reason) = view.get("game_over_reason").and_then(Value::as_str) {
        out.push_str(&format!("!!! GAME OVER: {reason}\n"));
    }

    match section {
        "summary" => render_summary(&mut out, view, role),
        "map" | "galaxy" | "systems" => render_map(&mut out, view),
        "planets" => render_planets(&mut out, view),
        "court" => render_court(&mut out, view),
        "fiscal" | "markets" | "tariffs" => render_markets(&mut out, view),
        "fleets" | "military" => render_fleets(&mut out, view),
        "contracts" | "charter" => render_contracts(&mut out, view),
        "corp" => render_corp(&mut out, view),
        "diplomacy" => render_diplomacy(&mut out, view),
        "tutorial" => render_tutorial(&mut out, view),
        "logs" => render_logs(&mut out, view),
        _ => {
            render_summary(&mut out, view, role);
            out.push('\n');
            render_planets(&mut out, view);
            out.push('\n');
            render_markets(&mut out, view);
        }
    }
    out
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

fn render_summary(out: &mut String, view: &Value, role: &str) {
    if let Some(pol) = find_player_polity(view) {
        let used = i(pol, "/direct_domain_used");
        let lim = i(pol, "/direct_domain_limit");
        let over_flag = if used > lim { " [OVER DOMAIN LIMIT!]" } else { "" };
        out.push_str(&format!(
            "[LORD] {} ({}) | treasury={:.1} | domain={}/{}{} | systems={} | planets={} | pop={} | warships={} | tax={:.1}/m | tariff={:.1}/m\n",
            s(pol, "/name"),
            s(pol, "/id"),
            f(pol, "/treasury"),
            used,
            lim,
            over_flag,
            i(pol, "/owned_system_count"),
            i(pol, "/operational_planet_count"),
            i(pol, "/total_population") * 10,
            i(pol, "/warship_count"),
            f(view, "/fiscal/last_monthly_tax_revenue"),
            f(view, "/fiscal/last_monthly_tariff_revenue"),
        ));
    }

    if let Some(corp) = view.get("corp").filter(|v| !v.is_null()) {
        out.push_str(&format!(
            "[CORP] {} ({}) | cash={:.1} | bays={}/{} | factory_jobs={} | blueprints={} | wages_due={:.1} | div_due={:.1} | receivership={}\n",
            s(corp, "/name"),
            s(corp, "/id"),
            f(corp, "/cash"),
            corp.get("shipyard_jobs").and_then(Value::as_array).map_or(0, Vec::len),
            i(corp, "/shipyard_bays"),
            corp.get("factory_jobs").and_then(Value::as_array).map_or(0, Vec::len),
            corp.get("blueprints").and_then(Value::as_array).map_or(0, Vec::len),
            f(corp, "/wages_payable"),
            f(corp, "/dividend_payable"),
            b(corp, "/receivership_active"),
        ));
    }

    // Actionable alerts for Agents
    if role == "lord" {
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
        "[GALAXY MAP] surveyed={}/{} arms={} costs: survey={:.0} claim={:.0} colonize={:.0}\n",
        i(view, "/galaxy/surveyed_count"),
        i(view, "/galaxy/system_count"),
        i(view, "/galaxy/spiral_arms"),
        f(view, "/galaxy/survey_cost"),
        f(view, "/galaxy/claim_cost"),
        f(view, "/galaxy/colonize_cost"),
    ));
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
            out.push_str(&format!(
                "  {} ({}) vis={} owner={} hops={} can_survey={} hab={} res=[{}]\n",
                s(sy, "/id"),
                s(sy, "/name"),
                vis,
                owner,
                sy.get("capital_hops")
                    .and_then(Value::as_i64)
                    .map(|h| h.to_string())
                    .unwrap_or_else(|| "-".into()),
                b(sy, "/can_survey"),
                i(sy, "/uncolonized_habitable_count"),
                res.join(", "),
            ));
        }
    }
}

fn render_planets(out: &mut String, view: &Value) {
    let my_id = find_player_polity(view).map(|p| s(p, "/id")).unwrap_or("");
    out.push_str("[PLANETS]\n");
    for p in collect_all_planets(view) {
        let owner = p.get("owner_polity").and_then(Value::as_str).unwrap_or("");
        let stg = stage_str(p.get("stage").unwrap_or(&Value::Null));
        if owner != my_id && !(b(p, "/habitable") && stg == "claimed") {
            continue;
        }
        let bldgs: Vec<&str> = p
            .get("buildings")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let dist_map = p.get("districts").and_then(Value::as_object);
        let d_city = dist_map.and_then(|m| m.get("city")).and_then(Value::as_i64).unwrap_or(0);
        let d_mine = dist_map.and_then(|m| m.get("mining")).and_then(Value::as_i64).unwrap_or(0);
        let d_en = dist_map.and_then(|m| m.get("energy")).and_then(Value::as_i64).unwrap_or(0);
        let d_ag = dist_map.and_then(|m| m.get("agri")).and_then(Value::as_i64).unwrap_or(0);
        out.push_str(&format!(
            "  {} ({}) sys={} stage={} hab={} gov={} eff={} admin_est={:.1}\n    gdp={:.1}/m pop={} housing={:.0} emp={} stability={} crime={} focus={}\n    districts({}/{}): city={} mining={} energy={} agri={}\n    buildings({}/{}): [{}] queue={}\n    tax: default={} poll={} ind={} ai_note=\"{}\"\n",
            s(p, "/id"),
            s(p, "/name"),
            s(p, "/system_id"),
            stg,
            b(p, "/habitable"),
            s(p, "/governance_mode"),
            fmt_bp(i(p, "/direct_rule_eff_bp")),
            f(p, "/direct_rule_admin_est"),
            f(p, "/economy/monthly_gdp"),
            i(p, "/population") * 10,
            f(p, "/economy/housing_cap"),
            fmt_bp(i(p, "/economy/employment_bp")),
            fmt_bp(i(p, "/stability_bp")),
            fmt_bp(i(p, "/crime_bp")),
            s(p, "/focus"),
            i(p, "/used_districts"),
            i(p, "/max_districts"),
            d_city,
            d_mine,
            d_en,
            d_ag,
            i(p, "/used_building_slots"),
            i(p, "/max_building_slots"),
            bldgs.join(","),
            p.get("queue").and_then(Value::as_array).map_or(0, Vec::len),
            b(p, "/tax/use_empire_default"),
            s(p, "/effective_poll_tier"),
            fmt_bp(i(p, "/effective_industry_bp")),
            s(p, "/last_ai_note"),
        ));
    }
}

fn render_court(out: &mut String, view: &Value) {
    out.push_str("[IMPERIAL COURT]\n");
    if let Some(houses) = view.pointer("/governance/houses").and_then(Value::as_array) {
        out.push_str(&format!("  Noble Houses ({}):\n", houses.len()));
        for h in houses {
            out.push_str(&format!(
                "    {} ({}) gen={} loyalty={} due={} fief_gdp={:.1} stance={} ai=\"{}\"\n",
                s(h, "/id"),
                s(h, "/name"),
                i(h, "/generation"),
                fmt_bp(i(h, "/loyalty_bp")),
                fmt_bp(i(h, "/feudal_due_bp")),
                f(h, "/fief_gdp"),
                s(h, "/stance"),
                s(h, "/ai_note"),
            ));
        }
    }
    if let Some(govs) = view.pointer("/governance/governors").and_then(Value::as_array) {
        out.push_str(&format!("  Governors ({}):\n", govs.len()));
        for g in govs {
            out.push_str(&format!(
                "    {} ({}) planet={} term_end=m{} ability={} gdp={:.1} proven_illicit={:.1} ai=\"{}\"\n",
                s(g, "/id"),
                s(g, "/name"),
                s(g, "/planet_id"),
                i(g, "/term_end_month"),
                fmt_bp(i(g, "/ability_bp")),
                f(g, "/planet_gdp"),
                f(g, "/proven_illicit"),
                s(g, "/ai_note"),
            ));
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
}

fn render_markets(out: &mut String, view: &Value) {
    out.push_str(&format!(
        "[FISCAL & 10-COMMODITY MARKETS] default_poll_tax={} rd_subsidy={:.1}/m\n",
        s(view, "/fiscal/poll_tax_tier"),
        f(view, "/fiscal/rd_monthly_subsidy"),
    ));
    let tariffs = view.pointer("/fiscal/tariffs").and_then(Value::as_array);
    if let Some(rows) = view.pointer("/markets/rows").and_then(Value::as_array) {
        for r in rows {
            let rid = s(r, "/resource_id");
            let t_row = tariffs.and_then(|arr| arr.iter().find(|t| s(t, "/resource_id") == rid));
            let imp_bp = t_row.map(|t| i(t, "/import_bp")).unwrap_or(0);
            let exp_bp = t_row.map(|t| i(t, "/export_bp")).unwrap_or(0);
            let imp_emb = if b(r, "/import_embargo") { "EMBARGO" } else { "" };
            let exp_emb = if b(r, "/export_embargo") { "EMBARGO" } else { "" };
            out.push_str(&format!(
                "  {:<16} cat={:<10} dom={:.2} intl={:.2} net={:+.1} | imp={} (landed={:.2} {}) | exp={} (net={:.2} {})\n",
                rid,
                s(r, "/category"),
                f(r, "/domestic_price"),
                f(r, "/international_price"),
                f(r, "/domestic_net"),
                fmt_bp(imp_bp),
                f(r, "/corp_landed_import_price"),
                imp_emb,
                fmt_bp(exp_bp),
                f(r, "/corp_net_export_price"),
                exp_emb,
            ));
        }
    }
}

fn render_fleets(out: &mut String, view: &Value) {
    out.push_str("[FLEETS & MILITARY]\n");
    if let Some(fleets) = view.pointer("/military/fleets").and_then(Value::as_array) {
        for fl in fleets {
            out.push_str(&format!(
                "  {} ({}) sys={} ships={} doctrine={} travel_days={}\n",
                s(fl, "/id"),
                s(fl, "/name"),
                s(fl, "/system_id"),
                fl.get("ship_ids").and_then(Value::as_array).map_or(0, Vec::len),
                s(fl, "/doctrine"),
                i(fl, "/travel_days_left"),
            ));
        }
    }
    if let Some(battles) = view.pointer("/military/active_battles").and_then(Value::as_array) {
        if !battles.is_empty() {
            out.push_str(&format!("  Active Battles: {}\n", battles.len()));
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
    if let Some(rfqs) = view.pointer("/contracts/tenders").and_then(Value::as_array) {
        out.push_str(&format!("  Tenders/RFQs ({}):\n", rfqs.len()));
        for r in rfqs {
            out.push_str(&format!(
                "    {} ({}) hull={} qty={} status={} deadline=d{}\n",
                s(r, "/id"),
                s(r, "/title"),
                s(r, "/spec/hull_class"),
                i(r, "/spec/quantity"),
                s(r, "/status"),
                i(r, "/spec/deadline_day"),
            ));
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
}

fn render_corp(out: &mut String, view: &Value) {
    let Some(corp) = view.get("corp").filter(|v| !v.is_null()) else {
        out.push_str("[CORP] (not visible from current seat)\n");
        return;
    };
    out.push_str(&format!(
        "[CORP OPS] cash={:.1} bays={} deliveries={} wages_payable={:.1} dividend_payable={:.1}\n",
        f(corp, "/cash"),
        i(corp, "/shipyard_bays"),
        i(corp, "/total_deliveries"),
        f(corp, "/wages_payable"),
        f(corp, "/dividend_payable"),
    ));
    if let Some(bps) = corp.get("blueprints").and_then(Value::as_array) {
        out.push_str(&format!("  Blueprints ({}):\n", bps.len()));
        for bp in bps {
            out.push_str(&format!(
                "    {} ({}) hull={} cost={:.1} crew={}\n",
                s(bp, "/id"),
                s(bp, "/name"),
                s(bp, "/hull_class"),
                f(bp, "/estimated_cost"),
                i(bp, "/crew_nominal"),
            ));
        }
    }
    if let Some(rds) = corp.get("rd_projects").and_then(Value::as_array) {
        out.push_str(&format!("  R&D Projects ({}):\n", rds.len()));
        for rd in rds {
            out.push_str(&format!(
                "    {} ({}) teams={} progress={}/{} done={}\n",
                s(rd, "/id"),
                s(rd, "/name"),
                i(rd, "/assigned_teams"),
                i(rd, "/progress"),
                i(rd, "/work_required"),
                b(rd, "/completed"),
            ));
        }
    }
}

fn render_diplomacy(out: &mut String, view: &Value) {
    out.push_str("[DIPLOMACY]\n");
    if let Some(pols) = view.get("polities").and_then(Value::as_array) {
        for p in pols {
            if b(p, "/is_player_lord") {
                continue;
            }
            out.push_str(&format!(
                "  {} ({}) contacted={} systems={} warships={} relation={}\n",
                s(p, "/id"),
                s(p, "/name"),
                b(p, "/is_contacted"),
                i(p, "/owned_system_count"),
                i(p, "/warship_count"),
                p.get("diplomacy_with_player")
                    .map(Value::to_string)
                    .unwrap_or_else(|| "-".into()),
            ));
        }
    }
}

fn render_tutorial(out: &mut String, view: &Value) {
    let Some(t) = view.get("lord_tutorial").filter(|v| !v.is_null()) else {
        out.push_str("[TUTORIAL] inactive\n");
        return;
    };
    out.push_str(&format!(
        "[TUTORIAL] active={} step={} all_core_done={} reward_claimed={}\n",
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
