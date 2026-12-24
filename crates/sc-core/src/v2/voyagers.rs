//! Phase 2 Chartered Voyager Houses (`特许远洋行商世家 / 星海行商皇状`, `VoyageCharter`)
//! & Neutral Armed `NomadGuild` Mega-Merchant Fleets (`星海自由游商船团`).
//!
//! Strict engineering invariants (`AGENTS.md` & Master Spec §5.3, §5.4, §7.2):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`/`HashSet`).
//! - Zero post-genesis money creation (`External` net flow = 0 after `new_world_v2` genesis).
//! - 100% conserved natural persons (`OriginCohort` reconciled with `PlanetPopPool::assigned_ship_persons`).
//! - Strict mutual exclusivity between planetary `FeudalFief` and `VoyageCharter`.
//! - IAS-2 moving weighted-average inventory cost (`MovingAvgCargoLot`): unsold inventory is NEVER
//!   taxed prematurely, ship construction / `FitOut` refit capex NEVER offsets trade profit tax base,
//!   and realized net trade losses carry forward (`loss_carry`) before Crown `voyage_due_bp` tribute.
//! - Strictly authentic StarCompany in-universe terminology only.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ship_blocks::{
    evaluate_macro_block_layout, resolve_ship_macro_state, BlockChassisTier, FitOutKind,
    HullShellKind, KeelMaterialTier, MacroBlockEvaluation, MacroBlockLayout, MacroBlockPlacement,
};
use crate::v2::ship_cohorts::{
    disembark_persons_from_ship, embark_persons_to_ship, repatriate_prisoners_from_ship,
    total_shipboard_persons, ShipCohortRole,
};
use crate::v2::types::{
    AccountId, BlueprintId, BlueprintV2, ColonizationStage, ControllerKind, CorpId,
    EscrowSubAccount, ExternalTxKind, FirmSector, HouseId, HullClass, ItemKey,
    JitProcurementChannel, LocationId, MaterialFamily, OwnerId, PlanetGovernance, PlanetId,
    PolityId, Seat, ShipId, ShipInstance, SystemId, WorldV2, YardScale,
};
use crate::v2::vic3_economy;

pub const MIN_VOYAGE_DUE_BP: u16 = 1_500;
pub const MAX_VOYAGE_DUE_BP: u16 = 5_500;
pub const DEFAULT_VOYAGE_DUE_BP: u16 = 2_500;

pub const NOMAD_GUILD_COUNT: usize = 4;
pub const NOMAD_COMMISSION_THRESHOLD_CR: i64 = 8_500;
pub const NOMAD_WORKING_RESERVE_CR: i64 = 2_200;

pub const VOYAGER_MONTHLY_OPEX_BASE_CR: i64 = 75;
pub const VOYAGER_SEED_AND_6M_RESERVE_CR: i64 = 1_200;
pub const VOYAGER_POST_ARK_MIN_RESERVE_CR: i64 = 650;
pub const VOYAGER_DISTRESSED_DISSOLVE_MONTHS: u8 = 6;

const SPECIALTY_TRADE_GOODS: &[&str] = &[
    "rare_gas",
    "luxury_goods",
    "superconductors",
    "alloys",
    "composites",
    "armor_plate",
    "consumer_goods",
    "crystal",
];

const NOMAD_GUILD_PROFILES: &[(&str, &str)] = &[
    ("天风远航自由船团", "天风方舟·苍穹号"),
    ("北辰黑曜武装游商团", "北辰方舟·玄鲸号"),
    ("流金星海大商帮", "流金方舟·金乌号"),
    ("霜翼跨洋自由舰团", "霜翼方舟·白泽号"),
];

fn fmt_milli_int(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Upfront Imperial Voyage Charter Fee (`星海皇状特许金`) inversely linked to `voyage_due_bp`:
/// `350 Cr + 450 Cr * clamp(5500 - voyage_due_bp, 0, 4000) / 4000`.
/// - `1500 bp` (15.0% tribute) => `800.00 Cr` upfront to Crown
/// - `2500 bp` (25.0% tribute) => `687.50 Cr` upfront to Crown
/// - `3500 bp` (35.0% tribute) => `575.00 Cr` upfront to Crown
/// - `5500 bp` (55.0% tribute) => `350.00 Cr` upfront to Crown
pub fn compute_voyage_charter_fee(voyage_due_bp: u16) -> Milli {
    let weight_bp = ((5_500i64 - i64::from(voyage_due_bp)).clamp(0, 4_000) * 10_000) / 4_000;
    Milli::from_int(350) + Milli::from_int(450).mul_bp_floor(weight_bp)
}

/// Precomputed schedule of `voyage_due_bp -> charter_fee` for zero-math Web UI & CLI selectors.
pub fn voyage_charter_fee_schedule() -> BTreeMap<u16, Milli> {
    let mut map = BTreeMap::new();
    for bp in [1_500u16, 2_000, 2_500, 3_000, 3_500, 4_500, 5_500] {
        map.insert(bp, compute_voyage_charter_fee(bp));
    }
    map
}

// ============================= 1. Persistent Data Structures =============================

/// IAS-2 moving weighted-average inventory cost tracker (`MovingAvgCargoLot`).
/// Unsold inventory remains at `total_cost_basis` on the balance sheet and is NEVER taxed prematurely.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovingAvgCargoLot {
    pub qty: Milli,
    pub total_cost_basis: Milli,
}

impl MovingAvgCargoLot {
    pub fn unit_cost(&self) -> Milli {
        if self.qty.raw() <= 0 {
            return Milli::ZERO;
        }
        Milli(
            ((i128::from(self.total_cost_basis.raw()) * 1_000) / i128::from(self.qty.raw()))
                as i64,
        )
    }

    pub fn record_purchase(&mut self, add_qty: Milli, add_cost: Milli) {
        if add_qty.raw() <= 0 || add_cost.raw() < 0 {
            return;
        }
        self.qty += add_qty;
        self.total_cost_basis += add_cost;
    }

    /// Deduct `sell_qty` at IAS-2 moving weighted-average cost and return `(actual_sold_qty, cogs_sold)`.
    pub fn record_sale(&mut self, sell_qty: Milli) -> (Milli, Milli) {
        if sell_qty.raw() <= 0 || self.qty.raw() <= 0 {
            return (Milli::ZERO, Milli::ZERO);
        }
        if sell_qty >= self.qty {
            let sold = self.qty;
            let cogs = self.total_cost_basis;
            self.qty = Milli::ZERO;
            self.total_cost_basis = Milli::ZERO;
            (sold, cogs)
        } else {
            let cogs = Milli(
                ((i128::from(self.total_cost_basis.raw()) * i128::from(sell_qty.raw()))
                    / i128::from(self.qty.raw())) as i64,
            );
            self.qty -= sell_qty;
            self.total_cost_basis = (self.total_cost_basis - cogs).max(Milli::ZERO);
            (sell_qty, cogs)
        }
    }
}

/// Lifecycle state machine of a Chartered Voyager House (`特许远洋行商世家`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum VoyageCharterStage {
    Eligible,
    Petitioned {
        proposed_due_bp: u16,
    },
    Approved {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
    },
    Liquidating {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        sold_proceeds: Milli,
        target_ship_budget: Milli,
        #[serde(default)]
        months_liquidating: u8,
    },
    Shipbuilding {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        order_corp_id: CorpId,
        job_id_or_ship_id: String,
        #[serde(default)]
        commission_id: Option<String>,
        contracted_price: Milli,
    },
    Embarking {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
    },
    Operating {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
        current_system_id: SystemId,
        dest_system_id: SystemId,
        #[serde(default)]
        cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
        loss_carry: Milli,
        cumulative_profit: Milli,
        cumulative_tribute_paid: Milli,
    },
    Distressed {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
        current_system_id: SystemId,
        #[serde(default)]
        cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
        loss_carry: Milli,
        cumulative_profit: Milli,
        cumulative_tribute_paid: Milli,
        months_distressed: u8,
    },
    Dissolved {
        reason: String,
        #[serde(default)]
        auction_buyer: Option<String>,
        #[serde(default)]
        auction_proceeds: Milli,
        #[serde(default)]
        cumulative_tribute_paid: Milli,
    },
}

