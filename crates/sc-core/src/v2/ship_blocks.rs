//! Phase 1 Macro-Block `HullShell × FitOut` LEGO Ship Designer,
//! Layer-3 Pure-Integer `StructuralGraph` Operator (`i128`), 3-Option Fix Advisor,
//! and Data + Lua Gameplay Synthesis Host (`data/v2/shipbuilding/macro_blocks_and_presets.json`
//! + `scripts/v2/shipbuilding/macro_block_eval.lua`).
//!
//! Strict engineering invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp` / `isqrt`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`).
//! - Zero money creation; all in-port `FitOut` refits settle strictly via JIT procurement + `world.ledger`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::types::{
    AccountId, BlueprintSlotInstallV2, BlueprintV2, ComponentCategory, ComponentDevStage,
    CorpState, FrozenShipSpecs, HullClass, JitProcurementChannel, LocationId, MaterialFamily,
    OwnerId, Seat, WorldV2, YardScale,
};
use crate::v2::vic3_economy;

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn default_span_one() -> u8 {
    1
}

fn default_process_std() -> String {
    "proc_standard".to_string()
}

fn default_material_superalloy() -> MaterialFamily {
    MaterialFamily::Superalloy
}

fn hull_class_as_str(hc: HullClass) -> &'static str {
    match hc {
        HullClass::Corvette => "corvette",
        HullClass::Destroyer => "destroyer",
        HullClass::Cruiser => "cruiser",
        HullClass::Battleship => "battleship",
        HullClass::Freighter => "freighter",
        HullClass::Mining => "mining",
        HullClass::Colony => "colony",
        HullClass::Survey => "survey",
    }
}

fn parse_hull_class(s: &str) -> Option<HullClass> {
    match s {
        "corvette" => Some(HullClass::Corvette),
        "destroyer" => Some(HullClass::Destroyer),
        "cruiser" => Some(HullClass::Cruiser),
        "battleship" => Some(HullClass::Battleship),
        "freighter" => Some(HullClass::Freighter),
        "mining" => Some(HullClass::Mining),
        "colony" => Some(HullClass::Colony),
        "survey" => Some(HullClass::Survey),
        _ => None,
    }
}

fn parse_yard_scale(s: &str) -> YardScale {
    match s {
        "small" => YardScale::Small,
        "medium" => YardScale::Medium,
        _ => YardScale::Capital,
    }
}

fn parse_material_family(s: &str) -> MaterialFamily {
    serde_json::from_value(Value::String(s.to_string())).unwrap_or(MaterialFamily::Superalloy)
}

// ============================= 1. Universal Macro-Block Chassis =============================

/// Universal macro-block chassis scale (eliminating rigid ship-role templates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockChassisTier {
    /// `2 × 3` (Longitudinal × Port/Spine/Starboard) = `6` cells.
    #[default]
    Small,
    /// `3 × 3` = `9` cells.
    Medium,
    /// `4 × 3` = `12` cells (carries `150k–500k` persons when fitted with habitat decks).
    Capital,
    /// `5 × 3 + DeepCore` = `16` cells, built across `6` serial megadock sections (`1.5M–5M+` persons).
    Titan,
}

impl BlockChassisTier {
    pub const ALL: [Self; 4] = [Self::Small, Self::Medium, Self::Capital, Self::Titan];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Capital => "capital",
            Self::Titan => "titan",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "capital" => Some(Self::Capital),
            "titan" => Some(Self::Titan),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/{field}",
            self.as_str()
        )
    }

    pub fn grid_rows_with_data(self, data: &CompiledV2Data) -> u8 {
        read_chassis_static(data, self, |s| s.grid_rows)
    }

    pub fn rows_with_data(self, data: &CompiledV2Data) -> u8 {
        self.grid_rows_with_data(data)
    }

    pub fn grid_rows(self) -> u8 {
        self.grid_rows_with_data(CompiledV2Data::official_base_static())
    }

    pub fn grid_cols_with_data(self, data: &CompiledV2Data) -> u8 {
        read_chassis_static(data, self, |s| s.grid_cols)
    }

    pub fn grid_cols(self) -> u8 {
        self.grid_cols_with_data(CompiledV2Data::official_base_static())
    }

    pub fn has_deep_core_with_data(self, data: &CompiledV2Data) -> bool {
        read_chassis_static(data, self, |s| s.has_deep_core)
    }

    pub fn has_deep_core(self) -> bool {
        self.has_deep_core_with_data(CompiledV2Data::official_base_static())
    }

    pub fn cell_count_with_data(self, data: &CompiledV2Data) -> u8 {
        read_chassis_static(data, self, |s| s.cell_count)
    }

    pub fn cell_count(self) -> u8 {
        self.cell_count_with_data(CompiledV2Data::official_base_static())
    }

    pub fn megadock_sections_with_data(self, data: &CompiledV2Data) -> u8 {
        read_chassis_static(data, self, |s| s.megadock_sections)
    }

    pub fn megadock_sections(self) -> u8 {
        self.megadock_sections_with_data(CompiledV2Data::official_base_static())
    }

    pub fn yard_scale_with_data(self, data: &CompiledV2Data) -> YardScale {
        read_chassis_static(data, self, |s| s.yard_scale)
    }

    pub fn yard_scale(self) -> YardScale {
        self.yard_scale_with_data(CompiledV2Data::official_base_static())
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    /// Structural & payload mass multiplier per macro-block cell (in integer units).
    pub fn mass_scale_with_data(self, data: &CompiledV2Data) -> i128 {
        read_chassis_static(data, self, |s| s.mass_scale)
    }

    pub fn mass_scale(self) -> i128 {
        self.mass_scale_with_data(CompiledV2Data::official_base_static())
    }

    /// Characteristic cell center-to-center spacing in meters (`i128`).
    pub fn cell_span_meters_with_data(self, data: &CompiledV2Data) -> i128 {
        read_chassis_static(data, self, |s| s.cell_span_meters)
    }

    pub fn cell_span_meters(self) -> i128 {
        self.cell_span_meters_with_data(CompiledV2Data::official_base_static())
    }

    /// Natural-person capacity per `1×1` `CivilianHabitatCity` grid cell (`1k` quantum).
    pub fn habitat_persons_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        read_chassis_static(data, self, |s| s.habitat_persons_per_cell)
    }

    pub fn habitat_persons_per_cell(self) -> i64 {
        self.habitat_persons_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Embarked marine capacity per `1×1` `HeavyMarineBarracks` grid cell (`1k` military quantum).
    pub fn marine_persons_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        read_chassis_static(data, self, |s| s.marine_persons_per_cell)
    }

    pub fn marine_persons_per_cell(self) -> i64 {
        self.marine_persons_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Watch-crew staffing baseline per occupied `1×1` operational grid cell.
    pub fn watch_crew_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        read_chassis_static(data, self, |s| s.watch_crew_per_cell)
    }

    pub fn watch_crew_per_cell(self) -> i64 {
        self.watch_crew_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Compatibility aggregate watch crew derived directly from per-cell staffing (`cell_count / 2` active cells).
    pub fn base_watch_crew_with_data(self, data: &CompiledV2Data) -> u32 {
        let (watch_per_cell, cell_count) =
            read_chassis_static(data, self, |s| (s.watch_crew_per_cell, s.cell_count));
        let raw = watch_per_cell * (i64::from(cell_count).max(2) / 2);
        (((raw + 500) / 1_000).max(1) * 1_000) as u32
    }

    pub fn base_watch_crew(self) -> u32 {
        self.base_watch_crew_with_data(CompiledV2Data::official_base_static())
    }
}

/// Authoritative cell coordinate metadata projected to Web UI & CLI (zero JS geometry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroCellCoordDef {
    pub cell_id: u8,
    pub row: u8,
    pub col: u8,
    pub z_layer: i8,
    pub label_zh: String,
    pub is_deep_core: bool,
    pub is_spine: bool,
    pub is_bow_row: bool,
    pub is_stern_row: bool,
    pub is_exterior_perimeter: bool,
}

#[inline]
fn chassis_cache_index(chassis: BlockChassisTier) -> usize {
    match chassis {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

#[derive(Debug, Clone)]
struct CachedChassis2DStatic {
    grid_rows: u8,
    grid_cols: u8,
    has_deep_core: bool,
    cell_count: u8,
    megadock_sections: u8,
    yard_scale: YardScale,
    mass_scale: i128,
    cell_span_meters: i128,
    habitat_persons_per_cell: i64,
    marine_persons_per_cell: i64,
    watch_crew_per_cell: i64,
    deep_core_cell_id: u8,
    cell_catalog: Vec<MacroCellCoordDef>,
    structural_edges: Vec<(u8, u8)>,
}

impl CachedChassis2DStatic {
    fn build(data: &CompiledV2Data, chassis: BlockChassisTier) -> Self {
        let grid_rows = data.u16_at(&chassis.ptr("grid_rows"), 2).max(1) as u8;
        let grid_cols = data.u16_at(&chassis.ptr("grid_cols"), 3).max(1) as u8;
        let has_deep_core = data.bool_at(&chassis.ptr("has_deep_core"), false);
        let cell_count = data.u16_at(&chassis.ptr("cell_count"), 6).max(1) as u8;
        let megadock_sections = data.u16_at(&chassis.ptr("megadock_sections"), 1).max(1) as u8;
        let yard_scale = parse_yard_scale(data.str_at(&chassis.ptr("yard_scale"), "capital"));
        let mass_scale = i128::from(data.i64_at(&chassis.ptr("mass_scale"), 1)).max(1);
        let cell_span_meters = i128::from(data.i64_at(&chassis.ptr("cell_span_meters"), 40)).max(1);
        let habitat_persons_per_cell = data.i64_at(&chassis.ptr("habitat_persons_per_cell"), 1_000);
        let marine_persons_per_cell = data.i64_at(&chassis.ptr("marine_persons_per_cell"), 1_000);
        let watch_crew_per_cell = data.i64_at(&chassis.ptr("watch_crew_per_cell"), 500);
        let deep_core_cell_id = data.u16_at(&chassis.ptr("deep_core_cell_id"), 15) as u8;

        let spine_col = grid_cols / 2;
        let col_labels: Vec<&str> = data
            .section("/shipbuilding/hull_topologies/svg_canvas/col_labels_zh")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let bow_lbl = data.str_at("/shipbuilding/hull_topologies/svg_canvas/bow_label_zh", "舰首");
        let stern_lbl =
            data.str_at("/shipbuilding/hull_topologies/svg_canvas/stern_label_zh", "舰尾");
        let mid_prefix =
            data.str_at("/shipbuilding/hull_topologies/svg_canvas/mid_prefix_zh", "中段");

        let mut cell_catalog = Vec::with_capacity(cell_count as usize);
        for r in 0..grid_rows {
            for c in 0..grid_cols {
                let cid = r * grid_cols + c;
                let col_lbl = col_labels
                    .get(c as usize)
                    .copied()
                    .unwrap_or_else(|| col_labels.last().copied().unwrap_or(""));
                let row_lbl = if r == 0 {
                    bow_lbl.to_string()
                } else if r + 1 == grid_rows {
                    stern_lbl.to_string()
                } else {
                    format!("{mid_prefix}{r}")
                };
                cell_catalog.push(MacroCellCoordDef {
                    cell_id: cid,
                    row: r,
                    col: c,
                    z_layer: 0,
                    label_zh: format!("{row_lbl}·{col_lbl} (#{cid})"),
                    is_deep_core: false,
                    is_spine: c == spine_col,
                    is_bow_row: r == 0,
                    is_stern_row: r + 1 == grid_rows,
                    is_exterior_perimeter: c == 0
                        || c + 1 == grid_cols
                        || r == 0
                        || r + 1 == grid_rows,
                });
            }
        }
        if has_deep_core {
            let base_ptr = format!(
                "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}",
                chassis.as_str()
            );
            let dc_r = data.u16_at(&format!("{base_ptr}/deep_core_row"), 2) as u8;
            let dc_c = data.u16_at(&format!("{base_ptr}/deep_core_col"), 1) as u8;
            let dc_z = data.i64_at(&format!("{base_ptr}/deep_core_z"), -1) as i8;
            let dc_lbl = data.str_at(
                &format!("{base_ptr}/deep_core_label_zh"),
                "深层主龙骨核心井 (#15)",
            );
            cell_catalog.push(MacroCellCoordDef {
                cell_id: deep_core_cell_id,
                row: dc_r,
                col: dc_c,
                z_layer: dc_z,
                label_zh: dc_lbl.to_string(),
                is_deep_core: true,
                is_spine: dc_c == spine_col,
                is_bow_row: false,
                is_stern_row: false,
                is_exterior_perimeter: false,
            });
        }

        let mut edges = BTreeSet::new();
        for r in 0..grid_rows {
            for c in 0..grid_cols {
                let u = r * grid_cols + c;
                if c + 1 < grid_cols {
                    edges.insert((u, u + 1));
                }
                if r + 1 < grid_rows {
                    edges.insert((u, u + grid_cols));
                }
            }
        }
        if has_deep_core {
            let base_ptr = format!(
                "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}",
                chassis.as_str()
            );
            if let Some(arr) = data
                .section(&format!("{base_ptr}/deep_core_neighbors"))
                .and_then(Value::as_array)
            {
                for item in arr {
                    if let Some(nb_i) = item.as_i64() {
                        let nb = nb_i as u8;
                        if nb != deep_core_cell_id {
                            let pair = if nb < deep_core_cell_id {
                                (nb, deep_core_cell_id)
                            } else {
                                (deep_core_cell_id, nb)
                            };
                            edges.insert(pair);
                        }
                    }
                }
            }
        }
        let structural_edges: Vec<(u8, u8)> = edges.into_iter().collect();

        Self {
            grid_rows,
            grid_cols,
            has_deep_core,
            cell_count,
            megadock_sections,
            yard_scale,
            mass_scale,
            cell_span_meters,
            habitat_persons_per_cell,
            marine_persons_per_cell,
            watch_crew_per_cell,
            deep_core_cell_id,
            cell_catalog,
            structural_edges,
        }
    }
}

#[derive(Debug, Clone)]
struct CachedShipBlocksBundle {
    chassis: [CachedChassis2DStatic; 4],
}

impl CachedShipBlocksBundle {
    fn build(data: &CompiledV2Data) -> Self {
        Self {
            chassis: std::array::from_fn(|i| {
                CachedChassis2DStatic::build(data, BlockChassisTier::ALL[i])
            }),
        }
    }
}

thread_local! {
    /// Deterministic per-thread 2D chassis static catalog/edges/scalars cache keyed by `data.bundle_hash` (max 4 bundles).
    static SHIP_BLOCKS_STATIC_CACHE: RefCell<BTreeMap<String, Arc<CachedShipBlocksBundle>>> =
        const { RefCell::new(BTreeMap::new()) };

    /// Deterministic per-thread 2D preset layout cache keyed by `data.bundle_hash` -> chassis -> preset (max 4 bundles).
    static PRESET_LAYOUT_CACHE: RefCell<
        BTreeMap<String, [BTreeMap<String, MacroBlockLayout>; 4]>,
    > = const { RefCell::new(BTreeMap::new()) };
}

fn cached_ship_blocks_bundle(data: &CompiledV2Data) -> Arc<CachedShipBlocksBundle> {
    if data.bundle_hash.is_empty() {
        return Arc::new(CachedShipBlocksBundle::build(data));
    }
    if let Some(hit) = SHIP_BLOCKS_STATIC_CACHE.with(|cell| {
        cell.borrow()
            .get(data.bundle_hash.as_str())
            .map(Arc::clone)
    }) {
        return hit;
    }
    let built = Arc::new(CachedShipBlocksBundle::build(data));
    SHIP_BLOCKS_STATIC_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(data.bundle_hash.as_str()) {
            if cache.len() >= 4 {
                if let Some(oldest) = cache.keys().next().cloned() {
                    cache.remove(&oldest);
                }
            }
            cache.insert(data.bundle_hash.clone(), Arc::clone(&built));
        }
    });
    built
}

#[inline]
fn read_chassis_static<R>(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    f: impl FnOnce(&CachedChassis2DStatic) -> R,
) -> R {
    let idx = chassis_cache_index(chassis);
    let mut f = Some(f);
    if !data.bundle_hash.is_empty() {
        if let Some(res) = SHIP_BLOCKS_STATIC_CACHE.with(|cell| {
            cell.borrow()
                .get(data.bundle_hash.as_str())
                .map(|b| (f.take().unwrap())(&b.chassis[idx]))
        }) {
            return res;
        }
    }
    let bundle = cached_ship_blocks_bundle(data);
    (f.take().unwrap())(&bundle.chassis[idx])
}

pub fn chassis_cell_catalog_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> Vec<MacroCellCoordDef> {
    read_chassis_static(data, chassis, |s| s.cell_catalog.clone())
}

pub fn chassis_cell_catalog(chassis: BlockChassisTier) -> Vec<MacroCellCoordDef> {
    chassis_cell_catalog_with_data(CompiledV2Data::official_base_static(), chassis)
}

/// Undirected structural adjacency edges `(u, v)` (`u < v`) for a chassis tier read from `data`.
pub fn chassis_structural_edges_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> Vec<(u8, u8)> {
    read_chassis_static(data, chassis, |s| s.structural_edges.clone())
}

pub fn chassis_structural_edges(chassis: BlockChassisTier) -> Vec<(u8, u8)> {
    chassis_structural_edges_with_data(CompiledV2Data::official_base_static(), chassis)
}

// ============================= 2. Layer 1 (`HullShell`) × Layer 2 (`FitOut`) =============================

/// Layer 1: Slow-build physical load-bearing structural bay (`HullShell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HullShellKind {
    OpenMegaBay,
    HoneycombCellDeck,
    ArmoredCitadelVault,
    ExteriorApertureBay,
    SternNozzleBay,
}

impl HullShellKind {
    pub const ALL: [Self; 5] = [
        Self::OpenMegaBay,
        Self::HoneycombCellDeck,
        Self::ArmoredCitadelVault,
        Self::ExteriorApertureBay,
        Self::SternNozzleBay,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenMegaBay => "open_mega_bay",
            Self::HoneycombCellDeck => "honeycomb_cell_deck",
            Self::ArmoredCitadelVault => "armored_citadel_vault",
            Self::ExteriorApertureBay => "exterior_aperture_bay",
            Self::SternNozzleBay => "stern_nozzle_bay",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "open_mega_bay" => Some(Self::OpenMegaBay),
            "honeycomb_cell_deck" => Some(Self::HoneycombCellDeck),
            "armored_citadel_vault" => Some(Self::ArmoredCitadelVault),
            "exterior_aperture_bay" => Some(Self::ExteriorApertureBay),
            "stern_nozzle_bay" => Some(Self::SternNozzleBay),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/macro_blocks_and_presets/hull_shells/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn summary_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("summary_zh"), "")
    }

    pub fn summary_zh(self) -> &'static str {
        self.summary_zh_with_data(CompiledV2Data::official_base_static())
    }
}

/// Thread-local cached pure-integer physics & compatibility tables for `HullShellKind`,
/// `FitOutKind`, and `KeelMaterialTier` keyed by `(data ptr, bundle_hash)`.
/// Eliminates hundreds of `format!()` + `fast_json_pointer` calls per macro-block layout evaluation!
#[derive(Clone, Copy)]
struct MacroBlockFastTable {
    shell_frame_mass: [i128; 5],
    shell_shear_stiff: [i128; 5],
    fitout_equip_mass: [i128; 16],
    fitout_payload_mass: [i128; 16],
    fitout_power_draw: [i64; 16],
    fitout_heat_gen: [i64; 16],
    fitout_shells_mask: [u8; 16],
    fitout_chassis_mask: [u8; 16],
    keel_cap_mult_bp: [i128; 3],
    keel_frame_mass_mult_bp: [i128; 3],
    keel_grav_damp_bp: [i128; 3],
}

#[inline]
fn shell_slot(s: HullShellKind) -> usize {
    match s {
        HullShellKind::OpenMegaBay => 0,
        HullShellKind::HoneycombCellDeck => 1,
        HullShellKind::ArmoredCitadelVault => 2,
        HullShellKind::ExteriorApertureBay => 3,
        HullShellKind::SternNozzleBay => 4,
    }
}

#[inline]
fn fitout_slot(f: FitOutKind) -> usize {
    match f {
        FitOutKind::BulkCargoRacks => 0,
        FitOutKind::ShipboardArmsFactory => 1,
        FitOutKind::ShipboardComponentWorkshop => 2,
        FitOutKind::StarCommercialPromenade => 3,
        FitOutKind::AssaultShuttleHangar => 4,
        FitOutKind::HeavyOreSolarRefinery => 5,
        FitOutKind::CivilianHabitatCity => 6,
        FitOutKind::HeavyMarineBarracks => 7,
        FitOutKind::FireControlSupercomputer => 8,
        FitOutKind::FieldHospitalBioLab => 9,
        FitOutKind::FusionReactorCore => 10,
        FitOutKind::ArmoredCommandBridge => 11,
        FitOutKind::HeavyTurretOrSpinalMount => 12,
        FitOutKind::PointDefenseArray => 13,
        FitOutKind::ThermalRadiatorWing => 14,
        FitOutKind::MagneticTorchEngine => 15,
    }
}

#[inline]
fn chassis_slot(c: BlockChassisTier) -> usize {
    match c {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

#[inline]
fn keel_slot(k: KeelMaterialTier) -> usize {
    match k {
        KeelMaterialTier::StandardSteel => 0,
        KeelMaterialTier::CarbonNanoKeel => 1,
        KeelMaterialTier::InertialGravityMesh => 2,
    }
}

fn build_macro_block_fast_table(data: &CompiledV2Data) -> MacroBlockFastTable {
    let mbp = data.section("/shipbuilding/macro_blocks_and_presets");
    let shells_sec = mbp.and_then(|m| m.get("hull_shells"));
    let fitouts_sec = mbp.and_then(|m| m.get("fitouts"));
    let keels_sec = mbp.and_then(|m| m.get("keel_materials"));

    let mut t = MacroBlockFastTable {
        shell_frame_mass: [24; 5],
        shell_shear_stiff: [44; 5],
        fitout_equip_mass: [0; 16],
        fitout_payload_mass: [0; 16],
        fitout_power_draw: [0; 16],
        fitout_heat_gen: [0; 16],
        fitout_shells_mask: [0; 16],
        fitout_chassis_mask: [0; 16],
        keel_cap_mult_bp: [10_000; 3],
        keel_frame_mass_mult_bp: [10_000; 3],
        keel_grav_damp_bp: [10_000; 3],
    };

    for sh in HullShellKind::ALL {
        let i = shell_slot(sh);
        if let Some(o) = shells_sec.and_then(|m| m.get(sh.as_str())) {
            t.shell_frame_mass[i] = i128::from(o.get("frame_mass_units").and_then(Value::as_i64).unwrap_or(24));
            t.shell_shear_stiff[i] = i128::from(o.get("shear_stiffness_units").and_then(Value::as_i64).unwrap_or(44));
        }
    }
    for fo in FitOutKind::ALL {
        let i = fitout_slot(fo);
        if let Some(o) = fitouts_sec.and_then(|m| m.get(fo.as_str())) {
            t.fitout_equip_mass[i] = i128::from(o.get("equip_dry_mass_units").and_then(Value::as_i64).unwrap_or(0));
            t.fitout_payload_mass[i] = i128::from(o.get("payload_mass_units").and_then(Value::as_i64).unwrap_or(0));
            t.fitout_power_draw[i] = o.get("power_draw_unit_milli").and_then(Value::as_i64).unwrap_or(0);
            t.fitout_heat_gen[i] = o.get("heat_gen_unit_milli").and_then(Value::as_i64).unwrap_or(0);
            if let Some(arr) = o.get("compatible_shells").and_then(Value::as_array) {
                let mut mask = 0u8;
                for v in arr {
                    if let Some(s) = v.as_str().and_then(HullShellKind::from_key) {
                        mask |= 1u8 << shell_slot(s);
                    }
                }
                t.fitout_shells_mask[i] = mask;
            }
            if let Some(arr) = o.get("allowed_chassis").and_then(Value::as_array) {
                let mut mask = 0u8;
                for v in arr {
                    if let Some(c) = v.as_str().and_then(BlockChassisTier::from_key) {
                        mask |= 1u8 << chassis_slot(c);
                    }
                }
                t.fitout_chassis_mask[i] = mask;
            }
        }
    }
    for km in KeelMaterialTier::ALL {
        let i = keel_slot(km);
        if let Some(o) = keels_sec.and_then(|m| m.get(km.as_str())) {
            t.keel_cap_mult_bp[i] = i128::from(o.get("capacity_mult_bp").and_then(Value::as_i64).unwrap_or(10_000));
            t.keel_frame_mass_mult_bp[i] = i128::from(o.get("frame_mass_mult_bp").and_then(Value::as_i64).unwrap_or(10_000));
            t.keel_grav_damp_bp[i] = i128::from(o.get("gravity_damping_bp").and_then(Value::as_i64).unwrap_or(10_000));
        }
    }
    t
}

#[inline]
fn macro_block_fast_table(data: &CompiledV2Data) -> MacroBlockFastTable {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(usize, String, MacroBlockFastTable)>> =
            const { std::cell::RefCell::new(None) };
    }
    let ptr_id = data as *const CompiledV2Data as usize;
    CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some((p, ref h, tbl)) = *guard {
            if p == ptr_id && h == &data.bundle_hash {
                return tbl;
            }
        }
        let tbl = build_macro_block_fast_table(data);
        *guard = Some((ptr_id, data.bundle_hash.clone(), tbl));
        tbl
    })
}

/// Base structural frame dry mass per cell (before chassis `mass_scale`).
impl HullShellKind {
    #[inline]
    pub fn frame_mass_units_with_data(self, data: &CompiledV2Data) -> i128 {
        macro_block_fast_table(data).shell_frame_mass[shell_slot(self)]
    }

    pub fn frame_mass_units(self) -> i128 {
        self.frame_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    /// Intrinsic structural shear stiffness per cell.
    #[inline]
    pub fn shear_stiffness_units_with_data(self, data: &CompiledV2Data) -> i128 {
        macro_block_fast_table(data).shell_shear_stiff[shell_slot(self)]
    }

    pub fn shear_stiffness_units(self) -> i128 {
        self.shear_stiffness_units_with_data(CompiledV2Data::official_base_static())
    }
}

/// Layer 2: Fast 5%–15% interior functional package (`FitOut`), swappable anytime in port without rebuilding `HullShell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitOutKind {
    // --- Compatible with OpenMegaBay ---
    BulkCargoRacks,
    ShipboardArmsFactory,
    ShipboardComponentWorkshop,
    StarCommercialPromenade,
    AssaultShuttleHangar,
    HeavyOreSolarRefinery,
    // --- Compatible with HoneycombCellDeck ---
    CivilianHabitatCity,
    HeavyMarineBarracks,
    FireControlSupercomputer,
    FieldHospitalBioLab,
    // --- Compatible with ArmoredCitadelVault / ExteriorApertureBay / SternNozzleBay ---
    FusionReactorCore,
    ArmoredCommandBridge,
    HeavyTurretOrSpinalMount,
    PointDefenseArray,
    ThermalRadiatorWing,
    MagneticTorchEngine,
}

static OFFICIAL_FITOUT_SHELLS: OnceLock<BTreeMap<FitOutKind, Vec<HullShellKind>>> = OnceLock::new();
static OFFICIAL_FITOUT_CHASSIS: OnceLock<BTreeMap<FitOutKind, Vec<BlockChassisTier>>> =
    OnceLock::new();

impl FitOutKind {
    pub const ALL: [Self; 16] = [
        Self::BulkCargoRacks,
        Self::ShipboardArmsFactory,
        Self::ShipboardComponentWorkshop,
        Self::StarCommercialPromenade,
        Self::AssaultShuttleHangar,
        Self::HeavyOreSolarRefinery,
        Self::CivilianHabitatCity,
        Self::HeavyMarineBarracks,
        Self::FireControlSupercomputer,
        Self::FieldHospitalBioLab,
        Self::FusionReactorCore,
        Self::ArmoredCommandBridge,
        Self::HeavyTurretOrSpinalMount,
        Self::PointDefenseArray,
        Self::ThermalRadiatorWing,
        Self::MagneticTorchEngine,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BulkCargoRacks => "bulk_cargo_racks",
            Self::ShipboardArmsFactory => "shipboard_arms_factory",
            Self::ShipboardComponentWorkshop => "shipboard_component_workshop",
            Self::StarCommercialPromenade => "star_commercial_promenade",
            Self::AssaultShuttleHangar => "assault_shuttle_hangar",
            Self::HeavyOreSolarRefinery => "heavy_ore_solar_refinery",
            Self::CivilianHabitatCity => "civilian_habitat_city",
            Self::HeavyMarineBarracks => "heavy_marine_barracks",
            Self::FireControlSupercomputer => "fire_control_supercomputer",
            Self::FieldHospitalBioLab => "field_hospital_bio_lab",
            Self::FusionReactorCore => "fusion_reactor_core",
            Self::ArmoredCommandBridge => "armored_command_bridge",
            Self::HeavyTurretOrSpinalMount => "heavy_turret_or_spinal_mount",
            Self::PointDefenseArray => "point_defense_array",
            Self::ThermalRadiatorWing => "thermal_radiator_wing",
            Self::MagneticTorchEngine => "magnetic_torch_engine",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "bulk_cargo_racks" => Some(Self::BulkCargoRacks),
            "shipboard_arms_factory" => Some(Self::ShipboardArmsFactory),
            "shipboard_component_workshop" => Some(Self::ShipboardComponentWorkshop),
            "star_commercial_promenade" => Some(Self::StarCommercialPromenade),
            "assault_shuttle_hangar" => Some(Self::AssaultShuttleHangar),
            "heavy_ore_solar_refinery" => Some(Self::HeavyOreSolarRefinery),
            "civilian_habitat_city" => Some(Self::CivilianHabitatCity),
            "heavy_marine_barracks" => Some(Self::HeavyMarineBarracks),
            "fire_control_supercomputer" => Some(Self::FireControlSupercomputer),
            "field_hospital_bio_lab" => Some(Self::FieldHospitalBioLab),
            "fusion_reactor_core" => Some(Self::FusionReactorCore),
            "armored_command_bridge" => Some(Self::ArmoredCommandBridge),
            "heavy_turret_or_spinal_mount" => Some(Self::HeavyTurretOrSpinalMount),
            "point_defense_array" => Some(Self::PointDefenseArray),
            "thermal_radiator_wing" => Some(Self::ThermalRadiatorWing),
            "magnetic_torch_engine" => Some(Self::MagneticTorchEngine),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/macro_blocks_and_presets/fitouts/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn compatible_shells_with_data(self, data: &CompiledV2Data) -> Vec<HullShellKind> {
        data.section(&self.ptr("compatible_shells"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(HullShellKind::from_key)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn compatible_shells(self) -> &'static [HullShellKind] {
        let map = OFFICIAL_FITOUT_SHELLS.get_or_init(|| {
            let data = CompiledV2Data::official_base_static();
            let mut m = BTreeMap::new();
            for fo in Self::ALL {
                m.insert(fo, fo.compatible_shells_with_data(data));
            }
            m
        });
        map.get(&self).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn allowed_chassis_tiers_with_data(self, data: &CompiledV2Data) -> Vec<BlockChassisTier> {
        data.section(&self.ptr("allowed_chassis"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(BlockChassisTier::from_key)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn allowed_chassis_tiers(self) -> &'static [BlockChassisTier] {
        let map = OFFICIAL_FITOUT_CHASSIS.get_or_init(|| {
            let data = CompiledV2Data::official_base_static();
            let mut m = BTreeMap::new();
            for fo in Self::ALL {
                m.insert(fo, fo.allowed_chassis_tiers_with_data(data));
            }
            m
        });
        map.get(&self).map(Vec::as_slice).unwrap_or(&[])
    }

    #[inline]
    pub fn is_chassis_compatible_with_data(
        self,
        data: &CompiledV2Data,
        chassis: BlockChassisTier,
    ) -> bool {
        (macro_block_fast_table(data).fitout_chassis_mask[fitout_slot(self)]
            & (1u8 << chassis_slot(chassis)))
            != 0
    }

    pub fn is_chassis_compatible(self, chassis: BlockChassisTier) -> bool {
        self.is_chassis_compatible_with_data(CompiledV2Data::official_base_static(), chassis)
    }

    #[inline]
    pub fn is_compatible_with_data(self, data: &CompiledV2Data, shell: HullShellKind) -> bool {
        (macro_block_fast_table(data).fitout_shells_mask[fitout_slot(self)]
            & (1u8 << shell_slot(shell)))
            != 0
    }

    pub fn is_compatible_with(self, shell: HullShellKind) -> bool {
        self.is_compatible_with_data(CompiledV2Data::official_base_static(), shell)
    }

    pub fn default_for_shell_with_data(data: &CompiledV2Data, shell: HullShellKind) -> Self {
        let ptr = format!(
            "/shipbuilding/macro_blocks_and_presets/hull_shells/{}/default_fitout",
            shell.as_str()
        );
        Self::from_key(data.str_at(&ptr, "bulk_cargo_racks")).unwrap_or(Self::BulkCargoRacks)
    }

    pub fn default_for_shell(shell: HullShellKind) -> Self {
        Self::default_for_shell_with_data(CompiledV2Data::official_base_static(), shell)
    }

    /// Equipment dry mass + full-load payload mass per cell (before chassis `mass_scale`).
    #[inline]
    pub fn equip_and_payload_mass_units_with_data(self, data: &CompiledV2Data) -> (i128, i128) {
        let t = macro_block_fast_table(data);
        let i = fitout_slot(self);
        (t.fitout_equip_mass[i], t.fitout_payload_mass[i])
    }

    pub fn equip_and_payload_mass_units(self) -> (i128, i128) {
        self.equip_and_payload_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    /// Base continuous reactor power draw per cell before chassis `mass_scale` (`Milli`).
    #[inline]
    pub fn base_power_draw_unit_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        macro_block_fast_table(data).fitout_power_draw[fitout_slot(self)]
    }

    pub fn base_power_draw_unit_milli(self) -> i64 {
        self.base_power_draw_unit_milli_with_data(CompiledV2Data::official_base_static())
    }

    /// Base waste-heat generation per cell before chassis `mass_scale` (`Milli`).
    #[inline]
    pub fn base_heat_gen_unit_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        macro_block_fast_table(data).fitout_heat_gen[fitout_slot(self)]
    }

    pub fn base_heat_gen_unit_milli(self) -> i64 {
        self.base_heat_gen_unit_milli_with_data(CompiledV2Data::official_base_static())
    }

    /// Base daily certified Layer-2 ship component fabrication progress per intact cell.
    pub fn daily_component_fab_base_milli_with_data(
        self,
        data: &CompiledV2Data,
        chassis: BlockChassisTier,
    ) -> i64 {
        match chassis {
            BlockChassisTier::Capital => {
                data.i64_at(&self.ptr("daily_component_fab_capital_milli"), 0)
            }
            BlockChassisTier::Titan => data.i64_at(&self.ptr("daily_component_fab_titan_milli"), 0),
            BlockChassisTier::Small | BlockChassisTier::Medium => 0,
        }
    }

    pub fn daily_component_fab_base_milli(self, chassis: BlockChassisTier) -> i64 {
        self.daily_component_fab_base_milli_with_data(
            CompiledV2Data::official_base_static(),
            chassis,
        )
    }
}

/// Keel structural material tier (Option ③ in the 3-Option Structural Fix Advisor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeelMaterialTier {
    #[default]
    StandardSteel,
    CarbonNanoKeel,
    InertialGravityMesh,
}

impl KeelMaterialTier {
    pub const ALL: [Self; 3] = [
        Self::StandardSteel,
        Self::CarbonNanoKeel,
        Self::InertialGravityMesh,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StandardSteel => "standard_steel",
            Self::CarbonNanoKeel => "carbon_nano_keel",
            Self::InertialGravityMesh => "inertial_gravity_mesh",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "standard_steel" => Some(Self::StandardSteel),
            "carbon_nano_keel" => Some(Self::CarbonNanoKeel),
            "inertial_gravity_mesh" => Some(Self::InertialGravityMesh),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/macro_blocks_and_presets/keel_materials/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    #[inline]
    pub fn capacity_mult_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        macro_block_fast_table(data).keel_cap_mult_bp[keel_slot(self)]
    }

    pub fn capacity_mult_bp(self) -> i128 {
        self.capacity_mult_bp_with_data(CompiledV2Data::official_base_static())
    }

    #[inline]
    pub fn frame_mass_mult_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        macro_block_fast_table(data).keel_frame_mass_mult_bp[keel_slot(self)]
    }

    pub fn frame_mass_mult_bp(self) -> i128 {
        self.frame_mass_mult_bp_with_data(CompiledV2Data::official_base_static())
    }

    #[inline]
    pub fn gravity_damping_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        macro_block_fast_table(data).keel_grav_damp_bp[keel_slot(self)]
    }

    pub fn gravity_damping_bp(self) -> i128 {
        self.gravity_damping_bp_with_data(CompiledV2Data::official_base_static())
    }
}

/// Single `1×1` or multi-cell (`1×2`, `2×1`, `2×2`) macro-block installed on the chassis grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroBlockPlacement {
    pub anchor_cell: u8,
    #[serde(default = "default_span_one")]
    pub span_rows: u8,
    #[serde(default = "default_span_one")]
    pub span_cols: u8,
    pub shell: HullShellKind,
    #[serde(default)]
    pub fitout: Option<FitOutKind>,
}

impl MacroBlockPlacement {
    pub fn covered_cells_with_data(
        &self,
        data: &CompiledV2Data,
        chassis: BlockChassisTier,
    ) -> Result<Vec<u8>, String> {
        let sr = self.span_rows.max(1);
        let sc = self.span_cols.max(1);
        let max_sr = data
            .hull_topologies
            .placement_rules
            .max_block_span_rows
            .max(1);
        let max_sc = data
            .hull_topologies
            .placement_rules
            .max_block_span_cols
            .max(1);
        if sr > max_sr || sc > max_sc {
            return Err(format!(
                "积木跨度 {}×{} 超出上限（仅支持 1×1, 1×2, 2×1, 2×2）",
                sr, sc
            ));
        }
        let (has_deep_core, dc_id, rows, cols, cell_count) =
            read_chassis_static(data, chassis, |s| {
                (
                    s.has_deep_core,
                    s.deep_core_cell_id,
                    s.grid_rows,
                    s.grid_cols,
                    s.cell_count,
                )
            });
        if has_deep_core && self.anchor_cell == dc_id {
            if sr != 1 || sc != 1 {
                return Err(format!("泰坦深层核心井 (#{dc_id}) 仅支持 1×1 独立舱段"));
            }
            return Ok(vec![dc_id]);
        }
        let grid_cells = rows * cols;
        if self.anchor_cell >= grid_cells {
            return Err(format!(
                "格子编号 #{} 超出 {:?} 底盘范围 (0..{})",
                self.anchor_cell, chassis, cell_count
            ));
        }
        let r0 = self.anchor_cell / cols;
        let c0 = self.anchor_cell % cols;
        if r0 + sr > rows || c0 + sc > cols {
            return Err(format!(
                "格子 #{} 处的 {}×{} 跨格积木越出船体边界",
                self.anchor_cell, sr, sc
            ));
        }
        let mut cells = Vec::with_capacity((sr * sc) as usize);
        for dr in 0..sr {
            for dc in 0..sc {
                cells.push((r0 + dr) * cols + (c0 + dc));
            }
        }
        Ok(cells)
    }

