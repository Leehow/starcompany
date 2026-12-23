# StarCompany V2.3 公司侧架构独立设计稿

## 一、核心论点与边界裁剪

**公司的核心资产是知识、设计、制造能力与已经交付的工程实体。** 原材料属于市场，零部件属于具体工程，技术属于可持续迭代的知识体系。以这三个所有权边界统一科研、制造、采购与舰船生命周期。

最关键的机制是**技术时钟与工业时钟之间的竞争**。当新技术认证周期短于大型舰建造周期时，下一艘舰自然采用不同配置。小舰则因换线损失、工艺成熟度和批量经济性，拥有维持旧型号的合理动机。无需人为规定战列舰必须互不相同。

明确裁剪：

- 七类组件、三级总装厂、两种组件生产组织方式。材料精炼沿用现有三类设施，不为每种材料、武器子型另建工厂。
- 保留二维槽位，增加结构层和兼容性约束，不引入三维碰撞、管线布置、逐舱人员模拟。
- 不开放独立零件生产、自由库存、材料期货、玩家控制的采购时间差。
- 不引入统一战斗力评分、强制技术淘汰、随机舰船词条或无成本自动升级。
- 所有数值均为首轮平衡参数建议，尚未经过实跑验证。

## 二、整体架构与模块契约

```text
PhysicsLaw + MaterialScience
            │ Bench → Iterate → Certify → Patent
            ▼
     CertifiedRevision ────────┐
            │                  │
HullLayout + Installations     │
            ▼                  ▼
      DesignSnapshot ──→ ProductionPlanner ← Lines / Yards
            │                  │
            │             ProcurementPlan ← Market / Charter
            │                  │             Concession / Route
            │             Quote → Confirm
            │                  ▼
            │          Ledger + BoundWorkOrder
            │                  │
            │          Fabricate → Assemble → Trials
            ▼                  ▼
    RFQ Evaluation ←── CommissionedShip → Combat / Civil Work
```

### 组件、车间与总装映射

| `ComponentCategory` | 专属车间 ID | 子型及安装位置 |
|---|---|---|
| `Thruster` | `propulsion` | 高推力、远航、低特征推进，stern |
| `Reactor` | `power` | 高密度、冗余、低热堆，internal |
| `Hull` | `structures` | 承力框架、动能装甲、反射外壳，frame/exterior |
| `Cabin` | `habitat` | 维生、货运、选矿、休眠、燃料、损管、指挥，internal |
| `Avionics` | `electronics` | 火控、自动化、电子战、传感器，internal |
| `Radiator` | `thermal` | 展开翼、装甲热板、蓄热器，exterior/internal |
| `Weapon` | `ordnance` | 轨炮、导弹、激光、近防，hardpoint |

七车间生产的组件均可进入相容尺度的舰体。组件增加 `mount_size` 和 `allowed_hulls`，禁止大型设备塞入小艇。

| `YardScale` | 总装设施 | 舰种 | 基准总装天数 |
|---|---|---|---|
| Small | `slipway` | Corvette / Mining / Freighter | 12 / 15 / 18 |
| Medium | `drydock` | Destroyer / Cruiser / Colony | 100 / 180 / 150 |
| Capital | `megadock` | Battleship | 420 |

严格分池，各自拥有泊位、日工时、升级等级。首版禁止跨尺度借用。

### Rust 模块边界

以下均位于 `crates/sc-core/src/v2/`。

- `types.rs`：公共 DTO、命令、版本化存档。旧 `Payload` 按 subtype 迁入 Hull/Cabin，保留旧序列化读取能力。
- `corp_science.rs`：七类组件全部经过既有科研链。Hull 使用材料承力参数与 `RadiativeThermo` 热应力模型，Cabin 按子型选择主导定律。
- `corp_design.rs`：槽位验证、物理求解、任务指标、不可变设计快照。
- `corp_industry.rs`：设施、换线、排程、工单推进。
- `corp_procurement.rs`：展开 BOM、渠道选择、核价、原子结算。
- `contracts.rs` / `military.rs`：消费同一套交付规格，分别执行合同验收与战斗。
- `projection.rs`：白名单投影，杜绝隐含科研真值进入 DTO。

