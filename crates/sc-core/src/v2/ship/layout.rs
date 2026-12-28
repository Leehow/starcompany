//! Core data structures for StarCompany Multi-Deck 3D Ship Architecture (`schema_version = 2`).
//!
//! Strict invariants (`06_final_design.md`):
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `u16` bp / `Milli`), ZERO floats.
//! - Deterministic ordered `BTreeMap` / `BTreeSet` only, ZERO `HashMap` / `HashSet`.
//! - All static catalogs, labels, colors, masses, costs, power/heat, aperture, resists, and firepower
//!   live in `data/v2/shipbuilding/` (`modules_3d_catalog.json`, `hull_topologies.json`, `alien_and_damage.json`).

use std::collections::BTreeMap;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind, KeelMaterialTier};
use crate::v2::ship_cohorts::ShipOriginCohort;
use crate::v2::types::{ComponentCategory, MaterialFamily, PolityId};

/// Atomic cell identifier (`0..60` across 1/2/3/4 decks; preserves `z=0` legacy IDs and Titan `#15`).
pub type CellId = u8;

/// Logical block identifier owning an internal fixed compartment or multi-cell `SpaceBay` span.
pub type BlockId = u8;

pub(crate) fn parse_component_category(tag: &str) -> ComponentCategory {
    match tag {
        "thruster" => ComponentCategory::Thruster,
        "reactor" => ComponentCategory::Reactor,
        "hull_shell" | "hull" => ComponentCategory::HullShell,
        "cabin" | "payload" => ComponentCategory::Cabin,
        "control" | "avionics" => ComponentCategory::Control,
        "radiator" => ComponentCategory::Radiator,
        "weapon" => ComponentCategory::Weapon,
        _ => ComponentCategory::HullShell,
    }
}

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

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "fore" => Some(Self::Fore),
            "aft" => Some(Self::Aft),
            "port" => Some(Self::Port),
            "starboard" => Some(Self::Starboard),
            "dorsal" => Some(Self::Dorsal),
            "ventral" => Some(Self::Ventral),
            _ => None,
        }
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        let ptr = format!("/shipbuilding/hull_topologies/dir6_labels_zh/{}", self.as_str());
        data.str_at(&ptr, self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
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

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "bare_reinforced_hull" => Some(Self::BareReinforcedHull),
            "composite_kinetic_armor" => Some(Self::CompositeKineticArmor),
            "ablative_thermal_armor" => Some(Self::AblativeThermalArmor),
            "deflector_shield_emitter" => Some(Self::DeflectorShieldEmitter),
            "stealth_ecm_skin" => Some(Self::StealthEcmSkin),
            "reactive_spall_liner" => Some(Self::ReactiveSpallLiner),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/modules_3d_catalog/surface_mounts/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn short_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("short_zh"), self.as_str())
    }

    pub fn short_zh(self) -> &'static str {
        self.short_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn summary_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("summary_zh"), "")
    }

    pub fn summary_zh(self) -> &'static str {
        self.summary_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn color_hex_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("color_hex"), "")
    }

    pub fn color_hex(self) -> &'static str {
        self.color_hex_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_armor_points_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_armor_points"), 0))
    }

    pub fn base_armor_points(self) -> i128 {
        self.base_armor_points_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_shield_points_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_shield_points"), 0))
    }

    pub fn base_shield_points(self) -> i128 {
        self.base_shield_points_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_power_draw_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("base_power_draw_milli"), 0)
    }

    pub fn base_power_draw_milli(self) -> i64 {
        self.base_power_draw_milli_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_mass_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_mass_units"), 0))
    }

    pub fn base_mass_units(self) -> i128 {
        self.base_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_cost_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_cost_units"), 0))
    }

    pub fn base_cost_units(self) -> i128 {
        self.base_cost_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn resist_profile_bp_with_data(self, data: &CompiledV2Data) -> (i128, i128, i128) {
        (
            i128::from(data.i64_at(&self.ptr("resist_kinetic_bp"), 0)),
            i128::from(data.i64_at(&self.ptr("resist_thermal_bp"), 0)),
            i128::from(data.i64_at(&self.ptr("resist_missile_bp"), 0)),
        )
    }

    pub fn resist_profile_bp(self) -> (i128, i128, i128) {
        self.resist_profile_bp_with_data(CompiledV2Data::official_base_static())
    }

    pub fn workshop_category_with_data(self, data: &CompiledV2Data) -> ComponentCategory {
        parse_component_category(data.str_at(&self.ptr("workshop_category"), "hull_shell"))
    }

    pub fn workshop_category(self) -> ComponentCategory {
        self.workshop_category_with_data(CompiledV2Data::official_base_static())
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

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "heavy_rail_turret" => Some(Self::HeavyRailTurret),
            "spinal_emitter" => Some(Self::SpinalEmitter),
            "thermal_lance_battery" => Some(Self::ThermalLanceBattery),
            "missile_salvo_pod" => Some(Self::MissileSalvoPod),
            "point_defense_cluster" => Some(Self::PointDefenseCluster),
            "external_craft_dock_rack" => Some(Self::ExternalCraftDockRack),
            "deployable_radiator_fin" => Some(Self::DeployableRadiatorFin),
            "light_recon_pd_pod" => Some(Self::LightReconPdPod),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/modules_3d_catalog/external_mounts/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn short_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("short_zh"), self.as_str())
    }

    pub fn short_zh(self) -> &'static str {
        self.short_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn icon_asset_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("icon_asset"), "")
    }

    pub fn icon_asset(self) -> &'static str {
        self.icon_asset_with_data(CompiledV2Data::official_base_static())
    }

    pub fn summary_clause_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("summary_clause_zh"), "")
    }

    pub fn color_hex_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("color_hex"), "")
    }

    pub fn aperture_bp_with_data(self, data: &CompiledV2Data) -> u16 {
        data.u16_at(&self.ptr("aperture_bp"), 0)
    }

    pub fn aperture_bp(self) -> u16 {
        self.aperture_bp_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_mass_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_mass_units"), 0))
    }

    pub fn base_mass_units(self) -> i128 {
        self.base_mass_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_power_draw_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("base_power_draw_milli"), 0)
    }

    pub fn base_power_draw_milli(self) -> i64 {
        self.base_power_draw_milli_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_heat_delta_milli_with_data(self, data: &CompiledV2Data) -> i64 {
        data.i64_at(&self.ptr("base_heat_delta_milli"), 0)
    }

    pub fn base_heat_delta_milli(self) -> i64 {
        self.base_heat_delta_milli_with_data(CompiledV2Data::official_base_static())
    }

    pub fn firepower_profile_with_data(self, data: &CompiledV2Data) -> (i128, i128, i128, i128) {
        (
            i128::from(data.i64_at(&self.ptr("fp_kinetic"), 0)),
            i128::from(data.i64_at(&self.ptr("fp_thermal"), 0)),
            i128::from(data.i64_at(&self.ptr("fp_missile"), 0)),
            i128::from(data.i64_at(&self.ptr("fp_pd"), 0)),
        )
    }

    pub fn firepower_profile(self) -> (i128, i128, i128, i128) {
        self.firepower_profile_with_data(CompiledV2Data::official_base_static())
    }

    pub fn consumes_ordnance_with_data(self, data: &CompiledV2Data) -> bool {
        data.bool_at(&self.ptr("consumes_ordnance"), false)
    }

    pub fn consumes_ordnance(self) -> bool {
        self.consumes_ordnance_with_data(CompiledV2Data::official_base_static())
    }

    pub fn base_cost_units_with_data(self, data: &CompiledV2Data) -> i128 {
        i128::from(data.i64_at(&self.ptr("base_cost_units"), 0))
    }

    pub fn base_cost_units(self) -> i128 {
        self.base_cost_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn workshop_category_with_data(self, data: &CompiledV2Data) -> ComponentCategory {
        parse_component_category(data.str_at(&self.ptr("workshop_category"), "weapon"))
    }

    pub fn workshop_category(self) -> ComponentCategory {
        self.workshop_category_with_data(CompiledV2Data::official_base_static())
    }
}

/// Space-bay structural skeleton type (immutable once launched; interior `FitOut` swappable in port).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceBayShell {
    OpenMegaBay,
    HoneycombCellDeck,
}

