//! Phase 3 Five-Region Macro-Block `DamageRegion` Combat Kernel, Directional Ballistic Occlusion,
//! Keel Near-Indestructibility, `LimpHome` ("拖着残破躯体返航大修并跨代升级") & Portless Starvation/Exile Collapse.
//!
//! Strict engineering invariants (`AGENTS.md` & Master Spec §6.1, §6.2 #1 & #3, §7.2):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `u16` `bp`), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` only, ZERO hash collections.
//! - Zero post-genesis money creation (external ledger contra account is NEVER touched here).
//! - 100% conserved natural persons (`OriginCohort` reconciled with `PlanetPopPool::assigned_ship_persons`).
//! - Strictly authentic StarCompany in-universe terminology only.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::{
    find_system_route, polities_at_war, HOP_DELTA_V_COST_MILLI,
};
use crate::v2::ship_blocks::{
    BlockChassisTier, FitOutKind, HullShellKind, KeelMaterialTier, MacroBlockEvaluation,
    MacroBlockLayout,
};
use crate::v2::ship_cohorts;
use crate::v2::space_city;
use crate::v2::types::{
    AccountId, ColonizationStage, ComponentCategory, DetRng, DiplomaticState, FleetV2,
    HouseStance, HullClass, InstalledPartCondition, ItemKey, LocationId, OwnerId,
    PlanetGovernance, Seat, ShipId, ShipInstance, SystemId, WorldV2,
};
use crate::v2::voyagers::NomadGuildRecord;

// ============================= Pure-Integer Calibration Constants =============================

pub const MAX_INTEGRITY_BP: u16 = 10_000;
/// `ThrusterNozzles <= 1_200 bp` disables strategic retreat & LimpHome ("断腿待擒").
pub const THRUSTER_IMMOBILIZED_THRESHOLD_BP: u16 = 1_200;
/// `PointDefenseAirlocks <= 3_500 bp` tears open outer defense net & hull airlocks for Marine boarding.
pub const PD_AIRLOCK_BREACH_THRESHOLD_BP: u16 = 3_500;
/// Subsystem integrity below `2_500 bp` on weapons or bridge triggers `LimpHome` if thrusters > 1,200 bp.
pub const LIMP_HOME_SUBSYSTEM_THRESHOLD_BP: u16 = 2_500;
/// Hull HP ratio below `3_500 bp` (35%) triggers `LimpHome` if thrusters > 1,200 bp.
pub const LIMP_HOME_HP_THRESHOLD_BP: i128 = 3_500;
/// Consecutive days at `0` supply days remaining (`supply_ratio_bp == 0`) for a portless polity before collapse.
pub const PORTLESS_STARVATION_COLLAPSE_DAYS: u16 = 15;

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

fn fmt_milli_int(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

// ============================= 1. Persistent Enums & Damage State =============================

/// Five attackable ship subsystems mapped directly onto the `MacroBlockLayout` grid (§6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageRegion {
    ThrusterNozzles,
    WeaponMounts,
    PointDefenseAirlocks,
    ThermalPowerTrunk,
    CommandBridgeSensors,
}

impl DamageRegion {
    pub const ALL: [Self; 5] = [
        Self::ThrusterNozzles,
        Self::WeaponMounts,
        Self::PointDefenseAirlocks,
        Self::ThermalPowerTrunk,
        Self::CommandBridgeSensors,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ThrusterNozzles => "thruster_nozzles",
            Self::WeaponMounts => "weapon_mounts",
            Self::PointDefenseAirlocks => "point_defense_airlocks",
            Self::ThermalPowerTrunk => "thermal_power_trunk",
            Self::CommandBridgeSensors => "command_bridge_sensors",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ThrusterNozzles => "推进喷管区",
            Self::WeaponMounts => "主副武备区",
            Self::PointDefenseAirlocks => "近防与外舷气闸区",
            Self::ThermalPowerTrunk => "散热与配电干线",
            Self::CommandBridgeSensors => "指挥舰桥与传感器",
        }
    }
}

/// Fleet-level precision aiming doctrine (`SeatCommand::SetFleetTargetRegionDoctrine`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TargetRegionDoctrine {
    #[default]
    Balanced,
    ThrusterNozzles,
    PointDefenseAirlocks,
    WeaponMounts,
    ThermalPowerTrunk,
    CommandBridgeSensors,
}

impl TargetRegionDoctrine {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "balanced" => Ok(Self::Balanced),
            "thruster_nozzles" => Ok(Self::ThrusterNozzles),
            "point_defense_airlocks" => Ok(Self::PointDefenseAirlocks),
            "weapon_mounts" => Ok(Self::WeaponMounts),
            "thermal_power_trunk" => Ok(Self::ThermalPowerTrunk),
            "command_bridge_sensors" => Ok(Self::CommandBridgeSensors),
            other => Err(CoreError::InvalidAction(format!(
                "无效的舰队部位瞄准条令 `{other}`（可选: balanced | thruster_nozzles | point_defense_airlocks | weapon_mounts | thermal_power_trunk | command_bridge_sensors）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::ThrusterNozzles => "thruster_nozzles",
            Self::PointDefenseAirlocks => "point_defense_airlocks",
            Self::WeaponMounts => "weapon_mounts",
            Self::ThermalPowerTrunk => "thermal_power_trunk",
            Self::CommandBridgeSensors => "command_bridge_sensors",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Balanced => "均衡齐射",
            Self::ThrusterNozzles => "断腿狙击·推进喷管区",
            Self::PointDefenseAirlocks => "破舱接舷·近防与气闸区",
            Self::WeaponMounts => "拆炮压制·主副武备区",
            Self::ThermalPowerTrunk => "过热断电·散热配电干线",
            Self::CommandBridgeSensors => "致盲斩首·舰桥与传感器",
        }
    }

    pub fn focused_region(self) -> Option<DamageRegion> {
        match self {
            Self::Balanced => None,
            Self::ThrusterNozzles => Some(DamageRegion::ThrusterNozzles),
            Self::PointDefenseAirlocks => Some(DamageRegion::PointDefenseAirlocks),
            Self::WeaponMounts => Some(DamageRegion::WeaponMounts),
            Self::ThermalPowerTrunk => Some(DamageRegion::ThermalPowerTrunk),
            Self::CommandBridgeSensors => Some(DamageRegion::CommandBridgeSensors),
        }
    }
}

/// Active emergency return voyage for a battered warship with surviving propulsion (`LimpHome`, §6.2 #1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimpHomeRoute {
    pub origin_system_id: SystemId,
    pub target_port_system_id: SystemId,
    pub remaining_hops: Vec<SystemId>,
    pub hop_days_left: u32,
    pub started_day: u64,
    pub reason_zh: String,
}

fn default_region_integrity_map() -> BTreeMap<DamageRegion, u16> {
    let mut m = BTreeMap::new();
    for r in DamageRegion::ALL {
        m.insert(r, MAX_INTEGRITY_BP);
    }
    m
}

fn default_full_keel_bp() -> u16 {
    MAX_INTEGRITY_BP
}

/// Per-ship 5-region subsystem integrity, structural keel state, hull breaches, depressurization,
/// boarding vulnerability flags, `LimpHome` status, and portless starvation counter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipRegionalDamageState {
    #[serde(default = "default_region_integrity_map")]
    pub region_integrity_bp: BTreeMap<DamageRegion, u16>,
    #[serde(default = "default_full_keel_bp")]
    pub keel_integrity_bp: u16,
    #[serde(default)]
    pub breached_cells: BTreeSet<u8>,
    #[serde(default)]
    pub depressurized_cells: BTreeSet<u8>,
    #[serde(default)]
    pub limp_home: Option<LimpHomeRoute>,
    #[serde(default)]
    pub immobilized_for_boarding: bool,
    #[serde(default)]
    pub airlock_breached_for_boarding: bool,
    #[serde(default)]
    pub prime_for_modernization: bool,
    #[serde(default)]
    pub limp_home_count: u32,
    #[serde(default)]
    pub starvation_zero_days: u16,
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub cell_damage_bp: BTreeMap<u8, u16>,
    #[serde(default)]
    pub last_damage_note_zh: Option<String>,
}

impl Default for ShipRegionalDamageState {
    fn default() -> Self {
        Self::new()
    }
}

impl ShipRegionalDamageState {
    pub fn new() -> Self {
        Self {
            region_integrity_bp: default_region_integrity_map(),
            keel_integrity_bp: MAX_INTEGRITY_BP,
            breached_cells: BTreeSet::new(),
            depressurized_cells: BTreeSet::new(),
            limp_home: None,
            immobilized_for_boarding: false,
            airlock_breached_for_boarding: false,
            prime_for_modernization: false,
            limp_home_count: 0,
            starvation_zero_days: 0,
            cell_damage_bp: BTreeMap::new(),
            last_damage_note_zh: None,
        }
    }

    pub fn region_bp(&self, region: DamageRegion) -> u16 {
        self.region_integrity_bp
            .get(&region)
            .copied()
            .unwrap_or(MAX_INTEGRITY_BP)
    }

    pub fn set_region_bp(&mut self, region: DamageRegion, val: u16) {
        let clamped = val.min(MAX_INTEGRITY_BP);
        self.region_integrity_bp.insert(region, clamped);
        self.refresh_threshold_flags();
    }

    pub fn refresh_threshold_flags(&mut self) {
        self.refresh_threshold_flags_with_thresholds(
            MAX_INTEGRITY_BP,
            THRUSTER_IMMOBILIZED_THRESHOLD_BP,
            PD_AIRLOCK_BREACH_THRESHOLD_BP,
            4_500,
        );
    }

    pub fn refresh_threshold_flags_with_thresholds(
        &mut self,
        max_integrity_bp: u16,
        thruster_immobilized_bp: u16,
        pd_airlock_breach_bp: u16,
        pd_airlock_breach_with_cells_bp: u16,
    ) {
        for r in DamageRegion::ALL {
            self.region_integrity_bp
                .entry(r)
                .or_insert(max_integrity_bp);
        }
        self.immobilized_for_boarding =
            self.region_bp(DamageRegion::ThrusterNozzles) <= thruster_immobilized_bp;
        self.airlock_breached_for_boarding =
            self.region_bp(DamageRegion::PointDefenseAirlocks) <= pd_airlock_breach_bp
                || (!self.breached_cells.is_empty()
                    && self.region_bp(DamageRegion::PointDefenseAirlocks)
                        <= pd_airlock_breach_with_cells_bp);
    }

    pub fn has_any_regional_damage(&self) -> bool {
        self.keel_integrity_bp < MAX_INTEGRITY_BP
            || DamageRegion::ALL
                .iter()
                .any(|&r| self.region_bp(r) < MAX_INTEGRITY_BP)
            || !self.breached_cells.is_empty()
            || !self.depressurized_cells.is_empty()
    }
}

// ============================= 2. Projection Views (`SeatView`) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDamageRegionRow {
    pub region: String,
    pub label_zh: String,
    pub integrity_bp: u16,
    pub status_zh: String,
    pub effect_zh: String,
    pub mapped_cells: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewLimpHomeStatus {
    pub origin_system_id: String,
    pub target_port_system_id: String,
    pub target_port_name: String,
    pub remaining_hops: Vec<String>,
    pub hop_days_left: u32,
    pub started_day: u64,
    pub reason_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipRegionalDamage {
    pub keel_integrity_bp: u16,
    pub thruster_nozzles_bp: u16,
    pub weapon_mounts_bp: u16,
    pub point_defense_airlocks_bp: u16,
    pub thermal_power_trunk_bp: u16,
    pub command_bridge_sensors_bp: u16,
    pub region_integrity_bp: BTreeMap<String, u16>,
    pub regions: Vec<ViewDamageRegionRow>,
    pub breached_cells: Vec<u8>,
    pub depressurized_cells: Vec<u8>,
    pub immobilized_for_boarding: bool,
    pub airlock_breached_for_boarding: bool,
    pub limp_home: Option<ViewLimpHomeStatus>,
    pub prime_for_modernization: bool,
    pub limp_home_count: u32,
    pub starvation_zero_days: u16,
    pub effective_firepower_scale_bp: u16,
    pub effective_duty_cycle_scale_bp: u16,
    pub effective_accuracy_scale_bp: u16,
    pub last_damage_note_zh: Option<String>,
}

// ============================= 3. Macro-Block Grid Resolution & Ballistic Occlusion =============================

#[derive(Debug, Clone)]
enum SmallCellList {
    Inline { buf: [u8; 4], len: u8 },
    Heap(Vec<u8>),
}

impl SmallCellList {
    #[inline]
    fn empty() -> Self {
        Self::Inline { buf: [0; 4], len: 0 }
    }

    #[inline]
    fn single(id: u8) -> Self {
        Self::Inline {
            buf: [id, 0, 0, 0],
            len: 1,
        }
    }

    #[inline]
    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Inline { buf, len } => &buf[..usize::from(*len)],
            Self::Heap(v) => v.as_slice(),
        }
    }
}

#[derive(Debug, Clone)]
struct CombatCellInfo {
    cell_id: u8,
    is_exterior_perimeter: bool,
    shell: Option<HullShellKind>,
    fitout: Option<FitOutKind>,
    primary_region: Option<DamageRegion>,
    covered_cells: SmallCellList,
}

#[derive(Debug, Clone)]
pub(crate) struct CombatGridResolved {
    pub chassis: BlockChassisTier,
    pub keel_material: KeelMaterialTier,
    pub reinforce_steel_girders: bool,
    cells: Vec<CombatCellInfo>,
    pub honeycomb_cells: u8,
    pub citadel_cells: u8,
    pub hospital_cells: u8,
    pub promenade_or_habitat_in_megabay: bool,
    pub has_cookoff_risk: bool,
}

#[inline]
const fn damage_region_idx(reg: DamageRegion) -> usize {
    match reg {
        DamageRegion::ThrusterNozzles => 0,
        DamageRegion::WeaponMounts => 1,
        DamageRegion::PointDefenseAirlocks => 2,
        DamageRegion::ThermalPowerTrunk => 3,
        DamageRegion::CommandBridgeSensors => 4,
    }
}

#[inline]
const fn shell_idx(sh: HullShellKind) -> usize {
    match sh {
        HullShellKind::OpenMegaBay => 0,
        HullShellKind::SternNozzleBay => 1,
        HullShellKind::ExteriorApertureBay => 2,
        HullShellKind::HoneycombCellDeck => 3,
        HullShellKind::ArmoredCitadelVault => 4,
    }
}

#[inline]
const fn keel_mat_idx(mat: KeelMaterialTier) -> usize {
    match mat {
        KeelMaterialTier::StandardSteel => 0,
        KeelMaterialTier::CarbonNanoKeel => 1,
        KeelMaterialTier::InertialGravityMesh => 2,
    }
}

