//! Composable Royal Council Chamber (`CouncilCharter` + `CouncilRuntime`), Zero-Popup Autocracy
//! Bandwidth & Telemetry Mechanics, Bounded `NotableCharacter` Pool (`<= 12`/polity),
//! Ecclesiastical Seat / Living Deity, and Hall of Laureates (*The Great Dictator* Self-Crowning).
//!
//! Hard Invariants (`06_final_design.md §3.8`):
//! - Zero hardcoded regime enums in permission routing; legacy `RegimeKind` is migration-only.
//! - Shell-cabinet & duplicate-appointment anti-exploit: each distinct living person holding
//!   genuine domain discretion contributes at most `+1` channel; same holder across N seats shares 1 pool.
//! - Parliament exposes audited administrative/economic facts in real time while leaving secret
//!   `UndergroundPact.detected_by_lord` untouched!
//! - Zero RNG in rendering; deterministic `(observed_day, source, reported_value)` telemetry.
//! - Zero pop cloning: `NotableCharacter` references existing planets/houses; brain-drain transfers
//!   natural persons strictly via `strata::move_persons()`.

use std::collections::BTreeSet;

use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::daily_pool;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::state::{
    domain_bits, AuthorityActor, CeremonialSeatState, CivilStratum, ContingencyRule,
    CouncilChannelRules, CouncilCharter, MinisterSource, NotableArchetype, NotableCharacter, PlanetTelemetryReport,
    StandingShortageCase,
};
use crate::v2::society::strata;
use crate::v2::types::{
    AccountId, ColonizationStage, DetRng, DiplomaticState, PlanetGovernance, SeatCommand, WorldV2,
};

pub(super) fn channel_rules(world: &WorldV2, polity_id: &str) -> CouncilChannelRules {
    let base_crown = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/autocrat_base_channels"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(2) as u8;
    let max_crony = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/max_crony_extra_channels"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1) as u8;
    let max_total = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/max_total_channels"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(12) as u8;
    let silicon_bonus = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/silicon_coprocessor_bonus_channels"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(6) as u8;

    let req_sc = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/silicon_upkeep_superconductors_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(4_000);
    let req_mc = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/silicon_upkeep_machinery_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(3_000);
    let req_ai = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/silicon_upkeep_ai_cores_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(3_000);
    let req_en = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/silicon_upkeep_energy_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(12_000);

    let Some(ps) = world.society.polities.get(polity_id) else {
        return CouncilChannelRules::default();
    };

    // Check whether Silicon Coprocessor Grid is enabled via EITHER legacy decree OR a modern
    // enacted FiscalAndAdministration / ResearchAndTalent institution with escrow_milestone + cross_audit,
    // physically backed by Layer-1 JSON `silicon_coprocessor_monthly_upkeep` (closes B5 item #1)!
    let has_coprocessor_decree = ps.steer_orders.values().any(|o| {
        o.version_id.starts_with("l4_neural_coprocessor_grid")
            && matches!(
                o.posture,
                crate::v2::society::state::SteerPosture::EnactDecree
                    | crate::v2::society::state::SteerPosture::Catalyze
            )
    }) || ps.enacted_by_domain.values().any(|rt_id| {
        ps.institution_runtimes
            .get(rt_id)
            .and_then(|rt| ps.institution_blueprints.get(&rt.version_id))
            .is_some_and(|bp| {
                bp.method_dag.has_method("escrow_milestone")
                    && bp.method_dag.has_method("cross_audit")
            })
    });
    let silicon_online = if has_coprocessor_decree {
        if let Some(pol) = world.polities.get(polity_id) {
            let cap_pl = &pol.capital_planet_id;
            let sc = strata::planet_real_resource_stock_milli(world, polity_id, cap_pl, "superconductors");
            let mc = strata::planet_real_resource_stock_milli(world, polity_id, cap_pl, "machinery");
            let ai = strata::planet_real_resource_stock_milli(world, polity_id, cap_pl, "ai_cores");
            let en = strata::planet_real_resource_stock_milli(world, polity_id, cap_pl, "energy");
            sc >= req_sc && mc >= req_mc && ai >= req_ai && en >= req_en
        } else {
            false
        }
    } else {
        false
    };

    let crown_total = if silicon_online {
        base_crown.saturating_add(silicon_bonus)
    } else {
        base_crown
    }
    .min(max_total);
    CouncilChannelRules { crown: crown_total, max_crony, max_total, silicon_online }
}

/// Shared by the live runtime, appointment badges and read-only charter preview.
pub(super) fn minister_channels(
    charter: &CouncilCharter,
    rules: CouncilChannelRules,
    mut credited: impl FnMut(usize),
) -> u8 {
    let limit = rules.max_total.saturating_sub(rules.crown);
    let mut distinct_holders: BTreeSet<&str> = BTreeSet::new();
    let mut crony_channels = 0u8;
    let mut minister_channels = 0u8;
    for (index, seat) in charter.minister_seats.iter().enumerate() {
        if minister_channels == limit { break; }
        // Empty shell seat or zero discretion -> +0 channels!
        if !seat.has_discretion {
            continue;
        }
        let Some(ref holder) = seat.holder_id else {
            continue;
        };
        // Crown holding a minister seat shares Crown's own channels (+0 extra!).
        if holder == "crown" {
            continue;
        }
        // Same living person holding multiple seats shares ONE bandwidth pool!
        if !distinct_holders.insert(holder) {
            continue;
        }
        let before = minister_channels;
        match seat.source {
            MinisterSource::Court => {
                if crony_channels < rules.max_crony {
                    crony_channels += 1;
                    minister_channels += 1;
                }
            }
            MinisterSource::Machine => {
                if rules.silicon_online {
                    minister_channels += 1;
                }
            }
            MinisterSource::Hereditary | MinisterSource::Merit | MinisterSource::Majority => {
                minister_channels += 1;
            }
        }
        if minister_channels > before { credited(index); }
    }
    minister_channels
}

