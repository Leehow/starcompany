# StarCompany 非对称双人战略模拟 · 三方会审最终硬化设计规范 (`06_final_design.md`)

> **三方参与模型（实测解析）**：
> - **Party A（Coordinator / Host Agent）**：统筹综合与独立盲稿/盲审
> - **Party B（Claude CLI）**：`claude-fable-5-2`（Stage 1 `medium` + Stage 5 `high`）
> - **Party C（Codex CLI）**：`gpt-6.3-astra`（Stage 1 `medium` + Stage 5 `high`）
> - **执行配置**：`standard` 档（2 波盲设计 + 盲红队审查 | `lit=off` | `review=on` | `proposal=off`）
> - **基线代码**：`main@d04d10c`（`/Users/haoli/leehow/code2/star`）

---

## 1. 红队审查全量闭环矩阵（Review Closure Matrix）

三方 Stage 5 红队共识别 **14 项 `BLOCKER`** 与 **19 项 `MAJOR`**（含多处跨模型独立收敛），100% 闭环如下：

### 1.1 BLOCKER 级缺陷闭环（14/14 全部关闭）

| 编号 | 来源 | 缺陷摘要 | 裁决 | 最终硬化方案（对应章节） |
|---|---|---|---|---|
| **CL-B1** | `Codex B1`, `Claude M3` | 现有 `ship_company.rs:2533–2569` 存在 NPC 交舰全额收款而国库仅扣 `0.35×` 的隐性印钞；`Σ_all ≡ 0` 若允许任意向 `External` 记账则为恒真式 | **Accepted & Fixed** | 引入 `TxKind` 枚举并严格限定 `External` 仅接受 `{Genesis, TradeGate, WarBond, BondService}` 白名单；增加 SFC 独立断言 `ΔM_internal == net_external_flow`；修复既有 `0.35×` 截断漏洞（§3.2） |
| **CL-B2** | `Claude B1` | 公司可通过月末 `RdExpense` 全额抵扣 + 压低现金至 `C_safe` 合法将税与分红归零；且 `e·d = 6.25%` 使股权谈判沦为装饰 | **Accepted & Fixed** | `RdExpense` 税前抵扣封顶 `30% × GrossProfit`（超额结转 12 月），capex 资本化按 24 月折旧；设最低替代税 `AMT = max(τ·Π, 200bp × 国单收入)`；合并 `e×d` 为单一 `profit_share_bp`（初值 `1500 bp`，上限 `4500 bp`）；未付分红计入 `DividendPayable` 并在清偿前冻结新矿权竞标与新开 R&D（§3.2） |
| **CL-B3** | `Party A B1`, `Claude B2`, `Codex B2` | 战时征用令 `Requisition` 在公司零现金/缺料时无法开工或违反 `I2`；`Exclusive` 下 NPC 报价不可成交；未定义“合规流标”；`Receivership` 两分支均可卡死；20% 备料款无担保 | **Accepted & Fixed** | ① 任意垄断度下 NPC 通用船厂报价**均可真实成交**，`Exclusive` 改为公司 **72h 匹配权**；② `Requisition` 触发写死为 `price_cap ≥ npc_anchor × 1.10` 流标或报价 `> npc_anchor × 1.50`，执行前调用 `plan_feasible_build()` 并由国库 **100% 预付 BOM 或直供实物**，取消永久降分红的可刷奖励；③ `Receivership` 增加第三分支「资产/闲置厂房有序清算 + 欠薪按比例裁员」；④ 备料款购入物料在 `AssetRegistry` 挂 `lien: Some(ContractId)`，超期 30 天自动 `Defaulted` 并移交留置物料与退回托管余额（§3.2） |
| **CL-B4** | `Codex B3` | `Escrow(ContractId)` 混用军购、履约保证金与安保备付金；缺少多艘订单部分交付、返工、违约与破产清算状态机（`ship_company.rs:1453–1460` 当前禁止同合同排产第二艘） | **Accepted & Fixed** | 拆为 `ContractId → DeliveryLotId → MilestoneId`；托管拆设独立子账 `Advance` / `Progress` / `Retention` / `PerformanceBond` / `SecurityReserve`；每笔预留严格一次性结算或撤销，终态余额必归零；解除同合同单艘排产限制（§3.2, §3.3） |
| **CL-B5** | `Party A B2`, `Claude B3`, `Codex M1` | `(N=30, K=7)` 几何不可行；弱 Gabriel `≥0` 在共圆矩形下产生交叉对角线；随机置换跨 hop 权重方差 ±33%；`data/systems.json` 实测 `home-belt` 仅 1 跳且无 ≥3 跳争夺星，不能作合格回退 | **Accepted & Fixed** | ① 强制可行性表 `K_max(N)`：`30→3, 48→4, 72→6, 100→7, 128→7`；② Gabriel 改**严格空闭圆 `>0`** + 最终线段相交断言；③ 首都要求度 `2..=3`、互不相交 `|H_i| ∈ [5, 7]`；④ 改为**按 hop 环构造式子多重集投放**；⑤ 预生成按 `(N,K)` 分类且通过同一校验器的回退模板；⑥ 门禁新增 `fallback_rate ≤ 0.1%`、`p95(attempts) ≤ 8`（§3.1） |
| **CL-B6** | `Claude B4`, `Codex B4` | 墙钟事件（断线 AI 接管、暂停超时、危机超时）未入 `cmd_log` 导致重放分叉；全局 `expected_rev` 在 3x 流速下高频拒单；`seed` 进投影导致客户端可预测密封标；`mlua`/`rusqlite` 阻塞 Tokio runtime | **Accepted & Fixed** | ① 墙钟事件一律转 `Seat::System` 命令带 `server_seq` 与 `target_day` 持久化入 `cmd_log`；② 区分 `Accepted` 与 `Applied/Rejected`，快照与 `last_applied_seq` 同 SQLite 事务提交；③ 拆分公开 `map_seed` 与私密 `rng_secret`（不入投影）；④ `expected_rev` 改为聚合级版本（`ContractId`/`FleetId`）；⑤ `RoomActor` 跑独立 OS 线程 + 专用存储写线程；⑥ Lua 禁用 `pairs`/`math.random`/`os.*` 并由 Rust 稳定排序（§2.2, §3.6） |
| **CL-B7** | `Codex B5`, `Party A §4.1`, `Claude §4` | 交舰才冻结浮点为时已晚（`ship_design.rs:385` `.ln()` 与 `455–505` 验收在开工前）；`engine.rs:726`/`ship_company.rs:1528` 用 `Uuid::new_v4()`；`milli.rs:91` 经 `f64` 反序列化 `Milli` | **Accepted & Fixed** | ① 在 `SaveBlueprint` 时用 `libm` / 确定性定点对数表计算并立即量化冻结 `FrozenBlueprintSpecs`（全部整数 `Milli`）；② 所有权威 ID 改为存档内单调自增序列 `next_seq`；③ 存档内 `Milli` 持久化为原始 `i64` 整数，WS 传十进制字符串；④ 存档头绑定 `rules_hash`、`gen_version` 与 `schema_version`（§2.2, §3.4） |
| **CL-B8** | `Codex B6` | `sc-server/main.rs:34–64` 旧 `/api/{method}` 路由直通 `AppService.dispatch`（含 `saves.load` 全量状态与 `game.act` 写入），绕过 `RoomActor` 与角色投影 | **Accepted & Fixed** | HTTP 接口改为显式白名单（`system.info` / `rules.catalog` / `room.create` / `room.join` / `room.list` / `saves.list_classic`）；凡绑定房间的 `WorldV2` 存档仅能由对应 `RoomActor` 读写；`ScheduleTask` 创建与执行时双重鉴权；Tauri 本地会话统一经 `LocalRoomActor`（§2.2） |
| **CL-B9** | `Claude B5`, `Codex M4`, `Party A M2` | 人口状态机 `NavalReserve` 缺少回到 `CivilianPop` 的复员路径，且缺少 `HomeworldState.population` 与舰员数的单位换算，领主可一次性抽干工人触发死亡螺旋 | **Accepted & Fixed** | 新增 `Demobilize`（30 天全额回流 `CivilianPop`）；定义 `PERSONS_PER_POP = 1`（显式整数人头基准）；每月征兵上限 `150bp × 适龄民口`；冻结最低生存岗位（粮/电），并在 `Charter` 中增加双边 `reserved_labor_bp`（军工船坞豁免配额）（§3.4） |
| **CL-B10** | `Party A B3`, `Claude M8`, `Codex §3` | Phase 0 同时重构 7000+ 行既有 `sc-core`、全量 `f64→Milli` 与星图，单阶段爆炸半径过高且回归无法归因 | **Accepted & Fixed** | 拆为渐进绞杀路径：**Phase 0A** 落地交易内核 + 确定性基础 + 影子双写对账（先切领主↔公司边界与 NPC `0.35×` 漏洞修复）+ 旧 HTTP 封口；**Phase 0B** 独立落地纯整数 `galaxy_gen` 模块与 10,000 种子压测套件；保留旧单人档为只读 Classic 模式，新双人局直建 `WorldV2`（§6） |

