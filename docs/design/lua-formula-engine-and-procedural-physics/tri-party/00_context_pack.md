# 00 Context Pack — StarCompany V2 Upgraded Architecture: Full Lua Logic/Formula Engine, Rust Base Operator Kernel & Per-Match Procedural Future Physics Fitting

## 1. Upgraded User Architectural & Game-Design Mandate

Building directly on top of the already-hardened runtime infrastructure (`docs/design/json-data-driven-architecture/tri-party/06_final_design.md`), the user has articulated a much sharper, deeper architectural vision across TWO tightly linked pillars:

### Pillar A — "Values in JSON, ALL Logic & Speculative Formulas in Lua, Rust = Bottom-Layer Operators, High-Perf Tools & Hot-Path Execution"
- **Layer 1 · JSON (`data/v2/` + `mods/*/`)**: Pure declarative values, numeric tables, entity catalogs, prior ranges, physical constants, and localization templates. ZERO formulas, ZERO executable logic.
- **Layer 2 · Lua (`scripts/v2/` + `mods/*/scripts/`)**: **ALL gameplay logic, domain rules, AND speculative/future formulas**!
  - Contemporary known physics (Newtonian kinematics, mass/momentum conservation, heat balance `heat_diss >= heat_gen`, rigid-body CoM/MoI) are known laws of nature.
  - **Everything beyond contemporary human tech** (future fusion/torch propulsion scaling, exotic inertia/gravity-damping keel mechanics, cryo-superconductor power/thermal trade-offs, relativistic railgun vs thermal lance vs shield resonance, bio-swarm metabolism, economic/tax/diplomacy/war-fatigue formulas, R&D discovery & fitting rules, AI decision logic, crisis directors, narrative events) is **speculative extrapolation** that MUST be easy to tweak for fun/balance and fully open to modders in **Lua** — NOT buried inside Rust!
- **Layer 3 · Rust (`crates/sc-v2-data`, `crates/sc-v2-lua`, `crates/sc-core`)**: **Strictly bottom-layer deterministic operators, fast mathematical/graph/fitting tools, conservation infrastructure, and performance-critical hot loops**:
  - Pure-integer fixed-point math operators (`i128` arithmetic, `isqrt`, `pow_bp`, `log2_bp`, rational/polynomial evaluation, **pure-integer statistical regression / spline / hypothesis fitting operators**, deterministic `SplitMix64` RNG).
  - Structural/graph/geometry tools (star-map BFS, Voronoi territory geometry, 3D multi-deck structural shear/CoM/MoI & boarding corridor connectivity).
  - Authoritative conservation & state infrastructure (`Ledger` double-entry SFC `0 mCr`, `OriginCohort` `0 persons`, SQLite persistence/epochs, `SeatView` projection, `ValidatedAction` commits).
  - Performance-critical daily hot execution (e.g., Rayon batch combat/market/boarding execution) — **HOWEVER**, any speculative formula affecting daily hot paths must STILL be authored in Lua and compiled/baked deterministically (e.g., Lua-authored curves baked into Rust pure-integer Lookup Tables `CompiledCurveLUT` or batch-evaluated specs at boot/reload/design/breakthrough time so daily loops stay `O(1)` in Rust while 100% of formulas remain authored in Lua!).

### Pillar B — "Per-Match Procedural Hidden Future Physics & Real Formula Fitting Driving Diverse AI Evolution"
- **Current Limitation (`crates/sc-core/src/v2/corp_science.rs:119-160, 514-529`)**:
  - Currently `init_corp_science` only rolls 3 scalar parameters (`true_sweet_spot_bp`, `true_gain_slope_bp`, `true_instability_knee_bp`) inside ONE fixed hardcoded Rust parabola, and `estimated_law_sweet_spot_bp` merely linearly interpolates `prior -> true_sweet_spot_bp` using a synthetic `fit_precision_bp` counter!
  - Furthermore, the 6 Macro Frontiers (`patent_ecosystem.rs`) follow one deterministic progression where every game has basically the same underlying physical laws and optimal meta.