pub fn refresh_council_channels(world: &mut WorldV2, polity_id: &str) {
    let rules = channel_rules(world, polity_id);
    if let Some(ps_mut) = world.society.polities.get_mut(polity_id) {
        ps_mut.runtime.crown_channels_total = rules.crown;
        ps_mut.runtime.minister_channels_total = minister_channels(&ps_mut.charter, rules, |_| {});
        ps_mut.runtime.silicon_coprocessor_online = rules.silicon_online;
    }
}

/// Check available concurrent execution capacity for a new active state action.
pub fn has_free_execution_channel(world: &WorldV2, polity_id: &str, domain_bit: u32) -> bool {
    let Some(ps) = world.society.polities.get(polity_id) else {
        return true;
    };
    let cap = usize::from(ps.runtime.crown_channels_total)
        + usize::from(ps.runtime.minister_channels_total);
    let used = ps.runtime.active_tasks.len();
    if used < cap {
        return true;
    }
    // Assembly committee domain bypasses Crown channel cap when Assembly handles LOCAL_CIVIC.
    domain_bit == domain_bits::LOCAL_CIVIC
        && ps
            .charter
            .authority_rules
            .iter()
            .any(|r| r.domain_bit == domain_bits::LOCAL_CIVIC && r.execute != AuthorityActor::Crown)
}

/// Charter-based constitutional command gate generalizing `rebellion_regime::enforce_parliament_command_gate`.
/// Returns `true` when `cmd` requires an approved Assembly mandate under `CouncilCharter`.
pub fn charter_requires_assembly_mandate(
    world: &WorldV2,
    polity_id: &str,
    cmd: &SeatCommand,
) -> Option<u32> {
    let charter = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| &ps.charter)?;
    if charter.chambers.is_empty() {
        return None;
    }
    let bit = match cmd {
        SeatCommand::SetDiplomacy { action, .. } if action == "declare_war" => {
            domain_bits::WAR_PEACE
        }
        SeatCommand::SetPollTaxTier { .. }
        | SeatCommand::SetSectorTax { .. }
        | SeatCommand::SetCityConsumptionTax { .. }
        | SeatCommand::SetPlanetTax { .. }
        | SeatCommand::ToggleConsumptionTax { .. } => domain_bits::TAX_BUDGET,
        SeatCommand::EnfeoffNoble { .. }
        | SeatCommand::RevokeHouse { .. }
        | SeatCommand::SetGovernorRetention { .. } => domain_bits::FEUDAL_FIEFS,
        SeatCommand::SetGovernorShipyardShutdown { .. } => domain_bits::SHIPYARD_REGULATION,
        _ => return None,
    };
    if charter.domain_requires_assembly_approval(bit) {
        Some(bit)
    } else {
        None
    }
}

pub(super) fn contract_adoption_bp(world: &WorldV2, polity_id: &str) -> i64 {
    world
        .society
        .polities
        .get(polity_id)
        .map(|ps| {
            let mut acc = 0i64;
            let mut cnt = 0i64;
            for adopts in ps.planet_adoptions.values() {
                if let Some(e) = adopts.get("l3_social_contract") {
                    acc += i64::from(e.x_bp);
                    cnt += 1;
                }
            }
            let legacy_bp = if cnt > 0 { acc / cnt } else { 0 };
            // Label-free institutional legitimacy contribution (closes B5 item #2!):
            // enacted institutions using open_public / peer_vote / representative contribute directly.
            let inst_bp = ps
                .enacted_by_domain
                .values()
                .filter_map(|rt_id| ps.institution_runtimes.get(rt_id))
                .filter_map(|rt| {
                    let bp = ps.institution_blueprints.get(&rt.version_id)?;
                    let open = bp.axes.information_flow.primary == "open_public"
                        || bp.axes.information_flow.primary == "independent_audit";
                    let delib = bp.axes.decision_making.primary == "peer_vote"
                        || bp.axes.decision_making.primary == "representative"
                        || bp.axes.decision_making.primary == "consultative";
                    if open || delib {
                        Some(i64::from(rt.series_reliability_bp))
                    } else {
                        None
                    }
                })
                .max()
                .unwrap_or(0);
            legacy_bp.max(inst_bp)
        })
        .unwrap_or(0)
}

