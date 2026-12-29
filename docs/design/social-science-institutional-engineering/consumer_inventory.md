# Legacy 30-Practice & 6-Amendment Consumer Inventory (Phase 0 Gate — Closes B5)

Complete codebase audit of every non-test consumer referencing legacy practice IDs (`l1_*`..`l4_*`), `planet_adoptions`, `practice_stats`, or `ascension_tags` as of commit `499f6cb`. Every site MUST migrate cleanly via per-domain `sole_executor` switches before retiring legacy 30-practice diffusion in Phase 3.

| # | Location | Legacy Symbol / Check | Current Semantic Role | Target Replacement Contract (Phase 1–3) |
|---|---|---|---|---|
| 1 | `crates/sc-core/src/v2/society/council.rs:83` | `steer_orders` checking `version_id.starts_with("l4_neural_coprocessor_grid")` | Activates Silicon Administrative Coprocessor (`+6` crown execution channels, monthly upkeep) | Replace with active `FiscalAndAdministration` institutional blueprint containing `SiliconTelemetry` / `AlgorithmicDispatch` method + verified physical `ai_cores`/`superconductors` upkeep |
| 2 | `crates/sc-core/src/v2/society/council.rs:237-277` | `planet_adoptions.get("l3_social_contract")` → `l3_contract_bp` | Dampens backlash when amending `CouncilCharter` toward parliamentary/constitutional forms | Replace with realized adult cohort openness/autonomy distribution + `FiscalAndAdministration` institutional legitimacy & `CivicDeliberation` method maturity |
| 3 | `crates/sc-core/src/v2/society/council.rs:748-750` | `planet_adoptions.get("l2_humanist_eminence")` | Unlocks Hall of Laureates (`laureate_hall_unlocked`) | Replace with `ResearchAndTalent` / `HonorCitation` method adoption or adult status-honor cultural threshold |
| 4 | `crates/sc-core/src/v2/society/council.rs:951-955, 1101-1102` | `l1_celestial_mandate`, `l1_clockwork_empiricism`, `l2_vernacular_print`, `l2_cybernetic_pragmatism`, `l2_courtly_patronage` | Default notable archetype alignment tag & Living Deity defeat/famine crisis hit on capital faith adoption | Replace notable alignment with dominant archetype/domain affinity; Living Deity defeat/famine crisis shifts capital adult cohort authority-deference & triggers legitimacy/unrest shock directly |
| 5 | `crates/sc-core/src/v2/society/ascension_crisis.rs:226-289` + `scripts/v2/society/ascension.lua:55-106` | `practice_stats` & `ascension_tags` | Computes 4-route Ascension layer coverage, cluster intensity, readiness, and blowback | Replace with realized multi-generational cohort cultural vector + matured high-reliability institutional traits across domains + MegaCorp frontier generations (zero hardcoded practice tags!) |
| 6 | `crates/sc-core/src/v2/society/strata.rs:431` | `planet_adoptions` read during monthly education | Scales education openness/motivation from legacy practices | Hand off to **`ResearchAndTalent`** (`sole_executor.research_and_talent = true` in Phase 1!) so legacy practice education modifiers turn OFF the instant the new domain takes over (zero double-stacking!) |
| 7 | `crates/sc-core/src/v2/society/compact.rs` + `equity_registry.rs` | Legacy fixed Versailles Capital Compact | Fixed capital monopoly & noble preferred dividend pool | Hand off to **`ResourceConsortium`** (`sole_executor.resource_consortium = true` in Phase 2!) keeping `equity_registry` as single authoritative share ledger (`<= 10_000 bp`) |
| 8 | `scripts/v2/society/ecology.lua:108-204` + `scripts/v2/society/strategy_ai.lua:49-117` | Legacy practice diffusion & AI steering | Drives legacy L1–L4 adoption dynamics for AI polities | Retained ONLY for unmigrated domains during Phases 0–2; retired completely in Phase 3 once all 5 domains & complementary-pair AI planner pass 100y/400y divergence gates |
| 9 | `crates/sc-core/src/v2/types.rs:6067-6089, 7119-7134` | Schema examples & roundtrip tests | CLI docs & serialization tests | Keep backward-compatible legacy command variants mapped cleanly so pre-Phase-0 saves deserialize with zero loss (`#[serde(default)]`) |

## Per-Domain Sole-Executor Handover Flags (`SocietyDomainMigrationFlags`)
Stored on `SocietyBook` (`#[serde(default)]`), guaranteeing that **old and new mechanics NEVER double-apply on the same domain**:
- `research_and_talent_v2: bool` (default `false` in Phase 0 -> enabled in Phase 1)
- `resource_consortium_v2: bool` (default `false` in Phase 0–1 -> enabled in Phase 2)
- `corporate_governance_v2: bool` (enabled in Phase 3)
- `military_organization_v2: bool` (enabled in Phase 3)
- `fiscal_administration_v2: bool` (enabled in Phase 3)
- `ascension_label_free_v2: bool` (enabled in Phase 3)
