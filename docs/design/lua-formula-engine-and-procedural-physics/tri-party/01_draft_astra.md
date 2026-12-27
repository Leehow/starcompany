# StarCompany V2 · 独立架构初稿

## 1. 核心论点与边界裁剪

**把宇宙看作一台只能通过付费实验查询的黑箱，把科研看作对黑箱的局部系统辨识，把舰船设计看作带不确定性的约束优化。** 三者必须拥有独立的数据结构、访问权限和生命周期。

当前 `corp_science.rs:119–160,514–529` 的根本问题是认知状态直接依赖真值。删除 `prior → truth` 插值及其派生置信度。即使投入无限研发经费，没有有效观测也不能获得知识。

确立三层所有权。

| 层 | 允许拥有 | 禁止拥有 |
|---|---|---|
| JSON | 常量、量纲、目录、先验范围、预算、FoM 阈值、文本 | 表达式、条件分支、计算顺序 |
| Lua | 定律生成、未来公式、实验设计、拟合策略、代际评价、全部游戏决策 | 世界写权限、任意真值查询 |
| Rust | 确定性算子、已知物理、批执行、资源守恒、事务、安全边界 | 未来技术收益函数、科研路线、AI 偏好 |

进一步拆分现有 `ship/physics.rs`。质心、惯量、牛顿引力、剪切载荷留在 Rust。重力舒适度、效率惩罚、特殊龙骨减载、舰级经济收益移入 Lua。`heat_diss >= heat_gen` 是稳态约束，瞬态超载必须通过热容量积分结算。

**拒绝四项复杂度**：通用 Lua→机器码编译器、任意维度稠密 LUT、每艘船独立科研模型、试图从有限样本唯一恢复任意隐藏公式。首版仅支持低维局部规律、有限组合、显式相区与有界近似。

## 2. 整体架构与模块契约

```text
data/v2 + mods                 scripts/v2 + mods
     │                              │
     └────── CompiledV2Data ────────┘
                  │
          PolicyHost / Lua VM
          ┌───────┴────────┐
       TruthHost         SeatHost
          │                 │
    CosmicLawTruth     ScopedFacts
          │                 ↑
    BakedUniverse      PrivateScienceBook
          │                 ↑
    FrozenShipSpecs    ObservationBroker
          │                 ↑
    Rayon Batch ────── paid outcomes
          │
    ValidatedAction → WorldV2 → SeatView
```

建议新增模块，保持现有 crate 依赖方向。

```text
sc-v2-data/src/{units,priors,bake_schema}.rs
sc-v2-lua/src/ops/{fixed,fit,lut,plan,rng}.rs
sc-core/src/v2/
  cosmos/{truth,bake,epoch}.rs
  science/{observation,book,experiment}.rs
  kernel/{geometry,graph,batch,conservation}.rs
  projection/science.rs
scripts/v2/
  cosmos/{generate,coupling}.lua
  laws/{propulsion,power,thermal,keel,weapons,bio}.lua
  science/{hypotheses,fit,experiment,generation}.lua
  ai/{portfolio,design,licensing}.lua
  directors/{regional,galactic}.lua
```

核心接口建议如下。

```rust
trait TruthHost {
    fn generate(&self, seed: LawSeed, p: &Priors)
        -> Result<PrivateLawSet>;
    fn bake(&self, laws: &PrivateLawSet, req: BakeRequest)
        -> Result<BakedUniverse>;
}

trait ScienceHost {
    fn update(&self, facts: &ScopedFacts, book: &FitView)
        -> Result<KnowledgeProposal>;
    fn decide(&self, facts: &ScopedFacts, book: &FitView)
        -> Result<Vec<ActionIntent>>;
}

fn fit_segment(points: &[Point], cfg: FitConfig)
    -> Result<SegmentFit>;
fn execute(plan: &BatchPlan, input: &BatchInput)
    -> Result<BatchDelta>;
```

`TruthHost` 与 `SeatHost` 使用独立 VM、模块白名单和能力集合。禁止共享 Lua table、闭包、RNG、缓存及日志。`WorldV2` 私有持有 `CosmicLawTruth`，企业仅持有 `ScienceBook[(corp,domain)]`。Rust 校验提案的权限、样本来源、预算与数值边界，再原子提交。

| 领域 | Lua 直接求值时机 | Rust 热执行产物 |
|---|---|---|
| 推进、反应堆、龙骨 | 设计、认证、突破 | 静态规格、负载曲线 |
| 装甲、护盾、武器、EW | 开局、法则变化 | 穿透矩阵、热响应 LUT |
| 生物、生产、市场 | 配方变化、月结 | 批量生产与报价计划 |
| 科研、专利、税收、外交 | 实验完成、月结、事件 | 经校验的动作与账本分录 |
| AI、战争疲劳、危机 | 周/月、阈值事件 | 决策队列、批量效果计划 |