pub(super) fn amendment_resistance(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    old_charter: &CouncilCharter,
    new_charter: &CouncilCharter,
    force_override: bool,
    noble_house_count: usize,
    l3_contract_bp: i64,
) -> Result<serde_json::Value, CoreError> {
    let stripped_assembly = !old_charter.chambers.is_empty() && new_charter.chambers.is_empty();
    let old_noble_seats = old_charter
        .minister_seats
        .iter()
        .filter(|s| s.source == MinisterSource::Hereditary)
        .count();
    let new_noble_seats = new_charter
        .minister_seats
        .iter()
        .filter(|s| s.source == MinisterSource::Hereditary)
        .count();
    let stripped_nobles = new_noble_seats < old_noble_seats;

    eval_data_lua_policy(
        data,
        "society/ecology.lua",
        "evaluate_charter_amendment_resistance",
        &json!({
            "stripped_assembly": stripped_assembly,
            "stripped_nobles": stripped_nobles,
            "declared_living_deity": false,
            "l3_contract_bp": l3_contract_bp,
            "noble_house_count": noble_house_count,
            "force_override": force_override,
        }),
    )
}

/// Amend `CouncilCharter` strictly under the OLD charter's rules (`06_final_design.md §3.8`).
pub fn apply_amend_council_charter(
    world: &mut WorldV2,
    polity_id: &str,
    mut new_charter: CouncilCharter,
    force_override: bool,
) -> Result<String, CoreError> {
    new_charter
        .validate()
        .map_err(CoreError::InvalidAction)?;

    let old_charter = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| ps.charter.clone())
        .unwrap_or_default();

    // Must be approved under OLD charter unless `force_override == true`!
    if old_charter.domain_requires_assembly_approval(domain_bits::CHARTER_AMEND) && !force_override
    {
        return Err(CoreError::InvalidAction(
            "【旧宪章约束】现行宪章规定修宪须经商议院批准；如需强行改制，请勾选强行改制（将引发失权集团强烈反制与叛乱风险）。"
                .into(),
        ));
    }

    let noble_house_count = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id)
        .count();
    let eval = amendment_resistance(
        &world.data_arc(), &old_charter, &new_charter, force_override,
        noble_house_count, contract_adoption_bp(world, polity_id),
    )?;
    let grievance_delta = eval["grievance_delta_bp"].as_i64().unwrap_or(0) as i32;
    let triggers_crisis = eval["triggers_crisis"].as_bool().unwrap_or(false);

    new_charter.revision = old_charter.revision.saturating_add(1);
    let derived_regime = new_charter.derived_regime_kind();
    let is_living_deity = world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.wings.living_deity_proclaimed);
    let has_silicon = world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.runtime.silicon_coprocessor_online);
    let emergent_name = new_charter.emergent_title_zh(is_living_deity, has_silicon);

    let open_proc_mandate = new_charter.open_procurement_mandate;
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        let now_has_chambers = !new_charter.chambers.is_empty();
        ps.charter = new_charter;
        if now_has_chambers && ps.wings.living_deity_proclaimed {
            ps.wings.living_deity_proclaimed = false;
            if matches!(ps.wings.ecclesiastical_seat, CeremonialSeatState::SelfHeldCrown) {
                ps.wings.ecclesiastical_seat = CeremonialSeatState::Vacant;
            }
        }
    }
    if let Some(reg) = world.governance.regime_book.polities.get_mut(polity_id) {
        reg.regime = derived_regime;
        reg.parliament.open_procurement_mandate = open_proc_mandate;
        if triggers_crisis {
            reg.legitimacy_crisis = true;
        }
    }
    if grievance_delta > 0 {
        for house in world.governance.houses.values_mut() {
            if house.polity_id == polity_id {
                house.loyalty_bp = (house.loyalty_bp - grievance_delta).clamp(0, 10_000);
            }
        }
    }

    refresh_council_channels(world, polity_id);

    Ok(format!(
        "新宪章生效 · {emergent_name} · 贵族忠诚下降 {}%",
        grievance_delta / 100
    ))
}