    pub fn covered_cells(&self, chassis: BlockChassisTier) -> Result<Vec<u8>, String> {
        self.covered_cells_with_data(CompiledV2Data::official_base_static(), chassis)
    }
}

/// Complete two-layer `HullShell × FitOut` macro-block ship layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroBlockLayout {
    #[serde(default)]
    pub chassis: BlockChassisTier,
    #[serde(default)]
    pub blocks: Vec<MacroBlockPlacement>,
    #[serde(default)]
    pub reinforce_steel_girders: bool,
    #[serde(default)]
    pub keel_material: KeelMaterialTier,
    #[serde(default = "default_material_superalloy")]
    pub material_family: MaterialFamily,
    #[serde(default = "default_process_std")]
    pub process_id: String,
    /// Optional explicit `HullClass` hint for Small/Medium multi-role mapping when compatible.
    #[serde(default)]
    pub preferred_hull_class: Option<HullClass>,
}

impl Default for MacroBlockLayout {
    fn default() -> Self {
        synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman")
    }
}

// ============================= 3. StructuralGraph, Thermal Links & Valuation Types =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeStressBand {
    /// `< 7000 bp`
    Green,
    /// `7000..9000 bp`
    Yellow,
    /// `9000..10000 bp`
    Orange,
    /// `> 10000 bp` — structural fracture risk blocking active launch!
    RedCrack,
}

impl EdgeStressBand {
    pub fn from_util_bp_with_data(data: &CompiledV2Data, util_bp: u32) -> Self {
        let red = data.i64_at(
            "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_red_crack_bp",
            10_000,
        ) as u32;
        let orange = data.i64_at(
            "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_orange_bp",
            9_000,
        ) as u32;
        let yellow = data.i64_at(
            "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_yellow_bp",
            7_000,
        ) as u32;
        if util_bp > red {
            Self::RedCrack
        } else if util_bp >= orange {
            Self::Orange
        } else if util_bp >= yellow {
            Self::Yellow
        } else {
            Self::Green
        }
    }

