//! Multi-Branch Ground Warfare, Shipboard Boarding Combat Kernel, Biome/Environment Adaptability,
//! Non-Transitive Unit Counters & Augmented Super-Soldier Corps (`曜髓基因禁卫`).
//!
//! Hard Engineering Invariants (`06_final_design.md`):
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `Milli` / `bp`), ZERO `f32`/`f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`).
//! - 100% SFC Money Conservation (`0 mCr` External drift): all recruitment, upkeep, and gear costs
//!   transfer strictly between funded `Polity` / `Market` / `Households` accounts.
//! - 100% Natural-Person Conservation (`0 persons` drift):
//!   - Planet training & standing ground troops live in `PlanetPopPool::ground_training_persons`
//!     and `PlanetPopPool::ground_garrison_persons` (isolated from free `naval_reserve_persons`).
//!   - Every human unit slice tracks exact `(origin_planet, unit_kind, heads)` so casualties,
//!     `GenePaladin` washouts (`1,000 -> 100 elites + 900 returned to reserve`), embarkation,
//!     and boarding combat deduct from the EXACT origin planet with zero misattribution.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::force_transfer::OwnedGroundSlice;
use crate::v2::occupation::OrbitalStance;
use crate::v2::planet_surface::{ClimateZone, SurfaceTerrainKind};
use crate::v2::ship_cohorts::{
    apply_cohort_casualties_by_origin, embark_persons_to_ship, find_polity_for_origin_pool,
    ShipCohortRole,
};
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, FleetId, ItemKey, LocationId, OwnerId, PlanetId,
    PlanetNode, PolityId, Seat, SeatCommand, ShipId, SystemId, WorldV2, MILITARY_PERSON_QUANTUM,
    PERSONS_PER_POP,
};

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

#[inline]
fn fmt_milli_tenths(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let tenths = (abs + 50) / 100;
    format!("{sign}{}.{}", tenths / 10, tenths % 10)
}

#[inline]
fn walk_rel_json<'a>(
    mut cur: &'a serde_json::Value,
    rel_ptr: &str,
) -> Option<&'a serde_json::Value> {
    let rest = rel_ptr.strip_prefix('/').unwrap_or(rel_ptr);
    if rest.is_empty() {
        return Some(cur);
    }
    for seg in rest.split('/') {
        cur = match cur {
            serde_json::Value::Object(map) => map.get(seg)?,
            serde_json::Value::Array(arr) => {
                if seg.len() > 1 && seg.starts_with('0') {
                    return None;
                }
                arr.get(seg.parse::<usize>().ok()?)?
            }
            _ => return None,
        };
    }
    Some(cur)
}

#[inline]
fn gw_data_i64(data: &sc_v2_data::types::CompiledV2Data, rel_ptr: &str, default_val: i64) -> i64 {
    data.merged_json_root
        .get("combat")
        .and_then(|v| v.get("boarding_and_ground"))
        .and_then(|v| v.get("ground_warfare"))
        .and_then(|v| walk_rel_json(v, rel_ptr))
        .and_then(|v| v.as_i64())
        .unwrap_or(default_val)
}

#[inline]
fn gw_data_i64_segments(
    data: &sc_v2_data::types::CompiledV2Data,
    segments: &[&str],
    default_val: i64,
) -> i64 {
    let Some(mut cur) = data
        .merged_json_root
        .get("combat")
        .and_then(|v| v.get("boarding_and_ground"))
        .and_then(|v| v.get("ground_warfare"))
    else {
        return default_val;
    };
    for &seg in segments {
        let Some(next) = cur.get(seg) else {
            return default_val;
        };
        cur = next;
    }
    cur.as_i64().unwrap_or(default_val)
}

#[inline]
fn gw_bundle_i64(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    rel_ptr: &str,
    default_val: i64,
) -> i64 {
    if let Some(luts) = luts {
        if let Some(v) = luts
            .baked_rules
            .get("ground")
            .and_then(|v| v.get("rules"))
            .and_then(|v| walk_rel_json(v, rel_ptr))
            .and_then(|v| v.as_i64())
        {
            return v;
        }
    }
    gw_data_i64(data, rel_ptr, default_val)
}

#[derive(Debug, Clone, Copy)]
struct GroundWarfareDailyCfg {
    bombard_max_counted_ships: u32,
    selective_bombard_base: u32,
    selective_bombard_per_ship: u32,
    heavy_siege_bombard_base: u32,
    heavy_siege_bombard_per_ship: u32,
    cavern_bombard_mult_bp: u64,
    blockade_starvation_days: u32,
    blockade_starved_def_mult_bp: i128,
    uncontested_progress_power_div: i128,
    uncontested_progress_min_bp: i128,
    uncontested_progress_max_bp: i128,
    contested_progress_scale_bp: i128,
    contested_progress_min_bp: i128,
    contested_progress_max_bp: i128,
    campaign_timeout_days: u32,
    ai_invasion_lock_days: u64,
}

impl GroundWarfareDailyCfg {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let g = |rel: &str, def: i64| gw_bundle_i64(data, luts, rel, def);
        let unc_min = g("uncontested_progress_min_bp", 450);
        let con_min = g("contested_progress_min_bp", 80);
        Self {
            bombard_max_counted_ships: g("bombard_max_counted_ships", 20).max(1) as u32,
            selective_bombard_base: g("selective_bombard_base", 180).max(0) as u32,
            selective_bombard_per_ship: g("selective_bombard_per_ship", 18).max(0) as u32,
            heavy_siege_bombard_base: g("heavy_siege_bombard_base", 340).max(0) as u32,
            heavy_siege_bombard_per_ship: g("heavy_siege_bombard_per_ship", 32).max(0) as u32,
            cavern_bombard_mult_bp: g("cavern_bombard_mult_bp", 2_500).max(1) as u64,
            blockade_starvation_days: g("blockade_starvation_days", 180).max(1) as u32,
            blockade_starved_def_mult_bp: g("blockade_starved_def_mult_bp", 6_500) as i128,
            uncontested_progress_power_div: g("uncontested_progress_power_div", 25).max(1) as i128,
            uncontested_progress_min_bp: unc_min as i128,
            uncontested_progress_max_bp: g("uncontested_progress_max_bp", 3_500).max(unc_min)
                as i128,
            contested_progress_scale_bp: g("contested_progress_scale_bp", 1_800) as i128,
            contested_progress_min_bp: con_min as i128,
            contested_progress_max_bp: g("contested_progress_max_bp", 950).max(con_min) as i128,
            campaign_timeout_days: g("campaign_timeout_days", 180).max(1) as u32,
            ai_invasion_lock_days: g("ai_invasion_lock_days", 90).max(1) as u64,
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> Self {
        use crate::v2::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<GroundWarfareDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }
}

// ============================= 1. Complete 19-Unit Catalog =============================

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum GroundUnitKind {
    // --- 7 Human Empire Branches ---
    #[default]
    LineInfantry,
    VoidBreacher,
    MechanizedArmor,
    SiegeArtillery,
    SubterraneanSapper,
    ExoHazmatRanger,
    GenePaladin,
    // --- 3 Ironfang Holds (铁牙孢子战帮) Signature Units ---
    IronfangMob,
    IronfangSlagLobber,
    IronfangJuggernaut,
    // --- 3 Starweave Court (织星古舟遗裔) Signature Units ---
    StarweaveBlade,
    StarweaveVoidStrand,
    StarweaveCrystalGuard,
    // --- 3 Silicant Concord (硅枢铸炉修会) Signature Units ---
    SilicantCyberGuard,
    SilicantAnvilWalker,
    SilicantSearAdept,
    // --- 3 Inversewake Covenant (裂隙熵蚀战团) Signature Units ---
    InverseHushZealot,
    InverseRiftStalker,
    InverseBoneGuard,
    // --- 2 Void Bio-Swarm (深空噬星虫潮) Living Immune Organisms (corridor-only, non-human) ---
    SwarmPhagocyteSwarm,
    SwarmAntibodyStalker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundUnitSpec {
    pub kind: GroundUnitKind,
    pub label_zh: &'static str,
    pub faction_tag: &'static str,
    pub is_human_recruitable: bool,
    /// Attack power per 100 heads (pure integer points; `LineInfantry = 10`).
    pub attack_per_100: i64,
    /// Defensive resilience per 100 heads (`LineInfantry = 10`).
    pub defense_per_100: i64,
    /// Planetary occupation & pacification control per 100 heads (`LineInfantry = 10`).
    pub control_per_100: i64,
    /// Combat frontage width consumed per 100 heads (`LineInfantry = 1`, `Armor = 2`, `GenePaladin = 4`).
    pub frontage_per_100: i64,
    /// Training duration in days for a recruitment batch (`0` for wild faction spawns).
    pub train_days: u32,
    /// Recruitment credit cost per batch (`1,000` manpower draft) in `mCr` (`1_000 = 1.0 Cr`).
    pub recruit_cost_mcr: i64,
    /// Monthly credit upkeep per `100` active heads in `mCr`.
    pub monthly_upkeep_mcr_per_100: i64,
    /// Whether this unit wears sealed pressure/hazmat/power armor in vacuum & toxic zones.
    pub vacuum_sealed: bool,
    /// Immune to Inversewake entropy morale shock (`GenePaladin` & cybernetic/construct units).
    pub entropy_immune: bool,
    /// Inflicts `-25%` entropy morale dread against non-immune enemy units.
    pub inflicts_entropy_dread: bool,
    /// Can deploy inside tight shipboard corridors (`MechanizedArmor` / `SiegeArtillery` / `AnvilWalker` = false!).
    pub corridor_deployable: bool,
    /// Equipment material BOM per recruitment batch: `(alloys, armor_plate, superconductors, rare_gas)` in whole units.
    pub batch_bom: (i64, i64, i64, i64),
    pub role_summary_zh: &'static str,
}

impl GroundUnitKind {
    pub const HUMAN_BRANCHES: [Self; 7] = [
        Self::LineInfantry,
        Self::VoidBreacher,
        Self::MechanizedArmor,
        Self::SiegeArtillery,
        Self::SubterraneanSapper,
        Self::ExoHazmatRanger,
        Self::GenePaladin,
    ];

    pub const ALL: [Self; 21] = [
        Self::LineInfantry,
        Self::VoidBreacher,
        Self::MechanizedArmor,
        Self::SiegeArtillery,
        Self::SubterraneanSapper,
        Self::ExoHazmatRanger,
        Self::GenePaladin,
        Self::IronfangMob,
        Self::IronfangSlagLobber,
        Self::IronfangJuggernaut,
        Self::StarweaveBlade,
        Self::StarweaveVoidStrand,
        Self::StarweaveCrystalGuard,
        Self::SilicantCyberGuard,
        Self::SilicantAnvilWalker,
        Self::SilicantSearAdept,
        Self::InverseHushZealot,
        Self::InverseRiftStalker,
        Self::InverseBoneGuard,
        Self::SwarmPhagocyteSwarm,
        Self::SwarmAntibodyStalker,
    ];

    #[inline]
    pub fn bit_mask(self) -> u32 {
        1u32 << (self as u32)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LineInfantry => "line_infantry",
            Self::VoidBreacher => "void_breacher",
            Self::MechanizedArmor => "mechanized_armor",
            Self::SiegeArtillery => "siege_artillery",
            Self::SubterraneanSapper => "subterranean_sapper",
            Self::ExoHazmatRanger => "exo_hazmat_ranger",
            Self::GenePaladin => "gene_paladin",
            Self::IronfangMob => "ironfang_mob",
            Self::IronfangSlagLobber => "ironfang_slag_lobber",
            Self::IronfangJuggernaut => "ironfang_juggernaut",
            Self::StarweaveBlade => "starweave_blade",
            Self::StarweaveVoidStrand => "starweave_void_strand",
            Self::StarweaveCrystalGuard => "starweave_crystal_guard",
            Self::SilicantCyberGuard => "silicant_cyber_guard",
            Self::SilicantAnvilWalker => "silicant_anvil_walker",
            Self::SilicantSearAdept => "silicant_sear_adept",
            Self::InverseHushZealot => "inverse_hush_zealot",
            Self::InverseRiftStalker => "inverse_rift_stalker",
            Self::InverseBoneGuard => "inverse_bone_guard",
            Self::SwarmPhagocyteSwarm => "swarm_phagocyte_swarm",
            Self::SwarmAntibodyStalker => "swarm_antibody_stalker",
        }
    }

    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        let clean = s.trim().to_ascii_lowercase();
        for k in Self::ALL {
            if k.as_str() == clean {
                return Ok(k);
            }
        }
        Err(CoreError::InvalidAction(format!("未知陆战/跳帮兵种: {s}")))
    }

    /// Read unit specs directly from compiled Layer-1 JSON truth (`data/v2/units/ground_units.json`),
    /// eliminating all 400 lines of duplicate hardcoded Rust unit tables!
    pub fn spec(self) -> GroundUnitSpec {
        let base = sc_v2_data::types::CompiledV2Data::official_base_static();
        let def = base
            .ground_units
            .get(self.as_str())
            .expect("all 21 GroundUnitKind entries must exist in data/v2/units/ground_units.json");
        GroundUnitSpec {
            kind: self,
            label_zh: def.label_zh.as_str(),
            faction_tag: def.faction_tag.as_str(),
            is_human_recruitable: def.is_human_recruitable,
            attack_per_100: def.attack_per_100,
            defense_per_100: def.defense_per_100,
            control_per_100: def.control_per_100,
            frontage_per_100: def.frontage_per_100,
            train_days: def.train_days,
            recruit_cost_mcr: def.recruit_cost_mcr,
            monthly_upkeep_mcr_per_100: def.monthly_upkeep_mcr_per_100,
            vacuum_sealed: def.vacuum_sealed,
            entropy_immune: def.entropy_immune,
            inflicts_entropy_dread: def.inflicts_entropy_dread,
            corridor_deployable: def.corridor_deployable,
            batch_bom: (
                def.batch_bom.get("alloys").copied().unwrap_or(0),
                def.batch_bom.get("armor_plate").copied().unwrap_or(0),
                def.batch_bom.get("superconductors").copied().unwrap_or(0),
                def.batch_bom.get("rare_gas").copied().unwrap_or(0),
            ),
            role_summary_zh: def.role_summary_zh.as_str(),
        }
    }

    /// Read potentially modded unit stats from a live room's `CompiledV2Data`.
    pub fn def_from_data<'a>(
        self,
        data: &'a sc_v2_data::types::CompiledV2Data,
    ) -> &'a sc_v2_data::types::GroundUnitDef {
        data.ground_units
            .get(self.as_str())
            .expect("unit definition must exist")
    }
}

// ============================= 2. Six Theaters & Environment Matrix =============================

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum CombatTheater {
    ShipCorridorZeroG,
    #[default]
    UrbanMetropolis,
    OpenPlainsArid,
    ExtremeCold,
    ExtremeHeatVolcanic,
    SubterraneanCavern,
}

impl CombatTheater {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ShipCorridorZeroG => "ship_corridor_zero_g",
            Self::UrbanMetropolis => "urban_metropolis",
            Self::OpenPlainsArid => "open_plains_arid",
            Self::ExtremeCold => "extreme_cold",
            Self::ExtremeHeatVolcanic => "extreme_heat_volcanic",
            Self::SubterraneanCavern => "subterranean_cavern",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ShipCorridorZeroG => "舰内狭廊 / 零重力接舷",
            Self::UrbanMetropolis => "温带都市 / 蜂巢巷战",
            Self::OpenPlainsArid => "开阔平原 / 沙海装甲战",
            Self::ExtremeCold => "极寒冰原 / 冻土战区",
            Self::ExtremeHeatVolcanic => "酷热熔岩 / 火山裂谷",
            Self::SubterraneanCavern => "地下溶洞 / 坑道要塞",
        }
    }

    pub fn default_frontage_limit_for_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> i64 {
        let fallback = match self {
            Self::ShipCorridorZeroG => 6,
            Self::UrbanMetropolis => 30,
            Self::OpenPlainsArid => 40,
            Self::ExtremeCold => 26,
            Self::ExtremeHeatVolcanic => 24,
            Self::SubterraneanCavern => 18,
        };
        gw_data_i64_segments(data, &["theater_default_frontage", self.as_str()], fallback)
    }

    pub fn default_frontage_limit(self) -> i64 {
        self.default_frontage_limit_for_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

/// Deterministically resolve `(CombatTheater, vacuum_toxic)` from a planet's real `planet_class` & `PlanetSurfaceProfile`
/// using thresholds from `data/v2/combat/boarding_and_ground.json`.
pub fn resolve_planet_theater_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    planet: &PlanetNode,
) -> (CombatTheater, bool) {
    let volcanic_min =
        gw_data_i64(data, "planet_theater_thresholds/volcanic_rift_min_regions", 3).max(1) as usize;
    let urban_min_pop =
        gw_data_i64(data, "planet_theater_thresholds/urban_arcology_min_pop", 1_500);
    let glacial_min =
        gw_data_i64(data, "planet_theater_thresholds/glacial_min_regions", 6).max(1) as usize;

    let cls = planet.planet_class.trim().to_ascii_lowercase();
    let vacuum_toxic = matches!(cls.as_str(), "barren" | "asteroid" | "gas_giant")
        || planet.surface.as_ref().is_some_and(|s| {
            matches!(
                s.climate,
                ClimateZone::ToxicHaze | ClimateZone::BarrenVacuum | ClimateZone::GasStorm
            )
        });

    let theater = match cls.as_str() {
        "tundra" | "frozen" => CombatTheater::ExtremeCold,
        "molten" => CombatTheater::ExtremeHeatVolcanic,
        "alpine" | "asteroid" | "barren" => CombatTheater::SubterraneanCavern,
        "arid" | "savanna" => {
            let volcanic_dom = planet.surface.as_ref().is_some_and(|s| {
                s.regions
                    .iter()
                    .filter(|r| r.terrain == SurfaceTerrainKind::VolcanicRift)
                    .count()
                    >= volcanic_min
            });
            if volcanic_dom {
                CombatTheater::ExtremeHeatVolcanic
            } else {
                CombatTheater::OpenPlainsArid
            }
        }
        _ => {
            if planet.population >= urban_min_pop {
                CombatTheater::UrbanMetropolis
            } else if planet.surface.as_ref().is_some_and(|s| {
                s.regions
                    .iter()
                    .filter(|r| {
                        matches!(
                            r.terrain,
                            SurfaceTerrainKind::GlacialIce | SurfaceTerrainKind::FrozenTundra
                        )
                    })
                    .count()
                    >= glacial_min
            }) {
                CombatTheater::ExtremeCold
            } else {
                CombatTheater::UrbanMetropolis
            }
        }
    };
    (theater, vacuum_toxic)
}

/// Deterministically resolve `(CombatTheater, vacuum_toxic)` from a planet's real `planet_class` & `PlanetSurfaceProfile`.
pub fn resolve_planet_theater(planet: &PlanetNode) -> (CombatTheater, bool) {
    resolve_planet_theater_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        planet,
    )
}

/// Clone the `Arc<CompiledV2Data>` handle from `world` (zero allocation, avoids `&world` / `&mut world` split-borrow friction).
#[inline]
pub fn world_data_arc(world: &WorldV2) -> std::sync::Arc<sc_v2_data::types::CompiledV2Data> {
    world
        .runtime_data
        .clone()
        .expect("WorldV2.runtime_data is unbound — construct via new_world_v2 or into_bound_world!")
}

/// Look up any built-in or Mod-added ground/boarding unit definition by canonical string ID.
#[inline]
pub fn lookup_ground_unit_def<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    unit_id: &str,
) -> Option<&'a sc_v2_data::types::GroundUnitDef> {
    data.ground_units.get(unit_id)
}

/// Resolve any canonical unit string ID directly against `data.ground_units` FIRST,
/// mapping built-in 21 branches to `(kind, None, def)` and Mod-added 22nd..128th branches
/// to `(GroundUnitKind::LineInfantry, Some(canonical_id), def)`.
pub fn resolve_ground_unit_id<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    unit_id_str: &str,
) -> Result<(GroundUnitKind, Option<String>, &'a sc_v2_data::types::GroundUnitDef), CoreError> {
    let trimmed = unit_id_str.trim();
    let clean = trimmed.to_ascii_lowercase();
    let (canon, def) = if let Some(d) = data.ground_units.get(trimmed) {
        (trimmed.to_string(), d)
    } else if let Some(d) = data.ground_units.get(&clean) {
        (clean, d)
    } else {
        return Err(CoreError::InvalidAction(format!(
            "未知陆战/跳帮兵种: {unit_id_str}"
        )));
    };
    match GroundUnitKind::parse_str(&canon) {
        Ok(kind) => Ok((kind, None, def)),
        Err(_) => Ok((GroundUnitKind::LineInfantry, Some(canon), def)),
    }
}

/// Record a canonical unit ID into a stack-allocated 128-unit `UnitBitSet([u64; 2])`.
#[inline]
pub fn record_active_unit_bits(
    bits: &mut sc_v2_data::types::UnitBitSet,
    data: &sc_v2_data::types::CompiledV2Data,
    unit_id: &str,
) {
    if let Some(idx) = data.ground_unit_dense_index(unit_id) {
        bits.insert(idx);
    }
}

/// Bitwise union `dst |= src` over stack-allocated 128-unit `UnitBitSet([u64; 2])`.
#[inline]
pub fn merge_unit_bitsets(
    dst: &mut sc_v2_data::types::UnitBitSet,
    src: sc_v2_data::types::UnitBitSet,
) {
    dst.0[0] |= src.0[0];
    dst.0[1] |= src.0[1];
}

/// Pure-integer environment adaptability multiplier (`10_000 = 1.00x`, `0` = undeployable)
/// read directly from `data.ground_units` (`data/v2/units/ground_units.json` + mods).
pub fn unit_theater_adaptability_bp(
    data: &sc_v2_data::types::CompiledV2Data,
    unit_id: &str,
    theater: CombatTheater,
) -> i128 {
    lookup_ground_unit_def(data, unit_id)
        .map(|def| def.adaptability_bp(theater.as_str()))
        .unwrap_or(10_000)
}

/// Legacy enum wrapper reading directly from official Layer-1 JSON truth (`data/v2/units/ground_units.json`).
pub fn theater_adaptability_bp(unit: GroundUnitKind, theater: CombatTheater) -> i128 {
    unit_theater_adaptability_bp(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        unit.as_str(),
        theater,
    )
}

/// Independent vacuum/toxic survival gate (`vacuum_sealed_mult_bp` for sealed units; `vacuum_unsealed_mult_bp` for unsealed!)
/// read directly from `data.ground_units` + `boarding_and_ground.json`.
pub fn unit_vacuum_survival_bp(
    data: &sc_v2_data::types::CompiledV2Data,
    unit_id: &str,
    vacuum_toxic: bool,
) -> i128 {
    if !vacuum_toxic {
        return 10_000;
    }
    if lookup_ground_unit_def(data, unit_id).is_some_and(|d| d.vacuum_sealed) {
        gw_data_i64(data, "vacuum_sealed_mult_bp", 11_000) as i128
    } else {
        gw_data_i64(data, "vacuum_unsealed_mult_bp", 3_500) as i128
    }
}

/// Legacy enum wrapper for vacuum/toxic survival gate.
pub fn vacuum_survival_bp(unit: GroundUnitKind, vacuum_toxic: bool) -> i128 {
    unit_vacuum_survival_bp(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        unit.as_str(),
        vacuum_toxic,
    )
}

/// Non-transitive Rock-Paper-Scissors unit counter multiplier (`10_000 = 1.00x`)
/// read directly from `data.ground_units` (`counter_rules` in `data/v2/units/ground_units.json` + mods).
pub fn unit_counter_mult_bp(
    data: &sc_v2_data::types::CompiledV2Data,
    att_id: &str,
    def_id: &str,
    theater: CombatTheater,
) -> i128 {
    lookup_ground_unit_def(data, att_id)
        .map(|def| def.counter_mult_bp(def_id, theater.as_str()))
        .unwrap_or(10_000)
}

/// Legacy enum wrapper reading directly from official Layer-1 JSON truth (`data/v2/units/ground_units.json`).
pub fn counter_mult_bp(att: GroundUnitKind, def: GroundUnitKind, theater: CombatTheater) -> i128 {
    unit_counter_mult_bp(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        att.as_str(),
        def.as_str(),
        theater,
    )
}

// ============================= 3. Doctrine, Slices & Persistent Book =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroundTrainingRigor {
    #[default]
    Standard,
    Hardened,
    Crucible,
}

