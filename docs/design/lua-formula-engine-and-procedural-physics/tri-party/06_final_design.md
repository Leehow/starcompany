# 06 Final Unified Architecture Blueprint — StarCompany V2 全 Lua 公式与逻辑引擎、Rust 底层算子核与每局随机物理科研拟合系统

> **联合会审元数据**（整合底座 [json-data-driven-architecture/06_final_design.md](../../json-data-driven-architecture/tri-party/06_final_design.md) 与本轮升级双盲会审）：
> - **Party A**：`gpt-6.3-astra`（Stage 1 `medium` + Stage 5 `high`）→ [01_draft_astra.md](./01_draft_astra.md) / [05_review_astra.md](./05_review_astra.md)
> - **Party B**：`Gemini Carbon (High)`（独立盲隔离 Stage 1 + Stage 5）→ [01_draft_carbon.md](./01_draft_carbon.md) / [05_review_carbon.md](./05_review_carbon.md)
> - **闭环状态**：两轮四次红队审查提出的 **全部 `BLOCKER`（本轮 Astra B1–B6 + Carbon C-B1..C-B5，连同底座 12 项）与全部 `MAJOR`（本轮 M1–M6 + C-M1..C-M6）已 100% 显式闭环**；所有委员会拼盘膨胀已裁剪。

---

## 1. 最终三层职责宪法（数值在 JSON · 逻辑与未来公式在 Lua · 底层算子与性能核在 Rust）

| 层级 | 载体路径 | 唯一职责 | 绝对红线 |
|---|---|---|---|
| **Layer 1 · JSON** | `data/v2/` + `mods/*/definitions\|patches/` | **100% 纯整数静态数值、目录与边界**：全局规则、AI 权重、实体目录（21+ 兵种、28 初始部件、船壳/模块/异星舰体、资源/建筑/配方、野怪/虫株）、随机宇宙先验值域、LUT 网格声明、反膨胀硬包络、参数化文案模板 | 0 浮点（含 `1.0`/`1e3`）、0 公式/表达式 DSL、0 重复 Rust 默认常数 |
| **Layer 2 · Lua** | `scripts/v2/` + `mods/*/scripts/` | **100% 游戏业务逻辑与未来推演物理公式**：① 每局随机隐藏未来物理宇宙合成与高维定律求值；② 舰船/武器/护盾/超导/龙骨/软饱和推演公式；③ 日级战斗/市场交互曲线定义（经批烘焙进 Rust LUT）；④ 科研假说选型、实验选点、FoM 分代（`Gen.1..Gen.6`）；⑤ 月结宏观政策、7 巨企 × 7 文明战略 AI、400 年双层危机导演与叙事事件 | 0 硬编码平衡常数（全读原生冻结 `DATA` 表）；0 浮点/闭包可变 Upvalue（`Function::dump` 拦截 `LUA_VNUMFLT`、`OP_LOADF`、`OP_DIV/DIVK`、`OP_POW/POWK`、`OP_SETUPVAL`）；0 日循环逐舰 FFI；0 直接改写 `WorldV2` |
| **Layer 3 · Rust** | `crates/sc-v2-data` → `crates/sc-v2-lua` → `crates/sc-core` | **当代已知刚性物理、无状态纯整数基础算子库、守恒账本与热路径执行器**：① 已知刚体与热电守恒（3D CoM/MoI/偏心推力/牛顿软化自引力/三轴剪弯/`heat_diss >= heat_gen`）；② 五大纯整数算子（`ops::math`、`ops::fitting`、`ops::lut`、`ops::geometry`、`ops::batch_sim`）；③ `Ledger`（`0 mCr`）、`OriginCohort`（`0 persons`）、`EpistemicFirewall`、`ValidatedAction`、SQLite 纪元归档与 `SeatView` | 0 科幻推演经验公式硬编码；0 伪插值科技树；0 `f32`/`f64`/`HashMap`/`HashSet` |

---

## 2. 三类正交公式执行契约（彻底解决高维表达 vs 400 年 `P95 <= 12ms` 冲突）

**铁律：同一物理量在全生命周期严格绑定且仅绑定以下三类契约之一，彻底消除“Lua 原函数 vs LUT 近似”双轨偏差，也彻底消灭“强塞高维物理进 2D LUT”的维度阉割（闭环 `B1`, `C-B1`, `C-B2`, `C-m2`）**：

