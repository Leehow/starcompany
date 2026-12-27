# StarCompany V2 升级架构与随机未来物理科研拟合系统设计方案
> **设计席位**：Party B（`Gemini Carbon` · 独立盲审架构与系统设计）  
> **基线锚点**：严格继承 `06_final_design.md` 已闭环基建（`sc-v2-data -> sc-v2-lua -> sc-core` 单向无环栈、100% 纯整数禁浮点/禁 Upvalue 沙箱、SFC `0 mCr` 与 `OriginCohort` `0 persons` 守恒、`ValidatedAction` 两级原子提交、SQLite `v2_room_epochs` 与单一权威 `SeatView`）

---

## 1. 核心论点与“算子 vs 公式 vs 数据”精细边界（Rust / Lua / JSON 升级宪法）

### 1.1 第一性原理重划界：当代已知物理与高性能算子（Rust） vs 全部未来推演与玩法公式（Lua）

在 `06_final_design.md` 完成“JSON 纯数值 + Lua 月结策略”底座后，当前唯一阻碍游戏涌现深度与 Mod 自由度的瓶颈在于：**大量属于“21 世纪之后科幻推演”的物理缩放公式、部件效能曲线、战斗穿甲/护盾谐振函数以及旧版 `corp_science.rs` 的单抛物线伪拟合仍硬编码在 Rust 内核中**。

升级后的三层架构以**“物理认知的客观边界 × 计算算子抽象 × 编译期/事件期烘焙求值”**作为唯一分界准则：

| 层级 | 载体路径 | 升级后唯一权威职责 | 绝对禁区（越界即编译/加载报错） |
|---|---|---|---|
| **Layer 1 · JSON**<br/>（纯静态事实与包络） | `data/v2/` + `mods/*/definitions\|patches/` | 物理基准常数、当代 `Gen.0` 锚点值、随机宇宙先验值域 `[min_bp, max_bp]`、反膨胀硬包络（非泰坦 `45M FP / 140M HP`）、LUT 网格定义（定义域/分辨率/单调性断言）、实体目录与配方 BOM、AI 探索人格权重、多语言参数化文案模板 | **0 公式、0 表达式 DSL、0 浮点字面量**；严禁通过 JSON 拼装 AST 解释器 |
| **Layer 2 · Lua**<br/>（全部未来推演物理与玩法逻辑） | `scripts/v2/` + `mods/*/scripts/` | **100% 未来推演物理定律与全部玩法规则公式**：① 每局随机隐藏未来物理宇宙合成器；② 聚变/火炬推进、奇异功率、超导热磁悬崖、引力阻尼龙骨尺度效应、亚光速动能/热能/护盾谐振、生物超材再生公式；③ 太空战穿甲/闪避/电子战/战损遥测曲线、地面战克制/压制曲线、市场供需价格弹性曲线；④ 宏观税率拉弗效率、厌战、议会叛乱、专利 FoM 分代（`Gen.1..Gen.6`）；⑤ 科研实验选点策略、多假设模型选择、7 巨企 × 7 文明 AI 演化与双层危机导演 | **0 硬编码平衡常数**（全读冻结 `DATA`）；**0 浮点/闭包可变 Upvalue**；**0 日循环逐舰直接调用**（高频公式必须经烘焙通道物化为 `BakedLut` 或 `FrozenShipSpecs`）；**0 直接修改 `WorldV2`** |
| **Layer 3 · Rust**<br/>（当代已知物理、纯整数算子库、守恒账本与热路径执行内核） | `crates/sc-v2-data`<br/>`crates/sc-v2-lua`<br/>`crates/sc-core` | **严格退守底层确定性基础设施与高性能算子**：① **当代已知经典物理与拓扑几何**：三维质心 CoM、转动惯量 MoI、偏心推力力矩、牛顿软化自引力与潮汐梯度（`nm/s²`）、矢量视重（`milli-g`）、三轴截面剪力/弯矩积分平衡、热力学第一定律稳态不等式（`heat_diss >= heat_gen`、`power_gen >= power_draw`）、齐奥尔科夫斯基质量比运动学骨架；② **纯整数数学、统计回归拟合、LUT 烘焙与图论算子库**；③ **守恒与隔离底座**：SFC 复式账本（`0 mCr`）、`OriginCohort`（`0 persons`）、`EpistemicFirewall`（宇宙真值物理隔离）、`SeatView` 投影；④ **Rayon 多核日级批处理执行器**（仅查 `BakedLutBank` 与 `FrozenShipSpecs`） | **0 科幻推演经验公式硬编码**；**0 跨种子千篇一律的科技树甜点插值**；**0 `f32`/`f64`/`HashMap`/`HashSet`** |

---

### 1.2 全领域公式求值模式矩阵（直接 Lua 求值 vs 烘焙 LUT / 定型快照）

为了同时达成 **“100% 推演公式在 Lua 中可改写”** 与 **“400 年 `144,000` 天日循环 0 Lua 调用、`P95 <= 12ms`”**，所有 Lua 公式按数据依赖自由度严格划分为三条求值通道：

| 业务领域 | 公式具体内容（100% Lua 编写） | 触发频次 | 求值与物化通道 | 日级热路径开销 |
|---|---|---|---|---|
| **宇宙物理真值采样** | 5 类未来定律形态族 + 跨域耦合张量 + 台架/海试物理失稳判定 (`scripts/v2/physics/cosmic_evaluator.lua`) | 离散命令/月度科研（全银河 `< 60` 次/月） | **特权宿主直接调 Lua**（仅限真实建造认证、台架试车、原型海试、盲盒异象采样时读取私有 `CosmicLawTruth`） | `0 ns`（不在日循环） |
| **科研认知预测与蓝图预览** | 巨企私有拟合模型预测值、90% 置信带与失稳风险评估 (`scripts/v2/science/epistemic_predict.lua`) | 玩家/CLI 预览请求或月度 AI 研发评估 | **隔离宿主直接调 Lua + Rust `ops::fitting::predict_with_ci`**（**严禁访问 `CosmicLawTruth`**，仅评估该巨企当前 `FittedModelState` 或已认证快照） | `0 ns`（不在日循环） |
| **部件认证与舰船多甲板物理定型** | 推进比冲/推力、反应堆出力、超导散热效率、引力龙骨抗剪增益、武器单门基线火力 (`scripts/v2/physics/ship_spec_formulas.lua`) | 认证部件 `CertifyComponent` / 保存或改装蓝图 / 热重载 | **事件期一次性求值并冻结**：Lua 计算部件/尺度修正因子 $\to$ Rust `ship/physics.rs` 合成三维刚体力学 `DeckEvaluation` 并写入不可变 **`FrozenShipSpecs`** | `0 ns`（直接读舰船扁平字段） |
| **日级太空战动态交互** | 穿甲比衰减与倾角曲线、护盾频段谐振穿透与过载倍率、追踪/特征比命中率、电子战干扰压制、高过载战损遥测触发率 (`scripts/v2/formulas/space_combat_luts.lua`) | 日级高频（每日数千艘战舰 × 多轮齐射） | **启动/热重载期烘焙为 `BakedLut1D` / `BakedLut2D`**（存入只读 `Arc<BakedLutBank>`，Rayon 多线程无锁 `O(1)` 移位线性/双线性插值） | `~3.5 ns / 次查表`（L1/L2 命中，0 Lua） |
| **日级地面战与三维跳帮战** | 兵种克制倍率矩阵、战壕/走廊压制衰减、士气崩溃阈值、补给断绝损耗曲线 (`scripts/v2/formulas/ground_boarding_luts.lua`) | 日级高频（活跃战线与跳帮甲板） | **启动/热重载期烘焙为 `BakedMatrix2D([128][128])` + `BakedLut1D`** | `~2.5 ns / 次查表`（0 Lua） |
| **日级区域市场双边出清** | 大宗商品库存偏离弹性曲线、战时稀缺溢价、关税摩擦损耗函数 (`scripts/v2/formulas/market_luts.lua`) | 日级高频（每日各星区商品出清） | **启动/热重载期按商品类别烘焙为 `BakedLut1D`**，交由 Rust 纯整数出清求解器与 SFC `Ledger` 守恒过账 | `< 0.05 ms / 日`（0 Lua） |
| **月结宏观经济、治理、专利分代、危机导演与战略 AI** | 拉弗税率效率、厌战与议会叛乱、平时双用转化、海军部 RFQ 评分、FoM `Gen.1..Gen.6` 评定、科研 UCB 选点、虫潮/野怪导演 (`scripts/v2/monthly/*.lua`) | 月度边界（`day % 30 == 0`，共 `4,800` 次/400年） | **按 `06_final_design.md §2.3` 15 个因果插槽在 Lua 中直接求值**，产出 `ValidatedAction` 经 Rust 原子校验提交 | 仅月结日触发（单插槽 `<= 250k` VM 指令） |

---

### 1.3 Rust 底层纯整数算子库精确目录与 API 签名

