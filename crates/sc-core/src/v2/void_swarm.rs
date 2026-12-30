//! Phase 5A: Deep-Space Void Bio-Swarm Invasion Crisis Engine (`深空噬星虫潮`).
//!
//! Hard Engineering Invariants (`AGENTS.md` & `PHASE5_GAME_THEORETIC_AI_AND_VOID_SWARM_SPEC.md` §3):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`), ZERO `Uuid::new_v4()`.
//! - Zero credit usage & zero post-genesis `External` ledger transfers (`0 mCr` SFC drift).
//! - 100% conserved natural human persons (`PlanetPopPool` + `OriginCohort` drift = `0`):
//!   - Bio-swarm organisms (`噬星撕裂战虫`, `酸蚀喷吐巨虫`, `利维坦母巢巨兽`) are alien biological entities
//!     with `crew_nominal = 0`, `crew_min = 0`, `crew_assigned = 0` and ZERO entries in `ship_cohorts`.
//!   - Planetary infestation harvests real `food` / `minerals` stocks and devours civilian surface
//!     population in exact lockstep (`1 pop = PERSONS_PER_POP = 10 persons`) from `PlanetPopPool.civilian_persons`
//!     and `PlanetNode.population`, never touching `assigned_ship_persons`.
//! - Strictly authentic StarCompany in-universe Chinese terminology ONLY.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military;
use crate::v2::types::{
    ColonizationStage, ControllerKind, DiplomaticState, FleetDoctrine, FleetV2, FrozenShipSpecs,
    HullClass, ItemKey, LocationId, OwnerId, PlanetId, PolityId, PolityState, Seat, ShipInstance,
    SystemId, Vic3FiscalPolicy, WorldV2, DAYS_PER_MONTH_V2, PERSONS_PER_POP,
};

pub const VOID_SWARM_POLITY_ID: &str = "void_swarm";
pub const VOID_SWARM_NAME_ZH: &str = "噬星母巢虫群";
pub const VOID_SWARM_COLOR: &str = "#e11d48";

pub const BIO_CASTE_RIPPER_BP_ID: &str = "bio_caste_ripper";
pub const BIO_CASTE_ACID_SPITTER_BP_ID: &str = "bio_caste_acid_spitter";
pub const BIO_CASTE_LEVIATHAN_BP_ID: &str = "bio_caste_leviathan";

pub const BIO_CASTE_RIPPER_NAME_ZH: &str = "噬星撕裂战虫";
pub const BIO_CASTE_ACID_SPITTER_NAME_ZH: &str = "酸蚀喷吐巨虫";
pub const BIO_CASTE_LEVIATHAN_NAME_ZH: &str = "利维坦母巢巨兽";

fn default_true() -> bool {
    true
}

fn default_trigger_month() -> u32 {
    sc_v2_data::types::CompiledV2Data::official_base_static()
        .i64_at("/crises/void_swarm/default_trigger_month", 900)
        .max(0) as u32
}

#[inline]
fn swarm_rule_i64(world: &WorldV2, baked_ptr: &str, data_ptr: &str, fallback: i64) -> i64 {
    world
        .try_luts()
        .map(|l| l.rule_i64(baked_ptr, fallback))
        .unwrap_or_else(|| world.data().i64_at(data_ptr, fallback))
}

fn default_intensity_bp() -> u32 {
    10_000
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum VoidSwarmStage {
    #[default]
    Dormant,
    SubspaceTremors,
    BroodInvasion,
    Purged,
}

impl VoidSwarmStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dormant => "dormant",
            Self::SubspaceTremors => "subspace_tremors",
            Self::BroodInvasion => "brood_invasion",
            Self::Purged => "purged",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Dormant => "深空静默潜伏",
            Self::SubspaceTremors => "深空引力震颤预警",
            Self::BroodInvasion => "噬星虫潮全面入侵",
            Self::Purged => "母巢全面肃清",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidSwarmBook {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_trigger_month")]
    pub trigger_month: u32,
    #[serde(default = "default_intensity_bp")]
    pub intensity_bp: u32,
    #[serde(default)]
    pub stage: VoidSwarmStage,
    #[serde(default)]
    pub tremor_system_ids: Vec<SystemId>,
    #[serde(default)]
    pub hive_system_ids: BTreeSet<SystemId>,
    #[serde(default)]
    pub hive_biomass_units: i64,
    #[serde(default)]
    pub brood_waves_spawned: u32,
    #[serde(default)]
    pub planets_devoured: u32,
    #[serde(default)]
    pub brood_ships_destroyed_by_civs: u32,
    #[serde(default)]
    pub peak_swarm_power: i64,
    #[serde(default)]
    pub devoured_planet_ids: BTreeSet<PlanetId>,
    #[serde(default)]
    pub last_wave_spawn_day: u64,
    // --- [spear-shield-combat-intel] 3-Act Bio-Autopsy & Peak Expansion Telemetry ---
    /// Global galactic coalition bio-autopsy progress (`0..=10_000 bp`):
    /// Act 1 (`0%`): conventional kinetic fire reduced to `38%`;
    /// Act 3 (`100%`): Thermal bio-cauterizer beams surge to `165%` & incoming acid damage cut `-22%`!
    #[serde(default)]
    pub weakness_intel_bp: u32,
    #[serde(default)]
    pub wreckage_samples_collected: u32,
    #[serde(default)]
    pub peak_swarm_systems: u32,
    /// Cumulative galactic bio-excision autopsy bonus applied across all polities (`<= 3_600 bp`, closes Codex M2!).
    #[serde(default)]
    pub galaxy_bio_excision_bonus_bp: u32,
    /// Total live `VisceralSample` organs extracted from living Bio-Leviathans & delivered to friendly ships.
    #[serde(default)]
    pub bio_excision_samples_extracted: u32,
    // --- [P1 400-year Recurring Dual-Tier Crises & Per-Cycle Strain Mutation] ---
    /// Number of Void Bio-Swarm invasion cycles launched (`1` = first cycle, `2+` = recurring cycles).
    #[serde(default)]
    pub cycle_count: u32,
    /// Active biological mutation strain key in `data/v2/crises/swarm_strains.json`.
    #[serde(default)]
    pub active_strain_id: String,
    /// Scheduled month for the next recurring 50–100y Swarm breach (`None` if unscheduled or active).
    #[serde(default)]
    pub next_trigger_month: Option<u32>,
    /// Latest Lua-computed dynamic wave scale (`bp`), updated monthly by `swarm_director.lua`.
    #[serde(default)]
    pub dynamic_scale_bp: i64,
    /// Devoured planets scheduled to recover biosphere back to `Uncolonized` after 360 months.
    #[serde(default)]
    pub devoured_planet_recovery_month: BTreeMap<PlanetId, u32>,
    #[serde(default)]
    pub total_cycles_purged: u32,
    #[serde(default)]
    pub total_waves_all_cycles: u32,
}

pub type VoidSwarmState = VoidSwarmBook;

pub fn void_swarm_default_from_data(data: &sc_v2_data::types::CompiledV2Data) -> VoidSwarmBook {
    let trig = data
        .i64_at("/crises/void_swarm/default_trigger_month", 900)
        .max(0) as u32;
    VoidSwarmBook {
        enabled: true,
        trigger_month: trig,
        intensity_bp: 10_000,
        stage: VoidSwarmStage::Dormant,
        tremor_system_ids: Vec::new(),
        hive_system_ids: BTreeSet::new(),
        hive_biomass_units: 0,
        brood_waves_spawned: 0,
        planets_devoured: 0,
        brood_ships_destroyed_by_civs: 0,
        peak_swarm_power: 0,
        devoured_planet_ids: BTreeSet::new(),
        last_wave_spawn_day: 0,
        weakness_intel_bp: 0,
        wreckage_samples_collected: 0,
        peak_swarm_systems: 0,
        galaxy_bio_excision_bonus_bp: 0,
        bio_excision_samples_extracted: 0,
        cycle_count: 0,
        active_strain_id: String::new(),
        next_trigger_month: None,
        dynamic_scale_bp: 0,
        devoured_planet_recovery_month: BTreeMap::new(),
        total_cycles_purged: 0,
        total_waves_all_cycles: 0,
    }
}

impl Default for VoidSwarmBook {
    fn default() -> Self {
        void_swarm_default_from_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

/// Configure Void Bio-Swarm crisis parameters for scenarios, unit tests, and 200-year benchmarks.
pub fn configure_void_swarm_crisis(
    world: &mut WorldV2,
    enabled: bool,
    trigger_month: u32,
    intensity_bp: u32,
) {
    let book = &mut world.governance.void_swarm;
    book.enabled = enabled;
    book.trigger_month = trigger_month;
    book.intensity_bp = intensity_bp.clamp(1_000, 50_000);
}

#[inline]
pub fn is_void_swarm_polity(polity_id: &str) -> bool {
    polity_id == VOID_SWARM_POLITY_ID
}

#[inline]
pub fn is_void_swarm_owner(owner: &OwnerId) -> bool {
    matches!(owner, OwnerId::Polity(pid) if pid == VOID_SWARM_POLITY_ID)
}

#[inline]
fn ship_composite_power(specs: &FrozenShipSpecs) -> i64 {
    specs
        .firepower_milli
        .saturating_add(specs.armor_milli / 2)
        .saturating_add(specs.max_hp_milli / 10)
        .max(1)
}

/// Total combat power of active `VOID_SWARM_POLITY_ID` biological organisms.
pub fn current_void_swarm_fleet_power(world: &WorldV2) -> i64 {
    world
        .assets
        .ships
        .values()
        .filter(|s| s.hp_milli > 0 && is_void_swarm_owner(&s.owner))
        .map(|s| ship_composite_power(&s.specs))
        .fold(0_i64, i64::saturating_add)
}

/// Total warship combat power across all living civilized (non-swarm) polities.
pub fn current_civilized_galaxy_fleet_power(world: &WorldV2) -> i64 {
    world
        .assets
        .ships
        .values()
        .filter(|s| {
            if s.hp_milli <= 0 || !military::is_warship(s.specs.hull_class) {
                return false;
            }
            match &s.owner {
                OwnerId::Polity(pid) => {
                    !crate::v2::wild_factions::is_non_civilized_polity(pid)
                        && world.polities.get(pid).is_some_and(|p| !p.defeated)
                }
                OwnerId::NobleHouse(hid) => world
                    .governance
                    .houses
                    .get(hid)
                    .and_then(|h| world.polities.get(&h.polity_id))
                    .is_some_and(|p| !p.defeated),
                _ => false,
            }
        })
        .map(|s| ship_composite_power(&s.specs))
        .fold(0_i64, i64::saturating_add)
}

/// Deterministically select `1..=3` well-separated outer-rim edge star systems for subspace breach.
pub fn select_outer_rim_breach_systems(world: &WorldV2) -> Vec<SystemId> {
    if world.galaxy.systems.is_empty() {
        return Vec::new();
    }
    let n = world.galaxy.systems.len() as i128;
    let sum_x: i128 = world.galaxy.systems.values().map(|s| s.x as i128).sum();
    let sum_y: i128 = world.galaxy.systems.values().map(|s| s.y as i128).sum();
    let cx = sum_x / n;
    let cy = sum_y / n;

    let capital_set: BTreeSet<&str> = world
        .polities
        .values()
        .filter(|p| p.id != VOID_SWARM_POLITY_ID && !p.defeated)
        .map(|p| p.capital_system_id.as_str())
        .collect();

    let target_count = (world.galaxy.systems.len() / 16).clamp(1, 3);

    // Score outer-rim candidates strictly in integer math: radial distance^2 + edge degree bonus,
    // preferring non-capital outer rim systems so civilizations have frontier reaction depth.
    let mut candidates: Vec<(bool, i128, SystemId, i128, i128)> = world
        .galaxy
        .systems
        .values()
        .map(|s| {
            let dx = (s.x as i128) - cx;
            let dy = (s.y as i128) - cy;
            let r2 = dx * dx + dy * dy;
            let edge_bonus: i128 = match s.neighbors.len() {
                0 | 1 => r2 / 4 + 50_000,
                2 => r2 / 8 + 20_000,
                _ => 0,
            };
            let non_capital = !capital_set.contains(s.id.as_str());
            let neutral_bonus: i128 = if s.owner_polity.is_none() {
                r2 / 10 + 10_000
            } else {
                0
            };
            (non_capital, r2 + edge_bonus + neutral_bonus, s.id.clone(), dx, dy)
        })
        .collect();

    // Sort: non_capital DESC, score DESC, system_id ASC.
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut chosen: Vec<(SystemId, i128, i128)> = Vec::with_capacity(target_count);
    for (_, _, sid, dx, dy) in &candidates {
        if chosen.len() >= target_count {
            break;
        }
        if chosen.is_empty() {
            chosen.push((sid.clone(), *dx, *dy));
            continue;
        }
        // Prefer breach points in distinct angular sectors (`dot <= 0` or well separated)
        let well_separated = chosen.iter().all(|(prev_sid, pdx, pdy)| {
            let not_neighbor = world
                .galaxy
                .systems
                .get(prev_sid)
                .is_none_or(|ps| !ps.neighbors.contains(sid));
            let dot = (*dx) * (*pdx) + (*dy) * (*pdy);
            let len_a = ((*dx) * (*dx) + (*dy) * (*dy)).max(1);
            let len_b = ((*pdx) * (*pdx) + (*pdy) * (*pdy)).max(1);
            // Allow up to ~60 deg cos^2 <= 0.25 (`4 * dot^2 <= len_a * len_b`) or negative dot
            not_neighbor && (dot <= 0 || 4 * dot.saturating_mul(dot) <= len_a.saturating_mul(len_b))
        });
        if well_separated {
            chosen.push((sid.clone(), *dx, *dy));
        }
    }

    // Fallback fill if map geometry is compact
    for (_, _, sid, dx, dy) in &candidates {
        if chosen.len() >= target_count {
            break;
        }
        if !chosen.iter().any(|(c_sid, _, _)| c_sid == sid) {
            chosen.push((sid.clone(), *dx, *dy));
        }
    }

    chosen.into_iter().map(|(sid, _, _)| sid).collect()
}

#[inline]
fn scale_stat_bp(base: i64, scale_bp: i128) -> i64 {
    (((base as i128) * scale_bp + 5_000) / 10_000).clamp(1_000, i64::MAX as i128 / 4) as i64
}

/// Build uniform biological organism specs from Layer-1 JSON (`void_swarm.json` + `swarm_strains.json`)
/// scaled deterministically by `scale_bp` and mutated by `strain_id` (bounded by anti-inflation ceilings!).
fn build_bio_caste_specs_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    hull_class: HullClass,
    scale_bp: i128,
    strain_id: &str,
) -> FrozenShipSpecs {
    let caste_key = match hull_class {
        HullClass::Corvette | HullClass::Destroyer => "ripper",
        HullClass::Cruiser => "acid_spitter",
        _ => "leviathan",
    };
    let caste = data
        .void_swarm
        .castes
        .get(caste_key)
        .expect("void_swarm.json must define ripper/acid_spitter/leviathan");
    let strain_opt = data.swarm_strains.get(strain_id);
    let mul_strain = |base: i64, mult_bp: i64| -> i64 {
        ((base as i128 * mult_bp as i128) / 10_000).max(1) as i64
    };
    let (
        armor_m,
        hp_m,
        kin_m,
        thm_m,
        mis_m,
        ev_m,
        kres_d,
        tres_d,
        ew_d,
    ) = if let Some(st) = strain_opt {
        (
            st.armor_bp,
            st.hp_bp,
            st.kinetic_fp_bp,
            st.thermal_fp_bp,
            st.missile_fp_bp,
            st.evasion_bp,
            st.kinetic_resist_delta_bp,
            st.thermal_resist_delta_bp,
            st.ew_delta_bp,
        )
    } else {
        (10_000, 10_000, 10_000, 10_000, 10_000, 10_000, 0, 0, 0)
    };

    let max_fp = data
        .i64_at("/crises/void_swarm/caste_hull_caps/max_firepower_milli", 45_000_000)
        .max(1);
    let max_hp = data
        .i64_at("/crises/void_swarm/caste_hull_caps/max_hp_milli", 140_000_000)
        .max(1);
    let base_ew = data.i64_at("/crises/void_swarm/caste_hull_caps/base_ew_power_bp", 900) as i32;
    let max_ew = data
        .i64_at("/crises/void_swarm/caste_hull_caps/max_ew_power_bp", 2_400)
        .max(0) as i32;
    let ev_min = data.i64_at("/crises/void_swarm/caste_hull_caps/evasion_min_bp", 200);
    let ev_max = data
        .i64_at("/crises/void_swarm/caste_hull_caps/evasion_max_bp", 5_500)
        .max(ev_min);
    let kres_max = data
        .i64_at("/crises/void_swarm/caste_hull_caps/kinetic_resist_max_bp", 6_000)
        .max(0) as i32;
    let tres_max = data
        .i64_at("/crises/void_swarm/caste_hull_caps/thermal_resist_max_bp", 5_000)
        .max(0) as i32;

    let eff_kin = scale_stat_bp(mul_strain(caste.kinetic_firepower_milli, kin_m), scale_bp);
    let eff_thm = scale_stat_bp(mul_strain(caste.thermal_firepower_milli, thm_m), scale_bp);
    let eff_mis = scale_stat_bp(mul_strain(caste.missile_firepower_milli, mis_m), scale_bp);
    let eff_fire = eff_kin.saturating_add(eff_thm).saturating_add(eff_mis).min(max_fp);
    let eff_hp = scale_stat_bp(mul_strain(caste.max_hp_milli, hp_m), scale_bp).min(max_hp);
    let eff_armor = scale_stat_bp(mul_strain(caste.armor_milli, armor_m), scale_bp);
    let eff_pd = scale_stat_bp(caste.pd_intercept_milli, scale_bp);
    let eff_pen = scale_stat_bp(caste.penetration_milli, scale_bp);
    let eff_ev = ((i64::from(caste.evasion_bp) * ev_m) / 10_000).clamp(ev_min, ev_max) as u32;
    let eff_kres = (caste.kinetic_resist_bp as i32 + kres_d).clamp(0, kres_max) as u32;
    let eff_tres = (caste.thermal_resist_bp as i32 + tres_d).clamp(0, tres_max) as u32;
    let eff_ew = (base_ew + ew_d).clamp(0, max_ew) as u32;

    FrozenShipSpecs {
        hull_class,
        dry_mass_milli: 120_000,
        wet_mass_milli: 150_000,
        accel_milli: caste.accel_milli,
        delta_v_milli: 9_000,
        armor_milli: eff_armor,
        firepower_milli: eff_fire,
        penetration_milli: eff_pen,
        max_hp_milli: eff_hp,
        reliability_bp: 9_600,
        // Alien biological entity: ZERO human crew!
        crew_nominal: 0,
        crew_min: 0,
        automation_bp: 10_000,
        supply_per_day_milli: 0,
        labor_hours: 0,
        material_bom: BTreeMap::new(),
        estimated_cost: Milli::ZERO,
        max_structural_mass_milli: 250_000,
        power_gen_milli: 80_000,
        power_draw_milli: 60_000,
        heat_gen_milli: 40_000,
        heat_diss_milli: 65_000,
        cargo_cap_milli: 0,
        mining_yield_bp: 0,
        colony_speed_bp: 0,
        screen_bonus_bp: if hull_class.is_small_screen() { 1_200 } else { 0 },
        weapon_doctrine: caste.doctrine.clone(),
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: eff_kin,
        thermal_firepower_milli: eff_thm,
        missile_firepower_milli: eff_mis,
        pd_intercept_milli: eff_pd,
        kinetic_resist_bp: eff_kres,
        thermal_resist_bp: eff_tres,
        evasion_bp: eff_ev,
        ew_power_bp: eff_ew,
        ew_resist_bp: 2_200,
        damage_control_bp: 2_400,
        fleet_cmd_bp: if hull_class.is_capital() { 1_800 } else { 0 },
        burst_rounds: 3,
        sustained_duty_bp: 9_500,
        supply_save_bp: 10_000,
        spec_revision: 1,
        law_epoch: 1,
    }
}

pub fn brood_fleet_caste_counts_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    intensity_bp: u32,
) -> (u32, u32, u32) {
    let clamped = intensity_bp.clamp(2_500, 20_000);
    let r_base = data.i64_at("/crises/void_swarm/brood_counts/rippers_base", 12).max(1) as u32;
    let r_span = data.i64_at("/crises/void_swarm/brood_counts/rippers_span", 6).max(0) as u32;
    let s_base = data.i64_at("/crises/void_swarm/brood_counts/spitters_base", 4).max(1) as u32;
    let s_span = data.i64_at("/crises/void_swarm/brood_counts/spitters_span", 4).max(0) as u32;
    let l_thresh = data
        .i64_at("/crises/void_swarm/brood_counts/leviathan_two_threshold_bp", 8_500)
        .max(0) as u32;
    let rippers = (r_base + (clamped * r_span) / 20_000).clamp(r_base, r_base + r_span);
    let spitters = (s_base + (clamped * s_span) / 20_000).clamp(s_base, s_base + s_span);
    let leviathans = if clamped >= l_thresh { 2 } else { 1 };
    (rippers, spitters, leviathans)
}

/// Caste counts `(rippers, acid_spitters, leviathans)` for a single homogeneous brood fleet.
pub fn brood_fleet_caste_counts(intensity_bp: u32) -> (u32, u32, u32) {
    brood_fleet_caste_counts_for_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        intensity_bp,
    )
}

