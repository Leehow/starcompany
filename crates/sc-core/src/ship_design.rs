//! Modular ship engineering calculator & hard-constraint validator.
//!
//! Enforces spatial zone placement (stern thrusters, exterior radiators/armor,
//! hardpoint weapons), structural mass limits, power balance, thermal dissipation,
//! acceleration, and Tsiolkovsky Delta-v range trade-offs.

use std::collections::{BTreeMap, BTreeSet};

use sc_data::GameRules;
use serde::{Deserialize, Serialize};

const STANDARD_GRAVITY: f64 = 9.81;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SlotInstall {
    pub slot_id: String,
    pub part_id: String,
    pub process_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipBlueprint {
    pub id: String,
    pub name: String,
    pub hull_id: String,
    pub slots: Vec<SlotInstall>,
    #[serde(default)]
    pub maturity: u32,
    #[serde(default)]
    pub built_count: u32,
    #[serde(default)]
    pub prototype_tested: bool,
    #[serde(default)]
    pub created_on: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractRequirements {
    pub role: String,
    pub min_cargo: f64,
    pub min_mining: f64,
    pub min_firepower: f64,
    pub min_armor: f64,
    pub min_accel: f64,
    pub min_delta_v: f64,
    pub min_reliability: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyEngineeringBonuses {
    pub thermal_mult: f64,
    pub reliability_add: f64,
    pub licensed_processes: Vec<String>,
}

impl Default for CompanyEngineeringBonuses {
    fn default() -> Self {
        Self {
            thermal_mult: 1.0,
            reliability_add: 0.0,
            licensed_processes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialCostLine {
    pub id: String,
    pub label: String,
    pub quantity: f64,
    pub unit_price: f64,
    pub total_value: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BuildCostBreakdown {
    pub total_bom_value: f64,
    pub parts_used: Vec<MaterialCostLine>,
    pub stock_used: Vec<MaterialCostLine>,
    pub procured: Vec<MaterialCostLine>,
    pub stock_value_used: f64,
    pub cash_to_spend: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipEngineeringReport {
    pub valid: bool,
    pub hull_id: String,
    pub hull_name: String,
    pub role: String,
    pub dry_mass: f64,
    pub fuel_mass: f64,
    pub cargo_capacity: f64,
    pub wet_mass: f64,
    pub max_structural_mass: f64,
    pub total_thrust_kn: f64,
    pub effective_isp: f64,
    pub acceleration_ms2: f64,
    pub delta_v_ms: f64,
    pub power_gen: f64,
    pub power_draw: f64,
    pub power_margin: f64,
    pub heat_gen: f64,
    pub heat_dissipation: f64,
    pub heat_margin: f64,
    pub armor: f64,
    pub mining_power: f64,
    pub firepower: f64,
    pub reliability: f64,
    pub total_labor_hours: u32,
    pub estimated_material_cost: f64,
    pub material_bom: BTreeMap<String, f64>,
    pub part_bom: BTreeMap<String, u32>,
    #[serde(default)]
    pub slot_errors: BTreeMap<String, String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceCheckResult {
    pub passed: bool,
    pub reasons: Vec<String>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Evaluate a modular ship blueprint with hard physical & process trade-offs.
pub fn evaluate_blueprint(
    rules: &GameRules,
    blueprint: &ShipBlueprint,
    unlocked_rd: Option<&[String]>,
    market_prices: Option<&BTreeMap<String, f64>>,
) -> ShipEngineeringReport {
    evaluate_blueprint_with_bonuses(
        rules,
        blueprint,
        unlocked_rd,
        market_prices,
        &CompanyEngineeringBonuses::default(),
    )
}

/// Evaluate a modular ship blueprint including company workshop improvements and licensed processes.
pub fn evaluate_blueprint_with_bonuses(
    rules: &GameRules,
    blueprint: &ShipBlueprint,
    unlocked_rd: Option<&[String]>,
    market_prices: Option<&BTreeMap<String, f64>>,
    bonuses: &CompanyEngineeringBonuses,
) -> ShipEngineeringReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut material_bom: BTreeMap<String, f64> = BTreeMap::new();
    let mut part_bom: BTreeMap<String, u32> = BTreeMap::new();
    let mut slot_errors: BTreeMap<String, String> = BTreeMap::new();

    let Some(hull) = rules.hull(&blueprint.hull_id) else {
        return ShipEngineeringReport {
            valid: false,
            hull_id: blueprint.hull_id.clone(),
            hull_name: "未知船体".into(),
            role: "unknown".into(),
            dry_mass: 0.0,
            fuel_mass: 0.0,
            cargo_capacity: 0.0,
            wet_mass: 0.0,
            max_structural_mass: 0.0,
            total_thrust_kn: 0.0,
            effective_isp: 0.0,
            acceleration_ms2: 0.0,
            delta_v_ms: 0.0,
            power_gen: 0.0,
            power_draw: 0.0,
            power_margin: 0.0,
            heat_gen: 0.0,
            heat_dissipation: 0.0,
            heat_margin: 0.0,
            armor: 0.0,
            mining_power: 0.0,
            firepower: 0.0,
            reliability: 0.0,
            total_labor_hours: 0,
            estimated_material_cost: 0.0,
            material_bom,
            part_bom,
            slot_errors,
            errors: vec![format!("找不到船体骨架: {}", blueprint.hull_id)],
            warnings,
        };
    };

    if let (Some(unlocked), Some(ref pre)) = (unlocked_rd, &hull.prerequisite_rd) {
        if !unlocked.contains(pre) {
            errors.push(format!("船体「{}」需要前置研发课题 {pre}", hull.name));
        }
    }

    for (mat, &qty) in &hull.base_cost_materials {
        *material_bom.entry(mat.clone()).or_insert(0.0) += qty;
    }

    let mut dry_mass = hull.base_mass;
    let mut max_structural_mass = hull.max_structural_mass;
    let mut armor = hull.base_armor;
    let mut reliability = hull.base_reliability;
    let mut total_labor = f64::from(hull.build_labor);

    let mut total_thrust_kn = 0.0;
    let mut weighted_isp_num = 0.0;
    let mut power_gen = 0.0;
    let mut power_draw = 0.0;
    let mut heat_gen = 0.0;
    let mut heat_dissipation = 0.0;
    let mut cargo_capacity = 0.0;
    let mut fuel_mass = 0.0;
    let mut mining_power = 0.0;
    let mut firepower = 0.0;

    let mut seen_slots = BTreeSet::new();
    let mut thruster_count = 0_u32;
    let mut reactor_count = 0_u32;
    let mut avionics_count = 0_u32;
    let mut radiator_count = 0_u32;

    for inst in &blueprint.slots {
        if !seen_slots.insert(inst.slot_id.as_str()) {
            errors.push(format!("槽位 {} 被重复安装部件", inst.slot_id));
            continue;
        }
        let Some(slot_def) = hull.slots.iter().find(|s| s.id == inst.slot_id) else {
            errors.push(format!("船体 {} 不存在槽位 {}", hull.name, inst.slot_id));
            continue;
        };
        let Some(part) = rules.part(&inst.part_id) else {
            errors.push(format!("槽位 {} 引用了未知部件 {}", inst.slot_id, inst.part_id));
            continue;
        };
        let Some(proc) = rules.process(&inst.process_id) else {
            errors.push(format!(
                "槽位 {} 引用了未知工艺配方 {}",
                inst.slot_id, inst.process_id
            ));
            continue;
        };

        // Hard spatial zone placement rule (e.g., radiators on exterior, thrusters on stern).
        if !part.allowed_zones.iter().any(|z| z == &slot_def.zone) {
            let msg = format!(
                "位置违规：部件「{}」只能装在 [{}]，不可装入槽位 {}（区域：{}）",
                part.name,
                part.allowed_zones.join("/"),
                slot_def.id,
                slot_def.zone
            );
            slot_errors.insert(slot_def.id.clone(), msg.clone());
            errors.push(msg);
        }

        if let Some(unlocked) = unlocked_rd {
            if let Some(ref pre) = part.prerequisite_rd {
                if !unlocked.contains(pre) {
                    let msg = format!("部件「{}」尚未解锁前置研发 {pre}", part.name);
                    slot_errors.entry(slot_def.id.clone()).or_insert_with(|| msg.clone());
                    errors.push(msg);
                }
            }
            if let Some(ref pre) = proc.prerequisite_rd {
                let is_licensed = bonuses.licensed_processes.contains(&proc.id);
                if !unlocked.contains(pre) && !is_licensed {
                    let msg = format!(
                        "工艺「{}」尚未解锁前置研发 {pre}（也可在专利页购买授权）",
                        proc.name
                    );
                    slot_errors.entry(slot_def.id.clone()).or_insert_with(|| msg.clone());
                    errors.push(msg);
                }
            }
        }

        let key = format!("{}@{}", part.id, proc.id);
        *part_bom.entry(key).or_insert(0) += 1;

        for (mat, &qty) in &part.base_materials {
            *material_bom.entry(mat.clone()).or_insert(0.0) += round2(qty * proc.cost_mult);
        }

        // Apply manufacturing process trade-offs (mass vs performance vs heat vs reliability vs labor).
        dry_mass += part.mass * proc.mass_mult;
        max_structural_mass += part.structural_bonus * proc.performance_mult;
        total_labor += f64::from(part.labor_hours) * proc.labor_mult;

        let eff_thrust = part.thrust_kn * proc.performance_mult;
        if eff_thrust > 0.0 {
            thruster_count += 1;
            total_thrust_kn += eff_thrust;
            weighted_isp_num += eff_thrust * part.isp_sec * (1.0 + (proc.performance_mult - 1.0) * 0.5);
        }
        if part.category == "reactor" {
            reactor_count += 1;
        }
        if part.category == "avionics" {
            avionics_count += 1;
        }
        if part.category == "radiator" {
            radiator_count += 1;
        }

        power_gen += part.power_gen * proc.performance_mult;
        power_draw += part.power_draw;
        heat_gen += part.heat_gen * proc.heat_mult;
        heat_dissipation += part.heat_dissipation * proc.performance_mult * bonuses.thermal_mult;
        armor += part.armor * proc.performance_mult;
        cargo_capacity += part.cargo_capacity;
        fuel_mass += part.fuel_capacity;
        mining_power += part.mining_power * proc.performance_mult;
        firepower += part.firepower * proc.performance_mult;
        reliability += part.reliability_delta + proc.reliability_bonus * 0.45;
    }

    // Prototype / maturity learning curve + workshop QA improvements improve reliability & trims build labor.
    let maturity_bonus = (f64::from(blueprint.maturity.min(10))) * 1.2;
    reliability = (reliability + maturity_bonus + bonuses.reliability_add).clamp(20.0, 99.5);
    let maturity_labor_factor = (1.0 - f64::from(blueprint.maturity.min(6)) * 0.04).max(0.75);
    let total_labor_hours = (total_labor * maturity_labor_factor).round().max(20.0) as u32;

    // Mandatory core subsystem checks.
    if thruster_count == 0 {
        errors.push("缺少尾部推进器：飞船无法产生推力与变轨加速。".into());
    }
    if reactor_count == 0 {
        errors.push("缺少能源反应堆：飞船无主电源供给。".into());
    }
    if avionics_count == 0 {
        errors.push("缺少航电与飞控核心：飞船无法稳定导航与姿态控制。".into());
    }

    // Hard engineering balances.
    let power_margin = power_gen - power_draw;
    if power_margin < -0.001 {
        errors.push(format!(
            "能源过载：反应堆总发电 {:.1} MW 小于系统峰值功耗 {:.1} MW（缺口 {:.1} MW）",
            power_gen,
            power_draw,
            -power_margin
        ));
    }

    let heat_margin = heat_dissipation - heat_gen;
    if heat_margin < -0.001 {
        errors.push(format!(
            "热失控风险：外壁散热能力 {:.1} MW 小于满载产热 {:.1} MW（缺口 {:.1} MW，请在 exterior 外壁加装散热器）",
            heat_dissipation,
            heat_gen,
            -heat_margin
        ));
    }
    if radiator_count == 0 && heat_gen > 0.0 {
        errors.push("未在外壁安装任何散热翼板：反应堆与推进热量无法排向太空。".into());
    }

    let wet_mass = dry_mass + fuel_mass + cargo_capacity;
    if wet_mass > max_structural_mass + 0.001 {
        errors.push(format!(
            "结构超载：满载湿重 {:.1} t 超过船体最大结构承重 {:.1} t（请减重或加装龙骨加强框架）",
            wet_mass, max_structural_mass
        ));
    }

    let acceleration_ms2 = if wet_mass > 0.0 {
        total_thrust_kn / wet_mass
    } else {
        0.0
    };
    let effective_isp = if total_thrust_kn > 0.0 {
        weighted_isp_num / total_thrust_kn
    } else {
        0.0
    };
    // Tsiolkovsky rocket equation with full cargo + fuel load.
    let dry_plus_cargo = dry_mass + cargo_capacity;
    let delta_v_ms = if dry_plus_cargo > 0.0 && fuel_mass > 0.0 && effective_isp > 0.0 {
        effective_isp * STANDARD_GRAVITY * ((dry_plus_cargo + fuel_mass) / dry_plus_cargo).ln()
    } else {
        0.0
    };

    if fuel_mass <= 0.0 {
        errors.push("缺少高压低温燃料舱：飞船航程（Delta-v）为 0，无法出航。".into());
    } else if delta_v_ms < 500.0 {
        warnings.push(format!(
            "航程偏短：当前满载 Delta-v 仅 {:.0} m/s，可能无法承接长途运输订单。",
            delta_v_ms
        ));
    }
    if acceleration_ms2 < 5.0 && thruster_count > 0 {
        warnings.push(format!(
            "推重比偏低：满载加速度 {:.2} m/s²，加厚装甲后需注意增配推进器。",
            acceleration_ms2
        ));
    }

    // Estimate direct material cost using current regional prices or base prices.
    let mut estimated_material_cost = 0.0;
    for (mat, &qty) in &material_bom {
        let unit = market_prices
            .and_then(|m| m.get(mat).copied())
            .or_else(|| {
                rules
                    .resource(mat)
                    .map(|r| (r.base_market_price + 1) as f64)
            })
            .or_else(|| rules.industrial_good(mat).map(|g| g.base_price))
            .unwrap_or(5.0);
        estimated_material_cost += round2(qty * unit);
    }

    ShipEngineeringReport {
        valid: errors.is_empty(),
        hull_id: hull.id.clone(),
        hull_name: hull.name.clone(),
        role: hull.role.clone(),
        dry_mass: round2(dry_mass),
        fuel_mass: round2(fuel_mass),
        cargo_capacity: round2(cargo_capacity),
        wet_mass: round2(wet_mass),
        max_structural_mass: round2(max_structural_mass),
        total_thrust_kn: round2(total_thrust_kn),
        effective_isp: round2(effective_isp),
        acceleration_ms2: round2(acceleration_ms2),
        delta_v_ms: round2(delta_v_ms),
        power_gen: round2(power_gen),
        power_draw: round2(power_draw),
        power_margin: round2(power_margin),
        heat_gen: round2(heat_gen),
        heat_dissipation: round2(heat_dissipation),
        heat_margin: round2(heat_margin),
        armor: round2(armor),
        mining_power: round2(mining_power),
        firepower: round2(firepower),
        reliability: round2(reliability),
        total_labor_hours,
        estimated_material_cost: round2(estimated_material_cost),
        material_bom,
        part_bom,
        slot_errors,
        errors,
        warnings,
    }
}

/// Verify whether an engineered blueprint passes a customer contract's acceptance criteria.
pub fn check_contract_acceptance(
    report: &ShipEngineeringReport,
    req: &ContractRequirements,
) -> AcceptanceCheckResult {
    let mut reasons = Vec::new();
    if !report.valid {
        reasons.push("蓝图存在未解决的硬性工程校验错误，无法入坞建造。".into());
        reasons.extend(report.errors.clone());
        return AcceptanceCheckResult {
            passed: false,
            reasons,
        };
    }
    if report.cargo_capacity + 0.01 < req.min_cargo {
        reasons.push(format!(
            "货舱容量 {:.1}t 低于验收标准 {:.1}t",
            report.cargo_capacity, req.min_cargo
        ));
    }
    if report.mining_power + 0.01 < req.min_mining {
        reasons.push(format!(
            "采矿功率 {:.1} 低于验收标准 {:.1}",
            report.mining_power, req.min_mining
        ));
    }
    if report.firepower + 0.01 < req.min_firepower {
        reasons.push(format!(
            "武装火力 {:.1} 低于验收标准 {:.1}",
            report.firepower, req.min_firepower
        ));
    }
    if report.armor + 0.01 < req.min_armor {
        reasons.push(format!(
            "船体装甲 {:.1} 低于当前世界包验收门槛 {:.1}（请在外壁增配/升级装甲包）",
            report.armor, req.min_armor
        ));
    }
    if report.acceleration_ms2 + 0.01 < req.min_accel {
        reasons.push(format!(
            "满载加速度 {:.2} m/s² 低于验收标准 {:.2} m/s²",
            report.acceleration_ms2, req.min_accel
        ));
    }
    if report.delta_v_ms + 0.01 < req.min_delta_v {
        reasons.push(format!(
            "满载航程 Delta-v {:.0} m/s 低于验收标准 {:.0} m/s",
            report.delta_v_ms, req.min_delta_v
        ));
    }
    if report.reliability + 0.01 < req.min_reliability {
        reasons.push(format!(
            "综合可靠性 {:.1}% 低于验收标准 {:.1}%",
            report.reliability, req.min_reliability
        ));
    }
    AcceptanceCheckResult {
        passed: reasons.is_empty(),
        reasons,
    }
}

/// Starter blueprints provided at company founding so the player can immediately test,
/// inspect engineering trade-offs, modify, or clone for specialized orders.
pub fn starter_blueprints(created_on: &str) -> Vec<ShipBlueprint> {
    let mk = |slot: &str, part: &str| SlotInstall {
        slot_id: slot.into(),
        part_id: part.into(),
        process_id: "proc_standard".into(),
    };

    vec![
        ShipBlueprint {
            id: "bp_starter_miner".into(),
            name: "开拓者-I 采矿作业船".into(),
            hull_id: "hull_utility".into(),
            slots: vec![
                mk("stern_1", "thruster_chem"),
                mk("ext_1", "radiator_fin"),
                mk("ext_2", "radiator_fin"),
                mk("int_1", "reactor_fission"),
                mk("int_2", "avionics_std"),
                mk("int_3", "mining_rig"),
                mk("int_4", "fuel_tank"),
            ],
            maturity: 1,
            built_count: 0,
            prototype_tested: false,
            created_on: created_on.into(),
        },
        ShipBlueprint {
            id: "bp_starter_freighter".into(),
            name: "商路-I 轻甲标准货船".into(),
            hull_id: "hull_freighter".into(),
            slots: vec![
                mk("stern_1", "thruster_chem"),
                mk("stern_2", "thruster_chem"),
                mk("ext_1", "radiator_fin"),
                mk("ext_2", "radiator_fin"),
                mk("ext_3", "armor_light"),
                mk("int_1", "reactor_fission"),
                mk("int_2", "avionics_std"),
                mk("int_3", "cargo_bay"),
                mk("int_4", "cargo_bay"),
                mk("int_5", "fuel_tank"),
            ],
            maturity: 1,
            built_count: 0,
            prototype_tested: false,
            created_on: created_on.into(),
        },
        ShipBlueprint {
            id: "bp_starter_corvette".into(),
            name: "卫士-I 轻型护航舰".into(),
            hull_id: "hull_corvette".into(),
            slots: vec![
                mk("stern_1", "thruster_chem"),
                mk("stern_2", "thruster_chem"),
                mk("ext_1", "radiator_fin"),
                mk("ext_2", "radiator_fin"),
                mk("ext_3", "armor_heavy"),
                mk("int_1", "reactor_fission"),
                mk("int_2", "reactor_fission"),
                mk("int_3", "avionics_std"),
                mk("int_4", "fuel_tank"),
                mk("hp_1", "weapon_railgun"),
                mk("hp_2", "weapon_railgun"),
            ],
            maturity: 1,
            built_count: 0,
            prototype_tested: false,
            created_on: created_on.into(),
        },
    ]
}
