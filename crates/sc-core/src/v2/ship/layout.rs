//! Core data structures for StarCompany Multi-Deck 3D Ship Architecture (`schema_version = 2`).
//!
//! Strict invariants (`06_final_design.md`):
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `u16` bp / `Milli`), ZERO floats.
//! - Deterministic ordered `BTreeMap` / `BTreeSet` only, ZERO `HashMap` / `HashSet`.
//! - All struct-keyed maps serialize via `map_as_vec` (duplicate-key rejecting) for `serde_json` safety.
//! - `CellId = u8` preserves direct compatibility with legacy `BTreeMap<u8, FitOutKind>`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind, KeelMaterialTier};
use crate::v2::ship_cohorts::ShipOriginCohort;
use crate::v2::types::{ComponentCategory, MaterialFamily, PolityId};

/// Atomic cell identifier (`0..60` across 1/2/3/4 decks; preserves `z=0` legacy IDs and Titan `#15`).
pub type CellId = u8;

/// Logical block identifier owning an internal fixed compartment or multi-cell `SpaceBay` span.
pub type BlockId = u8;

/// Six orthogonal directions in 3D ship coordinates:
/// `x`: Fore (0) -> Aft (rows-1)
/// `y`: Port (0) / Spine (1) / Starboard (2)
/// `z`: Deck height (positive = dorsal/top, negative = ventral/bottom)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir6 {
    Fore,
    Aft,
    Port,
    Starboard,
    Dorsal,
    Ventral,
}

impl Dir6 {
    pub const ALL: [Self; 6] = [
        Self::Fore,
        Self::Aft,
        Self::Port,
        Self::Starboard,
        Self::Dorsal,
        Self::Ventral,
    ];

    pub fn delta(self) -> (i8, i8, i8) {
        match self {
            Self::Fore => (-1, 0, 0),
            Self::Aft => (1, 0, 0),
            Self::Port => (0, -1, 0),
            Self::Starboard => (0, 1, 0),
            Self::Dorsal => (0, 0, 1),
            Self::Ventral => (0, 0, -1),
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Fore => Self::Aft,
            Self::Aft => Self::Fore,
            Self::Port => Self::Starboard,
            Self::Starboard => Self::Port,
            Self::Dorsal => Self::Ventral,
            Self::Ventral => Self::Dorsal,
        }
    }

    pub fn mirror_port_starboard(self) -> Self {
        match self {
            Self::Port => Self::Starboard,
            Self::Starboard => Self::Port,
            other => other,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Fore => "舰首",
            Self::Aft => "舰尾",
            Self::Port => "左舷",
            Self::Starboard => "右舷",
            Self::Dorsal => "背甲顶盖",
            Self::Ventral => "腹甲底板",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fore => "fore",
            Self::Aft => "aft",
            Self::Port => "port",
            Self::Starboard => "starboard",
            Self::Dorsal => "dorsal",
            Self::Ventral => "ventral",
        }
    }
}

/// Unique vacuum-exposed face anchored to an atomic cell `(CellId, Dir6)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FaceId {
    pub cell: CellId,
    pub dir: Dir6,
}

/// Domain 1: Hull Surface / Skin Layer (`SurfaceMountKind`), strictly on vacuum-exposed `FaceId`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceMountKind {
    #[default]
    BareReinforcedHull,
    CompositeKineticArmor,
    AblativeThermalArmor,
    DeflectorShieldEmitter,
    StealthEcmSkin,
    ReactiveSpallLiner,
}

impl SurfaceMountKind {
    pub const ALL: [Self; 6] = [
        Self::BareReinforcedHull,
        Self::CompositeKineticArmor,
        Self::AblativeThermalArmor,
        Self::DeflectorShieldEmitter,
        Self::StealthEcmSkin,
        Self::ReactiveSpallLiner,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BareReinforcedHull => "bare_reinforced_hull",
            Self::CompositeKineticArmor => "composite_kinetic_armor",
            Self::AblativeThermalArmor => "ablative_thermal_armor",
            Self::DeflectorShieldEmitter => "deflector_shield_emitter",
            Self::StealthEcmSkin => "stealth_ecm_skin",
            Self::ReactiveSpallLiner => "reactive_spall_liner",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BareReinforcedHull => "基础加强船壳",
            Self::CompositeKineticArmor => "复合动能装甲板",
            Self::AblativeThermalArmor => "烧蚀热能抗虫甲",
            Self::DeflectorShieldEmitter => "偏导护盾发生器",
            Self::StealthEcmSkin => "隐身吸波蒙皮",
            Self::ReactiveSpallLiner => "反应式防弹防壁",
        }
    }

    pub fn short_zh(self) -> &'static str {
        match self {
            Self::BareReinforcedHull => "裸壳",
            Self::CompositeKineticArmor => "动能甲",
            Self::AblativeThermalArmor => "热能甲",
            Self::DeflectorShieldEmitter => "护盾阵",
            Self::StealthEcmSkin => "隐身皮",
            Self::ReactiveSpallLiner => "防壁甲",
        }
    }

    pub fn summary_zh(self) -> &'static str {
        match self {
            Self::BareReinforcedHull => "轻量化承压蒙皮，成本最低，无附加装甲或护盾",
            Self::CompositeKineticArmor => "高硬度复合动能装甲板，大幅提高动能抗性与重甲跳弹门槛",
            Self::AblativeThermalArmor => "陶瓷相变烧蚀甲，克制高能激光与虫群强酸腐蚀",
            Self::DeflectorShieldEmitter => "耗电生成可再生表层护盾池，优先拦截首轮来袭火力",
            Self::StealthEcmSkin => "雷达吸波与红外遮蔽蒙皮，降低敌舰命中率与锁定效率",
            Self::ReactiveSpallLiner => "外置爆反防壁，大幅削弱导弹饱和与内部破片溅射",
        }
    }

    pub fn color_hex(self) -> &'static str {
        match self {
            Self::BareReinforcedHull => "#475569",
            Self::CompositeKineticArmor => "#94a3b8",
            Self::AblativeThermalArmor => "#f59e0b",
            Self::DeflectorShieldEmitter => "#38bdf8",
            Self::StealthEcmSkin => "#a855f7",
            Self::ReactiveSpallLiner => "#34d399",
        }
    }

    /// Base armor thickness rating (in `Milli`-equivalent armor points before scale & material).
    pub fn base_armor_points(self) -> i128 {
        match self {
            Self::BareReinforcedHull => 12,
            Self::CompositeKineticArmor => 48,
            Self::AblativeThermalArmor => 40,
            Self::DeflectorShieldEmitter => 16,
            Self::StealthEcmSkin => 18,
            Self::ReactiveSpallLiner => 36,
        }
    }

    /// Shield pool contribution per face (before chassis scale).
    pub fn base_shield_points(self) -> i128 {
        match self {
            Self::DeflectorShieldEmitter => 52,
            _ => 0,
        }
    }

    /// Continuous power draw per face (before chassis scale, `Milli` units).
    pub fn base_power_draw_milli(self) -> i64 {
        match self {
            Self::DeflectorShieldEmitter => 5_500,
            Self::StealthEcmSkin => 3_000,
            _ => 0,
        }
    }

    /// Dry mass per full face (before chassis scale & `(1 - aperture_ratio)` adjustment).
    pub fn base_mass_units(self) -> i128 {
        match self {
            Self::BareReinforcedHull => 3,
            Self::CompositeKineticArmor => 14,
            Self::AblativeThermalArmor => 11,
            Self::DeflectorShieldEmitter => 9,
            Self::StealthEcmSkin => 6,
            Self::ReactiveSpallLiner => 12,
        }
    }

    /// Relative cost weight per face (in `milli-Cr` base units before chassis multiplier).
    pub fn base_cost_units(self) -> i128 {
        match self {
            Self::BareReinforcedHull => 2,
            Self::CompositeKineticArmor => 12,
            Self::AblativeThermalArmor => 14,
            Self::DeflectorShieldEmitter => 22,
            Self::StealthEcmSkin => 18,
            Self::ReactiveSpallLiner => 15,
        }
    }

    /// Kinetic / thermal / missile resist bonus weight (`bp` contribution numerator).
    pub fn resist_profile_bp(self) -> (i128, i128, i128) {
        match self {
            Self::BareReinforcedHull => (1000, 500, 500),
            Self::CompositeKineticArmor => (4600, 1400, 1800),
            Self::AblativeThermalArmor => (2000, 4800, 1600),
            Self::DeflectorShieldEmitter => (1600, 2600, 2200),
            Self::StealthEcmSkin => (1200, 2200, 2000),
            Self::ReactiveSpallLiner => (2800, 1800, 4500),
        }
    }

    pub fn workshop_category(self) -> ComponentCategory {
        match self {
            Self::DeflectorShieldEmitter | Self::StealthEcmSkin => ComponentCategory::Control,
            _ => ComponentCategory::HullShell,
        }
    }
}