fn compute_brood_wave_scale_bp(world: &WorldV2, wave_divider: usize) -> i128 {
    let vs = &world.data().void_swarm;
    let intensity_bp = world.governance.void_swarm.intensity_bp.max(1_000) as i128;
    let (r_cnt, s_cnt, l_cnt) =
        brood_fleet_caste_counts_for_data(world.data(), world.governance.void_swarm.intensity_bp);
    let base_r = swarm_rule_i64(
        world,
        "/swarm_castes/ripper/unscaled_composite_power",
        "/crises/void_swarm/castes/ripper/firepower_milli",
        ship_composite_power(&build_bio_caste_specs_for_data(
            world.data(),
            HullClass::Corvette,
            10_000,
            &world.governance.void_swarm.active_strain_id,
        )),
    ) as i128;
    let base_s = swarm_rule_i64(
        world,
        "/swarm_castes/acid_spitter/unscaled_composite_power",
        "/crises/void_swarm/castes/acid_spitter/firepower_milli",
        ship_composite_power(&build_bio_caste_specs_for_data(
            world.data(),
            HullClass::Cruiser,
            10_000,
            &world.governance.void_swarm.active_strain_id,
        )),
    ) as i128;
    let base_l = swarm_rule_i64(
        world,
        "/swarm_castes/leviathan/unscaled_composite_power",
        "/crises/void_swarm/castes/leviathan/firepower_milli",
        ship_composite_power(&build_bio_caste_specs_for_data(
            world.data(),
            HullClass::Battleship,
            10_000,
            &world.governance.void_swarm.active_strain_id,
        )),
    ) as i128;
    let unscaled_wave_power =
        base_r * (r_cnt as i128) + base_s * (s_cnt as i128) + base_l * (l_cnt as i128);

    // Unified composite power basis matching `swarm_director.lua`!
    let power_snap = crate::v2::crisis_budget::evaluate_galactic_composite_power(world);
    let civ_power = (power_snap.active_warship_power as i128)
        .max((power_snap.composite_power as i128) / 2)
        .max(1_200_000);
    let target_ratio_bp = (vs.power_target_ratio_bp as i128).clamp(1_000, 30_000);
    let target_total = (((civ_power * target_ratio_bp) / 10_000) * intensity_bp) / 10_000;
    let target_per_wave = target_total / (wave_divider.max(1) as i128);
    let linear_ratio_bp = ((target_per_wave * 10_000) / unscaled_wave_power.max(1)).max(550) as u128;
    let lanchester_scale_bp = (linear_ratio_bp.saturating_mul(10_000)).isqrt() as i128;
    let floor_bp = (vs.scale_floor_bp as i128).max(500);
    let cap_bp = (vs.scale_cap_bp as i128)
        .max(world.rules_cfg.void_swarm_scale_cap_bp as i128)
        .clamp(floor_bp, 15_000);
    lanchester_scale_bp.clamp(floor_bp, cap_bp)
}

/// Ensure `"void_swarm"` exists in `world.polities` and stays permanently at `DiplomaticState::War`
/// with every living civilized polity during `BroodInvasion`.
pub(crate) fn ensure_void_swarm_polity_and_war_state(world: &mut WorldV2, primary_hive_sys: &str) {
    let cap_planet = world
        .galaxy
        .systems
        .get(primary_hive_sys)
        .and_then(|s| s.planet_ids.first().cloned())
        .unwrap_or_default();

    if !world.polities.contains_key(VOID_SWARM_POLITY_ID) {
        world.polities.insert(
            VOID_SWARM_POLITY_ID.to_string(),
            PolityState {
                id: VOID_SWARM_POLITY_ID.to_string(),
                name: VOID_SWARM_NAME_ZH.to_string(),
                color: VOID_SWARM_COLOR.to_string(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: "void_swarm_hive".into(),
                },
                capital_system_id: primary_hive_sys.to_string(),
                capital_planet_id: cap_planet,
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::ZERO,
                fiscal: Vic3FiscalPolicy::from_data(world.data()),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::ZERO,
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );
    } else if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
        sw.defeated = false;
        if !primary_hive_sys.is_empty() {
            sw.capital_system_id = primary_hive_sys.to_string();
        }
    }

    let other_pids: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| !crate::v2::wild_factions::is_non_civilized_polity(&p.id) && !p.defeated)
        .map(|p| p.id.clone())
        .collect();

    for pid in &other_pids {
        let p_at_war = world
            .polities
            .get(pid)
            .and_then(|p| p.diplomacy.get(VOID_SWARM_POLITY_ID))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        let sw_at_war = world
            .polities
            .get(VOID_SWARM_POLITY_ID)
            .and_then(|sw| sw.diplomacy.get(pid))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        if !p_at_war {
            if let Some(p) = world.polities.get_mut(pid) {
                p.diplomacy.insert(
                    VOID_SWARM_POLITY_ID.to_string(),
                    DiplomaticState::War { war_score_bp: 0 },
                );
            }
        }
        if !sw_at_war {
            if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
                sw.diplomacy.insert(
                    pid.clone(),
                    DiplomaticState::War { war_score_bp: 0 },
                );
            }
        }
    }
}

/// Spawn one uniform biological brood fleet (`噬星第 N 虫巢战群`) at `system_id`.
pub fn spawn_homogeneous_brood_fleet(
    world: &mut WorldV2,
    system_id: &str,
    scale_bp: i128,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let wave_no = world.governance.void_swarm.brood_waves_spawned + 1;
    let (r_cnt, s_cnt, l_cnt) =
        brood_fleet_caste_counts_for_data(world.data(), world.governance.void_swarm.intensity_bp);
    let strain_id = world.governance.void_swarm.active_strain_id.clone();
    let data = world.data();
    let ripper_specs = build_bio_caste_specs_for_data(data, HullClass::Corvette, scale_bp, &strain_id);
    let spitter_specs = build_bio_caste_specs_for_data(data, HullClass::Cruiser, scale_bp, &strain_id);
    let leviathan_specs = build_bio_caste_specs_for_data(data, HullClass::Battleship, scale_bp, &strain_id);

    let fleet_id = world.ids.alloc("flt");
    let mut ship_ids = Vec::with_capacity((r_cnt + s_cnt + l_cnt) as usize);

    for (count, caste_name, bp_id, specs) in [
        (
            r_cnt,
            BIO_CASTE_RIPPER_NAME_ZH,
            BIO_CASTE_RIPPER_BP_ID,
            ripper_specs,
        ),
        (
            s_cnt,
            BIO_CASTE_ACID_SPITTER_NAME_ZH,
            BIO_CASTE_ACID_SPITTER_BP_ID,
            spitter_specs,
        ),
        (
            l_cnt,
            BIO_CASTE_LEVIATHAN_NAME_ZH,
            BIO_CASTE_LEVIATHAN_BP_ID,
            leviathan_specs,
        ),
    ] {
        for idx in 1..=count {
            let ship_id = world.ids.alloc("shp");
            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: format!("{caste_name}·W{wave_no}-{idx:02}"),
                owner: OwnerId::Polity(VOID_SWARM_POLITY_ID.to_string()),
                blueprint_id: bp_id.to_string(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs: specs.clone(),
                crew_assigned: 0,
                training_bp: 10_500,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(system_id.to_string()),
                fleet_id: Some(fleet_id.clone()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })?;
            // Register living 3D anatomical cutaway state strictly on Cruiser (Medium 18c) & Battleship (Capital 36c) Bio-Leviathans!
            // Small Ripper Corvettes remain unboardable (`0` overhead).
            if let Some(chassis) = match specs.hull_class {
                HullClass::Cruiser => Some(crate::v2::ship_blocks::BlockChassisTier::Medium),
                HullClass::Battleship => Some(crate::v2::ship_blocks::BlockChassisTier::Capital),
                _ => None,
            } {
                let seed = crate::v2::ship::alien_hulls::alien_hull_seed(
                    &world.map_seed,
                    &ship_id,
                    crate::v2::ship::HullArchitectureStyle::VoidOrganism,
                );
                let rt = crate::v2::ship::init_alien_ship_deck_runtime_with_data(
                    &rules_data, &rules_luts,
                    crate::v2::ship::HullArchitectureStyle::VoidOrganism,
                    chassis,
                    seed,
                    0,
                    BTreeMap::new(),
                );
                world.assets.ship_deck_states.insert(ship_id.clone(), rt);
            }
            ship_ids.push(ship_id);
        }
    }

    let fleet_name = format!("噬星第 {wave_no} 虫巢战群");
    if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
        sw.fleets.insert(
            fleet_id.clone(),
            FleetV2 {
                id: fleet_id.clone(),
                name: fleet_name,
                owner_polity: VOID_SWARM_POLITY_ID.to_string(),
                owner_house: None,
                system_id: system_id.to_string(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids,
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 0,
            },
        );
    }

    world.governance.void_swarm.brood_waves_spawned = wave_no;
    world.governance.void_swarm.total_waves_all_cycles = world
        .governance
        .void_swarm
        .total_waves_all_cycles
        .saturating_add(1);
    let cur_power = current_void_swarm_fleet_power(world);
    if cur_power > world.governance.void_swarm.peak_swarm_power {
        world.governance.void_swarm.peak_swarm_power = cur_power;
    }

    Ok(fleet_id)
}

fn reveal_systems_to_all_civilizations(world: &mut WorldV2, sys_ids: &[SystemId]) {
    let civ_pids: Vec<PolityId> = world
        .polities
        .keys()
        .filter(|pid| pid.as_str() != VOID_SWARM_POLITY_ID)
        .cloned()
        .collect();
    for sid in sys_ids {
        if let Some(sys) = world.galaxy.systems.get_mut(sid) {
            for pid in &civ_pids {
                sys.surveyed_by.insert(pid.clone());
            }
        }
    }
}

fn trigger_subspace_tremors(world: &mut WorldV2) -> Vec<String> {
    let breach_systems = if world.governance.void_swarm.tremor_system_ids.is_empty() {
        select_outer_rim_breach_systems(world)
    } else {
        world.governance.void_swarm.tremor_system_ids.clone()
    };
    if breach_systems.is_empty() {
        return Vec::new();
    }
    reveal_systems_to_all_civilizations(world, &breach_systems);
    let names: Vec<String> = breach_systems
        .iter()
        .map(|sid| {
            world
                .galaxy
                .systems
                .get(sid)
                .map(|s| format!("{}({sid})", s.name))
                .unwrap_or_else(|| sid.clone())
        })
        .collect();
    world.governance.void_swarm.tremor_system_ids = breach_systems;
    world.governance.void_swarm.stage = VoidSwarmStage::SubspaceTremors;

    vec![format!(
        "【深空引力震颤预警】外环边缘星系 [{}] 侦测到超高频生物亚空间脉冲！深空噬星虫潮预计将在 {} 个月内破界涌入，请全星区文明尽速战备联防！",
        names.join("、"),
        world
            .governance
            .void_swarm
            .trigger_month
            .saturating_sub(world.clock.month_index())
            .max(1)
    )]
}

fn trigger_brood_invasion(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if world.governance.void_swarm.tremor_system_ids.is_empty() {
        world.governance.void_swarm.tremor_system_ids = select_outer_rim_breach_systems(world);
    }
    let breach_systems = world.governance.void_swarm.tremor_system_ids.clone();
    if breach_systems.is_empty() {
        return Ok(Vec::new());
    }

    reveal_systems_to_all_civilizations(world, &breach_systems);
    let primary_hive = breach_systems[0].clone();
    ensure_void_swarm_polity_and_war_state(world, &primary_hive);

    let wave_bio_cost = world.data().void_swarm.brood_wave_biomass_cost.max(100) as i128;
    let intensity_bp = world.governance.void_swarm.intensity_bp as i128;
    let init_biomass = ((((wave_bio_cost * 9) / 10) * intensity_bp) / 10_000)
        .clamp(700.min(wave_bio_cost), (wave_bio_cost - 80).max(1)) as i64;
    world.governance.void_swarm.stage = VoidSwarmStage::BroodInvasion;
    world.governance.void_swarm.hive_biomass_units = init_biomass;

    let scale_bp = if world.governance.void_swarm.dynamic_scale_bp >= 1_200 {
        world.governance.void_swarm.dynamic_scale_bp as i128
    } else {
        compute_brood_wave_scale_bp(world, breach_systems.len())
    };
    if world.governance.void_swarm.cycle_count == 0 {
        world.governance.void_swarm.cycle_count = 1;
    }
    let mut sys_labels = Vec::new();

    for sid in &breach_systems {
        world.governance.void_swarm.hive_system_ids.insert(sid.clone());
        let human_defenders_present = world
            .polities
            .values()
            .filter(|p| p.id != VOID_SWARM_POLITY_ID && !p.defeated)
            .flat_map(|p| p.fleets.values())
            .any(|f| f.system_id == *sid && !f.ship_ids.is_empty());

        if let Some(sys) = world.galaxy.systems.get_mut(sid) {
            sys_labels.push(format!("{}({sid})", sys.name));
            if sys.owner_polity.is_none() {
                sys.owner_polity = Some(VOID_SWARM_POLITY_ID.to_string());
                sys.occupied_by = None;
                sys.orbital_control_by = None;
                sys.starbase_hp = sys.starbase_max_hp.max(450_000);
            } else if !human_defenders_present {
                sys.occupied_by = Some(VOID_SWARM_POLITY_ID.to_string());
                sys.orbital_control_by = Some(VOID_SWARM_POLITY_ID.to_string());
                sys.starbase_hp = 0;
            }
        }
        spawn_homogeneous_brood_fleet(world, sid, scale_bp)?;
    }
    world.governance.void_swarm.last_wave_spawn_day = world.clock.day;

    let (r_cnt, s_cnt, l_cnt) =
        brood_fleet_caste_counts_for_data(world.data(), world.governance.void_swarm.intensity_bp);
    Ok(vec![format!(
        "【深空噬星虫潮全面入侵】「{VOID_SWARM_NAME_ZH}」自外环突破口 [{}] 破界涌入！首批孵化 {} 支同构虫巢战群（每群编组 {} 噬星撕裂战虫 + {} 酸蚀喷吐巨虫 + {} 利维坦母巢巨兽）！",
        sys_labels.join("、"),
        breach_systems.len(),
        r_cnt,
        s_cnt,
        l_cnt
    )])
}

fn count_active_swarm_ships_in_system(world: &WorldV2, sys_id: &str) -> usize {
    let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) else {
        return 0;
    };
    sw.fleets
        .values()
        .filter(|f| f.system_id == sys_id && f.travel_days_left == 0)
        .flat_map(|f| f.ship_ids.iter())
        .filter(|sid| world.assets.ships.get(*sid).is_some_and(|s| s.hp_milli > 0))
        .count()
}

fn count_total_active_swarm_ships(world: &WorldV2) -> usize {
    world
        .assets
        .ships
        .values()
        .filter(|s| s.hp_milli > 0 && is_void_swarm_owner(&s.owner))
        .count()
}

fn any_civilized_ships_in_system(world: &WorldV2, sys_id: &str) -> bool {
    world
        .polities
        .values()
        .filter(|p| !crate::v2::wild_factions::is_non_civilized_polity(&p.id) && !p.defeated)
        .flat_map(|p| p.fleets.values())
        .filter(|f| f.system_id == sys_id && f.travel_days_left == 0)
        .flat_map(|f| f.ship_ids.iter())
        .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0))
}

fn collect_stationary_swarm_ships_by_system<'a>(world: &'a WorldV2) -> BTreeMap<&'a str, usize> {
    let mut map: BTreeMap<&'a str, usize> = BTreeMap::new();
    let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) else {
        return map;
    };
    for f in sw.fleets.values() {
        if f.travel_days_left != 0 || f.ship_ids.is_empty() {
            continue;
        }
        let alive = f
            .ship_ids
            .iter()
            .filter(|sid| world.assets.ships.get(*sid).is_some_and(|s| s.hp_milli > 0))
            .count();
        if alive > 0 {
            *map.entry(f.system_id.as_str()).or_insert(0) += alive;
        }
    }
    map
}

fn collect_civilized_fleet_system_sets<'a>(
    world: &'a WorldV2,
) -> (BTreeSet<&'a str>, BTreeSet<&'a str>) {
    let mut civ_ship_systems: BTreeSet<&'a str> = BTreeSet::new();
    let mut civ_warship_systems: BTreeSet<&'a str> = BTreeSet::new();
    for p in world.polities.values() {
        if crate::v2::wild_factions::is_non_civilized_polity(&p.id) || p.defeated {
            continue;
        }
        for f in p.fleets.values() {
            if f.travel_days_left != 0 || f.ship_ids.is_empty() {
                continue;
            }
            let sys_id = f.system_id.as_str();
            let already_has_ship = civ_ship_systems.contains(sys_id);
            let already_has_warship = civ_warship_systems.contains(sys_id);
            if already_has_ship && already_has_warship {
                continue;
            }
            for sid in &f.ship_ids {
                let Some(s) = world.assets.ships.get(sid) else {
                    continue;
                };
                if s.hp_milli <= 0 {
                    continue;
                }
                civ_ship_systems.insert(sys_id);
                if military::is_warship(s.specs.hull_class) && s.crew_assigned >= s.specs.crew_min {
                    civ_warship_systems.insert(sys_id);
                    break;
                }
                if already_has_warship {
                    break;
                }
            }
        }
    }
    (civ_ship_systems, civ_warship_systems)
}