### 1.2 MAJOR 与关键 MINOR 缺陷闭环（19/19 全部关闭）

| 编号 | 来源 | 缺陷摘要 | 裁决 | 最终硬化方案 |
|---|---|---|---|---|
| **CL-M1** | `Claude M1`, `Codex M6` | 月度 Lua AI 无法响应月中 7 天窗口的军购 `Rfq` 与即时断线接管 | **Accepted & Fixed** | 保留月度 1 日 Lua 战略预算，新增纯 Rust 日级战术反应器 `react_daily(view, trigger)` 处理投标、紧急补给、撤退与断线接管（§3.6） |
| **CL-M2** | `Claude M2`, `Codex §4` | `AssetRegistry` 缺少 `LocationId` 维度，且 `ship_company.rs:1515` `auto_procure` 绕过实体库存导致封锁传导无法实现 | **Accepted & Fixed** | 键升级为 `(OwnerId, LocationId, ItemKey)`（含 `process_id`、`InTransit`、`lien`）；`auto_procure` 必须按可达友方航道扣减真实市场/NPC 库存，封锁星系无法凭空补采（§2.2, §3.3） |
| **CL-M3** | `Party A M1`, `Claude M4`, `Codex M2/M3` | 特许权 70/30 线性解锁后期无护矿激励；`Q_actual` 漏效率因子；当月市场价征税循环依赖；`Offtake` 存在无风险转卖套利；矿竭被当违约没收保证金；份额上限 60% 与门禁 70% 矛盾 | **Accepted & Fixed** | ① 首版**只做 `Extraction`（开采权）**，将 `Offtake` 延后至 Phase 3；② 产能公式修订为 `Q = min(V_remain, η·K, L/e_L, E/e_E) · stability · security`；③ 矿税按**上月收盘基准价**计提解除循环依赖；④ 竞标含 `committed_output` 兼作没收线；⑤ 采用「低首付 `~25% NPV` + 高持续矿税 `15–35%` + 封锁租期顺延 + 期末一次性解锁的 `SecurityReserve`（赔付按日累计且以可验证停产毛利为上限）」；⑥ 矿竭自动正常终止退保证金；⑦ 份额上限 60%（单矿例外），门禁统一为 `20%–60%`（§3.3） |
| **CL-M4** | `Party A M3`, `Claude M6`, `Codex M5` | `command_cap` 按单舰队计算可拆 10 队绕过；`top-W(s)` 挤掉护屏小舰；6 次 `floor` 低估小舰；二元 `0/1` 可靠度抽签方差过大；40% 断补下限允许零燃料无限打；撤退瞬移无视封锁 | **Accepted & Fixed** | ① `W(s)` 与 `command_cap` 按**星系交战阵营总和**统一计算；② 废除硬截断，改为「护屏翼 + 主力线」平滑交战密度系数 $\phi$，护屏仅统计在场有效小舰；③ 全式用 `i128` 累乘后单次定舍入除法；④ 可靠度改连续效能 + 日级零件磨损；⑤ 零燃料/零弹药禁主动交战与追击，脱离按友方航道逐跳撤退；⑥ 混编胜率门禁按**等 `trade` 成本、等人口、等后勤**配对归一（§3.4） |
| **CL-M5** | `Party A M4`, `Claude M5`, `Codex M6` | 90 秒强制暂停租约打断公司画蓝图；`min(want)` 可被软卡低速；暂停时按游戏月补充租约不自洽；`Lord < Corp` 固定先手在同日抢资源时恒偏领主 | **Accepted & Fixed** | ① 蓝图设计院改为**本地异步草稿沙盒**（不暂停也能画）；② 默认熟人局为 `CoopFlexible`（不限暂停、带轻提示），可选 `TimedLease`（墙钟补充暂停预算 + 慢速配额 + 不可反复刷新的 60s 断线宽限 + 双人离线自动冻结）；③ 同日同资源竞争改为按 `hash(rng_secret, day)` 每日轮换先手（§3.6） |
| **CL-M6** | `Claude M7` | 税征在利润而非合同价，“不追溯已签合同价格”形同虚设 | **Accepted & Fixed** | 军购合同记录 `tax_bp_at_award`，交付归集该合同毛利按签约税率计税，实现真正的跨期税率可预期（§3.2） |
| **CL-M7** | `Codex §4` | 领主侧大战略玩法（政治、外交、殖民成本、占领转换、共同失败条件）欠定义 | **Accepted & Fixed** | 在 §3.5 补齐领主完整可执行规则链：殖民四阶段与成本、行政容量与治理、双边四态外交（和平/停战/通商/战争）、星系占领与星堡控制转移、以及明确的双人共同失败条件与各自评分维度（§3.5） |
| **CL-M8** | `Codex §4` (`engine.rs:1477`), `Claude m1..m5`, `Codex m1..m2` | 现有 `refresh()` 在交舰日触发 Lua 破坏“每日 0 Lua”；WS `?token=` 进日志；`Patch` 缺 `base_rev`；`Cargo.toml` 缺 `axum/ws`；release `assert!` 会杀房；星图规模 `100` vs `128` 不一致；门禁恒真 | **Accepted & Fixed** | ① 月初缓存 `ScriptModifiers` 快照，日级 `refresh()` 严禁调 Lua（以真实调用计数 `== 0` 验收）；② WS 改首帧 `Hello{token}` + `Origin` 校验，Patch 带 `(base_rev, to_rev)` 与模块脏位（Dirty Sections）；③ `Cargo.toml` 开启 `axum` `ws` feature；④ 线上守恒违例改「冻结房间 + 落盘审计 + 回滚上月快照」而非 panic；⑤ 统一星图规模档位 `{30, 48, 72, 100, 128}`；⑥ 失步门禁改 `reconnected_snapshot_hash == client_patch_hash`，泄漏门禁改非干涉属性测试（§2.2, §3.6, §6） |
| **CL-M9** | `Party A §3`, `Claude §3`, `Codex §3` | 过度设计裁剪（三档垄断、动态国有股、多星图形态、Brandes、`Offtake`、超编增益、防御同盟、旧档全量迁移） | **Accepted as Scope Boundary** | 全部按三方共识裁剪或后移至 Phase 3：Phase 1–2 聚焦单一「匹配权」垄断、单一 `profit_share_bp`、`Extraction` 矿权、2 级战舰（护卫+巡洋）先跑通再扩 4 级、钳制配员 `x ≤ 1.0`、单形态星图（Tarjan + 门户校验）、双边四态外交、旧单人档保持 Classic 隔离（§3, §6） |

---

## 2. 硬化后的整体架构与模块契约

### 2.1 系统分层与单写者权威拓扑