| 执行契约 | 适用领域 | 执行方式与维度支持 | 性能与一致性保证 |
|---|---|---|---|
| **契约 1 · `DiscreteEvaluator`**（高维直接 Lua 求值） | **6 大未来物理域真值采样**（台架/海试/残骸/异象）、**部件认证物理评估**、**科研认知预测与月结策略/AI/危机导演** | 在低频离散或月结边界直接调用 Lua 整数沙箱，**完整支持任意高维非可分离交互** `(x1, x2, scale_bp, material_id, coupled_domains) -> (gain_bp, heat_mod_bp, instability_bp)`！Mod 作者可自由编写“巨舰改变断崖位置”“超导材料移动相变点”等任意逻辑 | 全银河每月 `< 100` 次调用（总计 `< 0.5 ms/月`），日级循环调用数严格为 **0**；无需为高维宇宙物理强行做 2D LUT 烘焙 |
| **契约 2 · `BakedFunction`**（向量化批烘焙低维 LUT） | **日级高频热路径与多甲板高频拖拽预览**：太空战穿甲/护盾谐振/命中/电子战曲线、地面与跳帮兵种克制矩阵、区域市场价格弹性、多甲板表观重力舒适度/噪振曲线 | Lua 公式在启动或热重载时**仅跨 FFI 调用 1 次**返回由 `ops::math` 原语组成的纯整数算子图 `FormulaExprDag`（或整表数组），由 Rust 在原生循环中一次性扫完网格并校验残差（**禁止逐点跨 `mlua` FFI！**）：<br>• `BakedLut1D`：`1025` 点 `i32`（`4 KB`）+ 最多 2 处显式硬阶跃断点（断点两侧分段线性插值，绝不跨断崖抹平），8 条移位指令 `< 3 ns`；<br>• `BakedLut2D`：`129×129` 基础网 + 按中心残差降序分配最多 `255` 块 `4×4` 细分副砖（`u8` `16 KB` 索引表 + 边界顶点线性投影锁死消除 T 型裂缝；**预算耗尽即拒载，禁止静默退回粗表**）；<br>• `BakedMatrix2D`：`128×128` 兵种交互表（`64 KB`） | 全游戏 `BakedLutBank` 仅需烘焙低维战斗/市场/重力表，总内存 **`< 650 KB`** 常驻 L2 缓存；原生 `FormulaExprDag` 批烘焙耗时 **`< 3 ms`**（告别 `mlua` 逐点 `900 ms` 陷阱！）；同版本多房间零开销共享 `Arc<BakedLutBank>`；日循环 **0 Lua 调用** |
| **契约 3 · `FrozenParameters`**（不可变定型资产快照） | **`CertifiedComponentSnapshot`、`FrozenShipSpecs`、`OrderEscrowSnapshot`** | 部件认证/签单/下水瞬间由 `DiscreteEvaluator` + Rust `ship/physics.rs` 一次算出并绑定不可变 `(spec_revision, law_epoch)` | 日级太空战与舰队航行以 `O(1)` 读扁平字段；**热重载绝不原地重算现役舰船或在建订单**（闭环 `B5`, `C-B5`！） |

**VM 隔离与内存瘦身（闭环 `C-B2`, `Carbon CUT-1`, `Astra B6`）**：
- 每房间常驻 **1 个**线程本地 `SeatHost` VM（`mlua 0.10.5` `set_memory_limit(32 MiB)`，加载后原生冻结 `DATA` 表、禁 `pairs` 强制 `spairs`、字节码禁浮点/`OP_SETUPVAL`、月末 `lua.gc_collect()`）；
- `TruthHost` 按需**瞬态实例化**（仅用于新局生成 `CosmicLawTruth`、启动/热重载批烘焙 `BakedLutBank` 及付费 `DiscreteEvaluator` 采样/认证；零共享表/闭包/RNG，执行完毕即可隔离/回收）；`TruthHost` 采样接口仅允许返回严格受限的 **`ObservationOutcome { measured_y, noise_tier, failure_code }`**，严禁输出任何指向隐藏真值的方向提示。

---

## 3. 每局随机隐藏未来物理宇宙生成器（正交三因子 + 零泄露局部归一化）

