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
            "[LORD] {} ({}) | credits={:.1} | domain={}/{}{} | systems={} | planets={} | pop={} | warships={} | city_tax={:.1}/m | corp_tax={:.1}/m | tariff={:.1}/m\n",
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
            f(view, "/fiscal/last_city_consumption_tax"),
            f(view, "/fiscal/last_domestic_corp_tax"),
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
    out.push_str("[PLANETS · PURE-CREDIT FISCAL TAX & 8-SECTOR DOMESTIC FIRMS]\n");
    for p in collect_all_planets(view) {
        let owner = p.get("owner_polity").and_then(Value::as_str).unwrap_or("");
        let stg = stage_str(p.get("stage").unwrap_or(&Value::Null));
        if owner != my_id && !(b(p, "/habitable") && stg == "claimed") {
            continue;
        }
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
        out.push_str(&format!(
            "  {} ({}) sys={} stage={} gov={} eff={} admin_est={:.1}Cr | wage={:.1}Cr/100w\n    endowment: min_rem={:.0}/{:.0}(g={}) gas_rem={:.0}/{:.0}(g={}) en_cap={:.0} food_cap={:.0}\n    local_policy: barrier={} pref={} anti_takeover={} focus_rebate={}\n    city_tax_rate={} spend={:.1}Cr -> city_tax={:.1}Cr/m | corp_tax_total={:.1}Cr/m | gdp={:.1}Cr/m | pop={} stability={}\n    civic=[{}] civic_queue={} ai_note=\"{}\"\n",
            s(p, "/id"),
            s(p, "/name"),
            s(p, "/system_id"),
            stg,
            s(p, "/governance_mode"),
            fmt_bp(i(p, "/direct_rule_eff_bp")),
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
            i(p, "/population") * 10,
            fmt_bp(i(p, "/stability_bp")),
            civic_str.join(", "),
            p.get("civic_queue").and_then(Value::as_array).map_or(0, Vec::len),
            s(p, "/last_ai_note"),
        ));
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
                    "      [{:<14}] {} ({}) scale={:.1} eff={} cap={:.0} val={:.0} | share={} util={} | rev={:.1} cost={:.1} tax({})={:.1} net={:+.1} cash={:.0} | {} [{}]\n",
                    s(fm, "/sector"),
                    s(fm, "/name"),
                    s(fm, "/id"),
                    f(fm, "/installed_scale"),
                    fmt_bp(i(fm, "/efficiency_bp")),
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
    let intl_open = b(view, "/markets/interstellar_market_open");
    let partners: Vec<String> = view
        .pointer("/markets/open_market_partners")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| format!("{}({})", s(p, "/polity_name"), s(p, "/polity_id")))
                .collect()
        })
        .unwrap_or_default();
    out.push_str(&format!(
        "[DOMESTIC & INTERSTELLAR MARKETS] city_tax={} rd_subsidy={:.1}/m | interstellar={} partners=[{}]\n",
        fmt_bp(i(view, "/fiscal/city_consumption_tax_bp")),
        f(view, "/fiscal/rd_monthly_subsidy"),
        if intl_open { "OPEN" } else { "CLOSED (sign open_market treaty first)" },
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
                    "    {} ({} @ {}) sec={} ask={:.2} cost={:.2} share={} val={:.0} B_stake={} parent={}{}{} | {}\n",
                    s(fm, "/firm_id"),
                    s(fm, "/name"),
                    s(fm, "/planet_name"),
                    s(fm, "/sector"),
                    f(fm, "/ask_price"),
                    f(fm, "/unit_cost"),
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
