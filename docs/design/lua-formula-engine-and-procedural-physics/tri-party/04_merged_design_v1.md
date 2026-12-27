# 04 Merged Design v1 — 全 Lua 推演公式引擎、Rust 底层算子库与每局随机未来物理科研拟合系统

> **来源归属**：由中立协调者基于 `06_final_design.md` 已闭环基建，综合 **Party A（`gpt-6.3-astra`）** [01_draft_astra.md](./01_draft_astra.md) 与 **Party B（`Gemini Carbon High`）** [01_draft_carbon.md](./01_draft_carbon.md) 的独立盲稿形成。所有关键分歧已收敛为单一自洽架构，并将剩余高风险数学与工程边界显式提交 Stage 5 双盲红队审查（`gpt-6.3-astra high` + `Gemini Carbon High`）。

---

## 1. 跨模型对比矩阵（收敛与互补裁决）

| 设计维度 | Party A (`gpt-6.3-astra`) | Party B (`Gemini Carbon High`) | 综合方案 v1 裁决与归属 |
|---|---|---|---|
| **三层公式所有权** | JSON=常量/量纲/先验/目录；Lua=全部定律生成、未来公式、拟合策略与游戏决策；Rust=当代经典物理、算子、批执行与守恒 | 同左，进一步给出 `ops::math / ops::fitting / ops::lut / ops::geometry / ops::batch_sim` 五大 Rust 纯整数算子模块精确签名 | **完全收敛**：吸收 Party B 五大 Rust 算子目录 + Party A 对 `ship/physics.rs` 的精确二次拆分（CoM/MoI/牛顿自引力/剪切留 Rust，重力舒适度/效率惩罚/特殊龙骨减载/舰级收益迁 Lua） |
| **热路径与烘焙表权威语义** | **提出关键原则：烘焙后的离散表即该纪元唯一权威物理语义**（实验/实战/认证共用，消灭双轨误差）；1D `257` 点 + 2D `65×65` + 显式相变分区 | 1D `1025` 点（`<10 bp` 步长、8 指令零除法移位插值 `<3 ns`）+ 2D `129×129` + 二阶差分 `4×4` 高曲率子砖自适应加密（`<1 MiB` L2 驻留，冷烘 `~25ms`） | **双强融合**：采纳 Party A“**烘焙表即权威语义**”铁律 + 显式硬阶跃临界点分区；叠加 Party B 的 `1025` 点无除法 `O(1)` 1D LUT 与高曲率子砖加密机制 |
| **隐藏宇宙物理定律族** | 5 类形态（磁约束热崖、超导相变阶跃、双峰暗谷谐振、尺度竞争、稀疏无环跨域耦合），探针舰队校验（最多重抽 16 次→安全宇宙族） | 同为 5 类形态，提出 `Gen.0` 平滑混合锚定带（`±3%`）+ 构造性仿射重标定（强制每域稳定峰入 `[23_500, 31_500] bp` 且 ≥2 域达 `Gen.6`）+ 非泰坦 `45M/140M` 渐近软饱和 | **双强融合**：采用 5 类纯整数 `i128` 形态族 + 无环跨域耦合 + `Gen.0` 连续锚定 + 构造性仿射重标定 + 见证探针舰队校验（上限 16 次→安全宇宙族） |
| **真值物理隔离** | **`TruthHost` vs `SeatHost` 双独立 VM 物理隔离**（不共享任何 Table/闭包/RNG/缓存） | **类型级 `EpistemicFirewall`**（`SeatView` / `ScopedFacts` / `*.preview` 签名物理隔绝 `&CosmicLawTruth`）+ “认知指导设计，真值铸造实体”双轨制 + 平行世界字节全等零泄露门禁 | **双强融合**：同时启用 `TruthHost` / `SeatHost` 双 VM 隔离 + Rust 类型级防火墙 + 平行世界零泄露回归门禁 |
| **纯整数科研拟合与置信带** | 1D 加权局部回归 + 2D 按第二轴分箱 + 时间划分训练/选模/校准集 + 90% 经验残差分位数预测带（`<20` 样本标“未知”）+ 连续 3 次同号超带触发反常复测 | 中心化先验残差 `i128` `LDLᵀ` 岭回归（$p \le 8, \lambda \ge 500\text{ bp}$ 恒正定零奇异）覆盖 4 类候选模型 + 纯整数 BIC 择优 + 杠杆率 90% CI + MAD 反常簇检测 | **融合（提交红队重点压测 O2）**：以 Party B 的中心化 `i128` `LDLᵀ` 岭回归（$p \le 8, \lambda \ge 500$）+ 4 类假说 BIC 择优为内核，叠加 Party A 的**外推诚实保护与经验分位数校准**（预测带取 `max(杠杆CI, 经验残差分位带)`，局部支撑不足显“未知”）+ 连续/双点独立超带反常确认 |
| **400 年样本有界化** | 每企业每域 `256` 条分层保留 + 旧数据固定分箱统计 | 每企业每域硬上限 `64` 槽（`40` 分层充分统计桶 + `24` 受保护反常/断崖/海试地标槽，7 巨企恒定 `<85 KB`） | **融合**：采用 `96` 槽上限（`64` 分层充分统计桶 + `32` 受保护地标槽，去重 `provenance` 防重复转载），7 巨企 6 域总占 `<130 KB`，400 年拟合耗时恒定 `<1.5 ms` |
| **AI 多元化与验收门禁** | 统一 `mCr` 期望收益+预测带宽+未覆盖相区价值-失败损失-影子成本；**双因果验收**（固定地图换宇宙 + 固定宇宙换实验历史）+ 64 种子 HHI `<=0.40` | 原料禀赋价格折算 + 异质 UCB 人格 + 公开专利拥挤排斥 + 专注度天花板 + 7 文明海军动态克制标书；32 种子跨宇宙武器/吨位霸权 `<=55%`、$L_1 \ge 0.42$、同局 HHI `<=0.30` | **双强融合**：全量吸收四重对称破缺机制 + 现金运营储备硬约束 + **双因果验收 + 跨种子霸权/HHI 量化门禁** |

