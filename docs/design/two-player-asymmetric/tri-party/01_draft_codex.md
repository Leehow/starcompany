# 1. 核心论点与边界裁剪

**把未来产能、财政承诺与军事安全做成双方共同争夺的稀缺资源。** 单纯拆分账户只能制造转账操作。真正的博弈来自不同决策周期之间的冲突。

领主希望未来六个月交付十二艘护卫舰，公司希望停产三个月升级工艺，使未来两年的单位成本下降。领主可以提高预付款、提供矿权、承诺长期采购，公司可以降低报价、预留战时产能、牺牲部分利润换取扩产空间。若边境矿区失守，双方此前的承诺都会受到影响。

因此，游戏的核心交互应是**可执行、可预测、有违约代价的跨期契约**。双方各自拥有完整决策权，共享有限的劳动力、矿藏、物流能力与安全环境。

| 维度 | 领主 A | 公司 B |
|---|---|---|
| 核心稀缺量 | 财政空间、人口、战略时间 | 营运资金、工时、技术优势 |
| 长期投资 | 殖民、治理、军事学院、航道安全 | 工艺、专利、自动化、船坞 |
| 对方提供的价值 | 舰船、工业效率、税基 | 订单、安全、资源准入 |
| 独立退路 | 官营矿井、低效应急造舰 | 民用市场、出口、NPC 采购 |

共同失败条件为国家核心疆域沦陷或持续性经济崩溃。独立评价分别采用国家安全与民生、公司净资产与技术竞争力，避免单一共享分数消解分配博弈。

**复杂度裁剪**：首版只模拟一个深度经营国家，其余国家使用同构账户、简化生产计划；保留现有八类 NPC 与人口上限；物流按航道容量结算，战斗按舰船实例自动结算。暂不引入独立居民账户群、逐船货运寻路、股票市场、复杂议会、手动战术与客户端预测仿真。

# 2. 整体架构与模块契约

采用单房间单写者、确定性命令驱动、分角色投影视图。现有 `WorldState` 作为旧存档输入，逐步迁移至 `WorldV2`。

```text
 web/lord       web/corp       Tauri       Headless
     └──── WS ─────┘             │             │
          sc-server              │             │
       RoomActor / Auth          │             │
                └──────── sc-app / Session ────┘
                              │ CommandBatch
                        sc-core / Engine
                    ┌─────────┼─────────┐
                SharedSector LordState CorpState
                    └─────────┼─────────┘
                         Ledger / Assets
                              │
                MonthBoundary ├── sc-script
                              └── sc-storage
```

### 2.1 权威状态

```rust
struct WorldV2 {
    version: u32, seed: u64, day: u64,
    sector: SharedSector,
    lords: BTreeMap<PolityId, LordState>,
    corps: BTreeMap<CorpId, CorpState>,
    ledger: Ledger,
    assets: AssetRegistry,
}

struct LordState {
    treasury: AccountId,
    planets: BTreeSet<PlanetId>,
    manpower: ManpowerPool,
    fleets: BTreeMap<FleetId, Fleet>,
    policies: Policies,
    diplomacy: Relations,
}

struct CorpState {
    cash: AccountId,
    rd: RdState,
    engineering: ShipCompanyStateV2,
    facilities: BTreeMap<FacilityId, Facility>,
    sourcing: SourcingPolicy,
}
```

`SharedSector` 持有星图、动态主权、市场、矿床、契约、战区与公共事件。`AssetRegistry` 唯一持有库存批次、舰船实例及其所有权。其他结构只引用 ID，禁止复制资产余额。

现有 `PolityTreasury.treasury`、`EcosystemCompany.cash` 为 `f64`，必须逐步降级为只读报表字段。权威资金统一由 `Ledger` 持有。

### 2.2 文件与接口

以下路径为拟新增或改造模块，均相对于 `crates/*/src/`。