- **Target Vision**:
  - **Every new game (`map_seed` / `rng_secret`) procedurally synthesizes a DIFFERENT hidden future-physics universe in Lua**:
    - Not merely nudging one constant, but rolling qualitatively different **functional law families, nonlinear regimes, multi-peak resonances / phase cliffs, and cross-domain couplings** across future tech domains (e.g., Magneto-Plasma Propulsion, Fusion/Exotic Power, Cryo-Superconductor Thermal/Shielding, Gravitic Keel / Structural Scaling, Directed-Energy vs Relativistic Kinetic vs Guidance/EW, Bio-Adaptive Metallurgy/Ecology).
    - Example contrast across seeds: Seed A might reward compact high-heat plasma burst ships (strong magnetic-pinch power law, harsh mass penalty), Seed B might exhibit a massive square-cube gravitic keel bonus favoring giant dreadnoughts & boarding titans, Seed C might harbor a hidden second-regime superconducting resonance peak completely invisible to linear extrapolation from low-energy Gen.0 data!
  - **Real Empirical Scientific Fitting (No Fake Interpolation, No Fixed Tech Tree!)**:
    - Civilizations & MegaCorps begin knowing ONLY contemporary physics + Gen.0 low-energy operating data.
    - Through bench tests, prototype sea trials, live combat telemetry, wreckage salvage, industrial espionage, and deep-space blind-box anomalies, each MegaCorp accumulates **private noisy/costly empirical data points** `(operating_vector -> measured_performance, failure_mode)` and uses Rust's pure-integer fitting operators (called from Lua science scripts!) to maintain **its own private candidate hypothesis models, fitted parameters, residual error, and per-regime confidence intervals** (NEVER leaking hidden universe truth `vtruth`!).
    - **Organic AI Diversification**: Different MegaCorps & Civilizations have distinct starting planetary resource endowments (minerals/alloys vs superconductors vs rare gas), distinct risk appetites / epistemic strategies (Conservative Exploiter vs Frontier Explorer vs Salvage/Reverse-Engineer), and distinct early experimental trajectories -> **AI corporations organically diverge onto different physical regimes and ship doctrines within the SAME galaxy, AND across different games the optimal galaxy meta shifts completely!**
    - Still integrates cleanly with **Objective Metric-Based Generations (`Gen.1..Gen.6` via Figure of Merit)** and **Focus-Density Ceilings** (generalists plateau around Gen.3 while focused specialists + production feedback flywheels push to the true physical ceiling of their discovered regime) — AND remains strictly bounded against numeric explosion (`non-titan fp <= 45M, hp <= 140M`)!

---

## 2. Inherited Hard Invariants (Already Closed in `06_final_design.md` — Do NOT Re-Litigate!)

The following runtime foundations are ALREADY settled and MUST be preserved as hard baselines:
1. **Crate Stack**: `sc-v2-data` (pure-integer JSON compiler) -> `sc-v2-lua` (deterministic Lua 5.4 sandbox via `mlua 0.10.5`) -> `sc-core` (with `PolicyHost` trait & `WorldV2` non-defaultable bound handle `Option<Arc<CompiledV2Data>>`). All 312+ tests & `cargo build --release -p sc-core --example two_century_7civ_swarm_bench` run the real 3-layer stack.
2. **100% Pure-Integer Determinism Across Rust, JSON & Lua**:
   - Zero `f32`/`f64` in Rust sim logic, JSON data, or Lua execution (`Function::dump` `Proto` bytecode scanner bans `LUA_VNUMFLT`, `OP_LOADF`, `OP_DIV/DIVK`, `OP_POW/POWK`, `OP_SETUPVAL`; string arithmetic metamethods stripped; `math` whitelisted; `i128` host arithmetic primitives; `CTX:sort_scored` stable tie-breaking; orthogonal per-entity RNG).
   - Zero `HashMap`/`HashSet` in simulation logic; 1-thread vs Rayon multi-thread bit-exact determinism; save/reload fresh-VM bit-exact determinism.
3. **100% Conservation & Isolation**:
   - `0 mCr` External SFC money drift (`Ledger::verify_invariants()`); `0 persons` natural human cohort drift (`OriginCohort`).
   - Lua NEVER mutates `WorldV2` directly; all mutations commit via Rust `ValidatedAction` atomic transactions; AI hooks see strictly Seat-scoped `ScopedFacts` (NEVER competitor private blueprints or hidden cosmic ground-truth laws!).
4. **Persistence, Replay & Performance Redlines**:
   - SQLite `v2_cmd_log` (external commands only, strict `INSERT` + `nonce` idempotency) + `v2_bundle_blobs` (zstd deduplicated) + `v2_room_epochs` + independent `checkpoint_seq` atomic commits.
   - **Performance Budget**: 100-year baseline is `166.74s` (`P50=2.90ms, P95=5.07ms, P99=58.43ms`) on M1 Max. Target 400-year (`144,000`-day) benchmark MUST maintain **daily `P95 <= 12ms`** and **zero per-ship/per-day Lua calls inside tight daily inner loops**.
   - **Single Authoritative Interface**: Zero JS gameplay math in `web/js/`; Web UI & `sc-cli` consume Rust `SeatView` + `/api/v2/catalog`.