/// Domain 2: External Hardpoint Mount (`ExternalMountKind`), 1 clear socket per exposed `FaceId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalMountKind {
    HeavyRailTurret,
    SpinalEmitter,
    ThermalLanceBattery,
    MissileSalvoPod,
    PointDefenseCluster,
    ExternalCraftDockRack,
    DeployableRadiatorFin,
    LightReconPdPod,
}

impl ExternalMountKind {
    pub const ALL: [Self; 8] = [
        Self::HeavyRailTurret,
        Self::SpinalEmitter,
        Self::ThermalLanceBattery,
        Self::MissileSalvoPod,
        Self::PointDefenseCluster,
        Self::ExternalCraftDockRack,
        Self::DeployableRadiatorFin,
        Self::LightReconPdPod,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::HeavyRailTurret => "heavy_rail_turret",
            Self::SpinalEmitter => "spinal_emitter",
            Self::ThermalLanceBattery => "thermal_lance_battery",
            Self::MissileSalvoPod => "missile_salvo_pod",
            Self::PointDefenseCluster => "point_defense_cluster",
            Self::ExternalCraftDockRack => "external_craft_dock_rack",
            Self::DeployableRadiatorFin => "deployable_radiator_fin",
            Self::LightReconPdPod => "light_recon_pd_pod",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::HeavyRailTurret => "双联重电磁炮塔",
            Self::SpinalEmitter => "舰首脊柱超炮口",
            Self::ThermalLanceBattery => "高能热能烧灼炮阵",
            Self::MissileSalvoPod => "外挂垂发导弹荚舱",
            Self::PointDefenseCluster => "双联密集近防炮阵",
            Self::ExternalCraftDockRack => "外挂小飞船/登陆艇坞",
            Self::DeployableRadiatorFin => "外置展开液滴散热鳍",
            Self::LightReconPdPod => "侦察传感器+近防复合荚",
        }
    }

    pub fn short_zh(self) -> &'static str {
        match self {
            Self::HeavyRailTurret => "重磁炮",
            Self::SpinalEmitter => "脊柱炮",
            Self::ThermalLanceBattery => "热能炮",
            Self::MissileSalvoPod => "导弹荚",
            Self::PointDefenseCluster => "近防阵",
            Self::ExternalCraftDockRack => "小艇坞",
            Self::DeployableRadiatorFin => "散热鳍",
            Self::LightReconPdPod => "侦察荚",
        }
    }

    pub fn icon_asset(self) -> &'static str {
        match self {
            Self::HeavyRailTurret => "/assets/ship_designer/ext_heavy_rail_turret.webp",
            Self::SpinalEmitter => "/assets/ship_designer/ext_spinal_emitter.webp",
            Self::ThermalLanceBattery => "/assets/ship_designer/ext_thermal_lance.webp",
            Self::MissileSalvoPod => "/assets/ship_designer/ext_missile_pod.webp",
            Self::PointDefenseCluster => "/assets/ship_designer/ext_point_defense.webp",
            Self::ExternalCraftDockRack => "/assets/ship_designer/ext_craft_dock_rack.webp",
            Self::DeployableRadiatorFin => "/assets/ship_designer/ext_radiator_fin.webp",
            Self::LightReconPdPod => "/assets/ship_designer/ext_recon_pd_pod.webp",
        }
    }

    /// Aperture ratio `q` in basis points (`0..=6500` bp) cut out of the underlying `FaceId` skin.
    /// Per M3 (local hit-zone model): armor mass scales by `(10000 - q)/10000`, hits in aperture hit the mount directly.
    pub fn aperture_bp(self) -> u16 {
        match self {
            Self::HeavyRailTurret => 4_200,
            Self::SpinalEmitter => 6_000,
            Self::ThermalLanceBattery => 4_000,
            Self::MissileSalvoPod => 3_600,
            Self::PointDefenseCluster => 2_200,
            Self::ExternalCraftDockRack => 4_800,
            Self::DeployableRadiatorFin => 2_800,
            Self::LightReconPdPod => 2_000,
        }
    }

    /// Mount dry mass units (before chassis scale).
    pub fn base_mass_units(self) -> i128 {
        match self {
            Self::HeavyRailTurret => 28,
            Self::SpinalEmitter => 46,
            Self::ThermalLanceBattery => 26,
            Self::MissileSalvoPod => 22,
            Self::PointDefenseCluster => 12,
            Self::ExternalCraftDockRack => 24,
            Self::DeployableRadiatorFin => 10,
            Self::LightReconPdPod => 11,
        }
    }

    /// Continuous power draw (`Milli` units before chassis scale).
    pub fn base_power_draw_milli(self) -> i64 {
        match self {
            Self::HeavyRailTurret => 22_000,
            Self::SpinalEmitter => 44_000,
            Self::ThermalLanceBattery => 34_000,
            Self::MissileSalvoPod => 8_000,
            Self::PointDefenseCluster => 9_000,
            Self::ExternalCraftDockRack => 6_000,
            Self::DeployableRadiatorFin => 2_000,
            Self::LightReconPdPod => 11_000,
        }
    }

    /// Waste heat generated (`Milli` units before chassis scale; negative for radiator cooling capacity).
    pub fn base_heat_delta_milli(self) -> i64 {
        match self {
            Self::HeavyRailTurret => 18_000,
            Self::SpinalEmitter => 36_000,
            Self::ThermalLanceBattery => 34_000,
            Self::MissileSalvoPod => 6_000,
            Self::PointDefenseCluster => 7_000,
            Self::ExternalCraftDockRack => 2_000,
            Self::DeployableRadiatorFin => -82_000,
            Self::LightReconPdPod => 4_000,
        }
    }

    /// Firepower breakdown `(kinetic, thermal, missile, pd)` in base points before chassis & SKU scale.
    pub fn firepower_profile(self) -> (i128, i128, i128, i128) {
        match self {
            Self::HeavyRailTurret => (46, 4, 0, 2),
            Self::SpinalEmitter => (88, 12, 0, 0),
            Self::ThermalLanceBattery => (4, 54, 0, 4),
            Self::MissileSalvoPod => (0, 4, 48, 0),
            Self::PointDefenseCluster => (10, 4, 0, 38),
            Self::ExternalCraftDockRack => (6, 4, 14, 10),
            Self::DeployableRadiatorFin => (0, 0, 0, 0),
            Self::LightReconPdPod => (4, 4, 0, 18),
        }
    }

    pub fn consumes_ordnance(self) -> bool {
        matches!(
            self,
            Self::HeavyRailTurret | Self::SpinalEmitter | Self::MissileSalvoPod
        )
    }

    pub fn base_cost_units(self) -> i128 {
        match self {
            Self::HeavyRailTurret => 34,
            Self::SpinalEmitter => 58,
            Self::ThermalLanceBattery => 38,
            Self::MissileSalvoPod => 30,
            Self::PointDefenseCluster => 18,
            Self::ExternalCraftDockRack => 32,
            Self::DeployableRadiatorFin => 16,
            Self::LightReconPdPod => 22,
        }
    }

    pub fn workshop_category(self) -> ComponentCategory {
        match self {
            Self::DeployableRadiatorFin => ComponentCategory::Radiator,
            Self::LightReconPdPod => ComponentCategory::Control,
            Self::ExternalCraftDockRack => ComponentCategory::Cabin,
            _ => ComponentCategory::Weapon,
        }
    }
}

