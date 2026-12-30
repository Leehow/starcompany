//! Four Original Deep-Space Wild Factions (`铁牙孢子战帮`, `织星古舟遗裔`, `硅枢铸炉修会`, `裂隙熵蚀战团`).
//!
//! Hard Engineering Invariants (`06_final_design.md`):
//! - 100% pure-integer deterministic Rust (`Milli(i64)` / `i64` / `i128` / `bp`, `BTreeMap` / `BTreeSet` ONLY).
//! - 100% original StarCompany in-universe Chinese/English terminology (ZERO external IP names!).
//! - 100% SFC Money Conservation (`0 mCr` External drift): ZERO new `AccountId` variants! All player/AI
//!   charters, star-chart purchases, relic forge exchanges, redirect tributes, and corruption purges
//!   settle through existing funded `Polity` / `Corp` / `Households` accounts.
//! - 100% Natural-Person Conservation (`0 persons` drift): Wild faction fleets are non-human zero-crew
//!   entities (`crew_nominal = 0`, `crew_assigned = 0`, ZERO entries in human `ship_cohorts`) with
//!   explicit `FactionCombatCapabilities`, filtered cleanly out of `current_civilized_galaxy_fleet_power`.
//! - Asymmetric negative-feedback ecologies so all 4 factions stay lively across 100 years without
//!   infinite snowballing or wiping out the 7 empires before Year 20, and remain genuinely purgeable!

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::boarding_combat::{BoardingMissionPlan, SabotageTarget};
use crate::v2::crisis_budget;
use crate::v2::ground_warfare::GroundUnitKind;
use crate::v2::military;
use crate::v2::occupation;
use crate::v2::planet_surface::{ClimateZone, SurfaceTerrainKind};
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, DiplomaticState, FleetDoctrine, FleetV2,
    FrozenShipSpecs, HullClass, LocationId, OwnerId, PlanetId, PlanetNode, PolityId, PolityState,
    Seat, SeatCommand, ShipId, ShipInstance, SystemId, Vic3FiscalPolicy, WorldV2,
};
use crate::v2::void_swarm::{VoidSwarmStage, VOID_SWARM_POLITY_ID};

pub const WILD_IRONFANG_ID: &str = "ironfang_holds";
pub const WILD_STARWEAVE_ID: &str = "starweave_court";
pub const WILD_SILICANT_ID: &str = "silicant_concord";
pub const WILD_INVERSEWAKE_ID: &str = "inversewake_covenant";

pub const WILD_WAKE_MONTH: u32 = 36; // Year 3: keeps Day-0 7-civ genesis tests & starter tutorials clean!
pub const STARWEAVE_TOTAL_SOULS: i64 = 18_000;
pub const STARWEAVE_CORVETTE_SOULS: i64 = 500;
pub const STARWEAVE_CRUISER_SOULS: i64 = 1_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactionCombatCapabilities {
    pub uses_human_population: bool,
    pub can_board: bool,
    pub can_be_boarded: bool,
    pub can_capture_hull: bool,
}

#[inline]
pub fn is_wild_faction_polity(polity_id: &str) -> bool {
    matches!(
        polity_id,
        WILD_IRONFANG_ID | WILD_STARWEAVE_ID | WILD_SILICANT_ID | WILD_INVERSEWAKE_ID
    )
}

#[inline]
pub fn is_non_civilized_polity(polity_id: &str) -> bool {
    polity_id == VOID_SWARM_POLITY_ID || is_wild_faction_polity(polity_id)
}

#[inline]
pub fn is_non_civilized_owner(owner: &OwnerId) -> bool {
    matches!(owner, OwnerId::Polity(pid) if is_non_civilized_polity(pid))
}

pub fn faction_combat_capabilities(polity_id: &str) -> FactionCombatCapabilities {
    if polity_id == VOID_SWARM_POLITY_ID {
        // Void Bio-Swarm Cruiser & Battleship Leviathans support special-ops boarding ONLY (`VisceralSample` / `DestroyShip`),
        // strictly gated by `boarding_combat::boarding_policy` (`Corvette` denied, `can_capture_hull == false`!).
        FactionCombatCapabilities {
            uses_human_population: false,
            can_board: false,
            can_be_boarded: true,
            can_capture_hull: false,
        }
    } else if polity_id == WILD_INVERSEWAKE_ID {
        FactionCombatCapabilities {
            uses_human_population: false,
            can_board: true,
            can_be_boarded: true,
            can_capture_hull: false,
        }
    } else if is_wild_faction_polity(polity_id) {
        FactionCombatCapabilities {
            uses_human_population: false,
            can_board: true,
            can_be_boarded: true,
            can_capture_hull: true,
        }
    } else {
        FactionCombatCapabilities {
            uses_human_population: true,
            can_board: true,
            can_be_boarded: true,
            can_capture_hull: true,
        }
    }
}

// ============================= 1. Persistent State =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WildFactionKind {
    IronfangHolds,
    StarweaveCourt,
    SilicantConcord,
    InversewakeCovenant,
}

impl WildFactionKind {
    pub const ALL: [Self; 4] = [
        Self::IronfangHolds,
        Self::StarweaveCourt,
        Self::SilicantConcord,
        Self::InversewakeCovenant,
    ];

    pub fn polity_id(self) -> &'static str {
        match self {
            Self::IronfangHolds => WILD_IRONFANG_ID,
            Self::StarweaveCourt => WILD_STARWEAVE_ID,
            Self::SilicantConcord => WILD_SILICANT_ID,
            Self::InversewakeCovenant => WILD_INVERSEWAKE_ID,
        }
    }

    pub fn parse_id(s: &str) -> Result<Self, CoreError> {
        match s.trim() {
            WILD_IRONFANG_ID => Ok(Self::IronfangHolds),
            WILD_STARWEAVE_ID => Ok(Self::StarweaveCourt),
            WILD_SILICANT_ID => Ok(Self::SilicantConcord),
            WILD_INVERSEWAKE_ID => Ok(Self::InversewakeCovenant),
            _ => Err(CoreError::InvalidAction(format!("未知野生阵营标识: {s}"))),
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::IronfangHolds => "铁牙孢子战帮",
            Self::StarweaveCourt => "织星古舟遗裔",
            Self::SilicantConcord => "硅枢铸炉修会",
            Self::InversewakeCovenant => "裂隙熵蚀战团",
        }
    }

    pub fn color_hex(self) -> &'static str {
        match self {
            Self::IronfangHolds => "#65a30d",
            Self::StarweaveCourt => "#22d3ee",
            Self::SilicantConcord => "#f97316",
            Self::InversewakeCovenant => "#9333ea",
        }
    }

    pub fn archetype_summary_zh(self) -> &'static str {
        match self {
            Self::IronfangHolds => "废料拼装与孢子繁殖的狂暴劫掠部族：越战越狂、闲置内耗；可缴「转向贡金」避战引祸邻邦，或清剿夺取合金废料",
            Self::StarweaveCourt => "人口极稀少且难补充的古老星舟遗民：舰船极速高闪避；可购买「深空星图」或雇佣精锐护航突击队",
            Self::SilicantConcord => "盘踞熔岩/荒岩锻炉的硅基义体技术教团：免疫极温毒雾与真空；可与其进行「遗物铸炉技贸」加速巨企研发，或发动圣战夺取遗物",
            Self::InversewakeCovenant => "潜伏亚空间裂隙并腐化低幸福星球的异端战团：散发熵蚀恐惧冲击；须派遣曜髓基因禁卫清剿或执行「行星净化清扫」",
        }
    }

    pub fn signature_units(self) -> [GroundUnitKind; 3] {
        match self {
            Self::IronfangHolds => [
                GroundUnitKind::IronfangMob,
                GroundUnitKind::IronfangSlagLobber,
                GroundUnitKind::IronfangJuggernaut,
            ],
            Self::StarweaveCourt => [
                GroundUnitKind::StarweaveBlade,
                GroundUnitKind::StarweaveVoidStrand,
                GroundUnitKind::StarweaveCrystalGuard,
            ],
            Self::SilicantConcord => [
                GroundUnitKind::SilicantCyberGuard,
                GroundUnitKind::SilicantAnvilWalker,
                GroundUnitKind::SilicantSearAdept,
            ],
            Self::InversewakeCovenant => [
                GroundUnitKind::InverseHushZealot,
                GroundUnitKind::InverseRiftStalker,
                GroundUnitKind::InverseBoneGuard,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WildInvasionPhase {
    #[default]
    Dormant,
    Probing,
    ActiveInvasion,
    CoolingDown,
    Purged,
}

impl WildInvasionPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dormant => "dormant",
            Self::Probing => "probing",
            Self::ActiveInvasion => "active_invasion",
            Self::CoolingDown => "cooling_down",
            Self::Purged => "purged",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Dormant => "蛰伏蓄力",
            Self::Probing => "边境试探",
            Self::ActiveInvasion => "全面大远征",
            Self::CoolingDown => "整补休整",
            Self::Purged => "已被肃清",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildFactionState {
    pub kind: WildFactionKind,
    pub enclave_system_id: SystemId,
    pub enclave_planet_id: PlanetId,
    pub purged: bool,
    /// Asymmetric primary ecological stock:
    /// - Ironfang: scrap biomass (`0..=12_000`, decays `-8%/mo` via idle infighting!)
    /// - Starweave: finite precious `ark_souls` free reserve (`free + committed + lost == 18_000`, ZERO free growth!)
    /// - Silicant: enclave `forge_ore_stock` (`0..=10_000`, fed by enclave & occupied mineral worlds)
    /// - Inversewake: harvested `rift_entropy_charge` (`0..=10_000`, fed by planetary corruption & occupied worlds)
    pub ecological_stock: i64,
    /// Ironfang momentum (`0..=10_000 bp`) or Silicant relic vault count / faction readiness.
    pub momentum_bp: u32,
    pub enclave_fort_level: u8,
    pub enclave_garrison: BTreeMap<GroundUnitKind, i64>,
    /// Per-polity diplomatic truce until month (`Ironfang` redirect tribute / peaceful pact).
    #[serde(default)]
    pub truce_until_month: BTreeMap<PolityId, u32>,
    /// Per-polity hostile crusade flag (`true` = open total war).
    #[serde(default)]
    pub crusade_enemies: BTreeSet<PolityId>,
    #[serde(default)]
    pub raids_launched: u32,
    #[serde(default)]
    pub contracts_fulfilled: u32,
    #[serde(default)]
    pub last_action_month: u32,
    // --- [wild-invasions-v2] Asymmetric Crusade State Machine & Honest Starweave Soul Conservation ---
    #[serde(default)]
    pub invasion_phase: WildInvasionPhase,
    #[serde(default)]
    pub crusade_target_polity: Option<PolityId>,
    #[serde(default)]
    pub crusade_started_month: u32,
    #[serde(default)]
    pub last_major_win_month: u32,
    #[serde(default)]
    pub crusades_launched: u32,
    #[serde(default)]
    pub planets_captured_total: u32,
    /// Starweave committed souls deployed in ships + enclave garrison (so `free + committed + lost == initial`!).
    #[serde(default)]
    pub starweave_souls_committed: i64,
    #[serde(default)]
    pub starweave_souls_lost: i64,
    /// Snapshot of `starweave_souls_lost` when the current `ProphecyStrike` started (15% loss triggers clean withdrawal).
    #[serde(default)]
    pub strike_start_souls_lost: i64,
    // --- [P1 400-year Deep-Space Resurgence & Sister-Ark Soul Conservation] ---
    #[serde(default)]
    pub resurgence_due_month: Option<u32>,
    #[serde(default)]
    pub resurgence_count: u32,
    /// Cumulative finite soul pool across initial Ark + any deep-space Sister-Arks (`free + committed + lost == pool`, 0 free growth!).
    #[serde(default = "default_starweave_ark_pool")]
    pub starweave_total_ark_pool: i64,
}

fn default_starweave_ark_pool() -> i64 {
    18_000
}

fn default_wild_power_scale_bp() -> i64 {
    10_000
}

impl WildFactionState {
    #[inline]
    pub fn is_active_invasion(&self) -> bool {
        !self.purged && self.invasion_phase == WildInvasionPhase::ActiveInvasion
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildFactionsBook {
    #[serde(default = "default_true_wf")]
    pub enabled: bool,
    #[serde(default)]
    pub awakened: bool,
    pub factions: BTreeMap<PolityId, WildFactionState>,
    /// Planetary Inversewake entropy corruption (`0..=10_000 bp`, keyed by `planet_id`).
    #[serde(default)]
    pub planetary_corruption_bp: BTreeMap<PlanetId, u32>,
    /// Per-planet raid/purge immunity cooldown until day (prevents self-amplifying Inversewake loops!).
    #[serde(default)]
    pub corruption_cooldown_until_day: BTreeMap<PlanetId, u64>,
    /// One-time salvaged battle IDs so Ironfang never double-harvests the same wreck!
    #[serde(default)]
    pub salvaged_battle_ids: BTreeSet<String>,
    #[serde(default)]
    pub total_purges_performed: u32,
    // --- [P1 400-year Rotating Minor Crises & Dynamic Composite Scaling] ---
    #[serde(default)]
    pub rotation_queue: Vec<PolityId>,
    #[serde(default)]
    pub peak_galactic_composite_power: i64,
    #[serde(default = "default_wild_power_scale_bp")]
    pub last_wild_power_scale_bp: i64,
    #[serde(default)]
    pub total_resurgences: u32,
}

fn default_true_wf() -> bool {
    true
}

impl Default for WildFactionsBook {
    fn default() -> Self {
        Self {
            enabled: true,
            awakened: false,
            factions: BTreeMap::new(),
            planetary_corruption_bp: BTreeMap::new(),
            corruption_cooldown_until_day: BTreeMap::new(),
            salvaged_battle_ids: BTreeSet::new(),
            total_purges_performed: 0,
            rotation_queue: Vec::new(),
            peak_galactic_composite_power: 0,
            last_wild_power_scale_bp: 10_000,
            total_resurgences: 0,
        }
    }
}

// ============================= 2. Cross-Module Helpers & Enclave Garrison Bridge =============================

/// Deterministic non-human ship interior garrison scaled by `hull_class` using `kind.signature_units()`
/// and `wild_factions.json` `ship_garrison_per_scale`, restricted strictly to `corridor_deployable` branches.
pub fn wild_ship_garrison_units_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    kind: WildFactionKind,
    hull_class: HullClass,
) -> BTreeMap<GroundUnitKind, i64> {
    let scale: i64 = match hull_class {
        HullClass::Corvette => 1,
        HullClass::Destroyer => 2,
        HullClass::Cruiser => 4,
        HullClass::Battleship => 8,
        HullClass::Mining | HullClass::Freighter | HullClass::Colony | HullClass::Survey => 1,
    };
    let [u0, u1, u2] = kind.signature_units();
    let fid = kind.polity_id();
    let (def0, def1, def2) = match kind {
        WildFactionKind::IronfangHolds => (600, 200, 100),
        WildFactionKind::StarweaveCourt => (200, 200, 100),
        WildFactionKind::SilicantConcord => (450, 0, 300),
        WildFactionKind::InversewakeCovenant => (500, 200, 80),
    };
    let g0 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/ship_garrison_per_scale/0"), def0);
    let g1 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/ship_garrison_per_scale/1"), def1);
    let g2 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/ship_garrison_per_scale/2"), def2);
    let pairs: [(GroundUnitKind, i64); 3] = [(u0, g0 * scale), (u1, g1 * scale), (u2, g2 * scale)];
    let mut out = BTreeMap::new();
    for (unit, heads) in pairs {
        let corridor_ok = crate::v2::ground_warfare::lookup_ground_unit_def(data, unit.as_str())
            .is_some_and(|d| d.corridor_deployable);
        if heads > 0 && corridor_ok {
            out.insert(unit, heads);
        }
    }
    out
}

/// Deterministic non-human ship interior garrison scaled by `hull_class` using `kind.signature_units()`.
pub fn wild_ship_garrison_units(
    kind: WildFactionKind,
    hull_class: HullClass,
) -> BTreeMap<GroundUnitKind, i64> {
    wild_ship_garrison_units_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        kind,
        hull_class,
    )
}

/// Deterministic non-human boarding assault wave scaled by `hull_class`, reading `boarding_wave_per_scale` from `data`.
pub fn wild_boarding_wave_units_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    kind: WildFactionKind,
    hull_class: HullClass,
) -> BTreeMap<GroundUnitKind, i64> {
    let scale: i64 = match hull_class {
        HullClass::Corvette => 1,
        HullClass::Destroyer => 2,
        HullClass::Cruiser => 3,
        HullClass::Battleship => 5,
        HullClass::Mining | HullClass::Freighter | HullClass::Colony | HullClass::Survey => 1,
    };
    let [u0, u1, u2] = kind.signature_units();
    let fid = kind.polity_id();
    let (def0, def1, def2) = match kind {
        WildFactionKind::IronfangHolds => (500, 150, 100),
        WildFactionKind::StarweaveCourt => (180, 220, 80),
        WildFactionKind::SilicantConcord => (350, 0, 300),
        WildFactionKind::InversewakeCovenant => (450, 200, 90),
    };
    let b0 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/boarding_wave_per_scale/0"), def0);
    let b1 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/boarding_wave_per_scale/1"), def1);
    let b2 = data.i64_at(&format!("/crises/wild_factions/factions/{fid}/boarding_wave_per_scale/2"), def2);
    let pairs: [(GroundUnitKind, i64); 3] = [(u0, b0 * scale), (u1, b1 * scale), (u2, b2 * scale)];
    let mut out = BTreeMap::new();
    for (unit, heads) in pairs {
        let corridor_ok = crate::v2::ground_warfare::lookup_ground_unit_def(data, unit.as_str())
            .is_some_and(|d| d.corridor_deployable);
        if heads > 0 && corridor_ok {
            out.insert(unit, heads);
        }
    }
    out
}

/// Deterministic non-human boarding assault wave launched by a wild ship of `hull_class`.
pub fn wild_boarding_wave_units(
    kind: WildFactionKind,
    hull_class: HullClass,
) -> BTreeMap<GroundUnitKind, i64> {
    wild_boarding_wave_units_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        kind,
        hull_class,
    )
}

/// Count operational human planets currently surface-occupied by `wild_polity_id`.
pub fn count_wild_occupied_planets(world: &WorldV2, wild_polity_id: &str) -> usize {
    world
        .governance
        .ground_warfare
        .planet_forces
        .iter()
        .filter(|(pl_id, pf)| {
            pf.surface_controller.as_deref() == Some(wild_polity_id)
                && world.galaxy.planets.get(*pl_id).is_some_and(|pl| {
                    matches!(pl.stage, ColonizationStage::Operational)
                        && pl
                            .owner_polity
                            .as_deref()
                            .is_some_and(|o| !is_non_civilized_polity(o))
                })
        })
        .count()
}

/// Single-pass count of operational human planets surface-occupied by EVERY wild faction polity.
pub(crate) fn count_all_wild_occupied_planets(world: &WorldV2) -> BTreeMap<PolityId, usize> {
    let mut counts: BTreeMap<PolityId, usize> = BTreeMap::new();
    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        let Some(ctrl) = pf.surface_controller.as_deref() else {
            continue;
        };
        if !is_wild_faction_polity(ctrl) {
            continue;
        }
        if world.galaxy.planets.get(pl_id).is_some_and(|pl| {
            matches!(pl.stage, ColonizationStage::Operational)
                && pl
                    .owner_polity
                    .as_deref()
                    .is_some_and(|o| !is_non_civilized_polity(o))
        }) {
            *counts.entry(ctrl.to_string()).or_insert(0) += 1;
        }
    }
    counts
}

#[inline]
fn starweave_ship_soul_cost_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    hull_class: HullClass,
) -> i64 {
    match hull_class {
        HullClass::Corvette => data.i64_at(
            "/crises/wild_factions/starweave_soul_costs/corvette",
            STARWEAVE_CORVETTE_SOULS,
        ),
        HullClass::Destroyer => data.i64_at("/crises/wild_factions/starweave_soul_costs/destroyer", 800),
        HullClass::Cruiser => data.i64_at(
            "/crises/wild_factions/starweave_soul_costs/cruiser",
            STARWEAVE_CRUISER_SOULS,
        ),
        HullClass::Battleship => {
            data.i64_at("/crises/wild_factions/starweave_soul_costs/battleship", 2_200)
        }
        _ => data.i64_at(
            "/crises/wild_factions/starweave_soul_costs/corvette",
            STARWEAVE_CORVETTE_SOULS,
        ),
    }
}


