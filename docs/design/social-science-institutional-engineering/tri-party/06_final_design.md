# Final Hardened Architecture Specification: StarCompany Social Science, 3-Layer Behavioral Truth & Institutional Engineering

**Stage 6 Final Design** (`06_final_design.md`) — Synthesizing Party A (`01_draft_party_a.md`), Party B / Codex Astra (`01_draft_codex.md`, canonical independent Visual-First UI), and closing 100% of BLOCKER/MAJOR/MINOR findings from `05_review_party_a.md` and `05_review_codex.md`.

---

## 1. Review Closure Matrix (100% Blocker & Major Closure)

| Issue ID | Source | Severity | Disposition | Concrete Hardened Fix Integrated Below |
|---|---|---|---|---|
| **B1** | Codex | BLOCKER | **Accepted & Fixed** | Upgraded demographic tensor to mutually-exclusive **`owner × occupation × skill × age_ring × archetype`** sparse non-empty partitions (`§3.4`); all hiring, training, demobilization, embarkation, and casualties execute via one atomic largest-remainder transaction checking marginal sums per `(owner, skill, origin_planet)`. |
| **B2 / PA-B3** | Codex + Party A | BLOCKER | **Accepted & Fixed** | Defined atomic **`DeliveryReceipt → EquityPurchaseAuthorization → CompactClaim`** protocol on `equity_registry` (`§2.3`), enforcing unique `(FirmId, Generation)` ownership, hard `sum(shares) <= 10_000 bp` dilution cap (coexisting safely with MegaCorp `40%` M&A), single authoritative payout through `corporate_market.rs`, and explicit bankruptcy waterfall (`wages → bank/secured → tax → preferred → common`). |
| **B3 / PA-B1** | Codex + Party A | BLOCKER | **Accepted & Fixed** | Replaced global worst-case Hoeffding `R` bound with **pre-registered estimands** separating isolatable within-planet stratified trials (screening/pedagogy/peer-review with `M=8..16` synthetic stratified cohort blocks + empirical variance & integer t-table) from market-wide interventions (honest cross-planet DiD or descriptive evidence), plus explicit **conditional stratification** (e.g. food-ample vs. shortage) and out-of-sample error tracking (`§3.2`). |
| **B4** | Codex | BLOCKER | **Accepted & Fixed** | Locked a strict **7-stage monthly execution pipeline** (`PublicSnapshot → CandidateActions → PrivateBatchSample(SocialTruthHost) → ResourceCompetitionAllocation → DomainCommit → ObservableRecords → ExperienceUpdate`) explicitly passing `RealizedSocialOutcomes` into settlement, plus expanded twin-world byte-exact isolation tests covering previews, diagnostics, AI, and WebSocket `Patch` (`§2.2 & §3.1`). |
| **B5** | Codex | BLOCKER | **Accepted & Fixed** | Mandated Phase 0 **30-practice + 6-amendment Consumer Inventory** converting hardcoded legacy ID checks (`council.rs:83,238,750`, `ascension_crisis.rs:229`, `ascension.lua:81`) into capability/coverage/institutional queries, with per-domain sole-executor handoff flags and save migration differential tests (`§6`). |
| **B6** | Codex | BLOCKER | **Accepted & Fixed** | Upgraded pilot safety from post-hoc stop-loss to **pre-commitment exposure reservation**: `realized_loss + unsettled_max_liability + new_commitment <= authorized_cap` per real payer account; unbounded joint-liability contracts cannot enter capped pilots (`§3.3`). |
| **PA-B2 / M4** | Party A + Codex | BLOCKER/MAJOR | **Accepted & Fixed** | Hot per-planet demographic aging, choice allocation, and link execution run in **pure-integer Rust reading baked Lua LUTs (`BakedLutBank`)**, reserving monthly live Lua strictly for low-payload study completion & quarterly AI planning (`<= 0.8ms/month` net budget); Phase 0 first audits & reclaims 100y perf headroom (`§3.5`). |
| **PA-B4 / M1** | Party A + Codex | BLOCKER/MAJOR | **Accepted & Fixed** | Replaced flat `[u8; 9]` with **typed axis values (weighted multi-select + ordered operational dependency DAG)** hashed canonically into `InstitutionVersionId`; each domain designates **3–4 Primary Axes** visible immediately + **Secondary Axes** with smart defaults folded in UI; compiler rejects only conservation/structural impossibilities while allowing reckless designs (like no-audit LLC) to compile and genuinely fail in-world (`§2.3 & §3.3`). |
| **M2** | Codex | MAJOR | **Accepted & Fixed** | Maturity accumulates by **risk-exposed volume / verified independent batches** (anti-split-order farming!); sequential operational links combine via **series probability product (`Π R_l / B^(k-1)`)** rather than misleading averages; UI highlights concrete bottleneck links and actual losses (`§3.3`). |
| **M3** | Codex | MAJOR | **Accepted & Fixed** | Enforced **truncated-toward-zero signed integer division** (`i128` intermediates, explicit helper, never Lua floor `//` on negatives); replaced constant-rate band leakage with an **age-year ring buffer** (newborns strictly spend full years in Childhood before entering Youth!); capped **cumulative vocational shift** per cohort rather than compounding per month (`§3.1 & §3.4`). |
| **PA-M1** | Party A | MAJOR | **Accepted & Fixed** | Defined archetypes mathematically as orthogonal hypercube corners (eliminating stereotyped traits) AND scheduled Phase 0 offline calibration comparing **`K = 4 / 8 / 16`** on extreme-tail talent sorting, occupational divergence, and 400y drift before locking production `K` (`§3.4`). |
| **M5 / PA-M2** | Codex + Party A | MAJOR | **Accepted & Fixed** | AI evaluates status quo + single-axis edits + small curated **complementary pairs** (e.g., `LimitedLiability + IndependentAudit`) factoring switching cost & evidence strength; research talent flows to MegaCorp through **real talent hiring, wages, and headcount attribution** (never a free R&D buff!) (`§2.3 & §5`). |
| **M6** | Codex | MAJOR | **Accepted & Fixed** | Preserved 4-layer ideology vision/diffusion/decree lifecycle & historical evidence archives seamlessly across `主体思想`'s 4 sub-views (`文明画像 / 社会科研院 / 制度蓝图台 / 飞升星图`) with verified `1440px` & `740px` single-focus drawer ergonomics (`§4`). |
| **m1 / m2** | Codex | MINOR | **Accepted & Fixed** | Specified exact fixed-point scaling & `n=0`/early-stop rules for interval computation (`§3.2`), and froze `(version_id, scope, rules_rev)` with idempotency keys on every `SubmitInstitutionForEnactment` command (`§2.4`). |

