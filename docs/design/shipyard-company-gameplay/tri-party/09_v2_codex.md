# Stage 1｜移动舰城与原型舰工业体系独立设计稿

## 一、核心论点与边界裁剪

**将舰船定义为可移动、可损伤、可转移控制权的生产与人口载体。** 舰船的军事价值、经济价值、战略航程和政治归属，全部从同一份实体状态派生。这样，夺取一艘百年泰坦、封锁其补给港、摧毁其散热器，才能成为同等真实的战略选项。

三个关键判断：

1. **垄断利润必须来自稀缺船台的机会成本。** 只有巨舰每船台日净利润持续超过小船，玩家才会主动退出小船市场。单纯提高巨舰售价可能反而造成资金周转恶化。
2. **巨舰的战略速度、战术机动、持续作战能力必须解耦。** 高比冲解决航程，高功率密度解决加速度，转动力矩决定战术响应，散热决定持续输出。尺寸仅提供安装条件。
3. **原型舰是一次有真实资产残值的资本投资。** 海试失败仍留下可维修、降级列装、拆解或出售的船体。否则百年泰坦的试制失败会制造不可接受的沉没成本。

明确裁剪：不模拟逐人生活、逐房间寻路、连续弹道、全舰有限元、逐笔居民购物。不新增独立舰内货币，不给 NPC 免费补给，不设舰队数量硬上限，不允许通过换蓝图 ID 重抽真实物理参数。

## 二、架构与模块契约

已核对当前 `v2` 源码。`ShipInstance` 已有 `owner / specs / crew_assigned / remaining_dv_milli`，`PlanetPopPool::total_persons()` 已包含 `assigned_ship_persons`。`military.rs:1721` 附近存在按国家人口池扣减伤亡的逻辑。**新增舰内人口若直接计入世界人口总和，会重复统计；夺舰后继续按现任舰主扣除伤亡，也会扣错人口来源。**

建议保留 `ShipInstance` 作为资产身份，新增按 `ShipId` 索引的稀疏扩展。

```text
SeatCommand ──→ engine.rs / validate + authorize
                      │
corp_science ─→ ship_program ─→ megadock ─→ ShipInstance
                      ↑                        │
                trial_report          ┌────────┴────────┐
                                     ship_city    ship_systems
                                         │             │
                   local_market ←── port_call      engagement
                        │                │             │
                      ledger ←──── settlement ─── boarding
                                         │
                              projection.rs → SeatView
```

新增 `crates/sc-core/src/v2/` 模块契约，以下均为提案接口。

```rust
ship_program::evaluate(
    ctx: &BuyerSnapshot, offer: &Proposal
) -> BidDecision;

ship_program::calibrate(
    rev: &DesignRevision, trial: &TrialReport
) -> Certification;

ship_city::plan_day(
    city: &ShipCity, ctx: &DaySnapshot
) -> CityDelta;

port_call::quote(
    call: &PortCall, market: &MarketSnapshot
) -> PurchasePlan;

engagement::resolve_round(
    battle: &BattleSnapshot, key: RoundKey
) -> CombatDelta;

settlement::commit(
    world: &mut WorldV2, batch: TxBatch
) -> Result<(), CoreError>;
```

`WorldV2` 新增 `programs / ship_cities / ship_systems / boarding_fronts`，统一 `BTreeMap`。游商 MVP 使用 `OwnerId::NpcEco(CompanyId)` 加 `NomadGuild` 身份，独立账户。现有 `FleetV2.owner_polity` 无法表达中立商队，新增 `Convoy` 共用航行内核，禁止伪造所属国。

`engine.rs::step_day_v2` 固定顺序为命令、到港、市场成交、生产消费、航行、战斗、归属与伤亡结算、审计。替换旧军务中重叠路径，禁止重复执行。可并行计算只读提案，按 `(phase, priority, entity_id, seq)` 串行提交，冲突时重验库存与余额。