/// Reconcile Starweave's strict soul conservation invariant (`free + committed + lost == 18_000`, ZERO free growth!).
/// Reads `alien_runtime.starweave_soul_quota` as the SINGLE authoritative per-ship balance (closes Codex B1 / PA-B3!).
/// Moves any ship/boarding/garrison losses cleanly from `starweave_souls_committed` -> `starweave_souls_lost` once.
pub fn reconcile_starweave_souls(world: &mut WorldV2) {
    match world.governance.wild_factions.factions.get_mut(WILD_STARWEAVE_ID) {
        None => return,
        Some(f) if f.purged => {
            let rem = f.ecological_stock.saturating_add(f.starweave_souls_committed);
            if rem > 0 {
                f.starweave_souls_lost = f.starweave_souls_lost.saturating_add(rem);
                f.ecological_stock = 0;
                f.starweave_souls_committed = 0;
            }
            return;
        }
        Some(_) => {}
    }

    let rules_data = world.data_arc();
    let live_ship_souls: i64 = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.hp_milli > 0 && matches!(&s.owner, OwnerId::Polity(p) if p == WILD_STARWEAVE_ID)
        })
        .map(|s| {
            world
                .assets
                .ship_deck_states
                .get(&s.id)
                .and_then(|rt| rt.alien_runtime.as_ref())
                .map(|ar| ar.starweave_soul_quota.max(0))
                .unwrap_or_else(|| starweave_ship_soul_cost_for_data(&rules_data, s.specs.hull_class))
        })
        .sum();
    let Some(f) = world
        .governance
        .wild_factions
        .factions
        .get_mut(WILD_STARWEAVE_ID)
    else {
        return;
    };
    let live_garrison_souls: i64 = f.enclave_garrison.values().sum();
    let live_committed = live_ship_souls.saturating_add(live_garrison_souls);
    // Migrate legacy saves seamlessly where committed/lost were 0 and stock held 18_000.
    if f.starweave_souls_committed == 0
        && f.starweave_souls_lost == 0
        && live_committed > 0
        && f.ecological_stock >= live_committed
    {
        f.ecological_stock -= live_committed;
        f.starweave_souls_committed = live_committed;
        return;
    }
    if live_committed < f.starweave_souls_committed {
        let delta_lost = f.starweave_souls_committed - live_committed;
        f.starweave_souls_committed = live_committed;
        f.starweave_souls_lost = f.starweave_souls_lost.saturating_add(delta_lost);
    } else if live_committed > f.starweave_souls_committed {
        let extra = (live_committed - f.starweave_souls_committed).min(f.ecological_stock);
        f.ecological_stock -= extra;
        f.starweave_souls_committed += extra;
    }
}

pub fn enclave_garrison_units(
    world: &WorldV2,
    wild_polity_id: &str,
) -> (BTreeMap<GroundUnitKind, i64>, u8) {
    world
        .governance
        .wild_factions
        .factions
        .get(wild_polity_id)
        .map(|f| (f.enclave_garrison.clone(), f.enclave_fort_level))
        .unwrap_or_else(|| (BTreeMap::new(), 1))
}

/// Canonical string-ID projection of a Wild Faction enclave garrison for the open combat kernel.
pub fn enclave_garrison_units_by_id(
    world: &WorldV2,
    wild_polity_id: &str,
) -> (BTreeMap<String, i64>, u8) {
    let (by_kind, fort) = enclave_garrison_units(world, wild_polity_id);
    let by_id = by_kind
        .into_iter()
        .filter(|(_, h)| *h > 0)
        .map(|(k, h)| (k.as_str().to_string(), h))
        .collect();
    (by_id, fort)
}

pub fn deduct_enclave_garrison_losses(
    world: &mut WorldV2,
    wild_polity_id: &str,
    losses: &BTreeMap<GroundUnitKind, i64>,
) -> i64 {
    let mut dead = 0i64;
    if let Some(f) = world
        .governance
        .wild_factions
        .factions
        .get_mut(wild_polity_id)
    {
        for (&k, &d) in losses {
            if let Some(cur) = f.enclave_garrison.get_mut(&k) {
                let take = (*cur).min(d);
                *cur -= take;
                dead += take;
            }
        }
        f.enclave_garrison.retain(|_, v| *v > 0);
        // Starweave's enclave garrison souls live in `starweave_souls_committed`: move `committed -> lost`!
        if f.kind == WildFactionKind::StarweaveCourt && dead > 0 {
            let moved = f.starweave_souls_committed.min(dead);
            f.starweave_souls_committed -= moved;
            f.starweave_souls_lost = f.starweave_souls_lost.saturating_add(moved);
        }
    }
    dead
}

/// Open canonical-ID wrapper for `deduct_enclave_garrison_losses`.
pub fn deduct_enclave_garrison_losses_by_id(
    world: &mut WorldV2,
    wild_polity_id: &str,
    losses_by_id: &BTreeMap<String, i64>,
) -> i64 {
    let mut by_kind: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for (uid, &d) in losses_by_id {
        if d > 0 {
            if let Ok(k) = GroundUnitKind::parse_str(uid) {
                *by_kind.entry(k).or_insert(0) += d;
            }
        }
    }
    deduct_enclave_garrison_losses(world, wild_polity_id, &by_kind)
}

/// Liberate all human planets/systems whose surface or orbital control was held by `wild_polity_id`.
fn liberate_all_wild_occupations(world: &mut WorldV2, wild_polity_id: &str) {
    let mut dirty_systems: Vec<SystemId> = Vec::new();
    let occupied_planets: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .iter()
        .filter_map(|(pl_id, pf)| {
            (pf.surface_controller.as_deref() == Some(wild_polity_id)).then_some(pl_id.clone())
        })
        .collect();
    for pl_id in occupied_planets {
        if let Some(pf) = world
            .governance
            .ground_warfare
            .planet_forces
            .get_mut(&pl_id)
        {
            pf.surface_controller = None;
        }
        world
            .governance
            .occupation
            .blockade_days_by_planet
            .remove(&pl_id);
        if let Some(sid) = world
            .galaxy
            .planets
            .get(&pl_id)
            .map(|p| p.system_id.clone())
        {
            dirty_systems.push(sid);
        }
    }

    let sys_ids: Vec<SystemId> = world.galaxy.systems.keys().cloned().collect();
    for sid in sys_ids {
        let mut touched = false;
        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
            if sys.orbital_control_by.as_deref() == Some(wild_polity_id) {
                sys.orbital_control_by = None;
                touched = true;
            }
            if sys.occupied_by.as_deref() == Some(wild_polity_id) {
                sys.occupied_by = None;
                touched = true;
            }
        }
        if touched {
            world.governance.occupation.orbital_stances.remove(&sid);
            dirty_systems.push(sid);
        }
    }

    // Drop any lingering non-human ground invasion campaigns launched BY the purged wild faction
    world
        .governance
        .ground_warfare
        .active_campaigns
        .retain(|_, c| c.attacker_polity != wild_polity_id);

    dirty_systems.sort();
    dirty_systems.dedup();
    for sid in dirty_systems {
        let _ = occupation::derive_system_occupation(world, &sid);
    }
}

/// Called by `ground_warfare.rs` when an empire's ground army conquers a Wild Faction enclave surface!
/// Routes EVERY wild ship deletion through `force_transfer::finalize_ship_removal` (closes Codex B5!)
/// and liberates all wild-occupied human planets cleanly via `occupation::derive_system_occupation`.
pub fn on_enclave_surface_captured(
    world: &mut WorldV2,
    wild_polity_id: &str,
    victor_polity_id: &str,
) -> Result<String, CoreError> {
    let Some((kind, enc_sys, enc_pl)) = world
        .governance
        .wild_factions
        .factions
        .get(wild_polity_id)
        .map(|f| (f.kind, f.enclave_system_id.clone(), f.enclave_planet_id.clone()))
    else {
        return Ok(String::new());
    };

    // Collect EVERY ship owned by `wild_polity_id` (fleet lists + asset map) deterministically
    let mut ship_ids_to_remove: Vec<ShipId> = Vec::new();
    if let Some(wp) = world.polities.get(wild_polity_id) {
        for flt in wp.fleets.values() {
            ship_ids_to_remove.extend(flt.ship_ids.iter().cloned());
        }
    }
    for (sid, sh) in &world.assets.ships {
        if sh.owner == OwnerId::Polity(wild_polity_id.to_string()) {
            ship_ids_to_remove.push(sid.clone());
        }
    }
    ship_ids_to_remove.sort();
    ship_ids_to_remove.dedup();

    // MANDATORY Codex B5 gate: finalize boarding/waves/cohorts BEFORE removing from `world.assets.ships`!
    for sid in &ship_ids_to_remove {
        crate::v2::force_transfer::finalize_ship_removal(world, sid, "野生阵营据点被肃清");
        world.assets.ships.remove(sid);
    }
    if let Some(wp) = world.polities.get_mut(wild_polity_id) {
        wp.defeated = true;
        wp.fleets.clear();
    }

    if let Some(f) = world
        .governance
        .wild_factions
        .factions
        .get_mut(wild_polity_id)
    {
        f.purged = true;
        f.invasion_phase = WildInvasionPhase::Purged;
        f.crusade_target_polity = None;
        f.crusade_enemies.clear();
        f.enclave_garrison.clear();
        if f.kind == WildFactionKind::StarweaveCourt {
            f.starweave_souls_lost = f
                .starweave_souls_lost
                .saturating_add(f.starweave_souls_committed)
                .saturating_add(f.ecological_stock);
            f.starweave_souls_committed = 0;
            f.ecological_stock = 0;
        } else {
            f.ecological_stock = 0;
        }
    }

    // Liberate all human worlds previously occupied by this wild faction!
    liberate_all_wild_occupations(world, wild_polity_id);

    // Transfer enclave system & planet to victor cleanly
    if let Some(sys) = world.galaxy.systems.get_mut(&enc_sys) {
        sys.owner_polity = Some(victor_polity_id.to_string());
        sys.occupied_by = None;
        sys.orbital_control_by = None;
        sys.starbase_hp = (sys.starbase_max_hp / 2).max(1);
    }
    if let Some(pl) = world.galaxy.planets.get_mut(&enc_pl) {
        pl.owner_polity = Some(victor_polity_id.to_string());
    }
    if let Some(pf) = world
        .governance
        .ground_warfare
        .planet_forces
        .get_mut(&enc_pl)
    {
        pf.surface_controller = None;
    }
    let _ = occupation::derive_system_occupation(world, &enc_sys);

    // End war diplomacy entries cleanly
    for pol in world.polities.values_mut() {
        pol.diplomacy.remove(wild_polity_id);
    }

    // Tangible real-goods salvage / relic R&D reward (ZERO External credit conjuring!)
    let mut note = format!("彻底肃清「{}」据点！", kind.name_zh());
    if let Some(cid) = world.host_corp_id_for_polity(victor_polity_id) {
        let mat_char_bp = world
            .try_luts()
            .and_then(|l| l.rule_at("/wild_interactions/enclave_capture_mat_char_bp"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world.data().i64_at(
                    "/crises/wild_factions/interactions/enclave_capture_mat_char_bp",
                    400,
                )
            })
            .max(0) as u16;
        let fr_work_milli = world
            .try_luts()
            .and_then(|l| l.rule_at("/wild_interactions/enclave_capture_frontier_work_milli"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world
                    .data()
                    .i64_at(
                        "/crises/wild_factions/interactions/enclave_capture_frontier_work_cr",
                        140,
                    )
                    * 1_000
            })
            .max(0);
        if kind == WildFactionKind::SilicantConcord {
            if let Some(c) = world.corps.get_mut(&cid) {
                for mat in c.science.materials.values_mut() {
                    mat.characterization_bp = (mat.characterization_bp + u32::from(mat_char_bp)).min(9_950);
                }
            }
        }
        if let Some(plan) = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get_mut(&cid)
        {
            for fr in plan.active_frontiers.clone() {
                if let Some(fp) = plan.frontiers.get_mut(&fr) {
                    fp.progress += Milli(fr_work_milli);
                }
            }
        }
        note.push_str(&format!(
            "缴获远古核心技术蓝本，推动本国巨企前沿研发 +{} 点！",
            fr_work_milli / 1_000
        ));
    }
    Ok(note)
}

// ============================= 3. Deterministic Spawning & Fleet Specs =============================

fn wild_hull_architecture_style(kind: WildFactionKind) -> crate::v2::ship::HullArchitectureStyle {
    match kind {
        WildFactionKind::IronfangHolds => crate::v2::ship::HullArchitectureStyle::IronfangScrap,
        WildFactionKind::StarweaveCourt => crate::v2::ship::HullArchitectureStyle::StarweaveCrystal,
        WildFactionKind::SilicantConcord => crate::v2::ship::HullArchitectureStyle::SilicantForge,
        WildFactionKind::InversewakeCovenant => crate::v2::ship::HullArchitectureStyle::InversewakeRift,
    }
}

fn wild_flagship_title_zh(kind: WildFactionKind) -> &'static str {
    match kind {
        WildFactionKind::IronfangHolds => "废土拼铁巨无霸",
        WildFactionKind::StarweaveCourt => "星辉古舟圣舰",
        WildFactionKind::SilicantConcord => "圣铸移动矿母",
        WildFactionKind::InversewakeCovenant => "熵蚀裂隙巨舰",
    }
}

fn build_wild_salvage_bom_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    kind: WildFactionKind,
    hull_class: HullClass,
) -> BTreeMap<String, i64> {
    let scale: i64 = match hull_class {
        HullClass::Battleship => 3,
        HullClass::Cruiser => 2,
        _ => 1,
    };
    let fid = kind.polity_id();
    let mut bom = BTreeMap::new();
    if let Some(obj) = data
        .section(&format!("/crises/wild_factions/factions/{fid}/salvage_bom"))
        .and_then(serde_json::Value::as_object)
    {
        for (res, val) in obj {
            if let Some(q) = val.as_i64() {
                if q > 0 {
                    bom.insert(res.clone(), q * scale);
                }
            }
        }
    }
    if bom.is_empty() {
        match kind {
            WildFactionKind::IronfangHolds => {
                bom.insert("alloys".to_string(), 14 * scale);
                bom.insert("minerals".to_string(), 10 * scale);
            }
            WildFactionKind::StarweaveCourt => {
                bom.insert("superconductors".to_string(), 8 * scale);
                bom.insert("composites".to_string(), 8 * scale);
            }
            WildFactionKind::SilicantConcord => {
                bom.insert("alloys".to_string(), 12 * scale);
                bom.insert("superconductors".to_string(), 10 * scale);
            }
            WildFactionKind::InversewakeCovenant => {
                bom.insert("rare_gas".to_string(), 8 * scale);
                bom.insert("composites".to_string(), 8 * scale);
            }
        }
    }
    bom
}

pub(crate) fn register_wild_ship_alien_runtime(
    world: &mut WorldV2,
    ship_id: &str,
    kind: WildFactionKind,
    hull_class: HullClass,
) {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let style = wild_hull_architecture_style(kind);
    let chassis = match hull_class {
        HullClass::Battleship => crate::v2::ship_blocks::BlockChassisTier::Capital,
        HullClass::Cruiser | HullClass::Destroyer => crate::v2::ship_blocks::BlockChassisTier::Medium,
        _ => crate::v2::ship_blocks::BlockChassisTier::Small,
    };
    let seed = crate::v2::ship::alien_hulls::alien_hull_seed(&world.map_seed, ship_id, style);
    let sw_quota = if kind == WildFactionKind::StarweaveCourt {
        starweave_ship_soul_cost_for_data(world.data(), hull_class)
    } else {
        0
    };
    let salvage_bom = build_wild_salvage_bom_for_data(world.data(), kind, hull_class);
    let rt = crate::v2::ship::init_alien_ship_deck_runtime_with_data(
        &rules_data, &rules_luts,
        style,
        chassis,
        seed,
        sw_quota,
        salvage_bom,
    );
    world.assets.ship_deck_states.insert(ship_id.to_string(), rt);
}

/// Idempotent load-time migration attaching `AlienLayout` + `AlienRuntime` to legacy wild/swarm ships,
/// strictly SKIPPING any ship currently engaged in an active legacy boarding campaign (closes Codex B7!).
pub fn ensure_alien_ship_deck_states_migrated(world: &mut WorldV2) {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let candidates: Vec<(String, OwnerId, HullClass)> = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.hp_milli > 0
                && is_non_civilized_owner(&s.owner)
                && !world.assets.ship_deck_states.contains_key(&s.id)
                && !world.assets.active_boardings.contains_key(&s.id)
        })
        .map(|s| (s.id.clone(), s.owner.clone(), s.specs.hull_class))
        .collect();

    for (sid, owner, hc) in candidates {
        let OwnerId::Polity(pid) = owner else {
            continue;
        };
        if pid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            let chassis = match hc {
                HullClass::Cruiser => Some(crate::v2::ship_blocks::BlockChassisTier::Medium),
                HullClass::Battleship => Some(crate::v2::ship_blocks::BlockChassisTier::Capital),
                _ => None,
            };
            if let Some(ch) = chassis {
                let seed = crate::v2::ship::alien_hulls::alien_hull_seed(
                    &world.map_seed,
                    &sid,
                    crate::v2::ship::HullArchitectureStyle::VoidOrganism,
                );
                let rt = crate::v2::ship::init_alien_ship_deck_runtime_with_data(
                    &rules_data, &rules_luts,
                    crate::v2::ship::HullArchitectureStyle::VoidOrganism,
                    ch,
                    seed,
                    0,
                    BTreeMap::new(),
                );
                world.assets.ship_deck_states.insert(sid, rt);
            }
        } else if let Ok(kind) = WildFactionKind::parse_id(&pid) {
            register_wild_ship_alien_runtime(world, &sid, kind, hc);
        }
    }
}

fn build_wild_ship_specs_scaled_for_world(
    world: &WorldV2,
    kind: WildFactionKind,
    hull_class: HullClass,
    wild_power_scale_bp: i64,
) -> FrozenShipSpecs {
    let data = world.data();
    let luts = world.try_luts();
    let max_dyn = data
        .i64_at("/crises/wild_factions/ship_dyn_scale_max_bp", 35_000)
        .max(10_000);
    let dyn_bp: i128 = wild_power_scale_bp.clamp(10_000, max_dyn) as i128;
    let is_cruiser = !matches!(hull_class, HullClass::Corvette);
    let is_battleship = matches!(hull_class, HullClass::Battleship);
    let fid = kind.polity_id();
    let use_baked_bs = is_battleship
        && luts
            .and_then(|l| l.rule_at(&format!("/wild_ships/{fid}/battleship_template")))
            .is_some();
    let tmpl_key = if use_baked_bs {
        "battleship_template"
    } else if is_cruiser {
        "cruiser_template"
    } else {
        "corvette_template"
    };
    let json_tmpl_key = if is_cruiser {
        "cruiser_template"
    } else {
        "corvette_template"
    };
    let get_stat = |field: &str, fb: i64| -> i64 {
        let bptr = format!("/wild_ships/{fid}/{tmpl_key}/{field}");
        let dptr = format!("/crises/wild_factions/factions/{fid}/{json_tmpl_key}/{field}");
        luts.and_then(|l| l.rule_at(&bptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| data.i64_at(&dptr, fb))
    };
    let armor = get_stat("armor", 22_000);
    let kin = get_stat("kin", 26_000);
    let thm = get_stat("thm", 4_000);
    let mis = get_stat("mis", 14_000);
    let pd = get_stat("pd", 4_000);
    let pen = get_stat("pen", 24_000);
    let hp = get_stat("hp", 145_000);
    let accel = get_stat("accel", 2_100);
    let ev = get_stat("ev", 900) as u32;
    let kres = get_stat("kres", 1_800) as u32;
    let tres = get_stat("tres", 600) as u32;
    let ew = get_stat("ew", 200) as u32;
    let doc = luts
        .and_then(|l| l.rule_at(&format!("/wild_ships/{fid}/{tmpl_key}/doctrine")))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            data.str_at(
                &format!("/crises/wild_factions/factions/{fid}/{json_tmpl_key}/doctrine"),
                "railgun",
            )
            .to_string()
        });

    let bs_scale_bp = data
        .wild_factions
        .factions
        .get(fid)
        .map(|f| f.battleship_scale_bp)
        .unwrap_or_else(|| {
            data.i64_at("/crises/wild_factions/battleship_modifiers/stat_scale_bp", 18_500)
        }) as i128;
    let bs_pen_bp = data.i64_at(
        "/crises/wild_factions/battleship_modifiers/pen_scale_bp",
        14_500,
    ) as i128;
    let bs_accel_bp = data.i64_at(
        "/crises/wild_factions/battleship_modifiers/accel_scale_bp",
        7_500,
    ) as i128;
    let bs_ev_pct = data.i64_at(
        "/crises/wild_factions/battleship_modifiers/evasion_pct",
        65,
    ) as u32;

    let scale = |v: i64| -> i64 {
        let base_s = if is_battleship && !use_baked_bs {
            (v as i128 * bs_scale_bp) / 10_000
        } else {
            v as i128
        };
        ((base_s * dyn_bp) / 10_000) as i64
    };
    let eff_armor = scale(armor);
    let eff_kin = scale(kin);
    let eff_thm = scale(thm);
    let eff_mis = scale(mis);
    let eff_pd = scale(pd);
    let eff_pen = {
        let bp_p = if is_battleship && !use_baked_bs {
            (pen as i128 * bs_pen_bp) / 10_000
        } else {
            pen as i128
        };
        ((bp_p * (10_000 + (dyn_bp - 10_000) / 2)) / 10_000) as i64
    };
    let eff_hp = scale(hp).min(140_000_000);
    let eff_fire = eff_kin.saturating_add(eff_thm).saturating_add(eff_mis).min(45_000_000);
    let eff_accel = if is_battleship && !use_baked_bs {
        ((accel as i128 * bs_accel_bp) / 10_000) as i64
    } else {
        accel
    };
    let eff_ev = if is_battleship && !use_baked_bs {
        (ev * bs_ev_pct) / 100
    } else {
        ev
    };

    FrozenShipSpecs {
        hull_class,
        dry_mass_milli: if is_battleship { 360_000 } else if is_cruiser { 180_000 } else { 55_000 },
        wet_mass_milli: if is_battleship { 440_000 } else if is_cruiser { 220_000 } else { 68_000 },
        accel_milli: eff_accel,
        delta_v_milli: 9_000,
        armor_milli: eff_armor,
        firepower_milli: eff_fire,
        penetration_milli: eff_pen,
        max_hp_milli: eff_hp,
        reliability_bp: 9_400,
        crew_nominal: 0,
        crew_min: 0,
        automation_bp: 10_000,
        supply_per_day_milli: 0,
        labor_hours: 0,
        material_bom: build_wild_salvage_bom_for_data(data, kind, hull_class)
            .into_iter()
            .map(|(k, v)| (k, Milli::from_int(v)))
            .collect(),
        estimated_cost: Milli::ZERO,
        max_structural_mass_milli: if is_battleship { 560_000 } else { 280_000 },
        power_gen_milli: if is_battleship { 160_000 } else { 80_000 },
        power_draw_milli: if is_battleship { 120_000 } else { 60_000 },
        heat_gen_milli: if is_battleship { 80_000 } else { 40_000 },
        heat_diss_milli: if is_battleship { 130_000 } else { 65_000 },
        cargo_cap_milli: 0,
        mining_yield_bp: 0,
        colony_speed_bp: 0,
        screen_bonus_bp: if !is_cruiser { 1_200 } else { 0 },
        weapon_doctrine: doc.to_string(),
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: eff_kin,
        thermal_firepower_milli: eff_thm,
        missile_firepower_milli: eff_mis,
        pd_intercept_milli: eff_pd,
        kinetic_resist_bp: kres,
        thermal_resist_bp: tres,
        evasion_bp: eff_ev,
        ew_power_bp: ew,
        ew_resist_bp: 2_000,
        damage_control_bp: 1_800,
        fleet_cmd_bp: if is_battleship { 2_400 } else if is_cruiser { 1_200 } else { 0 },
        burst_rounds: 3,
        sustained_duty_bp: 9_200,
        supply_save_bp: 10_000,
        spec_revision: 1,
        law_epoch: 1,
    }
}