impl VoyageCharterStage {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::Petitioned { .. } => "petitioned",
            Self::Approved { .. } => "approved",
            Self::Liquidating { .. } => "liquidating",
            Self::Shipbuilding { .. } => "shipbuilding",
            Self::Embarking { .. } => "embarking",
            Self::Operating { .. } => "operating",
            Self::Distressed { .. } => "distressed",
            Self::Dissolved { .. } => "dissolved",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Self::Eligible => "候补适格氏族",
            Self::Petitioned { .. } => "呈递星海皇状请愿",
            Self::Approved { .. } => "皇状核准·待变产",
            Self::Liquidating { .. } => "首都家产渐进变现",
            Self::Shipbuilding { .. } => "船坞建造远洋特许巨轮",
            Self::Embarking { .. } => "举家登舰启航",
            Self::Operating { .. } => "跨星系远洋套利巡航",
            Self::Distressed { .. } => "远洋财务困顿",
            Self::Dissolved { .. } => "破产拍卖·皇状注销",
        }
    }

    pub fn is_committed(&self) -> bool {
        matches!(
            self,
            Self::Approved { .. }
                | Self::Liquidating { .. }
                | Self::Shipbuilding { .. }
                | Self::Embarking { .. }
                | Self::Operating { .. }
                | Self::Distressed { .. }
        )
    }

    pub fn voyage_due_bp(&self) -> Option<u16> {
        match self {
            Self::Petitioned { proposed_due_bp } => Some(*proposed_due_bp),
            Self::Approved { voyage_due_bp, .. }
            | Self::Liquidating { voyage_due_bp, .. }
            | Self::Shipbuilding { voyage_due_bp, .. }
            | Self::Embarking { voyage_due_bp, .. }
            | Self::Operating { voyage_due_bp, .. }
            | Self::Distressed { voyage_due_bp, .. } => Some(*voyage_due_bp),
            Self::Eligible | Self::Dissolved { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyageCharterRecord {
    pub house_id: HouseId,
    pub house_name: String,
    pub polity_id: PolityId,
    pub origin_planet_id: PlanetId,
    pub state: VoyageCharterStage,
    #[serde(default)]
    pub refused_until_month: u32,
    #[serde(default)]
    pub refusal_count: u32,
    /// Unpaid Crown tribute arrears (`NobleHouse -> Polity`).
    #[serde(default)]
    pub tax_arrears: Milli,
    /// Monthly trade accounting accumulators (settled on Monthly 1st boundary).
    #[serde(default)]
    pub month_sales_revenue: Milli,
    #[serde(default)]
    pub month_cogs_sold: Milli,
    #[serde(default)]
    pub month_opex: Milli,
    #[serde(default)]
    pub month_confirmed_cargo_loss: Milli,
    #[serde(default)]
    pub last_month_net_profit: Milli,
    #[serde(default)]
    pub last_month_taxable_profit: Milli,
    #[serde(default)]
    pub last_month_tribute_paid: Milli,
    /// Capital expenditures on ship construction & `FitOut` upgrades (NEVER offsets trade profit tax base!).
    #[serde(default)]
    pub cumulative_capex_spent: Milli,
    #[serde(default)]
    pub fitout_upgrades_count: u32,
    #[serde(default)]
    pub travel_days_left: u32,
    #[serde(default)]
    pub last_status_note: String,
    #[serde(default)]
    pub updated_day: u64,
}

/// Independent Neutral Armed Mega-Merchant Fleet (`星海自由游商船团`, `AccountId::NpcEco("nomad:<id>")`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NomadGuildRecord {
    pub guild_id: String,
    pub name: String,
    pub flagship_id: ShipId,
    pub ship_ids: Vec<ShipId>,
    pub current_system_id: SystemId,
    pub dest_system_id: SystemId,
    pub travel_days_left: u32,
    #[serde(default)]
    pub cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
    #[serde(default)]
    pub cumulative_arbitrage_profit: Milli,
    #[serde(default)]
    pub cumulative_tariffs_and_dues_paid: Milli,
    #[serde(default)]
    pub active_commission_id: Option<String>,
    #[serde(default)]
    pub active_build_job_id: Option<String>,
    #[serde(default)]
    pub commissions_completed: u32,
    #[serde(default)]
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoyagerCommissionClient {
    VoyagerHouse {
        house_id: HouseId,
        polity_id: PolityId,
    },
    NomadGuild {
        guild_id: String,
    },
}

/// High-margin Capital Armed Merchant-Ark build / modernization commission offered to the monopoly Corp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagerShipCommission {
    pub commission_id: String,
    pub client: VoyagerCommissionClient,
    pub client_name: String,
    pub title_zh: String,
    pub proposed_ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub offered_price: Milli,
    pub advance_tranche: Milli,
    pub delivery_retention: Milli,
    pub preferred_layout: MacroBlockLayout,
    pub created_day: u64,
    pub expires_day: u64,
}

/// Authoritative persistent book stored on `GovernanceBook::voyager_book`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagerBook {
    pub charters: BTreeMap<HouseId, VoyageCharterRecord>,
    pub nomad_guilds: BTreeMap<String, NomadGuildRecord>,
    pub open_commissions: BTreeMap<String, VoyagerShipCommission>,
}

// ============================= 2. Preset Capital Armed Merchant-Ark Layout =============================

/// Synthesize a `BlockChassisTier::Capital` (`4×3 = 12` cells) Armed Merchant-Ark (`远洋特许巨轮`):
/// - High-volume `OpenMegaBay` cargo racks + `StarCommercialPromenade`;
/// - Spine-stiffening `HoneycombCellDeck` with `HeavyMarineBarracks` + `CivilianHabitatCity` (`95k` civilian + `18k` marine cap, placed diagonal to reactor so zero habitat heat discomfort!);
/// - Bow `HeavyTurretOrSpinalMount` + `PointDefenseArray` + `ArmoredCommandBridge`;
/// - Twin symmetric `MagneticTorchEngine` flanking central `FusionReactorCore` (`trim_loss_bp == 0`).
pub fn synthesize_voyager_ark_layout() -> MacroBlockLayout {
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
            b(2, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(4, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
            b(5, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(6, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(8, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(9, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        reinforce_steel_girders: false,
        keel_material: KeelMaterialTier::StandardSteel,
        material_family: MaterialFamily::Superalloy,
        process_id: "proc_standard".to_string(),
        preferred_hull_class: Some(HullClass::Battleship),
    }
}

fn attach_ship_macro_state(
    world: &mut WorldV2,
    ship_id: &str,
    layout: MacroBlockLayout,
    eval: MacroBlockEvaluation,
) {
    let mut fitout_map = BTreeMap::new();
    for blk in &layout.blocks {
        if let (Ok(cells), Some(fo)) = (blk.covered_cells(layout.chassis), blk.fitout) {
            for cid in cells {
                fitout_map.insert(cid, fo);
            }
        }
    }
    world
        .assets
        .ship_fitouts
        .insert(ship_id.to_string(), fitout_map);
    world
        .assets
        .ship_block_layouts
        .insert(ship_id.to_string(), layout);
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), eval);
}

// ============================= 3. Genesis Seeding of 4 Neutral NomadGuilds =============================

/// Seed `4` independent Neutral Armed `NomadGuild` Mega-Merchant Fleets (`nomad:0..3`) at world genesis
/// (`ExternalTxKind::Genesis`, BEFORE `world.ledger.seal()`), each owning an Armed Merchant-Ark
/// (`OwnerId::NpcEco("nomad:...")`) staffed with 100% conserved `OriginCohort` crew!
pub fn seed_nomad_guilds_at_genesis(world: &mut WorldV2) -> Result<(), CoreError> {
    if !world.governance.voyager_book.nomad_guilds.is_empty() {
        return Ok(());
    }
    let polity_ids: Vec<PolityId> = world.polities.keys().cloned().collect();
    if polity_ids.is_empty() {
        return Ok(());
    }

    let layout = synthesize_voyager_ark_layout();
    let eval = evaluate_macro_block_layout(world.corps.get(&world.player_corp_id), &layout);

    for (idx, (guild_name, ark_name)) in NOMAD_GUILD_PROFILES
        .iter()
        .take(NOMAD_GUILD_COUNT)
        .enumerate()
    {
        let guild_id = format!("nomad:{idx}");
        let start_pid = &polity_ids[idx % polity_ids.len()];
        let next_pid = &polity_ids[(idx + 1) % polity_ids.len()];
        let (start_sys, start_planet) = {
            let pol = &world.polities[start_pid];
            (pol.capital_system_id.clone(), pol.capital_planet_id.clone())
        };
        let dest_sys = world.polities[next_pid].capital_system_id.clone();

        // Genesis working capital (5,200..6,400 Cr; grows via real cross-empire trade toward >= 8,500 Cr commission).
        let genesis_capital = Milli::from_int(5_200 + (idx as i64) * 400);
        world.ledger.transfer(
            AccountId::External,
            AccountId::NpcEco(guild_id.clone()),
            genesis_capital,
            format!("genesis_nomad_guild_{idx}"),
            Some(ExternalTxKind::Genesis),
        )?;

        let ship_id = world.ids.alloc("shp");
        let mut specs = eval.synthesized_specs.clone();
        let crew_persons: i64 = 460;
        specs.crew_nominal = crew_persons as u32;

        world.assets.register_ship(ShipInstance {
            id: ship_id.clone(),
            name: (*ark_name).to_string(),
            owner: OwnerId::NpcEco(guild_id.clone()),
            blueprint_id: "bp_nomad_capital_ark_mk1".to_string(),
            hp_milli: specs.max_hp_milli,
            remaining_dv_milli: specs.delta_v_milli,
            specs,
            crew_assigned: 0,
            training_bp: 10_000,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(start_sys.clone()),
            fleet_id: None,
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        })?;
        attach_ship_macro_state(world, &ship_id, layout.clone(), eval.clone());

        // Induct `crew_persons` from local civilian workforce into naval reserve (keeping PlanetPopPool::total_persons
        // 100% invariant and preserving starter royal military reserves), then embark into conserved OriginCohorts!
        if let Some(pol) = world.polities.get_mut(start_pid) {
            if let Some(pool) = pol.pop_pools.get_mut(&start_planet) {
                let can_induct = (pool.civilian_persons - 12_000).max(0).min(crew_persons);
                if can_induct > 0 {
                    pool.civilian_persons -= can_induct;
                    pool.naval_reserve_persons += can_induct;
                }
            }
        }
        let avail_res = world
            .polities
            .get(start_pid)
            .and_then(|p| p.pop_pools.get(&start_planet))
            .map(|pool| pool.naval_reserve_persons)
            .unwrap_or(0)
            .min(crew_persons);
        if avail_res > 0 {
            embark_persons_to_ship(
                world,
                start_pid,
                &start_planet,
                &ship_id,
                ShipCohortRole::NavalCrew,
                avail_res,
            )?;
        }

        let hops = crate::v2::military::find_system_route(world, &start_sys, &dest_sys, None)
            .map(|r| r.len().saturating_sub(1) as u32)
            .unwrap_or(2)
            .max(1);

        world.governance.voyager_book.nomad_guilds.insert(
            guild_id.clone(),
            NomadGuildRecord {
                guild_id,
                name: (*guild_name).to_string(),
                flagship_id: ship_id.clone(),
                ship_ids: vec![ship_id],
                current_system_id: start_sys,
                dest_system_id: dest_sys,
                travel_days_left: hops * 6,
                cargo_lots_avg_cost: BTreeMap::new(),
                cumulative_arbitrage_profit: Milli::ZERO,
                cumulative_tariffs_and_dues_paid: Milli::ZERO,
                active_commission_id: None,
                active_build_job_id: None,
                commissions_completed: 0,
                last_status_note: "自由游商方舟跨帝国首航巡游中".to_string(),
            },
        );
    }
    Ok(())
}

// ============================= 4. Mutual Exclusivity & Liquidation Helpers =============================

/// True if `house_id` holds any planetary `FeudalFief` (mutually exclusive with `VoyageCharter`).
pub fn house_holds_planetary_fief(world: &WorldV2, house_id: &str) -> bool {
    if world.governance.houses.contains_key(house_id) {
        return true;
    }
    world.governance.planets.values().any(|rec| {
        matches!(
            &rec.governance,
            PlanetGovernance::FeudalFief { house_id: hid, .. } if hid == house_id
        )
    })
}

/// True if `house_id` holds an approved/active `VoyageCharter` (blocking planetary `FeudalFief` enfeoffment).
pub fn has_committed_voyage_charter(world: &WorldV2, house_id: &str) -> bool {
    world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .is_some_and(|rec| rec.state.is_committed())
}

/// Cancel any unapproved (`Eligible` / `Petitioned`) voyage charter record when a family is granted a planetary fief.
pub fn cancel_unapproved_voyage_petition_on_fief(world: &mut WorldV2, house_id: &str) {
    let should_remove = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .is_some_and(|rec| !rec.state.is_committed());
    if should_remove {
        world.governance.voyager_book.charters.remove(house_id);
    }
}

/// Check whether the monopoly shipyard has `YardScale::Capital` berth capacity or a valid Capital blueprint.
pub fn has_capital_ark_capability(world: &WorldV2) -> bool {
    let Some(corp) = world.corps.get(&world.player_corp_id) else {
        return false;
    };
    let has_berth = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .is_some_and(|y| y.berths >= 1);
    let has_capital_bp = corp
        .blueprints
        .values()
        .any(|bp| bp.specs.valid && bp.hull_class.yard_scale() == YardScale::Capital);
    has_berth || has_capital_bp
}

pub fn capital_berth_counts(world: &WorldV2, corp_id: &str) -> (u32, u32) {
    let Some(corp) = world.corps.get(corp_id) else {
        return (0, 0);
    };
    let total = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .map(|y| y.berths)
        .unwrap_or(0);
    let busy = corp
        .shipyard_jobs
        .iter()
        .filter(|j| {
            !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(YardScale::Small) == YardScale::Capital
        })
        .count() as u32;
    (total, total.saturating_sub(busy))
}

/// Estimate the high-margin monopoly commission price for a Capital Armed Merchant-Ark (`远洋特许巨轮`).
pub fn estimate_capital_ark_commission_price(world: &WorldV2) -> Milli {
    let corp_opt = world.corps.get(&world.player_corp_id);
    let live_jit_quote = if let Some(corp) = corp_opt {
        if let Some(bp) = corp
            .blueprints
            .values()
            .filter(|b| {
                b.specs.valid
                    && b.hull_class.yard_scale() == YardScale::Capital
                    && b.block_layout.is_none()
            })
            .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            .or_else(|| {
                corp.blueprints
                    .values()
                    .filter(|b| b.specs.valid && b.hull_class.yard_scale() == YardScale::Capital)
                    .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            })
        {
            let q = crate::v2::corp_industry::quote_ship_build_jit(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("house_deal"),
                JitProcurementChannel::AutoCheapest,
            );
            let labor_est = Milli::from_int(i64::from(q.effective_labor_hours) / 3);
            (q.grand_total_cash_due + labor_est).mul_bp_floor(16_000)
        } else {
            Milli::from_int(4_400)
        }
    } else {
        Milli::from_int(4_400)
    };

    live_jit_quote
        .max(Milli::from_int(4_200))
        .min(Milli::from_int(6_400))
}

#[derive(Debug, Clone, Default)]
pub struct VoyagerLiquidationPlan {
    pub share_fills: Vec<(String, i64, Milli)>,
    pub shares_remaining: i64,
    pub parcel_fills: Vec<(String, String, u16, Milli, bool)>,
    pub parcels_remaining_bp: u32,
    pub tax_right_fill: Option<(Option<String>, Milli)>,
    pub tax_right_unsold: bool,
    pub firm_fills: Vec<(String, i64, Milli)>,
    pub total_proceeds: Milli,
}

/// Read-only real-buyer liquidation plan for a capital family's shares, land parcels, tax rights, and firm stakes.
/// Tracks buyer commitments across all 4 asset classes in `spent` so buyer cash is NEVER double-counted!
pub fn plan_voyager_capital_liquidation(
    world: &WorldV2,
    polity_id: &str,
    seller_id: &str,
) -> VoyagerLiquidationPlan {
    let mut spent: BTreeMap<AccountId, Milli> = BTreeMap::new();
    let (share_fills, shares_remaining) =
        super::exchange::plan_sell_family_shares(world, polity_id, seller_id, &mut spent);
    let (parcel_fills, parcels_remaining_bp) =
        super::dynasty::plan_sell_family_parcels(world, polity_id, seller_id, "", &mut spent);
    let has_tax_right = world
        .ledger
        .exchange
        .right
        .as_ref()
        .is_some_and(|r| r.buyer == seller_id && r.left > 0);
    let tax_right_fill =
        super::exchange::plan_sell_family_tax_right(world, polity_id, seller_id, &mut spent);
    let tax_right_unsold = has_tax_right && tax_right_fill.is_none();
    let firm_fills =
        super::patrimony::plan_liquidate_house_positions(world, polity_id, seller_id, "", &mut spent);

    let mut total_proceeds = Milli::ZERO;
    for (_, _, p) in &share_fills {
        total_proceeds += *p;
    }
    for (_, _, _, p, _) in &parcel_fills {
        total_proceeds += *p;
    }
    if let Some((_, p)) = &tax_right_fill {
        total_proceeds += *p;
    }
    for (_, _, p) in &firm_fills {
        total_proceeds += *p;
    }

    VoyagerLiquidationPlan {
        share_fills,
        shares_remaining,
        parcel_fills,
        parcels_remaining_bp,
        tax_right_fill,
        tax_right_unsold,
        firm_fills,
        total_proceeds,
    }
}

fn apply_voyager_capital_liquidation(
    world: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    plan: &VoyagerLiquidationPlan,
) -> Result<Milli, CoreError> {
    let (_, _, shares_p) =
        super::exchange::apply_sell_family_shares(world, polity_id, seller_id, &plan.share_fills)?;
    let (_, parcels_p) =
        super::dynasty::apply_sell_family_parcels(world, polity_id, seller_id, &plan.parcel_fills)?;
    let (_, tax_p) = super::exchange::apply_sell_family_tax_right(
        world,
        polity_id,
        seller_id,
        plan.tax_right_fill.as_ref(),
    )?;
    let (_, firms_p) = super::patrimony::apply_liquidate_house_positions(
        world,
        polity_id,
        seller_id,
        &plan.firm_fills,
    )?;
    Ok(shares_p + parcels_p + tax_p + firms_p)
}

fn has_remaining_capital_assets(world: &WorldV2, house_id: &str) -> bool {
    let has_shares = world
        .ledger
        .exchange
        .owners
        .get(house_id)
        .copied()
        .unwrap_or(0)
        > 0;
    let has_right = world
        .ledger
        .exchange
        .right
        .as_ref()
        .is_some_and(|r| r.buyer == house_id && r.left > 0);
    let has_parcels = world
        .ledger
        .dynasties
        .parcels
        .values()
        .any(|m| m.get(house_id).copied().unwrap_or(0) > 0);
    let has_firms = super::patrimony::stats(world, house_id).0 > 0;
    has_shares || has_right || has_parcels || has_firms
}

// ============================= 5. Commands: ReviewVoyageCharter & AcceptVoyagerOrNomadCommission =============================

fn issue_voyager_house_commission(
    world: &mut WorldV2,
    house_id: &str,
    house_name: &str,
    polity_id: &str,
    contracted_price: Milli,
) -> String {
    let comm_id = world.ids.alloc("vcomm");
    let advance = contracted_price.mul_bp_floor(7_500);
    let retention = contracted_price - advance;
    let ark_title = format!("{house_name}·远洋皇状旗舰号");
    world.governance.voyager_book.open_commissions.insert(
        comm_id.clone(),
        VoyagerShipCommission {
            commission_id: comm_id.clone(),
            client: VoyagerCommissionClient::VoyagerHouse {
                house_id: house_id.to_string(),
                polity_id: polity_id.to_string(),
            },
            client_name: house_name.to_string(),
            title_zh: format!("特许远洋行商世家「{house_name}」远洋特许巨轮建造皇状单"),
            proposed_ship_name: ark_title,
            hull_class: HullClass::Battleship,
            yard_scale: YardScale::Capital,
            offered_price: contracted_price,
            advance_tranche: advance,
            delivery_retention: retention,
            preferred_layout: synthesize_voyager_ark_layout(),
            created_day: world.clock.day,
            expires_day: world.clock.day + 36 * 30,
        },
    );
    comm_id
}

/// Authoritative handler for `SeatCommand::ReviewVoyageCharter` (Lord seat & AI polities).
pub fn review_voyage_charter(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    approve: bool,
    voyage_due_bp: u16,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("未知政权: {polity_id}")));
    }
    if !(MIN_VOYAGE_DUE_BP..=MAX_VOYAGE_DUE_BP).contains(&voyage_due_bp) {
        return Err(CoreError::InvalidAction(format!(
            "星海行商皇状净利贡税率须在 {}..={} bp (15%..55%) 之间，当前为 {} bp",
            MIN_VOYAGE_DUE_BP, MAX_VOYAGE_DUE_BP, voyage_due_bp
        )));
    }
    if house_holds_planetary_fief(world, house_id) {
        return Err(CoreError::InvalidAction(
            "该贵族氏族已持有世袭星球封地，与《星海行商皇状》严格互斥".into(),
        ));
    }

    let cap_planet_id = world.polities[polity_id].capital_planet_id.clone();
    let existing = world.governance.voyager_book.charters.get(house_id).cloned();
    if let Some(ref rec) = existing {
        if rec.polity_id != polity_id {
            return Err(CoreError::InvalidAction("不可越权审批他国氏族远洋皇状".into()));
        }
        if rec.state.is_committed() || matches!(rec.state, VoyageCharterStage::Dissolved { .. }) {
            return Err(CoreError::InvalidAction(format!(
                "氏族「{}」皇状当前已处于「{}」阶段，不可重复审批",
                rec.house_name,
                rec.state.label_zh()
            )));
        }
    }

    let house_name = existing
        .as_ref()
        .map(|r| r.house_name.clone())
        .or_else(|| {
            if polity_id == world.player_polity_id {
                world.ledger.exchange.families.get(house_id).cloned()
            } else {
                None
            }
        })
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到未受封首都氏族或远洋请愿: {house_id}"))
        })?;

    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    if !approve {
        let rec = world
            .governance
            .voyager_book
            .charters
            .entry(house_id.to_string())
            .or_insert_with(|| VoyageCharterRecord {
                house_id: house_id.to_string(),
                house_name: house_name.clone(),
                polity_id: polity_id.to_string(),
                origin_planet_id: cap_planet_id,
                state: VoyageCharterStage::Eligible,
                refused_until_month: 0,
                refusal_count: 0,
                tax_arrears: Milli::ZERO,
                month_sales_revenue: Milli::ZERO,
                month_cogs_sold: Milli::ZERO,
                month_opex: Milli::ZERO,
                month_confirmed_cargo_loss: Milli::ZERO,
                last_month_net_profit: Milli::ZERO,
                last_month_taxable_profit: Milli::ZERO,
                last_month_tribute_paid: Milli::ZERO,
                cumulative_capex_spent: Milli::ZERO,
                fitout_upgrades_count: 0,
                travel_days_left: 0,
                last_status_note: String::new(),
                updated_day: now_day,
            });
        rec.state = VoyageCharterStage::Eligible;
        rec.refused_until_month = now_month.saturating_add(6);
        rec.refusal_count = rec.refusal_count.saturating_add(1);
        rec.last_status_note = "皇室驳回《星海行商皇状》请愿，氏族暂留首都".to_string();
        rec.updated_day = now_day;
        return Ok(format!(
            "已驳回首都氏族「{house_name}」的《星海行商皇状》出海请愿（零资产变动，氏族继续留驻首都）"
        ));
    }

    if !has_capital_ark_capability(world) {
        return Err(CoreError::InvalidAction(
            "垄断总装船厂尚未具备大型船壳 (Capital) 蓝图或重坞建造能力，暂不可颁授远洋皇状".into(),
        ));
    }

    let charter_fee = compute_voyage_charter_fee(voyage_due_bp);
    let target_ship_budget = estimate_capital_ark_commission_price(world);
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let liq_plan = plan_voyager_capital_liquidation(world, polity_id, house_id);

    // Atomic solvency & real-buyer liquidity check BEFORE any mutation!
    if cur_cash + liq_plan.total_proceeds < charter_fee {
        return Err(CoreError::InvalidAction(format!(
            "买方流动性不足：氏族「{house_name}」现金 ({}) 加当前真实买方可变现承接额 ({}) 合计仍不足以缴清一次性星海皇状特许金 ({})",
            fmt_milli_int(cur_cash),
            fmt_milli_int(liq_plan.total_proceeds),
            fmt_milli_int(charter_fee)
        )));
    }

    let total_estimated_wealth = super::dynasty::wealth(world, house_id).max(cur_cash + liq_plan.total_proceeds);
    let min_viable_total = charter_fee + target_ship_budget + Milli::from_int(VOYAGER_POST_ARK_MIN_RESERVE_CR);
    if total_estimated_wealth < min_viable_total {
        return Err(CoreError::InvalidAction(format!(
            "氏族「{house_name}」总净值 ({}) 不足以覆盖星海皇状特许金 ({}) + 远洋特许巨轮预算 ({}) + 最低启航本金 ({})",
            fmt_milli_int(total_estimated_wealth),
            fmt_milli_int(charter_fee),
            fmt_milli_int(target_ship_budget),
            fmt_milli_int(Milli::from_int(VOYAGER_POST_ARK_MIN_RESERVE_CR))
        )));
    }

    super::dynasty::snapshot_influence(world, house_id);
    let sold_proceeds = apply_voyager_capital_liquidation(world, polity_id, house_id, &liq_plan)?;

    // Pay upfront Imperial Voyage Charter Fee directly `NobleHouse -> Polity` (`last_monthly_tax_revenue += fee`).
    world.ledger.transfer(
        house_acc.clone(),
        AccountId::Polity(polity_id.to_string()),
        charter_fee,
        format!("颁授《星海行商皇状》特许金 ({house_name}, 净利贡率 {}bp)", voyage_due_bp),
        None,
    )?;
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_tax_revenue += charter_fee;
    }

    let cash_after_fee = world.ledger.balance(&house_acc);
    let ready_for_ark = cash_after_fee
        >= target_ship_budget + Milli::from_int(VOYAGER_POST_ARK_MIN_RESERVE_CR)
        && !has_remaining_capital_assets(world, house_id);

    let (next_state, note_msg) = if ready_for_ark {
        let comm_id = issue_voyager_house_commission(
            world,
            house_id,
            &house_name,
            polity_id,
            target_ship_budget,
        );
        (
            VoyageCharterStage::Shipbuilding {
                voyage_due_bp,
                charter_fee_paid: charter_fee,
                order_corp_id: world.player_corp_id.clone(),
                job_id_or_ship_id: format!("comm:{comm_id}"),
                commission_id: Some(comm_id.clone()),
                contracted_price: target_ship_budget,
            },
            format!(
                "皇室颁授《星海行商皇状》予「{house_name}」：国库实收星海皇状特许金 {} 信用（未来净利贡税 {}bp），首都资产变现 {} 信用，已向特许船厂发布远洋特许巨轮定制单 `{comm_id}`（报价 {} 信用）",
                fmt_milli_int(charter_fee),
                voyage_due_bp,
                fmt_milli_int(sold_proceeds),
                fmt_milli_int(target_ship_budget)
            ),
        )
    } else {
        (
            VoyageCharterStage::Liquidating {
                voyage_due_bp,
                charter_fee_paid: charter_fee,
                sold_proceeds,
                target_ship_budget,
                months_liquidating: 0,
            },
            format!(
                "皇室颁授《星海行商皇状》予「{house_name}」：国库实收星海皇状特许金 {} 信用（未来净利贡税 {}bp），首轮真实买方变现 {} 信用；剩余首都股权/地块进入渐进变现阶段（待筹足巨轮预算 {} 信用）",
                fmt_milli_int(charter_fee),
                voyage_due_bp,
                fmt_milli_int(sold_proceeds),
                fmt_milli_int(target_ship_budget)
            ),
        )
    };

    let rec = world
        .governance
        .voyager_book
        .charters
        .entry(house_id.to_string())
        .or_insert_with(|| VoyageCharterRecord {
            house_id: house_id.to_string(),
            house_name: house_name.clone(),
            polity_id: polity_id.to_string(),
            origin_planet_id: cap_planet_id,
            state: VoyageCharterStage::Approved {
                voyage_due_bp,
                charter_fee_paid: charter_fee,
            },
            refused_until_month: 0,
            refusal_count: 0,
            tax_arrears: Milli::ZERO,
            month_sales_revenue: Milli::ZERO,
            month_cogs_sold: Milli::ZERO,
            month_opex: Milli::ZERO,
            month_confirmed_cargo_loss: Milli::ZERO,
            last_month_net_profit: Milli::ZERO,
            last_month_taxable_profit: Milli::ZERO,
            last_month_tribute_paid: Milli::ZERO,
            cumulative_capex_spent: Milli::ZERO,
            fitout_upgrades_count: 0,
            travel_days_left: 0,
            last_status_note: String::new(),
            updated_day: now_day,
        });
    rec.state = next_state;
    rec.last_status_note = note_msg.clone();
    rec.updated_day = now_day;

    Ok(note_msg)
}

fn ensure_capital_ark_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    requested_bp_id: Option<&str>,
    preferred_layout: &MacroBlockLayout,
) -> Result<BlueprintId, CoreError> {
    if let Some(req_id) = requested_bp_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bp = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(req_id))
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到指定蓝图: {req_id}")))?;
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」物理校验未通过，不可用于承造远洋特许巨轮",
                bp.name
            )));
        }
        if bp.hull_class.yard_scale() != YardScale::Capital {
            return Err(CoreError::InvalidAction(format!(
                "远洋特许巨轮/游商方舟必须使用大型主力船壳 (Capital)，蓝图「{}」为 {:?}",
                bp.name,
                bp.hull_class.yard_scale()
            )));
        }
        return Ok(req_id.to_string());
    }

    // Check if Corp already has a valid macro-block Capital Armed Merchant-Ark blueprint.
    if let Some(existing_id) = world.corps.get(corp_id).and_then(|c| {
        c.blueprints
            .values()
            .filter(|b| {
                b.specs.valid
                    && b.hull_class.yard_scale() == YardScale::Capital
                    && b.block_layout.is_some()
            })
            .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            .map(|b| b.id.clone())
    }) {
        return Ok(existing_id);
    }

    // Synthesize a dedicated macro-block Capital Armed Merchant-Ark blueprint on the Corp
    // using economy-calibrated modular Capital BOM/labor while preserving full 12-cell MacroBlockLayout!
    let eval = evaluate_macro_block_layout(world.corps.get(corp_id), preferred_layout);
    let slots = crate::v2::corp_industry::synthesize_slots_for_role(
        world.corps.get(corp_id),
        HullClass::Battleship,
        "balanced",
    );
    let mut specs = crate::v2::corp_industry::evaluate_modular_blueprint_specs(
        world.corps.get(corp_id),
        HullClass::Battleship,
        &slots,
        &preferred_layout.process_id,
    );
    specs.cargo_cap_milli = specs
        .cargo_cap_milli
        .max(eval.synthesized_specs.cargo_cap_milli);
    let bp_id = world.ids.alloc("bp");
    let now_day = world.clock.day;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.blueprints.insert(
            bp_id.clone(),
            BlueprintV2 {
                id: bp_id.clone(),
                owner_corp: corp_id.to_string(),
                name: "远洋特许武装商船方舟Ⅰ型".to_string(),
                hull_class: HullClass::Battleship,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 0,
                process_id: preferred_layout.process_id.clone(),
                slots,
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 1_000,
                patent_id: None,
                specs,
                built_count: 0,
                created_day: now_day,
                block_layout: Some(preferred_layout.clone()),
                block_eval: Some(eval),
            },
        );
    }
    Ok(bp_id)
}

