-- StarCompany V2 热重载 AI 战略效用权重 (`scripts/ai/v2_ai.lua`)
-- 仅在开局加载、月结 1 日刷新或热重载时读取；日级战术反应器 `react_daily` 严格 0 Lua 调用。
-- 全部字段为确定性整数（bp = 万分比，milli = 千分比）。

return {
  -- ==================== 垄断公司 AI 权重 ====================
  -- 军购 RFQ 报价相对 BOM 估算成本的目标加成（12200 = 1.22x）
  corp_rfq_markup_bp = 12200,
  -- 每月最多动用现金的多少比例进行关键原料补库（2500 = 25%）
  corp_restock_cash_bp = 2500,
  -- 扩建船坞泊位的最低现金门槛（Milli，12000000 = 12000 贸易额）
  corp_expand_cash_milli = 12000000,

  -- ==================== 太空领主 AI 权重 ====================
  -- 每拥有 1 个星系的目标常备战舰数（bp，15000 = 1.50 艘/星系）
  lord_ships_per_system_bp = 15000,
  -- 执行宣称/殖民/分封前必须保留的国库安全垫（Milli，800000 = 800 贸易额）
  lord_treasury_floor_milli = 800000,
  -- 距首都 >= 该跳数的直辖宜居星优先分封为世袭贵族领
  lord_enfeoff_min_hops = 2,
  -- 距首都 >= 该跳数的直辖星优先委派流官总督
  lord_gov_min_hops = 3,
  -- 领主 AI 进攻倾向系数（bp，10000 = 基准）
  lord_aggression_bp = 10000,
  -- 发起宣战所需的最小相对舰队战力比（bp，13500 = 1.35x）
  war_strength_ratio_bp = 13500,

  -- ==================== 列强 AI 帝国权重 ====================
  -- 列强 AI 进攻倾向系数（bp，11500 = 略高于领主基准，制造边疆压力）
  rival_aggression_bp = 11500,
  -- 列强 AI 边疆宣称扩张偏好系数（bp，11000 = 1.10x）
  rival_expansion_bp = 11000,

  -- ==================== 关税调控与征兵利用率 ====================
  -- 当国内价 < 国际价 * (tariff_protect_ratio_bp / 10000) 时上调进口保护关税
  tariff_protect_ratio_bp = 8800,
  -- 兵员紧缺时 AI 动用当月征兵上限的比例（bp，8000 = 80%）
  ai_draft_utilization_bp = 8000,

  -- ==================== Phase 4-5 专精研发安全线与流官/分封偏好 ====================
  -- 公司 AI 暂停支付月度科研经费的最低现金警戒线（Milli，550000 = 550 贸易额）
  corp_rd_pause_cash_milli = 550000,
  -- 公司 AI 全额投入王牌专精领域的充裕现金线（Milli，1400000 = 1400 贸易额）
  corp_rd_full_cash_milli = 1400000,
  -- 主权 AI 在中近环（<=3跳）委派流官总督相对封建分封的治理估值偏置（bp）
  gov_vs_fief_bias_bp = 1800,
}
