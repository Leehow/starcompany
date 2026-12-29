# Merged Architecture Design v1: StarCompany Social Science, 3-Layer Behavioral Truth & Institutional Engineering

**Stage 4 Synthesis** — Combining Party A (`01_draft_party_a.md`) and Party B / Codex Astra (`01_draft_codex.md`), with Codex's independent Visual-First UI Architecture adopted as the canonical UX specification.

---

## 1. Cross-Party Comparison & Decision Matrix

| Design Axis | Party A (`01_draft_party_a.md`) | Party B / Codex (`01_draft_codex.md`) | Adopted Unified Decision & Rationale |
|---|---|---|---|
| **Core Asset Taxonomy** | 5 Disciplines + 6 national org capabilities + Institutional Blueprints | **3 Strictly Separated Assets**: `BehaviorModel` (Knowledge) / `MethodSpec` (Reusable Operational Procedures) / `InstitutionVersion` (Domain-Bound Executable Plan) | **Adopt Codex's 3-Asset Split** (with Party A's 5 disciplines feeding `MethodSpec` discovery & improvement). Separating reusable operational procedures (e.g., `VerifyDelivery`, `CrossAudit`, `BlindMeritScreen`) from national tech levels prevents one-size-fits-all reliability and blocks rename-cheesing via canonical operation-graph hashing! |
| **Population Trait Representation** | `5 age × 4 strata` + per-axis means & spreads (`[[u16; 6]; 5]`) | **`4 skill × 5 age × K=8 joint behavioral archetypes`** integer population tensor (`160` `i64`s/planet) | **Adopt Codex's `4×5×8` Joint Archetype Tensor**! Preserves true cross-trait correlations (e.g., curious-but-non-greedy scholars vs. ambitious-risk-tolerant founders vs. dutiful soldiers) and extreme tails with exact largest-remainder `OriginCohort` conservation at only `~1.3 KB/planet`! |
| **Hidden Behavioral Truth & Epistemic Display** | 6 hidden traits + 4 conditional slopes; radar chart shows estimated trait beliefs | 6 hidden traits `θ[6]` inside private `SocialTruthHost`; **NEVER reveal raw `θ` on UI** — radar & models show ONLY empirically observable conditional behavior predictions (e.g., "risk-investment propensity") with honest uncertainty bands & sample-size intervals | **Adopt Codex's Strict Observable-Only Epistemic Projection** + Party A's slow era-drift uncertainty widening. Zero hidden-truth leakage in `SeatView`, previews, or AI inputs; verified by byte-exact twin-world invariance tests. |
| **9-Axis Compilation & Domain Mounting** | Explicit 5 target domains (`corporate_governance`, `resource_consortium`, `research_and_talent`, `military_organization`, `fiscal_and_administration`) mapped to existing engine modules | `compile(bp, caps) -> Result<ExecutionPlan, Vec<Conflict>>` + `execute(plan, snap) -> Vec<DomainIntent>`; every enabled axis MUST bind to a real domain consumer (no unbound cosmetic axes!); domains retain sole ledger/asset ownership | **Merge Both**: Use Party A's **5 Concrete Target Domains** bound via Codex's **Typed Compiler + `DomainIntent` Dispatcher**, enforcing that every active axis alters a real mechanism in `vic3_economy`, `equity_registry`, `strata`/`corp_science`, `military`, or `governance`/`CouncilCharter`. |
| **Institutional Reliability & Failure Modes** | Duane reliability ceiling from capability coverage + cultural fit + admin capacity; 5 concrete failure modes (tunneling, default, adverse selection, deadlock, rejection) | Per-operation-link reliability `R = M · C / B` (`M` matures via verified executions, `C = min(method_quality, staff, capacity)`); every loss has a real SFC money destination; **pilot exposure caps** prevent bankruptcy spirals | **Merge Both**: Track reliability **per operational link/method** (`R = M · C / B` using pure-integer Duane-like maturation), map link deficits to Party A's **5 diagnosable failure modes** with strict SFC destinations, and enforce Codex's **pilot exposure caps**! |
| **Existing 4-Layer Practices & Royal Council** | Replace 30 practices with Cultural Vision + 5-Domain Blueprints; unify with `CouncilCharter` | Preserve `SocialLayer` as *what people believe* while 3-layer behavioral science governs *how they form beliefs & act*; migrate legacy 30 practices into editable starter blueprints & phased per-domain sole-executor handover; **NEVER bypass `CouncilCharter` approval/veto** | **Adopt Codex's Clean Coexistence & Per-Domain Sole-Executor Migration**: Keep `CouncilCharter` as authoritative approval/veto/channel engine; keep ideological vision + 4-route Ascension fed by realized culture/capabilities/institution records; retire legacy 30-practice direct effects domain-by-domain so old & new NEVER double-stack! |
| **Visual UI & Interaction Architecture** | Clean interface contract (zero new tabs, zero jargon) | **Complete Independent Visual-First UI**: Zero new sidebar tabs; `主体思想` hosts 4 sub-views (`文明画像 / 社会科研院 / 制度蓝图台 / 飞升星图`); **Interactive Flow Diagram with Broken-Link Failure Highlighting** on `制度蓝图台`; same-scale multi-school comparison bars with error-band whiskers; 1440px & 740px responsive layouts | **Adopt Codex's Complete Independent Visual UI Design verbatim as our canonical UX specification!** |