impl SpaceBayShell {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenMegaBay => "open_mega_bay",
            Self::HoneycombCellDeck => "honeycomb_cell_deck",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "open_mega_bay" => Some(Self::OpenMegaBay),
            "honeycomb_cell_deck" => Some(Self::HoneycombCellDeck),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn compatible_with_fitout_with_data(self, data: &CompiledV2Data, fo: FitOutKind) -> bool {
        let fo_key = fo.as_str();
        data.section(&self.ptr("compatible_fitouts"))
            .and_then(|v| v.as_array())
            .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some(fo_key)))
    }

    pub fn compatible_with_fitout(self, fo: FitOutKind) -> bool {
        self.compatible_with_fitout_with_data(CompiledV2Data::official_base_static(), fo)
    }

    pub fn default_fitout_with_data(self, data: &CompiledV2Data) -> FitOutKind {
        let k = data.str_at(&self.ptr("default_fitout"), "bulk_cargo_racks");
        FitOutKind::from_key(k).unwrap_or(FitOutKind::BulkCargoRacks)
    }

    pub fn default_fitout(self) -> FitOutKind {
        self.default_fitout_with_data(CompiledV2Data::official_base_static())
    }
}

/// Domain 3: Fixed internal compartment (position locked permanently once laid down at shipyard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FixedCompartment {
    EngineRoom {
        #[serde(default)]
        is_auxiliary_backup: bool,
    },
    EnergyPool,
    ThermalChamber,
    OrdnanceMagazine,
    CitadelBridge,
    ServiceTrunk,
    SpaceBay {
        shell: SpaceBayShell,
        #[serde(default)]
        fitout: Option<FitOutKind>,
        #[serde(default)]
        spin_grav_ring: bool,
    },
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

    pub(crate) fn fixed_catalog_key(self) -> Option<&'static str> {
        match self {
            Self::EngineRoom {
                is_auxiliary_backup: true,
            } => Some("aux_engine_room"),
            Self::EngineRoom { .. } => Some("engine_room"),
            Self::EnergyPool => Some("energy_pool"),
            Self::ThermalChamber => Some("thermal_chamber"),
            Self::OrdnanceMagazine => Some("ordnance_magazine"),
            Self::CitadelBridge => Some("citadel_bridge"),
            Self::ServiceTrunk => Some("service_trunk"),
            Self::SealedLegacyVoid => Some("sealed_legacy_void"),
            Self::SpaceBay { .. } => None,
        }
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        if let Some(fk) = self.fixed_catalog_key() {
            let ptr = format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/label_zh");
            return data.str_at(&ptr, fk);
        }
        match self {
            Self::SpaceBay {
                fitout: Some(fo), ..
            } => fo.label_zh_with_data(data),
            Self::SpaceBay {
                shell,
                fitout: None,
                ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/empty_label_zh",
                    shell.as_str()
                );
                data.str_at(&ptr, shell.as_str())
            }
            _ => "",
        }
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn short_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        if let Some(fk) = self.fixed_catalog_key() {
            let ptr = format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/short_zh");
            return data.str_at(&ptr, fk);
        }
        match self {
            Self::SpaceBay {
                fitout: Some(fo), ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{}/short_zh",
                    fo.as_str()
                );
                data.str_at(&ptr, "功能舱")
            }
            Self::SpaceBay {
                shell,
                fitout: None,
                ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/empty_short_zh",
                    shell.as_str()
                );
                data.str_at(&ptr, shell.as_str())
            }
            _ => "",
        }
    }

    pub fn short_zh(self) -> &'static str {
        self.short_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn icon_asset_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        if let Some(fk) = self.fixed_catalog_key() {
            let ptr =
                format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/icon_asset");
            return data.str_at(&ptr, "");
        }
        match self {
            Self::SpaceBay {
                fitout: Some(fo), ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{}/icon_asset",
                    fo.as_str()
                );
                let found = data.str_at(&ptr, "");
                if !found.is_empty() {
                    found
                } else {
                    data.str_at(
                        "/shipbuilding/modules_3d_catalog/space_bay_shells/open_mega_bay/empty_icon_asset",
                        "",
                    )
                }
            }
            Self::SpaceBay {
                shell,
                fitout: None,
                ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/empty_icon_asset",
                    shell.as_str()
                );
                data.str_at(&ptr, "")
            }
            _ => "",
        }
    }

    pub fn icon_asset(self) -> &'static str {
        self.icon_asset_with_data(CompiledV2Data::official_base_static())
    }

    pub fn shear_stiffness_units_with_data(self, data: &CompiledV2Data) -> i128 {
        if let Some(fk) = self.fixed_catalog_key() {
            let ptr = format!(
                "/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/shear_stiffness_units"
            );
            return i128::from(data.i64_at(&ptr, 0));
        }
        match self {
            Self::SpaceBay { shell, .. } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/shear_stiffness_units",
                    shell.as_str()
                );
                i128::from(data.i64_at(&ptr, 0))
            }
            _ => 0,
        }
    }

    pub fn shear_stiffness_units(self) -> i128 {
        self.shear_stiffness_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn mass_units_with_data(self, data: &CompiledV2Data) -> (i128, i128) {
        if let Some(fk) = self.fixed_catalog_key() {
            let d_ptr =
                format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/dry_mass_units");
            let p_ptr = format!(
                "/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/payload_mass_units"
            );
            return (
                i128::from(data.i64_at(&d_ptr, 0)),
                i128::from(data.i64_at(&p_ptr, 0)),
            );
        }
        match self {
            Self::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            } => {
                let f_ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/frame_mass_units",
                    shell.as_str()
                );
                let frame = i128::from(data.i64_at(&f_ptr, 0));
                let (eq, pay) = fitout
                    .map(|f| f.equip_and_payload_mass_units_with_data(data))
                    .unwrap_or((0, 0));
                let spin_extra = if spin_grav_ring {
                    i128::from(data.i64_at(
                        "/shipbuilding/modules_3d_catalog/space_bay_extras/spin_ring_mass_units",
                        0,
                    ))
                } else {
                    0
                };
                (frame + eq + spin_extra, pay)
            }
            _ => (0, 0),
        }
    }

    pub fn mass_units(self) -> (i128, i128) {
        self.mass_units_with_data(CompiledV2Data::official_base_static())
    }

    pub fn workshop_category_with_data(self, data: &CompiledV2Data) -> ComponentCategory {
        if let Some(fk) = self.fixed_catalog_key() {
            let ptr = format!(
                "/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}/workshop_category"
            );
            return parse_component_category(data.str_at(&ptr, "hull_shell"));
        }
        match self {
            Self::SpaceBay {
                fitout: Some(fo), ..
            } => {
                let ptr = format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{}/workshop_category",
                    fo.as_str()
                );
                parse_component_category(data.str_at(&ptr, "cabin"))
            }
            Self::SpaceBay { fitout: None, .. } => ComponentCategory::Cabin,
            _ => ComponentCategory::HullShell,
        }
    }

    pub fn workshop_category(self) -> ComponentCategory {
        self.workshop_category_with_data(CompiledV2Data::official_base_static())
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

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "imperial_modular" => Some(Self::ImperialModular),
            "ironfang_scrap" => Some(Self::IronfangScrap),
            "starweave_crystal" => Some(Self::StarweaveCrystal),
            "silicant_forge" => Some(Self::SilicantForge),
            "inversewake_rift" => Some(Self::InversewakeRift),
            "void_organism" => Some(Self::VoidOrganism),
            _ => None,
        }
    }

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/alien_and_damage/hull_styles/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn backdrop_asset_with_data<'a>(self, data: &'a CompiledV2Data) -> Option<&'a str> {
        let s = data.str_at(&self.ptr("backdrop_asset"), "");
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub fn backdrop_asset(self) -> Option<&'static str> {
        self.backdrop_asset_with_data(CompiledV2Data::official_base_static())
    }

    pub fn can_capture_hull_with_data(self, data: &CompiledV2Data) -> bool {
        data.bool_at(&self.ptr("can_capture_hull"), true)
    }

    pub fn can_capture_hull(self) -> bool {
        self.can_capture_hull_with_data(CompiledV2Data::official_base_static())
    }

    pub fn allows_class_intel_with_data(self, data: &CompiledV2Data) -> bool {
        data.bool_at(&self.ptr("allows_class_intel"), true)
    }

    pub fn allows_class_intel(self) -> bool {
        self.allows_class_intel_with_data(CompiledV2Data::official_base_static())
    }

    pub fn deck_layer_labels_zh_with_data(
        self,
        data: &CompiledV2Data,
        chassis: BlockChassisTier,
    ) -> Vec<String> {
        let map_ptr = format!(
            "/shipbuilding/alien_and_damage/hull_styles/{}/deck_layer_labels_zh",
            self.as_str()
        );
        if let Some(arr) = data
            .section(&map_ptr)
            .and_then(|v| v.as_object())
            .and_then(|obj| obj.get(chassis.as_str()))
            .and_then(|v| v.as_array())
        {
            return arr
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
        }
        if let Some(topo) = data.hull_topologies.chassis.get(chassis.as_str()) {
            return topo
                .deck_zs
                .iter()
                .map(|&z| {
                    let z_key = z.to_string();
                    topo.deck_labels_zh.get(&z_key).cloned().unwrap_or_else(|| {
                        if z > 0 {
                            format!("甲板层 D+{z}")
                        } else {
                            format!("甲板层 D{z}")
                        }
                    })
                })
                .collect();
        }
        Vec::new()
    }

    pub fn deck_layer_labels_zh(self, chassis: BlockChassisTier) -> Vec<String> {
        self.deck_layer_labels_zh_with_data(CompiledV2Data::official_base_static(), chassis)
    }

    pub fn from_polity_id_with_data(data: &CompiledV2Data, polity_id: &str) -> Self {
        let default_key = data.str_at(
            "/shipbuilding/alien_and_damage/default_hull_style",
            "imperial_modular",
        );
        let k = data
            .section("/shipbuilding/alien_and_damage/polity_to_hull_style")
            .and_then(|v| v.as_object())
            .and_then(|obj| obj.get(polity_id))
            .and_then(|v| v.as_str())
            .unwrap_or(default_key);
        Self::from_key(k).unwrap_or(Self::ImperialModular)
    }

    pub fn from_polity_id(polity_id: &str) -> Self {
        Self::from_polity_id_with_data(CompiledV2Data::official_base_static(), polity_id)
    }
}

