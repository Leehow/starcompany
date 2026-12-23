# Party A 盲写初稿：StarCompany V2 硬核星球独立企业竞争、储备上限生产函数与并购/地方保护经济体系

## 1. 核心论点与边界裁剪

### 最锋利的系统洞见
把行星经济从“4X 地块拼图”真正升级为**可玩、可算、可博弈的多星产业资本主义模拟器**，关键不在把每笔交易拆成毫秒级撮合订单簿，而在于抓住三个彼此咬合的真实经济学机制：
1. **生产侧：连续“禀赋上限 × 资本存量 × 效率 × 劳动力市场”四因子生产函数**。矿业/气田有**物理可采储量上限（Recoverable Reserves）**与**自然品位（Grade）**，随着累计采掘逼近上限，未升级开采效率前边际成本自然抬升（Hotelling/Ricardian 级差地租）；能源/农业有**行星生态/能量承载上限（Carrying Potential）**，逼近上限触发边际递减；工业/消费业无地质储量硬上限，但受制于**星球劳动池竞争（同星 8 家企业竞价招工）**、**上游中间品到岸价**和**资本设备规模**。企业不再“点按钮 +1 格区划”，而是靠**税后留存利润与资本开支（CapEx）**把钱投进 **扩规模（Capacity）** 或 **提效率（TFP/Automation）**！
2. **交易侧：基于“有效到岸报价（Effective Delivered Offer）”的月度竞争配额出清（Logit / Soft-Merit-Order Quota Clearing）**。同国多颗星球的同行业企业并不直接用单一黑箱池按产量平分销量，而是按各自真实的**单位生产成本 + 航道跳数运费 + 目标星地方保护壁垒 − 地方补贴优势**形成竞争评分，按**纯整数确定性幂律竞争权重（Competitive Share Quota）**争夺帝国总需求（含本星内需优先与跨星统一市场需求）。结果极其自然：
   - 成本低、效率高、品位优、运费近、税负轻的企业拿到高产销率（95–100%）与厚毛利；
   - 落后高成本、被重税压榨或矿脉枯竭的企业产能利用率跌破 60%，出现滞销存货与亏损；
   - **销售配额不再自动等于产量**——产能过剩会压低市场清算价、压缩所有低效企业利润，逼迫它们减产、降薪或被吞并！
3. **组织与博弈侧：双层所有权（控股吞并 M&A）+ 地方保护政策 + 玩家 B 战略参股/并购**。每家星球公司都是独立法人实体（拥有独立 `firm_id`、股权结构 `Ownership`、现金账本子池、负债与估值），但为了保持 SFC 账本精简不爆炸，现金统一托管在 `AccountId::DomesticCorpPool(PolityId)` 下并维持精确的 `sum(firm.cash) + reserve_buffer == ledger.balance(DomesticCorpPool)` 守恒（或由独立内部子账校验）。强企可用盈余现金收购困境/弱势同行股权形成**跨星控股集团（Parent Firm / Player B MegaCorp）**，提取股息、共享效率溢出（管理/技术协同）并整合过剩产能；而贵族/总督可启用**地方保护政策包（本地采购配额、跨星输入税垒、反恶意收购令）**来守卫本地税基与就业，制造“帝国统一效率 vs 封臣地方保护 vs 玩家 B 垂直整合”的三角政经大戏！

### 明确拒绝做什么（复杂性裁剪边界）
- **拒绝**：把每家公司拆成独立的 `AccountId::Firm(firm_id)` 挂进 640+ 个全局 SFC 账户（会拖慢快照、增加 I4 关闭销毁复杂度）。改用 **`AccountId::DomesticCorpPool(PolityId)` 作为总托管池 + 严格的内部企业子账守恒不变量 `I5`**（`sum(firm.cash) + pool_unallocated == ledger.balance(DomesticCorpPool)`，每次跨主体资金流动全部走 `world.ledger.transfer`）。
- **拒绝**：逐日企业财报与自由浮动股市 K 线交易大厅。全部企业产销、工资竞争、配额出清、资本投资与 M&A 在**月结**一次性确定性结算；股权收购按“净资产 + 18 个月盈利倍数的透明估值公式”执行，服务产业链与政商博弈而非炒股。
- **拒绝**：让领主给 640 家企业逐个手调价格或配额。领主和贵族/总督只做**政策层调控**（行业税率、城市消费税、企业注资补贴、地方保护政策开关、反收购令、反垄断审查），企业自主决策产能/投资/竞价/吞并。

---

## 2. 整体架构与模块契约

