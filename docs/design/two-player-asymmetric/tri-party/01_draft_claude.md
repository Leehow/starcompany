# StarCompany 非对称双人改造 · Stage 1 独立初稿

> 依据仅为 Context Pack 与摘录代码；未读到的模块（如 `AppService` 内部）按摘录签名推断，文中标「假设」。

## 1. 核心论点与边界裁剪

**论点 A：契约是唯一耦合面。** 领主与公司不共享任何可写状态，所有交互都落成带托管（escrow）的 typed `Contract`：`Charter`（税率/国有股/审计权）、`Procurement`（军购）、`Concession`（特许权）、`Subsidy`。好处是守恒、权限、视图裁剪、AI 接口和回放都收敛到同一个对象。

**论点 B：张力来自三种共享稀缺，而不是互相伤害的按钮。**
- `trade` 现金：国库与公司现金流互为上下游。
- L0 物理资源：官营开发与特许权二选一。
- 人口：同一人口池同时供兵员、工人和税基。领主多征 1 名舰员，公司少 1 名工人，国库少 1 份税基。

**论点 C：用有界外部选项代替硬规则防碾压。** 领主随时可向 NPC 船厂买劣质通用舰，公司随时可走贸易门或商业单出货。议价区间被两端外部选项夹住，再配三样慢变量：税率变更的通知期和步长上限、战时征用（`Requisition`）、破产接管（`Receivership`）。

**论点 D：选权威服务端加命令日志，不做 lockstep。** 客户端是瘦视图，位级确定性只需在同一二进制内成立，回避跨平台 f64 问题。新写的 mapgen、ledger、combat 全部用整数或 `Milli`。

**拒绝做的事：**
- 不做公司间股权市场、多公司玩家、可转让特许权二级市场。
- 不做舰内战术或阵型编辑；条约只有 战/和/停火/通行 四态。
- 不做客户端预测回滚。
- 不新增 L0 资源种类。
- 不把 AI 写进每日 Lua。

## 2. 整体架构与模块契约

```
web/ (lord.html | corp.html, 共用 map canvas)
  └ transport.js: rpc() 保留 + connectRoom() [WS]
sc-server: /api/{method} (大厅: room.create/join/list) + /ws/room/{id}?token=
  └ room.rs: RoomActor(tokio task, 独占 GameState) ── clock.rs ── session.rs
sc-app: dispatch_seat(seat, method, params)  ← 权限门
sc-core:
  game.rs      GameState{clock, sector, polities, corps, contracts, ledger, cmd_log}
  ledger.rs    AccountId / transfer() / 守恒审计
  mapgen/      seed → SectorMap (+ MapGenReport)
  polity/      PolityState(planets, pops, budget, manpower, fleets) —— 玩家领主与 AI 国家同构
  corp/        CorpState = 现 WorldState 的 rd/industry/ship_company/库存 迁入
  contract/    charter.rs procurement.rs concession.rs
  military/    crew.rs fleet.rs logistics.rs combat.rs
  ai/          controller.rs(trait) lord_ai.rs corp_ai.rs polity_ai.rs
  view.rs      view_for(&GameState, Seat) -> SeatView ; diff(prev, next) -> ViewDelta
sc-storage: saves(snapshot) + cmd_log(room_id, day, seat, seq, action_json)
```

**状态拆分**

- `SharedSector`：`SectorMap`、`market`、贸易门、`EcosystemCompany[]`、战斗和占领态。只有内核可写。
- `PolityState`：`BTreeMap<PolityId, _>`，玩家领主是其中一个 `controller = Seat(Lord)` 的条目。
- `CorpState`：玩家公司。`HomeworldState` 拆开，人口和岗位归 `PolityState.planets[capital]`，工厂和船坞归 `CorpState.sites[]`，公司向行星雇工。
- 控制者：`enum Controller { Human(SessionId), Ai(ProfileId) }`，可热切换。

**动作与权限**

