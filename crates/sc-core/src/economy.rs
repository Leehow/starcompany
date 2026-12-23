//! Fixed-point monthly economy, society, and project-based R&D settlement.

use std::collections::BTreeMap;

use sc_data::GameRules;

use crate::hooks::ScriptModifiers;
use crate::milli::{Milli, SCALE};
use crate::state::{
    EconomyLedger, ExpenseLine, JobReport, PlanetSocietyReport, RdProgressLine,
    SocietyProgramInstallment, WorldState,
};

fn round_6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

pub fn team_efficiency(curve: &[f64], teams: u32) -> f64 {
    if teams == 0 {
        return 0.0;
    }
    let idx = (teams as usize).saturating_sub(1);
    if let Some(&v) = curve.get(idx) {
        v
    } else if let Some(&last) = curve.last() {
        let extra = (idx + 1 - curve.len()) as f64;
        last + extra * 0.65
    } else {
        teams as f64
    }
}

pub fn calculate_society(
    rules: &GameRules,
    population: i64,
    enforcer_staffed: i64,
    happiness: f64,
    crime_add: f64,
) -> PlanetSocietyReport {
    let soc = &rules.defines.society;
    let happiness = happiness.clamp(0.0, 100.0);
    let approval = happiness;
    let crime_from_pops = (population as f64) * soc.pop_crime_per_pop * (1.0 - happiness / 100.0);
    let enforcement_units = (enforcer_staffed as f64) / (rules.defines.economy.pop_group_unit as f64);
    let crime_from_enforcers = soc.enforcer_crime_per_100 * enforcement_units;
    let stability_from_enforcers = soc.enforcer_stability_per_100 * enforcement_units;
    let stability_from_approval = if approval < 50.0 {
        (approval - 50.0) * soc.low_happiness_stability_effect
    } else {
        (approval - 50.0) * soc.high_happiness_stability_effect
    };
    let crime = (crime_from_pops + crime_from_enforcers + crime_add).clamp(0.0, 100.0);
    let stability = (soc.base_planet_stability + stability_from_approval + stability_from_enforcers)
        .clamp(0.0, 100.0);

    PlanetSocietyReport {
        happiness: round_6(happiness),
        approval: round_6(approval),
        population,
        enforcer_staffed,
        crime: round_6(crime),
        stability: round_6(stability),
        crime_from_pops: round_6(crime_from_pops),
        crime_from_enforcers: round_6(crime_from_enforcers),
        stability_from_approval: round_6(stability_from_approval),
        stability_from_enforcers: round_6(stability_from_enforcers),
    }
}

pub fn welfare_covered_and_cost(
    rules: &GameRules,
    jobs: &BTreeMap<String, JobReport>,
    unemployed: i64,
) -> (i64, Milli) {
    let worker_staffed: i64 = rules
        .jobs
        .iter()
        .filter(|j| j.stratum == "worker")
        .map(|j| jobs.get(&j.id).map(|r| r.staffed).unwrap_or(0))
        .sum();
    let covered = unemployed + worker_staffed;
    let unit = rules.defines.economy.pop_group_unit;
    let per_100_milli = Milli::from_f64(rules.defines.economy.welfare_goods_per_100).raw();
    // Rounded up to nearest milli so cost is deterministic.
    let due = (covered * per_100_milli + unit / 2) / unit;
    (covered, Milli(due))
}

struct LedgerBook {
    stock: BTreeMap<String, Milli>,
    consumed: BTreeMap<String, Milli>,
    shortages: BTreeMap<String, BTreeMap<String, Milli>>,
    expenses: Vec<ExpenseLine>,
}

impl LedgerBook {
    fn pay(
        &mut self,
        kind: &str,
        label: &str,
        resource: &str,
        demand: Milli,
        quantity: i64,
        quantum: i64,
    ) -> Milli {
        let available = self.stock.get(resource).copied().unwrap_or(Milli::ZERO).raw();
        let req = demand.raw().max(0);
        let q = quantum.max(1);
        let paid_raw = (req.min(available) / q) * q;
        let paid = Milli(paid_raw);
        let short = Milli(req - paid_raw);
        *self
            .consumed
            .entry(resource.to_string())
            .or_insert(Milli::ZERO) += paid;
        if let Some(s) = self.stock.get_mut(resource) {
            *s -= paid;
        }
        if short.raw() > 0 {
            *self
                .shortages
                .entry(label.to_string())
                .or_default()
                .entry(resource.to_string())
                .or_insert(Milli::ZERO) += short;
        }
        self.expenses.push(ExpenseLine {
            kind: kind.to_string(),
            id: label.to_string(),
            resource: resource.to_string(),
            quantity,
            due: Milli(req),
            paid,
            short,
        });
        paid
    }
}

