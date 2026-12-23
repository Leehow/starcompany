# StarCompany 非对称双人战略模拟 · 融合架构规范 v1 (`04_merged_design_v1.md`)

> 本规范综合了 **Party A（Host Agent）**、**Party B（Claude `claude-fable-5-2`）**、**Party C（Codex `gpt-6.3-astra`）** 三份盲第一性原理初稿，消除方案间的冲突与冗余，形成单一自洽的可落地设计，供 Stage 5 三方盲红队审查攻防验证。

---

## 1. 三方盲稿对比矩阵（收敛 vs 分歧）

| 设计维度 | Party A (Host) | Party B (Claude `fable`) | Party C (Codex `gpt-6.3-astra`) | v1 融合裁决与归因 |
|---|---|---|---|---|
| **核心耦合哲学** | 三项稀缺约束 + 帝国宪章 + 实物互锁 | **契约是唯一耦合面**（带 Escrow 托管）+ 共享人口池 | **跨期契约**（争未来产能/财政承诺/安全）+ 独立退路 | **三方合流**：以 typed `Contract` 为唯一耦合面（B/C），绑定现金、L0 矿源与共享人口三大稀缺（A/B），通过独立评价与外部选项维持博弈（A/B/C） |
| **账本与资产归属** | 双主体独立钱包 + `transfer_trade` | 闭合 `AccountId`（含 `Households`/`Escrow`/`External`，$\sum \equiv 0$）+ 淘汰旧 `f64` | 原子 `Transaction{postings, transfers}`（`i128` 运算）+ **`AssetRegistry` 唯一持权** + 淘汰旧 `f64` | **采纳 B + C**：闭合复式 `Ledger`（$\sum_{\text{all}} \equiv 0$，`i128` 定点计算）+ `AssetRegistry` 唯一持有库存与舰船实例，旧 `f64` 降级为只读展示 |
| **多国与 AI 架构** | `LordState` 单置 + `empire_ai.lua` 驱动外敌 | **玩家领主与 AI 国家同构**（`BTreeMap<PolityId, PolityState>`），`Controller::{Human,Ai}` 热切换 | **同构 `lords` / `corps` 映射**，首版深度经营 1 国，其余国用简化计划 | **采纳 B + C**：`PolityState` 全星区同构、`Controller` 可热切换；首版仅玩家所属国家开放完整双主体深度经营，AI 国家复用同套账本与简化生产计划 |
| **星球人口与工厂拆分** | 扩展 `HomeworldState` 为 `Vec<ColonyState>` | **拆离 `HomeworldState`**：人口/岗位归星球，厂房/船坞归 `CorpState.sites`，公司向行星雇工 | 人口在农业/采矿/工业/军训间严格互斥（`Recruit→Training→Reserve→Assigned`） | **采纳 B + C**：行星归属 `PolityState`，工业站点归 `CorpState`，共享人口池且军民岗位严格互斥，杜绝重复计人 |
| **程序化星图生成** | 蓝噪声 → Gabriel/MST → 星域剪枝咽喉 → 最远首都 → 综合分 `±8%` 微调 | **纯整数 `i32`/`i64` Bridson + Gabriel + Kruskal MST** + Tarjan/Brandes 咽喉校验 + 模板置换（`V` 误差 `≤5%`, Gini `≤0.03`） | **先构公平两跳出生区再连外围** + 逐项基础资源 `±10%`（禁稀矿掩盖能源短缺）+ 禁单桥直隔首都 | **采纳 B 为主 + C 强校验**：纯整数 Bridson + Gabriel + MST + 跨区桥剪枝 + Tarjan/Brandes（B），叠加「每项基础资源 `≤±10%`、综合 Gini `≤0.04`、禁单桥直隔首都」硬校验（C），失败重采样最多 64 次，兜底回退 `data/systems.json` |
| **税率、分红与防挟持逃生阀** | 宪章 `τ∈[5%,45%]`、国有股 `e=25%`、注资换股、3档垄断度 | `τ∈[0,60%]` 季度 `±5pp`/90天公示、`audit_right` 信息不对称、`Requisition`（战时征用）、`Receivership`（破产托管） | `τ≤35%` 提前2月公示、**分红现金底线 `C_safe`**、20/30/50 里程碑托管、**应急官营船坞**（1.8x 成本） | **采纳综合收敛方案**：`τ∈[5%,45%]`（60天公示、每季 `±5pp`、不追溯旧合同）；分红带 `C_safe` 保护（C）；保留 `audit_right` 信息门（B）；军购用 20/30/50 里程碑（C）；防挟持用「NPC 报价锚 + 战时征用 `Requisition` + 破产托管 `Receivership`」（B），**暂裁剪冗余的应急官营船坞**（见决策日志） |
| **星球特许经营权** | `Extraction` / `ExclusiveProcurement`、6个月未投产收回、战时停产 | `Extraction` / `PurchaseRight`、密封评分标、**封锁>2月从 Escrow 比例退还 upfront**、单资源份额 `≤60%`、官营效率 `0.75` | `Extraction` / `Offtake`、物理产能 `min(V,K,L/e,E/f)*s*u`、3个月未投产没收保证金、矿竭风险 | **采纳 B + C 精华**：双权分离（`Extraction` 与 `Offtake`），密封评分标，物理产能受储量/设备/劳力/能源/稳定五重约束（C），单资源份额上限 60% 与 3 月未达 `min_output` 没收保证金收回（B/C）；封锁安保条款设**定比例退还保证金池**而非冻结全部 `upfront`（见开放风险 #1） |
| **配员、编组与自动战斗** | 4 级战舰 + 护屏比例校验 + `ρ^1.35` 缺编惩罚 + 30% 跃迁撤退 | `crew_nominal`/`crew_min`、`κ=0.4+1.2(ρ-0.5)`、**星系交战宽度 `W(s)`**、纯整数战斗、35% 撤退 | `g=x²` 缺编惩罚、**日初快照同步结算（零先手优势）**、穿甲 `P/(P+Armor)`、断补/燃料耗尽困死 | **采纳 A + B + C**：4 级船体 + 护屏加权目标分配（A/C）；纯整数/Milli **日初快照同步结算**（B/C）；星系交战宽度 `W(s)` 防死球（B）；缺编按 `g=x²`（C）且超编仅增益损管/强攻；35% 血量按加速度判定脱离（B） |
| **联机协议与时钟** | WS 房间、`DailyDelta`、min 流速、请求恢复 | 权威 `RoomActor`、`(day, seat_order, seq)` 全序、`SeatView` 先投影后 diff、120s 暂停配额、月 `state_hash` | **`(room,actor,nonce)` 幂等**、**递归校验 `ScheduleTask`**、禁客端调 `Advance*`、90s 租约 + 60s 断线 AI 接管 | **采纳 B + C**：权威 `RoomActor` + `(room,actor,nonce)` 幂等 + `ScheduleTask` 递归权限检查（C）+ `SeatView` 先投影后 diff + 确定性 `(day, seat_order, seq)` 排序 + 90s 暂停租约 + 60s 断线 AI 接管（B/C） |

