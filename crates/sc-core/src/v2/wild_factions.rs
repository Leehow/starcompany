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
use crate::v2::ground_warfare::GroundUnitKind;
use crate::v2::military;
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, DiplomaticState, FleetDoctrine, FleetV2,
    FrozenShipSpecs, HullClass, LocationId, OwnerId, PlanetId, PolityId, PolityState, Seat,
    SeatCommand, ShipInstance, SystemId, Vic3FiscalPolicy, WorldV2,
};
use crate::v2::void_swarm::VOID_SWARM_POLITY_ID;

pub const WILD_IRONFANG_ID: &str = "ironfang_holds";
pub const WILD_STARWEAVE_ID: &str = "starweave_court";
pub const WILD_SILICANT_ID: &str = "silicant_concord";
pub const WILD_INVERSEWAKE_ID: &str = "inversewake_covenant";

pub const WILD_WAKE_MONTH: u32 = 36; // Year 3: keeps Day-0 7-civ genesis tests & starter tutorials clean!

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
        FactionCombatCapabilities {
            uses_human_population: false,
            can_board: false,
            can_be_boarded: false,
            can_capture_hull: false,
        }
    } else if is_wild_faction_polity(polity_id) {
        FactionCombatCapabilities {
            uses_human_population: false,
            can_board: true,
            can_be_boarded: true,
            can_capture_hull: false,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildFactionState {
    pub kind: WildFactionKind,
    pub enclave_system_id: SystemId,
    pub enclave_planet_id: PlanetId,
    pub purged: bool,
    /// Asymmetric primary ecological stock:
    /// - Ironfang: scrap biomass (`0..=6_000`, decays `-8%/mo` via idle infighting!)
    /// - Starweave: finite precious `ark_souls` (`0..=18_000`, strictly non-growing!)
    /// - Silicant: enclave `forge_ore_stock` (`0..=5_000`, fed by enclave mineral yield)
    /// - Inversewake: harvested `rift_entropy_charge` (`0..=5_000`, fed by planetary corruption)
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
        }
    }
}

// ============================= 2. Enclave Garrison Bridge (for ground_warfare.rs) =============================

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
        // Starweave's precious Ark souls permanently drop on enclave losses!
        if f.kind == WildFactionKind::StarweaveCourt && dead > 0 {
            f.ecological_stock = f.ecological_stock.saturating_sub(dead);
        }
    }
    dead
}

/// Called by `ground_warfare.rs` when an empire's ground army conquers a Wild Faction enclave surface!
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

    if let Some(f) = world
        .governance
        .wild_factions
        .factions
        .get_mut(wild_polity_id)
    {
        f.purged = true;
        f.ecological_stock = 0;
        f.enclave_garrison.clear();
    }
    if let Some(wp) = world.polities.get_mut(wild_polity_id) {
        wp.defeated = true;
        for flt in wp.fleets.values() {
            for sid in &flt.ship_ids {
                world.assets.ships.remove(sid);
            }
        }
        wp.fleets.clear();
    }
    if let Some(sys) = world.galaxy.systems.get_mut(&enc_sys) {
        sys.owner_polity = Some(victor_polity_id.to_string());
        sys.occupied_by = None;
        sys.starbase_hp = sys.starbase_max_hp / 2;
    }
    if let Some(pl) = world.galaxy.planets.get_mut(&enc_pl) {
        pl.owner_polity = Some(victor_polity_id.to_string());
    }
    // End war diplomacy entries cleanly
    for pol in world.polities.values_mut() {
        pol.diplomacy.remove(wild_polity_id);
    }

    // Tangible real-goods salvage / relic R&D reward (ZERO External credit conjuring!)
    let mut note = format!("彻底肃清「{}」据点！", kind.name_zh());
    if let Some(cid) = world.host_corp_id_for_polity(victor_polity_id) {
        if let Some(plan) = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get_mut(&cid)
        {
            for fr in plan.active_frontiers.clone() {
                if let Some(fp) = plan.frontiers.get_mut(&fr) {
                    fp.progress += Milli::from_int(140);
                }
            }
        }
        note.push_str("缴获远古核心技术蓝本，推动本国巨企前沿研发 +140 点！");
    }
    Ok(note)
}