/// Pure monthly forecast without mutating `state`.
pub fn forecast(state: &WorldState, rules: &GameRules, mods: &ScriptModifiers) -> EconomyLedger {
    let resource_keys: Vec<String> = rules.resources.iter().map(|r| r.id.clone()).collect();
    let mut opening: BTreeMap<String, Milli> = BTreeMap::new();
    let mut produced: BTreeMap<String, Milli> = BTreeMap::new();
    let mut book = LedgerBook {
        stock: BTreeMap::new(),
        consumed: BTreeMap::new(),
        shortages: BTreeMap::new(),
        expenses: Vec::new(),
    };

    for res in &rules.resources {
        let open = state
            .resources
            .get(&res.id)
            .copied()
            .unwrap_or(Milli::ZERO);
        let supply = Milli::from_f64(res.base_company_supply);
        opening.insert(res.id.clone(), open);
        produced.insert(res.id.clone(), supply);
        book.stock.insert(res.id.clone(), open + supply);
        book.consumed.insert(res.id.clone(), Milli::ZERO);
    }

    let mut before_orders = opening.clone();
    for order in &state.pending_orders {
        for (res, delta) in &order.delta {
            if let Some(val) = before_orders.get_mut(res) {
                *val -= *delta;
            }
        }
    }

    let mut research_points: BTreeMap<String, Milli> = BTreeMap::new();
    for (disc, &base) in &rules.defines.rd.base_research_supply {
        research_points.insert(disc.clone(), Milli::from_f64(base));
    }

    // 1. Building energy upkeep & online job slots.
    let mut slots = state.homeworld.base_slots.clone();
    let mut buildings_online: BTreeMap<String, u32> = BTreeMap::new();
    for def in &rules.buildings {
        let count = state.homeworld.buildings.get(&def.id).copied().unwrap_or(0);
        buildings_online.insert(def.id.clone(), 0);
        if count == 0 {
            continue;
        }
        let energy_upkeep = Milli::from_f64(def.upkeep.get("energy").copied().unwrap_or(2.0)).raw();
        let funded = if energy_upkeep > 0 {
            let paid = book.pay(
                "building",
                &def.id,
                "energy",
                Milli(i64::from(count) * energy_upkeep),
                i64::from(count),
                energy_upkeep,
            );
            (paid.raw() / energy_upkeep) as u32
        } else {
            count
        };
        buildings_online.insert(def.id.clone(), funded);
        for (job, &added) in &def.job_slots {
            *slots.entry(job.clone()).or_insert(0) += i64::from(funded) * added;
        }
    }

    // 2. Fleet energy upkeep.
    let ship_upkeep = Milli::from_f64(rules.defines.economy.fleet_energy_upkeep_per_ship).raw();
    for fleet in &state.industry.fleets {
        book.pay(
            "fleet",
            &fleet.id,
            "energy",
            Milli(i64::from(fleet.ships) * ship_upkeep),
            i64::from(fleet.ships),
            1,
        );
    }

    // 3. Staff jobs with optional priority job first.
    let population = state.homeworld.population;
    let mut staffing_order: Vec<&sc_data::JobDef> = rules
        .jobs
        .iter()
        .filter(|j| slots.get(&j.id).copied().unwrap_or(0) > 0)
        .collect();
    if let Some(ref prio) = state.homeworld.priority_job {
        staffing_order.sort_by_key(|j| (&j.id != prio, j.order));
    }

    let mut remaining_pop = population;
    let mut assigned: BTreeMap<String, i64> = BTreeMap::new();
    for job in &staffing_order {
        let cap = slots.get(&job.id).copied().unwrap_or(0);
        let filled = cap.min(remaining_pop);
        assigned.insert(job.id.clone(), filled);
        remaining_pop -= filled;
    }

    // 4. Produce jobs (paying household food & consumer goods before trader/research jobs).
    let mut jobs_report: BTreeMap<String, JobReport> = BTreeMap::new();
    let mut households_paid = false;
    let pop_unit = rules.defines.economy.pop_group_unit;

    for job in &rules.jobs {
        let Some(&staffed) = assigned.get(&job.id) else {
            continue;
        };
        if !households_paid && job.id == "trader" {
            households_paid = true;
            let food_req = (population
                * Milli::from_f64(rules.defines.economy.household_food_per_100).raw())
                / pop_unit;
            let cg_req = (population
                * Milli::from_f64(rules.defines.economy.household_goods_per_100).raw())
                / pop_unit;
            book.pay(
                "population",
                "household_food",
                "food",
                Milli(food_req),
                population,
                1,
            );
            book.pay(
                "population",
                "household_goods",
                "consumer_goods",
                Milli(cg_req),
                population,
                1,
            );
        }

        let job_slots = slots.get(&job.id).copied().unwrap_or(0);
        if job.output_kind == "security" || job.output_key.is_none() {
            jobs_report.insert(
                job.id.clone(),
                JobReport {
                    name: job.name.clone(),
                    slots: job_slots,
                    staffed,
                    inputs: BTreeMap::new(),
                    outputs: BTreeMap::new(),
                },
            );
            continue;
        }

        // Flat bonus from online buildings (e.g., purification plant, energy grid).
        let mut effective_rate = job.output_rate;
        for b in &rules.buildings {
            let online = buildings_online.get(&b.id).copied().unwrap_or(0);
            if online > 0 {
                if let Some(&bonus) = b.flat_job_output_bonus.get(&job.id) {
                    effective_rate += bonus * f64::from(online);
                }
            }
        }

        // Multiplicative bonus from R&D + Lua rules.
        let mult = 1.0 + mods.job_output_mult.get(&job.id).copied().unwrap_or(0.0);
        effective_rate *= mult.max(0.0);

        let mut inputs = BTreeMap::new();
        let mut paid_ratio_num = 1_i64;
        let mut paid_ratio_den = 1_i64;

        if let Some(ref input_key) = job.input_key {
            let demand_raw =
                (staffed * Milli::from_f64(job.input_rate).raw()) / job.per_workforce;
            if demand_raw > 0 {
                let paid = book.pay("job", &job.id, input_key, Milli(demand_raw), staffed, 1);
                inputs.insert(input_key.clone(), paid);
                paid_ratio_num = paid.raw();
                paid_ratio_den = demand_raw;
            }
        }

        let base_output_raw =
            (staffed * Milli::from_f64(effective_rate).raw()) / job.per_workforce;
        let output_raw = if paid_ratio_den > 0 {
            (base_output_raw * paid_ratio_num) / paid_ratio_den
        } else {
            0
        };
        let output_milli = Milli(output_raw);

        let mut outputs = BTreeMap::new();
        if let Some(ref out_key) = job.output_key {
            outputs.insert(out_key.clone(), output_milli);
            if job.output_kind == "research" {
                *research_points.entry(out_key.clone()).or_insert(Milli::ZERO) += output_milli;
            } else {
                *produced.entry(out_key.clone()).or_insert(Milli::ZERO) += output_milli;
                *book.stock.entry(out_key.clone()).or_insert(Milli::ZERO) += output_milli;
            }
        }

        jobs_report.insert(
            job.id.clone(),
            JobReport {
                name: job.name.clone(),
                slots: job_slots,
                staffed,
                inputs,
                outputs,
            },
        );
    }

    if !households_paid {
        let food_req = (population
            * Milli::from_f64(rules.defines.economy.household_food_per_100).raw())
            / pop_unit;
        let cg_req = (population
            * Milli::from_f64(rules.defines.economy.household_goods_per_100).raw())
            / pop_unit;
        book.pay(
            "population",
            "household_food",
            "food",
            Milli(food_req),
            population,
            1,
        );
        book.pay(
            "population",
            "household_goods",
            "consumer_goods",
            Milli(cg_req),
            population,
            1,
        );
    }

    // 5. Project-based R&D budget payment & progress calculation.
    let curve = if mods.rd_team_efficiency.is_empty() {
        &rules.defines.rd.team_efficiency_curve
    } else {
        &mods.rd_team_efficiency
    };

    let mut discipline_weight_sum: BTreeMap<String, f64> = BTreeMap::new();
    for active in &state.rd.active {
        if let Some(def) = rules.rd_project(&active.project_id) {
            let eff = team_efficiency(curve, active.assigned_teams);
            *discipline_weight_sum
                .entry(def.discipline.clone())
                .or_insert(0.0) += eff;
        }
    }

    let mut rd_progress: Vec<RdProgressLine> = Vec::new();
    let rd_speed_factor = (1.0 + mods.rd_speed_mult).max(0.1);

    for active in &state.rd.active {
        let Some(def) = rules.rd_project(&active.project_id) else {
            continue;
        };
        let teams = active.assigned_teams.max(1);
        let mut budget_funded = true;
        for (res, &per_team) in &def.monthly_budget {
            let due = Milli::from_f64(per_team * f64::from(teams));
            if due.raw() > 0 {
                let paid = book.pay(
                    "rd_project",
                    &def.id,
                    res,
                    due,
                    i64::from(teams),
                    1,
                );
                if paid.raw() < due.raw() {
                    budget_funded = false;
                }
            }
        }

        let eff = team_efficiency(curve, teams);
        let total_disc_weight = discipline_weight_sum
            .get(&def.discipline)
            .copied()
            .unwrap_or(eff)
            .max(0.001);
        let base_pts = research_points
            .get(&def.discipline)
            .copied()
            .unwrap_or(Milli::ZERO);
        let stored_avail = state
            .rd
            .stored_points
            .get(&def.discipline)
            .copied()
            .unwrap_or(Milli::ZERO);
        // Stored points can boost up to 1x regular discipline output per month.
        let effective_pool = base_pts.to_f64() + stored_avail.min(base_pts).to_f64();

        // Share discipline compute proportionally; multi-team focus also gives a dedicated parallel speedup.
        let share = eff / total_disc_weight;
        let parallel_boost = 1.0 + 0.45 * (eff - 1.0).max(0.0);
        let funding_mult = if budget_funded { 1.0 } else { 0.5 };
        let gained = Milli::from_f64(
            effective_pool * share * parallel_boost * rd_speed_factor * funding_mult,
        );
        let progress_after = (active.progress + gained).min(active.work_required);
        let completed = progress_after >= active.work_required;

        rd_progress.push(RdProgressLine {
            project_id: def.id.clone(),
            project_name: def.name.clone(),
            discipline: def.discipline.clone(),
            teams,
            effective_multiplier: round_6(eff * parallel_boost * rd_speed_factor * funding_mult),
            budget_funded,
            research_gained: gained,
            progress_after,
            work_required: active.work_required,
            completed,
        });
    }

    // 6. Society welfare program & homeworld crime/stability indicators.
    let enforcer_staffed = jobs_report
        .get("enforcer")
        .map(|j| j.staffed)
        .unwrap_or(0);
    let mut base_happiness = rules.defines.society.base_happiness + mods.planet_happiness_add;
    let mut installment = None;

    if let Some(ref prog) = state.homeworld.society_program {
        if prog.status == "active" {
            let (covered, due) = welfare_covered_and_cost(rules, &jobs_report, remaining_pop);
            let paid = book.pay(
                "program",
                "society_program",
                "consumer_goods",
                due,
                covered,
                1,
            );
            let funded = paid.raw() == due.raw();
            if funded {
                base_happiness += rules.defines.economy.welfare_happiness_bonus;
            }
            installment = Some(SocietyProgramInstallment {
                month: prog.elapsed + 1,
                covered_population: covered,
                funded,
                due,
                paid,
                short: due - paid,
                feedback: if funded {
                    "当月福利足额发放，总部星球幸福度 +5%。".into()
                } else {
                    "消费品库存不足，当月未触发福利幸福度加成。".into()
                },
            });
        }
    }

    let planet_society = calculate_society(
        rules,
        population,
        enforcer_staffed,
        base_happiness,
        mods.planet_crime_add,
    );

    // 7. Storage capacity overflow and population growth.
    let mut overflow = BTreeMap::new();
    let mut closing = BTreeMap::new();
    let mut net = BTreeMap::new();
    for key in &resource_keys {
        let cap = state.capacity.get(key).copied().unwrap_or(Milli(50_000 * SCALE));
        let cur = book.stock.get(key).copied().unwrap_or(Milli::ZERO);
        let over = if cur > cap { cur - cap } else { Milli::ZERO };
        let close = cur - over;
        let open = opening.get(key).copied().unwrap_or(Milli::ZERO);
        overflow.insert(key.clone(), over);
        closing.insert(key.clone(), close);
        net.insert(key.clone(), close - open);
    }

    let growth = if population > 0
        && population < rules.defines.economy.max_population_demo
        && !book.shortages.contains_key("household_food")
        && !book.shortages.contains_key("household_goods")
    {
        rules.defines.economy.monthly_pop_growth
    } else {
        0
    };

    EconomyLedger {
        date: None,
        before_orders,
        opening,
        produced,
        consumed: book.consumed,
        overflow,
        closing,
        net,
        shortages: book.shortages,
        expenses: book.expenses,
        cashflows: Vec::new(),
        orders: state.pending_orders.clone(),
        population,
        growth,
        unemployed: remaining_pop,
        jobs: jobs_report,
        buildings_online,
        research_points,
        rd_progress,
        planet_society,
        society_program: installment,
    }
}
