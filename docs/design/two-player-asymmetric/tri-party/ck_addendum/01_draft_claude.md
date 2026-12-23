# 领主分封治理系统：Stage 1 独立初稿（可并入 `06_final_design.md`）

## 1. 核心论点与边界裁剪

**论点 A：三种治理模式是同一条税收瀑布的三组参数。** 每颗星球月结只跑一条管线：`应征 T → 实征 C=T·η → 代理人留存/截留 → 上缴 R`。直辖、贵族、总督只在 `η`、留存率、再投资率上不同。

**论点 B：贵族与总督的全部差异来自一个变量，预期视界 `H`（月）。** 再投资倾向 `σ(H)=H/(H+H0)`，掠夺倾向为 `1−σ`。贵族 `H` 跨代所以肯投资，总督 `H≤剩余任期` 所以捞钱。频繁换总督会使 `H→0`、截留飙升，"秒换刷廉洁"由公式自愈，不需要特判。

**论点 C：代际按「家主在位期」计，不按寿命。** 家主晚年继位，在位 36–72 月（均值 54）；总督任期 36 月。120 月内每家约 2.2 次继承、每星约 3 次换届；300 月约 5.5 代。忠诚在继承时刻阶跃下降，月度只做缓慢漂移，玩家能明确感知"换代即变天"。

**论点 D：效率损失不销毁货币。** 未征到的税留在纳税人账户，截留款进 `Estate`，行政费付给 `Households`。全部是 `Ledger::transfer`，`I1/I2/I3` 自动成立。

**明确拒绝：** 家族树、婚姻、遗传、密谋、多特质（每人只有 `greed_bp` 和 `ability_bp`）、头衔层级（只有领主→星球一层）、日级人物事件、人物专属 Lua。人物总数 ≤ 星球数 + 8 候选池。

## 2. 架构与模块契约

```
month_close (纯 Rust, 按 PlanetId 升序, 位于 SFC 月结之前)
 ├ gov::distance   首都加权 BFS → d[p]（封锁致不可达时 d=D_MAX）
 ├ gov::lifecycle  死亡/任期/继承（death_month 创建时预抽）
 ├ gov::waterfall  T→C→留存/截留→R；行政费；再投资（全部走 Ledger）
 ├ gov::loyalty    L 漂移 + 状态机 Loyal/Restive/Defiant/Revolt
 ├ gov::coupling   Concession 回扣/分成/冻结；CivilOrder；EmergencyProcurement
 └ 产出 GovEffects[p]{eta_bp, unrest_bp, output_mult_bp, labor_lock_bp}
        └→ 日级引擎只读该缓存（日级 0 Lua 不变）
```

```rust
// crates/sim/src/gov/{mod,distance,lifecycle,waterfall,loyalty,coupling,view}.rs
pub enum Governance {
    Direct,
    Fief { house: HouseId, due_bp: u16, levy_bp: u16 },
    Governorship { gov: CharId, term_end: Month, salary: Milli },
    Revolt { house: HouseId, since: Month },
}
pub struct Character { id: CharId, greed_bp: u16, ability_bp: u16,
    seat_since: Month, death_month: Month /* 视图隐藏 */ }
pub struct House { id: HouseId, head: CharId, generation: u8, seat: PlanetId,
    loyalty: i32 /*0..=1000*/, stance: Stance, guard: Milli,
    appease_count: u8, stance_since: Month }
pub struct GovernorState { tenure_m: u16, evidence: Milli, skim_cum: Milli }

// 新增 AccountId（关户前必须 B==0，记为 I4）
AccountId::House(HouseId) | AccountId::Estate(CharId) | AccountId::ConcessionEscrow(PlanetId)

pub enum LordAction {
    Enfeoff { planet, seed_grant: Milli, due_bp, levy_bp },  // Treasury→House，不铸币
    Appoint { planet, candidate: CharId, salary },
    Dismiss { planet },
    Purge { gov: CharId },                                   // 反腐查抄，需 evidence 达门槛
    Revoke { house: HouseId },                               // 削藩；无罪名时有 tyranny 惩罚
    Appease { house, gift: Milli, due_bp_delta: i16 },
    Suppress { house },                                      // 进入既有同步自动战斗
    Audit { planet, budget: Milli },
    MoveCapital { to },                                      // 冷却 60 月
}
pub enum CompanyAction { KickbackReply { planet, reply: Pay | Refuse | Report },
                         HouseDeal { house, accept: bool } }
```

**视图投影（`gov::view`）：**
- 领主看到 `reported_remit`，看不到 `skim`；`Estate` 余额只显示估计档位；`Audit` 后滞后 1 月揭示。
- 领主看到己方家族 `loyalty` 的精确值，公司只看到 5 档。
- 公司看到自己特许权上的回扣要求与 `output_mult_bp`。
- `death_month` 对所有人隐藏。