#[inline]
const fn chassis_idx(chassis: BlockChassisTier) -> usize {
    match chassis {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

#[inline]
const fn ballistic_arc_idx(arc: BallisticArc) -> usize {
    match arc {
        BallisticArc::FrontalBow => 0,
        BallisticArc::PortBroadside => 1,
        BallisticArc::StarboardBroadside => 2,
        BallisticArc::AftEnfilade => 3,
    }
}

#[inline]
fn covered_cells_fast(
    blk: &crate::v2::ship_blocks::MacroBlockPlacement,
    max_sr: u8,
    max_sc: u8,
    dims: (u8, u8, Option<u8>),
) -> Option<SmallCellList> {
    let sr = blk.span_rows.max(1);
    let sc = blk.span_cols.max(1);
    if sr > max_sr || sc > max_sc {
        return None;
    }
    let (rows, cols, deep_core_id) = dims;
    if let Some(dc_id) = deep_core_id {
        if blk.anchor_cell == dc_id {
            if sr != 1 || sc != 1 {
                return None;
            }
            return Some(SmallCellList::single(dc_id));
        }
    }
    let grid_cells = rows * cols;
    if blk.anchor_cell >= grid_cells || cols == 0 {
        return None;
    }
    let r0 = blk.anchor_cell / cols;
    let c0 = blk.anchor_cell % cols;
    if r0 + sr > rows || c0 + sc > cols {
        return None;
    }
    let count = usize::from(sr) * usize::from(sc);
    if count <= 4 {
        let mut buf = [0u8; 4];
        let mut k = 0usize;
        for dr in 0..sr {
            for dc in 0..sc {
                buf[k] = (r0 + dr) * cols + (c0 + dc);
                k += 1;
            }
        }
        Some(SmallCellList::Inline { buf, len: k as u8 })
    } else {
        let mut cells = Vec::with_capacity(count);
        for dr in 0..sr {
            for dc in 0..sc {
                cells.push((r0 + dr) * cols + (c0 + dc));
            }
        }
        Some(SmallCellList::Heap(cells))
    }
}

fn map_cell_to_damage_region(
    shell: Option<HullShellKind>,
    fitout: Option<FitOutKind>,
    is_exterior_perimeter: bool,
) -> Option<DamageRegion> {
    match fitout {
        Some(FitOutKind::MagneticTorchEngine) => return Some(DamageRegion::ThrusterNozzles),
        Some(FitOutKind::HeavyTurretOrSpinalMount) => return Some(DamageRegion::WeaponMounts),
        Some(FitOutKind::PointDefenseArray | FitOutKind::AssaultShuttleHangar) => {
            return Some(DamageRegion::PointDefenseAirlocks);
        }
        Some(FitOutKind::ThermalRadiatorWing | FitOutKind::FusionReactorCore) => {
            return Some(DamageRegion::ThermalPowerTrunk);
        }
        Some(FitOutKind::ArmoredCommandBridge | FitOutKind::FireControlSupercomputer) => {
            return Some(DamageRegion::CommandBridgeSensors);
        }
        _ => {}
    }
    match shell {
        Some(HullShellKind::SternNozzleBay) => Some(DamageRegion::ThrusterNozzles),
        Some(HullShellKind::ExteriorApertureBay) => Some(DamageRegion::PointDefenseAirlocks),
        Some(HullShellKind::ArmoredCitadelVault) => Some(DamageRegion::ThermalPowerTrunk),
        Some(HullShellKind::OpenMegaBay) if is_exterior_perimeter => {
            Some(DamageRegion::PointDefenseAirlocks)
        }
        Some(_) => Some(DamageRegion::ThermalPowerTrunk),
        None => None,
    }
}

fn build_combat_grid_from_layout(
    layout: &MacroBlockLayout,
    eval_opt: Option<&MacroBlockEvaluation>,
    max_sr: u8,
    max_sc: u8,
    dims: (u8, u8, Option<u8>),
    cell_meta: &[(u8, bool)],
    neighbors_of: &[Vec<u8>],
    default_fitout_for_shell: &[FitOutKind; 5],
) -> CombatGridResolved {
    let n_cells = cell_meta.len();
    let mut cells: Vec<CombatCellInfo> = cell_meta
        .iter()
        .map(|&(cell_id, is_exterior_perimeter)| CombatCellInfo {
            cell_id,
            is_exterior_perimeter,
            shell: None,
            fitout: None,
            primary_region: None,
            covered_cells: SmallCellList::empty(),
        })
        .collect();

    for blk in &layout.blocks {
        if let Some(cov) = covered_cells_fast(blk, max_sr, max_sc, dims) {
            let fo = blk
                .fitout
                .unwrap_or(default_fitout_for_shell[shell_idx(blk.shell)]);
            for &cid in cov.as_slice() {
                if (cid as usize) < n_cells {
                    let info = &mut cells[cid as usize];
                    info.shell = Some(blk.shell);
                    info.fitout = Some(fo);
                    info.primary_region =
                        map_cell_to_damage_region(Some(blk.shell), Some(fo), info.is_exterior_perimeter);
                    info.covered_cells = cov.clone();
                }
            }
        }
    }

    let mut honeycomb_cells = 0u8;
    let mut citadel_cells = 0u8;
    let mut hospital_cells = 0u8;
    let mut promenade_or_habitat_in_megabay = false;
    for c in &cells {
        match c.shell {
            Some(HullShellKind::HoneycombCellDeck) => {
                honeycomb_cells = honeycomb_cells.saturating_add(1);
            }
            Some(HullShellKind::ArmoredCitadelVault) => {
                citadel_cells = citadel_cells.saturating_add(1);
            }
            Some(HullShellKind::OpenMegaBay) => {
                if matches!(
                    c.fitout,
                    Some(FitOutKind::StarCommercialPromenade | FitOutKind::CivilianHabitatCity)
                ) {
                    promenade_or_habitat_in_megabay = true;
                }
            }
            _ => {}
        }
        if c.fitout == Some(FitOutKind::FieldHospitalBioLab) {
            hospital_cells = hospital_cells.saturating_add(1);
        }
    }
    let has_cookoff_risk = match eval_opt {
        Some(ev) => !ev.cookoff_splash_cells.is_empty(),
        None => cells.iter().enumerate().any(|(cid, c)| {
            matches!(
                c.fitout,
                Some(FitOutKind::ShipboardArmsFactory | FitOutKind::HeavyTurretOrSpinalMount)
            ) && c.shell != Some(HullShellKind::ArmoredCitadelVault)
                && neighbors_of[cid].iter().any(|&nb| {
                    let ns = cells[nb as usize].shell;
                    ns.is_some() && ns != Some(HullShellKind::ArmoredCitadelVault)
                })
        }),
    };

    CombatGridResolved {
        chassis: layout.chassis,
        keel_material: layout.keel_material,
        reinforce_steel_girders: layout.reinforce_steel_girders,
        cells,
        honeycomb_cells,
        citadel_cells,
        hospital_cells,
        promenade_or_habitat_in_megabay,
        has_cookoff_risk,
    }
}

/// Pre-extracted pure-integer regional combat rules, LUTs, breach matrix, ballistic rays,
/// and canonical preset block grids cached per `(CompiledV2Data, BakedLutBank)` via `DerivedRules`.
/// Eliminates all per-ship `format!` heap allocations, JSON pointer walks, and preset deserializations
/// while auto-invalidating instantaneously on hot-reload (`world.bind_runtime`).
#[derive(Debug, Clone)]
pub(crate) struct RegionalCombatParams {
    pub(crate) subsys_accel_lut: [u32; 101],
    pub(crate) subsys_duty_lut: [u32; 101],
    pub(crate) subsys_acc_lut: [u32; 101],
    has_baked_subsys_luts: [bool; 3],
    pub(crate) immobilized_accel_bp: u32,
    pub(crate) max_integrity_bp: u16,
    pub(crate) thruster_immobilized_bp: u16,
    pub(crate) pd_airlock_breach_bp: u16,
    pub(crate) pd_airlock_breach_with_cells_bp: u16,
    pub(crate) limp_home_subsystem_bp: u16,
    pub(crate) limp_home_hp_bp: i128,
    pub(crate) non_civ_field_regen_step_bp: u16,
    pub(crate) malf_drop_bp: u16,
    pub(crate) part_destroy_bp: u16,
    pub(crate) part_dmg_bp: u16,
    pub(crate) focused_hull_bp: i128,
    pub(crate) focused_subsys_bp: i128,
    pub(crate) ray_base_w: i128,
    pub(crate) ray_outer_bonus: i128,
    pub(crate) ray_deep_bonus: i128,
    pub(crate) grid_imp_focused: i128,
    pub(crate) grid_imp_bal: i128,
    pub(crate) direct_focus_bp: i128,
    pub(crate) decomp_mega_bp: i128,
    pub(crate) decomp_std_bp: i128,
    pub(crate) hosp_cas_mult: i128,
    pub(crate) hc_stiff: i128,
    pub(crate) cit_stiff: i128,
    pub(crate) mat_mult_bp: [i128; 3],
    pub(crate) girder_stiff_bp: i128,
    pub(crate) chassis_keel_floor_bp: [i128; 4],
    pub(crate) absorb_table: [i128; 5],
    pub(crate) breach_matrix: [[u16; 3]; 5],
    pub(crate) directional_rays: [[Vec<Vec<u8>>; 4]; 4],
    pub(crate) rcfg: sc_v2_data::types::RegionalDamageAndMalfunctionData,
    yard_spares: i64,
    port_spares: i64,
    fee_per_cmd: i64,
    fee_min_cr: i64,
    yard_step: u16,
    port_step: u16,
    emerg_step: u16,
    emerg_cap: u16,
    op_rejoin_bp: u16,
    collapse_days: u16,
    exile_ratio_bp: u32,
    exile_purse_bp: i64,
    exile_hop_days: u32,
    max_block_span_rows: u8,
    max_block_span_cols: u8,
    chassis_dims: [(u8, u8, Option<u8>); 4],
    chassis_cell_meta: [Vec<(u8, bool)>; 4],
    chassis_neighbors: [Vec<Vec<u8>>; 4],
    default_fitout_for_shell: [FitOutKind; 5],
    preset_layouts: [MacroBlockLayout; 8],
    preset_grids: [CombatGridResolved; 8],
}

impl RegionalCombatParams {
    fn decode_subsys_lut_101(
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
        ptr: &str,
    ) -> Option<[u32; 101]> {
        let arr = luts?.rule_at(ptr)?.as_array()?;
        if arr.len() < 101 {
            return None;
        }
        let mut out = [0u32; 101];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = arr[i].as_u64()? as u32;
        }
        Some(out)
    }

    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let rr = |baked_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
            luts.map(|l| l.rule_i64(baked_ptr, fb))
                .unwrap_or_else(|| data.i64_at(data_ptr, fb))
        };

        let mut has_baked_subsys_luts = [false; 3];
        let subsys_accel_lut = match Self::decode_subsys_lut_101(luts, "/regional/subsys_accel_lut")
        {
            Some(arr) => {
                has_baked_subsys_luts[0] = true;
                arr
            }
            None => std::array::from_fn(|pct| {
                let bp = (pct as u32) * 100;
                if bp <= THRUSTER_IMMOBILIZED_THRESHOLD_BP as u32 {
                    1_000
                } else {
                    (2_500 + (bp * 7_500) / 10_000).clamp(1_500, 10_000)
                }
            }),
        };
        let subsys_duty_lut = match Self::decode_subsys_lut_101(luts, "/regional/subsys_duty_lut") {
            Some(arr) => {
                has_baked_subsys_luts[1] = true;
                arr
            }
            None => std::array::from_fn(|pct| {
                let bp = (pct as u32) * 100;
                (3_500 + (bp * 6_500) / 10_000).clamp(3_500, 10_000)
            }),
        };
        let subsys_acc_lut = match Self::decode_subsys_lut_101(luts, "/regional/subsys_acc_lut") {
            Some(arr) => {
                has_baked_subsys_luts[2] = true;
                arr
            }
            None => std::array::from_fn(|pct| {
                let bp = (pct as u32) * 100;
                (4_200 + (bp * 5_800) / 10_000).clamp(4_200, 10_000)
            }),
        };

        let immobilized_accel_bp = luts
            .map(|l| l.rule_i64("/regional/subsystem_curves/immobilized_accel_bp", 1_000) as u32)
            .unwrap_or(1_000);

        let all_shells = [
            HullShellKind::OpenMegaBay,
            HullShellKind::SternNozzleBay,
            HullShellKind::ExteriorApertureBay,
            HullShellKind::HoneycombCellDeck,
            HullShellKind::ArmoredCitadelVault,
        ];
        let all_keel_mats = [
            KeelMaterialTier::StandardSteel,
            KeelMaterialTier::CarbonNanoKeel,
            KeelMaterialTier::InertialGravityMesh,
        ];

        let mut absorb_table = [0i128; 5];
        let mut breach_matrix = [[0u16; 3]; 5];
        let mut default_fitout_for_shell = [FitOutKind::BulkCargoRacks; 5];

        for (s_i, sh) in all_shells.into_iter().enumerate() {
            let sk = hull_shell_json_key(sh);
            let fb_intact: i64 = match sh {
                HullShellKind::ArmoredCitadelVault => 8_600,
                HullShellKind::HoneycombCellDeck => 7_800,
                HullShellKind::ExteriorApertureBay => 6_000,
                HullShellKind::SternNozzleBay => 5_500,
                HullShellKind::OpenMegaBay => 3_800,
            };
            absorb_table[s_i] = rr(
                &format!("/regional/shell_occlusion_absorb_bp/{sk}"),
                &format!("/combat/naval_and_regional/regional_combat/shell_occlusion_absorb_bp/{sk}"),
                fb_intact,
            ) as i128;

            let fb_base = match sh {
                HullShellKind::OpenMegaBay => 1_550,
                HullShellKind::SternNozzleBay => 3_400,
                HullShellKind::ExteriorApertureBay => 3_600,
                HullShellKind::HoneycombCellDeck => 5_800,
                HullShellKind::ArmoredCitadelVault => 7_800,
            };
            for (m_i, mat) in all_keel_mats.into_iter().enumerate() {
                let mk = keel_mat_json_key(mat);
                breach_matrix[s_i][m_i] = if let Some(v) = luts
                    .and_then(|l| l.rule_at(&format!("/regional/shell_breach_matrix/{sk}/{mk}")))
                    .and_then(serde_json::Value::as_i64)
                {
                    v.clamp(0, 10_000) as u16
                } else {
                    let fb_mat = match mat {
                        KeelMaterialTier::StandardSteel => 10_000,
                        KeelMaterialTier::CarbonNanoKeel => 11_800,
                        KeelMaterialTier::InertialGravityMesh => 13_200,
                    };
                    let base = data.i64_at(
                        &format!(
                            "/combat/naval_and_regional/regional_combat/shell_breach_base_bp/{sk}"
                        ),
                        fb_base,
                    );
                    let mat_bp = data.i64_at(
                        &format!(
                            "/combat/naval_and_regional/regional_combat/keel_material_breach_mult_bp/{mk}"
                        ),
                        fb_mat,
                    );
                    ((base * mat_bp) / 10_000).clamp(1_350, 9_800) as u16
                };
            }
            default_fitout_for_shell[s_i] = FitOutKind::default_for_shell_with_data(data, sh);
        }

        let all_chassis = [
            BlockChassisTier::Small,
            BlockChassisTier::Medium,
            BlockChassisTier::Capital,
            BlockChassisTier::Titan,
        ];
        let all_arcs = [
            BallisticArc::FrontalBow,
            BallisticArc::PortBroadside,
            BallisticArc::StarboardBroadside,
            BallisticArc::AftEnfilade,
        ];
        let directional_rays: [[Vec<Vec<u8>>; 4]; 4] = std::array::from_fn(|ci| {
            let ch = all_chassis[ci];
            std::array::from_fn(|ai| build_directional_rays(data, ch, all_arcs[ai]))
        });

        let max_block_span_rows = data
            .hull_topologies
            .placement_rules
            .max_block_span_rows
            .max(1);
        let max_block_span_cols = data
            .hull_topologies
            .placement_rules
            .max_block_span_cols
            .max(1);

        let chassis_dims: [(u8, u8, Option<u8>); 4] = std::array::from_fn(|ci| {
            let ch = all_chassis[ci];
            let rows = ch.grid_rows_with_data(data);
            let cols = ch.grid_cols_with_data(data);
            let dc = if ch.has_deep_core_with_data(data) {
                Some(data.u16_at(
                    &format!(
                        "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/deep_core_cell_id",
                        ch.as_str()
                    ),
                    15,
                ) as u8)
            } else {
                None
            };
            (rows, cols, dc)
        });

        let chassis_cell_meta: [Vec<(u8, bool)>; 4] = std::array::from_fn(|ci| {
            crate::v2::ship_blocks::chassis_cell_catalog_with_data(data, all_chassis[ci])
                .into_iter()
                .map(|c| (c.cell_id, c.is_exterior_perimeter))
                .collect()
        });

        let chassis_neighbors: [Vec<Vec<u8>>; 4] = std::array::from_fn(|ci| {
            let n_cells = chassis_cell_meta[ci].len();
            let mut neighbors_of = vec![Vec::new(); n_cells];
            for (u, v) in
                crate::v2::ship_blocks::chassis_structural_edges_with_data(data, all_chassis[ci])
            {
                if (u as usize) < n_cells && (v as usize) < n_cells {
                    neighbors_of[u as usize].push(v);
                    neighbors_of[v as usize].push(u);
                }
            }
            neighbors_of
        });

        let preset_specs: [(BlockChassisTier, &str); 8] = [
            (BlockChassisTier::Small, "escort_corvette"),
            (BlockChassisTier::Small, "strike_destroyer"),
            (BlockChassisTier::Small, "industrial_ark"),
            (BlockChassisTier::Small, "armed_merchantman"),
            (BlockChassisTier::Medium, "armed_star_liner"),
            (BlockChassisTier::Medium, "cruiser_combatant"),
            (BlockChassisTier::Capital, "dreadnought"),
            (BlockChassisTier::Titan, "dreadnought"),
        ];
        let preset_layouts: [MacroBlockLayout; 8] = std::array::from_fn(|i| {
            let (tier, name) = preset_specs[i];
            crate::v2::ship_blocks::synthesize_preset_layout_with_data(data, tier, name)
        });
        let preset_grids: [CombatGridResolved; 8] = std::array::from_fn(|i| {
            let layout = &preset_layouts[i];
            let ci = chassis_idx(layout.chassis);
            build_combat_grid_from_layout(
                layout,
                None,
                max_block_span_rows,
                max_block_span_cols,
                chassis_dims[ci],
                &chassis_cell_meta[ci],
                &chassis_neighbors[ci],
                &default_fitout_for_shell,
            )
        });

        Self {
            subsys_accel_lut,
            subsys_duty_lut,
            subsys_acc_lut,
            has_baked_subsys_luts,
            immobilized_accel_bp,
            max_integrity_bp: rr(
                "/regional/thresholds/max_integrity_bp",
                "/combat/naval_and_regional/regional_combat/max_integrity_bp",
                i64::from(MAX_INTEGRITY_BP),
            )
            .clamp(1, 10_000) as u16,
            thruster_immobilized_bp: rr(
                "/regional/thresholds/thruster_immobilized_bp",
                "/combat/naval_and_regional/regional_combat/thruster_immobilized_bp",
                i64::from(THRUSTER_IMMOBILIZED_THRESHOLD_BP),
            )
            .clamp(0, 10_000) as u16,
            pd_airlock_breach_bp: rr(
                "/regional/thresholds/pd_airlock_breach_bp",
                "/combat/naval_and_regional/regional_combat/pd_airlock_breach_bp",
                i64::from(PD_AIRLOCK_BREACH_THRESHOLD_BP),
            )
            .clamp(0, 10_000) as u16,
            pd_airlock_breach_with_cells_bp: rr(
                "/regional/thresholds/pd_airlock_breach_with_cells_bp",
                "/combat/naval_and_regional/regional_combat/pd_airlock_breach_with_cells_bp",
                4_500,
            )
            .clamp(0, 10_000) as u16,
            limp_home_subsystem_bp: rr(
                "/regional/thresholds/limp_home_subsystem_bp",
                "/combat/naval_and_regional/regional_combat/limp_home_subsystem_bp",
                i64::from(LIMP_HOME_SUBSYSTEM_THRESHOLD_BP),
            ) as u16,
            limp_home_hp_bp: rr(
                "/regional/thresholds/limp_home_hp_bp",
                "/combat/naval_and_regional/regional_combat/limp_home_hp_bp",
                LIMP_HOME_HP_THRESHOLD_BP as i64,
            ) as i128,
            non_civ_field_regen_step_bp: rr(
                "/regional/dockyard_and_exile/non_civ_field_regen_step_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/non_civ_field_regen_step_bp",
                600,
            )
            .max(1) as u16,
            malf_drop_bp: rr(
                "/regional/subsystem_curves/malfunction_reg_drop_bp",
                "/combat/naval_and_regional/regional_combat/subsystem_curves/malfunction_reg_drop_bp",
                2_100,
            )
            .max(0) as u16,
            part_destroy_bp: rr(
                "/regional/ray_and_decompression/part_destroy_integrity_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/part_destroy_integrity_bp",
                1_800,
            ) as u16,
            part_dmg_bp: rr(
                "/regional/ray_and_decompression/part_damage_integrity_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/part_damage_integrity_bp",
                5_800,
            ) as u16,
            focused_hull_bp: rr(
                "/regional/keel_and_hull/focused_hull_share_bp",
                "/combat/naval_and_regional/regional_combat/keel_and_hull/focused_hull_share_bp",
                6_500,
            ) as i128,
            focused_subsys_bp: rr(
                "/regional/keel_and_hull/focused_subsys_mult_bp",
                "/combat/naval_and_regional/regional_combat/keel_and_hull/focused_subsys_mult_bp",
                32_000,
            ) as i128,
            ray_base_w: rr(
                "/regional/ray_and_decompression/ray_base_weight",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/ray_base_weight",
                100,
            ) as i128,
            ray_outer_bonus: rr(
                "/regional/ray_and_decompression/ray_focused_cell_bonus",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/ray_focused_cell_bonus",
                260,
            ) as i128,
            ray_deep_bonus: rr(
                "/regional/ray_and_decompression/ray_unbreached_region_bonus",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/ray_unbreached_region_bonus",
                110,
            ) as i128,
            grid_imp_focused: rr(
                "/regional/ray_and_decompression/grid_impact_focused_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/grid_impact_focused_bp",
                22_500,
            ) as i128,
            grid_imp_bal: rr(
                "/regional/ray_and_decompression/grid_impact_balanced_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/grid_impact_balanced_bp",
                13_500,
            ) as i128,
            direct_focus_bp: rr(
                "/regional/ray_and_decompression/direct_focus_drop_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/direct_focus_drop_bp",
                33_000,
            ) as i128,
            decomp_mega_bp: rr(
                "/regional/ray_and_decompression/decomp_megabay_rate_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/decomp_megabay_rate_bp",
                260,
            ) as i128,
            decomp_std_bp: rr(
                "/regional/ray_and_decompression/decomp_std_rate_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/decomp_std_rate_bp",
                110,
            ) as i128,
            hosp_cas_mult: rr(
                "/regional/ray_and_decompression/hospital_casualty_mult_bp",
                "/combat/naval_and_regional/regional_combat/ray_and_decompression/hospital_casualty_mult_bp",
                6_000,
            ) as i128,
            hc_stiff: rr(
                "/regional/keel_and_hull/honeycomb_stiff_per_cell_bp",
                "/combat/naval_and_regional/regional_combat/keel_and_hull/honeycomb_stiff_per_cell_bp",
                1_800,
            ) as i128,
            cit_stiff: rr(
                "/regional/keel_and_hull/citadel_stiff_per_cell_bp",
                "/combat/naval_and_regional/regional_combat/keel_and_hull/citadel_stiff_per_cell_bp",
                2_200,
            ) as i128,
            mat_mult_bp: [
                rr(
                    "/regional/keel_and_hull/mat_mult_standard_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/mat_mult_standard_bp",
                    10_000,
                ) as i128,
                rr(
                    "/regional/keel_and_hull/mat_mult_carbon_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/mat_mult_carbon_bp",
                    15_500,
                ) as i128,
                rr(
                    "/regional/keel_and_hull/mat_mult_gravity_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/mat_mult_gravity_bp",
                    21_000,
                ) as i128,
            ],
            girder_stiff_bp: rr(
                "/regional/keel_and_hull/steel_girder_stiff_bp",
                "/combat/naval_and_regional/regional_combat/keel_and_hull/steel_girder_stiff_bp",
                2_500,
            ) as i128,
            chassis_keel_floor_bp: [
                rr(
                    "/regional/keel_and_hull/keel_floor_small_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/keel_floor_small_bp",
                    0,
                ) as i128,
                rr(
                    "/regional/keel_and_hull/keel_floor_medium_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/keel_floor_medium_bp",
                    800,
                ) as i128,
                rr(
                    "/regional/keel_and_hull/keel_floor_capital_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/keel_floor_capital_bp",
                    1_200,
                ) as i128,
                rr(
                    "/regional/keel_and_hull/keel_floor_titan_bp",
                    "/combat/naval_and_regional/regional_combat/keel_and_hull/keel_floor_titan_bp",
                    1_800,
                ) as i128,
            ],
            absorb_table,
            breach_matrix,
            directional_rays,
            rcfg: data.combat_formulas.regional_damage_and_malfunction.clone(),
            yard_spares: rr(
                "/regional/dockyard_and_exile/yard_spares_cost_milli",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/yard_spares_cost_milli",
                3_000,
            )
            .max(0),
            port_spares: rr(
                "/regional/dockyard_and_exile/starport_spares_cost_milli",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/starport_spares_cost_milli",
                2_000,
            )
            .max(0),
            fee_per_cmd: rr(
                "/regional/dockyard_and_exile/repair_fee_per_cmd_size",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/repair_fee_per_cmd_size",
                3,
            )
            .max(0),
            fee_min_cr: rr(
                "/regional/dockyard_and_exile/repair_fee_min_cr",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/repair_fee_min_cr",
                6,
            )
            .max(0),
            yard_step: rr(
                "/regional/dockyard_and_exile/yard_reg_repair_step_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/yard_reg_repair_step_bp",
                2_600,
            )
            .max(1) as u16,
            port_step: rr(
                "/regional/dockyard_and_exile/starport_reg_repair_step_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/starport_reg_repair_step_bp",
                1_600,
            )
            .max(1) as u16,
            emerg_step: rr(
                "/regional/dockyard_and_exile/emergency_field_repair_step_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/emergency_field_repair_step_bp",
                350,
            )
            .max(1) as u16,
            emerg_cap: rr(
                "/regional/dockyard_and_exile/emergency_field_repair_cap_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/emergency_field_repair_cap_bp",
                7_000,
            )
            .clamp(1_000, 10_000) as u16,
            op_rejoin_bp: rr(
                "/regional/dockyard_and_exile/operational_rejoin_integrity_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/operational_rejoin_integrity_bp",
                8_500,
            )
            .clamp(1_000, 10_000) as u16,
            collapse_days: rr(
                "/regional/thresholds/portless_starvation_collapse_days",
                "/combat/naval_and_regional/regional_combat/portless_starvation_collapse_days",
                PORTLESS_STARVATION_COLLAPSE_DAYS as i64,
            )
            .max(1) as u16,
            exile_ratio_bp: rr(
                "/regional/dockyard_and_exile/exile_fuel_supply_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/exile_fuel_supply_bp",
                2_500,
            )
            .clamp(100, 10_000) as u32,
            exile_purse_bp: rr(
                "/regional/dockyard_and_exile/exile_seed_purse_share_bp",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/exile_seed_purse_share_bp",
                5_000,
            )
            .clamp(0, 10_000),
            exile_hop_days: rr(
                "/regional/dockyard_and_exile/exile_days_per_hop",
                "/combat/naval_and_regional/regional_combat/dockyard_and_exile/exile_days_per_hop",
                5,
            )
            .max(1) as u32,
            max_block_span_rows,
            max_block_span_cols,
            chassis_dims,
            chassis_cell_meta,
            chassis_neighbors,
            default_fitout_for_shell,
            preset_layouts,
            preset_grids,
        }
    }

    #[inline]
    pub(crate) fn from_world(world: &WorldV2) -> Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<RegionalCombatParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    pub(crate) fn thresholds(&self) -> (u16, u16, u16, u16) {
        (
            self.max_integrity_bp,
            self.thruster_immobilized_bp,
            self.pd_airlock_breach_bp,
            self.pd_airlock_breach_with_cells_bp,
        )
    }
}

#[inline]
fn preset_slot_for_ship(ship: &ShipInstance) -> usize {
    match ship.specs.hull_class {
        HullClass::Corvette | HullClass::Survey => 0,
        HullClass::Destroyer => 1,
        HullClass::Mining => 2,
        HullClass::Freighter => 3,
        HullClass::Colony => 4,
        HullClass::Cruiser => 5,
        HullClass::Battleship => {
            if ship.specs.max_hp_milli >= 15_000_000 || ship.specs.dry_mass_milli >= 25_000_000 {
                7
            } else {
                6
            }
        }
    }
}

fn resolve_combat_block_grid_with_cache<'a>(
    world: &WorldV2,
    ship: &ShipInstance,
    params: &'a RegionalCombatParams,
    bp_grid_cache: Option<&'a BTreeMap<String, Option<CombatGridResolved>>>,
) -> Cow<'a, CombatGridResolved> {
    if !world.assets.ship_block_layouts.contains_key(&ship.id)
        && world
            .assets
            .ship_fitouts
            .get(&ship.id)
            .is_none_or(|m| m.is_empty())
    {
        if let Some(cached_opt) = bp_grid_cache.and_then(|c| c.get(&ship.blueprint_id)) {
            return match cached_opt {
                Some(grid) => Cow::Borrowed(grid),
                None => Cow::Borrowed(&params.preset_grids[preset_slot_for_ship(ship)]),
            };
        }
    }
    resolve_combat_block_grid_with_params(world, ship, params)
}

fn resolve_combat_block_grid_with_params<'a>(
    world: &WorldV2,
    ship: &ShipInstance,
    params: &'a RegionalCombatParams,
) -> Cow<'a, CombatGridResolved> {
    let apply_fitout_overrides = |layout: &mut MacroBlockLayout, overrides: &BTreeMap<u8, FitOutKind>| {
        let ci = chassis_idx(layout.chassis);
        let dims = params.chassis_dims[ci];
        for (&cell_id, &new_fo) in overrides {
            for blk in &mut layout.blocks {
                if covered_cells_fast(blk, params.max_block_span_rows, params.max_block_span_cols, dims)
                    .is_some_and(|cov| cov.as_slice().contains(&cell_id))
                {
                    blk.fitout = Some(new_fo);
                }
            }
        }
    };

    if let Some(layout) = world.assets.ship_block_layouts.get(&ship.id) {
        let eval_opt = world.assets.ship_block_evals.get(&ship.id);
        let ci = chassis_idx(layout.chassis);
        return Cow::Owned(build_combat_grid_from_layout(
            layout,
            eval_opt,
            params.max_block_span_rows,
            params.max_block_span_cols,
            params.chassis_dims[ci],
            &params.chassis_cell_meta[ci],
            &params.chassis_neighbors[ci],
            &params.default_fitout_for_shell,
        ));
    }

    if let Some((bp_layout, bp_eval)) = world
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&ship.blueprint_id))
        .and_then(|bp| {
            bp.block_layout
                .as_ref()
                .map(|bl| (bl, bp.block_eval.as_ref()))
        })
    {
        if let Some(overrides) = world.assets.ship_fitouts.get(&ship.id).filter(|m| !m.is_empty()) {
            let mut l = bp_layout.clone();
            apply_fitout_overrides(&mut l, overrides);
            let ci = chassis_idx(l.chassis);
            return Cow::Owned(build_combat_grid_from_layout(
                &l,
                None,
                params.max_block_span_rows,
                params.max_block_span_cols,
                params.chassis_dims[ci],
                &params.chassis_cell_meta[ci],
                &params.chassis_neighbors[ci],
                &params.default_fitout_for_shell,
            ));
        }
        let ci = chassis_idx(bp_layout.chassis);
        return Cow::Owned(build_combat_grid_from_layout(
            bp_layout,
            bp_eval,
            params.max_block_span_rows,
            params.max_block_span_cols,
            params.chassis_dims[ci],
            &params.chassis_cell_meta[ci],
            &params.chassis_neighbors[ci],
            &params.default_fitout_for_shell,
        ));
    }

    let preset_slot = preset_slot_for_ship(ship);

    if let Some(overrides) = world.assets.ship_fitouts.get(&ship.id).filter(|m| !m.is_empty()) {
        let mut synth = params.preset_layouts[preset_slot].clone();
        apply_fitout_overrides(&mut synth, overrides);
        let ci = chassis_idx(synth.chassis);
        return Cow::Owned(build_combat_grid_from_layout(
            &synth,
            None,
            params.max_block_span_rows,
            params.max_block_span_cols,
            params.chassis_dims[ci],
            &params.chassis_cell_meta[ci],
            &params.chassis_neighbors[ci],
            &params.default_fitout_for_shell,
        ));
    }

    Cow::Borrowed(&params.preset_grids[preset_slot])
}

#[allow(dead_code)]
pub(crate) fn resolve_combat_block_grid(world: &WorldV2, ship: &ShipInstance) -> CombatGridResolved {
    let params = RegionalCombatParams::from_world(world);
    resolve_combat_block_grid_with_params(world, ship, &params).into_owned()
}

#[inline]
fn hull_shell_json_key(shell: HullShellKind) -> &'static str {
    match shell {
        HullShellKind::OpenMegaBay => "open_mega_bay",
        HullShellKind::SternNozzleBay => "stern_nozzle_bay",
        HullShellKind::ExteriorApertureBay => "exterior_aperture_bay",
        HullShellKind::HoneycombCellDeck => "honeycomb_cell_deck",
        HullShellKind::ArmoredCitadelVault => "armored_citadel_vault",
    }
}

#[inline]
fn keel_mat_json_key(mat: KeelMaterialTier) -> &'static str {
    match mat {
        KeelMaterialTier::StandardSteel => "standard_steel",
        KeelMaterialTier::CarbonNanoKeel => "carbon_nano_keel",
        KeelMaterialTier::InertialGravityMesh => "inertial_gravity_mesh",
    }
}

/// Ballistic stopping threshold (in `cell_damage_bp` units) before a shell breaches open.
/// Reads pre-baked `shell_breach_matrix` from `baked_combat.lua` (`0` daily Lua calls!).
#[cfg(test)]
fn shell_breach_threshold_bp(
    world: &WorldV2,
    shell: HullShellKind,
    keel_mat: KeelMaterialTier,
) -> u16 {
    let params = RegionalCombatParams::from_world(world);
    params.breach_matrix[shell_idx(shell)][keel_mat_idx(keel_mat)]
}

