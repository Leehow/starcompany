# Party A — 盲第一性原理设计初稿：StarCompany 非对称双人战略模拟（「帝国领主 × 国家垄断公司」）

## 1. 核心论点与边界裁剪

### 1.1 最核心的设计洞见：把“合作 + 博弈”落到三条硬稀缺约束上
双人非对称大战略最常见的失败只有两种：**各玩各的单机**（领主点地图、公司点工厂，中间只剩个冷冰冰的商店按钮）或**单边恶意锁死**（领主收 95% 重税把公司榨干，或公司坐地起价卡死领主防线）。

要让「紧密合作御敌」与「有限经济体内的真实分配博弈」同时成立，核心不是堆砌外交小游戏，而是把两人的命运焊死在 **三项物理与财政稀缺约束** 上：
1. **统一有限池的“财政—利润”拉锯（Zero-Printing Bilateral Coupling）**：
   - 全帝国（领主 + 公司）共享有限的星区实物产出与人口税基。领主每多拨 100 信用给军购/科研补贴，就少 100 信用用于殖民、外交贿赂或练兵；公司每多留存 100 信用用于扩厂/买矿星特许权，国家国库就少收 100 信用税/分红。
   - 双方通过 **「帝国宪章（Imperial Charter）」** 周期性议定 4 个核心分配参数（企业所得税率、国有股分红率、军购保底加价率/成本加成上限、特许权矿产分成率），任何单方强改宪章都需要付出硬成本（领主强改加政治动荡与公司效率惩罚；公司违约拒单扣特许信誉并触发领主向外部 NPC 船厂采购的逃生阀）。
2. **实物瓶颈的跨职业互锁（Physical-Military Interlock）**：
   - **领主缺兵员 ↔ 公司控自动化**：买船只是空船壳，领主必须从有限人口中训练水兵/军官配员上船。公司蓝图中的 `crew_required` 与高自动化航电直接决定领主能撑起多大舰队。
   - **公司缺廉价原料 ↔ 领主控矿星主权与防线安全**：领主掌握开垦出来的富矿星，可以官营，也可以把「开垦与采购特许经营权」拍卖/批给 NPC 开垦公司或玩家公司。玩家公司花大钱买下矿星特许权后，一旦领主前线失守或护航舰队没防住海盗，公司的矿星直接停产暴雷——天然迫使公司主动给前线舰队让利赶工。
3. **非对称星图结构制造战略张力（Symmetrical Home + Contested Frontier）**：
   - 程序化星图保证每个国家出生 1–2 跳内资源与宜居星严格均衡（杜绝开局死档），但在帝国交界的中立咽喉区投放高品位稀有矿星与战略星门。想拿超额利润（公司）或想扩疆收税（领主），必须合谋打下并守住这些边境咽喉。

### 1.2 明确边界裁剪（拒绝做什么）
1. **拒绝微操/单舰物理模拟**：战斗仅在星系级按日 tick 自动交战（类《群星》），通过舰队编组、射程/吨位克制、装甲/火力/加速度/可靠度/舰员满编率与后勤补给率决定战果，不做二维弹道或手动技能释放。
2. **拒绝无限星球微操**：单星球沿用并精简 `HomeworldState`（人口、岗位槽、少数核心区块/建筑、稳定/治安、资源特许权槽），不引入《群星》后期几十个星球逐格造建筑的微操灾难；领主将大量边缘星球的开发外包给特许开垦公司正是天然减负机制！
3. **拒绝双人实时自由改价无限嘴炮**：经济博弈全部结构化为**明确契约模板**（招标标书、特许权竞标、宪章修订提案、利润分红与补贴拨款），确保单人 AI 搭档也能完全执行同等博弈逻辑，且不引入聊天室阻塞游戏节奏。
4. **拒绝逐帧网络状态全量同步**：保持现有纯 Rust 每日 tick + 每月 1 日宏观结算双频模型，WebSocket 仅同步日级轻量增量快照（`DailyDelta`）与月结全量校对，严格零 Lua 跨界于日循环。

---

## 2. 整体架构与模块契约

### 2.1 系统分层与数据流图