```text
  web/ (零构建原生 HTML/CSS/ES Modules: lobby / lord / corp + 本地异步蓝图草稿沙盒)
    ├── HTTP POST /api/{whitelisted_lobby_method}   (仅大厅白名单，彻底封堵旧直写路径)
    └── WebSocket /ws/rooms/{id}                    (首帧 Hello{token} + Origin 鉴权)
                      │
                      ▼
  sc-server (Axum 0.8 [features=["ws"]] + Tokio Async I/O)
    ├── RoomRegistry (房间创建/加入、会话令牌、Seat 绑定)
    └── RoomHandle ── mpsc channel ──► RoomActor (独立 OS 线程，避免 mlua/rusqlite 阻塞 Tokio)
                                         ├── ClockController (CoopFlexible / TimedLease)
                                         ├── CommandSequencer (server_seq + 幂等 nonce + 墙钟转 System 命令)
                                         ├── ProjectionEngine (先 SeatView 投影，再按 Dirty Section 生成 Patch)
                                         └── WriterChannel ──► Dedicated SQLite WAL Writer Thread
                      │
                      ▼
  sc-core (纯 Rust 确定性仿真内核；所有权威金额/库存/战斗/星图 100% 整数 Milli/i64/i128)
    ├── WorldV2 { schema_version, rules_hash, gen_version, map_seed, rng_secret, next_seq }
    │     ├── clock: SimClock { day, month, year }
    │     ├── galaxy: GalaxyState (程序化星图: SystemNode / Hyperlane / Planet / Deposit / Starbase)
    │     ├── sector: SharedSector (市场价格、贸易门、8类 NPC 生态、活跃战斗、cached_monthly_mods)
    │     ├── polities: BTreeMap<PolityId, PolityState>   (玩家领主与 AI 国家同构)
    │     ├── corps: BTreeMap<CorpId, CorpState>          (玩家公司 + 简化 AI 巨企槽)
    │     ├── contracts: ContractBook (Charter / Procurement[Lot/Milestone] / Concession)
    │     ├── ledger: Ledger (闭合复式账本 + Escrow 子账 + External 白名单 SFC 审计)
    │     └── assets: AssetRegistry ((OwnerId, LocationId, ItemKey) 库存含 lien + ShipInstance 唯一持权)
    ├── Daily Loop (纯 Rust, 硬断言 Lua 调用次数 == 0):
    │     排序命令批 → 日级 AI 反应器 → 工厂/船坞/训练/复员 → 舰队航行与封锁 → 后勤补给
    │     → 日初快照同步自动战斗 → 星系占领与补给线刷新 → DemandLedger 日累计 → day += 1
    └── Monthly Boundary (每月 1 日):
          Lua 规则刷新并缓存 → 矿权与官营产出 → 市场与贸易门出清 → 矿税/利润/AMT/分红/托管
          → 殖民治理/人口自然增长/R&D → Lua 战略 AI → SFC 守恒审计 → 原子快照(state + last_applied_seq)
```

### 2.2 关键安全、权限与存储契约
1. **单写者与旧 HTTP 旁路封口**：
   - `sc-server` 的 HTTP 路由**仅放行显式白名单**：`system.info`、`rules.catalog`、`room.create`、`room.join`、`room.list`、`saves.list_classic`、`classic.act`（仅允许打开未绑定房间的旧 v1 单人档）。
   - 凡 `WorldV2` 房间存档，所有状态变更唯一入口为 `RoomActor`；Tauri 2 本地桌面端使用同套 `LocalRoomActor` + `SeatController`，无第二条写入路径。
2. **命令信封、聚合锁与持久化恢复**：
   ```rust
   pub struct CommandEnvelope {
       pub room_id: RoomId,
       pub seat: Seat,                       // 服务端按连接令牌强制覆写，忽略客户端自报
       pub nonce: u64,                       // (room_id, seat, nonce) 幂等去重
       pub target_day: Option<u64>,          // 迟到策略：<= current_day 按下一日界执行或返回 Stale
       pub entity_rev: Option<(EntityId, u32)>, // 聚合级乐观锁（ContractId / FleetId），不用全局 world_rev
       pub cmd: SeatCommand,
   }
   ```
   - `RoomActor` 为每条命令分配单调 `server_seq`，并将 `(server_seq, day, seat, nonce, status: Applied|Rejected, resolved_cmd)`（含墙钟触发的 `Seat::System` 控制权移交/超时裁决）与月快照的 `last_applied_seq` 在同一 SQLite 事务内原子提交。
   - **故障自保**：月结或日结 SFC 守恒检查失败时，**禁止 `panic!` 杀进程**；改为冻结当前房间、将违规交易流水与双快照写入审计目录，并允许房主一键回滚到上一个已验证的月度快照。
3. **零泄漏视图投影与增量协议**：
   - `rng_secret` 仅存服务端与 SQLite，绝不进入 `SeatView`。
   - 每次同步严格遵循 `view_next = project_view(&world, seat)` → `dirty_sections = diff_sections(&view_prev, &view_next)`，发送 `Patch { base_rev, to_rev, day, sections, events }`；若客户端 `local_rev != base_rev`，客户端请求全量 `Snapshot { rev, day, view, view_hash }`。
   - 所有跨线 `Milli(i64)` 金额与 ID 超过 `2^53` 安全范围时按十进制字符串编码传输，杜绝浏览器 JS 浮点截断。
   - 前端 `web/` 保持零构建原生 JS，每个主模块（`clock` / `galaxy` / `colonies` / `fleets` / `contracts` / `factory` / `ledger`）按 `dirty_sections` 整块重渲染，避免脆弱的手写细粒度 DOM patch。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 确定性程序化星图生成与资源均衡（`galaxy_gen.rs`）

1. **纯整数确定性与版本化**：
   - 使用固定版本 `gen_version = 1` 的 `xoshiro256**`（由 `SplitMix64(fnv1a64(map_seed || stage_tag))` 派生各阶段子流）；
   - 坐标为 `i32`（`[0, 12000] × [0, 8000]`），所有距离、点积、叉积用 `i64` 整数计算，零浮点、零 `HashMap` 遍历。
2. **硬可行性边界表（生成前校验，非法直接拒绝）**：

| 星图规模 $N$ | 允许帝国总数 $K_{\max}(N)$（含玩家） | 最小首都间距（跳） | 出生区 $H_i$ 节点数范围 |
|---:|---:|---:|---:|
| `30`（迷你/教学） | `2..=3` | `≥ 4` | `5..=6` |
| `48`（标准双人推荐） | `3..=4` | `≥ 5` | `5..=7` |
| `72`（中型星区） | `4..=6` | `≥ 5` | `5..=7` |
| `100 / 128`（大型/压测） | `5..=7` | `≥ 5` | `5..=7` |