/// Immediately flip undefended zero-HP human systems holding stationary active Swarm brood fleets
/// to `occupied_by = Some(VOID_SWARM_POLITY_ID)` so Cycle-2+ swarms never stall on `sb_hp == 0, occ == None`.
fn claim_undefended_zero_hp_swarm_systems(world: &mut WorldV2) {
    let to_claim: Vec<SystemId> = {
        let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) else {
            return;
        };
        let active_battle_sys: BTreeSet<&str> =
            world.battles.iter().map(|b| b.system_id.as_str()).collect();
        let swarm_sys_ids: BTreeSet<&str> = sw
            .fleets
            .values()
            .filter(|f| {
                f.travel_days_left == 0
                    && !active_battle_sys.contains(f.system_id.as_str())
                    && f.ship_ids
                        .iter()
                        .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0))
            })
            .map(|f| f.system_id.as_str())
            .collect();
        if swarm_sys_ids.is_empty() {
            return;
        }
        let (_, civ_warship_systems) = collect_civilized_fleet_system_sets(world);
        swarm_sys_ids
            .into_iter()
            .filter(|&sid| {
                world.galaxy.systems.get(sid).is_some_and(|sys| {
                    sys.starbase_hp == 0
                        && sys.occupied_by.as_deref() != Some(VOID_SWARM_POLITY_ID)
                        && sys.owner_polity.as_deref().is_some_and(|o| {
                            !crate::v2::wild_factions::is_non_civilized_polity(o)
                                && world.polities.get(o).is_some_and(|p| !p.defeated)
                                && military::polities_at_war(world, VOID_SWARM_POLITY_ID, o)
                        })
                }) && !civ_warship_systems.contains(sid)
            })
            .map(str::to_string)
            .collect()
    };

    for sid in to_claim {
        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
            sys.occupied_by = Some(VOID_SWARM_POLITY_ID.to_string());
            sys.orbital_control_by = Some(VOID_SWARM_POLITY_ID.to_string());
        }
    }
}

/// Harvest real planetary `food` / `minerals` stocks and civilian surface population (`1 pop = 10 persons`
/// lockstep) on swarm-occupied systems, converting harvested matter into `hive_biomass_units`.
fn harvest_infested_planets_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let candidate_systems: Vec<(SystemId, usize, bool)> = {
        let swarm_stationary_ships_by_sys = collect_stationary_swarm_ships_by_system(world);
        let (civ_ship_systems, _) = collect_civilized_fleet_system_sets(world);
        world
            .galaxy
            .systems
            .iter()
            .filter(|(sid, s)| {
                s.occupied_by.as_deref() == Some(VOID_SWARM_POLITY_ID)
                    || s.owner_polity.as_deref() == Some(VOID_SWARM_POLITY_ID)
                    || world.governance.void_swarm.hive_system_ids.contains(*sid)
            })
            .map(|(sid, _)| {
                let s_key = sid.as_str();
                (
                    sid.clone(),
                    swarm_stationary_ships_by_sys.get(s_key).copied().unwrap_or(0),
                    civ_ship_systems.contains(s_key),
                )
            })
            .collect()
    };
    if candidate_systems.is_empty() {
        return Ok(notes);
    }

    let stock_take_milli = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/stock_daily_take_milli",
        "/crises/void_swarm/harvest_and_metabolism/stock_daily_take_milli",
        15_000,
    )
    .max(1_000);
    let bio_per_stock = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/biomass_per_stock_unit",
        "/crises/void_swarm/harvest_and_metabolism/biomass_per_stock_unit",
        2,
    )
    .max(1) as i128;
    let pop_bite_base = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/pop_bite_base",
        "/crises/void_swarm/harvest_and_metabolism/pop_bite_base",
        4,
    )
    .max(1);
    let pop_bite_div = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/pop_bite_ships_div",
        "/crises/void_swarm/harvest_and_metabolism/pop_bite_ships_div",
        3,
    )
    .max(1);
    let pop_bite_max = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/pop_bite_max",
        "/crises/void_swarm/harvest_and_metabolism/pop_bite_max",
        24,
    )
    .max(pop_bite_base);
    let pop_pct_div = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/pop_pct_div",
        "/crises/void_swarm/harvest_and_metabolism/pop_pct_div",
        180,
    )
    .max(1);
    let stab_hit_bp = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/stability_hit_bp",
        "/crises/void_swarm/harvest_and_metabolism/stability_hit_bp",
        150,
    )
    .max(0) as i32;
    let bio_per_pop = swarm_rule_i64(
        world,
        "/swarm_daily/harvest/biomass_per_pop",
        "/crises/void_swarm/harvest_and_metabolism/biomass_per_pop",
        3,
    )
    .max(1);

    for (sid, swarm_ships_here, human_ships_here) in candidate_systems {
        let (owner_opt, occ_opt, planet_ids, sys_name) = {
            let s = &world.galaxy.systems[&sid];
            (
                s.owner_polity.clone(),
                s.occupied_by.clone(),
                s.planet_ids.clone(),
                s.name.clone(),
            )
        };

        let swarm_controls = (occ_opt.as_deref() == Some(VOID_SWARM_POLITY_ID)
            || owner_opt.as_deref() == Some(VOID_SWARM_POLITY_ID))
            && (swarm_ships_here > 0 || !human_ships_here);

        if !swarm_controls {
            // Check if a previously infested hive node has been cleared & liberated by civilized fleets!
            if world.governance.void_swarm.hive_system_ids.contains(&sid)
                && swarm_ships_here == 0
                && (human_ships_here
                    || (occ_opt.as_deref() != Some(VOID_SWARM_POLITY_ID)
                        && owner_opt.as_deref() != Some(VOID_SWARM_POLITY_ID)))
            {
                world.governance.void_swarm.hive_system_ids.remove(&sid);
                if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                    if sys.owner_polity.as_deref() == Some(VOID_SWARM_POLITY_ID) {
                        sys.owner_polity = None;
                        sys.starbase_hp = 0;
                    }
                    if sys.occupied_by.as_deref() == Some(VOID_SWARM_POLITY_ID) {
                        sys.occupied_by = None;
                    }
                    if sys.orbital_control_by.as_deref() == Some(VOID_SWARM_POLITY_ID) {
                        sys.orbital_control_by = None;
                    }
                }
                notes.push(format!(
                    "【焚毁噬星母巢】联军舰队成功肃清 {sys_name}({sid}) 的虫群孢子母巢节点！"
                ));
            }
            continue;
        }

        // System is controlled by Void Swarm -> register active hive node!
        world
            .governance
            .void_swarm
            .hive_system_ids
            .insert(sid.clone());

        if swarm_ships_here == 0 {
            continue;
        }

        // 1. Harvest real `food` and `minerals` stocks from local market / depot (0 mCr SFC mutation!).
        if let Some(ref human_pid) =
            owner_opt.filter(|p| !crate::v2::wild_factions::is_non_civilized_polity(p))
        {
            for res in ["food", "minerals"] {
                let item = ItemKey::resource(res);
                for (stk_owner, stk_loc) in [
                    (
                        OwnerId::Market(human_pid.clone()),
                        LocationId::System(sid.clone()),
                    ),
                    (
                        OwnerId::Polity(human_pid.clone()),
                        LocationId::Depot(sid.clone()),
                    ),
                ] {
                    let avail = world.assets.stock(&stk_owner, &stk_loc, &item, None);
                    let take = avail.min(Milli(stock_take_milli));
                    if take > Milli::ZERO {
                        world
                            .assets
                            .remove_stock(&stk_owner, &stk_loc, &item, None, take)?;
                        let gained = ((take.raw() as i128 * bio_per_stock) / 1_000).max(1) as i64;
                        world.governance.void_swarm.hive_biomass_units = world
                            .governance
                            .void_swarm
                            .hive_biomass_units
                            .saturating_add(gained);
                    }
                }
            }
        }

        // 2. Devour civilian surface biomass in strict `1 pop = PERSONS_PER_POP (10 persons)` lockstep!
        for pl_id in planet_ids {
            let Some((pl_owner, pl_stage, pl_name)) =
                world.galaxy.planets.get(&pl_id).and_then(|p| {
                    let own = p.owner_polity.clone()?;
                    if own == VOID_SWARM_POLITY_ID {
                        return None;
                    }
                    Some((own, p.stage, p.name.clone()))
                })
            else {
                continue;
            };
            if !matches!(
                pl_stage,
                ColonizationStage::Operational | ColonizationStage::Colony { .. }
            ) {
                continue;
            }

            let base_pop_bite: i64 =
                (pop_bite_base + (swarm_ships_here as i64) / pop_bite_div).clamp(pop_bite_base, pop_bite_max);
            let mut persons_devoured: i64 = 0;
            let mut delta_pop: i64 = 0;
            let mut surface_stripped = false;

            if let Some(pol) = world.polities.get_mut(&pl_owner) {
                if let Some(pool) = pol.pop_pools.get_mut(&pl_id) {
                    let avail_whole_pops = pool.civilian_persons / PERSONS_PER_POP;
                    let pct_bite: i64 = (avail_whole_pops / pop_pct_div).clamp(0, 5_000);
                    let daily_pop_bite = base_pop_bite.max(pct_bite);
                    let take_pops = avail_whole_pops.min(daily_pop_bite);
                    if take_pops > 0 {
                        let prev_total = pool.total_persons();
                        let eat_persons = take_pops * PERSONS_PER_POP;
                        pool.civilian_persons -= eat_persons;
                        let next_total = pool.total_persons();
                        delta_pop = prev_total.div_euclid(PERSONS_PER_POP)
                            - next_total.div_euclid(PERSONS_PER_POP);
                        persons_devoured = eat_persons;
                    } else if pool.civilian_persons > 0
                        && pool.training_persons == 0
                        && pool.naval_reserve_persons == 0
                        && pool.demob_persons == 0
                        && pool.assigned_ship_persons == 0
                    {
                        let prev_total = pool.total_persons();
                        let eat_persons = pool.civilian_persons;
                        pool.civilian_persons = 0;
                        let next_total = pool.total_persons();
                        delta_pop = prev_total.div_euclid(PERSONS_PER_POP)
                            - next_total.div_euclid(PERSONS_PER_POP);
                        persons_devoured = eat_persons;
                    }
                    surface_stripped = pool.civilian_persons < PERSONS_PER_POP;
                }
            }

            if delta_pop > 0 {
                if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                    pl.population = (pl.population - delta_pop).max(0);
                    pl.stability_bp = (pl.stability_bp - stab_hit_bp).max(0);
                }
            }
            if persons_devoured > 0 {
                super::policy::record_casualties(world, &pl_owner, &pl_id, persons_devoured);
                let bio_pops = (persons_devoured / PERSONS_PER_POP)
                    .min(base_pop_bite)
                    .max(1);
                let bio_gain = bio_pops * bio_per_pop;
                world.governance.void_swarm.hive_biomass_units = world
                    .governance
                    .void_swarm
                    .hive_biomass_units
                    .saturating_add(bio_gain);
            }
            if surface_stripped
                && persons_devoured > 0
                && !world
                    .governance
                    .void_swarm
                    .devoured_planet_ids
                    .contains(&pl_id)
            {
                let rec_months = world.data().void_swarm.devoured_planet_recovery_months;
                let recover_at = world.clock.month_index().saturating_add(rec_months.max(12));
                world
                    .governance
                    .void_swarm
                    .devoured_planet_ids
                    .insert(pl_id.clone());
                world
                    .governance
                    .void_swarm
                    .devoured_planet_recovery_month
                    .insert(pl_id.clone(), recover_at);
                world.governance.void_swarm.planets_devoured += 1;
                notes.push(format!(
                    "【殖民星遭虫潮吞噬】{sys_name} 星系「{pl_name}」地表生态与平民生物质遭噬星母巢吞噬殆尽，化为外环虫巢孵化温床！"
                ));
            }
        }
    }

    Ok(notes)
}

fn build_swarm_prey_and_owned_system_sets<'a>(
    world: &'a WorldV2,
    stationary_swarm_ships_by_sys: &BTreeMap<&'a str, usize>,
) -> (BTreeSet<&'a str>, BTreeSet<&'a str>, BTreeSet<&'a str>) {
    let alive_civ_polities: BTreeSet<&'a str> = world
        .polities
        .values()
        .filter(|p| !crate::v2::wild_factions::is_non_civilized_polity(&p.id) && !p.defeated)
        .map(|p| p.id.as_str())
        .collect();
    let mut prey_planet_systems: BTreeSet<&'a str> = BTreeSet::new();
    let mut unharvested_hive_systems: BTreeSet<&'a str> = BTreeSet::new();
    let mut fallback_owned_systems: BTreeSet<&'a str> = BTreeSet::new();
    for (sid, sys) in &world.galaxy.systems {
        let not_swarm_occupied = sys.occupied_by.as_deref() != Some(VOID_SWARM_POLITY_ID)
            && sys.owner_polity.as_deref() != Some(VOID_SWARM_POLITY_ID);
        let owner_alive = sys
            .owner_polity
            .as_deref()
            .is_some_and(|o| alive_civ_polities.contains(o));
        let has_prey = sys.planet_ids.iter().any(|pl_id| {
            world.galaxy.planets.get(pl_id).is_some_and(|pl| {
                let Some(ref pl_own) = pl.owner_polity else {
                    return false;
                };
                if !alive_civ_polities.contains(pl_own.as_str())
                    || !matches!(
                        pl.stage,
                        ColonizationStage::Operational | ColonizationStage::Colony { .. }
                    )
                {
                    return false;
                }
                let has_civ_persons = world
                    .polities
                    .get(pl_own)
                    .and_then(|p| p.pop_pools.get(pl_id))
                    .is_some_and(|pool| pool.civilian_persons >= PERSONS_PER_POP);
                pl.population > 0 || has_civ_persons
            })
        });
        if not_swarm_occupied && owner_alive {
            fallback_owned_systems.insert(sid.as_str());
            if has_prey {
                prey_planet_systems.insert(sid.as_str());
            }
        } else if has_prey
            && stationary_swarm_ships_by_sys
                .get(sid.as_str())
                .copied()
                .unwrap_or(0)
                == 0
        {
            // Prevent "paint-and-freeze": systems previously tagged occupied_by=void_swarm that still
            // hold undevoured civilian populations and have 0 stationary feeder ships remain active prey!
            unharvested_hive_systems.insert(sid.as_str());
        }
    }
    (
        prey_planet_systems,
        unharvested_hive_systems,
        fallback_owned_systems,
    )
}

/// Shortest BFS hyperlane path from `start_sys` to the nearest non-infested civilized target system,
/// fanning brood waves across distinct targets before stacking, and sweeping undevoured occupied hives.
fn find_nearest_swarm_target_system<'a>(
    world: &'a WorldV2,
    start_sys: &'a str,
    assigned_per_target: &BTreeMap<&'a str, usize>,
    civ_ship_systems: &BTreeSet<&'a str>,
    prey_planet_systems: &BTreeSet<&'a str>,
    unharvested_hive_systems: &BTreeSet<&'a str>,
    fallback_owned_systems: &BTreeSet<&'a str>,
    max_fleets_undefended: usize,
    max_fleets_defended: usize,
) -> Option<&'a str> {
    if !world.galaxy.systems.contains_key(start_sys) {
        return None;
    }

    // Priority 1: Systems with operational/colonizing non-swarm planets NOT yet occupied by Void Swarm,
    //             or systems currently holding civilized warships.
    // Priority 2: Already-infested systems that still have living civilian populations and 0 feeder ships.
    let mut visited: BTreeSet<&'a str> = BTreeSet::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    let mut nbrs_buf: Vec<&'a str> = Vec::with_capacity(8);
    visited.insert(start_sys);
    queue.push_back(start_sys);

    let mut secondary_unharvested: Option<&'a str> = None;
    let mut saturated_prey_fallback: Option<&'a str> = None;
    let mut saturated_secondary_fallback: Option<&'a str> = None;
    let mut fallback_owned: Option<&'a str> = None;

    while let Some(cur) = queue.pop_front() {
        let Some(sys) = world.galaxy.systems.get(cur) else {
            continue;
        };
        if cur != start_sys {
            let has_prey_planet = prey_planet_systems.contains(cur);
            let has_enemy_fleet = civ_ship_systems.contains(cur);
            let assigned = assigned_per_target.get(cur).copied().unwrap_or(0);
            if has_prey_planet || has_enemy_fleet {
                let cap = if has_enemy_fleet {
                    max_fleets_defended
                } else {
                    max_fleets_undefended
                };
                if assigned < cap {
                    return Some(cur);
                } else if saturated_prey_fallback.is_none() {
                    saturated_prey_fallback = Some(cur);
                }
            } else if unharvested_hive_systems.contains(cur) {
                if assigned < max_fleets_undefended {
                    if secondary_unharvested.is_none() {
                        secondary_unharvested = Some(cur);
                    }
                } else if saturated_secondary_fallback.is_none() {
                    saturated_secondary_fallback = Some(cur);
                }
            }
            if fallback_owned.is_none() && fallback_owned_systems.contains(cur) {
                fallback_owned = Some(cur);
            }
        }
        nbrs_buf.clear();
        nbrs_buf.extend(sys.neighbors.iter().map(String::as_str));
        nbrs_buf.sort_unstable();
        for &nb in &nbrs_buf {
            if visited.insert(nb) {
                queue.push_back(nb);
            }
        }
    }

    secondary_unharvested
        .or(saturated_prey_fallback)
        .or(saturated_secondary_fallback)
        .or(fallback_owned)
}

fn can_swarm_fleet_launch(world: &WorldV2, fleet: &FleetV2, dest: &str) -> bool {
    if fleet.ship_ids.is_empty() || !world.galaxy.systems.contains_key(dest) {
        return false;
    }
    let dest_is_friendly_port = world.galaxy.systems.get(dest).is_some_and(|s| {
        s.occupied_by.is_none()
            && s.orbital_control_by
                .as_deref()
                .is_none_or(|orb| orb == VOID_SWARM_POLITY_ID)
            && s.owner_polity.as_deref().is_some_and(|op| {
                op == VOID_SWARM_POLITY_ID
                    || (!crate::v2::wild_factions::is_non_civilized_polity(op)
                        && world
                            .polities
                            .get(VOID_SWARM_POLITY_ID)
                            .and_then(|p| p.diplomacy.get(op))
                            .is_some_and(|d| matches!(d, DiplomaticState::TradePact)))
            })
    });
    let mut ready_count = 0usize;
    for sid in &fleet.ship_ids {
        let Some(ship) = world.assets.ships.get(sid) else {
            return false;
        };
        if military::is_warship(ship.specs.hull_class) && ship.crew_assigned < ship.specs.crew_min {
            continue;
        }
        if ship.fuel_ratio_bp == 0 && !dest_is_friendly_port {
            return false;
        }
        ready_count += 1;
    }
    ready_count > 0
}

