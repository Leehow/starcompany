# Context Pack: StarCompany Space Lord Social Science, 3-Layer Behavioral Truth & Institutional Engineering System

## 1. Problem Statement & Core Product Vision

StarCompany is an asymmetric dual-player grand-strategy & industrial simulation (**Space Lord** vs. **National Chartered MegaCorp**) running in deterministic pure-integer Rust + Lua 5.4.7 + JSON (`data/v2/`).

Today, the **MegaCorp** enjoys a deeply replayable, non-hardcoded scientific & engineering loop:
- Procedural unknown cosmic physics (`CosmicLawTruth` behind strict `TruthHost` isolation),
- Basic science & materials characterization + paid empirical probes + pure-integer Q30 regression (`FittedDomainModel`),
- Free modular component prototyping + multi-deck 3D ship blueprint CAD,
- Bench tests & sea trials,
- Duane engineering reliability maturation (`compute_duane_matured_reliability_bp_with_bundle`), manufacturing processes, mass production, and refits.

By contrast, the **Space Lord's** current Social Academy (`crates/sc-core/src/v2/society/`) still relies on a static catalog of 30 pre-named social practices (`l1_...`..`l4_...`) plus 6 clause patches. Although the Royal Council (`CouncilCharter`) is already orthogonally deconstructed (executive source, minister seats, chambers, speaker, authority matrix) and we just overhauled its UI, the underlying social-science layer still feels like **picking pre-labeled cards from a fixed list**, rather than discovering how your civilization actually behaves and engineering real institutions to shape it.

### Core User Design Thesis
> **"知道自己想创造什么样的社会，与掌握创造这种社会的方法，是两回事。思想可以在一天之内提出，制度可能需要十年才能成熟，而改变一个文明可能需要几代人。"**

The user wants the Space Lord's Social Science & Ideology system to achieve **true structural symmetry** with the MegaCorp's unknown-physics & ship-engineering loop, grounded in five foundational pillars:

1. **Five Cross-Cutting Social Science Disciplines**:
   - **心理学 (Psychology)**: motivation, incentives, cognition, risk preference → talent selection, incentive & pedagogical methods.
   - **社会学 (Sociology)**: group identity, social mobility, cultural diffusion → social organization forms & cultural diffusion methods.
   - **经济学 (Economics)**: consumption, investment, distribution, market behavior → economic institutions, taxation & financial instruments.
   - **教育学 (Education / Pedagogy)**: learning efficiency, capability cultivation, intergenerational transmission → education systems, curricula & talent pipelines.
   - **政治学 (Political Science)**: power, legitimacy, organizational governance, interest alignment → administrative institutions, power structures & governance schemes.
   - Disciplines cross-pollinate and combine freely to target real imperial goals/problems.

2. **Three-Layer Human & Civilizational Behavioral Truth (Symmetric to Unknown Cosmic Physics)**:
   - **Layer 1 — Universal Human Invariants** (shared across all campaigns): survival needs, utility/loss aversion, need for social recognition, finite time/attention, value inertia once formed, competing needs.
   - **Layer 2 — Per-Campaign Hidden Civilizational Traits** (generated from initial history, environment, culture, and population structure — and evolving slowly over decades): e.g., family education weight, authority deference, stranger trust, status sensitivity, openness to new ideas, risk tolerance. Strictly hidden from public projections, previews, and AI inputs (`TruthHost` / `SeatObservation` isolation!).
   - **Layer 3 — Empirically Discovered Conditional Social Laws**: Universities conduct competing multi-school empirical experiments (e.g., School A pay raise vs. School B academic honor vs. School C open merit screening vs. School D independent lab autonomy) over several years and return multi-dimensional empirical observations (e.g., headcount `+35%` vs. effective innovation `+8%` vs. fiscal cost `High`), revealing conditional relationships that can differ across civilizations and eras.

3. **Social Research Invents Real Social/Institutional Technologies (Not Just Fog-Clearing)**:
   - Example target: *"Make nobles proactively supply raw minerals to the capital."*
   - Different discipline combinations invent structurally different organizational mechanisms (Honor system / Forward-pricing risk sharing / Resource franchise / Noble joint education / Cross-planet joint-equity consortium).
   - E.g., an **Imperial Resource Consortium** where nobles supply ore, the capital does precision refining, and nobles hold equity shares in capital refineries — aligning nobles' purely selfish family profit with capital prosperity without hardcoded "obey capital" flags.

