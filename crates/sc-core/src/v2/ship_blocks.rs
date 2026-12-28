//! Phase 1 Macro-Block `HullShell × FitOut` LEGO Ship Designer,
//! Layer-3 Pure-Integer `StructuralGraph` Operator (`i128`), 3-Option Fix Advisor,
//! and Data + Lua Gameplay Synthesis Host (`data/v2/shipbuilding/macro_blocks_and_presets.json`
//! + `scripts/v2/shipbuilding/macro_block_eval.lua`).
//!
//! Strict engineering invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp` / `isqrt`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`).
//! - Zero money creation; all in-port `FitOut` refits settle strictly via JIT procurement + `world.ledger`.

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
        data.u16_at(&self.ptr("grid_rows"), 2).max(1) as u8
    }

    pub fn grid_rows(self) -> u8 {
        self.grid_rows_with_data(CompiledV2Data::official_base_static())
    }

    pub fn grid_cols_with_data(self, data: &CompiledV2Data) -> u8 {
        data.u16_at(&self.ptr("grid_cols"), 3).max(1) as u8
    }

    pub fn grid_cols(self) -> u8 {
        self.grid_cols_with_data(CompiledV2Data::official_base_static())
    }

    pub fn has_deep_core_with_data(self, data: &CompiledV2Data) -> bool {
        data.bool_at(&self.ptr("has_deep_core"), false)
    }

    pub fn has_deep_core(self) -> bool {
        self.has_deep_core_with_data(CompiledV2Data::official_base_static())
    }

    pub fn cell_count_with_data(self, data: &CompiledV2Data) -> u8 {
        data.u16_at(&self.ptr("cell_count"), 6).max(1) as u8
    }

    pub fn cell_count(self) -> u8 {
        self.cell_count_with_data(CompiledV2Data::official_base_static())
    }

    pub fn megadock_sections_with_data(self, data: &CompiledV2Data) -> u8 {
        data.u16_at(&self.ptr("megadock_sections"), 1).max(1) as u8
    }

    pub fn megadock_sections(self) -> u8 {
        self.megadock_sections_with_data(CompiledV2Data::official_base_static())
    }

    pub fn yard_scale_with_data(self, data: &CompiledV2Data) -> YardScale {
        parse_yard_scale(data.str_at(&self.ptr("yard_scale"), "capital"))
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
        i128::from(data.i64_at(&self.ptr("mass_scale"), 1)).max(1)
    }

    pub fn mass_scale(self) -> i128 {
        self.mass_scale_with_data(CompiledV2Data::official_base_static())
    }

    /// Characteristic cell center-to-center spacing in meters (`i128`).
    pub fn cell_span_meters_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("cell_span_meters"), 40)).max(1)
    }

    pub fn cell_span_meters(self) -> i128 {
        self.cell_span_meters_with_data(CompiledV2Data::official_base_static())
    }

    /// Natural-person capacity per `1×1` `CivilianHabitatCity` grid cell (`1k` quantum).
    pub fn habitat_persons_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("habitat_persons_per_cell"), 1_000)
    }

    pub fn habitat_persons_per_cell(self) -> i64 {
        self.habitat_persons_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Embarked marine capacity per `1×1` `HeavyMarineBarracks` grid cell (`1k` military quantum).
    pub fn marine_persons_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("marine_persons_per_cell"), 1_000)
    }

    pub fn marine_persons_per_cell(self) -> i64 {
        self.marine_persons_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Watch-crew staffing baseline per occupied `1×1` operational grid cell.
    pub fn watch_crew_per_cell_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("watch_crew_per_cell"), 500)
    }

    pub fn watch_crew_per_cell(self) -> i64 {
        self.watch_crew_per_cell_with_data(CompiledV2Data::official_base_static())
    }

    /// Compatibility aggregate watch crew derived directly from per-cell staffing (`cell_count / 2` active cells).
    pub fn base_watch_crew_with_data(self, data: &CompiledV2Data) -> u32 {
        let raw = self.watch_crew_per_cell_with_data(data)
            * (i64::from(self.cell_count_with_data(data)).max(2) / 2);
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

pub fn chassis_cell_catalog_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> Vec<MacroCellCoordDef> {
    let rows = chassis.grid_rows_with_data(data);
    let cols = chassis.grid_cols_with_data(data);
    let spine_col = cols / 2;
    let col_labels: Vec<&str> = data
        .section("/shipbuilding/hull_topologies/svg_canvas/col_labels_zh")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let bow_lbl = data.str_at("/shipbuilding/hull_topologies/svg_canvas/bow_label_zh", "舰首");
    let stern_lbl = data.str_at("/shipbuilding/hull_topologies/svg_canvas/stern_label_zh", "舰尾");
    let mid_prefix = data.str_at("/shipbuilding/hull_topologies/svg_canvas/mid_prefix_zh", "中段");

    let mut out = Vec::with_capacity(chassis.cell_count_with_data(data) as usize);
    for r in 0..rows {
        for c in 0..cols {
            let cid = r * cols + c;
            let col_lbl = col_labels
                .get(c as usize)
                .copied()
                .unwrap_or_else(|| col_labels.last().copied().unwrap_or(""));
            let row_lbl = if r == 0 {
                bow_lbl.to_string()
            } else if r + 1 == rows {
                stern_lbl.to_string()
            } else {
                format!("{mid_prefix}{r}")
            };
            out.push(MacroCellCoordDef {
                cell_id: cid,
                row: r,
                col: c,
                z_layer: 0,
                label_zh: format!("{row_lbl}·{col_lbl} (#{cid})"),
                is_deep_core: false,
                is_spine: c == spine_col,
                is_bow_row: r == 0,
                is_stern_row: r + 1 == rows,
                is_exterior_perimeter: c == 0 || c + 1 == cols || r == 0 || r + 1 == rows,
            });
        }
    }
    if chassis.has_deep_core_with_data(data) {
        let base_ptr = format!(
            "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}",
            chassis.as_str()
        );
        let dc_id = data.u16_at(&format!("{base_ptr}/deep_core_cell_id"), 15) as u8;
        let dc_r = data.u16_at(&format!("{base_ptr}/deep_core_row"), 2) as u8;
        let dc_c = data.u16_at(&format!("{base_ptr}/deep_core_col"), 1) as u8;
        let dc_z = data.i64_at(&format!("{base_ptr}/deep_core_z"), -1) as i8;
        let dc_lbl = data.str_at(
            &format!("{base_ptr}/deep_core_label_zh"),
            "深层主龙骨核心井 (#15)",
        );
        out.push(MacroCellCoordDef {
            cell_id: dc_id,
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
    out
}

pub fn chassis_cell_catalog(chassis: BlockChassisTier) -> Vec<MacroCellCoordDef> {
    chassis_cell_catalog_with_data(CompiledV2Data::official_base_static(), chassis)
}

/// Undirected structural adjacency edges `(u, v)` (`u < v`) for a chassis tier read from `data`.
pub fn chassis_structural_edges_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> Vec<(u8, u8)> {
    let rows = chassis.grid_rows_with_data(data);
    let cols = chassis.grid_cols_with_data(data);
    let mut edges = BTreeSet::new();
    for r in 0..rows {
        for c in 0..cols {
            let u = r * cols + c;
            if c + 1 < cols {
                edges.insert((u, u + 1));
            }
            if r + 1 < rows {
                edges.insert((u, u + cols));
            }
        }
    }
    if chassis.has_deep_core_with_data(data) {
        let base_ptr = format!(
            "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}",
            chassis.as_str()
        );
        let dc_id = data.u16_at(&format!("{base_ptr}/deep_core_cell_id"), 15) as u8;
        if let Some(arr) = data
            .section(&format!("{base_ptr}/deep_core_neighbors"))
            .and_then(Value::as_array)
        {
            for item in arr {
                if let Some(nb_i) = item.as_i64() {
                    let nb = nb_i as u8;
                    if nb != dc_id {
                        let pair = if nb < dc_id { (nb, dc_id) } else { (dc_id, nb) };
                        edges.insert(pair);
                    }
                }
            }
        }
    }
    edges.into_iter().collect()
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

    /// Base structural frame dry mass per cell (before chassis `mass_scale`).
    pub fn frame_mass_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("frame_mass_units"), 24))
    }

    pub fn frame_mass_units(self) -> i128 {
        self.frame_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    /// Intrinsic structural shear stiffness per cell.
    pub fn shear_stiffness_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("shear_stiffness_units"), 44))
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

    pub fn is_chassis_compatible_with_data(
        self,
        data: &CompiledV2Data,
        chassis: BlockChassisTier,
    ) -> bool {
        let ch_str = chassis.as_str();
        data.section(&self.ptr("allowed_chassis"))
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(ch_str)))
    }

    pub fn is_chassis_compatible(self, chassis: BlockChassisTier) -> bool {
        self.is_chassis_compatible_with_data(CompiledV2Data::official_base_static(), chassis)
    }

    pub fn is_compatible_with_data(self, data: &CompiledV2Data, shell: HullShellKind) -> bool {
        let sh_str = shell.as_str();
        data.section(&self.ptr("compatible_shells"))
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(sh_str)))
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
    pub fn equip_and_payload_mass_units_with_data(self, data: &CompiledV2Data) -> (i128, i128) {
        (
            i128::from(data.i64_at(&self.ptr("equip_dry_mass_units"), 0)),
            i128::from(data.i64_at(&self.ptr("payload_mass_units"), 0)),
        )
    }

    pub fn equip_and_payload_mass_units(self) -> (i128, i128) {
        self.equip_and_payload_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    /// Base continuous reactor power draw per cell before chassis `mass_scale` (`Milli`).
    pub fn base_power_draw_unit_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("power_draw_unit_milli"), 0)
    }

    pub fn base_power_draw_unit_milli(self) -> i64 {
        self.base_power_draw_unit_milli_with_data(CompiledV2Data::official_base_static())
    }

    /// Base waste-heat generation per cell before chassis `mass_scale` (`Milli`).
    pub fn base_heat_gen_unit_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("heat_gen_unit_milli"), 0)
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

    pub fn capacity_mult_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("capacity_mult_bp"), 10_000))
    }

    pub fn capacity_mult_bp(self) -> i128 {
        self.capacity_mult_bp_with_data(CompiledV2Data::official_base_static())
    }

    pub fn frame_mass_mult_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("frame_mass_mult_bp"), 10_000))
    }

    pub fn frame_mass_mult_bp(self) -> i128 {
        self.frame_mass_mult_bp_with_data(CompiledV2Data::official_base_static())
    }

    pub fn gravity_damping_bp_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("gravity_damping_bp"), 10_000))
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
        let dc_id = data.u16_at(
            &format!(
                "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/deep_core_cell_id",
                chassis.as_str()
            ),
            15,
        ) as u8;
        if chassis.has_deep_core_with_data(data) && self.anchor_cell == dc_id {
            if sr != 1 || sc != 1 {
                return Err(format!("泰坦深层核心井 (#{dc_id}) 仅支持 1×1 独立舱段"));
            }
            return Ok(vec![dc_id]);
        }
        let rows = chassis.grid_rows_with_data(data);
        let cols = chassis.grid_cols_with_data(data);
        let grid_cells = rows * cols;
        if self.anchor_cell >= grid_cells {
            return Err(format!(
                "格子编号 #{} 超出 {:?} 底盘范围 (0..{})",
                self.anchor_cell,
                chassis,
                chassis.cell_count_with_data(data)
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

/// Synthesize canonical starting `MacroBlockLayout` templates directly from `macro_blocks_and_presets.json`!
pub fn synthesize_preset_layout_with_data(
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

    let sg_ptr = "/shipbuilding/macro_blocks_and_presets/structural_graph_params";
    let grav_k = i128::from(data.i64_at(&format!("{sg_ptr}/grav_k_factor"), 1_500));
    let accel_thrust_f =
        i128::from(data.i64_at(&format!("{sg_ptr}/accel_thrust_factor"), 8_500));
    let accel_max_bp = i128::from(data.i64_at(&format!("{sg_ptr}/accel_factor_max_bp"), 22_000));
    let axial_f = i128::from(data.i64_at(&format!("{sg_ptr}/axial_inertial_factor"), 160));
    let cant_mass_f = i128::from(data.i64_at(&format!("{sg_ptr}/cantilever_mass_factor"), 65));
    let cant_eq_f = i128::from(data.i64_at(&format!("{sg_ptr}/cantilever_equip_factor"), 310));
    let girder_cap_cfg = i128::from(data.i64_at(&format!("{sg_ptr}/girder_cap_bp"), 15_500));
    let spine_stiff_bon =
        i128::from(data.i64_at(&format!("{sg_ptr}/spine_keel_stiff_bonus"), 48));
    let hc_direct_bon = i128::from(data.i64_at(
        &format!("{sg_ptr}/honeycomb_direct_stiff_bonus"),
        95,
    ));
    let hc_braced_bon = i128::from(data.i64_at(
        &format!("{sg_ptr}/honeycomb_braced_stiff_bonus"),
        84,
    ));
    let outer_open_pen =
        i128::from(data.i64_at(&format!("{sg_ptr}/outer_open_bay_penalty"), 8));
    let min_outer_open_stiff =
        i128::from(data.i64_at(&format!("{sg_ptr}/min_outer_open_stiffness"), 48));
    let edge_cap_f = i128::from(data.i64_at(&format!("{sg_ptr}/edge_cap_factor"), 1_550));
    let wing_shear_f =
        i128::from(data.i64_at(&format!("{sg_ptr}/direct_wing_shear_factor"), 260));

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

#[derive(Debug, Clone, Serialize)]
struct SelectedSubsystemSku {
    id: String,
    subtype: String,
    fom_bp: i64,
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
            .max(crate::v2::corp_science::compute_component_physical_fom_bp_with_data(data, specs, category))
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
    let coords = chassis_cell_catalog_with_data(data, chassis);
    let edges_topo = chassis_structural_edges_with_data(data, chassis);
    let mass_scale = chassis.mass_scale_with_data(data);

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
        resolve_cells_for_layout_with_data(data, layout, &coords, &mut validation_errors, corp);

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
            &edges_topo,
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
            &coords,
            &edges_topo,
            raw_thrust_graph_units,
            corp,
        ));
    }
    if max_edge_util_bp > red_crack_bp {
        fix_suggestions.extend(build_three_structural_fix_suggestions_with_data(
            data,
            layout,
            &cells,
            &edges_topo,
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

    let syn = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/macro_block_eval.lua",
        "evaluate_macro_block_synthesis",
        &ctx_json,
    )
    .expect("macro_block_eval.lua::evaluate_macro_block_synthesis must succeed");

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
    let coords = chassis_cell_catalog_with_data(data, layout.chassis);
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
                &coords,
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
                &coords,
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
        let tc = resolve_cells_for_layout_with_data(data, &tl, &coords, &mut dummy_errs, corp);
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
        let tc = resolve_cells_for_layout_with_data(data, &tl, &coords, &mut te, corp);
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
        let tc = resolve_cells_for_layout_with_data(data, &tl, &coords, &mut te, corp);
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
            let tc2 = resolve_cells_for_layout_with_data(data, &tl2, &coords, &mut te, corp);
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
pub fn resolve_ship_capabilities(
    world: &WorldV2,
    ship: &crate::v2::types::ShipInstance,
) -> ShipCapabilities {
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

/// Resolve authoritative module-driven `ShipCapabilities` for any `BlueprintV2`.
pub fn blueprint_capabilities(bp: &BlueprintV2) -> ShipCapabilities {
    if let Some(ev) = bp.block_eval.as_ref() {
        if !ev.capabilities.role_tags_zh.is_empty() || ev.capabilities.skeleton_immutable {
            return ev.capabilities.clone();
        }
    }
    if let Some(layout) = bp.block_layout.as_ref() {
        return evaluate_macro_block_layout(None, layout).capabilities;
    }
    let can_fight =
        crate::v2::military::is_warship(bp.hull_class) || bp.specs.firepower_milli >= 8_000;
    let can_haul = bp.specs.cargo_cap_milli > 0 || bp.hull_class == HullClass::Freighter;
    let can_mine = bp.specs.mining_yield_bp > 0 || bp.hull_class == HullClass::Mining;
    let can_colonize = bp.specs.colony_speed_bp > 0 || bp.hull_class == HullClass::Colony;
    let can_survey = bp.hull_class == HullClass::Survey
        || (bp.specs.delta_v_milli >= 5_500 && bp.hull_class == HullClass::Corvette);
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
        .insert(ship_id.to_string(), next_layout);
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), next_eval);
    if let Some(rt) = world.assets.ship_deck_states.get_mut(ship_id) {
        if let Ok(updated_deck) = crate::v2::ship::validate_deck_interior_refit_delta_with_data(
            &data,
            &rt.layout,
            &new_fitout_map,
        ) {
            rt.layout = updated_deck;
            crate::v2::ship::recompute_end_of_round_systems_with_data(&data, &luts, rt);
        }
    }
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    Ok((old_class, new_class))
}

struct InteriorRefitQuoteLua {
    refit_ratio_bp: i64,
    min_material_demand_milli: i64,
    onboard_credit_bp: i64,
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
        onboard_credit_bp: res
            .get("onboard_credit_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0),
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

    let (base_layout, prev_eval) = resolve_ship_macro_state(world, ship_id).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "舰船「{ship_name}」不是采用积木毛坯×装修架构建造的舰体，无法执行模块化室内重装修"
        ))
    })?;

    let data = world.data_arc();
    let mut next_layout = base_layout.clone();
    let mut changed_blocks = BTreeSet::new();
    let mut changed_target_fitouts = Vec::new();

    for (&cell_id, &new_fo) in cell_fitouts {
        if !new_fo.is_chassis_compatible_with_data(&data, base_layout.chassis) {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 不可安装「{}」：该重型精密车间仅限大型主力船壳 (Capital · 12格) 与泰坦船壳 (Titan · 16格) 安装，当前为 {:?}",
                new_fo.label_zh_with_data(&data),
                base_layout.chassis
            )));
        }
        let Some((b_idx, blk)) = next_layout
            .blocks
            .iter_mut()
            .enumerate()
            .find(|(_, b)| {
                b.covered_cells_with_data(&data, base_layout.chassis)
                    .is_ok_and(|cov| cov.contains(&cell_id))
            })
        else {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 为无毛坯骨架走廊，不可在不焊毛坯舱的情况下直接安装内部装修"
            )));
        };
        if !new_fo.is_compatible_with_data(&data, blk.shell) {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 的现有毛坯「{}」无法兼容内部装修「{}」（不拆毛坯不可跨结构强装）",
                blk.shell.label_zh_with_data(&data),
                new_fo.label_zh_with_data(&data)
            )));
        }
        if blk.fitout != Some(new_fo) {
            blk.fitout = Some(new_fo);
            if changed_blocks.insert(b_idx) {
                changed_target_fitouts.push(new_fo);
            }
        }
    }

    if changed_blocks.is_empty() {
        return Err(CoreError::InvalidAction(
            "所选舱格已是目标内部装修用途，无需改装".into(),
        ));
    }

    let next_eval = {
        let corp = world.corps.get(corp_id);
        evaluate_macro_block_layout_with_data(&data, corp, &next_layout)
    };
    if !next_eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(format!(
            "重装修后物理/龙骨应力校验未通过：{}",
            next_eval.synthesized_specs.validation_errors.join("；")
        )));
    }

    let total_blocks = next_layout.blocks.len().max(1) as i64;
    let changed_cnt = changed_blocks.len() as i64;
    let quote = eval_interior_refit_quote_lua(
        &data,
        changed_cnt,
        total_blocks,
        next_eval.synthesized_specs.estimated_cost.raw(),
        0,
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
    let onboard_parts_used = crate::v2::space_city::consume_shipboard_components_for_fitout_refit(
        world,
        ship_id,
        &changed_target_fitouts,
        &mut refit_demands,
    );

    let est_jit_mat_cost = if refit_demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_quote_materials_batch(
            world,
            corp_id,
            &refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
        )?
        .1
    };
    let bom_credit_saved = (baseline_jit_mat_cost - est_jit_mat_cost).max(Milli::ZERO);
    let labor_wage_fee = Milli(quote.labor_fee_milli);
    let total_corp_outlay_est = est_jit_mat_cost + labor_wage_fee;

    let corp_acc = AccountId::Corp(corp_id.to_string());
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
            if world.ledger.balance(&corp_acc) < total_corp_outlay_est {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足以支付内部重装修物料与技工费 {}（当前余额 {}）",
                    fmt_milli(total_corp_outlay_est),
                    fmt_milli(world.ledger.balance(&corp_acc))
                )));
            }
        }
    }

    let mat_paid = if refit_demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_procure_materials(
            world,
            corp_id,
            &refit_demands,
            JitProcurementChannel::AutoCheapest,
            None,
            &format!("港口内部快改 {ship_id}"),
        )?
        .0
    };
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

    let overrides_entry = world
        .assets
        .ship_fitouts
        .entry(ship_id.to_string())
        .or_default();
    for (&cid, &fo) in cell_fitouts {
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
        .insert(ship_id.to_string(), next_layout);
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), next_eval);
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
    pub locked_core: bool,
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

    let Some((base_layout, prev_eval)) = resolve_ship_macro_state(world, ship_id) else {
        return err_resp(format!(
            "「{}」非积木毛坯×内饰架构舰船，无法进行模块化内舱重装",
            sh.name
        ));
    };

    let mut target_map = if let Some(pid) = preset_id {
        synthesize_interior_refit_preset_for_layout_with_data(&data, &base_layout, pid)
    } else {
        BTreeMap::new()
    };
    if let Some(custom) = custom_cell_fitouts {
        for (&k, &v) in custom {
            target_map.insert(k, v);
        }
    }

    let mut next_layout = base_layout.clone();
    let mut changed_blocks = BTreeSet::new();
    let mut applied_map = BTreeMap::new();
    let mut compat_errors = Vec::new();

    for (&cid, &fo) in &target_map {
        if !fo.is_chassis_compatible_with_data(&data, base_layout.chassis) {
            compat_errors.push(format!(
                "舱格 #{cid} 不可安装「{}」（需大型/泰坦船壳）",
                fo.label_zh_with_data(&data)
            ));
            continue;
        }
        if let Some((idx, blk)) = next_layout.blocks.iter_mut().enumerate().find(|(_, b)| {
            b.covered_cells_with_data(&data, base_layout.chassis)
                .is_ok_and(|cov| cov.contains(&cid))
        }) {
            if !fo.is_compatible_with_data(&data, blk.shell) {
                compat_errors.push(format!(
                    "舱格 #{cid} 毛坯「{}」不兼容「{}」",
                    blk.shell.label_zh_with_data(&data),
                    fo.label_zh_with_data(&data)
                ));
                continue;
            }
            if blk.fitout != Some(fo) {
                blk.fitout = Some(fo);
                changed_blocks.insert(idx);
                applied_map.insert(blk.anchor_cell, fo);
            }
        }
    }

    let next_eval =
        evaluate_macro_block_layout_with_data(&data, world.corps.get(&corp_id), &next_layout);
    let total_blocks = next_layout.blocks.len().max(1) as u32;
    let changed_cnt = changed_blocks.len() as u32;

    let onboard_stock_qty = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|sc| {
            sc.shipboard_component_stock
                .values()
                .map(|&v| i64::from(v))
                .sum::<i64>()
        })
        .unwrap_or(0);

    let quote = eval_interior_refit_quote_lua(
        &data,
        i64::from(changed_cnt),
        i64::from(total_blocks),
        next_eval.synthesized_specs.estimated_cost.raw(),
        onboard_stock_qty,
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

    let onboard_saved_milli = if quote.onboard_credit_bp > 0 && changed_cnt > 0 {
        baseline_mat_cost.mul_bp_floor(quote.onboard_credit_bp)
    } else {
        Milli::ZERO
    };
    let est_mat_milli = (baseline_mat_cost - onboard_saved_milli).max(Milli::ZERO);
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

    let mut validation_errors = compat_errors;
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
        firepower_before: prev_eval.synthesized_specs.firepower_milli / 1_000,
        firepower_after: next_eval.synthesized_specs.firepower_milli / 1_000,
        armor_before: prev_eval.synthesized_specs.armor_milli / 1_000,
        armor_after: next_eval.synthesized_specs.armor_milli / 1_000,
        delta_v_before: prev_eval.synthesized_specs.delta_v_milli,
        delta_v_after: next_eval.synthesized_specs.delta_v_milli,
        cargo_cap_before: prev_eval.synthesized_specs.cargo_cap_milli / 1_000,
        cargo_cap_after: next_eval.synthesized_specs.cargo_cap_milli / 1_000,
        population_before: prev_eval.population_capacity_persons,
        population_after: next_eval.population_capacity_persons,
        marine_cap_before: prev_eval.marine_capacity_persons,
        marine_cap_after: next_eval.marine_capacity_persons,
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
    let (layout, prev_eval) = resolve_ship_macro_state(world, ship_id)?;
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

    let blocks: Vec<ViewShipInteriorRefitBlock> = layout
        .blocks
        .iter()
        .map(|blk| {
            let locked_core = matches!(
                blk.fitout,
                Some(
                    FitOutKind::ArmoredCommandBridge
                        | FitOutKind::FusionReactorCore
                        | FitOutKind::MagneticTorchEngine
                )
            ) || blk.shell == HullShellKind::ArmoredCitadelVault
                || blk.shell == HullShellKind::SternNozzleBay;
            let compatible_fitouts: Vec<(FitOutKind, String)> = FitOutKind::ALL
                .iter()
                .copied()
                .filter(|f| {
                    f.is_compatible_with_data(&data, blk.shell)
                        && f.is_chassis_compatible_with_data(&data, layout.chassis)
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
    for pid in preset_ids {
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