/// 27 distinct non-human compartment & living-organ cell semantics (`06_final_design.md §2.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlienCellKind {
    IronfangShantyWarren,
    IronfangJunkBarricade,
    IronfangSlagBoiler,
    IronfangFungalBilge,
    IronfangWarbossThrone,
    StarweaveCrystalGallery,
    StarweaveResonancePrism,
    StarweaveSoulSanctum,
    StarweaveSailHeart,
    StarweaveSpireBridge,
    SilicantVacuumFoundry,
    SilicantInductionFurnace,
    SilicantCoolantConduit,
    SilicantRelicVault,
    SilicantCogNexus,
    InversewakeEntropyHall,
    InversewakePhaseGate,
    InversewakeBoneAltar,
    InversewakeRiftWell,
    InversewakeWhisperHelm,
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

    #[inline]
    fn ptr(self, field: &str) -> String {
        format!(
            "/shipbuilding/alien_and_damage/alien_cells/{}/{field}",
            self.as_str()
        )
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("label_zh"), self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn short_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("short_zh"), self.as_str())
    }

    pub fn short_zh(self) -> &'static str {
        self.short_zh_with_data(CompiledV2Data::official_base_static())
    }

    pub fn art_asset_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        data.str_at(&self.ptr("art_asset"), "")
    }

    pub fn art_asset(self) -> &'static str {
        self.art_asset_with_data(CompiledV2Data::official_base_static())
    }

    pub fn compat_fixed_compartment_with_data(self, data: &CompiledV2Data) -> FixedCompartment {
        match data.str_at(&self.ptr("compat_compartment"), "space_bay_barracks") {
            "citadel_bridge" => FixedCompartment::CitadelBridge,
            "energy_pool" => FixedCompartment::EnergyPool,
            "service_trunk" => FixedCompartment::ServiceTrunk,
            "engine_room" => FixedCompartment::EngineRoom {
                is_auxiliary_backup: false,
            },
            "thermal_chamber" => FixedCompartment::ThermalChamber,
            _ => FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: Some(FitOutKind::HeavyMarineBarracks),
                spin_grav_ring: false,
            },
        }
    }

    pub fn compat_fixed_compartment(self) -> FixedCompartment {
        self.compat_fixed_compartment_with_data(CompiledV2Data::official_base_static())
    }
}