4. **Institutional Blueprint Designer + Institutional Reliability (Like Ship Blueprint CAD + Engineering Reliability)**:
   - **9 Orthogonal Institutional Component Axes** (all basic components unlocked from Day 0!):
     1. **所有权 (Ownership)**: private / state / communal / family-dynastic
     2. **收益分配 (Distribution)**: wage / profit-share / equity / fixed-return
     3. **激励方式 (Incentives)**: money / honor / power / status / privilege
     4. **决策方式 (Decision-Making)**: autocratic / consultative / voting / representative
     5. **风险承担 (Risk Bearing)**: individual / household / firm / regional / state
     6. **人才选拔 (Talent Selection)**: hereditary / examination / recommendation / competition / realized-performance
     7. **信息传递 (Information Flow)**: public / tiered / confidential / independent-audit
     8. **组织结构 (Org Structure)**: centralized / decentralized / autonomous / federal
     9. **责任机制 (Liability)**: joint-and-several / personal / limited-liability
   - **Institutional Reliability (`制度可靠性`)**: You can draft a "Limited-Liability Joint-Stock Corporation" on Day 0, just as MegaCorp can draft an advanced torch engine on Day 0 — but without mature accounting, independent audit, property registry, and judicial enforcement, it degrades into fraud, tunneling, and rent-seeking! Universities iteratively improve organizational methods and administrative experience matures operational reliability over years.

5. **Shared Cultural Bedrock + Age-Segmented Plasticity + Occupational Self-Selection (Zero Direct Ideology Weights on Jobs)**:
   - Reject directly assigning ideological weights to professions.
   - Instead: **Civilization Mainstream Culture → Family & Basic Education → Adult Population with Individual Variance → Occupational Self-Selection → Organizational Screening → Limited Vocational Training → Occupational Cohort Formation → Long-Term Work Experience → Mild Value Drift → Next-Generation Family Education**.
   - **Five Age-Band Plasticity Curve**: Childhood (`幼年`, very high) → Adolescence (`青少年`, high) → Young Adult (`青年`, moderate) → Middle-Aged (`中年`, low) → Elderly (`老年`, very low).
   - E.g., in an intensely individualistic civilization, the military cannot magically flip soldiers' obedience from 30% to 95%; it must raise pay/status, screen for high-obedience recruits, invest in drill, or redesign military doctrine toward decentralized small-unit autonomy.

---

## 2. Measured Baseline & Hard Engine Constraints

