# 对 `04_merged_design_v1.md` 的对抗性审查

## 1. 总体结论

**`REVISE_BEFORE_IMPLEMENT`**

- 骨架正确，不必推倒：typed `Contract` 唯一耦合面、闭合 `Ledger` + `AssetRegistry`、权威 `RoomActor`。
- 但有四处会在实现后才暴露：分配公式可被公司合法清零、两个逃生阀都没闭合、星图约束在小图上不可行且门禁被回退掩盖、确定性重放有多个洞。
- Phase 0/1 范围过载，且多项验收门禁恒真；先修 B1–B5 并重排阶段再开工。

说明：本次未附 Evidence Pack，第 4 节只依据源码摘录与通用工程知识；标"需核验"的条目我没有实测。

## 2. 分级缺陷清单

### BLOCKER

**B1 · §3.2 宪章分配：税与分红可被合法归零**
- 反例：公司月末把现金投进 `StartRdProject`（`RdExpense` 全额抵扣）和备料扩产（是否资本化未定义），`Π≤0 ⇒ T=0`。
- 再让 `C_corp ≤ T + C_safe`，则 `D_state=0`，且未付分红不累计。
- 即使老实经营，`e·d = 25%×25%` 只占税后利润 6.25%；`Requisition` 的"政治补偿"下调 500bp 仅值 1.25%。股权/分红谈判在数值上是装饰。
- 修复：
  - `RdExpense` 抵扣上限 `30% × GrossProfit`，超额结转 12 个月；capex 资本化并按 24 个月折旧。
  - 最低替代税：`T = max(τ·Π, 200bp × 国家军购收入)`。
  - 未付分红记 `DividendPayable`，有余额时禁止竞标 `Concession` 和新开 R&D。
  - 把 `state_equity_bp × dividend_bp` 合并为单一 `profit_share_bp`，初值不低于 1500。

**B2 · §3.2 双向逃生阀未闭合**
- 领主侧：`Exclusive` 下 NPC 报价只是参照，不可成交。公司拒标、离线或进入 `Receivership` 时，领主只剩 `Requisition`（180 天 1 批），而公司缺料时征用单同样造不出。
- 触发条件"连续 1 次合规流标/超价"没有定义"合规"：领主可设 `price_cap < BOM` 自造流标，再按 `×1.08` 强征。
- 公司侧：`Receivership` 二选一都可能不可行。战时国库为 0，注资做不到；`OpenMarket + 免欠税` 不产生现金，工资仍付不出，下月再次触发，状态机循环。
- `I2` 非负约束下，"付不出工资的 3 个月"里工资怎么处理没有定义。
- 20% 备料款无担保：公司接单、收款、不开工，罚则只扣尾款（上限 20%），`Defaulted` 没有触发条件和追偿。
- 修复：
  - NPC `shipyard` 报价在任何 `monopoly_scope` 下都可成交（限 corvette/destroyer 通用蓝图）；`Exclusive` 改为公司 72h 匹配权。
  - `Requisition` 触发写死：`price_cap ≥ npc_anchor × 1.10` 仍流标，或公司报价 `> npc_anchor × 1.5`。
  - `Receivership` 增加默认第三支：按稳定顺序向 NPC 清算库存和闲置 `sites`；仍不足则欠薪，工人按比例离职（产能缩减，不卡状态）。
  - `state_equity_bp` 封顶 `4900`（现在每次 +10%，无上限）。
  - 预付款购入的物料在 `AssetRegistry` 打 `lien: Some(ContractId)`；`deadline_day + 30` 自动 `Defaulted`，退回 Escrow 余额并移交留置物料。

**B3 · §3.1 星图：小图不可行，门禁被回退掩盖**
- `(N=30, K=7)`：平均度 2.6 时 2 跳球约 `1+2.6+2.6×1.6≈7.8` 节点，7 国需约 54 个，大于 30。
- 跳数放宽到 ≥4 后，`H_i` 必然重叠（中点被两国重复计入 `R_{i,r}`），也不存在"距任意首都 ≥3 跳"的争夺带。64 次必败，恒回退。
- 均衡靠"随机置换 + 事后断言"：同一矿床落在 hop0（权 100）和 hop2（权 50）就有约 ±33% 偏差，远超 ±10%，接受率很可能极低。
- 门禁"10,000 种子分品类 ≤±10%"在回退路径下恒真，测不出以上问题。回退用的 `data/systems.json` 只有 20 星，没按这套约束校验过。
- Gabriel 判据写成 `≥0`：矩形四点时两条对角线的点积都是 0，同时入图就交叉；"按节点 ID 决胜"没给规则。
- 修复：
  - 加可行性表 `K_max(N)`（建议 30→3、48→4、72→6、100→7），非法组合在 `GalaxySpec` 校验期拒绝。
  - 均衡改为构造式：按 hop 环分层投放固定子多重集（吸收 Party C 的思路，但在 Gabriel 图上打戳）。
  - 判据改严格 `>0`；严格 Gabriel 图仍包含欧氏 MST，连通性不受影响。
  - 门禁增加 `fallback_rate ≤ 0.1%`、`p95(attempts) ≤ 8`；回退模板跑同一个校验器。

