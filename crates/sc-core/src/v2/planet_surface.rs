//! Deterministic pure-integer planetary tectonic, climate, and surface-biome generator.
//!
//! Architectural invariants:
//! - 100% pure-integer (`u64`/`i64`/`i32`/`u16`/`i16`) arithmetic: zero floating-point
//!   nondeterminism across CPU architectures or operating systems.
//! - Uses a dedicated local seed `fnv1a64("surface:{map_seed}:{planet_id}:{planet_class}")`,
//!   so generating surface profiles NEVER perturbs galaxy generation's main RNG stream and
//!   never reads `world.rng_secret`.
//! - Old saves without persisted `surface` reconstruct the exact same `PlanetSurfaceProfile`
//!   deterministically on the fly.

use serde::{Deserialize, Serialize};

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

    /// Regional economic multipliers in basis points (10000 = 1.00x):
    /// `(agri_mod_bp, urban_mod_bp, mineral_mod_bp, energy_mod_bp)`.
    pub fn base_mods_bp(self) -> (u16, u16, u16, u16) {
        match self {
            Self::FertilePlains => (12_200, 11_600, 9_000, 10_200),
            Self::TemperateForest => (11_200, 10_600, 9_600, 9_800),
            Self::Rainforest => (11_600, 9_400, 9_200, 10_000),
            Self::CoastalShelf => (10_800, 12_000, 9_400, 10_600),
            Self::SavannaGrass => (10_200, 10_400, 10_200, 11_200),
            Self::AridDesert => (7_400, 8_600, 11_800, 12_400),
            Self::HighlandMesa => (8_600, 9_400, 12_200, 11_000),
            Self::AlpineMountains => (7_200, 8_200, 13_000, 10_800),
            Self::FrozenTundra => (7_800, 8_400, 11_400, 9_600),
            Self::GlacialIce => (6_200, 7_400, 10_600, 9_200),
            Self::DeepOcean => (9_600, 8_800, 9_200, 10_800),
            Self::VolcanicRift => (6_400, 7_200, 13_400, 13_000),
            Self::BarrenCrater => (6_000, 7_000, 12_600, 11_400),
            Self::GasVortex => (6_000, 6_800, 8_600, 12_600),
        }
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

/// 12 equal-area Fibonacci-sphere region seeds in milli-radians `(lat_mrad, lon_mrad)`.
/// Matches the exact 12-region spherical lattice used by the 3D globe district overlay.
const FIB12_SEEDS_MRAD: [(i32, i32); 12] = [
    (1160, -3142),
    (848, -742),
    (621, 1658),
    (430, -2225),
    (253, 175),
    (83, 2575),
    (-83, -1308),
    (-253, 1092),
    (-430, -2791),
    (-621, -392),
    (-848, 2008),
    (-1160, -1875),
];

const REGION_DIRECTIONS: [&str; 12] = [
    "北极圈", "北纬高地", "北溟", "西陆", "中纬", "东渊",
    "赤道西", "赤道东", "南溟", "南陆", "南纬高地", "南极圈",
];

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
    fn range_u16(&mut self, lo: u16, hi: u16) -> u16 {
        if hi <= lo {
            return lo;
        }
        let span = u64::from(hi - lo) + 1;
        lo + (self.next_u64() % span) as u16
    }
    fn range_i16(&mut self, lo: i16, hi: i16) -> i16 {
        if hi <= lo {
            return lo;
        }
        let span = (i64::from(hi) - i64::from(lo) + 1) as u64;
        (i64::from(lo) + (self.next_u64() % span) as i64) as i16
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next_u64() as usize) % items.len()]
    }
    fn chance_bp(&mut self, bp: u16) -> bool {
        (self.next_u64() % 10_000) < u64::from(bp)
    }
}

fn clamp_u16(v: i32, lo: u16, hi: u16) -> u16 {
    v.clamp(i32::from(lo), i32::from(hi)) as u16
}

