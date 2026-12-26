//! Multi-Branch Ground Warfare, Shipboard Boarding Combat Kernel, Biome/Environment Adaptability,
//! Non-Transitive Unit Counters & Augmented Super-Soldier Corps (`曜髓基因禁卫`).
//!
//! Hard Engineering Invariants (`06_final_design.md`):
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `Milli` / `bp`), ZERO `f32`/`f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`).
//! - 100% SFC Money Conservation (`0 mCr` External drift): all recruitment, upkeep, and gear costs
//!   transfer strictly between funded `Polity` / `Market` / `Households` accounts.
//! - 100% Natural-Person Conservation (`0 persons` drift):
//!   - Planet training & standing ground troops live in `PlanetPopPool::ground_training_persons`
//!     and `PlanetPopPool::ground_garrison_persons` (isolated from free `naval_reserve_persons`).
//!   - Every human unit slice tracks exact `(origin_planet, unit_kind, heads)` so casualties,
//!     `GenePaladin` washouts (`1,000 -> 100 elites + 900 returned to reserve`), embarkation,
//!     and boarding combat deduct from the EXACT origin planet with zero misattribution.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::force_transfer::OwnedGroundSlice;
use crate::v2::occupation::OrbitalStance;
use crate::v2::planet_surface::{ClimateZone, SurfaceTerrainKind};
use crate::v2::ship_cohorts::{
    apply_cohort_casualties_by_origin, embark_persons_to_ship, find_polity_for_origin_pool,
    ShipCohortRole,
};
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, FleetId, ItemKey, LocationId, OwnerId, PlanetId,
    PlanetNode, PolityId, Seat, SeatCommand, ShipId, SystemId, WorldV2, MILITARY_PERSON_QUANTUM,
    PERSONS_PER_POP,
};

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

// ============================= 1. Complete 19-Unit Catalog =============================

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum GroundUnitKind {
    // --- 7 Human Empire Branches ---
    #[default]
    LineInfantry,
    VoidBreacher,
    MechanizedArmor,
    SiegeArtillery,
    SubterraneanSapper,
    ExoHazmatRanger,
    GenePaladin,
    // --- 3 Ironfang Holds (铁牙孢子战帮) Signature Units ---
    IronfangMob,
    IronfangSlagLobber,
    IronfangJuggernaut,
    // --- 3 Starweave Court (织星古舟遗裔) Signature Units ---
    StarweaveBlade,
    StarweaveVoidStrand,
    StarweaveCrystalGuard,
    // --- 3 Silicant Concord (硅枢铸炉修会) Signature Units ---
    SilicantCyberGuard,
    SilicantAnvilWalker,
    SilicantSearAdept,
    // --- 3 Inversewake Covenant (裂隙熵蚀战团) Signature Units ---
    InverseHushZealot,
    InverseRiftStalker,
    InverseBoneGuard,
    // --- 2 Void Bio-Swarm (深空噬星虫潮) Living Immune Organisms (corridor-only, non-human) ---
    SwarmPhagocyteSwarm,
    SwarmAntibodyStalker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundUnitSpec {
    pub kind: GroundUnitKind,
    pub label_zh: &'static str,
    pub faction_tag: &'static str,
    pub is_human_recruitable: bool,
    /// Attack power per 100 heads (pure integer points; `LineInfantry = 10`).
    pub attack_per_100: i64,
    /// Defensive resilience per 100 heads (`LineInfantry = 10`).
    pub defense_per_100: i64,
    /// Planetary occupation & pacification control per 100 heads (`LineInfantry = 10`).
    pub control_per_100: i64,
    /// Combat frontage width consumed per 100 heads (`LineInfantry = 1`, `Armor = 2`, `GenePaladin = 4`).
    pub frontage_per_100: i64,
    /// Training duration in days for a recruitment batch (`0` for wild faction spawns).
    pub train_days: u32,
    /// Recruitment credit cost per batch (`1,000` manpower draft) in `mCr` (`1_000 = 1.0 Cr`).
    pub recruit_cost_mcr: i64,
    /// Monthly credit upkeep per `100` active heads in `mCr`.
    pub monthly_upkeep_mcr_per_100: i64,
    /// Whether this unit wears sealed pressure/hazmat/power armor in vacuum & toxic zones.
    pub vacuum_sealed: bool,
    /// Immune to Inversewake entropy morale shock (`GenePaladin` & cybernetic/construct units).
    pub entropy_immune: bool,
    /// Inflicts `-25%` entropy morale dread against non-immune enemy units.
    pub inflicts_entropy_dread: bool,
    /// Can deploy inside tight shipboard corridors (`MechanizedArmor` / `SiegeArtillery` / `AnvilWalker` = false!).
    pub corridor_deployable: bool,
    /// Equipment material BOM per recruitment batch: `(alloys, armor_plate, superconductors, rare_gas)` in whole units.
    pub batch_bom: (i64, i64, i64, i64),
    pub role_summary_zh: &'static str,
}

impl GroundUnitKind {
    pub const HUMAN_BRANCHES: [Self; 7] = [
        Self::LineInfantry,
        Self::VoidBreacher,
        Self::MechanizedArmor,
        Self::SiegeArtillery,
        Self::SubterraneanSapper,
        Self::ExoHazmatRanger,
        Self::GenePaladin,
    ];

    pub const ALL: [Self; 21] = [
        Self::LineInfantry,
        Self::VoidBreacher,
        Self::MechanizedArmor,
        Self::SiegeArtillery,
        Self::SubterraneanSapper,
        Self::ExoHazmatRanger,
        Self::GenePaladin,
        Self::IronfangMob,
        Self::IronfangSlagLobber,
        Self::IronfangJuggernaut,
        Self::StarweaveBlade,
        Self::StarweaveVoidStrand,
        Self::StarweaveCrystalGuard,
        Self::SilicantCyberGuard,
        Self::SilicantAnvilWalker,
        Self::SilicantSearAdept,
        Self::InverseHushZealot,
        Self::InverseRiftStalker,
        Self::InverseBoneGuard,
        Self::SwarmPhagocyteSwarm,
        Self::SwarmAntibodyStalker,
    ];

    #[inline]
    pub fn bit_mask(self) -> u32 {
        1u32 << (self as u32)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LineInfantry => "line_infantry",
            Self::VoidBreacher => "void_breacher",
            Self::MechanizedArmor => "mechanized_armor",
            Self::SiegeArtillery => "siege_artillery",
            Self::SubterraneanSapper => "subterranean_sapper",
            Self::ExoHazmatRanger => "exo_hazmat_ranger",
            Self::GenePaladin => "gene_paladin",
            Self::IronfangMob => "ironfang_mob",
            Self::IronfangSlagLobber => "ironfang_slag_lobber",
            Self::IronfangJuggernaut => "ironfang_juggernaut",
            Self::StarweaveBlade => "starweave_blade",
            Self::StarweaveVoidStrand => "starweave_void_strand",
            Self::StarweaveCrystalGuard => "starweave_crystal_guard",
            Self::SilicantCyberGuard => "silicant_cyber_guard",
            Self::SilicantAnvilWalker => "silicant_anvil_walker",
            Self::SilicantSearAdept => "silicant_sear_adept",
            Self::InverseHushZealot => "inverse_hush_zealot",
            Self::InverseRiftStalker => "inverse_rift_stalker",
            Self::InverseBoneGuard => "inverse_bone_guard",
            Self::SwarmPhagocyteSwarm => "swarm_phagocyte_swarm",
            Self::SwarmAntibodyStalker => "swarm_antibody_stalker",
        }
    }

    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        let clean = s.trim().to_ascii_lowercase();
        for k in Self::ALL {
            if k.as_str() == clean {
                return Ok(k);
            }
        }
        Err(CoreError::InvalidAction(format!("未知陆战/跳帮兵种: {s}")))
    }

    pub fn spec(self) -> GroundUnitSpec {
        match self {
            Self::LineInfantry => GroundUnitSpec {
                kind: self,
                label_zh: "驻界步军",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 10,
                defense_per_100: 10,
                control_per_100: 10,
                frontage_per_100: 1,
                train_days: 30,
                recruit_cost_mcr: 20_000, // 20 Cr / 1k
                monthly_upkeep_mcr_per_100: 200,
                vacuum_sealed: false,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (1, 0, 0, 0),
                role_summary_zh: "廉价占领与城市驻防骨干，真空/极端气候较脆，易被重装甲与基因禁卫碾压",
            },
            Self::VoidBreacher => GroundUnitSpec {
                kind: self,
                label_zh: "裂舱破壁突击队",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 16,
                defense_per_100: 12,
                control_per_100: 6,
                frontage_per_100: 1,
                train_days: 75,
                recruit_cost_mcr: 50_000, // 50 Cr / 1k
                monthly_upkeep_mcr_per_100: 450,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (2, 1, 0, 0),
                role_summary_zh: "全密封零重力跳帮与狭廊破壁专精（舰内 1.50×），贴身端炮兵强手",
            },
            Self::MechanizedArmor => GroundUnitSpec {
                kind: self,
                label_zh: "岩盾重装装甲团",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 24,
                defense_per_100: 28,
                control_per_100: 6,
                frontage_per_100: 2,
                train_days: 120,
                recruit_cost_mcr: 100_000, // 100 Cr / 1k crew
                monthly_upkeep_mcr_per_100: 950,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: false,
                batch_bom: (4, 3, 0, 0),
                role_summary_zh: "开阔平原冲锋霸主，强克步兵与暴露在开阔地的基因禁卫；不可入舰舱狭廊，怕重炮与工兵伏击",
            },
            Self::SiegeArtillery => GroundUnitSpec {
                kind: self,
                label_zh: "远震重炮兵团",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 30,
                defense_per_100: 7,
                control_per_100: 2,
                frontage_per_100: 2,
                train_days: 110,
                recruit_cost_mcr: 90_000, // 90 Cr / 1k crew
                monthly_upkeep_mcr_per_100: 800,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: false,
                batch_bom: (3, 1, 0, 2),
                role_summary_zh: "远程毁灭重装甲、地堡与开阔地精英方阵；自身极脆，遭突击队/游骑兵/暗影刃近身即崩",
            },
            Self::SubterraneanSapper => GroundUnitSpec {
                kind: self,
                label_zh: "穴城工兵旅",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 12,
                defense_per_100: 15,
                control_per_100: 8,
                frontage_per_100: 1,
                train_days: 85,
                recruit_cost_mcr: 42_000,
                monthly_upkeep_mcr_per_100: 400,
                vacuum_sealed: false,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (2, 1, 0, 0),
                role_summary_zh: "地下溶洞与坑道爆破专精（1.55×），巷战/地下伏击重装甲与巨型机甲利器",
            },
            Self::ExoHazmatRanger => GroundUnitSpec {
                kind: self,
                label_zh: "寂空极境游骑兵",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 14,
                defense_per_100: 13,
                control_per_100: 6,
                frontage_per_100: 1,
                train_days: 95,
                recruit_cost_mcr: 60_000,
                monthly_upkeep_mcr_per_100: 550,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (2, 1, 1, 0),
                role_summary_zh: "极寒/酷热火山/真空毒域全天候精锐（1.35–1.55×），专克重炮与野外伏击",
            },
            Self::GenePaladin => GroundUnitSpec {
                kind: self,
                label_zh: "曜髓基因禁卫",
                faction_tag: "human",
                is_human_recruitable: true,
                attack_per_100: 140,
                defense_per_100: 135,
                control_per_100: 3,
                frontage_per_100: 3,
                train_days: 540,
                recruit_cost_mcr: 65_000, // 65 Cr per 100 elites (from 1,000 candidates -> 100 elites + 900 back to reserve)
                monthly_upkeep_mcr_per_100: 4_200, // 4.2 Cr/mo per 100 elites
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (3, 2, 2, 1),
                role_summary_zh: "100人精锐小队（千人淬炼百人，余900回预备役）；狭廊跳帮与反熵蚀绝巅，但占领控地极低且开阔地会被等成本装甲+重炮齐射反杀",
            },
            // --- Wild: Ironfang Holds ---
            Self::IronfangMob => GroundUnitSpec {
                kind: self,
                label_zh: "铁牙裂颅潮",
                faction_tag: "ironfang_holds",
                is_human_recruitable: false,
                attack_per_100: 12,
                defense_per_100: 9,
                control_per_100: 5,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: false,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "废料孢子狂潮，舰舱白刃冲锋凶悍，畏极寒、失压真空与远程重炮洗地",
            },
            Self::IronfangSlagLobber => GroundUnitSpec {
                kind: self,
                label_zh: "熔屑轰击手",
                faction_tag: "ironfang_holds",
                is_human_recruitable: false,
                attack_per_100: 19,
                defense_per_100: 8,
                control_per_100: 3,
                frontage_per_100: 2,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: false,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "粗放高爆熔渣压制步军集群，遭快速突击兵切入即溃",
            },
            Self::IronfangJuggernaut => GroundUnitSpec {
                kind: self,
                label_zh: "拼甲巨躯兽",
                faction_tag: "ironfang_holds",
                is_human_recruitable: false,
                attack_per_100: 31,
                defense_per_100: 29,
                control_per_100: 4,
                frontage_per_100: 2,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: false,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "铆接厚钢外甲巨兽，破城与破门强横，怕远震重炮与穴城工兵爆破",
            },
            // --- Wild: Starweave Court ---
            Self::StarweaveBlade => GroundUnitSpec {
                kind: self,
                label_zh: "折光暗影刃",
                faction_tag: "starweave_court",
                is_human_recruitable: false,
                attack_per_100: 32,
                defense_per_100: 11,
                control_per_100: 3,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "高速光学隐匿刺客，秒杀重炮阵地与后排，身板极脆畏持续交叉火力",
            },
            Self::StarweaveVoidStrand => GroundUnitSpec {
                kind: self,
                label_zh: "悬丝真空潜队",
                faction_tag: "starweave_court",
                is_human_recruitable: false,
                attack_per_100: 28,
                defense_per_100: 15,
                control_per_100: 4,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "零重力失压舰舱夺舰专家，机动极高",
            },
            Self::StarweaveCrystalGuard => GroundUnitSpec {
                kind: self,
                label_zh: "星辉灵晶卫",
                faction_tag: "starweave_court",
                is_human_recruitable: false,
                attack_per_100: 40,
                defense_per_100: 42,
                control_per_100: 5,
                frontage_per_100: 2,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "古老晶核构装禁卫，极罕见且难补充，攻防极稳",
            },
            // --- Wild: Silicant Concord ---
            Self::SilicantCyberGuard => GroundUnitSpec {
                kind: self,
                label_zh: "炉誓义体军",
                faction_tag: "silicant_concord",
                is_human_recruitable: false,
                attack_per_100: 16,
                defense_per_100: 17,
                control_per_100: 8,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "全硅基义体步兵，100%免疫极寒/酷热火山/毒雾真空与熵蚀恐惧",
            },
            Self::SilicantAnvilWalker => GroundUnitSpec {
                kind: self,
                label_zh: "深砧步行炮座",
                faction_tag: "silicant_concord",
                is_human_recruitable: false,
                attack_per_100: 36,
                defense_per_100: 34,
                control_per_100: 4,
                frontage_per_100: 3,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: false,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "重型四足围城炮台，开阔与火山地表轰碎装甲与禁卫，无法入舰舱且怕地下工兵近身",
            },
            Self::SilicantSearAdept => GroundUnitSpec {
                kind: self,
                label_zh: "灼印机舱修士",
                faction_tag: "silicant_concord",
                is_human_recruitable: false,
                attack_per_100: 22,
                defense_per_100: 16,
                control_per_100: 5,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "擅长舰内动力舱破拆与工业据点攻防",
            },
            // --- Wild: Inversewake Covenant ---
            Self::InverseHushZealot => GroundUnitSpec {
                kind: self,
                label_zh: "噤声熵蚀信徒",
                faction_tag: "inversewake_covenant",
                is_human_recruitable: false,
                attack_per_100: 10,
                defense_per_100: 8,
                control_per_100: 4,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: false,
                entropy_immune: true,
                inflicts_entropy_dread: true,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "狂热亚空间信徒潮，对普通驻军施加 -25% 熵蚀恐惧士气冲击",
            },
            Self::InverseRiftStalker => GroundUnitSpec {
                kind: self,
                label_zh: "裂相暗潮猎手",
                faction_tag: "inversewake_covenant",
                is_human_recruitable: false,
                attack_per_100: 24,
                defense_per_100: 13,
                control_per_100: 4,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: true,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "都市与狭廊突袭猎手，制造恐慌并切杀炮兵",
            },
            Self::InverseBoneGuard => GroundUnitSpec {
                kind: self,
                label_zh: "逆骨重甲战卫",
                faction_tag: "inversewake_covenant",
                is_human_recruitable: false,
                attack_per_100: 54,
                defense_per_100: 42,
                control_per_100: 4,
                frontage_per_100: 3,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: true,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "亚空间畸变重甲冠军，舰舱与巷战极难啃，唯曜髓基因禁卫可凭纯净基因免疫恐惧并精准反杀",
            },
            // --- Void Bio-Swarm Living Immune Organisms (ship-interior only, non-human) ---
            Self::SwarmPhagocyteSwarm => GroundUnitSpec {
                kind: self,
                label_zh: "溶蚀白胞虫群",
                faction_tag: "void_swarm",
                is_human_recruitable: false,
                attack_per_100: 12,
                defense_per_100: 10,
                control_per_100: 0,
                frontage_per_100: 1,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "生物巨兽早期体液免疫群，沿胃囊与体腔蜂拥吞噬异物入侵者",
            },
            Self::SwarmAntibodyStalker => GroundUnitSpec {
                kind: self,
                label_zh: "骨刃抗体猎手",
                faction_tag: "void_swarm",
                is_human_recruitable: false,
                attack_per_100: 28,
                defense_per_100: 22,
                control_per_100: 0,
                frontage_per_100: 2,
                train_days: 0,
                recruit_cost_mcr: 0,
                monthly_upkeep_mcr_per_100: 0,
                vacuum_sealed: true,
                entropy_immune: true,
                inflicts_entropy_dread: false,
                corridor_deployable: true,
                batch_bom: (0, 0, 0, 0),
                role_summary_zh: "生物巨兽高危期沿搏动大动脉高速围猎携样特战队的特化免疫掠食兽",
            },
        }
    }
}

// ============================= 2. Six Theaters & Environment Matrix =============================

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum CombatTheater {
    ShipCorridorZeroG,
    #[default]
    UrbanMetropolis,
    OpenPlainsArid,
    ExtremeCold,
    ExtremeHeatVolcanic,
    SubterraneanCavern,
}

impl CombatTheater {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ShipCorridorZeroG => "ship_corridor_zero_g",
            Self::UrbanMetropolis => "urban_metropolis",
            Self::OpenPlainsArid => "open_plains_arid",
            Self::ExtremeCold => "extreme_cold",
            Self::ExtremeHeatVolcanic => "extreme_heat_volcanic",
            Self::SubterraneanCavern => "subterranean_cavern",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ShipCorridorZeroG => "舰内狭廊 / 零重力接舷",
            Self::UrbanMetropolis => "温带都市 / 蜂巢巷战",
            Self::OpenPlainsArid => "开阔平原 / 沙海装甲战",
            Self::ExtremeCold => "极寒冰原 / 冻土战区",
            Self::ExtremeHeatVolcanic => "酷热熔岩 / 火山裂谷",
            Self::SubterraneanCavern => "地下溶洞 / 坑道要塞",
        }
    }

    pub fn default_frontage_limit(self) -> i64 {
        match self {
            Self::ShipCorridorZeroG => 6,
            Self::UrbanMetropolis => 30,
            Self::OpenPlainsArid => 40,
            Self::ExtremeCold => 26,
            Self::ExtremeHeatVolcanic => 24,
            Self::SubterraneanCavern => 18,
        }
    }
}

/// Deterministically resolve `(CombatTheater, vacuum_toxic)` from a planet's real `planet_class` & `PlanetSurfaceProfile`.
pub fn resolve_planet_theater(planet: &PlanetNode) -> (CombatTheater, bool) {
    let cls = planet.planet_class.trim().to_ascii_lowercase();
    let vacuum_toxic = matches!(cls.as_str(), "barren" | "asteroid" | "gas_giant")
        || planet.surface.as_ref().is_some_and(|s| {
            matches!(
                s.climate,
                ClimateZone::ToxicHaze | ClimateZone::BarrenVacuum | ClimateZone::GasStorm
            )
        });

    let theater = match cls.as_str() {
        "tundra" | "frozen" => CombatTheater::ExtremeCold,
        "molten" => CombatTheater::ExtremeHeatVolcanic,
        "alpine" | "asteroid" | "barren" => CombatTheater::SubterraneanCavern,
        "arid" | "savanna" => {
            let volcanic_dom = planet.surface.as_ref().is_some_and(|s| {
                s.regions
                    .iter()
                    .filter(|r| r.terrain == SurfaceTerrainKind::VolcanicRift)
                    .count()
                    >= 3
            });
            if volcanic_dom {
                CombatTheater::ExtremeHeatVolcanic
            } else {
                CombatTheater::OpenPlainsArid
            }
        }
        _ => {
            if planet.population >= 1_500 {
                CombatTheater::UrbanMetropolis
            } else if planet.surface.as_ref().is_some_and(|s| {
                s.regions
                    .iter()
                    .filter(|r| {
                        matches!(
                            r.terrain,
                            SurfaceTerrainKind::GlacialIce | SurfaceTerrainKind::FrozenTundra
                        )
                    })
                    .count()
                    >= 6
            }) {
                CombatTheater::ExtremeCold
            } else {
                CombatTheater::UrbanMetropolis
            }
        }
    };
    (theater, vacuum_toxic)
}

/// Complete 19 × 6 pure-integer environment adaptability multiplier (`10_000 = 1.00x`, `0` = undeployable).
pub fn theater_adaptability_bp(unit: GroundUnitKind, theater: CombatTheater) -> i128 {
    use CombatTheater::*;
    use GroundUnitKind::*;
    match (unit, theater) {
        // 7 Human Branches
        (LineInfantry, ShipCorridorZeroG) => 7_500,
        (LineInfantry, UrbanMetropolis) => 11_500,
        (LineInfantry, OpenPlainsArid) => 10_000,
        (LineInfantry, ExtremeCold) => 6_800,
        (LineInfantry, ExtremeHeatVolcanic) => 6_500,
        (LineInfantry, SubterraneanCavern) => 8_500,

        (VoidBreacher, ShipCorridorZeroG) => 15_000,
        (VoidBreacher, UrbanMetropolis) => 11_000,
        (VoidBreacher, OpenPlainsArid) => 8_200,
        (VoidBreacher, ExtremeCold) => 8_800,
        (VoidBreacher, ExtremeHeatVolcanic) => 8_800,
        (VoidBreacher, SubterraneanCavern) => 12_500,

        (MechanizedArmor, ShipCorridorZeroG) => 0, // Cannot drive main battle tanks inside narrow ship corridors!
        (MechanizedArmor, UrbanMetropolis) => 10_500,
        (MechanizedArmor, OpenPlainsArid) => 14_000,
        (MechanizedArmor, ExtremeCold) => 8_500,
        (MechanizedArmor, ExtremeHeatVolcanic) => 8_500,
        (MechanizedArmor, SubterraneanCavern) => 4_500,

        (SiegeArtillery, ShipCorridorZeroG) => 0, // Cannot deploy siege howitzers inside ship decks!
        (SiegeArtillery, UrbanMetropolis) => 10_500,
        (SiegeArtillery, OpenPlainsArid) => 13_500,
        (SiegeArtillery, ExtremeCold) => 9_000,
        (SiegeArtillery, ExtremeHeatVolcanic) => 8_500,
        (SiegeArtillery, SubterraneanCavern) => 4_000,

        (SubterraneanSapper, ShipCorridorZeroG) => 11_500,
        (SubterraneanSapper, UrbanMetropolis) => 11_500,
        (SubterraneanSapper, OpenPlainsArid) => 8_000,
        (SubterraneanSapper, ExtremeCold) => 9_500,
        (SubterraneanSapper, ExtremeHeatVolcanic) => 9_500,
        (SubterraneanSapper, SubterraneanCavern) => 15_500,

        (ExoHazmatRanger, ShipCorridorZeroG) => 12_000,
        (ExoHazmatRanger, UrbanMetropolis) => 8_800,
        (ExoHazmatRanger, OpenPlainsArid) => 9_500,
        (ExoHazmatRanger, ExtremeCold) => 14_500,
        (ExoHazmatRanger, ExtremeHeatVolcanic) => 14_000,
        (ExoHazmatRanger, SubterraneanCavern) => 11_500,

        (GenePaladin, ShipCorridorZeroG) => 15_500,
        (GenePaladin, UrbanMetropolis) => 12_500,
        (GenePaladin, OpenPlainsArid) => 8_500, // Exposed in open terrain against long-range heavy fire!
        (GenePaladin, ExtremeCold) => 11_800,
        (GenePaladin, ExtremeHeatVolcanic) => 11_500,
        (GenePaladin, SubterraneanCavern) => 13_800,

        // Ironfang Holds (Scrap-Spore Marauders)
        (IronfangMob, ShipCorridorZeroG) => 13_000,
        (IronfangMob, UrbanMetropolis) => 11_000,
        (IronfangMob, OpenPlainsArid) => 10_500,
        (IronfangMob, ExtremeCold) => 6_500,
        (IronfangMob, ExtremeHeatVolcanic) => 10_500,
        (IronfangMob, SubterraneanCavern) => 12_000,

        (IronfangSlagLobber, ShipCorridorZeroG) => 9_500,
        (IronfangSlagLobber, UrbanMetropolis) => 11_500,
        (IronfangSlagLobber, OpenPlainsArid) => 11_500,
        (IronfangSlagLobber, ExtremeCold) => 7_500,
        (IronfangSlagLobber, ExtremeHeatVolcanic) => 12_000,
        (IronfangSlagLobber, SubterraneanCavern) => 9_000,

        (IronfangJuggernaut, ShipCorridorZeroG) => 11_500,
        (IronfangJuggernaut, UrbanMetropolis) => 12_000,
        (IronfangJuggernaut, OpenPlainsArid) => 11_000,
        (IronfangJuggernaut, ExtremeCold) => 8_000,
        (IronfangJuggernaut, ExtremeHeatVolcanic) => 11_000,
        (IronfangJuggernaut, SubterraneanCavern) => 10_500,

        // Starweave Court (Ancient Exiles)
        (StarweaveBlade, ShipCorridorZeroG) => 12_500,
        (StarweaveBlade, UrbanMetropolis) => 12_000,
        (StarweaveBlade, OpenPlainsArid) => 12_500,
        (StarweaveBlade, ExtremeCold) => 10_500,
        (StarweaveBlade, ExtremeHeatVolcanic) => 10_000,
        (StarweaveBlade, SubterraneanCavern) => 11_000,

        (StarweaveVoidStrand, ShipCorridorZeroG) => 15_500,
        (StarweaveVoidStrand, UrbanMetropolis) => 10_500,
        (StarweaveVoidStrand, OpenPlainsArid) => 9_500,
        (StarweaveVoidStrand, ExtremeCold) => 11_500,
        (StarweaveVoidStrand, ExtremeHeatVolcanic) => 11_000,
        (StarweaveVoidStrand, SubterraneanCavern) => 12_500,

        (StarweaveCrystalGuard, ShipCorridorZeroG) => 13_500,
        (StarweaveCrystalGuard, UrbanMetropolis) => 12_000,
        (StarweaveCrystalGuard, OpenPlainsArid) => 11_000,
        (StarweaveCrystalGuard, ExtremeCold) => 12_000,
        (StarweaveCrystalGuard, ExtremeHeatVolcanic) => 12_000,
        (StarweaveCrystalGuard, SubterraneanCavern) => 12_500,

        // Silicant Concord (Cybernetic Forge-Cult)
        (SilicantCyberGuard, ShipCorridorZeroG) => 12_000,
        (SilicantCyberGuard, UrbanMetropolis) => 10_500,
        (SilicantCyberGuard, OpenPlainsArid) => 10_500,
        (SilicantCyberGuard, ExtremeCold) => 13_500,
        (SilicantCyberGuard, ExtremeHeatVolcanic) => 14_500,
        (SilicantCyberGuard, SubterraneanCavern) => 12_500,

        (SilicantAnvilWalker, ShipCorridorZeroG) => 0, // Too massive for corridors!
        (SilicantAnvilWalker, UrbanMetropolis) => 11_000,
        (SilicantAnvilWalker, OpenPlainsArid) => 14_500,
        (SilicantAnvilWalker, ExtremeCold) => 12_500,
        (SilicantAnvilWalker, ExtremeHeatVolcanic) => 14_500,
        (SilicantAnvilWalker, SubterraneanCavern) => 5_000,

        (SilicantSearAdept, ShipCorridorZeroG) => 14_500,
        (SilicantSearAdept, UrbanMetropolis) => 11_000,
        (SilicantSearAdept, OpenPlainsArid) => 9_000,
        (SilicantSearAdept, ExtremeCold) => 12_500,
        (SilicantSearAdept, ExtremeHeatVolcanic) => 14_000,
        (SilicantSearAdept, SubterraneanCavern) => 13_500,

        // Inversewake Covenant (Entropy Cult)
        (InverseHushZealot, ShipCorridorZeroG) => 9_500,
        (InverseHushZealot, UrbanMetropolis) => 12_000,
        (InverseHushZealot, OpenPlainsArid) => 9_500,
        (InverseHushZealot, ExtremeCold) => 7_500,
        (InverseHushZealot, ExtremeHeatVolcanic) => 8_500,
        (InverseHushZealot, SubterraneanCavern) => 11_000,

        (InverseRiftStalker, ShipCorridorZeroG) => 13_500,
        (InverseRiftStalker, UrbanMetropolis) => 13_000,
        (InverseRiftStalker, OpenPlainsArid) => 9_500,
        (InverseRiftStalker, ExtremeCold) => 10_000,
        (InverseRiftStalker, ExtremeHeatVolcanic) => 10_500,
        (InverseRiftStalker, SubterraneanCavern) => 12_500,

        (InverseBoneGuard, ShipCorridorZeroG) => 14_000,
        (InverseBoneGuard, UrbanMetropolis) => 12_500,
        (InverseBoneGuard, OpenPlainsArid) => 9_500,
        (InverseBoneGuard, ExtremeCold) => 11_000,
        (InverseBoneGuard, ExtremeHeatVolcanic) => 11_500,
        (InverseBoneGuard, SubterraneanCavern) => 13_000,

        // Void Bio-Swarm Living Immune Organisms (adapted purely to organic interior cavities)
        (SwarmPhagocyteSwarm, ShipCorridorZeroG) => 12_000,
        (SwarmPhagocyteSwarm, _) => 6_000,
        (SwarmAntibodyStalker, ShipCorridorZeroG) => 14_500,
        (SwarmAntibodyStalker, _) => 7_000,
    }
}