---

## 2. 升级后的三层“算子 / 公式 / 数据”精细架构

### 2.1 三层职责升级宪法（继承 `06_final_design.md` 底座）

1. **Layer 1 · JSON（`data/v2/` + `mods/*/definitions|patches/`）**：
   纯静态整数常量、实体目录（兵种/资源/建筑/船壳/模块/异星舰体/野怪/虫株）、当代 `Gen.0` 锚点、随机物理定律先验值域 `[min_bp, max_bp]`、LUT 网格声明、反膨胀硬包络（非泰坦 `45M FP / 140M HP`）、AI 认知人格先验权重、本地化参数模板。**0 公式、0 浮点、0 表达式 DSL**。
2. **Layer 2 · Lua（`scripts/v2/` + `mods/*/scripts/`）**：
   **全部业务逻辑与全部未来推演公式的唯一权威源**：
   - 宇宙物理生成器与 5 类未来定律求值公式（`scripts/v2/cosmos/*.lua`、`scripts/v2/laws/*.lua`）；
   - 未来舰船部件效能、重力舒适度/效率修正、特殊龙骨减载与舰级经济收益公式（`scripts/v2/laws/ship_spec.lua`）；
   - 日级热循环所用动态交互公式定义（太空战穿甲/护盾谐振/命中/电子战、地面/跳帮克制、市场弹性 `scripts/v2/formulas/*.lua`）——**由 Lua 编写，在加载/热重载/纪元变化时烘焙进 Rust 纯整数 LUT**；
   - 科研假说选择、实验选点、代际 FoM 评定（`scripts/v2/science/*.lua`）；
   - 全部月结宏观规则公式（税率拉弗、厌战、议会叛乱、平时双用、专利定价）、7 巨企 × 7 文明战略 AI、400 年双层危机导演与叙事事件。