---

## 2. Hardened System Architecture & Module Contracts

### 2.1 Three Strictly Separated Sovereign Assets
1. **知识 `BehaviorModel` (Conditional Empirical Knowledge)**: Conditional response predictions with explicit applicability domain (e.g. `food_surplus >= 0`, `literacy >= 40%`), conservative confidence intervals, out-of-sample error history, and era-decay staleness. **NEVER exposes raw hidden `θ[6]`.**
2. **方法 `MethodSpec` (Reusable Organizational Procedures)**: Executable operational primitives unlocked and refined by cross-disciplinary research across the **5 Social Sciences** (`Psychology`, `Sociology`, `Economics`, `Education`, `PoliticalScience`). Every `MethodSpec` MUST alter real executable steps, verification costs, information visibility, screening precision, or liability enforcement — zero pure-stat-buff entries! Examples: `VerifyDelivery`, `CrossAudit`, `PropertyRegistry`, `BlindMeritScreen`, `PeerReviewAutonomy`, `HonorCitation`, `EscrowMilestone`, `TaskCommandDelegation`.
3. **制度 `InstitutionVersion` (Domain-Bound Executable Plan)**: Binds `Domain + Scope + Parties + Assets + TypedAxes9 + OrderedMethodDAG + ExposureLimits`. Canonically identified by hashing `(domain, typed_axes, method_dag_edges, method_semantic_versions)` — renaming NEVER transfers maturity!