| 模块 | 唯一职责 |
|---|---|
| `sc-core/world.rs`、`migration.rs` | V2 状态、旧档迁移、版本检查 |
| `sc-core/engine.rs`、`command.rs` | 时钟、命令授权、结算顺序 |
| `sc-core/ledger.rs`、`assets.rs` | 原子交易、库存及所有权 |
| `sc-core/galaxy.rs`、`governance.rs` | 星图、殖民、主权、治理 |
| `sc-core/contracts.rs`、`concession.rs` | 军购、竞标、履约 |
| `sc-core/military/{crew,supply,combat}.rs` | 配员、补给、自动战斗 |
| `sc-core/ai.rs`、`projection.rs` | 决策、角色视图 |
| `sc-app/session.rs` | 统一房间业务入口 |
| `sc-server/{room,ws,auth}.rs` | 房间串行执行、连接、身份 |
| `sc-storage/snapshot.rs` | 月快照、命令日志、恢复 |

```rust
fn validate(w: &WorldV2, actor: ActorId,
            cmd: &Command) -> Result<Plan, Reject>;

fn commit(w: &mut WorldV2, plan: Plan)
    -> Result<Vec<Event>, Reject>;

fn step_day(w: &mut WorldV2,
            cmds: &[Envelope]) -> DayOutcome;

fn settle_month(w: &mut WorldV2,
                rules: &MonthlyRules) -> MonthOutcome;

fn project(w: &WorldV2, viewer: ActorId) -> RoleView;
```

旧 `Action` 通过适配器转换为 `LordCommand`、`CorpCommand`、`SystemCommand`。递归校验 `ScheduleTask`，禁止嵌套越权。联机客户端不允许直接调用 `AdvanceDays`、`Advance`、`SwitchWorldPack`。

### 2.3 联机协议

保留 `POST /api/{method}`，新增 `room.create/join/resume` 与 `GET /ws/rooms/{id}`。房间身份由服务端绑定，客户端不得指定执行主体。

```text
C→S Cmd {nonce, target_day, expected_rev, action}
C→S ClockVote {speed, pause}
S→C Ack {nonce, accepted_day, rejection?}
S→C Patch {from_rev, to_rev, day, ops[], events[]}
S→C Snapshot {rev, day, role_view}
```

`web/js/transport.js` 增加 `connectRoom()`，新建 `store.js`、`lord/`、`corp/`、`shared/`。公共视图展示订单履约、公开报价、战况、矿权；公司成本、未公开蓝图、领主秘密预算在服务端裁剪。先投影再计算差量，断序请求完整快照。

# 3. 核心算法、数据结构与正确性不变量

## 3.1 确定性星图

采用**先构造公平出生区域，再生成外围地理**的约束生成法。

1. 输入 `GalaxySpec {seed,n,k,density,richness}`，`k` 为国家数。为每国分配互不重叠的两跳起始区，按环形扇区布置整数坐标，最小间距拒绝采样。
2. 每个起始区生成首都、内圈、外圈与出口，先构造生成树，再添加局部环路。只允许外圈连接中立区。
3. 外围节点按最近邻候选边排序，以整数平方距离及节点 ID 破同分。并查集合并连通分量，整数方向测试排除线段交叉。
4. 每个主要区域保留 1–3 个跨区出口，检测割点、桥与移除节点后的分量规模；禁止单一桥直接隔离首都。
5. 中立争夺区选取至少两个国家距离差不超过一跳的节点，投放普通矿床 2–3 倍的高价值矿。
6. 固定拓扑后交换矿床、宜居类型进行局部修复。最多重试 32 个派生种子，失败回退同规模已验证模板；不满足最小规模直接拒绝配置。

定义起始收益：

\[
R_{i,r}=\sum_{d(i,s)\le2}w_d\,Y_{s,r},
\quad w=(100,75,50)
\]

逐种基础资源要求 \(|R_{i,r}/\bar R_r-1|\le10\%\)，综合资源 Gini ≤0.05，宜居星数量极差 ≤1，最近敌国距离极差 ≤1 跳且至少 5 跳。禁止用高价值稀矿抵偿基础能源短缺。