impl GroundTrainingRigor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Hardened => "hardened",
            Self::Crucible => "crucible",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" => Ok(Self::Standard),
            "hardened" => Ok(Self::Hardened),
            "crucible" => Ok(Self::Crucible),
            _ => Err(CoreError::InvalidAction(format!("未知训练强度: {s}"))),
        }
    }
    pub fn combat_mult_bp_for_data(self, data: &sc_v2_data::types::CompiledV2Data) -> i128 {
        let fallback = match self {
            Self::Standard => 10_000,
            Self::Hardened => 11_500,
            Self::Crucible => 13_000,
        };
        gw_data_i64_segments(
            data,
            &["training_rigor", self.as_str(), "combat_mult_bp"],
            fallback,
        ) as i128
    }
    pub fn time_and_cost_mult_bp_for_data(self, data: &sc_v2_data::types::CompiledV2Data) -> i128 {
        let fallback = match self {
            Self::Standard => 10_000,
            Self::Hardened => 13_500,
            Self::Crucible => 17_500,
        };
        gw_data_i64_segments(
            data,
            &["training_rigor", self.as_str(), "time_and_cost_mult_bp"],
            fallback,
        ) as i128
    }
    pub fn combat_mult_bp(self) -> i128 {
        self.combat_mult_bp_for_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
    pub fn time_and_cost_mult_bp(self) -> i128 {
        self.time_and_cost_mult_bp_for_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroundEnvKitFocus {
    #[default]
    Balanced,
    ZeroGBoarding,
    CryoThermal,
    SubterraneanSiege,
}

impl GroundEnvKitFocus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::ZeroGBoarding => "zero_g_boarding",
            Self::CryoThermal => "cryo_thermal",
            Self::SubterraneanSiege => "subterranean_siege",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "balanced" => Ok(Self::Balanced),
            "zero_g_boarding" => Ok(Self::ZeroGBoarding),
            "cryo_thermal" => Ok(Self::CryoThermal),
            "subterranean_siege" => Ok(Self::SubterraneanSiege),
            _ => Err(CoreError::InvalidAction(format!("未知环境装备倾向: {s}"))),
        }
    }
    pub fn theater_bonus_bp_for_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
        theater: CombatTheater,
    ) -> i128 {
        let is_match = match (self, theater) {
            (Self::Balanced, _) => true,
            (Self::ZeroGBoarding, CombatTheater::ShipCorridorZeroG) => true,
            (Self::CryoThermal, CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic) => true,
            (
                Self::SubterraneanSiege,
                CombatTheater::SubterraneanCavern | CombatTheater::UrbanMetropolis,
            ) => true,
            _ => false,
        };
        let (field, fallback) = if is_match {
            let fb = match self {
                Self::Balanced => 10_000,
                Self::ZeroGBoarding => 12_000,
                Self::CryoThermal => 12_200,
                Self::SubterraneanSiege => 11_800,
            };
            ("matching_mult_bp", fb)
        } else {
            ("off_focus_mult_bp", 9_400)
        };
        gw_data_i64_segments(data, &["env_kits", self.as_str(), field], fallback) as i128
    }
    pub fn theater_bonus_bp(self, theater: CombatTheater) -> i128 {
        self.theater_bonus_bp_for_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
            theater,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PaladinGeneLineage {
    #[default]
    BoardingVanguard,
    RelicSlayer,
    IronBastion,
}

impl PaladinGeneLineage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BoardingVanguard => "boarding_vanguard",
            Self::RelicSlayer => "relic_slayer",
            Self::IronBastion => "iron_bastion",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "boarding_vanguard" => Ok(Self::BoardingVanguard),
            "relic_slayer" => Ok(Self::RelicSlayer),
            "iron_bastion" => Ok(Self::IronBastion),
            _ => Err(CoreError::InvalidAction(format!("未知禁卫基因谱系: {s}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GroundDoctrineConfig {
    pub training_rigor: GroundTrainingRigor,
    pub env_kit: GroundEnvKitFocus,
    pub paladin_lineage: PaladinGeneLineage,
}

/// Exact origin-conserved unit headcount slice (ZERO cross-planet casualty misattribution!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundUnitSlice {
    pub origin_planet: PlanetId,
    pub unit_kind: GroundUnitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_unit_id: Option<String>,
    pub heads: i64,
}

impl GroundUnitSlice {
    #[inline]
    pub fn canonical_unit_id(&self) -> &str {
        self.custom_unit_id
            .as_deref()
            .unwrap_or_else(|| self.unit_kind.as_str())
    }

    #[inline]
    pub fn is_builtin(&self, kind: GroundUnitKind) -> bool {
        self.custom_unit_id.is_none() && self.unit_kind == kind
    }
}

fn normalize_slices(slices: &mut Vec<GroundUnitSlice>) {
    slices.retain(|s| s.heads > 0);
    for s in slices.iter_mut() {
        if let Some(ref cid) = s.custom_unit_id {
            if let Ok(k) = GroundUnitKind::parse_str(cid) {
                s.unit_kind = k;
                s.custom_unit_id = None;
            }
        }
    }
    slices.sort_by(|a, b| {
        a.origin_planet
            .cmp(&b.origin_planet)
            .then_with(|| a.unit_kind.cmp(&b.unit_kind))
            .then_with(|| a.custom_unit_id.cmp(&b.custom_unit_id))
    });
    let mut merged: Vec<GroundUnitSlice> = Vec::with_capacity(slices.len());
    for s in slices.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.origin_planet == s.origin_planet
                && last.unit_kind == s.unit_kind
                && last.custom_unit_id == s.custom_unit_id
            {
                last.heads = last.heads.saturating_add(s.heads);
                continue;
            }
        }
        merged.push(s);
    }
    *slices = merged;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundTrainingOrder {
    pub id: String,
    pub polity_id: PolityId,
    pub planet_id: PlanetId,
    pub unit_kind: GroundUnitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_unit_id: Option<String>,
    /// Manpower currently reserved in `PlanetPopPool::ground_training_persons`.
    pub reserved_persons: i64,
    /// Active soldiers produced upon graduation (for `GenePaladin`: `reserved_persons / 10`; remainder returns to `naval_reserve_persons`!).
    pub output_heads: i64,
    pub days_left: u32,
    pub total_days: u32,
    /// Doctrine snapshot frozen at order creation (prevents graduation-day switch exploit!).
    pub locked_doctrine: GroundDoctrineConfig,
}

impl GroundTrainingOrder {
    #[inline]
    pub fn canonical_unit_id(&self) -> &str {
        self.custom_unit_id
            .as_deref()
            .unwrap_or_else(|| self.unit_kind.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlanetGroundForces {
    pub planet_id: PlanetId,
    pub garrison_slices: Vec<GroundUnitSlice>,
    pub training_queue: Vec<GroundTrainingOrder>,
    /// Fortification level (`0..=5`, grows with planetary infrastructure & bunker focus).
    pub fort_level: u8,
    /// Current surface controller if occupied by a conquering ground army (`None` = owned by `planet.owner_polity`).
    #[serde(default)]
    pub surface_controller: Option<PolityId>,
    /// Non-human garrison held by a Wild Faction occupier on a conquered human colony (keeps human `garrison_slices` & `PlanetPopPool` at 0 drift!).
    #[serde(default)]
    pub wild_occupier_garrison: BTreeMap<GroundUnitKind, i64>,
    /// Whether `GenePaladin` squads on this polity had full monthly bio-stabilizer supply (`true` = 100%, `false` = degraded).
    #[serde(default = "default_true_flag")]
    pub paladin_stabilizer_supplied: bool,
}

fn default_true_flag() -> bool {
    true
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum AiInvasionTaskStage {
    #[default]
    Recruit,
    Embark,
    Transit,
    SuppressOrbit,
    Land,
    Release,
}

/// Persistent event-driven AI planetary invasion / liberation / enclave-purge task (`06_final_design.md §3.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiInvasionTask {
    pub task_id: String,
    pub target_planet_id: PlanetId,
    pub target_system_id: SystemId,
    pub defender_polity: PolityId,
    #[serde(default)]
    pub assigned_fleet_id: Option<FleetId>,
    #[serde(default)]
    pub stage: AiInvasionTaskStage,
    #[serde(default)]
    pub created_day: u64,
    #[serde(default)]
    pub stage_started_day: u64,
    #[serde(default)]
    pub failed_attempts: u8,
    #[serde(default)]
    pub is_wild_crusade: bool,
    #[serde(default)]
    pub is_liberation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetaryGroundCampaign {
    pub campaign_id: String,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub attacker_polity: PolityId,
    pub attacker_fleet_id: FleetId,
    pub defender_polity: PolityId,
    pub theater: CombatTheater,
    pub vacuum_toxic: bool,
    pub started_day: u64,
    pub days_elapsed: u32,
    /// Whether this invasion targets a Wild Faction non-human enclave (`true` -> defender units live in `wild_factions`).
    pub target_is_wild_enclave: bool,
    /// Attacker's cumulative conquest progress (`0..=10_000 bp`; `10_000` = surface captured!).
    pub occupation_progress_bp: u32,
    /// Cumulative casualties (for chronicle & UI).
    pub attacker_casualties: i64,
    pub defender_casualties: i64,
    /// Per-branch sub-head casualty remainders (`unit_kind_str -> remainder`) for anti-split determinism.
    #[serde(default)]
    pub att_dmg_rem: BTreeMap<String, i64>,
    #[serde(default)]
    pub def_dmg_rem: BTreeMap<String, i64>,
    #[serde(default)]
    pub recent_notes: Vec<String>,
    /// Detached real human or non-human attacker slices (closes Codex B2: 1 fleet can NEVER double-invade 2 planets!).
    #[serde(default)]
    pub attacker_slices: Vec<OwnedGroundSlice>,
    #[serde(default)]
    pub is_wild_attacker: bool,
    #[serde(default)]
    pub is_domestic_uprising: bool,
    #[serde(default)]
    pub is_liberation: bool,
    /// True for campaigns created with atomic detached `attacker_slices` (legacy saves deserialize as `false`).
    #[serde(default)]
    pub uses_detached_slices: bool,
    /// Open 128-unit stack-allocated bitset (`UnitBitSet([u64; 2])`) tracking every base & modded branch fighting in this campaign.
    #[serde(default)]
    pub active_unit_bits: sc_v2_data::types::UnitBitSet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GroundWarfareBook {
    pub doctrines: BTreeMap<PolityId, GroundDoctrineConfig>,
    pub planet_forces: BTreeMap<PlanetId, PlanetGroundForces>,
    /// Exact `(origin_planet, unit_kind, custom_unit_id)` slices embarked as `ShipCohortRole::Marine` on human ships.
    pub ship_ground_slices: BTreeMap<ShipId, Vec<GroundUnitSlice>>,
    /// Active planetary surface invasion campaigns keyed by `planet_id`.
    pub active_campaigns: BTreeMap<PlanetId, PlanetaryGroundCampaign>,
    /// Per-polity monthly `GenePaladin` stabilizer supply flag (`false` -> bio-augmentation throttled to 60%).
    #[serde(default)]
    pub paladin_supply_ok: BTreeMap<PolityId, bool>,
    #[serde(default)]
    pub completed_invasions_total: u32,
    /// Persistent AI `InvasionTask` state machine (up to 2 tasks per polity: war/liberation + wild enclave purge).
    #[serde(default)]
    pub ai_invasion_tasks: BTreeMap<PolityId, Vec<AiInvasionTask>>,
    // --- Non-gameable multi-seed telemetry counters ---
    #[serde(default)]
    pub human_landings_launched: u32,
    #[serde(default)]
    pub human_conquests_completed: u32,
    #[serde(default)]
    pub wild_landings_launched: u32,
    #[serde(default)]
    pub wild_conquests_completed: u32,
    #[serde(default)]
    pub liberations_completed: u32,
    #[serde(default)]
    pub enclave_purges_completed: u32,
    /// Legacy bitmask over built-in `GroundUnitKind` discriminant recording built-in branches that fought.
    #[serde(default)]
    pub branches_fought_mask: u32,
    /// Open 128-unit stack-allocated bitset (`UnitBitSet([u64; 2])`) tracking every base & modded branch
    /// that actively fought in planetary or shipboard combat (indexed via `data.ground_unit_dense_index`).
    #[serde(default)]
    pub active_unit_bits: sc_v2_data::types::UnitBitSet,
}

// ============================= 4. Unified Pure-Integer Finite-Frontage Combat Resolver =============================

#[derive(Debug, Clone)]
pub struct FrontCombatInput {
    pub theater: CombatTheater,
    pub vacuum_toxic: bool,
    pub frontage_limit: i64,
    pub defender_fort_level: u8,
    pub attacker_units: BTreeMap<GroundUnitKind, i64>,
    pub defender_units: BTreeMap<GroundUnitKind, i64>,
    pub attacker_doctrine: GroundDoctrineConfig,
    pub defender_doctrine: GroundDoctrineConfig,
    pub attacker_paladin_supplied: bool,
    pub defender_paladin_supplied: bool,
    pub attacker_extra_mult_bp: i128,
    pub defender_extra_mult_bp: i128,
}

#[derive(Debug, Clone, Default)]
pub struct FrontRoundOutcome {
    pub attacker_engaged_power: i128,
    pub defender_engaged_power: i128,
    pub attacker_control_power: i128,
    pub defender_control_power: i128,
    pub attacker_losses: BTreeMap<GroundUnitKind, i64>,
    pub defender_losses: BTreeMap<GroundUnitKind, i64>,
    pub attacker_engaged_heads: i64,
    pub defender_engaged_heads: i64,
}

/// Open canonical-unit-ID combat input supporting up to `UnitBitSet::MAX_UNITS = 128` base & modded units.
#[derive(Debug, Clone)]
pub struct OpenFrontCombatInput {
    pub theater: CombatTheater,
    pub vacuum_toxic: bool,
    pub frontage_limit: i64,
    pub defender_fort_level: u8,
    pub attacker_units: BTreeMap<String, i64>,
    pub defender_units: BTreeMap<String, i64>,
    pub attacker_doctrine: GroundDoctrineConfig,
    pub defender_doctrine: GroundDoctrineConfig,
    pub attacker_paladin_supplied: bool,
    pub defender_paladin_supplied: bool,
    pub attacker_extra_mult_bp: i128,
    pub defender_extra_mult_bp: i128,
}

/// Open canonical-unit-ID round outcome carrying stack-allocated `UnitBitSet([u64; 2])` of participating branches.
#[derive(Debug, Clone, Default)]
pub struct OpenFrontRoundOutcome {
    pub attacker_engaged_power: i128,
    pub defender_engaged_power: i128,
    pub attacker_control_power: i128,
    pub defender_control_power: i128,
    pub attacker_losses: BTreeMap<String, i64>,
    pub defender_losses: BTreeMap<String, i64>,
    pub attacker_engaged_heads: i64,
    pub defender_engaged_heads: i64,
    pub active_unit_bits: sc_v2_data::types::UnitBitSet,
}

/// Allocate finite combat frontage (`frontage_limit * 100` integer units) deterministically across available
/// canonical unit IDs in `data.ground_units`, prioritizing units with highest theater adaptability first!
fn allocate_frontage_open(
    data: &sc_v2_data::types::CompiledV2Data,
    units: &BTreeMap<String, i64>,
    theater: CombatTheater,
    vacuum_toxic: bool,
    frontage_limit: i64,
) -> BTreeMap<String, i64> {
    let mut budget = frontage_limit.max(1) * 100;
    let mut ranked: Vec<(i128, String, i64, i64)> = units
        .iter()
        .filter(|(_, &h)| h > 0)
        .filter_map(|(uid, &h)| {
            let def = lookup_ground_unit_def(data, uid)?;
            let adapt = def.adaptability_bp(theater.as_str());
            if adapt <= 0 {
                return None; // Undeployable in this theater (e.g., tanks in ship corridors!)
            }
            let vac = unit_vacuum_survival_bp(data, uid, vacuum_toxic);
            let score = round_div_i128(adapt * vac, 10_000);
            Some((score, uid.clone(), h, def.frontage_per_100.max(1)))
        })
        .collect();
    // Highest adaptability first, then deterministic canonical unit_id order
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut engaged: BTreeMap<String, i64> = BTreeMap::new();
    for (_, uid, heads, f_per_100) in ranked {
        if budget <= 0 {
            break;
        }
        let max_heads_fit = budget / f_per_100;
        let take = heads.min(max_heads_fit.max(if budget >= f_per_100 { 1 } else { 0 }));
        if take > 0 {
            engaged.insert(uid, take);
            budget = (budget - take * f_per_100).max(0);
        }
    }
    engaged
}

/// Optional Vanguard 5-Tier Physics, 4-Path / 5-Crisis Gradual Evolution & Deployed Apex/Warriors addon.
#[derive(Debug, Clone, Default)]
pub struct VanguardRoundAddon {
    pub att_evo: crate::v2::vanguard::ResolvedArmyEvolution,
    pub def_evo: crate::v2::vanguard::ResolvedArmyEvolution,
    pub att_vanguard: crate::v2::vanguard::DeployedVanguardForce,
    pub def_vanguard: crate::v2::vanguard::DeployedVanguardForce,
}

/// Resolve ONE simultaneous pure-integer combat round across finite frontage `W` using compiled Layer-1
/// `data.ground_units` + Lua-baked `BakedLutBank` (`fort_def_power_lut`, `fort_def_stat_lut`, `DailyLuaCalls == 0`).
pub fn resolve_front_round_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    input: &OpenFrontCombatInput,
    att_rem: &mut BTreeMap<String, i64>,
    def_rem: &mut BTreeMap<String, i64>,
) -> OpenFrontRoundOutcome {
    resolve_front_round_with_data_and_luts(data, None, input, att_rem, def_rem)
}

pub fn resolve_front_round_with_data_and_luts(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    input: &OpenFrontCombatInput,
    att_rem: &mut BTreeMap<String, i64>,
    def_rem: &mut BTreeMap<String, i64>,
) -> OpenFrontRoundOutcome {
    resolve_front_round_with_vanguard(
        data,
        luts,
        input,
        &VanguardRoundAddon::default(),
        att_rem,
        def_rem,
    )
}

pub fn resolve_front_round_with_vanguard(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    input: &OpenFrontCombatInput,
    vanguard: &VanguardRoundAddon,
    att_rem: &mut BTreeMap<String, i64>,
    def_rem: &mut BTreeMap<String, i64>,
) -> OpenFrontRoundOutcome {
    let vcfg = crate::v2::vanguard::VanguardDailyCfg::from_data_and_luts(data, luts);
    let att_eng = allocate_frontage_open(
        data,
        &input.attacker_units,
        input.theater,
        input.vacuum_toxic,
        input.frontage_limit,
    );
    let def_eng = allocate_frontage_open(
        data,
        &input.defender_units,
        input.theater,
        input.vacuum_toxic,
        input.frontage_limit,
    );

    let mut active_unit_bits = sc_v2_data::types::UnitBitSet::EMPTY;
    for (uid, &h) in &att_eng {
        if h > 0 {
            record_active_unit_bits(&mut active_unit_bits, data, uid);
        }
    }
    for (uid, &h) in &def_eng {
        if h > 0 {
            record_active_unit_bits(&mut active_unit_bits, data, uid);
        }
    }

    let att_has_dread = att_eng
        .keys()
        .any(|id| lookup_ground_unit_def(data, id).is_some_and(|d| d.inflicts_entropy_dread));
    let def_has_dread = def_eng
        .keys()
        .any(|id| lookup_ground_unit_def(data, id).is_some_and(|d| d.inflicts_entropy_dread));

    let fort_max_lv = gw_data_i64(data, "fort_max_level", 5).clamp(0, 10) as u8;
    let clamped_fort_lv = input.defender_fort_level.min(fort_max_lv) as usize;
    let raw_fort_power_bp: i128 = luts
        .and_then(|l| {
            l.baked_rules
                .get("ground")
                .and_then(|v| v.get("fort_def_power_lut"))
                .and_then(|v| v.get(clamped_fort_lv))
                .and_then(|v| v.as_i64())
        })
        .unwrap_or_else(|| {
            10_000 + (clamped_fort_lv as i64) * gw_data_i64(data, "fort_def_power_per_level_bp", 1_200)
        }) as i128;
    let raw_fort_stat_bp: i128 = luts
        .and_then(|l| {
            l.baked_rules
                .get("ground")
                .and_then(|v| v.get("fort_def_stat_lut"))
                .and_then(|v| v.get(clamped_fort_lv))
                .and_then(|v| v.as_i64())
        })
        .unwrap_or_else(|| {
            10_000 + (clamped_fort_lv as i64) * gw_data_i64(data, "fort_def_stat_per_level_bp", 1_000)
        }) as i128;

    let att_unit_breach = att_eng
        .keys()
        .filter_map(|id| lookup_ground_unit_def(data, id))
        .map(|d| d.fort_breach_bp)
        .max()
        .unwrap_or(0);
    let att_breach_bp = (att_unit_breach
        .max(vanguard.att_vanguard.peak_fort_breach_bp)
        + vanguard.att_evo.fort_breach_add_bp)
        .clamp(0, vcfg.fort_breach_max_reduction_bp) as i128;
    let def_fort_power_bp: i128 =
        10_000 + round_div_i128((raw_fort_power_bp - 10_000).max(0) * (10_000 - att_breach_bp), 10_000);
    let def_fort_stat_bp: i128 =
        10_000 + round_div_i128((raw_fort_stat_bp - 10_000).max(0) * (10_000 - att_breach_bp), 10_000);

    let att_peak_shock: i64 = att_eng
        .keys()
        .filter_map(|id| lookup_ground_unit_def(data, id))
        .map(|d| d.shock_pressure + vanguard.att_evo.shock_add)
        .max()
        .unwrap_or(0)
        .max(vanguard.att_vanguard.peak_shock);
    let def_peak_shock: i64 = def_eng
        .keys()
        .filter_map(|id| lookup_ground_unit_def(data, id))
        .map(|d| d.shock_pressure + vanguard.def_evo.shock_add)
        .max()
        .unwrap_or(0)
        .max(vanguard.def_vanguard.peak_shock);

    let paladin_unsupplied_bp = gw_data_i64(data, "paladin_unsupplied_mult_bp", 6_000) as i128;
    let pal_vanguard_bp =
        gw_data_i64(data, "paladin_lineages/boarding_vanguard_corridor_bp", 12_200) as i128;
    let pal_bastion_bp =
        gw_data_i64(data, "paladin_lineages/iron_bastion_defender_bp", 12_200) as i128;
    let pal_slayer_bp =
        gw_data_i64(data, "paladin_lineages/relic_slayer_non_human_bp", 12_000) as i128;
    let entropy_dread_bp = gw_data_i64(data, "entropy_dread_mult_bp", 7_500) as i128;
    let lethality_denom_mult =
        gw_data_i64(data, "combat_lethality_denom_mult", 18).max(1) as i128;

    let side_power = |eng: &BTreeMap<String, i64>,
                      enemy_eng: &BTreeMap<String, i64>,
                      doc: &GroundDoctrineConfig,
                      paladin_ok: bool,
                      enemy_dread: bool,
                      extra_bp: i128,
                      is_defender: bool,
                      own_evo: &crate::v2::vanguard::ResolvedArmyEvolution,
                      enemy_evo: &crate::v2::vanguard::ResolvedArmyEvolution,
                      own_van: &crate::v2::vanguard::DeployedVanguardForce,
                      enemy_peak_shock: i64|
     -> (i128, i128, BTreeMap<String, i128>) {
        let mut total_pow: i128 = 0;
        let mut total_ctrl: i128 = 0;
        let mut incoming_raw: BTreeMap<String, i128> = BTreeMap::new();

        let enemy_weight_sum: i128 = enemy_eng
            .iter()
            .map(|(ek, &eh)| {
                let ef = lookup_ground_unit_def(data, ek)
                    .map(|d| d.frontage_per_100.max(1))
                    .unwrap_or(1);
                (eh as i128) * (ef as i128)
            })
            .sum::<i128>()
            .max(1);

        let fort_mult_bp: i128 = if is_defender {
            def_fort_power_bp
        } else {
            10_000
        };
        let combined_arms_bp: i128 = if own_evo.combined_arms_bonus_bp > 0 && eng.len() >= 2 {
            10_000 + i128::from(own_evo.combined_arms_bonus_bp)
        } else {
            10_000
        };
        let aura_cohesion_bonus = own_van.aura_bp / 5 + own_evo.cohesion_add;

        for (uid, &heads) in eng {
            let Some(def) = lookup_ground_unit_def(data, uid) else {
                continue;
            };
            let adapt_bp = def.adaptability_bp(input.theater.as_str());
            let vac_bp = unit_vacuum_survival_bp(data, uid, input.vacuum_toxic);
            let rigor_bp = if def.is_human_recruitable {
                doc.training_rigor.combat_mult_bp_for_data(data)
            } else {
                10_000
            };
            let kit_bp = if def.is_human_recruitable {
                doc.env_kit.theater_bonus_bp_for_data(data, input.theater)
            } else {
                10_000
            };
            let paladin_bp: i128 = if uid.as_str() == "gene_paladin" {
                let supply_m = if paladin_ok { 10_000 } else { paladin_unsupplied_bp };
                let enemy_has_non_human = enemy_eng.keys().any(|ek| {
                    lookup_ground_unit_def(data, ek).is_some_and(|ed| !ed.is_human_recruitable)
                });
                let lin_m = match (doc.paladin_lineage, input.theater, is_defender) {
                    (PaladinGeneLineage::BoardingVanguard, CombatTheater::ShipCorridorZeroG, _) => {
                        pal_vanguard_bp
                    }
                    (PaladinGeneLineage::IronBastion, _, true) => pal_bastion_bp,
                    (PaladinGeneLineage::RelicSlayer, _, _) if enemy_has_non_human => pal_slayer_bp,
                    _ => 10_000,
                };
                round_div_i128(supply_m * lin_m, 10_000)
            } else {
                10_000
            };
            let dread_bp: i128 = if enemy_dread && !def.entropy_immune {
                entropy_dread_bp
            } else {
                10_000
            };
            let shock_bp = crate::v2::vanguard::compute_shock_morale_mult_bp(
                enemy_peak_shock,
                def.cohesion + aura_cohesion_bonus,
                def.entropy_immune,
                &vcfg,
            );

            let mut unit_pow: i128 = (heads as i128) * (def.attack_per_100 as i128);
            unit_pow = round_div_i128(unit_pow * adapt_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * vac_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * rigor_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * kit_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * paladin_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * dread_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * shock_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * combined_arms_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * fort_mult_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * extra_bp.clamp(2_000, 30_000), 10_000);

            total_pow = total_pow.saturating_add(unit_pow);
            total_ctrl = total_ctrl.saturating_add((heads as i128) * (def.control_per_100 as i128));

            let u_pen = def.penetration + own_evo.pen_add;
            for (ek, &eh) in enemy_eng {
                let edef = lookup_ground_unit_def(data, ek);
                let ef = edef.map(|d| d.frontage_per_100.max(1)).unwrap_or(1);
                let ek_armor = edef.map(|d| d.armor_tier).unwrap_or(120) + enemy_evo.armor_add;
                let share = (eh as i128) * (ef as i128);
                let allocated = round_div_i128(unit_pow * share, enemy_weight_sum);
                let ctr = def.counter_mult_bp(ek, input.theater.as_str());
                let pen_mult = crate::v2::vanguard::compute_armor_pen_mult_bp(
                    u_pen,
                    ek_armor,
                    own_evo.armor_bypass_bp,
                    &vcfg,
                );
                let eff = round_div_i128(round_div_i128(allocated * ctr, 10_000) * pen_mult, 10_000);
                *incoming_raw.entry(ek.clone()).or_insert(0) += eff;
            }
        }

        // Deployed National Apex Champion (max 1) + individually kitted Space Warriors (up to 10)
        if own_van.count > 0 && own_van.total_firepower > 0 {
            let van_pow = round_div_i128(
                own_van.total_firepower * extra_bp.clamp(5_000, 30_000),
                10_000,
            );
            total_pow = total_pow.saturating_add(van_pow);
            total_ctrl = total_ctrl.saturating_add((van_pow / 4).max(150));
            for (ek, &eh) in enemy_eng {
                let edef = lookup_ground_unit_def(data, ek);
                let ef = edef.map(|d| d.frontage_per_100.max(1)).unwrap_or(1);
                let ek_armor = edef.map(|d| d.armor_tier).unwrap_or(120) + enemy_evo.armor_add;
                let share = (eh as i128) * (ef as i128);
                let allocated = round_div_i128(van_pow * share, enemy_weight_sum);
                let pen_mult = crate::v2::vanguard::compute_armor_pen_mult_bp(
                    own_van.peak_penetration,
                    ek_armor,
                    own_evo.armor_bypass_bp,
                    &vcfg,
                );
                let eff = round_div_i128(allocated * pen_mult, 10_000);
                *incoming_raw.entry(ek.clone()).or_insert(0) += eff;
            }
        }
        (total_pow, total_ctrl, incoming_raw)
    };

    let (att_pow, att_ctrl, dmg_to_def) = side_power(
        &att_eng,
        &def_eng,
        &input.attacker_doctrine,
        input.attacker_paladin_supplied,
        def_has_dread,
        input.attacker_extra_mult_bp,
        false,
        &vanguard.att_evo,
        &vanguard.def_evo,
        &vanguard.att_vanguard,
        def_peak_shock,
    );
    let (def_pow, def_ctrl, dmg_to_att) = side_power(
        &def_eng,
        &att_eng,
        &input.defender_doctrine,
        input.defender_paladin_supplied,
        att_has_dread,
        input.defender_extra_mult_bp,
        true,
        &vanguard.def_evo,
        &vanguard.att_evo,
        &vanguard.def_vanguard,
        att_peak_shock,
    );

    let compute_losses = |eng: &BTreeMap<String, i64>,
                          dmg: &BTreeMap<String, i128>,
                          rem_map: &mut BTreeMap<String, i64>,
                          fort_bonus_bp: i128,
                          own_evo: &crate::v2::vanguard::ResolvedArmyEvolution|
     -> BTreeMap<String, i64> {
        let mut losses = BTreeMap::new();
        let mit_bp = (10_000 - (own_evo.casualty_mitigation_bp + own_evo.regen_recovery_bp).clamp(0, 6_500)) as i128;
        for (uid, &heads) in eng {
            let raw = dmg.get(uid).copied().unwrap_or(0);
            if raw <= 0 || heads <= 0 {
                continue;
            }
            let Some(def) = lookup_ground_unit_def(data, uid) else {
                continue;
            };
            let vac_def_bp = unit_vacuum_survival_bp(data, uid, input.vacuum_toxic).min(10_000);
            let def_after_vac = round_div_i128((def.defense_per_100 as i128) * vac_def_bp, 10_000);
            let def_stat = round_div_i128(def_after_vac * fort_bonus_bp, 10_000).max(3);
            let denom = def_stat * lethality_denom_mult;
            let prev_rem = rem_map
                .get(uid)
                .copied()
                .unwrap_or(0)
                .clamp(0, denom as i64 - 1) as i128;
            let eff_raw = round_div_i128(raw * mit_bp, 10_000);
            let total = eff_raw + prev_rem;
            let dead = (total / denom).clamp(0, heads as i128) as i64;
            let next_rem = (total % denom) as i64;
            rem_map.insert(uid.clone(), next_rem);
            if dead > 0 {
                losses.insert(uid.clone(), dead);
            }
        }
        losses
    };

    let defender_losses = compute_losses(&def_eng, &dmg_to_def, def_rem, def_fort_stat_bp, &vanguard.def_evo);
    let attacker_losses = compute_losses(&att_eng, &dmg_to_att, att_rem, 10_000, &vanguard.att_evo);

    OpenFrontRoundOutcome {
        attacker_engaged_power: att_pow,
        defender_engaged_power: def_pow,
        attacker_control_power: att_ctrl,
        defender_control_power: def_ctrl,
        attacker_losses,
        defender_losses,
        attacker_engaged_heads: att_eng.values().sum(),
        defender_engaged_heads: def_eng.values().sum(),
        active_unit_bits,
    }
}

/// Legacy enum-keyed combat resolver wrapper delegating directly to `resolve_front_round_with_data`.
pub fn resolve_front_round(
    input: &FrontCombatInput,
    att_rem: &mut BTreeMap<String, i64>,
    def_rem: &mut BTreeMap<String, i64>,
) -> FrontRoundOutcome {
    let open_in = OpenFrontCombatInput {
        theater: input.theater,
        vacuum_toxic: input.vacuum_toxic,
        frontage_limit: input.frontage_limit,
        defender_fort_level: input.defender_fort_level,
        attacker_units: input
            .attacker_units
            .iter()
            .map(|(k, &v)| (k.as_str().to_string(), v))
            .collect(),
        defender_units: input
            .defender_units
            .iter()
            .map(|(k, &v)| (k.as_str().to_string(), v))
            .collect(),
        attacker_doctrine: input.attacker_doctrine.clone(),
        defender_doctrine: input.defender_doctrine.clone(),
        attacker_paladin_supplied: input.attacker_paladin_supplied,
        defender_paladin_supplied: input.defender_paladin_supplied,
        attacker_extra_mult_bp: input.attacker_extra_mult_bp,
        defender_extra_mult_bp: input.defender_extra_mult_bp,
    };
    let out = resolve_front_round_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        &open_in,
        att_rem,
        def_rem,
    );
    FrontRoundOutcome {
        attacker_engaged_power: out.attacker_engaged_power,
        defender_engaged_power: out.defender_engaged_power,
        attacker_control_power: out.attacker_control_power,
        defender_control_power: out.defender_control_power,
        attacker_losses: out
            .attacker_losses
            .into_iter()
            .filter_map(|(k, v)| GroundUnitKind::parse_str(&k).ok().map(|uk| (uk, v)))
            .collect(),
        defender_losses: out
            .defender_losses
            .into_iter()
            .filter_map(|(k, v)| GroundUnitKind::parse_str(&k).ok().map(|uk| (uk, v)))
            .collect(),
        attacker_engaged_heads: out.attacker_engaged_heads,
        defender_engaged_heads: out.defender_engaged_heads,
    }
}

// ============================= 5. Shipboard Boarding Bridge (Zero Multi-Cell Duplication!) =============================

/// Ensure `ship_ground_slices[ship_id]` matches every `(origin_planet)` total of `ShipCohortRole::Marine`
/// aboard `ship_id` (seamless legacy save migration: untagged Marines become `VoidBreacher` on Capitals / `LineInfantry` on Small).
pub fn reconcile_ship_ground_slices(world: &mut WorldV2, ship_id: &str) {
    let mut marine_by_origin: BTreeMap<PlanetId, i64> = BTreeMap::new();
    if let Some(cohorts) = world.assets.ship_cohorts.get(ship_id) {
        for c in cohorts {
            if c.role == ShipCohortRole::Marine && c.persons > 0 {
                *marine_by_origin.entry(c.origin_planet.clone()).or_insert(0) += c.persons;
            }
        }
    }
    if marine_by_origin.is_empty() {
        world.governance.ground_warfare.ship_ground_slices.remove(ship_id);
        return;
    }

    let default_kind = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| {
            if s.specs.hull_class.is_capital() {
                GroundUnitKind::VoidBreacher
            } else {
                GroundUnitKind::LineInfantry
            }
        })
        .unwrap_or(GroundUnitKind::LineInfantry);

    let slices = world
        .governance
        .ground_warfare
        .ship_ground_slices
        .entry(ship_id.to_string())
        .or_default();
    normalize_slices(slices);

    // Reconcile per origin_planet independently so origin attribution NEVER drifts!
    let mut reconciled: Vec<GroundUnitSlice> = Vec::new();
    for (origin, target_heads) in marine_by_origin {
        let mut orig_slices: Vec<GroundUnitSlice> = slices
            .iter()
            .filter(|s| s.origin_planet == origin && s.heads > 0)
            .cloned()
            .collect();
        let cur_sum: i64 = orig_slices.iter().map(|s| s.heads).sum();
        if cur_sum < target_heads {
            orig_slices.push(GroundUnitSlice {
                origin_planet: origin.clone(),
                unit_kind: default_kind,
                custom_unit_id: None,
                heads: target_heads - cur_sum,
            });
        } else if cur_sum > target_heads {
            let mut excess = cur_sum - target_heads;
            for sl in orig_slices.iter_mut().rev() {
                if excess <= 0 {
                    break;
                }
                let cut = sl.heads.min(excess);
                sl.heads -= cut;
                excess -= cut;
            }
        }
        reconciled.extend(orig_slices.into_iter().filter(|s| s.heads > 0));
    }
    normalize_slices(&mut reconciled);
    *slices = reconciled;
}

/// Aggregate branch counts across a list of ships (for boarding & planetary invasion).
pub fn aggregate_fleet_ground_units(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
) -> BTreeMap<GroundUnitKind, i64> {
    let mut totals: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for sid in ship_ids {
        reconcile_ship_ground_slices(world, sid);
        if let Some(slices) = world.governance.ground_warfare.ship_ground_slices.get(sid) {
            for sl in slices {
                if sl.heads > 0 {
                    *totals.entry(sl.unit_kind).or_insert(0) += sl.heads;
                }
            }
        }
    }
    totals
}

/// Aggregate canonical string-ID branch counts across a list of ships (supports all 128 base & modded units).
pub fn aggregate_fleet_ground_units_by_id(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
) -> BTreeMap<String, i64> {
    let mut totals: BTreeMap<String, i64> = BTreeMap::new();
    for sid in ship_ids {
        reconcile_ship_ground_slices(world, sid);
        if let Some(slices) = world.governance.ground_warfare.ship_ground_slices.get(sid) {
            for sl in slices {
                if sl.heads > 0 {
                    *totals.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
                }
            }
        }
    }
    totals
}

/// Evaluate boarding combat modifier `(att_power_mult_bp, def_power_mult_bp)` for `boarding_combat.rs`,
/// strictly dividing fleet units across `contested_cell_count` (fixing Codex M1 firepower duplication!).
pub fn evaluate_boarding_unit_multipliers(
    world: &mut WorldV2,
    attacker_polity: &str,
    attacker_ships: &[ShipId],
    defender_polity: &str,
    target_ship_id: &str,
    any_depressurized: bool,
    contested_cell_count: usize,
    avg_cell_frontage: i64,
) -> (i128, i128) {
    let data = world_data_arc(world);
    let att_total = aggregate_fleet_ground_units_by_id(world, attacker_ships);
    let def_total = aggregate_fleet_ground_units_by_id(world, &[target_ship_id.to_string()]);
    if att_total.is_empty() && def_total.is_empty() {
        return (10_000, 10_000);
    }

    let cells = (contested_cell_count.max(1)) as i64;
    let div_map = |m: &BTreeMap<String, i64>| -> BTreeMap<String, i64> {
        m.iter()
            .filter_map(|(k, &v)| {
                let per_cell = (v / cells).max(if v > 0 { 1 } else { 0 });
                if per_cell > 0 {
                    Some((k.clone(), per_cell))
                } else {
                    None
                }
            })
            .collect()
    };

    let att_per_cell = div_map(&att_total);
    let def_per_cell = div_map(&def_total);
    let att_heads: i64 = att_per_cell.values().sum::<i64>().max(1);
    let def_heads: i64 = def_per_cell.values().sum::<i64>().max(1);

    let att_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(attacker_polity)
        .cloned()
        .unwrap_or_default();
    let def_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(defender_polity)
        .cloned()
        .unwrap_or_default();
    let att_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(attacker_polity)
        .copied()
        .unwrap_or(true);
    let def_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(defender_polity)
        .copied()
        .unwrap_or(true);

    let mut dummy_a = BTreeMap::new();
    let mut dummy_d = BTreeMap::new();
    let res = resolve_front_round_with_data_and_luts(
        &data,
        world.try_luts(),
        &OpenFrontCombatInput {
            theater: CombatTheater::ShipCorridorZeroG,
            vacuum_toxic: any_depressurized,
            frontage_limit: avg_cell_frontage.max(3),
            defender_fort_level: 0,
            attacker_units: att_per_cell,
            defender_units: def_per_cell,
            attacker_doctrine: att_doc,
            defender_doctrine: def_doc,
            attacker_paladin_supplied: att_pal_ok,
            defender_paladin_supplied: def_pal_ok,
            attacker_extra_mult_bp: 10_000,
            defender_extra_mult_bp: 10_000,
        },
        &mut dummy_a,
        &mut dummy_d,
    );

    let min_m = gw_data_i64(&data, "boarding_unit_mult_min_bp", 4_500) as i128;
    let max_m = gw_data_i64(&data, "boarding_unit_mult_max_bp", 32_000).max(min_m as i64) as i128;
    let att_mult = round_div_i128(res.attacker_engaged_power * 1_000, att_heads as i128).clamp(min_m, max_m);
    let def_mult = if def_total.is_empty() {
        10_000
    } else {
        round_div_i128(res.defender_engaged_power * 1_000, def_heads as i128).clamp(min_m, max_m)
    };
    (att_mult, def_mult)
}

// ============================= 6. Exact Origin-Conserved Casualty Helpers =============================

/// Deduct `dead` persons strictly from `PlanetPopPool::ground_garrison_persons` AND telescope `PlanetNode.population`!
/// Resolves each slice's exact `origin_planet` pool via `find_polity_for_origin_pool` so occupied/liberated
/// planets maintain `0 persons` drift across polity boundaries!
fn deduct_planet_garrison_casualties(
    world: &mut WorldV2,
    _polity_id: &str,
    planet_id: &str,
    losses_by_id: &BTreeMap<String, i64>,
) -> i64 {
    let mut total_dead: i64 = 0;
    let mut origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();

    if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(planet_id) {
        for (unit_id, &loss) in losses_by_id {
            let mut rem = loss;
            for sl in &mut pf.garrison_slices {
                if rem <= 0 {
                    break;
                }
                if sl.canonical_unit_id() == unit_id.as_str() && sl.heads > 0 {
                    let take = sl.heads.min(rem);
                    sl.heads -= take;
                    rem -= take;
                    total_dead += take;
                    *origin_dead.entry(sl.origin_planet.clone()).or_insert(0) += take;
                }
            }
        }
        normalize_slices(&mut pf.garrison_slices);
    }

    for (orig_pl, dead) in origin_dead {
        if dead <= 0 {
            continue;
        }
        crate::v2::force_transfer::deduct_origin_pool_casualties(world, &orig_pl, dead, true);
    }
    total_dead
}

/// Demobilize surviving human `GroundUnitSlice`s cleanly back to their exact `origin_planet`'s
/// `PlanetPopPool::naval_reserve_persons` (`ground_garrison_persons -> naval_reserve_persons`, `0` drift!).
fn demobilize_garrison_slices_to_origin_reserve(
    world: &mut WorldV2,
    slices: Vec<GroundUnitSlice>,
) {
    for sl in slices {
        if sl.heads <= 0 {
            continue;
        }
        if let Some(orig_pid) = find_polity_for_origin_pool(world, &sl.origin_planet) {
            if let Some(pool) = world
                .polities
                .get_mut(&orig_pid)
                .and_then(|p| p.pop_pools.get_mut(&sl.origin_planet))
            {
                let mv = pool.ground_garrison_persons.min(sl.heads);
                pool.ground_garrison_persons -= mv;
                pool.naval_reserve_persons += mv;
            }
        }
    }
}

/// Returns true if `planet_id` is an active (unpurged) Wild Faction enclave owned by `eff_def`.
#[inline]
fn is_active_wild_enclave_planet(world: &WorldV2, planet_id: &str, eff_def: &str) -> bool {
    crate::v2::wild_factions::is_wild_faction_polity(eff_def)
        && world
            .governance
            .wild_factions
            .factions
            .get(eff_def)
            .is_some_and(|f| !f.purged && f.enclave_planet_id == planet_id)
}

/// Returns true if any hostile combat warships are currently stationed in `system_id` blocking landing for `attacker_polity`.
fn has_hostile_warships_in_orbit(
    world: &WorldV2,
    attacker_polity: &str,
    defender_polity: &str,
    system_id: &str,
) -> bool {
    for (other_pid, other_pol) in &world.polities {
        if other_pid == attacker_polity {
            continue;
        }
        let hostile = other_pid == defender_polity
            || crate::v2::military::polities_at_war(world, attacker_polity, other_pid);
        if !hostile {
            continue;
        }
        for flt in other_pol.fleets.values() {
            if flt.system_id != system_id || flt.travel_days_left > 0 {
                continue;
            }
            let has_alive_warship = flt.ship_ids.iter().any(|sid| {
                world.assets.ships.get(sid).is_some_and(|s| {
                    s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                })
            });
            if has_alive_warship {
                return true;
            }
        }
    }
    false
}

#[inline]
fn ship_embarked_heads_fast(
    world: &WorldV2,
    sid: &str,
    has_ground_slices: bool,
    has_ship_cohorts: bool,
) -> i64 {
    let slice_sum: i64 = if has_ground_slices {
        world
            .governance
            .ground_warfare
            .ship_ground_slices
            .get(sid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0)
    } else {
        0
    };
    let marine_sum: i64 = if has_ship_cohorts {
        world
            .assets
            .ship_cohorts
            .get(sid)
            .map(|v| {
                v.iter()
                    .filter(|c| c.role == ShipCohortRole::Marine && c.persons > 0)
                    .map(|c| c.persons)
                    .sum()
            })
            .unwrap_or(0)
    } else {
        0
    };
    slice_sum.max(marine_sum)
}

#[inline]
fn ship_embarked_heads_readonly(world: &WorldV2, sid: &str) -> i64 {
    if world.assets.ships.get(sid).is_none_or(|s| s.hp_milli <= 0) {
        return 0;
    }
    let has_ground_slices = !world.governance.ground_warfare.ship_ground_slices.is_empty();
    let has_ship_cohorts = !world.assets.ship_cohorts.is_empty();
    if !has_ground_slices && !has_ship_cohorts {
        return 0;
    }
    ship_embarked_heads_fast(world, sid, has_ground_slices, has_ship_cohorts)
}

/// Read-only embarked ground troop headcount across a fleet's alive ships (counts reconciled `ship_ground_slices`
/// AND raw `ShipCohortRole::Marine` cohorts so newly built warships are detected immediately!).
fn fleet_embarked_heads_readonly(world: &WorldV2, ship_ids: &[ShipId]) -> i64 {
    let has_ground_slices = !world.governance.ground_warfare.ship_ground_slices.is_empty();
    let has_ship_cohorts = !world.assets.ship_cohorts.is_empty();
    if !has_ground_slices && !has_ship_cohorts {
        return 0;
    }
    let mut total = 0i64;
    for sid in ship_ids {
        if world.assets.ships.get(sid).is_none_or(|s| s.hp_milli <= 0) {
            continue;
        }
        total += ship_embarked_heads_fast(world, sid, has_ground_slices, has_ship_cohorts);
    }
    total
}

/// Deduct `losses_by_kind` from embarked `ship_ground_slices` AND the EXACT matching `(origin_planet, Marine)`
/// `ShipOriginCohort` rows (solving Codex B2 zero cross-origin casualty misattribution!).
pub fn deduct_fleet_embarked_casualties(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
    losses_by_kind: &BTreeMap<GroundUnitKind, i64>,
) -> i64 {
    let by_id: BTreeMap<String, i64> = losses_by_kind
        .iter()
        .map(|(k, &v)| (k.as_str().to_string(), v))
        .collect();
    deduct_fleet_embarked_casualties_by_id(world, ship_ids, &by_id)
}

/// Open canonical-ID version of `deduct_fleet_embarked_casualties` supporting all 128 base & modded units.
pub fn deduct_fleet_embarked_casualties_by_id(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
    losses_by_id: &BTreeMap<String, i64>,
) -> i64 {
    let mut total_dead: i64 = 0;
    for (unit_id, &loss_target) in losses_by_id {
        let mut rem = loss_target;
        for sid in ship_ids {
            if rem <= 0 {
                break;
            }
            reconcile_ship_ground_slices(world, sid);
            let mut per_origin_deduct: Vec<(PlanetId, i64)> = Vec::new();
            if let Some(slices) = world.governance.ground_warfare.ship_ground_slices.get_mut(sid) {
                for sl in slices.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    if sl.canonical_unit_id() == unit_id.as_str() && sl.heads > 0 {
                        let take = sl.heads.min(rem);
                        sl.heads -= take;
                        rem -= take;
                        total_dead += take;
                        per_origin_deduct.push((sl.origin_planet.clone(), take));
                    }
                }
                normalize_slices(slices);
            }
            // Deduct exact origin_planet Marine persons from ship_cohorts & PlanetPopPool!
            for (orig_pl, dead) in per_origin_deduct {
                if dead <= 0 {
                    continue;
                }
                let mut actual_removed = 0i64;
                if let Some(cohorts) = world.assets.ship_cohorts.get_mut(sid) {
                    let mut c_rem = dead;
                    for c in cohorts.iter_mut() {
                        if c_rem <= 0 {
                            break;
                        }
                        if c.origin_planet == orig_pl && c.role == ShipCohortRole::Marine && c.persons > 0 {
                            let take = c.persons.min(c_rem);
                            c.persons -= take;
                            c_rem -= take;
                            actual_removed += take;
                        }
                    }
                    cohorts.retain(|c| c.persons > 0);
                }
                if actual_removed <= 0 {
                    continue;
                }
                // Deduct exact `actual_removed` from assigned_ship_persons + telescope PlanetNode.population!
                if let Some(pid) = crate::v2::ship_cohorts::find_polity_for_origin_pool(world, &orig_pl) {
                    let mut delta_pop: i64 = 0;
                    if let Some(pol) = world.polities.get_mut(&pid) {
                        if let Some(pool) = pol.pop_pools.get_mut(&orig_pl) {
                            let prev_tot = pool.total_persons();
                            pool.assigned_ship_persons =
                                (pool.assigned_ship_persons - actual_removed).max(0);
                            let next_tot = pool.total_persons();
                            delta_pop = prev_tot.div_euclid(PERSONS_PER_POP)
                                - next_tot.div_euclid(PERSONS_PER_POP);
                        }
                    }
                    if delta_pop > 0 {
                        if let Some(pl) = world.galaxy.planets.get_mut(&orig_pl) {
                            pl.population = (pl.population - delta_pop).max(0);
                        }
                    }
                } else {
                    let _ = apply_cohort_casualties_by_origin(world, sid, actual_removed);
                }
            }
        }
    }
    total_dead
}

// ============================= 7. Authoritative Commands =============================

pub fn configure_ground_doctrine(
    world: &mut WorldV2,
    polity_id: &str,
    training_rigor: &str,
    env_kit: &str,
    paladin_lineage: &str,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let rigor = GroundTrainingRigor::parse_str(training_rigor)?;
    let kit = GroundEnvKitFocus::parse_str(env_kit)?;
    let lineage = PaladinGeneLineage::parse_str(paladin_lineage)?;
    world.governance.ground_warfare.doctrines.insert(
        polity_id.to_string(),
        GroundDoctrineConfig {
            training_rigor: rigor,
            env_kit: kit,
            paladin_lineage: lineage,
        },
    );
    Ok(format!(
        "已更新陆战/跳帮军事教范：训练强度={} · 环境装备={} · 基因禁卫谱系={}（仅对新立项训练生效）",
        rigor.as_str(),
        kit.as_str(),
        lineage.as_str()
    ))
}

/// Recruit `count_k` (`1..=5`) batches of a human ground/boarding branch on `planet_id`
/// (resolving `unit_kind_str` directly against `world.data().ground_units` so Mod-added 22nd..128th units work!).
/// - Strictly consumes free `PlanetPopPool::naval_reserve_persons -> ground_training_persons` (0 person drift).
/// - Enforces per-planet training slot caps (max 1 active `GenePaladin` Crucible + 3 standard queues).
/// - Consumes real Credits (`Polity -> Households`) + real BOM resources (`0 mCr` drift).
pub fn recruit_ground_regiment(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    unit_kind_str: &str,
    count_k: u32,
) -> Result<String, CoreError> {
    let data = world_data_arc(world);
    let (kind, custom_unit_id, def) = resolve_ground_unit_id(&data, unit_kind_str)?;
    let is_gene_paladin = custom_unit_id.is_none() && kind == GroundUnitKind::GenePaladin;
    if !def.is_human_recruitable {
        return Err(CoreError::InvalidAction(format!(
            "「{}」为异星/野生阵营专属兵种，常规人类兵营无法直接征召",
            def.label_zh
        )));
    }
    let (pl_name, pl_sys) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能在本国直辖/管辖星球整编陆战军团".into()));
        }
        if !matches!(pl.stage, ColonizationStage::Operational) {
            return Err(CoreError::InvalidAction("星球尚未建成运营，无法启动兵种整编".into()));
        }
        (pl.name.clone(), pl.system_id.clone())
    };

    let doctrine = world
        .governance
        .ground_warfare
        .doctrines
        .get(polity_id)
        .cloned()
        .unwrap_or_default();

    let (max_concurrent, eff_batches, draft_persons, output_heads, total_cost, total_days) =
        if crate::v2::policy_host::is_in_daily_sim_phase() {
            let gw_baked_i64 = |rel: &str, fb: i64| -> i64 {
                world
                    .try_luts()
                    .and_then(|l| l.rule_at(&format!("/ground/rules/{rel}")))
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or_else(|| {
                        world.data().i64_at(
                            &format!("/combat/boarding_and_ground/ground_warfare/{rel}"),
                            fb,
                        )
                    })
            };
            let rigor_key = doctrine.training_rigor.as_str();
            let mult_bp = gw_baked_i64(
                &format!("training_rigor/{rigor_key}/time_and_cost_mult_bp"),
                doctrine
                    .training_rigor
                    .time_and_cost_mult_bp_for_data(world.data()) as i64,
            );
            let max_cmd = gw_baked_i64("max_batches_per_command", 5).max(1);
            let clamped_batches = i64::from(count_k).clamp(1, max_cmd);
            let (max_concurrent, eff_batches, draft_persons, output_heads) = if is_gene_paladin {
                (
                    gw_baked_i64("paladin_max_concurrent_batches", 1).max(1) as usize,
                    1u32,
                    MILITARY_PERSON_QUANTUM,
                    gw_baked_i64("paladin_crucible_output_heads", 100).max(1),
                )
            } else {
                let eb = clamped_batches as u32;
                let dp = clamped_batches * MILITARY_PERSON_QUANTUM;
                (
                    gw_baked_i64("standard_max_concurrent_batches", 3).max(1) as usize,
                    eb,
                    dp,
                    dp,
                )
            };
            let total_cost_milli = ((i128::from(def.recruit_cost_mcr)
                * i128::from(eff_batches)
                * i128::from(mult_bp)
                + 5_000)
                / 10_000) as i64;
            let total_cost = Milli(total_cost_milli.max(0));
            let raw_days =
                ((i128::from(def.train_days) * i128::from(mult_bp) + 5_000) / 10_000) as i64;
            let min_days = gw_baked_i64("train_days_min", 1).max(1);
            let max_days = gw_baked_i64("train_days_max", 900).max(min_days);
            let total_days = raw_days.clamp(min_days, max_days) as u32;
            (
                max_concurrent,
                eff_batches,
                draft_persons,
                output_heads,
                total_cost,
                total_days,
            )
        } else {
            let mil_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
            let rec_policy = crate::v2::policy_host::eval_world_lua_policy(
                world,
                "combat/boarding_and_ground.lua",
                "evaluate_ground_recruitment",
                &serde_json::json!({
                    "is_gene_paladin": is_gene_paladin,
                    "training_rigor": doctrine.training_rigor.as_str(),
                    "requested_batches": count_k,
                    "person_quantum": MILITARY_PERSON_QUANTUM,
                    "base_recruit_cost_mcr": def.recruit_cost_mcr,
                    "base_train_days": def.train_days,
                    "mil_org_kpi_bp": mil_fx.mil_org_kpi_bp,
                    "mil_reserve_persons": mil_fx.mil_reserve_persons,
                    "has_mil_honor_citation": mil_fx.has_mil_honor_citation,
                    "asc_bio_proclaimed": mil_fx.asc_bio_proclaimed,
                }),
            )?;
            let max_concurrent = rec_policy
                .get("max_concurrent_batches")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(if is_gene_paladin { 1 } else { 3 })
                as usize;
            let eff_batches = rec_policy
                .get("eff_batches")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(if is_gene_paladin {
                    1
                } else {
                    u64::from(count_k.clamp(1, 5))
                }) as u32;
            let draft_persons = rec_policy
                .get("draft_persons")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(i64::from(eff_batches) * MILITARY_PERSON_QUANTUM);
            let output_heads = rec_policy
                .get("output_heads")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(if is_gene_paladin { 100 } else { draft_persons });
            let total_cost = Milli(
                rec_policy
                    .get("total_cost_milli")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(def.recruit_cost_mcr),
            );
            let total_days = rec_policy
                .get("train_days")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(u64::from(def.train_days))
                .max(1) as u32;
            (
                max_concurrent,
                eff_batches,
                draft_persons,
                output_heads,
                total_cost,
                total_days,
            )
        };

    // Per-planet training slot cap (preventing infinite parallel GenePaladin spam — Codex M3!)
    let (active_paladin, active_std) = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| {
            let p = pf
                .training_queue
                .iter()
                .filter(|o| o.canonical_unit_id() == "gene_paladin")
                .count();
            let s = pf
                .training_queue
                .iter()
                .filter(|o| o.canonical_unit_id() != "gene_paladin")
                .count();
            (p, s)
        })
        .unwrap_or((0, 0));
    if is_gene_paladin {
        if active_paladin >= max_concurrent {
            return Err(CoreError::InvalidAction(
                "每颗星球同时仅允许运转 1 座「曜髓基因淬炼修院」队列".into(),
            ));
        }
    } else if active_std >= max_concurrent {
        return Err(CoreError::InvalidAction(format!(
            "该星球兵营整编队列已满（最多 {max_concurrent} 批并行）"
        )));
    }

    let avail_reserve = world
        .polities
        .get(polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pp| pp.naval_reserve_persons)
        .unwrap_or(0);
    if avail_reserve < draft_persons {
        return Err(CoreError::InvalidAction(format!(
            "{pl_name} 自由预备役不足（需 {}k，当前仅 {}k；请先征兵）",
            draft_persons / 1_000,
            avail_reserve / 1_000
        )));
    }

    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < total_cost {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足以支付兵种装备与整编经费（需 {} Cr）",
            fmt_milli_tenths(total_cost)
        )));
    }

    // Atomic physical equipment BOM check & deduction (`RecruitmentQuote` pre-flight):
    // Checks local system market + capital market + polity firms' output inventory so
    // `armaments`-requiring human units NEVER recruit for free at zero physical arms!
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_else(|| pl_sys.clone());
    let cap_pl = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let compact_disarms_planet = planet_id != cap_pl
        && world
            .society
            .polities
            .get(polity_id)
            .and_then(|ps| ps.active_compact.as_ref())
            .is_some_and(|c| {
                c.active
                    && c.signatory_planets.contains(planet_id)
                    && c.monopoly_sectors.contains(&crate::v2::types::FirmSector::OrdnanceWorks)
            });

    let market_owner = OwnerId::Market(polity_id.to_string());
    let loc_pl = LocationId::System(pl_sys.clone());
    let loc_cap = LocationId::System(cap_sys.clone());

    // Pre-flight check for `armaments`: atomic reject if missing (or Capital Compact disarmed fief!).
    if let Some(&arm_unit_qty) = def.batch_bom.get("armaments") {
        let req_arms = Milli::from_int(arm_unit_qty.saturating_mul(eff_batches as i64));
        if req_arms > Milli::ZERO {
            let arm_item = ItemKey::resource("armaments");
            let local_mkt = world.assets.stock(&market_owner, &loc_pl, &arm_item, None);
            let cap_mkt = if loc_cap != loc_pl && !compact_disarms_planet {
                world.assets.stock(&market_owner, &loc_cap, &arm_item, None)
            } else {
                Milli::ZERO
            };
            let mut firm_arms = Milli::ZERO;
            for pl_node in world.galaxy.planets.values() {
                if pl_node.owner_polity.as_deref() != Some(polity_id) {
                    continue;
                }
                if compact_disarms_planet && pl_node.id != planet_id {
                    continue;
                }
                for f in pl_node.dev.firms.values() {
                    if let Some(&q) = f.output_inventory.get("armaments") {
                        firm_arms += q.max(Milli::ZERO);
                    }
                }
            }
            let total_avail_arms = local_mkt + cap_mkt + firm_arms;
            if total_avail_arms < req_arms {
                if compact_disarms_planet {
                    return Err(CoreError::InvalidAction(format!(
                        "【首都特许契约禁武锁定】{pl_name} 无本地军工武备库存（需 {}，本地仅 {}），无法整编正规军！",
                        fmt_milli_tenths(req_arms),
                        fmt_milli_tenths(total_avail_arms)
                    )));
                }
                return Err(CoreError::InvalidAction(format!(
                    "军工制式武备（armaments）库存不足（需 {}，全国可用 {}）：请扩建军工制造或从星际市场采购！",
                    fmt_milli_tenths(req_arms),
                    fmt_milli_tenths(total_avail_arms)
                )));
            }
        }
    }

    // Atomically deduct physical equipment BOM across local market -> capital market -> polity firm stocks
    let mut equipment = std::collections::BTreeMap::new();
    let mut arms_consumed_milli = 0i64;
    for (res_id, &unit_qty) in &def.batch_bom {
        let mut rem = Milli::from_int(unit_qty.saturating_mul(eff_batches as i64));
        if rem <= Milli::ZERO {
            continue;
        }
        let item = ItemKey::resource(res_id);
        let take_local = world.assets.stock(&market_owner, &loc_pl, &item, None).min(rem);
        if take_local > Milli::ZERO {
            let _ = world.assets.remove_stock(&market_owner, &loc_pl, &item, None, take_local);
            rem -= take_local;
            if res_id == "armaments" {
                arms_consumed_milli += take_local.raw();
            }
        }
        if rem > Milli::ZERO && loc_cap != loc_pl && !(compact_disarms_planet && res_id == "armaments") {
            let take_cap = world.assets.stock(&market_owner, &loc_cap, &item, None).min(rem);
            if take_cap > Milli::ZERO {
                let _ = world.assets.remove_stock(&market_owner, &loc_cap, &item, None, take_cap);
                rem -= take_cap;
                if res_id == "armaments" {
                    arms_consumed_milli += take_cap.raw();
                }
            }
        }
        if rem > Milli::ZERO {
            for pl_node in world.galaxy.planets.values_mut() {
                if rem <= Milli::ZERO {
                    break;
                }
                if pl_node.owner_polity.as_deref() != Some(polity_id) {
                    continue;
                }
                if compact_disarms_planet && res_id == "armaments" && pl_node.id != planet_id {
                    continue;
                }
                for f in pl_node.dev.firms.values_mut() {
                    if rem <= Milli::ZERO {
                        break;
                    }
                    if let Some(q) = f.output_inventory.get_mut(res_id.as_str()) {
                        let take = (*q).min(rem);
                        if take > Milli::ZERO {
                            *q -= take;
                            rem -= take;
                            if res_id == "armaments" {
                                arms_consumed_milli += take.raw();
                            }
                        }
                    }
                }
            }
        }
        let taken = Milli::from_int(unit_qty.saturating_mul(eff_batches as i64)) - rem;
        if taken > Milli::ZERO { equipment.insert(res_id.clone(),taken); }
    }
    if arms_consumed_milli > 0 {
        *world.society.armaments_audit_consumed_milli.entry(polity_id.to_string()).or_insert(0) += arms_consumed_milli;
    }
    let ord_id = world.ids.alloc("gord");
    super::work_orders::hold(world,&ord_id,pol_acc,AccountId::Households(polity_id.into()),total_cost,
        total_days.into(),format!("陆战兵种整编与装备拨款 ({pl_name} · {})", def.label_zh))?;
    world.ledger.work_funds.get_mut(&ord_id).unwrap().inputs=equipment;
    if total_cost > Milli::ZERO {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += total_cost;
        }
    }

    // Atomically transfer manpower: `naval_reserve_persons` -> `ground_training_persons` (0 person drift!)
    if let Some(pool) = world
        .polities
        .get_mut(polity_id)
        .and_then(|p| p.pop_pools.get_mut(planet_id))
    {
        pool.naval_reserve_persons -= draft_persons;
        pool.ground_training_persons += draft_persons;
    }

    let pf = world
        .governance
        .ground_warfare
        .planet_forces
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGroundForces {
            planet_id: planet_id.to_string(),
            fort_level: 1,
            paladin_stabilizer_supplied: true,
            ..Default::default()
        });
    pf.training_queue.push(GroundTrainingOrder {
        id: ord_id,
        polity_id: polity_id.to_string(),
        planet_id: planet_id.to_string(),
        unit_kind: kind,
        custom_unit_id,
        reserved_persons: draft_persons,
        output_heads,
        days_left: total_days,
        total_days,
        locked_doctrine: doctrine,
    });

    Ok(format!(
        "已在「{pl_name}」立项整编 {}（抽调预备役 {}k → 编成 {} 人，工期 {} 日，拨款 {} Cr）",
        def.label_zh,
        draft_persons / 1_000,
        output_heads,
        total_days,
        fmt_milli_tenths(total_cost)
    ))
}