// ============================= 3. Deterministic Spawning & Fleet Specs =============================

fn build_wild_ship_specs(kind: WildFactionKind, is_cruiser: bool) -> FrozenShipSpecs {
    let hull_class = if is_cruiser {
        HullClass::Cruiser
    } else {
        HullClass::Corvette
    };
    let (armor, kin, thm, mis, pd, pen, hp, accel, ev, kres, tres, ew, doc) = match (kind, is_cruiser)
    {
        // Ironfang: heavy hull HP + kinetic ramming / slag barrage, low evasion
        (WildFactionKind::IronfangHolds, false) => (22_000, 26_000, 4_000, 14_000, 4_000, 24_000, 145_000, 2_100, 900, 1_800, 600, 200, "railgun"),
        (WildFactionKind::IronfangHolds, true) => (72_000, 82_000, 16_000, 40_000, 12_000, 68_000, 480_000, 1_550, 450, 2_200, 800, 300, "railgun"),
        // Starweave: ultra-fast, ultra-high evasion thermal lances, fragile hull!
        (WildFactionKind::StarweaveCourt, false) => (14_000, 6_000, 38_000, 8_000, 10_000, 32_000, 88_000, 3_600, 3_800, 800, 1_800, 1_400, "laser"),
        (WildFactionKind::StarweaveCourt, true) => (42_000, 18_000, 125_000, 24_000, 26_000, 86_000, 265_000, 2_900, 2_800, 1_000, 2_200, 1_800, "laser"),
        // Silicant: fortress armor + heavy rail/beam siege cannons, slow
        (WildFactionKind::SilicantConcord, false) => (34_000, 24_000, 20_000, 6_000, 12_000, 38_000, 138_000, 1_550, 700, 2_800, 2_400, 900, "railgun"),
        (WildFactionKind::SilicantConcord, true) => (108_000, 88_000, 68_000, 18_000, 30_000, 110_000, 440_000, 1_150, 350, 3_200, 2_800, 1_200, "railgun"),
        // Inversewake: heavy EW jamming + mixed thermal/missile ambush raiders
        (WildFactionKind::InversewakeCovenant, false) => (20_000, 12_000, 20_000, 16_000, 8_000, 28_000, 118_000, 2_500, 1_900, 1_200, 1_200, 2_200, "missile"),
        (WildFactionKind::InversewakeCovenant, true) => (64_000, 36_000, 66_000, 52_000, 20_000, 78_000, 365_000, 1_950, 1_200, 1_600, 1_600, 2_400, "missile"),
    };
    FrozenShipSpecs {
        hull_class,
        dry_mass_milli: if is_cruiser { 180_000 } else { 55_000 },
        wet_mass_milli: if is_cruiser { 220_000 } else { 68_000 },
        accel_milli: accel,
        delta_v_milli: 9_000,
        armor_milli: armor,
        firepower_milli: kin + thm + mis,
        penetration_milli: pen,
        max_hp_milli: hp,
        reliability_bp: 9_400,
        crew_nominal: 0, // Non-human wild entity: ZERO human cohorts!
        crew_min: 0,
        automation_bp: 10_000,
        supply_per_day_milli: 0,
        labor_hours: 0,
        material_bom: BTreeMap::new(),
        estimated_cost: Milli::ZERO,
        max_structural_mass_milli: 280_000,
        power_gen_milli: 80_000,
        power_draw_milli: 60_000,
        heat_gen_milli: 40_000,
        heat_diss_milli: 65_000,
        cargo_cap_milli: 0,
        mining_yield_bp: 0,
        colony_speed_bp: 0,
        screen_bonus_bp: if !is_cruiser { 1_200 } else { 0 },
        weapon_doctrine: doc.to_string(),
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: kin,
        thermal_firepower_milli: thm,
        missile_firepower_milli: mis,
        pd_intercept_milli: pd,
        kinetic_resist_bp: kres,
        thermal_resist_bp: tres,
        evasion_bp: ev,
        ew_power_bp: ew,
        ew_resist_bp: 2_000,
        damage_control_bp: 1_800,
        fleet_cmd_bp: if is_cruiser { 1_200 } else { 0 },
        burst_rounds: 3,
        sustained_duty_bp: 9_200,
        supply_save_bp: 10_000,
    }
}