## 3. 核心公式与不变量

全部用 `Milli` 和 bp 整数运算。随机数为 `hash(seed, entity, month, tag)`。

**距离。** `d` 为首都到 `p` 的最短航道跳数，咽喉边权 2，`D_MAX=8`。

**瀑布（月结）：**

| 模式 | 实征率 `η`（bp） | 领主行政费 `A`（Treasury→Households(p)） | 上缴 `R` |
|---|---|---|---|
| Direct | `max(250, 1000−90d−10d²)` | `a0·tier·(1000+350d+50d²)/1000` | `C` |
| Fief | `900`（与 d 无关） | `0`（House 自付 `a0·tier`） | `C·due_bp·comply/1000` |
| Governorship | `950−30d` | `a0·tier·(1000+120d)/1000 + salary` | `C−S` |

其中 `comply` 取 Loyal=1000、Restive=500、Defiant=0。

**总督截留。** `S = C·s/1000`，走 Treasury 代收→`Estate(gov)`：

```
s = clamp(greed_bp + 25·d + 15·tenure_years + grab(H) − audit_bp − wage_bp, 50, 600)
H = min(term_end − now, EMA(该领主历任实际任期))
grab(H) = 300·H0/(H+H0),  H0 = 24
```

- 基建回扣：领主对该星公共投资额 `G` 中 `G·s/2` 进 `Estate`。
- `Estate` 每月 3% 消费流向 Households/市场。
- 卸任或死亡时余额按 `estate_tax_bp` 进 Treasury，其余作为遗产进 Households，然后关户。

**反腐。** `evidence += Audit.budget·ability_k + Report 加成`。`Purge` 要求 `evidence ≥ θ·skim_cum`，追缴 `ρ=600bp·B_estate` 进 Treasury，余额进 Households。因为 `追缴 ≤ ρ·ΣS < ΣS`，养肥再抄的净收益严格为负，可用 proptest 断言。

**贵族再投资。** 每月支出 `I = σ(H)·max(0, B_house − reserve)/12`，`H=120`，`H0=60`，即 `σ≈667bp`。
- `I·L/1000` 向市场下 `CivilOrder{buyer: House}`，转化为 `infra K_p`，税基 `T_p ∝ f(K_p, pop)`。
- `I·(1000−L)/1000` 扩充 `guard`，占用同一互斥人口池。忠诚越低，投资越偏向军事。

**忠诚。**

```
L_{t+1} = L_t + (L* − L_t)/12 + events
L* = 900·γ^g − 20·d − max(0, due_bp−400)/2 + prestige/10,   γ = 780bp
```

- 继承时 `g += 1`，并立刻执行 `L ← min(L, L*)`。
- 不计修正项时基线为 g0=900、g1=702、g2=548、g3=427、g4=333。
- `Appease` 的效果为 `ΔL = min(150, k·gift/T_p) >> appease_count`，每次使用收益减半。

**状态机：**
- `Loyal`：`L≥500`。
- `Restive`：`350≤L<500`，上缴减半，拒绝征兵。
- `Defiant`：`L<350`，停止上缴，特许权费改道进 House，并向公司提出 `HouseDeal`。
- `Revolt`：`Defiant` 持续 ≥6 月，且 `guard·(1000+100d) / lord_projectable ≥ 600bp`，且全局 `revolt_cooldown` 已过。
- 结局三选一：镇压成功（House 余额 50% 进 Treasury、50% 进 Households）；议和（`due_bp` 下调，`L+200`）；24 月未平定则独立，成为中立政权，可倒向敌国。

**与公司的耦合：**
1. **回扣。** 总督发出 `KickbackDemand{bp}`。`Pay`：Company→Estate，换得 `royalty_evasion_bp`，双方合谋坑领主。`Refuse`：`output_mult −150bp`。`Report`：需要 `audit_right`，`evidence` 大增。
2. **特许权冻结。** Revolt 时 `Concession→Suspended`，在途产出进 `ConcessionEscrow`，按战争结局归还。
3. **需求侧。** House 再投资生成民用订单；Revolt 触发 `EmergencyProcurement`，即带加急溢价的既有托管军购；宪章新增 `arms_export: bool`，决定公司能否向 House 售武。
4. **劳动力。** `labor_avail = work_pop·(1 − reserved_labor_bp − levy_bp − guard_share)`。
5. **治安。** `unrest_bp = f(s, A 不足)`，`output_mult = 1000 − unrest/2`。