/// Embark trained standing ground troops from `planet_id` onto `ship_id` (conserving exact `(origin_planet, unit_id)`
/// across all 128 base & modded units, syncing `PlanetPopPool::ground_garrison_persons -> assigned_ship_persons` + `ShipOriginCohort::Marine`!).
pub fn embark_ground_forces(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    ship_id: &str,
    unit_kind_str: &str,
    heads: i64,
) -> Result<String, CoreError> {
    let data = world_data_arc(world);
    let (kind, custom_unit_id, def) = resolve_ground_unit_id(&data, unit_kind_str)?;
    let canon_id = def.id.as_str();
    if heads <= 0 {
        return Err(CoreError::InvalidAction("登舰人数必须大于 0".into()));
    }
    let pl_sys = world
        .galaxy
        .planets
        .get(planet_id)
        .map(|p| p.system_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    let ship_ok = world.assets.ships.get(ship_id).is_some_and(|s| {
        s.hp_milli > 0
            && s.owner == OwnerId::Polity(polity_id.to_string())
            && matches!(&s.location, LocationId::System(sid) if sid == &pl_sys)
    });
    if !ship_ok {
        return Err(CoreError::InvalidAction(
            "目标本国战舰必须停泊在该星球所在星系方可登舰装载陆战部队".into(),
        ));
    }

    let avail_heads: i64 = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| {
            pf.garrison_slices
                .iter()
                .filter(|s| s.canonical_unit_id() == canon_id)
                .map(|s| s.heads)
                .sum()
        })
        .unwrap_or(0);
    if avail_heads < heads {
        return Err(CoreError::InvalidAction(format!(
            "该星驻防的「{}」人数不足（需 {}，现有 {}）",
            def.label_zh, heads, avail_heads
        )));
    }

    // Extract exact origin slices from planet garrison
    let mut moved: Vec<GroundUnitSlice> = Vec::new();
    let mut rem = heads;
    if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(planet_id) {
        for sl in &mut pf.garrison_slices {
            if rem <= 0 {
                break;
            }
            if sl.canonical_unit_id() == canon_id && sl.heads > 0 {
                let take = sl.heads.min(rem);
                sl.heads -= take;
                rem -= take;
                moved.push(GroundUnitSlice {
                    origin_planet: sl.origin_planet.clone(),
                    unit_kind: kind,
                    custom_unit_id: custom_unit_id.clone(),
                    heads: take,
                });
            }
        }
        normalize_slices(&mut pf.garrison_slices);
    }

    // Move each origin slice cleanly: `ground_garrison_persons -> naval_reserve_persons -> embark_persons_to_ship(Marine)`
    // so `ship_cohorts` & `assigned_ship_persons` stay 100% conserved with ZERO drift!
    for sl in &moved {
        let orig_pol = find_polity_for_origin_pool(world, &sl.origin_planet)
            .unwrap_or_else(|| polity_id.to_string());
        if let Some(pool) = world
            .polities
            .get_mut(&orig_pol)
            .and_then(|p| p.pop_pools.get_mut(&sl.origin_planet))
        {
            pool.ground_garrison_persons -= sl.heads;
            pool.naval_reserve_persons += sl.heads;
        }
        embark_persons_to_ship(
            world,
            &orig_pol,
            &sl.origin_planet,
            ship_id,
            ShipCohortRole::Marine,
            sl.heads,
        )?;
    }

    let ship_slices = world
        .governance
        .ground_warfare
        .ship_ground_slices
        .entry(ship_id.to_string())
        .or_default();
    ship_slices.extend(moved);
    normalize_slices(ship_slices);
    reconcile_ship_ground_slices(world, ship_id);
    crate::v2::force_transfer::sync_ship_deck_cell_cohorts(world, ship_id);

    Ok(format!(
        "已将 {} 名「{}」登舰编入舰船 {ship_id}（原籍人口 100% 守恒绑定）",
        heads, def.label_zh
    ))
}

/// Launch a planetary ground invasion (or self-/allied liberation!) campaign on `planet_id`
/// using atomically detached embarked troops from `attacker_fleet_id` (closes Codex B2 & B3!).
pub fn launch_planetary_invasion(
    world: &mut WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    attacker_fleet_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .contains_key(planet_id)
    {
        return Err(CoreError::InvalidAction("该星球已处于地面战役交战状态".into()));
    }
    let (pl_name, pl_sys, pl_legal_owner, theater, vac_tox) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星球: {planet_id}")))?;
        let (th, vt) = resolve_planet_theater_with_data(&rules_data, pl);
        (
            pl.name.clone(),
            pl.system_id.clone(),
            pl.owner_polity.clone(),
            th,
            vt,
        )
    };
    // Authoritative effective defender = `surface_controller.unwrap_or(legal_owner)` (enables self-liberation!)
    let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, planet_id) else {
        return Err(CoreError::InvalidAction("目标星球为无主荒星，无需地面登陆战".into()));
    };
    if eff_def == attacker_polity {
        return Err(CoreError::InvalidAction("己方已控制该星球地表，无需发动地面入侵".into()));
    }
    if eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        return Err(CoreError::InvalidAction(
            "虚空虫群占领区须通过舰队净空解放，不适用常规地面登陆战役".into(),
        ));
    }

    let target_is_wild_enclave = is_active_wild_enclave_planet(world, planet_id, &eff_def);
    let defender_is_wild = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
    let is_liberation = !target_is_wild_enclave
        && pl_legal_owner.as_deref().is_some_and(|legal| {
            legal == attacker_polity
                || (legal != eff_def.as_str()
                    && !crate::v2::military::polities_at_war(world, attacker_polity, legal))
        });

    if !defender_is_wild && !crate::v2::military::polities_at_war(world, attacker_polity, &eff_def)
    {
        return Err(CoreError::InvalidAction(
            "与当前控制该星球地表的敌对政权未处于战争状态".into(),
        ));
    }

    // Verify orbital supremacy / clearance (allowing wild enclaves & own-starbase liberation when orbit has no hostile warships!)
    {
        let sys = world
            .galaxy
            .systems
            .get(&pl_sys)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星系: {pl_sys}")))?;
        let own_starbase_intact = is_liberation
            && sys.owner_polity.as_deref() == Some(attacker_polity)
            && sys.orbital_control_by.is_none()
            && sys
                .occupied_by
                .as_deref()
                .is_none_or(|occ| occ == eff_def && occ != crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
        let orbit_ok = sys.orbital_control_by.as_deref() == Some(attacker_polity)
            || sys.occupied_by.as_deref() == Some(attacker_polity)
            || sys.starbase_hp <= 0
            || target_is_wild_enclave
            || own_starbase_intact;
        if !orbit_ok {
            return Err(CoreError::InvalidAction(format!(
                "尚未夺取星系「{}」轨道制空权且星堡防线尚存，无法实施轨道空降登陆",
                sys.name
            )));
        }
    }
    if has_hostile_warships_in_orbit(world, attacker_polity, &eff_def, &pl_sys) {
        return Err(CoreError::InvalidAction(
            "目标轨道仍有敌对战斗舰艇封锁，请先清空轨道敌舰后再实施空降登陆".into(),
        ));
    }

    let (fleet_sys, fleet_ships, travel_left) = world
        .polities
        .get(attacker_polity)
        .and_then(|p| p.fleets.get(attacker_fleet_id))
        .map(|f| (f.system_id.clone(), f.ship_ids.clone(), f.travel_days_left))
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到进攻舰队: {attacker_fleet_id}")))?;
    if travel_left > 0 || fleet_sys != pl_sys {
        return Err(CoreError::InvalidAction(
            "进攻舰队必须抵达目标星球轨道方可实施空降登陆".into(),
        ));
    }

    // Atomically detach embarked slices from unboarded `fleet_ships` into `camp.attacker_slices`
    // (shifts `assigned_ship_persons -> ground_garrison_persons` with 0 drift; closes Codex B2!)
    let unboarded_fleet_ships: Vec<ShipId> = fleet_ships
        .into_iter()
        .filter(|sid| !world.assets.active_boardings.contains_key(sid))
        .collect();
    let attacker_slices = crate::v2::force_transfer::detach_fleet_slices_for_landing(
        world,
        attacker_polity,
        &unboarded_fleet_ships,
        None,
    );
    let embarked_heads: i64 = attacker_slices.iter().map(|s| s.heads).sum();
    let embarked_vanguard = crate::v2::vanguard::collect_deployed_vanguard_for_fleet(
        world,
        attacker_polity,
        &unboarded_fleet_ships,
    );
    if embarked_heads <= 0 && embarked_vanguard.count == 0 {
        return Err(CoreError::InvalidAction(
            "该舰队未搭载任何陆战/跳帮部队或战神/星际战士（请先登舰或装载陆战营）"
                .into(),
        ));
    }

    let camp_id = world.ids.alloc("gcmp");
    let now_day = world.clock.day;
    world.governance.ground_warfare.human_landings_launched = world
        .governance
        .ground_warfare
        .human_landings_launched
        .saturating_add(1);
    world
        .governance
        .ground_warfare
        .active_campaigns
        .insert(
            planet_id.to_string(),
            PlanetaryGroundCampaign {
                campaign_id: camp_id,
                planet_id: planet_id.to_string(),
                system_id: pl_sys,
                attacker_polity: attacker_polity.to_string(),
                attacker_fleet_id: attacker_fleet_id.to_string(),
                defender_polity: eff_def,
                theater,
                vacuum_toxic: vac_tox,
                started_day: now_day,
                days_elapsed: 0,
                target_is_wild_enclave,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: vec![format!(
                    "{}（{} 人）在「{pl_name}」[{}{}] 建立轨道空降滩头阵地！",
                    if is_liberation {
                        "光复突击队"
                    } else {
                        "登陆突击队"
                    },
                    embarked_heads,
                    theater.label_zh(),
                    if vac_tox { "·真空/毒域" } else { "" }
                )],
                attacker_slices,
                is_wild_attacker: false,
                is_domestic_uprising: false,
                is_liberation,
                uses_detached_slices: true,
                active_unit_bits: sc_v2_data::types::UnitBitSet::EMPTY,
            },
        );

    // Sync any matching AI InvasionTask straight into `Land` handoff!
    if let Some(tasks) = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get_mut(attacker_polity)
    {
        for task in tasks.iter_mut() {
            if task.target_planet_id == planet_id {
                task.stage = AiInvasionTaskStage::Land;
                task.stage_started_day = now_day;
            }
        }
    }

    Ok(format!(
        "已在「{pl_name}」发起{}（战区：{}，投入 {} 名独立登陆部队）",
        if is_liberation {
            "行星地表光复战役"
        } else {
            "行星地面入侵战役"
        },
        theater.label_zh(),
        embarked_heads
    ))
}

/// Launch a non-human Wild Faction planetary invasion or Inversewake domestic surface uprising campaign.
/// Converts `attacker_units` into detached `OwnedGroundSlice { is_non_human: true }` (`0` human population drift!).
/// Domestic uprisings (`is_domestic_uprising == true`) erupt directly from within the corrupted planet without orbital control.
pub fn launch_wild_planetary_invasion(
    world: &mut WorldV2,
    wild_polity_id: &str,
    planet_id: &str,
    attacker_units: BTreeMap<GroundUnitKind, i64>,
    is_domestic_uprising: bool,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    if !crate::v2::wild_factions::is_wild_faction_polity(wild_polity_id) {
        return Err(CoreError::InvalidAction(format!(
            "非野生阵营政权不可调用野生登陆接口: {wild_polity_id}"
        )));
    }
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .contains_key(planet_id)
    {
        return Err(CoreError::InvalidAction("该星球已处于地面战役交战状态".into()));
    }
    let (pl_name, pl_sys, theater, vac_tox) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星球: {planet_id}")))?;
        if !matches!(pl.stage, ColonizationStage::Operational) {
            return Err(CoreError::InvalidAction("目标星球尚未建成运营，无法发动野生登陆".into()));
        }
        let (th, vt) = resolve_planet_theater_with_data(&rules_data, pl);
        (pl.name.clone(), pl.system_id.clone(), th, vt)
    };
    let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, planet_id) else {
        return Err(CoreError::InvalidAction("目标星球为无主荒星".into()));
    };
    if eff_def == wild_polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        return Err(CoreError::InvalidAction("目标星球不可作为该野生阵营的进攻对象".into()));
    }

    let mut attacker_slices: Vec<OwnedGroundSlice> = attacker_units
        .into_iter()
        .filter(|(_, h)| *h > 0)
        .map(|(unit_kind, heads)| OwnedGroundSlice {
            owner_polity: wild_polity_id.to_string(),
            origin_planet: planet_id.to_string(),
            unit_kind,
            custom_unit_id: None,
            heads,
            is_non_human: true,
            carrying_sample: false,
        })
        .collect();
    crate::v2::force_transfer::normalize_owned_slices(&mut attacker_slices);
    let total_heads: i64 = attacker_slices.iter().map(|s| s.heads).sum();
    if total_heads <= 0 {
        return Err(CoreError::InvalidAction("野生阵营登陆兵力必须大于 0".into()));
    }

    let camp_id = world.ids.alloc("gcmp");
    let now_day = world.clock.day;
    world.governance.ground_warfare.wild_landings_launched = world
        .governance
        .ground_warfare
        .wild_landings_launched
        .saturating_add(1);
    world
        .governance
        .ground_warfare
        .active_campaigns
        .insert(
            planet_id.to_string(),
            PlanetaryGroundCampaign {
                campaign_id: camp_id,
                planet_id: planet_id.to_string(),
                system_id: pl_sys,
                attacker_polity: wild_polity_id.to_string(),
                attacker_fleet_id: if is_domestic_uprising {
                    "domestic_uprising".to_string()
                } else {
                    "wild_expedition".to_string()
                },
                defender_polity: eff_def,
                theater,
                vacuum_toxic: vac_tox,
                started_day: now_day,
                days_elapsed: 0,
                target_is_wild_enclave: false,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: vec![if is_domestic_uprising {
                    format!(
                        "【地表裂隙叛乱】{wild_polity_id} 腐化教团在「{pl_name}」内部暴动起事（{} 异星战力）！",
                        total_heads
                    )
                } else {
                    format!(
                        "【野生阵营强行空降】{wild_polity_id} 登陆部队（{} 异星战力）空降「{pl_name}」[{}]！",
                        total_heads,
                        theater.label_zh()
                    )
                }],
                attacker_slices,
                is_wild_attacker: true,
                is_domestic_uprising,
                is_liberation: false,
                uses_detached_slices: true,
                active_unit_bits: sc_v2_data::types::UnitBitSet::EMPTY,
            },
        );

    Ok(if is_domestic_uprising {
        format!("「{pl_name}」爆发裂隙腐化地表暴动（{wild_polity_id}，投入 {total_heads} 战力）")
    } else {
        format!("野生阵营 {wild_polity_id} 对「{pl_name}」发动地表登陆战（投入 {total_heads} 战力）")
    })
}