最低 `1× = 1 day/s`，提供 `5/20/100/500×` 和暂停。倍速只改变日步进调度；重大海试、跳帮、失港事件允许自动暂停。

## 三、核心算法与正确性不变量

### 3.1 主动推销、议价与原型校准

```text
Draft → Pitched → Countered ↔ Revised
                → Rejected / Expired
                → Funded → Building → SeaTrial → Reviewed
                                      ├→ BlockI → Batch / Refit
                                      ├→ Rework → SeaTrial
                                      └→ Downgrade / Salvage
```

每次提交冻结 `DesignRevision{bom, certified_parts, geometry, process, predicted, uncertainty_bp, quote, due_day}`，材料替换必须生成新修订。领主只能读取公开预测、历史交付及自身情报。

对侦察、远征、制海、运输分别维护需求向量。令 `B=10000`，收益指标取 `qᵢ=min(15000,B·xᵢ/targetᵢ)`，成本指标反向计算。权重和为 `B`。

```text
Fit     = Σ(wᵢ·qᵢ)/B
Risk    = Σ(wᵢ·uncertaintyᵢ)/B + delay_bp + supply_bp
Value   = mission_budget·max(0,Fit−λ·Risk/B)/B
Ceiling = min(可承诺预算, Value−折现运维费+预期残值)
Floor   = 预计直接成本+风险准备金+船台替代利润
Price   = Floor+(Ceiling−Floor)·bargain_bp/B
```

`Floor>Ceiling` 时优先削减非关键指标、延长交期或缩小试制承诺。最多三轮，避免 AI 循环。卖方底价私有，实际通过报价与还价逼近成交区间。原型立项额外计入后续批次降低误判的预期收益，受潜在订单规模约束。

签约仅锁定一艘，按开工、合拢、交付里程碑划拨托管资金。泰坦在 `Capital` Megadock 串行完成 5–6 段，标准产能累计 60–100 年，断供顺延，无前置奇观。原型合格后直接成为首舰。

海试调用真实推进、热负荷、结构载荷内核，工时和造价取施工流水。隐藏偏差绑定工艺、材料、组件组合及结构族，单舰制造噪声另外绑定船体序号。

```text
residual_bp = B·(measured−predicted)/max(1,abs(predicted))
bias'       = (n·bias+k·residual_bp)/(n+k)
next_est    = predicted_next·(B+bias')/B
```

按技术族和工况分桶，`n` 为既有证据权重，`k` 为本次试验覆盖权重。单舰不得消除全部不确定性。安全红线失败强制返工；其余按实测重新计算 `Ceiling`，新预算仅作用于后续合同。改装比较增量任务价值、停航损失和剩余寿命。

### 3.2 移动城市、人口与资金

```rust
Cohort { origin: PlanetId, role: Role, persons: i64 }
ShipCity { cohorts, firms, stores, berths, cargo_capacity }
Role = NavalCrew | Marine | Civilian | Passenger | Prisoner
```

`persons` 为唯一人口计量，`PERSONS_PER_POP=10` 仅用于显示和旧接口换算。中型支持千至数万人，大型 10–50 万，泰坦 100–500 万以上，均以舱位、生命维持和实际迁移约束。

保留来源人口池的 `assigned_ship_persons` 作为在舰人口总账，舰上 cohort 为明细。增加稳定来源标识，星球易主仍保留历史归属映射。

```text
∀origin: assigned(origin)=Σ在舰及突击艇中的 cohort(origin)
ΣPlanetPopPool.total_persons + 累计死亡
    = 初始人口 + 累计出生
```

登舰从民间或海军预备役转入 assigned，跨舰移动只改明细，死亡同步扣来源池，移民下船转入目的地平民池。俘获不改变出生来源。`crew_assigned` 派生自实际可执勤舰员，俘虏不能自动服役。