```text
+-------------------------------------------------------------------------+
|                    Web 前端 (零构建原生 HTML/CSS/ES Modules)             |
|  [大厅/房间/选角/星图参数]   [领主视角 UI]          [公司视角 UI]          |
|    - 选 Lord / Corp / AI    - 星图/疆域/外交       - 轨道厂房/四层产线    |
|    - 共享时钟与暂停栏       - 殖民地/特许权发包    - 蓝图设计院/研发专利  |
|                             - 练兵/配员/大小舰队   - 军购投标/特许权竞标  |
|                             - 财政税率/宪章/预算   - 财务利润/分红面板    |
+------------------------------------+------------------------------------+
                                     | WebSocket (/ws/:room_id) + HTTP RPC
+------------------------------------v------------------------------------+
|              sc-server (Axum 0.8 权威房间服 + 共享时钟调度器)              |
|  RoomManager: HashMap<RoomId, RoomSession>                              |
|  - 玩家令牌与角色鉴权 (ActorRole::Lord | ActorRole::Corp | Observer)     |
|  - 共享时钟引擎 (Pause voting / min-speed negotiation / Tokyo interval)  |
|  - 视图过滤器 (Projection): 按角色裁剪敏感信息并广播 DailyDelta/Event     |
+------------------------------------+------------------------------------+
                                     | Rust 函数调用 (单写锁串行化 Command)
+------------------------------------v------------------------------------+
|                   sc-app (Unified Command & Save Service)               |
|  dispatch_for_role(save_id, actor_role, Action) -> ActionOutcome        |
+------------------------------------+------------------------------------+
                                     |
+------------------------------------v------------------------------------+
|                  sc-core (纯 Rust 确定性仿真内核, Milli定点数)            |
|  WorldStateV2:                                                          |
|  +-- GalaxyState (程序化星图: SystemNode / Hyperlane / Planet / Deposits) |
|  +-- SharedSector (市场价格 / 贸易门 / NPC帝国列表 / NPC生态公司 / 时钟)  |
|  +-- LordState (独立国库 / 多殖民地 / 兵员池&训练队列 / 舰队编组 / 宪章)  |
|  +-- CorpState (企业现金 / 四层库存 / R&D / 蓝图&专利 / 船坞 / 特许权)   |
|  +-- BilateralLedger (双边契约: 军购标书 / 特许经营合同 / 宪章提案 / 审计) |
|  新模块:                                                                 |
|  - galaxy_gen.rs   (确定性星图生成 + 均衡验收校验器)                      |
|  - combat.rs       (星系自动交战 + 船体/兵员/后勤修正 + 战损)            |
|  - franchise.rs    (星球特许权挂牌/竞标/直采/矿税/断供停产)              |
|  - diplomacy.rs    (AI 帝国领土扩张/外交条约/战争宣战与目标)              |
|  - ai_partner.rs   (领主 AI / 公司 AI 搭档决策桥接 -> Lua Utility AI)    |
+------------------------------------+------------------------------------+
          | 月结/事件/AI粗粒度钩子                  | SQLite 快照与账本
+---------v---------------+              +---------v----------------------+
| sc-script (Lua 5.4 VM)  |              | sc-storage (SQLite WAL)        |
| - lord_ai.lua           |              | - saves (WorldStateV2 JSON)    |
| - corp_ai.lua           |              | - bilateral_ledger_log         |
| - empire_ai.lua         |              | - monthly_economy_snapshots    |
| - dual_events.lua       |              +--------------------------------+
+-------------------------+
```

### 2.2 核心模块与文件契约
- `crates/sc-core/src/galaxy_gen.rs`（新增）：
  - `pub fn generate_galaxy(seed: &str, cfg: &GalaxyGenConfig, rules: &GameRules) -> Result<GalaxyState, CoreError>`
  - 输入 `GalaxyGenConfig { system_count: u16 (24/40/60), shape: Spiral|Ring|Cluster, ai_empire_count: u8 (3..=6), richness: f64, balance_tolerance: f64 }`。
- `crates/sc-core/src/state.rs`（重构拆分）：
  - 保留 `WorldState` 顶层包装但演进为清晰的子结构：`galaxy: GalaxyState`、`lord: LordState`、`corp: CorpState`、`bilateral: BilateralState`、`sector: SectorState`（整合原 `market`、`consumption`、`ecosystem`、`ai_empires`）。
  - 新增 `pub enum ActorRole { Lord, Corp, System }`。
  - `Action` 枚举拆分为三类权属校验函数 `action.required_role() -> ActorRole`（含 `Shared` 类别仅用于时钟/联席事件投票），`apply_action_as(state, rules, hooks, role, action)` 在入口强制鉴权，防止任何前端越权调用。
- `crates/sc-core/src/franchise.rs`（新增）：
  - 管理 `PlanetConcession` 生命周期：`Listed`（领主挂牌）→ `Bidding`（玩家公司 + 合法 NPC `mining_corp`/`energy_corp` 月度竞标）→ `Active`（按月产出直供 + 扣矿税/分成）→ `Blockaded`（星系交战或敌占停产）→ `Expired / Revoked`。
