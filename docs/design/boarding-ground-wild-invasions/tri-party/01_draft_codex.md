# StarCompany 战争系统重构 · Stage 1 独立设计稿

基于 `fdad1ae` 上下文与给定源码摘录独立推导。以下新增接口、平衡参数及验收数字均为设计提案，尚未经实现或实测验证。

## 1. 核心论点与边界裁剪

**战争的核心稀缺资源应是能够持续投送、存活并建立控制权的武装人员。** 火力负责创造投送窗口，运输能力决定窗口能否利用，陆军决定最终控制权。

据此形成三个互相制约的循环。

- **舰队战**：炮击压制近防 → 接舷 → 夺取动力与舰桥 → 缴获巨舰或迫使撤退。继续炮击可能摧毁己方登舰部队及战利品。
- **领土战**：舰队夺取轨道优势 → 运兵舰登陆 → 地表控制 → 战争结算。调走陆战队增援巨舰会直接削弱登陆能力。
- **危机战**：野生阵营消耗自身生态资源发动远征 → 争夺舰船、人口聚居地或资源 → 获得补给或衰退 → 人类组织反攻清剿。

最重要的设计决定是**统一兵力转移与战役生命周期，保留不同战场的胜利条件**。舰船与行星共用兵种、人员账、有限正面及战斗内核，各自维护空间拓扑和控制权。

明确裁剪：不模拟单兵、逐发弹药、连续三维飞行、逐舱气体流体动力学；不新增平行舰船编辑器、第二套人口账、野生阵营通用国家经济或全银河实时战术寻路。

## 2. 整体架构与模块契约

建议在 `crates/sc-core/src/v2/` 下形成以下职责边界。

```text
Player / ai.rs / Wild expedition planner
                │ SeatCommand
                ▼
       validate → reserve → commit
                │
military.rs ────┤ 到达、炮击、轨道优势、投送窗口
                ▼
force_transfer.rs ─── ship_cohorts.rs / PlanetPopPool
        ├── boarding_combat.rs ← ship/boarding_graph.rs
        └── ground_warfare.rs
                 │ resolve_front_round()
                 ▼
       occupation.rs → 战争分数、和约资格
                 │
wild_factions.rs ← crisis_budget.rs ← void_swarm.rs
                 ▼
 projection.rs → SeatView → diff_seat_views
                 ├── sc-cli
                 └── morphHtml / ship_deck_svg.js
```

保持既有日步顺序。`military` 完成移动与炮击后发布当天局部事件，跳帮和地面阶段消费事件，野生阵营阶段提交后续命令。摧毁舰船必须在资产注销前结清关联战役。

新增核心接口，以下为 Rust 签名草案。

```rust
fn boarding_graph(w: &WorldV2, id: &ShipId)
    -> Result<BoardingGraphRef<'_>, CoreError>;
fn plan_transfer(w: &WorldV2, req: &TransferRequest)
    -> Result<TransferPlan, CoreError>;
fn commit_transfer(w: &mut WorldV2, p: TransferPlan)
    -> Result<TransferReceipt, CoreError>;
fn derive_occupation(w: &WorldV2, sid: &SystemId)
    -> OccupationDecision;
fn plan_expedition(s: &WarSnapshot, pid: &PolityId)
    -> Vec<SeatCommand>;
```

扩展 `SeatCommand`，保留现有首次突击命令。

| 新命令 | 核心参数 |
|---|---|
| `SetBoardingDoctrine` | fleet, outer_attack, outer_defense, inner_attack, inner_defense |
| `RequestBoardingSupport` | campaign, side, desired_heads, expiry_day |
| `DispatchBoardingWave` | campaign, source_ship, side, units, entry_face |
| `BoardingEmergency` | campaign, cell, action |
| `AssignInvasionTask` | fleet, target_planet, escort, objective |
| `SetOrbitalOperation` | system, blockade/bombard/support |
| `OrderWildExpedition` | faction, objective, target, committed_stock |

请求援助不自动征用盟军。盟友通过自身权限签发派遣命令。所有入口统一校验外交、私军权限、战役归属、运力和资源。

