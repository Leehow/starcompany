# StarCompany V2｜独立架构盲稿

## 1. 核心论点与边界裁剪

**把星球定义为生产条件，把公司定义为经济决策主体，把市场定义为有限购买力与有限实物之间的分配器，把政权定义为规则制定者与财政主体。**

最重要的设计决定有三个。

1. **产能、产量、销量、回款必须独立。** 企业有能力生产，不代表值得生产，更不保证卖出。竞争优势应通过库存周转、现金积累、再投资逐月放大。
2. **生产与采购错开一个月。** 本月使用期初库存生产，本月采购供下月使用。由此消除能源、矿物、中间品相互依赖造成的联立求解、循环购买和虚假出清。
3. **产权与生产地点分离。** 收购改变剩余索取权和经营控制权，矿藏、工厂、工人及地方税籍留在原星球。跨星集团由此自然形成，地方保护也有真实利益基础。

拒绝逐工人模拟、连续股票交易、动态通用均衡求解、逐船货运、集团合并报表递归计算、无限银行信用。首版每星每行业保留一个运营法人，竞争发生于跨星同业之间。资本连续增长，`level` 降级为展示指标。

## 2. 整体架构与模块契约

以 `crates/sc-core/src/v2/` 为根，保留 `PlanetDevelopment.firms`，扩展现有法人，避免维护两套企业状态。

```text
Web / sc-cli / AI
        │ SeatCommand
        ▼
RoomActor::execute_seat_command
        │ 权限、预算、政策、合同
        ▼
World ──┬─ daily.rs       船坞/即时采购/价格插值
        └─ economy/month.rs
             │ 冻结规则、产权、航路、期初库存
             ├─ production.rs  并行用工与生产计划
             ├─ demand.rs      预算及采购需求
             ├─ clearing.rs    国内竞争→双边剩余贸易
             ├─ settlement.rs  货权、现金、税、损益
             ├─ ownership.rs   分红、投资、收购、重整
             └─ audit.rs       守恒检查→原子提交
                       │
                 projection.rs
                       ▼
                  SeatView
```

核心新增契约，以下为 Rust 类型草案。

```rust
type FirmKey = (PlanetId, FirmSector);
type Basket = [Milli; 10];

struct PlanetResourceEndowment {
    geological: [Milli; 4],
    recoverable: [Milli; 4],
    extracted: [Milli; 4],
    flow_cap: [Milli; 4],
    renewable: [bool; 4],
}

struct FirmOwnership {
    shares: BTreeMap<Shareholder, u16>,
    controller: Option<Shareholder>,
    takeover_cooldown: u16,
}

struct LocalIndustryPolicy {
    rebate_bp: [u16; 8],
    subsidy_budget: [Milli; 8],
    import_levy_bp: u16,
    takeover_veto_until: u64,
}

struct DomesticMarketClearing {
    fills: Vec<Fill>,
    unsold: BTreeMap<FirmKey, Basket>,
    unmet: BTreeMap<BuyerId, Basket>,
    next_prices: Basket,
}
```

`DomesticFirm` 增加 `capital, capacity, tfp_bp, inventory, inventory_cost, debt, ownership, loss_streak, operating_state`。商品内部使用固定序号 `GoodId`，边界映射现有字符串。

```rust
fn plan(s: &MonthSnapshot, id: FirmKey) -> FirmPlan;
fn clear(s: &MonthSnapshot, plans: &[FirmPlan])
    -> Result<DomesticMarketClearing, EconomyError>;
fn settle(w: &mut World, delta: MonthDelta)
    -> Result<(), EconomyError>;
```

Lua 只在规则加载时生成版本化 `EconomyRules`，校验配方、范围及商品覆盖，月界切换，存档记录规则哈希。并行阶段只读，提交按稳定 ID 排序。

新增四组 `SeatCommand`，复用既有项目、补贴、税率与外交命令。

- `SetIndustryPolicy { planet, policy }`
- `SetSourcingPlan { good, mode, supplier, qty, max_delivered, months }`
- `SubmitEquityOffer { target, share_bp, price, expires }`
- `ResolveIndustrialDeal { deal_id, decision }`