/// Dispatch idle `"void_swarm"` brood fleets toward adjacent/nearest civilized systems.
fn dispatch_idle_brood_fleets_day(world: &mut WorldV2) {
    let planned_moves: Vec<(String, String)> = {
        let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) else {
            return;
        };
        let active_battle_sys: BTreeSet<&str> =
            world.battles.iter().map(|b| b.system_id.as_str()).collect();
        let idle_fleets: Vec<&FleetV2> = sw
            .fleets
            .values()
            .filter(|f| {
                f.route.is_empty()
                    && f.travel_days_left == 0
                    && !f.ship_ids.is_empty()
                    && !active_battle_sys.contains(f.system_id.as_str())
            })
            .collect();
        if idle_fleets.is_empty() {
            return;
        }

        let mut assigned_per_target: BTreeMap<&str, usize> = BTreeMap::new();
        for f in sw.fleets.values() {
            if !f.ship_ids.is_empty() {
                if let Some(dest) = f.route.last() {
                    *assigned_per_target.entry(dest.as_str()).or_insert(0) += 1;
                } else if active_battle_sys.contains(f.system_id.as_str()) {
                    *assigned_per_target.entry(f.system_id.as_str()).or_insert(0) += 1;
                }
            }
        }

        // Count stationary swarm fleets per system so 1 feeder fleet can finish sieging/harvesting
        // an active planet while extra replicated brood fleets immediately push outward!
        let mut stationary_per_sys: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &idle_fleets {
            *stationary_per_sys.entry(f.system_id.as_str()).or_insert(0) += 1;
        }
        let stationary_ships_by_sys = collect_stationary_swarm_ships_by_system(world);

        let (civ_ship_systems, civ_warship_systems) = collect_civilized_fleet_system_sets(world);
        let mut prey_and_owned_cache: Option<(
            BTreeSet<&str>,
            BTreeSet<&str>,
            BTreeSet<&str>,
        )> = None;
        let feeder_min_pops = swarm_rule_i64(
            world,
            "/swarm_daily/harvest/feeder_stay_min_pops",
            "/crises/void_swarm/harvest_and_metabolism/feeder_stay_min_pops",
            1,
        )
        .max(1);
        let max_fleets_undefended = swarm_rule_i64(
            world,
            "/swarm_daily/brood_routing/max_fleets_per_undefended_prey",
            "/crises/void_swarm/brood_routing/max_fleets_per_undefended_prey",
            1,
        )
        .max(1) as usize;
        let max_fleets_defended = swarm_rule_i64(
            world,
            "/swarm_daily/brood_routing/max_fleets_per_defended_target",
            "/crises/void_swarm/brood_routing/max_fleets_per_defended_target",
            2,
        )
        .max(max_fleets_undefended as i64) as usize;

        let mut moves: Vec<(String, String)> = Vec::new();
        for fleet in idle_fleets {
            let cur_sys = fleet.system_id.as_str();
            let Some(sys) = world.galaxy.systems.get(cur_sys) else {
                continue;
            };
            // If sieging an active (non-defeated!) hostile human starbase not yet occupied, stay until
            // starbase falls to 0 HP (or remaining defenders are cleared); never deadlock on `sb_hp == 0`!
            let needs_siege = sys
                .owner_polity
                .as_deref()
                .is_some_and(|o| {
                    !crate::v2::wild_factions::is_non_civilized_polity(o)
                        && world.polities.get(o).is_some_and(|p| !p.defeated)
                        && military::polities_at_war(world, VOID_SWARM_POLITY_ID, o)
                })
                && (sys.starbase_hp > 0
                    || (sys.occupied_by.as_deref() != Some(VOID_SWARM_POLITY_ID)
                        && civ_warship_systems.contains(cur_sys)));
            if needs_siege {
                *assigned_per_target.entry(cur_sys).or_insert(0) += 1;
                continue;
            }

            let rich_biomass_here = sys.planet_ids.iter().any(|pl_id| {
                world.galaxy.planets.get(pl_id).is_some_and(|pl| {
                    let Some(ref own) = pl.owner_polity else {
                        return false;
                    };
                    if crate::v2::wild_factions::is_non_civilized_polity(own)
                        || world.polities.get(own).is_none_or(|p| p.defeated)
                    {
                        return false;
                    }
                    world
                        .polities
                        .get(own)
                        .and_then(|p| p.pop_pools.get(pl_id))
                        .is_some_and(|pool| {
                            pool.civilian_persons >= feeder_min_pops * PERSONS_PER_POP
                        })
                })
            });
            let count_here = stationary_per_sys.get(cur_sys).copied().unwrap_or(1);
            if rich_biomass_here && count_here <= 1 {
                *assigned_per_target.entry(cur_sys).or_insert(0) += 1;
                continue;
            }
            if rich_biomass_here {
                if let Some(c) = stationary_per_sys.get_mut(cur_sys) {
                    *c = c.saturating_sub(1);
                }
            }

            let (prey_planet_systems, unharvested_hive_systems, fallback_owned_systems) =
                prey_and_owned_cache.get_or_insert_with(|| {
                    build_swarm_prey_and_owned_system_sets(world, &stationary_ships_by_sys)
                });
            if let Some(dest) = find_nearest_swarm_target_system(
                world,
                cur_sys,
                &assigned_per_target,
                &civ_ship_systems,
                prey_planet_systems,
                unharvested_hive_systems,
                fallback_owned_systems,
                max_fleets_undefended,
                max_fleets_defended,
            ) {
                if can_swarm_fleet_launch(world, fleet, dest) {
                    *assigned_per_target.entry(dest).or_insert(0) += 1;
                    moves.push((fleet.id.clone(), dest.to_string()));
                } else {
                    *assigned_per_target.entry(cur_sys).or_insert(0) += 1;
                }
            } else {
                *assigned_per_target.entry(cur_sys).or_insert(0) += 1;
            }
        }
        moves
    };

    for (fid, dest) in planned_moves {
        let _ = military::move_fleet(world, VOID_SWARM_POLITY_ID, &fid, &dest);
    }
}

/// Spawn fresh homogeneous brood fleets at active `hive_system_ids` whenever harvested
/// `hive_biomass_units >= world.data().void_swarm.brood_wave_biomass_cost` and cooldown has elapsed.
fn try_replicate_brood_waves_from_biomass(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    if world.governance.void_swarm.stage != VoidSwarmStage::BroodInvasion {
        return Ok(notes);
    }
    let base_cooldown = u64::from(world.rules_cfg.void_swarm_wave_cooldown_days);
    let act1_thresh = swarm_rule_i64(
        world,
        "/swarm_daily/replication_pacing/act1_intel_threshold_bp",
        "/crises/void_swarm/replication_pacing/act1_intel_threshold_bp",
        4_000,
    )
    .max(0) as u32;
    let act1_cd_pct = swarm_rule_i64(
        world,
        "/swarm_daily/replication_pacing/act1_cooldown_pct",
        "/crises/void_swarm/replication_pacing/act1_cooldown_pct",
        60,
    )
    .clamp(10, 100) as u64;
    let double_thresh = swarm_rule_i64(
        world,
        "/swarm_daily/replication_pacing/double_spawn_intel_threshold_bp",
        "/crises/void_swarm/replication_pacing/double_spawn_intel_threshold_bp",
        6_500,
    )
    .max(0) as u32;

    let cooldown = if world.governance.void_swarm.weakness_intel_bp < act1_thresh {
        (base_cooldown * act1_cd_pct) / 100
    } else {
        base_cooldown
    };
    if world.governance.void_swarm.last_wave_spawn_day > 0
        && world.clock.day
            < world
                .governance
                .void_swarm
                .last_wave_spawn_day
                .saturating_add(cooldown)
    {
        return Ok(Vec::new());
    }
    let wave_bio_cost = world.data().void_swarm.brood_wave_biomass_cost.max(100);
    let max_active_ships = world.data().void_swarm.max_active_ships.max(20) as usize;
    let max_total_waves = world.data().void_swarm.max_waves_per_cycle.max(1);
    if world.governance.void_swarm.hive_biomass_units < wave_bio_cost {
        return Ok(notes);
    }

    let hive_list: Vec<SystemId> = world
        .governance
        .void_swarm
        .hive_system_ids
        .iter()
        .cloned()
        .collect();
    if hive_list.is_empty() {
        return Ok(notes);
    }

    let (r_cnt, s_cnt, l_cnt) =
        brood_fleet_caste_counts_for_data(world.data(), world.governance.void_swarm.intensity_bp);
    let wave_ships = (r_cnt + s_cnt + l_cnt) as usize;
    let mut active_ships = count_total_active_swarm_ships(world);
    if active_ships + wave_ships > max_active_ships
        || world.governance.void_swarm.brood_waves_spawned >= max_total_waves
    {
        return Ok(notes);
    }

    let scale_bp = if world.governance.void_swarm.dynamic_scale_bp >= 1_200 {
        world.governance.void_swarm.dynamic_scale_bp as i128
    } else {
        compute_brood_wave_scale_bp(world, hive_list.len().clamp(2, 4))
    };
    let max_per_cycle: usize = if world.governance.void_swarm.weakness_intel_bp < double_thresh {
        2
    } else {
        1
    };
    let mut spawned = 0usize;
    while world.governance.void_swarm.hive_biomass_units >= wave_bio_cost
        && active_ships + wave_ships <= max_active_ships
        && world.governance.void_swarm.brood_waves_spawned < max_total_waves
        && spawned < max_per_cycle
    {
        let idx = (world.governance.void_swarm.brood_waves_spawned as usize) % hive_list.len();
        let spawn_sys = &hive_list[idx];
        // Do not spawn directly inside a system where civilized fleets have already wiped out swarm presence
        if any_civilized_ships_in_system(world, spawn_sys)
            && count_active_swarm_ships_in_system(world, spawn_sys) == 0
        {
            break;
        }
        world.governance.void_swarm.hive_biomass_units -= wave_bio_cost;
        spawn_homogeneous_brood_fleet(world, spawn_sys, scale_bp)?;
        active_ships += wave_ships;
        spawned += 1;
        let sname = world
            .galaxy
            .systems
            .get(spawn_sys)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| spawn_sys.clone());
        notes.push(format!(
            "【母巢生物质增殖】噬星母巢在 {sname}({spawn_sys}) 消耗生物质孵化出「噬星第 {} 虫巢战群」！",
            world.governance.void_swarm.brood_waves_spawned
        ));
    }
    if spawned > 0 {
        world.governance.void_swarm.last_wave_spawn_day = world.clock.day;
    }

    Ok(notes)
}

/// Check if all `"void_swarm"` fleets have been destroyed AND all hive nodes purged (or biomass exhausted).
fn check_and_transition_swarm_purged(world: &mut WorldV2) -> Vec<String> {
    if world.governance.void_swarm.stage != VoidSwarmStage::BroodInvasion {
        return Vec::new();
    }
    let active_ships = count_total_active_swarm_ships(world);
    if active_ships > 0 {
        return Vec::new();
    }
    let hives_left = !world.governance.void_swarm.hive_system_ids.is_empty();
    let max_total_waves = world.data().void_swarm.max_waves_per_cycle.max(1);
    let wave_bio_cost = world.data().void_swarm.brood_wave_biomass_cost.max(100);
    let can_still_spawn = hives_left
        && world.governance.void_swarm.brood_waves_spawned < max_total_waves
        && world.governance.void_swarm.hive_biomass_units >= wave_bio_cost;
    if can_still_spawn {
        return Vec::new();
    }

    // All swarm bio-ships destroyed and hives purged / biomass exhausted -> Purged!
    world.governance.void_swarm.stage = VoidSwarmStage::Purged;
    world.governance.void_swarm.total_cycles_purged = world
        .governance
        .void_swarm
        .total_cycles_purged
        .saturating_add(1);
    world.governance.void_swarm.next_trigger_month = None;
    world.governance.void_swarm.tremor_system_ids.clear();
    world.governance.void_swarm.hive_system_ids.clear();
    world.governance.void_swarm.hive_biomass_units = 0;

    let siege_cfg = world.data().combat_formulas.starbase_and_siege.clone();
    let restore_pct = siege_cfg.swarm_purge_starbase_restore_pct.clamp(0, 100);
    let restore_min_hp = siege_cfg.swarm_purge_starbase_min_hp.max(0);

    for sys in world.galaxy.systems.values_mut() {
        if sys.owner_polity.as_deref() == Some(VOID_SWARM_POLITY_ID) {
            sys.owner_polity = None;
            sys.starbase_hp = 0;
        }
        if sys.occupied_by.as_deref() == Some(VOID_SWARM_POLITY_ID) {
            sys.occupied_by = None;
            if sys.owner_polity.is_some() {
                sys.starbase_hp = sys
                    .starbase_hp
                    .max((sys.starbase_max_hp.saturating_mul(restore_pct) / 100).max(restore_min_hp));
            }
        }
        if sys.orbital_control_by.as_deref() == Some(VOID_SWARM_POLITY_ID) {
            sys.orbital_control_by = None;
        }
    }

    let other_pids: Vec<PolityId> = world
        .polities
        .keys()
        .filter(|pid| pid.as_str() != VOID_SWARM_POLITY_ID)
        .cloned()
        .collect();
    if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
        sw.defeated = true;
        sw.fleets.clear();
        for pid in &other_pids {
            sw.diplomacy.insert(pid.clone(), DiplomaticState::Peace);
        }
    }
    for pid in &other_pids {
        if let Some(p) = world.polities.get_mut(pid) {
            p.diplomacy
                .insert(VOID_SWARM_POLITY_ID.to_string(), DiplomaticState::Peace);
        }
    }

    vec![format!(
        "【深空噬星虫潮全面肃清】全星区联军彻底歼灭「{VOID_SWARM_NAME_ZH}」全部生物战群并焚毁所有外环母巢（累计击杀生物战舰 {} 艘）！银河重归诸文明均势时代！",
        world.governance.void_swarm.brood_ships_destroyed_by_civs
    )]
}

/// Daily pure-Rust Void Bio-Swarm tick (0 Lua calls, 0 credit flows, 0 human `OriginCohort` drift).
pub fn step_void_swarm_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.void_swarm.enabled {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let tremor_lead = world.data().void_swarm.tremor_lead_months;
    let trigger_month = world.governance.void_swarm.trigger_month;
    let tremor_month = trigger_month.saturating_sub(tremor_lead);
    let tremor_day = (tremor_month as u64) * DAYS_PER_MONTH_V2;
    let breach_day = (trigger_month as u64) * DAYS_PER_MONTH_V2;

    if world.governance.void_swarm.next_trigger_month.is_none() {
        if world.governance.void_swarm.stage == VoidSwarmStage::Dormant {
            if now_day >= breach_day {
                notes.extend(trigger_brood_invasion(world)?);
            } else if now_day >= tremor_day {
                notes.extend(trigger_subspace_tremors(world));
            }
        } else if world.governance.void_swarm.stage == VoidSwarmStage::SubspaceTremors
            && now_day >= breach_day
        {
            notes.extend(trigger_brood_invasion(world)?);
        }
    }

    if world.governance.void_swarm.stage == VoidSwarmStage::BroodInvasion {
        let primary_hive = world
            .governance
            .void_swarm
            .hive_system_ids
            .iter()
            .next()
            .cloned()
            .or_else(|| world.governance.void_swarm.tremor_system_ids.first().cloned())
            .unwrap_or_default();
        ensure_void_swarm_polity_and_war_state(world, &primary_hive);
        claim_undefended_zero_hp_swarm_systems(world);

        notes.extend(harvest_infested_planets_day(world)?);
        notes.extend(try_replicate_brood_waves_from_biomass(world)?);
        dispatch_idle_brood_fleets_day(world);
        notes.extend(check_and_transition_swarm_purged(world));

        let cur_power = current_void_swarm_fleet_power(world);
        if cur_power > world.governance.void_swarm.peak_swarm_power {
            world.governance.void_swarm.peak_swarm_power = cur_power;
        }
        let cur_swarm_sys = world.governance.void_swarm.hive_system_ids.len() as u32;
        if cur_swarm_sys > world.governance.void_swarm.peak_swarm_systems {
            world.governance.void_swarm.peak_swarm_systems = cur_swarm_sys;
        }
    }

    Ok(notes)
}

/// When a nomadic Void Swarm brood completely abandons a system (`0` Swarm ships in orbit,
/// no active battle) while at least one living Operational planet owned by the sovereign
/// survives underneath, local planetary defense forces clear orbital spore remnants and lift
/// the unguarded orbital blockade so civil logistics & shipyards are never permanently soft-locked.
/// Systems with active Swarm fleets OR devoured dead worlds remain infested hive nodes.
fn reclaim_abandoned_living_swarm_systems(
    world: &mut WorldV2,
    restore_pct: i64,
    restore_min_hp: i64,
) -> Vec<String> {
    let active_battle_sys: BTreeSet<String> = world
        .battles
        .iter()
        .map(|b| b.system_id.clone())
        .collect();
    let candidates: Vec<(SystemId, String)> = world
        .galaxy
        .systems
        .iter()
        .filter_map(|(sid, sys)| {
            if sys.occupied_by.as_deref() != Some(VOID_SWARM_POLITY_ID) {
                return None;
            }
            let owner_pid = sys.owner_polity.as_deref()?;
            if crate::v2::wild_factions::is_non_civilized_polity(owner_pid)
                || world.polities.get(owner_pid).is_none_or(|p| p.defeated)
            {
                return None;
            }
            if active_battle_sys.contains(sid) || count_active_swarm_ships_in_system(world, sid) > 0
            {
                return None;
            }
            let has_living_planet = sys.planet_ids.iter().any(|pid| {
                world.galaxy.planets.get(pid).is_some_and(|pl| {
                    pl.stage == ColonizationStage::Operational
                        && pl.owner_polity.as_deref() == Some(owner_pid)
                        && pl.population > 0
                })
            });
            if !has_living_planet {
                return None;
            }
            Some((sid.clone(), sys.name.clone()))
        })
        .collect();

    let mut notes = Vec::new();
    let pct = restore_pct.clamp(0, 100);
    let min_hp = restore_min_hp.max(0);
    for (sid, sname) in candidates {
        world.governance.void_swarm.hive_system_ids.remove(&sid);
        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
            sys.occupied_by = None;
            if sys.orbital_control_by.as_deref() == Some(VOID_SWARM_POLITY_ID) {
                sys.orbital_control_by = None;
            }
            let restored = (sys.starbase_max_hp.saturating_mul(pct) / 100).max(min_hp);
            sys.starbase_hp = sys.starbase_hp.max(restored.min(sys.starbase_max_hp));
        }
        notes.push(format!(
            "【行星防卫军光复空域】游牧虫群撤离 {sname}({sid}) 后，地表残存防卫力量清扫轨道孢子并重建应急星港防御！"
        ));
    }
    notes
}