/// Independent vacuum/toxic survival gate (`10_000` for sealed units; `3_500` emergency penalty for unsealed!).
pub fn vacuum_survival_bp(unit: GroundUnitKind, vacuum_toxic: bool) -> i128 {
    if !vacuum_toxic {
        return 10_000;
    }
    if unit.spec().vacuum_sealed {
        11_000 // Sealed suits gain edge in hostile airless zones
    } else {
        3_500 // Unsealed formations suffer brutal vacuum/toxic attrition & combat degradation
    }
}

/// Non-transitive Rock-Paper-Scissors unit counter multiplier (`10_000 = 1.00x`).
pub fn counter_mult_bp(att: GroundUnitKind, def: GroundUnitKind, theater: CombatTheater) -> i128 {
    use CombatTheater::*;
    use GroundUnitKind::*;
    let open_or_urban = matches!(theater, OpenPlainsArid | UrbanMetropolis | ExtremeHeatVolcanic | ExtremeCold);
    let close_or_cave = matches!(theater, ShipCorridorZeroG | SubterraneanCavern | UrbanMetropolis);

    match (att, def) {
        // Heavy Armor & Siege Walkers crush open-field infantry & exposed super-soldiers!
        (MechanizedArmor | SilicantAnvilWalker, GenePaladin) if open_or_urban => 21_500,
        (MechanizedArmor | SilicantAnvilWalker, LineInfantry | IronfangMob | InverseHushZealot) => 17_500,
        (MechanizedArmor, VoidBreacher) if theater == OpenPlainsArid => 14_500,

        // Siege Artillery obliterates heavy armor, juggernauts, walkers, AND open-field super-soldiers!
        (SiegeArtillery, MechanizedArmor | IronfangJuggernaut | SilicantAnvilWalker) => 19_000,
        (SiegeArtillery, GenePaladin | InverseBoneGuard | StarweaveCrystalGuard) if open_or_urban => 19_500,
        (SiegeArtillery | IronfangSlagLobber, LineInfantry | IronfangMob | InverseHushZealot) => 16_000,

        // Close-quarters breachers, hazmat rangers & shadow blades shred exposed artillery!
        (VoidBreacher | ExoHazmatRanger | StarweaveBlade | InverseRiftStalker, SiegeArtillery | IronfangSlagLobber) => 20_500,
        (VoidBreacher, LineInfantry | IronfangMob | InverseHushZealot) if close_or_cave => 14_000,

        // Subterranean Sappers ambush heavy armor & walkers in caves/cities!
        (SubterraneanSapper, MechanizedArmor | SilicantAnvilWalker | IronfangJuggernaut) if close_or_cave => 18_500,

        // GenePaladin dominates close infantry, breachers, mobs, and HARD-COUNTERS Entropy warbands!
        (GenePaladin, InverseBoneGuard | InverseRiftStalker | InverseHushZealot) => 19_000,
        (GenePaladin, LineInfantry | VoidBreacher | IronfangMob) if close_or_cave => 17_000,
        (GenePaladin, MechanizedArmor | SilicantAnvilWalker) if theater == OpenPlainsArid => 7_200,

        // Line Infantry holds steady attrition advantage vs lightly armored sappers/blades in open/urban
        (LineInfantry | SilicantCyberGuard, SubterraneanSapper | StarweaveBlade)
            if matches!(theater, OpenPlainsArid | UrbanMetropolis) =>
        {
            13_500
        }

        // Starweave VoidStrands & Silicant SearAdepts excel vs regular infantry in ship corridors
        (StarweaveVoidStrand | SilicantSearAdept, LineInfantry | IronfangMob)
            if theater == ShipCorridorZeroG =>
        {
            15_000
        }

        // Hazmat Rangers & Gene Paladins counter Void Bio-Swarm living immune organisms inside bio-leviathans
        (ExoHazmatRanger, SwarmPhagocyteSwarm) if theater == ShipCorridorZeroG => 16_500,
        (GenePaladin, SwarmPhagocyteSwarm | SwarmAntibodyStalker)
            if theater == ShipCorridorZeroG =>
        {
            17_000
        }
        (SwarmAntibodyStalker, LineInfantry | VoidBreacher | SubterraneanSapper)
            if theater == ShipCorridorZeroG =>
        {
            15_000
        }
        _ => 10_000,
    }
}

// ============================= 3. Doctrine, Slices & Persistent Book =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroundTrainingRigor {
    #[default]
    Standard,
    Hardened,
    Crucible,
}