**不变量：**
- `I4`：账户关闭前余额为 0。
- `I5`：每颗星球恰有一个 `Governance`。
- `I6`：gov 模块只调用 `transfer`，不调用 mint 或 burn。
- `I7`：相同 seed 与相同动作序列，得到相同的 `state_hash`。

## 4. 失效场景与逃生舱

1. **秒换总督。** `H` 取历任任期 EMA，换得越勤 `grab` 越高；另有交接期 6 月 `η −100bp`；候选池 8 人，每月补 1 人。
2. **养肥再抄。** 由 `ρ<1` 加 3% 月消费泄漏保证 ROI 为负。无罪名 `Revoke` 使所有家族 `L −150`，记 `tyranny` 36 月。
3. **垃圾星分封套利。** `Enfeoff` 的启动金必须由 Treasury 实付；征兵和上缴都正比于人口和税基，没有按家族数给的固定奖励；封地过薄的家族 `L*` 减 50。
4. **全宇宙叛乱崩盘。** 设全局 `revolt_cooldown=18` 月。领主平叛获胜后其余家族 `L +80`（威慑），失败则 `−80`。并发 Revolt 数不超过 `ceil(houses/4)`，超出者停留在 Defiant。
5. **封了又撤、白拿基建。** `K_p` 的资金来自启动金和留存税，本来就是领主让渡的收入，加上 tyranny 惩罚后净收益为负。用 proptest 断言。
6. **公司两头卖武煽动叛乱。** House 只能用实际余额付款；`arms_export=false` 时交易非法，被 `Audit` 查出后按宪章罚没。
7. **迁都或封锁使 `d` 抖动。** `d` 每月重算但带 3 个月迟滞；迁都冷却 60 月，费用为 `Σ tier`。
8. **读档刷寿命。** `death_month` 在人物创建时预抽，并写入 `state_hash`。
9. **隐藏信息泄露。** lockstep 模式下 `skim` 存在双方客户端内存里。回退方案是权威服务器只下发投影视图，这一点见第 5 节第 4 项。

## 5. 待核验的开放问题

1. `σ(H)=H/(H+H0)` 是否与 Olson「流寇/坐寇」模型及有限视界委托代理文献的函数形态一致。需要确认它不会导致"永远全封"或"永远全流官"的角点解。
2. 距离衰减用二次式还是指数式（可对照 Boulding 的 loss-of-strength gradient 以及 EU4 autonomy、Stellaris sector 的实现）。需要确认最优直辖半径是否会退化为固定的 `d≤2`。
3. 高薪养廉项 `wage_bp`（Becker–Stigler 效率工资）是否会成为支配策略。需要查清薪酬与监督的替代弹性的合理区间。
4. 叛乱级联的阈值模型（Granovetter）与 CK3 faction 的阻尼参数。同时需要确认：确定性 lockstep 下隐藏状态是否必须改为服务器权威或 commit-reveal。
5. `γ=0.78` 配合在位期 54 月，在 60 月短局中是否完全看不到代际效应。可能需要按局长缩放的 `pace_bp`。

## 6. 分阶段路线与验收门槛

**Phase 0：纯函数原型。** 实现 `gov_month_close(&World, &mut Ledger)` 和 proptest。
- 门槛：1000 seed × 120 月，`I1–I7` 零违例；128 星的 gov 月结耗时 <0.5 ms。

**Phase 1：Direct + 距离 + Governor。** 包含截留、Audit、Purge、Estate 账户和 Kickback 三选项。
- 12 星以上时，全直辖策略的国库净收入 ≤ 混合策略的 70%。
- 每 6 月换一次总督的收入 < 36 月任期策略的 90%。
- 抄家农场策略的 ROI < 0。
- 每星 120 月内换届 ≥ 3 次。

**Phase 2：House。** 包含继承、忠诚、Restive/Defiant、再投资、CivilOrder、特许权分成与冻结、levy 与劳动力池。
- 每家 120 月内继承次数的中位数 ≥ 2。
- 同等条件下封地 `K_p` 在第 120 月 ≥ 总督星的 1.3 倍。
- 公司营收中来自治理耦合的部分（House 订单、回扣节省、加急军购）≥ 15%。

**Phase 3：Revolt 战争 + EmergencyProcurement + Lua 月结 AI 策略 + 调参。**
- 120 月基准下 P(≥1 次叛乱) 在 35%–70% 之间。
- P(领主因叛乱失去 >50% 星球) < 5%。
- AI 搜索得到的最优配置中，三种模式各占 ≥ 15% 星球的 seed 比例 ≥ 80%。
- 三个平台的回放 `state_hash` 完全一致。
- AI 领主与 AI 敌国使用同一套 `LordAction`，没有特权路径。