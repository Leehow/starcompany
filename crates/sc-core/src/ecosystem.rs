//! Dynamic Full-Chain Corporate Ecosystem & Make-vs-Buy Supply Chain Engine.
//!
//! Covers 8 corporate archetypes spanning upstream raw extraction (`mining_corp`, `energy_corp`),
//! midstream processing/parts/design (`materials_processor`, `parts_manufacturer`, `design_studio`),
//! and downstream assembly/shipbuilding/logistics (`assembly_contractor`, `shipyard`, `transport_line`).
//!
//! Runs strictly once per Monthly 1st macro settlement (zero daily overhead, zero extra Lua crossings)
//! with self-balancing crowding/margin dynamics so 10-year headless simulations stay stable and bounded.

use std::collections::BTreeMap;

use sc_data::GameRules;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::rng::DeterministicRng;
use crate::ship_company::{company_engineering_bonuses, material_label, material_unit_price, BUILD_STAGES};
use crate::ship_design::{evaluate_blueprint_with_bonuses, ShipBlueprint, SlotInstall};
use crate::state::{CashflowLine, PendingOrder, WorldState};

pub const MAX_ECOSYSTEM_COMPANIES: usize = 16;
pub const MIN_ECOSYSTEM_COMPANIES: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcosystemCompany {
    pub id: String,
    pub name: String,
    /// One of: mining_corp, energy_corp, materials_processor, parts_manufacturer,
    /// design_studio, assembly_contractor, shipyard, transport_line
    pub company_type: String,
    /// 0 = upstream raw, 1 = midstream materials/parts/design, 2 = downstream assembly/shipyard/transport
    pub tier: u8,
    pub system_id: String,
    pub owner_polity_id: String,
    /// growing | stable | pivoting | distressed
    pub status: String,
    /// Product/service identifier (resource id, industrial good id, `part_id@process_id`, or service code).
    pub specialty_item: String,
    pub specialty_label: String,
    pub process_id: String,
    pub capacity: u32,
    pub available_stock: u32,
    pub unit_price: f64,
    pub cash: f64,
    pub net_worth: f64,
    pub monthly_profit: f64,
    pub margin_pct: f64,
    pub age_months: u32,
    pub distress_months: u32,
    pub founded_on: String,
    pub last_event: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcosystemEventLog {
    pub date: String,
    /// founded | expanded | pivoted | bankrupt | player_deal
    pub kind: String,
    pub company_name: String,
    pub company_type: String,
    pub system_id: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintLicenseContract {
    pub id: String,
    pub blueprint_id: String,
    pub blueprint_name: String,
    pub buyer_id: String,
    pub buyer_name: String,
    pub signed_on: String,
    pub royalty_per_month: f64,
    pub total_earned: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectorNicheHealth {
    pub company_type: String,
    pub label: String,
    pub tier: u8,
    pub company_count: usize,
    pub margin_pct: f64,
    /// booming | balanced | crowded
    pub climate: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerCorporateProfile {
    /// integrated | design_house | parts_specialist | pure_assembler | raw_materials
    pub focus_mode: String,
    /// Per-layer make-vs-buy policy: layer0, layer1, layer2, assembly -> auto | in_house | outsource
    pub sourcing_policies: BTreeMap<String, String>,
    pub blueprint_licenses: Vec<BlueprintLicenseContract>,
    pub total_b2b_sales: f64,
    pub total_b2b_purchases: f64,
    pub total_blueprint_royalties: f64,
}

impl Default for PlayerCorporateProfile {
    fn default() -> Self {
        Self {
            focus_mode: "integrated".into(),
            sourcing_policies: BTreeMap::from([
                ("layer0".into(), "auto".into()),
                ("layer1".into(), "auto".into()),
                ("layer2".into(), "auto".into()),
                ("assembly".into(), "in_house".into()),
            ]),
            blueprint_licenses: Vec::new(),
            total_b2b_sales: 0.0,
            total_b2b_purchases: 0.0,
            total_blueprint_royalties: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EcosystemState {
    pub companies: Vec<EcosystemCompany>,
    pub events: Vec<EcosystemEventLog>,
    pub niche_health: Vec<SectorNicheHealth>,
    pub total_births: u32,
    pub total_pivots: u32,
    pub total_exits: u32,
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcosystemSummary {
    pub total_companies: usize,
    pub by_type: BTreeMap<String, usize>,
    pub total_births: u32,
    pub total_pivots: u32,
    pub total_exits: u32,
    pub niche_health: Vec<SectorNicheHealth>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn type_label(company_type: &str) -> &'static str {
    match company_type {
        "mining_corp" => "采矿公司",
        "energy_corp" => "能源采集公司",
        "materials_processor" => "材料加工公司",
        "parts_manufacturer" => "核心部件制造",
        "design_studio" => "飞船设计工作室",
        "assembly_contractor" => "总装代工船坞",
        "shipyard" => "区域综合船厂",
        "transport_line" => "星际航运物流",
        _ => "星区工业公司",
    }
}

pub fn type_tier(company_type: &str) -> u8 {
    match company_type {
        "mining_corp" | "energy_corp" => 0,
        "materials_processor" | "parts_manufacturer" | "design_studio" => 1,
        _ => 2,
    }
}

const ALL_TYPES: [&str; 8] = [
    "mining_corp",
    "energy_corp",
    "materials_processor",
    "parts_manufacturer",
    "design_studio",
    "assembly_contractor",
    "shipyard",
    "transport_line",
];

fn preferred_systems_for(company_type: &str) -> &'static [&'static str] {
    match company_type {
        "mining_corp" => &["belt", "pyrite_reach", "cinder_rift", "iron_crucible"],
        "energy_corp" => &["veridian_spire", "silk_nebula", "bastion_prime", "vanguard_watch"],
        "materials_processor" => &["cinder_rift", "relay", "haven", "rim"],
        "parts_manufacturer" => &["relay", "cinder_rift", "rim", "silk_nebula"],
        "design_studio" => &["silk_nebula", "veridian_spire", "lyra_crossing", "aurelia_core"],
        "assembly_contractor" => &["haven", "relay", "rim", "vanguard_watch"],
        "shipyard" => &["meridian_gate", "frontier", "cinder_rift", "rim"],
        "transport_line" => &["meridian_gate", "frontier", "lyra_crossing", "relay"],
        _ => &["relay", "haven"],
    }
}

fn name_pool_for(company_type: &str) -> &'static [&'static str] {
    match company_type {
        "mining_corp" => &[
            "火星深掘矿业联合体",
            "黄铁裂谷重型采掘社",
            "精金小行星矿业局",
            "赤铁星带矿砂集团",
            "铸造支脉钻探公司",
        ],
        "energy_corp" => &[
            "星炬聚变能源局",
            "脉冲星阵列采能社",
            "蓝巨星戴森集能公司",
            "圣光反应堆能源行会",
            "虚空电弧供能集团",
        ],
        "materials_processor" => &[
            "黑曜陶钢精炼社",
            "余烬复合材料工坊",
            "超导微晶蚀刻财团",
            "泰拉重甲轧制厂",
            "星环精密冶金局",
        ],
        "parts_manufacturer" => &[
            "圣铸精密推进器厂",
            "红星热控翼板制造社",
            "卡迪亚重甲模块工坊",
            "奇点聚变堆芯公司",
            "天琴航电与飞控局",
        ],
        "design_studio" => &[
            "虚空织星蓝图所",
            "灵骨流体力学工作室",
            "圣港舰船架构研究院",
            "高比冲宇航设计局",
            "星区特种舰艇设计院",
        ],
        "assembly_contractor" => &[
            "静湾龙骨总装社",
            "轨道快装船坞外包团",
            "先锋模块化合拢船坞",
            "圣盾战备抢修总装厂",
            "中继星港泊位承包商",
        ],
        "shipyard" => &[
            "子午自由港造船厂",
            "开拓者星际船业",
            "红钢联合船厂",
            "边境民用舰船制造局",
            "外环重工造船社",
        ],
        "transport_line" => &[
            "子午快运星际航运",
            "导航者干线物流集团",
            "星语商路驳船联盟",
            "天琴冷链星际货运",
            "开拓者远洋补给航运",
        ],
        _ => &["星区工业联合体"],
    }
}

fn pick_specialty(
    company_type: &str,
    rules: &GameRules,
    prices: &BTreeMap<String, f64>,
    war: f64,
    rng: &mut DeterministicRng,
) -> (String, String, String, u32, f64) {
    match company_type {
        "mining_corp" => {
            let pick_alloys = war > 0.55 || rng.randrange(100) < 42;
            let item = if pick_alloys { "alloys" } else { "minerals" };
            let p = prices.get(item).copied().unwrap_or(if pick_alloys { 5.0 } else { 2.0 });
            let cap = if pick_alloys { 28 } else { 55 };
            let label = if pick_alloys { "高纯度合金锭" } else { "小行星精选矿物" };
            (item.into(), label.into(), "proc_standard".into(), cap, round2(p * 0.90))
        }
        "energy_corp" => {
            let p = prices.get("energy").copied().unwrap_or(2.0);
            ("energy".into(), "高密度星炬能源包".into(), "proc_standard".into(), 60, round2(p * 0.88))
        }
        "materials_processor" => {
            let choices = if war > 0.55 {
                ["armor_plate", "superconductors", "composites"]
            } else {
                ["composites", "superconductors", "armor_plate"]
            };
            let item = choices[rng.randrange(choices.len() as u32) as usize];
            let p = prices.get(item).copied().unwrap_or(8.0);
            let label = rules
                .industrial_good(item)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| item.to_string());
            (item.into(), label, "proc_standard".into(), 26, round2(p * 0.91))
        }
        "parts_manufacturer" => {
            let catalog: &[(&str, &str)] = if war > 0.55 {
                &[
                    ("armor_heavy", "proc_standard"),
                    ("weapon_railgun", "proc_standard"),
                    ("thruster_chem", "proc_budget_cast"),
                    ("radiator_fin", "proc_standard"),
                ]
            } else {
                &[
                    ("thruster_chem", "proc_standard"),
                    ("radiator_fin", "proc_standard"),
                    ("cargo_bay", "proc_budget_cast"),
                    ("armor_heavy", "proc_standard"),
                ]
            };
            let (pid, proc_id) = catalog[rng.randrange(catalog.len() as u32) as usize];
            let part = rules.part(pid);
            let proc = rules.process(proc_id);
            let pname = part.map(|x| x.name.as_str()).unwrap_or(pid);
            let prname = proc.map(|x| x.name.as_str()).unwrap_or(proc_id);
            let base_cost: f64 = part
                .map(|x| {
                    x.base_materials
                        .iter()
                        .map(|(m, &q)| q * prices.get(m).copied().unwrap_or(6.0))
                        .sum::<f64>()
                })
                .unwrap_or(45.0);
            let mult = proc.map(|x| x.cost_mult).unwrap_or(1.0);
            let quote = round2((base_cost * mult * 1.12).max(22.0));
            (
                format!("{pid}@{proc_id}"),
                format!("{pname} [{prname}]"),
                proc_id.into(),
                6,
                quote,
            )
        }
        "design_studio" => {
            let blueprints = [
                ("studio_armored_miner", "成品蓝图：重甲碎石矿船（防劫掠定型）", 135.0),
                ("studio_long_freighter", "成品蓝图：远洋高Δv干线货轮", 165.0),
                ("studio_bastion_corvette", "成品蓝图：卡迪亚级护航突击舰", 185.0),
            ];
            let (code, lbl, fee) = blueprints[rng.randrange(blueprints.len() as u32) as usize];
            (code.into(), lbl.into(), "proc_precision_light".into(), 2, fee)
        }
        "assembly_contractor" => (
            "hull_assembly".into(),
            "轨道龙骨代工工时（外包加速在建船）".into(),
            "proc_standard".into(),
            60,
            1.45, // credits per labor hour outsourced
        ),
        "shipyard" => (
            "regional_hull".into(),
            "区域整船建造与蓝图求购".into(),
            "proc_budget_cast".into(),
            95,
            320.0,
        ),
        "transport_line" => (
            "freight_logistics".into(),
            "跨星系干线运力与商船蓝图采购".into(),
            "proc_standard".into(),
            40,
            18.0,
        ),
        _ => ("minerals".into(), "通用工业原料".into(), "proc_standard".into(), 30, 3.0),
    }
}

fn spawn_company(
    eco: &mut EcosystemState,
    company_type: &str,
    rules: &GameRules,
    prices: &BTreeMap<String, f64>,
    war: f64,
    date: &str,
    rng: &mut DeterministicRng,
    forced_system: Option<&str>,
) -> EcosystemCompany {
    eco.seq += 1;
    let seq = eco.seq;
    let pool = name_pool_for(company_type);
    let base_name = pool[(seq as usize + rng.randrange(pool.len() as u32) as usize) % pool.len()];
    // Ensure distinct visible names
    let existing_same = eco.companies.iter().filter(|c| c.name.starts_with(base_name)).count();
    let name = if existing_same == 0 {
        base_name.to_string()
    } else {
        format!("{base_name} #{}", existing_same + 1)
    };

    let sys_id = if let Some(s) = forced_system {
        s.to_string()
    } else {
        let prefs = preferred_systems_for(company_type);
        let valid: Vec<&str> = prefs
            .iter()
            .copied()
            .filter(|id| rules.system(id).is_some())
            .collect();
        if valid.is_empty() {
            "relay".into()
        } else {
            valid[rng.randrange(valid.len() as u32) as usize].to_string()
        }
    };
    let owner_polity_id = rules
        .system(&sys_id)
        .map(|s| s.owner_id.clone())
        .unwrap_or_else(|| "player_core".into());

    let (specialty_item, specialty_label, process_id, capacity, unit_price) =
        pick_specialty(company_type, rules, prices, war, rng);
    let starting_cash = round2(220.0 + f64::from(rng.randrange(140)));

    EcosystemCompany {
        id: format!("eco_{seq}"),
        name,
        company_type: company_type.into(),
        tier: type_tier(company_type),
        system_id: sys_id,
        owner_polity_id,
        status: "growing".into(),
        specialty_item,
        specialty_label,
        process_id,
        capacity,
        available_stock: capacity,
        unit_price,
        cash: starting_cash,
        net_worth: round2(starting_cash + f64::from(capacity) * 4.5),
        monthly_profit: 0.0,
        margin_pct: 12.0,
        age_months: 0,
        distress_months: 0,
        founded_on: date.into(),
        last_event: format!("{} 顺应星区市场缺口正式挂牌成立", date),
    }
}

fn push_eco_event(
    eco: &mut EcosystemState,
    date: &str,
    kind: &str,
    company_name: &str,
    company_type: &str,
    system_id: &str,
    summary: String,
) {
    eco.events.push(EcosystemEventLog {
        date: date.into(),
        kind: kind.into(),
        company_name: company_name.into(),
        company_type: company_type.into(),
        system_id: system_id.into(),
        summary,
    });
    if eco.events.len() > 36 {
        let excess = eco.events.len() - 36;
        eco.events.drain(0..excess);
    }
}

/// Seed Turn-0 full-chain corporate ecosystem across the Warhammer 40K sector map.
pub fn initial_ecosystem(
    rules: &GameRules,
    world_pack_id: &str,
    prices: &BTreeMap<String, f64>,
    start_date: &str,
    seed: &str,
) -> EcosystemState {
    let mut eco = EcosystemState::default();
    let war = rules
        .world_pack(world_pack_id)
        .map(|p| p.war_intensity)
        .unwrap_or(0.25);
    let mut rng = DeterministicRng::from_label(seed, "init_ecosystem");

    // 7 balanced starter companies spanning all upstream / midstream / downstream roles!
    let starters = [
        ("mining_corp", "belt"),
        ("energy_corp", "veridian_spire"),
        ("materials_processor", "cinder_rift"),
        ("parts_manufacturer", "relay"),
        ("design_studio", "silk_nebula"),
        ("assembly_contractor", "haven"),
        ("transport_line", "meridian_gate"),
    ];
    for (ctype, sys_id) in starters {
        let comp = spawn_company(&mut eco, ctype, rules, prices, war, start_date, &mut rng, Some(sys_id));
        eco.companies.push(comp);
    }
    eco.niche_health = compute_niche_health(&eco.companies, rules, prices, war, 6);
    eco
}

fn ideal_count_for(company_type: &str, war: f64) -> f64 {
    match company_type {
        "mining_corp" => if war > 0.55 { 2.3 } else { 1.8 },
        "energy_corp" => 1.5,
        "materials_processor" => if war > 0.55 { 2.4 } else { 2.0 },
        "parts_manufacturer" => if war > 0.55 { 2.4 } else { 1.9 },
        "design_studio" => if war > 0.55 { 1.2 } else { 1.6 },
        "assembly_contractor" => if war > 0.55 { 1.8 } else { 1.4 },
        "shipyard" => 1.3,
        "transport_line" => if war > 0.55 { 1.3 } else { 2.0 },
        _ => 1.5,
    }
}

fn price_ratio(rules: &GameRules, prices: &BTreeMap<String, f64>, key: &str) -> f64 {
    let cur = prices.get(key).copied().unwrap_or(5.0);
    let base = rules
        .resource(key)
        .map(|r| (r.base_market_price + 1) as f64)
        .or_else(|| rules.industrial_good(key).map(|g| g.base_price))
        .unwrap_or(5.0);
    (cur / base.max(0.1)).clamp(0.55, 2.1)
}

fn compute_niche_health(
    companies: &[EcosystemCompany],
    rules: &GameRules,
    prices: &BTreeMap<String, f64>,
    war: f64,
    open_contracts: usize,
) -> Vec<SectorNicheHealth> {
    let min_r = price_ratio(rules, prices, "minerals");
    let alloy_r = price_ratio(rules, prices, "alloys");
    let eng_r = price_ratio(rules, prices, "energy");
    let comp_r = price_ratio(rules, prices, "composites");
    let super_r = price_ratio(rules, prices, "superconductors");
    let armor_r = price_ratio(rules, prices, "armor_plate");

    let mut out = Vec::new();
    for &ctype in &ALL_TYPES {
        let count = companies.iter().filter(|c| c.company_type == ctype).count();
        let ideal = ideal_count_for(ctype, war);
        let crowd_drag = ((count as f64) - ideal) * 9.5;
        let base_margin = match ctype {
            "mining_corp" => 11.0 + ((min_r + alloy_r) * 0.5 - 1.0) * 28.0 + war * 4.0,
            "energy_corp" => 10.0 + (eng_r - 1.0) * 26.0 + (companies.len() as f64 - 7.0) * 0.6,
            "materials_processor" => {
                let spread = ((comp_r + super_r + armor_r) / 3.0) - ((min_r + alloy_r) * 0.5) * 0.65;
                11.0 + (spread - 0.35) * 24.0 + war * 5.0
            }
            "parts_manufacturer" => {
                12.5 + ((super_r + armor_r) * 0.5 - 1.0) * 18.0 + war * 7.5 + (open_contracts as f64 - 5.0) * 1.0
            }
            "design_studio" => 13.0 + (1.0 - war) * 6.0 + (open_contracts as f64 - 4.0) * 1.2,
            "assembly_contractor" => 10.5 + war * 8.0 + (open_contracts as f64 - 5.0) * 1.5,
            "shipyard" => 9.5 + war * 5.5 + (open_contracts as f64 - 5.0) * 1.8 - (alloy_r - 1.0) * 12.0,
            "transport_line" => 12.0 + (1.0 - war) * 8.5 + (comp_r - 1.0) * -6.0,
            _ => 8.0,
        };
        let margin_pct = round2((base_margin - crowd_drag).clamp(-18.0, 36.0));
        let climate = if margin_pct >= 12.0 {
            "booming"
        } else if margin_pct <= 1.0 {
            "crowded"
        } else {
            "balanced"
        };
        out.push(SectorNicheHealth {
            company_type: ctype.into(),
            label: type_label(ctype).into(),
            tier: type_tier(ctype),
            company_count: count,
            margin_pct,
            climate: climate.into(),
        });
    }
    out
}

/// Coarse-grained Monthly 1st evolution of the full-chain corporate ecosystem:
/// 1. Settle player blueprint licensing royalties into `EconomyLedger`
/// 2. Compute live per-niche profit margins from real prices, war climate & crowding
/// 3. Update cash/stock/quotes, inject real supply-demand feedback into regional market clearing
/// 4. Organically expand winners, pivot struggling companies, retire bankrupt firms & birth new startups
pub fn advance_ecosystem_month(
    state: &mut WorldState,
    rules: &GameRules,
    cashflows: &mut Vec<CashflowLine>,
    notes: &mut Vec<String>,
) {
    let date = state.date.clone();
    let war = rules
        .world_pack(&state.ship_company.world_pack_id)
        .map(|p| p.war_intensity)
        .unwrap_or(0.25);

    // 1. Collect ongoing player Blueprint Licensing royalties (for Design Studio / specialized playstyles!)
    let mut bp_royalty_total = 0.0;
    let lic_count = state.ship_company.corporate_profile.blueprint_licenses.len();
    for lic in &mut state.ship_company.corporate_profile.blueprint_licenses {
        bp_royalty_total += lic.royalty_per_month;
        lic.total_earned = round2(lic.total_earned + lic.royalty_per_month);
    }
    bp_royalty_total = round2(bp_royalty_total);
    if bp_royalty_total > 0.0 {
        let cap = state
            .capacity
            .get("trade")
            .copied()
            .unwrap_or(Milli::from_int(50_000));
        let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
        let next = (cur + Milli::from_f64(bp_royalty_total)).min(cap);
        let actual = round2((next - cur).to_f64());
        state.resources.insert("trade".into(), next);
        state.ship_company.corporate_profile.total_blueprint_royalties = round2(
            state.ship_company.corporate_profile.total_blueprint_royalties + actual,
        );
        if actual > 0.0 {
            cashflows.push(CashflowLine {
                kind: "blueprint_royalty".into(),
                label: format!("飞船蓝图授权月版税（{lic_count} 份合约）"),
                resource: "trade".into(),
                amount: Milli::from_f64(actual),
            });
        }
    }

    // 2. Compute live niche health from current market prices & company crowding.
    let prices_snapshot = state.ship_company.market_prices.clone();
    let open_ctrs = state.ship_company.contracts_available.len();
    let health = compute_niche_health(
        &state.ship_company.ecosystem.companies,
        rules,
        &prices_snapshot,
        war,
        open_ctrs,
    );
    let margin_by_type: BTreeMap<String, f64> = health
        .iter()
        .map(|h| (h.company_type.clone(), h.margin_pct))
        .collect();

    let mut rng = DeterministicRng::from_label(
        &state.seed,
        &format!("eco_month:{}", state.months_elapsed),
    );

    // 3. Update every live ecosystem company: profit, supply-demand feedback, stock & quotes, expansion/pivot/exit.
    let mut supply_delta: BTreeMap<String, f64> = BTreeMap::new();
    let mut survivors = Vec::new();
    let mut pending_events: Vec<(String, String, String, String, String)> = Vec::new();
    let mut pivots = 0_u32;
    let mut exits = 0_u32;

    // Best candidate niche for struggling firms to pivot into
    let hottest = health
        .iter()
        .max_by(|a, b| a.margin_pct.partial_cmp(&b.margin_pct).unwrap_or(std::cmp::Ordering::Equal))
        .cloned();

    let total_before = state.ship_company.ecosystem.companies.len();

    for mut comp in std::mem::take(&mut state.ship_company.ecosystem.companies) {
        comp.age_months += 1;
        let niche_margin = margin_by_type.get(&comp.company_type).copied().unwrap_or(6.0);
        // Sector cyclical boom/slump wave + firm execution variance so weak firms genuinely pivot or exit
        let phase = match comp.company_type.as_str() {
            "mining_corp" => 0.0,
            "energy_corp" => 1.1,
            "materials_processor" => 2.2,
            "parts_manufacturer" => 3.3,
            "design_studio" => 4.2,
            "assembly_contractor" => 5.1,
            "shipyard" => 0.7,
            "transport_line" => 2.8,
            _ => 0.0,
        };
        let cycle_wave = ((state.months_elapsed as f64) * 0.16 + phase).sin() * 5.2;
        let jitter = ((rng.randrange(101) as f64) - 50.0) * 0.1;
        let eff_margin = round2(niche_margin + cycle_wave + jitter - 1.5);
        comp.margin_pct = eff_margin;

        let scale_rev = match comp.company_type.as_str() {
            "mining_corp" | "energy_corp" => f64::from(comp.capacity) * 2.4,
            "materials_processor" => f64::from(comp.capacity) * 5.2,
            "parts_manufacturer" => f64::from(comp.capacity) * 22.0,
            "design_studio" => 115.0 + f64::from(comp.capacity) * 24.0,
            "assembly_contractor" => f64::from(comp.capacity) * 2.1,
            "shipyard" => 165.0 + f64::from(comp.capacity) * 1.1,
            "transport_line" => 110.0 + f64::from(comp.capacity) * 2.2,
            _ => 100.0,
        };
        let profit = round2(scale_rev * (eff_margin / 100.0));
        comp.monthly_profit = profit;
        comp.cash = round2(comp.cash + profit);

        // Supply/demand feedback into regional market clearing
        match comp.company_type.as_str() {
            "mining_corp" | "energy_corp" | "materials_processor" => {
                *supply_delta.entry(comp.specialty_item.clone()).or_insert(0.0) -=
                    f64::from(comp.capacity) * 0.11;
            }
            "parts_manufacturer" => {
                *supply_delta.entry("composites".into()).or_insert(0.0) += 4.0;
                *supply_delta.entry("superconductors".into()).or_insert(0.0) += 3.0;
                *supply_delta.entry("armor_plate".into()).or_insert(0.0) += 3.0;
            }
            "assembly_contractor" | "shipyard" => {
                *supply_delta.entry("alloys".into()).or_insert(0.0) += 5.0;
                *supply_delta.entry("composites".into()).or_insert(0.0) += 4.0;
            }
            "transport_line" => {
                // Efficient logistics slightly eases sector-wide commodity tightness
                *supply_delta.entry("minerals".into()).or_insert(0.0) -= 4.0;
                *supply_delta.entry("composites".into()).or_insert(0.0) -= 2.0;
            }
            _ => {}
        }

        // Refresh monthly purchasable stock and competitive supplier quote
        comp.available_stock = comp.capacity;
        let discount_mult = (0.94 - (eff_margin.clamp(-10.0, 20.0) * 0.002)).clamp(0.84, 1.04);
        match comp.company_type.as_str() {
            "mining_corp" | "energy_corp" | "materials_processor" => {
                if let Some(&mp) = prices_snapshot.get(&comp.specialty_item) {
                    comp.unit_price = round2((mp * discount_mult).max(0.8));
                }
            }
            "parts_manufacturer" => {
                if let Some((pid, proc_id)) = comp.specialty_item.split_once('@') {
                    if let (Some(part), Some(proc)) = (rules.part(pid), rules.process(proc_id)) {
                        let mat_val: f64 = part
                            .base_materials
                            .iter()
                            .map(|(m, &q)| q * prices_snapshot.get(m).copied().unwrap_or(6.0))
                            .sum();
                        comp.unit_price = round2((mat_val * proc.cost_mult * 1.10 * discount_mult).max(18.0));
                    }
                }
            }
            "assembly_contractor" => {
                comp.unit_price = round2((1.45 * (1.0 + war * 0.15) * discount_mult).clamp(1.05, 2.25));
            }
            _ => {}
        }

        // Lifecycle transitions: distress -> pivot or exit; prosperity -> expand!
        if eff_margin < 0.5 {
            comp.distress_months += 1;
            comp.status = "distressed".into();
        } else {
            comp.distress_months = 0;
            comp.status = if eff_margin >= 10.0 { "growing".into() } else { "stable".into() };
        }

        // Check bankruptcy exit (protect floor so sector always stays alive)
        let alive_remaining = survivors.len() + (total_before.saturating_sub(survivors.len() + exits as usize));
        if (comp.cash < 85.0 || comp.distress_months >= 5) && alive_remaining > MIN_ECOSYSTEM_COMPANIES {
            exits += 1;
            pending_events.push((
                "bankrupt".into(),
                comp.name.clone(),
                comp.company_type.clone(),
                comp.system_id.clone(),
                format!(
                    "{} 持续陷入亏损（利润率 {:.1}%），宣布破产清算退出星区",
                    comp.name, comp.margin_pct
                ),
            ));
            continue;
        }

        // Check strategic pivot when distressed and a much hotter niche exists (at most 1 pivot/month)
        if pivots == 0 && comp.distress_months >= 3 && comp.age_months >= 6 && comp.cash >= 160.0 {
            if let Some(ref hot) = hottest {
                if hot.company_type != comp.company_type && hot.margin_pct >= 10.0 {
                    let old_label = type_label(&comp.company_type);
                    let new_type = hot.company_type.clone();
                    let (item, lbl, proc_id, cap, price) =
                        pick_specialty(&new_type, rules, &prices_snapshot, war, &mut rng);
                    comp.company_type = new_type.clone();
                    comp.tier = type_tier(&new_type);
                    comp.specialty_item = item;
                    comp.specialty_label = lbl;
                    comp.process_id = proc_id;
                    comp.capacity = cap;
                    comp.available_stock = cap;
                    comp.unit_price = price;
                    comp.cash = round2(comp.cash - 70.0);
                    comp.distress_months = 0;
                    comp.status = "pivoting".into();
                    comp.last_event = format!(
                        "{} 由「{}」成功转型为「{}」",
                        date,
                        old_label,
                        type_label(&new_type)
                    );
                    pivots += 1;
                    pending_events.push((
                        "pivoted".into(),
                        comp.name.clone(),
                        new_type.clone(),
                        comp.system_id.clone(),
                        format!(
                            "{} 见机从{}转型为{}（新赛道利润率 {:.1}%）",
                            comp.name,
                            old_label,
                            type_label(&new_type),
                            hot.margin_pct
                        ),
                    ));
                }
            }
        } else if comp.cash >= 520.0 && comp.margin_pct >= 8.0 && comp.capacity < 160 {
            // Profitable expansion!
            let boost = ((comp.capacity as f64) * 0.2).round().max(3.0) as u32;
            comp.cash = round2(comp.cash - 180.0);
            comp.capacity = (comp.capacity + boost).min(160);
            comp.available_stock = comp.capacity;
            comp.status = "growing".into();
            comp.last_event = format!("{} 扩建产能 +{}（规模效应提升）", date, boost);
            pending_events.push((
                "expanded".into(),
                comp.name.clone(),
                comp.company_type.clone(),
                comp.system_id.clone(),
                format!(
                    "{} 盈利丰厚，投资 180 信用扩建产能至 {}",
                    comp.name, comp.capacity
                ),
            ));
        }

        comp.net_worth = round2(comp.cash + f64::from(comp.capacity) * 4.5);
        survivors.push(comp);
    }

    state.ship_company.ecosystem.companies = survivors;
    state.ship_company.ecosystem.total_pivots += pivots;
    state.ship_company.ecosystem.total_exits += exits;

    // Apply ecosystem supply-demand relief into market clearing delta
    for (mat, delta) in supply_delta {
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat)
            .or_insert(0.0) += delta;
    }

    // 4. Organic Birth: spawn at most 1 new company per month into the highest-margin underserved niche!
    let live_count = state.ship_company.ecosystem.companies.len();
    if live_count < MAX_ECOSYSTEM_COMPANIES {
        let refreshed = compute_niche_health(
            &state.ship_company.ecosystem.companies,
            rules,
            &prices_snapshot,
            war,
            open_ctrs,
        );
        // Prioritize any empty niche first, otherwise highest margin niche >= 10%
        let target_niche = refreshed
            .iter()
            .find(|h| h.company_count == 0)
            .or_else(|| {
                refreshed
                    .iter()
                    .filter(|h| h.margin_pct >= 10.0)
                    .max_by(|a, b| a.margin_pct.partial_cmp(&b.margin_pct).unwrap_or(std::cmp::Ordering::Equal))
            });

        if let Some(niche) = target_niche {
            // Smooth probabilistic birth cadence (100% if niche is empty, otherwise 45% when booming)
            let should_birth = niche.company_count == 0
                || (live_count < 13 && rng.randrange(100) < 48)
                || (live_count < MAX_ECOSYSTEM_COMPANIES && niche.margin_pct >= 16.0 && rng.randrange(100) < 28);
            if should_birth {
                let ctype = niche.company_type.clone();
                let new_comp = spawn_company(
                    &mut state.ship_company.ecosystem,
                    &ctype,
                    rules,
                    &prices_snapshot,
                    war,
                    &date,
                    &mut rng,
                    None,
                );
                let cname = new_comp.name.clone();
                let sys = new_comp.system_id.clone();
                let sys_name = rules
                    .system(&sys)
                    .map(|s| s.name.as_str())
                    .unwrap_or(&sys);
                let msg = format!(
                    "新公司「{}」（{}）落户{}，切入高利润赛道（当前利润率 {:.1}%）",
                    cname,
                    type_label(&ctype),
                    sys_name,
                    niche.margin_pct
                );
                state.ship_company.ecosystem.companies.push(new_comp);
                state.ship_company.ecosystem.total_births += 1;
                pending_events.push(("founded".into(), cname, ctype, sys, msg.clone()));
                notes.push(format!("{date} · 星区生态：{msg}"));
            }
        }
    }

    for (kind, cname, ctype, sys, summary) in pending_events {
        push_eco_event(
            &mut state.ship_company.ecosystem,
            &date,
            &kind,
            &cname,
            &ctype,
            &sys,
            summary,
        );
    }

    // Store fresh niche health snapshot for UI & benchmarks
    state.ship_company.ecosystem.niche_health = compute_niche_health(
        &state.ship_company.ecosystem.companies,
        rules,
        &state.ship_company.market_prices,
        war,
        state.ship_company.contracts_available.len(),
    );
}

pub fn summarize_ecosystem(eco: &EcosystemState) -> EcosystemSummary {
    let mut by_type = BTreeMap::new();
    for c in &eco.companies {
        *by_type.entry(c.company_type.clone()).or_insert(0) += 1;
    }
    EcosystemSummary {
        total_companies: eco.companies.len(),
        by_type,
        total_births: eco.total_births,
        total_pivots: eco.total_pivots,
        total_exits: eco.total_exits,
        niche_health: eco.niche_health.clone(),
    }
}

pub fn refresh_niche_health(state: &mut WorldState, rules: &GameRules) {
    let war = rules
        .world_pack(&state.ship_company.world_pack_id)
        .map(|p| p.war_intensity)
        .unwrap_or(0.25);
    state.ship_company.ecosystem.niche_health = compute_niche_health(
        &state.ship_company.ecosystem.companies,
        rules,
        &state.ship_company.market_prices,
        war,
        state.ship_company.contracts_available.len(),
    );
}

/// Player Action 1: Declare Corporate Specialization & Per-Layer Sourcing Policies.
pub fn set_corporate_strategy(
    state: &mut WorldState,
    focus_mode: &str,
    sourcing_policies: BTreeMap<String, String>,
) -> Result<(), CoreError> {
    if !matches!(
        focus_mode,
        "integrated" | "design_house" | "parts_specialist" | "pure_assembler" | "raw_materials"
    ) {
        return Err(CoreError::InvalidAction(format!("未知公司战略定位: {focus_mode}")));
    }
    state.ship_company.corporate_profile.focus_mode = focus_mode.into();
    for (layer, policy) in sourcing_policies {
        if matches!(layer.as_str(), "layer0" | "layer1" | "layer2" | "assembly")
            && matches!(policy.as_str(), "auto" | "in_house" | "outsource")
        {
            state
                .ship_company
                .corporate_profile
                .sourcing_policies
                .insert(layer, policy);
        }
    }
    Ok(())
}

/// Player Action 2: Buy raw materials, Layer 1 industrial goods, or Layer 2 crafted parts directly from an ecosystem company!
pub fn buy_from_ecosystem_company(
    state: &mut WorldState,
    rules: &GameRules,
    company_id: &str,
    quantity: u32,
) -> Result<String, CoreError> {
    if quantity == 0 || quantity > 200 {
        return Err(CoreError::InvalidAction("采购数量须为 1~200".into()));
    }
    let idx = state
        .ship_company
        .ecosystem
        .companies
        .iter()
        .position(|c| c.id == company_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星区公司: {company_id}")))?;

    let comp = state.ship_company.ecosystem.companies[idx].clone();
    if !matches!(
        comp.company_type.as_str(),
        "mining_corp" | "energy_corp" | "materials_processor" | "parts_manufacturer"
    ) {
        return Err(CoreError::InvalidAction(
            "该公司不直接销售原料或部件（设计所请采购蓝图，总装公司请外包工时）".into(),
        ));
    }
    if comp.available_stock < quantity {
        return Err(CoreError::InvalidAction(format!(
            "「{}」本月剩余可供库存仅 {} 单位",
            comp.name, comp.available_stock
        )));
    }

    let focus_disc = if state.ship_company.corporate_profile.focus_mode == "pure_assembler" {
        0.94
    } else {
        1.0
    };
    let unit_price = round2(comp.unit_price * focus_disc);
    let total_cost = round2(unit_price * f64::from(quantity));
    let cost_milli = Milli::from_f64(total_cost);
    let have_trade = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if have_trade < cost_milli {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足（本次向「{}」采购需 {:.2}，当前 {:.2}）",
            comp.name,
            total_cost,
            have_trade.to_f64()
        )));
    }

    state
        .resources
        .insert("trade".into(), have_trade - cost_milli);

    match comp.company_type.as_str() {
        "mining_corp" | "energy_corp" => {
            let cap = state
                .capacity
                .get(&comp.specialty_item)
                .copied()
                .unwrap_or(Milli::from_int(50_000));
            let cur = state
                .resources
                .get(&comp.specialty_item)
                .copied()
                .unwrap_or(Milli::ZERO);
            state.resources.insert(
                comp.specialty_item.clone(),
                (cur + Milli::from_int(i64::from(quantity))).min(cap),
            );
            *state
                .ship_company
                .monthly_demand_delta
                .entry(comp.specialty_item.clone())
                .or_insert(0.0) += f64::from(quantity) * 0.5;
        }
        "materials_processor" => {
            *state
                .ship_company
                .industrial_goods
                .entry(comp.specialty_item.clone())
                .or_insert(0.0) += f64::from(quantity);
            *state
                .ship_company
                .monthly_demand_delta
                .entry(comp.specialty_item.clone())
                .or_insert(0.0) += f64::from(quantity) * 0.5;
        }
        "parts_manufacturer" => {
            *state
                .ship_company
                .parts_inventory
                .entry(comp.specialty_item.clone())
                .or_insert(0) += quantity;
        }
        _ => {}
    }

    let c_mut = &mut state.ship_company.ecosystem.companies[idx];
    c_mut.available_stock = c_mut.available_stock.saturating_sub(quantity);
    c_mut.cash = round2(c_mut.cash + total_cost * 0.65);
    c_mut.net_worth = round2(c_mut.cash + f64::from(c_mut.capacity) * 4.5);
    c_mut.last_event = format!("向我方供货 {} ×{}（入账 {:.2}）", comp.specialty_label, quantity, total_cost);

    state.ship_company.corporate_profile.total_b2b_purchases = round2(
        state.ship_company.corporate_profile.total_b2b_purchases + total_cost,
    );
    let date = state.date.clone();
    let label = if comp.company_type == "parts_manufacturer" {
        comp.specialty_label.clone()
    } else {
        material_label(rules, &comp.specialty_item)
    };
    let summary = format!("向「{}」外购 {} ×{}（@{:.2}，共 {:.2}）", comp.name, label, quantity, unit_price, total_cost);
    state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
        date: date.clone(),
        kind: "b2b_buy".into(),
        title: format!("供应链外购 {} ×{}", label, quantity),
        cash_delta: -total_cost,
        detail: format!("供应商：{} · 单价 {:.2}", comp.name, unit_price),
    });
    push_eco_event(
        &mut state.ship_company.ecosystem,
        &date,
        "player_deal",
        &comp.name,
        &comp.company_type,
        &comp.system_id,
        summary.clone(),
    );
    Ok(summary)
}