3. **五步构造算法（公平性由构造保证，非盲抽重试）**：
   - **Step 1 恒星布点**：网格 Bridson 泊松盘采样生成 $N$ 个 `i32` 节点，首版聚焦标准星盘分布（旋臂/环带形态延后至 Phase 3），确保任意两星最小距离 $r_{\min}$。
   - **Step 2 严格平面航道（Strict Gabriel + Kruskal MST）**：
     - 边 $(u,v)$ 入候选集当且仅当对任意 $w \notin \{u,v\}$ 满足**严格不等式** $(w-u)\cdot(w-v) > 0$（彻底消除共圆矩形双对角线交叉，且严格 Gabriel 图在一般位置下仍包含欧氏 MST；若某子图因退化不连通则用整数叉积无交测试补连最短边）；
     - Kruskal 求 `MST`（确定性键 `(dist_sq, min_id, max_id)`），再按距离升序加入非 MST 的严格 Gabriel 边直至平均度 `2.5–2.8`，末尾执行全边集整数线段相交断言（`intersections == 0`）。
   - **Step 3 规整出生点与咽喉剪枝**：
     - 仅从满足 `deg(s) ∈ [2, 3]` 且 2 跳球规模 `|H(s)| ∈ [5, 7]` 的星系中执行最远点采样选出 $K$ 个首都，强制两两跳数达标且各 $H_i$ **严格互不相交**（$H_i \cap H_j = \emptyset$）；
     - 多源 BFS 划分势力区 `region[s]`，对每对相邻区域将跨区非 MST 边剪至 `1..=2` 条最短桥；
     - 运行 **Tarjan 割点/桥检测**：禁止存在“移除单条桥即孤立某首都整个 $H_i$”的畸形地形，并要求每个出生区对外门户节点在 `1..=3` 个。
   - **Step 4 按环分层构造式资源均衡**：
     - 在每个 $H_i$ 内按跳数分层投放**完全相同的基准矿床子多重集**（带 `±3%` 整数微扰）：
       - **Hop 0（首都星系）**：标准宜居母星 + 固定基础矿/能/粮矿床；
       - **Hop 1（2–3 星）**：锁定 1 颗宜居殖民星 + 固定 Hop-1 基础矿床集；
       - **Hop 2（2–4 星）**：锁定 1 颗宜居殖民星 + 固定 Hop-2 基础矿床集。
     - 定义按跳数衰减的起始资源分 $R_{i,r} = \sum_{s \in H_i} w_{\text{hop}(i,s)} \cdot Y_{s,r},\ w=(100, 75, 50)$，执行**双重硬断言**：
       - 每种基础资源 $r \in \{\text{minerals}, \text{energy}, \text{food}\}$ 均满足 $|R_{i,r}/\bar{R}_r - 1| \le 8\%$（禁止高价稀矿掩盖基础能源短缺）；
       - 综合资源估值 Gini $\le 0.03$，且每国 2 跳内恰好拥有 `2` 颗可殖民宜居星。
   - **Step 5 中立争夺带投放与预验证回退**：
     - 在距离所有首都 $\ge 3$ 跳且距最近两国跳数差 $\le 1$ 的咽喉/缓冲节点投放 `2.0x–2.8x` 高品位富矿带与稀有战略矿，每对相邻帝国至少 1 处；
     - 若某次尝试失败则换子流重试（上限 64 次）；预生成按 `(N,K)` 分类且**通过同一校验器**的确定性回退模板（不再拿 `data/systems.json` 充数），并输出 `MapGenReport { gen_version, map_seed, map_hash, attempts, used_fallback, gini, max_per_res_spread }`。

### 3.2 闭合 SFC 复式账本、帝国宪章与军购托管（`ledger.rs`, `charter.rs`, `procurement.rs`）

1. **严格 SFC 闭合账本（修复原代码 `0.35×` 印钞漏洞）**：
   ```rust
   pub enum AccountId {
       Polity(PolityId),
       Corp(CorpId),
       NpcEco(CompanyId),
       Households(PolityId),                // 纯透明工资/民用消费/个税过账户（不做隐式宏调）
       LocalAdmin(PlanetId),                // 直辖/流官行星地方行政开销过账户（转付 Households）
       NobleHouse(HouseId),                 // 世袭贵族家族独立金库（非负，支持真实采购与基建投资）
       GovernorEstate(CharId),              // 总督私人遗产/截留账户（卸任/死亡须清零关户，不与职位绑定）
       Escrow(ContractId, EscrowSubAccount),// Advance | Progress | Retention | PerformanceBond | SecurityReserve
       External,                            // 严受 TxKind 白名单约束的外部对冲户
   }

   pub enum ExternalTxKind {
       Genesis,     // 仅开局期初注资
       TradeGate,   // 跨星区贸易门双向泄压买卖
       WarBond,     // 国家发行战争债券（受 war_bond_cap 硬顶）
       BondService, // 战争债券还本付息销毁
   }
   ```
   - **三大硬不变量**：
     - **I1（零和）**：每笔 `Transaction` 内借贷严格平衡，$\sum_{\text{All}} B_a \equiv 0$（`i128` 运算）；
     - **I2（SFC 外部白名单）**：涉及 `AccountId::External` 的交易必须携带 `ExternalTxKind`，月结输出 `ExternalFlowReport` 并校验 $\Delta M_{\text{internal}} \equiv \text{NetExternalFlow}$，同步彻底修复 `ship_company.rs:2569` 的 `0.35×` 截断印钞；
     - `I3（非负与实物地点守恒）`：除 `External` 外所有余额 $\ge 0$；`AssetRegistry` 以 `(OwnerId, LocationId, ItemKey)`（含 `process_id`、`InTransit`、`lien: Option<ContractId>`）为唯一权威库存源；
     - `I4（账户关户零余额与无魔术创生）`：任何 `GovernorEstate` / `Escrow` 关闭前余额必须归零（遗留余额按遗产税/返还规则结清）；治理效率损失与总督贪腐绝不凭空销毁或印制货币，且贵族基建与叛军舰队必须经真实 `Ledger` 付款与 `AssetRegistry` 交付。

2. **简洁硬核的「帝国宪章（Imperial Charter）」与反避税分配公式**：
   - 首版删繁就简，保留 **4 个真正拉得动博弈的核心参数**：
     - `corp_tax_bp`（企业税率 `500..=4500 bp`，领主可单方调整但限每 90 天 `±500 bp`、提前 60 天公示）；
     - `profit_share_bp`（合并原 `state_equity × dividend` 为单一国有利润分成率，初值 `1500 bp`，合法范围 `1000..=4500 bp`，须双边协商或通过救助换股调整）；
     - `audit_right: bool`（控制领主是否可透视公司 `BuildCostBreakdown` 成本底牌，并决定公司能否向领主正式举报贪腐总督）；
     - `reserved_labor_bp`（领主征兵与贵族征发私兵时必须为公司船坞与核心产线保留的免征民工配额）；
     - `arms_export: bool`（是否允许公司向国内世袭贵族出售军规/武装舰船，违禁私售被审计查获按宪章罚没）。
   - **月度计税与反归零公式（每月 1 日结算）**：
     - `RdExpense` 当月税前抵扣封顶 `30% × GrossProfit`（超额部分计入 `rd_carryforward` 在未来 12 个月结转抵扣）；厂房/船坞扩建 `Capex` 资本化按 24 个月线性折旧，禁止月末突击花钱把税清零；
     - **利润税 + 最低替代税（AMT）**：按合同归集交付毛利，已签军购单锁定签约时税率 `tax_bp_at_award`（实现真正的不追溯）：
       $$T = \max\!\Big(\sum_c \lfloor \tau_c \cdot \max(\Pi_c, 0) \rfloor,\ \lfloor 200\text{ bp} \cdot \text{StateProcurementRevenue} \rfloor\Big)$$
     - **国有利润分成与应付挂账**：
       $$D_{\text{due}} = \lfloor \text{profit\_share\_bp} \cdot \max(\Pi - T, 0) \rfloor$$
       实际当月支付 $D_{\text{paid}} = \min(D_{\text{due}}, \max(0, C_{\text{corp}} - T - C_{\text{safe}}))$；未付差额 $D_{\text{due}} - D_{\text{paid}}$ 累入 **`DividendPayable`**——只要 `DividendPayable > 0`，自动锁定禁止公司竞拍新特许权与新立高额 R&D 课题，直至补清欠款！

