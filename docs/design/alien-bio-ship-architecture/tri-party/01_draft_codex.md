# StarCompany V2 异质舰体与活体巨兽内部架构

**Stage 1 · 独立第一性原理设计稿**  
基于 `7e85b019` Shared Context Pack。以下新增接口、数值与性能门槛均为设计提案，尚未经过实现或实验验证。

## 1. 核心论点与边界裁剪

**异族舰船的差异，应改变玩家对路径、时间、兵力和撤离的决策。** 单纯替换舱室名称、美术和防御倍率，最终仍会收敛到相同的舰桥突击策略。

五种舰体分别改变一种主要战术变量。

| 势力 | 核心变量 | 玩家必须解决的问题 |
|---|---|---|
| 铁牙 | 路径不确定性 | 绕行窝棚还是炸穿废料墙 |
| 织星 | 防御网络依赖 | 追击精锐还是切断晶骨共鸣 |
| 硅枢 | 环境与能源耦合 | 强攻熔炉还是先摧毁供能 |
| 裂隙 | 时间相关通行权 | 等待相位窗口还是钻穿实体隔层 |
| 虫潮 | 撤离窗口与免疫压力 | 带样本撤退还是深入神经核 |

将舰船拆成三个独立层次：**物理结构、内部通行网络、战术语义**。同一格物理空间可以是废墟、晶骨、熔炉或消化腔，其结构承载、通行速度、局部伤害分别计算。

拒绝五套战斗引擎、任意三维体素生成、逐日全舰生理模拟、动态修改物理几何、完整异族工业生产链、人类船厂异族编辑器。保留现有 60-cell / 94-face 上限。

## 2. 整体架构与模块契约

```text
wild_factions.rs       void_swarm.rs
        └────────┬─────────┘
          ship/alien_layout.rs
          compile + validate
                 │
      DeckLayout + AlienLayout
                 │
          ship/boarding_graph.rs
          static graph + traits
                 │
   policy ──> boarding_combat.rs
                 │
       effective_defense()
          │             │
   combat resolution    ship_intel.rs
          │             │
   force_transfer       SeatView / diff_seat_views
   combat_intel         ├─ sc-cli/src/render.rs
   soul settlement      └─ ship_deck_svg.js
```

### 2.1 持久化结构

建议在 `ship/layout.rs` 增加以下类型，新增持久化字段全部使用 `#[serde(default)]`。

```rust
enum HullArchitectureStyle {
    ImperialModular, // Default
    IronfangScrap,
    StarweaveCrystal,
    SilicantForge,
    InversewakeRift,
    VoidOrganism,
}

struct AlienLayout {
    style: HullArchitectureStyle,
    generator_rev: u16,
    cells: Vec<AlienCellKind>,
    blocked_edges: Vec<(CellId, CellId)>,
    phase_edges: Vec<PhaseEdge>,
}

struct PhaseEdge {
    a: CellId,
    b: CellId,
    open_phase: u8,
}
```

`DeckLayout.alien: Option<AlienLayout>` 为唯一风格来源。`None` 保持现有行为。格子按 `CellId` 索引，冻结生成结果，读档不重新抽样。

保留 `FixedCompartment` 作为工程角色兼容层。例如神经核映射 `CitadelBridge`，搏动囊映射 `EnergyPool`，血管映射 `ServiceTrunk`。异族战术、显示、防御由 `AlienCellKind` 接管，禁止继承人类自动炮塔及平民舱效果。外部战斗继续使用既有 `FrozenShipSpecs`，避免初始化内部布局时意外覆盖异族火力或质量。

新增 `ShipDeckRuntimeState.alien_runtime: Option<AlienRuntime>`，保存已采样标记、免疫储备、必要的永久损伤。战役临时相位、连续控制进度、样本携带状态、破口关闭期限归 `ShipBoardingCampaign`。同舰并发战役共享舰级状态。

### 2.2 核心接口

```rust
compile_alien_layout(style, tier, rng: &mut DetRng)
    -> Result<DeckLayout, CoreError>

boarding_policy(attacker, target, plan)
    -> Result<BoardingPermit, BoardingDenial>

active_neighbors(graph, cell, ctx) -> u64

effective_defense(graph, runtime, cell, ctx)
    -> CellEffectiveDefense

resolve_alien_step(snapshot, intents)
    -> AlienStepDelta
```