    pub fn from_util_bp(util_bp: u32) -> Self {
        Self::from_util_bp_with_data(CompiledV2Data::official_base_static(), util_bp)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralEdgeEval {
    pub from_cell: u8,
    pub to_cell: u8,
    pub stiffness: i64,
    pub load: i64,
    pub capacity: i64,
    pub util_bp: u32,
    pub band: EdgeStressBand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuralFixKind {
    FreeLayoutSwap,
    ReinforceSteelGirders,
    UpgradeKeelMaterial,
    ResolveWorkshopConstraint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralFixSuggestion {
    pub kind: StructuralFixKind,
    pub title_zh: String,
    pub detail_zh: String,
    pub cost_tag_zh: String,
    pub projected_max_util_bp: u32,
    pub swap_from_cell: Option<u8>,
    pub swap_to_cell: Option<u8>,
    pub add_honeycomb_cell: Option<u8>,
    pub set_reinforce_steel: Option<bool>,
    pub set_keel_material: Option<KeelMaterialTier>,
    #[serde(default)]
    pub cell_shell_overrides: BTreeMap<u8, HullShellKind>,
    #[serde(default)]
    pub cell_fitout_overrides: BTreeMap<u8, FitOutKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralGraphEval {
    pub edges: Vec<StructuralEdgeEval>,
    pub max_edge_util_bp: u32,
    pub worst_edge: Option<(u8, u8)>,
    pub launch_safe: bool,
    pub self_gravity_total_load: i64,
    pub thrust_bending_total_load: i64,
    pub fix_suggestions: Vec<StructuralFixSuggestion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjacencyLinkKind {
    GoldenDirectFeed,
    HabitatHeatDiscomfort,
    WasteHeatDistrictHeating,
    IndustrialFeedLoop,
}

impl AdjacencyLinkKind {
    fn from_key(k: &str) -> Self {
        match k {
            "habitat_heat_discomfort" => Self::HabitatHeatDiscomfort,
            "waste_heat_district_heating" => Self::WasteHeatDistrictHeating,
            "industrial_feed_loop" => Self::IndustrialFeedLoop,
            _ => Self::GoldenDirectFeed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThermalPowerLink {
    pub from_cell: u8,
    pub to_cell: u8,
    pub kind: AdjacencyLinkKind,
    pub effect_bp: i32,
    pub cookoff_warning: bool,
    pub note_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioSimReport {
    pub scenario_id: String,
    pub title_zh: String,
    pub score_bp: u32,
    pub survival_bp: u32,
    pub payload_or_dps_metric: i64,
    pub core_or_bridge_held: bool,
    pub breached_cells: Vec<u8>,
    pub depressurized_cells: Vec<u8>,
    pub highlights: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuyerQuoteBreakdown {
    pub buyer_id: String,
    pub buyer_name_zh: String,
    pub willingness_to_pay: Milli,
    pub estimated_build_cost: Milli,
    pub projected_margin_bp: i32,
    pub rating_bp: u32,
    pub verdict_zh: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerValuationQuotes {
    pub navy_quote: BuyerQuoteBreakdown,
    pub merchant_quote: BuyerQuoteBreakdown,
    pub voyager_quote: BuyerQuoteBreakdown,
}

/// Module-driven operational capability profile derived strictly from installed `FitOutKind`
/// & locked `HullShellKind` skeleton (with clean fallback to legacy `FrozenShipSpecs` for day-0 hulls).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipCapabilities {
    pub can_fight: bool,
    pub can_board: bool,
    pub can_haul: bool,
    pub can_mine: bool,
    pub can_colonize: bool,
    pub can_survey: bool,
    pub can_voyage_flagship: bool,
    pub skeleton_immutable: bool,
    pub role_tags_zh: Vec<String>,
}

/// Complete authoritative pure-integer evaluation of a `MacroBlockLayout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroBlockEvaluation {
    pub chassis: BlockChassisTier,
    pub mapped_hull_class: HullClass,
    pub yard_scale: YardScale,
    pub megadock_sections: u8,
    pub dynamic_class_name: String,
    pub role_archetype: String,
    #[serde(default)]
    pub capabilities: ShipCapabilities,
    pub empty_corridor_cells: Vec<u8>,
    pub population_capacity_persons: i64,
    pub civilian_capacity_persons: i64,
    pub marine_capacity_persons: i64,
    pub commercial_income_per_port_milli: i64,
    pub underway_ammo_repair_bp: u32,
    pub component_workshop_cells: u8,
    pub workshop_power_draw_milli: i64,
    pub workshop_heat_gen_milli: i64,
    pub workshop_industrial_mass_milli: i64,
    pub daily_component_fab_rating_milli: i64,
    // Constraint 1: StructuralGraph
    pub structural: StructuralGraphEval,
    // Constraint 2: Vacuum Kinematics
    pub cruise_speed_milli: i64,
    pub accel_milli: i64,
    pub loaded_accel_milli: i64,
    pub delta_v_milli: i64,
    pub exhaust_vel_milli: i64,
    pub single_hop_days: u32,
    pub max_full_load_hops: u32,
    pub angular_agility_bp: u32,
    pub trim_loss_bp: u32,
    pub trim_note_zh: Option<String>,
    // Constraint 3: Thermal & Power Adjacency
    pub power_gen_milli: i64,
    pub base_power_draw_milli: i64,
    pub weapon_power_draw_milli: i64,
    pub heat_diss_milli: i64,
    pub base_heat_gen_milli: i64,
    pub weapon_heat_gen_milli: i64,
    pub duty_cycle_bp: u32,
    pub cookoff_splash_cells: Vec<u8>,
    pub adjacency_links: Vec<ThermalPowerLink>,
    // Constraint 4: 3-Scenario Micro-Sims & Buyer Valuations
    pub frontline_battle_sim: ScenarioSimReport,
    pub pirate_boarding_sim: ScenarioSimReport,
    pub leviathan_escape_sim: ScenarioSimReport,
    pub customer_quotes: CustomerValuationQuotes,
    #[serde(default)]
    pub cost_efficiency_index_bp: u32,
    #[serde(default)]
    pub scale_breakthroughs: Vec<String>,
    pub synthesized_specs: FrozenShipSpecs,
}

// ============================= 4. Data-Driven 2D Preset Layout Synthesizer =============================

fn synthesize_preset_layout_uncached(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    preset: &str,
) -> MacroBlockLayout {
    let ch_key = chassis.as_str();
    let exact_ptr = format!(
        "/shipbuilding/macro_blocks_and_presets/presets_2d/{ch_key}/{preset}"
    );
    let def_ptr = format!("/shipbuilding/macro_blocks_and_presets/presets_2d/{ch_key}/default");
    let Some(node) = data.section(&exact_ptr).or_else(|| data.section(&def_ptr)) else {
        return MacroBlockLayout {
            chassis,
            blocks: Vec::new(),
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: default_process_std(),
            preferred_hull_class: None,
        };
    };

    if let Ok(mut parsed) = serde_json::from_value::<MacroBlockLayout>(node.clone()) {
        parsed.chassis = chassis;
        return parsed;
    }

    let mut blocks = Vec::new();
    if let Some(arr) = node.get("blocks").and_then(Value::as_array) {
        for item in arr {
            let anchor_cell = item.get("anchor_cell").and_then(Value::as_i64).unwrap_or(0) as u8;
            let span_rows = item.get("span_rows").and_then(Value::as_i64).unwrap_or(1) as u8;
            let span_cols = item.get("span_cols").and_then(Value::as_i64).unwrap_or(1) as u8;
            let Some(shell) = item
                .get("shell")
                .and_then(Value::as_str)
                .and_then(HullShellKind::from_key)
            else {
                continue;
            };
            let fitout = item
                .get("fitout")
                .and_then(Value::as_str)
                .and_then(FitOutKind::from_key);
            blocks.push(MacroBlockPlacement {
                anchor_cell,
                span_rows,
                span_cols,
                shell,
                fitout,
            });
        }
    }
    let reinforce_steel_girders = node
        .get("reinforce_steel_girders")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let keel_material = node
        .get("keel_material")
        .and_then(Value::as_str)
        .and_then(KeelMaterialTier::from_key)
        .unwrap_or(KeelMaterialTier::StandardSteel);
    let material_family = node
        .get("material_family")
        .and_then(Value::as_str)
        .map(parse_material_family)
        .unwrap_or(MaterialFamily::Superalloy);
    let process_id = node
        .get("process_id")
        .and_then(Value::as_str)
        .unwrap_or("proc_standard")
        .to_string();
    let preferred_hull_class = node
        .get("preferred_hull_class")
        .and_then(Value::as_str)
        .and_then(parse_hull_class);

    MacroBlockLayout {
        chassis,
        blocks,
        reinforce_steel_girders,
        keel_material,
        material_family,
        process_id,
        preferred_hull_class,
    }
}

/// Synthesize canonical starting `MacroBlockLayout` templates directly from `macro_blocks_and_presets.json`!
pub fn synthesize_preset_layout_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    preset: &str,
) -> MacroBlockLayout {
    if data.bundle_hash.is_empty() {
        return synthesize_preset_layout_uncached(data, chassis, preset);
    }
    let idx = chassis_cache_index(chassis);
    if let Some(hit) = PRESET_LAYOUT_CACHE.with(|cell| {
        cell.borrow()
            .get(data.bundle_hash.as_str())
            .and_then(|per_chassis| per_chassis[idx].get(preset))
            .cloned()
    }) {
        return hit;
    }
    let built = synthesize_preset_layout_uncached(data, chassis, preset);
    PRESET_LAYOUT_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(data.bundle_hash.as_str()) {
            if cache.len() >= 4 {
                if let Some(oldest) = cache.keys().next().cloned() {
                    cache.remove(&oldest);
                }
            }
            cache.insert(
                data.bundle_hash.clone(),
                [
                    BTreeMap::new(),
                    BTreeMap::new(),
                    BTreeMap::new(),
                    BTreeMap::new(),
                ],
            );
        }
        if let Some(per_chassis) = cache.get_mut(data.bundle_hash.as_str()) {
            let slot = &mut per_chassis[idx];
            if slot.len() < 64 {
                slot.insert(preset.to_string(), built.clone());
            }
        }
    });
    built
}

pub fn synthesize_preset_layout(chassis: BlockChassisTier, preset: &str) -> MacroBlockLayout {
    synthesize_preset_layout_with_data(CompiledV2Data::official_base_static(), chassis, preset)
}

/// Apply one of the 3 Rust-generated `StructuralFixSuggestion` items to a `MacroBlockLayout`.
pub fn apply_structural_fix_suggestion_with_data(
    data: &CompiledV2Data,
    layout: &MacroBlockLayout,
    fix: &StructuralFixSuggestion,
) -> MacroBlockLayout {
    let mut next = layout.clone();
    if let Some(reinf) = fix.set_reinforce_steel {
        next.reinforce_steel_girders = reinf;
    }
    if let Some(mat) = fix.set_keel_material {
        next.keel_material = mat;
    }
    for (&cid, &sh) in &fix.cell_shell_overrides {
        if let Some(b) = next.blocks.iter_mut().find(|b| {
            b.anchor_cell == cid
                || b.covered_cells_with_data(data, next.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
        }) {
            b.shell = sh;
        }
    }
    for (&cid, &fo) in &fix.cell_fitout_overrides {
        if let Some(b) = next.blocks.iter_mut().find(|b| {
            b.anchor_cell == cid
                || b.covered_cells_with_data(data, next.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
        }) {
            b.fitout = Some(fo);
        }
    }
    if let (Some(src_c), Some(dst_c)) = (fix.swap_from_cell, fix.swap_to_cell) {
        let src_idx = next
            .blocks
            .iter()
            .position(|b| b.anchor_cell == src_c && b.span_rows == 1 && b.span_cols == 1);
        let dst_idx = next
            .blocks
            .iter()
            .position(|b| b.anchor_cell == dst_c && b.span_rows == 1 && b.span_cols == 1);
        match (src_idx, dst_idx) {
            (Some(si), Some(di)) => {
                next.blocks[si].anchor_cell = dst_c;
                next.blocks[di].anchor_cell = src_c;
            }
            (Some(si), None) => {
                next.blocks[si].anchor_cell = dst_c;
            }
            _ => {}
        }
    } else if let Some(hc_cell) = fix.add_honeycomb_cell {
        let occupied: BTreeSet<u8> = next
            .blocks
            .iter()
            .flat_map(|b| {
                b.covered_cells_with_data(data, next.chassis)
                    .unwrap_or_default()
            })
            .collect();
        if !occupied.contains(&hc_cell) {
            next.blocks.push(MacroBlockPlacement {
                anchor_cell: hc_cell,
                span_rows: 1,
                span_cols: 1,
                shell: HullShellKind::HoneycombCellDeck,
                fitout: Some(FitOutKind::HeavyMarineBarracks),
            });
        } else if let Some(b) = next
            .blocks
            .iter_mut()
            .find(|b| b.anchor_cell == hc_cell && b.span_rows == 1 && b.span_cols == 1)
        {
            b.shell = HullShellKind::HoneycombCellDeck;
            if !b.fitout.is_some_and(|f| {
                f.is_compatible_with_data(data, HullShellKind::HoneycombCellDeck)
            }) {
                b.fitout = Some(FitOutKind::HeavyMarineBarracks);
            }
        }
    }
    next
}

pub fn apply_structural_fix_suggestion(
    layout: &MacroBlockLayout,
    fix: &StructuralFixSuggestion,
) -> MacroBlockLayout {
    apply_structural_fix_suggestion_with_data(
        CompiledV2Data::official_base_static(),
        layout,
        fix,
    )
}

// ============================= 5. Layer-3 2D StructuralGraph Operator + Lua Synthesis =============================

#[derive(Debug, Clone)]
struct CellResolved {
    coord: MacroCellCoordDef,
    block_idx: Option<usize>,
    shell: Option<HullShellKind>,
    fitout: Option<FitOutKind>,
    span_cells: u8,
    dry_mass_units: i128,
    wet_mass_units: i128,
    cantilever_equip_units: i128,
    stiffness_units: i128,
}

pub fn is_multi_cell_span_unlocked_with_data(
    data: &CompiledV2Data,
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
    span_rows: u8,
    span_cols: u8,
) -> bool {
    let area = span_rows.max(1) * span_cols.max(1);
    if area <= 1 {
        return true;
    }
    if area == 4 && chassis == BlockChassisTier::Small {
        return false;
    }
    let Some(c) = corp else {
        return true;
    };
    let span_2_min = data.u16_at(
        "/shipbuilding/macro_blocks_and_presets/structural_graph_params/span_2_min_char_bp",
        3_500,
    ) as u32;
    let span_4_min = data.u16_at(
        "/shipbuilding/macro_blocks_and_presets/structural_graph_params/span_4_min_char_bp",
        3_800,
    ) as u32;
    let max_char = c
        .science
        .materials
        .values()
        .map(|m| m.characterization_bp)
        .max()
        .unwrap_or(span_4_min);
    if area == 2 {
        max_char >= span_2_min || c.unlocked_tags.contains("macro_span_2")
    } else {
        max_char >= span_4_min || c.unlocked_tags.contains("macro_span_4")
    }
}

pub fn is_multi_cell_span_unlocked(
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
    span_rows: u8,
    span_cols: u8,
) -> bool {
    is_multi_cell_span_unlocked_with_data(
        CompiledV2Data::official_base_static(),
        corp,
        chassis,
        span_rows,
        span_cols,
    )
}

/// Layer-3 Rust operator: 2D Center of Mass, pairwise $O(N^2)$ softened self-gravity vector sum,
/// cantilever bending shear, and stiffness-proportional edge load distribution (`i128`).
fn compute_structural_graph_raw_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    cells: &[CellResolved],
    edges_topo: &[(u8, u8)],
    reinforce_steel_girders: bool,
    keel_material: KeelMaterialTier,
    raw_thrust_units: i128,
) -> (Vec<StructuralEdgeEval>, u32, Option<(u8, u8)>, i64, i64) {
    let n = cells.len();
    let mass_scale = chassis.mass_scale_with_data(data);
    let l_cell = chassis.cell_span_meters_with_data(data);
    let d_min_sq = l_cell * l_cell;
    let spine_col = i128::from(chassis.grid_cols_with_data(data) / 2);

    let sg = data.section("/shipbuilding/macro_blocks_and_presets/structural_graph_params");
    let sg_i = |k: &str, fb: i64| -> i128 {
        i128::from(sg.and_then(|m| m.get(k)).and_then(serde_json::Value::as_i64).unwrap_or(fb))
    };
    let grav_k = sg_i("grav_k_factor", 1_500);
    let accel_thrust_f = sg_i("accel_thrust_factor", 8_500);
    let accel_max_bp = sg_i("accel_factor_max_bp", 22_000);
    let axial_f = sg_i("axial_inertial_factor", 160);
    let cant_mass_f = sg_i("cantilever_mass_factor", 65);
    let cant_eq_f = sg_i("cantilever_equip_factor", 310);
    let girder_cap_cfg = sg_i("girder_cap_bp", 15_500);
    let spine_stiff_bon = sg_i("spine_keel_stiff_bonus", 48);
    let hc_direct_bon = sg_i("honeycomb_direct_stiff_bonus", 95);
    let hc_braced_bon = sg_i("honeycomb_braced_stiff_bonus", 84);
    let outer_open_pen = sg_i("outer_open_bay_penalty", 8);
    let min_outer_open_stiff = sg_i("min_outer_open_stiffness", 48);
    let edge_cap_f = sg_i("edge_cap_factor", 1_550);
    let wing_shear_f = sg_i("direct_wing_shear_factor", 260);

    let mut total_m: i128 = 0;
    let mut sum_mr: i128 = 0;
    for cell in cells {
        let m = cell.wet_mass_units * mass_scale;
        total_m += m;
        sum_mr += m * i128::from(cell.coord.row) * 1_000;
    }
    let cm_r_milli = if total_m > 0 { sum_mr / total_m } else { 1_000 };

    let grav_damp_bp = keel_material.gravity_damping_bp_with_data(data);
    let mut cell_grav_load = vec![0i128; n];
    let mut total_grav_load: i128 = 0;
    for i in 0..n {
        let mi = cells[i].wet_mass_units * mass_scale;
        for j in (i + 1)..n {
            let mj = cells[j].wet_mass_units * mass_scale;
            let dr = i128::from(cells[i].coord.row) - i128::from(cells[j].coord.row);
            let dc = i128::from(cells[i].coord.col) - i128::from(cells[j].coord.col);
            let dz = i128::from(cells[i].coord.z_layer) - i128::from(cells[j].coord.z_layer);
            let grid_d2 = (dr * dr + dc * dc + dz * dz).max(1);
            let phys_d2 = (grid_d2 * l_cell * l_cell).max(d_min_sq);
            let g_raw = (mi * mj * grav_k) / phys_d2;
            let g_ij = (g_raw * grav_damp_bp) / 10_000;
            cell_grav_load[i] += g_ij;
            cell_grav_load[j] += g_ij;
            total_grav_load += g_ij;
        }
    }

    let accel_factor_bp = if total_m > 0 {
        (10_000 + (raw_thrust_units * accel_thrust_f) / total_m).clamp(10_000, accel_max_bp)
    } else {
        10_000
    };
    let mut cell_bending_load = vec![0i128; n];
    let mut total_bending_load: i128 = 0;
    for i in 0..n {
        let mi = cells[i].wet_mass_units * mass_scale;
        let equip_m = cells[i].cantilever_equip_units * mass_scale;
        let arm_y = (i128::from(cells[i].coord.col) - spine_col).abs();
        let arm_r_milli = (i128::from(cells[i].coord.row) * 1_000 - cm_r_milli).abs();
        let axial_inertial = (mi * axial_f * accel_factor_bp) / 10_000;
        let transverse_cantilever =
            arm_y * ((mi * cant_mass_f + equip_m * cant_eq_f) * (1_000 + arm_r_milli / 5)) / 1_000;
        let b_load = axial_inertial + transverse_cantilever;
        cell_bending_load[i] = b_load;
        total_bending_load += b_load;
    }

    let mut adj_list: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v) in edges_topo {
        let ui = u as usize;
        let vi = v as usize;
        if ui < n && vi < n {
            adj_list[ui].push(vi);
            adj_list[vi].push(ui);
        }
    }

    let girder_cap_bp: i128 = if reinforce_steel_girders {
        girder_cap_cfg
    } else {
        10_000
    };
    let mat_cap_bp: i128 = keel_material.capacity_mult_bp_with_data(data);

    let mut edge_stiffness = Vec::with_capacity(edges_topo.len());
    let mut edge_capacity = Vec::with_capacity(edges_topo.len());
    let mut incident_stiff_sum = vec![0i128; n];

    for &(u, v) in edges_topo {
        let ui = u as usize;
        let vi = v as usize;
        let su = cells[ui].stiffness_units;
        let sv = cells[vi].stiffness_units;
        let mut ke = (su + sv) / 2;

        if cells[ui].coord.is_spine && cells[vi].coord.is_spine {
            ke += spine_stiff_bon;
        }
        if cells[ui].shell == Some(HullShellKind::HoneycombCellDeck)
            || cells[vi].shell == Some(HullShellKind::HoneycombCellDeck)
        {
            ke += hc_direct_bon;
        } else {
            let braced_by_honeycomb = adj_list[ui]
                .iter()
                .chain(adj_list[vi].iter())
                .any(|&nb| cells[nb].shell == Some(HullShellKind::HoneycombCellDeck));
            if braced_by_honeycomb {
                ke += hc_braced_bon;
            }
        }
        let has_outer_open_bay = (cells[ui].shell == Some(HullShellKind::OpenMegaBay)
            && !cells[ui].coord.is_spine)
            || (cells[vi].shell == Some(HullShellKind::OpenMegaBay) && !cells[vi].coord.is_spine);
        if has_outer_open_bay
            && cells[ui].shell != Some(HullShellKind::HoneycombCellDeck)
            && cells[vi].shell != Some(HullShellKind::HoneycombCellDeck)
        {
            ke = (ke - outer_open_pen).max(min_outer_open_stiff);
        }

        let base_cap = ke * mass_scale * edge_cap_f;
        let cap = (((base_cap * mat_cap_bp) / 10_000) * girder_cap_bp) / 10_000;

        edge_stiffness.push(ke);
        edge_capacity.push(cap.max(1));
        incident_stiff_sum[ui] += ke;
        incident_stiff_sum[vi] += ke;
    }

    let mut edge_loads = vec![0i128; edges_topo.len()];
    for (e_idx, &(u, v)) in edges_topo.iter().enumerate() {
        let ui = u as usize;
        let vi = v as usize;
        let ke = edge_stiffness[e_idx];
        let w_u = cell_grav_load[ui] + cell_bending_load[ui];
        let w_v = cell_grav_load[vi] + cell_bending_load[vi];
        let share_u = (w_u * ke) / incident_stiff_sum[ui].max(1);
        let share_v = (w_v * ke) / incident_stiff_sum[vi].max(1);
        let mut load_e = share_u + share_v;

        let is_horizontal = cells[ui].coord.row == cells[vi].coord.row
            && !cells[ui].coord.is_deep_core
            && !cells[vi].coord.is_deep_core;
        if is_horizontal {
            let outer_idx = if !cells[ui].coord.is_spine {
                Some(ui)
            } else if !cells[vi].coord.is_spine {
                Some(vi)
            } else {
                None
            };
            if let Some(oi) = outer_idx {
                let outer_equip = cells[oi].cantilever_equip_units * mass_scale;
                let direct_wing_shear =
                    ((outer_equip * wing_shear_f) * ke) / incident_stiff_sum[oi].max(1);
                load_e += direct_wing_shear;
            }
        }
        edge_loads[e_idx] = load_e;
    }

    let mut out_edges = Vec::with_capacity(edges_topo.len());
    let mut max_util_bp: u32 = 0;
    let mut worst_edge = None;

    for (e_idx, &(u, v)) in edges_topo.iter().enumerate() {
        let cap = edge_capacity[e_idx].max(1);
        let load = edge_loads[e_idx];
        let util_bp = ((load * 10_000) / cap).clamp(0, 99_999) as u32;
        if util_bp > max_util_bp {
            max_util_bp = util_bp;
            worst_edge = Some((u, v));
        }
        out_edges.push(StructuralEdgeEval {
            from_cell: u,
            to_cell: v,
            stiffness: edge_stiffness[e_idx] as i64,
            load: load.clamp(0, i128::from(i64::MAX)) as i64,
            capacity: cap.clamp(1, i128::from(i64::MAX)) as i64,
            util_bp,
            band: EdgeStressBand::from_util_bp_with_data(data, util_bp),
        });
    }

    (
        out_edges,
        max_util_bp,
        worst_edge,
        total_grav_load.clamp(0, i128::from(i64::MAX)) as i64,
        total_bending_load.clamp(0, i128::from(i64::MAX)) as i64,
    )
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct SelectedSubsystemSku {
    id: String,
    subtype: String,
    fom_bp: i64,
}

/// Lossless exact fingerprint of every `CorpState` field read by `evaluate_macro_block_layout_with_data`
/// and `auto_repair_macro_block_layout_with_data` for a given `BlockChassisTier`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CorpMacroEvalFingerprint {
    has_corp: bool,
    process_mask: u8,
    span_mask: u8,
    skus: [(String, String, i64); 11],
}

pub(crate) fn corp_macro_eval_fingerprint(
    data: &Arc<CompiledV2Data>,
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
) -> CorpMacroEvalFingerprint {
    let mut process_mask = 0u8;
    if let Some(c) = corp {
        for (bit, pid) in [
            "proc_standard",
            "proc_mil_spec",
            "proc_cryo_thermal",
            "proc_precision_light",
        ]
        .iter()
        .enumerate()
        {
            if crate::v2::corp_science::is_process_unlocked_with_data(
                data,
                &c.science,
                &c.unlocked_tags,
                pid,
            ) {
                process_mask |= 1u8 << bit;
            }
        }
    }
    let mut span_mask = 0u8;
    for (bit, (sr, sc)) in [(2u8, 1u8), (1, 2), (2, 2)].iter().enumerate() {
        if is_multi_cell_span_unlocked_with_data(data, corp, chassis, *sr, *sc) {
            span_mask |= 1u8 << bit;
        }
    }
    let to_tuple = |s: SelectedSubsystemSku| (s.id, s.subtype, s.fom_bp);
    let skus = [
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::HullShell,
            &["nanoweave", "ceramic", "reactive", "mirror"],
            "comp_gen0_shell_ceramic",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Thruster,
            &["fusion", "plasma", "ion", "chemical"],
            "comp_gen0_thruster",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Reactor,
            &["fusion", "fission", "antimatter"],
            "comp_gen0_fusion_reactor",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::HullShell,
            &["ceramic", "reactive", "mirror", "nanoweave"],
            "comp_gen0_shell_ceramic",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::HullShell,
            &["nanoweave", "ceramic"],
            "comp_gen0_shell_nanoweave",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Radiator,
            &["microchannel", "droplet", "fin", "heatsink"],
            "comp_gen0_radiator",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Control,
            &["neural", "quantum", "ew", "manual"],
            "comp_gen0_avionics",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Weapon,
            &["railgun", "missile", "laser"],
            "comp_gen0_railgun",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Weapon,
            &["point_defense", "pd", "laser"],
            "comp_gen0_pd",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Cabin,
            &["crew_habitat", "colony", "damage_control"],
            "comp_gen0_crew_hab",
        )),
        to_tuple(select_best_certified_component(
            data,
            corp,
            ComponentCategory::Cabin,
            &["cargo", "crew_habitat"],
            "comp_gen0_cargo",
        )),
    ];
    CorpMacroEvalFingerprint {
        has_corp: corp.is_some(),
        process_mask,
        span_mask,
        skus,
    }
}

fn select_best_certified_component(
    data: &Arc<CompiledV2Data>,
    corp: Option<&CorpState>,
    category: ComponentCategory,
    preferred_subtypes: &[&str],
    fallback_gen0_id: &str,
) -> SelectedSubsystemSku {
    let Some(c) = corp else {
        return SelectedSubsystemSku {
            id: fallback_gen0_id.to_string(),
            subtype: String::new(),
            fom_bp: 10_000,
        };
    };
    let mut best: Option<(i64, SelectedSubsystemSku)> = None;
    for comp in c.science.components.values() {
        if comp.category != category
            || comp.stage != ComponentDevStage::Certified
            || comp.is_baseline_gen0
        {
            continue;
        }
        let specs = comp
            .measured_specs
            .as_ref()
            .unwrap_or(&comp.predicted_specs);
        let fom_bp = i64::from(specs.innovation_score_bp)
            .max(
                crate::v2::patent_ecosystem::compute_component_physical_fom_bp_from_data(
                    data, specs, category,
                ),
            )
            .clamp(10_000, 13_500);
        let role_tie_bonus = if preferred_subtypes
            .iter()
            .any(|p| comp.subtype.contains(p))
        {
            180
        } else {
            0
        };
        let rank_score = fom_bp + role_tie_bonus;
        let cand = SelectedSubsystemSku {
            id: comp.id.clone(),
            subtype: comp.subtype.clone(),
            fom_bp,
        };
        if best
            .as_ref()
            .is_none_or(|(prev_rank, prev_sku)| (rank_score, &cand.id) > (*prev_rank, &prev_sku.id))
        {
            best = Some((rank_score, cand));
        }
    }
    best.map(|(_, sku)| sku)
        .unwrap_or_else(|| SelectedSubsystemSku {
            id: fallback_gen0_id.to_string(),
            subtype: String::new(),
            fom_bp: 10_000,
        })
}

fn resolve_cells_for_layout_with_data(
    data: &Arc<CompiledV2Data>,
    layout: &MacroBlockLayout,
    coords: &[MacroCellCoordDef],
    validation_errors: &mut Vec<String>,
    corp: Option<&CorpState>,
) -> Vec<CellResolved> {
    let sg_ptr = "/shipbuilding/macro_blocks_and_presets/structural_graph_params";
    let frame_mat_bp = layout.keel_material.frame_mass_mult_bp_with_data(data);
    let girder_frame_bp: i128 = if layout.reinforce_steel_girders {
        i128::from(data.i64_at(&format!("{sg_ptr}/girder_frame_mass_bp"), 12_200))
    } else {
        10_000
    };
    let proc_mass_bp: i128 = i128::from(data.i64_at(
        &format!(
            "/shipbuilding/macro_blocks_and_presets/processes/{}/mass_mult_bp",
            layout.process_id
        ),
        10_000,
    ));
    let hull_sku = select_best_certified_component(
        data,
        corp,
        ComponentCategory::HullShell,
        &["nanoweave", "ceramic", "reactive", "mirror"],
        "comp_gen0_shell_ceramic",
    );
    let hull_delta_bp = i128::from((hull_sku.fom_bp - 10_000).clamp(0, 3_500));
    let (hull_frame_mass_bp, hull_stiff_bp): (i128, i128) = if hull_delta_bp == 0 {
        (10_000, 10_000)
    } else if hull_sku.subtype.contains("nanoweave") {
        (
            10_000 - (hull_delta_bp * 55) / 100,
            10_000 + (hull_delta_bp * 90) / 100,
        )
    } else {
        (
            10_000 - (hull_delta_bp * 15) / 100,
            10_000 + (hull_delta_bp * 50) / 100,
        )
    };

    let empty_dry = i128::from(data.i64_at(&format!("{sg_ptr}/empty_cell_dry_mass"), 10));
    let empty_stiff = i128::from(data.i64_at(&format!("{sg_ptr}/empty_cell_stiffness"), 38));
    let multi_span_bon = i128::from(data.i64_at(&format!("{sg_ptr}/multi_span_stiff_bonus"), 18));
    let min_cell_mass = i128::from(data.i64_at(&format!("{sg_ptr}/min_cell_mass_units"), 12));

    let mut resolved: Vec<CellResolved> = coords
        .iter()
        .cloned()
        .map(|c| CellResolved {
            coord: c,
            block_idx: None,
            shell: None,
            fitout: None,
            span_cells: 1,
            dry_mass_units: empty_dry,
            wet_mass_units: empty_dry,
            cantilever_equip_units: 0,
            stiffness_units: empty_stiff,
        })
        .collect();

    for (b_idx, blk) in layout.blocks.iter().enumerate() {
        let sr = blk.span_rows.max(1);
        let sc = blk.span_cols.max(1);
        if !is_multi_cell_span_unlocked_with_data(data, corp, layout.chassis, sr, sc) {
            validation_errors.push(format!(
                "格子 #{} 处的 {}×{} 跨格巨型积木尚未通过材料表征解锁",
                blk.anchor_cell, sr, sc
            ));
        }
        let covered = match blk.covered_cells_with_data(data, layout.chassis) {
            Ok(v) => v,
            Err(e) => {
                validation_errors.push(e);
                continue;
            }
        };

        let any_exterior = covered
            .iter()
            .any(|&cid| coords[cid as usize].is_exterior_perimeter);
        let any_bow = covered.iter().any(|&cid| coords[cid as usize].is_bow_row);
        let all_spine = covered.iter().all(|&cid| coords[cid as usize].is_spine);
        let reaches_stern = covered
            .iter()
            .any(|&cid| coords[cid as usize].is_stern_row && !coords[cid as usize].is_deep_core);

        if blk.shell == HullShellKind::ExteriorApertureBay && !any_exterior {
            validation_errors.push(format!(
                "格子 #{} 的「外舷开口平台」被封闭在内舱，必须贴外圈朝向真空",
                blk.anchor_cell
            ));
        }
        if blk.shell == HullShellKind::SternNozzleBay && !reaches_stern {
            validation_errors.push(format!(
                "格子 #{} 的「尾部承推喷管井」必须位于舰尾末排且后方尾流无遮挡",
                blk.anchor_cell
            ));
        }
        if let Some(fo) = blk.fitout {
            if fo == FitOutKind::ShipboardComponentWorkshop
                && !fo.is_chassis_compatible_with_data(data, layout.chassis)
            {
                validation_errors.push(format!(
                    "格子 #{} 的「随舰精密部件生产车间」受微重力减振与超导洁净跨度限制，仅限大型主力船壳 (Capital · 12格) 与泰坦船壳 (Titan · 16格) 安装，{:?} 底盘无法承载",
                    blk.anchor_cell, layout.chassis
                ));
            } else if fo == FitOutKind::ShipboardComponentWorkshop
                && blk.shell != HullShellKind::OpenMegaBay
            {
                validation_errors.push(format!(
                    "格子 #{} 的「随舰精密部件生产车间」需无隔柱超大净空与重型天车导轨，仅兼容「大跨度通高巨舱 (OpenMegaBay)」，当前毛坯「{}」结构跨度不兼容",
                    blk.anchor_cell,
                    blk.shell.label_zh_with_data(data)
                ));
            } else if !fo.is_compatible_with_data(data, blk.shell) {
                validation_errors.push(format!(
                    "格子 #{} 的内部装修「{}」与毛坯舱「{}」结构跨度/承重不兼容",
                    blk.anchor_cell,
                    fo.label_zh_with_data(data),
                    blk.shell.label_zh_with_data(data)
                ));
            }
            if fo == FitOutKind::HeavyTurretOrSpinalMount
                && blk.shell == HullShellKind::ArmoredCitadelVault
                && !(sr >= 2 && all_spine && any_bow)
            {
                validation_errors.push(format!(
                    "格子 #{} 在重装甲核心井内安装重炮仅限贯通舰首的中轴 2×1 脊柱巨炮，常规炮塔请装入外舷开口平台",
                    blk.anchor_cell
                ));
            }
            if fo == FitOutKind::AssaultShuttleHangar && !any_exterior {
                validation_errors.push(format!(
                    "格子 #{} 的「突击登陆艇机库」必须贴近外舷开口方可向真空投送登陆艇",
                    blk.anchor_cell
                ));
            }
        }

        let raw_frame = blk.shell.frame_mass_units_with_data(data);
        let adj_frame = (((((raw_frame * frame_mat_bp) / 10_000) * girder_frame_bp) / 10_000
            * proc_mass_bp)
            / 10_000
            * hull_frame_mass_bp)
            / 10_000;
        let (eq_dry, payload_m) = blk
            .fitout
            .map(|f| f.equip_and_payload_mass_units_with_data(data))
            .unwrap_or((0, 0));
        let span_area = covered.len() as u8;
        let stiff_bonus = if span_area > 1 { multi_span_bon } else { 0 };

        for &cid in &covered {
            let slot = &mut resolved[cid as usize];
            if slot.block_idx.is_some() {
                validation_errors.push(format!("格子 #{} 存在多个跨格积木重叠冲突", cid));
                continue;
            }
            slot.block_idx = Some(b_idx);
            slot.shell = Some(blk.shell);
            slot.fitout = blk.fitout;
            slot.span_cells = span_area;
            slot.dry_mass_units = (adj_frame + eq_dry).max(min_cell_mass);
            slot.wet_mass_units = (adj_frame + eq_dry + payload_m).max(min_cell_mass);
            slot.cantilever_equip_units = eq_dry;
            slot.stiffness_units =
                ((blk.shell.shear_stiffness_units_with_data(data) + stiff_bonus) * hull_stiff_bp)
                    / 10_000;
        }
    }

    resolved
}

fn parse_sim_report_from_lua(val: Option<&Value>, default_id: &str) -> ScenarioSimReport {
    let Some(v) = val else {
        return ScenarioSimReport {
            scenario_id: default_id.to_string(),
            title_zh: String::new(),
            score_bp: 0,
            survival_bp: 0,
            payload_or_dps_metric: 0,
            core_or_bridge_held: false,
            breached_cells: Vec::new(),
            depressurized_cells: Vec::new(),
            highlights: Vec::new(),
        };
    };
    let u8_vec = |key: &str| -> Vec<u8> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_i64)
                    .map(|x| x as u8)
                    .collect()
            })
            .unwrap_or_default()
    };
    let str_vec = |key: &str| -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    ScenarioSimReport {
        scenario_id: v
            .get("scenario_id")
            .and_then(Value::as_str)
            .unwrap_or(default_id)
            .to_string(),
        title_zh: v
            .get("title_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        score_bp: v.get("score_bp").and_then(Value::as_i64).unwrap_or(0) as u32,
        survival_bp: v.get("survival_bp").and_then(Value::as_i64).unwrap_or(0) as u32,
        payload_or_dps_metric: v
            .get("payload_or_dps_metric")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        core_or_bridge_held: v
            .get("core_or_bridge_held")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        breached_cells: u8_vec("breached_cells"),
        depressurized_cells: u8_vec("depressurized_cells"),
        highlights: str_vec("highlights"),
    }
}

fn parse_buyer_quote_from_lua(val: Option<&Value>, default_id: &str) -> BuyerQuoteBreakdown {
    let Some(v) = val else {
        return BuyerQuoteBreakdown {
            buyer_id: default_id.to_string(),
            buyer_name_zh: String::new(),
            willingness_to_pay: Milli::ZERO,
            estimated_build_cost: Milli::ZERO,
            projected_margin_bp: 0,
            rating_bp: 0,
            verdict_zh: String::new(),
            reasons: Vec::new(),
        };
    };
    let reasons = v
        .get("reasons")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    BuyerQuoteBreakdown {
        buyer_id: v
            .get("buyer_id")
            .and_then(Value::as_str)
            .unwrap_or(default_id)
            .to_string(),
        buyer_name_zh: v
            .get("buyer_name_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        willingness_to_pay: Milli(
            v.get("willingness_to_pay_milli")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        ),
        estimated_build_cost: Milli(
            v.get("estimated_build_cost_milli")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        ),
        projected_margin_bp: v
            .get("projected_margin_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        rating_bp: v.get("rating_bp").and_then(Value::as_i64).unwrap_or(0) as u32,
        verdict_zh: v
            .get("verdict_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        reasons,
    }
}

/// Authoritative Pure-Integer 4-Constraint Evaluator bound to `data` (`macro_block_eval.lua`).
pub fn evaluate_macro_block_layout_with_data(
    data: &Arc<CompiledV2Data>,
    corp: Option<&CorpState>,
    layout: &MacroBlockLayout,
) -> MacroBlockEvaluation {
    let chassis = layout.chassis;
    let static_bundle = cached_ship_blocks_bundle(data);
    let ch_static = &static_bundle.chassis[chassis_cache_index(chassis)];
    let coords = ch_static.cell_catalog.as_slice();
    let edges_topo = ch_static.structural_edges.as_slice();
    let mass_scale = ch_static.mass_scale;

    let mut validation_errors = Vec::new();
    if let Some(c) = corp {
        if !crate::v2::corp_science::is_process_unlocked_with_data(data, &c.science, &c.unlocked_tags, &layout.process_id) {
            validation_errors.push(format!(
                "制造工艺 `{}` 尚未通过材料科学表征解锁",
                layout.process_id
            ));
        }
    }

    let cells =
        resolve_cells_for_layout_with_data(data, layout, coords, &mut validation_errors, corp);

    let span_2_bp = i128::from(data.i64_at(
        "/shipbuilding/macro_blocks_and_presets/macro_eval_params/span_2_mult_bp",
        11_500,
    ));
    let span_4_bp = i128::from(data.i64_at(
        "/shipbuilding/macro_blocks_and_presets/macro_eval_params/span_4_mult_bp",
        12_500,
    ));
    let mut raw_engine_units: i128 = 0;
    for cell in &cells {
        if cell.fitout == Some(FitOutKind::MagneticTorchEngine) {
            let span_mult_bp = match cell.span_cells {
                4 => span_4_bp,
                2 => span_2_bp,
                _ => 10_000,
            };
            raw_engine_units += (1_000 * span_mult_bp) / 10_000;
        }
    }

    let raw_thrust_graph_units = (raw_engine_units * mass_scale) / 1_000;
    let (edges_eval, max_edge_util_bp, worst_edge, grav_load, bend_load) =
        compute_structural_graph_raw_with_data(
            data,
            chassis,
            &cells,
            edges_topo,
            layout.reinforce_steel_girders,
            layout.keel_material,
            raw_thrust_graph_units,
        );

    let red_crack_bp = data.i64_at(
        "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_red_crack_bp",
        10_000,
    ) as u32;
    let workshop_constraint_violated = layout.blocks.iter().any(|b| {
        b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
            && (!FitOutKind::ShipboardComponentWorkshop
                .is_chassis_compatible_with_data(data, chassis)
                || b.shell != HullShellKind::OpenMegaBay)
    });
    let shear_safe = max_edge_util_bp <= red_crack_bp;
    let launch_safe = shear_safe && !workshop_constraint_violated;
    if !shear_safe {
        if let Some((u, v)) = worst_edge {
            validation_errors.push(format!(
                "主龙骨承力边 (#{u}—#{v}) 剪切应力达 {}.{}% (>100% 红线裂纹)，请采纳三选一破局方案后再定型出航",
                max_edge_util_bp / 100,
                (max_edge_util_bp % 100) / 10
            ));
        }
    }

    let mut fix_suggestions = Vec::new();
    if workshop_constraint_violated {
        fix_suggestions.push(build_workshop_constraint_fix_suggestion_with_data(
            data,
            layout,
            coords,
            edges_topo,
            raw_thrust_graph_units,
            corp,
        ));
    }
    if max_edge_util_bp > red_crack_bp {
        fix_suggestions.extend(build_three_structural_fix_suggestions_with_data(
            data,
            layout,
            &cells,
            edges_topo,
            raw_thrust_graph_units,
            corp,
        ));
    }

    let structural = StructuralGraphEval {
        edges: edges_eval,
        max_edge_util_bp,
        worst_edge,
        launch_safe,
        self_gravity_total_load: grav_load,
        thrust_bending_total_load: bend_load,
        fix_suggestions,
    };

    // Select certified subsystem SKUs from `corp`
    let skus_json = json!({
        "thruster": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Thruster,
            &["fusion", "plasma", "ion", "chemical"],
            "comp_gen0_thruster",
        ),
        "reactor": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Reactor,
            &["fusion", "fission", "antimatter"],
            "comp_gen0_fusion_reactor",
        ),
        "hull_honeycomb": select_best_certified_component(
        data,
            corp,
            ComponentCategory::HullShell,
            &["ceramic", "reactive", "mirror", "nanoweave"],
            "comp_gen0_shell_ceramic",
        ),
        "hull_open": select_best_certified_component(
        data,
            corp,
            ComponentCategory::HullShell,
            &["nanoweave", "ceramic"],
            "comp_gen0_shell_nanoweave",
        ),
        "radiator": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Radiator,
            &["microchannel", "droplet", "fin", "heatsink"],
            "comp_gen0_radiator",
        ),
        "control": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Control,
            &["neural", "quantum", "ew", "manual"],
            "comp_gen0_avionics",
        ),
        "heavy_weapon": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Weapon,
            &["railgun", "missile", "laser"],
            "comp_gen0_railgun",
        ),
        "pd_weapon": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Weapon,
            &["point_defense", "pd", "laser"],
            "comp_gen0_pd",
        ),
        "hab_cabin": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Cabin,
            &["crew_habitat", "colony", "damage_control"],
            "comp_gen0_crew_hab",
        ),
        "cargo_cabin": select_best_certified_component(
        data,
            corp,
            ComponentCategory::Cabin,
            &["cargo", "crew_habitat"],
            "comp_gen0_cargo",
        ),
    });

    let cells_json: Vec<Value> = cells
        .iter()
        .map(|c| {
            json!({
                "cell_id": c.coord.cell_id,
                "row": c.coord.row,
                "col": c.coord.col,
                "is_spine": c.coord.is_spine,
                "block_idx": c.block_idx.map(|i| i as i64).unwrap_or(-1),
                "shell": c.shell.map(|s| s.as_str()).unwrap_or(""),
                "fitout": c.fitout.map(|f| f.as_str()).unwrap_or(""),
                "span_cells": c.span_cells,
                "dry_mass_units": c.dry_mass_units as i64,
                "wet_mass_units": c.wet_mass_units as i64,
            })
        })
        .collect();
    let edges_json: Vec<[u8; 2]> = edges_topo.iter().map(|&(u, v)| [u, v]).collect();

    let ctx_json = json!({
        "chassis": chassis.as_str(),
        "process_id": layout.process_id,
        "keel_material": layout.keel_material.as_str(),
        "reinforce_steel_girders": layout.reinforce_steel_girders,
        "preferred_hull_class": layout.preferred_hull_class.map(hull_class_as_str).unwrap_or(""),
        "launch_safe": launch_safe,
        "max_edge_util_bp": max_edge_util_bp,
        "cells": cells_json,
        "edges_topo": edges_json,
        "skus": skus_json,
    });

    let syn = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_macro_block_synthesis_baked(data, &ctx_json)
    } else {
        crate::v2::policy_host::eval_data_lua_policy(
            data,
            "shipbuilding/macro_block_eval.lua",
            "evaluate_macro_block_synthesis",
            &ctx_json,
        )
        .expect("macro_block_eval.lua::evaluate_macro_block_synthesis must succeed")
    };

    if let Some(arr) = syn.get("extra_validation_errors").and_then(Value::as_array) {
        for item in arr {
            if let Some(msg) = item.as_str() {
                validation_errors.push(msg.to_string());
            }
        }
    }

    let mapped_hull_class = syn
        .get("mapped_hull_class")
        .and_then(Value::as_str)
        .and_then(parse_hull_class)
        .unwrap_or(HullClass::Battleship);
    let dynamic_class_name = syn
        .get("dynamic_class_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let role_archetype = syn
        .get("role_archetype")
        .and_then(Value::as_str)
        .unwrap_or("balanced")
        .to_string();

    let cap_node = syn.get("capabilities");
    let capabilities = ShipCapabilities {
        can_fight: cap_node
            .and_then(|c| c.get("can_fight"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_board: cap_node
            .and_then(|c| c.get("can_board"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_haul: cap_node
            .and_then(|c| c.get("can_haul"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_mine: cap_node
            .and_then(|c| c.get("can_mine"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_colonize: cap_node
            .and_then(|c| c.get("can_colonize"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_survey: cap_node
            .and_then(|c| c.get("can_survey"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_voyage_flagship: cap_node
            .and_then(|c| c.get("can_voyage_flagship"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        skeleton_immutable: cap_node
            .and_then(|c| c.get("skeleton_immutable"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        role_tags_zh: cap_node
            .and_then(|c| c.get("role_tags_zh"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    };

    let empty_corridor_cells = syn
        .get("empty_corridor_cells")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_i64)
                .map(|x| x as u8)
                .collect()
        })
        .unwrap_or_default();

    let cookoff_splash_cells = syn
        .get("cookoff_splash_cells")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_i64)
                .map(|x| x as u8)
                .collect()
        })
        .unwrap_or_default();

    let adjacency_links = syn
        .get("adjacency_links")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|l| ThermalPowerLink {
                    from_cell: l.get("from_cell").and_then(Value::as_i64).unwrap_or(0) as u8,
                    to_cell: l.get("to_cell").and_then(Value::as_i64).unwrap_or(0) as u8,
                    kind: AdjacencyLinkKind::from_key(
                        l.get("kind").and_then(Value::as_str).unwrap_or(""),
                    ),
                    effect_bp: l.get("effect_bp").and_then(Value::as_i64).unwrap_or(0) as i32,
                    cookoff_warning: l
                        .get("cookoff_warning")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    note_zh: l
                        .get("note_zh")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();

    let frontline_battle_sim =
        parse_sim_report_from_lua(syn.get("frontline_battle_sim"), "frontline_battle");
    let pirate_boarding_sim =
        parse_sim_report_from_lua(syn.get("pirate_boarding_sim"), "pirate_boarding");
    let leviathan_escape_sim =
        parse_sim_report_from_lua(syn.get("leviathan_escape_sim"), "leviathan_escape");

    let q_node = syn.get("customer_quotes");
    let customer_quotes = CustomerValuationQuotes {
        navy_quote: parse_buyer_quote_from_lua(
            q_node.and_then(|q| q.get("navy_quote")),
            "imperial_admiralty",
        ),
        merchant_quote: parse_buyer_quote_from_lua(
            q_node.and_then(|q| q.get("merchant_quote")),
            "merchant_consortium",
        ),
        voyager_quote: parse_buyer_quote_from_lua(
            q_node.and_then(|q| q.get("voyager_quote")),
            "chartered_voyager_houses",
        ),
    };

    let trim_note_raw = syn
        .get("trim_note_zh")
        .and_then(Value::as_str)
        .unwrap_or("");
    let trim_note_zh = if trim_note_raw.is_empty() {
        None
    } else {
        Some(trim_note_raw.to_string())
    };

    let scale_breakthroughs = syn
        .get("scale_breakthroughs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let power_gen_milli = syn.get("power_gen_milli").and_then(Value::as_i64).unwrap_or(0);
    let base_power_draw_milli = syn
        .get("base_power_draw_milli")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let weapon_power_draw_milli = syn
        .get("weapon_power_draw_milli")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let heat_diss_milli = syn.get("heat_diss_milli").and_then(Value::as_i64).unwrap_or(0);
    let base_heat_gen_milli = syn
        .get("base_heat_gen_milli")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let weapon_heat_gen_milli = syn
        .get("weapon_heat_gen_milli")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let duty_cycle_bp = syn.get("duty_cycle_bp").and_then(Value::as_i64).unwrap_or(0) as u32;
    let accel_milli = syn.get("accel_milli").and_then(Value::as_i64).unwrap_or(0);
    let delta_v_milli = syn.get("delta_v_milli").and_then(Value::as_i64).unwrap_or(0);

    let sp = syn.get("specs");
    let sp_i64 = |k: &str, d: i64| -> i64 {
        sp.and_then(|s| s.get(k)).and_then(Value::as_i64).unwrap_or(d)
    };
    let mut material_bom = BTreeMap::new();
    if let Some(obj) = sp
        .and_then(|s| s.get("material_bom_milli"))
        .and_then(Value::as_object)
    {
        for (k, v) in obj {
            if let Some(raw) = v.as_i64() {
                material_bom.insert(k.clone(), Milli(raw));
            }
        }
    }
    let mut part_bom = BTreeMap::new();
    if let Some(obj) = sp
        .and_then(|s| s.get("part_bom"))
        .and_then(Value::as_object)
    {
        for (k, v) in obj {
            if let Some(cnt) = v.as_i64() {
                if cnt > 0 {
                    part_bom.insert(k.clone(), cnt as u32);
                }
            }
        }
    }

    let valid = validation_errors.is_empty();
    let synthesized_specs = FrozenShipSpecs {
        hull_class: mapped_hull_class,
        dry_mass_milli: sp_i64("dry_mass_milli", 25_000),
        wet_mass_milli: sp_i64("wet_mass_milli", 40_000),
        accel_milli,
        delta_v_milli,
        armor_milli: sp_i64("armor_milli", 10_000),
        firepower_milli: sp_i64("firepower_milli", 0),
        penetration_milli: sp_i64("penetration_milli", 15_000),
        max_hp_milli: sp_i64("max_hp_milli", 60_000),
        reliability_bp: sp_i64("reliability_bp", 9_000) as u32,
        crew_nominal: sp_i64("crew_nominal", 1_000) as u32,
        crew_min: sp_i64("crew_min", 1_000) as u32,
        automation_bp: sp_i64("automation_bp", 0) as u32,
        supply_per_day_milli: sp_i64("supply_per_day_milli", 300),
        labor_hours: sp_i64("labor_hours", 3_600) as u32,
        material_bom,
        estimated_cost: Milli(sp_i64("estimated_cost_milli", 50_000)),
        max_structural_mass_milli: sp_i64("max_structural_mass_milli", 80_000),
        power_gen_milli,
        power_draw_milli: base_power_draw_milli.saturating_add(weapon_power_draw_milli),
        heat_gen_milli: base_heat_gen_milli.saturating_add(weapon_heat_gen_milli),
        heat_diss_milli,
        cargo_cap_milli: sp_i64("cargo_cap_milli", 0),
        mining_yield_bp: sp_i64("mining_yield_bp", 0) as u32,
        colony_speed_bp: sp_i64("colony_speed_bp", 0) as u32,
        screen_bonus_bp: sp_i64("screen_bonus_bp", 0) as u32,
        weapon_doctrine: role_archetype.clone(),
        part_bom,
        valid,
        validation_errors,
        kinetic_firepower_milli: sp_i64("kinetic_firepower_milli", 0),
        thermal_firepower_milli: sp_i64("thermal_firepower_milli", 0),
        missile_firepower_milli: sp_i64("missile_firepower_milli", 0),
        pd_intercept_milli: sp_i64("pd_intercept_milli", 0),
        kinetic_resist_bp: sp_i64("kinetic_resist_bp", 1_200) as u32,
        thermal_resist_bp: sp_i64("thermal_resist_bp", 800) as u32,
        evasion_bp: sp_i64("evasion_bp", 120) as u32,
        ew_power_bp: sp_i64("ew_power_bp", 0) as u32,
        ew_resist_bp: sp_i64("ew_resist_bp", 1_200) as u32,
        spec_revision: 1,
        law_epoch: 1,
        damage_control_bp: sp_i64("damage_control_bp", 0) as u32,
        fleet_cmd_bp: sp_i64("fleet_cmd_bp", 0) as u32,
        burst_rounds: sp_i64("burst_rounds", 1) as u8,
        sustained_duty_bp: duty_cycle_bp,
        supply_save_bp: sp_i64("supply_save_bp", 0) as u32,
    };

    MacroBlockEvaluation {
        chassis,
        mapped_hull_class,
        yard_scale: chassis.yard_scale_with_data(data),
        megadock_sections: chassis.megadock_sections_with_data(data),
        dynamic_class_name,
        role_archetype,
        capabilities,
        empty_corridor_cells,
        population_capacity_persons: syn
            .get("population_capacity_persons")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        civilian_capacity_persons: syn
            .get("civilian_capacity_persons")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        marine_capacity_persons: syn
            .get("marine_capacity_persons")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        commercial_income_per_port_milli: syn
            .get("commercial_income_per_port_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        underway_ammo_repair_bp: syn
            .get("underway_ammo_repair_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32,
        component_workshop_cells: syn
            .get("component_workshop_cells")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u8,
        workshop_power_draw_milli: syn
            .get("workshop_power_draw_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        workshop_heat_gen_milli: syn
            .get("workshop_heat_gen_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        workshop_industrial_mass_milli: syn
            .get("workshop_industrial_mass_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        daily_component_fab_rating_milli: syn
            .get("daily_component_fab_rating_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        structural,
        cruise_speed_milli: syn
            .get("cruise_speed_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        accel_milli,
        loaded_accel_milli: syn
            .get("loaded_accel_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        delta_v_milli,
        exhaust_vel_milli: syn
            .get("exhaust_vel_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        single_hop_days: syn
            .get("single_hop_days")
            .and_then(Value::as_i64)
            .unwrap_or(30) as u32,
        max_full_load_hops: syn
            .get("max_full_load_hops")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32,
        angular_agility_bp: syn
            .get("angular_agility_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32,
        trim_loss_bp: syn
            .get("trim_loss_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32,
        trim_note_zh,
        power_gen_milli,
        base_power_draw_milli,
        weapon_power_draw_milli,
        heat_diss_milli,
        base_heat_gen_milli,
        weapon_heat_gen_milli,
        duty_cycle_bp,
        cookoff_splash_cells,
        adjacency_links,
        frontline_battle_sim,
        pirate_boarding_sim,
        leviathan_escape_sim,
        customer_quotes,
        cost_efficiency_index_bp: syn
            .get("cost_efficiency_index_bp")
            .and_then(Value::as_i64)
            .unwrap_or(10_000) as u32,
        scale_breakthroughs,
        synthesized_specs,
    }
}

/// Zero-Lua-call baked evaluator for `evaluate_macro_block_synthesis` used during daily simulation
/// ticks (`DailyLuaCalls == 0`) while reading 100% of parameters from active `data`.
fn evaluate_macro_block_synthesis_baked(data: &CompiledV2Data, ctx: &Value) -> Value {
    use sc_v2_data::ops::math::{clamp_i64, isqrt_i64, mul_div_round};

    fn ln_milli_ratio_baked(num: i64, den: i64) -> i64 {
        if den <= 0 || num <= den {
            return 0;
        }
        let one: i128 = 1_073_741_824;
        let mut k: i128 = 0;
        let mut n = i128::from(num);
        let mut d = i128::from(den);
        while n >= d * 2 {
            d *= 2;
            k += 1;
        }
        while n > 4_000_000_000 {
            n /= 2;
            d /= 2;
        }
        if d <= 0 {
            return 0;
        }
        let r = (n * one) / d;
        let y = ((r - one) * one) / (r + one);
        let y2 = (y * y) / one;
        let mut term = y;
        let mut s = y;
        for denom in [3i128, 5, 7, 9, 11] {
            term = (term * y2) / one;
            s += term / denom;
        }
        let ln_rem = s * 2;
        let ln2_q30: i128 = 744_261_118;
        let total_q30 = k * ln2_q30 + ln_rem;
        ((total_q30 * 1_000 + (one / 2)) / one) as i64
    }

    let gi = |v: Option<&Value>, k: &str, fb: i64| -> i64 {
        v.and_then(|x| x.get(k)).and_then(Value::as_i64).unwrap_or(fb)
    };
    let gs = |v: Option<&Value>, k: &str| -> String {
        v.and_then(|x| x.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };

    let mb = data.section("/shipbuilding/macro_blocks_and_presets");
    let chassis = ctx.get("chassis").and_then(Value::as_str).unwrap_or("capital");
    let ch_cfg = mb
        .and_then(|m| m.get("chassis_2d"))
        .and_then(|c| c.get(chassis));
    let cfg = mb.and_then(|m| m.get("macro_eval_params"));
    let shells_cfg = mb.and_then(|m| m.get("hull_shells"));
    let fitouts_cfg = mb.and_then(|m| m.get("fitouts"));
    let mass_scale = gi(ch_cfg, "mass_scale", 1);
    let cell_count = gi(ch_cfg, "cell_count", 6) as usize;

    #[derive(Clone)]
    struct CellFact {
        cell_id: usize,
        col: i64,
        is_spine: bool,
        block_idx: i64,
        shell: String,
        fitout: String,
        span_cells: i64,
        dry_mass_units: i64,
        wet_mass_units: i64,
    }

    let mut cells: Vec<CellFact> = Vec::new();
    let mut cell_by_id: BTreeMap<usize, CellFact> = BTreeMap::new();
    if let Some(arr) = ctx.get("cells").and_then(Value::as_array) {
        for item in arr {
            let cf = CellFact {
                cell_id: item.get("cell_id").and_then(Value::as_i64).unwrap_or(0).max(0) as usize,
                col: item.get("col").and_then(Value::as_i64).unwrap_or(0),
                is_spine: item.get("is_spine").and_then(Value::as_bool).unwrap_or(false),
                block_idx: item.get("block_idx").and_then(Value::as_i64).unwrap_or(-1),
                shell: item
                    .get("shell")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                fitout: item
                    .get("fitout")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                span_cells: item.get("span_cells").and_then(Value::as_i64).unwrap_or(1),
                dry_mass_units: item.get("dry_mass_units").and_then(Value::as_i64).unwrap_or(0),
                wet_mass_units: item.get("wet_mass_units").and_then(Value::as_i64).unwrap_or(0),
            };
            cell_by_id.insert(cf.cell_id, cf.clone());
            cells.push(cf);
        }
    }

    let mut edges: Vec<(usize, usize)> = Vec::new();
    if let Some(arr) = ctx.get("edges_topo").and_then(Value::as_array) {
        for pair in arr {
            if let Some(p) = pair.as_array() {
                if p.len() >= 2 {
                    let u = p[0].as_i64().unwrap_or(0).max(0) as usize;
                    let v = p[1].as_i64().unwrap_or(0).max(0) as usize;
                    edges.push((u, v));
                }
            }
        }
    }

    let mut empty_corridor_cells: Vec<i64> = Vec::new();
    let mut engine = 0i64;
    let mut reactor = 0i64;
    let mut bridge = 0i64;
    let mut radiator = 0i64;
    let mut heavy_gun = 0i64;
    let mut spinal_supergun = 0i64;
    let mut pd = 0i64;
    let mut cargo = 0i64;
    let mut factory = 0i64;
    let mut comp_workshop = 0i64;
    let mut promenade = 0i64;
    let mut hangar = 0i64;
    let mut refinery = 0i64;
    let mut habitat = 0i64;
    let mut marine = 0i64;
    let mut firecontrol = 0i64;
    let mut hospital = 0i64;
    let mut honeycomb_shell = 0i64;
    let mut open_bay_shell = 0i64;
    let mut citadel_shell = 0i64;
    let mut port_eng_u = 0i64;
    let mut spine_eng_u = 0i64;
    let mut stbd_eng_u = 0i64;
    let mut civilian_cap_persons = 0i64;
    let mut marine_cap_persons = 0i64;
    let mut raw_watch_crew = 0i64;
    let mut total_dry_units = 0i64;
    let mut total_payload_and_prop_units = 0i64;

    let watch_per_cell = gi(ch_cfg, "watch_crew_per_cell", 500);
    let hab_per_cell = gi(ch_cfg, "habitat_persons_per_cell", 1_000);
    let mar_per_cell = gi(ch_cfg, "marine_persons_per_cell", 1_000);
    let span4_bp = gi(cfg, "span_4_mult_bp", 10_000);
    let span2_bp = gi(cfg, "span_2_mult_bp", 10_000);

    for cell in &cells {
        total_dry_units += cell.dry_mass_units;
        total_payload_and_prop_units += (cell.wet_mass_units - cell.dry_mass_units).max(0);
        if cell.block_idx < 0 {
            empty_corridor_cells.push(cell.cell_id as i64);
        }
        match cell.shell.as_str() {
            "honeycomb_cell_deck" => honeycomb_shell += 1,
            "open_mega_bay" => open_bay_shell += 1,
            "armored_citadel_vault" => citadel_shell += 1,
            _ => {}
        }
        let span_mult_bp = if cell.span_cells == 4 {
            span4_bp
        } else if cell.span_cells == 2 {
            span2_bp
        } else {
            10_000
        };
        if !cell.fitout.is_empty() {
            let fspec = fitouts_cfg.and_then(|f| f.get(&cell.fitout));
            let w_bp = gi(fspec, "watch_weight_bp", 10_000);
            raw_watch_crew += (watch_per_cell * w_bp) / 10_000;
            match cell.fitout.as_str() {
                "magnetic_torch_engine" => {
                    engine += 1;
                    let ut = (1_000 * span_mult_bp) / 10_000;
                    if cell.col == 0 {
                        port_eng_u += ut;
                    } else if cell.col == 1 {
                        spine_eng_u += ut;
                    } else {
                        stbd_eng_u += ut;
                    }
                }
                "fusion_reactor_core" => reactor += 1,
                "armored_command_bridge" => bridge += 1,
                "thermal_radiator_wing" => radiator += 1,
                "heavy_turret_or_spinal_mount" => {
                    heavy_gun += 1;
                    if cell.span_cells >= 2 && cell.is_spine {
                        spinal_supergun += 1;
                    }
                }
                "point_defense_array" => pd += 1,
                "bulk_cargo_racks" => cargo += 1,
                "shipboard_arms_factory" => factory += 1,
                "shipboard_component_workshop" => comp_workshop += 1,
                "star_commercial_promenade" => promenade += 1,
                "assault_shuttle_hangar" => hangar += 1,
                "heavy_ore_solar_refinery" => refinery += 1,
                "civilian_habitat_city" => {
                    habitat += 1;
                    let p_raw = (hab_per_cell * span_mult_bp) / 10_000;
                    civilian_cap_persons += ((p_raw + 500) / 1_000).max(1) * 1_000;
                }
                "heavy_marine_barracks" => {
                    marine += 1;
                    let m_raw = (mar_per_cell * span_mult_bp) / 10_000;
                    marine_cap_persons += ((m_raw + 500) / 1_000).max(1) * 1_000;
                }
                "fire_control_supercomputer" => firecontrol += 1,
                "field_hospital_bio_lab" => hospital += 1,
                _ => {}
            }
        }
    }

    let mut extra_errors: Vec<String> = Vec::new();
    if engine == 0 {
        extra_errors.push(
            "缺少推进动力：须在舰尾「尾部承推喷管井」安装至少 1 组磁喷管聚变火炬引擎".to_string(),
        );
    }
    if reactor == 0 {
        extra_errors.push(
            "缺少主反应堆：须在「重装甲核心井」安装至少 1 座高功率聚变反应堆核心".to_string(),
        );
    }
    if bridge == 0 {
        extra_errors
            .push("缺少指挥舰桥：须安装至少 1 座「重装甲中央指挥舰桥」".to_string());
    }

    let mut neighbors_of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for cell in &cells {
        neighbors_of.insert(cell.cell_id, Vec::new());
    }
    for &(u, v) in &edges {
        neighbors_of.entry(u).or_default().push(v);
        neighbors_of.entry(v).or_default().push(u);
    }

    let is_ind_consumer = |fo: &str| fo == "shipboard_arms_factory" || fo == "shipboard_component_workshop";
    let is_ind_supplier = |fo: &str| {
        fo == "bulk_cargo_racks" || fo == "heavy_ore_solar_refinery" || fo == "shipboard_arms_factory"
    };
    let is_heat_buffer = |fo: &str| {
        matches!(
            fo,
            "field_hospital_bio_lab"
                | "shipboard_arms_factory"
                | "shipboard_component_workshop"
                | "bulk_cargo_racks"
                | "thermal_radiator_wing"
                | "star_commercial_promenade"
        )
    };

    let mut links: Vec<Value> = Vec::new();
    let mut cookoff_set: BTreeSet<usize> = BTreeSet::new();
    let mut direct_hot_hab: BTreeSet<usize> = BTreeSet::new();
    let mut weapon_direct_feed_bp = 0i64;
    let mut engine_direct_feed_bp = 0i64;
    let mut habitat_heat_disc_bp = 0i64;
    let mut habitat_heating_bon_bp = 0i64;
    let mut industrial_feed_bon_bp = 0i64;

    for &(u, v) in &edges {
        let (Some(cu), Some(cv)) = (cell_by_id.get(&u), cell_by_id.get(&v)) else {
            continue;
        };
        let same_blk = cu.block_idx >= 0 && cu.block_idx == cv.block_idx;
        if !same_blk {
            for (src_id, src_fo, dst_id, dst_fo) in [
                (u, cu.fitout.as_str(), v, cv.fitout.as_str()),
                (v, cv.fitout.as_str(), u, cu.fitout.as_str()),
            ] {
                if src_fo == "fusion_reactor_core" {
                    cookoff_set.insert(dst_id);
                    if dst_fo == "heavy_turret_or_spinal_mount" || dst_fo == "point_defense_array" {
                        let step = gi(cfg, "weapon_direct_feed_step_bp", 1_200);
                        weapon_direct_feed_bp = (weapon_direct_feed_bp + step)
                            .min(gi(cfg, "weapon_direct_feed_cap_bp", 2_400));
                        links.push(json!({
                            "from_cell": src_id,
                            "to_cell": dst_id,
                            "kind": "golden_direct_feed",
                            "effect_bp": step,
                            "cookoff_warning": true,
                            "note_zh": format!("反应堆 #{src_id} → 武备 #{dst_id} 金色直连快充 (+12% 充能火力；注意核心击穿殉爆波及圈)"),
                        }));
                    } else if dst_fo == "magnetic_torch_engine" {
                        let step = gi(cfg, "engine_direct_feed_step_bp", 900);
                        engine_direct_feed_bp = (engine_direct_feed_bp + step)
                            .min(gi(cfg, "engine_direct_feed_cap_bp", 1_800));
                        links.push(json!({
                            "from_cell": src_id,
                            "to_cell": dst_id,
                            "kind": "golden_direct_feed",
                            "effect_bp": step,
                            "cookoff_warning": true,
                            "note_zh": format!("反应堆 #{src_id} → 火炬引擎 #{dst_id} 等离子直连导流 (+9% 推力转换率；注意殉爆波及圈)"),
                        }));
                    } else if dst_fo == "civilian_habitat_city" {
                        direct_hot_hab.insert(dst_id);
                        let step = gi(cfg, "habitat_heat_discomfort_step_bp", 1_500);
                        habitat_heat_disc_bp += step;
                        links.push(json!({
                            "from_cell": src_id,
                            "to_cell": dst_id,
                            "kind": "habitat_heat_discomfort",
                            "effect_bp": -step,
                            "cookoff_warning": true,
                            "note_zh": format!("反应堆 #{src_id} 紧贴居住舱 #{dst_id}：舱壁高温辐射降低宜居与客运估值 (-15%，建议中间隔一格医院/工坊/货舱转余热供暖)"),
                        }));
                    }
                }
            }
            let fu = cu.fitout.as_str();
            let fv = cv.fitout.as_str();
            let is_ind = ((is_ind_consumer(fu) && is_ind_supplier(fv))
                || (is_ind_supplier(fu) && is_ind_consumer(fv)))
                && fu != fv;
            if is_ind {
                let step = gi(cfg, "industrial_feed_step_bp", 1_500);
                industrial_feed_bon_bp =
                    (industrial_feed_bon_bp + step).min(gi(cfg, "industrial_feed_cap_bp", 3_000));
                links.push(json!({
                    "from_cell": u,
                    "to_cell": v,
                    "kind": "industrial_feed_loop",
                    "effect_bp": step,
                    "cookoff_warning": false,
                    "note_zh": format!("工业舱 #{u} ↔ #{v} 合金超导直供流水线 (+15% 随舰精密部件与损管备件自造率)"),
                }));
            }
        }
    }

    for hc in &cells {
        let hid = hc.cell_id;
        if hc.fitout == "civilian_habitat_city" && !direct_hot_hab.contains(&hid) {
            let mut buffered_from: Option<usize> = None;
            if let Some(nbs) = neighbors_of.get(&hid) {
                for &bid in nbs {
                    if let Some(bc) = cell_by_id.get(&bid) {
                        if is_heat_buffer(&bc.fitout) {
                            let touches_reactor = neighbors_of.get(&bid).is_some_and(|bnbs| {
                                bnbs.iter().any(|&rid| {
                                    cell_by_id
                                        .get(&rid)
                                        .is_some_and(|rc| rc.fitout == "fusion_reactor_core")
                                })
                            });
                            if touches_reactor {
                                buffered_from = Some(bid);
                                break;
                            }
                        }
                    }
                }
            }
            if let Some(bf) = buffered_from {
                let step = gi(cfg, "habitat_heating_step_bp", 800);
                habitat_heating_bon_bp =
                    (habitat_heating_bon_bp + step).min(gi(cfg, "habitat_heating_cap_bp", 1_600));
                links.push(json!({
                    "from_cell": bf,
                    "to_cell": hid,
                    "kind": "waste_heat_district_heating",
                    "effect_bp": step,
                    "cookoff_warning": false,
                    "note_zh": format!("缓冲舱 #{bf} 将反应堆余热导入居住社区 #{hid} (+8% 维生舒适度与补给节能)"),
                }));
            }
        }
    }

    let cookoff_cells: Vec<i64> = (0..cell_count)
        .filter(|cid| cookoff_set.contains(cid))
        .map(|cid| cid as i64)
        .collect();
    let has_cookoff = !cookoff_cells.is_empty();

    let skus = ctx.get("skus");
    let get_sku = |key: &str, fb_id: &str| -> (String, String, i64) {
        if let Some(node) = skus.and_then(|s| s.get(key)).filter(|v| v.is_object()) {
            (
                gs(Some(node), "id"),
                gs(Some(node), "subtype"),
                gi(Some(node), "fom_bp", 10_000),
            )
        } else {
            (fb_id.to_string(), String::new(), 10_000)
        }
    };
    let s_thruster = get_sku("thruster", "comp_gen0_thruster");
    let s_reactor = get_sku("reactor", "comp_gen0_fusion_reactor");
    let mut s_hull = get_sku("hull_honeycomb", "comp_gen0_shell_ceramic");
    if honeycomb_shell < open_bay_shell
        && skus.and_then(|s| s.get("hull_open")).is_some_and(Value::is_object)
    {
        s_hull = get_sku("hull_open", "comp_gen0_shell_open");
    }
    let s_radiator = get_sku("radiator", "comp_gen0_radiator");
    let s_control = get_sku("control", "comp_gen0_avionics");
    let s_heavy_w = get_sku("heavy_weapon", "comp_gen0_railgun");
    let s_pd_w = get_sku("pd_weapon", "comp_gen0_pd");
    let s_hab = get_sku("hab_cabin", "comp_gen0_crew_hab");
    let s_cargo = get_sku("cargo_cabin", "comp_gen0_cargo");

    let thruster_d = clamp_i64(s_thruster.2 - 10_000, 0, 3_500);
    let reactor_d = clamp_i64(s_reactor.2 - 10_000, 0, 3_500);
    let hull_d = clamp_i64(s_hull.2 - 10_000, 0, 3_500);
    let radiator_d = clamp_i64(s_radiator.2 - 10_000, 0, 3_500);
    let control_d = clamp_i64(s_control.2 - 10_000, 0, 3_500);
    let heavy_w_d = clamp_i64(s_heavy_w.2 - 10_000, 0, 3_500);
    let pd_w_d = clamp_i64(s_pd_w.2 - 10_000, 0, 3_500);
    let cabin_d = clamp_i64(s_hab.2 - 10_000, 0, 3_500);

    let fo_val = |fo_key: &str, field: &str, fb: i64| -> i64 {
        gi(fitouts_cfg.and_then(|f| f.get(fo_key)), field, fb)
    };
    let cell_total = cells.len() as i64;
    let power_unit = (((gi(cfg, "reactor_base_power_milli", 0)
        * mass_scale
        * gi(ch_cfg, "reactor_scale_density_bp", 10_000))
        / 10_000)
        * (10_000 + reactor_d))
        / 10_000;
    let power_gen_milli =
        (reactor * power_unit + refinery * (gi(cfg, "refinery_aux_power_milli", 0) * mass_scale))
            .max(0);

    let unit_to_milli_tons = gi(cfg, "unit_to_milli_tons", 1_000);
    let ws_pwr_u = fo_val("shipboard_component_workshop", "power_draw_unit_milli", 0);
    let ws_heat_u = fo_val("shipboard_component_workshop", "heat_gen_unit_milli", 0);
    let ws_dry_u = fo_val("shipboard_component_workshop", "equip_dry_mass_units", 0);
    let ws_pay_u = fo_val("shipboard_component_workshop", "payload_mass_units", 0);
    let workshop_power_draw_milli = comp_workshop * ws_pwr_u * mass_scale;
    let workshop_heat_gen_milli = comp_workshop * ws_heat_u * mass_scale;
    let workshop_industrial_mass_milli =
        comp_workshop * (ws_dry_u + ws_pay_u) * mass_scale * unit_to_milli_tons;
    let fab_base = match chassis {
        "capital" => fo_val("shipboard_component_workshop", "daily_component_fab_capital_milli", 0),
        "titan" => fo_val("shipboard_component_workshop", "daily_component_fab_titan_milli", 0),
        _ => 0,
    };
    let daily_component_fab_rating_milli =
        ((comp_workshop * fab_base) * (10_000 + industrial_feed_bon_bp)) / 10_000;

    let base_power_draw_milli = ((gi(cfg, "base_hull_power_draw_milli", 0)
        + engine * fo_val("magnetic_torch_engine", "power_draw_unit_milli", 0)
        + bridge * fo_val("armored_command_bridge", "power_draw_unit_milli", 0)
        + firecontrol * fo_val("fire_control_supercomputer", "power_draw_unit_milli", 0)
        + habitat * fo_val("civilian_habitat_city", "power_draw_unit_milli", 0)
        + promenade * fo_val("star_commercial_promenade", "power_draw_unit_milli", 0)
        + factory * fo_val("shipboard_arms_factory", "power_draw_unit_milli", 0)
        + comp_workshop * ws_pwr_u
        + refinery * fo_val("heavy_ore_solar_refinery", "power_draw_unit_milli", 0)
        + hangar * fo_val("assault_shuttle_hangar", "power_draw_unit_milli", 0)
        + hospital * fo_val("field_hospital_bio_lab", "power_draw_unit_milli", 0)
        + marine * fo_val("heavy_marine_barracks", "power_draw_unit_milli", 0)
        + radiator * fo_val("thermal_radiator_wing", "power_draw_unit_milli", 0))
        * mass_scale)
        .max(1_000);
    let weapon_power_draw_milli = ((heavy_gun
        * fo_val("heavy_turret_or_spinal_mount", "power_draw_unit_milli", 0)
        + spinal_supergun * gi(cfg, "spinal_extra_power_milli", 0)
        + pd * fo_val("point_defense_array", "power_draw_unit_milli", 0))
        * mass_scale)
        .max(0);

    let passive_cooling = (gi(cfg, "passive_cooling_base_milli", 0)
        + cell_total * gi(cfg, "passive_cooling_per_cell_milli", 0))
        * mass_scale;
    let rad_unit_cool = (((gi(cfg, "radiator_base_cooling_milli", 0)
        * mass_scale
        * gi(ch_cfg, "radiator_scale_eff_bp", 10_000))
        / 10_000)
        * (10_000 + ((radiator_d * 115) / 100)))
        / 10_000;
    let heat_diss_milli = (passive_cooling + radiator * rad_unit_cool).max(1_000);

    let reactor_heat_u = (((fo_val("fusion_reactor_core", "heat_gen_unit_milli", 0)
        * gi(ch_cfg, "reactor_waste_heat_scale_bp", 10_000))
        / 10_000)
        * (10_000 - ((reactor_d * 35) / 100)))
        / 10_000;
    let base_heat_gen_milli = ((gi(cfg, "base_hull_heat_milli", 0)
        + reactor * reactor_heat_u
        + engine * fo_val("magnetic_torch_engine", "heat_gen_unit_milli", 0)
        + firecontrol * fo_val("fire_control_supercomputer", "heat_gen_unit_milli", 0)
        + factory * fo_val("shipboard_arms_factory", "heat_gen_unit_milli", 0)
        + comp_workshop * ws_heat_u
        + refinery * fo_val("heavy_ore_solar_refinery", "heat_gen_unit_milli", 0)
        + habitat * fo_val("civilian_habitat_city", "heat_gen_unit_milli", 0))
        * mass_scale)
        .max(1_000);
    let weapon_heat_gen_milli = ((heavy_gun
        * fo_val("heavy_turret_or_spinal_mount", "heat_gen_unit_milli", 0)
        + spinal_supergun * gi(cfg, "spinal_extra_heat_milli", 0)
        + pd * fo_val("point_defense_array", "heat_gen_unit_milli", 0))
        * mass_scale)
        .max(0);

    let power_duty_bp = if weapon_power_draw_milli == 0 {
        if power_gen_milli < base_power_draw_milli {
            clamp_i64(
                (power_gen_milli * 10_000) / base_power_draw_milli.max(1),
                400,
                10_000,
            )
        } else {
            10_000
        }
    } else if power_gen_milli <= base_power_draw_milli {
        clamp_i64(
            (power_gen_milli * 1_200) / base_power_draw_milli.max(1),
            250,
            1_200,
        )
    } else {
        clamp_i64(
            ((power_gen_milli - base_power_draw_milli) * 10_000) / weapon_power_draw_milli,
            400,
            10_000,
        )
    };
    let thermal_duty_bp = if weapon_heat_gen_milli > 0 {
        if heat_diss_milli <= base_heat_gen_milli {
            clamp_i64(
                (heat_diss_milli * 1_800) / base_heat_gen_milli.max(1),
                350,
                1_800,
            )
        } else {
            clamp_i64(
                ((heat_diss_milli - base_heat_gen_milli) * 10_000) / weapon_heat_gen_milli,
                500,
                10_000,
            )
        }
    } else {
        10_000
    };
    let duty_cycle_bp = power_duty_bp.min(thermal_duty_bp);

    let prop_units = cell_total * gi(cfg, "propellant_per_cell_units", 0)
        + engine * gi(cfg, "propellant_per_engine_units", 0)
        + reactor * gi(cfg, "propellant_per_reactor_units", 0);
    let cargo_payload_units = (total_payload_and_prop_units
        - engine * fo_val("magnetic_torch_engine", "payload_mass_units", 0)
        - reactor * fo_val("fusion_reactor_core", "payload_mass_units", 0))
        .max(0);
    let dry_mass_milli = (total_dry_units * mass_scale * unit_to_milli_tons).max(25_000);
    let propellant_milli = (prop_units * mass_scale * unit_to_milli_tons).max(15_000);
    let cargo_mass_milli = (cargo_payload_units * mass_scale * unit_to_milli_tons).max(0);
    let wet_mass_milli = dry_mass_milli + propellant_milli;
    let full_loaded_wet_milli = wet_mass_milli + cargo_mass_milli;

    let raw_eng_u = port_eng_u + spine_eng_u + stbd_eng_u;
    let asym_u = (port_eng_u - stbd_eng_u).abs();
    let trim_loss_bp = if raw_eng_u > 0 {
        clamp_i64(
            (asym_u * gi(cfg, "trim_asym_mult_bp", 0)) / raw_eng_u,
            0,
            gi(cfg, "trim_max_bp", 3_500),
        )
    } else {
        0
    };
    let trim_note_zh = if trim_loss_bp >= gi(cfg, "trim_note_min_bp", 100) {
        format!(
            "偏心推力自动降推纠偏：左舷 ({port_eng_u}) 与右舷 ({stbd_eng_u}) 喷管推力不对称，矢量配平损失 -{}.{}% 直线推力",
            trim_loss_bp / 100,
            (trim_loss_bp % 100) / 10
        )
    } else {
        String::new()
    };

    let eng_pow_need =
        (engine * gi(cfg, "engine_power_need_per_cell_milli", 1) * mass_scale).max(1);
    let eng_pow_cov_bp = clamp_i64((power_gen_milli * 10_000) / eng_pow_need, 1_500, 11_500);
    let (ve_rd_bp, thrust_rd_bp) = if thruster_d > 0 {
        if s_thruster.1 == "ion_cruiser" || s_thruster.1.starts_with("ion") {
            (10_000 + thruster_d, 10_000 + (thruster_d * 40) / 100)
        } else {
            (10_000 + (thruster_d * 45) / 100, 10_000 + thruster_d)
        }
    } else {
        (10_000, 10_000)
    };
    let exhaust_vel_milli =
        (((gi(ch_cfg, "base_ve_milli", 1_000) * (10_000 + (engine_direct_feed_bp / 3))) / 10_000)
            * ve_rd_bp)
            / 10_000;
    let raw_thrust_milli = if engine > 0 {
        let bt = i128::from(raw_eng_u)
            * i128::from(mass_scale)
            * i128::from(gi(cfg, "base_thrust_per_unit", 0));
        let ps1 = (bt * i128::from(eng_pow_cov_bp)) / 10_000;
        let ps2 = (ps1 * i128::from(gi(ch_cfg, "nozzle_scale_bonus_bp", 10_000))) / 10_000;
        let ps3 = (ps2 * i128::from(10_000 + engine_direct_feed_bp)) / 10_000;
        ((ps3 * i128::from(thrust_rd_bp)) / 10_000) as i64
    } else {
        0
    };
    let eff_thrust_milli =
        ((i128::from(raw_thrust_milli) * i128::from(10_000 - trim_loss_bp)) / 10_000) as i64;
    let (accel_milli, loaded_accel_milli, ln_ratio_milli) = if engine > 0 {
        (
            clamp_i64(
                ((i128::from(eff_thrust_milli) * 1_000) / i128::from(wet_mass_milli.max(1))) as i64,
                500,
                18_000,
            ),
            clamp_i64(
                ((i128::from(eff_thrust_milli) * 1_000) / i128::from(full_loaded_wet_milli.max(1)))
                    as i64,
                400,
                18_000,
            ),
            ln_milli_ratio_baked(wet_mass_milli, dry_mass_milli.max(1)),
        )
    } else {
        (0, 0, 0)
    };
    let delta_v_milli = mul_div_round(exhaust_vel_milli, ln_ratio_milli, 1_000).max(0);
    let cruise_speed_milli = accel_milli + (delta_v_milli * 2) / 5;
    let single_hop_days = if accel_milli > 0 {
        (gi(cfg, "hop_base_days", 12) - (accel_milli / gi(cfg, "hop_accel_div", 1_000).max(1)))
            .max(gi(cfg, "hop_min_days", 2))
    } else {
        30
    };
    let max_full_load_hops = delta_v_milli / gi(cfg, "hop_dv_cost_milli", 550).max(1);
    let angular_agility_bp = if engine > 0 {
        clamp_i64(
            (accel_milli * gi(cfg, "agility_accel_mult", 1_000))
                / (gi(ch_cfg, "radius_gyration_sq", 1).max(1) * 1_000),
            180,
            9_800,
        )
    } else {
        0
    };

    let (ctrl_auto_bp, ctrl_ew_bp, ctrl_cmd_bp, ctrl_acc_bp) = if control_d > 0 {
        if s_control.1.contains("ew") || s_control.1.contains("manual") {
            (
                (control_d * 20) / 100,
                (control_d * 45) / 100,
                control_d / 4,
                10_000 + (control_d * 20) / 100,
            )
        } else {
            (
                (control_d * 55) / 100,
                control_d / 4,
                control_d / 8,
                10_000 + (control_d * 30) / 100,
            )
        }
    } else {
        (0, 0, 0, 10_000)
    };
    let fc_per = gi(cfg, "firecontrol_auto_per_cell_bp", 1_200);
    let eff_auto_cut_bp = if ctrl_auto_bp > 0 {
        (firecontrol * fc_per + ctrl_auto_bp).min(gi(cfg, "firecontrol_auto_rd_cap_bp", 4_800))
    } else {
        (firecontrol * fc_per).min(gi(cfg, "firecontrol_auto_base_cap_bp", 3_600))
    };
    let total_watch_crew =
        ((((raw_watch_crew * (10_000 - eff_auto_cut_bp)) / 10_000) + 500) / 1_000).max(1) * 1_000;
    let pop_cap = civilian_cap_persons + marine_cap_persons + total_watch_crew;

    let is_thermal_route = heavy_w_d > 0
        && (s_heavy_w.1.contains("laser") || s_heavy_w.1.contains("point_defense"));
    let weapon_rd_fp_bp = if heavy_w_d > 0 {
        10_000 + (heavy_w_d * if is_thermal_route { 75 } else { 85 }) / 100
    } else {
        10_000
    };
    let w_fp_bp = gi(ch_cfg, "weapon_scale_fp_bp", 10_000);
    let raw_peak_base = ((heavy_gun * ((gi(cfg, "gun_fire_base_milli", 0) * mass_scale * w_fp_bp) / 10_000)
        + spinal_supergun * ((gi(cfg, "spinal_fire_extra_milli", 0) * mass_scale * w_fp_bp) / 10_000)
        + pd * ((gi(cfg, "pd_fire_base_milli", 0) * mass_scale * w_fp_bp) / 10_000)
        + hangar * ((gi(cfg, "hangar_fire_base_milli", 0) * mass_scale * w_fp_bp) / 10_000))
        * (10_000 + weapon_direct_feed_bp))
        / 10_000;
    let raw_peak_fp = (((raw_peak_base * weapon_rd_fp_bp) / 10_000) * ctrl_acc_bp) / 10_000;
    let sustained_fp = (raw_peak_fp * duty_cycle_bp) / 10_000;

    let (armor_rd_bp, hp_rd_bp, hull_kin_res_bon) = if hull_d > 0 {
        if s_hull.1.contains("nanoweave") {
            (10_000 + (hull_d * 35) / 100, 10_000 + (hull_d * 40) / 100, hull_d / 8)
        } else {
            (10_000 + hull_d, 10_000 + (hull_d * 85) / 100, hull_d / 4)
        }
    } else {
        (10_000, 10_000, 0)
    };
    let occupied_cnt = cell_total - (empty_corridor_cells.len() as i64);
    let armor_milli = (((((gi(cfg, "armor_base_milli", 0)
        + citadel_shell * gi(cfg, "armor_citadel_milli", 0)
        + honeycomb_shell * gi(cfg, "armor_honeycomb_milli", 0)
        + occupied_cnt * gi(cfg, "armor_occupied_cell_milli", 0))
        * mass_scale)
        * gi(ch_cfg, "armor_scale_bp", 10_000))
        / 10_000)
        * armor_rd_bp
        / 10_000)
        .max(10_000);
    let max_hp_milli = (((((gi(cfg, "hp_base_milli", 0)
        + honeycomb_shell * gi(cfg, "hp_honeycomb_milli", 0)
        + citadel_shell * gi(cfg, "hp_citadel_milli", 0)
        + open_bay_shell * gi(cfg, "hp_open_bay_milli", 0)
        + occupied_cnt * gi(cfg, "hp_occupied_cell_milli", 0))
        * mass_scale)
        * gi(ch_cfg, "hp_scale_bp", 10_000))
        / 10_000)
        * hp_rd_bp
        / 10_000)
        .max(60_000);

    let cargo_cube_bp = gi(ch_cfg, "cargo_cube_scale_bp", 10_000);
    let cargo_cap_milli = (((cargo * gi(cfg, "cargo_racks_cap_milli", 0)
        + promenade * gi(cfg, "cargo_promenade_cap_milli", 0)
        + refinery * gi(cfg, "cargo_refinery_cap_milli", 0)
        + factory * gi(cfg, "cargo_factory_cap_milli", 0)
        + comp_workshop * gi(cfg, "cargo_workshop_cap_milli", 0))
        * mass_scale)
        * cargo_cube_bp)
        / 10_000;
    let comm_inc_milli =
        ((promenade * gi(cfg, "promenade_port_income_milli", 0) * mass_scale) * cargo_cube_bp)
            / 10_000;
    let underway_repair_bp = clamp_i64(
        ((factory * gi(cfg, "underway_repair_factory_bp", 0)
            + comp_workshop * gi(cfg, "underway_repair_workshop_bp", 0)
            + refinery * gi(cfg, "underway_repair_refinery_bp", 0))
            * (10_000 + industrial_feed_bon_bp))
            / 10_000,
        0,
        12_000,
    );

    // BOM & cost
    let proc_id = ctx.get("process_id").and_then(Value::as_str).unwrap_or("proc_standard");
    let keel_id = ctx.get("keel_material").and_then(Value::as_str).unwrap_or("standard_steel");
    let proc_spec = mb
        .and_then(|m| m.get("processes"))
        .and_then(|p| p.get(proc_id).or_else(|| p.get("proc_standard")));
    let keel_spec = mb
        .and_then(|m| m.get("keel_materials"))
        .and_then(|k| k.get(keel_id).or_else(|| k.get("standard_steel")));
    let girder_alloy_bp = if ctx
        .get("reinforce_steel_girders")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        gi(
            mb.and_then(|m| m.get("structural_graph_params")),
            "girder_alloy_cost_bp",
            10_000,
        )
    } else {
        10_000
    };
    let mut alloys_m = gi(cfg, "bom_base_alloys", 0) * mass_scale;
    let mut armor_m = gi(cfg, "bom_base_armor", 0) * mass_scale;
    let mut comp_m = gi(cfg, "bom_base_composites", 0) * mass_scale;
    let mut sc_m = gi(cfg, "bom_base_sc", 0) * mass_scale;
    let mut mach_m = gi(cfg, "bom_base_machinery", 4_000) * mass_scale;
    let fitout_mach_cell = gi(cfg, "bom_fitout_machinery_per_cell", 450);
    let mut ai_m = gi(cfg, "bom_base_ai_cores", 2_000) * mass_scale;
    let mut energy_m = gi(cfg, "bom_base_energy", 0) * mass_scale;
    let mut cg_m = 0i64;
    let mut labor_h = gi(ch_cfg, "base_labor_hours", 60);
    let labor_scale = isqrt_i64(mass_scale * 4) * gi(ch_cfg, "cell_labor_mult", 1);
    for c in &cells {
        if !c.shell.is_empty() {
            let ss = shells_cfg.and_then(|s| s.get(&c.shell));
            alloys_m += gi(ss, "bom_alloys", 0) * mass_scale;
            armor_m += gi(ss, "bom_armor", 0) * mass_scale;
            comp_m += gi(ss, "bom_composites", 0) * mass_scale;
            labor_h += gi(ss, "bom_labor", 0) * labor_scale;
        }
        if !c.fitout.is_empty() {
            let bw = fitouts_cfg
                .and_then(|f| f.get(&c.fitout))
                .and_then(|f| f.get("bom_weights"));
            alloys_m += gi(bw, "alloys", 0) * mass_scale;
            armor_m += gi(bw, "armor", 0) * mass_scale;
            comp_m += gi(bw, "composites", 0) * mass_scale;
            sc_m += gi(bw, "superconductors", 0) * mass_scale;
            mach_m += fitout_mach_cell * mass_scale;
            ai_m += gi(bw, "ai_cores", 0) * mass_scale;
            energy_m += gi(bw, "energy", 0) * mass_scale;
            cg_m += gi(bw, "consumer_goods", 0) * mass_scale;
            labor_h += gi(bw, "labor", 0) * labor_scale;
        }
    }
    comp_m = (comp_m * gi(keel_spec, "composites_mult_bp", 10_000)) / 10_000;
    sc_m += gi(keel_spec, "extra_sc_per_scale", 0) * mass_scale;
    alloys_m = (alloys_m * girder_alloy_bp) / 10_000;
    let p_bp = gi(proc_spec, "cost_mult_bp", 10_000);
    let k_bp = gi(keel_spec, "cost_mult_bp", 10_000);
    let h_bp = gi(ch_cfg, "hull_economy_cost_bp", 10_000);
    let scale3 = |m: i64| -> i64 {
        ((((((m * p_bp) / 10_000) * k_bp) / 10_000) * h_bp) / 10_000).max(1_000)
    };
    let al_q = scale3(alloys_m);
    let ar_q = scale3(armor_m);
    let co_q = scale3(comp_m);
    let sc_q = scale3(sc_m);
    let ma_q = scale3(mach_m);
    let ai_q = if ai_m > 0 { scale3(ai_m) } else { 0 };
    let en_q = scale3(energy_m);
    let cg_q = if cg_m > 0 { scale3(cg_m) } else { 0 };
    let mut bom_milli = serde_json::Map::new();
    bom_milli.insert("alloys".to_string(), json!(al_q));
    bom_milli.insert("armor_plate".to_string(), json!(ar_q));
    bom_milli.insert("composites".to_string(), json!(co_q));
    bom_milli.insert("superconductors".to_string(), json!(sc_q));
    bom_milli.insert("machinery".to_string(), json!(ma_q));
    bom_milli.insert("energy".to_string(), json!(en_q));
    if ai_q > 0 {
        bom_milli.insert("ai_cores".to_string(), json!(ai_q));
    }
    if cg_q > 0 {
        bom_milli.insert("consumer_goods".to_string(), json!(cg_q));
    }
    let final_labor = clamp_i64((labor_h * p_bp) / 10_000, 60, 4_000_000);
    let bom_cost_raw = al_q * gi(cfg, "price_alloys", 0)
        + ar_q * gi(cfg, "price_armor_plate", 0)
        + co_q * gi(cfg, "price_composites", 0)
        + sc_q * gi(cfg, "price_superconductors", 0)
        + ma_q * gi(cfg, "price_machinery", 10)
        + ai_q * gi(cfg, "price_ai_cores", 12)
        + en_q * gi(cfg, "price_energy", 0)
        + cg_q * gi(cfg, "price_consumer_goods", 0);
    let estimated_cost_milli =
        (bom_cost_raw + final_labor * gi(cfg, "price_labor_hour", 0))
            .max(gi(cfg, "min_estimated_cost_milli", 10_000));

    let launch_safe = ctx.get("launch_safe").and_then(Value::as_bool).unwrap_or(false);
    let max_edge_util_bp = ctx.get("max_edge_util_bp").and_then(Value::as_i64).unwrap_or(0);
    let rows = gi(ch_cfg, "grid_rows", 2) as usize;

    // Frontline sim
    let fcfg = cfg.and_then(|c| c.get("frontline_sim"));
    let salvo_per_col = gi(fcfg, "salvo_per_col", 0) * mass_scale;
    let missile_salvo = (gi(fcfg, "missile_salvo_base", 0) * mass_scale
        - pd * gi(fcfg, "pd_missile_intercept", 0) * mass_scale)
        .max(0);
    let mut fl_breached_set: BTreeSet<usize> = BTreeSet::new();
    let mut fl_depress_set: BTreeSet<usize> = BTreeSet::new();
    let mut core_intact = true;
    let mut empty_penetrations = 0i64;
    for col in 0..3usize {
        let mut rem = salvo_per_col + (missile_salvo / 3);
        for row in 0..rows {
            if rem <= 0 {
                break;
            }
            let cid = row * 3 + col;
            let cell = cell_by_id.get(&cid);
            let sh = cell.map(|c| c.shell.as_str()).unwrap_or("");
            if sh.is_empty() {
                if row == 0 {
                    empty_penetrations += 1;
                }
            } else {
                let stop_power =
                    gi(shells_cfg.and_then(|s| s.get(sh)), "frontline_stop_power_factor", 80)
                        * mass_scale;
                if rem > stop_power {
                    fl_breached_set.insert(cid);
                    if sh == "open_mega_bay" {
                        fl_depress_set.insert(cid);
                    }
                    let fo = cell.map(|c| c.fitout.as_str()).unwrap_or("");
                    if fo == "fusion_reactor_core" || fo == "armored_command_bridge" {
                        core_intact = false;
                    }
                    rem -= stop_power;
                } else {
                    rem = 0;
                }
            }
        }
    }
    let fl_breached: Vec<i64> = (0..cell_count)
        .filter(|c| fl_breached_set.contains(c))
        .map(|c| c as i64)
        .collect();
    let fl_depress: Vec<i64> = (0..cell_count)
        .filter(|c| fl_depress_set.contains(c))
        .map(|c| c as i64)
        .collect();
    let lock_mult_bp = gi(fcfg, "lock_base_bp", 10_000)
        + bridge.min(2) * gi(fcfg, "lock_bridge_bp", 0)
        + firecontrol.min(2) * gi(fcfg, "lock_firecontrol_bp", 0);
    let round1_fp = if duty_cycle_bp < gi(fcfg, "burst_min_duty_bp", 8_500) {
        (raw_peak_fp * duty_cycle_bp * 13) / 100_000
    } else {
        raw_peak_fp
    };
    let six_round_avg_fp = (round1_fp + sustained_fp * 5) / 6;
    let effective_dps = (six_round_avg_fp * lock_mult_bp) / 10_000;
    let breach_pen = (fl_breached.len() as i64) * gi(fcfg, "breach_pen_bp", 0)
        + (fl_depress.len() as i64) * gi(fcfg, "depress_pen_bp", 0);
    let core_pen = if core_intact { 0 } else { gi(fcfg, "core_lost_pen_bp", 0) };
    let struct_pen = if launch_safe { 0 } else { gi(fcfg, "unsafe_pen_bp", 0) };
    let fl_survival_bp =
        clamp_i64((10_000 - (breach_pen + core_pen + struct_pen)).max(0), 800, 9_900);
    let ref_peer_dps =
        ((gi(fcfg, "ref_peer_dps_base", 1) * mass_scale * w_fp_bp) / 10_000).max(1);
    let dps_ratio_bp = clamp_i64((effective_dps * 6_500) / ref_peer_dps, 0, 8_500);
    let fl_score_bp = clamp_i64(
        (fl_survival_bp * gi(fcfg, "survival_weight_pct", 50)
            + dps_ratio_bp * gi(fcfg, "dps_weight_pct", 50))
            / 100,
        400,
        10_000,
    );
    let mut fl_highlights = Vec::new();
    if duty_cycle_bp < 7_500 && raw_peak_fp > 0 {
        fl_highlights.push(format!(
            "供能/排热不足：火炮轮流降频开火（持续占空比仅 {}.{}%），有效持续火力大幅缩水",
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10
        ));
    } else if raw_peak_fp > 0 {
        fl_highlights.push(format!(
            "供电与热控充沛：6 回合主炮持续占空比 {}.{}%，有效火力 {} kMW",
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10,
            effective_dps / 1_000
        ));
    }
    if empty_penetrations > 0 {
        fl_highlights.push(format!(
            "舰首存在 {empty_penetrations} 处留空骨架走廊，敌方穿甲弹零阻挡直穿内层舱段！"
        ));
    }
    if has_cookoff && !core_intact {
        fl_highlights.push("核心井遭重创触发邻舱高能殉爆波及警告！".to_string());
    } else if core_intact {
        fl_highlights.push("正面装甲与蜂窝隔舱成功遮挡中轴反应堆与中央舰桥。".to_string());
    }
    let fl_sim = json!({
        "scenario_id": "frontline_battle",
        "title_zh": "正面主力交火",
        "score_bp": fl_score_bp,
        "survival_bp": fl_survival_bp,
        "payload_or_dps_metric": effective_dps.max(0),
        "core_or_bridge_held": core_intact,
        "breached_cells": fl_breached,
        "depressurized_cells": fl_depress,
        "highlights": fl_highlights,
    });

    // Boarding sim
    let bcfg = cfg.and_then(|c| c.get("boarding_sim"));
    let intercept_bp = clamp_i64(
        pd * gi(bcfg, "pd_intercept_bp", 0)
            + hangar * gi(bcfg, "hangar_intercept_bp", 0)
            + (sustained_fp / (gi(bcfg, "fp_intercept_div", 1) * mass_scale).max(1))
                * gi(bcfg, "fp_intercept_step_bp", 0),
        0,
        gi(bcfg, "max_intercept_bp", 8_000),
    );
    let raiders_landed = (10_000 - intercept_bp).max(2_200);
    let mut bd_breached: Vec<i64> = Vec::new();
    let mut bd_depress_set: BTreeSet<usize> = BTreeSet::new();
    let mut corridor_rush_pen = 0i64;
    let mut honeycomb_choke_def = 0i64;
    let mut civ_exposed_loss = 0i64;
    let mid_row = rows / 2;
    for flank_col in [0usize, 2usize] {
        let entry_cid = mid_row * 3 + flank_col;
        bd_breached.push(entry_cid as i64);
        let entry = cell_by_id.get(&entry_cid);
        let sh = entry.map(|c| c.shell.as_str()).unwrap_or("");
        if sh.is_empty() {
            corridor_rush_pen += gi(bcfg, "empty_corridor_rush_pen", 0);
        } else if sh == "open_mega_bay" {
            bd_depress_set.insert(entry_cid);
            corridor_rush_pen += gi(
                shells_cfg.and_then(|s| s.get("open_mega_bay")),
                "boarding_corridor_rush_pen",
                0,
            );
            let fo = entry.map(|c| c.fitout.as_str()).unwrap_or("");
            if fo == "star_commercial_promenade" {
                civ_exposed_loss += gi(bcfg, "promenade_civ_loss", 0);
            } else if fo == "bulk_cargo_racks" {
                civ_exposed_loss += gi(bcfg, "cargo_civ_loss", 0);
            }
            if let (Some(e_cell), Some(nbs)) = (entry, neighbors_of.get(&entry_cid)) {
                for &nb_id in nbs {
                    if let Some(nb_c) = cell_by_id.get(&nb_id) {
                        if e_cell.block_idx >= 0 && nb_c.block_idx == e_cell.block_idx {
                            bd_depress_set.insert(nb_id);
                        }
                    }
                }
            }
        } else {
            honeycomb_choke_def +=
                gi(shells_cfg.and_then(|s| s.get(sh)), "boarding_choke_def", 850);
        }
    }
    let bd_depress: Vec<i64> = (0..cell_count)
        .filter(|c| bd_depress_set.contains(c))
        .map(|c| c as i64)
        .collect();
    let spine_honeycomb = cells
        .iter()
        .filter(|c| c.col == 1 && c.shell == "honeycomb_cell_deck")
        .count() as i64;
    let garrison = gi(bcfg, "base_garrison", 0)
        + marine * gi(bcfg, "marine_garrison", 0)
        + honeycomb_choke_def
        + spine_honeycomb * gi(bcfg, "spine_honeycomb_garrison", 0)
        + hospital * gi(bcfg, "hospital_garrison", 0);
    let eff_push = (raiders_landed + corridor_rush_pen).max(1_000);
    let bridge_held = garrison * 11 >= eff_push * 8;
    let repelled_bp = clamp_i64((garrison * 8_500) / (eff_push + 2_500), 1_000, 9_900);
    let med_mit_bp = if hospital > 0 {
        gi(bcfg, "hospital_mitigation_bp", 10_000)
    } else {
        10_000
    };
    let net_civ_loss = ((civ_exposed_loss + (10_000 - repelled_bp) / 2) * med_mit_bp) / 10_000;
    let bd_survival_bp = clamp_i64(10_000 - net_civ_loss, 1_200, 9_900);
    let bonus_pts = if bridge_held {
        gi(bcfg, "bridge_held_bonus_pts", 0)
    } else {
        0
    };
    let bd_score_bp = clamp_i64((repelled_bp * 50 + bd_survival_bp * 50 + bonus_pts) / 100, 500, 10_000);
    let mut bd_highlights = Vec::new();
    if !bd_depress.is_empty() {
        let dep_str: Vec<String> = bd_depress.iter().map(|x| x.to_string()).collect();
        bd_highlights.push(format!(
            "侧舷通高巨舱 [{}] 破口后整舱瞬间失压且缺乏掩体，跳帮敌军快速突入！",
            dep_str.join(", ")
        ));
    } else {
        bd_highlights.push("外舷蜂窝隔舱/装甲平台破口自动闭锁，成功阻断失压蔓延。".to_string());
    }
    if marine > 0 {
        bd_highlights.push(format!(
            "舰上 {marine} 座重装陆战队兵营依托气密闸门反击，跳帮击退率 {}.{}%",
            repelled_bp / 100,
            (repelled_bp % 100) / 10
        ));
    }
    if hospital > 0 {
        bd_highlights.push("战地医院及时救治失压与巷战伤员，乘员与货损大幅降低 -45%。".to_string());
    }
    let bd_sim = json!({
        "scenario_id": "pirate_boarding",
        "title_zh": "海盗侧舷破舱跳帮",
        "score_bp": bd_score_bp,
        "survival_bp": bd_survival_bp,
        "payload_or_dps_metric": repelled_bp,
        "core_or_bridge_held": bridge_held,
        "breached_cells": bd_breached,
        "depressurized_cells": bd_depress,
        "highlights": bd_highlights,
    });

    // Escape sim
    let ecfg = cfg.and_then(|c| c.get("escape_sim"));
    let speed_bp = clamp_i64(
        (loaded_accel_milli * gi(ecfg, "speed_num", 1)) / gi(ecfg, "speed_den", 1).max(1),
        600,
        9_800,
    );
    let range_bp = clamp_i64(
        (max_full_load_hops * gi(ecfg, "range_num", 1)) / gi(ecfg, "range_den", 1).max(1),
        800,
        9_800,
    );
    let trim_pen_bp = (trim_loss_bp * 3) / 4;
    let struct_pen_bp = if max_edge_util_bp > 10_000 {
        gi(ecfg, "crack_shock_pen_bp", 0)
    } else if max_edge_util_bp > 9_000 {
        gi(ecfg, "orange_shock_pen_bp", 0)
    } else {
        0
    };
    let thermal_pen_bp = if heat_diss_milli < base_heat_gen_milli {
        gi(ecfg, "thermal_plume_pen_bp", 0)
    } else {
        0
    };
    let evade_bonus =
        hospital * gi(ecfg, "hospital_evade_bp", 0) + pd * gi(ecfg, "pd_evade_bp", 0);
    let raw_escape = ((speed_bp * 52 + range_bp * 48) / 100) + evade_bonus
        - trim_pen_bp
        - struct_pen_bp
        - thermal_pen_bp;
    let delivered_bp = clamp_i64(raw_escape, 800, 9_900);
    let escaped_cleanly =
        delivered_bp >= gi(ecfg, "clean_escape_min_bp", 5_000) && max_edge_util_bp <= 10_000;
    let mut esc_highlights = vec![format!(
        "满载紧急加速 {}.{:02}g · 满仓可迂回 {} 跳，货物与居民安全交付率 {}.{}%",
        loaded_accel_milli / 1_000,
        (loaded_accel_milli.abs() % 1_000) / 10,
        max_full_load_hops,
        delivered_bp / 100,
        (delivered_bp % 100) / 10
    )];
    if trim_loss_bp >= 400 {
        esc_highlights.push("偏心喷管导致紧急规避时发生横滚降推，拖慢脱离速度！".to_string());
    }
    if max_edge_util_bp > 10_000 {
        esc_highlights
            .push("主龙骨剪切超限：满载强行拉起过载时发生结构裂纹损伤！".to_string());
    }
    let esc_sim = json!({
        "scenario_id": "leviathan_escape",
        "title_zh": "满载遭遇巨兽逃逸",
        "score_bp": delivered_bp,
        "survival_bp": delivered_bp,
        "payload_or_dps_metric": loaded_accel_milli,
        "core_or_bridge_held": escaped_cleanly,
        "breached_cells": Vec::<i64>::new(),
        "depressurized_cells": Vec::<i64>::new(),
        "highlights": esc_highlights,
    });

    // Classify title
    let pref_hc = ctx
        .get("preferred_hull_class")
        .and_then(Value::as_str)
        .unwrap_or("");
    let fac_c = factory + comp_workshop;
    let armed = (heavy_gun + pd) > 0;
    let trade_score = cargo * 3 + promenade * 3;
    let liner_score = habitat * 3;
    let assault_score = hangar * 4 + marine * 3;
    let ind_score = fac_c * 4 + refinery * 4;
    let war_score = heavy_gun * 4 + pd * 2 + (fl_score_bp / 2_500);
    let (dyn_name, role_arch, mapped_hc): (&str, &str, &str) = match chassis {
        "titan" => {
            if pop_cap >= 1_500_000 && liner_score >= heavy_gun * 2 {
                ("星海移动都会泰坦", "space_city_titan", "battleship")
            } else if ind_score >= 8 {
                ("深空铸造工业泰坦", "industrial_titan", "battleship")
            } else if assault_score >= 10 {
                ("星际远征跳帮母舰泰坦", "assault_titan", "battleship")
            } else {
                ("天穹决战主力泰坦", "dreadnought_titan", "battleship")
            }
        }
        "capital" => {
            if trade_score >= liner_score
                && trade_score >= ind_score
                && trade_score >= assault_score
                && (cargo + promenade) >= 2
            {
                (
                    if armed { "巨型远洋武装商船" } else { "远洋巨型重货方舟" },
                    "armed_merchantman",
                    "battleship",
                )
            } else if liner_score > trade_score
                && liner_score >= ind_score
                && liner_score >= assault_score
                && habitat >= 2
            {
                (
                    if armed { "装甲星际客轮" } else { "星际远洋移民邮轮" },
                    "armed_star_liner",
                    "battleship",
                )
            } else if assault_score >= war_score && hangar >= 1 && marine >= 1 {
                ("跳帮突击母舰", "assault_carrier", "battleship")
            } else if ind_score >= 4 {
                (
                    if fac_c >= refinery && hangar > 0 {
                        "远征军火突击母舰"
                    } else {
                        "深空工业母舰"
                    },
                    "industrial_ark",
                    "battleship",
                )
            } else {
                ("主力决战巨舰", "dreadnought", "battleship")
            }
        }
        "medium" => {
            if habitat >= 2 && liner_score >= trade_score && heavy_gun <= 1 {
                (
                    if armed { "武装星际移民客轮" } else { "边疆生态殖民方舟" },
                    "armed_star_liner",
                    if !pref_hc.is_empty() { pref_hc } else { "colony" },
                )
            } else if trade_score >= 5 {
                ("中型远洋武装商船", "armed_merchantman", "cruiser")
            } else if assault_score >= 6 {
                ("两栖跳帮突击巡洋舰", "assault_carrier", "cruiser")
            } else if ind_score >= 4 {
                ("随队军火支援母舰", "industrial_ark", "cruiser")
            } else {
                ("重装主力巡洋舰", "cruiser_combatant", "cruiser")
            }
        }
        _ => {
            if refinery >= 1 && heavy_gun == 0 {
                (
                    "深空采掘精炼船",
                    "mining_vessel",
                    if !pref_hc.is_empty() { pref_hc } else { "mining" },
                )
            } else if (cargo + promenade) >= 2 && heavy_gun <= 1 {
                (
                    if armed { "轻型武装快运货船" } else { "星际标准物流货船" },
                    "armed_freighter",
                    if !pref_hc.is_empty() { pref_hc } else { "freighter" },
                )
            } else if heavy_gun == 0 && pd <= 1 {
                (
                    "远航深空勘探艇",
                    "survey_cutter",
                    if !pref_hc.is_empty() { pref_hc } else { "survey" },
                )
            } else if heavy_gun >= 2 {
                (
                    "重火力突击驱逐舰",
                    "strike_destroyer",
                    if !pref_hc.is_empty() { pref_hc } else { "destroyer" },
                )
            } else {
                (
                    "高速近防护航舰",
                    "escort_corvette",
                    if !pref_hc.is_empty() { pref_hc } else { "corvette" },
                )
            }
        }
    };

    // Quotes
    let qcfg = cfg.and_then(|c| c.get("customer_quotes"));
    let cell_scale_bp = ((cell_count as i64) * 10_000) / 6;
    let mono_bp = gi(ch_cfg, "monopoly_tier_mult_bp", 10_000);
    let unsafe_bp = if launch_safe {
        10_000
    } else {
        gi(qcfg, "unsafe_mult_bp", 5_000)
    };
    let gun_pen_bp = if (heavy_gun + pd) > 0
        && duty_cycle_bp < gi(qcfg, "gun_waste_duty_threshold_bp", 8_000)
    {
        ((gi(qcfg, "gun_waste_duty_threshold_bp", 8_000) - duty_cycle_bp)
            * gi(qcfg, "gun_waste_slope_pct", 50))
            / 100
    } else {
        0
    };
    let cost_raw = estimated_cost_milli.max(1_000);

    let navy_perf = ((fl_score_bp * gi(qcfg, "navy_w_frontline", 50)
        + bd_score_bp * gi(qcfg, "navy_w_boarding", 25)
        + delivered_bp * gi(qcfg, "navy_w_escape", 25))
        / 100)
        + (underway_repair_bp / 5)
        - gun_pen_bp;
    let navy_rating = clamp_i64(navy_perf, 500, 14_500);
    let navy_anchor = (((gi(qcfg, "navy_anchor_base", 400_000) * mass_scale * cell_scale_bp)
        / 10_000)
        * mono_bp)
        / 10_000;
    let navy_wtp = ((((navy_anchor * navy_rating) / gi(qcfg, "navy_rating_den", 5_800).max(1))
        * unsafe_bp)
        / 10_000)
        .max(10_000);
    let navy_margin = clamp_i64(mul_div_round(navy_wtp - cost_raw, 10_000, cost_raw), -9_500, 35_000);
    let mut navy_reasons = vec![format!(
        "正面主力交火评分 {}.{}% · 侧舷反跳帮评分 {}.{}%",
        fl_score_bp / 100,
        (fl_score_bp % 100) / 10,
        bd_score_bp / 100,
        (bd_score_bp % 100) / 10
    )];
    if gun_pen_bp > 0 {
        navy_reasons.push(format!(
            "扣减虚高无电火炮溢价 (-{}.{}%)：持续供电/散热占空比仅 {}.{}%",
            gun_pen_bp / 100,
            (gun_pen_bp % 100) / 10,
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10
        ));
    }
    if underway_repair_bp > 0 {
        navy_reasons.push(format!(
            "随舰兵工自造弹药备件增益 +{}.{}%",
            underway_repair_bp / 100,
            (underway_repair_bp % 100) / 10
        ));
    }

    let cargo_score = clamp_i64(
        ((cargo_cap_milli * 3_200) / (280_000 * mass_scale).max(1))
            + ((comm_inc_milli * 2_400) / (150_000 * mass_scale).max(1)),
        0,
        7_200,
    );
    let merch_perf = ((cargo_score * gi(qcfg, "merch_w_cargo", 50)
        + delivered_bp * gi(qcfg, "merch_w_escape", 28)
        + bd_score_bp * gi(qcfg, "merch_w_boarding", 22))
        / 100)
        - (gun_pen_bp / 2)
        - (habitat_heat_disc_bp / 3);
    let merch_rating = clamp_i64(merch_perf, 400, 14_500);
    let merch_anchor = (((gi(qcfg, "merch_anchor_base", 360_000) * mass_scale * cell_scale_bp)
        / 10_000)
        * mono_bp)
        / 10_000;
    let merch_wtp = ((((merch_anchor * merch_rating)
        / gi(qcfg, "merch_rating_den", 5_800).max(1))
        * unsafe_bp)
        / 10_000)
        .max(10_000);
    let merch_margin = clamp_i64(
        mul_div_round(merch_wtp - cost_raw, 10_000, cost_raw),
        -9_500,
        35_000,
    );
    let mut merch_reasons = vec![format!(
        "有效远洋货舱 {} 吨 · 巨兽逃逸货物保全率 {}.{}%",
        cargo_cap_milli / 1_000,
        delivered_bp / 100,
        (delivered_bp % 100) / 10
    )];
    if comm_inc_milli > 0 {
        merch_reasons.push(format!(
            "星际商业街靠港创收 +{} Cr/港次",
            comm_inc_milli / 1_000
        ));
    }
    if gun_pen_bp > 0 {
        merch_reasons.push("无效无电炮塔挤占货舱净空并拖累满载逃逸航速，商团大幅压价".to_string());
    }

    let pop_ref = (hab_per_cell * 3).max(1);
    let pax_score = clamp_i64((pop_cap * 5_600) / pop_ref, 0, 7_600);
    let voy_perf = ((pax_score * gi(qcfg, "voy_w_pax", 42)
        + bd_score_bp * gi(qcfg, "voy_w_boarding", 30)
        + delivered_bp * gi(qcfg, "voy_w_escape", 28))
        / 100)
        + (habitat_heating_bon_bp / 2)
        - habitat_heat_disc_bp
        - (gun_pen_bp / 2);
    let voy_rating = clamp_i64(voy_perf, 400, 14_500);
    let voy_anchor = (((gi(qcfg, "voy_anchor_base", 415_000) * mass_scale * cell_scale_bp)
        / 10_000)
        * mono_bp)
        / 10_000;
    let voy_wtp = ((((voy_anchor * voy_rating) / gi(qcfg, "voy_rating_den", 5_800).max(1))
        * unsafe_bp)
        / 10_000)
        .max(10_000);
    let voy_margin = clamp_i64(mul_div_round(voy_wtp - cost_raw, 10_000, cost_raw), -9_500, 35_000);
    let mut voy_reasons = vec![format!(
        "可承载舰城总人口 {pop_cap} 人 · 跳帮与失压乘员存活率 {}.{}%",
        bd_survival_bp / 100,
        (bd_survival_bp % 100) / 10
    )];
    if habitat_heat_disc_bp > 0 {
        voy_reasons.push("反应堆紧贴居住社区引发高温不适，世家与移民团扣减宜居溢价".to_string());
    } else if habitat_heating_bon_bp > 0 {
        voy_reasons.push("缓冲舱余热供暖提升深空宜居度，获远洋客运溢价".to_string());
    }

    let quotes = json!({
        "navy_quote": {
            "buyer_id": "imperial_admiralty",
            "buyer_name_zh": "帝国海军部",
            "willingness_to_pay_milli": navy_wtp,
            "estimated_build_cost_milli": estimated_cost_milli,
            "projected_margin_bp": navy_margin,
            "rating_bp": navy_rating,
            "verdict_zh": format!("定名评估：「{dyn_name}」舰队作战价值"),
            "reasons": navy_reasons,
        },
        "merchant_quote": {
            "buyer_id": "merchant_consortium",
            "buyer_name_zh": "星际远洋贸易财团",
            "willingness_to_pay_milli": merch_wtp,
            "estimated_build_cost_milli": estimated_cost_milli,
            "projected_margin_bp": merch_margin,
            "rating_bp": merch_rating,
            "verdict_zh": format!("定名评估：「{dyn_name}」干线货运与商业价值"),
            "reasons": merch_reasons,
        },
        "voyager_quote": {
            "buyer_id": "chartered_voyager_houses",
            "buyer_name_zh": "行商世家与远洋移民船团",
            "willingness_to_pay_milli": voy_wtp,
            "estimated_build_cost_milli": estimated_cost_milli,
            "projected_margin_bp": voy_margin,
            "rating_bp": voy_rating,
            "verdict_zh": format!("定名评估：「{dyn_name}」移动舰城与武装远航价值"),
            "reasons": voy_reasons,
        },
    });

    let pen_rd_bp = if heavy_w_d > 0 {
        if is_thermal_route {
            10_000 + (heavy_w_d * 40) / 100
        } else {
            10_000 + heavy_w_d
        }
    } else {
        10_000
    };
    let pen_milli = ((((((45_000 + heavy_gun * 28_000 + spinal_supergun * 56_000 + firecontrol * 12_000)
        * isqrt_i64(mass_scale * 100)
        / 10)
        * gi(ch_cfg, "weapon_scale_pen_bp", 10_000))
        / 10_000)
        * pen_rd_bp)
        / 10_000)
        .max(15_000);

    let pd_rd_bp = if pd_w_d > 0 {
        if s_pd_w.1.contains("laser") || s_pd_w.1.contains("point_defense") {
            10_000 + (pd_w_d * 115) / 100
        } else {
            10_000 + (pd_w_d * 50) / 100
        }
    } else {
        10_000
    };
    let pd_intercept_milli = ((pd * 42_000 * mass_scale + hangar * 18_000 * mass_scale) * pd_rd_bp) / 10_000;

    let (kin_share, therm_share) = if is_thermal_route {
        (18i64, 64i64)
    } else if !s_heavy_w.1.contains("missile") {
        let therm_tech_d = radiator_d.max(reactor_d);
        let w_kin = (24 + spinal_supergun * 18 + heavy_gun * 8 + (heavy_w_d / 55)).max(10);
        let w_thm = (22 + radiator * 12 + pd * 7 + (therm_tech_d / 45) + (pd_w_d / 80)).max(10);
        let w_mis = (22
            + firecontrol * 15
            + hangar * 11
            + (control_d / 45)
            + if heavy_gun == 0 { 14 } else { 0 })
        .max(10);
        let w_sum = (w_kin + w_thm + w_mis).max(1);
        let ks = clamp_i64((w_kin * 100) / w_sum, 14, 68);
        let ts = clamp_i64((w_thm * 100) / w_sum, 14, 68).min(86 - ks);
        (ks, ts)
    } else {
        (18, 18)
    };
    let kinetic_fp = ((sustained_fp * kin_share) / 100).max(0);
    let thermal_fp = ((sustained_fp * therm_share) / 100).max(0);
    let missile_fp = (sustained_fp - kinetic_fp - thermal_fp).max(0);

    let (cab_dc_bp, cab_rel_bp, cab_sup_bp, cab_col_bp) = if cabin_d > 0 {
        if s_hab.1.contains("damage") {
            ((cabin_d * 50) / 100, cabin_d / 10, cabin_d / 4, cabin_d / 5)
        } else {
            (cabin_d / 6, cabin_d / 16, (cabin_d * 65) / 100, (cabin_d * 55) / 100)
        }
    } else {
        (0, 0, 0, 0)
    };
    let over_stress_pen = ((max_edge_util_bp - 8_500).max(0) / 5).min(2_500);
    let brownout_pen = if power_gen_milli < base_power_draw_milli { 900 } else { 0 };
    let reliability_bp = clamp_i64(
        (9_350 - over_stress_pen - brownout_pen).max(0) + (hospital * 80).min(250) + cab_rel_bp,
        5_200,
        9_920,
    );
    let base_sup_save = (habitat_heating_bon_bp / 2) + (underway_repair_bp / 4) + hospital * 400;
    let supply_save_bp = if cab_sup_bp == 0 {
        base_sup_save.min(4_800)
    } else {
        (base_sup_save + cab_sup_bp).min(6_500)
    };
    let base_supply = clamp_i64(
        ((1_100 * mass_scale + (pop_cap / 45)) * gi(ch_cfg, "supply_economy_scale_bp", 10_000))
            / 10_000,
        450,
        450_000,
    );
    let supply_per_day_milli = ((base_supply * (10_000 - supply_save_bp)) / 10_000).max(300);

    let mut part_bom: BTreeMap<String, i64> = BTreeMap::new();
    if engine > 0 {
        *part_bom.entry(s_thruster.0).or_insert(0) += engine.max(1);
    }
    if reactor > 0 {
        *part_bom.entry(s_reactor.0).or_insert(0) += reactor.max(1);
    }
    *part_bom.entry(s_hull.0).or_insert(0) += 1;
    if bridge > 0 {
        *part_bom.entry(s_control.0).or_insert(0) += 1;
    }
    if radiator > 0 {
        *part_bom.entry(s_radiator.0).or_insert(0) += radiator;
    }
    if heavy_gun > 0 {
        *part_bom.entry(s_heavy_w.0).or_insert(0) += heavy_gun;
    }
    if pd > 0 {
        *part_bom.entry(s_pd_w.0).or_insert(0) += pd;
    }
    if cargo > 0 {
        *part_bom.entry(s_cargo.0).or_insert(0) += cargo;
    }
    if habitat > 0 {
        *part_bom.entry(s_hab.0).or_insert(0) += habitat;
    }

    let max_structural_mass_milli = if max_edge_util_bp > 0 {
        ((wet_mass_milli * 10_000) / max_edge_util_bp).max(wet_mass_milli / 2)
    } else {
        wet_mass_milli * 2
    };
    let rad_thm_bon = radiator_d / 4;
    let res_scale = gi(ch_cfg, "resist_scale_bonus_bp", 0);
    let kin_res_cap = ((if hull_kin_res_bon == 0 { 4_800 } else { 5_650 }) + res_scale).min(6_800);
    let thm_res_cap = ((if rad_thm_bon == 0 { 4_500 } else { 5_400 }) + res_scale).min(6_400);
    let ew_cap = if ctrl_ew_bp == 0 { 4_500 } else { 5_800 };
    let dc_cap = if cab_dc_bp == 0 { 4_500 } else { 5_800 };
    let cmd_cap = if ctrl_cmd_bp == 0 { 2_400 } else { 3_300 };

    let can_fight = (heavy_gun + pd + hangar) > 0 || sustained_fp >= 8_000;
    let can_board = hangar > 0 || marine > 0 || marine_cap_persons >= 1_000;
    let can_haul = cargo > 0 || promenade > 0 || cargo_cap_milli > 0;
    let can_mine = refinery > 0;
    let can_colonize = habitat > 0 && civilian_cap_persons >= 10_000;
    let can_survey = firecontrol > 0 || (bridge > 0 && heavy_gun == 0 && delta_v_milli >= 4_000);
    let can_voyage_flagship = matches!(chassis, "medium" | "capital" | "titan")
        && open_bay_shell >= 1
        && honeycomb_shell >= 1;
    let mut role_tags_zh = Vec::new();
    if can_fight {
        role_tags_zh.push("武装作战");
    }
    if can_board {
        role_tags_zh.push("跳帮突击");
    }
    if can_haul {
        role_tags_zh.push("远洋货运");
    }
    if can_mine {
        role_tags_zh.push("深空采掘");
    }
    if can_colonize {
        role_tags_zh.push("客运殖民");
    }
    if can_survey {
        role_tags_zh.push("深空勘探");
    }
    if can_voyage_flagship {
        role_tags_zh.push("可改行商旗舰");
    }

    let combat_out = i128::from(sustained_fp)
        + i128::from(max_hp_milli / 8)
        + i128::from((armor_milli * 3) / 4)
        + i128::from(pen_milli / 2);
    let util_out =
        i128::from(cargo_cap_milli / 2) + i128::from(pop_cap * 14) + i128::from(comm_inc_milli / 2);
    let dv_reach_bp = clamp_i64(9_000 + (delta_v_milli / 8), 8_500, 22_000);
    let cost_efficiency_index_bp = clamp_i64(
        ((((combat_out + util_out) * i128::from(dv_reach_bp)) / 10_000)
            * i128::from(gi(cfg, "cost_efficiency_scale_num", 20_000))
            / i128::from(estimated_cost_milli.max(1_000))) as i64,
        2_000,
        99_900,
    );

    let breakthroughs: Vec<String> = ch_cfg
        .and_then(|c| c.get("scale_breakthroughs_zh"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    json!({
        "mapped_hull_class": mapped_hc,
        "dynamic_class_name": dyn_name,
        "role_archetype": role_arch,
        "capabilities": {
            "can_fight": can_fight,
            "can_board": can_board,
            "can_haul": can_haul,
            "can_mine": can_mine,
            "can_colonize": can_colonize,
            "can_survey": can_survey,
            "can_voyage_flagship": can_voyage_flagship,
            "skeleton_immutable": true,
            "role_tags_zh": role_tags_zh,
        },
        "empty_corridor_cells": empty_corridor_cells,
        "population_capacity_persons": pop_cap,
        "civilian_capacity_persons": civilian_cap_persons,
        "marine_capacity_persons": marine_cap_persons,
        "commercial_income_per_port_milli": comm_inc_milli,
        "underway_ammo_repair_bp": underway_repair_bp,
        "component_workshop_cells": clamp_i64(comp_workshop, 0, 255),
        "workshop_power_draw_milli": workshop_power_draw_milli,
        "workshop_heat_gen_milli": workshop_heat_gen_milli,
        "workshop_industrial_mass_milli": workshop_industrial_mass_milli,
        "daily_component_fab_rating_milli": daily_component_fab_rating_milli,
        "cruise_speed_milli": cruise_speed_milli,
        "accel_milli": accel_milli,
        "loaded_accel_milli": loaded_accel_milli,
        "delta_v_milli": delta_v_milli,
        "exhaust_vel_milli": exhaust_vel_milli,
        "single_hop_days": single_hop_days,
        "max_full_load_hops": max_full_load_hops,
        "angular_agility_bp": angular_agility_bp,
        "trim_loss_bp": trim_loss_bp,
        "trim_note_zh": trim_note_zh,
        "power_gen_milli": power_gen_milli,
        "base_power_draw_milli": base_power_draw_milli,
        "weapon_power_draw_milli": weapon_power_draw_milli,
        "heat_diss_milli": heat_diss_milli,
        "base_heat_gen_milli": base_heat_gen_milli,
        "weapon_heat_gen_milli": weapon_heat_gen_milli,
        "duty_cycle_bp": duty_cycle_bp,
        "cookoff_splash_cells": cookoff_cells,
        "adjacency_links": links,
        "frontline_battle_sim": fl_sim,
        "pirate_boarding_sim": bd_sim,
        "leviathan_escape_sim": esc_sim,
        "customer_quotes": quotes,
        "cost_efficiency_index_bp": cost_efficiency_index_bp,
        "scale_breakthroughs": breakthroughs,
        "extra_validation_errors": extra_errors,
        "specs": {
            "dry_mass_milli": dry_mass_milli,
            "wet_mass_milli": wet_mass_milli,
            "armor_milli": armor_milli,
            "firepower_milli": sustained_fp.max(0),
            "penetration_milli": pen_milli,
            "max_hp_milli": max_hp_milli,
            "reliability_bp": reliability_bp,
            "crew_nominal": total_watch_crew,
            "crew_min": (total_watch_crew + 1) / 2,
            "automation_bp": eff_auto_cut_bp,
            "supply_per_day_milli": supply_per_day_milli,
            "labor_hours": final_labor,
            "material_bom_milli": bom_milli,
            "estimated_cost_milli": estimated_cost_milli,
            "max_structural_mass_milli": max_structural_mass_milli,
            "cargo_cap_milli": cargo_cap_milli,
            "mining_yield_bp": (refinery * 2_200).min(8_800),
            "colony_speed_bp": if habitat > 0 { (habitat * 2_400 + cab_col_bp).min(9_900) } else { 0 },
            "screen_bonus_bp": (pd * 1_400).min(5_600),
            "part_bom": part_bom,
            "kinetic_firepower_milli": kinetic_fp,
            "thermal_firepower_milli": thermal_fp,
            "missile_firepower_milli": missile_fp,
            "pd_intercept_milli": pd_intercept_milli,
            "kinetic_resist_bp": (1_200 + citadel_shell * 550 + honeycomb_shell * 350 + res_scale + hull_kin_res_bon).min(kin_res_cap),
            "thermal_resist_bp": (800 + radiator * 550 + res_scale + rad_thm_bon).min(thm_res_cap),
            "evasion_bp": clamp_i64(angular_agility_bp / 4, 120, 2_800),
            "ew_power_bp": (firecontrol * 1_650 + ctrl_ew_bp).min(ew_cap),
            "ew_resist_bp": (1_200 + bridge * 600 + firecontrol * 900 + ctrl_ew_bp).min(ew_cap),
            "damage_control_bp": (honeycomb_shell * 450 + factory * 700 + comp_workshop * 550 + hospital * 500 + cab_dc_bp).min(dc_cap),
            "fleet_cmd_bp": (bridge * 450 + firecontrol * 450 + ctrl_cmd_bp).min(cmd_cap),
            "burst_rounds": if reactor >= 2 || duty_cycle_bp >= 9_500 { 2 } else { 1 },
            "supply_save_bp": supply_save_bp,
        },
    })
}

/// Authoritative Pure-Integer 4-Constraint Evaluator (`evaluate_macro_block_layout`).
pub fn evaluate_macro_block_layout(
    corp: Option<&CorpState>,
    layout: &MacroBlockLayout,
) -> MacroBlockEvaluation {
    evaluate_macro_block_layout_with_data(&CompiledV2Data::official_base(), corp, layout)
}

/// Per-cell Layer 2 `FitOut` BOM weights `(alloys, armor, composites, superconductors, energy, consumer_goods, labor)` read from `data`.
pub fn fitout_bom_weights_with_data(
    data: &CompiledV2Data,
    fo: FitOutKind,
) -> (i128, i128, i128, i128, i128, i128, i128) {
    let base = format!(
        "/shipbuilding/macro_blocks_and_presets/fitouts/{}/bom_weights",
        fo.as_str()
    );
    (
        i128::from(data.i64_at(&format!("{base}/alloys"), 0)),
        i128::from(data.i64_at(&format!("{base}/armor"), 0)),
        i128::from(data.i64_at(&format!("{base}/composites"), 0)),
        i128::from(data.i64_at(&format!("{base}/superconductors"), 0)),
        i128::from(data.i64_at(&format!("{base}/energy"), 0)),
        i128::from(data.i64_at(&format!("{base}/consumer_goods"), 0)),
        i128::from(data.i64_at(&format!("{base}/labor"), 0)),
    )
}

pub fn fitout_bom_weights(fo: FitOutKind) -> (i128, i128, i128, i128, i128, i128, i128) {
    fitout_bom_weights_with_data(CompiledV2Data::official_base_static(), fo)
}

// ============================= 6. 3-Option Structural Fix Advisor =============================

fn build_workshop_constraint_fix_suggestion_with_data(
    data: &Arc<CompiledV2Data>,
    layout: &MacroBlockLayout,
    coords: &[MacroCellCoordDef],
    edges_topo: &[(u8, u8)],
    raw_thrust_units: i128,
    corp: Option<&CorpState>,
) -> StructuralFixSuggestion {
    let mut shell_overrides = BTreeMap::new();
    let mut fitout_overrides = BTreeMap::new();
    let red_crack_bp = data.i64_at(
        "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_red_crack_bp",
        10_000,
    ) as u32;

    if !FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible_with_data(data, layout.chassis)
    {
        let total_engines = layout
            .blocks
            .iter()
            .filter(|b| b.fitout == Some(FitOutKind::MagneticTorchEngine))
            .count();
        let total_reactors = layout
            .blocks
            .iter()
            .filter(|b| b.fitout == Some(FitOutKind::FusionReactorCore))
            .count();
        let total_bridges = layout
            .blocks
            .iter()
            .filter(|b| b.fitout == Some(FitOutKind::ArmoredCommandBridge))
            .count();

        for blk in &layout.blocks {
            if blk.fitout == Some(FitOutKind::ShipboardComponentWorkshop) {
                if blk.shell == HullShellKind::SternNozzleBay && total_engines == 0 {
                    fitout_overrides.insert(blk.anchor_cell, FitOutKind::MagneticTorchEngine);
                } else if blk.shell == HullShellKind::ArmoredCitadelVault && total_reactors == 0 {
                    fitout_overrides.insert(blk.anchor_cell, FitOutKind::FusionReactorCore);
                } else if blk.shell == HullShellKind::ArmoredCitadelVault && total_bridges == 0 {
                    fitout_overrides.insert(blk.anchor_cell, FitOutKind::ArmoredCommandBridge);
                } else {
                    if blk.shell != HullShellKind::OpenMegaBay {
                        shell_overrides.insert(blk.anchor_cell, HullShellKind::OpenMegaBay);
                    }
                    fitout_overrides.insert(blk.anchor_cell, FitOutKind::BulkCargoRacks);
                }
            }
        }
        let mut sug = StructuralFixSuggestion {
            kind: StructuralFixKind::ResolveWorkshopConstraint,
            title_zh: "① 一键适配中小型底盘：将随舰精密部件生产车间平替为「标准大宗货架」".into(),
            detail_zh: "小型 (6格) 与中型 (9格) 船壳无法承载重型超导洁净部件车间，一键替换为大宗货架即可消除底盘跨度违规（若需装随舰精密部件生产车间请切至大型 12 格或泰坦 16 格底盘）".into(),
            cost_tag_zh: "免费改配 · 适配中小型船壳".into(),
            projected_max_util_bp: 0,
            swap_from_cell: None,
            swap_to_cell: None,
            add_honeycomb_cell: None,
            set_reinforce_steel: None,
            set_keel_material: None,
            cell_shell_overrides: shell_overrides,
            cell_fitout_overrides: fitout_overrides,
        };
        let tl = apply_structural_fix_suggestion_with_data(data, layout, &sug);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout_with_data(data, &tl, coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw_with_data(
            data,
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        sug.projected_max_util_bp = u_bp;
        return sug;
    }

    let mut first_workshop_cell = None;
    let other_engines = layout
        .blocks
        .iter()
        .filter(|b| b.fitout == Some(FitOutKind::MagneticTorchEngine))
        .count();
    let other_reactors = layout
        .blocks
        .iter()
        .filter(|b| b.fitout == Some(FitOutKind::FusionReactorCore))
        .count();
    let other_bridges = layout
        .blocks
        .iter()
        .filter(|b| b.fitout == Some(FitOutKind::ArmoredCommandBridge))
        .count();

    for blk in &layout.blocks {
        if blk.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
            && blk.shell != HullShellKind::OpenMegaBay
        {
            if blk.shell == HullShellKind::SternNozzleBay && other_engines == 0 {
                fitout_overrides.insert(blk.anchor_cell, FitOutKind::MagneticTorchEngine);
            } else if blk.shell == HullShellKind::ArmoredCitadelVault && other_reactors == 0 {
                fitout_overrides.insert(blk.anchor_cell, FitOutKind::FusionReactorCore);
            } else if blk.shell == HullShellKind::ArmoredCitadelVault && other_bridges == 0 {
                fitout_overrides.insert(blk.anchor_cell, FitOutKind::ArmoredCommandBridge);
            } else {
                shell_overrides.insert(blk.anchor_cell, HullShellKind::OpenMegaBay);
                if first_workshop_cell.is_none() {
                    first_workshop_cell = Some(blk.anchor_cell);
                }
            }
        }
    }

    if shell_overrides.is_empty() {
        if let Some(target_blk) = layout.blocks.iter().find(|b| {
            b.span_rows == 1
                && b.span_cols == 1
                && !matches!(
                    b.fitout,
                    Some(
                        FitOutKind::MagneticTorchEngine
                            | FitOutKind::FusionReactorCore
                            | FitOutKind::ArmoredCommandBridge
                    )
                )
        }) {
            shell_overrides.insert(target_blk.anchor_cell, HullShellKind::OpenMegaBay);
            fitout_overrides.insert(
                target_blk.anchor_cell,
                FitOutKind::ShipboardComponentWorkshop,
            );
            first_workshop_cell = Some(target_blk.anchor_cell);
        }
    }

    let mut sug = StructuralFixSuggestion {
        kind: StructuralFixKind::ResolveWorkshopConstraint,
        title_zh: "① 一键切换毛坯为「大跨度通高巨舱 (OpenMegaBay)」".into(),
        detail_zh: "将随舰精密部件生产车间所在舱段改焊为无隔柱大跨度通高巨舱，满足超导洁净产线与重型天车跨度需求".into(),
        cost_tag_zh: "一键修复毛坯兼容性".into(),
        projected_max_util_bp: 0,
        swap_from_cell: None,
        swap_to_cell: None,
        add_honeycomb_cell: None,
        set_reinforce_steel: None,
        set_keel_material: None,
        cell_shell_overrides: shell_overrides,
        cell_fitout_overrides: fitout_overrides,
    };

    let tl = apply_structural_fix_suggestion_with_data(data, layout, &sug);
    let mut te = Vec::new();
    let tc = resolve_cells_for_layout_with_data(data, &tl, coords, &mut te, corp);
    let (_, mut u_bp, _, _, _) = compute_structural_graph_raw_with_data(
        data,
        layout.chassis,
        &tc,
        edges_topo,
        tl.reinforce_steel_girders,
        tl.keel_material,
        raw_thrust_units,
    );

    if u_bp > red_crack_bp {
        if let Some(src_c) = first_workshop_cell {
            let mut swapped_ok = false;
            for cand in &tl.blocks {
                let c_def = &coords[cand.anchor_cell as usize];
                if c_def.is_spine
                    && !c_def.is_stern_row
                    && cand.span_rows == 1
                    && cand.span_cols == 1
                    && !matches!(
                        cand.fitout,
                        Some(
                            FitOutKind::FusionReactorCore
                                | FitOutKind::ArmoredCommandBridge
                                | FitOutKind::MagneticTorchEngine
                        )
                    )
                    && !matches!(
                        cand.shell,
                        HullShellKind::ExteriorApertureBay | HullShellKind::SternNozzleBay
                    )
                {
                    let mut trial = sug.clone();
                    trial.swap_from_cell = Some(src_c);
                    trial.swap_to_cell = Some(cand.anchor_cell);
                    let tl2 = apply_structural_fix_suggestion_with_data(data, layout, &trial);
                    let mut te2 = Vec::new();
                    let tc2 = resolve_cells_for_layout_with_data(data, &tl2, coords, &mut te2, corp);
                    if te2.is_empty() {
                        let (_, u2, _, _, _) = compute_structural_graph_raw_with_data(
                            data,
                            layout.chassis,
                            &tc2,
                            edges_topo,
                            tl2.reinforce_steel_girders,
                            tl2.keel_material,
                            raw_thrust_units,
                        );
                        if u2 <= red_crack_bp {
                            sug = trial;
                            sug.title_zh = format!(
                                "① 一键改换「大跨度通高巨舱」并移入中轴龙骨 #{}",
                                cand.anchor_cell
                            );
                            u_bp = u2;
                            swapped_ok = true;
                            break;
                        }
                    }
                }
            }
            if !swapped_ok {
                sug.set_reinforce_steel = Some(true);
                let tl3 = apply_structural_fix_suggestion_with_data(data, layout, &sug);
                let mut te3 = Vec::new();
                let tc3 = resolve_cells_for_layout_with_data(data, &tl3, coords, &mut te3, corp);
                let (_, u3, _, _, _) = compute_structural_graph_raw_with_data(
                    data,
                    layout.chassis,
                    &tc3,
                    edges_topo,
                    tl3.reinforce_steel_girders,
                    tl3.keel_material,
                    raw_thrust_units,
                );
                u_bp = u3;
            }
        }
    }
    sug.projected_max_util_bp = u_bp;
    sug
}

fn build_three_structural_fix_suggestions_with_data(
    data: &Arc<CompiledV2Data>,
    layout: &MacroBlockLayout,
    cells: &[CellResolved],
    edges_topo: &[(u8, u8)],
    raw_thrust_units: i128,
    corp: Option<&CorpState>,
) -> Vec<StructuralFixSuggestion> {
    let static_bundle = cached_ship_blocks_bundle(data);
    let coords = static_bundle.chassis[chassis_cache_index(layout.chassis)]
        .cell_catalog
        .as_slice();
    let mut dummy_errs = Vec::new();
    let red_crack_bp = data.i64_at(
        "/shipbuilding/macro_blocks_and_presets/structural_graph_params/band_red_crack_bp",
        10_000,
    ) as u32;

    let heavy_outer_cell = cells
        .iter()
        .filter(|c| {
            !c.coord.is_spine
                && c.span_cells == 1
                && !matches!(
                    c.shell,
                    Some(HullShellKind::ExteriorApertureBay | HullShellKind::SternNozzleBay)
                )
        })
        .max_by_key(|c| c.cantilever_equip_units * 2 + c.wet_mass_units)
        .map(|c| c.coord.cell_id);

    let mut best_free_fix: Option<StructuralFixSuggestion> = None;

    if let Some(src_c) = heavy_outer_cell {
        for cand in cells.iter().filter(|c| {
            c.coord.is_spine
                && !c.coord.is_stern_row
                && c.span_cells == 1
                && !matches!(
                    c.shell,
                    Some(HullShellKind::ExteriorApertureBay | HullShellKind::SternNozzleBay)
                )
        }) {
            let dst_c = cand.coord.cell_id;
            let trial_sug = StructuralFixSuggestion {
                kind: StructuralFixKind::FreeLayoutSwap,
                title_zh: format!(
                    "① 改空间摆法（免费）：将重载外舷舱 #{src_c} 挪回中轴龙骨 #{dst_c}"
                ),
                detail_zh: "消除外舷悬臂加速弯矩力臂，由中轴主龙骨直接承托重型工业载荷（0 额外造价、不降航速）".into(),
                cost_tag_zh: "免费 · 0 增重".into(),
                projected_max_util_bp: 0,
                swap_from_cell: Some(src_c),
                swap_to_cell: Some(dst_c),
                add_honeycomb_cell: None,
                set_reinforce_steel: None,
                set_keel_material: None,
                cell_shell_overrides: BTreeMap::new(),
                cell_fitout_overrides: BTreeMap::new(),
            };
            let trial_layout = apply_structural_fix_suggestion_with_data(data, layout, &trial_sug);
            let mut trial_errs = Vec::new();
            let trial_cells = resolve_cells_for_layout_with_data(
                data,
                &trial_layout,
                coords,
                &mut trial_errs,
                corp,
            );
            if trial_errs.is_empty() {
                let (_, trial_util, _, _, _) = compute_structural_graph_raw_with_data(
                    data,
                    layout.chassis,
                    &trial_cells,
                    edges_topo,
                    trial_layout.reinforce_steel_girders,
                    trial_layout.keel_material,
                    raw_thrust_units,
                );
                if best_free_fix
                    .as_ref()
                    .is_none_or(|b| trial_util < b.projected_max_util_bp)
                {
                    let mut accepted = trial_sug;
                    accepted.projected_max_util_bp = trial_util;
                    best_free_fix = Some(accepted);
                }
            }
        }

        for &(u, v) in edges_topo {
            let nb = if u == src_c {
                Some(v)
            } else if v == src_c {
                Some(u)
            } else {
                None
            };
            let Some(nb_c) = nb else { continue };
            let nb_cell = &cells[nb_c as usize];
            if nb_cell.span_cells != 1
                || matches!(
                    nb_cell.fitout,
                    Some(
                        FitOutKind::FusionReactorCore
                            | FitOutKind::ArmoredCommandBridge
                            | FitOutKind::MagneticTorchEngine
                    )
                )
            {
                continue;
            }
            let trial_sug = StructuralFixSuggestion {
                kind: StructuralFixKind::FreeLayoutSwap,
                title_zh: format!(
                    "① 穿插蜂窝承重墙（免费）：在相邻格 #{nb_c} 布置多分隔蜂窝承重舱分担剪切弯矩"
                ),
                detail_zh: "利用蜂窝密集隔墙形成抗剪箱梁，为隔壁通高巨舱分流自引力与加速弯矩".into(),
                cost_tag_zh: "免费改舱 · 提升巷战防御".into(),
                projected_max_util_bp: 0,
                swap_from_cell: None,
                swap_to_cell: None,
                add_honeycomb_cell: Some(nb_c),
                set_reinforce_steel: None,
                set_keel_material: None,
                cell_shell_overrides: BTreeMap::new(),
                cell_fitout_overrides: BTreeMap::new(),
            };
            let trial_layout = apply_structural_fix_suggestion_with_data(data, layout, &trial_sug);
            let mut trial_errs = Vec::new();
            let trial_cells = resolve_cells_for_layout_with_data(
                data,
                &trial_layout,
                coords,
                &mut trial_errs,
                corp,
            );
            if trial_errs.is_empty() {
                let (_, trial_util, _, _, _) = compute_structural_graph_raw_with_data(
                    data,
                    layout.chassis,
                    &trial_cells,
                    edges_topo,
                    trial_layout.reinforce_steel_girders,
                    trial_layout.keel_material,
                    raw_thrust_units,
                );
                if best_free_fix
                    .as_ref()
                    .is_none_or(|b| trial_util < b.projected_max_util_bp)
                {
                    let mut accepted = trial_sug;
                    accepted.projected_max_util_bp = trial_util;
                    best_free_fix = Some(accepted);
                }
            }
        }
    }

    let fix1 = best_free_fix.unwrap_or_else(|| {
        let fallback_cell = cells
            .iter()
            .find(|c| c.block_idx.is_none())
            .map(|c| c.coord.cell_id)
            .unwrap_or(1);
        let mut s = StructuralFixSuggestion {
            kind: StructuralFixKind::FreeLayoutSwap,
            title_zh: format!(
                "① 穿插蜂窝承重舱（免费）：在 #{fallback_cell} 增设蜂窝承重隔墙"
            ),
            detail_zh: "将重型载荷靠近中轴并增设多分隔蜂窝承重墙分流剪切应力".into(),
            cost_tag_zh: "免费 · 调整布局".into(),
            projected_max_util_bp: 8_800,
            swap_from_cell: None,
            swap_to_cell: None,
            add_honeycomb_cell: Some(fallback_cell),
            set_reinforce_steel: None,
            set_keel_material: None,
            cell_shell_overrides: BTreeMap::new(),
            cell_fitout_overrides: BTreeMap::new(),
        };
        let tl = apply_structural_fix_suggestion_with_data(data, layout, &s);
        let tc = resolve_cells_for_layout_with_data(data, &tl, coords, &mut dummy_errs, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw_with_data(
            data,
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        s.projected_max_util_bp = u_bp;
        s
    });

    let mut fix2 = StructuralFixSuggestion {
        kind: StructuralFixKind::ReinforceSteelGirders,
        title_zh: "② 加粗传统重型钢梁（低价但笨重）".into(),
        detail_zh: "全舰龙骨焊装加厚箱型钢梁，承力极限 +48%，但结构干重增加 +22%，牺牲直线航速与比冲航程".into(),
        cost_tag_zh: "低成本合金 · 干重 +22% / 降航速".into(),
        projected_max_util_bp: 0,
        swap_from_cell: None,
        swap_to_cell: None,
        add_honeycomb_cell: None,
        set_reinforce_steel: Some(true),
        set_keel_material: None,
        cell_shell_overrides: BTreeMap::new(),
        cell_fitout_overrides: BTreeMap::new(),
    };
    {
        let tl = apply_structural_fix_suggestion_with_data(data, layout, &fix2);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout_with_data(data, &tl, coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw_with_data(
            data,
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        fix2.projected_max_util_bp = u_bp;
    }

    let target_mat = if layout.keel_material == KeelMaterialTier::StandardSteel {
        KeelMaterialTier::CarbonNanoKeel
    } else {
        KeelMaterialTier::InertialGravityMesh
    };
    let mut fix3 = StructuralFixSuggestion {
        kind: StructuralFixKind::UpgradeKeelMaterial,
        title_zh: format!(
            "③ 升级先进材料龙骨：「{}」（保完美构型）",
            target_mat.label_zh_with_data(data)
        ),
        detail_zh: "采用高比强度碳纳米/惯性引力平衡网龙骨，保留外舷巨舱构型的同时减轻空重并大幅提高抗剪上限".into(),
        cost_tag_zh: "需特种复合材料/专利许可 · 保全速".into(),
        projected_max_util_bp: 0,
        swap_from_cell: None,
        swap_to_cell: None,
        add_honeycomb_cell: None,
        set_reinforce_steel: None,
        set_keel_material: Some(target_mat),
        cell_shell_overrides: BTreeMap::new(),
        cell_fitout_overrides: BTreeMap::new(),
    };
    {
        let tl = apply_structural_fix_suggestion_with_data(data, layout, &fix3);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout_with_data(data, &tl, coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw_with_data(
            data,
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        if u_bp > red_crack_bp && target_mat != KeelMaterialTier::InertialGravityMesh {
            fix3.set_keel_material = Some(KeelMaterialTier::InertialGravityMesh);
            fix3.title_zh = format!(
                "③ 升级顶阶材料龙骨：「{}」（保完美构型）",
                KeelMaterialTier::InertialGravityMesh.label_zh_with_data(data)
            );
            let tl2 = apply_structural_fix_suggestion_with_data(data, layout, &fix3);
            let tc2 = resolve_cells_for_layout_with_data(data, &tl2, coords, &mut te, corp);
            let (_, u_bp2, _, _, _) = compute_structural_graph_raw_with_data(
                data,
                layout.chassis,
                &tc2,
                edges_topo,
                tl2.reinforce_steel_girders,
                tl2.keel_material,
                raw_thrust_units,
            );
            fix3.projected_max_util_bp = u_bp2;
        } else {
            fix3.projected_max_util_bp = u_bp;
        }
    }

    vec![fix1, fix2, fix3]
}

// ============================= 7. Authoritative Commands & Live Ship FitOut Resolution =============================

/// Resolve the live `MacroBlockLayout` and `MacroBlockEvaluation` for an existing `ShipInstance`.
/// Zero-clone fast path for callers that only inspect a ship's `MacroBlockLayout`
/// (avoids cloning `MacroBlockLayout` + `MacroBlockEvaluation` in daily hot loops).
pub fn with_ship_macro_layout<R>(
    world: &WorldV2,
    ship_id: &str,
    f: impl FnOnce(&MacroBlockLayout) -> R,
) -> Option<R> {
    if let Some(l) = world.assets.ship_block_layouts.get(ship_id) {
        if world.assets.ship_block_evals.contains_key(ship_id) {
            return Some(f(l));
        }
    }
    let ship = world.assets.ships.get(ship_id)?;
    let bp = world
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&ship.blueprint_id))?;
    let base_layout = bp.block_layout.as_ref()?;
    let has_overrides = world
        .assets
        .ship_fitouts
        .get(ship_id)
        .is_some_and(|m| !m.is_empty());
    if !has_overrides {
        return Some(f(base_layout));
    }
    let (layout, _) = resolve_ship_macro_state(world, ship_id)?;
    Some(f(&layout))
}

pub fn resolve_ship_macro_state(
    world: &WorldV2,
    ship_id: &str,
) -> Option<(MacroBlockLayout, MacroBlockEvaluation)> {
    if let (Some(l), Some(ev)) = (
        world.assets.ship_block_layouts.get(ship_id),
        world.assets.ship_block_evals.get(ship_id),
    ) {
        return Some((l.clone(), ev.clone()));
    }
    let ship = world.assets.ships.get(ship_id)?;
    let bp = world
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&ship.blueprint_id))?;
    let mut layout = bp.block_layout.clone()?;
    let data = world.data_arc();
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        if !overrides.is_empty() {
            for (&cell_id, &new_fo) in overrides {
                for blk in &mut layout.blocks {
                    if blk
                        .covered_cells_with_data(&data, layout.chassis)
                        .is_ok_and(|cov| cov.contains(&cell_id))
                    {
                        blk.fitout = Some(new_fo);
                    }
                }
            }
            let corp = world.corps.get(&bp.owner_corp);
            let eval = evaluate_macro_block_layout_with_data(&data, corp, &layout);
            return Some((layout, eval));
        }
    }
    if let Some(ref cached_eval) = bp.block_eval {
        return Some((layout, cached_eval.clone()));
    }
    let corp = world.corps.get(&bp.owner_corp);
    let eval = evaluate_macro_block_layout_with_data(&data, corp, &layout);
    Some((layout, eval))
}

/// Authoritative handler for `SeatCommand::DesignMacroBlockBlueprint`.
pub fn design_macro_block_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    name: String,
    layout: MacroBlockLayout,
    blueprint_id: Option<String>,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("积木舰船蓝图名称不能为空".into()));
    }

    let data = world.data_arc();
    let eval = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        evaluate_macro_block_layout_with_data(&data, Some(corp), &layout)
    };

    if !eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(format!(
            "积木蓝图硬物理校验未通过：{}",
            eval.synthesized_specs.validation_errors.join("；")
        )));
    }

    let synth_slots: Vec<BlueprintSlotInstallV2> =
        crate::v2::corp_industry::synthesize_slots_for_role_with_data(
            &rules_data,
            world.corps.get(corp_id),
            eval.mapped_hull_class,
            "balanced",
        );

    let target_bp_id = if let Some(existing_id) = blueprint_id {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let existing = corp
            .blueprints
            .get(&existing_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到待更新的蓝图: {existing_id}")))?;
        if existing.built_count > 0 {
            return Err(CoreError::InvalidAction(
                "该蓝图已有建成服役舰船，不可覆盖篡改原图纸；请新建或派生新 Block 改型".into(),
            ));
        }
        existing_id
    } else {
        world.ids.alloc("bp")
    };

    let now_day = world.clock.day;
    let dyn_title = eval.dynamic_class_name.clone();
    let max_util = eval.structural.max_edge_util_bp;
    let pop_cap = eval.population_capacity_persons;
    let hull_class = eval.mapped_hull_class;
    let specs = eval.synthesized_specs.clone();

    let bp = BlueprintV2 {
        id: target_bp_id.clone(),
        owner_corp: corp_id.to_string(),
        name: clean_name.chars().take(36).collect(),
        hull_class,
        thruster_tier: 2,
        armor_tier: 2,
        weapon_tier: 2,
        automation_tier: (specs.automation_bp / 1_200).min(3) as u8,
        process_id: layout.process_id.clone(),
        slots: synth_slots,
        parent_blueprint_id: None,
        block_number: 1,
        prototype_tested: false,
        maturity_bp: 0,
        patent_id: None,
        specs,
        built_count: 0,
        created_day: now_day,
        block_layout: Some(layout),
        block_eval: Some(eval),
    };

    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.tutorial.blueprint_saved = true;
    corp.blueprints.insert(target_bp_id.clone(), bp);

    Ok(format!(
        "定型积木蓝图「{clean_name}」({target_bp_id} · 自动冠名【{dyn_title}】· 龙骨峰值应力 {}.{}% · 承载人口 {pop_cap})",
        max_util / 100,
        (max_util % 100) / 10
    ))
}

/// Authoritative handler for `SeatCommand::DesignMultiDeckBlueprint` (`schema_version = 2` 3D multi-deck).
pub fn design_multi_deck_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    name: String,
    deck_layout: crate::v2::ship::DeckLayout,
    blueprint_id: Option<String>,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("多甲板舰船蓝图名称不能为空".into()));
    }
    if deck_layout.alien.is_some() {
        return Err(CoreError::InvalidAction(
            "人类造船巨企禁止提交或伪造非人异族/生物舰体拓扑结构".into(),
        ));
    }
    let data = world.data_arc();
    let deck_eval = crate::v2::ship::evaluate_deck_layout_with_data(&data, &deck_layout);
    if !deck_eval.valid {
        return Err(CoreError::InvalidAction(format!(
            "多甲板蓝图物理校验未通过：{}",
            deck_eval.violations.join("；")
        )));
    }

    let proj_legacy =
        crate::v2::ship::project_deck_to_legacy_macro_layout_with_data(&data, &deck_layout);
    let legacy_eval = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        evaluate_macro_block_layout_with_data(&data, Some(corp), &proj_legacy)
    };

    let target_bp_id = if let Some(existing_id) = blueprint_id {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let existing = corp
            .blueprints
            .get(&existing_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到待更新的蓝图: {existing_id}")))?;
        if existing.built_count > 0 {
            return Err(CoreError::InvalidAction(
                "该蓝图已有建成服役舰船，不可覆盖篡改原图纸；请新建新改型".into(),
            ));
        }
        existing_id
    } else {
        world.ids.alloc("bp")
    };

    let hull_class = match deck_layout.chassis {
        BlockChassisTier::Small => {
            if deck_eval.cargo_capacity_milli >= 200_000 {
                HullClass::Freighter
            } else {
                HullClass::Corvette
            }
        }
        BlockChassisTier::Medium => HullClass::Cruiser,
        BlockChassisTier::Capital | BlockChassisTier::Titan => HullClass::Battleship,
    };
    let mut specs = legacy_eval.synthesized_specs.clone();
    specs.valid = true;
    specs.validation_errors.clear();
    specs.hull_class = hull_class;
    specs.armor_milli = deck_eval
        .surface_summary
        .total_armor_milli
        .max(specs.armor_milli);
    specs.firepower_milli = deck_eval
        .surface_summary
        .total_firepower_milli
        .max(specs.firepower_milli);
    specs.kinetic_resist_bp = u32::from(deck_eval.surface_summary.kinetic_resist_bp);
    specs.thermal_resist_bp = u32::from(deck_eval.surface_summary.thermal_resist_bp);
    specs.evasion_bp =
        (specs.evasion_bp + u32::from(deck_eval.surface_summary.stealth_evasion_bonus_bp))
            .min(6_500);
    specs.delta_v_milli = deck_eval.delta_v_milli;
    specs.cargo_cap_milli = deck_eval.cargo_capacity_milli;
    specs.crew_nominal = deck_eval.watch_crew_nominal;
    specs.crew_min = (deck_eval.watch_crew_nominal / 2).max(1_000);
    specs.estimated_cost = Milli(deck_eval.estimated_cost_milli);
    specs.labor_hours = deck_eval.build_labor_hours.clamp(1_200, i64::from(u32::MAX)) as u32;

    let synth_slots: Vec<BlueprintSlotInstallV2> =
        crate::v2::corp_industry::synthesize_slots_for_role_with_data(
            &rules_data,
            world.corps.get(corp_id),
            hull_class,
            "balanced",
        );

    let now_day = world.clock.day;
    let bp = BlueprintV2 {
        id: target_bp_id.clone(),
        owner_corp: corp_id.to_string(),
        name: clean_name.chars().take(36).collect(),
        hull_class,
        thruster_tier: 2,
        armor_tier: 2,
        weapon_tier: 2,
        automation_tier: (specs.automation_bp / 1_200).min(3) as u8,
        process_id: deck_layout.process_id.clone(),
        slots: synth_slots,
        parent_blueprint_id: None,
        block_number: 1,
        prototype_tested: false,
        maturity_bp: 0,
        patent_id: None,
        specs,
        built_count: 0,
        created_day: now_day,
        block_layout: Some(proj_legacy),
        block_eval: Some(legacy_eval),
    };

    world
        .assets
        .blueprint_deck_layouts
        .insert(target_bp_id.clone(), deck_layout);
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.tutorial.blueprint_saved = true;
    corp.blueprints.insert(target_bp_id.clone(), bp);

    Ok(format!(
        "定型多甲板三维蓝图「{clean_name}」({target_bp_id} · 【{}】· {} 层 {} 面装甲/护盾 · 龙骨峰值 {}.{}%)",
        deck_eval.dynamic_class_name,
        crate::v2::ship::chassis_deck_count_with_data(&data, deck_eval.chassis),
        deck_eval.surface_summary.armored_faces_count,
        deck_eval.max_section_util_bp / 100,
        (deck_eval.max_section_util_bp % 100) / 10
    ))
}

/// Resolve authoritative module-driven `ShipCapabilities` for any live `ShipInstance`.
/// Uses a zero-layout-clone reference fast-path whenever `ship_block_evals` or an unoverridden
/// `bp.block_eval` is already cached.
pub fn resolve_ship_capabilities(
    world: &WorldV2,
    ship: &crate::v2::types::ShipInstance,
) -> ShipCapabilities {
    if let Some(ev) = world.assets.ship_block_evals.get(&ship.id) {
        if world.assets.ship_block_layouts.contains_key(&ship.id)
            && (!ev.capabilities.role_tags_zh.is_empty() || ev.capabilities.skeleton_immutable)
        {
            return ev.capabilities.clone();
        }
    } else if world
        .assets
        .ship_fitouts
        .get(&ship.id)
        .is_none_or(|m| m.is_empty())
    {
        if let Some(ev) = world
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&ship.blueprint_id))
            .filter(|bp| bp.block_layout.is_some())
            .and_then(|bp| bp.block_eval.as_ref())
        {
            if !ev.capabilities.role_tags_zh.is_empty() || ev.capabilities.skeleton_immutable {
                return ev.capabilities.clone();
            }
        }
    }
    if let Some((_, eval)) = resolve_ship_macro_state(world, &ship.id) {
        if !eval.capabilities.role_tags_zh.is_empty() || eval.capabilities.skeleton_immutable {
            return eval.capabilities;
        }
    }
    let can_fight = crate::v2::military::is_warship(ship.specs.hull_class)
        || ship.specs.firepower_milli >= 8_000;
    let can_board = world
        .assets
        .ship_cohorts
        .get(&ship.id)
        .is_some_and(|cs| {
            cs.iter().any(|c| {
                c.role == crate::v2::ship_cohorts::ShipCohortRole::Marine && c.persons > 0
            })
        });
    let can_haul =
        ship.specs.cargo_cap_milli > 0 || ship.specs.hull_class == HullClass::Freighter;
    let can_mine = ship.specs.mining_yield_bp > 0 || ship.specs.hull_class == HullClass::Mining;
    let can_colonize =
        ship.specs.colony_speed_bp > 0 || ship.specs.hull_class == HullClass::Colony;
    let can_survey = ship.specs.hull_class == HullClass::Survey
        || (ship.specs.delta_v_milli >= 5_500 && ship.specs.hull_class == HullClass::Corvette);
    let can_voyage_flagship = matches!(
        ship.specs.hull_class,
        HullClass::Cruiser | HullClass::Battleship | HullClass::Colony
    ) && ship.specs.cargo_cap_milli > 0;
    let mut role_tags_zh = Vec::new();
    if can_fight {
        role_tags_zh.push("武装作战".into());
    }
    if can_board {
        role_tags_zh.push("跳帮突击".into());
    }
    if can_haul {
        role_tags_zh.push("远洋货运".into());
    }
    if can_mine {
        role_tags_zh.push("深空采掘".into());
    }
    if can_colonize {
        role_tags_zh.push("客运殖民".into());
    }
    if can_survey {
        role_tags_zh.push("深空勘探".into());
    }
    if can_voyage_flagship {
        role_tags_zh.push("可改行商旗舰".into());
    }
    ShipCapabilities {
        can_fight,
        can_board,
        can_haul,
        can_mine,
        can_colonize,
        can_survey,
        can_voyage_flagship,
        skeleton_immutable: true,
        role_tags_zh,
    }
}

/// Resolve authoritative module-driven `ShipCapabilities` for any `BlueprintV2` against active `data`.
pub fn blueprint_capabilities_with_data(
    data: &CompiledV2Data,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> ShipCapabilities {
    if let Some(ev) = bp.block_eval.as_ref() {
        let c = &ev.capabilities;
        let has_any_cap = c.can_fight
            || c.can_board
            || c.can_haul
            || c.can_mine
            || c.can_colonize
            || c.can_survey
            || c.can_voyage_flagship;
        if has_any_cap && !c.role_tags_zh.is_empty() {
            return c.clone();
        }
    }
    if let Some(layout) = bp.block_layout.as_ref() {
        let data_arc = crate::v2::corp_science::data_arc_from_ref(data);
        return evaluate_macro_block_layout_with_data(&data_arc, corp, layout).capabilities;
    }
    let min_fight_fp = data.i64_at(
        "/shipbuilding/workshops_and_yards/blueprint_spec_eval/civilian_min_firepower_milli",
        8_000,
    );
    let min_survey_dv = data.i64_at(
        "/world/survey_and_galaxy/survey/blueprint_capability/dv_floor_milli",
        5_500,
    );
    let can_fight =
        crate::v2::military::is_warship(bp.hull_class) || bp.specs.firepower_milli >= min_fight_fp;
    let can_haul = bp.specs.cargo_cap_milli > 0 || bp.hull_class == HullClass::Freighter;
    let can_mine = bp.specs.mining_yield_bp > 0 || bp.hull_class == HullClass::Mining;
    let can_colonize = bp.specs.colony_speed_bp > 0 || bp.hull_class == HullClass::Colony;
    let can_survey = bp.hull_class == HullClass::Survey
        || (bp.specs.delta_v_milli >= min_survey_dv && bp.hull_class == HullClass::Corvette);
    let can_voyage_flagship = matches!(
        bp.hull_class,
        HullClass::Cruiser | HullClass::Battleship | HullClass::Colony
    ) && bp.specs.cargo_cap_milli > 0;
    let mut role_tags_zh = Vec::new();
    if can_fight {
        role_tags_zh.push("武装作战".into());
    }
    if can_haul {
        role_tags_zh.push("远洋货运".into());
    }
    if can_mine {
        role_tags_zh.push("深空采掘".into());
    }
    if can_colonize {
        role_tags_zh.push("客运殖民".into());
    }
    if can_survey {
        role_tags_zh.push("深空勘探".into());
    }
    if can_voyage_flagship {
        role_tags_zh.push("可改行商旗舰".into());
    }
    ShipCapabilities {
        can_fight,
        can_board: false,
        can_haul,
        can_mine,
        can_colonize,
        can_survey,
        can_voyage_flagship,
        skeleton_immutable: true,
        role_tags_zh,
    }
}

/// Resolve authoritative module-driven `ShipCapabilities` for any `BlueprintV2`.
pub fn blueprint_capabilities(bp: &BlueprintV2) -> ShipCapabilities {
    blueprint_capabilities_with_data(CompiledV2Data::official_base_static(), None, bp)
}

/// Refit an existing docked ship's interior `FitOutKind` into a Chartered Voyager Merchant-Ark
/// WITHOUT altering its permanently locked Layer-1 `HullShell` skeleton!
pub fn refit_existing_ship_to_voyager_interior(
    world: &mut WorldV2,
    ship_id: &str,
) -> Result<(String, String), CoreError> {
    let (base_layout, prev_eval) = resolve_ship_macro_state(world, ship_id).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "舰船 `{ship_id}` 缺少积木骨架档案，无法原地重装修为行商旗舰"
        ))
    })?;
    let data = world.data_arc();
    let luts = world.runtime_luts.clone().expect("bound ship runtime");
    let mut next_layout = base_layout.clone();
    let mut open_bay_idx: usize = 0;
    let honeycomb_total = next_layout
        .blocks
        .iter()
        .filter(|b| b.shell == HullShellKind::HoneycombCellDeck)
        .count();
    let mut honeycomb_idx: usize = 0;
    let mut new_fitout_map: BTreeMap<u8, FitOutKind> = BTreeMap::new();

    for blk in &mut next_layout.blocks {
        match blk.shell {
            HullShellKind::OpenMegaBay => {
                let target_fo = if open_bay_idx % 2 == 0 {
                    FitOutKind::BulkCargoRacks
                } else {
                    FitOutKind::StarCommercialPromenade
                };
                open_bay_idx += 1;
                blk.fitout = Some(target_fo);
                if let Ok(cov) = blk.covered_cells_with_data(&data, next_layout.chassis) {
                    for cid in cov {
                        new_fitout_map.insert(cid, target_fo);
                    }
                }
            }
            HullShellKind::HoneycombCellDeck => {
                let target_fo = if honeycomb_total >= 2 && honeycomb_idx == honeycomb_total - 1 {
                    FitOutKind::HeavyMarineBarracks
                } else {
                    FitOutKind::CivilianHabitatCity
                };
                honeycomb_idx += 1;
                blk.fitout = Some(target_fo);
                if let Ok(cov) = blk.covered_cells_with_data(&data, next_layout.chassis) {
                    for cid in cov {
                        new_fitout_map.insert(cid, target_fo);
                    }
                }
            }
            HullShellKind::ArmoredCitadelVault
            | HullShellKind::ExteriorApertureBay
            | HullShellKind::SternNozzleBay => {}
        }
    }

    let next_eval = evaluate_macro_block_layout_with_data(&data, None, &next_layout);
    if !next_eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(format!(
            "原地重装修为行商旗舰后物理/龙骨校验未通过：{}",
            next_eval.synthesized_specs.validation_errors.join("；")
        )));
    }

    let overrides_entry = world
        .assets
        .ship_fitouts
        .entry(ship_id.to_string())
        .or_default();
    for (&cid, &fo) in &new_fitout_map {
        overrides_entry.insert(cid, fo);
    }
    let old_class = prev_eval.dynamic_class_name;
    let new_class = next_eval.dynamic_class_name.clone();
    let new_specs = next_eval.synthesized_specs.clone();
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        let hp_ratio_bp =
            ((i128::from(sh.hp_milli) * 10_000) / i128::from(sh.specs.max_hp_milli.max(1)))
                .clamp(1_000, 10_000);
        sh.specs = new_specs;
        sh.hp_milli = ((i128::from(sh.specs.max_hp_milli) * hp_ratio_bp) / 10_000) as i64;
        sh.remaining_dv_milli = sh.remaining_dv_milli.min(sh.specs.delta_v_milli);
    }
    world
        .assets
        .ship_block_layouts
        .insert(ship_id.to_string(), next_layout.clone());
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), next_eval);
    sync_ship_deck_runtime_after_interior_refit(
        &data,
        &luts,
        &mut world.assets.ship_deck_states,
        ship_id,
        &next_layout,
        &new_fitout_map,
    );
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    Ok((old_class, new_class))
}

fn sync_ship_deck_runtime_after_interior_refit(
    data: &Arc<CompiledV2Data>,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    deck_states: &mut BTreeMap<String, crate::v2::ship::ShipDeckRuntimeState>,
    ship_id: &str,
    next_macro: &MacroBlockLayout,
    fitout_delta: &BTreeMap<u8, FitOutKind>,
) {
    let Some(rt) = deck_states.get_mut(ship_id) else {
        return;
    };
    if rt.layout.legacy_topology_v1 {
        rt.layout = crate::v2::ship::deck_layout_from_legacy_with_data(data, next_macro);
        crate::v2::ship::recompute_end_of_round_systems_with_data(data, luts, rt);
        return;
    }
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Ok(updated_deck) = crate::v2::ship::validate_deck_interior_refit_delta_with_data(
            data,
            &rt.layout,
            fitout_delta,
        ) {
            rt.layout = updated_deck;
            crate::v2::ship::recompute_end_of_round_systems_with_data(data, luts, rt);
            return;
        }
    }
    let mut changed_any = false;
    for (&cid, &new_fo) in fitout_delta {
        if let Some(blk) = rt.layout.blocks.iter_mut().find(|b| b.anchor_cell == cid) {
            if let crate::v2::ship::FixedCompartment::SpaceBay { shell, fitout, .. } =
                &mut blk.compartment
            {
                if shell.compatible_with_fitout_with_data(data, new_fo)
                    && new_fo.is_chassis_compatible_with_data(data, rt.layout.chassis)
                {
                    *fitout = Some(new_fo);
                    changed_any = true;
                }
            }
        }
    }
    if changed_any {
        crate::v2::ship::recompute_end_of_round_systems_with_data(data, luts, rt);
    }
}

/// Read-only family-matched consumption plan for `shipboard_component_stock` during interior refit.
/// Shared between `preview_ship_interior_refit` and `refit_ship_interior_fitout` so preview and
/// execution always quote identical material credit and never mutate stock before payment validation (`B23`).
fn plan_shipboard_fitout_refit_consumption(
    world: &WorldV2,
    ship_id: &str,
    target_fitouts: &[FitOutKind],
) -> (u32, Vec<String>) {
    if target_fitouts.is_empty() {
        return (0, Vec::new());
    }
    let Some(mut sim_stock) = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.shipboard_component_stock.clone())
    else {
        return (0, Vec::new());
    };
    if sim_stock.values().all(|&v| v == 0) {
        return (0, Vec::new());
    }
    let mut key_families: BTreeMap<String, &'static str> = BTreeMap::new();
    for k in sim_stock.keys() {
        if let Some(fam) = crate::v2::space_city::canonical_family_for_component_id(world, k) {
            key_families.insert(k.clone(), fam);
        }
    }
    let mut keys_to_consume = Vec::new();
    for &fo in target_fitouts {
        let want_family = crate::v2::space_city::canonical_workshop_component_for_fitout(fo);
        let picked_key = if sim_stock.get(want_family).copied().unwrap_or(0) > 0 {
            Some(want_family.to_string())
        } else {
            sim_stock
                .iter()
                .find(|(k, &cnt)| {
                    cnt > 0 && key_families.get(k.as_str()).copied() == Some(want_family)
                })
                .map(|(k, _)| k.clone())
        };
        if let Some(k) = picked_key {
            if let Some(cnt) = sim_stock.get_mut(&k) {
                *cnt = cnt.saturating_sub(1);
                keys_to_consume.push(k);
            }
        }
    }
    (keys_to_consume.len() as u32, keys_to_consume)
}

fn apply_planned_fitout_stock_to_demands(
    used: u32,
    total_changed: u32,
    refit_demands: &mut BTreeMap<String, Milli>,
) {
    if total_changed == 0 || refit_demands.is_empty() || used == 0 {
        return;
    }
    if used >= total_changed {
        refit_demands.clear();
    } else {
        let rem_num = i128::from(total_changed - used);
        let den = i128::from(total_changed);
        for qty in refit_demands.values_mut() {
            let raw = i128::from(qty.raw().max(0));
            let scaled = if raw == 0 {
                0
            } else {
                ((raw * rem_num + den - 1) / den) as i64
            };
            *qty = Milli(scaled);
        }
        refit_demands.retain(|_, q| q.raw() > 0);
    }
}

fn commit_planned_fitout_stock_consumption(
    world: &mut WorldV2,
    ship_id: &str,
    keys_to_consume: &[String],
) {
    if keys_to_consume.is_empty() {
        return;
    }
    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        for k in keys_to_consume {
            if let Some(cnt) = city.shipboard_component_stock.get_mut(k) {
                *cnt = cnt.saturating_sub(1);
            }
        }
        city.shipboard_component_stock.retain(|_, &mut cnt| cnt > 0);
    }
}

struct InteriorRefitQuoteLua {
    refit_ratio_bp: i64,
    min_material_demand_milli: i64,
    labor_fee_milli: i64,
    turnkey_markup_bp: i64,
    mode_label_zh: String,
    mode_note_zh: String,
}

fn eval_interior_refit_quote_lua(
    data: &Arc<CompiledV2Data>,
    changed_blocks: i64,
    total_blocks: i64,
    estimated_cost_milli: i64,
    onboard_stock_qty: i64,
) -> InteriorRefitQuoteLua {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        let rcfg = data.section("/shipbuilding/macro_blocks_and_presets/interior_refit");
        let gi = |k: &str, fb: i64| -> i64 {
            rcfg.and_then(|v| v.get(k)).and_then(Value::as_i64).unwrap_or(fb)
        };
        let gs = |k: &str| -> String {
            rcfg.and_then(|v| v.get(k))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let tot = total_blocks.max(1);
        if changed_blocks <= 0 {
            return InteriorRefitQuoteLua {
                refit_ratio_bp: 0,
                min_material_demand_milli: gi("min_material_demand_milli", 500),
                labor_fee_milli: 0,
                turnkey_markup_bp: gi("turnkey_markup_bp", 12_800),
                mode_label_zh: gs("mode_label_zh"),
                mode_note_zh: gs("mode_note_zh"),
            };
        }
        let ratio = (gi("ratio_base_bp", 450)
            + (changed_blocks * gi("ratio_slope_bp", 1_050)) / tot)
            .clamp(gi("ratio_min_bp", 500), gi("ratio_max_bp", 1_500));
        let labor_ratio_bp = ratio / gi("labor_ratio_div", 3).max(1);
        let labor_fee_milli = ((estimated_cost_milli.max(0) * labor_ratio_bp) / 10_000)
            .max(gi("min_labor_fee_milli", 15_000));
        return InteriorRefitQuoteLua {
            refit_ratio_bp: ratio,
            min_material_demand_milli: gi("min_material_demand_milli", 500),
            labor_fee_milli,
            turnkey_markup_bp: gi("turnkey_markup_bp", 12_800),
            mode_label_zh: gs("mode_label_zh"),
            mode_note_zh: gs("mode_note_zh"),
        };
    }
    let ctx_json = json!({
        "changed_blocks": changed_blocks,
        "total_blocks": total_blocks,
        "estimated_cost_milli": estimated_cost_milli,
        "onboard_stock_qty": onboard_stock_qty,
    });
    let res = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/macro_block_eval.lua",
        "quote_interior_refit",
        &ctx_json,
    )
    .expect("macro_block_eval.lua::quote_interior_refit must succeed");
    InteriorRefitQuoteLua {
        refit_ratio_bp: res
            .get("refit_ratio_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        min_material_demand_milli: res
            .get("min_material_demand_milli")
            .and_then(Value::as_i64)
            .unwrap_or(500),
        labor_fee_milli: res
            .get("labor_fee_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        turnkey_markup_bp: res
            .get("turnkey_markup_bp")
            .and_then(Value::as_i64)
            .unwrap_or(12_800),
        mode_label_zh: res
            .get("mode_label_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        mode_note_zh: res
            .get("mode_note_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        }
}

pub(super) fn native_deck<'a>(world: &'a WorldV2, id: &str) -> Option<&'a super::ship::DeckLayout> {
    let deck = &world.assets.ship_deck_states.get(id)?.layout;
    (!deck.legacy_topology_v1 && deck.alien.is_none()).then_some(deck)
}

// Permanent quarters only. A shuttle's temporary lift is not a barracks.
pub(super) fn berths(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    fo: Option<FitOutKind>,
) -> (&'static str, i64, i64) {
    match fo {
        Some(FitOutKind::HeavyMarineBarracks) => (
            "陆战兵员",
            chassis.marine_persons_per_cell_with_data(data),
            0,
        ),
        Some(FitOutKind::CivilianHabitatCity) => (
            "驻舰平民",
            0,
            chassis.habitat_persons_per_cell_with_data(data),
        ),
        _ => ("", 0, 0),
    }
}

fn locked_compartment(deck: Option<&super::ship::DeckLayout>, b: &MacroBlockPlacement) -> bool {
    if let Some(d) = deck {
        return !d
            .blocks
            .iter()
            .any(|v| v.anchor_cell == b.anchor_cell && v.compartment.is_space_bay());
    }
    matches!(
        b.fitout,
        Some(
            FitOutKind::ArmoredCommandBridge
                | FitOutKind::FusionReactorCore
                | FitOutKind::MagneticTorchEngine
        )
    ) || matches!(
        b.shell,
        HullShellKind::ArmoredCitadelVault | HullShellKind::SternNozzleBay
    )
}

fn refit_placements(world: &WorldV2, ship_id: &str, layout: &MacroBlockLayout) -> MacroBlockLayout {
    native_deck(world, ship_id)
        .map(super::ship::deck_refit_placements)
        .unwrap_or_else(|| layout.clone())
}

fn berth_totals(data: &CompiledV2Data, layout: &MacroBlockLayout) -> (i64, i64) {
    let mut totals = (0, 0);
    for b in &layout.blocks {
        let n = i64::from(b.span_cols.max(1)) * i64::from(b.span_rows.max(1));
        let (_, m, h) = berths(data, layout.chassis, b.fitout);
        totals.0 += n * m;
        totals.1 += n * h;
    }
    totals
}

struct InteriorPlan {
    layout: MacroBlockLayout,
    evaluation: MacroBlockEvaluation,
    changes: BTreeMap<u8, FitOutKind>,
    total: u32,
    before: (i64, i64),
    after: (i64, i64),
}

// Preview and settlement must resolve exactly the same anchors, fit-outs and specs.
// Native ships can have an independent, much smaller economic macro layout.
fn plan_interior(
    world: &WorldV2,
    ship_id: &str,
    corp_id: &str,
    base: &MacroBlockLayout,
    previous: &MacroBlockEvaluation,
    targets: &BTreeMap<u8, FitOutKind>,
) -> Result<InteriorPlan, String> {
    let data = world.data_arc();
    let deck = native_deck(world, ship_id);
    let mut placements = refit_placements(world, ship_id, base);
    let before = berth_totals(&data, &placements);
    let mut changes = BTreeMap::new();
    for (&cid, &fo) in targets {
        let b = placements
            .blocks
            .iter_mut()
            .find(|b| {
                b.anchor_cell == cid
                    || (deck.is_none()
                        && b.covered_cells_with_data(&data, base.chassis)
                            .is_ok_and(|v| v.contains(&cid)))
            })
            .ok_or_else(|| format!("舱格 #{cid} 没有可改装的舱块"))?;
        if locked_compartment(deck, b) {
            return Err(format!("舱格 #{cid} 核心龙骨舱不可私改"));
        }
        if !fo.is_chassis_compatible_with_data(&data, placements.chassis)
            || !fo.is_compatible_with_data(&data, b.shell)
        {
            return Err(format!(
                "舱格 #{cid} 不兼容「{}」",
                fo.label_zh_with_data(&data)
            ));
        }
        if b.fitout != Some(fo) {
            b.fitout = Some(fo);
            changes.insert(b.anchor_cell, fo);
        }
    }
    let total = placements.blocks.len().max(1) as u32;
    let after = berth_totals(&data, &placements);
    let (layout, evaluation) = if let Some(d) = deck {
        let (_, ev) = super::ship::diagnose::evaluate_interior_refit(&data, d, &changes)
            .map_err(|errors| errors.join("；"))?;
        let mut result = previous.clone();
        // Preserve the commissioned hull, external weapon mounts and armor. Only
        // apply interior-dependent values from the validated deck.
        let ship = &world.assets.ships[ship_id];
        let mut specs = ship.specs.clone();
        // A retrofit must not replace frozen standard-hull propulsion, price or
        // crew with the independent 3D preset used for boarding. Only designs
        // actually commissioned from this evaluator use its absolute specs.
        if world
            .assets
            .blueprint_deck_layouts
            .contains_key(&ship.blueprint_id)
        {
            specs.crew_nominal = ev.watch_crew_nominal;
            specs.crew_min = (ev.watch_crew_nominal / 2).max(1_000);
            specs.delta_v_milli = ev.delta_v_milli;
            specs.estimated_cost = Milli(ev.estimated_cost_milli);
        }
        specs.cargo_cap_milli = ev.cargo_capacity_milli;
        result.dynamic_class_name = ev.dynamic_class_name;
        result.marine_capacity_persons = after.0;
        result.civilian_capacity_persons = after.1;
        result.population_capacity_persons = after.0 + after.1 + i64::from(specs.crew_nominal);
        result.commercial_income_per_port_milli = ev.commercial_income_milli;
        result.delta_v_milli = specs.delta_v_milli;
        result.capabilities.can_board = ev.marine_capacity_persons > 0;
        result.capabilities.can_haul = ev.cargo_capacity_milli > 0;
        result.capabilities.can_colonize = after.1 > 0;
        result.synthesized_specs = specs;
        // Update a legacy economic slot only when it represents the same bay.
        // Other decks are stored in the native runtime, never aliased onto D0.
        let mut economic = base.clone();
        for b in &mut economic.blocks {
            if let Some(&fo) = changes.get(&b.anchor_cell) {
                if placements
                    .blocks
                    .iter()
                    .any(|v| v.anchor_cell == b.anchor_cell && v.shell == b.shell)
                    && !locked_compartment(None, b)
                {
                    b.fitout = Some(fo);
                }
            }
        }
        (economic, result)
    } else {
        let ev =
            evaluate_macro_block_layout_with_data(&data, world.corps.get(corp_id), &placements);
        (placements, ev)
    };
    Ok(InteriorPlan {
        layout,
        evaluation,
        changes,
        total,
        before,
        after,
    })
}

/// Authoritative handler for `SeatCommand::RefitShipInteriorFitOut`.
pub fn refit_ship_interior_fitout(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    cell_fitouts: &BTreeMap<u8, FitOutKind>,
) -> Result<String, CoreError> {
    if cell_fitouts.is_empty() {
        return Err(CoreError::InvalidAction(
            "请至少指定 1 个要更换内部装修用途的舱格".into(),
        ));
    }
    let host_pid = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
        .host_polity_id
        .clone();

    let (ship_name, ship_owner, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到在港舰船: {ship_id}")))?;
        let allowed_owner = match &sh.owner {
            OwnerId::Corp(cid) => cid == corp_id,
            OwnerId::Polity(pid) => pid == &host_pid,
            OwnerId::NobleHouse(hid) => world
                .governance
                .houses
                .get(hid)
                .is_some_and(|h| h.polity_id == host_pid),
            OwnerId::NpcEco(_) => true,
            _ => false,
        };
        if !allowed_owner {
            return Err(CoreError::InvalidAction(
                "仅可为本公司自营舰船、本国帝国舰队、本国受封/行商世家舰船或停泊游商船执行港口内部重装修".into(),
            ));
        }
        let sys_id = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            _ => {
                return Err(CoreError::InvalidAction(
                    "舰船正在深空航行途中，必须停泊未封锁星港方可更换内部装修".into(),
                ))
            }
        };
        (sh.name.clone(), sh.owner.clone(), sys_id)
    };

    let sys_blocked = world
        .galaxy
        .systems
        .get(&ship_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());
    if sys_blocked {
        return Err(CoreError::InvalidAction(
            "舰船停泊星系正遭受交战封锁，无法执行港口内部重装修".into(),
        ));
    }

    let (base_layout, prev_eval) = super::boarding_combat::resolve_or_synthesize_ship_macro_state(world, ship_id).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "舰船「{ship_name}」不是采用积木毛坯×装修架构建造的舰体，无法执行模块化室内重装修"
        ))
    })?;

    let data = world.data_arc();
    let plan = plan_interior(world, ship_id, corp_id, &base_layout, &prev_eval, cell_fitouts)
        .map_err(CoreError::InvalidAction)?;
    let next_layout = plan.layout;
    let next_eval = plan.evaluation;
    let cell_fitouts = &plan.changes;
    if cell_fitouts.is_empty() {
        return Err(CoreError::InvalidAction("所选舱格已是目标内部装修用途，无需改装".into()));
    }
    if !next_eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(next_eval.synthesized_specs.validation_errors.join("；")));
    }
    let total_blocks = i64::from(plan.total);
    let changed_cnt = cell_fitouts.len() as i64;
    let ordered_target_fitouts: Vec<_> = cell_fitouts.values().copied().collect();
    let (onboard_parts_used, keys_to_consume) =
        plan_shipboard_fitout_refit_consumption(world, ship_id, &ordered_target_fitouts);

    let quote = eval_interior_refit_quote_lua(
        &data,
        changed_cnt,
        total_blocks,
        next_eval.synthesized_specs.estimated_cost.raw(),
        i64::from(onboard_parts_used),
    );
    let refit_ratio_bp = quote.refit_ratio_bp;

    let mut refit_demands: BTreeMap<String, Milli> = BTreeMap::new();
    for (res, &full_qty) in &next_eval.synthesized_specs.material_bom {
        let q = full_qty
            .mul_bp_floor(refit_ratio_bp)
            .max(Milli(quote.min_material_demand_milli));
        refit_demands.insert(res.clone(), q);
    }

    let (_, baseline_jit_mat_cost, _) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &refit_demands,
        JitProcurementChannel::AutoCheapest,
        None,
    )?;
    apply_planned_fitout_stock_to_demands(
        onboard_parts_used,
        ordered_target_fitouts.len() as u32,
        &mut refit_demands,
    );

    let est_jit_mat_cost = if refit_demands.is_empty() {
        Milli::ZERO
    } else {
        let (lines, cost, _) = vic3_economy::jit_quote_materials_batch(
            world,
            corp_id,
            &refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
        )?;
        vic3_economy::ensure_jit_quote_lines_executable(world, corp_id, &lines)?;
        cost
    };
    let bom_credit_saved = (baseline_jit_mat_cost - est_jit_mat_cost).max(Milli::ZERO);
    let labor_wage_fee = Milli(quote.labor_fee_milli);
    let total_corp_outlay_est = est_jit_mat_cost + labor_wage_fee;

    // Validate all payer AND corp liquidity requirements BEFORE any ledger transfer or stock mutation (`B23`/`B3`),
    // and checkpoint `world.ledger` + Corp revenue accumulators so any post-fee JIT procurement rejection
    // (e.g. host treasury subsidy depletion) rolls back the fee transfer atomically!
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let corp_bal_before = world.ledger.balance(&corp_acc);
    let ledger_checkpoint = world.ledger.clone();
    let rev_checkpoint = world
        .corps
        .get(corp_id)
        .map(|c| (c.monthly_revenue_acc, c.monthly_state_rev_acc));
    match &ship_owner {
        OwnerId::Polity(pid) => {
            let crown_fee = total_corp_outlay_est.mul_bp(quote.turnkey_markup_bp);
            let pol_acc = AccountId::Polity(pid.clone());
            if world.ledger.balance(&pol_acc) < crown_fee {
                return Err(CoreError::InvalidAction(format!(
                    "帝国国库余额不足以支付港口内部快改费 {}",
                    fmt_milli(crown_fee)
                )));
            }
            if corp_bal_before + crown_fee < total_corp_outlay_est {
                return Err(CoreError::InvalidAction(format!(
                    "承建公司现金与合同款不足以覆盖内部快改料工支出 {}",
                    fmt_milli(total_corp_outlay_est)
                )));
            }
            world.ledger.transfer(
                pol_acc,
                corp_acc.clone(),
                crown_fee,
                format!("舰船港口内部重装修合同款 ({ship_name})"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_revenue_acc += crown_fee;
                c.monthly_state_rev_acc += crown_fee;
            }
        }
        OwnerId::NobleHouse(hid) => {
            let house_fee = total_corp_outlay_est.mul_bp(quote.turnkey_markup_bp);
            let house_acc = AccountId::NobleHouse(hid.clone());
            if world.ledger.balance(&house_acc) < house_fee {
                return Err(CoreError::InvalidAction(format!(
                    "贵族/行商世家资金不足以支付港口内部重装修费 {}",
                    fmt_milli(house_fee)
                )));
            }
            if corp_bal_before + house_fee < total_corp_outlay_est {
                return Err(CoreError::InvalidAction(format!(
                    "承建公司现金与合同款不足以覆盖内部快改料工支出 {}",
                    fmt_milli(total_corp_outlay_est)
                )));
            }
            world.ledger.transfer(
                house_acc,
                corp_acc.clone(),
                house_fee,
                format!("世家舰船港口内部重装修合同款 ({ship_name})"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_revenue_acc += house_fee;
            }
        }
        OwnerId::NpcEco(gid) => {
            let eco_fee = total_corp_outlay_est.mul_bp(quote.turnkey_markup_bp);
            let eco_acc = AccountId::NpcEco(gid.clone());
            if world.ledger.balance(&eco_acc) < eco_fee {
                return Err(CoreError::InvalidAction(format!(
                    "游商/航运账户资金不足以支付港口内部重装修费 {}",
                    fmt_milli(eco_fee)
                )));
            }
            if corp_bal_before + eco_fee < total_corp_outlay_est {
                return Err(CoreError::InvalidAction(format!(
                    "承建公司现金与合同款不足以覆盖内部快改料工支出 {}",
                    fmt_milli(total_corp_outlay_est)
                )));
            }
            world.ledger.transfer(
                eco_acc,
                corp_acc.clone(),
                eco_fee,
                format!("游商舰船港口内部重装修合同款 ({ship_name})"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_revenue_acc += eco_fee;
            }
        }
        _ => {
            if corp_bal_before < total_corp_outlay_est {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足以支付内部重装修物料与技工费 {}（当前余额 {}）",
                    fmt_milli(total_corp_outlay_est),
                    fmt_milli(corp_bal_before)
                )));
            }
        }
    }

    let mat_paid = if refit_demands.is_empty() {
        Milli::ZERO
    } else {
        match vic3_economy::jit_procure_materials(
            world,
            corp_id,
            &refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
            &format!("港口内部快改 {ship_id}"),
        ) {
            Ok((paid, _, _)) => paid,
            Err(err) => {
                world.ledger = ledger_checkpoint;
                if let (Some((prev_rev, prev_state_rev)), Some(c)) =
                    (rev_checkpoint, world.corps.get_mut(corp_id))
                {
                    c.monthly_revenue_acc = prev_rev;
                    c.monthly_state_rev_acc = prev_state_rev;
                }
                return Err(err);
            }
        }
    };
    commit_planned_fitout_stock_consumption(world, ship_id, &keys_to_consume);
    if bom_credit_saved > Milli::ZERO {
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.cumulative_refit_bom_saved += bom_credit_saved;
        }
    }
    world.ledger.transfer(
        corp_acc,
        AccountId::Households(host_pid),
        labor_wage_fee,
        format!("舰船港口内部重装修技工薪资 ({ship_name})"),
        None,
    )?;
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += mat_paid + labor_wage_fee;
    }

    if native_deck(world, ship_id).is_none() {
        let overrides = world.assets.ship_fitouts.entry(ship_id.to_string()).or_default();
        overrides.extend(cell_fitouts.iter().map(|(&cid, &fo)| (cid, fo)));
    }

    let old_class = prev_eval.dynamic_class_name;
    let new_class = next_eval.dynamic_class_name.clone();
    let new_specs = next_eval.synthesized_specs.clone();
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        let hp_ratio_bp =
            ((i128::from(sh.hp_milli) * 10_000) / i128::from(sh.specs.max_hp_milli.max(1)))
                .clamp(1_000, 10_000);
        sh.specs = new_specs;
        sh.hp_milli = ((i128::from(sh.specs.max_hp_milli) * hp_ratio_bp) / 10_000) as i64;
        sh.remaining_dv_milli = sh.remaining_dv_milli.min(sh.specs.delta_v_milli);
    }
    let luts = world.runtime_luts.clone().expect("bound ship runtime");
    world
        .assets
        .ship_block_layouts
        .insert(ship_id.to_string(), next_layout.clone());
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), next_eval);
    sync_ship_deck_runtime_after_interior_refit(
        &data,
        &luts,
        &mut world.assets.ship_deck_states,
        ship_id,
        &next_layout,
        cell_fitouts,
    );
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    crate::v2::ship_intel::on_ship_interior_refitted(world, ship_id);

    let workshop_note = if onboard_parts_used > 0 {
        format!(
            "（抵扣随舰自产功能部件 {onboard_parts_used} 套，省料款 {} Cr，仅付干坞工时费！）",
            fmt_milli(bom_credit_saved)
        )
    } else {
        String::new()
    };
    Ok(format!(
        "在港快速重装修完成！「{ship_name}」未动毛坯骨架，仅耗 {}.{}% 成本（料 {} + 工 {}）{workshop_note}将 {} 处舱段改装完毕：【{old_class}】→【{new_class}】",
        refit_ratio_bp / 100,
        (refit_ratio_bp % 100) / 10,
        fmt_milli(mat_paid),
        fmt_milli(labor_wage_fee),
        changed_cnt
    ))
}