/// Ballistic ray attenuation (`0..=10_000 bp`): fraction of incoming ray energy absorbed by this cell.
#[cfg(test)]
fn shell_occlusion_absorb_bp(
    world: &WorldV2,
    shell: Option<HullShellKind>,
    already_breached: bool,
) -> i128 {
    let Some(sh) = shell else {
        return 0;
    };
    let params = RegionalCombatParams::from_world(world);
    let intact_bp = params.absorb_table[shell_idx(sh)];
    if already_breached {
        intact_bp / 2
    } else {
        intact_bp
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BallisticArc {
    FrontalBow,
    PortBroadside,
    StarboardBroadside,
    AftEnfilade,
}

fn build_directional_rays(
    data: &sc_v2_data::types::CompiledV2Data,
    chassis: BlockChassisTier,
    arc: BallisticArc,
) -> Vec<Vec<u8>> {
    let rows = chassis.grid_rows_with_data(data);
    let has_deep = chassis.has_deep_core_with_data(data);
    let mut rays = Vec::new();
    match arc {
        BallisticArc::FrontalBow => {
            for col in 0..3u8 {
                let mut ray = Vec::with_capacity(rows as usize + 1);
                for row in 0..rows {
                    ray.push(row * 3 + col);
                    if has_deep && row == 2 && col == 1 {
                        ray.push(15);
                    }
                }
                rays.push(ray);
            }
        }
        BallisticArc::PortBroadside => {
            for row in 0..rows {
                let mut ray = vec![row * 3, row * 3 + 1];
                if has_deep && row == 2 {
                    ray.push(15);
                }
                ray.push(row * 3 + 2);
                rays.push(ray);
            }
        }
        BallisticArc::StarboardBroadside => {
            for row in 0..rows {
                let mut ray = vec![row * 3 + 2, row * 3 + 1];
                if has_deep && row == 2 {
                    ray.push(15);
                }
                ray.push(row * 3);
                rays.push(ray);
            }
        }
        BallisticArc::AftEnfilade => {
            for col in 0..3u8 {
                let mut ray = Vec::with_capacity(rows as usize + 1);
                for rev_r in (0..rows).rev() {
                    ray.push(rev_r * 3 + col);
                    if has_deep && rev_r == 2 && col == 1 {
                        ray.push(15);
                    }
                }
                rays.push(ray);
            }
        }
    }
    rays
}

// ============================= 4. Subsystem Combat Modifiers =============================

#[derive(Debug, Clone, Copy)]
pub struct RegionalCombatModifiers {
    pub firepower_scale_bp: u32,
    pub pd_scale_bp: u32,
    pub accel_scale_bp: u32,
    pub duty_cycle_scale_bp: u32,
    pub accuracy_and_cmd_scale_bp: u32,
    pub immobilized: bool,
    pub in_limp_home: bool,
}

/// Map an installed ship component (`ComponentCategory` + `subtype`) onto one of the 5 `DamageRegion`s.
pub fn map_part_to_damage_region(category: ComponentCategory, subtype: &str) -> DamageRegion {
    match category {
        ComponentCategory::Thruster => DamageRegion::ThrusterNozzles,
        ComponentCategory::Weapon if subtype.contains("point_defense") || subtype == "pd" => {
            DamageRegion::PointDefenseAirlocks
        }
        ComponentCategory::HullShell => DamageRegion::PointDefenseAirlocks,
        ComponentCategory::Weapon => DamageRegion::WeaponMounts,
        ComponentCategory::Reactor | ComponentCategory::Radiator => {
            DamageRegion::ThermalPowerTrunk
        }
        ComponentCategory::Control | ComponentCategory::Cabin => {
            DamageRegion::CommandBridgeSensors
        }
    }
}

pub fn compute_regional_combat_modifiers(
    state: Option<&ShipRegionalDamageState>,
) -> RegionalCombatModifiers {
    compute_regional_combat_modifiers_with_cfg(
        state,
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .combat_formulas
            .regional_damage_and_malfunction,
    )
}

fn compute_regional_combat_modifiers_with_params(
    state: Option<&ShipRegionalDamageState>,
    params: &RegionalCombatParams,
) -> RegionalCombatModifiers {
    let Some(st) = state else {
        return RegionalCombatModifiers {
            firepower_scale_bp: 10_000,
            pd_scale_bp: 10_000,
            accel_scale_bp: 10_000,
            duty_cycle_scale_bp: 10_000,
            accuracy_and_cmd_scale_bp: 10_000,
            immobilized: false,
            in_limp_home: false,
        };
    };

    let thr_bp = st.region_bp(DamageRegion::ThrusterNozzles) as u32;
    let wpn_bp = st.region_bp(DamageRegion::WeaponMounts) as u32;
    let pd_bp = st.region_bp(DamageRegion::PointDefenseAirlocks) as u32;
    let thm_bp = st.region_bp(DamageRegion::ThermalPowerTrunk) as u32;
    let cmd_bp = st.region_bp(DamageRegion::CommandBridgeSensors) as u32;

    let wpn_cap = params.rcfg.destroyed_weapon_firepower_cap_bp.min(10_000);
    let firepower_scale_bp = wpn_bp.clamp(wpn_cap, 10_000);
    let pd_scale_bp = pd_bp.clamp(0, 10_000);

    let thr_pct = (thr_bp / 100).min(100) as usize;
    let thm_pct = (thm_bp / 100).min(100) as usize;
    let cmd_pct = (cmd_bp / 100).min(100) as usize;

    let accel_scale_bp = if st.immobilized_for_boarding {
        params.immobilized_accel_bp
    } else if params.has_baked_subsys_luts[0] {
        params.subsys_accel_lut[thr_pct]
    } else if thr_bp <= THRUSTER_IMMOBILIZED_THRESHOLD_BP as u32 {
        1_000
    } else {
        (2_500 + (thr_bp * 7_500) / 10_000).clamp(1_500, 10_000)
    };

    let duty_cycle_scale_bp = if params.has_baked_subsys_luts[1] {
        params.subsys_duty_lut[thm_pct]
    } else {
        (3_500 + (thm_bp * 6_500) / 10_000).clamp(3_500, 10_000)
    };

    let accuracy_and_cmd_scale_bp = if params.has_baked_subsys_luts[2] {
        params.subsys_acc_lut[cmd_pct]
    } else {
        (4_200 + (cmd_bp * 5_800) / 10_000).clamp(4_200, 10_000)
    };

    RegionalCombatModifiers {
        firepower_scale_bp,
        pd_scale_bp,
        accel_scale_bp,
        duty_cycle_scale_bp,
        accuracy_and_cmd_scale_bp,
        immobilized: st.immobilized_for_boarding,
        in_limp_home: st.limp_home.is_some(),
    }
}

fn compute_regional_combat_modifiers_with_cfg(
    state: Option<&ShipRegionalDamageState>,
    rcfg: &sc_v2_data::types::RegionalDamageAndMalfunctionData,
) -> RegionalCombatModifiers {
    let Some(st) = state else {
        return RegionalCombatModifiers {
            firepower_scale_bp: 10_000,
            pd_scale_bp: 10_000,
            accel_scale_bp: 10_000,
            duty_cycle_scale_bp: 10_000,
            accuracy_and_cmd_scale_bp: 10_000,
            immobilized: false,
            in_limp_home: false,
        };
    };

    let thr_bp = st.region_bp(DamageRegion::ThrusterNozzles) as u32;
    let wpn_bp = st.region_bp(DamageRegion::WeaponMounts) as u32;
    let pd_bp = st.region_bp(DamageRegion::PointDefenseAirlocks) as u32;
    let thm_bp = st.region_bp(DamageRegion::ThermalPowerTrunk) as u32;
    let cmd_bp = st.region_bp(DamageRegion::CommandBridgeSensors) as u32;

    let wpn_cap = rcfg.destroyed_weapon_firepower_cap_bp.min(10_000);
    let firepower_scale_bp = wpn_bp.clamp(wpn_cap, 10_000);
    let pd_scale_bp = pd_bp.clamp(0, 10_000);

    let accel_scale_bp = if st.immobilized_for_boarding
        || thr_bp <= THRUSTER_IMMOBILIZED_THRESHOLD_BP as u32
    {
        1_000
    } else {
        (2_500 + (thr_bp * 7_500) / 10_000).clamp(1_500, 10_000)
    };
    let duty_cycle_scale_bp = (3_500 + (thm_bp * 6_500) / 10_000).clamp(3_500, 10_000);
    let accuracy_and_cmd_scale_bp = (4_200 + (cmd_bp * 5_800) / 10_000).clamp(4_200, 10_000);

    RegionalCombatModifiers {
        firepower_scale_bp,
        pd_scale_bp,
        accel_scale_bp,
        duty_cycle_scale_bp,
        accuracy_and_cmd_scale_bp,
        immobilized: st.immobilized_for_boarding,
        in_limp_home: st.limp_home.is_some(),
    }
}

/// Evaluate per-round component reliability malfunction probability (`bp`) via Lua-baked
/// `combat_malfunction_prob_1d` (`0` daily Lua VM calls!), falling back to Layer-1
/// `combat_formulas.regional_damage_and_malfunction` when `try_luts()` is absent.
#[inline]
pub(crate) fn eval_combat_malfunction_prob_bp_with_luts(
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    mcfg: &sc_v2_data::types::RegionalDamageAndMalfunctionData,
    eff_rel_bp: i64,
) -> i64 {
    luts.and_then(|l| l.eval_1d("combat_malfunction_prob_1d", eff_rel_bp))
        .unwrap_or_else(|| {
            let rel = eff_rel_bp.clamp(5_000, 10_000);
            let deficit = (mcfg.malfunction_rel_threshold_bp - rel).max(0);
            let scaled = round_div_i128(
                (deficit as i128) * (mcfg.malfunction_slope_num as i128),
                (mcfg.malfunction_slope_den.max(1)) as i128,
            ) as i64;
            scaled.clamp(0, mcfg.malfunction_max_prob_bp.max(0))
        })
}

#[inline]
pub fn eval_combat_malfunction_prob_bp(world: &WorldV2, eff_rel_bp: i64) -> i64 {
    let mcfg = &world.data().combat_formulas.regional_damage_and_malfunction;
    world
        .try_luts()
        .and_then(|l| l.eval_1d("combat_malfunction_prob_1d", eff_rel_bp))
        .unwrap_or_else(|| eval_combat_malfunction_prob_bp_with_luts(None, mcfg, eff_rel_bp))
}

/// Ultra-fast bit-exact equivalent of `compute_ship_combat_modifiers_with_params(...).immobilized`
/// for daily fleet movement & dispatch hot paths (skips weapon/PD/thermal/bridge scaling & params build).
#[inline]
pub(crate) fn is_ship_immobilized_fast(world: &WorldV2, ship_id: &str) -> bool {
    if world
        .assets
        .ship_damage_profiles
        .get(ship_id)
        .is_some_and(|st| st.immobilized_for_boarding)
    {
        return true;
    }
    if world
        .assets
        .ships
        .get(ship_id)
        .is_some_and(|s| crate::v2::wild_factions::is_non_civilized_owner(&s.owner))
    {
        return false;
    }
    if let Some(maint) = world.assets.ship_maintenance.get(ship_id) {
        let mut mapped_thrusters = 0u32;
        let mut operational_thrusters = 0u32;
        for part in &maint.active_parts {
            if map_part_to_damage_region(part.category, &part.subtype)
                == DamageRegion::ThrusterNozzles
            {
                mapped_thrusters += 1;
                if !matches!(
                    part.condition,
                    InstalledPartCondition::Destroyed | InstalledPartCondition::Scrapped
                ) {
                    operational_thrusters += 1;
                }
            }
        }
        return mapped_thrusters >= 1 && operational_thrusters == 0;
    }
    false
}

/// Authoritative ship combat modifier resolver combining 5-region structural damage (`ship_damage_profiles`)
/// with installed component malfunction & battle-destruction status (`ship_maintenance`),
/// backed by pre-extracted `RegionalCombatParams` (zero per-ship `format!` or JSON pointer walks!).
pub(crate) fn compute_ship_combat_modifiers_with_params(
    world: &WorldV2,
    params: &RegionalCombatParams,
    ship_id: &str,
) -> RegionalCombatModifiers {
    let rcfg = &params.rcfg;
    let wpn_cap = rcfg.destroyed_weapon_firepower_cap_bp.min(10_000);
    let pd_cap = rcfg.destroyed_pd_cap_bp.min(10_000);
    let thr_cap = rcfg.destroyed_thruster_accel_cap_bp.min(10_000);
    let thm_floor = rcfg.destroyed_thermal_duty_floor_bp.min(10_000);
    let non_civ_fp_min = rcfg.non_civ_min_firepower_scale_bp.min(10_000);
    let non_civ_acc_min = rcfg.non_civ_min_accel_scale_bp.min(10_000);

    let mut mods = compute_regional_combat_modifiers_with_params(
        world.assets.ship_damage_profiles.get(ship_id),
        params,
    );
    if world
        .assets
        .ships
        .get(ship_id)
        .is_some_and(|s| crate::v2::wild_factions::is_non_civilized_owner(&s.owner))
    {
        // Non-civilized alien bio-swarm & wild deep-space craft maintain minimum field combat readiness (cannot deadlock at 0 firepower).
        mods.firepower_scale_bp = mods.firepower_scale_bp.max(non_civ_fp_min);
        mods.accel_scale_bp = mods.accel_scale_bp.max(non_civ_acc_min);
        return mods;
    }
    if let Some(maint) = world.assets.ship_maintenance.get(ship_id) {
        let mut mapped_parts = [0u32; 5];
        let mut operational_parts = [0u32; 5];
        let mut any_malfunctioning = [false; 5];
        let mut perf_bp_sum = [0u64; 5];
        for part in &maint.active_parts {
            let idx = damage_region_idx(map_part_to_damage_region(part.category, &part.subtype));
            mapped_parts[idx] += 1;
            if !matches!(
                part.condition,
                InstalledPartCondition::Destroyed | InstalledPartCondition::Scrapped
            ) {
                operational_parts[idx] += 1;
                perf_bp_sum[idx] += u64::from(part.effective_perf_bp.clamp(thm_floor, 10_000));
                if part.condition == InstalledPartCondition::Malfunctioning {
                    any_malfunctioning[idx] = true;
                }
            }
        }

        for (idx, reg) in DamageRegion::ALL.into_iter().enumerate() {
            if mapped_parts[idx] >= 1 && operational_parts[idx] == 0 {
                match reg {
                    DamageRegion::WeaponMounts => {
                        mods.firepower_scale_bp = mods.firepower_scale_bp.min(wpn_cap);
                    }
                    DamageRegion::PointDefenseAirlocks => {
                        mods.pd_scale_bp = mods.pd_scale_bp.min(pd_cap);
                    }
                    DamageRegion::ThrusterNozzles => {
                        mods.accel_scale_bp = mods.accel_scale_bp.min(thr_cap);
                        mods.immobilized = true;
                    }
                    DamageRegion::ThermalPowerTrunk => {
                        mods.duty_cycle_scale_bp = mods.duty_cycle_scale_bp.min(thm_floor);
                    }
                    DamageRegion::CommandBridgeSensors => {
                        mods.accuracy_and_cmd_scale_bp =
                            mods.accuracy_and_cmd_scale_bp.min(4_800);
                    }
                }
            } else {
                if operational_parts[idx] > 0 {
                    let avg_perf_bp = (perf_bp_sum[idx] / u64::from(operational_parts[idx]))
                        .clamp(u64::from(thm_floor), 10_000)
                        as u32;
                    if avg_perf_bp < 10_000 {
                        let scale_by_maint = |cur: u32, floor: u32| -> u32 {
                            (((u64::from(cur) * u64::from(avg_perf_bp)) / 10_000) as u32)
                                .max(floor.min(cur))
                        };
                        match reg {
                            DamageRegion::WeaponMounts => {
                                mods.firepower_scale_bp =
                                    scale_by_maint(mods.firepower_scale_bp, wpn_cap);
                            }
                            DamageRegion::PointDefenseAirlocks => {
                                mods.pd_scale_bp = scale_by_maint(mods.pd_scale_bp, pd_cap);
                            }
                            DamageRegion::ThrusterNozzles => {
                                mods.accel_scale_bp =
                                    scale_by_maint(mods.accel_scale_bp, thr_cap);
                            }
                            DamageRegion::ThermalPowerTrunk => {
                                mods.duty_cycle_scale_bp =
                                    scale_by_maint(mods.duty_cycle_scale_bp, thm_floor);
                            }
                            DamageRegion::CommandBridgeSensors => {
                                mods.accuracy_and_cmd_scale_bp =
                                    scale_by_maint(mods.accuracy_and_cmd_scale_bp, 4_800);
                            }
                        }
                    }
                }
                if any_malfunctioning[idx] {
                    let cap_malfunction = |cur: u32, destroyed_floor: u32| -> u32 {
                        cur.saturating_sub(1_800).max(destroyed_floor.min(cur))
                    };
                    match reg {
                        DamageRegion::WeaponMounts => {
                            mods.firepower_scale_bp =
                                cap_malfunction(mods.firepower_scale_bp, wpn_cap);
                        }
                        DamageRegion::PointDefenseAirlocks => {
                            mods.pd_scale_bp = cap_malfunction(mods.pd_scale_bp, pd_cap);
                        }
                        DamageRegion::ThrusterNozzles => {
                            mods.accel_scale_bp =
                                cap_malfunction(mods.accel_scale_bp, thr_cap);
                        }
                        DamageRegion::ThermalPowerTrunk => {
                            mods.duty_cycle_scale_bp =
                                cap_malfunction(mods.duty_cycle_scale_bp, thm_floor);
                        }
                        DamageRegion::CommandBridgeSensors => {
                            mods.accuracy_and_cmd_scale_bp =
                                cap_malfunction(mods.accuracy_and_cmd_scale_bp, 4_800);
                        }
                    }
                }
            }
        }
    }
    mods
}

/// Authoritative ship combat modifier resolver combining 5-region structural damage (`ship_damage_profiles`)
/// with installed component malfunction & battle-destruction status (`ship_maintenance`).
pub fn compute_ship_combat_modifiers(
    world: &WorldV2,
    ship_id: &str,
) -> RegionalCombatModifiers {
    let params = RegionalCombatParams::from_world(world);
    compute_ship_combat_modifiers_with_params(world, &params, ship_id)
}

/// Resolve the dominant `TargetRegionDoctrine` across a side's participating fleets in a battle.
pub fn dominant_side_aim_doctrine<'a, I>(
    world: &WorldV2,
    fleet_ids_with_cmd: I,
) -> TargetRegionDoctrine
where
    I: IntoIterator<Item = (&'a str, u32)>,
{
    let mut tally: BTreeMap<TargetRegionDoctrine, u32> = BTreeMap::new();
    for (fid, cmd_w) in fleet_ids_with_cmd {
        let doc = world
            .assets
            .fleet_aim_doctrines
            .get(fid)
            .copied()
            .unwrap_or(TargetRegionDoctrine::Balanced);
        *tally.entry(doc).or_insert(0) += cmd_w.max(1);
    }
    // Prefer any explicitly chosen non-Balanced aiming doctrine if present; otherwise highest command weight.
    let mut best_focused: Option<(TargetRegionDoctrine, u32)> = None;
    let mut best_any: (TargetRegionDoctrine, u32) = (TargetRegionDoctrine::Balanced, 0);
    for (doc, w) in tally {
        if w > best_any.1 {
            best_any = (doc, w);
        }
        if doc != TargetRegionDoctrine::Balanced
            && best_focused.is_none_or(|(_, bw)| w > bw)
        {
            best_focused = Some((doc, w));
        }
    }
    best_focused.map(|(d, _)| d).unwrap_or(best_any.0)
}

// ============================= 5. Per-Round Regional Damage, Occlusion, Keel & LimpHome =============================

#[derive(Debug, Clone)]
pub struct RoundRegionalDamageOutcome {
    pub effective_next_hp_milli: i64,
    pub hull_destroyed: bool,
    pub depressurization_shock_casualties: i64,
    pub entered_limp_home: bool,
}

struct PreparedDeckDamage {
    deck_rt: crate::v2::ship::ShipDeckRuntimeState,
    projected_regions: [u16; 5],
    ord_destroyed: i64,
    deck_killed_by_origin: BTreeMap<String, i64>,
    rebuilt_ship_cohorts: Option<Vec<ship_cohorts::ShipOriginCohort>>,
}

struct PreparedShipCombatApply {
    chassis: BlockChassisTier,
    is_alien_bio_swarm: bool,
    has_modular_deck: bool,
    promenade_or_habitat_in_megabay: bool,
    hospital_cells: u8,
    state: ShipRegionalDamageState,
    newly_depressurized_count: usize,
    next_rem: i64,
    candidate_next_hp: i64,
    hull_destroyed: bool,
    maint_builder_corp_id: Option<String>,
    updated_maint: Option<crate::v2::types::ShipMaintenanceLedgerRecord>,
    telemetry_events: Vec<(String, u32)>,
    deck_out: Option<PreparedDeckDamage>,
}

enum PreparedShipCombatDamage {
    Noop(RoundRegionalDamageOutcome),
    Apply(Box<PreparedShipCombatApply>),
}

#[derive(Default)]
struct ShipCombatInputs {
    damage_profile: Option<ShipRegionalDamageState>,
    maint: Option<crate::v2::types::ShipMaintenanceLedgerRecord>,
    modular_deck: Option<crate::v2::ship::ShipDeckRuntimeState>,
}

/// Move a hit ship's own mutable combat sub-records out of `world.assets` by value so
/// `prepare_ship_regional_combat_damage` mutates them in place with ZERO clones (neither
/// `ShipDeckRuntimeState::clone`, `ShipMaintenanceLedgerRecord::clone`, nor
/// `ShipRegionalDamageState::clone`). Alien `ship_deck_states` are never removed here.
fn take_ship_combat_inputs(world: &mut WorldV2, ship_id: &str) -> ShipCombatInputs {
    let damage_profile = world.assets.ship_damage_profiles.remove(ship_id);
    let maint = world.assets.ship_maintenance.remove(ship_id);
    let modular_deck = if world
        .assets
        .ship_deck_states
        .get(ship_id)
        .is_some_and(|rt| rt.layout.alien.is_none())
    {
        world.assets.ship_deck_states.remove(ship_id)
    } else {
        None
    };
    ShipCombatInputs {
        damage_profile,
        maint,
        modular_deck,
    }
}

fn sync_ship_deck_if_needed(world: &mut WorldV2, ship_id: &str) {
    let Some(rt) = world
        .assets
        .ship_deck_states
        .get(ship_id)
        .filter(|rt| rt.layout.alien.is_none())
    else {
        return;
    };

    // Zero-allocation stack fast-path for ships with <= 8 distinct `(origin_planet, role)` keys (99.9%+ of hits).
    let mut entries: [Option<(&str, ship_cohorts::ShipCohortRole, i64)>; 8] = [None; 8];
    let mut len = 0usize;
    let mut overflow = false;
    if let Some(cs) = world.assets.ship_cohorts.get(ship_id) {
        for c in cs {
            if c.persons <= 0 {
                continue;
            }
            let key_o = c.origin_planet.as_str();
            let key_r = c.role;
            let mut found = false;
            for slot in entries[..len].iter_mut() {
                if let Some((o, r, sum)) = slot {
                    if *o == key_o && *r == key_r {
                        *sum += c.persons;
                        found = true;
                        break;
                    }
                }
            }
            if !found {
                if len < entries.len() {
                    entries[len] = Some((key_o, key_r, c.persons));
                    len += 1;
                } else {
                    overflow = true;
                    break;
                }
            }
        }
    }

    let needs_cell_sync = if !overflow {
        let mut mismatch = false;
        'cell_check: for v in rt.cell_cohorts.values() {
            for c in v {
                if c.persons <= 0 {
                    continue;
                }
                let key_o = c.origin_planet.as_str();
                let key_r = c.role;
                let mut found = false;
                for slot in entries[..len].iter_mut() {
                    if let Some((o, r, rem)) = slot {
                        if *o == key_o && *r == key_r {
                            *rem -= c.persons;
                            found = true;
                            break;
                        }
                    }
                }
                if !found {
                    mismatch = true;
                    break 'cell_check;
                }
            }
        }
        mismatch || entries[..len].iter().any(|s| s.is_some_and(|(_, _, rem)| rem != 0))
    } else {
        let mut expected_dist: BTreeMap<(&str, ship_cohorts::ShipCohortRole), i64> =
            BTreeMap::new();
        if let Some(cs) = world.assets.ship_cohorts.get(ship_id) {
            for c in cs {
                if c.persons > 0 {
                    *expected_dist
                        .entry((c.origin_planet.as_str(), c.role))
                        .or_default() += c.persons;
                }
            }
        }
        let mut cell_dist: BTreeMap<(&str, ship_cohorts::ShipCohortRole), i64> = BTreeMap::new();
        for v in rt.cell_cohorts.values() {
            for c in v {
                if c.persons > 0 {
                    *cell_dist
                        .entry((c.origin_planet.as_str(), c.role))
                        .or_default() += c.persons;
                }
            }
        }
        expected_dist != cell_dist
    };

    if needs_cell_sync {
        crate::v2::force_transfer::sync_ship_deck_cell_cohorts(world, ship_id);
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_ship_regional_combat_damage(
    world: &WorldV2,
    ship_id: &str,
    raw_dmg_submilli: i128,
    attacker_aim: TargetRegionDoctrine,
    attacker_total_cmd: u32,
    attacker_capital_count: u32,
    battle_round: u32,
    system_id: &str,
    params: &RegionalCombatParams,
    rules_data: &sc_v2_data::types::CompiledV2Data,
    rules_luts: &sc_v2_data::ops::lut::BakedLutBank,
    inputs: ShipCombatInputs,
    bp_grid_cache: Option<&BTreeMap<String, Option<CombatGridResolved>>>,
) -> PreparedShipCombatDamage {
    let Some(ship_snap) = world.assets.ships.get(ship_id) else {
        return PreparedShipCombatDamage::Noop(RoundRegionalDamageOutcome {
            effective_next_hp_milli: 0,
            hull_destroyed: false,
            depressurization_shock_casualties: 0,
            entered_limp_home: false,
        });
    };
    let max_hp = ship_snap.specs.max_hp_milli.max(1);
    if raw_dmg_submilli <= 0 {
        return PreparedShipCombatDamage::Noop(RoundRegionalDamageOutcome {
            effective_next_hp_milli: ship_snap.hp_milli,
            hull_destroyed: false,
            depressurization_shock_casualties: 0,
            entered_limp_home: false,
        });
    }

    let grid = resolve_combat_block_grid_with_cache(world, ship_snap, params, bp_grid_cache);
    let chassis = grid.chassis;
    let c_idx = chassis_idx(chassis);

    // Select directional ballistic arc from aiming doctrine + deterministic round seed:
    let mut rng = DetRng::from_parts(
        &world.map_seed,
        ship_id,
        world
            .clock
            .day
            .wrapping_mul(31)
            .wrapping_add(battle_round as u64),
    );
    let arc = match attacker_aim {
        TargetRegionDoctrine::ThrusterNozzles => BallisticArc::AftEnfilade,
        TargetRegionDoctrine::PointDefenseAirlocks => {
            if rng.next_u64() % 2 == 0 {
                BallisticArc::PortBroadside
            } else {
                BallisticArc::StarboardBroadside
            }
        }
        TargetRegionDoctrine::CommandBridgeSensors | TargetRegionDoctrine::WeaponMounts => {
            if battle_round % 3 == 0 {
                BallisticArc::PortBroadside
            } else {
                BallisticArc::FrontalBow
            }
        }
        TargetRegionDoctrine::ThermalPowerTrunk => {
            if battle_round % 2 == 0 {
                BallisticArc::PortBroadside
            } else {
                BallisticArc::StarboardBroadside
            }
        }
        TargetRegionDoctrine::Balanced => match (rng.next_u64() % 4) as u8 {
            0 | 1 => BallisticArc::FrontalBow,
            2 => BallisticArc::PortBroadside,
            _ => BallisticArc::StarboardBroadside,
        },
    };

    // --- 1. In-Combat Installed Component Reliability Stress & Malfunction (`ship_maintenance`) ---
    let mut maint_builder_corp_id: Option<String> = None;
    let mut updated_maint: Option<crate::v2::types::ShipMaintenanceLedgerRecord> = inputs.maint;
    let mut telemetry_events: Vec<(String, u32)> = Vec::new();
    let mut malfunction_regions: Vec<(DamageRegion, String, i64)> = Vec::new();

    if let Some(ref mut maint) = updated_maint {
        let builder_cid = maint.builder_corp_id.clone();
        for part in &mut maint.active_parts {
            if part.condition != InstalledPartCondition::Active {
                continue;
            }
            if battle_round == 1 || battle_round % 4 == 0 {
                telemetry_events.push((part.component_id.clone(), 1u32));
            }
            let maint_rel_penalty =
                (10_000i64 - i64::from(part.maint_funding_bp.min(10_000))) / 5;
            let eff_rel = (part.reliability_bp as i64
                - (part.wear_bp as i64) / 2
                - maint_rel_penalty)
                .clamp(4_500, 9_950);
            let hazard_bp = eval_combat_malfunction_prob_bp_with_luts(
                Some(rules_luts),
                &params.rcfg,
                eff_rel,
            )
            .max(0) as u64;
            if hazard_bp > 0 && (rng.next_u64() % 10_000) < hazard_bp {
                part.condition = InstalledPartCondition::Malfunctioning;
                part.wear_bp = (part.wear_bp + 600).min(10_000);
                maint.combat_malfunctions_suffered += 1;
                telemetry_events.push((part.component_id.clone(), 2u32));
                malfunction_regions.push((
                    map_part_to_damage_region(part.category, &part.subtype),
                    part.component_name.clone(),
                    eff_rel,
                ));
            }
        }
        maint_builder_corp_id = Some(builder_cid);
    }

    let (act_max_int, act_thr_immob, act_pd_breach, act_pd_cells) = params.thresholds();
    let mut state = inputs.damage_profile.unwrap_or_default();

    if !malfunction_regions.is_empty() {
        let malf_drop = params.malf_drop_bp;
        let mut names = Vec::with_capacity(malfunction_regions.len());
        for &(reg, ref comp_name, eff_rel) in &malfunction_regions {
            let cur_reg_bp = state.region_bp(reg);
            state
                .region_integrity_bp
                .insert(reg, cur_reg_bp.saturating_sub(malf_drop));
            names.push(format!(
                "{}({}.{}%)",
                comp_name,
                eff_rel / 100,
                (eff_rel % 100).abs() / 10
            ));
        }
        state.refresh_threshold_flags_with_thresholds(
            act_max_int,
            act_thr_immob,
            act_pd_breach,
            act_pd_cells,
        );
        state.last_damage_note_zh = Some(format!(
            "战时高热过载触发「{}」可靠性故障停机",
            names.join("、")
        ));
    }

    let rays = &params.directional_rays[c_idx][ballistic_arc_idx(arc)];
    let ray_count = rays.len().max(1) as i128;
    let raw_hp_dmg_bp = round_div_i128(raw_dmg_submilli * 10_000, (max_hp as i128) * 1_000).max(1);
    let km_idx = keel_mat_idx(grid.keel_material);

    let hull_dmg_mult_bp: i128 = if attacker_aim == TargetRegionDoctrine::Balanced {
        10_000
    } else {
        params.focused_hull_bp
    };
    let precision_subsys_boost_bp: i128 = if attacker_aim == TargetRegionDoctrine::Balanced {
        10_000
    } else {
        params.focused_subsys_bp
    };

    let mut newly_depressurized_cells: BTreeSet<u8> = BTreeSet::new();
    let mut reactor_citadel_breached = false;

    state.refresh_threshold_flags_with_thresholds(
        act_max_int,
        act_thr_immob,
        act_pd_breach,
        act_pd_cells,
    );

    let mut region_loss_acc = [0i128; 5];
    let focused = attacker_aim.focused_region();

    let mut rw_inline = [0i128; 8];
    let mut rw_heap = Vec::new();
    let ray_weights: &mut [i128] = if rays.len() <= rw_inline.len() {
        &mut rw_inline[..rays.len()]
    } else {
        rw_heap.resize(rays.len(), 0);
        &mut rw_heap
    };

    let mut total_ray_w: i128 = 0;
    for (r_idx, ray) in rays.iter().enumerate() {
        let mut w: i128 = params.ray_base_w;
        if let Some(target_reg) = focused {
            for (depth, &cid) in ray.iter().enumerate() {
                let c = &grid.cells[cid as usize];
                if c.primary_region == Some(target_reg) {
                    w += if depth == 0 {
                        params.ray_outer_bonus
                    } else {
                        params.ray_deep_bonus
                    };
                }
            }
        }
        ray_weights[r_idx] = w;
        total_ray_w += w;
    }
    let total_ray_w = total_ray_w.max(1);

    let grid_impact_mult_bp: i128 = if focused.is_some() {
        params.grid_imp_focused
    } else {
        params.grid_imp_bal
    };
    let total_grid_impact_bp =
        round_div_i128(raw_hp_dmg_bp * ray_count * grid_impact_mult_bp, 10_000).max(ray_count);

    let neighbors_of = &params.chassis_neighbors[c_idx];

    for (r_idx, ray) in rays.iter().enumerate() {
        let rw = ray_weights[r_idx];
        let mut rem_ray_bp = round_div_i128(total_grid_impact_bp * rw, total_ray_w);
        for &cid in ray {
            if rem_ray_bp <= 0 {
                break;
            }
            let cell = &grid.cells[cid as usize];
            let Some(sh) = cell.shell else {
                continue;
            };
            let sh_i = shell_idx(sh);
            let already_breached = state.breached_cells.contains(&cid);
            let intact_abs = params.absorb_table[sh_i];
            let absorb_bp = if already_breached {
                intact_abs / 2
            } else {
                intact_abs
            };
            if absorb_bp == 0 {
                continue;
            }

            let absorbed = round_div_i128(rem_ray_bp * absorb_bp, 10_000).max(1);
            rem_ray_bp = (rem_ray_bp - absorbed).max(0);

            let prev_cell_dmg = state.cell_damage_bp.get(&cid).copied().unwrap_or(0) as i128;
            let next_cell_dmg = (prev_cell_dmg + absorbed).min(10_000) as u16;
            state.cell_damage_bp.insert(cid, next_cell_dmg);

            let thresh = params.breach_matrix[sh_i][km_idx];
            if next_cell_dmg >= thresh {
                state.breached_cells.insert(cid);
                if cell.fitout == Some(FitOutKind::FusionReactorCore) {
                    reactor_citadel_breached = true;
                }
                if sh == HullShellKind::OpenMegaBay {
                    let mut queue = VecDeque::new();
                    for &cov_id in cell.covered_cells.as_slice() {
                        queue.push_back(cov_id);
                    }
                    queue.push_back(cid);
                    while let Some(cur_id) = queue.pop_front() {
                        if state.depressurized_cells.insert(cur_id) {
                            newly_depressurized_cells.insert(cur_id);
                        }
                        for &nb in &neighbors_of[cur_id as usize] {
                            if grid.cells[nb as usize].shell == Some(HullShellKind::OpenMegaBay)
                                && !state.depressurized_cells.contains(&nb)
                            {
                                queue.push_back(nb);
                            }
                        }
                    }
                }
            }

            if let Some(reg) = cell.primary_region {
                let focus_mult: i128 = if focused == Some(reg) {
                    precision_subsys_boost_bp
                } else if focused.is_some() {
                    6_000
                } else {
                    10_000
                };
                let reg_hit = round_div_i128(absorbed * focus_mult, 10_000 * 2);
                region_loss_acc[damage_region_idx(reg)] += reg_hit;
            }
        }
    }

    if raw_hp_dmg_bp > 0 {
        if let Some(target_reg) = focused {
            let min_focus = if raw_hp_dmg_bp >= 15 {
                195
            } else {
                raw_hp_dmg_bp * 8
            };
            let direct_focus_loss =
                round_div_i128(raw_hp_dmg_bp * params.direct_focus_bp, 10_000).max(min_focus);
            region_loss_acc[damage_region_idx(target_reg)] += direct_focus_loss;
        } else {
            let spread = (raw_hp_dmg_bp / 4).max(4);
            for r in [
                DamageRegion::WeaponMounts,
                DamageRegion::PointDefenseAirlocks,
                DamageRegion::ThermalPowerTrunk,
            ] {
                region_loss_acc[damage_region_idx(r)] += spread;
            }
        }
    }

    for (idx, reg) in DamageRegion::ALL.into_iter().enumerate() {
        let delta = region_loss_acc[idx];
        if delta > 0 {
            let cur = state.region_bp(reg) as i128;
            let next = (cur - delta).clamp(0, act_max_int as i128) as u16;
            state.region_integrity_bp.insert(reg, next);
        }
    }
    state.refresh_threshold_flags_with_thresholds(
        act_max_int,
        act_thr_immob,
        act_pd_breach,
        act_pd_cells,
    );

    let has_modular_deck = inputs.modular_deck.is_some();

    let scaled_dmg_sub = round_div_i128(raw_dmg_submilli * hull_dmg_mult_bp, 10_000);
    let (prev_hp, prev_rem, fuel_bp) = (
        ship_snap.hp_milli,
        ship_snap.damage_remainder,
        ship_snap.fuel_ratio_bp,
    );
    let total_sub = (prev_rem as i128) + scaled_dmg_sub;
    let hp_loss = (total_sub / 1_000) as i64;
    let next_rem = (total_sub % 1_000) as i64;
    let mut candidate_next_hp = (prev_hp - hp_loss).max(0);

    let shear_stiff_bonus = (grid.honeycomb_cells as i128) * params.hc_stiff
        + (grid.citadel_cells as i128) * params.cit_stiff;
    let mat_keel_mult_bp: i128 = params.mat_mult_bp[km_idx];
    let girder_bonus_bp: i128 = if grid.reinforce_steel_girders {
        params.girder_stiff_bp
    } else {
        0
    };
    let chassis_keel_floor_bp = params.chassis_keel_floor_bp[c_idx];

    let is_alien_bio_swarm = crate::v2::wild_factions::is_non_civilized_owner(&ship_snap.owner);
    let has_medium_escape_route = !is_alien_bio_swarm
        && matches!(chassis, BlockChassisTier::Medium)
        && fuel_bp > 0
        && !state.immobilized_for_boarding
        && has_limp_home_escape_route(world, ship_snap, system_id);

    let mut hull_destroyed = false;
    if is_alien_bio_swarm {
        // Alien biological organisms cannot be boarded by human Marines and do not limp home
        // to drydocks: carapace integrity wears down and shatters as soon as HP reaches 0.
        let wear = ((raw_hp_dmg_bp * 85) / 100).max(40) as u16;
        state.keel_integrity_bp = state.keel_integrity_bp.saturating_sub(wear);
        if candidate_next_hp == 0 {
            state.keel_integrity_bp = 0;
            hull_destroyed = true;
        }
    } else {
        match chassis {
            BlockChassisTier::Titan => {
                // Master Spec §6.2: Titan structural keel destruction rate MUST be < 1% in conventional
                // solo/small-fleet combat! Only overwhelming multi-fleet siege (`attacker_total_cmd >= 48`
                // or `>= 4` enemy Capital warships pounding an exposed core) or catastrophic reactor cook-off
                // under heavy siege can fracture a Titan's main load-bearing keel to 0!
                let under_multi_fleet_siege =
                    attacker_total_cmd >= 48 || attacker_capital_count >= 4;
                let cookoff_detonation = reactor_citadel_breached
                    && grid.has_cookoff_risk
                    && state.region_bp(DamageRegion::ThermalPowerTrunk) == 0
                    && attacker_total_cmd >= 28;

                let resist_div =
                    ((28_000 + shear_stiff_bonus + girder_bonus_bp) * mat_keel_mult_bp) / 10_000;
                let raw_keel_wear = ((raw_hp_dmg_bp * 1_200) / resist_div.max(1_000)).max(0);

                if under_multi_fleet_siege || cookoff_detonation {
                    let siege_wear = if cookoff_detonation {
                        raw_keel_wear + 2_200
                    } else {
                        (raw_keel_wear * 4).max(180)
                    };
                    state.keel_integrity_bp =
                        state.keel_integrity_bp.saturating_sub(siege_wear as u16);
                } else {
                    // Conventional solo/small-fleet gunfire strips outer blocks & subsystems,
                    // while DeepCore #15 + Honeycomb/Citadel spine holds >= 6,500 bp!
                    let next_k = state
                        .keel_integrity_bp
                        .saturating_sub((raw_keel_wear as u16).min(35))
                        .max(6_500);
                    state.keel_integrity_bp = next_k;
                }

                if state.keel_integrity_bp > 0 {
                    let floor_hp =
                        ((max_hp as i128 * chassis_keel_floor_bp) / 10_000).max(1) as i64;
                    candidate_next_hp = candidate_next_hp.max(floor_hp);
                } else {
                    candidate_next_hp = 0;
                    hull_destroyed = true;
                }
            }
            BlockChassisTier::Capital => {
                // Capital (`Battleship`) keel: absorbs heavy naval punishment so battered flagships
                // either LimpHome (when thrusters > 1,200 bp) or survive immobilized for Marine boarding!
                // Only sustained multi-fleet siege (`attacker_total_cmd >= 28` or 0-fuel cornered siege)
                // or unbuffered reactor cook-off can shatter `keel_integrity_bp` to 0.
                let resist_div =
                    ((14_000 + shear_stiff_bonus + girder_bonus_bp) * mat_keel_mult_bp) / 10_000;
                let base_wear = ((raw_hp_dmg_bp * 1_800) / resist_div.max(1_000)).max(8);
                let cookoff = reactor_citadel_breached
                    && grid.has_cookoff_risk
                    && state.region_bp(DamageRegion::ThermalPowerTrunk) == 0;
                let heavy_siege = attacker_total_cmd >= 28
                    || (fuel_bp == 0 && candidate_next_hp == 0 && attacker_total_cmd >= 16);

                if cookoff {
                    state.keel_integrity_bp = state
                        .keel_integrity_bp
                        .saturating_sub((base_wear as u16).saturating_add(2_600));
                } else if heavy_siege {
                    state.keel_integrity_bp = state
                        .keel_integrity_bp
                        .saturating_sub((base_wear as u16).saturating_mul(3).max(450));
                } else {
                    // Normal engagement: keel holds above 3,200 bp so ship either Limps Home or awaits boarding!
                    state.keel_integrity_bp = state
                        .keel_integrity_bp
                        .saturating_sub((base_wear as u16).min(140))
                        .max(3_200);
                }

                if state.keel_integrity_bp > 0 {
                    let floor_hp =
                        ((max_hp as i128 * chassis_keel_floor_bp) / 10_000).max(1) as i64;
                    candidate_next_hp = candidate_next_hp.max(floor_hp);
                } else {
                    candidate_next_hp = 0;
                    hull_destroyed = true;
                }
            }
            BlockChassisTier::Medium => {
                // Medium (`Cruiser` / `Colony`): if it still has fuel & residual thrust (`> 1,200 bp`)
                // and an escape route exists, its keel holds through the blow so it can disengage into `LimpHome`!
                // If cornered with 0 fuel or immobilized, sustained gunfire fractures the keel to 0.
                let can_escape_port = !state.immobilized_for_boarding && has_medium_escape_route;
                let wear = ((raw_hp_dmg_bp * 45) / 100).max(25) as u16;
                if can_escape_port {
                    state.keel_integrity_bp =
                        state.keel_integrity_bp.saturating_sub(wear).max(2_000);
                    let floor_hp =
                        ((max_hp as i128 * chassis_keel_floor_bp) / 10_000).max(1) as i64;
                    candidate_next_hp = candidate_next_hp.max(floor_hp);
                } else {
                    state.keel_integrity_bp =
                        state.keel_integrity_bp.saturating_sub(wear.max(900));
                    if candidate_next_hp == 0 {
                        state.keel_integrity_bp = 0;
                        hull_destroyed = true;
                    }
                }
            }
            BlockChassisTier::Small => {
                let wear = ((raw_hp_dmg_bp * 85) / 100).max(40) as u16;
                state.keel_integrity_bp = state.keel_integrity_bp.saturating_sub(wear);
                if candidate_next_hp == 0 {
                    state.keel_integrity_bp = 0;
                    hull_destroyed = true;
                }
            }
        }
    }

    // --- 2. Battle Component Damage (`Active -> Damaged`) & Destruction (`-> Destroyed`, Ceasing Maintenance Billing!) ---
    if let Some(ref mut maint) = updated_maint {
        if hull_destroyed {
            for part in &mut maint.active_parts {
                if part.condition != InstalledPartCondition::Scrapped
                    && part.condition != InstalledPartCondition::Destroyed
                {
                    part.condition = InstalledPartCondition::Destroyed;
                    part.last_month_upkeep_paid = Milli::ZERO;
                    maint.destroyed_parts_count += part.quantity;
                }
            }
        } else {
            let mut cur_region_bps = [MAX_INTEGRITY_BP; 5];
            for (idx, r) in DamageRegion::ALL.into_iter().enumerate() {
                cur_region_bps[idx] = state.region_bp(r);
            }
            let part_destroy_bp = params.part_destroy_bp;
            let part_dmg_bp = params.part_dmg_bp;
            for part in &mut maint.active_parts {
                if !part.condition.bills_monthly_upkeep() {
                    continue;
                }
                let reg = map_part_to_damage_region(part.category, &part.subtype);
                let reg_bp = cur_region_bps[damage_region_idx(reg)];
                if reg_bp <= part_destroy_bp {
                    part.condition = InstalledPartCondition::Destroyed;
                    part.last_month_upkeep_paid = Milli::ZERO;
                    maint.destroyed_parts_count += part.quantity;
                } else if reg_bp <= part_dmg_bp && part.condition == InstalledPartCondition::Active
                {
                    part.condition = InstalledPartCondition::Damaged;
                    part.wear_bp = (part.wear_bp + 350).min(10_000);
                }
            }
        }
    }

    // --- [multideck-ship-v2] Per-compartment 7-step penetration & single-deduction ordnance sync ---
    // Guarded strictly to human `ImperialModular` hulls (`alien.is_none()`): non-human wild/swarm hulls
    // stay on fast calibrated 5-region `FrozenShipSpecs` in space gunfire (closes Codex B2 / PA-B1!).
    let deck_out = if !hull_destroyed {
        inputs.modular_deck.map(|mut deck_rt| {
            let mut sec_accum = BTreeMap::new();
            let det_seed = world.clock.day.wrapping_mul(1_000_003)
                ^ (raw_dmg_submilli as u64)
                ^ (ship_id
                    .bytes()
                    .fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)));
            let channel = match attacker_aim {
                TargetRegionDoctrine::ThermalPowerTrunk => crate::v2::ship::WeaponChannel::Thermal,
                TargetRegionDoctrine::PointDefenseAirlocks => {
                    crate::v2::ship::WeaponChannel::Missile
                }
                _ => crate::v2::ship::WeaponChannel::Kinetic,
            };
            let delta = crate::v2::ship::resolve_hit_packet_with_data(
                rules_data,
                rules_luts,
                &mut deck_rt,
                crate::v2::ship::HitPacket {
                    day: world.clock.day,
                    channel,
                    pen_milli: (max_hp / 4).max(20_000),
                    energy_submilli: raw_dmg_submilli,
                    aim_doctrine: attacker_aim,
                    det_seed,
                },
                &mut sec_accum,
            );
            let ord_destroyed = delta.ordnance_destroyed_milli;
            let (deck_killed_by_origin, rebuilt_ship_cohorts) = if !delta.killed_by_origin.is_empty()
            {
                let mut surviving: Vec<ship_cohorts::ShipOriginCohort> = deck_rt
                    .cell_cohorts
                    .values()
                    .flat_map(|v| v.iter().cloned())
                    .collect();
                ship_cohorts::normalize_cohorts(&mut surviving);
                (delta.killed_by_origin, Some(surviving))
            } else {
                (BTreeMap::new(), None)
            };
            if deck_rt.dirty_networks {
                crate::v2::ship::recompute_end_of_round_systems_with_data(
                    rules_data,
                    rules_luts,
                    &mut deck_rt,
                );
            }
            let mut tmp_proj = ShipRegionalDamageState::new();
            crate::v2::ship::project_to_five_region_damage_with_data(
                rules_data,
                &deck_rt,
                &mut tmp_proj,
            );
            let mut projected_regions = [MAX_INTEGRITY_BP; 5];
            for (idx, reg) in DamageRegion::ALL.into_iter().enumerate() {
                projected_regions[idx] = tmp_proj.region_bp(reg);
            }
            PreparedDeckDamage {
                deck_rt,
                projected_regions,
                ord_destroyed,
                deck_killed_by_origin,
                rebuilt_ship_cohorts,
            }
        })
    } else {
        None
    };

    PreparedShipCombatDamage::Apply(Box::new(PreparedShipCombatApply {
        chassis,
        is_alien_bio_swarm,
        has_modular_deck,
        promenade_or_habitat_in_megabay: grid.promenade_or_habitat_in_megabay,
        hospital_cells: grid.hospital_cells,
        state,
        newly_depressurized_count: newly_depressurized_cells.len(),
        next_rem,
        candidate_next_hp,
        hull_destroyed,
        maint_builder_corp_id,
        updated_maint,
        telemetry_events,
        deck_out,
    }))
}

fn commit_ship_regional_combat_damage(
    world: &mut WorldV2,
    ship_id: &str,
    prepared: PreparedShipCombatDamage,
    system_id: &str,
    params: &RegionalCombatParams,
    rules_data: &sc_v2_data::types::CompiledV2Data,
    rules_luts: &sc_v2_data::ops::lut::BakedLutBank,
) -> RoundRegionalDamageOutcome {
    let PreparedShipCombatApply {
        chassis,
        is_alien_bio_swarm,
        has_modular_deck,
        promenade_or_habitat_in_megabay,
        hospital_cells,
        state,
        newly_depressurized_count,
        next_rem,
        candidate_next_hp,
        hull_destroyed,
        maint_builder_corp_id,
        updated_maint,
        telemetry_events,
        deck_out,
    } = match prepared {
        PreparedShipCombatDamage::Noop(out) => return out,
        PreparedShipCombatDamage::Apply(boxed) => *boxed,
    };

    let (act_max_int, act_thr_immob, act_pd_breach, act_pd_cells) = params.thresholds();

    if !hull_destroyed {
        world
            .assets
            .ship_damage_profiles
            .insert(ship_id.to_string(), state);
    }

    let mut depressurization_shock_casualties: i64 = 0;
    if !has_modular_deck && newly_depressurized_count > 0 {
        let total_onboard = ship_cohorts::total_shipboard_persons(world, ship_id);
        if total_onboard > 0 {
            let base_rate_per_cell_bp: i128 = if promenade_or_habitat_in_megabay {
                params.decomp_mega_bp
            } else {
                params.decomp_std_bp
            };
            let hospital_mult_bp: i128 = if hospital_cells > 0 {
                params.hosp_cas_mult
            } else {
                10_000
            };
            let raw_shock = round_div_i128(
                (total_onboard as i128)
                    * (newly_depressurized_count as i128)
                    * base_rate_per_cell_bp
                    * hospital_mult_bp,
                10_000 * 10_000,
            )
            .max(1) as i64;
            if let Ok(lost_map) =
                ship_cohorts::apply_cohort_casualties_by_origin(world, ship_id, raw_shock)
            {
                depressurization_shock_casualties = lost_map.values().copied().sum();
            }
        }
    }

    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.damage_remainder = next_rem;
        sh.hp_milli = candidate_next_hp;
    }

    // Check Outcome 1 (`LimpHome` trigger) for surviving non-swarm Medium / Capital / Titan hulls!
    let mut entered_limp_home = false;
    if !hull_destroyed
        && !is_alien_bio_swarm
        && matches!(
            chassis,
            BlockChassisTier::Medium | BlockChassisTier::Capital | BlockChassisTier::Titan
        )
    {
        entered_limp_home = maybe_initiate_limp_home_with_params(world, ship_id, system_id, params);
    }

    if let Some(maint) = updated_maint {
        world
            .assets
            .ship_maintenance
            .insert(ship_id.to_string(), maint);
    }
    if let Some(ref builder_corp_id) = maint_builder_corp_id {
        if let Some(corp) = world.corps.get_mut(builder_corp_id) {
            for (comp_id, add_combat) in telemetry_events {
                crate::v2::corp_science::record_component_operating_telemetry_with_bundle(
                    &mut corp.science,
                    rules_data,
                    rules_luts,
                    &comp_id,
                    0,
                    add_combat,
                    0,
                );
            }
        }
    }

    if !hull_destroyed {
        if let Some(deck_dmg) = deck_out {
            world
                .assets
                .ship_deck_states
                .insert(ship_id.to_string(), deck_dmg.deck_rt);
            if let Some(prof) = world.assets.ship_damage_profiles.get_mut(ship_id) {
                for (idx, reg) in DamageRegion::ALL.into_iter().enumerate() {
                    prof.region_integrity_bp
                        .insert(reg, deck_dmg.projected_regions[idx]);
                }
                prof.refresh_threshold_flags_with_thresholds(
                    act_max_int,
                    act_thr_immob,
                    act_pd_breach,
                    act_pd_cells,
                );
            }
            if !deck_dmg.deck_killed_by_origin.is_empty()
                && world.assets.ship_cohorts.contains_key(ship_id)
            {
                let mut validated_origins: BTreeMap<String, String> = BTreeMap::new();
                let mut all_valid = true;
                for (origin_planet, &lost) in &deck_dmg.deck_killed_by_origin {
                    if lost <= 0 {
                        continue;
                    }
                    if let Some(pol_id) =
                        ship_cohorts::find_polity_for_origin_pool(world, origin_planet)
                    {
                        let has_room = world
                            .polities
                            .get(&pol_id)
                            .and_then(|p| p.pop_pools.get(origin_planet))
                            .is_some_and(|pool| pool.assigned_ship_persons >= lost);
                        if has_room {
                            validated_origins.insert(origin_planet.clone(), pol_id);
                        } else {
                            all_valid = false;
                            break;
                        }
                    } else {
                        all_valid = false;
                        break;
                    }
                }
                if all_valid {
                    let surviving = deck_dmg.rebuilt_ship_cohorts.unwrap_or_default();
                    let next_nav = ship_cohorts::naval_crew_persons(&surviving) as u32;
                    if surviving.is_empty() {
                        world.assets.ship_cohorts.remove(ship_id);
                    } else {
                        world
                            .assets
                            .ship_cohorts
                            .insert(ship_id.to_string(), surviving);
                    }
                    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                        sh.crew_assigned = next_nav;
                    }
                    let mut committed_killed = 0i64;
                    let mut policy_events: Vec<(String, String, i64)> = Vec::new();
                    for (origin_planet, &lost) in &deck_dmg.deck_killed_by_origin {
                        if lost <= 0 {
                            continue;
                        }
                        if let Some(pol_id) = validated_origins.get(origin_planet).cloned() {
                            let mut delta_pop = 0i64;
                            if let Some(pol) = world.polities.get_mut(&pol_id) {
                                if let Some(pool) = pol.pop_pools.get_mut(origin_planet) {
                                    let prev_total = pool.total_persons();
                                    pool.assigned_ship_persons -= lost;
                                    let next_total = pool.total_persons();
                                    delta_pop = prev_total
                                        .div_euclid(crate::v2::types::PERSONS_PER_POP)
                                        - next_total
                                            .div_euclid(crate::v2::types::PERSONS_PER_POP);
                                }
                            }
                            if delta_pop > 0 {
                                if let Some(pl) = world.galaxy.planets.get_mut(origin_planet) {
                                    pl.population = (pl.population - delta_pop).max(0);
                                }
                            }
                            committed_killed += lost;
                            policy_events.push((pol_id, origin_planet.clone(), lost));
                        }
                    }
                    for (pol_id, origin_planet, take) in policy_events {
                        super::policy::record_casualties(world, &pol_id, &origin_planet, take);
                    }
                    crate::v2::ground_warfare::reconcile_ship_ground_slices(world, ship_id);
                    depressurization_shock_casualties += committed_killed;
                } else {
                    crate::v2::force_transfer::sync_ship_deck_cell_cohorts(world, ship_id);
                }
            }
            if deck_dmg.ord_destroyed > 0 {
                if let Some(sc) = world.assets.space_cities.get_mut(ship_id) {
                    sc.supply_hold.ordnance_milli = (sc.supply_hold.ordnance_milli
                        - Milli(deck_dmg.ord_destroyed))
                    .max(Milli::ZERO);
                }
            }
        }
    }

    if hull_destroyed {
        world.assets.ship_damage_profiles.remove(ship_id);
        // Preserve alien `ship_deck_states` until `finalize_ship_removal` extracts soul/salvage state (closes Codex B2!).
        if world
            .assets
            .ship_deck_states
            .get(ship_id)
            .is_none_or(|rt| rt.layout.alien.is_none())
        {
            world.assets.ship_deck_states.remove(ship_id);
        }
    }

    RoundRegionalDamageOutcome {
        effective_next_hp_milli: candidate_next_hp,
        hull_destroyed,
        depressurization_shock_casualties,
        entered_limp_home,
    }
}

