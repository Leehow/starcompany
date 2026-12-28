//! Deterministic pure-integer planetary tectonic, climate, and surface-biome generator.
//!
//! Architectural invariants:
//! - 100% pure-integer (`u64`/`i64`/`i32`/`u16`/`i16`) arithmetic: zero floating-point
//!   nondeterminism across CPU architectures or operating systems.
//! - Uses a dedicated local seed `fnv1a64("surface:v1:{map_seed}:{planet_id}:{planet_class}")`,
//!   so generating surface profiles NEVER perturbs galaxy generation's main RNG stream and
//!   never reads `world.rng_secret`.
//! - All climate tables, terrain base modifiers, region biome classification thresholds, and
//!   planet-wide yield damping rules live in `data/v2/world/survey_and_galaxy.json` and
//!   execute deterministically in `scripts/v2/world/survey_and_galaxy.lua::evaluate_planet_surface`.

use std::sync::Arc;

use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use super::policy_host::eval_data_lua_policy;
use super::types::fnv1a64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandformArch {
    Pangaea,
    TwinContinents,
    Continents,
    Archipelago,
    InlandSea,
    RiftCanyons,
    IceShell,
    MagmaCrust,
    GasBands,
    CrateredRock,
}

impl LandformArch {
    pub fn zh_name(self) -> &'static str {
        match self {
            Self::Pangaea => "超大陆板块",
            Self::TwinContinents => "双洲大陆",
            Self::Continents => "多洲大陆",
            Self::Archipelago => "岛链群岛",
            Self::InlandSea => "内陆海盆",
            Self::RiftCanyons => "大裂谷高地",
            Self::IceShell => "冰壳冰原",
            Self::MagmaCrust => "熔岩地壳",
            Self::GasBands => "气态云带",
            Self::CrateredRock => "陨坑岩壳",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "pangaea" => Self::Pangaea,
            "twin_continents" => Self::TwinContinents,
            "continents" => Self::Continents,
            "archipelago" => Self::Archipelago,
            "inland_sea" => Self::InlandSea,
            "rift_canyons" => Self::RiftCanyons,
            "ice_shell" => Self::IceShell,
            "magma_crust" => Self::MagmaCrust,
            "gas_bands" => Self::GasBands,
            _ => Self::CrateredRock,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClimateZone {
    TemperateHumid,
    TropicalLush,
    OceanicMild,
    SavannaWarm,
    AridSteppe,
    ScorchingDesert,
    BorealCold,
    PolarFrigid,
    VolcanicTorrid,
    ToxicHaze,
    BarrenVacuum,
    GasStorm,
}

impl ClimateZone {
    pub fn zh_name(self) -> &'static str {
        match self {
            Self::TemperateHumid => "温带湿润",
            Self::TropicalLush => "热带雨林",
            Self::OceanicMild => "海洋温和",
            Self::SavannaWarm => "暖干稀树",
            Self::AridSteppe => "干旱戈壁",
            Self::ScorchingDesert => "酷热沙海",
            Self::BorealCold => "亚寒带冷湿",
            Self::PolarFrigid => "极地冰封",
            Self::VolcanicTorrid => "火山灼热",
            Self::ToxicHaze => "毒雾窒息",
            Self::BarrenVacuum => "真空贫瘠",
            Self::GasStorm => "气态风暴",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "temperate_humid" => Self::TemperateHumid,
            "tropical_lush" => Self::TropicalLush,
            "oceanic_mild" => Self::OceanicMild,
            "savanna_warm" => Self::SavannaWarm,
            "arid_steppe" => Self::AridSteppe,
            "scorching_desert" => Self::ScorchingDesert,
            "boreal_cold" => Self::BorealCold,
            "polar_frigid" => Self::PolarFrigid,
            "volcanic_torrid" => Self::VolcanicTorrid,
            "toxic_haze" => Self::ToxicHaze,
            "gas_storm" => Self::GasStorm,
            _ => Self::BarrenVacuum,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceTerrainKind {
    DeepOcean,
    CoastalShelf,
    FertilePlains,
    TemperateForest,
    Rainforest,
    SavannaGrass,
    AridDesert,
    HighlandMesa,
    AlpineMountains,
    FrozenTundra,
    GlacialIce,
    VolcanicRift,
    BarrenCrater,
    GasVortex,
}

impl SurfaceTerrainKind {
    pub fn zh_name(self) -> &'static str {
        match self {
            Self::DeepOcean => "深海洋盆",
            Self::CoastalShelf => "浅海港湾",
            Self::FertilePlains => "冲积平原",
            Self::TemperateForest => "温带林地",
            Self::Rainforest => "热带雨林",
            Self::SavannaGrass => "稀树草原",
            Self::AridDesert => "荒漠沙海",
            Self::HighlandMesa => "高原台地",
            Self::AlpineMountains => "褶皱山脉",
            Self::FrozenTundra => "极地冻土",
            Self::GlacialIce => "冰盖冰川",
            Self::VolcanicRift => "火山裂谷",
            Self::BarrenCrater => "陨坑岩地",
            Self::GasVortex => "气态涡旋",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::DeepOcean => "deep_ocean",
            Self::CoastalShelf => "coastal_shelf",
            Self::FertilePlains => "fertile_plains",
            Self::TemperateForest => "temperate_forest",
            Self::Rainforest => "rainforest",
            Self::SavannaGrass => "savanna_grass",
            Self::AridDesert => "arid_desert",
            Self::HighlandMesa => "highland_mesa",
            Self::AlpineMountains => "alpine_mountains",
            Self::FrozenTundra => "frozen_tundra",
            Self::GlacialIce => "glacial_ice",
            Self::VolcanicRift => "volcanic_rift",
            Self::BarrenCrater => "barren_crater",
            Self::GasVortex => "gas_vortex",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "deep_ocean" => Self::DeepOcean,
            "coastal_shelf" => Self::CoastalShelf,
            "fertile_plains" => Self::FertilePlains,
            "temperate_forest" => Self::TemperateForest,
            "rainforest" => Self::Rainforest,
            "savanna_grass" => Self::SavannaGrass,
            "arid_desert" => Self::AridDesert,
            "highland_mesa" => Self::HighlandMesa,
            "alpine_mountains" => Self::AlpineMountains,
            "frozen_tundra" => Self::FrozenTundra,
            "glacial_ice" => Self::GlacialIce,
            "volcanic_rift" => Self::VolcanicRift,
            "gas_vortex" => Self::GasVortex,
            _ => Self::BarrenCrater,
        }
    }

    /// Regional economic multipliers bound to `data` in basis points (`10000 = 1.00x`):
    /// `(agri_mod_bp, urban_mod_bp, mineral_mod_bp, energy_mod_bp)`.
    pub fn base_mods_bp_with_data(self, data: &CompiledV2Data) -> (u16, u16, u16, u16) {
        let ptr = format!(
            "/world/survey_and_galaxy/planet_surface/terrain_base_mods_bp/{}",
            self.key()
        );
        if let Some(obj) = data.merged_json_root.pointer(&ptr) {
            let a = obj
                .get("agri_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(10_000) as u16;
            let u = obj
                .get("urban_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(10_000) as u16;
            let m = obj
                .get("mineral_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(10_000) as u16;
            let e = obj
                .get("energy_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(10_000) as u16;
            return (a, u, m, e);
        }
        (10_000, 10_000, 10_000, 10_000)
    }

    /// Regional economic multipliers in basis points (`10000 = 1.00x`):
    /// `(agri_mod_bp, urban_mod_bp, mineral_mod_bp, energy_mod_bp)`.
    pub fn base_mods_bp(self) -> (u16, u16, u16, u16) {
        self.base_mods_bp_with_data(&CompiledV2Data::official_base())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceRegion {
    pub id: String,
    pub name: String,
    pub terrain: SurfaceTerrainKind,
    /// Latitude in milli-radians (`-1571..=1571`).
    pub seed_lat_mrad: i32,
    /// Longitude in milli-radians (`-3142..=3142`).
    pub seed_lon_mrad: i32,
    /// Elevation index in basis points (`0..=10000`).
    pub elevation_bp: u16,
    /// Regional average surface temperature in 0.1 °C (`148` = `14.8 °C`).
    pub temp_deci_c: i16,
    /// Regional moisture index in basis points (`0..=10000`).
    pub moisture_bp: u16,
    /// Regional farming yield multiplier in bp (`10000 = 1.0x`).
    pub agri_mod_bp: u16,
    /// Regional urban/port multiplier in bp (`10000 = 1.0x`).
    pub urban_mod_bp: u16,
    /// Regional mineral/geology multiplier in bp (`10000 = 1.0x`).
    pub mineral_mod_bp: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetSurfaceProfile {
    pub terrain_seed: u64,
    pub landform: LandformArch,
    pub climate: ClimateZone,
    pub plate_count: u8,
    /// Ocean / sea-level fraction in basis points (`0..=10000`).
    pub sea_level_bp: u16,
    /// Planet mean temperature in 0.1 °C (`148` = `14.8 °C`).
    pub mean_temp_deci_c: i16,
    /// Planet moisture index in basis points (`0..=10000`).
    pub moisture_bp: u16,
    /// Atmospheric cloud coverage in basis points (`0..=10000`).
    pub cloud_cover_bp: u16,
    /// Polar ice cap coverage in basis points (`0..=10000`).
    pub ice_cap_bp: u16,
    /// Axial tilt in 0.1 degrees (`234` = `23.4°`).
    pub axial_tilt_deci_deg: u16,
    /// Tectonic / volcanic ridge intensity in basis points (`0..=10000`).
    pub vulcanism_bp: u16,
    pub has_ring: bool,
    /// Aggregated planet-wide gameplay modifiers derived from `regions` (`8800..=11400`).
    pub agri_yield_bp: u16,
    pub mineral_yield_bp: u16,
    pub energy_yield_bp: u16,
    pub habitability_bp: u16,
    pub regions: Vec<SurfaceRegion>,
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Deterministically generate a planet's authoritative tectonic, climate, and regional terrain profile
/// bound to `data` (`scripts/v2/world/survey_and_galaxy.lua::evaluate_planet_surface`).
pub fn generate_planet_surface_with_data(
    data: &CompiledV2Data,
    map_seed: &str,
    planet_id: &str,
    planet_class: &str,
    habitable: bool,
) -> PlanetSurfaceProfile {
    let data_arc: Arc<CompiledV2Data> =
        if data.bundle_hash == CompiledV2Data::official_base_static().bundle_hash {
            CompiledV2Data::official_base()
        } else {
            Arc::new(data.clone())
        };
    let cls = planet_class.trim().to_ascii_lowercase();
    let seed_key = format!("surface:v1:{map_seed}:{planet_id}:{cls}");
    let terrain_seed = fnv1a64(seed_key.as_bytes());
    let mut rng = SplitMix64::new(terrain_seed);

    // Pre-draw 160 deterministic 64-bit SplitMix64 outputs as `[hi32, lo32]` integer pairs
    // so Lua `u64_mod` reproduces exact unsigned 64-bit modulo arithmetic bit-for-bit.
    let rng_draws: Vec<[u32; 2]> = (0..160)
        .map(|_| {
            let u = rng.next_u64();
            [(u >> 32) as u32, (u & 0xFFFF_FFFF) as u32]
        })
        .collect();

    let ctx = serde_json::json!({
        "planet_class": cls,
        "habitable": habitable,
        "rng_draws": rng_draws,
    });
    let out = eval_data_lua_policy(
        &data_arc,
        "world/survey_and_galaxy.lua",
        "evaluate_planet_surface",
        &ctx,
    )
    .unwrap_or_else(|e| panic!("evaluate_planet_surface Lua evaluation failed: {e:?}"));

    let landform = LandformArch::from_key(
        out.get("landform")
            .and_then(|v| v.as_str())
            .unwrap_or("cratered_rock"),
    );
    let climate = ClimateZone::from_key(
        out.get("climate")
            .and_then(|v| v.as_str())
            .unwrap_or("barren_vacuum"),
    );
    let plate_count = out
        .get("plate_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(8) as u8;
    let sea_level_bp = out
        .get("sea_level_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;
    let mean_temp_deci_c = out
        .get("mean_temp_deci_c")
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i16;
    let moisture_bp = out
        .get("moisture_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;
    let cloud_cover_bp = out
        .get("cloud_cover_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;
    let ice_cap_bp = out
        .get("ice_cap_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;
    let axial_tilt_deci_deg = out
        .get("axial_tilt_deci_deg")
        .and_then(|v| v.as_u64())
        .unwrap_or(100) as u16;
    let vulcanism_bp = out
        .get("vulcanism_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(3_000) as u16;
    let has_ring = out
        .get("has_ring")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let agri_yield_bp = out
        .get("agri_yield_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(10_000) as u16;
    let mineral_yield_bp = out
        .get("mineral_yield_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(10_000) as u16;
    let energy_yield_bp = out
        .get("energy_yield_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(10_000) as u16;
    let habitability_bp = out
        .get("habitability_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;

    let mut regions = Vec::with_capacity(12);
    if let Some(arr) = out.get("regions").and_then(|v| v.as_array()) {
        for (idx, r) in arr.iter().enumerate() {
            let dir_zh = r
                .get("direction_zh")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let terrain = SurfaceTerrainKind::from_key(
                r.get("terrain")
                    .and_then(|v| v.as_str())
                    .unwrap_or("barren_crater"),
            );
            regions.push(SurfaceRegion {
                id: format!("reg_{:02}", idx + 1),
                name: format!("{dir_zh}{}", terrain.zh_name()),
                terrain,
                seed_lat_mrad: r
                    .get("seed_lat_mrad")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
                seed_lon_mrad: r
                    .get("seed_lon_mrad")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
                elevation_bp: r
                    .get("elevation_bp")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(5_000) as u16,
                temp_deci_c: r
                    .get("temp_deci_c")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i16,
                moisture_bp: r
                    .get("moisture_bp")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u16,
                agri_mod_bp: r
                    .get("agri_mod_bp")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(10_000) as u16,
                urban_mod_bp: r
                    .get("urban_mod_bp")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(10_000) as u16,
                mineral_mod_bp: r
                    .get("mineral_mod_bp")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(10_000) as u16,
            });
        }
    }

    PlanetSurfaceProfile {
        terrain_seed,
        landform,
        climate,
        plate_count,
        sea_level_bp,
        mean_temp_deci_c,
        moisture_bp,
        cloud_cover_bp,
        ice_cap_bp,
        axial_tilt_deci_deg,
        vulcanism_bp,
        has_ring,
        agri_yield_bp,
        mineral_yield_bp,
        energy_yield_bp,
        habitability_bp,
        regions,
    }
}

/// Alias for active-bundle surface synthesis used by live projections and migration paths.
pub fn synthesize_planet_surface_with_data(
    data: &CompiledV2Data,
    map_seed: &str,
    planet_id: &str,
    planet_class: &str,
    habitable: bool,
) -> PlanetSurfaceProfile {
    generate_planet_surface_with_data(data, map_seed, planet_id, planet_class, habitable)
}

/// Deterministically generate a planet's authoritative tectonic, climate, and regional terrain profile.
pub fn generate_planet_surface(
    map_seed: &str,
    planet_id: &str,
    planet_class: &str,
    habitable: bool,
) -> PlanetSurfaceProfile {
    generate_planet_surface_with_data(
        CompiledV2Data::official_base_static(),
        map_seed,
        planet_id,
        planet_class,
        habitable,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn surface_generation_is_deterministic_and_varied_within_class() {
        let a1 = generate_planet_surface("test827aa7", "pl_1", "continental", true);
        let a2 = generate_planet_surface("test827aa7", "pl_1", "continental", true);
        assert_eq!(a1, a2);
        assert_eq!(a1.regions.len(), 12);
        assert!(a1.habitability_bp >= 3_500);

        let mut landforms = BTreeSet::new();
        let mut climates = BTreeSet::new();
        let mut terrains = BTreeSet::new();
        for i in 0..24 {
            let p = generate_planet_surface("seed_variety", &format!("pl_{i}"), "continental", true);
            landforms.insert(format!("{:?}", p.landform));
            climates.insert(format!("{:?}", p.climate));
            for r in &p.regions {
                terrains.insert(format!("{:?}", r.terrain));
            }
            assert!((8_800..=11_400).contains(&p.agri_yield_bp));
            assert!((8_800..=11_400).contains(&p.mineral_yield_bp));
            assert!((8_800..=11_400).contains(&p.energy_yield_bp));
        }
        assert!(landforms.len() >= 3, "expected varied landforms, got {landforms:?}");
        assert!(climates.len() >= 3, "expected varied climates, got {climates:?}");
        assert!(terrains.len() >= 5, "expected varied regional terrains, got {terrains:?}");
    }

    #[test]
    fn uninhabitable_classes_stay_consistent() {
        let gas = generate_planet_surface("test827aa7", "pl_gas", "gas_giant", false);
        assert_eq!(gas.landform, LandformArch::GasBands);
        assert_eq!(gas.climate, ClimateZone::GasStorm);
        assert_eq!(gas.habitability_bp, 0);
        assert!(gas.regions.iter().all(|r| r.terrain == SurfaceTerrainKind::GasVortex));

        let molten = generate_planet_surface("test827aa7", "pl_lava", "molten", false);
        assert_eq!(molten.landform, LandformArch::MagmaCrust);
        assert_eq!(molten.climate, ClimateZone::VolcanicTorrid);
        assert_eq!(molten.habitability_bp, 0);
        assert!(molten.mean_temp_deci_c >= 1_800);
    }

    #[test]
    fn planet_surface_hot_reload_override_changes_climate_and_yield_damping() {
        let base = generate_planet_surface("hot_surface_seed", "pl_7", "tropical", true);
        let mut custom = (*CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_planet_surface_hot_reload".to_string();
        if let Some(cd) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/planet_surface/classification_and_damping")
            .and_then(|v| v.as_object_mut())
        {
            cd.insert("max_yield_bp".to_string(), serde_json::json!(12500));
            cd.insert("damp_num".to_string(), serde_json::json!(100));
        }
        if let Some(rf) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/planet_surface/terrain_base_mods_bp/rainforest")
            .and_then(|v| v.as_object_mut())
        {
            rf.insert("agri_bp".to_string(), serde_json::json!(13000));
        }
        let custom_arc = Arc::new(custom);
        assert_eq!(
            SurfaceTerrainKind::Rainforest
                .base_mods_bp_with_data(&custom_arc)
                .0,
            13_000
        );
        let modded =
            generate_planet_surface_with_data(&custom_arc, "hot_surface_seed", "pl_7", "tropical", true);
        assert!(modded.agri_yield_bp > base.agri_yield_bp);
    }
}