/// Pure-Rust daily completion hook for timed `PendingShipInteriorRefit` (`DailyLuaCalls == 0`).
/// Fees were already escrowed and settled via `work_orders` when the refit order was queued.
pub fn commit_ship_interior_fitout_no_fee(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    cell_fitouts: &BTreeMap<u8, FitOutKind>,
) -> Result<String, CoreError> {
    if cell_fitouts.is_empty() {
        return Err(CoreError::InvalidAction("无待改装舱段".into()));
    }
    let ship_name = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| s.name.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到在港舰船: {ship_id}")))?;
    let (base_layout, prev_eval) =
        super::boarding_combat::resolve_or_synthesize_ship_macro_state(world, ship_id)
            .ok_or_else(|| CoreError::InvalidAction("舰体无积木结构状态".into()))?;
    let data = world.data_arc();
    let plan = plan_interior(world, ship_id, corp_id, &base_layout, &prev_eval, cell_fitouts)
        .map_err(CoreError::InvalidAction)?;
    if plan.changes.is_empty() {
        return Ok(format!("「{ship_name}」舱室已是目标装修配置"));
    }
    if !plan.evaluation.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(
            plan.evaluation.synthesized_specs.validation_errors.join("；"),
        ));
    }
    let ordered_target_fitouts: Vec<_> = plan.changes.values().copied().collect();
    let (_, keys_to_consume) =
        plan_shipboard_fitout_refit_consumption(world, ship_id, &ordered_target_fitouts);
    commit_planned_fitout_stock_consumption(world, ship_id, &keys_to_consume);

    if native_deck(world, ship_id).is_none() {
        let overrides = world
            .assets
            .ship_fitouts
            .entry(ship_id.to_string())
            .or_default();
        overrides.extend(plan.changes.iter().map(|(&cid, &fo)| (cid, fo)));
    }

    let old_class = prev_eval.dynamic_class_name;
    let new_class = plan.evaluation.dynamic_class_name.clone();
    let new_specs = plan.evaluation.synthesized_specs.clone();
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        let hp_ratio_bp =
            ((i128::from(sh.hp_milli) * 10_000) / i128::from(sh.specs.max_hp_milli.max(1)))
                .clamp(1_000, 10_000);
        sh.specs = new_specs;
        sh.hp_milli = ((i128::from(sh.specs.max_hp_milli) * hp_ratio_bp) / 10_000) as i64;
        sh.remaining_dv_milli = sh.remaining_dv_milli.min(sh.specs.delta_v_milli);
    }
    let luts = world.runtime_luts.clone().expect("bound ship runtime");
    world
        .assets
        .ship_block_layouts
        .insert(ship_id.to_string(), plan.layout.clone());
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), plan.evaluation);
    sync_ship_deck_runtime_after_interior_refit(
        &data,
        &luts,
        &mut world.assets.ship_deck_states,
        ship_id,
        &plan.layout,
        &plan.changes,
    );
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    crate::v2::ship_intel::on_ship_interior_refitted(world, ship_id);

    Ok(format!(
        "「{ship_name}」完成 {} 处舱段重装：【{old_class}】→【{new_class}】",
        plan.changes.len()
    ))
}