`SeatView` 增加 `boarding_waves`、`deck_control`、`orbital_control`、`invasion_tasks`、`crisis_fronts`，服务端生成颜色、百分比、路线、预计抵达日及不可操作原因。SVG 复用三层结构，显示破口、控制区、真空区、垂直通道及双向援军箭头。同步更新 `kind_name`、`schema_catalog`、穷举测试、CLI 和视图差分。

`V2RulesConfig.{boarding,invasion,crisis}` 管物理参数、期限与危机预算；`V2AiWeights.{boarding,expedition,wild}` 管效用权重。全部 `#[serde(default)]`，由 `v2_rules.lua`、`v2_ai.lua` 热加载为整数快照，日步零 Lua。重放记录配置版本及生效日。

## 3. 核心算法与正确性不变量

### A. 高频多甲板跳帮与双向增援

**触发策略必须前移。** 保留现有失速、破口、低耐久等条件，增加局部近防压制及炮击低收益条件。首次建议连续交火 3 日且实际日均损血低于最大耐久的 2%，即可尝试强行接舷；完整防御仍产生高昂损失。

AI 每次交火后比较整数效用：

```text
U = P_capture × prize_value + disabled_firepower
    − expected_losses × replacement_cost
    − diverted_landing_power × opportunity_weight
```

大舰缴获价值、无法有效穿甲及敌方失速共同提高优先级。禁止仅按文明类型过滤，改用 `can_board`、`can_be_boarded` 能力与敌对关系。非人类零舰员不触发人类缺员惩罚。

**战役结构。** 每艘目标舰仅一个 `ShipBoardingCampaign`，下挂多个来源、多方参战记录。

```text
Approach → Breaching → Interior → Securing
               ↘ Repelled / Withdrawn
Interior → Captured / Scuttled / Destroyed
```

`BoardingGraph` 按蓝图版本缓存。节点为真实 `cell_id`，水平边取相邻可通行舱室，跨层边要求实际竖井或合法通道；无跨层路径时必须另开外部破口。`FaceId` 映射外露舱室，禁止直接投送封闭核心。旧舰使用 `LegacyTopologyV1` 适配同一接口。

每日仅叠加 `bulkhead_hp_bp`、`surface_hp_bp`、`ext_mount_hp_bp`、供电与战损。60 舱控制集合使用 `u64`，94 外露面使用 `u128`，不按人员规模分配对象。

**外部作战。** 攻方可选压制接近、突击艇强切、破口集中；守方可选近防拦截、护航截击、预留救援航道。己方机库和外挂架决定发射吞吐，目标破口及气闸决定接收吞吐。

```text
N = min(可用兵力, 剩余发射位, 剩余接驳位, 请求量)
loss_bp = clamp(10000 × D / max(1,D+E), 0, cap_bp)
dead = (N × loss_bp + remainder) / 10000
```

`D` 为敌方覆盖该面的有效近防和截击力量，`E` 为投送防护、压制及护航。攻守分别计算敌对拦截。共享近防火力按波次分摊，禁止每波重复使用全部火力。整数余数跨波保存，杜绝拆成小批规避伤亡。

每日移动后更新同星系舰船索引。新抵达援军当天即可响应，复用 `DispatchBoardingWave`，无需重建战役。守军优先完整友方气闸，失守后允许反向强切。每个来源每日共享发射预算，每个入口共享接驳预算。

**内部作战。** 双方将可部署兵种分配至有限前线，每人每天至多参与一处战斗。`resolve_front_round(ShipboardCorridor, ...)` 结算后同步更新：

\[
\Delta p_i=\operatorname{clamp}
\left(\frac{K(A_i-D_i)}{\max(1,A_i+D_i)},-K,K\right)
\]

无进攻存活兵力禁止正向推进。突击战术优先舰桥并承担侧翼风险，稳扎战术优先清理邻舱；守军可封门、收缩核心、组织反击。抽真空沿未封闭连通分量传播，`vacuum_sealed` 决定暴露生存，平民与俘虏同样结算。

建议连续控制舰桥及主要动力节点 3 日完成夺舰；无对应舱室的蓝图使用显式备用目标。增援不重置计时，连续 15 日无净进展触发撤退评估，60 日强制结算撤离或投降。

