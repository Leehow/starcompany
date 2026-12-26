-- StarCompany V2 热重载宏观规则配置 (`scripts/rules/v2_rules.lua`)
-- 严禁在日级循环中调用；仅在服务启动加载或点击「热重载 Lua 规则」时由 Rust 解析并推送到房间。
-- 所有数值均为确定性整数（bp = 万分比，10000 = 100%；milli = 千分比，1000 = 1.0）。

return {
  procurement_horizon_days = 360, -- 舰队采购财政规划期（12个月；战时紧急增援保底270天，中大型按服役年限自然延伸）
  merchant_capacity = 120, -- 初始民间商船队单航次总载量，0 表示无基础运力
  yard_pay_share_bp = 6500, -- 船坞与车间开支中工资占比
  bond_months = 24, -- 发行时锁定期限与月息
  bond_coupon_bp = 100,
  -- ==================== Victoria 3 分层税制 ====================
  -- 人头/土地税 5 档税率（VeryLow / Low / Medium / High / VeryHigh）
  poll_tax_rates_bp = { 600, 1000, 1500, 2200, 3000 },

  -- 人头/土地税 5 档对星球幸福度的线性修正（bp）
  poll_tax_happiness_bp = { 800, 300, 0, -600, -1400 },

  -- 进/出口关税 3 档矩阵（Encourage / Balanced / Protect）
  -- 进口：-1000 bp (10% 补贴) / +1000 bp (10% 关税) / +3000 bp (30% 保护性高关税)
  tariff_import_bp = { -1000, 1000, 3000 },
  -- 出口：-500 bp (5% 退税鼓励外销) / +1000 bp (10% 关税) / +3000 bp (30% 限制外流保内供)
  tariff_export_bp = { -500, 1000, 3000 },

  -- ==================== 帝国宪章反避税与企业税制 ====================
  -- R&D 月度税前抵扣上限（占公司总毛利的 bp，超额结转 12 月）
  rd_deduction_cap_bp = 3000,
  -- 最低替代税 AMT 下限（占国单军购收入的 bp）
  amt_state_rev_bp = 200,

  -- ==================== CK 世袭贵族与流官总督治理 ====================
  -- 家督传承区间（月）：默认 24-36 月（均值 30 月），120 月标准局中位数传承 >= 3 次
  noble_handover_min_months = 24,
  noble_handover_max_months = 36,
  -- 世袭贵族每代均衡忠诚衰减因子（7800 = 0.78x）
  noble_loyalty_decay_bp = 7800,

  -- 流官总督标准任期（月，24-30 月标定均值 27）
  gov_term_months = 27,
  -- 奥尔森预期视界标定常数 H_0（月）：s = clamp(greed + 120*min(d,6) + floor(2400*H0/(H+H0)) - deterrence, 600, 4200)
  gov_olson_h0 = 18,
  -- 合法抄家追缴上限比例（bp，6500 = 65% of proven_illicit，确保「养肥再抄」净 ROI < 0）
  gov_purge_recovery_bp = 6500,
  -- 皇室直辖领地上限（1 = 仅首都母星免超限惩罚，首都兴建行政官邸可 +1；超限强迫分封/派总督）
  direct_domain_base_limit = 1,
  -- 每超限 1 颗直辖星，所有非首都直辖星征税效率额外扣除（bp，2000 = -20%）
  over_domain_tax_pen_bp = 2000,
  -- 每超限 1 颗直辖星，非首都直辖行政维持费倍率增量（bp，8500 = +85%）
  over_domain_admin_mult_bp = 8500,

  -- ==================== 军事征兵、贸易门与物流 ====================
  -- 每月单星最高征兵上限（占该星总人口的 bp，150 = 1.5%）
  max_monthly_draft_bp = 150,
  -- 跨星区贸易门双向稳价泄压区间（相对于基准价的 bp：0.70x .. 1.65x）
  trade_gate_floor_bp = 7000,
  trade_gate_ceil_bp = 16500,
  -- 国际市场/跨星区单跳物流运费（Milli，120 = 0.120 贸易额/单位）
  shipping_cost_per_hop_milli = 120,

  -- ==================== 经济政策、星球战争疲劳与战争目标 ====================
  -- 实际税后购买力下降转月度疲劳权重（bp，2800 = 购买力腰斩约 +1400 bp/月）
  policy_fatigue_pp_weight_bp = 2800,
  -- 民生短缺每类标签月度疲劳增量（bp）
  policy_fatigue_shortage_bp = 125,
  -- 战斗伤亡占总人口比例转月度疲劳权重（bp）
  policy_fatigue_casualty_weight_bp = 12000,
  -- 战争状态下对已有负担的放大倍率（bp，2500 = +25%）
  policy_fatigue_war_amp_bp = 2500,
  -- 压力缓解后每月的疲劳自然消退值（bp）
  policy_fatigue_recovery_bp = 300,
  -- 触发骚乱风险的星球疲劳阈值（bp）
  policy_unrest_threshold_bp = 4500,
  -- 骚乱/罢工/破坏/叛乱事件后的冷却月数
  policy_unrest_cooldown_months = 3,
  -- 出生队列进入劳动力的年龄滞后月数
  policy_birth_workforce_lag_months = 18,
  -- 满疲劳（10000 bp）时的最大生育率下降比例（bp，8000 = -80%）
  policy_fatigue_birth_penalty_bp = 8000,
  -- 战争支持度普通日变化上限（上升 / 下降，bp/日）
  war_support_daily_gain_cap_bp = 15,
  war_support_daily_decay_cap_bp = 10,
  -- 战斗伤亡对战争支持度目标值的拖累权重（bp）
  war_support_casualty_drag_bp = 4000,
  -- 反攻阶段防守方改设战争目标的即时支持度冲击（bp）
  war_goal_switch_annex_shock_bp = 1800,
  war_goal_switch_vassalize_shock_bp = 1200,

  -- ==================== Phase 4-5 慢节奏上限、专注度天花板与指标达标定代 ====================
  -- 地方船厂相对同级 T3 标准底盘的绝对加成封顶（bp，18500 = 1.85x，严禁跨代递归复利）
  regional_yard_max_boost_bp = 18500,
  -- 贵族/总督星球加入地下同盟的不满度阈值（bp，5000 = 50%）
  pact_join_grievance_bp = 5000,
  -- 虚空生物虫群靠生物质追加孵化战群的最小冷却间隔（日）
  void_swarm_wave_cooldown_days = 120,
  void_swarm_scale_cap_bp = 3550,
  -- 主力舰/泰坦级订单是否启用分阶段滚动托管结算（RollingMilestone）
  rolling_milestone_capital_enabled = true,
  -- 6 线平摊全能型大厂的渐近工程效率参考上限（bp，11450 = +14.5%，对应 Gen.3 成熟工业级）
  rd_generalist_ceiling_bp = 11450,
  -- 高专注 + 全银河实装飞轮的单点顶尖专精厂理论物理上限（bp，13400 = +34.0%，对应 Gen.6 极值）
  rd_specialist_ceiling_bp = 13400,
  -- 客观工程品质因数（FoM）达标定代线：跨过即分别认定为 Gen.2 / Gen.3 / Gen.4 / Gen.5 / Gen.6（路线不限）
  rd_gen_metric_thresholds_bp = { 10650, 11300, 11950, 12600, 13150 },
  -- 真实慢节奏造船工期全局倍率（bp，10000 = 1.0x 基准慢节奏：小型数月~半年、中型 3-6 年、大型 14-18 年、泰坦 110-160 年）
  ship_build_time_scale_bp = 10000,

  -- ==================== 强制陆军登星、三维多甲板跳帮与四阵营多危机导演 ====================
  -- 有运营星球的星系拆星堡仅获轨道制空权，必须靠陆军登陆攻陷地表才确立全面占领
  require_ground_invasion_for_operational_planets = true,
  -- 多危机编排模式："staggered"（默认错峰）| "concurrent"（并发高压）| "sandbox"（无限制）
  crisis_mode = "staggered",
  -- 危机导演最大半槽上限（虫潮=2、大型野生远征=2、织星奇袭=1，默认 4 = 最多 2 条主力战线）
  max_crisis_half_slots = 4,
  -- 四大野生阵营开放大型远征的起始月份（96 = 第 8 年）
  wild_expedition_start_month = 96,
}