### 2.2 Strict 7-Stage Authoritative Monthly Pipeline (Closes B4)

```text
[1] PublicSnapshot (immutable read-only view of markets, strata, active institutions)
       ↓
[2] CandidateActionGen (Rust + BakedLutBank: builds feasible choices per polity/planet/domain)
       ↓
[3] PrivateBatchSample (Transient SocialTruthHost ONLY: reads HiddenSocietyTruth θ[6],
    evaluates discrete choice utilities & failure draws -> returns sanitized RealizedSocialOutcomes)
       ↓  (SocialTruthHost DROPPED here — zero truth survives past Step 3!)
[4] ResourceCompetitionAllocation (atomic mutually-exclusive occupation/talent/ore allocation)
       ↓
[5] DomainCommit (dispatches typed DomainIntents to authoritative domain owners:
    vic3_economy / equity_registry / strata+corp_science / military / CouncilCharter)
       ↓
[6] ObservableRecords & StudySettlement (updates EpistemicBeliefs, conditional models, failure logs)
       ↓
[7] ExperienceUpdate & DemographicAging (updates link execution experience & age-year ring buffer)
```

- **Strict Invariant**: `compile_institution`, `fit_epistemic_model`, `preview_institution`, `project_seat_view`, and `social_ai_planner` **NEVER** accept `&WorldV2` or `&HiddenSocietyTruth` in their type signatures.
- **Byte-Exact Twin-World Gate**: Extending `society/tests.rs:276`, two worlds with identical public history and different `HiddenSocietyTruth` MUST produce **byte-identical** `SeatView`, `InstitutionPreview`, study recommendations, failure forecasts, AI plans, and WebSocket `Patch` frames until a new real observation occurs!

### 2.3 Five Concrete Business Domains & Atomic Domain Contracts

Each domain retains **sole authority** over its ledger/assets and migrates off legacy 30-practice direct effects via an explicit per-domain `sole_executor` switch (zero double-stacking!):

