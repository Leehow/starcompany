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
use crate::v2::corp_science::sync_science_unlocked_tags;
use crate::v2::military::polities_at_war;
use crate::v2::patent_ecosystem::{
    ensure_patent_ecosystem_initialized, frontier_work_required,
    recompute_galactic_frontier_and_public_pool, sync_corp_frontier_unlocks, TechFrontier,
};
use crate::v2::ship_blocks::{
    chassis_cell_catalog, chassis_structural_edges, evaluate_macro_block_layout,
    resolve_ship_macro_state, synthesize_preset_layout, BlockChassisTier, FitOutKind,
    HullShellKind, MacroBlockEvaluation, MacroBlockLayout, MacroCellCoordDef,
};
use crate::v2::ship_cohorts::{
    apply_cohort_casualties_by_origin, convert_captured_cohorts_to_prisoners,
    embark_persons_to_ship, find_polity_for_origin_pool, naval_crew_persons,
    reconcile_or_migrate_ship_cohorts, repatriate_prisoners_from_ship, ShipCohortRole,
    ShipOriginCohort,
};
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, FleetId, HullClass, LocationId, MaterialFamily,
    OwnerId, PhysicsDomain, PlanetId, PolityId, Seat, ShipId, SystemId, WorldV2,
};

const FOREIGN_PRIZE_TAG_PREFIX: &str = "[FOREIGN_PRIZE_FROM:";
const REVERSE_ENGINEERED_MARKER: &str = "【逆向工程完成】";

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

// ============================= 1. Persistent Campaign State =============================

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
}