fn spawn_wild_fleet(
    world: &mut WorldV2,
    kind: WildFactionKind,
    sys_id: &str,
    corvettes: u32,
    cruisers: u32,
) -> Result<String, CoreError> {
    spawn_wild_fleet_with_flagship(world, kind, sys_id, corvettes, cruisers, 0)
}

fn spawn_wild_fleet_with_flagship(
    world: &mut WorldV2,
    kind: WildFactionKind,
    sys_id: &str,
    corvettes: u32,
    cruisers: u32,
    battleships: u32,
) -> Result<String, CoreError> {
    let pid = kind.polity_id();
    let flt_id = world.ids.alloc("wflt");
    let mut ship_ids = Vec::new();

    for (cnt, hc, tag, bp_suffix) in [
        (corvettes, HullClass::Corvette, "突袭艇", "corvette"),
        (cruisers, HullClass::Cruiser, "战巡", "cruiser"),
        (battleships, HullClass::Battleship, wild_flagship_title_zh(kind), "flagship"),
    ] {
        if cnt == 0 {
            continue;
        }
        let dyn_scale = world.governance.wild_factions.last_wild_power_scale_bp.max(10_000);
        let specs = build_wild_ship_specs_scaled_for_world(world, kind, hc, dyn_scale);
        for idx in 1..=cnt {
            let sid = world.ids.alloc("wshp");
            let name = if hc == HullClass::Battleship {
                format!("{}·{tag}", kind.name_zh())
            } else {
                format!("{}·{tag}{idx:02}", kind.name_zh())
            };
            world.assets.register_ship(ShipInstance {
                id: sid.clone(),
                name,
                owner: OwnerId::Polity(pid.to_string()),
                blueprint_id: format!("wild_{pid}_{bp_suffix}"),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs: specs.clone(),
                crew_assigned: 0,
                training_bp: 10_200,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(sys_id.to_string()),
                fleet_id: Some(flt_id.clone()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })?;
            register_wild_ship_alien_runtime(world, &sid, kind, hc);
            ship_ids.push(sid);
        }
    }

    if let Some(pol) = world.polities.get_mut(pid) {
        pol.fleets.insert(
            flt_id.clone(),
            FleetV2 {
                id: flt_id.clone(),
                name: format!("{}·先锋战群", kind.name_zh()),
                owner_polity: pid.to_string(),
                owner_house: None,
                system_id: sys_id.to_string(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids,
                doctrine: FleetDoctrine::RaiderScreen,
                retreat_threshold_bp: 3_500,
            },
        );
    }
    Ok(flt_id)
}

/// Deterministically wake all 4 Original Wild Factions in outer/frontier uninhabited enclaves
/// (`>= 2` hops from all living capitals; graceful fallback if map is compact).
pub fn spawn_wild_factions_now(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if world.governance.wild_factions.awakened || !world.governance.wild_factions.enabled {
        return Ok(Vec::new());
    }
    let cap_systems: BTreeSet<String> = world
        .polities
        .values()
        .filter(|p| !is_non_civilized_polity(&p.id))
        .map(|p| p.capital_system_id.clone())
        .collect();
    let cap_neighbors: BTreeSet<String> = cap_systems
        .iter()
        .flat_map(|c| {
            world
                .galaxy
                .systems
                .get(c)
                .map(|s| s.neighbors.clone())
                .unwrap_or_default()
        })
        .collect();

    // Candidate systems: prefer unowned non-capital systems not adjacent to any capital!
    let mut candidates: Vec<(u8, String, String)> = world
        .galaxy
        .systems
        .values()
        .filter(|s| !cap_systems.contains(&s.id) && !s.planet_ids.is_empty())
        .map(|s| {
            let unowned_tier = if s.owner_polity.is_none() { 0u8 } else { 2u8 };
            let dist_tier = if cap_neighbors.contains(&s.id) { 1u8 } else { 0u8 };
            let pl_id = s.planet_ids[0].clone();
            (unowned_tier + dist_tier, s.id.clone(), pl_id)
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut chosen: BTreeSet<String> = BTreeSet::new();
    let mut notes = Vec::new();
    world.governance.wild_factions.awakened = true;
    if world.governance.wild_factions.rotation_queue.is_empty() {
        world.governance.wild_factions.rotation_queue =
            world.data().wild_factions.rotation_order.clone();
    }

    for kind in WildFactionKind::ALL {
        let Some((_, sys_id, pl_id)) = candidates
            .iter()
            .find(|(_, sid, _)| !chosen.contains(sid))
            .cloned()
        else {
            break;
        };
        chosen.insert(sys_id.clone());
        let pid = kind.polity_id().to_string();

        // Register wild polity (ZERO human pop_pools, ZERO credit creation!)
        world.polities.insert(
            pid.clone(),
            PolityState {
                id: pid.clone(),
                name: kind.name_zh().to_string(),
                color: kind.color_hex().to_string(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: format!("wild_{pid}"),
                },
                capital_system_id: sys_id.clone(),
                capital_planet_id: pl_id.clone(),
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

        // Claim enclave system only if unowned (never steal an established human core!)
        if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
            if sys.owner_polity.is_none() {
                sys.owner_polity = Some(pid.clone());
                sys.starbase_hp = sys.starbase_max_hp.max(280_000);
            }
            for civ_pid in world
                .polities
                .keys()
                .filter(|k| !is_non_civilized_polity(k))
                .cloned()
                .collect::<Vec<_>>()
            {
                sys.surveyed_by.insert(civ_pid);
            }
        }
        if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
            if pl.owner_polity.is_none() {
                pl.owner_polity = Some(pid.clone());
                pl.stage = ColonizationStage::Operational;
            }
        }

        let init_stock = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_stock"),
                2_200,
            )
            .max(0);
        let corv = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_corvettes"),
                4,
            )
            .max(0) as u32;
        let cruis = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_cruisers"),
                2,
            )
            .max(0) as u32;
        let [u0, u1, u2] = kind.signature_units();
        let g0 = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_garrison/0"),
                2_000,
            )
            .max(0);
        let g1 = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_garrison/1"),
                800,
            )
            .max(0);
        let g2 = world
            .data()
            .i64_at(
                &format!("/crises/wild_factions/factions/{pid}/init_garrison/2"),
                400,
            )
            .max(0);
        let mut init_garrison = BTreeMap::new();
        for (u, cnt) in [(u0, g0), (u1, g1), (u2, g2)] {
            if cnt > 0 {
                init_garrison.insert(u, cnt);
            }
        }

        // Starweave honest initial soul accounting (`free + committed + lost == init_stock`):
        let (eff_init_stock, sw_committed) = if kind == WildFactionKind::StarweaveCourt {
            let garrison_sum: i64 = init_garrison.values().sum();
            let c_soul = starweave_ship_soul_cost_for_data(world.data(), HullClass::Corvette);
            let cr_soul = starweave_ship_soul_cost_for_data(world.data(), HullClass::Cruiser);
            let ship_souls = (corv as i64) * c_soul + (cruis as i64) * cr_soul;
            let committed = (garrison_sum + ship_souls).min(init_stock);
            (init_stock - committed, committed)
        } else {
            (init_stock, 0)
        };
        world.governance.wild_factions.factions.insert(
            pid.clone(),
            WildFactionState {
                kind,
                enclave_system_id: sys_id.clone(),
                enclave_planet_id: pl_id,
                purged: false,
                ecological_stock: eff_init_stock,
                momentum_bp: 4_000,
                enclave_fort_level: 3,
                enclave_garrison: init_garrison,
                truce_until_month: BTreeMap::new(),
                crusade_enemies: BTreeSet::new(),
                raids_launched: 0,
                contracts_fulfilled: 0,
                last_action_month: world.clock.month_index(),
                invasion_phase: WildInvasionPhase::Probing,
                crusade_target_polity: None,
                crusade_started_month: 0,
                last_major_win_month: world.clock.month_index(),
                crusades_launched: 0,
                planets_captured_total: 0,
                starweave_souls_committed: sw_committed,
                starweave_souls_lost: 0,
                strike_start_souls_lost: 0,
                resurgence_due_month: None,
                resurgence_count: 0,
                starweave_total_ark_pool: if kind == WildFactionKind::StarweaveCourt {
                    init_stock
                } else {
                    0
                },
            },
        );
        spawn_wild_fleet(world, kind, &sys_id, corv, cruis)?;

        let sname = world
            .galaxy
            .systems
            .get(&sys_id)
            .map(|s| s.name.clone())
            .unwrap_or(sys_id);
        notes.push(format!(
            "【星海野生阵营现身】「{}」在外环星系 {sname} 建立据点并派出专属战群活动！",
            kind.name_zh()
        ));
    }

    Ok(notes)
}

// ============================= 4. Authoritative Interactions (100% SFC Conserved) =============================

pub fn interact_wild_faction(
    world: &mut WorldV2,
    actor_seat: &Seat,
    faction_id: &str,
    action: &str,
    target_polity_id: Option<&str>,
) -> Result<String, CoreError> {
    let kind = WildFactionKind::parse_id(faction_id)?;
    let Some(f_snap) = world
        .governance
        .wild_factions
        .factions
        .get(faction_id)
        .cloned()
    else {
        return Err(CoreError::InvalidAction(format!(
            "野生阵营「{}」尚未现身或不存在",
            kind.name_zh()
        )));
    };
    if f_snap.purged {
        return Err(CoreError::InvalidAction(format!(
            "「{}」已被彻底肃清，无法交互",
            kind.name_zh()
        )));
    }

    let (payer_acc, actor_polity_id, actor_corp_opt) = match actor_seat {
        Seat::Lord { polity_id } => (
            AccountId::Polity(polity_id.clone()),
            polity_id.clone(),
            world.host_corp_id_for_polity(polity_id),
        ),
        Seat::Corp { corp_id } => {
            let host = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .ok_or_else(|| CoreError::InvalidAction("找不到公司".into()))?;
            (AccountId::Corp(corp_id.clone()), host, Some(corp_id.clone()))
        }
        Seat::System => return Err(CoreError::InvalidAction("系统席位不可直接发起野生阵营交易".into())),
    };
    let hh_sink = AccountId::Households(actor_polity_id.clone());
    let now_month = world.clock.month_index();

    let act_norm = action.trim().to_ascii_lowercase();
    let act_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/crisis_and_wild_rules.lua",
        "evaluate_wild_interaction",
        &serde_json::json!({ "action": act_norm }),
    )?;

    match act_norm.as_str() {
        "trade_charts" => {
            if kind != WildFactionKind::StarweaveCourt {
                return Err(CoreError::InvalidAction("仅「织星古舟遗裔」出售深空星图".into()));
            }
            let fee = Milli(
                act_lua
                    .get("fee_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(450_000)
                    .max(0),
            );
            let reveal_max = act_lua
                .get("reveal_systems")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(4) as u32;
            let truce_m = act_lua
                .get("truce_months")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(36) as u32;
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction(format!(
                    "资金不足（需 {} Cr 购置织星古图）",
                    fee.raw() / 1_000
                )));
            }
            world.ledger.transfer(payer_acc, hh_sink, fee, "向织星古舟遗裔购置深空暗标星图", None)?;
            let mut revealed = 0u32;
            for sys in world.galaxy.systems.values_mut() {
                if !sys.surveyed_by.contains(&actor_polity_id) {
                    sys.surveyed_by.insert(actor_polity_id.clone());
                    revealed += 1;
                    if revealed >= reveal_max {
                        break;
                    }
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.truce_until_month.insert(actor_polity_id, now_month + truce_m);
            }
            Ok(format!(
                "已支付 {} Cr 购得织星暗标星图，立即探明 {revealed} 座未知星系并获 {truce_m} 月互不侵犯协议！",
                fee.raw() / 1_000
            ))
        }
        "hire_escort" => {
            if kind != WildFactionKind::StarweaveCourt {
                return Err(CoreError::InvalidAction("仅「织星古舟遗裔」接受精锐护航突击合同".into()));
            }
            let min_souls = act_lua
                .get("min_souls")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(3_500);
            let fee = Milli(
                act_lua
                    .get("fee_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(550_000)
                    .max(0),
            );
            let truce_m = act_lua
                .get("truce_months")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(36) as u32;
            if f_snap.ecological_stock < min_souls {
                return Err(CoreError::InvalidAction("织星古舟族民已濒临底线，拒绝一切高伤亡雇佣合同！".into()));
            }
            let target = target_polity_id
                .filter(|t| !t.is_empty() && *t != actor_polity_id && world.polities.contains_key(*t))
                .ok_or_else(|| CoreError::InvalidAction("须指定合法敌对目标政权 ID".into()))?;
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction(format!(
                    "资金不足（雇佣织星突击队需 {} Cr）",
                    fee.raw() / 1_000
                )));
            }
            world.ledger.transfer(payer_acc, hh_sink, fee, "雇佣织星古舟遗裔精锐突击队", None)?;
            set_mutual_wild_war(world, faction_id, target);
            if let Some(target_sys) = world.polities.get(target).map(|p| p.capital_system_id.clone()) {
                if let Some(fid) = world
                    .polities
                    .get(faction_id)
                    .and_then(|p| p.fleets.keys().next().cloned())
                {
                    let _ = military::move_fleet(world, faction_id, &fid, &target_sys);
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.truce_until_month.insert(actor_polity_id, now_month + truce_m);
            }
            Ok(format!(
                "已支付 {} Cr 雇佣织星古舟遗裔，其高速战群已启程袭扰目标政权 {target}！",
                fee.raw() / 1_000
            ))
        }
        "relic_forge_exchange" => {
            if kind != WildFactionKind::SilicantConcord {
                return Err(CoreError::InvalidAction("仅「硅枢铸炉修会」支持遗物铸炉技贸交换".into()));
            }
            let fee = Milli(
                act_lua
                    .get("fee_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(550_000)
                    .max(0),
            );
            let mat_char_bp = act_lua
                .get("mat_char_bp")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(450)
                .max(0) as u16;
            let fr_work_milli = act_lua
                .get("frontier_work_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(180_000)
                .max(0);
            let stock_gain = act_lua
                .get("stock_gain")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(400);
            let stock_cap = act_lua
                .get("stock_cap")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(10_000);
            let truce_m = act_lua
                .get("truce_months")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(36) as u32;
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction(format!(
                    "资金不足（遗物铸炉技贸需 {} Cr）",
                    fee.raw() / 1_000
                )));
            }
            let cid = actor_corp_opt
                .ok_or_else(|| CoreError::InvalidAction("未找到本国关联巨企接收铸炉技术成果".into()))?;
            world.ledger.transfer(payer_acc, hh_sink, fee, "硅枢铸炉修会遗物技术交换", None)?;
            if let Some(c) = world.corps.get_mut(&cid) {
                for mat in c.science.materials.values_mut() {
                    mat.characterization_bp = (mat.characterization_bp + u32::from(mat_char_bp)).min(9_950);
                }
            }
            if let Some(plan) = world
                .contracts
                .patent_ecosystem
                .corp_rd_plans
                .get_mut(&cid)
            {
                for fr in plan.active_frontiers.clone() {
                    if let Some(fp) = plan.frontiers.get_mut(&fr) {
                        fp.progress += Milli(fr_work_milli);
                    }
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.ecological_stock = (f.ecological_stock + stock_gain).min(stock_cap);
                f.truce_until_month.insert(actor_polity_id, now_month + truce_m);
            }
            Ok(format!(
                "已与硅枢铸炉修会完成 {} Cr 技术交换：{cid} 全部材料表征 +{}.{}%，活跃前沿进度 +{} 点！",
                fee.raw() / 1_000,
                mat_char_bp / 100,
                (mat_char_bp % 100) / 10,
                fr_work_milli / 1_000
            ))
        }
        "relic_tribute_truce" => {
            if kind != WildFactionKind::SilicantConcord {
                return Err(CoreError::InvalidAction("仅「硅枢铸炉修会」接受遗物贡约停战协议".into()));
            }
            let fee = Milli(
                act_lua
                    .get("fee_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(850_000)
                    .max(0),
            );
            let mat_char_bp = act_lua
                .get("mat_char_bp")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(300)
                .max(0) as u16;
            let fr_work_milli = act_lua
                .get("frontier_work_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(140_000)
                .max(0);
            let stock_gain = act_lua
                .get("stock_gain")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(350);
            let stock_cap = act_lua
                .get("stock_cap")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(10_000);
            let truce_m = act_lua
                .get("truce_months")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(48) as u32;
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction(format!(
                    "资金不足（硅枢遗物贡约停战需 {} Cr）",
                    fee.raw() / 1_000
                )));
            }
            world.ledger.transfer(
                payer_acc,
                hh_sink,
                fee,
                "硅枢铸炉修会遗物贡约停战协议",
                None,
            )?;
            clear_mutual_wild_war(world, faction_id, &actor_polity_id);
            occupation::clear_war_pair_occupations(world, faction_id, &actor_polity_id);
            world
                .governance
                .ground_warfare
                .active_campaigns
                .retain(|_, c| {
                    !(c.attacker_polity == faction_id && c.defender_polity == actor_polity_id)
                });
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.ecological_stock = (f.ecological_stock + stock_gain).min(stock_cap);
                f.truce_until_month
                    .insert(actor_polity_id.clone(), now_month + truce_m);
                f.crusade_enemies.remove(&actor_polity_id);
                if f.crusade_target_polity.as_deref() == Some(actor_polity_id.as_str()) {
                    f.crusade_target_polity = None;
                    if f.invasion_phase == WildInvasionPhase::ActiveInvasion {
                        f.invasion_phase = WildInvasionPhase::CoolingDown;
                        f.last_action_month = now_month;
                    }
                }
            }
            let mut tech_note = String::new();
            if let Some(cid) = actor_corp_opt {
                if let Some(c) = world.corps.get_mut(&cid) {
                    for mat in c.science.materials.values_mut() {
                        mat.characterization_bp = (mat.characterization_bp + u32::from(mat_char_bp)).min(9_950);
                    }
                }
                if let Some(plan) = world
                    .contracts
                    .patent_ecosystem
                    .corp_rd_plans
                    .get_mut(&cid)
                {
                    for fr in plan.active_frontiers.clone() {
                        if let Some(fp) = plan.frontiers.get_mut(&fr) {
                            fp.progress += Milli(fr_work_milli);
                        }
                    }
                }
                tech_note = format!(
                    "，并推动 {cid} 活跃前沿进度 +{} 点、材料表征 +{}.{}%",
                    fr_work_milli / 1_000,
                    mat_char_bp / 100,
                    (mat_char_bp % 100) / 10
                );
            }
            Ok(format!(
                "已向硅枢铸炉修会缴纳 {} Cr 遗物贡约：立即停战并签署 {truce_m} 月互不侵犯协议{tech_note}！",
                fee.raw() / 1_000
            ))
        }
        "redirect_tribute" => {
            if kind != WildFactionKind::IronfangHolds {
                return Err(CoreError::InvalidAction("仅「铁牙孢子战帮」接受转向贡金避祸".into()));
            }
            let target = target_polity_id
                .filter(|t| !t.is_empty() && *t != actor_polity_id && !is_non_civilized_polity(t) && world.polities.get(*t).is_some_and(|p| !p.defeated))
                .ok_or_else(|| CoreError::InvalidAction("须指定一名存续的人类竞争政权作为铁牙转向劫掠目标".into()))?;
            let fee = Milli(
                act_lua
                    .get("fee_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(350_000)
                    .max(0),
            );
            let truce_m = act_lua
                .get("truce_months")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(36) as u32;
            let mom_gain = act_lua
                .get("momentum_gain_bp")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1_200) as u32;
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction(format!(
                    "资金不足（铁牙转向贡金需 {} Cr）",
                    fee.raw() / 1_000
                )));
            }
            world.ledger.transfer(payer_acc, hh_sink, fee, "铁牙孢子战帮转向贡金（避祸引战）", None)?;
            clear_mutual_wild_war(world, faction_id, &actor_polity_id);
            set_mutual_wild_war(world, faction_id, target);
            if let Some(target_sys) = world.polities.get(target).map(|p| p.capital_system_id.clone()) {
                if let Some(fid) = world
                    .polities
                    .get(faction_id)
                    .and_then(|p| p.fleets.keys().next().cloned())
                {
                    let _ = military::move_fleet(world, faction_id, &fid, &target_sys);
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.truce_until_month.insert(actor_polity_id, now_month + truce_m);
                f.momentum_bp = (f.momentum_bp + mom_gain).min(10_000);
            }
            Ok(format!(
                "已向铁牙孢子战帮缴纳 {} Cr 转向贡金：获 {truce_m} 月免劫掠协议，铁牙战群已掉头扑向 {target}！",
                fee.raw() / 1_000
            ))
        }
        "declare_crusade" => {
            if !matches!(actor_seat, Seat::Lord { .. }) {
                return Err(CoreError::InvalidAction("仅太空领主可对野生阵营宣战清剿".into()));
            }
            set_mutual_wild_war(world, faction_id, &actor_polity_id);
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.truce_until_month.remove(&actor_polity_id);
                f.crusade_enemies.insert(actor_polity_id);
            }
            Ok(format!("已对「{}」发布星海清剿令！摧毁其战群并派陆战部队登陆据点即可彻底肃清并夺取遗物！", kind.name_zh()))
        }
        other => Err(CoreError::InvalidAction(format!("未知野生阵营交互动作: {other}"))),
    }
}