**人员守恒。** 新增 `ForceLot{id,origin,role,kind,heads,owner,location}`，作为现有人口账的可追踪分片，禁止额外计人口。

```text
Ship → Transit → Interior → Ship / Prisoner / Dead
Ship → Transit → Surface → Garrison / Evacuated / Dead
```

每个 `LotId` 唯一归属。舰载、接舷途中、登舰人员仍计原籍舰派人口，落地时原子转入地面派驻口径。死亡同时扣减原籍存活人口和对应派驻量，俘虏仅改变角色与保管方。归建按原舰、同阵营有余量舰、待撤离分队顺序处理。野生舰缴获人类舰时，幸存人类转入独立俘虏保管记录，绝不转换成非人类舰员。

### B. 轨道优势与强制登星

删除 `military.rs:4250–4258` 和 `ground_warfare.rs:2327–2329` 两处直接写占领权的逻辑，集中至 `occupation.rs`。

```text
OrbitalContested → Blockaded → Landing → SurfaceHeld
                                         ↓
                                  SystemOccupied
```

令 `P(s)` 为星系有效运营殖民地及必须攻克的据点集合。

```text
P(s)=∅       → 星堡失守且轨道受控即可军事占领
P(s)≠∅       → 轨道受控且全部必要地表归同一战争方控制
```

盟军战役预先指定受益政权。部分攻陷保留逐星球控制，不能直接吞并全系统。原主解放时清除敌占标记。星堡摧毁和地面占领分别按战争事件唯一键计分，避免零血星堡每天重复加分。

封锁削弱补给，轰炸有限削弱工事并产生人口代价，均不能直接完成占领。地面进度要求存活部队且 `control_power>0`，修正现有 `clamp(450,3500)` 可能造成的零控制推进。

AI 使用持久任务：

```text
Recruit → Assemble → Embark → Escort → Suppress
        → Land → Sustain → Garrison → Release
```

月度选目标，抵达、星堡坠落、兵力不足等事件立即推进任务。按环境生存门槛、正面宽度、克制与控制力配兵，预留驻军。舰队任务锁持续至登陆交接。180 日失败必须结清幸存者并重新评估，连续两次失败允许换目标、有限和约或白和平，禁止自动赠送地表。

### C. 四大野生阵营与危机调度

撤销固定 6–10 舰上限，改用生态库存、补充周期、远征维护费及区域威胁预算。先验证建造地点与资源，再原子扣费生成。每艘舰、每支非人类登陆军均有明确成本。

| 阵营 | 触发、目标与反馈 | 玩家反制 |
|---|---|---|
| 铁牙孢子战帮 | 战损残骸积累动量，发动大远征，跳帮抢舰、登陆建立孢子据点；闲置每月衰减8%，占点增加维护 | 断补给、贡金转向、攻克孢子据点 |
| 裂隙熵蚀战团 | 腐化越阈值触发本地内战，裂隙舰队趁乱强登，控制地表后补充熵能 | 曜髓基因禁卫、净化、冷却免疫 |
| 硅枢铸炉修会 | 高代际技术或富矿触发回收圣战，真空机甲抢占矿区与遗物 | 技贸交割、封锁矿源、清剿夺遗物 |
| 织星古舟遗裔 | 霸权集中触发高速斩首，突击旗舰、回收遗物后撤离 | 护航、分散旗舰、星图契约 |

织星魂火严格满足 `free + committed + lost = initial`，零自然增长。熵蚀起义中的人类叛军从真实当地人口转移，异界军团独立计数。

建议 Y003 苏醒，Y008 起开放首轮大远征。`crisis_budget.rs` 月度读取虫潮阶段、人类损失、各战区压力，按整数成本分配 `Staggered | Concurrent | Sandbox` 三种模式。默认最多两条大型远征战线，虫潮主攻期占一席；其余势力仍可执行低成本奇袭、契约与腐化。Y045 前禁止危机主动选择人类最后一个运营殖民地。既有战役不因虫潮开启而强制和平。

## 4. 关键风险与逃生舱