### 3.1 正交三因子宇宙合成（裁剪分类学拼盘 `Carbon CUT-2`）
每局开局由 `TruthHost` 执行 `scripts/v2/cosmos/generate.lua`，使用严格与热重载隔离的创世种子 `LawSeed = derive(rng_secret, map_seed, cosmos_genesis_id, domain_id, attempt)`（**`lua-reload` 绝不改变 `cosmos_genesis_id` 避免中途洗牌宇宙，闭环 `C-M6`**）为 6 大未来物理域合成物理真值（并建立 4 个旧 `PhysicsDomain` → 6 个新域与 6 条 `TechFrontier` 的清晰映射表，闭环 `B4`）：

1. **4 类正交 2D 局部响应曲面族**：
   - `MONOTONE_SATURATION`（平稳渐近饱和基线）
   - `POWER_CLIFF`（幂律超线性上升 + 窄带磁流体热断崖，失稳率越崖飙升）
   - `PHASE_STEP`（低中能平缓 + 跨过临界场强 $x_c$ 与频率窗后显式相变阶跃，产效跃升、废热骤降）
   - `TWIN_RESONANCE`（中能第一峰 $P_1$ + 相消干涉暗谷 + 高能窄带第二倍频峰 $P_2$）
2. **每域尺度极性 & 材料族坐标扭曲（闭环 `C-B1`, `C-m3`）**：
   - 尺度极性 $\sigma_d \in \{-1, 0, +1\}$（巨舰平方-立方引力阻尼质变 vs 轻型磁箍缩狼群），不仅缩放幅值，还允许偏移高能相变/断崖坐标（让小型台架无法完全替代巨舰海试！）；
   - 保留现有 `MaterialFamily`（4 大材料族与 `materials_monthly_budget` 及 `Grade 1..4` 工艺解锁），每局为各材料族抽取相变偏移 $(\delta_{1,m}, \delta_{2,m})$、减重系数与热应力上限。
3. **全局稀疏无环 `6×6` 跨域耦合 DAG**：
   - 每域最多 2 条入边，按固定拓扑序求值（零同帧递归），每局强制包含 `2–3` 组强协同（`+1_800..+3_600 bp`）与 `2` 组强拮抗（`-2_800..-1_200 bp`），严禁“反应堆功率 ↔ 散热/超导”双负拮抗。

### 3.2 分相区局部正交归一化 + 28 初始部件锚定 + 完整供应链见证探针（闭环 `B4`, `M3`, `M4`, `C-M1`）
1. **实际 28 初始部件锚定带（闭环 `B4`, `C-M1`）**：
   从编译后的实际初始目录（`corp_science.rs:178–440` 全部 **28 个** `Gen.0 Mk.0` 部件）自动抽取锚定见证集，将 28 个 `Mk.0` 基准工作点在 `data/v2/components_gen0.json` 中统一锚定于低能已知区 `[1_800, 3_000] bp`，使低能窗口跨种子偏差 `<= ±3%`。
2. **分相区局部正交归一化（数学证明 0 bit 低能侧信道泄密，闭环 `C-M1`）**：
   **严禁跨全定义域做全局仿射缩放！** 低能已知区（`x1 <= 3_500 bp`）与中能常规峰（`3_500 < x1 <= 6_000 bp`）独立标定在 `Gen.1..Gen.3` 区间；高能隐藏模态 $\Delta f_{\text{high}}$ 严格支撑于 `x1 > 6_000 bp`（在 `x1 <= 6_000 bp` 处恒等于 `0` 且一阶连续接驳），仅缩放 $\Delta f_{\text{high}}$ 使全域峰值按真实 `raw_yield → component_specs → FoM → focus_ceiling → Gen.1..Gen.6` 全链口径命中目标代际（强制至少 2 域真实认证后达到 **`FoM >= 13_150 (Gen.6)`**，闭环 `B4`）。
3. **单域独立重抽 + 完整供应链可达探针（闭环 `M3`, Carbon 盲区 #1）**：
   先按单域独立重抽确保自身热稳定包络达标，再验证从初始资源、预算与可制造设施出发，至少存在 **2 条**热/电/成本闭合且可达 `Gen.5+` 的工程路径（其中至少 **1 条**不依赖稀缺进口原料）；仅对未闭合瓶颈边局部重抽（上限 16 次，否则进安全多峰族），CI 门禁强制 **1,000 种子安全回退率 `<= 0.5%`**。