/// Player Action 3: Sell player-manufactured Layer 1 industrial goods or Layer 2 crafted parts directly into the sector supply chain!
pub fn sell_to_ecosystem(
    state: &mut WorldState,
    rules: &GameRules,
    item_kind: &str,
    item_id: &str,
    quantity: u32,
) -> Result<String, CoreError> {
    if quantity == 0 || quantity > 200 {
        return Err(CoreError::InvalidAction("外销数量须为 1~200".into()));
    }
    let focus = state.ship_company.corporate_profile.focus_mode.as_str();
    let (label, revenue) = match item_kind {
        "layer1" => {
            let have = state
                .ship_company
                .industrial_goods
                .get(item_id)
                .copied()
                .unwrap_or(0.0);
            if have + 0.001 < f64::from(quantity) {
                return Err(CoreError::InvalidAction(format!(
                    "工业品 {} 库存不足（需 {}，现有 {:.1}）",
                    material_label(rules, item_id),
                    quantity,
                    have
                )));
            }
            let unit = material_unit_price(state, rules, item_id);
            let bonus = if focus == "raw_materials" { 1.12 } else { 0.98 };
            let rev = round2(unit * bonus * f64::from(quantity));
            if let Some(v) = state.ship_company.industrial_goods.get_mut(item_id) {
                *v = (*v - f64::from(quantity)).max(0.0);
            }
            *state
                .ship_company
                .monthly_demand_delta
                .entry(item_id.to_string())
                .or_insert(0.0) -= f64::from(quantity) * 0.4;
            (material_label(rules, item_id), rev)
        }
        "layer2" => {
            let have = state
                .ship_company
                .parts_inventory
                .get(item_id)
                .copied()
                .unwrap_or(0);
            if have < quantity {
                return Err(CoreError::InvalidAction(format!(
                    "预制部件 {item_id} 库存不足（需 {quantity}，现有 {have}）"
                )));
            }
            let (pid, proc_id) = item_id
                .split_once('@')
                .ok_or_else(|| CoreError::InvalidAction("部件键格式须为 part_id@process_id".into()))?;
            let part = rules
                .part(pid)
                .ok_or_else(|| CoreError::InvalidAction(format!("未知部件: {pid}")))?;
            let proc = rules
                .process(proc_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("未知工艺: {proc_id}")))?;
            let mat_val: f64 = part
                .base_materials
                .iter()
                .map(|(m, &q)| q * material_unit_price(state, rules, m))
                .sum();
            let spec_bonus = if focus == "parts_specialist" { 1.28 } else { 1.14 };
            let unit = round2((mat_val * proc.cost_mult * spec_bonus).max(16.0));
            let rev = round2(unit * f64::from(quantity));
            let left = have - quantity;
            if left == 0 {
                state.ship_company.parts_inventory.remove(item_id);
            } else {
                state.ship_company.parts_inventory.insert(item_id.into(), left);
            }
            (format!("{} [{}]", part.name, proc.name), rev)
        }
        _ => {
            return Err(CoreError::InvalidAction(
                "外销类别须为 layer1（工业品）或 layer2（工艺零部件）".into(),
            ));
        }
    };

    let cap = state
        .capacity
        .get("trade")
        .copied()
        .unwrap_or(Milli::from_int(50_000));
    let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    let next = (cur + Milli::from_f64(revenue)).min(cap);
    state.resources.insert("trade".into(), next);
    state.ship_company.corporate_profile.total_b2b_sales = round2(
        state.ship_company.corporate_profile.total_b2b_sales + revenue,
    );

    let date = state.date.clone();
    let summary = format!("向星区下游外销 {} ×{}（回款 +{:.2}）", label, quantity, revenue);
    state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
        date: date.clone(),
        kind: "b2b_sell".into(),
        title: format!("向星区外销 {} ×{}", label, quantity),
        cash_delta: revenue,
        detail: format!("战略加成生效 · B2B 供应链直接回款 +{:.2}", revenue),
    });
    push_eco_event(
        &mut state.ship_company.ecosystem,
        &date,
        "player_deal",
        &state.company_name.clone(),
        "player_supplier",
        "home",
        summary.clone(),
    );
    Ok(summary)
}