---

## 2. 统一融合架构（v1）

### 2.1 总体分层与控制流

```text
  web/ (零构建原生 HTML/CSS/ES Modules: lobby / lord / corp 共用星图与时钟组件)
    ├── HTTP POST /api/{method}          (大厅: room.create / join / list / saves)
    └── WebSocket /ws/rooms/{id}?token=  (对局: Cmd / ClockVote <-> Ack / Patch / Snapshot)
                      │
                      ▼
  sc-server (Axum 0.8 + Tokio)
    ├── RoomRegistry (房间生命周期、令牌鉴权、Seat 绑定)
    └── RoomActor (每房间独立 tokio task, 单写者串行状态机)
          ├── ClockController (共享流速 min(want)、90s 暂停租约、60s 断线 AI 接管)
          ├── CommandInbox (幂等 nonce 去重、确定性全序排序)
          └── ProjectionEngine (按 Seat 投影 SeatView -> 计算增量 Patch)
                      │
                      ▼
  sc-app (Unified Session & Command Service — 同时服务 sc-server / Tauri / Headless)
    └── dispatch_as(save_id, SeatContext, CommandEnvelope) -> CommandOutcome
                      │
                      ▼
  sc-core (纯 Rust 确定性仿真内核, 全量 Milli(i64) / i128 / i32 整数)
    ├── WorldV2
    │     ├── clock: SimClock { day, month, year, seed }
    │     ├── galaxy: GalaxyState (程序化星图: SystemNode / Hyperlane / Planet / Deposit)
    │     ├── sector: SharedSector (市场价格、贸易门、8类 NPC 生态、活跃战斗、公共事件)
    │     ├── polities: BTreeMap<PolityId, PolityState>   (玩家领主与 AI 国家同构)
    │     ├── corps: BTreeMap<CorpId, CorpState>          (玩家垄断公司 + 简化 AI 巨企槽)
    │     ├── contracts: ContractBook (Charter / Procurement / Concession / Subsidy)
    │     ├── ledger: Ledger (闭合复式账本, AccountId 唯一权威现金余额)
    │     └── assets: AssetRegistry (唯一权威库存批次与舰船实例所有权)
    ├── Daily Loop (纯 Rust, 0 Lua 跨界):
    │     命令提交 → 生产/训练 → 航行/封锁 → 后勤补给 → 同步自动战斗 → 占领判定 → 日消费累积
    └── Monthly Boundary (每月 1 日):
          月初规则 → 矿权与特许产出 → 市场与贸易门出清 → 利润/税收/分红 → 治理/R&D → AI月计划 → 快照
                      │                                   │
                      ▼                                   ▼
  sc-script (Lua 5.4 沙盒, 仅月结/事件/AI粗粒度)      sc-storage (SQLite WAL)
    ├── scripts/rules/{economy,world_pack}.lua         ├── saves (WorldV2 月快照)
    ├── scripts/ai/{lord_ai,corp_ai,polity_ai}.lua     ├── cmd_log (room, day, seat, nonce, cmd)
    └── scripts/events/{catalog,dual_events}.lua       └── ledgers / audit_hashes
```

### 2.2 核心模块与文件契约