/// Inquisition sweep to cleanse Inversewake entropy corruption on `planet_id` (100% SFC conserved;
/// driven by `scripts/v2/combat/crisis_and_wild_rules.lua::evaluate_wild_interaction`).
pub fn purge_rift_corruption(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    let pl_name = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能净化本国管辖星球的裂隙熵蚀腐化".into()));
        }
        pl.name.clone()
    };
    let cur = world
        .governance
        .wild_factions
        .planetary_corruption_bp
        .get(planet_id)
        .copied()
        .unwrap_or(0);
    if cur == 0 {
        return Err(CoreError::InvalidAction(format!(
            "「{pl_name}」当前未侦测到裂隙熵蚀腐化（0%），无需清扫"
        )));
    }
    let purge_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/crisis_and_wild_rules.lua",
        "evaluate_wild_interaction",
        &serde_json::json!({
            "action": "purge_rift_corruption",
            "current_corruption_bp": cur,
        }),
    )?;
    let fee = Milli(
        purge_lua
            .get("fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(220_000)
            .max(0),
    );
    let cleared = purge_lua
        .get("cleared_bp")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(cur.min(3_800) as u64) as u32;
    let next = purge_lua
        .get("next_corruption_bp")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(cur.saturating_sub(cleared) as u64) as u32;
    let stab_gain = purge_lua
        .get("stability_gain_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(((cleared as i64) * 18) / 100) as i32;
    let cooldown_days = purge_lua
        .get("cooldown_days")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(180);

    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < fee {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足（行星净化清扫需 {} Cr）",
            fee.raw() / 1_000
        )));
    }
    world.ledger.transfer(
        pol_acc,
        AccountId::Households(polity_id.to_string()),
        fee,
        format!("裂隙熵蚀异端清扫专项经费 ({pl_name})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(polity_id) {
        p.last_monthly_expense += fee;
    }

    if next == 0 {
        world
            .governance
            .wild_factions
            .planetary_corruption_bp
            .remove(planet_id);
    } else {
        world
            .governance
            .wild_factions
            .planetary_corruption_bp
            .insert(planet_id.to_string(), next);
    }
    world
        .governance
        .wild_factions
        .corruption_cooldown_until_day
        .insert(planet_id.to_string(), world.clock.day + cooldown_days);
    world.governance.wild_factions.total_purges_performed += 1;

    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.stability_bp = (pl.stability_bp + stab_gain).min(10_000);
    }

    Ok(format!(
        "已在「{pl_name}」执行裂隙熵蚀清扫：清除 {}.{}% 腐化（剩余 {}.{}%），稳定度回升 +{}.{}%，获 {cooldown_days} 日净化护盾",
        cleared / 100,
        (cleared % 100) / 10,
        next / 100,
        (next % 100) / 10,
        stab_gain / 100,
        (stab_gain % 100) / 10,
    ))
}

fn set_mutual_wild_war(world: &mut WorldV2, wild_pid: &str, civ_pid: &str) {
    if let Some(wp) = world.polities.get_mut(wild_pid) {
        wp.diplomacy
            .insert(civ_pid.to_string(), DiplomaticState::War { war_score_bp: 0 });
    }
    if let Some(cp) = world.polities.get_mut(civ_pid) {
        cp.diplomacy
            .insert(wild_pid.to_string(), DiplomaticState::War { war_score_bp: 0 });
    }
}

fn clear_mutual_wild_war(world: &mut WorldV2, wild_pid: &str, civ_pid: &str) {
    if let Some(wp) = world.polities.get_mut(wild_pid) {
        wp.diplomacy
            .insert(civ_pid.to_string(), DiplomaticState::Peace);
    }
    if let Some(cp) = world.polities.get_mut(civ_pid) {
        cp.diplomacy
            .insert(wild_pid.to_string(), DiplomaticState::Peace);
    }
}

// ============================= 5. Daily & Monthly Wild Ecology Ticks =============================

fn is_volcanic_or_mineral_world(pl: &PlanetNode) -> bool {
    let cls = pl.planet_class.trim().to_ascii_lowercase();
    if matches!(
        cls.as_str(),
        "molten" | "barren" | "asteroid" | "alpine" | "arid"
    ) {
        return true;
    }
    if pl.endowment.mineral_grade_bp >= 11_000 {
        return true;
    }
    pl.surface.as_ref().is_some_and(|s| {
        matches!(
            s.climate,
            ClimateZone::VolcanicTorrid | ClimateZone::BarrenVacuum
        ) || s
            .regions
            .iter()
            .any(|r| r.terrain == SurfaceTerrainKind::VolcanicRift)
    })
}

#[inline]
fn wild_max_held_planets(world: &WorldV2, kind: WildFactionKind) -> usize {
    let fid = kind.polity_id();
    let fb = match kind {
        WildFactionKind::IronfangHolds => 8,
        WildFactionKind::InversewakeCovenant => 5,
        WildFactionKind::SilicantConcord => 4,
        WildFactionKind::StarweaveCourt => 0,
    };
    world
        .try_luts()
        .map(|l| l.rule_i64(&format!("/wild_ships/{fid}/max_held_planets"), fb))
        .unwrap_or_else(|| {
            world.data().i64_at(
                &format!("/crises/wild_factions/factions/{fid}/max_held_planets"),
                fb,
            )
        })
        .max(0) as usize
}

#[inline]
fn wild_ship_build_costs(world: &WorldV2, kind: WildFactionKind) -> (i64, i64) {
    let fid = kind.polity_id();
    if let Some(fcfg) = world.data().wild_factions.factions.get(fid) {
        return (fcfg.corvette_cost.max(1), fcfg.cruiser_cost.max(1));
    }
    match kind {
        WildFactionKind::IronfangHolds => (650, 1_300),
        WildFactionKind::InversewakeCovenant => (700, 1_350),
        WildFactionKind::SilicantConcord => (780, 1_500),
        WildFactionKind::StarweaveCourt => (STARWEAVE_CORVETTE_SOULS, STARWEAVE_CRUISER_SOULS),
    }
}

fn wild_planetary_landing_force(
    world: &WorldV2,
    kind: WildFactionKind,
) -> (i64, BTreeMap<GroundUnitKind, i64>) {
    if kind == WildFactionKind::StarweaveCourt {
        return (i64::MAX, BTreeMap::new());
    }
    let fid = kind.polity_id();
    let cost = world
        .data()
        .i64_at(
            &format!("/crises/wild_factions/factions/{fid}/landing_stock_cost"),
            480,
        )
        .max(1);
    let [u0, u1, u2] = kind.signature_units();
    let q0 = world
        .data()
        .i64_at(
            &format!("/crises/wild_factions/factions/{fid}/landing_units/0"),
            2_200,
        )
        .max(0);
    let q1 = world
        .data()
        .i64_at(
            &format!("/crises/wild_factions/factions/{fid}/landing_units/1"),
            800,
        )
        .max(0);
    let q2 = world
        .data()
        .i64_at(
            &format!("/crises/wild_factions/factions/{fid}/landing_units/2"),
            300,
        )
        .max(0);
    let mut m = BTreeMap::new();
    for (u, q) in [(u0, q0), (u1, q1), (u2, q2)] {
        if q > 0 {
            m.insert(u, q);
        }
    }
    (cost, m)
}

fn wild_inversewake_uprising_units(world: &WorldV2) -> BTreeMap<GroundUnitKind, i64> {
    let q0 = world
        .data()
        .i64_at("/crises/wild_factions/ecology_and_corruption/uprising_units/0", 2_200)
        .max(0);
    let q1 = world
        .data()
        .i64_at("/crises/wild_factions/ecology_and_corruption/uprising_units/1", 800)
        .max(0);
    let q2 = world
        .data()
        .i64_at("/crises/wild_factions/ecology_and_corruption/uprising_units/2", 220)
        .max(0);
    let mut m = BTreeMap::new();
    for (u, q) in [
        (GroundUnitKind::InverseHushZealot, q0),
        (GroundUnitKind::InverseRiftStalker, q1),
        (GroundUnitKind::InverseBoneGuard, q2),
    ] {
        if q > 0 {
            m.insert(u, q);
        }
    }
    m
}

/// Spawn 1 reinforcement wild ship at `enclave_sys` after atomically paying ecological cost
/// (for Starweave: strictly moves `free -> committed` and refuses if `free < cost`!).
fn spawn_wild_reinforcement_ship(
    world: &mut WorldV2,
    kind: WildFactionKind,
    enclave_sys: &str,
    is_cruiser: bool,
    min_free_reserve_after: i64,
) -> Result<bool, CoreError> {
    let fid = kind.polity_id();
    let (corv_cost, cruis_cost) = wild_ship_build_costs(world, kind);
    let cost = if is_cruiser { cruis_cost } else { corv_cost };

    let cur_stock = world
        .governance
        .wild_factions
        .factions
        .get(fid)
        .map(|f| f.ecological_stock)
        .unwrap_or(0);
    if cur_stock < cost.saturating_add(min_free_reserve_after) {
        return Ok(false);
    }

    if let Some(f) = world.governance.wild_factions.factions.get_mut(fid) {
        f.ecological_stock -= cost;
        if kind == WildFactionKind::StarweaveCourt {
            f.starweave_souls_committed = f.starweave_souls_committed.saturating_add(cost);
        }
    }

    let existing_enclave_flt = world.polities.get(fid).and_then(|p| {
        p.fleets
            .values()
            .find(|fl| fl.system_id == enclave_sys && fl.travel_days_left == 0)
            .map(|fl| fl.id.clone())
    });

    if let Some(flt_id) = existing_enclave_flt {
        let hc = if is_cruiser { HullClass::Cruiser } else { HullClass::Corvette };
        let dyn_scale = world.governance.wild_factions.last_wild_power_scale_bp.max(10_000);
        let specs = build_wild_ship_specs_scaled_for_world(world, kind, hc, dyn_scale);
        let sid = world.ids.alloc("wshp");
        let tag = if is_cruiser { "增援战巡" } else { "增援突袭艇" };
        world.assets.register_ship(ShipInstance {
            id: sid.clone(),
            name: format!("{}·{tag}", kind.name_zh()),
            owner: OwnerId::Polity(fid.to_string()),
            blueprint_id: format!("wild_{fid}_{}", if is_cruiser { "cruiser" } else { "corvette" }),
            hp_milli: specs.max_hp_milli,
            remaining_dv_milli: specs.delta_v_milli,
            specs,
            crew_assigned: 0,
            training_bp: 10_200,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(enclave_sys.to_string()),
            fleet_id: Some(flt_id.clone()),
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        })?;
        register_wild_ship_alien_runtime(world, &sid, kind, hc);
        if let Some(flt) = world
            .polities
            .get_mut(fid)
            .and_then(|p| p.fleets.get_mut(&flt_id))
        {
            flt.ship_ids.push(sid);
        }
    } else if is_cruiser {
        spawn_wild_fleet(world, kind, enclave_sys, 0, 1)?;
    } else {
        spawn_wild_fleet(world, kind, enclave_sys, 1, 0)?;
    }
    Ok(true)
}

/// Clean Starweave `ProphecyStrike` automatic withdrawal: ends strike war, recalls fleets home,
/// sets `CoolingDown`, and clears `crusade_target_polity` while preserving strict soul conservation!
fn execute_starweave_withdrawal(
    world: &mut WorldV2,
    now_month: u32,
    reason_zh: &str,
    notes: &mut Vec<String>,
) {
    let Some((target_opt, enc_sys, crusade_enemies)) = world
        .governance
        .wild_factions
        .factions
        .get(WILD_STARWEAVE_ID)
        .map(|f| {
            (
                f.crusade_target_polity.clone(),
                f.enclave_system_id.clone(),
                f.crusade_enemies.clone(),
            )
        })
    else {
        return;
    };

    if let Some(target_pid) = target_opt {
        if !crusade_enemies.contains(&target_pid) {
            clear_mutual_wild_war(world, WILD_STARWEAVE_ID, &target_pid);
            occupation::clear_war_pair_occupations(world, WILD_STARWEAVE_ID, &target_pid);
        }
    }

    let recall_flts: Vec<String> = world
        .polities
        .get(WILD_STARWEAVE_ID)
        .map(|p| {
            p.fleets
                .values()
                .filter(|fl| !fl.ship_ids.is_empty() && fl.system_id != enc_sys)
                .map(|fl| fl.id.clone())
                .collect()
        })
        .unwrap_or_default();
    for flt_id in recall_flts {
        let _ = military::move_fleet(world, WILD_STARWEAVE_ID, &flt_id, &enc_sys);
    }

    if let Some(f) = world
        .governance
        .wild_factions
        .factions
        .get_mut(WILD_STARWEAVE_ID)
    {
        f.invasion_phase = WildInvasionPhase::CoolingDown;
        f.crusade_target_polity = None;
        f.last_action_month = now_month;
    }

    notes.push(format!(
        "【织星预言撤离】织星古舟遗裔因{reason_zh}果断脱离接触、中止预言突击并召回全军返回古舟！"
    ));
}

fn check_and_execute_starweave_withdrawal(
    world: &mut WorldV2,
    now_month: u32,
    notes: &mut Vec<String>,
) {
    let loss_pct_lim = world
        .data()
        .i64_at(
            "/crises/wild_factions/ecology_and_corruption/starweave_strike_loss_pct_limit",
            15,
        )
        .clamp(1, 100);
    let strike_months = world
        .data()
        .i64_at(
            "/crises/wild_factions/ecology_and_corruption/starweave_strike_max_months",
            12,
        )
        .max(1) as u32;
    let active_ships = world
        .assets
        .ships
        .values()
        .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(WILD_STARWEAVE_ID.to_string()))
        .count();
    let reason_opt = world
        .governance
        .wild_factions
        .factions
        .get(WILD_STARWEAVE_ID)
        .and_then(|f| {
            if !f.is_active_invasion() {
                return None;
            }
            let strike_lost = f.starweave_souls_lost.saturating_sub(f.strike_start_souls_lost);
            if strike_lost.saturating_mul(100) >= STARWEAVE_TOTAL_SOULS.saturating_mul(loss_pct_lim) {
                Some("古舟族民战损触及警戒红线")
            } else if now_month >= f.crusade_started_month.saturating_add(strike_months) {
                Some("预言突击窗口期届满")
            } else if active_ships == 0 {
                Some("外派突击战群全员损毁")
            } else {
                None
            }
        });
    if let Some(reason_zh) = reason_opt {
        execute_starweave_withdrawal(world, now_month, reason_zh, notes);
    }
}

pub(crate) fn choose_wild_boarding_mission(
    kind: WildFactionKind,
    hull_class: HullClass,
    hp_milli: i64,
    max_hp_milli: i64,
    day: u64,
) -> BoardingMissionPlan {
    match kind {
        WildFactionKind::StarweaveCourt => {
            if hull_class == HullClass::Battleship && hp_milli.saturating_mul(2) <= max_hp_milli {
                BoardingMissionPlan::CaptureHull
            } else {
                BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::EngineRoom,
                }
            }
        }
        WildFactionKind::IronfangHolds => BoardingMissionPlan::CaptureHull,
        WildFactionKind::InversewakeCovenant => {
            if matches!(hull_class, HullClass::Battleship | HullClass::Cruiser) && day % 2 == 0 {
                BoardingMissionPlan::CaptureHull
            } else {
                BoardingMissionPlan::DestroyShip
            }
        }
        WildFactionKind::SilicantConcord => {
            if matches!(hull_class, HullClass::Battleship | HullClass::Cruiser) && day % 2 == 0 {
                BoardingMissionPlan::CaptureHull
            } else {
                BoardingMissionPlan::SabotageSpecial {
                    target: SabotageTarget::CitadelBridge,
                }
            }
        }
    }
}

fn pick_crusade_destination_system(
    world: &WorldV2,
    kind: WildFactionKind,
    wild_pid: &str,
    target_pid: &str,
) -> Option<SystemId> {
    let cap_sys = world
        .polities
        .get(target_pid)
        .map(|p| p.capital_system_id.clone());

    if kind == WildFactionKind::StarweaveCourt {
        // Starweave hunts target's largest warships / flagships surgically!
        let mut flagship_sys: Vec<(u8, SystemId)> = world
            .assets
            .ships
            .values()
            .filter(|s| {
                s.hp_milli > 0
                    && s.owner == OwnerId::Polity(target_pid.to_string())
                    && matches!(s.specs.hull_class, HullClass::Battleship | HullClass::Cruiser)
            })
            .filter_map(|s| {
                let sid = match &s.location {
                    LocationId::System(sy) | LocationId::Depot(sy) => sy.clone(),
                    _ => return None,
                };
                let prio = if s.specs.hull_class == HullClass::Battleship {
                    0u8
                } else {
                    1u8
                };
                Some((prio, sid))
            })
            .collect();
        flagship_sys.sort();
        if let Some((_, sid)) = flagship_sys.first() {
            return Some(sid.clone());
        }
        return cap_sys;
    }

    let mut ranked: Vec<(u8, i64, SystemId)> = Vec::new();
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() != Some(target_pid) {
            continue;
        }
        let is_cap = cap_sys.as_deref() == Some(sys.id.as_str());
        let mut has_eligible_planet = false;
        let mut has_mineral_planet = false;
        let mut max_corr: i64 = 0;
        for pl_id in &sys.planet_ids {
            let Some(pl) = world.galaxy.planets.get(pl_id) else {
                continue;
            };
            if !matches!(pl.stage, ColonizationStage::Operational)
                || pl.owner_polity.as_deref() != Some(target_pid)
            {
                continue;
            }
            if occupation::effective_planet_defender(world, pl_id).as_deref() == Some(wild_pid) {
                continue;
            }
            if !crisis_budget::wild_may_seize_planet_at_commit(world, pl_id) {
                continue;
            }
            has_eligible_planet = true;
            if is_volcanic_or_mineral_world(pl) {
                has_mineral_planet = true;
            }
            let corr = world
                .governance
                .wild_factions
                .planetary_corruption_bp
                .get(pl_id)
                .copied()
                .unwrap_or(0) as i64;
            max_corr = max_corr.max(corr);
        }
        if !has_eligible_planet {
            continue;
        }
        let tier: u8 = match kind {
            WildFactionKind::SilicantConcord => {
                if has_mineral_planet && !is_cap {
                    0
                } else if has_mineral_planet {
                    1
                } else if !is_cap {
                    2
                } else {
                    3
                }
            }
            WildFactionKind::InversewakeCovenant => {
                if max_corr >= 2_500 && !is_cap {
                    0
                } else if !is_cap {
                    1
                } else {
                    2
                }
            }
            WildFactionKind::IronfangHolds => {
                if !is_cap {
                    0
                } else {
                    1
                }
            }
            WildFactionKind::StarweaveCourt => 0,
        };
        ranked.push((tier, -max_corr, sys.id.clone()));
    }
    ranked.sort();
    ranked
        .first()
        .map(|(_, _, sid)| sid.clone())
        .or(cap_sys)
}

