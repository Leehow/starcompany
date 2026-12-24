//! Pure Rust simulation kernel for StarCompany built on Stellaris 4.6.1 economy & planet baselines.

pub mod consumption;
pub mod economy;
pub mod ecosystem;
pub mod engine;
pub mod hooks;
pub mod milli;
pub mod rng;
pub mod ship_company;
pub mod ship_design;
pub mod state;
pub mod v2;

pub use consumption::{
    summarize_macro_economy, CommercialVessel, DemandLedger, MacroEconomySummary, MonetaryMetrics,
    PendingShipGap, PlanetaryConsumptionSnapshot, PolityTreasury, SectorMacroEconomy,
    SectorMegaproject, SystemBuyOrder, TradeGateActionLog, TradeGateState,
};
pub use ecosystem::{
    summarize_ecosystem, BlueprintLicenseContract, EcosystemCompany, EcosystemEventLog,
    EcosystemState, EcosystemSummary, PlayerCorporateProfile, SectorNicheHealth,
};
pub use engine::{
    apply_action, enumerate_legal_actions, find_route, new_game, new_game_with_world_pack,
    preview_ai, refresh, ActionOutcome, AI_PROFILES, STRATEGY_PROFILES,
};
pub use hooks::{
    CoreError, DefaultHooks, EffectCommand, EventCardDraft, EventResolution, NpcMonthInstruction,
    ScriptHooks, ScriptModifiers, SurveyTriggerCtx, WorldMarketAdjustment,
};
pub use milli::Milli;
pub use ship_company::{company_engineering_bonuses, preview_build_cost, FactoryJob, ShipCompanyState};
pub use ship_design::{
    check_contract_acceptance, evaluate_blueprint, evaluate_blueprint_with_bonuses,
    AcceptanceCheckResult, BuildCostBreakdown, CompanyEngineeringBonuses, ContractRequirements,
    MaterialCostLine, ShipBlueprint, ShipEngineeringReport, SlotInstall,
};
pub use state::{
    Action, AiDecision, CashflowLine, EconomyLedger, EventCard, LegalAction, SaveKind, WorldState,
    DAYS_PER_MONTH,
};

#[cfg(test)]
mod tests {
    use sc_data::GameRules;

    use super::*;

    fn load_rules() -> GameRules {
        let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        GameRules::load_from_dir(manifest_dir.join("../../data")).unwrap()
    }

    #[test]
    fn new_game_economy_and_rd_project_lifecycle() {
        let rules = load_rules();
        let hooks = DefaultHooks;
        let state = new_game(&rules, &hooks, "omni_star_corp").unwrap();
        assert_eq!(state.date, "2200.01.01");
        assert_eq!(state.free_rd_teams(), 2);

        // Start a 2-team R&D project in parallel.
        let out = apply_action(
            &state,
            &rules,
            &hooks,
            &Action::StartRdProject {
                project_id: "rd_automated_drilling".into(),
                teams: 2,
            },
        )
        .unwrap();
        assert_eq!(out.state.free_rd_teams(), 0);

        // Advance 24 months: project should complete and unlock miner multiplier.
        let adv = apply_action(&out.state, &rules, &hooks, &Action::Advance { months: 24 }).unwrap();
        assert_eq!(adv.settled_ledgers.len(), 24);
        assert!(adv
            .state
            .rd
            .completed
            .contains(&"rd_automated_drilling".to_string()));
        assert_eq!(adv.state.free_rd_teams(), 2);
        assert!(adv
            .state
            .rd
            .unlocked_modifiers
            .contains_key("job_miner_output_mult"));
    }

    #[test]
    fn ledger_continuity_across_trades_and_months() {
        let rules = load_rules();
        let hooks = DefaultHooks;
        let state = new_game(&rules, &hooks, "pan_stellar_mining").unwrap();
        let traded = apply_action(
            &state,
            &rules,
            &hooks,
            &Action::Trade {
                side: "buy".into(),
                resource: "minerals".into(),
                amount: 10,
            },
        )
        .unwrap()
        .state;
        let adv = apply_action(&traded, &rules, &hooks, &Action::Advance { months: 6 }).unwrap();
        for pair in adv.settled_ledgers.windows(2) {
            assert_eq!(pair[0].closing, pair[1].opening);
        }
        assert_eq!(adv.settled_ledgers.last().unwrap().closing, adv.state.resources);
    }

