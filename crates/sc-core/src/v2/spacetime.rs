//! Unified First-Principles Interstellar Space-Time, Light-Speed `c`, Space-Fold Propulsion,
//! and Subspace Relay Communication Physics Kernel.
//!
//! Hard Invariants:
//! - 100% pure-integer deterministic arithmetic (`i64` / `u64` / `u128` / `bp`), ZERO floats (`f32`/`f64`).
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`/`HashSet`).
//! - ZERO daily Lua calls (`DailyLuaCalls == 0`): reads `BakedLutBank.baked_rules["spacetime_daily"]`
//!   cached per `(CompiledV2Data, BakedLutBank)` via `DerivedRules<SpaceTimeCfg>`.
//! - Strictly separates **massless Information** (vacuum light `1c`, hyperlane courier boats,
//!   physical subspace relay corridors, and high-gen fold-wave direct links) from **massive Matter**
//!   (warships, freighters, troop transports, survey vessels, colony arks, voyager arks) —
//!   faster comms NEVER teleport alloys, spare parts, or soldiers!

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use crate::v2::patent_ecosystem::TechFrontier;
use crate::v2::policy_host::DerivedRules;
use crate::v2::types::{
    ColonizationStage, DiplomaticState, EmpireWonderKind, ImperialProjectKind, SystemId, WorldV2,
};

/// Exact deterministic integer square root (`floor(sqrt(n))`).
#[inline]
pub fn isqrt_u128(n: u128) -> u128 {
    if n <= 1 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MassTransitClass {
    Courier,
    Survey,
    Warship,
    Freighter,
    TroopTransport,
    VoyagerArk,
    ColonyArk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommChannelKind {
    IntraSystem,
    SubspaceDirect,
    RelayNetwork,
    HyperlaneCourier,
    VacuumLightFallback,
}

impl CommChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IntraSystem => "intra_system",
            Self::SubspaceDirect => "subspace_direct",
            Self::RelayNetwork => "relay_network",
            Self::HyperlaneCourier => "hyperlane_courier",
            Self::VacuumLightFallback => "vacuum_light_fallback",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::IntraSystem => "星系内光速直连",
            Self::SubspaceDirect => "广域亚空间折越波",
            Self::RelayNetwork => "折越中继骨干网",
            Self::HyperlaneCourier => "超空间信使快艇",
            Self::VacuumLightFallback => "真空光速激光（航道受阻）",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpaceTimeCfg {
    pub scale_mly_per_1000_map_units: u64,
    pub days_per_year: u64,
    pub min_interstellar_mly: u64,
    pub intra_system_comm_days: u32,
    pub fold_cruise_milli_c_by_gen: [u64; 6],
    pub fom_speed_anchor_bp: i64,
    pub fom_speed_sensitivity_bp: i64,
    pub fom_speed_min_mult_bp: i64,
    pub fom_speed_max_mult_bp: i64,
    pub in_system_burn_numerator_days_milli: u64,
    pub in_system_burn_min_days: u32,
    pub in_system_burn_max_days: u32,
    pub edge_min_transit_days: u32,
    pub edge_max_transit_days: u32,
    pub mass_mult_bp: [u64; 7],
    pub default_accel_milli: [i64; 7],
    pub vacuum_light_milli_c: u64,
    pub direct_comm_milli_c_by_gen: [u64; 6],
    pub relay_comm_milli_c_by_gen: [u64; 6],
    pub relay_edge_min_days: u32,
    pub relay_hop_handover_days: u32,
    pub astral_beacon_direct_bonus_milli_c: u64,
    pub noosphere_direct_bonus_milli_c: u64,
    pub silicon_relay_mult_bp: u64,
    pub max_comm_delay_days: u32,
    pub shuttle_base_days: u32,
    pub shuttle_min_days: u32,
    pub shuttle_max_days: u32,
    pub shuttle_persons_per_extra_day: i64,
    pub days_per_month: u32,
    pub autocracy_processing_days: u32,
    pub cabinet_processing_days: u32,
    pub assembly_processing_days: u32,
    pub silicon_processing_days: u32,
    pub direct_rule_roundtrip_mult: u32,
    pub direct_rule_lag_max_months: u32,
    pub oversight_delay_ref_days: u32,
    pub freight_cost_per_ly_cr: i64,
}

impl SpaceTimeCfg {
    fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let lut_root = luts.and_then(|l| l.rule_at("/spacetime_daily"));
        let data_root = data.section("/physics/spacetime");
        let get_i64 = |lut_key: &str, data_ptr: &str, fb: i64| -> i64 {
            lut_root
                .and_then(|m| m.get(lut_key))
                .and_then(serde_json::Value::as_i64)
                .or_else(|| {
                    data_root
                        .and_then(|r| r.pointer(data_ptr))
                        .and_then(serde_json::Value::as_i64)
                })
                .unwrap_or(fb)
        };
        let get_gen_arr = |lut_key: &str, data_ptr: &str, fb: [u64; 6]| -> [u64; 6] {
            let mut out = fb;
            let arr = lut_root
                .and_then(|m| m.get(lut_key))
                .and_then(serde_json::Value::as_array)
                .or_else(|| {
                    data_root
                        .and_then(|r| r.pointer(data_ptr))
                        .and_then(serde_json::Value::as_array)
                });
            if let Some(a) = arr {
                for (i, slot) in out.iter_mut().enumerate() {
                    if let Some(v) = a.get(i).and_then(serde_json::Value::as_u64) {
                        *slot = v.max(1);
                    }
                }
            }
            out
        };

        let edge_min = get_i64(
            "edge_min_transit_days",
            "/fold_propulsion/edge_min_transit_days",
            2,
        )
        .max(1) as u32;
        let edge_max = get_i64(
            "edge_max_transit_days",
            "/fold_propulsion/edge_max_transit_days",
            120,
        )
        .max(i64::from(edge_min)) as u32;
        let burn_min = get_i64(
            "in_system_burn_min_days",
            "/fold_propulsion/in_system_burn_min_days",
            1,
        )
        .max(0) as u32;
        let burn_max = get_i64(
            "in_system_burn_max_days",
            "/fold_propulsion/in_system_burn_max_days",
            6,
        )
        .max(i64::from(burn_min)) as u32;

        Self {
            scale_mly_per_1000_map_units: get_i64(
                "scale_mly_per_1000_map_units",
                "/spatial_scale/scale_mly_per_1000_map_units",
                3_333,
            )
            .max(100) as u64,
            days_per_year: get_i64("days_per_year", "/spatial_scale/days_per_year", 360).max(30)
                as u64,
            min_interstellar_mly: get_i64(
                "min_interstellar_mly",
                "/spatial_scale/min_interstellar_mly",
                250,
            )
            .max(10) as u64,
            intra_system_comm_days: get_i64(
                "intra_system_comm_days",
                "/spatial_scale/intra_system_comm_days",
                1,
            )
            .max(1) as u32,
            fold_cruise_milli_c_by_gen: get_gen_arr(
                "fold_cruise_milli_c_by_gen",
                "/fold_propulsion/fold_cruise_milli_c_by_gen",
                [95_000, 145_000, 225_000, 350_000, 540_000, 840_000],
            ),
            fom_speed_anchor_bp: get_i64(
                "fom_speed_anchor_bp",
                "/fold_propulsion/fom_speed_anchor_bp",
                10_000,
            ),
            fom_speed_sensitivity_bp: get_i64(
                "fom_speed_sensitivity_bp",
                "/fold_propulsion/fom_speed_sensitivity_bp",
                8_000,
            ),
            fom_speed_min_mult_bp: get_i64(
                "fom_speed_min_mult_bp",
                "/fold_propulsion/fom_speed_min_mult_bp",
                8_500,
            ),
            fom_speed_max_mult_bp: get_i64(
                "fom_speed_max_mult_bp",
                "/fold_propulsion/fom_speed_max_mult_bp",
                14_500,
            ),
            in_system_burn_numerator_days_milli: get_i64(
                "in_system_burn_numerator_days_milli",
                "/fold_propulsion/in_system_burn_numerator_days_milli",
                9_000,
            )
            .max(0) as u64,
            in_system_burn_min_days: burn_min,
            in_system_burn_max_days: burn_max,
            edge_min_transit_days: edge_min,
            edge_max_transit_days: edge_max,
            mass_mult_bp: [
                get_i64("mass_mult_courier_bp", "/fold_propulsion/mass_class_mult_bp/courier", 6_500).max(2_000) as u64,
                get_i64("mass_mult_survey_bp", "/fold_propulsion/mass_class_mult_bp/survey", 9_000).max(2_000) as u64,
                get_i64("mass_mult_warship_bp", "/fold_propulsion/mass_class_mult_bp/warship", 10_000).max(2_000) as u64,
                get_i64("mass_mult_freighter_bp", "/fold_propulsion/mass_class_mult_bp/freighter", 11_500).max(2_000) as u64,
                get_i64("mass_mult_troop_transport_bp", "/fold_propulsion/mass_class_mult_bp/troop_transport", 12_000).max(2_000) as u64,
                get_i64("mass_mult_voyager_ark_bp", "/fold_propulsion/mass_class_mult_bp/voyager_ark", 14_500).max(2_000) as u64,
                get_i64("mass_mult_colony_ark_bp", "/fold_propulsion/mass_class_mult_bp/colony_ark", 15_500).max(2_000) as u64,
            ],
            default_accel_milli: [
                get_i64("accel_courier_milli", "/fold_propulsion/default_ship_accel_milli/courier", 8_500).max(500),
                get_i64("accel_survey_milli", "/fold_propulsion/default_ship_accel_milli/survey", 4_800).max(500),
                get_i64("accel_warship_milli", "/fold_propulsion/default_ship_accel_milli/warship", 4_000).max(500),
                get_i64("accel_freighter_milli", "/fold_propulsion/default_ship_accel_milli/freighter", 2_600).max(500),
                get_i64("accel_troop_transport_milli", "/fold_propulsion/default_ship_accel_milli/troop_transport", 3_200).max(500),
                get_i64("accel_voyager_ark_milli", "/fold_propulsion/default_ship_accel_milli/voyager_ark", 2_200).max(500),
                get_i64("accel_colony_ark_milli", "/fold_propulsion/default_ship_accel_milli/colony_ark", 1_800).max(500),
            ],
            vacuum_light_milli_c: get_i64(
                "vacuum_light_milli_c",
                "/interstellar_comms/vacuum_light_milli_c",
                1_000,
            )
            .max(1) as u64,
            direct_comm_milli_c_by_gen: get_gen_arr(
                "direct_comm_milli_c_by_gen",
                "/interstellar_comms/direct_comm_milli_c_by_gen",
                [1_000, 1_000, 4_500, 48_000, 220_000, 900_000],
            ),
            relay_comm_milli_c_by_gen: get_gen_arr(
                "relay_comm_milli_c_by_gen",
                "/interstellar_comms/relay_comm_milli_c_by_gen",
                [240_000, 520_000, 1_150_000, 2_500_000, 5_000_000, 9_500_000],
            ),
            relay_edge_min_days: get_i64(
                "relay_edge_min_days",
                "/interstellar_comms/relay_edge_min_days",
                1,
            )
            .max(1) as u32,
            relay_hop_handover_days: get_i64(
                "relay_hop_handover_days",
                "/interstellar_comms/relay_hop_handover_days",
                0,
            )
            .max(0) as u32,
            astral_beacon_direct_bonus_milli_c: get_i64(
                "astral_beacon_direct_bonus_milli_c",
                "/interstellar_comms/astral_beacon_direct_bonus_milli_c",
                180_000,
            )
            .max(0) as u64,
            noosphere_direct_bonus_milli_c: get_i64(
                "noosphere_direct_bonus_milli_c",
                "/interstellar_comms/noosphere_direct_bonus_milli_c",
                420_000,
            )
            .max(0) as u64,
            silicon_relay_mult_bp: get_i64(
                "silicon_relay_mult_bp",
                "/interstellar_comms/silicon_relay_mult_bp",
                13_500,
            )
            .max(10_000) as u64,
            max_comm_delay_days: get_i64(
                "max_comm_delay_days",
                "/interstellar_comms/max_comm_delay_days",
                3_600,
            )
            .max(30) as u32,
            shuttle_base_days: get_i64(
                "shuttle_base_days",
                "/intra_system_logistics/shuttle_base_days",
                2,
            )
            .max(1) as u32,
            shuttle_min_days: get_i64(
                "shuttle_min_days",
                "/intra_system_logistics/shuttle_min_days",
                1,
            )
            .max(1) as u32,
            shuttle_max_days: get_i64(
                "shuttle_max_days",
                "/intra_system_logistics/shuttle_max_days",
                12,
            )
            .max(1) as u32,
            shuttle_persons_per_extra_day: get_i64(
                "shuttle_persons_per_extra_day",
                "/intra_system_logistics/shuttle_persons_per_extra_day",
                25_000,
            )
            .max(1_000),
            days_per_month: get_i64(
                "days_per_month",
                "/governance_latency_physics/days_per_month",
                30,
            )
            .max(1) as u32,
            autocracy_processing_days: get_i64(
                "autocracy_processing_days",
                "/governance_latency_physics/autocracy_processing_days",
                20,
            )
            .max(0) as u32,
            cabinet_processing_days: get_i64(
                "cabinet_processing_days",
                "/governance_latency_physics/cabinet_processing_days",
                8,
            )
            .max(0) as u32,
            assembly_processing_days: get_i64(
                "assembly_processing_days",
                "/governance_latency_physics/assembly_processing_days",
                4,
            )
            .max(0) as u32,
            silicon_processing_days: get_i64(
                "silicon_processing_days",
                "/governance_latency_physics/silicon_processing_days",
                0,
            )
            .max(0) as u32,
            direct_rule_roundtrip_mult: get_i64(
                "direct_rule_roundtrip_mult",
                "/governance_latency_physics/direct_rule_roundtrip_mult",
                2,
            )
            .max(1) as u32,
            direct_rule_lag_max_months: get_i64(
                "direct_rule_lag_max_months",
                "/governance_latency_physics/direct_rule_lag_max_months",
                36,
            )
            .max(1) as u32,
            oversight_delay_ref_days: get_i64(
                "oversight_delay_ref_days",
                "/governance_latency_physics/oversight_delay_ref_days",
                15,
            )
            .max(1) as u32,
            freight_cost_per_ly_cr: get_i64(
                "freight_cost_per_ly_cr",
                "/governance_latency_physics/freight_cost_per_ly_cr",
                18,
            )
            .max(1),
        }
    }

    #[inline]
    pub fn from_world(w: &WorldV2) -> Self {
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<SpaceTimeCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }

    #[inline]
    fn class_idx(c: MassTransitClass) -> usize {
        match c {
            MassTransitClass::Courier => 0,
            MassTransitClass::Survey => 1,
            MassTransitClass::Warship => 2,
            MassTransitClass::Freighter => 3,
            MassTransitClass::TroopTransport => 4,
            MassTransitClass::VoyagerArk => 5,
            MassTransitClass::ColonyArk => 6,
        }
    }
}

/// Live Space-Fold & Subspace Comms capability derived strictly from a polity's actual
/// basic-science research (`SpaceFoldAndComms`), Astral Beacon, Noosphere, and Silicon Grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolitySpaceTimeTech {
    pub fold_gen: u8,
    pub fold_fom_bp: i64,
    /// Ship space-fold cruise speed along hyperlanes in milli-c (`100_000` = `100.0 c`).
    pub fold_cruise_milli_c: u64,
    /// Straight-line vacuum EM / subspace wave velocity in milli-c (`1_000` = strict `1.0 c`).
    pub direct_comm_milli_c: u64,
    /// Fold-wave velocity across physically built Subspace Relay edges in milli-c.
    pub relay_comm_milli_c: u64,
    pub has_astral_beacon: bool,
    pub has_noosphere: bool,
    pub silicon_online: bool,
}

/// Result of computing the fastest physically valid information link between two star systems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommLinkTelemetry {
    pub days: u32,
    /// Pure straight-line vacuum light travel time (`D_direct / 1.0c`) in days.
    pub direct_light_days: u32,
    /// Direct Euclidean distance in milli-light-years (`1_000` = `1.000 ly`).
    pub direct_distance_mly: u64,
    /// Actual path distance in milli-light-years (equals `direct_distance_mly` on direct links).
    pub path_distance_mly: u64,
    pub channel: CommChannelKind,
    pub blockaded_fallback: bool,
    pub relay_edges_used: u32,
}

/// Result of computing a physical matter/ship transit plan along safe hyperlanes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatterTransitPlan {
    pub total_days: u32,
    pub total_distance_mly: u64,
    pub hops: u32,
    pub path: Vec<SystemId>,
}

/// Exact straight-line Euclidean distance between two star systems in milli-light-years (`mly`).
#[inline]
pub fn direct_distance_mly(world: &WorldV2, sys_a: &str, sys_b: &str) -> u64 {
    if sys_a == sys_b {
        return 0;
    }
    let cfg = SpaceTimeCfg::from_world(world);
    let (Some(a), Some(b)) = (world.galaxy.systems.get(sys_a), world.galaxy.systems.get(sys_b))
    else {
        return 1_000;
    };
    let dx = (i64::from(a.x) - i64::from(b.x)).unsigned_abs() as u128;
    let dy = (i64::from(a.y) - i64::from(b.y)).unsigned_abs() as u128;
    let dist_units = isqrt_u128(dx * dx + dy * dy);
    let mly = ((dist_units * u128::from(cfg.scale_mly_per_1000_map_units)) + 500) / 1_000;
    (mly as u64).max(cfg.min_interstellar_mly)
}

/// Pure vacuum speed-of-light travel time (`1.000 c` = `360 days / ly`) in days.
#[inline]
pub fn vacuum_light_days(world: &WorldV2, dist_mly: u64) -> u32 {
    if dist_mly == 0 {
        return 0;
    }
    let cfg = SpaceTimeCfg::from_world(world);
    let num = u128::from(dist_mly) * u128::from(cfg.days_per_year);
    let den = u128::from(cfg.vacuum_light_milli_c).max(1);
    let days = num.div_ceil(den);
    days.min(u128::from(u32::MAX)) as u32
}

/// Resolve a polity's live Space-Fold & Subspace Comms technology strictly from its chartered Corp's
/// `SpaceFoldAndComms` basic-science frontier (or galactic public baseline), Astral Beacon, Noosphere, and Silicon Grid.
pub fn polity_spacetime_tech(world: &WorldV2, polity_id: &str) -> PolitySpaceTimeTech {
    let cfg = SpaceTimeCfg::from_world(world);
    let pe = &world.contracts.patent_ecosystem;
    let (fold_gen, fold_fom_bp) = if let Some(cid) = world.host_corp_id_for_polity(polity_id) {
        let gen = pe
            .effective_corp_frontier_gen_with_data(&cid, TechFrontier::SpaceFoldAndComms, world.data())
            .clamp(1, 6);
        let fom = pe
            .corp_rd_plans
            .get(&cid)
            .and_then(|p| p.frontiers.get(&TechFrontier::SpaceFoldAndComms))
            .map(|f| f.figure_of_merit_bp)
            .unwrap_or(10_000);
        (gen, fom)
    } else {
        let pub_gen = pe
            .public_pool_gen
            .get(&TechFrontier::SpaceFoldAndComms)
            .copied()
            .unwrap_or(1)
            .clamp(1, 6);
        (pub_gen, 10_000 + i64::from(pub_gen.saturating_sub(1)) * 550)
    };

    let idx = usize::from(fold_gen.saturating_sub(1)).min(5);
    let fom_mult_bp = (10_000
        + ((fold_fom_bp - cfg.fom_speed_anchor_bp) * cfg.fom_speed_sensitivity_bp) / 10_000)
        .clamp(cfg.fom_speed_min_mult_bp, cfg.fom_speed_max_mult_bp) as u128;
    let fold_cruise_milli_c =
        ((u128::from(cfg.fold_cruise_milli_c_by_gen[idx]) * fom_mult_bp) / 10_000).max(1_000) as u64;

    let has_astral_beacon =
        crate::v2::planetary::has_completed_wonder(world, polity_id, EmpireWonderKind::AstralBeacon);
    let (has_noosphere, silicon_online) = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| {
            (
                ps.ascension_routes
                    .get("noosphere_resonance")
                    .is_some_and(|r| r.proclaimed),
                ps.runtime.silicon_coprocessor_online,
            )
        })
        .unwrap_or((false, false));

    let mut direct_comm_milli_c = cfg.direct_comm_milli_c_by_gen[idx];
    if has_astral_beacon {
        direct_comm_milli_c = direct_comm_milli_c.saturating_add(cfg.astral_beacon_direct_bonus_milli_c);
    }
    if has_noosphere {
        direct_comm_milli_c = direct_comm_milli_c.saturating_add(cfg.noosphere_direct_bonus_milli_c);
    }

    let mut relay_comm_milli_c =
        ((u128::from(cfg.relay_comm_milli_c_by_gen[idx]) * fom_mult_bp) / 10_000).max(10_000) as u64;
    if silicon_online {
        relay_comm_milli_c =
            ((u128::from(relay_comm_milli_c) * u128::from(cfg.silicon_relay_mult_bp)) / 10_000)
                as u64;
    }

    PolitySpaceTimeTech {
        fold_gen,
        fold_fom_bp,
        fold_cruise_milli_c,
        direct_comm_milli_c,
        relay_comm_milli_c,
        has_astral_beacon,
        has_noosphere,
        silicon_online,
    }
}

/// True if `sys_id` hosts an active physical Subspace Relay (or Capital Astral Beacon) accessible to `polity_id`.
pub fn system_has_subspace_relay(world: &WorldV2, sys_id: &str, polity_id: &str) -> bool {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    if sys.blockaded_days > 0 || sys.occupied_by.is_some() {
        return false;
    }
    let owner_ok = match sys.owner_polity.as_deref() {
        Some(own) if own == polity_id => true,
        Some(own) => matches!(
            world
                .polities
                .get(polity_id)
                .and_then(|p| p.diplomacy.get(own)),
            Some(DiplomaticState::TradePact)
        ),
        None => false,
    };
    if !owner_ok {
        return false;
    }
    if world
        .polities
        .get(polity_id)
        .is_some_and(|p| p.capital_system_id == sys_id)
        && crate::v2::planetary::has_completed_wonder(
            world,
            polity_id,
            EmpireWonderKind::AstralBeacon,
        )
    {
        return true;
    }
    sys.planet_ids.iter().any(|pl_id| {
        world.galaxy.planets.get(pl_id).is_some_and(|pl| {
            pl.stage == ColonizationStage::Operational
                && crate::v2::planetary::civic_project_level(
                    &pl.dev,
                    ImperialProjectKind::SubspaceRelay,
                ) > 0
        })
    })
}

/// Physical transit days for a ship/fleet traversing one hyperlane edge `(from_sys, to_sys)`:
/// `in_system_burn_days(accel_milli) + ceil(L_edge_mly * 360 * mass_mult / (fold_cruise_milli_c * 10_000))`.
pub fn ship_edge_transit_days(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
    accel_milli: i64,
    mass_class: MassTransitClass,
) -> u32 {
    if from_sys == to_sys {
        return 0;
    }
    let cfg = SpaceTimeCfg::from_world(world);
    let tech = polity_spacetime_tech(world, polity_id);
    let dist_mly = direct_distance_mly(world, from_sys, to_sys);
    ship_edge_transit_days_with_parts(&cfg, &tech, dist_mly, accel_milli, mass_class)
}

#[inline]
pub fn ship_edge_transit_days_with_parts(
    cfg: &SpaceTimeCfg,
    tech: &PolitySpaceTimeTech,
    dist_mly: u64,
    accel_milli: i64,
    mass_class: MassTransitClass,
) -> u32 {
    let cidx = SpaceTimeCfg::class_idx(mass_class);
    let eff_accel = if accel_milli > 0 {
        accel_milli as u64
    } else {
        cfg.default_accel_milli[cidx].max(500) as u64
    };
    let burn_raw = if cfg.in_system_burn_numerator_days_milli == 0 {
        0
    } else {
        cfg.in_system_burn_numerator_days_milli
            .div_ceil(eff_accel.max(1)) as u32
    };
    let burn_days = burn_raw.clamp(cfg.in_system_burn_min_days, cfg.in_system_burn_max_days);

    let mass_bp = cfg.mass_mult_bp[cidx];
    let num = u128::from(dist_mly) * u128::from(cfg.days_per_year) * u128::from(mass_bp);
    let den = (u128::from(tech.fold_cruise_milli_c) * 10_000).max(1);
    let fold_days = num.div_ceil(den).min(u128::from(cfg.edge_max_transit_days)) as u32;
    let total = burn_days.saturating_add(fold_days);
    total.clamp(cfg.edge_min_transit_days, cfg.edge_max_transit_days)
}

fn system_is_safe_transit_node(
    world: &WorldV2,
    polity_id: &str,
    sys_id: &str,
    endpoint_ok: bool,
    allow_blockaded: bool,
) -> bool {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    if !allow_blockaded && (sys.blockaded_days > 0 || sys.occupied_by.is_some()) {
        return false;
    }
    if endpoint_ok {
        return true;
    }
    match sys.owner_polity.as_deref() {
        None => true,
        Some(own) if own == polity_id => true,
        Some(own) => matches!(
            world
                .polities
                .get(polity_id)
                .and_then(|p| p.diplomacy.get(own)),
            Some(DiplomaticState::TradePact)
        ),
    }
}

/// Deterministic shortest-time hyperlane transit plan for massive vessels/cargo/troops.
pub fn ship_path_transit(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
    accel_milli: i64,
    mass_class: MassTransitClass,
    allow_blockaded: bool,
) -> Option<MatterTransitPlan> {
    if from_sys == to_sys {
        return Some(MatterTransitPlan {
            total_days: 0,
            total_distance_mly: 0,
            hops: 0,
            path: vec![from_sys.to_string()],
        });
    }
    if !world.galaxy.systems.contains_key(from_sys) || !world.galaxy.systems.contains_key(to_sys) {
        return None;
    }
    let cfg = SpaceTimeCfg::from_world(world);
    let tech = polity_spacetime_tech(world, polity_id);

    let mut best: BTreeMap<String, (u32, u64, u32)> = BTreeMap::new();
    let mut prev: BTreeMap<String, String> = BTreeMap::new();
    let mut heap: BinaryHeap<Reverse<(u32, u64, String)>> = BinaryHeap::new();
    best.insert(from_sys.to_string(), (0, 0, 0));
    heap.push(Reverse((0, 0, from_sys.to_string())));

    while let Some(Reverse((cur_d, cur_mly, cur))) = heap.pop() {
        if let Some(&(bd, bm, _)) = best.get(&cur) {
            if (cur_d, cur_mly) > (bd, bm) {
                continue;
            }
        }
        if cur == to_sys {
            break;
        }
        let Some(sn) = world.galaxy.systems.get(&cur) else {
            continue;
        };
        let cur_hops = best.get(&cur).map_or(0, |x| x.2);
        for nbr in &sn.neighbors {
            let is_end = nbr == to_sys;
            if !system_is_safe_transit_node(world, polity_id, nbr, is_end, allow_blockaded) {
                continue;
            }
            let edge_mly = direct_distance_mly(world, &cur, nbr);
            let edge_days =
                ship_edge_transit_days_with_parts(&cfg, &tech, edge_mly, accel_milli, mass_class);
            let nd = cur_d.saturating_add(edge_days);
            let nmly = cur_mly.saturating_add(edge_mly);
            let nhops = cur_hops.saturating_add(1);
            let better = best
                .get(nbr)
                .map_or(true, |&(bd, bm, bh)| (nd, nmly, nhops) < (bd, bm, bh));
            if better {
                best.insert(nbr.clone(), (nd, nmly, nhops));
                prev.insert(nbr.clone(), cur.clone());
                heap.push(Reverse((nd, nmly, nbr.clone())));
            }
        }
    }

    let (total_days, total_distance_mly, hops) = best.get(to_sys).copied()?;
    let mut path = Vec::with_capacity(hops as usize + 1);
    let mut cur = to_sys.to_string();
    path.push(cur.clone());
    while let Some(p) = prev.get(&cur) {
        path.push(p.clone());
        cur = p.clone();
    }
    path.reverse();
    Some(MatterTransitPlan {
        total_days,
        total_distance_mly,
        hops,
        path,
    })
}

/// Fastest physically valid massless information link between `from_sys` and `to_sys`:
/// `min(straight-line vacuum EM / subspace fold-wave, un-blockaded relay/courier hyperlane chain)`.
/// Blockades disrupt couriers and relays, naturally forcing detours or multi-year `1.0c` laser fallback!
pub fn comm_link_between(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> CommLinkTelemetry {
    let cfg = SpaceTimeCfg::from_world(world);
    if from_sys == to_sys {
        return CommLinkTelemetry {
            days: cfg.intra_system_comm_days,
            direct_light_days: 0,
            direct_distance_mly: 0,
            path_distance_mly: 0,
            channel: CommChannelKind::IntraSystem,
            blockaded_fallback: false,
            relay_edges_used: 0,
        };
    }

    let tech = polity_spacetime_tech(world, polity_id);
    let direct_mly = direct_distance_mly(world, from_sys, to_sys);
    let light_days = vacuum_light_days(world, direct_mly);

    // 1. Direct straight-line wave (unblockable: starts at vacuum 1.0c; accelerates with SpaceFold Gen 3+ / Astral Beacon / Noosphere)
    let direct_days = (u128::from(direct_mly) * u128::from(cfg.days_per_year))
        .div_ceil(u128::from(tech.direct_comm_milli_c).max(1))
        .min(u128::from(cfg.max_comm_delay_days))
        .max(1) as u32;
    let direct_kind = if tech.direct_comm_milli_c > cfg.vacuum_light_milli_c {
        CommChannelKind::SubspaceDirect
    } else {
        CommChannelKind::VacuumLightFallback
    };

    // 2. Un-blockaded hyperlane chain: relay pulse on relay-to-relay edges, fast courier boat otherwise.
    let mut best: BTreeMap<String, (u32, u64, u32)> = BTreeMap::new();
    let mut heap: BinaryHeap<Reverse<(u32, u64, String)>> = BinaryHeap::new();
    if world.galaxy.systems.contains_key(from_sys) && world.galaxy.systems.contains_key(to_sys) {
        best.insert(from_sys.to_string(), (0, 0, 0));
        heap.push(Reverse((0, 0, from_sys.to_string())));

        while let Some(Reverse((cur_d, cur_mly, cur))) = heap.pop() {
            if let Some(&(bd, bm, _)) = best.get(&cur) {
                if (cur_d, cur_mly) > (bd, bm) {
                    continue;
                }
            }
            if cur == to_sys || cur_d >= direct_days {
                break;
            }
            let Some(sn) = world.galaxy.systems.get(&cur) else {
                continue;
            };
            let cur_relay = system_has_subspace_relay(world, &cur, polity_id);
            let cur_rel_edges = best.get(&cur).map_or(0, |x| x.2);
            for nbr in &sn.neighbors {
                let is_end = nbr == to_sys;
                if !system_is_safe_transit_node(world, polity_id, nbr, is_end, false) {
                    continue;
                }
                let edge_mly = direct_distance_mly(world, &cur, nbr);
                let nbr_relay = system_has_subspace_relay(world, nbr, polity_id);
                let (edge_days, used_relay) = if cur_relay && nbr_relay {
                    let rd = (u128::from(edge_mly) * u128::from(cfg.days_per_year))
                        .div_ceil(u128::from(tech.relay_comm_milli_c).max(1))
                        .max(u128::from(cfg.relay_edge_min_days))
                        as u32;
                    (rd.saturating_add(cfg.relay_hop_handover_days), 1u32)
                } else {
                    let cd = ship_edge_transit_days_with_parts(
                        &cfg,
                        &tech,
                        edge_mly,
                        cfg.default_accel_milli[SpaceTimeCfg::class_idx(MassTransitClass::Courier)],
                        MassTransitClass::Courier,
                    );
                    (cd, 0u32)
                };
                let nd = cur_d.saturating_add(edge_days);
                let nmly = cur_mly.saturating_add(edge_mly);
                let nrel = cur_rel_edges.saturating_add(used_relay);
                if best.get(nbr).map_or(true, |&(bd, bm, _)| (nd, nmly) < (bd, bm)) {
                    best.insert(nbr.clone(), (nd, nmly, nrel));
                    heap.push(Reverse((nd, nmly, nbr.clone())));
                }
            }
        }
    }

    if let Some(&(chain_days, chain_mly, relay_edges)) = best.get(to_sys) {
        if chain_days <= direct_days {
            return CommLinkTelemetry {
                days: chain_days.clamp(1, cfg.max_comm_delay_days),
                direct_light_days: light_days,
                direct_distance_mly: direct_mly,
                path_distance_mly: chain_mly,
                channel: if relay_edges > 0 {
                    CommChannelKind::RelayNetwork
                } else {
                    CommChannelKind::HyperlaneCourier
                },
                blockaded_fallback: false,
                relay_edges_used: relay_edges,
            };
        }
    }

    let blockaded_fallback = best.get(to_sys).is_none();
    CommLinkTelemetry {
        days: direct_days.clamp(1, cfg.max_comm_delay_days),
        direct_light_days: light_days,
        direct_distance_mly: direct_mly,
        path_distance_mly: direct_mly,
        channel: direct_kind,
        blockaded_fallback,
        relay_edges_used: 0,
    }
}

/// Real orbital shuttle embarkation/disembarkation time inside the same star system.
#[inline]
pub fn intra_system_shuttle_days(world: &WorldV2, persons: i64) -> u32 {
    let cfg = SpaceTimeCfg::from_world(world);
    let extra = (persons.max(0) / cfg.shuttle_persons_per_extra_day.max(1)) as u32;
    cfg.shuttle_base_days
        .saturating_add(extra)
        .clamp(cfg.shuttle_min_days, cfg.shuttle_max_days)
}

/// Physical reporting lag (`comm_days`, `lag_months`) from a planet to the imperial capital,
/// replacing flat hardcoded `autocracy_observation_lag_months = 3`!
/// Even an open parliament still obeys physical light-speed / relay / courier delay — chambers and
/// independent audits remove *sycophancy distortion*, NOT the speed of light!
pub fn planetary_reporting_lag(
    world: &WorldV2,
    polity_id: &str,
    planet_sys_id: &str,
    has_chambers: bool,
    has_cabinet: bool,
    silicon_online: bool,
) -> (u32, u32) {
    let cfg = SpaceTimeCfg::from_world(world);
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    if cap_sys.is_empty() || cap_sys == planet_sys_id {
        return (cfg.intra_system_comm_days, 0);
    }
    let link = comm_link_between(world, polity_id, planet_sys_id, cap_sys);
    let proc_days = if silicon_online {
        cfg.silicon_processing_days
    } else if has_chambers {
        cfg.assembly_processing_days
    } else if has_cabinet {
        cfg.cabinet_processing_days
    } else {
        cfg.autocracy_processing_days
    };
    let total_days = link.days.saturating_add(proc_days);
    let lag_months = total_days.div_ceil(cfg.days_per_month.max(1));
    (link.days, lag_months)
}

/// Real direct-rule remote approval lag (in months) derived from physical round-trip comms delay
/// plus bureaucratic overload — replacing flat per-hop formulas!
pub fn direct_rule_approval_lag_months(
    world: &WorldV2,
    polity_id: &str,
    planet_sys_id: &str,
    over_domain: u32,
    domain_limit: u32,
) -> u32 {
    let cfg = SpaceTimeCfg::from_world(world);
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    if cap_sys.is_empty() || cap_sys == planet_sys_id {
        return 0;
    }
    let link = comm_link_between(world, polity_id, cap_sys, planet_sys_id);
    let roundtrip_days = link.days.saturating_mul(cfg.direct_rule_roundtrip_mult);
    let base_months = roundtrip_days.div_ceil(cfg.days_per_month.max(1));
    let over_months = if over_domain > 0 {
        (over_domain.saturating_mul(3)).div_ceil(domain_limit.max(1))
    } else {
        0
    };
    base_months
        .saturating_add(over_months)
        .min(cfg.direct_rule_lag_max_months)
}

/// Compute coverage-scaled rollout days for a cultural/institutional campaign covering `target_planets`:
/// scales organically with furthest planet's real comm delay, number of covered planets, total population,
/// and available executive channels!
pub fn coverage_rollout_days(
    world: &WorldV2,
    polity_id: &str,
    target_planet_ids: &[String],
    base_days: u32,
) -> u32 {
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    let mut max_comm_days = 1u32;
    let mut total_pop = 0i64;
    for pl_id in target_planet_ids {
        if let Some(pl) = world.galaxy.planets.get(pl_id) {
            total_pop = total_pop.saturating_add(pl.population.max(0));
            if !cap_sys.is_empty() {
                let d = comm_link_between(world, polity_id, cap_sys, &pl.system_id).days;
                max_comm_days = max_comm_days.max(d);
            }
        }
    }
    let exec_channels = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| {
            u32::from(ps.runtime.crown_channels_total)
                .saturating_add(u32::from(ps.runtime.minister_channels_total))
                .max(2)
        })
        .unwrap_or(2);
    let planet_span_days = ((target_planet_ids.len().saturating_sub(1) as u32) * 18) / exec_channels.min(8);
    let pop_scale_days = ((total_pop / 2_400).clamp(0, 60) as u32) * 2 / exec_channels.min(6);
    base_days
        .saturating_add(max_comm_days)
        .saturating_add(planet_span_days)
        .saturating_add(pop_scale_days)
        .clamp(5, 540)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{GalaxySpec, V2RulesConfig};

    fn make_test_world(room_id: &str) -> WorldV2 {
        let mut spec = GalaxySpec::default();
        spec.map_seed = format!("{room_id}-seed");
        new_world_v2(
            room_id.to_string(),
            &spec,
            "帝国".to_string(),
            "星工".to_string(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 must succeed")
    }

    #[test]
    fn spacetime_distance_blockade_tech_and_matter_info_separation() {
        let mut w = make_test_world("spacetime-phys-test");
        let pid = w.player_polity_id.clone();
        let cap = w.polities[&pid].capital_system_id.clone();

        // Pick two real neighbor systems and force a clear short vs long Euclidean gap.
        let nbrs: Vec<String> = w.galaxy.systems[&cap].neighbors.clone();
        assert!(!nbrs.is_empty(), "capital must have hyperlane neighbors");
        let near_sys = nbrs[0].clone();
        let (cx, cy) = (w.galaxy.systems[&cap].x, w.galaxy.systems[&cap].y);
        if let Some(s) = w.galaxy.systems.get_mut(&near_sys) {
            s.x = cx + 300; // 1.0 ly
            s.y = cy;
        }
        let far_sys = nbrs.get(1).cloned().unwrap_or_else(|| {
            w.galaxy
                .systems
                .keys()
                .find(|k| *k != &cap && *k != &near_sys)
                .unwrap()
                .clone()
        });
        if let Some(s) = w.galaxy.systems.get_mut(&far_sys) {
            s.x = cx + 3_000; // 10.0 ly
            s.y = cy;
            if !s.neighbors.contains(&cap) {
                s.neighbors.push(cap.clone());
            }
        }
        if let Some(c) = w.galaxy.systems.get_mut(&cap) {
            if !c.neighbors.contains(&far_sys) {
                c.neighbors.push(far_sys.clone());
            }
        }

        let d_near = direct_distance_mly(&w, &cap, &near_sys);
        let d_far = direct_distance_mly(&w, &cap, &far_sys);
        assert!(d_far > d_near * 8, "10 ly edge must exceed 1 ly edge: {d_near} vs {d_far}");

        let t_near = ship_edge_transit_days(&w, &pid, &cap, &near_sys, 4_000, MassTransitClass::Warship);
        let t_far = ship_edge_transit_days(&w, &pid, &cap, &far_sys, 4_000, MassTransitClass::Warship);
        assert!(t_far > t_near, "longer light-year edge must take more days ({t_near} vs {t_far})");

        // Blockading `far_sys` forces direct vacuum 1.0c laser fallback (~3600 days for 10 ly at Gen 1!).
        w.galaxy.systems.get_mut(&far_sys).unwrap().blockaded_days = 10;
        let blocked_link = comm_link_between(&w, &pid, &cap, &far_sys);
        assert_eq!(blocked_link.channel, CommChannelKind::VacuumLightFallback);
        assert!(blocked_link.blockaded_fallback);
        assert!(
            blocked_link.days >= 3_000,
            "10 ly vacuum laser at 1.0c must take ~10 years (3600 days), got {}",
            blocked_link.days
        );

        // Unblock and verify relay infrastructure + SpaceFold Gen 1 -> Gen 5 speeds comms & fold transit,
        // while keeping massless comms strictly faster than heavy ColonyArk matter transit!
        w.galaxy.systems.get_mut(&far_sys).unwrap().blockaded_days = 0;
        w.galaxy.systems.get_mut(&far_sys).unwrap().owner_polity = Some(pid.clone());
        let g1_comm = comm_link_between(&w, &pid, &cap, &far_sys);
        let g1_ship = ship_edge_transit_days(&w, &pid, &cap, &far_sys, 4_000, MassTransitClass::Warship);

        if let Some(cid) = w.host_corp_id_for_polity(&pid) {
            if let Some(plan) = w.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
                if let Some(fp) = plan.frontiers.get_mut(&TechFrontier::SpaceFoldAndComms) {
                    fp.own_gen = 5;
                    fp.figure_of_merit_bp = 12_500;
                }
            }
        }
        let g5_comm = comm_link_between(&w, &pid, &cap, &far_sys);
        let g5_ship = ship_edge_transit_days(&w, &pid, &cap, &far_sys, 4_000, MassTransitClass::Warship);
        let g5_ark = ship_edge_transit_days(&w, &pid, &cap, &far_sys, 1_800, MassTransitClass::ColonyArk);
        assert!(g5_ship < g1_ship, "SpaceFold G5 must shorten ship transit ({g1_ship} -> {g5_ship})");
        assert!(g5_comm.days <= g1_comm.days, "SpaceFold G5 must shorten comm delay ({} -> {})", g1_comm.days, g5_comm.days);
        assert!(g5_ark > g5_comm.days, "massive colony ark ({g5_ark}d) must never teleport at comms speed ({}d)", g5_comm.days);
    }

    #[test]
    fn spacetime_hot_reload_override_changes_transit_without_rust_recompile() {
        let mut w = make_test_world("spacetime-hot-reload");
        let pid = w.player_polity_id.clone();
        let cap = w.polities[&pid].capital_system_id.clone();
        let nbr = w.galaxy.systems[&cap].neighbors[0].clone();
        let (cx, cy) = (w.galaxy.systems[&cap].x, w.galaxy.systems[&cap].y);
        if let Some(s) = w.galaxy.systems.get_mut(&nbr) {
            s.x = cx + 2_400; // 8.0 ly
            s.y = cy;
        }
        let base_days = ship_edge_transit_days(&w, &pid, &cap, &nbr, 4_000, MassTransitClass::Warship);

        // Mutate Layer-1 `physics/spacetime.json` in memory (4x slower Gen-1 fold cruise) & re-bake Lua LUTs!
        let mut custom = (*w.data_arc()).clone();
        custom.bundle_hash = format!("{}-spacetime-override", custom.bundle_hash);
        if let Some(sec) = custom.merged_json_root.pointer_mut("/physics/spacetime") {
            sec["fold_propulsion"]["fold_cruise_milli_c_by_gen"] =
                serde_json::json!([22_000, 40_000, 70_000, 120_000, 200_000, 350_000]);
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let slow_days = ship_edge_transit_days(&w, &pid, &cap, &nbr, 4_000, MassTransitClass::Warship);
        assert!(
            slow_days > base_days * 2,
            "Hot-reloaded spacetime.json must alter live fold transit without Rust recompile ({base_days}d -> {slow_days}d)"
        );
    }
}