fn select_eligible_wild_crusade_target(
    world: &WorldV2,
    f: &WildFactionState,
    now_month: u32,
) -> Option<(PolityId, &'static str)> {
    let eligible_polities: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| {
            !p.defeated
                && !is_non_civilized_polity(&p.id)
                && f.truce_until_month.get(&p.id).copied().unwrap_or(0) <= now_month
                && crisis_budget::polity_has_spare_colonies_for_wild_target(world, &p.id)
        })
        .map(|p| p.id.clone())
        .collect();
    if eligible_polities.is_empty() {
        return None;
    }

    match f.kind {
        WildFactionKind::IronfangHolds => {
            if f.ecological_stock < 1_800 || f.momentum_bp < 4_200 {
                return None;
            }
            let idx = (f.crusades_launched as usize + (now_month / 12) as usize)
                % eligible_polities.len();
            Some((eligible_polities[idx].clone(), "铁牙孢子大远征"))
        }
        WildFactionKind::InversewakeCovenant => {
            let total_corr: u64 = world
                .governance
                .wild_factions
                .planetary_corruption_bp
                .values()
                .map(|&v| v as u64)
                .sum();
            if f.ecological_stock < 1_800 && total_corr < 8_000 {
                return None;
            }
            let mut by_corr: Vec<(u64, PolityId)> = eligible_polities
                .iter()
                .map(|pid| {
                    let c_sum: u64 = world
                        .governance
                        .wild_factions
                        .planetary_corruption_bp
                        .iter()
                        .filter(|(pl_id, _)| {
                            world
                                .galaxy
                                .planets
                                .get(*pl_id)
                                .is_some_and(|pl| pl.owner_polity.as_deref() == Some(pid.as_str()))
                        })
                        .map(|(_, &v)| v as u64)
                        .sum();
                    (c_sum, pid.clone())
                })
                .collect();
            by_corr.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            by_corr
                .first()
                .map(|(_, pid)| (pid.clone(), "裂隙熵蚀大侵袭"))
        }
        WildFactionKind::SilicantConcord => {
            // Dual trigger:
            // A) Any MegaCorp frontier >= Gen.4 (or galactic frontier >= Gen.4)
            // B) now_month >= 26*12 AND any living human polity owns >= 2 volcanic/mineral worlds without truce
            let mut gen4_candidates: Vec<(u8, PolityId)> = Vec::new();
            for pid in &eligible_polities {
                if let Some(cid) = world.host_corp_id_for_polity(pid) {
                    if let Some(plan) = world
                        .contracts
                        .patent_ecosystem
                        .corp_rd_plans
                        .get(&cid)
                    {
                        let max_g = plan
                            .frontiers
                            .values()
                            .map(|fp| fp.own_gen.max(fp.mil_spec_gen))
                            .max()
                            .unwrap_or(1);
                        if max_g >= 4 {
                            gen4_candidates.push((max_g, pid.clone()));
                        }
                    }
                }
            }
            if gen4_candidates.is_empty()
                && world
                    .contracts
                    .patent_ecosystem
                    .galactic_frontier_gen
                    .values()
                    .any(|&g| g >= 4)
            {
                if let Some(pid) = eligible_polities.first() {
                    gen4_candidates.push((4, pid.clone()));
                }
            }
            gen4_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            if let Some((_, pid)) = gen4_candidates.first() {
                return Some((pid.clone(), "硅枢遗物大远征"));
            }

            if now_month >= 26 * 12 {
                let mut mineral_candidates: Vec<(usize, PolityId)> = eligible_polities
                    .iter()
                    .filter_map(|pid| {
                        let cnt = world
                            .galaxy
                            .planets
                            .values()
                            .filter(|pl| {
                                matches!(pl.stage, ColonizationStage::Operational)
                                    && pl.owner_polity.as_deref() == Some(pid.as_str())
                                    && is_volcanic_or_mineral_world(pl)
                            })
                            .count();
                        (cnt >= 2).then_some((cnt, pid.clone()))
                    })
                    .collect();
                mineral_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                if let Some((_, pid)) = mineral_candidates.first() {
                    return Some((pid.clone(), "硅枢铸炉矿脉圣战"));
                }
            }
            None
        }
        WildFactionKind::StarweaveCourt => {
            if f.ecological_stock < 3_500 {
                return None;
            }
            // Compute owned system counts across ALL living human civilizations
            let mut living_counts: Vec<(usize, PolityId)> = world
                .polities
                .values()
                .filter(|p| !p.defeated && !is_non_civilized_polity(&p.id))
                .map(|p| {
                    let sys_cnt = world
                        .galaxy
                        .systems
                        .values()
                        .filter(|s| s.owner_polity.as_deref() == Some(p.id.as_str()))
                        .count();
                    (sys_cnt, p.id.clone())
                })
                .collect();
            if living_counts.is_empty() {
                return None;
            }
            let mut sorted_cnts: Vec<usize> = living_counts.iter().map(|(c, _)| *c).collect();
            sorted_cnts.sort_unstable();
            let median_sys = sorted_cnts[sorted_cnts.len() / 2].max(1);
            let total_sys = world.galaxy.systems.len().max(1);

            living_counts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let eligible_set: BTreeSet<&str> =
                eligible_polities.iter().map(|s| s.as_str()).collect();
            for (cnt, pid) in living_counts {
                if !eligible_set.contains(pid.as_str()) {
                    continue;
                }
                let hegemon_share = cnt.saturating_mul(100) >= total_sys.saturating_mul(24);
                let post_y15_lead =
                    now_month >= 15 * 12 && cnt.saturating_mul(100) >= median_sys.saturating_mul(145);
                if hegemon_share || post_y15_lead {
                    return Some((pid, "织星预言突击"));
                }
            }
            None
        }
    }
}

pub fn step_wild_factions_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.wild_factions.enabled {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    if !world.governance.wild_factions.awakened {
        let wake_month = world
            .data()
            .i64_at("/crises/wild_factions/wake_month", WILD_WAKE_MONTH as i64)
            .max(0) as u32;
        let min_wake_sys = world
            .data()
            .i64_at("/crises/wild_factions/min_wake_galaxy_systems", 36)
            .max(1) as usize;
        if world.galaxy.systems.len() >= min_wake_sys && world.clock.month_index() >= wake_month {
            notes.extend(spawn_wild_factions_now(world)?);
        }
    }
    if !world.governance.wild_factions.awakened {
        return Ok(notes);
    }
    if world
        .governance
        .wild_factions
        .factions
        .values()
        .all(|f| f.purged)
    {
        return Ok(notes);
    }

    // 1. Reconcile Starweave strict soul conservation & check daily 15% / 12m clean withdrawal!
    reconcile_starweave_souls(world);
    let now_month = world.clock.month_index();
    check_and_execute_starweave_withdrawal(world, now_month, &mut notes);

    // 2. Ironfang one-time scrap salvage from newly appended battle reports (O(1) on quiet days, zero double-harvesting!)
    let iron_alive = world
        .governance
        .wild_factions
        .factions
        .get(WILD_IRONFANG_ID)
        .is_some_and(|f| !f.purged);
    if iron_alive {
        let mut new_reps: Vec<(String, u32, bool, bool)> = Vec::new();
        for r in world.battle_reports.iter().rev() {
            if world
                .governance
                .wild_factions
                .salvaged_battle_ids
                .contains(&r.id)
            {
                break;
            }
            let iron_direct =
                r.attacker_polity == WILD_IRONFANG_ID || r.defender_polity == WILD_IRONFANG_ID;
            let total_lost = r.attacker_ships_lost + r.defender_ships_lost;
            if iron_direct || total_lost > 0 {
                new_reps.push((
                    r.id.clone(),
                    total_lost,
                    r.winner_polity.as_deref() == Some(WILD_IRONFANG_ID),
                    iron_direct,
                ));
            }
        }
        new_reps.reverse();
        let mut ambient_salvages = 0u8;
        for (rid, lost, iron_won, iron_direct) in new_reps {
            world
                .governance
                .wild_factions
                .salvaged_battle_ids
                .insert(rid);
            if let Some(iron) = world
                .governance
                .wild_factions
                .factions
                .get_mut(WILD_IRONFANG_ID)
            {
                if !iron.purged {
                    if iron_direct {
                        let gain = ((lost as i64) * 90).min(540);
                        iron.ecological_stock = (iron.ecological_stock + gain).min(12_000);
                        iron.momentum_bp = (iron.momentum_bp + 650).min(10_000);
                        if iron_won {
                            iron.last_major_win_month = now_month;
                        }
                    } else if ambient_salvages < 2 {
                        // Scavenge drifting debris & war-fervor from galactic battles (bounded per day!)
                        ambient_salvages += 1;
                        let gain = ((lost as i64) * 40).min(160);
                        iron.ecological_stock = (iron.ecological_stock + gain).min(12_000);
                        if iron.invasion_phase != WildInvasionPhase::CoolingDown {
                            iron.momentum_bp = (iron.momentum_bp + 180).min(6_500);
                        }
                    }
                }
            }
        }
    }

    // 3. Active Wild Fleet Daily Execution: Planetary Surface Landings!
    // (Wild ship-to-ship boarding is handled in unified O(contested_systems) `boarding_combat::plan_tactical_ai_boarding_launches`!)
    // Precompute occupied planet counts for all wild factions in ONE single pass over `planet_forces`
    // only when at least one non-Starweave wild faction is actively invading.
    let any_active_landing_faction = WildFactionKind::ALL.iter().any(|&kind| {
        kind != WildFactionKind::StarweaveCourt
            && world
                .governance
                .wild_factions
                .factions
                .get(kind.polity_id())
                .is_some_and(|f| !f.purged && f.is_active_invasion())
    });
    if !any_active_landing_faction {
        return Ok(notes);
    }
    let wild_occupied_counts = count_all_wild_occupied_planets(world);

    for kind in WildFactionKind::ALL {
        if kind == WildFactionKind::StarweaveCourt {
            continue;
        }
        let wild_pid = kind.polity_id();
        let Some(eco_stock) = world
            .governance
            .wild_factions
            .factions
            .get(wild_pid)
            .and_then(|f| (!f.purged && f.is_active_invasion()).then_some(f.ecological_stock))
        else {
            continue;
        };
        let base_occupied = wild_occupied_counts.get(wild_pid).copied().unwrap_or(0);
        let held_planets = base_occupied
            + world
                .governance
                .ground_warfare
                .active_campaigns
                .values()
                .filter(|c| c.attacker_polity == wild_pid)
                .count();
        let max_planets = wild_max_held_planets(world, kind);
        if held_planets >= max_planets {
            continue;
        }
        let (army_cost, landing_units) = wild_planetary_landing_force(world, kind);
        if eco_stock < army_cost || landing_units.is_empty() {
            continue;
        }
        let stationary_fleets: Vec<(String, SystemId)> = world
            .polities
            .get(wild_pid)
            .map(|wp| {
                wp.fleets
                    .values()
                    .filter(|fl| {
                        fl.travel_days_left == 0
                            && fl.ship_ids.iter().any(|sid| {
                                world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0)
                            })
                    })
                    .map(|fl| (fl.id.clone(), fl.system_id.clone()))
                    .collect()
            })
            .unwrap_or_default();

        for (_flt_id, sys_id) in stationary_fleets {
            let orbit_open = world.galaxy.systems.get(&sys_id).is_some_and(|sys| {
                sys.orbital_control_by.as_deref() == Some(wild_pid) || sys.starbase_hp == 0
            });
            if !orbit_open {
                continue;
            }
            let cur_held = base_occupied
                + world
                    .governance
                    .ground_warfare
                    .active_campaigns
                    .values()
                    .filter(|c| c.attacker_polity == wild_pid)
                    .count();
            if cur_held >= max_planets {
                break;
            }
            let cur_stock = world
                .governance
                .wild_factions
                .factions
                .get(wild_pid)
                .map(|f| f.ecological_stock)
                .unwrap_or(0);
            if cur_stock < army_cost {
                break;
            }
            let candidate_planet: Option<PlanetId> = world
                .galaxy
                .systems
                .get(&sys_id)
                .map(|sys| sys.planet_ids.clone())
                .unwrap_or_default()
                .into_iter()
                .find(|pl_id| {
                    if world
                        .governance
                        .ground_warfare
                        .active_campaigns
                        .contains_key(pl_id)
                    {
                        return false;
                    }
                    let Some(pl) = world.galaxy.planets.get(pl_id) else {
                        return false;
                    };
                    if !matches!(pl.stage, ColonizationStage::Operational) {
                        return false;
                    }
                    let Some(owner_pid) = pl.owner_polity.as_deref() else {
                        return false;
                    };
                    if is_non_civilized_polity(owner_pid)
                        || !military::polities_at_war(world, wild_pid, owner_pid)
                    {
                        return false;
                    }
                    if occupation::effective_planet_defender(world, pl_id).as_deref()
                        == Some(wild_pid)
                    {
                        return false;
                    }
                    crisis_budget::wild_may_seize_planet_at_commit(world, pl_id)
                });
            if let Some(pl_id) = candidate_planet {
                if let Ok(msg) = crate::v2::ground_warfare::launch_wild_planetary_invasion(
                    world,
                    wild_pid,
                    &pl_id,
                    landing_units.clone(),
                    false,
                ) {
                    if let Some(f) = world.governance.wild_factions.factions.get_mut(wild_pid) {
                        f.ecological_stock = f.ecological_stock.saturating_sub(army_cost);
                    }
                    notes.push(msg);
                }
            }
        }
    }

    Ok(notes)
}

/// Monthly Wild Factions ecology, purge checks, replenishment, cooldowns & active crusade steering
/// (Slot `11a`). Rotating minor crisis authorization & 25–40y deep-space resurgence execute in
/// Slot `11b` (`run_wild_director_month` driven by `scripts/v2/directors/wild_director.lua`)!
pub fn settle_wild_factions_month_core(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.wild_factions.enabled || !world.governance.wild_factions.awakened {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    reconcile_starweave_souls(world);

    let fids: Vec<PolityId> = world
        .governance
        .wild_factions
        .factions
        .keys()
        .cloned()
        .collect();
    for fid in fids {
        let Some(f_snap) = world.governance.wild_factions.factions.get(&fid).cloned() else {
            continue;
        };
        if f_snap.purged {
            continue;
        }
        let active_ships = world
            .assets
            .ships
            .values()
            .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(fid.clone()))
            .count();

        // Check genuine purge: 0 ships AND enclave garrison wiped out!
        if active_ships == 0 && f_snap.enclave_garrison.is_empty() {
            if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                f.purged = true;
                f.invasion_phase = WildInvasionPhase::Purged;
                f.crusade_target_polity = None;
                f.crusade_enemies.clear();
            }
            if let Some(wp) = world.polities.get_mut(&fid) {
                wp.defeated = true;
                wp.fleets.clear();
            }
            liberate_all_wild_occupations(world, &fid);
            reconcile_starweave_souls(world);
            continue;
        }

        let held_planets = count_wild_occupied_planets(world, &fid);
        let max_held_planets = wild_max_held_planets(world, f_snap.kind);

        // Lua decides ecological growth, campaign transitions and the funded
        // reinforcement mix. Rust owns inventory, fleet creation and soul conservation.
        let data = world.data_arc();
        let ec = &data.merged_json_root["crises"]["wild_factions"]["ecology_and_corruption"];
        let setting = |key: &str| ec[key].as_i64().unwrap();
        let plan = crate::v2::policy_host::eval_data_lua_policy(&data,
            "combat/crisis_and_wild_rules.lua", "evaluate_wild_ecology_month",
            &serde_json::json!({
                "faction_id": fid, "now_month": now_month, "ship_count": active_ships,
                "occupied_planets": held_planets.min(max_held_planets),
                "ecological_stock": f_snap.ecological_stock, "momentum_bp": f_snap.momentum_bp,
                "invasion_phase": f_snap.invasion_phase, "last_major_win_month": f_snap.last_major_win_month,
                "last_action_month": f_snap.last_action_month, "crusade_started_month": f_snap.crusade_started_month,
                "starweave_total_ark_pool": f_snap.starweave_total_ark_pool,
                "starweave_souls_lost": f_snap.starweave_souls_lost,
                "strike_start_souls_lost": f_snap.strike_start_souls_lost,
                "corrupted_planet_count": world.governance.wild_factions.planetary_corruption_bp.values().filter(|&&bp| bp > 0).count()
            }))?;
        if plan["skip"] == true { continue; }
        let f = world.governance.wild_factions.factions.get_mut(&fid).unwrap();
        if f.kind != WildFactionKind::StarweaveCourt {
            f.ecological_stock = plan["next_stock"].as_i64().unwrap();
        }
        f.momentum_bp = plan["next_momentum_bp"].as_u64().unwrap() as u32;
        if plan["trigger_splinter"] == true || plan["trigger_crusade_timeout"] == true {
            f.invasion_phase = WildInvasionPhase::CoolingDown;
            f.crusade_target_polity = None;
            f.last_action_month = now_month;
            if plan["trigger_splinter"] == true {
                notes.push("【铁牙部族裂解】铁牙孢子战帮大远征久攻未克爆发内讧，废料骤减、战狂气势暴跌并转入整补休整！".into());
            }
        }
        if f_snap.kind == WildFactionKind::StarweaveCourt {
            if plan["trigger_starweave_withdraw"] == true {
                execute_starweave_withdrawal(world, now_month, plan["withdraw_reason"].as_str().unwrap(), &mut notes);
            } else if active_ships == 0 {
                check_and_execute_starweave_withdrawal(world, now_month, &mut notes);
            }
        }
        if f_snap.kind == WildFactionKind::InversewakeCovenant {
                let swarm_stagger_pause = world.governance.void_swarm.stage
                    == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
                    && world.data().rules.crisis_mode == "staggered";
                let mut candidates: Vec<(u8, u32, i32, PlanetId, PolityId)> = if swarm_stagger_pause {
                    Vec::new()
                } else {
                    world
                        .galaxy
                        .planets
                        .values()
                        .filter(|p| {
                            matches!(p.stage, ColonizationStage::Operational)
                                && p.owner_polity
                                    .as_deref()
                                    .is_some_and(|o| !is_non_civilized_polity(o))
                                && world
                                    .governance
                                    .wild_factions
                                    .corruption_cooldown_until_day
                                    .get(&p.id)
                                    .copied()
                                    .unwrap_or(0)
                                    <= now_day
                        })
                        .filter_map(|p| {
                            let cur_corr = world
                                .governance
                                .wild_factions
                                .planetary_corruption_bp
                                .get(&p.id)
                                .copied()
                                .unwrap_or(0);
                            if cur_corr == 0 && p.happiness_bp >= setting("infiltration_happiness_bp") as i32 && p.stability_bp >= setting("infiltration_stability_bp") as i32 {
                                return None;
                            }
                            let brewing_tier = if cur_corr > 0 { 0u8 } else { 1u8 };
                            Some((
                                brewing_tier,
                                cur_corr,
                                p.happiness_bp.min(p.stability_bp),
                                p.id.clone(),
                                p.owner_polity.clone()?,
                            ))
                        })
                        .collect()
                };
                candidates.sort_by(|a, b| {
                    a.0.cmp(&b.0)
                        .then_with(|| b.1.cmp(&a.1))
                        .then_with(|| a.2.cmp(&b.2))
                        .then_with(|| a.3.cmp(&b.3))
                });

                for (_, current, _, pl_id, owner_pid) in candidates.into_iter().take(setting("infiltration_slots") as usize) {
                    let result = crate::v2::policy_host::eval_data_lua_policy(&data,
                        "combat/crisis_and_wild_rules.lua", "evaluate_planetary_corruption_month",
                        &serde_json::json!({
                            "current_corruption_bp": current, "targeted": true, "inversewake_alive": true,
                            "stability_bp": world.galaxy.planets[&pl_id].stability_bp
                        }))?;
                    world.governance.wild_factions.planetary_corruption_bp.insert(
                        pl_id.clone(), result["next_corruption_bp"].as_u64().unwrap() as u32);
                    if result["trigger_uprising"] == true {
                        world.governance.wild_factions.corruption_cooldown_until_day.insert(
                            pl_id.clone(), now_day + result["uprising_cooldown_days"].as_u64().unwrap());
                        let cur_held = count_wild_occupied_planets(world, WILD_INVERSEWAKE_ID);
                        let can_seize = cur_held < max_held_planets
                            && !world
                                .governance
                                .ground_warfare
                                .active_campaigns
                                .contains_key(&pl_id)
                            && occupation::effective_planet_defender(world, &pl_id).as_deref()
                                != Some(WILD_INVERSEWAKE_ID)
                            && crisis_budget::wild_may_seize_planet_at_commit(world, &pl_id);

                        if can_seize {
                            set_mutual_wild_war(world, WILD_INVERSEWAKE_ID, &owner_pid);
                            let uprising_units = wild_inversewake_uprising_units(world);
                            match crate::v2::ground_warfare::launch_wild_planetary_invasion(
                                world,
                                WILD_INVERSEWAKE_ID,
                                &pl_id,
                                uprising_units,
                                true,
                            ) {
                                Ok(msg) => {
                                    if let Some(f) =
                                        world.governance.wild_factions.factions.get_mut(&fid)
                                    {
                                        if f.crusades_launched == 0 {
                                            f.crusades_launched = 1;
                                        }
                                        f.last_action_month = now_month;
                                        f.momentum_bp = (f.momentum_bp + setting("uprising_momentum_bp") as u32).min(10_000);
                                    }
                                    notes.push(format!("【裂隙地表暴动】{msg}"));
                                }
                                Err(_) => {
                                    if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                                        pl.stability_bp = (pl.stability_bp - setting("uprising_stability_loss_bp") as i32).max(setting("uprising_min_stability_bp") as i32);
                                    }
                                }
                            }
                        } else if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                            // Protected by Y045 last-colony guard or held-planet cap -> unrest only!
                            pl.stability_bp = (pl.stability_bp - setting("uprising_stability_loss_bp") as i32).max(setting("uprising_min_stability_bp") as i32);
                        }
                    }
                }
        }

        let reserve = plan["min_free_reserve"].as_i64().unwrap();
        let cruisers = plan["build_cruisers"].as_u64().unwrap();
        let corvettes = plan["build_corvettes"].as_u64().unwrap();
        let slots = (plan["ship_cap"].as_u64().unwrap() as usize).saturating_sub(active_ships);
        for i in 0..(cruisers + corvettes).min(slots as u64) {
            if !spawn_wild_reinforcement_ship(world, f_snap.kind, &f_snap.enclave_system_id,
                i < cruisers, reserve)? { break; }
        }
        if plan["exit_cooldown"] == true {
            let f = world.governance.wild_factions.factions.get_mut(&fid).unwrap();
            f.invasion_phase = WildInvasionPhase::Probing;
        }

        // 4. Active Crusade Opening is now strictly authorized by Layer-2 Lua `wild_director.lua` (Slot 11b)
        //    to enforce clean 4-faction rotation without single-faction monopoly!
        let active_ships_now = world
            .assets
            .ships
            .values()
            .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(fid.clone()))
            .count();

        // 5. Active Crusade Steering vs Temporary Skirmish Maintenance (NO forced peace on Swarm wake — Codex M6!)
        let f_post = world.governance.wild_factions.factions[&fid].clone();
        if f_post.is_active_invasion() {
            let target_opt = f_post.crusade_target_polity.clone();
            let target_invalid = target_opt.as_ref().is_none_or(|t| {
                world.polities.get(t).is_none_or(|p| p.defeated)
                    || f_post.truce_until_month.get(t).copied().unwrap_or(0) > now_month
            });
            if target_invalid {
                if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                    f.invasion_phase = WildInvasionPhase::CoolingDown;
                    f.crusade_target_polity = None;
                    f.last_action_month = now_month;
                }
            } else if let Some(target_pid) = target_opt {
                set_mutual_wild_war(world, &fid, &target_pid);
                if let Some(dest_sys) =
                    pick_crusade_destination_system(world, f_post.kind, &fid, &target_pid)
                {
                    let idle_flts: Vec<(String, SystemId)> = world
                        .polities
                        .get(&fid)
                        .map(|wp| {
                            wp.fleets
                                .values()
                                .filter(|fl| fl.route.is_empty() && !fl.ship_ids.is_empty())
                                .map(|fl| (fl.id.clone(), fl.system_id.clone()))
                                .collect()
                        })
                        .unwrap_or_default();
                    for (flt_id, cur_sys) in idle_flts {
                        if cur_sys == dest_sys {
                            continue;
                        }
                        // Stay put if already fighting/sieging a valid target system of `target_pid`
                        let busy_in_target_sys = world.galaxy.systems.get(&cur_sys).is_some_and(|s| {
                            s.owner_polity.as_deref() == Some(target_pid.as_str())
                                && s.occupied_by.as_deref() != Some(fid.as_str())
                        });
                        if !busy_in_target_sys {
                            let _ = military::move_fleet(world, &fid, &flt_id, &dest_sys);
                        }
                    }
                }
            }
        } else {
            // Auto-conclude temporary skirmish wars (where human polity did NOT declare an explicit crusade
            // and wild faction is NOT in ActiveInvasion) after 18m or fleet wipeout — NEVER on Swarm wake!
            if active_ships_now == 0 || now_month >= f_post.last_action_month.saturating_add(18) {
                let war_civs: Vec<PolityId> = world
                    .polities
                    .get(&fid)
                    .map(|wp| {
                        wp.diplomacy
                            .iter()
                            .filter_map(|(oid, d)| {
                                (!is_non_civilized_polity(oid)
                                    && matches!(d, DiplomaticState::War { .. })
                                    && !f_post.crusade_enemies.contains(oid))
                                .then_some(oid.clone())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for cid in war_civs {
                    clear_mutual_wild_war(world, &fid, &cid);
                }
            }

            // Periodic probing frontier skirmish raid for aggressive Ironfang & Inversewake
            // (freezes launching NEW raids when crisis budget is saturated, without erasing ongoing wars!)
            if plan["launch_probing_raid"] == true
                && crisis_budget::can_open_wild_crisis_front(world, f_post.kind)
            {
                let cap_systems: BTreeSet<String> = world
                    .polities
                    .values()
                    .filter(|p| !is_non_civilized_polity(&p.id))
                    .map(|p| p.capital_system_id.clone())
                    .collect();
                let mut targets: Vec<(String, String)> = world
                    .galaxy
                    .systems
                    .values()
                    .filter(|s| {
                        !cap_systems.contains(&s.id)
                            && s.owner_polity.as_deref().is_some_and(|o| {
                                !is_non_civilized_polity(o)
                                    && world.polities.get(o).is_some_and(|p| !p.defeated)
                                    && f_post.truce_until_month.get(o).copied().unwrap_or(0)
                                        <= now_month
                                    && crisis_budget::polity_has_spare_colonies_for_wild_target(
                                        world,
                                        &o.to_string(),
                                    )
                            })
                    })
                    .map(|s| (s.id.clone(), s.owner_polity.clone().unwrap()))
                    .collect();
                targets.sort();
                let target_opt = if targets.is_empty() {
                    None
                } else {
                    let idx =
                        ((now_month / 24) as usize + (f_post.kind as usize) * 3) % targets.len();
                    Some(targets[idx].clone())
                };

                if let Some((target_sys, target_pid)) = target_opt {
                    if let Some(flt_id) = world.polities.get(&fid).and_then(|p| {
                        p.fleets
                            .values()
                            .find(|fl| fl.route.is_empty() && !fl.ship_ids.is_empty())
                            .map(|fl| fl.id.clone())
                    }) {
                        set_mutual_wild_war(world, &fid, &target_pid);
                        if military::move_fleet(world, &fid, &flt_id, &target_sys).is_ok() {
                            if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                                f.raids_launched += 1;
                                f.last_action_month = now_month;
                            }
                        }
                    }
                }
            }
        }
    }

    reconcile_starweave_souls(world);
    Ok(notes)
}

/// Convenience wrapper for standalone tests: runs Slot `11a` core settlement + Slot `11b` Lua director.
pub fn settle_wild_factions_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = settle_wild_factions_month_core(world)?;
    #[cfg(feature = "lua-runtime")]
    {
        let mut host = crate::v2::policy_host::V2LuaPolicyHost::from_compiled_with_luts(
            world.data_arc(),
            world.runtime_luts.clone().expect("bound wild faction LUTs"),
        )?;
        notes.extend(run_wild_director_month(world, &mut host)?);
    }
    Ok(notes)
}