**B4 · §2.1/§3.5 确定性重放的洞**
- 墙钟事件未入 `cmd_log`：60s 断线切 `Controller::Ai`、90s 租约到期、30s 危机超时。重放必然分叉。
- Lua 5.4 默认构建的字符串哈希种子取自时间与地址，`pairs()` 顺序跨进程不稳定（需核验 `mlua` vendored 构建的 `luai_makeseed`）。`plan_month` 输出顺序会随之漂移。
- `seed` 现在是 `WorldState` 的公开字段。若进入 `SeatView`，`hash(seed, battle_id, day, ship_id)` 和 NPC 出价 `β` 都能被客户端预算，密封标等于明标。
- `expected_rev` 若指世界版本，3x 流速下每天自增，命令会大面积被拒。
- `mlua::Lua` 未开 `send` feature 时是 `!Send`，放不进 `tokio::spawn`；`rusqlite` 同步落盘和月快照会阻塞 runtime。
- 修复：
  - 墙钟事件一律转成带 `target_day` 的 `Seat::System` 命令入日志。
  - Lua 侧禁用 `pairs`（注入排序迭代器），移除 `math.random` 和 `os.*`；AI 输出在 Rust 侧按稳定键排序。
  - 拆分 `map_seed`（公开）和 `rng_secret`（入存档，不入投影）。
  - `expected_rev` 改为聚合级版本（`ContractId` / `FleetId`）。
  - `RoomActor` 用独立 OS 线程 + channel，存储走专用写线程。
  - 门禁：`replay(snapshot, cmd_log)` 逐月 `month_hash` 相等，macOS 与 Linux 交叉验证。

**B5 · §3.4 人口状态机是单向阀**
- 反例：`NavalReserve` 没有回到 `CivilianPop` 的边，训练完成即永久离开劳动力。一场战争后公司用工永久塌缩，叠加 Open Risk 4 就是吸收态。
- `HomeworldState.population: i64` 与 `crew_nominal = 550` 之间没有单位换算。
- 修复：
  - 加 `Demobilize`（30 天，全额回流）。
  - 月征兵上限 `150bp × 适龄人口`。
  - Charter 增加双边条款 `reserved_labor_bp`（公司岗位免征比例）。
  - 定义 `PERSONS_PER_POP`。

### MAJOR

**M1 · §3.5 AI 月度节拍与 `Bidding(7天)` 错位**
- 反例：`plan_month` 只在月初跑。若它排在 `Rfq` 发布之前，或 `Rfq` 在月中发布，AI 公司在 7 天窗口内没有决策机会，1P+AI 下必流标并触发 `Requisition`。
- 修复：所有契约窗口在"下一个月界 + AI 规划之后"关闭；或增加纯 Rust 的 `fn react(&self, view, trigger) -> Vec<Command>`。

**M2 · §2.2 `AssetRegistry` 缺位置维度**
- 键 `(OwnerId, ItemKey)` 无法表达仓容、航道运力、断补和封锁传导；Phase 2 的"封锁向零件价格传导"门禁无从实现。
- 修复：键改为 `(OwnerId, LocationId, ItemKey)`；`ItemKey` 含 `process_id`；增加 `InTransit` 和 `lien` 状态。

**M3 · §3.2 `I1` 是恒真式**
- 任何平衡事务都满足 `Σ≡0`，包括误写的 `External → Corp` 印钞。期初余额对手方未定义，`M_internal/GDP` 没有控制器。
- 修复：增加 `TxKind` 枚举；`External` 只允许 `TradeGate | WarBond | BondService | Genesis`；月末输出 `ExternalFlowReport` 并断言白名单。

**M4 · §3.3 特许权定价自相矛盾**
- `royalty_bp` 和 `min_output` 由领主设定，`Score` 里的 `q` 来源不明；若由投标方申报，虚报无罚。
- 份额上限 60% 与 Phase 2 门禁 `20%–70%` 冲突。
- 矿竭不算不可抗力，会被没收 `deposit_bond`。
- `η_state` 和 `η_corp` 没进产能公式。
- `Offtake` 折价买入后可立刻 `SellToEcosystem`，是无风险套利。
- 30% 备付池线性解锁，后期领主的护矿激励趋近于零。
- 修复：`q` 改为投标方承诺的 `committed_output`，并替代 `min_output` 作没收线；门禁改 `20%–60%`；`V_remain` 耗尽自动终止并退保证金；备付池在期末一次性解锁。

**M5 · §3.5 时钟可被软性挟持**
- `min(want)` 让一方永久选最低速，不消耗租约。
- 租约按"每游戏月补充"，暂停时游戏月不走，补充规则无法自洽。
- `seat_order: Lord < Corp` 让领主在同日争抢共享人口和 NPC 库存时恒胜。
- 修复：设流速下限并给慢速配额；租约按墙钟补充；同日争抢按 `hash(rng_secret, day)` 轮换先后。