3. **Layer 3 · Rust（`crates/sc-v2-data` → `crates/sc-v2-lua` → `crates/sc-core`）**：
   - **当代已知刚性物理**：牛顿运动学与质量比骨架、三维刚体质心 CoM / 转动惯量 MoI / 偏心推力力矩 / 软化牛顿自引力与潮汐梯度（`nm/s²`）/ 三轴截面剪弯积分、热力学与电力稳态守恒约束（`heat_diss >= heat_gen`、`power_gen >= power_draw`）；
   - **五大无状态纯整数基础算子库**：
     - `ops::math`：`mul_bp`, `mul_div_round`, `isqrt_i128`, `icbrt_i128`, `log2_bp`, `exp2_bp`, `pow_bp`（CLZ + 4 阶极小极大整数 Horner，跨平台误差 `<= 1 bp`）, `horner_poly_bp`, `pade_rational_bp`, `sigmoid_alg_bp`, `lorentzian_1d_bp`, `lorentzian_2d_bp`, `soft_cap_bp`；
     - `ops::fitting`：中心化先验残差 `i128` `LDLᵀ` 岭回归（$p \le 8$）、候选折点扫描器、纯整数 BIC 评比器、杠杆率+经验残差分位数校准预测带、稳健 MAD 反常簇检测器；
     - `ops::lut`：带显式相变分区与高曲率 `4×4` 子砖加密的 `BakedLut1D` / `BakedLut2D` / `BakedMatrix2D` 烘焙器与 `O(1)` 无除法求值器；
     - `ops::geometry`：三维甲板拓扑/跳帮连通、星图 BFS、纯整数 Voronoi；
     - `ops::batch_sim`：Rayon 并行日级太空战、地面战、三维跳帮与 SFC 市场出清执行器（只读 `Arc<BakedUniverse>` + `FrozenShipSpecs`，**日循环 0 Lua 调用**）；
   - **守恒与隔离基础设施**：`Ledger`（`0 mCr`）、`OriginCohort`（`0 persons`）、`TruthHost` vs `SeatHost` 双 VM 物理隔离 + `EpistemicFirewall`、`ValidatedAction` 原子提交、`v2_bundle_blobs` + `v2_room_epochs` + `checkpoint_seq`、`SeatView` 投影。

### 2.2 双 VM 物理隔离与三通道公式求值流

```text
                       data/v2/*.json + mods (CompiledV2Data)
                                        │
            ┌───────────────────────────┴───────────────────────────┐
            ▼                                                       ▼
  [VM-1: TruthHost (特权物理沙箱)]                         [VM-2: SeatHost (隔离认知/策略沙箱)]
  • 仅加载 cosmos/ + laws/ + formulas/                     • 仅加载 science/ + ai/ + directors/ + narrative/
  • 独占读取 WorldV2::cosmic_truth                         • 编译期签名物理隔绝 CosmicLawTruth！
  • 独立 RNG 流、零共享 Table/闭包/缓存                     • 按 Seat 投影只读 ScopedFacts + PrivateScienceBook
            │                                                       │
            ├── 开局/热重载 → 烘焙 Arc<BakedUniverse>               ├── 预览/月度拟合 → ops::fitting (无真值!)
            │   (物理域 2D LUT + 战斗/市场 1D/2D LUT + 矩阵)        ├── 月度科研/AI/危机 → PolicyProposal
            ├── 部件认证/实验采样 → 查同一 BakedUniverse 权威表     └── 玩家交互 → SeatView.science 33点曲线与置信带
            │   → 冻结 FrozenShipSpecs / 返回含噪实测样本                     │
            └───────────────────────────┬───────────────────────────┘
                                        ▼
                       Rust ValidatedAction 原子提交 & Rayon 日级批执行
                       (日级 0 Lua · 查 BakedUniverse LUT < 4ns · SFC 0 mCr)
```

---

## 3. 每局随机隐藏未来物理宇宙与权威烘焙语义

### 3.1 六大未来物理域与五大定性定律形态族

每局新游戏由 `TruthHost` 执行 `scripts/v2/cosmos/generate.lua`，以 `LawSeed = derive(rng_secret, map_seed, universe_epoch, domain_id, attempt)` 为 6 大未来域（`magneto_plasma_propulsion`、`exotic_fusion_power`、`cryo_superconductor_field`、`gravitic_keel_metamaterials`、`relativistic_weapon_energetics`、`bio_adaptive_cybernetics`）独立抽取形态族、参数及**稀疏无环 6×6 跨域耦合图**（每域最多 2 条入边，读取同帧基础输出，禁止递归循环）：