/// Monthly Void Bio-Swarm macro settlement: passive deep-space spore trickle into active hives,
/// wave replication check, and purge verification.
pub fn settle_void_swarm_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.void_swarm.enabled {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    let now_month = world.clock.month_index();
    let tremor_lead = world.data().void_swarm.tremor_lead_months;
    let trigger_month = world.governance.void_swarm.trigger_month;
    let tremor_month = trigger_month.saturating_sub(tremor_lead);

    // Cycle 2+ recurring transitions (`next_trigger_month.is_some()`) are strictly authorized
    // by Slot 9b `run_swarm_director_month` so strain mutation & 15% gene baseline reset run atomically!
    if world.governance.void_swarm.next_trigger_month.is_none() {
        if world.governance.void_swarm.stage == VoidSwarmStage::Dormant {
            if now_month >= trigger_month {
                notes.extend(trigger_brood_invasion(world)?);
            } else if now_month >= tremor_month {
                notes.extend(trigger_subspace_tremors(world));
            }
        } else if world.governance.void_swarm.stage == VoidSwarmStage::SubspaceTremors
            && now_month >= trigger_month
        {
            notes.extend(trigger_brood_invasion(world)?);
        }
    }

    let active_guarded_hives = if world.governance.void_swarm.stage == VoidSwarmStage::BroodInvasion
    {
        world
            .governance
            .void_swarm
            .hive_system_ids
            .iter()
            .filter(|sid| count_active_swarm_ships_in_system(world, sid) > 0)
            .count() as i64
    } else {
        0
    };
    let month_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/crisis_and_wild_rules.lua",
        "evaluate_void_swarm_month",
        &serde_json::json!({
            "active_guarded_hives": active_guarded_hives,
        }),
    )?;
    let passive_gain = month_lua
        .get("passive_biomass_gain")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(active_guarded_hives * 120)
        .max(0);
    let recovered_min_stab = month_lua
        .get("recovered_planet_min_stability_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(5_000)
        .clamp(0, 10_000) as i32;
    let abandon_restore_pct = month_lua
        .get("abandoned_living_starbase_restore_pct")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(15)
        .clamp(0, 100);
    let abandon_min_hp = month_lua
        .get("abandoned_living_starbase_min_hp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(150_000)
        .max(0);

    if world.governance.void_swarm.stage == VoidSwarmStage::BroodInvasion {
        let primary_hive = world
            .governance
            .void_swarm
            .hive_system_ids
            .iter()
            .next()
            .cloned()
            .or_else(|| world.governance.void_swarm.tremor_system_ids.first().cloned())
            .unwrap_or_default();
        ensure_void_swarm_polity_and_war_state(world, &primary_hive);
        claim_undefended_zero_hp_swarm_systems(world);
        notes.extend(reclaim_abandoned_living_swarm_systems(
            world,
            abandon_restore_pct,
            abandon_min_hp,
        ));

        if passive_gain > 0 {
            world.governance.void_swarm.hive_biomass_units = world
                .governance
                .void_swarm
                .hive_biomass_units
                .saturating_add(passive_gain);
        }
        notes.extend(try_replicate_brood_waves_from_biomass(world)?);
        dispatch_idle_brood_fleets_day(world);
        notes.extend(check_and_transition_swarm_purged(world));
    }

    let recovered_pls: Vec<PlanetId> = world
        .governance
        .void_swarm
        .devoured_planet_recovery_month
        .iter()
        .filter(|(pl_id, &due_m)| {
            if now_month < due_m {
                return false;
            }
            // Do not recover biosphere while Void Swarm still occupies/controls the host system!
            let sys_still_swarm = world
                .galaxy
                .planets
                .get(*pl_id)
                .and_then(|pl| world.galaxy.systems.get(&pl.system_id))
                .is_some_and(|sys| {
                    sys.occupied_by.as_deref() == Some(VOID_SWARM_POLITY_ID)
                        || sys.owner_polity.as_deref() == Some(VOID_SWARM_POLITY_ID)
                });
            !sys_still_swarm
        })
        .map(|(pid, _)| pid.clone())
        .collect();
    for pl_id in recovered_pls {
        world
            .governance
            .void_swarm
            .devoured_planet_recovery_month
            .remove(&pl_id);
        world.governance.void_swarm.devoured_planet_ids.remove(&pl_id);
        if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
            if pl.population == 0 && pl.owner_polity.is_none() {
                pl.stage = ColonizationStage::Unexplored;
                pl.stability_bp = pl.stability_bp.max(recovered_min_stab);
            }
        }
    }

    Ok(notes)
}

/// Slot `9b` Layer-2 Lua Director (`scripts/v2/directors/swarm_director.lua`) + Rust `ValidatedAction`:
/// Drives 50–100y recurring Void Bio-Swarm cycles, 5-strain biological mutations, 15% archived-gene
/// autopsy baseline resets, and dynamic galactic composite power Lanchester scaling!
pub fn run_swarm_director_month(
    world: &mut WorldV2,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Result<Vec<String>, CoreError> {
    if !world.governance.void_swarm.enabled {
        return Ok(Vec::new());
    }
    let power_snap = crate::v2::crisis_budget::refresh_galactic_power_ratchet(world);
    let now_month = world.clock.month_index();
    let sw = &world.governance.void_swarm;
    let (r_cnt, s_cnt, l_cnt) =
        brood_fleet_caste_counts_for_data(world.data(), sw.intensity_bp);
    let base_r = ship_composite_power(&build_bio_caste_specs_for_data(
        world.data(),
        HullClass::Corvette,
        10_000,
        &sw.active_strain_id,
    )) as i128;
    let base_s = ship_composite_power(&build_bio_caste_specs_for_data(
        world.data(),
        HullClass::Cruiser,
        10_000,
        &sw.active_strain_id,
    )) as i128;
    let base_l = ship_composite_power(&build_bio_caste_specs_for_data(
        world.data(),
        HullClass::Battleship,
        10_000,
        &sw.active_strain_id,
    )) as i128;
    let unscaled_wave_power = (base_r * (r_cnt as i128)
        + base_s * (s_cnt as i128)
        + base_l * (l_cnt as i128))
        .min(i64::MAX as i128) as i64;

    let mut rng = crate::v2::types::DetRng::from_parts(
        &world.rng_secret,
        "v2_swarm_director",
        u64::from(now_month).wrapping_mul(17).wrapping_add(u64::from(sw.cycle_count)),
    );
    let recurrence_roll_bp = rng.range_i64(0, 10_000);
    let strain_roll_bp = rng.range_i64(0, 10_000);

    let input = crate::v2::policy_host::SwarmDirectorInput {
        enabled: sw.enabled,
        month: now_month,
        stage: sw.stage.as_str().to_string(),
        trigger_month: sw.trigger_month,
        next_trigger_month: sw.next_trigger_month.unwrap_or(0),
        cycle_count: sw.cycle_count,
        intensity_bp: sw.intensity_bp,
        active_strain_id: sw.active_strain_id.clone(),
        active_warship_power: power_snap.active_warship_power,
        composite_power: power_snap.composite_power,
        avg_tech_fom_bp: power_snap.avg_tech_fom_bp,
        unscaled_wave_power,
        wave_divider: sw
            .hive_system_ids
            .len()
            .max(sw.tremor_system_ids.len())
            .clamp(2, 4) as i64,
        recurrence_roll_bp,
        strain_roll_bp,
    };

    let decision = host.evaluate_swarm_director(&input)?;
    apply_swarm_director_decision(world, decision)
}

fn apply_swarm_director_decision(
    world: &mut WorldV2,
    decision: crate::v2::policy_host::SwarmDirectorDecision,
) -> Result<Vec<String>, CoreError> {
    use crate::v2::policy_host::SwarmDirectorDecision;

    let cfg = world.data().void_swarm.clone();
    let valid_strain = |sid: &str| -> String {
        if world.data().swarm_strains.contains_key(sid) {
            sid.to_string()
        } else {
            world
                .data()
                .swarm_strains
                .keys()
                .next()
                .cloned()
                .unwrap_or_else(|| "chitin_carapace".to_string())
        }
    };

    match decision {
        SwarmDirectorDecision::None => Ok(Vec::new()),
        SwarmDirectorDecision::UpdateScale { scale_bp } => {
            world.governance.void_swarm.dynamic_scale_bp =
                scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp.max(world.rules_cfg.void_swarm_scale_cap_bp as i64));
            Ok(Vec::new())
        }
        SwarmDirectorDecision::ScheduleNextCycle {
            next_trigger_month,
            strain_id,
            intensity_bp,
        } => {
            if world.governance.void_swarm.stage != VoidSwarmStage::Purged {
                return Ok(Vec::new());
            }
            let now_m = world.clock.month_index();
            let clamped_next = next_trigger_month.clamp(
                now_m.saturating_add(cfg.recurrence_min_months),
                now_m.saturating_add(cfg.recurrence_max_months.max(cfg.recurrence_min_months)),
            );
            let strain = valid_strain(&strain_id);
            world.governance.void_swarm.next_trigger_month = Some(clamped_next);
            world.governance.void_swarm.active_strain_id = strain;
            world.governance.void_swarm.intensity_bp =
                intensity_bp.clamp(2_500, cfg.max_intensity_bp);
            Ok(Vec::new())
        }
        SwarmDirectorDecision::TriggerTremors { strain_id }
        | SwarmDirectorDecision::TriggerRecurringTremors { strain_id } => {
            let strain = valid_strain(&strain_id);
            world.governance.void_swarm.active_strain_id = strain;
            if let Some(next_m) = world.governance.void_swarm.next_trigger_month {
                world.governance.void_swarm.trigger_month = next_m;
            }
            world.governance.void_swarm.tremor_system_ids.clear();
            Ok(trigger_subspace_tremors(world))
        }
        SwarmDirectorDecision::LaunchBreach {
            strain_id,
            scale_bp,
            archived_gene_baseline_bp,
        }
        | SwarmDirectorDecision::LaunchRecurringBreach {
            strain_id,
            scale_bp,
            archived_gene_baseline_bp,
        } => {
            let strain = valid_strain(&strain_id);
            let strain_label = world
                .data()
                .swarm_strains
                .get(&strain)
                .map(|s| s.label_zh.clone())
                .unwrap_or_else(|| strain.clone());
            let next_cycle = world.governance.void_swarm.cycle_count.saturating_add(1);
            world.governance.void_swarm.cycle_count = next_cycle;
            world.governance.void_swarm.active_strain_id = strain;
            world.governance.void_swarm.dynamic_scale_bp =
                scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp.max(world.rules_cfg.void_swarm_scale_cap_bp as i64));
            world.governance.void_swarm.brood_waves_spawned = 0;
            world.governance.void_swarm.next_trigger_month = None;
            // On Cycle 2+, mutated biological strain resets coalition bio-autopsy to 15% archived gene baseline!
            if next_cycle > 1 {
                let baseline = archived_gene_baseline_bp.min(3_000);
                world.governance.void_swarm.weakness_intel_bp =
                    world.governance.void_swarm.weakness_intel_bp.min(baseline);
                world.governance.void_swarm.galaxy_bio_excision_bonus_bp =
                    world.governance.void_swarm.galaxy_bio_excision_bonus_bp.min(600);
            }
            let mut notes = trigger_brood_invasion(world)?;
            notes.push(format!(
                "【第 {next_cycle} 轮噬星虫潮变异株系】深空母巢演化出「{strain_label}」（动态强度倍率 {}%，联军解剖基线回落至 {}%）！",
                world.governance.void_swarm.dynamic_scale_bp / 100,
                world.governance.void_swarm.weakness_intel_bp / 100
            ));
            Ok(notes)
        }
    }
}

/// Shortest hyperlane hop distance from any star system owned by `polity_id` (or its capital)
/// to any active Void Swarm fleet or hive node.
fn min_hops_from_polity_to_swarm(world: &WorldV2, polity_id: &str) -> u32 {
    let mut swarm_sources: BTreeSet<&str> = world
        .governance
        .void_swarm
        .hive_system_ids
        .iter()
        .map(String::as_str)
        .collect();
    if let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) {
        for f in sw.fleets.values() {
            if !f.ship_ids.is_empty() {
                swarm_sources.insert(f.system_id.as_str());
            }
        }
    }
    if swarm_sources.is_empty() {
        for sid in &world.governance.void_swarm.tremor_system_ids {
            swarm_sources.insert(sid.as_str());
        }
    }
    if swarm_sources.is_empty() {
        return 99;
    }

    let mut target_systems: BTreeSet<&str> = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity_id))
        .map(|s| s.id.as_str())
        .collect();
    if let Some(pol) = world.polities.get(polity_id) {
        target_systems.insert(pol.capital_system_id.as_str());
    }
    if target_systems.is_empty() {
        return 99;
    }

    let mut dist: BTreeMap<&str, u32> = BTreeMap::new();
    let mut q: VecDeque<&str> = VecDeque::new();
    for src in swarm_sources {
        if target_systems.contains(src) {
            return 0;
        }
        dist.insert(src, 0);
        q.push_back(src);
    }
    while let Some(cur) = q.pop_front() {
        let d = dist[cur];
        if let Some(sys) = world.galaxy.systems.get(cur) {
            for nb in &sys.neighbors {
                let nb_s = nb.as_str();
                if !dist.contains_key(nb_s) {
                    let nd = d + 1;
                    if target_systems.contains(nb_s) {
                        return nd;
                    }
                    dist.insert(nb_s, nd);
                    q.push_back(nb_s);
                }
            }
        }
    }
    99
}

/// Authoritative pure-integer Void Bio-Swarm existential threat level (`0..=10_000 bp`) for `polity_id`:
/// - `0` when `Dormant` / `Purged` / disabled
/// - `1_500` during `SubspaceTremors` (pre-breach warning)
/// - `2_500..=10_000` during `BroodInvasion`, scaled by Swarm-to-civilized power ratio & hop proximity.
pub fn void_swarm_threat_bp_for_polity(world: &WorldV2, polity_id: &str) -> u32 {
    let book = &world.governance.void_swarm;
    if !book.enabled || polity_id == VOID_SWARM_POLITY_ID {
        return 0;
    }
    let active = book.stage == VoidSwarmStage::BroodInvasion;
    let ctx = serde_json::json!({
        "enabled": book.enabled, "stage": book.stage,
        "min_hops": active.then(|| min_hops_from_polity_to_swarm(world, polity_id)),
        "swarm_power": active.then(|| current_void_swarm_fleet_power(world)),
        "civilized_power": active.then(|| current_civilized_galaxy_fleet_power(world)),
        "hive_count": book.hive_system_ids.len(),
    });
    let out = crate::v2::policy_host::eval_world_lua_policy(world,
        "combat/crisis_and_wild_rules.lua", "compute_void_swarm_threat_bp", &ctx)
        .expect("swarm threat policy");
    out["threat_bp"].as_u64().unwrap() as u32
}

/// Precomputed daily Void Bio-Swarm threat table (`DailyLuaCalls == 0`) scanning galaxy ships
/// and computing the multi-source hyperlane BFS distance map `dist_from_swarm` ONCE per daily tick
/// instead of once per polity.
pub(crate) enum DailySwarmThreatPrecomp<'a> {
    Inactive,
    Tremors {
        threat_bp: u32,
    },
    Invasion {
        base: i128,
        power: i128,
        hives: i128,
        pressure_offset_bp: i128,
        hop_far_bonus_bp: i128,
        proximity_by_hop: Vec<i128>,
        dist_from_swarm: BTreeMap<&'a str, u32>,
        min_owned_hops: BTreeMap<&'a str, u32>,
    },
}

impl<'a> DailySwarmThreatPrecomp<'a> {
    pub(crate) fn build(world: &'a WorldV2) -> Self {
        let book = &world.governance.void_swarm;
        if !book.enabled {
            return Self::Inactive;
        }
        match book.stage {
            VoidSwarmStage::Dormant | VoidSwarmStage::Purged => Self::Inactive,
            VoidSwarmStage::SubspaceTremors => {
                let daily = world.luts().rule_at("/swarm_daily").unwrap();
                let threat_bp = daily["threat"]["tremors_threat_bp"].as_i64().unwrap() as u32;
                Self::Tremors { threat_bp }
            }
            VoidSwarmStage::BroodInvasion => {
                let daily = world.luts().rule_at("/swarm_daily").unwrap();
                let tm = |key: &str| i128::from(daily["threat"][key].as_i64().unwrap());
                let base = tm("invasion_base_bp");
                let swarm_power = current_void_swarm_fleet_power(world);
                let civ_power = current_civilized_galaxy_fleet_power(world);
                let power = (i128::from(swarm_power) * tm("power_weight_bp")
                    / i128::from(civ_power.max(1)))
                .clamp(tm("power_floor_bp"), tm("power_cap_bp"));
                let hives = (book.hive_system_ids.len() as i128 * tm("per_hive_pressure_bp"))
                    .min(tm("max_hive_pressure_bp"));
                let pressure_offset_bp = tm("pressure_offset_bp");
                let hop_far_bonus_bp = tm("hop_far_bonus_bp");
                let proximity_by_hop: Vec<i128> = daily["proximity"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .map(|v| v.as_i64().map(i128::from).unwrap_or(hop_far_bonus_bp))
                            .collect()
                    })
                    .unwrap_or_default();

                let mut swarm_sources: BTreeSet<&'a str> =
                    book.hive_system_ids.iter().map(String::as_str).collect();
                if let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) {
                    for f in sw.fleets.values() {
                        if !f.ship_ids.is_empty() {
                            swarm_sources.insert(f.system_id.as_str());
                        }
                    }
                }
                if swarm_sources.is_empty() {
                    for sid in &book.tremor_system_ids {
                        swarm_sources.insert(sid.as_str());
                    }
                }

                let mut dist_from_swarm: BTreeMap<&'a str, u32> = BTreeMap::new();
                if !swarm_sources.is_empty() {
                    let mut q: VecDeque<&'a str> = VecDeque::with_capacity(
                        world.galaxy.systems.len().max(swarm_sources.len()),
                    );
                    for src in swarm_sources {
                        dist_from_swarm.insert(src, 0);
                        q.push_back(src);
                    }
                    while let Some(cur) = q.pop_front() {
                        let d = dist_from_swarm[cur];
                        if let Some(sys) = world.galaxy.systems.get(cur) {
                            let nd = d + 1;
                            for nb in &sys.neighbors {
                                let nb_s = nb.as_str();
                                if !dist_from_swarm.contains_key(nb_s) {
                                    dist_from_swarm.insert(nb_s, nd);
                                    q.push_back(nb_s);
                                }
                            }
                        }
                    }
                }

                let mut min_owned_hops: BTreeMap<&'a str, u32> = BTreeMap::new();
                if !dist_from_swarm.is_empty() {
                    for sys in world.galaxy.systems.values() {
                        if let Some(owner) = sys.owner_polity.as_deref() {
                            if let Some(&d) = dist_from_swarm.get(sys.id.as_str()) {
                                min_owned_hops
                                    .entry(owner)
                                    .and_modify(|cur| *cur = (*cur).min(d))
                                    .or_insert(d);
                            }
                        }
                    }
                }