## 3. 核心算法、数据结构与正确性不变量

### 3.1 每局宇宙生成

令 `Q=10000`，全部输入按量纲归一化。Lua 通过宿主调用 `mul_q(a,b)=round(a*b/Q)`、`div_q`、`isqrt`、`pow_bp`。Lua 原生整数仅承担受限索引和控制流，宽乘积由 Rust checked `i128` 完成，禁止依靠 Lua 整数回绕。

定义基础形状，以下乘除均按定点语义。

```text
ramp(x,t,w) = clamp((x-t)/w,0,1)
peak(x,c,w) = max(0,1-((x-c)/w)²)
```

Lua 按域抽取不同结构。

- **磁约束推进** `F=a·x^p·(1-b·ramp(x,t,w))`，高负载出现热崖。
- **超导相变** `F=a+b·I(T<Tc)·ramp(J,j,w)`，温度改变可用机制。
- **双峰谐振** `F=a+b·peak(x,c₁,w₁)+d·peak(x,c₂,w₂)`，峰间保留低效暗区。
- **尺度效应** `F=(a·L²+b·L³)/(c+d·L³)`，质量与表面收益竞争。
- **跨域耦合** `Fᵢ'=Fᵢ·clamp(1+k·uⱼ,l,h)`，例如低温供能增强护盾但挤压推进功率。

每局先抽取共享环境与稀疏耦合图，再抽取各域族及参数。首版每域最多两个输入、两条入边，耦合读取同一时刻的基础输出，禁止同帧递归。

`LawSeed = derive(rng_secret,map_seed,epoch,domain,attempt)`。生成后执行三重约束：

1. Gen.0 安全工作区使用公共基线，所有文明至少拥有一条原料可达、能源热量闭合、成本可支付的建造与实验路径。
2. 对最终离散表逐项验证值域、指定区间单调性、功率与质量约束。非泰坦最终聚合结果含增益后强制 `FP≤45M, HP≤140M`，超界设计拒绝认证。
3. 用固定探针舰队验证至少两条可行路线与一个具有实质收益的前沿。最多重抽 16 次，失败进入已验证的安全宇宙族并记录原因。

有限探针只能证明所列见证路径可行。无法证明任意 Mod 或所有经济演化永不死锁。

### 3.2 真实观测与整数拟合

```rust
Observation {
    id, epoch, domain, source, regime_hint,
    x: [i32; 2], y: Option<i64>,
    failure: FailureCode, noise_bp, provenance
}
```

台架、海试、实战、残骸、谍报、异常分别配置成本、可见字段、噪声与可靠度。先冻结实验条件并扣费，再由权威执行器采样。使用独立事件 RNG 生成有界整数噪声。重复转载按 `provenance` 去重。失败样本进入失效率模型，禁止将测量缺失填成零。

Lua 维护常数、线性、折线、双峰、阶跃候选，Rust 提供加权矩、分段搜索、残差分位数及直方图算子。首版一维局部回归：

```text
S=Σw     X=Σwx     Y=Σwy
XX=Σwx²  XY=Σwxy
D=S·XX-X²
b=round(Q·(S·XY-X·Y)/D)
a=round((Q·Y-b·X)/(Q·S))
ŷ=a+round(b·x/Q)
```

`D≤Dmin` 退回加权均值。输入预缩放，`n≤256,w≤100,x,y≤10000`，逐级 checked 运算。二维优先按第二变量分箱，避免直接求逆病态矩阵。

每季度以固定时间顺序划分训练、选模、校准样本。Lua 最小化 `加权验证MAE + λ·参数数 + μ·断点数`。每相区输出校准残差绝对值的 90% 分位数作为经验预测带，样本不足 20 个则显示“未知”。外推区禁止沿用窄带。

连续三个独立观测超带且残差同号，触发异常复测，增加断点或新候选。保留旧模型直到新模型验证误差显著下降。**置信带描述预测误差，不承诺识别隐藏真值。**

### 3.3 AI、代际与玩家交互

每家巨企按可负担实验集合计算：

```text
Score = 预期利润 + β·预测带宽
      + γ·未覆盖相区价值
      - α·失败损失 - 资源影子成本 - 实验费用
```

各项先统一为 `mCr`。Lua 根据资源禀赋、订单、现金储备、历史结果动态调整权重。七文明通过采购合同、战略需求、出口限制影响企业收益。保守型重视收益下界，探索型购买未知相区信息，逆向型偏好可复现实物。每月科研支出受可用现金与最低运营储备双重约束。

`Gen = max{g | certified_FoM ≥ threshold[g]}`，FoM 由 Lua 在标准任务工况计算，计入可靠度、成本、质量与持续输出。专注度 `H=Σshareᵢ²` 与量产有效反馈共同限制工艺成熟度，宽泛投入在标准资源条件下约停于 Gen.3，专精仍需实测达标。专利出售认证工艺与授权观测，禁止直接出售真值或全域模型。