- `enum SeatAction { Lord(LordAction), Corp(CorpAction), Shared(ContractAction | ClockAction) }`。
- 现有 `Action` 中 R&D、制造、蓝图、生态买卖原样归入 `CorpAction`。
- `GovernHomeworld`、`PrioritizeJob`、`MoveFleet`、`SetSurvey` 迁入 `LordAction`。
- `Advance*` 从玩家动作中移除，只由 `RoomActor` 驱动。
- `legal_actions(state, seat)` 是人机共用的唯一合法性来源。

**视图裁剪（信息不对称即玩法）**

- 公司看不到国库明细，只看到公开预算线和 RFQ。
- 领主看不到公司成本和库存，只看到月度 `CorpFiling { revenue, profit, tax_paid }` 和报价蓝图的 `ShipEngineeringReport`。
- `Charter.audit_right = true` 时才解锁 `BuildCostBreakdown`。

**WS 协议（JSON 文本帧）**

| 方向 | 消息 |
|---|---|
| C→S | `hello{token, last_day}` / `cmd{seq, action}` / `clock{op: pause\|resume\|speed, v}` / `ack_event{id}` |
| S→C | `snapshot{day, view, view_hash}` / `delta{day, patches[], events[]}` / `cmd_ack{seq, ok, err?}` / `clock{speed, paused_by[], day}` / `month_hash{month, state_hash}` |

命令在下一个日界按 `(day, seat_order[Lord < Corp < AI…], seq)` 全序应用。`delta` 用子系统脏位加 path-patch，每日合并发送，每月 1 日发完整性哈希。

## 3. 核心算法、数据结构与不变量

### 3.1 程序化星图（纯整数）

RNG 为 `SplitMix64(fnv1a64(seed))` 派生的 `xoshiro256**`，每个阶段用独立子流。坐标为 `i32`（\|x\| < 2¹⁵），距离只比较平方 `i64`。

1. **节点**：网格 Bridson 泊松盘采样，N ∈ {40, 80, 120}，最小间距 r。
2. **候选边**：Gabriel 图，(u,v) 成边当且仅当对任意 w 有 `(w−u)·(w−v) ≥ 0`；共圆时按 id 决胜。O(N³)，N ≤ 150 时可忽略。它是 Delaunay 子图，所以平面无交叉；它包含 MST，所以连通。两条性质由构造保证，不靠事后检测。
3. **航道**：`E = MST(Kruskal, 键 = (len², min_id, max_id))`，再把 Gabriel 余边按长度升序以概率 p 加回，直到平均度约 2.6。
4. **出生点**：贪心最远点采样选 K 个首都，要求两两跳数 ≥ 4。多源 BFS 得归属区 `region[s]`。
5. **咽喉**：对每对相邻区域删减跨区非 MST 边，使跨区边 ≤ 2。用 Tarjan 求割点和桥，Brandes 求整数介数 `bc[s]`。要求每个出生区的门户节点为 1–3 个，全图 `bc` 前 10% 的节点 ≥ K 个。
6. **均衡**：出生区 `H_i = {s : hop(s, home_i) ≤ 2}`。向每个 `H_i` 投放同一多重集模板的置换，再加 ±3% 抖动。价值定义为 `V_i = Σ_s Σ_r p_ref[r]·richness[s,r] + w_h·habitable[s]`。校验三条：`max_i |V_i − V̄|/V̄ ≤ 0.05`、`Gini(V) ≤ 0.03`、可殖民星数相等。
7. **争夺区**：集合 `C = {s : min_i hop ≥ 3 且最近两家跳数差 ≤ 1}`，按 `bc` 降序投放 2–3 倍富矿，每对邻国至少 1 处。
8. **失败处理**：任一校验失败则 `attempt += 1` 换子流，最多 64 次，之后回退 `data/systems.json`。输出 `MapGenReport { map_hash, attempts, gini, … }`。

### 3.2 闭合账本