### 月结经济执行流水线（Deterministic Monthly Pipeline）
```
[Phase 1] 行星禀赋 & 劳动力市场出清（按星球并行计算，按 planet_id 排序提交）
   ├── 计算每星可用民用劳动力 L_avail 与各企业期望雇工量（按资本规模与效率加权）
   ├── 劳动力供需比 ρ_L = L_demand / L_avail -> 内生出清本地月工资率 w_p（人手紧缺时抢人涨薪！）
   └── 计算每家企业本月的理论最大产出 Q_cap 与真实单位边际成本 MC_f（含原料期望价、工资、设备折旧、储量枯竭系数）

[Phase 2] 市场需求汇集 & 跨星竞争销量配额出清（按 Polity × Commodity 结算）
   ├── 需求侧拆解：
   │    D_household(c) = 居民工资+股息消费预算按需求权重分配
   │    D_intermediate(c) = 下游 4 类工业/消费企业按目标开工率所需中间品
   │    D_player_corp(c) = 玩家 B 当月国内市场实际采购记录
   │    D_imperial(c) = 领主市政基建/奇观/舰队自动信用币采购需求
   │    D_export(c) = 若已签署互开市场条约，经出口关税折算后的外需净拉动
   ├── 竞争配额分配（两级市场：本星本地优先层 + 帝国跨星统一竞争层）：
   │    1) 若星球开启「本地优先采购 / 输入壁垒」，本星需求先按保护比例优先分给本星企业（但本地企业若价格过高，会抬高本星生活与工业成本！）
   │    2) 剩余帝国总需求按所有在营同行企业的「竞争得分 S_f = Capacity_f / (OfferPrice_f^γ)」分配销量配额 Q_sold_f
   │    3) 市场清算价 P_clear(c) 由加权边际成本与总供需比（D_total / Q_cap_total）共同决定（有平滑阻尼防剧烈震荡）
   └── 结算每家企业的实际开工率 u_f、销售收入 Rev_f、未售存货/产能闲置损失、原料实耗、工资支出、设备折旧、毛利、行业税、净利润与股息

[Phase 3] 资金流 SFC 严格闭合 & 政府税收征缴
   ├── DomesticCorpPool <-> Households（发工资、派发居民股息、居民消费扣款与城市消费税）
   ├── DomesticCorpPool -> Polity / NobleHouse / GovernorEstate（8 类行业公司税，按直辖效率/分封上贡/总督截留规则分配）
   ├── DomesticCorpPool -> PlayerCorp（玩家 B 参股/控股国内企业的按月股息分红！）
   └── 校验 ledger.verify_invariants() (I1–I4) + 企业内部子账守恒 (I5)

[Phase 4] 企业自主再投资（CapEx）与跨星兼并收购（M&A）
   ├── 盈利且高开工企业：用留存现金自主投资「扩规模 CapEx」或「效率技改 R&D」，并向国内市场注入设备建设物料需求
   ├── 连续亏损 / 现金耗尽企业：进入 Distress（困境）状态，先缩减规模变现设备，仍资不抵债则进入「可收购挂牌」
   ├── 强企吞并（M&A）：同国同行业头部健康企业评估低效/困境同行估值（受反收购保护令、单行业市占率上限 60% 反垄断红线约束）
   │    -> 收购成功后：支付收购价（归原股东/居民/玩家B），转为母公司旗下**控股子公司**（共享 +50% 效率差溢出，利润按持股比例上缴母公司）或直接**资产整合**
   └── 贵族 / 总督 AI 审视本星企业盈亏与失业率，动态调整地方行业税、补贴与地方保护政策！
```

### 核心 Rust 数据结构契约（`crates/sc-core/src/v2/types.rs`）