3. **军购多艘分批托管与闭环双侧逃生阀（`procurement.rs`）**：
   - **三级层级结构**：`ContractId → DeliveryLotId（每艘/每批）→ MilestoneId`，解除旧代码“同合同禁止并排第二艘”的限制。
   - **报价与垄断匹配权**：首版统一采用 **「72 小时匹配权（Right of First Refusal）」**——领主发布 `Rfq`（含 `ContractRequirements` + `max_crew_req` + `qty` + `deadline_day` + `price_cap`）后，系统同步生成**可真实成交**的 NPC 通用船厂报价（限护卫舰/巡洋舰通用库存蓝图，含真实产能排期与库存约束）；玩家公司享有 72 小时优先报价/匹配窗口，过期或流标后领主可直接签给 NPC 船厂，彻底消除领主被卡死风险。
   - **20% / 30% / 50% 分批托管与留置权（`Lien`）**：
     - 签约锁全额进 `Escrow(cid, Advance/Progress/Retention)`；放行 20% 备料款后，公司以此购入的物料在 `AssetRegistry` 打上 `lien: Some(cid)`；龙骨总装达 50% 放 30% 进度款；每艘交付验收合格，原子执行「交船入领主星港 + 解除留置 + 释放该批 50% 尾款」。
     - 逾期每日扣该批尾款 `0.2%`（上限 `20%`）；超期 30 天自动转 `Defaulted`，托管余额退回国库，同时带 `lien` 的物料与未完工船壳按合同清算移交领主（领主可折价卖回市场或转包完成）。
   - **可验证闭环的双侧逃生阀**：
     - **领主战时征用令（`Requisition`）**：仅当处于战争态且满足硬触发条件（`price_cap ≥ npc_anchor × 1.10` 仍流标，或公司报价 `> npc_anchor × 1.50`）时可发动，冷却 180 天；发动前必须通过 **`plan_feasible_build()`** 校验，由**领主国库 100% 预付 BOM 现金或直供实物原料**入专属 `Escrow`，交付验收后向公司支付 `+8%` 加工费（取消可刷的永久降分红补偿）；若公司船坞确已满载/无物理产能，自动转为开启一笔受真实库存与排期约束的 NPC 紧急军购配额。
     - **公司破产托管（`Receivership`）**：连续 3 个月无力支付刚性工资与维护费时触发（绝非 Game Over），提供**严格可行的三选一清算闭环**：
       1. 领主国库注资救助（要求国库有钱），`profit_share_bp` 提升 `+800 bp`（封顶 `4500 bp`）；
       2. 领主免除欠税并暂停公司 12 个月优先匹配权；
       3. **默认兜底清算分支**（前两者均不选或国库无钱时自动执行）：按确定性顺序向市场/NPC 折价变现冗余库存与闲置产线；若仍不够发薪，按欠薪比例缩减工人与产能，企业降档存活而非状态机卡死。

### 3.3 星球资源开采特许经营权闭环（`concession.rs`）
（首版聚焦 `Extraction` 开采权，将易滋生无风险转卖套利的 `Offtake` 统购权延后至 Phase 3）

1. **官营 vs 特许权衡与五因子物理产能**：
   - 每个矿床 `DepositId` 唯一归属「官营」或「1 家持牌企业」：
     - **官营**：效率 $\eta_{\text{state}} = 0.78$，占用国家 `admin_cap`（超容导致全国行政维护费惩罚），产出入领主当地仓库；
     - **特许开采（`Extraction`）**：不占行政容量，持牌公司自投设备升级 `infra_level ∈ 1..=3`、当地雇工与购电，效率 $\eta_{\text{corp}} \in [1.00, 1.35]$。
   - **每月 1 日先算产出、按上月收盘价计税（零循环依赖）**：
     $$Q_{\text{actual}} = \min\!\left(V_{\text{remain}},\ \lfloor \eta \cdot K_{\text{infra}} \rfloor,\ \frac{L}{e_L},\ \frac{E}{e_E}\right) \cdot \text{stability} \cdot \text{security\_avg\_day}$$
     - 实际产出进入持牌方 `(holder, system_id, resource_id)` 仓库（受仓容与航道运力约束）；
     - 矿税按 `Q_actual × prev_month_closing_price × royalty_bp / 10000` 结算入国库；当剩余储量 $V_{\text{remain}} == 0$（自然矿竭）时，合同正常结清并退还 `PerformanceBond`。
2. **密封评分标、反囤积与持续护矿激励**：
   - 领主挂牌设定 `term_months`（默认 60 月）、`min_upfront`（建议锚定 `~25% NPV`）、`royalty_bp`（`1500..=3500 bp`）与 `PerformanceBond`；
   - 投标方（玩家公司 + 合格 NPC `mining_corp` / `energy_corp`）密封提交 `(upfront, committed_output)`，按 $\text{Score} = \text{upfront} + \text{PV}(\text{royalty} \cdot \text{committed\_output} \cdot p_{\text{prev}})$ 决出中标者（同分按稳定 ID 破平）；
   - **反囤积与反垄断**：不可二级转让；玩家公司对国内单一基础资源的**可运营特许产能份额上限为 `60%`**（全国该资源仅 1 处矿床时豁免）；非封锁/非矿竭状态下连续 3 个月产出 $< 80\% \cdot \text{committed\_output}$，领主可收回特许权并没收 `PerformanceBond`；
   - **持续护矿激励（彻底修复早期线性退光漏洞）**：
     - 高占比的持续 `royalty_bp` 使领主全周期 60 个月只要丢失矿星当月矿税立归零；
     - 封锁/占领期间按日累计停产天数，自动触发 **Force Majeure 租期顺延**；
     - `upfront` 中仅 15% 存入 `Escrow(cid, SecurityReserve)` 且**锁定至合同期满才一次性释放给领主**，封锁满 60 天后按日赔付 `min(剩余备付金, 可验证停产毛利损失)`，封锁超 180 天持牌方可无损解约并计扣领主招商信用。

### 3.4 兵员训练、上船配员、编组、后勤与同步自动战斗（`military/`）

1. **蓝图定点冻结与舰体演进**：
   - `SaveBlueprint` 时使用确定性 `libm` / 定点对数表计算齐奥尔科夫斯基 $\Delta v$ 与全套工程参数，立即量化为整数 `FrozenBlueprintSpecs`（含 `crew_nominal`、`crew_min = ceil(0.5 * crew_nominal)`、`supply_per_day`、`armor_penetration`），此后排产、验收与战斗**100% 纯整数零浮点**。
   - **船体分阶段演进**：Phase 1 先用 **2 级军舰**（小型高速 `hull_corvette` + 大型主力 `hull_cruiser`）+ 现有矿/货船快速验证配员、护屏与后勤；Phase 3 补齐 `hull_destroyer`、`hull_battleship` 与 `hull_colony`。
2. **闭环双向人口状态机（彻底消灭单向死亡螺旋）**：
   - 显式单位基准：`PERSONS_PER_POP = 1`（所有行星人口与舰员同口径整数），单星严格满足守恒：
     $$\text{TotalPop}_p = \text{CivilianPop}_p + \text{Recruit}_p + \text{Training}_p + \text{NavalReserve}_p + \text{AssignedOnShips}_p$$
   - 状态转移包含完整逆向边：`CivilianPop ↔ Recruit → Training(60天) → NavalReserve ↔ AssignedOnShips` 及 **`Demobilize`（`NavalReserve → CivilianPop`，30 天全额复员回流）**、战损 `AssignedOnShips → Casualty`（永久扣减 `TotalPop`）。
   - **防抽干硬护栏**：每月征兵上限 `150 bp × 适龄民口`；硬冻结星球最低生存岗位（粮/电保障）与 `Charter.reserved_labor_bp` 约定的公司核心船坞/产线工位，领主发起紧急动员时界面明确预览减产幅度。
   - **配员效率**：首版钳制配员比 $x = \text{crew\_assigned} / \text{crew\_nominal} \in [0.50, 1.00]$（超编增益留至 Phase 3）：$x < 0.50$ 硬禁出航；$0.50 \le x \le 1.00$ 时作战效率 $g(x) = x^2$（`Milli` 定点算）。