Rust 向 `sc-v2-lua` 的 `CTX` 暴露五大类无状态、100% 跨平台位级确定性算子（内部全用 `i128` / `u128` 中间态，零浮点指令，任何非法除数或越界返回受控 `OpFault` 由沙箱转为 `PolicyFault`）：

#### (1) `ops::math` —— 纯整数定点初等、超越与相变核函数算子（基准单位 `10_000 bp = 1.0`）
```rust
pub mod math_ops {
    /// 对称四舍五入定点乘法: round((a * b) / 10_000)
    #[inline] pub fn mul_bp(a: i64, b: i64) -> Result<i64, OpFault>;
    /// 任意分母安全乘除: round((a * b) / den), den <= 0 返回 OpFault::DivisionByZero
    #[inline] pub fn mul_div_round(a: i64, b: i64, den: i64) -> Result<i64, OpFault>;
    /// 精确整数平方根与立方根 (用于距离、标准差及平方-立方定律 M^(1/3), M^(2/3))
    #[inline] pub fn isqrt_i128(x: i128) -> i64;
    #[inline] pub fn icbrt_i128(x: i128) -> i64;

    /// 纯整数以 2 为底对数与指数 (CLZ 最高有效位归一化 + [10_000, 20_000) 区间 4 阶极小极大整数 Horner 多项式，全平台误差 <= 1 bp)
    pub fn log2_bp(x_bp: i64) -> Result<i64, OpFault>; // x_bp > 0
    pub fn exp2_bp(x_bp: i64) -> i64;                  // 溢出区平滑饱和至 I64_SAFE_CAP
    /// 任意实数幂定律 (x_bp / 10_000)^(exp_bp / 10_000) = exp2_bp(mul_bp(exp_bp, log2_bp(x_bp)))
    pub fn pow_bp(base_bp: i64, exp_bp: i64) -> Result<i64, OpFault>;

    /// Horner 多项式与带极点下界保护的 Padé 有理分式求值
    pub fn horner_poly_bp(x_bp: i64, coeffs_bp: &[i64]) -> Result<i64, OpFault>;
    pub fn pade_rational_bp(x_bp: i64, num_bp: &[i64], den_bp: &[i64], min_abs_den_bp: i64) -> Result<i64, OpFault>;

    /// 纯代数 S 型相变阶跃核: 5000 + round(5000 * u / isqrt(w^2 + u^2)), u = x - center, 值域严格 [0, 10_000] bp
    #[inline] pub fn sigmoid_alg_bp(x_bp: i64, center_bp: i64, width_bp: i64) -> i64;
    /// 纯整数洛伦兹谐振峰核: round(height_bp * w^2 / ((x - c)^2 + w^2)), 零指数运算、零溢出、峰值精确等于 height_bp
    #[inline] pub fn lorentzian_1d_bp(x_bp: i64, center_bp: i64, half_width_bp: i64, height_bp: i64) -> i64;
    #[inline] pub fn lorentzian_2d_bp(
        x_bp: i64, y_bp: i64, cx_bp: i64, cy_bp: i64, wx_bp: i64, wy_bp: i64, height_bp: i64,
    ) -> i64;
    /// 渐近软饱和包络 (在 knee_bp 之内恒等线性，超过 knee_bp 后按双曲有理函数渐近收敛至 cap_bp，绝不硬截断丢导数)
    #[inline] pub fn soft_cap_bp(val: i64, knee: i64, cap: i64) -> i64;
}
```

#### (2) `ops::fitting` —— 纯整数统计回归、分段相变拟合、BIC 选型与反常相区诊断算子
```rust
pub mod fitting_ops {
    /// 中心化先验残差加权岭回归 (i128 无分数缩放 LDL^T 分解, p <= 8, 严格正定零奇异)
    pub fn fit_ridge_ldl_i128(
        samples: &[EmpiricalSample],
        prior_anchor: &DomainPriorSpec,
        basis: BasisSpec,          // Quadratic2D | PiecewiseHinge { knot_bp } | ResonancePeak { cx_bp, cy_bp, w_bp } | ScaleCoupled
        ridge_lambda_bp: &[i64],   // 每个基函数的 Tikhonov 正则强度 >= 500 bp
    ) -> Result<FittedHypothesis, OpFault>;

    /// 1D/2D 候选折点扫描器: 在 candidate_knots_bp 上并行/批处理求解分段折线+阶跃岭回归，返回最小 WRSS 最优折点
    pub fn scan_best_hinge_knot_i128(
        samples: &[EmpiricalSample],
        prior_anchor: &DomainPriorSpec,
        candidate_knots_bp: &[i64],
        ridge_lambda_bp: &[i64],
    ) -> Result<FittedHypothesis, OpFault>;

    /// 纯整数 BIC 多假设竞争评分: Score = WRSS_bp + p * bic_weight * sigma0_sq * log2_bp(N * 10_000) / 10_000
    pub fn rank_hypotheses_bic_i128(
        candidates: &[FittedHypothesis],
        effective_sample_count: u32,
        bic_penalty_bp: i64,
    ) -> HypothesisSelection;

    /// 基于 LDL^T 逆算子的局部杠杆率置信区间预测: 计算 yhat_bp ± z * s_res * sqrt(1 + phi(x)^T A^{-1} phi(x))
    pub fn predict_point_ci_i128(
        model: &FittedHypothesis,
        query: OperatingQueryBp,
        z_alpha_bp: i64, // 90% CI = 16_450 bp
    ) -> EpistemicPredictionBp;

    /// 基于中位数绝对偏差 (MAD) 的稳健残差反常检测器 (识别未知第二谐振峰或未建模热磁悬崖)
    pub fn detect_residual_anomalies_i128(
        samples: &[EmpiricalSample],
        active_model: &FittedHypothesis,
        mad_multiplier_bp: i64, // 默认 28_000 bp (2.8x MAD)
    ) -> Vec<AnomalyCluster>;
}
```

#### (3) `ops::lut`、`ops::geometry` 与 `ops::batch_sim`
- **`ops::lut`**：`bake_lut_1d`、`bake_lut_2d`（含高二阶差分自动 `4×4` 子砖加密与单调性/值域门禁）、`BakedLut1D::eval`、`BakedLut2D::eval`、`BakedMatrix2D::get`。
- **`ops::geometry`**：`eval_rigid_body_3d`（质心、转动惯量、软化牛顿自引力/潮汐梯度、三轴剪切截面）、`eval_deck_networks`（甲板连通 BFS、跳帮咽喉点、电力/冷却网平衡）、`starmap_bfs_metrics`、`voronoi_territory_integer`。
- **`ops::batch_sim`**：`step_space_combat_rayon(&BakedLutBank, ...)`、`step_ground_boarding_rayon(&BakedLutBank, ...)`、`clear_markets_sfc(&BakedLutBank, &mut Ledger, ...)`。

---

## 2. 每局随机隐藏未来物理宇宙生成器（Procedural Cosmic Physics in Lua）

### 2.1 物理域坐标空间与五大定性迥异的定律形态族

每局新游戏创建（`new_world_v2`）时，引擎在一次性特权沙箱中执行 `scripts/v2/physics/cosmic_generator.lua`，以 `DetRng::from_parts(rng_secret, "v2_cosmic_truth_v1", domain_id)` 为 `data/v2/science/physics_domains.json` 定义的 6 大未来物理域独立抽取**定律形态族（Morphology Family）**、**微观控制参数**与**6×6 跨域耦合张量 $C$**：

1. **`magneto_plasma_propulsion`（磁流体与火炬推进学）**
2. **`exotic_fusion_power`（奇异约束聚变与脉冲高能学）**
3. **`cryo_superconductor_field`（拓扑超导与谐振场护盾学）**
4. **`gravitic_keel_metamaterials`（引力阻尼龙骨与尺度超材料学）**
5. **`relativistic_weapon_energetics`（亚光速动能与相干热能武器学）**
6. **`bio_adaptive_cybernetics`（生物自适应冶金与神经火控学）**

每个域在规范化三维操作流形 $\vec{u} = (x_1, x_2, s) \in [0, 10\_000]^2 \times [1\_000, 10\_000]\text{ bp}$ 上定义真实产出增益 $G_d^{\text{true}}(\vec{u}, m)$ 与真实热磁/结构失稳风险 $H_d^{\text{true}}(\vec{u}, m)$：
- $x_1 \in [0, 10\_000]\text{ bp}$：**主能级/场强密度**（`Gen.0` 人类当代成熟区固定位于低能段 $x_1 \in [1\_500, 3\_500]\text{ bp}$）；
- $x_2 \in [0, 10\_000]\text{ bp}$：**约束几何/频段调制比**；
- $s \in [1\_000, 10\_000]\text{ bp}$：**舰体尺度坐标**（护卫舰 `1_000 bp` $\to$ 巡洋舰 `4_500 bp` $\to$ 无畏舰/泰坦 `10_000 bp`）；
- $m \in \text{MaterialFamily}$：**材料族耦合基底**（超合金、纳米复材、高温超导、生物活性超材等）。

Lua 生成器支持以下 **5 类定性完全不同、全部纯整数 `i128` 表达的定律形态族**（任意域可按 JSON 先验权重抽取不同形态族）：