/// Slot `11b` Layer-2 Lua Director (`scripts/v2/directors/wild_director.lua`) + Rust `ValidatedAction`:
/// Drives dynamic galactic power scaling, 4-faction rotating Minor Crisis launches, and 25–40y
/// deep-space resurgence (with honest finite Starweave Sister-Ark soul pools!).
pub fn run_wild_director_month(
    world: &mut WorldV2,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    if !world.governance.wild_factions.enabled || !world.governance.wild_factions.awakened {
        return Ok(Vec::new());
    }
    let power_snap = crate::v2::crisis_budget::refresh_galactic_power_ratchet(world);
    let now_month = world.clock.month_index();

    if world.governance.wild_factions.rotation_queue.is_empty() {
        world.governance.wild_factions.rotation_queue =
            world.data().wild_factions.rotation_order.clone();
    }

    let mode = crisis_budget::CrisisMode::parse(&world.rules_cfg.crisis_mode);
    let max_half_slots = mode.max_half_slots_with_data(&rules_data, world.rules_cfg.max_crisis_half_slots);
    let used_half_slots = crisis_budget::current_used_crisis_half_slots(world);
    let swarm_active_or_tremors = world.governance.void_swarm.enabled
        && matches!(
            world.governance.void_swarm.stage,
            crate::v2::void_swarm::VoidSwarmStage::SubspaceTremors
                | crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
        );

    let mut fact_map = BTreeMap::new();
    let fids: Vec<PolityId> = world
        .governance
        .wild_factions
        .factions
        .keys()
        .cloned()
        .collect();
    for fid in &fids {
        let Some(f) = world.governance.wild_factions.factions.get(fid) else {
            continue;
        };
        let active_ships = world
            .assets
            .ships
            .values()
            .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(fid.clone()))
            .count();
        let min_launch = world
            .data()
            .wild_factions
            .factions
            .get(fid)
            .map(|d| d.min_launch_ships)
            .unwrap_or(3);
        let has_target = !f.purged
            && !f.is_active_invasion()
            && f.invasion_phase != WildInvasionPhase::CoolingDown
            && active_ships >= min_launch
            && select_eligible_wild_crusade_target(world, f, now_month).is_some();

        let mut rng = crate::v2::types::DetRng::from_parts(
            &world.rng_secret,
            "v2_wild_resurgence",
            u64::from(now_month)
                .wrapping_mul(31)
                .wrapping_add(u64::from(f.kind as u8))
                .wrapping_add(u64::from(f.resurgence_count) * 97),
        );
        fact_map.insert(
            fid.clone(),
            crate::v2::policy_host::WildDirectorFactionFact {
                id: fid.clone(),
                purged: f.purged,
                ready_to_launch: has_target,
                half_slot_cost: crisis_budget::wild_faction_half_slot_cost_world(world, f.kind),
                resurgence_due_month: f.resurgence_due_month.unwrap_or(0),
                resurgence_roll_bp: rng.range_i64(0, 10_000),
            },
        );
    }

    // Deterministically aggregate unconsumed Ascension CrisisIntents per wild_faction_id (highest pressure first).
    let mut best_intent_by_faction: BTreeMap<String, sc_v2_lua::host::WildDirectorAscensionIntent> =
        BTreeMap::new();
    for ci in &world.society.pending_crisis_intents {
        if ci.consumed {
            continue;
        }
        let replace = match best_intent_by_faction.get(&ci.wild_faction_id) {
            None => true,
            Some(prev) => {
                ci.pressure_bp > prev.pressure_bp
                    || (ci.pressure_bp == prev.pressure_bp
                        && ci.source_polity_id < prev.source_polity_id)
            }
        };
        if replace {
            best_intent_by_faction.insert(
                ci.wild_faction_id.clone(),
                sc_v2_lua::host::WildDirectorAscensionIntent {
                    faction_id: ci.wild_faction_id.clone(),
                    route_id: ci.route_id.clone(),
                    source_polity_id: ci.source_polity_id.clone(),
                    target_system_id: ci.target_system_id.clone(),
                    pressure_bp: ci.pressure_bp,
                },
            );
        }
    }
    let ascension_intents: Vec<sc_v2_lua::host::WildDirectorAscensionIntent> =
        best_intent_by_faction.into_values().collect();

    let input = crate::v2::policy_host::WildDirectorInput {
        enabled: world.governance.wild_factions.enabled,
        awakened: world.governance.wild_factions.awakened,
        month: now_month,
        composite_power: power_snap.composite_power,
        avg_tech_fom_bp: power_snap.avg_tech_fom_bp,
        swarm_active_or_tremors,
        max_half_slots,
        used_half_slots,
        rotation_queue: world.governance.wild_factions.rotation_queue.clone(),
        factions: fact_map,
        ascension_intents,
    };

    let decisions = host.evaluate_wild_director(&input)?;
    apply_wild_director_decisions(world, decisions, now_month)
}

fn apply_wild_director_decisions(
    world: &mut WorldV2,
    decisions: Vec<crate::v2::policy_host::WildDirectorDecision>,
    now_month: u32,
) -> Result<Vec<String>, CoreError> {
    use crate::v2::policy_host::WildDirectorDecision;

    let mut notes = Vec::new();
    let cfg = world.data().wild_factions.clone();

    for dec in decisions {
        match dec {
            WildDirectorDecision::UpdatePowerScale { wild_power_scale_bp } => {
                world.governance.wild_factions.last_wild_power_scale_bp =
                    wild_power_scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp);
            }
            WildDirectorDecision::ScheduleResurgence {
                faction_id,
                due_month,
            } => {
                if let Some(f) = world.governance.wild_factions.factions.get_mut(&faction_id) {
                    if f.purged && f.resurgence_due_month.is_none() {
                        let clamped = due_month.clamp(
                            now_month.saturating_add(cfg.resurgence_min_months),
                            now_month.saturating_add(cfg.resurgence_max_months.max(cfg.resurgence_min_months)),
                        );
                        f.resurgence_due_month = Some(clamped);
                    }
                }
            }
            WildDirectorDecision::ExecuteResurgence {
                faction_id,
                wild_power_scale_bp,
            } => {
                world.governance.wild_factions.last_wild_power_scale_bp =
                    wild_power_scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp);
                if let Some(msg) = execute_wild_deep_space_resurgence(world, &faction_id, now_month)? {
                    notes.push(msg);
                }
            }
            WildDirectorDecision::AuthorizeRotationCrusade {
                faction_id,
                wild_power_scale_bp,
            } => {
                world.governance.wild_factions.last_wild_power_scale_bp =
                    wild_power_scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp);
                let Some(f_cur) = world.governance.wild_factions.factions.get(&faction_id).cloned() else {
                    continue;
                };
                if f_cur.purged
                    || f_cur.is_active_invasion()
                    || f_cur.invasion_phase == WildInvasionPhase::CoolingDown
                    || !crisis_budget::can_open_wild_crisis_front(world, f_cur.kind)
                {
                    continue;
                }
                if let Some((target_pid, op_label_zh)) =
                    select_eligible_wild_crusade_target(world, &f_cur, now_month)
                {
                    set_mutual_wild_war(world, &faction_id, &target_pid);
                    if let Some(f) = world.governance.wild_factions.factions.get_mut(&faction_id) {
                        f.invasion_phase = WildInvasionPhase::ActiveInvasion;
                        f.crusade_target_polity = Some(target_pid.clone());
                        f.crusade_started_month = now_month;
                        f.last_major_win_month = now_month;
                        f.crusades_launched += 1;
                        f.last_action_month = now_month;
                        if f.kind == WildFactionKind::StarweaveCourt {
                            f.strike_start_souls_lost = f.starweave_souls_lost;
                        }
                    }
                    // Rotate this faction to the tail of the queue so the 4 factions genuinely take turns!
                    let rq = &mut world.governance.wild_factions.rotation_queue;
                    rq.retain(|id| id != &faction_id);
                    rq.push(faction_id.clone());

                    let target_name = world
                        .polities
                        .get(&target_pid)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| target_pid.clone());
                    let (_, cruis_cost) = wild_ship_build_costs(world, f_cur.kind);
                    let has_live_flagship = world.assets.ships.values().any(|s| {
                        s.hp_milli > 0
                            && s.owner == OwnerId::Polity(faction_id.clone())
                            && matches!(s.specs.hull_class, HullClass::Battleship)
                    });
                    let flagship_cost = if f_cur.kind == WildFactionKind::StarweaveCourt {
                        starweave_ship_soul_cost_for_data(world.data(), HullClass::Battleship)
                    } else {
                        cruis_cost.saturating_mul(2)
                    };
                    let cur_stock_now = world
                        .governance
                        .wild_factions
                        .factions
                        .get(&faction_id)
                        .map(|f| f.ecological_stock)
                        .unwrap_or(0);
                    if !has_live_flagship && cur_stock_now >= flagship_cost {
                        if let Some(f) = world.governance.wild_factions.factions.get_mut(&faction_id) {
                            f.ecological_stock -= flagship_cost;
                            if f.kind == WildFactionKind::StarweaveCourt {
                                f.starweave_souls_committed =
                                    f.starweave_souls_committed.saturating_add(flagship_cost);
                            }
                        }
                        let _ = spawn_wild_fleet_with_flagship(
                            world,
                            f_cur.kind,
                            &f_cur.enclave_system_id,
                            0,
                            0,
                            1,
                        );
                    }
                    notes.push(format!(
                        "【{op_label_zh}爆发】「{}」按轮番小危机队列集结主力战群（动态倍率 {}%），向人类政权「{target_name}」发起深空进犯！",
                        f_cur.kind.name_zh(),
                        world.governance.wild_factions.last_wild_power_scale_bp / 100
                    ));
                }
            }
            WildDirectorDecision::AuthorizeAscensionOutbreak {
                faction_id,
                route_id,
                target_polity_id,
                target_system_id: _,
                wild_power_scale_bp,
                localized,
            } => {
                world.governance.wild_factions.last_wild_power_scale_bp =
                    wild_power_scale_bp.clamp(cfg.scale_floor_bp, cfg.scale_cap_bp);
                for ci in &mut world.society.pending_crisis_intents {
                    if !ci.consumed && ci.wild_faction_id == faction_id {
                        ci.consumed = true;
                    }
                }
                let Some(f_cur) = world.governance.wild_factions.factions.get(&faction_id).cloned() else {
                    continue;
                };
                if f_cur.purged
                    || f_cur.is_active_invasion()
                    || !world.polities.contains_key(&target_polity_id)
                {
                    continue;
                }
                if !localized && !crisis_budget::can_open_wild_crisis_front(world, f_cur.kind) {
                    continue;
                }
                set_mutual_wild_war(world, &faction_id, &target_polity_id);
                if let Some(f) = world.governance.wild_factions.factions.get_mut(&faction_id) {
                    f.invasion_phase = WildInvasionPhase::ActiveInvasion;
                    f.crusade_target_polity = Some(target_polity_id.clone());
                    f.crusade_started_month = now_month;
                    f.last_major_win_month = now_month;
                    f.crusades_launched += 1;
                    f.last_action_month = now_month;
                    if f.kind == WildFactionKind::StarweaveCourt {
                        f.strike_start_souls_lost = f.starweave_souls_lost;
                    }
                }
                let rq = &mut world.governance.wild_factions.rotation_queue;
                rq.retain(|id| id != &faction_id);
                rq.push(faction_id.clone());
                if let Some(ps) = world.society.polities.get_mut(&target_polity_id) {
                    if let Some(r) = ps.ascension_routes.get_mut(&route_id) {
                        r.crisis_stage = crate::v2::society::AscensionCrisisStage::OutbreakActive;
                        r.last_crisis_month = Some(now_month);
                    }
                }
                let target_name = world
                    .polities
                    .get(&target_polity_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| target_polity_id.clone());
                let scope_zh = if localized { "局部异变反噬" } else { "飞升共鸣远征" };
                notes.push(format!(
                    "⚡【飞升危机反噬 · {scope_zh}】「{target_name}」推进「{route_id}」引动「{}」敌对介入！（受统一危机槽位与有限魂石/生态池约束）",
                    f_cur.kind.name_zh()
                ));
            }
        }
    }

    reconcile_starweave_souls(world);
    Ok(notes)
}

/// Revive a purged Wild Faction from deep space after 25–40 years at an outer-rim system.
/// Preserves 100% SFC (0 credits), 100% human `OriginCohort` conservation, and Starweave's honest
/// finite Sister-Ark soul pool (`free + committed + lost == starweave_total_ark_pool`, 0 free monthly growth!).
fn execute_wild_deep_space_resurgence(
    world: &mut WorldV2,
    faction_id: &str,
    now_month: u32,
) -> Result<Option<String>, CoreError> {
    let Some(f_snap) = world.governance.wild_factions.factions.get(faction_id).cloned() else {
        return Ok(None);
    };
    if !f_snap.purged {
        return Ok(None);
    }
    let kind = f_snap.kind;
    let cap_systems: BTreeSet<String> = world
        .polities
        .values()
        .filter(|p| !is_non_civilized_polity(&p.id) && !p.defeated)
        .map(|p| p.capital_system_id.clone())
        .collect();
    let occupied_enclaves: BTreeSet<String> = world
        .governance
        .wild_factions
        .factions
        .values()
        .filter(|f| !f.purged)
        .map(|f| f.enclave_system_id.clone())
        .collect();

    // Pick a deterministic outer-rim non-capital, non-occupied-enclave system (prefer unowned).
    let mut cands: Vec<(u8, String, String)> = world
        .galaxy
        .systems
        .values()
        .filter(|s| {
            !cap_systems.contains(&s.id)
                && !occupied_enclaves.contains(&s.id)
                && !s.planet_ids.is_empty()
                && s.owner_polity.as_deref() != Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
        })
        .map(|s| {
            let tier = if s.owner_polity.is_none() { 0u8 } else { 1u8 };
            (tier, s.id.clone(), s.planet_ids[0].clone())
        })
        .collect();
    cands.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let Some((_, sys_id, pl_id)) = cands.first().cloned() else {
        return Ok(None);
    };

    let sister_ark_souls = world.data().wild_factions.starweave_sister_ark_souls.max(6_000);
    let (init_stock, init_garrison, corv, cruis) = match kind {
        WildFactionKind::IronfangHolds => (
            2_400i64,
            BTreeMap::from([
                (GroundUnitKind::IronfangMob, 4_500),
                (GroundUnitKind::IronfangSlagLobber, 1_800),
                (GroundUnitKind::IronfangJuggernaut, 800),
            ]),
            6u32,
            3u32,
        ),
        WildFactionKind::StarweaveCourt => (
            sister_ark_souls,
            BTreeMap::from([
                (GroundUnitKind::StarweaveBlade, 900),
                (GroundUnitKind::StarweaveVoidStrand, 600),
                (GroundUnitKind::StarweaveCrystalGuard, 300),
            ]),
            4u32,
            2u32,
        ),
        WildFactionKind::SilicantConcord => (
            2_800i64,
            BTreeMap::from([
                (GroundUnitKind::SilicantCyberGuard, 3_500),
                (GroundUnitKind::SilicantAnvilWalker, 900),
                (GroundUnitKind::SilicantSearAdept, 1_200),
            ]),
            4u32,
            3u32,
        ),
        WildFactionKind::InversewakeCovenant => (
            2_200i64,
            BTreeMap::from([
                (GroundUnitKind::InverseHushZealot, 4_500),
                (GroundUnitKind::InverseRiftStalker, 1_400),
                (GroundUnitKind::InverseBoneGuard, 500),
            ]),
            5u32,
            3u32,
        ),
    };

    if let Some(wp) = world.polities.get_mut(faction_id) {
        wp.defeated = false;
        wp.capital_system_id = sys_id.clone();
        wp.capital_planet_id = pl_id.clone();
    }
    if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
        if sys.owner_polity.is_none() {
            sys.owner_polity = Some(faction_id.to_string());
            sys.starbase_hp = sys.starbase_max_hp.max(320_000);
        }
    }

    let (eff_init_stock, sw_committed) = if kind == WildFactionKind::StarweaveCourt {
        let garrison_sum: i64 = init_garrison.values().sum();
        let ship_souls = (corv as i64) * 500 + (cruis as i64) * 1_100;
        let committed = (garrison_sum + ship_souls).min(init_stock);
        (init_stock - committed, committed)
    } else {
        (init_stock, 0)
    };

    if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
        f.enclave_system_id = sys_id.clone();
        f.enclave_planet_id = pl_id;
        f.purged = false;
        f.invasion_phase = WildInvasionPhase::Probing;
        f.crusade_target_polity = None;
        f.crusade_enemies.clear();
        f.ecological_stock = eff_init_stock;
        f.enclave_garrison = init_garrison;
        f.momentum_bp = 4_500;
        f.last_action_month = now_month;
        f.resurgence_due_month = None;
        f.resurgence_count = f.resurgence_count.saturating_add(1);
        if kind == WildFactionKind::StarweaveCourt {
            f.starweave_total_ark_pool = f.starweave_total_ark_pool.saturating_add(init_stock);
            f.starweave_souls_committed = sw_committed;
        }
    }
    world.governance.wild_factions.total_resurgences = world
        .governance
        .wild_factions
        .total_resurgences
        .saturating_add(1);

    spawn_wild_fleet(world, kind, &sys_id, corv, cruis)?;
    reconcile_starweave_souls(world);

    let sname = world
        .galaxy
        .systems
        .get(&sys_id)
        .map(|s| s.name.clone())
        .unwrap_or(sys_id);
    let extra = if kind == WildFactionKind::StarweaveCourt {
        "（远航姊妹方舟抵境，携独立有限魂石池）"
    } else {
        ""
    };
    Ok(Some(format!(
        "【深空野生势力复归】「{}」远征余部在边疆 {sname} 重建据点并集结新锐战群（动态强度倍率 {}%）{extra}！",
        kind.name_zh(),
        world.governance.wild_factions.last_wild_power_scale_bp / 100
    )))
}