生成器固定版本、PRNG 算法及分域随机流 `rng(seed,domain,entity,day)`；禁止无序容器迭代、系统时间与平台浮点三角函数决定拓扑。

## 3.2 复式经济与军购

```rust
struct Posting {
    debit: AccountId, credit: AccountId,
    amount: Milli, reason: Reason, ref_id: TxId,
}
struct Transaction {
    id: TxId, postings: Vec<Posting>,
    transfers: Vec<AssetTransfer>,
}
```

先检查全部余额、库存、所有权及容量，全部通过才提交。`i128` 中间运算、受检转换、明确舍入方向；尾差归最后一笔分摊。

\[
\sum_{a\in internal}\Delta C_a
=I_{taxbase}+I_{bond}+I_{gate}-O_{gate}-O_{retire}
\]

内部账户包含国家、公司、NPC、居民汇总及托管账户。内部税款与债券认购均为转账；只有明确建模的外部税基、外部融资与贸易门允许改变货币总量。`energy` 永远按实物处理。

\[
S_{end}=S_{start}+P+Import-Use-Export-Loss
\]

物料转换按 BOM 分品类追踪，禁止将不同物料数量直接相加宣称守恒。

公司月利润按已交付收入减销售成本、工资、维护、研发费用计算。建议初始规则：

\[
T=\tau\max(0,\pi),\quad 0\le\tau\le35\%
\]

\[
D=\min[\delta\max(0,\pi-T),\max(0,C-C_{safe})]
\]

`δ≤40%`，`C_safe` 为未来两个月已承诺运营开销。税率提前两个月公告，已签合同不追溯调价；应纳税款不足形成欠税，并限制分红。

军购状态机：

```text
Draft → Tender → Awarded → InProduction
      → Inspection → Delivered → Closed
                    ↘ Default / Cancelled
```

签约锁定预算与工时，建议 20% 预付款、30% 里程碑、50% 验收款。验收调用现有 `ContractRequirements`，交舰与尾款同事务完成。违约仅从实际保证金、托管款及可执行债权赔偿。

## 3.3 行星治理与特许经营

行星依次经历 `Surveyed → Claimed → Colony → Operational`，消耗移民、建筑材料、行政预算及运输能力。人口在农业、采矿、工业、训练之间互斥分配。治安不足导致稳定下降，继而降低有效产出与税基。

```rust
struct Concession {
    deposit: DepositId, kind: RightKind,
    holder: ActorId, expires: u32,
    quota: Milli, royalty_bp: u16,
    strike_price: Option<Milli>,
    bond: AccountId, status: RightStatus,
}
// RightKind = Extraction | Offtake
```

开采权决定谁投入设备、支付运营费并承担矿竭风险；采购权仅提供约定价格下的优先购买额度。两权可分离，同一矿床同类排他权不得重叠。

实际月产量：

\[
Q=\min(V,K,L/e,E/f)\cdot s\cdot u
\]

`V` 为剩余矿藏，`K` 为设备产能，`L,E` 为劳动与能源，`s,u∈[0,1]` 为稳定与开工系数。运出量另受航道容量和仓容限制。矿产分成从实际产量扣除，剩余批次进入持有人库存。

投标最高估值：

\[
B_{\max}=\sum_{t=1}^{H}
\frac{p_tQ_t(1-\rho)-Cost_t-Risk_t}{(1+r)^t}-Capex
\]

领主公布期限、最低投资、分成及底价，密封一次报价，满足资质者最高价中标，同价按稳定 ID 裁决。无人投标可官营。封锁停止外运、库存满则停产；占领冻结权利，收复后恢复，永久割让依合同清算。

## 3.4 舰员、编制与自动战斗

交付时冻结 `ShipEngineeringReport` 的量化结果、蓝图版本及工艺批次，增加船体岗位参数、自动化等级和最大载员。

