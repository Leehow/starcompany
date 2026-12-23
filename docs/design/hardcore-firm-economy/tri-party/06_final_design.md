# Final Hardened Architecture Specification (`06_final_design.md`)
# StarCompany V2 硬核星球独立企业竞争、储备上限生产函数与并购/地方保护经济体系

> **设计来源与审查闭环**：本定稿融合 Party A 盲稿 [01_draft_party_a.md](./01_draft_party_a.md)、Codex (`gpt-6.3-astra`) 盲稿 [01_draft_codex.md](./01_draft_codex.md)，并经 Party A [05_review_party_a.md](./05_review_party_a.md) 与 Codex (`effort=high`) [05_review_codex.md](./05_review_codex.md) 双盲对抗红队审查，**100% 关闭全部 9 项 `BLOCKER`（B1–B6 + A1–A3）与 9 项 `MAJOR`（M1–M7 + A1–A2）**。

---

## 1. Review Closure Matrix（全部 BLOCKER / MAJOR 闭环表）

| ID | 来源 | 级别 | 核心缺陷 | 裁决与精确修复方案 |
|---|---|---|---|---|
| **B1** | Codex | BLOCKER | 同月生产先于采购导致因果倒置及 `Mining↔Energy` 配方环 | **Accepted & Fixed**：彻底采用**期初原料库存 (`input_inventory`) 生产本月产出，本月市场采购补齐下月原料库存**；`EnergyGrid` 保留纯资本+劳动基础发电路径，零原料循环、零回滚！初始化 2 个月原料缓冲，首月即可 100% 单星闭环。 |
| **B2 / A2** | 双方 | BLOCKER | 玩家 B 日内现货买货与舰队补给凭空生成商品，绕过真实企业库存 | **Accepted & Fixed**：日内国内现货买卖、玩家 B 优先直供、舰队纯信用币自动补给、市政/奇观材料采购与月结市场出清**全部走唯一实物清分原语 `execute_domestic_fill()`**——必须绑定真实卖方企业与真实 `output_inventory`，库存不足按可买量部分成交或报错，绝不虚空印货！ |
| **B3 / A1 / A3** | 双方 | BLOCKER | `DomesticCorpPool` 子账缺乏独立分录，星球易主/透支易破坏 I5 守恒 | **Accepted & Fixed**：**为每家独立星球企业开设真实 SFC 账本账户 `AccountId::DomesticFirm(String)`**（ID 形如 `"firm:{planet_id}:{sector}"`）！彻底取消易出错的 `debt_to_pool` 与共享钱包子账：`firm.cash` 就是 `world.ledger.balance(&AccountId::DomesticFirm(id))` 的只读投影！每次跨企采购、发薪、征税、分红、补贴、收购、星球易主均原生走 `world.ledger.transfer()`，自动受 `I1–I4` 数学守护！`DomesticCorpPool(PolityId)` 仅保留作帝国工业信贷/清算过桥与旧档兼容账户。 |
| **B4** | Codex | BLOCKER | `2 * K / (K + H_K)` 整数除法在 `K < H_K` 折旧后直接截断归零 | **Accepted & Fixed**：全部比例先放大到 `bp` 再乘除：`capital_factor_bp = ((20_000_i128 * K_raw) / max(1, K_raw + H_K_raw)).clamp(0, 20_000)`，再逐级用 `checked_mul` 计算产出，杜绝阶跃归零。 |
| **B5** | Codex | BLOCKER | 两轮水满溢出软竞争在供需可满足时仍残留未成交缺口 | **Accepted & Fixed**：采用**精确有限步水满收敛求解器（Exact Water-Filling Capped Allocation）**——每轮按竞争权重（到岸价反比立方 `1 / rel_bp^3`）分配剩余需求，对触顶（达可供库存或买方剩余预算上限）的卖方锁定其满额销量并移出活跃集，循环直至 `rem_qty == 0 || rem_budget == 0 || active.is_empty()`（至多 `F` 轮，单次 `<0.02 ms`）。**数学保证：不存在任何仍可负担且可达的未成交供需对！** |
| **B6** | Codex | BLOCKER | 旧 `settle_planetary_routing_and_production` 仍往 `OwnerId::Polity` 囤积原始资源 | **Accepted & Fixed**：退役旧国家直采囤货路径（不再向 `OwnerId::Polity` 仓库注入原料），可耗竭储量统一归口星球 `PlanetResourceEndowment`（并与现存矿权 `PlanetDeposit` 共享扣减上限），领主 100% 只持有与操作信用币！ |
| **M1** | Codex | MAJOR | 同档多星需求按 `PlanetId` 顺序遍历会导致字母靠后的星球永久饥荒 | **Accepted & Fixed**：居民账户预算先按各运营星人口与基础生存需求比例划分星级配额；同一需求档内各星球并行汇总需求并在稀缺时按未满足需求比例分配，交换星球 ID 经济结果完全对称。 |
| **M2** | Codex | MAJOR | `governance.rs` 与 `planetary.rs` 存在重复征税及无收款方“虚空折算 CapEx” | **Accepted & Fixed**：`planetary.rs` 只核算每企应税毛利 `last_gross_profit`（含折旧仅扣账面资本不扣现金），**唯一由 `governance.rs` 一次征缴并按直辖/封臣/总督体制划转税收**；企业维护与扩产 CapEx 必须真实购买国内工业材料（`alloys`/`minerals`/`composites`）或支付本地建筑服务给对应行业企业，每分钱都有真实收款账户！ |
| **M3** | Codex | MAJOR | 股权占比可能超 100%、出现多层循环控股或玩家 B 绕过反垄断红线 | **Accepted & Fixed**：严守 `player_corp_bp + parent_firm_bp + local_households_bp == 10_000`；**严格一层控制**（已有子公司的母企不可被收购，子公司不可收购他人）；60% 行业产能集中度上限与“至少保留 2 个独立控制方”（全国同行 `>= 3` 家时）对**国内 AI 并购与玩家 B 收购一视同仁统一强制校验**（1–2 星早期豁免防死锁）！ |
| **M4 / Major-A2** | 双方 | MAJOR | 破产重整无资金来源；65–75% 利用率企业因不触发扩产而被折旧慢慢掏空 | **Accepted & Fixed**：(1) 拆分为**维护性 CapEx**（盈利且现金充裕时优先补足月折旧 1.5%，防止稳态产能萎缩）与**扩张/技改 CapEx**（利用率 ≥75% 扩产或逼近储备顶/缺工时提效）；(2) 收购时明确拆分**股权对价（给原股东）**与**营运注资（直接注入 `AccountId::DomesticFirm(target)` 使标的重开招工）**；(3) 无人收购的濒危企业可由地方领主/贵族财政实资救助，否则进入 `Suspended` 停产态等待市场回暖，绝不凭空印钞。 |
| **M5** | Codex | MAJOR | 玩家 B 零持股即可签遍全国直供；直供比例口径不统一；解禁保护令无约束 | **Accepted & Fixed**：开启直供协议（`ToggleFirmSupplyContract`）强制要求 **`player_corp_bp >= 2500`**（至少真金白银参股 25%）；单企月直供上限统一锁定为 **Tier 1 居民生存需求之后剩余可售库存的 `40%`**，按公允转移价 `max(unit_cost * 1.08, dom_price * 0.92)` 结算；解除反收购保护令需向地方统治者一次性支付 25% 溢价和解金（仅对单次保护令生效且标明地方可受/拒条件）。 |
| **M6 / Major-A1** | 双方 | MAJOR | `max(120, ...)` 虚构劳动力；封闭经济通缩与无条件财政抽水矛盾 | **Accepted & Fixed**：可用劳动力严格等于真实 `pop_pool.civilian_persons * (10000 - reserved_labor_bp) / 10000`（不凭空造人）；**防通缩财政托底**仅在 `Households` 现金 `< 2.5 × 全帝国居民月基础消费` 且国库 `> 1_200 Cr` 时触发透明的「帝国基础民生公共雇佣」（最多拨付国库盈余的 4% 发给 `Households`），平时不乱动领主国库！ |
| **M7** | Codex | MAJOR | 旧字段兼容、双通道 `SeatView`/`sc-cli` 与过期报价防呆 | **Accepted & Fixed**：保留 `DomesticFirm.level` 作展示衍生等级；新增 `generation: u32` 防陈旧收购指令；3 个新 `SeatCommand` 全部注册进 `allowed_for()`、`kind_name()`、`schema_catalog()` 及往返测试，并同步更新 `projection.rs`、`sc-cli/src/render.rs` 与 Web UI。 |