/// Terminal exit reason for `conclude_ground_campaign` single exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundCampaignExit {
    AttackerVictory,
    AttackerDefeat,
    Ceasefire,
    Timeout,
}

fn return_human_campaign_slices(world: &mut WorldV2, camp: &mut PlanetaryGroundCampaign) {
    if camp.uses_detached_slices && !camp.is_wild_attacker {
        let slices = std::mem::take(&mut camp.attacker_slices);
        if !slices.is_empty() {
            crate::v2::force_transfer::return_detached_slices_safely(
                world,
                &camp.system_id,
                None,
                slices,
                true,
            );
        }
    }
}

fn update_ai_task_on_campaign_exit(
    world: &mut WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    exit: GroundCampaignExit,
) {
    let now_day = world.clock.day;
    if let Some(tasks) = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get_mut(attacker_polity)
    {
        for task in tasks.iter_mut() {
            if task.target_planet_id != planet_id {
                continue;
            }
            match exit {
                GroundCampaignExit::AttackerVictory | GroundCampaignExit::Ceasefire => {
                    task.stage = AiInvasionTaskStage::Release;
                    task.stage_started_day = now_day;
                }
                GroundCampaignExit::AttackerDefeat | GroundCampaignExit::Timeout => {
                    task.failed_attempts = task.failed_attempts.saturating_add(1);
                    if task.failed_attempts >= 2 {
                        task.stage = AiInvasionTaskStage::Release;
                    } else {
                        task.stage = AiInvasionTaskStage::Recruit;
                        task.assigned_fleet_id = None;
                    }
                    task.stage_started_day = now_day;
                }
            }
        }
        tasks.retain(|t| t.stage != AiInvasionTaskStage::Release);
    }
}

/// SINGLE authoritative exit for EVERY `PlanetaryGroundCampaign` (Victory / Defeat / Ceasefire / 180d Timeout).
/// Guarantees `0 persons` human `OriginCohort` drift and single-source `occupation::derive_system_occupation`!
pub fn conclude_ground_campaign(
    world: &mut WorldV2,
    mut camp: PlanetaryGroundCampaign,
    exit: GroundCampaignExit,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let pl_id = camp.planet_id.clone();
    let sys_id = camp.system_id.clone();
    let pl_name = world
        .galaxy
        .planets
        .get(&pl_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| pl_id.clone());
    let legal_owner = world
        .galaxy
        .planets
        .get(&pl_id)
        .and_then(|p| p.owner_polity.clone());

    match exit {
        GroundCampaignExit::AttackerVictory => {
            if camp.is_wild_attacker {
                // Commit-time Y045 last-colony survival guard (closes Codex M6!)
                if crate::v2::crisis_budget::wild_may_seize_planet_at_commit(world, &pl_id) {
                    let mut wild_garrison: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
                    for sl in &camp.attacker_slices {
                        if sl.heads > 0 {
                            *wild_garrison.entry(sl.unit_kind).or_insert(0) += sl.heads;
                        }
                    }
                    let pf = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .entry(pl_id.clone())
                        .or_insert_with(|| PlanetGroundForces {
                            planet_id: pl_id.clone(),
                            ..Default::default()
                        });
                    pf.surface_controller = Some(camp.attacker_polity.clone());
                    pf.wild_occupier_garrison = wild_garrison;

                    world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                    world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                    let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                    world.governance.ground_warfare.wild_conquests_completed = world
                        .governance
                        .ground_warfare
                        .wild_conquests_completed
                        .saturating_add(1);
                    world.governance.ground_warfare.completed_invasions_total = world
                        .governance
                        .ground_warfare
                        .completed_invasions_total
                        .saturating_add(1);
                    let now_month = world.clock.month_index();
                    if let Some(wf) = world
                        .governance
                        .wild_factions
                        .factions
                        .get_mut(&camp.attacker_polity)
                    {
                        wf.planets_captured_total = wf.planets_captured_total.saturating_add(1);
                        wf.last_major_win_month = now_month;
                    }
                    notes.push(format!(
                        "【野生阵营攻陷地表】{} 历战 {} 日占领「{pl_name}」（攻损 {} / 守损 {}），地表落入异星占领！",
                        camp.attacker_polity,
                        camp.days_elapsed,
                        camp.attacker_casualties,
                        camp.defender_casualties
                    ));
                } else {
                    notes.push(format!(
                        "【孤星死守击退异星】「{pl_name}」作为 {} 仅存运营主星触发全民地堡死守，成功击退 {} 夺星攻势！",
                        camp.defender_polity, camp.attacker_polity
                    ));
                }
            } else if camp.target_is_wild_enclave {
                let reward_note = crate::v2::wild_factions::on_enclave_surface_captured(
                    world,
                    &camp.defender_polity,
                    &camp.attacker_polity,
                )?;
                return_human_campaign_slices(world, &mut camp);
                if let Some(pf) = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get_mut(&pl_id)
                {
                    pf.surface_controller = None;
                    pf.wild_occupier_garrison.clear();
                }
                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.enclave_purges_completed = world
                    .governance
                    .ground_warfare
                    .enclave_purges_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【攻克野生阵营据点】{} 地面部队历战 {} 日彻底攻占「{pl_name}」！{reward_note}",
                    camp.attacker_polity, camp.days_elapsed
                ));
            } else if camp.is_liberation {
                // Demobilize any remaining enemy human occupier garrison slices cleanly (0 drift!)
                let mut defeated_occupier_slices: Vec<GroundUnitSlice> = Vec::new();
                if !crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity) {
                    let existing: Vec<GroundUnitSlice> = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&pl_id)
                        .map(|pf| pf.garrison_slices.clone())
                        .unwrap_or_default();
                    let mut keep = Vec::new();
                    for sl in existing {
                        let sl_pol = find_polity_for_origin_pool(world, &sl.origin_planet);
                        if sl_pol.as_deref() == Some(camp.defender_polity.as_str()) {
                            defeated_occupier_slices.push(sl);
                        } else {
                            keep.push(sl);
                        }
                    }
                    if let Some(pf) = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get_mut(&pl_id)
                    {
                        pf.garrison_slices = keep;
                    }
                }
                demobilize_garrison_slices_to_origin_reserve(world, defeated_occupier_slices);

                let pf = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .entry(pl_id.clone())
                    .or_insert_with(|| PlanetGroundForces {
                        planet_id: pl_id.clone(),
                        ..Default::default()
                    });
                pf.surface_controller = None;
                pf.wild_occupier_garrison.clear();

                let mut ally_slices: Vec<OwnedGroundSlice> = Vec::new();
                if camp.uses_detached_slices {
                    let slices = std::mem::take(&mut camp.attacker_slices);
                    for sl in slices {
                        if sl.heads <= 0 || sl.is_non_human {
                            continue;
                        }
                        if legal_owner.as_deref() == Some(sl.owner_polity.as_str()) {
                            pf.garrison_slices.push(GroundUnitSlice {
                                origin_planet: sl.origin_planet,
                                unit_kind: sl.unit_kind,
                                custom_unit_id: sl.custom_unit_id,
                                heads: sl.heads,
                            });
                        } else {
                            ally_slices.push(sl);
                        }
                    }
                    normalize_slices(&mut pf.garrison_slices);
                }
                if !ally_slices.is_empty() {
                    crate::v2::force_transfer::return_detached_slices_safely(
                        world,
                        &sys_id,
                        None,
                        ally_slices,
                        true,
                    );
                }

                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.liberations_completed = world
                    .governance
                    .ground_warfare
                    .liberations_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【行星地表光复】{} 历战 {} 日击溃 {} 占领军并光复「{pl_name}」（攻损 {} / 守损 {}）！",
                    camp.attacker_polity,
                    camp.days_elapsed,
                    camp.defender_polity,
                    camp.attacker_casualties,
                    camp.defender_casualties
                ));
            } else {
                // Human conquers Enemy Human colony!
                // Demobilize any surviving defeated defender garrison slices back to origin reserve (0 drift!)
                let old_defender_slices: Vec<GroundUnitSlice> = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get_mut(&pl_id)
                    .map(|pf| std::mem::take(&mut pf.garrison_slices))
                    .unwrap_or_default();
                demobilize_garrison_slices_to_origin_reserve(world, old_defender_slices);

                let pf = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .entry(pl_id.clone())
                    .or_insert_with(|| PlanetGroundForces {
                        planet_id: pl_id.clone(),
                        ..Default::default()
                    });
                pf.surface_controller = Some(camp.attacker_polity.clone());
                pf.wild_occupier_garrison.clear();
                if camp.uses_detached_slices {
                    let slices = std::mem::take(&mut camp.attacker_slices);
                    for sl in slices {
                        if sl.heads > 0 && !sl.is_non_human {
                            pf.garrison_slices.push(GroundUnitSlice {
                                origin_planet: sl.origin_planet,
                                unit_kind: sl.unit_kind,
                                custom_unit_id: sl.custom_unit_id,
                                heads: sl.heads,
                            });
                        }
                    }
                    normalize_slices(&mut pf.garrison_slices);
                }

                // Deduplicated war score via boarding_and_ground.lua::evaluate_planet_surface_captured
                // outside daily ticks, or baked `/intel_mob/occupation/planet_surface_capture_war_score_bp` (`DailyLuaCalls == 0`)
                let baked_surface_ws_bp = |w: &WorldV2| -> i32 {
                    w.try_luts()
                        .and_then(|l| {
                            l.rule_at("/intel_mob/occupation/planet_surface_capture_war_score_bp")
                        })
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or_else(|| {
                            w.data().i64_at(
                                "/combat/intel_and_mobilization/occupation/planet_surface_capture_war_score_bp",
                                800,
                            )
                        }) as i32
                };
                let surface_ws_bp = if crate::v2::policy_host::is_in_daily_sim_phase() {
                    baked_surface_ws_bp(world)
                } else {
                    crate::v2::policy_host::eval_world_lua_policy(
                        world,
                        "combat/boarding_and_ground.lua",
                        "evaluate_planet_surface_captured",
                        &serde_json::json!({ "planet_id": pl_id }),
                    )
                    .ok()
                    .and_then(|v| {
                        v.get("war_score_delta_bp")
                            .and_then(serde_json::Value::as_i64)
                    })
                    .map(|v| v as i32)
                    .unwrap_or_else(|| baked_surface_ws_bp(world))
                };
                crate::v2::occupation::award_unique_war_score(
                    world,
                    &camp.attacker_polity,
                    &camp.defender_polity,
                    &pl_id,
                    "planet_surface_capture",
                    surface_ws_bp,
                );
                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                // NEVER directly write `sys.occupied_by`: derive exclusively via `occupation.rs`!
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.human_conquests_completed = world
                    .governance
                    .ground_warfare
                    .human_conquests_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【行星地表攻陷】{} 历战 {} 日攻占「{pl_name}」地表防线（攻损 {} / 守损 {}）！",
                    camp.attacker_polity,
                    camp.days_elapsed,
                    camp.attacker_casualties,
                    camp.defender_casualties
                ));
            }
        }
        GroundCampaignExit::AttackerDefeat => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役击退】{} 在「{pl_name}」的登陆兵力耗尽，{} 成功守住地表（攻损 {} / 守损 {}）！",
                camp.attacker_polity,
                camp.defender_polity,
                camp.attacker_casualties,
                camp.defender_casualties
            ));
        }
        GroundCampaignExit::Ceasefire => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役停火撤离】{} 与 {} 在「{pl_name}」停战，登陆部队安全归建。",
                camp.attacker_polity, camp.defender_polity
            ));
        }
        GroundCampaignExit::Timeout => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役超时撤离】{} 对「{pl_name}」历战 {} 日久攻未克，剩余登陆部队有序撤离归建。",
                camp.attacker_polity, camp.days_elapsed
            ));
        }
    }

    if !camp.is_wild_attacker {
        update_ai_task_on_campaign_exit(world, &camp.attacker_polity, &pl_id, exit);
    }
    Ok(notes)
}

/// Repatriate any foreign human occupier slices left on planets whose `surface_controller` was cleared
/// back to their owner's fleet/planet/origin reserve (`0 persons` drift!).
fn repatriate_orphaned_occupier_garrisons(
    world: &mut WorldV2,
    pair_filter: Option<(&str, &str)>,
) {
    let planet_ids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .keys()
        .cloned()
        .collect();
    for pl_id in planet_ids {
        let (legal_owner, sys_id) = match world.galaxy.planets.get(&pl_id) {
            Some(pl) => (pl.owner_polity.clone(), pl.system_id.clone()),
            None => continue,
        };
        let Some(owner_pid) = legal_owner else {
            continue;
        };
        let has_sc = world
            .governance
            .ground_warfare
            .planet_forces
            .get(&pl_id)
            .and_then(|pf| pf.surface_controller.as_ref())
            .is_some();
        if has_sc {
            continue;
        }
        let existing = world
            .governance
            .ground_warfare
            .planet_forces
            .get(&pl_id)
            .map(|pf| pf.garrison_slices.clone())
            .unwrap_or_default();
        if existing.is_empty() {
            continue;
        }
        let mut keep = Vec::new();
        let mut repatriate: Vec<OwnedGroundSlice> = Vec::new();
        for sl in existing {
            let orig_pol = find_polity_for_origin_pool(world, &sl.origin_planet);
            let should_move = match orig_pol.as_deref() {
                Some(op) if op != owner_pid.as_str() => match pair_filter {
                    Some((a, b)) => {
                        (owner_pid == a && op == b) || (owner_pid == b && op == a)
                    }
                    None => !crate::v2::military::polities_at_war(world, &owner_pid, op),
                },
                _ => false,
            };
            if should_move {
                if let Some(op) = orig_pol {
                    repatriate.push(OwnedGroundSlice {
                        owner_polity: op,
                        origin_planet: sl.origin_planet,
                        unit_kind: sl.unit_kind,
                        custom_unit_id: sl.custom_unit_id,
                        heads: sl.heads,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                } else {
                    keep.push(sl);
                }
            } else {
                keep.push(sl);
            }
        }
        if !repatriate.is_empty() {
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&pl_id)
            {
                pf.garrison_slices = keep;
                normalize_slices(&mut pf.garrison_slices);
            }
            crate::v2::force_transfer::return_detached_slices_safely(
                world,
                &sys_id,
                None,
                repatriate,
                true,
            );
        }
    }
}

/// Conclude ALL active ground campaigns & release AI invasion tasks between `(pol_a, pol_b)` on peace settlement.
/// Also repatriates any occupying slices on non-annexed planets whose `surface_controller` was cleared (`0` drift!).
pub fn conclude_ground_campaigns_for_war_pair(world: &mut WorldV2, pol_a: &str, pol_b: &str) {
    let matching_planets: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .active_campaigns
        .iter()
        .filter(|(_, c)| {
            (c.attacker_polity == pol_a && c.defender_polity == pol_b)
                || (c.attacker_polity == pol_b && c.defender_polity == pol_a)
        })
        .map(|(pid, _)| pid.clone())
        .collect();
    for pl_id in matching_planets {
        if let Some(camp) = world
            .governance
            .ground_warfare
            .active_campaigns
            .remove(&pl_id)
        {
            let _ = conclude_ground_campaign(world, camp, GroundCampaignExit::Ceasefire);
        }
    }

    for (owner, enemy) in [(pol_a, pol_b), (pol_b, pol_a)] {
        if let Some(tasks) = world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .get_mut(owner)
        {
            tasks.retain(|t| t.defender_polity != enemy);
        }
    }
    repatriate_orphaned_occupier_garrisons(world, Some((pol_a, pol_b)));
}

// ============================= 8. Daily & Monthly Loops =============================

pub fn step_ground_warfare_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    let daily_cfg = GroundWarfareDailyCfg::from_world(world);
    let mut notes = Vec::new();
    let data = world_data_arc(world);
    // Clean up ground slices for destroyed ships
    world
        .governance
        .ground_warfare
        .ship_ground_slices
        .retain(|sid, _| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0));

    // 1. Advance planetary ground training queues (`ground_training_persons` -> `ground_garrison_persons` + washout return!)
    // Fast O(active_queues) filter: zero Vec allocations on quiet days!
    let pl_ids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .iter()
        .filter(|(_, pf)| !pf.training_queue.is_empty())
        .map(|(id, _)| id.clone())
        .collect();
    for pl_id in pl_ids {
        let mut finished: Vec<GroundTrainingOrder> = Vec::new();
        if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(&pl_id) {
            let mut rem_q = Vec::with_capacity(pf.training_queue.len());
            for mut ord in pf.training_queue.drain(..) {
                if ord.days_left <= 1 {
                    finished.push(ord);
                } else {
                    ord.days_left -= 1;
                    rem_q.push(ord);
                }
            }
            pf.training_queue = rem_q;
        }
        for ord in finished {
            super::work_orders::settle(&mut world.ledger,&ord.id,0)?;
            let washout = (ord.reserved_persons - ord.output_heads).max(0);
            let pool_pol = find_polity_for_origin_pool(world, &ord.planet_id)
                .unwrap_or_else(|| ord.polity_id.clone());
            if let Some(pool) = world
                .polities
                .get_mut(&pool_pol)
                .and_then(|p| p.pop_pools.get_mut(&ord.planet_id))
            {
                let release = pool.ground_training_persons.min(ord.reserved_persons);
                pool.ground_training_persons -= release;
                let active_add = ord.output_heads.min(release);
                let back_to_res = release - active_add;
                pool.ground_garrison_persons += active_add;
                pool.naval_reserve_persons += back_to_res;
            }
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&ord.planet_id)
            {
                pf.garrison_slices.push(GroundUnitSlice {
                    origin_planet: ord.planet_id.clone(),
                    unit_kind: ord.unit_kind,
                    custom_unit_id: ord.custom_unit_id.clone(),
                    heads: ord.output_heads,
                });
                normalize_slices(&mut pf.garrison_slices);
            }
            if ord.polity_id == world.player_polity_id {
                let pl_name = world
                    .galaxy
                    .planets
                    .get(&ord.planet_id)
                    .map(|p| p.name.as_str())
                    .unwrap_or(&ord.planet_id);
                let unit_label = lookup_ground_unit_def(&data, ord.canonical_unit_id())
                    .map(|d| d.label_zh.as_str())
                    .unwrap_or(ord.canonical_unit_id());
                notes.push(format!(
                    "【陆战军团成军】「{pl_name}」{} 名「{}」完成整编（{}）",
                    ord.output_heads,
                    unit_label,
                    if washout > 0 {
                        format!("{} 名淘汰候选人归入预备役", washout)
                    } else {
                        "满编入列驻防".into()
                    }
                ));
            }
        }
    }

    // 1b. Step Orbital Blockade & Bombardment on systems with `orbital_control_by.is_some()` (O(controlled_orbits)!)
    let controlled_orbits: Vec<(SystemId, PolityId, Vec<PlanetId>)> = world
        .galaxy
        .systems
        .iter()
        .filter_map(|(sid, sys)| {
            sys.orbital_control_by
                .as_ref()
                .filter(|ctrl| ctrl.as_str() != crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                .map(|ctrl| (sid.clone(), ctrl.clone(), sys.planet_ids.clone()))
        })
        .collect();
    for (sys_id, orb_ctrl, sys_planets) in controlled_orbits {
        let orb_warships: u32 = world
            .polities
            .get(&orb_ctrl)
            .map(|pol| {
                pol.fleets
                    .values()
                    .filter(|f| f.system_id == sys_id && f.travel_days_left == 0)
                    .flat_map(|f| f.ship_ids.iter())
                    .filter(|sid| {
                        world.assets.ships.get(*sid).is_some_and(|s| {
                            s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                        })
                    })
                    .count() as u32
            })
            .unwrap_or(0);
        if orb_warships == 0 {
            continue;
        }
        let stance = world
            .governance
            .occupation
            .orbital_stances
            .get(&sys_id)
            .copied()
            .unwrap_or(OrbitalStance::BlockadeOnly);
        for pl_id in sys_planets {
            let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl_id)
            else {
                continue;
            };
            if eff_def == orb_ctrl || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                continue;
            }
            let (is_targetable, pl_name, theater) = match world.galaxy.planets.get(&pl_id) {
                Some(pl) => {
                    let operational = matches!(pl.stage, ColonizationStage::Operational);
                    let enclave = is_active_wild_enclave_planet(world, &pl_id, &eff_def);
                    (operational || enclave, pl.name.clone(), resolve_planet_theater_with_data(&rules_data, pl).0)
                }
                None => continue,
            };
            if !is_targetable {
                continue;
            }

            // Increment orbital blockade duration (at >= 180 days, defender suffers -35% supply/combat penalty!)
            let b_days = world
                .governance
                .occupation
                .blockade_days_by_planet
                .entry(pl_id.clone())
                .or_insert(0);
            *b_days = b_days.saturating_add(1);

            // Orbital bombardment fort attrition under `SelectiveBombard` / `HeavySiege` (driven by baked_combat.lua!)
            let max_ships = daily_cfg.bombard_max_counted_ships;
            let sel_base = daily_cfg.selective_bombard_base;
            let sel_ship = daily_cfg.selective_bombard_per_ship;
            let hvy_base = daily_cfg.heavy_siege_bombard_base;
            let hvy_ship = daily_cfg.heavy_siege_bombard_per_ship;
            let cavern_mult = daily_cfg.cavern_bombard_mult_bp;
            let base_fort_dmg_bp: u32 = match stance {
                OrbitalStance::BlockadeOnly => 0,
                OrbitalStance::SelectiveBombard => sel_base + orb_warships.min(max_ships) * sel_ship,
                OrbitalStance::HeavySiege => hvy_base + orb_warships.min(max_ships) * hvy_ship,
            };
            if base_fort_dmg_bp > 0 {
                let eff_fort_dmg_bp = if theater == CombatTheater::SubterraneanCavern {
                    ((base_fort_dmg_bp as u64 * cavern_mult) / 10_000).max(1) as u32
                } else {
                    base_fort_dmg_bp
                };
                let cur_fort = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl_id)
                    .map(|pf| pf.fort_level)
                    .unwrap_or(1);
                if cur_fort > 0 {
                    let acc = world
                        .governance
                        .occupation
                        .fort_damage_bp_by_planet
                        .entry(pl_id.clone())
                        .or_insert(0);
                    *acc = acc.saturating_add(eff_fort_dmg_bp);
                    if *acc >= 10_000 {
                        let drops = (*acc / 10_000) as u8;
                        *acc %= 10_000;
                        let pf = world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .entry(pl_id.clone())
                            .or_insert_with(|| PlanetGroundForces {
                                planet_id: pl_id.clone(),
                                fort_level: cur_fort,
                                ..Default::default()
                            });
                        let new_fort = pf.fort_level.saturating_sub(drops);
                        if new_fort < pf.fort_level {
                            pf.fort_level = new_fort;
                            if orb_ctrl == world.player_polity_id
                                || eff_def == world.player_polity_id
                            {
                                notes.push(format!(
                                    "【轨道轰炸削弱工事】{orb_ctrl} 对「{pl_name}」实施{}，地表要塞等级降至 Lv.{new_fort}！",
                                    stance.label_zh()
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Step active Planetary Ground Campaigns (strictly on detached `camp.attacker_slices`!)
    // Hoist society effects once per participating polity outside active campaign loop!
    let mut cached_soc_fx: BTreeMap<String, crate::v2::society::effects::PolitySocietyEffects> =
        BTreeMap::new();
    let mut get_soc_fx = |w: &WorldV2, pid: &str| -> crate::v2::society::effects::PolitySocietyEffects {
        cached_soc_fx
            .entry(pid.to_string())
            .or_insert_with(|| crate::v2::society::effects::authoritative_polity_effects(w, pid))
            .clone()
    };
    let camp_pids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .active_campaigns
        .keys()
        .cloned()
        .collect();
    for pl_id in camp_pids {
        let Some(mut camp) = world
            .governance
            .ground_warfare
            .active_campaigns
            .remove(&pl_id)
        else {
            continue;
        };

        // Verify hostility & target validity; any ceasefire exits cleanly via `conclude_ground_campaign`
        let cur_eff_def = crate::v2::occupation::effective_planet_defender(world, &pl_id);
        let still_hostile = if cur_eff_def.as_deref() == Some(camp.attacker_polity.as_str()) {
            false
        } else if camp.is_wild_attacker {
            world
                .governance
                .wild_factions
                .factions
                .get(&camp.attacker_polity)
                .is_none_or(|f| !f.purged)
        } else if camp.target_is_wild_enclave {
            world
                .governance
                .wild_factions
                .factions
                .get(&camp.defender_polity)
                .is_some_and(|f| !f.purged)
        } else if crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity) {
            cur_eff_def.as_deref() == Some(camp.defender_polity.as_str())
        } else {
            crate::v2::military::polities_at_war(world, &camp.attacker_polity, &camp.defender_polity)
        };
        if !still_hostile {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::Ceasefire,
            )?);
            continue;
        }

        // Read attacker units strictly from detached `camp.attacker_slices` (fallback to legacy fleet only for old saves!)
        let mut legacy_fleet_ships: Vec<ShipId> = Vec::new();
        let att_units: BTreeMap<String, i64> = if camp.uses_detached_slices {
            let mut m = BTreeMap::new();
            for sl in &camp.attacker_slices {
                if sl.heads > 0 {
                    *m.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
                }
            }
            m
        } else {
            legacy_fleet_ships = world
                .polities
                .get(&camp.attacker_polity)
                .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
                .filter(|f| f.system_id == camp.system_id && f.travel_days_left == 0)
                .map(|f| f.ship_ids.clone())
                .unwrap_or_default();
            if legacy_fleet_ships.is_empty() {
                notes.extend(conclude_ground_campaign(
                    world,
                    camp,
                    GroundCampaignExit::Ceasefire,
                )?);
                continue;
            }
            aggregate_fleet_ground_units_by_id(world, &legacy_fleet_ships)
        };

        let att_total_heads: i64 = att_units.values().sum();
        if att_total_heads <= 0 {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerDefeat,
            )?);
            continue;
        }

        // Resolve defender units from wild enclave, wild occupier garrison, or human garrison_slices
        let def_is_wild_occupier = !camp.target_is_wild_enclave
            && crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity);
        let (def_units, fort_lvl): (BTreeMap<String, i64>, u8) =
            if camp.target_is_wild_enclave {
                crate::v2::wild_factions::enclave_garrison_units_by_id(world, &camp.defender_polity)
            } else if def_is_wild_occupier {
                world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl_id)
                    .map(|pf| {
                        let m = pf
                            .wild_occupier_garrison
                            .iter()
                            .filter(|(_, &h)| h > 0)
                            .map(|(k, &h)| (k.as_str().to_string(), h))
                            .collect();
                        (m, pf.fort_level)
                    })
                    .unwrap_or_else(|| (BTreeMap::new(), 1))
            } else {
                let mut m = BTreeMap::new();
                let mut fort = 1u8;
                if let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl_id) {
                    fort = pf.fort_level;
                    for sl in &pf.garrison_slices {
                        if sl.heads > 0 {
                            *m.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
                        }
                    }
                }
                (m, fort)
            };

        // Record actively fighting branches into legacy telemetry bitmask (for built-in 21 branches)
        let mut round_branch_mask: u32 = 0;
        for (uid, &h) in att_units.iter().chain(def_units.iter()) {
            if h > 0 {
                if let Ok(k) = GroundUnitKind::parse_str(uid) {
                    round_branch_mask |= k.bit_mask();
                }
            }
        }
        world.governance.ground_warfare.branches_fought_mask |= round_branch_mask;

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

        // Apply defender supply/combat penalty after `blockade_starvation_days` of orbital blockade!
        let blockade_days = world
            .governance
            .occupation
            .blockade_days_by_planet
            .get(&pl_id)
            .copied()
            .unwrap_or(0);
        let starve_days = daily_cfg.blockade_starvation_days;
        let starved_mult_bp = daily_cfg.blockade_starved_def_mult_bp;
        let att_soc_fx = get_soc_fx(world, &camp.attacker_polity);
        let def_soc_fx = world
            .galaxy
            .planets
            .get(&pl_id)
            .and_then(|p| p.owner_polity.as_deref())
            .map(|pid| get_soc_fx(world, pid))
            .unwrap_or_default();
        let dread_res_w = crate::v2::society::effects::coupling_i64(
            world,
            "deference_orthodoxy_dread_resist_bp",
            1_400,
        );
        let att_mil_extra_bp: i128 = (10_000
            + crate::v2::society::effects::bp_delta(
                (att_soc_fx.mil_org_kpi_bp - 10_000)
                    + att_soc_fx.hooks.orthodoxy_convergence_bp / 2
                    + (att_soc_fx.theta_bp[1] - 5_000) / 2
                    + if att_soc_fx.has_task_command { 800 } else { 0 },
                dread_res_w,
            ))
        .clamp(8_500, 12_200) as i128;
        let def_soc_mult_bp: i128 = (10_000
            + crate::v2::society::effects::bp_delta(
                (def_soc_fx.mil_org_kpi_bp - 10_000)
                    + def_soc_fx.hooks.orthodoxy_convergence_bp / 2
                    + (def_soc_fx.theta_bp[1] - 5_000) / 2,
                dread_res_w,
            ))
        .clamp(8_500, 12_200) as i128;
        let defender_extra_mult_bp: i128 = if blockade_days >= starve_days {
            (starved_mult_bp * def_soc_mult_bp) / 10_000
        } else {
            def_soc_mult_bp
        };

        let att_fleet_sids: Vec<String> = world
            .polities
            .get(&camp.attacker_polity)
            .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
            .map(|f| f.ship_ids.clone())
            .unwrap_or_default();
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
        let att_vanguard = crate::v2::vanguard::collect_deployed_vanguard_for_fleet(
            world,
            &camp.attacker_polity,
            &att_fleet_sids,
        );
        let def_vanguard = crate::v2::vanguard::collect_deployed_vanguard_for_planet(
            world,
            &camp.defender_polity,
            &pl_id,
        );
        let def_peak_pen = def_units
            .keys()
            .filter_map(|id| lookup_ground_unit_def(&data, id))
            .map(|d| d.penetration + def_evo.pen_add)
            .max()
            .unwrap_or(120)
            .max(def_vanguard.peak_penetration);
        let att_peak_pen = att_units
            .keys()
            .filter_map(|id| lookup_ground_unit_def(&data, id))
            .map(|d| d.penetration + att_evo.pen_add)
            .max()
            .unwrap_or(120)
            .max(att_vanguard.peak_penetration);
        let v_addon = VanguardRoundAddon {
            att_evo: att_evo.clone(),
            def_evo: def_evo.clone(),
            att_vanguard: att_vanguard.clone(),
            def_vanguard: def_vanguard.clone(),
        };

        let outcome = resolve_front_round_with_vanguard(
            &data,
            world.try_luts(),
            &OpenFrontCombatInput {
                theater: camp.theater,
                vacuum_toxic: camp.vacuum_toxic,
                frontage_limit: camp.theater.default_frontage_limit_for_data(&data),
                defender_fort_level: fort_lvl,
                attacker_units: att_units,
                defender_units: def_units.clone(),
                attacker_doctrine: att_doc,
                defender_doctrine: def_doc,
                attacker_paladin_supplied: att_pal_ok,
                defender_paladin_supplied: def_pal_ok,
                attacker_extra_mult_bp: att_mil_extra_bp,
                defender_extra_mult_bp,
            },
            &v_addon,
            &mut camp.att_dmg_rem,
            &mut camp.def_dmg_rem,
        );
        // Track all engaged base & modded branches in stack-allocated 128-unit `UnitBitSet([u64; 2])`!
        merge_unit_bitsets(&mut camp.active_unit_bits, outcome.active_unit_bits);
        merge_unit_bitsets(
            &mut world.governance.ground_warfare.active_unit_bits,
            outcome.active_unit_bits,
        );

        let att_dead = if camp.uses_detached_slices {
            crate::v2::force_transfer::apply_losses_to_detached_slices_by_id(
                world,
                &mut camp.attacker_slices,
                &outcome.attacker_losses,
                true,
            )
        } else {
            deduct_fleet_embarked_casualties_by_id(world, &legacy_fleet_ships, &outcome.attacker_losses)
        };
        let def_dead = if camp.target_is_wild_enclave {
            crate::v2::wild_factions::deduct_enclave_garrison_losses_by_id(
                world,
                &camp.defender_polity,
                &outcome.defender_losses,
            )
        } else if def_is_wild_occupier {
            let mut wd = 0i64;
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&pl_id)
            {
                for (uid, &loss) in &outcome.defender_losses {
                    if let Ok(kind) = GroundUnitKind::parse_str(uid) {
                        if let Some(cur) = pf.wild_occupier_garrison.get_mut(&kind) {
                            let take = (*cur).min(loss);
                            *cur -= take;
                            wd += take;
                        }
                    }
                }
                pf.wild_occupier_garrison.retain(|_, v| *v > 0);
            }
            wd
        } else {
            deduct_planet_garrison_casualties(
                world,
                &camp.defender_polity,
                &pl_id,
                &outcome.defender_losses,
            )
        };
        camp.attacker_casualties += att_dead;
        camp.defender_casualties += def_dead;
        camp.days_elapsed += 1;

        if att_vanguard.count > 0 {
            notes.extend(crate::v2::vanguard::apply_vanguard_battle_round_outcome(
                world,
                &camp.attacker_polity,
                None,
                &att_fleet_sids,
                def_peak_pen,
                def_evo.armor_bypass_bp,
                outcome.defender_engaged_power,
                def_dead,
                false,
            ));
        }
        if def_vanguard.count > 0 {
            notes.extend(crate::v2::vanguard::apply_vanguard_battle_round_outcome(
                world,
                &camp.defender_polity,
                Some(&pl_id),
                &[],
                att_peak_pen,
                att_evo.armor_bypass_bp,
                outcome.attacker_engaged_power,
                att_dead,
                false,
            ));
        }

        let att_remaining: i64 = if camp.uses_detached_slices {
            camp.attacker_slices.iter().map(|s| s.heads).sum()
        } else {
            att_total_heads.saturating_sub(att_dead)
        };
        let att_vanguard_alive = crate::v2::vanguard::collect_deployed_vanguard_for_fleet(
            world,
            &camp.attacker_polity,
            &att_fleet_sids,
        )
        .count;
        let def_remaining: i64 = def_units.values().sum::<i64>().saturating_sub(def_dead);

        let unc_div = daily_cfg.uncontested_progress_power_div;
        let unc_min = daily_cfg.uncontested_progress_min_bp;
        let unc_max = daily_cfg.uncontested_progress_max_bp;
        let con_scale = daily_cfg.contested_progress_scale_bp;
        let con_min = daily_cfg.contested_progress_min_bp;
        let con_max = daily_cfg.contested_progress_max_bp;
        let timeout_days = daily_cfg.campaign_timeout_days;

        if (att_remaining > 0 || att_vanguard_alive > 0) && outcome.attacker_control_power > 0 {
            if def_remaining <= 0 {
                let ctrl_step = (outcome.attacker_control_power / unc_div).clamp(unc_min, unc_max) as u32;
                camp.occupation_progress_bp =
                    camp.occupation_progress_bp.saturating_add(ctrl_step).min(10_000);
            } else if outcome.attacker_engaged_power > outcome.defender_engaged_power {
                let adv_bp = round_div_i128(
                    (outcome.attacker_engaged_power - outcome.defender_engaged_power) * con_scale,
                    (outcome.attacker_engaged_power + outcome.defender_engaged_power).max(1),
                )
                .clamp(con_min, con_max) as u32;
                camp.occupation_progress_bp =
                    camp.occupation_progress_bp.saturating_add(adv_bp).min(10_000);
            }
        }

        // Unified single-exit terminal evaluation
        if att_remaining <= 0 && att_vanguard_alive == 0 {
            crate::v2::vanguard::record_crisis_battle_xp(world, &camp.attacker_polity, 1);
            crate::v2::vanguard::record_crisis_battle_xp(world, &camp.defender_polity, 1);
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerDefeat,
            )?);
        } else if camp.occupation_progress_bp >= 10_000 {
            crate::v2::vanguard::record_crisis_battle_xp(world, &camp.attacker_polity, 1);
            crate::v2::vanguard::record_crisis_battle_xp(world, &camp.defender_polity, 1);
            if att_vanguard_alive > 0 {
                let _ = crate::v2::vanguard::apply_vanguard_battle_round_outcome(
                    world,
                    &camp.attacker_polity,
                    None,
                    &att_fleet_sids,
                    0,
                    0,
                    0,
                    0,
                    true,
                );
            }
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerVictory,
            )?);
        } else if camp.days_elapsed >= timeout_days {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::Timeout,
            )?);
        } else {
            world
                .governance
                .ground_warfare
                .active_campaigns
                .insert(pl_id, camp);
        }
    }

    Ok(notes)
}