建议核心接口：

```rust
resolve_design(ctx: &KnownScience, req: &DesignReq)
    -> Result<DesignSnapshot, CoreError>

plan_order(ctx: &QuoteContext, req: &OrderReq)
    -> Result<OrderPlan, CoreError>

commit_order(world: &mut WorldV2, req: OrderReq,
             expected: QuoteStamp, nonce: String)
    -> Result<OrderId, CoreError>

advance_industry(world: &mut WorldV2)
    -> Result<(), CoreError>
```

`OrderPlan` 为内部结构，公开投影扩展现有 `ShipBuildQuoteV2`，增加分项工时、预计开工/交付日、泊位、物流风险、报价版本。

新增 `SeatCommand`：

```text
ConfigureComponentLine { line_id, mode, revisions }
ExpandYard { scale, site_id }
FreezeShipBlock { blueprint_id, parent_block_id }
PlaceShipOrder { req, expected, nonce }
CancelShipOrder { order_id }
```

同步实现 `kind_name()`、`schema_catalog()`、roundtrip。Corp 侧旧 `MarketTrade`、无绑定订单的 `QueueFactory` 在权威入口拒绝，保持 Lord 市场操作。

Web 与 `sc-cli` 共用 `RoomActor`。`POST /api/v2/design.preview`、`/api/v2/production.preview`、`/api/v2/order.quote` 只读。客户端只提交方案、展示分解和确认，不自行推算价格、工期或战斗属性。

## 三、核心算法与正确性不变量

### 3.1 舰船物理与多维克制

现有 `best_for()` 按 `innovation_score_bp` 选件，容易将科研创新度误用为工程优越性。改为任务约束过滤、Pareto 去劣、角色偏好择优。创新度仅影响研究与专利价值。

每舰强制一个独立 `frame` 槽，原 `hull_frame_constants()` 拆分尺度基准与 Gen-0 框架贡献，避免重复计算装甲和质量。民船保留无武器合法性，维生可集成于基础指挥舱。

定义质量、功率、热量均为 Milli，比例为 bp，乘除使用 checked `i128` 中间值。

```text
Mwet = Mframe + ΣMi + Mfuel + Mpayload
Mwet ≤ structural_cap
accel_milli = floor(1000 × Σthrust / Mwet)

Paux ≤ Pgen
duty_bp = min(10000,
  floor(10000 × (Pgen-Paux) / Pcombat),
  floor(10000 × (Qdiss-Qidle) / Qcombat))
```

空负载项视作无限制，基础热量超限拒绝认证。航程以有效喷速和质量比计算 `Δv = ve × ln(Mwet/Mdry_loaded)`，采用定点分段查表插值，混合发动机按总推力与总质量流率求有效喷速。

| 领域 | 获益 | 必须实际支付的代价 |
|---|---|---|
| 推进 | 高加速度提高规避、截击 | 高质量流率降低航程，增热 |
| 反应堆 | 高功率支撑能量武器 | 散热面积、造价、故障风险 |
| 舰壳 | 动能抗性、承力、HP | 质量、低机动，反射层挤占动能防护 |
| 功能舱 | 货运、采矿、殖民、损管 | 共用舱容，满载质量降低航程 |
| 控制 | 少员、高命中、电子压制 | 电耗、受干扰脆弱性、冗余成本 |
| 热控 | 高持续输出 | 暴露面积、可探测性、外壁竞争 |
| 武器 | 穿甲、饱和、精确、拦截 | 弹药、散热、射程、目标适性 |

`military.rs` 保留既有字段，并扩展 `CombatProfile` 的分类型武器、抗性、特征、抗干扰与持续输出数据。

```text
hit_bp = clamp(aim + sensor - evasion - jam, 500, 9500)
resist_bp = clamp(resist[type] - penetration[type], 0, 8500)
damage = floor(raw × hit_bp × (10000-resist_bp)
               × duty_bp / 10000³)
leakers = max(0, incoming_missiles - interception_capacity)
```

导弹先结算拦截，激光受热控和反射层限制，轨炮受高速目标命中限制，近防占用攻击挂点。自动化降低 `crew_nominal`，同时放大电子压制下的性能损失，实际对接 Lord 的兵员与训练约束。