- `crates/sc-core/src/combat.rs`（新增）：
  - 日级推进舰队航行与星系遭遇战（纯 Rust 零 Lua），每 1 天结算一轮自动交火与损管恢复，产出 `BattleReport` 与战损记录（同时写入 `DemandLedger` 触发真实军工需求）。
- `crates/sc-server/src/room.rs`（新增）+ `web/js/transport.js`（升级）：
  - 新增 `GET /ws/{room_id}?token=...` WebSocket 端点与房间 REST API（`POST /api/rooms/create`, `POST /api/rooms/join`）。
  - 保留原有 HTTP `/api/{method}` 与 Tauri IPC，单人离线桌面端可直接走 `LocalSession` 复用同一套 `dispatch_for_role`。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 确定性程序化星图生成与资源均衡算法（`galaxy_gen.rs`）

采用 **「蓝噪声布点 → 最小生成树 + 咽喉稀疏加边 → 极大最小距离出生点 → 分层均衡配额」** 四阶段确定性算法（全流程使用 `DeterministicRng::from_seed(seed)`，绝不依赖 `HashMap` 迭代顺序，一律使用 `BTreeMap`/`Vec` 索引）：

1. **阶段 A：恒星节点生成（Poisson-Disc / Blue Noise + 形态掩膜）**
   - 在归一化画布 `[0, 1200] × [0, 800]` 上按形态函数（`Spiral` 旋臂、`Ring` 环带、`Cluster` 星团）拒绝采样 $N$ 个星系（默认 $N=36$），强制任意两星系欧氏距离 $d \ge d_{\min}$，防止视觉重叠。
2. **阶段 B：超空间航道与咽喉点构建（Planar Gabriel + MST + Chokepoint Pruning）**
   - 先求所有星系的 **Delaunay 三角剖分**（或简化为 Gabriel 图：边 $(u,v)$ 存在当且仅当以 $uv$ 为直径的圆内无其他星系），保证航道无交叉。
   - 取欧氏权重的 **最小生成树（MST）** 保证 100% 连通、零孤岛。
   - 对非 MST 的 Gabriel 边，按星团划分（用 $K$-means 聚成 $M = \text{empires} + 2$ 个星域 cluster）：**同星域内**保留 45% 短边形成局部网状机动；**跨星域边界**仅保留 1–2 条最短桥接边——天然造出《群星》味十足的 **战略咽喉点（Chokepoints）**！
3. **阶段 C：公平出生点放置（Farthest-Point Sampling on Graph Hop Distance）**
   - 选出 $E = 1 + N_{\text{AI}}$ 个帝国首都星系，最大化任意两首都之间的最小航道跳数 $h_{\min}$（要求 $h_{\min} \ge 4$ 跳），保证开局不会被贴脸秒杀。
   - 将所有星系按到最近首都的跳数分类：
     - **核心出生带（Ring 0–2）**：首都 + 1–2 跳内 3–4 个星系；
     - **中立扩张带（Ring 3）**：各帝国向外扩张的首轮缓冲；
     - **边境咽喉争夺带（Frontier Chokepoints）**：跨星域桥接星系及中心高危星区。
4. **阶段 D：资源与宜居星均衡配额校验（Balance Invariant）**
   - 为每个帝国 $i$ 定义**开局星域综合资源分（Start Score）**：
     $$S_i = w_p \cdot P_i^{\text{hab}} + w_m \cdot M_i + w_e \cdot E_i + w_f \cdot F_i$$
     其中 $P_i^{\text{hab}}$ 为 2 跳内保证生成的宜居可殖民星数（**硬保障每国恰好 2 颗宜居星**，与《群星》Guaranteed Habitable Worlds 对齐），$M_i, E_i, F_i$ 分别为 2 跳内矿物/能量/农业矿脉总产出潜力。
   - **均衡修正器**：随机撒完矿脉后，计算全体帝国均值 $\bar{S}$；若任意帝国满足 $|S_i - \bar{S}| / \bar{S} > 0.08$（8% 容差带），确定性微调其 Ring 1–2 非首都星系的矿脉档位直到所有国家落入 $[\,0.92\bar{S},\ 1.08\bar{S}\,]$，且单类基础资源（矿/能/粮）均不低于均值 85%。
   - **边境高价值投放**：在咽喉争夺带与星系中心投放稀缺高品位富矿星（如高合金/超导原矿倍率 $1.8\times$ 的行星、古代星门遗迹），成为后期领主抢地与公司高价抢购特许权的核心焦点。