/// Space-bay structural skeleton type (immutable once launched; interior `FitOut` swappable in port).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceBayShell {
    /// Wide unobstructed span for cargo racks, commercial promenade, arms/component workshops, hangar, refinery.
    OpenMegaBay,
    /// Dense structural shear-wall grid for civilian habitat cities, marine barracks, fire-control, bio-labs.
    HoneycombCellDeck,
}

impl SpaceBayShell {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::OpenMegaBay => "通高大舱骨架",
            Self::HoneycombCellDeck => "蜂窝格舱骨架",
        }
    }

    pub fn compatible_with_fitout(self, fo: FitOutKind) -> bool {
        match self {
            Self::OpenMegaBay => matches!(
                fo,
                FitOutKind::BulkCargoRacks
                    | FitOutKind::ShipboardArmsFactory
                    | FitOutKind::ShipboardComponentWorkshop
                    | FitOutKind::StarCommercialPromenade
                    | FitOutKind::AssaultShuttleHangar
                    | FitOutKind::HeavyOreSolarRefinery
            ),
            Self::HoneycombCellDeck => matches!(
                fo,
                FitOutKind::CivilianHabitatCity
                    | FitOutKind::HeavyMarineBarracks
                    | FitOutKind::FireControlSupercomputer
                    | FitOutKind::FieldHospitalBioLab
            ),
        }
    }

    pub fn default_fitout(self) -> FitOutKind {
        match self {
            Self::OpenMegaBay => FitOutKind::BulkCargoRacks,
            Self::HoneycombCellDeck => FitOutKind::CivilianHabitatCity,
        }
    }
}

/// Domain 3: Fixed internal compartment (position locked permanently once laid down at shipyard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FixedCompartment {
    /// Main or auxiliary backup propulsion chamber (must touch Aft vacuum face).
    EngineRoom {
        #[serde(default)]
        is_auxiliary_backup: bool,
    },
    /// Fusion reactor core & superconducting energy storage pool (high density, primary power source).
    EnergyPool,
    /// Liquid-metal heat exchanger & phase-change thermal chamber (pumps heat to exterior radiator fins).
    ThermalChamber,
    /// Armored ordnance & missile magazine vault (holds ammo reserves; cook-off hazard if overheated).
    OrdnanceMagazine,
    /// Armored central command citadel bridge & astrogation pit.
    CitadelBridge,
    /// Cross-deck vertical utility riser trunk (0% inter-deck conduit loss, +40% vertical shear stiffness).
    ServiceTrunk,
    /// Immutable space-bay skeleton whose `fitout` remains rapidly swappable in port.
    SpaceBay {
        shell: SpaceBayShell,
        #[serde(default)]
        fitout: Option<FitOutKind>,
        /// Optional centrifugal gravity ring (valid on `HoneycombCellDeck` to stabilize habitat comfort at coast/low thrust).
        #[serde(default)]
        spin_grav_ring: bool,
    },
    /// Legacy save compatibility placeholder on newly added decks (zero cost, mass, occlusion, or capacity).
    SealedLegacyVoid,
}

impl FixedCompartment {
    pub fn is_fixed_engineering(self) -> bool {
        matches!(
            self,
            Self::EngineRoom { .. }
                | Self::EnergyPool
                | Self::ThermalChamber
                | Self::OrdnanceMagazine
                | Self::CitadelBridge
                | Self::ServiceTrunk
        )
    }

    pub fn is_space_bay(self) -> bool {
        matches!(self, Self::SpaceBay { .. })
    }