impl GroundTrainingRigor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Hardened => "hardened",
            Self::Crucible => "crucible",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" => Ok(Self::Standard),
            "hardened" => Ok(Self::Hardened),
            "crucible" => Ok(Self::Crucible),
            _ => Err(CoreError::InvalidAction(format!("未知训练强度: {s}"))),
        }
    }
    pub fn combat_mult_bp(self) -> i128 {
        match self {
            Self::Standard => 10_000,
            Self::Hardened => 11_500,
            Self::Crucible => 13_000,
        }
    }
    pub fn time_and_cost_mult_bp(self) -> i128 {
        match self {
            Self::Standard => 10_000,
            Self::Hardened => 13_500,
            Self::Crucible => 17_500,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroundEnvKitFocus {
    #[default]
    Balanced,
    ZeroGBoarding,
    CryoThermal,
    SubterraneanSiege,
}

impl GroundEnvKitFocus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::ZeroGBoarding => "zero_g_boarding",
            Self::CryoThermal => "cryo_thermal",
            Self::SubterraneanSiege => "subterranean_siege",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "balanced" => Ok(Self::Balanced),
            "zero_g_boarding" => Ok(Self::ZeroGBoarding),
            "cryo_thermal" => Ok(Self::CryoThermal),
            "subterranean_siege" => Ok(Self::SubterraneanSiege),
            _ => Err(CoreError::InvalidAction(format!("未知环境装备倾向: {s}"))),
        }
    }
    pub fn theater_bonus_bp(self, theater: CombatTheater) -> i128 {
        match (self, theater) {
            (Self::Balanced, _) => 10_000,
            (Self::ZeroGBoarding, CombatTheater::ShipCorridorZeroG) => 12_000,
            (Self::CryoThermal, CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic) => 12_200,
            (Self::SubterraneanSiege, CombatTheater::SubterraneanCavern | CombatTheater::UrbanMetropolis) => 11_800,
            _ => 9_400,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PaladinGeneLineage {
    #[default]
    BoardingVanguard,
    RelicSlayer,
    IronBastion,
}

impl PaladinGeneLineage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BoardingVanguard => "boarding_vanguard",
            Self::RelicSlayer => "relic_slayer",
            Self::IronBastion => "iron_bastion",
        }
    }
    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "boarding_vanguard" => Ok(Self::BoardingVanguard),
            "relic_slayer" => Ok(Self::RelicSlayer),
            "iron_bastion" => Ok(Self::IronBastion),
            _ => Err(CoreError::InvalidAction(format!("未知禁卫基因谱系: {s}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GroundDoctrineConfig {
    pub training_rigor: GroundTrainingRigor,
    pub env_kit: GroundEnvKitFocus,
    pub paladin_lineage: PaladinGeneLineage,
}

/// Exact origin-conserved unit headcount slice (ZERO cross-planet casualty misattribution!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundUnitSlice {
    pub origin_planet: PlanetId,
    pub unit_kind: GroundUnitKind,
    pub heads: i64,
}

fn normalize_slices(slices: &mut Vec<GroundUnitSlice>) {
    slices.retain(|s| s.heads > 0);
    slices.sort_by(|a, b| {
        a.origin_planet
            .cmp(&b.origin_planet)
            .then_with(|| a.unit_kind.cmp(&b.unit_kind))
    });
    let mut merged: Vec<GroundUnitSlice> = Vec::with_capacity(slices.len());
    for s in slices.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.origin_planet == s.origin_planet && last.unit_kind == s.unit_kind {
                last.heads = last.heads.saturating_add(s.heads);
                continue;
            }
        }
        merged.push(s);
    }
    *slices = merged;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundTrainingOrder {
    pub id: String,
    pub polity_id: PolityId,
    pub planet_id: PlanetId,
    pub unit_kind: GroundUnitKind,
    /// Manpower currently reserved in `PlanetPopPool::ground_training_persons`.
    pub reserved_persons: i64,
    /// Active soldiers produced upon graduation (for `GenePaladin`: `reserved_persons / 10`; remainder returns to `naval_reserve_persons`!).
    pub output_heads: i64,
    pub days_left: u32,
    pub total_days: u32,
    /// Doctrine snapshot frozen at order creation (prevents graduation-day switch exploit!).
    pub locked_doctrine: GroundDoctrineConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlanetGroundForces {
    pub planet_id: PlanetId,
    pub garrison_slices: Vec<GroundUnitSlice>,
    pub training_queue: Vec<GroundTrainingOrder>,
    /// Fortification level (`0..=5`, grows with planetary infrastructure & bunker focus).
    pub fort_level: u8,
    /// Current surface controller if occupied by a conquering ground army (`None` = owned by `planet.owner_polity`).
    #[serde(default)]
    pub surface_controller: Option<PolityId>,
    /// Non-human garrison held by a Wild Faction occupier on a conquered human colony (keeps human `garrison_slices` & `PlanetPopPool` at 0 drift!).
    #[serde(default)]
    pub wild_occupier_garrison: BTreeMap<GroundUnitKind, i64>,
    /// Whether `GenePaladin` squads on this polity had full monthly bio-stabilizer supply (`true` = 100%, `false` = degraded).
    #[serde(default = "default_true_flag")]
    pub paladin_stabilizer_supplied: bool,
}

fn default_true_flag() -> bool {
    true
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum AiInvasionTaskStage {
    #[default]
    Recruit,
    Embark,
    Transit,
    SuppressOrbit,
    Land,
    Release,
}

/// Persistent event-driven AI planetary invasion / liberation / enclave-purge task (`06_final_design.md §3.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiInvasionTask {
    pub task_id: String,
    pub target_planet_id: PlanetId,
    pub target_system_id: SystemId,
    pub defender_polity: PolityId,
    #[serde(default)]
    pub assigned_fleet_id: Option<FleetId>,
    #[serde(default)]
    pub stage: AiInvasionTaskStage,
    #[serde(default)]
    pub created_day: u64,
    #[serde(default)]
    pub stage_started_day: u64,
    #[serde(default)]
    pub failed_attempts: u8,
    #[serde(default)]
    pub is_wild_crusade: bool,
    #[serde(default)]
    pub is_liberation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetaryGroundCampaign {
    pub campaign_id: String,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub attacker_polity: PolityId,
    pub attacker_fleet_id: FleetId,
    pub defender_polity: PolityId,
    pub theater: CombatTheater,
    pub vacuum_toxic: bool,
    pub started_day: u64,
    pub days_elapsed: u32,
    /// Whether this invasion targets a Wild Faction non-human enclave (`true` -> defender units live in `wild_factions`).
    pub target_is_wild_enclave: bool,
    /// Attacker's cumulative conquest progress (`0..=10_000 bp`; `10_000` = surface captured!).
    pub occupation_progress_bp: u32,
    /// Cumulative casualties (for chronicle & UI).
    pub attacker_casualties: i64,
    pub defender_casualties: i64,
    /// Per-branch sub-head casualty remainders (`unit_kind_str -> remainder`) for anti-split determinism.
    #[serde(default)]
    pub att_dmg_rem: BTreeMap<String, i64>,
    #[serde(default)]
    pub def_dmg_rem: BTreeMap<String, i64>,
    #[serde(default)]
    pub recent_notes: Vec<String>,
    /// Detached real human or non-human attacker slices (closes Codex B2: 1 fleet can NEVER double-invade 2 planets!).
    #[serde(default)]
    pub attacker_slices: Vec<OwnedGroundSlice>,
    #[serde(default)]
    pub is_wild_attacker: bool,
    #[serde(default)]
    pub is_domestic_uprising: bool,
    #[serde(default)]
    pub is_liberation: bool,
    /// True for campaigns created with atomic detached `attacker_slices` (legacy saves deserialize as `false`).
    #[serde(default)]
    pub uses_detached_slices: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GroundWarfareBook {
    pub doctrines: BTreeMap<PolityId, GroundDoctrineConfig>,
    pub planet_forces: BTreeMap<PlanetId, PlanetGroundForces>,
    /// Exact `(origin_planet, unit_kind)` slices embarked as `ShipCohortRole::Marine` on human ships.
    pub ship_ground_slices: BTreeMap<ShipId, Vec<GroundUnitSlice>>,
    /// Active planetary surface invasion campaigns keyed by `planet_id`.
    pub active_campaigns: BTreeMap<PlanetId, PlanetaryGroundCampaign>,
    /// Per-polity monthly `GenePaladin` stabilizer supply flag (`false` -> bio-augmentation throttled to 60%).
    #[serde(default)]
    pub paladin_supply_ok: BTreeMap<PolityId, bool>,
    #[serde(default)]
    pub completed_invasions_total: u32,
    /// Persistent AI `InvasionTask` state machine (up to 2 tasks per polity: war/liberation + wild enclave purge).
    #[serde(default)]
    pub ai_invasion_tasks: BTreeMap<PolityId, Vec<AiInvasionTask>>,
    // --- Non-gameable multi-seed telemetry counters ---
    #[serde(default)]
    pub human_landings_launched: u32,
    #[serde(default)]
    pub human_conquests_completed: u32,
    #[serde(default)]
    pub wild_landings_launched: u32,
    #[serde(default)]
    pub wild_conquests_completed: u32,
    #[serde(default)]
    pub liberations_completed: u32,
    #[serde(default)]
    pub enclave_purges_completed: u32,
    /// Bitmask over `GroundUnitKind` discriminant recording every branch that actively fought in ground combat.
    #[serde(default)]
    pub branches_fought_mask: u32,
}

// ============================= 4. Unified Pure-Integer Finite-Frontage Combat Resolver =============================

#[derive(Debug, Clone)]
pub struct FrontCombatInput {
    pub theater: CombatTheater,
    pub vacuum_toxic: bool,
    pub frontage_limit: i64,
    pub defender_fort_level: u8,
    pub attacker_units: BTreeMap<GroundUnitKind, i64>,
    pub defender_units: BTreeMap<GroundUnitKind, i64>,
    pub attacker_doctrine: GroundDoctrineConfig,
    pub defender_doctrine: GroundDoctrineConfig,
    pub attacker_paladin_supplied: bool,
    pub defender_paladin_supplied: bool,
    pub attacker_extra_mult_bp: i128,
    pub defender_extra_mult_bp: i128,
}

#[derive(Debug, Clone, Default)]
pub struct FrontRoundOutcome {
    pub attacker_engaged_power: i128,
    pub defender_engaged_power: i128,
    pub attacker_control_power: i128,
    pub defender_control_power: i128,
    pub attacker_losses: BTreeMap<GroundUnitKind, i64>,
    pub defender_losses: BTreeMap<GroundUnitKind, i64>,
    pub attacker_engaged_heads: i64,
    pub defender_engaged_heads: i64,
}

/// Allocate finite combat frontage (`frontage_limit * 100` integer units) deterministically across available
/// branches, prioritizing units with highest theater adaptability first!
fn allocate_frontage(
    units: &BTreeMap<GroundUnitKind, i64>,
    theater: CombatTheater,
    vacuum_toxic: bool,
    frontage_limit: i64,
) -> BTreeMap<GroundUnitKind, i64> {
    let mut budget = frontage_limit.max(1) * 100;
    let mut ranked: Vec<(i128, GroundUnitKind, i64)> = units
        .iter()
        .filter(|(_, &h)| h > 0)
        .filter_map(|(&k, &h)| {
            let adapt = theater_adaptability_bp(k, theater);
            if adapt <= 0 {
                return None; // Undeployable in this theater (e.g., tanks in ship corridors!)
            }
            let vac = vacuum_survival_bp(k, vacuum_toxic);
            let score = round_div_i128(adapt * vac, 10_000);
            Some((score, k, h))
        })
        .collect();
    // Highest adaptability first, then deterministic enum order
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut engaged: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for (_, k, heads) in ranked {
        if budget <= 0 {
            break;
        }
        let f_per_100 = k.spec().frontage_per_100.max(1);
        let max_heads_fit = budget / f_per_100;
        let take = heads.min(max_heads_fit.max(if budget >= f_per_100 { 1 } else { 0 }));
        if take > 0 {
            engaged.insert(k, take);
            budget = (budget - take * f_per_100).max(0);
        }
    }
    engaged
}

/// Resolve ONE simultaneous pure-integer combat round across finite frontage `W` with exact step-by-step
/// `/ 10_000` basis-point normalization and persistent integer remainder carry (`att_rem` / `def_rem`).
pub fn resolve_front_round(
    input: &FrontCombatInput,
    att_rem: &mut BTreeMap<String, i64>,
    def_rem: &mut BTreeMap<String, i64>,
) -> FrontRoundOutcome {
    let att_eng = allocate_frontage(
        &input.attacker_units,
        input.theater,
        input.vacuum_toxic,
        input.frontage_limit,
    );
    let def_eng = allocate_frontage(
        &input.defender_units,
        input.theater,
        input.vacuum_toxic,
        input.frontage_limit,
    );

    let att_has_dread = att_eng.keys().any(|k| k.spec().inflicts_entropy_dread);
    let def_has_dread = def_eng.keys().any(|k| k.spec().inflicts_entropy_dread);

    let side_power = |eng: &BTreeMap<GroundUnitKind, i64>,
                      enemy_eng: &BTreeMap<GroundUnitKind, i64>,
                      doc: &GroundDoctrineConfig,
                      paladin_ok: bool,
                      enemy_dread: bool,
                      extra_bp: i128,
                      is_defender: bool|
     -> (i128, i128, BTreeMap<GroundUnitKind, i128>) {
        let mut total_pow: i128 = 0;
        let mut total_ctrl: i128 = 0;
        let mut incoming_raw: BTreeMap<GroundUnitKind, i128> = BTreeMap::new();

        let enemy_weight_sum: i128 = enemy_eng
            .iter()
            .map(|(ek, &eh)| (eh as i128) * (ek.spec().frontage_per_100.max(1) as i128))
            .sum::<i128>()
            .max(1);

        let fort_mult_bp: i128 = if is_defender {
            10_000 + (input.defender_fort_level.min(5) as i128) * 1_200
        } else {
            10_000
        };

        for (&k, &heads) in eng {
            let sp = k.spec();
            let adapt_bp = theater_adaptability_bp(k, input.theater);
            let vac_bp = vacuum_survival_bp(k, input.vacuum_toxic);
            let rigor_bp = if sp.is_human_recruitable {
                doc.training_rigor.combat_mult_bp()
            } else {
                10_000
            };
            let kit_bp = if sp.is_human_recruitable {
                doc.env_kit.theater_bonus_bp(input.theater)
            } else {
                10_000
            };
            let paladin_bp: i128 = if k == GroundUnitKind::GenePaladin {
                let supply_m = if paladin_ok { 10_000 } else { 6_000 };
                let lin_m = match (doc.paladin_lineage, input.theater, is_defender) {
                    (PaladinGeneLineage::BoardingVanguard, CombatTheater::ShipCorridorZeroG, _) => 12_200,
                    (PaladinGeneLineage::IronBastion, _, true) => 12_200,
                    (PaladinGeneLineage::RelicSlayer, _, _) if enemy_eng.keys().any(|ek| !ek.spec().is_human_recruitable) => 12_000,
                    _ => 10_000,
                };
                round_div_i128(supply_m * lin_m, 10_000)
            } else {
                10_000
            };
            let dread_bp: i128 = if enemy_dread && !sp.entropy_immune {
                7_500 // -25% entropy morale shock!
            } else {
                10_000
            };

            // Step-by-step integer `/ 10_000` scaling (ZERO dimension explosion!)
            let mut unit_pow: i128 = (heads as i128) * (sp.attack_per_100 as i128);
            unit_pow = round_div_i128(unit_pow * adapt_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * vac_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * rigor_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * kit_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * paladin_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * dread_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * fort_mult_bp, 10_000);
            unit_pow = round_div_i128(unit_pow * extra_bp.clamp(2_000, 30_000), 10_000);

            total_pow = total_pow.saturating_add(unit_pow);
            total_ctrl = total_ctrl.saturating_add((heads as i128) * (sp.control_per_100 as i128));

            // Distribute finite firepower across enemy engaged branches by frontage share, applying exact counter edge!
            for (&ek, &eh) in enemy_eng {
                let share = (eh as i128) * (ek.spec().frontage_per_100.max(1) as i128);
                let allocated = round_div_i128(unit_pow * share, enemy_weight_sum);
                let ctr = counter_mult_bp(k, ek, input.theater);
                let eff = round_div_i128(allocated * ctr, 10_000);
                *incoming_raw.entry(ek).or_insert(0) += eff;
            }
        }
        (total_pow, total_ctrl, incoming_raw)
    };

    let (att_pow, att_ctrl, dmg_to_def) = side_power(
        &att_eng,
        &def_eng,
        &input.attacker_doctrine,
        input.attacker_paladin_supplied,
        def_has_dread,
        input.attacker_extra_mult_bp,
        false,
    );
    let (def_pow, def_ctrl, dmg_to_att) = side_power(
        &def_eng,
        &att_eng,
        &input.defender_doctrine,
        input.defender_paladin_supplied,
        att_has_dread,
        input.defender_extra_mult_bp,
        true,
    );

    let compute_losses = |eng: &BTreeMap<GroundUnitKind, i64>,
                          dmg: &BTreeMap<GroundUnitKind, i128>,
                          rem_map: &mut BTreeMap<String, i64>,
                          fort_bonus_bp: i128|
     -> BTreeMap<GroundUnitKind, i64> {
        let mut losses = BTreeMap::new();
        for (&k, &heads) in eng {
            let raw = dmg.get(&k).copied().unwrap_or(0);
            if raw <= 0 || heads <= 0 {
                continue;
            }
            // Calibrated daily lethality denominator: `Defense * 18` (~5–12% daily loss in peer engagement).
            // Unsealed formations in vacuum/toxic zones also lose physical armor survivability (`vac_def_bp`)!
            let vac_def_bp = vacuum_survival_bp(k, input.vacuum_toxic).min(10_000);
            let def_after_vac = round_div_i128((k.spec().defense_per_100 as i128) * vac_def_bp, 10_000);
            let def_stat = round_div_i128(def_after_vac * fort_bonus_bp, 10_000).max(3);
            let denom = def_stat * 18;
            let key = k.as_str().to_string();
            let prev_rem = rem_map.get(&key).copied().unwrap_or(0).clamp(0, denom as i64 - 1) as i128;
            let total = raw + prev_rem;
            let dead = (total / denom).clamp(0, heads as i128) as i64;
            let next_rem = (total % denom) as i64;
            rem_map.insert(key, next_rem);
            if dead > 0 {
                losses.insert(k, dead);
            }
        }
        losses
    };

    let def_fort_bp = 10_000 + (input.defender_fort_level.min(5) as i128) * 1_000;
    let defender_losses = compute_losses(&def_eng, &dmg_to_def, def_rem, def_fort_bp);
    let attacker_losses = compute_losses(&att_eng, &dmg_to_att, att_rem, 10_000);

    FrontRoundOutcome {
        attacker_engaged_power: att_pow,
        defender_engaged_power: def_pow,
        attacker_control_power: att_ctrl,
        defender_control_power: def_ctrl,
        attacker_losses,
        defender_losses,
        attacker_engaged_heads: att_eng.values().sum(),
        defender_engaged_heads: def_eng.values().sum(),
    }
}

// ============================= 5. Shipboard Boarding Bridge (Zero Multi-Cell Duplication!) =============================

/// Ensure `ship_ground_slices[ship_id]` matches every `(origin_planet)` total of `ShipCohortRole::Marine`
/// aboard `ship_id` (seamless legacy save migration: untagged Marines become `VoidBreacher` on Capitals / `LineInfantry` on Small).
pub fn reconcile_ship_ground_slices(world: &mut WorldV2, ship_id: &str) {
    let mut marine_by_origin: BTreeMap<PlanetId, i64> = BTreeMap::new();
    if let Some(cohorts) = world.assets.ship_cohorts.get(ship_id) {
        for c in cohorts {
            if c.role == ShipCohortRole::Marine && c.persons > 0 {
                *marine_by_origin.entry(c.origin_planet.clone()).or_insert(0) += c.persons;
            }
        }
    }
    if marine_by_origin.is_empty() {
        world.governance.ground_warfare.ship_ground_slices.remove(ship_id);
        return;
    }

    let default_kind = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| {
            if s.specs.hull_class.is_capital() {
                GroundUnitKind::VoidBreacher
            } else {
                GroundUnitKind::LineInfantry
            }
        })
        .unwrap_or(GroundUnitKind::LineInfantry);

    let slices = world
        .governance
        .ground_warfare
        .ship_ground_slices
        .entry(ship_id.to_string())
        .or_default();
    normalize_slices(slices);

    // Reconcile per origin_planet independently so origin attribution NEVER drifts!
    let mut reconciled: Vec<GroundUnitSlice> = Vec::new();
    for (origin, target_heads) in marine_by_origin {
        let mut orig_slices: Vec<GroundUnitSlice> = slices
            .iter()
            .filter(|s| s.origin_planet == origin && s.heads > 0)
            .cloned()
            .collect();
        let cur_sum: i64 = orig_slices.iter().map(|s| s.heads).sum();
        if cur_sum < target_heads {
            orig_slices.push(GroundUnitSlice {
                origin_planet: origin.clone(),
                unit_kind: default_kind,
                heads: target_heads - cur_sum,
            });
        } else if cur_sum > target_heads {
            let mut excess = cur_sum - target_heads;
            for sl in orig_slices.iter_mut().rev() {
                if excess <= 0 {
                    break;
                }
                let cut = sl.heads.min(excess);
                sl.heads -= cut;
                excess -= cut;
            }
        }
        reconciled.extend(orig_slices.into_iter().filter(|s| s.heads > 0));
    }
    normalize_slices(&mut reconciled);
    *slices = reconciled;
}

/// Aggregate branch counts across a list of ships (for boarding & planetary invasion).
pub fn aggregate_fleet_ground_units(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
) -> BTreeMap<GroundUnitKind, i64> {
    let mut totals: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for sid in ship_ids {
        reconcile_ship_ground_slices(world, sid);
        if let Some(slices) = world.governance.ground_warfare.ship_ground_slices.get(sid) {
            for sl in slices {
                if sl.heads > 0 {
                    *totals.entry(sl.unit_kind).or_insert(0) += sl.heads;
                }
            }
        }
    }
    totals
}

/// Evaluate boarding combat modifier `(att_power_mult_bp, def_power_mult_bp)` for `boarding_combat.rs`,
/// strictly dividing fleet units across `contested_cell_count` (fixing Codex M1 firepower duplication!).
pub fn evaluate_boarding_unit_multipliers(
    world: &mut WorldV2,
    attacker_polity: &str,
    attacker_ships: &[ShipId],
    defender_polity: &str,
    target_ship_id: &str,
    any_depressurized: bool,
    contested_cell_count: usize,
    avg_cell_frontage: i64,
) -> (i128, i128) {
    let att_total = aggregate_fleet_ground_units(world, attacker_ships);
    let def_total = aggregate_fleet_ground_units(world, &[target_ship_id.to_string()]);
    if att_total.is_empty() && def_total.is_empty() {
        return (10_000, 10_000);
    }

    let cells = (contested_cell_count.max(1)) as i64;
    let div_map = |m: &BTreeMap<GroundUnitKind, i64>| -> BTreeMap<GroundUnitKind, i64> {
        m.iter()
            .filter_map(|(&k, &v)| {
                let per_cell = (v / cells).max(if v > 0 { 1 } else { 0 });
                if per_cell > 0 { Some((k, per_cell)) } else { None }
            })
            .collect()
    };

    let att_per_cell = div_map(&att_total);
    let def_per_cell = div_map(&def_total);
    let att_heads: i64 = att_per_cell.values().sum::<i64>().max(1);
    let def_heads: i64 = def_per_cell.values().sum::<i64>().max(1);

    let att_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(attacker_polity)
        .cloned()
        .unwrap_or_default();
    let def_doc = world
        .governance
        .ground_warfare
        .doctrines
        .get(defender_polity)
        .cloned()
        .unwrap_or_default();
    let att_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(attacker_polity)
        .copied()
        .unwrap_or(true);
    let def_pal_ok = world
        .governance
        .ground_warfare
        .paladin_supply_ok
        .get(defender_polity)
        .copied()
        .unwrap_or(true);

    let mut dummy_a = BTreeMap::new();
    let mut dummy_d = BTreeMap::new();
    let res = resolve_front_round(
        &FrontCombatInput {
            theater: CombatTheater::ShipCorridorZeroG,
            vacuum_toxic: any_depressurized,
            frontage_limit: avg_cell_frontage.max(3),
            defender_fort_level: 0,
            attacker_units: att_per_cell,
            defender_units: def_per_cell,
            attacker_doctrine: att_doc,
            defender_doctrine: def_doc,
            attacker_paladin_supplied: att_pal_ok,
            defender_paladin_supplied: def_pal_ok,
            attacker_extra_mult_bp: 10_000,
            defender_extra_mult_bp: 10_000,
        },
        &mut dummy_a,
        &mut dummy_d,
    );

    // Baseline LineInfantry per-head power = 10 -> scale relative to generic Marine baseline!
    let att_mult = round_div_i128(res.attacker_engaged_power * 1_000, att_heads as i128).clamp(4_500, 32_000);
    let def_mult = if def_total.is_empty() {
        10_000
    } else {
        round_div_i128(res.defender_engaged_power * 1_000, def_heads as i128).clamp(4_500, 32_000)
    };
    (att_mult, def_mult)
}

// ============================= 6. Exact Origin-Conserved Casualty Helpers =============================

/// Deduct `dead` persons strictly from `PlanetPopPool::ground_garrison_persons` AND telescope `PlanetNode.population`!
/// Resolves each slice's exact `origin_planet` pool via `find_polity_for_origin_pool` so occupied/liberated
/// planets maintain `0 persons` drift across polity boundaries!
fn deduct_planet_garrison_casualties(
    world: &mut WorldV2,
    _polity_id: &str,
    planet_id: &str,
    losses_by_kind: &BTreeMap<GroundUnitKind, i64>,
) -> i64 {
    let mut total_dead: i64 = 0;
    let mut origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();

    if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(planet_id) {
        for (&kind, &loss) in losses_by_kind {
            let mut rem = loss;
            for sl in &mut pf.garrison_slices {
                if rem <= 0 {
                    break;
                }
                if sl.unit_kind == kind && sl.heads > 0 {
                    let take = sl.heads.min(rem);
                    sl.heads -= take;
                    rem -= take;
                    total_dead += take;
                    *origin_dead.entry(sl.origin_planet.clone()).or_insert(0) += take;
                }
            }
        }
        normalize_slices(&mut pf.garrison_slices);
    }

    for (orig_pl, dead) in origin_dead {
        if dead <= 0 {
            continue;
        }
        crate::v2::force_transfer::deduct_origin_pool_casualties(world, &orig_pl, dead, true);
    }
    total_dead
}

/// Demobilize surviving human `GroundUnitSlice`s cleanly back to their exact `origin_planet`'s
/// `PlanetPopPool::naval_reserve_persons` (`ground_garrison_persons -> naval_reserve_persons`, `0` drift!).
fn demobilize_garrison_slices_to_origin_reserve(
    world: &mut WorldV2,
    slices: Vec<GroundUnitSlice>,
) {
    for sl in slices {
        if sl.heads <= 0 {
            continue;
        }
        if let Some(orig_pid) = find_polity_for_origin_pool(world, &sl.origin_planet) {
            if let Some(pool) = world
                .polities
                .get_mut(&orig_pid)
                .and_then(|p| p.pop_pools.get_mut(&sl.origin_planet))
            {
                let mv = pool.ground_garrison_persons.min(sl.heads);
                pool.ground_garrison_persons -= mv;
                pool.naval_reserve_persons += mv;
            }
        }
    }
}

/// Returns true if `planet_id` is an active (unpurged) Wild Faction enclave owned by `eff_def`.
#[inline]
fn is_active_wild_enclave_planet(world: &WorldV2, planet_id: &str, eff_def: &str) -> bool {
    crate::v2::wild_factions::is_wild_faction_polity(eff_def)
        && world
            .governance
            .wild_factions
            .factions
            .get(eff_def)
            .is_some_and(|f| !f.purged && f.enclave_planet_id == planet_id)
}

/// Returns true if any hostile combat warships are currently stationed in `system_id` blocking landing for `attacker_polity`.
fn has_hostile_warships_in_orbit(
    world: &WorldV2,
    attacker_polity: &str,
    defender_polity: &str,
    system_id: &str,
) -> bool {
    for (other_pid, other_pol) in &world.polities {
        if other_pid == attacker_polity {
            continue;
        }
        let hostile = other_pid == defender_polity
            || crate::v2::military::polities_at_war(world, attacker_polity, other_pid);
        if !hostile {
            continue;
        }
        for flt in other_pol.fleets.values() {
            if flt.system_id != system_id || flt.travel_days_left > 0 {
                continue;
            }
            let has_alive_warship = flt.ship_ids.iter().any(|sid| {
                world.assets.ships.get(sid).is_some_and(|s| {
                    s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                })
            });
            if has_alive_warship {
                return true;
            }
        }
    }
    false
}

/// Read-only embarked ground troop headcount across a fleet's alive ships (counts reconciled `ship_ground_slices`
/// AND raw `ShipCohortRole::Marine` cohorts so newly built warships are detected immediately!).
fn fleet_embarked_heads_readonly(world: &WorldV2, ship_ids: &[ShipId]) -> i64 {
    let mut total = 0i64;
    for sid in ship_ids {
        if world.assets.ships.get(sid).is_none_or(|s| s.hp_milli <= 0) {
            continue;
        }
        let slice_sum: i64 = world
            .governance
            .ground_warfare
            .ship_ground_slices
            .get(sid)
            .map(|v| v.iter().map(|s| s.heads.max(0)).sum())
            .unwrap_or(0);
        let marine_sum: i64 = world
            .assets
            .ship_cohorts
            .get(sid)
            .map(|v| {
                v.iter()
                    .filter(|c| c.role == ShipCohortRole::Marine && c.persons > 0)
                    .map(|c| c.persons)
                    .sum()
            })
            .unwrap_or(0);
        total += slice_sum.max(marine_sum);
    }
    total
}

/// Deduct `losses_by_kind` from embarked `ship_ground_slices` AND the EXACT matching `(origin_planet, Marine)`
/// `ShipOriginCohort` rows (solving Codex B2 zero cross-origin casualty misattribution!).
pub fn deduct_fleet_embarked_casualties(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
    losses_by_kind: &BTreeMap<GroundUnitKind, i64>,
) -> i64 {
    let mut total_dead: i64 = 0;
    for (&kind, &loss_target) in losses_by_kind {
        let mut rem = loss_target;
        for sid in ship_ids {
            if rem <= 0 {
                break;
            }
            reconcile_ship_ground_slices(world, sid);
            let mut per_origin_deduct: Vec<(PlanetId, i64)> = Vec::new();
            if let Some(slices) = world.governance.ground_warfare.ship_ground_slices.get_mut(sid) {
                for sl in slices.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    if sl.unit_kind == kind && sl.heads > 0 {
                        let take = sl.heads.min(rem);
                        sl.heads -= take;
                        rem -= take;
                        total_dead += take;
                        per_origin_deduct.push((sl.origin_planet.clone(), take));
                    }
                }
                normalize_slices(slices);
            }
            // Deduct exact origin_planet Marine persons from ship_cohorts & PlanetPopPool!
            for (orig_pl, dead) in per_origin_deduct {
                if dead <= 0 {
                    continue;
                }
                let mut actual_removed = 0i64;
                if let Some(cohorts) = world.assets.ship_cohorts.get_mut(sid) {
                    let mut c_rem = dead;
                    for c in cohorts.iter_mut() {
                        if c_rem <= 0 {
                            break;
                        }
                        if c.origin_planet == orig_pl && c.role == ShipCohortRole::Marine && c.persons > 0 {
                            let take = c.persons.min(c_rem);
                            c.persons -= take;
                            c_rem -= take;
                            actual_removed += take;
                        }
                    }
                    cohorts.retain(|c| c.persons > 0);
                }
                if actual_removed <= 0 {
                    continue;
                }
                // Deduct exact `actual_removed` from assigned_ship_persons + telescope PlanetNode.population!
                if let Some(pid) = crate::v2::ship_cohorts::find_polity_for_origin_pool(world, &orig_pl) {
                    let mut delta_pop: i64 = 0;
                    if let Some(pol) = world.polities.get_mut(&pid) {
                        if let Some(pool) = pol.pop_pools.get_mut(&orig_pl) {
                            let prev_tot = pool.total_persons();
                            pool.assigned_ship_persons =
                                (pool.assigned_ship_persons - actual_removed).max(0);
                            let next_tot = pool.total_persons();
                            delta_pop = prev_tot.div_euclid(PERSONS_PER_POP)
                                - next_tot.div_euclid(PERSONS_PER_POP);
                        }
                    }
                    if delta_pop > 0 {
                        if let Some(pl) = world.galaxy.planets.get_mut(&orig_pl) {
                            pl.population = (pl.population - delta_pop).max(0);
                        }
                    }
                } else {
                    let _ = apply_cohort_casualties_by_origin(world, sid, actual_removed);
                }
            }
        }
    }
    total_dead
}

// ============================= 7. Authoritative Commands =============================

pub fn configure_ground_doctrine(
    world: &mut WorldV2,
    polity_id: &str,
    training_rigor: &str,
    env_kit: &str,
    paladin_lineage: &str,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let rigor = GroundTrainingRigor::parse_str(training_rigor)?;
    let kit = GroundEnvKitFocus::parse_str(env_kit)?;
    let lineage = PaladinGeneLineage::parse_str(paladin_lineage)?;
    world.governance.ground_warfare.doctrines.insert(
        polity_id.to_string(),
        GroundDoctrineConfig {
            training_rigor: rigor,
            env_kit: kit,
            paladin_lineage: lineage,
        },
    );
    Ok(format!(
        "已更新陆战/跳帮军事教范：训练强度={} · 环境装备={} · 基因禁卫谱系={}（仅对新立项训练生效）",
        rigor.as_str(),
        kit.as_str(),
        lineage.as_str()
    ))
}

/// Recruit `count_k` (`1..=5`) batches of a human ground/boarding branch on `planet_id`.
/// - Strictly consumes free `PlanetPopPool::naval_reserve_persons -> ground_training_persons` (0 person drift).
/// - Enforces per-planet training slot caps (max 1 active `GenePaladin` Crucible + 2 standard queues).
/// - Consumes real Credits (`Polity -> Households`) + real alloys/armor_plate/superconductors/rare_gas (`0 mCr` drift).
pub fn recruit_ground_regiment(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    unit_kind_str: &str,
    count_k: u32,
) -> Result<String, CoreError> {
    let kind = GroundUnitKind::parse_str(unit_kind_str)?;
    let sp = kind.spec();
    if !sp.is_human_recruitable {
        return Err(CoreError::InvalidAction(format!(
            "「{}」为异星/野生阵营专属兵种，常规人类兵营无法直接征召",
            sp.label_zh
        )));
    }
    let batches = count_k.clamp(1, 5);
    let (pl_name, pl_sys) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能在本国直辖/管辖星球整编陆战军团".into()));
        }
        if !matches!(pl.stage, ColonizationStage::Operational) {
            return Err(CoreError::InvalidAction("星球尚未建成运营，无法启动兵种整编".into()));
        }
        (pl.name.clone(), pl.system_id.clone())
    };

    // Per-planet training slot cap (preventing infinite parallel GenePaladin spam — Codex M3!)
    let (active_paladin, active_std) = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| {
            let p = pf
                .training_queue
                .iter()
                .filter(|o| o.unit_kind == GroundUnitKind::GenePaladin)
                .count();
            let s = pf
                .training_queue
                .iter()
                .filter(|o| o.unit_kind != GroundUnitKind::GenePaladin)
                .count();
            (p, s)
        })
        .unwrap_or((0, 0));
    if kind == GroundUnitKind::GenePaladin {
        if active_paladin >= 1 {
            return Err(CoreError::InvalidAction(
                "每颗星球同时仅允许运转 1 座「曜髓基因淬炼修院」队列".into(),
            ));
        }
    } else if active_std >= 3 {
        return Err(CoreError::InvalidAction(
            "该星球兵营整编队列已满（最多 3 批并行）".into(),
        ));
    }

    let eff_batches = if kind == GroundUnitKind::GenePaladin {
        1
    } else {
        batches
    };
    let draft_persons = (eff_batches as i64) * MILITARY_PERSON_QUANTUM;
    let output_heads = if kind == GroundUnitKind::GenePaladin {
        // 1,000 candidates enter Crucible -> 100 GenePaladins graduate, 900 wash back to free naval_reserve_persons!
        100
    } else {
        draft_persons
    };

    let avail_reserve = world
        .polities
        .get(polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pp| pp.naval_reserve_persons)
        .unwrap_or(0);
    if avail_reserve < draft_persons {
        return Err(CoreError::InvalidAction(format!(
            "{pl_name} 自由预备役不足（需 {}k，当前仅 {}k；请先征兵）",
            draft_persons / 1_000,
            avail_reserve / 1_000
        )));
    }

    let doctrine = world
        .governance
        .ground_warfare
        .doctrines
        .get(polity_id)
        .cloned()
        .unwrap_or_default();
    let mult_bp = doctrine.training_rigor.time_and_cost_mult_bp();
    let total_cost = Milli(
        round_div_i128((sp.recruit_cost_mcr as i128) * (eff_batches as i128) * mult_bp, 10_000)
            as i64,
    );
    let total_days =
        round_div_i128((sp.train_days as i128) * mult_bp, 10_000).clamp(15, 900) as u32;

    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < total_cost {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足以支付兵种装备与整编经费（需 {:.1} Cr）",
            total_cost.to_f64()
        )));
    }

    // Consume available equipment BOM from domestic market stock (if stocked), zero error if frontier uses Cr procurement
    let market_owner = OwnerId::Market(polity_id.to_string());
    let loc = LocationId::System(pl_sys);
    let (b_all, b_arm, b_sup, b_gas) = sp.batch_bom;
    for (res_id, qty) in [
        ("alloys", b_all * (eff_batches as i64)),
        ("armor_plate", b_arm * (eff_batches as i64)),
        ("superconductors", b_sup * (eff_batches as i64)),
        ("rare_gas", b_gas * (eff_batches as i64)),
    ] {
        if qty > 0 {
            let item = ItemKey::resource(res_id);
            let avail = world.assets.stock(&market_owner, &loc, &item, None);
            let take = avail.min(Milli::from_int(qty));
            if take > Milli::ZERO {
                let _ = world.assets.remove_stock(&market_owner, &loc, &item, None, take);
            }
        }
    }

    // 100% SFC-conserved training/equipment payment -> Households
    if total_cost > Milli::ZERO {
        world.ledger.transfer(
            pol_acc,
            AccountId::Households(polity_id.to_string()),
            total_cost,
            format!("陆战兵种整编与装备拨款 ({pl_name} · {})", sp.label_zh),
            None,
        )?;
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += total_cost;
        }
    }

    // Atomically transfer manpower: `naval_reserve_persons` -> `ground_training_persons` (0 person drift!)
    if let Some(pool) = world
        .polities
        .get_mut(polity_id)
        .and_then(|p| p.pop_pools.get_mut(planet_id))
    {
        pool.naval_reserve_persons -= draft_persons;
        pool.ground_training_persons += draft_persons;
    }

    let ord_id = world.ids.alloc("gord");
    let pf = world
        .governance
        .ground_warfare
        .planet_forces
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGroundForces {
            planet_id: planet_id.to_string(),
            fort_level: 1,
            paladin_stabilizer_supplied: true,
            ..Default::default()
        });
    pf.training_queue.push(GroundTrainingOrder {
        id: ord_id,
        polity_id: polity_id.to_string(),
        planet_id: planet_id.to_string(),
        unit_kind: kind,
        reserved_persons: draft_persons,
        output_heads,
        days_left: total_days,
        total_days,
        locked_doctrine: doctrine,
    });

    Ok(format!(
        "已在「{pl_name}」立项整编 {}（抽调预备役 {}k → 编成 {} 人，工期 {} 日，拨款 {:.1} Cr）",
        sp.label_zh,
        draft_persons / 1_000,
        output_heads,
        total_days,
        total_cost.to_f64()
    ))
}

/// Embark trained standing ground troops from `planet_id` onto `ship_id` (conserving exact `(origin_planet, unit_kind)`
/// and syncing `PlanetPopPool::ground_garrison_persons -> assigned_ship_persons` + `ShipOriginCohort::Marine`!).
pub fn embark_ground_forces(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    ship_id: &str,
    unit_kind_str: &str,
    heads: i64,
) -> Result<String, CoreError> {
    let kind = GroundUnitKind::parse_str(unit_kind_str)?;
    if heads <= 0 {
        return Err(CoreError::InvalidAction("登舰人数必须大于 0".into()));
    }
    let pl_sys = world
        .galaxy
        .planets
        .get(planet_id)
        .map(|p| p.system_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    let ship_ok = world.assets.ships.get(ship_id).is_some_and(|s| {
        s.hp_milli > 0
            && s.owner == OwnerId::Polity(polity_id.to_string())
            && matches!(&s.location, LocationId::System(sid) if sid == &pl_sys)
    });
    if !ship_ok {
        return Err(CoreError::InvalidAction(
            "目标本国战舰必须停泊在该星球所在星系方可登舰装载陆战部队".into(),
        ));
    }

    let avail_heads: i64 = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| {
            pf.garrison_slices
                .iter()
                .filter(|s| s.unit_kind == kind)
                .map(|s| s.heads)
                .sum()
        })
        .unwrap_or(0);
    if avail_heads < heads {
        return Err(CoreError::InvalidAction(format!(
            "该星驻防的「{}」人数不足（需 {}，现有 {}）",
            kind.spec().label_zh,
            heads,
            avail_heads
        )));
    }

    // Extract exact origin slices from planet garrison
    let mut moved: Vec<GroundUnitSlice> = Vec::new();
    let mut rem = heads;
    if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(planet_id) {
        for sl in &mut pf.garrison_slices {
            if rem <= 0 {
                break;
            }
            if sl.unit_kind == kind && sl.heads > 0 {
                let take = sl.heads.min(rem);
                sl.heads -= take;
                rem -= take;
                moved.push(GroundUnitSlice {
                    origin_planet: sl.origin_planet.clone(),
                    unit_kind: kind,
                    heads: take,
                });
            }
        }
        normalize_slices(&mut pf.garrison_slices);
    }

    // Move each origin slice cleanly: `ground_garrison_persons -> naval_reserve_persons -> embark_persons_to_ship(Marine)`
    // so `ship_cohorts` & `assigned_ship_persons` stay 100% conserved with ZERO drift!
    for sl in &moved {
        let orig_pol = find_polity_for_origin_pool(world, &sl.origin_planet)
            .unwrap_or_else(|| polity_id.to_string());
        if let Some(pool) = world
            .polities
            .get_mut(&orig_pol)
            .and_then(|p| p.pop_pools.get_mut(&sl.origin_planet))
        {
            pool.ground_garrison_persons -= sl.heads;
            pool.naval_reserve_persons += sl.heads;
        }
        embark_persons_to_ship(
            world,
            &orig_pol,
            &sl.origin_planet,
            ship_id,
            ShipCohortRole::Marine,
            sl.heads,
        )?;
    }

    let ship_slices = world
        .governance
        .ground_warfare
        .ship_ground_slices
        .entry(ship_id.to_string())
        .or_default();
    ship_slices.extend(moved);
    normalize_slices(ship_slices);
    reconcile_ship_ground_slices(world, ship_id);
    crate::v2::force_transfer::sync_ship_deck_cell_cohorts(world, ship_id);

    Ok(format!(
        "已将 {} 名「{}」登舰编入舰船 {ship_id}（原籍人口 100% 守恒绑定）",
        heads,
        kind.spec().label_zh
    ))
}