// ============================= 8. Live Preview Catalog Payload for Web UI =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellCatalogView {
    pub kind: HullShellKind,
    pub label_zh: String,
    pub summary_zh: String,
    pub stiffness: i64,
    pub default_fitout: FitOutKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FitOutCatalogView {
    pub kind: FitOutKind,
    pub label_zh: String,
    pub compatible_shells: Vec<HullShellKind>,
    pub allowed_chassis: Vec<BlockChassisTier>,
    pub restrict_capital_titan_only: bool,
    pub power_draw_unit_milli: i64,
    pub heat_gen_unit_milli: i64,
    pub industrial_dry_mass_units: i64,
    pub payload_mass_units: i64,
    pub daily_component_fab_milli_capital: i64,
    pub daily_component_fab_milli_titan: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipLayoutPreviewResponse {
    pub layout: MacroBlockLayout,
    pub evaluation: MacroBlockEvaluation,
    pub cell_catalog: Vec<MacroCellCoordDef>,
    pub shell_catalog: Vec<ShellCatalogView>,
    pub fitout_catalog: Vec<FitOutCatalogView>,
}

pub fn preview_ship_macro_layout_with_data(
    data: &Arc<CompiledV2Data>,
    corp: Option<&CorpState>,
    layout: MacroBlockLayout,
    apply_fix_index: Option<usize>,
) -> ShipLayoutPreviewResponse {
    let working_layout = if let Some(fix_idx) = apply_fix_index {
        let initial_eval = evaluate_macro_block_layout_with_data(data, corp, &layout);
        if let Some(sug) = initial_eval.structural.fix_suggestions.get(fix_idx) {
            apply_structural_fix_suggestion_with_data(data, &layout, sug)
        } else {
            layout
        }
    } else {
        layout
    };
    let evaluation = evaluate_macro_block_layout_with_data(data, corp, &working_layout);
    let cell_catalog = chassis_cell_catalog_with_data(data, working_layout.chassis);
    let shell_catalog = HullShellKind::ALL
        .iter()
        .map(|&s| ShellCatalogView {
            kind: s,
            label_zh: s.label_zh_with_data(data).to_string(),
            summary_zh: s.summary_zh_with_data(data).to_string(),
            stiffness: s.shear_stiffness_units_with_data(data) as i64,
            default_fitout: FitOutKind::default_for_shell_with_data(data, s),
        })
        .collect();
    let fitout_catalog = FitOutKind::ALL
        .iter()
        .map(|&f| {
            let (eq_dry, pay_m) = f.equip_and_payload_mass_units_with_data(data);
            let allowed = f.allowed_chassis_tiers_with_data(data);
            let cap_titan_only = !allowed.contains(&BlockChassisTier::Small)
                && !allowed.contains(&BlockChassisTier::Medium);
            FitOutCatalogView {
                kind: f,
                label_zh: f.label_zh_with_data(data).to_string(),
                compatible_shells: f.compatible_shells_with_data(data),
                allowed_chassis: allowed,
                restrict_capital_titan_only: cap_titan_only,
                power_draw_unit_milli: f.base_power_draw_unit_milli_with_data(data),
                heat_gen_unit_milli: f.base_heat_gen_unit_milli_with_data(data),
                industrial_dry_mass_units: eq_dry as i64,
                payload_mass_units: pay_m as i64,
                daily_component_fab_milli_capital: f
                    .daily_component_fab_base_milli_with_data(data, BlockChassisTier::Capital),
                daily_component_fab_milli_titan: f
                    .daily_component_fab_base_milli_with_data(data, BlockChassisTier::Titan),
            }
        })
        .collect();
    ShipLayoutPreviewResponse {
        layout: working_layout,
        evaluation,
        cell_catalog,
        shell_catalog,
        fitout_catalog,
    }
}

pub fn preview_ship_macro_layout(
    corp: Option<&CorpState>,
    layout: MacroBlockLayout,
    apply_fix_index: Option<usize>,
) -> ShipLayoutPreviewResponse {
    preview_ship_macro_layout_with_data(&CompiledV2Data::official_base(), corp, layout, apply_fix_index)
}

// ============================= 9. In-Port Interior FitOut Refit Auto-Calculator (Lord & Corp) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipInteriorRefitPreset {
    pub preset_id: String,
    pub label_zh: String,
    pub summary_zh: String,
    pub changed_blocks: u32,
    pub total_blocks: u32,
    pub refit_ratio_bp: i64,
    pub total_price_cr: i64,
    pub onboard_saved_cr: i64,
    pub can_afford: bool,
    pub after_class_name: String,
    pub after_role_tags_zh: Vec<String>,
    pub delta_summary_zh: String,
    pub cell_fitouts: BTreeMap<u8, FitOutKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipInteriorRefitBlock {
    pub anchor_cell: u8,
    pub span_rows: u8,
    pub span_cols: u8,
    pub shell: HullShellKind,
    pub shell_label_zh: String,
    pub current_fitout: Option<FitOutKind>,
    pub current_fitout_label_zh: String,
    #[serde(default)]
    pub locked_core: bool,
    #[serde(default)]
    pub lock_reason_zh: String,
    #[serde(default)]
    pub covered_cells: Vec<u8>,
    pub compatible_fitouts: Vec<(FitOutKind, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipInteriorRefitSummary {
    pub ship_id: String,
    pub ship_name: String,
    pub chassis: BlockChassisTier,
    pub can_refit_now: bool,
    pub block_reason_zh: Option<String>,
    pub refit_mode_label_zh: String,
    pub refit_mode_note_zh: String,
    pub payer_label_zh: String,
    pub current_class_name: String,
    pub current_role_tags_zh: Vec<String>,
    pub blocks: Vec<ViewShipInteriorRefitBlock>,
    pub presets: Vec<ViewShipInteriorRefitPreset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipInteriorRefitPreviewResponse {
    pub ok: bool,
    pub error_zh: Option<String>,
    pub ship_id: String,
    pub ship_name: String,
    pub is_rolling_zone_non_keel: bool,
    pub refit_mode_label_zh: String,
    pub refit_mode_note_zh: String,
    pub changed_blocks: u32,
    pub total_blocks: u32,
    pub refit_ratio_bp: i64,
    pub est_material_cost_cr: i64,
    pub onboard_parts_saved_cr: i64,
    pub labor_fee_cr: i64,
    pub total_payer_price_cr: i64,
    pub payer_label_zh: String,
    pub payer_balance_cr: i64,
    pub can_afford: bool,
    pub valid: bool,
    pub validation_errors: Vec<String>,
    pub prev_class_name: String,
    pub next_class_name: String,
    pub prev_role_tags_zh: Vec<String>,
    pub next_role_tags_zh: Vec<String>,
    pub firepower_before: i64,
    pub firepower_after: i64,
    pub armor_before: i64,
    pub armor_after: i64,
    pub delta_v_before: i64,
    pub delta_v_after: i64,
    pub cargo_cap_before: i64,
    pub cargo_cap_after: i64,
    pub population_before: i64,
    pub population_after: i64,
    #[serde(default)]
    pub staff_required_before: i64,
    #[serde(default)]
    pub staff_required_after: i64,
    #[serde(default)]
    pub marine_capacity_before: i64,
    #[serde(default)]
    pub marine_capacity_after: i64,
    #[serde(default)]
    pub civilian_capacity_before: i64,
    #[serde(default)]
    pub civilian_capacity_after: i64,
    pub marine_cap_before: i64,
    pub marine_cap_after: i64,
    pub commercial_income_before_cr: i64,
    pub commercial_income_after_cr: i64,
    pub duty_cycle_before_bp: u32,
    pub duty_cycle_after_bp: u32,
    pub cell_fitouts_to_apply: BTreeMap<u8, FitOutKind>,
}

/// Synthesize a shell-compatible Layer-2 `FitOutKind` map from `macro_blocks_and_presets.json` (`interior_refit.presets`)!
pub fn synthesize_interior_refit_preset_for_layout_with_data(
    data: &CompiledV2Data,
    layout: &MacroBlockLayout,
    preset_id: &str,
) -> BTreeMap<u8, FitOutKind> {
    let mut out = BTreeMap::new();
    let ptr = format!("/shipbuilding/macro_blocks_and_presets/interior_refit/presets/{preset_id}");
    let Some(pnode) = data.section(&ptr) else {
        return out;
    };

    let open_cycle: Vec<FitOutKind> = pnode
        .get("open_cycle")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter_map(FitOutKind::from_key)
                .collect()
        })
        .unwrap_or_default();
    let open_first_cap = pnode
        .get("open_first_capital_plus")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);

    let honey_first = pnode
        .get("honeycomb_first")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);
    let honey_second = pnode
        .get("honeycomb_second")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);
    let honey_default = pnode
        .get("honeycomb_default")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);

    let ext_cycle: Vec<FitOutKind> = pnode
        .get("exterior_cycle")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter_map(FitOutKind::from_key)
                .collect()
        })
        .unwrap_or_default();
    let ext_first = pnode
        .get("exterior_first")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);
    let ext_second = pnode
        .get("exterior_second")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);
    let ext_third = pnode
        .get("exterior_third")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);
    let ext_default = pnode
        .get("exterior_default")
        .and_then(Value::as_str)
        .and_then(FitOutKind::from_key);

    let mut open_idx = 0usize;
    let mut honey_idx = 0usize;
    let mut ext_idx = 0usize;

    for blk in &layout.blocks {
        if matches!(
            blk.fitout,
            Some(
                FitOutKind::ArmoredCommandBridge
                    | FitOutKind::FusionReactorCore
                    | FitOutKind::MagneticTorchEngine
            )
        ) || blk.shell == HullShellKind::ArmoredCitadelVault
            || blk.shell == HullShellKind::SternNozzleBay
        {
            continue;
        }
        let target_opt = match blk.shell {
            HullShellKind::OpenMegaBay => {
                open_idx += 1;
                if open_idx == 1
                    && open_first_cap.is_some_and(|f| {
                        f.is_chassis_compatible_with_data(data, layout.chassis)
                    })
                {
                    open_first_cap
                } else if !open_cycle.is_empty() {
                    Some(open_cycle[(open_idx - 1) % open_cycle.len()])
                } else {
                    None
                }
            }
            HullShellKind::HoneycombCellDeck => {
                honey_idx += 1;
                if honey_idx == 1 && honey_first.is_some() {
                    honey_first
                } else if honey_idx == 2 && honey_second.is_some() {
                    honey_second
                } else {
                    honey_default
                }
            }
            HullShellKind::ExteriorApertureBay => {
                ext_idx += 1;
                if !ext_cycle.is_empty() {
                    Some(ext_cycle[(ext_idx - 1) % ext_cycle.len()])
                } else if ext_idx == 1 && ext_first.is_some() {
                    ext_first
                } else if ext_idx == 2 && ext_second.is_some() {
                    ext_second
                } else if ext_idx == 3 && ext_third.is_some() {
                    ext_third
                } else {
                    ext_default
                }
            }
            HullShellKind::ArmoredCitadelVault | HullShellKind::SternNozzleBay => None,
        };
        let Some(target_fo) = target_opt else {
            continue;
        };
        if target_fo.is_compatible_with_data(data, blk.shell)
            && target_fo.is_chassis_compatible_with_data(data, layout.chassis)
            && blk.fitout != Some(target_fo)
        {
            out.insert(blk.anchor_cell, target_fo);
        }
    }
    out
}