    pub fn is_sealed_legacy(self) -> bool {
        matches!(self, Self::SealedLegacyVoid)
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::EngineRoom {
                is_auxiliary_backup: true,
            } => "应急备用动力室",
            Self::EngineRoom { .. } => "主动力推进室",
            Self::EnergyPool => "聚变能量池",
            Self::ThermalChamber => "主散热交换室",
            Self::OrdnanceMagazine => "装甲弹药供弹库",
            Self::CitadelBridge => "中央装甲舰桥",
            Self::ServiceTrunk => "跨层主干竖井",
            Self::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: Some(fo),
                ..
            } => fo.label_zh(),
            Self::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: None,
                ..
            } => "空置通高大舱",
            Self::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: Some(fo),
                ..
            } => fo.label_zh(),
            Self::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: None,
                ..
            } => "空置蜂窝格舱",
            Self::SealedLegacyVoid => "旧制封存空腔",
        }
    }

    pub fn short_zh(self) -> &'static str {
        match self {
            Self::EngineRoom {
                is_auxiliary_backup: true,
            } => "备动力",
            Self::EngineRoom { .. } => "动力室",
            Self::EnergyPool => "能量池",
            Self::ThermalChamber => "散热室",
            Self::OrdnanceMagazine => "弹药库",
            Self::CitadelBridge => "主舰桥",
            Self::ServiceTrunk => "主竖井",
            Self::SpaceBay { fitout: Some(fo), .. } => match fo {
                FitOutKind::BulkCargoRacks => "大货舱",
                FitOutKind::ShipboardArmsFactory => "兵工厂",
                FitOutKind::ShipboardComponentWorkshop => "精工坊",
                FitOutKind::StarCommercialPromenade => "商业街",
                FitOutKind::AssaultShuttleHangar => "登陆坞",
                FitOutKind::HeavyOreSolarRefinery => "精炼厂",
                FitOutKind::CivilianHabitatCity => "居住城",
                FitOutKind::HeavyMarineBarracks => "陆战营",
                FitOutKind::FireControlSupercomputer => "超算室",
                FitOutKind::FieldHospitalBioLab => "战地医",
                _ => "功能舱",
            },
            Self::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: None,
                ..
            } => "大舱",
            Self::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: None,
                ..
            } => "蜂窝舱",
            Self::SealedLegacyVoid => "封存腔",
        }
    }

    pub fn icon_asset(self) -> &'static str {
        match self {
            Self::EngineRoom { .. } => "/assets/ship_designer/mod_engine_room.webp",
            Self::EnergyPool => "/assets/ship_designer/mod_energy_pool.webp",
            Self::ThermalChamber => "/assets/ship_designer/mod_thermal_chamber.webp",
            Self::OrdnanceMagazine => "/assets/ship_designer/mod_ordnance_magazine.webp",
            Self::CitadelBridge => "/assets/ship_designer/mod_citadel_bridge.webp",
            Self::ServiceTrunk => "/assets/ship_designer/mod_service_trunk.webp",
            Self::SpaceBay { fitout: Some(fo), .. } => match fo {
                FitOutKind::BulkCargoRacks => "/assets/ship_designer/mod_cargo_racks.webp",
                FitOutKind::ShipboardArmsFactory => "/assets/ship_designer/mod_arms_factory.webp",
                FitOutKind::ShipboardComponentWorkshop => "/assets/ship_designer/mod_comp_workshop.webp",
                FitOutKind::StarCommercialPromenade => "/assets/ship_designer/mod_commercial_promenade.webp",
                FitOutKind::AssaultShuttleHangar => "/assets/ship_designer/mod_shuttle_hangar.webp",
                FitOutKind::HeavyOreSolarRefinery => "/assets/ship_designer/mod_ore_refinery.webp",
                FitOutKind::CivilianHabitatCity => "/assets/ship_designer/mod_habitat_city.webp",
                FitOutKind::HeavyMarineBarracks => "/assets/ship_designer/mod_marine_barracks.webp",
                FitOutKind::FireControlSupercomputer => "/assets/ship_designer/mod_fire_control.webp",
                FitOutKind::FieldHospitalBioLab => "/assets/ship_designer/mod_bio_lab.webp",
                _ => "/assets/ship_designer/mod_cargo_racks.webp",
            },
            Self::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: None,
                ..
            } => "/assets/ship_designer/mod_cargo_racks.webp",
            Self::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: None,
                ..
            } => "/assets/ship_designer/mod_habitat_city.webp",
            Self::SealedLegacyVoid => "",
        }
    }

    pub fn shear_stiffness_units(self) -> i128 {
        match self {
            Self::EngineRoom { .. } => 145,
            Self::EnergyPool => 185,
            Self::ThermalChamber => 125,
            Self::OrdnanceMagazine => 165,
            Self::CitadelBridge => 195,
            Self::ServiceTrunk => 240,
            Self::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                ..
            } => 210,
            Self::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                ..
            } => 48,
            Self::SealedLegacyVoid => 0,
        }
    }

    /// `(dry_mass_units, full_payload_mass_units)` per atomic cell before normalized chassis mass factor.
    pub fn mass_units(self) -> (i128, i128) {
        match self {
            Self::EngineRoom {
                is_auxiliary_backup: true,
            } => (48, 26),
            Self::EngineRoom { .. } => (84, 58),
            Self::EnergyPool => (128, 42),
            Self::ThermalChamber => (56, 22),
            Self::OrdnanceMagazine => (64, 72),
            Self::CitadelBridge => (74, 8),
            Self::ServiceTrunk => (42, 4),
            Self::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            } => {
                let frame = match shell {
                    SpaceBayShell::OpenMegaBay => 24,
                    SpaceBayShell::HoneycombCellDeck => 44,
                };
                let (eq, pay) = fitout
                    .map(|f| f.equip_and_payload_mass_units())
                    .unwrap_or((0, 0));
                let spin_extra = if spin_grav_ring { 14 } else { 0 };
                (frame + eq + spin_extra, pay)
            }
            Self::SealedLegacyVoid => (0, 0),
        }
    }

    pub fn workshop_category(self) -> ComponentCategory {
        match self {
            Self::EngineRoom { .. } => ComponentCategory::Thruster,
            Self::EnergyPool => ComponentCategory::Reactor,
            Self::ThermalChamber => ComponentCategory::Radiator,
            Self::OrdnanceMagazine => ComponentCategory::Weapon,
            Self::CitadelBridge => ComponentCategory::Control,
            Self::ServiceTrunk => ComponentCategory::HullShell,
            Self::SpaceBay { fitout: Some(FitOutKind::FireControlSupercomputer), .. } => {
                ComponentCategory::Control
            }
            Self::SpaceBay { .. } => ComponentCategory::Cabin,
            Self::SealedLegacyVoid => ComponentCategory::HullShell,
        }
    }
}

/// One placed internal compartment block (supports `1×1`, `1×2`, `2×1`, `2×2` spans within one deck).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckBlockPlacement {
    pub block_id: BlockId,
    pub anchor_cell: CellId,
    #[serde(default = "default_span_one")]
    pub span_rows: u8,
    #[serde(default = "default_span_one")]
    pub span_cols: u8,
    pub compartment: FixedCompartment,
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

fn default_schema_v2() -> u8 {
    2
}

fn default_alien_gen_rev() -> u16 {
    1
}

/// Top-level hull architectural family distinguishing human modular warships from
/// the 4 asymmetric Wild Factions and living Void Bio-Swarm Leviathans (`06_final_design.md §2.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HullArchitectureStyle {
    #[default]
    ImperialModular,
    IronfangScrap,
    StarweaveCrystal,
    SilicantForge,
    InversewakeRift,
    VoidOrganism,
}