/// Pure-Rust AI monthly planner:
/// 1. Purges severe planetary Rift Corruption (`>= 3_200 bp`).
/// 2. Negotiates `"relic_tribute_truce"` when targeted by Silicant while busy with another war.
/// 3. Declares `"declare_crusade"` against occupying/raiding Wild Factions (or proactively after Y18
///    when prosperous with strong spare fleets), feeding AI `InvasionTask` to genuinely purge enclaves!
/// 4. Signs peaceful Star-Chart / Relic Forge Exchange contracts when prosperous.
pub fn plan_ai_wild_faction_commands(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if !world.governance.wild_factions.awakened || is_non_civilized_polity(polity_id) {
        return cmds;
    }
    let purge_trig_bp = world
        .data()
        .i64_at("/crises/wild_factions/ai_thresholds/purge_corruption_trigger_bp", 3_200)
        .max(100) as u32;
    let purge_min_cr = world
        .data()
        .i64_at("/crises/wild_factions/ai_thresholds/purge_min_treasury_cr", 600)
        .max(0);
    let bal = world.ledger.balance(&AccountId::Polity(polity_id.to_string()));
    if bal < Milli::from_int(purge_min_cr) {
        return cmds;
    }
    // 1. Purge severe planetary entropy corruption!
    for (pl_id, &corr) in &world.governance.wild_factions.planetary_corruption_bp {
        if corr >= purge_trig_bp
            && world
                .galaxy
                .planets
                .get(pl_id)
                .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id))
        {
            cmds.push((
                Seat::Lord {
                    polity_id: polity_id.to_string(),
                },
                SeatCommand::PurgeRiftCorruption {
                    planet_id: pl_id.clone(),
                },
            ));
            return cmds;
        }
    }

    let now_month = world.clock.month_index();
    let active_wars: Vec<PolityId> = world
        .polities
        .get(polity_id)
        .map(|p| {
            p.diplomacy
                .iter()
                .filter_map(|(oid, d)| matches!(d, DiplomaticState::War { .. }).then_some(oid.clone()))
                .collect()
        })
        .unwrap_or_default();

    // 2. Negotiate `relic_tribute_truce` when targeted by Silicant while busy with another war!
    if bal >= Milli::from_int(1_200) {
        if let Some(sil) = world
            .governance
            .wild_factions
            .factions
            .get(WILD_SILICANT_ID)
        {
            let sil_targeting_me = !sil.purged
                && !sil.crusade_enemies.contains(polity_id)
                && (sil.crusade_target_polity.as_deref() == Some(polity_id)
                    || active_wars.iter().any(|w| w == WILD_SILICANT_ID));
            let busy_with_other_war = active_wars.iter().any(|w| w != WILD_SILICANT_ID);
            if sil_targeting_me && busy_with_other_war {
                cmds.push((
                    Seat::Lord {
                        polity_id: polity_id.to_string(),
                    },
                    SeatCommand::InteractWildFaction {
                        faction_id: WILD_SILICANT_ID.to_string(),
                        action: "relic_tribute_truce".to_string(),
                        target_polity_id: None,
                    },
                ));
                return cmds;
            }
        }
    }

    // 3. Prosperous empires with strong fleets declare `declare_crusade` to purge hostile/occupying Wild Enclaves!
    let warship_count = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.hp_milli > 0
                && s.owner == OwnerId::Polity(polity_id.to_string())
                && matches!(
                    s.specs.hull_class,
                    HullClass::Corvette
                        | HullClass::Destroyer
                        | HullClass::Cruiser
                        | HullClass::Battleship
                )
        })
        .count();
    let already_crusading_wild = world
        .governance
        .wild_factions
        .factions
        .values()
        .any(|f| !f.purged && f.crusade_enemies.contains(polity_id));

    if !already_crusading_wild && bal >= Milli::from_int(1_600) && warship_count >= 10 {
        // 3a. Priority retaliation: wild faction occupies one of my planets or is actively invading/raiding me
        for (fid, f) in &world.governance.wild_factions.factions {
            if f.purged || f.crusade_enemies.contains(polity_id) {
                continue;
            }
            let occupies_my_planet = world.galaxy.planets.values().any(|pl| {
                pl.owner_polity.as_deref() == Some(polity_id)
                    && world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&pl.id)
                        .and_then(|pf| pf.surface_controller.as_deref())
                        == Some(fid.as_str())
            });
            let invading_or_raiding_me = f.crusade_target_polity.as_deref() == Some(polity_id)
                || active_wars.iter().any(|w| w == fid);
            if occupies_my_planet || invading_or_raiding_me {
                cmds.push((
                    Seat::Lord {
                        polity_id: polity_id.to_string(),
                    },
                    SeatCommand::InteractWildFaction {
                        faction_id: fid.clone(),
                        action: "declare_crusade".to_string(),
                        target_polity_id: None,
                    },
                ));
                return cmds;
            }
        }

        // 3b. Proactive enclave purge after Y18 when strong & spare military is available (and Swarm not active)
        let swarm_brood_active = world.governance.void_swarm.enabled
            && world.governance.void_swarm.stage == VoidSwarmStage::BroodInvasion;
        if now_month >= 18 * 12
            && !swarm_brood_active
            && active_wars.is_empty()
            && bal >= Milli::from_int(2_000)
            && warship_count >= 14
        {
            for pref_fid in [
                WILD_INVERSEWAKE_ID,
                WILD_IRONFANG_ID,
                WILD_SILICANT_ID,
                WILD_STARWEAVE_ID,
            ] {
                if let Some(f) = world.governance.wild_factions.factions.get(pref_fid) {
                    if !f.purged
                        && !f.crusade_enemies.contains(polity_id)
                        && f.truce_until_month.get(polity_id).copied().unwrap_or(0) <= now_month
                    {
                        cmds.push((
                            Seat::Lord {
                                polity_id: polity_id.to_string(),
                            },
                            SeatCommand::InteractWildFaction {
                                faction_id: pref_fid.to_string(),
                                action: "declare_crusade".to_string(),
                                target_polity_id: None,
                            },
                        ));
                        return cmds;
                    }
                }
            }
        }
    }

    // 4. Prosperous empires interact peacefully with Silicant Relic Forge & Starweave Star-Charts!
    if bal >= Milli::from_int(3_200) && now_month % 36 == 6 {
        if let Some(sil) = world
            .governance
            .wild_factions
            .factions
            .get(WILD_SILICANT_ID)
        {
            let at_war_sil = active_wars.iter().any(|w| w == WILD_SILICANT_ID);
            if !sil.purged
                && !at_war_sil
                && sil.truce_until_month.get(polity_id).copied().unwrap_or(0) <= now_month
            {
                cmds.push((
                    Seat::Lord {
                        polity_id: polity_id.to_string(),
                    },
                    SeatCommand::InteractWildFaction {
                        faction_id: WILD_SILICANT_ID.to_string(),
                        action: "relic_forge_exchange".to_string(),
                        target_polity_id: None,
                    },
                ));
                return cmds;
            }
        }
    }
    if bal >= Milli::from_int(2_400) && now_month % 48 == 18 {
        if let Some(sw) = world
            .governance
            .wild_factions
            .factions
            .get(WILD_STARWEAVE_ID)
        {
            let at_war_sw = active_wars.iter().any(|w| w == WILD_STARWEAVE_ID);
            if !sw.purged
                && !at_war_sw
                && sw.truce_until_month.get(polity_id).copied().unwrap_or(0) <= now_month
            {
                cmds.push((
                    Seat::Lord {
                        polity_id: polity_id.to_string(),
                    },
                    SeatCommand::InteractWildFaction {
                        faction_id: WILD_STARWEAVE_ID.to_string(),
                        action: "trade_charts".to_string(),
                        target_polity_id: None,
                    },
                ));
            }
        }
    }
    cmds
}

// ============================= 6. Projected View (Zero JS Math) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewWildFactionCard {
    pub faction_id: String,
    pub name_zh: String,
    pub color_hex: String,
    pub archetype_summary_zh: String,
    pub enclave_system_id: String,
    pub enclave_system_name: String,
    pub enclave_planet_id: String,
    pub purged: bool,
    pub active_ships: u32,
    pub garrison_heads: i64,
    pub garrison_summary_zh: String,
    pub ecological_stock: i64,
    pub raids_launched: u32,
    pub contracts_fulfilled: u32,
    pub truce_until_month: Option<u32>,
    pub at_war_with_viewer: bool,
    pub primary_action: String,
    pub primary_action_label_zh: String,
    #[serde(default)]
    pub invasion_phase: String,
    #[serde(default)]
    pub invasion_phase_label_zh: String,
    #[serde(default)]
    pub crusades_launched: u32,
    #[serde(default)]
    pub held_planets_count: usize,
    #[serde(default)]
    pub crusade_target_name: String,
    #[serde(default)]
    pub starweave_souls_committed: i64,
    #[serde(default)]
    pub starweave_souls_lost: i64,
    #[serde(default)]
    pub resurgence_count: u32,
    #[serde(default)]
    pub resurgence_due_month: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorruptedPlanet {
    pub planet_id: String,
    pub planet_name: String,
    pub corruption_bp: u32,
    pub cooldown_days_left: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewWildFactionsSummary {
    pub enabled: bool,
    pub awakened: bool,
    pub wake_month: u32,
    pub factions: Vec<ViewWildFactionCard>,
    pub viewer_corrupted_planets: Vec<ViewCorruptedPlanet>,
    pub total_purges_performed: u32,
    #[serde(default)]
    pub rotation_queue: Vec<String>,
    #[serde(default)]
    pub wild_power_scale_bp: i64,
    #[serde(default)]
    pub total_resurgences: u32,
}

pub fn project_wild_factions_summary(
    world: &WorldV2,
    viewer_polity_id: &str,
) -> ViewWildFactionsSummary {
    let book = &world.governance.wild_factions;
    let now_day = world.clock.day;
    let factions = book
        .factions
        .iter()
        .map(|(fid, f)| {
            let active_ships = world
                .assets
                .ships
                .values()
                .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(fid.clone()))
                .count() as u32;
            let garrison_heads: i64 = f.enclave_garrison.values().sum();
            let data = world.data();
            let garrison_summary_zh = f
                .enclave_garrison
                .iter()
                .map(|(k, h)| {
                    let lbl = crate::v2::ground_warfare::lookup_ground_unit_def(data, k.as_str())
                        .map(|d| d.label_zh.as_str())
                        .unwrap_or(k.as_str());
                    format!("{lbl}×{h}")
                })
                .collect::<Vec<_>>()
                .join(" / ");
            let at_war = world
                .polities
                .get(viewer_polity_id)
                .and_then(|p| p.diplomacy.get(fid))
                .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
            let (p_act, p_lbl) = match f.kind {
                WildFactionKind::IronfangHolds => ("redirect_tribute", "缴纳 350 Cr 转向贡金（避祸引战）"),
                WildFactionKind::StarweaveCourt => ("trade_charts", "支付 450 Cr 购置织星暗标星图"),
                WildFactionKind::SilicantConcord => {
                    if at_war || f.crusade_target_polity.as_deref() == Some(viewer_polity_id) {
                        ("relic_tribute_truce", "支付 850 Cr 遗物贡约停战并换取前沿技术")
                    } else {
                        ("relic_forge_exchange", "支付 550 Cr 遗物铸炉技术交换")
                    }
                }
                WildFactionKind::InversewakeCovenant => ("declare_crusade", "发布裂隙异端清剿圣战令"),
            };
            let crusade_target_name = f
                .crusade_target_polity
                .as_ref()
                .and_then(|tid| world.polities.get(tid).map(|p| p.name.clone()))
                .unwrap_or_default();
            ViewWildFactionCard {
                faction_id: fid.clone(),
                name_zh: f.kind.name_zh().to_string(),
                color_hex: f.kind.color_hex().to_string(),
                archetype_summary_zh: f.kind.archetype_summary_zh().to_string(),
                enclave_system_id: f.enclave_system_id.clone(),
                enclave_system_name: world
                    .galaxy
                    .systems
                    .get(&f.enclave_system_id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| f.enclave_system_id.clone()),
                enclave_planet_id: f.enclave_planet_id.clone(),
                purged: f.purged,
                active_ships,
                garrison_heads,
                garrison_summary_zh,
                ecological_stock: f.ecological_stock,
                raids_launched: f.raids_launched,
                contracts_fulfilled: f.contracts_fulfilled,
                truce_until_month: f.truce_until_month.get(viewer_polity_id).copied(),
                at_war_with_viewer: at_war,
                primary_action: p_act.to_string(),
                primary_action_label_zh: p_lbl.to_string(),
                invasion_phase: f.invasion_phase.as_str().to_string(),
                invasion_phase_label_zh: f.invasion_phase.label_zh().to_string(),
                crusades_launched: f.crusades_launched,
                held_planets_count: count_wild_occupied_planets(world, fid),
                crusade_target_name,
                starweave_souls_committed: f.starweave_souls_committed,
                starweave_souls_lost: f.starweave_souls_lost,
                resurgence_count: f.resurgence_count,
                resurgence_due_month: f.resurgence_due_month,
            }
        })
        .collect();

    let viewer_corrupted_planets = book
        .planetary_corruption_bp
        .iter()
        .filter(|(pl_id, &bp)| {
            bp > 0
                && world
                    .galaxy
                    .planets
                    .get(*pl_id)
                    .is_some_and(|p| p.owner_polity.as_deref() == Some(viewer_polity_id))
        })
        .map(|(pl_id, &bp)| ViewCorruptedPlanet {
            planet_id: pl_id.clone(),
            planet_name: world
                .galaxy
                .planets
                .get(pl_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pl_id.clone()),
            corruption_bp: bp,
            cooldown_days_left: book
                .corruption_cooldown_until_day
                .get(pl_id)
                .copied()
                .unwrap_or(0)
                .saturating_sub(now_day),
        })
        .collect();

    ViewWildFactionsSummary {
        enabled: book.enabled,
        awakened: book.awakened,
        wake_month: world
            .data()
            .i64_at("/crises/wild_factions/wake_month", WILD_WAKE_MONTH as i64)
            .max(0) as u32,
        factions,
        viewer_corrupted_planets,
        total_purges_performed: book.total_purges_performed,
        rotation_queue: book.rotation_queue.clone(),
        wild_power_scale_bp: book.last_wild_power_scale_bp,
        total_resurgences: book.total_resurgences,
    }
}