---

## 2. Unified System Architecture & Module Contracts

### 2.1 End-to-End Architecture Flow

```mermaid
flowchart TB
    subgraph L1["Layer 1: Pure-Integer Static Config (data/v2/society/)"]
        D1["traits_and_invariants.json\nLayer-1 人性底律 · 8联合行为原型 · 5年龄段可塑性"]
        D2["disciplines_and_methods.json\n5大学科 · 竞争学派模板 · 可复用组织方法原语"]
        D3["institution_axes_domains.json\n9维正交组件 · 5大业务域槽位绑定与冲突规则"]
        D4["reliability_and_failures.json\n环节成熟曲线 · 失灵模式阈值 · 试点敞口上限"]
    end

    subgraph L2["Layer 2: Deterministic Pure-Integer Lua 5.4.7 (scripts/v2/society/)"]
        L_TRUTH["social_truth.lua (仅瞬态 SocialTruthHost)\n隐藏特质 θ[6] 演化 + 离散选择效用 + 真实履约/失灵结算"]
        L_RES["social_research.lua\n5学科进度 · 多学派实验分组 · DID/Q30公开拟合 · 方法原语研发"]
        L_COMP["institution_compile.lua\n9维蓝图规范化校验 · 环节可靠性 · 领域意图计算 · 零真值预览"]
        L_COH["cohort_culture.lua\n5年龄段老化 · 家庭/学校教育 · 自选/筛选/有限再教育"]
        L_AI["social_ai.lua\n7国AI领主(仅看公开观测)痛点驱动实验与受限逐轴蓝图演进"]
    end

    subgraph L3["Layer 3: Pure-Integer Rust Engine Kernel (crates/sc-core/src/v2/society/)"]
        M_BEH["behavior.rs\nHiddenSocietyTruth 私有存储 & 瞬态 SocialTruthHost 边界"]
        M_EXP["experiment.rs\nStudy/School 实验生命周期 · 观测池 · 保守置信区间 & 时代衰减"]
        M_INS["institution.rs\nMethodSpec库 · InstitutionVersion(规范操作图哈希) · 9轴编译器"]
        M_COH["cohort.rs\n4技能×5年龄×8原型 守恒张量 · 最大余数法事务搬运"]
        M_EXE["execution.rs\n按域分派 DomainIntent · 环节经验积累 · 失灵事件与SFC去向"]
        M_PRJ["projection.rs\n严格席位隔离 · 零真值可观测投影 · 后端预计算图表坐标"]
    end

    D1 & D2 & D3 & D4 --> L_TRUTH & L_RES & L_COMP & L_COH & L_AI
    M_BEH -.私有隔离.-> L_TRUTH
    L_TRUTH -- 仅产出脱敏 Observation / RealizedEvents --> M_EXP & M_EXE
    M_EXP & M_INS --> L_COMP --> M_EXE
    M_COH <--> L_COH
    M_EXE --> DOM1["vic3_economy (企业治理/分红/逃税/融资)"]
    M_EXE --> DOM2["equity_registry (跨星资源联合体/股权确权)"]
    M_EXE --> DOM3["strata & corp_science (科研筛选/有效创新率)"]
    M_EXE --> DOM4["military & ground_warfare (兵员自选筛选/基层自主)"]
    M_EXE --> DOM5["governance & CouncilCharter (审批/否决/行政通道/奏报)"]
    M_EXE & M_COH --> ASC["ascension_crisis (无标签4路飞升与深空危机)"]
```