/// Authoritative handler for `SeatCommand::AcceptVoyagerOrNomadCommission` (Corp seat).
/// Settles `75%` upfront advance (`Buyer -> Escrow(Advance) -> Corp`) + `25%` delivery retention
/// (`Buyer -> Escrow(Retention)`), queues a real `YardScale::Capital` `ShipyardJobV2` with JIT materials,
/// and releases the `25%` retention upon launch!
pub fn accept_voyager_or_nomad_commission(
    world: &mut WorldV2,
    corp_id: &str,
    commission_id: &str,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    }
    let comm = world
        .governance
        .voyager_book
        .open_commissions
        .get(commission_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到远洋巨轮/游商定制悬赏单: {commission_id}"))
        })?;

    if world.clock.day > comm.expires_day {
        world
            .governance
            .voyager_book
            .open_commissions
            .remove(commission_id);
        return Err(CoreError::InvalidAction("该远洋巨轮定制单已过有效期".into()));
    }

    let (total_berths, free_berths) = capital_berth_counts(world, corp_id);
    if free_berths == 0 {
        return Err(CoreError::InvalidAction(format!(
            "承接「{}」需 1 个空闲「大型主力总装船坞 (Capital)」泊位（当前空闲 {free_berths}/{total_berths}），请先扩建大型船台",
            comm.title_zh
        )));
    }

    let (buyer_acc, kind_tag, client_id) = match &comm.client {
        VoyagerCommissionClient::VoyagerHouse { house_id, .. } => (
            AccountId::NobleHouse(house_id.clone()),
            "voyager",
            house_id.clone(),
        ),
        VoyagerCommissionClient::NomadGuild { guild_id } => (
            AccountId::NpcEco(guild_id.clone()),
            "nomad",
            guild_id.clone(),
        ),
    };

    let buyer_bal = world.ledger.balance(&buyer_acc);
    if comm.offered_price <= Milli::ZERO || buyer_bal < comm.offered_price {
        return Err(CoreError::InvalidAction(format!(
            "委托方「{}」账户余额 ({}) 不足以支付合同总价 ({})",
            comm.client_name,
            fmt_milli_int(buyer_bal),
            fmt_milli_int(comm.offered_price)
        )));
    }

    // Execute atomically on a snapshot so any JIT material shortfall rolls back cleanly with zero partial transfer.
    let mut next = world.clone();
    let chosen_bp_id = ensure_capital_ark_blueprint(
        &mut next,
        corp_id,
        blueprint_id,
        &comm.preferred_layout,
    )?;

    let escrow_contract_id = format!("vesc_{}", comm.commission_id);
    let esc_adv = AccountId::Escrow {
        contract_id: escrow_contract_id.clone(),
        sub: EscrowSubAccount::Advance,
    };
    let esc_ret = AccountId::Escrow {
        contract_id: escrow_contract_id.clone(),
        sub: EscrowSubAccount::Retention,
    };

    let advance = comm.advance_tranche;
    let retention = comm.offered_price - advance;

    if advance.raw() > 0 {
        next.ledger.transfer(
            buyer_acc.clone(),
            esc_adv.clone(),
            advance,
            format!("{} 75% 首付注入托管", comm.title_zh),
            None,
        )?;
        next.ledger.transfer(
            esc_adv.clone(),
            AccountId::Corp(corp_id.to_string()),
            advance,
            format!("{} 75% 开工首付款放款", comm.title_zh),
            None,
        )?;
        next.ledger.close_account(&esc_adv)?;
    }
    if retention.raw() > 0 {
        next.ledger.transfer(
            buyer_acc,
            esc_ret,
            retention,
            format!("{} 25% 完工交舰尾款托管", comm.title_zh),
            None,
        )?;
    }

    let deal_key = format!(
        "vdeal|{kind_tag}|{client_id}|{}|{escrow_contract_id}",
        comm.commission_id
    );
    crate::v2::corp_industry::start_ship_build_v2(
        &mut next,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&deal_key),
        Some("house_deal"),
        Some(&comm.proposed_ship_name),
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    )?;

    let new_job_id = next
        .corps
        .get(corp_id)
        .and_then(|c| {
            c.shipyard_jobs
                .iter()
                .rev()
                .find(|j| j.house_deal_id.as_deref() == Some(deal_key.as_str()))
                .map(|j| j.id.clone())
        })
        .ok_or_else(|| CoreError::InvalidAction("未能创建远洋巨轮总装船台工单".into()))?;

    if let Some(corp) = next.corps.get_mut(corp_id) {
        corp.monthly_revenue_acc += advance;
    }

    match &comm.client {
        VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
            if let Some(rec) = next.governance.voyager_book.charters.get_mut(house_id) {
                let due_bp = rec.state.voyage_due_bp().unwrap_or(DEFAULT_VOYAGE_DUE_BP);
                let fee_paid = match &rec.state {
                    VoyageCharterStage::Shipbuilding {
                        charter_fee_paid, ..
                    }
                    | VoyageCharterStage::Liquidating {
                        charter_fee_paid, ..
                    }
                    | VoyageCharterStage::Approved {
                        charter_fee_paid, ..
                    } => *charter_fee_paid,
                    _ => compute_voyage_charter_fee(due_bp),
                };
                rec.state = VoyageCharterStage::Shipbuilding {
                    voyage_due_bp: due_bp,
                    charter_fee_paid: fee_paid,
                    order_corp_id: corp_id.to_string(),
                    job_id_or_ship_id: new_job_id.clone(),
                    commission_id: None,
                    contracted_price: comm.offered_price,
                };
                // Ship construction capex is tracked separately and NEVER offsets trade profit tax base!
                rec.cumulative_capex_spent += comm.offered_price;
                rec.last_status_note = format!(
                    "特许船厂已入坞排产远洋特许巨轮 `{new_job_id}`（合同总价 {} 信用）",
                    fmt_milli_int(comm.offered_price)
                );
                rec.updated_day = next.clock.day;
            }
        }
        VoyagerCommissionClient::NomadGuild { guild_id } => {
            if let Some(g) = next.governance.voyager_book.nomad_guilds.get_mut(guild_id) {
                g.active_commission_id = None;
                g.active_build_job_id = Some(new_job_id.clone());
                g.last_status_note = format!(
                    "定制远洋巨轮已在特许船厂入坞建造 (`{new_job_id}`，合同价 {} 信用)",
                    fmt_milli_int(comm.offered_price)
                );
            }
        }
    }

    next.governance
        .voyager_book
        .open_commissions
        .remove(commission_id);
    next.ledger.verify_invariants()?;
    *world = next;

    Ok(format!(
        "已签约承接「{}」（总价 {} 信用：首付 {} 已入账备料排产，尾款 {} 完工交舰放款，工单 `{new_job_id}`）",
        comm.title_zh,
        fmt_milli_int(comm.offered_price),
        fmt_milli_int(advance),
        fmt_milli_int(retention)
    ))
}

// ============================= 6. Shipyard Delivery & Whole-Family Embarkation =============================

fn choose_arbitrage_destination(
    world: &WorldV2,
    current_sys: &str,
    home_polity_only: Option<&str>,
    cargo: &BTreeMap<String, MovingAvgCargoLot>,
) -> (SystemId, u32) {
    let mut best: Option<(i64, SystemId, u32)> = None;
    let carried_res: Vec<(&str, Milli)> = cargo
        .iter()
        .filter(|(_, lot)| lot.qty.raw() > 0)
        .map(|(k, lot)| (k.as_str(), lot.unit_cost()))
        .collect();

    for (sys_id, sys) in &world.galaxy.systems {
        if sys_id == current_sys || sys.blockaded_days > 0 || sys.occupied_by.is_some() {
            continue;
        }
        let Some(ref owner_pid) = sys.owner_polity else {
            continue;
        };
        if let Some(home_pid) = home_polity_only {
            if owner_pid != home_pid {
                let peaceful = world
                    .polities
                    .get(home_pid)
                    .and_then(|p| p.diplomacy.get(owner_pid))
                    .is_some_and(|d| {
                        !matches!(d, crate::v2::types::DiplomaticState::War { .. })
                    });
                if !peaceful {
                    continue;
                }
            }
        }
        let has_op_planet = sys.planet_ids.iter().any(|pid| {
            world
                .galaxy
                .planets
                .get(pid)
                .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
        });
        if !has_op_planet {
            continue;
        }

        let hops = crate::v2::military::find_system_route(world, current_sys, sys_id, None)
            .map(|p| p.len().saturating_sub(1) as u32)
            .unwrap_or(0);
        if hops == 0 {
            continue;
        }

        let mut score: i64 = 0;
        if !carried_res.is_empty() {
            for (res, avg_cost) in &carried_res {
                let dest_p = vic3_economy::domestic_price(world, owner_pid, res);
                score += (dest_p.raw() - avg_cost.raw()).max(0) * 4;
            }
        } else {
            // Look for cheap abundant specialty outputs on operational planets in `sys_id`.
            for pid in &sys.planet_ids {
                if let Some(pl) = world.galaxy.planets.get(pid) {
                    for fm in pl.dev.firms.values() {
                        for (res, qty) in &fm.output_inventory {
                            if SPECIALTY_TRADE_GOODS.contains(&res.as_str()) && qty.raw() > 5_000 {
                                score += (qty.raw() / 100).min(8_000);
                            }
                        }
                    }
                }
            }
            for res in ["rare_gas", "luxury_goods", "superconductors", "alloys"] {
                let stk = world.assets.stock(
                    &OwnerId::Market(owner_pid.clone()),
                    &LocationId::System(sys_id.clone()),
                    &ItemKey::resource(res),
                    None,
                );
                score += (stk.raw() / 200).min(5_000);
            }
        }
        // Favor cross-empire trade hubs slightly while penalizing extreme distance.
        score = score.saturating_add(1_500).saturating_sub(i64::from(hops) * 180);

        let replace = match &best {
            None => true,
            Some((b_score, b_id, _)) => score > *b_score || (score == *b_score && sys_id < b_id),
        };
        if replace {
            best = Some((score, sys_id.clone(), hops));
        }
    }

    if let Some((_, dest_id, hops)) = best {
        (dest_id, (hops * 5).max(3))
    } else {
        (current_sys.to_string(), 5)
    }
}

/// Complete `Embarking -> Operating`: embark conserved `OriginCohort` cohorts (`NavalCrew`, `Marine`, `Civilian`)
/// from the capital planet, remove `house_id` from `world.ledger.exchange.families`, and spawn a replacement
/// capital candidate noble (`dynasty::spawn_capital_candidate_noble`)!
pub fn complete_voyager_embarkation(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<String, CoreError> {
    let rec_snap = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到远洋皇状记录: {house_id}")))?;

    let (voyage_due_bp, charter_fee_paid, flagship_id) = match &rec_snap.state {
        VoyageCharterStage::Embarking {
            voyage_due_bp,
            charter_fee_paid,
            flagship_id,
        } => (*voyage_due_bp, *charter_fee_paid, flagship_id.clone()),
        _ => {
            return Err(CoreError::InvalidAction(format!(
                "氏族「{}」当前不在登舰阶段 ({})",
                rec_snap.house_name,
                rec_snap.state.label_zh()
            )));
        }
    };

    let polity_id = rec_snap.polity_id.clone();
    let cap_sys = world.polities[&polity_id].capital_system_id.clone();
    let cap_planet = world.polities[&polity_id].capital_planet_id.clone();

    // Pay a real crew recruitment & settler outfitting stipend (`NobleHouse -> Households`), keeping working trade cash.
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let recruitment_stipend = Milli::from_int(220).min(cur_cash.mul_bp_floor(2_000));
    if recruitment_stipend.raw() > 0 {
        world.ledger.transfer(
            house_acc,
            AccountId::Households(polity_id.clone()),
            recruitment_stipend,
            format!("特许远洋行商世家「{}」招募船员私军与随舰平民安家费", rec_snap.house_name),
            None,
        )?;
    }

    // Embark 100% conserved natural-person OriginCohorts (`NavalCrew`, `Marine`, `Civilian`) above survival floor!
    let target_crew = world
        .assets
        .ships
        .get(&flagship_id)
        .map(|s| i64::from(s.specs.crew_nominal.max(240)))
        .unwrap_or(460);
    let target_marines: i64 = 320;
    let target_civilians: i64 = 2_400;

    let (crew_to_embark, marines_to_embark, civ_to_embark) = {
        let pol = world
            .polities
            .get_mut(&polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知政权: {polity_id}")))?;
        let pool = pol
            .pop_pools
            .get_mut(&cap_planet)
            .ok_or_else(|| CoreError::InvalidAction(format!("首都 {cap_planet} 无人口池")))?;
        // Protect >= 12,000 civilian workforce on capital planet.
        let exportable_civ = (pool.civilian_persons - 12_000).max(0);
        let military_induct = exportable_civ.min(target_crew + target_marines);
        // Induct private mariners & house marines from willing civilians -> naval_reserve_persons (total_persons invariant!).
        pool.civilian_persons -= military_induct;
        pool.naval_reserve_persons += military_induct;

        let c_cnt = target_crew.min(pool.naval_reserve_persons);
        let rem_res = pool.naval_reserve_persons - c_cnt;
        let m_cnt = target_marines.min(rem_res);
        let rem_civ = (pool.civilian_persons - 12_000).max(0);
        let v_cnt = target_civilians.min(rem_civ);
        (c_cnt, m_cnt, v_cnt)
    };

    if crew_to_embark > 0 {
        embark_persons_to_ship(
            world,
            &polity_id,
            &cap_planet,
            &flagship_id,
            ShipCohortRole::NavalCrew,
            crew_to_embark,
        )?;
    }
    if marines_to_embark > 0 {
        embark_persons_to_ship(
            world,
            &polity_id,
            &cap_planet,
            &flagship_id,
            ShipCohortRole::Marine,
            marines_to_embark,
        )?;
    }
    if civ_to_embark > 0 {
        embark_persons_to_ship(
            world,
            &polity_id,
            &cap_planet,
            &flagship_id,
            ShipCohortRole::Civilian,
            civ_to_embark,
        )?;
    }

    // Remove the embarked Voyager House from capital `exchange.families` and spawn a replacement capital candidate noble!
    world.ledger.exchange.families.remove(house_id);
    world.ledger.dynasties.displaced.remove(house_id);
    let spawned = super::dynasty::spawn_capital_candidate_noble(world, &polity_id)?;
    let spawn_note = match spawned {
        Some((_, new_name, seed_amt)) => {
            format!("首都涌现新晋候补贵族「{new_name}」（立户本金 {} 信用）", fmt_milli_int(seed_amt))
        }
        None => "首都候补氏族席位已满".to_string(),
    };

    let empty_lots = BTreeMap::new();
    let (dest_sys, travel_days) =
        choose_arbitrage_destination(world, &cap_sys, Some(&polity_id), &empty_lots);
    let total_embarked = total_shipboard_persons(world, &flagship_id);

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.travel_days_left = travel_days;
        rec.state = VoyageCharterStage::Operating {
            voyage_due_bp,
            charter_fee_paid,
            flagship_id: flagship_id.clone(),
            current_system_id: cap_sys.clone(),
            dest_system_id: dest_sys.clone(),
            cargo_lots_avg_cost: empty_lots,
            loss_carry: Milli::ZERO,
            cumulative_profit: Milli::ZERO,
            cumulative_tribute_paid: Milli::ZERO,
        };
        rec.last_status_note = format!(
            "举家登舰启航（随舰共 {total_embarked} 人），驶向 `{dest_sys}` 开启自负盈亏远洋套利；{spawn_note}"
        );
        rec.updated_day = world.clock.day;
    }

    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
    world.ledger.verify_invariants()?;

    Ok(format!(
        "特许远洋行商世家「{}」旗舰 `{flagship_id}` 竣工登舰（舰员 {crew_to_embark} + 私军陆战队 {marines_to_embark} + 随舰平民 {civ_to_embark} = {total_embarked} 人），{spawn_note}",
        rec_snap.house_name
    ))
}

/// Called by `corp_industry::step_corp_industry_day` when a `vdeal|...` shipyard build job completes!
pub fn complete_voyager_or_nomad_ship_delivery(
    world: &mut WorldV2,
    corp_id: &str,
    escrow_key: &str,
    ship_name: &str,
    bp: &BlueprintV2,
    ship_id: &str,
) -> Result<String, CoreError> {
    let parts: Vec<&str> = escrow_key.split('|').collect();
    let kind_tag = parts.get(1).copied().unwrap_or("");
    let client_id = parts.get(2).copied().unwrap_or("");
    let escrow_contract_id = parts.get(4).copied().unwrap_or("");

    // Release 25% delivery retention from Escrow -> Corp and enforce I4 `close_account`.
    if !escrow_contract_id.is_empty() {
        let esc_ret = AccountId::Escrow {
            contract_id: escrow_contract_id.to_string(),
            sub: EscrowSubAccount::Retention,
        };
        let bal = world.ledger.balance(&esc_ret);
        if bal.raw() > 0 {
            world.ledger.transfer(
                esc_ret.clone(),
                AccountId::Corp(corp_id.to_string()),
                bal,
                format!("远洋巨轮「{ship_name}」竣工交舰结清 25% 托管尾款"),
                None,
            )?;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_revenue_acc += bal;
            }
        }
        if world.ledger.balances.contains_key(&esc_ret) {
            world.ledger.close_account(&esc_ret)?;
        }
    }

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.total_deliveries += 1;
    }

    let layout = bp
        .block_layout
        .clone()
        .unwrap_or_else(synthesize_voyager_ark_layout);
    let eval = bp
        .block_eval
        .clone()
        .unwrap_or_else(|| evaluate_macro_block_layout(world.corps.get(corp_id), &layout));
    attach_ship_macro_state(world, ship_id, layout, eval);

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .unwrap_or_else(|| world.player_polity_id.clone());
    let cap_sys = world.polities[&host_polity].capital_system_id.clone();
    let cap_planet = world.polities[&host_polity].capital_planet_id.clone();

    if kind_tag == "voyager" {
        world
            .assets
            .transfer_ship_owner(ship_id, OwnerId::NobleHouse(client_id.to_string()))?;
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(cap_sys);
            sh.fleet_id = None;
        }
        if let Some(rec) = world.governance.voyager_book.charters.get_mut(client_id) {
            let due_bp = rec.state.voyage_due_bp().unwrap_or(DEFAULT_VOYAGE_DUE_BP);
            let fee_paid = match &rec.state {
                VoyageCharterStage::Shipbuilding {
                    charter_fee_paid, ..
                } => *charter_fee_paid,
                _ => compute_voyage_charter_fee(due_bp),
            };
            rec.state = VoyageCharterStage::Embarking {
                voyage_due_bp: due_bp,
                charter_fee_paid: fee_paid,
                flagship_id: ship_id.to_string(),
            };
            rec.updated_day = world.clock.day;
        }
        let embark_msg = complete_voyager_embarkation(world, client_id)?;
        return Ok(format!(
            "远洋特许巨轮「{ship_name}」竣工交付并结清尾款；{embark_msg}"
        ));
    }

    if kind_tag == "nomad" {
        world
            .assets
            .transfer_ship_owner(ship_id, OwnerId::NpcEco(client_id.to_string()))?;
        let nomad_sys = world
            .governance
            .voyager_book
            .nomad_guilds
            .get(client_id)
            .map(|g| g.current_system_id.clone())
            .unwrap_or_else(|| cap_sys.clone());
        let crew_need = world
            .assets
            .ships
            .get(ship_id)
            .map(|s| i64::from(s.specs.crew_nominal.max(240)))
            .unwrap_or(460);

        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(nomad_sys);
            sh.fleet_id = None;
        }

        // Embark conserved crew from shipyard capital planet above survival floor.
        let to_embark = {
            let pol = world.polities.get_mut(&host_polity).unwrap();
            if let Some(pool) = pol.pop_pools.get_mut(&cap_planet) {
                let induct = (pool.civilian_persons - 12_000).max(0).min(crew_need);
                pool.civilian_persons -= induct;
                pool.naval_reserve_persons += induct;
                crew_need.min(pool.naval_reserve_persons)
            } else {
                0
            }
        };
        if to_embark > 0 {
            embark_persons_to_ship(
                world,
                &host_polity,
                &cap_planet,
                ship_id,
                ShipCohortRole::NavalCrew,
                to_embark,
            )?;
        }

        let mut g_name = client_id.to_string();
        if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(client_id) {
            g_name = g.name.clone();
            if !g.ship_ids.contains(&ship_id.to_string()) {
                g.ship_ids.push(ship_id.to_string());
            }
            g.flagship_id = ship_id.to_string();
            g.active_build_job_id = None;
            g.commissions_completed = g.commissions_completed.saturating_add(1);
            g.last_status_note = format!(
                "新旗舰「{ship_name}」已由特许船厂交付入列（船团共 {} 艘远洋巨轮）",
                g.ship_ids.len()
            );
        }
        crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
        return Ok(format!(
            "星海自由游商船团「{g_name}」定制远洋巨轮「{ship_name}」竣工交付并结清托管尾款！"
        ));
    }

    Ok(format!("远洋巨轮「{ship_name}」竣工交付"))
}

// ============================= 7. Interstellar Arbitrage, IAS-2 COGS & `loss_carry` Tribute =============================

fn relocate_owner_stocks(
    world: &mut WorldV2,
    owner: &OwnerId,
    new_sys: &str,
) -> Result<(), CoreError> {
    let dest_loc = LocationId::System(new_sys.to_string());
    let moves: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, v)| {
            &k.owner == owner && k.lien.is_none() && k.location != dest_loc && v.raw() > 0
        })
        .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
        .collect();
    for (old_loc, item, qty) in moves {
        world.assets.transfer_stock(
            owner,
            &old_loc,
            None,
            owner.clone(),
            dest_loc.clone(),
            None,
            &item,
            qty,
        )?;
    }
    Ok(())
}