```rust
enum AccountId { Polity(Id), Corp(Id), Npc(Id), Households(PolityId), Escrow(ContractId), External }
fn transfer(&mut self, from: AccountId, to: AccountId, amt: Milli, reason: Reason) -> Result<(), Insufficient>
```

- **I1 守恒**：`Σ_all balance ≡ 0`，`External` 为对冲户。债券和贸易门只是与 `External` 之间的转账。每日 debug 断言，每月硬断言。
- **I2 非负**：除 `External` 外所有余额 ≥ 0。只有 `Polity` 可以通过战争债券向 `External` 借款，受 `war_bond_cap` 约束。
- **I3 物料守恒**：`Δstock = produced − consumed − destroyed`，每条销毁有来源单。
- **前置迁移**：现有 `PolityTreasury.treasury` 和 `EcosystemCompany.cash` 是 `f64`，必须迁到 ledger。f64 字段只保留为派生展示值。

**分配公式（每月 1 日）**

- 税前利润 `Π = Rev − COGS − Opex − Royalty`
- 公司税 `T = τ_c · max(Π, 0)`，`τ_c ∈ [0, 0.60]`
- 分红 `Div = e · max(d, d_min) · (Π − T)⁺`，e 为国有股比例，d 由公司选择
- 留存 `Ret = Π − T − Div_total`

`Charter { tau_c, e, d_min, audit_right, monopoly_scope }` 的任何变更都走 `Propose → Accept`。领主只能单方调 `τ_c`，每季度最多 ±5pp，提前 90 天公示。逆向制衡是公司的 `Π` 可通过加大 R&D 费用化和扩产合法压低，高税会自然把利润推向再投资。

**军购**：`Rfq { req: ContractRequirements + crew_max + supply_max, qty, deadline, price_cap }` → `Quote { blueprint_id, unit_price, delivery_day }`。签约时 30% 进 `Escrow` 并立即放款，验收通过放 70%。逾期每日罚 0.2%，上限 20%。NPC 船厂始终以 `cost_npc · (1 + m)` 用库存蓝图应标，构成价格上锚。

### 3.3 特许权

```rust
Concession { id, deposit_ids, holder: AccountId, kind: Extraction | PurchaseRight{discount_bps},
             term_months, upfront: Milli, royalty_bps, min_output, start_day }
```

- **保留价**：`R = Σ_{t=1..T} q·(p_ref − c_ext)·(1 − ρ)^t / (1 + r)^t`，ρ 为由前线跳数和敌方舰队强度导出的月失陷概率。
- **发包**：密封评分标，`score = upfront + PV(royalty_bps · q · p_ref)`。NPC 矿企出价为 `β·NPV`，β ∈ [0.6, 0.9]，受自身现金约束。
- **官营选项**：领主自付 capex，拿全部产出，但效率 `η_state = 0.75`，并占用行政容量。
- **产出**：`out_t = richness · η_holder · sec(s)`。被占领时 `sec = 0`，被封锁时为 `1 − blockade`。
- **安保条款**：连续封锁超过 2 个月，特许费中止，并按剩余期限从 `Escrow` 比例退还 `upfront`。领主因此有真实的护矿激励。
- **防囤积**：不可转让；连续 3 个月低于 `min_output` 即收回；矿价指数化的 royalty 用来防低买高卖回国库。

### 3.4 兵员、编组、后勤、战斗

**配员**

- `ship_parts.json` 新增 `crew` 和 `automation` 字段。`ShipEngineeringReport` 新增 `crew_nominal`、`crew_min = 0.5·nominal`、`supply_per_day`。自动化模块要付质量、功耗、散热和可靠度的代价。
- 训练：`TrainingCohort { size, days_left, grade }`，从行星人口扣除。
- 配员比 `ρ = crew / crew_nominal ∈ [0.5, 1.25]`。
  - ρ < 0.5：不可出航。
  - 0.5 ≤ ρ ≤ 1：`κ = 0.4 + 1.2·(ρ − 0.5)`。
  - ρ > 1：火力不增，损管修复率增加 `0.8·(ρ − 1)`，补给消耗与 crew 成正比。

