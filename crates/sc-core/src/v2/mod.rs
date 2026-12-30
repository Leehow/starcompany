//! StarCompany V2: Asymmetric Two-Player Grand Strategy & MegaCorp Simulation Engine.
//!
//! Architecture:
//! - Pure-Rust deterministic multi-core (`rayon`) kernel:
//!   `types`, `ledger`, `galaxy_gen`, `vic3_economy`, `governance`, `contracts`,
//!   `military`, `projection`, `ai`, `engine`.
//! - Hot-reloadable Lua rules & strategic AI (`scripts/rules/v2_rules.lua`, `scripts/ai/v2_ai.lua`)
//!   evaluated strictly at Monthly 1st boundaries (0 Lua crossings during daily ticks!).

pub mod ai;
pub mod buyers;
pub mod haulers;
pub mod public_finance;
pub mod banking;
pub mod catalog;
pub mod policy;
pub mod mobilization;
pub mod locked_supply;
pub mod industrial_orders;
pub mod contracts;
pub mod corp_industry;
pub mod corp_logistics;
pub mod corp_science;
// --- [p5c-corp-regret-ai] ---
pub mod ai_corp_game;
pub mod corporate_market;
pub(crate) mod daily_pool;
pub mod engine;
pub mod exchange;
pub mod galaxy_gen;
pub mod governance;
pub mod ledger;
mod work_orders;
pub mod land;
pub mod nobility;
pub mod ops;
pub mod policy_host;
pub mod dynasty;
pub mod patrimony;
pub mod military;
// --- [phase0-clock-ledger] ---
pub mod ship_cohorts;
pub mod planet_surface;
pub mod planetary;
pub mod projection;
// --- [lego-ship-architect] ---
pub mod ship;
pub mod ship_blocks;
// --- [prototype-pitch-ai] ---
pub mod ship_pitch;
// --- [peacetime-dual-use-ops] ---
pub mod peacetime_ops;
// --- [spear-shield-combat-intel] ---
pub mod combat_intel;
// --- [ground-boarding-multi-branch] ---
pub mod crisis_budget;
pub mod force_transfer;
pub mod ground_warfare;
pub mod occupation;
pub mod ship_intel;
// --- [wild-deep-space-factions] ---
pub mod wild_factions;
// --- [phase2-space-city] ---
pub mod space_city;
// --- [phase2-patent-ecosystem] ---
pub mod patent_ecosystem;
// --- [phase2-voyager-nomads] ---
pub mod voyagers;
// --- [p3-boarding-cutaway] ---
pub mod boarding_combat;
// --- [p3-damage-limphome] ---
pub mod regional_combat;
// --- [p3-blindbox-century] ---
pub mod blind_box;
// --- [p4b-regional-yards] ---
pub mod regional_shipyards;
// --- [p4c-rebellion-parliament] ---
pub mod rebellion_regime;
// --- [p5a-swarm-multicorp] ---
pub mod void_swarm;
// --- [p5b-sovereign-game-ai] ---
pub mod ai_sovereign_game;
// --- [lord-social-science] ---
pub mod society;
pub mod spacetime;
pub mod survey;
pub mod territory_geom;
pub mod timed_ops;
pub mod types;
pub mod vanguard;
pub mod vic3_economy;