                Self::Invasion {
                    base,
                    power,
                    hives,
                    pressure_offset_bp,
                    hop_far_bonus_bp,
                    proximity_by_hop,
                    dist_from_swarm,
                    min_owned_hops,
                }
            }
        }
    }

    #[inline]
    pub(crate) fn threat_bp_for_polity(&self, world: &WorldV2, polity_id: &str) -> u32 {
        if polity_id == VOID_SWARM_POLITY_ID {
            return 0;
        }
        match self {
            Self::Inactive => 0,
            Self::Tremors { threat_bp } => *threat_bp,
            Self::Invasion {
                base,
                power,
                hives,
                pressure_offset_bp,
                hop_far_bonus_bp,
                proximity_by_hop,
                dist_from_swarm,
                min_owned_hops,
            } => {
                let owned_d = min_owned_hops.get(polity_id).copied();
                let cap_d = world
                    .polities
                    .get(polity_id)
                    .and_then(|pol| dist_from_swarm.get(pol.capital_system_id.as_str()).copied());
                let hops = match (owned_d, cap_d) {
                    (Some(a), Some(b)) => a.min(b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => 99,
                } as usize;
                let proximity = proximity_by_hop
                    .get(hops)
                    .copied()
                    .unwrap_or(*hop_far_bonus_bp);
                (*base + *power + proximity + *hives - *pressure_offset_bp)
                    .clamp(*base, 10_000) as u32
            }
        }
    }
}

#[allow(dead_code)]
pub(super) fn daily_swarm_threat(world: &WorldV2, polity_id: &str) -> u32 {
    DailySwarmThreatPrecomp::build(world).threat_bp_for_polity(world, polity_id)
}

// ============================= SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewSwarmSystemNode {
    pub system_id: String,
    pub system_name: String,
    pub is_tremor_origin: bool,
    pub is_active_hive: bool,
    pub stationed_brood_fleets: u32,
    pub stationed_brood_ships: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVoidSwarmCrisis {
    pub enabled: bool,
    pub stage: String,
    pub stage_label_zh: String,
    pub trigger_month: u32,
    pub tremor_start_month: u32,
    pub months_until_breach: u32,
    pub intensity_bp: u32,
    pub viewer_threat_bp: u32,
    pub viewer_nearest_hops: u32,
    pub nodes: Vec<ViewSwarmSystemNode>,
    pub hive_system_ids: Vec<String>,
    pub hive_biomass_units: i64,
    pub next_wave_biomass_threshold: i64,
    pub next_wave_progress_pct: u32,
    pub brood_waves_spawned: u32,
    pub active_brood_fleets: u32,
    pub active_brood_ships: u32,
    pub ripper_count: u32,
    pub acid_spitter_count: u32,
    pub leviathan_count: u32,
    pub current_swarm_power: i64,
    pub civilized_galaxy_power: i64,
    pub peak_swarm_power: i64,
    pub planets_devoured: u32,
    pub brood_ships_destroyed_by_civs: u32,
    #[serde(default)]
    pub weakness_intel_bp: u32,
    #[serde(default)]
    pub wreckage_samples_collected: u32,
    #[serde(default)]
    pub peak_swarm_systems: u32,
    #[serde(default)]
    pub act_label_zh: String,
    #[serde(default)]
    pub effective_kinetic_mult_bp: i64,
    #[serde(default)]
    pub effective_thermal_mult_bp: i64,
    #[serde(default)]
    pub cycle_count: u32,
    #[serde(default)]
    pub active_strain_id: String,
    #[serde(default)]
    pub active_strain_label_zh: String,
    #[serde(default)]
    pub next_trigger_month: Option<u32>,
    #[serde(default)]
    pub dynamic_scale_bp: i64,
    #[serde(default)]
    pub total_cycles_purged: u32,
    #[serde(default)]
    pub recovering_devoured_planets: u32,
    pub advisory_zh: String,
}