### 3.2 双主体有限经济、复式守恒与利润/税负博弈机制

#### 账本拆分与严格守恒不变量
- **领主资产（`LordState`）**：`treasury: Milli`（唯一结算币 `trade`）、`stockpile: BTreeMap<String, Milli>`（国家直属原料与军粮/能源补给库存）、`manpower_pool`（可征人口与已训海军兵员）、`colonies: Vec<ColonyState>`、`war_bonds_issued: Milli`。
- **公司资产（`CorpState`）**：`cash: Milli`（唯一结算币 `trade`）、`inventory_l0 / l1 / l2`（公司四层库存）、`rd: RdState`、`shipyard`、`blueprints`、`patents`、`concessions: Vec<ConcessionId>`、`state_equity_pct: f64`（国有持股比例，默认 25%，可随宪章/注资调整）。
- **复式守恒不变量（Conservation Invariant）**：
  所有内部双边转账函数 `transfer_trade(from, to, amount, reason)` 必须满足：
  $$\Delta \text{Lord.treasury} + \Delta \text{Corp.cash} = 0 \quad (\text{精确到 } 10^{-3}\ \text{Milli 整数单位})$$
  全宇宙货币净增量 $\Delta M_{\text{sector}}$ 严格等于：`税基铸币 + 战争债券净发行 + 跨星区贸易门净顺差 - 系统维护/消费销毁 - 债券还本付息 - 贸易门净逆差`。

#### 核心经济分配机制：「帝国宪章（Imperial Charter）」+ 利润三分法
每 12 个月（或危机触发时）双方可协商更新宪章四参数（带硬上下限防恶意锁死）：
1. **企业所得税率 $\tau_{\text{corp}} \in [5\%, 45\%]$**：按公司当月**正净利润**征收（亏损月不收，防止把公司税死）：
   $$\text{Tax}_{\text{corp}} = \max(0,\ \Pi_{\text{gross}}) \cdot \tau_{\text{corp}}$$
2. **税后利润分配（公司玩家操控 + 宪章约束）**：
   公司税后净利 $\Pi_{\text{net}} = \Pi_{\text{gross}} - \text{Tax}_{\text{corp}}$ 拆为三块：
   - **国有分红**：$\Pi_{\text{net}} \cdot \text{state\_equity\_pct} \cdot \delta_{\text{div}}$ 直接打入领主国库（$\delta_{\text{div}} \in [0.2, 0.8]$ 为公司设定的分红倾向，若长期过低会降帝国信任度，领主可提高税率或削减垄断度反制）；
   - **研发与扩产留存**：进入公司 `rd_reserve` 与运营现金；
   - **高管/资本绩效分（公司个人评价）**：记入公司估值与市值，不影响现金守恒。
3. **国家科研/军工定向补贴（领主操控）**：
   领主可每月向公司拨付 `rd_subsidy`（直接抵扣公司课题预算）或提供**国库低息紧急贷款/注资**（注资换取 `state_equity_pct` 提升 +5%，让领主以后分走更多红利！）。
4. **垄断保护度 $\mu \in \{\text{独家垄断}, \text{优先招标}, \text{开放市场}\}$**：
   - `独家垄断`：帝国全部军购单默认优先给玩家公司，但公司对国单的利润率受宪章上限约束（如成本加成 $\le 35\%$）；
   - `优先招标`：领主发单时，玩家公司与外部 NPC 船厂同时报价，领主可自由选择（既保底又不怕玩家漫天要价）；
   - `开放市场`：允许领主直接向星区 NPC 船厂买现货（但 NPC 船通常缺少针对前线定制的自动化/装甲配置）。

### 3.3 星球开垦与「资源开垦/采购特许经营权」闭环（`franchise.rs`）