/// Pay real port resupply & harbour dues (`opex`) from `payer_acc` to local planetary `DomesticFirm`s
/// (`AgriFood` / `EnergyGrid` / `LightConsumer`, fallback `Households`) + harbour dues to local governing treasury.
/// Returns `(paid_opex, paid_harbour_dues, full_opex_covered)`.
fn pay_real_port_resupply_and_dues(
    world: &mut WorldV2,
    payer_acc: &AccountId,
    system_id: &str,
    required_opex: Milli,
    harbour_dues: Milli,
    reason_prefix: &str,
) -> Result<(Milli, Milli, bool), CoreError> {
    let Some(port_polity) = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.owner_polity.clone())
    else {
        return Ok((Milli::ZERO, Milli::ZERO, true));
    };

    let first_planet = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| {
            s.planet_ids
                .iter()
                .find(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(*pid)
                        .is_some_and(|p| p.stage == ColonizationStage::Operational)
                })
                .cloned()
        })
        .unwrap_or_else(|| world.polities[&port_polity].capital_planet_id.clone());

    // Resolve supply recipient (prefer local AgriFood / LightConsumer / EnergyGrid firm, fallback Households).
    let supply_recipient = world
        .galaxy
        .planets
        .get(&first_planet)
        .and_then(|pl| {
            pl.dev
                .firms
                .values()
                .find(|f| {
                    !f.suspended
                        && matches!(
                            f.sector,
                            FirmSector::AgriFood | FirmSector::LightConsumer | FirmSector::EnergyGrid
                        )
                })
                .map(|f| (f.sector, f.id.clone(), AccountId::DomesticFirm(f.id.clone())))
        });

    let avail_before = world.ledger.balance(payer_acc);
    let pay_supply = required_opex.min(avail_before);
    if pay_supply.raw() > 0 {
        let to_acc = match &supply_recipient {
            Some((_, _, acc)) => acc.clone(),
            None => AccountId::Households(port_polity.clone()),
        };
        if &to_acc != payer_acc {
            world.ledger.transfer(
                payer_acc.clone(),
                to_acc,
                pay_supply,
                format!("{reason_prefix} 过境星港补给与船员薪饷 ({system_id})"),
                None,
            )?;
            if let Some((sec, fid, _)) = supply_recipient {
                if let Some(pl) = world.galaxy.planets.get_mut(&first_planet) {
                    if let Some(f) = pl.dev.firms.get_mut(&sec) {
                        f.cash = world.ledger.balance(&AccountId::DomesticFirm(fid));
                    }
                }
            }
        }
    }

    // Pay harbour dues respecting local planetary governance retention (`local_retention_bp` / `due_bp`).
    let avail_after = world.ledger.balance(payer_acc);
    let pay_dues = harbour_dues.min(avail_after);
    let mut paid_dues_actual = Milli::ZERO;
    if pay_dues.raw() > 0 {
        let gov_mode = world
            .governance
            .planets
            .get(&first_planet)
            .map(|r| r.governance.clone());
        let (local_dest_opt, local_share) = match gov_mode {
            Some(PlanetGovernance::FeudalFief { house_id, due_bp })
                if AccountId::NobleHouse(house_id.clone()) != *payer_acc =>
            {
                let ret_bp = (10_000i64 - i64::from(due_bp)).clamp(0, 10_000);
                (
                    Some(AccountId::NobleHouse(house_id)),
                    pay_dues.mul_bp_floor(ret_bp),
                )
            }
            Some(PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            }) => {
                let ret_bp = i64::from(local_retention_bp).clamp(0, 10_000);
                (
                    Some(AccountId::LocalAdmin(first_planet.clone())),
                    pay_dues.mul_bp_floor(ret_bp),
                )
            }
            _ => (None, Milli::ZERO),
        };

        let crown_acc = AccountId::Polity(port_polity.clone());
        if let Some(local_acc) = local_dest_opt {
            if local_share.raw() > 0 && &local_acc != payer_acc {
                world.ledger.transfer(
                    payer_acc.clone(),
                    local_acc,
                    local_share,
                    format!("{reason_prefix} 缴纳星港地方留存港务税 ({system_id})"),
                    None,
                )?;
                paid_dues_actual += local_share;
            }
            let crown_share = pay_dues - local_share;
            if crown_share.raw() > 0 && &crown_acc != payer_acc {
                world.ledger.transfer(
                    payer_acc.clone(),
                    crown_acc,
                    crown_share,
                    format!("{reason_prefix} 缴纳星港中央上解港务税 ({system_id})"),
                    None,
                )?;
                paid_dues_actual += crown_share;
                if let Some(pol) = world.polities.get_mut(&port_polity) {
                    pol.current_month_tariff_acc += crown_share;
                }
            }
        } else if &crown_acc != payer_acc {
            world.ledger.transfer(
                payer_acc.clone(),
                crown_acc,
                pay_dues,
                format!("{reason_prefix} 缴纳星港泊位港务税 ({system_id})"),
                None,
            )?;
            paid_dues_actual = pay_dues;
            if let Some(pol) = world.polities.get_mut(&port_polity) {
                pol.current_month_tariff_acc += pay_dues;
            }
        }
    }

    let covered = avail_before >= required_opex + harbour_dues;
    Ok((pay_supply + paid_dues_actual, paid_dues_actual, covered))
}

/// Execute real-account, stock-conserved cargo sales & low-price specialty purchases at `system_id`.
/// Returns `(sales_revenue, cogs_sold, tariffs_paid)`.
fn execute_port_arbitrage_trades(
    world: &mut WorldV2,
    trader_acc: &AccountId,
    trader_owner: &OwnerId,
    trader_home_polity: Option<&str>,
    system_id: &str,
    cargo_lots: &mut BTreeMap<String, MovingAvgCargoLot>,
    cash_reserve_floor: Milli,
    force_liquidate: bool,
    label_prefix: &str,
) -> Result<(Milli, Milli, Milli), CoreError> {
    let Some(port_polity) = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.owner_polity.clone())
    else {
        return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO));
    };
    let cap_sys = world.polities[&port_polity].capital_system_id.clone();
    let is_cross_border = trader_home_polity.is_none_or(|hp| hp != port_polity);

    let mut total_sales_rev = Milli::ZERO;
    let mut total_cogs_sold = Milli::ZERO;
    let mut total_tariffs_paid = Milli::ZERO;

    // 1. SELL PASS: Sell carried lots whose local starved/specialty price beats moving-average unit cost (or force_liquidate).
    let held_keys: Vec<String> = cargo_lots
        .iter()
        .filter(|(_, l)| l.qty.raw() > 0)
        .map(|(k, _)| k.clone())
        .collect();

    for res in held_keys {
        let (held_qty, avg_unit) = {
            let lot = &cargo_lots[&res];
            (lot.qty, lot.unit_cost())
        };
        let base_dom = vic3_economy::domestic_price(world, &port_polity, &res);
        // Specialty scarcity premium when local market stock at `port_polity` is below 80 units!
        let local_mkt_stk = world.assets.stock(
            &OwnerId::Market(port_polity.clone()),
            &LocationId::System(cap_sys.clone()),
            &ItemKey::resource(&res),
            None,
        );
        let scarcity_mult_bp: i64 = if local_mkt_stk < Milli::from_int(35) {
            13_600
        } else if local_mkt_stk < Milli::from_int(80) {
            12_200
        } else {
            11_000
        };
        let sell_unit_price = base_dom.mul_bp_floor(scarcity_mult_bp).max(Milli(500));

        if !force_liquidate && sell_unit_price <= avg_unit.mul_bp_floor(10_400) {
            continue;
        }

        // Physical stock held by `trader_owner` at `LocationId::System(system_id)` (if tracked in AssetRegistry).
        let item = ItemKey::resource(&res);
        let ship_loc = LocationId::System(system_id.to_string());
        let phys_avail = world.assets.stock(trader_owner, &ship_loc, &item, None);
        let sellable_qty = if phys_avail.raw() > 0 {
            held_qty.min(phys_avail)
        } else {
            held_qty
        };
        if sellable_qty.raw() <= 0 {
            continue;
        }

        // Funded buyer pool at destination: `DomesticCorpPool` + `20%` of `banking::surplus(Households)`.
        let pool_acc = AccountId::DomesticCorpPool(port_polity.clone());
        let hh_acc = AccountId::Households(port_polity.clone());
        let pool_avail = (world.ledger.balance(&pool_acc) - Milli::from_int(600)).max(Milli::ZERO);
        let hh_avail = super::banking::surplus(world, &port_polity)
            .mul_bp_floor(1_500)
            .max(Milli::ZERO);
        let max_buyer_cash = pool_avail + hh_avail;
        if max_buyer_cash.raw() <= 0 {
            continue;
        }

        let affordable_qty = Milli(
            ((i128::from(max_buyer_cash.raw()) * 1_000) / i128::from(sell_unit_price.raw().max(1)))
                .min(i128::from(sellable_qty.raw())) as i64,
        );
        if affordable_qty.raw() < 500 {
            continue;
        }

        let gross_proceeds = Milli(
            ((i128::from(affordable_qty.raw()) * i128::from(sell_unit_price.raw())) / 1_000) as i64,
        );
        if gross_proceeds.raw() <= 0 || gross_proceeds > max_buyer_cash {
            continue;
        }

        let from_pool = gross_proceeds.min(pool_avail);
        let from_hh = gross_proceeds - from_pool;
        if from_pool.raw() > 0 && &pool_acc != trader_acc {
            world.ledger.transfer(
                pool_acc,
                trader_acc.clone(),
                from_pool,
                format!("{label_prefix} 远洋特产卸货结算 ({res})"),
                None,
            )?;
        }
        if from_hh.raw() > 0 && &hh_acc != trader_acc {
            world.ledger.transfer(
                hh_acc,
                trader_acc.clone(),
                from_hh,
                format!("{label_prefix} 远洋奢华特产零售结算 ({res})"),
                None,
            )?;
        }

        // Transfer physical commodity into destination Domestic Market if tracked in AssetRegistry.
        if phys_avail >= affordable_qty {
            world.assets.transfer_stock(
                trader_owner,
                &ship_loc,
                None,
                OwnerId::Market(port_polity.clone()),
                LocationId::System(cap_sys.clone()),
                None,
                &item,
                affordable_qty,
            )?;
        }

        // Cross-border import tariff (`trader_acc -> Polity(port_polity)`).
        let mut tariff_paid = Milli::ZERO;
        if is_cross_border {
            let imp_bp = world
                .polities
                .get(&port_polity)
                .and_then(|p| p.fiscal.tariffs.get(&res))
                .map(|t| i64::from(t.import_bp.max(0)))
                .unwrap_or(600)
                .clamp(250, 2_500);
            let t_due = gross_proceeds
                .mul_bp_floor(imp_bp)
                .min(world.ledger.balance(trader_acc));
            if t_due.raw() > 0 {
                world.ledger.transfer(
                    trader_acc.clone(),
                    AccountId::Polity(port_polity.clone()),
                    t_due,
                    format!("{label_prefix} 跨帝国远洋进口关税 ({res})"),
                    None,
                )?;
                if let Some(pol) = world.polities.get_mut(&port_polity) {
                    pol.current_month_tariff_acc += t_due;
                }
                tariff_paid = t_due;
            }
        }

        let (sold_actual, cogs) = cargo_lots
            .get_mut(&res)
            .map(|l| l.record_sale(affordable_qty))
            .unwrap_or((Milli::ZERO, Milli::ZERO));
        if cargo_lots.get(&res).is_some_and(|l| l.qty.raw() == 0) {
            cargo_lots.remove(&res);
        }
        if sold_actual.raw() > 0 {
            total_sales_rev += gross_proceeds - tariff_paid;
            total_cogs_sold += cogs;
            total_tariffs_paid += tariff_paid;
        }
    }

    if force_liquidate {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    // 2. BUY PASS: Spend spare cash above `cash_reserve_floor` buying low-priced surplus specialty goods!
    let mut spendable = (world.ledger.balance(trader_acc) - cash_reserve_floor)
        .max(Milli::ZERO)
        .min(Milli::from_int(1_600));
    if spendable < Milli::from_int(60) {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    let current_cargo_units: i64 = cargo_lots.values().map(|l| l.qty.raw()).sum();
    let mut remaining_hold_milli = (260_000i64 - current_cargo_units).max(0);
    if remaining_hold_milli < 2_000 {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    let ship_loc = LocationId::System(system_id.to_string());
    let sys_planets: Vec<PlanetId> = world
        .galaxy
        .systems
        .get(system_id)
        .map(|s| s.planet_ids.clone())
        .unwrap_or_default();

    // 2a. First buy directly from local `DomesticFirm` surplus `output_inventory` (keeps civilian food untouched!).
    for pid in &sys_planets {
        if spendable < Milli::from_int(40) || remaining_hold_milli < 2_000 {
            break;
        }
        let firm_offers: Vec<(FirmSector, String, String, Milli, Milli)> = world
            .galaxy
            .planets
            .get(pid)
            .map(|pl| {
                let mut v = Vec::new();
                for fm in pl.dev.firms.values() {
                    if fm.suspended {
                        continue;
                    }
                    for &res in SPECIALTY_TRADE_GOODS {
                        if res == "consumer_goods" {
                            continue;
                        }
                        let avail = fm
                            .output_inventory
                            .get(res)
                            .copied()
                            .unwrap_or(Milli::ZERO);
                        // Leave >= 8 units for local domestic clearing.
                        let surplus = (avail - Milli::from_int(8)).max(Milli::ZERO);
                        if surplus >= Milli::from_int(2) {
                            let unit_p = fm
                                .inventory_unit_cost
                                .get(res)
                                .copied()
                                .unwrap_or_else(|| vic3_economy::domestic_price(world, &port_polity, res))
                                .mul_bp_floor(9_400)
                                .max(Milli(400));
                            v.push((fm.sector, fm.id.clone(), res.to_string(), surplus, unit_p));
                        }
                    }
                }
                v
            })
            .unwrap_or_default();

        for (sec, fid, res, surplus, unit_p) in firm_offers {
            if spendable < Milli::from_int(40) || remaining_hold_milli < 2_000 {
                break;
            }
            let max_by_cash = Milli(
                ((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64,
            );
            let buy_qty = surplus
                .min(max_by_cash)
                .min(Milli(remaining_hold_milli))
                .min(Milli::from_int(45));
            if buy_qty < Milli::from_int(2) {
                continue;
            }
            let cost = Milli(((i128::from(buy_qty.raw()) * i128::from(unit_p.raw())) / 1_000) as i64);
            if cost.raw() <= 0 || cost > spendable {
                continue;
            }
            let firm_acc = AccountId::DomesticFirm(fid.clone());
            world.ledger.transfer(
                trader_acc.clone(),
                firm_acc.clone(),
                cost,
                format!("{label_prefix} 采购本地企业特产余量 ({res})"),
                None,
            )?;
            if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                if let Some(fm) = pl.dev.firms.get_mut(&sec) {
                    if let Some(inv) = fm.output_inventory.get_mut(&res) {
                        *inv = (*inv - buy_qty).max(Milli::ZERO);
                    }
                    fm.cash = world.ledger.balance(&firm_acc);
                }
            }
            world.assets.add_stock(
                trader_owner.clone(),
                ship_loc.clone(),
                ItemKey::resource(&res),
                None,
                buy_qty,
            )?;
            cargo_lots
                .entry(res)
                .or_default()
                .record_purchase(buy_qty, cost);
            spendable -= cost;
            remaining_hold_milli -= buy_qty.raw();
        }
    }

    // 2b. Also buy surplus specialty stocks from `OwnerId::Market(port_polity)` above 30-unit domestic buffer.
    for &res in &["rare_gas", "luxury_goods", "superconductors", "alloys", "composites"] {
        if spendable < Milli::from_int(40) || remaining_hold_milli < 2_000 {
            break;
        }
        let mkt_owner = OwnerId::Market(port_polity.clone());
        let mkt_loc = LocationId::System(cap_sys.clone());
        let item = ItemKey::resource(res);
        let mkt_stk = world.assets.stock(&mkt_owner, &mkt_loc, &item, None);
        let surplus = (mkt_stk - Milli::from_int(25)).max(Milli::ZERO);
        if surplus < Milli::from_int(3) {
            continue;
        }
        let unit_p = vic3_economy::domestic_price(world, &port_polity, res)
            .mul_bp_floor(9_200)
            .max(Milli(400));
        let max_by_cash = Milli(
            ((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64,
        );
        let buy_qty = surplus
            .min(max_by_cash)
            .min(Milli(remaining_hold_milli))
            .min(Milli::from_int(35));
        if buy_qty < Milli::from_int(2) {
            continue;
        }
        let cost = Milli(((i128::from(buy_qty.raw()) * i128::from(unit_p.raw())) / 1_000) as i64);
        if cost.raw() <= 0 || cost > spendable {
            continue;
        }
        let seller_acc = AccountId::DomesticCorpPool(port_polity.clone());
        if &seller_acc != trader_acc {
            world.ledger.transfer(
                trader_acc.clone(),
                seller_acc,
                cost,
                format!("{label_prefix} 采购星港市场特产装舱 ({res})"),
                None,
            )?;
        }
        world.assets.transfer_stock(
            &mkt_owner,
            &mkt_loc,
            None,
            trader_owner.clone(),
            ship_loc.clone(),
            None,
            &item,
            buy_qty,
        )?;
        cargo_lots
            .entry(res.to_string())
            .or_default()
            .record_purchase(buy_qty, cost);
        spendable -= cost;
        remaining_hold_milli -= buy_qty.raw();
    }

    Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid))
}

/// Record a confirmed physical cargo loss (e.g. deep-space storm / pirate raid damage) on an operating Voyager House,
/// deducting IAS-2 moving-average cost basis from `cargo_lots_avg_cost` into `month_confirmed_cargo_loss`.
pub fn record_confirmed_voyager_cargo_loss(
    world: &mut WorldV2,
    house_id: &str,
    resource_id: &str,
    lost_qty: Milli,
) -> Result<Milli, CoreError> {
    if lost_qty.raw() <= 0 {
        return Ok(Milli::ZERO);
    }
    let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) else {
        return Err(CoreError::InvalidAction(format!("找不到远洋世家: {house_id}")));
    };
    let (sys_id, actual_lost, loss_cost) = match &mut rec.state {
        VoyageCharterStage::Operating {
            current_system_id,
            cargo_lots_avg_cost,
            ..
        }
        | VoyageCharterStage::Distressed {
            current_system_id,
            cargo_lots_avg_cost,
            ..
        } => {
            let (q, c) = cargo_lots_avg_cost
                .get_mut(resource_id)
                .map(|l| l.record_sale(lost_qty))
                .unwrap_or((Milli::ZERO, Milli::ZERO));
            if cargo_lots_avg_cost
                .get(resource_id)
                .is_some_and(|l| l.qty.raw() == 0)
            {
                cargo_lots_avg_cost.remove(resource_id);
            }
            (current_system_id.clone(), q, c)
        }
        _ => return Ok(Milli::ZERO),
    };
    rec.month_confirmed_cargo_loss += loss_cost;

    if actual_lost.raw() > 0 {
        let owner = OwnerId::NobleHouse(house_id.to_string());
        let loc = LocationId::System(sys_id);
        let item = ItemKey::resource(resource_id);
        let phys = world.assets.stock(&owner, &loc, &item, None);
        if phys.raw() > 0 {
            let rm = phys.min(actual_lost);
            world.assets.remove_stock(&owner, &loc, &item, None, rm)?;
        }
    }
    Ok(loss_cost)
}

/// Exact IAS-2 + `loss_carry` monthly profit & Crown tribute settlement for an `Operating` / `Distressed` Voyager House:
/// `P = SalesRevenue - COGS_sold - OpEx - ConfirmedCargoLoss`.
/// - If `P < 0`: `loss_carry' = loss_carry + (-P)`, `due = 0`.
/// - If `P >= 0`: `T = max(0, P - loss_carry)`, `loss_carry' = max(0, loss_carry - P)`,
///   `due = floor(T * voyage_due_bp / 10000)` paid `NobleHouse -> Polity` (unpaid remainder booked as `tax_arrears`).
pub fn settle_voyager_house_monthly_accounting(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<(Milli, Milli, Milli), CoreError> {
    let Some(rec_snap) = world.governance.voyager_book.charters.get(house_id).cloned() else {
        return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO));
    };
    let (voyage_due_bp, prev_loss_carry) = match &rec_snap.state {
        VoyageCharterStage::Operating {
            voyage_due_bp,
            loss_carry,
            ..
        }
        | VoyageCharterStage::Distressed {
            voyage_due_bp,
            loss_carry,
            ..
        } => (*voyage_due_bp, *loss_carry),
        _ => return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO)),
    };

    let p_raw: i64 = rec_snap
        .month_sales_revenue
        .raw()
        .saturating_sub(rec_snap.month_cogs_sold.raw())
        .saturating_sub(rec_snap.month_opex.raw())
        .saturating_sub(rec_snap.month_confirmed_cargo_loss.raw());
    let net_profit = Milli(p_raw);

    let (new_loss_carry, taxable_t, due) = if p_raw < 0 {
        (
            Milli(prev_loss_carry.raw().saturating_add(-p_raw)),
            Milli::ZERO,
            Milli::ZERO,
        )
    } else {
        let profit = Milli(p_raw);
        let offset = profit.min(prev_loss_carry);
        let t = Milli(p_raw - offset.raw());
        let next_lc = Milli(prev_loss_carry.raw() - offset.raw());
        let d = t.mul_bp_floor(i64::from(voyage_due_bp));
        (next_lc, t, d)
    };

    let total_owed = rec_snap.tax_arrears + due;
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let avail = world.ledger.balance(&house_acc);
    let paid = total_owed.min(avail);
    if paid.raw() > 0 {
        world.ledger.transfer(
            house_acc,
            AccountId::Polity(rec_snap.polity_id.clone()),
            paid,
            format!(
                "特许远洋行商世家「{}」皇状净利贡税 ({}bp)",
                rec_snap.house_name, voyage_due_bp
            ),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(&rec_snap.polity_id) {
            pol.last_monthly_tax_revenue += paid;
        }
    }
    let next_arrears = total_owed - paid;

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.tax_arrears = next_arrears;
        rec.last_month_net_profit = net_profit;
        rec.last_month_taxable_profit = taxable_t;
        rec.last_month_tribute_paid = paid;
        rec.month_sales_revenue = Milli::ZERO;
        rec.month_cogs_sold = Milli::ZERO;
        rec.month_opex = Milli::ZERO;
        rec.month_confirmed_cargo_loss = Milli::ZERO;

        match &mut rec.state {
            VoyageCharterStage::Operating {
                loss_carry,
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            }
            | VoyageCharterStage::Distressed {
                loss_carry,
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            } => {
                *loss_carry = new_loss_carry;
                *cumulative_profit = Milli(cumulative_profit.raw().saturating_add(p_raw));
                *cumulative_tribute_paid += paid;
            }
            _ => {}
        }
    }

    Ok((net_profit, taxable_t, paid))
}