\[
N^*=\max(N_{min},\lceil N_{base}(1-A)\rceil)
\]

训练从真实可用人口扣除，消耗教官容量、时间与预算。`Recruit → Training → Reserve → Assigned → Casualty/Reserve`，同一人员不能重复计入工业岗位。

设 `x=N/N*`，缺编效率 `g=x²`，满编 `g=1`；超编仅提升损管与伤亡替补，最多 15%，同时增加口粮与工资。低于最低岗位人数禁止主动出航。

舰队保存 `Vec<ShipId>` 与 `Doctrine`。主力编队强调装甲与持续火力，机动编队强调加速度、截击与袭扰。航速受最慢舰限制，航程受最低剩余 `Δv` 限制。补给通过友方控制航道运输，按实际库存扣减燃料、零件与口粮。

每日进入同星系后，敌对舰队自动建立战斗：

\[
F_i=Fire_i\,g_i\,Rel_i\,Supply_i\,Training_i
\]

\[
D_{ij}=F_i\frac{w_{ij}}{\sum_k w_{ik}}
\frac{a_0+a_i}{2a_0+a_i+a_j}
\frac{P_i}{P_i+Armor_j}
\]

`w` 由编队、护航屏障及目标威胁决定，`P` 为武器穿透参数，`a₀>0`。使用日初快照同时计算并应用伤害，余数累计，禁止先手顺序优势。舰体损伤降低可用火力；弹药、机动 `Δv`、维修件实际扣减。达到预设损失阈值自动尝试撤离，燃料不足可能被困。无有效火力则进入封锁或脱离，避免永久空转。

## 3.5 双频时钟与 AI

每日固定顺序：

```text
命令 → 生产/训练 → 运输/移动 → 补给
     → 同步战斗 → 主权变化 → 消费累计 → 日期推进
```

跨月时独立执行：

```text
月初规则 → 上月清账 → 市场出清 → 税收/分红
         → 治理/R&D → AI计划 → 快照 → 发布视图
```

每日函数无 Lua 依赖。Lua 月度钩子只返回经过验证的数据或命令，禁止直接修改世界。现有工程浮点计算须规定量化边界，关键判断逐步改为定点数或固定数学实现，单纯输出取整不足以承诺跨平台确定性。

两人速度取较慢投票，任一方可立即暂停。单方暂停租约 90 秒，双方同意可持续暂停。断线宽限 60 秒后按开局选项 AI 接管，人工恢复在日界生效。计时事件记录为控制命令，仿真本身不读取墙钟。

AI 与真人使用同一授权接口，每月生成有限候选计划：

\[
U(a)=\sum_jw_j\Delta KPI_j-\lambda Risk-\mu LiquidityGap
\]

领主优先安全、财政与殖民，公司优先存活现金、履约与研发。每日 Rust 规则处理紧急补给和撤退。敌国、NPC 使用相同机制与各自预算，不享有免费舰船或无限原料。

# 4. 关键风险、边界陷阱与逃生舱

| 失效场景 | 约束与回退 |
|---|---|
| 领主加税抽干公司 | 税率上限、公告期、利润税基、分红现金底线；欠税不得自动扣成负数 |
| 公司拒单或无限加价 | 连续两次合规招标流标后开放应急官营船坞，仅造基础舰，工时成本初设 1.8 倍，占用真实人口和材料 |
| 领主停止采购 | NPC 民用更新、贸易门外销、专利授权形成替代收入，均受实际需求和支付能力约束 |
| 矿权倒卖与囤积 | 禁止首版二级转让，连续三个月无投资且无不可抗力则没收履约保证金并收回 |
| 舰队滚雪球 | 舰员挤占劳动人口，远征消耗航道容量，维护随舰龄增长；战损修复竞争船坞工时 |
| 封锁造成产业永久死锁 | 基础矿保留官营最低可开发区，允许高价有限进口与拆船回收；完全被围仍允许真实失败 |
| 月结通胀或通缩 | 分离内部转账与外部净流入，保留 `0.70×/1.65×` 贸易门阈值，限制吞吐，记录每笔货币来源 |
| 重发命令或服务崩溃 | `(room,actor,nonce)` 幂等，命令日志持久化后确认；从月快照重放，禁止重复支付 |
| 恶意暂停与断线 | 暂停租约、冷却和累计额度；AI 接管有明确事件记录，双方可协商长期冻结 |
| 旧档重复入账 | 迁移建立一次性期初余额表，逐项确认资产归属；无法判定的旧资源进入待分配账户，保留原档 |