`ctx` 包含战斗步、相位、进攻兵种及已控制格。扩展 `CellEffectiveDefense` 输出 `hazard_loss_bp`、`closure_remaining` 和设施徽章。战斗与展示共用计算入口，展示前执行情报裁剪。

`wild_factions.rs` 将 `is_cruiser: bool` 改为 `HullClass`。每次 `ActiveInvasion` 首支主力舰队用两艘 Cruiser 预算替换一艘 Battleship，最多一艘，预算不足不生成。旗舰初始 HP、各火力分量取 Cruiser 的 `18500/10000`，质量取两倍，加速度取 `7500/10000`，重新求和火力，维持四半槽机制。织星必须先完成魂火预留。

所有新生成野生舰与中大型虫舰同步注册 `ship_deck_states`。旧档缺失布局时，首次相关写操作执行确定性迁移，保留旧战役已引用的格号及拓扑至战役结束。禁止只读 `SeatView` 隐式修改世界。

虫潮保留 `can_board=false`、`can_capture_hull=false`，将受袭资格细化到舰级策略。仅 Cruiser、Battleship 允许 `DestroyShip` 和新增 `SabotageTarget::VisceralSample`。发起、改计划、增援、终局统一复核。未净化裂隙舰拒绝捕获，MVP 不增加净化系统。

## 3. 核心算法与正确性不变量

### 3.1 通用生成与结算

从合法物理邻接图 `G=(V,E)` 构造跨层连通生成树 `T`，再按风格选择额外边。所有常驻通路必须包含 `T`，钻孔边独立保留。核心舱禁止外部投送。Medium 没有封闭核心，其关键目标选择距指定自然入口最远的格，另设器官保护条件。

所有随机选择采用独立 `DetRng` 子流，由世界种子、舰船稳定 ID、生成版本派生，候选按 `(CellId,CellId)` 排序。失败最多四次，随后使用同风格已验证模板。

统一整数计算，令 `B=10000`，乘法使用 `i128`，除法向下取整。

```text
R = max(1000, base_edge_rate × advance_rate_bp / B)
D = base_defense × defender_mult_bp / B
L = min(N, (N × hazard_bp + remainder) / B)
remainder' = (N × hazard_bp + remainder) % B
```

禁行边直接返回零，禁止被最低速度重新开启。环境伤亡余数随实际分队保存，拆分、合并时守恒。先冻结快照，再并行计算意图，按 `(ShipId,CampaignId,CellId,UnitId)` 串行归并，舰船删除最后执行。

### 3.2 铁牙孢子战帮：废墟中的短路突击

随机生成树加 `35%` 剩余边，形成不均匀死巷。非关键格按 `45/25/20/10` 权重分配拼焊窝棚、废料墙、沸渣锅炉、掠夺仓。

废料墙激活时 `advance_rate_bp=4500`，`VoidBreacher` 提升至 `8500`。锅炉受损至 `hp_bp≤3000` 后仅爆炸一次，本格造成 `1800bp`、邻格 `600bp` 伤亡。防化兵减半。

AI 偏好在锅炉邻接瓶颈设伏，失守后退入窝棚。战利品为已登记废料库存，按剩余完整度转移，禁止按舰体虚构信用收入。

### 3.3 织星古舟遗裔：可被切断的晶骨共鸣

沿长路径生成晶骨主廊，增加少量环路。每 `9` 格配置一座共鸣棱柱，至少一座。晶庭、魂火龛、折光廊组成局部网络。

令 `k` 为两跳内经完好晶骨连接的有效棱柱数。

```text
defender_mult_bp = 10000 + 1800 × min(k,3)
advance_rate_bp  = 10000 - 900 × min(k,3)
```

棱柱被占领或摧毁立即失效。`SubterraneanSapper` 对棱柱破坏进度翻倍。AI 在共鸣消失后主动撤离孤立精锐，优先保全不可再生单位。

魂火以实际承诺份额 `s` 为单位，部署 `free→committed`，死亡 `committed→lost`，安全退役 `committed→free`。禁止由舱室数量派生额外灵魂。奖励仅为晶骨研究情报或实存晶材，魂火不可掠夺。

### 3.4 硅枢铸炉修会：无氧环境与能源围城

主干竖井连接各层环形锻廊，遗物库位于最深区域。真空锻室、感应熔炉、机械圣龛分别承担环境、供能、驻防功能。