`SeatView` 增设 `PlanetIndustryView`、`FirmView`、`MarketBreakdownView`、`DealView`。领主看税基、就业、物价与政策代价，B 看含运费报价、履约、权益及供应风险。Web 与 CLI 共用 Rust 算出的排名、差额和拒绝原因。

## 3. 核心算法与正确性不变量

### 3.1 禀赋、资本与用工

令 \(B=10000\)，所有乘除以 `i128.checked_*` 实现，非负量向下取整，成本预算向上取整。下式比例均按 bp 实现。

不可再生资源累计采出量 \(X\)、地质总量 \(G\)、已解锁可采总量 \(R\) 满足：

\[
0\le X\le R\le G,\quad r=R-X
\]

勘探提高 \(R\)，技术提高 TFP 或可采比例。月自然供给上限：

\[
N=\begin{cases}
\min(r,\lfloor F r/(r+H_r)\rfloor),&耗竭型\\
F,&可再生型
\end{cases}
\]

其中 \(F\) 为环境或工程流量上限，\(H_r\) 为半衰储量。若存在独立矿权开采，所有使用者共用同一储量扣减器。

企业设备资本 \(K\)、安装规模 \(S\)、效率 \(E\)、实际工人 \(L\)、满载人数 \(L^*\)：

\[
Q_{tech}=\left\lfloor
S\frac{K}{K+H_K}\frac{E}{B}
\min(1,L/L^*)\right\rfloor
\]

\[
Q=\min(N,Q_{tech},Q_{input},Q_{plan})
\]

加工行业去掉 \(N\)。`Q_input` 逐配方取可生产批次最小值，`Q_plan=max(0, 预测销量+目标库存−期初成品)`。多产品工厂共享设备工时，按缺货比例分配，禁止重复使用全部产能。

本地可用劳动由人口扣除征兵、船坞实际占用及其他固定岗位得到，遵守 Charter 保留规则。企业按可支付工资申报岗位和工资上限，降序录用，同档最大余数分配。下月基准工资按岗位缺口调整，月变动限 ±5%。先锁工资再生产，零工资预算则停工。

建议配方覆盖：

| 行业 | 产品 | 主要投入 |
|---|---|---|
| Mining / EnergyGrid / AgriFood / RareGas | 四种上游品 | 劳动、资本，按配方消耗能源等 |
| HeavyAlloy | alloys、armor_plate | minerals、energy、alloys |
| HiTech | composites、superconductors | minerals、rare_gas、energy、alloys |
| LightConsumer | consumer_goods | food、composites、energy |
| LuxuryAtelier | luxury_goods | consumer_goods、rare_gas |

能源保留无需商品投入的基础生产路径。装甲板消耗合金必须扣除真实库存。

### 3.2 国内竞争与销售配额

采用**按目的地到岸成本排序、预算约束、同价同比例分配的月度批量采购**。每个商品单独处理。

卖方单位报价：

\[
a_i=\max(p_{floor},MC_i(1+m_i))
\]

`MC` 使用加权库存投入成本、单位正常用工成本及耗竭成本。加价率由库存覆盖月数调整，初始范围 `−10%…25%`，允许清仓亏卖。实际折旧另计，避免重复扣除。

目的地 \(j\) 到岸价：

\[
d_{ij}=a_i+hop_{ij}f_g+
\lfloor a_i(b_{ij}+t_{ij})/B\rfloor
\]

不可达或封锁航路不生成边。\(b\) 为跨星地方壁垒，\(t\) 为跨国关税。航路变化时缓存 BFS 跳数。

需求分四档，档内按目的地轮换起点：

1. 居民基础口粮、能源及维持最低生产的补库。
2. 已付款锁单、船坞及舰队补给合同。
3. 普通企业补库、居民消费、B 现货采购。
4. 扩产、奇观及奢侈消费。

居民委托零售企业采购并核销最终消费，政府委托承包企业采购。所有需求先分配真实预算，禁止跨商品重复使用余额。

对每个买方按 `(到岸价, supplier_id)` 扫描，同价卖方剩余量 \(s_i\)，买方余额 \(C\)，剩余需求 \(D\)：