/// Monthly ground force upkeep, `GenePaladin` bio-stabilizer supply settlement (100% SFC conserved),
/// orphaned occupier repatriation, and monthly AI `InvasionTask` refresh!
pub fn settle_ground_warfare_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    // Repatriate any foreign occupier slices left on peace-returned planets (0 drift!)
    repatriate_orphaned_occupier_garrisons(world, None);

    let data = world_data_arc(world);
    let mut upkeep_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();
    let mut paladins_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();

    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        let Some(owner) = pf.surface_controller.clone().or_else(|| {
            world
                .galaxy
                .planets
                .get(pl_id)
                .and_then(|p| p.owner_polity.clone())
        }) else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(&owner) {
            continue;
        }
        for sl in &pf.garrison_slices {
            let upkeep_per_100 = lookup_ground_unit_def(&data, sl.canonical_unit_id())
                .map(|d| d.monthly_upkeep_mcr_per_100)
                .unwrap_or(200);
            let cost = ((sl.heads as i128 * upkeep_per_100 as i128) / 100) as i64;
            *upkeep_by_polity.entry(owner.clone()).or_insert(0) += cost;
            if sl.canonical_unit_id() == "gene_paladin" {
                *paladins_by_polity.entry(owner.clone()).or_insert(0) += sl.heads;
            }
        }
    }
    for (sid, slices) in &world.governance.ground_warfare.ship_ground_slices {
        let Some(OwnerId::Polity(owner)) = world.assets.ships.get(sid).map(|s| s.owner.clone())
        else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(&owner) {
            continue;
        }
        for sl in slices {
            let upkeep_per_100 = lookup_ground_unit_def(&data, sl.canonical_unit_id())
                .map(|d| d.monthly_upkeep_mcr_per_100)
                .unwrap_or(200);
            let cost = ((sl.heads as i128 * upkeep_per_100 as i128) / 100) as i64;
            *upkeep_by_polity.entry(owner.clone()).or_insert(0) += cost;
            if sl.canonical_unit_id() == "gene_paladin" {
                *paladins_by_polity.entry(owner.clone()).or_insert(0) += sl.heads;
            }
        }
    }

    for (pid, due_mcr) in upkeep_by_polity {
        if world.polities.get(&pid).is_none_or(|p| p.defeated) || due_mcr <= 0 {
            continue;
        }
        let pol_acc = AccountId::Polity(pid.clone());
        let treas_bal = world.ledger.balance(&pol_acc).max(Milli::ZERO).raw();
        let upkeep_out = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/boarding_and_ground.lua",
            "evaluate_ground_month_upkeep",
            &serde_json::json!({
                "due_milli": due_mcr,
                "treasury_balance_milli": treas_bal,
            }),
        )
        .unwrap_or_else(|_| {
            let p = due_mcr.min(treas_bal).max(0);
            serde_json::json!({
                "pay_milli": p,
                "paladin_supplied": p * 100 >= due_mcr * 85,
            })
        });
        let pay = Milli(
            upkeep_out
                .get("pay_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or_else(|| due_mcr.min(treas_bal).max(0))
                .clamp(0, treas_bal),
        );
        let fully_paid = upkeep_out
            .get("paladin_supplied")
            .and_then(|v| v.as_bool())
            .unwrap_or(pay.raw() * 100 >= due_mcr * 85);
        if pay > Milli::ZERO {
            world.ledger.transfer(
                pol_acc,
                AccountId::Households(pid.clone()),
                pay,
                "常备陆战军团与基因禁卫月度维护薪饷",
                None,
            )?;
            if let Some(p) = world.polities.get_mut(&pid) {
                p.last_monthly_expense += pay;
            }
        }
        if paladins_by_polity.get(&pid).copied().unwrap_or(0) > 0 {
            world
                .governance
                .ground_warfare
                .paladin_supply_ok
                .insert(pid, fully_paid);
        }
    }

    // Refresh persistent AI InvasionTasks right before `ai::plan_month_ai` reads them!
    let ai_pids: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| {
            !p.defeated
                && matches!(p.controller, ControllerKind::Ai { .. })
                && !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
        })
        .map(|p| p.id.clone())
        .collect();
    for pid in ai_pids {
        refresh_ai_invasion_tasks_for_polity(world, &pid);
    }

    Ok(Vec::new())
}

// ============================= 8b. Persistent Event-Driven AI InvasionTask =============================

/// Returns true if `polity_id` currently has an active planetary campaign against `enemy_polity`
/// OR a persistent `AiInvasionTask` in `Transit` / `SuppressOrbit` / `Land` that is `< 90` days old.
/// Protects active ground invasions from premature AI white-peace (`06_final_design.md §3.3`)!
pub fn polity_has_active_invasion_lock(
    world: &WorldV2,
    polity_id: &str,
    enemy_polity: &str,
) -> bool {
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .values()
        .any(|c| c.attacker_polity == polity_id && c.defender_polity == enemy_polity)
    {
        return true;
    }
    let lock_days = GroundWarfareDailyCfg::from_world(world).ai_invasion_lock_days;
    world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id)
        .is_some_and(|tasks| {
            tasks.iter().any(|t| {
                t.defender_polity == enemy_polity
                    && matches!(
                        t.stage,
                        AiInvasionTaskStage::Transit
                            | AiInvasionTaskStage::SuppressOrbit
                            | AiInvasionTaskStage::Land
                    )
                    && world.clock.day.saturating_sub(t.stage_started_day) < lock_days
            })
        })
}

/// Returns true if `fleet_id` is currently dedicated to an active `AiInvasionTask` (locked until `Land` handoff!).
pub fn fleet_is_locked_to_invasion_task(
    world: &WorldV2,
    polity_id: &str,
    fleet_id: &str,
) -> bool {
    world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id)
        .is_some_and(|tasks| {
            tasks.iter().any(|t| {
                t.assigned_fleet_id.as_deref() == Some(fleet_id)
                    && !matches!(
                        t.stage,
                        AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
                    )
            })
        })
}

fn planet_total_standing_garrison(world: &WorldV2, planet_id: &str) -> i64 {
    world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| pf.garrison_slices.iter().map(|s| s.heads.max(0)).sum())
        .unwrap_or(0)
}

fn polity_total_standing_garrison(world: &WorldV2, polity_id: &str) -> i64 {
    let mut sum = 0i64;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(polity_id)
            && matches!(pl.stage, ColonizationStage::Operational)
            && world
                .governance
                .ground_warfare
                .planet_forces
                .get(&pl.id)
                .and_then(|pf| pf.surface_controller.as_ref())
                .is_none()
        {
            sum += planet_total_standing_garrison(world, &pl.id);
        }
    }
    sum
}

/// Choose a theater-counter human branch tailored to a target planet & enemy (multi-branch combined arms!).
fn choose_ai_branch_for_target(
    world: &WorldV2,
    _polity_id: &str,
    target_planet_id: Option<&str>,
    defender_polity: Option<&str>,
    existing_by_kind: &BTreeMap<GroundUnitKind, i64>,
    bal: Milli,
    can_train_paladin: bool,
) -> GroundUnitKind {
    let (th, vt) = target_planet_id
        .and_then(|pid| world.galaxy.planets.get(pid))
        .map(|pl| resolve_planet_theater_with_data(world.data(), pl))
        .unwrap_or((CombatTheater::UrbanMetropolis, false));
    let facing_entropy = defender_polity == Some("inversewake_covenant");
    let paladins = existing_by_kind
        .get(&GroundUnitKind::GenePaladin)
        .copied()
        .unwrap_or(0);
    if facing_entropy && can_train_paladin && bal >= Milli::from_int(2_200) && paladins < 200 {
        return GroundUnitKind::GenePaladin;
    }
    if vt || matches!(th, CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic) {
        let rangers = existing_by_kind
            .get(&GroundUnitKind::ExoHazmatRanger)
            .copied()
            .unwrap_or(0);
        if rangers < 2_000 {
            return GroundUnitKind::ExoHazmatRanger;
        }
    }
    match th {
        CombatTheater::SubterraneanCavern => {
            let sappers = existing_by_kind
                .get(&GroundUnitKind::SubterraneanSapper)
                .copied()
                .unwrap_or(0);
            if sappers < 2_000 {
                GroundUnitKind::SubterraneanSapper
            } else {
                GroundUnitKind::VoidBreacher
            }
        }
        CombatTheater::OpenPlainsArid => {
            let armor = existing_by_kind
                .get(&GroundUnitKind::MechanizedArmor)
                .copied()
                .unwrap_or(0);
            let arty = existing_by_kind
                .get(&GroundUnitKind::SiegeArtillery)
                .copied()
                .unwrap_or(0);
            let line = existing_by_kind
                .get(&GroundUnitKind::LineInfantry)
                .copied()
                .unwrap_or(0);
            if line < 1_000 {
                GroundUnitKind::LineInfantry
            } else if armor <= arty {
                GroundUnitKind::MechanizedArmor
            } else {
                GroundUnitKind::SiegeArtillery
            }
        }
        CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic => {
            GroundUnitKind::ExoHazmatRanger
        }
        CombatTheater::UrbanMetropolis | CombatTheater::ShipCorridorZeroG => {
            let breachers = existing_by_kind
                .get(&GroundUnitKind::VoidBreacher)
                .copied()
                .unwrap_or(0);
            let line = existing_by_kind
                .get(&GroundUnitKind::LineInfantry)
                .copied()
                .unwrap_or(0);
            if breachers < 1_500 {
                GroundUnitKind::VoidBreacher
            } else if line < 2_000 {
                GroundUnitKind::LineInfantry
            } else {
                GroundUnitKind::SubterraneanSapper
            }
        }
    }
}

#[inline]
fn effective_planet_defender_ref<'a>(world: &'a WorldV2, planet_id: &str) -> Option<&'a str> {
    if let Some(sc) = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .and_then(|pf| pf.surface_controller.as_deref())
    {
        return Some(sc);
    }
    world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|pl| pl.owner_polity.as_deref())
}

#[inline]
fn is_eligible_ai_ground_polity(world: &WorldV2, pid: &str) -> bool {
    world.polities.get(pid).is_some_and(|p| {
        !p.defeated
            && matches!(p.controller, ControllerKind::Ai { .. })
            && !crate::v2::wild_factions::is_non_civilized_polity(pid)
    })
}

/// Fast zero-allocation pre-check: returns `true` iff `plan_ai_daily_ground_invasions` has at least
/// one eligible active AI polity to process today.
pub(crate) fn has_any_daily_ground_invasion_candidates(world: &WorldV2) -> bool {
    if world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .keys()
        .any(|pid| is_eligible_ai_ground_polity(world, pid))
    {
        return true;
    }
    for (pid, pol) in &world.polities {
        if pol.defeated
            || !matches!(pol.controller, ControllerKind::Ai { .. })
            || crate::v2::wild_factions::is_non_civilized_polity(pid)
        {
            continue;
        }
        if pol.diplomacy.iter().any(|(oid, d)| {
            oid != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                && matches!(d, crate::v2::types::DiplomaticState::War { .. })
        }) {
            return true;
        }
    }
    for sys in world.galaxy.systems.values() {
        if let Some(ref ctrl) = sys.orbital_control_by {
            if ctrl != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                && is_eligible_ai_ground_polity(world, ctrl)
            {
                return true;
            }
        }
    }
    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        if pf.surface_controller.is_some() {
            if let Some(owner) = world
                .galaxy
                .planets
                .get(pl_id)
                .and_then(|p| p.owner_polity.as_deref())
            {
                if is_eligible_ai_ground_polity(world, owner) {
                    return true;
                }
            }
        }
    }
    false
}

struct OpPlanetEntry<'a> {
    planet_id: &'a str,
    system_id: &'a str,
    owner_polity: Option<&'a str>,
    eff_def: &'a str,
    is_wild_def: bool,
    def_heads: i64,
    orb_ctrl_polity: Option<&'a str>,
    starbase_hp: Option<i64>,
}

/// Lazy, borrowed (`&'a str`) per-day read index for `plan_ai_daily_ground_invasions`.
/// Avoids building planet tables, galaxy-wide orbital warship maps, wild occupation counts, or
/// per-polity fleet stats on days where they are never queried!
struct DailyGroundInvasionIndex<'a> {
    has_ground_slices: bool,
    has_ship_cohorts: bool,
    standing_and_pickup: Option<(BTreeMap<&'a str, i64>, BTreeMap<&'a str, &'a str>)>,
    op_planets: Option<Vec<OpPlanetEntry<'a>>>,
    orbit_warship_polities_by_sys: Option<BTreeMap<&'a str, Vec<&'a str>>>,
    wild_occupied_counts: Option<BTreeMap<PolityId, usize>>,
    royal_fleet_stats: BTreeMap<&'a str, (BTreeMap<&'a str, (i64, usize)>, usize)>,
}

impl<'a> DailyGroundInvasionIndex<'a> {
    fn new(world: &'a WorldV2) -> Self {
        Self {
            has_ground_slices: !world.governance.ground_warfare.ship_ground_slices.is_empty(),
            has_ship_cohorts: !world.assets.ship_cohorts.is_empty(),
            standing_and_pickup: None,
            op_planets: None,
            orbit_warship_polities_by_sys: None,
            wild_occupied_counts: None,
            royal_fleet_stats: BTreeMap::new(),
        }
    }

    fn ensure_standing_and_pickup(&mut self, world: &'a WorldV2) {
        if self.standing_and_pickup.is_some() {
            return;
        }
        let mut polity_standing_garrison: BTreeMap<&'a str, i64> = BTreeMap::new();
        let mut polity_first_pickup_sys: BTreeMap<&'a str, &'a str> = BTreeMap::new();
        for pl in world.galaxy.planets.values() {
            if !matches!(pl.stage, ColonizationStage::Operational) {
                continue;
            }
            let Some(owner) = pl.owner_polity.as_deref() else {
                continue;
            };
            let pf = world.governance.ground_warfare.planet_forces.get(&pl.id);
            if pf.and_then(|p| p.surface_controller.as_ref()).is_some() {
                continue;
            }
            let garrison_sum: i64 = pf
                .map(|p| p.garrison_slices.iter().map(|s| s.heads.max(0)).sum())
                .unwrap_or(0);
            *polity_standing_garrison.entry(owner).or_insert(0) += garrison_sum;
            if garrison_sum >= 400 {
                polity_first_pickup_sys
                    .entry(owner)
                    .or_insert(pl.system_id.as_str());
            }
        }
        self.standing_and_pickup = Some((polity_standing_garrison, polity_first_pickup_sys));
    }

    fn standing_garrison(&mut self, world: &'a WorldV2, polity_id: &str) -> i64 {
        self.ensure_standing_and_pickup(world);
        self.standing_and_pickup
            .as_ref()
            .and_then(|(m, _)| m.get(polity_id).copied())
            .unwrap_or(0)
    }

    fn first_pickup_sys(&mut self, world: &'a WorldV2, polity_id: &str) -> Option<&'a str> {
        self.ensure_standing_and_pickup(world);
        self.standing_and_pickup
            .as_ref()
            .and_then(|(_, m)| m.get(polity_id).copied())
    }

    fn op_planets(&mut self, world: &'a WorldV2) -> &[OpPlanetEntry<'a>] {
        if self.op_planets.is_none() {
            let mut entries: Vec<OpPlanetEntry<'a>> = Vec::new();
            for pl in world.galaxy.planets.values() {
                if !matches!(pl.stage, ColonizationStage::Operational) {
                    continue;
                }
                let Some(eff_def) = effective_planet_defender_ref(world, &pl.id) else {
                    continue;
                };
                if eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                    continue;
                }
                let pf = world.governance.ground_warfare.planet_forces.get(&pl.id);
                let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(eff_def);
                let def_heads = if is_wild_def {
                    pf.map(|p| p.wild_occupier_garrison.values().sum::<i64>())
                        .unwrap_or(0)
                } else {
                    pf.map(|p| p.garrison_slices.iter().map(|s| s.heads.max(0)).sum())
                        .unwrap_or(0)
                };
                let (orb_ctrl_polity, starbase_hp) = world
                    .galaxy
                    .systems
                    .get(&pl.system_id)
                    .map(|s| (s.orbital_control_by.as_deref(), Some(s.starbase_hp)))
                    .unwrap_or((None, None));
                entries.push(OpPlanetEntry {
                    planet_id: pl.id.as_str(),
                    system_id: pl.system_id.as_str(),
                    owner_polity: pl.owner_polity.as_deref(),
                    eff_def,
                    is_wild_def,
                    def_heads,
                    orb_ctrl_polity,
                    starbase_hp,
                });
            }
            self.op_planets = Some(entries);
        }
        self.op_planets.as_deref().unwrap_or(&[])
    }

    fn ensure_polity_fleet_stats(&mut self, world: &'a WorldV2, polity_id: &'a str) {
        if self.royal_fleet_stats.contains_key(polity_id) {
            return;
        }
        let mut royal_map: BTreeMap<&'a str, (i64, usize)> = BTreeMap::new();
        let mut total_warships = 0usize;
        if let Some(pol) = world.polities.get(polity_id) {
            for flt in pol.fleets.values() {
                if flt.owner_house.is_some() || flt.ship_ids.is_empty() {
                    continue;
                }
                let mut warships = 0usize;
                let mut embarked = 0i64;
                for sid in &flt.ship_ids {
                    let Some(ship) = world.assets.ships.get(sid) else {
                        continue;
                    };
                    if ship.hp_milli <= 0 {
                        continue;
                    }
                    if crate::v2::military::is_warship(ship.specs.hull_class) {
                        warships += 1;
                    }
                    if self.has_ground_slices || self.has_ship_cohorts {
                        embarked += ship_embarked_heads_fast(
                            world,
                            sid,
                            self.has_ground_slices,
                            self.has_ship_cohorts,
                        );
                    }
                }
                total_warships += warships;
                royal_map.insert(flt.id.as_str(), (embarked, warships));
            }
        }
        self.royal_fleet_stats
            .insert(polity_id, (royal_map, total_warships));
    }

    fn fleet_embarked_cached(&self, world: &WorldV2, polity_id: &str, fleet: &crate::v2::types::FleetV2) -> i64 {
        if let Some((map, _)) = self.royal_fleet_stats.get(polity_id) {
            if let Some(&(emb, _)) = map.get(fleet.id.as_str()) {
                return emb;
            }
        }
        if !self.has_ground_slices && !self.has_ship_cohorts {
            return 0;
        }
        let mut total = 0i64;
        for sid in &fleet.ship_ids {
            if world.assets.ships.get(sid).is_none_or(|s| s.hp_milli <= 0) {
                continue;
            }
            total += ship_embarked_heads_fast(
                world,
                sid,
                self.has_ground_slices,
                self.has_ship_cohorts,
            );
        }
        total
    }

    fn wild_occupied_count(&mut self, world: &'a WorldV2, wf_pid: &str) -> usize {
        if self.wild_occupied_counts.is_none() {
            let counts = if world.governance.wild_factions.awakened {
                crate::v2::wild_factions::count_all_wild_occupied_planets(world)
            } else {
                BTreeMap::new()
            };
            self.wild_occupied_counts = Some(counts);
        }
        self.wild_occupied_counts
            .as_ref()
            .and_then(|m| m.get(wf_pid).copied())
            .unwrap_or(0)
    }

    fn has_hostile_warships_in_orbit(
        &mut self,
        world: &'a WorldV2,
        attacker_polity: &str,
        defender_polity: &str,
        system_id: &str,
    ) -> bool {
        if self.orbit_warship_polities_by_sys.is_none() {
            let mut map: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
            for (pid, pol) in &world.polities {
                let cached_royal = self.royal_fleet_stats.get(pid.as_str());
                for flt in pol.fleets.values() {
                    if flt.travel_days_left != 0 || flt.ship_ids.is_empty() {
                        continue;
                    }
                    let has_alive_warship = if flt.owner_house.is_none() {
                        if let Some((rmap, _)) = cached_royal {
                            rmap.get(flt.id.as_str()).is_some_and(|&(_, ws)| ws > 0)
                        } else {
                            flt.ship_ids.iter().any(|sid| {
                                world.assets.ships.get(sid).is_some_and(|s| {
                                    s.hp_milli > 0
                                        && crate::v2::military::is_warship(s.specs.hull_class)
                                })
                            })
                        }
                    } else {
                        flt.ship_ids.iter().any(|sid| {
                            world.assets.ships.get(sid).is_some_and(|s| {
                                s.hp_milli > 0
                                    && crate::v2::military::is_warship(s.specs.hull_class)
                            })
                        })
                    };
                    if has_alive_warship {
                        let entry = map.entry(flt.system_id.as_str()).or_default();
                        if entry.last().copied() != Some(pid.as_str()) {
                            entry.push(pid.as_str());
                        }
                    }
                }
            }
            self.orbit_warship_polities_by_sys = Some(map);
        }
        let Some(polities_in_sys) = self
            .orbit_warship_polities_by_sys
            .as_ref()
            .and_then(|m| m.get(system_id))
        else {
            return false;
        };
        for &other_pid in polities_in_sys {
            if other_pid == attacker_polity {
                continue;
            }
            if other_pid == defender_polity
                || crate::v2::military::polities_at_war(world, attacker_polity, other_pid)
            {
                return true;
            }
        }
        false
    }
}

fn can_orbit_land_now_indexed<'a>(
    world: &'a WorldV2,
    idx: &mut DailyGroundInvasionIndex<'a>,
    attacker_polity: &str,
    planet_id: &str,
    eff_def: &str,
    sys_id: &str,
) -> bool {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    let target_is_wild_enclave = is_active_wild_enclave_planet(world, planet_id, eff_def);
    let pl_legal_owner = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.owner_polity.as_deref());
    let is_liberation = !target_is_wild_enclave
        && pl_legal_owner.is_some_and(|legal| {
            legal == attacker_polity
                || (legal != eff_def
                    && !crate::v2::military::polities_at_war(world, attacker_polity, legal))
        });
    let own_starbase_intact = is_liberation
        && sys.owner_polity.as_deref() == Some(attacker_polity)
        && sys.orbital_control_by.is_none()
        && sys
            .occupied_by
            .as_deref()
            .is_none_or(|occ| occ == eff_def && occ != crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
    let orbit_ok = sys.orbital_control_by.as_deref() == Some(attacker_polity)
        || sys.occupied_by.as_deref() == Some(attacker_polity)
        || sys.starbase_hp <= 0
        || target_is_wild_enclave
        || own_starbase_intact;
    orbit_ok && !idx.has_hostile_warships_in_orbit(world, attacker_polity, eff_def, sys_id)
}

fn can_orbit_land_now(
    world: &WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    eff_def: &str,
    sys_id: &str,
) -> bool {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    let target_is_wild_enclave = is_active_wild_enclave_planet(world, planet_id, eff_def);
    let pl_legal_owner = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.owner_polity.as_deref());
    let is_liberation = !target_is_wild_enclave
        && pl_legal_owner.is_some_and(|legal| {
            legal == attacker_polity
                || (legal != eff_def
                    && !crate::v2::military::polities_at_war(world, attacker_polity, legal))
        });
    let own_starbase_intact = is_liberation
        && sys.owner_polity.as_deref() == Some(attacker_polity)
        && sys.orbital_control_by.is_none()
        && sys
            .occupied_by
            .as_deref()
            .is_none_or(|occ| occ == eff_def && occ != crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
    let orbit_ok = sys.orbital_control_by.as_deref() == Some(attacker_polity)
        || sys.occupied_by.as_deref() == Some(attacker_polity)
        || sys.starbase_hp <= 0
        || target_is_wild_enclave
        || own_starbase_intact;
    orbit_ok && !has_hostile_warships_in_orbit(world, attacker_polity, eff_def, sys_id)
}

/// Select the highest-priority royal fleet for an `AiInvasionTask`, excluding fleets locked to other tasks.
fn select_royal_fleet_for_task_with_stats(
    world: &WorldV2,
    polity_id: &str,
    target_sys_id: &str,
    excluded_fleets: &BTreeSet<FleetId>,
    fleet_stats: Option<&BTreeMap<&str, (i64, usize)>>,
) -> Option<FleetId> {
    let pol = world.polities.get(polity_id)?;
    let mut best: Option<(u8, i64, usize, FleetId)> = None;
    for flt in pol.fleets.values() {
        if flt.owner_house.is_some()
            || flt.ship_ids.is_empty()
            || excluded_fleets.contains(&flt.id)
        {
            continue;
        }
        let (embarked, warships) = if let Some(&(emb, ws)) =
            fleet_stats.and_then(|m| m.get(flt.id.as_str()))
        {
            (emb, ws)
        } else {
            let ws = flt
                .ship_ids
                .iter()
                .filter(|sid| {
                    world.assets.ships.get(*sid).is_some_and(|s| {
                        s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                    })
                })
                .count();
            if ws == 0 {
                continue;
            }
            (fleet_embarked_heads_readonly(world, &flt.ship_ids), ws)
        };
        if warships == 0 {
            continue;
        }
        let in_target = flt.system_id == target_sys_id && flt.travel_days_left == 0;
        let tier = if in_target && embarked >= 400 {
            4u8
        } else if embarked >= 400 {
            3u8
        } else if flt.system_id == pol.capital_system_id && flt.travel_days_left == 0 {
            2u8
        } else {
            1u8
        };
        let cand = (tier, embarked, warships, flt.id.clone());
        let better = match &best {
            None => true,
            Some(prev) => {
                (cand.0, cand.1, cand.2) > (prev.0, prev.1, prev.2)
                    || ((cand.0, cand.1, cand.2) == (prev.0, prev.1, prev.2) && cand.3 < prev.3)
            }
        };
        if better {
            best = Some(cand);
        }
    }
    best.map(|b| b.3)
}

/// Maintain up to 2 persistent `AiInvasionTask`s per AI polity:
/// - Slot 1: Active war conquest target OR own wild-/enemy-occupied colony liberation target;
/// - Slot 2: Hostile / raiding Wild Faction enclave purge target.
fn target_planet_defender_heads(world: &WorldV2, pl_id: &str, eff_def: &str) -> i64 {
    if is_active_wild_enclave_planet(world, pl_id, eff_def) {
        crate::v2::wild_factions::enclave_garrison_units(world, eff_def)
            .0
            .values()
            .sum()
    } else if crate::v2::wild_factions::is_wild_faction_polity(eff_def) {
        world
            .governance
            .ground_warfare
            .planet_forces
            .get(pl_id)
            .map(|pf| pf.wild_occupier_garrison.values().sum())
            .unwrap_or(0)
    } else {
        planet_total_standing_garrison(world, pl_id)
    }
}

fn required_ai_landing_heads(world: &WorldV2, pl_id: &str, eff_def: &str) -> i64 {
    let def_heads = target_planet_defender_heads(world, pl_id, eff_def);
    if def_heads <= 0 {
        return 400;
    }
    let fort = world
        .governance
        .ground_warfare
        .planet_forces
        .get(pl_id)
        .map(|pf| pf.fort_level)
        .unwrap_or(1);
    let b_days = world
        .governance
        .occupation
        .blockade_days_by_planet
        .get(pl_id)
        .copied()
        .unwrap_or(0);
    if fort == 0 || b_days >= 60 {
        ((def_heads * 9) / 10).clamp(1_000, 6_500)
    } else {
        ((def_heads * 11) / 10).clamp(1_600, 7_500)
    }
}

pub(crate) struct PlannedInvasionTaskUpdate {
    polity_id: PolityId,
    tasks: Vec<AiInvasionTask>,
    /// Indices inside `tasks` that need `world.ids.alloc("itask")` on deterministic commit.
    alloc_indices: Vec<usize>,
}

/// Read-only output of `plan_ai_daily_ground_invasions(&WorldV2)` so daily ground-invasion AI
/// executes concurrently inside `daily_pool::daily_par_map` and commits deterministically on the main thread.
pub(crate) struct DailyGroundInvasionPlan {
    task_updates: Vec<PlannedInvasionTaskUpdate>,
    /// `(system_id, stance, force_overwrite)` replayed in exact loop order.
    orbital_stance_updates: Vec<(SystemId, OrbitalStance, bool)>,
    cmds: Vec<(Seat, SeatCommand)>,
}