fn spawn_wild_fleet(
    world: &mut WorldV2,
    kind: WildFactionKind,
    sys_id: &str,
    corvettes: u32,
    cruisers: u32,
) -> Result<String, CoreError> {
    let pid = kind.polity_id();
    let flt_id = world.ids.alloc("wflt");
    let mut ship_ids = Vec::new();

    for (cnt, is_c, tag) in [
        (corvettes, false, "突袭艇"),
        (cruisers, true, "战巡"),
    ] {
        let specs = build_wild_ship_specs(kind, is_c);
        for idx in 1..=cnt {
            let sid = world.ids.alloc("wshp");
            world.assets.register_ship(ShipInstance {
                id: sid.clone(),
                name: format!("{}·{tag}{idx:02}", kind.name_zh()),
                owner: OwnerId::Polity(pid.to_string()),
                blueprint_id: format!("wild_{}_{}", pid, if is_c { "cruiser" } else { "corvette" }),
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
                fiscal: Vic3FiscalPolicy::default(),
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

        let (init_stock, init_garrison, corv, cruis) = match kind {
            WildFactionKind::IronfangHolds => (
                2_200i64,
                BTreeMap::from([
                    (GroundUnitKind::IronfangMob, 4_000),
                    (GroundUnitKind::IronfangSlagLobber, 1_500),
                    (GroundUnitKind::IronfangJuggernaut, 600),
                ]),
                6u32,
                2u32,
            ),
            WildFactionKind::StarweaveCourt => (
                18_000i64, // Precious finite Ark population!
                BTreeMap::from([
                    (GroundUnitKind::StarweaveBlade, 900),
                    (GroundUnitKind::StarweaveVoidStrand, 600),
                    (GroundUnitKind::StarweaveCrystalGuard, 300),
                ]),
                4u32,
                2u32,
            ),
            WildFactionKind::SilicantConcord => (
                2_600i64,
                BTreeMap::from([
                    (GroundUnitKind::SilicantCyberGuard, 3_000),
                    (GroundUnitKind::SilicantAnvilWalker, 700),
                    (GroundUnitKind::SilicantSearAdept, 1_000),
                ]),
                3u32,
                3u32,
            ),
            WildFactionKind::InversewakeCovenant => (
                1_800i64,
                BTreeMap::from([
                    (GroundUnitKind::InverseHushZealot, 4_000),
                    (GroundUnitKind::InverseRiftStalker, 1_200),
                    (GroundUnitKind::InverseBoneGuard, 400),
                ]),
                5u32,
                2u32,
            ),
        };

        world.governance.wild_factions.factions.insert(
            pid.clone(),
            WildFactionState {
                kind,
                enclave_system_id: sys_id.clone(),
                enclave_planet_id: pl_id,
                purged: false,
                ecological_stock: init_stock,
                momentum_bp: 4_000,
                enclave_fort_level: 3,
                enclave_garrison: init_garrison,
                truce_until_month: BTreeMap::new(),
                crusade_enemies: BTreeSet::new(),
                raids_launched: 0,
                contracts_fulfilled: 0,
                last_action_month: world.clock.month_index(),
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

    match action.trim().to_ascii_lowercase().as_str() {
        "trade_charts" => {
            if kind != WildFactionKind::StarweaveCourt {
                return Err(CoreError::InvalidAction("仅「织星古舟遗裔」出售深空星图".into()));
            }
            let fee = Milli::from_int(450);
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction("资金不足（需 450 Cr 购置织星古图）".into()));
            }
            world.ledger.transfer(payer_acc, hh_sink, fee, "向织星古舟遗裔购置深空暗标星图", None)?;
            let mut revealed = 0u32;
            for sys in world.galaxy.systems.values_mut() {
                if !sys.surveyed_by.contains(&actor_polity_id) {
                    sys.surveyed_by.insert(actor_polity_id.clone());
                    revealed += 1;
                    if revealed >= 4 {
                        break;
                    }
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.truce_until_month.insert(actor_polity_id, now_month + 36);
            }
            Ok(format!("已支付 450 Cr 购得织星暗标星图，立即探明 {revealed} 座未知星系并获 36 月互不侵犯协议！"))
        }
        "hire_escort" => {
            if kind != WildFactionKind::StarweaveCourt {
                return Err(CoreError::InvalidAction("仅「织星古舟遗裔」接受精锐护航突击合同".into()));
            }
            if f_snap.ecological_stock < 6_000 {
                return Err(CoreError::InvalidAction("织星古舟族民已濒临底线，拒绝一切高伤亡雇佣合同！".into()));
            }
            let target = target_polity_id
                .filter(|t| !t.is_empty() && *t != actor_polity_id && world.polities.contains_key(*t))
                .ok_or_else(|| CoreError::InvalidAction("须指定合法敌对目标政权 ID".into()))?;
            let fee = Milli::from_int(550);
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction("资金不足（雇佣织星突击队需 550 Cr）".into()));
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
                f.truce_until_month.insert(actor_polity_id, now_month + 36);
            }
            Ok(format!("已支付 550 Cr 雇佣织星古舟遗裔，其高速战群已启程袭扰目标政权 {target}！"))
        }
        "relic_forge_exchange" => {
            if kind != WildFactionKind::SilicantConcord {
                return Err(CoreError::InvalidAction("仅「硅枢铸炉修会」支持遗物铸炉技贸交换".into()));
            }
            let fee = Milli::from_int(550);
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction("资金不足（遗物铸炉技贸需 550 Cr）".into()));
            }
            let cid = actor_corp_opt
                .ok_or_else(|| CoreError::InvalidAction("未找到本国关联巨企接收铸炉技术成果".into()))?;
            world.ledger.transfer(payer_acc, hh_sink, fee, "硅枢铸炉修会遗物技术交换", None)?;
            if let Some(c) = world.corps.get_mut(&cid) {
                for mat in c.science.materials.values_mut() {
                    mat.characterization_bp = (mat.characterization_bp + 450).min(9_950);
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
                        fp.progress += Milli::from_int(180);
                    }
                }
            }
            if let Some(f) = world.governance.wild_factions.factions.get_mut(faction_id) {
                f.contracts_fulfilled += 1;
                f.ecological_stock = (f.ecological_stock + 400).min(5_000);
                f.truce_until_month.insert(actor_polity_id, now_month + 36);
            }
            Ok(format!("已与硅枢铸炉修会完成 550 Cr 技术交换：{cid} 全部材料表征 +4.5%，活跃前沿进度 +180 点！"))
        }
        "redirect_tribute" => {
            if kind != WildFactionKind::IronfangHolds {
                return Err(CoreError::InvalidAction("仅「铁牙孢子战帮」接受转向贡金避祸".into()));
            }
            let target = target_polity_id
                .filter(|t| !t.is_empty() && *t != actor_polity_id && !is_non_civilized_polity(t) && world.polities.get(*t).is_some_and(|p| !p.defeated))
                .ok_or_else(|| CoreError::InvalidAction("须指定一名存续的人类竞争政权作为铁牙转向劫掠目标".into()))?;
            let fee = Milli::from_int(350);
            if world.ledger.balance(&payer_acc) < fee {
                return Err(CoreError::InvalidAction("资金不足（铁牙转向贡金需 350 Cr）".into()));
            }
            world.ledger.transfer(payer_acc, hh_sink, fee, "铁牙孢子战帮转向贡金（避祸引战）", None)?;
            // End war with payer and redirect Ironfang warband at rival!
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
                f.truce_until_month.insert(actor_polity_id, now_month + 36);
                f.momentum_bp = (f.momentum_bp + 1_200).min(10_000);
            }
            Ok(format!("已向铁牙孢子战帮缴纳 350 Cr 转向贡金：获 36 月免劫掠协议，铁牙战群已掉头扑向 {target}！"))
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
/// strictly requires `corruption_bp > 0` so zero-corruption stability farming is impossible — Codex M6!).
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
    let fee = Milli::from_int(220);
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < fee {
        return Err(CoreError::InvalidAction("国库余额不足（行星净化清扫需 220 Cr）".into()));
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

    let cleared = cur.min(3_800);
    let next = cur - cleared;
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
        .insert(planet_id.to_string(), world.clock.day + 180);
    world.governance.wild_factions.total_purges_performed += 1;

    // Stability recovery strictly proportional to actual corruption cleared (zero exploit!)
    let stab_gain = ((cleared as i32) * 18) / 100;
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.stability_bp = (pl.stability_bp + stab_gain).min(10_000);
    }

    Ok(format!(
        "已在「{pl_name}」执行裂隙熵蚀清扫：清除 {}.{}% 腐化（剩余 {}.{}%），稳定度回升 +{}.{}%，获 180 日净化护盾",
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

pub fn step_wild_factions_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.wild_factions.enabled {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    // Deterministic Year 3 wake-up on standard maps (`systems >= 36`)
    if !world.governance.wild_factions.awakened
        && world.galaxy.systems.len() >= 36
        && world.clock.month_index() >= WILD_WAKE_MONTH
    {
        notes.extend(spawn_wild_factions_now(world)?);
    }
    if !world.governance.wild_factions.awakened {
        return Ok(notes);
    }

    // Ironfang one-time scrap salvage from finished battle reports (zero double-harvesting!)
    let new_reps: Vec<(String, u32)> = world
        .battle_reports
        .iter()
        .filter(|r| {
            (r.attacker_polity == WILD_IRONFANG_ID || r.defender_polity == WILD_IRONFANG_ID)
                && !world
                    .governance
                    .wild_factions
                    .salvaged_battle_ids
                    .contains(&r.id)
        })
        .map(|r| (r.id.clone(), r.attacker_ships_lost + r.defender_ships_lost))
        .collect();
    for (rid, lost) in new_reps {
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
                // Strictly bounded `< 50%` scrap return per battle so infinite snowball is impossible!
                let gain = ((lost as i64) * 90).min(450);
                iron.ecological_stock = (iron.ecological_stock + gain).min(6_000);
                iron.momentum_bp = (iron.momentum_bp + 650).min(10_000);
            }
        }
    }

    Ok(notes)
}

pub fn settle_wild_factions_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    if !world.governance.wild_factions.enabled || !world.governance.wild_factions.awakened {
        return Ok(Vec::new());
    }
    let notes = Vec::new();
    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    // 1. Asymmetric monthly ecological flows & strictly capped fleet replenishment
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
            }
            if let Some(wp) = world.polities.get_mut(&fid) {
                wp.defeated = true;
            }
            continue;
        }

        // Negative-feedback ecology update
        match f_snap.kind {
            WildFactionKind::IronfangHolds => {
                // Idle infighting burns -8% scrap/mo & decays momentum!
                if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                    f.ecological_stock = ((f.ecological_stock * 92) / 100 + 85).min(6_000);
                    f.momentum_bp = f.momentum_bp.saturating_sub(250).max(1_500);
                }
            }
            WildFactionKind::StarweaveCourt => {
                // Finite precious population — ZERO free growth!
            }
            WildFactionKind::SilicantConcord => {
                // Enclave mineral forge steady income
                if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                    f.ecological_stock = (f.ecological_stock + 140).min(5_000);
                }
            }
            WildFactionKind::InversewakeCovenant => {
                // Spread bounded entropy corruption onto genuinely turbulent human worlds (max 1/mo, not on cooldown!)
                let mut candidates: Vec<(i32, PlanetId, PolityId)> = world
                    .galaxy
                    .planets
                    .values()
                    .filter(|p| {
                        matches!(p.stage, ColonizationStage::Operational)
                            && p.owner_polity
                                .as_deref()
                                .is_some_and(|o| !is_non_civilized_polity(o))
                            && (p.happiness_bp < 4_200 || p.stability_bp < 4_600)
                            && world
                                .governance
                                .wild_factions
                                .corruption_cooldown_until_day
                                .get(&p.id)
                                .copied()
                                .unwrap_or(0)
                                <= now_day
                    })
                    .map(|p| {
                        (
                            p.happiness_bp.min(p.stability_bp),
                            p.id.clone(),
                            p.owner_polity.clone().unwrap(),
                        )
                    })
                    .collect();
                candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                for (_, pl_id, _) in candidates.into_iter().take(1) {
                    let entry = world
                        .governance
                        .wild_factions
                        .planetary_corruption_bp
                        .entry(pl_id.clone())
                        .or_insert(0);
                    *entry = (*entry + 350).min(10_000);
                    if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                        f.ecological_stock = (f.ecological_stock + 90).min(5_000);
                    }
                    // When corruption >= 6,500 bp, consume 4,500 bp for localized unrest & set 360d immunity cooldown!
                    // (Do NOT inflate `raids_launched` — reserve that strictly for real fleet raids!)
                    if *entry >= 6_500 {
                        *entry -= 4_500;
                        world
                            .governance
                            .wild_factions
                            .corruption_cooldown_until_day
                            .insert(pl_id.clone(), now_day + 360);
                        if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                            pl.stability_bp = (pl.stability_bp - 250).max(2_500);
                        }
                    }
                }
            }
        }

        // Modest capped reinforcement at home enclave if fleet depleted & stock permits
        let (max_ships, ship_cost) = match f_snap.kind {
            WildFactionKind::IronfangHolds => (10usize, 750i64),
            WildFactionKind::StarweaveCourt => (6usize, 1_400i64), // Costs precious Ark souls!
            WildFactionKind::SilicantConcord => (6usize, 900i64),
            WildFactionKind::InversewakeCovenant => (8usize, 800i64),
        };
        let cur_stock = world.governance.wild_factions.factions[&fid].ecological_stock;
        if active_ships == 0 && cur_stock >= ship_cost * 2 {
            if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                f.ecological_stock -= ship_cost * 2;
            }
            spawn_wild_fleet(world, f_snap.kind, &f_snap.enclave_system_id, 3, 1)?;
        } else if active_ships < max_ships && active_ships > 0 && cur_stock >= ship_cost && now_month % 18 == 0 {
            if let Some(f) = world.governance.wild_factions.factions.get_mut(&fid) {
                f.ecological_stock -= ship_cost;
            }
            // Add 1 reinforcement ship to existing fleet
            if let Some(flt_id) = world
                .polities
                .get(&fid)
                .and_then(|p| p.fleets.keys().next().cloned())
            {
                let flt_sys = world.polities[&fid].fleets[&flt_id].system_id.clone();
                if flt_sys == f_snap.enclave_system_id {
                    let specs = build_wild_ship_specs(f_snap.kind, false);
                    let sid = world.ids.alloc("wshp");
                    world.assets.register_ship(ShipInstance {
                        id: sid.clone(),
                        name: format!("{}·增援艇", f_snap.kind.name_zh()),
                        owner: OwnerId::Polity(fid.clone()),
                        blueprint_id: format!("wild_{fid}_corvette"),
                        hp_milli: specs.max_hp_milli,
                        remaining_dv_milli: specs.delta_v_milli,
                        specs,
                        crew_assigned: 0,
                        training_bp: 10_000,
                        fuel_ratio_bp: 10_000,
                        supply_ratio_bp: 10_000,
                        location: LocationId::System(flt_sys),
                        fleet_id: Some(flt_id.clone()),
                        damage_remainder: 0,
                        age_months: 0,
                        origin: None,
                    })?;
                    if let Some(flt) = world
                        .polities
                        .get_mut(&fid)
                        .and_then(|p| p.fleets.get_mut(&flt_id))
                    {
                        flt.ship_ids.push(sid);
                    }
                }
            }
        }

        // Periodic frontier skirmish raid for aggressive Ironfang & Inversewake
        // (suppressed during Void Swarm BroodInvasion so raiders don't fracture anti-Swarm coalition fronts!)
        let swarm_brood_active = world.governance.void_swarm.enabled
            && world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        let is_raider = matches!(
            f_snap.kind,
            WildFactionKind::IronfangHolds | WildFactionKind::InversewakeCovenant
        );

        // Auto-conclude temporary skirmish wars (where human polity did NOT declare an explicit crusade)
        // when the raid ends (active_ships == 0, >= 18m elapsed, or Void Swarm crisis activates)!
        if active_ships == 0 || swarm_brood_active || now_month >= f_snap.last_action_month + 18 {
            let war_civs: Vec<PolityId> = world
                .polities
                .get(&fid)
                .map(|wp| {
                    wp.diplomacy
                        .iter()
                        .filter_map(|(oid, d)| {
                            (!is_non_civilized_polity(oid)
                                && matches!(d, DiplomaticState::War { .. })
                                && !f_snap.crusade_enemies.contains(oid))
                            .then_some(oid.clone())
                        })
                        .collect()
                })
                .unwrap_or_default();
            for cid in war_civs {
                if let Some(wp) = world.polities.get_mut(&fid) {
                    wp.diplomacy.insert(cid.clone(), DiplomaticState::Peace);
                }
                if let Some(cp) = world.polities.get_mut(&cid) {
                    cp.diplomacy.insert(fid.clone(), DiplomaticState::Peace);
                }
            }
        }

        if is_raider && !swarm_brood_active && now_month >= f_snap.last_action_month + 30 && active_ships >= 3 {
            // Rotate across frontier non-capital human systems (never hammering empire_0's capital forever!)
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
                                && f_snap.truce_until_month.get(o).copied().unwrap_or(0) <= now_month
                        })
                })
                .map(|s| (s.id.clone(), s.owner_polity.clone().unwrap()))
                .collect();
            targets.sort();
            let target_opt = if targets.is_empty() {
                None
            } else {
                let idx = ((now_month / 30) as usize + (f_snap.kind as usize) * 3) % targets.len();
                Some(targets[idx].clone())
            };

            if let Some((target_sys, target_pid)) = target_opt {
                if let Some(flt_id) = world
                    .polities
                    .get(&fid)
                    .and_then(|p| p.fleets.values().find(|fl| fl.route.is_empty() && !fl.ship_ids.is_empty()).map(|fl| fl.id.clone()))
                {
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

    Ok(notes)
}

/// Pure-Rust AI monthly planner: human empires purge high planetary Rift Corruption (`>= 3_500 bp`)
/// and occasionally sign Star-Chart / Relic Forge Exchange contracts when prosperous!
pub fn plan_ai_wild_faction_commands(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if !world.governance.wild_factions.awakened || is_non_civilized_polity(polity_id) {
        return cmds;
    }
    let bal = world.ledger.balance(&AccountId::Polity(polity_id.to_string()));
    if bal < Milli::from_int(600) {
        return cmds;
    }
    // 1. Purge severe planetary entropy corruption!
    for (pl_id, &corr) in &world.governance.wild_factions.planetary_corruption_bp {
        if corr >= 3_200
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
    // 2. Prosperous empires interact with Silicant Relic Forge & Starweave Star-Charts!
    let now_month = world.clock.month_index();
    if bal >= Milli::from_int(3_200) && now_month % 36 == 6 {
        if let Some(sil) = world
            .governance
            .wild_factions
            .factions
            .get(WILD_SILICANT_ID)
        {
            if !sil.purged && sil.truce_until_month.get(polity_id).copied().unwrap_or(0) <= now_month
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
            if !sw.purged && sw.truce_until_month.get(polity_id).copied().unwrap_or(0) <= now_month {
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
            let garrison_summary_zh = f
                .enclave_garrison
                .iter()
                .map(|(k, h)| format!("{}×{}", k.spec().label_zh, h))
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
                WildFactionKind::SilicantConcord => ("relic_forge_exchange", "支付 550 Cr 遗物铸炉技术交换"),
                WildFactionKind::InversewakeCovenant => ("declare_crusade", "发布裂隙异端清剿圣战令"),
            };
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
        wake_month: WILD_WAKE_MONTH,
        factions,
        viewer_corrupted_planets,
        total_purges_performed: book.total_purges_performed,
    }
}

// ============================= 7. Comprehensive Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, V2RulesConfig};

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
            400
        );

        // 5. Genuine permanent enclave destruction (zero infinite respawn!)
        on_enclave_surface_captured(&mut w, WILD_IRONFANG_ID, &pid).unwrap();
        assert!(w.governance.wild_factions.factions[WILD_IRONFANG_ID].purged);
        assert!(w.polities[WILD_IRONFANG_ID].defeated);

        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }
}
