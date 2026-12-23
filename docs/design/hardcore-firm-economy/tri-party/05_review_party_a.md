# Party A 盲对抗红队审查 (`05_review_party_a.md`)

## 1. 总体结论

**`REVISE_BEFORE_IMPLEMENT`**
`04_merged_design_v1.md` 的经济学骨架、纯整数四因子生产函数、软竞争配额出清、M&A 状态机与地方保护政经联动设计扎实且直击痛点，但存在 **3 个 `BLOCKER` 级实装漏洞**（星球易主/叛乱时的 `DomesticCorpPool` 子账与股权漂移、玩家 B 日内现货买卖与企业成品库存的双重扣减/虚空造货漏洞、以及 `DomesticCorpPool` 内部资金拆借 `debt_to_pool` 打破 I5 非负约束）与 **2 个 `MAJOR` 级平衡/体验风险**，必须先在 `06_final_design.md` 精确修补后再开工编码。

---

## 2. 分级缺陷清单

### [BLOCKER-A1] 星球被战争占领/割让或贵族武装叛乱时，`DomesticCorpPool` 子账（I5）与跨国股权会直接撕裂！
- **位置**：§2.1 `DomesticFirm.cash`、`FirmOwnership` 与 §3.3 `I5` 子账守恒。
- **失效推演（Step-by-step Trace）**：
  1. 帝国 A 的星球 `P2` 原本归属 `Polity A`，其 8 家企业合计 `firm.cash = 1,800 Cr`，全部托管在 `AccountId::DomesticCorpPool("empire_0")` 下。
  2. 战争爆发，帝国 B 占领或吞并了星球 `P2`（`pl.owner_polity` 变更为 `"empire_1"`），或者 `P2` 贵族发动叛乱。
  3. 月结校验 `I5`：`sum(f.cash for f in empire_0)` 突然少了 `1,800 Cr`，而 `AccountId::DomesticCorpPool("empire_0")` 账面余额还多着 `1,800 Cr`；同时 `empire_1` 的 `sum(f.cash)` 凭空多了 `1,800 Cr` 而 `DomesticCorpPool("empire_1")` 账面少 `1,800 Cr` -> **两个帝国同时触发 `I5` 守恒崩盘**！
  4. 此外，若 `P2` 某企原由帝国 A 首都某母公司控股，割让后跨国母子关系继续在 `DomesticCorpPool` 内部做无账本划转，会直接破坏两国之间的 SFC 守恒！
- **精确修复方案**：
  1. 封装唯一的星球易主钩子 `transfer_planet_corporate_pool(world, planet_id, from_polity, to_polity)`：
     - 将该星全部 8 家企业的 `firm.cash` 合计 `sum_cash` 通过 `world.ledger.transfer(DomesticCorpPool(from), DomesticCorpPool(to), sum_cash, ...)` 原子划转；
     - 若某企母公司属于原国（跨国割裂），自动清除 `parent_firm_bp` 并归还本地民股（战时没收/国有本地化），彻底杜绝跨国同池静默划转！
  2. 叛乱期间星球仍属 `owner_polity` 的领土（只是战时封锁停产或独立税收），资金池不跨国移动，彻底守住 `I1–I5`。

### [BLOCKER-A2] 玩家 B 日内现货买卖（`MarketTrade`）与月结企业成品库存脱钩，存在“虚空变货”或“双卖同一批库存”漏洞！
- **位置**：§2 日结/月结分工、§3.2 需求队列与 `vic3_economy::execute_corp_market_trade`。
- **失效推演**：
  1. 现有 `execute_corp_market_trade(..., "domestic", "buy", "alloys", 100)` 从 `OwnerId::Market(pid)` 或直接按国内价扣 `Corp -> DomesticCorpPool` 给玩家 B 发货，**并没有扣减具体哪家国内合金企业的 `output_inventory` 或增加具体哪家企业的 `firm.cash`**！
  2. 如果月结时 `DomesticFirm` 又把全部 `output_inventory` 按市场需求卖了一遍，同一批合金就被**既卖给了玩家 B 又卖给了国内市场**（实物不守恒！），且 `DomesticCorpPool` 多收了玩家 B 的货款却没分给任何 `firm.cash`，直接打破 `I5`！
- **精确修复方案**：
  1. 建立统一的**国内企业实时库存清分器 `route_domestic_spot_trade(world, polity_id, side, res, qty)`**：
     - 玩家 B 日内在国内市场 **买入（`buy`）** 某商品时：直接从本国按到岸价排序的国内同行业企业 `output_inventory` 中按顺序扣减真实成品库存（无足够国内企业库存则明确返回报错或按实际可买上限成交，绝不虚空印货！），并将实收货款按各企业成交额实时记入各 `firm.cash += rev_f` + `firm.last_revenue += rev_f` + `firm.last_sales_volume += qty_f`，同时 `world.ledger.transfer(Corp, DomesticCorpPool, total_cost)`——**日内即时成交与 `I5` 100% 比特级同步**！
     - 玩家 B 日内在国内市场 **卖出（`sell`）** 某商品时：按国内价由本国该商品相关企业池或 `domestic_pool_reserve` 承接，货品进入 `OwnerId::Market(pid)`（并在下月优先作为国内低价缓冲供给卖给下游企业与居民），资金 `DomesticCorpPool -> Corp` 同步扣减 `domestic_pool_reserve`（若储备不足则按现金上限成交）。
  2. 同样，领主基建/奇观/舰队自动补给的信用币采购也必须走**同一套实库存与 `firm.cash` / `domestic_pool_reserve` 记账接口**，确保零幽灵资金、零幽灵库存！