fn plan_refresh_ai_invasion_tasks_for_polity<'a>(
    world: &'a WorldV2,
    polity_id: &'a str,
    mut idx: Option<&mut DailyGroundInvasionIndex<'a>>,
) -> Option<PlannedInvasionTaskUpdate> {
    let is_eligible_ai = world.polities.get(polity_id).map(|p| {
        !p.defeated
            && matches!(p.controller, ControllerKind::Ai { .. })
            && !crate::v2::wild_factions::is_non_civilized_polity(polity_id)
    })?;
    if !is_eligible_ai {
        return Some(PlannedInvasionTaskUpdate {
            polity_id: polity_id.to_string(),
            tasks: Vec::new(),
            alloc_indices: Vec::new(),
        });
    }

    let now_day = world.clock.day;
    let standing = match idx.as_deref_mut() {
        Some(i) => i.standing_garrison(world, polity_id),
        None => polity_total_standing_garrison(world, polity_id),
    };
    if let Some(i) = idx.as_deref_mut() {
        i.ensure_polity_fleet_stats(world, polity_id);
    }
    let mut tasks = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id)
        .cloned()
        .unwrap_or_default();

    // 1. Validate & advance existing tasks
    let mut retained: Vec<AiInvasionTask> = Vec::new();
    let mut alloc_indices: Vec<usize> = Vec::new();
    let mut locked_fleets: BTreeSet<FleetId> = BTreeSet::new();

    for mut task in tasks.drain(..) {
        if task.stage == AiInvasionTaskStage::Release || task.failed_attempts >= 2 {
            continue;
        }
        let Some(cur_def) = effective_planet_defender_ref(world, &task.target_planet_id) else {
            continue;
        };
        if cur_def == polity_id || cur_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            continue;
        }
        if task.is_wild_crusade {
            if world
                .governance
                .wild_factions
                .factions
                .get(cur_def)
                .is_none_or(|f| f.purged)
            {
                continue;
            }
        } else if task.is_liberation {
            if task.defender_polity != cur_def {
                task.defender_polity = cur_def.to_string();
            }
        } else if !crate::v2::military::polities_at_war(world, polity_id, cur_def) {
            continue;
        } else if task.defender_polity != cur_def {
            task.defender_polity = cur_def.to_string();
        }

        let fleet_stats = idx
            .as_deref()
            .and_then(|i| i.royal_fleet_stats.get(polity_id).map(|(m, _)| m));

        // Validate assigned fleet still exists & has alive warships
        if let Some(ref fid) = task.assigned_fleet_id {
            let valid_fleet = if let Some(stats) = fleet_stats {
                stats.get(fid.as_str()).is_some_and(|&(_, ws)| ws > 0)
            } else {
                world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fleets.get(fid))
                    .is_some_and(|f| {
                        f.owner_house.is_none()
                            && f.ship_ids.iter().any(|sid| {
                                world.assets.ships.get(sid).is_some_and(|s| {
                                    s.hp_milli > 0
                                        && crate::v2::military::is_warship(s.specs.hull_class)
                                })
                            })
                    })
            };
            if !valid_fleet {
                task.assigned_fleet_id = None;
                if matches!(
                    task.stage,
                    AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
                ) {
                    task.stage = AiInvasionTaskStage::Embark;
                    task.stage_started_day = now_day;
                }
            }
        }

        // Check active campaign handoff first
        if world
            .governance
            .ground_warfare
            .active_campaigns
            .get(&task.target_planet_id)
            .is_some_and(|c| c.attacker_polity == polity_id)
        {
            task.stage = AiInvasionTaskStage::Land;
            retained.push(task);
            continue;
        }

        // Timeout handling (Assemble/Recruit/Embark 90d; Transit/SuppressOrbit 120d)
        let age = now_day.saturating_sub(task.stage_started_day);
        if matches!(
            task.stage,
            AiInvasionTaskStage::Recruit | AiInvasionTaskStage::Embark
        ) && age > 90
        {
            task.failed_attempts = task.failed_attempts.saturating_add(1);
            if task.failed_attempts >= 2 {
                continue;
            }
            task.stage_started_day = now_day;
            task.assigned_fleet_id = None;
        } else if matches!(
            task.stage,
            AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
        ) && age > 120
        {
            task.failed_attempts = task.failed_attempts.saturating_add(1);
            if task.failed_attempts >= 2 {
                continue;
            }
            task.stage = AiInvasionTaskStage::Embark;
            task.stage_started_day = now_day;
        }

        // Assign royal fleet once troops exist or fleet already carries embarked ground units
        if task.assigned_fleet_id.is_none() {
            if let Some(fid) = select_royal_fleet_for_task_with_stats(
                world,
                polity_id,
                &task.target_system_id,
                &locked_fleets,
                fleet_stats,
            ) {
                let flt_emb = if let Some(stats) = fleet_stats {
                    stats.get(fid.as_str()).map(|&(emb, _)| emb).unwrap_or(0)
                } else {
                    world
                        .polities
                        .get(polity_id)
                        .and_then(|p| p.fleets.get(&fid))
                        .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                        .unwrap_or(0)
                };
                if flt_emb >= 400 || standing >= 400 {
                    task.assigned_fleet_id = Some(fid);
                }
            }
        }

        // Recompute stage from live fleet/troop state (assemble sufficient mass before launching!)
        let req_heads = required_ai_landing_heads(world, &task.target_planet_id, cur_def);
        let next_stage = if let Some(ref fid) = task.assigned_fleet_id {
            let (emb, at_target) = world
                .polities
                .get(polity_id)
                .and_then(|p| p.fleets.get(fid))
                .map(|f| {
                    let e = fleet_stats
                        .and_then(|m| m.get(fid.as_str()))
                        .map(|&(emb, _)| emb)
                        .unwrap_or_else(|| fleet_embarked_heads_readonly(world, &f.ship_ids));
                    (
                        e,
                        f.system_id == task.target_system_id && f.travel_days_left == 0,
                    )
                })
                .unwrap_or((0, false));
            let ready_to_sail =
                emb >= req_heads || (emb >= 1_200 && standing < 500) || (req_heads <= 400 && emb >= 400);
            if at_target && emb >= 1_000 {
                // Already holding orbit at target with assault corps aboard: stay to bombard & land instead of abandoning orbit!
                AiInvasionTaskStage::SuppressOrbit
            } else if ready_to_sail {
                if at_target {
                    AiInvasionTaskStage::SuppressOrbit
                } else {
                    AiInvasionTaskStage::Transit
                }
            } else if standing >= 400 {
                AiInvasionTaskStage::Embark
            } else if emb >= 1_200 {
                if at_target {
                    AiInvasionTaskStage::SuppressOrbit
                } else {
                    AiInvasionTaskStage::Transit
                }
            } else {
                AiInvasionTaskStage::Recruit
            }
        } else if standing >= 400 {
            AiInvasionTaskStage::Embark
        } else {
            AiInvasionTaskStage::Recruit
        };
        if next_stage != task.stage {
            task.stage = next_stage;
            task.stage_started_day = now_day;
        }
        if let Some(ref fid) = task.assigned_fleet_id {
            if !matches!(
                task.stage,
                AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
            ) {
                locked_fleets.insert(fid.clone());
            }
        }
        retained.push(task);
    }

    // 2. Slot 1: War conquest OR own colony liberation task
    let has_war_or_lib = retained.iter().any(|t| !t.is_wild_crusade);
    if !has_war_or_lib && retained.len() < 2 {
        // Priority: (0 = own wild/enemy-occupied liberation, 1 = enemy planet with orbital control/starbase down, 2 = active war enemy planet)
        let mut best: Option<(u8, i64, &'a str, &'a str, &'a str, bool)> = None;
        if let Some(i) = idx.as_deref_mut() {
            for e in i.op_planets(world) {
                if e.eff_def == polity_id {
                    continue;
                }
                let is_own_lib = e.owner_polity == Some(polity_id);
                let is_war_target = !e.is_wild_def
                    && crate::v2::military::polities_at_war(world, polity_id, e.eff_def);
                if !is_own_lib && !is_war_target {
                    continue;
                }
                let orb_ready = e.starbase_hp.is_some_and(|hp| {
                    e.orb_ctrl_polity == Some(polity_id) || hp <= 0
                });
                let prio = if is_own_lib {
                    0u8
                } else if orb_ready {
                    1u8
                } else {
                    2u8
                };
                let better = match best {
                    None => true,
                    Some(prev) => (prio, e.def_heads, e.planet_id) < (prev.0, prev.1, prev.2),
                };
                if better {
                    best = Some((
                        prio,
                        e.def_heads,
                        e.planet_id,
                        e.system_id,
                        e.eff_def,
                        is_own_lib,
                    ));
                }
            }
        } else {
            for pl in world.galaxy.planets.values() {
                if !matches!(pl.stage, ColonizationStage::Operational) {
                    continue;
                }
                let Some(eff_def) = effective_planet_defender_ref(world, &pl.id) else {
                    continue;
                };
                if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                    continue;
                }
                let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
                let is_war_target = !crate::v2::wild_factions::is_wild_faction_polity(eff_def)
                    && crate::v2::military::polities_at_war(world, polity_id, eff_def);
                if !is_own_lib && !is_war_target {
                    continue;
                }
                let orb_ready = world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
                    s.orbital_control_by.as_deref() == Some(polity_id) || s.starbase_hp <= 0
                });
                let prio = if is_own_lib {
                    0u8
                } else if orb_ready {
                    1u8
                } else {
                    2u8
                };
                let def_heads = if crate::v2::wild_factions::is_wild_faction_polity(eff_def) {
                    world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&pl.id)
                        .map(|pf| pf.wild_occupier_garrison.values().sum::<i64>())
                        .unwrap_or(0)
                } else {
                    planet_total_standing_garrison(world, &pl.id)
                };
                let cand = (
                    prio,
                    def_heads,
                    pl.id.as_str(),
                    pl.system_id.as_str(),
                    eff_def,
                    is_own_lib,
                );
                let better = match best {
                    None => true,
                    Some(prev) => (cand.0, cand.1, cand.2) < (prev.0, prev.1, prev.2),
                };
                if better {
                    best = Some(cand);
                }
            }
        }
        if let Some((_, _, target_pl, target_sys, def_pid, is_lib)) = best {
            let fleet_stats = idx
                .as_deref()
                .and_then(|i| i.royal_fleet_stats.get(polity_id).map(|(m, _)| m));
            let fid = select_royal_fleet_for_task_with_stats(
                world,
                polity_id,
                target_sys,
                &locked_fleets,
                fleet_stats,
            );
            let flt_emb = fid
                .as_ref()
                .map(|id| {
                    fleet_stats
                        .and_then(|m| m.get(id.as_str()))
                        .map(|&(emb, _)| emb)
                        .unwrap_or_else(|| {
                            world
                                .polities
                                .get(polity_id)
                                .and_then(|p| p.fleets.get(id))
                                .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                                .unwrap_or(0)
                        })
                })
                .unwrap_or(0);
            let (assigned, stage) = if flt_emb >= 400 {
                (fid, AiInvasionTaskStage::Transit)
            } else if standing >= 400 && fid.is_some() {
                (fid, AiInvasionTaskStage::Embark)
            } else {
                (None, AiInvasionTaskStage::Recruit)
            };
            if let Some(ref id) = assigned {
                locked_fleets.insert(id.clone());
            }
            alloc_indices.push(retained.len());
            retained.push(AiInvasionTask {
                task_id: String::new(),
                target_planet_id: target_pl.to_string(),
                target_system_id: target_sys.to_string(),
                defender_polity: def_pid.to_string(),
                assigned_fleet_id: assigned,
                stage,
                created_day: now_day,
                stage_started_day: now_day,
                failed_attempts: 0,
                is_wild_crusade: false,
                is_liberation: is_lib,
            });
        }
    }

    // 3. Slot 2: Hostile / raiding Wild Faction enclave purge target
    // Only launch an Enclave Purge AFTER own wild-occupied colonies are liberated (or no own liberation pending),
    // and only with a strong crusade fleet (`>= 10` warships for third-party purges) so real colony liberations occur first!
    let has_wild_crusade = retained.iter().any(|t| t.is_wild_crusade);
    let has_own_lib_task = retained.iter().any(|t| t.is_liberation);
    if !has_wild_crusade && !has_own_lib_task && retained.len() < 2 && world.governance.wild_factions.awakened {
        let total_warships: usize = match idx.as_deref() {
            Some(i) => i
                .royal_fleet_stats
                .get(polity_id)
                .map(|&(_, ws)| ws)
                .unwrap_or(0),
            None => world
                .polities
                .get(polity_id)
                .map(|p| {
                    p.fleets
                        .values()
                        .filter(|f| f.owner_house.is_none())
                        .flat_map(|f| f.ship_ids.iter())
                        .filter(|sid| {
                            world.assets.ships.get(*sid).is_some_and(|s| {
                                s.hp_milli > 0
                                    && crate::v2::military::is_warship(s.specs.hull_class)
                            })
                        })
                        .count()
                })
                .unwrap_or(0),
        };
        if total_warships >= 6 {
            let mut best_wild: Option<(u8, &'a str, &'a str, &'a str)> = None;
            for (wf_pid, wf) in &world.governance.wild_factions.factions {
                if wf.purged {
                    continue;
                }
                let wild_held = match idx.as_deref_mut() {
                    Some(i) => i.wild_occupied_count(world, wf_pid),
                    None => crate::v2::wild_factions::count_wild_occupied_planets(world, wf_pid),
                };
                let direct_hostile = wf.crusade_enemies.contains(polity_id)
                    || (wf.crusade_target_polity.as_deref() == Some(polity_id) && wf.is_active_invasion())
                    || (crate::v2::military::polities_at_war(world, polity_id, wf_pid)
                        && (wf.is_active_invasion() || wild_held > 0));
                let major_menace = (wild_held >= 2 || (wf.is_active_invasion() && wf.crusades_launched >= 2))
                    && total_warships >= 10;
                if !direct_hostile && !major_menace {
                    continue;
                }
                let prio = if direct_hostile { 0u8 } else { 1u8 };
                let cand = (
                    prio,
                    wf_pid.as_str(),
                    wf.enclave_planet_id.as_str(),
                    wf.enclave_system_id.as_str(),
                );
                let better = match best_wild {
                    None => true,
                    Some(prev) => (cand.0, cand.1) < (prev.0, prev.1),
                };
                if better {
                    best_wild = Some(cand);
                }
            }
            if let Some((_, wf_pid, enc_pl, enc_sys)) = best_wild {
                let fleet_stats = idx
                    .as_deref()
                    .and_then(|i| i.royal_fleet_stats.get(polity_id).map(|(m, _)| m));
                let fid = select_royal_fleet_for_task_with_stats(
                    world,
                    polity_id,
                    enc_sys,
                    &locked_fleets,
                    fleet_stats,
                );
                let flt_emb = fid
                    .as_ref()
                    .map(|id| {
                        fleet_stats
                            .and_then(|m| m.get(id.as_str()))
                            .map(|&(emb, _)| emb)
                            .unwrap_or_else(|| {
                                world
                                    .polities
                                    .get(polity_id)
                                    .and_then(|p| p.fleets.get(id))
                                    .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                                    .unwrap_or(0)
                            })
                    })
                    .unwrap_or(0);
                let (assigned, stage) = if flt_emb >= 400 {
                    (fid, AiInvasionTaskStage::Transit)
                } else if standing >= 400 && fid.is_some() {
                    (fid, AiInvasionTaskStage::Embark)
                } else {
                    (None, AiInvasionTaskStage::Recruit)
                };
                alloc_indices.push(retained.len());
                retained.push(AiInvasionTask {
                    task_id: String::new(),
                    target_planet_id: enc_pl.to_string(),
                    target_system_id: enc_sys.to_string(),
                    defender_polity: wf_pid.to_string(),
                    assigned_fleet_id: assigned,
                    stage,
                    created_day: now_day,
                    stage_started_day: now_day,
                    failed_attempts: 0,
                    is_wild_crusade: true,
                    is_liberation: false,
                });
            }
        }
    }

    Some(PlannedInvasionTaskUpdate {
        polity_id: polity_id.to_string(),
        tasks: retained,
        alloc_indices,
    })
}

fn apply_planned_invasion_task_update(world: &mut WorldV2, mut upd: PlannedInvasionTaskUpdate) {
    for idx in upd.alloc_indices {
        upd.tasks[idx].task_id = world.ids.alloc("itask");
    }
    if upd.tasks.is_empty() {
        world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .remove(&upd.polity_id);
    } else {
        world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .insert(upd.polity_id, upd.tasks);
    }
}

fn refresh_ai_invasion_tasks_for_polity(world: &mut WorldV2, polity_id: &str) {
    if let Some(upd) = plan_refresh_ai_invasion_tasks_for_polity(world, polity_id, None) {
        apply_planned_invasion_task_update(world, upd);
    }
}

/// Read-only planner for `step_ai_daily_ground_invasions`: runs safely inside `daily_pool::daily_par_map`
/// overlapped with `react_daily` polities/corps, producing 100% bit-exact task/stance updates and commands.
pub(crate) fn plan_ai_daily_ground_invasions(world: &WorldV2) -> DailyGroundInvasionPlan {
    let mut plan = DailyGroundInvasionPlan {
        task_updates: Vec::new(),
        orbital_stance_updates: Vec::new(),
        cmds: Vec::new(),
    };

    // Collect ONLY eligible AI polities with active tasks, non-Swarm orbital control, occupied colonies, or non-Swarm wars!
    let mut active_ai_polities: BTreeSet<&str> = BTreeSet::new();
    let mut urgent_polities: BTreeSet<&str> = BTreeSet::new();
    for pid in world.governance.ground_warfare.ai_invasion_tasks.keys() {
        if is_eligible_ai_ground_polity(world, pid) {
            active_ai_polities.insert(pid.as_str());
            urgent_polities.insert(pid.as_str());
        }
    }
    for sys in world.galaxy.systems.values() {
        if let Some(ref ctrl) = sys.orbital_control_by {
            if ctrl != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                && is_eligible_ai_ground_polity(world, ctrl)
            {
                active_ai_polities.insert(ctrl.as_str());
                urgent_polities.insert(ctrl.as_str());
            }
        }
    }
    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        if pf.surface_controller.is_some() {
            if let Some(owner) = world
                .galaxy
                .planets
                .get(pl_id)
                .and_then(|p| p.owner_polity.as_deref())
            {
                if is_eligible_ai_ground_polity(world, owner) {
                    active_ai_polities.insert(owner);
                }
            }
        }
    }
    for (pid, pol) in &world.polities {
        if pol.defeated
            || !matches!(pol.controller, ControllerKind::Ai { .. })
            || crate::v2::wild_factions::is_non_civilized_polity(pid)
        {
            continue;
        }
        // Strictly exclude `VOID_SWARM_POLITY_ID` (Swarm has zero ground-conquest targets — eliminates 55y idle CPU churn!)
        let at_non_swarm_war = pol.diplomacy.iter().any(|(oid, d)| {
            oid != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                && matches!(d, crate::v2::types::DiplomaticState::War { .. })
        });
        if at_non_swarm_war {
            active_ai_polities.insert(pid.as_str());
        }
    }
    if active_ai_polities.is_empty() {
        return plan;
    }

    let mut idx = DailyGroundInvasionIndex::new(world);
    let mut targeted_planets: BTreeSet<&str> = BTreeSet::new();
    let is_refresh_tick = world.clock.day % 5 == 0;

    for pid in active_ai_polities {
        // Refresh task stages immediately for urgent polities or every 5 days for newly opened fronts
        let refreshed_tasks_idx: Option<usize> =
            if is_refresh_tick || urgent_polities.contains(pid) {
                plan_refresh_ai_invasion_tasks_for_polity(world, pid, Some(&mut idx)).map(|upd| {
                    let pos = plan.task_updates.len();
                    plan.task_updates.push(upd);
                    pos
                })
            } else {
                None
            };
        let effective_tasks: &[AiInvasionTask] = match refreshed_tasks_idx {
            Some(pos) => plan.task_updates[pos].tasks.as_slice(),
            None => world
                .governance
                .ground_warfare
                .ai_invasion_tasks
                .get(pid)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        };

        let mut used_fleets: BTreeSet<&str> = BTreeSet::new();

        // 1. Immediate orbital landing check across all idle royal fleets carrying >= 400 embarked ground troops.
        // Pre-filter candidate planets in `flt.system_id` BEFORE computing embarked heads so fleets
        // parked at peaceful home systems skip per-ship cohort lookups completely!
        if let Some(pol) = world.polities.get(pid) {
            for flt in pol.fleets.values() {
                if flt.owner_house.is_some()
                    || flt.travel_days_left != 0
                    || flt.ship_ids.is_empty()
                    || used_fleets.contains(flt.id.as_str())
                {
                    continue;
                }
                let sys_id = flt.system_id.as_str();
                let Some(sys) = world.galaxy.systems.get(sys_id) else {
                    continue;
                };
                if sys.planet_ids.is_empty() {
                    continue;
                }
                let mut cached_emb: Option<i64> = None;
                for pl_id in &sys.planet_ids {
                    if world
                        .governance
                        .ground_warfare
                        .active_campaigns
                        .contains_key(pl_id)
                        || targeted_planets.contains(pl_id.as_str())
                    {
                        continue;
                    }
                    let Some(eff_def) = effective_planet_defender_ref(world, pl_id) else {
                        continue;
                    };
                    if eff_def == pid || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                        continue;
                    }
                    let is_enclave = is_active_wild_enclave_planet(world, pl_id, eff_def);
                    let Some(pl) = world.galaxy.planets.get(pl_id) else {
                        continue;
                    };
                    let is_op = matches!(pl.stage, ColonizationStage::Operational);
                    if !is_op && !is_enclave {
                        continue;
                    }
                    let is_own_lib = pl.owner_polity.as_deref() == Some(pid);
                    let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(eff_def);
                    let is_war_enemy = !is_wild_def
                        && crate::v2::military::polities_at_war(world, pid, eff_def);
                    let is_hostile_enclave = is_enclave
                        && (world
                            .governance
                            .wild_factions
                            .factions
                            .get(eff_def)
                            .is_some_and(|wf| {
                                wf.crusade_enemies.contains(pid)
                                    || wf.crusade_target_polity.as_deref() == Some(pid)
                                    || wf.is_active_invasion()
                            })
                            || effective_tasks.iter().any(|t| t.target_planet_id == *pl_id));

                    if !(is_own_lib || is_war_enemy || is_hostile_enclave) {
                        continue;
                    }

                    // Only now compute embarked headcount for this fleet (once per fleet!)
                    let emb = *cached_emb
                        .get_or_insert_with(|| idx.fleet_embarked_cached(world, pid, flt));
                    if emb < 400 {
                        break;
                    }

                    if !can_orbit_land_now_indexed(world, &mut idx, pid, pl_id, eff_def, sys_id) {
                        continue;
                    }

                    // Prevent 400-man suicide landings against 4,000-man fortified worlds: bombard while understrength!
                    let req_heads = required_ai_landing_heads(world, pl_id, eff_def);
                    let b_days = world
                        .governance
                        .occupation
                        .blockade_days_by_planet
                        .get(pl_id)
                        .copied()
                        .unwrap_or(0);
                    let strong_enough = emb >= req_heads
                        || (b_days >= 90 && emb >= (req_heads * 7) / 10)
                        || (req_heads <= 400 && emb >= 400);
                    if !strong_enough {
                        if sys.orbital_control_by.as_deref() == Some(pid) {
                            plan.orbital_stance_updates.push((
                                sys_id.to_string(),
                                OrbitalStance::HeavySiege,
                                true,
                            ));
                        }
                        continue;
                    }

                    plan.cmds.push((
                        Seat::Lord {
                            polity_id: pid.to_string(),
                        },
                        SeatCommand::LaunchPlanetaryInvasion {
                            planet_id: pl_id.clone(),
                            attacker_fleet_id: flt.id.clone(),
                        },
                    ));
                    used_fleets.insert(flt.id.as_str());
                    targeted_planets.insert(pl_id.as_str());
                    break;
                }
            }
        }

        // 2. Move idle embarked task fleets toward `target_system_id`, embark docked garrison troops, & set orbital bombard
        for task in effective_tasks {
            if matches!(
                task.stage,
                AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
            ) {
                continue;
            }
            let Some(ref fid) = task.assigned_fleet_id else {
                continue;
            };
            if used_fleets.contains(fid.as_str()) {
                continue;
            }
            let Some(flt) = world.polities.get(pid).and_then(|p| p.fleets.get(fid)) else {
                continue;
            };
            if flt.travel_days_left > 0 || flt.ship_ids.is_empty() {
                continue;
            }
            let flt_sys = flt.system_id.as_str();
            let emb = idx.fleet_embarked_cached(world, pid, flt);
            let req_heads =
                required_ai_landing_heads(world, &task.target_planet_id, &task.defender_polity);
            let ready_for_transit = matches!(
                task.stage,
                AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
            ) && (emb >= req_heads || emb >= 1_200 || (req_heads <= 400 && emb >= 400));
            if ready_for_transit {
                if flt_sys != task.target_system_id {
                    let min_fuel_bp = flt
                        .ship_ids
                        .iter()
                        .filter_map(|sid| world.assets.ships.get(sid))
                        .filter(|s| s.hp_milli > 0)
                        .map(|s| s.fuel_ratio_bp)
                        .min()
                        .unwrap_or(0);
                    let dest_sys = if min_fuel_bp == 0 {
                        world
                            .polities
                            .get(pid)
                            .map(|p| p.capital_system_id.as_str())
                            .unwrap_or(task.target_system_id.as_str())
                    } else {
                        task.target_system_id.as_str()
                    };
                    if dest_sys != flt_sys {
                        plan.cmds.push((
                            Seat::Lord {
                                polity_id: pid.to_string(),
                            },
                            SeatCommand::MoveFleet {
                                fleet_id: fid.clone(),
                                destination: dest_sys.to_string(),
                            },
                        ));
                        used_fleets.insert(flt.id.as_str());
                    }
                } else {
                    // Already at target system: enable HeavySiege/SelectiveBombard when holding orbit against fortified worlds!
                    let has_orb = world
                        .galaxy
                        .systems
                        .get(&task.target_system_id)
                        .is_some_and(|s| s.orbital_control_by.as_deref() == Some(pid));
                    let fort = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&task.target_planet_id)
                        .map(|pf| pf.fort_level)
                        .unwrap_or(1);
                    if has_orb && fort >= 1 {
                        plan.orbital_stance_updates.push((
                            task.target_system_id.clone(),
                            if fort >= 2 {
                                OrbitalStance::HeavySiege
                            } else {
                                OrbitalStance::SelectiveBombard
                            },
                            false,
                        ));
                    }
                }
            } else if task.stage == AiInvasionTaskStage::Embark {
                // If docked at a friendly planet with standing garrison, embark immediately; else move to garrison planet!
                let mut embarked_here = false;
                if let Some(sys) = world.galaxy.systems.get(flt_sys) {
                    for g_pl in &sys.planet_ids {
                        let own_unocc = world.galaxy.planets.get(g_pl).is_some_and(|p| {
                            p.owner_polity.as_deref() == Some(pid)
                                && matches!(p.stage, ColonizationStage::Operational)
                        }) && world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(g_pl)
                            .and_then(|pf| pf.surface_controller.as_ref())
                            .is_none();
                        if !own_unocc {
                            continue;
                        }
                        if let Some((unit_id, heads)) = world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(g_pl)
                            .and_then(|pf| {
                                pf.garrison_slices
                                    .iter()
                                    .find(|s| s.heads >= 100)
                                    .map(|s| (s.canonical_unit_id().to_string(), s.heads))
                            })
                        {
                            if let Some(ship_id) = flt.ship_ids.iter().find(|sid| {
                                world.assets.ships.get(*sid).is_some_and(|s| {
                                    s.hp_milli > 0
                                        && crate::v2::military::is_warship(s.specs.hull_class)
                                }) && ship_embarked_heads_readonly(world, sid) < 4_500
                            }) {
                                let take = if unit_id == "gene_paladin" {
                                    heads.min(200)
                                } else {
                                    heads.min(2_000)
                                };
                                plan.cmds.push((
                                    Seat::Lord {
                                        polity_id: pid.to_string(),
                                    },
                                    SeatCommand::EmbarkGroundForces {
                                        planet_id: g_pl.clone(),
                                        ship_id: ship_id.clone(),
                                        unit_kind: unit_id,
                                        heads: take,
                                    },
                                ));
                                used_fleets.insert(flt.id.as_str());
                                embarked_here = true;
                                break;
                            }
                        }
                    }
                }
                if !embarked_here {
                    // Move assigned fleet to a friendly planet that has >= 400 standing garrison ready for pickup!
                    if let Some(pickup_sys) = idx.first_pickup_sys(world, pid) {
                        if pickup_sys != flt_sys {
                            plan.cmds.push((
                                Seat::Lord {
                                    polity_id: pid.to_string(),
                                },
                                SeatCommand::MoveFleet {
                                    fleet_id: fid.clone(),
                                    destination: pickup_sys.to_string(),
                                },
                            ));
                            used_fleets.insert(flt.id.as_str());
                        }
                    }
                }
            }
        }
    }

    plan
}

pub(crate) fn commit_ai_daily_ground_invasion_plan(
    world: &mut WorldV2,
    plan: DailyGroundInvasionPlan,
) -> Vec<(Seat, SeatCommand)> {
    for upd in plan.task_updates {
        apply_planned_invasion_task_update(world, upd);
    }
    for (sys_id, stance, force_overwrite) in plan.orbital_stance_updates {
        if force_overwrite {
            world
                .governance
                .occupation
                .orbital_stances
                .insert(sys_id, stance);
        } else {
            world
                .governance
                .occupation
                .orbital_stances
                .entry(sys_id)
                .or_insert(stance);
        }
    }
    plan.cmds
}

/// Fast O(active_tasks + orbital_controlled_systems) daily event-driven AI ground invasion step (`06_final_design.md §3.3`)!
/// - Whenever an AI fleet carrying embarked ground troops (`>= 400` heads) orbits an enemy operational planet,
///   own wild-occupied planet, or hostile wild enclave with cleared orbit, IMMEDIATELY emits `LaunchPlanetaryInvasion`!
/// - Moves idle embarked task fleets straight toward `target_system_id` and embarks standing troops when docked.
pub fn step_ai_daily_ground_invasions(world: &mut WorldV2) -> Vec<(Seat, SeatCommand)> {
    let plan = plan_ai_daily_ground_invasions(world);
    commit_ai_daily_ground_invasion_plan(world, plan)
}

/// Pure-Rust AI monthly planner (called inside Rayon `plan_month_ai` over read-only `&WorldV2`):
/// Uses persistent `AiInvasionTask`s (maintained by `settle_ground_warfare_month` / `step_ai_daily_ground_invasions`)
/// to recruit theater-counter units, embark assault troops onto assigned royal fleets, and launch cleared invasions.
pub fn plan_ai_lord_ground_warfare_commands(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let Some(pol) = world.polities.get(polity_id) else {
        return cmds;
    };
    if pol.defeated || crate::v2::wild_factions::is_non_civilized_polity(polity_id) {
        return cmds;
    }
    let tasks = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id);
    let primary_task = tasks.and_then(|v| v.first());
    let has_active_task = primary_task.is_some();

    let bal = world.ledger.balance(&AccountId::Polity(polity_id.to_string()));
    let min_bal = if has_active_task {
        Milli::from_int(350)
    } else {
        Milli::from_int(800)
    };

    // Aggregate polity-wide standing + embarked branch counts for combined-arms balance
    let mut existing_by_kind: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(polity_id) {
            if let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl.id) {
                if pf.surface_controller.is_none() {
                    for sl in &pf.garrison_slices {
                        *existing_by_kind.entry(sl.unit_kind).or_insert(0) += sl.heads;
                    }
                }
            }
        }
    }
    for (sid, slices) in &world.governance.ground_warfare.ship_ground_slices {
        if world
            .assets
            .ships
            .get(sid)
            .is_some_and(|s| s.owner == OwnerId::Polity(polity_id.to_string()) && s.hp_milli > 0)
        {
            for sl in slices {
                *existing_by_kind.entry(sl.unit_kind).or_insert(0) += sl.heads;
            }
        }
    }
    let total_standing: i64 = polity_total_standing_garrison(world, polity_id);

    // 1. Recruit theater-counter units on capital (plus a second reserve-rich colony when an InvasionTask is active!)
    if bal >= min_bal {
        let mut recruit_planets: Vec<PlanetId> = vec![pol.capital_planet_id.clone()];
        if has_active_task {
            if let Some(extra_pl) = world
                .galaxy
                .planets
                .values()
                .filter(|p| {
                    p.id != pol.capital_planet_id
                        && p.owner_polity.as_deref() == Some(polity_id)
                        && matches!(p.stage, ColonizationStage::Operational)
                        && world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(&p.id)
                            .and_then(|pf| pf.surface_controller.as_ref())
                            .is_none()
                })
                .max_by_key(|p| {
                    pol.pop_pools
                        .get(&p.id)
                        .map(|pp| pp.naval_reserve_persons)
                        .unwrap_or(0)
                })
            {
                recruit_planets.push(extra_pl.id.clone());
            }
        }

        let target_standing_cap = if has_active_task { 12_000 } else { 5_000 };
        for r_pid in recruit_planets {
            if total_standing >= target_standing_cap {
                break;
            }
            let avail_res = pol
                .pop_pools
                .get(&r_pid)
                .map(|pp| pp.naval_reserve_persons)
                .unwrap_or(0);
            let min_res = if has_active_task { 1_500 } else { 4_000 };
            if avail_res < min_res {
                continue;
            }
            let pf = world.governance.ground_warfare.planet_forces.get(&r_pid);
            let q_len = pf.map(|f| f.training_queue.len()).unwrap_or(0);
            if q_len >= if has_active_task { 2 } else { 1 } {
                continue;
            }
            let has_paladin_q = pf.is_some_and(|f| {
                f.training_queue
                    .iter()
                    .any(|o| o.canonical_unit_id() == "gene_paladin")
            });
            let pick = if let Some(task) = primary_task {
                choose_ai_branch_for_target(
                    world,
                    polity_id,
                    Some(&task.target_planet_id),
                    Some(&task.defender_polity),
                    &existing_by_kind,
                    bal,
                    !has_paladin_q,
                )
            } else {
                let existing_pal = existing_by_kind
                    .get(&GroundUnitKind::GenePaladin)
                    .copied()
                    .unwrap_or(0);
                if bal >= Milli::from_int(2_800) && existing_pal < 200 && !has_paladin_q {
                    GroundUnitKind::GenePaladin
                } else {
                    choose_ai_branch_for_target(
                        world,
                        polity_id,
                        Some(&r_pid),
                        None,
                        &existing_by_kind,
                        bal,
                        !has_paladin_q,
                    )
                }
            };
            let batch_k = if has_active_task
                && pick != GroundUnitKind::GenePaladin
                && avail_res >= 4_000
                && bal >= Milli::from_int(1_200)
            {
                2
            } else {
                1
            };
            cmds.push((
                Seat::Lord {
                    polity_id: polity_id.to_string(),
                },
                SeatCommand::RecruitGroundRegiment {
                    planet_id: r_pid,
                    unit_kind: pick.as_str().to_string(),
                    count_k: batch_k,
                },
            ));
        }
    }

    // 2. Embark trained assault forces onto docked royal warships (up to 3 ships/month so battle fleets carry real landing corps!)
    let mut preferred_ships: Vec<ShipId> = Vec::new();
    if let Some(ts) = tasks {
        for task in ts {
            if let Some(ref fid) = task.assigned_fleet_id {
                if let Some(flt) = pol.fleets.get(fid) {
                    if flt.travel_days_left == 0 {
                        preferred_ships.extend(flt.ship_ids.iter().cloned());
                    }
                }
            }
        }
    }

    let mut embarked_batches = 0u8;
    let mut used_embark_ships: BTreeSet<ShipId> = BTreeSet::new();
    for pl in world.galaxy.planets.values() {
        if embarked_batches >= 3 {
            break;
        }
        if pl.owner_polity.as_deref() != Some(polity_id)
            || !matches!(pl.stage, ColonizationStage::Operational)
        {
            continue;
        }
        let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl.id) else {
            continue;
        };
        if pf.surface_controller.is_some() || pf.garrison_slices.is_empty() {
            continue;
        }
        let pl_garr: i64 = pf.garrison_slices.iter().map(|s| s.heads.max(0)).sum();
        let home_reserve_floor = if pl.id == pol.capital_planet_id && !has_active_task {
            2_000
        } else {
            1_000
        };
        if pl_garr <= home_reserve_floor {
            continue;
        }
        let mut avail_to_embark = pl_garr - home_reserve_floor;
        let mut candidate_ships: Vec<ShipId> = preferred_ships
            .iter()
            .filter_map(|sid| world.assets.ships.get(sid))
            .filter(|s| {
                s.hp_milli > 0
                    && !used_embark_ships.contains(&s.id)
                    && s.owner == OwnerId::Polity(polity_id.to_string())
                    && crate::v2::military::is_warship(s.specs.hull_class)
                    && matches!(&s.location, LocationId::System(sid) if sid == &pl.system_id)
                    && fleet_embarked_heads_readonly(world, &[s.id.clone()]) < 4_500
            })
            .map(|s| s.id.clone())
            .collect();
        if candidate_ships.is_empty() {
            candidate_ships = world
                .assets
                .ships
                .values()
                .filter(|s| {
                    s.hp_milli > 0
                        && !used_embark_ships.contains(&s.id)
                        && s.owner == OwnerId::Polity(polity_id.to_string())
                        && crate::v2::military::is_warship(s.specs.hull_class)
                        && matches!(&s.location, LocationId::System(sid) if sid == &pl.system_id)
                        && fleet_embarked_heads_readonly(world, &[s.id.clone()]) < 3_000
                })
                .map(|s| s.id.clone())
                .take(2)
                .collect();
        }
        for ship_id in candidate_ships {
            if embarked_batches >= 3 || avail_to_embark < 500 {
                break;
            }
            let pick_slice = if has_active_task {
                pf.garrison_slices.iter().find(|s| s.heads >= 100)
            } else {
                pf.garrison_slices
                    .iter()
                    .find(|s| {
                        matches!(
                            s.unit_kind,
                            GroundUnitKind::GenePaladin
                                | GroundUnitKind::VoidBreacher
                                | GroundUnitKind::ExoHazmatRanger
                                | GroundUnitKind::MechanizedArmor
                                | GroundUnitKind::SiegeArtillery
                                | GroundUnitKind::SubterraneanSapper
                        ) && s.heads >= 100
                    })
                    .or_else(|| pf.garrison_slices.iter().find(|s| s.heads >= 100))
            };
            if let Some(sl) = pick_slice {
                let take = if sl.canonical_unit_id() == "gene_paladin" {
                    sl.heads.min(200)
                } else {
                    sl.heads.min(avail_to_embark).min(2_000)
                };
                if take >= 100 {
                    cmds.push((
                        Seat::Lord {
                            polity_id: polity_id.to_string(),
                        },
                        SeatCommand::EmbarkGroundForces {
                            planet_id: pl.id.clone(),
                            ship_id: ship_id.clone(),
                            unit_kind: sl.canonical_unit_id().to_string(),
                            heads: take,
                        },
                    ));
                    used_embark_ships.insert(ship_id);
                    avail_to_embark -= take;
                    embarked_batches += 1;
                }
            }
        }
    }

    // 3. Fallback immediate invasion launch check (covers war targets, self-liberations, and wild enclaves!)
    for flt in pol.fleets.values() {
        if flt.owner_house.is_some() || flt.travel_days_left > 0 || flt.ship_ids.is_empty() {
            continue;
        }
        let embarked_heads = fleet_embarked_heads_readonly(world, &flt.ship_ids);
        if embarked_heads < 400 {
            continue;
        }
        let Some(sys) = world.galaxy.systems.get(&flt.system_id) else {
            continue;
        };
        for pl_id in &sys.planet_ids {
            if world
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(pl_id)
            {
                continue;
            }
            let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, pl_id)
            else {
                continue;
            };
            if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                continue;
            }
            let Some(pl) = world.galaxy.planets.get(pl_id) else {
                continue;
            };
            let is_enclave = is_active_wild_enclave_planet(world, pl_id, &eff_def);
            if !matches!(pl.stage, ColonizationStage::Operational) && !is_enclave {
                continue;
            }
            let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
            let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
            let is_war_enemy =
                !is_wild_def && crate::v2::military::polities_at_war(world, polity_id, &eff_def);
            if !(is_own_lib || is_war_enemy || is_enclave) {
                continue;
            }
            if !can_orbit_land_now(world, polity_id, pl_id, &eff_def, &flt.system_id) {
                continue;
            }
            cmds.push((
                Seat::Lord {
                    polity_id: polity_id.to_string(),
                },
                SeatCommand::LaunchPlanetaryInvasion {
                    planet_id: pl_id.clone(),
                    attacker_fleet_id: flt.id.clone(),
                },
            ));
            return cmds;
        }
    }
    cmds
}