```rust
/// 行星连续自然资源禀赋与环境承载上限（彻底取代离散挖矿/发电地块！）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetResourceEndowment {
    /// 矿产可采储量剩余 & 初始勘探上限（可消耗，靠勘探/深层开采效率技术扩展有效可采率）
    pub mineral_reserve_remaining: Milli,
    pub mineral_reserve_cap: Milli,
    pub mineral_grade_bp: u32, // 6_000..18_000 (0.6x..1.8x 矿脉品位，直接影响单位开采成本)

    /// 稀有星云气可采储量剩余 & 上限
    pub rare_gas_reserve_remaining: Milli,
    pub rare_gas_reserve_cap: Milli,
    pub rare_gas_grade_bp: u32,

    /// 能源承载潜力上限（恒星辐射/地热/聚变冷却承载上限，不可耗竭但逼近上限边际递减）
    pub energy_potential_cap: Milli,
    pub energy_grade_bp: u32,

    /// 生态农业承载上限（宜居生物圈承载上限，逼近上限边际递减）
    pub agri_potential_cap: Milli,
    pub agri_grade_bp: u32,
}

/// 地方产业保护政策（领主直辖 / 贵族封臣 / 流官总督均可按星球设定）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalIndustryPolicy {
    /// 跨星输入壁垒（0..2500 bp，即 0%..25%，对非本星同类商品进入本星市场加征隐性壁垒成本）
    pub import_barrier_bp: u16,
    /// 本星采购优先配额（0..6000 bp，即 0%..60% 本星需求强制优先向本星企业采购）
    pub local_preference_bp: u16,
    /// 反恶意收购保护令（true 时阻止外星同行或玩家 B 强制恶意并购本星企业；每月消耗地方行政维护费）
    pub anti_takeover_shield: bool,
    /// 重点扶持行业（该星球获地方额外减税或政策倾斜的 1 个行业）
    pub protected_sector: Option<FirmSector>,
}

/// 企业股权归属（支持独立本地民企、跨星集团子公司、玩家 B 控股/参股）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirmOwnership {
    /// 控股母公司 ID（None = 独立本地公司；Some("player_corp") = 玩家 B 控股；Some(firm_id) = 国内某巨头控股）
    pub parent_entity: Option<String>,
    /// 玩家 B（垄断公司）持有股权万分比（0..10000 bp）
    pub player_corp_equity_bp: u16,
    /// 母公司（国内同业吞并者）持有股权万分比（0..10000 bp）
    pub parent_firm_equity_bp: u16,
    // 剩余 (10000 - player_corp - parent_firm) 归本地居民/行会（股息回流 Households）
}

/// 升级后的每星独立公司实体（8 个行业 × 每颗运营星 = 独立法人实体）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticFirm {
    pub id: String,              // 确定性唯一 ID: "firm:{planet_id}:{sector_key}"
    pub planet_id: String,
    pub sector: FirmSector,
    pub name: String,

    // 核心生产四要素（彻底取代离散 level 块！）
    pub capital_stock: Milli,    // 资本设备存量（持续通过 CapEx 投资增长，每月 1.5% 折旧）
    pub scale_bp: u32,           // 等效产能规模（由资本存量开方/次线性映射，便于 UI 显示如 3.4x）
    pub efficiency_bp: u32,      // 全要素生产效率 TFP（初始 10_000 = 1.00x，靠技改投资/母公司协同/学院提升至最高 25_000）
    pub labor_employed: i64,     // 本月实际雇佣劳动力（人）
    pub target_labor: i64,       // 目标岗位数

    // 财务与市场竞争状态
    pub cash: Milli,             // 内部独立现金余额（由 DomesticCorpPool 托管）
    pub debt_to_pool: Milli,     // 短期流动性欠款（破产/收购估值时扣除）
    pub inventory: Milli,        // 未售出的产成品缓冲库存（最多囤 2 个月，抑制盲目超产）
    pub subsidy_buff_months: u8,
    pub distress_months: u8,     // 连续亏损/资不抵债月数（>= 2 触发并购窗口，>= 4 强制重组）
    pub ownership: FirmOwnership,
    pub valuation: Milli,        // 后端纯整数实时估值（净资产 + 盈利倍数）

    // 月度产销与竞争力明细（直接投影到 UI 与 CLI）
    pub last_capacity_output: Milli, // 理论产能
    pub last_actual_output: Milli,   // 实际产出
    pub last_sales_volume: Milli,    // 竞得的实际销售配额
    pub last_sales_share_bp: u16,    // 占本国该行业总销量的市场份额（bp）
    pub last_unit_cost: Milli,       // 单位完全生产成本（MC）
    pub last_realized_price: Milli,  // 实际加权成交单价
    pub last_utilization_bp: u16,    // 产能利用率 / 产销率
    pub last_revenue: Milli,
    pub last_input_cost: Milli,
    pub last_wage_cost: Milli,
    pub last_depreciation: Milli,
    pub last_gross_profit: Milli,
    pub last_tax_rate_bp: u16,
    pub last_tax_paid: Milli,
    pub last_net_profit: Milli,
    pub last_dividend_paid: Milli,
    pub last_capex_invested: Milli,
    pub last_status: String,         // "领跑扩产" / "稳健盈利" / "竞争承压" / "滞销亏损" / "待收购重组" / "被控股运营"
}
```

