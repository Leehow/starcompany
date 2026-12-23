# Merged Architecture Design v1 (`04_merged_design_v1.md`)
# StarCompany V2 硬核星球独立企业竞争、储备上限生产函数与并购/地方保护经济体系

## 1. 盲稿横向对比矩阵（Party A vs Codex `gpt-6.3-astra`）

| 架构维度 | Party A 盲稿方案 | Codex (`gpt-6.3-astra`) 盲稿方案 | 融合裁决（Merged v1） |
|---|---|---|---|
| **核心范式** | 每星 8 家独立法人，废除地块堆叠；领主纯信用币、实体资源全归公司 | 星球=生产条件，公司=决策主体，市场=有限购买力与实物分配器，政权=规则与财政；**产能/产量/销量/回款四分离** | **完全采纳双方共识 + Codex“四分离”与“产权与生产地分离”原则** |
| **自然储备上限生产函数** | `isqrt(K*L)` + 矿产耗竭下限 0.35x + 次线性软顶 | Michaelis-Menten 饱和曲线：$N = \min(r, \lfloor F \cdot r/(r+H_r)\rfloor)$，$Q_{tech} = \lfloor S \cdot \frac{K}{K+H_K} \cdot \frac{E}{B} \cdot \min(1, L/L^*) \rfloor$ | **采纳 Codex 饱和函数（纯 `i128` 零开方抖动、严格单调凹）+ Party A 勘探提品位/解锁可采率** |
| **折旧与现金流隔离** | 损益扣折旧（存在误扣现金风险） | 严格区分：折旧扣减账面资本与应税毛利，**绝不从账本扣走现金** | **全盘采纳 Codex（重大防漏修正）** |
| **市场出清与销量配额** | 软竞争弹性（报价反比立方 $\gamma=3$）+ 两轮水满溢出 + 本星保护优先 | 严格最低到岸价全吃（Merit-Order）+ 同价按供应量最大余数分配 + 需求四档优先 | **融合：采纳 Codex 四档需求优先级与空间到岸价 + 采纳 Party A 软竞争幂律配额（$\gamma=3$，防 0.5% 价差引发“全吃/归零”剧烈震荡）+ 两轮水满溢出** |
| **产销与存货机制** | 滞销直接当月减产 + 最多囤 0.5 月成品 | 产能、产量、成品库存、销量完全独立；滞销进 `inventory` 压低次月加价率（`-10%..+25%`）并按目标库存动态下调次月 `Q_plan` | **采纳 Codex 完整成品存货周转 + 动态加价清仓机制**（上游→中游→下游 DAG 顺序确保单星首月即可闭环，无需空转等待） |
| **账本账户粒度** | 沿用 `AccountId::DomesticCorpPool(PolityId)` + 强制 `I5` 企业子账守恒校验 | 每企拆独立 `AccountId::DomesticFirm(PlanetId, Sector)` | **维持 `DomesticCorpPool(PolityId)` + 硬性 `I5` 内部现金子账守恒不变量**（零破坏既有账户序列化、零 640 账户 I4 清理爆炸、保持 `<5 ms` 性能，同时每企拥有严格非负 `firm.cash`）；特邀 Stage 5 重点红队审查 |
| **封闭经济防通缩** | 期初高现金池 + 30% 股息回流居民 | 明确警示**财政/企业储蓄抽干居民购买力**风险；提出母星消费反推初始化 + 财政超储自动公共服务支出回流居民 | **采纳 Codex 防通缩闭环：股息回流（35%）+ 帝国基础行政/市政维护薪资自动回流本地居民与国内企业池** |
| **并购 M&A 与防垄断** | 困境 2 月可收购；65% 行业份额红线；控股 70% 共享效率溢出 | 状态机 `Operating → Distressed → Controlled / Restructure`；仅允许一层控股防循环；`>=3` 家同行时 60% 产能占比红线 + 至少保留 2 独立控制方；单星豁免 | **采纳 Codex 严格一层控股防循环 + 60% 反垄断双条件（单星豁免）+ 收购冷却期 + 效率协同溢出** |
| **贵族/总督地方保护** | `import_barrier_bp` + `local_preference_bp` + `anti_takeover_shield` + 重点扶持行业 | 减地方税 → 地方补贴 → 最高 15% 输入壁垒；本地价高于全国 20% 连续两月自动降档；6 月期限反收购否决令 | **融合：地方保护四件套 + Codex 价格倒挂自动退坡与反收购时限成本** |
| **玩家 B 战略选择** | 股权投资/控股拿股息 + 控股优先直供协议 | 跨星寻源/锁单、股权要约、政商交易解禁反收购否决 + 关键品最低 50% 国内供货防恶意断供 | **融合：玩家 B 股权投资/控股 + 优先直供合同（硬限 ≤50% 产出防断供且按公允成本+8%防掏空）+ 向贵族/总督出价解除反收购保护令** |