1. **`LAW_POWER_CLIFF`（幂律高热断崖）**：中低能区按 `pow_bp(x1, α)` 超线性飙升，越过隐藏磁约束临界崖 $x_{\text{cliff}}$（宽度 `180–380 bp`）后经 `sigmoid_alg_bp` 陡然崩塌且失稳率飙升。
2. **`LAW_PHASE_STEP`（超导临界相变阶跃）**：临界点 $x_c$ 以下斜率平缓看似平庸，跨过临界场强 $x_c$ 且频率 $x_2$ 命中窄窗后发生显式相变跃升（`+55%..+95%` 产出、`-35%` 废热）。
3. **`LAW_TWIN_RESONANCE`（双峰暗谷谐振）**：在 `Gen.3` 区间存在温和易达的第一峰 $P_1$，中段存在相消干涉低效暗谷，暗谷彼岸高能区隐藏高 Q 值窄带第二倍频峰 $P_2$（直达 `Gen.6`）。
4. **`LAW_SCALE_REGIME`（平方-立方尺度极性）**：每局抽取宏观尺度极性 $\sigma \in \{-1, +1\}$（巨舰引力阻尼质变宇宙 vs 轻型磁箍缩狼群宇宙），基于 `icbrt_norm_bp(scale_bp)` 调制不同船壳吨位性价比。
5. **`LAW_CROSS_COUPLED`（跨域协同/拮抗张量）**：每局固定配置 `2–3` 组强协同（`+1_800..+3_600 bp`）与 `2` 组强拮抗（`-2_800..-1_200 bp`），经 `soft_cap_bp` 限制合增益 `<= +45%`。

### 3.2 三重防死局 / 防爆炸硬包络
1. **`Gen.0` 已知物理锚定带**：在低能工作区 $x_1 \in [1\_500, 3\_200]\text{ bp}$，经平滑混合权重强制 15 个初始 `Mk.0` 部件跨种子偏差 `<= ±3%`，保障开局 100% 可运转；
2. **构造性仿射重标定 + 探针舰队见证验证**：在粗网格扫描热稳定工作点（失稳率 `<= 2_200 bp` 且稳定邻域半径 `>= 350 bp`），仿射重标定至目标天花板 $T_d^* \in [23\_500, 31\_500]\text{ bp}$（强制至少 2 域达 `Gen.6` 且禁止反应堆↔散热同时负耦合）；再用固定探针舰队验证至少 2 条热/电/成本闭合且达 `Gen.5+` 的可行路线——未通过自动递增 `attempt` 重抽（最多 16 次，耗尽则回退至已验证安全多峰宇宙族并记录告警）；
3. **非泰坦反膨胀硬红线**：在 Rust `ship/physics.rs` 生成 `FrozenShipSpecs` 收口处施加渐近软饱和（85% 处进入有理饱和），数学保证任何非泰坦船壳严格满足 **`FP <= 45M, HP <= 140M`**。

### 3.3 权威烘焙查找表（`Arc<BakedUniverse>`）——消除双轨误差 + 守住 400 年 `P95 <= 12ms`

- **核心语义铁律（吸收 Party A）**：**一旦烘焙完成，`BakedUniverse` 离散表即为该纪元的唯一权威物理语义**——台架实验采样、原型海试、部件认证 `FrozenShipSpecs`、以及日级太空战/地面战/市场循环全部查询**同一份不可变 `Arc<BakedUniverse>`**，彻底消灭“Lua 真值与日级 LUT 近似不一致”的双轨偏差！
- **分辨率与硬阶跃保真（双强融合）**：
  - **`BakedLut1D`**：`1025` 点 `i32`（`4.0 KB`，步长 `< 10 bp`）+ 可选最多 2 个显式硬阶跃断点（断点两侧分段插值，**绝不跨相变断崖线性抹平**），8 条整数移位指令零除法求值（`< 3 ns`）；
  - **`BakedLut2D`**：`129×129` `i32` 基础网格（`66.6 KB`）+ 烘焙期残差超 `15 bp` 的高曲率单元自动分配紧凑 `4×4` 细分副砖（最多 64 砖，`+6.4 KB`，局部步长 `19.5 bp`），兼顾尖锐谐振峰与相变断崖；
  - **总内存与冷烘焙预算**：全宇宙 6 物理域 2D LUT + 24 条战斗/市场 1D LUT + 6 张动态 2D 交互表 + `128×128` 兵种矩阵合计 **`~1.1–1.3 MiB`**（稳居 CPU L2 缓存，最热战斗子集 `< 300 KB`），单次全量冷烘焙目标 **`<= 40 ms`**，并按 `blake3(data_hash || lua_hash || cosmic_truth_hash)` 内容寻址缓存复用。