舰内工坊按日聚合投入产出，受技工、原料、电力和设备完好度共同限制。舰主支付军饷，企业支付工资、租金和税，家庭账户购买消费服务。所有资金通过 `ledger.transfer(..., None)`，内部收入必须有付款方。

每次合法过境生成唯一 `(ship,port,visit_seq)` 补给单。

```text
需求量 = max(0,目标储备天数·日耗−现存量)
成交量 = min(需求,可售库存,剩余舱容,含税可负担量)
舰主支出 = Σ卖方实收 + 港口税
```

采用本地分档报价和装卸吞吐量，跨日履约。缺货、缺钱生成显式欠补事件，禁止免费填满。补给与投机货物分仓。游商以预期价差减燃料、工资、关税、风险和资金占用选航线，保留返航准备金后方可订造新船。

### 3.3 推进、部位破坏与跳帮

质量 `m` 包含人口、货物、燃料和装甲。组件提供喷流速度 `vₑ`、功率 `P`、效率 `η`、喷管长度需求。

```text
F ≤ 2ηP/vₑ
a = F/m
Δv = vₑ·ln(m_wet/m_dry)
α = τ/I，I ≈ κmR²
Q' = max(0,Q+废热−有效散热)
```

使用 `i128` 定点，`ln` 采用二进制归一化与整数级数，开方用 `isqrt`。对称加减速航段按 `v_peak=min(isqrt(aD),Δv/2)`，`T=2v_peak/a+(D−v_peak²/a)/v_peak`，单位统一后向上取整。零推力单列漂航。航行按实际推进剂消耗更新质量，损伤后从当前位置和速度重算。

巨型反应堆和长喷管提供高功率、高比冲组合，必须支付质量与散热代价。**平方立方关系本身不能证明大船更快**，需由可安装组件的参数曲线实现并验证。

五个 `ZoneState{armor,integrity,offline_days}` 分别控制推进、武备、近防舱门、热电、指挥感知。固定轮次同步射击，命中权重由暴露面积、瞄准、传感器和目标角速度决定。穿甲后先损部位，再将有限溢伤传入结构。`hp_milli` 仅表示承力结构，普通部位瘫痪不触发整舰销毁。

```text
接近 → 压制PD → 突击艇渡越 → 机库
    → 居住商业区 → 轮机舱 → 舰桥 → 全舰肃清
```

每区维护双方兵力、补给、控制进度和通道宽度。有效兵力 `E=min(人数,正面容量)·训练bp/B·补给bp/B`，双方依据轮初 `E` 同步结算损失，保留不足一人的伤亡余数。只有全部关键区受控且守方已投降或失去抵抗能力才转移资产。原船员解除武装，企业产权与现金独立保留。

残余推力允许撤离，完全失能可拖救。无港且储备耗尽触发降备、求援、投降、流亡或自沉，禁止瞬间删除舰上人口。

### 3.4 自然舰队规模与产业转型

令 `A` 为扣除民生与既有债务后的年财政余量。

```text
Lⱼ = 年军饷+净补给+维修+改装准备+建造价/经济寿命
ΣNⱼLⱼ ≤ A
ΣNⱼPⱼ ≤ 可动员及自愿迁移人口
ΔUⱼ = 新增任务覆盖价值−Lⱼ−人口机会成本−船坞拥堵成本
```

AI 逐次选择最大正 `ΔU`，采用航区任务覆盖饱和产生边际收益递减。校准初值可取普通国家大型年负担 `0.14A`、中型 `0.025A`，余量留给护航与战损。该组数值本身不能保证目标规模，须通过多国长期模拟拟合。

船厂按 `(成交价−全成本−融资成本)/瓶颈船台日` 排产。8–12 家部件巨头各有优势路线，每项功能至少两条独立供应路径及一种低效可自制基础方案。民间船厂继续消化小船需求。禁运改变成本、工期和设计，不能消灭基础功能。

## 四、关键失效与回退