---

## 2. 融合架构与月结执行管道（Unified Monthly Pipeline）

全部计算采用纯整数定点 `Milli(i64)` / `i128` / `bp`（万分比 `B = 10_000`），有序 `BTreeMap` / `BTreeSet`，零 `f64`，日结零 Lua 调用。

```text
[Web UI / sc-cli / AI] ──SeatCommand──▶ RoomActor::execute_seat_command()
                                              │
          ┌───────────────────────────────────┴───────────────────────────────────┐
          ▼                                                                       ▼
  [Daily Tick · 纯 Rust]                                          [Monthly Tick · 6阶段原子流水线]
  · 船坞/工厂生产                                                  Phase 1: 行星禀赋更新 & 劳动力竞价出清
  · 玩家 B 国内/双边即时现货买卖                                   Phase 2: 企业产能/产量计划 & 上中下游 DAG 生产
    (实时扣减/增补国内企业池库存与现金)                            Phase 3: 四档需求聚合 & 空间软竞争销量配额出清
  · 舰队调动/纯信用币自动市场补给                                  Phase 4: 现金/税政/股息 SFC 严密闭合 (I1–I5)
  · 价格轻量插值                                                   Phase 5: 自主 CapEx 扩产/技改 & 同业 M&A 并购
                                                                   Phase 6: 贵族/总督地方保护 AI & 奇观/基建推进
```

### 2.1 核心 Rust 数据结构（`crates/sc-core/src/v2/types.rs`）

1. **`PlanetResourceEndowment`**（挂在 `PlanetNode.endowment`，彻底替代离散挖矿/发电地块）：
   - `mineral_geo_cap: Milli`, `mineral_recoverable: Milli`, `mineral_extracted: Milli`, `mineral_flow_cap: Milli`, `mineral_grade_bp: u32`
   - `rare_gas_geo_cap: Milli`, `rare_gas_recoverable: Milli`, `rare_gas_extracted: Milli`, `rare_gas_flow_cap: Milli`, `rare_gas_grade_bp: u32`
   - `energy_flow_cap: Milli`, `energy_grade_bp: u32`（可再生承载上限）
   - `agri_flow_cap: Milli`, `agri_grade_bp: u32`（生态农业承载上限）
   - 保持严格不变量：`0 <= extracted <= recoverable <= geo_cap`；单星所有矿业开采者（本地矿企 + 若有特许矿权）共享同一储量扣减器。

2. **`LocalIndustryPolicy`**（挂在 `PlanetDevelopment.industry_policy`）：
   - `import_barrier_bp: u16`（`0..=1500`，即 `0%..15%` 跨星输入壁垒）
   - `local_preference_bp: u16`（`0..=4500`，即 `0%..45%` 本星需求本地优先采购配额）
   - `anti_takeover_until_month: u64`（反恶意收购保护令到期月；0 表示未开启；单次最长 6 个月，每月消耗地方行政维护费 35 Cr）
   - `protected_sector: Option<FirmSector>`（重点扶持行业，地方额外给予 `-500 bp` 税率减免）

3. **`FirmOwnership`**（严格一层股权，禁止循环控股）：
   - `controller_id: Option<String>`（`None` = 本地独立；`Some("player_corp")` = 玩家 B 控股；`Some(parent_firm_id)` = 国内同业母公司控股）
   - `player_corp_bp: u16`（玩家 B 持股 `0..=10000`）
   - `parent_firm_bp: u16`（国内同业母公司持股 `0..=10000`；与 `player_corp_bp` 之和 `<= 10000`，余数归本地居民 `Households`）
   - `takeover_cooldown_until_month: u64`（并购后 6 个月防反复震荡冷却）
   - `supply_contract_player_corp: bool`（玩家 B 优先供货协议开关，最多锁定当月产出 45%，按公允转移价结算）