### 收敛的新增 `SeatCommand`（Web UI 与 `sc-cli` 同构）
在已有 `SetSectorTax` / `SetCityConsumptionTax` / `SubsidizeFirm` / `SubsidizePlayerCorp` / `BuildImperialProject` / `StartEmpireWonder` 基础上，仅需新增 **3 个高杠杆命令**：
1. **`SetLocalIndustryPolicy { planet_id, import_barrier_bp, local_preference_bp, anti_takeover_shield, protected_sector }`**（领主直辖星可调；封臣贵族/流官总督 AI 同构调用同一函数！）
2. **`InvestInDomesticFirm { firm_id, stake_bp }`**（**玩家 B 专属**！买入某颗星球独立企业的股权，如 `2500 bp` 参股或 `5100+ bp` 控股收购，直接按估值从 `AccountId::Corp` 支付给原所有者/本地居民池，获得按月股息分红 + 控股后直供折扣与原料优先配额；若目标星球开启了 `anti_takeover_shield` 且属于恶意控股，会被地方保护令拦截，迫使玩家 B 游说领主或与贵族谈判！）
3. **`ToggleFirmSupplyContract { firm_id, enabled }`**（**玩家 B 专属**！与某家已控股或友好星球企业签订优先供货协议，每月直接把该公司产出的指定比例按出厂成本+微利优先供应给玩家 B 船坞仓库，绕过中间溢价！）

---

## 3. 核心数学模型、纯整数算法与 SFC 守恒不变量

### 3.1 连续储备上限 × 资本 × 效率 × 劳动力 生产函数（全 `i128` 定点整数）

定义整数平方根 `isqrt_i128(x)`（纯牛顿迭代，确定性无 `f64`）。

#### (A) 劳动力市场出清（按星球 `p`）
- 星球民用可雇劳动力：`L_avail = max(100, pop_pool.civilian_persons * (10000 - reserved_labor_bp) / 10000)`。
- 每家企业按资本存量决定期望岗位：`L_req_f = max(20, capital_stock_int * jobs_per_cap_unit / 1000)`。
- 总需求 `L_dem = sum_f(L_req_f)`。
- **内生本地工资率 `w_p`**（每千人月薪，基准 `W_base = 80 Cr / 1000人`）：
  - 紧缺比 `rho_bp = clamp(L_dem * 10000 / L_avail, 4000, 22000)`。
  - `w_p = W_base * (6000 + rho_bp * 4000 / 10000) / 10000`（人手过剩最低 0.76x 基准薪，抢人紧缺最高涨至 1.48x 基准薪！）。
- **劳动力分配**：若 `L_dem <= L_avail`，每家企业满员 `L_f = L_req_f`；若人手不足（`L_dem > L_avail`），按**企业竞争加权支付意愿** `Weight_f = L_req_f * (efficiency_bp + profit_margin_bonus)` 比例分配劳动力！高效盈利企业能抢到工人，低效血汗工厂招不到人自动开工不足！

#### (B) 连续自然储备上限与递减因子 `EndowMult_bp`
1. **可消耗采掘业（`Mining`, `RareGas`）**：
   - 设当前总采掘企图 `Q_try`，剩余可采储量 `R_rem`，初始上限 `R_cap`，品位 `G_bp`。
   - **储量健康比** `r_bp = clamp(R_rem * 10000 / max(1, R_cap), 500, 10000)`。
   - **递减曲线（避免突然悬崖跌零，体现深层开采难度爬升）**：
     `Depletion_bp = 3500 + 6500 * isqrt(r_bp * 10000) / 10000`（储量 100% 时 1.00x，储量剩 25% 时降至 0.675x，储量快枯竭时降至 0.35x 但仍可靠高效率深挖，且单月最大采掘量严格 `<= R_rem / 12` 防止一月挖空！）。
   - 同时引入**星球月度开采承载软顶 `Cap_month = R_cap / 240`**（约 20 年满载储量上限）：若某星矿业资本堆得远超自然储量上限，利用次线性软顶 `Q_eff = Q_raw * Cap_month / (Cap_month + Q_raw / 2)` 自动触发**边际收益递减**——逼迫资本流向新殖民的富矿星，而不是在母星无限叠砖！
2. **可再生上限业（`EnergyGrid`, `AgriFood`）**：
   - 不消耗永久储量，但受星球**承载上限 `Pot_cap`**（如母星能源上限 260/月、生态农业上限 220/月，随星球气候/轨道设施浮动）严格约束：
     `Q_eff = Q_raw * Pot_cap / (Pot_cap + Q_raw * 6000 / 10000)`，天然满足 `Q_eff < Pot_cap / 0.6` 且越接近极限每多投 1 单位资本的新增产出越低！