令 `p` 为可达完好供能节点提供的有效功率比例，范围 `0..10000`。

```text
defender_mult_bp = 10000 + 4500 × p / B
hazard_bp = 200 + 700 × p / B
```

防化兵承受四分之一环境伤害。断电消除热灼增量，真空基础伤害保留。机械守军免疫自身环境。AI 优先夺回供能节点，其次守卫遗物库。完整夺取遗物库可转移有限遗物材料，爆破则降低可回收量。

### 3.5 裂隙熵蚀战团：可预测的相位通路

固定一条较长的实体骨架 `T`，额外邻接边分成三组，每三战斗步切换。

```text
phase(t) = ((t + offset) / 3) % 3
E(t) = T ∪ {e | e.open_phase = phase(t)}
```

相位捷径速度 `15000bp`，实体腐蚀廊 `7000bp`。跨边移动在出发时锁定许可，已进入通道的分队按原目的地完成移动。相位变化不搬移任何单位。

AI 伏击即将开启的出口。`GenePaladin` 将熵蚀伤害从 `800bp` 降至 `300bp`。玩家可选择稳定长路或等待捷径。终局奖励为裂隙观测情报，不开放未净化舰体驾驶。

### 3.6 深空噬星虫潮：带着样本活着回来

血管主干连接消化腔、酸囊、免疫结、搏动囊和神经核。Capital 两个封闭核心分别配置神经核和搏动囊。Medium 神经核即使暴露也须先破坏至少一个保护结。

设 `t` 为建立阵地后的战斗步，`d` 为已受损器官数。

```text
immune_bp = min(10000, 300t + 800d)
acid_bp   = 600 + 1400 × immune_bp / B
heal_bp   = 400 + 600 × immune_bp / B
```

防化兵酸蚀伤害除以四。每步免疫结从舰级有限储备调出 `min(reserve,1+immune_bp/2500)` 个战斗单位，优先阻断样本携带者，永久扣减储备。不得凭空恢复驻军。

破口初始开放度 `10000`，每步扣除 `heal_bp`，破舱兵驻守时减半。关闭后禁止增援和撤离，可通过现有紧急行动重新破口。全封闭且无法重开时进入有限步数困守结算。

**采样任务**连续控制完整目标器官三步，生成绑定真实分队的样本，强制进入 `Extracting`。携带者成功撤离才结算，每舰终身一次。

```text
raw = Medium ? 350 : 700
gain = min(raw, 预留采样额度,
           max(0, act_cap - own_intel_depth))
act_cap = Act1:3900 / Act2:7400 / Act3:0
```

建议每观察国整场危机采样累计上限 `2100bp`。仅增加自身 `EnemyCombatIntel`，沿既有共享及里程碑机制传播，禁止直接写满全局弱点或重复计入残骸。

**深核斩首**要求保护结失效、神经核连续控制四步，随后进入三步崩解倒计时。成功摧毁舰船，未撤人员按实际位置结算，不额外赠送采样奖励。

### 3.7 守恒与情报

- 每次人口移动采用唯一所有权转移。`存活切片总数＋累计死亡＝初始人数`，损失统一调用 `force_transfer::apply_losses_to_detached_slices`，删舰统一经过 `finalize_ship_removal`。
- 非人类全部 `is_non_human=true`，不进入人类人口池。织星每笔转移在三个账户之间等量增减，因此总量恒为 `18000`。
- 材料从已登记库存扣除后转入接收方，信用交易满足 `ΣΔmCr=0`。MVP 缺少可信库存时仅发情报。
- `class_intel` 仅保存同型确定事实。随机房间、边、实时设施进入 `ship_intel_delta`。两个观察结果相同的世界必须产生字节一致的观察者投影，包含资源路径、提示和增量事件。

## 4. 关键风险与逃生舱