4. **`DomesticFirm`**（挂在 `PlanetDevelopment.firms: BTreeMap<FirmSector, DomesticFirm>`）：
   - 身份：`id: String`（`"firm:{planet_id}:{sector_key}"`）、`planet_id: String`、`sector: FirmSector`、`name: String`、`generation: u32`
   - 连续生产要素：`capital_stock: Milli`（设备资本，月折旧 1.5% 仅扣账面不扣现金）、`installed_scale: Milli`（安装产能规模 `S`）、`efficiency_bp: u32`（全要素生产率 `E`，初始 `10_000`，上限 `24_000`）、`labor_employed: i64`、`target_labor: i64`
   - 存货与财务：`output_inventory: BTreeMap<String, Milli>`（成品库存）、`inventory_unit_cost: BTreeMap<String, Milli>`（移动加权单位成本）、`cash: Milli`（严格 `>= 0`）、`debt_to_pool: Milli`、`markup_bp: i32`（`-1000..=2500`，按库存覆盖月数动态调价）、`loss_streak: u8`、`distress_months: u8`、`subsidy_buff_months: u8`、`valuation: Milli`、`ownership: FirmOwnership`
   - 展示指标：`level: u8`（仅作规模展示衍生值 `clamp(installed_scale / base, 1..=9)`）、`last_capacity_output: Milli`、`last_actual_output: Milli`、`last_sales_volume: Milli`、`last_sales_share_bp: u16`、`last_unit_cost: Milli`、`last_realized_price: Milli`、`last_utilization_bp: u16`、`last_revenue: Milli`、`last_cogs: Milli`、`last_wage_cost: Milli`、`last_depreciation: Milli`、`last_gross_profit: Milli`、`last_tax_rate_bp: u16`、`last_tax_paid: Milli`、`last_net_profit: Milli`、`last_dividend_paid: Milli`、`last_capex_invested: Milli`、`last_status: String`

5. **新增 3 个高杠杆 `SeatCommand`**（Web UI 与 `sc-cli` 完全同构）：
   - `SetLocalIndustryPolicy { planet_id: String, import_barrier_bp: u16, local_preference_bp: u16, enable_anti_takeover: bool, protected_sector: Option<FirmSector> }`（领主直辖星可执行；封臣/总督 AI 同构调用同一执行函数）
   - `InvestInDomesticFirm { firm_id: String, buy_stake_bp: u16, offer_lift_veto: bool }`（**玩家 B 专属**：按实时估值买入国内企业股权 `1000..=10000 bp`；若目标星启用反收购保护且买后将形成控股 `>5000 bp`，未勾选 `offer_lift_veto` 则被拦截，勾选后自动向当地封臣/总督/领主支付 25% 溢价和解金解除保护令并承诺 6 个月保就业！）
   - `ToggleFirmSupplyContract { firm_id: String, enabled: bool }`（**玩家 B 专属**：对已持股 `>= 2500 bp` 或同国无禁令的企业开启/关闭优先供货协议，每月将最多 45% 产成品按公允价 `max(MC * 1.08, dom_price * 0.90)` 直供玩家 B 总部仓库并实时扣款，严防掏空少数股东和恶意断供！）

---

## 3. 核心纯整数数学模型与 SFC 守恒

### 3.1 四因子连续生产函数（Phase 1 & Phase 2）

全量使用 `i128` 整数乘除，非负产销量向下取整，成本预算向上取整。

1. **星球劳动力竞价出清**：
   - 星球可用民工：`L_avail = max(120, pop_pool.civilian_persons * (10000 - reserved_labor_bp) / 10000)`。
   - 每企满载目标用工：`L_star_f = max(25, installed_scale_int * jobs_per_unit / 100)`。
   - 紧缺比 `rho_bp = clamp(sum(L_star_f) * 10000 / L_avail, 4000, 22000)`。
   - 本地月工资率 `w_p`（每 100 人月薪，平滑调整月变动限 `±6%`，下限 5 Cr、上限 18 Cr，基线 8.5 Cr）：
     `w_target = 8_500 * (6500 + rho_bp * 3500 / 10000) / 10000`（`Milli`）。
   - 劳动力分配：若 `sum(L_star) <= L_avail`，全员满招；否则按支付意愿权重 `W_f = L_star_f * (efficiency_bp + (if last_net_profit > 0 { 1500 } else { 0 }))` 比例分配并最大余数补齐（保证 `sum(L_f) <= L_avail`）。
   - 若企业可用现金不足以支付当月工资，按可支付比例缩减实际在岗 `L_f`（零现金硬停工，绝不凭空印薪！）。