impl HullArchitectureStyle {
    pub const ALIEN_STYLES: [Self; 5] = [
        Self::IronfangScrap,
        Self::StarweaveCrystal,
        Self::SilicantForge,
        Self::InversewakeRift,
        Self::VoidOrganism,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImperialModular => "imperial_modular",
            Self::IronfangScrap => "ironfang_scrap",
            Self::StarweaveCrystal => "starweave_crystal",
            Self::SilicantForge => "silicant_forge",
            Self::InversewakeRift => "inversewake_rift",
            Self::VoidOrganism => "void_organism",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ImperialModular => "帝国制式模块化舰体",
            Self::IronfangScrap => "铁牙废土拼铁窝棚舰",
            Self::StarweaveCrystal => "织星晶骨共鸣古舟",
            Self::SilicantForge => "硅枢无氧熔炉圣殿",
            Self::InversewakeRift => "裂隙亚空间畸变战舰",
            Self::VoidOrganism => "噬星活体生物巨兽",
        }
    }

    pub fn backdrop_asset(self) -> Option<&'static str> {
        match self {
            Self::ImperialModular => None,
            Self::IronfangScrap => Some("/assets/ship_designer/alien/bg_ironfang_hulk.webp"),
            Self::StarweaveCrystal => Some("/assets/ship_designer/alien/bg_starweave_ark.webp"),
            Self::SilicantForge => Some("/assets/ship_designer/alien/bg_silicant_forge.webp"),
            Self::InversewakeRift => Some("/assets/ship_designer/alien/bg_inversewake_rift.webp"),
            Self::VoidOrganism => Some("/assets/ship_designer/alien/bg_voidswarm_bio.webp"),
        }
    }

    pub fn can_capture_hull(self) -> bool {
        !matches!(self, Self::InversewakeRift | Self::VoidOrganism)
    }

    pub fn allows_class_intel(self) -> bool {
        !matches!(self, Self::IronfangScrap | Self::VoidOrganism)
    }

    pub fn deck_layer_labels_zh(self, chassis: BlockChassisTier) -> Vec<String> {
        match (self, chassis) {
            (Self::VoidOrganism, BlockChassisTier::Medium) => vec![
                "表皮甲壳层 (外皮破口)".to_string(),
                "体腔脏器层 (免疫结/主神经节)".to_string(),
            ],
            (Self::VoidOrganism, BlockChassisTier::Capital) => vec![
                "表皮甲壳层 (外皮破口/背甲)".to_string(),
                "体腔脏器层 (心脏/深核神经节)".to_string(),
                "腹腔脉管层 (消化胃囊/免疫防线)".to_string(),
            ],
            (Self::IronfangScrap, BlockChassisTier::Small) => vec!["拼焊主窝棚层".to_string()],
            (Self::IronfangScrap, BlockChassisTier::Medium) => vec![
                "上层铁皮棚户区".to_string(),
                "底层沸渣锅炉与菌槽".to_string(),
            ],
            (Self::IronfangScrap, BlockChassisTier::Capital) => vec![
                "顶层铆钉废料炮棚".to_string(),
                "中层酋长王座与焊墙迷宫".to_string(),
                "底舱沸渣炉与孢子菌槽".to_string(),
            ],
            (Self::StarweaveCrystal, BlockChassisTier::Small) => vec!["晶骨星帆主廊".to_string()],
            (Self::StarweaveCrystal, BlockChassisTier::Medium) => vec![
                "上层共鸣晶廊".to_string(),
                "下层魂火圣殿与星帆根核".to_string(),
            ],
            (Self::StarweaveCrystal, BlockChassisTier::Capital) => vec![
                "穹顶共鸣尖塔层".to_string(),
                "中核魂火与折光棱柱层".to_string(),
                "底层星帆聚能根脉层".to_string(),
            ],
            (Self::SilicantForge, BlockChassisTier::Small) => vec!["无氧工坊主甲板".to_string()],
            (Self::SilicantForge, BlockChassisTier::Medium) => vec![
                "上层无氧锻造与冷管层".to_string(),
                "下层感应熔炉与圣柜层".to_string(),
            ],
            (Self::SilicantForge, BlockChassisTier::Capital) => vec![
                "上层真空导轨哨戒层".to_string(),
                "中核圣铸逻辑与圣柜层".to_string(),
                "底层感应熔炉反应轴".to_string(),
            ],
            (Self::InversewakeRift, BlockChassisTier::Small) => vec!["裂隙畸变回廊".to_string()],
            (Self::InversewakeRift, BlockChassisTier::Medium) => vec![
                "上层折叠相位门层".to_string(),
                "下层低语骨骸与裂隙井".to_string(),
            ],
            (Self::InversewakeRift, BlockChassisTier::Capital) => vec![
                "上层裂隙熵蚀回廊".to_string(),
                "中核三相位折叠与骨坛".to_string(),
                "底层低语骨骸舰桥层".to_string(),
            ],
            _ => Vec::new(),
        }
    }

    pub fn from_polity_id(polity_id: &str) -> Self {
        match polity_id {
            "ironfang_holds" => Self::IronfangScrap,
            "starweave_court" => Self::StarweaveCrystal,
            "silicant_concord" => Self::SilicantForge,
            "inversewake_covenant" => Self::InversewakeRift,
            "void_swarm" => Self::VoidOrganism,
            _ => Self::ImperialModular,
        }
    }
}

/// 27 distinct non-human compartment & living-organ cell semantics (`06_final_design.md §2.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlienCellKind {
    // IronfangScrap (5)
    IronfangShantyWarren,
    IronfangJunkBarricade,
    IronfangSlagBoiler,
    IronfangFungalBilge,
    IronfangWarbossThrone,
    // StarweaveCrystal (5)
    StarweaveCrystalGallery,
    StarweaveResonancePrism,
    StarweaveSoulSanctum,
    StarweaveSailHeart,
    StarweaveSpireBridge,
    // SilicantForge (5)
    SilicantVacuumFoundry,
    SilicantInductionFurnace,
    SilicantCoolantConduit,
    SilicantRelicVault,
    SilicantCogNexus,
    // InversewakeRift (5)
    InversewakeEntropyHall,
    InversewakePhaseGate,
    InversewakeBoneAltar,
    InversewakeRiftWell,
    InversewakeWhisperHelm,
    // VoidOrganism (7)
    SwarmChitinWall,
    SwarmVascularArtery,
    SwarmDigestiveCavity,
    SwarmAcidSac,
    SwarmImmuneNode,
    SwarmBioPlasmaHeart,
    SwarmSynapticNucleus,
}