4. **Lua 软饱和 vs Rust 硬红线（闭环 `M4`）**：
   渐近软饱和平衡曲线全部写在 Lua 中；Rust 仅在最终提交口执行绝对硬上限与分量一致性校验（非泰坦 `FP <= 45M, HP <= 140M`，超限时按比例同步缩减 `kinetic + thermal + missile` 分通道火力，绝不出现总火力截断但分通道越界）。

---

## 4. 稳健纯整数科研拟合与 AI 认知多元分化引擎

### 4.1 原始分层有界样本池（彻底弃用桶质心拟合，闭环 `B2`, `C-B4`, `M5`, `C-m1`）
- **绝不将归并桶质心送入斜率回归！** 每家巨企每个物理域维护上限 **`112` 条完整原始不可变 `Observation`**（7 巨企 × 6 域全银河仅占 `~150 KB`，400 年恒定不膨胀）：
  - `64` 条确定性空间/来源分层原始观测（完整保留 `(x1, x2, scale, mat, u1, u2, y, failure_code, noise_tier)`，保障斜率与 $\mathcal{M}_4$ 尺度/耦合协变量零失真）；
  - `32` 条严格独立未归并原始校准观测环（专门用于计算无 CLT 缩水的真实单次实验 `MAD_raw` 与经验残差不确定带）；
  - `16` 条受保护地标观测（已复测确认的正反常极值、断崖失效点与多尺度海试锚点）；
  - 另配轻量固定网格覆盖计数直方图（仅记录采样覆盖度，不参与斜率回归）。
- **原子采样与反刷样本门禁（闭环 `M5`, `C-m1`, Carbon 盲区 #3）**：
  先校验命令幂等键、权限与去重身份，再原子执行扣费 + 观测入库；敌舰残骸按 `(enemy_blueprint_tech_hash, domain_id)` 封顶累计权重 `15_000 bp` 并附加未知耦合方差；噪声 RNG 按 `DetRng(rng_secret, "v2_sci_sample", (corp_id, domain_id, corp_domain_sample_seq))` 正交派生，彻底隔离跨实体与回放扰动。

### 4.2 `Q30` 高精度 `i128` `LDLᵀ` 求解器与精简统计选模（闭环 `B3`, `C-B3`, `M2`, `C-M5`, 裁剪拼盘）
1. **数学无懈可击的 `ops::fitting` 核心求解器（闭环 `B3`, `C-B3`）**：
   - 进入回归前将样本总权重归一化至固定量纲 `W_norm = 10_000`（真实有效独立样本数 $N_{\text{eff}}$ 独立记录）；特征围绕 `5_000 bp` 中心化且施加相对岭正则 `λ >= 500`；
   - `LDLᵀ` 内部全部提升至 **`Q30`（`1 << 30`）定点 `i128` 运算**（最大中间积 `< 2^{95} << 2^{127}`，舍入扰动 `< 2×10^{-8}`），强制主元下界检查 `D[j] >= D_min`——任一主元跌破下界立即返回 `IllConditioned` 并确定性降阶至低维模型（**严禁把负方差截零冒充高置信度！**）；
   - 杠杆方差严格通过前代解 $L z = \phi(\vec{x})$ 的非负平方和 $u_{\text{lev}} = \sum (z_j^2 / D_j) \ge 0$ 计算（严禁显式求 $A^{-1}$）；将 Astra 构造的 `2×2` 反例矩阵 `[[24020301, 24505000], [24505000, 25000500]]` 列入永久回归单测；
   - `ops::math::pow_bp` 内部走 `log2_q24 -> mul_q24 -> exp2_q24` 最后一步四舍五入回 `bp`（禁止串联已截断的 `bp` 函数）。