/// Launch a planetary ground invasion (or self-/allied liberation!) campaign on `planet_id`
/// using atomically detached embarked troops from `attacker_fleet_id` (closes Codex B2 & B3!).
pub fn launch_planetary_invasion(
    world: &mut WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    attacker_fleet_id: &str,
) -> Result<String, CoreError> {
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .contains_key(planet_id)
    {
        return Err(CoreError::InvalidAction("该星球已处于地面战役交战状态".into()));
    }
    let (pl_name, pl_sys, pl_legal_owner, theater, vac_tox) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星球: {planet_id}")))?;
        let (th, vt) = resolve_planet_theater(pl);
        (
            pl.name.clone(),
            pl.system_id.clone(),
            pl.owner_polity.clone(),
            th,
            vt,
        )
    };
    // Authoritative effective defender = `surface_controller.unwrap_or(legal_owner)` (enables self-liberation!)
    let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, planet_id) else {
        return Err(CoreError::InvalidAction("目标星球为无主荒星，无需地面登陆战".into()));
    };
    if eff_def == attacker_polity {
        return Err(CoreError::InvalidAction("己方已控制该星球地表，无需发动地面入侵".into()));
    }
    if eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        return Err(CoreError::InvalidAction(
            "虚空虫群占领区须通过舰队净空解放，不适用常规地面登陆战役".into(),
        ));
    }

    let target_is_wild_enclave = is_active_wild_enclave_planet(world, planet_id, &eff_def);
    let defender_is_wild = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
    let is_liberation = !target_is_wild_enclave
        && pl_legal_owner.as_deref().is_some_and(|legal| {
            legal == attacker_polity
                || (legal != eff_def.as_str()
                    && !crate::v2::military::polities_at_war(world, attacker_polity, legal))
        });

    if !defender_is_wild && !crate::v2::military::polities_at_war(world, attacker_polity, &eff_def)
    {
        return Err(CoreError::InvalidAction(
            "与当前控制该星球地表的敌对政权未处于战争状态".into(),
        ));
    }

    // Verify orbital supremacy / clearance (allowing wild enclaves & own-starbase liberation when orbit has no hostile warships!)
    {
        let sys = world
            .galaxy
            .systems
            .get(&pl_sys)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星系: {pl_sys}")))?;
        let own_starbase_intact = is_liberation
            && sys.owner_polity.as_deref() == Some(attacker_polity)
            && sys.orbital_control_by.is_none()
            && sys.occupied_by.is_none();
        let orbit_ok = sys.orbital_control_by.as_deref() == Some(attacker_polity)
            || sys.occupied_by.as_deref() == Some(attacker_polity)
            || sys.starbase_hp <= 0
            || target_is_wild_enclave
            || own_starbase_intact;
        if !orbit_ok {
            return Err(CoreError::InvalidAction(format!(
                "尚未夺取星系「{}」轨道制空权且星堡防线尚存，无法实施轨道空降登陆",
                sys.name
            )));
        }
    }
    if has_hostile_warships_in_orbit(world, attacker_polity, &eff_def, &pl_sys) {
        return Err(CoreError::InvalidAction(
            "目标轨道仍有敌对战斗舰艇封锁，请先清空轨道敌舰后再实施空降登陆".into(),
        ));
    }

    let (fleet_sys, fleet_ships, travel_left) = world
        .polities
        .get(attacker_polity)
        .and_then(|p| p.fleets.get(attacker_fleet_id))
        .map(|f| (f.system_id.clone(), f.ship_ids.clone(), f.travel_days_left))
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到进攻舰队: {attacker_fleet_id}")))?;
    if travel_left > 0 || fleet_sys != pl_sys {
        return Err(CoreError::InvalidAction(
            "进攻舰队必须抵达目标星球轨道方可实施空降登陆".into(),
        ));
    }

    // Atomically detach embarked slices from unboarded `fleet_ships` into `camp.attacker_slices`
    // (shifts `assigned_ship_persons -> ground_garrison_persons` with 0 drift; closes Codex B2!)
    let unboarded_fleet_ships: Vec<ShipId> = fleet_ships
        .into_iter()
        .filter(|sid| !world.assets.active_boardings.contains_key(sid))
        .collect();
    let attacker_slices = crate::v2::force_transfer::detach_fleet_slices_for_landing(
        world,
        attacker_polity,
        &unboarded_fleet_ships,
        None,
    );
    let embarked_heads: i64 = attacker_slices.iter().map(|s| s.heads).sum();
    if embarked_heads <= 0 {
        return Err(CoreError::InvalidAction(
            "该舰队未搭载任何陆战/跳帮部队（请先通过 embark_ground_forces 装兵或搭载陆战营）"
                .into(),
        ));
    }

    let camp_id = world.ids.alloc("gcmp");
    let now_day = world.clock.day;
    world.governance.ground_warfare.human_landings_launched = world
        .governance
        .ground_warfare
        .human_landings_launched
        .saturating_add(1);
    world
        .governance
        .ground_warfare
        .active_campaigns
        .insert(
            planet_id.to_string(),
            PlanetaryGroundCampaign {
                campaign_id: camp_id,
                planet_id: planet_id.to_string(),
                system_id: pl_sys,
                attacker_polity: attacker_polity.to_string(),
                attacker_fleet_id: attacker_fleet_id.to_string(),
                defender_polity: eff_def,
                theater,
                vacuum_toxic: vac_tox,
                started_day: now_day,
                days_elapsed: 0,
                target_is_wild_enclave,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: vec![format!(
                    "{}（{} 人）在「{pl_name}」[{}{}] 建立轨道空降滩头阵地！",
                    if is_liberation {
                        "光复突击队"
                    } else {
                        "登陆突击队"
                    },
                    embarked_heads,
                    theater.label_zh(),
                    if vac_tox { "·真空/毒域" } else { "" }
                )],
                attacker_slices,
                is_wild_attacker: false,
                is_domestic_uprising: false,
                is_liberation,
                uses_detached_slices: true,
            },
        );

    // Sync any matching AI InvasionTask straight into `Land` handoff!
    if let Some(tasks) = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get_mut(attacker_polity)
    {
        for task in tasks.iter_mut() {
            if task.target_planet_id == planet_id {
                task.stage = AiInvasionTaskStage::Land;
                task.stage_started_day = now_day;
            }
        }
    }

    Ok(format!(
        "已在「{pl_name}」发起{}（战区：{}，投入 {} 名独立登陆部队）",
        if is_liberation {
            "行星地表光复战役"
        } else {
            "行星地面入侵战役"
        },
        theater.label_zh(),
        embarked_heads
    ))
}

/// Launch a non-human Wild Faction planetary invasion or Inversewake domestic surface uprising campaign.
/// Converts `attacker_units` into detached `OwnedGroundSlice { is_non_human: true }` (`0` human population drift!).
/// Domestic uprisings (`is_domestic_uprising == true`) erupt directly from within the corrupted planet without orbital control.
pub fn launch_wild_planetary_invasion(
    world: &mut WorldV2,
    wild_polity_id: &str,
    planet_id: &str,
    attacker_units: BTreeMap<GroundUnitKind, i64>,
    is_domestic_uprising: bool,
) -> Result<String, CoreError> {
    if !crate::v2::wild_factions::is_wild_faction_polity(wild_polity_id) {
        return Err(CoreError::InvalidAction(format!(
            "非野生阵营政权不可调用野生登陆接口: {wild_polity_id}"
        )));
    }
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .contains_key(planet_id)
    {
        return Err(CoreError::InvalidAction("该星球已处于地面战役交战状态".into()));
    }
    let (pl_name, pl_sys, theater, vac_tox) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星球: {planet_id}")))?;
        if !matches!(pl.stage, ColonizationStage::Operational) {
            return Err(CoreError::InvalidAction("目标星球尚未建成运营，无法发动野生登陆".into()));
        }
        let (th, vt) = resolve_planet_theater(pl);
        (pl.name.clone(), pl.system_id.clone(), th, vt)
    };
    let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, planet_id) else {
        return Err(CoreError::InvalidAction("目标星球为无主荒星".into()));
    };
    if eff_def == wild_polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        return Err(CoreError::InvalidAction("目标星球不可作为该野生阵营的进攻对象".into()));
    }

    let mut attacker_slices: Vec<OwnedGroundSlice> = attacker_units
        .into_iter()
        .filter(|(_, h)| *h > 0)
        .map(|(unit_kind, heads)| OwnedGroundSlice {
            owner_polity: wild_polity_id.to_string(),
            origin_planet: planet_id.to_string(),
            unit_kind,
            heads,
            is_non_human: true,
            carrying_sample: false,
        })
        .collect();
    crate::v2::force_transfer::normalize_owned_slices(&mut attacker_slices);
    let total_heads: i64 = attacker_slices.iter().map(|s| s.heads).sum();
    if total_heads <= 0 {
        return Err(CoreError::InvalidAction("野生阵营登陆兵力必须大于 0".into()));
    }

    let camp_id = world.ids.alloc("gcmp");
    let now_day = world.clock.day;
    world.governance.ground_warfare.wild_landings_launched = world
        .governance
        .ground_warfare
        .wild_landings_launched
        .saturating_add(1);
    world
        .governance
        .ground_warfare
        .active_campaigns
        .insert(
            planet_id.to_string(),
            PlanetaryGroundCampaign {
                campaign_id: camp_id,
                planet_id: planet_id.to_string(),
                system_id: pl_sys,
                attacker_polity: wild_polity_id.to_string(),
                attacker_fleet_id: if is_domestic_uprising {
                    "domestic_uprising".to_string()
                } else {
                    "wild_expedition".to_string()
                },
                defender_polity: eff_def,
                theater,
                vacuum_toxic: vac_tox,
                started_day: now_day,
                days_elapsed: 0,
                target_is_wild_enclave: false,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: vec![if is_domestic_uprising {
                    format!(
                        "【地表裂隙叛乱】{wild_polity_id} 腐化教团在「{pl_name}」内部暴动起事（{} 异星战力）！",
                        total_heads
                    )
                } else {
                    format!(
                        "【野生阵营强行空降】{wild_polity_id} 登陆部队（{} 异星战力）空降「{pl_name}」[{}]！",
                        total_heads,
                        theater.label_zh()
                    )
                }],
                attacker_slices,
                is_wild_attacker: true,
                is_domestic_uprising,
                is_liberation: false,
                uses_detached_slices: true,
            },
        );

    Ok(if is_domestic_uprising {
        format!("「{pl_name}」爆发裂隙腐化地表暴动（{wild_polity_id}，投入 {total_heads} 战力）")
    } else {
        format!("野生阵营 {wild_polity_id} 对「{pl_name}」发动地表登陆战（投入 {total_heads} 战力）")
    })
}

/// Terminal exit reason for `conclude_ground_campaign` single exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundCampaignExit {
    AttackerVictory,
    AttackerDefeat,
    Ceasefire,
    Timeout,
}

fn return_human_campaign_slices(world: &mut WorldV2, camp: &mut PlanetaryGroundCampaign) {
    if camp.uses_detached_slices && !camp.is_wild_attacker {
        let slices = std::mem::take(&mut camp.attacker_slices);
        if !slices.is_empty() {
            crate::v2::force_transfer::return_detached_slices_safely(
                world,
                &camp.system_id,
                None,
                slices,
                true,
            );
        }
    }
}

fn update_ai_task_on_campaign_exit(
    world: &mut WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    exit: GroundCampaignExit,
) {
    let now_day = world.clock.day;
    if let Some(tasks) = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get_mut(attacker_polity)
    {
        for task in tasks.iter_mut() {
            if task.target_planet_id != planet_id {
                continue;
            }
            match exit {
                GroundCampaignExit::AttackerVictory | GroundCampaignExit::Ceasefire => {
                    task.stage = AiInvasionTaskStage::Release;
                    task.stage_started_day = now_day;
                }
                GroundCampaignExit::AttackerDefeat | GroundCampaignExit::Timeout => {
                    task.failed_attempts = task.failed_attempts.saturating_add(1);
                    if task.failed_attempts >= 2 {
                        task.stage = AiInvasionTaskStage::Release;
                    } else {
                        task.stage = AiInvasionTaskStage::Recruit;
                        task.assigned_fleet_id = None;
                    }
                    task.stage_started_day = now_day;
                }
            }
        }
        tasks.retain(|t| t.stage != AiInvasionTaskStage::Release);
    }
}

/// SINGLE authoritative exit for EVERY `PlanetaryGroundCampaign` (Victory / Defeat / Ceasefire / 180d Timeout).
/// Guarantees `0 persons` human `OriginCohort` drift and single-source `occupation::derive_system_occupation`!
pub fn conclude_ground_campaign(
    world: &mut WorldV2,
    mut camp: PlanetaryGroundCampaign,
    exit: GroundCampaignExit,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let pl_id = camp.planet_id.clone();
    let sys_id = camp.system_id.clone();
    let pl_name = world
        .galaxy
        .planets
        .get(&pl_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| pl_id.clone());
    let legal_owner = world
        .galaxy
        .planets
        .get(&pl_id)
        .and_then(|p| p.owner_polity.clone());

    match exit {
        GroundCampaignExit::AttackerVictory => {
            if camp.is_wild_attacker {
                // Commit-time Y045 last-colony survival guard (closes Codex M6!)
                if crate::v2::crisis_budget::wild_may_seize_planet_at_commit(world, &pl_id) {
                    let mut wild_garrison: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
                    for sl in &camp.attacker_slices {
                        if sl.heads > 0 {
                            *wild_garrison.entry(sl.unit_kind).or_insert(0) += sl.heads;
                        }
                    }
                    let pf = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .entry(pl_id.clone())
                        .or_insert_with(|| PlanetGroundForces {
                            planet_id: pl_id.clone(),
                            ..Default::default()
                        });
                    pf.surface_controller = Some(camp.attacker_polity.clone());
                    pf.wild_occupier_garrison = wild_garrison;

                    world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                    world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                    let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                    world.governance.ground_warfare.wild_conquests_completed = world
                        .governance
                        .ground_warfare
                        .wild_conquests_completed
                        .saturating_add(1);
                    world.governance.ground_warfare.completed_invasions_total = world
                        .governance
                        .ground_warfare
                        .completed_invasions_total
                        .saturating_add(1);
                    let now_month = world.clock.month_index();
                    if let Some(wf) = world
                        .governance
                        .wild_factions
                        .factions
                        .get_mut(&camp.attacker_polity)
                    {
                        wf.planets_captured_total = wf.planets_captured_total.saturating_add(1);
                        wf.last_major_win_month = now_month;
                    }
                    notes.push(format!(
                        "【野生阵营攻陷地表】{} 历战 {} 日占领「{pl_name}」（攻损 {} / 守损 {}），地表落入异星占领！",
                        camp.attacker_polity,
                        camp.days_elapsed,
                        camp.attacker_casualties,
                        camp.defender_casualties
                    ));
                } else {
                    notes.push(format!(
                        "【孤星死守击退异星】「{pl_name}」作为 {} 仅存运营主星触发全民地堡死守，成功击退 {} 夺星攻势！",
                        camp.defender_polity, camp.attacker_polity
                    ));
                }
            } else if camp.target_is_wild_enclave {
                let reward_note = crate::v2::wild_factions::on_enclave_surface_captured(
                    world,
                    &camp.defender_polity,
                    &camp.attacker_polity,
                )?;
                return_human_campaign_slices(world, &mut camp);
                if let Some(pf) = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get_mut(&pl_id)
                {
                    pf.surface_controller = None;
                    pf.wild_occupier_garrison.clear();
                }
                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.enclave_purges_completed = world
                    .governance
                    .ground_warfare
                    .enclave_purges_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【攻克野生阵营据点】{} 地面部队历战 {} 日彻底攻占「{pl_name}」！{reward_note}",
                    camp.attacker_polity, camp.days_elapsed
                ));
            } else if camp.is_liberation {
                // Demobilize any remaining enemy human occupier garrison slices cleanly (0 drift!)
                let mut defeated_occupier_slices: Vec<GroundUnitSlice> = Vec::new();
                if !crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity) {
                    let existing: Vec<GroundUnitSlice> = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&pl_id)
                        .map(|pf| pf.garrison_slices.clone())
                        .unwrap_or_default();
                    let mut keep = Vec::new();
                    for sl in existing {
                        let sl_pol = find_polity_for_origin_pool(world, &sl.origin_planet);
                        if sl_pol.as_deref() == Some(camp.defender_polity.as_str()) {
                            defeated_occupier_slices.push(sl);
                        } else {
                            keep.push(sl);
                        }
                    }
                    if let Some(pf) = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get_mut(&pl_id)
                    {
                        pf.garrison_slices = keep;
                    }
                }
                demobilize_garrison_slices_to_origin_reserve(world, defeated_occupier_slices);

                let pf = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .entry(pl_id.clone())
                    .or_insert_with(|| PlanetGroundForces {
                        planet_id: pl_id.clone(),
                        ..Default::default()
                    });
                pf.surface_controller = None;
                pf.wild_occupier_garrison.clear();

                let mut ally_slices: Vec<OwnedGroundSlice> = Vec::new();
                if camp.uses_detached_slices {
                    let slices = std::mem::take(&mut camp.attacker_slices);
                    for sl in slices {
                        if sl.heads <= 0 || sl.is_non_human {
                            continue;
                        }
                        if legal_owner.as_deref() == Some(sl.owner_polity.as_str()) {
                            pf.garrison_slices.push(GroundUnitSlice {
                                origin_planet: sl.origin_planet,
                                unit_kind: sl.unit_kind,
                                heads: sl.heads,
                            });
                        } else {
                            ally_slices.push(sl);
                        }
                    }
                    normalize_slices(&mut pf.garrison_slices);
                }
                if !ally_slices.is_empty() {
                    crate::v2::force_transfer::return_detached_slices_safely(
                        world,
                        &sys_id,
                        None,
                        ally_slices,
                        true,
                    );
                }

                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.liberations_completed = world
                    .governance
                    .ground_warfare
                    .liberations_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【行星地表光复】{} 历战 {} 日击溃 {} 占领军并光复「{pl_name}」（攻损 {} / 守损 {}）！",
                    camp.attacker_polity,
                    camp.days_elapsed,
                    camp.defender_polity,
                    camp.attacker_casualties,
                    camp.defender_casualties
                ));
            } else {
                // Human conquers Enemy Human colony!
                // Demobilize any surviving defeated defender garrison slices back to origin reserve (0 drift!)
                let old_defender_slices: Vec<GroundUnitSlice> = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get_mut(&pl_id)
                    .map(|pf| std::mem::take(&mut pf.garrison_slices))
                    .unwrap_or_default();
                demobilize_garrison_slices_to_origin_reserve(world, old_defender_slices);

                let pf = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .entry(pl_id.clone())
                    .or_insert_with(|| PlanetGroundForces {
                        planet_id: pl_id.clone(),
                        ..Default::default()
                    });
                pf.surface_controller = Some(camp.attacker_polity.clone());
                pf.wild_occupier_garrison.clear();
                if camp.uses_detached_slices {
                    let slices = std::mem::take(&mut camp.attacker_slices);
                    for sl in slices {
                        if sl.heads > 0 && !sl.is_non_human {
                            pf.garrison_slices.push(GroundUnitSlice {
                                origin_planet: sl.origin_planet,
                                unit_kind: sl.unit_kind,
                                heads: sl.heads,
                            });
                        }
                    }
                    normalize_slices(&mut pf.garrison_slices);
                }

                // Deduplicated +800 bp war score via single occupation ledger
                crate::v2::occupation::award_unique_war_score(
                    world,
                    &camp.attacker_polity,
                    &camp.defender_polity,
                    &pl_id,
                    "planet_surface_capture",
                    800,
                );
                world.governance.occupation.blockade_days_by_planet.remove(&pl_id);
                world.governance.occupation.fort_damage_bp_by_planet.remove(&pl_id);
                // NEVER directly write `sys.occupied_by`: derive exclusively via `occupation.rs`!
                let _ = crate::v2::occupation::derive_system_occupation(world, &sys_id);

                world.governance.ground_warfare.human_conquests_completed = world
                    .governance
                    .ground_warfare
                    .human_conquests_completed
                    .saturating_add(1);
                world.governance.ground_warfare.completed_invasions_total = world
                    .governance
                    .ground_warfare
                    .completed_invasions_total
                    .saturating_add(1);
                notes.push(format!(
                    "【行星地表攻陷】{} 历战 {} 日攻占「{pl_name}」地表防线（攻损 {} / 守损 {}）！",
                    camp.attacker_polity,
                    camp.days_elapsed,
                    camp.attacker_casualties,
                    camp.defender_casualties
                ));
            }
        }
        GroundCampaignExit::AttackerDefeat => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役击退】{} 在「{pl_name}」的登陆兵力耗尽，{} 成功守住地表（攻损 {} / 守损 {}）！",
                camp.attacker_polity,
                camp.defender_polity,
                camp.attacker_casualties,
                camp.defender_casualties
            ));
        }
        GroundCampaignExit::Ceasefire => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役停火撤离】{} 与 {} 在「{pl_name}」停战，登陆部队安全归建。",
                camp.attacker_polity, camp.defender_polity
            ));
        }
        GroundCampaignExit::Timeout => {
            return_human_campaign_slices(world, &mut camp);
            notes.push(format!(
                "【地面战役超时撤离】{} 对「{pl_name}」历战 {} 日久攻未克，剩余登陆部队有序撤离归建。",
                camp.attacker_polity, camp.days_elapsed
            ));
        }
    }

    if !camp.is_wild_attacker {
        update_ai_task_on_campaign_exit(world, &camp.attacker_polity, &pl_id, exit);
    }
    Ok(notes)
}