impl AlienCellKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IronfangShantyWarren => "ironfang_shanty_warren",
            Self::IronfangJunkBarricade => "ironfang_junk_barricade",
            Self::IronfangSlagBoiler => "ironfang_slag_boiler",
            Self::IronfangFungalBilge => "ironfang_fungal_bilge",
            Self::IronfangWarbossThrone => "ironfang_warboss_throne",
            Self::StarweaveCrystalGallery => "starweave_crystal_gallery",
            Self::StarweaveResonancePrism => "starweave_resonance_prism",
            Self::StarweaveSoulSanctum => "starweave_soul_sanctum",
            Self::StarweaveSailHeart => "starweave_sail_heart",
            Self::StarweaveSpireBridge => "starweave_spire_bridge",
            Self::SilicantVacuumFoundry => "silicant_vacuum_foundry",
            Self::SilicantInductionFurnace => "silicant_induction_furnace",
            Self::SilicantCoolantConduit => "silicant_coolant_conduit",
            Self::SilicantRelicVault => "silicant_relic_vault",
            Self::SilicantCogNexus => "silicant_cog_nexus",
            Self::InversewakeEntropyHall => "inversewake_entropy_hall",
            Self::InversewakePhaseGate => "inversewake_phase_gate",
            Self::InversewakeBoneAltar => "inversewake_bone_altar",
            Self::InversewakeRiftWell => "inversewake_rift_well",
            Self::InversewakeWhisperHelm => "inversewake_whisper_helm",
            Self::SwarmChitinWall => "swarm_chitin_wall",
            Self::SwarmVascularArtery => "swarm_vascular_artery",
            Self::SwarmDigestiveCavity => "swarm_digestive_cavity",
            Self::SwarmAcidSac => "swarm_acid_sac",
            Self::SwarmImmuneNode => "swarm_immune_node",
            Self::SwarmBioPlasmaHeart => "swarm_bio_plasma_heart",
            Self::SwarmSynapticNucleus => "swarm_synaptic_nucleus",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::IronfangShantyWarren => "乱搭铁皮窝棚",
            Self::IronfangJunkBarricade => "焊死废料障巷",
            Self::IronfangSlagBoiler => "土法沸渣锅炉",
            Self::IronfangFungalBilge => "底舱孢子菌槽",
            Self::IronfangWarbossThrone => "酋长废铁王座",
            Self::StarweaveCrystalGallery => "晶骨折光曲廊",
            Self::StarweaveResonancePrism => "共鸣棱柱中枢",
            Self::StarweaveSoulSanctum => "魂火圣殿",
            Self::StarweaveSailHeart => "星帆聚能根核",
            Self::StarweaveSpireBridge => "共鸣尖塔舰桥",
            Self::SilicantVacuumFoundry => "无氧锻造工坊",
            Self::SilicantInductionFurnace => "感应熔炉能源轴",
            Self::SilicantCoolantConduit => "熔融钠冷管廊",
            Self::SilicantRelicVault => "古纪元蓝图圣柜",
            Self::SilicantCogNexus => "圣铸逻辑中枢",
            Self::InversewakeEntropyHall => "裂隙熵蚀回廊",
            Self::InversewakePhaseGate => "三相位折叠门舱",
            Self::InversewakeBoneAltar => "哀嚎骨坛核心",
            Self::InversewakeRiftWell => "畸变裂隙井",
            Self::InversewakeWhisperHelm => "低语骨骸舰桥",
            Self::SwarmChitinWall => "穿孔甲壳体壁",
            Self::SwarmVascularArtery => "搏动大动脉",
            Self::SwarmDigestiveCavity => "强酸消化胃囊",
            Self::SwarmAcidSac => "高压喷酸生物囊",
            Self::SwarmImmuneNode => "活体免疫吞噬结",
            Self::SwarmBioPlasmaHeart => "生物等离子搏动心脏",
            Self::SwarmSynapticNucleus => "深核生物电主神经节",
        }
    }

    pub fn short_zh(self) -> &'static str {
        match self {
            Self::IronfangShantyWarren => "窝棚",
            Self::IronfangJunkBarricade => "废墙",
            Self::IronfangSlagBoiler => "渣炉",
            Self::IronfangFungalBilge => "菌槽",
            Self::IronfangWarbossThrone => "王座",
            Self::StarweaveCrystalGallery => "晶廊",
            Self::StarweaveResonancePrism => "棱柱",
            Self::StarweaveSoulSanctum => "魂殿",
            Self::StarweaveSailHeart => "帆核",
            Self::StarweaveSpireBridge => "尖塔",
            Self::SilicantVacuumFoundry => "工坊",
            Self::SilicantInductionFurnace => "熔炉",
            Self::SilicantCoolantConduit => "冷管",
            Self::SilicantRelicVault => "圣柜",
            Self::SilicantCogNexus => "中枢",
            Self::InversewakeEntropyHall => "熵廊",
            Self::InversewakePhaseGate => "相门",
            Self::InversewakeBoneAltar => "骨坛",
            Self::InversewakeRiftWell => "裂井",
            Self::InversewakeWhisperHelm => "骨桥",
            Self::SwarmChitinWall => "甲壁",
            Self::SwarmVascularArtery => "动脉",
            Self::SwarmDigestiveCavity => "胃囊",
            Self::SwarmAcidSac => "酸囊",
            Self::SwarmImmuneNode => "免疫",
            Self::SwarmBioPlasmaHeart => "心脏",
            Self::SwarmSynapticNucleus => "神核",
        }
    }

    /// Exact 21-tile offline `.webp` asset mapping (`06_final_design.md §4.1`, distinct Heart vs Nucleus!).
    pub fn art_asset(self) -> &'static str {
        match self {
            Self::IronfangShantyWarren => "/assets/ship_designer/alien/tile_ironfang_shanty.webp",
            Self::IronfangJunkBarricade => "/assets/ship_designer/alien/tile_ironfang_barricade.webp",
            Self::IronfangSlagBoiler => "/assets/ship_designer/alien/tile_ironfang_boiler.webp",
            Self::IronfangFungalBilge | Self::IronfangWarbossThrone => {
                "/assets/ship_designer/alien/tile_ironfang_throne.webp"
            }
            Self::StarweaveCrystalGallery => {
                "/assets/ship_designer/alien/tile_starweave_gallery.webp"
            }
            Self::StarweaveResonancePrism => "/assets/ship_designer/alien/tile_starweave_prism.webp",
            Self::StarweaveSoulSanctum | Self::StarweaveSailHeart => {
                "/assets/ship_designer/alien/tile_starweave_sanctum.webp"
            }
            Self::StarweaveSpireBridge => "/assets/ship_designer/alien/tile_starweave_spire.webp",
            Self::SilicantVacuumFoundry | Self::SilicantCoolantConduit => {
                "/assets/ship_designer/alien/tile_silicant_foundry.webp"
            }
            Self::SilicantInductionFurnace => {
                "/assets/ship_designer/alien/tile_silicant_furnace.webp"
            }
            Self::SilicantRelicVault => "/assets/ship_designer/alien/tile_silicant_vault.webp",
            Self::SilicantCogNexus => "/assets/ship_designer/alien/tile_silicant_nexus.webp",
            Self::InversewakeEntropyHall | Self::InversewakeRiftWell => {
                "/assets/ship_designer/alien/tile_inversewake_hall.webp"
            }
            Self::InversewakePhaseGate => "/assets/ship_designer/alien/tile_inversewake_gate.webp",
            Self::InversewakeBoneAltar => "/assets/ship_designer/alien/tile_inversewake_altar.webp",
            Self::InversewakeWhisperHelm => "/assets/ship_designer/alien/tile_inversewake_helm.webp",
            Self::SwarmChitinWall | Self::SwarmVascularArtery => {
                "/assets/ship_designer/alien/tile_swarm_chitin.webp"
            }
            Self::SwarmDigestiveCavity | Self::SwarmAcidSac => {
                "/assets/ship_designer/alien/tile_swarm_stomach.webp"
            }
            Self::SwarmImmuneNode => "/assets/ship_designer/alien/tile_swarm_immune_node.webp",
            Self::SwarmBioPlasmaHeart => "/assets/ship_designer/alien/tile_swarm_bio_heart.webp",
            Self::SwarmSynapticNucleus => {
                "/assets/ship_designer/alien/tile_swarm_synaptic_nucleus.webp"
            }
        }
    }

    /// Engineering compatibility role for existing human-hull machinery without match-arm churn.
    pub fn compat_fixed_compartment(self) -> FixedCompartment {
        match self {
            Self::IronfangWarbossThrone
            | Self::StarweaveSpireBridge
            | Self::SilicantCogNexus
            | Self::InversewakeWhisperHelm
            | Self::SwarmSynapticNucleus => FixedCompartment::CitadelBridge,
            Self::IronfangSlagBoiler
            | Self::StarweaveSailHeart
            | Self::SilicantInductionFurnace
            | Self::InversewakeRiftWell
            | Self::SwarmBioPlasmaHeart => FixedCompartment::EnergyPool,
            Self::SilicantCoolantConduit
            | Self::InversewakePhaseGate
            | Self::SwarmVascularArtery => FixedCompartment::ServiceTrunk,
            Self::IronfangFungalBilge
            | Self::StarweaveSoulSanctum
            | Self::SilicantRelicVault
            | Self::InversewakeBoneAltar
            | Self::SwarmImmuneNode => FixedCompartment::EngineRoom {
                is_auxiliary_backup: false,
            },
            Self::SwarmDigestiveCavity | Self::SwarmAcidSac => FixedCompartment::ThermalChamber,
            _ => FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: Some(FitOutKind::HeavyMarineBarracks),
                spin_grav_ring: false,
            },
        }
    }
}