| Crate / 模块 | 职责与核心接口 | 兼容与演进边界 |
|---|---|---|
| `sc-core/src/world.rs` + `migration.rs` | `WorldV2` 权威根结构；`migrate_v1_to_v2(old: WorldState) -> Result<WorldV2, CoreError>` | 旧单人存档自动映射为「AI 领主 + 玩家公司」或「待分配期初表」，保留旧档只读备份 |
| `sc-core/src/ledger.rs` | `AccountId`、`Posting`、`Transaction`、`commit_tx(&mut self, tx)`；强制 `Σ_all ≡ 0` 与非负校验 | 现有 `PolityTreasury.treasury`、`EcosystemCompany.cash` 改为只读投影，严禁直接 `+=` |
| `sc-core/src/assets.rs` | `AssetRegistry` 持有 `BTreeMap<(OwnerId, ItemKey), Milli>` 与 `BTreeMap<ShipId, ShipInstance>` | 交舰、维修、拆船、扣料均走原子 `AssetTransfer`，彻底杜绝“一船双属/复制库存” |
| `sc-core/src/galaxy_gen.rs` | `generate_galaxy(seed: &str, spec: &GalaxySpec, rules: &GameRules) -> Result<(GalaxyState, MapGenReport), CoreError>` | 纯 `i32`/`i64` 确定性生成；`spec.preset_static = true` 时加载原 `data/systems.json` 教学图 |
| `sc-core/src/command.rs` | `Seat { Lord(PolityId), Corp(CorpId), System }`、`CommandEnvelope { nonce, target_day, expected_rev, cmd }`、`validate_and_plan()` | 递归校验 `ScheduleTask` 防止套娃越权；联机模式下硬拒绝 `Advance*`、`SwitchWorldPack` |
| `sc-core/src/contracts/` | `charter.rs`（税率/国有股/分红/审计权/垄断度）、`procurement.rs`（招标/报价/里程碑托管/验收/征用）、`concession.rs`（矿权与统购权拍卖/产出/封锁退款/收回） | 领主与公司全部互动经由此模块，形成统一审计日志与 AI 候选动作源 |
| `sc-core/src/military/` | `crew.rs`（征兵/训练/上船配员）、`fleet.rs`（编组/指挥上限/补给线）、`combat.rs`（星系日级同步自动交战与脱离） | 与 `ship_design.rs` 扩展字段（`crew_nominal`、`automation`、`hull_class`）硬耦合 |
| `sc-core/src/projection.rs` | `project_view(&WorldV2, ViewerSeat) -> SeatView`、`diff_views(&SeatView, &SeatView) -> Vec<PatchOp>` | **先投影再做 diff**（归因：Party B/C），确保私有成本/库存/秘密预算绝不经 Patch 泄漏 |
| `sc-core/src/ai/` | `trait SeatController { fn plan_month(&self, view: &SeatView, legal: &[LegalAction]) -> Vec<Command>; }` | AI 搭档严格只读 `SeatView` 与 `legal_actions`，与人类完全同权不作弊（归因：Party B） |
| `sc-server/src/{room,ws,auth}.rs` | Axum WebSocket 端点、房间状态机、令牌与角色绑定、时钟投票与暂停租约 | 保留 `/api/{method}` 与 Tauri 本地 `LocalSession` 复用同一套 `sc-app` |

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 确定性程序化星图生成与资源均衡（`galaxy_gen.rs`）
（综合归因：Party B 纯整数 Gabriel/MST/Tarjan 构造 + Party C 逐项基础资源均衡与禁单桥隔首都约束 + Party A 中立咽喉富矿设计）

1. **确定性基础**：独立 PRNG `xoshiro256**`（由 `SplitMix64(fnv1a64(seed || domain_tag))` 派生各阶段子流）；坐标统一 `i32`（范围 `[0, 12000] × [0, 8000]`，毫米级画布网格），所有距离比较用平方 `i64`，严禁浮点三角函数或 `HashMap` 迭代参与拓扑生成。
2. **步骤 1 — 恒星布点**：网格 Bridson 泊松盘采样生成 $N \in \{30, 48, 72, 100\}$ 个星系（支持 `Spiral` / `Ring` / `Cluster` 形态权重掩膜，用预计算查找表或整数多项式掩膜避免平台浮点差异），保证最小欧氏间距 $r_{\min}$。
3. **步骤 2 — 平面连通航道（Gabriel + MST + 咽喉剪枝）**：
   - 计算 **Gabriel 图**：边 $(u,v)$ 存在当且仅当对任意第三方星系 $w$ 满足整数点积 $(w-u)\cdot(w-v) \ge 0$（共圆按节点 ID 决胜）。由于 Gabriel 图是 Delaunay 子图且必然包含欧氏最小生成树，天然满足 **0 航道交叉** 与 **100% 全图连通**。
   - Kruskal 求 `MST`（键 `(dist_sq, min_id, max_id)`），再按距离升序把非 MST 的 Gabriel 边加回至全图平均度数约 `2.5–2.8`。