/// Parallel per-ship regional combat damage resolution across all damaged ships on ONE battle side
/// (mutually non-hostile ships), invoking `post_ship(world, idx, &outcome)` right after each ship's
/// sequential deterministic commit so every global pool/policy/fleet mutation occurs in the EXACT
/// chronological order of sequential execution (100% bit-exact `1T == NT` parity!).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_side_regional_combat_damage_batch_with_post_hook(
    world: &mut WorldV2,
    batch: &[(String, i128)],
    attacker_aim: TargetRegionDoctrine,
    attacker_total_cmd: u32,
    attacker_capital_count: u32,
    battle_round: u32,
    system_id: &str,
    params: &RegionalCombatParams,
    mut post_ship: impl FnMut(&mut WorldV2, usize, &RoundRegionalDamageOutcome),
) -> Vec<RoundRegionalDamageOutcome> {
    if batch.is_empty() {
        return Vec::new();
    }
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");

    let mut modular_hits = 0usize;
    let can_parallel = if batch.len() < 3 {
        false
    } else {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut all_distinct = true;
        let mut any_rebel_house_ship = false;
        for (sid, dmg) in batch {
            if !seen.insert(sid.as_str()) {
                all_distinct = false;
                break;
            }
            if *dmg > 0
                && world
                    .assets
                    .ship_deck_states
                    .get(sid.as_str())
                    .is_some_and(|rt| rt.layout.alien.is_none())
            {
                modular_hits += 1;
            }
            if let Some(sh) = world.assets.ships.get(sid.as_str()) {
                if let (OwnerId::Polity(ref pid), Some(ref fid)) = (&sh.owner, &sh.fleet_id) {
                    if world
                        .polities
                        .get(pid)
                        .and_then(|p| p.fleets.get(fid))
                        .and_then(|f| f.owner_house.as_ref())
                        .and_then(|hid| world.governance.houses.get(hid))
                        .is_some_and(|h| h.stance == HouseStance::Revolting)
                    {
                        any_rebel_house_ship = true;
                        break;
                    }
                }
            }
        }
        all_distinct && !any_rebel_house_ship && (batch.len() >= 8 || modular_hits >= 3)
    };

    // Per-batch blueprint block-grid cache: resolves each distinct non-overridden blueprint at most once
    // across all hit ships on this side, eliminating repeated `world.corps` scans and grid builds.
    let bp_grid_cache: Option<BTreeMap<String, Option<CombatGridResolved>>> = if batch.len() >= 2 {
        let mut map: BTreeMap<String, Option<CombatGridResolved>> = BTreeMap::new();
        for (sid, dmg) in batch {
            if *dmg <= 0 {
                continue;
            }
            let Some(sh) = world.assets.ships.get(sid.as_str()) else {
                continue;
            };
            if world.assets.ship_block_layouts.contains_key(sid.as_str())
                || world
                    .assets
                    .ship_fitouts
                    .get(sid.as_str())
                    .is_some_and(|m| !m.is_empty())
                || map.contains_key(&sh.blueprint_id)
            {
                continue;
            }
            let resolved = world
                .corps
                .values()
                .find_map(|c| c.blueprints.get(&sh.blueprint_id))
                .and_then(|bp| {
                    bp.block_layout.as_ref().map(|bl| {
                        let ci = chassis_idx(bl.chassis);
                        build_combat_grid_from_layout(
                            bl,
                            bp.block_eval.as_ref(),
                            params.max_block_span_rows,
                            params.max_block_span_cols,
                            params.chassis_dims[ci],
                            &params.chassis_cell_meta[ci],
                            &params.chassis_neighbors[ci],
                            &params.default_fitout_for_shell,
                        )
                    })
                });
            map.insert(sh.blueprint_id.clone(), resolved);
        }
        (!map.is_empty()).then_some(map)
    } else {
        None
    };

    if !can_parallel {
        let mut outcomes = Vec::with_capacity(batch.len());
        for (idx, (ship_id, dmg)) in batch.iter().enumerate() {
            let inputs = if *dmg > 0 && world.assets.ships.contains_key(ship_id.as_str()) {
                sync_ship_deck_if_needed(world, ship_id);
                take_ship_combat_inputs(world, ship_id)
            } else {
                ShipCombatInputs::default()
            };
            let prep = prepare_ship_regional_combat_damage(
                world,
                ship_id,
                *dmg,
                attacker_aim,
                attacker_total_cmd,
                attacker_capital_count,
                battle_round,
                system_id,
                params,
                &rules_data,
                &rules_luts,
                inputs,
                bp_grid_cache.as_ref(),
            );
            let out = commit_ship_regional_combat_damage(
                world,
                ship_id,
                prep,
                system_id,
                params,
                &rules_data,
                &rules_luts,
            );
            post_ship(world, idx, &out);
            outcomes.push(out);
        }
        return outcomes;
    }

    // Step 1 (fast sequential pre-sync & zero-clone move-out of per-ship combat records):
    let mut work_items: Vec<(usize, ShipCombatInputs, Option<PreparedShipCombatDamage>)> =
        Vec::with_capacity(batch.len());
    for (idx, (ship_id, dmg)) in batch.iter().enumerate() {
        let inputs = if *dmg > 0 && world.assets.ships.contains_key(ship_id.as_str()) {
            sync_ship_deck_if_needed(world, ship_id);
            take_ship_combat_inputs(world, ship_id)
        } else {
            ShipCombatInputs::default()
        };
        work_items.push((idx, inputs, None));
    }

    // Step 2 (parallel pure compute across all P-cores with automatic `DailyPhaseToken` propagation):
    let world_ref: &WorldV2 = &*world;
    let rules_data_ref: &sc_v2_data::types::CompiledV2Data = &rules_data;
    let rules_luts_ref: &sc_v2_data::ops::lut::BakedLutBank = &rules_luts;
    let bp_cache_ref = bp_grid_cache.as_ref();
    crate::v2::daily_pool::daily_par_for_each_mut(
        &mut work_items,
        |(idx, inputs_slot, out_slot)| {
            let (ship_id, dmg) = &batch[*idx];
            let inputs = std::mem::take(inputs_slot);
            *out_slot = Some(prepare_ship_regional_combat_damage(
                world_ref,
                ship_id,
                *dmg,
                attacker_aim,
                attacker_total_cmd,
                attacker_capital_count,
                battle_round,
                system_id,
                params,
                rules_data_ref,
                rules_luts_ref,
                inputs,
                bp_cache_ref,
            ));
        },
    );

    // Step 3 (sequential deterministic commit strictly in exact slice order):
    let mut outcomes = Vec::with_capacity(batch.len());
    for (idx, ((ship_id, _), (_, _, prep_opt))) in
        batch.iter().zip(work_items.into_iter()).enumerate()
    {
        let prep = prep_opt.expect("regional combat damage prepared");
        let out = commit_ship_regional_combat_damage(
            world,
            ship_id,
            prep,
            system_id,
            params,
            &rules_data,
            &rules_luts,
        );
        post_ship(world, idx, &out);
        outcomes.push(out);
    }
    outcomes
}