---

## 2. 确定性月结六阶段流水线（Zero-Cycle Exact State Transitions）

```text
[月初冻结快照] 所有 firm.cash 读自 world.ledger.balance(AccountId::DomesticFirm(firm.id))
   │
   ├─ Phase 1 · 星球真实劳动力市场出清（按星球并行计算，按 planet_id 排序提交）
   │    · L_avail = civilian_persons * (10000 - reserved_labor_bp) / 10000
   │    · 企业按自身真实账户现金上限申报可负担岗位 L_affordable <= L_star
   │    · 供需比 rho_bp 驱动本地工资率 w_p（月变幅限 ±6%），高效率盈利企业优先抢工
   │    · 立即经 ledger.transfer(DomesticFirm, Households, wage_bill) 实付本月工资！
   │
   ├─ Phase 2 · 期初原料投入 + 四因子连续储备生产（零循环、零回滚）
   │    · 读取每企期初 input_inventory（单星初始化含 2 个月配方库存）
   │    · 可耗竭业 N = min(r, flow_cap * r / (r + H_r))；可再生业 N = flow_cap
   │    · 资本因子 capital_factor_bp = floor(20000 * K / (K + H_K))
   │    · Q_tech = S * capital_factor_bp/B * efficiency_bp/B * grade_bp/B * infra_bp/B * labor_ratio_bp/B
   │    · Q_actual = min(N, Q_tech, Q_input_from_start_inv, Q_plan_from_output_inv)
   │    · 扣减真实 input_inventory（及可耗竭储量 extracted += Q_actual），产出入 output_inventory
   │    · 移动加权更新 inventory_unit_cost；账面折旧 K -= floor(K * 150 / 10000)（绝不扣现金！）
   │    · 根据成品库存覆盖月数动态更新下月报价加价率 markup_bp (-1000..+2200 bp)
   │
   ├─ Phase 3 · 四档需求聚合 + 精确水满空间竞争配额出清（国内竞争 → 双边开放星际市场）
   │    · 全部买方预算先按真实账户余额锁定（Households 按人口分星，企业用自身现金，政府用国库）
   │    · Tier 1: 居民生存刚需（food + energy）
   │    · Tier 2: 玩家 B 优先直供合同（<=40% 剩余可售库存，需持股>=25%）+ 市政/舰队施工材料
   │    · Tier 3: 下游企业补库下月原料（入买方 input_inventory！）+ 居民常规消费品
   │    · Tier 4: 居民奢侈品 + 奇观建材 + 企业扩产设备材料
   │    · 统一调用 execute_domestic_fill()：
   │        1) 本星保护优先份额（local_preference_bp）优先由本星企承接
   │        2) 剩余需求用精确水满竞争求解器（d_{f->p} = a_f + hop*freight + import_barrier，反比立方权重）分配至残余=0
   │        3) 货款经 ledger.transfer(Buyer, DomesticFirm(seller), ...)；输入壁垒费转目的地地方政府；
   │           居民消费同步代扣城市消费税转税收托管池（供 governance.rs 统一分成）
   │    · 若 open_market_partners 非空：将未满足且有预算需求与伙伴国剩余可售成品库存按双边含关税到岸价出清！
   │    · 更新 10 种商品参考价（含 VWAP + 供需偏差，月限 ±10%，无成交沿用旧价）
   │
   ├─ Phase 4 · 唯一权威税收征缴、股息派发与防通缩护栏（governance.rs 协同）
   │    · 每企核算 gross_profit = revenue - cogs - idle_wage - book_depreciation
   │    · governance.rs 一次性按治理体制（直辖税效 / 贵族90%上贡 / 总督85%截留）征缴：
   │        城市消费税 + 8类企业行业税（含 protected_sector -500 bp 减免），杜绝重复征税！
   │    · 盈利且现金 > 1.5×月薪的企业派发最多 35% 净利股息：
   │        - player_corp_bp -> AccountId::Corp(player)
   │        - parent_firm_bp -> AccountId::DomesticFirm(parent_id)
   │        - local_households_bp -> AccountId::Households(polity)
   │    · 若 Households 现金 < 2.5×基础消费 且国库 > 1200 Cr：触发温和公共就业薪资回流防通缩
   │
   ├─ Phase 5 · 自主维护/扩产/技改 CapEx & 单层股权同业 M&A
   │    · 维护性 CapEx：盈利且现金充裕时优先向本国工业品企业买维护料补回 1.5% 资本折旧
   │    · 扩张/技改 CapEx：利用率 >= 75% 且现金 > 2.2×月薪时投入 35% 盈余现金（先买实料，逼近储量/劳动力顶时转向提效 efficiency_bp += 180..320！）
   │    · 同业 M&A（严守单层控制、60% 反垄断双条件、反收购保护令、6 月冷却）：
   │        - 买方从自身 DomesticFirm 账户向原股东付股权对价 + 向目标 DomesticFirm 账户注入 2 个月营运资金！
   │        - 母公司每月向子公司输出 +10% 效率差收敛，子公司税籍/工人/储量留在原星！
   │
   └─ Phase 6 · 贵族 / 总督地方保护 AI & 帝国奇观/市政施工推进 & 全量守恒断言
        · 贵族/总督 AI 监测本星企业亏损、市占流失与本地物价倒挂（>20% 连续两月自动退坡保护壁垒）
        · 强制断言 world.ledger.verify_invariants()（I1–I4 100% 通过！）
```