/// Appoint, vacate, or self-crown (`holder_kind = "self_crown"` / `"living_deity"`) a Minister,
/// Ecclesiastical Head, or Laureate Hall seat!
pub fn apply_appoint_council_seat(
    world: &mut WorldV2,
    polity_id: &str,
    seat_kind: &str,
    seat_id: &str,
    holder_kind: &str,
    holder_id: Option<&str>,
) -> Result<String, CoreError> {
    let sk = seat_kind.trim().to_ascii_lowercase();
    let hk = holder_kind.trim().to_ascii_lowercase();

    if sk == "minister" {
        let resolved_name: Option<String> = match hk.as_str() {
            "vacant" => None,
            "self_crown" | "crown" => Some("帝国君主亲兼".into()),
            "noble_house" => {
                let hid = holder_id.ok_or_else(|| {
                    CoreError::InvalidAction("任命贵族大臣须指定 holder_id".into())
                })?;
                let h = world
                    .governance
                    .houses
                    .get(hid)
                    .filter(|h| h.polity_id == polity_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("本国不存在贵族家族 {hid}")))?;
                Some(format!("{}·{}", h.name, h.head_name))
            }
            "governor" => {
                let gid = holder_id.ok_or_else(|| {
                    CoreError::InvalidAction("任命总督大臣须指定 holder_id".into())
                })?;
                let g = world
                    .governance
                    .governors
                    .get(gid)
                    .filter(|g| g.polity_id == polity_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("本国不存在总督 {gid}")))?;
                Some(g.name.clone())
            }
            "notable" => {
                let cid = holder_id.ok_or_else(|| {
                    CoreError::InvalidAction("任命廷臣名流须指定 holder_id".into())
                })?;
                let n = world
                    .society
                    .polities
                    .get(polity_id)
                    .and_then(|ps| ps.wings.notable_pool.iter().find(|n| n.id == cid && n.emigrated_to.is_none()))
                    .ok_or_else(|| CoreError::InvalidAction(format!("名流池中无可用人物 {cid}")))?;
                Some(n.name_zh.clone())
            }
            "machine_node" => Some("中枢算法副脑节点".into()),
            _ => {
                return Err(CoreError::InvalidAction(format!(
                    "不支持的任命类型 holder_kind={holder_kind}"
                )))
            }
        };

        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let seat = ps
            .charter
            .minister_seats
            .iter_mut()
            .find(|s| s.seat_id == seat_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("商议厅不存在大臣席位 {seat_id}")))?;

        if hk == "vacant" {
            seat.holder_id = None;
            seat.holder_name_zh = None;
        } else if hk == "self_crown" || hk == "crown" {
            seat.holder_id = Some("crown".into());
            seat.holder_name_zh = resolved_name;
        } else if hk == "machine_node" {
            seat.holder_id = Some(format!("machine:{seat_id}"));
            seat.holder_name_zh = resolved_name;
        } else {
            seat.holder_id = Some(format!("{hk}:{}", holder_id.unwrap_or_default()));
            seat.holder_name_zh = resolved_name;
        }
        let msg = format!(
            "商议厅大臣席位 [{}] 任命更新 -> {}",
            seat.title_zh,
            seat.holder_name_zh.as_deref().unwrap_or("空缺")
        );
        refresh_council_channels(world, polity_id);
        return Ok(msg);
    }

    if sk == "ecclesiastical" || sk == "sanctum" || sk == "prelate" {
        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        match hk.as_str() {
            "vacant" => {
                ps.wings.ecclesiastical_seat = CeremonialSeatState::Vacant;
                ps.wings.living_deity_proclaimed = false;
                return Ok("圣殿宗座席位已悬空。".into());
            }
            "self_crown" | "crown" => {
                ps.wings.ecclesiastical_seat = CeremonialSeatState::SelfHeldCrown;
                ps.wings.living_deity_proclaimed = false;
                let title = ps.wings.sovereign_grand_title_zh("帝国君主");
                return Ok(format!("政教合一：陛下亲兼至高大祭司！当前御号：【{title}】"));
            }
            "living_deity" => {
                ps.wings.ecclesiastical_seat = CeremonialSeatState::SelfHeldCrown;
                ps.wings.living_deity_proclaimed = true;
                let title = ps.wings.sovereign_grand_title_zh("帝国君主");
                return Ok(format!(
                    "神权加冕：陛下自封「人民的活体真神」！（警告：战败或饥荒将直接引爆 L1 伪神幻灭危机）御号：【{title}】"
                ));
            }
            "notable" => {
                let cid = holder_id.ok_or_else(|| {
                    CoreError::InvalidAction("任命独立大祭司须指定 holder_id".into())
                })?;
                let found = ps
                    .wings
                    .notable_pool
                    .iter()
                    .find(|n| n.id == cid && n.emigrated_to.is_none())
                    .cloned()
                    .ok_or_else(|| CoreError::InvalidAction(format!("名流池中无可用人物 {cid}")))?;
                ps.wings.ecclesiastical_seat = CeremonialSeatState::Appointed {
                    char_id: found.id,
                    name_zh: found.name_zh.clone(),
                    skill_bp: found.skill_bp,
                    aligned_practice_id: found.aligned_practice_id,
                };
                ps.wings.living_deity_proclaimed = false;
                return Ok(format!("独立大祭司 [{}] 登座圣殿宗座！", found.name_zh));
            }
            _ => {
                return Err(CoreError::InvalidAction(format!(
                    "宗座不支持 holder_kind={holder_kind}"
                )))
            }
        }
    }

    if sk == "laureate" {
        let arch = NotableArchetype::parse(seat_id).ok_or_else(|| {
            CoreError::InvalidAction(format!("未知桂冠席位 {seat_id}"))
        })?;
        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        match hk.as_str() {
            "vacant" => {
                ps.wings.laureate_seats.insert(arch, CeremonialSeatState::Vacant);
                return Ok(format!("桂冠殿 [{}] 已空缺。", arch.zh_title()));
            }
            "self_crown" | "crown" => {
                ps.wings
                    .laureate_seats
                    .insert(arch, CeremonialSeatState::SelfHeldCrown);
                let title = ps.wings.sovereign_grand_title_zh("帝国君主");
                return Ok(format!(
                    "【朕亲自兼任】陛下将「{}」桂冠收入圣名！当前御号：【{title}】",
                    arch.zh_title()
                ));
            }
            "notable" => {
                let cid = holder_id.ok_or_else(|| {
                    CoreError::InvalidAction("授予桂冠须指定名流 holder_id".into())
                })?;
                let found = ps
                    .wings
                    .notable_pool
                    .iter()
                    .find(|n| n.id == cid && n.emigrated_to.is_none())
                    .cloned()
                    .ok_or_else(|| CoreError::InvalidAction(format!("名流池中无可用人物 {cid}")))?;
                ps.wings.laureate_seats.insert(
                    arch,
                    CeremonialSeatState::Appointed {
                        char_id: found.id,
                        name_zh: found.name_zh.clone(),
                        skill_bp: found.skill_bp,
                        aligned_practice_id: found.aligned_practice_id,
                    },
                );
                return Ok(format!(
                    "名流 [{}] 获授帝国「{}」桂冠！",
                    found.name_zh,
                    arch.zh_title()
                ));
            }
            _ => {
                return Err(CoreError::InvalidAction(format!(
                    "桂冠殿不支持 holder_kind={holder_kind}"
                )))
            }
        }
    }

    Err(CoreError::InvalidAction(format!(
        "未知席位类别 seat_kind={seat_kind}（支持 minister / ecclesiastical / laureate）"
    )))
}