/// Player Action 4: License a player-designed valid ShipBlueprint to an ecosystem shipyard / transport line (or flagship NPC shipyard)
/// for an upfront signing fee + ongoing monthly blueprint royalties!
pub fn license_blueprint_out(
    state: &mut WorldState,
    rules: &GameRules,
    blueprint_id: &str,
    buyer_company_id: &str,
) -> Result<String, CoreError> {
    let bp = state
        .ship_company
        .blueprints
        .iter()
        .find(|b| b.id == blueprint_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {blueprint_id}")))?;

    let bonuses = company_engineering_bonuses(state, rules);
    let rep = evaluate_blueprint_with_bonuses(
        rules,
        &bp,
        Some(&state.rd.completed),
        Some(&state.ship_company.market_prices),
        &bonuses,
    );
    if !rep.valid {
        return Err(CoreError::InvalidAction("未通过工程校验的蓝图无法对外出售授权".into()));
    }

    if state
        .ship_company
        .corporate_profile
        .blueprint_licenses
        .iter()
        .any(|l| l.blueprint_id == bp.id && l.buyer_id == buyer_company_id)
    {
        return Err(CoreError::InvalidAction("该买方公司已签约此蓝图授权，请更换蓝图或买方".into()));
    }

    // Resolve buyer (either an ecosystem shipyard/transport/assembly company or one of the 3 flagship NPC shipyards)
    let (buyer_name, buyer_type, buyer_sys) = if let Some(ec) = state
        .ship_company
        .ecosystem
        .companies
        .iter()
        .find(|c| c.id == buyer_company_id)
    {
        if !matches!(
            ec.company_type.as_str(),
            "shipyard" | "transport_line" | "assembly_contractor"
        ) {
            return Err(CoreError::InvalidAction(
                "仅造船厂、星际航运公司或总装代工企业会采购整船蓝图授权".into(),
            ));
        }
        (ec.name.clone(), ec.company_type.clone(), ec.system_id.clone())
    } else if let Some(npc) = state
        .ship_company
        .npc_companies
        .iter()
        .find(|n| n.id == buyer_company_id)
    {
        (npc.name.clone(), "shipyard".into(), "rim".into())
    } else {
        return Err(CoreError::InvalidAction(format!("找不到目标买方公司: {buyer_company_id}")));
    };

    let focus_mult = if state.ship_company.corporate_profile.focus_mode == "design_house" {
        1.30
    } else {
        1.0
    };
    let quality_factor = 1.0 + (f64::from(bp.maturity) * 0.08) + ((rep.reliability - 75.0).max(0.0) * 0.01);
    let upfront_fee = round2(55.0 * quality_factor * if focus_mult > 1.0 { 1.25 } else { 1.0 });
    let royalty_per_month = round2(14.0 * quality_factor * focus_mult);

    let cap = state
        .capacity
        .get("trade")
        .copied()
        .unwrap_or(Milli::from_int(50_000));
    let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    state
        .resources
        .insert("trade".into(), (cur + Milli::from_f64(upfront_fee)).min(cap));

    let date = state.date.clone();
    state
        .ship_company
        .corporate_profile
        .blueprint_licenses
        .push(BlueprintLicenseContract {
            id: format!("bplic_{}", &Uuid::new_v4().simple().to_string()[..8]),
            blueprint_id: bp.id.clone(),
            blueprint_name: bp.name.clone(),
            buyer_id: buyer_company_id.into(),
            buyer_name: buyer_name.clone(),
            signed_on: date.clone(),
            royalty_per_month,
            total_earned: upfront_fee,
        });
    state.ship_company.corporate_profile.total_blueprint_royalties = round2(
        state.ship_company.corporate_profile.total_blueprint_royalties + upfront_fee,
    );

    let summary = format!(
        "授权蓝图「{}」给 {}（首期 +{:.2} · 月版税 +{:.2}/月）",
        bp.name, buyer_name, upfront_fee, royalty_per_month
    );
    state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
        date: date.clone(),
        kind: "blueprint_license".into(),
        title: format!("对外出售蓝图授权「{}」", bp.name),
        cash_delta: upfront_fee,
        detail: format!("买方：{} · 自下月起新增月版税 +{:.2}/月", buyer_name, royalty_per_month),
    });
    push_eco_event(
        &mut state.ship_company.ecosystem,
        &date,
        "player_deal",
        &buyer_name,
        &buyer_type,
        &buyer_sys,
        summary.clone(),
    );
    Ok(summary)
}