/// Additive 3-phase Rift shortcut edge layered strictly on top of the permanent spanning tree `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PhaseEdge {
    pub a: CellId,
    pub b: CellId,
    /// Active when `((day + phase_offset as u64) / 3) % 3 == open_phase as u64`.
    pub open_phase: u8,
}

/// Persistent semantic & topological overlay for non-human Wild Faction & Void Bio-Swarm hulls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienLayout {
    pub style: HullArchitectureStyle,
    #[serde(default = "default_alien_gen_rev")]
    pub generator_rev: u16,
    /// Exact length = `chassis.cell_count()` (`6 / 18 / 36 / 60`), indexed by `CellId as usize`.
    pub cells: Vec<AlienCellKind>,
    /// Canonical undirected `(min(a,b), max(a,b))` base infantry-passable corridors (spanning tree `T` + style edges).
    #[serde(default)]
    pub base_edges: Vec<(CellId, CellId)>,
    /// Canonical undirected `(min(a,b), max(a,b))` destructible scrap barricades (strictly disjoint from `T`).
    #[serde(default)]
    pub blocked_edges: Vec<(CellId, CellId)>,
    /// Additive 3-phase Rift fold edges layered strictly on top of `base_edges`.
    #[serde(default)]
    pub phase_edges: Vec<PhaseEdge>,
    /// Deterministic phase offset `0..=2`.
    #[serde(default)]
    pub phase_offset: u8,
    /// Bitmask of valid exterior boarding entry cells (`⊆ exposed_cells_mask`).
    #[serde(default)]
    pub boarding_entry_mask: u64,
}

/// Persistent per-ship alien runtime state (single truth for Starweave souls, Swarm immune reserves & armed charges).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienRuntime {
    /// True once this hull's lifetime `VisceralSample` / `RelicVault` extraction has been claimed (anti-replay!).
    #[serde(default)]
    pub sample_extracted: bool,
    /// Finite remaining living immune organism reserve (`VoidOrganism` ONLY: Medium=3_600, Capital=7_200).
    #[serde(default)]
    pub internal_reserve_heads: i64,
    /// Single authoritative remaining Starweave soul balance (`500/800/1_100/2_200` initial; read by `reconcile_starweave_souls`!).
    #[serde(default)]
    pub starweave_soul_quota: i64,
    /// `IronfangSlagBoiler` cells that have already triggered their one-shot explosion.
    #[serde(default)]
    pub detonated_boilers: Vec<CellId>,
    /// Armed `DestroyShip`/`NeuralKill` absolute detonation day (persists even after squads extract cleanly!).
    #[serde(default)]
    pub pending_demo_detonation_day: Option<u64>,
    #[serde(default)]
    pub pending_demo_owner: Option<PolityId>,
    /// Pre-registered non-minting salvage stock recorded at wild ship spawn.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub registered_salvage_bom: BTreeMap<String, i64>,
}

/// Authoritative multi-deck 3D ship blueprint layout (`schema_version = 2`).
/// All struct-keyed maps use `crate::v2::types::map_as_vec` for lossless `serde_json` persistence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckLayout {
    #[serde(default = "default_schema_v2")]
    pub schema_version: u8,
    pub chassis: BlockChassisTier,
    /// When true, this ship was upgraded from a legacy v1 flat layout: legacy edges/faces/stats stay frozen.
    #[serde(default)]
    pub legacy_topology_v1: bool,
    pub blocks: Vec<DeckBlockPlacement>,
    /// Vacuum-exposed hull surface coatings keyed by `(CellId, Dir6)`. Missing exposed faces default to `BareReinforcedHull`.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub surface_mounts: BTreeMap<FaceId, SurfaceMountKind>,
    /// Vacuum-exposed external hardpoint mounts keyed by `(CellId, Dir6)` (1 clear mount per exposed face).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub external_mounts: BTreeMap<FaceId, ExternalMountKind>,
    #[serde(default)]
    pub reinforce_steel_girders: bool,
    #[serde(default)]
    pub keel_material: KeelMaterialTier,
    #[serde(default = "default_material_superalloy")]
    pub material_family: MaterialFamily,
    #[serde(default = "default_process_std")]
    pub process_id: String,
    /// Non-human semantic & topological overlay (`None` for 100% human `ImperialModular` ships).
    #[serde(default)]
    pub alien: Option<AlienLayout>,
}