// ============================= 2. Projected View Types (Zero JS Math) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCutawayCell {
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
    /// Pre-classified visual token for Web UI (`"attacker_seized" | "contested_frontline" | "objective_core" | "defender_strongpoint" | "depressurized_open_bay" | "empty_corridor" | "normal_deck"`).
    pub visual_role: String,
    pub progress_bp: u16,
    pub progress_pct: u8,
    pub advance_rate_bp: u32,
    pub defender_combat_mult_bp: u32,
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
pub struct ViewShipCutawaySummary {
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

#[derive(Debug, Clone)]
struct ResolvedShipTopology {
    chassis: BlockChassisTier,
    eval: MacroBlockEvaluation,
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
    let mut layout = synthesize_preset_layout(chassis, preset);
    layout.preferred_hull_class = Some(ship.specs.hull_class);
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        for (&cid, &fo) in overrides {
            for blk in &mut layout.blocks {
                if blk
                    .covered_cells(layout.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
                {
                    blk.fitout = Some(fo);
                }
            }
        }
    }
    let eval = evaluate_macro_block_layout(None, &layout);
    Some((layout, eval))
}

fn build_ship_topology(world: &WorldV2, ship_id: &str) -> Option<ResolvedShipTopology> {
    let (layout, eval) = resolve_or_synthesize_ship_macro_state(world, ship_id)?;
    let chassis = layout.chassis;
    let catalog = chassis_cell_catalog(chassis);
    let cell_count = chassis.cell_count() as usize;

    let mut raw_shells: Vec<Option<HullShellKind>> = vec![None; cell_count];
    let mut raw_fitouts: Vec<Option<FitOutKind>> = vec![None; cell_count];
    let mut raw_blk_idx: Vec<Option<usize>> = vec![None; cell_count];

    for (b_idx, blk) in layout.blocks.iter().enumerate() {
        if let Ok(covered) = blk.covered_cells(chassis) {
            let eff_fit = Some(blk.fitout.unwrap_or_else(|| FitOutKind::default_for_shell(blk.shell)));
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

    let edges = chassis_structural_edges(chassis);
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

        // Architectural corridor combat parameters (pure integer basis points, 10_000 = 1.00x):
        let (advance_rate_bp, defender_combat_mult_bp, civilian_collateral_bp) = match shell {
            // Empty skeleton corridor: instant traversal (2.20x), zero defender cover (0.55x)
            None => (22_000u32, 5_500u32, 0u32),
            // OpenMegaBay: wide open hall with zero cover (1.70x advance, 0.75x defense, high promenade collateral)
            Some(HullShellKind::OpenMegaBay) => {
                let collat = if fitout == Some(FitOutKind::StarCommercialPromenade) {
                    3_400
                } else {
                    600
                };
                (17_000, 7_500, collat)
            }
            // HoneycombCellDeck: dense load-bearing bulkheads & blast doors (0.45x grind, 1.65x defender multiplier;
            // HeavyMarineBarracks upgrades to armored blast-door choke point 0.30x advance & 2.15x defense!)
            Some(HullShellKind::HoneycombCellDeck) => {
                if fitout == Some(FitOutKind::HeavyMarineBarracks) {
                    (3_000, 21_500, 0)
                } else if fitout == Some(FitOutKind::CivilianHabitatCity) {
                    (4_500, 16_500, 350)
                } else {
                    (4_500, 16_500, 150)
                }
            }
            // ArmoredCitadelVault: heavy blast-shielded core vault
            Some(HullShellKind::ArmoredCitadelVault) => (5_500, 15_000, 0),
            // ExteriorApertureBay / SternNozzleBay
            Some(HullShellKind::ExteriorApertureBay) => {
                if fitout == Some(FitOutKind::PointDefenseArray) {
                    (8_500, 11_500, 0)
                } else {
                    (10_000, 10_000, 0)
                }
            }
            Some(HullShellKind::SternNozzleBay) => (10_000, 10_000, 0),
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
        let fallback_rc = if chassis.has_deep_core() {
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
fn choose_perimeter_breach_entries(topo: &ResolvedShipTopology) -> BTreeSet<u8> {
    let rows = topo.chassis.grid_rows();
    let mid_row = rows / 2;

    let mut candidates: Vec<(i32, u8)> = Vec::new();
    for c in &topo.cells {
        if !c.coord.is_exterior_perimeter || c.coord.is_deep_core {
            continue;
        }
        // Avoid breaching directly through active rocket exhaust nozzles unless no other perimeter exists
        let shell_score: i32 = match c.shell {
            None => 900,
            Some(HullShellKind::OpenMegaBay) => match c.fitout {
                Some(FitOutKind::AssaultShuttleHangar) => 820,
                Some(FitOutKind::StarCommercialPromenade) => 780,
                _ => 740,
            },
            Some(HullShellKind::ExteriorApertureBay) => {
                if c.fitout == Some(FitOutKind::ArmoredCommandBridge) {
                    260
                } else {
                    580
                }
            }
            Some(HullShellKind::HoneycombCellDeck) => {
                if c.fitout == Some(FitOutKind::HeavyMarineBarracks) {
                    300
                } else {
                    420
                }
            }
            Some(HullShellKind::ArmoredCitadelVault) => 220,
            Some(HullShellKind::SternNozzleBay) => 120,
        };
        let flank_bonus: i32 = if c.coord.col == 0 || c.coord.col == 2 {
            160 - ((c.coord.row as i32 - mid_row as i32).abs() * 35)
        } else {
            40
        };
        // Avoid starting directly on an objective cell if non-objective perimeter cells exist
        let non_obj_bonus: i32 = if !topo.bridge_cells.contains(&c.coord.cell_id)
            && !topo.reactor_cells.contains(&c.coord.cell_id)
        {
            250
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

/// Pure-integer BFS distance from every cell to the nearest unseized objective cell (`Bridge` or `Reactor`).
fn bfs_distance_to_unseized_objectives(
    topo: &ResolvedShipTopology,
    seized: &BTreeSet<u8>,
) -> Vec<u8> {
    let n = topo.cells.len();
    let mut dist = vec![u8::MAX; n];
    let mut q = VecDeque::new();
    for &obj in topo.bridge_cells.iter().chain(topo.reactor_cells.iter()) {
        if !seized.contains(&obj) && (obj as usize) < n {
            if dist[obj as usize] == u8::MAX {
                dist[obj as usize] = 0;
                q.push_back(obj);
            }
        }
    }
    while let Some(u) = q.pop_front() {
        let d_next = dist[u as usize].saturating_add(1);
        for &v in &topo.adj[u as usize] {
            if (v as usize) < n && dist[v as usize] == u8::MAX {
                dist[v as usize] = d_next;
                q.push_back(v);
            }
        }
    }
    dist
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

fn recompute_contested_frontline(
    topo: &ResolvedShipTopology,
    campaign: &mut ShipBoardingCampaign,
) {
    let mut next_contested = BTreeSet::new();
    for &entry in &campaign.entry_breach_cells {
        if !campaign.seized_cells.contains(&entry) {
            next_contested.insert(entry);
        }
    }
    for &s_cid in &campaign.seized_cells {
        if let Some(nbrs) = topo.adj.get(s_cid as usize) {
            for &nb in nbrs {
                if !campaign.seized_cells.contains(&nb) {
                    next_contested.insert(nb);
                }
            }
        }
    }
    campaign.contested_cells = next_contested;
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
            world.assets.ships.get(*sid).is_some_and(|s| {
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

/// Deduct `casualties` across `ShipCohortRole::Marine` cohorts embarked on `carrier_ships`
/// proportionally in deterministic ship ID order.
fn apply_fleet_marine_casualties(
    world: &mut WorldV2,
    carrier_ships: &[ShipId],
    casualties: i64,
) -> Result<i64, CoreError> {
    if casualties <= 0 || carrier_ships.is_empty() {
        return Ok(0);
    }
    let per_ship: Vec<(ShipId, i64)> = carrier_ships
        .iter()
        .map(|sid| (sid.clone(), count_ship_role_persons(world, sid, ShipCohortRole::Marine)))
        .filter(|(_, m)| *m > 0)
        .collect();
    let total_marines: i64 = per_ship.iter().map(|(_, m)| *m).sum();
    if total_marines <= 0 {
        return Ok(0);
    }
    let actual = casualties.min(total_marines);
    let mut remaining = actual;
    let mut total_lost: i64 = 0;
    for (idx, (sid, m_cnt)) in per_ship.iter().enumerate() {
        if remaining <= 0 {
            break;
        }
        let share = if idx + 1 == per_ship.len() {
            remaining.min(*m_cnt)
        } else {
            (((actual as i128) * (*m_cnt as i128)) / (total_marines as i128))
                .clamp(0, remaining.min(*m_cnt) as i128) as i64
        };
        if share > 0 {
            let lost = apply_role_scoped_casualties(world, sid, share, |r| r == ShipCohortRole::Marine)?;
            total_lost += lost;
            remaining -= lost;
        }
    }
    if remaining > 0 {
        for (sid, _) in &per_ship {
            if remaining <= 0 {
                break;
            }
            let avail = count_ship_role_persons(world, sid, ShipCohortRole::Marine);
            if avail > 0 {
                let lost = apply_role_scoped_casualties(
                    world,
                    sid,
                    remaining.min(avail),
                    |r| r == ShipCohortRole::Marine,
                )?;
                total_lost += lost;
                remaining -= lost;
            }
        }
    }
    Ok(total_lost)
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
                    t.eval.marine_capacity_persons.max(1_000)
                } else {
                    (t.eval.synthesized_specs.crew_nominal as i64).max(1_000)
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

/// Transfer `guard_count` surviving `Marine` persons from `carrier_ships` onto a newly captured
/// prize ship (`target_ship_id`) preserving exact `origin_planet` rows (`0` person drift!).
fn transfer_prize_marine_guard_detachment(
    world: &mut WorldV2,
    carrier_ships: &[ShipId],
    target_ship_id: &str,
    guard_count: i64,
) {
    if guard_count <= 0 || !world.assets.ships.contains_key(target_ship_id) {
        return;
    }
    let mut rem = guard_count;
    let mut moved: Vec<ShipOriginCohort> = Vec::new();
    for sid in carrier_ships {
        if rem <= 0 || sid == target_ship_id {
            continue;
        }
        let avail = count_ship_role_persons(world, sid, ShipCohortRole::Marine);
        if avail <= 1 {
            continue;
        }
        let can_take = (avail - 1).min(rem);
        if can_take <= 0 {
            continue;
        }
        if let Some(list) = world.assets.ship_cohorts.get_mut(sid) {
            let mut ship_rem = can_take;
            for c in list.iter_mut() {
                if ship_rem <= 0 {
                    break;
                }
                if c.role == ShipCohortRole::Marine && c.persons > 0 {
                    let take = c.persons.min(ship_rem);
                    c.persons -= take;
                    ship_rem -= take;
                    rem -= take;
                    moved.push(ShipOriginCohort {
                        origin_planet: c.origin_planet.clone(),
                        role: ShipCohortRole::Marine,
                        persons: take,
                    });
                }
            }
            list.retain(|c| c.persons > 0);
            if list.is_empty() {
                world.assets.ship_cohorts.remove(sid);
            }
        }
    }

    if !moved.is_empty() {
        let dst = world
            .assets
            .ship_cohorts
            .entry(target_ship_id.to_string())
            .or_default();
        dst.extend(moved);
        dst.retain(|c| c.persons > 0);
        dst.sort_by(|a, b| {
            a.origin_planet
                .cmp(&b.origin_planet)
                .then_with(|| a.role.cmp(&b.role))
        });
        let mut merged: Vec<ShipOriginCohort> = Vec::with_capacity(dst.len());
        for c in dst.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.origin_planet == c.origin_planet && last.role == c.role {
                    last.persons = last.persons.saturating_add(c.persons);
                    continue;
                }
            }
            merged.push(c);
        }
        *dst = merged;
    }
}

// ============================= 5. Outer Defense Compromise Check =============================

/// Returns `Some(reason_zh)` if `target_ship_id`'s outer defenses are compromised and vulnerable
/// to Marine boarding (`hp <= 70% max_hp`, crippled mobility/propellant, or zero active PD screen).
pub fn check_target_compromised_for_boarding(
    world: &WorldV2,
    target_ship_id: &str,
) -> Option<String> {
    let ship = world.assets.ships.get(target_ship_id)?;
    if ship.hp_milli <= 0 {
        return None;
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
    if (ship.hp_milli as i128) * 10_000 <= (max_hp as i128) * 7_000 {
        let pct = ((ship.hp_milli as i128 * 100) / max_hp as i128).clamp(0, 100);
        return Some(format!("外层船壳与防空网受损 ({pct}% HP ≤ 70%)"));
    }
    if ship.fuel_ratio_bp <= 1_500 || ship.remaining_dv_milli <= 0 {
        return Some("推进工质枯竭丧失机动规避".to_string());
    }
    if ship.crew_assigned < ship.specs.crew_min {
        return Some("在岗舰员低于最低战备定员，近防瘫痪".to_string());
    }
    if let Some(topo) = build_ship_topology(world, target_ship_id) {
        if topo.pd_cells == 0 {
            return Some("外舷缺乏近防反导阵列掩护".to_string());
        }
    }
    None
}

// ============================= 6. Command 1: LaunchMarineBoardingAssault =============================

pub fn launch_marine_boarding_assault(
    world: &mut WorldV2,
    attacker_polity: &str,
    attacker_fleet_id: &str,
    target_ship_id: &str,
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

    let (target_name, target_hp, target_max_hp, defender_polity) = {
        let target = world
            .assets
            .ships
            .get(target_ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标敌舰: {target_ship_id}")))?;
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
        (
            target.name.clone(),
            target.hp_milli,
            target.specs.max_hp_milli.max(1),
            def_pid,
        )
    };

    if attacker_polity == crate::v2::void_swarm::VOID_SWARM_POLITY_ID
        || defender_polity == crate::v2::void_swarm::VOID_SWARM_POLITY_ID
    {
        return Err(CoreError::InvalidAction(
            "目标为深空噬星虫群有机生物母体，无人类气闸与廊道舱室，不可执行接舷跳帮夺舰".into(),
        ));
    }
    if crate::v2::wild_factions::is_wild_faction_polity(attacker_polity)
        || crate::v2::wild_factions::is_wild_faction_polity(&defender_polity)
    {
        return Err(CoreError::InvalidAction(
            "目标为非制式深空野生阵营异构船体，无法接入帝国制式舱内夺舰接管流程，请以舰队火力歼灭或强攻其深空据点".into(),
        ));
    }
    if defender_polity == attacker_polity {
        return Err(CoreError::InvalidAction("不可对本国舰艇发起跳帮突击".into()));
    }
    if !polities_at_war(world, attacker_polity, &defender_polity) {
        return Err(CoreError::InvalidAction(format!(
            "{attacker_polity} 与 {defender_polity} 当前未处于战争状态，不可发起跳帮夺舰"
        )));
    }

    let breach_reason = check_target_compromised_for_boarding(world, target_ship_id).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "目标「{target_name}」外层装甲与近防网尚完好（需打至 HP ≤ 70% 或瘫痪其推进/近防后方可破舱登舰）"
        ))
    })?;

    let pre_marines =
        ensure_fleet_boarding_marines_ready(world, attacker_polity, attacker_fleet_id, &fleet_sys)?;
    if pre_marines <= 0 {
        return Err(CoreError::InvalidAction(format!(
            "舰队「{fleet_name}」未搭载舰载陆战队且无可抽调突击水兵，无法发起跳帮战"
        )));
    }

    let carrier_ships =
        fleet_ships_in_system(world, attacker_polity, attacker_fleet_id, &fleet_sys);
    let (_, shuttle_hangars, att_has_hospital) =
        fleet_marine_and_shuttle_stats(world, attacker_polity, attacker_fleet_id, &fleet_sys);

    let topo = build_ship_topology(world, target_ship_id)
        .ok_or_else(|| CoreError::InvalidAction("无法解析目标舰船积木剖面拓扑".into()))?;

    // `AssaultShuttleHangar` multiplies wave insertion speed (+35% per hangar up to 2.05x)
    // and reduces PD interception launch losses (-55% for 1 hangar, -75% for 2+ hangars)!
    let insertion_speed_mult_bp: u32 =
        (10_000u32 + (shuttle_hangars as u32) * 3_500).min(20_500);

    let hp_ratio_bp =
        (((target_hp.max(0) as i128) * 10_000) / (target_max_hp as i128)).clamp(0, 10_000);
    let raw_pd_intercept_bp: i128 =
        (((topo.pd_cells as i128) * 450 * hp_ratio_bp) / 10_000).clamp(0, 1_800);
    let hangar_shield_bp: i128 = if shuttle_hangars >= 2 {
        2_500
    } else if shuttle_hangars == 1 {
        4_500
    } else {
        10_000
    };
    let med_mult_bp: i128 = if att_has_hospital { 6_000 } else { 10_000 };
    let effective_launch_loss_bp =
        ((raw_pd_intercept_bp * hangar_shield_bp / 10_000) * med_mult_bp) / 10_000;
    let planned_launch_loss = round_div_i128(
        (pre_marines as i128) * effective_launch_loss_bp,
        10_000,
    )
    .clamp(0, (pre_marines - 1).max(0) as i128) as i64;

    let launch_losses =
        apply_fleet_marine_casualties(world, &carrier_ships, planned_launch_loss)?;
    let surviving_marines = (pre_marines - launch_losses).max(0);
    if surviving_marines <= 0 {
        return Err(CoreError::InvalidAction(
            "突击登陆波次在接舷防空火力下全军覆没，未能建立登舰立足点".into(),
        ));
    }

    let entry_cells = choose_perimeter_breach_entries(&topo);
    let mut seized_cells = BTreeSet::new();
    let mut depressurized_cells = BTreeSet::new();
    let mut cell_progress_bp = BTreeMap::new();
    let mut corridor_events = Vec::new();
    let mut def_civ_shock_dead: i64 = 0;

    let shuttle_beachhead_bonus: u16 = (shuttle_hangars as u16).saturating_mul(1_100).min(2_600);
    for &cid in &entry_cells {
        let cell = &topo.cells[cid as usize];
        match cell.shell {
            None => {
                // Empty skeleton corridor on outer hull: instant penetration!
                cell_progress_bp.insert(cid, 10_000);
                seized_cells.insert(cid);
                corridor_events.push(format!(
                    "破口直入无防护骨架走廊 {}，突击队零阻力突入内层舱门！",
                    cell.coord.label_zh
                ));
            }
            Some(HullShellKind::OpenMegaBay) => {
                cell_progress_bp.insert(cid, (4_800 + shuttle_beachhead_bonus).min(8_500));
                if mark_open_megabay_depressurization(&topo, cid, &mut depressurized_cells) {
                    corridor_events.push(format!(
                        "{} 大跨度通高巨舱破口整舱失压，内部无掩体暴露！",
                        cell.coord.label_zh
                    ));
                    if cell.fitout == Some(FitOutKind::StarCommercialPromenade) {
                        let civ_onboard =
                            count_ship_role_persons(world, target_ship_id, ShipCohortRole::Civilian)
                                + count_ship_role_persons(
                                    world,
                                    target_ship_id,
                                    ShipCohortRole::Passenger,
                                );
                        if civ_onboard > 0 {
                            let def_med_bp: i128 =
                                if topo.hospital_cells > 0 { 6_000 } else { 10_000 };
                            let shock = round_div_i128(
                                (civ_onboard as i128) * 180 * def_med_bp,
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
            }
            Some(HullShellKind::HoneycombCellDeck) => {
                cell_progress_bp.insert(cid, 1_800);
                corridor_events.push(format!(
                    "{} 多分隔蜂窝隔舱气密闸门自动闭锁，守军依托承重隔墙逐室阻击！",
                    cell.coord.label_zh
                ));
            }
            _ => {
                cell_progress_bp.insert(cid, (3_200 + shuttle_beachhead_bonus).min(7_200));
                corridor_events.push(format!(
                    "突击艇强行破拆 {} 外舷接舷气闸建立桥头堡。",
                    cell.coord.label_zh
                ));
            }
        }
    }

    let def_mil_initial = count_ship_role_persons(world, target_ship_id, ShipCohortRole::Marine)
        + count_ship_role_persons(world, target_ship_id, ShipCohortRole::NavalCrew);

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
        entry_breach_cells: entry_cells.clone(),
        seized_cells,
        contested_cells: BTreeSet::new(),
        depressurized_cells,
        cell_progress_bp,
        bridge_objective_cells: topo.bridge_cells.clone(),
        reactor_objective_cells: topo.reactor_cells.clone(),
        keyframe_alert_pending: true,
        recent_corridor_events: corridor_events,
    };
    recompute_contested_frontline(&topo, &mut campaign);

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
        "【跳帮警报】{att_pol_name}「{fleet_name}」在 {sys_name} 趁敌舰「{target_name}」{breach_reason}，投送 {surviving_marines} 名陆战队（突击艇机库 ×{shuttle_hangars}，接舷战损 {launch_losses} 人）破舱登舰展开逐格巷战！"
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

// ============================= 7. Daily Corridor Combat & Auto-Boarding Step =============================

/// Daily Phase 3 boarding corridor resolution + tactical AI auto-boarding in active war zones.
/// Wired into `step_day_v2` immediately after `military::step_military_day`.
pub fn step_boarding_combat_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes: Vec<String> = Vec::new();

    // 1. Tactical AI auto-boarding: AI fleets in war systems automatically launch boarding assaults
    //    against compromised enemy Capital / Titan / Medium ships when carrying Marines!
    let auto_launches = plan_tactical_ai_boarding_launches(world);
    for (att_pid, att_fid, target_sid) in auto_launches {
        if let Ok(alert) =
            launch_marine_boarding_assault(world, &att_pid, &att_fid, &target_sid, false)
        {
            if let Some(camp) = world.assets.active_boardings.get_mut(&target_sid) {
                camp.keyframe_alert_pending = false;
            }
            notes.push(alert);
        }
    }

    // 2. Step all active cell-by-cell boarding campaigns in deterministic ShipId order
    let boarded_ship_ids: Vec<ShipId> = world.assets.active_boardings.keys().cloned().collect();
    for target_sid in boarded_ship_ids {
        // Prune cleanly if target hull was destroyed externally
        let target_alive = world
            .assets
            .ships
            .get(&target_sid)
            .is_some_and(|s| s.hp_milli > 0);
        if !target_alive {
            world.assets.active_boardings.remove(&target_sid);
            continue;
        }

        // Emit deferred keyframe alert into daily tick events so RoomActor auto-slows >1x clock to 1x!
        if let Some(camp) = world.assets.active_boardings.get_mut(&target_sid) {
            if camp.keyframe_alert_pending {
                camp.keyframe_alert_pending = false;
                let t_name = world
                    .assets
                    .ships
                    .get(&target_sid)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| target_sid.clone());
                notes.push(format!(
                    "【跳帮警报】「{t_name}」舰内走廊红蓝巷战持续激战中（已夺 {}/{} 舱段）！",
                    camp.seized_cells.len(),
                    build_ship_topology(world, &target_sid)
                        .map(|t| t.chassis.cell_count())
                        .unwrap_or(12)
                ));
            }
        }

        if let Some(step_note) = advance_single_boarding_campaign_day(world, &target_sid)? {
            notes.push(step_note);
        }
    }

    Ok(notes)
}

fn plan_tactical_ai_boarding_launches(world: &WorldV2) -> Vec<(PolityId, FleetId, ShipId)> {
    let mut planned = Vec::new();
    let mut already_targeted: BTreeSet<ShipId> =
        world.assets.active_boardings.keys().cloned().collect();

    for (pid, pol) in &world.polities {
        if pol.defeated
            || !matches!(pol.controller, ControllerKind::Ai { .. })
            || crate::v2::wild_factions::is_non_civilized_polity(pid)
        {
            continue;
        }
        let war_enemies: BTreeSet<&str> = pol
            .diplomacy
            .iter()
            .filter_map(|(oid, d)| {
                (!crate::v2::wild_factions::is_non_civilized_polity(oid)
                    && matches!(d, crate::v2::types::DiplomaticState::War { .. }))
                .then_some(oid.as_str())
            })
            .collect();
        if war_enemies.is_empty() {
            continue;
        }
        // Only systems that currently hold at least one enemy ship can possibly have a boarding target!
        let hostile_systems: BTreeSet<&str> = world
            .assets
            .ships
            .values()
            .filter_map(|sh| {
                if sh.hp_milli <= 0 || already_targeted.contains(&sh.id) {
                    return None;
                }
                let enemy_owned = match &sh.owner {
                    OwnerId::Polity(op) => war_enemies.contains(op.as_str()),
                    OwnerId::NobleHouse(hid) => world
                        .governance
                        .houses
                        .get(hid)
                        .is_some_and(|h| war_enemies.contains(h.polity_id.as_str())),
                    _ => false,
                };
                if !enemy_owned {
                    return None;
                }
                match &sh.location {
                    LocationId::System(s) | LocationId::Depot(s) => Some(s.as_str()),
                    _ => None,
                }
            })
            .collect();
        if hostile_systems.is_empty() {
            continue;
        }
        // Rank AI fleets so dedicated Marine / AssaultShuttleHangar fleets lead boarding assaults first!
        let mut ranked_fleets: Vec<(u8, i64, FleetId, SystemId)> = pol
            .fleets
            .iter()
            .filter_map(|(fid, flt)| {
                if flt.travel_days_left > 0
                    || flt.ship_ids.is_empty()
                    || !hostile_systems.contains(flt.system_id.as_str())
                {
                    return None;
                }
                let sys_id = &flt.system_id;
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
            // Look for a high-value compromised enemy Capital/Titan/Cruiser ship in the same system
            let mut best_target: Option<(i64, ShipId)> = None;
            for (sid, ship) in &world.assets.ships {
                if ship.hp_milli <= 0 || already_targeted.contains(sid) {
                    continue;
                }
                if ship_system_id(world, sid).as_deref() != Some(sys_id.as_str()) {
                    continue;
                }
                let Some(def_pid) = ship_affiliated_polity(world, sid) else {
                    continue;
                };
                if &def_pid == pid || !polities_at_war(world, pid, &def_pid) {
                    continue;
                }
                let is_high_value = ship.specs.hull_class.is_capital()
                    || hangars > 0
                    || build_ship_topology(world, sid).is_some_and(|t| {
                        matches!(t.chassis, BlockChassisTier::Capital | BlockChassisTier::Titan)
                    });
                if !is_high_value {
                    continue;
                }
                if check_target_compromised_for_boarding(world, sid).is_none() {
                    continue;
                }
                // Tactical sanity check: do not send tiny escort boarding parties into a heavily garrisoned hull
                let def_garrison = count_ship_role_persons(world, sid, ShipCohortRole::Marine)
                    + (count_ship_role_persons(world, sid, ShipCohortRole::NavalCrew) / 2);
                if avail_marines * 3 < def_garrison * 2 {
                    continue;
                }
                let prio = (ship.specs.hull_class.command_size() as i64) * 10_000
                    - ((ship.hp_milli * 1_000) / ship.specs.max_hp_milli.max(1));
                if best_target.as_ref().is_none_or(|(best_p, _)| prio > *best_p) {
                    best_target = Some((prio, sid.clone()));
                }
            }

            if let Some((_, t_sid)) = best_target {
                already_targeted.insert(t_sid.clone());
                planned.push((pid.clone(), fid, t_sid));
            }
        }
    }
    planned
}

fn advance_single_boarding_campaign_day(
    world: &mut WorldV2,
    target_ship_id: &str,
) -> Result<Option<String>, CoreError> {
    let Some(mut camp) = world.assets.active_boardings.get(target_ship_id).cloned() else {
        return Ok(None);
    };
    let Some(topo) = build_ship_topology(world, target_ship_id) else {
        world.assets.active_boardings.remove(target_ship_id);
        return Ok(None);
    };

    let Some(cur_target_sys) = ship_system_id(world, target_ship_id) else {
        // Target ship left system / escaped into deep-space transit while engines still worked
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = format!("【跳帮击退】「{t_name}」强行点火脱离交战星系，登舰突击队被迫撤回母舰。");
        world
            .assets
            .ship_chronicles
            .entry(target_ship_id.to_string())
            .or_default()
            .push(format!("{} · {msg}", world.clock.format_date()));
        world.assets.active_boardings.remove(target_ship_id);
        return Ok(Some(msg));
    };
    camp.system_id = cur_target_sys.clone();

    // Verify attacker fleet is still present in the system with surviving Marines, and polities remain at war
    let still_at_war = polities_at_war(world, &camp.attacker_polity, &camp.defender_polity);
    let carrier_ships = fleet_ships_in_system(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &cur_target_sys,
    );
    let (att_marines, shuttle_hangars, att_has_hospital) = fleet_marine_and_shuttle_stats(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &cur_target_sys,
    );
    camp.shuttle_hangar_count = shuttle_hangars;
    camp.insertion_speed_mult_bp = (10_000u32 + (shuttle_hangars as u32) * 3_500).min(20_500);

    if !still_at_war || carrier_ships.is_empty() || att_marines <= 0 {
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = format!(
            "【跳帮击退】「{t_name}」守军依托隔舱防线肃清残敌，敌方跳帮攻势瓦解（敌军累计伤亡 {} 人，我方军人伤亡 {} 人）。",
            camp.attacker_casualties_total, camp.defender_military_casualties_total
        );
        world
            .assets
            .ship_chronicles
            .entry(target_ship_id.to_string())
            .or_default()
            .push(format!("{} · {msg}", world.clock.format_date()));
        world.assets.active_boardings.remove(target_ship_id);
        return Ok(Some(msg));
    }

    camp.days_elapsed = camp.days_elapsed.saturating_add(1);

    let def_marines = count_ship_role_persons(world, target_ship_id, ShipCohortRole::Marine);
    let def_crew = count_ship_role_persons(world, target_ship_id, ShipCohortRole::NavalCrew);
    let def_civilians = count_ship_role_persons(world, target_ship_id, ShipCohortRole::Civilian)
        + count_ship_role_persons(world, target_ship_id, ShipCohortRole::Passenger);

    // Unseized active `FieldHospitalBioLab` on target ship reduces friendly mortality by 40%!
    let def_has_active_hospital = topo.cells.iter().any(|c| {
        c.fitout == Some(FitOutKind::FieldHospitalBioLab)
            && !camp.seized_cells.contains(&c.coord.cell_id)
    });
    // Unseized active `HeavyMarineBarracks` count
    let active_def_barracks: Vec<u8> = topo
        .cells
        .iter()
        .filter(|c| {
            c.fitout == Some(FitOutKind::HeavyMarineBarracks)
                && !camp.seized_cells.contains(&c.coord.cell_id)
        })
        .map(|c| c.coord.cell_id)
        .collect();

    recompute_contested_frontline(&topo, &mut camp);
    if camp.contested_cells.is_empty() && !camp.entry_breach_cells.is_empty() {
        for &e in &camp.entry_breach_cells {
            if !camp.seized_cells.contains(&e) {
                camp.contested_cells.insert(e);
            }
        }
    }

    // Effective corridor combat power (powered by unified multi-branch ground_warfare finite-frontage kernel,
    // dividing fleet boarding units strictly across contested cells to eliminate multi-cell duplication!):
    let attacker_fleet_ships: Vec<ShipId> = world
        .polities
        .get(&camp.attacker_polity)
        .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
        .map(|f| f.ship_ids.clone())
        .unwrap_or_default();
    let any_depress = !camp.depressurized_cells.is_empty();
    let contested_cnt = camp.contested_cells.len().max(1);
    let avg_cell_frontage: i64 = {
        let sum_f: i64 = camp
            .contested_cells
            .iter()
            .map(|&cid| match topo.cells.get(cid as usize).and_then(|c| c.shell) {
                Some(HullShellKind::OpenMegaBay) => 24,
                Some(HullShellKind::ArmoredCitadelVault) => 3,
                _ => 6,
            })
            .sum();
        (sum_f / (contested_cnt as i64)).max(3)
    };
    let (unit_att_mult_bp, unit_def_mult_bp) =
        crate::v2::ground_warfare::evaluate_boarding_unit_multipliers(
            world,
            &camp.attacker_polity,
            &attacker_fleet_ships,
            &camp.defender_polity,
            &camp.target_ship_id,
            any_depress,
            contested_cnt,
            avg_cell_frontage,
        );
    let raw_att_power: i128 = round_div_i128((att_marines as i128) * 100 * unit_att_mult_bp, 10_000);
    let barracks_garrison_bonus_bp: i128 =
        10_000 + ((active_def_barracks.len() as i128) * 1_800).min(7_200);
    let raw_def_base_power: i128 = round_div_i128(
        (((def_marines as i128) * 100 + (def_crew as i128) * 35) * barracks_garrison_bonus_bp)
            / 10_000
            * unit_def_mult_bp,
        10_000,
    );

    // BFS shortest-path distances to unseized Bridge & Reactor cells
    let dist_to_obj = bfs_distance_to_unseized_objectives(&topo, &camp.seized_cells);
    let contested_vec: Vec<u8> = camp.contested_cells.iter().copied().collect();
    let min_front_dist: u8 = contested_vec
        .iter()
        .map(|&cid| dist_to_obj.get(cid as usize).copied().unwrap_or(u8::MAX))
        .min()
        .unwrap_or(0);

    let mut avg_def_mult_acc: i128 = 0;
    let mut max_civ_collat_bp: u32 = 0;
    let mut newly_seized: Vec<(u8, i128)> = Vec::new();
    let mut pushed_back_all = !contested_vec.is_empty();

    for &cid in &contested_vec {
        let cell = &topo.cells[cid as usize];
        let adjacent_to_active_barracks = topo.adj[cid as usize]
            .iter()
            .any(|nb| active_def_barracks.contains(nb));

        let eff_cell_adv_bp: i128 = {
            let base_adv = if adjacent_to_active_barracks {
                ((cell.advance_rate_bp as i128) * 8_000) / 10_000
            } else {
                cell.advance_rate_bp as i128
            };
            // Shuttle hangars speed up outer-hull perimeter insertion waves!
            if camp.entry_breach_cells.contains(&cid) {
                (base_adv * (camp.insertion_speed_mult_bp as i128)) / 10_000
            } else {
                base_adv
            }
        };
        let eff_cell_def_mult_bp: i128 = (cell.defender_combat_mult_bp as i128)
            + if adjacent_to_active_barracks {
                3_000
            } else {
                0
            };

        avg_def_mult_acc += eff_cell_def_mult_bp;
        max_civ_collat_bp = max_civ_collat_bp.max(cell.civilian_collateral_bp);

        if cell.shell == Some(HullShellKind::OpenMegaBay) {
            mark_open_megabay_depressurization(&topo, cid, &mut camp.depressurized_cells);
        }

        let cell_def_power = ((raw_def_base_power * eff_cell_def_mult_bp) / 10_000).max(0);
        let d_obj = dist_to_obj.get(cid as usize).copied().unwrap_or(u8::MAX);
        // Primary spearhead pushes shortest-path corridor cells to Bridge/Reactor at 100%; side bays at 55%
        let spearhead_focus_bp: i128 = if d_obj <= min_front_dist.saturating_add(1) {
            10_000
        } else {
            5_500
        };

        let cur_prog = camp.cell_progress_bp.get(&cid).copied().unwrap_or(0) as i128;

        let (next_prog, overflow_bp): (i128, i128) = if cell_def_power == 0 {
            (10_000, 4_000)
        } else if cell_def_power > (raw_att_power * 13) / 10 {
            // Overwhelming Honeycomb/Barracks counter-attack drives boarders back toward the airlock!
            let pushback = round_div_i128(
                2_200 * (cell_def_power - raw_att_power),
                (raw_att_power + cell_def_power).max(1),
            )
            .clamp(350, 2_400);
            ((cur_prog - pushback).max(0), 0)
        } else {
            let force_share_bp =
                ((raw_att_power * 10_000) / (raw_att_power + cell_def_power).max(1)).clamp(800, 9_600);
            let step_bp = (((6_800i128 * force_share_bp / 10_000) * eff_cell_adv_bp / 10_000)
                * spearhead_focus_bp)
                / 10_000;
            let raw_sum = cur_prog + step_bp.max(180);
            (raw_sum.min(10_000), (raw_sum - 10_000).max(0))
        };

        if next_prog > 0 {
            pushed_back_all = false;
        }
        camp.cell_progress_bp.insert(cid, next_prog as u16);
        if next_prog >= 10_000 {
            newly_seized.push((cid, overflow_bp));
        }
    }

    for &(cid, overflow_bp) in &newly_seized {
        camp.seized_cells.insert(cid);
        let cell = &topo.cells[cid as usize];
        let tag = if camp.bridge_objective_cells.contains(&cid) {
            "【中央舰桥失守】"
        } else if camp.reactor_objective_cells.contains(&cid) {
            "【聚变核心失守】"
        } else {
            "【舱段陷落】"
        };
        camp.recent_corridor_events.push(format!(
            "第{}日 · {tag} 突击队夺占 {} ({})",
            camp.days_elapsed,
            cell.coord.label_zh,
            cell.fitout
                .map(|f| f.label_zh())
                .unwrap_or("无防护骨架走廊")
        ));

        // OpenMegaBay / empty corridors lack blast doors: breakthrough momentum spills straight
        // into adjacent OpenMegaBay / unsealed bays, whereas HoneycombCellDeck blast doors stop spill cold!
        if overflow_bp > 0 && cell.shell != Some(HullShellKind::HoneycombCellDeck) {
            for &nb in &topo.adj[cid as usize] {
                if camp.seized_cells.contains(&nb) {
                    continue;
                }
                let nb_cell = &topo.cells[nb as usize];
                if nb_cell.shell == Some(HullShellKind::HoneycombCellDeck) {
                    continue;
                }
                let spill = ((overflow_bp * (nb_cell.advance_rate_bp as i128)) / 18_000).clamp(0, 6_500);
                if spill > 0 {
                    let prev = camp.cell_progress_bp.get(&nb).copied().unwrap_or(0) as i128;
                    let spilled = (prev + spill).min(9_500) as u16;
                    camp.cell_progress_bp.insert(nb, spilled);
                }
            }
        }
    }

    // Free chain-traversal across any newly exposed empty skeleton corridor (`shell == None`)
    // when defenders lack adjacent HeavyMarineBarracks seal!
    let mut chain_check = true;
    while chain_check {
        chain_check = false;
        recompute_contested_frontline(&topo, &mut camp);
        let snapshot_contested: Vec<u8> = camp.contested_cells.iter().copied().collect();
        for cid in snapshot_contested {
            let cell = &topo.cells[cid as usize];
            let blocked_by_barracks = topo.adj[cid as usize]
                .iter()
                .any(|nb| active_def_barracks.contains(nb));
            if cell.shell.is_none() && !blocked_by_barracks {
                camp.cell_progress_bp.insert(cid, 10_000);
                if camp.seized_cells.insert(cid) {
                    chain_check = true;
                    camp.recent_corridor_events.push(format!(
                        "第{}日 · 无防护骨架走廊 {} 毫无掩体，突击队瞬时穿插占领！",
                        camp.days_elapsed, cell.coord.label_zh
                    ));
                }
            }
        }
    }
    if camp.recent_corridor_events.len() > 14 {
        let drain = camp.recent_corridor_events.len() - 14;
        camp.recent_corridor_events.drain(0..drain);
    }
    recompute_contested_frontline(&topo, &mut camp);

    // 3. Pure-integer daily corridor firefight casualties (100% conserved via apply_cohort_casualties_by_origin!)
    let front_cnt = (contested_vec.len() as i128).max(1);
    let mean_def_mult_bp = (avg_def_mult_acc / front_cnt).clamp(5_500, 24_000);
    let eff_def_combat = (raw_def_base_power * mean_def_mult_bp) / 10_000;
    let total_power = (raw_att_power + eff_def_combat).max(1);

    // Engaged corridor frontage scales naturally with ship size & active force
    let engaged_marines = att_marines.min((def_marines + def_crew).max(att_marines / 3).max(40));

    // Attacker raw losses rise sharply when grinding against Honeycomb/HeavyMarineBarracks (high mean_def_mult_bp)
    let raw_att_wounded = round_div_i128(
        (engaged_marines as i128) * 680 * eff_def_combat * mean_def_mult_bp,
        total_power * 10_000 * 10_000,
    )
    .max(if def_marines + def_crew > 0 { 1 } else { 0 }) as i64;
    let att_fatality_bp: i128 = if att_has_hospital { 6_000 } else { 10_000 };
    let planned_att_dead =
        round_div_i128((raw_att_wounded as i128) * att_fatality_bp, 10_000) as i64;

    // Defender raw military losses rise when caught in OpenMegaBay / empty corridors (low mean_def_mult_bp)
    let cover_vulnerability_bp = ((10_000i128 * 10_000) / mean_def_mult_bp).clamp(4_200, 18_000);
    let raw_def_wounded = round_div_i128(
        (engaged_marines as i128) * 620 * raw_att_power * cover_vulnerability_bp,
        total_power * 10_000 * 10_000,
    )
    .max(1) as i64;
    // `FieldHospitalBioLab` reduces friendly defender Marine/Crew/Civilian fatality rate by exact 40%!
    let def_fatality_bp: i128 = if def_has_active_hospital {
        6_000
    } else {
        10_000
    };
    let planned_def_mil_dead =
        round_div_i128((raw_def_wounded as i128) * def_fatality_bp, 10_000) as i64;

    let actual_att_dead =
        apply_fleet_marine_casualties(world, &carrier_ships, planned_att_dead)?;
    // Defending Marines bear the frontline brunt first; overflow hits armed NavalCrew watchmen
    let def_marine_dead = apply_role_scoped_casualties(
        world,
        target_ship_id,
        planned_def_mil_dead.min(def_marines),
        |r| r == ShipCohortRole::Marine,
    )?;
    let rem_mil_loss = (planned_def_mil_dead - def_marine_dead).max(0);
    let def_crew_dead = if rem_mil_loss > 0 {
        apply_role_scoped_casualties(world, target_ship_id, rem_mil_loss, |r| {
            r == ShipCohortRole::NavalCrew
        })?
    } else {
        0
    };

    // Civilian collateral casualties when fighting inside OpenMegaBay / StarCommercialPromenade!
    let actual_civ_dead = if def_civilians > 0 && max_civ_collat_bp > 0 {
        let raw_civ_loss = round_div_i128(
            (def_civilians as i128) * (max_civ_collat_bp as i128) * raw_att_power,
            total_power * 100_000,
        )
        .max(1) as i64;
        let net_civ_dead =
            round_div_i128((raw_civ_loss as i128) * def_fatality_bp, 10_000) as i64;
        apply_role_scoped_casualties(world, target_ship_id, net_civ_dead, |r| {
            matches!(r, ShipCohortRole::Civilian | ShipCohortRole::Passenger)
        })?
    } else {
        0
    };

    camp.attacker_casualties_total += actual_att_dead;
    camp.defender_military_casualties_total += def_marine_dead + def_crew_dead;
    camp.defender_civilian_casualties_total += actual_civ_dead;

    // Re-tally surviving forces after today's corridor firefight
    let rem_att_marines: i64 = carrier_ships
        .iter()
        .map(|sid| count_ship_role_persons(world, sid, ShipCohortRole::Marine))
        .sum();
    let rem_def_mil = count_ship_role_persons(world, target_ship_id, ShipCohortRole::Marine)
        + count_ship_role_persons(world, target_ship_id, ShipCohortRole::NavalCrew);

    let all_bridges_captured = !camp.bridge_objective_cells.is_empty()
        && camp
            .bridge_objective_cells
            .iter()
            .all(|c| camp.seized_cells.contains(c));
    let all_reactors_captured = !camp.reactor_objective_cells.is_empty()
        && camp
            .reactor_objective_cells
            .iter()
            .all(|c| camp.seized_cells.contains(c));

    // 4a. Check Victory: BOTH FusionReactorCore and ArmoredCommandBridge captured (or all defending military wiped out)
    if rem_att_marines > 0 && ((all_bridges_captured && all_reactors_captured) || rem_def_mil == 0)
    {
        let capture_note = finalize_intact_ship_capture(world, &camp, &carrier_ships)?;
        world.assets.active_boardings.remove(target_ship_id);
        return Ok(Some(capture_note));
    }

    // 4b. Check Repelled: all attacker Marines eliminated OR counter-attack drove all breach progress back to 0!
    if rem_att_marines <= 0 || (pushed_back_all && camp.seized_cells.is_empty() && camp.days_elapsed >= 2)
    {
        let t_name = world
            .assets
            .ships
            .get(target_ship_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| target_ship_id.to_string());
        let msg = format!(
            "【跳帮击退】「{t_name}」守军依托蜂窝承重隔墙与兵营防爆闸门反击奏效，将登舰敌军全部逐出气闸（敌军伤亡 {} 人，守军伤亡 {} 人）！",
            camp.attacker_casualties_total, camp.defender_military_casualties_total
        );
        world
            .assets
            .ship_chronicles
            .entry(target_ship_id.to_string())
            .or_default()
            .push(format!("{} · {msg}", world.clock.format_date()));
        world.assets.active_boardings.remove(target_ship_id);
        return Ok(Some(msg));
    }

    world
        .assets
        .active_boardings
        .insert(target_ship_id.to_string(), camp);
    Ok(None)
}

/// Complete whole-ship intact capture (`【跳帮夺舰】`):
/// - Transfers `ship.owner` to `OwnerId::Polity(attacker_polity)`;
/// - Converts surviving `NavalCrew` & `Marine` cohorts into `ShipCohortRole::Prisoner` (`crew_assigned = 0`);
/// - Assigns captured prize to `attacker_fleet_id` with a prize Marine security detachment;
/// - Updates `space_cities[ship_id].last_owner_account` and logs `ship_chronicles[ship_id]`.
fn finalize_intact_ship_capture(
    world: &mut WorldV2,
    camp: &ShipBoardingCampaign,
    carrier_ships: &[ShipId],
) -> Result<String, CoreError> {
    let target_sid = &camp.target_ship_id;
    let ship_name = world
        .assets
        .ships
        .get(target_sid)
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

    // Convert original NavalCrew & Marine cohorts to Prisoner (crew_assigned = 0, PlanetPopPool 100% conserved!)
    let prisoners_taken = convert_captured_cohorts_to_prisoners(
        world,
        target_sid,
        OwnerId::Polity(camp.attacker_polity.clone()),
    )?;

    // Attach prize hull to the victorious fleet in tow
    if let Some(pol) = world.polities.get_mut(&camp.attacker_polity) {
        if let Some(flt) = pol.fleets.get_mut(&camp.attacker_fleet_id) {
            if !flt.ship_ids.contains(target_sid) {
                flt.ship_ids.push(target_sid.clone());
            }
        }
    }
    if let Some(ship) = world.assets.ships.get_mut(target_sid) {
        ship.fleet_id = Some(camp.attacker_fleet_id.clone());
        ship.hp_milli = ship.hp_milli.max(1);
    }

    // Station a prize Marine guard detachment from carrier ships onto the captured hull (0 person drift!)
    let avail_att_marines: i64 = carrier_ships
        .iter()
        .map(|sid| count_ship_role_persons(world, sid, ShipCohortRole::Marine))
        .sum();
    let guard_detachment = (avail_att_marines / 5).clamp(0, 5_000);
    if guard_detachment > 0 {
        transfer_prize_marine_guard_detachment(world, carrier_ships, target_sid, guard_detachment);
    }

    // Clear any stale LimpHome route pointing to the ship's former owner's dockyard
    if let Some(dmg) = world.assets.ship_damage_profiles.get_mut(target_sid) {
        dmg.limp_home = None;
    }

    // Sync space-city owner account memo if present
    if let Some(city) = world.assets.space_cities.get_mut(target_sid) {
        city.last_owner_account = Some(AccountId::Polity(camp.attacker_polity.clone()));
    }

    let chronicle_entry = format!(
        "{} · 【跳帮夺舰】{att_pol_name}陆战队历经 {} 日走廊巷战攻占中央舰桥与聚变反应堆核心，自 {def_pol_name} 手中整舰俘获「{ship_name}」（收容战俘 {prisoners_taken} 人，平民伤亡 {} 人；需重新委派本国舰员方可开火操舰） {FOREIGN_PRIZE_TAG_PREFIX}{}]",
        world.clock.format_date(),
        camp.days_elapsed,
        camp.defender_civilian_casualties_total,
        camp.defender_polity
    );
    world
        .assets
        .ship_chronicles
        .entry(target_sid.clone())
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
            let default_ask = compute_suggested_ransom_price(total_prisoners);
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

#[inline]
pub fn compute_suggested_ransom_price(prisoner_persons: i64) -> Milli {
    if prisoner_persons <= 0 {
        return Milli::ZERO;
    }
    // Pure-integer tiered valuation: ~60 Cr base + 12 milli-Cr per prisoner, capped at 2,400 Cr
    let raw = (60_000i128 + (prisoner_persons as i128) * 12).clamp(60_000, 2_400_000) as i64;
    Milli(raw)
}

// ============================= 9. Command 3: ReverseEngineerCapturedShip =============================

fn extract_captured_foreign_source(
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

fn is_already_reverse_engineered(world: &WorldV2, ship_id: &str) -> bool {
    world
        .assets
        .ship_chronicles
        .get(ship_id)
        .is_some_and(|entries| entries.iter().any(|e| e.contains(REVERSE_ENGINEERED_MARKER)))
}

fn is_ship_docked_at_friendly_starport(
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

    let base_work_gain = match topo.chassis {
        BlockChassisTier::Small => Milli::from_int(110),
        BlockChassisTier::Medium => Milli::from_int(195),
        BlockChassisTier::Capital => Milli::from_int(320),
        BlockChassisTier::Titan => Milli::from_int(560),
    };
    let secondary_work_gain = Milli((base_work_gain.raw() * 65) / 100);
    let precision_gain_bp: u32 = match topo.chassis {
        BlockChassisTier::Small => 450,
        BlockChassisTier::Medium => 750,
        BlockChassisTier::Capital => 1_250,
        BlockChassisTier::Titan => 1_900,
    };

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
                12_500
            } else {
                10_000
            };
            let eff_gain = gain.mul_bp(bonus_mult_bp);
            entry.progress += eff_gain;
            while entry.own_gen < 5 {
                let req = frontier_work_required(entry.own_gen);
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
                law.fit_precision_bp = (law.fit_precision_bp + precision_gain_bp).min(9_800);
            }
        }
        for fam in [
            MaterialFamily::Superalloy,
            MaterialFamily::Nanocomposite,
            MaterialFamily::MetamaterialArmor,
        ] {
            if let Some(mat) = corp.science.materials.get_mut(&fam) {
                mat.characterization_bp = (mat.characterization_bp + precision_gain_bp).min(9_800);
            }
        }
        for proj in &mut corp.rd_projects {
            if !proj.completed {
                proj.progress += Milli::from_int(match hull_class {
                    HullClass::Battleship => 45,
                    HullClass::Cruiser | HullClass::Destroyer => 25,
                    _ => 12,
                });
                if proj.progress >= proj.work_required {
                    proj.completed = true;
                    proj.assigned_teams = 0;
                    corp.unlocked_tags.insert(proj.unlock_tag.clone());
                }
            }
        }
        sync_science_unlocked_tags(corp);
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

// ============================= 10. Projection Builders for Web UI & CLI =============================

fn build_view_cutaway_cells(
    topo: &ResolvedShipTopology,
    camp: Option<&ShipBoardingCampaign>,
) -> Vec<ViewCutawayCell> {
    let active_def_barracks: Vec<u8> = topo
        .cells
        .iter()
        .filter(|c| {
            c.fitout == Some(FitOutKind::HeavyMarineBarracks)
                && !camp.is_some_and(|cm| cm.seized_cells.contains(&c.coord.cell_id))
        })
        .map(|c| c.coord.cell_id)
        .collect();

    topo.cells
        .iter()
        .map(|c| {
            let cid = c.coord.cell_id;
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
            } else {
                camp.and_then(|cm| cm.cell_progress_bp.get(&cid).copied())
                    .unwrap_or(0)
            };
            let is_bridge = topo.bridge_cells.contains(&cid);
            let is_reactor = topo.reactor_cells.contains(&cid);
            let is_strongpoint = matches!(c.shell, Some(HullShellKind::HoneycombCellDeck))
                || c.fitout == Some(FitOutKind::HeavyMarineBarracks);
            let is_hospital = c.fitout == Some(FitOutKind::FieldHospitalBioLab);
            let is_depressurized = camp.is_some_and(|cm| cm.depressurized_cells.contains(&cid));
            let is_breach_entry = camp.is_some_and(|cm| cm.entry_breach_cells.contains(&cid));

            let visual_role = if is_seized {
                "attacker_seized"
            } else if is_contested {
                "contested_frontline"
            } else if is_bridge || is_reactor {
                "objective_core"
            } else if is_strongpoint {
                "defender_strongpoint"
            } else if is_depressurized {
                "depressurized_open_bay"
            } else if c.shell.is_none() {
                "empty_corridor"
            } else {
                "normal_deck"
            }
            .to_string();

            let adj_barracks = topo.adj[cid as usize]
                .iter()
                .any(|nb| active_def_barracks.contains(nb));
            let eff_adv = if adj_barracks {
                (c.advance_rate_bp * 85) / 100
            } else {
                c.advance_rate_bp
            };
            let eff_def = c.defender_combat_mult_bp + if adj_barracks { 2_000 } else { 0 };

            let (shell_kind, shell_label_zh) = match c.shell {
                Some(sh) => (
                    serde_json::to_value(sh)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "deck".to_string()),
                    sh.label_zh().to_string(),
                ),
                None => ("empty_corridor".to_string(), "无防护骨架走廊".to_string()),
            };
            let (fitout_kind, fitout_label_zh) = match c.fitout {
                Some(fo) => (
                    serde_json::to_value(fo)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "none".to_string()),
                    fo.label_zh().to_string(),
                ),
                None => ("empty_corridor".to_string(), "贯通空走廊 (2.2x秒过)".to_string()),
            };

            ViewCutawayCell {
                cell_id: cid,
                row: c.coord.row,
                col: c.coord.col,
                z_layer: c.coord.z_layer,
                is_deep_core: c.coord.is_deep_core,
                is_exterior_perimeter: c.coord.is_exterior_perimeter,
                coord_label_zh: c.coord.label_zh.clone(),
                shell_kind,
                shell_label_zh,
                fitout_kind,
                fitout_label_zh,
                is_empty_corridor: c.shell.is_none(),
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
            }
        })
        .collect()
}

pub fn project_ship_boarding_campaign(
    world: &WorldV2,
    ship_id: &str,
) -> Option<ViewBoardingCampaign> {
    let camp = world.assets.active_boardings.get(ship_id)?;
    let topo = build_ship_topology(world, ship_id)?;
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

    let (att_marines, _, att_has_hosp) = fleet_marine_and_shuttle_stats(
        world,
        &camp.attacker_polity,
        &camp.attacker_fleet_id,
        &camp.system_id,
    );
    let def_marines = count_ship_role_persons(world, ship_id, ShipCohortRole::Marine);
    let def_crew = count_ship_role_persons(world, ship_id, ShipCohortRole::NavalCrew);
    let def_civ = count_ship_role_persons(world, ship_id, ShipCohortRole::Civilian)
        + count_ship_role_persons(world, ship_id, ShipCohortRole::Passenger);
    let def_has_hosp = topo.cells.iter().any(|c| {
        c.fitout == Some(FitOutKind::FieldHospitalBioLab)
            && !camp.seized_cells.contains(&c.coord.cell_id)
    });

    let bridge_captured = !camp.bridge_objective_cells.is_empty()
        && camp
            .bridge_objective_cells
            .iter()
            .all(|c| camp.seized_cells.contains(c));
    let reactor_captured = !camp.reactor_objective_cells.is_empty()
        && camp
            .reactor_objective_cells
            .iter()
            .all(|c| camp.seized_cells.contains(c));

    let cells = build_view_cutaway_cells(&topo, Some(camp));
    let chassis_tier = serde_json::to_value(topo.chassis)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "capital".to_string());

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
        total_cells: topo.chassis.cell_count(),
        seized_cell_count: camp.seized_cells.len() as u8,
        contested_cell_count: camp.contested_cells.len() as u8,
        bridge_captured,
        reactor_captured,
        chassis_tier,
        chassis_label_zh: topo.chassis.label_zh().to_string(),
        grid_rows: topo.chassis.grid_rows(),
        grid_cols: topo.chassis.grid_cols(),
        has_deep_core: topo.chassis.has_deep_core(),
        cells,
        edges: topo.edges,
        recent_corridor_events: camp.recent_corridor_events.clone(),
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

pub fn project_ship_cutaway_summary(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Option<ViewShipCutawaySummary> {
    let ship = world.assets.ships.get(ship_id)?;
    let topo = build_ship_topology(world, ship_id)?;
    let camp = world.assets.active_boardings.get(ship_id);
    let cells = build_view_cutaway_cells(&topo, camp);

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

    let chassis_tier = serde_json::to_value(topo.chassis)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "capital".to_string());

    Some(ViewShipCutawaySummary {
        ship_id: ship.id.clone(),
        ship_name: ship.name.clone(),
        chassis_tier,
        chassis_label_zh: topo.chassis.label_zh().to_string(),
        dynamic_class_name: topo.eval.dynamic_class_name.clone(),
        grid_rows: topo.chassis.grid_rows(),
        grid_cols: topo.chassis.grid_cols(),
        has_deep_core: topo.chassis.has_deep_core(),
        keel_integrity_bp,
        keel_integrity_pct: ((keel_integrity_bp as u32) / 100).min(100) as u8,
        structural_max_util_bp: topo.eval.structural.max_edge_util_bp,
        launch_safe: topo.eval.structural.launch_safe,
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
        suggested_ransom_price: compute_suggested_ransom_price(pri_cnt),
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
/// `attacker_polity` or `defender_polity`, or `Seat::System`).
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
            if is_system
                || camp.attacker_polity == viewer_polity_id
                || camp.defender_polity == viewer_polity_id
            {
                project_ship_boarding_campaign(world, sid)
            } else {
                None
            }
        })
        .collect()
}

/// Project actionable boarding assault targets in active war zones for `viewer_polity_id`.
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
            if def_pid == viewer_polity_id
                || crate::v2::wild_factions::is_non_civilized_polity(&def_pid)
                || !polities_at_war(world, viewer_polity_id, &def_pid)
            {
                continue;
            }
            let Some(reason) = check_target_compromised_for_boarding(world, sid) else {
                continue;
            };
            let def_name = world
                .polities
                .get(&def_pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| def_pid.clone());
            let hp_pct = (((ship.hp_milli as i128) * 100) / (ship.specs.max_hp_milli.max(1) as i128))
                .clamp(0, 100) as u8;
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
            });
        }
    }
    out
}

// ============================= 11. Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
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
        for d in 1..=20 {
            if let Some(camp) = w_open.assets.active_boardings.get("ship_open_target") {
                open_att_casualties = camp.attacker_casualties_total;
            }
            let notes = step_boarding_combat_day(&mut w_open).unwrap();
            verify_all_ship_cohorts_conserved(&w_open).unwrap();
            w_open.ledger.verify_invariants().unwrap();
            if notes.iter().any(|n| n.contains("【跳帮夺舰】")) {
                open_days_to_fall = d;
                break;
            }
        }
        assert!(
            open_days_to_fall > 0 && open_days_to_fall <= 6,
            "OpenMegaBay Capital ship should fall rapidly within <= 6 days, took {open_days_to_fall}"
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
        assert!(r_rev.message.contains("【逆向工程完成】"));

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
}