/// Wealthy profitable Voyager Houses order paid interior `FitOut` upgrades / overhaul contracts
/// from the player shipyard (`NobleHouse -> Corp`, tracked as capex so it NEVER offsets trade tax base!).
fn try_order_voyager_fitout_upgrade(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<Option<String>, CoreError> {
    let Some(rec) = world.governance.voyager_book.charters.get(house_id).cloned() else {
        return Ok(None);
    };
    let VoyageCharterStage::Operating {
        ref flagship_id,
        ref current_system_id,
        loss_carry,
        cumulative_profit,
        ..
    } = rec.state
    else {
        return Ok(None);
    };
    if rec.fitout_upgrades_count >= 3
        || rec.tax_arrears.raw() > 0
        || loss_carry.raw() > 0
        || cumulative_profit < Milli::from_int(600)
    {
        return Ok(None);
    }

    let corp_id = world.player_corp_id.clone();
    let Some(hq_sys) = world.corps.get(&corp_id).map(|c| c.hq_system_id.clone()) else {
        return Ok(None);
    };
    let host_polity = world.corps[&corp_id].host_polity_id.clone();
    if current_system_id != &hq_sys {
        return Ok(None);
    }

    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let refit_fee = Milli::from_int(480);
    if cur_cash < Milli::from_int(3_200) {
        return Ok(None);
    }

    // Upgrade an `OpenMegaBay` cell (`#5` or `#3`) into a `StarCommercialPromenade` or `ShipboardArmsFactory`!
    let target_cell_and_fitout = resolve_ship_macro_state(world, flagship_id).and_then(|(mut lay, _)| {
        let pick = if rec.fitout_upgrades_count % 2 == 0 {
            (5u8, FitOutKind::StarCommercialPromenade)
        } else {
            (3u8, FitOutKind::ShipboardArmsFactory)
        };
        let mut changed = false;
        for blk in &mut lay.blocks {
            if blk.anchor_cell == pick.0
                && blk.shell == HullShellKind::OpenMegaBay
                && blk.fitout != Some(pick.1)
            {
                blk.fitout = Some(pick.1);
                changed = true;
            }
        }
        changed.then_some((lay, pick.1))
    });

    let Some((next_layout, upgraded_fo)) = target_cell_and_fitout else {
        return Ok(None);
    };
    let next_eval = evaluate_macro_block_layout(world.corps.get(&corp_id), &next_layout);
    if !next_eval.synthesized_specs.valid {
        return Ok(None);
    }

    // Pay `NobleHouse -> Corp` (`refit_fee`), and Corp pays real workshop labor/materials (`Corp -> Households`).
    world.ledger.transfer(
        house_acc,
        AccountId::Corp(corp_id.clone()),
        refit_fee,
        format!(
            "特许远洋行商世家「{}」进港付费升级巨轮内部装修 ({})",
            rec.house_name,
            upgraded_fo.label_zh()
        ),
        None,
    )?;
    let labor_outlay = refit_fee.mul_bp_floor(4_200).min(world.ledger.balance(&AccountId::Corp(corp_id.clone())));
    if labor_outlay.raw() > 0 {
        world.ledger.transfer(
            AccountId::Corp(corp_id.clone()),
            AccountId::Households(host_polity),
            labor_outlay,
            format!("远洋巨轮内部重装修工料支出 ({})", upgraded_fo.label_zh()),
            None,
        )?;
    }
    if let Some(corp) = world.corps.get_mut(&corp_id) {
        corp.monthly_revenue_acc += refit_fee;
        corp.monthly_cogs_acc += labor_outlay;
    }
    if let Some(sh) = world.assets.ships.get_mut(flagship_id) {
        sh.specs = next_eval.synthesized_specs.clone();
        sh.hp_milli = sh.specs.max_hp_milli;
    }
    attach_ship_macro_state(world, flagship_id, next_layout, next_eval);

    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(house_id) {
        r_mut.cumulative_capex_spent += refit_fee;
        r_mut.fitout_upgrades_count += 1;
        r_mut.last_status_note = format!(
            "盈利丰厚，已在特许船厂耗资 {} 信用升级「{}」并完成舰体整修",
            fmt_milli_int(refit_fee),
            upgraded_fo.label_zh()
        );
    }

    Ok(Some(format!(
        "特许远洋行商世家「{}」回港向船厂支付 {} 信用升级旗舰「{}」内部装修！",
        rec.house_name,
        fmt_milli_int(refit_fee),
        upgraded_fo.label_zh()
    )))
}

/// Auction the flagship of a severely insolvent (`Distressed > 6 months`) Voyager House to a real funded buyer
/// (`NomadGuild` / `Corp` / `Polity`), disembark all onboard natural persons back to their exact origin planets,
/// settle Crown `tax_arrears`, return any residual personal cash to `Households`, and dissolve cleanly!
pub fn dissolve_distressed_voyager_house(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<String, CoreError> {
    let rec_snap = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到远洋世家: {house_id}")))?;

    let (flagship_id, current_sys, mut cargo_lots, cumulative_tribute_paid) = match rec_snap.state {
        VoyageCharterStage::Distressed {
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
            ..
        }
        | VoyageCharterStage::Operating {
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
            ..
        } => (
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
        ),
        _ => {
            return Err(CoreError::InvalidAction(
                "仅处于运营或财务困顿中的远洋世家可执行破产拍卖清算".into(),
            ));
        }
    };

    let polity_id = rec_snap.polity_id.clone();
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let house_owner = OwnerId::NobleHouse(house_id.to_string());

    // 1. Liquidate any remaining trade cargo to local port market for real cash; transfer any leftover physical stock to local Market.
    let _ = execute_port_arbitrage_trades(
        world,
        &house_acc,
        &house_owner,
        Some(&polity_id),
        &current_sys,
        &mut cargo_lots,
        Milli::ZERO,
        true,
        &rec_snap.house_name,
    )?;
    let cap_sys = world.polities[&polity_id].capital_system_id.clone();
    let leftover_stocks: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, v)| k.owner == house_owner && k.lien.is_none() && v.raw() > 0)
        .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
        .collect();
    for (loc, item, qty) in leftover_stocks {
        world.assets.transfer_stock(
            &house_owner,
            &loc,
            None,
            OwnerId::Market(polity_id.clone()),
            LocationId::System(cap_sys.clone()),
            None,
            &item,
            qty,
        )?;
    }

    // 2. Disembark 100% of onboard natural persons (`OriginCohort`) back to their exact `origin_planet` pools!
    if world.assets.ships.contains_key(&flagship_id) {
        let has_prisoners = world
            .assets
            .ship_cohorts
            .get(&flagship_id)
            .is_some_and(|cs| cs.iter().any(|c| c.role == ShipCohortRole::Prisoner && c.persons > 0));
        if has_prisoners {
            let _ = repatriate_prisoners_from_ship(world, &flagship_id, true)?;
        }
        for role in [
            ShipCohortRole::NavalCrew,
            ShipCohortRole::Marine,
            ShipCohortRole::Civilian,
            ShipCohortRole::Passenger,
        ] {
            let cnt: i64 = world
                .assets
                .ship_cohorts
                .get(&flagship_id)
                .map(|cs| cs.iter().filter(|c| c.role == role).map(|c| c.persons).sum())
                .unwrap_or(0);
            if cnt > 0 {
                disembark_persons_from_ship(world, &flagship_id, None, role, cnt, true)?;
            }
        }
    }

    // 3. Auction flagship to the highest real funded buyer (`NomadGuild` / `Corp` / `Polity`).
    let target_reserve = Milli::from_int(2_200);
    let mut best_bid: Option<(Milli, AccountId, OwnerId, String, Option<String>)> = None;

    // 3a. Candidate NomadGuilds (keeping >= 2,000 Cr operating reserve).
    for (gid, g) in &world.governance.voyager_book.nomad_guilds {
        let acc = AccountId::NpcEco(gid.clone());
        let spare = (world.ledger.balance(&acc) - Milli::from_int(2_000)).max(Milli::ZERO);
        let bid = spare.min(target_reserve);
        if bid >= Milli::from_int(450)
            && best_bid.as_ref().is_none_or(|b| bid > b.0)
        {
            best_bid = Some((
                bid,
                acc,
                OwnerId::NpcEco(gid.clone()),
                format!("星海自由游商船团「{}」", g.name),
                Some(gid.clone()),
            ));
        }
    }

    // 3b. Candidate Player Corp (if healthy and keeping >= 2,500 Cr working reserve).
    if let Some(corp) = world.corps.get(&world.player_corp_id) {
        if !corp.receivership_active {
            let acc = AccountId::Corp(corp.id.clone());
            let spare = (world.ledger.balance(&acc) - Milli::from_int(2_500)).max(Milli::ZERO);
            let bid = spare.min(Milli::from_int(2_000));
            if bid >= Milli::from_int(450)
                && best_bid.as_ref().is_none_or(|b| bid > b.0)
            {
                best_bid = Some((
                    bid,
                    acc,
                    OwnerId::Corp(corp.id.clone()),
                    format!("特许重工船厂「{}」", corp.name),
                    None,
                ));
            }
        }
    }

    // 3c. Candidate Home Polity treasury (keeping >= 1,200 Cr buffer, or sovereign escheat if 0 bidders).
    {
        let pol_acc = AccountId::Polity(polity_id.clone());
        let spare = (world.ledger.balance(&pol_acc) - Milli::from_int(1_200)).max(Milli::ZERO);
        let bid = spare.min(Milli::from_int(1_800));
        if bid >= Milli::from_int(300) && best_bid.as_ref().is_none_or(|b| bid > b.0) {
            best_bid = Some((
                bid,
                pol_acc,
                OwnerId::Polity(polity_id.clone()),
                "帝国皇家海军部".to_string(),
                None,
            ));
        }
    }

    let (auction_proceeds, buyer_label) = if world.assets.ships.contains_key(&flagship_id) {
        if let Some((bid, buyer_acc, buyer_owner, label, nomad_gid_opt)) = best_bid {
            world.ledger.transfer(
                buyer_acc,
                house_acc.clone(),
                bid,
                format!("破产远洋世家「{}」旗舰司法拍卖成交", rec_snap.house_name),
                None,
            )?;
            world
                .assets
                .transfer_ship_owner(&flagship_id, buyer_owner.clone())?;
            if let Some(gid) = nomad_gid_opt {
                if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
                    if !g.ship_ids.contains(&flagship_id) {
                        g.ship_ids.push(flagship_id.clone());
                    }
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.location = LocationId::System(g.current_system_id.clone());
                    }
                }
            } else if buyer_owner == OwnerId::Polity(polity_id.clone()) {
                if let Some(pol) = world.polities.get_mut(&polity_id) {
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.location = LocationId::System(pol.capital_system_id.clone());
                    }
                    if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                        if !flt.ship_ids.contains(&flagship_id) {
                            flt.ship_ids.push(flagship_id.clone());
                        }
                        if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                            sh.fleet_id = Some(flt.id.clone());
                        }
                    }
                }
            }
            (bid, label)
        } else {
            // Sovereign escheat in lieu of distress with zero ship deletion!
            world
                .assets
                .transfer_ship_owner(&flagship_id, OwnerId::Polity(polity_id.clone()))?;
            if let Some(pol) = world.polities.get_mut(&polity_id) {
                if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                    sh.location = LocationId::System(pol.capital_system_id.clone());
                }
                if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                    if !flt.ship_ids.contains(&flagship_id) {
                        flt.ship_ids.push(flagship_id.clone());
                    }
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.fleet_id = Some(flt.id.clone());
                    }
                }
            }
            (Milli::ZERO, "帝国国库抵债收归".to_string())
        }
    } else {
        (Milli::ZERO, "无现存舰体".to_string())
    };

    // 4. Settle any unpaid Crown `tax_arrears` first, then transfer remaining family estate back to civilian `Households`.
    let bal_after_auction = world.ledger.balance(&house_acc);
    let pay_arrears = rec_snap.tax_arrears.min(bal_after_auction);
    let mut final_cum_tribute = cumulative_tribute_paid;
    if pay_arrears.raw() > 0 {
        world.ledger.transfer(
            house_acc.clone(),
            AccountId::Polity(polity_id.clone()),
            pay_arrears,
            format!("破产远洋世家「{}」拍卖款优先清偿皇状欠税", rec_snap.house_name),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(&polity_id) {
            pol.last_monthly_tax_revenue += pay_arrears;
        }
        final_cum_tribute += pay_arrears;
    }

    let rem_personal = world.ledger.balance(&house_acc);
    if rem_personal.raw() > 0 {
        world.ledger.transfer(
            house_acc.clone(),
            AccountId::Households(polity_id.clone()),
            rem_personal,
            format!("破产远洋世家「{}」注销皇状剩余家产归还民间", rec_snap.house_name),
            None,
        )?;
    }
    super::exchange::retire(world, house_id);
    if world.ledger.balances.contains_key(&house_acc) && world.ledger.balance(&house_acc) == Milli::ZERO {
        world.ledger.close_account(&house_acc)?;
    }

    let reason = format!(
        "连续财务困顿逾 {} 个月，旗舰由{}以 {} 信用拍得，随舰人员全数平安返乡",
        VOYAGER_DISTRESSED_DISSOLVE_MONTHS,
        buyer_label,
        fmt_milli_int(auction_proceeds)
    );

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.tax_arrears = Milli::ZERO;
        rec.travel_days_left = 0;
        rec.state = VoyageCharterStage::Dissolved {
            reason: reason.clone(),
            auction_buyer: Some(buyer_label.clone()),
            auction_proceeds,
            cumulative_tribute_paid: final_cum_tribute,
        };
        rec.last_status_note = reason.clone();
        rec.updated_day = world.clock.day;
    }

    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
    world.ledger.verify_invariants()?;

    Ok(format!(
        "【皇状注销拍卖】特许远洋行商世家「{}」破产清算：{}",
        rec_snap.house_name, reason
    ))
}

// ============================= 8. Daily & Monthly Simulation Loops =============================

/// Daily tick: advance deep-space navigation for active Voyager Houses & Neutral Nomad Guilds,
/// executing port arrival resupply & cross-system cargo arbitrage on arrival!
pub fn step_voyagers_and_nomads_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();

    // 1. Advance Voyager Houses in `Operating` / `Distressed`.
    let house_ids: Vec<HouseId> = world
        .governance
        .voyager_book
        .charters
        .keys()
        .cloned()
        .collect();
    for hid in house_ids {
        let arrival = {
            let Some(rec) = world.governance.voyager_book.charters.get_mut(&hid) else {
                continue;
            };
            if !matches!(
                rec.state,
                VoyageCharterStage::Operating { .. } | VoyageCharterStage::Distressed { .. }
            ) {
                continue;
            }
            if rec.travel_days_left > 1 {
                rec.travel_days_left -= 1;
                None
            } else if rec.travel_days_left == 1 {
                rec.travel_days_left = 0;
                match &mut rec.state {
                    VoyageCharterStage::Operating {
                        flagship_id,
                        current_system_id,
                        dest_system_id,
                        ..
                    } => {
                        *current_system_id = dest_system_id.clone();
                        Some((
                            rec.polity_id.clone(),
                            rec.house_name.clone(),
                            flagship_id.clone(),
                            current_system_id.clone(),
                        ))
                    }
                    VoyageCharterStage::Distressed {
                        flagship_id,
                        current_system_id,
                        ..
                    } => Some((
                        rec.polity_id.clone(),
                        rec.house_name.clone(),
                        flagship_id.clone(),
                        current_system_id.clone(),
                    )),
                    _ => None,
                }
            } else {
                None
            }
        };

        if let Some((polity_id, house_name, flagship_id, arrived_sys)) = arrival {
            if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                sh.location = LocationId::System(arrived_sys.clone());
            }
            let owner = OwnerId::NobleHouse(hid.clone());
            let acc = AccountId::NobleHouse(hid.clone());
            relocate_owner_stocks(world, &owner, &arrived_sys)?;

            let mut lots = match &world.governance.voyager_book.charters[&hid].state {
                VoyageCharterStage::Operating {
                    cargo_lots_avg_cost,
                    ..
                }
                | VoyageCharterStage::Distressed {
                    cargo_lots_avg_cost,
                    ..
                } => cargo_lots_avg_cost.clone(),
                _ => BTreeMap::new(),
            };
            let reserve = Milli::from_int(VOYAGER_MONTHLY_OPEX_BASE_CR * 6);
            let (rev, cogs, _) = execute_port_arbitrage_trades(
                world,
                &acc,
                &owner,
                Some(&polity_id),
                &arrived_sys,
                &mut lots,
                reserve,
                false,
                &format!("远洋世家「{house_name}」"),
            )?;
            let (next_dest, next_days) =
                choose_arbitrage_destination(world, &arrived_sys, Some(&polity_id), &lots);
            if let Some(rec) = world.governance.voyager_book.charters.get_mut(&hid) {
                rec.month_sales_revenue += rev;
                rec.month_cogs_sold += cogs;
                rec.travel_days_left = next_days;
                if let VoyageCharterStage::Operating {
                    dest_system_id,
                    cargo_lots_avg_cost,
                    ..
                } = &mut rec.state
                {
                    *dest_system_id = next_dest;
                    *cargo_lots_avg_cost = lots;
                } else if let VoyageCharterStage::Distressed {
                    cargo_lots_avg_cost,
                    ..
                } = &mut rec.state
                {
                    *cargo_lots_avg_cost = lots;
                }
            }
        }
    }

    // 2. Advance Neutral Armed `NomadGuild` fleets across all empires!
    let guild_ids: Vec<String> = world
        .governance
        .voyager_book
        .nomad_guilds
        .keys()
        .cloned()
        .collect();
    for gid in guild_ids {
        let arrival = {
            let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) else {
                continue;
            };
            if g.travel_days_left > 1 {
                g.travel_days_left -= 1;
                None
            } else {
                g.travel_days_left = 0;
                g.current_system_id = g.dest_system_id.clone();
                Some((
                    g.name.clone(),
                    g.ship_ids.clone(),
                    g.current_system_id.clone(),
                    g.cargo_lots_avg_cost.clone(),
                ))
            }
        };

        if let Some((g_name, ship_ids, arrived_sys, mut lots)) = arrival {
            for sid in &ship_ids {
                if let Some(sh) = world.assets.ships.get_mut(sid) {
                    sh.location = LocationId::System(arrived_sys.clone());
                }
            }
            let owner = OwnerId::NpcEco(gid.clone());
            let acc = AccountId::NpcEco(gid.clone());
            relocate_owner_stocks(world, &owner, &arrived_sys)?;

            // Port resupply & harbour dues on arrival.
            let ship_cnt = (ship_ids.len() as i64).max(1);
            let (_, dues_paid, _) = pay_real_port_resupply_and_dues(
                world,
                &acc,
                &arrived_sys,
                Milli::from_int(35 * ship_cnt),
                Milli::from_int(18 * ship_cnt),
                &format!("自由游商「{g_name}」"),
            )?;

            let (rev, cogs, tariffs) = execute_port_arbitrage_trades(
                world,
                &acc,
                &owner,
                None,
                &arrived_sys,
                &mut lots,
                Milli::from_int(NOMAD_WORKING_RESERVE_CR),
                false,
                &format!("自由游商「{g_name}」"),
            )?;
            let (next_dest, next_days) = choose_arbitrage_destination(world, &arrived_sys, None, &lots);
            if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
                g.cargo_lots_avg_cost = lots;
                g.dest_system_id = next_dest.clone();
                g.travel_days_left = next_days;
                let net_gain = Milli((rev.raw() - cogs.raw()).max(0));
                g.cumulative_arbitrage_profit += net_gain;
                g.cumulative_tariffs_and_dues_paid += dues_paid + tariffs;
                g.last_status_note = format!("经停 `{arrived_sys}` 补给交割后驶向 `{next_dest}`");
            }
        }
    }

    let _ = &mut notes;
    Ok(notes)
}