    #[test]
    fn ship_engineering_blocks_bad_placement_and_thermal_or_power_deficit() {
        let rules = load_rules();
        // 1. Radiator stuffed inside internal bay -> hard rejected.
        let bad_radiator = ShipBlueprint {
            id: "bad1".into(),
            name: "错误散热设计".into(),
            hull_id: "hull_utility".into(),
            slots: vec![
                SlotInstall { slot_id: "stern_1".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_1".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_2".into(), part_id: "avionics_std".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_3".into(), part_id: "radiator_fin".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_4".into(), part_id: "fuel_tank".into(), process_id: "proc_standard".into() },
            ],
            maturity: 0,
            built_count: 0,
            prototype_tested: false,
            created_on: "2200.01.01".into(),
        };
        let rep = evaluate_blueprint(&rules, &bad_radiator, None, None);
        assert!(!rep.valid);
        assert!(rep.errors.iter().any(|e| e.contains("位置违规")));

        // 2. Missing radiator -> thermal runaway error.
        let no_radiator = ShipBlueprint {
            id: "bad2".into(),
            name: "缺散热设计".into(),
            hull_id: "hull_utility".into(),
            slots: vec![
                SlotInstall { slot_id: "stern_1".into(), part_id: "thruster_chem".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_1".into(), part_id: "reactor_fission".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_2".into(), part_id: "avionics_std".into(), process_id: "proc_standard".into() },
                SlotInstall { slot_id: "int_4".into(), part_id: "fuel_tank".into(), process_id: "proc_standard".into() },
            ],
            maturity: 0,
            built_count: 0,
            prototype_tested: false,
            created_on: "2200.01.01".into(),
        };
        let rep2 = evaluate_blueprint(&rules, &no_radiator, None, None);
        assert!(!rep2.valid);
        assert!(rep2.errors.iter().any(|e| e.contains("热失控")));
    }

    #[test]
    fn world_pack_acceptance_tradeoff_on_same_freighter() {
        let rules = load_rules();
        let hooks = DefaultHooks;

        let frontier = new_game_with_world_pack(&rules, &hooks, "omni_star_corp", "frontier_trade").unwrap();
        let bastion = new_game_with_world_pack(&rules, &hooks, "omni_star_corp", "iron_bastion").unwrap();

        // Verify every starter blueprint is engineering-valid and passes its matching frontier_trade contract.
        for bp in &frontier.ship_company.blueprints {
            let rep = evaluate_blueprint(&rules, bp, None, None);
            assert!(
                rep.valid,
                "starter blueprint {} invalid: {:?}",
                bp.id, rep.errors
            );
            let matching = frontier
                .ship_company
                .contracts_available
                .iter()
                .find(|c| c.role == rep.role)
                .unwrap();
            let chk = check_contract_acceptance(&rep, &matching.requirements);
            assert!(
                chk.passed,
                "starter blueprint {} failed frontier_trade {} contract: {:?}",
                bp.id, matching.role, chk.reasons
            );
        }

        let light_freighter = frontier
            .ship_company
            .blueprints
            .iter()
            .find(|b| b.id == "bp_starter_freighter")
            .unwrap()
            .clone();
        let light_rep = evaluate_blueprint(&rules, &light_freighter, None, None);
        assert!(light_rep.valid);

        let frontier_ctr = frontier
            .ship_company
            .contracts_available
            .iter()
            .find(|c| c.role == "transport")
            .unwrap();
        let bastion_ctr = bastion
            .ship_company
            .contracts_available
            .iter()
            .find(|c| c.role == "transport")
            .unwrap();

        // Same light freighter passes in Frontier Trade, fails armor check in Iron Bastion!
        assert!(check_contract_acceptance(&light_rep, &frontier_ctr.requirements).passed);
        let bastion_check = check_contract_acceptance(&light_rep, &bastion_ctr.requirements);
        assert!(!bastion_check.passed);
        assert!(bastion_check.reasons.iter().any(|r| r.contains("船体装甲")));

        // Upgrading ext_3 from light armor to heavy armor passes Iron Bastion,
        // while strictly reducing acceleration & Delta-v range due to extra armor mass!
        let mut armored = light_freighter;
        for slot in &mut armored.slots {
            if slot.slot_id == "ext_3" {
                slot.part_id = "armor_heavy".into();
            }
        }
        let armored_rep = evaluate_blueprint(&rules, &armored, None, None);
        assert!(armored_rep.valid);
        assert!(armored_rep.armor > light_rep.armor);
        assert!(armored_rep.dry_mass > light_rep.dry_mass);
        assert!(armored_rep.acceleration_ms2 < light_rep.acceleration_ms2);
        assert!(armored_rep.delta_v_ms < light_rep.delta_v_ms);
        assert!(check_contract_acceptance(&armored_rep, &bastion_ctr.requirements).passed);
    }