3. **战区级指挥容量、护屏、真后勤与日初同步自动战斗**：
   - **反分舰队拆分作弊**：星系交战宽度 $W(s)$ 与有效指挥容量 `theater_cmd_cap` 按**同星系己方全部参战舰只总和**计算，拆成 10 支小舰队无法绕过拥挤惩罚！
   - **平滑交战密度 + 护屏翼机制**：当阵营总指挥点 $C_{\text{total}} > W(s)$ 时，所有在场舰只统一乘以平滑拥挤系数 $\phi = \min\!\big(1,\ \frac{W(s) + 0.35(C_{\text{total}} - W(s))}{C_{\text{total}}}\big)$（既压制兰彻斯特平方律死球，又不把护屏小舰粗暴挤出战斗）；护屏比例仅统计当前在场未脱离的有效小型舰（要求 $C_{\text{small}} \ge 0.40 \cdot C_{\text{cap}}$，缺屏主力舰回避减半、承穿甲伤害 `+30%`）。
   - **日初快照纯整数同步交火**：每日取日初只读快照，单舰输出以 `i128` 累乘后**单次定舍入除法**（消除连续 `floor` 对小舰的系统压低），伤害余数按船累加，零先手顺序偏差：
     $$F_i = \text{RoundDiv}\!\left(\text{Fire}_i \cdot g(x_i) \cdot \text{Training}_i \cdot \text{Supply}_i \cdot \phi \cdot \text{RelEff}_i,\ \text{SCALE}^5\right)$$
     $$D_{i \to j} = F_i \cdot \frac{w_{ij}}{\sum_k w_{ik}} \cdot \text{Hit}(a_i, a_j) \cdot \frac{P_i}{\max(1,\ P_i + \text{Armor}_j)}$$
     - 可靠度采用确定性连续效能 $\text{RelEff}_i = \text{clamp}(0.70 + 0.30 \cdot \text{rel}_i / 100,\ 0.70, 1.00)$ 叠加与 `(100 - rel_i)` 正比的每日零件磨损率（告别 0/1 抽签毒点）。
   - **硬后勤与逐跳撤退**：每日经友方畅通航道扣减真实 `food`、`energy/fuel`、`parts`（全部校验 `AssetRegistry` 本地库存，无空手套白狼）；燃料归零禁主动进攻与追击，弹药/零件枯竭火力跌至 `15%` 仅剩自卫；单舰耐久 `< 35%` 或达舰队撤退阈值时，消耗真实剩余 $\Delta v$ 按友方航道**逐跳撤退**至最近星港（严禁无视封锁瞬移），回港触发真实合金/L2零件大修订单。

### 3.5 类 CK 领主分封治理（距离衰减 × 世袭贵族 × 流官总督）与大战略决策链

> 本节综合 **Party A / Claude (`claude-fable-5-2`) / Codex (`gpt-6.3-astra`)** 在 `ck_addendum/` 下的三方独立盲设计：采纳 Claude 的 **「统一税收瀑布 + 奥尔森预期视界 $H$（流寇 vs 坐寇）自愈反刷官公式 + 公司行贿/拒贿/举报三选一」**、Codex 的 **「家督传承 24–42 月时间尺度 + 零魔术刷兵的真实采购叛乱链 + `Account ≠ Office` 账户职位分离 + 3 月最后通牒阶梯」**，以及 Party A 的 **「近畿直辖 / 中环分封 / 远疆流官与矿权外包空间格局 + 反腐/削藩政治代价」**。

#### 3.5.1 三方融合的核心治理模型（纯定点 `Milli`/`bp`，每月 1 日 SFC 结算前纯 Rust 执行）
1. **距首都航道距离 $d$ 与统一税收瀑布（效率损失绝不销毁货币）**：
   - 设 $d \in [0, 8]$ 为帝国首都到目标星球的最短固定航道跳数（月初拓扑缓存，带 3 个月封锁迟滞防月度抖动；首都 $d=0$）。未征到的税额留在原纳税人账户，直辖行政维护费从 `Polity` 转付 `LocalAdmin(p) → Households(p)`，严格满足 `I1–I4`。
   - 对星球当月毛应征税额 $T_p$ 与规模因子 $S_p = \text{Pop}_p / P_0$，三种治理模式（`PlanetGovernance::{DirectRule, FeudalFief, AppointedGov, Vacancy, Revolt}`，每星唯一）沿同一瀑布结算：

| 治理模式 | 实征效率 $\eta$（bp，满额 `10000`） | 中央月行政维护成本 $C_{\text{admin}}$ | 代理人留存 / 截留 | 中央国库实收 $R$ | 长期投资意愿 |
|---|---|---|---|---|---|
| **直辖 (`DirectRule`)** | $\max(2500,\ 10000 - 900d - 100d^2)$ | $(12 + 3d^2)\cdot S_p$（首都为 0） | `0` | $\lfloor T_p \eta / 10000 \rfloor - C_{\text{admin}}$ | 仅靠中央自掏腰包 |
| **世袭贵族 (`FeudalFief`)** | `9000`（与 $d$ 无关，本地深耕） | `0`（由 `NobleHouse` 自付地方维护） | 家族法定留存 $(1-\text{due\_bp})\cdot C$ + 低忠抗税截留 $W$ | $\text{due\_bp}\cdot C - W$ | **极高**（跨代视界 $H=120$） |
| **流官总督 (`AppointedGov`)** | $\max(6800,\ 9500 - 300d)$ | $(6 + 1.2d)\cdot S_p + \text{salary}$ | 总督私囊截留 $S = \lfloor C \cdot s / 10000 \rfloor$ 入 `GovernorEstate` | $C - S - C_{\text{admin}}$ | **极低**（短期主义） |

   - **空间分工自然涌现**：近畿（$d \le 1$）直辖净收益最高；中远距富庶宜居星（$d = 2..4$）封给贵族长期养肥税基最优；极远战略要塞/矿星（$d \ge 4$）直辖大亏、封贵族又怕几代后带咽喉叛变，最适合派流官镇守或把矿区外包为 `Concession`！

2. **时间尺度破局：家督传承（24–42 月）与总督任期（24–36 月 / 提前死亡）**：
   - 采用**「资深家督交棒（退休/病逝）」**而非强行压缩人类寿命：贵族家族每次换代间隔由 `hash(rng_secret, HouseId, gen)` 确定性落在 `24–42` 个月（默认均值 `33` 月，房间可选慢节奏 `48–66` 月），总督标准任期 `24–36` 月（创建时预抽隐藏 `death_month` 防 SL 刷寿命）。
   - 这样在 **10 年（120 月）标准局与无头压测**中，每家贵族自然经历 **3–4 代家督更替**、每颗总督星经历 **3–5 任总督轮换**，玩家清晰体验“换代即变天”的 CK 政治周期。

3. **世袭贵族：长期真实再投资 vs 代际忠诚滑坡与真枪实弹叛乱**：
   - **代际忠诚与阶跃衰减**：初代家督受封时 `loyalty_bp = 9200`；每次继承 `gen += 1`，目标均衡忠诚随世代阶梯下跌，且继承瞬间立刻执行 `loyalty = min(loyalty, L_target)` 让玩家直观感知“换代离心”：
     $$L_{\text{target}}(g, d) = \text{clamp}\!\Big(\lfloor 9200 \cdot 0.78^g \rfloor - 200\min(d,6) - \max(0,\ \text{due\_bp}-4000)/2 + \text{Honors},\ 1000,\ 9500\Big)$$
     （基线：初代 `9200` → 第 2 代 `7176` → 第 3 代 `5597` → 第 4 代 `4366` → 第 5 代 `3405`）。`Appease`（赐金怀柔，真金白银 `Polity → NobleHouse`）每次效果按 `>> appease_count` 递减，不可靠无限撒钱永保忠诚。
   - **真实再投资（严禁无中生有）**：家族保留 3 个月储备 $K$ 后，每月盈余的 `25%` 转化为投资预算 $I$（上限 `2H`）：
     - `loyalty >= 4500` 时，`80%` 通过现有市场/玩家公司下达真实民用基建与运输船订单（交付后真实提升星球产出上限与人口承载，`K_p` 在 120 月内可领先同条件总督星 `15%–35%`），`20%` 维护地方卫队；
     - `loyalty < 4500` 时**投资比例反转**（`80%` 转为扩军买船，成为领主与公司肉眼可见的叛乱预警！），同时触发抗税 $W = A \cdot \text{clamp}((5500 - L)/5000,\ 0,\ 0.90)$。
   - **四阶叛乱状态机与防全图崩盘阻尼**：
     `Loyal (L≥5500) → Restive (3500≤L<5500, 抗税且拒绝征兵) → Defiant (L<3500, 停缴并接触公司) → Ultimatum (持续6月且真实可用武力 ≥ 当地中央驻军 80% → 3个月最后通牒倒计时) → Revolt`
     - **零魔术刷兵**：叛军只能动用该 `NobleHouse` 真实买下的舰船与真实占用的本地人口（受 `reserved_labor_bp` 约束），绝不凭空生成百万舰队；
     - **全图防级联护栏**：全局 `revolt_cooldown = 18` 月、同时叛乱家族数 $\le \lceil \text{houses}/4 \rceil$、领主平叛胜出使其他贵族获得 `+800 bp` 威慑忠诚；24 个月未平定则叛地正式独立为新的同构 AI 政权。

