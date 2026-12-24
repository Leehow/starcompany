//! Structured Stellaris 4.6.1 baseline data and StarCompany R&D catalog loader.
//!
//! All base gameplay tables live as JSON under `data/`, preserving Stellaris IDs
//! and script source paths so external `assets.sqlite` snapshots can be verified
//! or bridged later without changing the core data model.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DataError {
    #[error("无法读取数据文件 {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("解析数据文件 {path} 失败: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("规则数据校验失败: {0}")]
    Validation(String),
    #[error("读取外部 Stellaris 快照失败: {0}")]
    ExternalSqlite(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Defines {
    pub schema_version: u32,
    pub stellaris_baseline: String,
    pub start_year: i32,
    pub days_per_month: u32,
    pub economy: EconomyDefines,
    pub society: SocietyDefines,
    pub survey: SurveyDefines,
    pub rd: RdDefines,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyDefines {
    pub pop_group_unit: i64,
    pub initial_population: i64,
    pub max_population_demo: i64,
    pub monthly_pop_growth: i64,
    pub household_food_per_100: f64,
    pub household_goods_per_100: f64,
    pub welfare_goods_per_100: f64,
    pub welfare_happiness_bonus: f64,
    pub fleet_energy_upkeep_per_ship: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocietyDefines {
    pub base_happiness: f64,
    pub pop_crime_per_pop: f64,
    pub base_planet_stability: f64,
    pub low_happiness_stability_effect: f64,
    pub high_happiness_stability_effect: f64,
    pub enforcer_crime_per_100: f64,
    pub enforcer_stability_per_100: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurveyDefines {
    pub asteroids_per_system: u32,
    pub base_chance_400: u32,
    pub failure_increment_400: u32,
    pub scale_400: u32,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RdDefines {
    pub base_research_supply: BTreeMap<String, f64>,
    pub default_team_capacity: u32,
    pub team_efficiency_curve: Vec<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDef {
    pub id: String,
    pub stellaris_id: Option<String>,
    pub name: String,
    pub category: String,
    pub opening_stock: f64,
    pub capacity: f64,
    pub base_company_supply: f64,
    pub tradable: bool,
    pub base_market_price: i64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetClassDef {
    pub id: String,
    pub stellaris_id: Option<String>,
    pub name: String,
    pub climate: String,
    pub habitability_base: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetCatalog {
    pub default_homeworld_base_slots: BTreeMap<String, i64>,
    pub classes: Vec<PlanetClassDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobDef {
    pub id: String,
    pub stellaris_id: Option<String>,
    pub name: String,
    pub stratum: String,
    pub order: u32,
    pub per_workforce: i64,
    pub output_kind: String,
    pub output_key: Option<String>,
    pub output_rate: f64,
    pub input_key: Option<String>,
    pub input_rate: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildingDef {
    pub id: String,
    pub stellaris_id: Option<String>,
    pub name: String,
    pub build_months: u32,
    pub cost: BTreeMap<String, f64>,
    pub upkeep: BTreeMap<String, f64>,
    pub planet_limit: u32,
    pub prerequisites: Vec<String>,
    pub job_slots: BTreeMap<String, i64>,
    pub flat_job_output_bonus: BTreeMap<String, f64>,
    pub rd_team_slot_bonus: u32,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RdProjectDef {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub discipline: String,
    pub tier: u32,
    pub description: String,
    pub work_required: f64,
    pub monthly_budget: BTreeMap<String, f64>,
    pub max_teams: u32,
    pub prerequisites: Vec<String>,
    pub unlocks_buildings: Vec<String>,
    pub unlocks_ships: Vec<String>,
    pub modifiers: BTreeMap<String, f64>,
    pub stellaris_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipDef {
    pub id: String,
    pub stellaris_id: Option<String>,
    pub name: String,
    pub role: String,
    pub build_months: u32,
    pub cost: BTreeMap<String, f64>,
    pub upkeep: BTreeMap<String, f64>,
    pub prerequisites: Vec<String>,
    pub survey_bonus: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemDef {
    pub id: String,
    pub name: String,
    pub neighbors: Vec<String>,
    pub asteroids: u32,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "default_star_class")]
    pub star_class: String,
    #[serde(default = "default_owner_id")]
    pub owner_id: String,
    #[serde(default)]
    pub is_capital: bool,
    #[serde(default)]
    pub npc_company_id: Option<String>,
    #[serde(default)]
    pub strategic_role: String,
    #[serde(default)]
    pub description: String,
}

fn default_star_class() -> String {
    "G".into()
}

fn default_owner_id() -> String {
    "player_core".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarPolityDef {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub kind: String,
    #[serde(default)]
    pub faction_id: Option<String>,
    pub color: String,
    pub border_color: String,
    pub emblem: String,
    pub capital_system: String,
    #[serde(default)]
    pub ethos: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyPreset {
    pub id: String,
    pub stellaris_preset_ref: Option<String>,
    pub company_name: String,
    pub homeworld_name: String,
    pub planet_class: String,
    pub tagline: String,
    pub initial_team_capacity: u32,
    pub starting_resources_bonus: BTreeMap<String, f64>,
    pub default_ai_profile: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceModifierDef {
    pub min_armor_add: f64,
    pub min_accel_mult: f64,
    pub min_delta_v_mult: f64,
    pub min_reliability_add: f64,
    pub reward_mult: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldPackConsumptionProfile {
    pub civilian_share: f64,
    pub military_share: f64,
    pub route_piracy_threat: f64,
    pub war_attrition_rate: f64,
    pub trade_gate_floor_mult: f64,
    pub trade_gate_ceil_mult: f64,
    pub trade_gate_capacity_mult: f64,
    pub megaproject_cadence_mult: f64,
}

impl Default for WorldPackConsumptionProfile {
    fn default() -> Self {
        Self {
            civilian_share: 0.65,
            military_share: 0.35,
            route_piracy_threat: 0.30,
            war_attrition_rate: 0.03,
            trade_gate_floor_mult: 0.70,
            trade_gate_ceil_mult: 1.65,
            trade_gate_capacity_mult: 1.0,
            megaproject_cadence_mult: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldPackDef {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub war_intensity: f64,
    pub tech_access_tier: u32,
    pub resource_scarcity: BTreeMap<String, f64>,
    pub contract_weights: BTreeMap<String, u32>,
    pub acceptance_modifiers: BTreeMap<String, AcceptanceModifierDef>,
    #[serde(default)]
    pub consumption_profile: WorldPackConsumptionProfile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndustrialGoodDef {
    pub id: String,
    pub name: String,
    pub layer: u32,
    pub base_price: f64,
    pub inputs: BTreeMap<String, f64>,
    pub labor_hours: u32,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessRecipeDef {
    pub id: String,
    pub name: String,
    pub tier: u32,
    pub prerequisite_rd: Option<String>,
    pub description: String,
    pub mass_mult: f64,
    pub performance_mult: f64,
    pub heat_mult: f64,
    pub cost_mult: f64,
    pub labor_mult: f64,
    pub reliability_bonus: f64,
    pub patentable: bool,
    pub royalty_per_month: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactionDef {
    pub id: String,
    pub name: String,
    pub role: String,
    pub description: String,
    pub initial_reputation: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpcCompanyDef {
    pub id: String,
    pub name: String,
    pub strategy: String,
    pub starting_cash: f64,
    pub shipyard_capacity: u32,
    pub preferred_process: String,
    pub tagline: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkshopImprovementDef {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub cost_trade: f64,
    #[serde(default)]
    pub cost_materials: BTreeMap<String, f64>,
    #[serde(default)]
    pub shipyard_efficiency_bonus: f64,
    #[serde(default)]
    pub thermal_bonus: f64,
    #[serde(default)]
    pub reliability_bonus: f64,
    #[serde(default)]
    pub factory_labor_bonus: u32,
    #[serde(default)]
    pub royalty_per_month: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManufacturingCatalog {
    pub industrial_goods: Vec<IndustrialGoodDef>,
    pub processes: Vec<ProcessRecipeDef>,
    pub factions: Vec<FactionDef>,
    pub npc_companies: Vec<NpcCompanyDef>,
    #[serde(default)]
    pub workshop_improvements: Vec<WorkshopImprovementDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HullSlotDef {
    pub id: String,
    pub zone: String,
    pub pos: [i32; 2],
    pub adjacent: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HullDef {
    pub id: String,
    pub name: String,
    pub role: String,
    pub base_mass: f64,
    pub max_structural_mass: f64,
    pub base_armor: f64,
    pub base_reliability: f64,
    pub base_cost_materials: BTreeMap<String, f64>,
    pub build_labor: u32,
    pub prerequisite_rd: Option<String>,
    pub slots: Vec<HullSlotDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipPartDef {
    pub id: String,
    pub name: String,
    pub category: String,
    pub allowed_zones: Vec<String>,
    pub mass: f64,
    pub thrust_kn: f64,
    pub isp_sec: f64,
    pub power_gen: f64,
    pub power_draw: f64,
    pub heat_gen: f64,
    pub heat_dissipation: f64,
    pub armor: f64,
    pub cargo_capacity: f64,
    pub fuel_capacity: f64,
    pub mining_power: f64,
    pub firepower: f64,
    pub structural_bonus: f64,
    pub reliability_delta: f64,
    pub base_materials: BTreeMap<String, f64>,
    pub labor_hours: u32,
    pub prerequisite_rd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipPartsCatalog {
    pub hulls: Vec<HullDef>,
    pub parts: Vec<ShipPartDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRules {
    pub defines: Defines,
    pub resources: Vec<ResourceDef>,
    pub planets: PlanetCatalog,
    pub jobs: Vec<JobDef>,
    pub buildings: Vec<BuildingDef>,
    pub rd_projects: Vec<RdProjectDef>,
    pub ships: Vec<ShipDef>,
    pub systems: Vec<SystemDef>,
    pub star_polities: Vec<StarPolityDef>,
    pub presets: Vec<CompanyPreset>,
    pub world_packs: Vec<WorldPackDef>,
    pub manufacturing: ManufacturingCatalog,
    pub ship_parts: ShipPartsCatalog,
}

/// Optional read-only probe for an external `stellaris-headless` `assets.sqlite` snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalStellarisSnapshotInfo {
    pub version: String,
    pub base_asset_count: i64,
    pub script_doc_count: i64,
}

fn read_json<T: for<'de> Deserialize<'de>>(dir: &Path, filename: &str) -> Result<T, DataError> {
    let path = dir.join(filename);
    let content = fs::read_to_string(&path).map_err(|source| DataError::Io {
        path: path.display().to_string(),
        source,
    })?;
    serde_json::from_str(&content).map_err(|source| DataError::Json {
        path: path.display().to_string(),
        source,
    })
}

impl GameRules {
    pub fn load_from_dir(dir: impl AsRef<Path>) -> Result<Self, DataError> {
        let dir = dir.as_ref();
        let mut jobs: Vec<JobDef> = read_json(dir, "jobs.json")?;
        jobs.sort_by_key(|j| j.order);

        let rules = Self {
            defines: read_json(dir, "defines.json")?,
            resources: read_json(dir, "resources.json")?,
            planets: read_json(dir, "planets.json")?,
            jobs,
            buildings: read_json(dir, "buildings.json")?,
            rd_projects: read_json(dir, "rd_projects.json")?,
            ships: read_json(dir, "ships.json")?,
            systems: read_json(dir, "systems.json")?,
            star_polities: read_json(dir, "star_polities.json")?,
            presets: read_json(dir, "presets.json")?,
            world_packs: read_json(dir, "world_packs.json")?,
            manufacturing: read_json(dir, "manufacturing.json")?,
            ship_parts: read_json(dir, "ship_parts.json")?,
        };
        rules.validate()?;
        Ok(rules)
    }

    pub fn validate(&self) -> Result<(), DataError> {
        let resource_ids: BTreeSet<&str> = self.resources.iter().map(|r| r.id.as_str()).collect();
        if !resource_ids.contains("trade") || !resource_ids.contains("energy") {
            return Err(DataError::Validation(
                "resources.json 必须包含 trade 与 energy".into(),
            ));
        }

        let job_ids: BTreeSet<&str> = self.jobs.iter().map(|j| j.id.as_str()).collect();
        for job_key in self.planets.default_homeworld_base_slots.keys() {
            if !job_ids.contains(job_key.as_str()) {
                return Err(DataError::Validation(format!(
                    "planets.json 引用了未知岗位 {job_key}"
                )));
            }
        }

        let rd_ids: BTreeSet<&str> = self.rd_projects.iter().map(|p| p.id.as_str()).collect();
        for p in &self.rd_projects {
            if p.max_teams == 0 || p.work_required <= 0.0 {
                return Err(DataError::Validation(format!(
                    "研发课题 {} 的工期或团队上限无效",
                    p.id
                )));
            }
            for pre in &p.prerequisites {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "研发课题 {} 引用了未知前置课题 {}",
                        p.id, pre
                    )));
                }
            }
            for res in p.monthly_budget.keys() {
                if !resource_ids.contains(res.as_str()) {
                    return Err(DataError::Validation(format!(
                        "研发课题 {} 的预算引用了未知资源 {}",
                        p.id, res
                    )));
                }
            }
        }

        for b in &self.buildings {
            for pre in &b.prerequisites {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "建筑 {} 引用了未知前置研发课题 {}",
                        b.id, pre
                    )));
                }
            }
            for res in b.cost.keys().chain(b.upkeep.keys()) {
                if !resource_ids.contains(res.as_str()) {
                    return Err(DataError::Validation(format!(
                        "建筑 {} 引用了未知资源 {}",
                        b.id, res
                    )));
                }
            }
            for job in b.job_slots.keys().chain(b.flat_job_output_bonus.keys()) {
                if !job_ids.contains(job.as_str()) {
                    return Err(DataError::Validation(format!(
                        "建筑 {} 引用了未知岗位 {}",
                        b.id, job
                    )));
                }
            }
        }

        for s in &self.ships {
            for pre in &s.prerequisites {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "舰船 {} 引用了未知前置研发课题 {}",
                        s.id, pre
                    )));
                }
            }
            for res in s.cost.keys().chain(s.upkeep.keys()) {
                if !resource_ids.contains(res.as_str()) {
                    return Err(DataError::Validation(format!(
                        "舰船 {} 引用了未知资源 {}",
                        s.id, res
                    )));
                }
            }
        }

        let sys_map: BTreeMap<&str, &SystemDef> =
            self.systems.iter().map(|s| (s.id.as_str(), s)).collect();
        if !sys_map.contains_key("home") {
            return Err(DataError::Validation("systems.json 必须包含 home 星系".into()));
        }
        let polity_ids: BTreeSet<&str> = self
            .star_polities
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        let npc_ids: BTreeSet<&str> = self
            .manufacturing
            .npc_companies
            .iter()
            .map(|n| n.id.as_str())
            .collect();
        for p in &self.star_polities {
            if !sys_map.contains_key(p.capital_system.as_str()) {
                return Err(DataError::Validation(format!(
                    "势力 {} 的首都星系 {} 不存在",
                    p.id, p.capital_system
                )));
            }
        }
        for s in &self.systems {
            if !polity_ids.is_empty() && !polity_ids.contains(s.owner_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "星系 {} 引用了未知势力 {}",
                    s.id, s.owner_id
                )));
            }
            if let Some(ref npc_id) = s.npc_company_id {
                if !npc_ids.contains(npc_id.as_str()) {
                    return Err(DataError::Validation(format!(
                        "星系 {} 引用了未知 NPC 竞争船厂 {}",
                        s.id, npc_id
                    )));
                }
            }
            for n in &s.neighbors {
                let Some(other) = sys_map.get(n.as_str()) else {
                    return Err(DataError::Validation(format!(
                        "星系 {} 引用了未知邻接星系 {}",
                        s.id, n
                    )));
                };
                if !other.neighbors.iter().any(|x| x == &s.id) {
                    return Err(DataError::Validation(format!(
                        "星系航道不对称: {} <-> {}",
                        s.id, n
                    )));
                }
            }
        }

        let planet_classes: BTreeSet<&str> = self
            .planets
            .classes
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        if self.presets.is_empty() {
            return Err(DataError::Validation("presets.json 至少需要一个预设".into()));
        }
        for preset in &self.presets {
            if !planet_classes.contains(preset.planet_class.as_str()) {
                return Err(DataError::Validation(format!(
                    "预设 {} 使用了未知星球类别 {}",
                    preset.id, preset.planet_class
                )));
            }
        }

        if self.world_packs.is_empty() {
            return Err(DataError::Validation(
                "world_packs.json 至少需要一个世界包".into(),
            ));
        }

        // Validate 4-tier manufacturing goods, processes, and ship parts.
        let mut all_materials: BTreeSet<&str> = resource_ids.clone();
        for g in &self.manufacturing.industrial_goods {
            all_materials.insert(g.id.as_str());
            for inp in g.inputs.keys() {
                if !resource_ids.contains(inp.as_str()) {
                    return Err(DataError::Validation(format!(
                        "工业品 {} 引用了未知基础资源 {}",
                        g.id, inp
                    )));
                }
            }
        }

        let mut proc_ids = BTreeSet::new();
        for p in &self.manufacturing.processes {
            proc_ids.insert(p.id.as_str());
            if let Some(ref pre) = p.prerequisite_rd {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "工艺 {} 引用了未知前置课题 {}",
                        p.id, pre
                    )));
                }
            }
        }
        for npc in &self.manufacturing.npc_companies {
            if !proc_ids.contains(npc.preferred_process.as_str()) {
                return Err(DataError::Validation(format!(
                    "NPC 公司 {} 引用了未知工艺 {}",
                    npc.id, npc.preferred_process
                )));
            }
        }

        for hull in &self.ship_parts.hulls {
            if let Some(ref pre) = hull.prerequisite_rd {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "船体 {} 引用了未知前置课题 {}",
                        hull.id, pre
                    )));
                }
            }
            for mat in hull.base_cost_materials.keys() {
                if !all_materials.contains(mat.as_str()) {
                    return Err(DataError::Validation(format!(
                        "船体 {} 引用了未知材料 {}",
                        hull.id, mat
                    )));
                }
            }
            let slot_ids: BTreeSet<&str> = hull.slots.iter().map(|s| s.id.as_str()).collect();
            for slot in &hull.slots {
                for adj in &slot.adjacent {
                    if !slot_ids.contains(adj.as_str()) {
                        return Err(DataError::Validation(format!(
                            "船体 {} 的槽位 {} 引用了未知邻接槽位 {}",
                            hull.id, slot.id, adj
                        )));
                    }
                }
            }
        }

        for part in &self.ship_parts.parts {
            if let Some(ref pre) = part.prerequisite_rd {
                if !rd_ids.contains(pre.as_str()) {
                    return Err(DataError::Validation(format!(
                        "飞船部件 {} 引用了未知前置课题 {}",
                        part.id, pre
                    )));
                }
            }
            for mat in part.base_materials.keys() {
                if !all_materials.contains(mat.as_str()) {
                    return Err(DataError::Validation(format!(
                        "飞船部件 {} 引用了未知材料 {}",
                        part.id, mat
                    )));
                }
            }
        }
        for imp in &self.manufacturing.workshop_improvements {
            for mat in imp.cost_materials.keys() {
                if !all_materials.contains(mat.as_str()) {
                    return Err(DataError::Validation(format!(
                        "早期工艺改良 {} 引用了未知材料 {}",
                        imp.id, mat
                    )));
                }
            }
        }

        Ok(())
    }

    pub fn resource(&self, id: &str) -> Option<&ResourceDef> {
        self.resources.iter().find(|r| r.id == id)
    }

    pub fn building(&self, id: &str) -> Option<&BuildingDef> {
        self.buildings.iter().find(|b| b.id == id)
    }

    pub fn ship(&self, id: &str) -> Option<&ShipDef> {
        self.ships.iter().find(|s| s.id == id)
    }

    pub fn rd_project(&self, id: &str) -> Option<&RdProjectDef> {
        self.rd_projects.iter().find(|p| p.id == id)
    }

    pub fn preset(&self, id: &str) -> Option<&CompanyPreset> {
        self.presets.iter().find(|p| p.id == id)
    }

    pub fn system(&self, id: &str) -> Option<&SystemDef> {
        self.systems.iter().find(|s| s.id == id)
    }

    pub fn world_pack(&self, id: &str) -> Option<&WorldPackDef> {
        self.world_packs.iter().find(|w| w.id == id)
    }

    pub fn industrial_good(&self, id: &str) -> Option<&IndustrialGoodDef> {
        self.manufacturing
            .industrial_goods
            .iter()
            .find(|g| g.id == id)
    }

    pub fn process(&self, id: &str) -> Option<&ProcessRecipeDef> {
        self.manufacturing.processes.iter().find(|p| p.id == id)
    }

    pub fn workshop_improvement(&self, id: &str) -> Option<&WorkshopImprovementDef> {
        self.manufacturing
            .workshop_improvements
            .iter()
            .find(|i| i.id == id)
    }

    pub fn hull(&self, id: &str) -> Option<&HullDef> {
        self.ship_parts.hulls.iter().find(|h| h.id == id)
    }

    pub fn part(&self, id: &str) -> Option<&ShipPartDef> {
        self.ship_parts.parts.iter().find(|p| p.id == id)
    }
}

/// Inspect an optional external `stellaris-headless` `assets.sqlite` database in read-only mode.
/// This keeps `starcompany` directly compatible with Stellaris asset snapshots when present.
pub fn probe_external_stellaris_assets(
    sqlite_path: impl AsRef<Path>,
) -> Result<ExternalStellarisSnapshotInfo, DataError> {
    let conn = rusqlite::Connection::open_with_flags(
        sqlite_path.as_ref(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| DataError::ExternalSqlite(e.to_string()))?;

    let version: String = conn
        .query_row("SELECT value FROM meta WHERE key='version'", [], |r| r.get(0))
        .map_err(|e| DataError::ExternalSqlite(e.to_string()))?;
    let base_asset_count: i64 = conn
        .query_row("SELECT count(*) FROM asset WHERE source='base'", [], |r| {
            r.get(0)
        })
        .map_err(|e| DataError::ExternalSqlite(e.to_string()))?;
    let script_doc_count: i64 = conn
        .query_row(
            "SELECT count(*) FROM asset WHERE source='script_docs'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| DataError::ExternalSqlite(e.to_string()))?;

    Ok(ExternalStellarisSnapshotInfo {
        version,
        base_asset_count,
        script_doc_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_validates_repo_data() {
        let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        let dir = manifest_dir.join("../../data");
        let rules = GameRules::load_from_dir(&dir).expect("repo data should load cleanly");
        assert_eq!(rules.resources.len(), 6);
        assert_eq!(rules.jobs.len(), 10);
        assert!(rules.buildings.len() >= 9);
        assert!(rules.rd_projects.len() >= 15);
        assert!(rules.presets.len() >= 3);
        assert_eq!(rules.world_packs.len(), 2);
        assert_eq!(rules.manufacturing.industrial_goods.len(), 3);
        assert_eq!(rules.manufacturing.processes.len(), 5);
        assert!(rules.manufacturing.workshop_improvements.len() >= 3);
        assert_eq!(rules.ship_parts.hulls.len(), 3);
        assert!(rules.ship_parts.parts.len() >= 14);
        assert!(rules.systems.len() >= 20);
        assert!(rules.star_polities.len() >= 7);
        let mapped_npcs = rules.systems.iter().filter(|s| s.npc_company_id.is_some()).count();
        assert_eq!(mapped_npcs, rules.manufacturing.npc_companies.len());
    }
}