\[
q=\min(D,\sum s_i,\lfloor1000C/d\rfloor)
\]
\[
x_i=\lfloor qs_i/\sum s_i\rfloor
\]

余量依余数降序、ID 决胜分配。逐笔复核含税取整后的预算，超额缩量。成交以各自报价结算，企业销量为全部 `Fill.qty` 之和。定向合同限制候选集，控股直供仍须支付并占用库存。

国内完成后，剩余库存与未满足且有预算的需求仅沿已探明、有效双边条约边匹配。禁止经第三国自动转口；国际 `MarketBook` 仅作统计。

参考价采用成交量加权价与短缺信号：

\[
p'=\operatorname{clamp}_{[0.92p,1.08p]}
\left((3p+VWAP)/4+p(D-S)/(10\max(D+S,1))\right)
\]

无成交用旧价替代 `VWAP`，长期价格限制在基准价 `0.25…4` 倍。滞销进入库存，超过三个月目标库存停产，易腐品按规则报损。价格上限触发且持续缺货必须报警。

按目的地、商品缓存报价排序，复杂度约 \(O(GP^2\log P+Fills)\)，\(G=10,P\le80\)。同地同档同限制需求合并，避免为每家买方重复排序。

### 3.3 资金流与单星闭环

建议新增 `AccountId::DomesticFirm(PlanetId,FirmSector)`，上限为运营星槽位数乘八。原 `cash` 为账本投影缓存。旧池迁移按已有现金权重最大余数拆分，差异显式报告，不补印。旧账户清零后停用；旧股东不能因槽位复用继承新企业权益，法人引用附 `generation`。

| 付款方 | 收款方 | 对应事项 |
|---|---|---|
| 企业 | Households | 工资 |
| Households | 零售企业、Polity | 最终消费、消费税 |
| 买方企业 | 卖方、物流企业、LocalAdmin、Polity | 货价、运费、壁垒、关税 |
| Polity / LocalAdmin | 承包企业、B、受扶持企业 | 工程、军购、补贴 |
| 企业 | Polity / LocalAdmin | 行业税及地方分成 |
| 企业 | 股东账户 | 分红 |
| 收购方 | 原股东 | 股权对价 |
| 债权人 ↔ 企业 | 对方账户 | 实贷与偿付 |

物流服务可由目的地既有企业承接。工程款按实物投入里程碑释放，缺料暂停，领主账户永远没有商品货权。

成本按移动加权法随售出结转：

\[
\pi=Revenue-COGS-闲置工资-折旧-利息-报损
\]
\[
Tax=\max(0,\pi)\tau,\quad Net=\pi-Tax
\]

生产工资进入成品成本，闲置工资当期费用化。折旧减少资本账面价值，不转走现金。税款不足登记应付，债务与债权镜像。股息不超过正净利的 30% 和扣除两个月运营预算后的可用现金。

**封闭经济最大风险是财政和企业持续储蓄抽干居民购买力。** 母星配置由目标消费向量反推各配方总产量，初始化两个月投入库存、工资周转金及居民消费金；财政设置超储部分自动购买公共服务的默认规则，承包商向居民支付工资。财政回流与股息形成持续现金循环。全部初始化经 `Genesis`，常规月结禁用 `External`。

每次提交检查 I1–I4，并追加商品恒等式：

\[
Inv_{end}=Inv_{start}+Produced+Imported
-Inputs-FinalUse-Exported-Loss
\]

跨国汇总进出口抵消。任何检查失败整批拒绝，保留月初状态及首个冲突分录。

### 3.4 扩张、吞并与地方博弈

连续三月盈利且利用率 ≥85%，使用超额现金的 25% 购买扩产配方，材料到齐才增加 \(K,S\)；低利用率优先技改。连续亏损三月削减岗位，六个月进入 `Distressed`。

```text
Operating → Distressed → Offer → Review → Controlled
                 └→ Insolvent → Restructure / Liquidate
```

估值取 `max(清算净资产, 24×近六月平均正经营利润)`。每行业按现金实力和困境程度分别排序，每集团每月最多一案。收购资金必须覆盖对价及两月周转金。