Verified directly from the current codebase (`HEAD = 499f6cb`):
- **3-Layer Split (Mandatory)**:
  - Layer 1 (`data/v2/**/*.json`): ALL numeric parameters, tables, matrices, bounds, curves, weights in strict integer JSON (`parse_strict_integer_json`). Zero gameplay balance tables hardcoded in Rust.
  - Layer 2 (`scripts/v2/**/*.lua`): ALL tunable monthly/command/preview/AI formulas in pure-integer deterministic Lua 5.4.7 (`sc-v2-lua`, zero floats, zero `pairs`, zero `OP_SETUPVAL`). Daily curves baked into `BakedLutBank` at startup / `lua-reload`.
  - Layer 3 (`crates/sc-core/src/v2/`): Pure-integer Rust (`Milli(i64)`, `i64`, `i128`, `u16`/`u32` bp), deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap` / `HashSet`, ZERO `f32`/`f64`).
- **Performance & Concurrency Hard Gates (Apple Silicon M1 Max, `RAYON_NUM_THREADS=5`)**:
  - `DailyLuaCalls == 0` across every ordinary day.
  - Unified `crate::v2::daily_pool` (zero Rayon inside simulation ticks).
  - Bit-exact determinism: `1T == 5T` AND 60-month continuous vs. 30-month save/reload fresh VM bit-exact (`p0_gate` `V2LuaHost ord_p95 <= 1500us`).
  - 100-year (`36,000` days, `7` AI civilizations + `7` AI MegaCorps) wall-clock `<= 95s`, ordinary-day `P95 <= 2.20ms`, monthly `P50 <= 42.0ms`.
  - 400-year (`144,000` days) wall-clock `<= 390s`, ordinary-day `P95 <= 2.50ms`, zero quadratic late-game bloat.
- **Strict Conservation Invariants**:
  - **Double-Entry SFC Ledger**: `Post-Genesis External Money Drift == 0 mCr`, `world.ledger.verify_invariants()` passes after every command and monthly tick.
  - **Natural-Person Conservation**: `Human OriginCohort Drift == 0 persons` across planets, military reserves, embarked ships, and casualties (currently `StrataLedger` tracks 4 skill strata per planet; scale is 200M–10B+ people across 10–60 planets, so per-person agent-based simulation is impossible — must use conserved aggregate/cohort distributions!).
- **Strict Fog-of-War & Anti-Hardcoding Laws**:
  - **Zero Hidden-Truth Leaks**: Like `corp_science`'s `TruthHost`, NO hidden civilizational parameters (`Layer 2` true sensitivities/thresholds) may EVER appear in `SeatView`, previews, diagnostic cards, or AI decision inputs! AI polities must discover their own society through the same empirical research & experimentation mechanics (or public observables) as human players.
  - **Zero Goal-Seeking Hardcoding**: Never special-case named institutions (e.g., `if name == "imperial_resource_consortium"` or `if regime == "theocracy"`). All macro phenomena (consortiums, corporate fraud, military autonomy, brain drain, civilizational divergence across 7 empires, and 4-route Ascension compatibility) MUST emerge from the orthogonal 9-axis components + 3-layer behavioral laws + real stocks/flows/incentives!
- **Co-Evolution & Visual-First UX Contract**:
  - Every command lives in `SeatCommand` (`sc-core`) with exhaustive schema catalog, single `RoomActor` path, live WebSocket `Patch` sync, `sc-cli` parity, and **zero JS gameplay math** (`web/js/` renders strictly from `SeatView` + backend preview endpoints via `morphHtml`).
  - **User's Visual-First Law**: Minimal text, visual diagrams/cards/radar plots/comparison bars, zero developer jargon (`bp` etc.) in player-visible UI, smart automatic defaults for routine choices, secondary knobs folded cleanly inside `<details>`.
  - **Preservation / Coexistence**: Must integrate cleanly with the already-shipped **Royal Council Chamber (`CouncilCharter` — Inner/Outer Court)**, **Unified Residual Equity Registry (`equity_registry.rs`)**, **Ceremonial Wings (Sanctum & Laureates)**, **4-Route Ascension & Deep-Space Wild Crises (`ascension_crisis.rs`)**, and **11-Sector Vic3 Market + 14-Commodity Economy**.

---

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements
1. True **3-layer behavioral truth** (universal invariants + hidden dynamic civilizational trait vector per polity + empirically fitted conditional models with honest uncertainty bands).
2. **5 cross-cutting social sciences** + **multi-school competing experiments** (e.g., 2–4 competing hypotheses funded concurrently, producing multi-dimensional empirical trade-off observations over 1–5 years).
3. **9-component Institutional Blueprint Designer** where basic components are unlocked on Day 0, mounted onto concrete real simulation domains (so every component genuinely alters real money flows, goods flows, screening, audit leakage, risk settlement, or command/authority execution — zero cosmetic tags!).
4. **Institutional Reliability & Failure Modes** (analogous to Duane reliability + failure modes in `corp_science`): low-reliability institutions genuinely malfunction in diagnosable domain-specific ways (fraud/tunneling, adverse talent selection, bureaucratic lag/sycophancy, rent capture) and mature via university methodology research + real operational run-time.
5. **Shared Cultural Bedrock + 5-Age-Band Plasticity + Occupational Self-Selection** with strict natural-person conservation (`OriginCohort Drift == 0`) and `O(planets)` monthly cost.
6. Seamless integration with existing **Royal Council**, **Residual Equity / Capital Compact**, **Ascension & Wild Crises**, **7-Empire AI**, and **save backward-compatibility** (`#[serde(default)]`).
7. Strict compliance with all engine invariants (`DailyLuaCalls == 0`, pure-integer, `BTreeMap`, `1T == 5T`, `<= 95s` 100y, `<= 390s` 400y, zero hidden-truth leak, visual-first low-text UI).