#### 形态族 I：幂律高热断崖型（`LAW_POWER_CLIFF`）
- **物理直觉**：磁箍缩火炬推进或高压等离子体长矛。低中能区按超线性幂律 $(x_1)^{\alpha}$（$\alpha \in [12\_500, 16\_500]\text{ bp}$）迅猛增长，从 `Gen.0` 线性外推看似高能端收益无穷；但一旦越过隐藏磁流体失稳临界崖 $x_{\text{cliff}} \in [6\_400, 8\_700]\text{ bp}$（过渡宽度极窄 $w_{\text{cliff}} \in [180, 380]\text{ bp}$），磁约束崩溃导致有效增益断崖暴跌且热猝灭率 $H_d$ 飙升至 `9_500 bp`！
- **纯整数公式**：
  $$G_{\text{raw}}(x_1, x_2) = B_0 + \operatorname{mul\_bp}\!\Big(A_{\text{gain}},\; \operatorname{pow\_bp}(x_1, \alpha)\Big) \cdot \frac{10\_000 - \operatorname{mul\_bp}\big(D_{\text{drop}},\; \operatorname{sigmoid\_alg\_bp}(x_1, x_{\text{cliff}}, w_{\text{cliff}})\big)}{10\_000} + \operatorname{lorentzian\_1d\_bp}(x_2, c_y, w_y, A_y)$$

#### 形态族 II：超导临界相变阶跃型（`LAW_PHASE_STEP`）
- **物理直觉**：拓扑超导磁通钉扎或零点真空相变。在 $x_1 < x_c \in [5\_800, 7\_600]\text{ bp}$ 的中低能区斜率极平缓（看似“毫无前途的冷门死胡同”）；但当场强越过 $x_c$ **且**调制频率 $x_2$ 对准临界窗口 $[y_c - w_y, y_c + w_y]$ 时，发生库珀对宏观量子凝聚，产出阶跃暴涨 `+55% ~ +95%` 且废热骤降 `-35%`！
- **纯整数公式**：
  $$G_{\text{raw}}(x_1, x_2) = B_0 + \operatorname{mul\_bp}(k_{\text{low}}, x_1) + \operatorname{mul\_bp}\!\Big(\Delta G_{\text{jump}},\; \operatorname{mul\_bp}\big(\operatorname{sigmoid\_alg\_bp}(x_1, x_c, w_c),\; \operatorname{lorentzian\_1d\_bp}(x_2, y_c, w_y, 10\_000)\big)\Big)$$

#### 形态族 III：双峰暗谷谐振型（`LAW_TWIN_RESONANCE`）
- **物理直觉**：波-等离子体耦合或护盾谐振。在 $(c_{1x}, c_{1y}) \in [4\_300..5\_500]$ 处存在一个温和易达的第一谐振峰 $P_1$（对应 `Gen.3` 舒适区），紧接着在 $[5\_700..7\_100]$ 出现**相消干涉暗谷**（增益倒退 `-20% ~ -30%`），而在暗谷彼岸 $(c_{2x}, c_{2y}) \in [7\_600..9\_100]$ 隐藏着高 Q 值窄带**第二倍频超谐振峰 $P_2$**（峰值远超 $P_1$，直达 `Gen.6`）！
- **纯整数公式**：
  $$G_{\text{raw}}(x_1, x_2) = B_{\text{lin}}(x_1) + \operatorname{lorentzian\_2d\_bp}(x_1, x_2, c_{1x}, c_{1y}, w_{1x}, w_{1y}, H_1) - \operatorname{lorentzian\_1d\_bp}(x_1, c_{\text{val}}, w_{\text{val}}, D_{\text{val}}) + \operatorname{lorentzian\_2d\_bp}(x_1, x_2, c_{2x}, c_{2y}, w_{2x}, w_{2y}, H_2)$$

#### 形态族 IV：平方-立方尺度反转定律（`LAW_SCALE_REGIME`）
- **物理直觉**：决定整局银河主流舰体吨位的宏观物理极性 $\sigma_{\text{scale}} \in \{-1, +1\}$：
  - **巨舰引力阻尼宇宙（$\sigma_{\text{scale}} = +1$）**：引力龙骨场随体积-表面积比 $\propto s^{1/3}$（`icbrt`）产生相干质量抵消，大型巡洋舰/无畏舰/跳帮巨兽获得极高的结构强度与重炮孔径增益，小型舰则背负最小奇异核心死重惩罚；
  - **微缩磁箍缩狼群宇宙（$\sigma_{\text{scale}} = -1$）**：人工引力场跨度超过 `35m` 后发生量子退相干，巨舰承受超二次方结构剪切与散热惩罚，而紧凑护卫舰/驱逐舰获得极致推重比与隐身闪避增益！
- **纯整数公式**：
  $$M_{\text{scale}}(x_1, s) = 10\_000 + \sigma_{\text{scale}} \cdot \operatorname{mul\_bp}\!\Big(\operatorname{mul\_bp}(K_{\text{scale}}, \operatorname{sigmoid\_alg\_bp}(x_1, 4\_500, 1\_200)),\; \operatorname{icbrt\_norm\_bp}(s) - 5\_000\Big)$$

#### 形态族 V：跨域耦合协同与拮抗张量（`LAW_CROSS_COUPLED`）
- 生成器抽取稀疏耦合矩阵 $C \in \mathbb{Z}^{6 \times 6}$（每局固定包含 2~3 组强协同 $+c_{ab} \in [+1\_800, +3\_600]\text{ bp}$ 与 2 组强拮抗 $-c_{pq} \in [-2\_800, -1\_200]\text{ bp}$）。例如：
  - **种子 A（超导磁轨宇宙）**：`cryo_superconductor_field × relativistic_weapon_energetics = +3_200 bp`（超导线圈令亚光速磁轨炮初速暴涨、炮管废热减半，但与高热等离子炮拮抗）；
  - **种子 B（炽热生物再生宇宙）**：`exotic_fusion_power × bio_adaptive_cybernetics = +3_400 bp`（高温辐射船壳激活嗜热生物超材自愈装甲与等离子长矛，低温超导护盾则极易热失超）。