/// Additive 3-phase Rift shortcut edge layered strictly on top of the permanent spanning tree `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PhaseEdge {
    pub a: CellId,
    pub b: CellId,
    pub open_phase: u8,
}

/// Persistent semantic & topological overlay for non-human Wild Faction & Void Bio-Swarm hulls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienLayout {
    pub style: HullArchitectureStyle,
    #[serde(default = "default_alien_gen_rev")]
    pub generator_rev: u16,
    pub cells: Vec<AlienCellKind>,
    #[serde(default)]
    pub base_edges: Vec<(CellId, CellId)>,
    #[serde(default)]
    pub blocked_edges: Vec<(CellId, CellId)>,
    #[serde(default)]
    pub phase_edges: Vec<PhaseEdge>,
    #[serde(default)]
    pub phase_offset: u8,
    #[serde(default)]
    pub boarding_entry_mask: u64,
}

/// Persistent per-ship alien runtime state (single truth for Starweave souls, Swarm immune reserves & armed charges).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienRuntime {
    #[serde(default)]
    pub sample_extracted: bool,
    #[serde(default)]
    pub internal_reserve_heads: i64,
    #[serde(default)]
    pub starweave_soul_quota: i64,
    #[serde(default)]
    pub detonated_boilers: Vec<CellId>,
    #[serde(default)]
    pub pending_demo_detonation_day: Option<u64>,
    #[serde(default)]
    pub pending_demo_owner: Option<PolityId>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub registered_salvage_bom: BTreeMap<String, i64>,
}