领主占领新星系并勘探行星后，每颗行星的每个资源区（如富矿带、地热/聚变能源区、稀土精炼带）有两条开发路径：
1. **官营直管（State-Operated）**：领主消耗国库建矿区，占用 `admin_cap`（行政容量），超容会增加全国行政维护惩罚；产出 100% 归领主库存。
2. **出让特许经营权（Concession Charter）**：领主不占行政容量，将资源块挂牌为 `PlanetConcession`：
   ```rust
   pub struct PlanetConcession {
       pub id: String,
       pub system_id: String,
       pub planet_id: String,
       pub resource_id: String,        // minerals / energy / food / rare_alloy_ore
       pub kind: ConcessionKind,       // Extraction (直接开采权) | ExclusiveProcurement (独家统购权)
       pub holder: ConcessionHolder,   // PlayerCorp | NpcEcoCompany(String)
       pub term_months: u32,           // 默认 60 个月 (5年)
       pub remaining_months: u32,
       pub upfront_fee: Milli,         // 牌照竞标价（一次性入国库）
       pub royalty_rate: f64,          // 矿产分成/资源税率 10%..35%
       pub base_monthly_output: Milli, // 矿脉基础月产
       pub infra_level: u8,            // 持牌公司可自费投资升级产能 (1..=3)
       pub status: ConcessionStatus,   // Active | Blockaded | Damaged
   }
   ```
- **两种特许权的区别**：
  - **开垦开采权（`Extraction`）**：持牌方（玩家公司或 NPC `mining_corp`/`energy_corp`）需派工程/采矿船投产并付月运维费，按极低边际成本（约市场基准价 $0.45\times$）直接挖出 L0 原料，其中 $(1 - r_{\text{royalty}})$ 归持牌方仓库，$r_{\text{royalty}}$ 按月折算货款或实物上交领主国库。
  - **独家采购权（`ExclusiveProcurement`）**：针对已由领主官营开垦的星球，持牌公司一次性付牌照费买断该星球全部出口配额的**优先低价统购权**（市场价 $0.78\times$ 锁定收购），可以自用造船，也可以加价转卖给星区其他买家赚差价。
- **竞标机制与三方动态平衡**：
  - 领主挂牌设定底价与分成率后，经过 1 个月竞标期：玩家公司可出价竞拍，同时符合条件（现金充足且同类型）的 NPC `mining_corp` / `energy_corp` 由确定性估值公式 $\text{NPV} = \sum_{t=1}^{T} \beta^t \cdot (\text{预期月净利})$ 自动出价。
  - **战区联动风险**：一旦该星系进入交战或敌军封锁（`Blockaded`），特许权当月产出直接归零但固定维护费照扣；若星系沦陷超过 3 个月，持牌方前期投入的 `infra_level` 损毁。**这意味着公司买得越多、越靠近边境富矿，就越有动力低价赶工帮领主造精锐护航舰队。**

### 3.4 兵员训练、上船配员、大小舰队编组、后勤补给与自动战斗（`combat.rs`）

#### (1) 船体分级与蓝图舰员耦合（扩展 `ship_parts.json` & `ship_design.rs`）
新增 4 级作战船体 + 2 类功能船体，全部沿用现有 `stern`/`exterior`/`internal`/`hardpoint` 硬物理校验，新增两个核心字段：
- `base_crew_req: u32`（额定满编舰员数）
- `hull_class: HullClass`（`Small`: 护卫舰 Corvette / 驱逐舰 Destroyer；`Capital`: 巡洋舰 Cruiser / 战列舰 Battleship；`Support`: 殖民开垦船 / 矿船 / 货船）
- 航电/AI 部件提供 `crew_reduction_pct`（最高减员 45%，但高耗电、高产热、高超导成本）：
  $$\text{Crew}_{\text{req}} = \max\!\left(\text{Crew}_{\min},\ \left\lceil \text{base\_crew\_req} \cdot (1 - \sum \text{crew\_reduction\_pct}) \right\rceil\right)$$

| 船体级别 | 分类 | 定位与克制 | 额定舰员基准 | 指挥点数占用 (`cmd_size`) |
|---|---|---|---|---|
| 护卫舰 (`hull_corvette`) | 小型 | 高回避、高速拦截、反海盗护航、拆战列鱼雷 | 40 | 1 |
| 驱逐舰 (`hull_destroyer`) | 小型 | 反护卫/防空护屏、高机动前卫 | 90 | 2 |
| 巡洋舰 (`hull_cruiser`) | 大型 | 均衡中坚、远程火力、抗线 | 240 | 4 |
| 战列舰 (`hull_battleship`) | 大型 | 重甲旗舰、超远程主炮、拆星堡 | 550 | 8 |