3. **加工制造与消费业（`HeavyAlloy`, `HiTech`, `LightConsumer`, `LuxuryAtelier`）**：
   - 无自然储量硬顶，受**柯布-道格拉斯定点整数合成** `Scale_eff = isqrt(K_scaled * L_scaled)` 决定产能，并严格受上游中间品供给与劳动力上限约束。

#### (C) 最终理论产能 `Q_cap_f` 与单位边际成本 `MC_f`
- 资本-劳动合成核心（近似 $K^{0.5} L^{0.5}$ 纯整数实现）：
  `KL_factor = isqrt_i128(capital_milli * labor_factor_milli)`（单位 `Milli`）。
- 效率与基建乘数：`Prod_bp = efficiency_bp * infra_mult_bp / 10000 * subsidy_mult_bp / 10000 * grade_bp / 10000`（其中领主修的 `PlanetaryLogisticsGrid` 与 `ImperialAcademy` 直接提升本地 `infra_mult_bp` 与月度 `efficiency_bp` 成长！）。
- `Q_cap_f = apply_endowment_cap(KL_factor * base_yield * Prod_bp / 10000)`。
- **单位完全成本 `MC_f`（精确到 `Milli`）**：
  `MC_f = (Input_cost_per_unit + Wage_cost_total / Q_cap_f + Deprec_cost_total / Q_cap_f)`
  其中设备折旧固定为 `capital_stock * 150 / 10000`（1.5%/月）。注意：矿脉枯竭或效率低下会使 `Q_cap_f` 变小，从而把固定折旧和工资摊高，导致 `MC_f` 飙升、在市场上失去竞争力！

---

### 3.2 国内自由竞争、销量配额分配与价格发现

对帝国 `polity_id` 内的每一种商品 `c`（上游 4 种先清，再清中游 4 种，再清下游 2 种，形成严格 DAG 闭环）：
1. **需求侧聚合**：
   - 将总需求按**需求所在星球 `p`**拆分为 `D_local[p]`（本星居民消费 + 本星下游企业中间品需求 + 本星基建/船坞需求）与 `D_central`（帝国舰队/奇观/出口需求）。
2. **企业竞价报价（Delivered Offer Price）**：
   - 企业 `f`（位于星球 `p_f`）向目标星球 `p_d` 供货的等效竞争报价为：
     `Offer(f -> p_d) = MC_f * (10000 + target_markup_bp) / 10000 + hop_dist(p_f, p_d) * Freight_per_hop + Barrier(p_f != p_d ? p_d.import_barrier_bp : 0)`
   - 其中 `target_markup_bp` 为企业按库存压力动态调节的加价（存货积压时降价至 `+3%` 抛售清仓；满产紧俏时提价至 `+22%` 赚取超额利润！）。
3. **两层竞争配额出清（O(P × F) 极速，P≤15 颗运营星时每商品仅 ~100 次整数算术）**：
   - **第一层（地方保护优先配额）**：若目标星 `p_d` 设置了 `local_preference_bp > 0` 且本星存在该行业企业 `f_local`，则 `D_local[p_d] * local_preference_bp / 10000` 的份额强制优先由 `f_local` 承接（上限为 `f_local` 可供货量），结算价取 `max(P_dom, Offer(f_local -> p_d))`——注意：**地方保护真能保住本地弱企销量，但代价是本星居民与下游企业被迫高价买单，压低本星消费与下游竞争力！**
   - **第二层（国内统一竞争市场配额）**：剩余全部需求 `D_pool` 在帝国所有仍有余量的同类企业中按**竞争权重**分配：
     `Score_f = Available_f * 1_000_000 / ((Offer_f / P_ref)^3)`（纯整数立方反比竞争弹性 $\gamma = 3$！）。
     - 举例：若星球 A 富矿公司成本 1.60，星球 B 贫矿公司成本 2.40（高 50%），则单位产能竞争权重比为 $(2.4/1.6)^3 = 3.375 : 1$！富矿高效企直接拿走 ~77% 订单满产暴赚，贫矿高税企仅拿到 ~23% 订单滞销亏损！
   - 对超出单个企业可供货量 `Available_f` 的配额做 2 轮水满溢出重分配（Water-filling），确保高效企业满产吃饱后溢出订单才轮到次优企业！