/// Repatriate any foreign human occupier slices left on planets whose `surface_controller` was cleared
/// back to their owner's fleet/planet/origin reserve (`0 persons` drift!).
fn repatriate_orphaned_occupier_garrisons(
    world: &mut WorldV2,
    pair_filter: Option<(&str, &str)>,
) {
    let planet_ids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .keys()
        .cloned()
        .collect();
    for pl_id in planet_ids {
        let (legal_owner, sys_id) = match world.galaxy.planets.get(&pl_id) {
            Some(pl) => (pl.owner_polity.clone(), pl.system_id.clone()),
            None => continue,
        };
        let Some(owner_pid) = legal_owner else {
            continue;
        };
        let has_sc = world
            .governance
            .ground_warfare
            .planet_forces
            .get(&pl_id)
            .and_then(|pf| pf.surface_controller.as_ref())
            .is_some();
        if has_sc {
            continue;
        }
        let existing = world
            .governance
            .ground_warfare
            .planet_forces
            .get(&pl_id)
            .map(|pf| pf.garrison_slices.clone())
            .unwrap_or_default();
        if existing.is_empty() {
            continue;
        }
        let mut keep = Vec::new();
        let mut repatriate: Vec<OwnedGroundSlice> = Vec::new();
        for sl in existing {
            let orig_pol = find_polity_for_origin_pool(world, &sl.origin_planet);
            let should_move = match orig_pol.as_deref() {
                Some(op) if op != owner_pid.as_str() => match pair_filter {
                    Some((a, b)) => {
                        (owner_pid == a && op == b) || (owner_pid == b && op == a)
                    }
                    None => !crate::v2::military::polities_at_war(world, &owner_pid, op),
                },
                _ => false,
            };
            if should_move {
                if let Some(op) = orig_pol {
                    repatriate.push(OwnedGroundSlice {
                        owner_polity: op,
                        origin_planet: sl.origin_planet,
                        unit_kind: sl.unit_kind,
                        heads: sl.heads,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                } else {
                    keep.push(sl);
                }
            } else {
                keep.push(sl);
            }
        }
        if !repatriate.is_empty() {
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&pl_id)
            {
                pf.garrison_slices = keep;
                normalize_slices(&mut pf.garrison_slices);
            }
            crate::v2::force_transfer::return_detached_slices_safely(
                world,
                &sys_id,
                None,
                repatriate,
                true,
            );
        }
    }
}

/// Conclude ALL active ground campaigns & release AI invasion tasks between `(pol_a, pol_b)` on peace settlement.
/// Also repatriates any occupying slices on non-annexed planets whose `surface_controller` was cleared (`0` drift!).
pub fn conclude_ground_campaigns_for_war_pair(world: &mut WorldV2, pol_a: &str, pol_b: &str) {
    let matching_planets: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .active_campaigns
        .iter()
        .filter(|(_, c)| {
            (c.attacker_polity == pol_a && c.defender_polity == pol_b)
                || (c.attacker_polity == pol_b && c.defender_polity == pol_a)
        })
        .map(|(pid, _)| pid.clone())
        .collect();
    for pl_id in matching_planets {
        if let Some(camp) = world
            .governance
            .ground_warfare
            .active_campaigns
            .remove(&pl_id)
        {
            let _ = conclude_ground_campaign(world, camp, GroundCampaignExit::Ceasefire);
        }
    }

    for (owner, enemy) in [(pol_a, pol_b), (pol_b, pol_a)] {
        if let Some(tasks) = world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .get_mut(owner)
        {
            tasks.retain(|t| t.defender_polity != enemy);
        }
    }
    repatriate_orphaned_occupier_garrisons(world, Some((pol_a, pol_b)));
}

// ============================= 8. Daily & Monthly Loops =============================

pub fn step_ground_warfare_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    // Clean up ground slices for destroyed ships
    world
        .governance
        .ground_warfare
        .ship_ground_slices
        .retain(|sid, _| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0));

    // 1. Advance planetary ground training queues (`ground_training_persons` -> `ground_garrison_persons` + washout return!)
    // Fast O(active_queues) filter: zero Vec allocations on quiet days!
    let pl_ids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .iter()
        .filter(|(_, pf)| !pf.training_queue.is_empty())
        .map(|(id, _)| id.clone())
        .collect();
    for pl_id in pl_ids {
        let mut finished: Vec<GroundTrainingOrder> = Vec::new();
        if let Some(pf) = world.governance.ground_warfare.planet_forces.get_mut(&pl_id) {
            let mut rem_q = Vec::with_capacity(pf.training_queue.len());
            for mut ord in pf.training_queue.drain(..) {
                if ord.days_left <= 1 {
                    finished.push(ord);
                } else {
                    ord.days_left -= 1;
                    rem_q.push(ord);
                }
            }
            pf.training_queue = rem_q;
        }
        for ord in finished {
            let washout = (ord.reserved_persons - ord.output_heads).max(0);
            let pool_pol = find_polity_for_origin_pool(world, &ord.planet_id)
                .unwrap_or_else(|| ord.polity_id.clone());
            if let Some(pool) = world
                .polities
                .get_mut(&pool_pol)
                .and_then(|p| p.pop_pools.get_mut(&ord.planet_id))
            {
                let release = pool.ground_training_persons.min(ord.reserved_persons);
                pool.ground_training_persons -= release;
                let active_add = ord.output_heads.min(release);
                let back_to_res = release - active_add;
                pool.ground_garrison_persons += active_add;
                pool.naval_reserve_persons += back_to_res;
            }
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&ord.planet_id)
            {
                pf.garrison_slices.push(GroundUnitSlice {
                    origin_planet: ord.planet_id.clone(),
                    unit_kind: ord.unit_kind,
                    heads: ord.output_heads,
                });
                normalize_slices(&mut pf.garrison_slices);
            }
            if ord.polity_id == world.player_polity_id {
                let pl_name = world
                    .galaxy
                    .planets
                    .get(&ord.planet_id)
                    .map(|p| p.name.as_str())
                    .unwrap_or(&ord.planet_id);
                notes.push(format!(
                    "【陆战军团成军】「{pl_name}」{} 名「{}」完成整编（{}）",
                    ord.output_heads,
                    ord.unit_kind.spec().label_zh,
                    if washout > 0 {
                        format!("{} 名淘汰候选人归入预备役", washout)
                    } else {
                        "满编入列驻防".into()
                    }
                ));
            }
        }
    }

    // 1b. Step Orbital Blockade & Bombardment on systems with `orbital_control_by.is_some()` (O(controlled_orbits)!)
    let controlled_orbits: Vec<(SystemId, PolityId, Vec<PlanetId>)> = world
        .galaxy
        .systems
        .iter()
        .filter_map(|(sid, sys)| {
            sys.orbital_control_by
                .as_ref()
                .filter(|ctrl| ctrl.as_str() != crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                .map(|ctrl| (sid.clone(), ctrl.clone(), sys.planet_ids.clone()))
        })
        .collect();
    for (sys_id, orb_ctrl, sys_planets) in controlled_orbits {
        let orb_warships: u32 = world
            .polities
            .get(&orb_ctrl)
            .map(|pol| {
                pol.fleets
                    .values()
                    .filter(|f| f.system_id == sys_id && f.travel_days_left == 0)
                    .flat_map(|f| f.ship_ids.iter())
                    .filter(|sid| {
                        world.assets.ships.get(*sid).is_some_and(|s| {
                            s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                        })
                    })
                    .count() as u32
            })
            .unwrap_or(0);
        if orb_warships == 0 {
            continue;
        }
        let stance = world
            .governance
            .occupation
            .orbital_stances
            .get(&sys_id)
            .copied()
            .unwrap_or(OrbitalStance::BlockadeOnly);
        for pl_id in sys_planets {
            let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl_id)
            else {
                continue;
            };
            if eff_def == orb_ctrl || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                continue;
            }
            let (is_targetable, pl_name, theater) = match world.galaxy.planets.get(&pl_id) {
                Some(pl) => {
                    let operational = matches!(pl.stage, ColonizationStage::Operational);
                    let enclave = is_active_wild_enclave_planet(world, &pl_id, &eff_def);
                    (operational || enclave, pl.name.clone(), resolve_planet_theater(pl).0)
                }
                None => continue,
            };
            if !is_targetable {
                continue;
            }

            // Increment orbital blockade duration (at >= 180 days, defender suffers -35% supply/combat penalty!)
            let b_days = world
                .governance
                .occupation
                .blockade_days_by_planet
                .entry(pl_id.clone())
                .or_insert(0);
            *b_days = b_days.saturating_add(1);

            // Orbital bombardment fort attrition under `SelectiveBombard` / `HeavySiege`
            let base_fort_dmg_bp: u32 = match stance {
                OrbitalStance::BlockadeOnly => 0,
                OrbitalStance::SelectiveBombard => 180 + orb_warships.min(20) * 18,
                OrbitalStance::HeavySiege => 340 + orb_warships.min(20) * 32,
            };
            if base_fort_dmg_bp > 0 {
                let eff_fort_dmg_bp = if theater == CombatTheater::SubterraneanCavern {
                    // SubterraneanVaults / SubterraneanCavern resists 75% of orbital bombardment!
                    ((base_fort_dmg_bp as u64 * 2_500) / 10_000).max(1) as u32
                } else {
                    base_fort_dmg_bp
                };
                let cur_fort = world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl_id)
                    .map(|pf| pf.fort_level)
                    .unwrap_or(1);
                if cur_fort > 0 {
                    let acc = world
                        .governance
                        .occupation
                        .fort_damage_bp_by_planet
                        .entry(pl_id.clone())
                        .or_insert(0);
                    *acc = acc.saturating_add(eff_fort_dmg_bp);
                    if *acc >= 10_000 {
                        let drops = (*acc / 10_000) as u8;
                        *acc %= 10_000;
                        let pf = world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .entry(pl_id.clone())
                            .or_insert_with(|| PlanetGroundForces {
                                planet_id: pl_id.clone(),
                                fort_level: cur_fort,
                                ..Default::default()
                            });
                        let new_fort = pf.fort_level.saturating_sub(drops);
                        if new_fort < pf.fort_level {
                            pf.fort_level = new_fort;
                            if orb_ctrl == world.player_polity_id
                                || eff_def == world.player_polity_id
                            {
                                notes.push(format!(
                                    "【轨道轰炸削弱工事】{orb_ctrl} 对「{pl_name}」实施{}，地表要塞等级降至 Lv.{new_fort}！",
                                    stance.label_zh()
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Step active Planetary Ground Campaigns (strictly on detached `camp.attacker_slices`!)
    let camp_pids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .active_campaigns
        .keys()
        .cloned()
        .collect();
    for pl_id in camp_pids {
        let Some(mut camp) = world
            .governance
            .ground_warfare
            .active_campaigns
            .remove(&pl_id)
        else {
            continue;
        };

        // Verify hostility & target validity; any ceasefire exits cleanly via `conclude_ground_campaign`
        let cur_eff_def = crate::v2::occupation::effective_planet_defender(world, &pl_id);
        let still_hostile = if cur_eff_def.as_deref() == Some(camp.attacker_polity.as_str()) {
            false
        } else if camp.is_wild_attacker {
            world
                .governance
                .wild_factions
                .factions
                .get(&camp.attacker_polity)
                .is_none_or(|f| !f.purged)
        } else if camp.target_is_wild_enclave {
            world
                .governance
                .wild_factions
                .factions
                .get(&camp.defender_polity)
                .is_some_and(|f| !f.purged)
        } else if crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity) {
            cur_eff_def.as_deref() == Some(camp.defender_polity.as_str())
        } else {
            crate::v2::military::polities_at_war(world, &camp.attacker_polity, &camp.defender_polity)
        };
        if !still_hostile {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::Ceasefire,
            )?);
            continue;
        }

        // Read attacker units strictly from detached `camp.attacker_slices` (fallback to legacy fleet only for old saves!)
        let mut legacy_fleet_ships: Vec<ShipId> = Vec::new();
        let att_units: BTreeMap<GroundUnitKind, i64> = if camp.uses_detached_slices {
            let mut m = BTreeMap::new();
            for sl in &camp.attacker_slices {
                if sl.heads > 0 {
                    *m.entry(sl.unit_kind).or_insert(0) += sl.heads;
                }
            }
            m
        } else {
            legacy_fleet_ships = world
                .polities
                .get(&camp.attacker_polity)
                .and_then(|p| p.fleets.get(&camp.attacker_fleet_id))
                .filter(|f| f.system_id == camp.system_id && f.travel_days_left == 0)
                .map(|f| f.ship_ids.clone())
                .unwrap_or_default();
            if legacy_fleet_ships.is_empty() {
                notes.extend(conclude_ground_campaign(
                    world,
                    camp,
                    GroundCampaignExit::Ceasefire,
                )?);
                continue;
            }
            aggregate_fleet_ground_units(world, &legacy_fleet_ships)
        };

        let att_total_heads: i64 = att_units.values().sum();
        if att_total_heads <= 0 {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerDefeat,
            )?);
            continue;
        }

        // Resolve defender units from wild enclave, wild occupier garrison, or human garrison_slices
        let def_is_wild_occupier = !camp.target_is_wild_enclave
            && crate::v2::wild_factions::is_wild_faction_polity(&camp.defender_polity);
        let (def_units, fort_lvl): (BTreeMap<GroundUnitKind, i64>, u8) =
            if camp.target_is_wild_enclave {
                crate::v2::wild_factions::enclave_garrison_units(world, &camp.defender_polity)
            } else if def_is_wild_occupier {
                world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl_id)
                    .map(|pf| (pf.wild_occupier_garrison.clone(), pf.fort_level))
                    .unwrap_or_else(|| (BTreeMap::new(), 1))
            } else {
                let mut m = BTreeMap::new();
                let mut fort = 1u8;
                if let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl_id) {
                    fort = pf.fort_level;
                    for sl in &pf.garrison_slices {
                        if sl.heads > 0 {
                            *m.entry(sl.unit_kind).or_insert(0) += sl.heads;
                        }
                    }
                }
                (m, fort)
            };

        // Record actively fighting branches into telemetry bitmask
        let mut round_branch_mask: u32 = 0;
        for (&k, &h) in &att_units {
            if h > 0 {
                round_branch_mask |= k.bit_mask();
            }
        }
        for (&k, &h) in &def_units {
            if h > 0 {
                round_branch_mask |= k.bit_mask();
            }
        }
        world.governance.ground_warfare.branches_fought_mask |= round_branch_mask;

        let att_doc = world
            .governance
            .ground_warfare
            .doctrines
            .get(&camp.attacker_polity)
            .cloned()
            .unwrap_or_default();
        let def_doc = world
            .governance
            .ground_warfare
            .doctrines
            .get(&camp.defender_polity)
            .cloned()
            .unwrap_or_default();
        let att_pal_ok = world
            .governance
            .ground_warfare
            .paladin_supply_ok
            .get(&camp.attacker_polity)
            .copied()
            .unwrap_or(true);
        let def_pal_ok = world
            .governance
            .ground_warfare
            .paladin_supply_ok
            .get(&camp.defender_polity)
            .copied()
            .unwrap_or(true);

        // Apply -35% defender supply/combat penalty after >= 180 days of orbital blockade!
        let blockade_days = world
            .governance
            .occupation
            .blockade_days_by_planet
            .get(&pl_id)
            .copied()
            .unwrap_or(0);
        let defender_extra_mult_bp: i128 = if blockade_days >= 180 { 6_500 } else { 10_000 };

        let outcome = resolve_front_round(
            &FrontCombatInput {
                theater: camp.theater,
                vacuum_toxic: camp.vacuum_toxic,
                frontage_limit: camp.theater.default_frontage_limit(),
                defender_fort_level: fort_lvl,
                attacker_units: att_units,
                defender_units: def_units.clone(),
                attacker_doctrine: att_doc,
                defender_doctrine: def_doc,
                attacker_paladin_supplied: att_pal_ok,
                defender_paladin_supplied: def_pal_ok,
                attacker_extra_mult_bp: 10_000,
                defender_extra_mult_bp,
            },
            &mut camp.att_dmg_rem,
            &mut camp.def_dmg_rem,
        );

        let att_dead = if camp.uses_detached_slices {
            crate::v2::force_transfer::apply_losses_to_detached_slices(
                world,
                &mut camp.attacker_slices,
                &outcome.attacker_losses,
                true,
            )
        } else {
            deduct_fleet_embarked_casualties(world, &legacy_fleet_ships, &outcome.attacker_losses)
        };
        let def_dead = if camp.target_is_wild_enclave {
            crate::v2::wild_factions::deduct_enclave_garrison_losses(
                world,
                &camp.defender_polity,
                &outcome.defender_losses,
            )
        } else if def_is_wild_occupier {
            let mut wd = 0i64;
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&pl_id)
            {
                for (&kind, &loss) in &outcome.defender_losses {
                    if let Some(cur) = pf.wild_occupier_garrison.get_mut(&kind) {
                        let take = (*cur).min(loss);
                        *cur -= take;
                        wd += take;
                    }
                }
                pf.wild_occupier_garrison.retain(|_, v| *v > 0);
            }
            wd
        } else {
            deduct_planet_garrison_casualties(
                world,
                &camp.defender_polity,
                &pl_id,
                &outcome.defender_losses,
            )
        };
        camp.attacker_casualties += att_dead;
        camp.defender_casualties += def_dead;
        camp.days_elapsed += 1;

        let att_remaining: i64 = if camp.uses_detached_slices {
            camp.attacker_slices.iter().map(|s| s.heads).sum()
        } else {
            att_total_heads.saturating_sub(att_dead)
        };
        let def_remaining: i64 = def_units.values().sum::<i64>().saturating_sub(def_dead);

        // Hard `control_power > 0` gate: occupation_progress_bp ONLY advances when `att_remaining > 0 && outcome.attacker_control_power > 0`!
        if att_remaining > 0 && outcome.attacker_control_power > 0 {
            if def_remaining <= 0 {
                let ctrl_step = (outcome.attacker_control_power / 25).clamp(450, 3_500) as u32;
                camp.occupation_progress_bp =
                    camp.occupation_progress_bp.saturating_add(ctrl_step).min(10_000);
            } else if outcome.attacker_engaged_power > outcome.defender_engaged_power {
                let adv_bp = round_div_i128(
                    (outcome.attacker_engaged_power - outcome.defender_engaged_power) * 1_800,
                    (outcome.attacker_engaged_power + outcome.defender_engaged_power).max(1),
                )
                .clamp(80, 950) as u32;
                camp.occupation_progress_bp =
                    camp.occupation_progress_bp.saturating_add(adv_bp).min(10_000);
            }
        }

        // Unified single-exit terminal evaluation
        if att_remaining <= 0 {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerDefeat,
            )?);
        } else if camp.occupation_progress_bp >= 10_000 {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::AttackerVictory,
            )?);
        } else if camp.days_elapsed >= 180 {
            notes.extend(conclude_ground_campaign(
                world,
                camp,
                GroundCampaignExit::Timeout,
            )?);
        } else {
            world
                .governance
                .ground_warfare
                .active_campaigns
                .insert(pl_id, camp);
        }
    }

    Ok(notes)
}

/// Monthly ground force upkeep, `GenePaladin` bio-stabilizer supply settlement (100% SFC conserved),
/// orphaned occupier repatriation, and monthly AI `InvasionTask` refresh!
pub fn settle_ground_warfare_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    // Repatriate any foreign occupier slices left on peace-returned planets (0 drift!)
    repatriate_orphaned_occupier_garrisons(world, None);

    let mut upkeep_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();
    let mut paladins_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();

    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        let Some(owner) = pf.surface_controller.clone().or_else(|| {
            world
                .galaxy
                .planets
                .get(pl_id)
                .and_then(|p| p.owner_polity.clone())
        }) else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(&owner) {
            continue;
        }
        for sl in &pf.garrison_slices {
            let cost = ((sl.heads as i128 * sl.unit_kind.spec().monthly_upkeep_mcr_per_100 as i128)
                / 100) as i64;
            *upkeep_by_polity.entry(owner.clone()).or_insert(0) += cost;
            if sl.unit_kind == GroundUnitKind::GenePaladin {
                *paladins_by_polity.entry(owner.clone()).or_insert(0) += sl.heads;
            }
        }
    }
    for (sid, slices) in &world.governance.ground_warfare.ship_ground_slices {
        let Some(OwnerId::Polity(owner)) = world.assets.ships.get(sid).map(|s| s.owner.clone())
        else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(&owner) {
            continue;
        }
        for sl in slices {
            let cost = ((sl.heads as i128 * sl.unit_kind.spec().monthly_upkeep_mcr_per_100 as i128)
                / 100) as i64;
            *upkeep_by_polity.entry(owner.clone()).or_insert(0) += cost;
            if sl.unit_kind == GroundUnitKind::GenePaladin {
                *paladins_by_polity.entry(owner.clone()).or_insert(0) += sl.heads;
            }
        }
    }

    for (pid, due_mcr) in upkeep_by_polity {
        if world.polities.get(&pid).is_none_or(|p| p.defeated) || due_mcr <= 0 {
            continue;
        }
        let pol_acc = AccountId::Polity(pid.clone());
        let pay = Milli(due_mcr).min(world.ledger.balance(&pol_acc).max(Milli::ZERO));
        if pay > Milli::ZERO {
            world.ledger.transfer(
                pol_acc,
                AccountId::Households(pid.clone()),
                pay,
                "常备陆战军团与基因禁卫月度维护薪饷",
                None,
            )?;
            if let Some(p) = world.polities.get_mut(&pid) {
                p.last_monthly_expense += pay;
            }
        }
        let fully_paid = pay.raw() * 100 >= due_mcr * 85;
        if paladins_by_polity.get(&pid).copied().unwrap_or(0) > 0 {
            world
                .governance
                .ground_warfare
                .paladin_supply_ok
                .insert(pid, fully_paid);
        }
    }

    // Refresh persistent AI InvasionTasks right before `ai::plan_month_ai` reads them!
    let ai_pids: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| {
            !p.defeated
                && matches!(p.controller, ControllerKind::Ai { .. })
                && !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
        })
        .map(|p| p.id.clone())
        .collect();
    for pid in ai_pids {
        refresh_ai_invasion_tasks_for_polity(world, &pid);
    }

    Ok(Vec::new())
}

// ============================= 8b. Persistent Event-Driven AI InvasionTask =============================

/// Returns true if `polity_id` currently has an active planetary campaign against `enemy_polity`
/// OR a persistent `AiInvasionTask` in `Transit` / `SuppressOrbit` / `Land` that is `< 90` days old.
/// Protects active ground invasions from premature AI white-peace (`06_final_design.md §3.3`)!
pub fn polity_has_active_invasion_lock(
    world: &WorldV2,
    polity_id: &str,
    enemy_polity: &str,
) -> bool {
    if world
        .governance
        .ground_warfare
        .active_campaigns
        .values()
        .any(|c| c.attacker_polity == polity_id && c.defender_polity == enemy_polity)
    {
        return true;
    }
    world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id)
        .is_some_and(|tasks| {
            tasks.iter().any(|t| {
                t.defender_polity == enemy_polity
                    && matches!(
                        t.stage,
                        AiInvasionTaskStage::Transit
                            | AiInvasionTaskStage::SuppressOrbit
                            | AiInvasionTaskStage::Land
                    )
                    && world.clock.day.saturating_sub(t.stage_started_day) < 90
            })
        })
}

/// Returns true if `fleet_id` is currently dedicated to an active `AiInvasionTask` (locked until `Land` handoff!).
pub fn fleet_is_locked_to_invasion_task(
    world: &WorldV2,
    polity_id: &str,
    fleet_id: &str,
) -> bool {
    world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id)
        .is_some_and(|tasks| {
            tasks.iter().any(|t| {
                t.assigned_fleet_id.as_deref() == Some(fleet_id)
                    && !matches!(
                        t.stage,
                        AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
                    )
            })
        })
}

fn planet_total_standing_garrison(world: &WorldV2, planet_id: &str) -> i64 {
    world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .map(|pf| pf.garrison_slices.iter().map(|s| s.heads.max(0)).sum())
        .unwrap_or(0)
}

fn polity_total_standing_garrison(world: &WorldV2, polity_id: &str) -> i64 {
    let mut sum = 0i64;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(polity_id)
            && matches!(pl.stage, ColonizationStage::Operational)
            && world
                .governance
                .ground_warfare
                .planet_forces
                .get(&pl.id)
                .and_then(|pf| pf.surface_controller.as_ref())
                .is_none()
        {
            sum += planet_total_standing_garrison(world, &pl.id);
        }
    }
    sum
}

/// Choose a theater-counter human branch tailored to a target planet & enemy (multi-branch combined arms!).
fn choose_ai_branch_for_target(
    world: &WorldV2,
    _polity_id: &str,
    target_planet_id: Option<&str>,
    defender_polity: Option<&str>,
    existing_by_kind: &BTreeMap<GroundUnitKind, i64>,
    bal: Milli,
    can_train_paladin: bool,
) -> GroundUnitKind {
    let (th, vt) = target_planet_id
        .and_then(|pid| world.galaxy.planets.get(pid))
        .map(resolve_planet_theater)
        .unwrap_or((CombatTheater::UrbanMetropolis, false));
    let facing_entropy = defender_polity == Some("inversewake_covenant");
    let paladins = existing_by_kind
        .get(&GroundUnitKind::GenePaladin)
        .copied()
        .unwrap_or(0);
    if facing_entropy && can_train_paladin && bal >= Milli::from_int(2_200) && paladins < 200 {
        return GroundUnitKind::GenePaladin;
    }
    if vt || matches!(th, CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic) {
        let rangers = existing_by_kind
            .get(&GroundUnitKind::ExoHazmatRanger)
            .copied()
            .unwrap_or(0);
        if rangers < 2_000 {
            return GroundUnitKind::ExoHazmatRanger;
        }
    }
    match th {
        CombatTheater::SubterraneanCavern => {
            let sappers = existing_by_kind
                .get(&GroundUnitKind::SubterraneanSapper)
                .copied()
                .unwrap_or(0);
            if sappers < 2_000 {
                GroundUnitKind::SubterraneanSapper
            } else {
                GroundUnitKind::VoidBreacher
            }
        }
        CombatTheater::OpenPlainsArid => {
            let armor = existing_by_kind
                .get(&GroundUnitKind::MechanizedArmor)
                .copied()
                .unwrap_or(0);
            let arty = existing_by_kind
                .get(&GroundUnitKind::SiegeArtillery)
                .copied()
                .unwrap_or(0);
            let line = existing_by_kind
                .get(&GroundUnitKind::LineInfantry)
                .copied()
                .unwrap_or(0);
            if line < 1_000 {
                GroundUnitKind::LineInfantry
            } else if armor <= arty {
                GroundUnitKind::MechanizedArmor
            } else {
                GroundUnitKind::SiegeArtillery
            }
        }
        CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic => {
            GroundUnitKind::ExoHazmatRanger
        }
        CombatTheater::UrbanMetropolis | CombatTheater::ShipCorridorZeroG => {
            let breachers = existing_by_kind
                .get(&GroundUnitKind::VoidBreacher)
                .copied()
                .unwrap_or(0);
            let line = existing_by_kind
                .get(&GroundUnitKind::LineInfantry)
                .copied()
                .unwrap_or(0);
            if breachers < 1_500 {
                GroundUnitKind::VoidBreacher
            } else if line < 2_000 {
                GroundUnitKind::LineInfantry
            } else {
                GroundUnitKind::SubterraneanSapper
            }
        }
    }
}

fn can_orbit_land_now(
    world: &WorldV2,
    attacker_polity: &str,
    planet_id: &str,
    eff_def: &str,
    sys_id: &str,
) -> bool {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    let target_is_wild_enclave = is_active_wild_enclave_planet(world, planet_id, eff_def);
    let pl_legal_owner = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.owner_polity.as_deref());
    let is_liberation = !target_is_wild_enclave
        && pl_legal_owner.is_some_and(|legal| {
            legal == attacker_polity
                || (legal != eff_def
                    && !crate::v2::military::polities_at_war(world, attacker_polity, legal))
        });
    let own_starbase_intact = is_liberation
        && sys.owner_polity.as_deref() == Some(attacker_polity)
        && sys.orbital_control_by.is_none()
        && sys.occupied_by.is_none();
    let orbit_ok = sys.orbital_control_by.as_deref() == Some(attacker_polity)
        || sys.occupied_by.as_deref() == Some(attacker_polity)
        || sys.starbase_hp <= 0
        || target_is_wild_enclave
        || own_starbase_intact;
    orbit_ok && !has_hostile_warships_in_orbit(world, attacker_polity, eff_def, sys_id)
}

/// Select the highest-priority royal fleet for an `AiInvasionTask`, excluding fleets locked to other tasks.
fn select_royal_fleet_for_task(
    world: &WorldV2,
    polity_id: &str,
    target_sys_id: &str,
    excluded_fleets: &BTreeSet<FleetId>,
) -> Option<FleetId> {
    let pol = world.polities.get(polity_id)?;
    let mut best: Option<(u8, i64, usize, FleetId)> = None;
    for flt in pol.fleets.values() {
        if flt.owner_house.is_some()
            || flt.ship_ids.is_empty()
            || excluded_fleets.contains(&flt.id)
        {
            continue;
        }
        let warships = flt
            .ship_ids
            .iter()
            .filter(|sid| {
                world.assets.ships.get(*sid).is_some_and(|s| {
                    s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                })
            })
            .count();
        if warships == 0 {
            continue;
        }
        let embarked = fleet_embarked_heads_readonly(world, &flt.ship_ids);
        let in_target = flt.system_id == target_sys_id && flt.travel_days_left == 0;
        let tier = if in_target && embarked >= 400 {
            4u8
        } else if embarked >= 400 {
            3u8
        } else if flt.system_id == pol.capital_system_id && flt.travel_days_left == 0 {
            2u8
        } else {
            1u8
        };
        let cand = (tier, embarked, warships, flt.id.clone());
        let better = match &best {
            None => true,
            Some(prev) => {
                (cand.0, cand.1, cand.2) > (prev.0, prev.1, prev.2)
                    || ((cand.0, cand.1, cand.2) == (prev.0, prev.1, prev.2) && cand.3 < prev.3)
            }
        };
        if better {
            best = Some(cand);
        }
    }
    best.map(|b| b.3)
}

/// Maintain up to 2 persistent `AiInvasionTask`s per AI polity:
/// - Slot 1: Active war conquest target OR own wild-/enemy-occupied colony liberation target;
/// - Slot 2: Hostile / raiding Wild Faction enclave purge target.
fn target_planet_defender_heads(world: &WorldV2, pl_id: &str, eff_def: &str) -> i64 {
    if is_active_wild_enclave_planet(world, pl_id, eff_def) {
        crate::v2::wild_factions::enclave_garrison_units(world, eff_def)
            .0
            .values()
            .sum()
    } else if crate::v2::wild_factions::is_wild_faction_polity(eff_def) {
        world
            .governance
            .ground_warfare
            .planet_forces
            .get(pl_id)
            .map(|pf| pf.wild_occupier_garrison.values().sum())
            .unwrap_or(0)
    } else {
        planet_total_standing_garrison(world, pl_id)
    }
}

fn required_ai_landing_heads(world: &WorldV2, pl_id: &str, eff_def: &str) -> i64 {
    let def_heads = target_planet_defender_heads(world, pl_id, eff_def);
    if def_heads <= 0 {
        return 400;
    }
    let fort = world
        .governance
        .ground_warfare
        .planet_forces
        .get(pl_id)
        .map(|pf| pf.fort_level)
        .unwrap_or(1);
    let b_days = world
        .governance
        .occupation
        .blockade_days_by_planet
        .get(pl_id)
        .copied()
        .unwrap_or(0);
    if fort == 0 || b_days >= 60 {
        ((def_heads * 9) / 10).clamp(1_000, 6_500)
    } else {
        ((def_heads * 11) / 10).clamp(1_600, 7_500)
    }
}