2. **自然储备上限 `N` 与技术产能 `Q_tech`**：
   - 可消耗行业（`Mining`, `RareGas`）：剩余可采 `r = recoverable - extracted`，半衰储量 `H_r = recoverable / 3`：
     `N = min(r, flow_cap * r / max(1, r + H_r))`
     （储量 100% 时可释放 75% 流量上限；剩 25% 储量时自然跌至 43% 流量上限，边际产出递减平滑且绝不挖超储量！勘探/科技提升 `recoverable` 向 `geo_cap` 逼近！）
   - 可再生上限行业（`EnergyGrid`, `AgriFood`）：`N = flow_cap`（环境/能源承载天花板）。
   - 技术产能（饱和资本曲线，半饱和资本 `H_K = installed_scale * cap_per_scale`）：
     `Q_tech = installed_scale * (2 * capital_stock / max(1, capital_stock + H_K)) * efficiency_bp / 10000 * grade_bp / 10000 * infra_mult_bp / 10000 * min(10000, L_f * 10000 / L_star_f) / 10000`
     （当 `capital_stock == H_K` 时资本因子恰好 = `1.00x`；追加投资可推高至近 `2.0x` 但严格边际递减；资本折旧不补投则平滑下滑！）
   - **产量决策 `Q_plan`（独立于产能！）**：
     - 目标库存 = `1.2 × max(last_sales_volume, Q_tech / 3)`；
     - 若当前成品库存 `inv >= 2.5 × Q_tech`：停产去库 `Q_plan = 0`；
     - 否则 `Q_plan = clamp(目标销量 + 目标库存 - inv, Q_tech * 20 / 100, Q_tech)`。
   - **最终产出**：`Q_actual = min(N, Q_tech, Q_input_cap, Q_plan)`；其中多产品工厂（`HeavyAlloy` 产 `alloys` + `armor_plate`；`HiTech` 产 `composites` + `superconductors`）按市场紧缺比共享 `Q_tech` 工时，绝不重复套用产能。
   - **能源保底**：`EnergyGrid` 保留无需商品投入的纯资本+劳动发电路径，彻底杜绝单星冷启动能源死锁。

3. **真实单位成本 `MC_f` 与动态报价 `a_f`**：
   - 生产性工资与原料投入成本计入当月新增成品的移动加权单位成本 `inventory_unit_cost`；
   - 闲置产能对应的固定维护与账面折旧（`capital_stock * 150 / 10000`，仅扣减 `capital_stock` 不转走现金！）进入当月损益表；
   - 单位报价 `a_f = max(p_floor, unit_cost * (10000 + markup_bp) / 10000)`；其中 `markup_bp` 根据库存覆盖月数平滑调整：
     - 库存 `< 0.5` 月 → `markup_bp` 上调至最高 `+22%`（紧俏赚高毛利）；
     - 库存 `> 1.5` 月 → `markup_bp` 下调最低至 `-10%`（降价甩卖清库存）。

---

### 3.2 四档需求 + 空间软竞争销量配额出清（Phase 3）

对帝国 `polity_id` 内 10 种商品按 DAG 顺序（上游 4 → 中游 4 → 下游 2）依次出清：

1. **到岸竞争报价 `d(f -> p_dest)`**：
   - `d(f -> p_dest) = a_f + hop(p_f, p_dest) * freight_per_hop + (if p_f != p_dest { a_f * p_dest.import_barrier_bp / 10000 } else { 0 })`
   - 航路被敌军封锁或不可达时直接剔除候选，无法跨封锁线出货！

2. **四档预算约束需求队列（全部以真实可用现金封顶，严禁透支！）**：
   - **Tier 1（生存底线）**：各星居民基础口粮（`food`）与居民基础能源（`energy`）——由 `Households` 现金优先锁定；
   - **Tier 2（合同与国防刚需）**：玩家 B 优先直供合同（限各签约企产出 45%，`AccountId::Corp` 实付）+ 领主舰队与市政施工材料需求（`Polity` 预算已预付入池）；
   - **Tier 3（工业与居民常规消费）**：下游企业生产所需中间品（由买方企业自身 `firm.cash` 支付！）+ 居民常规消费品（`consumer_goods`）与企业扩产物料；
   - **Tier 4（高端与奇观）**：贵族奢侈品（`luxury_goods`）+ 帝国奇观建筑材料。