/// Configure one of the Sovereign's standing zero-popup contingency rules (`<= 3`).
pub fn apply_set_contingency_rule(
    world: &mut WorldV2,
    polity_id: &str,
    rule_index: u8,
    commodity_id: String,
    threshold_shortage_bp: u16,
    max_monthly_spend_cr: i64,
    enabled: bool,
) -> Result<String, CoreError> {
    let max_rules = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/max_standing_contingency_rules"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(3) as u8;
    if rule_index >= max_rules {
        return Err(CoreError::InvalidAction(format!(
            "常设应急预案槽位越界（仅允许 0..{}）",
            max_rules
        )));
    }
    let th_min = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/contingency_threshold_min_bp"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(500) as u16;
    let th_max = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/contingency_threshold_max_bp"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(9_500)
        .max(u64::from(th_min)) as u16;
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    let rule = ContingencyRule {
        rule_index,
        commodity_id: commodity_id.clone(),
        threshold_shortage_bp: threshold_shortage_bp.clamp(th_min, th_max),
        max_monthly_spend: Milli::from_int(max_monthly_spend_cr.max(0)),
        enabled,
    };
    if let Some(existing) = ps
        .runtime
        .contingency_rules
        .iter_mut()
        .find(|r| r.rule_index == rule_index)
    {
        *existing = rule;
    } else {
        ps.runtime.contingency_rules.push(rule);
        ps.runtime.contingency_rules.sort_by_key(|r| r.rule_index);
    }
    Ok(format!(
        "自动托底已{} · 短缺阈值 {}%",
        if enabled { "启用" } else { "停用" }, threshold_shortage_bp.clamp(th_min, th_max) / 100
    ))
}