4. **市场清算价与利润核算**：
   - **国内市场基准价 `P_dom(c)`**：向**加权边际成交价 × 供需压力因子**（`clamp(D_total / Supply_total, 0.72, 1.45)`）按 35% 步长平滑收敛（保留上下界 `[0.45 * base, 3.2 * base]` 防死锁）。
   - 每家企业按实际竞得销量 `Q_sold_f` 确认营收 `Rev_f = Q_sold_f * RealizedPrice_f`；未售出部分最多保留 `0.5 * Q_cap_f` 进入 `inventory`，超出部分则直接缩减当月开工率（不白白浪费上游原料，但固定工资与设备折旧照付 -> 真实反映产能过剩亏损！）。
   - **利润分配**：
     - `GrossProfit = Rev - InputCost - WageCost - Depreciation`
     - 若 `GrossProfit > 0`：缴纳行业公司税 `Tax = GrossProfit * effective_sector_tax_bp / 10000`；税后净利 `Net = GrossProfit - Tax`；**30% 派发股息**（按股权分给本地 `Households`、控股母公司现金、玩家 B `AccountId::Corp`！），**70% 留存至 `firm.cash`** 用于扩产与吞并！
     - 若 `GrossProfit <= 0`：免缴所得税，净亏从 `firm.cash` 扣除；若 `firm.cash` 不足以支付工资/原料，先向国内企业资金池借入短期流动性（计入 `debt_to_pool`，严守 `cash >= 0`），并递增 `distress_months += 1`！

---

### 3.3 企业自主 CapEx 再投资与相互吞并（M&A）状态机

1. **自主 CapEx 决策（每月月结）**：
   - 若企业盈利且产能利用率 `>= 78%` 且 `firm.cash > 2.2 * monthly_opex`：
     - 若本星储备/承载利用率 `< 75%` 且 `capital_stock` 低于最优规模：投入盈余现金的 45% 进行**扩产投资（Scale CapEx）**，增加 `capital_stock`，并向国内市场注入真实工业品需求（`alloys`, `composites`, `minerals`），把钱真正花到产业链中！
     - 否则（逼近自然储备上限或劳动力吃紧时）：投入盈余现金的 40% 进行**效率技改（Efficiency CapEx）**，提升 `efficiency_bp`（边际成本递减，单次 +150..+350 bp，上限 25,000 bp）——完美实现“矿快挖完/人手不够时自动转向自动化与提效”！
   - 若企业连续滞销（利用率 `< 45%`）且亏损：停止投资并自动**缩容变现**（资本自然折旧加速 +3%/月，缩减目标岗位释放劳动力给本星其他盈利行业！）。
2. **国内企业相互吞并（M&A）机制**：
   - **触发条件**：
     - 标的企业 `target` 满足 `distress_months >= 2` 或（效率落后行业均值 >20% 且现金偏紧），且**未被目标星的 `anti_takeover_shield` 保护**；
     - 收购方 `buyer` 为同国同行业的独立头部盈利企业（`ownership.parent_entity.is_none()`），现金 `>= 1.35 * buyout_price`，且收购后该集团在本国该行业的合计市场份额 `<= 6500 bp`（**65% 反垄断硬顶**，保证永远不会坍缩成无竞争死水！）。
   - **估值公式**：`Valuation = max(120 Cr, 0.70 * capital_stock + cash - debt_to_pool + 12 * max(0, last_net_profit))`；困境折扣价 `buyout_price = Valuation * 7500 / 10000`。
   - **吞并后效果**：
     - `buyer.cash -= buyout_price`；原股东按持股比例获得并购款（居民归 `Households`，若玩家 B 持有少数股权则自动按比例回款至 `AccountId::Corp`！）；
     - `target.ownership.parent_entity = Some(buyer.id)`，`parent_firm_equity_bp = 7000`（控股 70%）；
     - **经营协同**：母公司向子公司注资清偿短期 `debt_to_pool`，并在之后每月向子公司输出技术管理溢出（`target.efficiency_bp` 每月向 `buyer.efficiency_bp` 收敛 10%），同时子公司税后股息的 70% 回流母公司现金池，增强巨头跨星竞争力！
   - **玩家 B 收购/参股（`InvestInDomesticFirm`）**：
     - 玩家 B 可直接花 `AccountId::Corp` 现金买入任意未开启反收购令（或仅参股 ≤49% 不触发反恶意收购拦截！）的国内企业股权；
     - 控股（`>= 51%`）后，玩家 B 不仅每月拿 51%–100% 股息，还能开启**优先直供协议**（把该矿企/合金厂的产出按出厂成本+5%优先直供船坞，彻底摆脱市场涨价掐脖子！），且可将企业闲置现金定向升级效率！