### 2.2 Five Concrete Business Domains & Sole-Executor Contracts

Every `InstitutionBlueprint` MUST target one concrete `InstitutionDomain`. Every enabled axis in `axes: [u8; 9]` MUST bind to an active consumer in that domain (invalid or conflicting bindings fail compile cleanly with human-readable conflict hints!). Each domain retains **sole authority** over its own ledger/assets and receives typed `DomainIntent` structs from `execution.rs`:

1. **`CorporateGovernance` (企业治理与融资域)** → `vic3_economy` + `equity_registry`:
   - Replaces static sector-only corporate behavior with compiled rules for ownership (`私有/国有/共持/家族`), residual distribution (`工资/利润分成/股份/固定收益`), liability (`连带/个人/有限`), risk bearing (`个人/家庭/企业/地方/国家`), and information/audit (`公开/分级/保密/独立审计`).
   - Example emergent case: Day-0 `LimitedLiability + Equity + Confidential` compiles legally, raises investment willingness, but triggers `AuditDeficit` failure mode → insider tunneling (profit siphoned into grey rentier households in SFC ledger, tax leakage, elevated insolvency risk) until the Lord researches `IndependentAudit` + `PropertyRegistry` methods and matures link reliability!
2. **`ResourceConsortium` (封地与跨星资源协作域)** → `vic3_economy` + `equity_registry` + `governance`:
   - Subsumes and generalizes the former hard-templated Versailles Capital Compact into a composable cross-planet institution (sole executor once activated — never double-stacks!).
   - Example emergent case (**Imperial Resource Consortium**): `Ownership=CoOwned` + `Distribution=Equity` + `Incentive=Money+Honor` + `RiskBearing=Regional+State` + `Decision=Consultative` + Methods `[VerifyDelivery, RegisterEquityClaim, ReleaseDividend]` compiles into real `equity_registry` claims issued upon verified mineral delivery to capital refineries. Nobles compare local spot sale vs. cross-planet net return (freight + dividend expectation) purely out of self-interest — rising freight or unverified delivery naturally fractures the consortium!