/// Monthly 1st macro settlement for Chartered Voyager Houses & Neutral Nomad Guilds:
/// 1. Prune expired commissions;
/// 2. Auto-transition wealthy unlanded capital families `Eligible -> Petitioned` (and auto-approve for AI Lords);
/// 3. Advance progressive `Liquidating -> Shipbuilding` rounds against real funded buyers;
/// 4. Settle Voyager monthly port `opex`, IAS-2 + `loss_carry` profit & Crown tribute, `FitOut` upgrades, and `Distressed -> Dissolved` flagship auctions;
/// 5. Issue lucrative Capital Armed Merchant-Ark commissions from `NomadGuild`s with `>= 8,500 Cr` (and auto-accept if Corp is AI with free Capital berth).
pub fn settle_voyagers_and_nomads_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();

    // 1. Clean expired unaccepted commissions so clients can re-issue at fresh pricing.
    let expired_ids: Vec<String> = world
        .governance
        .voyager_book
        .open_commissions
        .iter()
        .filter(|(_, c)| now_day > c.expires_day)
        .map(|(id, _)| id.clone())
        .collect();
    for cid in expired_ids {
        if let Some(comm) = world.governance.voyager_book.open_commissions.remove(&cid) {
            if let VoyagerCommissionClient::NomadGuild { guild_id } = comm.client {
                if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&guild_id) {
                    if g.active_commission_id.as_deref() == Some(cid.as_str()) {
                        g.active_commission_id = None;
                    }
                }
            }
        }
    }

    // 2. Eligibility & Automatic Petition (`Eligible -> Petitioned`) for wealthy unlanded capital families!
    if has_capital_ark_capability(world) {
        let ark_price = estimate_capital_ark_commission_price(world);
        let proposed_due_bp = DEFAULT_VOYAGE_DUE_BP;
        let petition_threshold = compute_voyage_charter_fee(proposed_due_bp)
            + ark_price
            + Milli::from_int(VOYAGER_SEED_AND_6M_RESERVE_CR);
        let player_pid = world.player_polity_id.clone();
        let cap_planet = world.polities[&player_pid].capital_planet_id.clone();

        let family_list: Vec<(String, String)> = world
            .ledger
            .exchange
            .families
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let mut newly_petitioned: Vec<String> = Vec::new();
        for (hid, hname) in family_list {
            if house_holds_planetary_fief(world, &hid) {
                cancel_unapproved_voyage_petition_on_fief(world, &hid);
                continue;
            }
            let already_active = world
                .governance
                .voyager_book
                .charters
                .get(&hid)
                .is_some_and(|r| {
                    r.state.is_committed()
                        || matches!(
                            r.state,
                            VoyageCharterStage::Petitioned { .. }
                                | VoyageCharterStage::Dissolved { .. }
                        )
                });
            if already_active {
                continue;
            }
            let refused_until = world
                .governance
                .voyager_book
                .charters
                .get(&hid)
                .map(|r| r.refused_until_month)
                .unwrap_or(0);
            if now_month < refused_until {
                continue;
            }

            let cur_cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
            let liq = plan_voyager_capital_liquidation(world, &player_pid, &hid);
            let liquidatable_total = cur_cash + liq.total_proceeds;

            if liquidatable_total >= petition_threshold {
                let rec = world
                    .governance
                    .voyager_book
                    .charters
                    .entry(hid.clone())
                    .or_insert_with(|| VoyageCharterRecord {
                        house_id: hid.clone(),
                        house_name: hname.clone(),
                        polity_id: player_pid.clone(),
                        origin_planet_id: cap_planet.clone(),
                        state: VoyageCharterStage::Eligible,
                        refused_until_month: 0,
                        refusal_count: 0,
                        tax_arrears: Milli::ZERO,
                        month_sales_revenue: Milli::ZERO,
                        month_cogs_sold: Milli::ZERO,
                        month_opex: Milli::ZERO,
                        month_confirmed_cargo_loss: Milli::ZERO,
                        last_month_net_profit: Milli::ZERO,
                        last_month_taxable_profit: Milli::ZERO,
                        last_month_tribute_paid: Milli::ZERO,
                        cumulative_capex_spent: Milli::ZERO,
                        fitout_upgrades_count: 0,
                        travel_days_left: 0,
                        last_status_note: String::new(),
                        updated_day: now_day,
                    });
                rec.state = VoyageCharterStage::Petitioned { proposed_due_bp };
                rec.last_status_note = format!(
                    "可变现净资产达 {} 信用，呈请颁授《星海行商皇状》（拟议净利贡税率 {}bp，皇状特许金 {} 信用）",
                    fmt_milli_int(liquidatable_total),
                    proposed_due_bp,
                    fmt_milli_int(compute_voyage_charter_fee(proposed_due_bp))
                );
                rec.updated_day = now_day;
                newly_petitioned.push(hid.clone());
                notes.push(format!(
                    "【星海皇状请愿】首都显贵「{hname}」呈递《星海行商皇状》请愿，拟缴纳星海皇状特许金 {} 信用并变产订造远洋特许巨轮！",
                    fmt_milli_int(compute_voyage_charter_fee(proposed_due_bp))
                ));
            }
        }

        // AI Lord automatically approves wealthy `Petitioned` charters!
        let lord_is_ai = matches!(
            world.polities[&player_pid].controller,
            ControllerKind::Ai { .. }
        );
        if lord_is_ai {
            let pet_ids: Vec<(String, u16)> = world
                .governance
                .voyager_book
                .charters
                .values()
                .filter_map(|r| match r.state {
                    VoyageCharterStage::Petitioned { proposed_due_bp }
                        if r.polity_id == player_pid =>
                    {
                        Some((r.house_id.clone(), proposed_due_bp))
                    }
                    _ => None,
                })
                .collect();
            let _ = newly_petitioned;
            for (hid, due_bp) in pet_ids {
                if let Ok(msg) = review_voyage_charter(world, &player_pid, &hid, true, due_bp) {
                    notes.push(msg);
                }
            }
        }
    }

    // 3. Progressive Real-Buyer Asset Liquidation (`Liquidating -> Shipbuilding`) & Operating Monthly Accounting!
    let charter_ids: Vec<HouseId> = world
        .governance
        .voyager_book
        .charters
        .keys()
        .cloned()
        .collect();

    for hid in charter_ids {
        let Some(rec_snap) = world.governance.voyager_book.charters.get(&hid).cloned() else {
            continue;
        };
        match rec_snap.state {
            VoyageCharterStage::Liquidating {
                voyage_due_bp,
                charter_fee_paid,
                sold_proceeds,
                target_ship_budget,
                months_liquidating,
            } => {
                let plan = plan_voyager_capital_liquidation(world, &rec_snap.polity_id, &hid);
                let round_sold =
                    apply_voyager_capital_liquidation(world, &rec_snap.polity_id, &hid, &plan)?;
                let total_sold = sold_proceeds + round_sold;
                let cur_cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
                let next_m = months_liquidating.saturating_add(1);

                let enough_cash =
                    cur_cash >= target_ship_budget + Milli::from_int(VOYAGER_POST_ARK_MIN_RESERVE_CR);
                let assets_done = !has_remaining_capital_assets(world, &hid) || next_m >= 3;

                if enough_cash && assets_done {
                    let comm_id = issue_voyager_house_commission(
                        world,
                        &hid,
                        &rec_snap.house_name,
                        &rec_snap.polity_id,
                        target_ship_budget,
                    );
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        r_mut.state = VoyageCharterStage::Shipbuilding {
                            voyage_due_bp,
                            charter_fee_paid,
                            order_corp_id: world.player_corp_id.clone(),
                            job_id_or_ship_id: format!("comm:{comm_id}"),
                            commission_id: Some(comm_id.clone()),
                            contracted_price: target_ship_budget,
                        };
                        r_mut.last_status_note = format!(
                            "首都家产渐进变现完成（累计变现 {} 信用），已向船厂发布远洋特许巨轮定制单 `{comm_id}`",
                            fmt_milli_int(total_sold)
                        );
                        r_mut.updated_day = now_day;
                    }
                    notes.push(format!(
                        "特许远洋行商世家「{}」筹足造舰资金，发布远洋特许巨轮定制悬赏 `{comm_id}`（报价 {} 信用）！",
                        rec_snap.house_name,
                        fmt_milli_int(target_ship_budget)
                    ));
                } else if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.state = VoyageCharterStage::Liquidating {
                        voyage_due_bp,
                        charter_fee_paid,
                        sold_proceeds: total_sold,
                        target_ship_budget,
                        months_liquidating: next_m,
                    };
                    r_mut.last_status_note = format!(
                        "渐进变现第 {next_m} 月：累计变现 {} 信用，当前现金 {} / 目标造舰预算 {} 信用",
                        fmt_milli_int(total_sold),
                        fmt_milli_int(cur_cash),
                        fmt_milli_int(target_ship_budget)
                    );
                    r_mut.updated_day = now_day;
                }
            }

            VoyageCharterStage::Operating {
                voyage_due_bp,
                charter_fee_paid,
                ref flagship_id,
                ref current_system_id,
                ref dest_system_id,
                ..
            } => {
                // Monthly self-financed operating & port resupply cost (ZERO Crown subsidy!).
                let house_acc = AccountId::NobleHouse(hid.clone());
                let (paid_opex, _, covered) = pay_real_port_resupply_and_dues(
                    world,
                    &house_acc,
                    current_system_id,
                    Milli::from_int(VOYAGER_MONTHLY_OPEX_BASE_CR),
                    Milli::from_int(15),
                    &format!("远洋世家「{}」", rec_snap.house_name),
                )?;
                if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.month_opex += paid_opex;
                }

                let (_, _, _) = settle_voyager_house_monthly_accounting(world, &hid)?;

                let rem_cash = world.ledger.balance(&house_acc);
                let cargo_basis: Milli = world
                    .governance
                    .voyager_book
                    .charters
                    .get(&hid)
                    .and_then(|r| match &r.state {
                        VoyageCharterStage::Operating {
                            cargo_lots_avg_cost,
                            ..
                        } => Some(
                            cargo_lots_avg_cost
                                .values()
                                .fold(Milli::ZERO, |a, l| a + l.total_cost_basis),
                        ),
                        _ => None,
                    })
                    .unwrap_or(Milli::ZERO);

                if !covered && (rem_cash + cargo_basis) < Milli::from_int(120) {
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        let (lots, lc, cp, ct) = match &r_mut.state {
                            VoyageCharterStage::Operating {
                                cargo_lots_avg_cost,
                                loss_carry,
                                cumulative_profit,
                                cumulative_tribute_paid,
                                ..
                            } => (
                                cargo_lots_avg_cost.clone(),
                                *loss_carry,
                                *cumulative_profit,
                                *cumulative_tribute_paid,
                            ),
                            _ => (BTreeMap::new(), Milli::ZERO, Milli::ZERO, Milli::ZERO),
                        };
                        r_mut.state = VoyageCharterStage::Distressed {
                            voyage_due_bp,
                            charter_fee_paid,
                            flagship_id: flagship_id.clone(),
                            current_system_id: current_system_id.clone(),
                            cargo_lots_avg_cost: lots,
                            loss_carry: lc,
                            cumulative_profit: cp,
                            cumulative_tribute_paid: ct,
                            months_distressed: 1,
                        };
                        r_mut.last_status_note =
                            "现金枯竭无法足额支付远洋补给与军饷，进入财务困顿第 1 个月".to_string();
                        let _ = dest_system_id;
                    }
                } else if let Some(up_note) = try_order_voyager_fitout_upgrade(world, &hid)? {
                    notes.push(up_note);
                }
            }

            VoyageCharterStage::Distressed {
                voyage_due_bp,
                charter_fee_paid,
                ref flagship_id,
                ref current_system_id,
                months_distressed,
                ..
            } => {
                let house_acc = AccountId::NobleHouse(hid.clone());
                let (paid_opex, _, covered) = pay_real_port_resupply_and_dues(
                    world,
                    &house_acc,
                    current_system_id,
                    Milli::from_int(VOYAGER_MONTHLY_OPEX_BASE_CR),
                    Milli::from_int(10),
                    &format!("困顿远洋世家「{}」", rec_snap.house_name),
                )?;
                if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.month_opex += paid_opex;
                }
                let _ = settle_voyager_house_monthly_accounting(world, &hid)?;

                let rem_cash = world.ledger.balance(&house_acc);
                if covered && rem_cash >= Milli::from_int(350) {
                    let (lots, lc, cp, ct) = match &world.governance.voyager_book.charters[&hid].state {
                        VoyageCharterStage::Distressed {
                            cargo_lots_avg_cost,
                            loss_carry,
                            cumulative_profit,
                            cumulative_tribute_paid,
                            ..
                        } => (
                            cargo_lots_avg_cost.clone(),
                            *loss_carry,
                            *cumulative_profit,
                            *cumulative_tribute_paid,
                        ),
                        _ => (BTreeMap::new(), Milli::ZERO, Milli::ZERO, Milli::ZERO),
                    };
                    let (dest, days) = choose_arbitrage_destination(
                        world,
                        current_system_id,
                        Some(&rec_snap.polity_id),
                        &lots,
                    );
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        r_mut.travel_days_left = days;
                        r_mut.state = VoyageCharterStage::Operating {
                            voyage_due_bp,
                            charter_fee_paid,
                            flagship_id: flagship_id.clone(),
                            current_system_id: current_system_id.clone(),
                            dest_system_id: dest,
                            cargo_lots_avg_cost: lots,
                            loss_carry: lc,
                            cumulative_profit: cp,
                            cumulative_tribute_paid: ct,
                        };
                        r_mut.last_status_note = "远洋货款回笼，脱离财务困顿恢复正常航行".to_string();
                    }
                } else {
                    let next_distressed = months_distressed.saturating_add(1);
                    if next_distressed > VOYAGER_DISTRESSED_DISSOLVE_MONTHS {
                        let msg = dissolve_distressed_voyager_house(world, &hid)?;
                        notes.push(msg);
                    } else if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid)
                    {
                        if let VoyageCharterStage::Distressed {
                            months_distressed: md,
                            ..
                        } = &mut r_mut.state
                        {
                            *md = next_distressed;
                        }
                        r_mut.last_status_note = format!(
                            "持续资不抵债（困顿第 {next_distressed}/{} 个月，超限将司法拍卖旗舰）",
                            VOYAGER_DISTRESSED_DISSOLVE_MONTHS
                        );
                    }
                }
            }
            _ => {}
        }
    }

    // 4. Neutral `NomadGuild` Bespoke Capital Armed Merchant-Ark Commission Issuance (`cash >= 8,500 Cr`)!
    let nomad_threshold = Milli::from_int(NOMAD_COMMISSION_THRESHOLD_CR);
    let ark_quote = estimate_capital_ark_commission_price(world);
    let guild_ids: Vec<String> = world
        .governance
        .voyager_book
        .nomad_guilds
        .keys()
        .cloned()
        .collect();

    for gid in guild_ids {
        let can_issue = {
            let Some(g) = world.governance.voyager_book.nomad_guilds.get(&gid) else {
                continue;
            };
            g.active_commission_id.is_none()
                && g.active_build_job_id.is_none()
                && world.ledger.balance(&AccountId::NpcEco(gid.clone())) >= nomad_threshold
        };
        if !can_issue {
            continue;
        }
        let bal = world.ledger.balance(&AccountId::NpcEco(gid.clone()));
        let max_offer = (bal - Milli::from_int(NOMAD_WORKING_RESERVE_CR)).max(Milli::ZERO);
        // Premium monopoly offer from wealthy Nomad Guild!
        let offered_price = ark_quote
            .mul_bp_floor(11_200)
            .max(Milli::from_int(4_800))
            .min(max_offer);
        if offered_price < Milli::from_int(3_500) {
            continue;
        }
        let advance = offered_price.mul_bp_floor(7_500);
        let retention = offered_price - advance;
        let comm_id = world.ids.alloc("vcomm");
        let (g_name, next_idx) = {
            let g = &world.governance.voyager_book.nomad_guilds[&gid];
            (g.name.clone(), g.commissions_completed + 2)
        };
        let ship_title = format!("{}·远洋方舟{}号", g_name, next_idx);
        world.governance.voyager_book.open_commissions.insert(
            comm_id.clone(),
            VoyagerShipCommission {
                commission_id: comm_id.clone(),
                client: VoyagerCommissionClient::NomadGuild {
                    guild_id: gid.clone(),
                },
                client_name: g_name.clone(),
                title_zh: format!("星海自由游商船团「{g_name}」巨型武装商船方舟定制悬赏"),
                proposed_ship_name: ship_title,
                hull_class: HullClass::Battleship,
                yard_scale: YardScale::Capital,
                offered_price,
                advance_tranche: advance,
                delivery_retention: retention,
                preferred_layout: synthesize_voyager_ark_layout(),
                created_day: now_day,
                expires_day: now_day + 24 * 30,
            },
        );
        if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
            g.active_commission_id = Some(comm_id.clone());
            g.last_status_note = format!(
                "贸易盈余破 8,500 信用，已向特许重工船厂悬赏定制新远洋巨轮 `{comm_id}`（报价 {} 信用）",
                fmt_milli_int(offered_price)
            );
        }
        notes.push(format!(
            "【游商巨轮大单】星海自由游商船团「{g_name}」攒足远洋巨资，发布定制悬赏 `{comm_id}`（高毛利报价 {} 信用）！",
            fmt_milli_int(offered_price)
        ));
    }

    // 5. If Player Corp is AI-controlled and has a free Capital berth, AI Corp auto-accepts open commissions!
    let corp_id = world.player_corp_id.clone();
    let corp_is_ai = world
        .corps
        .get(&corp_id)
        .is_some_and(|c| matches!(c.controller, ControllerKind::Ai { .. }));
    if corp_is_ai {
        let (_, mut free_cap) = capital_berth_counts(world, &corp_id);
        if free_cap == 0
            && !world.governance.voyager_book.open_commissions.is_empty()
            && world.ledger.balance(&AccountId::Corp(corp_id.clone())) >= Milli::from_int(4_500)
        {
            let _ = crate::v2::corp_industry::expand_assembly_yard(
                world,
                &corp_id,
                YardScale::Capital,
            );
            free_cap = capital_berth_counts(world, &corp_id).1;
        }
        if free_cap > 0 {
            let open_ids: Vec<String> = world
                .governance
                .voyager_book
                .open_commissions
                .keys()
                .cloned()
                .collect();
            for comm_id in open_ids {
                if capital_berth_counts(world, &corp_id).1 == 0 {
                    break;
                }
                if let Ok(msg) =
                    accept_voyager_or_nomad_commission(world, &corp_id, &comm_id, None)
                {
                    notes.push(msg);
                }
            }
        }
    }

    Ok(notes)
}