### [BLOCKER-A3] `debt_to_pool` 无真实放贷账户来源，容易在企业亏损时制造虚空现金！
- **位置**：§2.1 `DomesticFirm.debt_to_pool` 与 §3.1 工资硬约束。
- **失效推演**：
  1. 如果企业 `cash = 50`，工资要 `120`，如果代码为了发工资写 `debt_to_pool += 70` 并把 `120` 从 `DomesticCorpPool` 转给 `Households`，那多出来的 `70` 实际上是偷花了**其他盈利企业存放在 `DomesticCorpPool` 里的现金**！
  2. 一旦亏损企业倒闭，`DomesticCorpPool` 里的真金白银已经少于剩余健康企业的 `sum(firm.cash)`，直接引发 `I5` 崩盘和挤兑！
- **精确修复方案**：
  - **彻底删除虚空透支 `debt_to_pool`！**
  - 严守 Codex 的硬现金约束：每家企业只能花自己账面真实的 `firm.cash`（以及显式记入 `polity.domestic_pool_reserve` 的专项周转金贷款，且放贷时必须实时扣减 `domestic_pool_reserve -= loan; firm.cash += loan`）。如果 `firm.cash` 不够发满额工资，按现金比例缩减开工与实际雇佣人数（`L_f` 缩容），员工自动回流星球民口池（表现为失业率上升，触发贵族/总督减税补贴或被强企收购！）。这样 `firm.cash >= 0` 且 `sum(firm.cash) + domestic_pool_reserve == ledger.balance(DomesticCorpPool)` 在每一行代码之后都**绝对恒等**！

---

### [MAJOR-A1] 财政自动公共服务回流（3% 国库）可能削弱领主“主动消费”的决策感
- **位置**：§3.3 防封闭经济通缩回流护栏。
- **问题**：只要国库 `> 1500` 就无条件抽 3% 发给居民，玩家会感觉“怎么我什么都没点，国库每月莫名其妙少钱了，或者我不花钱经济也自己涨”。
- **修复**：改为**可理解、有明确名称且温和的“基础公共治理开支”**（或者仅当 `Households` 现金覆盖率 `< 3` 个月居民基础消费且国库盈余充足时触发“民生救济/市政公共雇佣”托底，并在财政明细清晰列出），日常主要仍靠**企业工资 + 40% 居民股息 + 领主主动基建/奇观/舰队/补贴**维持强劲闭环！

### [MAJOR-A2] 资本折旧不扣现金虽保住了账本，但若企业 100% 盈利分红+不补投，设备会逐渐缩水到卡死
- **位置**：§3.1 资本折旧（1.5%/月）与 §3.4 扩产触发条件（利用率 ≥80% 且连续 2 月盈利）。
- **问题**：如果某行业利用率稳定在 65%–75%（刚好够用但不到 80%），按原规则它永远不触发 CapEx 投资，于是 `capital_stock` 每月折旧 1.5%，60 个月后跌成 40%，最终导致产能无端枯竭。
- **修复**：把自主投资拆为两层：
  1. **维护性资本开支（Maintenance CapEx）**：只要企业盈利且 `firm.cash > 1.5 * opex`，优先把现金用于补足当月折旧（维持 `capital_stock` 不缩水），资金通过向国内工业品企业采购维护物资回流闭环；
  2. **扩张/技改资本开支（Growth / Tech CapEx）**：当产销利用率 `>= 75%` 且现金充裕时，才把剩余留存利润投入新增规模或提效技改！

---

## 3. 过度设计与裁剪审计
- **建议保留**：4 因子连续生产函数、成品库存与动态加价、软竞争配额出清、地方保护四件套、单层控股 M&A + 60% 反垄断红线、玩家 B 股权投资/控股与优先直供（≤45% 防断供）。
- **建议裁剪**：
  1. 去掉 `debt_to_pool` 虚拟透支账，改用严格现金预算约束；
  2. 去掉过度细碎的“逐商品运费归属多个跨星物流企业拆分”，运费统一归入目的地或起运地 `EnergyGrid`/本地企业池并严格满足 I5，避免微碎舍入误差；
  3. 玩家 B 的 `offer_lift_veto` 合并入 `InvestInDomesticFirm`，不另拆单独谈判回合状态机（1 步到位，清晰爽快，Web UI 和 `sc-cli` 一条命令完成）。

---

## 4. 最值得保护的 Top 3 核心设计
1. **产能 / 产量 / 存货 / 销量四分离 + 折旧仅减账面资本不扣现金**：彻底告别虚假满销，让成本、效率、规模与储备上限真正决定每家公司的生死。
2. **连续储量饱和函数（$r/(r+H_r)$ 与 $K/(K+H_K)$）**：纯 `i128` 零抖动、自然产生边际收益递减，从机制根源驱动玩家向新星系殖民扩张和效率技改。
3. **两层竞争出清（地方优先保护 + 跨星软竞争配额）+ 单层股权 M&A + 玩家 B 参股/控股直供**：把领主、贵族/总督、国内各星企业、玩家 B 四方利益拧成一股有血有肉的真实政经绳索！