---

## 3. Required Deliverables from Each Designer

Design a concrete, implementable, mathematically airtight specification covering ALL 6 sections:
1. **核心论点与“算子 vs 公式 vs 数据”精细边界（Rust / Lua / JSON 升级宪法）**：
   - 明确划清 **当代已知物理 & 高性能基础算子（Rust）** vs **全部业务逻辑与未来推演公式（Lua）** vs **纯静态数值与先验边界（JSON）** 的精确分界；
   - 逐领域回答：**哪些公式在离散/月结边界直接由 Lua 求值？哪些日级高频热路径公式由 Lua 定义并在启动/热重载/科技突破时烘焙为 Rust 纯整数查找表（`BakedCurveLUT` / `BakedMatrix` / 批量算子计划）？**给出具体的 Rust 底层算子库目录（数学算子、回归拟合算子、烘焙表算子、图/几何算子、批处理结算算子）。
2. **每局随机隐藏未来物理宇宙生成器（Procedural Cosmic Physics in Lua）**：
   - 如何用纯整数 `i128` 在 Lua 中表达多种**定性不同**的未来物理定律族（如：幂律高热崖、相变阶跃/超导临界点、双峰暗区谐振、平方立方尺度质变、跨域耦合惩罚/协同），并保证：① 每局世界差异极大且有清晰物理直觉；② 通过硬包络/单调性/归一化不变量保证**绝不生成死局宇宙（无解）或数值爆炸宇宙（突破 `45M FP / 140M HP` 红线）**；③ 完全隐藏于 `WorldV2` 私有宇宙真值（`CosmicLawTruth`），绝不泄露给 `SeatView` 或 AI `ScopedFacts`。
3. **真实科研公式拟合引擎与 AI 多元分化机制（Empirical Fitting + Epistemic AI Divergence）**：
   - 设计纯整数、确定性的**科研观测采样与模型拟合算法**（如何用 Rust 提供的轻量纯整数回归/分段拟合/残差诊断算子 + Lua 拟合策略，把台架试车、海试、实战遥测、战舰残骸、深空盲盒样本转化为每家巨企私有的候选假设模型、拟合曲线、局部置信区间与“异常残差发现未知相区”事件）；
   - 设计 **AI 多元化演化算法**（如何让 7 家巨企与 7 大文明基于不同的资源禀赋、实验历史、置信带探索/利用策略（纯整数 UCB / 信息增益）自然分化出不同科技流派、不同舰船设计与专利贸易生态，而不是千篇一律走同一条最优科技树！）；
   - 设计玩家侧极简直观的交互与可视化契约（`SeatView` 输出拟合曲线、观测散点、置信阴影带、异常点警报与流派推荐，前端零算术、一眼看懂怎么押注研发）。
4. **热路径性能保底架构（Lua 写全部公式如何守住 400 年 `P95 <= 12ms`）**：
   - 精确量化 Lua 烘焙查找表（`BakedCurveLUT`：1D/2D 纯整数分段线性插值表）与离散公式求值的内存占用、烘焙耗时、版本失效触发点（开局/热重载/宇宙法则生效/突破），以及与现有 `FrozenShipSpecs` / Rayon 战斗/市场循环的衔接机制；
   - 说明当 Mod 修改某个 Lua 公式（例如改写装甲穿透公式或聚变推力公式）后，热重载如何原子重烘焙全部受影响 LUT 并保持纪元回放确定性。
5. **关键风险、边界陷阱与逃生舱（>= 6 项）**：
   - 重点覆盖：① 某随机种子宇宙物理定律过于极端导致全银河卡死或失衡；② 整数回归矩阵病态/除零/溢出；③ 烘焙 LUT 分辨率不足错过尖锐相变悬崖或热重载漏重烘；④ AI 探索过度烧光科研预算破产或全部塌缩到同一局部最优峰；⑤ 隐藏真值通过预览接口/错误消息/战报反推侧信道泄露；⑥ 400 年长局每家公司样本数组无限增长拖慢拟合与存盘。
6. **在 `06_final_design.md` 基础上整合后的 MVP 分阶段落地路线与量化验收门禁**：
   - 清晰说明 P0 / P1 / P2 / P3 如何把“Rust 算子库 + Lua 公式烘焙 + 400 年双层动态危机 + 每局随机物理科研拟合与 AI 多元分化”无缝排期落地，每阶段给出硬量化门禁（含**跨种子多样性指标**：不同种子间最优主流武器/船型/前沿分布显著不同，同局内 7 家巨企研发流派赫芬达尔多样性指标达标）。