# 5. 待文献／开源核验的开放问题

本阶段保持盲稿独立性，以下参数与模型均为候选设计，尚未进行外部交叉验证。

1. **双边垄断的动态均衡**：应急造舰成本、外销容量与税率上限的何种组合，能够使合作持续优于单方挟持，同时保留真实谈判空间？
2. **图生成约束的可满足性**：有限节点下，平面航道、割点比例、出生距离与资源公平的联合可行域如何界定？需要核验约束构图与生成后修复的成本。
3. **舰队损耗曲线**：兰彻斯特平方律在有限射界、护航屏障及后勤瓶颈下应如何修正，才能避免数量优势导致无条件碾压？
4. **半开放经济稳定性**：贸易门价格反馈、库存滞后与战争债务的耦合是否引发周期振荡？需要确定反馈增益与吞吐上限。
5. **确定性与同步成本**：现有 `f64` 工程模型、Lua 月度计算及跨平台序列化对位级重放的影响有多大？应实测固定数学实现与权威结果记录的成本差异。

# 6. MVP 优先的分阶段落地路线与可量化验收指标

以下均为拟定验收门槛，尚未执行。

| 阶段 | 最小交付 | 硬验收门槛 |
|---|---|---|
| **Phase 0 — 经济内核** | V2 状态、复式账本、资产注册、旧档迁移、确定性命令 | ≥100 万笔随机交易，内部净差额严格为 0；非法交易状态零变化；旧档迁移无重复资产；原有 120 月基准无负库存、NaN |
| **Phase 1 — 双人经营闭环** | 使用现有 20 星系地图，军购、分税、矿权、官营退路、AI 搭档、基础 WS | 人类双方完整完成招标至交舰；三种拒绝合作场景均存在可执行退路；越权及重放测试全部通过；日 tick Lua 调用数为 0 |
| **Phase 2 — 战略闭环** | 程序星图、多星球治理、训练配员、舰队编成、自动战斗、封锁与占领 | 10,000 个有效种子全部满足连通和公平门槛；同种子地图哈希一致；百组对照实验验证缺编、断供、装甲、自动化的方向性效果；人员及舰船无重复归属 |
| **Phase 3 — 联机与生态验收** | 全 AI 生态、断线恢复、角色视图、重放、经济与性能调优 | 100 个种子×120 月通过守恒检查；同版本同命令流逐月哈希一致；双浏览器连续运行 4 小时，100 次断线恢复无重复交易 |

建议以 **128 星系、7 国、16 家 NPC、500 艘在役舰船** 为性能基准，在固定验收机器上要求日 tick P95 ≤10 ms、月结 P95 ≤150 ms、正常增量同步每客户端平均 ≤20 KB/s、单局无头 120 月 ≤30 秒。和平基准中，最后 60 月基础商品综合价格指数保持初始值的 `0.7–1.5×`，月度对数趋势绝对值 ≤0.2%；战争压力场景单独统计，避免把战争造成的真实短缺判为数值错误。

**最终玩法验收优先于功能数量。** 组织至少 10 组真人双人对局，每局 90 分钟，至少 8 组发生两次以上跨角色条件交换，双方均能指出一次因对方决策而改变自身计划的事件。若账本、联机和战斗全部通过，但两人长期无需协商即可独立最优化，应判定核心玩法尚未成立。