    #[test]
    fn process_recipes_differentiate_same_hull_and_parts() {
        let rules = load_rules();
        let base_bp = ship_design::starter_blueprints("2200.01.01")
            .into_iter()
            .find(|b| b.id == "bp_starter_freighter")
            .unwrap();
        let mut precision_bp = base_bp.clone();
        for s in &mut precision_bp.slots {
            s.process_id = "proc_precision_light".into();
        }
        let mut budget_bp = base_bp.clone();
        for s in &mut budget_bp.slots {
            s.process_id = "proc_budget_cast".into();
        }

        let r_budget = evaluate_blueprint(&rules, &budget_bp, None, None);
        let r_precision = evaluate_blueprint(&rules, &precision_bp, None, None);
        assert!(r_budget.valid && r_precision.valid);
        assert!(r_precision.dry_mass < r_budget.dry_mass);
        assert!(r_precision.delta_v_ms > r_budget.delta_v_ms);
        assert!(r_precision.acceleration_ms2 > r_budget.acceleration_ms2);
        assert!(r_precision.reliability > r_budget.reliability);
        assert!(r_precision.estimated_material_cost > r_budget.estimated_material_cost);
    }

    #[test]
    fn trade_gate_bidirectional_relief_valve_thresholds() {
        let rules = load_rules();
        let hooks = DefaultHooks;
        let mut state = new_game_with_world_pack(&rules, &hooks, "omni_star_corp", "frontier_trade").unwrap();

        // 1. Inside [0.70x, 1.65x] -> Trade Gate stays completely silent!
        let mut notes = Vec::new();
        consumption::advance_macro_economy_month(&mut state, &rules, &mut notes);
        assert_eq!(state.ship_company.macro_economy.trade_gate.last_status, "silent");
        assert_eq!(state.ship_company.macro_economy.trade_gate.total_floor_interventions, 0);
        assert_eq!(state.ship_company.macro_economy.trade_gate.total_ceil_interventions, 0);

        // 2. Crash composites below 0.70x AND spike alloys above 1.65x -> dual relief triggers!
        state.ship_company.market_prices.insert("composites".into(), 3.0); // base 6.0 -> 0.50x < 0.70x
        state.ship_company.market_prices.insert("alloys".into(), 10.5); // base 5.25 -> 2.00x > 1.65x
        consumption::advance_macro_economy_month(&mut state, &rules, &mut notes);
        let tg = &state.ship_company.macro_economy.trade_gate;
        assert_eq!(tg.last_status, "dual_active");
        assert_eq!(tg.total_floor_interventions, 1);
        assert_eq!(tg.total_ceil_interventions, 1);
        assert!(tg.cumulative_trade_injected > 0.0);
        assert!(tg.cumulative_trade_drained > 0.0);
    }
}