**编组与后勤**

- 舰队加速度和 Δv 取成员最小值。
- 作战半径 `hops ≤ ⌊Δv_fleet / dv_per_hop⌋`，从最近的有补给基地起算。
- 超出 `command_cap` 的部分，`κ_cmd = cap / n`。
- 断补后 `κ_sup` 每日 −2%，下限 0.4。
- 结果是大舰队赢会战，高 Δv 小舰队负责封锁矿星和截断补给线。

**自动战斗**：每日一轮，纯 Rust 整数，随机流为 `hash(seed, battle_id, day, ship_id)`。

- 有效火力 `F_A = Σ_{i ∈ top-W(s)} fp_i · κ_i · κ_sup · κ_cmd · up_i`。`W(s)` 是星系交战宽度，`up_i` 以概率 `reliability` 取 1。
- 命中率 `hit(i→j) = clamp(a_ref / (a_ref + accel_j), 0.2, 0.95)`。
- 单舰承伤 `dmg · dmg / (dmg + armor_j)`。
- 伤害按 `mass` 加权分摊，同权按 id 排序。
- 兵力低于初始 35% 且 `accel` 不低于对方时撤退，否则承受追击轮。
- 沉没时舰员计入人口汇，残骸计入物料汇。

### 3.5 时钟与 AI

- `ClockState { day, speed ∈ {0, 1, 2, 3}, want: [u8; 2], paused_by }`，`speed = min(want)`，任一方可暂停。
- 对方请求恢复后，暂停方只剩 120 秒墙钟配额，配额每游戏月回满。
- 关键事件（宣战、RFQ 到期、破产）触发自动暂停，需双方 `ack_event` 或等 30 秒超时。
- 断线先暂停 60 秒，然后 `Controller` 切到 `Ai`；重连后收 `snapshot` 并夺回控制。
- `trait Controller { fn decide(&mut self, v: &SeatView, legal: &[LegalAction]) -> Vec<SeatAction> }`，只读 `SeatView`，不作弊。
- AI 每月 1 日做效用评分，权重表来自 `scripts/ai/{lord,corp,polity}.lua`。每日只允许 Rust 反射规则（撤退、补给告警）。
- 敌国 AI 状态机为 `Expand → Fortify → War → Recover`，由 `threat_ratio` 和 `reserve_months` 驱动。

## 4. 风险与逃生舱

1. **税收绞杀或补贴断供**：`τ_c` 有硬顶、步长和公示期。公司现金连续 3 个月不足以支付工资时进入 `Receivership`，领主必须在注资换股（e 上升）和放开 `monopoly_scope` 让 NPC 进入之间二选一，期间由 AI 维持最低运营。不出现游戏结束。
2. **公司坐地起价或拒单**：NPC 船厂是上锚。战时可用 `Requisition`，按审计成本 ×1.05 强制成交，冷却 6 个月，每次使 `d_min` 下调 5pp 作为补偿。
3. **挂机、断线、暂停僵局**：暂停配额、事件超时自动确认、60 秒后 AI 接管。
4. **滚雪球**：维护费随舰队规模超线性增长。`command_cap`、人口对税基的负反馈、战争疲劳降低稳定度。AI 国家在 `threat_ratio > 1.5` 时结成防御同盟。
5. **特许权套利**：靠不可转让、royalty 指数化、`min_output` 收回、玩家公司单资源份额 ≤ 60%（领主可豁免）四条约束。
6. **十年通胀或通缩**：监控 `M_internal / 月 GDP` 和 `External` 累计净流。超出带宽时，沿用现有贸易门的 0.70x / 1.65x 阀，再加 `Households` 储蓄率调节。禁止任何未经 ledger 的 `+=`，用 clippy lint 加 grep CI 把守。
7. **确定性破口**：Lua 的 `pairs` 无序，所以钩子一律传排序数组。禁用 `HashMap` 迭代。遗留 f64 路径只允许出现在不回写状态的展示层。
8. **信息泄漏**：`delta` 只能从 `SeatView` 的 diff 生成，不能从 `GameState` 的 diff 生成。用属性测试验证：对方私有字段变更时，本方 `delta` 为空。