4. **流官总督：当代高忠 + 奥尔森视界 $H$ 贪腐公式（天然自愈“秒换刷廉洁”）**：
   - 总督政治忠诚恒高（`8800–9400 bp`），无世袭权与私兵权，绝不发动割据叛乱；死亡或任期满进入 `Vacancy`（30 天看守缓冲期，到期未重派才跌回高成本直辖或按开关自动续派）。
   - **奥尔森流寇/坐寇统一贪腐截留率 $s$（bp）**：
     $$H = \min\big(\text{term\_end} - \text{now},\ \text{EMA}(\text{该领主历任总督实际在任月数})\big)$$
     $$s = \text{clamp}\!\left(\text{greed\_bp} + 250\min(d,6) + 80 \cdot \text{tenure\_months} + \left\lfloor \frac{3000 \cdot H_0}{H + H_0} \right\rfloor - \text{audit\_deterrence},\ 500,\ 5500\right), \quad H_0 = 24$$
     - **核心防刷自愈机理**：一旦领主频繁无故换官刷低 `greed_bp`，领主的 `EMA(实际在任月数)` 骤降导致 $H \to 0$，新总督一上任就狂拉 `grab(H)` 拼命捞钱，且伴随固定候选池（每 6 月刷新）与 6 个月交接效率惩罚 `-1000 bp`，彻底根治“秒换刷属性”！
   - **严格负 ROI 反养猪抄家闭环**：
     - `GovernorEstate` 每月将 `5%` 余额作为奢靡消费回流 `Households`（真实进经济而非消失）；
     - 领主需付费发动 `Audit` 积累有效证据 `U_proven`（或收到玩家公司举报直接获大额证据），达标后发动 `Purge` 仅能追缴 $X = \min(B_{\text{estate}}, \lfloor 0.65 \cdot U_{\text{proven}} \rfloor)$ 回国库，余款与正常卸任/死亡后的遗产按遗产税清账转入 `Households` 并关户（满足 `I4`）。因为 `追缴 ≤ 0.65 × 未消费截留 < 原始毛税损失` 且已扣除审计费与交接损耗，“养肥再抄”的净 ROI 经属性测试严格 `< 0`。

5. **CK 治理与玩家公司（Player B）的深度双人博弈耦合**：
   - **总督回扣三选一（`KickbackReply { Pay | Refuse | Report }`）**：贪腐总督在公司持有 `Extraction` 特许权的星球上，不仅从地方应得矿税截留回扣，还会向玩家公司发出额外灰色寻租要求：
     - `Pay`（暗中行贿合谋）：公司向 `GovernorEstate` 付贿金换取 `royalty_evasion_bp`（逃避领主部分矿税！领主审计查获将连带处罚）；
     - `Refuse`（拒贿硬刚）：总督刁难使本地矿床开工率 `-1500 bp`；
     - `Report`（向领主举报）：向领主注入高额 `U_proven` 审计证据，帮领主零暴政合法抄家换清官！
   - **贵族长期订单与灰色军贸（`HouseDeal`）**：忠诚贵族的 `80%` 再投资持续生成玩家公司可承接的真实民船/基建商业订单；当多代贵族转入 `Defiant` 时会高溢价私联公司求购武装护航舰——若 `Charter.arms_export == false`，公司面临“赚高额黑金 vs 怕养大叛军拖垮领主和自己矿区”的真实戏剧性抉择！
   - **平叛加急军购**：贵族进入 `Ultimatum`/`Revolt` 直接驱动领主向公司发布高机动平叛急单，公司是否让利保供直接决定平叛时间与矿星封锁时长。
   - **共享劳动力**：贵族征兵与本地基建均严守星球统一人口占用表，绝不可绕过 `Charter.reserved_labor_bp`。

#### 3.5.2 领主宏观大战略决策链与共享失败条件
1. **疆域与殖民四阶段**：`Unexplored`（勘探）→ `Claimed`（建前哨星堡）→ `Colony`（投送殖民物资与初始人口，12 月建城）→ `Operational`（选择 `DirectRule` / `FeudalFief` / `AppointedGov` 并开放矿床发包）。
2. **星球内政与政治预算**：复用 `calculate_society`，领主每月统筹四大互斥预算池：**军事薪饷与后勤**、**军工采购与补贴**、**直辖/反腐/怀柔与殖民行政**、**外交经费**。
3. **双边四态外交（全宇宙同构 AI 帝国）**：`Peace` / `Truce(36月)` / `TradePact` / `War`；AI 领主与 AI 敌国完全复用同一套 CK 分封、距离衰减、总督贪腐与贵族叛乱规则（玩家甚至可以趁 AI 敌国发生第 4 代大贵族叛乱时出兵偷家！）。
4. **星系占领与战果转化**：清空敌舰与星堡即占领并切换航道控制权；和谈割让触发有效特许权残值清算。
5. **共享失败条件与独立终局评价**：
   - **共同失败（双人共输）**：帝国首都被敌占连续 6 个月、或国家触发主权破产（国库为 0 + 战争债券触顶 + 连续 6 个月赤字无清偿方案）；
   - **独立评价**：领主看「疆域星系数 + 民生与封臣稳定 + 国库健康 + 战功」，公司看「净资产 + 科技专利 + 舰队市占率 + 累计利润」。

### 3.6 双频时钟、日级 AI 反应器与联机同步
- **零 Lua 日循环硬守恒**：月结 1 日由 Lua 刷新并缓存 `cached_monthly_mods: ScriptModifiers`；日级 `Advance` 与交舰 `refresh()` 仅读取缓存，**CI 硬断言每日 Lua 调用次数 `== 0`**。
- **双频 AI 搭档（无缝响应 7 天标书与断线接管）**：
  - **月度战略规划（Lua `scripts/ai/{lord,corp,polity}_ai.lua`）**：决定预算配比、科技立项、扩产、殖民与宣战；所有传入 Lua 的表为有序数组，禁用 `pairs`/`math.random`，输出在 Rust 侧按稳定键排序；
  - **日级战术反应器（纯 Rust `react_daily(view, trigger)`）**：实时响应 `RfqOpened`（投标/匹配）、`ConcessionAuction`、`LowSupply`、`FleetUnderAttack`（撤退/增援）与断线接管。
- **人性化联机时钟与防偏置**：
  - 蓝图编辑器为**本地异步草稿沙盒**，公司可在游戏走表时从容设计并本地试算，定型后再提交；
  - 房间提供两档时钟模式：`CoopFlexible`（**默认熟人合作档**：不限暂停时长，支持轻提醒）与 `TimedLease`（墙钟补充的 90 秒暂停配额 + 慢速配额 + 不可反复刷新的 60 秒断线 AI 接管 + 双人离线自动冻结）；
  - 同日争抢共享人口或 NPC 现货时，按 `hash(rng_secret, day) % 2` 每日轮换 `Lord`/`Corp` 处理先后，消除固定先手偏置。

---

## 4. 保留的少数派异议（Preserved Minority Dissent）

1. **应急官营船坞 vs 可成交 NPC 报价锚 + 预付征用令**：
   - *Codex 异议*：若 NPC 船厂自身库存枯竭或处于孤立封锁，领主在公司彻底罢工时仍可能需要低效（1.8× 成本）的「应急官营船坞」作为物理兜底。
   - *v2 裁决*：为避免在领主侧复制第二套造船队列与 UI，首版采用「可成交 NPC 船厂 + 100% 预付 `Requisition` + NPC 应急储备配额」；若 Phase 1 真人对抗测试中仍发现极端封锁下领主无船可买，则在 Phase 2 启用最小化的「星堡应急造基础护卫舰」逃生阀。