4. **步骤 3 — 公平出生点与咽喉构建**：
   - 贪心最远点采样选出 $K$ 个帝国首都（$K = 1 + N_{\text{AI}} \in [4, 7]$），硬约束任意两首都航道跳数 $\ge 5$（小图 $N=30$ 放宽至 $\ge 4$）。
   - 多源 BFS 划分势力影响区 `region[s]`；对每对相邻区域，将跨区非 MST 边剪枝至 **1–2 条最短桥接边**。
   - **拓扑健康硬校验**：运行 Tarjan 割点/桥算法与整数 Brandes 介数中心性 `bc[s]`：
     - 禁止存在「单条桥直接将某国首都与其整个 2 跳出生区孤立」的死胡同畸形拓扑；
     - 每个出生区的对外门户节点数在 `1..=3`；
     - 全图咽喉数（高介数节点）$\ge K$。
5. **步骤 4 — 出生区资源均衡与中立争夺区投放**：
   - 定义各国出生星域 $H_i = \{s : \text{hop}(\text{home}_i, s) \le 2\}$，要求所有国家在 $H_i$ 内**保证恰好拥有 2 颗宜居可殖民星**（除首都外）。
   - 向每个 $H_i$ 投放同一标准基础矿床多重集的确定性随机置换（加 `±4%` 整数微抖动），并定义按跳数衰减的起始资源收益：
     $$R_{i,r} = \sum_{s \in H_i} w_{\text{hop}(i,s)} \cdot Y_{s,r}, \qquad w = (100, 75, 50)$$
   - **双重均衡硬断言**：
     - **分品类均衡**（禁高价稀矿掩盖能源/矿物短缺）：对每一种基础 L0 资源 $r \in \{\text{minerals}, \text{energy}, \text{food}\}$，均有 $|R_{i,r} / \bar{R}_r - 1| \le 10\%$；
     - **综合均衡**：总资源估值 $V_i$ 满足 $\max_i |V_i - \bar{V}| / \bar{V} \le 6\%$ 且 $\text{Gini}(V) \le 0.04$。
   - **中立争夺带（Contested Frontier）**：选出距离任意首都 $\ge 3$ 跳且距最近两强跳数差 $\le 1$ 的咽喉与缓冲星系，按 `bc[s]` 降序投放 `2.0x–2.8x` 高品位富矿带与战略稀矿，每对相邻帝国之间至少保证 1 个高价值争夺节点。
6. **失败重试与回退**：任一校验失败则递增 `attempt` 切换子流重采（最多 64 次）；64 次皆败则回退至预验证的静态星图模板（并记录 `MapGenReport { map_hash, attempts, gini, per_res_spread, chokepoint_count }`）。

### 3.2 闭合复式经济、分配宪章与防挟持逃生阀（`ledger.rs`, `charter.rs`, `procurement.rs`）
（综合归因：Party B 闭合对冲户与信息不对称 + Party C 原子交易/`C_safe`/里程碑托管 + Party A 宪章分配结构）

1. **闭合账本不变量**：
   ```rust
   pub enum AccountId {
       Polity(PolityId),
       Corp(CorpId),
       NpcEco(CompanyId),
       Households(PolityId), // 国家居民汇总账户（承接工资、消费、储蓄调节）
       Escrow(ContractId),   // 契约托管专户（军购里程碑 / 特许权保证金）
       External,             // 跨星区贸易门与外部债市对冲户
   }
   ```
   - **I1 零和守恒**：$\sum_{a \in \text{All}} \text{balance}(a) \equiv 0$（每次事务 `i128` 校验，日末 debug 断言、月末 release 硬断言）；
   - **I2 内部非负**：除 `External` 外所有账户余额 $\ge 0$；仅 `Polity` 可通过发行战争债券向 `External` 借入资金（受 `war_bond_cap` 硬顶约束）；
   - **I3 实物分品类守恒**：`energy` 永远是物理商品而非货币；每种物料/每艘实船在 `AssetRegistry` 严格满足 $\Delta S_k = \text{Produced}_k + \text{Import}_k - \text{Consumed}_k - \text{Export}_k - \text{Destroyed}_k$。