| 失效场景 | 缓解与回退 |
|---|---|
| 同批陆军同时登陆和增援 | 命令预留 `LotId` 与数量，提交校验版本，失败整体拒绝 |
| 运输母舰或目标舰中途爆炸 | 在途分队独立持有，按接驳阶段返航、救援或死亡，终态幂等 |
| 无限增援锁死巨舰 | 固定战役期限、供给衰减、撤离冷却，援军不延长期限 |
| 真空清场成为无成本最优解 | 双方同规则伤亡，计平民损失、舱室失能与复压时间 |
| 多行星反复易手刷分 | 单点派生占领权，按战争、目标及事件类型去重 |
| AI 无适配兵种导致永久战争 | 任务前置可行性检查、增援期限、转攻与有限和平 |
| 四危机叠加虫潮提前灭绝 | 限制新增远征预算，暂停扩大战线，保留真实战损 |
| 旧档二维战役错误映射 | 旧战役沿旧拓扑结清，新战役读取三维布局；新字段默认反序列化 |
| 多核结果分叉或性能超限 | 只读快照并行计算，按稳定键串行提交；超预算先削减规划候选与非必要投影视图 |

并行任务使用 `DetRng(day,campaign_id,phase,ordinal)` 独立确定性流。全部乘法使用受检 `i128` 中间量，排序容器使用 `BTreeMap/BTreeSet`。资金交易只经现有 ledger，野生生态库存不得直接铸造 mCr。

## 5. 待文献与开源核验的开放问题

1. 有限正面、多入口增援模型在何种补员率下必然形成稳定僵局？需要验证伤亡率与吞吐量的临界比值。
2. 巨舰夺取的合理收益折价是多少？需比较缴获修复、缺员、维护成本对赢家滚雪球的抑制效果。
3. 多行星全占领规则是否系统性偏袒高殖民密度防守方？比较全占、人口加权及首府加关键据点三种规则。
4. 多危机预算是否造成玩家刻意维持弱危机以阻止强危机出现？研究动态威胁调度的可利用性。
5. 60 节点以内稀疏动态图采用位集传播还是预构建邻接表更优？以真实战役并发分布压测。

## 6. MVP 路线与硬验收门槛

| 阶段 | 交付与验收 |
|---|---|
| **Phase 0** | 建立人员转移事务、占领派生器、事件计数与固定种子基线。旧 SQLite 档加载成功，原284项测试保留覆盖，规则变化项显式更新期望。 |
| **Phase 1** | 强制登星、AI 运兵任务、据点清剿。100年完成地面入侵≥15次，其中人类主动登陆≥8次，至少3种兵种实际参战；有殖民地纯炮击吞并为0。 |
| **Phase 2** | 三维跳帮、双向增援、紧急决策及完整CLI/Web。100年有效跳帮≥60次，多甲板≥30次，外援成功接驳≥30波，攻守各≥10波，新抵达舰增援≥5波，实际夺舰≥8艘。 |
| **Phase 3** | 四阵营远征及虫潮并行。铁牙、熵蚀、硅枢各≥3次真实远征、各≥1次地表攻克；织星≥3次斩首行动、≥1次成功撤离；人类完成野生据点清剿≥2次。 |

最终以 M1 Max、Release、36,000 日、固定基准种子加至少4个额外种子验收。行动按真实交战、接驳与控制权变化统计，禁止用命令提交数充数。

- 每个种子资金漂移 **0 mCr**、原籍人口漂移 **0 人**；每条命令及月结通过账本验证。
- 1、4、8线程同种子逐月状态摘要完全一致。
- 每个种子 `P95 ≤ 12 ms/day`、总耗时 `≤420s`。相对387.7秒基线，新增平均预算仅 **0.897 ms/day**，必须采用活跃战役索引与事件驱动规划。
- Y045 前七个人类文明全部存续，虫潮主攻期间仍有地面战役和非虫潮危机实际交战。
- 频率指标以基准种子及五种子中位数同时通过为准，另报告最差种子、战争持续时间、舰船缴获率与各阵营灭亡年份。

**实施顺序优先修复陆军占领闭环。** 只有陆军已经成为领土战争的真实成本，增援巨舰、保留登陆兵力、反击野生远征三个选择之间才会产生可衡量的战略取舍。