- **日级零 Lua 与热重载原子重烘**：
  - 每月第 1~29 天（96.67% 日子）严格 **0 Lua 调用**；
  - 修改 Lua 公式热重载时，在后台临时 `TruthHost` 完整重烘焙新一代 `Arc<BakedUniverse>` 并跑完包络/单调性/中点误差门禁，于完整日边界在单 SQLite 事务中写入新 `v2_room_epochs` + `v2_bundle_blobs` + `checkpoint_seq`，原子替换 `world.lut_bank` 并按确定性 `BTreeMap` 顺序重定型存量 `FrozenShipSpecs` 后广播 `SeatView`。

---

## 4. 真实纯整数科研拟合与 AI 认知多元分化引擎

### 4.1 观测样本、去重与 400 年有界归并池
- **五大采样渠道**：台架试车（`BenchTest`, 自由 `(x1, x2)` 但固定小尺度无耦合）、原型海试（`SeaTrial`, 高权重锁定尺度与跨域耦合）、实战遥测（`CombatTelemetry`, 军工实战飞轮零预算）、残骸逆向（`WreckSalvage`, 跨越暗谷线索）、深空盲盒异象（`BlindBoxAnomaly`, 高能区黑天鹅线索）。
- **严格采样次序**：先冻结实验工况并由 Rust `Ledger` 扣费 → `TruthHost` 查 `BakedUniverse` 权威值并叠加独立事件 RNG 有界整数噪声 → 按 `provenance` 去重写入企业私有 `PrivateScienceBook`；**缺失/失稳失败样本进入独立失效率模型，绝不填零污染收益回归**。
- **400 年有界样本池（每企业每域上限 `96` 槽）**：`64` 个 `(x1, x2)` 分层充分统计量桶（同桶加权合并 `(w_sum, y_bar, internal_rss)`）+ `32` 个受保护地标槽（专存高能极值、反常正残差簇、热崖失效点与多尺度海试锚点）。7 巨企 × 6 域全银河样本内存与快照增量恒定 `< 130 KB`，400 年不退化！

### 4.2 纯整数多假设竞争拟合（`ops::fitting`）
1. **中心化先验残差 `i128` `LDLᵀ` 岭回归（零奇异、零溢出）**：
   以 `5_000 bp` 中心化坐标、相对 `Gen.0` 先验残差 $\Delta y_i$ 拟合 4 类候选假说（$\mathcal{M}_1$ 中心化二次曲面 $p=6$、$\mathcal{M}_2$ 分段折点/阶跃扫描 $p=5$、$\mathcal{M}_3$ 双峰洛伦兹谐振 $p=6$、$\mathcal{M}_4$ 尺度与跨域耦合扩展 $p=8$）；对角正则项 $\lambda_a \ge 500\text{ bp}$ 保证正规矩阵 $A \succeq 500 I_p \succ 0$ 永不奇异，最大 `i128` 中间积 $\le 10^{22} \ll 1.7 \times 10^{38}$，单次 $8 \times 8$ 分解 `< 4 µs`。
2. **纯整数 BIC 假说择优 + 诚实外推置信带**：
   - 使用纯整数 BIC（`WRSS + p·λ_bic·s0²·log2_bp(N)`）平衡欠拟合与过拟合；
   - **双重诚实预测带（融合 Party A 与 Party B）**：对查询点 $\vec{x}$ 同时计算参数杠杆带 $\mathrm{CI}_{\text{lev}}(\vec{x})$ 与该相区经验残差 90% 分位带 $\mathrm{CI}_{\text{emp}}$，取 $\mathrm{CI}_{90\%}(\vec{x}) = \max(\mathrm{CI}_{\text{lev}}, \mathrm{CI}_{\text{emp}})$；若该相区有效样本权重不足（如 `< 5` 个独立有效样本或远离采样凸包的外推区），UI 与 AI 显式标记 **`Unexplored / Wide Uncertainty`**，**严禁在未探索高能区展示虚假窄带**。
3. **抗噪反常相区发现**：当至少 `2` 个独立样本残差超 `+2.8 × MAD`（或连续 `3` 个独立观测同号超带）时触发 `PositivePhaseAnomaly`（自动注册 $\mathcal{M}_3$ 新谐振中心并向玩家/AI 发出复测建议）；仅在新假说显著降低验证误差时才切换主导模型，防噪点震荡。
4. **“认知指导设计，真值铸造实体”**：蓝图预览与 AI 规划只看私有拟合模型；部件认证/下水时由 `TruthHost` 查 `BakedUniverse` 锁定真实性能与暗病率——**被错误假说误导越过热断崖的原型舰会在海试/实战中真实故障并回传高权重负样本纠正认知！**