/// Parallel per-ship regional combat damage resolution across all damaged ships on ONE battle side.
#[allow(dead_code, clippy::too_many_arguments)]
pub(crate) fn apply_side_regional_combat_damage_batch(
    world: &mut WorldV2,
    batch: &[(String, i128)],
    attacker_aim: TargetRegionDoctrine,
    attacker_total_cmd: u32,
    attacker_capital_count: u32,
    battle_round: u32,
    system_id: &str,
    params: &RegionalCombatParams,
) -> Vec<RoundRegionalDamageOutcome> {
    apply_side_regional_combat_damage_batch_with_post_hook(
        world,
        batch,
        attacker_aim,
        attacker_total_cmd,
        attacker_capital_count,
        battle_round,
        system_id,
        params,
        |_, _, _| {},
    )
}

/// Resolve one battle round of directional block-grid occlusion, 5-region subsystem degradation,
/// `OpenMegaBay` depressurization vs `HoneycombCellDeck` blast-door isolation,
/// near-indestructible Capital/Titan keel absorption, and `LimpHome` trigger check!
#[allow(clippy::too_many_arguments)]
pub fn apply_round_regional_combat_damage(
    world: &mut WorldV2,
    ship_id: &str,
    raw_dmg_submilli: i128,
    attacker_aim: TargetRegionDoctrine,
    attacker_total_cmd: u32,
    attacker_capital_count: u32,
    battle_round: u32,
    system_id: &str,
) -> RoundRegionalDamageOutcome {
    let params = RegionalCombatParams::from_world(world);
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let inputs = if raw_dmg_submilli > 0 && world.assets.ships.contains_key(ship_id) {
        sync_ship_deck_if_needed(world, ship_id);
        take_ship_combat_inputs(world, ship_id)
    } else {
        ShipCombatInputs::default()
    };
    let prep = prepare_ship_regional_combat_damage(
        world,
        ship_id,
        raw_dmg_submilli,
        attacker_aim,
        attacker_total_cmd,
        attacker_capital_count,
        battle_round,
        system_id,
        &params,
        &rules_data,
        &rules_luts,
        inputs,
        None,
    );
    commit_ship_regional_combat_damage(
        world,
        ship_id,
        prep,
        system_id,
        &params,
        &rules_data,
        &rules_luts,
    )
}

// ============================= 6. Outcome 1: `LimpHome` Disengagement & Dockyard Repair =============================

#[inline]
fn ship_escape_polity_id<'a>(world: &'a WorldV2, ship: &'a ShipInstance) -> Option<&'a str> {
    let polity_id: &str = match &ship.owner {
        OwnerId::Polity(pid) => pid.as_str(),
        OwnerId::Corp(cid) => world.corps.get(cid)?.host_polity_id.as_str(),
        OwnerId::NobleHouse(hid) => world
            .governance
            .houses
            .get(hid)
            .map(|h| h.polity_id.as_str())
            .or_else(|| {
                world
                    .governance
                    .voyager_book
                    .charters
                    .get(hid)
                    .map(|c| c.polity_id.as_str())
            })?,
        OwnerId::NpcEco(_) | OwnerId::Market(_) | OwnerId::InternationalMarket => return None,
    };
    if polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        return None;
    }
    Some(polity_id)
}

#[inline]
fn is_repair_friendly_node(
    world: &WorldV2,
    polity_id: &str,
    sys: &crate::v2::types::SystemNode,
) -> bool {
    let ctrl = sys.occupied_by.as_deref().or(sys.owner_polity.as_deref());
    match ctrl {
        Some(c) if c == polity_id => true,
        Some(c) => world
            .polities
            .get(polity_id)
            .and_then(|p| p.diplomacy.get(c))
            .is_some_and(|d| matches!(d, DiplomaticState::TradePact)),
        None => false,
    }
}

#[inline]
fn is_safe_friendly_repair_system_node(
    world: &WorldV2,
    polity_id: &str,
    sys_id: &str,
    sys: &crate::v2::types::SystemNode,
    avoid_sys: &str,
    hostile_blocked: &BTreeSet<&str>,
    battle_systems: &BTreeSet<&str>,
) -> bool {
    if sys_id == avoid_sys || sys.blockaded_days > 0 {
        return false;
    }
    if !is_repair_friendly_node(world, polity_id, sys) {
        return false;
    }
    if battle_systems.contains(sys_id) || hostile_blocked.contains(sys_id) {
        return false;
    }
    true
}

/// Fast existence check 100% mathematically equivalent to
/// `find_limp_home_escape_route(world, ship, from_sys).is_some()`, avoiding full-galaxy BFS,
/// shipyard scans, neighbor sorting, and `String` allocations on every Medium combat hit.
fn has_limp_home_escape_route(world: &WorldV2, ship: &ShipInstance, from_sys: &str) -> bool {
    let Some(polity_id) = ship_escape_polity_id(world, ship) else {
        return false;
    };
    let Some((from_key, from_node)) = world.galaxy.systems.get_key_value(from_sys) else {
        return false;
    };

    // Fast path 1 (zero heap allocation): inspect direct neighbors of `from_sys` first!
    // Most battles have at least one safe friendly direct neighbor, returning immediately
    // without allocating BTreeSets or running a galaxy-wide BFS.
    let mut direct_safe: [&str; 16] = [""; 16];
    let mut direct_safe_len: usize = 0;
    let mut direct_safe_overflow = false;
    let mut has_bfs_exit = false;

    for nb in &from_node.neighbors {
        let nb_s = nb.as_str();
        if nb_s == from_sys {
            continue;
        }
        let Some(nb_node) = world.galaxy.systems.get(nb_s) else {
            continue;
        };
        if !has_bfs_exit && crate::v2::military::is_friendly_system(world, nb_s, polity_id) {
            has_bfs_exit = true;
        }
        if nb_node.blockaded_days == 0
            && is_repair_friendly_node(world, polity_id, nb_node)
            && !world.battles.iter().any(|b| b.system_id == nb_s)
        {
            if direct_safe_len < direct_safe.len() {
                direct_safe[direct_safe_len] = nb_s;
                direct_safe_len += 1;
            } else {
                direct_safe_overflow = true;
            }
        }
    }

    if direct_safe_len == 0 && !has_bfs_exit {
        return false;
    }

    if direct_safe_len > 0 {
        let mut alive_mask: u32 = (1u32 << direct_safe_len) - 1;
        for (other_pid, other_pol) in &world.polities {
            let at_war_pol =
                other_pid != polity_id && polities_at_war(world, polity_id, other_pid);
            let same_pol = other_pid == polity_id;
            if !at_war_pol && !same_pol {
                continue;
            }
            for flt in other_pol.fleets.values() {
                if flt.ship_ids.is_empty() {
                    continue;
                }
                let fsys = flt.system_id.as_str();
                let mut hit_bit = 0u32;
                for (i, &cand) in direct_safe[..direct_safe_len].iter().enumerate() {
                    if (alive_mask & (1u32 << i)) != 0 && cand == fsys {
                        hit_bit |= 1u32 << i;
                    }
                }
                if hit_bit == 0 {
                    continue;
                }
                let rebel_hostile = same_pol
                    && flt.owner_house.as_ref().is_some_and(|hid| {
                        world
                            .governance
                            .houses
                            .get(hid)
                            .is_some_and(|h| h.stance == HouseStance::Revolting)
                    });
                if at_war_pol || rebel_hostile {
                    alive_mask &= !hit_bit;
                    if alive_mask == 0 {
                        break;
                    }
                }
            }
            if alive_mask == 0 {
                break;
            }
        }
        if alive_mask != 0 {
            return true;
        }
    }

    if !has_bfs_exit && !direct_safe_overflow {
        return false;
    }

    // Slow path (all direct safe neighbors are hostile-blocked or blockaded/in-battle):
    // build `hostile_blocked` + `battle_systems` and run an early-exit unweighted BFS.
    let mut hostile_blocked: BTreeSet<&str> = BTreeSet::new();
    for (other_pid, other_pol) in &world.polities {
        let at_war_pol = other_pid != polity_id && polities_at_war(world, polity_id, other_pid);
        let same_pol = other_pid == polity_id;
        if !at_war_pol && !same_pol {
            continue;
        }
        for flt in other_pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            let rebel_hostile = same_pol
                && flt.owner_house.as_ref().is_some_and(|hid| {
                    world
                        .governance
                        .houses
                        .get(hid)
                        .is_some_and(|h| h.stance == HouseStance::Revolting)
                });
            if at_war_pol || rebel_hostile {
                hostile_blocked.insert(flt.system_id.as_str());
            }
        }
    }
    let battle_systems: BTreeSet<&str> =
        world.battles.iter().map(|b| b.system_id.as_str()).collect();

    if direct_safe_overflow {
        for nb in &from_node.neighbors {
            let nb_s = nb.as_str();
            if let Some(nb_node) = world.galaxy.systems.get(nb_s) {
                if is_safe_friendly_repair_system_node(
                    world,
                    polity_id,
                    nb_s,
                    nb_node,
                    from_sys,
                    &hostile_blocked,
                    &battle_systems,
                ) {
                    return true;
                }
            }
        }
        if !has_bfs_exit {
            return false;
        }
    }

    let mut queue: VecDeque<&str> = VecDeque::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    visited.insert(from_key.as_str());
    queue.push_back(from_key.as_str());

    while let Some(curr) = queue.pop_front() {
        let Some(sys) = world.galaxy.systems.get(curr) else {
            continue;
        };
        for nxt in &sys.neighbors {
            let nxt_s = nxt.as_str();
            if visited.contains(nxt_s) {
                continue;
            }
            if !crate::v2::military::is_friendly_system(world, nxt_s, polity_id)
                || hostile_blocked.contains(nxt_s)
            {
                continue;
            }
            if let Some(nxt_node) = world.galaxy.systems.get(nxt_s) {
                if is_safe_friendly_repair_system_node(
                    world,
                    polity_id,
                    nxt_s,
                    nxt_node,
                    from_sys,
                    &hostile_blocked,
                    &battle_systems,
                ) {
                    return true;
                }
            }
            visited.insert(nxt_s);
            queue.push_back(nxt_s);
        }
    }
    false
}

/// Rank and find the nearest safe repair shipyard / operational starport escape route `[from_sys, hop1, ..., target_port]`.
/// Computes a single zero-String-clone `&str` BFS tree from `from_sys` instead of running `O(|systems|)`
/// separate full-galaxy BFS + fleet scans per hit (100% bit-exact identical route & tie-breaking).
fn find_limp_home_escape_route(
    world: &WorldV2,
    ship: &ShipInstance,
    from_sys: &str,
) -> Option<(SystemId, Vec<SystemId>)> {
    let polity_id = ship_escape_polity_id(world, ship)?;
    let Some((from_key, from_node)) = world.galaxy.systems.get_key_value(from_sys) else {
        return None;
    };

    let mut hostile_blocked: BTreeSet<&str> = BTreeSet::new();
    for (other_pid, other_pol) in &world.polities {
        let at_war_pol =
            other_pid != polity_id && polities_at_war(world, polity_id, other_pid);
        let same_pol = other_pid == polity_id;
        if !at_war_pol && !same_pol {
            continue;
        }
        for flt in other_pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            let rebel_hostile = same_pol
                && flt.owner_house.as_ref().is_some_and(|hid| {
                    world
                        .governance
                        .houses
                        .get(hid)
                        .is_some_and(|h| h.stance == HouseStance::Revolting)
                });
            if at_war_pol || rebel_hostile {
                hostile_blocked.insert(flt.system_id.as_str());
            }
        }
    }
    let battle_systems: BTreeSet<&str> =
        world.battles.iter().map(|b| b.system_id.as_str()).collect();

    // Candidate systems: prioritize shipyard systems (corp HQ / forward shipyard), then operational planets, then friendly neighbors!
    let mut shipyard_systems: BTreeSet<&str> = BTreeSet::new();
    for corp in world.corps.values() {
        if corp.host_polity_id == polity_id {
            shipyard_systems.insert(corp.hq_system_id.as_str());
            for br in &corp.branches {
                if let Some(pl) = world.galaxy.planets.get(&br.planet_id) {
                    shipyard_systems.insert(pl.system_id.as_str());
                }
            }
        }
    }

    // Single-source unweighted BFS tree from `from_sys` matching `military::find_system_route`
    let mut queue: VecDeque<&str> = VecDeque::new();
    let mut parent: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut nbrs: Vec<&str> = Vec::with_capacity(8);
    visited.insert(from_key.as_str());
    queue.push_back(from_key.as_str());

    while let Some(curr) = queue.pop_front() {
        let Some(sys) = world.galaxy.systems.get(curr) else {
            continue;
        };
        let curr_hops = parent.get(curr).map_or(0, |&(_, h)| h);
        nbrs.clear();
        nbrs.extend(sys.neighbors.iter().map(String::as_str));
        nbrs.sort_unstable();
        for &nxt in &nbrs {
            if visited.contains(nxt) {
                continue;
            }
            if !crate::v2::military::is_friendly_system(world, nxt, polity_id)
                || hostile_blocked.contains(nxt)
            {
                continue;
            }
            visited.insert(nxt);
            parent.insert(nxt, (curr, curr_hops + 1));
            queue.push_back(nxt);
        }
    }

    // `(hops, tier_prio, cand_sys, used_direct_neighbor_fallback)`
    let mut best: Option<(usize, u8, &str, bool)> = None;
    for (cand_key, cand_node) in &world.galaxy.systems {
        let cand_sys = cand_key.as_str();
        if !is_safe_friendly_repair_system_node(
            world,
            polity_id,
            cand_sys,
            cand_node,
            from_sys,
            &hostile_blocked,
            &battle_systems,
        ) {
            continue;
        }
        let hops_and_fb: Option<(usize, bool)> = if let Some(&(_, h)) = parent.get(cand_sys) {
            (h >= 1).then_some((h, false))
        } else if from_node.neighbors.iter().any(|n| n == cand_sys) {
            Some((1, true))
        } else {
            None
        };
        let Some((hops, is_fb)) = hops_and_fb else {
            continue;
        };
        let has_op_planet = cand_node.planet_ids.iter().any(|pid| {
            world.galaxy.planets.get(pid).is_some_and(|pl| {
                pl.stage == ColonizationStage::Operational
                    && pl.owner_polity.as_deref() == Some(polity_id)
            })
        });
        let tier_prio: u8 = if shipyard_systems.contains(cand_sys) && has_op_planet {
            0
        } else if has_op_planet {
            1
        } else {
            2
        };

        let key = (tier_prio, hops);
        let better = match best {
            None => true,
            Some((b_hops, b_prio, _, _)) => key < (b_prio, b_hops),
        };
        if better {
            best = Some((hops, tier_prio, cand_sys, is_fb));
        }
    }

    let (_, _, target_sys, is_fb) = best?;
    let route = if is_fb {
        vec![from_sys.to_string(), target_sys.to_string()]
    } else {
        let mut path = vec![target_sys.to_string()];
        let mut cur = target_sys;
        while let Some(&(p, _)) = parent.get(cur) {
            path.push(p.to_string());
            cur = p;
        }
        path.reverse();
        path
    };
    Some((target_sys.to_string(), route))
}

/// Check whether `ship_id` meets `LimpHome` criteria (`hp < 35%` OR `weapons < 2,500 bp` OR `bridge < 2,500 bp`,
/// while `ThrusterNozzles > 1,200 bp`, `fuel_ratio_bp > 0`, and not immobilized/boarded).
/// If so, records `LimpHomeRoute` and immediately disengages the battered hull onto the first return hop!
pub fn maybe_initiate_limp_home(
    world: &mut WorldV2,
    ship_id: &str,
    current_sys: &str,
) -> bool {
    let params = RegionalCombatParams::from_world(world);
    maybe_initiate_limp_home_with_params(world, ship_id, current_sys, &params)
}

fn maybe_initiate_limp_home_with_params(
    world: &mut WorldV2,
    ship_id: &str,
    current_sys: &str,
    params: &RegionalCombatParams,
) -> bool {
    let (ship_hp_milli, max_hp) = {
        let Some(sh) = world.assets.ships.get(ship_id) else {
            return false;
        };
        if sh.hp_milli <= 0
            || sh.fuel_ratio_bp == 0
            || world.assets.active_boardings.contains_key(ship_id)
        {
            return false;
        }
        (sh.hp_milli, sh.specs.max_hp_milli.max(1) as i128)
    };

    let (t_max, t_immob, t_pd, t_pd_cells) = params.thresholds();
    let (thr_bp, wpn_bp, cmd_bp, keel_bp, immobilized, already_limping) = {
        let st = if let Some(existing) = world.assets.ship_damage_profiles.get_mut(ship_id) {
            existing
        } else {
            world
                .assets
                .ship_damage_profiles
                .entry(ship_id.to_string())
                .or_default()
        };
        st.refresh_threshold_flags_with_thresholds(t_max, t_immob, t_pd, t_pd_cells);
        (
            st.region_bp(DamageRegion::ThrusterNozzles),
            st.region_bp(DamageRegion::WeaponMounts),
            st.region_bp(DamageRegion::CommandBridgeSensors),
            st.keel_integrity_bp,
            st.immobilized_for_boarding,
            st.limp_home.is_some(),
        )
    };

    let thr_immob_bp = params.thruster_immobilized_bp;
    let limp_subsys_bp = params.limp_home_subsystem_bp;
    let limp_hp_bp = params.limp_home_hp_bp;

    if already_limping || immobilized || thr_bp <= thr_immob_bp {
        return false;
    }

    let hp_low = (ship_hp_milli as i128) * 10_000 < max_hp * limp_hp_bp;
    let wpn_crippled = wpn_bp < limp_subsys_bp;
    let bridge_crippled = cmd_bp < limp_subsys_bp;

    if !(hp_low || wpn_crippled || bridge_crippled) {
        return false;
    }

    let rules_data = world.data_arc();
    let Some(ship_snap) = world.assets.ships.get(ship_id).cloned() else {
        return false;
    };

    let Some((target_port, full_route)) = find_limp_home_escape_route(world, &ship_snap, current_sys)
    else {
        return false;
    };
    if full_route.len() < 2 {
        return false;
    }

    let first_escape_hop = full_route[1].clone();
    let further_hops = full_route[2..].to_vec();

    let reason_zh = if wpn_crippled {
        format!("主副武备重创 ({}.{}%)", wpn_bp / 100, (wpn_bp % 100) / 10)
    } else if bridge_crippled {
        format!(
            "舰桥传感重创 ({}.{}%)",
            cmd_bp / 100,
            (cmd_bp % 100) / 10
        )
    } else {
        let hp_bp = ((ship_snap.hp_milli as i128) * 10_000 / max_hp) as u32;
        format!("外层装甲重创 (HP {}.{}%)", hp_bp / 100, (hp_bp % 100) / 10)
    };

    let eff_accel = ((ship_snap.specs.accel_milli as i64) * (thr_bp as i64) / 10_000).max(1_200);
    let next_hop_days = if further_hops.is_empty() {
        0
    } else {
        crate::v2::military::hop_travel_days_for_data(&rules_data, eff_accel) + 2
    };

    let now_day = world.clock.day;
    let target_port_name = world
        .galaxy
        .systems
        .get(&target_port)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| target_port.clone());

    if let Some(st) = world.assets.ship_damage_profiles.get_mut(ship_id) {
        st.limp_home = Some(LimpHomeRoute {
            origin_system_id: current_sys.to_string(),
            target_port_system_id: target_port.clone(),
            remaining_hops: further_hops.clone(),
            hop_days_left: next_hop_days,
            started_day: now_day,
            reason_zh: reason_zh.clone(),
        });
        st.last_damage_note_zh = Some(format!(
            "【残躯返航】{}（主龙骨完好 {}.{}%），凭残余推力 ({}.{}%) 返航 {} 大修",
            reason_zh,
            keel_bp / 100,
            (keel_bp % 100) / 10,
            thr_bp / 100,
            (thr_bp % 100) / 10,
            target_port_name
        ));
    }

    // Disengage ship (detaching into its own LimpHome return detachment if mixed fleet!) onto `first_escape_hop`
    if let OwnerId::Polity(ref pid) = ship_snap.owner {
        if let Some(ref orig_fid) = ship_snap.fleet_id {
            let fleet_info = world
                .polities
                .get(pid)
                .and_then(|p| p.fleets.get(orig_fid))
                .map(|f| (f.ship_ids.clone(), f.doctrine, f.retreat_threshold_bp, f.owner_house.clone()));
            if let Some((f_ships, doc, thresh, owner_house)) = fleet_info {
                if f_ships.len() <= 1 {
                    if let Some(flt) = world
                        .polities
                        .get_mut(pid)
                        .and_then(|p| p.fleets.get_mut(orig_fid))
                    {
                        flt.system_id = first_escape_hop.clone();
                        flt.route = further_hops.clone();
                        flt.travel_days_left = next_hop_days;
                    }
                } else {
                    let limp_fid = world.ids.alloc("flt");
                    if let Some(pol) = world.polities.get_mut(pid) {
                        if let Some(flt) = pol.fleets.get_mut(orig_fid) {
                            flt.ship_ids.retain(|s| s != ship_id);
                        }
                        pol.fleets.insert(
                            limp_fid.clone(),
                            FleetV2 {
                                id: limp_fid.clone(),
                                name: format!("残躯返航编队·{}", ship_snap.name),
                                owner_polity: pid.clone(),
                                owner_house,
                                system_id: first_escape_hop.clone(),
                                route: further_hops,
                                travel_days_left: next_hop_days,
                                ship_ids: vec![ship_id.to_string()],
                                doctrine: doc,
                                retreat_threshold_bp: thresh,
                            },
                        );
                    }
                    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                        sh.fleet_id = Some(limp_fid);
                    }
                }
            }
        }
    }

    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.location = LocationId::System(first_escape_hop);
        sh.remaining_dv_milli = (sh.remaining_dv_milli - HOP_DELTA_V_COST_MILLI).max(0);
        if sh.specs.delta_v_milli > 0 {
            sh.fuel_ratio_bp = round_div_i128(
                sh.remaining_dv_milli as i128 * 10_000,
                sh.specs.delta_v_milli as i128,
            )
            .clamp(0, 10_000) as u32;
        }
    }

    world.logs.push(format!(
        "{} · 【残躯返航】巨舰「{}」{}，主龙骨依然坚固 ({}.{}%)，拖着残躯脱离战线返航「{}」船坞大修！",
        world.clock.format_date(),
        ship_snap.name,
        reason_zh,
        keel_bp / 100,
        (keel_bp % 100) / 10,
        target_port_name
    ));
    if world.logs.len() > 80 {
        let excess = world.logs.len() - 80;
        world.logs.drain(0..excess);
    }

    true
}