股权总和恒为 `10000 bp`，超过 50% 控股。首版只允许独立母公司、B 与居民持股，子公司不得继续持股，禁止循环控制。收购保留目标现金、库存、负债及税籍。清算依次偿还工资、税债、其他债权，余额分股东，未偿债务同步确认损失，账户归零关闭。

至少三家同业时，交易后集团国内产能占比不得超过 60%，且保留两个独立控制方。单星豁免集中度检查。救助失败的关键行业允许以真实财政出资重整。

地方 AI 每季度评估就业、税基与到岸价。失业率超过 15% 且本地企业困境时，先减地方税份额，再动用地方可支配现金补贴，最后启用最高 15% 输入壁垒。当地价格高于全国 20% 连续两月自动降档。否决令最长六月，消耗政治支持。B 可提交保就业、扩产或长期采购承诺换取解除否决，违约扣预存保证金。

## 4. 关键风险与逃生舱

| 失效场景 | 精确处理 |
|---|---|
| 单星能源断链 | 保留基础能源路径、两月投入缓冲，优先恢复关键补库 |
| 多地买方排序偏置 | 月序轮换，同价最大余数分配，统计长期份额偏差 |
| 财政囤积导致通缩 | 监控居民购买力覆盖月数，触发有预算的公共服务采购 |
| 库存成本与现金混算 | 独立记录库存价值、损益及现金流，禁止折旧扣现 |
| B 日内采购重复卖货 | 即时交易同步扣减可售库存，月结冻结前合并已履约记录 |
| 收购后恶意断供 | 关键品最低国内供货义务，违反则暂停新收购及直供优先权 |
| 条约关闭或战争封锁 | 未履约交易重新验证，释放预算，已交割交易不回滚 |
| 定点溢出及碎额套利 | 限制单价、数量和乘积，累计舍入尾差，禁止零价正量成交 |

## 5. 待文献、开源实现及仿真核验

1. 成本排序与比例分配在异质运输费用下的长期集中度偏差，是否需要有限的需求替代弹性。
2. `K/(K+H_K)` 与耗竭曲线叠加后，资本回收期和资源寿命的可玩区间。
3. 一个月生产时滞下，库存目标 `1–3` 月、价格月限幅 `4–12%` 对周期振荡的影响。
4. 封闭货币存量下财政回流、居民储蓄与企业分红的稳定区域。
5. 集中度上限 `50–75%` 与收购冷却 `6–24` 月能否同时保留有效并购和长期竞争。

## 6. MVP 分阶段与硬验收

| 阶段 | 交付 | 硬门槛 |
|---|---|---|
| Phase 0 | 独立账户、旧档迁移、储量、配方、库存、双重记账 | 十种商品均有生产及消费路径；迁移现金差额为零；随机交易十万次 I1–I4 零失败 |
| Phase 1 | 单星闭环、多星出清、工资、税收、工程及 B 采购 | 32 种子单星关闭外贸运行 120 月，十品每月正产出、基础需求满足率 100%、零欠薪、零外部注资；多星低到岸成本企业获得更多有效订单 |
| Phase 2 | 自主投资、股权、地方保护、条约、双端投影 | 2/5/10 星各 32 种子运行 120 月；末 24 月基础满足率 ≥98%，活跃企业槽位 ≥75%，税基不低于初期稳定窗口的 70%；专门场景验证收购、否决、解禁与条约关闭 |

全阶段共同门槛：相同命令流在单线程与多线程下逐月状态哈希完全一致；Web/CLI 投影字段一致；80 星、640 企业 release 基准市场出清及并购单月 `<5 ms`，120 月目标 `≤5 s`，记录硬件、最大值及 P99，日结 Lua 调用为零。

**实施顺序锁定为现金与实物守恒 → 单星再生产 → 多星竞争 → 产权与政治。** 单星未通过，禁止靠开放贸易或财政注资掩盖结构缺陷。

以上为基于共享代码摘录的独立设计假设。本轮遵循盲稿要求未引入外部方案，所有阈值均为待校准初值或拟定验收目标，尚未经实际仿真验证。