#### (2) 领主练兵与上船配员机制
- **两级兵员池**：`recruits`（从各殖民地人口按征兵法每月征募，过多征兵会挤压星球民用工人产出）→ 在军校/训练营消耗 `trade` + `consumer_goods` 经 60 天训练为 `trained_crew`（带训练等级 `training_exp` $0.7\sim 1.3$）。
- **每艘实船独立配员比例** $\rho = \text{crew\_assigned} / \text{Crew}_{\text{req}} \in [0.5,\ 1.2]$：
  - 低于 `0.5` 无法出港作战（硬拦截）；
  - **缺编 ($0.5 \le \rho < 1.0$)**：战斗效率非线性惩罚 $\eta_{\text{crew}} = \rho^{1.35}$（例如 60% 配员仅发挥 50% 射速/闪避/损管）；
  - **满编 ($\rho = 1.0$)**：100% 发挥蓝图性能；
  - **超编 ($1.0 < \rho \le 1.2$)**：额外配损管/陆战班，损管维修速度 $+25\%$、星球强攻战力 $+30\%$，但人力薪饷与补给消耗 $+35\%$。

#### (3) 大小舰队编组与后勤补给线
- 每支舰队受领主科技与军官上限的 `fleet_command_cap`（如初期 20 点，后期 80 点）约束，领主自由搭配大小船配比：
  - **护屏收益（Screening Bonus）**：大型主力舰（巡洋/战列）若缺少足够小型护屏舰（要求 `small_cmd >= 0.4 * capital_cmd`），被敌方小型鱼雷艇突脸时闪避减半、承伤 $+35\%$；反之纯小船队在面对重甲战列/星堡时因穿甲不足输出大减。
- **后勤补给（领主负责）**：
  - 舰队月维护消耗 `energy` + `food`（按舰员数）+ `alloys/parts`（按 `100 - reliability` 计算磨损！低可靠度廉价船会让领主后勤崩盘）。
  - **补给线跳数惩罚**：按到最近己方补给星港的航道跳数 $d_{\text{supply}}$（需航道畅通无敌占），若超过舰队最小 $\Delta v$ 覆盖半径或补给库存不足，触发 `supply_ratio < 1.0`，直接线性削减火力与维修能力。

#### (4) 《群星》式星系自动交战模型（纯 Rust 日级结算）
当敌对舰队同处一个星系时自动进入 `ActiveBattle`，按日（每日 1 轮，通常 5–20 天分出胜负）自动结算，零手动操作：
- **三段交火优先级**：远程主炮（战列/巡洋优先）→ 中程齐射 → 近距混战（护卫/驱逐）；
- **单船有效输出与生存公式**：
  $$\text{DPS}_{\text{eff}} = \text{firepower} \cdot \eta_{\text{crew}} \cdot \text{training\_exp} \cdot \text{supply\_ratio} \cdot \text{tracking\_vs\_evasion}(\text{class}_a, \text{class}_d)$$
  $$\text{Evasion} = \text{clamp}\!\left(k_{\text{class}} \cdot \frac{\text{acceleration\_ms2}}{\text{wet\_mass}^{0.25}} \cdot \eta_{\text{crew}},\ 0.05,\ 0.78\right)$$
  $$\text{Damage}_{\text{net}} = \text{DPS}_{\text{eff}} \cdot \frac{100}{100 + \text{armor}_{\text{eff}}} \cdot \text{hull\_reliability\_factor}$$
- **紧急跃迁撤退（Disengage）**：单船血量低于 30% 时按舰员训练度与加速度判定脱离战场（避免全灭死局），高可靠度+高加速度战舰存活率显著更高；战后阵亡舰员真实从领主兵员池扣除、毁伤船体需回星港消耗合金与 L2 零件维修（直连公司订单需求！）。

### 3.5 共享时钟、联机同步与 AI 搭档决策循环
- **权威时钟状态机（`RoomClock`）**：
  - `speed_pref: HashMap<ActorRole, SpeedTier>`（`Paused=0, S1=1, S2=2, S3=3`）；
  - 有效流速 = `if any_paused { 0 } else { min(lord_pref, corp_pref) }`；
  - 谁暂停，顶部明确广播 `paused_by: Lord | Corp | Event`；为防误卡，对方可点击「请求恢复」（带 5 秒提示），且**仅双人联席危机事件**强制双方暂停，单方普通事件只弹本方角标不暂停全局（可配置）。
- **单人 AI 搭档与 AI 敌国（复用 `sc-script` Lua 效用引擎）**：
  - 沿用现有「Rust 枚举合法动作 + Lua `ai_weight` 效用评分」两阶段架构：
    - `scripts/ai/lord_ai.lua`：当领主由 AI 托管时，按预算比例自动分配开垦、挂牌特许权（当行政超容或现金紧张时自动挂牌！）、练兵配员、向玩家公司发定制船单（按前线敌情动态提装甲/Δv/省人指标）、调舰队打仗。
    - `scripts/ai/corp_ai.lua`：当公司由 AI 托管时，优先响应玩家领主发出的国家军购单、按利润竞标领主挂牌的特许权、研发缺口科技并自动设计达标蓝图。
    - `scripts/ai/empire_ai.lua`：驱动星图上所有其他 AI 帝国（同样有简化国库、领土扩张、造舰与宣战/结盟行为），保证宇宙是活的。