/// Execute dockyard regional repair for a ship docked at an operational friendly starport/shipyard,
/// settling repair spares & real Credit overhaul charges (`0` money creation!) and flagging veteran
/// `LimpHome` hulls with `prime_for_modernization = true`!
#[allow(clippy::too_many_arguments)]
fn step_dockyard_regional_repairs_for_ship(
    world: &mut WorldV2,
    ship_id: &str,
    params: &RegionalCombatParams,
    active_battle_sys: &BTreeSet<String>,
    yard_corp_by_sys: &BTreeMap<String, String>,
    alloy_item: &ItemKey,
    rules_data: &Arc<sc_v2_data::types::CompiledV2Data>,
    rules_luts: &Arc<sc_v2_data::ops::lut::BakedLutBank>,
) -> Result<Option<String>, CoreError> {
    let (mut cur_sys, limp_info) = {
        let Some(sh) = world.assets.ships.get(ship_id) else {
            return Ok(None);
        };
        let sys = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.as_str(),
            _ => return Ok(None),
        };
        let limp_info = world
            .assets
            .ship_damage_profiles
            .get(ship_id)
            .and_then(|st| st.limp_home.as_ref())
            .map(|lr| {
                let at_target = sys == lr.target_port_system_id;
                let has_hops = !lr.remaining_hops.is_empty();
                (
                    at_target,
                    has_hops,
                    if !at_target && has_hops {
                        Some(lr.target_port_system_id.clone())
                    } else {
                        None
                    },
                )
            });

        // Fast-path: when NOT actively limping in transit, verify unblockaded battle-free open port
        // purely by borrowing `&sh` before allocating any strings or cloning any ship fields.
        if limp_info
            .as_ref()
            .is_none_or(|(at_t, has_h, _)| *at_t || !*has_h)
        {
            if active_battle_sys.contains(sys) {
                return Ok(None);
            }
            let Some(sys_node) = world.galaxy.systems.get(sys) else {
                return Ok(None);
            };
            if sys_node.blockaded_days > 0 {
                return Ok(None);
            }
            let has_open_port_planet = sys_node.planet_ids.iter().any(|pid| {
                world
                    .galaxy
                    .planets
                    .get(pid)
                    .is_some_and(|pl| space_city::is_planet_open_for_port_call(world, sh, sys, pl))
            });
            if !has_open_port_planet {
                return Ok(None);
            }
        }
        (sys.to_string(), limp_info)
    };

    // Check if currently in transit along `LimpHomeRoute`
    let mut limp_arrived_today = false;
    if let Some((at_target, has_hops, target_port_opt)) = limp_info {
        if at_target {
            limp_arrived_today = true;
        } else if has_hops {
            let target_port_sys = target_port_opt.unwrap();
            // Sync with fleet transit if attached to a fleet, or advance standalone limp route
            let fleet_move_mirror = {
                let sh = &world.assets.ships[ship_id];
                match (&sh.owner, sh.fleet_id.as_deref()) {
                    (OwnerId::Polity(pid), Some(fid)) => world
                        .polities
                        .get(pid)
                        .and_then(|p| p.fleets.get(fid))
                        .filter(|f| !f.route.is_empty() || f.travel_days_left > 0)
                        .map(|f| (f.route.clone(), f.travel_days_left)),
                    _ => None,
                }
            };
            if let Some((route_clone, travel_days_left)) = fleet_move_mirror {
                // Keep `limp.remaining_hops` mirrored from fleet route
                if let Some(st) = world.assets.ship_damage_profiles.get_mut(ship_id) {
                    if let Some(ref mut lr) = st.limp_home {
                        lr.remaining_hops = route_clone;
                        lr.hop_days_left = travel_days_left;
                    }
                }
            } else {
                let st = world.assets.ship_damage_profiles.get_mut(ship_id).unwrap();
                if let Some(ref mut lr) = st.limp_home {
                    lr.hop_days_left = lr.hop_days_left.saturating_sub(1);
                    if lr.hop_days_left == 0 && !lr.remaining_hops.is_empty() {
                        let nxt = lr.remaining_hops.remove(0);
                        if !lr.remaining_hops.is_empty() {
                            lr.hop_days_left = 4;
                        }
                        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                            sh.location = LocationId::System(nxt);
                        }
                    }
                }
            }
            let now_at_target = world.assets.ships.get(ship_id).is_some_and(|s| {
                matches!(&s.location, LocationId::System(loc_s) if loc_s == &target_port_sys)
            });
            if !now_at_target {
                return Ok(None);
            }
            limp_arrived_today = true;
            cur_sys = target_port_sys;

            // Must be in an unblockaded, battle-free friendly starport system with an operational planet or shipyard!
            if active_battle_sys.contains(&cur_sys) {
                return Ok(None);
            }
            let Some(sys_node) = world.galaxy.systems.get(&cur_sys) else {
                return Ok(None);
            };
            if sys_node.blockaded_days > 0 {
                return Ok(None);
            }
            let sh = &world.assets.ships[ship_id];
            let has_open_port_planet = sys_node.planet_ids.iter().any(|pid| {
                world
                    .galaxy
                    .planets
                    .get(pid)
                    .is_some_and(|pl| space_city::is_planet_open_for_port_call(world, sh, &cur_sys, pl))
            });
            if !has_open_port_planet {
                return Ok(None);
            }
        }
    }

    let (ship_owner, hull_class) = {
        let sh = &world.assets.ships[ship_id];
        (sh.owner.clone(), sh.specs.hull_class)
    };
    let host_port_polity = world
        .galaxy
        .systems
        .get(&cur_sys)
        .and_then(|s| s.owner_polity.clone())
        .unwrap_or_else(|| world.player_polity_id.clone());

    let yard_spares = params.yard_spares;
    let port_spares = params.port_spares;
    let fee_per_cmd = params.fee_per_cmd;
    let fee_min_cr = params.fee_min_cr;
    let yard_step = params.yard_step;
    let port_step = params.port_step;
    let emerg_step = params.emerg_step;
    let emerg_cap = params.emerg_cap;
    let op_rejoin_bp = params.op_rejoin_bp;

    // Consume physical repair spares (`supply_hold.repair_spares_milli` or owner depot `alloys`) + real Credit dockyard fee!
    let mut spares_used = Milli::ZERO;
    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        let take = city.supply_hold.repair_spares_milli.min(Milli(yard_spares));
        if take > Milli::ZERO {
            city.supply_hold.repair_spares_milli -= take;
            spares_used += take;
        }
    }
    if spares_used < Milli(port_spares) {
        let want = Milli(port_spares) - spares_used;
        for loc in [
            LocationId::Depot(cur_sys.clone()),
            LocationId::System(cur_sys.clone()),
        ] {
            let have = world.assets.stock(&ship_owner, &loc, alloy_item, None);
            let take = have.min(want - spares_used);
            if take > Milli::ZERO
                && world
                    .assets
                    .remove_stock(&ship_owner, &loc, alloy_item, None, take)
                    .is_ok()
            {
                spares_used += take;
            }
        }
    }

    let owner_acc_opt = match &ship_owner {
        OwnerId::Polity(pid) => Some(AccountId::Polity(pid.clone())),
        OwnerId::Corp(cid) => Some(AccountId::Corp(cid.clone())),
        OwnerId::NobleHouse(hid) => Some(AccountId::NobleHouse(hid.clone())),
        OwnerId::NpcEco(nid) => Some(AccountId::NpcEco(nid.clone())),
        OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    };

    let local_yard_corp: Option<&str> = yard_corp_by_sys.get(&cur_sys).map(String::as_str);

    let cmd_sz = hull_class.command_size_with_data(rules_data) as i64;
    let daily_fee_target = Milli::from_int((cmd_sz * fee_per_cmd).max(fee_min_cr));
    let mut paid_fee = Milli::ZERO;

    if let Some(payer_acc) = owner_acc_opt {
        let recipient_acc = if let Some(ycid) = local_yard_corp {
            let c_acc = AccountId::Corp(ycid.to_string());
            if c_acc == payer_acc {
                AccountId::Households(host_port_polity.clone())
            } else {
                c_acc
            }
        } else {
            AccountId::Households(host_port_polity.clone())
        };
        let avail = world.ledger.balance(&payer_acc);
        let actual_pay = daily_fee_target.min(avail);
        if actual_pay > Milli::ZERO && payer_acc != recipient_acc {
            world.ledger.transfer(
                payer_acc,
                recipient_acc.clone(),
                actual_pay,
                format!("dockyard_regional_overhaul:{ship_id}:{cur_sys}"),
                None,
            )?;
            paid_fee = actual_pay;
            if let AccountId::Corp(ref ycid) = recipient_acc {
                if let Some(c) = world.corps.get_mut(ycid) {
                    c.monthly_revenue_acc += actual_pay;
                    c.science.maintenance_summary.last_month_passive_other_revenue += actual_pay;
                }
            }
            if let OwnerId::Polity(ref pid) = ship_owner {
                if let Some(pol) = world.polities.get_mut(pid) {
                    pol.last_monthly_expense += actual_pay;
                }
            }
        }
    }

    let emergency_starport_only = spares_used == Milli::ZERO && paid_fee == Milli::ZERO;

    let base_step_bp: u16 = if local_yard_corp.is_some() { yard_step } else { port_step };
    let repair_bp: u16 = if emergency_starport_only {
        emerg_step
    } else {
        let funding_ratio_bp: u32 =
            if paid_fee >= daily_fee_target || spares_used >= Milli::from_int(1) {
                10_000
            } else {
                5_500
            };
        (((base_step_bp as u32) * funding_ratio_bp) / 10_000).max(600) as u16
    };
    let region_cap_bp: u16 = if emergency_starport_only {
        emerg_cap
    } else {
        MAX_INTEGRITY_BP
    };

    if !emergency_starport_only {
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            let hp_add =
                ((sh.specs.max_hp_milli as i128 * (repair_bp as i128)) / 10_000).max(1) as i64;
            sh.hp_milli = (sh.hp_milli + hp_add).min(sh.specs.max_hp_milli);
        }
    }

    if let Some(deck_rt) = world.assets.ship_deck_states.get_mut(ship_id) {
        crate::v2::ship::apply_dockyard_deck_repair_step_with_data(rules_data, rules_luts, deck_rt, repair_bp);
    }

    let (t_max, thr_immob_bp, pd_breach_bp, pd_breach_cells_bp) = params.thresholds();
    let mut completed_limp_overhaul = false;
    let mut all_operational = true;
    if let Some(st) = world.assets.ship_damage_profiles.get_mut(ship_id) {
        for r in DamageRegion::ALL {
            let cur = st.region_bp(r);
            if cur < region_cap_bp {
                let nxt = cur.saturating_add(repair_bp).min(region_cap_bp);
                st.region_integrity_bp.insert(r, nxt);
            }
        }
        if st.keel_integrity_bp < region_cap_bp {
            st.keel_integrity_bp = st
                .keel_integrity_bp
                .saturating_add(repair_bp / 2)
                .min(region_cap_bp);
        }
        for val in st.cell_damage_bp.values_mut() {
            *val = val.saturating_sub(repair_bp);
        }
        st.cell_damage_bp.retain(|_, &mut v| v > 0);
        if st.cell_damage_bp.is_empty() {
            st.breached_cells.clear();
            st.depressurized_cells.clear();
        }
        st.refresh_threshold_flags_with_thresholds(
            t_max,
            thr_immob_bp,
            pd_breach_bp,
            pd_breach_cells_bp,
        );

        all_operational = DamageRegion::ALL.iter().all(|&r| st.region_bp(r) >= op_rejoin_bp);
        if st.limp_home.is_some() && (limp_arrived_today || all_operational) {
            if all_operational {
                st.limp_home = None;
                st.breached_cells.clear();
                st.depressurized_cells.clear();
                st.refresh_threshold_flags_with_thresholds(
                    t_max,
                    thr_immob_bp,
                    pd_breach_bp,
                    pd_breach_cells_bp,
                );
                st.limp_home_count = st.limp_home_count.saturating_add(1);
                st.prime_for_modernization = true;
                st.last_damage_note_zh = Some(
                    "已返港完成五区损管大修，主龙骨完好，列为新一代部件/内部重装修优先跨代升级标的"
                        .to_string(),
                );
                completed_limp_overhaul = true;
            }
        }
    }

    // Recondition or replace faulted installed parts in friendly port:
    // - Even emergency port calls clear temporary `Malfunctioning` interlocks.
    // - Paid/spares-backed dockyard calls recondition `Damaged` parts once their region reaches >= 7,000 bp,
    //   and once all 5 hull regions are operational (>= 8,500 bp), scrap `Destroyed` parts and fit fresh `Active`
    //   spares so veteran warships do not stay locked at 12% firepower / immobilized forever.
    if let Some(maint) = world.assets.ship_maintenance.get_mut(ship_id) {
        let mut replacements: Vec<crate::v2::types::ShipInstalledPartRecord> = Vec::new();
        let base_idx = maint.active_parts.len();
        let mut replaced_any = false;
        for part in &mut maint.active_parts {
            match part.condition {
                InstalledPartCondition::Malfunctioning => {
                    part.condition = InstalledPartCondition::Active;
                }
                InstalledPartCondition::Damaged if !emergency_starport_only => {
                    let reg = map_part_to_damage_region(part.category, &part.subtype);
                    let reg_bp = world
                        .assets
                        .ship_damage_profiles
                        .get(ship_id)
                        .map(|st| st.region_bp(reg))
                        .unwrap_or(MAX_INTEGRITY_BP);
                    if reg_bp >= 7_000 {
                        part.condition = InstalledPartCondition::Active;
                        part.wear_bp = part.wear_bp.saturating_sub(1_000);
                    }
                }
                InstalledPartCondition::Destroyed
                    if !emergency_starport_only && all_operational =>
                {
                    let qty = part.quantity.max(1);
                    part.condition = InstalledPartCondition::Scrapped;
                    part.last_month_upkeep_paid = Milli::ZERO;
                    maint.retired_parts_count = maint.retired_parts_count.saturating_add(qty);
                    let next_idx = base_idx + replacements.len();
                    replacements.push(crate::v2::types::ShipInstalledPartRecord {
                        part_instance_id: format!("{ship_id}:dr{next_idx}:r{}", part.revision),
                        slot_or_region: part.slot_or_region.clone(),
                        category: part.category,
                        component_id: part.component_id.clone(),
                        component_name: part.component_name.clone(),
                        subtype: part.subtype.clone(),
                        revision: part.revision,
                        quantity: qty,
                        source_vendor_id: part.source_vendor_id.clone(),
                        reliability_bp: part.reliability_bp,
                        wear_bp: 0,
                        condition: InstalledPartCondition::Active,
                        operating_months: 0,
                        base_unit_upkeep_milli: part.base_unit_upkeep_milli,
                        last_month_upkeep_paid: Milli::ZERO,
                        maint_funding_bp: 10_000,
                        effective_perf_bp: 10_000,
                    });
                    replaced_any = true;
                }
                _ => {}
            }
        }
        if !replacements.is_empty() {
            maint.active_parts.extend(replacements);
        }
        if replaced_any {
            maint.deferred_months = 0;
        }
    }

    if completed_limp_overhaul {
        let ship_name = world
            .assets
            .ships
            .get(ship_id)
            .map(|s| s.name.as_str())
            .unwrap_or(ship_id);
        let port_name = world
            .galaxy
            .systems
            .get(&cur_sys)
            .map(|s| s.name.clone())
            .unwrap_or(cur_sys);
        return Ok(Some(format!(
            "【返航大修竣工】老兵舰「{}」在「{}」完成五区部位抢修出坞（支出 {} Cr），已标记为跨代现代化改装优先船体！",
            ship_name,
            port_name,
            fmt_milli_int(paid_fee)
        )));
    }
    Ok(None)
}

// ============================= 7. Outcome 3: Portless Starvation / Exile Collapse (§6.2 #3) =============================

/// True if `polity_id` still controls at least one operational habitable planet not occupied by a hostile power
/// and not currently in open revolt.
pub fn polity_has_operational_unoccupied_planet(world: &WorldV2, polity_id: &str) -> bool {
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || !pl.habitable
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let sys_ok = world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
            s.occupied_by.as_deref().is_none_or(|occ| occ == polity_id) && s.blockaded_days == 0
        });
        let in_revolt = world
            .governance
            .planets
            .get(&pl.id)
            .is_some_and(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }));
        if sys_ok && !in_revolt {
            return true;
        }
    }
    false
}

/// True if `ship` is currently docked at a `TradePact` ally's open starport.
fn ship_docked_at_open_trade_pact_port(
    world: &WorldV2,
    polity_id: &str,
    ship: &ShipInstance,
) -> bool {
    if let LocationId::System(ref sys_id) | LocationId::Depot(ref sys_id) = ship.location {
        if let Some(sys) = world.galaxy.systems.get(sys_id) {
            for pid in &sys.planet_ids {
                if let Some(pl) = world.galaxy.planets.get(pid) {
                    if let Some(ally_pol) = pl.owner_polity.as_deref() {
                        let has_pact = world
                            .polities
                            .get(polity_id)
                            .and_then(|p| p.diplomacy.get(ally_pol))
                            .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
                        if has_pact
                            && space_city::is_planet_open_for_port_call(world, ship, sys_id, pl)
                        {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Find hostile enemy polity present in `sys_id` (enemy fleet in system or enemy occupation/ownership at war with `polity_id`).
fn find_hostile_captor_in_system(
    world: &WorldV2,
    polity_id: &str,
    sys_id: &str,
) -> Option<String> {
    // 1. Check enemy fleets physically present in `sys_id`
    for (other_pid, other_pol) in &world.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(other_pid) {
            continue;
        }
        if !polities_at_war(world, polity_id, other_pid) {
            continue;
        }
        let has_enemy_fleet = other_pol
            .fleets
            .values()
            .any(|f| f.system_id == sys_id && !f.ship_ids.is_empty());
        if has_enemy_fleet {
            return Some(other_pid.clone());
        }
    }
    // 2. Check if system itself is controlled/occupied by a belligerent enemy polity with operational starbase
    if let Some(sys) = world.galaxy.systems.get(sys_id) {
        if let Some(ctrl) = sys.occupied_by.as_deref().or(sys.owner_polity.as_deref()) {
            if ctrl != polity_id
                && !crate::v2::wild_factions::is_non_civilized_polity(ctrl)
                && polities_at_war(world, polity_id, ctrl)
                && sys.starbase_hp > 0
            {
                return Some(ctrl.to_string());
            }
        }
    }
    None
}

fn step_portless_starvation_collapse_day(
    world: &mut WorldV2,
    params: &RegionalCombatParams,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    // Precompute all polities that currently control at least one operational unoccupied non-revolt planet
    // once per day (O(planets)) using borrowed `&str` keys (zero String allocations).
    let portless_candidates: Vec<ShipId> = {
        let mut polities_with_open_planet: BTreeSet<&str> = BTreeSet::new();
        for pl in world.galaxy.planets.values() {
            let Some(polity_id) = pl.owner_polity.as_deref() else {
                continue;
            };
            if !pl.habitable
                || pl.stage != ColonizationStage::Operational
                || polities_with_open_planet.contains(polity_id)
            {
                continue;
            }
            let sys_ok = world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
                s.occupied_by.as_deref().is_none_or(|occ| occ == polity_id) && s.blockaded_days == 0
            });
            let in_revolt = world
                .governance
                .planets
                .get(&pl.id)
                .is_some_and(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }));
            if sys_ok && !in_revolt {
                polities_with_open_planet.insert(polity_id);
            }
        }

        // Reset starvation counter in-place via lockstep two-pointer scan (zero BTreeMap::get lookups).
        {
            let mut ships_iter = world.assets.ships.iter().peekable();
            for (sid, st) in &mut world.assets.ship_damage_profiles {
                if st.starvation_zero_days == 0 {
                    continue;
                }
                let mut found = None;
                while let Some(&(sh_id, sh)) = ships_iter.peek() {
                    match sh_id.cmp(sid) {
                        std::cmp::Ordering::Less => {
                            ships_iter.next();
                        }
                        std::cmp::Ordering::Equal => {
                            ships_iter.next();
                            found = Some(sh);
                            break;
                        }
                        std::cmp::Ordering::Greater => break,
                    }
                }
                if let Some(sh) = found {
                    if let OwnerId::Polity(ref pid) = sh.owner {
                        if !crate::v2::wild_factions::is_non_civilized_polity(pid)
                            && polities_with_open_planet.contains(pid.as_str())
                        {
                            st.starvation_zero_days = 0;
                        }
                    }
                }
            }
        }

        let mut candidates: Vec<ShipId> = Vec::new();
        for (sid, sh) in &world.assets.ships {
            let OwnerId::Polity(ref pid) = sh.owner else {
                continue;
            };
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            if !polities_with_open_planet.contains(pid.as_str()) {
                candidates.push(sid.clone());
            }
        }
        candidates
    };

    for sid in portless_candidates {
        // Borrow `sh` directly — zero `ShipInstance` clone on early returns!
        let should_reset = {
            let Some(sh) = world.assets.ships.get(&sid) else {
                continue;
            };
            let OwnerId::Polity(ref pid) = sh.owner else {
                continue;
            };
            if ship_docked_at_open_trade_pact_port(world, pid, sh) {
                true
            } else {
                // Polity is portless! Check if ship's `space_city` `ShipSupplyHold` food & propellant are exhausted (`0` days remaining).
                let hold_exhausted = world
                    .assets
                    .space_cities
                    .get(&sid)
                    .map(|c| {
                        c.supply_hold.food_days_milli <= Milli::ZERO
                            && c.supply_hold.propellant_milli <= Milli::ZERO
                    })
                    .unwrap_or(sh.fuel_ratio_bp == 0 && sh.supply_ratio_bp <= 1_500);
                !hold_exhausted
            }
        };
        if should_reset {
            if let Some(st) = world.assets.ship_damage_profiles.get_mut(&sid) {
                st.starvation_zero_days = 0;
            }
            continue;
        }

        // Force `supply_ratio_bp == 0` and `fuel_ratio_bp == 0` during total portless starvation
        if let Some(sh) = world.assets.ships.get_mut(&sid) {
            sh.supply_ratio_bp = 0;
            sh.fuel_ratio_bp = 0;
            sh.remaining_dv_milli = 0;
        }

        let zero_days = {
            let st = world
                .assets
                .ship_damage_profiles
                .entry(sid.clone())
                .or_default();
            st.starvation_zero_days = st.starvation_zero_days.saturating_add(1);
            st.starvation_zero_days
        };

        let collapse_days = params.collapse_days;
        if zero_days < collapse_days {
            continue;
        }

        // >= 15 consecutive days at 0 supply days remaining on a portless empire -> Outcome 3 Collapse!
        // Extract minimal ship fields only when collapse actually triggers.
        let (pid, cur_sys, ship_name) = {
            let Some(sh) = world.assets.ships.get(&sid) else {
                continue;
            };
            let OwnerId::Polity(ref pid) = sh.owner else {
                continue;
            };
            let cur_sys = match &sh.location {
                LocationId::System(s) | LocationId::Depot(s) => Some(s.clone()),
                LocationId::InTransit { to, .. } => Some(to.clone()),
                LocationId::TradeGate => None,
            };
            (pid.clone(), cur_sys, sh.name.clone())
        };

        // Ensure 100% of crew & passengers are cohort-reconciled before ownership transition!
        ship_cohorts::reconcile_or_migrate_ship_cohorts(world);

        let captor_opt = cur_sys
            .as_deref()
            .and_then(|sys_id| find_hostile_captor_in_system(world, &pid, sys_id));

        if let Some(captor_pid) = captor_opt {
            // Outcome 3A: In active hostile system -> surrender intact to occupying/enemy polity!
            let total_persons = ship_cohorts::total_shipboard_persons(world, &sid);
            let converted_mil = ship_cohorts::convert_captured_cohorts_to_prisoners(
                world,
                &sid,
                OwnerId::Polity(captor_pid.clone()),
            )?;
            if let Some(city) = world.assets.space_cities.get_mut(&sid) {
                city.last_owner_account = Some(AccountId::Polity(captor_pid.clone()));
            }
            if let Some(st) = world.assets.ship_damage_profiles.get_mut(&sid) {
                st.starvation_zero_days = 0;
                st.limp_home = None;
                st.last_damage_note_zh = Some(format!(
                    "母国尽失补给星港且断粮断油满 15 日，已向 {} 整舰投降（在舰 {} 人全部保全）",
                    captor_pid, total_persons
                ));
            }
            let captor_name = world
                .polities
                .get(&captor_pid)
                .map(|p| p.name.clone())
                .unwrap_or(captor_pid);
            notes.push(format!(
                "【失港断粮投降】「{}」因母国尽失星港、补给耗尽满 15 日，向驻留军「{}」整舰投降（{} 名军士转战俘，全舰 {} 名自然人 100% 守恒保全）！",
                ship_name, captor_name, converted_mil, total_persons
            ));
        } else {
            // Outcome 3B: Deep space / neutral border -> transform into a new exiled neutral `NomadGuild` ark!
            let guild_id = format!("nomad:exile_{sid}");
            let guild_name = format!("流亡星海方舟团·{}", ship_name);
            let total_persons = ship_cohorts::total_shipboard_persons(world, &sid);

            // Detach from former polity's fleets while keeping 100% of `OriginCohort` persons alive aboard!
            if let Some(pol) = world.polities.get_mut(&pid) {
                for flt in pol.fleets.values_mut() {
                    flt.ship_ids.retain(|x| x != &sid);
                }
            }

            let sys_now = cur_sys.unwrap_or_else(|| {
                world
                    .galaxy
                    .systems
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_default()
            });
            let dest_sys = world
                .galaxy
                .systems
                .values()
                .find(|s| {
                    s.id != sys_now
                        && s.planet_ids.iter().any(|pl_id| {
                            world
                                .galaxy
                                .planets
                                .get(pl_id)
                                .is_some_and(|p| p.stage == ColonizationStage::Operational)
                        })
                })
                .map(|s| s.id.clone())
                .unwrap_or_else(|| sys_now.clone());

            let hops = find_system_route(world, &sys_now, &dest_sys, None)
                .map(|r| r.len().saturating_sub(1) as u32)
                .unwrap_or(1)
                .max(1);

            let exile_ratio_bp = params.exile_ratio_bp;
            let exile_purse_bp = params.exile_purse_bp;
            let exile_hop_days = params.exile_hop_days;

            if let Some(sh) = world.assets.ships.get_mut(&sid) {
                sh.owner = OwnerId::NpcEco(guild_id.clone());
                sh.fleet_id = None;
                sh.location = LocationId::System(sys_now.clone());
                sh.fuel_ratio_bp = exile_ratio_bp;
                sh.supply_ratio_bp = exile_ratio_bp;
                sh.remaining_dv_milli = (sh.specs.delta_v_milli / 4).max(HOP_DELTA_V_COST_MILLI);
            }

            let firm_acc = space_city::shipfirm_account(&sid);
            let guild_acc = AccountId::NpcEco(guild_id.clone());
            let firm_cash = world.ledger.balance(&firm_acc);
            if firm_cash > Milli::from_int(10) && firm_acc != guild_acc {
                let seed_purse = firm_cash.mul_bp_floor(exile_purse_bp);
                if seed_purse > Milli::ZERO {
                    world.ledger.transfer(
                        firm_acc,
                        guild_acc.clone(),
                        seed_purse,
                        format!("exile_nomad_guild_mutual_aid:{sid}"),
                        None,
                    )?;
                }
            }
            world.ledger.balances.entry(guild_acc.clone()).or_insert(Milli::ZERO);

            if let Some(city) = world.assets.space_cities.get_mut(&sid) {
                city.last_owner_account = Some(guild_acc);
            }
            if let Some(st) = world.assets.ship_damage_profiles.get_mut(&sid) {
                st.starvation_zero_days = 0;
                st.limp_home = None;
                st.last_damage_note_zh = Some(format!(
                    "母国失港断供满 {} 日，全舰 {} 人自立为中立流亡游商方舟「{}」",
                    collapse_days, total_persons, guild_name
                ));
            }

            world.governance.voyager_book.nomad_guilds.insert(
                guild_id.clone(),
                NomadGuildRecord {
                    guild_id,
                    name: guild_name.clone(),
                    flagship_id: sid.clone(),
                    ship_ids: vec![sid.clone()],
                    current_system_id: sys_now,
                    dest_system_id: dest_sys,
                    travel_days_left: hops * exile_hop_days,
                    cargo_lots_avg_cost: BTreeMap::new(),
                    cumulative_arbitrage_profit: Milli::ZERO,
                    cumulative_tariffs_and_dues_paid: Milli::ZERO,
                    active_commission_id: None,
                    active_build_job_id: None,
                    commissions_completed: 0,
                    last_status_note: "失港流亡舰城转为中立自由游商方舟".to_string(),
                },
            );

            notes.push(format!(
                "【流亡方舟自立】「{}」因母国尽失星港、断粮断油满 15 日，全舰 {} 名军民在深空降下旧旗、自立为中立游商船团「{}」（在舰人口 100% 守恒）！",
                ship_name, total_persons, guild_name
            ));
        }
    }

    Ok(notes)
}

// ============================= 8. Daily Regional Combat & Command Entrypoints =============================

/// Daily tick wired into `engine::step_day_v2` right after `space_city::step_space_city_day`:
/// 1. Prunes orphan `ship_damage_profiles` / `fleet_aim_doctrines` for removed ships/fleets.
/// 2. Advances `LimpHomeRoute` arrivals and settles real-account dockyard regional repairs + `prime_for_modernization`.
/// 3. Evaluates Outcome 3 Portless Starvation / Exile Collapse (`0` person drift, `0` External flow).
pub fn step_regional_combat_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    // Lockstep two-pointer pruning against `world.assets.ships` (O(|map| + |ships|), zero BTreeMap::get lookups).
    {
        let mut ships_iter = world.assets.ships.keys().peekable();
        world.assets.ship_damage_profiles.retain(|sid, _| {
            while let Some(&sh_id) = ships_iter.peek() {
                match sh_id.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        ships_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        ships_iter.next();
                        return true;
                    }
                    std::cmp::Ordering::Greater => return false,
                }
            }
            false
        });
    }
    {
        let mut ships_iter = world.assets.ships.keys().peekable();
        world.assets.ship_deck_states.retain(|sid, _| {
            while let Some(&sh_id) = ships_iter.peek() {
                match sh_id.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        ships_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        ships_iter.next();
                        return true;
                    }
                    std::cmp::Ordering::Greater => return false,
                }
            }
            false
        });
    }

    let params = RegionalCombatParams::from_world(world);
    let field_regen = params.non_civ_field_regen_step_bp;
    let (t_max, t_immob, t_pd, t_pd_cells) = params.thresholds();

    let mut notes = Vec::new();
    let active_battle_sys: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();

    // Collect ONLY ships that actually need dockyard work into a `BTreeSet<ShipId>` (exact ascending
    // `ShipId` order identical to `world.assets.ships.keys()`), using lockstep two-pointer scans
    // against `world.assets.ships` (zero `BTreeMap::get` `_platform_memcmp` lookups).
    let mut repair_candidates: BTreeSet<ShipId> = BTreeSet::new();
    {
        let mut ships_iter = world.assets.ships.iter().peekable();
        for (sid, st) in &mut world.assets.ship_damage_profiles {
            let mut found = None;
            while let Some(&(sh_id, sh)) = ships_iter.peek() {
                match sh_id.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        ships_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        ships_iter.next();
                        found = Some(sh);
                        break;
                    }
                    std::cmp::Ordering::Greater => break,
                }
            }
            let Some(sh) = found else {
                continue;
            };
            if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                let in_battle =
                    matches!(&sh.location, LocationId::System(s) if active_battle_sys.contains(s));
                if !in_battle {
                    let mut changed = false;
                    for reg in DamageRegion::ALL {
                        let cur = st.region_bp(reg);
                        if cur < t_max {
                            st.region_integrity_bp
                                .insert(reg, cur.saturating_add(field_regen).min(t_max));
                            changed = true;
                        }
                    }
                    if changed
                        || st.region_integrity_bp.len() < DamageRegion::ALL.len()
                        || st.immobilized_for_boarding
                            != (st.region_bp(DamageRegion::ThrusterNozzles) <= t_immob)
                        || st.airlock_breached_for_boarding
                            != (st.region_bp(DamageRegion::PointDefenseAirlocks) <= t_pd
                                || (!st.breached_cells.is_empty()
                                    && st.region_bp(DamageRegion::PointDefenseAirlocks)
                                        <= t_pd_cells))
                    {
                        st.refresh_threshold_flags_with_thresholds(
                            t_max, t_immob, t_pd, t_pd_cells,
                        );
                    }
                }
            } else if st.limp_home.is_some() || st.has_any_regional_damage() {
                repair_candidates.insert(sid.clone());
            }
        }
    }
    {
        let mut ships_iter = world.assets.ships.iter().peekable();
        for (sid, m) in &world.assets.ship_maintenance {
            let mut found = None;
            while let Some(&(sh_id, sh)) = ships_iter.peek() {
                match sh_id.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        ships_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        ships_iter.next();
                        found = Some(sh);
                        break;
                    }
                    std::cmp::Ordering::Greater => break,
                }
            }
            let Some(sh) = found else {
                continue;
            };
            if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                continue;
            }
            if !repair_candidates.contains(sid)
                && m.active_parts.iter().any(|p| {
                    matches!(
                        p.condition,
                        InstalledPartCondition::Malfunctioning
                            | InstalledPartCondition::Damaged
                            | InstalledPartCondition::Destroyed
                    )
                })
            {
                repair_candidates.insert(sid.clone());
            }
        }
    }

    if !repair_candidates.is_empty() {
        let rules_data = world.data_arc();
        let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
        let mut yard_corp_by_sys: BTreeMap<String, String> = BTreeMap::new();
        for c in world.corps.values() {
            yard_corp_by_sys
                .entry(c.hq_system_id.clone())
                .or_insert_with(|| c.id.clone());
            for b in &c.branches {
                if let Some(p) = world.galaxy.planets.get(&b.planet_id) {
                    yard_corp_by_sys
                        .entry(p.system_id.clone())
                        .or_insert_with(|| c.id.clone());
                }
            }
        }
        let alloy_item = ItemKey::resource("alloys");
        for sid in repair_candidates {
            if let Some(msg) = step_dockyard_regional_repairs_for_ship(
                world,
                &sid,
                &params,
                &active_battle_sys,
                &yard_corp_by_sys,
                &alloy_item,
                &rules_data,
                &rules_luts,
            )? {
                notes.push(msg);
            }
        }
    }

    notes.extend(step_portless_starvation_collapse_day(world, &params)?);
    Ok(notes)
}