2. **有限经济分配机制 — 「帝国宪章（Imperial Charter）」**：
   ```rust
   pub struct ImperialCharter {
       pub corp_tax_bp: u16,          // 企业所得税率: 500..=4500 bp (5%..45%)
       pub pending_tax_bp: Option<(u16, u64)>, // 60天提前公示生效的税率调整
       pub state_equity_bp: u16,      // 国有持股比例 (初值 2500 bp = 25%, 注资可升、回购可降)
       pub min_dividend_bp: u16,      // 宪章保底分红倾向 d_min (初值 2500 bp = 25%)
       pub corp_dividend_bp: u16,     // 公司自选分红倾向 d (可高于 d_min 以换取领主好感/批条)
       pub audit_right: bool,         // true 时领主可查看公司 BuildCostBreakdown，否则仅见月报
       pub monopoly_scope: MonopolyScope, // Exclusive | PreferredTender | OpenMarket
       pub last_tax_change_day: u64,
   }
   ```
   - **月度利润与分配公式（每月 1 日结算）**：
     - 计税利润：$\Pi = \text{DeliveredRevenue} - \text{COGS} - \text{Wages} - \text{Opex} - \text{Royalties} - \text{RdExpense}$（**R&D 费用化抵税**是关键博弈机制：领主加税太高时，公司天然倾向加大研发投入合法压低 $\Pi$！）。
     - 所得税：$T = \lfloor \tau_c \cdot \max(\Pi, 0) \rfloor$（亏损月不征税；若账面现金不足则记入有限欠税并冻结非必要分红，绝不扣为负数）。
     - 税后国有分红（带 Codex 运营现金安全底线 $C_{\text{safe}}$ = 未来 2 个月刚性工资与维护开销）：
       $$D_{\text{state}} = \min\!\Big(\big\lfloor e \cdot \max(d, d_{\min}) \cdot \max(\Pi - T, 0) \big\rfloor,\ \max(0,\ C_{\text{corp}} - T - C_{\text{safe}})\Big)$$
     - 公司自由留存：$\text{Ret} = \Pi - T - D_{\text{state}}$，用于扩建船坞、储备材料或竞拍星球特许权。
   - **领主单方调税约束**：领主可单方调整 `corp_tax_bp`，但受限于 **每 90 天最多 `±500 bp (±5pp)`**、**提前 60 天公示**，且**绝不追溯已签合同价格**。其余宪章条款（`state_equity_bp`、`d_min`、`audit_right`、`monopoly_scope`）须走 `Propose → Accept` 双边协商（除触发破产托管或紧急征用外）。

3. **定制军购协议与里程碑托管（`procurement.rs`）**：
   - 状态机：`RfqDraft → Bidding(7天) → Awarded → InProduction → Inspection → Delivered / Defaulted`。
   - 领主发标书 `Rfq` 指定：`ContractRequirements`（装甲/火力/加速度/$\Delta v$/可靠度）+ `max_crew_req`（自动化省人上限！）+ `quantity` + `deadline_day` + `price_cap`。
   - **NPC 上锚报价**：无论垄断级别，在 `Bidding` 期系统按 `PreferredTender`/`OpenMarket` 规则生成合法 NPC 船厂基准报价（通用库存蓝图，按成本加成定价），构成清晰的价格参照与上锚；若 `monopoly_scope == Exclusive`，玩家公司享有优先承接权与独家议价窗口。
   - **20% / 30% / 50% 里程碑放款**：签约时领主将总价划入 `Escrow(contract_id)`（立即锁定预算）：签约释放 20% 备料款 → 龙骨总装完成释放 30% 进度款 → 交付验收通过同时完成「实船所有权转交 `AssetRegistry` + 释放 50% 尾款」。逾期每日从尾款扣 `0.2%`（上限 `20%`）。
   - **双向反死锁逃生阀**：
     - **领主逃生阀 — 战时征用令（`Requisition`）**：仅当帝国处于交战状态且连续 1 次合规军购流标/超价时可发动；强制按 `审计成本 × 1.08`（若无 `audit_right` 则按市场基准 BOM × 1.15 核价）向公司下达 1 批基础战舰急单，冷却 180 天，同时作为政治补偿自动将 `min_dividend_bp` 永久下调 `500 bp`（最低至 `10%`）并提升公司特许议价筹码。
     - **公司逃生阀 — 商业外贸 + 破产托管（`Receivership`）**：公司随时可承接星区 NPC 商业船单、出口贸易门与收取专利版税；若仍连续 3 个月现金无法支付最低工资/维护，触发 `Receivership`（非 Game Over），领主必须在 **「国库注资救助换取 +10% 国有股」** 与 **「降级 `monopoly_scope` 为 `OpenMarket` 引入竞争并免除公司欠税」** 二选一。

### 3.3 星球治理与资源特许经营权闭环（`concession.rs`）
（综合归因：Party B 评分标 + 安保退费条款 + 份额上限；Party C 双权分离 + 五因子物理产能公式 + 保证金没收）

1. **星球状态与官营 vs 特许权衡**：
   - 行星按 `Surveyed → Claimed → Colony → Operational` 推进，人口与治安/稳定沿用并推广现有 `economy::calculate_society`。
   - 每个资源矿床（`DepositId`）只能处于 **官营直管** 或 **特许经营** 之一：
     - **官营直管**：领主自掏基建费、产出 100% 归国库，但受官僚效率 `η_state = 0.78` 且占用国家行政容量 `admin_cap`（超容导致全国维护费惩罚）。
     - **出让特许经营权（`Concession`）**：不占行政容量，分为两类排他权（同一矿床同类型不可重叠）：
       - `Extraction`（开垦开采权）：持牌方投资设备 `infra_level ∈ 1..=3`、支付雇工与能源费，以工业效率 `η_corp ∈ [1.0, 1.35]` 采矿；
       - `Offtake`（独家采购/统购权）：针对已开发矿床，持牌方按 `market_price * (1 - discount_bps)` 锁定优先采购额度，可自用或转售。
2. **物理产能公式（每月 1 日结算）**：
   $$Q_{\text{actual}} = \min\!\left(V_{\text{remain}},\ K_{\text{infra}},\ \frac{L}{e_L},\ \frac{E}{e_E}\right) \cdot \text{stability} \cdot \text{security}(s)$$
   - `security(s) = 0`（敌占）或 `1 - blockade_ratio`（星系交战/封锁）。
   - 分成按**当月指数化市场价**（防低价内部转移避税）扣缴 `royalty_bp` 进入领主国库，余量实物入持牌方 `AssetRegistry` 仓库（受航道运力与仓容限制）。