**反通吃的可证明边界**：定义同预算、同技术时代、同交付窗口下的可行集合 `F`，任务效用 `U_s`。若存在两项任务使其最优集合交集为空，则不存在全任务最优舰。

```text
∩s argmax(x∈F) U_s(x) = ∅
```

通过互斥挂点、舱容和有限质量预算构造冲突，再枚举有限测试目录验证。连续参数空间及未来新增组件无法仅靠上述公式保证，必须持续进行支配性回归测试。

### 3.2 产线、工期与血统

```text
RevisionKey = (component_id, revision)
ShipBlock = { id, parent, platform, installs, specs, bom, process }
WorkOrder = { id, block, units, line_jobs, yard, escrow, state }
ShipOrigin = { serial, block, keel_day, commissioned_day, yard }
```

认证后冻结实测规格、材料与工艺。后续迭代产生新 `RevisionKey`。历史舰不回查可变组件记录。

- `DedicatedFlowLine` 锁定具体版本，换线 12 天，材料系数 9000 bp，组件工时系数 7500 bp。
- `FlexibleJobShop` 接受本类别任意认证版本，设置成本 +8%，换型 1 天。
- OEM 免自制工时，支付实时材料成本、加工费、许可费并承担运输风险。专有技术未经许可禁止外包。
- 小舰允许每批 1–24 艘，学习系数 `L(n)=max(7500,10000-250×min(n,10))`，按同线同 Block 已完成数量计。中大型 `units=1`，不享整舰学习折扣。

每艘排程形成组件并行、总装串行的有向无环图：

```text
ready = max(component_finish_i, logistics_arrival)
start = max(ready, berth_available)
duration = max(scale_floor, ceil(labor × L / (10000 × daily)))
finish = start + duration + trials
scale_floor = 6 / 90 / 360 天
```

工时由基准天数乘标准产能标定，试航 2/7/14 天。每泊位独立占用，产线每日分配总工时不得超过有效产能。按预约序号、订单 ID 稳定排序。

中巨舰下一次下单展示前代 Block 与最新认证技术的逐项差异，一键派生 Block II。在建舰冻结，首版不支持中途换件。舰队按 platform 聚合，展开查看单舰历史。

### 3.3 JIT 与账本守恒

**报价不占资源，确认同时锁定采购与生产能力。**

1. 展开 `Block → 组件 → 自制材料配方或 OEM 合同`。OEM 内含材料仍需映射十商品市场，避免绕过关税或重复计费。
2. 按商品汇总后扣减可用自产矿，计算合法国内、国际渠道的含税到岸成本。`AutoCheapest` 按边际成本、运力和可用量拆单。
3. 硬禁运直接排除对应通道。走私只适用现有规则明确允许的交易，承担查扣风险，不能默认穿透硬禁运。封锁切断不可达运输，境内可达自制仍有效。
4. 生成 `QuoteStamp`，绑定订单内容、价格、政策、运力、矿权余额、产线日历和认证版本。确认时重新求解，差异返回 `QuoteChanged`，绝不静默加价。

```text
buy_qty = required_qty - concession_credit_qty
base = ceil(buy_qty_milli × price_milli / 1000)
cash_due = Σ(base + signed_tariff + freight)
         + OEM加工费 + 人工费 + 许可费
```

负关税由国库实际支付，余额不足不得凭空补贴。自产节省仅展示一次。费用采用统一汇总舍入，禁止拆单套利。

确认使用事务性写集，统一验证资金、市场数量、产能、授权后提交。Corp 资金进入工程托管，按采购、加工、验收里程碑转付供应方、Households、Polity、专利权人；跨境资金仅走 `TradeGate`。战时征用由 Polity 预存补偿，独立于建造托管，禁止重复支付。

```text
采购量 + 自产抵扣量 = 已消耗 + 订单绑定在途/在制 + 损失
托管入账 = 已结算 + 已退款 + 当前托管余额
```

取消时仅退未承诺金额，已采购物资按绑定工程报废或供应商回收，不可转入自由仓库。自产矿采用当期自动抵扣、剩余自动清算，货船提供实际运输容量与运费节约。