2. **精简且统计诚实的分级解锁与反常确认（闭环 `M2`, `C-M5`, 裁剪拼盘）**：
   - **分级解锁防冷启动过拟合**：独立样本 `< 4` 锁定零阶常偏置 $\mathcal{M}_0$；`>= 4` 解锁 $\mathcal{M}_1$（二次曲面）与 $\mathcal{M}_2$（已观测 $x_1$ 的 10 分位中点折点扫描）；仅当空间邻域（半径 `<= 600 bp`）内 `>= 2` 个独立校准环样本超 `+2.8 × max(MAD_raw, 150 bp)` 登记反常簇后，才解锁 $\mathcal{M}_3$（最多 `3 簇 × 2 脉宽 = 6` 次 `LDLᵀ`）；仅当拥有 `>= 2` 种不同尺度/耦合海试后才解锁 $\mathcal{M}_4$（全银河 7 企 × 6 域月结拟合总计 **`< 1.0 ms`**）；
   - **搜索自由度修正评分 + 1 次独立复测确认**：选模计入非线性搜索自由度 $p_{\text{eff}}$，且必须经过异常登记后的 **1 次独立靶向复测**在新模型下预测误差优于旧模型，才允许切换主导模型；
   - **诚实标签**：UI 展示 **经验预测不确定带（Empirical Uncertainty Band）**（不虚标形式化“90% Conformal 覆盖率”），样本支撑不足或远离观测凸包的外推区显式标记 **`Unknown`**，绝不跨未知区或断崖强连折线（`m2`）。

### 4.3 彻底根除隐秘真值泄露 + 存活折算 AI 多元演化（闭环 `B6`, `C-M2`, `C-M4`, `M6`）
1. **彻底清扫旧源码泄密点（闭环 `B6`, `C-M2`）**：
   不仅删除 `estimated_law_sweet_spot_bp`（`corp_science.rs:514`），同步彻底移除 `compute_law_yield_bp(false)`（`570–575`）对 `true_gain_slope_bp` 的读取与 `1758–1782` 中泄漏 70% 真值峰差与 `safe_true` 的调参建议！`CertifyComponent` 必须要求邻域（`<= 250 bp`）已有付费实测覆盖（或捆绑实体原型试车/海试费用与工期），未海试蓝图在 `SeatView` 仅显示 `[拟合预估 ± 不确定带]`。
2. **存活折算采集评分防悬崖死循环（闭环 `C-M4`）**：
   失败点独立驱动失效率模型 $\hat{p}_{\text{fail}}(\vec{x})$；AI 采集评分按**存活折算期望有效产出**计算，并对探索带宽奖励乘以可行门控 `max(0, 10_000 - 4/3 * p_fail_lower)`（失稳下界超 75% 时探索奖励归零），辅以现金安全垫硬约束与单月科研损毁上限，防激进 AI 无限炸船破产。
3. **热重载资产冻结边界（闭环 `B5`, `C-B5`）**：
   认证快照、在建订单（`OrderEscrowSnapshot`）与已服役舰船绑定不可变 `(spec_revision, law_epoch)`；新 Lua 舰船/物理公式仅作用于**新设计蓝图与主动返港改装**，绝不追溯改坏正在打仗或满载 `OriginCohort` 人口的存量舰船！日级战斗/市场交互规则通过 `combat_epoch` 原子生效。
4. **`SeatView.science` 与 `sc-cli` 决策 100% 同构（闭环 Carbon 盲区 #2, `m2`）**：
   `SeatView.science` 显式输出固定切片工况 `(x2, material, scale, coupling)`、分相区投影折线（断崖两侧与 `Unknown` 区间显式断开）、实测散点与反常簇；`sc-cli state` 同构渲染文本区间表与推荐三档探针坐标；`SeatCommand::ScheduleScienceProbe` 完整纳入 `schema_catalog()` 穷尽单测。

---

## 5. 本轮红队审查闭环矩阵（100% 闭合）