fn clamp_i16(v: i32, lo: i16, hi: i16) -> i16 {
    v.clamp(i32::from(lo), i32::from(hi)) as i16
}

fn classify_region_terrain(
    planet_class: &str,
    elevation_bp: u16,
    sea_level_bp: u16,
    temp_deci_c: i16,
    moisture_bp: u16,
    vulcanism_bp: u16,
) -> SurfaceTerrainKind {
    match planet_class {
        "gas_giant" => return SurfaceTerrainKind::GasVortex,
        "molten" => {
            return if elevation_bp < 4_600 || vulcanism_bp >= 8_200 {
                SurfaceTerrainKind::VolcanicRift
            } else {
                SurfaceTerrainKind::HighlandMesa
            };
        }
        "barren" | "asteroid" => {
            return if elevation_bp >= 7_200 {
                SurfaceTerrainKind::AlpineMountains
            } else if elevation_bp >= 5_000 {
                SurfaceTerrainKind::HighlandMesa
            } else {
                SurfaceTerrainKind::BarrenCrater
            };
        }
        "toxic" => {
            return if elevation_bp >= 7_000 {
                SurfaceTerrainKind::AlpineMountains
            } else if elevation_bp < 3_600 {
                SurfaceTerrainKind::VolcanicRift
            } else {
                SurfaceTerrainKind::HighlandMesa
            };
        }
        _ => {}
    }

    if sea_level_bp > 0 && elevation_bp < sea_level_bp {
        if temp_deci_c <= -140 {
            return SurfaceTerrainKind::GlacialIce;
        }
        let depth = sea_level_bp.saturating_sub(elevation_bp);
        return if depth <= 1_450 {
            SurfaceTerrainKind::CoastalShelf
        } else {
            SurfaceTerrainKind::DeepOcean
        };
    }

    let above_sea = elevation_bp.saturating_sub(sea_level_bp);
    if above_sea >= 3_700 || elevation_bp >= 8_400 {
        return if temp_deci_c <= -120 {
            SurfaceTerrainKind::GlacialIce
        } else {
            SurfaceTerrainKind::AlpineMountains
        };
    }
    if above_sea >= 2_550 || elevation_bp >= 7_300 {
        return if temp_deci_c <= -130 {
            SurfaceTerrainKind::FrozenTundra
        } else {
            SurfaceTerrainKind::HighlandMesa
        };
    }

    if temp_deci_c <= -130 {
        SurfaceTerrainKind::GlacialIce
    } else if temp_deci_c <= 20 {
        if moisture_bp >= 5_800 && temp_deci_c >= -30 {
            SurfaceTerrainKind::TemperateForest
        } else {
            SurfaceTerrainKind::FrozenTundra
        }
    } else if temp_deci_c <= 195 {
        if moisture_bp < 2_600 {
            SurfaceTerrainKind::AridDesert
        } else if moisture_bp < 4_600 {
            SurfaceTerrainKind::SavannaGrass
        } else if moisture_bp < 6_700 {
            SurfaceTerrainKind::FertilePlains
        } else {
            SurfaceTerrainKind::TemperateForest
        }
    } else {
        // Warm / Tropical belt (> 19.5 °C)
        if moisture_bp < 2_700 {
            SurfaceTerrainKind::AridDesert
        } else if moisture_bp < 5_200 {
            SurfaceTerrainKind::SavannaGrass
        } else if moisture_bp < 7_100 {
            SurfaceTerrainKind::FertilePlains
        } else {
            SurfaceTerrainKind::Rainforest
        }
    }
}