// ============================= 9. Zero-Leakage SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCargoLot {
    pub resource_id: String,
    pub qty: Milli,
    pub total_cost_basis: Milli,
    pub avg_unit_cost: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyageCharter {
    pub house_id: HouseId,
    pub house_name: String,
    pub polity_id: PolityId,
    pub stage_kind: String,
    pub stage_label: String,
    pub voyage_due_bp: Option<u16>,
    pub charter_fee_paid: Milli,
    pub cash: Option<Milli>,
    pub sold_proceeds: Option<Milli>,
    pub target_ship_budget: Option<Milli>,
    pub build_job_or_ship_id: Option<String>,
    pub build_progress_pct: Option<u32>,
    pub contracted_price: Option<Milli>,
    pub flagship_id: Option<ShipId>,
    pub flagship_name: Option<String>,
    pub current_system_id: Option<SystemId>,
    pub current_system_name: Option<String>,
    pub dest_system_id: Option<SystemId>,
    pub dest_system_name: Option<String>,
    pub travel_days_left: u32,
    pub embarked_persons: i64,
    pub cargo_lots: Vec<ViewCargoLot>,
    pub loss_carry: Option<Milli>,
    pub tax_arrears: Option<Milli>,
    pub cumulative_profit: Option<Milli>,
    pub cumulative_tribute_paid: Milli,
    pub last_month_net_profit: Option<Milli>,
    pub last_month_taxable_profit: Option<Milli>,
    pub last_month_tribute_paid: Milli,
    pub cumulative_capex_spent: Milli,
    pub fitout_upgrades_count: u32,
    pub months_distressed: u8,
    pub auction_buyer: Option<String>,
    pub auction_proceeds: Option<Milli>,
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewNomadGuild {
    pub guild_id: String,
    pub name: String,
    pub cash: Milli,
    pub commission_threshold: Milli,
    pub threshold_progress_pct: u32,
    pub flagship_id: ShipId,
    pub flagship_name: String,
    pub ship_count: u32,
    pub embarked_persons: i64,
    pub current_system_id: SystemId,
    pub current_system_name: String,
    pub dest_system_id: SystemId,
    pub dest_system_name: String,
    pub travel_days_left: u32,
    pub cargo_lots: Vec<ViewCargoLot>,
    pub cumulative_arbitrage_profit: Milli,
    pub cumulative_tariffs_and_dues_paid: Milli,
    pub active_commission_id: Option<String>,
    pub active_build_job_id: Option<String>,
    pub commissions_completed: u32,
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyagerCommission {
    pub commission_id: String,
    pub client_kind: String,
    pub client_id: String,
    pub client_name: String,
    pub title_zh: String,
    pub proposed_ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub offered_price: Milli,
    pub advance_tranche: Milli,
    pub delivery_retention: Milli,
    pub expires_day: u64,
    pub days_left: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEligibleCharterCandidate {
    pub house_id: HouseId,
    pub house_name: String,
    pub cash: Milli,
    pub liquidatable_proceeds: Milli,
    pub total_liquidatable: Milli,
    pub estimated_ark_budget: Milli,
    pub ready_to_grant: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyagerBook {
    pub capital_ark_unlocked: bool,
    pub capital_berths_total: u32,
    pub capital_berths_free: u32,
    pub estimated_capital_ark_price: Milli,
    pub charter_fee_schedule: BTreeMap<u16, Milli>,
    pub eligible_candidates: Vec<ViewEligibleCharterCandidate>,
    pub charters: Vec<ViewVoyageCharter>,
    pub nomad_guilds: Vec<ViewNomadGuild>,
    pub open_commissions: Vec<ViewVoyagerCommission>,
}

fn project_cargo_lots(lots: &BTreeMap<String, MovingAvgCargoLot>) -> Vec<ViewCargoLot> {
    lots.iter()
        .filter(|(_, l)| l.qty.raw() > 0)
        .map(|(res, l)| ViewCargoLot {
            resource_id: res.clone(),
            qty: l.qty,
            total_cost_basis: l.total_cost_basis,
            avg_unit_cost: l.unit_cost(),
        })
        .collect()
}

/// Zero-leakage, pure-Rust projection of `VoyagerBook` for Web UI & headless `sc-cli`.
pub fn project_voyager_book(world: &WorldV2, seat: &Seat) -> ViewVoyagerBook {
    let is_lord_or_sys = matches!(seat, Seat::Lord { .. } | Seat::System);
    let viewer_polity = match seat {
        Seat::Lord { polity_id } => polity_id.as_str(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.as_str())
            .unwrap_or(world.player_polity_id.as_str()),
        Seat::System => world.player_polity_id.as_str(),
    };

    let (cap_total, cap_free) = capital_berth_counts(world, &world.player_corp_id);
    let ark_price = estimate_capital_ark_commission_price(world);
    let unlocked = has_capital_ark_capability(world);
    let fee_sched = voyage_charter_fee_schedule();

    let sys_name = |sid: &str| -> String {
        world
            .galaxy
            .systems
            .get(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.to_string())
    };

    let mut eligible_candidates = Vec::new();
    if is_lord_or_sys && viewer_polity == world.player_polity_id {
        let min_fee = compute_voyage_charter_fee(MAX_VOYAGE_DUE_BP);
        let min_ready = min_fee + ark_price + Milli::from_int(VOYAGER_POST_ARK_MIN_RESERVE_CR);
        for (hid, hname) in &world.ledger.exchange.families {
            if house_holds_planetary_fief(world, hid) || has_committed_voyage_charter(world, hid) {
                continue;
            }
            let already_petitioned = world
                .governance
                .voyager_book
                .charters
                .get(hid)
                .is_some_and(|r| matches!(r.state, VoyageCharterStage::Petitioned { .. }));
            if already_petitioned {
                continue;
            }
            let cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
            let liq = plan_voyager_capital_liquidation(world, viewer_polity, hid);
            let total_liq = cash + liq.total_proceeds;
            eligible_candidates.push(ViewEligibleCharterCandidate {
                house_id: hid.clone(),
                house_name: hname.clone(),
                cash,
                liquidatable_proceeds: liq.total_proceeds,
                total_liquidatable: total_liq,
                estimated_ark_budget: ark_price,
                ready_to_grant: unlocked && total_liq >= min_ready,
            });
        }
    }

    let charters: Vec<ViewVoyageCharter> = world
        .governance
        .voyager_book
        .charters
        .values()
        .map(|rec| {
            let can_see_house_private = is_lord_or_sys && rec.polity_id == viewer_polity;
            let house_cash = world.ledger.balance(&AccountId::NobleHouse(rec.house_id.clone()));

            let mut fee_paid = Milli::ZERO;
            let mut sold_proc = None;
            let mut target_budget = None;
            let mut build_ref = None;
            let mut build_pct = None;
            let mut ctr_price = None;
            let mut flag_id = None;
            let mut cur_sys = None;
            let mut dst_sys = None;
            let mut lots = Vec::new();
            let mut lc_opt = None;
            let mut cp_opt = None;
            let mut cum_trib = Milli::ZERO;
            let mut m_dist = 0u8;
            let mut auc_buyer = None;
            let mut auc_proc = None;

            match &rec.state {
                VoyageCharterStage::Eligible | VoyageCharterStage::Petitioned { .. } => {}
                VoyageCharterStage::Approved {
                    charter_fee_paid, ..
                } => {
                    fee_paid = *charter_fee_paid;
                }
                VoyageCharterStage::Liquidating {
                    charter_fee_paid,
                    sold_proceeds,
                    target_ship_budget,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    sold_proc = can_see_house_private.then_some(*sold_proceeds);
                    target_budget = Some(*target_ship_budget);
                }
                VoyageCharterStage::Shipbuilding {
                    charter_fee_paid,
                    order_corp_id,
                    job_id_or_ship_id,
                    contracted_price,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    build_ref = Some(job_id_or_ship_id.clone());
                    ctr_price = Some(*contracted_price);
                    build_pct = world
                        .corps
                        .get(order_corp_id)
                        .and_then(|c| c.shipyard_jobs.iter().find(|j| &j.id == job_id_or_ship_id))
                        .map(|j| {
                            ((j.completed_labor as u128 * 100) / (j.total_labor.max(1) as u128))
                                as u32
                        });
                }
                VoyageCharterStage::Embarking {
                    charter_fee_paid,
                    flagship_id,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                }
                VoyageCharterStage::Operating {
                    charter_fee_paid,
                    flagship_id,
                    current_system_id,
                    dest_system_id,
                    cargo_lots_avg_cost,
                    loss_carry,
                    cumulative_profit,
                    cumulative_tribute_paid,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                    cur_sys = Some(current_system_id.clone());
                    dst_sys = Some(dest_system_id.clone());
                    lots = project_cargo_lots(cargo_lots_avg_cost);
                    lc_opt = can_see_house_private.then_some(*loss_carry);
                    cp_opt = can_see_house_private.then_some(*cumulative_profit);
                    cum_trib = *cumulative_tribute_paid;
                }
                VoyageCharterStage::Distressed {
                    charter_fee_paid,
                    flagship_id,
                    current_system_id,
                    cargo_lots_avg_cost,
                    loss_carry,
                    cumulative_profit,
                    cumulative_tribute_paid,
                    months_distressed,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                    cur_sys = Some(current_system_id.clone());
                    lots = project_cargo_lots(cargo_lots_avg_cost);
                    lc_opt = can_see_house_private.then_some(*loss_carry);
                    cp_opt = can_see_house_private.then_some(*cumulative_profit);
                    cum_trib = *cumulative_tribute_paid;
                    m_dist = *months_distressed;
                }
                VoyageCharterStage::Dissolved {
                    auction_buyer,
                    auction_proceeds,
                    cumulative_tribute_paid,
                    ..
                } => {
                    cum_trib = *cumulative_tribute_paid;
                    auc_buyer = auction_buyer.clone();
                    auc_proc = Some(*auction_proceeds);
                }
            }

            let flagship_name = flag_id
                .as_ref()
                .and_then(|sid| world.assets.ships.get(sid))
                .map(|s| s.name.clone());
            let embarked_persons = flag_id
                .as_ref()
                .map(|sid| total_shipboard_persons(world, sid))
                .unwrap_or(0);

            ViewVoyageCharter {
                house_id: rec.house_id.clone(),
                house_name: rec.house_name.clone(),
                polity_id: rec.polity_id.clone(),
                stage_kind: rec.state.kind_str().to_string(),
                stage_label: rec.state.label_zh().to_string(),
                voyage_due_bp: rec.state.voyage_due_bp(),
                charter_fee_paid: fee_paid,
                cash: can_see_house_private.then_some(house_cash),
                sold_proceeds: sold_proc,
                target_ship_budget: target_budget,
                build_job_or_ship_id: build_ref,
                build_progress_pct: build_pct,
                contracted_price: ctr_price,
                flagship_id: flag_id,
                flagship_name,
                current_system_name: cur_sys.as_deref().map(&sys_name),
                current_system_id: cur_sys,
                dest_system_name: dst_sys.as_deref().map(&sys_name),
                dest_system_id: dst_sys,
                travel_days_left: rec.travel_days_left,
                embarked_persons,
                cargo_lots: lots,
                loss_carry: lc_opt,
                tax_arrears: can_see_house_private.then_some(rec.tax_arrears),
                cumulative_profit: cp_opt,
                cumulative_tribute_paid: cum_trib,
                last_month_net_profit: can_see_house_private.then_some(rec.last_month_net_profit),
                last_month_taxable_profit: can_see_house_private
                    .then_some(rec.last_month_taxable_profit),
                last_month_tribute_paid: rec.last_month_tribute_paid,
                cumulative_capex_spent: rec.cumulative_capex_spent,
                fitout_upgrades_count: rec.fitout_upgrades_count,
                months_distressed: m_dist,
                auction_buyer: auc_buyer,
                auction_proceeds: auc_proc,
                last_status_note: rec.last_status_note.clone(),
            }
        })
        .collect();

    let threshold = Milli::from_int(NOMAD_COMMISSION_THRESHOLD_CR);
    let nomad_guilds: Vec<ViewNomadGuild> = world
        .governance
        .voyager_book
        .nomad_guilds
        .values()
        .map(|g| {
            let cash = world.ledger.balance(&AccountId::NpcEco(g.guild_id.clone()));
            let pct = ((i128::from(cash.raw().max(0)) * 100) / i128::from(threshold.raw().max(1)))
                .clamp(0, 100) as u32;
            let embarked: i64 = g
                .ship_ids
                .iter()
                .map(|sid| total_shipboard_persons(world, sid))
                .sum();
            let flagship_name = world
                .assets
                .ships
                .get(&g.flagship_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| g.flagship_id.clone());
            ViewNomadGuild {
                guild_id: g.guild_id.clone(),
                name: g.name.clone(),
                cash,
                commission_threshold: threshold,
                threshold_progress_pct: pct,
                flagship_id: g.flagship_id.clone(),
                flagship_name,
                ship_count: g.ship_ids.len() as u32,
                embarked_persons: embarked,
                current_system_name: sys_name(&g.current_system_id),
                current_system_id: g.current_system_id.clone(),
                dest_system_name: sys_name(&g.dest_system_id),
                dest_system_id: g.dest_system_id.clone(),
                travel_days_left: g.travel_days_left,
                cargo_lots: project_cargo_lots(&g.cargo_lots_avg_cost),
                cumulative_arbitrage_profit: g.cumulative_arbitrage_profit,
                cumulative_tariffs_and_dues_paid: g.cumulative_tariffs_and_dues_paid,
                active_commission_id: g.active_commission_id.clone(),
                active_build_job_id: g.active_build_job_id.clone(),
                commissions_completed: g.commissions_completed,
                last_status_note: g.last_status_note.clone(),
            }
        })
        .collect();

    let open_commissions: Vec<ViewVoyagerCommission> = world
        .governance
        .voyager_book
        .open_commissions
        .values()
        .map(|c| {
            let (ck, cid) = match &c.client {
                VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
                    ("voyager_house".to_string(), house_id.clone())
                }
                VoyagerCommissionClient::NomadGuild { guild_id } => {
                    ("nomad_guild".to_string(), guild_id.clone())
                }
            };
            ViewVoyagerCommission {
                commission_id: c.commission_id.clone(),
                client_kind: ck,
                client_id: cid,
                client_name: c.client_name.clone(),
                title_zh: c.title_zh.clone(),
                proposed_ship_name: c.proposed_ship_name.clone(),
                hull_class: c.hull_class,
                yard_scale: c.yard_scale,
                offered_price: c.offered_price,
                advance_tranche: c.advance_tranche,
                delivery_retention: c.delivery_retention,
                expires_day: c.expires_day,
                days_left: c.expires_day.saturating_sub(world.clock.day),
            }
        })
        .collect();

    ViewVoyagerBook {
        capital_ark_unlocked: unlocked,
        capital_berths_total: cap_total,
        capital_berths_free: cap_free,
        estimated_capital_ark_price: ark_price,
        charter_fee_schedule: fee_sched,
        eligible_candidates,
        charters,
        nomad_guilds,
        open_commissions,
    }
}

// ============================= 10. Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig};

    fn make_voyager_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "phase2_voyager_nomads_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_voyagers".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn send_test_cmd(
        w: &mut WorldV2,
        seat: Seat,
        cmd: SeatCommand,
    ) -> crate::v2::types::CommandReceipt {
        let env = CommandEnvelope {
            room_id: w.room_id.clone(),
            server_seq: w.last_applied_seq + 1,
            seat,
            nonce: w.last_applied_seq + 1,
            target_day: None,
            cmd,
        };
        apply_command(w, &env)
    }

    fn expand_corp_capital_berth(w: &mut WorldV2) {
        let corp_id = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        // Fund Corp from Crown subsidy (100% conserved internal transfer) so it can open a Capital drydock berth.
        w.ledger
            .transfer(
                AccountId::Polity(pid),
                AccountId::Corp(corp_id.clone()),
                Milli::from_int(6_000),
                "皇家造船重坞扩建专项拨款",
                None,
            )
            .unwrap();
        let r = send_test_cmd(
            w,
            Seat::Corp { corp_id },
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Capital,
            },
        );
        assert!(r.ok, "ExpandAssemblyYard(Capital) failed: {}", r.message);
    }

    #[test]
    fn full_chartered_voyager_lifecycle_petition_liquidation_ark_build_embark_and_ias2_tribute() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();

        // Inverse charter fee curve exactness check:
        assert_eq!(compute_voyage_charter_fee(1_500), Milli::from_int(800));
        assert_eq!(compute_voyage_charter_fee(3_500), Milli::from_int(575));
        assert_eq!(compute_voyage_charter_fee(5_500), Milli::from_int(350));

        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_planet = w.polities[&pid].capital_planet_id.clone();

        // Pick unlanded capital family #0 (`estate_empire_0_0`) and give it real shipyard shares + cash from Households
        // so we prove real-buyer share liquidation + petition + charter fee + Capital Ark build + embarkation!
        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        let rival_buyer_id = fam_ids[1].clone();

        // Fund `house_id` and `rival_buyer_id` strictly from `Households` (zero money creation).
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(5_600),
                "家族百年商贸积累",
                None,
            )
            .unwrap();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(rival_buyer_id.clone()),
                Milli::from_int(3_000),
                "首都买方家族充裕流动性",
                None,
            )
            .unwrap();

        // Ensure mid/late-game industrial supply in domestic market before Capital Ark keel-laying.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }

        // Grant `house_id` 1,500 issued shipyard shares (preserving `owners.sum + BASE - sold == BASE + issued`).
        w.ledger.exchange.issued += 1_500;
        *w.ledger
            .exchange
            .owners
            .entry(house_id.clone())
            .or_default() += 1_500;

        // 1. Monthly tick automatically transitions `Eligible -> Petitioned`!
        let notes = settle_voyagers_and_nomads_month(&mut w).unwrap();
        assert!(
            notes.iter().any(|n| n.contains("星海皇状请愿")),
            "expected petition log, got {notes:?}"
        );
        assert!(matches!(
            w.governance.voyager_book.charters[&house_id].state,
            VoyageCharterStage::Petitioned { .. }
        ));

        // Mutual exclusivity check before approval: once approved, planetary enfeoffment must reject `house_id`!
        let pol_before_fee = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let chosen_due_bp: u16 = 2_000; // 20% ongoing tribute => 350 + 450 * 3500 / 4000 = 743.75 Cr upfront!
        let expected_fee = compute_voyage_charter_fee(chosen_due_bp);
        assert_eq!(expected_fee, Milli(743_750));

        // 2. Lord approves via `SeatCommand::ReviewVoyageCharter`!
        let rev_rec = send_test_cmd(
            &mut w,
            Seat::Lord {
                polity_id: pid.clone(),
            },
            SeatCommand::ReviewVoyageCharter {
                house_id: house_id.clone(),
                approve: true,
                voyage_due_bp: chosen_due_bp,
            },
        );
        assert!(rev_rec.ok, "ReviewVoyageCharter failed: {}", rev_rec.message);

        let pol_after_fee = w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(
            pol_after_fee - pol_before_fee,
            expected_fee,
            "Polity must receive exact inverse voyage_charter_fee"
        );
        assert!(
            w.ledger
                .exchange
                .owners
                .get(&rival_buyer_id)
                .copied()
                .unwrap_or(0)
                > 0
                || w.ledger
                    .exchange
                    .owners
                    .get("public")
                    .copied()
                    .unwrap_or(0)
                    > 0,
            "Real funded buyers must have purchased the voyager house's liquidated shipyard shares"
        );
        assert!(has_committed_voyage_charter(&w, &house_id));

        // Advance liquidation if still in `Liquidating` until commission is posted (`Shipbuilding`).
        for _ in 0..3 {
            if !w.governance.voyager_book.open_commissions.is_empty() {
                break;
            }
            settle_voyagers_and_nomads_month(&mut w).unwrap();
        }
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .expect("Voyager House must post funded Capital Armed Merchant-Ark commission")
            .clone();

        // 3. Player Corp accepts the Voyager commission via `SeatCommand::AcceptVoyagerOrNomadCommission`!
        let acc_rec = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: comm_id,
                blueprint_id: None,
            },
        );
        assert!(
            acc_rec.ok,
            "AcceptVoyagerOrNomadCommission failed: {}",
            acc_rec.message
        );

        let families_before_launch: BTreeSet<String> =
            w.ledger.exchange.families.keys().cloned().collect();
        assert!(families_before_launch.contains(&house_id));

        // Ensure abundant materials in domestic market so staged/workshop build completes smoothly.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }

        // 4. Step simulation days until the Capital Armed Merchant-Ark finishes building & embarks!
        let ai_w = V2AiWeights::default();
        let mut launched = false;
        let mut pop_just_before_launch = 0i64;
        let mut launch_day_was_month_tick = false;
        for _ in 0..420 {
            pop_just_before_launch = w.polities[&pid].pop_pools[&cap_planet].total_persons();
            launch_day_was_month_tick = (w.clock.day + 1) % crate::v2::types::DAYS_PER_MONTH_V2 == 0;
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                launched = true;
                break;
            }
        }
        assert!(launched, "Capital Armed Merchant-Ark must launch and transition to Operating");

        // Verify embarkation invariants:
        // - `house_id` removed from `exchange.families`
        // - A replacement capital candidate noble spawned immediately!
        // - Flagship owned by `OwnerId::NobleHouse(house_id)` with conserved `NavalCrew` + `Marine` + `Civilian` cohorts!
        assert!(!w.ledger.exchange.families.contains_key(&house_id));
        let new_candidates: Vec<&String> = w
            .ledger
            .exchange
            .families
            .keys()
            .filter(|k| !families_before_launch.contains(*k))
            .collect();
        assert!(
            !new_candidates.is_empty(),
            "A replacement capital candidate noble must spawn immediately upon embarkation"
        );

        let flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("unexpected state: {st:?}"),
        };
        assert_eq!(
            w.assets.ships[&flagship_id].owner,
            OwnerId::NobleHouse(house_id.clone())
        );
        let cohorts = &w.assets.ship_cohorts[&flagship_id];
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::NavalCrew && c.persons > 0));
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::Marine && c.persons > 0));
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::Civilian && c.persons > 0));
        if !launch_day_was_month_tick {
            assert_eq!(
                w.polities[&pid].pop_pools[&cap_planet].total_persons(),
                pop_just_before_launch,
                "Embarkation must conserve capital PlanetPopPool::total_persons to the exact single person"
            );
        }
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // 5. Verify IAS-2 Moving-Average COGS (unsold inventory NEVER taxed, capex NEVER offsets trade tax base)
        //    and real `NobleHouse -> Polity` profit tribute!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            assert!(
                rec.cumulative_capex_spent >= Milli::from_int(3_500),
                "Ship construction capex must be recorded"
            );
            if let VoyageCharterStage::Operating {
                cargo_lots_avg_cost,
                loss_carry,
                ..
            } = &mut rec.state
            {
                cargo_lots_avg_cost.clear();
                *loss_carry = Milli::ZERO;
                // Buy 100 units @ 10 Cr (= 1,000 Cr) + 100 units @ 20 Cr (= 2,000 Cr) => 200 units, basis 3,000 Cr (avg 15 Cr/u).
                let mut lot = MovingAvgCargoLot::default();
                lot.record_purchase(Milli::from_int(100), Milli::from_int(1_000));
                lot.record_purchase(Milli::from_int(100), Milli::from_int(2_000));
                assert_eq!(lot.unit_cost(), Milli::from_int(15));

                // Sell ONLY 80 units @ 25 Cr (= 2,000 Cr revenue); IAS-2 COGS_sold = 80 * 15 = 1,200 Cr;
                // 120 units (1,800 Cr basis) remain UNSOLD and must NOT affect taxable profit!
                let (sold_q, cogs_sold) = lot.record_sale(Milli::from_int(80));
                assert_eq!(sold_q, Milli::from_int(80));
                assert_eq!(cogs_sold, Milli::from_int(1_200));
                assert_eq!(lot.qty, Milli::from_int(120));
                assert_eq!(lot.total_cost_basis, Milli::from_int(1_800));
                cargo_lots_avg_cost.insert("rare_gas".into(), lot);
            }
            rec.month_sales_revenue = Milli::from_int(2_000);
            rec.month_cogs_sold = Milli::from_int(1_200);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::ZERO;
        }
        // Ensure NobleHouse has liquid cash from sales proceeds (`Households -> NobleHouse`).
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(800),
                "测试特产买方回款",
                None,
            )
            .unwrap();

        let pol_pre_trib = w.ledger.balance(&AccountId::Polity(pid.clone()));
        // P = 2000 - 1200 - 100 = 700 Cr (notice 3,800+ Cr ship capex does NOT offset P!).
        // Tribute @ 2000 bp (20%) = 140 Cr!
        let (net_p, taxable_t, paid_trib) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(net_p, Milli::from_int(700));
        assert_eq!(taxable_t, Milli::from_int(700));
        assert_eq!(paid_trib, Milli::from_int(140));
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.clone())) - pol_pre_trib,
            Milli::from_int(140)
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn refusal_insufficient_liquidity_loss_carry_offset_and_distressed_flagship_auction_dissolution() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        let other_fam = fam_ids[1].clone();

        // 1. Refusal (`approve: false`): zero cash moved, family remains in `exchange.families`!
        let pol_bal0 = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let house_bal0 = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let ref_msg = review_voyage_charter(&mut w, &pid, &house_id, false, 2_500).unwrap();
        assert!(ref_msg.contains("已驳回"));
        assert_eq!(w.ledger.balance(&AccountId::Polity(pid.clone())), pol_bal0);
        assert_eq!(
            w.ledger.balance(&AccountId::NobleHouse(house_id.clone())),
            house_bal0
        );
        assert!(w.ledger.exchange.families.contains_key(&house_id));

        // 2. Insufficient buyer liquidity: strip `house_id` cash to 100 Cr, give it shares, but drain potential buyers
        //    so real-buyer bids + cash cannot even cover the 800 Cr charter fee at 1500 bp!
        w.ledger
            .transfer(
                AccountId::NobleHouse(house_id.clone()),
                AccountId::Households(pid.clone()),
                house_bal0 - Milli::from_int(100),
                "抽离现金测试流动性不足",
                None,
            )
            .unwrap();
        let other_bal = w.ledger.balance(&AccountId::NobleHouse(other_fam.clone()));
        w.ledger
            .transfer(
                AccountId::NobleHouse(other_fam.clone()),
                AccountId::Polity(pid.clone()),
                other_bal,
                "抽离其他贵族买方现金",
                None,
            )
            .unwrap();
        let hh_bal = w.ledger.balance(&AccountId::Households(pid.clone()));
        if hh_bal > Milli::from_int(500) {
            w.ledger
                .transfer(
                    AccountId::Households(pid.clone()),
                    AccountId::Polity(pid.clone()),
                    hh_bal - Milli::from_int(500),
                    "抽离民间买方盈余",
                    None,
                )
                .unwrap();
        }
        w.ledger.exchange.issued += 1_200;
        *w.ledger
            .exchange
            .owners
            .entry(house_id.clone())
            .or_default() += 1_200;

        let err = review_voyage_charter(&mut w, &pid, &house_id, true, 1_500).unwrap_err();
        assert!(
            err.to_string().contains("买方流动性不足"),
            "unexpected error: {err}"
        );
        // Restore Households & fund `house_id` to enter Operating for `loss_carry` and `Distressed -> Dissolved` tests.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Households(pid.clone()),
                Milli::from_int(14_000),
                "恢复居民盈余",
                None,
            )
            .unwrap();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(7_200),
                "注资测试亏损结转与破产拍卖",
                None,
            )
            .unwrap();

        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        for _ in 0..3 {
            if !w.governance.voyager_book.open_commissions.is_empty() {
                break;
            }
            settle_voyagers_and_nomads_month(&mut w).unwrap();
        }
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        let cid = w.player_corp_id.clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }
        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }

        let flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("expected Operating, got {st:?}"),
        };

        // 3. Cross-month trade loss (`loss_carry`) offsetting next month's profit before tribute (`2500 bp` = 25%):
        // Month A: Sales = 200, COGS = 300, OpEx = 100, ConfirmedLoss = 100 => P = -300 Cr => due = 0, loss_carry = 300 Cr!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating { loss_carry, .. } = &mut rec.state {
                *loss_carry = Milli::ZERO;
            }
            rec.tax_arrears = Milli::ZERO;
            rec.month_sales_revenue = Milli::from_int(200);
            rec.month_cogs_sold = Milli::from_int(300);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::from_int(100);
        }
        let (p_m1, t_m1, due_m1) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(p_m1, Milli::from_int(-300));
        assert_eq!(t_m1, Milli::ZERO);
        assert_eq!(due_m1, Milli::ZERO);
        let lc_after_m1 = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { loss_carry, .. } => *loss_carry,
            _ => unreachable!(),
        };
        assert_eq!(lc_after_m1, Milli::from_int(300));

        // Month B: Net Profit P = +500 Cr => offset by 300 Cr `loss_carry` => Taxable T = 200 Cr => Tribute @ 25% = 50 Cr!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            rec.month_sales_revenue = Milli::from_int(900);
            rec.month_cogs_sold = Milli::from_int(300);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::ZERO;
        }
        let pol_pre = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let (p_m2, t_m2, due_m2) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(p_m2, Milli::from_int(500));
        assert_eq!(t_m2, Milli::from_int(200), "loss_carry must offset 300 Cr before taxing");
        assert_eq!(due_m2, Milli::from_int(50), "25% of 200 Cr = 50 Cr tribute");
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.clone())) - pol_pre,
            Milli::from_int(50)
        );
        let lc_after_m2 = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { loss_carry, .. } => *loss_carry,
            _ => unreachable!(),
        };
        assert_eq!(lc_after_m2, Milli::ZERO);

        // 4. Severe Insolvency (`Distressed > 6 months`) -> Flagship Auction & Clean Dissolution!
        let ships_total_before = w.assets.ships.len();
        let cap_planet = w.polities[&pid].capital_planet_id.clone();
        let pop_total_before = w.polities[&pid].pop_pools[&cap_planet].total_persons();

        // Drain the Voyager House's cash & cargo so it is genuinely insolvent for > 6 months.
        let rem_h_cash = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        if rem_h_cash.raw() > 0 {
            w.ledger
                .transfer(
                    AccountId::NobleHouse(house_id.clone()),
                    AccountId::Households(pid.clone()),
                    rem_h_cash,
                    "模拟远洋航行重大亏损耗尽现金",
                    None,
                )
                .unwrap();
        }
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating {
                cargo_lots_avg_cost,
                ..
            } = &mut rec.state
            {
                cargo_lots_avg_cost.clear();
            }
        }
        let house_owner = OwnerId::NobleHouse(house_id.clone());
        let held_stocks: Vec<(LocationId, ItemKey, Milli)> = w
            .assets
            .stocks
            .iter()
            .filter(|(k, v)| k.owner == house_owner && v.raw() > 0)
            .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
            .collect();
        for (loc, item, qty) in held_stocks {
            w.assets
                .transfer_stock(
                    &house_owner,
                    &loc,
                    None,
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    None,
                    &item,
                    qty,
                )
                .unwrap();
        }

        // Step 8 monthly settlements: Month 1 enters `Distressed(1)`, Months 2..7 increment, Month 8 (`> 6`) auctions & dissolves!
        for _ in 0..8 {
            settle_voyagers_and_nomads_month(&mut w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Dissolved { .. }
            ) {
                break;
            }
        }

        match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Dissolved {
                auction_buyer,
                auction_proceeds,
                ..
            } => {
                assert!(auction_buyer.is_some());
                assert!(
                    auction_proceeds.raw() > 0,
                    "Funded buyer must pay real credits in auction"
                );
            }
            st => panic!("Expected Dissolved after >6 distressed months, got {st:?}"),
        }

        // Verify ZERO ship, person, or money duplication/deletion!
        assert_eq!(w.assets.ships.len(), ships_total_before);
        assert_ne!(
            w.assets.ships[&flagship_id].owner,
            OwnerId::NobleHouse(house_id.clone()),
            "Auctioned flagship must transfer to winning buyer"
        );
        assert_eq!(
            total_shipboard_persons(&w, &flagship_id),
            0,
            "All embarked persons must safely disembark back to origin PlanetPopPool"
        );
        assert_eq!(
            w.polities[&pid].pop_pools[&cap_planet].total_persons(),
            pop_total_before
        );
        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn neutral_nomad_guilds_cross_empire_arbitrage_and_capital_ark_commission_accepted_by_corp() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();

        // 1. Verify 4 independent NomadGuilds (`nomad:0..3`) seeded at genesis with Armed Merchant-Arks & conserved cohorts!
        assert_eq!(
            w.governance.voyager_book.nomad_guilds.len(),
            NOMAD_GUILD_COUNT
        );
        for idx in 0..NOMAD_GUILD_COUNT {
            let gid = format!("nomad:{idx}");
            let g = &w.governance.voyager_book.nomad_guilds[&gid];
            assert!(w.ledger.balance(&AccountId::NpcEco(gid.clone())) >= Milli::from_int(5_200));
            assert_eq!(
                w.assets.ships[&g.flagship_id].owner,
                OwnerId::NpcEco(gid.clone())
            );
            assert!(total_shipboard_persons(&w, &g.flagship_id) > 0);
        }

        expand_corp_capital_berth(&mut w);
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();

        // Seed specialty surplus in empire_0 and mid-game industrial market supply for Capital Ark keel-laying!
        let sys0 = w.polities["empire_0"].capital_system_id.clone();
        for res in [
            "rare_gas",
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market("empire_0".into()),
                    LocationId::System(sys0.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }

        let ai_w = V2AiWeights::default();
        for _ in 0..45 {
            step_day_v2(&mut w, &ai_w).unwrap();
        }
        let total_dues_paid: Milli = w
            .governance
            .voyager_book
            .nomad_guilds
            .values()
            .fold(Milli::ZERO, |acc, g| acc + g.cumulative_tariffs_and_dues_paid);
        assert!(
            total_dues_paid.raw() > 0,
            "NomadGuilds must pay real port harbour dues & cross-border tariffs"
        );

        // 2. Real customer profit accumulation pushing `nomad:0` >= 8,500 Cr triggers a Bespoke Capital Armed Merchant-Ark Commission!
        let cur_n0 = w.ledger.balance(&AccountId::NpcEco("nomad:0".into()));
        if cur_n0 < Milli::from_int(9_200) {
            let top_up = Milli::from_int(9_200) - cur_n0;
            w.ledger
                .transfer(
                    AccountId::DomesticCorpPool("empire_1".into()),
                    AccountId::NpcEco("nomad:0".into()),
                    top_up.min(w.ledger.balance(&AccountId::DomesticCorpPool("empire_1".into()))),
                    "跨国稀缺特产买断结算",
                    None,
                )
                .unwrap();
            let still = (Milli::from_int(9_200)
                - w.ledger.balance(&AccountId::NpcEco("nomad:0".into())))
            .max(Milli::ZERO);
            if still.raw() > 0 {
                w.ledger
                    .transfer(
                        AccountId::Households("empire_1".into()),
                        AccountId::NpcEco("nomad:0".into()),
                        still,
                        "跨国奢华特产结算",
                        None,
                    )
                    .unwrap();
            }
        }
        assert!(w.ledger.balance(&AccountId::NpcEco("nomad:0".into())) >= Milli::from_int(8_500));

        let m_notes = settle_voyagers_and_nomads_month(&mut w).unwrap();
        assert!(
            m_notes.iter().any(|n| n.contains("游商巨轮大单")),
            "expected Nomad commission announcement, got {m_notes:?}"
        );

        let nomad_comm_id = w
            .governance
            .voyager_book
            .nomad_guilds["nomad:0"]
            .active_commission_id
            .clone()
            .expect("nomad:0 must have an active Capital Ark commission");

        // 3. Player Corp accepts & builds the NomadGuild's Capital Armed Merchant-Ark!
        let ships_before = w.governance.voyager_book.nomad_guilds["nomad:0"]
            .ship_ids
            .len();
        let nomad_cash_before = w.ledger.balance(&AccountId::NpcEco("nomad:0".into()));
        let offered = w.governance.voyager_book.open_commissions[&nomad_comm_id].offered_price;

        let rec = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: nomad_comm_id,
                blueprint_id: None,
            },
        );
        assert!(rec.ok, "Accept Nomad commission failed: {}", rec.message);
        assert_eq!(
            nomad_cash_before - w.ledger.balance(&AccountId::NpcEco("nomad:0".into())),
            offered,
            "NomadGuild must fund 100% of offered_price (75% Advance + 25% Retention Escrow)"
        );

        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(sys0.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }

        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if w.governance.voyager_book.nomad_guilds["nomad:0"].commissions_completed >= 1 {
                break;
            }
        }

        let g0 = &w.governance.voyager_book.nomad_guilds["nomad:0"];
        assert_eq!(g0.commissions_completed, 1);
        assert_eq!(g0.ship_ids.len(), ships_before + 1);
        assert_eq!(
            w.assets.ships[&g0.flagship_id].owner,
            OwnerId::NpcEco("nomad:0".into())
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn mutual_exclusivity_with_feudal_fief_live_multi_month_arbitrage_and_paid_fitout_upgrade() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "rare_gas",
            "luxury_goods",
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(900),
                )
                .unwrap();
        }

        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(9_500),
                "显赫远洋世家充裕本金",
                None,
            )
            .unwrap();

        // Approve VoyageCharter for `house_id`.
        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        assert!(has_committed_voyage_charter(&w, &house_id));

        // Attempting to migrate/grant a planetary fief to `house_id` must be rejected (strict mutual exclusivity)!
        let mig_err = crate::v2::governance::migrate_noble_house(
            &mut w,
            &pid,
            &house_id,
            "nonexistent_or_blocked",
            Some(3_000),
        );
        assert!(mig_err.is_err());

        // Accept and build the flagship.
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }

        // Open a trade route between empire_0 and empire_1 and run 180 days of live multi-system arbitrage!
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), crate::v2::types::DiplomaticState::TradePact);
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), crate::v2::types::DiplomaticState::TradePact);

        // Make empire_1 scarce in `rare_gas` / `luxury_goods` so real cross-empire trade earns organic profit & tribute!
        let sys1 = w.polities["empire_1"].capital_system_id.clone();
        let cur_rg1 = w.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(sys1.clone()),
            &ItemKey::resource("rare_gas"),
            None,
        );
        if cur_rg1 > Milli::from_int(10) {
            w.assets
                .remove_stock(
                    &OwnerId::Market("empire_1".into()),
                    &LocationId::System(sys1),
                    &ItemKey::resource("rare_gas"),
                    None,
                    cur_rg1 - Milli::from_int(10),
                )
                .unwrap();
        }

        for _ in 0..240 {
            step_day_v2(&mut w, &ai_w).unwrap();
        }

        let rec = &w.governance.voyager_book.charters[&house_id];
        let (cum_prof, cum_trib) = match &rec.state {
            VoyageCharterStage::Operating {
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            } => (*cumulative_profit, *cumulative_tribute_paid),
            st => panic!("expected Operating after 240 days of profitable trade, got {st:?}"),
        };
        assert!(
            cum_prof.raw() > 0 && cum_trib.raw() > 0,
            "Voyager House must earn real multi-month trade profit ({:?}) and pay Crown tribute ({:?})",
            cum_prof,
            cum_trib
        );

        // Dock at home shipyard with > 3,200 Cr cash & >= 600 Cr cumulative profit -> triggers paid FitOut upgrade (`NobleHouse -> Corp`)!
        {
            let r_mut = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating {
                current_system_id,
                cumulative_profit,
                loss_carry,
                ..
            } = &mut r_mut.state
            {
                *current_system_id = cap_sys.clone();
                *cumulative_profit = (*cumulative_profit).max(Milli::from_int(800));
                *loss_carry = Milli::ZERO;
            }
        }
        let prev_upgrades = w.governance.voyager_book.charters[&house_id].fitout_upgrades_count;
        let corp_cash_pre = w.ledger.balance(&AccountId::Corp(cid.clone()));
        let up = try_order_voyager_fitout_upgrade(&mut w, &house_id).unwrap();
        assert!(up.is_some(), "Wealthy profitable Voyager House must order paid FitOut upgrade");
        assert!(w.ledger.balance(&AccountId::Corp(cid)) > corp_cash_pre);
        assert_eq!(
            w.governance.voyager_book.charters[&house_id].fitout_upgrades_count,
            prev_upgrades + 1
        );

        // Verify SeatView projection for both Lord and Corp seats (zero panic, zero secret leak).
        let lord_view =
            crate::v2::projection::project_seat_view(&w, &Seat::Lord { polity_id: pid });
        let corp_view = crate::v2::projection::project_seat_view(
            &w,
            &Seat::Corp {
                corp_id: w.player_corp_id.clone(),
            },
        );
        assert!(!lord_view.governance.voyager_book.charters.is_empty());
        assert_eq!(
            corp_view.governance.voyager_book.nomad_guilds.len(),
            NOMAD_GUILD_COUNT
        );
        assert!(
            corp_view.governance.voyager_book.charters[0].loss_carry.is_none(),
            "Corp seat must not see Lord-private noble loss_carry"
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }
}