/// Authoritative handler for `SeatCommand::SetFleetTargetRegionDoctrine`.
/// Allowed for `Seat::Lord` on polity fleets and `Seat::Corp` on corporate security fleets/ships.
pub fn set_fleet_target_region_doctrine(
    world: &mut WorldV2,
    seat: &Seat,
    fleet_id: &str,
    target_region: &str,
) -> Result<String, CoreError> {
    let clean_fid = fleet_id.trim();
    if clean_fid.is_empty() {
        return Err(CoreError::InvalidAction("舰队编号不能为空".into()));
    }
    let doctrine = TargetRegionDoctrine::parse_str(target_region)?;

    match seat {
        Seat::Lord { polity_id } => {
            let pol = world
                .polities
                .get(polity_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
            let flt = pol
                .fleets
                .get(clean_fid)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到本国所属舰队: {clean_fid}")))?;
            if let Some(ref hid) = flt.owner_house {
                let revolting = world
                    .governance
                    .houses
                    .get(hid)
                    .is_some_and(|h| h.stance == HouseStance::Revolting);
                if revolting {
                    return Err(CoreError::InvalidAction(
                        "叛乱贵族私军舰队不听从皇室火控指令".into(),
                    ));
                }
            }
            let fname = flt.name.clone();
            world
                .assets
                .fleet_aim_doctrines
                .insert(clean_fid.to_string(), doctrine);
            Ok(format!(
                "皇家舰队「{fname}」({clean_fid}) 火控部位瞄准条令已切换为「{}」",
                doctrine.label_zh()
            ))
        }
        Seat::Corp { corp_id } => {
            if !world.corps.contains_key(corp_id) {
                return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
            }
            // Reject attempts by Corp to command a royal polity fleet!
            let is_polity_fleet = world
                .polities
                .values()
                .any(|p| p.fleets.contains_key(clean_fid));
            if is_polity_fleet {
                return Err(CoreError::InvalidAction(
                    "公司席位仅可为本公司自营安保船队配置瞄准部位条令，无权越权指挥皇家海军舰队"
                        .into(),
                ));
            }
            let corp_owner = OwnerId::Corp(corp_id.clone());
            let canonical_corp_fleet = format!("corp_fleet:{corp_id}");
            let valid_corp_target = clean_fid == corp_id
                || clean_fid == canonical_corp_fleet
                || clean_fid == "corp_security"
                || world.assets.ships.values().any(|s| {
                    s.owner == corp_owner
                        && (s.id == clean_fid || s.fleet_id.as_deref() == Some(clean_fid))
                });
            if !valid_corp_target {
                return Err(CoreError::InvalidAction(format!(
                    "找不到公司自营安保船队或舰船 `{clean_fid}`（可用 `{canonical_corp_fleet}` 或公司舰船 ID）"
                )));
            }
            world
                .assets
                .fleet_aim_doctrines
                .insert(clean_fid.to_string(), doctrine);
            if clean_fid == corp_id || clean_fid == "corp_security" {
                world
                    .assets
                    .fleet_aim_doctrines
                    .insert(canonical_corp_fleet, doctrine);
            }
            Ok(format!(
                "企业自营安保编队 ({clean_fid}) 火控部位瞄准条令已切换为「{}」",
                doctrine.label_zh()
            ))
        }
        Seat::System => {
            world
                .assets
                .fleet_aim_doctrines
                .insert(clean_fid.to_string(), doctrine);
            Ok(format!(
                "系统设定编队 {clean_fid} 部位瞄准条令 -> {}",
                doctrine.as_str()
            ))
        }
    }
}

/// Project `ViewShipRegionalDamage` for `ViewShip` & `ViewCorpShip` (100% pure Rust, zero JS math!).
pub fn project_ship_regional_damage(
    world: &WorldV2,
    ship_id: &str,
) -> Option<ViewShipRegionalDamage> {
    let ship = world.assets.ships.get(ship_id)?;
    let state = world
        .assets
        .ship_damage_profiles
        .get(ship_id)
        .cloned()
        .unwrap_or_default();
    let params = RegionalCombatParams::from_world(world);
    let grid = resolve_combat_block_grid_with_params(world, ship, &params);
    let mods = compute_ship_combat_modifiers_with_params(world, &params, ship_id);

    let mut mapped_by_reg: BTreeMap<DamageRegion, Vec<u8>> = BTreeMap::new();
    for c in &grid.cells {
        if let Some(reg) = c.primary_region {
            mapped_by_reg.entry(reg).or_default().push(c.cell_id);
        }
    }

    let mut region_map_str = BTreeMap::new();
    let mut rows = Vec::with_capacity(5);
    for reg in DamageRegion::ALL {
        let bp = state.region_bp(reg);
        region_map_str.insert(reg.as_str().to_string(), bp);
        let status_zh = if bp >= 8_500 {
            "完好"
        } else if bp >= 5_000 {
            "轻损"
        } else if bp > 1_500 {
            "重创"
        } else {
            "瘫痪"
        }
        .to_string();

        let effect_zh = match reg {
            DamageRegion::ThrusterNozzles => {
                if mods.immobilized || bp <= THRUSTER_IMMOBILIZED_THRESHOLD_BP {
                    "推进瘫痪·丧失战略撤退能力（断腿待擒）".to_string()
                } else {
                    format!(
                        "有效推进与机动效率 {}.{}%",
                        mods.accel_scale_bp / 100,
                        (mods.accel_scale_bp % 100) / 10
                    )
                }
            }
            DamageRegion::WeaponMounts => format!(
                "有效主副炮火力输出 {}.{}%",
                mods.firepower_scale_bp / 100,
                (mods.firepower_scale_bp % 100) / 10
            ),
            DamageRegion::PointDefenseAirlocks => {
                if state.airlock_breached_for_boarding {
                    "外舷近防撕裂·接舷气闸破口已暴露".to_string()
                } else {
                    format!(
                        "防空拦截网效率 {}.{}%",
                        mods.pd_scale_bp / 100,
                        (mods.pd_scale_bp % 100) / 10
                    )
                }
            }
            DamageRegion::ThermalPowerTrunk => format!(
                "持续供电与排热占空比 {}.{}%",
                mods.duty_cycle_scale_bp / 100,
                (mods.duty_cycle_scale_bp % 100) / 10
            ),
            DamageRegion::CommandBridgeSensors => format!(
                "远程火控锁定与编队协同 {}.{}%",
                mods.accuracy_and_cmd_scale_bp / 100,
                (mods.accuracy_and_cmd_scale_bp % 100) / 10
            ),
        };

        rows.push(ViewDamageRegionRow {
            region: reg.as_str().to_string(),
            label_zh: reg.label_zh().to_string(),
            integrity_bp: bp,
            status_zh,
            effect_zh,
            mapped_cells: mapped_by_reg.remove(&reg).unwrap_or_default(),
        });
    }

    let limp_home = state.limp_home.as_ref().map(|lh| {
        let target_port_name = world
            .galaxy
            .systems
            .get(&lh.target_port_system_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| lh.target_port_system_id.clone());
        ViewLimpHomeStatus {
            origin_system_id: lh.origin_system_id.clone(),
            target_port_system_id: lh.target_port_system_id.clone(),
            target_port_name,
            remaining_hops: lh.remaining_hops.clone(),
            hop_days_left: lh.hop_days_left,
            started_day: lh.started_day,
            reason_zh: lh.reason_zh.clone(),
        }
    });

    Some(ViewShipRegionalDamage {
        keel_integrity_bp: state.keel_integrity_bp,
        thruster_nozzles_bp: state.region_bp(DamageRegion::ThrusterNozzles),
        weapon_mounts_bp: state.region_bp(DamageRegion::WeaponMounts),
        point_defense_airlocks_bp: state.region_bp(DamageRegion::PointDefenseAirlocks),
        thermal_power_trunk_bp: state.region_bp(DamageRegion::ThermalPowerTrunk),
        command_bridge_sensors_bp: state.region_bp(DamageRegion::CommandBridgeSensors),
        region_integrity_bp: region_map_str,
        regions: rows,
        breached_cells: state.breached_cells.iter().copied().collect(),
        depressurized_cells: state.depressurized_cells.iter().copied().collect(),
        immobilized_for_boarding: state.immobilized_for_boarding || mods.immobilized,
        airlock_breached_for_boarding: state.airlock_breached_for_boarding,
        limp_home,
        prime_for_modernization: state.prime_for_modernization,
        limp_home_count: state.limp_home_count,
        starvation_zero_days: state.starvation_zero_days,
        effective_firepower_scale_bp: mods.firepower_scale_bp as u16,
        effective_duty_cycle_scale_bp: mods.duty_cycle_scale_bp as u16,
        effective_accuracy_scale_bp: mods.accuracy_and_cmd_scale_bp as u16,
        last_damage_note_zh: state.last_damage_note_zh,
    })
}

// ============================= 9. Unit Tests (Done Criteria #1, #2, #3) =============================

#[cfg(test)]
mod tests {
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::ship_blocks::evaluate_macro_block_layout;
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::military;
    use crate::v2::ship_blocks::MacroBlockPlacement;
    use crate::v2::ship_cohorts::{embark_persons_to_ship, verify_all_ship_cohorts_conserved, ShipCohortRole};
    use crate::v2::types::{
        CommandEnvelope, FleetDoctrine, GalaxySpec, MaterialFamily, SeatCommand, V2RulesConfig,
    };

    fn boot_two_empire_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.to_string(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            format!("room_{seed}"),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn register_macro_block_ship(
        world: &mut WorldV2,
        polity_id: &str,
        fleet_id: &str,
        system_id: &str,
        name: &str,
        layout: MacroBlockLayout,
        embark_civilians: i64,
    ) -> ShipId {
        let eval = evaluate_macro_block_layout(world.corps.get(&world.player_corp_id), &layout);
        let specs = eval.synthesized_specs.clone();
        let sid = world.ids.alloc("shp");
        let crew_need = specs.crew_nominal as i64;

        world
            .assets
            .register_ship(ShipInstance {
                id: sid.clone(),
                name: name.to_string(),
                owner: OwnerId::Polity(polity_id.to_string()),
                blueprint_id: "bp_macro_test".to_string(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(system_id.to_string()),
                fleet_id: Some(fleet_id.to_string()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();

        let mut fo_map = BTreeMap::new();
        for blk in &layout.blocks {
            if let (Ok(cov), Some(fo)) = (blk.covered_cells(layout.chassis), blk.fitout) {
                for c in cov {
                    fo_map.insert(c, fo);
                }
            }
        }
        world.assets.ship_fitouts.insert(sid.clone(), fo_map);
        world.assets.ship_block_layouts.insert(sid.clone(), layout);
        world.assets.ship_block_evals.insert(sid.clone(), eval);

        let cap_planet = world.polities[polity_id].capital_planet_id.clone();
        if let Some(pool) = world
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&cap_planet))
        {
            // Expand test planet civilian & naval reserve capacity cleanly while keeping pool accounting exact
            pool.naval_reserve_persons += crew_need + 2_000;
            pool.civilian_persons += embark_civilians + 10_000;
        }
        if let Some(pl) = world.galaxy.planets.get_mut(&cap_planet) {
            let new_tot = world.polities[polity_id].pop_pools[&cap_planet].total_persons();
            pl.population = new_tot / crate::v2::types::PERSONS_PER_POP;
        }

        embark_persons_to_ship(
            world,
            polity_id,
            &cap_planet,
            &sid,
            ShipCohortRole::NavalCrew,
            crew_need,
        )
        .unwrap();
        if embark_civilians > 0 {
            embark_persons_to_ship(
                world,
                polity_id,
                &cap_planet,
                &sid,
                ShipCohortRole::Civilian,
                embark_civilians,
            )
            .unwrap();
        }

        let pol = world.polities.get_mut(polity_id).unwrap();
        pol.fleets
            .entry(fleet_id.to_string())
            .or_insert_with(|| FleetV2 {
                id: fleet_id.to_string(),
                name: format!("测试舰队-{fleet_id}"),
                owner_polity: polity_id.to_string(),
                owner_house: None,
                system_id: system_id.to_string(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: Vec::new(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 3_500,
            })
            .ship_ids
            .push(sid.clone());

        space_city::ensure_ship_space_city_initialized(world, &sid);
        verify_all_ship_cohorts_conserved(world).unwrap();
        sid
    }

    #[test]
    fn aim_doctrine_cripples_thrusters_and_airlocks_with_megabay_depressurization_vs_honeycomb_isolation() {
        let mut world = boot_two_empire_world("p3_reg_aim_1");
        let emp0_cap = world.polities["empire_0"].capital_system_id.clone();
        let emp1_cap = world.polities["empire_1"].capital_system_id.clone();
        let sys_battle = world
            .galaxy
            .systems
            .values()
            .find(|s| s.id != emp0_cap && s.id != emp1_cap && s.owner_polity.is_none())
            .map(|s| s.id.clone())
            .unwrap();
        military::set_diplomacy(&mut world, "empire_0", "empire_1", "declare_war").unwrap();

        // Controlled apples-to-apples twin Capital hulls in `sys_battle`:
        // 1) `open_bay_cap`: flanks (cells 3&6, 5&8) are `2x1 OpenMegaBay` + bow cell #0 left empty skeleton corridor!
        // 2) `honeycomb_cap`: flanks (cells 3&6, 5&8) are `2x1 HoneycombCellDeck` with auto-sealing blast doors!
        let b = |anchor_cell: u8, sr: u8, sc: u8, shell: HullShellKind, fitout: FitOutKind| {
            MacroBlockPlacement {
                anchor_cell,
                span_rows: sr,
                span_cols: sc,
                shell,
                fitout: Some(fitout),
            }
        };

        let open_layout = MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                // Cell #0 intentionally left EMPTY skeleton corridor to verify unattenuated frontal penetration!
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 2, 1, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, 2, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: "proc_standard".to_string(),
            preferred_hull_class: Some(HullClass::Battleship),
        };

        let honeycomb_layout = MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 2, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, 2, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: "proc_standard".to_string(),
            preferred_hull_class: Some(HullClass::Battleship),
        };

        let open_ship = register_macro_block_ship(
            &mut world,
            "empire_1",
            "flt_def_open",
            &sys_battle,
            "通高商街巨舰",
            open_layout,
            40_000,
        );
        let honey_ship = register_macro_block_ship(
            &mut world,
            "empire_1",
            "flt_def_honey",
            &sys_battle,
            "蜂窝隔舱巨舰",
            honeycomb_layout,
            40_000,
        );

        // Verify frontal empty corridor (#0) penetration: a frontal volley on `open_ship` skips empty #0 and hits cell #3 behind it!
        let grid_open = resolve_combat_block_grid(&world, &world.assets.ships[&open_ship]);
        assert_eq!(grid_open.cells[0].shell, None, "cell #0 must be empty corridor");
        assert_eq!(shell_occlusion_absorb_bp(&world, grid_open.cells[0].shell, false), 0);

        // Spawn an empire_0 strike fleet in `sys_battle` and issue `SetFleetTargetRegionDoctrine` via `apply_command`!
        let att_layout = synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought");
        let _att_1 = register_macro_block_ship(
            &mut world,
            "empire_0",
            "flt_strike",
            &sys_battle,
            "破交主力一号",
            att_layout.clone(),
            0,
        );
        let _att_2 = register_macro_block_ship(
            &mut world,
            "empire_0",
            "flt_strike",
            &sys_battle,
            "破交主力二号",
            att_layout.clone(),
            0,
        );
        let _att_3 = register_macro_block_ship(
            &mut world,
            "empire_0",
            "flt_strike",
            &sys_battle,
            "破交主力三号",
            att_layout,
            0,
        );

        let room_id = world.room_id.clone();
        let lord_seat = Seat::Lord {
            polity_id: "empire_0".to_string(),
        };
        let rec1 = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: lord_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetFleetTargetRegionDoctrine {
                    fleet_id: "flt_strike".to_string(),
                    target_region: "thruster_nozzles".to_string(),
                },
            },
        );
        assert!(rec1.ok, "{}", rec1.message);
        assert_eq!(
            world.assets.fleet_aim_doctrines["flt_strike"],
            TargetRegionDoctrine::ThrusterNozzles
        );

        // Also verify Corp seat can set aiming doctrine on its own corporate security fleet, and is blocked from royal fleets!
        let corp_seat = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let bad_corp = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 2,
                seat: corp_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::SetFleetTargetRegionDoctrine {
                    fleet_id: "flt_strike".to_string(),
                    target_region: "weapon_mounts".to_string(),
                },
            },
        );
        assert!(!bad_corp.ok);
        let ok_corp = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 3,
                seat: corp_seat,
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::SetFleetTargetRegionDoctrine {
                    fleet_id: "corp_fleet:corp_0".to_string(),
                    target_region: "point_defense_airlocks".to_string(),
                },
            },
        );
        assert!(ok_corp.ok, "{}", ok_corp.message);

        // Phase A: Fight with `thruster_nozzles` doctrine until both defenders' propulsion is crippled (`immobilized_for_boarding == true`)!
        for _ in 0..8 {
            world.clock.day += 1;
            military::step_military_day(&mut world);
            let o_imm = world
                .assets
                .ship_damage_profiles
                .get(&open_ship)
                .is_some_and(|s| s.immobilized_for_boarding);
            let h_imm = world
                .assets
                .ship_damage_profiles
                .get(&honey_ship)
                .is_some_and(|s| s.immobilized_for_boarding);
            if o_imm && h_imm {
                break;
            }
        }

        // Phase B: Switch aiming doctrine to `point_defense_airlocks` to tear open PD & boarding airlocks and hit outer flank bays!
        let rec2 = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 4,
                seat: lord_seat,
                nonce: 4,
                target_day: None,
                cmd: SeatCommand::SetFleetTargetRegionDoctrine {
                    fleet_id: "flt_strike".to_string(),
                    target_region: "point_defense_airlocks".to_string(),
                },
            },
        );
        assert!(rec2.ok, "{}", rec2.message);

        for _ in 0..18 {
            world.clock.day += 1;
            military::step_military_day(&mut world);
            let o_br = world
                .assets
                .ship_damage_profiles
                .get(&open_ship)
                .is_some_and(|s| s.airlock_breached_for_boarding);
            let h_br = world
                .assets
                .ship_damage_profiles
                .get(&honey_ship)
                .is_some_and(|s| s.airlock_breached_for_boarding);
            if o_br && h_br {
                break;
            }
        }

        // Both Capital hulls MUST still exist (keel intact, immobilized for boarding instead of vaporized!)
        assert!(world.assets.ships.contains_key(&open_ship));
        assert!(world.assets.ships.contains_key(&honey_ship));

        let st_open = &world.assets.ship_damage_profiles[&open_ship];
        let st_honey = &world.assets.ship_damage_profiles[&honey_ship];

        assert!(
            st_open.immobilized_for_boarding
                && st_open.region_bp(DamageRegion::ThrusterNozzles) <= THRUSTER_IMMOBILIZED_THRESHOLD_BP,
            "open_ship thrusters must be crippled: {:?}",
            st_open
        );
        assert!(
            st_honey.immobilized_for_boarding
                && st_honey.region_bp(DamageRegion::ThrusterNozzles) <= THRUSTER_IMMOBILIZED_THRESHOLD_BP,
            "honey_ship thrusters must be crippled: {:?}",
            st_honey
        );
        assert!(
            st_open.airlock_breached_for_boarding
                && st_open.region_bp(DamageRegion::PointDefenseAirlocks) <= PD_AIRLOCK_BREACH_THRESHOLD_BP,
            "open_ship PD/airlocks must be breached for boarding: {:?}",
            st_open
        );
        assert!(
            st_honey.airlock_breached_for_boarding
                && st_honey.region_bp(DamageRegion::PointDefenseAirlocks) <= PD_AIRLOCK_BREACH_THRESHOLD_BP,
            "honey_ship PD/airlocks must be breached for boarding: {:?}",
            st_honey
        );

        // OpenMegaBay (`2x1` cells 3 & 6 / 5 & 8) suffers whole-bay multi-cell depressurization + higher civilian casualties,
        // whereas HoneycombCellDeck auto-seals blast doors (`0` depressurized cells)!
        assert!(
            st_open.depressurized_cells.len() >= 2,
            "OpenMegaBay breach must trigger multi-cell whole-bay depressurization, got {:?}",
            st_open.depressurized_cells
        );
        assert!(
            st_honey.depressurized_cells.is_empty(),
            "HoneycombCellDeck blast doors must isolate breach with 0 whole-bay depressurization, got {:?}",
            st_honey.depressurized_cells
        );
        let open_rem_persons = ship_cohorts::total_shipboard_persons(&world, &open_ship);
        let honey_rem_persons = ship_cohorts::total_shipboard_persons(&world, &honey_ship);
        assert!(
            open_rem_persons < honey_rem_persons,
            "OpenMegaBay depressurization must inflict strictly heavier civilian/crew shock casualties ({open_rem_persons} vs {honey_rem_persons})"
        );

        // Verify `ViewShipRegionalDamage` projection parity!
        let proj_open = project_ship_regional_damage(&world, &open_ship).expect("must project");
        assert!(proj_open.immobilized_for_boarding && proj_open.airlock_breached_for_boarding);
        assert_eq!(proj_open.regions.len(), 5);

        // Verify strict ledger & natural-person conservation!
        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn titan_keel_survives_100_conventional_seeds_and_battered_capital_limps_home_for_repair() {
        // Part 1: 100 deterministic seeds of conventional solo / small-fleet combat (1 Battleship + 2 Cruisers + 2 Destroyers)
        // against a `Titan` over 15 battle rounds -> Titan structural keel destruction rate MUST be < 1% (0 in 100)!
        let base_world = boot_two_empire_world("p3_titan_keel_100");
        let sys_arena = base_world.polities["empire_1"].capital_system_id.clone();
        let titan_layout = synthesize_preset_layout(BlockChassisTier::Titan, "dreadnought");
        let cap_layout = synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought");
        let med_layout = synthesize_preset_layout(BlockChassisTier::Medium, "cruiser_combatant");
        let sml_layout = synthesize_preset_layout(BlockChassisTier::Small, "strike_destroyer");

        let mut titan_destroyed_count = 0usize;
        for seed_idx in 0..100u64 {
            let mut w = base_world.clone();
            w.map_seed = format!("titan_duel_seed_{seed_idx}");
            military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();

            let titan_id = register_macro_block_ship(
                &mut w,
                "empire_1",
                "flt_titan",
                &sys_arena,
                "天穹不沉泰坦",
                titan_layout.clone(),
                150_000,
            );
            // Small enemy fleet: 1 Capital + 2 Medium Cruisers + 2 Small Destroyers (`total_cmd = 8 + 8 + 4 = 20 < 48`)
            register_macro_block_ship(&mut w, "empire_0", "flt_raid", &sys_arena, "敌战列", cap_layout.clone(), 0);
            register_macro_block_ship(&mut w, "empire_0", "flt_raid", &sys_arena, "敌巡一", med_layout.clone(), 0);
            register_macro_block_ship(&mut w, "empire_0", "flt_raid", &sys_arena, "敌巡二", med_layout.clone(), 0);
            register_macro_block_ship(&mut w, "empire_0", "flt_raid", &sys_arena, "敌驱一", sml_layout.clone(), 0);
            register_macro_block_ship(&mut w, "empire_0", "flt_raid", &sys_arena, "敌驱二", sml_layout.clone(), 0);

            for _ in 0..15 {
                w.clock.day += 1;
                military::step_military_day(&mut w);
                if w.battles.is_empty() {
                    break;
                }
            }
            if !w.assets.ships.contains_key(&titan_id)
                || w.assets.ships[&titan_id].hp_milli <= 0
                || w.assets
                    .ship_damage_profiles
                    .get(&titan_id)
                    .is_some_and(|st| st.keel_integrity_bp == 0)
            {
                titan_destroyed_count += 1;
            }
        }
        assert_eq!(
            titan_destroyed_count, 0,
            "Titan structural keel destruction rate in 100 conventional small-fleet battles must be 0 (< 1%)"
        );

        // Part 2: Battered Capital ship with `ThrusterNozzles > 1,200 bp` enters `LimpHome`, disengages to friendly shipyard,
        // repairs 5-region damage using real funds/spares, and flags `prime_for_modernization == true`!
        let mut w = boot_two_empire_world("p3_limp_home_cap");
        let home_sys = w.polities["empire_0"].capital_system_id.clone();
        let front_sys = w.galaxy.systems[&home_sys]
            .neighbors
            .first()
            .cloned()
            .expect("capital must have neighbor");
        w.galaxy.systems.get_mut(&front_sys).unwrap().owner_polity = Some("empire_1".into());
        military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();

        let vet_cap = register_macro_block_ship(
            &mut w,
            "empire_0",
            "flt_vanguard",
            &front_sys,
            "远征老旗舰·定远号",
            cap_layout.clone(),
            25_000,
        );
        // Outnumber `vet_cap` in `front_sys` with 3 enemy Capital dreadnoughts (using `weapon_mounts` aim so thrusters stay > 1,200 bp!)
        for k in 0..3 {
            register_macro_block_ship(
                &mut w,
                "empire_1",
                "flt_ambush",
                &front_sys,
                &format!("敌主力舰-{k}"),
                cap_layout.clone(),
                0,
            );
        }
        w.assets
            .fleet_aim_doctrines
            .insert("flt_ambush".into(), TargetRegionDoctrine::WeaponMounts);

        let mut saw_limp_home = false;
        for _ in 0..12 {
            w.clock.day += 1;
            military::step_military_day(&mut w);
            if w.assets
                .ship_damage_profiles
                .get(&vet_cap)
                .is_some_and(|st| st.limp_home.is_some())
            {
                saw_limp_home = true;
                break;
            }
        }
        assert!(
            saw_limp_home,
            "battered Capital ship with ThrusterNozzles > 1,200 bp must trigger LimpHome instead of dying!"
        );
        assert!(w.assets.ships.contains_key(&vet_cap));
        assert_ne!(
            w.assets.ships[&vet_cap].location,
            LocationId::System(front_sys),
            "LimpHome ship must immediately disengage out of the battle system"
        );

        // Step days via `step_day_v2` until `vet_cap` reaches `home_sys` shipyard and completes dockyard repair!
        let ai_w = V2AiWeights::default();
        for _ in 0..20 {
            step_day_v2(&mut w, &ai_w).unwrap();
            let repaired = w
                .assets
                .ship_damage_profiles
                .get(&vet_cap)
                .is_some_and(|st| st.limp_home.is_none() && st.prime_for_modernization);
            if repaired {
                break;
            }
        }

        let st_after = &w.assets.ship_damage_profiles[&vet_cap];
        assert!(
            st_after.limp_home.is_none() && st_after.prime_for_modernization && st_after.limp_home_count >= 1,
            "veteran hull must finish dockyard repair and flag prime_for_modernization: {:?}",
            st_after
        );
        assert!(st_after.region_bp(DamageRegion::WeaponMounts) >= 8_500);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn portless_empire_supply_exhaustion_triggers_conserved_surrender_or_exile_nomad_ark_with_zero_person_drift() {
        let mut w = boot_two_empire_world("p3_portless_collapse");
        let emp1_cap_sys = w.polities["empire_1"].capital_system_id.clone();
        let emp0_cap_sys = w.polities["empire_0"].capital_system_id.clone();
        // Find a neutral deep-space system free of empire_0 fleets
        let deep_space_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| s.id != emp1_cap_sys && s.id != emp0_cap_sys && s.owner_polity.is_none())
            .map(|s| s.id.clone())
            .unwrap();

        military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();

        // Spawn two Capital space-city arks for `empire_1`, each carrying 120,000 embarked civilians + naval crew!
        let ark_layout = crate::v2::voyagers::synthesize_voyager_ark_layout();
        let ship_surrender = register_macro_block_ship(
            &mut w,
            "empire_1",
            "flt_trapped",
            &emp0_cap_sys, // hostile system with empire_0's home fleet present!
            "困守巨舰·天枢俘号",
            ark_layout.clone(),
            120_000,
        );
        let ship_exile = register_macro_block_ship(
            &mut w,
            "empire_1",
            "flt_deep",
            &deep_space_sys, // neutral deep space with zero enemy fleets!
            "远航孤舟·星海流亡号",
            ark_layout,
            120_000,
        );

        // Snapshot total galaxy natural persons across all PlanetPopPools BEFORE portless collapse
        let total_galaxy_persons_before: i64 = w
            .polities
            .values()
            .flat_map(|p| p.pop_pools.values())
            .map(|pool| pool.total_persons())
            .sum();
        let surrender_onboard_before = ship_cohorts::total_shipboard_persons(&w, &ship_surrender);
        let exile_onboard_before = ship_cohorts::total_shipboard_persons(&w, &ship_exile);
        assert!(surrender_onboard_before > 120_000 && exile_onboard_before > 120_000);

        // Now `empire_1` loses ALL operational planets (occupied by `empire_0`) AND both ships exhaust food & propellant!
        for sys in w.galaxy.systems.values_mut() {
            if sys.owner_polity.as_deref() == Some("empire_1") {
                sys.occupied_by = Some("empire_0".to_string());
            }
        }
        assert!(!polity_has_operational_unoccupied_planet(&w, "empire_1"));

        for sid in [&ship_surrender, &ship_exile] {
            let city = w.assets.space_cities.get_mut(sid).unwrap();
            city.supply_hold.food_days_milli = Milli::ZERO;
            city.supply_hold.propellant_milli = Milli::ZERO;
            city.supply_hold.consumer_goods_milli = Milli::ZERO;
            let sh = w.assets.ships.get_mut(sid).unwrap();
            sh.fuel_ratio_bp = 0;
            sh.remaining_dv_milli = 0;
            sh.supply_ratio_bp = 0;
        }

        let initial_ext_flow = w.ledger.cumulative_external_flow;
        let initial_nomad_count = w.governance.voyager_book.nomad_guilds.len();

        // Step 15 days of portless starvation (`supply_ratio_bp == 0` for 15 days)!
        for day_i in 1..=15 {
            w.clock.day += 1;
            let _ = space_city::step_space_city_day(&mut w).unwrap();
            let notes = step_regional_combat_day(&mut w).unwrap();
            if day_i < 15 {
                assert_eq!(w.assets.ships[&ship_surrender].supply_ratio_bp, 0);
                assert_eq!(w.assets.ships[&ship_exile].supply_ratio_bp, 0);
            } else {
                assert!(
                    notes.iter().any(|n| n.contains("失港断粮投降"))
                        && notes.iter().any(|n| n.contains("流亡方舟自立")),
                    "day 15 must emit both conserved surrender and exile ark events: {notes:?}"
                );
            }
        }

        // 1. Verify `ship_surrender` surrendered intact to `empire_0` with crew converted to `Prisoner` (`crew_assigned == 0`)!
        assert_eq!(
            w.assets.ships[&ship_surrender].owner,
            OwnerId::Polity("empire_0".into())
        );
        assert_eq!(w.assets.ships[&ship_surrender].crew_assigned, 0);
        assert_eq!(
            ship_cohorts::total_shipboard_persons(&w, &ship_surrender),
            surrender_onboard_before,
            "0 lives may be deleted on portless surrender!"
        );
        let has_prisoners = w.assets.ship_cohorts[&ship_surrender]
            .iter()
            .any(|c| c.role == ShipCohortRole::Prisoner && c.persons > 0);
        assert!(has_prisoners, "surrendered military crew must convert to Prisoner cohorts");

        // 2. Verify `ship_exile` transformed into a new exiled neutral `NomadGuild` ark registered in `voyager_book.nomad_guilds`!
        let expected_guild_id = format!("nomad:exile_{ship_exile}");
        assert_eq!(
            w.assets.ships[&ship_exile].owner,
            OwnerId::NpcEco(expected_guild_id.clone())
        );
        assert_eq!(
            w.governance.voyager_book.nomad_guilds.len(),
            initial_nomad_count + 1
        );
        assert!(
            w.governance
                .voyager_book
                .nomad_guilds
                .contains_key(&expected_guild_id)
        );
        assert_eq!(
            ship_cohorts::total_shipboard_persons(&w, &ship_exile),
            exile_onboard_before,
            "0 lives may be deleted when transforming into an exiled NomadGuild ark!"
        );

        // 3. Verify ZERO natural-person drift across the entire galaxy and ZERO External money creation!
        let total_galaxy_persons_after: i64 = w
            .polities
            .values()
            .flat_map(|p| p.pop_pools.values())
            .map(|pool| pool.total_persons())
            .sum();
        assert_eq!(
            total_galaxy_persons_after, total_galaxy_persons_before,
            "galaxy-wide natural person total must have 0 drift!"
        );
        assert_eq!(w.ledger.cumulative_external_flow, initial_ext_flow);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn lifecycle_sla_upkeep_reliability_malfunction_battle_part_destruction_stops_vendor_fee_until_overhaul() {
        use crate::v2::types::{
            base_part_unit_monthly_upkeep_milli, InstalledComponentSnapV2,
            ShipInstalledPartRecord, ShipOriginV2, YardScale,
        };

        let mut world = boot_two_empire_world("p5_lifecycle_sla_battle_maint");
        let initial_ext = world.ledger.cumulative_external_flow;
        let polity_id = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let cap_sys = world.polities[&polity_id].capital_system_id.clone();

        // Ensure ample zero-sum internal liquidity on Polity & Corp without touching External!
        for npc in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
            let npc_acc = AccountId::NpcEco(npc.into());
            let bal = world.ledger.balance(&npc_acc);
            let move_amt = (bal - Milli::from_int(500)).max(Milli::ZERO);
            if move_amt > Milli::ZERO {
                let half = Milli(move_amt.raw() / 2);
                if half > Milli::ZERO {
                    world
                        .ledger
                        .transfer(
                            npc_acc.clone(),
                            AccountId::Corp(corp_id.clone()),
                            half,
                            "test_internal_corp_liquidity",
                            None,
                        )
                        .unwrap();
                    world
                        .ledger
                        .transfer(
                            npc_acc,
                            AccountId::Polity(polity_id.clone()),
                            move_amt - half,
                            "test_internal_polity_liquidity",
                            None,
                        )
                        .unwrap();
                }
            }
        }

        // License external vendor `leiting_ordnance` (`HeavyNavalOrdnance` -> Weapon `comp_frontier_heavy_naval_ordnance_gen2`)
        crate::v2::patent_ecosystem::license_vendor_patent(
            &mut world,
            &corp_id,
            "leiting_ordnance".to_string(),
            "per_hull".to_string(),
        )
        .unwrap();
        let weapon_comp_id = "comp_frontier_heavy_naval_ordnance_gen2".to_string();
        assert!(
            world.corps[&corp_id]
                .science
                .components
                .contains_key(&weapon_comp_id),
            "licensing leiting_ordnance must materialize {weapon_comp_id}"
        );

        // Save a MegaCorp Battleship blueprint and equip its primary weapon mount(s) with `leiting_ordnance` ordnance
        let room_id = world.room_id.clone();
        let save_rec = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 1,
                seat: Seat::Corp {
                    corp_id: corp_id.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SaveBlueprint {
                    name: "雷霆重炮主力战列舰".to_string(),
                    hull_class: HullClass::Battleship,
                    thruster_tier: 2,
                    armor_tier: 2,
                    weapon_tier: 2,
                    automation_tier: 1,
                    process_id: "proc_standard".to_string(),
                    slots: None,
                },
            },
        );
        assert!(save_rec.ok, "{}", save_rec.message);
        let bp_id = world.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "雷霆重炮主力战列舰")
            .unwrap()
            .id
            .clone();

        let installed_snaps: Vec<InstalledComponentSnapV2> = {
            let corp = world.corps.get_mut(&corp_id).unwrap();
            let bp = corp.blueprints.get_mut(&bp_id).unwrap();
            for sl in &mut bp.slots {
                let is_main_wpn = corp
                    .science
                    .components
                    .get(&sl.component_id)
                    .is_some_and(|c| {
                        map_part_to_damage_region(c.category, &c.subtype)
                            == DamageRegion::WeaponMounts
                    });
                if is_main_wpn {
                    sl.component_id = weapon_comp_id.clone();
                }
            }
            let bp_slots = bp.slots.clone();
            let mut snaps = Vec::with_capacity(bp_slots.len());
            for sl in &bp_slots {
                if let Some(comp) = corp.science.components.get(&sl.component_id) {
                    let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                    snaps.push(InstalledComponentSnapV2 {
                        slot_id: sl.slot_id.clone(),
                        category: comp.category,
                        component_id: comp.id.clone(),
                        component_name: comp.name.clone(),
                        revision: comp.revision,
                        subtype: comp.subtype.clone(),
                        process_id: comp.process_id.clone(),
                        innovation_score_bp: cs.innovation_score_bp,
                    });
                }
            }
            snaps
        };

        let cap_layout = synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought");
        let ship_id = register_macro_block_ship(
            &mut world,
            &polity_id,
            "flt_royal_bb",
            &cap_sys,
            "天罚级·雷霆一号",
            cap_layout,
            0,
        );
        {
            let sh = world.assets.ships.get_mut(&ship_id).unwrap();
            sh.blueprint_id = bp_id.clone();
            sh.specs.hull_class = HullClass::Battleship;
            sh.origin = Some(ShipOriginV2 {
                hull_serial: "C-3000-01".to_string(),
                block_label: "Block 1".to_string(),
                keel_laid_day: 1,
                commissioned_day: 1,
                yard_scale: YardScale::Capital,
                installed_components: installed_snaps,
            });
        }

        let _ = crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            &mut world,
            &ship_id,
            &corp_id,
        );
        assert!(
            world.assets.ship_maintenance.contains_key(&ship_id),
            "ship_maintenance ledger must contain registered Battleship"
        );

        // Isolate `leiting_ordnance` vendor billing strictly to `ship_id`'s WeaponMounts part(s)
        for (sid, m) in &mut world.assets.ship_maintenance {
            for p in &mut m.active_parts {
                if sid == &ship_id
                    && map_part_to_damage_region(p.category, &p.subtype)
                        == DamageRegion::WeaponMounts
                {
                    p.component_id = weapon_comp_id.clone();
                    p.source_vendor_id = Some("leiting_ordnance".to_string());
                } else if p.source_vendor_id.as_deref() == Some("leiting_ordnance") {
                    p.source_vendor_id = None;
                }
            }
        }
        {
            let maint = world.assets.ship_maintenance.get_mut(&ship_id).unwrap();
            let has_wpn = maint.active_parts.iter().any(|p| {
                map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts
            });
            if !has_wpn {
                maint.active_parts.push(ShipInstalledPartRecord {
                    part_instance_id: format!("{ship_id}:part_wpn_0"),
                    slot_or_region: "hardpoint_1".to_string(),
                    category: ComponentCategory::Weapon,
                    component_id: weapon_comp_id.clone(),
                    component_name: "多级磁阻高穿甲重炮 (Gen.2)".to_string(),
                    subtype: "railgun".to_string(),
                    revision: 1,
                    quantity: 2,
                    source_vendor_id: Some("leiting_ordnance".to_string()),
                    reliability_bp: 7_500,
                    wear_bp: 0,
                    condition: InstalledPartCondition::Active,
                    operating_months: 0,
                    base_unit_upkeep_milli: base_part_unit_monthly_upkeep_milli(
                        ComponentCategory::Weapon,
                    ),
                    last_month_upkeep_paid: Milli::ZERO,
                    maint_funding_bp: 10_000,
                    effective_perf_bp: 10_000,
                });
            }
        }

        // 1. Compare monthly SLA & vendor part upkeep at teething reliability (`7,500 bp`) vs matured reliability (`9,700 bp`)!
        let mut w_low = world.clone();
        let mut w_mature = world.clone();
        {
            let m_low = w_low.assets.ship_maintenance.get_mut(&ship_id).unwrap();
            m_low.hull_reliability_bp = 7_500;
            for p in &mut m_low.active_parts {
                if map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts {
                    p.reliability_bp = 7_500;
                } else {
                    p.reliability_bp = 9_700;
                }
            }
            let m_mat = w_mature.assets.ship_maintenance.get_mut(&ship_id).unwrap();
            m_mat.hull_reliability_bp = 9_700;
            for p in &mut m_mat.active_parts {
                if map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts {
                    p.reliability_bp = 9_700;
                } else {
                    p.reliability_bp = 9_700;
                }
            }
        }

        let vendor_acc = AccountId::NpcEco("vendor:leiting_ordnance".to_string());
        let pol_acc = AccountId::Polity(polity_id.clone());

        let pol_before_low = w_low.ledger.balance(&pol_acc);
        let vendor_before_low = w_low.ledger.balance(&vendor_acc);
        crate::v2::corp_logistics::settle_corp_logistics_and_finance_month(&mut w_low).unwrap();
        let sla_paid_low = w_low.assets.ship_maintenance[&ship_id].last_month_sla_paid;
        let vendor_fee_low = w_low.ledger.balance(&vendor_acc) - vendor_before_low;
        assert!(
            sla_paid_low > Milli::ZERO && w_low.ledger.balance(&pol_acc) < pol_before_low,
            "monthly settlement must transfer positive SLA fee Polity -> Corp (got {sla_paid_low:?})"
        );
        assert!(
            vendor_fee_low > Milli::ZERO,
            "monthly settlement must transfer positive vendor part fee Corp -> vendor:leiting_ordnance (got {vendor_fee_low:?})"
        );

        let vendor_before_mat = w_mature.ledger.balance(&vendor_acc);
        crate::v2::corp_logistics::settle_corp_logistics_and_finance_month(&mut w_mature).unwrap();
        let sla_paid_mat = w_mature.assets.ship_maintenance[&ship_id].last_month_sla_paid;
        let vendor_fee_mat = w_mature.ledger.balance(&vendor_acc) - vendor_before_mat;
        assert!(
            vendor_fee_low > vendor_fee_mat && sla_paid_low >= sla_paid_mat,
            "teething reliability (7,500 bp) must cost strictly higher monthly upkeep than matured reliability (9,700 bp): vendor {vendor_fee_low:?} vs {vendor_fee_mat:?}, sla {sla_paid_low:?} vs {sla_paid_mat:?}"
        );

        // Continue lifecycle on `world = w_low`
        let mut world = w_low;
        let combat_cycles_before = world.corps[&corp_id]
            .science
            .reliability_telemetry
            .get(&weapon_comp_id)
            .map(|t| t.combat_stress_cycles)
            .unwrap_or(0);

        // Hold ship docked at `cap_sys` during live-fire testing (`fuel_ratio_bp = 0` prevents LimpHome relocation while `attacker_cmd = 8` preserves Capital keel)
        world.assets.ships.get_mut(&ship_id).unwrap().fuel_ratio_bp = 0;

        // 2a. Verify low-reliability (`7,500 bp`) in-combat malfunction hazard triggers `InstalledPartCondition::Malfunctioning`!
        let mut saw_malfunction = false;
        for r in 1..=45u32 {
            apply_round_regional_combat_damage(
                &mut world,
                &ship_id,
                1_000,
                TargetRegionDoctrine::ThrusterNozzles,
                8,
                1,
                r,
                &cap_sys,
            );
            let m = &world.assets.ship_maintenance[&ship_id];
            if m.combat_malfunctions_suffered > 0
                && m.active_parts.iter().any(|p| {
                    map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts
                        && p.condition == InstalledPartCondition::Malfunctioning
                })
            {
                saw_malfunction = true;
                break;
            }
        }
        assert!(
            saw_malfunction,
            "7,500 bp teething weapon must suffer in-combat reliability malfunction under sustained combat cycles"
        );
        assert!(
            compute_ship_combat_modifiers(&world, &ship_id).firepower_scale_bp <= 8_200,
            "malfunctioning weapon part must degrade firepower_scale_bp"
        );

        // 2b. Heavy precision fire on `WeaponMounts` until `WeaponMounts <= 1,800 bp` -> `InstalledPartCondition::Destroyed`!
        let max_hp = world.assets.ships[&ship_id].specs.max_hp_milli;
        let heavy_salvo_submilli = (max_hp as i128) * 180; // ~18% max_hp per round
        for r in 1..=12u32 {
            let out = apply_round_regional_combat_damage(
                &mut world,
                &ship_id,
                heavy_salvo_submilli,
                TargetRegionDoctrine::WeaponMounts,
                8,
                1,
                r,
                &cap_sys,
            );
            assert!(!out.hull_destroyed, "Capital keel must hold during subsystem bombardment");
            let wpn_reg_bp = world.assets.ship_damage_profiles[&ship_id]
                .region_bp(DamageRegion::WeaponMounts);
            if wpn_reg_bp <= 1_800 {
                break;
            }
        }
        world.assets.ships.get_mut(&ship_id).unwrap().fuel_ratio_bp = 10_000;

        let wpn_reg_bp =
            world.assets.ship_damage_profiles[&ship_id].region_bp(DamageRegion::WeaponMounts);
        assert!(
            wpn_reg_bp <= 1_800,
            "focused WeaponMounts fire must drive region integrity <= 1,800 bp, got {wpn_reg_bp}"
        );
        for p in &world.assets.ship_maintenance[&ship_id].active_parts {
            if map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts {
                assert_eq!(
                    p.condition,
                    InstalledPartCondition::Destroyed,
                    "weapon part in gutted WeaponMounts region must transition to Destroyed"
                );
            }
        }
        assert!(
            compute_ship_combat_modifiers(&world, &ship_id).firepower_scale_bp <= 1_200,
            "0 remaining operational weapon parts must cap firepower_scale_bp <= 1,200"
        );
        let combat_cycles_after = world.corps[&corp_id]
            .science
            .reliability_telemetry
            .get(&weapon_comp_id)
            .map(|t| t.combat_stress_cycles)
            .unwrap_or(0);
        assert!(
            combat_cycles_after > combat_cycles_before,
            "combat stress telemetry must increment combat_stress_cycles on builder Corp ({combat_cycles_before} -> {combat_cycles_after})"
        );

        // 3. Monthly settlement with `Destroyed` vendor weapon part -> bills `0 mCr` to `vendor:leiting_ordnance`!
        let vendor_before_destroyed = world.ledger.balance(&vendor_acc);
        crate::v2::corp_logistics::settle_corp_logistics_and_finance_month(&mut world).unwrap();
        let vendor_after_destroyed = world.ledger.balance(&vendor_acc);
        assert_eq!(
            vendor_after_destroyed - vendor_before_destroyed,
            Milli::ZERO,
            "Destroyed vendor weapon part must bill 0 mCr to vendor:leiting_ordnance!"
        );

        // 4. Drydock `service_naval_overhaul` -> scraps Destroyed part, installs Active replacement Weapon, restores 10,000 bp firepower!
        crate::v2::corp_logistics::service_naval_overhaul(&mut world, &corp_id, &ship_id).unwrap();

        let maint_after = &world.assets.ship_maintenance[&ship_id];
        let has_scrapped_wpn = maint_after.active_parts.iter().any(|p| {
            map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts
                && p.condition == InstalledPartCondition::Scrapped
        });
        let has_active_wpn = maint_after.active_parts.iter().any(|p| {
            map_part_to_damage_region(p.category, &p.subtype) == DamageRegion::WeaponMounts
                && p.condition == InstalledPartCondition::Active
        });
        assert!(
            has_scrapped_wpn,
            "overhaul must mark previously Destroyed weapon part as Scrapped: {:?}",
            maint_after.active_parts
        );
        assert!(
            has_active_wpn,
            "overhaul must install a new Active replacement weapon part: {:?}",
            maint_after.active_parts
        );
        let mods_restored = compute_ship_combat_modifiers(&world, &ship_id);
        assert_eq!(
            mods_restored.firepower_scale_bp, 10_000,
            "drydock overhaul & part replacement must restore 10,000 bp firepower"
        );

        assert_eq!(
            world.ledger.cumulative_external_flow, initial_ext,
            "post-genesis External flow drift must be strictly 0!"
        );
        verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn combat_evasion_and_malfunction_luts_reflect_json_override_without_rust_recompile() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
        use std::sync::Arc;

        let mut world = boot_two_empire_world("evasion_malfunction_json_lut_override");
        let cap_sys = world.polities[&world.player_polity_id]
            .capital_system_id
            .clone();

        // Register a non-civilized Void Swarm bio-ship with wrecked WeaponMounts (0 bp) so the
        // non-civilized firepower floor (`non_civ_min_firepower_scale_bp`) governs `firepower_scale_bp`.
        let swarm_ship_id = "shp_swarm_override_probe".to_string();
        let specs = crate::v2::military::compute_frozen_blueprint_specs(
            HullClass::Cruiser,
            2,
            2,
            2,
            0,
            "proc_standard",
        );
        world
            .assets
            .register_ship(ShipInstance {
                id: swarm_ship_id.clone(),
                name: "噬星活体探针母虫".to_string(),
                owner: OwnerId::Polity(VOID_SWARM_POLITY_ID.to_string()),
                blueprint_id: "bp_swarm_probe".to_string(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();
        let mut dmg_state = ShipRegionalDamageState::new();
        dmg_state.set_region_bp(DamageRegion::WeaponMounts, 0);
        world
            .assets
            .ship_damage_profiles
            .insert(swarm_ship_id.clone(), dmg_state);

        // Baseline official bundle assertions:
        assert_eq!(
            world
                .try_luts()
                .and_then(|l| l.eval_1d("combat_evasion_hit_1d", 9_000)),
            Some(1_500)
        );
        assert_eq!(
            crate::v2::military::eval_world_combat_evasion_hit_bp(&world, 9_000),
            1_500
        );
        assert_eq!(eval_combat_malfunction_prob_bp(&world, 9_700), 0);
        assert_eq!(eval_combat_malfunction_prob_bp(&world, 5_000), 1_650);
        assert_eq!(
            compute_ship_combat_modifiers(&world, &swarm_ship_id).firepower_scale_bp,
            4_500
        );

        // Override `evasion_min_hit_bp` (1500 -> 3200), `non_civ_min_firepower_scale_bp` (4500 -> 6100),
        // and `malfunction_max_prob_bp` (1650 -> 2100) in CompiledV2Data, re-bake via V2LuaPolicyHost, and rebind!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-evasion-malf-override", custom.bundle_hash);
        custom
            .combat_formulas
            .regional_damage_and_malfunction
            .evasion_min_hit_bp = 3_200;
        custom
            .combat_formulas
            .regional_damage_and_malfunction
            .non_civ_min_firepower_scale_bp = 6_100;
        custom
            .combat_formulas
            .regional_damage_and_malfunction
            .malfunction_max_prob_bp = 2_100;
        *custom
            .merged_json_root
            .pointer_mut("/combat/combat_formulas/regional_damage_and_malfunction/evasion_min_hit_bp")
            .expect("evasion_min_hit_bp JSON pointer must exist") = serde_json::json!(3_200);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/combat_formulas/regional_damage_and_malfunction/non_civ_min_firepower_scale_bp",
            )
            .expect("non_civ_min_firepower_scale_bp JSON pointer must exist") =
            serde_json::json!(6_100);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/combat_formulas/regional_damage_and_malfunction/malfunction_max_prob_bp",
            )
            .expect("malfunction_max_prob_bp JSON pointer must exist") = serde_json::json!(2_100);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, host.luts());

        // Both the Lua-baked LUTs and `compute_ship_combat_modifiers` reflect the JSON override immediately!
        assert_eq!(
            world
                .try_luts()
                .and_then(|l| l.eval_1d("combat_evasion_hit_1d", 9_000)),
            Some(3_200),
            "Baked combat_evasion_hit_1d LUT must reflect overridden evasion_min_hit_bp=3200"
        );
        assert_eq!(
            crate::v2::military::eval_world_combat_evasion_hit_bp(&world, 9_000),
            3_200
        );
        assert_eq!(
            eval_combat_malfunction_prob_bp(&world, 5_000),
            1_767,
            "Raising malfunction_max_prob_bp to 2100 must uncap 5000bp reliability hazard to round(4650*38/100)=1767"
        );
        assert_eq!(
            compute_ship_combat_modifiers(&world, &swarm_ship_id).firepower_scale_bp,
            6_100,
            "compute_ship_combat_modifiers must reflect overridden non_civ_min_firepower_scale_bp=6100"
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn naval_and_regional_json_hot_reload_updates_baked_shell_breach_matrix_and_subsys_luts() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut world = boot_two_empire_world("reg_baked_matrix_seed");
        assert_eq!(
            shell_breach_threshold_bp(
                &world,
                HullShellKind::OpenMegaBay,
                KeelMaterialTier::StandardSteel
            ),
            1_550
        );

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-reg-matrix-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut(
                "/combat/naval_and_regional/regional_combat/shell_breach_base_bp/open_mega_bay",
            )
            .unwrap() = serde_json::json!(2_900);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, host.luts());

        assert_eq!(
            shell_breach_threshold_bp(
                &world,
                HullShellKind::OpenMegaBay,
                KeelMaterialTier::StandardSteel
            ),
            2_900
        );
    }
}