/// Deterministically generate a planet's authoritative tectonic, climate, and regional terrain profile.
pub fn generate_planet_surface(
    map_seed: &str,
    planet_id: &str,
    planet_class: &str,
    habitable: bool,
) -> PlanetSurfaceProfile {
    let cls = planet_class.trim().to_ascii_lowercase();
    let seed_key = format!("surface:v1:{map_seed}:{planet_id}:{cls}");
    let terrain_seed = fnv1a64(seed_key.as_bytes());
    let mut rng = SplitMix64::new(terrain_seed);

    let (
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
    ) = match cls.as_str() {
        "continental" => {
            let lf = *rng.pick(&[
                LandformArch::Continents,
                LandformArch::TwinContinents,
                LandformArch::Pangaea,
                LandformArch::Archipelago,
                LandformArch::InlandSea,
            ]);
            let cl = *rng.pick(&[
                ClimateZone::TemperateHumid,
                ClimateZone::OceanicMild,
                ClimateZone::TropicalLush,
                ClimateZone::SavannaWarm,
                ClimateZone::BorealCold,
            ]);
            let (t_lo, t_hi, m_lo, m_hi) = match cl {
                ClimateZone::TropicalLush => (175, 240, 6_200, 8_400),
                ClimateZone::OceanicMild => (115, 185, 6_000, 8_000),
                ClimateZone::SavannaWarm => (155, 225, 3_600, 5_600),
                ClimateZone::BorealCold => (45, 115, 4_400, 6_600),
                _ => (100, 175, 4_800, 7_200),
            };
            let temp = rng.range_i16(t_lo, t_hi);
            let moist = rng.range_u16(m_lo, m_hi);
            let sea = match lf {
                LandformArch::Archipelago => rng.range_u16(5_800, 7_100),
                LandformArch::Pangaea => rng.range_u16(4_200, 5_400),
                LandformArch::InlandSea => rng.range_u16(4_600, 5_900),
                _ => rng.range_u16(4_800, 6_400),
            };
            let clouds = clamp_u16(i32::from(moist) * 72 / 100 + i32::from(rng.range_i16(-600, 700)), 2_200, 7_200);
            let ice = clamp_u16((230 - i32::from(temp)) * 18 + i32::from(rng.range_i16(-300, 400)), 500, 4_200);
            (
                lf,
                cl,
                rng.range_u16(8, 14) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(60, 310),
                rng.range_u16(2_800, 6_600),
                rng.chance_bp(700),
            )
        }
        "ocean" => {
            let lf = *rng.pick(&[
                LandformArch::Archipelago,
                LandformArch::InlandSea,
                LandformArch::TwinContinents,
            ]);
            let cl = *rng.pick(&[
                ClimateZone::OceanicMild,
                ClimateZone::TropicalLush,
                ClimateZone::TemperateHumid,
            ]);
            let temp = match cl {
                ClimateZone::TropicalLush => rng.range_i16(185, 255),
                ClimateZone::TemperateHumid => rng.range_i16(105, 175),
                _ => rng.range_i16(125, 200),
            };
            let moist = rng.range_u16(7_200, 9_400);
            let sea = rng.range_u16(7_100, 8_700);
            let clouds = rng.range_u16(4_400, 7_600);
            let ice = clamp_u16((230 - i32::from(temp)) * 16, 400, 3_600);
            (
                lf,
                cl,
                rng.range_u16(8, 13) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(50, 290),
                rng.range_u16(3_200, 7_000),
                rng.chance_bp(900),
            )
        }
        "tropical" | "gaia" => {
            let lf = *rng.pick(&[
                LandformArch::Continents,
                LandformArch::Archipelago,
                LandformArch::TwinContinents,
            ]);
            let temp = rng.range_i16(185, 265);
            let moist = rng.range_u16(6_800, 9_200);
            let sea = rng.range_u16(4_800, 6_600);
            let clouds = rng.range_u16(4_200, 7_400);
            let ice = rng.range_u16(300, 1_400);
            (
                lf,
                ClimateZone::TropicalLush,
                rng.range_u16(9, 14) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(40, 220),
                rng.range_u16(2_600, 5_800),
                rng.chance_bp(1_000),
            )
        }
        "savanna" => {
            let lf = *rng.pick(&[
                LandformArch::Continents,
                LandformArch::Pangaea,
                LandformArch::InlandSea,
            ]);
            let temp = rng.range_i16(185, 275);
            let moist = rng.range_u16(2_800, 4_900);
            let sea = rng.range_u16(2_400, 4_400);
            let clouds = rng.range_u16(1_800, 4_000);
            let ice = rng.range_u16(200, 1_200);
            (
                lf,
                ClimateZone::SavannaWarm,
                rng.range_u16(8, 13) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(80, 320),
                rng.range_u16(3_400, 6_500),
                rng.chance_bp(600),
            )
        }
        "arid" | "desert" => {
            let is_desert = cls == "desert";
            let lf = *rng.pick(&[
                LandformArch::RiftCanyons,
                LandformArch::Pangaea,
                LandformArch::InlandSea,
            ]);
            let cl = if is_desert {
                ClimateZone::ScorchingDesert
            } else {
                *rng.pick(&[ClimateZone::AridSteppe, ClimateZone::ScorchingDesert])
            };
            let temp = if is_desert {
                rng.range_i16(265, 395)
            } else {
                rng.range_i16(205, 330)
            };
            let moist = if is_desert {
                rng.range_u16(600, 1_900)
            } else {
                rng.range_u16(1_400, 3_100)
            };
            let sea = if is_desert {
                rng.range_u16(0, 1_100)
            } else {
                rng.range_u16(700, 2_500)
            };
            let clouds = rng.range_u16(600, 2_400);
            let ice = rng.range_u16(0, 700);
            (
                lf,
                cl,
                rng.range_u16(8, 13) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(90, 340),
                rng.range_u16(4_200, 7_600),
                rng.chance_bp(700),
            )
        }
        "tundra" | "arctic" | "frozen" => {
            let lf = match cls.as_str() {
                "frozen" => LandformArch::IceShell,
                "arctic" => *rng.pick(&[LandformArch::IceShell, LandformArch::Continents]),
                _ => *rng.pick(&[LandformArch::Continents, LandformArch::RiftCanyons, LandformArch::InlandSea]),
            };
            let cl = if cls == "tundra" {
                ClimateZone::BorealCold
            } else {
                ClimateZone::PolarFrigid
            };
            let temp = match cls.as_str() {
                "frozen" => rng.range_i16(-680, -240),
                "arctic" => rng.range_i16(-340, -90),
                _ => rng.range_i16(-120, 45),
            };
            let moist = rng.range_u16(2_600, 5_600);
            let sea = if cls == "frozen" {
                rng.range_u16(1_200, 3_800)
            } else {
                rng.range_u16(3_200, 5_500)
            };
            let clouds = rng.range_u16(1_800, 4_800);
            let ice = match cls.as_str() {
                "frozen" => rng.range_u16(7_600, 9_600),
                "arctic" => rng.range_u16(5_400, 8_000),
                _ => rng.range_u16(3_200, 5_600),
            };
            (
                lf,
                cl,
                rng.range_u16(8, 12) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(100, 380),
                rng.range_u16(2_800, 6_200),
                rng.chance_bp(1_600),
            )
        }
        "alpine" => {
            let lf = *rng.pick(&[LandformArch::RiftCanyons, LandformArch::Continents]);
            let temp = rng.range_i16(-40, 85);
            let moist = rng.range_u16(3_400, 5_800);
            let sea = rng.range_u16(2_400, 4_400);
            let clouds = rng.range_u16(2_600, 5_200);
            let ice = rng.range_u16(2_600, 4_800);
            (
                lf,
                ClimateZone::BorealCold,
                rng.range_u16(10, 14) as u8,
                sea,
                temp,
                moist,
                clouds,
                ice,
                rng.range_u16(80, 320),
                rng.range_u16(6_400, 9_200),
                rng.chance_bp(800),
            )
        }
        "molten" => (
            LandformArch::MagmaCrust,
            ClimateZone::VolcanicTorrid,
            rng.range_u16(10, 14) as u8,
            0,
            rng.range_i16(1_800, 4_200),
            0,
            rng.range_u16(1_600, 4_400),
            0,
            rng.range_u16(20, 260),
            rng.range_u16(8_000, 9_800),
            rng.chance_bp(500),
        ),
        "gas_giant" => (
            LandformArch::GasBands,
            ClimateZone::GasStorm,
            8,
            0,
            rng.range_i16(-1_450, -350),
            0,
            rng.range_u16(8_800, 10_000),
            0,
            rng.range_u16(30, 360),
            rng.range_u16(4_000, 8_500),
            rng.chance_bp(5_800),
        ),
        "toxic" => (
            *rng.pick(&[LandformArch::RiftCanyons, LandformArch::CrateredRock]),
            ClimateZone::ToxicHaze,
            rng.range_u16(8, 12) as u8,
            rng.range_u16(500, 2_800),
            rng.range_i16(450, 1_850),
            rng.range_u16(1_500, 4_500),
            rng.range_u16(6_500, 9_200),
            0,
            rng.range_u16(30, 300),
            rng.range_u16(5_200, 8_400),
            rng.chance_bp(800),
        ),
        _ => (
            *rng.pick(&[LandformArch::CrateredRock, LandformArch::RiftCanyons]),
            ClimateZone::BarrenVacuum,
            rng.range_u16(8, 11) as u8,
            0,
            rng.range_i16(-950, 250),
            0,
            0,
            0,
            rng.range_u16(10, 300),
            rng.range_u16(2_000, 5_500),
            rng.chance_bp(1_200),
        ),
    };

    // Build 12 deterministic spherical climate-terrain regions aligned with the 3D Fibonacci lattice.
    let mut regions = Vec::with_capacity(12);
    let mut sum_agri = 0i64;
    let mut sum_min = 0i64;
    let mut sum_en = 0i64;
    let mut sum_hab = 0i64;

    // Macro continent center longitude in mrad for Pangaea / TwinContinents shaping
    let macro_lon = rng.range_i16(-3140, 3140) as i32;

    for (idx, &(lat_mrad, lon_mrad)) in FIB12_SEEDS_MRAD.iter().enumerate() {
        let abs_lat_bp = ((lat_mrad.abs() * 10_000) / 1_571).clamp(0, 10_000);
        // Angular distance in longitude (wrapped to [0, 3142])
        let mut dlon = (lon_mrad - macro_lon).abs();
        if dlon > 3_142 {
            dlon = (6_283 - dlon).max(0);
        }
        let landform_bias: i32 = match landform {
            LandformArch::Pangaea => 1_800 - (dlon * 3_400 / 3_142),
            LandformArch::TwinContinents => {
                let d2 = (dlon - 1_571).abs();
                1_400 - (d2 * 2_600 / 1_571)
            }
            LandformArch::InlandSea => (abs_lat_bp - 4_500) / 3,
            LandformArch::Archipelago => -900 + i32::from(rng.range_i16(-1_400, 2_200)),
            LandformArch::RiftCanyons => 900 + i32::from(rng.range_i16(-2_000, 1_800)),
            _ => 0,
        };
        let tectonic_spike = if rng.chance_bp(vulcanism_bp / 2 + 800) {
            i32::from(rng.range_i16(900, 2_400))
        } else {
            0
        };
        let base_elev = i32::from(rng.range_u16(1_600, 8_200)) + landform_bias + tectonic_spike;
        let elevation_bp = clamp_u16(base_elev, 200, 9_800);

        // Temperature: latitude gradient (modulated by axial tilt) + altitude lapse rate
        let lat_drop = (abs_lat_bp * (220 + i32::from(axial_tilt_deci_deg) / 3)) / 10_000;
        let elev_above = i32::from(elevation_bp.saturating_sub(sea_level_bp));
        let lapse = (elev_above * 115) / 10_000;
        let temp_deci_c = clamp_i16(
            i32::from(mean_temp_deci_c) + 110 - lat_drop - lapse + i32::from(rng.range_i16(-35, 35)),
            -2_000,
            4_800,
        );

        // Moisture: base planet moisture + ITCZ rain + subtropical dry belt + mountain rain shadow
        let itcz_bonus = if abs_lat_bp < 2_400 { 900 } else { 0 };
        let sub_dry = if (2_600..=5_400).contains(&abs_lat_bp) { -850 } else { 0 };
        let rain_shadow = if elev_above > 2_800 { -700 } else if elevation_bp < sea_level_bp { 1_100 } else { 0 };
        let region_moisture_bp = if moisture_bp == 0 {
            0
        } else {
            clamp_u16(
                i32::from(moisture_bp) + itcz_bonus + sub_dry + rain_shadow + i32::from(rng.range_i16(-1_100, 1_100)),
                200,
                9_800,
            )
        };

        let terrain = classify_region_terrain(
            &cls,
            elevation_bp,
            sea_level_bp,
            temp_deci_c,
            region_moisture_bp,
            vulcanism_bp,
        );
        let (a_base, u_base, m_base, e_base) = terrain.base_mods_bp();
        let agri_mod_bp = clamp_u16(i32::from(a_base) + i32::from(rng.range_i16(-350, 350)), 5_500, 13_200);
        let urban_mod_bp = clamp_u16(i32::from(u_base) + i32::from(rng.range_i16(-350, 350)), 6_000, 13_000);
        let mineral_mod_bp = clamp_u16(i32::from(m_base) + i32::from(rng.range_i16(-350, 350)), 7_000, 14_000);
        let energy_mod_bp = clamp_u16(i32::from(e_base) + i32::from(rng.range_i16(-350, 350)), 7_500, 13_500);

        sum_agri += i64::from(agri_mod_bp);
        sum_min += i64::from(mineral_mod_bp);
        sum_en += i64::from(energy_mod_bp);

        let reg_hab = if !habitable {
            0i64
        } else {
            match terrain {
                SurfaceTerrainKind::FertilePlains
                | SurfaceTerrainKind::TemperateForest
                | SurfaceTerrainKind::CoastalShelf => 9_800,
                SurfaceTerrainKind::Rainforest | SurfaceTerrainKind::SavannaGrass => 8_800,
                SurfaceTerrainKind::HighlandMesa | SurfaceTerrainKind::DeepOcean => 7_600,
                SurfaceTerrainKind::AridDesert
                | SurfaceTerrainKind::FrozenTundra
                | SurfaceTerrainKind::AlpineMountains => 6_400,
                _ => 4_800,
            }
        };
        sum_hab += reg_hab;

        regions.push(SurfaceRegion {
            id: format!("reg_{:02}", idx + 1),
            name: format!("{}{}", REGION_DIRECTIONS[idx], terrain.zh_name()),
            terrain,
            seed_lat_mrad: lat_mrad,
            seed_lon_mrad: lon_mrad,
            elevation_bp,
            temp_deci_c,
            moisture_bp: region_moisture_bp,
            agri_mod_bp,
            urban_mod_bp,
            mineral_mod_bp,
        });
    }

    // Average across the 12 regions and damp mildly toward 10000 (1.0x) so terrain
    // creates meaningful comparative advantage without breaking multi-empire fairness parity.
    let damp_to_yield = |sum: i64| -> u16 {
        let avg = sum / 12;
        let damped = 10_000 + (avg - 10_000) * 65 / 100;
        damped.clamp(8_800, 11_400) as u16
    };
    let agri_yield_bp = damp_to_yield(sum_agri);
    let mineral_yield_bp = damp_to_yield(sum_min);
    let energy_yield_bp = damp_to_yield(sum_en);
    let habitability_bp = if habitable {
        (sum_hab / 12).clamp(3_500, 10_000) as u16
    } else {
        0
    };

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
}