3. **密封评分拍卖、履约防囤积与安保退款**：
   - 领主挂牌设定 `term_months`（默认 60 月）、`min_upfront`、`royalty_bp`、`min_output` 与 `deposit_bond`（保证金）；经 1 个月密封竞标，玩家公司与合格 NPC `mining_corp` / `energy_corp` 同时出价（NPC 出价 $= \beta \cdot \text{NPV},\ \beta \in [0.65, 0.90]$，按风险折现）。按综合评分 $\text{Score} = \text{upfront} + \text{PV}(\text{royalty} \cdot q \cdot p_{\text{ref}})$ 决出中标者（同分按稳定 ID 破平）。
   - **防囤积**：首版禁止二级转卖；玩家公司对单一基础资源的国内特许总份额上限为 `60%`（领主可发特批豁免）；若无不可抗力（非封锁/交战）连续 3 个月产出 $< \text{min\_output}$，领主可零代价收回特许权并没收 `deposit_bond`。
   - **安保保证金条款**（解决“全额冻结 upfront 导致领主拿不到现金”的冲突）：中标价 `upfront` 中 **70% 立即入领主国库**，仅 **30% 留在 `Escrow(concession_id)` 作为安保履约备付金**（随期限线性解锁给领主）；若星系被敌方连续封锁/占领超过 2 个月，当月矿税暂停，且从该 30% 安保备付金按月向持牌方赔付停产损失——既让领主立刻有钱买船打仗，又保留了硬核护矿财政约束！

### 3.4 兵员训练、上船配员、大小舰队编组、后勤与自动战斗（`military/`）
（综合归因：Party A 4级船体与护屏比例 + Party B 交战宽度/纯整数结算/撤退 + Party C 互斥人口状态机/日初同步快照/穿甲公式）

1. **船体分级与蓝图自动化耦合**：
   - `data/ship_parts.json` 扩展至 4 级作战船体（`hull_corvette` 指挥点 1 / 基准员 40、`hull_destroyer` 指挥点 2 / 基准员 90、`hull_cruiser` 指挥点 4 / 基准员 240、`hull_battleship` 指挥点 8 / 基准员 550）+ 3 类民用/工程船体（矿船、货船、殖民开垦船）。
   - `ShipEngineeringReport` 新增固化字段：`crew_nominal`、`crew_min = ceil(0.5 * crew_nominal)`、`supply_per_day`、`armor_penetration`。高自动化航电/AI 火控可降低 `crew_nominal` 最高 `45%`，但显著增加功耗、产热、超导 BOM 与维护难度。
   - 成船交付时，其工程快照以定点整数冻结在 `ShipInstance` 上，后续蓝图修改不影响已服役旧船。

2. **互斥人口池与练兵配员**：
   - 行星人口严格划分为互斥状态：`CivilianPop ↔ Recruit → TrainingCohort(60天) → NavalReserve ↔ ShipAssigned → Casualty`。
   - 单船配员比 $x = \text{crew\_assigned} / \text{crew\_nominal} \in [0.50, 1.20]$（以千分位定点数计算）：
     - $x < 0.50$：硬拦截，禁止主动出航作战；
     - $0.50 \le x < 1.00$（缺编）：有效作战系数 $g(x) = x^2$（如 60% 配员仅发挥 36% 效能）；
     - $x = 1.00$（满编）：$g(x) = 1.00$；
     - $1.00 < x \le 1.20$（超编）：火力不增，损管抢修速度提升 $+0.8(x-1)$、强攻星球战力 $+1.0(x-1)$，但口粮与薪饷按总人数线性增加。

3. **舰队编组、护屏与后勤补给线**：
   - 舰队速度取最慢舰加速度，单次远征跃迁半径受最差舰剩余 $\Delta v$ 约束（按 $\lfloor \Delta v_{\text{fleet}} / \Delta v_{\text{hop}} \rfloor$ 计算）；超 `command_cap` 按 $\kappa_{\text{cmd}} = \text{cap} / \text{used}$ 衰减全队效率。
   - **大小舰混编护屏（Screening）**：设大型舰指挥点 $C_{\text{cap}}$（巡洋/战列）、小型舰指挥点 $C_{\text{small}}$（护卫/驱逐）；若 $C_{\text{small}} < 0.4 \cdot C_{\text{cap}}$，大型舰对小型突袭舰的回避率减半且受到额外 `+30%` 鱼雷穿甲伤害；反之小型舰火炮穿甲低，面对重甲战列输出受穿甲衰减公式压制，确保混编显著优于单一死球。
   - **后勤补给线**：经友方畅通航道按日消耗 `food`（按人数）、`energy`（按功率）与 `parts`（按 `100 - reliability` 磨损，直连公司订单需求！）。断补后 `supply_ratio` 每日降 `2%`（下限 `40%`），零库存则无法在野外修船。