fn refresh_ai_invasion_tasks_for_polity(world: &mut WorldV2, polity_id: &str) {
    let Some(is_eligible_ai) = world.polities.get(polity_id).map(|p| {
        !p.defeated
            && matches!(p.controller, ControllerKind::Ai { .. })
            && !crate::v2::wild_factions::is_non_civilized_polity(polity_id)
    }) else {
        return;
    };
    if !is_eligible_ai {
        world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .remove(polity_id);
        return;
    }

    let now_day = world.clock.day;
    let mut tasks = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .remove(polity_id)
        .unwrap_or_default();

    // 1. Validate & advance existing tasks
    let mut retained: Vec<AiInvasionTask> = Vec::new();
    let mut locked_fleets: BTreeSet<FleetId> = BTreeSet::new();

    for mut task in tasks.drain(..) {
        if task.stage == AiInvasionTaskStage::Release || task.failed_attempts >= 2 {
            continue;
        }
        let eff_def = crate::v2::occupation::effective_planet_defender(world, &task.target_planet_id);
        let Some(cur_def) = eff_def else {
            continue;
        };
        if cur_def == polity_id || cur_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            continue;
        }
        if task.is_wild_crusade {
            if world
                .governance
                .wild_factions
                .factions
                .get(&cur_def)
                .is_none_or(|f| f.purged)
            {
                continue;
            }
        } else if task.is_liberation {
            task.defender_polity = cur_def.clone();
        } else if !crate::v2::military::polities_at_war(world, polity_id, &cur_def) {
            continue;
        } else {
            task.defender_polity = cur_def.clone();
        }

        // Validate assigned fleet still exists & has alive warships
        if let Some(ref fid) = task.assigned_fleet_id {
            let valid_fleet = world
                .polities
                .get(polity_id)
                .and_then(|p| p.fleets.get(fid))
                .is_some_and(|f| {
                    f.owner_house.is_none()
                        && f.ship_ids.iter().any(|sid| {
                            world.assets.ships.get(sid).is_some_and(|s| {
                                s.hp_milli > 0
                                    && crate::v2::military::is_warship(s.specs.hull_class)
                            })
                        })
                });
            if !valid_fleet {
                task.assigned_fleet_id = None;
                if matches!(
                    task.stage,
                    AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
                ) {
                    task.stage = AiInvasionTaskStage::Embark;
                    task.stage_started_day = now_day;
                }
            }
        }

        // Check active campaign handoff first
        if world
            .governance
            .ground_warfare
            .active_campaigns
            .get(&task.target_planet_id)
            .is_some_and(|c| c.attacker_polity == polity_id)
        {
            task.stage = AiInvasionTaskStage::Land;
            retained.push(task);
            continue;
        }

        // Timeout handling (Assemble/Recruit/Embark 90d; Transit/SuppressOrbit 120d)
        let age = now_day.saturating_sub(task.stage_started_day);
        if matches!(
            task.stage,
            AiInvasionTaskStage::Recruit | AiInvasionTaskStage::Embark
        ) && age > 90
        {
            task.failed_attempts = task.failed_attempts.saturating_add(1);
            if task.failed_attempts >= 2 {
                continue;
            }
            task.stage_started_day = now_day;
            task.assigned_fleet_id = None;
        } else if matches!(
            task.stage,
            AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
        ) && age > 120
        {
            task.failed_attempts = task.failed_attempts.saturating_add(1);
            if task.failed_attempts >= 2 {
                continue;
            }
            task.stage = AiInvasionTaskStage::Embark;
            task.stage_started_day = now_day;
        }

        // Assign royal fleet once troops exist or fleet already carries embarked ground units
        let standing = polity_total_standing_garrison(world, polity_id);
        if task.assigned_fleet_id.is_none() {
            if let Some(fid) =
                select_royal_fleet_for_task(world, polity_id, &task.target_system_id, &locked_fleets)
            {
                let flt_emb = world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fleets.get(&fid))
                    .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                    .unwrap_or(0);
                if flt_emb >= 400 || standing >= 400 {
                    task.assigned_fleet_id = Some(fid);
                }
            }
        }

        // Recompute stage from live fleet/troop state (assemble sufficient mass before launching!)
        let req_heads = required_ai_landing_heads(world, &task.target_planet_id, &cur_def);
        let next_stage = if let Some(ref fid) = task.assigned_fleet_id {
            let (emb, at_target) = world
                .polities
                .get(polity_id)
                .and_then(|p| p.fleets.get(fid))
                .map(|f| {
                    (
                        fleet_embarked_heads_readonly(world, &f.ship_ids),
                        f.system_id == task.target_system_id && f.travel_days_left == 0,
                    )
                })
                .unwrap_or((0, false));
            let ready_to_sail =
                emb >= req_heads || (emb >= 1_200 && standing < 500) || (req_heads <= 400 && emb >= 400);
            if at_target && emb >= 1_000 {
                // Already holding orbit at target with assault corps aboard: stay to bombard & land instead of abandoning orbit!
                AiInvasionTaskStage::SuppressOrbit
            } else if ready_to_sail {
                if at_target {
                    AiInvasionTaskStage::SuppressOrbit
                } else {
                    AiInvasionTaskStage::Transit
                }
            } else if standing >= 400 {
                AiInvasionTaskStage::Embark
            } else if emb >= 1_200 {
                if at_target {
                    AiInvasionTaskStage::SuppressOrbit
                } else {
                    AiInvasionTaskStage::Transit
                }
            } else {
                AiInvasionTaskStage::Recruit
            }
        } else if standing >= 400 {
            AiInvasionTaskStage::Embark
        } else {
            AiInvasionTaskStage::Recruit
        };
        if next_stage != task.stage {
            task.stage = next_stage;
            task.stage_started_day = now_day;
        }
        if let Some(ref fid) = task.assigned_fleet_id {
            if !matches!(
                task.stage,
                AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
            ) {
                locked_fleets.insert(fid.clone());
            }
        }
        retained.push(task);
    }

    // 2. Slot 1: War conquest OR own colony liberation task
    let has_war_or_lib = retained.iter().any(|t| !t.is_wild_crusade);
    if !has_war_or_lib && retained.len() < 2 {
        // Priority: (0 = own wild/enemy-occupied liberation, 1 = enemy planet with orbital control/starbase down, 2 = active war enemy planet)
        let mut best: Option<(u8, i64, PlanetId, SystemId, PolityId, bool)> = None;
        for pl in world.galaxy.planets.values() {
            if !matches!(pl.stage, ColonizationStage::Operational) {
                continue;
            }
            let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl.id)
            else {
                continue;
            };
            if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                continue;
            }
            let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
            let is_war_target = !crate::v2::wild_factions::is_wild_faction_polity(&eff_def)
                && crate::v2::military::polities_at_war(world, polity_id, &eff_def);
            if !is_own_lib && !is_war_target {
                continue;
            }
            let orb_ready = world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
                s.orbital_control_by.as_deref() == Some(polity_id) || s.starbase_hp <= 0
            });
            let prio = if is_own_lib {
                0u8
            } else if orb_ready {
                1u8
            } else {
                2u8
            };
            let def_heads = if crate::v2::wild_factions::is_wild_faction_polity(&eff_def) {
                world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl.id)
                    .map(|pf| pf.wild_occupier_garrison.values().sum::<i64>())
                    .unwrap_or(0)
            } else {
                planet_total_standing_garrison(world, &pl.id)
            };
            let cand = (prio, def_heads, pl.id.clone(), pl.system_id.clone(), eff_def, is_own_lib);
            let better = match &best {
                None => true,
                Some(prev) => (cand.0, cand.1, &cand.2) < (prev.0, prev.1, &prev.2),
            };
            if better {
                best = Some(cand);
            }
        }
        if let Some((_, _, target_pl, target_sys, def_pid, is_lib)) = best {
            let fid = select_royal_fleet_for_task(world, polity_id, &target_sys, &locked_fleets);
            let standing = polity_total_standing_garrison(world, polity_id);
            let flt_emb = fid
                .as_ref()
                .and_then(|id| world.polities.get(polity_id).and_then(|p| p.fleets.get(id)))
                .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                .unwrap_or(0);
            let (assigned, stage) = if flt_emb >= 400 {
                (fid, AiInvasionTaskStage::Transit)
            } else if standing >= 400 && fid.is_some() {
                (fid, AiInvasionTaskStage::Embark)
            } else {
                (None, AiInvasionTaskStage::Recruit)
            };
            if let Some(ref id) = assigned {
                locked_fleets.insert(id.clone());
            }
            let tid = world.ids.alloc("itask");
            retained.push(AiInvasionTask {
                task_id: tid,
                target_planet_id: target_pl,
                target_system_id: target_sys,
                defender_polity: def_pid,
                assigned_fleet_id: assigned,
                stage,
                created_day: now_day,
                stage_started_day: now_day,
                failed_attempts: 0,
                is_wild_crusade: false,
                is_liberation: is_lib,
            });
        }
    }

    // 3. Slot 2: Hostile / raiding Wild Faction enclave purge target
    // Only launch an Enclave Purge AFTER own wild-occupied colonies are liberated (or no own liberation pending),
    // and only with a strong crusade fleet (`>= 10` warships for third-party purges) so real colony liberations occur first!
    let has_wild_crusade = retained.iter().any(|t| t.is_wild_crusade);
    let has_own_lib_task = retained.iter().any(|t| t.is_liberation);
    if !has_wild_crusade && !has_own_lib_task && retained.len() < 2 && world.governance.wild_factions.awakened {
        let total_warships: usize = world
            .polities
            .get(polity_id)
            .map(|p| {
                p.fleets
                    .values()
                    .filter(|f| f.owner_house.is_none())
                    .flat_map(|f| f.ship_ids.iter())
                    .filter(|sid| {
                        world.assets.ships.get(*sid).is_some_and(|s| {
                            s.hp_milli > 0 && crate::v2::military::is_warship(s.specs.hull_class)
                        })
                    })
                    .count()
            })
            .unwrap_or(0);
        if total_warships >= 6 {
            let mut best_wild: Option<(u8, PolityId, PlanetId, SystemId)> = None;
            for (wf_pid, wf) in &world.governance.wild_factions.factions {
                if wf.purged {
                    continue;
                }
                let wild_held = crate::v2::wild_factions::count_wild_occupied_planets(world, wf_pid);
                let direct_hostile = wf.crusade_enemies.contains(polity_id)
                    || (wf.crusade_target_polity.as_deref() == Some(polity_id) && wf.is_active_invasion())
                    || (crate::v2::military::polities_at_war(world, polity_id, wf_pid)
                        && (wf.is_active_invasion() || wild_held > 0));
                let major_menace = (wild_held >= 2 || (wf.is_active_invasion() && wf.crusades_launched >= 2))
                    && total_warships >= 10;
                if !direct_hostile && !major_menace {
                    continue;
                }
                let prio = if direct_hostile { 0u8 } else { 1u8 };
                let cand = (
                    prio,
                    wf_pid.clone(),
                    wf.enclave_planet_id.clone(),
                    wf.enclave_system_id.clone(),
                );
                let better = match &best_wild {
                    None => true,
                    Some(prev) => (cand.0, &cand.1) < (prev.0, &prev.1),
                };
                if better {
                    best_wild = Some(cand);
                }
            }
            if let Some((_, wf_pid, enc_pl, enc_sys)) = best_wild {
                let fid = select_royal_fleet_for_task(world, polity_id, &enc_sys, &locked_fleets);
                let standing = polity_total_standing_garrison(world, polity_id);
                let flt_emb = fid
                    .as_ref()
                    .and_then(|id| world.polities.get(polity_id).and_then(|p| p.fleets.get(id)))
                    .map(|f| fleet_embarked_heads_readonly(world, &f.ship_ids))
                    .unwrap_or(0);
                let (assigned, stage) = if flt_emb >= 400 {
                    (fid, AiInvasionTaskStage::Transit)
                } else if standing >= 400 && fid.is_some() {
                    (fid, AiInvasionTaskStage::Embark)
                } else {
                    (None, AiInvasionTaskStage::Recruit)
                };
                let tid = world.ids.alloc("itask");
                retained.push(AiInvasionTask {
                    task_id: tid,
                    target_planet_id: enc_pl,
                    target_system_id: enc_sys,
                    defender_polity: wf_pid,
                    assigned_fleet_id: assigned,
                    stage,
                    created_day: now_day,
                    stage_started_day: now_day,
                    failed_attempts: 0,
                    is_wild_crusade: true,
                    is_liberation: false,
                });
            }
        }
    }

    if retained.is_empty() {
        world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .remove(polity_id);
    } else {
        world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .insert(polity_id.to_string(), retained);
    }
}

/// Fast O(active_tasks + orbital_controlled_systems) daily event-driven AI ground invasion step (`06_final_design.md §3.3`)!
/// - Whenever an AI fleet carrying embarked ground troops (`>= 400` heads) orbits an enemy operational planet,
///   own wild-occupied planet, or hostile wild enclave with cleared orbit, IMMEDIATELY emits `LaunchPlanetaryInvasion`!
/// - Moves idle embarked task fleets straight toward `target_system_id` and embarks standing troops when docked.
pub fn step_ai_daily_ground_invasions(world: &mut WorldV2) -> Vec<(Seat, SeatCommand)> {
    let mut cmds: Vec<(Seat, SeatCommand)> = Vec::new();

    // Collect ONLY AI polities with active tasks, non-Swarm orbital control, occupied colonies, or non-Swarm wars!
    let mut candidate_polities: BTreeSet<PolityId> = BTreeSet::new();
    let mut urgent_polities: BTreeSet<PolityId> = BTreeSet::new();
    for pid in world.governance.ground_warfare.ai_invasion_tasks.keys() {
        candidate_polities.insert(pid.clone());
        urgent_polities.insert(pid.clone());
    }
    for sys in world.galaxy.systems.values() {
        if let Some(ref ctrl) = sys.orbital_control_by {
            if ctrl != crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                candidate_polities.insert(ctrl.clone());
                urgent_polities.insert(ctrl.clone());
            }
        }
    }
    for (pl_id, pf) in &world.governance.ground_warfare.planet_forces {
        if pf.surface_controller.is_some() {
            if let Some(owner) = world
                .galaxy
                .planets
                .get(pl_id)
                .and_then(|p| p.owner_polity.clone())
            {
                candidate_polities.insert(owner);
            }
        }
    }
    for (pid, pol) in &world.polities {
        if pol.defeated
            || !matches!(pol.controller, ControllerKind::Ai { .. })
            || crate::v2::wild_factions::is_non_civilized_polity(pid)
        {
            continue;
        }
        // Strictly exclude `VOID_SWARM_POLITY_ID` (Swarm has zero ground-conquest targets — eliminates 55y idle CPU churn!)
        let at_non_swarm_war = pol.diplomacy.iter().any(|(oid, d)| {
            oid != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                && matches!(d, crate::v2::types::DiplomaticState::War { .. })
        });
        if at_non_swarm_war {
            candidate_polities.insert(pid.clone());
        }
    }
    if candidate_polities.is_empty() {
        return cmds;
    }

    let mut targeted_planets: BTreeSet<PlanetId> = BTreeSet::new();
    let is_refresh_tick = world.clock.day % 5 == 0;

    for pid in candidate_polities {
        let is_active_ai = world.polities.get(&pid).is_some_and(|p| {
            !p.defeated
                && matches!(p.controller, ControllerKind::Ai { .. })
                && !crate::v2::wild_factions::is_non_civilized_polity(&pid)
        });
        if !is_active_ai {
            continue;
        }

        // Refresh task stages immediately for urgent polities or every 5 days for newly opened fronts
        if is_refresh_tick || urgent_polities.contains(&pid) {
            refresh_ai_invasion_tasks_for_polity(world, &pid);
        }

        let mut used_fleets: BTreeSet<FleetId> = BTreeSet::new();

        // 1. Immediate orbital landing check across all idle royal fleets carrying >= 400 embarked ground troops
        let fleet_snapshots: Vec<(FleetId, SystemId, i64)> = world
            .polities
            .get(&pid)
            .map(|p| {
                p.fleets
                    .values()
                    .filter(|f| {
                        f.owner_house.is_none()
                            && f.travel_days_left == 0
                            && !f.ship_ids.is_empty()
                    })
                    .map(|f| {
                        (
                            f.id.clone(),
                            f.system_id.clone(),
                            fleet_embarked_heads_readonly(world, &f.ship_ids),
                        )
                    })
                    .filter(|(_, _, emb)| *emb >= 400)
                    .collect()
            })
            .unwrap_or_default();

        for (fid, sys_id, emb) in fleet_snapshots {
            if used_fleets.contains(&fid) {
                continue;
            }
            let Some(pl_ids) = world
                .galaxy
                .systems
                .get(&sys_id)
                .map(|s| s.planet_ids.clone())
            else {
                continue;
            };
            for pl_id in pl_ids {
                if world
                    .governance
                    .ground_warfare
                    .active_campaigns
                    .contains_key(&pl_id)
                    || targeted_planets.contains(&pl_id)
                {
                    continue;
                }
                let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl_id)
                else {
                    continue;
                };
                if eff_def == pid || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                    continue;
                }
                let is_enclave = is_active_wild_enclave_planet(world, &pl_id, &eff_def);
                let pl_info = world
                    .galaxy
                    .planets
                    .get(&pl_id)
                    .map(|p| (matches!(p.stage, ColonizationStage::Operational), p.owner_polity.clone()));
                let Some((is_op, legal_owner)) = pl_info else {
                    continue;
                };
                if !is_op && !is_enclave {
                    continue;
                }
                let is_own_lib = legal_owner.as_deref() == Some(pid.as_str());
                let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
                let is_war_enemy = !is_wild_def
                    && crate::v2::military::polities_at_war(world, &pid, &eff_def);
                let is_hostile_enclave = is_enclave
                    && (world
                        .governance
                        .wild_factions
                        .factions
                        .get(&eff_def)
                        .is_some_and(|wf| {
                            wf.crusade_enemies.contains(&pid)
                                || wf.crusade_target_polity.as_deref() == Some(pid.as_str())
                                || wf.is_active_invasion()
                        })
                        || world
                            .governance
                            .ground_warfare
                            .ai_invasion_tasks
                            .get(&pid)
                            .is_some_and(|ts| ts.iter().any(|t| t.target_planet_id == pl_id)));

                if !(is_own_lib || is_war_enemy || is_hostile_enclave) {
                    continue;
                }
                if !can_orbit_land_now(world, &pid, &pl_id, &eff_def, &sys_id) {
                    continue;
                }

                // Prevent 400-man suicide landings against 4,000-man fortified worlds: bombard while understrength!
                let req_heads = required_ai_landing_heads(world, &pl_id, &eff_def);
                let b_days = world
                    .governance
                    .occupation
                    .blockade_days_by_planet
                    .get(&pl_id)
                    .copied()
                    .unwrap_or(0);
                let strong_enough = emb >= req_heads
                    || (b_days >= 90 && emb >= (req_heads * 7) / 10)
                    || (req_heads <= 400 && emb >= 400);
                if !strong_enough {
                    if world
                        .galaxy
                        .systems
                        .get(&sys_id)
                        .is_some_and(|s| s.orbital_control_by.as_deref() == Some(pid.as_str()))
                    {
                        world
                            .governance
                            .occupation
                            .orbital_stances
                            .insert(sys_id.clone(), OrbitalStance::HeavySiege);
                    }
                    continue;
                }

                cmds.push((
                    Seat::Lord {
                        polity_id: pid.clone(),
                    },
                    SeatCommand::LaunchPlanetaryInvasion {
                        planet_id: pl_id.clone(),
                        attacker_fleet_id: fid.clone(),
                    },
                ));
                used_fleets.insert(fid.clone());
                targeted_planets.insert(pl_id);
                break;
            }
        }

        // 2. Move idle embarked task fleets toward `target_system_id`, embark docked garrison troops, & set orbital bombard
        let tasks_snap = world
            .governance
            .ground_warfare
            .ai_invasion_tasks
            .get(&pid)
            .cloned()
            .unwrap_or_default();
        for task in tasks_snap {
            if matches!(
                task.stage,
                AiInvasionTaskStage::Land | AiInvasionTaskStage::Release
            ) {
                continue;
            }
            let Some(fid) = task.assigned_fleet_id.clone() else {
                continue;
            };
            if used_fleets.contains(&fid) {
                continue;
            }
            let Some((flt_sys, flt_ships, travel_left)) = world
                .polities
                .get(&pid)
                .and_then(|p| p.fleets.get(&fid))
                .map(|f| (f.system_id.clone(), f.ship_ids.clone(), f.travel_days_left))
            else {
                continue;
            };
            if travel_left > 0 || flt_ships.is_empty() {
                continue;
            }
            let emb = fleet_embarked_heads_readonly(world, &flt_ships);
            let req_heads =
                required_ai_landing_heads(world, &task.target_planet_id, &task.defender_polity);
            let ready_for_transit = matches!(
                task.stage,
                AiInvasionTaskStage::Transit | AiInvasionTaskStage::SuppressOrbit
            ) && (emb >= req_heads || emb >= 1_200 || (req_heads <= 400 && emb >= 400));
            if ready_for_transit {
                if flt_sys != task.target_system_id {
                    let min_fuel_bp = flt_ships
                        .iter()
                        .filter_map(|sid| world.assets.ships.get(sid))
                        .filter(|s| s.hp_milli > 0)
                        .map(|s| s.fuel_ratio_bp)
                        .min()
                        .unwrap_or(0);
                    let dest_sys = if min_fuel_bp == 0 {
                        world
                            .polities
                            .get(&pid)
                            .map(|p| p.capital_system_id.clone())
                            .unwrap_or_else(|| task.target_system_id.clone())
                    } else {
                        task.target_system_id.clone()
                    };
                    if dest_sys != flt_sys {
                        cmds.push((
                            Seat::Lord {
                                polity_id: pid.clone(),
                            },
                            SeatCommand::MoveFleet {
                                fleet_id: fid.clone(),
                                destination: dest_sys,
                            },
                        ));
                        used_fleets.insert(fid);
                    }
                } else {
                    // Already at target system: enable HeavySiege/SelectiveBombard when holding orbit against fortified worlds!
                    let has_orb = world
                        .galaxy
                        .systems
                        .get(&task.target_system_id)
                        .is_some_and(|s| s.orbital_control_by.as_deref() == Some(pid.as_str()));
                    let fort = world
                        .governance
                        .ground_warfare
                        .planet_forces
                        .get(&task.target_planet_id)
                        .map(|pf| pf.fort_level)
                        .unwrap_or(1);
                    if has_orb && fort >= 1 {
                        world
                            .governance
                            .occupation
                            .orbital_stances
                            .entry(task.target_system_id.clone())
                            .or_insert(if fort >= 2 {
                                OrbitalStance::HeavySiege
                            } else {
                                OrbitalStance::SelectiveBombard
                            });
                    }
                }
            } else if task.stage == AiInvasionTaskStage::Embark {
                // If docked at a friendly planet with standing garrison, embark immediately; else move to garrison planet!
                let mut embarked_here = false;
                if let Some(sys_pl_ids) = world
                    .galaxy
                    .systems
                    .get(&flt_sys)
                    .map(|s| s.planet_ids.clone())
                {
                    for g_pl in sys_pl_ids {
                        let own_unocc = world.galaxy.planets.get(&g_pl).is_some_and(|p| {
                            p.owner_polity.as_deref() == Some(pid.as_str())
                                && matches!(p.stage, ColonizationStage::Operational)
                        }) && world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(&g_pl)
                            .and_then(|pf| pf.surface_controller.as_ref())
                            .is_none();
                        if !own_unocc {
                            continue;
                        }
                        if let Some((kind, heads)) = world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(&g_pl)
                            .and_then(|pf| {
                                pf.garrison_slices
                                    .iter()
                                    .find(|s| s.heads >= 100)
                                    .map(|s| (s.unit_kind, s.heads))
                            })
                        {
                            if let Some(ship_id) = flt_ships.iter().find(|sid| {
                                world.assets.ships.get(*sid).is_some_and(|s| {
                                    s.hp_milli > 0
                                        && crate::v2::military::is_warship(s.specs.hull_class)
                                }) && fleet_embarked_heads_readonly(world, &[(*sid).clone()])
                                    < 4_500
                            }) {
                                let take = if kind == GroundUnitKind::GenePaladin {
                                    heads.min(200)
                                } else {
                                    heads.min(2_000)
                                };
                                cmds.push((
                                    Seat::Lord {
                                        polity_id: pid.clone(),
                                    },
                                    SeatCommand::EmbarkGroundForces {
                                        planet_id: g_pl,
                                        ship_id: ship_id.clone(),
                                        unit_kind: kind.as_str().to_string(),
                                        heads: take,
                                    },
                                ));
                                used_fleets.insert(fid.clone());
                                embarked_here = true;
                                break;
                            }
                        }
                    }
                }
                if !embarked_here {
                    // Move assigned fleet to a friendly planet that has >= 400 standing garrison ready for pickup!
                    if let Some(pickup_sys) = world
                        .galaxy
                        .planets
                        .values()
                        .find(|p| {
                            p.owner_polity.as_deref() == Some(pid.as_str())
                                && matches!(p.stage, ColonizationStage::Operational)
                                && world
                                    .governance
                                    .ground_warfare
                                    .planet_forces
                                    .get(&p.id)
                                    .and_then(|pf| pf.surface_controller.as_ref())
                                    .is_none()
                                && planet_total_standing_garrison(world, &p.id) >= 400
                        })
                        .map(|p| p.system_id.clone())
                    {
                        if pickup_sys != flt_sys {
                            cmds.push((
                                Seat::Lord {
                                    polity_id: pid.clone(),
                                },
                                SeatCommand::MoveFleet {
                                    fleet_id: fid.clone(),
                                    destination: pickup_sys,
                                },
                            ));
                            used_fleets.insert(fid);
                        }
                    }
                }
            }
        }
    }

    cmds
}