2. **程序化星图进入主流程的时机**：
   - *Claude & Codex 异议*：建议将程序化星图推迟到 Phase 2，Phase 1 先用静态图以隔离经济与联机回归。
   - *v2 裁决*：鉴于用户明确要求**开局即像《群星》一样自动生成均衡星图**，折中方案为：**Phase 0B 将 `galaxy_gen` 作为完全独立的纯 Rust 无副作用模块先行交付并通过 10,000 种子压测**，Phase 1 联机开局界面默认直接调用 `galaxy_gen` 生成真实均衡星图，同时保留 1 张预验证的迷你固定测试图专供 CI 回归单测使用——兼顾用户体验与工程隔离。
3. **超编舰员增益（`x > 1.0`）**：
   - *Party A & Codex 倾向*：保留 `1.0 < x ≤ 1.15` 超编换损管与强攻增益；
   - *Claude 倾向*：首版钳制 `x ≤ 1.0` 降低平衡维度。
   - *v2 裁决*：数据结构预留上限字段，Phase 1–2 钳制 `x ∈ [0.50, 1.00]`，Phase 3 再开放超编陆战/损管选项。

---

## 5. MVP 优先分阶段落地路线与硬验收门禁

### 开工前置门禁（Pre-Code Gate）
在进入大规模模块改写前，必须先用代码冻结四项基础契约（均在 Phase 0A 内完成）：
1. `Ledger`（含 `ExternalTxKind` 白名单、5 类 `Escrow` 子账与修复 `ship_company.rs:2569` 漏洞）；
2. `AssetRegistry`（`(OwnerId, LocationId, ItemKey)` 含 `lien`）；
3. `CommandEnvelope` + `cmd_log`（含 `Seat::System` 墙钟日志、单调 ID 序列与 `Milli` 原始整数持久化）；
4. `sc-server` HTTP 白名单封口与月度 `ScriptModifiers` 缓存（验证日级 Lua 调用数 `== 0`）。

### 分阶段实施计划与量化验收指标

| 阶段 | 核心交付范围 | 量化硬验收门槛（全部须自动化验证） |
|---|---|---|
| **Phase 0A：交易内核与确定性地基（Strangler Fig）** | `ledger.rs`（含 SFC 审计与修复既有 `0.35×` 印钞）+ `assets.rs` + `Milli` 原始整数/字符串序列化 + 单调 ID + `libm` 蓝图定点冻结 + 月度 Lua 缓存 + HTTP 白名单封口 + 影子双写对账 | • 100 万笔随机事务 `Σ_all ≡ 0` 且 `ΔM_internal == net_external_flow` 零违例；<br>• 日 tick Lua 调用计数实测 `== 0`；<br>• 相同种子+命令流在重放中逐月 `month_hash` 100% 一致；<br>• 既有 `cargo test --workspace` 全绿 |
| **Phase 0B：独立程序化均衡星图生成器** | `galaxy_gen.rs`（纯整数 Bridson + 严格 Gabriel `>0` + Kruskal MST + Tarjan 门户 + 按环分层构造均衡 + `K_max(N)` 校验 + 预验证 `(N,K)` 回退模板） | • 10,000 个随机种子：连通 100%、线段交叉 0、逐基础资源偏差 `≤±8%`、综合 Gini `≤0.03`、宜居星数严格相等；<br>• `fallback_rate ≤ 0.1%`、`p95(attempts) ≤ 8`、单次耗时 `<50ms`；<br>• 同 `map_seed` 与 `gen_version` 哈希 100% 稳定 |
| **Phase 1：Web 联机双人垂直切片（可玩闭环）** | Axum `ws` + OS 线程 `RoomActor` + 首帧鉴权 + `SeatView` 先投影后脏位 Patch + `Charter`（`profit_share_bp`/AMT/R&D 30% 上限/`DividendPayable`/`arms_export`）+ 多批托管军购（20/30/50 + `lien` + 可成交 NPC 锚 + 预付 `Requisition` + 3 分支 `Receivership`）+ 领主距离衰减直辖 + `AppointedGov` 总督任免/贪腐截留/审计查抄/死亡换届 + 双向人口/练兵/复员 + 2 级战舰与同步战斗 v1 + 1 AI 敌国 + 日级 Rust AI 反应器 + 双视角原生 Web UI（含异步蓝图沙盒，开局即接 `galaxy_gen`） | • 双浏览器连续运行 60 分钟，重连 `Snapshot` 哈希 `==` 客户端 Patch 累积哈希；<br>• 非干涉泄漏测试：仅改对方私有字段，本方 Patch 流逐字节相同；<br>• 3x 流速（3 日/秒）下行均值 `≤ 5 KB/s`；<br>• 越权与 `ScheduleTask` 嵌套越权 100% 拒绝；<br>• 极端机器人矩阵（极限税/拒单/极限征兵/破产/抄家农场/每 6 月秒换总督）× 120 月零负余额、零 NaN、抄家 ROI `< 0`、秒换总督净收入 `< 90%` 正常任期；<br>• 单调性测试：`firepower`/`armor`/`x` 与距离衰减 `d` 严格单调 |
| **Phase 2：CK 世袭贵族、星球特许权与多星后勤闭环** | 领主多星殖民四阶段 + `NobleHouse` 世袭分封（24–42 月家督传承、代际忠诚阶跃衰减、真实基建与民船订单投资、抗税/3 月最后通牒/零魔术刷兵平叛）+ `concession.rs`（`Extraction` 密封评分标、`committed_output` 没收线、低首付高矿税 + 期末解锁 `SecurityReserve` + Force Majeure 顺延）+ 公司 `KickbackReply { Pay/Refuse/Report }` 与 `HouseDeal` 耦合 + 真实航道补给线与禁 `auto_procure` 封锁旁路 + 四态外交与占领割让 | • 120 月配对对照：无战供货充分时贵族星第 60 月税基中位数高于总督星 `15%–35%`；远郊 `d ≥ 5` 至少一种代理净收比直辖高 `≥ 30%` 应征税；<br>• 120 月内每家完成 `3–5` 次传承、每总督星换届 `≥ 3` 次；无干预贵族触发最后通牒率 `35%–65%`，正常治理 AI 同时叛乱星球占比 P95 `< 15%`；<br>• 玩家公司特许产能份额收敛在 `20%–60%`，治理耦合收入占公司营收 `≥ 15%`；矿星封锁 3 月内向 L2 零件价格传导可测；<br>• `M_internal/GDP` 漂移 `≤±25%`；`GovernorEstate` 关户余额严格为 0；100 次断线重放零重复交易 |
| **Phase 3：全 4 级舰队条令、`Offtake`、全宇宙 CK+AI 与真人实测** | 补齐驱逐/战列/殖民船体与完整护屏克制 + 超编选项 + `Offtake` 统购权 + 4–7 国同构 AI 帝国（共享同套 CK 贵族叛乱与总督规则）+ macOS/Linux 跨平台哈希验证 + 完整回放查看器 | • 性能基线（128 星系、7 国、16 NPC、500 舰，Release）：日 tick P95 `≤10ms`、月结 P95 `≤150ms`（治理月结额外耗时 `≤15%`）、120 月无头 `≤30s`；<br>• 策略非支配性检验：60/120/300 月三局长下，直辖/贵族/总督任一模式均不得在全部距离与资源组合下绝对支配其他模式；<br>• 等成本/等人口/等后勤配对实验：纯大舰与纯小舰对混编胜率均 `<45%`；1000 种子出生位胜率极差 `≤15pp`；<br>• **核心玩法终验**：10 组真人 90 分钟双人对局，≥8 组出现 ≥2 次跨角色条件交换（含军购/矿权/举报贪官/平叛协作）且双方均因对方决策调整了自身战略计划 |