---

## 4. 关键风险、边界陷阱与逃生舱

| # | 具体失效场景 | 根因分析 | 精确缓解与逃生舱方案 |
|---|---|---|---|
| 1 | **领主恶意/误操收重税或公司恶意坐地起价导致双人死锁** | 若双方互相卡死对方核心产出，游戏会停滞无聊且 10 年压测崩溃。 | ① 宪章参数带硬上下限（税率 `5%-45%`、军购成本加成封顶）；② 领主拥有**外购逃生阀**（非独家垄断时可向 NPC 船厂采购标准现货船，或发紧急国债）；③ 公司拥有**外贸逃生阀**（可承接中立星区商业单/向他国出口民船/收取专利版税），任何一方都不可能被另一方一键饿死。 |
| 2 | **程序化星图生成“孤岛/贴脸/贫矿死档”** | 随机拓扑容易把某帝国困死在死胡同里，或者 2 跳内没矿没宜居星。 | 在 `galaxy_gen.rs` 内置强制**生成后断言校验器**：① BFS 连通性 = 100%；② 任意两首都跳数 $\ge 4$；③ 每国 2 跳内必有 2 颗宜居星且综合资源分在均值 $\pm 8\%$ 内；若 1 次采样不达标则基于确定性子种子重试（最多 16 次）并应用微调均衡器。 |
| 3 | **双人联机出现“状态分叉”或高频日 tick 带宽爆炸** | 若客户端各自算逻辑会因浮点/顺序差异 desync；若每天全量序列化整个 `WorldStateV2` JSON（数百 KB），3x 流速下带宽与序列化延迟飙升。 | ① 严格采用**服务端单源权威仿真**，客户端零逻辑计算，只发 `Action`、收状态；② 每日 tick 仅广播轻量化 `DailyDelta`（日期、舰队坐标、战斗血条、工厂/船坞进度条，约 1–3 KB/天），每月 1 日结算或重连时下发按角色裁剪的完整快照 `RoleSnapshot`。 |
| 4 | **特许经营权引发“无限刷矿通胀”或“买断后烂尾”** | 若特许矿区产出不受储量或基建约束，会导致 L0 原料崩盘；若公司抢拍了特许权却不投产占着茅坑不拉屎，领主血亏。 | ① 矿脉产出受 `base_monthly_output * infra_level` 硬顶与星区总消费需求匹配（复用贸易门泄压阀）；② 设立**最低产能履约条款**：持牌方若连续 6 个月未派矿船/产能利用率 $< 25\%$（非战时封锁），领主可零违约金强制收回特许权并重新拍卖！ |
| 5 | **兵员枯竭或战舰滚雪球（赢家通吃）** | 打输一场主力决战后若舰队全灭且兵员清零，领主可能 5 年缓不过来，公司也没钱接单。 | ① 战斗内置 **30% 血量紧急跃迁脱离机制**，保留种子兵员与残船（直接转化为高利润“大修/翻新订单”给公司，反而创造战后协作高潮！）；② 战争厌战度与补给线跳数惩罚天然限制胜方无限长驱直入，给败方喘息重整窗口。 |
| 6 | **10 年无头压测中 `Lord + Corp + 多AI帝国` 数值发散或性能退化** | 从 1 主体扩到双主体+多AI国+多星系自动战斗，若日 tick 引入 Lua 或 $O(N^2)$ 扫描会拖垮 120 月仿真。 | 强制守恒：**所有日级逻辑（航行、战斗、工厂、船坞、每日消费）100% 纯 Rust 无 Lua**；所有 AI 决策（领主/公司/敌国/生态公司）严格按月 1 日触发；120 月无头压测必须作为 CI 硬门槛校验（耗时 $< 2\text{s}$、零负库存、零 NaN、价格区间收敛）。 |

---

## 5. 待进一步核验的开放问题

