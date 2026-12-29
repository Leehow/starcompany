# Party A 盲对抗红队审查 (`05_review_party_a.md`)

> **Stage 5 Independent Adversarial Review (Party A / Host)** — 严格撰写于阅读 `05_review_codex.md` 之前，基于真实代码基线对 `04_merged_design_v1.md` 做破拆审计。

---

## 1. 总体结论

**`REVISE_BEFORE_IMPLEMENT`**
`04_merged_design_v1.md` 确立了极强且逻辑闭环的核心框架，但在直接落地前暴露出 **4 个代码级 / 宏观经济级 BLOCKER**（固定 8 长度税率数组与旧档破坏、新增 4 行业对前 20 年船厂合金/超导的抽血冲击、凡尔赛优先股套利与剩余股权总和越界、飞升危机与 `crisis_budget.rs` 4 半槽位硬碰撞）及 **3 个 MAJOR 玩法与守恒风险**。必须逐条闭环修复后才能进入编码。

---

## 2. 分级缺陷清单

### `[B1] BLOCKER` — 扩充 12 行业直接击穿 `policy.rs::Plan.rates: [u16; 8]` 与现有行业数断言
- **目标章节**：`§2.1 / §3.1`
- **失效反例推演**：实查源码 [policy.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/policy.rs#L14-L53)，`Plan.rates` 是硬编码定长数组 `[u16; 8]` 且 `parse_plan_preset_json` 在 `arr.len() != 8` 时返回 `None`；同时 [planetary.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/planetary.rs#L3224) 与 `projection.rs` 多处遍历 `FirmSector::ALL` 并断言 `firms.len() == FirmSector::ALL.len()`。贸然扩到 12 行业会导致旧 SQLite 存档反序列化失败、预设税率退回旧默认值、4 个新行业税率缺失。
- **精确修复方案**：
  1. 将 `policy::Plan` 升级为 `sector_rates: BTreeMap<FirmSector, u16>`，通过自定义 `serde` 反序列化同时兼容历史 8 元素数组（按旧 8 行业映射，新 4 行业从 JSON 默认税率补齐）；
  2. 为旧存档启动时增加零漂移行业补全迁移函数（新 4 行业以最小合规 `installed_scale` 与初始运营账本平滑接入，遵守仅在显式迁档初始化而非运行时 `External` 造币的守恒门禁——或新行业按需由 `Households/Polity` 种子资本建厂）。

### `[B2] BLOCKER` — 新增 4 行业全吃 `alloys / superconductors / composites / rare_gas`，将在 Y001–Y020 抽干造船巨企供应链
- **目标章节**：`§3.1`
- **失效反例推演**：实查 [macro_and_sectors.json](file:///Users/haoli/leehow/code2/star/data/v2/economy/macro_and_sectors.json#L250-L330)，开局首都仅拥有 `HeavyAlloy`（产 `alloys 10, armor_plate 2` / scale）和 `HiTech`（产 `composites 7, superconductors 5` / scale）。合并稿让 `MachineWorks`、`OrdnanceWorks`、`MediaPress` 同时吃 `alloys / composites / superconductors`，`BiomedLabs` 吃 `rare_gas`，4 家新厂在 Day 1 就会与 `Corp` 船坞和 `LuxuryAtelier` 疯抢稀缺军工中间品，推高船价并引发前 15 年造船停摆。
- **精确修复方案**：按真实工业链**原料解耦**重写 4 新行业基础配方，让低/中阶社会品不抢船厂高端超导：
  - `MediaPress`（`cultural_media`）：改为 `minerals 4 + energy 4` → `12`（零 `composites`！普通印刷/电子终端不抢星舰复材；高阶灵能/超算扩展才另耗高科）；
  - `OrdnanceWorks`（`armaments`）：改为 `alloys 4 + minerals 4 + energy 3` → `10`（零 `superconductors`、零 `armor_plate`！特种装甲与超导留在 21 兵种专属附加 BOM 里，普通步兵枪炮绝不卡死星舰超导）；
  - `BiomedLabs`（`biomed_supplies`）：改为 `food 6 + minerals 2 + energy 3` → `10`（基础医药不抢 `rare_gas`，仅 `GenePaladin` 曜髓禁卫与高阶基因飞升附加耗 `rare_gas`）；
  - `MachineWorks`（`machinery`）：改为 `alloys 5 + composites 2 + energy 4` → `6`（仅重型机械吃适量 `alloys + composites`，不卡稀缺 `superconductors`），并按开局需求同步微调首都初始 `HeavyAlloy` / `HiTech` 规模。

### `[B3] BLOCKER` — `CapitalCompact` 存在“流官短任期骗安家金套利”及与 `patrimony.rs` 叠层抽干 `Households` 漏洞
- **目标章节**：`§3.5`
- **失效反例推演**：
  1. 流官总督（`Governor`）有 `term_end_month` 与隐藏 `death_month`。若领主向任期仅剩 6 个月的总督发放大额一次性 `sweetener_cr` 并挂其个人 `GovernorEstate`，总督拿钱退休后下一任总督不受契约约束，构成财政黑洞或反复刷契约漏洞；
  2. [corporate_market.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/corporate_market.rs#L7871) 已有 `patrimony::pay`，合并稿未定义 `patrimony_bp + sum(compact.residual_bp)` 的总和红线与优先分红总池上限，若优先权叠加超过 `100%` 剩余净利 `R`，会直接触发 `AccountId::DomesticFirm` 透支或将首都居民分红清零导致首都大罢工。
- **精确修复方案**：
  1. 严格区分受益人绑定：**世袭贵族（`NobleHouse`）签约绑定家族世袭席位**，**流官总督签约绑定「省区总督席位（`ProvincialSeat(planet_id)`）」**，且 `sweetener_cr` 改为**分 12 期随月履约按月发放（违约/罢免即止付）**，彻底消灭短任期套利；
  2. 强制账本硬不变量：`corp_bp + parent_bp + patrimony_bp + sum(compact_residual_bp) <= 10_000 bp`，且全厂所有优先分红合计硬封顶 `<= 4_500 bp`（45%）的税后剩余可分配净利 $R$，保证普通股东与首都居民现金流底盘永不归零。

### `[B4] BLOCKER` — 飞升反噬危机与 `crisis_budget.rs` 4 半槽位上限及 Y045 噬星虫潮存在死锁或四重灭世冲突
- **目标章节**：`§3.6`
- **失效反例推演**：实查 [crisis_budget.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/crisis_budget.rs#L1-L40)，默认 `Staggered` 模式下全银河总槽位仅 `4 half-slots`（虫潮含 24 月预留期占 `2`，单次大型野生远征占 `2`，`Starweave` 占 `1`）。若某国在 Y043 虫潮预留期触碰飞升反噬：
  - 若硬守 `4 half-slots`，飞升危机被静默吞掉，玩家高风险实验毫无惩罚；
  - 若绕过 `crisis_budget`，则出现“虫潮 + 硅枢 + 铁牙 + 裂隙”同时灭世，直接炸穿百年压测。
- **精确修复方案**：在 `crisis_budget.rs` 引入两级**「飞升局部爆发 → 星系级升格」状态机**：
  1. **Phase A（本土反噬爆发，仅占 `1 half-slot` 紧急预留 / 可抢占闲置小波次）**：优先在**肇事国自身星系**内爆发局部危机（如肇事国高机械星叛变投靠 `SilicantConcord`、肇事国基因星爆出 `Ironfang` 孢子巢），严守 `Y45_LAST_COLONY_GUARD_DAY` 末星保护；
  2. **Phase B（星系级全面危机，占 `2 half-slots`）**：仅当 `VoidSwarm` 非高潮期且 `crisis_budget` 存在空余半槽位（或房间配置为 `Concurrent` 模式）时，才允许该野生阵营向外扩张升格为全银河大威胁。

### `[M1] MAJOR` — 开局仅 2–3 颗星球的早期国家跑不动跨星 DiD 对照实验
- **目标章节**：`§3.4`
- **失效反例推演**：Y001–Y015 玩家通常只有 1 颗首都 + 1–2 颗小殖民星，首都与殖民星产业人口完全异质且 100% 贸易联通，跨星匹配对照星 `C` 必然失败或严重溢出污染，导致玩家前 15 年看到的试点实验几乎全是 `Confounded`（无法归因），削弱社会科学院核心乐趣。
- **精确修复方案**：将试点实验升级为**三级自适应实证设计**：
  1. **单星分区对照（Within-Planet Cohort Split，默认用于首都或 `< 4` 星国家）**：在同一星球划出 `20%` 试点人群/特区运行新模块，与本星其余 `80%` 同质未处理人群跑同步差分（零外部星系需求、天然免疫星际物价与战争混杂！）；
  2. **跨星低溢出 DiD**：拥有 `>= 4` 颗运营星且推广全星试点时启用；
  3. **单星中断时间序列（Descriptive Fallback）**：遇战争占领或航道封锁时显式降级提示。

### `[M2] MAJOR` — `Starweave` 18,000 灵魂守恒与 `Ironfang` 互斗升级防复利红线未写入代码约束
- **目标章节**：`§3.6`
- **失效反例推演**：实查 [wild_factions.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/wild_factions.rs#L40)，`STARWEAVE_TOTAL_SOULS = 18_000` 是 400 年压测硬守恒红线；同时文档历史踩坑 #1 严禁任何递归复利属性膨胀。若灵能飞升召唤额外 `Starweave` 舰队或 `Ironfang` 互斗连乘倍率，将直接击穿守恒断言或造出超标巨兽。
- **精确修复方案**：
  - 灵能飞升触发 `StarweaveCourt` 时**严禁凭空增发灵魂**，只能调度现有 `18,000` 灵魂池优先集结精锐、放宽跨星跃迁距离对信标星系实施外科打击；
  - `Ironfang` 的 `warband_infighting_tier (1..=5)` 严格锚定静态基准船体查表（最高 `+35%` 战力硬封顶，零连乘），且 `spore_infestation_bp` 必须配备星系巡逻/陆军净化衰减项，保证可被彻底清剿。

### `[M3] MAJOR` — `PlanetCivilStrata` 与既有 `ShipOriginCohort` / `policy::youth_cohorts` 边界交互缺精确同步点
- **目标章节**：`§3.2`
- **失效反例推演**：星球人口在 `policy.rs`（出生/老龄）、`military.rs`（征兵/复员）、`ground_warfare.rs`（陆军整编/淘汰回流）、`space_city.rs`（百万舰城登船/殖民）、`rebellion_regime.rs`（割地/独立）等 6 个模块都会变动。若漏掉任意一处同步 `PlanetCivilStrata`，`sum == civilian_persons` 守恒断言就会在 100 年压测中 panic。
- **精确修复方案**：禁止各业务模块散乱手改 `PlanetCivilStrata`！提供**单一权威对账入口 `strata::reconcile_to_civilian_pop(planet, delta_hint)`**，在月结教育转化前与关键人口迁移后统一按确定性最大余数法自动对平 `civilian_persons`（新增出生进 `unskilled_persons`，征兵/登舰按现阶层比例扣除，复员按退伍比例回流），从结构上杜绝守恒漂移。

---

## 3. 过度设计与多方拼盘裁剪审计

1. **砍掉“初版就塞 64 × 4 = 256 个实践定义”的诱惑**：架构与 JSON Schema 保持开放可扩展（`>= 64` 定义无硬限制、稀疏 `BTreeMap` 零硬槽），但 **官方 MVP 首发内容严格裁剪至 `28–32` 个高杠杆核心实践**（每层 6–8 个，确保每一个都改变真实的商品需求、阶层转化、契约或飞升路径，绝不塞灌水文字卡）。
2. **延后跨国 `Survey` 间谍渗透复杂度**：Phase 1 先把**本国星球调研 + 通商邻国已公开主流思潮观测**做实，把“敌国非通商秘密间谍采风”留待后续扩展，避免过早引入额外迷雾状态机。
3. **简化 `EmergencyBrakeAscension` 为通用 `SetSteeringOrDecree(Suppress)` + 试点中止**：不必为了飞升紧急制动单独多造一套命令与 UI，直接复用统一的“中止高风险试点 / 政令压制隔离”即可减少命令面膨胀。

---

## 4. 证据与实现盲区

- **既有 389 项测试与旧存档兼容性验证缺失**：合并稿未明确保证“在 `social_ideology_enabled = false` 或未引入新模块时旧测试行为不破坏”，且未说明 12 行业扩展后需要同步更新哪些既有单测中的固定 8 行业断言（如 `planetary.rs:3224`、`policy.rs` 预设数组测试）。
- **月结 `execute_domestic_fill_cached` 性能压测盲区**：从 10 商品扩到 14 商品后，空供需商品的 `O(1)` 早退检查必须确认生效，避免对 0 需求的早年 `biomed_supplies` / `machinery` 跑无谓的全图水填循环。
- **Web 前端零闪烁与 CLI 同源渲染预算**：新增四层活体生态图在 `web/js/lord_ui.js` 若用大量动态 SVG 节点直写 `innerHTML` 极易闪烁，须拆出独立只读渲染模块 `web/js/lord_society_ui.js` 走 `morphHtml`，并限制默认渲染节点数为“主流节点 + Top 3 苗头 + Top 3 瓶颈”（其余折入 `<details class="v2-fold">`）。

---

## 5. 最值得保护的核心设计（Top 3）

1. **有符号余数累积的四层宽容量活体生态（`τ = 240/60/18/3` + 稀疏无装备槽）**：彻底解决了传统策略游戏“硬编码词条卡”和“深层信仰整数截断永冻”的双重顽疾，同时为未来飞升路线留出了天然的集群涌现温床。
2. **编译期 `&SeatObservation` 隔离预览 + 四色白话诊断卡 + 真实教育/机械/军械物理瓶颈**：既让底层的社会因果像公司造船一样硬核，又让人类玩家真正做到零心算、只做痛快的战略取舍。
3. **多受益人 SFC 闭环 `CapitalCompact` + 飞升反噬耦合既有四大原创野生危机**：不仅用纯经济自利算账跑通了“凡尔赛首都集权 + 外围血汗工厂”，更把游戏里现有的 `硅枢 / 铁牙 / 织星 / 裂隙` 四大阵营从定时刷新的野怪升格为了由 7 国文明发展亲手引爆的史诗因果链。