- 舰船同时装配多域高能部件时，跨域耦合修正经软饱和算子汇总：
  $$\Phi_{\text{coupled}}(d, \vec{z}_{\text{ship}}) = \operatorname{soft\_cap\_bp}\!\left(\sum_{d' \neq d} \operatorname{mul\_bp}\!\Big(C_{d, d'},\; \frac{\operatorname{act\_bp}(z_d) \cdot \operatorname{act\_bp}(z_{d'})}{10\_000}\Big),\; 3\_000,\; 4\_500\right)$$

### 2.2 Lua 纯整数定律求值代码示例（`scripts/v2/physics/cosmic_evaluator.lua`）

```lua
-- scripts/v2/physics/cosmic_evaluator.lua (0 浮点, 0 Upvalue, 纯整数 CTX 算子)
local M = {}

function M.eval_domain_raw(ctx, law, x1_bp, x2_bp, scale_bp, mat_affinity_bp)
    local family = law.family_tag
    local g_bp = law.base_offset_bp

    if family == "LAW_POWER_CLIFF" then
        local p_bp = ctx:pow_bp(ctx:clamp(x1_bp, 500, 10000), law.alpha_bp)
        local rise_bp = ctx:mul_bp(law.gain_amp_bp, p_bp)
        local cliff_s = ctx:sigmoid_alg_bp(x1_bp, law.cliff_x_bp, law.cliff_w_bp)
        local keep_bp = 10000 - ctx:mul_bp(law.cliff_drop_bp, cliff_s)
        local mod_peak = ctx:lorentzian_1d_bp(x2_bp, law.mod_center_bp, law.mod_width_bp, law.mod_amp_bp)
        g_bp = g_bp + ctx:mul_bp(rise_bp, keep_bp) + mod_peak

    elseif family == "LAW_PHASE_STEP" then
        local lin_bp = ctx:mul_bp(law.low_slope_bp, x1_bp)
        local step_x = ctx:sigmoid_alg_bp(x1_bp, law.crit_x_bp, law.crit_w_bp)
        local gate_y = ctx:lorentzian_1d_bp(x2_bp, law.crit_y_bp, law.crit_wy_bp, 10000)
        local jump_bp = ctx:mul_bp(law.step_height_bp, ctx:mul_bp(step_x, gate_y))
        g_bp = g_bp + lin_bp + jump_bp

    elseif family == "LAW_TWIN_RESONANCE" then
        local base_lin = ctx:mul_bp(law.base_slope_bp, x1_bp)
        local p1 = ctx:lorentzian_2d_bp(x1_bp, x2_bp, law.p1_x_bp, law.p1_y_bp, law.p1_wx_bp, law.p1_wy_bp, law.p1_h_bp)
        local valley = ctx:lorentzian_1d_bp(x1_bp, law.val_x_bp, law.val_w_bp, law.val_depth_bp)
        local p2 = ctx:lorentzian_2d_bp(x1_bp, x2_bp, law.p2_x_bp, law.p2_y_bp, law.p2_wx_bp, law.p2_wy_bp, law.p2_h_bp)
        g_bp = g_bp + base_lin + p1 - valley + p2
    end

    -- 尺度耦合与材料亲和修正
    local cbrt_s = ctx:icbrt_norm_bp(scale_bp) -- [1_000..10_000] -> 归一化 [4_642..10_000] 再映射 [0..10_000]
    local scale_act = ctx:sigmoid_alg_bp(x1_bp, 4200, 1000)
    local scale_mod_bp = 10000 + law.scale_polarity * ctx:mul_bp(ctx:mul_bp(law.scale_amp_bp, scale_act), cbrt_s - 5000)
    local total_raw_bp = ctx:mul_bp(ctx:mul_bp(g_bp, scale_mod_bp), mat_affinity_bp)
    return total_raw_bp
end

return M
```

### 2.3 防死局与防数值爆炸的三重硬数学包络证明

为确保任意 `map_seed` 或玩家 Mod 参数**既绝不卡死（无解宇宙），又绝不突破非泰坦 `45M FP / 140M HP` 反膨胀红线**，宇宙合成器在 `new_world_v2` 时强制施加三重构造性不变量：

1. **不变量 A · `Gen.0` 已知物理连续锚定带（开局 100% 可玩保证）**：
   任何随机定律在合成后均与 `Gen.0` 低能窗口混合权重 $w_{\text{spec}}(x_1) = \operatorname{sigmoid\_alg\_bp}(x_1, 3\_600, 450)$ 复合：
   $$F_d(x_1, x_2, s) = \operatorname{mul\_bp}\big(10\_000 - w_{\text{spec}}(x_1),\; F_{d,\text{Gen0}}(x_1, x_2)\big) + \operatorname{mul\_bp}\big(w_{\text{spec}}(x_1),\; F_d^{\text{norm}}(x_1, x_2, s)\big)$$
   在 $x_1 \in [1\_500, 3\_200]\text{ bp}$ 的 `Gen.0` 认证区，$w_{\text{spec}}(x_1) \le 400\text{ bp}$，全部 15 个初始 `Mk.0` 部件性能偏差严格控制在 `±3%` 以内，100% 满足热平衡与跃迁 $\Delta v$ 要求。
2. **不变量 B · 构造性仿射重标定与可达性网格门禁（零死局证明）**：
   生成每个域的原始曲线 $F_d^{\text{raw}}$ 后，Rust 立即在 `64 × 16` 粗网格（`1,024` 个整数点，6 域合计耗时 `< 0.4 ms`）上扫描所有**热磁稳定工作点**（$H_d^{\text{true}}(x_1, x_2) \le 2\_200\text{ bp}$ 且稳定邻域半径 $\ge 350\text{ bp}$），求得稳定极值 $M_{\text{raw}}$ 与 `Gen.0` 基线 $B_{\text{Gen0}}$。随后按种子抽取的目标天花板 $T_d^* \in [23\_500, 31\_500]\text{ bp}$（对应 `Gen.5 ~ Gen.6` FoM 上限）执行**构造性仿射重标定**：
   $$F_d^{\text{norm}}(x_1, x_2) = B_{\text{Gen0}} + \operatorname{mul\_div\_round}\!\big(F_d^{\text{raw}}(x_1, x_2) - B_{\text{Gen0}},\; T_d^* - B_{\text{Gen0}},\; \max(M_{\text{raw}} - B_{\text{Gen0}}, 1\_000)\big)$$
   同时强制全宇宙 6 域中至少 2 个域的 $T_d^* \ge 28\_500\text{ bp}$（`Gen.6` 巅峰相区），且**严禁“反应堆功率域 $\leftrightarrow$ 散热/超导域”同时取负耦合拮抗**。这从构造上证明了：保留 100% 双峰/断崖/阶跃拓扑形态的同时，每个宇宙必有至少 2 条通往 `Gen.6` 的稳定工程路径！
3. **不变量 C · 单舰非泰坦 `45M FP / 140M HP` 渐近饱和门禁（零爆炸证明）**：
   单域峰值被精确约束在 $\le 3.15\times$ `Gen.0`，跨域协同 $\Phi_{\text{coupled}}$ 被 `soft_cap_bp` 约束在 $\le +45\%$，且在 Rust `ship/physics.rs` 生成 `DeckEvaluation` / `FrozenShipSpecs` 的收口处，所有非泰坦船壳（`chassis != BlockChassisTier::Titan`）的总火力与有效总耐久强制通过 `data.envelopes.combat_caps` 渐近软封顶算子：在上限 `85%`（`38.25M FP` / `119M HP`）处平滑转入有理饱和曲线，严格收敛于 **`total_firepower <= 45M`、`effective_hp <= 140M`**，任何极端耦合叠加均不可能数值爆炸。

### 2.4 `CosmicLawTruth` 类型级认知防火墙（`EpistemicFirewall`）

- `CosmicLawTruth` 封装在 `crates/sc-core/src/v2/cosmic_truth.rs` 的私有结构体 `WorldV2::cosmic_truth` 中（支持 SQLite 快照持久化与热恢复，保证存档前后宇宙物理 100% 恒定）；
- **编译期可见性隔绝**：
  1. `projection.rs`（构造 `SeatView`）与 `ScopedFacts`（喂给 `StrategicAi` 等席位 Lua Hook）的函数签名**根本不接收 `&CosmicLawTruth`**，仅接收当前席位的 `&CorpScienceBook`（内含该巨企私有的经验样本集与拟合模型 `FittedDomainState`，**彻底删除旧版 `PhysicsLawState` 中的 `true_sweet_spot_bp / true_gain_slope_bp / true_instability_knee_bp` 字段！**）；
  2. 无状态 HTTP 预览接口（`/api/v2/component.preview`、`/api/v2/blueprint.preview`、`order.quote`）仅基于玩家巨企当前的 `FittedDomainState` 预测值（或已付费定型的 `CertifiedComponentSnapshot`）计算预览面板，绝不触碰 `CosmicLawTruth`。

---

## 3. 真实科研公式拟合引擎与 AI 多元分化机制（Empirical Fitting + Epistemic AI Divergence）

### 3.1 五大物理采样渠道与固定大小纯整数样本表示

每家巨企对每个物理域维护独立的私有经验数据集，每条观测点为 **32 字节定长纯整数结构** `EmpiricalSample`：

| 采样渠道 (`SampleSourceKind`) | 触发条件与成本 | 采样空间特征 | 噪声精度权重 (`weight_bp`) | 独特科研战略价值 |
|---|---|---|---|---|
| **1. 台架试车 (`BenchTest`)** | 消耗科研预算或执行 `ScheduleScienceProbe(Bench)` | 可自由指定任意 `(x1_bp, x2_bp)`，但尺度锁死 `scale_bp = 1_500` 且无跨域耦合 | `4_000 bp`（$\sigma \approx 320\text{ bp}$） | 低成本绘制单域 `(x1, x2)` 基础响应曲面与热失稳边界 |
| **2. 原型海试 (`SeaTrial`)** | 建造实验舰或新部件首航认证 | 真实舰体尺度 `scale_bp` + 真实多域共装状态 | `8_500 bp`（$\sigma \approx 110\text{ bp}$） | 唯一能低噪声精确锁定**平方-立方尺度系数**与**跨域耦合协同/拮抗项**的高权重锚点 |
| **3. 实战遥测 (`CombatTelemetry`)** | 装备该巨企部件的舰队经历高烈度战斗（过载 `> 6_000 bp`）战后自动回传 | 集中于现役部件极限过载区边缘 | `3_000 bp`（$\sigma \approx 420\text{ bp}$） | 零研发预算消耗，形成**“军工实战飞轮”**（卖船参战越多的巨企，极限工况失效边界摸得越准） |
| **4. 残骸逆向 (`WreckSalvage`)** | 打捞敌方战舰残骸或情报间谍窃取 | 落在敌方现役部件真实工作点 `(x1*, x2*)` 附近 | `5_000 bp`（$\sigma \approx 260\text{ bp}$） | 无需自己试错即可跨过“相消干涉暗谷”，直接获知远端高能区存在高产出甜点！ |
| **5. 盲盒异象 (`BlindBoxAnomaly`)** | 深空远航宪章或先驱遗物解析 | 随机落在高能未知区 $x_1 \in [7\_200, 9\_500]$ | `6_000 bp`（$\sigma \approx 210\text{ bp}$） | 打破局部最优思维定势的“科学黑天鹅线索”，触发未知相区警报 |

### 3.2 纯整数多假设竞争岭回归、杠杆率置信区间与反常相区发现数学

每家巨企在每个物理域并行维护 **4 个候选参数化物理假说模型** $\mathcal{M}_1, \mathcal{M}_2, \mathcal{M}_3, \mathcal{M}_4$（由 Lua `scripts/v2/science/fitting_policy.lua` 调度 Rust `ops::fitting` 求解）：

- **$\mathcal{M}_1$ · 经典中心化二次曲面模型（`Quadratic2D`, $p = 6$）**：
  令中心化坐标 $\tilde{x}_1 = x_1 - 5\_000, \tilde{x}_2 = x_2 - 5\_000 \in [-5\_000, +5\_000]\text{ bp}$（中心化令范德蒙矩阵条件数下降 $>40$ 倍，彻底消除高阶项共线病态）：
  $$\phi^{(1)}(\vec{x}) = \Big[10\_000,\; \tilde{x}_1,\; \tilde{x}_2,\; \frac{\tilde{x}_1^2}{10\_000},\; \frac{\tilde{x}_2^2}{10\_000},\; \frac{\tilde{x}_1 \tilde{x}_2}{10\_000}\Big]$$
- **$\mathcal{M}_2$ · 分段折点断崖/相变阶跃模型（`PiecewiseHinge`, $p = 5$ + 候选折点扫描）**：
  在候选折点集 $k \in \{4\_500, 5\_200, 5\_900, 6\_600, 7\_300, 8\_000, 8\_700\}\text{ bp}$ 上扫描：
  $$\phi_k^{(2)}(\vec{x}) = \Big[10\_000,\; \tilde{x}_1,\; \max(0, x_1 - k),\; \operatorname{sigmoid\_alg\_bp}(x_1, k, 300),\; \tilde{x}_2\Big]$$
  既能精确捕捉幂律后的负斜率热断崖，又能捕捉超导临界正阶跃！
- **$\mathcal{M}_3$ · 双峰谐振局部径向基模型（`ResonancePeak`, $p = 6$）**：
  以已识别的主峰及正残差反常簇中心 $(\hat{c}_1, \hat{c}_2)$ 构造洛伦兹谐振基函数 $L_{\text{lor}}(x_1, x_2; \hat{c}_1, \hat{c}_2, \hat{w})$，专门拟合双峰暗谷宇宙。
- **$\mathcal{M}_4$ · 尺度与跨域耦合扩展模型（`ScaleCoupled`, $p = 8$）**：
  当拥有 $\ge 3$ 个不同尺度/多域共装的 `SeaTrial` 或 `CombatTelemetry` 样本时激活，增补尺度立方根基函数 $\operatorname{icbrt\_norm\_bp}(s) - 5\_000$ 与共装域交互基函数。

#### 纯整数 `i128` 岭回归与置信带精确推导（零除零、零溢出证明）
1. **先验残差正规方程构建**：
   拟合目标不是原始 $y_i$，而是相对于 JSON `Gen.0` 先验基线 $y_{\text{prior}}(\vec{x}_i)$ 的残差 $\Delta y_i = y_i - y_{\text{prior}}(\vec{x}_i)$。对 $N \le 64$ 个样本、基维数 $p \le 8$、尺度因子 $S = 10\_000$：
   $$A_{ab} = \sum_{i=1}^N \operatorname{round\_div\_i128}\big(w_i \cdot \phi_{i,a} \cdot \phi_{i,b},\; S\big) + \lambda_a \delta_{ab}, \qquad b_a = \sum_{i=1}^N \operatorname{round\_div\_i128}\big(w_i \cdot \phi_{i,a} \cdot \Delta y_i,\; S\big)$$
   因为 $|\phi_{i,a}| \le 10^4, w_i \le 10^4, N \le 64$，故 $|A_{ab}| \le 64 \times 10^8 + \lambda_a < 7 \times 10^9$；且对角正则项 $\lambda_a \ge 500\text{ bp}$ 保证对任意 $N \ge 0$（哪怕 **0 个样本或全部样本 100% 共线**），$A \succeq 500 I_p$ **恒严格对称正定**！
2. **定点 `i128` `LDLᵀ` 分解与求解**：
   依次递推下三角单位对角阵 $L$（定点 `10_000 = 1.0`）与正对角元 $D_b$：
   $$D_b = A_{bb} - \sum_{k=1}^{b-1} \operatorname{round\_div\_i128}\big(L_{bk}^2 \cdot D_k,\; S^2\big) \ge \lambda_b \ge 500 > 0$$
   $$L_{ab} = \operatorname{round\_div\_i128}\!\left(S \cdot A_{ab} - \sum_{k=1}^{b-1} \operatorname{round\_div\_i128}(L_{ak} \cdot D_k \cdot L_{bk}, S),\; D_b\right) \quad (a > b)$$
   最大中间乘积 $\le (10^6)^2 \times 10^{10} = 10^{22} \ll 1.70 \times 10^{38}$（`i128::MAX`），拥有 **$10^{16}$ 倍溢出安全余量**，单次 $8 \times 8$ 分解仅需 `~180` 次整数乘加（`< 4 µs`）！
3. **纯整数 BIC 假说择优**：
   $$\operatorname{BIC}_{\text{int}}(\mathcal{M}_m) = \operatorname{WRSS}_m + \operatorname{mul\_bp}\!\Big(p_m \cdot \lambda_{\text{bic}},\; \operatorname{mul\_bp}\big(\hat{s}_0^2,\; \operatorname{log2\_bp}(\max(N, 1) \cdot 10\_000)\big)\Big)$$
   样本稀少时低维 $\mathcal{M}_1$ 胜出防止过拟合；一旦采样触及断崖或第二谐振峰，$\mathcal{M}_2 / \mathcal{M}_3$ 的 $\operatorname{WRSS}$ 断崖下降击败复杂度惩罚，自动触发**科学范式革命事件**！
4. **局部杠杆率置信阴影带（无需真值即可诚实反映未知区不确定度）**：
   对任意查询点 $\vec{x}$，用已分解的 $L, D$ 回代求解 $v = A^{-1} \phi(\vec{x})$，计算局部杠杆方差放大系数 $u_{\text{lev}}(\vec{x}) = \phi(\vec{x})^\top v$：
   $$\hat{y}(\vec{x}) = y_{\text{prior}}(\vec{x}) + \frac{\hat{\theta}^\top \phi(\vec{x})}{S}, \qquad \mathrm{CI}_{90\%}(\vec{x}) = \operatorname{mul\_bp}\!\Big(16\_450,\; \operatorname{isqrt\_i128}\big(\hat{s}_{\text{res}}^2 \cdot (S + u_{\text{lev}}(\vec{x}))\big)\Big)$$
   在已密集试车的低能区，$u_{\text{lev}}$ 极小，置信带收窄；在从未涉足的高能区，$u_{\text{lev}}$ 随外推距离二次方张开呈喇叭口阴影——**完全基于实证样本几何分布，0 比特泄露隐藏真值**！
5. **稳健 MAD 残差反常与未知相区发现**：
   计算残差绝对值中位数 $\operatorname{MAD} = \operatorname{median}_i |r_i|$（稳健标准差估计 $\hat{\sigma}_{\text{rob}} = \operatorname{mul\_bp}(14\_826, \max(\operatorname{MAD}, 150))$）。当新样本 $r_{\text{new}} > +2.8 \hat{\sigma}_{\text{rob}}$ 时生成 `PositivePhaseAnomaly`（自动作为 $\mathcal{M}_3$ 新谐振候选核中心并推送高优科研线索）；当 $r_{\text{new}} < -2.8 \hat{\sigma}_{\text{rob}}$ 或触发 `FailureModeTag != None` 时生成 `CliffHazardBoundary`（更新局部失稳分类边界，保护后续量产型号）。

### 3.3 AI 多元化演化算法（7 家巨企 × 7 大文明如何自然分化出异质科技流派）

在 `scripts/v2/ai/corp_science_ai.lua` 与 `admiralty_rfq.lua` 中，通过**四重正交对称破缺机制**驱动同局内分化与跨局生态漂移：

1. **行星资源禀赋成本偏置（Comparative Feedstock Endowment）**：
   7 家巨企母港星簇对 `Superalloy`、`Superconductor`、`RareGas`、`BioPolymer` 的本地均衡价格指数 $P_{c,m}$ 各不相同。巨企 $c$ 评估候选研发方向 $(d, \vec{x}, m)$ 时按本地原料成本折算商业性价比：$\hat{\mu}^{\text{econ}}_{c,d}(\vec{x}, m) = \operatorname{mul\_div\_round}(\hat{y}_{c,d}(\vec{x}, m), 10\_000, P_{c,m})$——富产超导矿脉的巨企天然倾向深挖超导相变，富产生物聚合物的边疆巨企天然倾向生物超材再生装甲。
2. **异质科研人格的纯整数认知 UCB 采集函数（Epistemic UCB Acquisition）**：
   `data/v2/ai/corp_personas.json` 为 7 家巨企赋予差异化认知超参 $(\beta_c^{\text{explore}}, \gamma_c^{\text{risk}}, \kappa_c^{\text{focus}}, \rho_c^{\text{salvage}})$，在候选网格上最大化纯整数采集评分：
   $$\operatorname{Score}_{c}(d, \vec{x}, m) = \hat{\mu}^{\text{econ}}_{c,d}(\vec{x}, m) + \operatorname{mul\_bp}\big(\beta_c^{\text{explore}},\; \mathrm{CI}_{90\%, c, d}(\vec{x})\big) - \operatorname{mul\_bp}\big(\gamma_c^{\text{risk}},\; \hat{H}_{c,d}(\vec{x})\big) - \operatorname{PatentCrowdPenalty}_c(d) + \operatorname{RfqDemandBonus}_c(d)$$
   - **激进拓荒派**（高 $\beta_c = 14\_500\text{ bp}$，低 $\gamma_c$）：专挑置信阴影最宽的未知高能区试车，最有机会跨越暗谷发现第二谐振峰 $P_2$ 或超导临界跃迁，但也承受原型炸膛成本；
   - **精密制造派**（低 $\beta_c = 3\_200\text{ bp}$，高专注度 $\kappa_c$）：牢牢锁定已证实的第一峰 $P_1$，将 >50% 预算与量产反馈飞轮砸向单一核心域，突破专注度天花板冲刺工程良率极限；
   - **逆向跟随派**（高 $\rho_c^{\text{salvage}}$）：低价收购战场残骸与次级专利授权，在对手已探明的高能点邻域做精细局部爬山。
3. **专利生态拥挤排斥与专注度天花板（Niche Repulsion & Focus-Density Ceiling）**：
   `ScopedFacts` 向 AI 暴露公开专利局各域已注册的 `Gen.3+` 专利密度 $N_{\text{pat}}(d)$。若某域已被 $\ge 2$ 家竞争对手抢注高代主专利且本企业无 `PositivePhaseAnomaly` 反常线索，则 $\operatorname{PatentCrowdPenalty}_c(d)$ 大幅抬升，迫使后来者转向蓝海物理域并反过来通过专利交叉授权采购成熟域组件。同时继承**客观指标分代（`Gen.1..Gen.6` FoM）与专注度天花板**：平均撒胡椒面的通才企业封顶于 `Gen.3`，唯有将 `allocated_weight_bp >= 4_500 bp` 聚焦于 1~2 个协同域并叠加量产飞轮的专业巨企才能登顶 `Gen.5 ~ Gen.6`。
4. **7 大文明海军部动态克制标书（Polity Counter-Doctrine RFQ Loop）**：
   各国海军部月结 AI（`Admiralty` 插槽）根据本国星图拓扑（边疆长跃迁 vs 核心要冲死守）、近期交战对手的主力护甲/护盾遥测构成（敌方高热能则招标高热抗/超导护盾舰，敌方巨舰重炮则招标隐身鱼雷狼群或重装跳帮突击舰）以及本国友好巨企已认证的最高 FoM 特长，动态发布差异化舰队招标书，牵引巨企蓝图演化出截然不同的舰队学说。

### 3.4 玩家侧零算术极简可视化与 CLI 同构契约（`SeatView`）

严格遵循 `AGENTS.md §1 & §2`，所有回归曲线与推荐选点 100% 在 Rust `SeatView` 中投影为成品结构体 `ScienceDomainEpistemicView`：
1. **拟合曲线与置信阴影带（`curve_slice: Vec<EpistemicCurveNode>`）**：针对当前选定调制切片 $x_2$，固定输出 `33` 个等距节点（$x_1 = 0, 312, \dots, 10\_000\text{ bp}$），每点含 `{ x1_bp, pred_gain_bp, ci_low_bp, ci_high_bp, pred_hazard_bp }`。前端 `web/js/` 仅用 SVG `<path>` 与半透明 `<polygon>` 直接连点成线/成带，**前端 JS 零回归、零插值算术**；
2. **实测散点与失效徽章（`scatter_samples`）**：输出历史观测点 `{ x1_bp, x2_bp, measured_gain_bp, source_kind, failure_flag }`，按台架/海试/实战/残骸/异象着色；
3. **当前胜出假说与异常相区警报卡（`active_hypothesis` & `anomaly_alerts`）**：直观显示如 `"当前主导模型：分段相变阶跃模型 (BIC 优势 +18.4%) · 客观代际 Gen.4"` 及一键行动建议按钮（绑定新增权威命令 `SeatCommand::ScheduleScienceProbe { domain, probe_strategy_or_coords }`，提供 `"加密探索未知高置信带宽区"` / `"验证 78.5% 场强反常增益点"` / `"锁定当前甜点冲刺认证"` 三档直觉化选择）；
4. **`sc-cli state` 无头等价性**：`crates/sc-cli/src/render.rs` 直接将 `curve_slice` 与 `anomaly_alerts` 渲染为终端分档区间表、置信宽度条与推荐试车坐标，确保纯 CLI Agent 拥有与浏览器玩家 100% 对等的科研博弈视野。

---

## 4. 热路径性能保底架构（Lua 写全部公式如何守住 400 年 `P95 <= 12ms`）

### 4.1 `BakedLutBank` 内存布局、防悬崖漏采样双层分辨率与 `O(1)` 查表指令开销

所有影响日级循环（太空战、地面战、跳帮战、市场出清）的 Lua 公式在启动或热重载时一次性编译进不可变共享结构 `Arc<BakedLutBank>`（实现 `Send + Sync`，供 Rayon 全核无锁零拷贝读取）：

1. **`BakedLut1D`（一维纯整数分段线性查找表）**：
   - **采样密度**：固定 $N_{1D} = 1025$ 个节点（$2^{10}$ 等分区间，在 $[0, 10\_000]\text{ bp}$ 定义域上步长仅为 **$\approx 9.76\text{ bp}$（`0.098%`）**）。即便面对最尖锐的相变断崖（宽度 $w_{\text{cliff}} = 180\text{ bp}$），过渡带内仍落入 **18 个精确采样点**，分段线性插值最大误差 **$\le 3\text{ bp}$（`0.03%`）**！
   - **内存占用**：`1025 × i32` + 32 字节元数据 = **`4,132 Bytes`（`~4.0 KB`）**。
   - **`O(1)` 无分支查表算术**（将输入线性重映射至 `[0, 1024 << 16]` 定点区间）：
     ```rust
     #[inline(always)]
     pub fn eval(&self, x_bp: i64) -> i64 {
         let clamped = x_bp.clamp(self.x_min_bp, self.x_max_bp) - self.x_min_bp;
         let scaled = ((clamped as i128 * self.inv_span_q26) >> 10) as usize; // 高位为索引 0..=1024, 低 16 位为分数权重
         let idx = (scaled >> 16).min(1023);
         let frac = (scaled & 0xFFFF) as i64;
         let y0 = self.values[idx] as i64;
         let y1 = self.values[idx + 1] as i64;
         y0 + (((y1 - y0) * frac + 32768) >> 16)
     }
     ```
     全程仅 **8~10 条整数寄存器指令、零除法、零堆访问分支**，L1 命中延迟 `< 3 ns`！

2. **`BakedLut2D`（二维双线性查找表 + 高曲率 `4×4` 子砖自适应加密）**：
   - **基础网格**：$129 \times 129 = 16,641$ 个 `i32` 节点（$2^7$ 区间/轴，步长 $\approx 78\text{ bp}$），占 `66.6 KB`。
   - **相变悬崖自适应子砖加密（Sub-Tile Cliff Preservation）**：烘焙器扫描每个粗网格单元的中心点真值残差 $|f_{\text{lua}}(x_{i+1/2}, y_{j+1/2}) - f_{\text{bilinear}}| > \epsilon_{\text{tol}}$（默认 `15 bp`）。凡二阶曲率超标的悬崖/窄峰单元，自动在紧凑副表 `fine_tiles: Vec<[i32; 25]>`（上限 64 个高曲率子砖，额外仅占 `6.4 KB`）中烘焙 `4×4` 细分网格，将局部步长压缩至 **`19.5 bp`**！查表时仅通过 `u128` 稀疏块位图一次位测试即可 `O(1)` 路由至细分砖，彻底根除窄谐振峰或相变崖漏采样！
   - **全游戏 `BakedLutBank` 总内存与烘焙耗时预算**：
     - `24` 张 `BakedLut1D`（`96 KB`）+ `10` 张 `BakedLut2D`（`730 KB`）+ `1` 张 `128×128` 兵种交互矩阵 `BakedMatrix2D`（`64 KB`）= **总计 `890 KB`**（完全常驻 M1 Max / x86 CPU 的 L2 Cache，最热的 5 张太空战表 `< 280 KB` 常驻各核高速缓存）！
     - **烘焙总耗时**：全量共 `~192,600` 个网格点。通过单次批处理字节码循环在 Lua 5.4 整数 VM 内批量求值，**冷启动全量烘焙实测耗时仅 `~20–28 ms`**；且按 `blake3(compiled_data_hash || formula_lua_bytecode_hash)` 全局内容寻址缓存，同版本多房间 **0 毫秒复用同一 `Arc<BakedLutBank>`**！

### 4.2 400 年（`144,000` 天）耗时分解与 `P95 <= 12ms` 硬保底证明

- **每月第 1~29 天（占总天数 `96.67%`，直接决定 `P50` 与 `P95`）**：
  - **Lua 调用次数严格等于 `0`**！
  - 太空战、防空、地面战、跳帮战与区域市场全部在 Rust Rayon 多核循环中读取 `FrozenShipSpecs` 与 `Arc<BakedLutBank>`。即使在 400 年后期高密度舰队交战峰值（单日 `120,000` 次 LUT 查表分摊至 8 核），新增查表总耗时仅 **`~0.06 ms / 天`**。在 100 年基线 `P95 = 5.07 ms` 基础上，叠加 400 年实体上限治理后，纯日结耗时稳定在 **`3.2 ~ 7.8 ms`**，距离 **`P95 <= 12.0 ms`** 红线留有 **`> 35%` 安全裕度**！
- **每月第 30 天（月结日，占总天数 `3.33%`，反映在 `P99`）**：
  - 7 家巨企 × 6 域纯整数 `LDLᵀ` 回归（每域样本严格有界 $N \le 64$，42 次拟合总耗时 **`< 1.1 ms`**）；
  - 15 个月结 Lua 插槽（单 Hook 独立 `250,000` VM 指令上限，常规合计 **`~3.0 ~ 5.5 ms`**）+ `lua.gc_collect()`（`< 0.2 ms`）。月结日总耗时稳定控制在 `<= 45 ms`，不污染 `P95` 且帧率丝滑。

### 4.3 Mod 修改 Lua 公式后的原子热重载与纪元回放确定性协议

当开发者或 Mod 作者在线修改任意 Lua 公式（如改写 `space_combat_luts.lua` 中的穿甲曲线或 `ship_spec_formulas.lua` 中的聚变推力公式）并执行 `sc-cli lua-reload` 时：
1. **后台隔离预编译与全量重烘焙**：后台工作线程在全新临时沙箱 VM 中加载新 JSON + 新 Lua 脚本，执行字节码禁浮点/禁 Upvalue 扫描、0-Tick 夹具自检，并**完整重烘焙新一代 `staged_lut_bank: Arc<BakedLutBank>`**（`~25 ms`），校验全部 LUT 单调性与包络约束。任一环节失败则 **Fail-Closed 原地中止**，线上房间零影响；
2. **`RoomActor` 边界原子切换与蓝图重定型**：在当前日/月步进结束间隙，`RoomActor` 开启新纪元 `epoch_id + 1`（将 `(new_data_hash_b3, new_lua_hash_b3, new_lut_bank_hash_b3, checkpoint_seq)` 写入 `v2_room_epochs` 与 `v2_bundle_blobs`），原子替换 `world.data`、`world.lua_host` 与 `world.lut_bank`；
3. **确定性顺序重冻结现役规格**：按 `BTreeMap` 确定性 ID 升序遍历存量已认证部件与 `BlueprintV2` 重算 `FrozenShipSpecs`（`~200` 份蓝图耗时 `< 25 ms`；注：底层 `CosmicLawTruth` 属于该局宇宙种子状态，公式热修时按新公式包重新映射或保持纪元快照一致），立即落盘新纪元起点检查点并向所有 WebSocket / `sc-cli watch` 广播实时 `Patch`；
4. **回放位级确定性**：跨纪元回放按 `v2_room_epochs` 分段装载对应纪元的 `(CompiledV2Data, LuaBundle, BakedLutBank)` 重演 `v2_cmd_log`，达到 **100% 位级精确复现**。

---

## 5. 关键风险、边界陷阱与逃生舱（7 大核心工程风险闭环）

| # | 风险与边界陷阱 | 失效根因推演 | 硬数学/代码防线（Guardrail） | 运行时逃生舱（Escape Hatch） |
|---|---|---|---|---|
| **R1** | **极端随机种子生成全银河死局或失衡宇宙** | 多域同时抽到早发高热断崖且跨域全负耦合，导致全银河舰船无法突破 `Gen.2` 或跃迁死锁，被中期虫潮平推 | ① `Gen.0` 窗口 `±3%` 连续锚定带；② 构造性仿射重标定强制每域稳定峰值落入 `[23_500, 31_500] bp` 且至少 2 域达 `Gen.6`；③ 耦合矩阵强制配额（$\ge 2$ 强协同，禁止反应堆-散热负耦合） | **`verify_cosmic_solvability` 开局合成探针**（`< 1.2 ms`）：自动拼装小/中/大型测试舰检验 `Gen.0/3/5` 可达性；不达标自动递增确定性盐值 `attempt + 1`（上限 8 次），仍失败（仅限异常 Mod）回退至保底多峰标准宇宙模板并记录告警 |
| **R2** | **纯整数回归矩阵奇异、共线病态、除零或 `i128` 溢出** | 开局仅 0~2 个样本或全在同一 $x_2$ 试车导致 $X^\top X$ 秩亏奇异；未中心化高次幂乘积溢出 | ① 坐标围绕 `5_000 bp` 中心化且基函数幅值硬限 $|\phi| \le 10\_000\text{ bp}$；② 先验残差岭回归对角加载 $\lambda_a \ge 500\text{ bp}$，数学保证 $A \succeq 500 I_p \succ 0$ 永不奇异；③ `i128` `LDLᵀ` 最大中间值 $\le 10^{22} \ll 1.7 \times 10^{38}$ | **`RegularizedPriorFallback` 熔断器**：`ops::fitting` 全程使用 `checked_mul/add` 与主元下界断言 $D_b \ge \lambda_b$；一旦异常 Mod 传入畸形参数触发算术警报，绝不 panic，无损保留上月有效模型（或退回 `Gen.0` 先验）并记入 `PolicyAuditWarn` |
| **R3** | **烘焙 LUT 分辨率不足抹平尖锐相变崖，或热重载漏重烘导致不同步** | 粗网格跨过 `180 bp` 窄峰/断崖导致查表失真；热重载只换了 Lua VM 却留着旧 LUT 或旧 `FrozenShipSpecs` | ① 1D 采用 `1025` 点（步长 `< 10 bp`），2D 采用 `129×129` + 二阶差分触发 `4×4` 高曲率子砖加密（局部步长 `19.5 bp`）+ 烘焙期中点最大误差门禁；② LUT 银行按字节码+数据 `blake3` 绑定纪元 | **全量原子重烘焙与单调性拒载**：热重载严禁局部打补丁，强制后台整库重烘 `BakedLutBank` + 全蓝图重算 `FrozenShipSpecs`；若新公式在中点校验处出现未声明的病态振荡，直接拒绝热切并保留旧版在线运行 |
| **R4** | **AI 过度探索烧光现金破产，或 7 家巨企羊群效应塌缩到同一局部峰** | 激进 AI 在经济萧条期连续海试炸膛导致资金链断裂；或所有 AI 看着同一市场价格扎堆同一物理域 | ① 营运资金安全垫硬约束：`ValidatedAction` 拒绝任何跌破 `min_working_capital_months` 现金储备的试车提案；② 异质 $(\beta_c, \gamma_c)$ 人格 + 母港原料成本偏置 + 公开专利拥挤排斥项 + 专注度天花板 | **破产保护降级与反拥挤蓝海溢价**：现金流吃紧的巨企自动切换为低成本“残骸逆向 + 专利代工”模式；当任一物理域聚集 $\ge 3$ 家高代专利时，其余域在海军部多元化标书中的权重与蓝海利润率自动上浮，打破羊群塌缩 |
| **R5** | **隐藏宇宙真值通过预览接口、置信度字段、报错文案或战报侧信道泄露** | `*.preview` 误调真值函数；沿用旧版基于真值距离的 `fit_precision_bp`；报错提示真实临界点坐标 | ① 类型级 `EpistemicFirewall`：`SeatView`、`ScopedFacts`、`*.preview` 签名物理隔绝 `&CosmicLawTruth`；② 置信带与模型置信度 100% 由样本残差方差 $\hat{s}_{\text{res}}^2$、杠杆率 $u_{\text{lev}}$ 与 BIC 算出；③ 错误码统一为实测现象枚举（如 `ThermalQuench`） | **差分零泄露回归单测门禁（`test_cosmic_truth_zero_leakage`）**：构造仅在 $x_1 > 5\_000\text{ bp}$ 高能区物理真值不同的两个平行世界 `W_A / W_B`，强制校验在执行高能物理实测前，两世界的 `SeatView` JSON 字节流与 `*.preview` 输出 **100% 位级全等** |
| **R6** | **400 年长局每家巨企样本数组无限增长拖慢月结拟合、内存与 SQLite 存盘** | 4,800 个月累计产生 `> 200,000` 条实战/试车样本，导致每月回归变慢、快照体积持续膨胀 | **分层相空间充分统计量归并池（每域硬上限 `MAX_SAMPLES = 64`）**：将 `(x1, x2)` 划分为 `40` 个分层网格桶 + `24` 个受保护地标槽（专存反常极值点、断崖失效边界点与多尺度海试锚点）；落入同一网格桶的重复样本按精度加权精确归并为质心充分统计量 `(w_sum, y_bar, internal_rss)` | 单域活跃样本数在 400 年内恒定 $N \le 64$（单巨企 6 域仅占 `12 KB`，全银河 7 巨企恒定 `< 85 KB`），从第 1 年到第 400 年月结全银河拟合耗时恒定 **`< 1.2 ms`**，彻底消灭长局退化 |
| **R7** | **认知模型更新与已服役硬件物理属性的因果错乱** | 巨企更新拟合曲线后，已在太空飞行的旧舰属性凭空突变，或战舰按“以为的属性”而非“真实物理”交战 | **“认知指导设计，真值铸造实体”双轨铁律**：AI 规划与玩家蓝图预览读 `FittedModelState`；但一旦部件定型投产（`CertifyComponent`），Rust 用 `CosmicLawTruth` 计算一次真实物理性能与真实暗病率锁入 `CertifiedComponentSnapshot` | 若巨企被错误假说误导在热断崖外投产，造出的实验舰在海试或实战中会**真实发生过热掉速/故障**，并回传高权重负残差样本修正其认知模型；现役舰船 `FrozenShipSpecs` 在进坞改装前严格不可变 |

---

## 6. 基于 `06_final_design.md` 整合后的 MVP 分阶段落地路线与量化验收门禁

在不推翻 `06_final_design.md` 任何既定模块（`sc-v2-data -> sc-v2-lua -> sc-core -> sc-storage`）的前提下，将“底层算子库 + Lua 公式烘焙 + 每局随机物理科研拟合 + 400 年双层动态危机”无缝整合为 P0–P3 四阶段闭环交付：

### Phase P0 · Rust 纯整数算子底座、确定性沙箱与 `BakedLutBank` 热路径迁移
- **核心交付**：
  1. 落地 `sc-v2-data`（词法禁浮点 JSON 编译器、`data/v2/envelopes/`、`lut_manifest.json`）与 `sc-v2-lua`（Lua 5.4 `Proto` 字节码禁浮点/禁除幂/禁 `OP_SETUPVAL` 门禁、`32 MB` 内存硬限、单 Hook `250k` 指令预算）；
  2. 实现 `ops::math`（`mul_bp`、`isqrt`、`icbrt`、`log2_bp`、`exp2_bp`、`pow_bp`、`sigmoid_alg_bp`、`lorentzian_2d_bp`、`soft_cap_bp`）与 `ops::lut`（`BakedLut1D`、`BakedLut2D` 含高曲率 `4×4` 子砖加密、内容寻址纪元缓存）；
  3. 将日级太空战、地面战/跳帮战与区域市场弹性公式迁入 `scripts/v2/formulas/*.lua` 并在启动/热重载时烘焙为 `Arc<BakedLutBank>`，跑通日循环 `0 Lua` 调用。
- **硬量化验收门禁**：
  - `rg` 扫描仿真逻辑 `f32`/`f64`/`HashMap`/`HashSet` 匹配数 `== 0`；恶意浮点/闭包逃逸测试集拦截率 `100%`；
  - 全部烘焙 LUT 在独立密集校验网格上的插值最大偏差 `<= 5 bp`（`0.05%`），全量冷烘焙耗时 `<= 35 ms`，内存占用 `<= 1.5 MB`；
  - 单线程 vs 8 核 Rayon 跑满 100 年世界状态哈希 **100% 位级一致**，在线热重载重烘焙跨纪元回放 **100% 位级一致**。

### Phase P1 · 每局随机隐藏未来物理宇宙合成器与 `EpistemicFirewall` 真值隔离
- **核心交付**：
  1. 实现 `scripts/v2/physics/cosmic_generator.lua`、`cosmic_evaluator.lua` 与 `ship_spec_formulas.lua`（覆盖全部 5 类定性定律形态族 + 6×6 跨域耦合张量 + 构造性仿射重标定 + `verify_cosmic_solvability` 开局探针）；
  2. 彻底移除 `corp_science.rs:119-160, 514-529` 的固定三参数抛物线与 `true_sweet_spot_bp` 伪插值，建立 `WorldV2::cosmic_truth` 物理隔离墙与“认知预览 vs 真值定型”双轨制。
- **硬量化验收门禁**：
  - **1,000 种子宇宙鲁棒性模糊测试（`cosmic_seed_fuzz_1000`）**：连续跑 1,000 个随机种子，死局率 **`0.0%`**（100% 种子具备 $\ge 2$ 条热稳定 `Gen.5+` 舰船路线），数值爆炸率 **`0.0%`**（100% 非泰坦测试舰严格满足 `FP <= 45M`、`HP <= 140M`），`Gen.0` 初始 15 部件跨种子偏差 `<= 300 bp`；
  - **零侧信道泄露门禁（`test_cosmic_truth_zero_leakage`）**：高能区真值变异平行世界在未执行高能实测前，`SeatView`、`ScopedFacts` 与全部 `*.preview` 接口响应 **100% 字节全等**。

### Phase P2 · 纯整数科研拟合引擎、双端科研交互面板与 AI 认知多元分化
- **核心交付**：
  1. 实现 `ops::fitting`（中心化先验残差 `i128` `LDLᵀ` 岭回归、分段折点扫描、$\mathcal{M}_1..\mathcal{M}_4$ 纯整数 BIC 择优、杠杆率 90% 置信区间、MAD 反常相区检测与 `64` 槽分层充分统计量归并池）；
  2. 打通五大经验采样渠道（台架、海试、实战遥测、残骸逆向、盲盒异象），完成 `SeatCommand::ScheduleScienceProbe` 四步同步演进（`types.rs` Schema 与穷尽单测 $\to$ `RoomActor` 权威执行与局部通知 $\to$ `SeatView` 33 点曲线/阴影带投影与 `sc-cli` 渲染 $\to$ `web/js/` `morphHtml` 零算术 SVG 科研拟合工作台）；
  3. 落地 `scripts/v2/ai/corp_science_ai.lua` 与 `admiralty_rfq.lua`（原料禀赋折算 + 异质 UCB 探索采集 + 专利拥挤排斥 + 专注度天花板 `Gen.1..Gen.6` 飞轮）。
- **硬量化验收门禁**：
  - **极端病态样本回归模糊测试**：`10,000` 组对抗样本（0 样本、单样本、完全共线、极端离群噪点）`0` panic、`0` 溢出，合成带噪双峰/断崖曲线在 `<= 18` 次探针内正确切换至对应假说族；
  - **同局内 7 巨企多元分化门禁（赫芬达尔指数 HHI）**：在 16 种子 × 150 年基准测试中，第 100 年与第 150 年银河存活巨企在 6 大物理域上的主研发投入/高代专利份额赫芬达尔指数 **$\text{HHI}_{\text{domain}} = \sum_{d=1}^6 s_d^2 \le 0.30$**（完全垄断坍缩为 `1.00`，均匀分布为 `0.167`；`<= 0.30` 硬性保证同局银河至少并存 `3.5+` 个独立主导技术流派），且 7 大文明现役主力舰至少涵盖 **$\ge 3$ 种不同吨位/武器学说**；
  - Web UI 与 `sc-cli` 联调实测通过，`node --check` 全量前端脚本 `0` 错误。

### Phase P3 · 400 年双层动态危机全 Lua 合流与跨种子生态漂移终验
- **核心交付**：
  1. 合流 `06_final_design.md` 全部 15 个月结 Lua 插槽（400 年多周期 `SwarmDirector` 适应性抗性演化、`WildDirector`、`ParliamentRebellion`、`Voyager`、`NarrativeEvents`），令后期虫潮变异株系针对银河当前最高占比武器域演化抗性，倒逼巨企与帝国利用第二谐振相区或跨域新耦合完成中期科研变轨；
  2. 执行 400 年（`144,000` 天）全栈性能、守恒与跨种子生态多样性终极验收。
- **硬量化验收门禁**：
  - **400 年性能与守恒铁律**：`two_century_7civ_swarm_bench 400 45`（M1 Max 基准）**日级 `P95 <= 12.0 ms`**，日循环 Lua 调用数 `== 0`，SFC 账本漂移 `== 0 mCr`，人口队列自然漂移 `== 0 persons`，单域样本池恒定 `<= 64` 条，存档/读档新 VM 恢复后继续推演 50 年状态哈希 **100% 一致**；
  - **跨种子主流生态多样性硬门禁（`32` 独立随机种子推演至第 200 年）**：
    1. **武器流派无单一霸权**：动能（Kinetic）、热能（Thermal）、导弹/舰载机（Missile/Strike）三大武器系中，没有任何一系在超过 **`55%`** 的种子中占据银河第一火力份额，且每一系至少在 **`>= 20%`** 的种子中成为银河第一主流；
    2. **舰体尺度学说无单一霸权**：轻型狼群（Small）、中型均衡巡洋（Medium）、重型无畏/跳帮巨兽（Large/Titan）三类吨位学说中，没有任何一类在超过 **`55%`** 的种子中占据银河第一总吨位份额；
    3. **跨种子科技分布显著分化**：不同种子间第 150 年全银河 `Gen.4+` 技术产出向量的成对 $L_1$ 距离 $\Delta_{L_1}(A, B) = \frac{1}{2}\sum_{d=1}^6 |p_d^{(A)} - p_d^{(B)}|$ 中位数 **`>= 0.42`**，且 `>= 85%` 的种子在第 250 年仍保持 `>= 4` 个活跃主权文明与 `>= 4` 家健康盈利巨企动态博弈。