3. **单笔需求的销量配额分配（两步法）**：
   - **Step A（本星地方保护优先份额）**：若买方位于星球 `p_dest` 且 `p_dest.local_preference_bp > 0`，先切出 `D_pref = D * local_preference_bp / 10000` 优先向本星同行企业采购（上限为其可用成品库存与买方剩余预算），按其 `a_local` 成交；
   - **Step B（全帝国跨星软竞争配额 + 2 轮水满溢出）**：剩余需求 `D_rem` 在帝国所有可达且有库存的同行业企业间分配：
     - 取最低到岸价 `d_min = min(d_f)` 作基准；
     - 计算归一化相对报价 `rel_bp = clamp(d_f * 10000 / max(1, d_min), 10000, 35000)`；
     - 竞争权重（纯 `i128`，弹性 $\gamma = 3$）：`score_f = (avail_f_raw as i128) * 1_000_000_000_000 / ((rel_bp as i128).pow(3))`；
     - 按 `score_f / sum(score)` 分配销量配额 `x_f`（最大余数补齐），超出 `avail_f` 的溢出量在剩余未满载企业中再做 1 轮分配；
     - 每一笔成交均以**卖方实际到岸价**即时校验买方剩余现金，货款划给卖方 `firm.cash`，跨星输入壁垒费划给目的地地方政府账户（直辖→`Polity` / 封地→`NobleHouse` / 总督→`GovernorEstate`），运费按比例归本星与目的地物流/能源企业或居民池！

4. **双边开放星际市场剩余出清（仅在存在 `open_market_partners` 时执行！）**：
   - 开局无任何互开市场条约 → **完全跳过**；
   - 签有条约的伙伴之间：将国内未满足且有预算的余量需求与伙伴国过剩库存按含关税到岸价匹配交易，关税实缴 `Polity`，货款在两国 `DomesticCorpPool` 之间经 `world.ledger.transfer` 精确清算！

5. **参考价格更新（阻尼收敛）**：
   - `p_new = clamp(p_old * 0.90..=1.10, (3 * p_old + vwap) / 4 + p_old * (D - S) / (10 * max(D + S, 1)))`，绝对边界 `[0.35 * base, 3.5 * base]`。

---

### 3.3 利润、税政、封闭防通缩与 SFC 守恒（Phase 4）

- **每家企业月度损益**：
  - `cogs` = 按移动加权成本结转的已售出成品成本；
  - `idle_wage` = 未被产出吸收的固定待岗工资；
  - `deprec` = `capital_stock * 150 / 10000`（只减 `capital_stock`，**不扣 `cash`**！）；
  - `gross_profit = revenue - cogs - idle_wage - deprec`；
  - 若 `gross_profit > 0`：实缴企业行业税 `tax = min(firm.cash, gross_profit * effective_sector_tax_bp / 10000)`（含地方 `protected_sector` `-500 bp` 减免），按星球治理体制（直辖效率 / 贵族 90% 分成 / 总督 85% 截留）经 `world.ledger.transfer(DomesticCorpPool, TaxReceiver, tax)` 汇缴！
  - `net_profit = gross_profit - tax`；
  - **股息分配**：若 `net_profit > 0` 且 `firm.cash > 1.5 * monthly_wage`，最多派发 `min(net_profit * 3500 / 10000, firm.cash - 1.2 * monthly_wage)`：
    - `player_corp_bp` 份额 → `ledger.transfer(DomesticCorpPool, Corp(player), ...)`；
    - `parent_firm_bp` 份额 → 同池划转至母公司 `parent.cash += ...`；
    - 剩余本地民股份额 → `ledger.transfer(DomesticCorpPool, Households, ...)`！
- **防封闭经济通缩回流护栏（采纳 Codex 洞见）**：
  - 帝国每月按运营星球人口支付一笔透明的**基础公共服务与行政治理薪资**（仅当国库现金 `> 1500 Cr` 时执行，约 `min(treasury * 3%, pop * 0.4 Cr)`），从 `Polity` 直接划入 `Households`，确保即使玩家忘记花钱，财政盈余也会温和回流居民购买力，绝不因国库囤钱抽干国内市场！
- **双重守恒门禁（每次月结强制断言）**：
  - `world.ledger.verify_invariants()`（`I1–I4`）；
  - `verify_domestic_firm_cash_invariant(world)`（`I5`：每国 `sum(f.cash) + domestic_pool_reserve == ledger.balance(DomesticCorpPool(pid))` 且每企 `f.cash >= 0`）。

---

### 3.4 自主 CapEx、同业吞并（M&A）与贵族/总督保护 AI（Phase 5 & Phase 6）