/// Player Action 5: Purchase a turnkey validated blueprint directly from an ecosystem Design Studio!
pub fn buy_studio_blueprint(
    state: &mut WorldState,
    rules: &GameRules,
    company_id: &str,
) -> Result<String, CoreError> {
    let idx = state
        .ship_company
        .ecosystem
        .companies
        .iter()
        .position(|c| c.id == company_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到设计工作室: {company_id}")))?;
    let studio = state.ship_company.ecosystem.companies[idx].clone();
    if studio.company_type != "design_studio" {
        return Err(CoreError::InvalidAction("仅飞船设计工作室出售成品蓝图".into()));
    }

    let fee = round2(studio.unit_price);
    let fee_milli = Milli::from_f64(fee);
    let have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if have < fee_milli {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足（购买工作室成品蓝图需 {:.2}，当前 {:.2}）",
            fee,
            have.to_f64()
        )));
    }

    let date = state.date.clone();
    let (bp_name, hull_id, slots) = match studio.specialty_item.as_str() {
        "studio_bastion_corvette" => (
            format!("{}·壁垒重甲护卫舰", studio.name),
            "hull_corvette",
            vec![
                SlotInstall { slot_id: "stern_1".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "stern_2".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_1".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_2".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_3".into(), part_id: "armor_heavy".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_1".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_2".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_3".into(), part_id: "avionics_std".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_4".into(), part_id: "fuel_tank".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "hp_1".into(), part_id: "weapon_railgun".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "hp_2".into(), part_id: "weapon_railgun".into(), process_id: "proc_standard".into() },
            ],
        ),
        "studio_long_freighter" => (
            format!("{}·远洋重甲商船", studio.name),
            "hull_freighter",
            vec![
                SlotInstall { slot_id: "stern_1".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "stern_2".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_1".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_2".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_3".into(), part_id: "armor_heavy".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_1".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_2".into(), part_id: "avionics_std".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_3".into(), part_id: "cargo_bay".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_4".into(), part_id: "cargo_bay".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_5".into(), part_id: "fuel_tank".into(), process_id: "proc_standard".into() },
            ],
        ),
        _ => (
            format!("{}·重甲碎石矿船", studio.name),
            "hull_utility",
            vec![
                SlotInstall { slot_id: "stern_1".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_1".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "ext_2".into(), part_id: "armor_light".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_1".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_2".into(), part_id: "avionics_std".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_3".into(), part_id: "mining_rig".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_4".into(), part_id: "fuel_tank".into(), process_id: "proc_standard".into() },
            ],
        ),
    };

    let bp = ShipBlueprint {
        id: format!("bp_eco_{}", &Uuid::new_v4().simple().to_string()[..8]),
        name: bp_name.clone(),
        hull_id: hull_id.into(),
        slots,
        maturity: 2, // Pre-validated by studio!
        built_count: 0,
        prototype_tested: true,
        created_on: date.clone(),
    };

    let bonuses = company_engineering_bonuses(state, rules);
    let rep = evaluate_blueprint_with_bonuses(rules, &bp, Some(&state.rd.completed), Some(&state.ship_company.market_prices), &bonuses);
    if !rep.valid {
        return Err(CoreError::InvalidAction(format!(
            "工作室蓝图校验异常：{}",
            rep.errors.join("；")
        )));
    }

    state.resources.insert("trade".into(), have - fee_milli);
    state.ship_company.blueprints.push(bp);

    let s_mut = &mut state.ship_company.ecosystem.companies[idx];
    s_mut.cash = round2(s_mut.cash + fee * 0.75);
    s_mut.net_worth = round2(s_mut.cash + f64::from(s_mut.capacity) * 4.5);
    s_mut.last_event = format!("向我方交付成品蓝图「{}」", bp_name);

    state.ship_company.corporate_profile.total_b2b_purchases = round2(
        state.ship_company.corporate_profile.total_b2b_purchases + fee,
    );
    let summary = format!("向「{}」购入成品验证蓝图「{}」（-{:.2}，成熟度 Lv.2）", studio.name, bp_name, fee);
    state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
        date: date.clone(),
        kind: "b2b_blueprint".into(),
        title: format!("购入成品蓝图「{}」", bp_name),
        cash_delta: -fee,
        detail: format!("设计方：{} · 已入库设计院可直接入坞建造", studio.name),
    });
    push_eco_event(
        &mut state.ship_company.ecosystem,
        &date,
        "player_deal",
        &studio.name,
        &studio.company_type,
        &studio.system_id,
        summary.clone(),
    );
    Ok(summary)
}