3. **`ResearchAndTalent` (教育与科研人才培养域)** → `strata` + `corp_science`:
   - Controls education pipelines, university recruitment screening (`世袭/考试/推荐/竞争/实绩`), academic incentives (`金钱/荣誉/自主权`), and lab organization (`集中/分权/自治/联邦`).
   - Example emergent case (User's Scenario): Pure high-wage `Money + WeakScreening` swells researcher headcount (`+35%`) by pulling high-extrinsic-reward archetypes while diluting high-curiosity archetypes → effective breakthrough multiplier rises only `+8%` at high fiscal cost! Adding `BlindMeritScreen` + `LabAutonomy` + `AcademicHonor` attracts high-curiosity archetypes and lifts real breakthrough quality (`+38%`) for BOTH the Social Academy and the national MegaCorp!
4. **`MilitaryOrganization` (军队组织与征募域)** → `military` + `ground_warfare`:
   - Controls military recruitment criteria, compensation/honor incentives, training intensity, and command decentralization (`集中严令` vs. `基层任务式自主`).
   - Reads the real adult (`age 2,3`) `8-archetype` distribution on recruiting planets: an individualistic society has few naturally high-obedience recruits, raising recruitment cost/friction under rigid centralized doctrine; redesigning toward decentralized autonomy + honor/pay + merit selection unlocks high combat readiness without magically editing soldier obedience!
5. **`FiscalAndAdministration` (地方财税与行政治理域)** → `governance` + `society/council`:
   - Partners directly with `CouncilCharter` (which remains sole owner of top-level executive/cabinet/parliament approval, veto, and execution channels — **never bypassed**!).
   - Governs sub-sovereign administrative staffing (`世袭/科举/举荐/实绩`), reporting/audit (`密奏/分级/公开/独立审计`), and official liability (`连坐/个人/有限`), driving real governor skim/corruption rates, telemetry lag/sycophancy, tax decay, and nationwide reform rollout speed.

### 2.3 Core Rust Interfaces & Co-Evolution Commands

```rust
// Pure-integer authoritative kernel contracts (ZERO hidden truth in compile/fit/preview!)
pub fn compile_institution(bp: &InstitutionBlueprint, caps: &DomainCaps, methods: &MethodLibrary)
    -> Result<ExecutionPlan, Vec<BlueprintConflict>>;

pub fn sample_social_truth(host: &mut SocialTruthHost, req: &TruthBatchRequest)
    -> RealizedSocialOutcomes; // ONLY called by authoritative monthly/pilot execution!

pub fn fit_epistemic_model(obs: &SocialObservationPool, cfg: &SocialFitConfig)
    -> ConditionalBehaviorModel; // Strictly public observations -> intervals & predictions

pub fn execute_domain_plans(plans: &[ActiveInstitution], snap: &PolityMonthSnapshot)
    -> Vec<DomainIntent>;

pub fn preview_institution(obs: &SeatObservation, bp: &InstitutionBlueprint)
    -> InstitutionPreview; // Type-safe: CANNOT take &WorldV2 or &HiddenSocietyTruth!
```

**Unified `SeatCommand` additions** (registered exhaustively in `schema_catalog`, `RoomActor`, WebSocket `Patch`, and `sc-cli` — with legacy commands mapped cleanly for save compatibility):
- `SetCulturalVision { target_profile: BTreeMap<String, u16> }`
- `SetSocialResearchPlan { discipline_budgets: BTreeMap<SocialDiscipline, i64>, active_method_id: Option<String> }`
- `LaunchCompetingStudy { topic_id: String, school_ids: Vec<String>, planet_ids: Vec<PlanetId>, budget_cr: i64, months: u8 }` + `CancelSocialStudy { study_id: String }`
- `SaveInstitutionBlueprint { domain: InstitutionDomain, name_zh: String, axes: [u8; 9], method_ids: Vec<String> }`
- `StartInstitutionPilot { blueprint_id: String, planet_id: PlanetId, months: u8, exposure_cap_cr: i64 }` + `CancelInstitutionPilot { pilot_id: String }`
- `SubmitInstitutionForEnactment { blueprint_id: String, scope: PolicyScope }` *(routes through `CouncilCharter` approval/veto & execution channels!)*
- `RetireInstitution { institution_id: String }`

---

## 3. Core Algorithms, Data Structures & Correctness Invariants

### 3.1 Three-Layer Behavioral Truth (`B = 10_000`, Pure Integer `i64`/`i128`)
- **Layer 1 (Fixed Universal Human Invariants, JSON)**: survival priority floor (when food/consumer goods shortage exceeds threshold, high-order honor/autonomy incentives attenuate sharply), loss aversion asymmetry (`loss_weight > gain_weight`), finite attention/time cap, switching/value inertia.
- **Layer 2 (Hidden Dynamic Civilizational Traits, Private to `SocialTruthHost`)**:
  - Per-polity vector `θ[6]` (`0..=10_000 bp`): `[family_edu_weight, authority_deference, stranger_trust, status_sensitivity, novelty_openness, risk_tolerance]` + bounded conditional interaction terms (e.g., `welfare_startup_slope`, `competition_creativity_opt`, `dual_identity_compat`), initialized deterministically from geography, history, initial institutions, and `world.rng_secret`.
  - **Slow Multi-Decade Drift with Signed Remainder**:
    $$\Delta = \text{trunc}\left(\frac{g_{\text{target}} - \theta + \text{rem}}{\tau}\right), \quad \theta' = \text{clamp}(\theta + \Delta, 0, B), \quad \text{rem}' = (g_{\text{target}} - \theta + \text{rem}) - \Delta\tau$$
    where $\tau$ is 30–50 years (360–600 months) and outward remainder is zeroed at boundaries (`0` or `B`). Acute crises enter *current choice payoffs*, preventing one bad famine from permanently scrambling a civilization's baseline nature.
  - **Discrete Choice Realization (`BakedLutBank` `exp` LUT)**:
    For each behavioral archetype $k \in \{0..7\}$ and feasible action $a$ (including status-quo option $a_0$):
    $$U_{k,a} = \sum_j \text{sens}(\theta, k, j) \cdot \text{exp}(a, j) - \text{loss\_pen}_{k,a} - \text{switch\_cost}_{k,a}, \quad w_{k,a} = \text{LUT}_{\exp}(U_{k,a} - \max_b U_{k,b})$$
    Integer headcounts allocate strictly via **largest-remainder rounding** with deterministic tie-breaking by stable ID — ZERO floating point, ZERO population drift!
- **Layer 3 (Public Empirically Discovered Conditional Models)**:
  - Stores ONLY empirically observed outcomes & fitted conditional response curves (never raw `θ`).
  - **Conservative Multi-Comparison Uncertainty Intervals** (from Codex):
    For $n$ independent experimental blocks with within-block DiD effect $d_i = (Y_{T,\text{post}} - Y_{T,\text{pre}}) - (Y_{C,\text{post}} - Y_{C,\text{pre}})$ bounded by $|d_i| \le R$ across $K$ simultaneously tested schools:
    $$\hat{\beta} = \frac{\sum_{i=1}^n d_i}{n}, \quad h = \left\lceil\sqrt{\left\lceil\frac{2 R^2 L_K}{n}\right\rceil}\right\rceil$$
    where $L_K \ge \ln(2K/\alpha)$ is pre-tabulated as fixed-point integer in Layer-1 JSON. Repeated monthly ticks of the same block do **NOT** inflate $n$! When shared-market spillover prevents clean isolation or $n$ is tiny, grade downgrades honestly to `观测参考（证据不足）`.
  - **Era-Drift Epistemic Decay**: Models carry an observation timestamp; after 20–40 years, uncertainty bands gradually widen (`stale_penalty_bp`) so outdated century-old studies prompt fresh empirical checks in a changed society!

### 3.2 Five Disciplines, Reusable Method Primitives & Competing-School Studies
- **5 Disciplines (`Psychology`, `Sociology`, `Economics`, `Education`, `PoliticalScience`)**: accumulate continuous maturity (`0..=10_000 bp`) from university funding, active researcher headcount/quality, and completed studies.
- **Reusable Method Library (`MethodSpec`)**:
  - Concrete composable operational procedures unlocked/improved by discipline pairs (e.g., `VerifyDelivery`, `CrossAudit`, `PropertyRegistry`, `BlindMeritScreen`, `PeerReviewAutonomy`, `HonorCitation`, `EscrowMilestone`, `TaskCommandDelegation`).
  - Each `MethodSpec` has an authentic `method_quality_bp` (improved by university methodology work) and `execution_exp` (accumulated strictly from verified real-world executions!).
  - **Anti-Cheese Canonical Identity**: `InstitutionVersion::canonical_id` hashes `(domain, axes[9], sorted(method_ids))` — renaming a blueprint NEVER transfers maturity to a structurally different institution, while preserving earned maturity for unchanged method links!
- **Competing-School Studies**:
  - 2–4 competing hypotheses (each combining different disciplines/methods) + 1 contemporaneous control cohort run concurrently for 12–60 months, pre-registering cost, primary target metric, quality metric, and side-effect trackers.
  - Completion emits a structured multi-metric comparison card (e.g., Headcount vs. Effective Innovation vs. Fiscal Cost with conservative uncertainty whiskers) and offers 1-click **"Adopt Into Blueprint Draft"**!

### 3.3 Institutional Reliability (`R = M · C / B`) & SFC-Conserved Failure Modes
- Reliability is evaluated **per operational link** $l$ required by the compiled institution (e.g., `DeliveryVerification`, `AccountingAudit`, `TalentScreening`, `DisputeEnforcement`, `CommandCoordination`):
  $$E'_l = \text{decay}(E_l) + \text{verified\_execs}_l, \quad M_l = M_{\text{floor}} + \frac{(M_{\text{ceil}} - M_{\text{floor}}) \cdot E_l}{E_l + H_l}$$
  $$C_l = \min(\text{method\_quality}_l,\; \text{staff\_adequacy}_l,\; \text{admin\_capacity}_l), \quad R_l = \frac{M_l \cdot C_l}{B}$$
  Overall institution operational reliability is the bottleneck-weighted aggregate of its active links (`min` weighted with harmonic/arithmetic mean in pure integer math).
- **Five Real, SFC-Conserved Failure Modes** (emerging purely from weak link $l$, never hardcoded to institution names!):
  1. `AccountingAudit` weak under high-leverage/equity/limited-liability → **Insider Tunneling & Tax Evasion** (siphoned corporate profit transfers to grey rentier/household accounts in SFC ledger; corporate default risk rises).
  2. `DeliveryVerification` / `DisputeEnforcement` weak under cross-planet consortiums → **Ghost Deliveries & Contract Default** (fake ore claims trigger misallocated dividends or delivery breakdown until verified).
  3. `TalentScreening` weak under high monetary incentives → **Adverse Selection & Credential Inflation** (headcount grows rapidly with low-curiosity archetypes; effective R&D/productivity per capita lags).
  4. `CommandCoordination` / `CivicDeliberation` weak under decentralized/consultative rules → **Decision Gridlock & Factional Delay** (tasks stall in council/execution channels).
  5. Severe **Cultural Friction** (wide distance between institutional demands and realized adult archetype distribution) → **Grassroots Rejection & Evasion** (recruitment shortfalls, black-market leakage, unrest).
- **Pilot Safety Guardrail**: Every `InstitutionPilot` carries an explicit **`exposure_cap_cr`** and bounded local scope (`<= 20%` of one planet's relevant firms/cohorts); if failure losses reach the cap, the pilot auto-halts new commitments cleanly while settling existing obligations strictly per the blueprint's liability rules (zero insolvency spiral!).

### 3.4 Five-Age-Band Plasticity + Shared Culture + Occupational Self-Selection
- **Per-Planet Conserved Tensor (`4 skill × 5 age × 8 joint behavioral archetypes`, `160` `i64`s/planet)**:
  - **5 Age Bands**: `Child (0–11, plasticity 90%)`, `Youth (12–19, 65%)`, `YoungAdult (20–34, 30%)`, `MidAdult (35–54, 12%)`, `Elder (55+, 3%)` (all in Layer-1 JSON).
  - **8 Joint Behavioral Archetypes (`K = 8`)**: spanning orthogonal combinations of the primary civilizational axes (e.g., Traditional-Dutiful, Communal-Trusting, Ambitious-Materialist, Curious-Autonomous, Risk-Pioneering, Status-Aristocratic, Pragmatic-Adaptable, Skeptical-Localist — parameters in JSON).
- **Exact Conservation Equations**:
  - $\forall \text{owner}, s \in \{0..3\}: \sum_{a=0}^4 \sum_{k=0}^7 \text{pop}[a][s][k] = \text{StrataLedger}[s]$
  - $\sum \text{living across all planets/reserves/ships} + \text{cumulative\_deaths} = \text{initial\_pop} + \text{cumulative\_births}$
  - Every birth enters `age=0, skill=Unskilled` weighted by parent (`age 2,3`) archetypes (`family_edu_weight`) + school socialization (`education_coverage`).
  - Monthly aging (`0->1->2->3->4`) carries each cohort's archetype distribution forward via exact integer remainders (`aging_rem`).
  - Recruitment, migration, embarkation, and casualties execute via one unified **transactional largest-remainder transfer** (rejecting underflows, tie-breaking by stable ID — ZERO rounding drift!).
- **Occupational Self-Selection, Screening & Limited Vocational Re-Education**:
  - Organizations (`Military`, `Academy/R&D`, `Bureaucracy`, `Industry`) NEVER overwrite citizen values directly.
  - Adults (`age 2,3`) self-select into applicant pools via the Layer-2 discrete choice utility (`pay + honor + autonomy + cultural_fit`).
  - Organizational screening filters applicants according to the active domain institution's `Selection` axis and `TalentScreening` method quality.
  - Vocational training shifts archetypes at most by `p_age × training_exposure × max_vocational_shift_bp` (bounded ceiling, e.g. `<= 15%` shift in young adults, negligible in elders). Long-term work experience feeds gently back into household parenting distribution across decades!

### 3.5 Performance Budget & Determinism
- **Ordinary Day (`Daily Tick`)**: `0` Lua calls; reads pre-compiled `CompiledDomainEffects` & `BakedLutBank` (`< 1 µs/day`).
- **Monthly Tick (7 polities parallel via `daily_pool`, deterministic sorted-ID commit)**:
  - Target incremental budget **`<= 1.5 ms/month`** (`cohort 0.55ms` + `behavior batch 0.30ms` + `institution exec 0.35ms` + `experiment fit 0.20ms` + `summary 0.10ms`), i.e. **`~1.8s` over 100 years (`1,200` months)**!
  - Deterministic RNG keys strictly `(seed, month, domain, entity_id, event_tag)` — 100% independent of thread schedule (`1T == 5T` bit-exact!).
  - Bounded state over 400 years: cap active studies (`<= 4/polity`), cap active pilots (`<= 4/polity`), archive retired institution versions into bounded rolling summaries so Y400 per-day latency matches Y100 (`P95 <= 2.50ms`).

---

## 4. Canonical Visual-First UI & Interaction Design (Codex Astra's Independent UX Architecture)

**Core Visual Metaphor**: *“想要的文明、实际的文明、正在改变它的制度”* — **ZERO new top-level sidebar tabs!**
- All social research, cultural portrait, institutional CAD, and ascension horizons live inside existing **`主体思想`** (4 clean sub-views).
- Constitutional enactment, veto, minister appointment, and outer-court vassal execution stay in existing **`皇家议事厅`** (bidirectional deep-link to the exact same `InstitutionBlueprint` — never duplicated!).

### 4.1 Four Clean Workspaces Inside `主体思想`

1. **`文明画像` (Civilization Portrait & Intergenerational Flow)**:
   - **1440px Widescreen 3-Column Top**:
     - Left: **我的理想（文明愿景）** — clean icon toggles/sliders for desired societal direction (open Day 0, zero text walls).
     - Center: **文明行为实证画像雷达图** — plots **ONLY empirically tested observable behavioral predictions** (e.g., risk-investment rate, voluntary supply willingness, curiosity-driven career choice, collective compliance) with dashed *Ideal Line*, solid *Measured Points + Confidence Bands*, and **hatched Fog Zones** for untested behaviors (NEVER displays hidden `θ`!).
     - Right: **当前最大落差（问题雷达卡）** — surfaces top 2–3 real imperial gaps (e.g. `贵族矿石外运不足` / `科研创新转化偏低` / `征兵缺口`) with a 1-click **`[委托研究]`** button!
   - **Bottom Full-Width Band**: **五年龄段代际与职业流向图** (`幼年 → 少年 → 青年 → 中年 → 老年`, visual Sankey/ribbon showing `家庭 ═══ 学校 ═══ 军队 / 工厂 / 大学` — immediately shows generational lag & career sorting!).

2. **`社会科研院` (5 Disciplines & Competing-School Lab)**:
   - Compact 5-discipline budget sliders (`心理 / 社会 / 经济 / 教育 / 政治`) + unlocked reusable `MethodSpec` badge tray.
   - **Same-Scale Competing-School Comparison Cards**:
     ```text
                   报名人数   有效创新   财政支出
     提高薪金       ███████   ██        ██████
     授予荣誉       ███       ████      █
     实验室自治     ████      █████     ██
                   └─ 细线表示尚不确定的范围 ─┘
     ```
   - Clicking a winning/interesting school result directly populates a **Draft Blueprint** in `制度蓝图台` (`采用方案 → 试行` in 2 clicks; advanced parameters & sample controls folded inside `<details>`!).

3. **`制度蓝图台` (Interactive 9-Axis Institutional CAD + Flow Visualizer)**:
   - Domain selector bar (`企业治理 / 封地协作 / 科研人才 / 军队组织 / 地方行政`).
   - **Centerpiece: Interactive Domain Entity & Value-Flow Diagram + 3×3 Component Slot Grid**:
     ```text
      贵族矿场 ─── 原矿 ───→ 首都精炼厂
          ↑                      │
          └──── 股权与分红 ───────┘

      [所有权] [分配] [激励]    潜在收益 ▰▰▰▰▱
      [决策权] [风险] [选拔]    履约把握 ▰▰▱▱▱
      [信息流] [组织] [责任]    ⚠ 交货无人核验

      [补入独立验收]       [试行]   [送交议事厅]
     ```
   - Clicking ANY of the 9 axis slots highlights the affected parties, assets, and flow arrows live in the diagram!
   - Dual gauge displays **Theoretical Potential** vs. **Empirical Operational Reliability** (from backend `preview_institution`, ZERO JS math!).
   - Missing verification/audit/screening links appear directly on the diagram as **broken amber/red links (`⚠ 交货无人核验`)**; clicking the warning lets you plug in an unlocked `MethodSpec` or jump directly to research it!
   - Primary 2-click flow: `试行` (auto-picks best pilot planet + safe exposure cap; custom controls folded) → once matured, `送交议事厅` (routes straight through `CouncilCharter` approval/veto!).

4. **`飞升星图` (Ascension Horizon)**:
   - Retains our 4 dark-gilded Ascension artwork cards, now driven purely by realized civilizational culture, matured high-reliability institutional traits, and MegaCorp frontier generations — clicking any unmet gap jumps straight to a matching research topic or blueprint!

5. **740px Split-Screen Adaptation**:
   - Single-row compact sub-tab switcher `[画像][科研][蓝图][飞升]`, main diagram stacked cleanly above 3-column component/school cards, inspector turns into a crisp bottom drawer with sticky `[成本与风险摘要] [试行]` action bar. Zero `bp`, zero regression jargon, all SVG coordinates & labels computed in Rust and rendered via `morphHtml`!

---

## 5. Open Risks Flagged For Stage 5 Blind Adversarial Review

1. **Migration & Double-Counting Risk**: While transitioning from the existing 30 practices + Versailles Capital Compact + `StrataLedger` across Phases 0–3, could old practice effects and new compiled institutional intents accidentally double-apply, or break existing tests & saves?
2. **Small-N / Shared-Market Identification Validity**: Early in a campaign (1–3 planets sharing one domestic market!), can competing-school experiments (`2–4 schools + 1 control`) actually achieve clean statistical separation without market-price spillover invalidating every experiment into `"证据不足"`?
3. **8-Archetype Calibration & Extreme-End Emergence**: Is `K = 8` fixed archetypes rich enough to faithfully represent ALL 4 Ascension routes (Silicon / Bio / Psionic / Cosmopolitan), military obedience shortfalls, AND researcher curiosity vs. greed without collapsing into stereotyped caricatures or drifting into uniform soup over 400 years?
4. **Lua Monthly Batch Cost & 100y/400y Perf Margin**: Current 100y baseline after Round 3 is `91–93.5s` against a `95s` hard gate (only `~2–4s` headroom!). Can the new monthly demographic tensor + discrete-choice batch + institution execution + experiment fitting stay strictly under `1.5ms/month` (`~1.8s` over 100y), or does the engine need targeted optimization / Rust-side hot loops (keeping formulas in baked LUTs / Lua config) to protect the `<= 95s` gate?
5. **Corporate Equity & Bankruptcy Clearance Order**: When `ResourceConsortium` and `CorporateGovernance` institutions issue cross-planet equity claims and limited-liability defaults inside `vic3_economy` + `equity_registry`, are there hidden SFC conservation traps or priority conflicts with MegaCorp M&A equity (`40%`) and bank loans?
6. **AI 7-Empire Exploration vs. Churn**: How do we prevent AI polities from either (a) thrashing institutions every 2 years and tanking reliability forever, or (b) locking into Day-0 starter traditions forever and failing to diverge across 100–400 years?