1. **自主 CapEx 投资**：
   - 连续 2 月盈利且产销利用率 `>= 80%` 且 `firm.cash > 2.2 * monthly_opex`：投入超额现金的 35% 进行资本投资（先按当前国内价向国内工业品企业采购扩产材料或直接折算投入，将现金留在国内闭环中！）：
     - 若自然储备/承载利用率 `< 75%` 且本地不缺工 → 扩建设备资本与规模（`capital_stock += invest`, `installed_scale += delta`）；
     - 否则（逼近储备天花板或本地缺工）→ **效率技改**（`efficiency_bp += 180..320`，最高 `24_000`）！
2. **跨星同业吞并（M&A）**：
   - 标的：`loss_streak >= 3` 或 `distress_months >= 2`，且当前月份 `> planet.industry_policy.anti_takeover_until_month`，且当前月份 `> target.ownership.takeover_cooldown_until_month`，且尚未被玩家 B 控股（`player_corp_bp < 5000`）。
   - 买方：同国同行业独立头部企业（`controller_id.is_none()`，`loss_streak == 0`），`cash >= 1.30 * buyout_price + 2 * monthly_opex`，且当月每行业最多执行 1 笔并购。
   - **反垄断硬约束**：若该行业全国企业数 `>= 3`，收购后买方集团产能占比必须 `<= 6000 bp` 且全国至少保留 2 个独立控制方（单星/双星阶段豁免）。
   - **成交与协同**：估值 `max(120 Cr, capital_stock * 65% + cash - debt + 18 * avg_pos_profit)`，困境折价 `80%`；买方付清收购款（民股款通过 `DomesticCorpPool -> Households` 实付，若玩家 B 持少数股按比例付给 `Corp(player)`），获得 `7000 bp` 控股权并置 6 月并购冷却；此后每月母公司向子公司输出 `+12%` 效率差协同并收取 70% 股息！
   - **破产重整兜底**：若某企 `distress_months >= 5` 仍无人收购且现金耗尽，触发本地商会/财政债转股重整（削减 30% 冗余规模，释放过剩劳动力，保持星球不永久丧失基础民生供给）。
3. **贵族 / 总督地方保护 AI**：
   - **贵族 AI**（重长远税基与就业）：若本星支柱企业连续 2 月市占率萎缩或亏损、或失业率 `> 15%`，按梯度出手：① 将受挫行业设为 `protected_sector`（减税 5%）；② 从贵族府库补贴本星核心企业；③ 开启 `local_preference_bp = 2500..3500` 与 `import_barrier_bp = 800..1200` 及 6 个月 `anti_takeover` 保护令！若本星物价连续 2 月高于帝国均价 20%，自动下调壁垒防民怨！
   - **流官总督 AI**：能吏型偏向降税与修 `OrbitalTradeHub`/`PlanetaryLogisticsGrid` 靠低运费赢竞争；贪墨/末任型则倾向乱收输入壁垒捞地方财税、压榨行业税并放任企业被外星巨头或玩家 B 买走（甚至收玩家 B 的解除否决和解金！）。

---

## 4. 待 Stage 5 红队重点审查的开放风险

1. **`DomesticCorpPool` + `I5` 子账 vs 独立 `AccountId::DomesticFirm`**：在跨星并购、星球割让/被占领、或革命叛乱时，子账划转是否存在边界漏洞？
2. **软竞争幂律（$\gamma=3$）+ 本星保护优先**：在 2 星、5 星、10 星场景下，会不会因为运费与壁垒叠加导致低效企业过难淘汰（不发生 M&A）或过快崩盘？
3. **单星开局 DAG 顺序 vs 一月生产时滞**：在单星首月闭环时，若采用同月 DAG（上游产完供中游），与 Codex 提出的“用期初库存生产、当月采购供下月”相比，哪种更不容易在多星竞争和玩家 B 日内现货买货之间产生“同一批货被卖两次”的幽灵库存漏洞？
4. **财政防通缩自动回流比例**：如果财政盈余自动向居民发公共服务薪资，是否会削弱领主主动花钱建基建/奇观/舰队的紧迫感，如何设定触发门槛才既防通缩又不白送经济繁荣？
5. **UI 与 CLI 信息密度**：新增企业估值、股权占比、市占率、地方保护政策、玩家 B 股权投资与直供合同后，Web UI 与 `sc-cli` 如何做到 1 屏读懂而不堆满数字表格？