4. **星系日级同步自动战斗（纯 Rust 整数定点数，零先手优势）**：
   - 敌对舰队同处星系时自动触发 `ActiveBattle`，每日取**日初只读快照**同时计算双方伤害并一并应用，绝无先手顺序偏差；伪随机流仅用 `hash(seed, battle_id, day, ship_id)`。
   - **星系交战宽度 $W(s)$**（如 16–32 指挥点，随恒星系空间与咽喉属性变化）：每日仅前 $W(s)$ 指挥点内的主力优先接敌（其余列队替补），限制超大舰队无限平方律秒杀。
   - 单舰有效火力与承伤（全部用 `Milli`/`i128` 整数运算）：
     $$F_i = \text{Fire}_i \cdot g(x_i) \cdot \text{Training}_i \cdot \text{Supply}_i \cdot \kappa_{\text{cmd}} \cdot \text{Uptime}_i(\text{reliability}_i)$$
     $$D_{i \to j} = F_i \cdot \frac{w_{ij}}{\sum_k w_{ik}} \cdot \text{Hit}(a_i, a_j) \cdot \frac{P_i}{P_i + \text{Armor}_j}$$
     其中 $\text{Hit}(a_i, a_j) = \text{clamp}\!\big(\frac{a_0 + a_i}{2a_0 + a_i + a_j},\ 0.20,\ 0.95\big)$，$w_{ij}$ 综合考虑护屏权重、船体吨位与目标优先级。
   - **自动撤退与战后回收**：单舰耐久 `< 35%` 或舰队总损失超过领主预设 `retreat_threshold` 时，按加速度对比判定紧急跃迁脱离（避免一战清零）；战损退场船回己方星港自动产生需要公司合金/L2零件的维修需求，阵亡舰员永久从兵员池扣除。

### 3.5 双频时钟、WebSocket 联机与 AI 搭档
- **日级固定管线（纯 Rust，0 Lua）**：
  `CommandBatch(按 (day, seat_order[Lord < Corp < AI...], seq) 全序) → 工厂/船坞/训练进度 → 舰队航行与封锁状态 → 后勤补给消耗 → 同步自动战斗 → 星系占领判定 → DemandLedger 日累计 → day += 1`
- **月结管线（每月 1 日）**：
  `Lua 规则修正 → 矿权与特许产出 → 市场与贸易门出清 → 利润/税收/分红与契约到期 → 行星人口治理与 R&D → Lua AI 搭档与 AI 敌国月度计划 → 守恒硬断言 → SQLite 快照 + month_hash 广播`
- **联机时钟与防僵局协议**：
  - 有效流速 = `if any_paused { 0 } else { min(want_lord, want_corp) }`；
  - 任一方可秒停，对方请求恢复后暂停方享有 **90 秒墙钟暂停租约**（每游戏月补充），超时自动恢复；
  - 仅双人联席危机事件（宣战、破产托管、宪章到期）强制双方暂停（单方确认或 30 秒超时继续）；
  - 断线宽限 **60 秒** 自动暂停，超时按房间策略切换 `Controller::Ai` 托管，断线方重连后收全量 `Snapshot` 并在下一个日界平滑夺回控制权。
- **消息幂等与零泄漏**：
  - 每条客户端命令带 `(room_id, seat, nonce)` 幂等键，持久化到 `cmd_log` 后才返回 `Ack`；
  - 客户端永远只收到经过 `project_view(&world, seat)` 裁剪后的 `SeatView` 与基于前后 `SeatView` 计算的 `PatchOp`（绝不从原始 `WorldV2` 生成 diff）。

---

## 4. 关键决策日志（Decision Log）

| # | 决策项 | 采用方案 | 被拒绝方案及原因 |
|---|---|---|---|
| D1 | **领主反垄断逃生阀** | **NPC 船厂标准报价上锚 + 战时征用令 `Requisition`**（Party B） | 拒绝 Codex 的「应急官营船坞（1.8x 成本）」：在领主侧再复制一套独立的造船队列与 BOM 消耗 UI 会显著膨胀状态机与前端复杂度，而 NPC 报价锚 + 战时征用令已能完美封堵公司坐地起价，且保持「只有公司能造船」的角色纯粹性。 |
| D2 | **星图生成底座** | **纯整数 Bridson + Gabriel + Kruskal MST + 跨区桥剪枝**（Party B）叠加 **分品类基础资源均衡与禁单桥隔首都校验**（Party C） | 拒绝 Codex「先画孤立两跳扇区再拼外围」的硬拼接法（容易导致几何布局机械、环形痕迹过重）与 Party A 的浮点 Delaunay（存在跨平台精度分叉风险）。 |
| D3 | **特许权安保退款机制** | **70% 牌照费即刻入国库 + 30% 留存 Escrow 按期解锁并充当封锁停产赔付池**（融合改造 Party B） | 拒绝 Party B 暗示的「长期冻结全额 upfront」：领主出让特许权的核心动机之一就是快速回笼现金救急打仗，若全额锁在 Escrow 会破坏特许权的财政意义；30% 备付池兼顾即时现金流与护矿刚性惩罚。 |
| D4 | **网络同步范式** | **权威服务端（Axum `RoomActor`）+ `SeatView` 投影增量 + 命令日志**（三方共识） | 拒绝 Paradox 式双端 Lockstep：项目已有 Rust HTTP/Axum 服务与零构建 JS 前端，客户端做完整确定性仿真成本极高，且权威服天然支持信息不对称防作弊与随时断线 AI 接管。 |
| D5 | **旧单人 `f64` 资金迁移** | **Phase 0 立即将权威资金迁入 `Ledger(Milli)`，旧 `f64` 仅保留派生展示**（Party B & C） | 拒绝在旧 `PolityTreasury.treasury: f64` 上直接打补丁：否则双主体复式守恒不变量必然因舍入漂移而失效，越晚改迁移代价越高。 |