/// Monthly update for:
/// 1. Deterministic lagged/sycophancy planet telemetry (never revealing secret `UndergroundPact`);
/// 2. Bounded `NotableCharacter` pool (`<= 12`/polity, aging & archival);
/// 3. *The Great Dictator* self-crowning outcomes (low-literacy noble art buying vs high-literacy
///    `strata::move_persons()` brain-drain emigration & satire sparks);
/// 4. Standing shortage risk board (zero popups!).
pub fn settle_council_and_wings_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let month = world.clock.month_index();
    let day = world.clock.day;
    let lut_u64 = |ptr: &str, fb: u64| -> u64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(fb)
    };
    let max_notables = lut_u64("/society_daily/max_active_notables_per_polity", 12) as usize;
    let notable_soft_target = lut_u64("/society_daily/notable_active_soft_target", 6) as usize;
    let notable_spawn_interval = lut_u64("/society_daily/notable_spawn_interval_months", 6).max(1) as u32;
    let notable_max_age = lut_u64("/society_daily/notable_max_age_months", 480) as u16;
    let notable_skill_base = lut_u64("/society_daily/notable_skill_base_bp", 5_500);
    let notable_skill_span = lut_u64("/society_daily/notable_skill_span_bp", 3_800).max(1);
    let art_buy_cash_div = lut_u64("/society_daily/noble_art_buy_max_cash_div", 10).max(1) as i64;
    let brain_drain_min_civ = (lut_u64("/society_daily/brain_drain_min_remaining_pops", 1) as i64)
        .max(1)
        .saturating_mul(crate::v2::types::PERSONS_PER_POP);
    let media_base = lut_u64("/society_daily/media_afford_base_bp", 3_500) as i64;
    let media_w = lut_u64("/society_daily/media_afford_share_weight_bp", 8_000) as i64;
    let media_floor = lut_u64("/society_daily/media_floor_afford_bp", 2_500) as i64;
    let def_media_share = lut_u64("/society_daily/default_planet_media_share_bp", 2_000) as i64;

    let surnames: Vec<String> = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/notable_surnames"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_str).map(str::to_string).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["沈".into()]);
    let givens: Vec<String> = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/notable_givens"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_str).map(str::to_string).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["明远".into()]);

    let data = world.data_arc();
    let polity_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();

    // Refresh council execution channels first (fast deterministic state update), then gather read-only
    // Lua payloads across all polities and evaluate `society/council.lua` in parallel!
    for pid in &polity_ids {
        refresh_council_channels(world, pid);
    }

    struct CouncilTask {
        pid: String,
        cap_planet_id: String,
        self_titles: u32,
        recent_cas: i64,
        payload: serde_json::Value,
    }
    let mut op_planets_by_polity: std::collections::BTreeMap<&str, Vec<&str>> =
        std::collections::BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational {
            if let Some(own) = pl.owner_polity.as_deref() {
                op_planets_by_polity.entry(own).or_default().push(pl.id.as_str());
            }
        }
    }

    let mut tasks: Vec<CouncilTask> = Vec::with_capacity(polity_ids.len());
    for pid in polity_ids {
        let (
            has_chambers,
            has_cabinet,
            silicon_online,
            living_deity,
            cap_planet_id,
            self_titles,
            ascended_bp,
            max_humanist_bp,
            cap_media_afford_bp,
        ) = {
            let Some(ps) = world.society.polities.get(&pid) else {
                continue;
            };
            let cap = world
                .polities
                .get(&pid)
                .map(|p| p.capital_planet_id.clone())
                .unwrap_or_default();
            let asc = ps
                .ascension_routes
                .values()
                .filter(|r| r.eligible)
                .map(|_| 10_000i64)
                .max()
                .unwrap_or(0);
            let max_hum = ps
                .planet_adoptions
                .values()
                .filter_map(|m| m.get("l2_humanist_eminence").map(|e| i64::from(e.x_bp)))
                .max()
                .unwrap_or(0)
                .max(
                    // Label-free Hall of Laureates unlock via `honor_citation` method mastery (closes B5 item #3!)
                    ps.research_plan
                        .unlocked_methods
                        .get("honor_citation")
                        .copied()
                        .map(i64::from)
                        .unwrap_or(0),
                );
            let cap_m_share = ps
                .planet_media_share_bp
                .get(&cap)
                .copied()
                .map(i64::from)
                .unwrap_or(def_media_share);
            let cap_m_aff = (media_base + (cap_m_share * media_w) / 10_000).clamp(media_floor, 10_000);
            (
                !ps.charter.chambers.is_empty(),
                !ps.charter.minister_seats.is_empty(),
                ps.runtime.silicon_coprocessor_online,
                ps.wings.living_deity_proclaimed,
                cap,
                ps.wings.self_held_title_count(),
                asc,
                max_hum,
                cap_m_aff,
            )
        };

        let mut planets_payload: Vec<serde_json::Value> = Vec::new();
        let mut tot_civ = 0i64;
        let mut tot_lit = 0i64;
        for &pl_id in op_planets_by_polity.get(pid.as_str()).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(sv) = world.society.strata.planet_civilians.get(pl_id) {
                tot_civ += sv.total();
                tot_lit += sv.literate + sv.skilled + sv.researcher;
            }
            let fatigue = world
                .ledger
                .mobilization
                .get(&pid)
                .and_then(|b| b.policy.planets.get(pl_id))
                .map(|pr| pr.fatigue_bp)
                .unwrap_or(0);
            let skim = match world.governance.planets.get(pl_id).map(|g| &g.governance) {
                Some(PlanetGovernance::AppointedGov { gov_id, .. }) => world
                    .governance
                    .governors
                    .get(gov_id)
                    .map(|g| g.last_month_skim.raw())
                    .unwrap_or(0),
                _ => 0,
            };
            let pl_sys = world
                .galaxy
                .planets
                .get(pl_id)
                .map(|p| p.system_id.as_str())
                .unwrap_or("");
            let (comm_days, phys_lag_months) = crate::v2::spacetime::planetary_reporting_lag(
                world,
                &pid,
                pl_sys,
                has_chambers,
                has_cabinet,
                silicon_online,
            );
            planets_payload.push(json!({
                "planet_id": pl_id,
                "fatigue_bp": fatigue,
                "skim_milli": skim,
                "comm_days": comm_days,
                "phys_lag_months": phys_lag_months,
            }));
        }
        let lit_plus_bp = if tot_civ > 0 {
            ((i128::from(tot_lit) * 10_000) / i128::from(tot_civ)).clamp(0, 10_000) as i64
        } else {
            3_000
        };
        let noble_count = world
            .governance
            .houses
            .values()
            .filter(|h| h.polity_id == pid)
            .count();
        let cap_avail_res = world
            .society
            .strata
            .planet_civilians
            .get(&cap_planet_id)
            .map(|sv| sv.researcher + sv.skilled)
            .unwrap_or(0);
        let recent_cas: i64 = world
            .ledger
            .mobilization
            .get(&pid)
            .map(|b| b.policy.planets.values().map(|pr| pr.last_monthly_casualties).sum())
            .unwrap_or(0);

        tasks.push(CouncilTask {
            pid,
            cap_planet_id: cap_planet_id.clone(),
            self_titles,
            recent_cas,
            payload: json!({
                "has_chambers": has_chambers,
                "has_cabinet": has_cabinet,
                "silicon_online": silicon_online,
                "capital_planet_id": cap_planet_id,
                "planets": planets_payload,
                "literate_plus_bp": lit_plus_bp,
                "max_humanist_bp": max_humanist_bp,
                "self_held_titles": self_titles,
                "cap_media_afford_bp": cap_media_afford_bp,
                "noble_house_count": noble_count,
                "sovereign_ascended_bp": ascended_bp,
                "cap_avail_researchers_and_skilled": cap_avail_res,
                "living_deity_proclaimed": living_deity,
                "recent_casualties": recent_cas,
            }),
        });
    }

    let council_outs: Vec<Result<serde_json::Value, CoreError>> = if tasks.len() >= 2 {
        daily_pool::daily_par_map(&tasks, |t| {
            eval_data_lua_policy(
                &data,
                "society/council.lua",
                "evaluate_polity_council_month",
                &t.payload,
            )
        })
    } else {
        tasks
            .iter()
            .map(|t| {
                eval_data_lua_policy(
                    &data,
                    "society/council.lua",
                    "evaluate_polity_council_month",
                    &t.payload,
                )
            })
            .collect()
    };

    for (task, res) in tasks.into_iter().zip(council_outs) {
        let lua_out = res?;
        let CouncilTask {
            pid,
            cap_planet_id,
            self_titles,
            recent_cas,
            ..
        } = task;

        let mut standing_cases = Vec::new();
        if let Some(arr) = lua_out["standing_cases"].as_array() {
            for row in arr {
                if let Some(pl_id) = row["planet_id"].as_str() {
                    standing_cases.push(StandingShortageCase {
                        planet_id: pl_id.to_string(),
                        resource_id: "consumer_goods".into(),
                        shortage_bp: row["shortage_bp"].as_u64().unwrap_or(0).min(10_000) as u16,
                        consecutive_months: 1,
                        auto_handled: row["auto_handled"].as_bool().unwrap_or(false),
                    });
                }
            }
        }
        if let Some(t_arr) = lua_out["telemetries"].as_array() {
            if let Some(ps) = world.society.polities.get_mut(&pid) {
                for row in t_arr {
                    let Some(pl_id) = row["planet_id"].as_str() else {
                        continue;
                    };
                    let lag = row["lag_months"].as_u64().unwrap_or(0).min(255) as u8;
                    let should_refresh = lag == 0 || month % u32::from(lag.max(1)) == 0;
                    if should_refresh || !ps.runtime.telemetry_by_planet.contains_key(pl_id) {
                        ps.runtime.telemetry_by_planet.insert(
                            pl_id.to_string(),
                            PlanetTelemetryReport {
                                observed_day: day,
                                lag_months: lag,
                                source: row["source"].as_str().unwrap_or("governor_memorial").to_string(),
                                reported_unrest_bp: row["reported_unrest_bp"].as_i64().unwrap_or(0),
                                reported_skim_milli: row["reported_skim_milli"].as_i64().unwrap_or(0),
                                reported_foreign_meme_bp: 0,
                                sycophancy_masked: row["sycophancy_masked"].as_bool().unwrap_or(false),
                            },
                        );
                    }
                }
            }
        }

        // Age existing notables & spawn candidates deterministically up to bounded cap.
        let spawn_needed = world.society.polities.get(&pid).is_some_and(|ps| {
            ps.wings.notable_pool.len() < max_notables.min(notable_soft_target)
                && month % notable_spawn_interval == 0
        });
        let new_notable = if spawn_needed && !cap_planet_id.is_empty() {
            let mut rng =
                DetRng::from_parts(&world.rng_secret, &format!("notable:{pid}"), u64::from(month));
            let archs = [
                NotableArchetype::EcclesiasticalHead,
                NotableArchetype::GrandPhilosopher,
                NotableArchetype::LaureateOfLetters,
                NotableArchetype::ChiefSavant,
                NotableArchetype::MasterArtisan,
            ];
            let s = &surnames[(rng.next_u64() as usize) % surnames.len()];
            let g = &givens[(rng.next_u64() as usize) % givens.len()];
            let arch = archs[(rng.next_u64() as usize) % archs.len()];
            let skill_bp = (notable_skill_base + (rng.next_u64() % notable_skill_span)).min(10_000) as u16;
            let nid = world.society.alloc_id("notable");
            Some(NotableCharacter {
                id: nid,
                name_zh: format!("{s}{g}"),
                archetype: arch,
                origin_planet_id: cap_planet_id.clone(),
                aligned_practice_id: match arch {
                    NotableArchetype::EcclesiasticalHead => "l1_celestial_mandate".into(),
                    NotableArchetype::GrandPhilosopher => "l1_clockwork_empiricism".into(),
                    NotableArchetype::LaureateOfLetters => "l2_vernacular_print".into(),
                    NotableArchetype::ChiefSavant => "l2_cybernetic_pragmatism".into(),
                    NotableArchetype::MasterArtisan => "l2_courtly_patronage".into(),
                },
                skill_bp,
                age_months: 0,
                emigrated_to: None,
            })
        } else {
            None
        };

        let laureate_unlocked = lua_out["laureate_hall_unlocked"].as_bool().unwrap_or(false);
        let self_mode = lua_out["self_crown_mode"].as_str().unwrap_or("none").to_string();
        let art_buy_cr = lua_out["noble_art_buy_cr"].as_i64().unwrap_or(0);
        let drain_persons = lua_out["brain_drain_persons"].as_i64().unwrap_or(0);
        let cult_zeal_bp = lua_out["cult_zeal_bp"].as_u64().unwrap_or(0).min(10_000) as u16;
        let satire_spark_bp = lua_out["satire_spark_bp"].as_u64().unwrap_or(0).min(10_000) as u16;
        let deity_shock_bp = lua_out["deity_faith_shock_bp"].as_u64().unwrap_or(0).min(10_000) as u16;

        if let Some(ps) = world.society.polities.get_mut(&pid) {
            ps.runtime.standing_cases = standing_cases;
            ps.wings.sanctum_unlocked = true;
            ps.wings.laureate_hall_unlocked = laureate_unlocked;
            ps.wings.last_cult_zeal_bp = cult_zeal_bp;
            ps.wings.last_satire_spark_bp = satire_spark_bp;
            let mut retired = 0u32;
            ps.wings.notable_pool.retain_mut(|n| {
                n.age_months = n.age_months.saturating_add(1);
                if n.age_months > notable_max_age || n.emigrated_to.is_some() {
                    retired += 1;
                    false
                } else {
                    true
                }
            });
            ps.wings.archived_notables_count = ps.wings.archived_notables_count.saturating_add(retired);
            if let Some(cand) = new_notable {
                if ps.wings.notable_pool.len() < max_notables {
                    ps.wings.notable_pool.push(cand);
                }
            }
            if self_titles > 0 {
                ps.wings.last_self_crown_mode = self_mode;
            }
        }

        // Low-literacy personality cult theater: loyal nobles actually pay from `NobleHouse -> Polity`!
        if art_buy_cr > 0 {
            let noble_ids: Vec<String> = world
                .governance
                .houses
                .values()
                .filter(|h| h.polity_id == pid)
                .map(|h| h.id.clone())
                .collect();
            if !noble_ids.is_empty() {
                let per_house = Milli::from_int((art_buy_cr / noble_ids.len() as i64).max(1));
                for hid in noble_ids {
                    let acc = AccountId::NobleHouse(hid);
                    let bal = world.ledger.balance(&acc);
                    let pay = per_house.min(Milli(bal.raw() / art_buy_cash_div));
                    if pay > Milli::ZERO {
                        world.ledger.transfer(
                            acc,
                            AccountId::Polity(pid.clone()),
                            pay,
                            "贵族竞购陛下御作与宫廷崇拜献金",
                            None,
                        )?;
                    }
                }
            }
        }

        // High-literacy brain-drain: conserved natural persons emigrate to open trade partner!
        if drain_persons > 0 && !cap_planet_id.is_empty() {
            let partner_cap: Option<(String, String)> = world.polities.get(&pid).and_then(|pol| {
                pol.diplomacy
                    .iter()
                    .filter(|(_, d)| matches!(d, DiplomaticState::TradePact))
                    .filter_map(|(other_id, _)| {
                        let op = world.polities.get(other_id)?;
                        Some((other_id.clone(), op.capital_planet_id.clone()))
                    })
                    .next()
            });
            if let Some((dst_pol, dst_planet)) = partner_cap {
                let src_ok = world
                    .polities
                    .get(&pid)
                    .and_then(|p| p.pop_pools.get(&cap_planet_id))
                    .is_some_and(|pool| pool.civilian_persons > drain_persons + brain_drain_min_civ);
                if src_ok {
                    if let Some(src_pool) = world
                        .polities
                        .get_mut(&pid)
                        .and_then(|p| p.pop_pools.get_mut(&cap_planet_id))
                    {
                        src_pool.civilian_persons -= drain_persons;
                    }
                    if let Some(dst_pool) = world
                        .polities
                        .get_mut(&dst_pol)
                        .and_then(|p| p.pop_pools.get_mut(&dst_planet))
                    {
                        dst_pool.civilian_persons += drain_persons;
                    }
                    let mut src_sv = world
                        .society
                        .strata
                        .planet_civilians
                        .get(&cap_planet_id)
                        .copied()
                        .unwrap_or_default();
                    let mut dst_sv = world
                        .society
                        .strata
                        .planet_civilians
                        .get(&dst_planet)
                        .copied()
                        .unwrap_or_default();
                    let _ = strata::move_persons(
                        &mut src_sv,
                        &mut dst_sv,
                        drain_persons,
                        Some(&[
                            CivilStratum::Researcher,
                            CivilStratum::Skilled,
                            CivilStratum::Literate,
                        ]),
                    );
                    world
                        .society
                        .strata
                        .planet_civilians
                        .insert(cap_planet_id.clone(), src_sv);
                    world
                        .society
                        .strata
                        .planet_civilians
                        .insert(dst_planet.clone(), dst_sv);
                    if let Some(ps) = world.society.polities.get_mut(&pid) {
                        ps.wings.cumulative_brain_drain_persons += drain_persons;
                    }
                }
            }
        }

        // Living Deity defeat/famine shock (value computed by Layer-2 Lua from Layer-1 JSON!)
        if deity_shock_bp > 0 {
            if let Some(ps) = world.society.polities.get_mut(&pid) {
                if let Some(adopts) = ps.planet_adoptions.get_mut(&cap_planet_id) {
                    if let Some(e) = adopts.get_mut("l1_celestial_mandate") {
                        e.r_bp = e.r_bp.saturating_add(deity_shock_bp).min(10_000);
                    }
                }
            }
            notes.push(format!(
                "【神性反噬】{pid} 活体真神遭遇重挫（战损 {} 人），首都正统信仰抵制激增 +{} bp！",
                recent_cas, deity_shock_bp
            ));
        }
    }

    Ok(notes)
}