impl Default for DeckLayout {
    fn default() -> Self {
        Self {
            schema_version: 2,
            chassis: BlockChassisTier::Small,
            legacy_topology_v1: false,
            blocks: Vec::new(),
            surface_mounts: BTreeMap::new(),
            external_mounts: BTreeMap::new(),
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: MaterialFamily::Superalloy,
            process_id: default_process_std(),
            alien: None,
        }
    }
}

/// Operational power/heat gear tier with hysteresis (`100% / 75% / 50% / 25% / 0%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PowerHeatGear {
    #[default]
    Full100,
    High75,
    Half50,
    Low25,
    Offline0,
}

impl PowerHeatGear {
    pub fn bp(self) -> u16 {
        match self {
            Self::Full100 => 10_000,
            Self::High75 => 7_500,
            Self::Half50 => 5_000,
            Self::Low25 => 2_500,
            Self::Offline0 => 0,
        }
    }

    pub fn from_ratio_bp_with_hysteresis(ratio_bp: i128, prev: Self) -> Self {
        let target = if ratio_bp >= 9_500 {
            Self::Full100
        } else if ratio_bp >= 7_000 {
            Self::High75
        } else if ratio_bp >= 4_500 {
            Self::Half50
        } else if ratio_bp >= 2_000 {
            Self::Low25
        } else {
            Self::Offline0
        };
        // Step down immediately; stepping UP requires +1000 bp (+10%) headroom to prevent chatter.
        if target > prev {
            // Note: enum order has Full100 < Offline0, so target > prev means lower power (step down).
            target
        } else if target < prev {
            let needed = match target {
                Self::Full100 => 10_000,
                Self::High75 => 8_000,
                Self::Half50 => 5_500,
                Self::Low25 => 3_000,
                Self::Offline0 => 0,
            };
            if ratio_bp >= needed {
                target
            } else {
                prev
            }
        } else {
            prev
        }
    }
}

/// Unified mobility & retreat state (single arbiter closing B7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobilityState {
    /// Structural safe thrust cap (`0..=10000 bp`) given current cross-section damage.
    pub structural_safe_thrust_bp: u16,
    /// Actual engine output ratio (`0..=10000 bp`) after asymmetric yaw penalty & power allocation.
    pub effective_thrust_bp: u16,
    /// Asymmetric port/starboard engine thrust yaw penalty (`0..=5000 bp`).
    pub yaw_penalty_bp: u16,
    /// Whether an independent intact auxiliary backup engine preserves emergency escape (`>= 1500 bp`).
    pub auxiliary_backup_online: bool,
    /// True when effective propulsion `<= 1200 bp` (matches `THRUSTER_IMMOBILIZED_THRESHOLD_BP`).
    pub immobilized: bool,
    /// True when crippled (`1201..=2500 bp` or weapons/bridge critical) and eligible for `LimpHome`.
    pub limp_home_eligible: bool,
}

impl Default for MobilityState {
    fn default() -> Self {
        Self {
            structural_safe_thrust_bp: 10_000,
            effective_thrust_bp: 10_000,
            yaw_penalty_bp: 0,
            auxiliary_backup_online: false,
            immobilized: false,
            limp_home_eligible: false,
        }
    }
}

/// SKU-grouped active/damaged/destroyed counter bound to the 7 component workshops (closes B5 / A2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemGroupMountHealth {
    pub category: ComponentCategory,
    pub total_units: u16,
    pub active_units: u16,
    pub damaged_units: u16,
    pub destroyed_units: u16,
}

/// Per-ship live multi-deck runtime state stored in `AssetRegistry::ship_deck_states`.
/// Compact fixed-index vectors + `map_as_vec` maps keep serialization fast and JSON-safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipDeckRuntimeState {
    pub layout: DeckLayout,
    /// Per-cell health (`0..=10000 bp`) indexed directly by `CellId as usize` (length `6/18/36/60`).
    pub cell_hp_bp: Vec<u16>,
    /// Per-exposed-face surface skin health (`0..=10000 bp`), only stored for mounted or damaged faces.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub face_hp_bp: BTreeMap<FaceId, u16>,
    /// Per-external-mount health (`0..=10000 bp`).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub mount_hp_bp: BTreeMap<FaceId, u16>,
    /// Current surface deflector shield pool (`Milli` units).
    #[serde(default)]
    pub shield_pool_milli: i64,
    #[serde(default)]
    pub max_shield_pool_milli: i64,
    /// Per-cell ordnance sub-ledger (`Milli`), strictly summing to `space_city.supply_hold.ordnance_milli` (closes B4).
    #[serde(default)]
    pub cell_ordnance_milli: Vec<i64>,
    /// Per-cell population cohorts sub-ledger, strictly summing to `AssetRegistry::ship_cohorts` (closes B4).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub cell_cohorts: BTreeMap<CellId, Vec<ShipOriginCohort>>,
    /// Blocks that have already triggered whole-bay depressurization (deduplicated by `BlockId`, closes M5).
    #[serde(default)]
    pub depressurized_blocks: Vec<BlockId>,
    /// Magazine cells that have already cooked off (non-rearmable until repaired & restocked, closes M4).
    #[serde(default)]
    pub cooked_off_cells: Vec<CellId>,
    /// Breached vacuum-exposed cells eligible as candidate boarding entry points (closes B7).
    #[serde(default)]
    pub breached_entry_cells: Vec<CellId>,
    /// End-of-round dirty flag for single batch network recomputation (closes A3).
    #[serde(default)]
    pub dirty_networks: bool,
    /// Current power/heat weapon gear (with hysteresis).
    #[serde(default)]
    pub weapon_gear: PowerHeatGear,
    #[serde(default)]
    pub shield_online: bool,
    #[serde(default)]
    pub power_available_bp: u16,
    #[serde(default)]
    pub cooling_available_bp: u16,
    #[serde(default)]
    pub mobility: MobilityState,
    /// 7-workshop SKU-grouped active/damaged/destroyed tally for exact proportional maintenance billing.
    #[serde(default)]
    pub system_groups: Vec<SystemGroupMountHealth>,
    /// Last combat damage log entries anchored to specific `(deck, cell_id)` for click-to-deck battle replay UI.
    #[serde(default)]
    pub recent_hit_events: Vec<DeckHitTelemetryEvent>,
    /// Non-human runtime overlay (`None` for 100% human `ImperialModular` ships).
    #[serde(default)]
    pub alien_runtime: Option<AlienRuntime>,
}

/// Clickable combat hit record allowing the UI battle log to jump directly to the struck deck & cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckHitTelemetryEvent {
    pub day: u64,
    pub deck_z: i8,
    pub cell_id: CellId,
    pub face_dir: Dir6,
    pub summary_zh: String,
    pub severity: String, // "shield" | "armor" | "mount" | "compartment" | "cookoff"
}