pub fn synthesize_interior_refit_preset_for_layout(
    layout: &MacroBlockLayout,
    preset_id: &str,
) -> BTreeMap<u8, FitOutKind> {
    synthesize_interior_refit_preset_for_layout_with_data(
        CompiledV2Data::official_base_static(),
        layout,
        preset_id,
    )
}

/// Pure read-only Rust auto-calculator for `POST /api/v2/ship_refit.preview` (works for BOTH Lord & Corp!).
pub fn preview_ship_interior_refit(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
    custom_cell_fitouts: Option<&BTreeMap<u8, FitOutKind>>,
    preset_id: Option<&str>,
) -> ShipInteriorRefitPreviewResponse {
    let data = world.data_arc();
    let default_mode_lbl = data
        .str_at(
            "/shipbuilding/macro_blocks_and_presets/interior_refit/mode_label_zh",
            "非龙骨局部轮流改装",
        )
        .to_string();
    let err_resp = |msg: String| ShipInteriorRefitPreviewResponse {
        ok: false,
        error_zh: Some(msg),
        ship_id: ship_id.to_string(),
        ship_name: ship_id.to_string(),
        is_rolling_zone_non_keel: true,
        refit_mode_label_zh: default_mode_lbl.clone(),
        refit_mode_note_zh: String::new(),
        changed_blocks: 0,
        total_blocks: 0,
        refit_ratio_bp: 0,
        est_material_cost_cr: 0,
        onboard_parts_saved_cr: 0,
        labor_fee_cr: 0,
        total_payer_price_cr: 0,
        payer_label_zh: String::new(),
        payer_balance_cr: 0,
        can_afford: false,
        valid: false,
        validation_errors: Vec::new(),
        prev_class_name: String::new(),
        next_class_name: String::new(),
        prev_role_tags_zh: Vec::new(),
        next_role_tags_zh: Vec::new(),
        firepower_before: 0,
        firepower_after: 0,
        armor_before: 0,
        armor_after: 0,
        delta_v_before: 0,
        delta_v_after: 0,
        cargo_cap_before: 0,
        cargo_cap_after: 0,
        population_before: 0,
        population_after: 0,
        staff_required_before: 0,
        staff_required_after: 0,
        marine_capacity_before: 0,
        marine_capacity_after: 0,
        civilian_capacity_before: 0,
        civilian_capacity_after: 0,
        marine_cap_before: 0,
        marine_cap_after: 0,
        commercial_income_before_cr: 0,
        commercial_income_after_cr: 0,
        duty_cycle_before_bp: 0,
        duty_cycle_after_bp: 0,
        cell_fitouts_to_apply: BTreeMap::new(),
    };

    let Some(sh) = world.assets.ships.get(ship_id) else {
        return err_resp(format!("找不到舰船: {ship_id}"));
    };
    let viewer_polity_id = match seat {
        Seat::Lord { polity_id } => polity_id.clone(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.clone())
            .unwrap_or_else(|| world.player_polity_id.clone()),
        Seat::System => world.player_polity_id.clone(),
    };
    let corp_id = match seat {
        Seat::Corp { corp_id } => corp_id.clone(),
        _ => world
            .host_corp_id_for_polity(&viewer_polity_id)
            .unwrap_or_else(|| world.player_corp_id.clone()),
    };

    let Some((base_layout, prev_eval)) = super::boarding_combat::resolve_or_synthesize_ship_macro_state(world, ship_id) else {
        return err_resp(format!(
            "「{}」非积木毛坯×内饰架构舰船，无法进行模块化内舱重装",
            sh.name
        ));
    };

    let mut target_map = BTreeMap::new();
    if let Some(pid) = preset_id {
        let mut placements = refit_placements(world, ship_id, &base_layout);
        placements.blocks.retain(|b| !locked_compartment(native_deck(world, ship_id), b));
        target_map = synthesize_interior_refit_preset_for_layout_with_data(&data, &placements, pid);
    }
    if let Some(custom) = custom_cell_fitouts {
        target_map.extend(custom);
    }
    let plan = match plan_interior(world, ship_id, &corp_id, &base_layout, &prev_eval, &target_map) {
        Ok(plan) => plan,
        Err(msg) => return err_resp(msg),
    };
    let next_eval = plan.evaluation;
    let total_blocks = plan.total;
    let applied_map = plan.changes;
    let changed_cnt = applied_map.len() as u32;
    let ordered_target_fitouts: Vec<_> = applied_map.values().copied().collect();
    let (onboard_parts_used, _) =
        plan_shipboard_fitout_refit_consumption(world, ship_id, &ordered_target_fitouts);

    let quote = eval_interior_refit_quote_lua(
        &data,
        i64::from(changed_cnt),
        i64::from(total_blocks),
        next_eval.synthesized_specs.estimated_cost.raw(),
        i64::from(onboard_parts_used),
    );
    let refit_ratio_bp = quote.refit_ratio_bp;

    let mut refit_demands: BTreeMap<String, Milli> = BTreeMap::new();
    if changed_cnt > 0 {
        for (res, &full_qty) in &next_eval.synthesized_specs.material_bom {
            refit_demands.insert(
                res.clone(),
                full_qty
                    .mul_bp_floor(refit_ratio_bp)
                    .max(Milli(quote.min_material_demand_milli)),
            );
        }
    }

    let baseline_mat_cost = if refit_demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_quote_materials_batch(
            world,
            &corp_id,
            &refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
        )
        .map(|(_, c, _)| c)
        .unwrap_or_else(|_| {
            next_eval
                .synthesized_specs
                .estimated_cost
                .mul_bp_floor(refit_ratio_bp)
        })
    };

    let mut net_refit_demands = refit_demands.clone();
    apply_planned_fitout_stock_to_demands(
        onboard_parts_used,
        ordered_target_fitouts.len() as u32,
        &mut net_refit_demands,
    );
    let est_mat_milli = if net_refit_demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_quote_materials_batch(
            world,
            &corp_id,
            &net_refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
        )
        .map(|(_, c, _)| c)
        .unwrap_or_else(|_| {
            let rem = i128::from(ordered_target_fitouts.len() as u32 - onboard_parts_used);
            let den = i128::from((ordered_target_fitouts.len() as u32).max(1));
            Milli(((i128::from(baseline_mat_cost.raw()) * rem + den - 1) / den) as i64)
        })
    };
    let onboard_saved_milli = (baseline_mat_cost - est_mat_milli).max(Milli::ZERO);
    let labor_fee_milli = Milli(quote.labor_fee_milli);
    let corp_outlay = est_mat_milli + labor_fee_milli;

    let (payer_label, payer_balance, total_payer_price) = match &sh.owner {
        OwnerId::Polity(pid) => (
            "帝国国库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::Polity(pid.clone())),
            corp_outlay.mul_bp(quote.turnkey_markup_bp),
        ),
        OwnerId::NobleHouse(hid) => (
            "世家/行商金库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::NobleHouse(hid.clone())),
            corp_outlay.mul_bp(quote.turnkey_markup_bp),
        ),
        OwnerId::NpcEco(gid) => (
            "游商行会金库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::NpcEco(gid.clone())),
            corp_outlay.mul_bp(quote.turnkey_markup_bp),
        ),
        _ => (
            "造船巨企现金（内部料工直算）".to_string(),
            world.ledger.balance(&AccountId::Corp(corp_id.clone())),
            corp_outlay,
        ),
    };

    let mut validation_errors = Vec::new();
    if !next_eval.synthesized_specs.valid {
        validation_errors.extend(next_eval.synthesized_specs.validation_errors.clone());
    }
    let valid = validation_errors.is_empty() && changed_cnt > 0;
    let can_afford = payer_balance >= total_payer_price;

    let show_internal_cost =
        matches!(seat, Seat::Corp { .. } | Seat::System) || world.charter.audit_right;

    ShipInteriorRefitPreviewResponse {
        ok: true,
        error_zh: None,
        ship_id: ship_id.to_string(),
        ship_name: sh.name.clone(),
        is_rolling_zone_non_keel: true,
        refit_mode_label_zh: quote.mode_label_zh,
        refit_mode_note_zh: quote.mode_note_zh,
        changed_blocks: changed_cnt,
        total_blocks,
        refit_ratio_bp,
        est_material_cost_cr: if show_internal_cost {
            est_mat_milli.raw() / 1_000
        } else {
            0
        },
        onboard_parts_saved_cr: onboard_saved_milli.raw() / 1_000,
        labor_fee_cr: if show_internal_cost {
            labor_fee_milli.raw() / 1_000
        } else {
            0
        },
        total_payer_price_cr: total_payer_price.raw() / 1_000,
        payer_label_zh: payer_label,
        payer_balance_cr: payer_balance.raw() / 1_000,
        can_afford,
        valid,
        validation_errors,
        prev_class_name: prev_eval.dynamic_class_name.clone(),
        next_class_name: next_eval.dynamic_class_name.clone(),
        prev_role_tags_zh: prev_eval.capabilities.role_tags_zh.clone(),
        next_role_tags_zh: next_eval.capabilities.role_tags_zh.clone(),
        firepower_before: sh.specs.firepower_milli / 1_000,
        firepower_after: next_eval.synthesized_specs.firepower_milli / 1_000,
        armor_before: sh.specs.armor_milli / 1_000,
        armor_after: next_eval.synthesized_specs.armor_milli / 1_000,
        delta_v_before: sh.specs.delta_v_milli,
        delta_v_after: next_eval.synthesized_specs.delta_v_milli,
        cargo_cap_before: sh.specs.cargo_cap_milli / 1_000,
        cargo_cap_after: next_eval.synthesized_specs.cargo_cap_milli / 1_000,
        population_before: prev_eval.population_capacity_persons,
        population_after: next_eval.population_capacity_persons,
        staff_required_before: i64::from(sh.specs.crew_nominal),
        staff_required_after: i64::from(next_eval.synthesized_specs.crew_nominal),
        marine_capacity_before: plan.before.0,
        marine_capacity_after: plan.after.0,
        civilian_capacity_before: plan.before.1,
        civilian_capacity_after: plan.after.1,
        marine_cap_before: plan.before.0,
        marine_cap_after: plan.after.0,
        commercial_income_before_cr: prev_eval.commercial_income_per_port_milli / 1_000,
        commercial_income_after_cr: next_eval.commercial_income_per_port_milli / 1_000,
        duty_cycle_before_bp: prev_eval.duty_cycle_bp,
        duty_cycle_after_bp: next_eval.duty_cycle_bp,
        cell_fitouts_to_apply: applied_map,
    }
}