**M6 · §3.4 战斗细则缺定义**
- 护屏比例按全队还是按 `W(s)` 前排计算，没有说明。"主力优先接敌"会把护卫挤出前排。
- 六个 `Milli` 系数逐步 `floor` 会系统性低估小舰。
- 退场舰"回己方星港"等于瞬移，无视封锁。
- "对混编胜率 <45%"没说明按等成本还是等指挥点。
- 修复：前排按舰级配额填充；`i128` 累乘后单次除法并定舍入；脱离舰按航道逐跳撤退；胜率按等 `trade` 成本归一。

**M7 · §3.2 "不追溯已签合同价格"是空话**
- 税征在利润上，不征在合同价上；旧合同在新税率下交付照样被追溯。
- 修复：合同增加 `tax_bp_at_award` 并按合同归集利润；或改为调价条款。

**M8 · §6 阶段过载与恒真门禁**
- Phase 0 同时做全量 `f64→Milli`、`WorldV2` 和星图，却要求"120 月压测不退化"。数值语义一变，轨迹必变。
- 权威服务器下"60 分钟零失步"恒真。
- 修复：
  - Phase 0 只做影子账本双写对账，先切领主↔公司边界账户；`ecosystem.rs` 和 `consumption.rs` 最后迁。
  - `galaxy_gen` 挪到 Phase 2；Phase 1 用静态 20 星图。
  - 失步门禁换成"重连 `Snapshot` 哈希 = 客户端 Patch 累积哈希"。
  - 泄漏门禁换成非干涉测试：仅对方私有字段不同的两个世界，产出的 Patch 流逐字节相同。

### MINOR

- **m1**：`?token=` 会进访问日志。改为首帧鉴权并校验 `Origin`。
- **m2**：`Milli(i64)` 超过 2^53 在 JS 丢精度。线上按字符串传。
- **m3**：release 硬断言会 panic 杀房。改为冻结房间并回滚到上月快照。
- **m4**：`MapGenReport` 缺 `gen_version`，算法一改旧回放就失效。
- **m5**：`serde_json` 默认解析不保证 `f64` 往返，需开 `float_roundtrip`（需核验当前 feature）。

## 3. 过度设计与拼盘裁剪

- **三层保护叠床架屋**：国有股（A）、`C_safe`（C）、`audit_right` + `Requisition`（B）互相改写对方参数，净效应只有 B1 算出的那 6.25%。合并为 `profit_share_bp` 加一个可成交的 NPC 锚。
- **`Offtake`**：延后到 Phase 3。首版只做 `Extraction`。
- **`MonopolyScope` 三档**：首版只留匹配权一种。
- **星图**：`Spiral/Ring` 掩膜和 Brandes 介数延后；Tarjan 加门户计数已够用。
- **超编增益**：砍掉，首版钳在 `x ≤ 1.0`。
- **3 类民用船体、6 国四态外交**：延后。
- **D1 的理由不成立**：拒绝官营船坞可以，但前提是 NPC 报价真能成交（见 B2）。

## 4. 证据与实现盲区

- **遗漏的强基线**：
  - 经济：存量-流量一致（SFC）交易矩阵。按部门列出每类 `TxKind` 的行列和，比单看 `Σ≡0` 更能抓漏。
  - 地图：对称出生模板加中部随机，公平性由构造保证。
  - 战斗：兰彻斯特线性律/平方律对照组，用来标定 `W(s)`。
- **`f64::ln` 跨平台**：齐奥尔科夫斯基公式依赖系统 libm，macOS 与 Linux 可能差 1 ULP。改用 `libm` crate 或整数查表，并在 `SaveBlueprint` 时冻结（不要等到交舰）。
- **未定义接口**：
  - `LegalAction` 无法枚举连续参数（价格、税率）。
  - `SeatView` 结构、`PatchOp` 路径语法。
  - `target_day` 迟到的处理。
  - 欠税的上限与清偿顺序。
- **评测盲区**：
  - 没有 AI 对抗性机器人矩阵。
  - `≤5 KB/s` 没定义每秒多少游戏日。
  - 没有 AI 国家与玩家同构后的月结耗时预算。

## 5. 最值得保护的核心设计（Top 3）

1. **typed `Contract` + `Escrow` 作为唯一耦合面**。它同时是审计日志、AI 候选动作源和权限边界；上面的修复都是往它里面加字段。
2. **权威 `RoomActor` + 先投影后 diff + `(room, seat, nonce)` 幂等 + `ScheduleTask` 递归校验**。D4 拒绝 lockstep 是对的。
3. **日初快照同步结算 + `ShipInstance` 冻结工程快照 + `AssetRegistry` 唯一持权**。这是"蓝图物理参数决定战场"能被验证的前提。