| 失效场景 | 缓解与回退 |
|---|---|
| 铁牙同型舰共享随机地图 | 类级只共享风格与确定结构，逐舰保存探测结果，禁止下发生成种子 |
| 虫潮封口吞掉人口 | 关闭仅改变通行权，保留切片，困守超时显式结算损失 |
| 织星战损与删舰双扣 | 舰级承诺余额为唯一扣款来源，终局仅处理剩余余额 |
| 裂隙断图或寻路循环 | 骨架永不关闭，搜索状态限定 `60×9`，失败回退实体路径 |
| 采样秒破三幕 | 撤离、单舰、累计额度、幕次上限四重约束，重放不得重复发奖 |
| Medium 核心外露被直接斩首 | 强制保护结前置条件，禁止伪造封闭核心 |
| 同舰多战役重复领取 | 按舰串行提交，首个成功撤离原子消费采样资格 |
| 百年性能或内存回归 | 静态模板共享、战役按需缓存、空闲零扫描，超预算先移除非必要动态捷径与缓存 |

## 5. 待核验的关键开放问题

本轮遵循 `lit=off`，以下问题留给后续文献、开源实现及红队实验。

1. 周期通行图采用时间展开寻路还是滚动重规划，哪种更能避免等待振荡并保持决策可解释性？
2. 生成树加回边的地图是否具有足够的战术多样性？应以路径冗余、割点比例还是最短路分布评价？
3. 伤亡余数随切片拆分及合并的整数分摊，如何同时保证守恒、顺序稳定和抗拆队套利？
4. 免疫增长与撤离期限是否形成不可逆失败滚雪球？需要比较不同兵力和入口条件下的成功率曲线。
5. 现有活跃战役、全局弱点更新和舰船删除的真实调用顺序，是否允许单次原子提交？必须检查完整生产路径。

## 6. MVP 分阶段落地与硬门禁

### Phase 0：结构与兼容性

完成类型、生成器、舰级策略、旧档迁移、四族旗舰及虫舰布局。

- 四族三档加虫潮两档，共十四种组合，每种生成 `10000` 个种子。
- 非法邻接、断图、核心直接投送、越界位移全部为零。
- 原有 303 项测试全部通过，零新增警告，旧 SQLite 存档往返通过。
- 同种子单线程与多线程世界摘要完全一致。

### Phase 1：战术与守恒

完成五族机制、AI、采样、斩首、撤离、删舰及情报闭环。

- 至少 `100000` 次随机战役结算，覆盖同时删舰、封口、读档和计划切换。
- 漂移严格为 `0 mCr / 0 persons / 0 souls`，禁止捕获成功次数为零。
- 虫潮自杀式采样收益为零，单舰最高 `700bp`。
- 同兵力配对实验中，针对性反制使至少四族任务成功率提高 `≥10` 个百分点，第五族须存在可测量的明确战术收益。

### Phase 2：视觉、交互与百年验收

`web/assets/ship_designer/alien/` 首批制作 **32 张原创 WebP**，四族各六张，虫潮八张。

| 势力 | 美术清单及轮廓 |
|---|---|
| 铁牙 | 断齿舰壳、窝棚、废墙、锅炉、掠夺仓、头领台；锈橙 |
| 织星 | 月弧舟壳、晶廊、棱柱、魂龛、晶庭、星帆根；冰青金 |
| 硅枢 | 阶塔舰壳、锻廊、熔炉、圣龛、遗物库、供能轴；黑铜 |
| 裂隙 | 错层舰壳、熵廊、相位门、裂隙井、骨坛、畸变核；紫黑 |
| 虫潮 | 甲壳、血管、消化腔、酸囊、免疫结、搏动囊、神经核、愈合膜；暗红荧绿 |

正交俯视、统一光向、无烘焙文字，舱图建议 `512×512`，舰壳 `1024×1024`。中央区域降低纹理对比度，为部队圆点和精锐图标留白。

Rust 投影 `style / art_asset / visible_edges / hazards / defenses / closure / objective / spoils`，同步更新 `diff_seat_views`、`sc-cli/src/render.rs`、`ship_deck_svg.js`、`ship_cutaway_tabs_ui.js`。SVG 保持三层隔离、`decoding="sync"`、`morphHtml`，未知格不输出真实图片地址。

最终在同一 M1 Max、相同种子及 `--release` 条件下执行三轮百年配对压测。**每轮 ≤420s，P95 ≤12.0ms，峰值 RSS 增幅 ≤5%，静默日新增舰船遍历为零。**

现有基线仅剩 `2.49s` 总余量，且 P95 已高于目标 `0.490ms`。因此 Phase 0 必须先建立分段计时，Phase 2 必须实际消除热点。不能以算法复杂度推断性能达标，也不能凭新增功能测试通过宣告百年验收完成。