全链使用 `BTreeMap/BTreeSet`、`world.ids.alloc()`、整数运算。每日只推进已编译计划，不调用 Lua。重复 nonce 返回原订单；命令及月结执行 `verify_invariants()`，托管清零后关闭。报价不分配 ID、不推进 RNG、不读取隐藏真值。

## 四、关键失效场景与逃生舱

| 失效场景 | 精确处置 |
|---|---|
| 72h 军购窗口导致巨舰必违约 | 区分投标截止与交付截止。RFQ 生成依据尺度最低工期，投标检查真实排程、价格上限及四项硬指标 |
| 玩家无力建设巨型船坞 | 允许签 Noble House 泊位租赁，支付租金、利润分成并接受其排队日历 |
| 七条生产线操作疲劳 | 默认柔性配置，提供整舰自动排产和差额报价，仅提示瓶颈与值得专线化的组件 |
| 禁囤后矿权、货船失去价值 | 自产矿自动出售或抵扣，货船降低运费并扩大可达采购量，封锁仍生效 |
| 低价订单变相囤货 | 只有具备可预约产能的订单可确认，禁止独立购买及跨单转移，取消不可提货 |
| 技术更新污染历史军舰 | 冻结认证快照与验收规格，历史存档生成 Legacy Block，禁止按当前科技重算 |
| 高自动化或高护甲通吃 | 对电子压制、穿甲、航程、兵员短缺分别施压，删除无代价叠乘，执行跨场景支配检测 |
| 封锁中断长期工程 | 已到厂材料继续生产，在途订单进入 `Suspended`，允许有差额确认的改道或按合同解约 |

## 五、待文献及开源核验的问题

本阶段保持独立推导，以下问题留给后续交叉核验。

1. 学习曲线应绑定具体 Block、组件族还是生产线？换代后保留多少经验才能同时鼓励创新和标准化？
2. 长周期工程应全额锁价还是按里程碑采购？两者对货币流通、封锁冲击和企业破产率的影响有多大？
3. 多目标配装的有限枚举、Pareto 搜索与对抗式策略搜索，哪种能在合理运行时间内发现隐性通吃组合？
4. 热战斗模型采用持续占空比还是有限轮次蓄热池，何者更能区分爆发与持久作战？
5. 共享有限产能的确定性排程是否需要引入交期优先规则，如何避免新军购长期挤占民船？

## 六、MVP 路线与硬验收

| 阶段 | 交付范围 | 通过门槛 |
|---|---|---|
| Phase 0→1 | 类型迁移、七类科研、设计求解、三级船坞、冻结快照 | 七舰型 Gen-0 全部合法；旧存档迁移后既有舰规格不变；同种子重放结果一致 |
| Phase 1→2 | JIT、托管、专线、订单、矿权、封锁、RFQ、CLI | 10,000 次随机订单状态转换零账本违规；重复确认零重复扣款；所有失效报价零副作用；中巨舰分别至少 90/360 天总装 |
| Phase 2→3 | 多轴战斗、AI、完整 Web、视觉资产及平衡 | 至少六任务场景无共同最优配置；标准小舰第十一艘工时较首艘下降至少 20%；连续技术更新场景验证不同 Block 共存 |

美术清单为 `web/assets/workshop_{propulsion,power,structures,habitat,electronics,thermal,ordnance}.jpg` 与 `yard_{slipway,drydock,megadock}.jpg`，共十幅独立工业场景。Web 设置科研、设计、生产、工程四个主入口，报价确认使用统一侧栏。

最终门禁为 `cargo test --workspace` 全绿，120 月 AI 至少五个固定种子无死锁、负余额或隐藏字段泄露，运行时间较同机基线增加不超过 25%。`sc-cli` 与浏览器分别完成一次小舰批产、一次巨舰跨代改型、一次禁运重新报价，并核对订单、余额、规格和交付日完全一致。

**首版成功标准是玩家愿意主动保留成熟的小舰生产线，同时期待下一艘旗舰采用刚刚完成认证的新技术。** 这两种相反的合理选择同时成立，才说明科研、设计与工业已经形成真正的策略闭环。