### 4.3 7 巨企 × 7 文明有机多元分化机制
1. **原料禀赋价格偏置**：各巨企母港星簇对超合金/超导/稀有气体/生物超材的均衡价不同，收益按本地原料成本折算商业性价比。
2. **统一 `mCr` 口径的异质认知采集评分**：
   $$\text{Score}_c(d, \vec{x}, m) = \text{预期利润}_{mCr} + \beta_c \cdot \text{预测带宽信息价值} + \gamma_c \cdot \text{未覆盖相区价值} - \alpha_c \cdot \text{预期失稳损毁} - \text{专利拥挤排斥} + \text{海军标书需求溢价}$$
   7 巨企具备差异化认知人格（激进拓荒探索者 vs 精密量产深耕者 vs 残骸逆向跟随者），受营运资金安全垫硬约束（防探索破产）与**专注度天花板 + 客观 FoM 分代（`Gen.1..Gen.6`）**约束。
3. **专利出售限定**：专利交易只出售已认证工艺快照与局部授权观测，**绝不直接出售隐藏宇宙真值或全域真函数**。
4. **玩家侧零算术极简面板（`SeatView.science` + `sc-cli`）**：Rust 直接投影 33 点拟合曲线、阴影带多边形、实测散点与失效徽章、异常相区警报卡与三档直觉化操作（`稳健改良 / 异常复测 / 跨区探索`，经 `SeatCommand::ScheduleScienceProbe` 执行），前端 JS 零数学运算。

---

## 5. 提交 Stage 5 双盲红队审查的高风险开放点（Open Risks）

为让即将启动的双盲对抗红队（`gpt-6.3-astra high` + `Gemini Carbon High`）精准打穿所有潜在漏洞，显式标出 **6 项高风险焦点**：

1. **焦点 O1（“烘焙表即权威语义”与 3D/跨域耦合的维度爆炸冲突）**：单个物理域输入是 `(x1, x2, scale, material)` + 最多 2 个耦合域输入（共 5~6 维！），无法直接烘成 6 维稠密 LUT。方案隐含假设把物理域拆成可分离的 `2D LUT(x1, x2) × 尺度函数 × 材料亲和 × 耦合项`——如果 Mod 作者在 Lua 里写了不可分离的高维交互（例如 `x1` 与 `scale` 联合移动断崖位置），烘焙架构会怎么表现？这是否与“Lua 可写任意未来公式”产生隐藏矛盾？
2. **焦点 O2（64 桶充分统计归并与 `LDLᵀ` 岭回归/经验分位数校准的数学兼容性）**：将旧样本压缩进 64 个桶后，桶内归并丢失原始逐点残差分布；同时如果用合并后的加权质心去算 `MAD`、`90% 经验残差分位数` 以及 `BIC` 有效样本数 $N$，会不会导致权重畸变、假阳性反常报警或置信带失真？
3. **焦点 O3（热重载修改 Lua 公式后重定型存量 `FrozenShipSpecs` 与存档/战斗中舰船一致性）**：§3.3 提到热重载公式后按 `BTreeMap` 重算存量 `BlueprintV2` 与已认证部件的 `FrozenShipSpecs`。但正在打仗或正在建造中的舰船（含已冻结的 `ShipOriginV2`、载员/功耗/散热合法性校验！）如果在热重载瞬间重新计算后变成**电力不足或热失衡（`valid == false`）**，线上房间怎么自洽处理？
4. **焦点 O4（`TruthHost` 与 `SeatHost` 双 VM 内存开销与冷烘焙时长实测风险）**：每房间维护 2 个 Lua VM（各上限 32 MiB）+ 多房间并发；冷烘焙 19 万个网格点跨 Lua 循环调用 `CTX` 算子，在 `mlua 0.10.5` 下真实耗时真的是 `20–40 ms`，还是会因为 19 万次 `mlua` UserData 方法调用膨胀到 `500 ms+`？
5. **焦点 O5（`log2_bp / exp2_bp / pow_bp` 与 `i128` `LDLᵀ` 在定点舍入下的精度漂移与病态极限）**：4 阶极小极大整数多项式 + 定点 `LDLᵀ` 回代求解 `A^{-1} phi(x)` 时，若 $L_{ab}$ 的 `10_000` 定点缩放经过 8 阶消元累积截断误差，是否可能算得负杠杆方差 $u_{\text{lev}} < 0$ 或回代发散？
6. **焦点 O6（P0→P3 合并排期的工程体量与 400 年危机交付节奏冲突）**：把“三层底座 + 400 年动态危机 + 每局随机物理 + 完整科研回归引擎 + 7 企认知 AI + 全域迁移”全揉在一起，如何划分最干脆的 **MVP 切片**，让用户最快看到可玩、可测、可验证的真实进展而不陷入数周的巨型重构黑洞？