pub fn project_void_swarm_crisis(world: &WorldV2, seat: &Seat) -> ViewVoidSwarmCrisis {
    let book = &world.governance.void_swarm;
    let viewer_polity_id = match seat {
        Seat::Lord { polity_id } => polity_id.as_str(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.as_str())
            .unwrap_or(world.player_polity_id.as_str()),
        Seat::System => world.player_polity_id.as_str(),
    };

    let now_month = world.clock.month_index();
    let tremor_lead = world.data().void_swarm.tremor_lead_months;
    let wave_bio_cost = world.data().void_swarm.brood_wave_biomass_cost.max(1);
    let tremor_start_month = book.trigger_month.saturating_sub(tremor_lead);
    let months_until_breach = if matches!(
        book.stage,
        VoidSwarmStage::Dormant | VoidSwarmStage::SubspaceTremors
    ) {
        book.trigger_month.saturating_sub(now_month)
    } else {
        0
    };

    let mut ripper_count = 0u32;
    let mut acid_spitter_count = 0u32;
    let mut leviathan_count = 0u32;
    for s in world.assets.ships.values() {
        if s.hp_milli > 0 && is_void_swarm_owner(&s.owner) {
            match s.blueprint_id.as_str() {
                BIO_CASTE_RIPPER_BP_ID => ripper_count += 1,
                BIO_CASTE_ACID_SPITTER_BP_ID => acid_spitter_count += 1,
                BIO_CASTE_LEVIATHAN_BP_ID => leviathan_count += 1,
                _ => match s.specs.hull_class {
                    HullClass::Corvette | HullClass::Destroyer => ripper_count += 1,
                    HullClass::Cruiser => acid_spitter_count += 1,
                    _ => leviathan_count += 1,
                },
            }
        }
    }
    let active_brood_ships = ripper_count + acid_spitter_count + leviathan_count;
    let active_brood_fleets = world
        .polities
        .get(VOID_SWARM_POLITY_ID)
        .map(|sw| sw.fleets.values().filter(|f| !f.ship_ids.is_empty()).count() as u32)
        .unwrap_or(0);

    let mut node_ids: BTreeSet<String> = book.tremor_system_ids.iter().cloned().collect();
    for hid in &book.hive_system_ids {
        node_ids.insert(hid.clone());
    }
    if let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) {
        for f in sw.fleets.values() {
            if !f.ship_ids.is_empty() {
                node_ids.insert(f.system_id.clone());
            }
        }
    }

    let nodes: Vec<ViewSwarmSystemNode> = node_ids
        .into_iter()
        .map(|sid| {
            let sname = world
                .galaxy
                .systems
                .get(&sid)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| sid.clone());
            let (flts, shps) = world
                .polities
                .get(VOID_SWARM_POLITY_ID)
                .map(|sw| {
                    let mut fc = 0u32;
                    let mut sc = 0u32;
                    for f in sw.fleets.values() {
                        if f.system_id == sid && !f.ship_ids.is_empty() {
                            fc += 1;
                            sc += f
                                .ship_ids
                                .iter()
                                .filter(|id| {
                                    world.assets.ships.get(*id).is_some_and(|s| s.hp_milli > 0)
                                })
                                .count() as u32;
                        }
                    }
                    (fc, sc)
                })
                .unwrap_or((0, 0));
            ViewSwarmSystemNode {
                is_tremor_origin: book.tremor_system_ids.contains(&sid),
                is_active_hive: book.hive_system_ids.contains(&sid),
                system_id: sid,
                system_name: sname,
                stationed_brood_fleets: flts,
                stationed_brood_ships: shps,
            }
        })
        .collect();

    let viewer_threat_bp = void_swarm_threat_bp_for_polity(world, viewer_polity_id);
    let viewer_nearest_hops = if matches!(
        book.stage,
        VoidSwarmStage::SubspaceTremors | VoidSwarmStage::BroodInvasion
    ) {
        min_hops_from_polity_to_swarm(world, viewer_polity_id)
    } else {
        99
    };

    let next_wave_progress_pct = if book.hive_biomass_units <= 0 {
        0
    } else {
        (((book.hive_biomass_units as i128) * 100) / (wave_bio_cost as i128)).clamp(0, 100) as u32
    };

    let current_swarm_power = current_void_swarm_fleet_power(world);
    let civilized_galaxy_power = current_civilized_galaxy_fleet_power(world);
    let viewer_intel_bp =
        crate::v2::combat_intel::effective_swarm_weakness_intel_bp(world, viewer_polity_id);
    let swarm_mods = crate::v2::combat_intel::compute_intel_volley_modifiers(
        world,
        viewer_polity_id,
        VOID_SWARM_POLITY_ID,
    );
    let act_label_zh = match book.stage {
        VoidSwarmStage::Dormant => "静默期".to_string(),
        VoidSwarmStage::SubspaceTremors => "前兆预警".to_string(),
        VoidSwarmStage::Purged => "全银河肃清".to_string(),
        VoidSwarmStage::BroodInvasion => {
            if viewer_intel_bp < 4_000 {
                "第一幕·突袭失措期（生物再生未知·常规动能仅45%杀伤）".to_string()
            } else if viewer_intel_bp < 8_000 {
                "第二幕·总动员尸检期（热能烧灼弱点初现·巨企赶制抗虫改型）".to_string()
            } else {
                "第三幕·针对性反攻期（弱点破译完成·热能抗虫舰享2.00×杀伤）".to_string()
            }
        }
    };

    let advisory_zh = match book.stage {
        VoidSwarmStage::Dormant => {
            "深空外环引力背景平稳，暂无生物母巢亚空间震颤信号。".to_string()
        }
        VoidSwarmStage::SubspaceTremors => format!(
            "外环边缘已锁定 {} 处生物引力震颤突破口（距破界仅剩 {} 个月）！建议立即与邻邦停战缔结通商条约，筹备深空科研舰与抗虫改装预算。",
            book.tremor_system_ids.len(),
            months_until_breach
        ),
        VoidSwarmStage::BroodInvasion => format!(
            "{} | 弱点破译 {}.{}%（残骸样本 {} 份 · 当前动能 {}% / 热能 {}%）· 活跃母巢 {} 处（峰值 {} 星系）",
            act_label_zh,
            viewer_intel_bp / 100,
            (viewer_intel_bp % 100) / 10,
            book.wreckage_samples_collected,
            swarm_mods.kinetic_mult_bp / 100,
            swarm_mods.thermal_mult_bp / 100,
            book.hive_system_ids.len(),
            book.peak_swarm_systems,
        ),
        VoidSwarmStage::Purged => format!(
            "深空噬星母巢已被全星区联军彻底焚毁肃清（峰值侵占 {} 星系 · 累计歼灭生物舰 {} 艘 · 弱点破译 {}%）。共同威胁解除，列强重回多极均势。",
            book.peak_swarm_systems,
            book.brood_ships_destroyed_by_civs,
            viewer_intel_bp / 100,
        ),
    };

    let active_strain_label_zh = if book.active_strain_id.is_empty() {
        String::new()
    } else {
        world
            .data()
            .swarm_strains
            .get(&book.active_strain_id)
            .map(|s| s.label_zh.clone())
            .unwrap_or_else(|| book.active_strain_id.clone())
    };
    ViewVoidSwarmCrisis {
        enabled: book.enabled,
        stage: book.stage.as_str().to_string(),
        stage_label_zh: book.stage.label_zh().to_string(),
        trigger_month: book.trigger_month,
        tremor_start_month,
        months_until_breach,
        intensity_bp: book.intensity_bp,
        viewer_threat_bp,
        viewer_nearest_hops,
        nodes,
        hive_system_ids: book.hive_system_ids.iter().cloned().collect(),
        hive_biomass_units: book.hive_biomass_units,
        next_wave_biomass_threshold: wave_bio_cost,
        next_wave_progress_pct,
        brood_waves_spawned: book.brood_waves_spawned,
        active_brood_fleets,
        active_brood_ships,
        ripper_count,
        acid_spitter_count,
        leviathan_count,
        current_swarm_power,
        civilized_galaxy_power,
        peak_swarm_power: book.peak_swarm_power,
        planets_devoured: book.planets_devoured,
        brood_ships_destroyed_by_civs: book.brood_ships_destroyed_by_civs,
        weakness_intel_bp: viewer_intel_bp,
        wreckage_samples_collected: book.wreckage_samples_collected,
        peak_swarm_systems: book.peak_swarm_systems,
        act_label_zh,
        effective_kinetic_mult_bp: swarm_mods.kinetic_mult_bp as i64,
        effective_thermal_mult_bp: swarm_mods.thermal_mult_bp as i64,
        cycle_count: book.cycle_count,
        active_strain_id: book.active_strain_id.clone(),
        active_strain_label_zh,
        next_trigger_month: book.next_trigger_month,
        dynamic_scale_bp: book.dynamic_scale_bp,
        total_cycles_purged: book.total_cycles_purged,
        recovering_devoured_planets: book.devoured_planet_recovery_month.len() as u32,
        advisory_zh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::boarding_combat::launch_marine_boarding_assault;
    use crate::v2::contracts::{award_rfq, publish_rfq, submit_rfq_quote};
    use crate::v2::engine::{new_world_v2, step_day_v2};
    use crate::v2::military::set_diplomacy;
    use crate::v2::projection::{diff_seat_views, project_seat_view};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{AccountId, GalaxySpec, RfqSpec, V2RulesConfig};

    fn make_7civ_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.to_string(),
            system_count: 96,
            empire_count: 7,
            use_static_test_map: false,
        };
        new_world_v2(
            format!("room_{seed}"),
            &spec,
            "星穹神圣帝国".into(),
            "星港特许重工集团".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .expect("7-empire new_world_v2 must succeed")
    }

    #[test]
    fn seven_empire_new_world_spawns_symmetric_seven_megacorps_zero_sfc_and_cohort_drift() {
        let mut world = make_7civ_world("p5a_7civ_symmetric_seed");
        assert_eq!(world.polities.len(), 7);
        assert_eq!(world.corps.len(), 7);
        assert_eq!(world.player_polity_id, "empire_0");
        assert_eq!(world.player_corp_id, "corp_0");

        let mut seen_names = BTreeSet::new();
        for idx in 0..7 {
            let pid = format!("empire_{idx}");
            let cid = format!("corp_{idx}");
            assert_eq!(
                world.host_corp_id_for_polity(&pid),
                Some(cid.clone()),
                "polity {pid} must resolve to sovereign MegaCorp {cid}"
            );
            let corp = world.corps.get(&cid).expect("corp must exist");
            assert_eq!(corp.host_polity_id, pid);
            assert_eq!(corp.hq_system_id, world.polities[&pid].capital_system_id);
            assert!(
                seen_names.insert(corp.name.clone()),
                "each of the 7 MegaCorps must have a distinct lore name"
            );
            assert_eq!(
                world.ledger.balance(&AccountId::Corp(cid.clone())),
                Milli::from_int(6_500),
                "{cid} must be funded with 6,500 Cr at genesis before ledger.seal()"
            );
            assert_eq!(corp.workshops.len(), 7);
            assert_eq!(corp.assembly_yards.len(), 3);
            assert!(
                world
                    .contracts
                    .patent_ecosystem
                    .corp_rd_plans
                    .contains_key(&cid),
                "PatentEcosystemBook must register R&D plan for {cid}"
            );
            if idx == 0 {
                assert!(corp.blueprints.contains_key("bp_corvette_mk1"));
            } else {
                let expected_bp = format!("bp_c{idx}_corvette_mk1");
                assert!(
                    corp.blueprints.contains_key(&expected_bp),
                    "rival {cid} must own starter blueprint {expected_bp}"
                );
            }
        }

        // Advance 60 days (2 monthly macro settlements across all 7 polities & 7 MegaCorps)
        // and verify 0 mCr post-genesis External flow + 0 natural-person cohort drift!
        let weights = V2AiWeights::default();
        for _ in 0..60 {
            step_day_v2(&mut world, &weights).expect("step_day_v2 must succeed");
            world
                .ledger
                .verify_invariants()
                .expect("SFC invariants must hold with 0 mCr External drift");
            verify_all_ship_cohorts_conserved(&world)
                .expect("human ship_cohorts and PlanetPopPool must have 0 person drift");
        }
    }

    #[test]
    fn rival_corp_2_quotes_and_wins_domestic_empire_2_rfq_and_cross_border_trade_pact_rfq() {
        let mut world = make_7civ_world("p5a_multicorp_rfq_seed");
        world.ledger.seal();

        // 1. Domestic RFQ: empire_2 publishes RFQ -> corp_2 quotes & wins -> payment goes to corp_2!
        let d0 = world.clock.day;
        let rfq_dom = publish_rfq(
            &mut world,
            "empire_2",
            "青穹联邦护航舰采购".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 2,
                min_armor_milli: 10_000,
                min_firepower_milli: 10_000,
                min_delta_v_milli: 2_000,
                max_crew_nominal: 2_500,
                deadline_day: d0 + 360,
                price_cap_per_ship: Milli::from_int(1_400),
            },
        )
        .expect("empire_2 publish_rfq");

        // Foreign corp_3 WITHOUT TradePact must be rejected from bidding on empire_2's RFQ
        let illegal_foreign = submit_rfq_quote(
            &mut world,
            "corp_3",
            &rfq_dom,
            "bp_c3_corvette_mk1",
            Milli::from_int(900),
        );
        assert!(
            illegal_foreign.is_err(),
            "foreign corp without TradePact must not quote on rival RFQ"
        );

        let corp0_before = world.ledger.balance(&AccountId::Corp("corp_0".into()));
        let corp2_before = world.ledger.balance(&AccountId::Corp("corp_2".into()));

        submit_rfq_quote(
            &mut world,
            "corp_2",
            &rfq_dom,
            "bp_c2_corvette_mk1",
            Milli::from_int(920),
        )
        .expect("host corp_2 quote must succeed");
        assert_eq!(
            world.contracts.tenders[&rfq_dom].corp_quote_seller_id.as_deref(),
            Some("corp_2")
        );

        award_rfq(&mut world, "empire_2", &rfq_dom, true).expect("empire_2 award to corp_2");
        assert_eq!(world.contracts.procurements[&rfq_dom].seller_id, "corp_2");
        assert_eq!(
            world.ledger.balance(&AccountId::Corp("corp_2".into())) - corp2_before,
            Milli::from_int(1_840),
            "corp_2 must receive exact 2 * 920 Cr contract payment"
        );
        assert_eq!(
            world.ledger.balance(&AccountId::Corp("corp_0".into())),
            corp0_before,
            "player corp_0 balance must remain untouched"
        );
        world.ledger.verify_invariants().unwrap();

        // 2. Cross-border TradePact RFQ: establish mutual first contact, sign TradePact -> corp_2 wins empire_3 RFQ!
        let cap2 = world.polities["empire_2"].capital_system_id.clone();
        let cap3 = world.polities["empire_3"].capital_system_id.clone();
        world
            .galaxy
            .systems
            .get_mut(&cap3)
            .unwrap()
            .surveyed_by
            .insert("empire_2".into());
        world
            .galaxy
            .systems
            .get_mut(&cap2)
            .unwrap()
            .surveyed_by
            .insert("empire_3".into());
        set_diplomacy(&mut world, "empire_2", "empire_3", "trade_pact").unwrap();
        let d1 = world.clock.day;
        let rfq_intl = publish_rfq(
            &mut world,
            "empire_3",
            "绿焰汗国跨国巡洋舰招标".into(),
            RfqSpec {
                hull_class: HullClass::Cruiser,
                quantity: 1,
                min_armor_milli: 20_000,
                min_firepower_milli: 20_000,
                min_delta_v_milli: 2_000,
                max_crew_nominal: 18_000,
                deadline_day: d1 + 2_400,
                price_cap_per_ship: Milli::from_int(3_800),
            },
        )
        .unwrap();

        // Host corp_3 quotes 3,100 Cr first, then TradePact partner corp_2 undercuts at 2,850 Cr!
        submit_rfq_quote(
            &mut world,
            "corp_3",
            &rfq_intl,
            "bp_c3_cruiser_mk1",
            Milli::from_int(3_100),
        )
        .unwrap();
        submit_rfq_quote(
            &mut world,
            "corp_2",
            &rfq_intl,
            "bp_c2_cruiser_mk1",
            Milli::from_int(2_850),
        )
        .expect("TradePact partner corp_2 competitive undercut must succeed");
        assert_eq!(
            world.contracts.tenders[&rfq_intl].corp_quote_seller_id.as_deref(),
            Some("corp_2")
        );

        let corp2_mid = world.ledger.balance(&AccountId::Corp("corp_2".into()));
        award_rfq(&mut world, "empire_3", &rfq_intl, true).expect("empire_3 award to corp_2");
        assert_eq!(world.contracts.procurements[&rfq_intl].seller_id, "corp_2");
        assert_eq!(
            world.ledger.balance(&AccountId::Corp("corp_2".into())) - corp2_mid,
            Milli::from_int(2_850)
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn subspace_tremors_to_brood_invasion_spawns_homogeneous_bio_brood_fleets_at_outer_rim() {
        let mut world = make_7civ_world("p5a_tremor_to_breach_seed");
        // Trigger breach at Month 19 -> SubspaceTremors starts 18 months earlier at Month 1 (Day 30)!
        configure_void_swarm_crisis(&mut world, true, 19, 10_000);
        assert_eq!(world.governance.void_swarm.stage, VoidSwarmStage::Dormant);
        assert_eq!(void_swarm_threat_bp_for_polity(&world, "empire_0"), 0);

        // Advance to Day 30 (Month 1): Dormant -> SubspaceTremors (540 days before Month 19 breach!)
        world.clock.day = 30;
        let tremor_notes = step_void_swarm_day(&mut world).unwrap();
        assert!(!tremor_notes.is_empty());
        assert_eq!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::SubspaceTremors
        );
        let breach_count = world.governance.void_swarm.tremor_system_ids.len();
        assert!(
            (1..=3).contains(&breach_count),
            "must select 1..=3 outer-rim tremor systems, got {breach_count}"
        );
        assert_eq!(void_swarm_threat_bp_for_polity(&world, "empire_0"), 1_500);
        for sid in &world.governance.void_swarm.tremor_system_ids {
            assert!(
                world.galaxy.systems[sid].surveyed_by.contains("empire_0"),
                "subspace gravitational pulse must reveal outer-rim coordinate {sid} on sensors"
            );
        }

        // Advance 540 days to Day 570 (Month 19): SubspaceTremors -> BroodInvasion!
        world.clock.day = 19 * DAYS_PER_MONTH_V2;
        let breach_notes = step_void_swarm_day(&mut world).unwrap();
        assert!(!breach_notes.is_empty());
        assert_eq!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::BroodInvasion
        );
        assert_eq!(
            world.governance.void_swarm.brood_waves_spawned,
            breach_count as u32
        );

        let swarm_pol = world
            .polities
            .get(VOID_SWARM_POLITY_ID)
            .expect("void_swarm polity must exist");
        assert_eq!(swarm_pol.name, "噬星母巢虫群");
        assert!(swarm_pol.pop_pools.is_empty());
        assert_eq!(swarm_pol.fleets.len(), breach_count);

        // Permanent war with all 7 living civilizations, and diplomatic peace offers rejected!
        for idx in 0..7 {
            let pid = format!("empire_{idx}");
            assert!(matches!(
                world.polities[&pid].diplomacy.get(VOID_SWARM_POLITY_ID),
                Some(DiplomaticState::War { .. })
            ));
            let threat = void_swarm_threat_bp_for_polity(&world, &pid);
            assert!(
                (2_500..=10_000).contains(&threat),
                "BroodInvasion threat must be in 2500..=10000 bp, got {threat}"
            );
        }
        assert!(set_diplomacy(&mut world, "empire_0", VOID_SWARM_POLITY_ID, "offer_peace").is_err());

        // Verify every brood fleet is homogeneous with exact bio-caste organism brackets & 0 human crew!
        for flt in world.polities[VOID_SWARM_POLITY_ID].fleets.values() {
            assert!(flt.name.starts_with("噬星第 ") && flt.name.ends_with(" 虫巢战群"));
            let mut rippers = Vec::new();
            let mut spitters = Vec::new();
            let mut leviathans = Vec::new();
            for sid in &flt.ship_ids {
                let sh = &world.assets.ships[sid];
                assert_eq!(sh.crew_assigned, 0);
                assert_eq!(sh.specs.crew_nominal, 0);
                assert_eq!(sh.specs.crew_min, 0);
                assert!(!world.assets.ship_cohorts.contains_key(sid));
                match sh.blueprint_id.as_str() {
                    BIO_CASTE_RIPPER_BP_ID => rippers.push(sh.specs.clone()),
                    BIO_CASTE_ACID_SPITTER_BP_ID => spitters.push(sh.specs.clone()),
                    BIO_CASTE_LEVIATHAN_BP_ID => leviathans.push(sh.specs.clone()),
                    other => panic!("unexpected swarm bio-caste blueprint: {other}"),
                }
            }
            assert!((12..=18).contains(&rippers.len()));
            assert!((4..=8).contains(&spitters.len()));
            assert!((1..=2).contains(&leviathans.len()));
            assert!(rippers.windows(2).all(|w| w[0] == w[1]), "all rippers in brood wave must have identical specs");
            assert!(spitters.windows(2).all(|w| w[0] == w[1]), "all spitters in brood wave must have identical specs");
            assert!(leviathans.windows(2).all(|w| w[0] == w[1]), "all leviathans in brood wave must have identical specs");
        }

        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn planet_infestation_harvests_stocks_and_devours_civilians_replicating_broods_with_zero_drift() {
        let mut world = make_7civ_world("p5a_biomass_harvest_seed");
        // Set up an infested frontier planet belonging to empire_1 while empire_1's capital sailors
        // remain embarked in space so `OriginCohort` conservation is tested under live infestation!
        let target_sys = world.polities["empire_1"].capital_system_id.clone();
        let target_pl = world.polities["empire_1"].capital_planet_id.clone();

        // Move empire_1's royal fleet to a distant peaceful system so empire_1's sailors stay alive
        // in space without 1-hop battle casualties while the brood infests `target_sys`!
        let far_sys = world.polities["empire_5"].capital_system_id.clone();
        let emp1_fids: Vec<String> = world.polities["empire_1"].fleets.keys().cloned().collect();
        for fid in emp1_fids {
            let sids = world.polities["empire_1"].fleets[&fid].ship_ids.clone();
            world
                .polities
                .get_mut("empire_1")
                .unwrap()
                .fleets
                .get_mut(&fid)
                .unwrap()
                .system_id = far_sys.clone();
            for sid in sids {
                world.assets.ships.get_mut(&sid).unwrap().location =
                    LocationId::System(far_sys.clone());
            }
        }

        // Force breach at `target_sys` on Day 0 with biomass just below 1-wave replication threshold
        configure_void_swarm_crisis(&mut world, true, 0, 10_000);
        world.governance.void_swarm.tremor_system_ids = vec![target_sys.clone()];
        step_void_swarm_day(&mut world).unwrap();
        assert_eq!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::BroodInvasion
        );
        world.governance.void_swarm.hive_biomass_units =
            world.data().void_swarm.brood_wave_biomass_cost - 220;

        let waves_before = world.governance.void_swarm.brood_waves_spawned;
        let pop_before = world.galaxy.planets[&target_pl].population;
        let civ_before = world.polities["empire_1"].pop_pools[&target_pl].civilian_persons;
        let total_persons_before =
            world.polities["empire_1"].pop_pools[&target_pl].total_persons();
        let assigned_before =
            world.polities["empire_1"].pop_pools[&target_pl].assigned_ship_persons;
        assert!(
            assigned_before > 0,
            "empire_1 must have active embarked sailors in space"
        );

        let food_before = world.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(target_sys.clone()),
            &ItemKey::resource("food"),
            None,
        );
        let min_before = world.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(target_sys.clone()),
            &ItemKey::resource("minerals"),
            None,
        );

        let weights = V2AiWeights::default();
        for _ in 0..8 {
            step_day_v2(&mut world, &weights).unwrap();
            verify_all_ship_cohorts_conserved(&world)
                .expect("zero human OriginCohort/PlanetPopPool drift during planet devouring");
            world
                .ledger
                .verify_invariants()
                .expect("zero mCr SFC drift during planet devouring");
        }

        let pop_after = world.galaxy.planets[&target_pl].population;
        let civ_after = world.polities["empire_1"].pop_pools[&target_pl].civilian_persons;
        let total_persons_after =
            world.polities["empire_1"].pop_pools[&target_pl].total_persons();
        let assigned_after =
            world.polities["empire_1"].pop_pools[&target_pl].assigned_ship_persons;
        let food_after = world.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(target_sys.clone()),
            &ItemKey::resource("food"),
            None,
        );
        let min_after = world.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(target_sys.clone()),
            &ItemKey::resource("minerals"),
            None,
        );

        assert!(
            food_after < food_before && min_after < min_before,
            "infesting swarm must harvest real planetary food & minerals stocks"
        );
        assert!(
            pop_after < pop_before && civ_after < civ_before,
            "infesting swarm must devour civilian population"
        );
        assert_eq!(
            assigned_after, assigned_before,
            "surface devouring must never touch embarked assigned_ship_persons"
        );
        assert_eq!(
            (pop_before - pop_after) * PERSONS_PER_POP,
            total_persons_before - total_persons_after,
            "PlanetNode.population and PlanetPopPool.total_persons() must decrease in exact 1 pop = 10 persons lockstep!"
        );
        assert!(
            world.governance.void_swarm.brood_waves_spawned > waves_before,
            "harvested biomass must replicate fresh homogeneous brood fleet waves!"
        );
    }

    #[test]
    fn destroying_swarm_fleets_and_purging_hive_nodes_transitions_to_purged() {
        let mut world = make_7civ_world("p5a_purge_victory_seed");
        configure_void_swarm_crisis(&mut world, true, 0, 10_000);
        step_void_swarm_day(&mut world).unwrap();
        assert_eq!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::BroodInvasion
        );
        assert!(!world.governance.void_swarm.hive_system_ids.is_empty());

        // Simulate coalition fleets destroying all Void Swarm ships and moving into every hive system!
        let swarm_ship_ids: Vec<String> = world
            .assets
            .ships
            .values()
            .filter(|s| is_void_swarm_owner(&s.owner))
            .map(|s| s.id.clone())
            .collect();
        assert!(!swarm_ship_ids.is_empty());
        for sid in &swarm_ship_ids {
            world.assets.ships.remove(sid);
        }
        if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
            for f in sw.fleets.values_mut() {
                f.ship_ids.clear();
            }
        }
        world.governance.void_swarm.brood_ships_destroyed_by_civs = swarm_ship_ids.len() as u32;

        // Place civilized fleets at all hive_system_ids to purge the spore hives
        let hive_sids: Vec<String> = world
            .governance
            .void_swarm
            .hive_system_ids
            .iter()
            .cloned()
            .collect();
        for (idx, hsid) in hive_sids.iter().enumerate() {
            let pid = format!("empire_{}", idx % 7);
            let fid = world.polities[&pid].fleets.keys().next().unwrap().clone();
            let ship_ids = world.polities[&pid].fleets[&fid].ship_ids.clone();
            if let Some(f) = world
                .polities
                .get_mut(&pid)
                .and_then(|p| p.fleets.get_mut(&fid))
            {
                f.system_id = hsid.clone();
                f.route.clear();
                f.travel_days_left = 0;
            }
            for sh_id in ship_ids {
                if let Some(sh) = world.assets.ships.get_mut(&sh_id) {
                    sh.location = LocationId::System(hsid.clone());
                }
            }
        }

        let weights = V2AiWeights::default();
        step_day_v2(&mut world, &weights).unwrap();

        assert_eq!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::Purged,
            "clearing all swarm ships and purging hive nodes must transition to Purged"
        );
        assert!(world.governance.void_swarm.hive_system_ids.is_empty());
        assert_eq!(world.governance.void_swarm.hive_biomass_units, 0);
        assert!(world.polities[VOID_SWARM_POLITY_ID].defeated);
        for idx in 0..7 {
            let pid = format!("empire_{idx}");
            assert_eq!(void_swarm_threat_bp_for_polity(&world, &pid), 0);
            assert_eq!(
                world.polities[&pid].diplomacy.get(VOID_SWARM_POLITY_ID),
                Some(&DiplomaticState::Peace),
                "purging Void Swarm must end permanent crisis war state for {pid}"
            );
        }
        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn seat_view_projection_diff_and_boarding_immunity_invariants() {
        let mut world = make_7civ_world("p5a_projection_and_boarding_seed");
        let lord_seat = Seat::Lord {
            polity_id: "empire_0".into(),
        };
        let v_dormant = project_seat_view(&world, &lord_seat);
        assert_eq!(v_dormant.void_swarm.stage, "dormant");
        assert_eq!(v_dormant.void_swarm.viewer_threat_bp, 0);

        let emp0_cap = world.polities["empire_0"].capital_system_id.clone();
        let emp0_fid = world.polities["empire_0"]
            .fleets
            .keys()
            .next()
            .unwrap()
            .clone();
        configure_void_swarm_crisis(&mut world, true, 0, 10_000);
        world.governance.void_swarm.tremor_system_ids = vec![emp0_cap.clone()];
        step_void_swarm_day(&mut world).unwrap();

        let v_inv = project_seat_view(&world, &lord_seat);
        let dirty = diff_seat_views(&v_dormant, &v_inv);
        assert!(
            dirty.contains(&"void_swarm".to_string()),
            "diff_seat_views must flag void_swarm section change"
        );
        assert_eq!(v_inv.void_swarm.stage, "brood_invasion");
        assert_eq!(v_inv.void_swarm.stage_label_zh, "噬星虫潮全面入侵");
        assert!(v_inv.void_swarm.active_brood_ships >= 17);
        assert!(v_inv.void_swarm.viewer_threat_bp >= 2_500);

        // Attempt to launch a human marine boarding assault against a small Ripper Corvette -> MUST reject!
        let swarm_corv_id = world
            .assets
            .ships
            .values()
            .find(|s| is_void_swarm_owner(&s.owner) && s.specs.hull_class == HullClass::Corvette)
            .unwrap()
            .id
            .clone();
        world.assets.ships.get_mut(&swarm_corv_id).unwrap().hp_milli = 10_000;
        let board_corv_res = launch_marine_boarding_assault(
            &mut world,
            "empire_0",
            &emp0_fid,
            &swarm_corv_id,
            true,
        );
        assert!(
            board_corv_res.is_err(),
            "Small Void Bio-Swarm Ripper Corvettes must remain unboardable"
        );
        // Attempt `CaptureHull` against a large Bio-Leviathan -> MUST reject (`can_capture_hull == false`)!
        let swarm_levi_id = world
            .assets
            .ships
            .values()
            .find(|s| is_void_swarm_owner(&s.owner) && s.specs.hull_class == HullClass::Battleship)
            .unwrap()
            .id
            .clone();
        world.assets.ships.get_mut(&swarm_levi_id).unwrap().hp_milli = 10_000;
        let board_res = crate::v2::boarding_combat::launch_boarding_assault_with_plan(
            &mut world,
            "empire_0",
            &emp0_fid,
            &swarm_levi_id,
            crate::v2::boarding_combat::BoardingMissionPlan::CaptureHull,
            true,
        );
        assert!(
            board_res.is_err(),
            "human marines must never CaptureHull alien bio-swarm organisms into human cohorts"
        );
        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn void_swarm_brood_ships_do_not_panic_space_city_daily_or_monthly() {
        let mut world = make_7civ_world("p5a_space_city_void_swarm_regression");
        let emp0_cap = world.polities["empire_0"].capital_system_id.clone();
        configure_void_swarm_crisis(&mut world, true, 0, 10_000);
        world.governance.void_swarm.tremor_system_ids = vec![emp0_cap.clone()];
        step_void_swarm_day(&mut world).unwrap();

        let swarm_ids: Vec<String> = world
            .assets
            .ships
            .values()
            .filter(|s| is_void_swarm_owner(&s.owner))
            .map(|s| s.id.clone())
            .collect();
        assert!(!swarm_ids.is_empty(), "expected spawned void_swarm brood ships");

        // Place brood ships over an operational habitable planet & clear any battle lock so port-call path runs.
        world.battles.clear();
        for sid in &swarm_ids {
            if let Some(sh) = world.assets.ships.get_mut(sid) {
                sh.location = LocationId::System(emp0_cap.clone());
            }
        }
        // Explicitly verify step_space_city_day and settle_space_city_month complete cleanly without panicking.
        crate::v2::space_city::step_space_city_day(&mut world).unwrap();
        crate::v2::space_city::settle_space_city_month(&mut world).unwrap();
        for sid in &swarm_ids {
            assert!(
                !world.assets.space_cities.contains_key(sid),
                "biological void_swarm ship {sid} must not be initialized as a human space city"
            );
        }
        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn p1_recurring_swarm_cycle2_mutates_strain_resets_autopsy_15pct_and_recovers_devoured_planet() {
        let mut world = make_7civ_world("p1_swarm_recurring_cycle2");
        let mut host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(
            sc_v2_data::types::CompiledV2Data::official_base(),
        )
        .unwrap();

        // Simulate Cycle 1 already Purged with 100% bio-autopsy and one devoured planet
        let devoured_pl = world
            .galaxy
            .planets
            .values()
            .find(|p| p.owner_polity.is_none() && p.population == 0)
            .map(|p| p.id.clone())
            .expect("need an unowned planet for biosphere recovery check");
        if let Some(pl) = world.galaxy.planets.get_mut(&devoured_pl) {
            pl.stage = ColonizationStage::Claimed;
        }
        world.clock.day = 600 * DAYS_PER_MONTH_V2;
        world.governance.void_swarm.enabled = true;
        world.governance.void_swarm.stage = VoidSwarmStage::Purged;
        world.governance.void_swarm.cycle_count = 1;
        world.governance.void_swarm.total_cycles_purged = 1;
        world.governance.void_swarm.active_strain_id = "chitin_carapace".to_string();
        world.governance.void_swarm.weakness_intel_bp = 10_000;
        world.governance.void_swarm.galaxy_bio_excision_bonus_bp = 2_400;
        world.governance.void_swarm.devoured_planet_ids.insert(devoured_pl.clone());
        world
            .governance
            .void_swarm
            .devoured_planet_recovery_month
            .insert(devoured_pl.clone(), 600 + 360);

        // 1. Slot 9a schedules Cycle 2 within [600..1200] months and picks a DIFFERENT biological strain!
        run_swarm_director_month(&mut world, &mut host).unwrap();
        let next_m = world
            .governance
            .void_swarm
            .next_trigger_month
            .expect("Cycle 2 must be scheduled");
        assert!(
            next_m >= 600 + 600 && next_m <= 600 + 1200,
            "Cycle 2 next_trigger_month={next_m} outside 50-100y window"
        );
        assert_ne!(
            world.governance.void_swarm.active_strain_id,
            "chitin_carapace",
            "Cycle 2 must mutate to a different strain"
        );

        // 2. Advance 360 months -> devoured planet recovers biosphere cleanly with 0 cohort drift!
        world.clock.day = (600 + 360) * DAYS_PER_MONTH_V2;
        settle_void_swarm_month(&mut world).unwrap();
        assert!(!world.governance.void_swarm.devoured_planet_ids.contains(&devoured_pl));
        assert_eq!(world.galaxy.planets[&devoured_pl].stage, ColonizationStage::Unexplored);

        // 3. Advance to next_m -> Cycle 2 launches with mutated strain & 15% archived gene baseline!
        world.clock.day = u64::from(next_m) * DAYS_PER_MONTH_V2;
        let notes = run_swarm_director_month(&mut world, &mut host).unwrap();
        assert_eq!(world.governance.void_swarm.stage, VoidSwarmStage::BroodInvasion);
        assert_eq!(world.governance.void_swarm.cycle_count, 2);
        assert!(
            world.governance.void_swarm.weakness_intel_bp <= 1_500,
            "Cycle 2 autopsy must reset to <= 15% archived baseline, got {}",
            world.governance.void_swarm.weakness_intel_bp
        );
        assert!(notes.iter().any(|n| n.contains("第 2 轮噬星虫潮变异株系")));

        // 4. Verify example_fast_crises 20-line Mod shrinks recurrence window without recompiling Rust!
        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let mod_data = sc_v2_data::types::CompiledV2Data::load_from_dirs(
            &repo_root.join("data/v2"),
            &repo_root.join("scripts/v2"),
            &[repo_root.join("mods/example_fast_crises")],
        )
        .expect("mods/example_fast_crises must compile cleanly");
        assert_eq!(mod_data.void_swarm.recurrence_min_months, 480);
        assert_eq!(mod_data.void_swarm.recurrence_max_months, 720);
        use crate::v2::policy_host::PolicyHost;
        let mut mod_world = make_7civ_world("p1_fast_mod_runtime");
        let mut mod_host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(mod_data.clone()).unwrap();
        mod_world.bind_runtime(mod_data, mod_host.luts());
        mod_world.clock.day = 400 * DAYS_PER_MONTH_V2;
        mod_world.governance.void_swarm.stage = VoidSwarmStage::Purged;
        mod_world.governance.void_swarm.cycle_count = 1;
        run_swarm_director_month(&mut mod_world, &mut mod_host).unwrap();
        let mod_next = mod_world.governance.void_swarm.next_trigger_month.unwrap();
        assert!(
            (880..=1120).contains(&mod_next),
            "20-line Mod must shorten Swarm recurrence to [880..1120], got {mod_next}"
        );

        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn cycle2_brood_invasion_occupies_zero_hp_breakaway_system_and_marches_onward() {
        let mut world = make_7civ_world("p5a_cycle2_zero_hp_breakaway_deadlock");
        world.rules_cfg.require_ground_invasion_for_operational_planets = true;

        // 1. Simulate Cycle 1 already Purged (`void_swarm.defeated = true`, all polities at Peace).
        let cap0 = world.polities["empire_0"].capital_system_id.clone();
        ensure_void_swarm_polity_and_war_state(&mut world, &cap0);
        world.governance.void_swarm.stage = VoidSwarmStage::Purged;
        world.governance.void_swarm.cycle_count = 1;
        world.governance.void_swarm.total_cycles_purged = 1;
        if let Some(sw) = world.polities.get_mut(VOID_SWARM_POLITY_ID) {
            sw.defeated = true;
            sw.fleets.clear();
            for d in sw.diplomacy.values_mut() {
                *d = DiplomaticState::Peace;
            }
        }
        for pol in world.polities.values_mut() {
            if pol.id != VOID_SWARM_POLITY_ID {
                pol.diplomacy
                    .insert(VOID_SWARM_POLITY_ID.to_string(), DiplomaticState::Peace);
            }
        }

        // 2. Create a newly-formed breakaway human polity (`breakaway_1`) AFTER Cycle 1,
        //    with NO void_swarm war entry, owning an undefended system whose starbase is already at 0 HP
        //    and holding an operational human planet (the exact trigger for the old `derive_system_occupation` bug!).
        let target_sys = world
            .galaxy
            .systems
            .values()
            .find(|s| {
                s.owner_polity.is_none()
                    && !s.planet_ids.is_empty()
                    && !s.neighbors.is_empty()
                    && s.id != cap0
            })
            .map(|s| s.id.clone())
            .expect("need an unowned system with a planet and neighbor");
        let target_pl = world.galaxy.systems[&target_sys].planet_ids[0].clone();
        if let Some(sys) = world.galaxy.systems.get_mut(&target_sys) {
            sys.owner_polity = Some("breakaway_1".to_string());
            sys.occupied_by = None;
            sys.orbital_control_by = None;
            sys.starbase_hp = 0;
            sys.starbase_max_hp = 500_000;
        }
        if let Some(pl) = world.galaxy.planets.get_mut(&target_pl) {
            pl.owner_polity = Some("breakaway_1".to_string());
            pl.stage = ColonizationStage::Operational;
            pl.population = 400;
        }
        let mut breakaway_pools = BTreeMap::new();
        breakaway_pools.insert(
            target_pl.clone(),
            crate::v2::types::PlanetPopPool {
                civilian_persons: 400 * PERSONS_PER_POP,
                ..Default::default()
            },
        );
        world.polities.insert(
            "breakaway_1".to_string(),
            PolityState {
                id: "breakaway_1".to_string(),
                name: "外环独立同盟".to_string(),
                color: "#22c55e".to_string(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: "balanced".into(),
                },
                capital_system_id: target_sys.clone(),
                capital_planet_id: target_pl.clone(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::ZERO,
                fiscal: Vic3FiscalPolicy::from_data(world.data()),
                diplomacy: BTreeMap::new(),
                pop_pools: breakaway_pools,
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::ZERO,
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        // 3. Enter Cycle 2 BroodInvasion and place 2 brood fleets at undefended `target_sys` (`sb_hp == 0, occ == None`).
        world.governance.void_swarm.stage = VoidSwarmStage::BroodInvasion;
        world.governance.void_swarm.cycle_count = 2;
        world.governance.void_swarm.brood_waves_spawned = 0;
        world.governance.void_swarm.hive_system_ids.clear();
        ensure_void_swarm_polity_and_war_state(&mut world, &target_sys);

        // Verify `void_swarm` is revived (`!defeated`) and mutually at War with the newly-formed breakaway polity!
        assert!(!world.polities[VOID_SWARM_POLITY_ID].defeated);
        assert!(military::polities_at_war(
            &world,
            VOID_SWARM_POLITY_ID,
            "breakaway_1"
        ));
        assert!(matches!(
            world.polities["breakaway_1"]
                .diplomacy
                .get(VOID_SWARM_POLITY_ID),
            Some(DiplomaticState::War { .. })
        ));
        assert!(matches!(
            world.polities[VOID_SWARM_POLITY_ID]
                .diplomacy
                .get("breakaway_1"),
            Some(DiplomaticState::War { .. })
        ));

        let fid1 = spawn_homogeneous_brood_fleet(&mut world, &target_sys, 1_800).unwrap();
        let fid2 = spawn_homogeneous_brood_fleet(&mut world, &target_sys, 1_800).unwrap();

        // 4. Run `military::step_military_day` directly: Case C MUST set `occupied_by = Some("void_swarm")`
        //    and MUST NOT let `derive_system_occupation` overwrite it back to `None`!
        let _ = military::step_military_day(&mut world);
        assert_eq!(
            world.galaxy.systems[&target_sys].occupied_by.as_deref(),
            Some(VOID_SWARM_POLITY_ID),
            "Cycle-2 Swarm at sb_hp==0 undefended breakaway system must stick occupied_by=Some(void_swarm)"
        );
        assert_eq!(
            world.galaxy.systems[&target_sys]
                .orbital_control_by
                .as_deref(),
            Some(VOID_SWARM_POLITY_ID)
        );

        // 5. Run `step_void_swarm_day`: Swarm registers `target_sys` as an active hive and dispatches
        //    surplus brood fleet(s) onward (`!route.is_empty()`) instead of deadlocking at `route_len=0`!
        step_void_swarm_day(&mut world).unwrap();
        assert!(world
            .governance
            .void_swarm
            .hive_system_ids
            .contains(&target_sys));
        let sw_pol = &world.polities[VOID_SWARM_POLITY_ID];
        let marching = [!sw_pol.fleets[&fid1].route.is_empty(), !sw_pol.fleets[&fid2].route.is_empty()];
        assert!(
            marching.iter().any(|&m| m),
            "at least one Cycle-2 Swarm brood fleet must march onward to the next target system"
        );

        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn void_swarm_json_and_lua_hot_reload_drives_tremor_lead_biomass_cost_and_metabolism() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_7civ_world("swarm_hot_reload_seed");
        configure_void_swarm_crisis(&mut w, true, 100, 10_000);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-swarm-override", custom.bundle_hash);
        custom.void_swarm.tremor_lead_months = 30;
        custom.void_swarm.brood_wave_biomass_cost = 4_100;
        *custom
            .merged_json_root
            .pointer_mut("/crises/void_swarm/tremor_lead_months")
            .unwrap() = serde_json::json!(30);
        *custom
            .merged_json_root
            .pointer_mut("/crises/void_swarm/brood_wave_biomass_cost")
            .unwrap() = serde_json::json!(4_100);
        *custom
            .merged_json_root
            .pointer_mut("/crises/void_swarm/harvest_and_metabolism/monthly_passive_biomass_per_hive")
            .unwrap() = serde_json::json!(333);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let view = project_void_swarm_crisis(&w, &Seat::System);
        assert_eq!(view.tremor_start_month, 70);
        assert_eq!(view.next_wave_biomass_threshold, 4_100);
    }

    #[test]
    fn swarm_sweeps_undevoured_occupied_hives_and_fans_out_via_baked_json_rules() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_7civ_world("swarm_undevoured_fanout_seed");
        w.governance.void_swarm.stage = VoidSwarmStage::BroodInvasion;
        w.governance.void_swarm.cycle_count = 2;
        // Clear initial ships/fleets so all occupied human systems are undefended (`has_enemy_fleet == false`)
        // and we test pure undevoured occupied-hive sweeping & `max_fleets_per_undefended_prey` fan-out!
        w.assets.ships.clear();
        w.assets.ship_cohorts.clear();
        for p in w.polities.values_mut() {
            p.fleets.clear();
            for pool in p.pop_pools.values_mut() {
                pool.civilian_persons += pool.assigned_ship_persons;
                pool.assigned_ship_persons = 0;
            }
        }

        // Paint EVERY civilized system as `occupied_by = Some("void_swarm")` (simulating late-wave sweep),
        // while keeping living civilian populations on planets and parking 2 idle brood fleets at `start_sys`.
        let civ_populated_systems: Vec<String> = w
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity
                    .as_deref()
                    .is_some_and(|o| !crate::v2::wild_factions::is_non_civilized_polity(o))
                    && s.planet_ids.iter().any(|pid| {
                        w.galaxy
                            .planets
                            .get(pid)
                            .is_some_and(|pl| pl.population > 0)
                    })
            })
            .map(|s| s.id.clone())
            .collect();
        assert!(civ_populated_systems.len() >= 3);
        let start_sys = civ_populated_systems[0].clone();

        for sys in w.galaxy.systems.values_mut() {
            if sys.owner_polity.is_some() {
                sys.occupied_by = Some(VOID_SWARM_POLITY_ID.to_string());
                sys.starbase_hp = 0;
            }
        }
        // Strip civilian population ONLY at `start_sys` so both parked fleets must seek other undevoured occupied hives!
        for pl_id in w.galaxy.systems[&start_sys].planet_ids.clone() {
            if let Some(own) = w.galaxy.planets[&pl_id].owner_polity.clone() {
                if let Some(pool) = w.polities.get_mut(&own).and_then(|p| p.pop_pools.get_mut(&pl_id)) {
                    let moved = pool.civilian_persons;
                    pool.civilian_persons = 0;
                    pool.naval_reserve_persons += moved;
                }
                w.galaxy.planets.get_mut(&pl_id).unwrap().population = 0;
            }
        }

        ensure_void_swarm_polity_and_war_state(&mut w, &start_sys);
        let f1 = spawn_homogeneous_brood_fleet(&mut w, &start_sys, 1_800).unwrap();
        let f2 = spawn_homogeneous_brood_fleet(&mut w, &start_sys, 1_800).unwrap();

        dispatch_idle_brood_fleets_day(&mut w);
        let d1 = w.polities[VOID_SWARM_POLITY_ID].fleets[&f1].route.last().cloned();
        let d2 = w.polities[VOID_SWARM_POLITY_ID].fleets[&f2].route.last().cloned();
        assert!(
            d1.is_some() && d2.is_some(),
            "Swarm fleets must target undevoured occupied planets instead of freezing at route_len=0"
        );
        assert_ne!(
            d1, d2,
            "Default max_fleets_per_undefended_prey=1 must fan 2 brood waves out onto distinct targets"
        );

        // Hot-reload `max_fleets_per_undefended_prey = 3` in JSON + re-bake LUTs -> both fleets now stack on the nearest target!
        for fid in [&f1, &f2] {
            let flt = w
                .polities
                .get_mut(VOID_SWARM_POLITY_ID)
                .unwrap()
                .fleets
                .get_mut(fid)
                .unwrap();
            flt.route.clear();
            flt.travel_days_left = 0;
        }
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-swarm-stack3", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/crises/void_swarm/brood_routing/max_fleets_per_undefended_prey")
            .unwrap() = serde_json::json!(3);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        dispatch_idle_brood_fleets_day(&mut w);
        let d1_after = w.polities[VOID_SWARM_POLITY_ID].fleets[&f1].route.last().cloned();
        let d2_after = w.polities[VOID_SWARM_POLITY_ID].fleets[&f2].route.last().cloned();
        assert_eq!(
            d1_after, d2_after,
            "Hot-reloaded max_fleets_per_undefended_prey=3 must immediately allow brood fleet stacking!"
        );
    }

    #[test]
    fn abandoned_swarm_occupied_living_system_reclaims_orbit_and_respects_hot_reload() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;
        let mut w = make_7civ_world("swarm_abandon_reclaim_hotreload");
        trigger_brood_invasion(&mut w).unwrap();

        let emp0_cap_sys = w.polities["empire_0"].capital_system_id.clone();
        let emp1_cap_sys = w.polities["empire_1"].capital_system_id.clone();

        // Find a third system owned by empire_0 with no operational living planets (or force pop=0) to represent a devoured dead world.
        let dead_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| {
                s.id != emp0_cap_sys
                    && s.id != emp1_cap_sys
                    && s.owner_polity.as_deref() == Some("empire_0")
                    && !s.planet_ids.iter().any(|pid| {
                        w.galaxy.planets.get(pid).is_some_and(|p| {
                            p.stage == ColonizationStage::Operational && p.population > 0
                        })
                    })
            })
            .map(|s| s.id.clone());

        // Clear all swarm ships out of `emp0_cap_sys` & `emp1_cap_sys` and move a real swarm fleet into a different system.
        let away_sys = w
            .galaxy
            .systems
            .keys()
            .find(|s| **s != emp0_cap_sys && **s != emp1_cap_sys && Some((*s).clone()) != dead_sys)
            .unwrap()
            .clone();
        if let Some(sw) = w.polities.get_mut(VOID_SWARM_POLITY_ID) {
            for flt in sw.fleets.values_mut() {
                flt.system_id = away_sys.clone();
                flt.route.clear();
                flt.travel_days_left = 0;
                for sid in &flt.ship_ids {
                    if let Some(sh) = w.assets.ships.get_mut(sid) {
                        sh.location = LocationId::System(away_sys.clone());
                    }
                }
            }
        }

        // Mark `emp0_cap_sys` (living capital, 0 swarm ships) & `away_sys` (guarded by swarm fleet) as swarm-occupied.
        for sid in [&emp0_cap_sys, &away_sys] {
            if let Some(sys) = w.galaxy.systems.get_mut(sid) {
                sys.owner_polity = Some("empire_0".into());
                sys.occupied_by = Some(VOID_SWARM_POLITY_ID.into());
                sys.orbital_control_by = Some(VOID_SWARM_POLITY_ID.into());
                sys.starbase_hp = 0;
                sys.starbase_max_hp = 2_000_000;
            }
            w.governance.void_swarm.hive_system_ids.insert(sid.clone());
        }
        if let Some(ref dsid) = dead_sys {
            if let Some(sys) = w.galaxy.systems.get_mut(dsid) {
                sys.occupied_by = Some(VOID_SWARM_POLITY_ID.into());
                sys.starbase_hp = 0;
            }
            w.governance.void_swarm.hive_system_ids.insert(dsid.clone());
        }

        // Default JSON (`abandoned_living_starbase_restore_pct = 15`): living abandoned capital reclaims to 300_000 HP!
        settle_void_swarm_month(&mut w).unwrap();
        assert_eq!(
            w.galaxy.systems[&emp0_cap_sys].occupied_by, None,
            "Abandoned living capital with 0 swarm ships must reclaim orbit!"
        );
        assert_eq!(w.galaxy.systems[&emp0_cap_sys].starbase_hp, 300_000);
        assert_eq!(
            w.galaxy.systems[&away_sys].occupied_by.as_deref(),
            Some(VOID_SWARM_POLITY_ID),
            "System guarded by active Swarm fleet must remain occupied!"
        );
        if let Some(ref dsid) = dead_sys {
            assert_eq!(
                w.galaxy.systems[dsid].occupied_by.as_deref(),
                Some(VOID_SWARM_POLITY_ID),
                "Devoured system with 0 living operational planets must stay infested!"
            );
        }

        // Hot-reload `abandoned_living_starbase_restore_pct = 40` in JSON without recompiling Rust!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-swarm-reclaim40", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/crises/void_swarm/harvest_and_metabolism/abandoned_living_starbase_restore_pct")
            .unwrap() = serde_json::json!(40);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        if let Some(sys) = w.galaxy.systems.get_mut(&emp1_cap_sys) {
            sys.occupied_by = Some(VOID_SWARM_POLITY_ID.into());
            sys.starbase_hp = 0;
            sys.starbase_max_hp = 2_000_000;
        }
        settle_void_swarm_month(&mut w).unwrap();
        assert_eq!(w.galaxy.systems[&emp1_cap_sys].occupied_by, None);
        assert_eq!(
            w.galaxy.systems[&emp1_cap_sys].starbase_hp, 800_000,
            "Hot-reloaded abandoned_living_starbase_restore_pct=40 must immediately restore 40% starbase HP!"
        );
    }
}