/// Player Action 6: Outsource hull assembly labor hours from an ecosystem Assembly Contractor
/// to immediately advance an active shipyard build job!
pub fn outsource_build_assembly(
    state: &mut WorldState,
    build_id: &str,
    company_id: &str,
    labor_hours: u32,
) -> Result<String, CoreError> {
    if labor_hours == 0 || labor_hours > 80 {
        return Err(CoreError::InvalidAction("单次外包工时须为 1~80 小时".into()));
    }
    let c_idx = state
        .ship_company
        .ecosystem
        .companies
        .iter()
        .position(|c| c.id == company_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到总装代工企业: {company_id}")))?;
    let contractor = state.ship_company.ecosystem.companies[c_idx].clone();
    if contractor.company_type != "assembly_contractor" {
        return Err(CoreError::InvalidAction("仅总装代工船坞可承接船体装配工时外包".into()));
    }
    if contractor.available_stock < labor_hours {
        return Err(CoreError::InvalidAction(format!(
            "「{}」本月剩余可外包工时仅 {}h",
            contractor.name, contractor.available_stock
        )));
    }

    let b_idx = state
        .ship_company
        .shipyard_builds
        .iter()
        .position(|b| b.id == build_id)
        .ok_or_else(|| CoreError::InvalidAction("找不到指定的在建船坞任务".into()))?;

    let disc = if state.ship_company.corporate_profile.focus_mode == "pure_assembler" {
        0.85
    } else {
        1.0
    };
    let total_cost = round2(contractor.unit_price * disc * f64::from(labor_hours));
    let cost_milli = Milli::from_f64(total_cost);
    let have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if have < cost_milli {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足（外包 {}h 装配工时需 {:.2}，当前 {:.2}）",
            labor_hours,
            total_cost,
            have.to_f64()
        )));
    }

    state.resources.insert("trade".into(), have - cost_milli);

    let date = state.date.clone();
    let job = &mut state.ship_company.shipyard_builds[b_idx];
    if job.completed_labor_exact < f64::from(job.completed_labor) {
        job.completed_labor_exact = f64::from(job.completed_labor);
    }
    // Cap at total_labor - 0.5 so natural daily tick settles completion & launch ceremony cleanly!
    let max_push = (f64::from(job.total_labor) - 0.5).max(job.completed_labor_exact);
    let before_l = job.completed_labor_exact;
    job.completed_labor_exact = (job.completed_labor_exact + f64::from(labor_hours)).min(max_push);
    let actual_gain = round2(job.completed_labor_exact - before_l);
    job.completed_labor = job.completed_labor_exact.floor().min(f64::from(job.total_labor)) as u32;

    let ratio = (job.completed_labor_exact / f64::from(job.total_labor.max(1))).clamp(0.0, 1.0);
    let idx = ((ratio * (BUILD_STAGES.len() as f64)).floor() as usize).min(BUILD_STAGES.len() - 1);
    job.stage_index = idx;
    job.stage_name = BUILD_STAGES[idx].into();
    let bp_name = job.blueprint_name.clone();
    job.stage_history.push(format!(
        "{} · 外包「{}」加速装配 +{:.1}h（当前 {:.1}/{}h，阶段 {}/4【{}】）",
        date,
        contractor.name,
        actual_gain,
        job.completed_labor_exact,
        job.total_labor,
        idx + 1,
        job.stage_name
    ));

    let c_mut = &mut state.ship_company.ecosystem.companies[c_idx];
    c_mut.available_stock = c_mut.available_stock.saturating_sub(labor_hours);
    c_mut.cash = round2(c_mut.cash + total_cost * 0.70);
    c_mut.net_worth = round2(c_mut.cash + f64::from(c_mut.capacity) * 4.5);
    c_mut.last_event = format!("为我方「{}」外包装配 +{}h", bp_name, labor_hours);

    state.ship_company.corporate_profile.total_b2b_purchases = round2(
        state.ship_company.corporate_profile.total_b2b_purchases + total_cost,
    );
    let summary = format!(
        "向「{}」外包 {}h 总装工时加速「{}」（-{:.2}）",
        contractor.name, labor_hours, bp_name, total_cost
    );
    state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
        date: date.clone(),
        kind: "b2b_outsource".into(),
        title: format!("外包船坞总装加速 +{}h", labor_hours),
        cash_delta: -total_cost,
        detail: format!("承包商：{} · 标的「{}」", contractor.name, bp_name),
    });
    push_eco_event(
        &mut state.ship_company.ecosystem,
        &date,
        "player_deal",
        &contractor.name,
        &contractor.company_type,
        &contractor.system_id,
        summary.clone(),
    );
    Ok(summary)
}

/// Ensure any immediate B2B cash change is captured properly in `pending_orders` when needed.
#[allow(dead_code)]
fn _assert_pending_order_type(_: PendingOrder) {}