---

## 6. 整合版分阶段实施路线（与 `06_final_design.md` 合并）

| 阶段 | 核心交付 | 量化验收门禁 |
|---|---|---|
| **P0 · 三层底座 + Rust 算子库 + 首个 Lua 烘焙闭环** | `sc-v2-data` + `sc-v2-lua`（双 VM 隔离架构）+ `ops::math` + `ops::lut`；`v2_rules`/`v2_ai`/`v2_events` 迁入 JSON+Lua；SQLite 外部/内部序号拆分与纪元归档；迁移首批 2 条日级战斗/市场公式至 Lua→`BakedLutBank` | 312+ 单测全绿；`f32/f64/HashMap` 仿真内为 0；百万组 `ops::math` 整数边界对照无溢出/无静默回零；冷烘焙耗时实测报告；日级 Lua 调用 = 0；存读档换 VM 60 月哈希全等 |
| **P1a · 400 年双层动态危机原生落地** | 迁出 `wild_factions` / `void_swarm` / `swarm_strains` / `ground_units`(21 兵种) 至 JSON；Lua 原生实现 400 年多周期虫潮复发与四大野怪轮番缩放/复归导演 | `two_century_7civ_swarm_bench 400 45`（144,000 天）全绿：`0 mCr`、`0 persons`、织星魂石守恒、多轮虫潮与野怪轮番复归、日级 `P95 <= 12ms`、20 行示例 Mod 免重编验证 |
| **P1b · 每局随机隐藏物理宇宙与真实科研拟合引擎** | `TruthHost` 5 类定律族 + 6×6 无环耦合 + 构造性重标定 + 探针校验；删除 `corp_science.rs` 伪插值；实现 `ops::fitting`（`LDLᵀ` + BIC + 诚实置信带 + MAD 反常 + 96 槽池）+ 5 大采样渠道 + `SeatCommand::ScheduleScienceProbe` + `SeatView.science` SVG/CLI 同构 | 1,000 种子宇宙死局率 `0%`、非泰坦越界 `0%`、`Gen.0` 偏差 `<= ±3%`；平行世界高能真值变异零泄露字节全等；10,000 组对抗病态样本回归 `0` panic/`0` 溢出；双峰第二峰检出率 `>= 90%`、单峰误报 `<= 5%` |
| **P2 · 7 巨企 × 7 文明认知多元分化、战略 AI 与舰船/经济全 JSON+Lua 化** | 落地 `corp_science_ai.lua`（禀赋 + UCB + 专利排斥 + 专注天花板）与海军动态克制标书；按单域迁移封臣、评标、平时双用、巨企与主权战略 AI 至 Lua（单 PR 切完即删旧 Rust）；迁出舰船/经济/科研目录至 JSON + `UnitBitSet([u64; 2])` | **双因果多样性门禁**：固定地图换宇宙→最优配装显著变化；固定宇宙换实验历史→企业投资分化；32 种子 × 150 年同局 `HHI <= 0.35`（`>=75%` 对局）、无单一武器/船型霸权 `>55%`、跨种子 $L_1 \ge 0.42$；100 年墙钟回退 `<= 10%` |
| **P3 · 远航/盲盒/议会叛乱收口与 Mod 开发者生态终验** | 迁出 `voyagers` / `blind_box` / `rebellion_regime` 至 JSON+Lua；导出全套 `schemas/v2/*.schema.json`、`scripts/v2/types.lua`、`docs/MODDING_GUIDE.md` 与 2 个自动化测试示例 Mod；400 年全栈 + `ego-browser` 实机验收 | 全仓业务硬编码平衡表与推演公式归零；100 次热重载+故障注入纪元回放一致；1T/MT 与 400 年终极压测（含动态危机+随机宇宙+多元科研全开）全绿 |