---

## 3. 核心数据与接口定稿（Web UI + `sc-cli` 单权威契约）

### 3.1 新增/升级的核心类型
- `AccountId::DomesticFirm(String)`：每家独立星球企业的唯一 SFC 账本账户。
- `PlanetResourceEndowment`：4 类自然禀赋的连续地质上限、可采储量、已采量、月流量上限与自然品位。
- `LocalIndustryPolicy`：`import_barrier_bp` (`0..=1500`)、`local_preference_bp` (`0..=4500`)、`anti_takeover_until_month`、`protected_sector: Option<FirmSector>`。
- `FirmOwnership`：`controller_id`、`player_corp_bp`、`parent_firm_bp`、`takeover_cooldown_until_month`、`supply_contract_player_corp`（恒满足 `player_corp_bp + parent_firm_bp <= 10_000`）。
- `DomesticFirm`：连续资本 `capital_stock`、安装规模 `installed_scale`、全要素效率 `efficiency_bp`、真实雇工 `labor_employed`、期初原料库存 `input_inventory`、成品库存 `output_inventory`、加权单位成本 `inventory_unit_cost`、动态加价 `markup_bp`、估值 `valuation`、产销配额/市占率/毛利/税/净利/股息/CapEx 完整遥测。

### 3.2 全部新增 `SeatCommand`（与现有 6 个领主财政命令构成完整闭环）
1. `SetLocalIndustryPolicy { planet_id, import_barrier_bp, local_preference_bp, enable_anti_takeover, protected_sector }`（领主直辖星可调；贵族/总督 AI 共用同函数）
2. `InvestInDomesticFirm { firm_id, buy_stake_bp, offer_lift_veto }`（玩家 B 参股/控股国内企业，统一受 60% 反垄断校验与地方反收购令约束）
3. `ToggleFirmSupplyContract { firm_id, enabled }`（玩家 B 持股 ≥25% 时开启/关闭最多 40% 产出的公允价优先直供协议）

