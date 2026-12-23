//! Pure Rust simulation kernel for StarCompany built on Stellaris 4.6.1 economy & planet baselines.

pub mod economy;
pub mod engine;
pub mod hooks;
pub mod milli;
pub mod rng;
pub mod state;

pub use engine::{
    apply_action, enumerate_legal_actions, find_route, new_game, preview_ai, refresh,
    ActionOutcome, AI_PROFILES, STRATEGY_PROFILES,
};
pub use hooks::{
    CoreError, DefaultHooks, EffectCommand, EventCardDraft, EventResolution, ScriptHooks,
    ScriptModifiers, SurveyTriggerCtx,
};
pub use milli::Milli;
pub use state::{Action, AiDecision, EconomyLedger, EventCard, LegalAction, SaveKind, WorldState};

#[cfg(test)]
mod tests {
    use std::path::Path;

    use sc_data::GameRules;

    use super::*;

    fn load_rules() -> GameRules {
        GameRules::load_from_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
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
}