### Explicit Non-Goals
- **NO per-individual micro-agent simulation** (billions of citizens must be modeled via conserved cohort distributions & moments, never per-person structs).
- **NO hardcoded tech tree of named institutions** (e.g. unlocking "Joint-Stock Company" as a magic node); players compose institutions from the 9 orthogonal axes and earn reliability/capabilities organically.
- **NO LLM text generation at runtime** (all experiment findings, failure diagnoses, and emergent institution classifications must be deterministic pure-integer Lua/Rust).
- **NO turning the Lord UI into a 9-dropdown academic spreadsheet** (must preserve visual-first, minimal-text, auto-defaulted UX).
- **NO discarding the already-built Royal Council Chamber, Equity Registry, or Ascension/Crisis hooks** — unify and elevate them rather than maintaining two conflicting parallel society engines forever.

---

## 4. Required Deliverables From Each Designer (Stage 1 Blind Draft)

Produce a concrete, implementation-ready first-principles architectural design covering all 7 required sections (NOTE: The user explicitly requested a **first-class, independent visual UI & interaction design** alongside the engine architecture — visual-first, minimal text, zero jargon, fitting seamlessly inside our consolidated 7-tab Lord sidebar without appending new top-level tabs!):
1. **核心论点与边界裁剪**：最锋利的架构洞见（尤其是如何解决“9 维组合真正驱动真实账本而非伪标签”“隐态社会规律可拟合且不炸性能”“与现有 30 实践/议事厅/飞升的整合裁剪”）+ 明确拒绝做什么以控制复杂度。
2. **整体架构与模块契约**：Mermaid/ASCII 架构图、三层数据/Lua/Rust 边界、数据流与控制流、与现有 `society/`、`vic3_economy`、`military`、`corp_science`、`CouncilCharter`、`equity_registry` 的精确挂载契约、以及 `SeatView` + Preview API 契约。
3. **核心算法、数据结构与正确性不变量**：
   - 3 层行为真值（隐态参数向量、动态缓慢演化方程、严格 `TruthHost` 隔离机制）；
   - 5 学科 + 多学派并行对照实验 + 实证规律拟合与不确定度收束（纯整数公式/数据结构）；
   - 9 维制度组件 → 目标业务域（Domain）编译模型 + **制度运行可靠性（Institutional Reliability）** 演进与具体失灵模式（纯整数公式，杜绝写死特判）；
   - 5 年龄段可塑性 + 共享文化底座 + 职业自选/组织筛选/有限再教育闭环（严格自然人守恒 `OriginCohort Drift == 0` 的纯整数更新方程）；
   - 性能预算拆解（保证 `DailyLuaCalls == 0`、月结增量 `<= 1–2ms/month`、100y `<= 95s`）。
4. **独立视觉优先 UI 与交互架构设计（核心交付项！）**：
   - 必须完整融入现有领主 7 大殿导航（**禁止再往侧边栏硬 append 新 Tab！** 明确说明如何把「主体思想设计器 / 社会科研院 / 制度蓝图台 / 飞升星图」收纳进现有「主体思想」与「皇家议事厅」之中）；
   - 给出清晰的空间布局图（同时适配 `1440px` 宽屏与 `740px` 左右双窗分屏）、核心视觉隐喻（如：文明行为未知迷雾雷达图、多学派竞争实验对照柱状卡、9 维制度积木槽位画布与「理论潜力 vs 制度可靠性 vs 失灵风险」双仪表、5 年龄段代际与职业流向图）、单步操作路径（1–2 次点击发起实验/拼装试点/推广改革，能自动化的全自动，次要参数全折叠）、以及如何做到**零开发者黑话、玩家少看字、一眼看懂**！
5. **关键风险、边界陷阱与逃生舱**：至少 6 个具体失效场景（如 9 维组合爆炸/无效组合、AI 不会设计制度导致 7 国同质化、多学派实验信息泄露隐态真值、年龄段人口迁移守恒漂移、制度失灵导致经济死锁/破产螺旋、玩家认知过载）及精确缓解/回退方案。
6. **待进一步核验的开放问题**：列出 3–5 个最需要重点论证或实测标定的核心不确定项。
7. **MVP 优先的分阶段落地路线与可量化验收指标**：Phase 0 / 1 / 2 / 3 分阶段实施顺序、旧系统平滑迁移/下线策略，以及可量化验收门槛（覆盖涌现测试、热重载、多核一致、100y/400y 性能与双人节奏平衡）。