/// Project lightweight pre-calculated Interior Refit options onto `ViewShip` / `ViewCorpShip`.
pub fn project_ship_interior_refit_summary(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Option<ViewShipInteriorRefitSummary> {
    let sh = world.assets.ships.get(ship_id)?;
    // A legacy hull has only a reconstructed cutaway. Expose its interior to
    // the Lord, but do not price an entire catalog of nonexistent blueprint
    // presets on every seat refresh. Explicit previews still use plan_interior.
    let registered = resolve_ship_macro_state(world, ship_id);
    let with_presets = registered.is_some();
    let (layout, prev_eval) = match registered {
        Some(state) => state,
        None if matches!(seat, Seat::Lord { .. } | Seat::System) => {
            super::boarding_combat::resolve_or_synthesize_ship_macro_state(world, ship_id)?
        }
        None => return None,
    };
    let data = world.data_arc();

    let (can_refit_now, block_reason_zh) = match &sh.location {
        LocationId::System(sid) | LocationId::Depot(sid) => {
            let blocked = world
                .galaxy
                .systems
                .get(sid)
                .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());
            if blocked {
                (false, Some("所在星系正处于交战封锁中，解封后可原地改舱".into()))
            } else {
                (true, None)
            }
        }
        _ => (
            false,
            Some("舰船航行途中，停泊友方星港后即可原地改舱".into()),
        ),
    };

    let deck = native_deck(world, ship_id);
    let layout = refit_placements(world, ship_id, &layout);
    let coverage = deck.and_then(|d| {
        let geo = super::ship::build_deck_geometry_with_data(&data, d.chassis);
        super::ship::map_cells_to_blocks_with_data(&data, &geo, d).ok()
    });
    let blocks: Vec<ViewShipInteriorRefitBlock> = layout
        .blocks
        .iter()
        .map(|blk| {
            let locked_core = locked_compartment(deck, blk);
            let covered_cells = match (deck, &coverage) {
                (Some(d), Some(map)) => map.iter().filter_map(|(&id, &idx)|
                    (d.blocks[idx].anchor_cell == blk.anchor_cell).then_some(id)).collect(),
                (Some(_), None) => vec![blk.anchor_cell],
                _ => blk.covered_cells_with_data(&data, layout.chassis).unwrap_or_default(),
            };
            let compatible_fitouts: Vec<(FitOutKind, String)> = FitOutKind::ALL
                .iter()
                .copied()
                .filter(|f| {
                    !locked_core && f.is_compatible_with_data(&data, blk.shell)
                        && f.is_chassis_compatible_with_data(&data, layout.chassis)
                        && deck.is_none_or(|_| super::ship::SpaceBayShell::from_key(blk.shell.as_str())
                            .is_some_and(|shell| shell.compatible_with_fitout_with_data(&data, *f)))
                })
                .map(|f| (f, f.label_zh_with_data(&data).to_string()))
                .collect();
            ViewShipInteriorRefitBlock {
                anchor_cell: blk.anchor_cell,
                span_rows: blk.span_rows,
                span_cols: blk.span_cols,
                shell: blk.shell,
                shell_label_zh: blk.shell.label_zh_with_data(&data).to_string(),
                current_fitout: blk.fitout,
                current_fitout_label_zh: blk
                    .fitout
                    .map(|f| f.label_zh_with_data(&data).to_string())
                    .unwrap_or_else(|| "未装修".into()),
                locked_core,
                covered_cells,
                lock_reason_zh: if locked_core { "核心龙骨舱不可私改".into() } else { String::new() },
                compatible_fitouts,
            }
        })
        .collect();

    let preset_ids: Vec<&str> = data
        .section("/shipbuilding/macro_blocks_and_presets/interior_refit/preset_order")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let mut presets = Vec::new();
    let mut payer_label_zh = "帝国国库".to_string();
    for pid in preset_ids.into_iter().filter(|_| with_presets) {
        let lbl = data.str_at(
            &format!(
                "/shipbuilding/macro_blocks_and_presets/interior_refit/presets/{pid}/label_zh"
            ),
            pid,
        );
        let desc = data.str_at(
            &format!(
                "/shipbuilding/macro_blocks_and_presets/interior_refit/presets/{pid}/summary_zh"
            ),
            "",
        );
        let prev = preview_ship_interior_refit(world, seat, ship_id, None, Some(pid));
        if !prev.payer_label_zh.is_empty() {
            payer_label_zh = prev.payer_label_zh.clone();
        }
        if prev.ok && prev.valid && prev.changed_blocks > 0 {
            let mut deltas = Vec::new();
            let dfp = prev.firepower_after - prev.firepower_before;
            if dfp != 0 {
                deltas.push(format!("火力 {:+}", dfp));
            }
            let dmar = prev.marine_cap_after - prev.marine_cap_before;
            if dmar != 0 {
                deltas.push(format!("陆战 {:+}k", dmar / 1_000));
            }
            let dcargo = prev.cargo_cap_after - prev.cargo_cap_before;
            if dcargo != 0 {
                deltas.push(format!("货舱 {:+}", dcargo));
            }
            let dcomm = prev.commercial_income_after_cr - prev.commercial_income_before_cr;
            if dcomm != 0 {
                deltas.push(format!("商街 {:+} Cr/港", dcomm));
            }
            let dpop = prev.population_after - prev.population_before;
            if dpop != 0 {
                deltas.push(format!("载员 {:+}k", dpop / 1_000));
            }
            let delta_summary_zh = if deltas.is_empty() {
                "保持同级战力，切换特种功能舱".to_string()
            } else {
                deltas.join(" · ")
            };
            presets.push(ViewShipInteriorRefitPreset {
                preset_id: pid.to_string(),
                label_zh: lbl.to_string(),
                summary_zh: desc.to_string(),
                changed_blocks: prev.changed_blocks,
                total_blocks: prev.total_blocks,
                refit_ratio_bp: prev.refit_ratio_bp,
                total_price_cr: prev.total_payer_price_cr,
                onboard_saved_cr: prev.onboard_parts_saved_cr,
                can_afford: prev.can_afford,
                after_class_name: prev.next_class_name,
                after_role_tags_zh: prev.next_role_tags_zh,
                delta_summary_zh,
                cell_fitouts: prev.cell_fitouts_to_apply,
            });
        }
    }

    let mode_lbl = data.str_at(
        "/shipbuilding/macro_blocks_and_presets/interior_refit/mode_label_zh",
        "非龙骨局部轮流改装（不动毛坯 · 零干坞扣留）",
    );
    let mode_note = data.str_at(
        "/shipbuilding/macro_blocks_and_presets/interior_refit/summary_mode_note_zh",
        "",
    );

    Some(ViewShipInteriorRefitSummary {
        ship_id: ship_id.to_string(),
        ship_name: sh.name.clone(),
        chassis: layout.chassis,
        can_refit_now,
        block_reason_zh,
        refit_mode_label_zh: mode_lbl.to_string(),
        refit_mode_note_zh: mode_note.to_string(),
        payer_label_zh,
        current_class_name: prev_eval.dynamic_class_name,
        current_role_tags_zh: prev_eval.capabilities.role_tags_zh,
        blocks,
        presets,
    })
}