/// Authoritative multi-deck 3D ship blueprint layout (`schema_version = 2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckLayout {
    #[serde(default = "default_schema_v2")]
    pub schema_version: u8,
    pub chassis: BlockChassisTier,
    #[serde(default)]
    pub legacy_topology_v1: bool,
    pub blocks: Vec<DeckBlockPlacement>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub surface_mounts: BTreeMap<FaceId, SurfaceMountKind>,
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
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full100 => "full100",
            Self::High75 => "high75",
            Self::Half50 => "half50",
            Self::Low25 => "low25",
            Self::Offline0 => "offline0",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k {
            "full100" | "full_100" => Self::Full100,
            "high75" | "high_75" => Self::High75,
            "half50" | "half_50" => Self::Half50,
            "low25" | "low_25" => Self::Low25,
            _ => Self::Offline0,
        }
    }

    fn json_duty_key(self) -> &'static str {
        match self {
            Self::Full100 => "full_100",
            Self::High75 => "high_75",
            Self::Half50 => "half_50",
            Self::Low25 => "low_25",
            Self::Offline0 => "offline_0",
        }
    }

    pub fn bp_with_data(self, data: &CompiledV2Data) -> u16 {
        let ptr = format!(
            "/shipbuilding/modules_3d_catalog/networks_3d/gear_duty_bp/{}",
            self.json_duty_key()
        );
        data.u16_at(&ptr, 0)
    }

    pub fn bp_with_luts(self, luts: &BakedLutBank) -> u16 {
        let ptr = format!(
            "/ship_damage/networks_3d/gear_duty_bp/{}",
            self.json_duty_key()
        );
        luts.rule_i64(&ptr, 0).clamp(0, 10_000) as u16
    }

    pub fn bp(self) -> u16 {
        self.bp_with_data(CompiledV2Data::official_base_static())
    }

    pub fn from_ratio_bp_with_luts(luts: &BakedLutBank, ratio_bp: i128, prev: Self) -> Self {
        let d_full = i128::from(luts.rule_i64(
            "/ship_damage/networks_3d/gear_step_down_bp/full_100",
            9_500,
        ));
        let d_high = i128::from(luts.rule_i64(
            "/ship_damage/networks_3d/gear_step_down_bp/high_75",
            7_000,
        ));
        let d_half = i128::from(luts.rule_i64(
            "/ship_damage/networks_3d/gear_step_down_bp/half_50",
            4_500,
        ));
        let d_low = i128::from(luts.rule_i64(
            "/ship_damage/networks_3d/gear_step_down_bp/low_25",
            2_000,
        ));

        let target = if ratio_bp >= d_full {
            Self::Full100
        } else if ratio_bp >= d_high {
            Self::High75
        } else if ratio_bp >= d_half {
            Self::Half50
        } else if ratio_bp >= d_low {
            Self::Low25
        } else {
            Self::Offline0
        };

        if target > prev {
            target
        } else if target < prev {
            let needed = match target {
                Self::Full100 => i128::from(luts.rule_i64(
                    "/ship_damage/networks_3d/gear_step_up_bp/full_100",
                    10_000,
                )),
                Self::High75 => i128::from(luts.rule_i64(
                    "/ship_damage/networks_3d/gear_step_up_bp/high_75",
                    8_000,
                )),
                Self::Half50 => i128::from(luts.rule_i64(
                    "/ship_damage/networks_3d/gear_step_up_bp/half_50",
                    5_500,
                )),
                Self::Low25 => i128::from(luts.rule_i64(
                    "/ship_damage/networks_3d/gear_step_up_bp/low_25",
                    3_000,
                )),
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

    pub fn from_ratio_bp_with_hysteresis(ratio_bp: i128, prev: Self) -> Self {
        Self::from_ratio_bp_with_luts(
            &crate::v2::policy_host::official_base_luts(),
            ratio_bp,
            prev,
        )
    }
}

/// Unified mobility & retreat state (single arbiter closing B7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobilityState {
    pub structural_safe_thrust_bp: u16,
    pub effective_thrust_bp: u16,
    pub yaw_penalty_bp: u16,
    pub auxiliary_backup_online: bool,
    pub immobilized: bool,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipDeckRuntimeState {
    pub layout: DeckLayout,
    pub cell_hp_bp: Vec<u16>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub face_hp_bp: BTreeMap<FaceId, u16>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub mount_hp_bp: BTreeMap<FaceId, u16>,
    #[serde(default)]
    pub shield_pool_milli: i64,
    #[serde(default)]
    pub max_shield_pool_milli: i64,
    #[serde(default)]
    pub cell_ordnance_milli: Vec<i64>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub cell_cohorts: BTreeMap<CellId, Vec<ShipOriginCohort>>,
    #[serde(default)]
    pub depressurized_blocks: Vec<BlockId>,
    #[serde(default)]
    pub cooked_off_cells: Vec<CellId>,
    #[serde(default)]
    pub breached_entry_cells: Vec<CellId>,
    #[serde(default)]
    pub dirty_networks: bool,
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
    #[serde(default)]
    pub system_groups: Vec<SystemGroupMountHealth>,
    #[serde(default)]
    pub recent_hit_events: Vec<DeckHitTelemetryEvent>,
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
    pub severity: String,
}