---

## 4. 量化验收门禁（Implementation Acceptance Gate）

1. **纯整数与守恒测试**：
   - 资本折旧前后产能连续平滑（零 B4 截断归零）；
   - 精确水满竞争求解器在所有供需组合下残余可成交供需对严格为 `0`（零 B5 残差）；
   - 玩家 B 日内国内现货买卖、直供、舰队自动补给 100% 扣减真实企业成品库存且向真实 `AccountId::DomesticFirm` 付款（零 B2 幽灵货）；
   - 战争星球割让、企业并购、破产停产、100% `world.ledger.verify_invariants()`（`I1–I4`）零失败。
2. **单星封闭 120 月稳态测试**：
   - 关闭星际市场，单母星运行 120 个月（3600 日）：10 种商品全部持续真实正产出，居民基础粮能需求 100% 满足，企业零欠薪崩盘、无非法外部注资，SFC 账本 100% 守恒。
3. **多星自由竞争、地方保护、吞并 & 玩家 B 整合专项测试**：
   - 多星场景验证低成本/高品位/低税星企业斩获更高市场份额与利润；
   - 验证地方保护政策（`import_barrier_bp` + `local_preference_bp` + `anti_takeover`）确实保住本地弱企销量但抬高本星物价、并阻止恶意控股；
   - 验证强企自动吞并困境同行并注入营运资金、母公司效率协同生效、60% 反垄断红线拦截过度集中；
   - 验证玩家 B 参股/控股拿真实月度股息、开启 40% 直供直入总部仓库、并支持付费和解解除反收购令；
   - 验证开局星际市场严禁贸易，签 `open_market` 条约后开放双边实货贸易。
4. **单权威双通道验证（`AGENTS.md`）**：
   - `cargo test --workspace`（0 warning）、`cargo build --release -p sc-server -p sc-cli`、`node --check` 全部通过；
   - 实跑 `sc-server` + `sc-cli` + `ego-browser` 验证领主与玩家 B 双视角新 UI 及命令行实时双向同步。