// ============================= 9. Projected Views (Zero JS Math) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundUnitCatalogRow {
    pub unit_kind: String,
    pub label_zh: String,
    pub attack_per_100: i64,
    pub defense_per_100: i64,
    pub control_per_100: i64,
    pub frontage_per_100: i64,
    pub train_days: u32,
    pub recruit_cost_cr: i64,
    pub vacuum_sealed: bool,
    pub entropy_immune: bool,
    pub corridor_deployable: bool,
    pub role_summary_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanetGarrisonSummary {
    pub planet_id: String,
    pub planet_name: String,
    pub theater: String,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    #[serde(default)]
    pub frontage_limit: i64,
    pub fort_level: u8,
    pub total_garrison_heads: i64,
    pub units_summary_zh: String,
    pub training_count: usize,
    pub free_reserve_persons: i64,
    #[serde(default)]
    pub readiness_label_zh: String,
    #[serde(default)]
    pub recommended_unit_kind: String,
    #[serde(default)]
    pub recommended_unit_label_zh: String,
    #[serde(default)]
    pub recommended_adapt_bp: i64,
    #[serde(default)]
    pub recommended_reason_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInvasionTargetPreview {
    pub planet_id: String,
    pub planet_name: String,
    pub system_id: String,
    pub system_name: String,
    pub defender_polity: String,
    pub defender_name: String,
    pub is_wild_enclave: bool,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    pub frontage_limit: i64,
    pub fort_level: u8,
    pub defender_heads: i64,
    pub defender_summary_zh: String,
    pub best_fleet_id: Option<String>,
    pub best_fleet_name: String,
    pub fleet_in_orbit: bool,
    pub attacker_embarked_heads: i64,
    pub estimated_win_bp: u32,
    pub win_verdict_zh: String,
    pub recommended_counter_branch: String,
    pub recommended_counter_label_zh: String,
    pub tactical_advice_zh: String,
    pub can_launch_now: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundCounterTip {
    pub theater_or_rule_zh: String,
    pub frontage_note_zh: String,
    pub winners_zh: String,
    pub avoid_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundCampaign {
    pub campaign_id: String,
    pub planet_id: String,
    pub planet_name: String,
    pub attacker_polity: String,
    pub defender_polity: String,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    pub days_elapsed: u32,
    pub occupation_progress_pct: u32,
    pub attacker_casualties: i64,
    pub defender_casualties: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewGroundWarfareSummary {
    pub doctrine: GroundDoctrineConfig,
    pub paladin_supply_ok: bool,
    pub total_standing_heads: i64,
    pub total_gene_paladins: i64,
    pub total_embarked_heads: i64,
    pub catalog: Vec<ViewGroundUnitCatalogRow>,
    pub garrisons: Vec<ViewPlanetGarrisonSummary>,
    pub active_campaigns: Vec<ViewGroundCampaign>,
    #[serde(default)]
    pub invasion_previews: Vec<ViewInvasionTargetPreview>,
    #[serde(default)]
    pub counter_matrix: Vec<ViewGroundCounterTip>,
}

/// Pure-Rust optimal branch advisor bound to active `data` for a given `(CombatTheater, vacuum_toxic)` pair (zero JS heuristics!).
pub fn recommend_best_branch_for_theater_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    theater: CombatTheater,
    vacuum_toxic: bool,
    facing_entropy_or_corridor: bool,
) -> (GroundUnitKind, i64, String) {
    if facing_entropy_or_corridor {
        return (
            GroundUnitKind::GenePaladin,
            unit_theater_adaptability_bp(data, GroundUnitKind::GenePaladin.as_str(), theater) as i64,
            "狭廊高密接舷 / 抗裂隙熵蚀恐惧：曜髓基因禁卫免疫士气冲击且狭廊战力拉满".into(),
        );
    }
    if vacuum_toxic {
        return (
            GroundUnitKind::ExoHazmatRanger,
            round_div_i128(
                unit_theater_adaptability_bp(
                    data,
                    GroundUnitKind::ExoHazmatRanger.as_str(),
                    theater,
                ) * unit_vacuum_survival_bp(data, GroundUnitKind::ExoHazmatRanger.as_str(), true),
                10_000,
            ) as i64,
            "真空/毒瘴独立生存门禁生效：全密封极境游骑兵享有 1.10× 环境优势，未密封步兵攻防暴跌至 35%".into(),
        );
    }
    match theater {
        CombatTheater::ShipCorridorZeroG => (
            GroundUnitKind::VoidBreacher,
            unit_theater_adaptability_bp(data, GroundUnitKind::VoidBreacher.as_str(), theater)
                as i64,
            "舰内狭廊（战宽6，禁止装甲/重炮）：破壁突击队 1.50× 或曜髓基因禁卫 1.55× 主宰通道".into(),
        ),
        CombatTheater::OpenPlainsArid => (
            GroundUnitKind::MechanizedArmor,
            unit_theater_adaptability_bp(data, GroundUnitKind::MechanizedArmor.as_str(), theater)
                as i64,
            "开阔平原（战宽40）：岩盾重装装甲团 1.40× 配远震重炮 1.35× 形成碾压火力，反杀开阔地基因禁卫".into(),
        ),
        CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic => (
            GroundUnitKind::ExoHazmatRanger,
            unit_theater_adaptability_bp(data, GroundUnitKind::ExoHazmatRanger.as_str(), theater)
                as i64,
            "极端寒热战区：寂空极境游骑兵 1.40–1.45× 全天候恒温适配，远胜常规步军".into(),
        ),
        CombatTheater::SubterraneanCavern => (
            GroundUnitKind::SubterraneanSapper,
            unit_theater_adaptability_bp(
                data,
                GroundUnitKind::SubterraneanSapper.as_str(),
                theater,
            ) as i64,
            "地下溶洞（战宽18）：穴城工兵旅 1.55× 坑道爆破，专克重装机甲与装甲团".into(),
        ),
        CombatTheater::UrbanMetropolis => (
            GroundUnitKind::LineInfantry,
            unit_theater_adaptability_bp(data, GroundUnitKind::LineInfantry.as_str(), theater)
                as i64,
            "温带都市（战宽30）：驻界步军 1.15× 高控地性价比稳守蜂巢巷战，可混编工兵防装甲".into(),
        ),
    }
}

/// Pure-Rust optimal branch advisor for a given `(CombatTheater, vacuum_toxic)` pair (zero JS heuristics!).
pub fn recommend_best_branch_for_theater(
    theater: CombatTheater,
    vacuum_toxic: bool,
    facing_entropy_or_corridor: bool,
) -> (GroundUnitKind, i64, String) {
    recommend_best_branch_for_theater_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        theater,
        vacuum_toxic,
        facing_entropy_or_corridor,
    )
}

pub fn project_ground_warfare_summary(world: &WorldV2, polity_id: &str) -> ViewGroundWarfareSummary {
    let data = world.data();
    let book = &world.governance.ground_warfare;
    let doctrine = book.doctrines.get(polity_id).cloned().unwrap_or_default();
    let paladin_supply_ok = book.paladin_supply_ok.get(polity_id).copied().unwrap_or(true);

    // Build human-recruitable unit catalog directly from `world.data().ground_units` so ANY Mod-added 22nd..128th unit
    // appears automatically in SeatView, CLI, and Web UI!
    let catalog: Vec<ViewGroundUnitCatalogRow> = data
        .ground_units
        .values()
        .filter(|def| def.is_human_recruitable)
        .map(|def| ViewGroundUnitCatalogRow {
            unit_kind: def.id.clone(),
            label_zh: def.label_zh.clone(),
            attack_per_100: def.attack_per_100,
            defense_per_100: def.defense_per_100,
            control_per_100: def.control_per_100,
            frontage_per_100: def.frontage_per_100,
            train_days: def.train_days,
            recruit_cost_cr: def.recruit_cost_mcr / 1_000,
            vacuum_sealed: def.vacuum_sealed,
            entropy_immune: def.entropy_immune,
            corridor_deployable: def.corridor_deployable,
            role_summary_zh: def.role_summary_zh.clone(),
        })
        .collect();

    let mut total_standing_heads = 0i64;
    let mut total_gene_paladins = 0i64;
    let mut garrisons = Vec::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || !matches!(pl.stage, ColonizationStage::Operational)
        {
            continue;
        }
        let (th, vt) = resolve_planet_theater_with_data(world.data(), pl);
        let pf = book.planet_forces.get(&pl.id);
        let mut by_id: BTreeMap<String, i64> = BTreeMap::new();
        if let Some(f) = pf {
            for sl in &f.garrison_slices {
                *by_id.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
            }
        }
        let tot: i64 = by_id.values().sum();
        total_standing_heads += tot;
        total_gene_paladins += by_id.get("gene_paladin").copied().unwrap_or(0);
        let units_summary_zh = if by_id.is_empty() {
            "暂无常备整编军团".to_string()
        } else {
            by_id
                .iter()
                .map(|(uid, h)| {
                    let lbl = lookup_ground_unit_def(data, uid)
                        .map(|d| d.label_zh.as_str())
                        .unwrap_or(uid.as_str());
                    format!("{lbl}×{h}")
                })
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let free_res = world
            .polities
            .get(polity_id)
            .and_then(|p| p.pop_pools.get(&pl.id))
            .map(|pp| pp.naval_reserve_persons)
            .unwrap_or(0);
        let (rec_kind, rec_adapt_bp, rec_reason) =
            recommend_best_branch_for_theater_with_data(data, th, vt, false);
        let readiness = if tot >= 4_000 {
            "防务稳固"
        } else if tot >= 1_000 {
            "兵力偏薄"
        } else {
            "空虚待编"
        };
        garrisons.push(ViewPlanetGarrisonSummary {
            planet_id: pl.id.clone(),
            planet_name: pl.name.clone(),
            theater: th.as_str().to_string(),
            theater_label_zh: th.label_zh().to_string(),
            vacuum_toxic: vt,
            frontage_limit: th.default_frontage_limit_for_data(world.data()),
            fort_level: pf.map(|f| f.fort_level).unwrap_or(1),
            total_garrison_heads: tot,
            units_summary_zh,
            training_count: pf.map(|f| f.training_queue.len()).unwrap_or(0),
            free_reserve_persons: free_res,
            readiness_label_zh: readiness.to_string(),
            recommended_unit_kind: rec_kind.as_str().to_string(),
            recommended_unit_label_zh: lookup_ground_unit_def(data, rec_kind.as_str())
                .map(|d| d.label_zh.clone())
                .unwrap_or_else(|| rec_kind.as_str().to_owned()),
            recommended_adapt_bp: rec_adapt_bp,
            recommended_reason_zh: rec_reason,
        });
    }

    let mut total_embarked_heads = 0i64;
    for (sid, slices) in &book.ship_ground_slices {
        if world
            .assets
            .ships
            .get(sid)
            .is_some_and(|s| s.owner == OwnerId::Polity(polity_id.to_string()) && s.hp_milli > 0)
        {
            for sl in slices {
                total_embarked_heads += sl.heads;
                if sl.canonical_unit_id() == "gene_paladin" {
                    total_gene_paladins += sl.heads;
                }
            }
        }
    }

    let active_campaigns = book
        .active_campaigns
        .values()
        .filter(|c| c.attacker_polity == polity_id || c.defender_polity == polity_id)
        .map(|c| ViewGroundCampaign {
            campaign_id: c.campaign_id.clone(),
            planet_id: c.planet_id.clone(),
            planet_name: world
                .galaxy
                .planets
                .get(&c.planet_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| c.planet_id.clone()),
            attacker_polity: c.attacker_polity.clone(),
            defender_polity: c.defender_polity.clone(),
            theater_label_zh: c.theater.label_zh().to_string(),
            vacuum_toxic: c.vacuum_toxic,
            days_elapsed: c.days_elapsed,
            occupation_progress_pct: (c.occupation_progress_bp / 100).min(100),
            attacker_casualties: c.attacker_casualties,
            defender_casualties: c.defender_casualties,
        })
        .collect();

    // Auto-calculate Invasion Previews for hostile enemy planets & active Wild Faction enclaves (zero JS math!)
    let mut invasion_previews = Vec::new();
    let own_fleets: Vec<&crate::v2::types::FleetV2> = world
        .polities
        .get(polity_id)
        .map(|p| {
            p.fleets
                .values()
                .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut target_planets: Vec<(u8, &PlanetNode, String, bool)> = Vec::new();
    for pl in world.galaxy.planets.values() {
        let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl.id) else {
            continue;
        };
        if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            continue;
        }
        let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
        let is_wild_enclave = is_active_wild_enclave_planet(world, &pl.id, &eff_def);
        let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
        let at_war = crate::v2::military::polities_at_war(world, polity_id, &eff_def);
        if is_own_lib && matches!(pl.stage, ColonizationStage::Operational) {
            target_planets.push((0, pl, eff_def, false));
        } else if is_wild_enclave {
            target_planets.push((if at_war { 1 } else { 2 }, pl, eff_def, true));
        } else if (at_war || is_wild_def) && matches!(pl.stage, ColonizationStage::Operational) {
            target_planets.push((1, pl, eff_def, false));
        }
    }
    target_planets.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));

    for (_, pl, def_pid, is_wild_enclave) in target_planets.into_iter().take(6) {
        let (th, vt) = resolve_planet_theater_with_data(world.data(), pl);
        let def_is_wild_occupier =
            !is_wild_enclave && crate::v2::wild_factions::is_wild_faction_polity(&def_pid);
        let (def_units, fort_lvl): (BTreeMap<String, i64>, u8) = if is_wild_enclave {
            crate::v2::wild_factions::enclave_garrison_units_by_id(world, &def_pid)
        } else if def_is_wild_occupier {
            book.planet_forces
                .get(&pl.id)
                .map(|pf| {
                    let m = pf
                        .wild_occupier_garrison
                        .iter()
                        .filter(|(_, &h)| h > 0)
                        .map(|(k, &h)| (k.as_str().to_string(), h))
                        .collect();
                    (m, pf.fort_level)
                })
                .unwrap_or_else(|| (BTreeMap::new(), 1))
        } else {
            let mut m = BTreeMap::new();
            let mut fort = 1u8;
            if let Some(pf) = book.planet_forces.get(&pl.id) {
                fort = pf.fort_level;
                for sl in &pf.garrison_slices {
                    if sl.heads > 0 {
                        *m.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
                    }
                }
            }
            (m, fort)
        };
        let def_heads: i64 = def_units.values().sum();
        let def_summary = if def_units.is_empty() {
            "无守军编制".to_string()
        } else {
            def_units
                .iter()
                .map(|(uid, h)| {
                    let lbl = lookup_ground_unit_def(data, uid)
                        .map(|d| d.label_zh.as_str())
                        .unwrap_or(uid.as_str());
                    format!("{lbl}×{h}")
                })
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let has_dread = def_units
            .keys()
            .any(|uid| lookup_ground_unit_def(data, uid).is_some_and(|d| d.inflicts_entropy_dread));
        let (rec_branch, _, rec_reason) =
            recommend_best_branch_for_theater_with_data(data, th, vt, has_dread);

        // Pick best viewer fleet (prefer one already in orbit with embarked forces, else fleet with most embarked forces)
        let best_flt = own_fleets
            .iter()
            .map(|f| {
                let in_orb = f.system_id == pl.system_id && f.travel_days_left == 0;
                let mut units: BTreeMap<String, i64> = BTreeMap::new();
                for sid in &f.ship_ids {
                    if let Some(slices) = book.ship_ground_slices.get(sid) {
                        for sl in slices {
                            if sl.heads > 0 {
                                *units.entry(sl.canonical_unit_id().to_string()).or_insert(0) += sl.heads;
                            }
                        }
                    } else if let Some(cohorts) = world.assets.ship_cohorts.get(sid) {
                        let mar: i64 = cohorts
                            .iter()
                            .filter(|c| c.role == ShipCohortRole::Marine && c.persons > 0)
                            .map(|c| c.persons)
                            .sum();
                        if mar > 0 {
                            *units.entry("void_breacher".to_string()).or_insert(0) += mar;
                        }
                    }
                }
                let heads: i64 = units.values().sum();
                (in_orb, heads, *f, units)
            })
            .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let (best_fid, best_fname, in_orbit, att_heads, att_units) = match best_flt {
            Some((orb, h, f, u)) => (Some(f.id.clone()), f.name.clone(), orb, h, u),
            None => (None, "暂无主力舰队".into(), false, 0, BTreeMap::new()),
        };

        let mut dry_att_rem = BTreeMap::new();
        let mut dry_def_rem = BTreeMap::new();
        let blockade_days = world
            .governance
            .occupation
            .blockade_days_by_planet
            .get(&pl.id)
            .copied()
            .unwrap_or(0);
        let dry_out = resolve_front_round_with_data(
            data,
            &OpenFrontCombatInput {
                theater: th,
                vacuum_toxic: vt,
                frontage_limit: th.default_frontage_limit_for_data(world.data()),
                defender_fort_level: fort_lvl,
                attacker_units: att_units,
                defender_units: def_units,
                attacker_doctrine: doctrine.clone(),
                defender_doctrine: book.doctrines.get(&def_pid).cloned().unwrap_or_default(),
                attacker_paladin_supplied: paladin_supply_ok,
                defender_paladin_supplied: book.paladin_supply_ok.get(&def_pid).copied().unwrap_or(true),
                attacker_extra_mult_bp: 10_000,
                defender_extra_mult_bp: if blockade_days >= 180 { 6_500 } else { 10_000 },
            },
            &mut dry_att_rem,
            &mut dry_def_rem,
        );
        let est_win_bp: u32 = if att_heads <= 0 {
            0
        } else if def_heads <= 0 {
            9_900
        } else {
            let sum = (dry_out.attacker_engaged_power + dry_out.defender_engaged_power).max(1);
            ((dry_out.attacker_engaged_power * 10_000) / sum).clamp(100, 9_900) as u32
        };
        let win_verdict = if att_heads <= 0 {
            "需先登舰配兵"
        } else if est_win_bp >= 6_500 {
            "胜算极高 · 推荐强攻"
        } else if est_win_bp >= 4_500 {
            "势均力敌 · 建议增援"
        } else {
            "强攻高损 · 需换克制兵种"
        };
        let sys_ok = can_orbit_land_now(world, polity_id, &pl.id, &def_pid, &pl.system_id);
        let defender_is_wild = crate::v2::wild_factions::is_wild_faction_polity(&def_pid);
        let at_war = defender_is_wild || crate::v2::military::polities_at_war(world, polity_id, &def_pid);
        let can_launch_now =
            in_orbit && att_heads > 0 && sys_ok && at_war && !book.active_campaigns.contains_key(&pl.id);

        let rec_branch_label = lookup_ground_unit_def(data, rec_branch.as_str())
            .map(|d| d.label_zh.as_str())
            .unwrap_or_else(|| rec_branch.as_str());
        let advice = if att_heads <= 0 {
            format!("请先在本国行星征募「{rec_branch_label}」并登舰编入突击舱。{rec_reason}")
        } else if !at_war {
            format!("当前尚未宣战：可在外交页对「{}」宣布清剿后派舰队入轨登陆。{rec_reason}", world.polities.get(&def_pid).map(|p| p.name.as_str()).unwrap_or(&def_pid))
        } else if !in_orbit {
            format!("请将「{best_fname}」调遣至该星系并击毁轨道星堡后发动登陆。{rec_reason}")
        } else {
            rec_reason
        };

        invasion_previews.push(ViewInvasionTargetPreview {
            planet_id: pl.id.clone(),
            planet_name: pl.name.clone(),
            system_id: pl.system_id.clone(),
            system_name: world
                .galaxy
                .systems
                .get(&pl.system_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| pl.system_id.clone()),
            defender_polity: def_pid.clone(),
            defender_name: world
                .polities
                .get(&def_pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| def_pid.clone()),
            is_wild_enclave,
            theater_label_zh: th.label_zh().to_string(),
            vacuum_toxic: vt,
            frontage_limit: th.default_frontage_limit_for_data(world.data()),
            fort_level: fort_lvl,
            defender_heads: def_heads,
            defender_summary_zh: def_summary,
            best_fleet_id: best_fid,
            best_fleet_name: best_fname,
            fleet_in_orbit: in_orbit,
            attacker_embarked_heads: att_heads,
            estimated_win_bp: est_win_bp,
            win_verdict_zh: win_verdict.to_string(),
            recommended_counter_branch: rec_branch.as_str().to_string(),
            recommended_counter_label_zh: rec_branch_label.to_string(),
            tactical_advice_zh: advice,
            can_launch_now,
        });
    }

    let counter_matrix = vec![
        ViewGroundCounterTip {
            theater_or_rule_zh: "舰内狭廊 / 零重力跳帮".into(),
            frontage_note_zh: "战宽 W=6（极窄瓶颈）".into(),
            winners_zh: "曜髓基因禁卫 (1.55×) · 裂舱破壁突击队 (1.50×)".into(),
            avoid_zh: "重装甲 / 重炮禁止入舱 (0×)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "开阔平原 / 沙海装甲战".into(),
            frontage_note_zh: "战宽 W=40（大兵团展开）".into(),
            winners_zh: "岩盾重装装甲 (1.40×) + 远震重炮 (1.35×) 反杀暴露禁卫".into(),
            avoid_zh: "孤军投放昂贵基因禁卫 (0.85× 且被重装/重炮 2.0× 克制)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "地下溶洞 / 坑道要塞".into(),
            frontage_note_zh: "战宽 W=18（地形伏击）".into(),
            winners_zh: "穴城工兵旅 (1.55× · 伏击重装甲 1.85×) · 基因禁卫 (1.38×)".into(),
            avoid_zh: "重装甲 (0.45×) / 远震重炮 (0.40×)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "极寒 / 熔岩 / 真空毒瘴".into(),
            frontage_note_zh: "独立真空生存门禁".into(),
            winners_zh: "寂空极境游骑兵 (1.45× + 全密封 1.10×) · 基因禁卫".into(),
            avoid_zh: "未密封驻界步军 / 穴城工兵（真空下攻防暴跌至 35%）".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "对抗裂隙熵蚀战团恐惧".into(),
            frontage_note_zh: "敌方光环 -25% 士气".into(),
            winners_zh: "曜髓基因禁卫（免疫恐惧且 1.90× 净蚀克制）".into(),
            avoid_zh: "低士气纯步军硬冲".into(),
        },
    ];

    ViewGroundWarfareSummary {
        doctrine,
        paladin_supply_ok,
        total_standing_heads,
        total_gene_paladins,
        total_embarked_heads,
        catalog,
        garrisons,
        active_campaigns,
        invasion_previews,
        counter_matrix,
    }
}

// ============================= 10. Comprehensive Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, V2RulesConfig};

    fn simulate_duel(
        theater: CombatTheater,
        vacuum_toxic: bool,
        frontage: i64,
        mut att: BTreeMap<GroundUnitKind, i64>,
        mut def: BTreeMap<GroundUnitKind, i64>,
    ) -> (i64, i64) {
        let mut r_a = BTreeMap::new();
        let mut r_d = BTreeMap::new();
        for _ in 0..80 {
            if att.values().sum::<i64>() <= 0 || def.values().sum::<i64>() <= 0 {
                break;
            }
            let out = resolve_front_round(
                &FrontCombatInput {
                    theater,
                    vacuum_toxic,
                    frontage_limit: frontage,
                    defender_fort_level: 0,
                    attacker_units: att.clone(),
                    defender_units: def.clone(),
                    attacker_doctrine: GroundDoctrineConfig::default(),
                    defender_doctrine: GroundDoctrineConfig::default(),
                    attacker_paladin_supplied: true,
                    defender_paladin_supplied: true,
                    attacker_extra_mult_bp: 10_000,
                    defender_extra_mult_bp: 10_000,
                },
                &mut r_a,
                &mut r_d,
            );
            for (k, d) in out.attacker_losses {
                if let Some(v) = att.get_mut(&k) {
                    *v = (*v - d).max(0);
                }
            }
            for (k, d) in out.defender_losses {
                if let Some(v) = def.get_mut(&k) {
                    *v = (*v - d).max(0);
                }
            }
        }
        (att.values().sum(), def.values().sum())
    }

    #[test]
    fn equal_cost_corridor_paladin_dominates_while_open_plains_armor_artillery_crushes_paladin() {
        // Equal-cost (~130 Cr) duel #1: Narrow Ship Corridor (W=6)
        // 200 GenePaladins (130 Cr) vs 2,600 VoidBreachers (130 Cr) -> GenePaladins MUST dominate!
        let mut att_cor = BTreeMap::new();
        att_cor.insert(GroundUnitKind::GenePaladin, 200);
        let mut def_cor = BTreeMap::new();
        def_cor.insert(GroundUnitKind::VoidBreacher, 2_600);
        let (pal_left, bre_left) =
            simulate_duel(CombatTheater::ShipCorridorZeroG, false, 6, att_cor, def_cor);
        assert!(
            pal_left >= 120 && bre_left == 0,
            "In tight ship corridor (W=6), equal-cost GenePaladins must dominate VoidBreachers (pal_left={pal_left}, bre_left={bre_left})"
        );

        // Equal-cost (~130 Cr) duel #2: Open Plains (W=40)
        // 200 GenePaladins (130 Cr) vs 700 MechanizedArmor (70 Cr) + 660 SiegeArtillery (60 Cr)
        // -> Combined-Arms Armor + Artillery MUST crush GenePaladins in open terrain (proving ZERO strictly dominant branch)!
        let mut att_open = BTreeMap::new();
        att_open.insert(GroundUnitKind::GenePaladin, 200);
        let mut def_open = BTreeMap::new();
        def_open.insert(GroundUnitKind::MechanizedArmor, 700);
        def_open.insert(GroundUnitKind::SiegeArtillery, 660);
        let (pal_open, combined_open) =
            simulate_duel(CombatTheater::OpenPlainsArid, false, 40, att_open, def_open);
        assert!(
            pal_open == 0 && combined_open >= 700,
            "In open plains (W=40), equal-cost Armor+Artillery must crush GenePaladins (pal_open={pal_open}, combined={combined_open})"
        );

        // Non-transitive closure #3: VoidBreachers / ExoHazmatRangers shred isolated SiegeArtillery!
        let mut att_flank = BTreeMap::new();
        att_flank.insert(GroundUnitKind::ExoHazmatRanger, 1_000);
        let mut def_arty = BTreeMap::new();
        def_arty.insert(GroundUnitKind::SiegeArtillery, 1_000);
        let (rng_left, arty_left) =
            simulate_duel(CombatTheater::ExtremeCold, false, 26, att_flank, def_arty);
        assert!(
            rng_left >= 600 && arty_left == 0,
            "ExoHazmatRangers must crush SiegeArtillery in ExtremeCold (rng={rng_left}, arty={arty_left})"
        );
    }

    #[test]
    fn biome_adaptability_and_vacuum_survival_gate_favor_specialists() {
        // Subterranean Cavern: SubterraneanSappers beat equal-headcount MechanizedArmor!
        let mut sap = BTreeMap::new();
        sap.insert(GroundUnitKind::SubterraneanSapper, 1_000);
        let mut arm = BTreeMap::new();
        arm.insert(GroundUnitKind::MechanizedArmor, 1_000);
        let (sap_left, arm_left) =
            simulate_duel(CombatTheater::SubterraneanCavern, false, 18, sap, arm);
        assert!(
            sap_left > 0 && arm_left == 0,
            "SubterraneanSappers must defeat MechanizedArmor in subterranean caves (sap={sap_left}, arm={arm_left})"
        );

        // Vacuum/Toxic hazard: sealed ExoHazmatRangers obliterate unsealed LineInfantry!
        let mut exo = BTreeMap::new();
        exo.insert(GroundUnitKind::ExoHazmatRanger, 1_000);
        let mut line = BTreeMap::new();
        line.insert(GroundUnitKind::LineInfantry, 2_000);
        let (exo_left, line_left) =
            simulate_duel(CombatTheater::SubterraneanCavern, true, 24, exo, line);
        assert!(
            exo_left >= 700 && line_left == 0,
            "Sealed ExoHazmatRangers must obliterate 2x unsealed LineInfantry in Vacuum/Toxic (exo={exo_left}, line={line_left})"
        );
    }

    #[test]
    fn ground_recruitment_gene_paladin_washout_embark_and_zero_drift() {
        let mut w = new_world_v2(
            "ground_test_room".into(),
            &GalaxySpec {
                map_seed: "ground_seed_99".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let rid = w.room_id.clone();

        // Give capital plenty of naval_reserve_persons via legitimate transfer from civilian_persons (exact 0 drift)
        let pool_before = w.polities[&pid].pop_pools[&cap_pid].total_persons();
        if let Some(pp) = w.polities.get_mut(&pid).and_then(|p| p.pop_pools.get_mut(&cap_pid)) {
            pp.civilian_persons -= 5_000;
            pp.naval_reserve_persons += 5_000;
        }

        // Configure doctrine & recruit 1 batch of GenePaladin (1,000 -> 100 elites + 900 washout back to reserve!)
        let r0 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 1,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::ConfigureGroundDoctrine {
                    training_rigor: "standard".into(),
                    env_kit: "zero_g_boarding".into(),
                    paladin_lineage: "boarding_vanguard".into(),
                },
            },
        );
        assert!(r0.ok, "{}", r0.message);

        let r1 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 2,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::RecruitGroundRegiment {
                    planet_id: cap_pid.clone(),
                    unit_kind: "gene_paladin".into(),
                    count_k: 1,
                },
            },
        );
        assert!(r1.ok, "{}", r1.message);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].ground_training_persons, 1_000);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].total_persons(), pool_before);

        // Fast-forward training order completion
        w.governance
            .ground_warfare
            .planet_forces
            .get_mut(&cap_pid)
            .unwrap()
            .training_queue[0]
            .days_left = 1;
        step_day_v2(&mut w, &V2AiWeights::default()).unwrap();

        let pp_after = &w.polities[&pid].pop_pools[&cap_pid];
        assert_eq!(pp_after.ground_training_persons, 0);
        assert_eq!(pp_after.ground_garrison_persons, 100);
        assert_eq!(
            pp_after.total_persons(),
            pool_before,
            "GenePaladin 1,000 -> 100 elites + 900 washout must have ZERO person drift!"
        );

        // Embark the 100 GenePaladins onto starter cruiser!
        let cruiser_id = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()) && s.specs.hull_class.is_capital())
            .unwrap()
            .id
            .clone();
        let r2 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid,
                server_seq: 3,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::EmbarkGroundForces {
                    planet_id: cap_pid.clone(),
                    ship_id: cruiser_id.clone(),
                    unit_kind: "gene_paladin".into(),
                    heads: 100,
                },
            },
        );
        assert!(r2.ok, "{}", r2.message);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].ground_garrison_persons, 0);
        assert_eq!(
            w.governance.ground_warfare.ship_ground_slices[&cruiser_id][0].unit_kind,
            GroundUnitKind::GenePaladin
        );
        assert_eq!(
            w.governance.ground_warfare.ship_ground_slices[&cruiser_id][0].heads,
            100
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    fn make_phase1_world(seed: &str) -> (WorldV2, PolityId, PolityId) {
        let mut w = new_world_v2(
            "ground_phase1_room".into(),
            &GalaxySpec {
                map_seed: seed.into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let att = w.player_polity_id.clone();
        let def = w
            .polities
            .keys()
            .find(|k| *k != &att && !crate::v2::wild_factions::is_non_civilized_polity(k))
            .unwrap()
            .clone();
        // Set formal bilateral war state cleanly
        w.polities
            .get_mut(&att)
            .unwrap()
            .diplomacy
            .insert(def.clone(), crate::v2::types::DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut(&def)
            .unwrap()
            .diplomacy
            .insert(att.clone(), crate::v2::types::DiplomaticState::War { war_score_bp: 0 });
        crate::v2::occupation::bump_war_epoch(&mut w, &att, &def);
        (w, att, def)
    }

    fn seed_embarked_ground_troops(
        w: &mut WorldV2,
        polity_id: &str,
        fleet_id: &str,
        unit_kind: GroundUnitKind,
        heads: i64,
    ) {
        let cap_pid = w.polities[polity_id].capital_planet_id.clone();
        let ship_id = w.polities[polity_id].fleets[fleet_id].ship_ids[0].clone();
        if let Some(pp) = w
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&cap_pid))
        {
            pp.civilian_persons -= heads;
            pp.naval_reserve_persons += heads;
        }
        embark_persons_to_ship(
            w,
            polity_id,
            &cap_pid,
            &ship_id,
            ShipCohortRole::Marine,
            heads,
        )
        .unwrap();
        let slices = w
            .governance
            .ground_warfare
            .ship_ground_slices
            .entry(ship_id.clone())
            .or_default();
        slices.push(GroundUnitSlice {
            origin_planet: cap_pid,
            unit_kind,
            custom_unit_id: None,
            heads,
        });
        normalize_slices(slices);
        reconcile_ship_ground_slices(w, &ship_id);
        crate::v2::force_transfer::sync_ship_deck_cell_cohorts(w, &ship_id);
    }

    fn relocate_fleet_for_test(w: &mut WorldV2, polity_id: &str, fleet_id: &str, sys_id: &str) {
        let sids = w.polities[polity_id].fleets[fleet_id].ship_ids.clone();
        if let Some(f) = w
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.fleets.get_mut(fleet_id))
        {
            f.system_id = sys_id.to_string();
            f.route.clear();
            f.travel_days_left = 0;
        }
        for sid in sids {
            if let Some(s) = w.assets.ships.get_mut(&sid) {
                s.location = LocationId::System(sys_id.to_string());
            }
        }
    }

    #[test]
    fn detached_landing_prevents_double_invasion_and_preserves_zero_drift() {
        let (mut w, att, def) = make_phase1_world("phase1_detach_seed_1");
        let att_cap = w.polities[&att].capital_planet_id.clone();
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl1 = w.polities[&def].capital_planet_id.clone();

        // Ensure a 2nd operational enemy planet exists in `def_sys` so we can attempt a simultaneous double-invasion!
        let def_pl2 = format!("{def_pl1}_twin");
        let mut pl2 = w.galaxy.planets[&def_pl1].clone();
        pl2.id = def_pl2.clone();
        pl2.name = "双子殖民星".into();
        pl2.stage = ColonizationStage::Operational;
        pl2.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(def_pl2.clone(), pl2);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(def_pl2.clone());

        // Clear enemy fleets from `def_sys` and grant orbital control to `att`
        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        let att_sys = w.polities[&att].capital_system_id.clone();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }

        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::VoidBreacher, 1_000);
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);

        let pool_total_before = w.polities[&att].pop_pools[&att_cap].total_persons();
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // First landing MUST succeed and atomically detach all 1,000 VoidBreachers from the fleet!
        let ok1 = launch_planetary_invasion(&mut w, &att, &def_pl1, &att_fid);
        assert!(ok1.is_ok(), "first invasion should succeed: {ok1:?}");
        assert_eq!(w.governance.ground_warfare.human_landings_launched, 1);
        let camp = &w.governance.ground_warfare.active_campaigns[&def_pl1];
        assert!(camp.uses_detached_slices);
        assert_eq!(
            camp.attacker_slices.iter().map(|s| s.heads).sum::<i64>(),
            1_000
        );
        assert_eq!(
            fleet_embarked_heads_readonly(&w, &w.polities[&att].fleets[&att_fid].ship_ids),
            0,
            "fleet must hold 0 embarked troops after atomic landing detachment"
        );
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            pool_total_before,
            "detachment must conserve total_persons with 0 drift"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Second simultaneous landing by the SAME fleet on Planet 2 MUST FAIL (closes Codex B2!)
        let err2 = launch_planetary_invasion(&mut w, &att, &def_pl2, &att_fid);
        assert!(
            err2.is_err(),
            "same fleet must NOT be able to double-invade a second planet simultaneously"
        );

        // Step combat to conquest completion (undefended planet -> fast pacification)
        for _ in 0..30 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&def_pl1)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert!(
            !w.governance
                .ground_warfare
                .active_campaigns
                .contains_key(&def_pl1),
            "campaign on def_pl1 should conclude"
        );
        assert_eq!(
            w.governance.ground_warfare.planet_forces[&def_pl1]
                .surface_controller
                .as_deref(),
            Some(att.as_str())
        );
        assert_eq!(w.governance.ground_warfare.human_conquests_completed, 1);
        assert_ne!(
            w.governance.ground_warfare.branches_fought_mask & GroundUnitKind::VoidBreacher.bit_mask(),
            0
        );
        // System has 2 operational planets and only 1 is captured -> MUST NOT be fully occupied yet!
        assert_eq!(w.galaxy.systems[&def_sys].occupied_by, None);
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            pool_total_before
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn zero_control_power_cannot_advance_occupation_progress() {
        let (mut w, att, def) = make_phase1_world("phase1_ctrl_gate_seed");
        let def_pl = w.polities[&def].capital_planet_id.clone();
        let def_sys = w.polities[&def].capital_system_id.clone();

        // Insert a campaign whose only attacker unit (`MechanizedArmor`) is undeployable in `ShipCorridorZeroG`,
        // yielding `attacker_control_power == 0` even against 0 defenders!
        w.governance.ground_warfare.active_campaigns.insert(
            def_pl.clone(),
            PlanetaryGroundCampaign {
                campaign_id: "gcmp_zero_ctrl".into(),
                planet_id: def_pl.clone(),
                system_id: def_sys,
                attacker_polity: att.clone(),
                attacker_fleet_id: "flt_none".into(),
                defender_polity: def.clone(),
                theater: CombatTheater::ShipCorridorZeroG,
                vacuum_toxic: false,
                started_day: w.clock.day,
                days_elapsed: 0,
                target_is_wild_enclave: false,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: Vec::new(),
                attacker_slices: vec![OwnedGroundSlice {
                    owner_polity: att.clone(),
                    origin_planet: def_pl.clone(),
                    unit_kind: GroundUnitKind::MechanizedArmor,
                    custom_unit_id: None,
                    heads: 500,
                    is_non_human: true,
                    carrying_sample: false,
                }],
                is_wild_attacker: false,
                is_domestic_uprising: false,
                is_liberation: false,
                uses_detached_slices: true,
                active_unit_bits: sc_v2_data::types::UnitBitSet::EMPTY,
            },
        );
        for _ in 0..5 {
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(
            w.governance.ground_warfare.active_campaigns[&def_pl].occupation_progress_bp,
            0,
            "control_power == 0 MUST NOT advance occupation_progress_bp!"
        );
    }

    #[test]
    fn self_liberation_of_wild_occupied_planet_restores_surface_controller_with_zero_drift() {
        let (mut w, human_pid, _other) = make_phase1_world("phase1_self_lib_seed");
        let cap_pl = w.polities[&human_pid].capital_planet_id.clone();
        let cap_sys = w.polities[&human_pid].capital_system_id.clone();

        // Add a second operational human colony so Y045 last-colony guard allows wild seizure of colony #2!
        let col2_id = format!("{cap_pl}_frontier");
        let mut col2 = w.galaxy.planets[&cap_pl].clone();
        col2.id = col2_id.clone();
        col2.name = "边疆矿星".into();
        col2.stage = ColonizationStage::Operational;
        col2.owner_polity = Some(human_pid.clone());
        w.galaxy.planets.insert(col2_id.clone(), col2);
        w.galaxy
            .systems
            .get_mut(&cap_sys)
            .unwrap()
            .planet_ids
            .push(col2_id.clone());

        // Step 1: Wild Faction (`ironfang_holds`) invades & conquers `col2_id`
        let wild_pid = crate::v2::wild_factions::WILD_IRONFANG_ID;
        let mut wild_units = BTreeMap::new();
        wild_units.insert(GroundUnitKind::IronfangMob, 600);
        let r_wild = launch_wild_planetary_invasion(&mut w, wild_pid, &col2_id, wild_units, false);
        assert!(r_wild.is_ok(), "wild invasion launch must succeed: {r_wild:?}");
        assert_eq!(w.governance.ground_warfare.wild_landings_launched, 1);

        let cap_pool_before = w.polities[&human_pid].pop_pools[&cap_pl].total_persons();
        for _ in 0..30 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(
            w.governance.ground_warfare.planet_forces[&col2_id]
                .surface_controller
                .as_deref(),
            Some(wild_pid)
        );
        assert!(
            !w.governance.ground_warfare.planet_forces[&col2_id]
                .wild_occupier_garrison
                .is_empty(),
            "wild occupier garrison must persist for liberation combat"
        );
        assert_eq!(w.governance.ground_warfare.wild_conquests_completed, 1);
        assert_eq!(
            w.polities[&human_pid].pop_pools[&cap_pl].total_persons(),
            cap_pool_before
        );

        // Step 2: Legal human owner launches self-liberation against its OWN wild-occupied planet!
        let fid = w.polities[&human_pid]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(
            &mut w,
            &human_pid,
            &fid,
            GroundUnitKind::VoidBreacher,
            2_000,
        );
        relocate_fleet_for_test(&mut w, &human_pid, &fid, &cap_sys);

        let r_lib = launch_planetary_invasion(&mut w, &human_pid, &col2_id, &fid);
        assert!(
            r_lib.is_ok(),
            "legal owner MUST be allowed to self-liberate wild-occupied planet: {r_lib:?}"
        );
        assert!(w.governance.ground_warfare.active_campaigns[&col2_id].is_liberation);
        assert!(!w.governance.ground_warfare.active_campaigns[&col2_id].target_is_wild_enclave);

        for _ in 0..60 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        let pf = &w.governance.ground_warfare.planet_forces[&col2_id];
        assert_eq!(pf.surface_controller, None, "surface_controller must reset to None on liberation");
        assert!(
            pf.wild_occupier_garrison.is_empty(),
            "wild occupier garrison must clear on liberation"
        );
        assert!(
            !pf.garrison_slices.is_empty(),
            "surviving liberating troops must remain garrisoned on liberated colony"
        );
        assert_eq!(w.governance.ground_warfare.liberations_completed, 1);
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn occupation_derivation_uninhabited_vs_operational_and_partial_peace_cleanup() {
        let (mut w, att, def) = make_phase1_world("phase1_occ_peace_seed");
        let att_cap = w.polities[&att].capital_planet_id.clone();

        // 1. Uninhabited outpost system owned by `def` -> starbase down + orbital control => immediate occupation!
        let empty_sys_id = "sys_uninhabited_outpost".to_string();
        let mut empty_sys = w.galaxy.systems.values().next().unwrap().clone();
        empty_sys.id = empty_sys_id.clone();
        empty_sys.name = "无人哨站星系".into();
        empty_sys.owner_polity = Some(def.clone());
        empty_sys.occupied_by = None;
        empty_sys.orbital_control_by = Some(att.clone());
        empty_sys.starbase_hp = 0;
        empty_sys.planet_ids.clear();
        w.galaxy.systems.insert(empty_sys_id.clone(), empty_sys);

        let occ_empty = crate::v2::occupation::derive_system_occupation(&mut w, &empty_sys_id);
        assert_eq!(
            occ_empty.as_deref(),
            Some(att.as_str()),
            "uninhabited system must become occupied immediately upon orbital control"
        );

        // 2. Multi-planet operational system owned by `def`: partial surface capture + active campaign on planet 2
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl1 = w.polities[&def].capital_planet_id.clone();
        let def_pl2 = format!("{def_pl1}_second");
        let mut pl2 = w.galaxy.planets[&def_pl1].clone();
        pl2.id = def_pl2.clone();
        pl2.name = "次级殖民星".into();
        pl2.stage = ColonizationStage::Operational;
        pl2.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(def_pl2.clone(), pl2);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(def_pl2.clone());

        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        let att_sys = w.polities[&att].capital_system_id.clone();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }
        // Only orbital control -> NOT occupied yet!
        assert_eq!(
            crate::v2::occupation::derive_system_occupation(&mut w, &def_sys),
            None
        );

        // Partially occupy `def_pl1` only -> STILL NOT occupied!
        w.governance.ground_warfare.planet_forces.insert(
            def_pl1.clone(),
            PlanetGroundForces {
                planet_id: def_pl1.clone(),
                surface_controller: Some(att.clone()),
                ..Default::default()
            },
        );
        assert_eq!(
            crate::v2::occupation::derive_system_occupation(&mut w, &def_sys),
            None
        );

        // Launch an active invasion on `def_pl2`, then conclude war via peace cleanup!
        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::LineInfantry, 1_000);
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);
        let cap_pool_before = w.polities[&att].pop_pools[&att_cap].total_persons();
        launch_planetary_invasion(&mut w, &att, &def_pl2, &att_fid).unwrap();
        assert!(polity_has_active_invasion_lock(&w, &att, &def));

        // Peace cleanup: conclude active campaigns + clear partial/orbital occupations!
        crate::v2::occupation::clear_war_pair_occupations(&mut w, &att, &def);
        conclude_ground_campaigns_for_war_pair(&mut w, &att, &def);

        assert!(w.governance.ground_warfare.active_campaigns.is_empty());
        assert_eq!(w.governance.ground_warfare.planet_forces[&def_pl1].surface_controller, None);
        assert_eq!(w.galaxy.systems[&def_sys].orbital_control_by, None);
        assert_eq!(w.galaxy.systems[&def_sys].occupied_by, None);
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            cap_pool_before,
            "peace ceasefire return must maintain 0 persons drift"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn orbital_bombardment_subterranean_resistance_and_daily_ai_invasion_task() {
        let (mut w, att, def) = make_phase1_world("phase1_orbit_ai_seed");
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl = w.polities[&def].capital_planet_id.clone();
        let att_sys = w.polities[&att].capital_system_id.clone();

        // Make `att` AI-controlled so `step_ai_daily_ground_invasions` drives it
        w.polities.get_mut(&att).unwrap().controller = ControllerKind::Ai {
            profile: "balanced".into(),
        };

        // Clear enemy fleets from `def_sys`, grant orbital control, and set a 2nd subterranean planet for comparison
        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        let cave_pl = format!("{def_pl}_cave");
        let mut cpl = w.galaxy.planets[&def_pl].clone();
        cpl.id = cave_pl.clone();
        cpl.name = "坑道要塞星".into();
        cpl.planet_class = "alpine".into(); // resolves to SubterraneanCavern (75% orbital bombardment resistance!)
        cpl.stage = ColonizationStage::Operational;
        cpl.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(cave_pl.clone(), cpl);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(cave_pl.clone());
        w.galaxy.planets.get_mut(&def_pl).unwrap().planet_class = "continental".into();

        for pid in [&def_pl, &cave_pl] {
            w.governance.ground_warfare.planet_forces.insert(
                pid.clone(),
                PlanetGroundForces {
                    planet_id: pid.clone(),
                    fort_level: 3,
                    ..Default::default()
                },
            );
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }
        crate::v2::occupation::set_orbital_operation(
            &mut w,
            &att,
            &def_sys,
            OrbitalStance::HeavySiege,
        )
        .unwrap();

        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);

        // Step 10 days of HeavySiege bombardment: normal planet takes 4x fort damage of SubterraneanCavern!
        for _ in 0..10 {
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(w.governance.occupation.blockade_days_by_planet[&def_pl], 10);
        assert_eq!(w.governance.occupation.blockade_days_by_planet[&cave_pl], 10);
        let dmg_open = w
            .governance
            .occupation
            .fort_damage_bp_by_planet
            .get(&def_pl)
            .copied()
            .unwrap_or(0)
            + (3u32.saturating_sub(w.governance.ground_warfare.planet_forces[&def_pl].fort_level as u32)) * 10_000;
        let dmg_cave = w
            .governance
            .occupation
            .fort_damage_bp_by_planet
            .get(&cave_pl)
            .copied()
            .unwrap_or(0)
            + (3u32.saturating_sub(w.governance.ground_warfare.planet_forces[&cave_pl].fort_level as u32)) * 10_000;
        assert!(
            dmg_open >= dmg_cave * 3,
            "SubterraneanCavern must resist ~75% of orbital bombardment (open={dmg_open}, cave={dmg_cave})"
        );

        // Now embark 1,000 VoidBreachers on `att_fid` and verify `step_ai_daily_ground_invasions` locks fleet & launches immediately!
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::VoidBreacher, 1_000);
        let daily_cmds = step_ai_daily_ground_invasions(&mut w);
        assert!(
            fleet_is_locked_to_invasion_task(&w, &att, &att_fid),
            "assigned AI invasion fleet must be locked until Land handoff"
        );
        assert!(
            daily_cmds.iter().any(|(_, cmd)| matches!(
                cmd,
                SeatCommand::LaunchPlanetaryInvasion { attacker_fleet_id, .. } if attacker_fleet_id == &att_fid
            )),
            "daily AI ground invasion step must immediately emit LaunchPlanetaryInvasion when fleet with >=400 troops holds clear orbit!"
        );
    }

    #[test]
    fn p3_open_unit_bitset_modded_22nd_unit_recruits_embarks_and_fights() {
        use sc_v2_data::types::{CompiledV2Data, GroundUnitDef, UnitBitSet, UnitCounterRule};

        // 1. Construct a staged CompiledV2Data containing a brand-new 22nd human-recruitable unit
        //    with custom JSON theater_adaptability_bp and counter_rules against "ironfang_mob".
        let mut staged_data = (*CompiledV2Data::official_base()).clone();
        assert_eq!(staged_data.ground_units.len(), 21);

        let mut custom_bom = BTreeMap::new();
        custom_bom.insert("alloys".to_string(), 2);
        custom_bom.insert("superconductors".to_string(), 1);

        let mut custom_adapt = BTreeMap::new();
        custom_adapt.insert("ship_corridor_zero_g".to_string(), 15_000);
        custom_adapt.insert("urban_metropolis".to_string(), 16_000);
        custom_adapt.insert("open_plains_arid".to_string(), 14_500);
        custom_adapt.insert("extreme_cold".to_string(), 13_000);
        custom_adapt.insert("extreme_heat_volcanic".to_string(), 13_000);
        custom_adapt.insert("subterranean_cavern".to_string(), 12_500);

        staged_data.ground_units.insert(
            "orbital_drop_commando".to_string(),
            GroundUnitDef {
                id: "orbital_drop_commando".to_string(),
                label_zh: "轨降突击伞兵".to_string(),
                faction_tag: "human".to_string(),
                is_human_recruitable: true,
                attack_per_100: 22,
                defense_per_100: 18,
                control_per_100: 9,
                frontage_per_100: 1,
                train_days: 30,
                recruit_cost_mcr: 45_000,
                monthly_upkeep_mcr_per_100: 500,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: custom_bom,
                force_tier: 3,
                armor_tier: 380,
                penetration: 360,
                fort_breach_bp: 1800,
                shock_pressure: 220,
                cohesion: 750,
                theater_adaptability_bp: custom_adapt,
                counter_rules: vec![UnitCounterRule {
                    target_id: "ironfang_mob".to_string(),
                    scope: "any".to_string(),
                    mult_bp: 24_000,
                }],
                role_summary_zh: "模组新增第22号人类轨降精锐，高适配全战区且专克铁牙裂颅潮".to_string(),
            },
        );
        staged_data.dense_id_tables.ground_unit_ids =
            staged_data.ground_units.keys().cloned().collect();
        let staged = std::sync::Arc::new(staged_data);

        // 2. Verify dense index fits inside UnitBitSet([u64; 2]) and JSON lookup helpers honor custom rules!
        let modded_idx = staged
            .ground_unit_dense_index("orbital_drop_commando")
            .expect("22nd modded unit must receive a dense index");
        assert!(modded_idx < UnitBitSet::MAX_UNITS);
        let mut probe_bits = UnitBitSet::EMPTY;
        probe_bits.insert(modded_idx);
        assert!(probe_bits.contains(modded_idx));
        assert!(probe_bits.count() >= 1);

        assert_eq!(
            unit_theater_adaptability_bp(
                &staged,
                "orbital_drop_commando",
                CombatTheater::UrbanMetropolis
            ),
            16_000
        );
        assert_eq!(
            unit_counter_mult_bp(
                &staged,
                "orbital_drop_commando",
                "ironfang_mob",
                CombatTheater::UrbanMetropolis
            ),
            24_000
        );

        // Direct open-combat comparison verifying custom counter_rules & UnitBitSet tracking
        let mut r_a1 = BTreeMap::new();
        let mut r_d1 = BTreeMap::new();
        let commando_round = resolve_front_round_with_data(
            &staged,
            &OpenFrontCombatInput {
                theater: CombatTheater::UrbanMetropolis,
                vacuum_toxic: false,
                frontage_limit: 30,
                defender_fort_level: 0,
                attacker_units: BTreeMap::from([("orbital_drop_commando".to_string(), 1_000)]),
                defender_units: BTreeMap::from([("ironfang_mob".to_string(), 1_000)]),
                attacker_doctrine: GroundDoctrineConfig::default(),
                defender_doctrine: GroundDoctrineConfig::default(),
                attacker_paladin_supplied: true,
                defender_paladin_supplied: true,
                attacker_extra_mult_bp: 10_000,
                defender_extra_mult_bp: 10_000,
            },
            &mut r_a1,
            &mut r_d1,
        );
        let mut r_a2 = BTreeMap::new();
        let mut r_d2 = BTreeMap::new();
        let line_round = resolve_front_round_with_data(
            &staged,
            &OpenFrontCombatInput {
                theater: CombatTheater::UrbanMetropolis,
                vacuum_toxic: false,
                frontage_limit: 30,
                defender_fort_level: 0,
                attacker_units: BTreeMap::from([("line_infantry".to_string(), 1_000)]),
                defender_units: BTreeMap::from([("ironfang_mob".to_string(), 1_000)]),
                attacker_doctrine: GroundDoctrineConfig::default(),
                defender_doctrine: GroundDoctrineConfig::default(),
                attacker_paladin_supplied: true,
                defender_paladin_supplied: true,
                attacker_extra_mult_bp: 10_000,
                defender_extra_mult_bp: 10_000,
            },
            &mut r_a2,
            &mut r_d2,
        );
        assert!(
            commando_round.active_unit_bits.contains(modded_idx)
                && commando_round.active_unit_bits.count() == 2,
            "resolve_front_round_with_data must populate UnitBitSet with both modded & base combatants"
        );
        let commando_kills = commando_round
            .defender_losses
            .get("ironfang_mob")
            .copied()
            .unwrap_or(0);
        let line_kills = line_round
            .defender_losses
            .get("ironfang_mob")
            .copied()
            .unwrap_or(0);
        assert!(
            commando_kills > line_kills * 3,
            "modded orbital_drop_commando (16000 adapt + 24000 counter) must heavily outperform line_infantry vs ironfang_mob (commando={commando_kills}, line={line_kills})"
        );

        // 3. Attach staged CompiledV2Data to a live WorldV2 and verify catalog projection lists the 22nd unit!
        let (mut w, att, _def) = make_phase1_world("p3_open_modded_22nd_unit_seed");
        w.runtime_data = Some(staged.clone());
        let cap_pid = w.polities[&att].capital_planet_id.clone();
        let cap_sys = w.polities[&att].capital_system_id.clone();

        let view_before = project_ground_warfare_summary(&w, &att);
        assert_eq!(
            view_before.catalog.len(),
            8,
            "project_ground_warfare_summary catalog must include all 7 base + 1 modded human-recruitable units"
        );
        assert!(
            view_before
                .catalog
                .iter()
                .any(|row| row.unit_kind == "orbital_drop_commando" && row.label_zh == "轨降突击伞兵"),
            "SeatView catalog must automatically surface modded 22nd unit orbital_drop_commando"
        );

        // 4. Recruit "orbital_drop_commando", graduate training, and verify 0 mCr SFC & 0 persons drift!
        let pool_before = w.polities[&att].pop_pools[&cap_pid].total_persons();
        if let Some(pp) = w
            .polities
            .get_mut(&att)
            .and_then(|p| p.pop_pools.get_mut(&cap_pid))
        {
            pp.civilian_persons -= 3_000;
            pp.naval_reserve_persons += 3_000;
        }
        let rec_msg = recruit_ground_regiment(&mut w, &att, &cap_pid, "orbital_drop_commando", 1)
            .expect("recruiting modded 22nd unit must succeed");
        assert!(rec_msg.contains("轨降突击伞兵"));
        assert_eq!(
            w.governance.ground_warfare.planet_forces[&cap_pid].training_queue[0]
                .canonical_unit_id(),
            "orbital_drop_commando"
        );
        w.governance
            .ground_warfare
            .planet_forces
            .get_mut(&cap_pid)
            .unwrap()
            .training_queue[0]
            .days_left = 1;
        step_ground_warfare_day(&mut w).unwrap();

        assert_eq!(
            w.polities[&att].pop_pools[&cap_pid].total_persons(),
            pool_before,
            "training graduation must preserve exact 0 persons drift"
        );
        assert!(
            w.governance.ground_warfare.planet_forces[&cap_pid]
                .garrison_slices
                .iter()
                .any(|s| s.canonical_unit_id() == "orbital_drop_commando" && s.heads == 1_000),
            "graduated 22nd modded unit must enter planet garrison_slices intact"
        );
        w.ledger.verify_invariants().unwrap();

        // 5. Embark onto a royal warship and verify corridor-deployable boarding detach & multipliers!
        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        relocate_fleet_for_test(&mut w, &att, &att_fid, &cap_sys);
        let carrier_ship_id = w.polities[&att].fleets[&att_fid].ship_ids[0].clone();

        let emb_msg = embark_ground_forces(
            &mut w,
            &att,
            &cap_pid,
            &carrier_ship_id,
            "orbital_drop_commando",
            1_000,
        )
        .expect("embarking modded 22nd unit onto ship must succeed");
        assert!(emb_msg.contains("轨降突击伞兵"));
        assert!(
            w.governance.ground_warfare.ship_ground_slices[&carrier_ship_id]
                .iter()
                .any(|s| s.canonical_unit_id() == "orbital_drop_commando" && s.heads == 1_000),
            "embarked ship_ground_slices must retain canonical modded unit ID"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        let (corridor_att_mult, _) = evaluate_boarding_unit_multipliers(
            &mut w,
            &att,
            &[carrier_ship_id.clone()],
            crate::v2::wild_factions::WILD_IRONFANG_ID,
            &carrier_ship_id,
            false,
            1,
            6,
        );
        assert!(
            corridor_att_mult > 15_000,
            "embarked modded orbital_drop_commando must leverage JSON corridor adaptability in boarding eval (got {corridor_att_mult})"
        );

        // 6. Launch planetary liberation battle against ironfang_mob on a wild-occupied colony and fight to victory!
        let col2_id = format!("{cap_pid}_mod_dropzone");
        let mut col2 = w.galaxy.planets[&cap_pid].clone();
        col2.id = col2_id.clone();
        col2.name = "轨降试炼星".into();
        col2.stage = ColonizationStage::Operational;
        col2.owner_polity = Some(att.clone());
        w.galaxy.planets.insert(col2_id.clone(), col2);
        w.galaxy
            .systems
            .get_mut(&cap_sys)
            .unwrap()
            .planet_ids
            .push(col2_id.clone());
        w.governance.ground_warfare.planet_forces.insert(
            col2_id.clone(),
            PlanetGroundForces {
                planet_id: col2_id.clone(),
                fort_level: 1,
                surface_controller: Some(crate::v2::wild_factions::WILD_IRONFANG_ID.to_string()),
                wild_occupier_garrison: BTreeMap::from([(GroundUnitKind::IronfangMob, 1_000)]),
                ..Default::default()
            },
        );

        let inv_msg = launch_planetary_invasion(&mut w, &att, &col2_id, &att_fid)
            .expect("launching planetary invasion with modded 22nd unit must succeed");
        assert!(!inv_msg.is_empty());
        assert!(
            w.governance.ground_warfare.active_campaigns[&col2_id]
                .attacker_slices
                .iter()
                .any(|s| s.canonical_unit_id() == "orbital_drop_commando" && s.heads == 1_000),
            "detached invasion campaign slices must carry modded orbital_drop_commando"
        );

        for _ in 0..50 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert!(
            !w.governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id),
            "modded orbital_drop_commando must decisively liberate col2_id from ironfang_mob"
        );
        let pf_col2 = &w.governance.ground_warfare.planet_forces[&col2_id];
        assert_eq!(pf_col2.surface_controller, None);
        assert!(pf_col2.wild_occupier_garrison.is_empty());
        let surviving_commando: i64 = pf_col2
            .garrison_slices
            .iter()
            .filter(|s| s.canonical_unit_id() == "orbital_drop_commando")
            .map(|s| s.heads)
            .sum();
        assert!(
            surviving_commando >= 500,
            "modded orbital_drop_commando with 2.4x counter must crush equal ironfang_mob (surviving={surviving_commando})"
        );
        assert!(
            w.governance
                .ground_warfare
                .active_unit_bits
                .contains(modded_idx),
            "GroundWarfareBook::active_unit_bits must record modded 22nd unit bit"
        );
        assert!(
            w.governance.ground_warfare.active_unit_bits.count() >= 2,
            "GroundWarfareBook::active_unit_bits must record both attacker modded unit and ironfang_mob"
        );

        let view_after = project_ground_warfare_summary(&w, &att);
        assert!(
            view_after
                .garrisons
                .iter()
                .any(|g| g.planet_id == col2_id && g.units_summary_zh.contains("轨降突击伞兵")),
            "projected garrison summary must display modded unit label_zh from world.data()"
        );

        // 7. Verify exact 0 mCr SFC drift & exact 0 persons cohort conservation!
        let combat_deaths = 1_000 - surviving_commando;
        assert_eq!(
            w.polities[&att].pop_pools[&cap_pid].total_persons() + combat_deaths,
            pool_before,
            "exact natural-person conservation across recruit -> embark -> land -> combat (0 persons drift)"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn boarding_and_ground_lua_hot_reload_drives_ground_recruitment_and_baked_fort_luts() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::types::{GalaxySpec, V2RulesConfig};
        use std::sync::Arc;

        let mut w = new_world_v2(
            "gw_lua_override_room".into(),
            &GalaxySpec {
                map_seed: "gw_lua_override_seed".into(),
                system_count: 32,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        if let Some(pool) = w
            .polities
            .get_mut(&pid)
            .and_then(|p| p.pop_pools.get_mut(&cap_pl))
        {
            pool.civilian_persons -= 5_000;
            pool.naval_reserve_persons += 5_000;
        }

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-ground-lua-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/boarding_and_ground/ground_warfare/paladin_crucible_output_heads",
            )
            .expect("paladin_crucible_output_heads pointer must exist") = serde_json::json!(250);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/boarding_and_ground/ground_warfare/fort_def_power_per_level_bp",
            )
            .expect("fort_def_power_per_level_bp pointer must exist") = serde_json::json!(2_500);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        assert_eq!(
            w.luts()
                .baked_rules
                .pointer("/ground/fort_def_power_lut/2")
                .and_then(|v| v.as_i64()),
            Some(15_000),
            "baked_combat.lua must rebuild fort_def_power_lut on hot-reload"
        );
        let msg = recruit_ground_regiment(&mut w, &pid, &cap_pl, "gene_paladin", 1).unwrap();
        assert!(
            msg.contains("250 人"),
            "recruit_ground_regiment must reflect overridden paladin_crucible_output_heads via boarding_and_ground.lua: {msg}"
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn wild_surface_occupied_system_with_cleared_orbit_allows_liberation_landing_and_avoids_naval_shuttle() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::types::{GalaxySpec, V2RulesConfig};

        let mut w = new_world_v2(
            "wild_liberation_orbit_fix".into(),
            &GalaxySpec {
                map_seed: "wild_liberation_orbit_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let wild_pid = "inversewake_covenant";

        // Simulate a wild faction occupying the surface of `cap_pl` AFTER the legal owner's navy
        // already cleared orbit (`orbital_control_by = None`, `starbase_hp > 0`), while `occupation.rs`
        // keeps `sys.occupied_by = Some(wild_pid)` because surface is still wild-controlled.
        w.governance
            .ground_warfare
            .planet_forces
            .entry(cap_pl.clone())
            .or_default()
            .surface_controller = Some(wild_pid.to_string());
        if let Some(sys) = w.galaxy.systems.get_mut(&cap_sys) {
            sys.orbital_control_by = None;
            sys.starbase_hp = (sys.starbase_max_hp / 4).max(100_000);
            sys.blockaded_days = 0;
        }
        let derived = crate::v2::occupation::derive_system_occupation(&mut w, &cap_sys);
        assert_eq!(derived.as_deref(), Some(wild_pid));

        // 1. Marine liberation landing MUST now be permitted (previously deadlocked by `sys.occupied_by.is_none()`!).
        assert!(
            can_orbit_land_now(&w, &pid, &cap_pl, wild_pid, &cap_sys),
            "Legal owner with cleared orbit & intact starbase must be allowed to land marines to liberate wild-occupied surface"
        );
    }
}