## 5. 待核验的开放问题

1. **战斗指数**：交战宽度 `W` 下的有效兰彻斯特指数应落在 1–2 之间的哪里。需要查 Stellaris 的 force disparity 机制和 Lanchester 混合律文献，定出让「大舰队加小舰队」不被单一死球碾压的参数域。
2. **双边垄断契约形式**：固定价、成本加成与激励合同（Laffont–Tirole）在带外部选项的套牢问题（Grossman–Hart）中，哪种对效用 AI 存在稳定内点均衡。`τ_c`、`e`、`d_min` 的初值也要据此定。
3. **评分拍卖**：一价密封和二价在少数 NPC 竞标者加失陷风险下的赢者诅咒与收入差异，以及 β 的校准。
4. **星图**：Gabriel 加 MST 的咽喉质量对比 FreeOrion 和 Stellaris 社区的超空间道生成（Delaunay 剪枝），以及介数阈值是否足以保证战术价值。
5. **同步模型**：Paradox 式 lockstep 加校验和，对比本方案的权威服务端加视图增量，在 Tauri 本地主机和 3 倍速下的带宽与延迟边界。闭合货币的理论稳态需要对照存量–流量一致（SFC）模型。

## 6. 分阶段路线与硬门槛

**Phase 0 · 地基（玩法不变）**

内容：`ledger.rs`、货币 f64 → `Milli`、`GameState` 拆分（旧存档经 `migrate_v1` 迁移）、`mapgen/`、命令日志回放。

- 现有测试全绿。
- `sim.headless_benchmark` 120 个月的收敛性不退化。
- I1 和 I2 在 3600 天内零违例。
- 10⁴ 个种子：连通 100%、交叉 0、`V` 误差 ≤ 5%、回退率 < 1%、单次生成 < 50 ms。
- 同种子两次运行 `map_hash` 和逐月 `state_hash` 全等。

**Phase 1 · 双人垂直切片**

内容：房间和 WS、时钟、`Charter`、`Procurement`、配员、单舰队、战斗 v1、1 个敌国、双席 AI。

- 两个浏览器连续 60 分钟零失步。
- 3 倍速下行平均 ≤ 2 KB/s。
- 重连 < 3 秒；断线 60 秒后 AI 接管，且可夺回。
- 0P 模式 200 个种子 × 120 个月：无负余额、无 NaN，存活率在 40–80% 之间，双席月均有效动作 ≥ 3。
- 单元测试：`firepower`、`armor`、`ρ` 各自对胜率单调。
- 泄漏属性测试通过。

**Phase 2 · 特许权与后勤**

内容：多星球、`Concession` 拍卖、官营、封锁、补给线、`Receivership`、`Requisition`。

- 压测中玩家公司持有特许权的份额在 20–70% 之间。
- 矿星被封锁到下游零件价格上涨的传导在 3 个月内可测。
- 极端策略机器人（恒定 60% 税、恒定报价上限）不致死锁，120 个月内双方仍有正现金流的月份 ≥ 80%。
- `M / GDP` 漂移 ≤ ±25%。

**Phase 3 · 全宇宙生态与平衡**

内容：6 个 AI 国家、四态外交、同盟、大小舰队条令、回放查看器、预设剧情图。

- 1000 个种子中，各出生位胜率极差 ≤ 15pp。
- AI 搭档与真人搭档的存活率差 ≤ 20pp。
- 120 个月无头仿真单核 < 60 秒。
- 最优舰队构成不是单一舰种：纯大舰和纯小舰对混编的胜率均低于 45%。