/// Pure-Rust AI monthly planner (called inside Rayon `plan_month_ai` over read-only `&WorldV2`):
/// Uses persistent `AiInvasionTask`s (maintained by `settle_ground_warfare_month` / `step_ai_daily_ground_invasions`)
/// to recruit theater-counter units, embark assault troops onto assigned royal fleets, and launch cleared invasions.
pub fn plan_ai_lord_ground_warfare_commands(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let Some(pol) = world.polities.get(polity_id) else {
        return cmds;
    };
    if pol.defeated || crate::v2::wild_factions::is_non_civilized_polity(polity_id) {
        return cmds;
    }
    let tasks = world
        .governance
        .ground_warfare
        .ai_invasion_tasks
        .get(polity_id);
    let primary_task = tasks.and_then(|v| v.first());
    let has_active_task = primary_task.is_some();

    let bal = world.ledger.balance(&AccountId::Polity(polity_id.to_string()));
    let min_bal = if has_active_task {
        Milli::from_int(350)
    } else {
        Milli::from_int(800)
    };

    // Aggregate polity-wide standing + embarked branch counts for combined-arms balance
    let mut existing_by_kind: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(polity_id) {
            if let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl.id) {
                if pf.surface_controller.is_none() {
                    for sl in &pf.garrison_slices {
                        *existing_by_kind.entry(sl.unit_kind).or_insert(0) += sl.heads;
                    }
                }
            }
        }
    }
    for (sid, slices) in &world.governance.ground_warfare.ship_ground_slices {
        if world
            .assets
            .ships
            .get(sid)
            .is_some_and(|s| s.owner == OwnerId::Polity(polity_id.to_string()) && s.hp_milli > 0)
        {
            for sl in slices {
                *existing_by_kind.entry(sl.unit_kind).or_insert(0) += sl.heads;
            }
        }
    }
    let total_standing: i64 = polity_total_standing_garrison(world, polity_id);

    // 1. Recruit theater-counter units on capital (plus a second reserve-rich colony when an InvasionTask is active!)
    if bal >= min_bal {
        let mut recruit_planets: Vec<PlanetId> = vec![pol.capital_planet_id.clone()];
        if has_active_task {
            if let Some(extra_pl) = world
                .galaxy
                .planets
                .values()
                .filter(|p| {
                    p.id != pol.capital_planet_id
                        && p.owner_polity.as_deref() == Some(polity_id)
                        && matches!(p.stage, ColonizationStage::Operational)
                        && world
                            .governance
                            .ground_warfare
                            .planet_forces
                            .get(&p.id)
                            .and_then(|pf| pf.surface_controller.as_ref())
                            .is_none()
                })
                .max_by_key(|p| {
                    pol.pop_pools
                        .get(&p.id)
                        .map(|pp| pp.naval_reserve_persons)
                        .unwrap_or(0)
                })
            {
                recruit_planets.push(extra_pl.id.clone());
            }
        }

        let target_standing_cap = if has_active_task { 12_000 } else { 5_000 };
        for r_pid in recruit_planets {
            if total_standing >= target_standing_cap {
                break;
            }
            let avail_res = pol
                .pop_pools
                .get(&r_pid)
                .map(|pp| pp.naval_reserve_persons)
                .unwrap_or(0);
            let min_res = if has_active_task { 1_500 } else { 4_000 };
            if avail_res < min_res {
                continue;
            }
            let pf = world.governance.ground_warfare.planet_forces.get(&r_pid);
            let q_len = pf.map(|f| f.training_queue.len()).unwrap_or(0);
            if q_len >= if has_active_task { 2 } else { 1 } {
                continue;
            }
            let has_paladin_q = pf.is_some_and(|f| {
                f.training_queue
                    .iter()
                    .any(|o| o.unit_kind == GroundUnitKind::GenePaladin)
            });
            let pick = if let Some(task) = primary_task {
                choose_ai_branch_for_target(
                    world,
                    polity_id,
                    Some(&task.target_planet_id),
                    Some(&task.defender_polity),
                    &existing_by_kind,
                    bal,
                    !has_paladin_q,
                )
            } else {
                let existing_pal = existing_by_kind
                    .get(&GroundUnitKind::GenePaladin)
                    .copied()
                    .unwrap_or(0);
                if bal >= Milli::from_int(2_800) && existing_pal < 200 && !has_paladin_q {
                    GroundUnitKind::GenePaladin
                } else {
                    choose_ai_branch_for_target(
                        world,
                        polity_id,
                        Some(&r_pid),
                        None,
                        &existing_by_kind,
                        bal,
                        !has_paladin_q,
                    )
                }
            };
            let batch_k = if has_active_task
                && pick != GroundUnitKind::GenePaladin
                && avail_res >= 4_000
                && bal >= Milli::from_int(1_200)
            {
                2
            } else {
                1
            };
            cmds.push((
                Seat::Lord {
                    polity_id: polity_id.to_string(),
                },
                SeatCommand::RecruitGroundRegiment {
                    planet_id: r_pid,
                    unit_kind: pick.as_str().to_string(),
                    count_k: batch_k,
                },
            ));
        }
    }

    // 2. Embark trained assault forces onto docked royal warships (up to 3 ships/month so battle fleets carry real landing corps!)
    let mut preferred_ships: Vec<ShipId> = Vec::new();
    if let Some(ts) = tasks {
        for task in ts {
            if let Some(ref fid) = task.assigned_fleet_id {
                if let Some(flt) = pol.fleets.get(fid) {
                    if flt.travel_days_left == 0 {
                        preferred_ships.extend(flt.ship_ids.iter().cloned());
                    }
                }
            }
        }
    }

    let mut embarked_batches = 0u8;
    let mut used_embark_ships: BTreeSet<ShipId> = BTreeSet::new();
    for pl in world.galaxy.planets.values() {
        if embarked_batches >= 3 {
            break;
        }
        if pl.owner_polity.as_deref() != Some(polity_id)
            || !matches!(pl.stage, ColonizationStage::Operational)
        {
            continue;
        }
        let Some(pf) = world.governance.ground_warfare.planet_forces.get(&pl.id) else {
            continue;
        };
        if pf.surface_controller.is_some() || pf.garrison_slices.is_empty() {
            continue;
        }
        let pl_garr: i64 = pf.garrison_slices.iter().map(|s| s.heads.max(0)).sum();
        let home_reserve_floor = if pl.id == pol.capital_planet_id && !has_active_task {
            2_000
        } else {
            1_000
        };
        if pl_garr <= home_reserve_floor {
            continue;
        }
        let mut avail_to_embark = pl_garr - home_reserve_floor;
        let mut candidate_ships: Vec<ShipId> = preferred_ships
            .iter()
            .filter_map(|sid| world.assets.ships.get(sid))
            .filter(|s| {
                s.hp_milli > 0
                    && !used_embark_ships.contains(&s.id)
                    && s.owner == OwnerId::Polity(polity_id.to_string())
                    && crate::v2::military::is_warship(s.specs.hull_class)
                    && matches!(&s.location, LocationId::System(sid) if sid == &pl.system_id)
                    && fleet_embarked_heads_readonly(world, &[s.id.clone()]) < 4_500
            })
            .map(|s| s.id.clone())
            .collect();
        if candidate_ships.is_empty() {
            candidate_ships = world
                .assets
                .ships
                .values()
                .filter(|s| {
                    s.hp_milli > 0
                        && !used_embark_ships.contains(&s.id)
                        && s.owner == OwnerId::Polity(polity_id.to_string())
                        && crate::v2::military::is_warship(s.specs.hull_class)
                        && matches!(&s.location, LocationId::System(sid) if sid == &pl.system_id)
                        && fleet_embarked_heads_readonly(world, &[s.id.clone()]) < 3_000
                })
                .map(|s| s.id.clone())
                .take(2)
                .collect();
        }
        for ship_id in candidate_ships {
            if embarked_batches >= 3 || avail_to_embark < 500 {
                break;
            }
            let pick_slice = if has_active_task {
                pf.garrison_slices.iter().find(|s| s.heads >= 100)
            } else {
                pf.garrison_slices
                    .iter()
                    .find(|s| {
                        matches!(
                            s.unit_kind,
                            GroundUnitKind::GenePaladin
                                | GroundUnitKind::VoidBreacher
                                | GroundUnitKind::ExoHazmatRanger
                                | GroundUnitKind::MechanizedArmor
                                | GroundUnitKind::SiegeArtillery
                                | GroundUnitKind::SubterraneanSapper
                        ) && s.heads >= 100
                    })
                    .or_else(|| pf.garrison_slices.iter().find(|s| s.heads >= 100))
            };
            if let Some(sl) = pick_slice {
                let take = if sl.unit_kind == GroundUnitKind::GenePaladin {
                    sl.heads.min(200)
                } else {
                    sl.heads.min(avail_to_embark).min(2_000)
                };
                if take >= 100 {
                    cmds.push((
                        Seat::Lord {
                            polity_id: polity_id.to_string(),
                        },
                        SeatCommand::EmbarkGroundForces {
                            planet_id: pl.id.clone(),
                            ship_id: ship_id.clone(),
                            unit_kind: sl.unit_kind.as_str().to_string(),
                            heads: take,
                        },
                    ));
                    used_embark_ships.insert(ship_id);
                    avail_to_embark -= take;
                    embarked_batches += 1;
                }
            }
        }
    }

    // 3. Fallback immediate invasion launch check (covers war targets, self-liberations, and wild enclaves!)
    for flt in pol.fleets.values() {
        if flt.owner_house.is_some() || flt.travel_days_left > 0 || flt.ship_ids.is_empty() {
            continue;
        }
        let embarked_heads = fleet_embarked_heads_readonly(world, &flt.ship_ids);
        if embarked_heads < 400 {
            continue;
        }
        let Some(sys) = world.galaxy.systems.get(&flt.system_id) else {
            continue;
        };
        for pl_id in &sys.planet_ids {
            if world
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(pl_id)
            {
                continue;
            }
            let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, pl_id)
            else {
                continue;
            };
            if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                continue;
            }
            let Some(pl) = world.galaxy.planets.get(pl_id) else {
                continue;
            };
            let is_enclave = is_active_wild_enclave_planet(world, pl_id, &eff_def);
            if !matches!(pl.stage, ColonizationStage::Operational) && !is_enclave {
                continue;
            }
            let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
            let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
            let is_war_enemy =
                !is_wild_def && crate::v2::military::polities_at_war(world, polity_id, &eff_def);
            if !(is_own_lib || is_war_enemy || is_enclave) {
                continue;
            }
            if !can_orbit_land_now(world, polity_id, pl_id, &eff_def, &flt.system_id) {
                continue;
            }
            cmds.push((
                Seat::Lord {
                    polity_id: polity_id.to_string(),
                },
                SeatCommand::LaunchPlanetaryInvasion {
                    planet_id: pl_id.clone(),
                    attacker_fleet_id: flt.id.clone(),
                },
            ));
            return cmds;
        }
    }
    cmds
}

