//! Phase 1 Macro-Block `HullShell × FitOut` LEGO Ship Designer,
//! 4-Constraint Pure-Integer `StructuralGraph` (`i128`), 3-Option Fix Advisor,
//! Vacuum "Larger = Faster" Kinematics, Thermal/Power Adjacency,
//! and 3-Scenario Micro-Simulation Customer Valuation.
//!
//! Strict engineering invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp` / `isqrt`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`).
//! - Zero money creation; all in-port `FitOut` refits settle strictly via JIT procurement + `world.ledger`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::{ln_milli_ratio, Milli};
use crate::v2::corp_science::{compute_component_physical_fom_bp, is_process_unlocked};
use crate::v2::military::{hop_travel_days, HOP_DELTA_V_COST_MILLI};
use crate::v2::types::{
    AccountId, BlueprintSlotInstallV2, BlueprintV2, ComponentCategory, ComponentDevStage,
    CorpState, FrozenShipSpecs, HullClass, JitProcurementChannel, LocationId, MaterialFamily,
    OwnerId, Seat, WorldV2, YardScale,
};
use crate::v2::vic3_economy;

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
fn isqrt_i128(x: i128) -> i128 {
    if x <= 0 {
        return 0;
    }
    (x as u128).isqrt() as i128
}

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

    pub fn grid_rows(self) -> u8 {
        match self {
            Self::Small => 2,
            Self::Medium => 3,
            Self::Capital => 4,
            Self::Titan => 5,
        }
    }

    pub fn grid_cols(self) -> u8 {
        3
    }

    pub fn has_deep_core(self) -> bool {
        matches!(self, Self::Titan)
    }

    pub fn cell_count(self) -> u8 {
        match self {
            Self::Small => 6,
            Self::Medium => 9,
            Self::Capital => 12,
            Self::Titan => 16,
        }
    }

    pub fn megadock_sections(self) -> u8 {
        match self {
            Self::Small => 1,
            Self::Medium => 2,
            Self::Capital => 4,
            Self::Titan => 6,
        }
    }

    pub fn yard_scale(self) -> YardScale {
        match self {
            Self::Small => YardScale::Small,
            Self::Medium => YardScale::Medium,
            Self::Capital | Self::Titan => YardScale::Capital,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Small => "小型通用船壳 (2×3 · 6格)",
            Self::Medium => "中型通用船壳 (3×3 · 9格)",
            Self::Capital => "大型主力船壳 (4×3 · 12格)",
            Self::Titan => "泰坦移动舰城船壳 (5×3+深核 · 16格)",
        }
    }

    /// Structural & payload mass multiplier per macro-block cell (in integer units).
    pub fn mass_scale(self) -> i128 {
        match self {
            Self::Small => 1,
            Self::Medium => 5,
            Self::Capital => 20,
            Self::Titan => 120,
        }
    }

    /// Characteristic cell center-to-center spacing in meters (`i128`).
    pub fn cell_span_meters(self) -> i128 {
        match self {
            Self::Small => 40,
            Self::Medium => 80,
            Self::Capital => 150,
            Self::Titan => 320,
        }
    }

    /// Natural-person capacity per `1×1` `CivilianHabitatCity` grid cell (`1k` quantum):
    /// - `Small` grid cell: `1,000` (`1k`) residents/cell
    /// - `Medium` grid cell: `12,000` (`12k`) residents/cell -> `2..4` cells = `24k–48k` persons!
    /// - `Capital` grid cell: `100,000` (`10万`) residents/cell -> `2..5` cells = `20万–50万` persons!
    /// - `Titan` grid cell: `800,000` (`80万`) residents/cell -> `2..6` cells = `160万–500万+` persons!
    pub fn habitat_persons_per_cell(self) -> i64 {
        match self {
            Self::Small => 1_000,
            Self::Medium => 12_000,
            Self::Capital => 100_000,
            Self::Titan => 800_000,
        }
    }

    /// Embarked marine capacity per `1×1` `HeavyMarineBarracks` grid cell (`1k` military quantum):
    /// - `Small`: `1k`/cell, `Medium`: `2k`/cell, `Capital`: `20k`/cell, `Titan`: `150k`/cell.
    pub fn marine_persons_per_cell(self) -> i64 {
        match self {
            Self::Small => 1_000,
            Self::Medium => 2_000,
            Self::Capital => 20_000,
            Self::Titan => 150_000,
        }
    }

    /// Watch-crew staffing baseline per occupied `1×1` operational grid cell (multiplied by each
    /// cell's `FitOutKind::watch_crew_weight_bp`, summed across installed cells, reduced by fire-control
    /// automation, and quantized to `1k` military units):
    /// - `Small` cell: `500` (`0.5k`/cell -> 4–6 cells ≈ `2k–3k` before automation)
    /// - `Medium` cell: `2,000` (`2k`/cell -> 6–9 cells ≈ `10k–18k`)
    /// - `Capital` cell: `5,000` (`5k`/cell -> 8–12 cells ≈ `30k–60k`)
    /// - `Titan` cell: `20,000` (`20k`/cell -> 12–16 cells ≈ `180k–320k`)
    pub fn watch_crew_per_cell(self) -> i64 {
        match self {
            Self::Small => 500,
            Self::Medium => 2_000,
            Self::Capital => 5_000,
            Self::Titan => 20_000,
        }
    }

    /// Compatibility aggregate watch crew derived directly from per-cell staffing (`cell_count / 2` active cells).
    pub fn base_watch_crew(self) -> u32 {
        let raw = self.watch_crew_per_cell() * ((self.cell_count() as i64).max(2) / 2);
        (((raw + 500) / 1_000).max(1) * 1_000) as u32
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

pub fn chassis_cell_catalog(chassis: BlockChassisTier) -> Vec<MacroCellCoordDef> {
    let rows = chassis.grid_rows();
    let mut out = Vec::with_capacity(chassis.cell_count() as usize);
    for r in 0..rows {
        for c in 0..3u8 {
            let cid = r * 3 + c;
            let col_lbl = match c {
                0 => "左舷",
                1 => "中轴",
                _ => "右舷",
            };
            let row_lbl = if r == 0 {
                "舰首".to_string()
            } else if r + 1 == rows {
                "舰尾".to_string()
            } else {
                format!("中段{}", r)
            };
            out.push(MacroCellCoordDef {
                cell_id: cid,
                row: r,
                col: c,
                z_layer: 0,
                label_zh: format!("{row_lbl}·{col_lbl} (#{cid})"),
                is_deep_core: false,
                is_spine: c == 1,
                is_bow_row: r == 0,
                is_stern_row: r + 1 == rows,
                is_exterior_perimeter: c == 0 || c == 2 || r == 0 || r + 1 == rows,
            });
        }
    }
    if chassis.has_deep_core() {
        out.push(MacroCellCoordDef {
            cell_id: 15,
            row: 2,
            col: 1,
            z_layer: -1,
            label_zh: "深层主龙骨核心井 (#15)".to_string(),
            is_deep_core: true,
            is_spine: true,
            is_bow_row: false,
            is_stern_row: false,
            is_exterior_perimeter: false,
        });
    }
    out
}

/// Undirected structural adjacency edges `(u, v)` (`u < v`) for a chassis tier.
pub fn chassis_structural_edges(chassis: BlockChassisTier) -> Vec<(u8, u8)> {
    let rows = chassis.grid_rows();
    let mut edges = BTreeSet::new();
    for r in 0..rows {
        for c in 0..3u8 {
            let u = r * 3 + c;
            if c + 1 < 3 {
                edges.insert((u, u + 1));
            }
            if r + 1 < rows {
                edges.insert((u, u + 3));
            }
        }
    }
    if chassis.has_deep_core() {
        // DeepCore (#15 at row=2, col=1, z=-1) braces the 5 central spine/midship cells:
        // (1,1)=4, (2,0)=6, (2,1)=7, (2,2)=8, (3,1)=10.
        for nb in [4u8, 6, 7, 8, 10] {
            edges.insert((nb, 15));
        }
    }
    edges.into_iter().collect()
}

// ============================= 2. Layer 1 (`HullShell`) × Layer 2 (`FitOut`) =============================

/// Layer 1: Slow-build physical load-bearing structural bay (`HullShell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HullShellKind {
    /// High clear span & volume, low shear stiffness, instant whole-bay depressurization on breach, zero boarding cover.
    OpenMegaBay,
    /// Dense load-bearing bulkheads — acts as structural shear-wall stiffening the spine, auto-seals breaches, high boarding defense cover.
    HoneycombCellDeck,
    /// Heavy blast/radiation-shielded core well for reactors, capacitor banks, or central armored bridge.
    ArmoredCitadelVault,
    /// Must sit on outer perimeter facing vacuum: turrets, point-defense, radiator wings, sensors, boarding airlocks.
    ExteriorApertureBay,
    /// Aft row with unobstructed exhaust: propulsion engines.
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

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::OpenMegaBay => "大跨度通高巨舱",
            Self::HoneycombCellDeck => "多分隔蜂窝承重舱",
            Self::ArmoredCitadelVault => "重装甲核心井",
            Self::ExteriorApertureBay => "外舷开口平台",
            Self::SternNozzleBay => "尾部承推喷管井",
        }
    }

    pub fn summary_zh(self) -> &'static str {
        match self {
            Self::OpenMegaBay => "无隔柱超大净空（装重工厂/大宗货架/商业街/机库）；抗剪刚度低、破口整舱失压、跳帮无掩体",
            Self::HoneycombCellDeck => "密集承力隔墙与气密门（充当整舰钢筋承重墙！）；破口自动闭锁、巷战极易防守，不可塞巨型工业重机",
            Self::ArmoredCitadelVault => "厚重防爆防辐射内井；安放聚变反应堆或中央装甲舰桥，阻断高能穿甲",
            Self::ExteriorApertureBay => "贴外圈朝向真空；安装重炮、近防反导网、散热翼或观测舰桥",
            Self::SternNozzleBay => "位于舰尾末排且尾流无遮挡；安装长磁喷管聚变火炬推进阵列",
        }
    }

    /// Base structural frame dry mass per cell (before chassis `mass_scale`).
    pub fn frame_mass_units(self) -> i128 {
        match self {
            Self::OpenMegaBay => 24,
            Self::HoneycombCellDeck => 46,
            Self::ArmoredCitadelVault => 68,
            Self::ExteriorApertureBay => 36,
            Self::SternNozzleBay => 42,
        }
    }

    /// Intrinsic structural shear stiffness per cell.
    pub fn shear_stiffness_units(self) -> i128 {
        match self {
            Self::OpenMegaBay => 44,
            Self::HoneycombCellDeck => 210,
            Self::ArmoredCitadelVault => 175,
            Self::ExteriorApertureBay => 95,
            Self::SternNozzleBay => 135,
        }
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

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BulkCargoRacks => "标准大宗货架/液货罐",
            Self::ShipboardArmsFactory => "随舰武器与备件制造工厂",
            Self::ShipboardComponentWorkshop => "随舰精密部件生产车间",
            Self::StarCommercialPromenade => "繁华星际商业街/免税市场",
            Self::AssaultShuttleHangar => "突击登陆艇/无人机机库",
            Self::HeavyOreSolarRefinery => "重型矿石精炼/日冕转换厂",
            Self::CivilianHabitatCity => "平民居住社区/远洋移民舱",
            Self::HeavyMarineBarracks => "重装陆战队兵营",
            Self::FireControlSupercomputer => "超算火控与电子战中心",
            Self::FieldHospitalBioLab => "战地医院与异星生物实验室",
            Self::FusionReactorCore => "高功率聚变反应堆核心",
            Self::ArmoredCommandBridge => "重装甲中央指挥舰桥",
            Self::HeavyTurretOrSpinalMount => "重型主炮塔/中轴脊柱巨炮",
            Self::PointDefenseArray => "近防反导与接舷防卫网",
            Self::ThermalRadiatorWing => "微通道辐射散热翼阵",
            Self::MagneticTorchEngine => "长磁喷管聚变火炬引擎",
        }
    }

    pub fn compatible_shells(self) -> &'static [HullShellKind] {
        match self {
            Self::BulkCargoRacks
            | Self::ShipboardArmsFactory
            | Self::ShipboardComponentWorkshop
            | Self::StarCommercialPromenade
            | Self::AssaultShuttleHangar
            | Self::HeavyOreSolarRefinery => &[HullShellKind::OpenMegaBay],

            Self::CivilianHabitatCity
            | Self::HeavyMarineBarracks
            | Self::FireControlSupercomputer
            | Self::FieldHospitalBioLab => &[HullShellKind::HoneycombCellDeck],

            Self::FusionReactorCore => &[HullShellKind::ArmoredCitadelVault],
            Self::ArmoredCommandBridge => &[
                HullShellKind::ArmoredCitadelVault,
                HullShellKind::ExteriorApertureBay,
            ],
            Self::HeavyTurretOrSpinalMount => &[
                HullShellKind::ExteriorApertureBay,
                HullShellKind::ArmoredCitadelVault,
            ],
            Self::PointDefenseArray | Self::ThermalRadiatorWing => {
                &[HullShellKind::ExteriorApertureBay]
            }
            Self::MagneticTorchEngine => &[HullShellKind::SternNozzleBay],
        }
    }

    pub fn allowed_chassis_tiers(self) -> &'static [BlockChassisTier] {
        match self {
            Self::ShipboardComponentWorkshop => {
                &[BlockChassisTier::Capital, BlockChassisTier::Titan]
            }
            _ => &BlockChassisTier::ALL,
        }
    }

    pub fn is_chassis_compatible(self, chassis: BlockChassisTier) -> bool {
        self.allowed_chassis_tiers().contains(&chassis)
    }

    pub fn is_compatible_with(self, shell: HullShellKind) -> bool {
        self.compatible_shells().contains(&shell)
    }

    pub fn default_for_shell(shell: HullShellKind) -> Self {
        match shell {
            HullShellKind::OpenMegaBay => Self::BulkCargoRacks,
            HullShellKind::HoneycombCellDeck => Self::CivilianHabitatCity,
            HullShellKind::ArmoredCitadelVault => Self::FusionReactorCore,
            HullShellKind::ExteriorApertureBay => Self::HeavyTurretOrSpinalMount,
            HullShellKind::SternNozzleBay => Self::MagneticTorchEngine,
        }
    }

    /// Equipment dry mass + full-load payload mass per cell (before chassis `mass_scale`).
    pub fn equip_and_payload_mass_units(self) -> (i128, i128) {
        match self {
            Self::BulkCargoRacks => (20, 76),
            Self::ShipboardArmsFactory => (128, 28),
            Self::ShipboardComponentWorkshop => (142, 32),
            Self::StarCommercialPromenade => (34, 18),
            Self::AssaultShuttleHangar => (48, 22),
            Self::HeavyOreSolarRefinery => (134, 26),
            Self::CivilianHabitatCity => (32, 14),
            Self::HeavyMarineBarracks => (42, 16),
            Self::FireControlSupercomputer => (36, 6),
            Self::FieldHospitalBioLab => (30, 10),
            Self::FusionReactorCore => (66, 42),
            Self::ArmoredCommandBridge => (38, 6),
            Self::HeavyTurretOrSpinalMount => (62, 10),
            Self::PointDefenseArray => (28, 6),
            Self::ThermalRadiatorWing => (20, 4),
            Self::MagneticTorchEngine => (54, 58),
        }
    }

    /// Base continuous reactor power draw per cell before chassis `mass_scale` (`Milli`).
    pub fn base_power_draw_unit_milli(self) -> i64 {
        match self {
            Self::BulkCargoRacks => 1_000,
            Self::ShipboardArmsFactory => 24_000,
            Self::ShipboardComponentWorkshop => 34_000,
            Self::StarCommercialPromenade => 8_000,
            Self::AssaultShuttleHangar => 10_000,
            Self::HeavyOreSolarRefinery => 18_000,
            Self::CivilianHabitatCity => 6_000,
            Self::HeavyMarineBarracks => 5_000,
            Self::FireControlSupercomputer => 22_000,
            Self::FieldHospitalBioLab => 7_000,
            Self::FusionReactorCore => 0,
            Self::ArmoredCommandBridge => 8_000,
            Self::HeavyTurretOrSpinalMount => 42_000,
            Self::PointDefenseArray => 16_000,
            Self::ThermalRadiatorWing => 3_000,
            Self::MagneticTorchEngine => 20_000,
        }
    }

    /// Base waste-heat generation per cell before chassis `mass_scale` (`Milli`).
    pub fn base_heat_gen_unit_milli(self) -> i64 {
        match self {
            Self::BulkCargoRacks => 0,
            Self::ShipboardArmsFactory => 20_000,
            Self::ShipboardComponentWorkshop => 28_000,
            Self::StarCommercialPromenade => 3_000,
            Self::AssaultShuttleHangar => 4_000,
            Self::HeavyOreSolarRefinery => 22_000,
            Self::CivilianHabitatCity => 5_000,
            Self::HeavyMarineBarracks => 2_000,
            Self::FireControlSupercomputer => 26_000,
            Self::FieldHospitalBioLab => 3_000,
            Self::FusionReactorCore => 28_000,
            Self::ArmoredCommandBridge => 3_000,
            Self::HeavyTurretOrSpinalMount => 34_000,
            Self::PointDefenseArray => 13_000,
            Self::ThermalRadiatorWing => 0,
            Self::MagneticTorchEngine => 24_000,
        }
    }

    /// Base daily certified Layer-2 ship component fabrication progress per intact cell (`1_000 Milli = 1.000` component).
    pub fn daily_component_fab_base_milli(self, chassis: BlockChassisTier) -> i64 {
        if self != Self::ShipboardComponentWorkshop {
            return 0;
        }
        match chassis {
            BlockChassisTier::Capital => 250,
            BlockChassisTier::Titan => 750,
            BlockChassisTier::Small | BlockChassisTier::Medium => 0,
        }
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

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::StandardSteel => "标准高强舰用钢龙骨",
            Self::CarbonNanoKeel => "碳纳米复合承力龙骨",
            Self::InertialGravityMesh => "惯性引力平衡承力网",
        }
    }

    pub fn capacity_mult_bp(self) -> i128 {
        match self {
            Self::StandardSteel => 10_000,
            Self::CarbonNanoKeel => 15_200,
            Self::InertialGravityMesh => 19_800,
        }
    }

    pub fn frame_mass_mult_bp(self) -> i128 {
        match self {
            Self::StandardSteel => 10_000,
            Self::CarbonNanoKeel => 8_800,
            Self::InertialGravityMesh => 9_100,
        }
    }

    pub fn gravity_damping_bp(self) -> i128 {
        match self {
            Self::InertialGravityMesh => 6_500, // -35% self-gravity tidal shear
            _ => 10_000,
        }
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
    pub fn covered_cells(&self, chassis: BlockChassisTier) -> Result<Vec<u8>, String> {
        let sr = self.span_rows.max(1);
        let sc = self.span_cols.max(1);
        if sr > 2 || sc > 2 {
            return Err(format!(
                "积木跨度 {}×{} 超出上限（仅支持 1×1, 1×2, 2×1, 2×2）",
                sr, sc
            ));
        }
        if chassis.has_deep_core() && self.anchor_cell == 15 {
            if sr != 1 || sc != 1 {
                return Err("泰坦深层核心井 (#15) 仅支持 1×1 独立舱段".into());
            }
            return Ok(vec![15]);
        }
        let rows = chassis.grid_rows();
        let grid_cells = rows * 3;
        if self.anchor_cell >= grid_cells {
            return Err(format!(
                "格子编号 #{} 超出 {:?} 底盘范围 (0..{})",
                self.anchor_cell,
                chassis,
                chassis.cell_count()
            ));
        }
        let r0 = self.anchor_cell / 3;
        let c0 = self.anchor_cell % 3;
        if r0 + sr > rows || c0 + sc > 3 {
            return Err(format!(
                "格子 #{} 处的 {}×{} 跨格积木越出船体边界",
                self.anchor_cell, sr, sc
            ));
        }
        let mut cells = Vec::with_capacity((sr * sc) as usize);
        for dr in 0..sr {
            for dc in 0..sc {
                cells.push((r0 + dr) * 3 + (c0 + dc));
            }
        }
        Ok(cells)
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
    pub fn from_util_bp(util_bp: u32) -> Self {
        if util_bp > 10_000 {
            Self::RedCrack
        } else if util_bp >= 9_000 {
            Self::Orange
        } else if util_bp >= 7_000 {
            Self::Yellow
        } else {
            Self::Green
        }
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
    /// Reactor adjacent to weapon/engine: direct-feed fast charge (`+charge_bp`) + cook-off splash warning.
    GoldenDirectFeed,
    /// Reactor directly adjacent to `CivilianHabitatCity`: bulkhead heat discomfort (`-penalty_bp`).
    HabitatHeatDiscomfort,
    /// Reactor buffered by 1 intermediate bay before `CivilianHabitatCity`: waste-heat district heating (`+bonus_bp`).
    WasteHeatDistrictHeating,
    /// `ShipboardArmsFactory` adjacent to `BulkCargoRacks` / `HeavyOreSolarRefinery`: direct material conveyor.
    IndustrialFeedLoop,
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
/// Roles (warship / boarding / freight / mining / colony / survey / voyager flagship) are NEVER
/// hardcoded to fixed ship classes — swapping interior fit-outs in port dynamically shifts roles
/// while the shipyard-welded `HullShell` skeleton remains permanently immutable!
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipCapabilities {
    pub can_fight: bool,
    pub can_board: bool,
    pub can_haul: bool,
    pub can_mine: bool,
    pub can_colonize: bool,
    pub can_survey: bool,
    /// True if the immutable hull skeleton (`Medium`/`Capital`/`Titan`) has at least one `OpenMegaBay`
    /// ("大肚子"通高巨舱) and one `HoneycombCellDeck` so a Noble Voyager House can buy this hull and
    /// refit its interior into a Chartered Voyager Flagship without rebuilding the hull skeleton.
    pub can_voyage_flagship: bool,
    /// Hull skeleton (`HullShell` / `keel_material` / chassis grid) is permanently locked after launch.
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
    // --- [p4a-workshop-voyager] Capital/Titan Onboard Component Workshop Telemetry ---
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
    /// Performance-per-credit efficiency index relative to a Gen.1 Small escort baseline (`10_000 bp = 1.00x`).
    /// Larger hulls naturally exceed `10_000 bp` via Square-Cube volume, Lawson confinement, long-nozzle Δv,
    /// and km-scale accelerator/armor breakthroughs.
    #[serde(default)]
    pub cost_efficiency_index_bp: u32,
    /// Human-readable summary of physical constraints broken by this hull scale.
    #[serde(default)]
    pub scale_breakthroughs: Vec<String>,
    pub synthesized_specs: FrozenShipSpecs,
}

// ============================= 4. Preset Layout Synthesizer =============================

/// Synthesize canonical starting `MacroBlockLayout` templates in pure Rust (zero JS hardcoding).
pub fn synthesize_preset_layout(chassis: BlockChassisTier, preset: &str) -> MacroBlockLayout {
    let b = |anchor_cell: u8,
             span_rows: u8,
             span_cols: u8,
             shell: HullShellKind,
             fitout: FitOutKind| MacroBlockPlacement {
        anchor_cell,
        span_rows,
        span_cols,
        shell,
        fitout: Some(fitout),
    };

    let blocks = match (chassis, preset) {
        (BlockChassisTier::Small, "industrial_ark") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],
        (BlockChassisTier::Small, "armed_merchantman") => vec![
            b(0, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],
        (BlockChassisTier::Small, _) => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],

        (BlockChassisTier::Medium, "armed_star_liner") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
            b(5, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Medium, "armed_merchantman") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
            b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Medium, "anti_swarm_thermal") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Medium, _) => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],

        (BlockChassisTier::Capital, "armed_star_liner") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(5, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
            b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Capital, "assault_carrier") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
            b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
            b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Capital, "anti_swarm_thermal") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Capital, "dreadnought") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 2, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(6, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Capital, "industrial_ark") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::ShipboardArmsFactory),
            b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
            b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],
        (BlockChassisTier::Capital, _) => vec![
            // Default Capital: Giant Ocean-Going Armed Merchantman ("armed_merchantman")
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(8, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
            b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
        ],

        (BlockChassisTier::Titan, "anti_swarm_thermal") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(9, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(10, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(11, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(13, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],
        (BlockChassisTier::Titan, "dreadnought") => vec![
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 2, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(9, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
            b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(13, 1, 2, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],
        (BlockChassisTier::Titan, _) => vec![
            // Space-City Metropolis Titan ("space_city_titan"): 2x2 Eco-Dome + Commercial + Defense + Twin Torch
            b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
            b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
            b(3, 2, 2, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
            b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
            b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(9, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
            b(10, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
            b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
            b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(13, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
        ],
    };

    MacroBlockLayout {
        chassis,
        blocks,
        reinforce_steel_girders: false,
        keel_material: if chassis == BlockChassisTier::Titan {
            KeelMaterialTier::CarbonNanoKeel
        } else {
            KeelMaterialTier::StandardSteel
        },
        material_family: MaterialFamily::Superalloy,
        process_id: "proc_standard".to_string(),
        preferred_hull_class: None,
    }
}

/// Apply one of the 3 Rust-generated `StructuralFixSuggestion` items to a `MacroBlockLayout`
/// deterministically (used by `POST /api/v2/ship_layout.preview` so JS performs zero fix math).
pub fn apply_structural_fix_suggestion(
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
                || b.covered_cells(next.chassis)
                    .is_ok_and(|cov| cov.contains(&cid))
        }) {
            b.shell = sh;
        }
    }
    for (&cid, &fo) in &fix.cell_fitout_overrides {
        if let Some(b) = next.blocks.iter_mut().find(|b| {
            b.anchor_cell == cid
                || b.covered_cells(next.chassis)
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
            .flat_map(|b| b.covered_cells(next.chassis).unwrap_or_default())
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
            if !b
                .fitout
                .is_some_and(|f| f.is_compatible_with(HullShellKind::HoneycombCellDeck))
            {
                b.fitout = Some(FitOutKind::HeavyMarineBarracks);
            }
        }
    }
    next
}

// ============================= 5. Core 4-Constraint Evaluator =============================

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

pub fn is_multi_cell_span_unlocked(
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
    let max_char = c
        .science
        .materials
        .values()
        .map(|m| m.characterization_bp)
        .max()
        .unwrap_or(3_800);
    if area == 2 {
        max_char >= 3_500 || c.unlocked_tags.contains("macro_span_2")
    } else {
        max_char >= 3_800 || c.unlocked_tags.contains("macro_span_4")
    }
}

/// Evaluate the StructuralGraph (`Constraint 1`) on resolved cell grid without generating recursive fix suggestions.
fn compute_structural_graph_raw(
    chassis: BlockChassisTier,
    cells: &[CellResolved],
    edges_topo: &[(u8, u8)],
    reinforce_steel_girders: bool,
    keel_material: KeelMaterialTier,
    raw_thrust_units: i128,
) -> (Vec<StructuralEdgeEval>, u32, Option<(u8, u8)>, i64, i64) {
    let n = cells.len();
    let mass_scale = chassis.mass_scale();
    let l_cell = chassis.cell_span_meters();
    let d_min_sq = l_cell * l_cell;

    // 1. Compute center of mass in 1000x grid coordinates
    let mut total_m: i128 = 0;
    let mut sum_mr: i128 = 0;
    let mut sum_mc: i128 = 0;
    for cell in cells {
        let m = cell.wet_mass_units * mass_scale;
        total_m += m;
        sum_mr += m * (cell.coord.row as i128) * 1_000;
        sum_mc += m * (cell.coord.col as i128) * 1_000;
    }
    let cm_r_milli = if total_m > 0 { sum_mr / total_m } else { 1_000 };
    let _cm_c_milli = if total_m > 0 { sum_mc / total_m } else { 1_000 };

    // 2. Pairwise Self-Gravity load G_i = sum_{j != i} K_grav * M_i * M_j / max(D_ij^2, D_min^2)
    // Calibrated so million-ton Capital/Titan hulls experience meaningful self-gravity tidal stress.
    let grav_damp_bp = keel_material.gravity_damping_bp();
    let mut cell_grav_load = vec![0i128; n];
    let mut total_grav_load: i128 = 0;
    for i in 0..n {
        let mi = cells[i].wet_mass_units * mass_scale;
        for j in (i + 1)..n {
            let mj = cells[j].wet_mass_units * mass_scale;
            let dr = (cells[i].coord.row as i128) - (cells[j].coord.row as i128);
            let dc = (cells[i].coord.col as i128) - (cells[j].coord.col as i128);
            let dz = (cells[i].coord.z_layer as i128) - (cells[j].coord.z_layer as i128);
            let grid_d2 = (dr * dr + dc * dc + dz * dz).max(1);
            let phys_d2 = (grid_d2 * l_cell * l_cell).max(d_min_sq);
            // K_grav scaled in integer units so self-gravity tidal stress grows smoothly toward Capital/Titan scale:
            let g_raw = (mi * mj * 1_500) / phys_d2;
            let g_ij = (g_raw * grav_damp_bp) / 10_000;
            cell_grav_load[i] += g_ij;
            cell_grav_load[j] += g_ij;
            total_grav_load += g_ij;
        }
    }

    // 3. Thrust inertial & cantilever bending shear load per cell:
    // T_i = F_accel * M_i + cantilever wing moment for off-spine heavy machinery!
    let accel_factor_bp = if total_m > 0 {
        (10_000 + (raw_thrust_units * 8_500) / total_m).clamp(10_000, 22_000)
    } else {
        10_000
    };
    let mut cell_bending_load = vec![0i128; n];
    let mut total_bending_load: i128 = 0;
    for i in 0..n {
        let mi = cells[i].wet_mass_units * mass_scale;
        let equip_m = cells[i].cantilever_equip_units * mass_scale;
        let arm_y = ((cells[i].coord.col as i128) - 1).abs(); // 1 on Port/Starboard, 0 on Spine
        let arm_r_milli = ((cells[i].coord.row as i128) * 1_000 - cm_r_milli).abs();
        let axial_inertial = (mi * 160 * accel_factor_bp) / 10_000;
        // Heavy industrial machinery mounted off-spine (arm_y == 1) exerts high transverse bending torque!
        let transverse_cantilever =
            arm_y * ((mi * 65 + equip_m * 310) * (1_000 + arm_r_milli / 5)) / 1_000;
        let b_load = axial_inertial + transverse_cantilever;
        cell_bending_load[i] = b_load;
        total_bending_load += b_load;
    }

    // Map each cell's orthogonal neighbors to detect HoneycombCellDeck shear-box bracing!
    let mut adj_list: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v) in edges_topo {
        let ui = u as usize;
        let vi = v as usize;
        if ui < n && vi < n {
            adj_list[ui].push(vi);
            adj_list[vi].push(ui);
        }
    }

    // 4. Compute per-edge stiffness K_e and yield capacity C_e
    let girder_cap_bp: i128 = if reinforce_steel_girders { 15_500 } else { 10_000 };
    let mat_cap_bp: i128 = keel_material.capacity_mult_bp();

    let mut edge_stiffness = Vec::with_capacity(edges_topo.len());
    let mut edge_capacity = Vec::with_capacity(edges_topo.len());
    let mut incident_stiff_sum = vec![0i128; n];

    for (e_idx, &(u, v)) in edges_topo.iter().enumerate() {
        let ui = u as usize;
        let vi = v as usize;
        let su = cells[ui].stiffness_units;
        let sv = cells[vi].stiffness_units;
        let mut ke = (su + sv) / 2;

        // Spine main keel longitudinal reinforcement
        if cells[ui].coord.col == 1 && cells[vi].coord.col == 1 {
            ke += 48;
        }
        // Direct HoneycombCellDeck bulkhead joint reinforcement
        if cells[ui].shell == Some(HullShellKind::HoneycombCellDeck)
            || cells[vi].shell == Some(HullShellKind::HoneycombCellDeck)
        {
            ke += 95;
        } else {
            // Shear-box bracing from an adjacent HoneycombCellDeck bordering u or v
            let braced_by_honeycomb = adj_list[ui]
                .iter()
                .chain(adj_list[vi].iter())
                .any(|&nb| cells[nb].shell == Some(HullShellKind::HoneycombCellDeck));
            if braced_by_honeycomb {
                ke += 84;
            }
        }
        // OpenMegaBay outer wing shear weakness penalty when unbraced
        let has_outer_open_bay = (cells[ui].shell == Some(HullShellKind::OpenMegaBay)
            && cells[ui].coord.col != 1)
            || (cells[vi].shell == Some(HullShellKind::OpenMegaBay) && cells[vi].coord.col != 1);
        if has_outer_open_bay
            && cells[ui].shell != Some(HullShellKind::HoneycombCellDeck)
            && cells[vi].shell != Some(HullShellKind::HoneycombCellDeck)
        {
            ke = (ke - 8).max(48);
        }

        let base_cap = ke * mass_scale * 1_550;
        let cap = (((base_cap * mat_cap_bp) / 10_000) * girder_cap_bp) / 10_000;

        edge_stiffness.push(ke);
        edge_capacity.push(cap.max(1));
        incident_stiff_sum[ui] += ke;
        incident_stiff_sum[vi] += ke;
        let _ = e_idx;
    }

    // 5. Distribute cell loads strictly proportional to incident edge stiffness (zero double-counting!)
    // plus direct wing-to-spine transverse cantilever shear on horizontal wing edges.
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

        // Horizontal transverse wing-to-spine joint carries primary cantilever shear of the outer cell
        let is_horizontal =
            cells[ui].coord.row == cells[vi].coord.row && !cells[ui].coord.is_deep_core && !cells[vi].coord.is_deep_core;
        if is_horizontal {
            let outer_idx = if cells[ui].coord.col != 1 {
                Some(ui)
            } else if cells[vi].coord.col != 1 {
                Some(vi)
            } else {
                None
            };
            if let Some(oi) = outer_idx {
                // Partition outer cantilever transfer across all stiffness paths of the outer cell
                let outer_equip = cells[oi].cantilever_equip_units * mass_scale;
                let direct_wing_shear =
                    ((outer_equip * 260) * ke) / incident_stiff_sum[oi].max(1);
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
            load: load.clamp(0, i64::MAX as i128) as i64,
            capacity: cap.clamp(1, i64::MAX as i128) as i64,
            util_bp,
            band: EdgeStressBand::from_util_bp(util_bp),
        });
    }

    (
        out_edges,
        max_util_bp,
        worst_edge,
        total_grav_load.clamp(0, i64::MAX as i128) as i64,
        total_bending_load.clamp(0, i64::MAX as i128) as i64,
    )
}

#[derive(Debug, Clone)]
struct SelectedSubsystemSku {
    id: String,
    subtype: String,
    fom_bp: i64,
}

/// Resolve the Corp's best certified non-baseline component SKU for `category` (from unified 6-domain
/// R&D, vendor patent licenses, 100% vendor ownership, public pool diffusion, or Test-Stand prototypes).
/// Falls back to `fallback_gen0_id` at `10_000 bp` (exact `1.00x` Day-0 baseline) when none is certified.
fn select_best_certified_component(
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
        let fom_bp = (specs.innovation_score_bp as i64)
            .max(compute_component_physical_fom_bp(specs, category))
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
    best.map(|(_, sku)| sku).unwrap_or_else(|| SelectedSubsystemSku {
        id: fallback_gen0_id.to_string(),
        subtype: String::new(),
        fom_bp: 10_000,
    })
}

fn resolve_cells_for_layout(
    layout: &MacroBlockLayout,
    coords: &[MacroCellCoordDef],
    validation_errors: &mut Vec<String>,
    corp: Option<&CorpState>,
) -> Vec<CellResolved> {
    let frame_mat_bp = layout.keel_material.frame_mass_mult_bp();
    let girder_frame_bp: i128 = if layout.reinforce_steel_girders {
        12_200 // +22% structural frame dry mass when reinforced with heavy steel girders
    } else {
        10_000
    };
    let proc_mass_bp: i128 = match layout.process_id.as_str() {
        "proc_budget_cast" => 11_000,
        "proc_precision_light" => 8_600,
        "proc_mil_spec" => 10_400,
        "proc_cryo_thermal" => 9_300,
        _ => 10_000,
    };
    let hull_sku = select_best_certified_component(
        corp,
        ComponentCategory::HullShell,
        &["nanoweave", "ceramic", "reactive", "mirror"],
        "comp_gen0_shell_ceramic",
    );
    let hull_delta_bp = (hull_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let (hull_frame_mass_bp, hull_stiff_bp): (i128, i128) = if hull_delta_bp == 0 {
        (10_000, 10_000)
    } else if hull_sku.subtype.contains("nanoweave") {
        // Carbon-lattice ultra-light specific-stiffness route: lighter structural framing + higher shear stiffness
        (
            10_000 - (hull_delta_bp * 55) / 100,
            10_000 + (hull_delta_bp * 90) / 100,
        )
    } else {
        // Gravimetric prestress heavy citadel route: modest mass trim + moderate structural shear stiffness
        (
            10_000 - (hull_delta_bp * 15) / 100,
            10_000 + (hull_delta_bp * 50) / 100,
        )
    };

    let mut resolved: Vec<CellResolved> = coords
        .iter()
        .cloned()
        .map(|c| CellResolved {
            coord: c,
            block_idx: None,
            shell: None,
            fitout: None,
            span_cells: 1,
            dry_mass_units: 10,
            wet_mass_units: 10,
            cantilever_equip_units: 0,
            stiffness_units: 38,
        })
        .collect();

    for (b_idx, blk) in layout.blocks.iter().enumerate() {
        let sr = blk.span_rows.max(1);
        let sc = blk.span_cols.max(1);
        if !is_multi_cell_span_unlocked(corp, layout.chassis, sr, sc) {
            validation_errors.push(format!(
                "格子 #{} 处的 {}×{} 跨格巨型积木尚未通过材料表征解锁",
                blk.anchor_cell, sr, sc
            ));
        }
        let covered = match blk.covered_cells(layout.chassis) {
            Ok(v) => v,
            Err(e) => {
                validation_errors.push(e);
                continue;
            }
        };

        // Placement geometry rules for Layer 1 (`HullShell`) and Layer 2 (`FitOut`)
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
                && !fo.is_chassis_compatible(layout.chassis)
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
                    blk.shell.label_zh()
                ));
            } else if !fo.is_compatible_with(blk.shell) {
                validation_errors.push(format!(
                    "格子 #{} 的内部装修「{}」与毛坯舱「{}」结构跨度/承重不兼容",
                    blk.anchor_cell,
                    fo.label_zh(),
                    blk.shell.label_zh()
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

        let raw_frame = blk.shell.frame_mass_units();
        let adj_frame = (((((raw_frame * frame_mat_bp) / 10_000) * girder_frame_bp) / 10_000
            * proc_mass_bp)
            / 10_000
            * hull_frame_mass_bp)
            / 10_000;
        let (eq_dry, payload_m) = blk
            .fitout
            .map(FitOutKind::equip_and_payload_mass_units)
            .unwrap_or((0, 0));
        let span_area = covered.len() as u8;
        // Multi-cell macro-blocks integrate internal framing (+12% stiffness)
        let stiff_bonus = if span_area > 1 { 18 } else { 0 };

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
            slot.dry_mass_units = (adj_frame + eq_dry).max(12);
            slot.wet_mass_units = (adj_frame + eq_dry + payload_m).max(12);
            slot.cantilever_equip_units = eq_dry;
            slot.stiffness_units =
                ((blk.shell.shear_stiffness_units() + stiff_bonus) * hull_stiff_bp) / 10_000;
        }
    }

    resolved
}

/// Authoritative Pure-Integer 4-Constraint Evaluator (`evaluate_macro_block_layout`).
pub fn evaluate_macro_block_layout(
    corp: Option<&CorpState>,
    layout: &MacroBlockLayout,
) -> MacroBlockEvaluation {
    let chassis = layout.chassis;
    let coords = chassis_cell_catalog(chassis);
    let edges_topo = chassis_structural_edges(chassis);
    let mass_scale = chassis.mass_scale();

    let mut validation_errors = Vec::new();
    if let Some(c) = corp {
        if !is_process_unlocked(&c.science, &c.unlocked_tags, &layout.process_id) {
            validation_errors.push(format!(
                "制造工艺 `{}` 尚未通过材料科学表征解锁",
                layout.process_id
            ));
        }
    }

    let cells = resolve_cells_for_layout(layout, &coords, &mut validation_errors, corp);
    let empty_corridor_cells: Vec<u8> = cells
        .iter()
        .filter(|c| c.block_idx.is_none())
        .map(|c| c.coord.cell_id)
        .collect();

    // Count cell functional totals & multi-cell bonuses
    let mut engine_cells: i128 = 0;
    let mut reactor_cells: i128 = 0;
    let mut bridge_cells: i128 = 0;
    let mut radiator_cells: i128 = 0;
    let mut heavy_gun_cells: i128 = 0;
    let mut spinal_supergun_cells: i128 = 0;
    let mut pd_cells: i128 = 0;
    let mut cargo_cells: i128 = 0;
    let mut factory_cells: i128 = 0;
    let mut comp_workshop_cells: i128 = 0;
    let mut promenade_cells: i128 = 0;
    let mut hangar_cells: i128 = 0;
    let mut refinery_cells: i128 = 0;
    let mut habitat_cells: i128 = 0;
    let mut marine_cells: i128 = 0;
    let mut firecontrol_cells: i128 = 0;
    let mut hospital_cells: i128 = 0;
    let mut honeycomb_shell_cells: i128 = 0;
    let mut open_bay_shell_cells: i128 = 0;
    let mut citadel_shell_cells: i128 = 0;

    let mut port_engine_thrust_units: i128 = 0;
    let mut spine_engine_thrust_units: i128 = 0;
    let mut stbd_engine_thrust_units: i128 = 0;

    let mut civilian_cap_persons: i64 = 0;
    let mut marine_cap_persons: i64 = 0;
    let mut raw_watch_crew_persons: i128 = 0;

    for cell in &cells {
        match cell.shell {
            Some(HullShellKind::HoneycombCellDeck) => honeycomb_shell_cells += 1,
            Some(HullShellKind::OpenMegaBay) => open_bay_shell_cells += 1,
            Some(HullShellKind::ArmoredCitadelVault) => citadel_shell_cells += 1,
            _ => {}
        }
        let span_mult_bp: i128 = match cell.span_cells {
            4 => 12_500, // 2x2 eco-dome / mega-block +25% efficiency
            2 => 11_500, // 1x2 or 2x1 +15% efficiency
            _ => 10_000,
        };
        if let Some(fo) = cell.fitout {
            // Pure cell-driven watch-crew demand: heavy operational bays require 1.0x cell watch crew;
            // passive/automated/commercial/cargo/residential bays require 0.5x ship-ops watch crew;
            // empty corridors require 0 watch crew!
            let watch_weight_bp: i128 = match fo {
                FitOutKind::MagneticTorchEngine
                | FitOutKind::FusionReactorCore
                | FitOutKind::ArmoredCommandBridge
                | FitOutKind::HeavyTurretOrSpinalMount
                | FitOutKind::PointDefenseArray
                | FitOutKind::AssaultShuttleHangar
                | FitOutKind::ShipboardArmsFactory
                | FitOutKind::ShipboardComponentWorkshop
                | FitOutKind::HeavyOreSolarRefinery
                | FitOutKind::FieldHospitalBioLab => 10_000,
                FitOutKind::FireControlSupercomputer
                | FitOutKind::ThermalRadiatorWing
                | FitOutKind::BulkCargoRacks
                | FitOutKind::StarCommercialPromenade
                | FitOutKind::CivilianHabitatCity
                | FitOutKind::HeavyMarineBarracks => 5_000,
            };
            raw_watch_crew_persons +=
                ((chassis.watch_crew_per_cell() as i128) * watch_weight_bp) / 10_000;

            match fo {
                FitOutKind::MagneticTorchEngine => {
                    engine_cells += 1;
                    let unit_t = (1_000 * span_mult_bp) / 10_000;
                    match cell.coord.col {
                        0 => port_engine_thrust_units += unit_t,
                        1 => spine_engine_thrust_units += unit_t,
                        _ => stbd_engine_thrust_units += unit_t,
                    }
                }
                FitOutKind::FusionReactorCore => reactor_cells += 1,
                FitOutKind::ArmoredCommandBridge => bridge_cells += 1,
                FitOutKind::ThermalRadiatorWing => radiator_cells += 1,
                FitOutKind::HeavyTurretOrSpinalMount => {
                    heavy_gun_cells += 1;
                    if cell.span_cells >= 2 && cell.coord.is_spine {
                        spinal_supergun_cells += 1;
                    }
                }
                FitOutKind::PointDefenseArray => pd_cells += 1,
                FitOutKind::BulkCargoRacks => cargo_cells += 1,
                FitOutKind::ShipboardArmsFactory => factory_cells += 1,
                FitOutKind::ShipboardComponentWorkshop => comp_workshop_cells += 1,
                FitOutKind::StarCommercialPromenade => promenade_cells += 1,
                FitOutKind::AssaultShuttleHangar => hangar_cells += 1,
                FitOutKind::HeavyOreSolarRefinery => refinery_cells += 1,
                FitOutKind::CivilianHabitatCity => {
                    habitat_cells += 1;
                    let p_raw =
                        ((chassis.habitat_persons_per_cell() as i128) * span_mult_bp) / 10_000;
                    let p_k = ((p_raw + 500) / 1_000).max(1) * 1_000;
                    civilian_cap_persons += p_k as i64;
                }
                FitOutKind::HeavyMarineBarracks => {
                    marine_cells += 1;
                    let m_raw =
                        ((chassis.marine_persons_per_cell() as i128) * span_mult_bp) / 10_000;
                    let m_k = ((m_raw + 500) / 1_000).max(1) * 1_000;
                    marine_cap_persons += m_k as i64;
                }
                FitOutKind::FireControlSupercomputer => firecontrol_cells += 1,
                FitOutKind::FieldHospitalBioLab => hospital_cells += 1,
            }
        }
    }

    if engine_cells == 0 {
        validation_errors.push("缺少推进动力：须在舰尾「尾部承推喷管井」安装至少 1 组磁喷管聚变火炬引擎".into());
    }
    if reactor_cells == 0 {
        validation_errors.push("缺少主反应堆：须在「重装甲核心井」安装至少 1 座高功率聚变反应堆核心".into());
    }
    if bridge_cells == 0 {
        validation_errors.push("缺少指挥舰桥：须安装至少 1 座「重装甲中央指挥舰桥」".into());
    }

    // ==================== Constraint 3: Thermal & Power Adjacency + Duty Cycle ====================
    let mut adjacency_links = Vec::new();
    let mut cookoff_set = BTreeSet::new();
    let mut weapon_direct_feed_bonus_bp: i128 = 0;
    let mut engine_direct_feed_bonus_bp: i128 = 0;
    let mut habitat_heat_discomfort_bp: i128 = 0;
    let mut habitat_heating_bonus_bp: i128 = 0;
    let mut industrial_feed_bonus_bp: i128 = 0;

    // Build cell neighbor lookup
    let mut neighbors_of: Vec<Vec<u8>> = vec![Vec::new(); cells.len()];
    for &(u, v) in &edges_topo {
        neighbors_of[u as usize].push(v);
        neighbors_of[v as usize].push(u);
    }

    let mut direct_hot_habitats = BTreeSet::new();
    for &(u, v) in &edges_topo {
        let cu = &cells[u as usize];
        let cv = &cells[v as usize];
        // Skip internal self-edges within the exact same multi-cell block
        if cu.block_idx.is_some() && cu.block_idx == cv.block_idx {
            continue;
        }
        let pair_check = [(u, cu.fitout, v, cv.fitout), (v, cv.fitout, u, cu.fitout)];
        for (src_id, src_fo, dst_id, dst_fo) in pair_check {
            if src_fo == Some(FitOutKind::FusionReactorCore) {
                cookoff_set.insert(dst_id);
                match dst_fo {
                    Some(FitOutKind::HeavyTurretOrSpinalMount)
                    | Some(FitOutKind::PointDefenseArray) => {
                        weapon_direct_feed_bonus_bp = (weapon_direct_feed_bonus_bp + 1_200).min(3_600);
                        adjacency_links.push(ThermalPowerLink {
                            from_cell: src_id,
                            to_cell: dst_id,
                            kind: AdjacencyLinkKind::GoldenDirectFeed,
                            effect_bp: 1_200,
                            cookoff_warning: true,
                            note_zh: format!(
                                "反应堆 #{src_id} → 武备 #{dst_id} 金色直连快充 (+12% 充能火力；注意核心击穿殉爆波及圈)"
                            ),
                        });
                    }
                    Some(FitOutKind::MagneticTorchEngine) => {
                        engine_direct_feed_bonus_bp = (engine_direct_feed_bonus_bp + 900).min(2_700);
                        adjacency_links.push(ThermalPowerLink {
                            from_cell: src_id,
                            to_cell: dst_id,
                            kind: AdjacencyLinkKind::GoldenDirectFeed,
                            effect_bp: 900,
                            cookoff_warning: true,
                            note_zh: format!(
                                "反应堆 #{src_id} → 火炬引擎 #{dst_id} 等离子直连导流 (+9% 推力转换率；注意殉爆波及圈)"
                            ),
                        });
                    }
                    Some(FitOutKind::CivilianHabitatCity) => {
                        direct_hot_habitats.insert(dst_id);
                        habitat_heat_discomfort_bp += 1_500;
                        adjacency_links.push(ThermalPowerLink {
                            from_cell: src_id,
                            to_cell: dst_id,
                            kind: AdjacencyLinkKind::HabitatHeatDiscomfort,
                            effect_bp: -1_500,
                            cookoff_warning: true,
                            note_zh: format!(
                                "反应堆 #{src_id} 紧贴居住舱 #{dst_id}：舱壁高温辐射降低宜居与客运估值 (-15%，建议中间隔一格医院/工坊/货舱转余热供暖)"
                            ),
                        });
                    }
                    _ => {}
                }
            }
        }
        // Industrial conveyor loop (undirected once per edge)
        let is_ind_pair = matches!(
            (cu.fitout, cv.fitout),
            (
                Some(FitOutKind::ShipboardArmsFactory | FitOutKind::ShipboardComponentWorkshop),
                Some(
                    FitOutKind::BulkCargoRacks
                        | FitOutKind::HeavyOreSolarRefinery
                        | FitOutKind::ShipboardArmsFactory
                )
            ) | (
                Some(
                    FitOutKind::BulkCargoRacks
                        | FitOutKind::HeavyOreSolarRefinery
                        | FitOutKind::ShipboardArmsFactory
                ),
                Some(FitOutKind::ShipboardArmsFactory | FitOutKind::ShipboardComponentWorkshop)
            )
        ) && cu.fitout != cv.fitout;
        if is_ind_pair {
            industrial_feed_bonus_bp = (industrial_feed_bonus_bp + 1_500).min(4_500);
            adjacency_links.push(ThermalPowerLink {
                from_cell: u,
                to_cell: v,
                kind: AdjacencyLinkKind::IndustrialFeedLoop,
                effect_bp: 1_500,
                cookoff_warning: false,
                note_zh: format!(
                    "工业舱 #{u} ↔ #{v} 合金超导直供流水线 (+15% 随舰精密部件与损管备件自造率)"
                ),
            });
        }
    }

    // Check buffered waste-heat district heating: Reactor -> Buffer (Hospital/Factory/Cargo/Radiator) -> Habitat (not directly touching any reactor!)
    for hab_cell in &cells {
        if hab_cell.fitout != Some(FitOutKind::CivilianHabitatCity)
            || direct_hot_habitats.contains(&hab_cell.coord.cell_id)
        {
            continue;
        }
        let hid = hab_cell.coord.cell_id;
        let mut buffered_from = None;
        for &buf_id in &neighbors_of[hid as usize] {
            let is_buffer = matches!(
                cells[buf_id as usize].fitout,
                Some(
                    FitOutKind::FieldHospitalBioLab
                        | FitOutKind::ShipboardArmsFactory
                        | FitOutKind::ShipboardComponentWorkshop
                        | FitOutKind::BulkCargoRacks
                        | FitOutKind::ThermalRadiatorWing
                        | FitOutKind::StarCommercialPromenade
                )
            );
            if is_buffer
                && neighbors_of[buf_id as usize]
                    .iter()
                    .any(|& r_id| cells[r_id as usize].fitout == Some(FitOutKind::FusionReactorCore))
            {
                buffered_from = Some(buf_id);
                break;
            }
        }
        if let Some(buf_id) = buffered_from {
            habitat_heating_bonus_bp = (habitat_heating_bonus_bp + 800).min(2_400);
            adjacency_links.push(ThermalPowerLink {
                from_cell: buf_id,
                to_cell: hid,
                kind: AdjacencyLinkKind::WasteHeatDistrictHeating,
                effect_bp: 800,
                cookoff_warning: false,
                note_zh: format!(
                    "缓冲舱 #{buf_id} 将反应堆余热导入居住社区 #{hid} (+8% 维生舒适度与补给节能)"
                ),
            });
        }
    }

    // Resolve researched / licensed / bench-certified subsystem SKUs (`10_000 bp` exact Gen.1 baseline when unresearched)
    let thruster_sku = select_best_certified_component(
        corp,
        ComponentCategory::Thruster,
        &["fusion", "plasma", "ion", "chemical"],
        "comp_gen0_thruster",
    );
    let reactor_sku = select_best_certified_component(
        corp,
        ComponentCategory::Reactor,
        &["fusion", "fission", "antimatter"],
        "comp_gen0_fusion_reactor",
    );
    let hull_sku = if honeycomb_shell_cells >= open_bay_shell_cells {
        select_best_certified_component(
            corp,
            ComponentCategory::HullShell,
            &["ceramic", "reactive", "mirror", "nanoweave"],
            "comp_gen0_shell_ceramic",
        )
    } else {
        select_best_certified_component(
            corp,
            ComponentCategory::HullShell,
            &["nanoweave", "ceramic"],
            "comp_gen0_shell_nanoweave",
        )
    };
    let radiator_sku = select_best_certified_component(
        corp,
        ComponentCategory::Radiator,
        &["microchannel", "droplet", "fin", "heatsink"],
        "comp_gen0_radiator",
    );
    let control_sku = select_best_certified_component(
        corp,
        ComponentCategory::Control,
        &["neural", "quantum", "ew", "manual"],
        "comp_gen0_avionics",
    );
    let heavy_weapon_sku = select_best_certified_component(
        corp,
        ComponentCategory::Weapon,
        &["railgun", "missile", "laser"],
        "comp_gen0_railgun",
    );
    let pd_weapon_sku = select_best_certified_component(
        corp,
        ComponentCategory::Weapon,
        &["point_defense", "pd", "laser"],
        "comp_gen0_pd",
    );
    let hab_cabin_sku = select_best_certified_component(
        corp,
        ComponentCategory::Cabin,
        &["crew_habitat", "colony", "damage_control"],
        "comp_gen0_crew_hab",
    );
    let cargo_cabin_sku = select_best_certified_component(
        corp,
        ComponentCategory::Cabin,
        &["cargo", "crew_habitat"],
        "comp_gen0_cargo",
    );

    let thruster_delta_bp = (thruster_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let reactor_delta_bp = (reactor_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let hull_delta_bp = (hull_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let radiator_delta_bp = (radiator_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let control_delta_bp = (control_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let heavy_w_delta_bp = (heavy_weapon_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let pd_w_delta_bp = (pd_weapon_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;
    let cabin_delta_bp = (hab_cabin_sku.fom_bp - 10_000).clamp(0, 3_500) as i128;

    // ==================== Cross-Scale Physics Breakthrough Multipliers ====================
    // Bigger ships break small-hull physical constraints (Lawson fusion confinement, Stefan-Boltzmann
    // high-temp radiator scaling, long magnetic nozzle exhaust velocity, km-scale railgun acceleration,
    // multi-meter composite citadel armor, Square-Cube internal volume, and closed-loop supply efficiency):
    let reactor_scale_density_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 13_500,
        BlockChassisTier::Capital => 17_800,
        BlockChassisTier::Titan => 24_000,
    };
    let reactor_waste_heat_scale_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 8_800,
        BlockChassisTier::Capital => 7_600,
        BlockChassisTier::Titan => 6_400,
    };
    let radiator_scale_eff_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 11_800,
        BlockChassisTier::Capital => 14_200,
        BlockChassisTier::Titan => 17_500,
    };
    let power_unit_milli =
        (((115_000 * mass_scale * reactor_scale_density_bp) / 10_000) * (10_000 + reactor_delta_bp))
            / 10_000;
    let power_gen_milli = (reactor_cells * power_unit_milli
        + refinery_cells * (22_000 * mass_scale))
        .clamp(0, i64::MAX as i128) as i64;

    let workshop_power_draw_milli = (comp_workshop_cells * 34_000 * mass_scale)
        .clamp(0, i64::MAX as i128) as i64;
    let workshop_heat_gen_milli = (comp_workshop_cells * 28_000 * mass_scale)
        .clamp(0, i64::MAX as i128) as i64;
    let workshop_industrial_mass_milli = (comp_workshop_cells * (142 + 32) * mass_scale * 8_000)
        .clamp(0, i64::MAX as i128) as i64;
    let daily_component_fab_rating_milli = if FitOutKind::ShipboardComponentWorkshop
        .is_chassis_compatible(chassis)
    {
        let base_fab = comp_workshop_cells
            * (FitOutKind::ShipboardComponentWorkshop.daily_component_fab_base_milli(chassis)
                as i128);
        ((base_fab * (10_000 + industrial_feed_bonus_bp)) / 10_000).clamp(0, i64::MAX as i128)
            as i64
    } else {
        0
    };

    let base_power_draw_milli = ((8_000
        + engine_cells * 20_000
        + bridge_cells * 8_000
        + firecontrol_cells * 22_000
        + habitat_cells * 6_000
        + promenade_cells * 8_000
        + factory_cells * 24_000
        + comp_workshop_cells * 34_000
        + refinery_cells * 18_000
        + hangar_cells * 10_000
        + hospital_cells * 7_000
        + marine_cells * 5_000
        + radiator_cells * 3_000)
        * mass_scale)
        .clamp(1_000, i64::MAX as i128) as i64;

    let weapon_power_draw_milli =
        ((heavy_gun_cells * 42_000 + spinal_supergun_cells * 14_000 + pd_cells * 16_000)
            * mass_scale)
            .clamp(0, i64::MAX as i128) as i64;

    let passive_hull_cooling = (32_000 + (cells.len() as i128) * 5_000) * mass_scale;
    let radiator_unit_cooling =
        (((122_000 * mass_scale * radiator_scale_eff_bp) / 10_000)
            * (10_000 + (radiator_delta_bp * 115) / 100))
            / 10_000;
    let heat_diss_milli =
        (passive_hull_cooling + radiator_cells * radiator_unit_cooling).clamp(1_000, i64::MAX as i128)
            as i64;

    let reactor_heat_unit =
        (((28_000 * reactor_waste_heat_scale_bp) / 10_000)
            * (10_000 - (reactor_delta_bp * 35) / 100))
            / 10_000;
    let base_heat_gen_milli = ((6_000
        + reactor_cells * reactor_heat_unit
        + engine_cells * 24_000
        + firecontrol_cells * 26_000
        + factory_cells * 20_000
        + comp_workshop_cells * 28_000
        + refinery_cells * 22_000
        + habitat_cells * 5_000)
        * mass_scale)
        .clamp(1_000, i64::MAX as i128) as i64;

    let weapon_heat_gen_milli =
        ((heavy_gun_cells * 34_000 + spinal_supergun_cells * 10_000 + pd_cells * 13_000)
            * mass_scale)
            .clamp(0, i64::MAX as i128) as i64;

    let power_duty_bp: u32 = if weapon_power_draw_milli == 0 {
        if power_gen_milli >= base_power_draw_milli {
            10_000
        } else {
            ((power_gen_milli.max(0) as i128 * 10_000) / (base_power_draw_milli.max(1) as i128))
                .clamp(400, 10_000) as u32
        }
    } else if power_gen_milli <= base_power_draw_milli {
        // Severe brownout: reactor cannot even cover base systems, weapons barely trickle-charge!
        let base_cov =
            (power_gen_milli.max(0) as i128 * 1_200) / (base_power_draw_milli.max(1) as i128);
        base_cov.clamp(250, 1_200) as u32
    } else {
        let avail = (power_gen_milli - base_power_draw_milli) as i128;
        ((avail * 10_000) / (weapon_power_draw_milli as i128)).clamp(400, 10_000) as u32
    };

    let thermal_duty_bp: u32 = if weapon_heat_gen_milli == 0 {
        10_000
    } else if heat_diss_milli <= base_heat_gen_milli {
        let base_cov =
            (heat_diss_milli.max(0) as i128 * 1_800) / (base_heat_gen_milli.max(1) as i128);
        base_cov.clamp(350, 1_800) as u32
    } else {
        let avail = (heat_diss_milli - base_heat_gen_milli) as i128;
        ((avail * 10_000) / (weapon_heat_gen_milli as i128)).clamp(500, 10_000) as u32
    };

    let duty_cycle_bp = power_duty_bp.min(thermal_duty_bp);

    // ==================== Constraint 2: Vacuum "Larger = Faster" Kinematics ====================
    let total_dry_units: i128 = cells.iter().map(|c| c.dry_mass_units).sum();
    let total_payload_and_prop_units: i128 = cells
        .iter()
        .map(|c| (c.wet_mass_units - c.dry_mass_units).max(0))
        .sum();

    // Base propellant bunker reserve scales with hull & reactor/engine bays
    let propellant_units =
        (cells.len() as i128) * 16 + engine_cells * 58 + reactor_cells * 44;
    let cargo_payload_units = (total_payload_and_prop_units - engine_cells * 58 - reactor_cells * 42).max(0);

    // Convert abstract units -> milli-tons (`1 unit * mass_scale * 8_000` milli)
    let dry_mass_milli = (total_dry_units * mass_scale * 8_000).clamp(25_000, i64::MAX as i128) as i64;
    let propellant_milli = (propellant_units * mass_scale * 8_000).clamp(15_000, i64::MAX as i128) as i64;
    let cargo_mass_milli = (cargo_payload_units * mass_scale * 8_000).clamp(0, i64::MAX as i128) as i64;
    let wet_mass_milli = dry_mass_milli.saturating_add(propellant_milli);
    let full_loaded_wet_milli = wet_mass_milli.saturating_add(cargo_mass_milli);

    // Off-axis thrust auto-trim penalty when Port vs Starboard engine thrust is asymmetric!
    let raw_engine_units =
        port_engine_thrust_units + spine_engine_thrust_units + stbd_engine_thrust_units;
    let asym_units = (port_engine_thrust_units - stbd_engine_thrust_units).abs();
    let trim_loss_bp: u32 = if raw_engine_units <= 0 {
        0
    } else {
        ((asym_units * 3_400) / raw_engine_units).clamp(0, 4_200) as u32
    };
    let trim_note_zh = if trim_loss_bp >= 400 {
        Some(format!(
            "偏心推力自动降推纠偏：左舷 ({port_engine_thrust_units}) 与右舷 ({stbd_engine_thrust_units}) 喷管推力不对称，矢量配平损失 -{}.{}% 直线推力",
            trim_loss_bp / 100,
            (trim_loss_bp % 100) / 10
        ))
    } else {
        None
    };

    // Power-limited engine feed: engines cannot output full magnetic torch thrust without reactor power!
    let engine_power_need = (engine_cells * 36_000 * mass_scale).max(1);
    let engine_power_cov_bp =
        ((power_gen_milli.max(0) as i128 * 10_000) / engine_power_need).clamp(1_500, 11_500);

    // Route-specific propulsion divergence (`helicon_mirror_drive`/`ion` high-Isp vs `z_pinch_torch` high-thrust)
    let (ve_rd_bp, thrust_rd_bp): (i128, i128) = if thruster_delta_bp == 0 {
        (10_000, 10_000)
    } else if thruster_sku.subtype == "ion_cruiser" || thruster_sku.subtype.starts_with("ion") {
        (
            10_000 + thruster_delta_bp,
            10_000 + (thruster_delta_bp * 40) / 100,
        )
    } else {
        (
            10_000 + (thruster_delta_bp * 45) / 100,
            10_000 + thruster_delta_bp,
        )
    };

    // Exhaust velocity v_e grows dramatically with magnetic nozzle length on larger hulls ("Larger = Faster"!)
    let base_ve_milli: i128 = match chassis {
        BlockChassisTier::Small => 16_500,
        BlockChassisTier::Medium => 24_000,
        BlockChassisTier::Capital => 33_500,
        BlockChassisTier::Titan => 45_000,
    };
    let exhaust_vel_milli = ((((base_ve_milli * (10_000 + engine_direct_feed_bonus_bp / 3))
        / 10_000)
        * ve_rd_bp)
        / 10_000) as i64;

    // Torch thrust per engine cell scales faster than hull mass on Capital/Titan when backed by fusion vaults
    let nozzle_scale_bonus_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 13_800,
        BlockChassisTier::Capital => 18_500,
        BlockChassisTier::Titan => 25_000,
    };
    let raw_thrust_milli: i128 = if engine_cells == 0 {
        0
    } else {
        let base_t = raw_engine_units * mass_scale * 3_150;
        let pwr_scaled = (base_t * engine_power_cov_bp) / 10_000;
        let size_scaled = (pwr_scaled * nozzle_scale_bonus_bp) / 10_000;
        let feed_scaled = (size_scaled * (10_000 + engine_direct_feed_bonus_bp)) / 10_000;
        (feed_scaled * thrust_rd_bp) / 10_000
    };
    let eff_thrust_milli = (raw_thrust_milli * (10_000 - trim_loss_bp as i128)) / 10_000;

    let accel_milli = if engine_cells == 0 {
        0
    } else {
        ((eff_thrust_milli * 1_000) / (wet_mass_milli.max(1) as i128)).clamp(500, 18_000) as i64
    };
    let loaded_accel_milli = if engine_cells == 0 {
        0
    } else {
        ((eff_thrust_milli * 1_000) / (full_loaded_wet_milli.max(1) as i128)).clamp(400, 18_000)
            as i64
    };

    let ln_ratio_milli = if engine_cells == 0 {
        0
    } else {
        ln_milli_ratio(wet_mass_milli as u64, dry_mass_milli.max(1) as u64)
    };
    let delta_v_milli =
        (round_div_i128(exhaust_vel_milli as i128 * ln_ratio_milli as i128, 1_000) as i64).max(0);

    // Interstellar straight-line cruise speed combines sustained acceleration + specific impulse Δv reach
    let cruise_speed_milli = accel_milli + (delta_v_milli * 2) / 5;
    let single_hop_days = if accel_milli <= 0 {
        30
    } else {
        hop_travel_days(accel_milli)
    };
    let max_full_load_hops = (delta_v_milli.max(0) / HOP_DELTA_V_COST_MILLI) as u32;

    // Angular agility alpha ~ tau / (m * R^2): small escorts turn & evade far faster than Capital/Titan!
    let radius_gyration_sq: i128 = match chassis {
        BlockChassisTier::Small => 1,
        BlockChassisTier::Medium => 3,
        BlockChassisTier::Capital => 9,
        BlockChassisTier::Titan => 32,
    };
    let angular_agility_bp = if engine_cells == 0 {
        0
    } else {
        (((accel_milli as i128) * 1_550) / (radius_gyration_sq * 1_000)).clamp(180, 9_800) as u32
    };

    // ==================== Constraint 1: StructuralGraph & 3-Option Fix Advisor ====================
    let raw_thrust_graph_units = (raw_engine_units * mass_scale) / 1_000;
    let (edges_eval, max_edge_util_bp, worst_edge, grav_load, bend_load) =
        compute_structural_graph_raw(
            chassis,
            &cells,
            &edges_topo,
            layout.reinforce_steel_girders,
            layout.keel_material,
            raw_thrust_graph_units,
        );
    let workshop_constraint_violated = layout.blocks.iter().any(|b| {
        b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
            && (!FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible(chassis)
                || b.shell != HullShellKind::OpenMegaBay)
    });
    let shear_safe = max_edge_util_bp <= 10_000;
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
        fix_suggestions.push(build_workshop_constraint_fix_suggestion(
            layout,
            &coords,
            &edges_topo,
            raw_thrust_graph_units,
            corp,
        ));
    }
    if max_edge_util_bp > 10_000 {
        fix_suggestions.extend(build_three_structural_fix_suggestions(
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

    // ==================== Constraint 4: 3-Scenario Micro-Sims & Dynamic Valuation ====================
    let (ctrl_auto_bonus_bp, ctrl_ew_bonus_bp, ctrl_cmd_bonus_bp, ctrl_fire_acc_bp): (
        u32,
        u32,
        u32,
        i128,
    ) = if control_delta_bp == 0 {
        (0, 0, 0, 10_000)
    } else if control_sku.subtype.contains("ew") || control_sku.subtype.contains("manual") {
        (
            ((control_delta_bp * 20) / 100) as u32,
            ((control_delta_bp * 45) / 100) as u32,
            (control_delta_bp / 4) as u32,
            10_000 + (control_delta_bp * 20) / 100,
        )
    } else {
        (
            ((control_delta_bp * 55) / 100) as u32,
            (control_delta_bp / 4) as u32,
            (control_delta_bp / 8) as u32,
            10_000 + (control_delta_bp * 30) / 100,
        )
    };
    let effective_auto_cut_bp = if ctrl_auto_bonus_bp == 0 {
        (firecontrol_cells * 1_100).min(3_800) as u32
    } else {
        ((firecontrol_cells * 1_100) as u32 + ctrl_auto_bonus_bp).min(5_600)
    };
    let total_watch_crew = {
        let reduced = (raw_watch_crew_persons * (10_000 - effective_auto_cut_bp as i128)) / 10_000;
        // Quantize ship watch crew cleanly in `1k` (`1,000`) military units (min `1k` per manned hull).
        (((reduced + 500) / 1_000).max(1) * 1_000) as u32
    };
    let population_capacity_persons =
        civilian_cap_persons + marine_cap_persons + (total_watch_crew as i64);

    // Aggregate raw combat, defense, cargo & industrial capabilities
    let is_thermal_beam_route = heavy_w_delta_bp > 0
        && (heavy_weapon_sku.subtype.contains("laser")
            || heavy_weapon_sku.subtype.contains("point_defense"));
    let weapon_rd_fp_bp: i128 = if heavy_w_delta_bp == 0 {
        10_000
    } else if is_thermal_beam_route {
        10_000 + (heavy_w_delta_bp * 75) / 100
    } else {
        10_000 + (heavy_w_delta_bp * 85) / 100
    };
    // Cross-scale qualitative weapon, armor, cargo & closed-loop supply breakthroughs:
    let weapon_scale_fp_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 12_800,
        BlockChassisTier::Capital => 16_500,
        BlockChassisTier::Titan => 22_000,
    };
    let weapon_scale_pen_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 13_500,
        BlockChassisTier::Capital => 18_500,
        BlockChassisTier::Titan => 26_000,
    };
    let armor_scale_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 13_000,
        BlockChassisTier::Capital => 17_500,
        BlockChassisTier::Titan => 24_000,
    };
    let hp_scale_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 12_500,
        BlockChassisTier::Capital => 16_000,
        BlockChassisTier::Titan => 22_000,
    };
    let resist_scale_bonus_bp: u32 = match chassis {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 450,
        BlockChassisTier::Capital => 1_100,
        BlockChassisTier::Titan => 1_800,
    };
    let cargo_cube_scale_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 13_500,
        BlockChassisTier::Capital => 18_500,
        BlockChassisTier::Titan => 26_000,
    };
    let supply_economy_scale_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 8_400,
        BlockChassisTier::Capital => 6_800,
        BlockChassisTier::Titan => 5_200,
    };

    let gun_fire_unit = (54_000 * mass_scale * weapon_scale_fp_bp) / 10_000;
    let pd_fire_unit = (20_000 * mass_scale * weapon_scale_fp_bp) / 10_000;
    let raw_peak_base = (heavy_gun_cells * gun_fire_unit
        + spinal_supergun_cells * ((32_000 * mass_scale * weapon_scale_fp_bp) / 10_000)
        + pd_cells * pd_fire_unit
        + hangar_cells * ((26_000 * mass_scale * weapon_scale_fp_bp) / 10_000))
        * (10_000 + weapon_direct_feed_bonus_bp)
        / 10_000;
    let raw_peak_firepower =
        (((raw_peak_base * weapon_rd_fp_bp) / 10_000) * ctrl_fire_acc_bp) / 10_000;
    let sustained_firepower = (raw_peak_firepower * (duty_cycle_bp as i128)) / 10_000;

    let (armor_rd_bp, hp_rd_bp, hull_kin_res_bonus_bp): (i128, i128, u32) = if hull_delta_bp == 0 {
        (10_000, 10_000, 0)
    } else if hull_sku.subtype.contains("nanoweave") {
        (
            10_000 + (hull_delta_bp * 35) / 100,
            10_000 + (hull_delta_bp * 40) / 100,
            (hull_delta_bp / 8) as u32,
        )
    } else {
        (
            10_000 + hull_delta_bp,
            10_000 + (hull_delta_bp * 85) / 100,
            (hull_delta_bp / 4) as u32,
        )
    };
    let armor_milli = (((((22_000
        + citadel_shell_cells * 26_000
        + honeycomb_shell_cells * 14_000
        + (cells.len() as i128 - empty_corridor_cells.len() as i128) * 6_500)
        * mass_scale)
        * armor_scale_bp)
        / 10_000)
        * armor_rd_bp
        / 10_000)
        .clamp(10_000, i64::MAX as i128) as i64;
    let max_hp_milli = (((((140_000
        + honeycomb_shell_cells * 95_000
        + citadel_shell_cells * 115_000
        + open_bay_shell_cells * 42_000
        + (cells.len() as i128 - empty_corridor_cells.len() as i128) * 32_000)
        * mass_scale)
        * hp_scale_bp)
        / 10_000)
        * hp_rd_bp
        / 10_000)
        .clamp(60_000, i64::MAX as i128) as i64;

    let cargo_cap_milli = ((((cargo_cells * 165_000
        + promenade_cells * 35_000
        + refinery_cells * 55_000
        + factory_cells * 30_000
        + comp_workshop_cells * 25_000)
        * mass_scale)
        * cargo_cube_scale_bp)
        / 10_000)
        .clamp(0, i64::MAX as i128) as i64;

    let commercial_income_per_port_milli =
        (((promenade_cells * 85_000 * mass_scale) * cargo_cube_scale_bp) / 10_000)
            .clamp(0, i64::MAX as i128) as i64;
    let underway_ammo_repair_bp =
        ((factory_cells * 2_400 + comp_workshop_cells * 1_200 + refinery_cells * 900)
            * (10_000 + industrial_feed_bonus_bp)
            / 10_000)
            .clamp(0, 12_000) as u32;

    // Build Material BOM & Estimated Build Cost in Milli Credits
    let (material_bom, labor_hours, estimated_cost) =
        compute_layout_bom_and_cost(layout, &cells, mass_scale);

    // Run 3 deterministic grid-topology micro-simulations!
    let frontline_battle_sim = run_frontline_battle_micro_sim(
        chassis,
        &cells,
        duty_cycle_bp,
        sustained_firepower,
        raw_peak_firepower,
        pd_cells,
        firecontrol_cells,
        bridge_cells,
        &cookoff_set,
        launch_safe,
    );
    let pirate_boarding_sim = run_pirate_boarding_micro_sim(
        chassis,
        &cells,
        &neighbors_of,
        pd_cells,
        hangar_cells,
        marine_cells,
        hospital_cells,
        sustained_firepower,
    );
    let leviathan_escape_sim = run_leviathan_escape_micro_sim(
        chassis,
        loaded_accel_milli,
        max_full_load_hops,
        trim_loss_bp,
        max_edge_util_bp,
        heat_diss_milli,
        base_heat_gen_milli,
        hospital_cells,
        pd_cells,
    );

    // Auto-classify StarCompany dynamic ship class title & role archetype from actual block makeup!
    let (dynamic_class_name, role_archetype, mapped_hull_class) = classify_dynamic_ship_title(
        layout,
        population_capacity_persons,
        cargo_cells,
        promenade_cells,
        habitat_cells,
        hangar_cells,
        marine_cells,
        factory_cells + comp_workshop_cells,
        refinery_cells,
        heavy_gun_cells,
        pd_cells,
        &frontline_battle_sim,
    );

    // Compute 3 explainable customer valuation quotes from micro-sim performance (anti-gun-spam!)
    let customer_quotes = compute_customer_valuation_quotes(
        chassis,
        &dynamic_class_name,
        estimated_cost,
        duty_cycle_bp,
        heavy_gun_cells + pd_cells,
        cargo_cap_milli,
        population_capacity_persons,
        commercial_income_per_port_milli,
        underway_ammo_repair_bp,
        habitat_heat_discomfort_bp,
        habitat_heating_bonus_bp,
        launch_safe,
        &frontline_battle_sim,
        &pirate_boarding_sim,
        &leviathan_escape_sim,
    );

    // Synthesize authoritative `FrozenShipSpecs` so every downstream shipyard, fleet, combat,
    // catalog, and Admiralty pitch system works seamlessly with LEGO blueprints!
    let pen_rd_bp: i128 = if heavy_w_delta_bp == 0 {
        10_000
    } else if is_thermal_beam_route {
        10_000 + (heavy_w_delta_bp * 40) / 100
    } else {
        10_000 + heavy_w_delta_bp
    };
    let pen_milli = (((((45_000
        + heavy_gun_cells * 28_000
        + spinal_supergun_cells * 56_000
        + firecontrol_cells * 12_000)
        * isqrt_i128(mass_scale * 100)
        / 10)
        * weapon_scale_pen_bp)
        / 10_000)
        * pen_rd_bp
        / 10_000)
        .clamp(15_000, i64::MAX as i128) as i64;
    let pd_rd_bp: i128 = if pd_w_delta_bp == 0 {
        10_000
    } else if pd_weapon_sku.subtype.contains("laser")
        || pd_weapon_sku.subtype.contains("point_defense")
    {
        10_000 + (pd_w_delta_bp * 115) / 100
    } else {
        10_000 + (pd_w_delta_bp * 50) / 100
    };
    let pd_intercept_milli = (((pd_cells * 42_000 * mass_scale
        + hangar_cells * 18_000 * mass_scale)
        * pd_rd_bp)
        / 10_000) as i64;
    let (kin_share, therm_share): (i128, i128) = if is_thermal_beam_route {
        (18, 64)
    } else if heavy_weapon_sku.subtype.contains("missile") {
        (18, 18)
    } else {
        // Channel shares emerge from physical hull layout (spinal mounts, radiator wings,
        // firecontrol/hangar standoff decks) and certified tech deltas across ordnance,
        // thermal superconductors, and fire-control supercomputing — zero kinetic hardcoding!
        let thermal_tech_delta = radiator_delta_bp.max(reactor_delta_bp);
        let w_kin = (24
            + spinal_supergun_cells * 18
            + heavy_gun_cells * 8
            + (heavy_w_delta_bp / 55))
            .max(10);
        let w_therm = (22
            + radiator_cells * 12
            + pd_cells * 7
            + (thermal_tech_delta / 45)
            + (pd_w_delta_bp / 80))
            .max(10);
        let w_missile = (22
            + firecontrol_cells * 15
            + hangar_cells * 11
            + (control_delta_bp / 45)
            + if heavy_gun_cells == 0 { 14 } else { 0 })
            .max(10);
        let w_sum = (w_kin + w_therm + w_missile).max(1);
        let ks = ((w_kin * 100) / w_sum).clamp(14, 68);
        let ts = ((w_therm * 100) / w_sum).clamp(14, 68);
        (ks, ts.min(86 - ks))
    };
    let kinetic_fp =
        ((sustained_firepower * kin_share) / 100).clamp(0, i64::MAX as i128) as i64;
    let thermal_fp =
        ((sustained_firepower * therm_share) / 100).clamp(0, i64::MAX as i128) as i64;
    let missile_fp = (sustained_firepower - kinetic_fp as i128 - thermal_fp as i128)
        .clamp(0, i64::MAX as i128) as i64;

    let (cabin_dc_bonus_bp, cabin_rel_bonus_bp, cabin_supply_bonus_bp, cabin_colony_bonus_bp): (
        u32,
        u32,
        u32,
        u32,
    ) = if cabin_delta_bp == 0 {
        (0, 0, 0, 0)
    } else if hab_cabin_sku.subtype.contains("damage") {
        (
            ((cabin_delta_bp * 50) / 100) as u32,
            (cabin_delta_bp / 10) as u32,
            (cabin_delta_bp / 4) as u32,
            (cabin_delta_bp / 5) as u32,
        )
    } else {
        (
            (cabin_delta_bp / 6) as u32,
            (cabin_delta_bp / 16) as u32,
            ((cabin_delta_bp * 65) / 100) as u32,
            ((cabin_delta_bp * 55) / 100) as u32,
        )
    };

    let over_stress_pen = (max_edge_util_bp.saturating_sub(8_500) / 5).min(2_500);
    let brownout_rel_pen = if power_gen_milli < base_power_draw_milli {
        900
    } else {
        0
    };
    let reliability_bp = (9_350u32
        .saturating_sub(over_stress_pen)
        .saturating_sub(brownout_rel_pen)
        + (hospital_cells as u32 * 80).min(250)
        + cabin_rel_bonus_bp)
        .clamp(5_200, 9_920);

    let base_supply_save = (habitat_heating_bonus_bp as u32 / 2)
        + (underway_ammo_repair_bp / 4)
        + (hospital_cells as u32 * 400);
    let supply_save_bp = if cabin_supply_bonus_bp == 0 {
        base_supply_save.min(4_800)
    } else {
        (base_supply_save + cabin_supply_bonus_bp).min(6_500)
    };
    let base_supply = (((1_100 * mass_scale + (population_capacity_persons as i128) / 45)
        * supply_economy_scale_bp)
        / 10_000)
        .clamp(450, 450_000) as i64;
    let supply_per_day_milli =
        ((base_supply as i128 * (10_000 - supply_save_bp as i128)) / 10_000).max(300) as i64;

    // Bind actual researched / licensed / bench-certified component SKUs into `part_bom`
    // so the 7 Component Workshops (`DedicatedFlowLine` / `FlexibleJobShop`) fabricate real researched parts!
    let mut part_bom = BTreeMap::new();
    if engine_cells > 0 {
        *part_bom.entry(thruster_sku.id).or_insert(0) += (engine_cells as u32).max(1);
    }
    if reactor_cells > 0 {
        *part_bom.entry(reactor_sku.id).or_insert(0) += (reactor_cells as u32).max(1);
    }
    *part_bom.entry(hull_sku.id).or_insert(0) += 1;
    if bridge_cells > 0 {
        *part_bom.entry(control_sku.id).or_insert(0) += 1;
    }
    if radiator_cells > 0 {
        *part_bom.entry(radiator_sku.id).or_insert(0) += radiator_cells as u32;
    }
    if heavy_gun_cells > 0 {
        *part_bom.entry(heavy_weapon_sku.id).or_insert(0) += heavy_gun_cells as u32;
    }
    if pd_cells > 0 {
        *part_bom.entry(pd_weapon_sku.id).or_insert(0) += pd_cells as u32;
    }
    if cargo_cells > 0 {
        *part_bom.entry(cargo_cabin_sku.id).or_insert(0) += cargo_cells as u32;
    }
    if habitat_cells > 0 {
        *part_bom.entry(hab_cabin_sku.id).or_insert(0) += habitat_cells as u32;
    }

    let valid = validation_errors.is_empty();
    let max_structural_mass_milli = if max_edge_util_bp == 0 {
        wet_mass_milli * 2
    } else {
        ((wet_mass_milli as i128 * 10_000) / (max_edge_util_bp.max(1) as i128))
            .clamp(wet_mass_milli as i128 / 2, i64::MAX as i128) as i64
    };

    let rad_thermal_res_bonus_bp = (radiator_delta_bp / 4) as u32;
    let kin_res_cap = (if hull_kin_res_bonus_bp == 0 {
        4_800
    } else {
        5_650
    } + resist_scale_bonus_bp)
        .min(6_800);
    let therm_res_cap = (if rad_thermal_res_bonus_bp == 0 {
        4_500
    } else {
        5_400
    } + resist_scale_bonus_bp)
        .min(6_400);
    let ew_cap = if ctrl_ew_bonus_bp == 0 { 4_500 } else { 5_800 };
    let dc_cap = if cabin_dc_bonus_bp == 0 { 4_500 } else { 5_800 };
    let cmd_cap = if ctrl_cmd_bonus_bp == 0 { 2_400 } else { 3_300 };

    let synthesized_specs = FrozenShipSpecs {
        hull_class: mapped_hull_class,
        dry_mass_milli,
        wet_mass_milli,
        accel_milli,
        delta_v_milli,
        armor_milli,
        firepower_milli: sustained_firepower.clamp(0, i64::MAX as i128) as i64,
        penetration_milli: pen_milli,
        max_hp_milli,
        reliability_bp,
        crew_nominal: total_watch_crew,
        crew_min: (total_watch_crew + 1) / 2,
        automation_bp: effective_auto_cut_bp,
        supply_per_day_milli,
        labor_hours,
        material_bom,
        estimated_cost,
        max_structural_mass_milli,
        power_gen_milli,
        power_draw_milli: base_power_draw_milli.saturating_add(weapon_power_draw_milli),
        heat_gen_milli: base_heat_gen_milli.saturating_add(weapon_heat_gen_milli),
        heat_diss_milli,
        cargo_cap_milli,
        mining_yield_bp: (refinery_cells as u32 * 2_200).min(8_800),
        colony_speed_bp: if habitat_cells > 0 {
            (habitat_cells as u32 * 2_400 + cabin_colony_bonus_bp).min(9_900)
        } else {
            0
        },
        screen_bonus_bp: (pd_cells as u32 * 1_400).min(5_600),
        weapon_doctrine: role_archetype.clone(),
        part_bom,
        valid,
        validation_errors,
        kinetic_firepower_milli: kinetic_fp,
        thermal_firepower_milli: thermal_fp,
        missile_firepower_milli: missile_fp,
        pd_intercept_milli,
        kinetic_resist_bp: (1_200
            + citadel_shell_cells as u32 * 550
            + honeycomb_shell_cells as u32 * 350
            + resist_scale_bonus_bp
            + hull_kin_res_bonus_bp)
            .min(kin_res_cap),
        thermal_resist_bp: (800
            + radiator_cells as u32 * 550
            + resist_scale_bonus_bp
            + rad_thermal_res_bonus_bp)
            .min(therm_res_cap),
        evasion_bp: (angular_agility_bp / 4).clamp(120, 2_800),
        ew_power_bp: (firecontrol_cells as u32 * 1_650 + ctrl_ew_bonus_bp).min(ew_cap),
        ew_resist_bp: (1_200
            + bridge_cells as u32 * 600
            + firecontrol_cells as u32 * 900
            + ctrl_ew_bonus_bp)
            .min(ew_cap),
        spec_revision: 1,
        law_epoch: 1,
        damage_control_bp: (honeycomb_shell_cells as u32 * 450
            + factory_cells as u32 * 700
            + comp_workshop_cells as u32 * 550
            + hospital_cells as u32 * 500
            + cabin_dc_bonus_bp)
            .min(dc_cap),
        fleet_cmd_bp: (bridge_cells as u32 * 450 + firecontrol_cells as u32 * 450 + ctrl_cmd_bonus_bp)
            .min(cmd_cap),
        burst_rounds: if reactor_cells >= 2 || duty_cycle_bp >= 9_500 {
            2
        } else {
            1
        },
        sustained_duty_bp: duty_cycle_bp,
        supply_save_bp,
    };

    let can_fight = (heavy_gun_cells + pd_cells + hangar_cells) > 0 || sustained_firepower >= 8_000;
    let can_board = hangar_cells > 0 || marine_cells > 0 || marine_cap_persons >= 1_000;
    let can_haul = cargo_cells > 0 || promenade_cells > 0 || cargo_cap_milli > 0;
    let can_mine = refinery_cells > 0;
    let can_colonize = habitat_cells > 0 && civilian_cap_persons >= 10_000;
    let can_survey = firecontrol_cells > 0
        || (bridge_cells > 0 && heavy_gun_cells == 0 && delta_v_milli >= 4_000);
    let can_voyage_flagship = matches!(
        chassis,
        BlockChassisTier::Medium | BlockChassisTier::Capital | BlockChassisTier::Titan
    ) && open_bay_shell_cells >= 1
        && honeycomb_shell_cells >= 1;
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
    let capabilities = ShipCapabilities {
        can_fight,
        can_board,
        can_haul,
        can_mine,
        can_colonize,
        can_survey,
        can_voyage_flagship,
        skeleton_immutable: true,
        role_tags_zh,
    };

    // Performance-per-credit efficiency index (`10_000 bp` = 1.00x Gen.1 Small escort baseline)
    // combining combat output (firepower + armor/HP + penetration), cargo/city utility, and Δv reach:
    let combat_out_units: i128 = sustained_firepower
        + ((max_hp_milli as i128) / 8)
        + ((armor_milli as i128) * 3 / 4)
        + ((pen_milli as i128) / 2);
    let utility_out_units: i128 = (cargo_cap_milli as i128) / 2
        + (population_capacity_persons as i128) * 14
        + (commercial_income_per_port_milli as i128) / 2;
    let dv_reach_bp: i128 = (9_000 + (delta_v_milli as i128) / 8).clamp(8_500, 22_000);
    let combined_output = ((combat_out_units + utility_out_units) * dv_reach_bp) / 10_000;
    // Reference baseline: standard Gen.1 Small escort (~250k combined units / ~500_000 milli-Cr => ~0.50 units/milli-Cr)
    let cost_efficiency_index_bp =
        ((combined_output * 20_000) / estimated_cost.raw().max(1_000) as i128).clamp(2_000, 99_900)
            as u32;

    let scale_breakthroughs: Vec<String> = match chassis {
        BlockChassisTier::Small => vec![
            "高角敏捷近距机动（护航/快运/勘探基线）".into(),
        ],
        BlockChassisTier::Medium => vec![
            "平方-立方容积经济：单位容积壳体料耗 -18% · 货舱容积 +35%".into(),
            "劳森聚变磁约束与长喷管跃迁：发电密度 +35% · 废热 -12% · 巡航比冲 24k".into(),
            "百米级导轨与复合装甲质变：火力 +28% · 穿甲 +35% · 装甲 +30%（小炮开始跳弹）".into(),
        ],
        BlockChassisTier::Capital => vec![
            "平方-立方巨舰经济：单位容积壳体料耗 -34% · 货舱容积 +85% · 日补给 -32%".into(),
            "大型磁约束聚变点燃：发电密度 +78% · 废热 -24% · 长喷管比冲 33.5k 跨区直航".into(),
            "公里级脊柱重炮与厚重主装甲质变：火力 +65% · 穿甲 +85% · 轻炮触发重甲跳弹偏转".into(),
            "突破微重力减振跨度：解锁随舰精密部件生产车间与十万级移动舰城生态".into(),
        ],
        BlockChassisTier::Titan => vec![
            "泰坦级立方容积质变：单位容积壳体料耗 -48% · 货舱容积 +160% · 日补给 -48%".into(),
            "星际聚变腔极限约束：发电密度 +140% · 废热 -36% · 超级磁喷管比冲 45k".into(),
            "超重主脊柱炮与近不可摧龙骨：火力 +120% · 穿甲 +160% · 轻中型火力近乎全跳弹".into(),
            "百万人口闭环移动都会：全自主工业制造 + 常规舰战龙骨摧毁率 <1%".into(),
        ],
    };

    MacroBlockEvaluation {
        chassis,
        mapped_hull_class,
        yard_scale: chassis.yard_scale(),
        megadock_sections: chassis.megadock_sections(),
        dynamic_class_name,
        role_archetype,
        capabilities,
        empty_corridor_cells,
        population_capacity_persons,
        civilian_capacity_persons: civilian_cap_persons,
        marine_capacity_persons: marine_cap_persons,
        commercial_income_per_port_milli,
        underway_ammo_repair_bp,
        component_workshop_cells: (comp_workshop_cells.clamp(0, 255)) as u8,
        workshop_power_draw_milli,
        workshop_heat_gen_milli,
        workshop_industrial_mass_milli,
        daily_component_fab_rating_milli,
        structural,
        cruise_speed_milli,
        accel_milli,
        loaded_accel_milli,
        delta_v_milli,
        exhaust_vel_milli,
        single_hop_days,
        max_full_load_hops,
        angular_agility_bp,
        trim_loss_bp,
        trim_note_zh,
        power_gen_milli,
        base_power_draw_milli,
        weapon_power_draw_milli,
        heat_diss_milli,
        base_heat_gen_milli,
        weapon_heat_gen_milli,
        duty_cycle_bp,
        cookoff_splash_cells: cookoff_set.into_iter().collect(),
        adjacency_links,
        frontline_battle_sim,
        pirate_boarding_sim,
        leviathan_escape_sim,
        customer_quotes,
        cost_efficiency_index_bp,
        scale_breakthroughs,
        synthesized_specs,
    }
}

// ============================= 6. 3-Option Structural Fix Advisor =============================

/// Deterministic 1-click fix generator for `FitOutKind::ShipboardComponentWorkshop` chassis/shell violations:
/// - On `Small` (6) / `Medium` (9) hulls: replaces `ShipboardComponentWorkshop` with `BulkCargoRacks` (switching
///   non-critical shells to `OpenMegaBay`, or restoring essential `SternNozzleBay` / `ArmoredCitadelVault` default fitouts).
/// - On `Capital` (12) / `Titan` (16) hulls with non-`OpenMegaBay` shell: switches the block's `HullShell` to
///   `OpenMegaBay` (and relocates onto a spine cell or reinforces girders if an outer-wing mega-bay would exceed 100% shear).
fn build_workshop_constraint_fix_suggestion(
    layout: &MacroBlockLayout,
    coords: &[MacroCellCoordDef],
    edges_topo: &[(u8, u8)],
    raw_thrust_units: i128,
    corp: Option<&CorpState>,
) -> StructuralFixSuggestion {
    let mut shell_overrides = BTreeMap::new();
    let mut fitout_overrides = BTreeMap::new();

    if !FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible(layout.chassis) {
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
        let tl = apply_structural_fix_suggestion(layout, &sug);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout(&tl, coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw(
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

    // Capital / Titan chassis where `ShipboardComponentWorkshop` was placed on a non-`OpenMegaBay` shell:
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

    // If the user painted the ship's only engine/reactor/bridge with workshop, move workshop onto a safe non-critical midship cell!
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

    let tl = apply_structural_fix_suggestion(layout, &sug);
    let mut te = Vec::new();
    let tc = resolve_cells_for_layout(&tl, coords, &mut te, corp);
    let (_, mut u_bp, _, _, _) = compute_structural_graph_raw(
        layout.chassis,
        &tc,
        edges_topo,
        tl.reinforce_steel_girders,
        tl.keel_material,
        raw_thrust_units,
    );

    // If converting an outer wing bay to OpenMegaBay + heavy workshop triggers >100% keel shear,
    // automatically pair with a free swap onto a non-critical Spine cell (or girder reinforcement) so 1 click lands <= 100%!
    if u_bp > 10_000 {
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
                    let tl2 = apply_structural_fix_suggestion(layout, &trial);
                    let mut te2 = Vec::new();
                    let tc2 = resolve_cells_for_layout(&tl2, coords, &mut te2, corp);
                    if te2.is_empty() {
                        let (_, u2, _, _, _) = compute_structural_graph_raw(
                            layout.chassis,
                            &tc2,
                            edges_topo,
                            tl2.reinforce_steel_girders,
                            tl2.keel_material,
                            raw_thrust_units,
                        );
                        if u2 <= 10_000 {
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
                let tl3 = apply_structural_fix_suggestion(layout, &sug);
                let mut te3 = Vec::new();
                let tc3 = resolve_cells_for_layout(&tl3, coords, &mut te3, corp);
                let (_, u3, _, _, _) = compute_structural_graph_raw(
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

fn build_three_structural_fix_suggestions(
    layout: &MacroBlockLayout,
    cells: &[CellResolved],
    edges_topo: &[(u8, u8)],
    raw_thrust_units: i128,
    corp: Option<&CorpState>,
) -> Vec<StructuralFixSuggestion> {
    let coords = chassis_cell_catalog(layout.chassis);
    let mut dummy_errs = Vec::new();

    // Find heaviest off-spine non-aperture/non-stern block (e.g. outer OpenMegaBay with heavy factory/refinery)
    let heavy_outer_cell = cells
        .iter()
        .filter(|c| {
            c.coord.col != 1
                && c.span_cells == 1
                && !matches!(
                    c.shell,
                    Some(HullShellKind::ExteriorApertureBay | HullShellKind::SternNozzleBay)
                )
        })
        .max_by_key(|c| c.cantilever_equip_units * 2 + c.wet_mass_units)
        .map(|c| c.coord.cell_id);

    // Candidate Fix ①: Free spatial layout swap (move heavy outer bay onto Spine, OR place HoneycombCellDeck beside it)
    let mut best_free_fix: Option<StructuralFixSuggestion> = None;

    if let Some(src_c) = heavy_outer_cell {
        // Try swapping with any compatible spine cell (col == 1, not stern nozzle, span == 1)
        for cand in cells.iter().filter(|c| {
            c.coord.col == 1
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
                title_zh: format!("① 改空间摆法（免费）：将重载外舷舱 #{src_c} 挪回中轴龙骨 #{dst_c}"),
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
            let trial_layout = apply_structural_fix_suggestion(layout, &trial_sug);
            let mut trial_errs = Vec::new();
            let trial_cells =
                resolve_cells_for_layout(&trial_layout, &coords, &mut trial_errs, corp);
            if trial_errs.is_empty() {
                let (_, trial_util, _, _, _) = compute_structural_graph_raw(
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

        // Also test placing a HoneycombCellDeck shear-wall adjacent to `src_c` (in an empty or non-essential cell)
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
            let trial_layout = apply_structural_fix_suggestion(layout, &trial_sug);
            let mut trial_errs = Vec::new();
            let trial_cells =
                resolve_cells_for_layout(&trial_layout, &coords, &mut trial_errs, corp);
            if trial_errs.is_empty() {
                let (_, trial_util, _, _, _) = compute_structural_graph_raw(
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
            title_zh: format!("① 穿插蜂窝承重舱（免费）：在 #{fallback_cell} 增设蜂窝承重隔墙"),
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
        let tl = apply_structural_fix_suggestion(layout, &s);
        let tc = resolve_cells_for_layout(&tl, &coords, &mut dummy_errs, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw(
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

    // Fix ②: Low-cost heavy traditional steel girders (`reinforce_steel_girders = true`)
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
        let tl = apply_structural_fix_suggestion(layout, &fix2);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout(&tl, &coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw(
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        fix2.projected_max_util_bp = u_bp;
    }

    // Fix ③: Advanced Keel Material Tier (`CarbonNanoKeel` or `InertialGravityMesh`)
    let target_mat = if layout.keel_material == KeelMaterialTier::StandardSteel {
        KeelMaterialTier::CarbonNanoKeel
    } else {
        KeelMaterialTier::InertialGravityMesh
    };
    let mut fix3 = StructuralFixSuggestion {
        kind: StructuralFixKind::UpgradeKeelMaterial,
        title_zh: format!("③ 升级先进材料龙骨：「{}」（保完美构型）", target_mat.label_zh()),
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
        let tl = apply_structural_fix_suggestion(layout, &fix3);
        let mut te = Vec::new();
        let tc = resolve_cells_for_layout(&tl, &coords, &mut te, corp);
        let (_, u_bp, _, _, _) = compute_structural_graph_raw(
            layout.chassis,
            &tc,
            edges_topo,
            tl.reinforce_steel_girders,
            tl.keel_material,
            raw_thrust_units,
        );
        if u_bp > 10_000 && target_mat != KeelMaterialTier::InertialGravityMesh {
            fix3.set_keel_material = Some(KeelMaterialTier::InertialGravityMesh);
            fix3.title_zh = format!(
                "③ 升级顶阶材料龙骨：「{}」（保完美构型）",
                KeelMaterialTier::InertialGravityMesh.label_zh()
            );
            let tl2 = apply_structural_fix_suggestion(layout, &fix3);
            let tc2 = resolve_cells_for_layout(&tl2, &coords, &mut te, corp);
            let (_, u_bp2, _, _, _) = compute_structural_graph_raw(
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

// ============================= 7. Three Grid-Topology Micro-Simulations =============================

fn run_frontline_battle_micro_sim(
    chassis: BlockChassisTier,
    cells: &[CellResolved],
    duty_cycle_bp: u32,
    sustained_firepower: i128,
    raw_peak_firepower: i128,
    pd_cells: i128,
    firecontrol_cells: i128,
    bridge_cells: i128,
    cookoff_set: &BTreeSet<u8>,
    launch_safe: bool,
) -> ScenarioSimReport {
    let rows = chassis.grid_rows();
    let mass_scale = chassis.mass_scale();
    // Opponent salvos scale with chassis tier so every class is benchmarked against a peer battle-line threat
    let salvo_energy_per_col: i128 = 195 * mass_scale;
    let missile_salvo: i128 = (110 * mass_scale - pd_cells * 55 * mass_scale).max(0);

    let mut breached = BTreeSet::new();
    let mut depressurized = BTreeSet::new();
    let mut core_intact = true;
    let mut empty_penetrations = 0u32;

    for col in 0..3u8 {
        let mut rem = salvo_energy_per_col + missile_salvo / 3;
        for row in 0..rows {
            if rem <= 0 {
                break;
            }
            let cid = row * 3 + col;
            let cell = &cells[cid as usize];
            let Some(shell) = cell.shell else {
                // Empty skeleton corridor: shot penetrates straight through with zero attenuation!
                if row == 0 {
                    empty_penetrations += 1;
                }
                continue;
            };
            let stop_power: i128 = match shell {
                HullShellKind::ArmoredCitadelVault => 170 * mass_scale,
                HullShellKind::HoneycombCellDeck => 135 * mass_scale,
                HullShellKind::ExteriorApertureBay => 95 * mass_scale,
                HullShellKind::SternNozzleBay => 80 * mass_scale,
                HullShellKind::OpenMegaBay => 52 * mass_scale,
            };
            if rem > stop_power {
                breached.insert(cid);
                if shell == HullShellKind::OpenMegaBay {
                    depressurized.insert(cid);
                }
                if matches!(
                    cell.fitout,
                    Some(FitOutKind::FusionReactorCore | FitOutKind::ArmoredCommandBridge)
                ) {
                    core_intact = false;
                }
                rem -= stop_power;
            } else {
                rem = 0;
            }
        }
    }

    let lock_mult_bp: i128 = 9_200
        + (bridge_cells.min(2) * 500)
        + (firecontrol_cells.min(2) * 1_100);
    // 6-round engagement: Round 1 fires peak burst (if powered >= 40%), Rounds 2..=6 fire at honest sustained duty_cycle_bp!
    let round1_fp = if duty_cycle_bp >= 4_000 {
        raw_peak_firepower
    } else {
        (raw_peak_firepower * (duty_cycle_bp as i128) * 13) / 100_000
    };
    let six_round_avg_fp = (round1_fp + sustained_firepower * 5) / 6;
    let effective_dps = (six_round_avg_fp * lock_mult_bp) / 10_000;

    let breach_pen = (breached.len() as u32) * 950 + (depressurized.len() as u32) * 650;
    let core_pen = if core_intact { 0 } else { 2_800 };
    let struct_pen = if launch_safe { 0 } else { 2_200 };
    let survival_bp = 10_000u32
        .saturating_sub(breach_pen + core_pen + struct_pen)
        .clamp(800, 9_900);

    let peer_scale_fp_bp: i128 = match chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 12_800,
        BlockChassisTier::Capital => 16_500,
        BlockChassisTier::Titan => 22_000,
    };
    let ref_peer_dps = ((125_000 * mass_scale * peer_scale_fp_bp) / 10_000).max(1);
    let dps_ratio_bp = ((effective_dps * 6_500) / ref_peer_dps).clamp(0, 8_500) as u32;
    let score_bp = ((survival_bp * 45 + dps_ratio_bp * 55) / 100).clamp(400, 10_000);

    let mut highlights = Vec::new();
    if duty_cycle_bp < 7_500 && raw_peak_firepower > 0 {
        highlights.push(format!(
            "供能/排热不足：火炮轮流降频开火（持续占空比仅 {}.{}%），有效持续火力大幅缩水",
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10
        ));
    } else if raw_peak_firepower > 0 {
        highlights.push(format!(
            "供电与热控充沛：6 回合主炮持续占空比 {}.{}%，有效火力 {} kMW",
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10,
            effective_dps / 1_000
        ));
    }
    if empty_penetrations > 0 {
        highlights.push(format!(
            "舰首存在 {empty_penetrations} 处留空骨架走廊，敌方穿甲弹零阻挡直穿内层舱段！"
        ));
    }
    if !cookoff_set.is_empty() && !core_intact {
        highlights.push("核心井遭重创触发邻舱高能殉爆波及警告！".into());
    } else if core_intact {
        highlights.push("正面装甲与蜂窝隔舱成功遮挡中轴反应堆与中央舰桥。".into());
    }

    ScenarioSimReport {
        scenario_id: "frontline_battle".into(),
        title_zh: "正面主力交火".into(),
        score_bp,
        survival_bp,
        payload_or_dps_metric: effective_dps.clamp(0, i64::MAX as i128) as i64,
        core_or_bridge_held: core_intact,
        breached_cells: breached.into_iter().collect(),
        depressurized_cells: depressurized.into_iter().collect(),
        highlights,
    }
}

fn run_pirate_boarding_micro_sim(
    chassis: BlockChassisTier,
    cells: &[CellResolved],
    neighbors_of: &[Vec<u8>],
    pd_cells: i128,
    hangar_cells: i128,
    marine_cells: i128,
    hospital_cells: i128,
    sustained_firepower: i128,
) -> ScenarioSimReport {
    let rows = chassis.grid_rows();
    let mass_scale = chassis.mass_scale();

    // Raiders launch breaching pods against Port (col=0) and Starboard (col=2) midship flanks
    let intercept_bp = ((pd_cells * 2_200 + hangar_cells * 1_800)
        + (sustained_firepower / (90_000 * mass_scale).max(1)) * 700)
        .clamp(0, 7_800);
    let raiders_landed = (10_000 - intercept_bp).max(2_200); // basis-point boarding strength

    let mut breached = Vec::new();
    let mut depressurized = Vec::new();
    let mut corridor_rush_penalty: i128 = 0;
    let mut honeycomb_choke_defense: i128 = 0;
    let mut civilian_exposed_loss: i128 = 0;

    let mid_row = rows / 2;
    for flank_col in [0u8, 2u8] {
        let entry_cid = mid_row * 3 + flank_col;
        let entry = &cells[entry_cid as usize];
        breached.push(entry_cid);
        match entry.shell {
            None => {
                // Unarmored empty corridor: raiders cross instantly toward Spine!
                corridor_rush_penalty += 2_200;
            }
            Some(HullShellKind::OpenMegaBay) => {
                // Whole mega-bay instantly depressurizes and offers zero boarding cover!
                depressurized.push(entry_cid);
                corridor_rush_penalty += 1_450;
                if entry.fitout == Some(FitOutKind::StarCommercialPromenade) {
                    civilian_exposed_loss += 1_800;
                } else if entry.fitout == Some(FitOutKind::BulkCargoRacks) {
                    civilian_exposed_loss += 750;
                }
                // Connected same-block cells in a multi-cell OpenMegaBay also depressurize!
                for &nb in &neighbors_of[entry_cid as usize] {
                    if cells[nb as usize].block_idx.is_some()
                        && cells[nb as usize].block_idx == entry.block_idx
                    {
                        depressurized.push(nb);
                    }
                }
            }
            Some(HullShellKind::HoneycombCellDeck) => {
                // Auto-seals breach + dense urban-combat cover!
                honeycomb_choke_defense += 2_100;
            }
            Some(HullShellKind::ArmoredCitadelVault) => {
                honeycomb_choke_defense += 2_400;
            }
            _ => {
                honeycomb_choke_defense += 850;
            }
        }
    }
    depressurized.sort_unstable();
    depressurized.dedup();

    // Spine defense check around bridge & reactors
    let spine_honeycomb = cells
        .iter()
        .filter(|c| c.coord.col == 1 && c.shell == Some(HullShellKind::HoneycombCellDeck))
        .count() as i128;
    let garrison_strength = 2_400
        + marine_cells * 2_600
        + honeycomb_choke_defense
        + spine_honeycomb * 900
        + hospital_cells * 900;
    let effective_raider_push = (raiders_landed + corridor_rush_penalty).max(1_000);

    let bridge_held = garrison_strength * 11 >= effective_raider_push * 8;
    let boarding_repelled_bp =
        ((garrison_strength * 8_500) / (effective_raider_push + 2_500)).clamp(1_000, 9_900) as u32;

    let med_mitigation_bp: i128 = if hospital_cells > 0 { 5_500 } else { 10_000 };
    let net_civ_loss = ((civilian_exposed_loss + (10_000 - boarding_repelled_bp as i128) / 2)
        * med_mitigation_bp)
        / 10_000;
    let cargo_and_pax_survival_bp = (10_000 - net_civ_loss).clamp(1_200, 9_900) as u32;

    let score_bp = ((boarding_repelled_bp * 50
        + cargo_and_pax_survival_bp * 50
        + if bridge_held { 600 } else { 0 })
        / 100)
        .clamp(500, 10_000);

    let mut highlights = Vec::new();
    if !depressurized.is_empty() {
        highlights.push(format!(
            "侧舷通高巨舱 {:?} 破口后整舱瞬间失压且缺乏掩体，跳帮敌军快速突入！",
            depressurized
        ));
    } else {
        highlights.push("外舷蜂窝隔舱/装甲平台破口自动闭锁，成功阻断失压蔓延。".into());
    }
    if marine_cells > 0 {
        highlights.push(format!(
            "舰上 {marine_cells} 座重装陆战队兵营依托气密闸门反击，跳帮击退率 {}.{}%",
            boarding_repelled_bp / 100,
            (boarding_repelled_bp % 100) / 10
        ));
    }
    if hospital_cells > 0 {
        highlights.push("战地医院及时救治失压与巷战伤员，乘员与货损大幅降低 -45%。".into());
    }

    ScenarioSimReport {
        scenario_id: "pirate_boarding".into(),
        title_zh: "海盗侧舷破舱跳帮".into(),
        score_bp,
        survival_bp: cargo_and_pax_survival_bp,
        payload_or_dps_metric: boarding_repelled_bp as i64,
        core_or_bridge_held: bridge_held,
        breached_cells: breached,
        depressurized_cells: depressurized,
        highlights,
    }
}

fn run_leviathan_escape_micro_sim(
    _chassis: BlockChassisTier,
    loaded_accel_milli: i64,
    max_full_load_hops: u32,
    trim_loss_bp: u32,
    max_edge_util_bp: u32,
    heat_diss_milli: i64,
    base_heat_gen_milli: i64,
    hospital_cells: i128,
    pd_cells: i128,
) -> ScenarioSimReport {
    // Leviathan pursuit threshold: loaded acceleration >= 4,800 milli-g & >= 10 hops detour fuel
    let speed_escape_bp = ((loaded_accel_milli as i128 * 7_500) / 6_200).clamp(600, 9_800);
    let range_detour_bp = ((max_full_load_hops as i128 * 8_000) / 16).clamp(800, 9_800);
    let trim_pen_bp = (trim_loss_bp as i128) * 3 / 4;

    // Emergency over-burn tests keel shear margin!
    let struct_shock_pen_bp: i128 = if max_edge_util_bp > 10_000 {
        3_800
    } else if max_edge_util_bp > 9_000 {
        1_100
    } else {
        0
    };

    // High uncooled thermal plume attracts thermal-seeking Leviathan
    let thermal_plume_pen_bp: i128 = if heat_diss_milli < base_heat_gen_milli {
        1_600
    } else {
        0
    };
    let sensor_evade_bonus: i128 = hospital_cells * 450 + pd_cells * 350;

    let raw_escape = (speed_escape_bp * 52 + range_detour_bp * 48) / 100 + sensor_evade_bonus
        - trim_pen_bp
        - struct_shock_pen_bp
        - thermal_plume_pen_bp;
    let payload_delivered_bp = raw_escape.clamp(800, 9_900) as u32;
    let escaped_cleanly = payload_delivered_bp >= 6_200 && max_edge_util_bp <= 10_000;

    let mut highlights = Vec::new();
    highlights.push(format!(
        "满载紧急加速 {}.{:02}g · 满仓可迂回 {} 跳，货物与居民安全交付率 {}.{}%",
        loaded_accel_milli / 1_000,
        (loaded_accel_milli.abs() % 1_000) / 10,
        max_full_load_hops,
        payload_delivered_bp / 100,
        (payload_delivered_bp % 100) / 10
    ));
    if trim_loss_bp >= 400 {
        highlights.push("偏心喷管导致紧急规避时发生横滚降推，拖慢脱离速度！".into());
    }
    if max_edge_util_bp > 10_000 {
        highlights.push("主龙骨剪切超限：满载强行拉起过载时发生结构裂纹损伤！".into());
    }

    ScenarioSimReport {
        scenario_id: "leviathan_escape".into(),
        title_zh: "满载遭遇巨兽逃逸".into(),
        score_bp: payload_delivered_bp,
        survival_bp: payload_delivered_bp,
        payload_or_dps_metric: loaded_accel_milli,
        core_or_bridge_held: escaped_cleanly,
        breached_cells: Vec::new(),
        depressurized_cells: Vec::new(),
        highlights,
    }
}

// ============================= 8. Dynamic Classification & Buyer Quotes =============================

#[allow(clippy::too_many_arguments)]
fn classify_dynamic_ship_title(
    layout: &MacroBlockLayout,
    pop_cap: i64,
    cargo_cells: i128,
    promenade_cells: i128,
    habitat_cells: i128,
    hangar_cells: i128,
    marine_cells: i128,
    factory_cells: i128,
    refinery_cells: i128,
    heavy_gun_cells: i128,
    pd_cells: i128,
    frontline_sim: &ScenarioSimReport,
) -> (String, String, HullClass) {
    let armed = heavy_gun_cells + pd_cells > 0;
    let trade_score = cargo_cells * 3 + promenade_cells * 3;
    let liner_score = habitat_cells * 3;
    let assault_score = hangar_cells * 4 + marine_cells * 3;
    let ind_score = factory_cells * 4 + refinery_cells * 4;
    let war_score = heavy_gun_cells * 4 + pd_cells * 2 + (frontline_sim.score_bp as i128) / 2_500;

    match layout.chassis {
        BlockChassisTier::Titan => {
            if pop_cap >= 1_500_000 && liner_score >= heavy_gun_cells * 2 {
                (
                    "星海移动都会泰坦".into(),
                    "space_city_titan".into(),
                    HullClass::Battleship,
                )
            } else if ind_score >= 8 {
                (
                    "深空铸造工业泰坦".into(),
                    "industrial_titan".into(),
                    HullClass::Battleship,
                )
            } else if assault_score >= 10 {
                (
                    "星际远征跳帮母舰泰坦".into(),
                    "assault_titan".into(),
                    HullClass::Battleship,
                )
            } else {
                (
                    "天穹决战主力泰坦".into(),
                    "dreadnought_titan".into(),
                    HullClass::Battleship,
                )
            }
        }
        BlockChassisTier::Capital => {
            if trade_score >= liner_score
                && trade_score >= ind_score
                && trade_score >= assault_score
                && cargo_cells + promenade_cells >= 2
            {
                let title = if armed {
                    "巨型远洋武装商船"
                } else {
                    "远洋巨型重货方舟"
                };
                (
                    title.into(),
                    "armed_merchantman".into(),
                    HullClass::Battleship,
                )
            } else if liner_score > trade_score
                && liner_score >= ind_score
                && liner_score >= assault_score
                && habitat_cells >= 2
            {
                let title = if armed {
                    "装甲星际客轮"
                } else {
                    "星际远洋移民邮轮"
                };
                (
                    title.into(),
                    "armed_star_liner".into(),
                    HullClass::Battleship,
                )
            } else if assault_score >= war_score && hangar_cells >= 1 && marine_cells >= 1 {
                (
                    "跳帮突击母舰".into(),
                    "assault_carrier".into(),
                    HullClass::Battleship,
                )
            } else if ind_score >= 4 {
                let title = if factory_cells >= refinery_cells && hangar_cells > 0 {
                    "远征军火突击母舰"
                } else {
                    "深空工业母舰"
                };
                (title.into(), "industrial_ark".into(), HullClass::Battleship)
            } else {
                (
                    "主力决战巨舰".into(),
                    "dreadnought".into(),
                    HullClass::Battleship,
                )
            }
        }
        BlockChassisTier::Medium => {
            if habitat_cells >= 2 && liner_score >= trade_score && heavy_gun_cells <= 1 {
                let hc = layout.preferred_hull_class.unwrap_or(HullClass::Colony);
                let title = if armed {
                    "武装星际移民客轮"
                } else {
                    "边疆生态殖民方舟"
                };
                (title.into(), "armed_star_liner".into(), hc)
            } else if trade_score >= 5 {
                (
                    "中型远洋武装商船".into(),
                    "armed_merchantman".into(),
                    HullClass::Cruiser,
                )
            } else if assault_score >= 6 {
                (
                    "两栖跳帮突击巡洋舰".into(),
                    "assault_carrier".into(),
                    HullClass::Cruiser,
                )
            } else if ind_score >= 4 {
                (
                    "随队军火支援母舰".into(),
                    "industrial_ark".into(),
                    HullClass::Cruiser,
                )
            } else {
                (
                    "重装主力巡洋舰".into(),
                    "cruiser_combatant".into(),
                    HullClass::Cruiser,
                )
            }
        }
        BlockChassisTier::Small => {
            if refinery_cells >= 1 && heavy_gun_cells == 0 {
                (
                    "深空采掘精炼船".into(),
                    "mining_vessel".into(),
                    layout.preferred_hull_class.unwrap_or(HullClass::Mining),
                )
            } else if cargo_cells + promenade_cells >= 2 && heavy_gun_cells <= 1 {
                let title = if armed {
                    "轻型武装快运货船"
                } else {
                    "星际标准物流货船"
                };
                (
                    title.into(),
                    "armed_freighter".into(),
                    layout.preferred_hull_class.unwrap_or(HullClass::Freighter),
                )
            } else if heavy_gun_cells == 0 && pd_cells <= 1 {
                (
                    "远航深空勘探艇".into(),
                    "survey_cutter".into(),
                    layout.preferred_hull_class.unwrap_or(HullClass::Survey),
                )
            } else if heavy_gun_cells >= 2 {
                (
                    "重火力突击驱逐舰".into(),
                    "strike_destroyer".into(),
                    layout.preferred_hull_class.unwrap_or(HullClass::Destroyer),
                )
            } else {
                (
                    "高速近防护航舰".into(),
                    "escort_corvette".into(),
                    layout.preferred_hull_class.unwrap_or(HullClass::Corvette),
                )
            }
        }
    }
}

fn compute_layout_bom_and_cost(
    layout: &MacroBlockLayout,
    cells: &[CellResolved],
    mass_scale: i128,
) -> (BTreeMap<String, Milli>, u32, Milli) {
    let proc_cost_bp: i128 = match layout.process_id.as_str() {
        "proc_budget_cast" => 8_600,
        "proc_precision_light" => 11_500,
        "proc_mil_spec" => 12_400,
        "proc_cryo_thermal" => 11_900,
        _ => 10_000,
    };
    let keel_mat_cost_bp: i128 = match layout.keel_material {
        KeelMaterialTier::StandardSteel => 10_000,
        KeelMaterialTier::CarbonNanoKeel => 11_800,
        KeelMaterialTier::InertialGravityMesh => 13_500,
    };
    let girder_alloy_bp: i128 = if layout.reinforce_steel_girders {
        12_000
    } else {
        10_000
    };

    let mut alloys_milli: i128 = 12_000 * mass_scale;
    let mut armor_milli: i128 = 4_000 * mass_scale;
    let mut composites_milli: i128 = 5_000 * mass_scale;
    let mut sc_milli: i128 = 2_000 * mass_scale;
    let mut energy_milli: i128 = 6_000 * mass_scale;
    let mut consumer_milli: i128 = 0;
    // Slow-tempo generational shipyard labor hours (`Small` 30h/d, `Medium` 26h/d, `Capital/Titan` 22h/d):
    // - Small:   ~4,800–6,000 h  (~5.3–6.7 months; ~3.5–5 months under DedicatedFlowLine learning)
    // - Medium:  ~44,000–56,000 h (~4.7–6.0 years)
    // - Capital: ~120,000–145,000 h (~15.2–18.3 years)
    // - Titan:   ~950,000–1,350,000 h (~120–170 years across 5–6 megadock sections)
    let mut labor_h: i128 = match layout.chassis {
        BlockChassisTier::Small => 3_600,
        BlockChassisTier::Medium => 36_000,
        BlockChassisTier::Capital => 104_000,
        BlockChassisTier::Titan => 820_000,
    };
    let cell_labor_mult: i128 = match layout.chassis {
        BlockChassisTier::Small => 3,
        BlockChassisTier::Medium => 10,
        BlockChassisTier::Capital => 12,
        BlockChassisTier::Titan => 24,
    };

    for cell in cells {
        if let Some(sh) = cell.shell {
            match sh {
                HullShellKind::OpenMegaBay => {
                    alloys_milli += 2_600 * mass_scale;
                    composites_milli += 1_800 * mass_scale;
                    labor_h += 14 * isqrt_i128(mass_scale * 4) * cell_labor_mult;
                }
                HullShellKind::HoneycombCellDeck => {
                    alloys_milli += 3_600 * mass_scale;
                    composites_milli += 2_600 * mass_scale;
                    labor_h += 22 * isqrt_i128(mass_scale * 4) * cell_labor_mult;
                }
                HullShellKind::ArmoredCitadelVault => {
                    alloys_milli += 4_200 * mass_scale;
                    armor_milli += 4_800 * mass_scale;
                    labor_h += 26 * isqrt_i128(mass_scale * 4) * cell_labor_mult;
                }
                HullShellKind::ExteriorApertureBay => {
                    alloys_milli += 2_800 * mass_scale;
                    armor_milli += 2_000 * mass_scale;
                    labor_h += 16 * isqrt_i128(mass_scale * 4) * cell_labor_mult;
                }
                HullShellKind::SternNozzleBay => {
                    alloys_milli += 3_400 * mass_scale;
                    composites_milli += 2_200 * mass_scale;
                    labor_h += 20 * isqrt_i128(mass_scale * 4) * cell_labor_mult;
                }
            }
        }
        if let Some(fo) = cell.fitout {
            let (al, ar, co, sc, en, cg, lh) = fitout_bom_weights(fo);
            alloys_milli += al * mass_scale;
            armor_milli += ar * mass_scale;
            composites_milli += co * mass_scale;
            sc_milli += sc * mass_scale;
            energy_milli += en * mass_scale;
            consumer_milli += cg * mass_scale;
            labor_h += lh * isqrt_i128(mass_scale * 4) * cell_labor_mult;
        }
    }

    if matches!(
        layout.keel_material,
        KeelMaterialTier::CarbonNanoKeel | KeelMaterialTier::InertialGravityMesh
    ) {
        composites_milli = (composites_milli * 13_500) / 10_000;
    }
    if layout.keel_material == KeelMaterialTier::InertialGravityMesh {
        sc_milli += 4_500 * mass_scale;
    }
    alloys_milli = (alloys_milli * girder_alloy_bp) / 10_000;

    // Square-Cube Hull-to-Volume Structural Economy:
    // Hull plating/bulkheads scale as surface area L^2 while enclosed internal capacity scales as volume L^3,
    // making larger ships strictly more material-efficient per unit combat/cargo output!
    let hull_economy_cost_bp: i128 = match layout.chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 8_200,
        BlockChassisTier::Capital => 6_600,
        BlockChassisTier::Titan => 5_200,
    };

    let scale_q = |raw: i128| -> Milli {
        let v = (((((raw * proc_cost_bp) / 10_000) * keel_mat_cost_bp) / 10_000)
            * hull_economy_cost_bp)
            / 10_000;
        Milli(v.clamp(1_000, i64::MAX as i128) as i64)
    };

    let mut bom = BTreeMap::new();
    let al_q = scale_q(alloys_milli);
    let ar_q = scale_q(armor_milli);
    let co_q = scale_q(composites_milli);
    let sc_q = scale_q(sc_milli);
    let en_q = scale_q(energy_milli);
    bom.insert("alloys".into(), al_q);
    bom.insert("armor_plate".into(), ar_q);
    bom.insert("composites".into(), co_q);
    bom.insert("superconductors".into(), sc_q);
    bom.insert("energy".into(), en_q);
    if consumer_milli > 0 {
        bom.insert("consumer_goods".into(), scale_q(consumer_milli));
    }

    let final_labor = ((labor_h * proc_cost_bp) / 10_000).clamp(60, 4_000_000) as u32;
    let cg_raw = bom
        .get("consumer_goods")
        .map(|m| m.raw() as i128)
        .unwrap_or(0);
    let bom_cost_raw: i128 = (al_q.raw() as i128) * 5
        + (ar_q.raw() as i128) * 8
        + (co_q.raw() as i128) * 7
        + (sc_q.raw() as i128) * 14
        + (en_q.raw() as i128) * 2
        + cg_raw * 4;
    let labor_cost_raw: i128 = (final_labor as i128) * 16;
    let estimated_cost = Milli((bom_cost_raw + labor_cost_raw).clamp(50_000, i64::MAX as i128) as i64);

    (bom, final_labor, estimated_cost)
}

/// Per-cell Layer 2 `FitOut` BOM weights `(alloys, armor, composites, superconductors, energy, consumer_goods, labor)`.
/// Notice these represent only the ~10%–18% interior outfit portion (while hull frame + bay shell carry the slow structure).
pub fn fitout_bom_weights(fo: FitOutKind) -> (i128, i128, i128, i128, i128, i128, i128) {
    match fo {
        FitOutKind::BulkCargoRacks => (900, 0, 1_400, 0, 200, 0, 3),
        FitOutKind::ShipboardArmsFactory => (2_800, 400, 1_600, 1_800, 1_200, 0, 8),
        FitOutKind::ShipboardComponentWorkshop => (3_100, 500, 2_100, 2_800, 1_500, 0, 11),
        FitOutKind::StarCommercialPromenade => (800, 0, 1_800, 400, 600, 2_400, 6),
        FitOutKind::AssaultShuttleHangar => (2_200, 800, 1_800, 900, 800, 0, 7),
        FitOutKind::HeavyOreSolarRefinery => (2_600, 400, 1_500, 1_600, 1_000, 0, 8),
        FitOutKind::CivilianHabitatCity => (700, 0, 1_900, 300, 700, 2_200, 5),
        FitOutKind::HeavyMarineBarracks => (1_600, 1_400, 1_000, 400, 500, 600, 6),
        FitOutKind::FireControlSupercomputer => (800, 200, 1_500, 3_200, 1_200, 0, 9),
        FitOutKind::FieldHospitalBioLab => (900, 0, 1_800, 1_100, 800, 1_600, 7),
        FitOutKind::FusionReactorCore => (3_200, 1_200, 1_400, 3_600, 2_800, 0, 11),
        FitOutKind::ArmoredCommandBridge => (1_800, 1_800, 1_400, 2_200, 800, 0, 8),
        FitOutKind::HeavyTurretOrSpinalMount => (3_400, 1_600, 1_200, 2_400, 1_000, 0, 9),
        FitOutKind::PointDefenseArray => (1_800, 600, 1_000, 1_400, 600, 0, 6),
        FitOutKind::ThermalRadiatorWing => (1_200, 0, 2_400, 1_100, 400, 0, 5),
        FitOutKind::MagneticTorchEngine => (3_000, 600, 2_000, 3_200, 2_200, 0, 10),
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_customer_valuation_quotes(
    chassis: BlockChassisTier,
    dynamic_class_name: &str,
    estimated_cost: Milli,
    duty_cycle_bp: u32,
    total_weapon_cells: i128,
    cargo_cap_milli: i64,
    population_capacity_persons: i64,
    commercial_income_milli: i64,
    underway_ammo_repair_bp: u32,
    habitat_heat_discomfort_bp: i128,
    habitat_heating_bonus_bp: i128,
    launch_safe: bool,
    frontline: &ScenarioSimReport,
    boarding: &ScenarioSimReport,
    escape: &ScenarioSimReport,
) -> CustomerValuationQuotes {
    let mass_scale = chassis.mass_scale();
    let cell_scale_bp = ((chassis.cell_count() as i128) * 10_000) / 6;
    // Independent physical-capability valuation anchor (NEVER proportional to bloated gun BOM!):
    // Reflects both monopoly drydock scarcity AND the real cross-scale physics breakthrough surplus,
    // so larger ships yield monotonically higher shipyard profit margins while still delivering
    // monotonically higher buyer performance-per-credit!
    let monopoly_tier_mult_bp: i128 = match chassis {
        BlockChassisTier::Small => 12_800,
        BlockChassisTier::Medium => 17_500,
        BlockChassisTier::Capital => 21_500,
        BlockChassisTier::Titan => 26_500,
    };
    let unsafe_mult_bp: i128 = if launch_safe { 10_000 } else { 4_500 };

    // Anti-exploit brownout / unpowered gun penalty:
    // Buyers inspect real 6-round sustained duty cycle and penalize dead-weight unpowered guns!
    let unpowered_gun_waste_pen_bp: i128 = if total_weapon_cells > 0 && duty_cycle_bp < 7_000 {
        ((7_000 - duty_cycle_bp as i128) * 65) / 100
    } else {
        0
    };

    let build_cost_raw = estimated_cost.raw().max(1_000) as i128;

    // 1. Admiralty / Imperial Navy Valuation (`navy_quote`)
    let navy_perf_bp = ((frontline.score_bp as i128) * 58
        + (boarding.score_bp as i128) * 24
        + (escape.score_bp as i128) * 18)
        / 100
        + (underway_ammo_repair_bp as i128) / 5
        - unpowered_gun_waste_pen_bp;
    let navy_rating_bp = navy_perf_bp.clamp(500, 14_500) as u32;
    // Value is anchored to independent physical capability benchmark (NOT proportional to bloated gun BOM cost!)
    let navy_cap_anchor_raw =
        (((420_000 * mass_scale * cell_scale_bp) / 10_000) * monopoly_tier_mult_bp) / 10_000;
    let navy_wtp_raw = (((navy_cap_anchor_raw * (navy_rating_bp as i128)) / 6_200)
        * unsafe_mult_bp)
        / 10_000;
    let navy_wtp = Milli(navy_wtp_raw.clamp(10_000, i64::MAX as i128) as i64);
    let navy_margin_bp = (((navy_wtp.raw() as i128 - build_cost_raw) * 10_000) / build_cost_raw)
        .clamp(-9_500, 35_000) as i32;
    let mut navy_reasons = Vec::new();
    navy_reasons.push(format!(
        "正面主力交火评分 {}.{}% · 侧舷反跳帮评分 {}.{}%",
        frontline.score_bp / 100,
        (frontline.score_bp % 100) / 10,
        boarding.score_bp / 100,
        (boarding.score_bp % 100) / 10
    ));
    if unpowered_gun_waste_pen_bp > 0 {
        navy_reasons.push(format!(
            "扣减虚高无电火炮溢价 (-{}.{}%)：持续供电/散热占空比仅 {}.{}%",
            unpowered_gun_waste_pen_bp / 100,
            (unpowered_gun_waste_pen_bp % 100) / 10,
            duty_cycle_bp / 100,
            (duty_cycle_bp % 100) / 10
        ));
    }
    if underway_ammo_repair_bp > 0 {
        navy_reasons.push(format!(
            "随舰兵工自造弹药备件增益 +{}.{}%",
            underway_ammo_repair_bp / 100,
            (underway_ammo_repair_bp % 100) / 10
        ));
    }

    // 2. Interstellar Merchant Consortium Valuation (`merchant_quote`)
    let cargo_score_bp = ((cargo_cap_milli as i128 * 3_200) / (280_000 * mass_scale).max(1)
        + (commercial_income_milli as i128 * 2_400) / (150_000 * mass_scale).max(1))
    .clamp(0, 7_200);
    let merch_perf_bp = (cargo_score_bp * 50
        + (escape.score_bp as i128) * 28
        + (boarding.score_bp as i128) * 22)
        / 100
        - unpowered_gun_waste_pen_bp / 2
        - habitat_heat_discomfort_bp / 3;
    let merch_rating_bp = merch_perf_bp.clamp(400, 14_500) as u32;
    let merch_anchor_raw =
        (((400_000 * mass_scale * cell_scale_bp) / 10_000) * monopoly_tier_mult_bp) / 10_000;
    let merch_wtp_raw = (((merch_anchor_raw * (merch_rating_bp as i128)) / 5_800)
        * unsafe_mult_bp)
        / 10_000;
    let merch_wtp = Milli(merch_wtp_raw.clamp(10_000, i64::MAX as i128) as i64);
    let merch_margin_bp = (((merch_wtp.raw() as i128 - build_cost_raw) * 10_000) / build_cost_raw)
        .clamp(-9_500, 35_000) as i32;
    let mut merch_reasons = Vec::new();
    merch_reasons.push(format!(
        "有效远洋货舱 {} 吨 · 巨兽逃逸货物保全率 {}.{}%",
        cargo_cap_milli / 1_000,
        escape.survival_bp / 100,
        (escape.survival_bp % 100) / 10
    ));
    if commercial_income_milli > 0 {
        merch_reasons.push(format!(
            "星际商业街靠港创收 +{} Cr/港次",
            commercial_income_milli / 1_000
        ));
    }
    if unpowered_gun_waste_pen_bp > 0 {
        merch_reasons.push("无效无电炮塔挤占货舱净空并拖累满载逃逸航速，商团大幅压价".into());
    }

    // 3. Chartered Merchant-Noble & Colony Voyager Guild Valuation (`voyager_quote`)
    let pop_ref = (chassis.habitat_persons_per_cell() * 3).max(1) as i128;
    let pax_score_bp =
        ((population_capacity_persons as i128 * 5_600) / pop_ref).clamp(0, 7_600);
    let voy_perf_bp = (pax_score_bp * 42
        + (boarding.score_bp as i128) * 30
        + (escape.score_bp as i128) * 28)
        / 100
        + habitat_heating_bonus_bp / 2
        - habitat_heat_discomfort_bp
        - unpowered_gun_waste_pen_bp / 2;
    let voy_rating_bp = voy_perf_bp.clamp(400, 14_500) as u32;
    let voy_anchor_raw =
        (((415_000 * mass_scale * cell_scale_bp) / 10_000) * monopoly_tier_mult_bp) / 10_000;
    let voy_wtp_raw =
        (((voy_anchor_raw * (voy_rating_bp as i128)) / 5_800) * unsafe_mult_bp) / 10_000;
    let voy_wtp = Milli(voy_wtp_raw.clamp(10_000, i64::MAX as i128) as i64);
    let voy_margin_bp = (((voy_wtp.raw() as i128 - build_cost_raw) * 10_000) / build_cost_raw)
        .clamp(-9_500, 35_000) as i32;
    let mut voy_reasons = Vec::new();
    voy_reasons.push(format!(
        "可承载舰城总人口 {} 人 · 跳帮与失压乘员存活率 {}.{}%",
        population_capacity_persons,
        boarding.survival_bp / 100,
        (boarding.survival_bp % 100) / 10
    ));
    if habitat_heat_discomfort_bp > 0 {
        voy_reasons.push("反应堆紧贴居住社区引发高温不适，世家与移民团扣减宜居溢价".into());
    } else if habitat_heating_bonus_bp > 0 {
        voy_reasons.push("缓冲舱余热供暖提升深空宜居度，获远洋客运溢价".into());
    }

    CustomerValuationQuotes {
        navy_quote: BuyerQuoteBreakdown {
            buyer_id: "imperial_admiralty".into(),
            buyer_name_zh: "帝国海军部".into(),
            willingness_to_pay: navy_wtp,
            estimated_build_cost: estimated_cost,
            projected_margin_bp: navy_margin_bp,
            rating_bp: navy_rating_bp,
            verdict_zh: format!("定名评估：「{dynamic_class_name}」舰队作战价值"),
            reasons: navy_reasons,
        },
        merchant_quote: BuyerQuoteBreakdown {
            buyer_id: "merchant_consortium".into(),
            buyer_name_zh: "星际远洋贸易财团".into(),
            willingness_to_pay: merch_wtp,
            estimated_build_cost: estimated_cost,
            projected_margin_bp: merch_margin_bp,
            rating_bp: merch_rating_bp,
            verdict_zh: format!("定名评估：「{dynamic_class_name}」干线货运与商业价值"),
            reasons: merch_reasons,
        },
        voyager_quote: BuyerQuoteBreakdown {
            buyer_id: "chartered_voyager_houses".into(),
            buyer_name_zh: "行商世家与远洋移民船团".into(),
            willingness_to_pay: voy_wtp,
            estimated_build_cost: estimated_cost,
            projected_margin_bp: voy_margin_bp,
            rating_bp: voy_rating_bp,
            verdict_zh: format!("定名评估：「{dynamic_class_name}」移动舰城与武装远航价值"),
            reasons: voy_reasons,
        },
    }
}

// ============================= 9. Authoritative Commands & Live Ship FitOut Resolution =============================

/// Resolve the live `MacroBlockLayout` and `MacroBlockEvaluation` for an existing `ShipInstance`
/// (combining `AssetRegistry::ship_block_layouts` / blueprint `block_layout` + `AssetRegistry::ship_fitouts`).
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
    if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
        if !overrides.is_empty() {
            for (&cell_id, &new_fo) in overrides {
                for blk in &mut layout.blocks {
                    if blk
                        .covered_cells(layout.chassis)
                        .is_ok_and(|cov| cov.contains(&cell_id))
                    {
                        blk.fitout = Some(new_fo);
                    }
                }
            }
            let corp = world.corps.get(&bp.owner_corp);
            let eval = evaluate_macro_block_layout(corp, &layout);
            return Some((layout, eval));
        }
    }
    // --- [p3-blindbox-century] Fast-path: reuse blueprint's precomputed `block_eval` when no per-ship fitout override exists ---
    if let Some(ref cached_eval) = bp.block_eval {
        return Some((layout, cached_eval.clone()));
    }
    let corp = world.corps.get(&bp.owner_corp);
    let eval = evaluate_macro_block_layout(corp, &layout);
    Some((layout, eval))
}

/// Authoritative handler for `SeatCommand::DesignMacroBlockBlueprint`.
/// Creates or updates a `BlueprintV2` from a `MacroBlockLayout`, populating `BlueprintV2.specs`
/// 100% from `evaluate_macro_block_layout`!
pub fn design_macro_block_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    name: String,
    layout: MacroBlockLayout,
    blueprint_id: Option<String>,
) -> Result<String, CoreError> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("积木舰船蓝图名称不能为空".into()));
    }

    let eval = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        evaluate_macro_block_layout(Some(corp), &layout)
    };

    if !eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(format!(
            "积木蓝图硬物理校验未通过：{}",
            eval.synthesized_specs.validation_errors.join("；")
        )));
    }

    let synth_slots: Vec<BlueprintSlotInstallV2> = crate::v2::corp_industry::synthesize_slots_for_role(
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
/// Evaluates the 3-domain multi-deck layout strictly in Rust, synthesizes backward-compatible `BlueprintV2`
/// stats & projected macro layout, and stores the authoritative `DeckLayout` in `AssetRegistry::blueprint_deck_layouts`.
pub fn design_multi_deck_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    name: String,
    deck_layout: crate::v2::ship::DeckLayout,
    blueprint_id: Option<String>,
) -> Result<String, CoreError> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("多甲板舰船蓝图名称不能为空".into()));
    }
    if deck_layout.alien.is_some() {
        return Err(CoreError::InvalidAction(
            "人类造船巨企禁止提交或伪造非人异族/生物舰体拓扑结构".into(),
        ));
    }
    let deck_eval = crate::v2::ship::evaluate_deck_layout(&deck_layout);
    if !deck_eval.valid {
        return Err(CoreError::InvalidAction(format!(
            "多甲板蓝图物理校验未通过：{}",
            deck_eval.violations.join("；")
        )));
    }

    let proj_legacy = crate::v2::ship::project_deck_to_legacy_macro_layout(&deck_layout);
    let legacy_eval = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        evaluate_macro_block_layout(Some(corp), &proj_legacy)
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
    specs.kinetic_resist_bp = deck_eval.surface_summary.kinetic_resist_bp as u32;
    specs.thermal_resist_bp = deck_eval.surface_summary.thermal_resist_bp as u32;
    specs.evasion_bp = (specs.evasion_bp + deck_eval.surface_summary.stealth_evasion_bonus_bp as u32)
        .min(6_500);
    specs.delta_v_milli = deck_eval.delta_v_milli;
    specs.cargo_cap_milli = deck_eval.cargo_capacity_milli;
    specs.crew_nominal = deck_eval.watch_crew_nominal;
    specs.crew_min = (deck_eval.watch_crew_nominal / 2).max(1_000);
    specs.estimated_cost = Milli(deck_eval.estimated_cost_milli);
    specs.labor_hours = deck_eval.build_labor_hours.clamp(1_200, u32::MAX as i64) as u32;

    let synth_slots: Vec<BlueprintSlotInstallV2> = crate::v2::corp_industry::synthesize_slots_for_role(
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
        crate::v2::ship::chassis_deck_count(deck_eval.chassis),
        deck_eval.surface_summary.armored_faces_count,
        deck_eval.max_section_util_bp / 100,
        (deck_eval.max_section_util_bp % 100) / 10
    ))
}

/// Resolve authoritative module-driven `ShipCapabilities` for any live `ShipInstance`.
/// LEGO macro-block ships derive every capability directly from installed `FitOutKind` & locked `HullShell`;
/// legacy day-0 starter hulls cleanly derive equivalent capabilities from their frozen `specs`.
pub fn resolve_ship_capabilities(
    world: &WorldV2,
    ship: &crate::v2::types::ShipInstance,
) -> ShipCapabilities {
    if let Some((_, eval)) = resolve_ship_macro_state(world, &ship.id) {
        if !eval.capabilities.role_tags_zh.is_empty() || eval.capabilities.skeleton_immutable {
            return eval.capabilities;
        }
    }
    let can_fight =
        crate::v2::military::is_warship(ship.specs.hull_class) || ship.specs.firepower_milli >= 8_000;
    let can_board = world
        .assets
        .ship_cohorts
        .get(&ship.id)
        .is_some_and(|cs| {
            cs.iter()
                .any(|c| c.role == crate::v2::ship_cohorts::ShipCohortRole::Marine && c.persons > 0)
        });
    let can_haul =
        ship.specs.cargo_cap_milli > 0 || ship.specs.hull_class == HullClass::Freighter;
    let can_mine =
        ship.specs.mining_yield_bp > 0 || ship.specs.hull_class == HullClass::Mining;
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
/// - `OpenMegaBay` cells ("大肚子"巨舱) swap into `BulkCargoRacks` + `StarCommercialPromenade`.
/// - `HoneycombCellDeck` cells swap into `CivilianHabitatCity` (preserving 1 `HeavyMarineBarracks` if >= 2 cells).
/// - All `ArmoredCitadelVault`, `ExteriorApertureBay` weapons/radiators, `SternNozzleBay` engines, and `keel_material` remain intact!
pub fn refit_existing_ship_to_voyager_interior(
    world: &mut WorldV2,
    ship_id: &str,
) -> Result<(String, String), CoreError> {
    let (base_layout, prev_eval) = resolve_ship_macro_state(world, ship_id).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "舰船 `{ship_id}` 缺少积木骨架档案，无法原地重装修为行商旗舰"
        ))
    })?;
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
                if let Ok(cov) = blk.covered_cells(next_layout.chassis) {
                    for cid in cov {
                        new_fitout_map.insert(cid, target_fo);
                    }
                }
            }
            HullShellKind::HoneycombCellDeck => {
                // Keep 1 marine barracks when >= 2 honeycomb blocks exist so the Noble House brings private marines!
                let target_fo = if honeycomb_total >= 2 && honeycomb_idx == honeycomb_total - 1 {
                    FitOutKind::HeavyMarineBarracks
                } else {
                    FitOutKind::CivilianHabitatCity
                };
                honeycomb_idx += 1;
                blk.fitout = Some(target_fo);
                if let Ok(cov) = blk.covered_cells(next_layout.chassis) {
                    for cid in cov {
                        new_fitout_map.insert(cid, target_fo);
                    }
                }
            }
            // Locked skeleton core/weapons/engines stay untouched!
            HullShellKind::ArmoredCitadelVault
            | HullShellKind::ExteriorApertureBay
            | HullShellKind::SternNozzleBay => {}
        }
    }

    let next_eval = evaluate_macro_block_layout(None, &next_layout);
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
            ((sh.hp_milli as i128 * 10_000) / (sh.specs.max_hp_milli.max(1) as i128))
                .clamp(1_000, 10_000);
        sh.specs = new_specs;
        sh.hp_milli = ((sh.specs.max_hp_milli as i128 * hp_ratio_bp) / 10_000) as i64;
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
        if let Ok(updated_deck) =
            crate::v2::ship::validate_deck_interior_refit_delta(&rt.layout, &new_fitout_map)
        {
            rt.layout = updated_deck;
            crate::v2::ship::recompute_end_of_round_systems(rt);
        }
    }
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    Ok((old_class, new_class))
}

/// Authoritative handler for `SeatCommand::RefitShipInteriorFitOut`.
/// Swaps Layer 2 `FitOutKind` packages on an existing docked ship WITHOUT rebuilding Layer 1 `HullShell`,
/// costing only 5%–15% of hull build cost/time and strictly conserving SFC ledger invariants!
pub fn refit_ship_interior_fitout(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    cell_fitouts: &BTreeMap<u8, FitOutKind>,
) -> Result<String, CoreError> {
    if cell_fitouts.is_empty() {
        return Err(CoreError::InvalidAction("请至少指定 1 个要更换内部装修用途的舱格".into()));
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

    let mut next_layout = base_layout.clone();
    let mut changed_blocks = BTreeSet::new();
    let mut changed_target_fitouts = Vec::new();

    for (&cell_id, &new_fo) in cell_fitouts {
        if !new_fo.is_chassis_compatible(base_layout.chassis) {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 不可安装「{}」：该重型精密车间仅限大型主力船壳 (Capital · 12格) 与泰坦船壳 (Titan · 16格) 安装，当前为 {:?}",
                new_fo.label_zh(),
                base_layout.chassis
            )));
        }
        let Some((b_idx, blk)) = next_layout
            .blocks
            .iter_mut()
            .enumerate()
            .find(|(_, b)| {
                b.covered_cells(base_layout.chassis)
                    .is_ok_and(|cov| cov.contains(&cell_id))
            })
        else {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 为无毛坯骨架走廊，不可在不焊毛坯舱的情况下直接安装内部装修"
            )));
        };
        if !new_fo.is_compatible_with(blk.shell) {
            return Err(CoreError::InvalidAction(format!(
                "舱格 #{cell_id} 的现有毛坯「{}」无法兼容内部装修「{}」（不拆毛坯不可跨结构强装）",
                blk.shell.label_zh(),
                new_fo.label_zh()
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
        return Err(CoreError::InvalidAction("所选舱格已是目标内部装修用途，无需改装".into()));
    }

    let next_eval = {
        let corp = world.corps.get(corp_id);
        evaluate_macro_block_layout(corp, &next_layout)
    };
    if !next_eval.synthesized_specs.valid {
        return Err(CoreError::InvalidAction(format!(
            "重装修后物理/龙骨应力校验未通过：{}",
            next_eval.synthesized_specs.validation_errors.join("；")
        )));
    }

    // Fast 5%–15% interior refit cost & JIT material demand (proportional to changed blocks!)
    let total_blocks = next_layout.blocks.len().max(1) as i64;
    let changed_cnt = changed_blocks.len() as i64;
    // Refit ratio strictly bounded inside 5%..=15% (500..=1500 bp) of full hull cost & time!
    let refit_ratio_bp = (450 + (changed_cnt * 1_050) / total_blocks).clamp(500, 1_500);

    let mut refit_demands: BTreeMap<String, Milli> = BTreeMap::new();
    for (res, &full_qty) in &next_eval.synthesized_specs.material_bom {
        let q = full_qty.mul_bp_floor(refit_ratio_bp).max(Milli(500));
        refit_demands.insert(res.clone(), q);
    }

    // --- [p4a-workshop-voyager] Consume matching onboard `shipboard_component_stock` first to offset refit BOM ---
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
    let labor_wage_fee = next_eval
        .synthesized_specs
        .estimated_cost
        .mul_bp_floor(refit_ratio_bp / 3)
        .max(Milli::from_int(15));
    let total_corp_outlay_est = est_jit_mat_cost + labor_wage_fee;

    // Pre-check balances BEFORE any ledger transfer or JIT procurement!
    let corp_acc = AccountId::Corp(corp_id.to_string());
    match &ship_owner {
        OwnerId::Polity(pid) => {
            // Imperial naval interior refit: Crown pays Corp a +28% turnkey refit fee first
            let crown_fee = total_corp_outlay_est.mul_bp(12_800);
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
            let house_fee = total_corp_outlay_est.mul_bp(12_800);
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
            let eco_fee = total_corp_outlay_est.mul_bp(12_800);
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

    // 1. Procure remaining fast fit-out materials JIT (skipped completely when 100% covered by onboard component stock!)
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
    // 2. Pay dockyard interior fit-out technicians (`Corp -> Households`)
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

    // 3. Commit updated FitOut map, MacroBlockLayout, MacroBlockEvaluation, and live ShipInstance specs!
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
            ((sh.hp_milli as i128 * 10_000) / (sh.specs.max_hp_milli.max(1) as i128)).clamp(1_000, 10_000);
        sh.specs = new_specs;
        sh.hp_milli = ((sh.specs.max_hp_milli as i128 * hp_ratio_bp) / 10_000) as i64;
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
    // --- [p3-blindbox-century] Immediately re-sync onboard Space-City firms after in-port interior refit ---
    crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
    // --- [ship-intel] Wartime refit deception: mark rival SpaceBay intel stale upon interior refit! ---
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

// ============================= 10. Live Preview Catalog Payload for Web UI =============================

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

pub fn preview_ship_macro_layout(
    corp: Option<&CorpState>,
    layout: MacroBlockLayout,
    apply_fix_index: Option<usize>,
) -> ShipLayoutPreviewResponse {
    let working_layout = if let Some(fix_idx) = apply_fix_index {
        let initial_eval = evaluate_macro_block_layout(corp, &layout);
        if let Some(sug) = initial_eval.structural.fix_suggestions.get(fix_idx) {
            apply_structural_fix_suggestion(&layout, sug)
        } else {
            layout
        }
    } else {
        layout
    };
    let evaluation = evaluate_macro_block_layout(corp, &working_layout);
    let cell_catalog = chassis_cell_catalog(working_layout.chassis);
    let shell_catalog = HullShellKind::ALL
        .iter()
        .map(|&s| ShellCatalogView {
            kind: s,
            label_zh: s.label_zh().to_string(),
            summary_zh: s.summary_zh().to_string(),
            stiffness: s.shear_stiffness_units() as i64,
            default_fitout: FitOutKind::default_for_shell(s),
        })
        .collect();
    let fitout_catalog = FitOutKind::ALL
        .iter()
        .map(|&f| {
            let (eq_dry, pay_m) = f.equip_and_payload_mass_units();
            FitOutCatalogView {
                kind: f,
                label_zh: f.label_zh().to_string(),
                compatible_shells: f.compatible_shells().to_vec(),
                allowed_chassis: f.allowed_chassis_tiers().to_vec(),
                restrict_capital_titan_only: f == FitOutKind::ShipboardComponentWorkshop,
                power_draw_unit_milli: f.base_power_draw_unit_milli(),
                heat_gen_unit_milli: f.base_heat_gen_unit_milli(),
                industrial_dry_mass_units: eq_dry as i64,
                payload_mass_units: pay_m as i64,
                daily_component_fab_milli_capital: f
                    .daily_component_fab_base_milli(BlockChassisTier::Capital),
                daily_component_fab_milli_titan: f
                    .daily_component_fab_base_milli(BlockChassisTier::Titan),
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

// ============================= 10B. In-Port Interior FitOut Refit Auto-Calculator (Lord & Corp) =============================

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

/// Synthesize a shell-compatible Layer-2 `FitOutKind` map strictly preserving every locked Layer-1 `HullShell`
/// as well as core Command Bridge / Fusion Reactor / Stern Torch propulsion blocks!
pub fn synthesize_interior_refit_preset_for_layout(
    layout: &MacroBlockLayout,
    preset_id: &str,
) -> BTreeMap<u8, FitOutKind> {
    let mut out = BTreeMap::new();
    let mut open_idx = 0usize;
    let mut honey_idx = 0usize;
    let mut ext_idx = 0usize;

    for blk in &layout.blocks {
        // Keep core bridge, fusion cores, and stern propulsion intact so ship never breaks validity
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
        let target_fo = match (preset_id, blk.shell) {
            ("boarding_carrier", HullShellKind::OpenMegaBay) => {
                open_idx += 1;
                if open_idx % 2 == 1 {
                    FitOutKind::AssaultShuttleHangar
                } else {
                    FitOutKind::ShipboardArmsFactory
                }
            }
            ("boarding_carrier", HullShellKind::HoneycombCellDeck) => {
                honey_idx += 1;
                if honey_idx == 2 {
                    FitOutKind::FieldHospitalBioLab
                } else {
                    FitOutKind::HeavyMarineBarracks
                }
            }
            ("boarding_carrier", HullShellKind::ExteriorApertureBay) => {
                ext_idx += 1;
                if ext_idx == 1 {
                    FitOutKind::ThermalRadiatorWing
                } else {
                    FitOutKind::PointDefenseArray
                }
            }

            ("armed_merchant", HullShellKind::OpenMegaBay) => {
                open_idx += 1;
                if open_idx % 2 == 1 {
                    FitOutKind::BulkCargoRacks
                } else {
                    FitOutKind::StarCommercialPromenade
                }
            }
            ("armed_merchant", HullShellKind::HoneycombCellDeck) => {
                honey_idx += 1;
                if honey_idx == 2 {
                    FitOutKind::HeavyMarineBarracks
                } else {
                    FitOutKind::CivilianHabitatCity
                }
            }
            ("armed_merchant", HullShellKind::ExteriorApertureBay) => {
                ext_idx += 1;
                if ext_idx == 1 {
                    FitOutKind::ThermalRadiatorWing
                } else {
                    FitOutKind::PointDefenseArray
                }
            }

            ("dreadnought", HullShellKind::OpenMegaBay) => FitOutKind::ShipboardArmsFactory,
            ("dreadnought", HullShellKind::HoneycombCellDeck) => {
                honey_idx += 1;
                if honey_idx == 1 {
                    FitOutKind::FireControlSupercomputer
                } else {
                    FitOutKind::HeavyMarineBarracks
                }
            }
            ("dreadnought", HullShellKind::ExteriorApertureBay) => {
                ext_idx += 1;
                if ext_idx == 2 {
                    FitOutKind::ThermalRadiatorWing
                } else if ext_idx == 3 {
                    FitOutKind::PointDefenseArray
                } else {
                    FitOutKind::HeavyTurretOrSpinalMount
                }
            }

            ("anti_swarm_thermal", HullShellKind::OpenMegaBay) => FitOutKind::ShipboardArmsFactory,
            ("anti_swarm_thermal", HullShellKind::HoneycombCellDeck) => {
                honey_idx += 1;
                if honey_idx == 1 {
                    FitOutKind::FireControlSupercomputer
                } else {
                    FitOutKind::FieldHospitalBioLab
                }
            }
            ("anti_swarm_thermal", HullShellKind::ExteriorApertureBay) => {
                ext_idx += 1;
                if ext_idx % 3 == 1 {
                    FitOutKind::HeavyTurretOrSpinalMount
                } else if ext_idx % 3 == 2 {
                    FitOutKind::ThermalRadiatorWing
                } else {
                    FitOutKind::PointDefenseArray
                }
            }

            ("industrial_ark", HullShellKind::OpenMegaBay) => {
                open_idx += 1;
                if open_idx == 1
                    && FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible(layout.chassis)
                {
                    FitOutKind::ShipboardComponentWorkshop
                } else if open_idx % 2 == 0 {
                    FitOutKind::StarCommercialPromenade
                } else {
                    FitOutKind::HeavyOreSolarRefinery
                }
            }
            ("industrial_ark", HullShellKind::HoneycombCellDeck) => FitOutKind::CivilianHabitatCity,
            ("industrial_ark", HullShellKind::ExteriorApertureBay) => {
                ext_idx += 1;
                if ext_idx == 1 {
                    FitOutKind::ThermalRadiatorWing
                } else {
                    FitOutKind::PointDefenseArray
                }
            }
            _ => continue,
        };

        if target_fo.is_compatible_with(blk.shell)
            && target_fo.is_chassis_compatible(layout.chassis)
            && blk.fitout != Some(target_fo)
        {
            out.insert(blk.anchor_cell, target_fo);
        }
    }
    out
}

/// Pure read-only Rust auto-calculator for `POST /api/v2/ship_refit.preview` (works for BOTH Lord & Corp!).
pub fn preview_ship_interior_refit(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
    custom_cell_fitouts: Option<&BTreeMap<u8, FitOutKind>>,
    preset_id: Option<&str>,
) -> ShipInteriorRefitPreviewResponse {
    let err_resp = |msg: String| ShipInteriorRefitPreviewResponse {
        ok: false,
        error_zh: Some(msg),
        ship_id: ship_id.to_string(),
        ship_name: ship_id.to_string(),
        is_rolling_zone_non_keel: true,
        refit_mode_label_zh: "非龙骨局部轮流改装".into(),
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
        return err_resp(format!("「{}」非积木毛坯×内饰架构舰船，无法进行模块化内舱重装", sh.name));
    };

    let mut target_map = if let Some(pid) = preset_id {
        synthesize_interior_refit_preset_for_layout(&base_layout, pid)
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
    let mut changed_fitouts = Vec::new();
    let mut compat_errors = Vec::new();

    for (&cid, &fo) in &target_map {
        if !fo.is_chassis_compatible(base_layout.chassis) {
            compat_errors.push(format!("舱格 #{cid} 不可安装「{}」（需大型/泰坦船壳）", fo.label_zh()));
            continue;
        }
        if let Some((idx, blk)) = next_layout.blocks.iter_mut().enumerate().find(|(_, b)| {
            b.covered_cells(base_layout.chassis)
                .is_ok_and(|cov| cov.contains(&cid))
        }) {
            if !fo.is_compatible_with(blk.shell) {
                compat_errors.push(format!(
                    "舱格 #{cid} 毛坯「{}」不兼容「{}」",
                    blk.shell.label_zh(),
                    fo.label_zh()
                ));
                continue;
            }
            if blk.fitout != Some(fo) {
                blk.fitout = Some(fo);
                if changed_blocks.insert(idx) {
                    changed_fitouts.push(fo);
                }
                applied_map.insert(blk.anchor_cell, fo);
            }
        }
    }

    let next_eval = evaluate_macro_block_layout(world.corps.get(&corp_id), &next_layout);
    let total_blocks = next_layout.blocks.len().max(1) as u32;
    let changed_cnt = changed_blocks.len() as u32;
    let refit_ratio_bp = if changed_cnt == 0 {
        0
    } else {
        (450 + ((changed_cnt as i64) * 1_050) / (total_blocks as i64)).clamp(500, 1_500)
    };

    let mut refit_demands: BTreeMap<String, Milli> = BTreeMap::new();
    if changed_cnt > 0 {
        for (res, &full_qty) in &next_eval.synthesized_specs.material_bom {
            refit_demands.insert(res.clone(), full_qty.mul_bp_floor(refit_ratio_bp).max(Milli(500)));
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
        .unwrap_or_else(|_| next_eval.synthesized_specs.estimated_cost.mul_bp_floor(refit_ratio_bp))
    };

    // Estimate onboard shipboard-component credit savings read-only (zero state mutation!)
    let onboard_stock_qty = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|sc| sc.shipboard_component_stock.values().map(|&v| i64::from(v)).sum::<i64>())
        .unwrap_or(0);
    let onboard_saved_milli = if onboard_stock_qty > 0 && changed_cnt > 0 {
        baseline_mat_cost.mul_bp_floor((onboard_stock_qty.min(changed_cnt as i64) * 2_500).min(8_000))
    } else {
        Milli::ZERO
    };
    let est_mat_milli = (baseline_mat_cost - onboard_saved_milli).max(Milli::ZERO);
    let labor_fee_milli = if changed_cnt == 0 {
        Milli::ZERO
    } else {
        next_eval
            .synthesized_specs
            .estimated_cost
            .mul_bp_floor(refit_ratio_bp / 3)
            .max(Milli::from_int(15))
    };
    let corp_outlay = est_mat_milli + labor_fee_milli;

    let (payer_label, payer_balance, total_payer_price) = match &sh.owner {
        OwnerId::Polity(pid) => (
            "帝国国库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::Polity(pid.clone())),
            corp_outlay.mul_bp(12_800),
        ),
        OwnerId::NobleHouse(hid) => (
            "世家/行商金库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::NobleHouse(hid.clone())),
            corp_outlay.mul_bp(12_800),
        ),
        OwnerId::NpcEco(gid) => (
            "游商行会金库（含28%船厂快改承建费）".to_string(),
            world.ledger.balance(&AccountId::NpcEco(gid.clone())),
            corp_outlay.mul_bp(12_800),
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

    // Mask internal Corp raw cost breakdown for non-audit Lord seat (only total buyer price shown!)
    let show_internal_cost =
        matches!(seat, Seat::Corp { .. } | Seat::System) || world.charter.audit_right;

    ShipInteriorRefitPreviewResponse {
        ok: true,
        error_zh: None,
        ship_id: ship_id.to_string(),
        ship_name: sh.name.clone(),
        is_rolling_zone_non_keel: true,
        refit_mode_label_zh: "非龙骨局部轮流改装（不动毛坯 · 零干坞扣留）".into(),
        refit_mode_note_zh: "下水后毛坯骨架永久锁定，仅更换内部装修模块（耗新建 5%–15% 费用）；不抽离编队，船内商业租户照常营业（85%租金），相邻军事舱照常训练。".into(),
        changed_blocks: changed_cnt,
        total_blocks,
        refit_ratio_bp,
        est_material_cost_cr: if show_internal_cost { est_mat_milli.raw() / 1_000 } else { 0 },
        onboard_parts_saved_cr: onboard_saved_milli.raw() / 1_000,
        labor_fee_cr: if show_internal_cost { labor_fee_milli.raw() / 1_000 } else { 0 },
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

/// Project lightweight pre-calculated Interior Refit options onto `ViewShip` / `ViewCorpShip`
/// so both Web UI and `sc-cli` get instant zero-math one-click conversion decisions!
pub fn project_ship_interior_refit_summary(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Option<ViewShipInteriorRefitSummary> {
    let sh = world.assets.ships.get(ship_id)?;
    let (layout, prev_eval) = resolve_ship_macro_state(world, ship_id)?;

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
        _ => (false, Some("舰船航行途中，停泊友方星港后即可原地改舱".into())),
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
                .filter(|f| f.is_compatible_with(blk.shell) && f.is_chassis_compatible(layout.chassis))
                .map(|f| (f, f.label_zh().to_string()))
                .collect();
            ViewShipInteriorRefitBlock {
                anchor_cell: blk.anchor_cell,
                span_rows: blk.span_rows,
                span_cols: blk.span_cols,
                shell: blk.shell,
                shell_label_zh: blk.shell.label_zh().to_string(),
                current_fitout: blk.fitout,
                current_fitout_label_zh: blk
                    .fitout
                    .map(|f| f.label_zh().to_string())
                    .unwrap_or_else(|| "未装修".into()),
                locked_core,
                compatible_fitouts,
            }
        })
        .collect();

    let preset_defs = [
        ("boarding_carrier", "⚔ 跳帮突击母舰内饰", "突击登陆艇机库 + 重装陆战队兵营 + 战地医院"),
        ("armed_merchant", "🚢 远洋武装巨商内饰", "大宗货架 + 星际商业天街 + 居住社区 + 近防自卫"),
        ("dreadnought", "🛡 主力决战重炮内饰", "外舷重炮阵 + 超算火控 + 随舰军火厂"),
        ("anti_swarm_thermal", "🔥 抗虫热能清场内饰", "高占空比液滴散热翼 + 密集近防网 + 烧灼重炮"),
        ("industrial_ark", "🏭 移动工业舰城内饰", "随舰组件车间/精炼厂 + 商业天街 + 生态居住城"),
    ];

    let mut presets = Vec::new();
    let mut payer_label_zh = "帝国国库".to_string();
    for (pid, lbl, desc) in preset_defs {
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

    Some(ViewShipInteriorRefitSummary {
        ship_id: ship_id.to_string(),
        ship_name: sh.name.clone(),
        chassis: layout.chassis,
        can_refit_now,
        block_reason_zh,
        refit_mode_label_zh: "非龙骨局部轮流改装（不动毛坯 · 零干坞扣留）".into(),
        refit_mode_note_zh: "船壳毛坯骨架下水永久锁定，内部装修停港即可按需秒换（仅耗 5%–15% 费用，租户照常营业、军队照常训练）。".into(),
        payer_label_zh,
        current_class_name: prev_eval.dynamic_class_name,
        current_role_tags_zh: prev_eval.capabilities.role_tags_zh,
        blocks,
        presets,
    })
}

// ============================= 11. Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand, V2RulesConfig};

    #[test]
    fn capital_chassis_auto_classifies_armed_merchant_vs_liner_and_refits_in_port_without_rebuilding_shell() {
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

        // 1. Same Capital (4x3 = 12 cells) chassis configured with OpenMegaBay(BulkCargoRacks + Promenade) + defense guns:
        let merchant_layout = synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        let merchant_eval = evaluate_macro_block_layout(world.corps.get(&cid), &merchant_layout);
        assert!(
            merchant_eval.synthesized_specs.valid,
            "merchant layout must be valid: {:?}",
            merchant_eval.synthesized_specs.validation_errors
        );
        assert_eq!(merchant_eval.role_archetype, "armed_merchantman");
        assert_eq!(merchant_eval.dynamic_class_name, "巨型远洋武装商船");

        // 2. Same Capital (4x3 = 12 cells) chassis configured with HoneycombCellDeck(CivilianHabitatCity) + defense guns:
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
        // Merchant scores higher on merchant_quote; Liner scores higher on voyager_quote AND stiffer spine!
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

        // 3. Save merchant blueprint via DesignMacroBlockBlueprint, register a docked ship, and swap FitOut in port:
        //    StarCommercialPromenade (#5) + BulkCargoRacks (#3) -> AssaultShuttleHangar (#3) + ShipboardArmsFactory (#4) + ShipboardArmsFactory (#5)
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
        assert!(save_rec.ok, "DesignMacroBlockBlueprint failed: {}", save_rec.message);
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

        // War breaks out! Convert promenade (#5) & cargo bays (#4, #3) -> ShipboardArmsFactory + AssaultShuttleHangar
        // Note: #4 is on Spine (col=1) so heavy factory sits safely on Spine; #3 & #5 are exterior OpenMegaBays for shuttle hangars!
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
        assert!(refit_rec.ok, "RefitShipInteriorFitOut failed: {}", refit_rec.message);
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
        // Place heavy industrial factories (`ShipboardArmsFactory` & `HeavyOreSolarRefinery`) on outer Port/Starboard `OpenMegaBay`s
        let mut cracked_layout = synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        for blk in &mut cracked_layout.blocks {
            if blk.anchor_cell == 3 {
                // Outer Port (row=1, col=0) OpenMegaBay -> heavy arms factory!
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::ShipboardArmsFactory);
            }
            if blk.anchor_cell == 5 {
                // Outer Starboard (row=1, col=2) OpenMegaBay -> heavy ore refinery!
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::HeavyOreSolarRefinery);
            }
            if blk.anchor_cell == 7 {
                // Remove spine honeycomb so outer wings are unbraced!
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

        // Verify Option ① (Free Layout Swap / Honeycomb Bracing), Option ② (Reinforce Steel), Option ③ (Advanced Material)
        // Note: With BOTH wings overloaded (#3 and #5), let's test single outer factory crack too + all 3 fixes!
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

        // Also verify Option ② adds dry mass & lowers acceleration compared to Option ③ advanced material!
        let fix2_eval = evaluate_macro_block_layout(
            None,
            &apply_structural_fix_suggestion(&single_wing_crack, &sw_eval.structural.fix_suggestions[1]),
        );
        let fix3_eval = evaluate_macro_block_layout(
            None,
            &apply_structural_fix_suggestion(&single_wing_crack, &sw_eval.structural.fix_suggestions[2]),
        );
        assert!(fix2_eval.synthesized_specs.dry_mass_milli > fix3_eval.synthesized_specs.dry_mass_milli);
        assert!(fix2_eval.cruise_speed_milli < fix3_eval.cruise_speed_milli);
    }

    #[test]
    fn unpowered_gun_spam_scores_lower_than_balanced_and_larger_hulls_cruise_faster_with_lower_agility() {
        // 1. Compare balanced Capital dreadnought vs unpowered 8-gun spam Capital hull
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
                // 8 heavy turrets around perimeter, ZERO radiators, only 1 starved reactor!
                b(0, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(3, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(4, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(5, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(6, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(7, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(9, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(10, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(11, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
            ],
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: "proc_standard".into(),
            preferred_hull_class: None,
        };
        let spam_eval = evaluate_macro_block_layout(None, &gun_spam);
        // Note: Power deficit NEVER blocks blueprint save (duty_cycle_bp rotates honestly instead!)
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
            spam_eval.trim_loss_bp == 0 || spam_eval.frontline_battle_sim.score_bp < balanced_eval.frontline_battle_sim.score_bp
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

        // 2. Vacuum "Larger = Faster" Kinematics: Small Escort vs Capital vs Titan Torch Metropolis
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

        // Capital & Titan achieve higher straight-line cruise speed & delta_v than Small escort,
        // while Small escort retains much higher angular agility!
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
        // 1. Off-axis asymmetric nozzle penalty (`trim_loss_bp`)
        let mut asym = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        // Remove Starboard stern nozzle (#8), leaving only Port stern nozzle (#6)!
        asym.blocks.retain(|b| b.anchor_cell != 8);
        let asym_eval = evaluate_macro_block_layout(None, &asym);
        assert!(
            asym_eval.trim_loss_bp >= 2_500 && asym_eval.trim_note_zh.is_some(),
            "Asymmetric port-only stern nozzle must incur trim_loss_bp, got {}",
            asym_eval.trim_loss_bp
        );

        // 2. Direct Reactor -> Habitat heat discomfort vs buffered waste-heat district heating
        let mut hot_liner = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        // In armed_star_liner: #7 is FusionReactorCore, #4 is FieldHospitalBioLab (buffer!), #3 & #5 are CivilianHabitatCity.
        let buffered_eval = evaluate_macro_block_layout(None, &hot_liner);
        assert!(
            buffered_eval
                .adjacency_links
                .iter()
                .any(|l| l.kind == AdjacencyLinkKind::WasteHeatDistrictHeating),
            "Hospital buffer between Reactor #7 and Habitat #3/#5 must trigger WasteHeatDistrictHeating"
        );
        // Replace #4 buffer with CivilianHabitatCity directly touching Reactor #7!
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

        // 3. Placement rule enforcement: ExteriorApertureBay in enclosed core (#4 on Medium 3x3) must fail validation
        let mut bad_aperture = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        if let Some(b4) = bad_aperture.blocks.iter_mut().find(|b| b.anchor_cell == 4) {
            b4.shell = HullShellKind::ExteriorApertureBay;
            b4.fitout = Some(FitOutKind::PointDefenseArray);
        }
        let bad_eval = evaluate_macro_block_layout(None, &bad_aperture);
        assert!(!bad_eval.synthesized_specs.valid);

        // 4. Empty bow corridor allows shots to penetrate straight into interior spine!
        let mut open_bow = synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner");
        open_bow.blocks.retain(|b| b.anchor_cell != 1); // Leave bow-spine #1 as empty corridor!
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

        // Capital (12 cells) OpenMegaBay workshop passes validation and exposes positive workshop metrics
        let mut cap_layout = synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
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

        // Titan (16 cells) OpenMegaBay workshop passes validation and achieves higher per-cell fabrication rating than Capital
        let mut titan_layout = synthesize_preset_layout(BlockChassisTier::Titan, "space_city_titan");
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
        // 1. Small (6 cells) and Medium (9 cells) hulls must reject ShipboardComponentWorkshop AND offer 1-click fix!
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

        // 2. Capital (12 cells) with non-OpenMegaBay shell (HoneycombCellDeck) must reject AND 1-click switch shell to OpenMegaBay!
        let mut bad_shell_cap =
            synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        // Pick an interior cell (#4 on Capital 4x3) and set HoneycombCellDeck + ShipboardComponentWorkshop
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
            fixed_cap.evaluation.synthesized_specs.valid && fixed_cap.evaluation.structural.launch_safe,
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

        // Both Corps achieve the exact same Gen.4 objective propulsion FoM (`12_300 bp`),
        // AND Gen.4 ordnance FoM (`12_300 bp`), via two different physical engineering routes:
        // - `world_ion`: `helicon_mirror_drive` (high-Isp) + `thermal_fel_lance` (coherent beam & high-PD)
        // - `world_torch`: `z_pinch_torch` (high-thrust) + `coilgun_spinal` (armor-piercing kinetic)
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

        // 1) Both ships replace `comp_gen0_thruster` and `comp_gen0_railgun` in `part_bom` with real Gen.4 frontier SKUs!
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

        // 2) Route divergence on identical hull layout:
        //    - Helicon Mirror achieves higher Δv range (`delta_v_milli`);
        //    - Z-Pinch Torch achieves higher combat acceleration (`accel_milli`);
        //    - FEL Lance achieves higher thermal beam & PD swarm intercept (`thermal_firepower_milli`, `pd_intercept_milli`);
        //    - Spinal Coilgun achieves higher armor penetration (`penetration_milli`).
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

        // 3) Strict slow-paced anti-explosion bound: Gen.4 subsystem improvement never exceeds 1.35x baseline!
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

        // 1. Performance-per-credit cost efficiency climbs monotonically: Small < Medium < Capital < Titan!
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

        // 2. Firepower per credit climbs monotonically via Square-Cube + Lawson confinement + long-rail breakthroughs!
        let fp_per_cr = |ev: &MacroBlockEvaluation| -> i128 {
            (ev.synthesized_specs.firepower_milli as i128 * 1_000_000)
                / ev.synthesized_specs.estimated_cost.raw().max(1) as i128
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

        // 3. Shipyard monopoly margin also rises monotonically with hull scale (surplus split: win-win for buyer & yard)!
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

        // 4. Square-Cube cargo volume per credit on freighter / armed merchantman scales up dramatically!
        let small_frt = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Small, "freighter"),
        );
        let cap_merch = evaluate_macro_block_layout(
            None,
            &synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman"),
        );
        let cargo_per_cr = |ev: &MacroBlockEvaluation| -> i128 {
            (ev.synthesized_specs.cargo_cap_milli as i128 * 1_000_000)
                / ev.synthesized_specs.estimated_cost.raw().max(1) as i128
        };
        assert!(
            cargo_per_cr(&cap_merch) > cargo_per_cr(&small_frt),
            "Capital armed merchantman cargo/Cr ({}) must beat Small freighter cargo/Cr ({})",
            cargo_per_cr(&cap_merch),
            cargo_per_cr(&small_frt)
        );

        // 5. Heavy Armor Physical Deflection: equal-cost swarm of Small escorts cannot cheaply melt a Capital dreadnought!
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
}