| 失效场景 | 缓解与回退 |
|---|---|
| 旧档只有舰员总数，无来源明细 | 按来源池余额及舰 ID 确定性分配，差额非零拒绝迁移并报告 |
| 巨舰一次扫空港口粮仓 | 本地民生保留库存、限吞吐、按档成交，缺口保留 |
| 付款成功但转货失败 | `TxBatch` 预验全部账户及库存，在受影响状态副本提交，失败整批丢弃 |
| 反复推销刷海试偏差 | 固定技术族隐藏参数，同修订同证据不可重复增加权重 |
| 同轮夺舰、撤退、沉没冲突 | 结构毁灭判定优先，其次占领，最后撤退，资产只能结算一次 |
| 泰坦普通火力绝对免疫 | 保留散热、近防和推进弱点，持续围攻可失能，结构击毁独立判定 |
| 人口、价格、年累计乘积溢出 | `checked_mul/add`、约分、`try_from`，拒绝非法交易，禁止饱和截断账本 |
| 高倍速跳过关键决策 | 日边界暂停，积压只降低实际倍速，不跨日合并战斗 |

## 五、待文献与开源核验

本阶段按盲稿约束独立推导，以下尚未外部核验。

1. 聚变推进系统比功率、喷管尺度、散热面积的可行参数域，能否同时支持高加速度与高比冲？
2. 单原型、小样本、多工况校准怎样区分设计系统误差和制造随机误差？
3. 长周期资本品采购中，怎样设置分期付款、残值及违约责任以避免双方融资死锁？
4. 有限正面宽度下，逐舱消耗模型怎样避免兵力线性堆叠或防守方永久僵局？
5. 多主体经济中，巨舰集中采购产生的局部价格冲击如何避免长期通缩、饥荒与财富单向集中？

## 六、UI 与分阶段验收

统一新增 `SeatCommand::{PitchDesign,CounterOffer,FundPrototype,OrderTrial,CertifyBlock,SetResupplyPolicy,TargetZone,LaunchBoarding}`。双端消费相同 `SeatView`，Rust 输出预测区间、议价拒绝原因、储备天数、部位效能和控制进度。禁止前端自行重算或读取 `true_*`。

舰船详情采用四页签。**城市**显示人口来源、就业、企业现金流及续航；**舰体**显示五区损伤与联动降额；**跳帮**显示舱段控制带、双方可见兵力和增援瓶颈；**项目**并列理论、实测、定型三列及预算变动瀑布图。

| 阶段 | 最小闭环与硬验收门槛 |
|---|---|
| Phase 0 基础账本 | 旧档迁移、来源明细、原子成交。百万次人口和资金随机操作后差额均为 0；相同命令不同倍速终态哈希一致 |
| Phase 1 工业 MVP | 主动推销至原型海试、返工、定型及改装。覆盖全部状态出口；同技术族重复提交无法重抽；标准泰坦 5–6 段、60–100 年完成 |
| Phase 2 移动城市 | 百万人舰城、工坊、真实补给、游商订船。500 万人舰不创建逐人对象；单一巨头断供后全部功能仍可构造；所有补给货款逐笔对平 |
| Phase 3 战争与平衡 | 五区战损、逐舱夺舰、残舰撤退、失港崩溃。100 个种子各运行 300 年，普通国家成熟期至少 90% 国家年满足大型 ≤5、中型 ≤20；常规同代单舰对泰坦击毁率低于 1%，围猎可复现夺舰；晚期巨舰船台日净利中位数超过小船 2 倍 |

性能基准建议固定 1,000 艘活动舰、100 艘大型舰、10 场战斗，单线程 release 下日 Tick `p95≤10 ms`，记录硬件与存档版本。上述数值均为**拟验收目标**，尚无实测结果。

**优先打通原型舰与人口账本，再扩展舰城和战争。** 只有造价、工期、人口、补给与残值都能被同一套账本解释，巨舰稀缺、维修优先、武装游商崛起和跳帮夺舰才会成为可信的经济与战争结果。