// ============================= 9. Projected Views (Zero JS Math) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundUnitCatalogRow {
    pub unit_kind: String,
    pub label_zh: String,
    pub attack_per_100: i64,
    pub defense_per_100: i64,
    pub control_per_100: i64,
    pub frontage_per_100: i64,
    pub train_days: u32,
    pub recruit_cost_cr: i64,
    pub vacuum_sealed: bool,
    pub entropy_immune: bool,
    pub corridor_deployable: bool,
    pub role_summary_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanetGarrisonSummary {
    pub planet_id: String,
    pub planet_name: String,
    pub theater: String,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    #[serde(default)]
    pub frontage_limit: i64,
    pub fort_level: u8,
    pub total_garrison_heads: i64,
    pub units_summary_zh: String,
    pub training_count: usize,
    pub free_reserve_persons: i64,
    #[serde(default)]
    pub readiness_label_zh: String,
    #[serde(default)]
    pub recommended_unit_kind: String,
    #[serde(default)]
    pub recommended_unit_label_zh: String,
    #[serde(default)]
    pub recommended_adapt_bp: i64,
    #[serde(default)]
    pub recommended_reason_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInvasionTargetPreview {
    pub planet_id: String,
    pub planet_name: String,
    pub system_id: String,
    pub system_name: String,
    pub defender_polity: String,
    pub defender_name: String,
    pub is_wild_enclave: bool,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    pub frontage_limit: i64,
    pub fort_level: u8,
    pub defender_heads: i64,
    pub defender_summary_zh: String,
    pub best_fleet_id: Option<String>,
    pub best_fleet_name: String,
    pub fleet_in_orbit: bool,
    pub attacker_embarked_heads: i64,
    pub estimated_win_bp: u32,
    pub win_verdict_zh: String,
    pub recommended_counter_branch: String,
    pub recommended_counter_label_zh: String,
    pub tactical_advice_zh: String,
    pub can_launch_now: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundCounterTip {
    pub theater_or_rule_zh: String,
    pub frontage_note_zh: String,
    pub winners_zh: String,
    pub avoid_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGroundCampaign {
    pub campaign_id: String,
    pub planet_id: String,
    pub planet_name: String,
    pub attacker_polity: String,
    pub defender_polity: String,
    pub theater_label_zh: String,
    pub vacuum_toxic: bool,
    pub days_elapsed: u32,
    pub occupation_progress_pct: u32,
    pub attacker_casualties: i64,
    pub defender_casualties: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewGroundWarfareSummary {
    pub doctrine: GroundDoctrineConfig,
    pub paladin_supply_ok: bool,
    pub total_standing_heads: i64,
    pub total_gene_paladins: i64,
    pub total_embarked_heads: i64,
    pub catalog: Vec<ViewGroundUnitCatalogRow>,
    pub garrisons: Vec<ViewPlanetGarrisonSummary>,
    pub active_campaigns: Vec<ViewGroundCampaign>,
    #[serde(default)]
    pub invasion_previews: Vec<ViewInvasionTargetPreview>,
    #[serde(default)]
    pub counter_matrix: Vec<ViewGroundCounterTip>,
}

/// Pure-Rust optimal branch advisor for a given `(CombatTheater, vacuum_toxic)` pair (zero JS heuristics!).
pub fn recommend_best_branch_for_theater(
    theater: CombatTheater,
    vacuum_toxic: bool,
    facing_entropy_or_corridor: bool,
) -> (GroundUnitKind, i64, String) {
    if facing_entropy_or_corridor {
        return (
            GroundUnitKind::GenePaladin,
            theater_adaptability_bp(GroundUnitKind::GenePaladin, theater) as i64,
            "狭廊高密接舷 / 抗裂隙熵蚀恐惧：曜髓基因禁卫免疫士气冲击且狭廊战力拉满".into(),
        );
    }
    if vacuum_toxic {
        return (
            GroundUnitKind::ExoHazmatRanger,
            round_div_i128(
                theater_adaptability_bp(GroundUnitKind::ExoHazmatRanger, theater)
                    * vacuum_survival_bp(GroundUnitKind::ExoHazmatRanger, true),
                10_000,
            ) as i64,
            "真空/毒瘴独立生存门禁生效：全密封极境游骑兵享有 1.10× 环境优势，未密封步兵攻防暴跌至 35%".into(),
        );
    }
    match theater {
        CombatTheater::ShipCorridorZeroG => (
            GroundUnitKind::VoidBreacher,
            theater_adaptability_bp(GroundUnitKind::VoidBreacher, theater) as i64,
            "舰内狭廊（战宽6，禁止装甲/重炮）：破壁突击队 1.50× 或曜髓基因禁卫 1.55× 主宰通道".into(),
        ),
        CombatTheater::OpenPlainsArid => (
            GroundUnitKind::MechanizedArmor,
            theater_adaptability_bp(GroundUnitKind::MechanizedArmor, theater) as i64,
            "开阔平原（战宽40）：岩盾重装装甲团 1.40× 配远震重炮 1.35× 形成碾压火力，反杀开阔地基因禁卫".into(),
        ),
        CombatTheater::ExtremeCold | CombatTheater::ExtremeHeatVolcanic => (
            GroundUnitKind::ExoHazmatRanger,
            theater_adaptability_bp(GroundUnitKind::ExoHazmatRanger, theater) as i64,
            "极端寒热战区：寂空极境游骑兵 1.40–1.45× 全天候恒温适配，远胜常规步军".into(),
        ),
        CombatTheater::SubterraneanCavern => (
            GroundUnitKind::SubterraneanSapper,
            theater_adaptability_bp(GroundUnitKind::SubterraneanSapper, theater) as i64,
            "地下溶洞（战宽18）：穴城工兵旅 1.55× 坑道爆破，专克重装机甲与装甲团".into(),
        ),
        CombatTheater::UrbanMetropolis => (
            GroundUnitKind::LineInfantry,
            theater_adaptability_bp(GroundUnitKind::LineInfantry, theater) as i64,
            "温带都市（战宽30）：驻界步军 1.15× 高控地性价比稳守蜂巢巷战，可混编工兵防装甲".into(),
        ),
    }
}

pub fn project_ground_warfare_summary(world: &WorldV2, polity_id: &str) -> ViewGroundWarfareSummary {
    let book = &world.governance.ground_warfare;
    let doctrine = book.doctrines.get(polity_id).cloned().unwrap_or_default();
    let paladin_supply_ok = book.paladin_supply_ok.get(polity_id).copied().unwrap_or(true);

    let catalog = GroundUnitKind::HUMAN_BRANCHES
        .iter()
        .map(|&k| {
            let sp = k.spec();
            ViewGroundUnitCatalogRow {
                unit_kind: k.as_str().to_string(),
                label_zh: sp.label_zh.to_string(),
                attack_per_100: sp.attack_per_100,
                defense_per_100: sp.defense_per_100,
                control_per_100: sp.control_per_100,
                frontage_per_100: sp.frontage_per_100,
                train_days: sp.train_days,
                recruit_cost_cr: sp.recruit_cost_mcr / 1_000,
                vacuum_sealed: sp.vacuum_sealed,
                entropy_immune: sp.entropy_immune,
                corridor_deployable: sp.corridor_deployable,
                role_summary_zh: sp.role_summary_zh.to_string(),
            }
        })
        .collect();

    let mut total_standing_heads = 0i64;
    let mut total_gene_paladins = 0i64;
    let mut garrisons = Vec::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || !matches!(pl.stage, ColonizationStage::Operational)
        {
            continue;
        }
        let (th, vt) = resolve_planet_theater(pl);
        let pf = book.planet_forces.get(&pl.id);
        let mut by_kind: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
        if let Some(f) = pf {
            for sl in &f.garrison_slices {
                *by_kind.entry(sl.unit_kind).or_insert(0) += sl.heads;
            }
        }
        let tot: i64 = by_kind.values().sum();
        total_standing_heads += tot;
        total_gene_paladins += by_kind.get(&GroundUnitKind::GenePaladin).copied().unwrap_or(0);
        let units_summary_zh = if by_kind.is_empty() {
            "暂无常备整编军团".to_string()
        } else {
            by_kind
                .iter()
                .map(|(k, h)| format!("{}×{}", k.spec().label_zh, h))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let free_res = world
            .polities
            .get(polity_id)
            .and_then(|p| p.pop_pools.get(&pl.id))
            .map(|pp| pp.naval_reserve_persons)
            .unwrap_or(0);
        let (rec_kind, rec_adapt_bp, rec_reason) = recommend_best_branch_for_theater(th, vt, false);
        let readiness = if tot >= 4_000 {
            "防务稳固"
        } else if tot >= 1_000 {
            "兵力偏薄"
        } else {
            "空虚待编"
        };
        garrisons.push(ViewPlanetGarrisonSummary {
            planet_id: pl.id.clone(),
            planet_name: pl.name.clone(),
            theater: th.as_str().to_string(),
            theater_label_zh: th.label_zh().to_string(),
            vacuum_toxic: vt,
            frontage_limit: th.default_frontage_limit(),
            fort_level: pf.map(|f| f.fort_level).unwrap_or(1),
            total_garrison_heads: tot,
            units_summary_zh,
            training_count: pf.map(|f| f.training_queue.len()).unwrap_or(0),
            free_reserve_persons: free_res,
            readiness_label_zh: readiness.to_string(),
            recommended_unit_kind: rec_kind.as_str().to_string(),
            recommended_unit_label_zh: rec_kind.spec().label_zh.to_string(),
            recommended_adapt_bp: rec_adapt_bp,
            recommended_reason_zh: rec_reason,
        });
    }

    let mut total_embarked_heads = 0i64;
    for (sid, slices) in &book.ship_ground_slices {
        if world
            .assets
            .ships
            .get(sid)
            .is_some_and(|s| s.owner == OwnerId::Polity(polity_id.to_string()) && s.hp_milli > 0)
        {
            for sl in slices {
                total_embarked_heads += sl.heads;
                if sl.unit_kind == GroundUnitKind::GenePaladin {
                    total_gene_paladins += sl.heads;
                }
            }
        }
    }

    let active_campaigns = book
        .active_campaigns
        .values()
        .filter(|c| c.attacker_polity == polity_id || c.defender_polity == polity_id)
        .map(|c| ViewGroundCampaign {
            campaign_id: c.campaign_id.clone(),
            planet_id: c.planet_id.clone(),
            planet_name: world
                .galaxy
                .planets
                .get(&c.planet_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| c.planet_id.clone()),
            attacker_polity: c.attacker_polity.clone(),
            defender_polity: c.defender_polity.clone(),
            theater_label_zh: c.theater.label_zh().to_string(),
            vacuum_toxic: c.vacuum_toxic,
            days_elapsed: c.days_elapsed,
            occupation_progress_pct: (c.occupation_progress_bp / 100).min(100),
            attacker_casualties: c.attacker_casualties,
            defender_casualties: c.defender_casualties,
        })
        .collect();

    // Auto-calculate Invasion Previews for hostile enemy planets & active Wild Faction enclaves (zero JS math!)
    let mut invasion_previews = Vec::new();
    let own_fleets: Vec<&crate::v2::types::FleetV2> = world
        .polities
        .get(polity_id)
        .map(|p| {
            p.fleets
                .values()
                .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut target_planets: Vec<(u8, &PlanetNode, String, bool)> = Vec::new();
    for pl in world.galaxy.planets.values() {
        let Some(eff_def) = crate::v2::occupation::effective_planet_defender(world, &pl.id) else {
            continue;
        };
        if eff_def == polity_id || eff_def == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
            continue;
        }
        let is_own_lib = pl.owner_polity.as_deref() == Some(polity_id);
        let is_wild_enclave = is_active_wild_enclave_planet(world, &pl.id, &eff_def);
        let is_wild_def = crate::v2::wild_factions::is_wild_faction_polity(&eff_def);
        let at_war = crate::v2::military::polities_at_war(world, polity_id, &eff_def);
        if is_own_lib && matches!(pl.stage, ColonizationStage::Operational) {
            target_planets.push((0, pl, eff_def, false));
        } else if is_wild_enclave {
            target_planets.push((if at_war { 1 } else { 2 }, pl, eff_def, true));
        } else if (at_war || is_wild_def) && matches!(pl.stage, ColonizationStage::Operational) {
            target_planets.push((1, pl, eff_def, false));
        }
    }
    target_planets.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));

    for (_, pl, def_pid, is_wild_enclave) in target_planets.into_iter().take(6) {
        let (th, vt) = resolve_planet_theater(pl);
        let def_is_wild_occupier =
            !is_wild_enclave && crate::v2::wild_factions::is_wild_faction_polity(&def_pid);
        let (def_units, fort_lvl) = if is_wild_enclave {
            crate::v2::wild_factions::enclave_garrison_units(world, &def_pid)
        } else if def_is_wild_occupier {
            book.planet_forces
                .get(&pl.id)
                .map(|pf| (pf.wild_occupier_garrison.clone(), pf.fort_level))
                .unwrap_or_else(|| (BTreeMap::new(), 1))
        } else {
            let mut m = BTreeMap::new();
            let mut fort = 1u8;
            if let Some(pf) = book.planet_forces.get(&pl.id) {
                fort = pf.fort_level;
                for sl in &pf.garrison_slices {
                    if sl.heads > 0 {
                        *m.entry(sl.unit_kind).or_insert(0) += sl.heads;
                    }
                }
            }
            (m, fort)
        };
        let def_heads: i64 = def_units.values().sum();
        let def_summary = if def_units.is_empty() {
            "无守军编制".to_string()
        } else {
            def_units
                .iter()
                .map(|(k, h)| format!("{}×{}", k.spec().label_zh, h))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let has_dread = def_units.keys().any(|k| k.spec().inflicts_entropy_dread);
        let (rec_branch, _, rec_reason) = recommend_best_branch_for_theater(th, vt, has_dread);

        // Pick best viewer fleet (prefer one already in orbit with embarked forces, else fleet with most embarked forces)
        let best_flt = own_fleets
            .iter()
            .map(|f| {
                let in_orb = f.system_id == pl.system_id && f.travel_days_left == 0;
                let mut units: BTreeMap<GroundUnitKind, i64> = BTreeMap::new();
                for sid in &f.ship_ids {
                    if let Some(slices) = book.ship_ground_slices.get(sid) {
                        for sl in slices {
                            if sl.heads > 0 {
                                *units.entry(sl.unit_kind).or_insert(0) += sl.heads;
                            }
                        }
                    } else if let Some(cohorts) = world.assets.ship_cohorts.get(sid) {
                        let mar: i64 = cohorts
                            .iter()
                            .filter(|c| c.role == ShipCohortRole::Marine && c.persons > 0)
                            .map(|c| c.persons)
                            .sum();
                        if mar > 0 {
                            *units.entry(GroundUnitKind::VoidBreacher).or_insert(0) += mar;
                        }
                    }
                }
                let heads: i64 = units.values().sum();
                (in_orb, heads, *f, units)
            })
            .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let (best_fid, best_fname, in_orbit, att_heads, att_units) = match best_flt {
            Some((orb, h, f, u)) => (Some(f.id.clone()), f.name.clone(), orb, h, u),
            None => (None, "暂无主力舰队".into(), false, 0, BTreeMap::new()),
        };

        let mut dry_att_rem = BTreeMap::new();
        let mut dry_def_rem = BTreeMap::new();
        let blockade_days = world
            .governance
            .occupation
            .blockade_days_by_planet
            .get(&pl.id)
            .copied()
            .unwrap_or(0);
        let dry_out = resolve_front_round(
            &FrontCombatInput {
                theater: th,
                vacuum_toxic: vt,
                frontage_limit: th.default_frontage_limit(),
                defender_fort_level: fort_lvl,
                attacker_units: att_units,
                defender_units: def_units,
                attacker_doctrine: doctrine.clone(),
                defender_doctrine: book.doctrines.get(&def_pid).cloned().unwrap_or_default(),
                attacker_paladin_supplied: paladin_supply_ok,
                defender_paladin_supplied: book.paladin_supply_ok.get(&def_pid).copied().unwrap_or(true),
                attacker_extra_mult_bp: 10_000,
                defender_extra_mult_bp: if blockade_days >= 180 { 6_500 } else { 10_000 },
            },
            &mut dry_att_rem,
            &mut dry_def_rem,
        );
        let est_win_bp: u32 = if att_heads <= 0 {
            0
        } else if def_heads <= 0 {
            9_900
        } else {
            let sum = (dry_out.attacker_engaged_power + dry_out.defender_engaged_power).max(1);
            ((dry_out.attacker_engaged_power * 10_000) / sum).clamp(100, 9_900) as u32
        };
        let win_verdict = if att_heads <= 0 {
            "需先登舰配兵"
        } else if est_win_bp >= 6_500 {
            "胜算极高 · 推荐强攻"
        } else if est_win_bp >= 4_500 {
            "势均力敌 · 建议增援"
        } else {
            "强攻高损 · 需换克制兵种"
        };
        let sys_ok = can_orbit_land_now(world, polity_id, &pl.id, &def_pid, &pl.system_id);
        let defender_is_wild = crate::v2::wild_factions::is_wild_faction_polity(&def_pid);
        let at_war = defender_is_wild || crate::v2::military::polities_at_war(world, polity_id, &def_pid);
        let can_launch_now =
            in_orbit && att_heads > 0 && sys_ok && at_war && !book.active_campaigns.contains_key(&pl.id);

        let advice = if att_heads <= 0 {
            format!("请先在本国行星征募「{}」并登舰编入突击舱。{rec_reason}", rec_branch.spec().label_zh)
        } else if !at_war {
            format!("当前尚未宣战：可在外交页对「{}」宣布清剿后派舰队入轨登陆。{rec_reason}", world.polities.get(&def_pid).map(|p| p.name.as_str()).unwrap_or(&def_pid))
        } else if !in_orbit {
            format!("请将「{best_fname}」调遣至该星系并击毁轨道星堡后发动登陆。{rec_reason}")
        } else {
            rec_reason
        };

        invasion_previews.push(ViewInvasionTargetPreview {
            planet_id: pl.id.clone(),
            planet_name: pl.name.clone(),
            system_id: pl.system_id.clone(),
            system_name: world
                .galaxy
                .systems
                .get(&pl.system_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| pl.system_id.clone()),
            defender_polity: def_pid.clone(),
            defender_name: world
                .polities
                .get(&def_pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| def_pid.clone()),
            is_wild_enclave,
            theater_label_zh: th.label_zh().to_string(),
            vacuum_toxic: vt,
            frontage_limit: th.default_frontage_limit(),
            fort_level: fort_lvl,
            defender_heads: def_heads,
            defender_summary_zh: def_summary,
            best_fleet_id: best_fid,
            best_fleet_name: best_fname,
            fleet_in_orbit: in_orbit,
            attacker_embarked_heads: att_heads,
            estimated_win_bp: est_win_bp,
            win_verdict_zh: win_verdict.to_string(),
            recommended_counter_branch: rec_branch.as_str().to_string(),
            recommended_counter_label_zh: rec_branch.spec().label_zh.to_string(),
            tactical_advice_zh: advice,
            can_launch_now,
        });
    }

    let counter_matrix = vec![
        ViewGroundCounterTip {
            theater_or_rule_zh: "舰内狭廊 / 零重力跳帮".into(),
            frontage_note_zh: "战宽 W=6（极窄瓶颈）".into(),
            winners_zh: "曜髓基因禁卫 (1.55×) · 裂舱破壁突击队 (1.50×)".into(),
            avoid_zh: "重装甲 / 重炮禁止入舱 (0×)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "开阔平原 / 沙海装甲战".into(),
            frontage_note_zh: "战宽 W=40（大兵团展开）".into(),
            winners_zh: "岩盾重装装甲 (1.40×) + 远震重炮 (1.35×) 反杀暴露禁卫".into(),
            avoid_zh: "孤军投放昂贵基因禁卫 (0.85× 且被重装/重炮 2.0× 克制)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "地下溶洞 / 坑道要塞".into(),
            frontage_note_zh: "战宽 W=18（地形伏击）".into(),
            winners_zh: "穴城工兵旅 (1.55× · 伏击重装甲 1.85×) · 基因禁卫 (1.38×)".into(),
            avoid_zh: "重装甲 (0.45×) / 远震重炮 (0.40×)".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "极寒 / 熔岩 / 真空毒瘴".into(),
            frontage_note_zh: "独立真空生存门禁".into(),
            winners_zh: "寂空极境游骑兵 (1.45× + 全密封 1.10×) · 基因禁卫".into(),
            avoid_zh: "未密封驻界步军 / 穴城工兵（真空下攻防暴跌至 35%）".into(),
        },
        ViewGroundCounterTip {
            theater_or_rule_zh: "对抗裂隙熵蚀战团恐惧".into(),
            frontage_note_zh: "敌方光环 -25% 士气".into(),
            winners_zh: "曜髓基因禁卫（免疫恐惧且 1.90× 净蚀克制）".into(),
            avoid_zh: "低士气纯步军硬冲".into(),
        },
    ];

    ViewGroundWarfareSummary {
        doctrine,
        paladin_supply_ok,
        total_standing_heads,
        total_gene_paladins,
        total_embarked_heads,
        catalog,
        garrisons,
        active_campaigns,
        invasion_previews,
        counter_matrix,
    }
}

// ============================= 10. Comprehensive Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, V2RulesConfig};

    fn simulate_duel(
        theater: CombatTheater,
        vacuum_toxic: bool,
        frontage: i64,
        mut att: BTreeMap<GroundUnitKind, i64>,
        mut def: BTreeMap<GroundUnitKind, i64>,
    ) -> (i64, i64) {
        let mut r_a = BTreeMap::new();
        let mut r_d = BTreeMap::new();
        for _ in 0..80 {
            if att.values().sum::<i64>() <= 0 || def.values().sum::<i64>() <= 0 {
                break;
            }
            let out = resolve_front_round(
                &FrontCombatInput {
                    theater,
                    vacuum_toxic,
                    frontage_limit: frontage,
                    defender_fort_level: 0,
                    attacker_units: att.clone(),
                    defender_units: def.clone(),
                    attacker_doctrine: GroundDoctrineConfig::default(),
                    defender_doctrine: GroundDoctrineConfig::default(),
                    attacker_paladin_supplied: true,
                    defender_paladin_supplied: true,
                    attacker_extra_mult_bp: 10_000,
                    defender_extra_mult_bp: 10_000,
                },
                &mut r_a,
                &mut r_d,
            );
            for (k, d) in out.attacker_losses {
                if let Some(v) = att.get_mut(&k) {
                    *v = (*v - d).max(0);
                }
            }
            for (k, d) in out.defender_losses {
                if let Some(v) = def.get_mut(&k) {
                    *v = (*v - d).max(0);
                }
            }
        }
        (att.values().sum(), def.values().sum())
    }

    #[test]
    fn equal_cost_corridor_paladin_dominates_while_open_plains_armor_artillery_crushes_paladin() {
        // Equal-cost (~130 Cr) duel #1: Narrow Ship Corridor (W=6)
        // 200 GenePaladins (130 Cr) vs 2,600 VoidBreachers (130 Cr) -> GenePaladins MUST dominate!
        let mut att_cor = BTreeMap::new();
        att_cor.insert(GroundUnitKind::GenePaladin, 200);
        let mut def_cor = BTreeMap::new();
        def_cor.insert(GroundUnitKind::VoidBreacher, 2_600);
        let (pal_left, bre_left) =
            simulate_duel(CombatTheater::ShipCorridorZeroG, false, 6, att_cor, def_cor);
        assert!(
            pal_left >= 120 && bre_left == 0,
            "In tight ship corridor (W=6), equal-cost GenePaladins must dominate VoidBreachers (pal_left={pal_left}, bre_left={bre_left})"
        );

        // Equal-cost (~130 Cr) duel #2: Open Plains (W=40)
        // 200 GenePaladins (130 Cr) vs 700 MechanizedArmor (70 Cr) + 660 SiegeArtillery (60 Cr)
        // -> Combined-Arms Armor + Artillery MUST crush GenePaladins in open terrain (proving ZERO strictly dominant branch)!
        let mut att_open = BTreeMap::new();
        att_open.insert(GroundUnitKind::GenePaladin, 200);
        let mut def_open = BTreeMap::new();
        def_open.insert(GroundUnitKind::MechanizedArmor, 700);
        def_open.insert(GroundUnitKind::SiegeArtillery, 660);
        let (pal_open, combined_open) =
            simulate_duel(CombatTheater::OpenPlainsArid, false, 40, att_open, def_open);
        assert!(
            pal_open == 0 && combined_open >= 700,
            "In open plains (W=40), equal-cost Armor+Artillery must crush GenePaladins (pal_open={pal_open}, combined={combined_open})"
        );

        // Non-transitive closure #3: VoidBreachers / ExoHazmatRangers shred isolated SiegeArtillery!
        let mut att_flank = BTreeMap::new();
        att_flank.insert(GroundUnitKind::ExoHazmatRanger, 1_000);
        let mut def_arty = BTreeMap::new();
        def_arty.insert(GroundUnitKind::SiegeArtillery, 1_000);
        let (rng_left, arty_left) =
            simulate_duel(CombatTheater::ExtremeCold, false, 26, att_flank, def_arty);
        assert!(
            rng_left >= 600 && arty_left == 0,
            "ExoHazmatRangers must crush SiegeArtillery in ExtremeCold (rng={rng_left}, arty={arty_left})"
        );
    }

    #[test]
    fn biome_adaptability_and_vacuum_survival_gate_favor_specialists() {
        // Subterranean Cavern: SubterraneanSappers beat equal-headcount MechanizedArmor!
        let mut sap = BTreeMap::new();
        sap.insert(GroundUnitKind::SubterraneanSapper, 1_000);
        let mut arm = BTreeMap::new();
        arm.insert(GroundUnitKind::MechanizedArmor, 1_000);
        let (sap_left, arm_left) =
            simulate_duel(CombatTheater::SubterraneanCavern, false, 18, sap, arm);
        assert!(
            sap_left > 0 && arm_left == 0,
            "SubterraneanSappers must defeat MechanizedArmor in subterranean caves (sap={sap_left}, arm={arm_left})"
        );

        // Vacuum/Toxic hazard: sealed ExoHazmatRangers obliterate unsealed LineInfantry!
        let mut exo = BTreeMap::new();
        exo.insert(GroundUnitKind::ExoHazmatRanger, 1_000);
        let mut line = BTreeMap::new();
        line.insert(GroundUnitKind::LineInfantry, 2_000);
        let (exo_left, line_left) =
            simulate_duel(CombatTheater::SubterraneanCavern, true, 24, exo, line);
        assert!(
            exo_left >= 700 && line_left == 0,
            "Sealed ExoHazmatRangers must obliterate 2x unsealed LineInfantry in Vacuum/Toxic (exo={exo_left}, line={line_left})"
        );
    }

    #[test]
    fn ground_recruitment_gene_paladin_washout_embark_and_zero_drift() {
        let mut w = new_world_v2(
            "ground_test_room".into(),
            &GalaxySpec {
                map_seed: "ground_seed_99".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let rid = w.room_id.clone();

        // Give capital plenty of naval_reserve_persons via legitimate transfer from civilian_persons (exact 0 drift)
        let pool_before = w.polities[&pid].pop_pools[&cap_pid].total_persons();
        if let Some(pp) = w.polities.get_mut(&pid).and_then(|p| p.pop_pools.get_mut(&cap_pid)) {
            pp.civilian_persons -= 5_000;
            pp.naval_reserve_persons += 5_000;
        }

        // Configure doctrine & recruit 1 batch of GenePaladin (1,000 -> 100 elites + 900 washout back to reserve!)
        let r0 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 1,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::ConfigureGroundDoctrine {
                    training_rigor: "standard".into(),
                    env_kit: "zero_g_boarding".into(),
                    paladin_lineage: "boarding_vanguard".into(),
                },
            },
        );
        assert!(r0.ok, "{}", r0.message);

        let r1 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid.clone(),
                server_seq: 2,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::RecruitGroundRegiment {
                    planet_id: cap_pid.clone(),
                    unit_kind: "gene_paladin".into(),
                    count_k: 1,
                },
            },
        );
        assert!(r1.ok, "{}", r1.message);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].ground_training_persons, 1_000);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].total_persons(), pool_before);

        // Fast-forward training order completion
        w.governance
            .ground_warfare
            .planet_forces
            .get_mut(&cap_pid)
            .unwrap()
            .training_queue[0]
            .days_left = 1;
        step_day_v2(&mut w, &V2AiWeights::default()).unwrap();

        let pp_after = &w.polities[&pid].pop_pools[&cap_pid];
        assert_eq!(pp_after.ground_training_persons, 0);
        assert_eq!(pp_after.ground_garrison_persons, 100);
        assert_eq!(
            pp_after.total_persons(),
            pool_before,
            "GenePaladin 1,000 -> 100 elites + 900 washout must have ZERO person drift!"
        );

        // Embark the 100 GenePaladins onto starter cruiser!
        let cruiser_id = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()) && s.specs.hull_class.is_capital())
            .unwrap()
            .id
            .clone();
        let r2 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: rid,
                server_seq: 3,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::EmbarkGroundForces {
                    planet_id: cap_pid.clone(),
                    ship_id: cruiser_id.clone(),
                    unit_kind: "gene_paladin".into(),
                    heads: 100,
                },
            },
        );
        assert!(r2.ok, "{}", r2.message);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pid].ground_garrison_persons, 0);
        assert_eq!(
            w.governance.ground_warfare.ship_ground_slices[&cruiser_id][0].unit_kind,
            GroundUnitKind::GenePaladin
        );
        assert_eq!(
            w.governance.ground_warfare.ship_ground_slices[&cruiser_id][0].heads,
            100
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    fn make_phase1_world(seed: &str) -> (WorldV2, PolityId, PolityId) {
        let mut w = new_world_v2(
            "ground_phase1_room".into(),
            &GalaxySpec {
                map_seed: seed.into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let att = w.player_polity_id.clone();
        let def = w
            .polities
            .keys()
            .find(|k| *k != &att && !crate::v2::wild_factions::is_non_civilized_polity(k))
            .unwrap()
            .clone();
        // Set formal bilateral war state cleanly
        w.polities
            .get_mut(&att)
            .unwrap()
            .diplomacy
            .insert(def.clone(), crate::v2::types::DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut(&def)
            .unwrap()
            .diplomacy
            .insert(att.clone(), crate::v2::types::DiplomaticState::War { war_score_bp: 0 });
        crate::v2::occupation::bump_war_epoch(&mut w, &att, &def);
        (w, att, def)
    }

    fn seed_embarked_ground_troops(
        w: &mut WorldV2,
        polity_id: &str,
        fleet_id: &str,
        unit_kind: GroundUnitKind,
        heads: i64,
    ) {
        let cap_pid = w.polities[polity_id].capital_planet_id.clone();
        let ship_id = w.polities[polity_id].fleets[fleet_id].ship_ids[0].clone();
        if let Some(pp) = w
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&cap_pid))
        {
            pp.civilian_persons -= heads;
            pp.naval_reserve_persons += heads;
        }
        embark_persons_to_ship(
            w,
            polity_id,
            &cap_pid,
            &ship_id,
            ShipCohortRole::Marine,
            heads,
        )
        .unwrap();
        let slices = w
            .governance
            .ground_warfare
            .ship_ground_slices
            .entry(ship_id.clone())
            .or_default();
        slices.push(GroundUnitSlice {
            origin_planet: cap_pid,
            unit_kind,
            heads,
        });
        normalize_slices(slices);
        reconcile_ship_ground_slices(w, &ship_id);
        crate::v2::force_transfer::sync_ship_deck_cell_cohorts(w, &ship_id);
    }

    fn relocate_fleet_for_test(w: &mut WorldV2, polity_id: &str, fleet_id: &str, sys_id: &str) {
        let sids = w.polities[polity_id].fleets[fleet_id].ship_ids.clone();
        if let Some(f) = w
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.fleets.get_mut(fleet_id))
        {
            f.system_id = sys_id.to_string();
            f.route.clear();
            f.travel_days_left = 0;
        }
        for sid in sids {
            if let Some(s) = w.assets.ships.get_mut(&sid) {
                s.location = LocationId::System(sys_id.to_string());
            }
        }
    }

    #[test]
    fn detached_landing_prevents_double_invasion_and_preserves_zero_drift() {
        let (mut w, att, def) = make_phase1_world("phase1_detach_seed_1");
        let att_cap = w.polities[&att].capital_planet_id.clone();
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl1 = w.polities[&def].capital_planet_id.clone();

        // Ensure a 2nd operational enemy planet exists in `def_sys` so we can attempt a simultaneous double-invasion!
        let def_pl2 = format!("{def_pl1}_twin");
        let mut pl2 = w.galaxy.planets[&def_pl1].clone();
        pl2.id = def_pl2.clone();
        pl2.name = "双子殖民星".into();
        pl2.stage = ColonizationStage::Operational;
        pl2.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(def_pl2.clone(), pl2);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(def_pl2.clone());

        // Clear enemy fleets from `def_sys` and grant orbital control to `att`
        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        let att_sys = w.polities[&att].capital_system_id.clone();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }

        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::VoidBreacher, 1_000);
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);

        let pool_total_before = w.polities[&att].pop_pools[&att_cap].total_persons();
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // First landing MUST succeed and atomically detach all 1,000 VoidBreachers from the fleet!
        let ok1 = launch_planetary_invasion(&mut w, &att, &def_pl1, &att_fid);
        assert!(ok1.is_ok(), "first invasion should succeed: {ok1:?}");
        assert_eq!(w.governance.ground_warfare.human_landings_launched, 1);
        let camp = &w.governance.ground_warfare.active_campaigns[&def_pl1];
        assert!(camp.uses_detached_slices);
        assert_eq!(
            camp.attacker_slices.iter().map(|s| s.heads).sum::<i64>(),
            1_000
        );
        assert_eq!(
            fleet_embarked_heads_readonly(&w, &w.polities[&att].fleets[&att_fid].ship_ids),
            0,
            "fleet must hold 0 embarked troops after atomic landing detachment"
        );
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            pool_total_before,
            "detachment must conserve total_persons with 0 drift"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Second simultaneous landing by the SAME fleet on Planet 2 MUST FAIL (closes Codex B2!)
        let err2 = launch_planetary_invasion(&mut w, &att, &def_pl2, &att_fid);
        assert!(
            err2.is_err(),
            "same fleet must NOT be able to double-invade a second planet simultaneously"
        );

        // Step combat to conquest completion (undefended planet -> fast pacification)
        for _ in 0..30 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&def_pl1)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert!(
            !w.governance
                .ground_warfare
                .active_campaigns
                .contains_key(&def_pl1),
            "campaign on def_pl1 should conclude"
        );
        assert_eq!(
            w.governance.ground_warfare.planet_forces[&def_pl1]
                .surface_controller
                .as_deref(),
            Some(att.as_str())
        );
        assert_eq!(w.governance.ground_warfare.human_conquests_completed, 1);
        assert_ne!(
            w.governance.ground_warfare.branches_fought_mask & GroundUnitKind::VoidBreacher.bit_mask(),
            0
        );
        // System has 2 operational planets and only 1 is captured -> MUST NOT be fully occupied yet!
        assert_eq!(w.galaxy.systems[&def_sys].occupied_by, None);
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            pool_total_before
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn zero_control_power_cannot_advance_occupation_progress() {
        let (mut w, att, def) = make_phase1_world("phase1_ctrl_gate_seed");
        let def_pl = w.polities[&def].capital_planet_id.clone();
        let def_sys = w.polities[&def].capital_system_id.clone();

        // Insert a campaign whose only attacker unit (`MechanizedArmor`) is undeployable in `ShipCorridorZeroG`,
        // yielding `attacker_control_power == 0` even against 0 defenders!
        w.governance.ground_warfare.active_campaigns.insert(
            def_pl.clone(),
            PlanetaryGroundCampaign {
                campaign_id: "gcmp_zero_ctrl".into(),
                planet_id: def_pl.clone(),
                system_id: def_sys,
                attacker_polity: att.clone(),
                attacker_fleet_id: "flt_none".into(),
                defender_polity: def.clone(),
                theater: CombatTheater::ShipCorridorZeroG,
                vacuum_toxic: false,
                started_day: w.clock.day,
                days_elapsed: 0,
                target_is_wild_enclave: false,
                occupation_progress_bp: 0,
                attacker_casualties: 0,
                defender_casualties: 0,
                att_dmg_rem: BTreeMap::new(),
                def_dmg_rem: BTreeMap::new(),
                recent_notes: Vec::new(),
                attacker_slices: vec![OwnedGroundSlice {
                    owner_polity: att.clone(),
                    origin_planet: def_pl.clone(),
                    unit_kind: GroundUnitKind::MechanizedArmor,
                    heads: 500,
                    is_non_human: true,
                    carrying_sample: false,
                }],
                is_wild_attacker: false,
                is_domestic_uprising: false,
                is_liberation: false,
                uses_detached_slices: true,
            },
        );
        for _ in 0..5 {
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(
            w.governance.ground_warfare.active_campaigns[&def_pl].occupation_progress_bp,
            0,
            "control_power == 0 MUST NOT advance occupation_progress_bp!"
        );
    }

    #[test]
    fn self_liberation_of_wild_occupied_planet_restores_surface_controller_with_zero_drift() {
        let (mut w, human_pid, _other) = make_phase1_world("phase1_self_lib_seed");
        let cap_pl = w.polities[&human_pid].capital_planet_id.clone();
        let cap_sys = w.polities[&human_pid].capital_system_id.clone();

        // Add a second operational human colony so Y045 last-colony guard allows wild seizure of colony #2!
        let col2_id = format!("{cap_pl}_frontier");
        let mut col2 = w.galaxy.planets[&cap_pl].clone();
        col2.id = col2_id.clone();
        col2.name = "边疆矿星".into();
        col2.stage = ColonizationStage::Operational;
        col2.owner_polity = Some(human_pid.clone());
        w.galaxy.planets.insert(col2_id.clone(), col2);
        w.galaxy
            .systems
            .get_mut(&cap_sys)
            .unwrap()
            .planet_ids
            .push(col2_id.clone());

        // Step 1: Wild Faction (`ironfang_holds`) invades & conquers `col2_id`
        let wild_pid = crate::v2::wild_factions::WILD_IRONFANG_ID;
        let mut wild_units = BTreeMap::new();
        wild_units.insert(GroundUnitKind::IronfangMob, 600);
        let r_wild = launch_wild_planetary_invasion(&mut w, wild_pid, &col2_id, wild_units, false);
        assert!(r_wild.is_ok(), "wild invasion launch must succeed: {r_wild:?}");
        assert_eq!(w.governance.ground_warfare.wild_landings_launched, 1);

        let cap_pool_before = w.polities[&human_pid].pop_pools[&cap_pl].total_persons();
        for _ in 0..30 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(
            w.governance.ground_warfare.planet_forces[&col2_id]
                .surface_controller
                .as_deref(),
            Some(wild_pid)
        );
        assert!(
            !w.governance.ground_warfare.planet_forces[&col2_id]
                .wild_occupier_garrison
                .is_empty(),
            "wild occupier garrison must persist for liberation combat"
        );
        assert_eq!(w.governance.ground_warfare.wild_conquests_completed, 1);
        assert_eq!(
            w.polities[&human_pid].pop_pools[&cap_pl].total_persons(),
            cap_pool_before
        );

        // Step 2: Legal human owner launches self-liberation against its OWN wild-occupied planet!
        let fid = w.polities[&human_pid]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(
            &mut w,
            &human_pid,
            &fid,
            GroundUnitKind::VoidBreacher,
            2_000,
        );
        relocate_fleet_for_test(&mut w, &human_pid, &fid, &cap_sys);

        let r_lib = launch_planetary_invasion(&mut w, &human_pid, &col2_id, &fid);
        assert!(
            r_lib.is_ok(),
            "legal owner MUST be allowed to self-liberate wild-occupied planet: {r_lib:?}"
        );
        assert!(w.governance.ground_warfare.active_campaigns[&col2_id].is_liberation);
        assert!(!w.governance.ground_warfare.active_campaigns[&col2_id].target_is_wild_enclave);

        for _ in 0..60 {
            if !w
                .governance
                .ground_warfare
                .active_campaigns
                .contains_key(&col2_id)
            {
                break;
            }
            step_ground_warfare_day(&mut w).unwrap();
        }
        let pf = &w.governance.ground_warfare.planet_forces[&col2_id];
        assert_eq!(pf.surface_controller, None, "surface_controller must reset to None on liberation");
        assert!(
            pf.wild_occupier_garrison.is_empty(),
            "wild occupier garrison must clear on liberation"
        );
        assert!(
            !pf.garrison_slices.is_empty(),
            "surviving liberating troops must remain garrisoned on liberated colony"
        );
        assert_eq!(w.governance.ground_warfare.liberations_completed, 1);
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn occupation_derivation_uninhabited_vs_operational_and_partial_peace_cleanup() {
        let (mut w, att, def) = make_phase1_world("phase1_occ_peace_seed");
        let att_cap = w.polities[&att].capital_planet_id.clone();

        // 1. Uninhabited outpost system owned by `def` -> starbase down + orbital control => immediate occupation!
        let empty_sys_id = "sys_uninhabited_outpost".to_string();
        let mut empty_sys = w.galaxy.systems.values().next().unwrap().clone();
        empty_sys.id = empty_sys_id.clone();
        empty_sys.name = "无人哨站星系".into();
        empty_sys.owner_polity = Some(def.clone());
        empty_sys.occupied_by = None;
        empty_sys.orbital_control_by = Some(att.clone());
        empty_sys.starbase_hp = 0;
        empty_sys.planet_ids.clear();
        w.galaxy.systems.insert(empty_sys_id.clone(), empty_sys);

        let occ_empty = crate::v2::occupation::derive_system_occupation(&mut w, &empty_sys_id);
        assert_eq!(
            occ_empty.as_deref(),
            Some(att.as_str()),
            "uninhabited system must become occupied immediately upon orbital control"
        );

        // 2. Multi-planet operational system owned by `def`: partial surface capture + active campaign on planet 2
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl1 = w.polities[&def].capital_planet_id.clone();
        let def_pl2 = format!("{def_pl1}_second");
        let mut pl2 = w.galaxy.planets[&def_pl1].clone();
        pl2.id = def_pl2.clone();
        pl2.name = "次级殖民星".into();
        pl2.stage = ColonizationStage::Operational;
        pl2.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(def_pl2.clone(), pl2);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(def_pl2.clone());

        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        let att_sys = w.polities[&att].capital_system_id.clone();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }
        // Only orbital control -> NOT occupied yet!
        assert_eq!(
            crate::v2::occupation::derive_system_occupation(&mut w, &def_sys),
            None
        );

        // Partially occupy `def_pl1` only -> STILL NOT occupied!
        w.governance.ground_warfare.planet_forces.insert(
            def_pl1.clone(),
            PlanetGroundForces {
                planet_id: def_pl1.clone(),
                surface_controller: Some(att.clone()),
                ..Default::default()
            },
        );
        assert_eq!(
            crate::v2::occupation::derive_system_occupation(&mut w, &def_sys),
            None
        );

        // Launch an active invasion on `def_pl2`, then conclude war via peace cleanup!
        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::LineInfantry, 1_000);
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);
        let cap_pool_before = w.polities[&att].pop_pools[&att_cap].total_persons();
        launch_planetary_invasion(&mut w, &att, &def_pl2, &att_fid).unwrap();
        assert!(polity_has_active_invasion_lock(&w, &att, &def));

        // Peace cleanup: conclude active campaigns + clear partial/orbital occupations!
        crate::v2::occupation::clear_war_pair_occupations(&mut w, &att, &def);
        conclude_ground_campaigns_for_war_pair(&mut w, &att, &def);

        assert!(w.governance.ground_warfare.active_campaigns.is_empty());
        assert_eq!(w.governance.ground_warfare.planet_forces[&def_pl1].surface_controller, None);
        assert_eq!(w.galaxy.systems[&def_sys].orbital_control_by, None);
        assert_eq!(w.galaxy.systems[&def_sys].occupied_by, None);
        assert_eq!(
            w.polities[&att].pop_pools[&att_cap].total_persons(),
            cap_pool_before,
            "peace ceasefire return must maintain 0 persons drift"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn orbital_bombardment_subterranean_resistance_and_daily_ai_invasion_task() {
        let (mut w, att, def) = make_phase1_world("phase1_orbit_ai_seed");
        let def_sys = w.polities[&def].capital_system_id.clone();
        let def_pl = w.polities[&def].capital_planet_id.clone();
        let att_sys = w.polities[&att].capital_system_id.clone();

        // Make `att` AI-controlled so `step_ai_daily_ground_invasions` drives it
        w.polities.get_mut(&att).unwrap().controller = ControllerKind::Ai {
            profile: "balanced".into(),
        };

        // Clear enemy fleets from `def_sys`, grant orbital control, and set a 2nd subterranean planet for comparison
        let def_fids: Vec<FleetId> = w.polities[&def].fleets.keys().cloned().collect();
        for fid in def_fids {
            relocate_fleet_for_test(&mut w, &def, &fid, &att_sys);
        }
        let cave_pl = format!("{def_pl}_cave");
        let mut cpl = w.galaxy.planets[&def_pl].clone();
        cpl.id = cave_pl.clone();
        cpl.name = "坑道要塞星".into();
        cpl.planet_class = "alpine".into(); // resolves to SubterraneanCavern (75% orbital bombardment resistance!)
        cpl.stage = ColonizationStage::Operational;
        cpl.owner_polity = Some(def.clone());
        w.galaxy.planets.insert(cave_pl.clone(), cpl);
        w.galaxy
            .systems
            .get_mut(&def_sys)
            .unwrap()
            .planet_ids
            .push(cave_pl.clone());
        w.galaxy.planets.get_mut(&def_pl).unwrap().planet_class = "continental".into();

        for pid in [&def_pl, &cave_pl] {
            w.governance.ground_warfare.planet_forces.insert(
                pid.clone(),
                PlanetGroundForces {
                    planet_id: pid.clone(),
                    fort_level: 3,
                    ..Default::default()
                },
            );
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&def_sys) {
            sys.starbase_hp = 0;
            sys.orbital_control_by = Some(att.clone());
        }
        crate::v2::occupation::set_orbital_operation(
            &mut w,
            &att,
            &def_sys,
            OrbitalStance::HeavySiege,
        )
        .unwrap();

        let att_fid = w.polities[&att]
            .fleets
            .values()
            .find(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
            .unwrap()
            .id
            .clone();
        relocate_fleet_for_test(&mut w, &att, &att_fid, &def_sys);

        // Step 10 days of HeavySiege bombardment: normal planet takes 4x fort damage of SubterraneanCavern!
        for _ in 0..10 {
            step_ground_warfare_day(&mut w).unwrap();
        }
        assert_eq!(w.governance.occupation.blockade_days_by_planet[&def_pl], 10);
        assert_eq!(w.governance.occupation.blockade_days_by_planet[&cave_pl], 10);
        let dmg_open = w
            .governance
            .occupation
            .fort_damage_bp_by_planet
            .get(&def_pl)
            .copied()
            .unwrap_or(0)
            + (3u32.saturating_sub(w.governance.ground_warfare.planet_forces[&def_pl].fort_level as u32)) * 10_000;
        let dmg_cave = w
            .governance
            .occupation
            .fort_damage_bp_by_planet
            .get(&cave_pl)
            .copied()
            .unwrap_or(0)
            + (3u32.saturating_sub(w.governance.ground_warfare.planet_forces[&cave_pl].fort_level as u32)) * 10_000;
        assert!(
            dmg_open >= dmg_cave * 3,
            "SubterraneanCavern must resist ~75% of orbital bombardment (open={dmg_open}, cave={dmg_cave})"
        );

        // Now embark 1,000 VoidBreachers on `att_fid` and verify `step_ai_daily_ground_invasions` locks fleet & launches immediately!
        seed_embarked_ground_troops(&mut w, &att, &att_fid, GroundUnitKind::VoidBreacher, 1_000);
        let daily_cmds = step_ai_daily_ground_invasions(&mut w);
        assert!(
            fleet_is_locked_to_invasion_task(&w, &att, &att_fid),
            "assigned AI invasion fleet must be locked until Land handoff"
        );
        assert!(
            daily_cmds.iter().any(|(_, cmd)| matches!(
                cmd,
                SeatCommand::LaunchPlanetaryInvasion { attacker_fleet_id, .. } if attacker_fleet_id == &att_fid
            )),
            "daily AI ground invasion step must immediately emit LaunchPlanetaryInvasion when fleet with >=400 troops holds clear orbit!"
        );
    }
}