// ============================= 7. Comprehensive Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::ground_warfare::PlanetGroundForces;
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, V2RulesConfig};

    fn make_wild_test_world(seed: &str, system_count: u16, empire_count: u8) -> WorldV2 {
        let mut w = new_world_v2(
            format!("wild_test_{seed}"),
            &GalaxySpec {
                map_seed: seed.into(),
                system_count,
                empire_count,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        spawn_wild_factions_now(&mut w).unwrap();
        w
    }

    fn give_extra_operational_colony(
        w: &mut WorldV2,
        polity_id: &str,
        planet_class_override: Option<&str>,
    ) -> PlanetId {
        let sys_id = w
            .galaxy
            .systems
            .values()
            .find(|s| s.owner_polity.is_none() && !s.planet_ids.is_empty())
            .map(|s| s.id.clone())
            .expect("spare unowned system");
        let pl_id = w.galaxy.systems[&sys_id].planet_ids[0].clone();
        if let Some(sys) = w.galaxy.systems.get_mut(&sys_id) {
            sys.owner_polity = Some(polity_id.to_string());
            sys.starbase_hp = sys.starbase_max_hp.max(100_000);
        }
        if let Some(pl) = w.galaxy.planets.get_mut(&pl_id) {
            pl.owner_polity = Some(polity_id.to_string());
            pl.stage = ColonizationStage::Operational;
            pl.population = 400;
            pl.happiness_bp = 4_000;
            pl.stability_bp = 4_200;
            if let Some(cls) = planet_class_override {
                pl.planet_class = cls.to_string();
            }
        }
        pl_id
    }

    #[test]
    fn four_wild_factions_spawn_interact_purge_corruption_and_preserve_sfc_and_cohorts() {
        let mut w = new_world_v2(
            "wild_factions_room".into(),
            &GalaxySpec {
                map_seed: "wild_seed_108".into(),
                system_count: 42,
                empire_count: 3,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        // Genesis invariant untouched: still strictly 3 polities before Year 3!
        assert_eq!(w.polities.len(), 3);

        // Awaken all 4 original wild factions
        let notes = spawn_wild_factions_now(&mut w).unwrap();
        assert_eq!(notes.len(), 4);
        assert_eq!(w.governance.wild_factions.factions.len(), 4);
        for kind in WildFactionKind::ALL {
            let pid = kind.polity_id();
            assert!(w.polities.contains_key(pid));
            assert!(w.polities[pid].pop_pools.is_empty());
            let f = &w.governance.wild_factions.factions[pid];
            assert_eq!(f.enclave_garrison.len(), 3, "each wild faction must field 3 signature units");
        }

        let pid = w.player_polity_id.clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let rid = w.room_id.clone();

        // 1. Silicant Relic Forge Exchange (550 Cr, 100% SFC conserved)
        let r_sil = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 1,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::InteractWildFaction {
                    faction_id: WILD_SILICANT_ID.into(),
                    action: "relic_forge_exchange".into(),
                    target_polity_id: None,
                },
            },
        );
        assert!(r_sil.ok, "{}", r_sil.message);

        // 2. Starweave Star-Charts purchase (450 Cr)
        let r_sw = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 2,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::InteractWildFaction {
                    faction_id: WILD_STARWEAVE_ID.into(),
                    action: "trade_charts".into(),
                    target_polity_id: None,
                },
            },
        );
        assert!(r_sw.ok, "{}", r_sw.message);

        // 3. Anti-exploit check: PurgeRiftCorruption on 0-corruption planet MUST reject!
        let r_bad_purge = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 3,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::PurgeRiftCorruption {
                    planet_id: cap_pid.clone(),
                },
            },
        );
        assert!(!r_bad_purge.ok, "zero-corruption stability farming must be rejected");

        // 4. Inject corruption & purge cleanly
        w.governance
            .wild_factions
            .planetary_corruption_bp
            .insert(cap_pid.clone(), 4_200);
        let r_purge = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid,
                server_seq: 4,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 4,
                target_day: None,
                cmd: SeatCommand::PurgeRiftCorruption {
                    planet_id: cap_pid.clone(),
                },
            },
        );
        assert!(r_purge.ok, "{}", r_purge.message);
        assert_eq!(
            w.governance.wild_factions.planetary_corruption_bp[&cap_pid],
            4_200,
            "PurgeRiftCorruption must run as a timed dispatch, not instant 0-day clear"
        );
        for _ in 0..90 {
            let _ = crate::v2::timed_ops::step_timed_ops_day(&mut w).unwrap();
            if w.governance.timed_ops.dispatches.is_empty() {
                break;
            }
        }
        assert_eq!(
            w.governance.wild_factions.planetary_corruption_bp[&cap_pid],
            400
        );

        // 5. Genuine permanent enclave destruction (zero infinite respawn!)
        on_enclave_surface_captured(&mut w, WILD_IRONFANG_ID, &pid).unwrap();
        assert!(w.governance.wild_factions.factions[WILD_IRONFANG_ID].purged);
        assert_eq!(
            w.governance.wild_factions.factions[WILD_IRONFANG_ID].invasion_phase,
            WildInvasionPhase::Purged
        );
        assert!(w.polities[WILD_IRONFANG_ID].defeated);

        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn wild_ship_garrison_and_boarding_wave_helpers_scale_and_respect_corridor_deployability() {
        for kind in WildFactionKind::ALL {
            let g_corv = wild_ship_garrison_units(kind, HullClass::Corvette);
            let g_dest = wild_ship_garrison_units(kind, HullClass::Destroyer);
            let g_cruis = wild_ship_garrison_units(kind, HullClass::Cruiser);
            let g_bb = wild_ship_garrison_units(kind, HullClass::Battleship);

            let s_corv: i64 = g_corv.values().sum();
            let s_dest: i64 = g_dest.values().sum();
            let s_cruis: i64 = g_cruis.values().sum();
            let s_bb: i64 = g_bb.values().sum();
            assert!(s_corv > 0 && s_corv < s_dest && s_dest < s_cruis && s_cruis < s_bb);

            for unit in g_bb.keys() {
                assert!(
                    unit.spec().corridor_deployable,
                    "ship garrison unit {unit:?} must be corridor_deployable"
                );
            }

            let w_corv = wild_boarding_wave_units(kind, HullClass::Corvette);
            let w_bb = wild_boarding_wave_units(kind, HullClass::Battleship);
            assert!(w_corv.values().sum::<i64>() > 0);
            assert!(w_bb.values().sum::<i64>() > w_corv.values().sum::<i64>());
            for unit in w_bb.keys() {
                assert!(
                    unit.spec().corridor_deployable,
                    "boarding wave unit {unit:?} must be corridor_deployable"
                );
            }
        }
        assert!(
            !wild_ship_garrison_units(WildFactionKind::SilicantConcord, HullClass::Cruiser)
                .contains_key(&GroundUnitKind::SilicantAnvilWalker)
        );
    }

    #[test]
    fn ironfang_spore_crusade_triggers_and_tribal_splinters_after_stagnation() {
        let mut w = make_wild_test_world("ironfang_arc", 42, 3);
        let pid = w.player_polity_id.clone();
        // Give player polity a 2nd colony so Y045 last-colony guard allows targeting
        let extra_pl = give_extra_operational_colony(&mut w, &pid, None);
        // Also give other empires a 2nd colony or truce them so player is eligible
        w.clock.day = (w.rules_cfg.wild_expedition_start_month as u64 + 2) * 30;

        {
            let iron = w
                .governance
                .wild_factions
                .factions
                .get_mut(WILD_IRONFANG_ID)
                .unwrap();
            iron.ecological_stock = 3_000;
            iron.momentum_bp = 5_400;
            iron.invasion_phase = WildInvasionPhase::Probing;
        }
        // Prevent Inversewake/Silicant/Starweave from consuming half-slots first
        for other in [WILD_INVERSEWAKE_ID, WILD_SILICANT_ID, WILD_STARWEAVE_ID] {
            w.governance
                .wild_factions
                .factions
                .get_mut(other)
                .unwrap()
                .invasion_phase = WildInvasionPhase::CoolingDown;
            w.governance
                .wild_factions
                .factions
                .get_mut(other)
                .unwrap()
                .last_action_month = w.clock.month_index();
        }

        let notes = settle_wild_factions_month(&mut w).unwrap();
        let iron = &w.governance.wild_factions.factions[WILD_IRONFANG_ID];
        assert_eq!(iron.invasion_phase, WildInvasionPhase::ActiveInvasion);
        assert_eq!(iron.crusades_launched, 1);
        assert!(iron.crusade_target_polity.is_some());
        assert!(notes.iter().any(|n| n.contains("铁牙孢子大远征")));

        // Mark extra_pl occupied by Ironfang and check count_wild_occupied_planets
        w.governance
            .ground_warfare
            .planet_forces
            .entry(extra_pl.clone())
            .or_insert_with(|| PlanetGroundForces {
                planet_id: extra_pl.clone(),
                ..Default::default()
            })
            .surface_controller = Some(WILD_IRONFANG_ID.to_string());
        assert_eq!(count_wild_occupied_planets(&w, WILD_IRONFANG_ID), 1);

        // Advance >= 6 months with no major win -> Tribal Splinter fires!
        let prev_mom = w.governance.wild_factions.factions[WILD_IRONFANG_ID].momentum_bp;
        w.clock.day += 7 * 30;
        let splinter_notes = settle_wild_factions_month(&mut w).unwrap();
        let iron_after = &w.governance.wild_factions.factions[WILD_IRONFANG_ID];
        assert_eq!(iron_after.invasion_phase, WildInvasionPhase::CoolingDown);
        assert!(iron_after.crusade_target_polity.is_none());
        assert!(iron_after.momentum_bp < prev_mom);
        assert!(splinter_notes.iter().any(|n| n.contains("铁牙部族裂解")));
    }

    #[test]
    fn inversewake_corruption_6500_spawns_domestic_uprising_and_respects_y45_last_colony_guard() {
        let mut w = make_wild_test_world("inversewake_arc", 42, 3);
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        w.clock.day = 40 * 30; // Year 3-4, well before Y45 (day 16_200)

        // Case 1: Empire has ONLY 1 operational colony before Y45 -> Y45 last-colony guard blocks uprising seizure!
        w.governance
            .wild_factions
            .planetary_corruption_bp
            .insert(cap_pl.clone(), 6_300);
        settle_wild_factions_month(&mut w).unwrap();
        assert!(
            !w.governance
                .ground_warfare
                .active_campaigns
                .contains_key(&cap_pl),
            "Y045 last-colony guard must block wild uprising on final colony!"
        );
        assert!(
            w.governance
                .wild_factions
                .corruption_cooldown_until_day
                .get(&cap_pl)
                .copied()
                .unwrap_or(0)
                >= w.clock.day + 360
        );

        // Case 2: Give empire a 2nd operational colony and push corruption >= 6,500 -> spawns real domestic uprising!
        let second_pl = give_extra_operational_colony(&mut w, &pid, None);
        w.governance
            .wild_factions
            .planetary_corruption_bp
            .insert(second_pl.clone(), 6_300);
        let notes = settle_wild_factions_month(&mut w).unwrap();
        assert!(
            w.governance
                .ground_warfare
                .active_campaigns
                .contains_key(&second_pl),
            "corruption >= 6,500 on spare colony must spawn real Inversewake domestic uprising campaign!"
        );
        assert_eq!(
            w.governance.wild_factions.planetary_corruption_bp[&second_pl],
            2_220
        );
        assert!(notes.iter().any(|n| n.contains("裂隙地表暴动")));
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn silicant_relic_crusade_and_relic_tribute_truce_preserve_sfc() {
        let mut w = make_wild_test_world("silicant_arc", 42, 3);
        let pid = w.player_polity_id.clone();
        let cid = w.host_corp_id_for_polity(&pid).unwrap();
        // Give player 2 volcanic/mineral worlds + advance past Y26 (and ensure spare colonies!)
        let _pl2 = give_extra_operational_colony(&mut w, &pid, Some("molten"));
        let _pl3 = give_extra_operational_colony(&mut w, &pid, Some("barren"));
        w.clock.day = (26 * 12 + 2) * 30;

        // Pause other 3 factions so Silicant claims crisis slot cleanly
        for other in [WILD_IRONFANG_ID, WILD_INVERSEWAKE_ID, WILD_STARWEAVE_ID] {
            let f = w.governance.wild_factions.factions.get_mut(other).unwrap();
            f.invasion_phase = WildInvasionPhase::CoolingDown;
            f.last_action_month = w.clock.month_index();
        }

        settle_wild_factions_month(&mut w).unwrap();
        let sil = &w.governance.wild_factions.factions[WILD_SILICANT_ID];
        assert_eq!(sil.invasion_phase, WildInvasionPhase::ActiveInvasion);
        assert_eq!(sil.crusade_target_polity.as_deref(), Some(pid.as_str()));
        assert!(military::polities_at_war(&w, WILD_SILICANT_ID, &pid));

        let stock_before = sil.ecological_stock;
        let mat_before = w.corps[&cid]
            .science
            .materials
            .values()
            .next()
            .map(|m| m.characterization_bp)
            .unwrap_or(0);
        let prog_before: Milli = w.contracts.patent_ecosystem.corp_rd_plans[&cid]
            .active_frontiers
            .first()
            .and_then(|fr| {
                w.contracts.patent_ecosystem.corp_rd_plans[&cid]
                    .frontiers
                    .get(fr)
                    .map(|fp| fp.progress)
            })
            .unwrap_or(Milli::ZERO);

        // Execute `relic_tribute_truce` (850 Cr Polity -> Households!)
        let rid = w.room_id.clone();
        let res = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid,
                server_seq: 1,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::InteractWildFaction {
                    faction_id: WILD_SILICANT_ID.into(),
                    action: "relic_tribute_truce".into(),
                    target_polity_id: None,
                },
            },
        );
        assert!(res.ok, "{}", res.message);
        assert!(!military::polities_at_war(&w, WILD_SILICANT_ID, &pid));
        let sil_after = &w.governance.wild_factions.factions[WILD_SILICANT_ID];
        assert_eq!(sil_after.ecological_stock, (stock_before + 350).min(10_000));
        assert!(sil_after.crusade_target_polity.is_none());
        assert_eq!(
            sil_after.truce_until_month.get(&pid).copied(),
            Some(w.clock.month_index() + 48)
        );
        if let Some(m) = w.corps[&cid].science.materials.values().next() {
            assert_eq!(m.characterization_bp, (mat_before + 300).min(9_950));
        }
        if let Some(fr) = w.contracts.patent_ecosystem.corp_rd_plans[&cid]
            .active_frontiers
            .first()
        {
            let prog_after = w.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[fr].progress;
            assert_eq!(prog_after, prog_before + Milli::from_int(140));
        }
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn starweave_prophecy_strike_conserves_18000_souls_and_withdraws_on_15pct_loss() {
        let mut w = make_wild_test_world("starweave_arc", 42, 3);
        let pid = w.player_polity_id.clone();

        // Check exact spawn soul conservation: free + committed + lost == 18_000!
        let check_souls = |world: &WorldV2| {
            let sw = &world.governance.wild_factions.factions[WILD_STARWEAVE_ID];
            assert_eq!(
                sw.ecological_stock + sw.starweave_souls_committed + sw.starweave_souls_lost,
                STARWEAVE_TOTAL_SOULS,
                "Starweave soul conservation violated: free={} committed={} lost={}",
                sw.ecological_stock,
                sw.starweave_souls_committed,
                sw.starweave_souls_lost
            );
        };
        check_souls(&w);

        // Give player enough systems to exceed 24% of 42 systems (>= 11 systems) + spare colonies
        for _ in 0..11 {
            let _ = give_extra_operational_colony(&mut w, &pid, None);
        }
        w.clock.day = (w.rules_cfg.wild_expedition_start_month as u64 + 6) * 30;
        for other in [WILD_IRONFANG_ID, WILD_INVERSEWAKE_ID, WILD_SILICANT_ID] {
            let f = w.governance.wild_factions.factions.get_mut(other).unwrap();
            f.invasion_phase = WildInvasionPhase::CoolingDown;
            f.last_action_month = w.clock.month_index();
        }

        // Trigger ProphecyStrike
        settle_wild_factions_month(&mut w).unwrap();
        check_souls(&w);
        assert_eq!(
            w.governance.wild_factions.factions[WILD_STARWEAVE_ID].invasion_phase,
            WildInvasionPhase::ActiveInvasion
        );
        assert_eq!(
            w.governance.wild_factions.factions[WILD_STARWEAVE_ID]
                .crusade_target_polity
                .as_deref(),
            Some(pid.as_str())
        );
        assert!(military::polities_at_war(&w, WILD_STARWEAVE_ID, &pid));

        // Destroy enough Starweave ships to suffer >= 15% of 18,000 (>= 2,700) souls lost!
        let sw_sids: Vec<ShipId> = w
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::Polity(WILD_STARWEAVE_ID.to_string()))
            .map(|s| s.id.clone())
            .collect();
        // Initial fleet has 4 corvettes (500 each) + 2 cruisers (1,100 each) = 4,200; kill 4 ships >= 2,700!
        for sid in sw_sids.iter().take(5) {
            crate::v2::force_transfer::finalize_ship_removal(&mut w, sid, "test_kill");
            w.assets.ships.remove(sid);
        }
        if let Some(wp) = w.polities.get_mut(WILD_STARWEAVE_ID) {
            for flt in wp.fleets.values_mut() {
                flt.ship_ids.retain(|id| w.assets.ships.contains_key(id));
            }
        }

        let notes = step_wild_factions_day(&mut w).unwrap();
        check_souls(&w);
        let sw_after = &w.governance.wild_factions.factions[WILD_STARWEAVE_ID];
        assert!(sw_after.starweave_souls_lost >= 2_700);
        assert_eq!(sw_after.invasion_phase, WildInvasionPhase::CoolingDown);
        assert!(sw_after.crusade_target_polity.is_none());
        assert!(!military::polities_at_war(&w, WILD_STARWEAVE_ID, &pid));
        assert!(notes.iter().any(|n| n.contains("织星预言撤离")));

        // Verify enclave garrison losses also conserve souls
        let loss_map = BTreeMap::from([(GroundUnitKind::StarweaveBlade, 300)]);
        deduct_enclave_garrison_losses(&mut w, WILD_STARWEAVE_ID, &loss_map);
        check_souls(&w);

        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn enclave_purge_finalizes_ship_removal_liberates_human_planets_with_zero_cohort_drift() {
        let mut w = make_wild_test_world("purge_b5_arc", 42, 3);
        let pid = w.player_polity_id.clone();
        let occ_pl = give_extra_operational_colony(&mut w, &pid, None);
        let occ_sys = w.galaxy.planets[&occ_pl].system_id.clone();

        // Mark a human colony occupied by Ironfang
        w.governance
            .ground_warfare
            .planet_forces
            .entry(occ_pl.clone())
            .or_insert_with(|| PlanetGroundForces {
                planet_id: occ_pl.clone(),
                ..Default::default()
            })
            .surface_controller = Some(WILD_IRONFANG_ID.to_string());
        if let Some(sys) = w.galaxy.systems.get_mut(&occ_sys) {
            sys.orbital_control_by = Some(WILD_IRONFANG_ID.to_string());
            sys.starbase_hp = 0;
        }
        let _ = occupation::derive_system_occupation(&mut w, &occ_sys);
        assert_eq!(count_wild_occupied_planets(&w, WILD_IRONFANG_ID), 1);

        // Verify ViewWildFactionCard telemetry before purge
        let view_before = project_wild_factions_summary(&w, &pid);
        let iron_card = view_before
            .factions
            .iter()
            .find(|c| c.faction_id == WILD_IRONFANG_ID)
            .unwrap();
        assert_eq!(iron_card.held_planets_count, 1);

        // Purge enclave -> must route ships through `finalize_ship_removal`, liberate human planet, 0 drift!
        on_enclave_surface_captured(&mut w, WILD_IRONFANG_ID, &pid).unwrap();
        assert!(w.governance.wild_factions.factions[WILD_IRONFANG_ID].purged);
        assert_eq!(
            w.governance.wild_factions.factions[WILD_IRONFANG_ID].invasion_phase,
            WildInvasionPhase::Purged
        );
        assert_eq!(count_wild_occupied_planets(&w, WILD_IRONFANG_ID), 0);
        assert!(w.governance.ground_warfare.planet_forces[&occ_pl]
            .surface_controller
            .is_none());
        assert!(w.galaxy.systems[&occ_sys].occupied_by.is_none());
        assert!(!w
            .assets
            .ships
            .values()
            .any(|s| s.owner == OwnerId::Polity(WILD_IRONFANG_ID.to_string())));

        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn crisis_director_half_slots_block_new_crusades_without_forcing_peace_on_swarm_wake() {
        let mut w = make_wild_test_world("crisis_m6_arc", 42, 3);
        let pid = w.player_polity_id.clone();
        let _extra = give_extra_operational_colony(&mut w, &pid, None);
        w.clock.day = (46 * 12) * 30;

        // Void Swarm active (2 half-slots) + Ironfang ActiveInvasion (2 half-slots) => 4/4 full!
        w.governance.void_swarm.enabled = true;
        w.governance.void_swarm.stage = VoidSwarmStage::BroodInvasion;
        set_mutual_wild_war(&mut w, WILD_IRONFANG_ID, &pid);
        {
            let iron = w
                .governance
                .wild_factions
                .factions
                .get_mut(WILD_IRONFANG_ID)
                .unwrap();
            iron.invasion_phase = WildInvasionPhase::ActiveInvasion;
            iron.crusade_target_polity = Some(pid.clone());
            iron.crusade_started_month = w.clock.month_index();
            iron.last_major_win_month = w.clock.month_index();
        }
        {
            let inv = w
                .governance
                .wild_factions
                .factions
                .get_mut(WILD_INVERSEWAKE_ID)
                .unwrap();
            inv.ecological_stock = 4_000;
            inv.invasion_phase = WildInvasionPhase::Probing;
        }

        assert!(!crisis_budget::can_open_wild_crisis_front(
            &w,
            WildFactionKind::InversewakeCovenant
        ));

        settle_wild_factions_month(&mut w).unwrap();

        // Ongoing Ironfang war MUST NOT be forcibly erased into Peace just because Swarm woke (Codex M6)!
        assert!(military::polities_at_war(&w, WILD_IRONFANG_ID, &pid));
        assert_eq!(
            w.governance.wild_factions.factions[WILD_IRONFANG_ID].invasion_phase,
            WildInvasionPhase::ActiveInvasion
        );
        // New Inversewake major crusade MUST be frozen while half-slots are full!
        assert_ne!(
            w.governance.wild_factions.factions[WILD_INVERSEWAKE_ID].invasion_phase,
            WildInvasionPhase::ActiveInvasion
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn p1_wild_director_rotates_factions_resurges_purged_and_conserves_starweave_sister_ark() {
        let mut w = make_wild_test_world("p1_wild_resurgence", 48, 4);
        let pid = w.player_polity_id.clone();
        let _extra = give_extra_operational_colony(&mut w, &pid, None);

        // Purge both Ironfang and Starweave
        on_enclave_surface_captured(&mut w, WILD_IRONFANG_ID, &pid).unwrap();
        on_enclave_surface_captured(&mut w, WILD_STARWEAVE_ID, &pid).unwrap();
        assert!(w.governance.wild_factions.factions[WILD_IRONFANG_ID].purged);
        assert!(w.governance.wild_factions.factions[WILD_STARWEAVE_ID].purged);

        let mut host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(
            sc_v2_data::types::CompiledV2Data::official_base(),
        )
        .unwrap();
        w.clock.day = 150 * 30;

        // 1. Slot 11b schedules deep-space resurgence in [300..480] months
        run_wild_director_month(&mut w, &mut host).unwrap();
        let due_iron = w.governance.wild_factions.factions[WILD_IRONFANG_ID]
            .resurgence_due_month
            .expect("Ironfang resurgence must be scheduled");
        let due_sw = w.governance.wild_factions.factions[WILD_STARWEAVE_ID]
            .resurgence_due_month
            .expect("Starweave resurgence must be scheduled");
        assert!((450..=630).contains(&due_iron));
        assert!((450..=630).contains(&due_sw));

        // 2. Advance past both due months -> both factions resurge cleanly from deep space!
        let target_m = due_iron.max(due_sw);
        w.clock.day = u64::from(target_m) * 30;
        let notes = run_wild_director_month(&mut w, &mut host).unwrap();
        assert!(!w.governance.wild_factions.factions[WILD_IRONFANG_ID].purged);
        assert!(!w.governance.wild_factions.factions[WILD_STARWEAVE_ID].purged);
        assert_eq!(w.governance.wild_factions.factions[WILD_IRONFANG_ID].resurgence_count, 1);
        assert_eq!(w.governance.wild_factions.factions[WILD_STARWEAVE_ID].resurgence_count, 1);
        assert!(w.governance.wild_factions.total_resurgences >= 2);
        assert!(notes.iter().any(|n| n.contains("深空野生势力复归")));

        // 3. Honest Sister-Ark conservation: free + committed + lost == starweave_total_ark_pool!
        let sw = &w.governance.wild_factions.factions[WILD_STARWEAVE_ID];
        assert_eq!(
            sw.ecological_stock + sw.starweave_souls_committed + sw.starweave_souls_lost,
            sw.starweave_total_ark_pool,
            "Starweave Sister-Ark soul pool must remain 100% conserved after resurgence"
        );
        assert!(sw.starweave_total_ark_pool >= STARWEAVE_TOTAL_SOULS * 2);

        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn wild_factions_json_and_lua_hot_reload_drives_ship_costs_specs_and_purge_fee() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_wild_test_world("wf_hot_reload_seed", 36, 2);
        let pid = w.player_polity_id.clone();
        let pl_id = w.polities[&pid].capital_planet_id.clone();
        w.governance
            .wild_factions
            .planetary_corruption_bp
            .insert(pl_id.clone(), 5_000);

        assert_eq!(wild_ship_build_costs(&w, WildFactionKind::IronfangHolds), (650, 1_300));

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-wf-override", custom.bundle_hash);
        custom
            .wild_factions
            .factions
            .get_mut(WILD_IRONFANG_ID)
            .unwrap()
            .corvette_cost = 910;
        *custom
            .merged_json_root
            .pointer_mut("/crises/wild_factions/factions/ironfang_holds/corvette_cost")
            .unwrap() = serde_json::json!(910);
        *custom
            .merged_json_root
            .pointer_mut("/crises/wild_factions/interactions/purge_corruption_fee_cr")
            .unwrap() = serde_json::json!(125);
        *custom
            .merged_json_root
            .pointer_mut("/crises/wild_factions/factions/ironfang_holds/corvette_template/armor")
            .unwrap() = serde_json::json!(55_000);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        assert_eq!(wild_ship_build_costs(&w, WildFactionKind::IronfangHolds), (910, 1_300));
        let mod_specs = build_wild_ship_specs_scaled_for_world(
            &w,
            WildFactionKind::IronfangHolds,
            HullClass::Corvette,
            10_000,
        );
        assert_eq!(mod_specs.armor_milli, 55_000);

        let before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        purge_rift_corruption(&mut w, &pid, &pl_id).unwrap();
        let after = w.ledger.balance(&AccountId::Polity(pid));
        assert_eq!(before.raw() - after.raw(), 125_000);
    }
}