---

### 3.4 严格的 SFC 资金守恒表（I1–I5 100% 闭环）

| 资金流 | 借方（流出 `AccountId`） | 贷方（流入 `AccountId`） | 说明 |
|---|---|---|---|
| 居民发薪 | `DomesticCorpPool(P)` | `Households(P)` | 8 类企业月度工资总额 |
| 居民消费（税前） | `Households(P)` | `DomesticCorpPool(P)` | 居民向国内企业购买民生/粮食/能源/奢侈品 |
| 城市消费税 | `Households(P)` | `Polity / NobleHouse / Gov` | 按单星城市消费税率直接征缴（信用币） |
| 行业公司税 | `DomesticCorpPool(P)` | `Polity / NobleHouse / Gov` | 按 8 类行业税率与治理体制（直辖/封臣/总督）征缴 |
| 居民股息 | `DomesticCorpPool(P)` | `Households(P)` | 归本地民股的税后分红 |
| 玩家 B 控股股息 | `DomesticCorpPool(P)` | `Corp(player)` | 玩家 B 持有国内企业股权的月度现金分红 |
| 玩家 B 收购股权 | `Corp(player)` | `Households(P)` / `DomesticCorpPool(P)` | 收购民股入 `Households`，增资扩股入 `DomesticCorpPool` |
| 领主补贴企业 | `Polity(P)` | `DomesticCorpPool(P)` | 同步增加 `firm.cash += amount`（I5 守恒） |
| 领主基建/奇观/舰队补给 | `Polity(P)` | `DomesticCorpPool(P)` | 领主纯信用币支出，同时向国内市场注入真实物资需求 |
| 企业间中间品与内部并购 | `DomesticCorpPool(P)` 内部划转 | `DomesticCorpPool(P)` 内部划转 | `firm_a.cash -= x; firm_b.cash += x`，总池净额 0 变动！ |
| 玩家 B 市场买卖 | `Corp(player)` ↔ `DomesticCorpPool(P)` | 同左 | 玩家 B 在国内市场消费实体物资 |

**I5 子账守恒**：每个月结前后均断言 `sum(f.cash for f in polity_firms) + polity.domestic_pool_reserve == ledger.balance(DomesticCorpPool(P))`，彻底杜绝账实漂移！

---

## 4. 关键风险、边界陷阱与逃生舱

1. **风险 1：开局单星闭环断链或现金枯竭死循环**
   - *陷阱*：开局只有首都 1 颗星、星际市场关闭；若 `DomesticCorpPool` 初始现金不够发首月工资，或居民工资不足以支撑下游消费，会立刻引发滞销 -> 裁员 -> 工资暴跌 -> 全面通缩。
   - *逃生舱*：首都 8 家初创企业按闭环精确配平 `capital_stock` 与启动 `cash`（总和严等于 `DomesticCorpPool` 期初余额 8,000 Cr）；居民账户初始余额 14,000 Cr 作为消费蓄水池；企业间上游原材料优先按本星闭环出清，确保 Day-0 零外部市场也能稳态正利润运转。
2. **风险 2：母星矿脉枯竭导致全帝国工业瘫痪**
   - *陷阱*：若首都矿产储量太小，玩家还没殖民第 2 颗星就挖干了。
   - *逃生舱*：首都星矿产初始储量按至少 **40 年（480 个月）** 正常消耗规模配置，且枯竭曲线下限保底 `0.35x`（深层贫矿仍可开采但单位成本升高，自然驱动领主向富矿边疆扩张殖民，而非直接“归零死档”）。
3. **风险 3：单一超级巨头吞并全帝国导致 100% 垄断死水**
   - *陷阱*：强企吞并弱企滚雪球后，全行业只剩 1 家垄断巨头，竞争机制消失。
   - *逃生舱*：硬编码 **65% 行业反垄断份额上限** + 允许被关闭/空缺星球在市场盈利缺口 `> 25%` 且现金充裕时由本地商会**新设挑战者民企（Entrepreneurial Entry）**，保持竞争活力。
4. **风险 4：跨星竞争权重幂律计算 `i64` 溢出**
   - *陷阱*：`(Offer_f / P_ref)^3` 与 `Available_f`（`Milli`）相乘若用 `i64` 必然溢出。
   - *逃生舱*：全部竞争得分采用归一化比值 `ratio_bp = clamp(Offer_f * 10000 / max(1, P_ref), 3500, 30000)`，再在 `i128` 下计算 `score_f = (avail_raw as i128) * 10_000_000_000_000 / ((ratio_bp as i128).pow(3))`，完全无溢出风险且单调严格有序。