| 缺陷 ID | 来源 | 严重度 | 闭环措施 |
|---|---|---|---|
| **B1 / C-B1** | Astra + Carbon | BLOCKER | 确立 `DiscreteEvaluator`（高维物理直接跑 Lua，支持 3 通道与任意尺度/材质移崖）vs `BakedFunction`（仅低维日级战斗/市场/重力表）vs `FrozenParameters` 三类正交契约（§2） |
| **C-B2** | Carbon | BLOCKER | 严禁逐点跨 `mlua` FFI 烘焙！Lua 返回 `FormulaExprDag` 算子图或整表数组由 Rust 原生批烘焙（`< 3 ms`）；`TruthHost` 改为瞬态按需实例，每房仅常驻 1 个 `SeatHost` VM（§2） |
| **B2 / C-B4** | Astra + Carbon | BLOCKER | 彻底弃用桶质心拟合！改为 `112` 槽完整原始不可变观测池（`64` 分层原始 + `32` 未归并校准环 + `16` 受保护地标），桶直方图仅作覆盖度计数（§4.1） |
| **B3 / C-B3** | Astra + Carbon | BLOCKER | 权重归一化 `W_norm=10_000` + `Q30` 定点 `i128` `LDLᵀ` + 主元下界检查/降阶回退 `IllConditioned` + 前代平方和求非负 $u_{\text{lev}}$ + 永久回归必测 `[[24020301,24505000],[24505000,25000500]]` + `pow_bp` 内部 `Q24` 直通（§4.2） |
| **B4 / C-M1** | Astra + Carbon | BLOCKER/MAJOR | 从实际 **28 个**初始部件自动生成低能锚定见证集（`[1_800, 3_000] bp`）；废除全局仿射缩放改为**分相区局部正交归一化**（高能模态 `x1 <= 6_000` 恒 `0`），并按完整 `FoM` 链校验 ≥2 域真实达 `Gen.6 (13_150)`；建立旧 4 域→新 6 域映射（§3.2） |
| **B5 / C-B5** | Astra + Carbon | BLOCKER | 认证快照、在建订单与在役舰严格绑定不可变 `(spec_revision, law_epoch)`，热重载仅对新蓝图与主动改装生效，绝不追溯破坏在役 `OriginCohort` / `Ledger` / 电力热平衡（§4.3） |
| **B6 / C-M2** | Astra + Carbon | BLOCKER/MAJOR | 清除 `corp_science.rs:514,570-575,1758-1782` 全部隐秘真值读取；`TruthHost` 仅返 `ObservationOutcome`；`CertifyComponent` 要求邻域实测覆盖且未海试仅展示拟合预估（§4.3） |
| **M1 / C-M3** | Astra + Carbon | MAJOR | `BakedLut1D` 原生支持显式硬断点；`BakedLut2D` 副砖上限提至 `255`（`16 KB` `u8` 索引、按残差降序分配、边界投影消除 T 型裂缝），预算耗尽即拒载（§2） |
| **M2 / C-M5 / CUT** | Astra + Carbon | MAJOR | 裁剪时间切分与冗余统计；按样本量分级解锁 $\mathcal{M}_0..\mathcal{M}_4$，稀疏事件触发 $\mathcal{M}_3$（最多 6 次 `LDLᵀ`），搜索自由度修正评分 + 1 次独立复测确认，UI 诚实标“经验预测带/`Unknown`”（§4.2） |
| **M3 / Blind #1** | Astra + Carbon | MAJOR | 单域独立重抽 + 完整初始资源/预算/制造可达路径探针（含 ≥1 条无进口保底路）+ 1,000 种子回退安全宇宙率 `<= 0.5%` 门禁（§3.2） |
| **M4** | Astra | MAJOR | 软饱和平衡曲线归 Lua，Rust 仅做最终硬红线校验与分通道火力等比一致性保护（§3.2） |
| **M5 / C-m1** | Astra + Carbon | MAJOR/MINOR | 原子幂等去重+扣费+采样；残骸按 `(enemy_blueprint_tech_hash, domain)` 封顶权重 `15_000 bp` + 未知耦合方差；样本噪声 RNG 正交派生（§4.1） |
| **M6** | Astra | MAJOR | 多样性门禁同时度量真实研发支出、已交付吨位与实战武器构成，加入随机/固定科技树/无探索三组基线对照 + 双因果实验（§6） |
| **C-M4** | Carbon | MAJOR | AI 采集使用存活折算期望产出 + 失稳率门控截断悬崖探索死循环（§4.3） |
| **C-M6** | Carbon | MAJOR | `LawSeed` 绑定不可变创世 `cosmos_genesis_id`，彻底与热重载 `script_bundle_epoch` 解耦（§3.1） |
| **m1–m2 / C-m2–m4** | Astra + Carbon | MINOR | 显式切片工况与断崖断开投影、多甲板重力曲线进 `BakedLutBank`、完整保留 `MaterialFamily` 双预算迁移、沙箱全面移除原生 `pairs`（§2–§4） |

---

## 6. 最终整合实施路线（MVP 垂直切片，兼顾最快可玩验证与零返工）

从干净基线 `main@8b765ad` 启动（先清理回退本地 5 个未提交临时硬编码文件，保留其中纯整数银河综合实力公式思路），按以下 4 个可独立编译、独立验收的垂直切片推进：