---

## 5. 标定给 Stage 5 盲红队审查的重点高危面（Open Risks）

请 Stage 5 三方红队围绕但不限于以下高危缝隙进行极端反例攻击：
1. **30% 特许权安保备付池的激励失灵或套利风险**：领主拿到 70% 即时款后是否仍可能“卖完就跑”放任矿星被炸？或者玩家公司是否会故意诱导封锁套取 Escrow 赔款？
2. **战时征用令 `Requisition` 与 `audit_right = false` 的漏洞**：若公司现金为 0 或材料不足，强行下达征用单是否会卡死生产队列？没有 `audit_right` 时的 `1.15x` 市场基准核价是否会被公司用低成本工艺套利或被领主恶意压价？
3. **遗留 `ship_design.rs` 的 `f64`（如齐奥尔科夫斯基 `ln`）与 `Milli` 确定性边界**：交舰时冻结 `ShipEngineeringReport` 为定点数是否足以保障跨平台/升级回放一致性？Lua 钩子里的浮点运算是否仍有确定性漏洞？
4. **共享人口池（征兵 vs 公司雇工）的死循环**：战争期领主狂征兵导致公司缺工人停产、造不出新船、前线更惨进而狂征兵——是否存在无解的死亡螺旋？
5. **Phase 0 改造 `WorldState` → `WorldV2` 的迁移爆炸半径**：现有 `sc-core` 约 7000+ 行（`ship_company.rs` 2931 行、`engine.rs` 1915 行、`ecosystem.rs` 1602 行、`consumption.rs` 1503 行），全量推翻重构 `WorldState` 是否会导致 Phase 0 停滞失控？有没有更低破坏度的渐进式绞杀（Strangler Fig）边界？
6. **双视角零构建原生 JS 前端的交互复杂度与联机节奏割裂**：领主侧（星图/多星治理/外交/征兵/舰队/特许权/财政）与公司侧（四层制造/蓝图/R&D/专利/生态/投标/特许权）信息量巨大，双人在 2x/3x 实时推进下是否会出现一方疯狂暂停另一方干等发呆？

---

## 6. 分阶段落地路线（v1 草案，待 Stage 5 审查校准）

| 阶段 | 核心交付 | 量化验收门禁 |
|---|---|---|
| **Phase 0：地基与星图（不破现有玩法）** | `ledger.rs` + `assets.rs` + 旧 `f64` 资金迁移 + `WorldV2` 分层适配器 + `galaxy_gen.rs` + 旧档迁移器 | 100 万随机事务内部零差额；10,000 种子星图连通 100%、0 交叉、分品类 `≤±10%`、综合 Gini `≤0.04`、单次 `<50ms`；原 `cargo test --workspace` 与 120 月压测全绿且不退化 |
| **Phase 1：Web 联机垂直切片（双人可玩最小闭环）** | Axum `RoomActor` + WS 协议 + 共享时钟与断线 AI 接管 + `SeatView` 投影 diff + `Charter` + 定制军购（含 20/30/50 托管）+ 配员/单舰队/自动战斗 v1 + 1 敌国 + 双席 AI + 双视角原生 Web UI | 双浏览器联机 60 分钟零失步；3x 流速下行 `≤5 KB/s`；信息泄漏属性测试 0 泄漏；越权与 `ScheduleTask` 嵌套越权 100% 拒绝；0P 压测 120 月无负余额/NaN |
| **Phase 2：星球特许经营权与多星后勤闭环** | 多殖民地治理 + `concession.rs`（`Extraction`/`Offtake` 密封评分标、70/30 安保备付、防囤积收回）+ 补给线跳数与断补惩罚 + `Requisition` & `Receivership` 逃生阀 | 120 月压测玩家公司特许权份额落于 `20%–70%`；矿星封锁 3 月内向零件价格传导可测；极端机器人（极限税/拒单）120 月零死锁；`M_internal/GDP` 漂移 `≤±25%` |
| **Phase 3：全宇宙 AI 生态、4 级舰队条令与双人实测验收** | 6 个同构 AI 帝国（四态外交+防御同盟）+ 4 级船体护屏克制 + 完整回放与预设剧情图兼容 + 10 组真人 90 分钟双人实测调优 | 1000 种子各出生位胜率极差 `≤15pp`；纯大舰/纯小舰对混编胜率 `<45%`；128 星系/500 舰 120 月无头 `<30s`；≥8/10 真人对局出现 ≥2 次跨角色条件交换与策略联动 |