`SeatView.science` 输出已投影散点、曲线折线、阴影多边形、异常标签、推荐实验及成本/收益区间。玩家只需选择“稳健改良／异常复测／跨区探索”。JS 仅绘制和发送命令。

## 4. 热路径、纪元与逃生舱

**定义烘焙后的离散函数为该纪元的权威物理语义。** 实验、实战、认证共用同一求值器，消除 Lua 原函数与日级近似之间的双轨偏差。

1D 使用 257 个 `i32`，2D 使用 `65×65`，分别占 1,028 B、16,900 B。128 条曲线与 64 张矩阵合计约 1.16 MiB。阶跃显式分区，连续区用整数线性或双线性插值，最终一次舍入。组合计划限定 32 个算子、无循环、无动态分配。舰船仅缓存规格及表索引。

启动烘焙目标 ≤500 ms，局部突破 ≤20 ms，均为待测预算。预编译新 `Arc<BakedUniverse>`，依赖键覆盖 Lua 传递依赖、JSON、算子 ABI、法则版本与网格。依赖不明全量重烘。日界写入 bundle、epoch、checkpoint 后切换。普通突破更新企业工艺，不重抽宇宙。法则改变时旧观测按 epoch 隔离，旧存档保留原 bundle。

Rayon 只读冻结快照，按稳定实体键合并 `BatchDelta`，统一处理资源竞争与舍入余量。每次提交验证 `ΣΔmCr=0`、自然人 cohort 漂移为零。

| 具体失效 | 检测与回退 |
|---|---|
| 极端宇宙全域不可行 | 见证路径失败即重抽，耗尽进入安全族 |
| 回归奇异或溢出 | 拒绝该候选，恢复上次有效模型 |
| 窄峰被网格抹除 | 强制声明临界点，分区加密，超预算拒绝加载 |
| 热重载遗漏依赖 | 全量与增量产物摘要对照，失败保留旧纪元 |
| AI 烧光现金或群体锁峰 | 运营储备硬约束，独立探索流与有预算的周期异区实验 |
| 预览、报错、战报泄密 | 私有规格隔离，预览只用拟合模型，固定错误码、量化战报，禁止免费探针 |
| 长局样本膨胀 | 每企业每域 256 条分层保留，旧数据压缩为固定分箱统计，校准集独立更新 |
| 月结尖峰掩盖于 P95 | 拟合按企业分日调度，固定工作量顺序，另测 P99 与月结最坏日 |

## 5. 待文献与开源核验

1. 自适应实验、异方差与删失观测下，分区残差带的覆盖率何时失效？
2. 定点分段回归与整数单调样条在尖峰、低样本区的精度及溢出上界。
3. 面向任意 Lua Mod，声明断点与有限采样能否提供可接受的近似误差契约？
4. 具有专利扩散和资源约束的多主体探索，何种信息共享强度会导致策略塌缩？
5. 权威服务器与本地单机分别能保证多强的真值隔离？拥有存档及进程读取权的玩家无法获得绝对保密保证。

## 6. MVP 分阶段门禁

以下均为建议验收目标，尚未执行。

| 阶段 | 交付与硬门禁 |
|---|---|
| **P0 算子与边界** | 迁移一条推进、一条穿透公式。现有 312+ 测试及 release benchmark 构建通过。百万组整数边界对照零差异，非法输入零静默回零。 |
| **P1 隐藏宇宙与真实科研** | 两域、四族、一条耦合、台架与海试。10,000 种子见证路径通过率 100%，安全回退率 <1%。双峰覆盖实验中第二峰检出率 ≥90%，单峰误报 ≤5%。固定观测替换真值后企业预测逐字节不变。 |
| **P2 六域与七企生态** | 全观测渠道、FoM、专利、企业决策和玩家曲线。固定 64 种子跑 100 年。以七企主要研发支出方向计算 `HHI=Σ(nᵢ/7)²`，至少 75% 对局 HHI≤0.40。固定预算对抗评测中，武器、船型、前沿各自至少三类夺冠，任一类占比 ≤60%。 |
| **P3 400 年与双层危机** | 区域危机按供应链、战争、人口压力触发，银河危机按跨域扩散与长期失衡触发，均由 Lua 决策。M1 Max 七文明完整 144,000 日，P95≤12 ms、P99≤80 ms，日内逐舰 Lua 调用为零。单线程/多线程及跨纪元存读摘要一致，资金与人口漂移为零，非泰坦越界为零。 |

最终增加一项因果验收：固定地图、资源、AI 偏好，仅替换宇宙法则，再固定宇宙仅替换实验历史。前者必须改变标准任务的最优技术组合，后者必须改变企业的认知与投资路径。由此分别验证**宇宙差异**与**知识差异**确实驱动玩法，避免用随机 AI 性格掩盖固定科技树。