1. **`ResearchAndTalent` (Vertical Slice #1 — Phase 1)** → `strata` + `corp_science` + `academy`:
   - **Primary Axes (visible by default)**: `TalentSelection`, `Incentives`, `OrgStructure`, `InformationFlow` (remaining 5 Secondary Axes auto-defaulted & expandable).
   - **Real Mechanism**: Governs university/R&D talent recruitment from the mutually-exclusive adult demographic pool (`age 2,3`), screening purity (high-curiosity vs. extrinsic-reward archetypes), and lab autonomy.
   - **Real MegaCorp Coupling (Closes M5/PA-M2)**: Does NOT grant a magical free R&D bonus to MegaCorp! Instead, matured high-purity researchers enter the planet's real skilled/researcher labor pool; MegaCorp hires from that real pool at real wages, experiencing authentically higher or lower effective R&D productivity and retention!
2. **`ResourceConsortium` (Vertical Slice #2 — Phase 2)** → `vic3_economy` + `equity_registry` + `governance`:
   - **Primary Axes**: `Ownership`, `Distribution`, `Incentives`, `RiskBearing`, `InformationFlow`.
   - **Atomic Ore-for-Equity Contract (Closes B2/PA-B3)**:
     1. Noble fief / producer delivers ore batch via real freight (`DeliveryReceipt`, idempotency key `(consortium_id, batch_id)` preventing replay).
     2. Delivery verification link (`VerifyDelivery` reliability `R_verify`) checks quantity/grade (weak link → ghost-delivery leakage).
     3. Upon verified receipt, `EquityPurchaseAuthorization` exchanges agreed value strictly inside `equity_registry` (unique `(FirmId, Generation)`), acquiring shares strictly within the **hard `sum(all_shares) <= 10_000 bp` equity ceiling** (coexisting cleanly with MegaCorp M&A equity up to `40%` by drawing from unpledged founder/state equity!).
     4. Ongoing dividends pay ONLY through the single existing `corporate_market.rs` distribution waterfall (zero duplicate dividend transfers!).
     5. Bankruptcy / liquidation / buyout settles strictly via Layer-1 JSON waterfall (`unpaid_wages → secured_bank_debt → current_tax → compact_preferred_claims → common_equity_residual`).
   - **MegaCorp Coupling**: MegaCorp can bid to serve as refiner/carrier or arbitrage delivery failures transparently through normal market prices & freight!
3. **`CorporateGovernance` (Phase 3)** → `vic3_economy` + `equity_registry` + `bank`:
   - **Primary Axes**: `Ownership`, `Distribution`, `Liability`, `RiskBearing`, `InformationFlow`.
   - Governs domestic 11-sector corporate formation, investment risk appetite, audit coverage, and default resolution. Weak `AccountingAudit` under `LimitedLiability + Equity` causes diagnosable **insider tunneling** (profits diverted to grey rentier household accounts in SFC ledger, higher bad-debt reserves & bond yields felt directly by MegaCorp!).
4. **`MilitaryOrganization` (Phase 3)** → `military` + `ground_warfare`:
   - **Primary Axes**: `TalentSelection`, `Incentives`, `OrgStructure`, `DecisionMaking`, `Liability`.
   - Recruits exclusively from the non-occupied adult pool; rigid centralized obedience doctrine faces genuine recruitment cost/morale friction in high-autonomy societies until redesigned toward mission-command autonomy + merit/honor incentives.
5. **`FiscalAndAdministration` (Phase 3)** → `governance` + `CouncilCharter`:
   - **Primary Axes**: `TalentSelection`, `InformationFlow`, `DecisionMaking`, `OrgStructure`, `Liability`.
   - Partners seamlessly with `CouncilCharter` (which remains sole owner of top-level sovereign/cabinet/parliament approval, veto, and execution channels — **never bypassed**!). Drives real governor skim, telemetry lag/sycophancy, and reform rollout speed.

### 2.4 Authoritative `SeatCommand` & Preview Contracts (Closes m2)
- `SetCulturalVision { target_profile: BTreeMap<String, u16> }`
- `SetSocialResearchPlan { discipline_budgets: BTreeMap<SocialDiscipline, i64>, active_method_id: Option<String> }`
- `LaunchCompetingStudy { topic_id: String, school_specs: Vec<StudyArmSpec>, budget_cr: i64, months: u8, idempotency_key: String }` + `CancelSocialStudy { study_id: String }`
- `SaveInstitutionBlueprint { domain: InstitutionDomain, name_zh: String, axes: TypedInstitutionAxes9, method_dag: MethodDag, idempotency_key: String }`
- `StartInstitutionPilot { blueprint_version_id: String, planet_id: PlanetId, months: u8, authorized_exposure_cap_cr: i64, idempotency_key: String }` + `CancelInstitutionPilot { pilot_id: String }`
- `SubmitInstitutionForEnactment { blueprint_version_id: String, scope: PolicyScope, rules_rev: u32, idempotency_key: String }` *(freezes exact `blueprint_version_id` + `scope` + `rules_rev` during Council deliberation so editing a draft mid-debate can never bait-and-switch the enacted law!)*
- `RetireInstitution { institution_id: String }`
- `POST /api/v2/society.preview` extended to support `SaveInstitutionBlueprint`, `StartInstitutionPilot`, and `LaunchCompetingStudy` strictly from `SeatObservation` (zero hidden truth, zero JS math!).

---

## 3. Hardened Pure-Integer Algorithms & Invariants

### 3.1 Signed Integer Arithmetic & Three-Layer Truth (Closes M3)
- **Universal Pure-Integer Rules (`B = 10_000`)**:
  - ALL intermediate products in `i128` with explicit `div_trunc_zero(num: i128, den: i128) -> i128` (strictly truncating toward zero — NEVER relying on Lua `//` floor division for negative numbers!).
  - Layer-2 hidden traits `θ[6]` persist in `WorldV2` (`#[serde(default)]`) so save/reload (`p0_gate`) is bit-exact. Slow drift uses `Δ = div_trunc_zero(g - θ + rem, τ)` (`τ = 360..600` months), clearing outward remainder at `0` / `B`.
  - Discrete choice allocation uses baked `BakedLutBank` exponential LUT (`LUT_exp`) + largest-remainder rounding with deterministic stable-ID tie-breaking.

### 3.2 Conditionally Stratified Studies & Fixed-Point Intervals (Closes B3 / PA-B1 / m1)
- Every `CompetingStudy` pre-registers: `estimand_kind` (`WithinPlanetStratified` for isolatable screening/pedagogy/peer-review vs. `CrossPlanetDiD` vs. `MarketDescriptive`), `condition_bucket` (observable environmental regime such as `food_state × literacy_band`), `primary_quantity_metric`, `primary_quality_metric`, `fiscal_cost_metric`, and `duration_months (12..60)`.
- **Within-Planet Stratified Cohorts**: Even on a 1-planet start (`2.4亿` people, 11 sectors), isolatable mechanisms partition the target cohort/org into **`M = 8..12` deterministic stratified cohort blocks** sampled independently inside `SocialTruthHost` (no micro-agents required!). Shared-market macro interventions honestly grade as `MarketDescriptive` when market price spillover prevents isolation.
- **Exact Pure-Integer Empirical Interval (`m1`)**:
  For $n \ge 2$ independent blocks with effects $d_i$ (scaled in `bp`), mean $\hat{\beta} = \text{div\_trunc\_zero}(\sum d_i, n)$, sample variance $s^2 = \text{div\_trunc\_zero}(\sum (d_i - \hat{\beta})^2, n - 1)$ in `i128`:
  $$h_{\text{bp}} = \left\lceil\sqrt{\left\lceil\frac{s^2 \cdot t_{n-1, K}^2}{n \cdot B^2}\right\rceil}\right\rceil$$
  where $t_{n-1, K}$ (Bonferroni/Šidák-adjusted small-sample critical factor, scaled by `B = 10_000`) is pre-tabulated in Layer-1 JSON! When $n < 2$, return `evidence_grade = InsufficientEvidence` (no fake precision!).
- Models track `condition_bucket`, `sample_support`, `out_of_sample_error_bp`, and era-staleness decay (widening uncertainty after 20–40 years as civilization evolves).

### 3.3 Typed 9-Axis Compilation, Link Reliability & Pre-Commitment Exposure (Closes B6, M1, M2)
- **`TypedInstitutionAxes9`**: Each of the 9 axes supports typed single or weighted-pair selections (e.g., `IncentiveMix { primary, secondary, primary_weight_bp }`, `RiskSharing { primary_bearer, backstop_bearer, split_bp }`) plus an ordered **`MethodDag`** (`nodes: Vec<MethodNodeId>, edges: Vec<(u8, u8)>`).
- **Per-Link Maturity & Series Execution Probability**:
  - Each required operational link $l$ accumulates exposure-weighted verified volume `E_l` (capped per counterparty/month to block order-splitting exploits!).
  - Link reliability $R_l = M_l \cdot C_l / B$, where $M_l = M_{\text{floor}} + \frac{(M_{\text{ceil}} - M_{\text{floor}}) E_l}{E_l + H_l}$ and $C_l = \min(\text{method\_quality}_l, \text{staff\_adequacy}_l, \text{admin\_capacity}_l)$.
  - For a chain of $m$ mandatory sequential links in `MethodDag`, overall end-to-end fulfillment probability is computed strictly as the **pure-integer series product** $\prod_{l=1}^m (R_l / B)$ (computed iteratively via `acc = (acc * R_l) / B` in `i128`), NEVER a misleading average! UI surfaces the weakest bottleneck link explicitly.
- **Pre-Commitment Pilot Exposure Reservation (Closes B6)**:
  - Before a pilot signs any guarantee, credit line, or equity commitment, check against the payer's unified reservation ledger:
    `realized_loss + unsettled_max_liability + new_commitment <= authorized_exposure_cap`.
  - Any contract whose maximum liability cannot be bounded is rejected from capped pilots. On cancel, war, coup, or insolvency, existing unsettled liabilities drain cleanly under the pre-agreed liability rules without breaching SFC invariants.

### 3.4 Mutually-Exclusive Demographic & Occupation Ledger + Age Ring Buffer (Closes B1, M3, PA-M1)
- **Exact Partitioned State (`PlanetCohortLedger`)**:
  - Sparse non-empty partitions keyed by `(occupation, skill, age_band, archetype)` where `occupation ∈ {GeneralCivilian, AcademyResearch, DomesticIndustry, Bureaucracy, MilitaryReserve}` (and embarked ship cohorts track `(origin_planet, role)` on ships/fleets without storing full 160-element tensors per ship!).
  - **Age-Year Ring Buffer (Closes M3)**: Each planet tracks exact annual age cohorts inside each band (`Child: 12 yrs`, `Youth: 8 yrs`, `YoungAdult: 15 yrs`, `MidAdult: 20 yrs`, `Elder: open`) or deterministic entry-cohort slices so a newborn ALWAYS spends 12 full years in Childhood before entering Youth (zero instant cross-band leakage!).
  - **Archetype Count Calibration (`K` in JSON, Closes PA-M1)**: Archetypes are defined as orthogonal hypercube corners; Phase 0 runs an offline sensitivity benchmark comparing `K = 4 / 8 / 16` on extreme-tail talent sorting, military recruitment friction, and 400y convergence before locking production `K` (default candidate `K = 8`).
  - **Cumulative Vocational Shift Cap (Closes M3)**: Each occupation partition tracks cumulative vocational drift from its baseline birth/school cohort, hard-capped by `age_plasticity × max_vocational_shift_bp` (e.g., `<= 1500 bp` lifetime shift for young adults — NEVER compounding `15%/month`!).
  - **Atomic Conservation Assertion**: Every monthly tick and command asserts:
    1. `Σ(occ, age, arch) pop[planet, skill] == StrataLedger[planet, skill]`
    2. `Σ living(all planets + military_reserves + embarked_ships) + cumulative_deaths == initial_pop + cumulative_births` (`OriginCohort Drift == 0`!).

### 3.5 Performance Architecture (Closes PA-B2 / M4)
- **Phase 0 Perf Recovery First**: Profile current `91–93.5s` 100y baseline with `SC_PROFILE_PHASES=1` and reclaim headroom so baseline sits comfortably around `<= 85s` BEFORE adding new monthly work!
- **Rust + Baked LUT Hot Path**: Demographic ring-buffer aging, atomic largest-remainder occupation transfers, discrete choice `LUT_exp`, and per-link reliability execute in pure-integer Rust reading `BakedLutBank` (compiled from `scripts/v2/formulas/baked_society_*.lua` on startup & `lua-reload`).
- **Hard Incremental Budget**: Total monthly delta **`<= 0.8 ms/month`** (`~0.96s` over 100y), `DailyLuaCalls == 0`, `1T == 5T` bit-exact via `daily_pool` + deterministic `(seed, month, domain, entity, event)` RNG keys, bounded rolling windows for historical studies/failures/retired versions so Y400 P95 stays `<= 2.50ms`.

---

## 4. Canonical Visual-First UI & Interaction Blueprint (Codex Astra Design, Hardened for M6)

**Strict Navigation Contract**: ZERO new top-level sidebar tabs! All functionality integrates cleanly into the existing 7-tab Lord navigation:
- **`主体思想`** hosts 4 crisp sub-views: `[文明画像]` · `[社会科研院]` · `[制度蓝图台]` · `[飞升星图]`.
- **`皇家议事厅`** hosts constitutional authorization, cabinet/parliament votes, execution channels, and Outer Court vassal enforcement (deep-linked directly to the same `InstitutionBlueprint`!).

### 4.1 Workspace Specifications (1440px Widescreen + 740px Split-Screen)
1. **`文明画像` (Ideology Vision, Observable Behavior Radar & Intergenerational Flow — Closes M6)**:
   - Top 3-column (`1440px`) / stacked (`740px`):
     - **我的理想与四层文化底座**：Preserves editing your empire's cultural/ideological vision and viewing active cultural diffusion & resistance bars cleanly (no lost functionality!).
     - **文明行为实证画像雷达图**：Plots ONLY empirically tested conditional behavioral predictions (Ideal dashed line vs. Measured dots + uncertainty bands vs. hatched Fog Zones — NEVER raw hidden `θ`).
     - **帝国最大落差卡片**：Top 2–3 real systemic bottlenecks (e.g. `科研创新转化偏低` / `贵族原矿供给不足`) with 1-click **`[委托研究]`**.
   - Bottom strip: **五年龄段代际与职业流向图** (`幼年 → 少年 → 青年 → 中年 → 老年` flowing through `家庭 ═══ 学校 ═══ 军队 / 工厂 / 大学`), showing exact generational inertia and career sorting visually.
2. **`社会科研院` (5 Disciplines, Competing-School Lab & Evidence Archive)**:
   - Compact 5-discipline sliders (`心理 / 社会 / 经济 / 教育 / 政治`) + unlocked `MethodSpec` tray (showing real executable effect icons, zero pure-stat fluff!).
   - **Same-Scale Multi-School Comparison Cards** with conservative uncertainty whiskers (e.g., `报名人数` vs. `有效创新` vs. `财政支出`), 1-click **`[采用方案 → 制度蓝图]`**, plus folded **历史实证档案与条件适用范围** (honestly flagging stale or condition-bound findings!).
3. **`制度蓝图台` (Interactive Domain Flow Diagram + Typed 9-Axis Studio)**:
   - Domain selector (`科研人才` / `封地协作` / `企业治理` / `军队组织` / `地方行政`) + active decree/institution lifecycle status bar (enacted / piloting / retired / pending council vote!).
   - **Interactive Entity & Value-Flow SVG** (coordinates & labels projected verbatim from Rust): shows actors, resource/money/talent flows, and **broken amber/red links** wherever a mandatory verification/audit/screening method is missing (`⚠ 交货无人核验` / `⚠ 缺盲审筛选`). Clicking a broken link directly plugs in or queues research for the matching `MethodSpec`!
   - **3–4 Primary Axis Visual Slots** immediately clickable (remaining 5 Secondary Axes cleanly folded in `⚙ 展开全部九维精调` so both casual and hardcore players are delighted!).
   - Right panel (`1440px`) / Sticky bottom drawer (`740px`): displays **Theoretical Potential Range**, **Bottleneck Link Execution Capability & Concrete Failure Risk**, and 2-click **`[一键试行]`** (auto-picks planet & safe pre-committed exposure cap) / **`[送交议事厅审议]`** (locks exact `version_id`!).
4. **`飞升星图` (Ascension Horizon)**:
   - Retains the 4 illustrated Ascension cards, driven purely by realized culture, matured high-reliability institutional traits, and MegaCorp frontier tech, with direct links back to unmet research topics or domain blueprints.
5. **Zero-Jargon & Zero-Flicker Contract**: ZERO `bp`, Q30, or statistical jargon in player copy; all DOM patches via `morphHtml` preserving active focus and unsaved drafts across live ticks.

---

## 5. Phased Vertical-Slice MVP Roadmap & Quantified Acceptance Gates

Do **NOT** implement all 5 domains simultaneously. Ship and verify one complete vertical slice at a time:

| Phase | Scope & Deliverables | Hard Quantified Acceptance Gates |
|---|---|---|
| **Phase 0 — Groundwork & Perf Recovery** | 1) Profile & reclaim 100y perf headroom (`<= 85s` target before new load);<br>2) Complete **30-practice + 6-amendment Consumer Inventory** (`council.rs`, `ascension_crisis.rs`, `ascension.lua`);<br>3) Implement `SocialTruthHost` + `HiddenSocietyTruth` persistence + twin-world byte-exact isolation harness;<br>4) Implement mutually-exclusive `owner × occupation × skill × age_ring × archetype` ledger + offline `K = 4/8/16` calibration benchmark;<br>5) Save backward-compatibility (`#[serde(default)]`). | • Existing saves load cleanly; toggle-off parity 100% identical;<br>• Twin-world isolation test: **0-byte diff** across `SeatView`, preview, AI, `Patch`;<br>• Closed-population 50-year generational test: **`OriginCohort Drift == 0`**, zero newborn-to-youth leak, cumulative vocational shift strictly bounded;<br>• `DailyLuaCalls == 0`, `1T == 5T` bit-exact. |
| **Phase 1 — Vertical Slice #1: `ResearchAndTalent` + Visual UI Foundation** | 1) Full 5-discipline accrual + reusable `MethodSpec` library;<br>2) Pre-registered competing-school studies (within-planet stratified cohorts + integer empirical variance/t-table + conditional stratification);<br>3) Typed 9-axis institutional compiler + link reliability + failure modes (`AdverseSelection`) mounted into `ResearchAndTalent` (real talent hiring flow to university & MegaCorp!);<br>4) **Codex Astra implements the canonical 4-subview Visual UI** inside `主体思想` (`1440px` + `740px`, zero new sidebar tabs) + `sc-cli` parity. | • Reproduces canonical user scenario with ZERO hardcoded labels: `Money + WeakScreening` yields high headcount (`+30%+`) & weak innovation (`< +12%`), while `Autonomy + Honor + BlindMeritScreen` yields high effective innovation (`+30%+`) transferred via real MegaCorp hiring;<br>• Nominal 95% interval empirical coverage `>= 95%` in synthetic Monte Carlo test;<br>• Hot-reload JSON mutation changes live study/reliability outcomes immediately;<br>• Playwright `1440px` & `740px`: 0 console errors/warnings, `<= 2` clicks for core loop. |
| **Phase 2 — Vertical Slice #2: `ResourceConsortium` + Atomic Ore-for-Equity** | 1) Atomic `DeliveryReceipt → EquityPurchaseAuthorization → CompactClaim` on `equity_registry` (hard `<= 10_000 bp` cap, single dividend payout, explicit bankruptcy waterfall);<br>2) Pre-commitment pilot exposure reservation (`B6`);<br>3) Sole-executor handoff superseding hard-templated Versailles Capital Compact cleanly. | • Same equity-for-ore blueprint tested in two civilizations with different trust/freight/audit produces genuinely divergent outcomes (self-interested voluntary supply vs. collapse when freight surges or `VerifyDelivery` is removed!);<br>• Replay-idempotency, buyout, bankruptcy & 40%-MegaCorp-coexistence tests pass with **`Money Drift == 0 mCr`**;<br>• Pre-commitment cap blocks unbounded joint-liability overrun. |
| **Phase 3 — Remaining 3 Domains, 7-Empire AI, Label-Free Ascension & Legacy Retirement** | 1) Mount `CorporateGovernance`, `MilitaryOrganization`, and `FiscalAndAdministration` (unified with `CouncilCharter`);<br>2) Complementary-pair bounded AI planner across 7 polities;<br>3) Cut over 4-route Ascension & Council hooks to realized culture/capabilities/institutions and retire legacy 30-practice direct effects;<br>4) Full dual-human pacing & long-horizon certification. | • 5×100y (`<= 95s`, ord `P95 <= 2.20ms`, monthly `P50 <= 42ms`) & 2×400y (`<= 390s`, ord `P95 <= 2.50ms`): `0 mCr` money drift, `0` cohort drift, `DailyLuaCalls == 0`, `1T == 5T`, `p0_gate ord_p95 <= 1500us`;<br>• 7 AI polities organically diverge across `>= 4` distinct institutional archetypes & all 4 Ascension routes emerge without hardcoding;<br>• Dual-human pacing ratio (Lord vs. Corp median decision interval) within `0.5–2.0×`, routine actions `<= 2` primary clicks. |