5. **风险 5：地方保护壁垒导致玩家 B 或领主陷入信息过载**
   - *陷阱*：每星 8 企 × 10 星 = 80 家企业，如果全摊在屏幕上会让玩家崩溃。
   - *逃生舱*：UI 分两层展示——**星球视图**默认只聚焦当前选中星球的 8 家独立企业（清清楚楚看市占率、成本、利润、持股/归属、税率、保护令）；**帝国行业总览 / 玩家 B 寻源投资台**按 8 个行业折叠展示跨星排名（标出“全帝国成本最低领跑者”与“困境可收购标的”），让决策一眼聚焦！

---

## 5. 待验证的关键数值与机制不确定项

1. **竞争弹性指数 $\gamma$ 的最佳取值（2 vs 3 vs 4）**：$\gamma=2$ 时低效企业仍能混到较多份额、吞并太慢；$\gamma=4$ 时微小成本差就会让边疆新企瞬死。需在 120 月无头测试中验证 $\gamma=3$ 下的自然分化速率。
2. **矿产枯竭速度与边疆殖民节奏匹配**：母星储量按 40 年还是 25 年设定更能制造“中期必须向外开疆拓土”的战略张力，而不至于前期劝退？
3. **跨星运费斜率（`Freight_per_hop`）与地方保护壁垒（`0..25%`）的均衡点**：运费过高会退化成各星孤岛无竞争；运费过低会让首都巨头瞬间碾碎所有边疆新星企业。
4. **玩家 B 控股国内企业后的直供定价机制**：直供价按 `MC * 1.05` 还是 `dom_price * 0.85` 更不容易出现“玩家 B 掏空子公司把亏损甩给少数股东”的套利漏洞？
5. **贵族 / 总督 AI 启用地方保护的频率**：需要避免所有 AI 封臣无脑拉满 25% 壁垒把帝国市场割裂成死潭，应当只有当本星支柱企业市占率下滑或亏损时才动态开启地方保护。

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

- **Phase 1（本轮核心落地 — Rust 内核）**：
  1. 在 `types.rs` 落地 `PlanetResourceEndowment`、`LocalIndustryPolicy`、`FirmOwnership` 及升级后的 `DomesticFirm`（含连续资本/规模/效率/劳动力/市占率/销量/估值/控股字段），彻底取代离散挖矿区划驱动逻辑。
  2. 在 `planetary.rs` 实现纯整数 4 因子生产函数、星球劳动力竞价出清、国内两层竞争销量配额出清、自主 CapEx 投资、跨星同业 M&A（含 65% 反垄断护栏与 I5 子账守恒）、以及贵族/总督地方保护 AI。
  3. 新增 3 个 `SeatCommand`（`SetLocalIndustryPolicy`, `InvestInDomesticFirm`, `ToggleFirmSupplyContract`），全量接入 `RoomActor`、`projection.rs` 与 `sc-cli`。
- **Phase 2（本轮同步落地 — Web UI & `sc-cli`）**：
  1. 领主「星球税政与企业」面板：展示连续自然储备上限进度条、本地劳动力与工资、8 家独立企业的市占率/产销率/成本/利润/控股徽章/调税与资助、地方保护政策开关、市政基建与宫殿奇观、玩家 B 补贴。
  2. 玩家 B「国内市场与企业并购」面板（集成入「含税供应链」与独立子区）：跨星企业竞争力排行、一键股权投资/控股收购、开启直供协议、以及星际市场外交门控。
- **可量化验收门禁**：
  1. `cargo test --workspace` 100% 通过（0 warning），新增单元测试覆盖：连续储备递减、跨星低成本企业抢占高销量配额、地方保护令生效且抬高本星成本、强企自动吞并困境同行、玩家 B 参股/控股拿股息与直供、星际市场未签条约前硬拦截。
  2. **120 月多核无头仿真**：`world.ledger.verify_invariants()` + `I5` 企业现金子账 100% 恒等；开局单星 0 欠薪稳定运行；多星后自然涌现跨星市占分化、至少 1 起自主 M&A 或地方保护事件，物价不爆炸不归零。
  3. 双通道 live QA：通过 `sc-cli` 与 `ego-browser` 实时同步验证领主调税/地方保护 + 玩家 B 收购企业 + 浏览器零刷新同步。