1. **双人“宪章分配博弈”的精确均衡点**：税率区间（`5%-45%`）、国有持股分红机制与领主注资稀释股权的比例，在真实玩家对抗/合作与 10 年双 AI 自博弈中，是否存在“领主永远最优选最低税+最高分红”的占优策略退化？需要通过无头参数扫描验证是否存在真正的帕累托权衡曲线。
2. **特许经营权的拍卖定价与二级流动性**：除开局一轮暗拍/明拍外，是否需要允许特许权在 NPC 开垦公司与玩家公司之间中途转售，还是到期自动回流重拍更利于避免投机套利与复杂度爆炸？
3. **《群星》式自动战斗的兰彻斯特平方律失衡**：若完全按线性集火，舰队规模大 20% 往往打出 0 战损碾压（雪球效应过强）。需要在数值模型中确定**战场宽度/集火分散系数**与**小型护屏舰拦截概率**的精确公式。
4. **双人联机断线重连与 AI 临时接管边界**：双人局中一方断线超过 30 秒时，应该强制暂停等重连，还是允许房主切为「AI 临时托管」并在断线方重连后无缝交回控制权？
5. **程序化星图规模与单屏可读性上限**：原生 Canvas/SVG 星图配合 Voronoi 动态疆域渲染，在 40–60 星系规模下缩放流畅度与领土边界重算开销需要实测基准（现有 `systems.json` 仅 20 星系）。

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

| 阶段 | 核心交付范围 | 可量化硬验收门槛 |
|---|---|---|
| **Phase 0：程序化星图与双主体内核拆骨** | ① 新增 `galaxy_gen.rs`（确定性星图生成+咽喉点+资源均衡校验）；② `WorldState` 拆分为 `GalaxyState` + `LordState` + `CorpState` + `BilateralState`；③ 实现 `ActorRole` 权限校验与复式转账守恒接口；④ 迁移现有单元测试。 | • 同种子生成 100 次星图哈希 100% 一致；<br>• 1000 组随机种子连通率 100%、每国 2 跳内宜居星 = 2、开局资源分误差 $\le \pm 8\%$；<br>• 所有双边转账单测满足 $\Delta\text{Lord}+\Delta\text{Corp}=0$（0 误差）；<br>• 现有 `cargo test --workspace` 全绿。 |
| **Phase 1：Web 联机房间 + 双视角 UI + AI 搭档骨架** | ① `sc-server` 新增 WebSocket 房间、选角鉴权、共享时钟与暂停协商、角色视图过滤与 `DailyDelta` 推送；② `web/` 拆出「开房大厅」「领主主视图」「公司主视图」；③ 接入 `lord_ai.lua` 与 `corp_ai.lua` 基础版，支持 2P / 1P+AI / 0P 运行。 | • 两浏览器标签页连同一房间，双角色越权 RPC 100% 返回 `403`；<br>• 1x/2x/3x 时钟同步延迟 $< 100\text{ms}$，暂停/恢复双方状态零错位；<br>• `DailyDelta` 体积 $< 5\text{KB/day}$；<br>• 1P 选任意角色 + AI 搭档连续跑 36 个月无报错无死锁。 |
| **Phase 2：双人核心经济闭环（宪章 + 特许经营权 + 定制军购）** | ① 完整落地「帝国宪章」税率/分红/补贴/垄断度；② 落地 `franchise.rs` 星球开垦与开采/采购特许经营权拍卖（玩家公司 vs NPC 开垦公司竞标）；③ 落地领主向公司发定制船单（含自动化舰员上限指标）→ 公司交付入领主船坞。 | • 领主挂牌特许权后，玩家公司与 NPC 开垦公司竞标、直采、矿税分成、战时封锁停产全链路集成测试通过；<br>• 120 个月（10 年）纯双 AI 无头压测耗时 $< 2.5\text{s}$，价格收敛在 `[0.65x, 1.85x]`，双主体零负现金、零 NaN、领主与公司均未破产停滞。 |
| **Phase 3：练兵配员 + 大小舰队编组 + 自动战斗 + 多 AI 帝国** | ① `ship_parts.json` 补齐驱逐/巡洋/战列/殖民船体与 `crew_required`/自动化航电；② 领主征兵训练、单船配员（缺编/满编/超编）、大小舰队护屏与补给线；③ 落地 `combat.rs` 星系自动交战与紧急脱离；④ `empire_ai.lua` 驱动周边 AI 帝国扩张与宣战。 | • 缺编/低可靠度/无护屏舰队在对照测试中可量化显著劣于满编精锐混编舰队；<br>• 战损船只自动拉动维修与补船订单进入 `DemandLedger`；<br>• 完整双人实机联机对局可从开局星图生成一路打通「开垦 → 拍卖特许权 → 定制造舰 → 练兵配员 → 灭敌夺星 → 战后分红」完整闭环。 |