// ============================= 10. Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand, V2RulesConfig};

    #[test]
    fn watch_and_berths_reconcile_real_decks_and_refit() {
        let mut w = new_world_v2(
            "watch".into(),
            &GalaxySpec {
                map_seed: "watch".into(),
                empire_count: 2,
                ..Default::default()
            },
            "皇室".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let seat = Seat::Lord {
            polity_id: pid.clone(),
        };
        let corp = w.player_corp_id.clone();
        let cut = |w: &WorldV2, id: &str| {
            let v = crate::v2::boarding_combat::project_ship_cutaway_summary(w, &seat, id).unwrap();
            let ship = &w.assets.ships[id];
            assert_eq!(v.staff_required_total, i64::from(ship.specs.crew_nominal));
            assert_eq!(v.staff_assigned_total, i64::from(ship.crew_assigned));
            assert_eq!(
                v.cells
                    .iter()
                    .map(|c| c.staff_required_persons)
                    .sum::<i64>(),
                v.staff_required_total
            );
            assert_eq!(
                v.cells
                    .iter()
                    .map(|c| c.staff_assigned_persons)
                    .sum::<i64>(),
                v.staff_assigned_total
            );
            assert!(v
                .cells
                .iter()
                .all(|c| c.is_empty_corridor || c.staff_required_persons > 0));
            v
        };
        for hull in [HullClass::Corvette, HullClass::Cruiser] {
            let ship = w
                .assets
                .ships
                .values()
                .find(|sh| sh.owner == OwnerId::Polity(pid.clone()) && sh.specs.hull_class == hull)
                .unwrap();
            let id = ship.id.clone();
            let before = cut(&w, &id);
            assert_eq!(
                before.cells.len(),
                native_deck(&w, &id).unwrap().blocks.len()
            );
            let mut uneven = w.clone();
            uneven.assets.ships.get_mut(&id).unwrap().crew_assigned = 1001;
            assert_eq!(cut(&uneven, &id).staff_assigned_total, 1001);
            let ir = project_ship_interior_refit_summary(&w, &seat, &id).unwrap();
            let fixed = ir.blocks.iter().find(|b| b.locked_core).unwrap();
            let locked = BTreeMap::from([(fixed.anchor_cell, FitOutKind::BulkCargoRacks)]);
            assert!(!preview_ship_interior_refit(&w, &seat, &id, Some(&locked), None).valid);
            assert!(refit_ship_interior_fitout(&mut w, &corp, &id, &locked).is_err());
            if hull == HullClass::Cruiser {
                for fo in [
                    FitOutKind::HeavyMarineBarracks,
                    FitOutKind::CivilianHabitatCity,
                ] {
                    let b = ir
                        .blocks
                        .iter()
                        .find(|b| !b.locked_core && b.compatible_fitouts.iter().any(|f| f.0 == fo))
                        .unwrap();
                    assert!(b.anchor_cell >= ir.chassis.cell_count_with_data(w.data()));
                    let delta = BTreeMap::from([(b.anchor_cell, fo)]);
                    let old = cut(&w, &id);
                    let pv = preview_ship_interior_refit(&w, &seat, &id, Some(&delta), None);
                    assert!(
                        pv.ok && pv.valid,
                        "{:?} {:?}",
                        pv.error_zh,
                        pv.validation_errors
                    );
                    assert_eq!(pv.staff_required_before, old.staff_required_total);
                    assert_eq!(pv.delta_v_before, pv.delta_v_after);
                    assert_eq!(pv.staff_required_after, pv.staff_required_before);
                    assert_eq!(pv.marine_capacity_before, old.marine_capacity_total);
                    assert_eq!(pv.civilian_capacity_before, old.civilian_capacity_total);
                    refit_ship_interior_fitout(&mut w, &corp, &id, &delta).unwrap();
                    let after = cut(&w, &id);
                    assert_eq!(pv.staff_required_after, after.staff_required_total);
                    assert_eq!(pv.marine_capacity_after, after.marine_capacity_total);
                    assert_eq!(pv.civilian_capacity_after, after.civilian_capacity_total);
                    let cell = after
                        .cells
                        .iter()
                        .find(|c| c.cell_id == b.anchor_cell)
                        .unwrap();
                    assert_eq!(cell.fitout_kind, fo.as_str());
                    assert!(cell.embark_capacity_persons > 0);
                    let mut loaded = w.clone();
                    let role = if fo == FitOutKind::HeavyMarineBarracks {
                        crate::v2::ship_cohorts::ShipCohortRole::Marine
                    } else {
                        crate::v2::ship_cohorts::ShipCohortRole::Civilian
                    };
                    let cohorts = loaded.assets.ship_cohorts.get_mut(&id).unwrap();
                    let mut passengers = cohorts[0].clone();
                    passengers.role = role;
                    passengers.persons = 997;
                    cohorts.push(passengers);
                    let manifest = cut(&loaded, &id);
                    assert_eq!(
                        manifest
                            .cells
                            .iter()
                            .map(|c| c.embark_assigned_persons)
                            .sum::<i64>(),
                        997
                    );
                    w.ledger.verify_invariants().unwrap();
                }
            }
        }
    }

    #[test]
    fn capital_chassis_auto_classifies_armed_merchant_vs_liner_and_refits_in_port_without_rebuilding_shell()
    {
        let mut world = new_world_v2(
            "lego_cap_test".into(),
            &GalaxySpec {
                map_seed: "lego_seed_1".into(),
                empire_count: 2,
                ..Default::default()
            },
            "星穹皇室".into(),
            "天工造船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = world.player_corp_id.clone();

        let merchant_layout =
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        let merchant_eval = evaluate_macro_block_layout(world.corps.get(&cid), &merchant_layout);
        assert!(
            merchant_eval.synthesized_specs.valid,
            "merchant layout must be valid: {:?}",
            merchant_eval.synthesized_specs.validation_errors
        );
        assert_eq!(merchant_eval.role_archetype, "armed_merchantman");
        assert_eq!(merchant_eval.dynamic_class_name, "巨型远洋武装商船");

        let liner_layout = synthesize_preset_layout(BlockChassisTier::Capital, "armed_star_liner");
        let liner_eval = evaluate_macro_block_layout(world.corps.get(&cid), &liner_layout);
        assert!(
            liner_eval.synthesized_specs.valid,
            "liner layout must be valid: {:?}",
            liner_eval.synthesized_specs.validation_errors
        );
        assert_eq!(liner_eval.role_archetype, "armed_star_liner");
        assert_eq!(liner_eval.dynamic_class_name, "装甲星际客轮");
        assert!(
            (150_000..=500_000).contains(&liner_eval.population_capacity_persons),
            "Capital liner should carry 150k..500k persons, got {}",
            liner_eval.population_capacity_persons
        );
        assert!(
            merchant_eval.customer_quotes.merchant_quote.willingness_to_pay
                > liner_eval.customer_quotes.merchant_quote.willingness_to_pay
        );
        assert!(
            liner_eval.customer_quotes.voyager_quote.willingness_to_pay
                > merchant_eval.customer_quotes.voyager_quote.willingness_to_pay
        );
        assert!(
            liner_eval.structural.max_edge_util_bp < merchant_eval.structural.max_edge_util_bp,
            "HoneycombCellDeck shear-walls must yield lower edge shear utilization than OpenMegaBay!"
        );

        let room_id = world.room_id.clone();
        let save_rec = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Corp {
                    corp_id: cid.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::DesignMacroBlockBlueprint {
                    name: "远洋天商号".into(),
                    layout: merchant_layout.clone(),
                    blueprint_id: None,
                },
            },
        );
        assert!(
            save_rec.ok,
            "DesignMacroBlockBlueprint failed: {}",
            save_rec.message
        );
        let bp_id = world.corps[&cid]
            .blueprints
            .values()
            .find(|b| b.name == "远洋天商号")
            .unwrap()
            .id
            .clone();
        let bp = world.corps[&cid].blueprints[&bp_id].clone();
        let hq_sys = world.corps[&cid].hq_system_id.clone();

        let ship_id = "shp_lego_merch_1".to_string();
        world
            .assets
            .register_ship(crate::v2::types::ShipInstance {
                id: ship_id.clone(),
                name: "天商一号".into(),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: bp_id.clone(),
                hp_milli: bp.specs.max_hp_milli,
                remaining_dv_milli: bp.specs.delta_v_milli,
                specs: bp.specs.clone(),
                crew_assigned: bp.specs.crew_nominal,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(hq_sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();

        let shells_before: Vec<(u8, HullShellKind)> = merchant_layout
            .blocks
            .iter()
            .map(|b| (b.anchor_cell, b.shell))
            .collect();
        let cash_before = world.ledger.balance(&AccountId::Corp(cid.clone()));

        let mut refit_map = BTreeMap::new();
        refit_map.insert(3u8, FitOutKind::AssaultShuttleHangar);
        refit_map.insert(4u8, FitOutKind::ShipboardArmsFactory);
        refit_map.insert(5u8, FitOutKind::AssaultShuttleHangar);

        let refit_rec = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 2,
                seat: Seat::Corp {
                    corp_id: cid.clone(),
                },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::RefitShipInteriorFitOut {
                    ship_id: ship_id.clone(),
                    cell_fitouts: refit_map,
                },
            },
        );
        assert!(
            refit_rec.ok,
            "RefitShipInteriorFitOut failed: {}",
            refit_rec.message
        );
        for _ in 0..90 {
            let _ = crate::v2::timed_ops::step_timed_ops_day(&mut world).unwrap();
            if world.governance.timed_ops.ship_refits.is_empty() {
                break;
            }
        }
        world.ledger.verify_invariants().unwrap();

        let cash_spent = cash_before - world.ledger.balance(&AccountId::Corp(cid.clone()));
        assert!(
            cash_spent > Milli::ZERO && cash_spent < bp.specs.estimated_cost.mul_bp(3_000),
            "Fast interior FitOut refit must cost a small fraction of full hull build: spent={}, full_est={}",
            cash_spent.raw(),
            bp.specs.estimated_cost.raw()
        );

        let (after_layout, after_eval) = resolve_ship_macro_state(&world, &ship_id).unwrap();
        let shells_after: Vec<(u8, HullShellKind)> = after_layout
            .blocks
            .iter()
            .map(|b| (b.anchor_cell, b.shell))
            .collect();
        assert_eq!(
            shells_before, shells_after,
            "HullShell layer MUST NOT be rebuilt during an in-port FitOut refit!"
        );
        assert!(after_eval.underway_ammo_repair_bp > 0);
        assert_eq!(after_eval.commercial_income_per_port_milli, 0);
        assert_ne!(after_eval.dynamic_class_name, "巨型远洋武装商船");
    }

    #[test]
    fn outer_open_megabay_heavy_factory_triggers_shear_crack_and_all_three_fixes_resolve_it() {
        let mut cracked_layout =
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        for blk in &mut cracked_layout.blocks {
            if blk.anchor_cell == 3 {
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::ShipboardArmsFactory);
            }
            if blk.anchor_cell == 5 {
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::HeavyOreSolarRefinery);
            }
            if blk.anchor_cell == 7 {
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::BulkCargoRacks);
            }
        }

        let eval = evaluate_macro_block_layout(None, &cracked_layout);
        assert!(
            eval.structural.max_edge_util_bp > 10_000,
            "Outer OpenMegaBay heavy factories must trigger >10000 bp shear crack, got {} bp",
            eval.structural.max_edge_util_bp
        );
        assert!(!eval.structural.launch_safe);
        assert!(!eval.synthesized_specs.valid);
        assert_eq!(
            eval.structural.fix_suggestions.len(),
            3,
            "Must emit all 3 actionable StructuralFixSuggestion options"
        );

        let mut single_wing_crack = cracked_layout.clone();
        for blk in &mut single_wing_crack.blocks {
            if blk.anchor_cell == 5 {
                blk.fitout = Some(FitOutKind::BulkCargoRacks);
            }
        }
        let sw_eval = evaluate_macro_block_layout(None, &single_wing_crack);
        assert!(
            sw_eval.structural.max_edge_util_bp > 10_000,
            "Single outer heavy factory on unbraced OpenMegaBay must exceed 10000 bp, got {} bp",
            sw_eval.structural.max_edge_util_bp
        );
        assert_eq!(sw_eval.structural.fix_suggestions.len(), 3);

        for (idx, sug) in sw_eval.structural.fix_suggestions.iter().enumerate() {
            let fixed_layout = apply_structural_fix_suggestion(&single_wing_crack, sug);
            let fixed_eval = evaluate_macro_block_layout(None, &fixed_layout);
            assert!(
                fixed_eval.structural.max_edge_util_bp <= 10_000,
                "Fix option #{} ({:?}: {}) must resolve max_edge_util_bp <= 10000, got {} bp",
                idx + 1,
                sug.kind,
                sug.title_zh,
                fixed_eval.structural.max_edge_util_bp
            );
            assert!(fixed_eval.structural.launch_safe);
            assert!(
                fixed_eval.synthesized_specs.valid,
                "Fix option #{} must produce launch-valid specs: {:?}",
                idx + 1,
                fixed_eval.synthesized_specs.validation_errors
            );
        }

        let fix2_eval = evaluate_macro_block_layout(
            None,
            &apply_structural_fix_suggestion(
                &single_wing_crack,
                &sw_eval.structural.fix_suggestions[1],
            ),
        );
        let fix3_eval = evaluate_macro_block_layout(
            None,
            &apply_structural_fix_suggestion(
                &single_wing_crack,
                &sw_eval.structural.fix_suggestions[2],
            ),
        );
        assert!(
            fix2_eval.synthesized_specs.dry_mass_milli
                > fix3_eval.synthesized_specs.dry_mass_milli
        );
        assert!(fix2_eval.cruise_speed_milli < fix3_eval.cruise_speed_milli);
    }

    #[test]
    fn unpowered_gun_spam_scores_lower_than_balanced_and_larger_hulls_cruise_faster_with_lower_agility()
    {
        let balanced = synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought");
        let balanced_eval = evaluate_macro_block_layout(None, &balanced);
        assert!(balanced_eval.synthesized_specs.valid);
        assert!(balanced_eval.duty_cycle_bp >= 8_500);

        let b = |anchor_cell: u8, shell: HullShellKind, fitout: FitOutKind| MacroBlockPlacement {
            anchor_cell,
            span_rows: 1,
            span_cols: 1,
            shell,
            fitout: Some(fitout),
        };
        let gun_spam = MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(
                    0,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    1,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    2,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    3,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    4,
                    HullShellKind::ArmoredCitadelVault,
                    FitOutKind::ArmoredCommandBridge,
                ),
                b(
                    5,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    6,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    7,
                    HullShellKind::ArmoredCitadelVault,
                    FitOutKind::FusionReactorCore,
                ),
                b(
                    8,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    9,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
                b(
                    10,
                    HullShellKind::SternNozzleBay,
                    FitOutKind::MagneticTorchEngine,
                ),
                b(
                    11,
                    HullShellKind::ExteriorApertureBay,
                    FitOutKind::HeavyTurretOrSpinalMount,
                ),
            ],
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: "proc_standard".into(),
            preferred_hull_class: None,
        };
        let spam_eval = evaluate_macro_block_layout(None, &gun_spam);
        assert!(
            spam_eval.synthesized_specs.valid,
            "Power deficit must degrade duty_cycle_bp instead of blocking save: {:?}",
            spam_eval.synthesized_specs.validation_errors
        );
        assert!(
            spam_eval.duty_cycle_bp < 3_000,
            "9 uncooled/underpowered heavy guns on 1 reactor must tank duty_cycle_bp, got {}",
            spam_eval.duty_cycle_bp
        );
        assert!(
            spam_eval.trim_loss_bp == 0
                || spam_eval.frontline_battle_sim.score_bp
                    < balanced_eval.frontline_battle_sim.score_bp
        );
        assert!(
            spam_eval.customer_quotes.navy_quote.willingness_to_pay
                < balanced_eval.customer_quotes.navy_quote.willingness_to_pay,
            "Admiralty valuation must reject unpowered gun spam ({:?} vs {:?})",
            spam_eval.customer_quotes.navy_quote.willingness_to_pay,
            balanced_eval.customer_quotes.navy_quote.willingness_to_pay
        );
        let spam_best_quote = spam_eval
            .customer_quotes
            .navy_quote
            .willingness_to_pay
            .max(spam_eval.customer_quotes.merchant_quote.willingness_to_pay)
            .max(spam_eval.customer_quotes.voyager_quote.willingness_to_pay);
        let bal_best_quote = balanced_eval
            .customer_quotes
            .navy_quote
            .willingness_to_pay
            .max(balanced_eval.customer_quotes.merchant_quote.willingness_to_pay)
            .max(balanced_eval.customer_quotes.voyager_quote.willingness_to_pay);
        assert!(spam_best_quote < bal_best_quote);

        let small_escort = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Small, "escort"),
        );
        let titan_city = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Titan, "space_city_titan"),
        );
        let titan_war = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Titan, "dreadnought"),
        );
        assert!(small_escort.synthesized_specs.valid);
        assert!(
            titan_city.synthesized_specs.valid,
            "Titan city valid: {:?}",
            titan_city.synthesized_specs.validation_errors
        );
        assert!(
            titan_city.population_capacity_persons >= 1_500_000,
            "Titan space city must carry >= 1.5M persons, got {}",
            titan_city.population_capacity_persons
        );

        assert!(
            balanced_eval.cruise_speed_milli > small_escort.cruise_speed_milli
                && balanced_eval.delta_v_milli > small_escort.delta_v_milli,
            "Capital torch ship must beat Small escort in straight-line cruise ({} vs {}) and delta_v ({} vs {})",
            balanced_eval.cruise_speed_milli,
            small_escort.cruise_speed_milli,
            balanced_eval.delta_v_milli,
            small_escort.delta_v_milli
        );
        assert!(
            titan_war.cruise_speed_milli > balanced_eval.cruise_speed_milli
                && titan_war.delta_v_milli > balanced_eval.delta_v_milli,
            "Titan torch ship must beat Capital in straight-line cruise ({} vs {}) and delta_v ({} vs {})",
            titan_war.cruise_speed_milli,
            balanced_eval.cruise_speed_milli,
            titan_war.delta_v_milli,
            balanced_eval.delta_v_milli
        );
        assert!(
            small_escort.angular_agility_bp > balanced_eval.angular_agility_bp
                && balanced_eval.angular_agility_bp > titan_war.angular_agility_bp,
            "Angular agility must decrease with moment of inertia m*R^2: small={} > cap={} > titan={}",
            small_escort.angular_agility_bp,
            balanced_eval.angular_agility_bp,
            titan_war.angular_agility_bp
        );
    }

    #[test]
    fn thermal_adjacency_trim_penalty_multicell_and_empty_corridor_penetration() {
        let mut asym = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        asym.blocks.retain(|b| b.anchor_cell != 8);
        let asym_eval = evaluate_macro_block_layout(None, &asym);
        assert!(
            asym_eval.trim_loss_bp >= 2_500 && asym_eval.trim_note_zh.is_some(),
            "Asymmetric port-only stern nozzle must incur trim_loss_bp, got {}",
            asym_eval.trim_loss_bp
        );

        let mut hot_liner = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        let buffered_eval = evaluate_macro_block_layout(None, &hot_liner);
        assert!(
            buffered_eval
                .adjacency_links
                .iter()
                .any(|l| l.kind == AdjacencyLinkKind::WasteHeatDistrictHeating),
            "Hospital buffer between Reactor #7 and Habitat #3/#5 must trigger WasteHeatDistrictHeating"
        );
        if let Some(b4) = hot_liner.blocks.iter_mut().find(|b| b.anchor_cell == 4) {
            b4.fitout = Some(FitOutKind::CivilianHabitatCity);
        }
        let hot_eval = evaluate_macro_block_layout(None, &hot_liner);
        assert!(
            hot_eval
                .adjacency_links
                .iter()
                .any(|l| l.kind == AdjacencyLinkKind::HabitatHeatDiscomfort && l.cookoff_warning),
            "Reactor directly adjacent to CivilianHabitatCity must emit HabitatHeatDiscomfort + cookoff warning"
        );

        let mut bad_aperture =
            synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        if let Some(b4) = bad_aperture.blocks.iter_mut().find(|b| b.anchor_cell == 4) {
            b4.shell = HullShellKind::ExteriorApertureBay;
            b4.fitout = Some(FitOutKind::PointDefenseArray);
        }
        let bad_eval = evaluate_macro_block_layout(None, &bad_aperture);
        assert!(!bad_eval.synthesized_specs.valid);

        let mut open_bow = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        open_bow.blocks.retain(|b| b.anchor_cell != 1);
        let open_bow_eval = evaluate_macro_block_layout(None, &open_bow);
        assert!(open_bow_eval.empty_corridor_cells.contains(&1));
        assert!(
            open_bow_eval
                .frontline_battle_sim
                .highlights
                .iter()
                .any(|h| h.contains("留空骨架走廊")),
            "Empty bow cell must trigger unattenuated skeleton-corridor penetration highlight"
        );
    }

    #[test]
    fn shipboard_component_workshop_capital_and_titan_open_megabay_gate_and_metrics() {
        assert_eq!(
            FitOutKind::ALL.len(),
            16,
            "FitOutKind::ALL must contain 16 packages including ShipboardComponentWorkshop"
        );

        let catalog_preview = preview_ship_macro_layout(
            None,
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman"),
            None,
        );
        let ws_cat = catalog_preview
            .fitout_catalog
            .iter()
            .find(|f| f.kind == FitOutKind::ShipboardComponentWorkshop)
            .expect("FitOutCatalogView must expose ShipboardComponentWorkshop");
        assert_eq!(ws_cat.compatible_shells, vec![HullShellKind::OpenMegaBay]);
        assert_eq!(
            ws_cat.allowed_chassis,
            vec![BlockChassisTier::Capital, BlockChassisTier::Titan]
        );
        assert!(ws_cat.restrict_capital_titan_only);
        assert!(ws_cat.power_draw_unit_milli > 0);
        assert!(ws_cat.heat_gen_unit_milli > 0);
        assert!(ws_cat.industrial_dry_mass_units > 0);
        assert!(ws_cat.daily_component_fab_milli_capital > 0);
        assert!(ws_cat.daily_component_fab_milli_titan > ws_cat.daily_component_fab_milli_capital);

        let mut cap_layout =
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        let cap_open_anchor = cap_layout
            .blocks
            .iter()
            .find(|b| b.shell == HullShellKind::OpenMegaBay)
            .map(|b| b.anchor_cell)
            .expect("Capital armed_merchantman must have an OpenMegaBay cell");
        for b in &mut cap_layout.blocks {
            if b.anchor_cell == cap_open_anchor {
                b.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
            } else if b.fitout == Some(FitOutKind::ShipboardComponentWorkshop) {
                b.fitout = Some(FitOutKind::BulkCargoRacks);
            }
        }
        let cap_eval = evaluate_macro_block_layout(None, &cap_layout);
        assert!(
            cap_eval.synthesized_specs.valid && cap_eval.structural.launch_safe,
            "Capital OpenMegaBay workshop must be valid & launch_safe: {:?}",
            cap_eval.synthesized_specs.validation_errors
        );
        assert_eq!(cap_eval.component_workshop_cells, 1);
        assert!(cap_eval.workshop_power_draw_milli > 0);
        assert!(cap_eval.workshop_heat_gen_milli > 0);
        assert!(cap_eval.workshop_industrial_mass_milli > 0);
        assert!(cap_eval.daily_component_fab_rating_milli > 0);

        let mut titan_layout =
            synthesize_preset_layout(BlockChassisTier::Titan, "space_city_titan");
        let titan_open_anchor = titan_layout
            .blocks
            .iter()
            .find(|b| b.shell == HullShellKind::OpenMegaBay)
            .map(|b| b.anchor_cell)
            .expect("Titan space_city_titan must have an OpenMegaBay cell");
        for b in &mut titan_layout.blocks {
            if b.anchor_cell == titan_open_anchor {
                b.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
            } else if b.fitout == Some(FitOutKind::ShipboardComponentWorkshop) {
                b.fitout = Some(FitOutKind::BulkCargoRacks);
            }
        }
        let titan_eval = evaluate_macro_block_layout(None, &titan_layout);
        assert!(
            titan_eval.synthesized_specs.valid && titan_eval.structural.launch_safe,
            "Titan OpenMegaBay workshop must be valid & launch_safe: {:?}",
            titan_eval.synthesized_specs.validation_errors
        );
        assert_eq!(titan_eval.component_workshop_cells, 1);
        assert!(
            titan_eval.daily_component_fab_rating_milli > cap_eval.daily_component_fab_rating_milli,
            "Titan single-cell workshop daily fab rating ({}) must exceed Capital ({})",
            titan_eval.daily_component_fab_rating_milli,
            cap_eval.daily_component_fab_rating_milli
        );
    }

    #[test]
    fn shipboard_component_workshop_rejects_small_medium_or_wrong_shell_and_one_click_fixes() {
        for tier in [BlockChassisTier::Small, BlockChassisTier::Medium] {
            let mut bad_small_med = synthesize_preset_layout(tier, "armed_merchantman");
            let open_blk = bad_small_med
                .blocks
                .iter_mut()
                .find(|b| {
                    !matches!(
                        b.fitout,
                        Some(
                            FitOutKind::ArmoredCommandBridge
                                | FitOutKind::FusionReactorCore
                                | FitOutKind::MagneticTorchEngine
                        )
                    )
                })
                .expect("Small/Medium preset must have a non-critical bay cell");
            let target_cell = open_blk.anchor_cell;
            open_blk.shell = HullShellKind::OpenMegaBay;
            open_blk.fitout = Some(FitOutKind::ShipboardComponentWorkshop);

            let bad_eval = evaluate_macro_block_layout(None, &bad_small_med);
            assert!(
                !bad_eval.synthesized_specs.valid && !bad_eval.structural.launch_safe,
                "{tier:?} hull with ShipboardComponentWorkshop must fail validation and launch_safe"
            );
            assert!(
                bad_eval
                    .synthesized_specs
                    .validation_errors
                    .iter()
                    .any(|e| e.contains("随舰精密部件生产车间")),
                "Validation error must explain workshop chassis gate, got {:?}",
                bad_eval.synthesized_specs.validation_errors
            );
            let fix_idx = bad_eval
                .structural
                .fix_suggestions
                .iter()
                .position(|f| f.kind == StructuralFixKind::ResolveWorkshopConstraint)
                .expect("Must provide 1-click ResolveWorkshopConstraint fix suggestion on Small/Medium");

            let preview = preview_ship_macro_layout(None, bad_small_med, Some(fix_idx));
            assert!(
                preview.evaluation.synthesized_specs.valid,
                "1-click fix on {tier:?} must restore valid specs, errors: {:?}",
                preview.evaluation.synthesized_specs.validation_errors
            );
            let fixed_blk = preview
                .layout
                .blocks
                .iter()
                .find(|b| b.anchor_cell == target_cell)
                .unwrap();
            assert_eq!(fixed_blk.fitout, Some(FitOutKind::BulkCargoRacks));
        }

        let mut bad_shell_cap =
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        if let Some(b4) = bad_shell_cap.blocks.iter_mut().find(|b| b.anchor_cell == 4) {
            b4.shell = HullShellKind::HoneycombCellDeck;
            b4.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
        }
        let bad_shell_eval = evaluate_macro_block_layout(None, &bad_shell_cap);
        assert!(
            !bad_shell_eval.synthesized_specs.valid && !bad_shell_eval.structural.launch_safe,
            "Capital workshop on HoneycombCellDeck must fail validation"
        );
        let shell_fix_idx = bad_shell_eval
            .structural
            .fix_suggestions
            .iter()
            .position(|f| f.kind == StructuralFixKind::ResolveWorkshopConstraint)
            .expect("Must provide 1-click shell fix suggestion on Capital non-OpenMegaBay");
        let fixed_cap = preview_ship_macro_layout(None, bad_shell_cap, Some(shell_fix_idx));
        assert!(
            fixed_cap.evaluation.synthesized_specs.valid
                && fixed_cap.evaluation.structural.launch_safe,
            "1-click shell fix on Capital must switch shell to OpenMegaBay and pass validation: {:?}",
            fixed_cap.evaluation.synthesized_specs.validation_errors
        );
        let b4_after = fixed_cap
            .layout
            .blocks
            .iter()
            .find(|b| b.anchor_cell == 4)
            .unwrap();
        assert_eq!(b4_after.shell, HullShellKind::OpenMegaBay);
        assert_eq!(b4_after.fitout, Some(FitOutKind::ShipboardComponentWorkshop));
    }

    #[test]
    fn researched_subsystem_routes_bind_real_part_bom_and_diverge_us_vs_soviet_specs() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::patent_ecosystem::{sync_corp_frontier_unlocks, TechFrontier};
        use crate::v2::types::{GalaxySpec, V2RulesConfig};

        let spec = GalaxySpec {
            map_seed: "lego_rd_route_divergence_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut world_ion = new_world_v2(
            "room_ion".into(),
            &spec,
            "星穹皇室".into(),
            "磁镜远航造船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let mut world_torch = world_ion.clone();
        let cid = world_ion.player_corp_id.clone();

        let layout = synthesize_preset_layout(BlockChassisTier::Capital, "line_cruiser");
        let base_eval = evaluate_macro_block_layout(Some(&world_ion.corps[&cid]), &layout);
        assert!(base_eval.synthesized_specs.valid);
        assert_eq!(
            base_eval
                .synthesized_specs
                .part_bom
                .get("comp_gen0_thruster")
                .copied()
                .unwrap_or(0),
            2
        );

        for (w, prop_route, prop_zh, weap_route, weap_zh) in [
            (
                &mut world_ion,
                "helicon_mirror_drive",
                "磁镜高比冲远航路线",
                "thermal_fel_lance",
                "自由电子束与高密近防路线",
            ),
            (
                &mut world_torch,
                "z_pinch_torch",
                "轴向磁箍缩大推重比路线",
                "coilgun_spinal",
                "多级磁阻高穿甲重炮路线",
            ),
        ] {
            let plan = w
                .contracts
                .patent_ecosystem
                .corp_rd_plans
                .get_mut(&cid)
                .unwrap();
            let fp_p = plan
                .frontiers
                .get_mut(&TechFrontier::MagneticTorchPropulsion)
                .unwrap();
            fp_p.own_gen = 4;
            fp_p.mil_spec_gen = 4;
            fp_p.figure_of_merit_bp = 12_300;
            fp_p.route_id = prop_route.into();
            fp_p.route_zh = prop_zh.into();

            let fp_w = plan
                .frontiers
                .get_mut(&TechFrontier::HeavyNavalOrdnance)
                .unwrap();
            fp_w.own_gen = 4;
            fp_w.mil_spec_gen = 4;
            fp_w.figure_of_merit_bp = 12_300;
            fp_w.route_id = weap_route.into();
            fp_w.route_zh = weap_zh.into();

            sync_corp_frontier_unlocks(w, &cid);
        }

        let eval_ion = evaluate_macro_block_layout(Some(&world_ion.corps[&cid]), &layout);
        let eval_torch = evaluate_macro_block_layout(Some(&world_torch.corps[&cid]), &layout);

        assert!(
            eval_ion
                .synthesized_specs
                .part_bom
                .contains_key("comp_frontier_magnetic_torch_propulsion_gen4"),
            "Researched Gen.4 thruster SKU must bind into LEGO ship part_bom: {:?}",
            eval_ion.synthesized_specs.part_bom
        );
        assert!(
            eval_torch
                .synthesized_specs
                .part_bom
                .contains_key("comp_frontier_heavy_naval_ordnance_gen4"),
            "Researched Gen.4 ordnance SKU must bind into LEGO ship part_bom: {:?}",
            eval_torch.synthesized_specs.part_bom
        );

        assert!(
            eval_ion.synthesized_specs.delta_v_milli > eval_torch.synthesized_specs.delta_v_milli,
            "High-Isp mirror route Δv ({}) must exceed pinch-torch Δv ({})",
            eval_ion.synthesized_specs.delta_v_milli,
            eval_torch.synthesized_specs.delta_v_milli
        );
        assert!(
            eval_torch.synthesized_specs.accel_milli > eval_ion.synthesized_specs.accel_milli,
            "High-thrust pinch-torch accel ({}) must exceed mirror route accel ({})",
            eval_torch.synthesized_specs.accel_milli,
            eval_ion.synthesized_specs.accel_milli
        );
        assert!(
            eval_ion.synthesized_specs.pd_intercept_milli
                > eval_torch.synthesized_specs.pd_intercept_milli
                && eval_ion.synthesized_specs.thermal_firepower_milli
                    > eval_torch.synthesized_specs.thermal_firepower_milli,
            "FEL/PD route must yield higher thermal beam & point-defense swarm intercept"
        );
        assert!(
            eval_torch.synthesized_specs.penetration_milli
                > eval_ion.synthesized_specs.penetration_milli,
            "Spinal coilgun route must yield higher armor penetration"
        );

        assert!(
            eval_torch.synthesized_specs.firepower_milli
                <= (base_eval.synthesized_specs.firepower_milli * 135) / 100
                && eval_ion.synthesized_specs.delta_v_milli
                    <= (base_eval.synthesized_specs.delta_v_milli * 135) / 100,
            "Subsystem R&D modifiers must stay strictly bounded (<= 1.35x), zero runaway inflation"
        );
    }

    #[test]
    fn larger_hulls_unlock_physics_breakthroughs_higher_cost_efficiency_and_higher_margins() {
        let small = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Small, "escort"),
        );
        let medium = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Medium, "dreadnought"),
        );
        let capital = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought"),
        );
        let titan = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Titan, "dreadnought"),
        );

        for (label, ev) in [
            ("Small", &small),
            ("Medium", &medium),
            ("Capital", &capital),
            ("Titan", &titan),
        ] {
            assert!(
                ev.synthesized_specs.valid,
                "{label} preset must be valid: {:?}",
                ev.synthesized_specs.validation_errors
            );
            assert!(
                !ev.scale_breakthroughs.is_empty(),
                "{label} must report its physical scale breakthroughs"
            );
        }

        assert!(
            small.cost_efficiency_index_bp < medium.cost_efficiency_index_bp
                && medium.cost_efficiency_index_bp < capital.cost_efficiency_index_bp
                && capital.cost_efficiency_index_bp < titan.cost_efficiency_index_bp,
            "Cost-efficiency per credit must climb monotonically across scales: small={} < med={} < cap={} < titan={}",
            small.cost_efficiency_index_bp,
            medium.cost_efficiency_index_bp,
            capital.cost_efficiency_index_bp,
            titan.cost_efficiency_index_bp
        );

        let fp_per_cr = |ev: &MacroBlockEvaluation| -> i128 {
            (i128::from(ev.synthesized_specs.firepower_milli) * 1_000_000)
                / i128::from(ev.synthesized_specs.estimated_cost.raw().max(1))
        };
        assert!(
            fp_per_cr(&small) < fp_per_cr(&medium)
                && fp_per_cr(&medium) < fp_per_cr(&capital)
                && fp_per_cr(&capital) < fp_per_cr(&titan),
            "Firepower/Cr must rise with hull scale: small={} < med={} < cap={} < titan={}",
            fp_per_cr(&small),
            fp_per_cr(&medium),
            fp_per_cr(&capital),
            fp_per_cr(&titan)
        );

        assert!(
            small.customer_quotes.navy_quote.projected_margin_bp
                < medium.customer_quotes.navy_quote.projected_margin_bp
                && medium.customer_quotes.navy_quote.projected_margin_bp
                    < capital.customer_quotes.navy_quote.projected_margin_bp
                && capital.customer_quotes.navy_quote.projected_margin_bp
                    < titan.customer_quotes.navy_quote.projected_margin_bp,
            "Navy margin must climb with hull scale: small={} < med={} < cap={} < titan={}",
            small.customer_quotes.navy_quote.projected_margin_bp,
            medium.customer_quotes.navy_quote.projected_margin_bp,
            capital.customer_quotes.navy_quote.projected_margin_bp,
            titan.customer_quotes.navy_quote.projected_margin_bp
        );

        let small_frt = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Small, "freighter"),
        );
        let cap_merch = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman"),
        );
        let cargo_per_cr = |ev: &MacroBlockEvaluation| -> i128 {
            (i128::from(ev.synthesized_specs.cargo_cap_milli) * 1_000_000)
                / i128::from(ev.synthesized_specs.estimated_cost.raw().max(1))
        };
        assert!(
            cargo_per_cr(&cap_merch) > cargo_per_cr(&small_frt),
            "Capital armed merchantman cargo/Cr ({}) must beat Small freighter cargo/Cr ({})",
            cargo_per_cr(&cap_merch),
            cargo_per_cr(&small_frt)
        );

        let swarm_count = (capital.synthesized_specs.estimated_cost.raw()
            / small.synthesized_specs.estimated_cost.raw().max(1))
        .clamp(8, 30) as usize;
        let small_swarm = vec![small.synthesized_specs.clone(); swarm_count];
        let capital_solo = vec![capital.synthesized_specs.clone()];
        let (cap_hp_left_bp, swarm_hp_left_bp, _rounds) =
            crate::v2::military::simulate_fleet_duel_score(&capital_solo, &small_swarm, 12);
        assert!(
            cap_hp_left_bp > swarm_hp_left_bp,
            "Equal-cost Capital dreadnought (hp_left={cap_hp_left_bp} bp) must decisively outperform {swarm_count} Small escorts (hp_left={swarm_hp_left_bp} bp) via heavy-armor deflection & scale breakthroughs!"
        );
    }

    #[test]
    fn anti_swarm_thermal_presets_pass_topology_across_all_chassis() {
        for chassis in [
            BlockChassisTier::Small,
            BlockChassisTier::Medium,
            BlockChassisTier::Capital,
            BlockChassisTier::Titan,
        ] {
            let layout = synthesize_preset_layout(chassis, "anti_swarm_thermal");
            let ev = evaluate_macro_block_layout(None, &layout);
            assert!(
                ev.synthesized_specs.valid,
                "anti_swarm_thermal preset on {chassis:?} must pass all hard constraints, got issues: {:?}",
                ev.synthesized_specs.validation_errors
            );
            assert!(
                ev.synthesized_specs.firepower_milli > 0,
                "anti_swarm_thermal preset on {chassis:?} must have positive firepower"
            );
        }
    }

    #[test]
    fn custom_macro_block_lua_cost_firepower_and_preset_overrides_take_effect_immediately() {
        use std::fs;
        use std::path::Path;

        fn copy_dir_all(src: &Path, dst: &Path) {
            fs::create_dir_all(dst).unwrap();
            for entry in fs::read_dir(src).unwrap() {
                let entry = entry.unwrap();
                let ty = entry.file_type().unwrap();
                let dst_path = dst.join(entry.file_name());
                if ty.is_dir() {
                    copy_dir_all(&entry.path(), &dst_path);
                } else {
                    fs::copy(entry.path(), &dst_path).unwrap();
                }
            }
        }

        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap();
        let tmp_dir = std::env::temp_dir().join(format!(
            "sc_s1_macro_override_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        let data_dir = tmp_dir.join("data_v2");
        let scripts_dir = tmp_dir.join("scripts_v2");
        copy_dir_all(&repo_root.join("data/v2"), &data_dir);
        copy_dir_all(&repo_root.join("scripts/v2"), &scripts_dir);

        let base_data = CompiledV2Data::official_base();
        let base_dread =
            synthesize_preset_layout_with_data(&base_data, BlockChassisTier::Capital, "dreadnought");
        let base_ev = evaluate_macro_block_layout_with_data(&base_data, None, &base_dread);
        assert!(base_ev.synthesized_specs.valid);

        // Mutate `macro_blocks_and_presets.json`: double `gun_fire_base_milli` and `price_alloys`
        let mb_path = data_dir.join("shipbuilding/macro_blocks_and_presets.json");
        let mut mb_val: Value =
            serde_json::from_str(&fs::read_to_string(&mb_path).unwrap()).unwrap();
        let old_gun = mb_val["macro_eval_params"]["gun_fire_base_milli"]
            .as_i64()
            .unwrap();
        let old_price = mb_val["macro_eval_params"]["price_alloys"]
            .as_i64()
            .unwrap();
        mb_val["macro_eval_params"]["gun_fire_base_milli"] = json!(old_gun * 2);
        mb_val["macro_eval_params"]["price_alloys"] = json!(old_price * 3);
        fs::write(&mb_path, serde_json::to_string_pretty(&mb_val).unwrap()).unwrap();

        let modded = Arc::new(
            CompiledV2Data::load_from_dirs(&data_dir, &scripts_dir, &[])
                .expect("modded 2D bundle must load cleanly"),
        );
        let mod_ev = evaluate_macro_block_layout_with_data(&modded, None, &base_dread);
        assert!(mod_ev.synthesized_specs.valid);
        assert!(
            mod_ev.synthesized_specs.firepower_milli
                > base_ev.synthesized_specs.firepower_milli * 3 / 2,
            "Modded 2D gun_fire_base_milli must raise firepower ({} vs {})",
            mod_ev.synthesized_specs.firepower_milli,
            base_ev.synthesized_specs.firepower_milli
        );
        assert!(
            mod_ev.synthesized_specs.estimated_cost > base_ev.synthesized_specs.estimated_cost,
            "Modded 2D alloy price must raise estimated_cost ({:?} vs {:?})",
            mod_ev.synthesized_specs.estimated_cost,
            base_ev.synthesized_specs.estimated_cost
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
