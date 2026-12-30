//! Phase 3 Marine Cell-by-Cell `BoardingFront` Urban Corridor Warfare,
//! Intact Capital/Titan Ship Capture, `Prisoner` Ransom/Repatriation,
//! Foreign Tech Reverse-Engineering, and 4-Tab Giant-Ship Cutaway Projection.
//!
//! Strict engineering invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), zero floating-point types.
//! - Deterministic `BTreeMap` / `BTreeSet` only (zero unordered hash containers).
//! - Zero post-genesis money creation (`AccountId::External` net flow = 0).
//! - 100% conserved natural persons (`OriginCohort` reconciled with `PlanetPopPool::assigned_ship_persons`
//!   across boarding casualties, `Prisoner` capture, and ransom/repatriation).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;

use crate::v2::force_transfer::{self, OwnedGroundSlice};
use crate::v2::ground_warfare::{self, CombatTheater, GroundUnitKind, OpenFrontCombatInput};
use crate::v2::military::polities_at_war;
use crate::v2::patent_ecosystem::{
    ensure_patent_ecosystem_initialized, frontier_work_required_with_data,
    recompute_galactic_frontier_and_public_pool, sync_corp_frontier_unlocks, TechFrontier,
};
use crate::v2::ship::boarding_graph::{
    canonical_edge, count_intact_external_mounts_with_luts,
    deck_outer_pd_stats_with_luts, effective_defense_with_snap_and_luts, BoardingGraph, DailyAlienBattleSnap,
};


use crate::v2::ship::layout::{
    DeckHitTelemetryEvent, Dir6, ExternalMountKind, FaceId, FixedCompartment,
    HullArchitectureStyle, PowerHeatGear, ShipDeckRuntimeState, SpaceBayShell,
};
use crate::v2::ship_blocks::{
    resolve_ship_macro_state, BlockChassisTier, FitOutKind,
    HullShellKind, MacroBlockEvaluation, MacroBlockLayout, MacroCellCoordDef,
};
use crate::v2::ship_cohorts::{
    apply_cohort_casualties_by_origin, convert_captured_cohorts_to_prisoners,
    embark_persons_to_ship, find_polity_for_origin_pool, naval_crew_persons, normalize_cohorts,
    reconcile_or_migrate_ship_cohorts, repatriate_prisoners_from_ship, ShipCohortRole,
    ShipOriginCohort,
};
use crate::v2::ship_intel::{self, CellIntelFogState};
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, DiplomaticState, FleetId, HullClass, LocationId,
    MaterialFamily, OwnerId, PhysicsDomain, PlanetId, PolityId, Seat, SeatCommand, ShipId,
    SystemId, WorldV2,
};
use crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
use crate::v2::wild_factions::{
    faction_combat_capabilities, is_wild_faction_polity, WildFactionKind,
};

const FOREIGN_PRIZE_TAG_PREFIX: &str = "[FOREIGN_PRIZE_FROM:";
pub const REVERSE_ENGINEERED_MARKER: &str = "【逆向工程完成】";

#[inline]
fn round_div_i128(num: i128, den: i128) -> i128 {
    if den <= 0 {
        return 0;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    }
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

#[inline]
fn bd_static_i64(rel_ptr: &str, default_val: i64) -> i64 {
    sc_v2_data::types::CompiledV2Data::official_base_static()
        .merged_json_root
        .pointer(&format!("/combat/boarding_and_ground/{rel_ptr}"))
        .and_then(|v| v.as_i64())
        .unwrap_or(default_val)
}

#[inline]
fn walk_rel_ptr<'a>(root: Option<&'a serde_json::Value>, rel_ptr: &str) -> Option<&'a serde_json::Value> {
    let mut cur = root?;
    for seg in rel_ptr.split('/') {
        if seg.is_empty() {
            continue;
        }
        cur = cur.get(seg)?;
    }
    Some(cur)
}

#[inline]
fn bd_bundle_i64(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    rel_ptr: &str,
    default_val: i64,
) -> i64 {
    if let Some(l) = luts {
        if let Some(v) = walk_rel_ptr(l.baked_rules.get("boarding"), rel_ptr).and_then(|v| v.as_i64()) {
            return v;
        }
    }
    walk_rel_ptr(
        data.merged_json_root
            .get("combat")
            .and_then(|v| v.get("boarding_and_ground")),
        rel_ptr,
    )
    .and_then(|v| v.as_i64())
    .unwrap_or(default_val)
}

#[inline]
fn bd_world_i64(world: &WorldV2, rel_ptr: &str, default_val: i64) -> i64 {
    bd_bundle_i64(world.data(), world.try_luts(), rel_ptr, default_val)
}

#[derive(Clone, Copy)]
struct BoardingDailyParams {
    empty_adv_bp: u32,
    empty_def_bp: u32,
    empty_collat_bp: u32,
    open_adv_bp: u32,
    open_def_bp: u32,
    open_prom_collat_bp: u32,
    open_civ_collat_bp: u32,
    honey_barracks_adv_bp: u32,
    honey_barracks_def_bp: u32,
    honey_adv_bp: u32,
    honey_def_bp: u32,
    honey_hab_collat_bp: u32,
    honey_civ_collat_bp: u32,
    citadel_adv_bp: u32,
    citadel_def_bp: u32,
    citadel_collat_bp: u32,
    ext_pd_adv_bp: u32,
    ext_pd_def_bp: u32,
    ext_adv_bp: u32,
    ext_def_bp: u32,
    stern_adv_bp: u32,
    stern_def_bp: u32,
    stern_collat_bp: u32,
    esc_start_day: u32,
    esc_per_day: i128,
    esc_cap: i128,
    unc_core_gain: u16,
    unc_open_gain: u16,
    unc_def_rec: u16,
    fr_open: i64,
    fr_flank: i64,
    fr_core: i64,
    fr_honey: i64,
    fr_std: i64,
    att_prob_bp: i128,
    att_known_bp: i128,
    att_spear_bp: i128,
    def_open_bp: i128,
    def_flank_bp: i128,
    def_enc_bp: i128,
    def_doc_bonus: i128,
    hosp_mort_bp: i128,
    vac_breach_bp: i128,
    vac_unseal_bp: i128,
    prog_base_k: i128,
    spd_open: i128,
    spd_flank: i128,
    spd_enc: i128,
    k_min: i128,
    k_max: i128,
    mw_open: i128,
    mw_tight: i128,
    post_att_gain: i128,
    post_def_rec: i128,
    enc_min_delta: i128,
    rout_loss_pct: i64,
    wear_breach: u16,
    wear_std: u16,
    open_civ_bp: i128,
    hold_days_throne: u8,
    hold_days_open_hull: u8,
    hold_days_standard: u8,
    stall_days_limit: u8,
}

impl BoardingDailyParams {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let k_min_i64 = bd_bundle_i64(data, luts, "corridor_combat/k_min_bp", 1_200);
        let k_max_i64 = bd_bundle_i64(data, luts, "corridor_combat/k_max_bp", 10_000).max(k_min_i64);
        Self {
            empty_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/empty_corridor/advance_rate_bp",
                22_000,
            ) as u32,
            empty_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/empty_corridor/defender_combat_mult_bp",
                5_500,
            ) as u32,
            empty_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/empty_corridor/civilian_collateral_bp",
                0,
            ) as u32,
            open_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/open_mega_bay/advance_rate_bp",
                17_000,
            ) as u32,
            open_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/open_mega_bay/defender_combat_mult_bp",
                7_500,
            ) as u32,
            open_prom_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/open_mega_bay/promenade_collateral_bp",
                3_400,
            ) as u32,
            open_civ_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/open_mega_bay/civilian_collateral_bp",
                600,
            ) as u32,
            honey_barracks_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/barracks_advance_rate_bp",
                3_000,
            ) as u32,
            honey_barracks_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/barracks_defender_mult_bp",
                21_500,
            ) as u32,
            honey_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/advance_rate_bp",
                4_500,
            ) as u32,
            honey_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/defender_combat_mult_bp",
                16_500,
            ) as u32,
            honey_hab_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/habitat_collateral_bp",
                350,
            ) as u32,
            honey_civ_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/honeycomb_cell_deck/civilian_collateral_bp",
                150,
            ) as u32,
            citadel_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/armored_citadel_vault/advance_rate_bp",
                5_500,
            ) as u32,
            citadel_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/armored_citadel_vault/defender_combat_mult_bp",
                15_000,
            ) as u32,
            citadel_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/armored_citadel_vault/civilian_collateral_bp",
                0,
            ) as u32,
            ext_pd_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/exterior_aperture_bay/pd_advance_rate_bp",
                8_500,
            ) as u32,
            ext_pd_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/exterior_aperture_bay/pd_defender_mult_bp",
                11_500,
            ) as u32,
            ext_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/exterior_aperture_bay/advance_rate_bp",
                10_000,
            ) as u32,
            ext_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/exterior_aperture_bay/defender_combat_mult_bp",
                10_000,
            ) as u32,
            stern_adv_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/stern_nozzle_bay/advance_rate_bp",
                10_000,
            ) as u32,
            stern_def_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/stern_nozzle_bay/defender_combat_mult_bp",
                10_000,
            ) as u32,
            stern_collat_bp: bd_bundle_i64(
                data,
                luts,
                "compartment_topology/shell_profiles/stern_nozzle_bay/civilian_collateral_bp",
                0,
            ) as u32,
            esc_start_day: bd_bundle_i64(data, luts, "corridor_combat/escalation_start_day", 15)
                .max(0) as u32,
            esc_per_day: bd_bundle_i64(data, luts, "corridor_combat/escalation_per_day_bp", 800)
                as i128,
            esc_cap: bd_bundle_i64(data, luts, "corridor_combat/escalation_cap_bp", 15_000) as i128,
            unc_core_gain: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/uncontested_enclosed_core_gain_bp",
                5_500,
            ) as u16,
            unc_open_gain: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/uncontested_open_gain_bp",
                10_000,
            ) as u16,
            unc_def_rec: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/uncontested_def_recover_bp",
                5_000,
            ) as u16,
            fr_open: bd_bundle_i64(data, luts, "corridor_combat/frontage_open_mega_bay", 24),
            fr_flank: bd_bundle_i64(data, luts, "corridor_combat/frontage_atrium_flanked", 16),
            fr_core: bd_bundle_i64(data, luts, "corridor_combat/frontage_core_citadel", 5),
            fr_honey: bd_bundle_i64(data, luts, "corridor_combat/frontage_honeycomb", 6),
            fr_std: bd_bundle_i64(data, luts, "corridor_combat/frontage_standard", 8),
            att_prob_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/probing_unknown_att_mult_bp",
                8_500,
            ) as i128,
            att_known_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/known_cell_att_mult_bp",
                11_500,
            ) as i128,
            att_spear_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/spearhead_att_mult_bp",
                10_500,
            ) as i128,
            def_open_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/open_mega_bay_def_mult_bp",
                7_200,
            ) as i128,
            def_flank_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/flanked_atrium_def_mult_bp",
                6_500,
            ) as i128,
            def_enc_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/encircled_def_mult_bp",
                5_500,
            ) as i128,
            def_doc_bonus: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/doctrine_def_bonus_bp",
                1_000,
            ) as i128,
            hosp_mort_bp: bd_bundle_i64(
                data,
                luts,
                "shuttle_and_pd/hospital_mortality_mult_bp",
                6_000,
            ) as i128,
            vac_breach_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/vacuum_breacher_loss_bp",
                150,
            ) as i128,
            vac_unseal_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/vacuum_unsealed_loss_bp",
                300,
            ) as i128,
            prog_base_k: bd_bundle_i64(data, luts, "corridor_combat/progress_base_k", 2_800)
                as i128,
            spd_open: bd_bundle_i64(data, luts, "corridor_combat/open_bay_speed_bp", 19_000)
                as i128,
            spd_flank: bd_bundle_i64(data, luts, "corridor_combat/flanked_atrium_speed_bp", 17_500)
                as i128,
            spd_enc: bd_bundle_i64(data, luts, "corridor_combat/encircled_speed_bp", 15_000)
                as i128,
            k_min: k_min_i64 as i128,
            k_max: k_max_i64 as i128,
            mw_open: bd_bundle_i64(data, luts, "corridor_combat/manpower_weight_open", 26) as i128,
            mw_tight: bd_bundle_i64(data, luts, "corridor_combat/manpower_weight_tight", 12)
                as i128,
            post_att_gain: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/post_combat_att_clear_gain_bp",
                5_500,
            ) as i128,
            post_def_rec: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/post_combat_def_clear_recover_bp",
                3_500,
            ) as i128,
            enc_min_delta: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/encircled_min_delta_bp",
                4_500,
            ) as i128,
            rout_loss_pct: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/open_mega_bay_rout_loss_pct",
                20,
            ),
            wear_breach: bd_bundle_i64(data, luts, "corridor_combat/breacher_fort_wear_bp", 2_400)
                as u16,
            wear_std: bd_bundle_i64(data, luts, "corridor_combat/standard_fort_wear_bp", 1_200)
                as u16,
            open_civ_bp: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/open_bay_collateral_civ_bp",
                140,
            ) as i128,
            hold_days_throne: bd_bundle_i64(data, luts, "corridor_combat/hold_days_throne", 1)
                .max(1) as u8,
            hold_days_open_hull: bd_bundle_i64(
                data,
                luts,
                "corridor_combat/hold_days_open_hull",
                2,
            )
            .max(1) as u8,
            hold_days_standard: bd_bundle_i64(data, luts, "corridor_combat/hold_days_standard", 3)
                .max(1) as u8,
            stall_days_limit: bd_bundle_i64(data, luts, "corridor_combat/stall_days_limit", 15)
                .max(1) as u8,
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<BoardingDailyParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }
}

// ============================= 1. Persistent Campaign State =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingSide {
    #[default]
    Attack,
    Defend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingPhase {
    Approaching,
    #[default]
    Established,
    Extracting,
    Closed,
}

impl BoardingPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approaching => "approaching",
            Self::Established => "established",
            Self::Extracting => "extracting",
            Self::Closed => "closed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SabotageTarget {
    #[default]
    EngineRoom,
    EnergyPool,
    OrdnanceMagazine,
    CitadelBridge,
    /// Living Void Bio-Swarm organ excision (`SwarmBioPlasmaHeart` / `SwarmImmuneNode`) or Silicant `RelicVault` heist.
    VisceralSample,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "plan", rename_all = "snake_case")]
pub enum BoardingMissionPlan {
    #[default]
    CaptureHull,
    SabotageSpecial {
        #[serde(default)]
        target: SabotageTarget,
    },
    DestroyShip,
    DelayPinning,
}

impl BoardingMissionPlan {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CaptureHull => "capture_hull",
            Self::SabotageSpecial {
                target: SabotageTarget::EngineRoom,
            } => "sabotage_engine",
            Self::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            } => "sabotage_energy",
            Self::SabotageSpecial {
                target: SabotageTarget::OrdnanceMagazine,
            } => "sabotage_magazine",
            Self::SabotageSpecial {
                target: SabotageTarget::CitadelBridge,
            } => "sabotage_bridge",
            Self::SabotageSpecial {
                target: SabotageTarget::VisceralSample,
            } => "sabotage_sample",
            Self::DestroyShip => "destroy_ship",
            Self::DelayPinning => "delay_pinning",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::CaptureHull => "夺舰强占",
            Self::SabotageSpecial {
                target: SabotageTarget::EngineRoom,
            } => "特种破袭·断动力",
            Self::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            } => "特种破袭·断电网",
            Self::SabotageSpecial {
                target: SabotageTarget::OrdnanceMagazine,
            } => "特种破袭·炸弹药库",
            Self::SabotageSpecial {
                target: SabotageTarget::CitadelBridge,
            } => "特种破袭·瘫舰桥",
            Self::SabotageSpecial {
                target: SabotageTarget::VisceralSample,
            } => "特种采样·活体器官/圣柜",
            Self::DestroyShip => "装药毁舰/深核斩首",
            Self::DelayPinning => "牵制锁船",
        }
    }
}

/// Authoritative boarding permission decision returned by `boarding_policy()` (`06_final_design.md §3.1`, closes Codex M1!).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardingPolicyDecision {
    pub style: HullArchitectureStyle,
    pub allowed_plans: Vec<BoardingMissionPlan>,
    pub can_capture_hull: bool,
}

/// SINGLE authoritative boarding permission & allowed-mission gate shared by commands, AI, and `SeatView`!
pub fn boarding_policy(
    world: &WorldV2,
    attacker_polity: &str,
    target_ship_id: &str,
    requested_plan: Option<BoardingMissionPlan>,
) -> Result<BoardingPolicyDecision, CoreError> {
    let Some(target) = world.assets.ships.get(target_ship_id) else {
        return Err(CoreError::InvalidAction(format!(
            "找不到目标舰船: {target_ship_id}"
        )));
    };
    let Some(defender_polity) = ship_affiliated_polity(world, target_ship_id) else {
        return Err(CoreError::InvalidAction("目标船只无主权归属".into()));
    };
    let att_caps = faction_combat_capabilities(attacker_polity);
    let def_caps = faction_combat_capabilities(&defender_polity);
    if !att_caps.can_board || !def_caps.can_be_boarded {
        return Err(CoreError::InvalidAction(
            "当前阵营或目标舰体不可执行接舷跳帮".into(),
        ));
    }

    let style = world
        .assets
        .ship_deck_states
        .get(target_ship_id)
        .and_then(|rt| rt.layout.alien.as_ref())
        .map(|a| a.style)
        .unwrap_or_else(|| HullArchitectureStyle::from_polity_id_with_data(world.data(), &defender_polity));

    let allowed_plans = match style {
        HullArchitectureStyle::VoidOrganism => {
            if !matches!(target.specs.hull_class, HullClass::Cruiser | HullClass::Battleship) {
                return Err(CoreError::InvalidAction(
                    "小型虫舰（护卫级撕裂战虫）无可供渗透的体腔器官，仅中型酸蚀巨虫与大型母巢巨兽允许特种跳帮"
                        .into(),
                ));
            }
            if crate::v2::wild_factions::is_non_civilized_polity(attacker_polity) {
                return Err(CoreError::InvalidAction(
                    "野生阵营不会对噬星虫潮生物巨兽执行活体跳帮采样".into(),
                ));
            }
            vec![
                BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::VisceralSample,
                },
                BoardingMissionPlan::DestroyShip,
            ]
        }
        HullArchitectureStyle::InversewakeRift => vec![
            BoardingMissionPlan::DestroyShip,
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EngineRoom,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::CitadelBridge,
            },
            BoardingMissionPlan::DelayPinning,
        ],
        HullArchitectureStyle::SilicantForge => vec![
            BoardingMissionPlan::CaptureHull,
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::VisceralSample,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EngineRoom,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::CitadelBridge,
            },
            BoardingMissionPlan::DestroyShip,
            BoardingMissionPlan::DelayPinning,
        ],
        HullArchitectureStyle::IronfangScrap
        | HullArchitectureStyle::StarweaveCrystal
        | HullArchitectureStyle::ImperialModular => vec![
            BoardingMissionPlan::CaptureHull,
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EngineRoom,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::OrdnanceMagazine,
            },
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::CitadelBridge,
            },
            BoardingMissionPlan::DestroyShip,
            BoardingMissionPlan::DelayPinning,
        ],
    };

    let can_capture_hull = style.can_capture_hull_with_data(world.data()) && def_caps.can_capture_hull;
    if let Some(plan) = requested_plan {
        if !allowed_plans.contains(&plan) {
            return Err(CoreError::InvalidAction(format!(
                "目标「{}」不支持「{}」跳帮任务计划",
                style.label_zh(),
                plan.label_zh()
            )));
        }
    }

    Ok(BoardingPolicyDecision {
        style,
        allowed_plans,
        can_capture_hull,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingExtOffense {
    #[default]
    ForceBreach,
    SuppressAndDock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingIntOffense {
    #[default]
    SpearheadCore,
    MethodicalClear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingExtDefense {
    #[default]
    PointDefenseScreen,
    EscortIntercept,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BoardingIntDefense {
    #[default]
    BulkheadHold,
    CounterSortie,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardingEmergencyAction {
    VentFrontline,
    SealCore,
    ScuttleCharge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardingDoctrineSet {
    #[serde(default)]
    pub ext_offense: BoardingExtOffense,
    #[serde(default)]
    pub int_offense: BoardingIntOffense,
    #[serde(default)]
    pub ext_defense: BoardingExtDefense,
    #[serde(default)]
    pub int_defense: BoardingIntDefense,
}

impl Default for BoardingDoctrineSet {
    fn default() -> Self {
        Self {
            ext_offense: BoardingExtOffense::ForceBreach,
            int_offense: BoardingIntOffense::SpearheadCore,
            ext_defense: BoardingExtDefense::PointDefenseScreen,
            int_defense: BoardingIntDefense::BulkheadHold,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardingWaveTransit {
    pub wave_id: String,
    pub side: BoardingSide,
    pub sender_polity: PolityId,
    pub source_fleet_id: FleetId,
    #[serde(default)]
    pub source_ship_id: Option<ShipId>,
    pub entry_cell: u8,
    #[serde(default)]
    pub entry_face_idx: Option<u8>,
    pub arrival_day: u64,
    /// Shuttle armor protection tier (`1` = generic lifeboat/transport, `2` = dock rack, `3` = armored assault hangar).
    pub armor_tier: u8,
    pub slices: Vec<crate::v2::force_transfer::OwnedGroundSlice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardingSupportRequest {
    pub requester_polity: PolityId,
    pub side: BoardingSide,
    pub desired_heads: i64,
    pub expiry_day: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardingCellStatus {
    DefenderHeld,
    ContestedFrontline,
    AttackerSeized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipBoardingCampaign {
    pub campaign_id: String,
    pub target_ship_id: ShipId,
    pub attacker_polity: PolityId,
    pub attacker_fleet_id: FleetId,
    pub defender_polity: PolityId,
    pub system_id: SystemId,
    pub started_day: u64,
    pub days_elapsed: u32,
    pub initial_attacker_marines: i64,
    pub initial_defender_military: i64,
    pub shuttle_hangar_count: u8,
    pub insertion_speed_mult_bp: u32,
    pub launch_losses_suffered: i64,
    pub attacker_casualties_total: i64,
    pub defender_military_casualties_total: i64,
    pub defender_civilian_casualties_total: i64,
    pub entry_breach_cells: BTreeSet<u8>,
    pub seized_cells: BTreeSet<u8>,
    pub contested_cells: BTreeSet<u8>,
    pub depressurized_cells: BTreeSet<u8>,
    /// Per-cell capture progress in basis points (`0..=10_000`; `10_000` = seized).
    #[serde(with = "crate::v2::types::u8_str_key_map")]
    pub cell_progress_bp: BTreeMap<u8, u16>,
    pub bridge_objective_cells: BTreeSet<u8>,
    pub reactor_objective_cells: BTreeSet<u8>,
    pub keyframe_alert_pending: bool,
    pub recent_corridor_events: Vec<String>,
    // --- [multideck-boarding-v2] Spatial Per-Cell Troops, External Waves, Doctrines & Mission Plan ---
    #[serde(default)]
    pub phase: BoardingPhase,
    #[serde(default)]
    pub mission_plan: BoardingMissionPlan,
    #[serde(default)]
    pub doctrine: BoardingDoctrineSet,
    /// In-flight external reinforcement waves (both Attack & Defend!) awaiting next-day batch PD interception.
    #[serde(default)]
    pub pending_waves: Vec<BoardingWaveTransit>,
    /// Real detached attacker ground slices positioned spatially by `CellId` (`0` drift!).
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub attacker_by_cell: BTreeMap<u8, Vec<crate::v2::force_transfer::OwnedGroundSlice>>,
    /// Real non-human or explicit spatial defender slices positioned by `CellId`.
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub defender_by_cell: BTreeMap<u8, Vec<crate::v2::force_transfer::OwnedGroundSlice>>,
    /// Sealed core / emergency lockdown cells (`SealCore`).
    #[serde(default)]
    pub sealed_cells: BTreeSet<u8>,
    #[serde(default)]
    pub seal_core_days_left: u8,
    #[serde(default)]
    pub vent_cooldown_days_left: u8,
    #[serde(default)]
    pub seal_cooldown_days_left: u8,
    #[serde(default)]
    pub support_requests: Vec<BoardingSupportRequest>,
    /// Consecutive days holding CaptureHull objectives (`3` required).
    #[serde(default)]
    pub hold_objectives_days: u8,
    /// Consecutive days without net cell progress (triggers stall check at `15`).
    #[serde(default)]
    pub stall_days: u8,
    /// Hard non-resetting campaign cap (`Small 15 / Medium 25 / Capital 35 / Titan 50`).
    #[serde(default)]
    pub max_duration_days: u16,
    /// Persistent cross-day batch interception remainders (`0..10_000`, Codex B4 anti-split).
    #[serde(default)]
    pub pd_remainder_att: u32,
    #[serde(default)]
    pub pd_remainder_def: u32,
    /// Sabotage / demolition rigging progress days (`1` for SabotageSpecial, `2` for DestroyShip).
    #[serde(default)]
    pub sabotage_rig_days: u8,
    /// Active defender scuttle countdown (`Some(days_left)`; `0` detonates unless disarmed by seizing CitadelBridge!).
    #[serde(default)]
    pub scuttle_fuse_days: Option<u8>,
    /// Active attacker demolition fuse for `DestroyShip` (`Some(days_left)`).
    #[serde(default)]
    pub demo_fuse_days: Option<u8>,
    /// Days friendly-fire auto-suppression has been active (`<= 10` cap per Codex M1).
    #[serde(default)]
    pub suppression_days_used: u8,
    /// External reinforcement telemetry counters (non-gameable benchmark metrics).
    #[serde(default)]
    pub ext_waves_landed_att: u16,
    #[serde(default)]
    pub ext_waves_landed_def: u16,
    #[serde(default)]
    pub mid_battle_arrival_waves: u16,
    #[serde(default)]
    pub uses_3d_multideck: bool,
    /// Per-cell combat damage remainders (`cell_id` -> unit_kind -> remainder).
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub att_cell_rem: BTreeMap<u8, BTreeMap<String, i64>>,
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub def_cell_rem: BTreeMap<u8, BTreeMap<String, i64>>,
    // --- [alien-bio-ship-v1] Asymmetric Non-Human & Living Bio-Ship Campaign State (100% JSON-safe!) ---
    /// Progressive VoidOrganism exterior breach openness (`10_000 -> 0`; `0` = healed shut).
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub breach_openness_bp: BTreeMap<u8, u16>,
    /// Remaining HP of Ironfang destructible `blocked_edges` (`10_000 -> 0`; `0` moves edge into `breached_blocked_edges`).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub blocked_edge_hp_bp: BTreeMap<(u8, u8), u16>,
    /// Ironfang blocked edges already blasted open during this battle.
    #[serde(default)]
    pub breached_blocked_edges: Vec<(u8, u8)>,
    /// Current VoidOrganism immune escalation (`0..=10_000 bp`).
    #[serde(default)]
    pub immune_escalation_bp: u16,
    /// Current Inversewake 3-phase corridor state (`0..=2`).
    #[serde(default)]
    pub current_rift_phase: u8,
    /// Stable per-slice environmental hazard attrition remainders (`map_as_vec`, preserves remainders across moves!).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub unit_hazard_rem: BTreeMap<(PolityId, GroundUnitKind, bool), u32>,
    /// Stable per-slice environmental hazard attrition remainders for Mod-added custom units (`custom_unit_id.is_some()`).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub custom_unit_hazard_rem: BTreeMap<(PolityId, String, bool), u32>,
    /// Open 128-unit stack-allocated bitset (`UnitBitSet([u64; 2])`) tracking all base & modded unit branches
    /// participating in this shipboard corridor battle.
    #[serde(default)]
    pub active_unit_bits: sc_v2_data::types::UnitBitSet,
}

// ============================= 2. Projected View Types (Zero JS Math) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBoardingEliteBadge {
    pub side: String,
    pub icon_key: String,
    pub label_zh: String,
    pub heads: i64,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCellDefenseBadge {
    pub kind: String,
    pub label_zh: String,
    pub state: String,
    pub hp_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBoardingReinforceOption {
    pub fleet_id: String,
    pub fleet_name: String,
    pub side: String,
    pub available_heads: i64,
    pub shuttle_cap_per_day: i64,
    pub est_pd_loss_pct: u8,
    pub is_ally: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCutawayCell {
    #[serde(default)]
    pub staff_required_persons: i64,
    #[serde(default)]
    pub staff_assigned_persons: i64,
    #[serde(default)]
    pub embark_role_zh: String,
    #[serde(default)]
    pub embark_capacity_persons: i64,
    #[serde(default)]
    pub embark_assigned_persons: i64,
    pub cell_id: u8,
    pub row: u8,
    pub col: u8,
    pub z_layer: i8,
    pub is_deep_core: bool,
    pub is_exterior_perimeter: bool,
    pub coord_label_zh: String,
    pub shell_kind: String,
    pub shell_label_zh: String,
    pub fitout_kind: String,
    pub fitout_label_zh: String,
    pub is_empty_corridor: bool,
    pub is_bridge_objective: bool,
    pub is_reactor_objective: bool,
    pub is_strongpoint: bool,
    pub is_hospital: bool,
    pub is_depressurized: bool,
    pub is_breach_entry: bool,
    pub status: BoardingCellStatus,
    /// Pre-classified visual token for Web UI (`"attacker_seized" | "contested_frontline" | "objective_core" | "defender_strongpoint" | "depressurized_open_bay" | "empty_corridor" | "normal_deck" | "fog_unknown" | "stale_intel"`).
    pub visual_role: String,
    pub progress_bp: u16,
    pub progress_pct: u8,
    pub advance_rate_bp: u32,
    pub defender_combat_mult_bp: u32,
    // --- [multideck-boarding-v2] Fog-of-War, Colored Troop Dots, Elite Icons & Unified Defense Badges ---
    #[serde(default)]
    pub fog_state: String,
    #[serde(default)]
    pub visible_now: bool,
    #[serde(default)]
    pub att_dots: u8,
    #[serde(default)]
    pub def_dots: u8,
    #[serde(default)]
    pub att_color_hex: String,
    #[serde(default)]
    pub def_color_hex: String,
    #[serde(default)]
    pub elite_badges: Vec<ViewBoardingEliteBadge>,
    #[serde(default)]
    pub defenses: Vec<ViewCellDefenseBadge>,
    // --- [alien-bio-ship-architecture] Fog-Safe Alien / Bio-Organism Cell Semantics (strictly None/0/false under FogUnknown!) ---
    #[serde(default)]
    pub art_asset: Option<String>,
    #[serde(default)]
    pub alien_kind: Option<String>,
    #[serde(default)]
    pub alien_kind_label_zh: Option<String>,
    #[serde(default)]
    pub hazard_label_zh: Option<String>,
    #[serde(default)]
    pub hazard_loss_bp: u32,
    #[serde(default)]
    pub breach_openness_pct: Option<u8>,
    #[serde(default)]
    pub has_sample_carrier: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCutawayRegionBar {
    pub region_id: String,
    pub label_zh: String,
    pub integrity_bp: u16,
    pub integrity_pct: u8,
    pub status_badge_zh: String,
    pub mapped_cells: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBoardingCampaign {
    pub campaign_id: String,
    pub target_ship_id: String,
    pub target_ship_name: String,
    pub attacker_polity: String,
    pub attacker_polity_name: String,
    pub attacker_fleet_id: String,
    pub attacker_fleet_name: String,
    pub defender_polity: String,
    pub defender_polity_name: String,
    pub system_id: String,
    pub system_name: String,
    pub started_day: u64,
    pub days_elapsed: u32,
    pub active_attacker_marines: i64,
    pub active_defender_marines: i64,
    pub active_defender_crew: i64,
    pub active_defender_civilians: i64,
    pub shuttle_hangar_count: u8,
    pub insertion_speed_mult_bp: u32,
    pub defender_has_hospital: bool,
    pub attacker_has_hospital: bool,
    pub launch_losses_suffered: i64,
    pub attacker_casualties_total: i64,
    pub defender_military_casualties_total: i64,
    pub defender_civilian_casualties_total: i64,
    pub total_cells: u8,
    pub seized_cell_count: u8,
    pub contested_cell_count: u8,
    pub bridge_captured: bool,
    pub reactor_captured: bool,
    pub chassis_tier: String,
    pub chassis_label_zh: String,
    pub grid_rows: u8,
    pub grid_cols: u8,
    pub has_deep_core: bool,
    pub cells: Vec<ViewCutawayCell>,
    pub edges: Vec<(u8, u8)>,
    pub recent_corridor_events: Vec<String>,
    // --- [multideck-boarding-v2] Phase, Mission Plan, Doctrines, Intel Fog & Reinforcements ---
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub mission_plan: String,
    #[serde(default)]
    pub mission_plan_label_zh: String,
    #[serde(default)]
    pub doctrine: BoardingDoctrineSet,
    #[serde(default)]
    pub intel_coverage_pct: u8,
    #[serde(default)]
    pub uses_3d_multideck: bool,
    #[serde(default)]
    pub hold_objectives_days: u8,
    #[serde(default)]
    pub max_duration_days: u16,
    #[serde(default)]
    pub scuttle_fuse_days: Option<u8>,
    #[serde(default)]
    pub ext_waves_landed_att: u16,
    #[serde(default)]
    pub ext_waves_landed_def: u16,
    #[serde(default)]
    pub pending_waves_count: usize,
    #[serde(default)]
    pub available_reinforcement_fleets: Vec<ViewBoardingReinforceOption>,
    #[serde(default)]
    pub can_vent: bool,
    #[serde(default)]
    pub can_seal_core: bool,
    #[serde(default)]
    pub can_scuttle: bool,
    #[serde(default)]
    pub vent_cooldown_days: u8,
    #[serde(default)]
    pub seal_cooldown_days: u8,
    // --- [alien-bio-ship-architecture] Asymmetric Non-Human & Living Bio-Ship Projection ---
    #[serde(default)]
    pub architecture_style: String,
    #[serde(default)]
    pub style_label_zh: String,
    #[serde(default)]
    pub backdrop_asset: Option<String>,
    #[serde(default)]
    pub deck_layer_labels_zh: Vec<String>,
    #[serde(default)]
    pub allowed_plans: Vec<String>,
    #[serde(default)]
    pub can_capture_hull: bool,
    #[serde(default)]
    pub immune_escalation_pct: u8,
    #[serde(default)]
    pub rift_phase_index: Option<u8>,
    #[serde(default)]
    pub rift_phase_days_left: Option<u8>,
    #[serde(default)]
    pub visible_blocked_edges: Vec<(u8, u8)>,
    #[serde(default)]
    pub visible_rift_fold_edges: Vec<(u8, u8)>,
    #[serde(default)]
    pub sample_carrier_cell: Option<u8>,
    #[serde(default)]
    pub sample_extracted: bool,
    #[serde(default)]
    pub pending_demo_detonation_day: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBoardingTargetOption {
    pub attacker_fleet_id: String,
    pub attacker_fleet_name: String,
    pub target_ship_id: String,
    pub target_ship_name: String,
    pub target_hull_class: HullClass,
    pub target_polity: String,
    pub target_polity_name: String,
    pub system_id: String,
    pub system_name: String,
    pub target_hp_pct: u8,
    pub attacker_marines_available: i64,
    pub shuttle_hangar_count: u8,
    pub breach_reason_zh: String,
    #[serde(default)]
    pub architecture_style: String,
    #[serde(default)]
    pub style_label_zh: String,
    #[serde(default)]
    pub allowed_plans: Vec<String>,
    #[serde(default)]
    pub can_capture_hull: bool,
    #[serde(default)]
    pub default_mission_plan: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSeaTrialChronicleSummary {
    pub hull_serial: String,
    pub block_label: String,
    pub keel_laid_day: u64,
    pub commissioned_day: u64,
    pub age_months: u32,
    pub age_years_label_zh: String,
    pub tech_family_key: Option<String>,
    pub sea_trial_outcome_label: Option<String>,
    pub composite_perf_delta_bp: Option<i64>,
    pub real_cost_delta_bp: Option<i64>,
    pub installed_component_labels: Vec<String>,
    pub active_refit_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEmbarkOption {
    pub planet_id: String,
    pub planet_name: String,
    pub unit_kind: String,
    pub unit_label_zh: String,
    pub available: i64,
    pub heads: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipCutawaySummary {
    #[serde(default)]
    pub staff_required_total: i64,
    #[serde(default)]
    pub staff_assigned_total: i64,
    #[serde(default)]
    pub marine_capacity_total: i64,
    #[serde(default)]
    pub civilian_capacity_total: i64,
    #[serde(default)]
    pub staff_fill_bp: u16,
    #[serde(default)]
    pub staff_half_persons: i64,
    #[serde(default)]
    pub embark_options: Vec<ViewEmbarkOption>,
    pub ship_id: String,
    pub ship_name: String,
    pub chassis_tier: String,
    pub chassis_label_zh: String,
    pub dynamic_class_name: String,
    pub grid_rows: u8,
    pub grid_cols: u8,
    pub has_deep_core: bool,
    pub keel_integrity_bp: u16,
    pub keel_integrity_pct: u8,
    pub structural_max_util_bp: u32,
    pub launch_safe: bool,
    pub limp_home_status_zh: String,
    pub five_regions: Vec<ViewCutawayRegionBar>,
    pub cells: Vec<ViewCutawayCell>,
    pub edges: Vec<(u8, u8)>,
    pub naval_crew_persons: i64,
    pub marine_persons: i64,
    pub civilian_persons: i64,
    pub passenger_persons: i64,
    pub prisoner_persons: i64,
    pub total_persons: i64,
    pub suggested_ransom_price: Milli,
    pub is_captured_foreign_prize: bool,
    pub captured_from_polity: Option<String>,
    pub already_reverse_engineered: bool,
    pub docked_at_friendly_port: bool,
    pub can_reverse_engineer: bool,
    pub can_manage_prisoners: bool,
    pub sea_trial_lineage: ViewSeaTrialChronicleSummary,
}

// ============================= 3. Block-Topology Graph Resolver =============================

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct ResolvedTopologyCell {
    coord: MacroCellCoordDef,
    block_idx: Option<usize>,
    shell: Option<HullShellKind>,
    fitout: Option<FitOutKind>,
    advance_rate_bp: u32,
    defender_combat_mult_bp: u32,
    civilian_collateral_bp: u32,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct ResolvedShipTopology {
    chassis: BlockChassisTier,
    eval: Option<MacroBlockEvaluation>,
    cells: Vec<ResolvedTopologyCell>,
    adj: Vec<Vec<u8>>,
    edges: Vec<(u8, u8)>,
    bridge_cells: BTreeSet<u8>,
    reactor_cells: BTreeSet<u8>,
    pd_cells: u8,
    hangar_cells: u8,
    barracks_cells: u8,
    hospital_cells: u8,
}

/// Resolve an existing ship's `MacroBlockLayout` & `MacroBlockEvaluation`, synthesizing a
/// deterministic canonical layout for legacy hulls whose blueprint had `block_layout == None`.
pub fn resolve_or_synthesize_ship_macro_state(
    world: &WorldV2,
    ship_id: &str,
) -> Option<(MacroBlockLayout, MacroBlockEvaluation)> {
    if let Some(res) = resolve_ship_macro_state(world, ship_id) {
        return Some(res);
    }
    let ship = world.assets.ships.get(ship_id)?;
    let (chassis, preset) = match ship.specs.hull_class {
        HullClass::Battleship => (BlockChassisTier::Capital, "dreadnought"),
        HullClass::Cruiser | HullClass::Destroyer => (BlockChassisTier::Medium, "escort"),
        HullClass::Colony => (BlockChassisTier::Medium, "armed_star_liner"),
        HullClass::Freighter | HullClass::Mining => {
            (BlockChassisTier::Small, "armed_merchantman")
        }
        HullClass::Corvette | HullClass::Survey => (BlockChassisTier::Small, "escort"),
    };
    let mut layout = crate::v2::ship_blocks::synthesize_preset_layout_with_data(world.data(), chassis, preset);
    layout.preferred_hull_class = Some(ship.specs.hull_class);
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        for (&cid, &fo) in overrides {
            for blk in &mut layout.blocks {
                if blk
                    .covered_cells_with_data(world.data(), layout.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
                {
                    blk.fitout = Some(fo);
                }
            }
        }
    }
    let eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(&world.data_arc(), None, &layout);
    Some((layout, eval))
}

/// Zero-Lua layout resolver for daily boarding topology (`DailyLuaCalls == 0`), reusing cached
/// `MacroBlockEvaluation` when available without invoking live Lua macro evaluation on legacy or refitted hulls.
fn resolve_ship_macro_layout_no_lua(
    world: &WorldV2,
    ship_id: &str,
) -> Option<(MacroBlockLayout, Option<MacroBlockEvaluation>)> {
    if let Some(l) = world.assets.ship_block_layouts.get(ship_id) {
        return Some((l.clone(), world.assets.ship_block_evals.get(ship_id).cloned()));
    }
    let ship = world.assets.ships.get(ship_id)?;
    if let Some(bp) = world
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&ship.blueprint_id))
    {
        if let Some(mut layout) = bp.block_layout.clone() {
            let mut had_overrides = false;
            if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
                if !overrides.is_empty() {
                    had_overrides = true;
                    for (&cid, &fo) in overrides {
                        for blk in &mut layout.blocks {
                            if blk
                                .covered_cells_with_data(world.data(), layout.chassis)
                                .is_ok_and(|cov| cov.contains(&cid))
                            {
                                blk.fitout = Some(fo);
                            }
                        }
                    }
                }
            }
            let ev = if had_overrides {
                None
            } else {
                bp.block_eval.clone()
            };
            return Some((layout, ev));
        }
    }
    let (chassis, preset) = match ship.specs.hull_class {
        HullClass::Battleship => (BlockChassisTier::Capital, "dreadnought"),
        HullClass::Cruiser | HullClass::Destroyer => (BlockChassisTier::Medium, "escort"),
        HullClass::Colony => (BlockChassisTier::Medium, "armed_star_liner"),
        HullClass::Freighter | HullClass::Mining => {
            (BlockChassisTier::Small, "armed_merchantman")
        }
        HullClass::Corvette | HullClass::Survey => (BlockChassisTier::Small, "escort"),
    };
    let mut layout =
        crate::v2::ship_blocks::synthesize_preset_layout_with_data(world.data(), chassis, preset);
    layout.preferred_hull_class = Some(ship.specs.hull_class);
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        for (&cid, &fo) in overrides {
            for blk in &mut layout.blocks {
                if blk
                    .covered_cells_with_data(world.data(), layout.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
                {
                    blk.fitout = Some(fo);
                }
            }
        }
    }
    Some((layout, None))
}

fn build_ship_topology(world: &WorldV2, ship_id: &str) -> Option<ResolvedShipTopology> {
    let params = BoardingDailyParams::from_world(world);
    build_ship_topology_with_params(world, &params, ship_id)
}

fn build_ship_topology_with_params(
    world: &WorldV2,
    params: &BoardingDailyParams,
    ship_id: &str,
) -> Option<ResolvedShipTopology> {
    let (layout, eval) = resolve_ship_macro_layout_no_lua(world, ship_id)?;
    let chassis = layout.chassis;
    let catalog = crate::v2::ship_blocks::chassis_cell_catalog_with_data(world.data(), chassis);
    let cell_count = chassis.cell_count_with_data(world.data()) as usize;

    let mut raw_shells: Vec<Option<HullShellKind>> = vec![None; cell_count];
    let mut raw_fitouts: Vec<Option<FitOutKind>> = vec![None; cell_count];
    let mut raw_blk_idx: Vec<Option<usize>> = vec![None; cell_count];

    for (b_idx, blk) in layout.blocks.iter().enumerate() {
        if let Ok(covered) = blk.covered_cells_with_data(world.data(), chassis) {
            let eff_fit = Some(blk.fitout.unwrap_or_else(|| FitOutKind::default_for_shell_with_data(world.data(), blk.shell)));
            for cid in covered {
                let idx = cid as usize;
                if idx < cell_count {
                    raw_shells[idx] = Some(blk.shell);
                    raw_fitouts[idx] = eff_fit;
                    raw_blk_idx[idx] = Some(b_idx);
                }
            }
        }
    }
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        for (&cid, &fo) in overrides {
            let idx = cid as usize;
            if idx < cell_count && raw_shells[idx].is_some() {
                raw_fitouts[idx] = Some(fo);
            }
        }
    }

    let edges = crate::v2::ship_blocks::chassis_structural_edges_with_data(world.data(), chassis);
    let mut adj: Vec<Vec<u8>> = vec![Vec::new(); cell_count];
    for &(u, v) in &edges {
        if (u as usize) < cell_count && (v as usize) < cell_count {
            adj[u as usize].push(v);
            adj[v as usize].push(u);
        }
    }
    for nbrs in &mut adj {
        nbrs.sort_unstable();
        nbrs.dedup();
    }

    let mut bridge_cells = BTreeSet::new();
    let mut reactor_cells = BTreeSet::new();
    let mut pd_cells: u8 = 0;
    let mut hangar_cells: u8 = 0;
    let mut barracks_cells: u8 = 0;
    let mut hospital_cells: u8 = 0;

    let mut cells = Vec::with_capacity(cell_count);
    for coord in catalog {
        let idx = coord.cell_id as usize;
        let shell = raw_shells[idx];
        let fitout = raw_fitouts[idx];

        match fitout {
            Some(FitOutKind::ArmoredCommandBridge) => {
                bridge_cells.insert(coord.cell_id);
            }
            Some(FitOutKind::FusionReactorCore) => {
                reactor_cells.insert(coord.cell_id);
            }
            Some(FitOutKind::PointDefenseArray) => pd_cells = pd_cells.saturating_add(1),
            Some(FitOutKind::AssaultShuttleHangar) => {
                hangar_cells = hangar_cells.saturating_add(1)
            }
            Some(FitOutKind::HeavyMarineBarracks) => {
                barracks_cells = barracks_cells.saturating_add(1)
            }
            Some(FitOutKind::FieldHospitalBioLab) => {
                hospital_cells = hospital_cells.saturating_add(1)
            }
            _ => {}
        }

        // Architectural corridor combat parameters driven by `boarding_and_ground.json` / `baked_combat.lua`:
        let (advance_rate_bp, defender_combat_mult_bp, civilian_collateral_bp) = match shell {
            None => (params.empty_adv_bp, params.empty_def_bp, params.empty_collat_bp),
            Some(HullShellKind::OpenMegaBay) => {
                let collat = if fitout == Some(FitOutKind::StarCommercialPromenade) {
                    params.open_prom_collat_bp
                } else {
                    params.open_civ_collat_bp
                };
                (params.open_adv_bp, params.open_def_bp, collat)
            }
            Some(HullShellKind::HoneycombCellDeck) => {
                if fitout == Some(FitOutKind::HeavyMarineBarracks) {
                    (params.honey_barracks_adv_bp, params.honey_barracks_def_bp, 0)
                } else if fitout == Some(FitOutKind::CivilianHabitatCity) {
                    (params.honey_adv_bp, params.honey_def_bp, params.honey_hab_collat_bp)
                } else {
                    (params.honey_adv_bp, params.honey_def_bp, params.honey_civ_collat_bp)
                }
            }
            Some(HullShellKind::ArmoredCitadelVault) => (
                params.citadel_adv_bp,
                params.citadel_def_bp,
                params.citadel_collat_bp,
            ),
            Some(HullShellKind::ExteriorApertureBay) => {
                if fitout == Some(FitOutKind::PointDefenseArray) {
                    (params.ext_pd_adv_bp, params.ext_pd_def_bp, 0)
                } else {
                    (params.ext_adv_bp, params.ext_def_bp, 0)
                }
            }
            Some(HullShellKind::SternNozzleBay) => (
                params.stern_adv_bp,
                params.stern_def_bp,
                params.stern_collat_bp,
            ),
        };

        cells.push(ResolvedTopologyCell {
            coord,
            block_idx: raw_blk_idx[idx],
            shell,
            fitout,
            advance_rate_bp,
            defender_combat_mult_bp,
            civilian_collateral_bp,
        });
    }

    // Fallback objectives if an experimental layout omitted bridge or reactor fitout
    if bridge_cells.is_empty() && cell_count > 1 {
        bridge_cells.insert(1);
    }
    if reactor_cells.is_empty() && cell_count > 0 {
        let fallback_rc = if chassis.has_deep_core_with_data(world.data()) {
            15
        } else {
            (cell_count as u8).saturating_sub(2)
        };
        reactor_cells.insert(fallback_rc);
    }

    Some(ResolvedShipTopology {
        chassis,
        eval,
        cells,
        adj,
        edges,
        bridge_cells,
        reactor_cells,
        pd_cells,
        hangar_cells,
        barracks_cells,
        hospital_cells,
    })
}

/// Select up to 2 deterministic perimeter entry breach cells (preferring midship flanks,
/// empty skeleton apertures, `OpenMegaBay` hangars/promenades, or `ExteriorApertureBay`).
fn choose_perimeter_breach_entries(
    world: &WorldV2,
    topo: &ResolvedShipTopology,
) -> BTreeSet<u8> {
    let rows = topo.chassis.grid_rows_with_data(world.data());
    let mid_row = rows / 2;

    let mut candidates: Vec<(i32, u8)> = Vec::new();
    for c in &topo.cells {
        if !c.coord.is_exterior_perimeter || c.coord.is_deep_core {
            continue;
        }
        let shell_score: i32 = match c.shell {
            None => bd_world_i64(
                world,
                "compartment_topology/legacy_breach_entry_weights/empty_score",
                900,
            ) as i32,
            Some(HullShellKind::OpenMegaBay) => match c.fitout {
                Some(FitOutKind::AssaultShuttleHangar) => bd_world_i64(
                    world,
                    "compartment_topology/legacy_breach_entry_weights/open_hangar_score",
                    820,
                ) as i32,
                Some(FitOutKind::StarCommercialPromenade) => bd_world_i64(
                    world,
                    "compartment_topology/legacy_breach_entry_weights/open_promenade_score",
                    780,
                ) as i32,
                _ => bd_world_i64(
                    world,
                    "compartment_topology/legacy_breach_entry_weights/open_default_score",
                    740,
                ) as i32,
            },
            Some(HullShellKind::ExteriorApertureBay) => {
                if c.fitout == Some(FitOutKind::ArmoredCommandBridge) {
                    bd_world_i64(
                        world,
                        "compartment_topology/legacy_breach_entry_weights/aperture_bridge_score",
                        260,
                    ) as i32
                } else {
                    bd_world_i64(
                        world,
                        "compartment_topology/legacy_breach_entry_weights/aperture_default_score",
                        580,
                    ) as i32
                }
            }
            Some(HullShellKind::HoneycombCellDeck) => {
                if c.fitout == Some(FitOutKind::HeavyMarineBarracks) {
                    bd_world_i64(
                        world,
                        "compartment_topology/legacy_breach_entry_weights/honeycomb_barracks_score",
                        300,
                    ) as i32
                } else {
                    bd_world_i64(
                        world,
                        "compartment_topology/legacy_breach_entry_weights/honeycomb_default_score",
                        420,
                    ) as i32
                }
            }
            Some(HullShellKind::ArmoredCitadelVault) => bd_world_i64(
                world,
                "compartment_topology/legacy_breach_entry_weights/citadel_score",
                220,
            ) as i32,
            Some(HullShellKind::SternNozzleBay) => bd_world_i64(
                world,
                "compartment_topology/legacy_breach_entry_weights/stern_nozzle_score",
                120,
            ) as i32,
        };
        let flank_base = bd_world_i64(
            world,
            "compartment_topology/legacy_breach_entry_weights/flank_base_bonus",
            160,
        ) as i32;
        let flank_pen = bd_world_i64(
            world,
            "compartment_topology/legacy_breach_entry_weights/flank_row_penalty",
            35,
        ) as i32;
        let center_bonus = bd_world_i64(
            world,
            "compartment_topology/legacy_breach_entry_weights/center_col_bonus",
            40,
        ) as i32;
        let non_obj_val = bd_world_i64(
            world,
            "compartment_topology/legacy_breach_entry_weights/non_objective_bonus",
            250,
        ) as i32;
        let flank_bonus: i32 = if c.coord.col == 0 || c.coord.col == 2 {
            flank_base - ((c.coord.row as i32 - mid_row as i32).abs() * flank_pen)
        } else {
            center_bonus
        };
        let non_obj_bonus: i32 = if !topo.bridge_cells.contains(&c.coord.cell_id)
            && !topo.reactor_cells.contains(&c.coord.cell_id)
        {
            non_obj_val
        } else {
            0
        };
        candidates.push((shell_score + flank_bonus + non_obj_bonus, c.coord.cell_id));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut picked = BTreeSet::new();
    // Prefer 1 port + 1 starboard flank breach when available, else top 2 candidates
    if let Some(&(_, port_id)) = candidates
        .iter()
        .find(|&&(_, cid)| topo.cells[cid as usize].coord.col == 0)
    {
        picked.insert(port_id);
    }
    if let Some(&(_, stbd_id)) = candidates
        .iter()
        .find(|&&(_, cid)| topo.cells[cid as usize].coord.col == 2)
    {
        picked.insert(stbd_id);
    }
    for &(_, cid) in &candidates {
        if picked.len() >= 2 {
            break;
        }
        picked.insert(cid);
    }
    if picked.is_empty() && !topo.cells.is_empty() {
        picked.insert(0);
    }
    picked
}

/// Expand `OpenMegaBay` whole-bay depressurization whenever an `OpenMegaBay` cell is breached/contested.
fn mark_open_megabay_depressurization(
    topo: &ResolvedShipTopology,
    cell_id: u8,
    depressurized: &mut BTreeSet<u8>,
) -> bool {
    let Some(cell) = topo.cells.get(cell_id as usize) else {
        return false;
    };
    if cell.shell != Some(HullShellKind::OpenMegaBay) {
        return false;
    }
    let newly = depressurized.insert(cell_id);
    if let Some(b_idx) = cell.block_idx {
        for other in &topo.cells {
            if other.block_idx == Some(b_idx) {
                depressurized.insert(other.coord.cell_id);
            }
        }
    }
    newly
}

fn recompute_contested_frontline_graph(
    graph: &BoardingGraph,
    campaign: &mut ShipBoardingCampaign,
) {
    let mut next_contested = BTreeSet::new();
    for (&cid, slices) in &campaign.attacker_by_cell {
        let att_h: i64 = slices.iter().map(|s| s.heads.max(0)).sum();
        let def_h: i64 = campaign
            .defender_by_cell
            .get(&cid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        if att_h > 0 && (!campaign.seized_cells.contains(&cid) || def_h > 0) {
            next_contested.insert(cid);
        }
    }
    for &entry in &campaign.entry_breach_cells {
        if !campaign.seized_cells.contains(&entry) {
            next_contested.insert(entry);
        }
    }
    if next_contested.is_empty() {
        for &s_cid in &campaign.seized_cells {
            let mut m = graph.active_neighbors(
                s_cid,
                campaign.current_rift_phase,
                &campaign.breached_blocked_edges,
                false,
            ) & graph.valid_cells_mask;
            while m != 0 {
                let nb = m.trailing_zeros() as u8;
                m &= m - 1;
                if !campaign.seized_cells.contains(&nb) {
                    next_contested.insert(nb);
                }
            }
        }
    }
    campaign.contested_cells = next_contested;
}

/// Build a pure-integer `BoardingGraph` adapter for legacy `MacroBlockLayout` ships without `ship_deck_states`.
fn build_boarding_graph_from_legacy_topology(
    data: &sc_v2_data::types::CompiledV2Data,
    topo: &ResolvedShipTopology,
) -> BoardingGraph {
    let cell_count = topo.cells.len().min(64) as u8;
    let mut valid_cells_mask = 0u64;
    let mut enclosed_core_mask = 0u64;
    let mut cell_deck_z = vec![0i8; cell_count as usize];
    let mut face_list: Vec<FaceId> = Vec::new();
    let mut face_to_idx: BTreeMap<FaceId, u8> = BTreeMap::new();
    let mut cell_faces: Vec<Vec<u8>> = vec![Vec::new(); cell_count as usize];

    let mut citadel_mask = 0u64;
    let mut engine_mask = 0u64;
    let mut energy_pool_mask = 0u64;
    let mut magazine_mask = 0u64;
    let mut service_trunk_mask = 0u64;
    let mut barracks_mask = 0u64;
    let mut hospital_mask = 0u64;
    let mut hangar_mask = 0u64;
    let mut honeycomb_mask = 0u64;
    let mut open_bay_mask = 0u64;
    let mut civilian_accessible_mask = 0u64;
    let mut space_bay_mask = 0u64;
    let mut ventable_mask = 0u64;
    let mut cell_compartments: Vec<Option<FixedCompartment>> = vec![None; cell_count as usize];

    let rows = topo.chassis.grid_rows_with_data(data);
    for c in &topo.cells {
        let cid = c.coord.cell_id;
        let bit = BoardingGraph::cell_bit(cid);
        valid_cells_mask |= bit;
        if (cid as usize) < cell_deck_z.len() {
            cell_deck_z[cid as usize] = c.coord.z_layer;
        }
        if c.coord.is_deep_core {
            enclosed_core_mask |= bit;
        } else if c.coord.is_exterior_perimeter {
            let dir = if c.coord.col == 0 {
                Dir6::Port
            } else if c.coord.col >= 2 {
                Dir6::Starboard
            } else if c.coord.row == 0 {
                Dir6::Fore
            } else if c.coord.row + 1 >= rows {
                Dir6::Aft
            } else {
                Dir6::Dorsal
            };
            let f = FaceId { cell: cid, dir };
            if face_list.len() < 128 && !face_to_idx.contains_key(&f) {
                let fi = face_list.len() as u8;
                face_list.push(f);
                face_to_idx.insert(f, fi);
                cell_faces[cid as usize].push(fi);
            }
        }

        if topo.bridge_cells.contains(&cid) {
            citadel_mask |= bit;
        }
        if topo.reactor_cells.contains(&cid) {
            energy_pool_mask |= bit;
        }
        if c.shell == Some(HullShellKind::SternNozzleBay)
            || c.fitout == Some(FitOutKind::MagneticTorchEngine)
        {
            engine_mask |= bit;
        }
        if c.fitout == Some(FitOutKind::HeavyTurretOrSpinalMount) {
            magazine_mask |= bit;
        }
        if c.fitout == Some(FitOutKind::HeavyMarineBarracks) {
            barracks_mask |= bit;
        }
        if c.fitout == Some(FitOutKind::FieldHospitalBioLab) {
            hospital_mask |= bit;
        }
        if c.fitout == Some(FitOutKind::AssaultShuttleHangar) {
            hangar_mask |= bit;
        }
        if c.shell == Some(HullShellKind::HoneycombCellDeck) {
            honeycomb_mask |= bit;
            space_bay_mask |= bit;
            if !c.coord.is_deep_core {
                ventable_mask |= bit;
            }
        }
        if c.shell == Some(HullShellKind::OpenMegaBay) {
            open_bay_mask |= bit;
            space_bay_mask |= bit;
            if !c.coord.is_deep_core {
                ventable_mask |= bit;
            }
        }
        if matches!(
            c.fitout,
            Some(
                FitOutKind::StarCommercialPromenade
                    | FitOutKind::CivilianHabitatCity
                    | FitOutKind::BulkCargoRacks
            )
        ) {
            civilian_accessible_mask |= bit;
        }

        let comp = if topo.bridge_cells.contains(&cid) {
            Some(FixedCompartment::CitadelBridge)
        } else if topo.reactor_cells.contains(&cid) {
            Some(FixedCompartment::EnergyPool)
        } else if c.shell == Some(HullShellKind::SternNozzleBay)
            || c.fitout == Some(FitOutKind::MagneticTorchEngine)
        {
            Some(FixedCompartment::EngineRoom {
                is_auxiliary_backup: false,
            })
        } else if c.shell == Some(HullShellKind::HoneycombCellDeck) {
            Some(FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: c.fitout,
                spin_grav_ring: false,
            })
        } else if c.shell == Some(HullShellKind::OpenMegaBay) {
            Some(FixedCompartment::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: c.fitout,
                spin_grav_ring: false,
            })
        } else if c.fitout == Some(FitOutKind::HeavyTurretOrSpinalMount) {
            Some(FixedCompartment::OrdnanceMagazine)
        } else {
            None
        };
        if (cid as usize) < cell_compartments.len() {
            cell_compartments[cid as usize] = comp;
        }
    }

    let mut adj_same_deck = [0u64; 64];
    let mut adj_service_shaft = [0u64; 64];
    let adj_bulkhead_vertical = [0u64; 64];
    for &(u, v) in &topo.edges {
        let bu = BoardingGraph::cell_bit(u);
        let bv = BoardingGraph::cell_bit(v);
        if bu == 0 || bv == 0 {
            continue;
        }
        let zu = cell_deck_z.get(u as usize).copied().unwrap_or(0);
        let zv = cell_deck_z.get(v as usize).copied().unwrap_or(0);
        if zu == zv {
            adj_same_deck[u as usize] |= bv;
            adj_same_deck[v as usize] |= bu;
        } else {
            adj_service_shaft[u as usize] |= bv;
            adj_service_shaft[v as usize] |= bu;
            service_trunk_mask |= bu | bv;
        }
    }

    BoardingGraph {
        chassis: topo.chassis,
        legacy_topology_v1: true,
        architecture_style: HullArchitectureStyle::ImperialModular,
        cell_count,
        valid_cells_mask,
        enclosed_core_mask,
        boarding_entry_mask: valid_cells_mask & !enclosed_core_mask,
        face_list,
        face_to_idx,
        cell_faces,
        cell_deck_z,
        adj_same_deck,
        adj_service_shaft,
        adj_bulkhead_vertical,
        adj_alien_base: [0u64; 64],
        blocked_edges: Vec::new(),
        phase_edges: Vec::new(),
        phase_offset: 0,
        citadel_mask,
        engine_mask,
        energy_pool_mask,
        magazine_mask,
        service_trunk_mask,
        barracks_mask,
        hospital_mask,
        hangar_mask,
        honeycomb_mask,
        open_bay_mask,
        civilian_accessible_mask,
        space_bay_mask,
        ventable_mask,
        warboss_throne_mask: 0,
        slag_boiler_mask: 0,
        resonance_prism_mask: 0,
        sail_heart_mask: 0,
        induction_furnace_mask: 0,
        relic_vault_mask: 0,
        swarm_chitin_mask: 0,
        swarm_artery_mask: 0,
        swarm_immune_mask: 0,
        swarm_heart_mask: 0,
        swarm_nucleus_mask: 0,
        cell_compartments,
        alien_cells: Vec::new(),
    }
}

/// Resolve authoritative 3D `BoardingGraph` for any ship (3D `ShipDeckRuntimeState` preferred,
/// deterministic `LegacyTopologyV1` adapter fallback for legacy hulls).
pub fn resolve_ship_boarding_graph(world: &WorldV2, ship_id: &str) -> Option<BoardingGraph> {
    if let Some(rt) = world.assets.ship_deck_states.get(ship_id) {
        return Some(crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(world.data(), &rt.layout));
    }
    build_ship_topology(world, ship_id)
        .map(|t| build_boarding_graph_from_legacy_topology(world.data(), &t))
}

fn mask_from_cell_set(cells: &BTreeSet<u8>) -> u64 {
    let mut m = 0u64;
    for &c in cells {
        m |= BoardingGraph::cell_bit(c);
    }
    m
}

fn camp_total_attacker_interior_heads(camp: &ShipBoardingCampaign) -> i64 {
    camp.attacker_by_cell
        .values()
        .flat_map(|v| v.iter())
        .map(|s| s.heads.max(0))
        .sum()
}

fn camp_total_defender_interior_heads(camp: &ShipBoardingCampaign) -> i64 {
    camp.defender_by_cell
        .values()
        .flat_map(|v| v.iter())
        .map(|s| s.heads.max(0))
        .sum()
}

fn camp_pending_side_heads(camp: &ShipBoardingCampaign, side: BoardingSide) -> i64 {
    camp.pending_waves
        .iter()
        .filter(|w| w.side == side)
        .flat_map(|w| w.slices.iter())
        .map(|s| s.heads.max(0))
        .sum()
}

fn chassis_max_duration_days_for_world(world: &WorldV2, chassis: BlockChassisTier) -> u16 {
    let (field, fb) = match chassis {
        BlockChassisTier::Small => ("small_max_days", 15),
        BlockChassisTier::Medium => ("medium_max_days", 25),
        BlockChassisTier::Capital => ("capital_max_days", 35),
        BlockChassisTier::Titan => ("titan_max_days", 50),
    };
    bd_world_i64(world, &format!("compartment_topology/chassis_limits/{field}"), fb).max(1) as u16
}

fn chassis_min_pin_heads_for_world(world: &WorldV2, chassis: BlockChassisTier) -> i64 {
    let (field, fb) = match chassis {
        BlockChassisTier::Small => ("small_min_pin_heads", 200),
        BlockChassisTier::Medium => ("medium_min_pin_heads", 600),
        BlockChassisTier::Capital => ("capital_min_pin_heads", 2_000),
        BlockChassisTier::Titan => ("titan_min_pin_heads", 5_000),
    };
    bd_world_i64(world, &format!("compartment_topology/chassis_limits/{field}"), fb)
}

/// Build non-human wild boarding wave slices (`is_non_human = true`, zero human cohort touch!)
/// directly from `wild_factions::wild_boarding_wave_units`, optionally scaled to `target_heads`.
fn wild_boarding_wave_slices_from_ships(
    world: &WorldV2,
    kind: WildFactionKind,
    ship_ids: &[ShipId],
    max_heads: Option<i64>,
) -> Vec<OwnedGroundSlice> {
    let mut raw_units: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for sid in ship_ids {
        let hc = world
            .assets
            .ships
            .get(sid)
            .map(|s| s.specs.hull_class)
            .unwrap_or(HullClass::Cruiser);
        for (uk, h) in crate::v2::wild_factions::wild_boarding_wave_units_with_data(world.data(), kind, hc) {
            if h > 0 {
                *raw_units.entry(uk).or_insert(0) += h;
            }
        }
    }
    let raw_sum: i64 = raw_units.values().copied().sum();
    if raw_sum <= 0 {
        return Vec::new();
    }
    let cap = max_heads.unwrap_or(18_000).clamp(1, 18_000);
    let pid = kind.polity_id().to_string();
    let origin = format!("wild_enclave_{pid}");
    let mut slices = Vec::new();
    if raw_sum <= cap {
        for (uk, h) in raw_units {
            slices.push(OwnedGroundSlice {
                owner_polity: pid.clone(),
                origin_planet: origin.clone(),
                unit_kind: uk,
                custom_unit_id: None,
                heads: h,
                is_non_human: true,
                carrying_sample: false,
            });
        }
    } else {
        let mut assigned = 0i64;
        let entries: Vec<(GroundUnitKind, i64)> = raw_units.into_iter().collect();
        for (idx, (uk, h)) in entries.iter().enumerate() {
            let scaled = if idx + 1 == entries.len() {
                (cap - assigned).max(0)
            } else {
                (((cap as i128) * (*h as i128)) / (raw_sum as i128)) as i64
            };
            assigned += scaled;
            if scaled > 0 {
                slices.push(OwnedGroundSlice {
                    owner_polity: pid.clone(),
                    origin_planet: origin.clone(),
                    unit_kind: *uk,
                    custom_unit_id: None,
                    heads: scaled,
                    is_non_human: true,
                    carrying_sample: false,
                });
            }
        }
    }
    force_transfer::normalize_owned_slices(&mut slices);
    slices
}

/// Strict Codex M2 formal war ally check:
/// - `actor == partner` -> true (must be at war with `enemy` if attacking)
/// - `actor != partner` -> MUST be at war with `enemy`, MUST NOT be at war with `partner`,
///   AND MUST share vassalage/overlordship, co-belligerent TradePact+War, or respond to partner's support request.
/// (`TradePact` alone without active war against `enemy` ALWAYS returns false!)
fn is_formal_war_ally_for_boarding(
    world: &WorldV2,
    actor: &str,
    partner: &str,
    enemy: &str,
    camp: &ShipBoardingCampaign,
    side: BoardingSide,
) -> bool {
    if actor == partner {
        return match side {
            BoardingSide::Attack => polities_at_war(world, actor, enemy),
            BoardingSide::Defend => true,
        };
    }
    if actor == enemy || actor == VOID_SWARM_POLITY_ID {
        return false;
    }
    // NEVER allow a polity hostile to the campaign's primary side!
    if polities_at_war(world, actor, partner) {
        return false;
    }
    // MUST actually be co-belligerent at war with the opposing side (TradePact alone is NEVER military auth!)
    if !polities_at_war(world, actor, enemy) {
        return false;
    }
    let is_vassal_pair = world
        .ledger
        .vassals
        .get(actor)
        .is_some_and(|v| v.overlord == partner)
        || world
            .ledger
            .vassals
            .get(partner)
            .is_some_and(|v| v.overlord == actor);
    let has_pact_tie = world
        .polities
        .get(actor)
        .and_then(|p| p.diplomacy.get(partner))
        .is_some_and(|d| matches!(d, DiplomaticState::TradePact))
        || world
            .polities
            .get(partner)
            .and_then(|p| p.diplomacy.get(actor))
            .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
    let has_open_distress = camp
        .support_requests
        .iter()
        .any(|r| r.side == side && r.requester_polity == partner && r.expiry_day >= world.clock.day);
    is_vassal_pair || has_pact_tie || has_open_distress
}

fn can_polity_join_boarding_side(
    world: &WorldV2,
    actor_polity: &str,
    camp: &ShipBoardingCampaign,
    side: BoardingSide,
) -> bool {
    match side {
        BoardingSide::Attack => is_formal_war_ally_for_boarding(
            world,
            actor_polity,
            &camp.attacker_polity,
            &camp.defender_polity,
            camp,
            BoardingSide::Attack,
        ),
        BoardingSide::Defend => is_formal_war_ally_for_boarding(
            world,
            actor_polity,
            &camp.defender_polity,
            &camp.attacker_polity,
            camp,
            BoardingSide::Defend,
        ),
    }
}

/// Count `(intact_assault_hangars, intact_external_dock_racks)` for one ship.
fn ship_hangar_and_dock_counts(world: &WorldV2, ship_id: &str) -> (i64, i64) {
    if let Some(rt) = world.assets.ship_deck_states.get(ship_id) {
        let graph = crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(world.data(), &rt.layout);
        let mut intact_hangars = 0i64;
        let mut hm = graph.hangar_mask;
        while hm != 0 {
            let cid = hm.trailing_zeros() as usize;
            hm &= hm - 1;
            let hp = rt.cell_hp_bp.get(cid).copied().unwrap_or(10_000);
            if hp >= 2_500 {
                intact_hangars += 1;
            }
        }
        let dock_racks =
            count_intact_external_mounts_with_luts(world.luts(), rt, ExternalMountKind::ExternalCraftDockRack) as i64;
        return (intact_hangars, dock_racks);
    }
    let legacy_hangars = build_ship_topology(world, ship_id)
        .map(|t| t.hangar_cells as i64)
        .unwrap_or(0);
    (legacy_hangars, 0)
}

/// Per-ship daily launch cap driven by `boarding_and_ground.json` (`shuttle_and_pd`).
pub fn ship_daily_boarding_launch_cap(world: &WorldV2, ship_id: &str) -> i64 {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return 0;
    };
    if ship.hp_milli <= 0 {
        return 0;
    }
    let (hangars, dock_racks) = ship_hangar_and_dock_counts(world, ship_id);
    let h_cap = bd_world_i64(world, "shuttle_and_pd/hangar_cap_heads", 2_500);
    let d_cap = bd_world_i64(world, "shuttle_and_pd/dock_rack_cap_heads", 1_200);
    let p_cap = bd_world_i64(world, "shuttle_and_pd/improvised_pod_cap_heads", 400);
    h_cap * hangars + d_cap * dock_racks + p_cap
}

fn ship_shuttle_armor_tier(world: &WorldV2, ship_ids: &[ShipId]) -> u8 {
    let mut best = 1u8;
    for sid in ship_ids {
        let (hangars, dock_racks) = ship_hangar_and_dock_counts(world, sid);
        if hangars > 0 {
            best = best.max(3);
        } else if dock_racks > 0 {
            best = best.max(2);
        }
    }
    best
}

fn ship_outer_pd_rating(world: &WorldV2, ship_id: &str) -> i64 {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return 0;
    };
    if ship.hp_milli <= 0 {
        return 0;
    }
    if let Some(rt) = world.assets.ship_deck_states.get(ship_id) {
        let (active_pd, _) = deck_outer_pd_stats_with_luts(world.luts(), rt);
        return active_pd.max(0);
    }
    let hp_bp = (((ship.hp_milli.max(0) as i128) * 10_000) / (ship.specs.max_hp_milli.max(1) as i128))
        .clamp(0, 10_000);
    let pd_cells = build_ship_topology(world, ship_id)
        .map(|t| t.pd_cells as i128)
        .unwrap_or(0);
    ((pd_cells * 120 * hp_bp) / 10_000) as i64
}

fn build_system_escort_pd_pools(world: &WorldV2) -> BTreeMap<(SystemId, PolityId), i64> {
    let mut pools: BTreeMap<(SystemId, PolityId), i64> = BTreeMap::new();
    for (sid, ship) in &world.assets.ships {
        if ship.hp_milli <= 0 || world.assets.active_boardings.contains_key(sid) {
            continue;
        }
        let Some(sys_id) = ship_system_id(world, sid) else {
            continue;
        };
        let Some(pid) = ship_affiliated_polity(world, sid) else {
            continue;
        };
        let pd = ship_outer_pd_rating(world, sid);
        if pd > 0 {
            *pools.entry((sys_id, pid)).or_insert(0) += pd;
        }
    }
    pools
}

#[inline]
fn graph_has_active_hospital(graph: &BoardingGraph, seized_cells: Option<&BTreeSet<u8>>) -> bool {
    let mut m = graph.hospital_mask & graph.valid_cells_mask;
    while m != 0 {
        let cid = m.trailing_zeros() as u8;
        m &= m - 1;
        if !seized_cells.is_some_and(|s| s.contains(&cid)) {
            return true;
        }
    }
    false
}

fn ship_has_active_hospital(world: &WorldV2, ship_id: &str, seized_cells: Option<&BTreeSet<u8>>) -> bool {
    let Some(graph) = resolve_ship_boarding_graph(world, ship_id) else {
        return false;
    };
    graph_has_active_hospital(&graph, seized_cells)
}

/// Distribute `slices` across weighted target cells deterministically (`0` drift: exact sum conservation!).
fn distribute_slices_across_weighted_cells(
    slices: Vec<OwnedGroundSlice>,
    weighted_cells: &[(u8, i64)],
) -> BTreeMap<u8, Vec<OwnedGroundSlice>> {
    let mut out: BTreeMap<u8, Vec<OwnedGroundSlice>> = BTreeMap::new();
    if weighted_cells.is_empty() || slices.is_empty() {
        return out;
    }
    let total_w: i128 = weighted_cells.iter().map(|(_, w)| (*w).max(1) as i128).sum();
    if total_w <= 0 {
        return out;
    }
    for sl in slices {
        if sl.heads <= 0 {
            continue;
        }
        // Sample-carrying slice NEVER splits across multiple cells (closes Codex B5 / PA-B2!).
        if sl.carrying_sample {
            let best_cid = weighted_cells
                .iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|&(c, _)| c)
                .unwrap_or(weighted_cells[0].0);
            out.entry(best_cid).or_default().push(sl);
            continue;
        }
        let mut assigned = 0i64;
        let mut allocs: Vec<(u8, i64, i128)> = Vec::with_capacity(weighted_cells.len());
        for &(cid, w) in weighted_cells {
            let num = (sl.heads as i128) * (w.max(1) as i128);
            let floor_h = (num / total_w) as i64;
            let rem = num % total_w;
            assigned += floor_h;
            allocs.push((cid, floor_h, rem));
        }
        let mut extra = sl.heads - assigned;
        allocs.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        for entry in &mut allocs {
            if extra <= 0 {
                break;
            }
            entry.1 += 1;
            extra -= 1;
        }
        for (cid, h, _) in allocs {
            if h > 0 {
                out.entry(cid).or_default().push(OwnedGroundSlice {
                    owner_polity: sl.owner_polity.clone(),
                    origin_planet: sl.origin_planet.clone(),
                    unit_kind: sl.unit_kind,
                    custom_unit_id: sl.custom_unit_id.clone(),
                    heads: h,
                    is_non_human: sl.is_non_human,
                    carrying_sample: false,
                });
            }
        }
    }
    for v in out.values_mut() {
        force_transfer::normalize_owned_slices(v);
    }
    out
}

/// Populate spatial `defender_by_cell` for a newly boarded ship (human Marines+NavalCrew OR wild non-human garrison).
fn populate_initial_defender_by_cell(
    world: &mut WorldV2,
    target_ship_id: &str,
    defender_polity: &str,
    graph: &BoardingGraph,
    entry_cells: &BTreeSet<u8>,
) -> BTreeMap<u8, Vec<OwnedGroundSlice>> {
    let data = ground_warfare::world_data_arc(world);
    let mut def_slices: Vec<OwnedGroundSlice> = Vec::new();
    let uses_human = faction_combat_capabilities(defender_polity).uses_human_population;

    if uses_human {
        ground_warfare::reconcile_ship_ground_slices(world, target_ship_id);
        if let Some(gs) = world
            .governance
            .ground_warfare
            .ship_ground_slices
            .get(target_ship_id)
        {
            for sl in gs {
                let corridor_ok =
                    ground_warfare::lookup_ground_unit_def(&data, sl.canonical_unit_id())
                        .is_some_and(|d| d.corridor_deployable);
                if sl.heads > 0 && corridor_ok {
                    def_slices.push(OwnedGroundSlice {
                        owner_polity: defender_polity.to_string(),
                        origin_planet: sl.origin_planet.clone(),
                        unit_kind: sl.unit_kind,
                        custom_unit_id: sl.custom_unit_id.clone(),
                        heads: sl.heads,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                }
            }
        }
        if let Some(cohorts) = world.assets.ship_cohorts.get(target_ship_id) {
            for c in cohorts {
                if c.role == ShipCohortRole::NavalCrew && c.persons > 0 {
                    def_slices.push(OwnedGroundSlice {
                        owner_polity: defender_polity.to_string(),
                        origin_planet: c.origin_planet.clone(),
                        unit_kind: GroundUnitKind::LineInfantry,
                        custom_unit_id: None,
                        heads: c.persons,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                }
            }
        }
    } else if defender_polity == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        // Seed initial living immune phagocytes directly from the Bio-Leviathan's finite `internal_reserve_heads`!
        let want = match graph.chassis {
            BlockChassisTier::Capital | BlockChassisTier::Titan => 800i64,
            _ => 400i64,
        };
        let drawn = world
            .assets
            .ship_deck_states
            .get_mut(target_ship_id)
            .and_then(|rt| rt.alien_runtime.as_mut())
            .map(|ar| {
                let take = ar.internal_reserve_heads.min(want);
                ar.internal_reserve_heads -= take;
                take
            })
            .unwrap_or(0);
        if drawn > 0 {
            def_slices.push(OwnedGroundSlice {
                owner_polity: defender_polity.to_string(),
                origin_planet: "void_swarm_organism".to_string(),
                unit_kind: GroundUnitKind::SwarmPhagocyteSwarm,
                custom_unit_id: None,
                heads: drawn,
                is_non_human: true,
                carrying_sample: false,
            });
        }
    } else if let Ok(wkind) = WildFactionKind::parse_id(defender_polity) {
        let hull_class = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.specs.hull_class)
            .unwrap_or(HullClass::Cruiser);
        let garrison =
            crate::v2::wild_factions::wild_ship_garrison_units_with_data(&data, wkind, hull_class);
        let orig = format!("wild_enclave_{defender_polity}");
        // Cap Starweave ship initial boarding garrison strictly by `alien_runtime.starweave_soul_quota` (closes Codex B1!).
        let starweave_cap = if wkind == WildFactionKind::StarweaveCourt {
            world
                .assets
                .ship_deck_states
                .get(target_ship_id)
                .and_then(|rt| rt.alien_runtime.as_ref())
                .map(|ar| ar.starweave_soul_quota.max(0))
        } else {
            None
        };
        let mut rem_cap = starweave_cap.unwrap_or(i64::MAX);
        for (uk, h) in garrison {
            let eff_h = h.min(rem_cap);
            if eff_h > 0 {
                rem_cap = rem_cap.saturating_sub(eff_h);
                def_slices.push(OwnedGroundSlice {
                    owner_polity: defender_polity.to_string(),
                    origin_planet: orig.clone(),
                    unit_kind: uk,
                    custom_unit_id: None,
                    heads: eff_h,
                    is_non_human: true,
                    carrying_sample: false,
                });
            }
        }
    }

    force_transfer::normalize_owned_slices(&mut def_slices);
    if def_slices.is_empty() {
        return BTreeMap::new();
    }

    // Weight cells so Barracks, Citadel, Engine/EnergyPool, and breached perimeter airlocks receive QRF garrison
    let mut weighted: Vec<(u8, i64)> = Vec::new();
    let mut m = graph.valid_cells_mask;
    while m != 0 {
        let cid = m.trailing_zeros() as u8;
        m &= m - 1;
        let bit = BoardingGraph::cell_bit(cid);
        let mut w = 0i64;
        if (graph.barracks_mask & bit) != 0 {
            w += 26;
        }
        if (graph.citadel_mask & bit) != 0 {
            w += 22;
        }
        if (graph.power_engine_mask() & bit) != 0 {
            w += 18;
        }
        if entry_cells.contains(&cid) {
            w += 16;
        }
        if w == 0 && (graph.honeycomb_mask & bit) != 0 {
            w = 6;
        }
        if w > 0 {
            weighted.push((cid, w));
        }
    }
    if weighted.is_empty() {
        for &e in entry_cells {
            weighted.push((e, 10));
        }
        if weighted.is_empty() && graph.cell_count > 0 {
            weighted.push((0, 10));
        }
    }
    distribute_slices_across_weighted_cells(def_slices, &weighted)
}

/// Deduct per-branch casualties from a defender cell AND (for human ships) deduct the exact same persons
/// from `ship_cohorts[target_ship_id]` (`Marine` first, overflow `NavalCrew`), `PlanetPopPool`,
/// `ship_ground_slices`, and `ship_deck_states.cell_cohorts` (`0` drift!).
fn deduct_defender_cell_casualties(
    world: &mut WorldV2,
    target_ship_id: &str,
    cell_slices: &mut Vec<OwnedGroundSlice>,
    losses_by_id: &BTreeMap<String, i64>,
) -> i64 {
    let mut total_dead = 0i64;
    let mut human_origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();

    for (unit_id, &loss_target) in losses_by_id {
        let mut rem = loss_target;
        for sl in cell_slices.iter_mut() {
            if rem <= 0 {
                break;
            }
            if sl.canonical_unit_id() == unit_id.as_str() && sl.heads > 0 {
                let take = sl.heads.min(rem);
                sl.heads -= take;
                rem -= take;
                total_dead += take;
                if !sl.is_non_human {
                    *human_origin_dead.entry(sl.origin_planet.clone()).or_insert(0) += take;
                }
            }
        }
    }
    force_transfer::normalize_owned_slices(cell_slices);

    // Single-source Starweave soul deduction on boarding defender deaths (`committed -> lost` once, closes Codex B1 / PA-B3!).
    if total_dead > 0
        && world.assets.ships.get(target_ship_id).is_some_and(|s| {
            s.owner == OwnerId::Polity(crate::v2::wild_factions::WILD_STARWEAVE_ID.to_string())
        })
    {
        if let Some(ar) = world
            .assets
            .ship_deck_states
            .get_mut(target_ship_id)
            .and_then(|rt| rt.alien_runtime.as_mut())
        {
            let soul_loss = total_dead.min(ar.starweave_soul_quota.max(0));
            ar.starweave_soul_quota = ar.starweave_soul_quota.saturating_sub(soul_loss);
        }
        crate::v2::wild_factions::reconcile_starweave_souls(world);
    }

    if !human_origin_dead.is_empty() {
        let mut deducted_by_origin: BTreeMap<PlanetId, i64> = BTreeMap::new();
        if let Some(cohorts) = world.assets.ship_cohorts.get_mut(target_ship_id) {
            for (orig_pl, want) in &human_origin_dead {
                let mut rem = *want;
                // 1. Exact origin Marine cohorts first
                for c in cohorts.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    if c.origin_planet == *orig_pl && c.role == ShipCohortRole::Marine && c.persons > 0 {
                        let d = c.persons.min(rem);
                        c.persons -= d;
                        rem -= d;
                        *deducted_by_origin.entry(orig_pl.clone()).or_insert(0) += d;
                    }
                }
                // 2. Exact origin NavalCrew cohorts next
                for c in cohorts.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    if c.origin_planet == *orig_pl
                        && c.role == ShipCohortRole::NavalCrew
                        && c.persons > 0
                    {
                        let d = c.persons.min(rem);
                        c.persons -= d;
                        rem -= d;
                        *deducted_by_origin.entry(orig_pl.clone()).or_insert(0) += d;
                    }
                }
                // 3. Fallback to any remaining Marine/NavalCrew cohort on ship if exact origin exhausted
                for role in [ShipCohortRole::Marine, ShipCohortRole::NavalCrew] {
                    for c in cohorts.iter_mut() {
                        if rem <= 0 {
                            break;
                        }
                        if c.role == role && c.persons > 0 {
                            let d = c.persons.min(rem);
                            c.persons -= d;
                            rem -= d;
                            *deducted_by_origin.entry(c.origin_planet.clone()).or_insert(0) += d;
                        }
                    }
                }
            }
            normalize_cohorts(cohorts);
            let nav_now = naval_crew_persons(cohorts);
            if cohorts.is_empty() {
                world.assets.ship_cohorts.remove(target_ship_id);
            }
            if let Some(ship) = world.assets.ships.get_mut(target_ship_id) {
                if matches!(&ship.owner, OwnerId::Polity(_)) || nav_now > 0 {
                    ship.crew_assigned = u32::try_from(nav_now.max(0)).unwrap_or(u32::MAX);
                }
            }
        }
        for (orig_pl, dead) in deducted_by_origin {
            force_transfer::deduct_origin_pool_casualties(world, &orig_pl, dead, false);
        }
        ground_warfare::reconcile_ship_ground_slices(world, target_ship_id);
        force_transfer::sync_ship_deck_cell_cohorts(world, target_ship_id);
    }

    total_dead
}

/// Extract allied human defender relief slices (`owner_polity != camp.defender_polity`) back from `target_ship_id`
/// to their own ships when a boarding concludes (`Repelled` / `PeaceTreaty` / `HardCapTimeout`), conserving `0` drift!
fn return_allied_defender_relief_slices(world: &mut WorldV2, camp: &ShipBoardingCampaign) {
    if !faction_combat_capabilities(&camp.defender_polity).uses_human_population {
        return;
    }
    let mut allied_slices: Vec<OwnedGroundSlice> = Vec::new();
    for slices in camp.defender_by_cell.values() {
        for sl in slices {
            if !sl.is_non_human && sl.heads > 0 && sl.owner_polity != camp.defender_polity {
                allied_slices.push(sl.clone());
            }
        }
    }
    force_transfer::normalize_owned_slices(&mut allied_slices);
    if allied_slices.is_empty() {
        return;
    }

    let mut actually_detached: Vec<OwnedGroundSlice> = Vec::new();
    if let Some(cohorts) = world.assets.ship_cohorts.get_mut(&camp.target_ship_id) {
        for sl in allied_slices {
            let mut rem = sl.heads;
            let mut taken = 0i64;
            for c in cohorts.iter_mut() {
                if rem <= 0 {
                    break;
                }
                if c.origin_planet == sl.origin_planet
                    && c.role == ShipCohortRole::Marine
                    && c.persons > 0
                {
                    let d = c.persons.min(rem);
                    c.persons -= d;
                    rem -= d;
                    taken += d;
                }
            }
            if taken > 0 {
                actually_detached.push(OwnedGroundSlice {
                    owner_polity: sl.owner_polity,
                    origin_planet: sl.origin_planet,
                    unit_kind: sl.unit_kind,
                    custom_unit_id: sl.custom_unit_id,
                    heads: taken,
                    is_non_human: false,
                    carrying_sample: false,
                });
            }
        }
        normalize_cohorts(cohorts);
        if cohorts.is_empty() {
            world.assets.ship_cohorts.remove(&camp.target_ship_id);
        }
    }
    if !actually_detached.is_empty() {
        ground_warfare::reconcile_ship_ground_slices(world, &camp.target_ship_id);
        force_transfer::sync_ship_deck_cell_cohorts(world, &camp.target_ship_id);
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            None,
            actually_detached,
            false,
        );
    }
}

// ============================= 4. Role-Scoped Conserved Cohort Helpers =============================

fn ship_system_id(world: &WorldV2, ship_id: &str) -> Option<SystemId> {
    let ship = world.assets.ships.get(ship_id)?;
    match &ship.location {
        LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.clone()),
        _ => None,
    }
}

fn ship_affiliated_polity(world: &WorldV2, ship_id: &str) -> Option<PolityId> {
    let ship = world.assets.ships.get(ship_id)?;
    match &ship.owner {
        OwnerId::Polity(pid) => Some(pid.clone()),
        OwnerId::Corp(cid) => world.corps.get(cid).map(|c| c.host_polity_id.clone()),
        OwnerId::NobleHouse(hid) => world.governance.houses.get(hid).map(|h| h.polity_id.clone()),
        OwnerId::NpcEco(_) | OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    }
}

fn count_ship_role_persons(world: &WorldV2, ship_id: &str, role: ShipCohortRole) -> i64 {
    world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| {
            cs.iter()
                .filter(|c| c.role == role && c.persons > 0)
                .map(|c| c.persons)
                .sum()
        })
        .unwrap_or(0)
}

fn fleet_ships_in_system(
    world: &WorldV2,
    polity_id: &str,
    fleet_id: &str,
    system_id: &str,
) -> Vec<ShipId> {
    let Some(flt) = world
        .polities
        .get(polity_id)
        .and_then(|p| p.fleets.get(fleet_id))
    else {
        return Vec::new();
    };
    if flt.system_id != system_id || flt.travel_days_left > 0 {
        return Vec::new();
    }
    flt.ship_ids
        .iter()
        .filter(|sid| {
            !world.assets.active_boardings.contains_key(*sid)
                && world.assets.ships.get(*sid).is_some_and(|s| {
                    s.hp_milli > 0 && ship_system_id(world, &s.id).as_deref() == Some(system_id)
                })
        })
        .cloned()
        .collect()
}

fn fleet_marine_and_shuttle_stats(
    world: &WorldV2,
    polity_id: &str,
    fleet_id: &str,
    system_id: &str,
) -> (i64, u8, bool) {
    let sids = fleet_ships_in_system(world, polity_id, fleet_id, system_id);
    let mut marines: i64 = 0;
    let mut hangars: u8 = 0;
    let mut has_hospital = false;
    for sid in &sids {
        marines += count_ship_role_persons(world, sid, ShipCohortRole::Marine);
        if let Some(topo) = build_ship_topology(world, sid) {
            hangars = hangars.saturating_add(topo.hangar_cells);
            if topo.hospital_cells > 0 {
                has_hospital = true;
            }
        }
    }
    (marines, hangars, has_hospital)
}

/// Apply `casualties` strictly to cohorts matching `role_predicate` on `ship_id` by temporarily
/// isolating matching cohorts and invoking `ship_cohorts::apply_cohort_casualties_by_origin`.
/// This guarantees 100% Hamilton largest-remainder `origin_planet` pool conservation, planet
/// population bracket updates, war-weariness recording, and `crew_assigned == NavalCrew` sync!
fn apply_role_scoped_casualties(
    world: &mut WorldV2,
    ship_id: &str,
    casualties: i64,
    role_predicate: impl Fn(ShipCohortRole) -> bool,
) -> Result<i64, CoreError> {
    if casualties <= 0 {
        return Ok(0);
    }
    let Some(existing) = world.assets.ship_cohorts.remove(ship_id) else {
        return Ok(0);
    };

    let mut targeted: Vec<ShipOriginCohort> = Vec::new();
    let mut preserved: Vec<ShipOriginCohort> = Vec::new();
    for c in existing {
        if c.persons <= 0 {
            continue;
        }
        if role_predicate(c.role) {
            targeted.push(c);
        } else {
            preserved.push(c);
        }
    }

    if targeted.is_empty() {
        if !preserved.is_empty() {
            let nav = naval_crew_persons(&preserved);
            world
                .assets
                .ship_cohorts
                .insert(ship_id.to_string(), preserved);
            if let Some(ship) = world.assets.ships.get_mut(ship_id) {
                ship.crew_assigned = u32::try_from(nav.max(0)).unwrap_or(u32::MAX);
            }
        }
        return Ok(0);
    }

    let targeted_before: i64 = targeted.iter().map(|c| c.persons).sum();
    let actual_req = casualties.min(targeted_before);
    world
        .assets
        .ship_cohorts
        .insert(ship_id.to_string(), targeted);

    let lost_map = apply_cohort_casualties_by_origin(world, ship_id, actual_req)?;
    let lost_total: i64 = lost_map.values().copied().sum();

    let mut combined = world
        .assets
        .ship_cohorts
        .remove(ship_id)
        .unwrap_or_default();
    combined.extend(preserved);
    combined.retain(|c| c.persons > 0);
    combined.sort_by(|a, b| {
        a.origin_planet
            .cmp(&b.origin_planet)
            .then_with(|| a.role.cmp(&b.role))
    });
    let mut merged: Vec<ShipOriginCohort> = Vec::with_capacity(combined.len());
    for c in combined {
        if let Some(last) = merged.last_mut() {
            if last.origin_planet == c.origin_planet && last.role == c.role {
                last.persons = last.persons.saturating_add(c.persons);
                continue;
            }
        }
        merged.push(c);
    }

    let nav_after = naval_crew_persons(&merged);
    if merged.is_empty() {
        world.assets.ship_cohorts.remove(ship_id);
    } else {
        world
            .assets
            .ship_cohorts
            .insert(ship_id.to_string(), merged);
    }
    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        ship.crew_assigned = u32::try_from(nav_after.max(0)).unwrap_or(u32::MAX);
    }

    Ok(lost_total)
}

/// When an attacking fleet initiates a boarding assault and has `0` dedicated `Marine` cohorts
/// embarked yet, mobilize trained Marines in priority order with 100% `PlanetPopPool` conservation:
/// 1. Embark from friendly operational planets in the current star system (`naval_reserve_persons`);
/// 2. Detach surplus `NavalCrew` above `crew_min` on fleet warships as naval boarding parties.
fn ensure_fleet_boarding_marines_ready(
    world: &mut WorldV2,
    polity_id: &str,
    fleet_id: &str,
    system_id: &str,
) -> Result<i64, CoreError> {
    reconcile_or_migrate_ship_cohorts(world);
    let carrier_ships = fleet_ships_in_system(world, polity_id, fleet_id, system_id);
    if carrier_ships.is_empty() {
        return Ok(0);
    }
    let existing_marines: i64 = carrier_ships
        .iter()
        .map(|sid| count_ship_role_persons(world, sid, ShipCohortRole::Marine))
        .sum();
    if existing_marines > 0 {
        return Ok(existing_marines);
    }

    // 1. Check if current system has friendly operational planets with trained naval_reserve_persons
    let mut local_planets: Vec<PlanetId> = Vec::new();
    if let Some(sys) = world.galaxy.systems.get(system_id) {
        for pl_id in &sys.planet_ids {
            let owned_op = world.galaxy.planets.get(pl_id).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && p.stage == ColonizationStage::Operational
            });
            if owned_op {
                local_planets.push(pl_id.clone());
            }
        }
    }
    for sid in &carrier_ships {
        let cap = build_ship_topology(world, sid)
            .map(|t| {
                if t.barracks_cells > 0 {
                    t.eval
                        .as_ref()
                        .map(|e| e.marine_capacity_persons)
                        .unwrap_or((t.barracks_cells as i64) * 1_000)
                        .max(1_000)
                } else {
                    t.eval
                        .as_ref()
                        .map(|e| e.synthesized_specs.crew_nominal as i64)
                        .or_else(|| {
                            world
                                .assets
                                .ships
                                .get(sid)
                                .map(|s| s.specs.crew_nominal as i64)
                        })
                        .unwrap_or(1_000)
                        .max(1_000)
                }
            })
            .unwrap_or(1_000);
        let cur_m = count_ship_role_persons(world, sid, ShipCohortRole::Marine);
        let mut need = (cap - cur_m).max(0);
        for pl_id in &local_planets {
            if need <= 0 {
                break;
            }
            let avail = world
                .polities
                .get(polity_id)
                .and_then(|p| p.pop_pools.get(pl_id))
                .map(|pool| pool.naval_reserve_persons)
                .unwrap_or(0);
            let take = avail.min(need);
            if take > 0 {
                embark_persons_to_ship(world, polity_id, pl_id, sid, ShipCohortRole::Marine, take)?;
                need -= take;
            }
        }
    }

    let after_embark: i64 = carrier_ships
        .iter()
        .map(|sid| count_ship_role_persons(world, sid, ShipCohortRole::Marine))
        .sum();
    if after_embark > 0 {
        return Ok(after_embark);
    }

    // 2. Detach surplus NavalCrew above crew_min on fleet ships as armed naval boarding parties
    //    (conserving origin_planet 100% and updating ship.crew_assigned!).
    let mut detached_total: i64 = 0;
    for sid in &carrier_ships {
        let (crew_cur, crew_min) = match world.assets.ships.get(sid) {
            Some(s) => (s.crew_assigned as i64, (s.specs.crew_min as i64).max(1)),
            None => continue,
        };
        let surplus = (crew_cur - crew_min).max(0);
        let detach = (surplus * 2) / 3;
        if detach <= 0 {
            continue;
        }
        if let Some(list) = world.assets.ship_cohorts.get_mut(sid) {
            let mut rem = detach;
            let mut added_marines: Vec<ShipOriginCohort> = Vec::new();
            for c in list.iter_mut() {
                if rem <= 0 {
                    break;
                }
                if c.role == ShipCohortRole::NavalCrew && c.persons > 0 {
                    let take = c.persons.min(rem);
                    c.persons -= take;
                    rem -= take;
                    detached_total += take;
                    added_marines.push(ShipOriginCohort {
                        origin_planet: c.origin_planet.clone(),
                        role: ShipCohortRole::Marine,
                        persons: take,
                    });
                }
            }
            list.extend(added_marines);
            list.retain(|c| c.persons > 0);
            list.sort_by(|a, b| {
                a.origin_planet
                    .cmp(&b.origin_planet)
                    .then_with(|| a.role.cmp(&b.role))
            });
            let nav_now = naval_crew_persons(list);
            if let Some(ship) = world.assets.ships.get_mut(sid) {
                ship.crew_assigned = u32::try_from(nav_now.max(0)).unwrap_or(u32::MAX);
            }
        }
    }

    Ok(detached_total)
}

// ============================= 5. 3-Layer Boarding Qualification, Stall Tracker & Suppression =============================

/// Record a low-yield naval gunfire exchange day (armor-ricochet stall tracker, zero extra struct fields!).
pub fn record_naval_combat_stall_day(world: &mut WorldV2, ship_id: &str, hp_loss_bp: u32) {
    let stall_max_loss = bd_world_i64(world, "corridor_combat/stall_hit_max_hp_loss_bp", 200) as u32;
    if hp_loss_bp >= stall_max_loss {
        return;
    }
    let today = world.clock.day;
    if let Some(rt) = world.assets.ship_deck_states.get_mut(ship_id) {
        if !rt
            .recent_hit_events
            .iter()
            .any(|ev| ev.day == today && ev.severity == "armor")
        {
            rt.recent_hit_events.push(DeckHitTelemetryEvent {
                day: today,
                deck_z: 0,
                cell_id: 0,
                face_dir: Dir6::Fore,
                summary_zh: "重甲跳弹（低效炮击僵持）".to_string(),
                severity: "armor".to_string(),
            });
            if rt.recent_hit_events.len() > 16 {
                let drop_n = rt.recent_hit_events.len() - 16;
                rt.recent_hit_events.drain(0..drop_n);
            }
        }
    }
}

/// Returns true if `ship_id` has endured `>= gunfire_stall_min_hits` recent combat hits across `>= gunfire_stall_min_days` days while remaining
/// above `compromised_hp_threshold_bp` HP.
pub fn is_gunfire_stalled_for_boarding(world: &WorldV2, ship_id: &str) -> bool {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return false;
    };
    if ship.hp_milli <= 0 {
        return false;
    }
    let comp_hp_bp = bd_world_i64(world, "corridor_combat/compromised_hp_threshold_bp", 8_500) as i128;
    let max_hp = ship.specs.max_hp_milli.max(1);
    if (ship.hp_milli as i128) * 10_000 <= (max_hp as i128) * comp_hp_bp {
        return false;
    }
    let Some(rt) = world.assets.ship_deck_states.get(ship_id) else {
        return false;
    };
    let window_days = bd_world_i64(world, "corridor_combat/gunfire_stall_window_days", 10).max(1) as u64;
    let min_hits = bd_world_i64(world, "corridor_combat/gunfire_stall_min_hits", 3).max(1) as usize;
    let min_days = bd_world_i64(world, "corridor_combat/gunfire_stall_min_days", 2).max(1) as usize;
    let today = world.clock.day;
    let mut recent_hits = 0usize;
    let mut distinct_days: BTreeSet<u64> = BTreeSet::new();
    for ev in &rt.recent_hit_events {
        if today.saturating_sub(ev.day) <= window_days {
            recent_hits += 1;
            distinct_days.insert(ev.day);
        }
    }
    recent_hits >= min_hits && distinct_days.len() >= min_days
}

/// Layer 1 — Combat Window: returns `Some(reason_zh)` if `target_ship_id`'s outer defenses are compromised
/// (distinguishing uninstalled `max == 0` from combat-disabled `max > 0 && cur == 0`, Codex M1!).
pub fn check_target_compromised_for_boarding(
    world: &WorldV2,
    target_ship_id: &str,
) -> Option<String> {
    let ship = world.assets.ships.get(target_ship_id)?;
    if ship.hp_milli <= 0 {
        return None;
    }
    if let Some(rt) = world.assets.ship_deck_states.get(target_ship_id) {
        if rt.mobility.immobilized {
            return Some("推进动力瘫痪失速待擒".to_string());
        }
        if rt.max_shield_pool_milli > 0 && rt.shield_pool_milli <= 0 {
            return Some("表层偏导护盾被击穿归零".to_string());
        }
        if rt.face_hp_bp.values().any(|&hp| hp < 5_000) {
            return Some("外舷装甲面被撕开登陆破口".to_string());
        }
        let (active_pd, max_pd) = deck_outer_pd_stats_with_luts(world.luts(), rt);
        if max_pd > 0 && active_pd <= 0 {
            return Some("外舷近防炮阵已被彻底击瘫".to_string());
        }
    }
    if let Some(dmg) = world.assets.ship_damage_profiles.get(target_ship_id) {
        if dmg.immobilized_for_boarding {
            return Some("推进喷管区被击瘫断腿待擒".to_string());
        }
        if dmg.airlock_breached_for_boarding {
            return Some("近防网与外舷气闸区被撕开登陆破口".to_string());
        }
    }
    let max_hp = ship.specs.max_hp_milli.max(1);
    if (ship.hp_milli as i128) * 10_000 <= (max_hp as i128) * 8_500 {
        let pct = ((ship.hp_milli as i128 * 100) / max_hp as i128).clamp(0, 100);
        return Some(format!("外层船壳与防空网受损 ({pct}% HP ≤ 85%)"));
    }
    if is_gunfire_stalled_for_boarding(world, target_ship_id) {
        return Some("舰炮陷入重甲跳弹僵局，转入破舱跳帮".to_string());
    }
    if ship.fuel_ratio_bp <= 1_500 || ship.remaining_dv_milli <= 0 {
        return Some("推进工质枯竭丧失机动规避".to_string());
    }
    let uses_human = ship_affiliated_polity(world, target_ship_id)
        .is_none_or(|p| faction_combat_capabilities(&p).uses_human_population);
    if uses_human && ship.crew_assigned < ship.specs.crew_min {
        return Some("在岗舰员低于最低战备定员，近防瘫痪".to_string());
    }
    None
}

/// Layer 2 — Force-Entry Capability against intact hulls (requires intact `AssaultShuttleHangar` /
/// `ExternalCraftDockRack` or boarding-specialist Wild Faction, facing full un-suppressed outer PD).
pub fn check_fleet_force_entry_capability(
    world: &WorldV2,
    attacker_polity: &str,
    attacker_fleet_id: &str,
    system_id: &str,
) -> Option<String> {
    if is_wild_faction_polity(attacker_polity) {
        return Some("野生战帮突击接驳舱强行破舱登舰".to_string());
    }
    let sids = fleet_ships_in_system(world, attacker_polity, attacker_fleet_id, system_id);
    for sid in sids {
        let (hangars, dock_racks) = ship_hangar_and_dock_counts(world, &sid);
        if hangars > 0 || dock_racks > 0 {
            return Some("突击艇机库/外挂小艇坞强行破舱（直面完整近防网）".to_string());
        }
    }
    None
}

/// Conditional boarding naval gunfire modifiers (`06_final_design.md §3.1 A1 & Codex M1 anti-exploit!`):
/// Returns `(friendly_hull_dmg_mult_bp, pd_engine_suppression_mult_bp, target_outgoing_fire_mult_bp)`.
pub fn boarding_suppression_modifiers(
    world: &WorldV2,
    attacker_polity: &str,
    target_ship_id: &str,
) -> (i128, i128, i128) {
    let Some(camp) = world.assets.active_boardings.get(target_ship_id) else {
        return (10_000, 10_000, 10_000);
    };
    if camp.phase == BoardingPhase::Closed {
        return (10_000, 10_000, 10_000);
    }
    let att_interior_heads = camp_total_attacker_interior_heads(camp);
    let graph_opt = resolve_ship_boarding_graph(world, target_ship_id);
    let total_cells = graph_opt
        .as_ref()
        .map(|g| g.cell_count.max(1) as i128)
        .unwrap_or(12);
    let seized_pct = (camp.seized_cells.len() as i128 * 100) / total_cells;

    // Friendly auto-suppression strictly gated: >= 500 interior heads AND (seized >= 15% OR SuppressAndDock)
    // AND < 10 days (capped at < 6 days for VoidOrganism coalition protection, closing PA-M1 without inventing a parallel rule!).
    let is_swarm_target = camp.defender_polity == crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
    let is_coalition_ally = is_swarm_target
        && world
            .polities
            .get(attacker_polity)
            .and_then(|p| p.diplomacy.get(&camp.attacker_polity))
            .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
    let max_suppress_days = if is_swarm_target {
        bd_world_i64(world, "corridor_combat/swarm_max_suppression_days", 6) as u8
    } else {
        bd_world_i64(world, "corridor_combat/standard_max_suppression_days", 10) as u8
    };
    let supp_min_heads = bd_world_i64(world, "corridor_combat/suppression_min_heads", 500);
    let supp_min_seized = bd_world_i64(world, "corridor_combat/suppression_min_seized_pct", 15) as i128;
    let auto_suppress = (camp.attacker_polity == attacker_polity || is_coalition_ally)
        && att_interior_heads >= supp_min_heads
        && (seized_pct >= supp_min_seized || camp.doctrine.ext_offense == BoardingExtOffense::SuppressAndDock)
        && camp.suppression_days_used < max_suppress_days;

    let (hull_dmg_bp, pd_eng_bp) = if auto_suppress {
        (
            bd_world_i64(world, "corridor_combat/active_suppression_hull_dmg_bp", 3_500) as i128,
            bd_world_i64(world, "corridor_combat/active_suppression_pd_eng_bp", 18_000) as i128,
        )
    } else {
        (10_000i128, 10_000i128)
    };

    let chassis = graph_opt
        .as_ref()
        .map(|g| g.chassis)
        .unwrap_or(BlockChassisTier::Capital);
    let min_pin = chassis_min_pin_heads_for_world(world, chassis);
    let core_mask = graph_opt
        .as_ref()
        .map(|g| g.citadel_mask | g.engine_mask | g.energy_pool_mask)
        .unwrap_or_else(|| {
            mask_from_cell_set(&camp.bridge_objective_cells)
                | mask_from_cell_set(&camp.reactor_objective_cells)
        });
    let active_mask =
        mask_from_cell_set(&camp.seized_cells) | mask_from_cell_set(&camp.contested_cells);
    let core_contested = (active_mask & core_mask) != 0;
    let pin_qualified = matches!(camp.mission_plan, BoardingMissionPlan::DelayPinning)
        && att_interior_heads >= min_pin;

    let target_outgoing_bp = if (att_interior_heads >= supp_min_heads && core_contested)
        || (pin_qualified && core_contested)
    {
        bd_world_i64(world, "corridor_combat/outgoing_fire_core_contested_bp", 4_000) as i128
    } else if att_interior_heads >= supp_min_heads || pin_qualified {
        bd_world_i64(world, "corridor_combat/outgoing_fire_pinned_bp", 6_500) as i128
    } else {
        10_000i128
    };

    (hull_dmg_bp, pd_eng_bp, target_outgoing_bp)
}

/// Returns true if an active boarding currently locks `target_ship_id`'s warp/hyperlane escape.
pub fn is_ship_warp_locked_by_boarding(world: &WorldV2, target_ship_id: &str) -> bool {
    let Some(camp) = world.assets.active_boardings.get(target_ship_id) else {
        return false;
    };
    if camp.phase == BoardingPhase::Closed {
        return false;
    }
    let att_heads = camp_total_attacker_interior_heads(camp);
    let Some(graph) = resolve_ship_boarding_graph(world, target_ship_id) else {
        return att_heads >= 500;
    };
    let min_pin = chassis_min_pin_heads_for_world(world, graph.chassis);
    let active_mask =
        mask_from_cell_set(&camp.seized_cells) | mask_from_cell_set(&camp.contested_cells);
    let engine_contested = (active_mask & (graph.engine_mask | graph.energy_pool_mask)) != 0;
    let seized_pct = (camp.seized_cells.len() as i128 * 100) / (graph.cell_count.max(1) as i128);
    if matches!(camp.mission_plan, BoardingMissionPlan::DelayPinning) {
        att_heads >= min_pin && (engine_contested || seized_pct >= 25)
    } else {
        att_heads >= 500 && (engine_contested || seized_pct >= 25)
    }
}

// ============================= 5B. Split-Invariant Batch PD Interception (Codex B4) =============================

fn compute_batch_pd_losses_with_world(
    world: Option<&WorldV2>,
    n_batch: i64,
    d_batch: i64,
    armor_tier: u8,
    rem: &mut u32,
) -> i64 {
    if n_batch <= 0 || d_batch <= 0 {
        return 0;
    }
    let base_luts_arc;
    let luts_opt: Option<&sc_v2_data::ops::lut::BakedLutBank> = match world {
        Some(w) => w.try_luts(),
        None => {
            base_luts_arc = crate::v2::policy_host::official_base_luts();
            Some(base_luts_arc.as_ref())
        }
    };
    let lut_key = match armor_tier {
        3.. => "/boarding/pd_loss_t3",
        2 => "/boarding/pd_loss_t2",
        _ => "/boarding/pd_loss_t1",
    };
    let d_i128 = d_batch as i128;
    let lut_loss_bp: Option<i128> = luts_opt.and_then(|luts| {
        let arr = luts.baked_rules.pointer(lut_key)?.as_array()?;
        if arr.is_empty() {
            return None;
        }
        let step = luts.rule_i64("/boarding/pd_loss_step", 2).max(1) as i128;
        let step_milli = step * 1_000;
        let r_milli = (100_000i128 * d_i128) / (n_batch as i128);
        let max_idx = arr.len() - 1;
        if r_milli <= 0 {
            Some(arr[0].as_i64()? as i128)
        } else if r_milli >= (max_idx as i128) * step_milli {
            Some(arr[max_idx].as_i64()? as i128)
        } else {
            let idx = (r_milli / step_milli) as usize;
            let rem_m = r_milli % step_milli;
            let y0 = arr[idx].as_i64()? as i128;
            let y1 = arr[(idx + 1).min(max_idx)].as_i64()? as i128;
            Some(y0 + ((y1 - y0) * rem_m) / step_milli)
        }
    });
    let loss_bp: i128 = if let Some(v) = lut_loss_bp {
        v
    } else {
        let get_param = |rel: &str, fb: i64| -> i128 {
            match world {
                Some(w) => bd_world_i64(w, rel, fb) as i128,
                None => bd_static_i64(rel, fb) as i128,
            }
        };
        let tier_armor_per_head: i128 = match armor_tier {
            3.. => get_param("shuttle_and_pd/shuttle_armor_per_head/t3_heavy", 180),
            2 => get_param("shuttle_and_pd/shuttle_armor_per_head/t2_armored", 110),
            _ => get_param("shuttle_and_pd/shuttle_armor_per_head/t1_standard", 60),
        };
        let min_bp = get_param("shuttle_and_pd/pd_loss_min_bp", 200);
        let max_bp = get_param("shuttle_and_pd/pd_loss_max_bp", 4_800).max(min_bp);
        let e_batch: i128 = ((n_batch as i128) * tier_armor_per_head) / 100;
        let denom = (d_i128 + e_batch).max(1);
        ((10_000i128 * d_i128) / denom).clamp(min_bp, max_bp)
    };
    let total_num: i128 = (n_batch as i128) * loss_bp + (*rem as i128);
    let dead = (total_num / 10_000).clamp(0, n_batch as i128) as i64;
    *rem = (total_num % 10_000) as u32;
    dead
}

/// Pure-integer split-invariant batch PD interception loss calculator (`06_final_design.md §3.1 A3`).
/// Guarantees `1 × 1000 == 1000 × 1` when merged into a same-day batch and strictly penalizes trickle-feeding across days!
pub fn compute_batch_pd_losses_pure(
    n_batch: i64,
    d_batch: i64,
    armor_tier: u8,
    rem: &mut u32,
) -> i64 {
    compute_batch_pd_losses_with_world(None, n_batch, d_batch, armor_tier, rem)
}

/// Merge all same-day arriving waves per `(side, armor_tier)`, draw outer PD ONCE from shared per-system
/// escort pool, compute ONE `dead_batch` in `i128` + cross-day remainder, distribute casualties via exact
/// Largest Remainder Method, and land surviving slices cleanly into `entry_cell` (`0` drift!).
fn resolve_boarding_wave_batch_interception(
    world: &mut WorldV2,
    camp: &mut ShipBoardingCampaign,
    side: BoardingSide,
    waves: Vec<BoardingWaveTransit>,
    shared_sys_escort_pd: &mut BTreeMap<(SystemId, PolityId), i64>,
    graph: &BoardingGraph,
) -> i64 {
    if waves.is_empty() {
        return 0;
    }
    let mut by_tier: BTreeMap<u8, Vec<BoardingWaveTransit>> = BTreeMap::new();
    for w in waves {
        by_tier.entry(w.armor_tier).or_default().push(w);
    }

    let target_uses_human = faction_combat_capabilities(&camp.defender_polity).uses_human_population;
    let def_has_hosp = ship_has_active_hospital(world, &camp.target_ship_id, Some(&camp.seized_cells));
    let (_, _, att_has_hosp) = fleet_marine_and_shuttle_stats(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &camp.system_id,
    );

    let mut total_dead_all: i64 = 0;

    for (armor_tier, mut tier_waves) in by_tier {
        // Canonical sort for permutation invariance
        tier_waves.sort_by(|a, b| {
            a.sender_polity
                .cmp(&b.sender_polity)
                .then_with(|| a.source_fleet_id.cmp(&b.source_fleet_id))
                .then_with(|| a.source_ship_id.cmp(&b.source_ship_id))
                .then_with(|| a.entry_cell.cmp(&b.entry_cell))
                .then_with(|| a.wave_id.cmp(&b.wave_id))
        });

        let n_batch: i64 = tier_waves
            .iter()
            .flat_map(|w| w.slices.iter())
            .map(|s| s.heads.max(0))
            .sum();
        if n_batch <= 0 {
            continue;
        }

        // Compute aggregate enemy outer PD screen (`D_batch`) drawing escort PD from shared system pool
        let d_batch: i64 = match side {
            BoardingSide::Attack => {
                let mut target_pd = ship_outer_pd_rating(world, &camp.target_ship_id);
                target_pd = match camp.doctrine.ext_defense {
                    BoardingExtDefense::PointDefenseScreen => (target_pd * 12_000) / 10_000,
                    BoardingExtDefense::EscortIntercept => (target_pd * 9_500) / 10_000,
                };
                if camp.doctrine.ext_offense == BoardingExtOffense::SuppressAndDock {
                    target_pd = (target_pd * 7_500) / 10_000;
                }
                let pool_key = (camp.system_id.clone(), camp.defender_polity.clone());
                let escort_avail = shared_sys_escort_pd.get(&pool_key).copied().unwrap_or(0);
                let escort_pct = match camp.doctrine.ext_defense {
                    BoardingExtDefense::EscortIntercept => 60,
                    BoardingExtDefense::PointDefenseScreen => 25,
                };
                let escort_draw = (escort_avail * escort_pct) / 100;
                if escort_draw > 0 {
                    if let Some(p) = shared_sys_escort_pd.get_mut(&pool_key) {
                        *p = (*p - escort_draw).max(0);
                    }
                }
                let raw = target_pd + escort_draw;
                if att_has_hosp {
                    (raw * 6_500) / 10_000
                } else {
                    raw
                }
            }
            BoardingSide::Defend => {
                let pool_key = (camp.system_id.clone(), camp.attacker_polity.clone());
                let att_pool = shared_sys_escort_pd.get(&pool_key).copied().unwrap_or(0);
                let att_draw = (att_pool * 45) / 100;
                if att_draw > 0 {
                    if let Some(p) = shared_sys_escort_pd.get_mut(&pool_key) {
                        *p = (*p - att_draw).max(0);
                    }
                }
                // Check docking face friendliness (0.65x intact friendly airlock vs +15% reverse counter-breach!)
                let mut friendly_heads = 0i64;
                for w in &tier_waves {
                    if !camp.seized_cells.contains(&w.entry_cell)
                        && !camp.contested_cells.contains(&w.entry_cell)
                    {
                        friendly_heads += w.slices.iter().map(|s| s.heads.max(0)).sum::<i64>();
                    }
                }
                let face_mult = if friendly_heads * 2 >= n_batch {
                    6_500i128
                } else {
                    11_500i128
                };
                let scaled = ((att_draw as i128) * face_mult) / 10_000;
                if def_has_hosp {
                    ((scaled * 6_500) / 10_000) as i64
                } else {
                    scaled as i64
                }
            }
        };

        let rem_ref = match side {
            BoardingSide::Attack => &mut camp.pd_remainder_att,
            BoardingSide::Defend => &mut camp.pd_remainder_def,
        };
        let dead_batch = compute_batch_pd_losses_with_world(Some(world), n_batch, d_batch, armor_tier, rem_ref);

        // Flatten all slices across waves in this batch so Largest Remainder is 100% split-invariant!
        let mut flat: Vec<(usize, OwnedGroundSlice)> = Vec::new();
        for (w_idx, w) in tier_waves.iter_mut().enumerate() {
            for sl in w.slices.drain(..) {
                if sl.heads > 0 {
                    flat.push((w_idx, sl));
                }
            }
        }
        flat.sort_by(|a, b| {
            a.1.owner_polity
                .cmp(&b.1.owner_polity)
                .then_with(|| a.1.origin_planet.cmp(&b.1.origin_planet))
                .then_with(|| a.1.unit_kind.cmp(&b.1.unit_kind))
                .then_with(|| a.1.custom_unit_id.cmp(&b.1.custom_unit_id))
                .then_with(|| a.1.is_non_human.cmp(&b.1.is_non_human))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();
        if dead_batch > 0 {
            let clamped = dead_batch.min(n_batch);
            let mut allocs: Vec<(usize, i64, i128)> = Vec::with_capacity(flat.len());
            let mut assigned = 0i64;
            for (f_idx, (_, sl)) in flat.iter().enumerate() {
                let num = (sl.heads as i128) * (clamped as i128);
                let floor_d = (num / (n_batch as i128)) as i64;
                let rem_v = num % (n_batch as i128);
                assigned += floor_d;
                allocs.push((f_idx, floor_d, rem_v));
            }
            let mut extra = clamped - assigned;
            allocs.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            for entry in &mut allocs {
                if extra <= 0 {
                    break;
                }
                if entry.1 < flat[entry.0].1.heads {
                    entry.1 += 1;
                    extra -= 1;
                }
            }
            for (f_idx, d, _) in allocs {
                if d <= 0 {
                    continue;
                }
                let take = flat[f_idx].1.heads.min(d);
                flat[f_idx].1.heads -= take;
                total_dead_all += take;
                if !flat[f_idx].1.is_non_human {
                    *origin_dead
                        .entry(flat[f_idx].1.origin_planet.clone())
                        .or_insert(0) += take;
                }
            }
        }
        for (orig_pl, dead) in origin_dead {
            force_transfer::deduct_origin_pool_casualties(world, &orig_pl, dead, false);
        }

        // Re-group surviving slices back onto their waves and land at each wave's legal exposed `entry_cell`
        for (w_idx, sl) in flat {
            if sl.heads > 0 {
                tier_waves[w_idx].slices.push(sl);
            }
        }

        for w in tier_waves {
            let landed_heads: i64 = w.slices.iter().map(|s| s.heads.max(0)).sum();
            if landed_heads <= 0 {
                continue;
            }
            // Enforce enclosed_core safety even if blueprint shifted
            let mut cell = w.entry_cell;
            if (graph.enclosed_core_mask & BoardingGraph::cell_bit(cell)) != 0
                || (graph.valid_cells_mask & BoardingGraph::cell_bit(cell)) == 0
            {
                cell = graph
                    .face_list
                    .first()
                    .map(|f| f.cell)
                    .unwrap_or(0);
            }
            match side {
                BoardingSide::Attack => {
                    let dst = camp.attacker_by_cell.entry(cell).or_default();
                    dst.extend(w.slices);
                    force_transfer::normalize_owned_slices(dst);
                    camp.entry_breach_cells.insert(cell);
                    camp.ext_waves_landed_att = camp.ext_waves_landed_att.saturating_add(1);
                    if camp.days_elapsed >= 1 && w.source_fleet_id != camp.attacker_fleet_id {
                        camp.mid_battle_arrival_waves = camp.mid_battle_arrival_waves.saturating_add(1);
                    }
                    if camp.phase == BoardingPhase::Approaching {
                        camp.phase = BoardingPhase::Established;
                    }
                    let disc = BoardingGraph::cell_bit(cell)
                        | (graph.adj_same_deck[cell as usize] & graph.valid_cells_mask);
                    ship_intel::record_combat_cell_discovery(
                        world,
                        &camp.attacker_polity,
                        &camp.target_ship_id,
                        disc,
                    );
                    camp.recent_corridor_events.push(format!(
                        "第{}日 · 【外舰增援着舱】攻方增援波次着陆 #{} 舱（生还 {} 人）",
                        camp.days_elapsed, cell, landed_heads
                    ));
                }
                BoardingSide::Defend => {
                    if target_uses_human {
                        let human_landed: Vec<OwnedGroundSlice> = w
                            .slices
                            .iter()
                            .filter(|s| !s.is_non_human && s.heads > 0)
                            .cloned()
                            .collect();
                        force_transfer::deposit_slices_onto_ship(
                            world,
                            &camp.target_ship_id,
                            human_landed,
                            false,
                        );
                    }
                    let dst = camp.defender_by_cell.entry(cell).or_default();
                    dst.extend(w.slices);
                    force_transfer::normalize_owned_slices(dst);
                    camp.ext_waves_landed_def = camp.ext_waves_landed_def.saturating_add(1);
                    camp.mid_battle_arrival_waves = camp.mid_battle_arrival_waves.saturating_add(1);
                    camp.recent_corridor_events.push(format!(
                        "第{}日 · 【友舰驰援登舱】守方援军着陆 #{} 舱（生还 {} 人）投入反击！",
                        camp.days_elapsed, cell, landed_heads
                    ));
                }
            }
        }
    }

    match side {
        BoardingSide::Attack => camp.attacker_casualties_total += total_dead_all,
        BoardingSide::Defend => camp.defender_military_casualties_total += total_dead_all,
    }
    total_dead_all
}

/// Choose 1–2 legal exposed entry breach cells (NEVER `enclosed_core_mask`!), prioritizing breached faces.
fn choose_graph_breach_entries(
    world: &WorldV2,
    target_ship_id: &str,
    graph: &BoardingGraph,
    legacy_topo: Option<&ResolvedShipTopology>,
) -> BTreeSet<u8> {
    if !world.assets.ship_deck_states.contains_key(target_ship_id) {
        if let Some(topo) = legacy_topo {
            let mut picked = choose_perimeter_breach_entries(world, topo);
            picked.retain(|&c| (graph.enclosed_core_mask & BoardingGraph::cell_bit(c)) == 0);
            if !picked.is_empty() {
                return picked;
            }
        }
    }

    let breached_cells: BTreeSet<u8> = world
        .assets
        .ship_deck_states
        .get(target_ship_id)
        .map(|rt| {
            let mut set: BTreeSet<u8> = rt.breached_entry_cells.iter().copied().collect();
            for (face, &hp) in &rt.face_hp_bp {
                if hp < 5_000 {
                    set.insert(face.cell);
                }
            }
            set
        })
        .unwrap_or_default();

    let g_base = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/base_score", 500) as i32;
    let g_breached = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/already_breached_bonus", 450) as i32;
    let g_open = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/open_mega_bay_bonus", 240) as i32;
    let g_hangar = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/hangar_bonus", 180) as i32;
    let g_non_obj = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/non_objective_bonus", 120) as i32;
    let g_barracks_pen = bd_world_i64(world, "compartment_topology/graph_breach_entry_weights/barracks_penalty", 140) as i32;

    let mut candidates: Vec<(i32, u8)> = Vec::new();
    for cid in 0..graph.cell_count {
        let bit = BoardingGraph::cell_bit(cid);
        if (graph.valid_cells_mask & bit) == 0
            || (graph.enclosed_core_mask & bit) != 0
            || (graph.boarding_entry_mask & bit) == 0
            || graph.cell_faces[cid as usize].is_empty()
        {
            continue;
        }
        let mut score = g_base;
        if breached_cells.contains(&cid) {
            score += g_breached;
        }
        if (graph.open_bay_mask & bit) != 0 {
            score += g_open;
        }
        if (graph.hangar_mask & bit) != 0 {
            score += g_hangar;
        }
        if (graph.citadel_mask & bit) == 0 && (graph.power_engine_mask() & bit) == 0 {
            score += g_non_obj;
        }
        if (graph.barracks_mask & bit) != 0 {
            score -= g_barracks_pen;
        }
        candidates.push((score, cid));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut picked = BTreeSet::new();
    for &(_, cid) in &candidates {
        if picked.len() >= 2 {
            break;
        }
        picked.insert(cid);
    }
    if picked.is_empty() {
        if let Some(f) = graph.face_list.first() {
            picked.insert(f.cell);
        }
    }
    picked
}

// ============================= 6. Authoritative Boarding Commands =============================

pub fn launch_marine_boarding_assault(
    world: &mut WorldV2,
    attacker_polity: &str,
    attacker_fleet_id: &str,
    target_ship_id: &str,
    enforce_lord_house_guard: bool,
) -> Result<String, CoreError> {
    let policy = boarding_policy(world, attacker_polity, target_ship_id, None)?;
    let already_sampled = world
        .assets
        .ship_deck_states
        .get(target_ship_id)
        .and_then(|rt| rt.alien_runtime.as_ref())
        .is_some_and(|ar| ar.sample_extracted);
    let default_plan = if policy.style == HullArchitectureStyle::VoidOrganism && already_sampled {
        BoardingMissionPlan::DestroyShip
    } else {
        policy
            .allowed_plans
            .first()
            .copied()
            .unwrap_or(BoardingMissionPlan::CaptureHull)
    };
    launch_boarding_assault_with_plan(
        world,
        attacker_polity,
        attacker_fleet_id,
        target_ship_id,
        default_plan,
        enforce_lord_house_guard,
    )
}

pub fn launch_boarding_assault_with_plan(
    world: &mut WorldV2,
    attacker_polity: &str,
    attacker_fleet_id: &str,
    target_ship_id: &str,
    mission_plan: BoardingMissionPlan,
    enforce_lord_house_guard: bool,
) -> Result<String, CoreError> {
    reconcile_or_migrate_ship_cohorts(world);

    let (fleet_name, fleet_sys, fleet_house, travel_left) = {
        let pol = world
            .polities
            .get(attacker_polity)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知政权: {attacker_polity}")))?;
        let flt = pol
            .fleets
            .get(attacker_fleet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到攻击舰队: {attacker_fleet_id}")))?;
        (
            flt.name.clone(),
            flt.system_id.clone(),
            flt.owner_house.clone(),
            flt.travel_days_left,
        )
    };

    if enforce_lord_house_guard && fleet_house.is_some() {
        return Err(CoreError::InvalidAction(
            "贵族私军舰队由世袭家族自主统辖，中央领主不可直接下达跳帮指令".into(),
        ));
    }
    if travel_left > 0 {
        return Err(CoreError::InvalidAction(
            "攻击舰队尚在星际跃迁途中，抵达目标星系后方可发起跳帮突击".into(),
        ));
    }
    if world.assets.active_boardings.contains_key(target_ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "目标巨舰 {target_ship_id} 已处于逐舱跳帮巷战中"
        )));
    }

    let (target_name, defender_polity) = {
        let target = world
            .assets
            .ships
            .get(target_ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标敌舰: {target_ship_id}")))?;
        if target.hp_milli <= 0 {
            return Err(CoreError::InvalidAction("目标舰船已沉毁，无法跳帮".into()));
        }
        let t_sys = ship_system_id(world, target_ship_id).ok_or_else(|| {
            CoreError::InvalidAction("目标舰船不在星系轨道内，无法接舷跳帮".into())
        })?;
        if t_sys != fleet_sys {
            return Err(CoreError::InvalidAction(format!(
                "攻击舰队位于 {fleet_sys}，目标敌舰位于 {t_sys}，必须在同一交战星系方可跳帮"
            )));
        }
        let def_pid = ship_affiliated_polity(world, target_ship_id).ok_or_else(|| {
            CoreError::InvalidAction("目标船只无敌对主权归属，不可发起战争跳帮".into())
        })?;
        (target.name.clone(), def_pid)
    };

    let att_caps = faction_combat_capabilities(attacker_polity);
    let def_caps = faction_combat_capabilities(&defender_polity);
    let _policy = boarding_policy(world, attacker_polity, target_ship_id, Some(mission_plan))?;
    if defender_polity == attacker_polity {
        return Err(CoreError::InvalidAction("不可对本国舰艇发起跳帮突击".into()));
    }
    if !polities_at_war(world, attacker_polity, &defender_polity) {
        return Err(CoreError::InvalidAction(format!(
            "{attacker_polity} 与 {defender_polity} 当前未处于战争状态，不可发起跳帮夺舰"
        )));
    }

    // 3-Layer qualification: Layer 1 (compromised) OR Layer 2 (force-entry with hangar/dock rack or wild specialist)
    let (breach_reason, is_force_entry) =
        if let Some(reason) = check_target_compromised_for_boarding(world, target_ship_id) {
            (reason, false)
        } else if let Some(fe_reason) =
            check_fleet_force_entry_capability(world, attacker_polity, attacker_fleet_id, &fleet_sys)
        {
            (fe_reason, true)
        } else {
            return Err(CoreError::InvalidAction(format!(
                "目标「{target_name}」外层装甲与近防网尚完好（需打至 HP ≤ 85%、击穿护盾/近防/推进、陷入炮击跳弹僵局，或出动配备突击艇机库/外挂小艇坞的舰队强行破舱）"
            )));
        };

    let graph = resolve_ship_boarding_graph(world, target_ship_id)
        .ok_or_else(|| CoreError::InvalidAction("无法解析目标舰船三维舱室拓扑".into()))?;
    let legacy_topo = build_ship_topology(world, target_ship_id);

    let carrier_ships =
        fleet_ships_in_system(world, attacker_polity, attacker_fleet_id, &fleet_sys);
    if carrier_ships.is_empty() {
        return Err(CoreError::InvalidAction("攻击舰队在目标星系无可用完好舰船".into()));
    }

    // Detach Wave 1 slices atomically (human -> zero-drift detach; wild -> non-human slices!)
    let (mut wave1_slices, shuttle_hangars, att_has_hospital) = if att_caps.uses_human_population {
        let pre_marines = ensure_fleet_boarding_marines_ready(
            world,
            attacker_polity,
            attacker_fleet_id,
            &fleet_sys,
        )?;
        if pre_marines <= 0 {
            return Err(CoreError::InvalidAction(format!(
                "舰队「{fleet_name}」未搭载舰载陆战队且无可抽调突击水兵，无法发起跳帮战"
            )));
        }
        let (_, hangars, has_hosp) =
            fleet_marine_and_shuttle_stats(world, attacker_polity, attacker_fleet_id, &fleet_sys);
        let detached = force_transfer::detach_ship_slices_for_boarding(
            world,
            attacker_polity,
            &carrier_ships,
            None,
            pre_marines,
            true,
        );
        (detached, hangars, has_hosp)
    } else {
        let wkind = WildFactionKind::parse_id(attacker_polity)?;
        (
            wild_boarding_wave_slices_from_ships(world, wkind, &carrier_ships, Some(18_000)),
            2,
            false,
        )
    };

    let pre_heads: i64 = wave1_slices.iter().map(|s| s.heads.max(0)).sum();
    if pre_heads <= 0 {
        return Err(CoreError::InvalidAction("无有效可投入跳帮的廊道战斗单位".into()));
    }

    // Wave 1 Split-Invariant Batch PD Interception (`0` drift!)
    let armor_tier = if att_caps.uses_human_population {
        ship_shuttle_armor_tier(world, &carrier_ships)
    } else {
        3
    };
    let mut raw_pd = ship_outer_pd_rating(world, target_ship_id);
    if is_force_entry {
        let fe_mult = bd_world_i64(world, "shuttle_and_pd/force_entry_pd_mult_bp", 15_000) as i128;
        let fe_min = bd_world_i64(world, "shuttle_and_pd/force_entry_pd_min", 180) as i128;
        raw_pd = ((raw_pd as i128 * fe_mult) / 10_000).max(fe_min) as i64;
    }
    if att_has_hospital {
        let hosp_pd = bd_world_i64(world, "shuttle_and_pd/shuttle_hospital_pd_mult_bp", 6_500);
        raw_pd = (raw_pd * hosp_pd) / 10_000;
    }
    let mut pd_rem_att = 0u32;
    let planned_launch_loss = compute_batch_pd_losses_with_world(
        Some(world),
        pre_heads,
        raw_pd,
        armor_tier,
        &mut pd_rem_att,
    )
    .min((pre_heads - 1).max(0));
    let launch_losses = force_transfer::apply_batch_casualties_largest_remainder(
        world,
        &mut wave1_slices,
        planned_launch_loss,
        false,
    );
    let surviving_marines: i64 = wave1_slices.iter().map(|s| s.heads.max(0)).sum();
    if surviving_marines <= 0 {
        force_transfer::return_detached_slices_safely(
            world,
            &fleet_sys,
            carrier_ships.first().map(|s| s.as_str()),
            wave1_slices,
            false,
        );
        return Err(CoreError::InvalidAction(
            "突击登陆波次在接舷防空火力下全军覆没，未能建立登舰立足点".into(),
        ));
    }

    let ins_base = bd_world_i64(world, "shuttle_and_pd/insertion_speed_base_bp", 10_000) as u32;
    let ins_per_h = bd_world_i64(world, "shuttle_and_pd/insertion_speed_per_hangar_bp", 3_500) as u32;
    let ins_cap = bd_world_i64(world, "shuttle_and_pd/insertion_speed_cap_bp", 20_500) as u32;
    let insertion_speed_mult_bp: u32 =
        (ins_base + (shuttle_hangars as u32) * ins_per_h).min(ins_cap);
    let entry_cells =
        choose_graph_breach_entries(world, target_ship_id, &graph, legacy_topo.as_ref());

    let mut seized_cells = BTreeSet::new();
    let mut depressurized_cells = BTreeSet::new();
    let mut cell_progress_bp = BTreeMap::new();
    let mut corridor_events = Vec::new();
    let mut def_civ_shock_dead: i64 = 0;

    let bh_per_h = bd_world_i64(world, "shuttle_and_pd/beachhead_hangar_bonus_bp", 1_100) as u16;
    let bh_cap = bd_world_i64(world, "shuttle_and_pd/beachhead_hangar_bonus_cap_bp", 2_600) as u16;
    let bh_open_init = bd_world_i64(world, "shuttle_and_pd/beachhead_open_bay_init_bp", 4_800) as u16;
    let bh_open_cap = bd_world_i64(world, "shuttle_and_pd/beachhead_open_bay_cap_bp", 8_500) as u16;
    let bh_honey_init = bd_world_i64(world, "shuttle_and_pd/beachhead_honeycomb_init_bp", 1_800) as u16;
    let bh_std_init = bd_world_i64(world, "shuttle_and_pd/beachhead_std_init_bp", 3_200) as u16;
    let bh_std_cap = bd_world_i64(world, "shuttle_and_pd/beachhead_std_cap_bp", 7_200) as u16;
    let hosp_mort_bp = bd_world_i64(world, "shuttle_and_pd/hospital_mortality_mult_bp", 6_000) as i128;
    let civ_shock_bp = bd_world_i64(world, "shuttle_and_pd/open_bay_breach_civ_shock_bp", 180) as i128;

    let shuttle_beachhead_bonus: u16 = (shuttle_hangars as u16).saturating_mul(bh_per_h).min(bh_cap);
    let def_has_hosp = ship_has_active_hospital(world, target_ship_id, None);
    for &cid in &entry_cells {
        let bit = BoardingGraph::cell_bit(cid);
        let is_legacy_empty = legacy_topo
            .as_ref()
            .and_then(|t| t.cells.get(cid as usize))
            .is_some_and(|c| c.shell.is_none())
            && !world.assets.ship_deck_states.contains_key(target_ship_id);

        if is_legacy_empty {
            cell_progress_bp.insert(cid, 10_000);
            seized_cells.insert(cid);
            corridor_events.push(format!("破口直入无防护骨架走廊 #{}，突击队零阻力建立桥头堡！", cid));
        } else if (graph.open_bay_mask & bit) != 0 {
            cell_progress_bp.insert(cid, (bh_open_init + shuttle_beachhead_bonus).min(bh_open_cap));
            let newly_dep = if let Some(ref topo) = legacy_topo {
                mark_open_megabay_depressurization(topo, cid, &mut depressurized_cells)
            } else {
                depressurized_cells.insert(cid)
            };
            if newly_dep {
                corridor_events.push(format!("#{} 通高大舱破口整舱失压，内部无掩体暴露！", cid));
                if def_caps.uses_human_population
                    && (graph.civilian_accessible_mask & bit) != 0
                {
                    let civ_onboard =
                        count_ship_role_persons(world, target_ship_id, ShipCohortRole::Civilian)
                            + count_ship_role_persons(
                                world,
                                target_ship_id,
                                ShipCohortRole::Passenger,
                            );
                    if civ_onboard > 0 {
                        let def_med_bp: i128 = if def_has_hosp { hosp_mort_bp } else { 10_000 };
                        let shock = round_div_i128(
                            (civ_onboard as i128) * civ_shock_bp * def_med_bp,
                            10_000 * 10_000,
                        )
                        .max(1) as i64;
                        def_civ_shock_dead += apply_role_scoped_casualties(
                            world,
                            target_ship_id,
                            shock,
                            |r| matches!(r, ShipCohortRole::Civilian | ShipCohortRole::Passenger),
                        )?;
                    }
                }
            }
        } else if (graph.honeycomb_mask & bit) != 0 {
            cell_progress_bp.insert(cid, bh_honey_init);
            corridor_events.push(format!("#{} 蜂窝隔舱防爆闸门自动闭锁，守军依托承重隔墙阻击！", cid));
        } else {
            cell_progress_bp.insert(cid, (bh_std_init + shuttle_beachhead_bonus).min(bh_std_cap));
            corridor_events.push(format!("突击艇强行破拆 #{} 外舷接舷气闸建立桥头堡。", cid));
        }
    }

    // Place Wave 1 attacker slices spatially into legal exposed entry cells (`0` drift!)
    let entry_weights: Vec<(u8, i64)> = entry_cells.iter().map(|&c| (c, 10)).collect();
    let attacker_by_cell = distribute_slices_across_weighted_cells(wave1_slices, &entry_weights);
    let defender_by_cell = populate_initial_defender_by_cell(
        world,
        target_ship_id,
        &defender_polity,
        &graph,
        &entry_cells,
    );
    let def_mil_initial: i64 = defender_by_cell
        .values()
        .flat_map(|v| v.iter())
        .map(|s| s.heads.max(0))
        .sum();

    // Record initial breach discovery in ship interior intel (strictly entry + 1-hop active neighbors!)
    let (init_rift_phase, _) = graph.rift_phase_at_day_with_luts(world.luts(), world.clock.day);
    let mut init_disc = 0u64;
    for &cid in &entry_cells {
        let nbrs = if graph.architecture_style == HullArchitectureStyle::ImperialModular {
            graph.adj_same_deck[cid as usize]
        } else {
            graph.active_neighbors(cid, init_rift_phase, &[], false)
        };
        init_disc |= BoardingGraph::cell_bit(cid) | (nbrs & graph.valid_cells_mask);
    }
    ship_intel::record_combat_cell_discovery(world, attacker_polity, target_ship_id, init_disc);

    let bridge_objective_cells: BTreeSet<u8> =
        BoardingGraph::mask_to_cells(graph.citadel_mask).into_iter().collect();
    let reactor_objective_cells: BTreeSet<u8> =
        BoardingGraph::mask_to_cells(graph.power_engine_mask()).into_iter().collect();

    let mut init_breach_openness_bp = BTreeMap::new();
    if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
        for &cid in &entry_cells {
            init_breach_openness_bp.insert(cid, 10_000u16);
        }
    }
    let mut init_blocked_edge_hp = BTreeMap::new();
    for &edge in &graph.blocked_edges {
        init_blocked_edge_hp.insert(edge, 10_000u16);
    }
    let (init_rift_phase, _) = graph.rift_phase_at_day_with_luts(world.luts(), world.clock.day);

    let campaign_id = world.ids.alloc("board");
    let mut campaign = ShipBoardingCampaign {
        campaign_id,
        target_ship_id: target_ship_id.to_string(),
        attacker_polity: attacker_polity.to_string(),
        attacker_fleet_id: attacker_fleet_id.to_string(),
        defender_polity: defender_polity.clone(),
        system_id: fleet_sys.clone(),
        started_day: world.clock.day,
        days_elapsed: 0,
        initial_attacker_marines: surviving_marines,
        initial_defender_military: def_mil_initial,
        shuttle_hangar_count: shuttle_hangars,
        insertion_speed_mult_bp,
        launch_losses_suffered: launch_losses,
        attacker_casualties_total: launch_losses,
        defender_military_casualties_total: 0,
        defender_civilian_casualties_total: def_civ_shock_dead,
        entry_breach_cells: entry_cells,
        seized_cells,
        contested_cells: BTreeSet::new(),
        depressurized_cells,
        cell_progress_bp,
        bridge_objective_cells,
        reactor_objective_cells,
        keyframe_alert_pending: true,
        recent_corridor_events: corridor_events,
        phase: BoardingPhase::Established,
        mission_plan,
        doctrine: BoardingDoctrineSet::default(),
        pending_waves: Vec::new(),
        attacker_by_cell,
        defender_by_cell,
        sealed_cells: BTreeSet::new(),
        seal_core_days_left: 0,
        vent_cooldown_days_left: 0,
        seal_cooldown_days_left: 0,
        support_requests: Vec::new(),
        hold_objectives_days: 0,
        stall_days: 0,
        max_duration_days: chassis_max_duration_days_for_world(world, graph.chassis),
        pd_remainder_att: pd_rem_att,
        pd_remainder_def: 0,
        sabotage_rig_days: 0,
        scuttle_fuse_days: None,
        demo_fuse_days: None,
        suppression_days_used: 0,
        ext_waves_landed_att: 0,
        ext_waves_landed_def: 0,
        mid_battle_arrival_waves: 0,
        uses_3d_multideck: world.assets.ship_deck_states.contains_key(target_ship_id),
        att_cell_rem: BTreeMap::new(),
        def_cell_rem: BTreeMap::new(),
        breach_openness_bp: init_breach_openness_bp,
        blocked_edge_hp_bp: init_blocked_edge_hp,
        breached_blocked_edges: Vec::new(),
        immune_escalation_bp: 0,
        current_rift_phase: init_rift_phase,
        unit_hazard_rem: BTreeMap::new(),
        custom_unit_hazard_rem: BTreeMap::new(),
        active_unit_bits: sc_v2_data::types::UnitBitSet::EMPTY,
    };
    recompute_contested_frontline_graph(&graph, &mut campaign);

    let sys_name = world
        .galaxy
        .systems
        .get(&fleet_sys)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| fleet_sys.clone());
    let att_pol_name = world
        .polities
        .get(attacker_polity)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| attacker_polity.to_string());

    let alert_msg = format!(
        "【跳帮警报】{att_pol_name}「{fleet_name}」在 {sys_name} 趁敌舰「{target_name}」{breach_reason}，按「{}」计划投送 {surviving_marines} 名突击兵（突击艇机库 ×{shuttle_hangars}，接舷战损 {launch_losses} 人）破舱登舰展开三维多甲板巷战！",
        mission_plan.label_zh()
    );

    world
        .assets
        .ship_chronicles
        .entry(target_ship_id.to_string())
        .or_default()
        .push(format!("{} · {alert_msg}", world.clock.format_date()));
    world
        .assets
        .active_boardings
        .insert(target_ship_id.to_string(), campaign);

    Ok(alert_msg)
}

/// Wild Faction asymmetric boarding assault (`Ironfang` / `Starweave` / `Silicant` / `Inversewake`)
/// using 100% non-human slices (`is_non_human = true`, zero human `OriginCohort` touch!).
pub fn launch_wild_boarding_assault(
    world: &mut WorldV2,
    wild_polity_id: &str,
    wild_fleet_id: &str,
    target_ship_id: &str,
    plan: BoardingMissionPlan,
) -> Result<String, CoreError> {
    if !is_wild_faction_polity(wild_polity_id) {
        return Err(CoreError::InvalidAction(format!(
            "非野生阵营不可调用 launch_wild_boarding_assault: {wild_polity_id}"
        )));
    }
    launch_boarding_assault_with_plan(
        world,
        wild_polity_id,
        wild_fleet_id,
        target_ship_id,
        plan,
        false,
    )
}

/// Authoritative Command: `SetShipBoardingDoctrine` (strictly XOR `fleet_id ^ ship_id`, Codex M7).
pub fn set_ship_boarding_doctrine(
    world: &mut WorldV2,
    polity_id: &str,
    fleet_id: Option<&str>,
    ship_id: Option<&str>,
    doctrine: BoardingDoctrineSet,
    enforce_lord_house_guard: bool,
) -> Result<String, CoreError> {
    if fleet_id.is_some() == ship_id.is_some() {
        return Err(CoreError::InvalidAction(
            "跳帮条令必须且仅可二选一指定 fleet_id 或 ship_id（严禁同时指定或同时为空）".into(),
        ));
    }

    let mut updated = 0usize;
    if let Some(fid) = fleet_id {
        let (fleet_name, ship_ids, is_house) = {
            let pol = world
                .polities
                .get(polity_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("未知政权: {polity_id}")))?;
            let flt = pol
                .fleets
                .get(fid)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰队: {fid}")))?;
            (flt.name.clone(), flt.ship_ids.clone(), flt.owner_house.is_some())
        };
        if enforce_lord_house_guard && is_house {
            return Err(CoreError::InvalidAction(
                "贵族私军舰队跳帮条令由其世袭家族自主决定".into(),
            ));
        }
        let ship_set: BTreeSet<ShipId> = ship_ids.into_iter().collect();
        for camp in world.assets.active_boardings.values_mut() {
            let mut touched = false;
            if camp.attacker_polity == polity_id && camp.attacker_fleet_id == fid {
                camp.doctrine.ext_offense = doctrine.ext_offense;
                camp.doctrine.int_offense = doctrine.int_offense;
                touched = true;
            }
            if camp.defender_polity == polity_id && ship_set.contains(&camp.target_ship_id) {
                camp.doctrine.ext_defense = doctrine.ext_defense;
                camp.doctrine.int_defense = doctrine.int_defense;
                touched = true;
            }
            if touched {
                updated += 1;
            }
        }
        Ok(format!(
            "已更新舰队「{fleet_name}」跳帮条令（即时同步至 {updated} 场进行中的跳帮战）"
        ))
    } else if let Some(sid) = ship_id {
        let ship_name = world
            .assets
            .ships
            .get(sid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {sid}")))?
            .name
            .clone();
        let aff = ship_affiliated_polity(world, sid);
        let in_camp = world
            .assets
            .active_boardings
            .get(sid)
            .is_some_and(|c| c.attacker_polity == polity_id || c.defender_polity == polity_id);
        if aff.as_deref() != Some(polity_id) && !in_camp {
            return Err(CoreError::InvalidAction(format!(
                "政权 {polity_id} 无权修改舰船「{ship_name}」的跳帮条令"
            )));
        }
        if let Some(camp) = world.assets.active_boardings.get_mut(sid) {
            if camp.attacker_polity == polity_id {
                camp.doctrine.ext_offense = doctrine.ext_offense;
                camp.doctrine.int_offense = doctrine.int_offense;
                updated += 1;
            }
            if camp.defender_polity == polity_id {
                camp.doctrine.ext_defense = doctrine.ext_defense;
                camp.doctrine.int_defense = doctrine.int_defense;
                updated += 1;
            }
        }
        Ok(format!(
            "已更新舰船「{ship_name}」跳帮作战条令（生效战局: {updated}）"
        ))
    } else {
        unreachable!()
    }
}

/// Authoritative Command: `RequestBoardingSupport` (broadcasts distress without ever auto-conscripting allies).
pub fn request_boarding_support(
    world: &mut WorldV2,
    polity_id: &str,
    campaign_id: &str,
    target_ship_id: &str,
    side: BoardingSide,
    desired_heads: i64,
    expiry_day: u64,
) -> Result<String, CoreError> {
    if desired_heads <= 0 {
        return Err(CoreError::InvalidAction("请求增援兵力必须大于 0".into()));
    }
    let today = world.clock.day;
    let eff_expiry = expiry_day.max(today + 1);
    let camp_snap = world
        .assets
        .active_boardings
        .get(target_ship_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("目标舰 {target_ship_id} 无活跃跳帮战")))?;
    if camp_snap.campaign_id != campaign_id {
        return Err(CoreError::InvalidAction(format!(
            "跳帮战役编号不匹配: 期望 {}，收到 {campaign_id}",
            camp_snap.campaign_id
        )));
    }
    if camp_snap.phase == BoardingPhase::Closed {
        return Err(CoreError::InvalidAction("该跳帮战已结束".into()));
    }
    if !can_polity_join_boarding_side(world, polity_id, &camp_snap, side) {
        return Err(CoreError::InvalidAction(
            "仅本方政权或正式同盟交战方可为该阵营发布跳帮增援请求".into(),
        ));
    }

    if let Some(camp) = world.assets.active_boardings.get_mut(target_ship_id) {
        camp.support_requests
            .retain(|r| r.expiry_day >= today && !(r.requester_polity == polity_id && r.side == side));
        camp.support_requests.push(BoardingSupportRequest {
            requester_polity: polity_id.to_string(),
            side,
            desired_heads,
            expiry_day: eff_expiry,
        });
        if camp.support_requests.len() > 8 {
            let drop_n = camp.support_requests.len() - 8;
            camp.support_requests.drain(0..drop_n);
        }
    }
    Ok(format!(
        "已就目标舰 {target_ship_id} 发布跳帮驰援求救信号（需求 {desired_heads} 人，有效期至第 {eff_expiry} 日；友军是否出兵由其自主裁决）"
    ))
}

/// Authoritative Command: `DispatchBoardingWave` — live external ship reinforcement waves (both Attack & Defend!).
/// Enforces Codex M2 strict military alliance auth, per-ship daily launch cap, per-face `3_000/day` cap,
/// zero enclosed-core direct entry, and atomic zero-drift slice detachment into `camp.pending_waves`.
pub fn dispatch_boarding_wave(
    world: &mut WorldV2,
    actor_polity: &str,
    campaign_id: &str,
    target_ship_id: &str,
    source_fleet_id: &str,
    source_ship_id: Option<&str>,
    side: BoardingSide,
    unit_kind: Option<&str>,
    heads: i64,
    entry_face_idx: Option<u8>,
    enforce_lord_house_guard: bool,
) -> Result<String, CoreError> {
    if heads <= 0 {
        return Err(CoreError::InvalidAction("派遣跳帮增援人数必须大于 0".into()));
    }
    let actor_caps = faction_combat_capabilities(actor_polity);
    if !actor_caps.can_board {
        return Err(CoreError::InvalidAction("该阵营不支持接舷跳帮增援波次".into()));
    }
    reconcile_or_migrate_ship_cohorts(world);

    let camp_snap = world
        .assets
        .active_boardings
        .get(target_ship_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("目标舰 {target_ship_id} 当前无进行中的跳帮战")))?;
    if camp_snap.campaign_id != campaign_id {
        return Err(CoreError::InvalidAction(format!(
            "跳帮战役编号不匹配: 期望 {}，收到 {campaign_id}",
            camp_snap.campaign_id
        )));
    }
    if camp_snap.phase == BoardingPhase::Closed {
        return Err(CoreError::InvalidAction("该跳帮战役已关闭".into()));
    }
    if !world
        .assets
        .ships
        .get(target_ship_id)
        .is_some_and(|s| s.hp_milli > 0)
    {
        return Err(CoreError::InvalidAction("目标舰已沉毁".into()));
    }
    if !can_polity_join_boarding_side(world, actor_polity, &camp_snap, side) {
        return Err(CoreError::InvalidAction(
            "无权向该跳帮阵营派遣增援：仅限主战方或对敌宣战的正式同盟方（单纯商约不可派兵，敌对第三方严禁劫持战局）".into(),
        ));
    }

    let (fleet_name, flt_sys, flt_house, flt_travel, flt_ships) = {
        let pol = world
            .polities
            .get(actor_polity)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知政权: {actor_polity}")))?;
        let flt = pol
            .fleets
            .get(source_fleet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到增援舰队: {source_fleet_id}")))?;
        (
            flt.name.clone(),
            flt.system_id.clone(),
            flt.owner_house.clone(),
            flt.travel_days_left,
            flt.ship_ids.clone(),
        )
    };
    if enforce_lord_house_guard && flt_house.is_some() {
        return Err(CoreError::InvalidAction("贵族私军舰队不可由中央领主直接调遣增援".into()));
    }
    if flt_travel > 0 {
        return Err(CoreError::InvalidAction("增援舰队尚在跃迁途中，抵达目标星系后方可接驳增援".into()));
    }
    if flt_sys != camp_snap.system_id {
        return Err(CoreError::InvalidAction(format!(
            "增援舰队位于 {flt_sys}，必须与跳帮战所在星系 {} 一致",
            camp_snap.system_id
        )));
    }

    let source_ship_ids: Vec<ShipId> = if let Some(ssid) = source_ship_id {
        if ssid == target_ship_id {
            return Err(CoreError::InvalidAction("不可从被跳帮的目标舰自身向外发射增援波次".into()));
        }
        if !flt_ships.iter().any(|x| x == ssid) {
            return Err(CoreError::InvalidAction(format!(
                "舰船 {ssid} 不属于增援舰队 {source_fleet_id}"
            )));
        }
        if !world.assets.ships.get(ssid).is_some_and(|s| s.hp_milli > 0) {
            return Err(CoreError::InvalidAction(format!("增援发射舰 {ssid} 已沉毁")));
        }
        vec![ssid.to_string()]
    } else {
        flt_ships
            .into_iter()
            .filter(|sid| {
                sid != target_ship_id
                    && !world.assets.active_boardings.contains_key(sid)
                    && world.assets.ships.get(sid).is_some_and(|s| {
                        s.hp_milli > 0
                            && ship_system_id(world, &s.id).as_deref()
                                == Some(camp_snap.system_id.as_str())
                    })
            })
            .collect()
    };
    if source_ship_ids.is_empty() {
        return Err(CoreError::InvalidAction("该舰队在交战星系无可用的外部接驳发射舰".into()));
    }

    let parsed_unit_id: Option<String> = match unit_kind {
        Some(s) if !s.trim().is_empty() => {
            let data = ground_warfare::world_data_arc(world);
            let (_, _, def) = ground_warfare::resolve_ground_unit_id(&data, s)?;
            if !def.corridor_deployable {
                return Err(CoreError::InvalidAction(format!(
                    "兵种「{}」为重型地表载具，无法进入舰内廊道执行跳帮增援",
                    def.label_zh
                )));
            }
            Some(def.id.clone())
        }
        _ => None,
    };

    let arrival_day = world.clock.day + 1;
    // Enforce per-ship daily launch cap (`2_500 * hangars + 1_200 * dock_racks + 400`) across all queued waves!
    let mut already_launched_by_ship: BTreeMap<ShipId, i64> = BTreeMap::new();
    for c in world.assets.active_boardings.values() {
        for w in &c.pending_waves {
            if w.arrival_day == arrival_day {
                if let Some(ref ssid) = w.source_ship_id {
                    let h: i64 = w.slices.iter().map(|s| s.heads.max(0)).sum();
                    *already_launched_by_ship.entry(ssid.clone()).or_insert(0) += h;
                }
            }
        }
    }
    let mut rem_launch_cap_total = 0i64;
    let mut eligible_ships: Vec<ShipId> = Vec::new();
    for sid in &source_ship_ids {
        let cap = ship_daily_boarding_launch_cap(world, sid);
        let used = already_launched_by_ship.get(sid).copied().unwrap_or(0);
        let rem = (cap - used).max(0);
        if rem > 0 {
            rem_launch_cap_total += rem;
            eligible_ships.push(sid.clone());
        }
    }
    if rem_launch_cap_total <= 0 {
        return Err(CoreError::InvalidAction(
            "来源舰船今日接驳突击舱发射运力上限已耗尽，请明日再投送".into(),
        ));
    }

    let graph = resolve_ship_boarding_graph(world, target_ship_id)
        .ok_or_else(|| CoreError::InvalidAction("无法解析目标舰三维甲板拓扑".into()))?;

    // Resolve legal exposed entry face & cell (NEVER `enclosed_core`!) + per-face `3_000/day` cap
    let face_used_today = |f_idx: Option<u8>, c_id: u8| -> i64 {
        camp_snap
            .pending_waves
            .iter()
            .filter(|w| {
                w.arrival_day == arrival_day
                    && (w.entry_face_idx == f_idx || (f_idx.is_none() && w.entry_cell == c_id))
            })
            .flat_map(|w| w.slices.iter())
            .map(|s| s.heads.max(0))
            .sum()
    };

    let face_daily_cap = bd_world_i64(world, "shuttle_and_pd/face_daily_cap_heads", 3_000).max(1);
    let (chosen_cell, chosen_face_idx, rem_face_cap): (u8, Option<u8>, i64) =
        if let Some(f_idx) = entry_face_idx {
            let Some(cid) = graph.face_idx_to_cell(f_idx) else {
                return Err(CoreError::InvalidAction(format!(
                    "指定外舷接驳面索引 #{f_idx} 无效（超出外露面范围 {}）",
                    graph.face_list.len()
                )));
            };
            let bit = BoardingGraph::cell_bit(cid);
            if (graph.enclosed_core_mask & bit) != 0 || (graph.valid_cells_mask & bit) == 0 {
                return Err(CoreError::InvalidAction(format!(
                    "舱室 #{cid} 为全封闭内夹核心格，严禁外部接驳直插"
                )));
            }
            let used = face_used_today(Some(f_idx), cid);
            let rem = (face_daily_cap - used).max(0);
            if rem <= 0 {
                return Err(CoreError::InvalidAction(format!(
                    "外舷接驳面 #{f_idx}（舱室 #{cid}）今日 {face_daily_cap} 人吞吐上限已满"
                )));
            }
            (cid, Some(f_idx), rem)
        } else {
            let mut candidates: Vec<(i32, u8, u8, i64)> = Vec::new();
            for (fi_usize, face) in graph.face_list.iter().enumerate() {
                let fi = fi_usize as u8;
                let cid = face.cell;
                let bit = BoardingGraph::cell_bit(cid);
                if (graph.enclosed_core_mask & bit) != 0 || (graph.valid_cells_mask & bit) == 0 {
                    continue;
                }
                let rem = (face_daily_cap - face_used_today(Some(fi), cid)).max(0);
                if rem <= 0 {
                    continue;
                }
                let score = match side {
                    BoardingSide::Attack => {
                        if camp_snap.seized_cells.contains(&cid) {
                            1_000
                        } else if camp_snap.entry_breach_cells.contains(&cid) {
                            900
                        } else if camp_snap.contested_cells.contains(&cid) {
                            750
                        } else {
                            400
                        }
                    }
                    BoardingSide::Defend => {
                        if !camp_snap.seized_cells.contains(&cid)
                            && !camp_snap.contested_cells.contains(&cid)
                        {
                            // Prefer intact friendly airlock adjacent to contested frontline!
                            let adj_front = (graph.active_neighbors(
                                cid,
                                camp_snap.current_rift_phase,
                                &camp_snap.breached_blocked_edges,
                                false,
                            ) & mask_from_cell_set(&camp_snap.contested_cells))
                                != 0;
                            if adj_front { 1_050 } else { 850 }
                        } else {
                            350 // Reverse counter-breach fallback
                        }
                    }
                };
                candidates.push((score, cid, fi, rem));
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
            let Some(&(_, cid, fi, rem)) = candidates.first() else {
                return Err(CoreError::InvalidAction(
                    "目标舰所有合法外舷接驳面今日吞吐均已达上限".into(),
                ));
            };
            (cid, Some(fi), rem)
        };

    let eff_heads = heads.min(rem_launch_cap_total).min(rem_face_cap);
    if eff_heads <= 0 {
        return Err(CoreError::InvalidAction("当前可用发射/接驳运力不足".into()));
    }

    let armor_tier = if actor_caps.uses_human_population {
        ship_shuttle_armor_tier(world, &eligible_ships)
    } else {
        3
    };

    let detached = if actor_caps.uses_human_population {
        force_transfer::detach_ship_slices_for_boarding_by_id(
            world,
            actor_polity,
            &eligible_ships,
            parsed_unit_id.as_deref(),
            eff_heads,
            true,
        )
    } else {
        let wkind = WildFactionKind::parse_id(actor_polity)?;
        wild_boarding_wave_slices_from_ships(world, wkind, &eligible_ships, Some(eff_heads))
    };
    let actual_heads: i64 = detached.iter().map(|s| s.heads.max(0)).sum();
    if actual_heads <= 0 {
        return Err(CoreError::InvalidAction(format!(
            "舰队「{fleet_name}」无可抽调的廊道陆战队或富余突击舰员"
        )));
    }

    let wave_id = world.ids.alloc("bwave");
    let chosen_src_ship = source_ship_id
        .map(str::to_string)
        .or_else(|| eligible_ships.first().cloned());
    if let Some(camp) = world.assets.active_boardings.get_mut(target_ship_id) {
        camp.pending_waves.push(BoardingWaveTransit {
            wave_id: wave_id.clone(),
            side,
            sender_polity: actor_polity.to_string(),
            source_fleet_id: source_fleet_id.to_string(),
            source_ship_id: chosen_src_ship,
            entry_cell: chosen_cell,
            entry_face_idx: chosen_face_idx,
            arrival_day,
            armor_tier,
            slices: detached,
        });
        let side_zh = match side {
            BoardingSide::Attack => "攻方",
            BoardingSide::Defend => "守方",
        };
        camp.recent_corridor_events.push(format!(
            "第{}日 · 舰队「{fleet_name}」发射 {side_zh}外舰增援波次（{actual_heads} 人 -> #{} 舱，明日接驳着陆）",
            camp.days_elapsed, chosen_cell
        ));
    }

    Ok(format!(
        "已从舰队「{fleet_name}」调派 {actual_heads} 名跳帮增援（波次 {wave_id}，目标 #{} 舱，装甲等级 T{armor_tier}，将于第 {arrival_day} 日经合并近防拦截后着舱）",
        chosen_cell
    ))
}

/// Authoritative Command: `TriggerBoardingEmergency` (defender-only: `VentFrontline`, `SealCore`, `ScuttleCharge`).
pub fn trigger_boarding_emergency(
    world: &mut WorldV2,
    polity_id: &str,
    campaign_id: &str,
    target_ship_id: &str,
    action: BoardingEmergencyAction,
    deck_z: Option<i8>,
) -> Result<String, CoreError> {
    let camp_snap = world
        .assets
        .active_boardings
        .get(target_ship_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("目标舰 {target_ship_id} 无活跃跳帮战")))?;
    if camp_snap.campaign_id != campaign_id {
        return Err(CoreError::InvalidAction(format!(
            "跳帮战役编号不匹配: 期望 {}，收到 {campaign_id}",
            camp_snap.campaign_id
        )));
    }
    if camp_snap.phase == BoardingPhase::Closed {
        return Err(CoreError::InvalidAction("该跳帮战已结束".into()));
    }
    if camp_snap.defender_polity != polity_id {
        return Err(CoreError::InvalidAction(
            "仅被跳帮舰船守方政权可执行舱内应急处置（抽真空 / 封锁核心 / 启动自毁引信）".into(),
        ));
    }

    let graph = resolve_ship_boarding_graph(world, target_ship_id)
        .ok_or_else(|| CoreError::InvalidAction("无法解析目标舰拓扑".into()))?;
    let (
        vent_max_cells,
        vent_supply_cost_bp,
        vent_disable_days,
        vent_cooldown_days,
        seal_core_duration_days,
        seal_core_cooldown_days,
        scuttle_fuse_days,
        scuttle_eligible,
    ) = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let total_cells = i64::from(graph.cell_count.max(1));
        let seized_cells = camp_snap.seized_cells.len() as i64;
        let hold_days = camp_snap.hold_objectives_days;
        let vent_max_cells =
            bd_world_i64(world, "emergency_actions/vent_max_cells", 3).max(1) as usize;
        let vent_supply_cost_bp =
            bd_world_i64(world, "emergency_actions/vent_supply_cost_bp", 500).max(0) as u32;
        let vent_disable_days =
            bd_world_i64(world, "emergency_actions/vent_disable_days", 10).max(0) as u8;
        let vent_cooldown_days =
            bd_world_i64(world, "emergency_actions/vent_cooldown_days", 12).max(0) as u8;
        let seal_core_duration_days =
            bd_world_i64(world, "emergency_actions/seal_core_duration_days", 3).max(0) as u8;
        let seal_core_cooldown_days =
            bd_world_i64(world, "emergency_actions/seal_core_cooldown_days", 10).max(0) as u8;
        let scuttle_seized_pct_threshold =
            bd_world_i64(world, "emergency_actions/scuttle_seized_pct_threshold", 50).max(1);
        let scuttle_fuse_days =
            bd_world_i64(world, "emergency_actions/scuttle_fuse_days", 3).max(0) as u8;
        let scuttle_eligible =
            (seized_cells * 100 >= total_cells * scuttle_seized_pct_threshold) || (hold_days >= 1);
        (
            vent_max_cells,
            vent_supply_cost_bp,
            vent_disable_days,
            vent_cooldown_days,
            seal_core_duration_days,
            seal_core_cooldown_days,
            scuttle_fuse_days,
            scuttle_eligible,
        )
    } else {
        let em_policy = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/boarding_and_ground.lua",
            "evaluate_boarding_emergency",
            &serde_json::json!({
                "total_cells": graph.cell_count.max(1),
                "seized_cells": camp_snap.seized_cells.len(),
                "hold_objectives_days": camp_snap.hold_objectives_days,
            }),
        )?;
        let vent_max_cells = em_policy
            .get("vent_max_cells")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(3)
            .max(1) as usize;
        let vent_supply_cost_bp = em_policy
            .get("vent_supply_cost_bp")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(500) as u32;
        let vent_disable_days = em_policy
            .get("vent_disable_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(10) as u8;
        let vent_cooldown_days = em_policy
            .get("vent_cooldown_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(12) as u8;
        let seal_core_duration_days = em_policy
            .get("seal_core_duration_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(3) as u8;
        let seal_core_cooldown_days = em_policy
            .get("seal_core_cooldown_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(10) as u8;
        let scuttle_fuse_days = em_policy
            .get("scuttle_fuse_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(3) as u8;
        let scuttle_eligible = em_policy
            .get("scuttle_eligible")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        (
            vent_max_cells,
            vent_supply_cost_bp,
            vent_disable_days,
            vent_cooldown_days,
            seal_core_duration_days,
            seal_core_cooldown_days,
            scuttle_fuse_days,
            scuttle_eligible,
        )
    };

    match action {
        BoardingEmergencyAction::VentFrontline => {
            if camp_snap.vent_cooldown_days_left > 0 {
                return Err(CoreError::InvalidAction(format!(
                    "应急泄压阀冷却中（还剩 {} 日）",
                    camp_snap.vent_cooldown_days_left
                )));
            }
            let mut candidates: Vec<u8> = camp_snap
                .contested_cells
                .iter()
                .chain(camp_snap.attacker_by_cell.keys())
                .copied()
                .collect::<BTreeSet<u8>>()
                .into_iter()
                .filter(|&cid| {
                    let bit = BoardingGraph::cell_bit(cid);
                    (graph.ventable_mask & bit) != 0
                        && (graph.enclosed_core_mask & bit) == 0
                        && deck_z.is_none_or(|z| graph.cell_deck_z.get(cid as usize).copied() == Some(z))
                })
                .collect();
            if candidates.is_empty() && deck_z.is_some() {
                candidates = camp_snap
                    .contested_cells
                    .iter()
                    .chain(camp_snap.attacker_by_cell.keys())
                    .copied()
                    .collect::<BTreeSet<u8>>()
                    .into_iter()
                    .filter(|&cid| {
                        let bit = BoardingGraph::cell_bit(cid);
                        (graph.ventable_mask & bit) != 0 && (graph.enclosed_core_mask & bit) == 0
                    })
                    .collect();
            }
            candidates.truncate(vent_max_cells);
            if candidates.is_empty() {
                return Err(CoreError::InvalidAction(
                    "当前前线无可安全泄压的非核心大舱/格舱（全封闭深核不可直接抽真空）".into(),
                ));
            }

            if let Some(ship) = world.assets.ships.get_mut(target_ship_id) {
                ship.supply_ratio_bp = ship.supply_ratio_bp.saturating_sub(vent_supply_cost_bp);
            }
            let def_state = world
                .assets
                .ship_internal_defenses
                .entry(target_ship_id.to_string())
                .or_default();
            for &cid in &candidates {
                def_state.vented_disable_days.insert(cid, vent_disable_days);
            }
            if let Some(camp) = world.assets.active_boardings.get_mut(target_ship_id) {
                for &cid in &candidates {
                    camp.depressurized_cells.insert(cid);
                }
                camp.vent_cooldown_days_left = vent_cooldown_days;
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【前线应急抽真空】守军打开泄压阀将 {:?} 号舱抽成真空（消耗 {}% 补给，该舱设施停机 {} 日，冷却 {} 日）！",
                    camp.days_elapsed,
                    candidates,
                    vent_supply_cost_bp / 100,
                    vent_disable_days,
                    vent_cooldown_days
                ));
            }
            Ok(format!(
                "已对前线 {:?} 号舱执行应急抽真空（消耗 {}% 补给，停机 {} 日，冷却 {} 日）",
                candidates,
                vent_supply_cost_bp / 100,
                vent_disable_days,
                vent_cooldown_days
            ))
        }
        BoardingEmergencyAction::SealCore => {
            if camp_snap.seal_cooldown_days_left > 0 {
                return Err(CoreError::InvalidAction(format!(
                    "核心重型防爆闸门封锁冷却中（还剩 {} 日）",
                    camp_snap.seal_cooldown_days_left
                )));
            }
            let mut core_mask = (graph.citadel_mask | graph.enclosed_core_mask) & graph.valid_cells_mask;
            if core_mask == 0 {
                core_mask = mask_from_cell_set(&camp_snap.bridge_objective_cells)
                    | mask_from_cell_set(&camp_snap.reactor_objective_cells);
            }
            let core_cells: Vec<u8> = BoardingGraph::mask_to_cells(core_mask)
                .into_iter()
                .filter(|c| !camp_snap.seized_cells.contains(c))
                .collect();
            if core_cells.is_empty() {
                return Err(CoreError::InvalidAction("核心舱室均已被敌占领，无法启动核心死锁".into()));
            }
            if let Some(camp) = world.assets.active_boardings.get_mut(target_ship_id) {
                for cid in &core_cells {
                    camp.sealed_cells.insert(*cid);
                }
                camp.seal_core_days_left = seal_core_duration_days;
                camp.seal_cooldown_days_left = seal_core_cooldown_days;
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【核心死锁】守军焊死核心防爆门 {:?}（持续 {} 日，冷却 {} 日）！",
                    camp.days_elapsed, core_cells, seal_core_duration_days, seal_core_cooldown_days
                ));
            }
            Ok(format!(
                "已启动核心死锁封锁 {:?} 号核心舱（持续 {} 日，冷却 {} 日）",
                core_cells, seal_core_duration_days, seal_core_cooldown_days
            ))
        }
        BoardingEmergencyAction::ScuttleCharge => {
            if camp_snap.scuttle_fuse_days.is_some() {
                return Err(CoreError::InvalidAction("自毁起爆引信已处于倒计时状态".into()));
            }
            let core_ctrl_mask = (graph.citadel_mask | graph.energy_pool_mask) & graph.valid_cells_mask;
            let holds_core = BoardingGraph::mask_to_cells(core_ctrl_mask)
                .into_iter()
                .any(|c| !camp_snap.seized_cells.contains(&c));
            if !holds_core {
                return Err(CoreError::InvalidAction(
                    "守军已失去所有中央舰桥与聚变能量池控制权，无法启动自毁起爆回路".into(),
                ));
            }
            if !scuttle_eligible {
                return Err(CoreError::InvalidAction(
                    "仅当敌军已控制达标比例舱室或正占领关键核心时，舰长方可获授权启动自毁引信".into(),
                ));
            }
            if let Some(camp) = world.assets.active_boardings.get_mut(target_ship_id) {
                camp.scuttle_fuse_days = Some(scuttle_fuse_days);
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【自毁引信启动】守方舰长下令装填 {} 日倒计时自毁炸药！攻方须在引爆前强夺中央舰桥拆除引信！",
                    camp.days_elapsed, scuttle_fuse_days
                ));
            }
            Ok(format!(
                "已启动 {scuttle_fuse_days} 日倒计时自毁引信（敌军若未能于 {scuttle_fuse_days} 日内夺占全部舰桥拆弹，本舰将彻底自爆）"
            ))
        }
    }
}

/// Authoritative Command: `SetBoardingMissionPlan` (attacker-only; preserves damage, fuses & extraction queues!).
pub fn set_boarding_mission_plan(
    world: &mut WorldV2,
    polity_id: &str,
    campaign_id: &str,
    target_ship_id: &str,
    mission_plan: BoardingMissionPlan,
) -> Result<String, CoreError> {
    {
        let camp = world
            .assets
            .active_boardings
            .get(target_ship_id)
            .ok_or_else(|| {
                CoreError::InvalidAction(format!("目标舰 {target_ship_id} 无活跃跳帮战"))
            })?;
        if camp.campaign_id != campaign_id {
            return Err(CoreError::InvalidAction(format!(
                "跳帮战役编号不匹配: 期望 {}，收到 {campaign_id}",
                camp.campaign_id
            )));
        }
        if camp.phase == BoardingPhase::Closed {
            return Err(CoreError::InvalidAction("该跳帮战役已结束".into()));
        }
        if camp.attacker_polity != polity_id {
            return Err(CoreError::InvalidAction(
                "仅主攻方政权可切换跳帮任务计划".into(),
            ));
        }
    }
    let _ = boarding_policy(world, polity_id, target_ship_id, Some(mission_plan))?;
    let camp = world
        .assets
        .active_boardings
        .get_mut(target_ship_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("目标舰 {target_ship_id} 无活跃跳帮战")))?;
    camp.mission_plan = mission_plan;
    camp.recent_corridor_events.push(format!(
        "第{}日 · 【切换任务计划】攻方调整跳帮作战目标为「{}」",
        camp.days_elapsed,
        mission_plan.label_zh()
    ));
    Ok(format!(
        "已将目标舰 {target_ship_id} 跳帮作战计划切换为「{}」（既有战损、引信与撤离队列完整保留）",
        mission_plan.label_zh()
    ))
}

/// Cleanly conclude & repatriate all troops for active boardings between `(pol_a, pol_b)` on peace treaty (`0` drift!).
pub fn conclude_boardings_for_war_pair(world: &mut WorldV2, pol_a: &str, pol_b: &str) {
    let matching: Vec<ShipId> = world
        .assets
        .active_boardings
        .iter()
        .filter_map(|(sid, camp)| {
            let pair = (camp.attacker_polity == pol_a && camp.defender_polity == pol_b)
                || (camp.attacker_polity == pol_b && camp.defender_polity == pol_a);
            pair.then_some(sid.clone())
        })
        .collect();
    for sid in matching {
        if let Some(camp) = world.assets.active_boardings.remove(&sid) {
            let _ = conclude_boarding_repatriate_only(
                world,
                camp,
                "【停战撤离】双方停战协议生效，所有跳帮与驰援部队有序撤离归建。",
            );
        }
    }
}

/// Unified safe repatriation exit (Repelled / PeaceTreaty / ShipEscaped / ExtractingComplete):
/// returns all `attacker_by_cell`, `pending_waves`, and allied defender relief slices with `0` drift!
fn conclude_boarding_repatriate_only(
    world: &mut WorldV2,
    camp: ShipBoardingCampaign,
    msg: &str,
) -> String {
    let preferred_att_ship = world
        .polities
        .get(&camp.attacker_polity)
        .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
        .and_then(|f| f.ship_ids.first().cloned());

    return_allied_defender_relief_slices(world, &camp);

    for slices in camp.attacker_by_cell.into_values() {
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            preferred_att_ship.as_deref(),
            slices,
            false,
        );
    }
    for wave in camp.pending_waves {
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            wave.source_ship_id.as_deref(),
            wave.slices,
            false,
        );
    }

    world
        .assets
        .ship_chronicles
        .entry(camp.target_ship_id.clone())
        .or_default()
        .push(format!("{} · {msg}", world.clock.format_date()));
    msg.to_string()
}

/// Authoritative single exit when a boarded ship is destroyed/scuttled/removed (`force_transfer::finalize_ship_removal`).
/// Atomically retires onboard detached attackers and returns still-in-transit waves to surviving source ships (`0` drift!).
pub fn conclude_boarding_on_ship_destroyed(
    world: &mut WorldV2,
    target_ship_id: &str,
    reason: &str,
) -> Option<String> {
    let camp = world.assets.active_boardings.remove(target_ship_id)?;
    let mut interior_dead: i64 = 0;
    for slices in camp.attacker_by_cell.into_values() {
        interior_dead += force_transfer::retire_all_detached_slices(world, slices, false);
    }
    for wave in camp.pending_waves {
        // Waves still in transit divert safely back to their launching ship (or another friendly ship / origin pool!)
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            wave.source_ship_id.as_deref(),
            wave.slices,
            false,
        );
    }
    let msg = format!(
        "【跳帮终结·舰毁】目标舰 {target_ship_id} 因「{reason}」毁灭，在舰登舰突击队殉难 {interior_dead} 人，在途接驳波次已紧急返航。"
    );
    world
        .assets
        .ship_chronicles
        .entry(target_ship_id.to_string())
        .or_default()
        .push(format!("{} · {msg}", world.clock.format_date()));
    Some(msg)
}

/// Destroy a boarded ship cleanly via `finalize_ship_removal` and unregister it from `ships` & fleets (`0` drift!).
fn destroy_boarded_ship_cleanly(
    world: &mut WorldV2,
    camp: ShipBoardingCampaign,
    reason: &str,
) -> String {
    let target_sid = camp.target_ship_id.clone();
    let ship_name = world
        .assets
        .ships
        .get(&target_sid)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| target_sid.clone());
    let owner_pid = ship_affiliated_polity(world, &target_sid);
    if let Some(ship) = world.assets.ships.get_mut(&target_sid) {
        ship.hp_milli = 0;
    }
    // Re-insert latest camp snapshot so `finalize_ship_removal` settles exact latest slices!
    world
        .assets
        .active_boardings
        .insert(target_sid.clone(), camp);
    force_transfer::finalize_ship_removal(world, &target_sid, reason);
    world.assets.ships.remove(&target_sid);
    if let Some(pid) = owner_pid {
        if let Some(pol) = world.polities.get_mut(&pid) {
            for flt in pol.fleets.values_mut() {
                flt.ship_ids.retain(|x| x != &target_sid);
            }
        }
    }
    format!("【跳帮毁舰】「{ship_name}」因「{reason}」彻底爆裂沉没！")
}

// ============================= 7. Daily 3D Spatial Corridor Combat, Reinforcements & AI Relief =============================

/// Daily Phase 3 boarding corridor resolution, mutual human<->wild AI auto-boarding, and live external reinforcements.
pub fn step_boarding_combat_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes: Vec<String> = Vec::new();
    let today = world.clock.day;

    // 0. Detonate any persisted armed `DestroyShip` / `NeuralKill` charges whose `pending_demo_detonation_day <= today`!
    //    Guarantees early squad extraction NEVER cancels an armed demolition charge (closes Codex B6!).
    let due_demos: Vec<(ShipId, Option<PolityId>)> = world
        .assets
        .ship_deck_states
        .iter()
        .filter_map(|(sid, rt)| {
            let ar = rt.alien_runtime.as_ref()?;
            let det_day = ar.pending_demo_detonation_day?;
            (det_day <= today).then(|| (sid.clone(), ar.pending_demo_owner.clone()))
        })
        .collect();
    for (sid, owner_opt) in due_demos {
        let ship_info = world
            .assets
            .ships
            .get(&sid)
            .map(|s| (s.name.clone(), s.owner.clone(), s.hp_milli > 0));
        if let Some((sname, owner, alive)) = ship_info {
            if alive {
                let is_swarm = matches!(&owner, OwnerId::Polity(p) if p == crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
                let msg = format!(
                    "【深核神经斩首起爆】预设引信在「{sname}」核心引爆，目标巨舰从内部彻底解体沉没！"
                );
                if let Some(camp) = world.assets.active_boardings.remove(&sid) {
                    let _ = destroy_boarded_ship_cleanly(world, camp, &msg);
                } else {
                    force_transfer::finalize_ship_removal(world, &sid, &msg);
                    for pol in world.polities.values_mut() {
                        for flt in pol.fleets.values_mut() {
                            flt.ship_ids.retain(|x| x != &sid);
                        }
                    }
                    world.assets.ships.remove(&sid);
                }
                if is_swarm {
                    world.governance.void_swarm.brood_ships_destroyed_by_civs = world
                        .governance
                        .void_swarm
                        .brood_ships_destroyed_by_civs
                        .saturating_add(1);
                }
                if let Some(opid) = owner_opt {
                    let _ = opid;
                }
                notes.push(msg);
            }
        }
    }

    // 1. Tactical AI auto-boarding (Human <-> Human/Wild + Human -> VoidSwarm Cruiser/Battleship via `boarding_policy`!)
    let is_player_boarding = |w: &WorldV2, att_pid: &str, target_sid: &str| -> bool {
        if att_pid == w.player_polity_id {
            return true;
        }
        w.assets.ships.get(target_sid).is_some_and(|s| match &s.owner {
            OwnerId::Polity(pid) => pid == &w.player_polity_id,
            OwnerId::Corp(cid) => cid == &w.player_corp_id,
            _ => false,
        })
    };
    let auto_launches = plan_tactical_ai_boarding_launches(world);
    for (att_pid, att_fid, target_sid, plan) in auto_launches {
        let player_involved = is_player_boarding(world, &att_pid, &target_sid);
        let res = if is_wild_faction_polity(&att_pid) {
            launch_wild_boarding_assault(world, &att_pid, &att_fid, &target_sid, plan)
        } else {
            launch_boarding_assault_with_plan(world, &att_pid, &att_fid, &target_sid, plan, false)
        };
        if let Ok(alert) = res {
            if let Some(camp) = world.assets.active_boardings.get_mut(&target_sid) {
                camp.keyframe_alert_pending = false;
            }
            if player_involved {
                notes.push(alert);
            }
        }
    }

    // 2. Build shared per-system per-day escort PD pool LAZILY only when waves arrive today (0 cost on 99.5% of days!)
    let any_arriving_waves = world
        .assets
        .active_boardings
        .values()
        .any(|c| c.pending_waves.iter().any(|w| w.arrival_day <= today));
    let mut shared_sys_escort_pd = if any_arriving_waves {
        build_system_escort_pd_pools(world)
    } else {
        BTreeMap::new()
    };

    // 3. Step all active 3D spatial boarding campaigns in deterministic ShipId order
    let boarded_ship_ids: Vec<ShipId> = world.assets.active_boardings.keys().cloned().collect();
    if !boarded_ship_ids.is_empty() {
        let bd_params = BoardingDailyParams::from_world(world);
        let rules_data = world.data_arc();
        let rules_luts = world
            .runtime_luts
            .clone()
            .expect("WorldV2.runtime_luts must be bound");
        const PAR_BOARDING_SNAP_THRESHOLD: usize = 8;
        let prebuilt_snaps: Vec<(ShipId, PrebuiltBoardingCampaignSnap)> =
            if boarded_ship_ids.len() >= PAR_BOARDING_SNAP_THRESHOLD {
                crate::v2::daily_pool::daily_par_map(&boarded_ship_ids, |sid| {
                    (
                        sid.clone(),
                        build_boarding_campaign_snap(
                            &*world,
                            &rules_data,
                            &rules_luts,
                            &bd_params,
                            sid,
                        ),
                    )
                })
            } else {
                boarded_ship_ids
                    .iter()
                    .map(|sid| {
                        (
                            sid.clone(),
                            build_boarding_campaign_snap(
                                &*world,
                                &rules_data,
                                &rules_luts,
                                &bd_params,
                                sid,
                            ),
                        )
                    })
                    .collect()
            };

        for (target_sid, snap) in prebuilt_snaps {
            let player_involved = world
                .assets
                .active_boardings
                .get(&target_sid)
                .is_some_and(|c| c.attacker_polity == world.player_polity_id)
                || world.assets.ships.get(&target_sid).is_some_and(|s| match &s.owner {
                    OwnerId::Polity(pid) => pid == &world.player_polity_id,
                    OwnerId::Corp(cid) => cid == &world.player_corp_id,
                    _ => false,
                });

            // Prune cleanly via `conclude_boarding_on_ship_destroyed` if target hull was destroyed externally (`0` drift!)
            let target_alive = world
                .assets
                .ships
                .get(&target_sid)
                .is_some_and(|s| s.hp_milli > 0);
            if !target_alive {
                if let Some(msg) =
                    conclude_boarding_on_ship_destroyed(world, &target_sid, "外部战损沉毁")
                {
                    if player_involved {
                        notes.push(msg);
                    }
                }
                continue;
            }

            // Emit deferred keyframe alert into daily tick events ONLY for player-involved boardings!
            let alert_info = world
                .assets
                .active_boardings
                .get_mut(&target_sid)
                .and_then(|camp| {
                    if camp.keyframe_alert_pending {
                        camp.keyframe_alert_pending = false;
                        Some(camp.seized_cells.len())
                    } else {
                        None
                    }
                });
            if player_involved {
                if let Some(seized_len) = alert_info {
                    let t_name = world
                        .assets
                        .ships
                        .get(&target_sid)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| target_sid.clone());
                    let total_c = snap.graph.as_ref().map(|g| g.cell_count).unwrap_or(12);
                    notes.push(format!(
                        "【跳帮警报】「{t_name}」舰内多甲板红蓝巷战持续激战中（已夺 {seized_len}/{total_c} 舱段）！"
                    ));
                }
            }

            if let Some(step_note) = advance_single_boarding_campaign_day_with_snap(
                world,
                &target_sid,
                &mut shared_sys_escort_pd,
                snap,
                &bd_params,
            )? {
                if player_involved {
                    notes.push(step_note);
                }
            }
        }
    }

    // 4. AI Live External Reinforcements (O(1) skip when no active boardings!)
    if !world.assets.active_boardings.is_empty() {
        auto_dispatch_ai_boarding_reinforcements(world);
    }

    Ok(notes)
}

/// Event-driven 1–2 hop AI boarding relief fleet dispatcher (`O(active_boardings)`, zero idle cost!).
pub fn plan_daily_boarding_relief_fleet_moves(world: &WorldV2) -> Vec<(Seat, SeatCommand)> {
    if world.assets.active_boardings.is_empty() {
        return Vec::new();
    }
    let mut cmds: Vec<(Seat, SeatCommand)> = Vec::new();
    let mut assigned_fleets: BTreeSet<(PolityId, FleetId)> = BTreeSet::new();
    let active_systems: BTreeSet<SystemId> = world
        .assets
        .active_boardings
        .values()
        .map(|c| c.system_id.clone())
        .collect();

    for camp in world.assets.active_boardings.values() {
        if camp.phase == BoardingPhase::Closed {
            continue;
        }
        let ship_tier_important = world
            .assets
            .ships
            .get(&camp.target_ship_id)
            .is_some_and(|s| {
                matches!(
                    s.specs.hull_class.yard_scale(),
                    crate::v2::types::YardScale::Medium | crate::v2::types::YardScale::Capital
                )
            });
        let has_req = !camp.support_requests.is_empty();
        if !has_req && (!ship_tier_important || camp.days_elapsed < 1) {
            continue;
        }

        // Bounded 2-hop BFS from `camp.system_id`
        let mut dist_map: BTreeMap<SystemId, u8> = BTreeMap::new();
        let mut q: VecDeque<(SystemId, u8)> = VecDeque::new();
        dist_map.insert(camp.system_id.clone(), 0);
        q.push_back((camp.system_id.clone(), 0));
        while let Some((cur, d)) = q.pop_front() {
            if d >= 2 {
                continue;
            }
            if let Some(sys) = world.galaxy.systems.get(&cur) {
                for nb in &sys.neighbors {
                    if !dist_map.contains_key(nb) {
                        dist_map.insert(nb.clone(), d + 1);
                        q.push_back((nb.clone(), d + 1));
                    }
                }
            }
        }

        // Candidate polities to dispatch relief for `Defend` (and `Attack` if support requested)
        let mut candidate_polities: Vec<PolityId> = vec![camp.defender_polity.clone()];
        for req in &camp.support_requests {
            if req.expiry_day >= world.clock.day {
                for (pid, pol) in &world.polities {
                    if !pol.defeated
                        && matches!(pol.controller, ControllerKind::Ai { .. })
                        && !candidate_polities.contains(pid)
                        && can_polity_join_boarding_side(world, pid, camp, req.side)
                    {
                        candidate_polities.push(pid.clone());
                    }
                }
            }
        }

        let mut best_relief: Option<(u8, i64, PolityId, FleetId)> = None;
        for pid in candidate_polities {
            let Some(pol) = world.polities.get(&pid) else {
                continue;
            };
            if pol.defeated
                || !matches!(pol.controller, ControllerKind::Ai { .. })
                || !faction_combat_capabilities(&pid).can_board
            {
                continue;
            }
            for (fid, flt) in &pol.fleets {
                if flt.travel_days_left > 0
                    || flt.owner_house.is_some()
                    || flt.ship_ids.is_empty()
                    || active_systems.contains(&flt.system_id)
                    || assigned_fleets.contains(&(pid.clone(), fid.clone()))
                {
                    continue;
                }
                let Some(&hops) = dist_map.get(&flt.system_id) else {
                    continue;
                };
                if hops == 0 || hops > 2 {
                    continue;
                }
                let (marines, _, _) =
                    fleet_marine_and_shuttle_stats(world, &pid, fid, &flt.system_id);
                let surplus_crew: i64 = flt
                    .ship_ids
                    .iter()
                    .filter_map(|sid| world.assets.ships.get(sid))
                    .filter(|s| s.hp_milli > 0)
                    .map(|s| (s.crew_assigned as i64 - s.specs.crew_min as i64).max(0))
                    .sum();
                let heads = if faction_combat_capabilities(&pid).uses_human_population {
                    marines + surplus_crew
                } else {
                    (flt.ship_ids.len() as i64) * 1_000
                };
                if heads < 400 {
                    continue;
                }
                let better = match &best_relief {
                    None => true,
                    Some((bh, bm, bp, bf)) => {
                        hops < *bh
                            || (hops == *bh
                                && (heads > *bm
                                    || (heads == *bm && (pid.as_str(), fid.as_str()) < (bp.as_str(), bf.as_str()))))
                    }
                };
                if better {
                    best_relief = Some((hops, heads, pid.clone(), fid.clone()));
                }
            }
        }

        if let Some((_, _, pid, fid)) = best_relief {
            assigned_fleets.insert((pid.clone(), fid.clone()));
            cmds.push((
                Seat::Lord { polity_id: pid },
                SeatCommand::MoveFleet {
                    fleet_id: fid,
                    destination: camp.system_id.clone(),
                },
            ));
        }
    }
    cmds
}

fn auto_dispatch_ai_boarding_reinforcements(world: &mut WorldV2) {
    let camp_ids: Vec<ShipId> = world.assets.active_boardings.keys().cloned().collect();
    for target_sid in camp_ids {
        let Some(camp) = world.assets.active_boardings.get(&target_sid).cloned() else {
            continue;
        };
        if camp.phase != BoardingPhase::Established {
            continue;
        }
        let att_inside = camp_total_attacker_interior_heads(&camp);
        let def_inside = camp_total_defender_interior_heads(&camp);

        // Plan defender AI relief wave if outnumbered or defending a high-value hull
        let mut dispatches: Vec<(PolityId, FleetId, BoardingSide, i64)> = Vec::new();
        for side in [BoardingSide::Defend, BoardingSide::Attack] {
            let need_wave = match side {
                BoardingSide::Defend => {
                    camp_pending_side_heads(&camp, BoardingSide::Defend) == 0
                        && (att_inside > def_inside || camp.seized_cells.len() >= 2)
                }
                BoardingSide::Attack => {
                    camp_pending_side_heads(&camp, BoardingSide::Attack) == 0
                        && (att_inside < (camp.initial_attacker_marines * 6) / 10
                            || att_inside < def_inside)
                }
            };
            if !need_wave {
                continue;
            }
            for (pid, pol) in &world.polities {
                if pol.defeated || !matches!(pol.controller, ControllerKind::Ai { .. }) {
                    continue;
                }
                if !can_polity_join_boarding_side(world, pid, &camp, side) {
                    continue;
                }
                for (fid, flt) in &pol.fleets {
                    if flt.travel_days_left > 0
                        || flt.owner_house.is_some()
                        || flt.system_id != camp.system_id
                    {
                        continue;
                    }
                    let usable_ships: Vec<ShipId> = flt
                        .ship_ids
                        .iter()
                        .filter(|s| {
                            *s != &target_sid
                                && !world.assets.active_boardings.contains_key(*s)
                                && world.assets.ships.get(*s).is_some_and(|sh| sh.hp_milli > 0)
                        })
                        .cloned()
                        .collect();
                    if usable_ships.is_empty() {
                        continue;
                    }
                    let avail = if faction_combat_capabilities(pid).uses_human_population {
                        let m: i64 = usable_ships
                            .iter()
                            .map(|s| count_ship_role_persons(world, s, ShipCohortRole::Marine))
                            .sum();
                        let sc: i64 = usable_ships
                            .iter()
                            .filter_map(|s| world.assets.ships.get(s))
                            .map(|sh| (sh.crew_assigned as i64 - sh.specs.crew_min as i64).max(0))
                            .sum();
                        m + sc / 2
                    } else {
                        (usable_ships.len() as i64) * 900
                    };
                    if avail >= 300 {
                        dispatches.push((pid.clone(), fid.clone(), side, avail.min(2_500)));
                        break;
                    }
                }
            }
        }
        for (pid, fid, side, heads) in dispatches {
            let _ = dispatch_boarding_wave(
                world,
                &pid,
                &camp.campaign_id,
                &target_sid,
                &fid,
                None,
                side,
                None,
                heads,
                None,
                false,
            );
        }
    }
}

/// Evaluate `scripts/v2/combat/combat_rules.lua::select_boarding_assault_plan` outside daily ticks,
/// or from baked `/boarding/boarding_tactics/*` & `/boarding/bio_excision/*` during daily simulation (`DailyLuaCalls == 0`)!
pub(crate) fn eval_boarding_assault_plan_via_lua(
    world: &WorldV2,
    ctx_json: &serde_json::Value,
) -> BoardingMissionPlan {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/combat_rules.lua",
            "select_boarding_assault_plan",
            ctx_json,
        ) {
            if let Some(tag) = val.get("plan").and_then(serde_json::Value::as_str) {
                return match tag {
                    "visceral_sample" => BoardingMissionPlan::SabotageSpecial {
                        target: SabotageTarget::VisceralSample,
                    },
                    "capture_intact" => BoardingMissionPlan::CaptureHull,
                    "sabotage_propulsion" => BoardingMissionPlan::SabotageSpecial {
                        target: SabotageTarget::EngineRoom,
                    },
                    "destroy_magazine" => BoardingMissionPlan::DestroyShip,
                    _ => BoardingMissionPlan::DelayPinning,
                };
            }
        }
    }
    let bt_i64 = |key: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(&format!("/boarding/boarding_tactics/{key}")))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world
                    .data()
                    .i64_at(&format!("/combat/combat_formulas/boarding_tactics/{key}"), fb)
            })
    };
    let bio_i64 = |key: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(&format!("/boarding/bio_excision/{key}")))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world
                    .data()
                    .i64_at(&format!("/combat/combat_formulas/bio_excision/{key}"), fb)
            })
    };
    let is_void_swarm = ctx_json
        .get("is_void_swarm")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if is_void_swarm {
        let sample_done = ctx_json
            .get("sample_done")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let eff_intel = ctx_json
            .get("eff_swarm_intel_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let gal_excision = ctx_json
            .get("galaxy_bio_excision_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        if !sample_done
            && eff_intel < bio_i64("act2_threshold_bp", 7_500)
            && gal_excision < bio_i64("galaxy_crisis_cap_bp", 3_600)
        {
            return BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::VisceralSample,
            };
        }
        return BoardingMissionPlan::DestroyShip;
    }

    let cmd_sz = ctx_json
        .get("target_cmd_size")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(1);
    let target_accel = ctx_json
        .get("target_accel_milli")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let enemy_fp_ratio_bp = ctx_json
        .get("enemy_fp_ratio_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(10_000);
    let attacker_is_wild = ctx_json
        .get("attacker_is_wild")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let already_sabotaged = ctx_json
        .get("already_sabotaged")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let can_capture = ctx_json
        .get("can_capture_hull")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);

    let capture_min_cmd = bt_i64("capture_min_cmd_size", 4);
    let destroy_fp_ratio = bt_i64("destroy_magazine_fp_ratio_bp", 13_500);
    let sab_accel_thresh = bt_i64("sabotage_accel_threshold_milli", 2_600);

    if attacker_is_wild {
        if can_capture && cmd_sz >= capture_min_cmd {
            return BoardingMissionPlan::CaptureHull;
        }
        return BoardingMissionPlan::DestroyShip;
    }
    if can_capture && cmd_sz >= capture_min_cmd && enemy_fp_ratio_bp < destroy_fp_ratio {
        BoardingMissionPlan::CaptureHull
    } else if !already_sabotaged && target_accel >= sab_accel_thresh {
        BoardingMissionPlan::SabotageSpecial {
            target: SabotageTarget::EngineRoom,
        }
    } else if enemy_fp_ratio_bp >= destroy_fp_ratio {
        BoardingMissionPlan::DestroyShip
    } else {
        BoardingMissionPlan::DelayPinning
    }
}

fn plan_tactical_ai_boarding_launches(
    world: &WorldV2,
) -> Vec<(PolityId, FleetId, ShipId, BoardingMissionPlan)> {
    let bt_cfg = &world.data().combat_formulas.boarding_tactics;
    // Fast O(stationary_fleets) pre-filter: find systems where >= 2 mutually warring boardable polities are co-located!
    // On ~97% of simulation days this returns immediately with ZERO `world.assets.ships` scans and ZERO inner heap sets!
    enum SysPresentPolities<'a> {
        One(&'a str),
        Multi(Vec<&'a str>),
    }
    let mut sys_present_polities: BTreeMap<&str, SysPresentPolities<'_>> = BTreeMap::new();
    for (pid, pol) in &world.polities {
        if pol.defeated || !faction_combat_capabilities(pid).can_be_boarded {
            continue;
        }
        let pid_s = pid.as_str();
        for flt in pol.fleets.values() {
            if flt.travel_days_left == 0 && !flt.ship_ids.is_empty() {
                match sys_present_polities.get_mut(flt.system_id.as_str()) {
                    None => {
                        sys_present_polities
                            .insert(flt.system_id.as_str(), SysPresentPolities::One(pid_s));
                    }
                    Some(entry) => match entry {
                        SysPresentPolities::One(first) => {
                            if *first != pid_s {
                                *entry = SysPresentPolities::Multi(vec![*first, pid_s]);
                            }
                        }
                        SysPresentPolities::Multi(vec) => {
                            if !vec.contains(&pid_s) {
                                vec.push(pid_s);
                            }
                        }
                    },
                }
            }
        }
    }
    let mut contested_systems: BTreeSet<&str> = BTreeSet::new();
    for (sys_id, entry) in &sys_present_polities {
        let SysPresentPolities::Multi(pid_list) = entry else {
            continue;
        };
        'pair: for i in 0..pid_list.len() {
            for j in (i + 1)..pid_list.len() {
                if polities_at_war(world, pid_list[i], pid_list[j]) {
                    contested_systems.insert(*sys_id);
                    break 'pair;
                }
            }
        }
    }
    if contested_systems.is_empty() {
        return Vec::new();
    }

    // Index alive unboarded ships ONLY in `contested_systems` once!
    let mut ships_by_sys: BTreeMap<&str, Vec<&crate::v2::types::ShipInstance>> = BTreeMap::new();
    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 || world.assets.active_boardings.contains_key(&sh.id) {
            continue;
        }
        let sys_str = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.as_str(),
            _ => continue,
        };
        if contested_systems.contains(sys_str) {
            ships_by_sys.entry(sys_str).or_default().push(sh);
        }
    }

    let mut planned = Vec::new();
    let mut already_targeted: BTreeSet<ShipId> =
        world.assets.active_boardings.keys().cloned().collect();
    let now_day = world.clock.day;

    for (pid, pol) in &world.polities {
        if pol.defeated
            || !matches!(pol.controller, ControllerKind::Ai { .. })
            || !faction_combat_capabilities(pid).can_board
        {
            continue;
        }
        let war_enemies: BTreeSet<&str> = pol
            .diplomacy
            .iter()
            .filter_map(|(oid, d)| {
                (faction_combat_capabilities(oid).can_be_boarded
                    && matches!(d, DiplomaticState::War { .. }))
                .then_some(oid.as_str())
            })
            .collect();
        if war_enemies.is_empty() {
            continue;
        }

        let is_wild_att = is_wild_faction_polity(pid);
        let mut ranked_fleets: Vec<(u8, i64, FleetId, SystemId)> = pol
            .fleets
            .iter()
            .filter_map(|(fid, flt)| {
                if flt.travel_days_left > 0
                    || flt.ship_ids.is_empty()
                    || !contested_systems.contains(flt.system_id.as_str())
                {
                    return None;
                }
                let sys_id = &flt.system_id;
                if is_wild_att {
                    let est = (flt.ship_ids.len() as i64) * 1_200;
                    return Some((2, est, fid.clone(), sys_id.clone()));
                }
                let (marines, hangars, _) = fleet_marine_and_shuttle_stats(world, pid, fid, sys_id);
                let surplus_boarding_crew: i64 = flt
                    .ship_ids
                    .iter()
                    .filter_map(|sid| world.assets.ships.get(sid))
                    .filter(|s| {
                        s.hp_milli > 0
                            && ship_system_id(world, &s.id).as_deref() == Some(sys_id.as_str())
                    })
                    .map(|s| ((s.crew_assigned as i64 - s.specs.crew_min as i64).max(0) * 2) / 3)
                    .sum();
                let total_avail = if marines > 0 {
                    marines
                } else {
                    surplus_boarding_crew
                };
                if total_avail < 80 {
                    return None;
                }
                Some((hangars, total_avail, fid.clone(), sys_id.clone()))
            })
            .collect();
        ranked_fleets.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        for (hangars, avail_marines, fid, sys_id) in ranked_fleets {
            let Some(sys_ships) = ships_by_sys.get(sys_id.as_str()) else {
                continue;
            };
            let ship_eff_fp = |s: &crate::v2::types::ShipInstance| -> i128 {
                let max_hp = s.specs.max_hp_milli.max(1) as i128;
                let cur_hp = s.hp_milli.clamp(0, s.specs.max_hp_milli.max(1)) as i128;
                ((s.specs.firepower_milli.max(0) as i128) * cur_hp) / max_hp
            };
            let mut own_sys_fp: i128 = 0;
            let mut enemy_sys_fp: i128 = 0;
            for &s in sys_ships {
                if let Some(spid) = ship_affiliated_polity(world, &s.id) {
                    if spid == *pid {
                        own_sys_fp += ship_eff_fp(s);
                    } else if war_enemies.contains(spid.as_str()) {
                        enemy_sys_fp += ship_eff_fp(s);
                    }
                }
            }
            let enemy_fp_ratio_bp: i64 = if own_sys_fp <= 0 {
                if enemy_sys_fp > 0 {
                    bt_cfg.destroy_magazine_fp_ratio_bp
                } else {
                    10_000
                }
            } else {
                ((enemy_sys_fp * 10_000) / own_sys_fp).clamp(0, 1_000_000) as i64
            };
            let mut best_target: Option<(i64, ShipId, BoardingMissionPlan)> = None;
            let force_entry_ok =
                check_fleet_force_entry_capability(world, pid, &fid, &sys_id).is_some();

            for &ship in sys_ships {
                let sid = &ship.id;
                if ship.hp_milli <= 0 || already_targeted.contains(sid) {
                    continue;
                }
                let Some(def_pid) = ship_affiliated_polity(world, sid) else {
                    continue;
                };
                if &def_pid == pid || !war_enemies.contains(def_pid.as_str()) {
                    continue;
                }
                let compromised = check_target_compromised_for_boarding(world, sid).is_some();
                if !compromised && !force_entry_ok {
                    continue;
                }
                let cmd_sz = ship.specs.hull_class.command_size_with_data(world.data());
                let chassis_hi = matches!(
                    ship.specs.hull_class.yard_scale(),
                    crate::v2::types::YardScale::Medium | crate::v2::types::YardScale::Capital
                );
                let is_high_value = cmd_sz >= bt_cfg.capture_min_cmd_size
                    || hangars > 0
                    || is_wild_att
                    || chassis_hi;
                if !is_high_value {
                    continue;
                }

                // Pure-integer AI utility gate (never peeking at hidden interior cells!)
                let is_swarm_target = def_pid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
                let def_est = if is_swarm_target {
                    match ship.specs.hull_class {
                        HullClass::Battleship => 1_800,
                        HullClass::Cruiser => 900,
                        _ => 99_999,
                    }
                } else if faction_combat_capabilities(&def_pid).uses_human_population {
                    count_ship_role_persons(world, sid, ShipCohortRole::Marine)
                        + (count_ship_role_persons(world, sid, ShipCohortRole::NavalCrew) / 2)
                } else {
                    match ship.specs.hull_class {
                        HullClass::Battleship => 4_800,
                        HullClass::Cruiser => 2_400,
                        _ => 1_200,
                    }
                };
                if !is_swarm_target && avail_marines * 3 < def_est * 2 {
                    continue;
                }
                if is_swarm_target && (is_wild_att || avail_marines < 400) {
                    continue;
                }

                // Detect already-sabotaged targets so AI never spams `SabotageSpecial` repeatedly on the same crippled hull!
                let already_sabotaged = world
                    .assets
                    .ship_damage_profiles
                    .get(sid)
                    .is_some_and(|d| d.immobilized_for_boarding)
                    || world
                        .assets
                        .ship_deck_states
                        .get(sid)
                        .is_some_and(|rt| matches!(rt.weapon_gear, PowerHeatGear::Offline0))
                    || ship.training_bp <= 3_500;

                let plan_opt = if is_swarm_target {
                    if !matches!(ship.specs.hull_class, HullClass::Cruiser | HullClass::Battleship) {
                        None
                    } else {
                        let sample_done = world
                            .assets
                            .ship_deck_states
                            .get(sid)
                            .and_then(|rt| rt.alien_runtime.as_ref())
                            .is_some_and(|ar| ar.sample_extracted);
                        let eff_intel = crate::v2::combat_intel::effective_swarm_weakness_intel_bp(world, pid);
                        let chosen = eval_boarding_assault_plan_via_lua(
                            world,
                            &serde_json::json!({
                                "is_void_swarm": true,
                                "sample_done": sample_done,
                                "eff_swarm_intel_bp": eff_intel,
                                "galaxy_bio_excision_bp": world.governance.void_swarm.galaxy_bio_excision_bonus_bp,
                            }),
                        );
                        if matches!(
                            chosen,
                            BoardingMissionPlan::SabotageSpecial {
                                target: SabotageTarget::VisceralSample
                            }
                        ) {
                            Some(chosen)
                        } else if matches!(ship.specs.hull_class, HullClass::Battleship)
                            && avail_marines >= 1_200
                        {
                            Some(BoardingMissionPlan::DestroyShip)
                        } else {
                            None
                        }
                    }
                } else if let Ok(wk) = WildFactionKind::parse_id(pid) {
                    let raw_base = crate::v2::wild_factions::choose_wild_boarding_mission(
                        wk,
                        ship.specs.hull_class,
                        ship.hp_milli,
                        ship.specs.max_hp_milli.max(1),
                        now_day,
                    );
                    let base = if matches!(raw_base, BoardingMissionPlan::CaptureHull)
                        && cmd_sz < bt_cfg.capture_min_cmd_size
                    {
                        BoardingMissionPlan::DestroyShip
                    } else {
                        raw_base
                    };
                    if matches!(base, BoardingMissionPlan::SabotageSpecial { .. })
                        && already_sabotaged
                    {
                        if wk == WildFactionKind::StarweaveCourt {
                            None // Starweave already crippled target; avoid repetitive spam!
                        } else if avail_marines >= def_est
                            && cmd_sz >= bt_cfg.capture_min_cmd_size
                            && faction_combat_capabilities(&def_pid).can_capture_hull
                        {
                            Some(BoardingMissionPlan::CaptureHull)
                        } else {
                            Some(BoardingMissionPlan::DestroyShip)
                        }
                    } else {
                        Some(base)
                    }
                } else if !faction_combat_capabilities(&def_pid).can_capture_hull {
                    if !already_sabotaged && avail_marines < def_est * 2 {
                        let target = if ship.specs.accel_milli
                            >= bt_cfg.sabotage_accel_threshold_milli
                        {
                            SabotageTarget::EngineRoom
                        } else {
                            SabotageTarget::EnergyPool
                        };
                        Some(BoardingMissionPlan::SabotageSpecial { target })
                    } else {
                        Some(BoardingMissionPlan::DestroyShip)
                    }
                } else if is_gunfire_stalled_for_boarding(world, sid)
                    && !already_sabotaged
                    && avail_marines < def_est * 2
                {
                    Some(BoardingMissionPlan::SabotageSpecial {
                        target: SabotageTarget::EnergyPool,
                    })
                } else if already_sabotaged
                    && avail_marines < (def_est * 3) / 2
                    && cmd_sz >= bt_cfg.capture_min_cmd_size
                {
                    Some(BoardingMissionPlan::DestroyShip)
                } else {
                    let chosen = eval_boarding_assault_plan_via_lua(
                        world,
                        &serde_json::json!({
                            "is_void_swarm": false,
                            "target_cmd_size": cmd_sz,
                            "target_accel_milli": ship.specs.accel_milli,
                            "enemy_fp_ratio_bp": enemy_fp_ratio_bp,
                            "attacker_is_wild": is_wild_att,
                            "already_sabotaged": already_sabotaged,
                            "can_capture_hull": faction_combat_capabilities(&def_pid).can_capture_hull,
                        }),
                    );
                    if boarding_policy(world, pid, sid, Some(chosen)).is_ok() {
                        Some(chosen)
                    } else {
                        boarding_policy(world, pid, sid, None)
                            .ok()
                            .and_then(|p| p.allowed_plans.first().copied())
                    }
                };
                let Some(plan) = plan_opt else {
                    continue;
                };
                if boarding_policy(world, pid, sid, Some(plan)).is_err() {
                    continue;
                }
                let prio = (ship.specs.hull_class.command_size_with_data(world.data()) as i64) * 10_000
                    - ((ship.hp_milli * 1_000) / ship.specs.max_hp_milli.max(1))
                    + if compromised { 2_500 } else { 0 }
                    + if is_swarm_target
                        && matches!(
                            plan,
                            BoardingMissionPlan::SabotageSpecial {
                                target: SabotageTarget::VisceralSample
                            }
                        )
                    {
                        16_000
                    } else {
                        0
                    };
                if best_target.as_ref().is_none_or(|(bp, _, _)| prio > *bp) {
                    best_target = Some((prio, sid.clone(), plan));
                }
            }

            if let Some((_, t_sid, plan)) = best_target {
                already_targeted.insert(t_sid.clone());
                planned.push((pid.clone(), fid, t_sid, plan));
            }
        }
    }
    planned
}

/// Evaluate whether `slices` in a cell contain breach/heavy shock troops capable of vertical bulkhead drilling.
fn slices_can_vertical_drill(slices: &[OwnedGroundSlice]) -> bool {
    slices.iter().any(|s| {
        s.heads > 0
            && s.custom_unit_id.is_none()
            && matches!(
                s.unit_kind,
                GroundUnitKind::VoidBreacher
                    | GroundUnitKind::GenePaladin
                    | GroundUnitKind::SubterraneanSapper
                    | GroundUnitKind::IronfangJuggernaut
                    | GroundUnitKind::SilicantSearAdept
                    | GroundUnitKind::StarweaveVoidStrand
                    | GroundUnitKind::InverseBoneGuard
            )
    })
}

/// `vtruth`-safe neighbor mask for attacker AI pathfinding using unified `active_neighbors` (closes Codex B3!):
/// NEVER leaks unrevealed `ServiceTrunk` shafts on human hulls and honors alien `base_edges`/phases/`blocked_edges`!
fn attacker_vtruth_bfs_next_hop(
    graph: &BoardingGraph,
    from: u8,
    target_mask: u64,
    blocked_mask: u64,
    known_mask: u64,
    rift_phase: u8,
    breached_blocked_edges: &[(u8, u8)],
    allow_vertical_drill: bool,
) -> Option<u8> {
    let start_bit = BoardingGraph::cell_bit(from);
    if start_bit == 0 || (target_mask & graph.valid_cells_mask) == 0 {
        return None;
    }
    if (target_mask & start_bit) != 0 {
        return Some(from);
    }
    let legal_nbrs = |c: u8| -> u64 {
        let idx = c as usize;
        if idx >= 64 {
            return 0;
        }
        if graph.architecture_style != HullArchitectureStyle::ImperialModular {
            return graph.active_neighbors(c, rift_phase, breached_blocked_edges, allow_vertical_drill);
        }
        let mut m = graph.adj_same_deck[idx];
        // Vertical ServiceTrunk is only navigable as a fast shaft once either endpoint is known!
        let known_shaft = graph.adj_service_shaft[idx]
            & (if (known_mask & BoardingGraph::cell_bit(c)) != 0 {
                u64::MAX
            } else {
                known_mask
            });
        m |= known_shaft;
        if allow_vertical_drill {
            m |= graph.adj_bulkhead_vertical[idx] | graph.adj_service_shaft[idx];
        }
        m & graph.valid_cells_mask
    };

    let mut visited = target_mask & graph.valid_cells_mask;
    let mut frontier = visited;
    let mut dist = [u8::MAX; 64];
    {
        let mut m = visited;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            dist[c] = 0;
        }
    }
    let mut step = 0u8;
    while frontier != 0 && step < 60 {
        step += 1;
        let mut next_frontier = 0u64;
        let mut m = frontier;
        while m != 0 {
            let c = m.trailing_zeros() as u8;
            m &= m - 1;
            let mut usable = legal_nbrs(c) & !visited;
            usable &= (!blocked_mask) | start_bit;
            while usable != 0 {
                let nb = usable.trailing_zeros() as usize;
                usable &= usable - 1;
                dist[nb] = step;
                visited |= 1u64 << nb;
                next_frontier |= 1u64 << nb;
            }
        }
        if (visited & start_bit) != 0 {
            break;
        }
        frontier = next_frontier;
    }

    let nbrs = legal_nbrs(from) & (!blocked_mask | target_mask);
    let mut best: Option<(u8, u8)> = None;
    let mut m = nbrs;
    while m != 0 {
        let nb = m.trailing_zeros() as u8;
        m &= m - 1;
        let d = dist[nb as usize];
        if d == u8::MAX {
            continue;
        }
        if best.is_none_or(|(bd, bc)| d < bd || (d == bd && nb < bc)) {
            best = Some((d, nb));
        }
    }
    best.map(|(_, c)| c)
}

fn sabotage_target_mask(graph: &BoardingGraph, target: SabotageTarget) -> u64 {
    if target == SabotageTarget::VisceralSample {
        return match graph.architecture_style {
            HullArchitectureStyle::VoidOrganism => graph.swarm_heart_mask | graph.swarm_immune_mask,
            HullArchitectureStyle::SilicantForge => graph.relic_vault_mask,
            _ => 0, // Strictly NO fallback to EnergyPool on human/other hulls (closes Codex M1!)
        };
    }
    let raw = match target {
        SabotageTarget::EngineRoom => graph.engine_mask,
        SabotageTarget::EnergyPool => graph.energy_pool_mask,
        SabotageTarget::OrdnanceMagazine => graph.magazine_mask,
        SabotageTarget::CitadelBridge => graph.citadel_mask,
        SabotageTarget::VisceralSample => unreachable!(),
    };
    if raw != 0 {
        raw
    } else {
        (graph.citadel_mask | graph.power_engine_mask()) & graph.valid_cells_mask
    }
}

/// Execute one-shot sabotage damage when `SabotageSpecial` completes 1 day of uncontested rigging.
fn execute_sabotage_payload(
    world: &mut WorldV2,
    target_ship_id: &str,
    graph: &BoardingGraph,
    target: SabotageTarget,
    sabotaged_cell: u8,
) -> (String, bool) {
    let mut ship_destroyed = false;
    let detail = match target {
        SabotageTarget::EngineRoom => {
            if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
                let mut m = graph.engine_mask;
                while m != 0 {
                    let c = m.trailing_zeros() as usize;
                    m &= m - 1;
                    if c < rt.cell_hp_bp.len() {
                        rt.cell_hp_bp[c] = 0;
                    }
                }
                rt.mobility.effective_thrust_bp = 0;
                rt.mobility.immobilized = true;
                rt.dirty_networks = false;
            }
            let dmg = world
                .assets
                .ship_damage_profiles
                .entry(target_ship_id.to_string())
                .or_default();
            dmg.immobilized_for_boarding = true;
            format!("成功炸毁 #{sabotaged_cell} 推进动力室，敌舰丧失全部推进机动能力！")
        }
        SabotageTarget::EnergyPool => {
            if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
                let mut m = graph.energy_pool_mask;
                while m != 0 {
                    let c = m.trailing_zeros() as usize;
                    m &= m - 1;
                    if c < rt.cell_hp_bp.len() {
                        rt.cell_hp_bp[c] = rt.cell_hp_bp[c].min(1_500);
                    }
                }
                rt.weapon_gear = PowerHeatGear::Offline0;
                rt.power_available_bp = 0;
                rt.shield_online = false;
                rt.shield_pool_milli = 0;
                rt.dirty_networks = false;
            }
            format!("成功引爆 #{sabotaged_cell} 聚变能量池主配电母线，敌舰全舰跌入断电停机（护盾归零、所有自动近防机枪塔离线）！")
        }
        SabotageTarget::OrdnanceMagazine => {
            if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
                if (sabotaged_cell as usize) < rt.cell_hp_bp.len() {
                    rt.cell_hp_bp[sabotaged_cell as usize] = 0;
                }
                if (sabotaged_cell as usize) < rt.cell_ordnance_milli.len() {
                    rt.cell_ordnance_milli[sabotaged_cell as usize] = 0;
                }
                if !rt.cooked_off_cells.contains(&sabotaged_cell) {
                    rt.cooked_off_cells.push(sabotaged_cell);
                }
            }
            let mag_max_hp_loss_bp = world
                .data()
                .combat_formulas
                .boarding_tactics
                .magazine_detonation_max_hp_loss_bp
                .clamp(0, 10_000);
            if let Some(ship) = world.assets.ships.get_mut(target_ship_id) {
                let blast = ((ship.specs.max_hp_milli as i128) * (mag_max_hp_loss_bp as i128)
                    / 10_000) as i64;
                ship.hp_milli = (ship.hp_milli - blast).max(0);
                if ship.hp_milli <= 0 {
                    ship_destroyed = true;
                }
            }
            let pct = mag_max_hp_loss_bp / 100;
            format!("成功引爆 #{sabotaged_cell} 装甲弹药库，触发 ≤{pct}% 船体剧烈内爆殉爆！")
        }
        SabotageTarget::CitadelBridge => {
            if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
                if (sabotaged_cell as usize) < rt.cell_hp_bp.len() {
                    rt.cell_hp_bp[sabotaged_cell as usize] = 2_000;
                }
            }
            if let Some(ship) = world.assets.ships.get_mut(target_ship_id) {
                ship.training_bp = ship.training_bp.saturating_sub(3_500);
            }
            format!("成功瘫痪 #{sabotaged_cell} 中央舰桥火控超算核心，敌舰火控效率重挫！")
        }
        SabotageTarget::VisceralSample => {
            if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                format!("成功切取 #{sabotaged_cell} 活体生物核心器官样本，携样突击小队立即沿体壁破口撤回母舰！")
            } else {
                format!("成功破译窃取 #{sabotaged_cell} 古纪元圣柜核心残片，携样小队立即撤回母舰！")
            }
        }
    };
    (detail, ship_destroyed)
}

struct PrebuiltBoardingCampaignSnap {
    graph: Option<BoardingGraph>,
    legacy_topo: Option<ResolvedShipTopology>,
    recomputed_deck_rt: Option<ShipDeckRuntimeState>,
}

fn build_boarding_campaign_snap(
    world: &WorldV2,
    rules_data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    rules_luts: &sc_v2_data::ops::lut::BakedLutBank,
    bd_params: &BoardingDailyParams,
    target_ship_id: &str,
) -> PrebuiltBoardingCampaignSnap {
    let target_alive = world
        .assets
        .ships
        .get(target_ship_id)
        .is_some_and(|s| s.hp_milli > 0);
    if !target_alive {
        return PrebuiltBoardingCampaignSnap {
            graph: None,
            legacy_topo: None,
            recomputed_deck_rt: None,
        };
    }

    let (graph, legacy_topo) = if let Some(rt) = world.assets.ship_deck_states.get(target_ship_id) {
        let g = crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(
            rules_data,
            &rt.layout,
        );
        let topo = if g.open_bay_mask != 0 {
            build_ship_topology_with_params(world, bd_params, target_ship_id)
        } else {
            None
        };
        (Some(g), topo)
    } else {
        let topo = build_ship_topology_with_params(world, bd_params, target_ship_id);
        let g = topo
            .as_ref()
            .map(|t| build_boarding_graph_from_legacy_topology(rules_data, t));
        (g, topo)
    };

    let recomputed_deck_rt = if graph.is_some() {
        world
            .assets
            .ship_deck_states
            .get(target_ship_id)
            .filter(|rt| rt.dirty_networks)
            .map(|rt| {
                let mut next_rt = rt.clone();
                crate::v2::ship::recompute_end_of_round_systems_with_data(
                    rules_data,
                    rules_luts,
                    &mut next_rt,
                );
                next_rt
            })
    } else {
        None
    };

    PrebuiltBoardingCampaignSnap {
        graph,
        legacy_topo,
        recomputed_deck_rt,
    }
}

fn advance_single_boarding_campaign_day_with_snap(
    world: &mut WorldV2,
    target_ship_id: &str,
    shared_sys_escort_pd: &mut BTreeMap<(SystemId, PolityId), i64>,
    mut snap: PrebuiltBoardingCampaignSnap,
    bd_params: &BoardingDailyParams,
) -> Result<Option<String>, CoreError> {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let Some(mut camp) = world.assets.active_boardings.get(target_ship_id).cloned() else {
        return Ok(None);
    };
    let Some(graph) = snap.graph.take() else {
        world.assets.active_boardings.remove(target_ship_id);
        let msg = conclude_boarding_repatriate_only(world, camp, "目标舰拓扑不可用，跳帮部队撤离归建。");
        return Ok(Some(msg));
    };
    let legacy_topo = snap.legacy_topo.take();

    let Some(cur_target_sys) = ship_system_id(world, target_ship_id) else {
        world.assets.active_boardings.remove(target_ship_id);
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            &format!("【跳帮击退】「{t_name}」强行点火脱离交战星系，登舰突击队被迫撤回母舰。"),
        );
        return Ok(Some(msg));
    };
    camp.system_id = cur_target_sys.clone();

    // If war ended externally without peace-hook, cleanly repatriate all detached slices (`0` drift!)
    if !polities_at_war(world, &camp.attacker_polity, &camp.defender_polity) {
        world.assets.active_boardings.remove(target_ship_id);
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            "【跳帮停火】交战双方已停止敌对状态，登舰与驰援部队有序撤离归建。",
        );
        return Ok(Some(msg));
    }

    // Legacy save migration guard: if an old save had empty `attacker_by_cell` and `pending_waves`,
    // keep compatibility cleanly by syncing from carrier ships if any exist.
    if camp.phase == BoardingPhase::Established
        && camp.attacker_by_cell.is_empty()
        && camp.pending_waves.is_empty()
        && camp.days_elapsed == 0
    {
        let carriers = fleet_ships_in_system(
            world,
            &camp.attacker_polity,
            &camp.attacker_fleet_id,
            &cur_target_sys,
        );
        let migrated = force_transfer::detach_ship_slices_for_boarding(
            world,
            &camp.attacker_polity,
            &carriers,
            None,
            camp.initial_attacker_marines.max(100),
            true,
        );
        if !migrated.is_empty() {
            let entry_w: Vec<(u8, i64)> = camp.entry_breach_cells.iter().map(|&c| (c, 10)).collect();
            camp.attacker_by_cell = distribute_slices_across_weighted_cells(migrated, &entry_w);
        }
    }
    if camp.phase == BoardingPhase::Established
        && camp.defender_by_cell.is_empty()
        && camp.days_elapsed == 0
    {
        camp.defender_by_cell = populate_initial_defender_by_cell(
            world,
            target_ship_id,
            &camp.defender_polity,
            &graph,
            &camp.entry_breach_cells,
        );
    }

    // --- Phase 0: Power, Deck State, Cooldowns, Suppression Cap & Arriving Batch-Merged Waves ---
    if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
        if rt.dirty_networks {
            if let Some(pre_rt) = snap.recomputed_deck_rt.take() {
                *rt = pre_rt;
            } else {
                crate::v2::ship::recompute_end_of_round_systems_with_data(
                    &rules_data,
                    &rules_luts,
                    rt,
                );
            }
        }
    }
    camp.days_elapsed = camp.days_elapsed.saturating_add(1);
    camp.vent_cooldown_days_left = camp.vent_cooldown_days_left.saturating_sub(1);
    camp.seal_cooldown_days_left = camp.seal_cooldown_days_left.saturating_sub(1);
    if camp.seal_core_days_left > 0 {
        camp.seal_core_days_left -= 1;
        if camp.seal_core_days_left == 0 {
            camp.sealed_cells.clear();
        }
    }
    if let Some(def_st) = world.assets.ship_internal_defenses.get_mut(target_ship_id) {
        for days in def_st.vented_disable_days.values_mut() {
            *days = days.saturating_sub(1);
        }
        def_st.vented_disable_days.retain(|_, d| *d > 0);
    }
    let today = world.clock.day;
    camp.support_requests.retain(|r| r.expiry_day >= today);

    // Update suppression days used counter (Codex M1 10-day hard cap!)
    let (h_mult, _, _) = boarding_suppression_modifiers(world, &camp.attacker_polity, target_ship_id);
    if h_mult < 10_000 {
        camp.suppression_days_used = camp.suppression_days_used.saturating_add(1).min(10);
    }

    // Resolve arriving external reinforcement waves (`arrival_day <= today`) via split-invariant batch PD!
    let mut arriving_att: Vec<BoardingWaveTransit> = Vec::new();
    let mut arriving_def: Vec<BoardingWaveTransit> = Vec::new();
    let mut still_pending: Vec<BoardingWaveTransit> = Vec::new();
    for w in camp.pending_waves.drain(..) {
        if w.arrival_day <= today {
            match w.side {
                BoardingSide::Attack => arriving_att.push(w),
                BoardingSide::Defend => arriving_def.push(w),
            }
        } else {
            still_pending.push(w);
        }
    }
    camp.pending_waves = still_pending;
    if !arriving_att.is_empty() {
        resolve_boarding_wave_batch_interception(
            world,
            &mut camp,
            BoardingSide::Attack,
            arriving_att,
            shared_sys_escort_pd,
            &graph,
        );
    }
    if !arriving_def.is_empty() {
        resolve_boarding_wave_batch_interception(
            world,
            &mut camp,
            BoardingSide::Defend,
            arriving_def,
            shared_sys_escort_pd,
            &graph,
        );
    }

    let carrier_ships = fleet_ships_in_system(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &cur_target_sys,
    );
    let (_, shuttle_hangars, att_has_hospital) = fleet_marine_and_shuttle_stats(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &cur_target_sys,
    );
    camp.shuttle_hangar_count = shuttle_hangars;
    camp.insertion_speed_mult_bp = (10_000u32 + (shuttle_hangars as u32) * 3_500).min(20_500);

    // Check early repel ONLY if NOT Approaching and ZERO attackers remain inside + ZERO pending attack waves!
    if camp.phase != BoardingPhase::Approaching
        && camp_total_attacker_interior_heads(&camp) <= 0
        && camp_pending_side_heads(&camp, BoardingSide::Attack) <= 0
    {
        world.assets.active_boardings.remove(target_ship_id);
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            &format!("【跳帮击退】「{t_name}」守军彻底肃清登舰敌军，敌方跳帮攻势瓦解！"),
        );
        return Ok(Some(msg));
    }

    let seized_before = camp.seized_cells.clone();
    let sealed_mask = mask_from_cell_set(&camp.sealed_cells);
    let (att_known_mask_before, _) =
        ship_intel::visible_structure_masks(world, &camp.attacker_polity, target_ship_id, &graph);

    // --- Freeze Immutable `DailyAlienBattleSnap` ONCE per campaign tick (closes Codex M3!) ---
    let (rift_phase, rift_days_left) = graph.rift_phase_at_day_with_luts(world.luts(), today);
    camp.current_rift_phase = rift_phase;
    let seized_mask_start = mask_from_cell_set(&camp.seized_cells);
    let silicant_power_ratio_bp: u32 = if graph.architecture_style == HullArchitectureStyle::SilicantForge {
        let powered = world
            .assets
            .ship_deck_states
            .get(target_ship_id)
            .map(|rt| !matches!(rt.weapon_gear, PowerHeatGear::Offline0))
            .unwrap_or(true);
        if !powered {
            0
        } else {
            let total_f = graph.induction_furnace_mask.count_ones().max(1);
            let alive_f = (graph.induction_furnace_mask & !seized_mask_start).count_ones();
            (alive_f * 10_000) / total_f
        }
    } else {
        10_000
    };
    let immune_escalation_bp: u16 = if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
        let organ_mask =
            graph.swarm_immune_mask | graph.swarm_heart_mask | graph.swarm_nucleus_mask;
        let damaged_organs = (seized_mask_start & organ_mask).count_ones();
        (350u32
            .saturating_mul(camp.days_elapsed)
            .saturating_add(900u32.saturating_mul(damaged_organs)))
        .min(10_000) as u16
    } else {
        0
    };
    camp.immune_escalation_bp = immune_escalation_bp;
    let alien_snap = DailyAlienBattleSnap {
        rift_phase,
        rift_phase_days_left: rift_days_left,
        silicant_power_ratio_bp,
        immune_escalation_bp,
        alive_prism_mask: graph.resonance_prism_mask & !seized_mask_start,
        starweave_sail_powered: (graph.sail_heart_mask & !seized_mask_start) != 0,
        breached_blocked_edges: camp.breached_blocked_edges.clone(),
    };

    // --- VoidOrganism Progressive Breach Healing & Finite Living Immune Spawning ---
    if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
        let heal_bp = (900u32 + (900u32 * immune_escalation_bp as u32) / 10_000) as u16;
        for (&cid, open_bp) in camp.breach_openness_bp.iter_mut() {
            if *open_bp == 0 {
                continue;
            }
            let att_present = camp
                .attacker_by_cell
                .get(&cid)
                .is_some_and(|v| v.iter().any(|s| s.heads > 0));
            let drain = if att_present { heal_bp / 2 } else { heal_bp };
            let prev = *open_bp;
            *open_bp = prev.saturating_sub(drain);
            if prev > 0 && *open_bp == 0 {
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【破口自愈闭合】生物巨兽甲壳组织完全封死 #{cid} 外部切口！",
                    camp.days_elapsed
                ));
            }
        }
        // Every 2 days, intact unseized `SwarmImmuneNode`s draw from finite `internal_reserve_heads`!
        if camp.days_elapsed % 2 == 0 {
            let alive_nodes = BoardingGraph::mask_to_cells(graph.swarm_immune_mask & !seized_mask_start);
            for nid in alive_nodes {
                let mut spawned_phago = 0i64;
                let mut spawned_stalk = 0i64;
                if let Some(ar) = world
                    .assets
                    .ship_deck_states
                    .get_mut(target_ship_id)
                    .and_then(|rt| rt.alien_runtime.as_mut())
                {
                    if ar.internal_reserve_heads > 0 {
                        if immune_escalation_bp < 4_000 {
                            spawned_phago = ar.internal_reserve_heads.min(450);
                            ar.internal_reserve_heads -= spawned_phago;
                        } else {
                            spawned_stalk = ar.internal_reserve_heads.min(220);
                            ar.internal_reserve_heads -= spawned_stalk;
                            spawned_phago = ar.internal_reserve_heads.min(250);
                            ar.internal_reserve_heads -= spawned_phago;
                        }
                    }
                }
                if spawned_phago > 0 || spawned_stalk > 0 {
                    let dst = camp.defender_by_cell.entry(nid).or_default();
                    if spawned_phago > 0 {
                        dst.push(OwnedGroundSlice {
                            owner_polity: camp.defender_polity.clone(),
                            origin_planet: "void_swarm_organism".to_string(),
                            unit_kind: GroundUnitKind::SwarmPhagocyteSwarm,
                            custom_unit_id: None,
                            heads: spawned_phago,
                            is_non_human: true,
                            carrying_sample: false,
                        });
                    }
                    if spawned_stalk > 0 {
                        dst.push(OwnedGroundSlice {
                            owner_polity: camp.defender_polity.clone(),
                            origin_planet: "void_swarm_organism".to_string(),
                            unit_kind: GroundUnitKind::SwarmAntibodyStalker,
                            custom_unit_id: None,
                            heads: spawned_stalk,
                            is_non_human: true,
                            carrying_sample: false,
                        });
                    }
                    force_transfer::normalize_owned_slices(dst);
                }
            }
        }
    }

    // --- Ironfang Destructible `blocked_edges` Breaching (2_500/day base, 5_000/day w/ Breachers/Sappers) ---
    if graph.architecture_style == HullArchitectureStyle::IronfangScrap && !camp.blocked_edge_hp_bp.is_empty() {
        let mut newly_opened = Vec::new();
        for (&(u, v), hp) in camp.blocked_edge_hp_bp.iter_mut() {
            if *hp == 0 {
                continue;
            }
            let att_u = camp.attacker_by_cell.get(&u).filter(|s| s.iter().any(|x| x.heads > 0));
            let att_v = camp.attacker_by_cell.get(&v).filter(|s| s.iter().any(|x| x.heads > 0));
            if att_u.is_none() && att_v.is_none() {
                continue;
            }
            let has_sapper = att_u
                .into_iter()
                .chain(att_v)
                .flat_map(|s| s.iter())
                .any(|x| {
                    x.heads > 0
                        && (x.is_builtin(GroundUnitKind::VoidBreacher)
                            || x.is_builtin(GroundUnitKind::SubterraneanSapper))
                });
            let chip = if has_sapper { 5_000u16 } else { 2_500u16 };
            *hp = hp.saturating_sub(chip);
            if *hp == 0 {
                newly_opened.push((u, v));
            }
        }
        for e in newly_opened {
            if !camp.breached_blocked_edges.contains(&e) {
                camp.breached_blocked_edges.push(e);
                camp.breached_blocked_edges.sort();
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【焊墙破拆】突击工兵炸开 #{}↔#{} 铁牙废料封堵墙！",
                    camp.days_elapsed, e.0, e.1
                ));
            }
        }
    }

    // --- Phase 1: Spatial Movement along `BoardingGraph` (STRICTLY 1 hop/day, ZERO teleport, `vtruth` zero-cheat!) ---
    let mut probing_unknown_cells: BTreeSet<u8> = BTreeSet::new();

    if camp.phase == BoardingPhase::Extracting {
        // Unified open-exit mask: for `VoidOrganism`, strictly breaches with `breach_openness_bp > 0` (closes Codex B6!).
        let mut exit_mask = 0u64;
        if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
            for (&c, &open_bp) in &camp.breach_openness_bp {
                if open_bp > 0 {
                    exit_mask |= BoardingGraph::cell_bit(c);
                }
            }
        } else {
            for &c in camp.seized_cells.iter().chain(camp.entry_breach_cells.iter()) {
                if !graph.cell_faces[c as usize].is_empty()
                    && (graph.enclosed_core_mask & BoardingGraph::cell_bit(c)) == 0
                {
                    exit_mask |= BoardingGraph::cell_bit(c);
                }
            }
        }
        let att_cells_snap: Vec<u8> = camp.attacker_by_cell.keys().copied().collect();
        let has_friendly_pickup = !carrier_ships.is_empty()
            || world.assets.ships.values().any(|s| {
                s.hp_milli > 0
                    && s.id != target_ship_id
                    && ship_affiliated_polity(world, &s.id).as_deref()
                        == Some(camp.attacker_polity.as_str())
                    && ship_system_id(world, &s.id).as_deref() == Some(cur_target_sys.as_str())
            });
        for cid in att_cells_snap {
            let def_in_c: i64 = camp
                .defender_by_cell
                .get(&cid)
                .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                .unwrap_or(0);
            if def_in_c > 0 {
                continue; // Must fight free before extracting from contested cell
            }
            let bit = BoardingGraph::cell_bit(cid);
            if (exit_mask & bit) != 0 && has_friendly_pickup {
                if let Some(extracted) = camp.attacker_by_cell.remove(&cid) {
                    let h: i64 = extracted.iter().map(|s| s.heads.max(0)).sum();
                    let delivery = force_transfer::return_detached_slices_with_report(
                        world,
                        &cur_target_sys,
                        carrier_ships.first().map(|s| s.as_str()),
                        extracted,
                        false,
                    );
                    camp.recent_corridor_events.push(format!(
                        "第{}日 · 【特种撤离】{h} 名突击队员经 #{cid} 破口撤回友方母舰！",
                        camp.days_elapsed
                    ));
                    // Commit physical sample reward strictly ONCE when `carrying_sample` boards a live friendly ship (closes Codex B5!).
                    if delivery.sample_delivered_to_ship {
                        let already_done = world
                            .assets
                            .ship_deck_states
                            .get(target_ship_id)
                            .and_then(|rt| rt.alien_runtime.as_ref())
                            .is_some_and(|ar| ar.sample_extracted);
                        if !already_done {
                            if let Some(ar) = world
                                .assets
                                .ship_deck_states
                                .get_mut(target_ship_id)
                                .and_then(|rt| rt.alien_runtime.as_mut())
                            {
                                ar.sample_extracted = true;
                            }
                            let owner_pid = delivery
                                .sample_owner_polity
                                .unwrap_or_else(|| camp.attacker_polity.clone());
                            if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                                let hc = world
                                    .assets
                                    .ships
                                    .get(target_ship_id)
                                    .map(|s| s.specs.hull_class)
                                    .unwrap_or(HullClass::Cruiser);
                                let (gain_bp, new_eff) =
                                    crate::v2::combat_intel::record_bio_excision_sample(
                                        world,
                                        &owner_pid,
                                        hc,
                                    );
                                camp.recent_corridor_events.push(format!(
                                    "第{}日 · 【活体样本回收成功】样本安全登舰！噬星弱点尸检进度 +{}.{}%（当前有效深度 {}.{}%）！",
                                    camp.days_elapsed,
                                    gain_bp / 100,
                                    (gain_bp % 100) / 10,
                                    new_eff / 100,
                                    (new_eff % 100) / 10
                                ));
                            } else if graph.architecture_style == HullArchitectureStyle::SilicantForge {
                                camp.recent_corridor_events.push(format!(
                                    "第{}日 · 【圣柜残片回收】突击队安全携回硅枢古纪元蓝图圣柜数据！",
                                    camp.days_elapsed
                                ));
                            }
                        }
                    }
                }
            } else if exit_mask != 0 {
                let can_drill = camp
                    .attacker_by_cell
                    .get(&cid)
                    .is_some_and(|v| slices_can_vertical_drill(v));
                if let Some(nb) = attacker_vtruth_bfs_next_hop(
                    &graph,
                    cid,
                    exit_mask,
                    sealed_mask,
                    att_known_mask_before,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    can_drill,
                ) {
                    if nb != cid {
                        if let Some(moving) = camp.attacker_by_cell.remove(&cid) {
                            let dst = camp.attacker_by_cell.entry(nb).or_default();
                            dst.extend(moving);
                            force_transfer::normalize_owned_slices(dst);
                        }
                    }
                }
            } else if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                // All exterior breaches healed shut (`open_exit_mask == 0`): pathfind to nearest `SwarmChitinWall`,
                // then execute 1-day `15%` emergency cut-out reopening `openness = 4_500` (closes Codex B6!).
                let chitin_mask = graph.swarm_chitin_mask & graph.boarding_entry_mask;
                if (chitin_mask & bit) != 0 {
                    if let Some(slices) = camp.attacker_by_cell.get_mut(&cid) {
                        let cur_h: i64 = slices.iter().map(|s| s.heads.max(0)).sum();
                        let toll = ((cur_h * 15) / 100).max(if cur_h > 1 { 1 } else { 0 });
                        let dead = force_transfer::apply_batch_casualties_largest_remainder(
                            world, slices, toll, false,
                        );
                        camp.attacker_casualties_total += dead;
                        camp.breach_openness_bp.insert(cid, 4_500);
                        camp.entry_breach_cells.insert(cid);
                        camp.recent_corridor_events.push(format!(
                            "第{}日 · 【内壁强切逃生】突击队付出 {dead} 人伤亡从 #{cid} 体壁强行切开应急逃生口！",
                            camp.days_elapsed
                        ));
                    }
                } else if chitin_mask != 0 {
                    let can_drill = camp
                        .attacker_by_cell
                        .get(&cid)
                        .is_some_and(|v| slices_can_vertical_drill(v));
                    if let Some(nb) = attacker_vtruth_bfs_next_hop(
                        &graph,
                        cid,
                        chitin_mask,
                        sealed_mask,
                        att_known_mask_before,
                        rift_phase,
                        &camp.breached_blocked_edges,
                        can_drill,
                    ) {
                        if nb != cid {
                            if let Some(moving) = camp.attacker_by_cell.remove(&cid) {
                                let dst = camp.attacker_by_cell.entry(nb).or_default();
                                dst.extend(moving);
                                force_transfer::normalize_owned_slices(dst);
                            }
                        }
                    }
                }
            }
        }
    } else if camp.phase == BoardingPhase::Established {
        // Compute attacker `vtruth` objective mask (STRICTLY masked by `att_known_mask_before`!)
        let seized_mask = mask_from_cell_set(&camp.seized_cells);
        let unseized_mask = graph.valid_cells_mask & !seized_mask;
        let known_obj_mask = match camp.mission_plan {
            BoardingMissionPlan::SabotageSpecial { target } => {
                sabotage_target_mask(&graph, target) & att_known_mask_before
            }
            BoardingMissionPlan::DestroyShip => {
                if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                    let need_immune = graph.chassis == BlockChassisTier::Medium
                        && (seized_mask & graph.swarm_immune_mask) == 0;
                    if need_immune {
                        (graph.swarm_immune_mask | graph.swarm_nucleus_mask) & att_known_mask_before
                    } else {
                        graph.swarm_nucleus_mask & att_known_mask_before
                    }
                } else {
                    (graph.engine_mask | graph.energy_pool_mask | graph.magazine_mask)
                        & att_known_mask_before
                }
            }
            BoardingMissionPlan::DelayPinning => {
                (graph.engine_mask | graph.citadel_mask) & att_known_mask_before & unseized_mask
            }
            BoardingMissionPlan::CaptureHull => match camp.doctrine.int_offense {
                BoardingIntOffense::SpearheadCore => {
                    let need_power = graph.power_engine_mask() != 0
                        && (seized_mask & graph.power_engine_mask()) == 0;
                    let obj_want = if need_power {
                        graph.citadel_mask | graph.power_engine_mask()
                    } else {
                        graph.citadel_mask
                    };
                    obj_want & att_known_mask_before & unseized_mask
                }
                BoardingIntOffense::MethodicalClear => unseized_mask,
            },
        };
        let fallback_explore_mask = {
            let unknown_unseized = unseized_mask & !att_known_mask_before;
            if unknown_unseized != 0 {
                unknown_unseized
            } else {
                unseized_mask
            }
        };
        let mut att_moves: Vec<(u8, u8, Vec<OwnedGroundSlice>)> = Vec::new();
        let att_cells_snap: Vec<u8> = camp.attacker_by_cell.keys().copied().collect();

        for cid in att_cells_snap {
            // Only advance out of seized, uncontested cells (never teleport out of an unresolved fight!)
            if !camp.seized_cells.contains(&cid) {
                continue;
            }
            let def_in_c: i64 = camp
                .defender_by_cell
                .get(&cid)
                .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                .unwrap_or(0);
            if def_in_c > 0 {
                continue;
            }
            // If rigging sabotage/demolition on target cell right now, stay put to complete rigging!
            let bit = BoardingGraph::cell_bit(cid);
            let stay_to_rig = match camp.mission_plan {
                BoardingMissionPlan::SabotageSpecial { target } => {
                    (sabotage_target_mask(&graph, target) & bit) != 0
                }
                BoardingMissionPlan::DestroyShip => {
                    let demo_mask = if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                        graph.swarm_nucleus_mask
                    } else {
                        graph.engine_mask | graph.energy_pool_mask | graph.magazine_mask
                    };
                    (demo_mask & bit) != 0 && camp.sabotage_rig_days < 2
                }
                _ => false,
            };
            if stay_to_rig {
                continue;
            }

            let can_drill = camp
                .attacker_by_cell
                .get(&cid)
                .is_some_and(|v| slices_can_vertical_drill(v));
            let target_mask = if known_obj_mask != 0 {
                known_obj_mask
            } else if matches!(camp.mission_plan, BoardingMissionPlan::CaptureHull)
                && graph.citadel_mask != 0
                && (seized_mask & graph.citadel_mask) == graph.citadel_mask
                && (graph.power_engine_mask() == 0
                    || (seized_mask & graph.power_engine_mask()) != 0)
            {
                // All CaptureHull objectives are ALREADY seized -> hold & reinforce objectives instead of wandering off!
                graph.citadel_mask | (seized_mask & graph.power_engine_mask())
            } else {
                fallback_explore_mask
            };
            if target_mask == 0 || (target_mask & bit) != 0 {
                continue;
            }
            // Pick up to 2 distinct 1-hop advance axes when holding multiple known objectives (`Bridge` + `Reactor`)
            let mut next_hops: Vec<u8> = Vec::new();
            if matches!(camp.mission_plan, BoardingMissionPlan::CaptureHull)
                && matches!(camp.doctrine.int_offense, BoardingIntOffense::SpearheadCore)
            {
                let bridge_t = graph.citadel_mask & att_known_mask_before & unseized_mask;
                let need_power = graph.power_engine_mask() != 0
                    && (seized_mask & graph.power_engine_mask()) == 0;
                let power_t = if need_power {
                    graph.power_engine_mask() & att_known_mask_before & unseized_mask
                } else {
                    0
                };
                if let Some(nb1) = attacker_vtruth_bfs_next_hop(
                    &graph,
                    cid,
                    bridge_t,
                    sealed_mask,
                    att_known_mask_before,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    can_drill,
                ) {
                    if nb1 != cid {
                        next_hops.push(nb1);
                    }
                }
                if let Some(nb2) = attacker_vtruth_bfs_next_hop(
                    &graph,
                    cid,
                    power_t,
                    sealed_mask,
                    att_known_mask_before,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    can_drill,
                ) {
                    if nb2 != cid && !next_hops.contains(&nb2) {
                        next_hops.push(nb2);
                    }
                }
            }
            if next_hops.is_empty() {
                if let Some(nb) = attacker_vtruth_bfs_next_hop(
                    &graph,
                    cid,
                    target_mask,
                    sealed_mask,
                    att_known_mask_before,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    can_drill,
                ) {
                    if nb != cid {
                        next_hops.push(nb);
                    }
                }
            }
            if next_hops.is_empty() {
                continue;
            }

            let Some(mut cur_slices) = camp.attacker_by_cell.remove(&cid) else {
                continue;
            };
            let cur_heads: i64 = cur_slices.iter().map(|s| s.heads.max(0)).sum();
            // Leave a small 10% hold detachment on already-seized CaptureHull objectives so we don't abandon them!
            let is_seized_obj = matches!(camp.mission_plan, BoardingMissionPlan::CaptureHull)
                && ((graph.citadel_mask | graph.power_engine_mask()) & bit) != 0;
            if is_seized_obj && cur_heads > 200 {
                let mut hold_slices = Vec::new();
                for sl in &mut cur_slices {
                    let hold = ((sl.heads * 35) / 100).max(if sl.heads >= 10 { 1 } else { 0 });
                    sl.heads -= hold;
                    if hold > 0 {
                        hold_slices.push(OwnedGroundSlice {
                            owner_polity: sl.owner_polity.clone(),
                            origin_planet: sl.origin_planet.clone(),
                            unit_kind: sl.unit_kind,
                            custom_unit_id: sl.custom_unit_id.clone(),
                            heads: hold,
                            is_non_human: sl.is_non_human,
                            carrying_sample: false,
                        });
                    }
                }
                force_transfer::normalize_owned_slices(&mut cur_slices);
                if !hold_slices.is_empty() {
                    camp.attacker_by_cell.insert(cid, hold_slices);
                }
            }
            let w_hops: Vec<(u8, i64)> = next_hops.iter().map(|&nb| (nb, 10)).collect();
            let split = distribute_slices_across_weighted_cells(cur_slices, &w_hops);
            for (nb, mv_slices) in split {
                if (att_known_mask_before & BoardingGraph::cell_bit(nb)) == 0 {
                    // Probing penalty evaluated strictly PRIOR to entering unknown cell!
                    probing_unknown_cells.insert(nb);
                }
                att_moves.push((cid, nb, mv_slices));
            }
        }
        for (_, nb, mv_slices) in att_moves {
            let dst = camp.attacker_by_cell.entry(nb).or_default();
            dst.extend(mv_slices);
            force_transfer::normalize_owned_slices(dst);
        }

        // Defender Spatial Movement (strictly 1 hop along `BoardingGraph`, ZERO teleport!)
        let att_occupied_mask: u64 = camp
            .attacker_by_cell
            .iter()
            .filter(|(_, v)| v.iter().any(|s| s.heads > 0))
            .fold(0u64, |acc, (&c, _)| acc | BoardingGraph::cell_bit(c));
        let def_target_mask = match camp.doctrine.int_defense {
            BoardingIntDefense::CounterSortie => {
                if att_occupied_mask != 0 {
                    att_occupied_mask
                } else {
                    graph.citadel_mask | graph.power_engine_mask()
                }
            }
            BoardingIntDefense::BulkheadHold => {
                // Hold Citadel, Power/Engine, and contested breaches
                let contested_m = att_occupied_mask & !seized_mask;
                if contested_m != 0 {
                    contested_m | graph.citadel_mask | graph.power_engine_mask()
                } else {
                    graph.citadel_mask | graph.power_engine_mask()
                }
            }
        };
        let def_cells_snap: Vec<u8> = camp.defender_by_cell.keys().copied().collect();
        let mut def_moves: Vec<(u8, Vec<OwnedGroundSlice>)> = Vec::new();
        for cid in def_cells_snap {
            let bit = BoardingGraph::cell_bit(cid);
            let att_in_c: i64 = camp
                .attacker_by_cell
                .get(&cid)
                .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                .unwrap_or(0);
            let def_in_c: i64 = camp
                .defender_by_cell
                .get(&cid)
                .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                .unwrap_or(0);
            let seized_objs = seized_mask & (graph.citadel_mask | graph.power_engine_mask());
            let other_att_cells = att_occupied_mask & !bit;
            // Under CounterSortie, a heavily outnumbering defender pocket (> 1.5x pinners) in a non-objective cell
            // breaks out its surplus force to retake seized objectives or reinforce other contested cells!
            let can_break_out = matches!(camp.doctrine.int_defense, BoardingIntDefense::CounterSortie)
                && ((graph.citadel_mask | graph.power_engine_mask()) & bit) == 0
                && att_in_c > 0
                && def_in_c > (att_in_c * 3) / 2
                && (seized_objs != 0 || other_att_cells != 0);
            if (att_occupied_mask & bit) != 0 && !can_break_out {
                continue;
            }
            // Under BulkheadHold, defenders already in Citadel/Engine/Barracks stay put
            if matches!(camp.doctrine.int_defense, BoardingIntDefense::BulkheadHold)
                && ((graph.citadel_mask | graph.power_engine_mask() | graph.barracks_mask) & bit)
                    != 0
            {
                continue;
            }
            let eff_def_target = if can_break_out {
                if seized_objs != 0 {
                    seized_objs
                } else {
                    other_att_cells
                }
            } else {
                def_target_mask
            };
            if let Some(nb) = graph.bfs_next_hop_active_with_luts(
                world.luts(),
                cid,
                eff_def_target,
                0,
                rift_phase,
                &camp.breached_blocked_edges,
                false,
            ) {
                if nb != cid {
                    if let Some(mut cur) = camp.defender_by_cell.remove(&cid) {
                        let is_obj = ((graph.citadel_mask | graph.power_engine_mask()) & bit) != 0;
                        let keep_num = if can_break_out {
                            ((att_in_c * 3) / 2).min(def_in_c)
                        } else if is_obj {
                            (def_in_c * 40) / 100
                        } else {
                            0
                        };
                        if keep_num > 0 && def_in_c > 0 {
                            let mut stay = Vec::new();
                            let mut rem_keep = keep_num;
                            for sl in &mut cur {
                                if rem_keep <= 0 {
                                    break;
                                }
                                let keep = sl.heads.min(rem_keep);
                                sl.heads -= keep;
                                rem_keep -= keep;
                                if keep > 0 {
                                    stay.push(OwnedGroundSlice {
                                        owner_polity: sl.owner_polity.clone(),
                                        origin_planet: sl.origin_planet.clone(),
                                        unit_kind: sl.unit_kind,
                                        custom_unit_id: sl.custom_unit_id.clone(),
                                        heads: keep,
                                        is_non_human: sl.is_non_human,
                                        carrying_sample: false,
                                    });
                                }
                            }
                            force_transfer::normalize_owned_slices(&mut cur);
                            if !stay.is_empty() {
                                camp.defender_by_cell.insert(cid, stay);
                            }
                        }
                        if !cur.is_empty() {
                            def_moves.push((nb, cur));
                        }
                    }
                }
            }
        }
        for (nb, mv) in def_moves {
            let dst = camp.defender_by_cell.entry(nb).or_default();
            dst.extend(mv);
            force_transfer::normalize_owned_slices(dst);
        }
    }

    // --- Phase 2: Simultaneous Per-Cell Combat via `effective_defense()` + `resolve_front_round_with_data()` ---
    let data = ground_warfare::world_data_arc(world);
    let def_has_active_hospital = graph_has_active_hospital(&graph, Some(&camp.seized_cells));
    let att_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(&camp.attacker_polity)
        .cloned()
        .unwrap_or_default();
    let def_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(&camp.defender_polity)
        .cloned()
        .unwrap_or_default();
    let att_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(&camp.attacker_polity)
        .copied()
        .unwrap_or(true);
    let def_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(&camp.defender_polity)
        .copied()
        .unwrap_or(true);

    let active_cells: Vec<u8> = camp
        .attacker_by_cell
        .keys()
        .chain(camp.defender_by_cell.keys())
        .copied()
        .collect::<BTreeSet<u8>>()
        .into_iter()
        .collect();

    let esc_start_day = bd_params.esc_start_day;
    let esc_per_day = bd_params.esc_per_day;
    let esc_cap = bd_params.esc_cap;
    let esc_bp: i128 =
        10_000 + ((camp.days_elapsed.saturating_sub(esc_start_day) as i128) * esc_per_day).min(esc_cap);
    let unc_core_gain = bd_params.unc_core_gain;
    let unc_open_gain = bd_params.unc_open_gain;
    let unc_def_rec = bd_params.unc_def_rec;
    let fr_open = bd_params.fr_open;
    let fr_flank = bd_params.fr_flank;
    let fr_core = bd_params.fr_core;
    let fr_honey = bd_params.fr_honey;
    let fr_std = bd_params.fr_std;
    let att_prob_bp = bd_params.att_prob_bp;
    let att_known_bp = bd_params.att_known_bp;
    let att_spear_bp = bd_params.att_spear_bp;
    let def_open_bp = bd_params.def_open_bp;
    let def_flank_bp = bd_params.def_flank_bp;
    let def_enc_bp = bd_params.def_enc_bp;
    let def_doc_bonus = bd_params.def_doc_bonus;
    let hosp_mort_bp = bd_params.hosp_mort_bp;
    let vac_breach_bp = bd_params.vac_breach_bp;
    let vac_unseal_bp = bd_params.vac_unseal_bp;
    let prog_base_k = bd_params.prog_base_k;
    let spd_open = bd_params.spd_open;
    let spd_flank = bd_params.spd_flank;
    let spd_enc = bd_params.spd_enc;
    let k_min = bd_params.k_min;
    let k_max = bd_params.k_max;
    let mw_open = bd_params.mw_open;
    let mw_tight = bd_params.mw_tight;
    let post_att_gain = bd_params.post_att_gain;
    let post_def_rec = bd_params.post_def_rec;
    let enc_min_delta = bd_params.enc_min_delta;
    let rout_loss_pct = bd_params.rout_loss_pct;
    let wear_breach = bd_params.wear_breach;
    let wear_std = bd_params.wear_std;
    let open_civ_bp = bd_params.open_civ_bp;
    let mut newly_discovered_mask = 0u64;
    let mut retreating_defenders: Vec<(u8, Vec<OwnedGroundSlice>)> = Vec::new();
    let mut defense_wear_cells: Vec<(u8, bool)> = Vec::new();
    let mut any_open_bay_collateral = false;
    let mut pushed_back_all_att = true;

    // Hoist society effects, gradual Lv.1..Lv.5 evolution, and deployed Vanguard Apex/Warriors ONCE per ship battle!
    let att_mil_fx =
        crate::v2::society::effects::authoritative_polity_effects(world, &camp.attacker_polity);
    let def_owner_pid = world.assets.ships.get(target_ship_id).and_then(|s| match &s.owner {
        OwnerId::Polity(pid) => Some(pid.as_str()),
        OwnerId::Corp(cid) => world.corps.get(cid).map(|c| c.host_polity_id.as_str()),
        _ => None,
    });
    let def_mil_fx = def_owner_pid
        .map(|pid| crate::v2::society::effects::authoritative_polity_effects(world, pid))
        .unwrap_or_default();
    let tc_board_w = crate::v2::society::effects::coupling_i64(
        world,
        "task_command_boarding_bonus_bp",
        1_200,
    );
    let dread_res_w = crate::v2::society::effects::coupling_i64(
        world,
        "deference_orthodoxy_dread_resist_bp",
        1_400,
    );
    let att_evo = if crate::v2::wild_factions::is_non_civilized_polity(&camp.attacker_polity) {
        crate::v2::vanguard::resolve_crisis_faction_evolution(world, &camp.attacker_polity)
    } else {
        crate::v2::vanguard::resolve_polity_army_evolution(world, &camp.attacker_polity)
    };
    let def_evo = if crate::v2::wild_factions::is_non_civilized_polity(&camp.defender_polity) {
        crate::v2::vanguard::resolve_crisis_faction_evolution(world, &camp.defender_polity)
    } else {
        crate::v2::vanguard::resolve_polity_army_evolution(world, &camp.defender_polity)
    };
    let att_fleet_sids: Vec<String> = world
        .polities
        .get(&camp.attacker_polity)
        .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
        .map(|f| f.ship_ids.clone())
        .unwrap_or_default();
    let att_vanguard = crate::v2::vanguard::collect_deployed_vanguard_for_fleet(
        world,
        &camp.attacker_polity,
        &att_fleet_sids,
    );
    let def_vanguard = def_owner_pid
        .map(|pid| {
            crate::v2::vanguard::collect_deployed_vanguard_for_fleet(
                world,
                pid,
                &[target_ship_id.to_string()],
            )
        })
        .unwrap_or_default();
    let mut vanguard_deployed_this_day = false;

    for cid in active_cells {
        let bit = BoardingGraph::cell_bit(cid);
        let att_heads: i64 = camp
            .attacker_by_cell
            .get(&cid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        let def_heads: i64 = camp
            .defender_by_cell
            .get(&cid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);

        if att_heads > 0 {
            newly_discovered_mask |= bit
                | (graph.active_neighbors(cid, rift_phase, &camp.breached_blocked_edges, false)
                    & graph.valid_cells_mask);
            // Whole-bay OpenMegaBay depressurization on breach/entry
            if (graph.open_bay_mask & bit) != 0 {
                if let Some(ref topo) = legacy_topo {
                    mark_open_megabay_depressurization(topo, cid, &mut camp.depressurized_cells);
                } else {
                    camp.depressurized_cells.insert(cid);
                }
                if (graph.civilian_accessible_mask & bit) != 0 {
                    any_open_bay_collateral = true;
                }
            }

            // --- Alien Environmental Hazard Attrition (Silicant Vacuum/Thermal, Inversewake Entropy, Swarm Acid) ---
            if graph.architecture_style != HullArchitectureStyle::ImperialModular {
                let deck_rt_h = world.assets.ship_deck_states.get(target_ship_id);
                let def_st_h = world
                    .assets
                    .ship_internal_defenses
                    .get(target_ship_id)
                    .cloned()
                    .unwrap_or_default();
                let haz_eval = effective_defense_with_snap_and_luts(
                    &rules_luts,
                    &graph,
                    deck_rt_h,
                    &def_st_h,
                    cid,
                    sealed_mask,
                    mask_from_cell_set(&camp.seized_cells),
                    Some(&alien_snap),
                );
                if haz_eval.hazard_loss_bp > 0 {
                    if let Some(slices) = camp.attacker_by_cell.get_mut(&cid) {
                        let cell_has_paladin = slices
                            .iter()
                            .any(|s| s.heads > 0 && s.is_builtin(GroundUnitKind::GenePaladin));
                        let mut sample_lost_now = false;
                        let mut haz_dead_cell = 0i64;
                        let mut orig_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();
                        for sl in slices.iter_mut() {
                            if sl.heads <= 0 || sl.is_non_human {
                                continue;
                            }
                            let eff_bp: u32 = if sl.custom_unit_id.is_some() {
                                let udef = ground_warfare::lookup_ground_unit_def(
                                    &data,
                                    sl.canonical_unit_id(),
                                );
                                match graph.architecture_style {
                                    HullArchitectureStyle::SilicantForge
                                    | HullArchitectureStyle::VoidOrganism
                                        if udef.is_some_and(|d| d.vacuum_sealed) =>
                                    {
                                        haz_eval.hazard_loss_bp / 3
                                    }
                                    HullArchitectureStyle::InversewakeRift
                                        if cell_has_paladin
                                            || udef.is_some_and(|d| d.entropy_immune) =>
                                    {
                                        200
                                    }
                                    _ => haz_eval.hazard_loss_bp,
                                }
                            } else {
                                match (graph.architecture_style, sl.unit_kind) {
                                    (
                                        HullArchitectureStyle::SilicantForge
                                        | HullArchitectureStyle::VoidOrganism,
                                        GroundUnitKind::ExoHazmatRanger,
                                    ) => haz_eval.hazard_loss_bp / 4,
                                    (
                                        HullArchitectureStyle::SilicantForge
                                        | HullArchitectureStyle::VoidOrganism,
                                        GroundUnitKind::GenePaladin,
                                    ) => haz_eval.hazard_loss_bp / 3,
                                    (HullArchitectureStyle::InversewakeRift, _) if cell_has_paladin => {
                                        200
                                    }
                                    _ => haz_eval.hazard_loss_bp,
                                }
                            };
                            if eff_bp == 0 {
                                continue;
                            }
                            let dead = if let Some(ref custom_id) = sl.custom_unit_id {
                                let key = (
                                    sl.owner_polity.clone(),
                                    custom_id.clone(),
                                    sl.carrying_sample,
                                );
                                let prev_rem = camp
                                    .custom_unit_hazard_rem
                                    .get(&key)
                                    .copied()
                                    .unwrap_or(0) as u128;
                                let total_num =
                                    prev_rem + (sl.heads as u128) * (eff_bp as u128);
                                let d = ((total_num / 10_000) as i64).min(sl.heads);
                                let next_rem = (total_num % 10_000) as u32;
                                camp.custom_unit_hazard_rem.insert(key, next_rem);
                                d
                            } else {
                                let key = (sl.owner_polity.clone(), sl.unit_kind, sl.carrying_sample);
                                let prev_rem =
                                    camp.unit_hazard_rem.get(&key).copied().unwrap_or(0) as u128;
                                let total_num =
                                    prev_rem + (sl.heads as u128) * (eff_bp as u128);
                                let d = ((total_num / 10_000) as i64).min(sl.heads);
                                let next_rem = (total_num % 10_000) as u32;
                                camp.unit_hazard_rem.insert(key, next_rem);
                                d
                            };
                            if dead > 0 {
                                sl.heads -= dead;
                                haz_dead_cell += dead;
                                *orig_dead.entry(sl.origin_planet.clone()).or_insert(0) += dead;
                                if sl.carrying_sample && sl.heads == 0 {
                                    sample_lost_now = true;
                                }
                            }
                        }
                        force_transfer::normalize_owned_slices(slices);
                        for (opl, d) in orig_dead {
                            force_transfer::deduct_origin_pool_casualties(world, &opl, d, false);
                        }
                        camp.attacker_casualties_total += haz_dead_cell;
                        if sample_lost_now {
                            camp.recent_corridor_events.push(format!(
                                "第{}日 · 【活体样本毁损】携样突击小队在 #{cid} 舱遭「{}」全灭，样本损毁！",
                                camp.days_elapsed, haz_eval.hazard_label_zh
                            ));
                        }
                    }
                    if camp
                        .attacker_by_cell
                        .get(&cid)
                        .is_some_and(|v| v.iter().all(|s| s.heads <= 0))
                    {
                        camp.attacker_by_cell.remove(&cid);
                    }
                }
            }
        }

        // Case A: Uncontested Attacker cell
        if att_heads > 0 && def_heads == 0 {
            pushed_back_all_att = false;
            if !camp.seized_cells.contains(&cid) {
                let is_enclosed_core = (graph.enclosed_core_mask & bit) != 0;
                let gain: u16 = if is_enclosed_core { unc_core_gain } else { unc_open_gain };
                let next_p = camp
                    .cell_progress_bp
                    .get(&cid)
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(gain)
                    .min(10_000);
                camp.cell_progress_bp.insert(cid, next_p);
                if next_p >= 10_000 {
                    camp.seized_cells.insert(cid);
                    camp.recent_corridor_events.push(format!(
                        "第{}日 · 【舱段占领】突击队控制 #{cid} 舱！",
                        camp.days_elapsed
                    ));
                }
            }
            continue;
        }

        // Case B: Uncontested Defender cell (reclaiming an abandoned seized cell!)
        if def_heads > 0 && att_heads == 0 {
            if camp.seized_cells.contains(&cid) || camp.cell_progress_bp.get(&cid).copied().unwrap_or(0) > 0 {
                let next_p = camp
                    .cell_progress_bp
                    .get(&cid)
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(unc_def_rec);
                camp.cell_progress_bp.insert(cid, next_p);
                if next_p == 0 {
                    camp.seized_cells.remove(&cid);
                }
            }
            continue;
        }

        if att_heads == 0 && def_heads == 0 {
            continue;
        }

        // Case C: Simultaneous Per-Cell Combat (`att_heads > 0 && def_heads > 0`)!
        let deck_rt_opt = world.assets.ship_deck_states.get(target_ship_id);
        let def_state = world
            .assets
            .ship_internal_defenses
            .get(target_ship_id)
            .cloned()
            .unwrap_or_default();
        let def_eval = effective_defense_with_snap_and_luts(
            &rules_luts,
            &graph,
            deck_rt_opt,
            &def_state,
            cid,
            sealed_mask,
            mask_from_cell_set(&camp.seized_cells),
            Some(&alien_snap),
        );

        let is_depressurized = camp.depressurized_cells.contains(&cid);
        let mut att_units: BTreeMap<String, i64> = BTreeMap::new();
        if let Some(v) = camp.attacker_by_cell.get(&cid) {
            for s in v {
                if s.heads > 0 {
                    *att_units
                        .entry(s.canonical_unit_id().to_string())
                        .or_insert(0) += s.heads;
                }
            }
        }
        let mut def_units: BTreeMap<String, i64> = BTreeMap::new();
        if let Some(v) = camp.defender_by_cell.get(&cid) {
            for s in v {
                if s.heads > 0 {
                    *def_units
                        .entry(s.canonical_unit_id().to_string())
                        .or_insert(0) += s.heads;
                }
            }
        }

        let cur_seized_mask = mask_from_cell_set(&camp.seized_cells);
        let same_deck_nbrs = graph.adj_same_deck[cid as usize] & graph.valid_cells_mask;
        let is_encircled = same_deck_nbrs != 0 && (same_deck_nbrs & !cur_seized_mask) == 0;
        let is_open_bay = (graph.open_bay_mask & bit) != 0;
        // When a non-honeycomb cell is directly flanked by an already-seized OpenMegaBay atrium (no honeycomb buffer),
        // attackers stage wide-corridor fire straight across the blown-open hall!
        let is_open_atrium_flanked = !is_open_bay
            && (graph.honeycomb_mask & bit) == 0
            && (same_deck_nbrs & cur_seized_mask & graph.open_bay_mask) != 0;
        let is_citadel_or_core = (graph.citadel_mask & bit) != 0
            || (graph.energy_pool_mask & bit) != 0
            || (graph.enclosed_core_mask & bit) != 0;
        let frontage_limit: i64 = if is_open_bay {
            fr_open
        } else if is_open_atrium_flanked {
            fr_flank
        } else if is_citadel_or_core {
            fr_core
        } else if (graph.honeycomb_mask & bit) != 0 || (graph.barracks_mask & bit) != 0 {
            fr_honey
        } else {
            fr_std
        };

        // Attacker multiplier: intel bonuses/penalties + SpearheadCore + hoisted society effects
        let mut att_mult_bp: i128 = 10_000;
        if probing_unknown_cells.contains(&cid) {
            // Task-command delegation + novelty openness boost adaptive unknown-corridor boarding;
            // rigid centralized low-openness forces pay steeper unknown-corridor probing friction.
            let probe_shift = if att_mil_fx.has_task_command { tc_board_w } else { 0 }
                - if att_mil_fx.is_centralized_mil { tc_board_w / 3 } else { 0 }
                + crate::v2::society::effects::bp_delta(att_mil_fx.theta_bp[4] - 5_000, tc_board_w)
                + (att_mil_fx.mil_org_kpi_bp - 10_000) / 5;
            let eff_prob_bp = (att_prob_bp + i128::from(probe_shift)).clamp(6_000, 11_500);
            att_mult_bp = (att_mult_bp * eff_prob_bp) / 10_000;
        } else if (att_known_mask_before & bit) != 0
            && ((graph.citadel_mask | graph.power_engine_mask() | graph.magazine_mask) & bit) != 0
        {
            att_mult_bp = (att_mult_bp * att_known_bp) / 10_000;
        }
        if camp.doctrine.int_offense == BoardingIntOffense::SpearheadCore {
            att_mult_bp = (att_mult_bp * att_spear_bp) / 10_000;
        }

        // Defender multiplier: strictly from unified `effective_defense()` + MilitaryOrganization / deference resilience
        let def_soc_shift = crate::v2::society::effects::bp_delta(
            def_mil_fx.hooks.orthodoxy_convergence_bp
                + (def_mil_fx.theta_bp[1] - 5_000) / 2
                + (def_mil_fx.mil_org_kpi_bp - 10_000) / 2,
            dread_res_w,
        );
        let mut def_mult_bp: i128 =
            (def_eval.defender_mult_bp * (10_000 + i128::from(def_soc_shift)).clamp(8_500, 12_000))
                / 10_000;
        if is_open_bay {
            def_mult_bp = (def_mult_bp * def_open_bp) / 10_000;
        } else if is_open_atrium_flanked {
            def_mult_bp = (def_mult_bp * def_flank_bp) / 10_000;
        }
        if is_encircled {
            def_mult_bp = (def_mult_bp * def_enc_bp) / 10_000;
        }
        let att_heavy_heads: i64 = att_units
            .iter()
            .filter(|(uid, _)| match GroundUnitKind::parse_str(uid.as_str()) {
                Ok(k) => matches!(
                    k,
                    GroundUnitKind::VoidBreacher
                        | GroundUnitKind::GenePaladin
                        | GroundUnitKind::IronfangJuggernaut
                        | GroundUnitKind::StarweaveCrystalGuard
                        | GroundUnitKind::SilicantAnvilWalker
                        | GroundUnitKind::InverseBoneGuard
                ),
                Err(_) => ground_warfare::lookup_ground_unit_def(&data, uid.as_str())
                    .is_some_and(|d| d.vacuum_sealed && d.attack_per_100 >= 16),
            })
            .map(|(_, &h)| h)
            .sum();
        if def_eval.antipersonnel_bp > 0 && att_heavy_heads * 2 < att_heads {
            def_mult_bp += def_eval.antipersonnel_bp;
        }
        if matches!(camp.doctrine.int_defense, BoardingIntDefense::BulkheadHold)
            && ((graph.honeycomb_mask | graph.citadel_mask | graph.barracks_mask) & bit) != 0
        {
            def_mult_bp += def_doc_bonus;
        } else if matches!(camp.doctrine.int_defense, BoardingIntDefense::CounterSortie)
            && camp.entry_breach_cells.contains(&cid)
        {
            def_mult_bp += def_doc_bonus;
        }

        let input = OpenFrontCombatInput {
            theater: CombatTheater::ShipCorridorZeroG,
            vacuum_toxic: is_depressurized,
            frontage_limit,
            defender_fort_level: 0,
            attacker_units: att_units.clone(),
            defender_units: def_units.clone(),
            attacker_doctrine: att_doc.clone(),
            defender_doctrine: def_doc.clone(),
            attacker_paladin_supplied: att_pal_ok,
            defender_paladin_supplied: def_pal_ok,
            attacker_extra_mult_bp: att_mult_bp,
            defender_extra_mult_bp: def_mult_bp,
        };
        let att_rem = camp.att_cell_rem.entry(cid).or_default();
        let def_rem = camp.def_cell_rem.entry(cid).or_default();
        let cell_vanguard_addon = ground_warfare::VanguardRoundAddon {
            att_evo: att_evo.clone(),
            def_evo: def_evo.clone(),
            att_vanguard: if !vanguard_deployed_this_day {
                att_vanguard.clone()
            } else {
                Default::default()
            },
            def_vanguard: if !vanguard_deployed_this_day {
                def_vanguard.clone()
            } else {
                Default::default()
            },
        };
        vanguard_deployed_this_day = true;
        let mut outcome = ground_warfare::resolve_front_round_with_vanguard(
            &data,
            world.try_luts(),
            &input,
            &cell_vanguard_addon,
            att_rem,
            def_rem,
        );
        ground_warfare::merge_unit_bitsets(&mut camp.active_unit_bits, outcome.active_unit_bits);
        ground_warfare::merge_unit_bitsets(
            &mut world.governance.ground_warfare.active_unit_bits,
            outcome.active_unit_bits,
        );

        // Apply `FieldHospitalBioLab` mortality reduction cleanly!
        if att_has_hospital {
            for v in outcome.attacker_losses.values_mut() {
                *v = round_div_i128((*v as i128) * hosp_mort_bp, 10_000) as i64;
            }
        }
        if def_has_active_hospital {
            for v in outcome.defender_losses.values_mut() {
                *v = round_div_i128((*v as i128) * hosp_mort_bp, 10_000) as i64;
            }
        }

        // Bounded vacuum suffocation
        if is_depressurized {
            let add_suffocation =
                |units: &BTreeMap<String, i64>, losses: &mut BTreeMap<String, i64>| {
                    for (uid, &h) in units {
                        let suff_bp: i128 = if uid.as_str() == "void_breacher" {
                            vac_breach_bp
                        } else if ground_warfare::lookup_ground_unit_def(&data, uid.as_str())
                            .is_some_and(|d| d.vacuum_sealed)
                        {
                            0
                        } else {
                            vac_unseal_bp
                        };
                        if suff_bp > 0 && h > 0 {
                            let s_dead = round_div_i128((h as i128) * suff_bp, 10_000) as i64;
                            if s_dead > 0 {
                                let cur = losses.entry(uid.clone()).or_insert(0);
                                *cur = (*cur + s_dead).min(h);
                            }
                        }
                    }
                };
            add_suffocation(&att_units, &mut outcome.attacker_losses);
            add_suffocation(&def_units, &mut outcome.defender_losses);
        }

        // Apply casualties atomically (`0` drift!)
        let att_dead = if let Some(att_slices) = camp.attacker_by_cell.get_mut(&cid) {
            force_transfer::apply_losses_to_detached_slices_by_id(
                world,
                att_slices,
                &outcome.attacker_losses,
                false,
            )
        } else {
            0
        };
        let def_dead = if let Some(def_slices) = camp.defender_by_cell.get_mut(&cid) {
            deduct_defender_cell_casualties(world, target_ship_id, def_slices, &outcome.defender_losses)
        } else {
            0
        };
        camp.attacker_casualties_total += att_dead;
        camp.defender_military_casualties_total += def_dead;

        // Clean empty cell entries
        if camp
            .attacker_by_cell
            .get(&cid)
            .is_some_and(|v| v.iter().all(|s| s.heads <= 0))
        {
            camp.attacker_by_cell.remove(&cid);
        }
        if camp
            .defender_by_cell
            .get(&cid)
            .is_some_and(|v| v.iter().all(|s| s.heads <= 0))
        {
            camp.defender_by_cell.remove(&cid);
        }

        let alive_att_c: i64 = camp
            .attacker_by_cell
            .get(&cid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        let alive_def_c: i64 = camp
            .defender_by_cell
            .get(&cid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);

        let att_has_breachers = att_heavy_heads > 0;
        defense_wear_cells.push((cid, att_has_breachers));

        // Update cell progress driven by `baked_combat.lua` (`corridor_combat`)
        let open_speed_bp: i128 = if is_open_bay {
            spd_open
        } else if is_open_atrium_flanked {
            spd_flank
        } else {
            10_000
        };
        let entry_speed_bp: i128 = if camp.entry_breach_cells.contains(&cid) {
            camp.insertion_speed_mult_bp as i128
        } else {
            10_000
        };
        let encirclement_bp: i128 = if is_encircled { spd_enc } else { 10_000 };
        let k_eff: i128 = ((((prog_base_k * def_eval.advance_rate_bp / 10_000) * open_speed_bp / 10_000)
            * entry_speed_bp
            / 10_000)
            * esc_bp
            / 10_000)
            * encirclement_bp
            / 10_000;
        let k_clamped = k_eff.clamp(k_min, k_max);
        let cur_prog = camp.cell_progress_bp.get(&cid).copied().unwrap_or(0) as i128;

        let manpower_w: i128 = if is_open_bay || is_encircled || is_open_atrium_flanked {
            mw_open
        } else {
            mw_tight
        };
        let a_score = outcome.attacker_engaged_power + (alive_att_c as i128) * manpower_w;
        let d_score = outcome.defender_engaged_power + (alive_def_c as i128) * manpower_w;

        let next_prog: i128 = if alive_att_c > 0 && alive_def_c == 0 {
            (cur_prog + post_att_gain).min(10_000)
        } else if alive_att_c == 0 && alive_def_c > 0 {
            (cur_prog - post_def_rec).max(0)
        } else if alive_att_c > 0 && alive_def_c > 0 {
            let mut delta = round_div_i128(k_clamped * (a_score - d_score), (a_score + d_score).max(1))
                .clamp(-k_clamped, k_clamped);
            if (is_encircled || is_open_atrium_flanked) && a_score > d_score {
                delta = delta.max(enc_min_delta);
            }
            (cur_prog + delta).clamp(0, 10_000)
        } else {
            cur_prog
        };

        if next_prog > 0 {
            pushed_back_all_att = false;
        }
        camp.cell_progress_bp.insert(cid, next_prog as u16);

        // Ironfang `SlagBoiler` One-Shot Explosion when contested & damaged (`cell_hp_bp <= 3_000` or progress >= 5_000)!
        if graph.architecture_style == HullArchitectureStyle::IronfangScrap
            && (graph.slag_boiler_mask & bit) != 0
            && (next_prog >= 5_000
                || world
                    .assets
                    .ship_deck_states
                    .get(target_ship_id)
                    .and_then(|rt| rt.cell_hp_bp.get(cid as usize).copied())
                    .unwrap_or(10_000)
                    <= 3_000)
        {
            let not_detonated = world
                .assets
                .ship_deck_states
                .get(target_ship_id)
                .and_then(|rt| rt.alien_runtime.as_ref())
                .is_some_and(|ar| !ar.detonated_boilers.contains(&cid));
            if not_detonated {
                if let Some(rt) = world.assets.ship_deck_states.get_mut(target_ship_id) {
                    if let Some(ar) = rt.alien_runtime.as_mut() {
                        ar.detonated_boilers.push(cid);
                    }
                    if (cid as usize) < rt.cell_hp_bp.len() {
                        rt.cell_hp_bp[cid as usize] = 0;
                    }
                    rt.mobility.effective_thrust_bp = rt.mobility.effective_thrust_bp.min(3_500);
                }
                let mut blast_dead_att = 0i64;
                if let Some(att_sl) = camp.attacker_by_cell.get_mut(&cid) {
                    let h: i64 = att_sl.iter().map(|s| s.heads.max(0)).sum();
                    let has_haz = att_sl
                        .iter()
                        .any(|s| s.heads > 0 && s.is_builtin(GroundUnitKind::ExoHazmatRanger));
                    let pct = if has_haz { 800 } else { 1_600 };
                    let want = ((h * pct) / 10_000).max(if h > 0 { 1 } else { 0 });
                    blast_dead_att += force_transfer::apply_batch_casualties_largest_remainder(
                        world, att_sl, want, false,
                    );
                }
                let mut nb_m =
                    graph.active_neighbors(cid, rift_phase, &camp.breached_blocked_edges, false);
                while nb_m != 0 {
                    let nb = nb_m.trailing_zeros() as u8;
                    nb_m &= nb_m - 1;
                    if let Some(nb_sl) = camp.attacker_by_cell.get_mut(&nb) {
                        let h: i64 = nb_sl.iter().map(|s| s.heads.max(0)).sum();
                        let want = (h * 500) / 10_000;
                        if want > 0 {
                            blast_dead_att += force_transfer::apply_batch_casualties_largest_remainder(
                                world, nb_sl, want, false,
                            );
                        }
                    }
                }
                camp.attacker_casualties_total += blast_dead_att;
                camp.recent_corridor_events.push(format!(
                    "第{}日 · 【土法锅炉炸膛】#{cid} 铁牙沸渣锅炉剧烈爆裂！攻方受波及伤亡 {blast_dead_att} 人，敌舰推进跌至 ≤35%！",
                    camp.days_elapsed
                ));
            }
        }

        if next_prog >= 10_000 && alive_att_c > 0 {
            if camp.seized_cells.insert(cid) {
                let tag = if (graph.citadel_mask & bit) != 0 {
                    "【中央舰桥失守】"
                } else if (graph.power_engine_mask() & bit) != 0 {
                    "【动力/能量核心失守】"
                } else {
                    "【舱段陷落】"
                };
                camp.recent_corridor_events.push(format!(
                    "第{}日 · {tag} 突击队夺占 #{cid} 舱！",
                    camp.days_elapsed
                ));
            }
            // Surviving defenders fall back 1 hop to a defender-held neighbor!
            // Routed defenders fleeing a depressurized OpenMegaBay suffer 20% panic casualties (`0` drift!).
            if let Some(mut def_rem_slices) = camp.defender_by_cell.remove(&cid) {
                if is_open_bay {
                    let mut rout_losses: BTreeMap<String, i64> = BTreeMap::new();
                    for sl in &def_rem_slices {
                        let r = (sl.heads * rout_loss_pct) / 100;
                        if r > 0 {
                            *rout_losses
                                .entry(sl.canonical_unit_id().to_string())
                                .or_insert(0) += r;
                        }
                    }
                    if !rout_losses.is_empty() {
                        let r_dead = deduct_defender_cell_casualties(
                            world,
                            target_ship_id,
                            &mut def_rem_slices,
                            &rout_losses,
                        );
                        camp.defender_military_casualties_total += r_dead;
                    }
                }
                let mut fallback_nb: Option<u8> = None;
                let mut nbr_m = graph.active_neighbors(
                    cid,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    false,
                ) & graph.valid_cells_mask;
                while nbr_m != 0 {
                    let nb = nbr_m.trailing_zeros() as u8;
                    nbr_m &= nbr_m - 1;
                    if !camp.seized_cells.contains(&nb) {
                        fallback_nb = Some(nb);
                        break;
                    }
                }
                if let Some(nb) = fallback_nb {
                    retreating_defenders.push((nb, def_rem_slices));
                } else {
                    // Cornered defeated pocket inside a fallen cell with ZERO unseized exits lays down arms
                    // (their physical `ship_cohorts` remain intact on the hull to convert into Prisoners on capture, 0 drift!).
                    let surr_h: i64 = def_rem_slices.iter().map(|s| s.heads.max(0)).sum();
                    if surr_h > 0 {
                        camp.recent_corridor_events.push(format!(
                            "第{}日 · 【孤舱缴械】#{cid} 舱陷落且无退路，{surr_h} 名被围守军停止抵抗！",
                            camp.days_elapsed
                        ));
                    }
                }
            }
        } else if next_prog == 0 && alive_att_c == 0 {
            camp.seized_cells.remove(&cid);
        }
    }

    for (nb, slices) in retreating_defenders {
        let dst = camp.defender_by_cell.entry(nb).or_default();
        dst.extend(slices);
        force_transfer::normalize_owned_slices(dst);
    }

    // Apply internal fortification wear (`BlastBulkheadDoor` / `AutoSentryTurret` / `HeavyCorridorCannon`)
    if !defense_wear_cells.is_empty() {
        let def_st = world
            .assets
            .ship_internal_defenses
            .entry(target_ship_id.to_string())
            .or_default();
        for (cid, has_breachers) in defense_wear_cells {
            let wear: u16 = if has_breachers { wear_breach } else { wear_std };
            let bit = BoardingGraph::cell_bit(cid);
            if (graph.honeycomb_mask & bit) != 0 || (graph.citadel_mask & bit) != 0 {
                let mut m = graph.active_neighbors(
                    cid,
                    rift_phase,
                    &camp.breached_blocked_edges,
                    false,
                );
                while m != 0 {
                    let nb = m.trailing_zeros() as u8;
                    m &= m - 1;
                    let edge = canonical_edge(cid, nb);
                    let hp = def_st.door_hp_bp.entry(edge).or_insert(10_000);
                    *hp = hp.saturating_sub(wear);
                }
            }
            if (graph.barracks_mask & bit) != 0 || (graph.citadel_mask & bit) != 0 {
                let hp = def_st.heavy_cannon_hp_bp.entry(cid).or_insert(10_000);
                *hp = hp.saturating_sub(wear / 2);
            }
            if matches!(
                graph.cell_compartments.get(cid as usize).copied().flatten(),
                Some(
                    FixedCompartment::ServiceTrunk
                        | FixedCompartment::CitadelBridge
                        | FixedCompartment::OrdnanceMagazine
                        | FixedCompartment::EnergyPool
                )
            ) {
                let hp = def_st.turret_hp_bp.entry(cid).or_insert(10_000);
                *hp = hp.saturating_sub(wear / 2);
            }
        }
    }

    // OpenMegaBay civilian collateral casualties on human ships
    if any_open_bay_collateral && faction_combat_capabilities(&camp.defender_polity).uses_human_population {
        let def_civ = count_ship_role_persons(world, target_ship_id, ShipCohortRole::Civilian)
            + count_ship_role_persons(world, target_ship_id, ShipCohortRole::Passenger);
        if def_civ > 0 {
            let def_med_bp: i128 = if def_has_active_hospital { hosp_mort_bp } else { 10_000 };
            let net_civ = round_div_i128((def_civ as i128) * open_civ_bp * def_med_bp, 10_000 * 10_000).max(1) as i64;
            let civ_dead = apply_role_scoped_casualties(world, target_ship_id, net_civ, |r| {
                matches!(r, ShipCohortRole::Civilian | ShipCohortRole::Passenger)
            })?;
            camp.defender_civilian_casualties_total += civ_dead;
        }
    }

    // Persist newly discovered cells in `ship_intel`
    if newly_discovered_mask != 0 {
        ship_intel::record_combat_cell_discovery(
            world,
            &camp.attacker_polity,
            target_ship_id,
            newly_discovered_mask,
        );
    }

    recompute_contested_frontline_graph(&graph, &mut camp);

    // --- Phase 3: Mission Plans, Fuses, & Single-Commit Deterministic Terminal Priority ---
    let mut progress_made = camp.seized_cells != seized_before;
    let seized_mask = mask_from_cell_set(&camp.seized_cells);

    // 1. Check `ScuttleDisarmed` BEFORE ticking scuttle fuse!
    let all_bridges_seized = if graph.citadel_mask != 0 {
        (seized_mask & graph.citadel_mask) == graph.citadel_mask
    } else {
        !camp.bridge_objective_cells.is_empty()
            && camp
                .bridge_objective_cells
                .iter()
                .all(|c| camp.seized_cells.contains(c))
    };
    let mut scuttle_detonated = false;
    if let Some(fuse) = camp.scuttle_fuse_days {
        if all_bridges_seized {
            camp.scuttle_fuse_days = None;
            camp.recent_corridor_events.push(format!(
                "第{}日 · 【自毁拆弹成功】突击队强夺全部中央舰桥，成功切断自毁起爆回路！",
                camp.days_elapsed
            ));
        } else if fuse <= 1 {
            camp.scuttle_fuse_days = Some(0);
            scuttle_detonated = true;
        } else {
            camp.scuttle_fuse_days = Some(fuse - 1);
        }
    }

    // 2. Mission-Plan Specific Progress (`SabotageSpecial`, `DestroyShip`, `CaptureHull`)
    let mut sabotage_destroyed_ship = false;
    let mut demo_detonated = false;
    if camp.phase == BoardingPhase::Established {
        match camp.mission_plan {
            BoardingMissionPlan::SabotageSpecial { target } => {
                let t_mask = sabotage_target_mask(&graph, target);
                let uncontested_target = BoardingGraph::mask_to_cells(t_mask)
                    .into_iter()
                    .find(|&c| {
                        let a: i64 = camp
                            .attacker_by_cell
                            .get(&c)
                            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                            .unwrap_or(0);
                        let d: i64 = camp
                            .defender_by_cell
                            .get(&c)
                            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
                            .unwrap_or(0);
                        a > 0 && d == 0
                    });
                if let Some(t_cid) = uncontested_target {
                    camp.sabotage_rig_days = camp.sabotage_rig_days.saturating_add(1);
                    progress_made = true;
                    let req_days: u8 = if target == SabotageTarget::VisceralSample { 2 } else { 1 };
                    if camp.sabotage_rig_days >= req_days {
                        if target == SabotageTarget::VisceralSample {
                            // Bind physical specimen strictly onto ONE surviving attacker slice in `t_cid` (closes Codex B5!).
                            if let Some(slices) = camp.attacker_by_cell.get_mut(&t_cid) {
                                let carrier_idx = slices
                                    .iter()
                                    .position(|s| {
                                        s.heads > 0 && s.owner_polity == camp.attacker_polity
                                    })
                                    .or_else(|| slices.iter().position(|s| s.heads > 0));
                                if let Some(ci) = carrier_idx {
                                    slices[ci].carrying_sample = true;
                                }
                                force_transfer::normalize_owned_slices(slices);
                            }
                        }
                        let (note, destroyed) =
                            execute_sabotage_payload(world, target_ship_id, &graph, target, t_cid);
                        sabotage_destroyed_ship = destroyed;
                        camp.phase = BoardingPhase::Extracting;
                        camp.recent_corridor_events.push(format!(
                            "第{}日 · 【特种破袭得手】{note} 突击队转入撤离阶段！",
                            camp.days_elapsed
                        ));
                    }
                } else {
                    camp.sabotage_rig_days = 0;
                }
            }
            BoardingMissionPlan::DestroyShip => {
                if graph.architecture_style == HullArchitectureStyle::VoidOrganism {
                    // VoidOrganism NeuralKill: Medium requires >= 1 SwarmImmuneNode cleared first (closes Codex B4/§3.2!).
                    let immune_gate_ok = graph.chassis != BlockChassisTier::Medium
                        || (seized_mask & graph.swarm_immune_mask) != 0;
                    let held_nuc = BoardingGraph::mask_to_cells(graph.swarm_nucleus_mask)
                        .into_iter()
                        .any(|c| {
                            camp.seized_cells.contains(&c)
                                && camp
                                    .defender_by_cell
                                    .get(&c)
                                    .map(|v| v.iter().map(|s| s.heads.max(0)).sum::<i64>())
                                    .unwrap_or(0)
                                    == 0
                        });
                    if camp.demo_fuse_days.is_none() {
                        if immune_gate_ok && held_nuc {
                            camp.sabotage_rig_days = camp.sabotage_rig_days.saturating_add(1);
                            progress_made = true;
                            if camp.sabotage_rig_days >= 2 {
                                camp.demo_fuse_days = Some(2);
                                // Persist absolute detonation day on ShipDeckRuntimeState so early extraction NEVER cancels detonation!
                                if let Some(ar) = world
                                    .assets
                                    .ship_deck_states
                                    .get_mut(target_ship_id)
                                    .and_then(|rt| rt.alien_runtime.as_mut())
                                {
                                    ar.pending_demo_detonation_day = Some(today + 2);
                                    ar.pending_demo_owner = Some(camp.attacker_polity.clone());
                                }
                                camp.phase = BoardingPhase::Extracting;
                                camp.recent_corridor_events.push(format!(
                                    "第{}日 · 【深核装药就绪】神经斩首引信锁定第 {} 日起爆，突击队立即全速撤离！",
                                    camp.days_elapsed,
                                    today + 2
                                ));
                            }
                        } else {
                            camp.sabotage_rig_days = 0;
                        }
                    }
                } else {
                    let eng_mask = graph.engine_mask | graph.energy_pool_mask | graph.magazine_mask;
                    let req = if matches!(graph.chassis, BlockChassisTier::Small | BlockChassisTier::Medium) {
                        1usize
                    } else {
                        2usize
                    };
                    let held_eng = BoardingGraph::mask_to_cells(eng_mask)
                        .into_iter()
                        .filter(|&c| {
                            camp.seized_cells.contains(&c)
                                && camp
                                    .defender_by_cell
                                    .get(&c)
                                    .map(|v| v.iter().map(|s| s.heads.max(0)).sum::<i64>())
                                    .unwrap_or(0)
                                    == 0
                        })
                        .count();
                    if camp.demo_fuse_days.is_none() {
                        if held_eng >= req {
                            camp.sabotage_rig_days = camp.sabotage_rig_days.saturating_add(1);
                            progress_made = true;
                            if camp.sabotage_rig_days >= 2 {
                                camp.demo_fuse_days = Some(1);
                                camp.phase = BoardingPhase::Extracting;
                                camp.recent_corridor_events.push(format!(
                                    "第{}日 · 【装药完成】毁舰爆破引信已设定（1日倒计时），突击队紧急撤离！",
                                    camp.days_elapsed
                                ));
                            }
                        } else {
                            camp.sabotage_rig_days = 0;
                        }
                    }
                }
            }
            BoardingMissionPlan::CaptureHull => {
                let def_occupied_mask: u64 = camp
                    .defender_by_cell
                    .iter()
                    .filter(|(_, v)| v.iter().any(|s| s.heads > 0))
                    .fold(0u64, |acc, (&c, _)| acc | BoardingGraph::cell_bit(c));
                let uncontested_seized = seized_mask & !def_occupied_mask;
                let bridges_held_clean = if graph.citadel_mask != 0 {
                    (uncontested_seized & graph.citadel_mask) == graph.citadel_mask
                } else {
                    all_bridges_seized
                };
                let p_mask = graph.power_engine_mask();
                let power_held = if p_mask != 0 {
                    (uncontested_seized & p_mask) != 0
                } else {
                    true
                };
                let fallback_70 = (camp.seized_cells.len() * 100)
                    >= (graph.cell_count.max(1) as usize) * 70;
                let objs_held = if graph.citadel_mask != 0 && p_mask != 0 {
                    bridges_held_clean && power_held
                } else {
                    fallback_70
                };
                if objs_held {
                    camp.hold_objectives_days = camp.hold_objectives_days.saturating_add(1);
                    progress_made = true;
                } else {
                    camp.hold_objectives_days = 0;
                }
            }
            BoardingMissionPlan::DelayPinning => {}
        }
    } else if camp.phase == BoardingPhase::Extracting {
        if let Some(df) = camp.demo_fuse_days {
            if df == 0 {
                demo_detonated = true;
            } else {
                camp.demo_fuse_days = Some(df - 1);
            }
        }
    }

    if progress_made {
        camp.stall_days = 0;
    } else {
        camp.stall_days = camp.stall_days.saturating_add(1);
    }

    if camp.recent_corridor_events.len() > 14 {
        let drain = camp.recent_corridor_events.len() - 14;
        camp.recent_corridor_events.drain(0..drain);
    }

    let rem_att_interior = camp_total_attacker_interior_heads(&camp);
    let rem_att_pending = camp_pending_side_heads(&camp, BoardingSide::Attack);
    let rem_def_armed = camp_total_defender_interior_heads(&camp);
    let seized_any_objective =
        (seized_mask & (graph.citadel_mask | graph.power_engine_mask())) != 0
            || !camp.seized_cells.is_empty();

    // --- Single-Commit Deterministic Terminal Priority:
    //     ShipDestroyed > ScuttleDisarmed > ScuttleDetonated > Captured > ExtractingComplete > Repelled > HardCapTimeout ---

    // Terminal 1: ShipDestroyed (external kill, magazine cookoff, or DestroyShip internal detonation!)
    let cur_hp = world
        .assets
        .ships
        .get(target_ship_id)
        .map(|s| s.hp_milli)
        .unwrap_or(0);
    if cur_hp <= 0 || sabotage_destroyed_ship || demo_detonated {
        let reason = if demo_detonated {
            "跳帮特种装药内部引爆沉没"
        } else if sabotage_destroyed_ship {
            "弹药库破袭殉爆沉没"
        } else {
            "船体结构毁灭"
        };
        let msg = destroy_boarded_ship_cleanly(world, camp, reason);
        return Ok(Some(msg));
    }

    // Terminal 2: ScuttleDetonated
    if scuttle_detonated {
        let msg = destroy_boarded_ship_cleanly(world, camp, "守方自毁起爆引信引爆");
        return Ok(Some(msg));
    }

    // Terminal 3: Captured (`CaptureHull` only, strictly honoring `can_capture_hull`! Ironfang Warboss Throne = 1-day rout!)
    let rem_def_pending = camp_pending_side_heads(&camp, BoardingSide::Defend);
    let can_capture_this_hull = graph.architecture_style.can_capture_hull_with_data(&rules_data)
        && faction_combat_capabilities(&camp.defender_polity).can_capture_hull;
    let ironfang_throne_held = graph.architecture_style == HullArchitectureStyle::IronfangScrap
        && graph.warboss_throne_mask != 0
        && (seized_mask & graph.warboss_throne_mask) == graph.warboss_throne_mask;
    let hold_days_req = if ironfang_throne_held {
        bd_params.hold_days_throne
    } else if graph.open_bay_mask.count_ones() >= 5 && graph.honeycomb_mask == 0 {
        bd_params.hold_days_open_hull
    } else {
        bd_params.hold_days_standard
    };
    if matches!(camp.mission_plan, BoardingMissionPlan::CaptureHull)
        && can_capture_this_hull
        && rem_att_interior > 0
        && (camp.hold_objectives_days >= hold_days_req
            || (rem_def_armed == 0 && rem_def_pending == 0 && seized_any_objective))
    {
        world.assets.active_boardings.remove(target_ship_id);
        let capture_note = finalize_intact_ship_capture(world, camp, &carrier_ships)?;
        return Ok(Some(capture_note));
    }

    // Terminal 4: Extracting Complete (SabotageSpecial cleanly extracted!)
    if camp.phase == BoardingPhase::Extracting && rem_att_interior <= 0 && rem_att_pending <= 0 {
        world.assets.active_boardings.remove(target_ship_id);
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            &format!("【跳帮破袭撤离完成】突击队完成对「{t_name}」的破袭任务并安全撤离！"),
        );
        return Ok(Some(msg));
    }

    // Terminal 5: Repelled (NEVER repels while `Approaching`!)
    let overwhelmed_at_beachhead = camp.seized_cells.is_empty()
        && camp.days_elapsed >= 4
        && rem_att_pending == 0
        && rem_def_armed >= rem_att_interior.saturating_mul(2)
        && matches!(camp.doctrine.int_defense, BoardingIntDefense::CounterSortie);
    if camp.phase != BoardingPhase::Approaching
        && (rem_att_interior <= 0 && rem_att_pending <= 0
            || (pushed_back_all_att && camp.seized_cells.is_empty() && camp.days_elapsed >= 3)
            || overwhelmed_at_beachhead)
    {
        world.assets.active_boardings.remove(target_ship_id);
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let att_cas = camp.attacker_casualties_total;
        let def_cas = camp.defender_military_casualties_total;
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            &format!(
                "【跳帮击退】「{t_name}」守军依托蜂窝承重隔墙与兵营防爆闸门反击奏效，将登舰敌军全部逐出气闸（敌军伤亡 {att_cas} 人，守军伤亡 {def_cas} 人）！"
            ),
        );
        return Ok(Some(msg));
    }

    // Terminal 6: HardCapTimeout (non-resetting tier cap `15/25/35/50d` OR `stall_days >= stall_days_limit`)
    let cap_days = camp.max_duration_days.max(15) as u32;
    let stall_limit = bd_params.stall_days_limit;
    if camp.days_elapsed >= cap_days || camp.stall_days >= stall_limit {
        world.assets.active_boardings.remove(target_ship_id);
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = conclude_boarding_repatriate_only(
            world,
            camp,
            &format!("【跳帮僵持终止】「{t_name}」舰内巷战久攻不下达到持续上限，残部有序脱离撤回母舰。"),
        );
        return Ok(Some(msg));
    }

    // Optional Defender AI emergency action trigger (VentFrontline / SealCore / rare ScuttleCharge <=20%)
    if world
        .polities
        .get(&camp.defender_polity)
        .is_some_and(|p| matches!(p.controller, ControllerKind::Ai { .. }))
    {
        let camp_id_clone = camp.campaign_id.clone();
        let def_pid_clone = camp.defender_polity.clone();
        let can_seal = camp.seal_cooldown_days_left == 0 && camp.seal_core_days_left == 0;
        let can_vent = camp.vent_cooldown_days_left == 0;
        let core_threatened = camp.contested_cells.iter().any(|&c| {
            (graph.active_neighbors(
                c,
                camp.current_rift_phase,
                &camp.breached_blocked_edges,
                false,
            ) & (graph.citadel_mask | graph.enclosed_core_mask))
                != 0
        });
        world
            .assets
            .active_boardings
            .insert(target_ship_id.to_string(), camp);
        if can_seal && core_threatened {
            let _ = trigger_boarding_emergency(
                world,
                &def_pid_clone,
                &camp_id_clone,
                target_ship_id,
                BoardingEmergencyAction::SealCore,
                None,
            );
        } else if can_vent {
            let _ = trigger_boarding_emergency(
                world,
                &def_pid_clone,
                &camp_id_clone,
                target_ship_id,
                BoardingEmergencyAction::VentFrontline,
                None,
            );
        }
        return Ok(None);
    }

    world
        .assets
        .active_boardings
        .insert(target_ship_id.to_string(), camp);
    Ok(None)
}

/// Complete whole-ship intact capture (`【跳帮夺舰】`) for BOTH human and wild captors with `0` `OriginCohort` drift!
/// - Human captures Human: converts original crew/marines to `Prisoner`, returns allied slices, stations primary guard detachment;
/// - Wild captures Human: calls `force_transfer::evacuate_human_ship_for_wild_capture` (15% casualties, 85% back to `origin_planet` -> ZERO human cohorts on wild hull!);
/// - Human captures Wild: clean ownership transfer + Marine prize guard detachment.
fn finalize_intact_ship_capture(
    world: &mut WorldV2,
    camp: ShipBoardingCampaign,
    carrier_ships: &[ShipId],
) -> Result<String, CoreError> {
    let target_sid = camp.target_ship_id.clone();
    let ship_name = world
        .assets
        .ships
        .get(&target_sid)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| target_sid.clone());
    let att_pol_name = world
        .polities
        .get(&camp.attacker_polity)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| camp.attacker_polity.clone());
    let def_pol_name = world
        .polities
        .get(&camp.defender_polity)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| camp.defender_polity.clone());

    let att_uses_human = faction_combat_capabilities(&camp.attacker_polity).uses_human_population;
    let def_uses_human = faction_combat_capabilities(&camp.defender_polity).uses_human_population;

    // Return any in-flight pending waves safely to their launching ships first (`0` drift!)
    for wave in camp.pending_waves {
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            wave.source_ship_id.as_deref(),
            wave.slices,
            false,
        );
    }

    if !att_uses_human {
        // Wild Faction capturing a ship (closes Codex B5 & Party A-B2: ZERO human cohorts parked on a Wild hull!)
        if let Some(old_pol) = world.polities.get_mut(&camp.defender_polity) {
            for flt in old_pol.fleets.values_mut() {
                flt.ship_ids.retain(|x| x != &target_sid);
            }
        }
        let (evac_dead, evac_saved) = if def_uses_human {
            force_transfer::evacuate_human_ship_for_wild_capture(world, &target_sid)
        } else {
            (0, 0)
        };
        if let Some(ship) = world.assets.ships.get_mut(&target_sid) {
            ship.owner = OwnerId::Polity(camp.attacker_polity.clone());
            ship.fleet_id = Some(camp.attacker_fleet_id.clone());
            ship.crew_assigned = 0;
            ship.hp_milli = ship.hp_milli.max(1);
        }
        if let Some(pol) = world.polities.get_mut(&camp.attacker_polity) {
            if let Some(flt) = pol.fleets.get_mut(&camp.attacker_fleet_id) {
                if !flt.ship_ids.contains(&target_sid) {
                    flt.ship_ids.push(target_sid.clone());
                }
            }
        }
        if let Some(dmg) = world.assets.ship_damage_profiles.get_mut(&target_sid) {
            dmg.limp_home = None;
        }
        // Any stray human attacker slices (should be none, but guard defensively!) return safely
        for slices in camp.attacker_by_cell.into_values() {
            force_transfer::return_detached_slices_safely(
                world,
                &camp.system_id,
                None,
                slices,
                false,
            );
        }
        let msg = format!(
            "【跳帮夺舰·异构劫持】{att_pol_name}强行夺占「{ship_name}」（原舰人类乘员阵亡 {evac_dead} 人，{evac_saved} 名幸存者乘逃生舱平安撤返各自原籍星球人口池，零人口黑洞）！"
        );
        world
            .assets
            .ship_chronicles
            .entry(target_sid)
            .or_default()
            .push(format!("{} · {msg}", world.clock.format_date()));
        return Ok(msg);
    }

    // Human Polity capturing a Human or Wild ship
    let prisoners_taken = if def_uses_human {
        convert_captured_cohorts_to_prisoners(
            world,
            &target_sid,
            OwnerId::Polity(camp.attacker_polity.clone()),
        )?
    } else {
        if let Some(old_pol) = world.polities.get_mut(&camp.defender_polity) {
            for flt in old_pol.fleets.values_mut() {
                flt.ship_ids.retain(|x| x != &target_sid);
            }
        }
        if let Some(ship) = world.assets.ships.get_mut(&target_sid) {
            ship.owner = OwnerId::Polity(camp.attacker_polity.clone());
            ship.fleet_id = None;
            ship.crew_assigned = 0;
        }
        // If capturing a Starweave Crystal Ark, zero its remaining soul quota and reconcile (`committed -> lost` once!).
        if camp.defender_polity == crate::v2::wild_factions::WILD_STARWEAVE_ID {
            if let Some(ar) = world
                .assets
                .ship_deck_states
                .get_mut(&target_sid)
                .and_then(|rt| rt.alien_runtime.as_mut())
            {
                ar.starweave_soul_quota = 0;
            }
            crate::v2::wild_factions::reconcile_starweave_souls(world);
        }
        0
    };

    // Attach prize hull to the victorious fleet in tow
    if let Some(pol) = world.polities.get_mut(&camp.attacker_polity) {
        if let Some(flt) = pol.fleets.get_mut(&camp.attacker_fleet_id) {
            if !flt.ship_ids.contains(&target_sid) {
                flt.ship_ids.push(target_sid.clone());
            }
        }
    }
    if let Some(ship) = world.assets.ships.get_mut(&target_sid) {
        ship.fleet_id = Some(camp.attacker_fleet_id.clone());
        ship.hp_milli = ship.hp_milli.max(1);
    }

    // Settle all surviving `attacker_by_cell` slices atomically (`0` drift!):
    // - Allied slices return cleanly to their own fleet;
    // - Primary attacker leaves up to 5,000 Marines as prize guard on `target_sid` and returns surplus to `carrier_ships`!
    let mut primary_slices: Vec<OwnedGroundSlice> = Vec::new();
    let mut allied_slices: Vec<OwnedGroundSlice> = Vec::new();
    for slices in camp.attacker_by_cell.into_values() {
        for sl in slices {
            if sl.heads <= 0 || sl.is_non_human {
                continue;
            }
            if sl.owner_polity == camp.attacker_polity {
                primary_slices.push(sl);
            } else {
                allied_slices.push(sl);
            }
        }
    }
    force_transfer::normalize_owned_slices(&mut primary_slices);
    force_transfer::normalize_owned_slices(&mut allied_slices);

    if !allied_slices.is_empty() {
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            None,
            allied_slices,
            false,
        );
    }

    let primary_total: i64 = primary_slices.iter().map(|s| s.heads).sum();
    let guard_div = bd_world_i64(world, "prisoners_and_reverse_engineering/prize_guard_crew_div", 5).max(1);
    let guard_max = bd_world_i64(world, "prisoners_and_reverse_engineering/prize_guard_max_heads", 5_000).max(0);
    let guard_budget = (primary_total / guard_div).clamp(0, guard_max);
    let mut guard_slices: Vec<OwnedGroundSlice> = Vec::new();
    let mut return_slices: Vec<OwnedGroundSlice> = Vec::new();
    let mut rem_guard = guard_budget;
    for mut sl in primary_slices {
        let take_g = sl.heads.min(rem_guard);
        if take_g > 0 {
            rem_guard -= take_g;
            sl.heads -= take_g;
            guard_slices.push(OwnedGroundSlice {
                owner_polity: sl.owner_polity.clone(),
                origin_planet: sl.origin_planet.clone(),
                unit_kind: sl.unit_kind,
                custom_unit_id: sl.custom_unit_id.clone(),
                heads: take_g,
                is_non_human: false,
                carrying_sample: false,
            });
        }
        if sl.heads > 0 {
            return_slices.push(sl);
        }
    }
    if !guard_slices.is_empty() {
        force_transfer::deposit_slices_onto_ship(world, &target_sid, guard_slices, false);
    }
    if !return_slices.is_empty() {
        force_transfer::return_detached_slices_safely(
            world,
            &camp.system_id,
            carrier_ships.first().map(|s| s.as_str()),
            return_slices,
            false,
        );
    }
    force_transfer::sync_ship_deck_cell_cohorts(world, &target_sid);

    if let Some(dmg) = world.assets.ship_damage_profiles.get_mut(&target_sid) {
        dmg.limp_home = None;
    }
    if let Some(city) = world.assets.space_cities.get_mut(&target_sid) {
        city.last_owner_account = Some(AccountId::Polity(camp.attacker_polity.clone()));
    }

    let chronicle_entry = format!(
        "{} · 【跳帮夺舰】{att_pol_name}陆战队历经 {} 日多甲板巷战攻占中央舰桥与聚变核心，自 {def_pol_name} 手中整舰俘获「{ship_name}」（收容战俘 {prisoners_taken} 人，平民伤亡 {} 人；需重新委派本国舰员方可开火操舰） {FOREIGN_PRIZE_TAG_PREFIX}{}]",
        world.clock.format_date(),
        camp.days_elapsed,
        camp.defender_civilian_casualties_total,
        camp.defender_polity
    );
    world
        .assets
        .ship_chronicles
        .entry(target_sid)
        .or_default()
        .push(chronicle_entry);

    Ok(format!(
        "【跳帮夺舰】{att_pol_name}陆战队攻占「{ship_name}」中央舰桥与聚变核心，整舰完好俘获易主（收容战俘 {prisoners_taken} 人，战舰可拖回母港留用改装或逆向拆解外国独门技术）！"
    ))
}

// ============================= 8. Command 2: ManageShipPrisoners =============================

pub fn manage_ship_prisoners(
    world: &mut WorldV2,
    seat: &Seat,
    ship_id: &str,
    action: &str,
    ransom_price: Option<Milli>,
) -> Result<String, CoreError> {
    reconcile_or_migrate_ship_cohorts(world);

    let (ship_name, ship_owner) = {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        (ship.name.clone(), ship.owner.clone())
    };

    let captor_account = match (seat, &ship_owner) {
        (Seat::Lord { polity_id }, OwnerId::Polity(owner_pid)) if polity_id == owner_pid => {
            AccountId::Polity(polity_id.clone())
        }
        (Seat::Corp { corp_id }, OwnerId::Corp(owner_cid)) if corp_id == owner_cid => {
            AccountId::Corp(corp_id.clone())
        }
        _ => {
            return Err(CoreError::InvalidAction(
                "仅舰船当前所属领主或企业席位可处置该舰收容的战俘队列".into(),
            ));
        }
    };

    let prisoner_cohorts: Vec<ShipOriginCohort> = world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| {
            cs.iter()
                .filter(|c| c.role == ShipCohortRole::Prisoner && c.persons > 0)
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let total_prisoners: i64 = prisoner_cohorts.iter().map(|c| c.persons).sum();
    if total_prisoners <= 0 {
        return Err(CoreError::InvalidAction(format!(
            "舰船「{ship_name}」当前无在押战俘队列"
        )));
    }

    let clean_action = action.trim().to_ascii_lowercase();
    match clean_action.as_str() {
        "repatriate" => {
            let by_planet = repatriate_prisoners_from_ship(world, ship_id, true)?;
            let returned_sum: i64 = by_planet.values().copied().sum();
            let note = format!(
                "【战俘遣返】「{ship_name}」无偿遣返 {returned_sum} 名战俘回归各自来源行星平民人口池（涉及 {} 颗来源星）。",
                by_planet.len()
            );
            world
                .assets
                .ship_chronicles
                .entry(ship_id.to_string())
                .or_default()
                .push(format!("{} · {note}", world.clock.format_date()));
            Ok(note)
        }
        "ransom" => {
            let default_ask = compute_suggested_ransom_price_for_world(world, total_prisoners);
            let requested_total = ransom_price.unwrap_or(default_ask);
            if requested_total.raw() < 0 {
                return Err(CoreError::InvalidAction("战俘赎金报价不可为负数".into()));
            }

            // Group prisoners by their authoritative OriginPolity
            let mut persons_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();
            for c in &prisoner_cohorts {
                if let Some(orig_pid) = find_polity_for_origin_pool(world, &c.origin_planet) {
                    *persons_by_polity.entry(orig_pid).or_insert(0) += c.persons;
                }
            }

            // Settle real cash `OriginPolity -> CaptorAccount` bounded strictly by each origin polity's real treasury balance!
            let mut total_ransom_paid = Milli::ZERO;
            let mut rem_ask_raw = requested_total.raw();
            let pol_entries: Vec<(PolityId, i64)> = persons_by_polity.into_iter().collect();
            for (idx, (orig_pid, p_cnt)) in pol_entries.iter().enumerate() {
                let share_raw = if idx + 1 == pol_entries.len() {
                    rem_ask_raw.max(0)
                } else {
                    (((requested_total.raw() as i128) * (*p_cnt as i128))
                        / (total_prisoners as i128)) as i64
                };
                rem_ask_raw = (rem_ask_raw - share_raw).max(0);

                let orig_acc = AccountId::Polity(orig_pid.clone());
                if orig_acc == captor_account || share_raw <= 0 {
                    continue;
                }
                let avail_bal = world.ledger.balance(&orig_acc);
                let actual_pay = Milli(share_raw.min(avail_bal.raw()).max(0));
                if actual_pay > Milli::ZERO {
                    world.ledger.transfer(
                        orig_acc,
                        captor_account.clone(),
                        actual_pay,
                        format!("prisoner_ransom:{ship_id}:{orig_pid}"),
                        None,
                    )?;
                    if let Some(orig_pol) = world.polities.get_mut(orig_pid) {
                        orig_pol.last_monthly_expense += actual_pay;
                    }
                    if let AccountId::Polity(ref cap_pid) = captor_account {
                        if let Some(cap_pol) = world.polities.get_mut(cap_pid) {
                            cap_pol.last_monthly_tax_revenue += actual_pay;
                        }
                    }
                    total_ransom_paid += actual_pay;
                }
            }

            let by_planet = repatriate_prisoners_from_ship(world, ship_id, true)?;
            let returned_sum: i64 = by_planet.values().copied().sum();
            let note = format!(
                "【战俘赎回】「{ship_name}」完成战俘赎买交割：实收赎金 {} Cr，{returned_sum} 名战俘全数遣返原籍星球平民池。",
                fmt_milli(total_ransom_paid)
            );
            world
                .assets
                .ship_chronicles
                .entry(ship_id.to_string())
                .or_default()
                .push(format!("{} · {note}", world.clock.format_date()));
            Ok(note)
        }
        other => Err(CoreError::InvalidAction(format!(
            "未知战俘处置指令 `{other}`（支持 `repatriate` 无偿遣返 或 `ransom` 赎金交割遣返）"
        ))),
    }
}

pub fn compute_suggested_ransom_price_for_world(world: &WorldV2, prisoner_persons: i64) -> Milli {
    if prisoner_persons <= 0 {
        return Milli::ZERO;
    }
    if let Some(ref data_arc) = world.runtime_data {
        if let Ok(out) = crate::v2::policy_host::eval_data_lua_policy(
            data_arc,
            "combat/boarding_and_ground.lua",
            "evaluate_prisoner_ransom",
            &serde_json::json!({ "prisoner_persons": prisoner_persons }),
        ) {
            if let Some(m) = out.get("suggested_ransom_milli").and_then(|v| v.as_i64()) {
                return Milli(m.max(0));
            }
        }
    }
    compute_suggested_ransom_price(prisoner_persons)
}

#[inline]
pub fn compute_suggested_ransom_price(prisoner_persons: i64) -> Milli {
    if prisoner_persons <= 0 {
        return Milli::ZERO;
    }
    let base = bd_static_i64("prisoners_and_reverse_engineering/ransom_base_milli", 60_000) as i128;
    let per_p = bd_static_i64("prisoners_and_reverse_engineering/ransom_per_prisoner_milli", 12) as i128;
    let cap = bd_static_i64("prisoners_and_reverse_engineering/ransom_cap_milli", 2_400_000).max(base as i64) as i128;
    let raw = (base + (prisoner_persons as i128) * per_p).clamp(base, cap) as i64;
    Milli(raw)
}

// ============================= 9. Command 3: ReverseEngineerCapturedShip =============================

pub fn extract_captured_foreign_source(
    world: &WorldV2,
    ship_id: &str,
    viewer_host_polity: &str,
) -> Option<String> {
    if let Some(entries) = world.assets.ship_chronicles.get(ship_id) {
        for e in entries.iter().rev() {
            if let Some(pos) = e.find(FOREIGN_PRIZE_TAG_PREFIX) {
                let after = &e[pos + FOREIGN_PRIZE_TAG_PREFIX.len()..];
                if let Some(end) = after.find(']') {
                    let src_pid = after[..end].trim();
                    if !src_pid.is_empty() && src_pid != viewer_host_polity {
                        return Some(src_pid.to_string());
                    }
                }
            }
            if e.contains("【跳帮夺舰】") {
                return Some("foreign_prize".to_string());
            }
        }
    }
    let ship = world.assets.ships.get(ship_id)?;
    if let Some(bp_corp) = world
        .corps
        .values()
        .find(|c| c.blueprints.contains_key(&ship.blueprint_id))
    {
        if bp_corp.host_polity_id != viewer_host_polity {
            return Some(bp_corp.host_polity_id.clone());
        }
    }
    None
}

pub fn is_already_reverse_engineered(world: &WorldV2, ship_id: &str) -> bool {
    world
        .assets
        .ship_chronicles
        .get(ship_id)
        .is_some_and(|entries| entries.iter().any(|e| e.contains(REVERSE_ENGINEERED_MARKER)))
}

pub fn is_ship_docked_at_friendly_starport(
    world: &WorldV2,
    ship_id: &str,
    host_polity_id: &str,
    beneficiary_corp_id: Option<&str>,
) -> bool {
    if world.assets.active_boardings.contains_key(ship_id) {
        return false;
    }
    let Some(sys_id) = ship_system_id(world, ship_id) else {
        return false;
    };
    let Some(sys) = world.galaxy.systems.get(&sys_id) else {
        return false;
    };
    if sys.occupied_by.is_some() {
        return false;
    }
    // Check live hostile ships in orbit rather than yesterday's cached blockaded_days counter
    let has_live_hostiles = world.assets.ships.values().any(|other| {
        other.hp_milli > 0
            && ship_system_id(world, &other.id).as_deref() == Some(sys_id.as_str())
            && ship_affiliated_polity(world, &other.id)
                .is_some_and(|op| op != host_polity_id && polities_at_war(world, host_polity_id, &op))
    });
    if has_live_hostiles {
        return false;
    }
    let friendly_owned_sys = sys.owner_polity.as_deref() == Some(host_polity_id);
    let has_op_planet = sys.planet_ids.iter().any(|pl_id| {
        world.galaxy.planets.get(pl_id).is_some_and(|p| {
            p.owner_polity.as_deref() == Some(host_polity_id)
                && p.stage == ColonizationStage::Operational
        })
    });
    let has_corp_yard = beneficiary_corp_id
        .and_then(|cid| world.corps.get(cid))
        .is_some_and(|c| {
            c.hq_system_id == sys_id || c.branches.iter().any(|b| b.system_id == sys_id)
        });
    (friendly_owned_sys && has_op_planet) || has_corp_yard
}

/// Inspect and non-destructively disassemble spare foreign subsystems aboard a captured prize hull
/// docked at a friendly shipyard/starport, awarding real `patent_ecosystem` frontier progress /
/// generation breakthroughs + `corp_science` physics & material characterization gains while
/// preserving the captured Capital/Titan hull intact!
pub fn reverse_engineer_captured_ship(
    world: &mut WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    ensure_patent_ecosystem_initialized(world);

    let (ship_name, ship_owner, hull_class) = {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        (ship.name.clone(), ship.owner.clone(), ship.specs.hull_class)
    };

    let (host_polity_id, beneficiary_corp_id): (PolityId, String) = match seat {
        Seat::Lord { polity_id } => {
            if ship_owner != OwnerId::Polity(polity_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "仅可对本国海军已俘获接管的战利舰执行逆向工程测绘".into(),
                ));
            }
            let cid = world
                .corps
                .values()
                .find(|c| c.host_polity_id == *polity_id)
                .map(|c| c.id.clone())
                .unwrap_or_else(|| world.player_corp_id.clone());
            (polity_id.clone(), cid)
        }
        Seat::Corp { corp_id } => {
            let corp_host = world
                .corps
                .get(corp_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
                .host_polity_id
                .clone();
            let authorized = ship_owner == OwnerId::Corp(corp_id.clone())
                || ship_owner == OwnerId::Polity(corp_host.clone());
            if !authorized {
                return Err(CoreError::InvalidAction(
                    "该舰既非本公司资产亦非宗主国海军在港战利舰，无权登舰拆解测绘".into(),
                ));
            }
            (corp_host, corp_id.clone())
        }
        Seat::System => {
            return Err(CoreError::InvalidAction("系统席位不执行逆向工程".into()));
        }
    };

    if is_already_reverse_engineered(world, ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "战利舰「{ship_name}」已完成过全套外国子系统逆向测绘，不可重复刷取科研进度"
        )));
    }

    let Some(foreign_src) = extract_captured_foreign_source(world, ship_id, &host_polity_id) else {
        return Err(CoreError::InvalidAction(format!(
            "「{ship_name}」并非跳帮俘获的外国战利舰，无可逆向解析的异国独门技术"
        )));
    };

    if !is_ship_docked_at_friendly_starport(
        world,
        ship_id,
        &host_polity_id,
        Some(beneficiary_corp_id.as_str()),
    ) {
        return Err(CoreError::InvalidAction(format!(
            "战利舰「{ship_name}」必须先拖回本国安全星港或总装船坞星系停靠，方可开展逆向测绘"
        )));
    }

    let topo = build_ship_topology(world, ship_id)
        .ok_or_else(|| CoreError::InvalidAction("无法读取战利舰内部积木结构".into()))?;

    // Choose the 2 most prominent technological frontiers embodied by this captured hull's blocks
    let mut primary_frontier = match topo.chassis {
        BlockChassisTier::Capital | BlockChassisTier::Titan => TechFrontier::KeelGravityMaterials,
        BlockChassisTier::Medium => TechFrontier::MagneticTorchPropulsion,
        BlockChassisTier::Small => TechFrontier::HeavyNavalOrdnance,
    };
    let mut secondary_frontier = TechFrontier::MagneticTorchPropulsion;
    if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::FireControlSupercomputer))
    {
        secondary_frontier = TechFrontier::FireControlSupercomputing;
    } else if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::HeavyTurretOrSpinalMount))
    {
        secondary_frontier = TechFrontier::HeavyNavalOrdnance;
    } else if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::ThermalRadiatorWing))
    {
        secondary_frontier = TechFrontier::ThermalSuperconductors;
    }
    if secondary_frontier == primary_frontier {
        primary_frontier = TechFrontier::HeavyNavalOrdnance;
    }

    let chassis_str = match topo.chassis {
        BlockChassisTier::Small => "small",
        BlockChassisTier::Medium => "medium",
        BlockChassisTier::Capital => "capital",
        BlockChassisTier::Titan => "titan",
    };
    let hull_scale_str = match hull_class {
        HullClass::Battleship => "battleship",
        HullClass::Cruiser | HullClass::Destroyer => "cruiser_destroyer",
        _ => "small",
    };
    let re_policy = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/boarding_and_ground.lua",
        "evaluate_reverse_engineering",
        &serde_json::json!({
            "chassis_tier": chassis_str,
            "hull_scale": hull_scale_str,
        }),
    )?;
    let base_work_gain = Milli(
        re_policy
            .get("primary_work_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(110_000),
    );
    let secondary_work_gain = Milli(
        re_policy
            .get("secondary_work_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or((base_work_gain.raw() * 65) / 100),
    );
    let higher_gen_mult_bp = re_policy
        .get("higher_gen_mult_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(12_500);
    let precision_gain_bp = re_policy
        .get("precision_gain_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(450) as u32;
    let precision_cap_bp = re_policy
        .get("precision_cap_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(9_800) as u32;
    let project_work_gain = Milli(
        re_policy
            .get("project_work_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(12_000),
    );

    let mut breakthrough_notes: Vec<String> = Vec::new();
    {
        let gal_gens = world.contracts.patent_ecosystem.galactic_frontier_gen.clone();
        let plan = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .entry(beneficiary_corp_id.clone())
            .or_default();

        for (frontier, gain) in [
            (primary_frontier, base_work_gain),
            (secondary_frontier, secondary_work_gain),
        ] {
            let entry = plan
                .frontiers
                .entry(frontier)
                .or_insert_with(|| crate::v2::patent_ecosystem::CorpFrontierProgress::new(frontier));
            let foreign_ref_gen = gal_gens.get(&frontier).copied().unwrap_or(2).max(2);
            let bonus_mult_bp: i64 = if foreign_ref_gen > entry.own_gen {
                higher_gen_mult_bp
            } else {
                10_000
            };
            let eff_gain = gain.mul_bp(bonus_mult_bp);
            entry.progress += eff_gain;
            while entry.own_gen < 5 {
                let req = frontier_work_required_with_data(entry.own_gen, &rules_data);
                if entry.progress >= req {
                    entry.progress -= req;
                    entry.own_gen += 1;
                    entry.mil_spec_gen = entry.mil_spec_gen.max(entry.own_gen);
                    breakthrough_notes.push(format!("{} 跃升至 Gen.{}", frontier.label_zh(), entry.own_gen));
                } else {
                    break;
                }
            }
        }
    }

    // Advance Corp physics-law fitting, material characterization, and active R&D project progress!
    if let Some(corp) = world.corps.get_mut(&beneficiary_corp_id) {
        for dom in [PhysicsDomain::Magnetoplasma, PhysicsDomain::Electrodynamics] {
            if let Some(law) = corp.science.physics_laws.get_mut(&dom) {
                law.fit_precision_bp = (law.fit_precision_bp + precision_gain_bp).min(precision_cap_bp);
            }
        }
        for fam in [
            MaterialFamily::Superalloy,
            MaterialFamily::Nanocomposite,
            MaterialFamily::MetamaterialArmor,
        ] {
            if let Some(mat) = corp.science.materials.get_mut(&fam) {
                mat.characterization_bp = (mat.characterization_bp + precision_gain_bp).min(precision_cap_bp);
            }
        }
        for proj in &mut corp.rd_projects {
            if !proj.completed {
                proj.progress += project_work_gain;
                if proj.progress >= proj.work_required {
                    proj.completed = true;
                    proj.assigned_teams = 0;
                    corp.unlocked_tags.insert(proj.unlock_tag.clone());
                }
            }
        }
        crate::v2::corp_science::sync_science_unlocked_tags_with_data(&rules_data, corp);
    }

    sync_corp_frontier_unlocks(world, &beneficiary_corp_id);
    let _ = recompute_galactic_frontier_and_public_pool(world);

    let src_name = world
        .polities
        .get(&foreign_src)
        .map(|p| p.name.clone())
        .unwrap_or(foreign_src);
    let bt_clause = if breakthrough_notes.is_empty() {
        format!(
            "{} +{} 科研工作量、{} +{} 科研工作量",
            primary_frontier.label_zh(),
            fmt_milli(base_work_gain),
            secondary_frontier.label_zh(),
            fmt_milli(secondary_work_gain)
        )
    } else {
        breakthrough_notes.join("，")
    };

    let msg = format!(
        "{REVERSE_ENGINEERED_MARKER}船坞工程院对俘获自 {src_name} 的「{ship_name}」完成非破坏性备件拆解与架构测绘（保留完整船壳供海军服役）：斩获 {bt_clause}，物理拟合精度 +{}.{}%！",
        precision_gain_bp / 100,
        (precision_gain_bp % 100) / 10
    );
    world
        .assets
        .ship_chronicles
        .entry(ship_id.to_string())
        .or_default()
        .push(format!("{} · {msg}", world.clock.format_date()));

    Ok(msg)
}

/// Inspect a captured vessel's chassis and top two technological frontiers for timed reverse engineering.
pub fn inspect_captured_ship_reverse_plan(
    world: &WorldV2,
    ship_id: &str,
) -> Option<(BlockChassisTier, TechFrontier, TechFrontier)> {
    let topo = build_ship_topology(world, ship_id)?;
    let mut primary_frontier = match topo.chassis {
        BlockChassisTier::Capital | BlockChassisTier::Titan => TechFrontier::KeelGravityMaterials,
        BlockChassisTier::Medium => TechFrontier::MagneticTorchPropulsion,
        BlockChassisTier::Small => TechFrontier::HeavyNavalOrdnance,
    };
    let mut secondary_frontier = TechFrontier::MagneticTorchPropulsion;
    if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::FireControlSupercomputer))
    {
        secondary_frontier = TechFrontier::FireControlSupercomputing;
    } else if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::HeavyTurretOrSpinalMount))
    {
        secondary_frontier = TechFrontier::HeavyNavalOrdnance;
    } else if topo
        .cells
        .iter()
        .any(|c| c.fitout == Some(FitOutKind::ThermalRadiatorWing))
    {
        secondary_frontier = TechFrontier::ThermalSuperconductors;
    }
    if secondary_frontier == primary_frontier {
        primary_frontier = TechFrontier::HeavyNavalOrdnance;
    }
    Some((topo.chassis, primary_frontier, secondary_frontier))
}

// ============================= 10. Projection Builders for Web UI & CLI =============================

fn polity_tactical_color_hex(world: &WorldV2, polity_id: &str, is_attacker: bool) -> String {
    if let Ok(wk) = WildFactionKind::parse_id(polity_id) {
        return wk.color_hex().to_string();
    }
    if let Some(p) = world.polities.get(polity_id) {
        if !p.color.trim().is_empty() {
            return p.color.clone();
        }
    }
    if is_attacker {
        "#ef4444".to_string()
    } else {
        "#38bdf8".to_string()
    }
}

fn quantize_troop_dots(world: &WorldV2, heads: i64, chassis: BlockChassisTier) -> u8 {
    if heads <= 0 {
        return 0;
    }
    let (field, fb) = match chassis {
        BlockChassisTier::Small => ("small_dot_step", 150),
        BlockChassisTier::Medium => ("medium_dot_step", 300),
        BlockChassisTier::Capital => ("capital_dot_step", 600),
        BlockChassisTier::Titan => ("titan_dot_step", 1_200),
    };
    let step: i64 =
        bd_world_i64(world, &format!("compartment_topology/chassis_limits/{field}"), fb).max(1);
    ((heads + step - 1) / step).clamp(1, 10) as u8
}

fn elite_unit_badge_meta(kind: GroundUnitKind) -> Option<(u8, &'static str, &'static str)> {
    match kind {
        GroundUnitKind::GenePaladin => Some((100, "gene_paladin", "#f59e0b")),
        GroundUnitKind::InverseBoneGuard => Some((95, "inverse_bone_guard", "#9333ea")),
        GroundUnitKind::SwarmAntibodyStalker => Some((92, "swarm_antibody", "#ec4899")),
        GroundUnitKind::StarweaveCrystalGuard => Some((90, "starweave_crystal_guard", "#22d3ee")),
        GroundUnitKind::SilicantAnvilWalker => Some((88, "silicant_anvil_walker", "#f97316")),
        GroundUnitKind::IronfangJuggernaut => Some((85, "ironfang_juggernaut", "#65a30d")),
        GroundUnitKind::SwarmPhagocyteSwarm => Some((78, "swarm_phagocyte", "#84cc16")),
        GroundUnitKind::ExoHazmatRanger => Some((75, "exo_hazmat_ranger", "#10b981")),
        GroundUnitKind::VoidBreacher => Some((70, "void_breacher", "#38bdf8")),
        _ => None,
    }
}

fn collect_cell_elite_badges(
    data: &sc_v2_data::types::CompiledV2Data,
    att_slices: Option<&[OwnedGroundSlice]>,
    def_slices: Option<&[OwnedGroundSlice]>,
    include_defender: bool,
) -> Vec<ViewBoardingEliteBadge> {
    let mut ranked: Vec<(u8, i64, ViewBoardingEliteBadge)> = Vec::new();
    let mut push_side = |side_str: &str, slices: &[OwnedGroundSlice]| {
        let mut totals: BTreeMap<String, i64> = BTreeMap::new();
        for s in slices {
            if s.heads > 0 {
                *totals.entry(s.canonical_unit_id().to_string()).or_insert(0) += s.heads;
            }
        }
        for (uid, heads) in totals {
            let badge_opt: Option<(u8, String, String, String)> = match GroundUnitKind::parse_str(&uid)
            {
                Ok(k) => elite_unit_badge_meta(k).map(|(prio, icon_key, color_hex)| {
                    let label = ground_warfare::lookup_ground_unit_def(data, &uid)
                        .map(|d| d.label_zh.clone())
                        .unwrap_or_else(|| k.as_str().to_owned());
                    (prio, icon_key.to_string(), label, color_hex.to_string())
                }),
                Err(_) => ground_warfare::lookup_ground_unit_def(data, &uid)
                    .filter(|d| d.attack_per_100 >= 16 || d.entropy_immune)
                    .map(|d| (72u8, uid.clone(), d.label_zh.clone(), "#38bdf8".to_string())),
            };
            if let Some((prio, icon_key, label_zh, color_hex)) = badge_opt {
                ranked.push((
                    prio,
                    heads,
                    ViewBoardingEliteBadge {
                        side: side_str.to_string(),
                        icon_key,
                        label_zh,
                        heads,
                        color_hex,
                    },
                ));
            }
        }
    };
    if let Some(a) = att_slices {
        push_side("attacker", a);
    }
    if include_defender {
        if let Some(d) = def_slices {
            push_side("defender", d);
        }
    }
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.side.cmp(&b.2.side))
            .then_with(|| a.2.icon_key.cmp(&b.2.icon_key))
    });
    ranked.truncate(3);
    ranked.into_iter().map(|(_, _, b)| b).collect()
}

/// Compute `(known_mask, stale_mask, visible_now_mask, is_rival_viewer)` for `viewer_polity` inspecting `ship_id`.
fn compute_viewer_intel_and_vision_masks(
    world: &WorldV2,
    ship_id: &str,
    graph: &BoardingGraph,
    camp: Option<&ShipBoardingCampaign>,
    viewer_polity: Option<&str>,
) -> (u64, u64, u64, bool) {
    let Some(vp) = viewer_polity else {
        return (graph.valid_cells_mask, 0, graph.valid_cells_mask, false);
    };
    let is_owner = ship_affiliated_polity(world, ship_id).as_deref() == Some(vp);
    if is_owner {
        return (graph.valid_cells_mask, 0, graph.valid_cells_mask, false);
    }
    let (known_hist, stale_hist) = ship_intel::visible_structure_masks(world, vp, ship_id, graph);
    let mut visible_now = 0u64;
    if let Some(cm) = camp {
        let is_att_side = cm.attacker_polity == vp
            || can_polity_join_boarding_side(world, vp, cm, BoardingSide::Attack);
        let is_def_side = cm.defender_polity == vp
            || can_polity_join_boarding_side(world, vp, cm, BoardingSide::Defend);
        if is_def_side {
            return (graph.valid_cells_mask, 0, graph.valid_cells_mask, false);
        }
        if is_att_side {
            let mut base = mask_from_cell_set(&cm.seized_cells)
                | mask_from_cell_set(&cm.entry_breach_cells);
            for (&cid, slices) in &cm.attacker_by_cell {
                if slices.iter().any(|s| s.heads > 0) {
                    base |= BoardingGraph::cell_bit(cid);
                }
            }
            visible_now = base;
            let mut iter = base;
            while iter != 0 {
                let c = iter.trailing_zeros() as u8;
                iter &= iter - 1;
                // Strictly 1-hop live vision: human hulls use same-deck corridors (never leaking unrevealed ServiceTrunk);
                // non-human hulls follow active_neighbors (respecting Ironfang barricades & Rift phase edges!).
                if graph.architecture_style == HullArchitectureStyle::ImperialModular {
                    visible_now |= graph.adj_same_deck[c as usize] & graph.valid_cells_mask;
                } else {
                    visible_now |= graph.active_neighbors(
                        c,
                        cm.current_rift_phase,
                        &cm.breached_blocked_edges,
                        false,
                    ) & graph.valid_cells_mask;
                }
            }
        }
    }
    let known = (known_hist | visible_now) & graph.valid_cells_mask;
    let stale = (stale_hist & !known) & graph.valid_cells_mask;
    (known, stale, visible_now & graph.valid_cells_mask, true)
}

fn build_alien_battle_snap_for_view(
    world: &WorldV2,
    ship_id: &str,
    graph: &BoardingGraph,
    camp: Option<&ShipBoardingCampaign>,
) -> Option<DailyAlienBattleSnap> {
    if graph.architecture_style == HullArchitectureStyle::ImperialModular {
        return None;
    }
    let (rift_phase, rift_days_left) = graph.rift_phase_at_day_with_luts(world.luts(), world.clock.day);
    let seized_mask = camp.map(|c| mask_from_cell_set(&c.seized_cells)).unwrap_or(0);
    let silicant_power_ratio_bp: u32 = if graph.architecture_style == HullArchitectureStyle::SilicantForge {
        let powered = world
            .assets
            .ship_deck_states
            .get(ship_id)
            .map(|rt| !matches!(rt.weapon_gear, PowerHeatGear::Offline0))
            .unwrap_or(true);
        if !powered {
            0
        } else {
            let total_f = graph.induction_furnace_mask.count_ones().max(1);
            let alive_f = (graph.induction_furnace_mask & !seized_mask).count_ones();
            (alive_f * 10_000) / total_f
        }
    } else {
        10_000
    };
    Some(DailyAlienBattleSnap {
        rift_phase: camp.map(|c| c.current_rift_phase).unwrap_or(rift_phase),
        rift_phase_days_left: rift_days_left,
        silicant_power_ratio_bp,
        immune_escalation_bp: camp.map(|c| c.immune_escalation_bp).unwrap_or(0),
        alive_prism_mask: graph.resonance_prism_mask & !seized_mask,
        starweave_sail_powered: (graph.sail_heart_mask & !seized_mask) != 0,
        breached_blocked_edges: camp
            .map(|c| c.breached_blocked_edges.clone())
            .unwrap_or_default(),
    })
}

fn build_view_cutaway_cells_for_ship(
    world: &WorldV2,
    ship_id: &str,
    topo: &ResolvedShipTopology,
    graph: &BoardingGraph,
    camp: Option<&ShipBoardingCampaign>,
    viewer_polity: Option<&str>,
    use_3d_cells: bool,
) -> Vec<ViewCutawayCell> {
    let (known_mask, stale_mask, visible_now_mask, is_rival) =
        compute_viewer_intel_and_vision_masks(world, ship_id, graph, camp, viewer_polity);
    let deck_rt_opt = world.assets.ship_deck_states.get(ship_id);
    let def_state = world
        .assets
        .ship_internal_defenses
        .get(ship_id)
        .cloned()
        .unwrap_or_default();
    let sealed_mask = camp.map(|c| mask_from_cell_set(&c.sealed_cells)).unwrap_or(0);
    let seized_mask = camp.map(|c| mask_from_cell_set(&c.seized_cells)).unwrap_or(0);
    let alien_snap = build_alien_battle_snap_for_view(world, ship_id, graph, camp);
    let viewer_sees_att_secret = viewer_polity.is_none()
        || camp.is_some_and(|cm| {
            let vp = viewer_polity.unwrap_or("");
            cm.attacker_polity == vp
                || can_polity_join_boarding_side(world, vp, cm, BoardingSide::Attack)
        });

    let att_color_hex = camp
        .map(|c| polity_tactical_color_hex(world, &c.attacker_polity, true))
        .unwrap_or_else(|| "#ef4444".to_string());
    let def_color_hex = camp
        .map(|c| polity_tactical_color_hex(world, &c.defender_polity, false))
        .or_else(|| ship_affiliated_polity(world, ship_id).map(|p| polity_tactical_color_hex(world, &p, false)))
        .unwrap_or_else(|| "#38bdf8".to_string());

    let project_single_cell = |cid: u8,
                               row: u8,
                               col: u8,
                               z_layer: i8,
                               is_deep_core: bool,
                               is_exterior_perimeter: bool,
                               coord_label_zh: String,
                               shell_kind: String,
                               shell_label_zh: String,
                               fitout_kind: String,
                               fitout_label_zh: String,
                               is_empty_corridor: bool,
                               is_bridge: bool,
                               is_reactor: bool,
                               is_strongpoint: bool,
                               is_hospital: bool,
                               base_adv: u32,
                               base_def: u32|
     -> ViewCutawayCell {
        let bit = BoardingGraph::cell_bit(cid);
        let fog_enum = if !is_rival || (known_mask & bit) != 0 {
            CellIntelFogState::Revealed
        } else if (stale_mask & bit) != 0 {
            CellIntelFogState::StaleIntel
        } else {
            CellIntelFogState::FogUnknown
        };
        let visible_now = !is_rival || (visible_now_mask & bit) != 0;

        // STRICT `vtruth` ZERO-LEAK MASKING for `fog_unknown`: omit all compartment, art URL, hazard, troop & defense internals!
        if fog_enum == CellIntelFogState::FogUnknown {
            return ViewCutawayCell {
                staff_required_persons: Default::default(),
                staff_assigned_persons: Default::default(),
                embark_role_zh: Default::default(),
                embark_capacity_persons: Default::default(),
                embark_assigned_persons: Default::default(),
                cell_id: cid,
                row,
                col,
                z_layer,
                is_deep_core,
                is_exterior_perimeter,
                coord_label_zh,
                shell_kind: "fog_unknown".to_string(),
                shell_label_zh: "未侦明舱区".to_string(),
                fitout_kind: "fog_unknown".to_string(),
                fitout_label_zh: "? 未侦明".to_string(),
                is_empty_corridor: false,
                is_bridge_objective: false,
                is_reactor_objective: false,
                is_strongpoint: false,
                is_hospital: false,
                is_depressurized: false,
                is_breach_entry: false,
                status: BoardingCellStatus::DefenderHeld,
                visual_role: "fog_unknown".to_string(),
                progress_bp: 0,
                progress_pct: 0,
                advance_rate_bp: 10_000,
                defender_combat_mult_bp: 10_000,
                fog_state: fog_enum.as_str().to_string(),
                visible_now: false,
                att_dots: 0,
                def_dots: 0,
                att_color_hex: att_color_hex.clone(),
                def_color_hex: def_color_hex.clone(),
                elite_badges: Vec::new(),
                defenses: Vec::new(),
                art_asset: None,
                alien_kind: None,
                alien_kind_label_zh: None,
                hazard_label_zh: None,
                hazard_loss_bp: 0,
                breach_openness_pct: None,
                has_sample_carrier: false,
            };
        }

        let alien_cell_opt = graph.alien_cells.get(cid as usize).copied();
        let (shell_kind, shell_label_zh, fitout_kind, fitout_label_zh, art_asset, alien_kind, alien_kind_label_zh) =
            if let Some(ak) = alien_cell_opt {
                (
                    ak.as_str().to_string(),
                    ak.label_zh_with_data(world.data()).to_string(),
                    ak.as_str().to_string(),
                    ak.label_zh_with_data(world.data()).to_string(),
                    Some(ak.art_asset_with_data(world.data()).to_string()),
                    Some(ak.as_str().to_string()),
                    Some(ak.label_zh_with_data(world.data()).to_string()),
                )
            } else {
                (
                    shell_kind,
                    shell_label_zh,
                    fitout_kind,
                    fitout_label_zh,
                    None,
                    None,
                    None,
                )
            };

        let is_seized = camp.is_some_and(|cm| cm.seized_cells.contains(&cid));
        let is_contested = !is_seized && camp.is_some_and(|cm| cm.contested_cells.contains(&cid));
        let status = if is_seized {
            BoardingCellStatus::AttackerSeized
        } else if is_contested {
            BoardingCellStatus::ContestedFrontline
        } else {
            BoardingCellStatus::DefenderHeld
        };
        let progress_bp = if is_seized {
            10_000
        } else if visible_now {
            camp.and_then(|cm| cm.cell_progress_bp.get(&cid).copied())
                .unwrap_or(0)
        } else {
            0
        };
        let is_depressurized = visible_now && camp.is_some_and(|cm| cm.depressurized_cells.contains(&cid));
        let is_breach_entry = camp.is_some_and(|cm| cm.entry_breach_cells.contains(&cid));

        let visual_role = if fog_enum == CellIntelFogState::StaleIntel {
            "stale_intel"
        } else if is_seized {
            "attacker_seized"
        } else if is_contested {
            "contested_frontline"
        } else if is_bridge || is_reactor {
            "objective_core"
        } else if is_strongpoint {
            "defender_strongpoint"
        } else if is_depressurized {
            "depressurized_open_bay"
        } else if is_empty_corridor {
            "empty_corridor"
        } else {
            "normal_deck"
        }
        .to_string();

        // Unified `effective_defense_with_snap()` call shared with combat kernel!
        let def_eval = effective_defense_with_snap_and_luts(
            world.luts(),
            graph,
            deck_rt_opt,
            &def_state,
            cid,
            sealed_mask,
            seized_mask,
            alien_snap.as_ref(),
        );
        let defenses: Vec<ViewCellDefenseBadge> = def_eval
            .badges
            .into_iter()
            .map(|b| ViewCellDefenseBadge {
                kind: b.kind.as_str().to_string(),
                label_zh: b.kind.label_zh_with_data(world.data()).to_string(),
                state: if visible_now {
                    b.state.as_str().to_string()
                } else {
                    "unknown".to_string()
                },
                hp_pct: if visible_now { b.hp_pct } else { 100 },
            })
            .collect();

        let att_slices_opt = camp.and_then(|cm| cm.attacker_by_cell.get(&cid)).map(|v| v.as_slice());
        let def_slices_opt = if visible_now {
            camp.and_then(|cm| cm.defender_by_cell.get(&cid)).map(|v| v.as_slice())
        } else {
            None
        };
        let att_heads: i64 = att_slices_opt
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        let def_heads: i64 = def_slices_opt
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        let att_dots = quantize_troop_dots(world, att_heads, graph.chassis);
        let def_dots = if visible_now {
            quantize_troop_dots(world, def_heads, graph.chassis)
        } else {
            0
        };
        let elite_badges =
            collect_cell_elite_badges(world.data(), att_slices_opt, def_slices_opt, visible_now);

        let eff_adv = if visible_now {
            ((base_adv as i128 * def_eval.advance_rate_bp) / 10_000).clamp(2_000, 22_000) as u32
        } else {
            base_adv
        };
        let eff_def = if visible_now {
            def_eval.defender_mult_bp.clamp(5_500, 22_000) as u32
        } else {
            base_def
        };
        let hazard_label_zh = if visible_now && !def_eval.hazard_label_zh.is_empty() {
            Some(def_eval.hazard_label_zh.to_string())
        } else {
            None
        };
        let hazard_loss_bp = if visible_now {
            def_eval.hazard_loss_bp
        } else {
            0
        };
        let breach_openness_pct = if graph.architecture_style == HullArchitectureStyle::VoidOrganism
            && (visible_now || is_breach_entry)
        {
            camp.and_then(|cm| cm.breach_openness_bp.get(&cid).copied())
                .map(|bp| (bp / 100).min(100) as u8)
        } else {
            None
        };
        let has_sample_carrier = (viewer_sees_att_secret || visible_now)
            && att_slices_opt.is_some_and(|sl| sl.iter().any(|s| s.heads > 0 && s.carrying_sample));

        ViewCutawayCell {
            staff_required_persons: Default::default(),
            staff_assigned_persons: Default::default(),
            embark_role_zh: Default::default(),
            embark_capacity_persons: Default::default(),
            embark_assigned_persons: Default::default(),
            cell_id: cid,
            row,
            col,
            z_layer,
            is_deep_core,
            is_exterior_perimeter,
            coord_label_zh,
            shell_kind,
            shell_label_zh,
            fitout_kind,
            fitout_label_zh,
            is_empty_corridor,
            is_bridge_objective: is_bridge,
            is_reactor_objective: is_reactor,
            is_strongpoint,
            is_hospital,
            is_depressurized,
            is_breach_entry,
            status,
            visual_role,
            progress_bp,
            progress_pct: ((progress_bp as u32) / 100).min(100) as u8,
            advance_rate_bp: eff_adv,
            defender_combat_mult_bp: eff_def,
            fog_state: fog_enum.as_str().to_string(),
            visible_now,
            att_dots,
            def_dots,
            att_color_hex: att_color_hex.clone(),
            def_color_hex: def_color_hex.clone(),
            elite_badges,
            defenses,
            art_asset,
            alien_kind,
            alien_kind_label_zh,
            hazard_label_zh,
            hazard_loss_bp,
            breach_openness_pct,
            has_sample_carrier,
        }
    };

    if use_3d_cells {
        if let Some(rt) = deck_rt_opt {
            let geo = crate::v2::ship::build_deck_geometry_with_data(world.data(), rt.layout.chassis);
            return geo
                .cells
                .iter()
                .map(|cdef| {
                    let cid = cdef.cell_id;
                    let bit = BoardingGraph::cell_bit(cid);
                    let comp = graph
                        .cell_compartments
                        .get(cid as usize)
                        .copied()
                        .flatten();
                    let profile = |shell: &str| {
                        let v = &world.data().merged_json_root["combat"]["boarding_and_ground"]
                            ["compartment_topology"]["shell_profiles"][shell];
                        (v["advance_rate_bp"].as_u64().unwrap() as u32,
                         v["defender_combat_mult_bp"].as_u64().unwrap() as u32)
                    };
                    let fixed = profile("fixed_compartment");
                    let empty = profile("empty_corridor");
                    let (shell_k, shell_lbl, fit_k, fit_lbl, is_empty, base_adv, base_def) =
                        match comp {
                            Some(FixedCompartment::SpaceBay { shell, fitout, .. }) => {
                                let eff_fo = fitout.unwrap_or_else(|| shell.default_fitout_with_data(world.data()));
                                let sk = match shell {
                                    SpaceBayShell::OpenMegaBay => "open_mega_bay",
                                    SpaceBayShell::HoneycombCellDeck => "honeycomb_cell_deck",
                                };
                                let fk = serde_json::to_value(eff_fo)
                                    .ok()
                                    .and_then(|v| v.as_str().map(str::to_string))
                                    .unwrap_or_else(|| "space_bay".to_string());
                                let (adv, defm) = profile(sk);
                                (
                                    sk.to_string(),
                                    shell.label_zh_with_data(world.data()).to_string(),
                                    fk,
                                    eff_fo.label_zh_with_data(world.data()).to_string(),
                                    false,
                                    adv,
                                    defm,
                                )
                            }
                            Some(other) => {
                                let k = match other {
                                    FixedCompartment::CitadelBridge => "citadel_bridge",
                                    FixedCompartment::EngineRoom { .. } => "engine_room",
                                    FixedCompartment::EnergyPool => "energy_pool",
                                    FixedCompartment::ThermalChamber => "thermal_chamber",
                                    FixedCompartment::OrdnanceMagazine => "ordnance_magazine",
                                    FixedCompartment::ServiceTrunk => "service_trunk",
                                    FixedCompartment::SealedLegacyVoid => "sealed_legacy_void",
                                    FixedCompartment::SpaceBay { .. } => "space_bay",
                                };
                                (
                                    k.to_string(),
                                    other.label_zh_with_data(world.data()).to_string(),
                                    k.to_string(),
                                    other.label_zh_with_data(world.data()).to_string(),
                                    other.is_sealed_legacy(),
                                    fixed.0,
                                    fixed.1,
                                )
                            }
                            None => (
                                "empty_corridor".to_string(),
                                "无防护骨架走廊".to_string(),
                                "empty_corridor".to_string(),
                                "贯通空走廊".to_string(),
                                true,
                                empty.0,
                                empty.1,
                            ),
                        };
                    project_single_cell(
                        cid,
                        cdef.row,
                        cdef.col,
                        cdef.z,
                        cdef.is_enclosed_core,
                        !cdef.exposed_dirs.is_empty(),
                        cdef.label_zh.clone(),
                        shell_k,
                        shell_lbl,
                        fit_k,
                        fit_lbl,
                        is_empty,
                        (graph.citadel_mask & bit) != 0,
                        (graph.power_engine_mask() & bit) != 0,
                        (graph.honeycomb_mask & bit) != 0 || (graph.barracks_mask & bit) != 0,
                        (graph.hospital_mask & bit) != 0,
                        base_adv,
                        base_def,
                    )
                })
                .collect();
        }
    }

    topo.cells
        .iter()
        .map(|c| {
            let cid = c.coord.cell_id;
            let (shell_kind, shell_label_zh) = match c.shell {
                Some(sh) => (
                    serde_json::to_value(sh)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "deck".to_string()),
                    sh.label_zh_with_data(world.data()).to_string(),
                ),
                None => ("empty_corridor".to_string(), "无防护骨架走廊".to_string()),
            };
            let (fitout_kind, fitout_label_zh) = match c.fitout {
                Some(fo) => (
                    serde_json::to_value(fo)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "none".to_string()),
                    fo.label_zh_with_data(world.data()).to_string(),
                ),
                None => ("empty_corridor".to_string(), "贯通空走廊 (2.2x秒过)".to_string()),
            };
            let is_strongpoint = matches!(c.shell, Some(HullShellKind::HoneycombCellDeck))
                || c.fitout == Some(FitOutKind::HeavyMarineBarracks);
            project_single_cell(
                cid,
                c.coord.row,
                c.coord.col,
                c.coord.z_layer,
                c.coord.is_deep_core,
                c.coord.is_exterior_perimeter,
                c.coord.label_zh.clone(),
                shell_kind,
                shell_label_zh,
                fitout_kind,
                fitout_label_zh,
                c.shell.is_none(),
                topo.bridge_cells.contains(&cid),
                topo.reactor_cells.contains(&cid),
                is_strongpoint,
                c.fitout == Some(FitOutKind::FieldHospitalBioLab),
                c.advance_rate_bp,
                c.defender_combat_mult_bp,
            )
        })
        .collect()
}

fn project_available_reinforcement_options(
    world: &WorldV2,
    camp: &ShipBoardingCampaign,
    viewer_polity: Option<&str>,
) -> Vec<ViewBoardingReinforceOption> {
    let mut out = Vec::new();
    let target_pd = ship_outer_pd_rating(world, &camp.target_ship_id);

    for (pid, pol) in &world.polities {
        if pol.defeated || !faction_combat_capabilities(pid).can_board {
            continue;
        }
        let side_opt = if can_polity_join_boarding_side(world, pid, camp, BoardingSide::Attack) {
            Some(BoardingSide::Attack)
        } else if can_polity_join_boarding_side(world, pid, camp, BoardingSide::Defend) {
            Some(BoardingSide::Defend)
        } else {
            None
        };
        let Some(side) = side_opt else {
            continue;
        };
        if let Some(vp) = viewer_polity {
            let viewer_is_att = can_polity_join_boarding_side(world, vp, camp, BoardingSide::Attack);
            let viewer_is_def = can_polity_join_boarding_side(world, vp, camp, BoardingSide::Defend);
            match side {
                BoardingSide::Attack if !viewer_is_att => continue,
                BoardingSide::Defend if !viewer_is_def => continue,
                _ => {}
            }
        }
        let is_ally = match side {
            BoardingSide::Attack => pid != &camp.attacker_polity,
            BoardingSide::Defend => pid != &camp.defender_polity,
        };
        for (fid, flt) in &pol.fleets {
            if flt.travel_days_left > 0 || flt.system_id != camp.system_id {
                continue;
            }
            let ships: Vec<ShipId> = flt
                .ship_ids
                .iter()
                .filter(|s| {
                    *s != &camp.target_ship_id
                        && world.assets.ships.get(*s).is_some_and(|sh| sh.hp_milli > 0)
                })
                .cloned()
                .collect();
            if ships.is_empty() {
                continue;
            }
            let avail_heads: i64 = if faction_combat_capabilities(pid).uses_human_population {
                ships
                    .iter()
                    .map(|s| {
                        let m = count_ship_role_persons(world, s, ShipCohortRole::Marine);
                        let sc = world
                            .assets
                            .ships
                            .get(s)
                            .map(|sh| (sh.crew_assigned as i64 - sh.specs.crew_min as i64).max(0))
                            .unwrap_or(0);
                        m + sc
                    })
                    .sum()
            } else {
                (ships.len() as i64) * 1_200
            };
            if avail_heads <= 0 {
                continue;
            }
            let shuttle_cap: i64 = ships
                .iter()
                .map(|s| ship_daily_boarding_launch_cap(world, s))
                .sum();
            let tier = ship_shuttle_armor_tier(world, &ships);
            let est_d = match side {
                BoardingSide::Attack => target_pd,
                BoardingSide::Defend => (target_pd * 6_500) / 10_000,
            };
            let mut dummy_rem = 0u32;
            let sample_n = avail_heads.min(shuttle_cap).clamp(100, 3_000);
            let est_dead =
                compute_batch_pd_losses_with_world(Some(world), sample_n, est_d, tier, &mut dummy_rem);
            let est_pct = ((est_dead * 100) / sample_n.max(1)).clamp(0, 100) as u8;
            out.push(ViewBoardingReinforceOption {
                fleet_id: fid.clone(),
                fleet_name: flt.name.clone(),
                side: match side {
                    BoardingSide::Attack => "attack".to_string(),
                    BoardingSide::Defend => "defend".to_string(),
                },
                available_heads: avail_heads,
                shuttle_cap_per_day: shuttle_cap,
                est_pd_loss_pct: est_pct,
                is_ally,
            });
        }
    }
    out
}

pub fn project_ship_boarding_campaign(
    world: &WorldV2,
    ship_id: &str,
) -> Option<ViewBoardingCampaign> {
    project_ship_boarding_campaign_for_viewer(world, ship_id, None)
}

/// Viewer-aware tactical boarding campaign projection enforcing strict `vtruth` fog-of-war isolation!
pub fn project_ship_boarding_campaign_for_viewer(
    world: &WorldV2,
    ship_id: &str,
    viewer_polity: Option<&str>,
) -> Option<ViewBoardingCampaign> {
    let camp = world.assets.active_boardings.get(ship_id)?;
    let topo = build_ship_topology(world, ship_id)?;
    let graph = resolve_ship_boarding_graph(world, ship_id)?;
    let use_3d = world.assets.ship_deck_states.contains_key(ship_id);

    let (known_mask, _stale_mask, visible_now_mask, is_rival) =
        compute_viewer_intel_and_vision_masks(world, ship_id, &graph, Some(camp), viewer_polity);

    let ship_name = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| ship_id.to_string());
    let att_pol_name = world
        .polities
        .get(&camp.attacker_polity)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| camp.attacker_polity.clone());
    let att_flt_name = world
        .polities
        .get(&camp.attacker_polity)
        .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
        .map(|f| f.name.clone())
        .unwrap_or_else(|| camp.attacker_fleet_id.clone());
    let def_pol_name = world
        .polities
        .get(&camp.defender_polity)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| camp.defender_polity.clone());
    let sys_name = world
        .galaxy
        .systems
        .get(&camp.system_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| camp.system_id.clone());

    let (fleet_att_marines, _, att_has_hosp) = fleet_marine_and_shuttle_stats(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &camp.system_id,
    );
    let inside_att = camp_total_attacker_interior_heads(camp)
        + camp_pending_side_heads(camp, BoardingSide::Attack);
    let att_marines = if inside_att > 0 {
        inside_att
    } else {
        fleet_att_marines
    };

    // Strict `vtruth` masking on campaign summary counters when viewed by attacker/rival!
    let (def_marines, def_crew, def_civ, def_has_hosp) = if is_rival {
        let mut vis_def: i64 = 0;
        for (&cid, slices) in &camp.defender_by_cell {
            if (visible_now_mask & BoardingGraph::cell_bit(cid)) != 0 {
                vis_def += slices.iter().map(|s| s.heads.max(0)).sum::<i64>();
            }
        }
        let known_hosp = ((graph.hospital_mask & known_mask) & !mask_from_cell_set(&camp.seized_cells)) != 0;
        (vis_def, 0, 0, known_hosp)
    } else if faction_combat_capabilities(&camp.defender_polity).uses_human_population {
        let dm = count_ship_role_persons(world, ship_id, ShipCohortRole::Marine);
        let dc = count_ship_role_persons(world, ship_id, ShipCohortRole::NavalCrew);
        let dciv = count_ship_role_persons(world, ship_id, ShipCohortRole::Civilian)
            + count_ship_role_persons(world, ship_id, ShipCohortRole::Passenger);
        let dh = ship_has_active_hospital(world, ship_id, Some(&camp.seized_cells));
        (dm, dc, dciv, dh)
    } else {
        (
            camp_total_defender_interior_heads(camp),
            0,
            0,
            ship_has_active_hospital(world, ship_id, Some(&camp.seized_cells)),
        )
    };

    let seized_mask = mask_from_cell_set(&camp.seized_cells);
    let (bridge_captured, reactor_captured) = if is_rival {
        let kb = graph.citadel_mask & known_mask;
        let kr = graph.power_engine_mask() & known_mask;
        (
            kb != 0 && (seized_mask & kb) == kb,
            kr != 0 && (seized_mask & kr) != 0,
        )
    } else {
        (
            graph.citadel_mask != 0 && (seized_mask & graph.citadel_mask) == graph.citadel_mask,
            graph.power_engine_mask() != 0 && (seized_mask & graph.power_engine_mask()) != 0,
        )
    };

    let cells = build_view_cutaway_cells_for_ship(
        world,
        ship_id,
        &topo,
        &graph,
        Some(camp),
        viewer_polity,
        use_3d,
    );
    let edges: Vec<(u8, u8)> = if graph.architecture_style != HullArchitectureStyle::ImperialModular {
        // Fog-safe alien graph edges: emit ONLY currently passable edges whose BOTH endpoints are revealed!
        let mut out_e = Vec::new();
        let edge_mask = if is_rival {
            known_mask
        } else {
            graph.valid_cells_mask
        };
        for u in 0..graph.cell_count {
            let bu = BoardingGraph::cell_bit(u);
            if (edge_mask & bu) == 0 {
                continue;
            }
            let mut m = graph.active_neighbors(
                u,
                camp.current_rift_phase,
                &camp.breached_blocked_edges,
                false,
            ) & edge_mask;
            while m != 0 {
                let v = m.trailing_zeros() as u8;
                m &= m - 1;
                if u < v {
                    out_e.push((u, v));
                }
            }
        }
        out_e
    } else if use_3d {
        crate::v2::ship::build_3d_structural_edges_with_data(world.data(), graph.chassis, graph.legacy_topology_v1)
            .into_iter()
            .map(|(u, v, _)| (u, v))
            .collect()
    } else {
        topo.edges
    };

    let policy_opt = boarding_policy(world, &camp.attacker_polity, ship_id, None).ok();
    let allowed_plans: Vec<String> = policy_opt
        .as_ref()
        .map(|p| p.allowed_plans.iter().map(|m| m.as_str().to_string()).collect())
        .unwrap_or_else(|| vec![camp.mission_plan.as_str().to_string()]);
    let can_capture_hull = policy_opt
        .as_ref()
        .map(|p| p.can_capture_hull)
        .unwrap_or_else(|| graph.architecture_style.can_capture_hull_with_data(world.data()));
    let edge_vis_mask = if is_rival {
        known_mask
    } else {
        graph.valid_cells_mask
    };
    let visible_blocked_edges: Vec<(u8, u8)> = if graph.architecture_style == HullArchitectureStyle::IronfangScrap {
        graph
            .blocked_edges
            .iter()
            .copied()
            .filter(|e| {
                !camp.breached_blocked_edges.contains(e)
                    && (edge_vis_mask & BoardingGraph::cell_bit(e.0)) != 0
                    && (edge_vis_mask & BoardingGraph::cell_bit(e.1)) != 0
            })
            .collect()
    } else {
        Vec::new()
    };
    let (rift_phase_index, rift_phase_days_left, visible_rift_fold_edges) =
        if graph.architecture_style == HullArchitectureStyle::InversewakeRift {
            let (rp, dl) = graph.rift_phase_at_day_with_luts(world.luts(), world.clock.day);
            let active_folds: Vec<(u8, u8)> = graph
                .phase_edges
                .iter()
                .filter(|pe| {
                    pe.open_phase == rp
                        && (edge_vis_mask & BoardingGraph::cell_bit(pe.a)) != 0
                        && (edge_vis_mask & BoardingGraph::cell_bit(pe.b)) != 0
                })
                .map(|pe| canonical_edge(pe.a, pe.b))
                .collect();
            (Some(rp), Some(dl), active_folds)
        } else {
            (None, None, Vec::new())
        };
    let viewer_is_att_or_sys = viewer_polity.is_none()
        || viewer_polity.is_some_and(|vp| {
            camp.attacker_polity == vp
                || can_polity_join_boarding_side(world, vp, camp, BoardingSide::Attack)
        });
    let sample_carrier_cell = if viewer_is_att_or_sys {
        camp.attacker_by_cell.iter().find_map(|(&cid, sl)| {
            if sl.iter().any(|s| s.heads > 0 && s.carrying_sample) {
                Some(cid)
            } else {
                None
            }
        })
    } else {
        None
    };
    let alien_rt_opt = world
        .assets
        .ship_deck_states
        .get(ship_id)
        .and_then(|rt| rt.alien_runtime.as_ref());
    let sample_extracted = alien_rt_opt.is_some_and(|ar| ar.sample_extracted);
    let pending_demo_detonation_day = alien_rt_opt.and_then(|ar| {
        let day = ar.pending_demo_detonation_day?;
        let allowed_see = viewer_polity.is_none()
            || ar.pending_demo_owner.as_deref() == viewer_polity
            || viewer_is_att_or_sys;
        if allowed_see { Some(day) } else { None }
    });

    let chassis_tier = serde_json::to_value(graph.chassis)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "capital".to_string());

    let intel_coverage_pct =
        ((known_mask.count_ones() * 100) / (graph.cell_count.max(1) as u32)).min(100) as u8;

    let is_defender_viewer = viewer_polity.is_none_or(|vp| vp == camp.defender_polity);
    let can_vent = is_defender_viewer
        && camp.vent_cooldown_days_left == 0
        && camp
            .contested_cells
            .iter()
            .chain(camp.attacker_by_cell.keys())
            .any(|&c| {
                let b = BoardingGraph::cell_bit(c);
                (graph.ventable_mask & b) != 0 && (graph.enclosed_core_mask & b) == 0
            });
    let core_mask = (graph.citadel_mask | graph.enclosed_core_mask) & graph.valid_cells_mask;
    let can_seal_core = is_defender_viewer
        && camp.seal_cooldown_days_left == 0
        && (core_mask & !seized_mask) != 0;
    let holds_core_ctrl =
        ((graph.citadel_mask | graph.energy_pool_mask) & graph.valid_cells_mask & !seized_mask)
            != 0;
    let seized_35 = camp.seized_cells.len() * 100 >= (graph.cell_count.max(1) as usize) * 35;
    let can_scuttle = is_defender_viewer
        && camp.scuttle_fuse_days.is_none()
        && holds_core_ctrl
        && (seized_35 || camp.hold_objectives_days >= 1);

    let available_reinforcement_fleets =
        project_available_reinforcement_options(world, camp, viewer_polity);

    Some(ViewBoardingCampaign {
        campaign_id: camp.campaign_id.clone(),
        target_ship_id: camp.target_ship_id.clone(),
        target_ship_name: ship_name,
        attacker_polity: camp.attacker_polity.clone(),
        attacker_polity_name: att_pol_name,
        attacker_fleet_id: camp.attacker_fleet_id.clone(),
        attacker_fleet_name: att_flt_name,
        defender_polity: camp.defender_polity.clone(),
        defender_polity_name: def_pol_name,
        system_id: camp.system_id.clone(),
        system_name: sys_name,
        started_day: camp.started_day,
        days_elapsed: camp.days_elapsed,
        active_attacker_marines: att_marines,
        active_defender_marines: def_marines,
        active_defender_crew: def_crew,
        active_defender_civilians: def_civ,
        shuttle_hangar_count: camp.shuttle_hangar_count,
        insertion_speed_mult_bp: camp.insertion_speed_mult_bp,
        defender_has_hospital: def_has_hosp,
        attacker_has_hospital: att_has_hosp,
        launch_losses_suffered: camp.launch_losses_suffered,
        attacker_casualties_total: camp.attacker_casualties_total,
        defender_military_casualties_total: camp.defender_military_casualties_total,
        defender_civilian_casualties_total: camp.defender_civilian_casualties_total,
        total_cells: graph.cell_count,
        seized_cell_count: camp.seized_cells.len() as u8,
        contested_cell_count: camp.contested_cells.len() as u8,
        bridge_captured,
        reactor_captured,
        chassis_tier,
        chassis_label_zh: graph.chassis.label_zh_with_data(world.data()).to_string(),
        grid_rows: graph.chassis.grid_rows_with_data(world.data()),
        grid_cols: graph.chassis.grid_cols_with_data(world.data()),
        has_deep_core: graph.chassis.has_deep_core_with_data(world.data()),
        cells,
        edges,
        recent_corridor_events: camp.recent_corridor_events.clone(),
        phase: camp.phase.as_str().to_string(),
        mission_plan: camp.mission_plan.as_str().to_string(),
        mission_plan_label_zh: camp.mission_plan.label_zh().to_string(),
        doctrine: camp.doctrine.clone(),
        intel_coverage_pct,
        uses_3d_multideck: use_3d,
        hold_objectives_days: camp.hold_objectives_days,
        max_duration_days: camp.max_duration_days,
        scuttle_fuse_days: camp.scuttle_fuse_days,
        ext_waves_landed_att: camp.ext_waves_landed_att,
        ext_waves_landed_def: camp.ext_waves_landed_def,
        pending_waves_count: camp.pending_waves.len(),
        available_reinforcement_fleets,
        can_vent,
        can_seal_core,
        can_scuttle,
        vent_cooldown_days: camp.vent_cooldown_days_left,
        seal_cooldown_days: camp.seal_cooldown_days_left,
        architecture_style: graph.architecture_style.as_str().to_string(),
        style_label_zh: graph.architecture_style.label_zh_with_data(world.data()).to_string(),
        backdrop_asset: graph
            .architecture_style
            .backdrop_asset_with_data(world.data())
            .map(str::to_string),
        deck_layer_labels_zh: graph
            .architecture_style
            .deck_layer_labels_zh_with_data(world.data(), graph.chassis),
        allowed_plans,
        can_capture_hull,
        immune_escalation_pct: ((camp.immune_escalation_bp as u32) / 100).min(100) as u8,
        rift_phase_index,
        rift_phase_days_left,
        visible_blocked_edges,
        visible_rift_fold_edges,
        sample_carrier_cell,
        sample_extracted,
        pending_demo_detonation_day,
    })
}

pub fn project_ship_chronicle(world: &WorldV2, ship_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(ship) = world.assets.ships.get(ship_id) {
        if let Some(ref orig) = ship.origin {
            out.push(format!(
                "第{}日 · 【安放主龙骨】船体编号 {} ({}) 于 {:?} 级船坞铺设主龙骨；第{}日正式交付入列。",
                orig.keel_laid_day,
                orig.hull_serial,
                orig.block_label,
                orig.yard_scale,
                orig.commissioned_day
            ));
        }
        // Include sea-trial calibration milestone if this hull served as a prototype!
        for prop in world.contracts.pitch_book.proposals.values() {
            if prop.prototype_ship_id.as_deref() == Some(ship_id) {
                if let Some(ref rep) = prop.sea_trial_report {
                    out.push(format!(
                        "第{}日 · 【原型舰海试校准】「{}」完成实测揭晓：结论「{}」，综合性能偏差 {:+} bp。",
                        rep.day,
                        prop.blueprint_name,
                        rep.outcome.label_zh(),
                        rep.composite_perf_delta_bp
                    ));
                }
            }
        }
    }
    if let Some(logged) = world.assets.ship_chronicles.get(ship_id) {
        for line in logged {
            let clean = if let Some(pos) = line.find(FOREIGN_PRIZE_TAG_PREFIX) {
                line[..pos].trim().to_string()
            } else {
                line.clone()
            };
            out.push(clean);
        }
    }
    out
}

// Floor shares, then hand out indivisible people in stable CellId order.
// No simulated cohorts move when a viewer opens a cutaway.
fn allocate_persons(total: i64, weights: &[i64]) -> Vec<i64> {
    let denom: i128 = weights.iter().map(|&w| i128::from(w)).sum();
    if denom == 0 {
        return vec![0; weights.len()];
    }
    let mut shares: Vec<_> = weights
        .iter()
        .map(|&w| (i128::from(total) * i128::from(w) / denom) as i64)
        .collect();
    let mut left = total - shares.iter().sum::<i64>();
    for (share, weight) in shares.iter_mut().zip(weights) {
        if left == 0 {
            break;
        }
        if *weight > 0 {
            *share += 1;
            left -= 1;
        }
    }
    shares
}

fn staff_cutaway(
    data: &sc_v2_data::types::CompiledV2Data,
    chassis: BlockChassisTier,
    cells: &mut [ViewCutawayCell],
    nominal: i64,
    assigned: i64,
    marines: i64,
    civilians: i64,
) -> (i64, i64) {
    cells.sort_by_key(|c| c.cell_id);
    let watch = chassis.watch_crew_per_cell_with_data(data);
    let catalog = data.section("/shipbuilding/macro_blocks_and_presets/fitouts");
    let mut weights = Vec::with_capacity(cells.len());
    let mut marine = Vec::with_capacity(cells.len());
    let mut civil = Vec::with_capacity(cells.len());
    for c in cells.iter_mut() {
        let fo = FitOutKind::from_key(&c.fitout_kind);
        let bp = catalog
            .and_then(|v| v.get(&c.fitout_kind))
            .and_then(|v| v.get("watch_weight_bp"))
            .and_then(|v| v.as_i64())
            .unwrap_or(10_000);
        weights.push(if c.is_empty_corridor || c.fog_state == "fog_unknown" {
            0
        } else {
            ((i128::from(watch) * i128::from(bp) / 10_000) as i64).max(1)
        });
        let (role, m, h) = crate::v2::ship_blocks::berths(data, chassis, fo);
        c.embark_role_zh = role.into();
        c.embark_capacity_persons = m + h;
        marine.push(m);
        civil.push(h);
    }
    let needs = allocate_persons(nominal, &weights);
    let crew = allocate_persons(assigned, &needs);
    let m_total = marine.iter().sum();
    let h_total = civil.iter().sum();
    let troops = allocate_persons(marines.min(m_total), &marine);
    let residents = allocate_persons(civilians.min(h_total), &civil);
    for (i, c) in cells.iter_mut().enumerate() {
        c.staff_required_persons = needs[i];
        c.staff_assigned_persons = crew[i];
        c.embark_assigned_persons = troops[i] + residents[i];
    }
    (m_total, h_total)
}

fn embark_options(world: &WorldV2, seat: &Seat, ship_id: &str, free: i64) -> Vec<ViewEmbarkOption> {
    let mut options = Vec::new();
    let Seat::Lord { polity_id } = seat else {
        return options;
    };
    let ship = &world.assets.ships[ship_id];
    let LocationId::System(sid) = &ship.location else {
        return options;
    };
    if free <= 0 || ship.hp_milli <= 0 || ship.owner != OwnerId::Polity(polity_id.clone()) {
        return options;
    }
    let Some(sys) = world.galaxy.systems.get(sid) else {
        return options;
    };
    for pid in &sys.planet_ids {
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        if pl.owner_polity.as_ref() != Some(polity_id) {
            continue;
        }
        let Some(forces) = world.governance.ground_warfare.planet_forces.get(pid) else {
            continue;
        };
        let mut by_kind = BTreeMap::new();
        for unit in &forces.garrison_slices {
            *by_kind.entry(unit.canonical_unit_id()).or_insert(0i64) += unit.heads;
        }
        for (kind, available) in by_kind {
            if available <= 0 {
                continue;
            }
            let Some(def) = ground_warfare::lookup_ground_unit_def(world.data(), kind) else {
                continue;
            };
            options.push(ViewEmbarkOption {
                planet_id: pid.clone(),
                planet_name: pl.name.clone(),
                unit_kind: kind.to_string(),
                unit_label_zh: def.label_zh.clone(),
                available,
                heads: available.min(free),
            });
        }
    }
    options
}

pub fn project_ship_cutaway_summary(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Option<ViewShipCutawaySummary> {
    let ship = world.assets.ships.get(ship_id)?;
    let topo = build_ship_topology(world, ship_id)?;
    let graph = resolve_ship_boarding_graph(world, ship_id)?;
    let camp = world.assets.active_boardings.get(ship_id);
    let viewer_pol_for_fog = match seat {
        Seat::Lord { polity_id } => Some(polity_id.as_str()),
        Seat::Corp { corp_id } => world.corps.get(corp_id).map(|c| c.host_polity_id.as_str()),
        Seat::System => None,
    };
    let native = crate::v2::ship_blocks::native_deck(world, ship_id);
    let chassis = native.map_or(topo.chassis, |d| d.chassis);
    let mut cells = build_view_cutaway_cells_for_ship(
        world,
        ship_id,
        &topo,
        &graph,
        camp,
        viewer_pol_for_fog,
        native.is_some(),
    );

    let hp_ratio_bp = (((ship.hp_milli.max(0) as i128) * 10_000)
        / (ship.specs.max_hp_milli.max(1) as i128))
    .clamp(0, 10_000) as u16;
    // Keel structural resistance: Honeycomb & ArmoredCitadelVault keep keel near-intact even when outer hull takes hits
    let honeycomb_cnt = topo
        .cells
        .iter()
        .filter(|c| {
            matches!(
                c.shell,
                Some(HullShellKind::HoneycombCellDeck | HullShellKind::ArmoredCitadelVault)
            )
        })
        .count() as u16;
    let keel_floor = (5_500 + honeycomb_cnt * 320).min(9_400);
    let keel_integrity_bp = if ship.hp_milli <= 0 {
        0
    } else {
        hp_ratio_bp.max(((hp_ratio_bp as u32 + keel_floor as u32) / 2) as u16)
    };

    // Synthesize authoritative 5-region subsystem bars mapped directly to actual MacroBlock cells
    // (seamlessly overridden in Web UI if `@p3-damage-limphome`'s live `ship.regional_damage` is also present).
    let region_defs: [(&str, &str, Vec<u8>); 5] = [
        (
            "thruster_nozzles",
            "推进喷管区",
            topo.cells
                .iter()
                .filter(|c| {
                    c.shell == Some(HullShellKind::SternNozzleBay)
                        || c.fitout == Some(FitOutKind::MagneticTorchEngine)
                })
                .map(|c| c.coord.cell_id)
                .collect(),
        ),
        (
            "weapon_mounts",
            "主副武备区",
            topo.cells
                .iter()
                .filter(|c| c.fitout == Some(FitOutKind::HeavyTurretOrSpinalMount))
                .map(|c| c.coord.cell_id)
                .collect(),
        ),
        (
            "point_defense_airlocks",
            "近防与外舷气闸区",
            topo.cells
                .iter()
                .filter(|c| {
                    c.fitout == Some(FitOutKind::PointDefenseArray)
                        || c.coord.is_exterior_perimeter
                })
                .map(|c| c.coord.cell_id)
                .collect(),
        ),
        (
            "thermal_power_trunk",
            "散热与配电干线",
            topo.cells
                .iter()
                .filter(|c| {
                    matches!(
                        c.fitout,
                        Some(FitOutKind::FusionReactorCore | FitOutKind::ThermalRadiatorWing)
                    )
                })
                .map(|c| c.coord.cell_id)
                .collect(),
        ),
        (
            "command_bridge_sensors",
            "指挥舰桥与传感器",
            topo.cells
                .iter()
                .filter(|c| {
                    matches!(
                        c.fitout,
                        Some(
                            FitOutKind::ArmoredCommandBridge | FitOutKind::FireControlSupercomputer
                        )
                    )
                })
                .map(|c| c.coord.cell_id)
                .collect(),
        ),
    ];

    let five_regions: Vec<ViewCutawayRegionBar> = region_defs
        .into_iter()
        .map(|(rid, lbl, mapped)| {
            let seized_in_reg = mapped
                .iter()
                .filter(|cid| camp.is_some_and(|cm| cm.seized_cells.contains(cid)))
                .count();
            let reg_penalty = if mapped.is_empty() {
                0u16
            } else {
                ((seized_in_reg as u32 * 4_500) / (mapped.len() as u32)).min(8_500) as u16
            };
            let reg_bp = hp_ratio_bp.saturating_sub(reg_penalty);
            let badge = if reg_bp >= 7_500 {
                "战备良好"
            } else if reg_bp >= 3_800 {
                "外层受损"
            } else if reg_bp > 1_200 {
                "重创告警"
            } else {
                "部位瘫痪"
            };
            ViewCutawayRegionBar {
                region_id: rid.to_string(),
                label_zh: lbl.to_string(),
                integrity_bp: reg_bp,
                integrity_pct: ((reg_bp as u32) / 100).min(100) as u8,
                status_badge_zh: badge.to_string(),
                mapped_cells: mapped,
            }
        })
        .collect();

    let limp_home_status_zh = if camp.is_some() {
        "敌军破舱跳帮巷战中 · 推进与撤退锁定".to_string()
    } else if hp_ratio_bp < 3_500 && ship.fuel_ratio_bp > 0 {
        "外层重创但主龙骨完好 · 可拖着残躯返航回坞大修并跨代升级".to_string()
    } else if ship.crew_assigned == 0 {
        "无在岗操作舰员（战利舰待派驻本国舰员接管武器与推进）".to_string()
    } else {
        "主龙骨承力稳固 · 全航速正常值勤".to_string()
    };

    let nav_cnt = count_ship_role_persons(world, ship_id, ShipCohortRole::NavalCrew);
    let mar_cnt = count_ship_role_persons(world, ship_id, ShipCohortRole::Marine);
    let civ_cnt = count_ship_role_persons(world, ship_id, ShipCohortRole::Civilian);
    let pax_cnt = count_ship_role_persons(world, ship_id, ShipCohortRole::Passenger);
    let pri_cnt = count_ship_role_persons(world, ship_id, ShipCohortRole::Prisoner);
    let tot_cnt = nav_cnt + mar_cnt + civ_cnt + pax_cnt + pri_cnt;

    let (viewer_host_polity, viewer_corp_opt, can_manage_prisoners) = match seat {
        Seat::Lord { polity_id } => (
            polity_id.clone(),
            world
                .corps
                .values()
                .find(|c| c.host_polity_id == *polity_id)
                .map(|c| c.id.clone()),
            ship.owner == OwnerId::Polity(polity_id.clone()) && pri_cnt > 0,
        ),
        Seat::Corp { corp_id } => {
            let h = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .unwrap_or_else(|| world.player_polity_id.clone());
            (
                h,
                Some(corp_id.clone()),
                ship.owner == OwnerId::Corp(corp_id.clone()) && pri_cnt > 0,
            )
        }
        Seat::System => (
            world.player_polity_id.clone(),
            Some(world.player_corp_id.clone()),
            pri_cnt > 0,
        ),
    };

    let captured_src = extract_captured_foreign_source(world, ship_id, &viewer_host_polity);
    let already_re = is_already_reverse_engineered(world, ship_id);
    let docked_friendly = is_ship_docked_at_friendly_starport(
        world,
        ship_id,
        &viewer_host_polity,
        viewer_corp_opt.as_deref(),
    );
    let authorized_for_re = match seat {
        Seat::Lord { polity_id } => ship.owner == OwnerId::Polity(polity_id.clone()),
        Seat::Corp { corp_id } => {
            ship.owner == OwnerId::Corp(corp_id.clone())
                || ship.owner == OwnerId::Polity(viewer_host_polity.clone())
        }
        Seat::System => true,
    };

    let matching_pitch = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .find(|p| p.prototype_ship_id.as_deref() == Some(ship_id))
        .or_else(|| {
            world
                .contracts
                .pitch_book
                .proposals
                .values()
                .find(|p| p.blueprint_id == ship.blueprint_id)
        });
    let active_refit = world
        .contracts
        .pitch_book
        .refit_jobs
        .values()
        .find(|j| j.ship_id == ship_id)
        .map(|j| {
            format!(
                "在坞现代化大改 -> {} (已完成 {}%)",
                j.target_blueprint_name,
                if j.total_labor > 0 {
                    (j.completed_labor.saturating_mul(100) / j.total_labor).min(100)
                } else {
                    0
                }
            )
        });

    let years = ship.age_months / 12;
    let rem_m = ship.age_months % 12;
    let sea_rep = matching_pitch.and_then(|p| p.sea_trial_report.as_ref());
    let sea_trial_lineage = ViewSeaTrialChronicleSummary {
        hull_serial: ship
            .origin
            .as_ref()
            .map(|o| o.hull_serial.clone())
            .unwrap_or_else(|| format!("HULL-{}", ship.id)),
        block_label: ship
            .origin
            .as_ref()
            .map(|o| o.block_label.clone())
            .unwrap_or_else(|| "Block I".to_string()),
        keel_laid_day: ship.origin.as_ref().map(|o| o.keel_laid_day).unwrap_or(1),
        commissioned_day: ship
            .origin
            .as_ref()
            .map(|o| o.commissioned_day)
            .unwrap_or(1),
        age_months: ship.age_months,
        age_years_label_zh: format!("{years} 年 {rem_m} 个月"),
        tech_family_key: matching_pitch.map(|p| p.tech_family_key.clone()),
        sea_trial_outcome_label: sea_rep.map(|r| r.outcome.label_zh().to_string()),
        composite_perf_delta_bp: sea_rep.map(|r| r.composite_perf_delta_bp),
        real_cost_delta_bp: sea_rep.map(|r| r.real_cost_delta_bp),
        installed_component_labels: ship
            .origin
            .as_ref()
            .map(|o| {
                o.installed_components
                    .iter()
                    .map(|ic| format!("{} (r{})", ic.component_name, ic.revision))
                    .collect()
            })
            .unwrap_or_default(),
        active_refit_label: active_refit,
    };

    let chassis_tier = serde_json::to_value(chassis)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "capital".to_string());
    let eval = match topo.eval {
        Some(ref ev) => ev.clone(),
        None => resolve_or_synthesize_ship_macro_state(world, ship_id)?.1,
    };

    let nominal = i64::from(ship.specs.crew_nominal);
    let assigned = i64::from(ship.crew_assigned);
    let (marine_capacity_total, civilian_capacity_total) = staff_cutaway(
        world.data(), chassis, &mut cells, nominal, assigned, mar_cnt, civ_cnt,
    );
    Some(ViewShipCutawaySummary {
        staff_required_total: nominal,
        staff_assigned_total: assigned,
        staff_half_persons: nominal / 2,
        staff_fill_bp: (assigned * 10_000 / nominal.max(1)).clamp(0, 10_000) as u16,
        marine_capacity_total,
        civilian_capacity_total,
        embark_options: embark_options(world, seat, ship_id, marine_capacity_total - mar_cnt),
        ship_id: ship.id.clone(),
        ship_name: ship.name.clone(),
        chassis_tier,
        chassis_label_zh: chassis.label_zh_with_data(world.data()).to_string(),
        dynamic_class_name: eval.dynamic_class_name.clone(),
        grid_rows: chassis.grid_rows_with_data(world.data()),
        grid_cols: chassis.grid_cols_with_data(world.data()),
        has_deep_core: chassis.has_deep_core_with_data(world.data()),
        keel_integrity_bp,
        keel_integrity_pct: ((keel_integrity_bp as u32) / 100).min(100) as u8,
        structural_max_util_bp: eval.structural.max_edge_util_bp,
        launch_safe: eval.structural.launch_safe,
        limp_home_status_zh,
        five_regions,
        cells,
        edges: topo.edges,
        naval_crew_persons: nav_cnt,
        marine_persons: mar_cnt,
        civilian_persons: civ_cnt,
        passenger_persons: pax_cnt,
        prisoner_persons: pri_cnt,
        total_persons: tot_cnt,
        suggested_ransom_price: compute_suggested_ransom_price_for_world(world, pri_cnt),
        is_captured_foreign_prize: captured_src.is_some(),
        captured_from_polity: captured_src.clone(),
        already_reverse_engineered: already_re,
        docked_at_friendly_port: docked_friendly,
        can_reverse_engineer: captured_src.is_some()
            && !already_re
            && docked_friendly
            && authorized_for_re,
        can_manage_prisoners,
        sea_trial_lineage,
    })
}

/// Project active boarding campaigns visible to `viewer_polity_id` (where viewer is either
/// `attacker_polity`, `defender_polity`, an authorized war ally, or `Seat::System`), enforcing
/// `vtruth` fog-of-war masking for non-system viewers!
pub fn project_visible_boarding_campaigns(
    world: &WorldV2,
    viewer_polity_id: &str,
    is_system: bool,
) -> Vec<ViewBoardingCampaign> {
    world
        .assets
        .active_boardings
        .keys()
        .filter_map(|sid| {
            let camp = world.assets.active_boardings.get(sid)?;
            if is_system {
                project_ship_boarding_campaign_for_viewer(world, sid, None)
            } else if camp.attacker_polity == viewer_polity_id
                || camp.defender_polity == viewer_polity_id
                || can_polity_join_boarding_side(world, viewer_polity_id, camp, BoardingSide::Attack)
                || can_polity_join_boarding_side(world, viewer_polity_id, camp, BoardingSide::Defend)
            {
                project_ship_boarding_campaign_for_viewer(world, sid, Some(viewer_polity_id))
            } else {
                None
            }
        })
        .collect()
}

/// Project actionable boarding assault targets in active war zones for `viewer_polity_id`
/// (including Wild Faction ships and Layer-2 force-entry targets!).
pub fn project_boarding_target_options(
    world: &WorldV2,
    viewer_polity_id: &str,
) -> Vec<ViewBoardingTargetOption> {
    let Some(pol) = world.polities.get(viewer_polity_id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (fid, flt) in &pol.fleets {
        if flt.owner_house.is_some() || flt.travel_days_left > 0 || flt.ship_ids.is_empty() {
            continue;
        }
        let sys_id = &flt.system_id;
        let (marines, hangars, _) =
            fleet_marine_and_shuttle_stats(world, viewer_polity_id, fid, sys_id);
        let surplus_crew: i64 = flt
            .ship_ids
            .iter()
            .filter_map(|sid| world.assets.ships.get(sid))
            .filter(|s| s.hp_milli > 0 && ship_system_id(world, &s.id).as_deref() == Some(sys_id.as_str()))
            .map(|s| ((s.crew_assigned as i64 - s.specs.crew_min as i64).max(0) * 2) / 3)
            .sum();
        let avail_marines = if marines > 0 { marines } else { surplus_crew };
        if avail_marines <= 0 {
            continue;
        }
        let force_entry_reason =
            check_fleet_force_entry_capability(world, viewer_polity_id, fid, sys_id);
        let sys_name = world
            .galaxy
            .systems
            .get(sys_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sys_id.clone());

        for (sid, ship) in &world.assets.ships {
            if ship.hp_milli <= 0 || world.assets.active_boardings.contains_key(sid) {
                continue;
            }
            if ship_system_id(world, sid).as_deref() != Some(sys_id.as_str()) {
                continue;
            }
            let Some(def_pid) = ship_affiliated_polity(world, sid) else {
                continue;
            };
            if def_pid == viewer_polity_id || !polities_at_war(world, viewer_polity_id, &def_pid) {
                continue;
            }
            let Ok(policy) = boarding_policy(world, viewer_polity_id, sid, None) else {
                continue;
            };
            let Some(reason) = check_target_compromised_for_boarding(world, sid)
                .or_else(|| force_entry_reason.clone())
            else {
                continue;
            };
            let def_name = world
                .polities
                .get(&def_pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| def_pid.clone());
            let hp_pct = (((ship.hp_milli as i128) * 100) / (ship.specs.max_hp_milli.max(1) as i128))
                .clamp(0, 100) as u8;
            let default_mission_plan = policy
                .allowed_plans
                .first()
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "capture_hull".to_string());
            out.push(ViewBoardingTargetOption {
                attacker_fleet_id: fid.clone(),
                attacker_fleet_name: flt.name.clone(),
                target_ship_id: sid.clone(),
                target_ship_name: ship.name.clone(),
                target_hull_class: ship.specs.hull_class,
                target_polity: def_pid,
                target_polity_name: def_name,
                system_id: sys_id.clone(),
                system_name: sys_name.clone(),
                target_hp_pct: hp_pct,
                attacker_marines_available: avail_marines,
                shuttle_hangar_count: hangars,
                breach_reason_zh: reason,
                architecture_style: policy.style.as_str().to_string(),
                style_label_zh: policy.style.label_zh().to_string(),
                allowed_plans: policy
                    .allowed_plans
                    .iter()
                    .map(|m| m.as_str().to_string())
                    .collect(),
                can_capture_hull: policy.can_capture_hull,
                default_mission_plan,
            });
        }
    }
    out
}

// ============================= 11. Unit Tests =============================

#[cfg(test)]
mod tests {
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::ship_blocks::evaluate_macro_block_layout;
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::ship::boarding_graph::effective_defense;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::ship_blocks::MacroBlockPlacement;
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{
        CommandEnvelope, DiplomaticState, FleetDoctrine, FleetV2, GalaxySpec, SeatCommand,
        ShipInstance, ShipOriginV2, V2RulesConfig, YardScale,
    };

    fn make_boarding_test_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "phase3_boarding_corridor_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p3_boarding".into(),
            &spec,
            "星穹皇室".into(),
            "天工重船".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        reconcile_or_migrate_ship_cohorts(&mut w);
        w.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w
    }

    fn declare_mutual_war(w: &mut WorldV2, p0: &str, p1: &str) {
        w.polities
            .get_mut(p0)
            .unwrap()
            .diplomacy
            .insert(p1.to_string(), DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut(p1)
            .unwrap()
            .diplomacy
            .insert(p0.to_string(), DiplomaticState::War { war_score_bp: 0 });
    }

    /// Build a Capital `OpenMegaBay` commercial-corridor ship layout (wide open halls, zero cover).
    fn build_open_megabay_capital_layout() -> MacroBlockLayout {
        let b = |anchor_cell: u8, shell: HullShellKind, fitout: FitOutKind| MacroBlockPlacement {
            anchor_cell,
            span_rows: 1,
            span_cols: 1,
            shell,
            fitout: Some(fitout),
        };
        MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(0, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(3, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
                b(4, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(5, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
                b(6, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(7, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(8, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
                b(9, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            ..Default::default()
        }
    }

    /// Build an identical-tier Capital `HoneycombCellDeck` + `HeavyMarineBarracks` + `FieldHospitalBioLab`
    /// fortress choke-point layout around Bridge (#1) and Reactor (#10).
    fn build_honeycomb_fortress_capital_layout(include_hospital: bool) -> MacroBlockLayout {
        let b = |anchor_cell: u8, shell: HullShellKind, fitout: FitOutKind| MacroBlockPlacement {
            anchor_cell,
            span_rows: 1,
            span_cols: 1,
            shell,
            fitout: Some(fitout),
        };
        let med_or_hab = if include_hospital {
            FitOutKind::FieldHospitalBioLab
        } else {
            FitOutKind::FireControlSupercomputer
        };
        MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(0, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(4, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(6, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(7, HullShellKind::HoneycombCellDeck, med_or_hab),
                b(8, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(9, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            ..Default::default()
        }
    }

    fn spawn_custom_capital_ship(
        w: &mut WorldV2,
        owner_pid: &str,
        fleet_id: &str,
        sys_id: &str,
        ship_id: &str,
        name: &str,
        layout: MacroBlockLayout,
        hp_pct: i64,
        crew: i64,
        marines: i64,
        civilians: i64,
    ) {
        let cap_planet = w.polities[owner_pid].capital_planet_id.clone();
        // Ensure plenty of reserve & civilian persons in PlanetPopPool (adjusting planet population consistently)
        {
            let pool = w
                .polities
                .get_mut(owner_pid)
                .unwrap()
                .pop_pools
                .get_mut(&cap_planet)
                .unwrap();
            pool.naval_reserve_persons += crew + marines + 50_000;
            pool.civilian_persons += civilians + 100_000;
            let next_pop = pool.total_persons() / crate::v2::types::PERSONS_PER_POP;
            w.galaxy.planets.get_mut(&cap_planet).unwrap().population = next_pop;
        }

        let eval = evaluate_macro_block_layout(None, &layout);
        let max_hp = eval.synthesized_specs.max_hp_milli.max(100_000);
        let hp_milli = (max_hp * hp_pct) / 100;
        let ship = ShipInstance {
            id: ship_id.to_string(),
            name: name.to_string(),
            owner: OwnerId::Polity(owner_pid.to_string()),
            blueprint_id: "bp_test_macro".to_string(),
            specs: eval.synthesized_specs.clone(),
            hp_milli,
            crew_assigned: 0,
            training_bp: 10_000,
            remaining_dv_milli: eval.synthesized_specs.delta_v_milli,
            fuel_ratio_bp: 9_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(sys_id.to_string()),
            fleet_id: Some(fleet_id.to_string()),
            damage_remainder: 0,
            age_months: 48,
            origin: Some(ShipOriginV2 {
                hull_serial: format!("CAP-{ship_id}"),
                block_label: "Block I".to_string(),
                keel_laid_day: 1,
                commissioned_day: 120,
                yard_scale: YardScale::Capital,
                installed_components: Vec::new(),
            }),
        };
        w.assets.register_ship(ship).unwrap();
        w.assets
            .ship_block_layouts
            .insert(ship_id.to_string(), layout);
        w.assets.ship_block_evals.insert(ship_id.to_string(), eval);

        let pol = w.polities.get_mut(owner_pid).unwrap();
        pol.fleets
            .entry(fleet_id.to_string())
            .or_insert_with(|| FleetV2 {
                id: fleet_id.to_string(),
                name: format!("特遣舰队-{fleet_id}"),
                owner_polity: owner_pid.to_string(),
                owner_house: None,
                system_id: sys_id.to_string(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: Vec::new(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_500,
            })
            .ship_ids
            .push(ship_id.to_string());

        if crew > 0 {
            embark_persons_to_ship(
                w,
                owner_pid,
                &cap_planet,
                ship_id,
                ShipCohortRole::NavalCrew,
                crew,
            )
            .unwrap();
        }
        if marines > 0 {
            embark_persons_to_ship(
                w,
                owner_pid,
                &cap_planet,
                ship_id,
                ShipCohortRole::Marine,
                marines,
            )
            .unwrap();
        }
        if civilians > 0 {
            embark_persons_to_ship(
                w,
                owner_pid,
                &cap_planet,
                ship_id,
                ShipCohortRole::Civilian,
                civilians,
            )
            .unwrap();
        }
        verify_all_ship_cohorts_conserved(w).unwrap();
    }

    #[test]
    fn topology_dependent_boarding_open_megabay_falls_fast_vs_honeycomb_barracks_hospital_holds_with_40pct_lower_mortality() {
        // Scenario A: Capital ship built with OpenMegaBay commercial corridors
        let mut w_open = make_boarding_test_world();
        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let battle_sys = w_open.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w_open, emp0, emp1);

        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w_open,
            emp0,
            "flt_assault",
            &battle_sys,
            "ship_att_carrier",
            "破城突击母舰",
            carrier_layout.clone(),
            100,
            460,
            24_000,
            0,
        );
        spawn_custom_capital_ship(
            &mut w_open,
            emp1,
            "flt_def_open",
            &battle_sys,
            "ship_open_target",
            "通高商街巨舰",
            build_open_megabay_capital_layout(),
            55, // <= 70% outer defenses compromised
            460,
            15_000,
            80_000,
        );

        let alert_open = launch_marine_boarding_assault(
            &mut w_open,
            emp0,
            "flt_assault",
            "ship_open_target",
            true,
        )
        .unwrap();
        assert!(
            alert_open.contains("【跳帮警报】"),
            "must emit keyframe slowdown tag: {alert_open}"
        );
        verify_all_ship_cohorts_conserved(&w_open).unwrap();

        let mut open_days_to_fall = 0u32;
        let mut open_att_casualties = 0i64;
        let mut last_open_notes: Vec<String> = Vec::new();
        for d in 1..=20 {
            w_open.clock.day += 1;
            if let Some(camp) = w_open.assets.active_boardings.get("ship_open_target") {
                open_att_casualties = camp.attacker_casualties_total;
            }
            let notes = step_boarding_combat_day(&mut w_open).unwrap();
            if !notes.is_empty() {
                last_open_notes = notes.clone();
            }
            verify_all_ship_cohorts_conserved(&w_open).unwrap();
            w_open.ledger.verify_invariants().unwrap();
            if notes.iter().any(|n| n.contains("【跳帮夺舰】")) {
                open_days_to_fall = d;
                break;
            }
        }
        let open_diag = w_open.assets.active_boardings.get("ship_open_target").map(|c| {
            format!(
                "phase={:?} day={} stall={} hold={} seized={:?} att={} def={}",
                c.phase,
                c.days_elapsed,
                c.stall_days,
                c.hold_objectives_days,
                c.seized_cells,
                camp_total_attacker_interior_heads(c),
                camp_total_defender_interior_heads(c)
            )
        });
        assert!(
            open_days_to_fall > 0 && open_days_to_fall <= 10,
            "OpenMegaBay Capital ship should fall rapidly within <= 10 days (1-hop/day + objective hold), took {open_days_to_fall}; diag={open_diag:?}; notes={last_open_notes:?}"
        );
        assert_eq!(
            w_open.assets.ships["ship_open_target"].owner,
            OwnerId::Polity(emp0.to_string())
        );

        // Scenario B1 (with FieldHospitalBioLab) vs B2 (without FieldHospitalBioLab):
        // Identical-tier Capital ship designed with HoneycombCellDeck + HeavyMarineBarracks choke-points!
        let run_fortress_case = |with_hospital: bool| -> (bool, u32, i64, i64) {
            let mut w = make_boarding_test_world();
            declare_mutual_war(&mut w, emp0, emp1);
            spawn_custom_capital_ship(
                &mut w,
                emp0,
                "flt_assault",
                &battle_sys,
                "ship_att_carrier",
                "破城突击母舰",
                carrier_layout.clone(),
                100,
                460,
                24_000,
                0,
            );
            spawn_custom_capital_ship(
                &mut w,
                emp1,
                "flt_def_fort",
                &battle_sys,
                "ship_fort_target",
                "蜂窝要塞战列舰",
                build_honeycomb_fortress_capital_layout(with_hospital),
                55,
                460,
                15_000,
                80_000,
            );

            let def_mil_before = count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::Marine)
                + count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::NavalCrew);
            let att_mar_before =
                count_ship_role_persons(&w, "ship_att_carrier", ShipCohortRole::Marine);

            launch_marine_boarding_assault(&mut w, emp0, "flt_assault", "ship_fort_target", true)
                .unwrap();

            // Measure Day-1 mortality directly AND full campaign outcome
            let mut days_fought = 0u32;
            for _ in 1..=20 {
                w.clock.day += 1;
                days_fought += 1;
                let _ = step_boarding_combat_day(&mut w).unwrap();
                verify_all_ship_cohorts_conserved(&w).unwrap();
                w.ledger.verify_invariants().unwrap();
                if !w.assets.active_boardings.contains_key("ship_fort_target") {
                    break;
                }
            }
            let held = w.assets.ships["ship_fort_target"].owner == OwnerId::Polity(emp1.to_string());
            let def_mil_after = count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::Marine)
                + count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::NavalCrew)
                + count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::Prisoner);
            let att_mar_after =
                count_ship_role_persons(&w, "ship_att_carrier", ShipCohortRole::Marine)
                    + if !held {
                        count_ship_role_persons(&w, "ship_fort_target", ShipCohortRole::Marine)
                    } else {
                        0
                    };
            (
                held,
                days_fought,
                att_mar_before - att_mar_after,
                def_mil_before - def_mil_after,
            )
        };

        let (fort_held_hosp, fort_days_hosp, fort_att_lost_hosp, fort_def_lost_hosp) =
            run_fortress_case(true);
        let (_fort_held_no_hosp, _fort_days_no_hosp, _fort_att_lost_no_hosp, fort_def_lost_no_hosp) =
            run_fortress_case(false);

        // Fortress ship must either repel the assault outright OR hold much longer and inflict heavy attacker casualties!
        assert!(
            fort_held_hosp || fort_days_hosp >= open_days_to_fall * 2,
            "Honeycomb+Barracks fortress must hold off or take >=2x longer than OpenMegaBay (held={fort_held_hosp}, fort_days={fort_days_hosp} vs open_days={open_days_to_fall})"
        );
        assert!(
            fort_att_lost_hosp > open_att_casualties * 2,
            "Honeycomb+Barracks fortress must inflict >2x heavier attacker losses ({fort_att_lost_hosp} vs {open_att_casualties})"
        );

        // Exact 40% lower defender mortality check on Day 1 identical firefight (`FieldHospitalBioLab` vs none):
        let day1_defender_deaths = |with_hospital: bool| -> i64 {
            let mut w = make_boarding_test_world();
            declare_mutual_war(&mut w, emp0, emp1);
            spawn_custom_capital_ship(
                &mut w,
                emp0,
                "flt_assault",
                &battle_sys,
                "ship_att_carrier",
                "破城突击母舰",
                carrier_layout.clone(),
                100,
                460,
                24_000,
                0,
            );
            spawn_custom_capital_ship(
                &mut w,
                emp1,
                "flt_def_fort",
                &battle_sys,
                "ship_fort_target",
                "蜂窝要塞战列舰",
                build_honeycomb_fortress_capital_layout(with_hospital),
                55,
                460,
                15_000,
                0,
            );
            launch_marine_boarding_assault(&mut w, emp0, "flt_assault", "ship_fort_target", true)
                .unwrap();
            let _ = step_boarding_combat_day(&mut w).unwrap();
            w.assets.active_boardings["ship_fort_target"].defender_military_casualties_total
        };
        let d1_hosp = day1_defender_deaths(true);
        let d1_no_hosp = day1_defender_deaths(false);
        assert!(
            d1_no_hosp > 0 && (d1_hosp * 100) <= (d1_no_hosp * 61),
            "FieldHospitalBioLab must reduce defender mortality by ~40% (with_hosp={d1_hosp}, without_hosp={d1_no_hosp}, full_campaign: {fort_def_lost_hosp} vs {fort_def_lost_no_hosp})"
        );
    }

    #[test]
    fn titan_capture_prisoner_conversion_ransom_repatriation_and_foreign_tech_reverse_engineering_preserve_sfc_and_cohorts() {
        let mut w = make_boarding_test_world();
        let emp0 = w.player_polity_id.clone();
        let emp1 = "empire_1".to_string();
        let corp0 = w.player_corp_id.clone();
        let home_sys = w.polities[&emp0].capital_system_id.clone();
        declare_mutual_war(&mut w, &emp0, &emp1);

        let initial_ext_flow = w.ledger.cumulative_external_flow;

        // Spawn empire_0 assault carrier fleet + empire_1 crippled Titan Metropolis in empire_0's capital starport system
        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            &emp0,
            "flt_royal_marines",
            &home_sys,
            "ship_royal_carrier",
            "皇家陆战突击母舰",
            carrier_layout,
            100,
            35_000,
            45_000,
            0,
        );

        let titan_layout = synthesize_preset_layout(BlockChassisTier::Titan, "space_city_titan");
        spawn_custom_capital_ship(
            &mut w,
            &emp1,
            "flt_enemy_titan",
            &home_sys,
            "ship_enemy_titan",
            "异星百年泰坦移动都城",
            titan_layout,
            45, // outer hull damaged in fleet siege
            1_450,
            8_000,
            220_000,
        );

        // Execute boarding launch through authoritative SeatCommand path!
        let lord_seat = Seat::Lord {
            polity_id: emp0.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: corp0.clone(),
        };

        let r_launch = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_p3_boarding".into(),
                server_seq: 1,
                seat: lord_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::LaunchMarineBoardingAssault {
                    attacker_fleet_id: "flt_royal_marines".into(),
                    target_ship_id: "ship_enemy_titan".into(),
                },
            },
        );
        assert!(r_launch.ok, "{}", r_launch.message);
        assert!(r_launch.message.contains("【跳帮警报】"));

        // Step corridor warfare until Bridge (#1) + DeepCore Reactor (#15) are captured!
        let weights = V2AiWeights::default();
        let mut captured = false;
        for _ in 0..25 {
            let notes = step_day_v2(&mut w, &weights).unwrap();
            w.ledger.verify_invariants().unwrap();
            verify_all_ship_cohorts_conserved(&mut w).unwrap();
            if notes.iter().any(|n| n.contains("【跳帮夺舰】")) {
                captured = true;
                break;
            }
        }
        assert!(
            captured,
            "Assault Marines must capture the crippled Titan intact: board={:?} ship={:?} carrier={:?}",
            w.assets.active_boardings.get("ship_enemy_titan"),
            w.assets.ships.get("ship_enemy_titan").map(|s| (&s.owner, &s.location, s.hp_milli, s.crew_assigned)),
            w.assets.ships.get("ship_royal_carrier").map(|s| (&s.owner, &s.location, s.hp_milli, s.crew_assigned))
        );

        // Verify intact ownership transfer + crew_assigned == 0 + surviving enemy military converted to Prisoner!
        let titan = &w.assets.ships["ship_enemy_titan"];
        assert_eq!(titan.owner, OwnerId::Polity(emp0.clone()));
        assert_eq!(
            titan.crew_assigned, 0,
            "captured prisoners must NEVER operate weapons (crew_assigned must be 0)"
        );
        let prisoner_cnt =
            count_ship_role_persons(&w, "ship_enemy_titan", ShipCohortRole::Prisoner);
        assert!(
            prisoner_cnt > 0,
            "surviving original crew & marines must convert to Prisoner cohorts"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Check projection of 4-tab cutaway summary & chronicle
        let cutaway = project_ship_cutaway_summary(&w, &lord_seat, "ship_enemy_titan").unwrap();
        assert!(cutaway.is_captured_foreign_prize);
        assert!(cutaway.can_reverse_engineer);
        assert!(cutaway.can_manage_prisoners);
        assert_eq!(cutaway.prisoner_persons, prisoner_cnt);
        assert_eq!(cutaway.five_regions.len(), 5);
        assert_eq!(cutaway.cells.len(), 16);

        // Ransom prisoners (`OriginPolity -> CaptorPolity` real cash transfer + 100% repatriation to origin_planet)
        let emp0_bal_before = w.ledger.balance(&AccountId::Polity(emp0.clone()));
        let emp1_bal_before = w.ledger.balance(&AccountId::Polity(emp1.clone()));
        let emp1_cap_pl = w.polities[&emp1].capital_planet_id.clone();
        let emp1_pl_total_before = w.polities[&emp1].pop_pools[&emp1_cap_pl].total_persons();
        let emp1_civ_before = w.polities[&emp1].pop_pools[&emp1_cap_pl].civilian_persons;

        let ransom_ask = Milli::from_int(180);
        let r_ransom = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_p3_boarding".into(),
                server_seq: 2,
                seat: lord_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::ManageShipPrisoners {
                    ship_id: "ship_enemy_titan".into(),
                    action: "ransom".into(),
                    ransom_price: Some(ransom_ask),
                },
            },
        );
        assert!(r_ransom.ok, "{}", r_ransom.message);

        let emp0_bal_after = w.ledger.balance(&AccountId::Polity(emp0.clone()));
        let emp1_bal_after = w.ledger.balance(&AccountId::Polity(emp1.clone()));
        let paid = emp0_bal_after - emp0_bal_before;
        assert!(paid > Milli::ZERO, "captor treasury must receive real ransom payment");
        assert_eq!(
            emp1_bal_before - emp1_bal_after,
            paid,
            "ransom must be 100% zero-sum Polity -> Polity transfer"
        );
        assert_eq!(
            count_ship_role_persons(&w, "ship_enemy_titan", ShipCohortRole::Prisoner),
            0
        );
        assert_eq!(
            w.polities[&emp1].pop_pools[&emp1_cap_pl].civilian_persons,
            emp1_civ_before + prisoner_cnt
        );
        assert_eq!(
            w.polities[&emp1].pop_pools[&emp1_cap_pl].total_persons(),
            emp1_pl_total_before
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();

        // Reverse-engineer the captured Titan docked at friendly starport -> real R&D tech gain!
        ensure_patent_ecosystem_initialized(&mut w);
        let keel_gen_before = w
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen(&corp0, TechFrontier::KeelGravityMaterials);
        let mag_prec_before = w.corps[&corp0].science.physics_laws[&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;

        let r_rev = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_p3_boarding".into(),
                server_seq: 3,
                seat: corp_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::ReverseEngineerCapturedShip {
                    ship_id: "ship_enemy_titan".into(),
                },
            },
        );
        assert!(r_rev.ok, "{}", r_rev.message);
        assert!(
            !is_already_reverse_engineered(&w, "ship_enemy_titan"),
            "Reverse engineering must run as a timed campaign, not instant 0-day completion"
        );
        let mut rev_done_notes = Vec::new();
        for _ in 0..80 {
            rev_done_notes.extend(crate::v2::timed_ops::step_timed_ops_day(&mut w).unwrap());
            if is_already_reverse_engineered(&w, "ship_enemy_titan") {
                break;
            }
        }
        assert!(
            rev_done_notes.iter().any(|n| n.contains("【逆向工程完成】")),
            "Timed reverse-engineering dispatch must complete and emit 【逆向工程完成】: {rev_done_notes:?}"
        );

        let keel_gen_after = w
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen(&corp0, TechFrontier::KeelGravityMaterials);
        let mag_prec_after = w.corps[&corp0].science.physics_laws[&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;
        assert!(
            keel_gen_after > keel_gen_before,
            "Reverse-engineering captured Titan must advance KeelGravityMaterials frontier gen ({keel_gen_before} -> {keel_gen_after})"
        );
        assert!(
            mag_prec_after > mag_prec_before,
            "Reverse-engineering must boost Magnetoplasma fit precision ({mag_prec_before} -> {mag_prec_after})"
        );
        // Hull remains intact and duplicate reverse-engineering is rejected!
        assert!(w.assets.ships.contains_key("ship_enemy_titan"));
        let r_dup = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_p3_boarding".into(),
                server_seq: 4,
                seat: lord_seat,
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::ReverseEngineerCapturedShip {
                    ship_id: "ship_enemy_titan".into(),
                },
            },
        );
        assert!(!r_dup.ok);

        // Zero post-genesis External money creation & full ledger/cohort invariants!
        assert_eq!(w.ledger.cumulative_external_flow, initial_ext_flow);
        w.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn tactical_ai_auto_boarding_and_treasury_bounded_ransom_or_repatriation_never_violate_sfc() {
        let mut w = make_boarding_test_world();
        let emp0 = w.player_polity_id.clone();
        let emp1 = "empire_1".to_string(); // AI polity
        let sys_war = w.polities[&emp1].capital_system_id.clone();
        declare_mutual_war(&mut w, &emp0, &emp1);
        let initial_ext_flow = w.ledger.cumulative_external_flow;

        // AI empire_1 has an assault carrier fleet in sys_war; empire_0 has a crippled OpenMegaBay Capital ship there!
        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            &emp1,
            "flt_ai_hunters",
            &sys_war,
            "ship_ai_carrier",
            "异星突击母舰",
            carrier_layout,
            100,
            460,
            30_000,
            0,
        );
        spawn_custom_capital_ship(
            &mut w,
            &emp0,
            "flt_player_crippled",
            &sys_war,
            "ship_crippled_cap",
            "重创远洋巨舰",
            build_open_megabay_capital_layout(),
            40,
            460,
            4_000,
            25_000,
        );

        // Tactical AI must automatically launch boarding and emit 【跳帮警报】 during step_boarding_combat_day!
        let day1_notes = step_boarding_combat_day(&mut w).unwrap();
        assert!(
            day1_notes.iter().any(|n| n.contains("【跳帮警报】")),
            "AI fleet should automatically launch boarding assault and emit keyframe slowdown tag: {day1_notes:?}"
        );
        assert!(w.assets.active_boardings.contains_key("ship_crippled_cap"));

        for _ in 0..12 {
            let _ = step_boarding_combat_day(&mut w).unwrap();
            verify_all_ship_cohorts_conserved(&w).unwrap();
            w.ledger.verify_invariants().unwrap();
            if !w.assets.active_boardings.contains_key("ship_crippled_cap") {
                break;
            }
        }
        assert_eq!(
            w.assets.ships["ship_crippled_cap"].owner,
            OwnerId::Polity(emp1.clone())
        );

        // Test treasury-bounded ransom (ask 999,999 Cr > emp0 treasury balance -> bounded cleanly by real treasury!)
        let emp0_treasury = w.ledger.balance(&AccountId::Polity(emp0.clone()));
        assert!(emp0_treasury > Milli::ZERO);
        let ai_seat = Seat::Lord {
            polity_id: emp1.clone(),
        };
        let r_bounded = manage_ship_prisoners(
            &mut w,
            &ai_seat,
            "ship_crippled_cap",
            "ransom",
            Some(Milli::from_int(999_999)),
        )
        .unwrap();
        assert!(r_bounded.contains("【战俘赎回】"));
        assert_eq!(w.ledger.balance(&AccountId::Polity(emp0)), Milli::ZERO);
        assert_eq!(w.ledger.cumulative_external_flow, initial_ext_flow);
        w.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    fn spawn_3d_multideck_ship(
        w: &mut WorldV2,
        owner_pid: &str,
        fleet_id: &str,
        sys_id: &str,
        ship_id: &str,
        name: &str,
        chassis: BlockChassisTier,
        preset: &str,
        hp_pct: i64,
        crew: i64,
        marines: i64,
        civilians: i64,
    ) {
        let deck_layout = crate::v2::ship::synthesize_multideck_preset(chassis, preset);
        let legacy_layout = crate::v2::ship::project_deck_to_legacy_macro_layout(&deck_layout);
        spawn_custom_capital_ship(
            w,
            owner_pid,
            fleet_id,
            sys_id,
            ship_id,
            name,
            legacy_layout,
            hp_pct,
            crew,
            marines,
            civilians,
        );
        let cohorts = w.assets.ship_cohorts.get(ship_id).cloned().unwrap_or_default();
        let rt = crate::v2::ship::damage::init_ship_deck_runtime_state(
            deck_layout,
            100_000,
            &cohorts,
        );
        w.assets.ship_deck_states.insert(ship_id.to_string(), rt);
        verify_all_ship_cohorts_conserved(w).unwrap();
    }

    #[test]
    fn phase2_batch_pd_split_invariance_1x1000_equals_1000x1() {
        // 1. Pure formula invariance: same-day merged batch `1x1000` == `1000x1` AND multi-day trickle never saves lives!
        let mut rem_single = 0u32;
        let dead_single = compute_batch_pd_losses_pure(1_000, 10_000, 1, &mut rem_single);
        let mut rem_split = 0u32;
        let mut dead_split = 0i64;
        for _ in 0..1_000 {
            dead_split += compute_batch_pd_losses_pure(1, 10_000, 1, &mut rem_split);
        }
        assert_eq!(dead_single, 480);
        assert_eq!(dead_split, dead_single, "1000x1 must NEVER bypass PD vs 1x1000");
        assert_eq!(rem_split, rem_single);

        // 2. Full world end-to-end wave-merge invariance: 1 wave of 1,000 vs 20 waves of 50 arriving same day!
        let run_case = |wave_count: usize, heads_per_wave: i64| -> (i64, i64, u32) {
            let mut w = make_boarding_test_world();
            let emp0 = "empire_0";
            let emp1 = "empire_1";
            let sys = w.polities[emp0].capital_system_id.clone();
            declare_mutual_war(&mut w, emp0, emp1);

            let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
            spawn_custom_capital_ship(
                &mut w,
                emp0,
                "flt_att",
                &sys,
                "ship_att_1",
                "攻击母舰",
                carrier_layout.clone(),
                100,
                460,
                2_000,
                0,
            );
            spawn_custom_capital_ship(
                &mut w,
                emp0,
                "flt_rein",
                &sys,
                "ship_rein_1",
                "增援母舰",
                carrier_layout,
                100,
                460,
                4_000,
                0,
            );
            spawn_custom_capital_ship(
                &mut w,
                emp1,
                "flt_def",
                &sys,
                "ship_def_target",
                "守备巨舰",
                build_honeycomb_fortress_capital_layout(false),
                60,
                460,
                8_000,
                0,
            );
            launch_marine_boarding_assault(&mut w, emp0, "flt_att", "ship_def_target", true).unwrap();
            let camp_id = w.assets.active_boardings["ship_def_target"].campaign_id.clone();
            let graph = resolve_ship_boarding_graph(&w, "ship_def_target").unwrap();
            let face0 = graph.face_list.first().copied().unwrap();
            let fi = graph.face_to_idx[&face0];

            for _ in 0..wave_count {
                dispatch_boarding_wave(
                    &mut w,
                    emp0,
                    &camp_id,
                    "ship_def_target",
                    "flt_rein",
                    Some("ship_rein_1"),
                    BoardingSide::Attack,
                    None,
                    heads_per_wave,
                    Some(fi),
                    true,
                )
                .unwrap();
            }
            verify_all_ship_cohorts_conserved(&w).unwrap();
            let mut camp = w.assets.active_boardings.remove("ship_def_target").unwrap();
            let waves = std::mem::take(&mut camp.pending_waves);
            let mut pools = build_system_escort_pd_pools(&w);
            let dead = resolve_boarding_wave_batch_interception(
                &mut w,
                &mut camp,
                BoardingSide::Attack,
                waves,
                &mut pools,
                &graph,
            );
            let att_inside = camp_total_attacker_interior_heads(&camp);
            let rem = camp.pd_remainder_att;
            w.assets.active_boardings.insert("ship_def_target".into(), camp);
            verify_all_ship_cohorts_conserved(&w).unwrap();
            (dead, att_inside, rem)
        };

        let (d1, in1, r1) = run_case(1, 1_000);
        let (d20, in20, r20) = run_case(20, 50);
        let (d100, in100, r100) = run_case(100, 10);
        assert!(d1 > 0, "target PD must inflict positive interception losses");
        assert_eq!((d1, in1, r1), (d20, in20, r20), "1x1000 must equal 20x50 bit-for-bit");
        assert_eq!((d1, in1, r1), (d100, in100, r100), "1x1000 must equal 100x10 bit-for-bit");
    }

    #[test]
    fn phase2_multideck_no_cross_deck_teleport_and_enclosed_core_entry_denied() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let sys = w.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w, emp0, emp1);

        spawn_3d_multideck_ship(
            &mut w,
            emp0,
            "flt_att_3d",
            &sys,
            "ship_att_3d",
            "三维突击母舰",
            BlockChassisTier::Capital,
            "assault_carrier",
            100,
            460,
            6_000,
            0,
        );
        spawn_3d_multideck_ship(
            &mut w,
            emp1,
            "flt_def_titan",
            &sys,
            "ship_titan_3d",
            "四层泰坦巨舰",
            BlockChassisTier::Titan,
            "dreadnought",
            65,
            1_400,
            4_000,
            0,
        );

        let graph = resolve_ship_boarding_graph(&w, "ship_titan_3d").unwrap();
        assert_eq!(graph.cell_count, 60);
        let enclosed_cells = BoardingGraph::mask_to_cells(graph.enclosed_core_mask);
        assert_eq!(enclosed_cells.len(), 6, "Titan must have 6 enclosed core cells");
        for &ec in &enclosed_cells {
            assert!(
                graph.cell_faces[ec as usize].is_empty(),
                "Enclosed core cell #{ec} must have ZERO exposed faces"
            );
            assert!(
                !graph.face_list.iter().any(|f| f.cell == ec),
                "Enclosed core cell #{ec} must never appear in exposed face_list"
            );
        }

        launch_marine_boarding_assault(&mut w, emp0, "flt_att_3d", "ship_titan_3d", true).unwrap();
        let camp_id = w.assets.active_boardings["ship_titan_3d"].campaign_id.clone();

        // Out-of-range face index must be rejected cleanly
        let bad_face = dispatch_boarding_wave(
            &mut w,
            emp0,
            &camp_id,
            "ship_titan_3d",
            "flt_att_3d",
            None,
            BoardingSide::Attack,
            None,
            100,
            Some(250),
            true,
        );
        assert!(bad_face.is_err(), "invalid entry face index must be denied");

        // Place attackers strictly on a ventral Deck -2 exposed cell, mark it seized, and step 1 day:
        // verify ZERO cross-deck teleporting into CitadelBridge!
        let ventral_cell = (0..graph.cell_count)
            .find(|&c| {
                graph.cell_deck_z[c as usize] == -2
                    && !graph.cell_faces[c as usize].is_empty()
                    && (graph.citadel_mask & BoardingGraph::cell_bit(c)) == 0
            })
            .expect("Titan must have exposed Deck -2 cell");
        let citadel_cells = BoardingGraph::mask_to_cells(graph.citadel_mask);
        assert!(!citadel_cells.is_empty());

        {
            let camp = w.assets.active_boardings.get_mut("ship_titan_3d").unwrap();
            let all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            camp.attacker_by_cell.insert(ventral_cell, all_att);
            camp.seized_cells.clear();
            camp.seized_cells.insert(ventral_cell);
            camp.defender_by_cell.remove(&ventral_cell);
        }

        let _ = step_boarding_combat_day(&mut w).unwrap();
        verify_all_ship_cohorts_conserved(&w).unwrap();
        let camp_after = &w.assets.active_boardings["ship_titan_3d"];
        let allowed_after_1_day =
            BoardingGraph::cell_bit(ventral_cell) | graph.neighbors_mask(ventral_cell, true);
        for (&cid, slices) in &camp_after.attacker_by_cell {
            if slices.iter().any(|s| s.heads > 0) {
                assert!(
                    (allowed_after_1_day & BoardingGraph::cell_bit(cid)) != 0,
                    "Attacker teleported from ventral #{ventral_cell} to non-adjacent #{cid} in 1 day!"
                );
                assert!(
                    !citadel_cells.contains(&cid),
                    "Attacker teleported from Deck -2 into CitadelBridge #{cid} in 1 day!"
                );
            }
        }
    }

    #[test]
    fn phase2_mid_battle_friendly_relief_wave_reverses_losing_defense() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let sys = w.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w, emp0, emp1);

        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_att_small",
            &sys,
            "ship_att_small",
            "敌方突击母舰",
            carrier_layout.clone(),
            100,
            460,
            2_600,
            0,
        );
        spawn_custom_capital_ship(
            &mut w,
            emp1,
            "flt_def_underdog",
            &sys,
            "ship_def_underdog",
            "被围要塞舰",
            build_honeycomb_fortress_capital_layout(true),
            65,
            460,
            1_400, // Initially outnumbered by 2,600 attackers!
            0,
        );

        launch_marine_boarding_assault(&mut w, emp0, "flt_att_small", "ship_def_underdog", true)
            .unwrap();
        let camp_id = w.assets.active_boardings["ship_def_underdog"].campaign_id.clone();

        // Day 1: attackers push forward against outnumbered defenders
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        verify_all_ship_cohorts_conserved(&w).unwrap();
        assert!(w.assets.active_boardings.contains_key("ship_def_underdog"));

        // Day 2: Friendly relief fleet arrives mid-battle carrying massive fresh Marines and dispatches 2 relief waves!
        spawn_custom_capital_ship(
            &mut w,
            emp1,
            "flt_def_relief",
            &sys,
            "ship_def_relief_1",
            "皇家驰援运兵舰",
            carrier_layout,
            100,
            460,
            12_000,
            0,
        );
        // Set defender doctrine to CounterSortie so newly landed relief Marines charge straight into the breach!
        set_ship_boarding_doctrine(
            &mut w,
            emp1,
            None,
            Some("ship_def_underdog"),
            BoardingDoctrineSet {
                ext_offense: BoardingExtOffense::ForceBreach,
                int_offense: BoardingIntOffense::SpearheadCore,
                ext_defense: BoardingExtDefense::PointDefenseScreen,
                int_defense: BoardingIntDefense::CounterSortie,
            },
            false,
        )
        .unwrap();

        dispatch_boarding_wave(
            &mut w,
            emp1,
            &camp_id,
            "ship_def_underdog",
            "flt_def_relief",
            Some("ship_def_relief_1"),
            BoardingSide::Defend,
            None,
            3_000,
            None,
            false,
        )
        .unwrap();
        // Verify zero cohort drift while relief wave is in transit inside `pending_waves`!
        assert_eq!(
            w.assets.active_boardings["ship_def_underdog"].pending_waves.len(),
            1
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Advance day so relief wave arrives, lands, and reverses the battle!
        let mut saw_relief_landed = false;
        let mut repelled = false;
        let mut day_trace: Vec<String> = Vec::new();
        for step_i in 1..=35 {
            w.clock.day += 1;
            let notes = step_boarding_combat_day(&mut w).unwrap();
            verify_all_ship_cohorts_conserved(&w).unwrap();
            w.ledger.verify_invariants().unwrap();
            if let Some(c) = w.assets.active_boardings.get("ship_def_underdog") {
                day_trace.push(format!(
                    "d{step_i}:att={} def={} pend_def={} ext_def={} hold={} seized={:?}",
                    camp_total_attacker_interior_heads(c),
                    camp_total_defender_interior_heads(c),
                    camp_pending_side_heads(c, BoardingSide::Defend),
                    c.ext_waves_landed_def,
                    c.hold_objectives_days,
                    c.seized_cells,
                ));
                if c.ext_waves_landed_def >= 1 && c.mid_battle_arrival_waves >= 1 {
                    saw_relief_landed = true;
                }
            } else {
                repelled = true;
                assert!(
                    notes.iter().any(|n| n.contains("【跳帮击退】") || n.contains("【跳帮僵持终止】")),
                    "expected repel/hold outcome, got: {notes:?} | saw_relief={saw_relief_landed} | trace={day_trace:?}"
                );
                break;
            }
            // Dispatch another relief wave if battle continues
            if let Some(c) = w.assets.active_boardings.get("ship_def_underdog").cloned() {
                if c.pending_waves.is_empty() {
                    let _ = dispatch_boarding_wave(
                        &mut w,
                        emp1,
                        &c.campaign_id,
                        "ship_def_underdog",
                        "flt_def_relief",
                        Some("ship_def_relief_1"),
                        BoardingSide::Defend,
                        None,
                        3_000,
                        None,
                        false,
                    );
                }
            }
        }
        assert!(saw_relief_landed, "external defender relief wave must land mid-battle");
        assert!(repelled, "friendly relief waves must repel the outnumbered boarding assault");
        assert_eq!(
            w.assets.ships["ship_def_underdog"].owner,
            OwnerId::Polity(emp1.to_string()),
            "ship must remain in defender hands after relief reversal"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn phase2_sabotage_energy_pool_powers_off_turrets_and_extracts_cleanly() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let sys = w.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w, emp0, emp1);

        spawn_3d_multideck_ship(
            &mut w,
            emp0,
            "flt_sab_att",
            &sys,
            "ship_sab_carrier",
            "特种破袭母舰",
            BlockChassisTier::Capital,
            "assault_carrier",
            100,
            460,
            8_000,
            0,
        );
        spawn_3d_multideck_ship(
            &mut w,
            emp1,
            "flt_sab_def",
            &sys,
            "ship_sab_target",
            "电网目标战舰",
            BlockChassisTier::Capital,
            "dreadnought",
            60,
            460,
            1_200,
            0,
        );

        let graph = resolve_ship_boarding_graph(&w, "ship_sab_target").unwrap();
        let energy_cells = BoardingGraph::mask_to_cells(graph.energy_pool_mask);
        assert!(!energy_cells.is_empty(), "3D Capital dreadnought must have EnergyPool");
        let ep_cell = energy_cells[0];

        // Before sabotage: AutoSentryTurret on EnergyPool/Citadel is Active!
        let rt_before = &w.assets.ship_deck_states["ship_sab_target"];
        assert_ne!(rt_before.weapon_gear, PowerHeatGear::Offline0);
        let def_before = effective_defense(
            &graph,
            Some(rt_before),
            &crate::v2::ship::boarding_graph::ShipInternalDefenseState::default(),
            ep_cell,
            0,
            0,
        );
        assert!(
            def_before.badges.iter().any(|b| {
                b.kind == crate::v2::ship::boarding_graph::InternalDefenseKind::AutoSentryTurret
                    && b.state == crate::v2::ship::boarding_graph::DefenseOperationalState::Active
            }),
            "AutoSentryTurret must start Active before EnergyPool sabotage"
        );

        // Give attacker intel on EnergyPool and launch with SabotageSpecial(EnergyPool)!
        ship_intel::record_combat_cell_discovery(&mut w, emp0, "ship_sab_target", graph.energy_pool_mask);
        launch_boarding_assault_with_plan(
            &mut w,
            emp0,
            "flt_sab_att",
            "ship_sab_target",
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::EnergyPool,
            },
            true,
        )
        .unwrap();

        // Position strike team on EnergyPool (uncontested) with seized path back to an exposed entry cell to test clean rig -> power-off -> extract!
        let exit_cell = *w.assets.active_boardings["ship_sab_target"]
            .entry_breach_cells
            .iter()
            .next()
            .unwrap();
        {
            let camp = w.assets.active_boardings.get_mut("ship_sab_target").unwrap();
            let strike: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            camp.attacker_by_cell.insert(ep_cell, strike);
            camp.seized_cells.insert(ep_cell);
            camp.seized_cells.insert(exit_cell);
            camp.defender_by_cell.clear();
        }

        let mut entered_extracting = false;
        let mut extracted_done = false;
        for _ in 0..15 {
            w.clock.day += 1;
            let notes = step_boarding_combat_day(&mut w).unwrap();
            verify_all_ship_cohorts_conserved(&w).unwrap();
            if let Some(c) = w.assets.active_boardings.get("ship_sab_target") {
                if c.phase == BoardingPhase::Extracting {
                    entered_extracting = true;
                }
            } else {
                extracted_done = true;
                assert!(
                    notes.iter().any(|n| n.contains("破袭撤离完成")),
                    "expected clean sabotage extraction note: {notes:?}"
                );
                break;
            }
        }
        assert!(entered_extracting, "SabotageSpecial must transition into Extracting phase");
        assert!(extracted_done, "Sabotage team must extract cleanly back to friendly ship");

        // Verify EnergyPool sabotage dropped weapon_gear to Offline0 & powered off AutoSentryTurrets!
        let rt_after = &w.assets.ship_deck_states["ship_sab_target"];
        assert_eq!(rt_after.weapon_gear, PowerHeatGear::Offline0);
        assert!(!rt_after.shield_online);
        let def_after = effective_defense(
            &graph,
            Some(rt_after),
            &crate::v2::ship::boarding_graph::ShipInternalDefenseState::default(),
            ep_cell,
            0,
            0,
        );
        assert!(
            def_after.badges.iter().any(|b| {
                b.kind == crate::v2::ship::boarding_graph::InternalDefenseKind::AutoSentryTurret
                    && b.state == crate::v2::ship::boarding_graph::DefenseOperationalState::Unpowered
            }),
            "AutoSentryTurret MUST immediately go Unpowered when EnergyPool is sabotaged!"
        );
        // Ship remains defender-owned (NOT captured) and 0 cohort drift!
        assert_eq!(
            w.assets.ships["ship_sab_target"].owner,
            OwnerId::Polity(emp1.to_string())
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn phase2_vtruth_unrevealed_cell_swap_invariance_on_attacker_view() {
        let mut w_a = make_boarding_test_world();
        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let sys = w_a.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w_a, emp0, emp1);

        spawn_3d_multideck_ship(
            &mut w_a,
            emp0,
            "flt_fog_att",
            &sys,
            "ship_fog_att",
            "侦察突击舰",
            BlockChassisTier::Capital,
            "assault_carrier",
            100,
            460,
            4_000,
            0,
        );
        spawn_3d_multideck_ship(
            &mut w_a,
            emp1,
            "flt_fog_def",
            &sys,
            "ship_fog_target",
            "隐秘多甲板主力舰",
            BlockChassisTier::Titan,
            "dreadnought",
            65,
            1_400,
            6_000,
            0,
        );
        launch_marine_boarding_assault(&mut w_a, emp0, "flt_fog_att", "ship_fog_target", true)
            .unwrap();

        let view_att_a =
            project_ship_boarding_campaign_for_viewer(&w_a, "ship_fog_target", Some(emp0))
                .unwrap();
        let fog_cells: Vec<u8> = view_att_a
            .cells
            .iter()
            .filter(|c| c.fog_state == "fog_unknown")
            .map(|c| c.cell_id)
            .collect();
        assert!(
            fog_cells.len() >= 10,
            "Titan must have many unrevealed fog_unknown cells initially, got {}",
            fog_cells.len()
        );

        // Clone World A -> World B and mutate ALL `fog_unknown` cells (compartments, defenses, AND defender troops!)
        let mut w_b = w_a.clone();
        let fog_set: BTreeSet<u8> = fog_cells.iter().copied().collect();
        if let Some(rt_b) = w_b.assets.ship_deck_states.get_mut("ship_fog_target") {
            for blk in &mut rt_b.layout.blocks {
                if fog_set.contains(&blk.anchor_cell) && blk.span_rows == 1 && blk.span_cols == 1 {
                    blk.compartment = FixedCompartment::SpaceBay {
                        shell: SpaceBayShell::HoneycombCellDeck,
                        fitout: Some(FitOutKind::FieldHospitalBioLab),
                        spin_grav_ring: false,
                    };
                }
            }
        }
        {
            let def_st_b = w_b
                .assets
                .ship_internal_defenses
                .entry("ship_fog_target".into())
                .or_default();
            for &fc in &fog_cells {
                def_st_b.turret_hp_bp.insert(fc, 0);
                def_st_b.heavy_cannon_hp_bp.insert(fc, 1_500);
            }
        }
        if let Some(camp_b) = w_b.assets.active_boardings.get_mut("ship_fog_target") {
            for &fc in &fog_cells {
                camp_b.defender_by_cell.insert(
                    fc,
                    vec![OwnedGroundSlice {
                        owner_polity: emp1.to_string(),
                        origin_planet: "pl_secret".to_string(),
                        unit_kind: GroundUnitKind::GenePaladin,
                        custom_unit_id: None,
                        heads: 9_999,
                        is_non_human: true,
                        carrying_sample: false,
                    }],
                );
            }
        }

        let view_att_b =
            project_ship_boarding_campaign_for_viewer(&w_b, "ship_fog_target", Some(emp0))
                .unwrap();
        let json_a = serde_json::to_string(&view_att_a).unwrap();
        let json_b = serde_json::to_string(&view_att_b).unwrap();
        assert_eq!(
            view_att_a, view_att_b,
            "vtruth violated: mutating fog_unknown cells changed attacker ViewBoardingCampaign!"
        );
        assert_eq!(json_a, json_b, "vtruth violated: attacker JSON differed after fog_unknown mutation!");

        // Meanwhile, Defender's own view sees 100% revealed cells and DOES see the mutations!
        let view_def_a =
            project_ship_boarding_campaign_for_viewer(&w_a, "ship_fog_target", Some(emp1))
                .unwrap();
        let view_def_b =
            project_ship_boarding_campaign_for_viewer(&w_b, "ship_fog_target", Some(emp1))
                .unwrap();
        assert_eq!(view_def_a.intel_coverage_pct, 100);
        assert_ne!(view_def_a, view_def_b);
    }

    #[test]
    fn phase2_wild_faction_captures_human_ship_with_zero_origin_cohort_drift() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w.polities[emp0].capital_system_id.clone();

        // Spawn Wild Factions and position an Ironfang warband fleet in `sys` at war with `emp0`
        let _ = crate::v2::wild_factions::spawn_wild_factions_now(&mut w).unwrap();
        let wild_pid = crate::v2::wild_factions::WILD_IRONFANG_ID;
        declare_mutual_war(&mut w, wild_pid, emp0);

        let wild_fid = w.polities[wild_pid]
            .fleets
            .keys()
            .next()
            .cloned()
            .expect("Ironfang must have a fleet");
        if let Some(wf) = w.polities.get_mut(wild_pid).and_then(|p| p.fleets.get_mut(&wild_fid)) {
            wf.system_id = sys.clone();
            wf.travel_days_left = 0;
            for sid in wf.ship_ids.clone() {
                if let Some(sh) = w.assets.ships.get_mut(&sid) {
                    sh.location = LocationId::System(sys.clone());
                }
            }
        }

        // Move emp0's starter royal fleets out of sys so only our isolated prey hull faces Ironfang!
        let other_sys = w.polities["empire_1"].capital_system_id.clone();
        if let Some(p0) = w.polities.get_mut(emp0) {
            for flt in p0.fleets.values_mut() {
                flt.system_id = other_sys.clone();
                for sid in &flt.ship_ids {
                    if let Some(sh) = w.assets.ships.get_mut(sid) {
                        sh.location = LocationId::System(other_sys.clone());
                    }
                }
            }
        }

        // Spawn a crippled human Capital ship with Crew + Marines + Civilians
        let emp0_cap_pl = w.polities[emp0].capital_planet_id.clone();
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_human_prey",
            &sys,
            "ship_human_prey",
            "孤立帝国战舰",
            build_open_megabay_capital_layout(),
            50,
            500,
            1_000,
            20_000,
        );
        let pop_before = w.polities[emp0].pop_pools[&emp0_cap_pl].total_persons();
        verify_all_ship_cohorts_conserved(&w).unwrap();

        let alert = launch_wild_boarding_assault(
            &mut w,
            wild_pid,
            &wild_fid,
            "ship_human_prey",
            BoardingMissionPlan::CaptureHull,
        )
        .unwrap();
        assert!(alert.contains("【跳帮警报】"));
        verify_all_ship_cohorts_conserved(&w).unwrap();

        let mut captured = false;
        for _ in 0..25 {
            w.clock.day += 1;
            let notes = step_boarding_combat_day(&mut w).unwrap();
            verify_all_ship_cohorts_conserved(&w).unwrap();
            w.ledger.verify_invariants().unwrap();
            if notes.iter().any(|n| n.contains("【跳帮夺舰") && n.contains("孤立帝国战舰")) {
                captured = true;
                break;
            }
        }
        assert!(captured, "Ironfang wild boarders must capture the outnumbered human hull");
        assert_eq!(
            w.assets.ships["ship_human_prey"].owner,
            OwnerId::Polity(wild_pid.to_string())
        );
        assert_eq!(w.assets.ships["ship_human_prey"].crew_assigned, 0);
        assert!(
            w.assets.ship_cohorts.get("ship_human_prey").is_none_or(|v| v.is_empty()),
            "Wild-captured hull must NEVER retain parked human OriginCohorts!"
        );
        let pop_after = w.polities[emp0].pop_pools[&emp0_cap_pl].total_persons();
        assert!(
            pop_after < pop_before && pop_after > pop_before - 10_000,
            "~85% evacuated humans must safely return to origin_planet pool while ~15% evacuation + combat casualties are deducted cleanly"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn phase2_codex_m2_alliance_auth_scuttle_disarm_and_gunfire_stall() {
        let spec = GalaxySpec {
            map_seed: "phase2_m2_3civ_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p2_m2".into(),
            &spec,
            "星穹皇室".into(),
            "天工重船".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        reconcile_or_migrate_ship_cohorts(&mut w);

        let emp0 = "empire_0";
        let emp1 = "empire_1";
        let emp2 = "empire_2";
        let sys = w.polities[emp0].capital_system_id.clone();
        declare_mutual_war(&mut w, emp0, emp1);

        // Give emp2 ONLY a TradePact with emp0 (NOT at war with emp1!)
        w.polities
            .get_mut(emp2)
            .unwrap()
            .diplomacy
            .insert(emp0.into(), DiplomaticState::TradePact);
        w.polities
            .get_mut(emp0)
            .unwrap()
            .diplomacy
            .insert(emp2.into(), DiplomaticState::TradePact);

        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_m2_att",
            &sys,
            "ship_m2_att",
            "主攻舰",
            carrier_layout.clone(),
            100,
            460,
            8_000,
            0,
        );
        spawn_custom_capital_ship(
            &mut w,
            emp2,
            "flt_m2_third",
            &sys,
            "ship_m2_third",
            "第三方舰",
            carrier_layout,
            100,
            460,
            4_000,
            0,
        );
        spawn_3d_multideck_ship(
            &mut w,
            emp1,
            "flt_m2_def",
            &sys,
            "ship_m2_target",
            "重甲目标舰",
            BlockChassisTier::Capital,
            "dreadnought",
            95, // > 85% HP intact!
            25_000,
            2_000,
            0,
        );

        // Test gunfire armor-stall qualification (>85% HP, 3 hits across >=2 days -> compromised!)
        assert!(check_target_compromised_for_boarding(&w, "ship_m2_target").is_none());
        w.clock.day = 10;
        record_naval_combat_stall_day(&mut w, "ship_m2_target", 80);
        w.clock.day = 11;
        record_naval_combat_stall_day(&mut w, "ship_m2_target", 50);
        w.clock.day = 12;
        record_naval_combat_stall_day(&mut w, "ship_m2_target", 60);
        assert!(is_gunfire_stalled_for_boarding(&w, "ship_m2_target"));
        assert!(check_target_compromised_for_boarding(&w, "ship_m2_target").is_some());

        launch_marine_boarding_assault(&mut w, emp0, "flt_m2_att", "ship_m2_target", true).unwrap();
        let camp_id = w.assets.active_boardings["ship_m2_target"].campaign_id.clone();

        // 1. TradePact alone (NOT at war with emp1) MUST BE REJECTED!
        assert!(
            dispatch_boarding_wave(
                &mut w,
                emp2,
                &camp_id,
                "ship_m2_target",
                "flt_m2_third",
                None,
                BoardingSide::Attack,
                None,
                500,
                None,
                false,
            )
            .is_err(),
            "TradePact alone must NEVER authorize boarding reinforcement!"
        );

        // 2. Hostile 3rd party (at war with BOTH emp1 and emp0) MUST BE REJECTED!
        declare_mutual_war(&mut w, emp2, emp1);
        declare_mutual_war(&mut w, emp2, emp0);
        assert!(
            dispatch_boarding_wave(
                &mut w,
                emp2,
                &camp_id,
                "ship_m2_target",
                "flt_m2_third",
                None,
                BoardingSide::Attack,
                None,
                500,
                None,
                false,
            )
            .is_err(),
            "Hostile 3rd party must NEVER hijack Campaign A's boarding!"
        );

        // 3. Formal co-belligerent war ally (TradePact with emp0 AND War with emp1) MUST SUCCEED!
        w.polities
            .get_mut(emp2)
            .unwrap()
            .diplomacy
            .insert(emp0.into(), DiplomaticState::TradePact);
        w.polities
            .get_mut(emp0)
            .unwrap()
            .diplomacy
            .insert(emp2.into(), DiplomaticState::TradePact);
        dispatch_boarding_wave(
            &mut w,
            emp2,
            &camp_id,
            "ship_m2_target",
            "flt_m2_third",
            None,
            BoardingSide::Attack,
            None,
            500,
            None,
            false,
        )
        .unwrap();

        // 4. Scuttle 3-day fuse disarmed when attacker seizes all CitadelBridge cells!
        let graph = resolve_ship_boarding_graph(&w, "ship_m2_target").unwrap();
        let citadel_cells = BoardingGraph::mask_to_cells(graph.citadel_mask);
        {
            let camp = w.assets.active_boardings.get_mut("ship_m2_target").unwrap();
            // Seize >=35% non-citadel cells so defender can arm ScuttleCharge while still holding Citadel
            for c in 0..graph.cell_count {
                if !citadel_cells.contains(&c) && camp.seized_cells.len() * 100 < (graph.cell_count as usize) * 40 {
                    camp.seized_cells.insert(c);
                }
            }
        }
        trigger_boarding_emergency(
            &mut w,
            emp1,
            &camp_id,
            "ship_m2_target",
            BoardingEmergencyAction::ScuttleCharge,
            None,
        )
        .unwrap();
        assert_eq!(w.assets.active_boardings["ship_m2_target"].scuttle_fuse_days, Some(3));

        // Attacker genuinely seizes all CitadelBridge cells (moving real assault slices, zero duplication!) -> next tick MUST disarm the scuttle fuse cleanly!
        {
            let camp = w.assets.active_boardings.get_mut("ship_m2_target").unwrap();
            let all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            let bridge_weights: Vec<(u8, i64)> = citadel_cells.iter().map(|&cc| (cc, 10)).collect();
            camp.attacker_by_cell = distribute_slices_across_weighted_cells(all_att, &bridge_weights);
            for &cc in &citadel_cells {
                camp.defender_by_cell.remove(&cc);
                camp.seized_cells.insert(cc);
                camp.cell_progress_bp.insert(cc, 10_000);
            }
        }
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        if let Some(camp_after) = w.assets.active_boardings.get("ship_m2_target") {
            assert_eq!(
                camp_after.scuttle_fuse_days, None,
                "Seizing CitadelBridge must disarm the 3-day ScuttleCharge fuse!"
            );
        }
        assert!(w.assets.ships.contains_key("ship_m2_target"), "Disarmed ship must NOT blow up!");
        conclude_boardings_for_war_pair(&mut w, emp0, emp1);
        assert!(!w.assets.active_boardings.contains_key("ship_m2_target"));
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    fn spawn_alien_test_ship(
        w: &mut WorldV2,
        polity_id: &str,
        fleet_id: &str,
        sys_id: &str,
        ship_id: &str,
        name: &str,
        hull_class: HullClass,
        hp_pct: i64,
    ) {
        let max_hp = match hull_class {
            HullClass::Battleship => 240_000,
            HullClass::Cruiser => 110_000,
            _ => 42_000,
        };
        let tier = match hull_class {
            HullClass::Battleship => BlockChassisTier::Capital,
            HullClass::Cruiser => BlockChassisTier::Medium,
            _ => BlockChassisTier::Small,
        };
        let mut specs = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(tier, "dreadnought"),
        )
        .synthesized_specs;
        specs.hull_class = hull_class;
        specs.max_hp_milli = max_hp;
        specs.firepower_milli = 28_000;
        specs.armor_milli = 14_000;
        specs.delta_v_milli = 2_600;
        specs.crew_min = 100;
        specs.cargo_cap_milli = 10_000;
        let ship = ShipInstance {
            id: ship_id.to_string(),
            name: name.to_string(),
            owner: OwnerId::Polity(polity_id.to_string()),
            blueprint_id: format!("bp_{ship_id}"),
            specs,
            hp_milli: (max_hp * hp_pct) / 100,
            crew_assigned: 400,
            training_bp: 9_000,
            remaining_dv_milli: 2_600,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(sys_id.to_string()),
            fleet_id: Some(fleet_id.to_string()),
            damage_remainder: 0,
            age_months: 6,
            origin: None,
        };
        w.assets.ships.insert(ship_id.to_string(), ship);
        let pol = w.polities.get_mut(polity_id).unwrap();
        pol.fleets
            .entry(fleet_id.to_string())
            .or_insert_with(|| FleetV2 {
                id: fleet_id.to_string(),
                name: format!("Fleet {fleet_id}"),
                owner_polity: polity_id.to_string(),
                owner_house: None,
                system_id: sys_id.to_string(),
                ship_ids: Vec::new(),
                route: Vec::new(),
                travel_days_left: 0,
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_500,
            })
            .ship_ids
            .push(ship_id.to_string());
        if polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            if matches!(hull_class, HullClass::Cruiser | HullClass::Battleship) {
                let tier = if hull_class == HullClass::Battleship {
                    BlockChassisTier::Capital
                } else {
                    BlockChassisTier::Medium
                };
                let seed = crate::v2::ship::alien_hulls::alien_hull_seed(
                    &w.map_seed,
                    ship_id,
                    HullArchitectureStyle::VoidOrganism,
                );
                let rt = crate::v2::ship::alien_hulls::init_alien_ship_deck_runtime(
                    HullArchitectureStyle::VoidOrganism,
                    tier,
                    seed,
                    0,
                    BTreeMap::new(),
                );
                w.assets.ship_deck_states.insert(ship_id.to_string(), rt);
            }
        } else if let Ok(kind) = crate::v2::wild_factions::WildFactionKind::parse_id(polity_id) {
            crate::v2::wild_factions::register_wild_ship_alien_runtime(w, ship_id, kind, hull_class);
        }
    }

    #[test]
    fn alien_void_swarm_policy_blueprint_reject_and_visceral_sample_caps_and_loss() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w.polities[emp0].capital_system_id.clone();

        // Ensure void_swarm polity exists & is at war with emp0
        crate::v2::void_swarm::ensure_void_swarm_polity_and_war_state(&mut w, &sys);
        w.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        declare_mutual_war(&mut w, emp0, crate::v2::void_swarm::VOID_SWARM_POLITY_ID);

        // 1. DesignMultiDeckBlueprint MUST reject `alien.is_some()`
        let mut alien_bp = crate::v2::ship::alien_hulls::compile_alien_deck_layout(
            HullArchitectureStyle::IronfangScrap,
            BlockChassisTier::Medium,
            777,
        );
        let corp0 = w.player_corp_id.clone();
        assert!(
            crate::v2::ship_blocks::design_multi_deck_blueprint(
                &mut w,
                &corp0,
                "非法异星蓝图".into(),
                alien_bp.clone(),
                None,
            )
            .is_err(),
            "Human blueprint designer must strictly reject alien layouts!"
        );
        alien_bp.alien = None;

        // 2. Spawn attacker carrier fleet with ExoHazmatRangers + GenePaladins + VoidBreachers
        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_sw_hunter",
            &sys,
            "ship_sw_hunter",
            "猎虫登陆母舰",
            carrier_layout,
            100,
            460,
            9_000,
            0,
        );
        let home_pl = w.galaxy.planets.keys().next().cloned().unwrap();
        // Also seed a human hull to verify human hull rejects VisceralSample
        spawn_3d_multideck_ship(
            &mut w,
            "empire_1",
            "flt_hum_def",
            &sys,
            "ship_hum_def",
            "人族战列舰",
            BlockChassisTier::Capital,
            "dreadnought",
            45,
            6_000,
            2_000,
            0,
        );
        declare_mutual_war(&mut w, emp0, "empire_1");
        assert!(
            boarding_policy(
                &w,
                emp0,
                "ship_hum_def",
                Some(BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::VisceralSample
                })
            )
            .is_err(),
            "Human hull must reject SabotageTarget::VisceralSample!"
        );

        // 3. VoidSwarm Corvette MUST be unboardable; Cruiser & Battleship accept ONLY VisceralSample & DestroyShip!
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_sw_bio",
            &sys,
            "sw_corv_1",
            "噬星撕裂战虫",
            HullClass::Corvette,
            40,
        );
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_sw_bio",
            &sys,
            "sw_cruiser_1",
            "酸蚀巨虫母体",
            HullClass::Cruiser,
            50,
        );
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_sw_bio",
            &sys,
            "sw_bship_1",
            "噬星母巢巨兽",
            HullClass::Battleship,
            50,
        );

        assert!(
            boarding_policy(&w, emp0, "sw_corv_1", None).is_err(),
            "VoidSwarm Corvette must be strictly unboardable!"
        );
        assert!(
            launch_marine_boarding_assault(&mut w, emp0, "flt_sw_hunter", "sw_corv_1", true)
                .is_err()
        );
        let pol_cr = boarding_policy(&w, emp0, "sw_cruiser_1", None).unwrap();
        assert!(!pol_cr.can_capture_hull);
        assert_eq!(
            pol_cr.allowed_plans,
            vec![
                BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::VisceralSample
                },
                BoardingMissionPlan::DestroyShip
            ]
        );
        assert!(
            boarding_policy(&w, emp0, "sw_cruiser_1", Some(BoardingMissionPlan::CaptureHull))
                .is_err(),
            "VoidSwarm must reject CaptureHull!"
        );

        // Verify ViewBoardingTargetOption filters out Corvette & includes Cruiser/Battleship with default sabotage_sample
        let tgts = project_boarding_target_options(&w, emp0);
        assert!(!tgts.iter().any(|t| t.target_ship_id == "sw_corv_1"));
        let cr_tgt = tgts
            .iter()
            .find(|t| t.target_ship_id == "sw_cruiser_1")
            .expect("Cruiser must appear in boarding_targets");
        assert_eq!(cr_tgt.default_mission_plan, "sabotage_sample");
        assert!(!cr_tgt.can_capture_hull);

        // 4. Launch VisceralSample boarding on Cruiser -> carrier extracts back to friendly ship -> +550 bp!
        launch_marine_boarding_assault(&mut w, emp0, "flt_sw_hunter", "sw_cruiser_1", true).unwrap();
        let g_cr = resolve_ship_boarding_graph(&w, "sw_cruiser_1").unwrap();
        let entry_c = g_cr.boarding_entry_mask.trailing_zeros() as u8;
        {
            let camp = w.assets.active_boardings.get_mut("sw_cruiser_1").unwrap();
            assert_eq!(
                camp.mission_plan,
                BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::VisceralSample
                }
            );
            camp.phase = BoardingPhase::Extracting;
            camp.breach_openness_bp.insert(entry_c, 8_000);
            camp.entry_breach_cells.insert(entry_c);
            camp.defender_by_cell.clear();
            let mut all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            if let Some(first) = all_att.first_mut() {
                first.carrying_sample = true;
            }
            camp.attacker_by_cell.insert(entry_c, all_att);
            camp.seized_cells.insert(entry_c);
        }
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        assert!(!w.assets.active_boardings.contains_key("sw_cruiser_1"));
        assert!(
            w.assets.ship_deck_states["sw_cruiser_1"]
                .alien_runtime
                .as_ref()
                .unwrap()
                .sample_extracted,
            "Successful ship-return extraction must mark sample_extracted = true!"
        );
        assert_eq!(w.governance.void_swarm.bio_excision_samples_extracted, 1);
        assert_eq!(w.governance.void_swarm.galaxy_bio_excision_bonus_bp, 550);
        assert_eq!(
            w.governance
                .combat_intel
                .get(&(
                    emp0.to_string(),
                    crate::v2::void_swarm::VOID_SWARM_POLITY_ID.to_string()
                ))
                .map(|d| d.bio_excision_bonus_bp)
                .unwrap_or(0),
            550
        );

        // 5. Anti-replay: second extraction on SAME Cruiser grants ZERO extra bonus!
        launch_boarding_assault_with_plan(
            &mut w,
            emp0,
            "flt_sw_hunter",
            "sw_cruiser_1",
            BoardingMissionPlan::SabotageSpecial {
                target: SabotageTarget::VisceralSample,
            },
            true,
        )
        .unwrap();
        {
            let camp = w.assets.active_boardings.get_mut("sw_cruiser_1").unwrap();
            camp.phase = BoardingPhase::Extracting;
            camp.breach_openness_bp.insert(entry_c, 8_000);
            camp.entry_breach_cells.insert(entry_c);
            camp.defender_by_cell.clear();
            let mut all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            if let Some(first) = all_att.first_mut() {
                first.carrying_sample = true;
            }
            camp.attacker_by_cell.insert(entry_c, all_att);
            camp.seized_cells.insert(entry_c);
        }
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        assert_eq!(
            w.governance.void_swarm.bio_excision_samples_extracted, 1,
            "Same Swarm hull must NEVER grant double sample bonus!"
        );
        assert_eq!(w.governance.void_swarm.galaxy_bio_excision_bonus_bp, 550);

        // 6. Planet-fallback denial: if carrier ship is absent when extracting from Battleship, NO sample bonus!
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_sw_bio",
            &sys,
            "sw_bship_fb",
            "噬星母巢巨兽·兜底测",
            HullClass::Battleship,
            50,
        );
        launch_marine_boarding_assault(&mut w, emp0, "flt_sw_hunter", "sw_bship_fb", true).unwrap();
        let g_bs = resolve_ship_boarding_graph(&w, "sw_bship_fb").unwrap();
        let bs_entry = g_bs.boarding_entry_mask.trailing_zeros() as u8;
        // Move ALL `emp0` ships out of `sys` so extracting/repatriating squad MUST fall back to planet (NO ship pickup)!
        let other_sys = w
            .galaxy
            .systems
            .keys()
            .find(|k| *k != &sys)
            .cloned()
            .unwrap();
        for flt in w.polities.get_mut(emp0).unwrap().fleets.values_mut() {
            if flt.system_id == sys {
                flt.system_id = other_sys.clone();
            }
        }
        for sh in w.assets.ships.values_mut() {
            if sh.owner == OwnerId::Polity(emp0.to_string()) {
                sh.location = LocationId::System(other_sys.clone());
            }
        }
        {
            let camp = w.assets.active_boardings.get_mut("sw_bship_fb").unwrap();
            camp.phase = BoardingPhase::Extracting;
            camp.breach_openness_bp.insert(bs_entry, 8_000);
            camp.entry_breach_cells.insert(bs_entry);
            camp.defender_by_cell.clear();
            let mut all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            if let Some(first) = all_att.first_mut() {
                first.carrying_sample = true;
            }
            camp.attacker_by_cell.insert(bs_entry, all_att);
            camp.seized_cells.insert(bs_entry);
        }
        // Directly verify both no-pickup step AND forced repatriation to planet deny sample reward!
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        conclude_boardings_for_war_pair(&mut w, emp0, crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
        assert_eq!(
            w.governance.void_swarm.bio_excision_samples_extracted, 1,
            "Planet fallback extraction must NOT award bio-excision bonus!"
        );
        assert!(
            !w.assets.ship_deck_states["sw_bship_fb"]
                .alien_runtime
                .as_ref()
                .unwrap()
                .sample_extracted
        );
        let _ = home_pl;
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn alien_void_swarm_breach_heal_cutout_immune_cap_and_persisted_neural_kill() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w.polities[emp0].capital_system_id.clone();
        crate::v2::void_swarm::ensure_void_swarm_polity_and_war_state(&mut w, &sys);
        declare_mutual_war(&mut w, emp0, crate::v2::void_swarm::VOID_SWARM_POLITY_ID);

        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_nk",
            &sys,
            "ship_nk_att",
            "深核斩首母舰",
            carrier_layout,
            100,
            460,
            8_000,
            0,
        );
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_sw_nk",
            &sys,
            "sw_nk_cruiser",
            "酸蚀巨虫母体",
            HullClass::Cruiser,
            50,
        );

        launch_marine_boarding_assault(&mut w, emp0, "flt_nk", "sw_nk_cruiser", true).unwrap();
        let g = resolve_ship_boarding_graph(&w, "sw_nk_cruiser").unwrap();
        let entry_c = g.boarding_entry_mask.trailing_zeros() as u8;

        // 1. Progressive breach healing to 0 -> Extracting squad on SwarmChitinWall cuts open 4_500 with 15% toll!
        {
            let camp = w.assets.active_boardings.get_mut("sw_nk_cruiser").unwrap();
            camp.phase = BoardingPhase::Extracting;
            camp.breach_openness_bp.clear();
            camp.breach_openness_bp.insert(entry_c, 0);
            camp.defender_by_cell.clear();
            let all_att: Vec<OwnedGroundSlice> =
                camp.attacker_by_cell.values().flatten().cloned().collect();
            camp.attacker_by_cell.clear();
            camp.attacker_by_cell.insert(entry_c, all_att);
            camp.seized_cells.insert(entry_c);
        }
        // Drain immune reserve to 0 to test finite cap too
        w.assets
            .ship_deck_states
            .get_mut("sw_nk_cruiser")
            .unwrap()
            .alien_runtime
            .as_mut()
            .unwrap()
            .internal_reserve_heads = 0;

        let cas_before = w.assets.active_boardings["sw_nk_cruiser"].attacker_casualties_total;
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        let camp_after_cut = w.assets.active_boardings.get("sw_nk_cruiser").unwrap();
        assert!(
            camp_after_cut.breach_openness_bp.get(&entry_c).copied().unwrap_or(0) >= 3_500,
            "Emergency chitin cut-out must reopen exit breach!"
        );
        assert!(
            camp_after_cut.attacker_casualties_total > cas_before,
            "Emergency cut-out must impose 15% casualty toll!"
        );
        assert_eq!(
            camp_total_defender_interior_heads(camp_after_cut),
            0,
            "Zero internal_reserve_heads must spawn ZERO new immune organisms!"
        );

        // 2. Persisted `pending_demo_detonation_day` explodes on schedule even AFTER attackers extract!
        let fire_day = w.clock.day + 2;
        {
            let ar = w
                .assets
                .ship_deck_states
                .get_mut("sw_nk_cruiser")
                .unwrap()
                .alien_runtime
                .as_mut()
                .unwrap();
            ar.pending_demo_detonation_day = Some(fire_day);
            ar.pending_demo_owner = Some(emp0.to_string());
        }
        // Let squad finish extracting cleanly before fire_day
        w.clock.day += 1;
        let _ = step_boarding_combat_day(&mut w).unwrap();
        assert!(
            !w.assets.active_boardings.contains_key("sw_nk_cruiser"),
            "Squad should have extracted cleanly before detonation day"
        );
        assert!(
            w.assets.ships.contains_key("sw_nk_cruiser"),
            "Swarm hull must still be alive before fire_day"
        );
        // Step to fire_day -> persisted NeuralKill charge MUST detonate & kill the Swarm hull!
        w.clock.day = fire_day;
        let notes = step_boarding_combat_day(&mut w).unwrap();
        assert!(
            !w.assets.ships.contains_key("sw_nk_cruiser"),
            "Persisted NeuralKill charge must destroy the Swarm hull on fire_day even after campaign ended!"
        );
        assert!(notes.iter().any(|n| n.contains("引爆") || n.contains("斩首") || n.contains("毁舰")));
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn alien_ironfang_no_class_intel_barricade_breach_and_starweave_soul_conservation() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w.polities[emp0].capital_system_id.clone();

        // Awaken wild factions so ironfang_holds & starweave_court exist cleanly
        crate::v2::wild_factions::spawn_wild_factions_now(&mut w).unwrap();
        declare_mutual_war(&mut w, emp0, "ironfang_holds");
        declare_mutual_war(&mut w, emp0, "starweave_court");

        // 1. Ironfang: class_intel disabled on BOTH read AND write (infiltrating Hulk A reveals 0 cells on Hulk B!)
        spawn_alien_test_ship(
            &mut w,
            "ironfang_holds",
            "flt_iron_test",
            &sys,
            "iron_hulk_a",
            "铁牙拼焊巨舰A",
            HullClass::Battleship,
            50,
        );
        spawn_alien_test_ship(
            &mut w,
            "ironfang_holds",
            "flt_iron_test",
            &sys,
            "iron_hulk_b",
            "铁牙拼焊巨舰B",
            HullClass::Battleship,
            50,
        );
        let bp_shared = w.assets.ships["iron_hulk_a"].blueprint_id.clone();
        w.assets.ships.get_mut("iron_hulk_b").unwrap().blueprint_id = bp_shared;

        let g_b = resolve_ship_boarding_graph(&w, "iron_hulk_b").unwrap();
        crate::v2::ship_intel::record_combat_cell_discovery(&mut w, emp0, "iron_hulk_a", 0xFFFF);
        let (known_b, stale_b) =
            crate::v2::ship_intel::visible_structure_masks(&w, emp0, "iron_hulk_b", &g_b);
        assert_eq!(known_b, 0, "Ironfang class_intel must NEVER leak across hulls!");
        assert_eq!(stale_b, 0);

        // 2. Starweave single-source soul conservation across spawn -> casualty -> destruction!
        let total_souls = |world: &WorldV2| -> i64 {
            let f = &world.governance.wild_factions.factions["starweave_court"];
            f.ecological_stock + f.starweave_souls_committed + f.starweave_souls_lost
        };
        crate::v2::wild_factions::reconcile_starweave_souls(&mut w);
        let baseline_souls = total_souls(&w);
        assert_eq!(baseline_souls, 18_000, "Starweave soul bank must start at exactly 18,000!");

        // Commit 1_100 souls into a fresh Cruiser
        {
            let f = w
                .governance
                .wild_factions
                .factions
                .get_mut("starweave_court")
                .unwrap();
            f.ecological_stock -= 1_100;
            f.starweave_souls_committed += 1_100;
        }
        spawn_alien_test_ship(
            &mut w,
            "starweave_court",
            "flt_sw_soul",
            &sys,
            "sw_soul_cruiser",
            "织星魂舟",
            HullClass::Cruiser,
            50,
        );
        crate::v2::wild_factions::reconcile_starweave_souls(&mut w);
        assert_eq!(total_souls(&w), 18_000, "Conservation after spawn!");

        // Simulate 300 soul casualties during boarding (deducts quota; reconcile moves 300 committed -> lost!)
        {
            let ar = w
                .assets
                .ship_deck_states
                .get_mut("sw_soul_cruiser")
                .unwrap()
                .alien_runtime
                .as_mut()
                .unwrap();
            ar.starweave_soul_quota -= 300;
        }
        crate::v2::wild_factions::reconcile_starweave_souls(&mut w);
        assert_eq!(total_souls(&w), 18_000, "Conservation after boarding soul casualties!");

        // Destroy ship via `finalize_ship_removal` -> remaining 800 souls transfer to `souls_lost_permanently`!
        crate::v2::force_transfer::finalize_ship_removal(
            &mut w,
            "sw_soul_cruiser",
            "combat_destroyed",
        );
        crate::v2::wild_factions::reconcile_starweave_souls(&mut w);
        assert_eq!(
            total_souls(&w),
            18_000,
            "Starweave soul ledger must remain strictly 18,000 after destruction!"
        );
    }

    #[test]
    fn alien_space_gunfire_equivalence_and_fog_of_war_byte_identical_seat_view() {
        let mut w_alien = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w_alien.polities[emp0].capital_system_id.clone();
        crate::v2::wild_factions::spawn_wild_factions_now(&mut w_alien).unwrap();
        declare_mutual_war(&mut w_alien, emp0, "ironfang_holds");
        declare_mutual_war(&mut w_alien, emp0, "inversewake_covenant");

        // 1. Space gunfire equivalence: attaching AlienLayout MUST NOT alter space gunfire damage!
        spawn_alien_test_ship(
            &mut w_alien,
            "ironfang_holds",
            "flt_eq",
            &sys,
            "ship_eq_alien",
            "异星舰A",
            HullClass::Cruiser,
            100,
        );
        let mut w_plain = w_alien.clone();
        w_plain.assets.ship_deck_states.remove("ship_eq_alien");
        let hp_before = w_alien.assets.ships["ship_eq_alien"].hp_milli;
        let out_a = crate::v2::regional_combat::apply_round_regional_combat_damage(
            &mut w_alien,
            "ship_eq_alien",
            18_000_000,
            crate::v2::regional_combat::TargetRegionDoctrine::Balanced,
            40,
            2,
            1,
            &sys,
        );
        let out_p = crate::v2::regional_combat::apply_round_regional_combat_damage(
            &mut w_plain,
            "ship_eq_alien",
            18_000_000,
            crate::v2::regional_combat::TargetRegionDoctrine::Balanced,
            40,
            2,
            1,
            &sys,
        );
        assert_eq!(
            out_a.effective_next_hp_milli,
            out_p.effective_next_hp_milli,
            "AlienLayout must NEVER change space-battle gunfire damage!"
        );
        assert!(out_a.effective_next_hp_milli <= hp_before);

        // 2. InversewakeRift can_capture_hull == false
        spawn_alien_test_ship(
            &mut w_alien,
            "inversewake_covenant",
            "flt_inv",
            &sys,
            "ship_inv_cap",
            "裂隙古舰",
            HullClass::Battleship,
            50,
        );
        let pol_inv = boarding_policy(&w_alien, emp0, "ship_inv_cap", None).unwrap();
        assert!(!pol_inv.can_capture_hull);
        assert!(boarding_policy(&w_alien, emp0, "ship_inv_cap", Some(BoardingMissionPlan::CaptureHull)).is_err());

        // 3. TWO-WORLD BYTE-IDENTICAL FOG-OF-WAR TEST on Ironfang Capital ship (Codex B8!)
        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w_alien,
            emp0,
            "flt_fog_att",
            &sys,
            "ship_fog_att",
            "侦察破舱母舰",
            carrier_layout,
            100,
            460,
            6_000,
            0,
        );
        spawn_alien_test_ship(
            &mut w_alien,
            "ironfang_holds",
            "flt_fog_iron",
            &sys,
            "ship_fog_iron",
            "迷雾铁牙巨舰",
            HullClass::Battleship,
            50,
        );
        launch_marine_boarding_assault(&mut w_alien, emp0, "flt_fog_att", "ship_fog_iron", true).unwrap();

        let mut w_alt = w_alien.clone();
        // Mutate a strictly FOG-UNKNOWN cell in `w_alt` (different AlienCellKind + different defenders)
        let view_a = project_ship_boarding_campaign_for_viewer(&w_alien, "ship_fog_iron", Some(emp0)).unwrap();
        let fog_cell = view_a
            .cells
            .iter()
            .find(|c| c.fog_state == "fog_unknown")
            .expect("Capital Ironfang hull must have fog_unknown cells at assault start!");
        let hidden_cid = fog_cell.cell_id;
        assert!(fog_cell.art_asset.is_none(), "FogUnknown cell must NEVER expose art_asset URL!");
        assert!(fog_cell.alien_kind.is_none(), "FogUnknown cell must NEVER expose alien_kind!");
        assert!(fog_cell.hazard_label_zh.is_none(), "FogUnknown cell must NEVER expose hazard!");

        // Change hidden cell kind & defender heads in `w_alt`
        {
            let alien_alt = w_alt
                .assets
                .ship_deck_states
                .get_mut("ship_fog_iron")
                .unwrap()
                .layout
                .alien
                .as_mut()
                .unwrap();
            alien_alt.cells[hidden_cid as usize] = if alien_alt.cells[hidden_cid as usize]
                == crate::v2::ship::layout::AlienCellKind::IronfangSlagBoiler
            {
                crate::v2::ship::layout::AlienCellKind::IronfangFungalBilge
            } else {
                crate::v2::ship::layout::AlienCellKind::IronfangSlagBoiler
            };
            let camp_alt = w_alt.assets.active_boardings.get_mut("ship_fog_iron").unwrap();
            camp_alt.defender_by_cell.insert(
                hidden_cid,
                vec![OwnedGroundSlice {
                    owner_polity: "ironfang_holds".to_string(),
                    origin_planet: "ironfang_holds".to_string(),
                    unit_kind: GroundUnitKind::IronfangJuggernaut,
                    custom_unit_id: None,
                    heads: 9_999,
                    is_non_human: true,
                    carrying_sample: false,
                }],
            );
        }
        let view_b = project_ship_boarding_campaign_for_viewer(&w_alt, "ship_fog_iron", Some(emp0)).unwrap();
        assert_eq!(
            serde_json::to_string(&view_a).unwrap(),
            serde_json::to_string(&view_b).unwrap(),
            "Attacker ViewBoardingCampaign MUST be byte-identical regardless of hidden fog_unknown compartments & defenders!"
        );

        // Also test full SeatView + diff_seat_views byte-identity!
        let seat = Seat::Lord {
            polity_id: emp0.to_string(),
        };
        let sv_a = crate::v2::projection::project_seat_view(&w_alien, &seat);
        let sv_b = crate::v2::projection::project_seat_view(&w_alt, &seat);
        assert_eq!(
            serde_json::to_string(&sv_a.military.active_boardings).unwrap(),
            serde_json::to_string(&sv_b.military.active_boardings).unwrap(),
            "SeatView active_boardings must be 100% fog-leak-free!"
        );
        let diff_ops = crate::v2::projection::diff_seat_views(&sv_a, &sv_b);
        assert!(
            !diff_ops.iter().any(|op| format!("{op:?}").contains("active_boardings")),
            "diff_seat_views must emit ZERO diff ops on hidden alien cells!"
        );
    }

    #[test]
    fn alien_boarding_non_empty_json_roundtrip_and_idempotent_migration() {
        let mut w = make_boarding_test_world();
        let emp0 = "empire_0";
        let sys = w.polities[emp0].capital_system_id.clone();
        crate::v2::void_swarm::ensure_void_swarm_polity_and_war_state(&mut w, &sys);
        declare_mutual_war(&mut w, emp0, crate::v2::void_swarm::VOID_SWARM_POLITY_ID);

        let carrier_layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        spawn_custom_capital_ship(
            &mut w,
            emp0,
            "flt_rt_att",
            &sys,
            "ship_rt_att",
            "往返母舰",
            carrier_layout,
            100,
            460,
            4_000,
            0,
        );
        spawn_alien_test_ship(
            &mut w,
            crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
            "flt_rt_sw",
            &sys,
            "sw_rt_cruiser",
            "往返巨虫",
            HullClass::Cruiser,
            50,
        );
        launch_marine_boarding_assault(&mut w, emp0, "flt_rt_att", "sw_rt_cruiser", true).unwrap();
        {
            let camp = w.assets.active_boardings.get_mut("sw_rt_cruiser").unwrap();
            camp.unit_hazard_rem
                .insert(("pl_0".to_string(), GroundUnitKind::VoidBreacher, true), 4_321);
            camp.blocked_edge_hp_bp.insert((1, 2), 7_500);
            camp.breach_openness_bp.insert(0, 6_400);
            if let Some(first_vec) = camp.attacker_by_cell.values_mut().next() {
                if let Some(sl) = first_vec.first_mut() {
                    sl.carrying_sample = true;
                }
            }
        }
        w.assets
            .ship_deck_states
            .get_mut("sw_rt_cruiser")
            .unwrap()
            .alien_runtime
            .as_mut()
            .unwrap()
            .pending_demo_detonation_day = Some(999);

        let json = serde_json::to_string(&w).expect("serialize full WorldV2 with non-empty alien maps");
        let mut decoded: WorldV2 = serde_json::from_str(&json).expect("deserialize WorldV2");
        assert_eq!(
            decoded.assets.active_boardings["sw_rt_cruiser"].unit_hazard_rem,
            w.assets.active_boardings["sw_rt_cruiser"].unit_hazard_rem
        );
        assert_eq!(
            decoded.assets.active_boardings["sw_rt_cruiser"].blocked_edge_hp_bp,
            w.assets.active_boardings["sw_rt_cruiser"].blocked_edge_hp_bp
        );

        // Migration MUST be idempotent and MUST NOT overwrite an existing ship_deck_states or active legacy boarding!
        let snap_before = decoded.assets.ship_deck_states["sw_rt_cruiser"].clone();
        decoded.bind_runtime(w.data_arc(), w.runtime_luts.clone().unwrap());
        crate::v2::wild_factions::ensure_alien_ship_deck_states_migrated(&mut decoded);
        assert_eq!(decoded.assets.ship_deck_states["sw_rt_cruiser"], snap_before);
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn boarding_lua_hot_reload_drives_assault_plan_and_prisoner_ransom() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_boarding_test_world();
        let base_plan = eval_boarding_assault_plan_via_lua(
            &w,
            &serde_json::json!({
                "is_void_swarm": false,
                "target_cmd_size": 4,
                "target_accel_milli": 2_000,
                "enemy_fp_ratio_bp": 11_000,
                "attacker_is_wild": false,
                "already_sabotaged": false,
                "can_capture_hull": true,
            }),
        );
        assert_eq!(base_plan, BoardingMissionPlan::CaptureHull);
        assert_eq!(
            compute_suggested_ransom_price_for_world(&w, 1_000),
            Milli(72_000)
        );

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-boarding-lua-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/combat_formulas/boarding_tactics/capture_min_cmd_size")
            .expect("capture_min_cmd_size pointer must exist") = serde_json::json!(8);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/boarding_and_ground/prisoners_and_reverse_engineering/ransom_base_milli",
            )
            .expect("ransom_base_milli pointer must exist") = serde_json::json!(150_000);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let mod_plan = eval_boarding_assault_plan_via_lua(
            &w,
            &serde_json::json!({
                "is_void_swarm": false,
                "target_cmd_size": 4,
                "target_accel_milli": 2_000,
                "enemy_fp_ratio_bp": 11_000,
                "attacker_is_wild": false,
                "already_sabotaged": false,
                "can_capture_hull": true,
            }),
        );
        assert_eq!(
            mod_plan,
            BoardingMissionPlan::DelayPinning,
            "combat_rules.lua::select_boarding_assault_plan must reflect overridden capture_min_cmd_size"
        );
        assert_eq!(
            compute_suggested_ransom_price_for_world(&w, 1_000),
            Milli(162_000),
            "boarding_and_ground.lua::evaluate_prisoner_ransom must reflect overridden ransom_base_milli"
        );
    }
}