| 切片 | 核心交付范围 | 硬性量化验收门禁 |
|---|---|---|
| **P0 · 三层底座 + 纯整数算子库 + 首个 Lua 批烘焙闭环** | 落地 `sc-v2-data` + `sc-v2-lua`（字节码禁浮点/`OP_SETUPVAL` + `set_memory_limit` + 原生冻结 `DATA` + `spairs`）+ `ops::math`（`Q24` `pow_bp` 等）+ `ops::lut`（`FormulaExprDag` 批烘焙）；迁出 `v2_rules`/`v2_ai`/`v2_events` 并修复外部/内部序号拆分与 SQLite `v2_bundle_blobs`/`v2_room_epochs`/`checkpoint_seq`；迁移首批 2 条日级战斗/市场曲线至 Lua→`BakedLutBank` | ① 312+ 存量单测 100% 全绿 + 恶意浮点/Upvalue/死循环测试 100% 拦截；<br>② 百万组 `ops::math` 整数对照零溢出；实测冷烘焙耗时、三组基线（纯 Rust / 空宿主 / 真实 Lua）普通日 P95 与月结耗时；<br>③ 60 月连跑 vs 30 月存读档换新 VM 哈希 100% 全等 |
| **P1 · 400 年双层动态危机原生落地** | `wild_factions.json`、`void_swarm.json`、`swarm_strains.json`、`ground_units.json`（21 兵种 + 键名 `batch_bom`）+ Lua 原生实现 `swarm_director.lua`（50–100 年复发、5 株系变异、15% 基因基线、动态银河综合实力缩放）与 `wild_director.lua`（四大野怪轮番队列、25–40 年深空复归、织星姊妹方舟守恒）+ Rust `ValidatedAction` 与吞噬星 360 月复苏 | ① **`two_century_7civ_swarm_bench 400 45`（144,000 天）全绿**：`0 mCr`、`0 persons`、织星魂石守恒、多轮虫潮与四大野怪轮番复归；<br>② 400 年日级 `P95 <= 12ms`、日内 Lua 调用 = 0；<br>③ 20 行示例 Mod 免重编改周期/倍率/兵种验证通过 |
| **P2 · 随机隐藏物理宇宙 + 真实科研拟合 + 7 巨企认知 AI 原子闭环** | **同阶段原子交付（杜绝 AI 脑死亡空窗）**：瞬态 `TruthHost` 宇宙生成器（4 曲面 × 尺度极性 × 6×6 DAG + 28 初始部件锚定 + 分相区局部归一化 + 资源可达探针）+ `ops::fitting`（`Q30` `LDLᵀ` 含 `2×2` 反例单测 + 112 槽原始池 + 独立复测确认）+ 清除 `corp_science.rs` 全部真值泄露点 + `ScheduleScienceProbe` 四步同构（`SeatView` + `sc-cli` + `web/js/`）+ `corp_science_ai.lua`（存活折算 UCB + 禀赋 + 专利排斥 + 专注天花板） | ① **1,000 种子鲁棒性**：死局率 `0%`、安全宇宙回退率 `<= 0.5%`、非泰坦越界 `0%`、至少 2 域真实认证达 `Gen.6`；<br>② **零泄露**：高能变异平行世界固定观测后 `SeatView`/`*.preview` 字节 100% 全等；<br>③ **双因果 + 多样性门禁**：固定地图换宇宙→最优配装显著改变；固定宇宙换实验历史→企业投资分化；32 种子 × 150 年真实研发支出/交付吨位/实战武器 `HHI <= 0.35`（`>=75%` 局）、无单一武器/吨位霸权 `>55%`、跨种子 $L_1 \ge 0.42$，优于随机/固定树/无探索三基线 |
| **P3 · 全域战略 AI、舰船/经济目录与远航/盲盒/叛乱逐域收口** | 按单域独立小 PR 迁入 JSON+Lua（迁完即删旧 Rust，绝不留双轨开关）：`vassal_governor` → `ship_pitch/peacetime` → `corp/sovereign AI`（保留 `ai.rs:3588-3622` 仲裁）→ `voyagers/blind_box/rebellion` + `UnitBitSet([u64; 2])` 开放新兵种 + 导出 `schemas/v2/`、`scripts/v2/types.lua`、`docs/MODDING_GUIDE.md` 与 2 个示例 Mod | 全仓业务硬编码平衡表与推演公式归零；100 次交替热重载+故障注入纪元回放一致；1T/MT 与 400 年全栈压测 + `ego-browser` 实机验收全绿 |
