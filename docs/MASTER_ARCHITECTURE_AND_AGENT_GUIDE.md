# StarCompany 总架构设计、核心理念与 Agent 接力开发指南

> **文档定位**：本文件是 `StarCompany`（`https://github.com/Leehow/starcompany`）面向**人类后续开发者与 AI Coding Agent** 的单一权威架构总纲与接力操作手册。  
> 无论你是刚接手本仓库的工程师，还是准备并发开发新系统的 AI Agent，在修改第一行代码前，请先完整通读本文档与根目录 [`AGENTS.md`](../AGENTS.md)。

---

## 目录

1. [我们这个项目是什么（产品定位与完整世界观闭环）](#1-我们这个项目是什么产品定位与完整世界观闭环)
2. [核心设计理念与不可妥协的游戏哲学](#2-核心设计理念与不可妥协的游戏哲学)
3. [核心玩法子系统与数学/状态机实现细节](#3-核心玩法子系统与数学状态机实现细节)
4. [系统技术架构与五大工程铁律](#4-系统技术架构与五大工程铁律)
5. [引擎主循环精确执行时序（日跳 × 月结）](#5-引擎主循环精确执行时序日跳--月结)
6. [全代码库模块与文件地图](#6-全代码库模块与文件地图)
7. [性能工程经验与热点防劣化指南](#7-性能工程经验与热点防劣化指南)
8. [后续开发者与 AI Agent 接力开发 SOP](#8-后续开发者与-ai-agent-接力开发-sop)
9. [强制验收门禁与百年基准压测标准](#9-强制验收门禁与百年基准压测标准)
10. [历史十大高频踩坑与反模式黑名单](#10-历史十大高频踩坑与反模式黑名单)
11. [当前成熟状态与后续推荐演进方向](#11-当前成熟状态与后续推荐演进方向)

---

## 1. 我们这个项目是什么（产品定位与完整世界观闭环）

**StarCompany** 是一个基于 **三层纯整数确定性架构（Layer-1 纯整数 JSON 数据包 + Layer-2 确定性 Lua 5.4.7 规则/公式/随机未来物理脚本 + Layer-3 多核 Rust 基础算子/Q30 拟合/LUT 烘培与执行引擎）+ SQLite WAL 实时持久化（含内容寻址规则包与热重载 Epoch 归档）+ 零构建原生 Web/Tauri 前端 + 同源无头 CLI（`sc-cli`）** 构建的 **双席位非对称星际大战略 × 硬核造船工业与宏观经济模拟引擎**（支持完整内容与行为 Mod 生态及离线 `sc-cli mod-check` 校验）。

### 1.1 双席位非对称核心体验
在同一片确定性生成的螺旋星海（标准 7 文明 × 100 星系）中，两个核心席位玩的是两套完全不同但唇齿相依的硬核系统：

| 席位 | 核心定位 | 玩家/AI 每日与每月在干什么 |
|---|---|---|
| **太空领主 (`Seat::Lord`)** | 星际皇权、政治治理、国内产业、财政外交与舰队战略 | 勘探殖民星系；在直辖距离衰减的硬约束下权衡**世袭贵族分封**、**流官总督任免**与**特许远洋行商皇状**；调控 8 大国内行星行业税率、民生关税与战时疲劳；管理自然人守恒兵员征募；评审船厂推销的原型舰蓝图、签发分阶段军购大单、按月支付全舰队在役维保费；在多极地缘中结盟、遏制霸主、应对地方叛乱/议会宪政革命，并在中期联手全人类击溃**深空噬星虫潮**。 |
| **特许造船巨企 (`Seat::Corp`)** | 轨道垄断工业巨头、第一性原理工程研发、积木造船与全生命周期售后 | 分配六大工程领域统一研发预算（以组织专注度与实证样本飞轮突破客观 `FoM` 代际线）；在台架试车调优部件与可靠性；用**毛坯结构 × 后期内装**双层解耦的「积木宏块网格」拼装任意定位的战舰、武装巨商船、移动太空城市与泰坦；主动向各国领主路演推销蓝图、先造 `62%` 工时快速原型机并经海试校准可靠性；调配 **7 大组件车间（专精流水线 / 柔性工坊 / OEM）× 3 级船台** 零囤货 JIT 造船；在星际专利交易所买卖授权、以 `15%–45%` 共生持股绑定 10 家上游部件商，靠在役舰队 SLA 维保与百年改装大修穿越行业周期。 |

### 1.2 全银河对称生态（零“玩家特权剧本”与零“AI 凭空刷船”）
本引擎坚持**全员对称仿真**：
- **7 文明 × 7 大特许巨企**：`empire_0 .. empire_6` 各自拥有对称创世的本土特许造船巨企 `corp_0 .. corp_6`，全部 AI 文明与 AI 公司走同一套 `SeatCommand`、同一套闭环账本、同一套锁料/车间/船台物理流程，严禁任何 AI 凭空刷钱或刷船。
- **10 家独立上游部件商（`ComponentVendor`）+ 民间民船需求飞轮**：民间航运/采矿/勘探需求持续养活上游部件商，部件商把税后利润再投入双物理路线研发，构成全银河基础工业进步飞轮。
- **行星地方船厂（`RegionalShipyard`）**：贵族与总督星球在地方留存充足时会自发建设地方船厂、研发中小型舰艇并与本国共享蓝图（领主可强令关停但会激化叛乱风险），自然分化出“帝国巨企主攻中大型战舰与泰坦、地方船厂承接轻舰与巡逻艇”的产业分层。
- **特许远洋行商世家（`VoyagerDynasty`）与中立武装游商（`NomadGuild`）**：富裕贵族可变卖首都资产、缴一次性皇状特许金，定制主力舰级武装商船举家出海自负盈亏，成为船厂高毛利巨舰与重装修的长期金主。
- **深空噬星虫潮（`VoidSwarmInvasion`）**：第 45 年前后从外环破界的纯原创生物危机，检验全银河多国博弈 AI 能否自发完成“战前多极攻伐 → 危机停战联防清剿 → 战后均势重构”的三纪元涌现。

---

## 2. 核心设计理念与不可妥协的游戏哲学

> 后续任何开发者或 Agent 在设计新机制、调整数值或重构代码时，以下 **7 条核心理念拥有一票否决权**：

### 理念 1：慢节奏三时钟解耦，严禁后期数值/国力指数爆炸
- **基础时间尺度**：慢节奏长周期模拟，基准档 `1× = 1 秒 1 天`（`30` 天/月，`360` 天/年），可切多档倍速；遇到海试揭晓、封舱决策、跳帮警报、宣战、断供、议会革命、虫潮预警等 12 类关键帧事件自动降速。
- **三时钟分离与实装建造工期 / 载员尺度**（默认 `v2_rules.lua` 中 `ship_build_time_scale_bp = 10000`，即 `1.0×` 真实慢节奏）：
  1. **部件与内部装修时钟（`0.5–6 年`）**：科技与部件更新显著快于大船建造周期；在港更换室内装修（`RefitShipInteriorFitOut`）仅需数月；
  2. **舰队回坞大改时钟（`~5 月 – 1.8 年`）**：现役主力舰返坞现代化升级（`CommissionFleetModernization`）仅需新建工期的 `~1/10`（中型 ~5 月、大型 ~1.5 年），性价比碾压盲目新建空壳，使普通国家在经济最优解下自然收敛在“主力舰 ≤ 5 艘、中型舰 ≤ 20 艘”，唯极富霸权能供养泰坦；
  3. **船体骨架寿命与真实新建工期（`ship_blocks.rs` / `corp_industry.rs` / `military.rs` / `contracts.rs` 统一实装）**：

| 船体底盘尺度 | 三维多甲板立体网格（层 / 格 / 深核 / 暴露面） | 真实新建工期（默认 `1.0×`） | 单格容量（居住 / 兵营 / 执勤，按格加总 · `1k` 对齐） | 原型机（`62%` 工时） | 现代化大改（`~1/10`） |
|---|---:|---:|---|---:|---:|
| **小型 (`Small`)** | **1 层**（`6` 格 · `0` 深核 · `22` 面） | **数月 ~ 半年**（`~120–210` 日；流水线学习曲线最高 `-25%`） | `1k / 1k / 0.5k` 每格（整舰约 `1k–3k`） | `~3–4` 月 | `~20–30` 日 |
| **中型 (`Medium`)** | **2 层**（`18` 格 · `0` 深核 · `42` 面） | **数年**（`3–6` 年：`1,080–2,160` 日） | `12k / 2k / 2k` 每格（整舰约 `1万–4.8万`） | `~2.5–3.7` 年 | `~5–7` 月 |
| **大型 (`Capital`)** | **3 层**（`36` 格 · `2` 深核 · `66` 面） | **十几年**（`14–19` 年：`5,040–6,840` 日） | `10万 / 2万 / 5k` 每格（整舰约 `15万–50万`） | `~9–11` 年 | `~1.4–1.8` 年 |
| **超巨型泰坦 (`Titan`)** | **4 层**（`60` 格 · `6` 深核 · `94` 面） | **上百年**（`110–165` 年：`39,600–59,400` 日，6 巨型舱段串行合拢） | `80万 / 15万 / 2万` 每格（整舰 `160万–500万+`） | 分段海试 | 局部舱段大改 `~1.5` 年 |

- **亿级星球人口与 `k` 级军事粒度**：`PERSONS_PER_POP = 100_000`（`1 POP = 10万` 居民，新殖民星 `8,000万`、开局主星 `3.5亿–4.5亿`、发达巨城 `12亿`），`LABOR_PERSONS_PER_UNIT = 10_000` 保持宏观就业/工资/地租/本地粮食底线数学等价且零额外计算开销；军事征召、地方募兵与舰员班底均以 `MILITARY_PERSON_QUANTUM = 1_000`（`1k`）为最小粒度。
- **防数值爆炸红线**：**绝对禁止任何“读取前代产物/共享池快照 → 再乘系数 → 写回共享池”的递归复利链路！** 所有科技/工艺/地方船厂创新加成必须锚定在静态底盘基线上单次计算并有硬封顶（如地方船厂相对同级 T3 底盘硬封顶 `18,500 bp = 1.85x`），绝不允许百年压测中出现单国战力短期翻倍或单舰属性失控暴涨。

### 理念 2：搭积木式“毛坯结构 × 后期内装”解耦与模块驱动职能（零硬编码船种）
- **无硬编码职业船种，全由模块赋予能力（`ShipCapabilities`）**：运输船、战舰、跳帮船、采矿船、殖民船、探索船不再按固定标签写死，而是由所装内部模块动态生成（如装 `BulkCargoRacks` 即获得 `can_haul` 接入物流/商船/动员、装 `HeavyOreSolarRefinery` 获得 `can_mine`、装 `CivilianHabitatCity` 获得 `can_colonize`、装 `FireControlSupercomputer`/高 Δv 获得 `can_survey`、装武器/兵营/登陆艇机库获得 `can_fight`/`can_board`）。
- **下水锁骨架（`HullShell` 不可变），进港换内舱（`FitOut` 随时重装）**：
  - 船壳毛坯结构与龙骨材料在船坞下水后永久锁定；但公司、领主、贵族世家与游商均可通过 `RefitShipInteriorFitOut` 在未封锁港口以 5%–15% 成本更换兼容内部装修；
  - 同一艘具备「通高巨舱 `OpenMegaBay` + 蜂窝承重舱 `HoneycombCellDeck`」的“大肚子”战舰，既能当跳帮突击母舰，进港换装货架立刻变重型运输船，还能通过 `AcceptVoyagerOrNomadCommission { existing_ship_id }` **由领主或公司直接卖给获颁皇状的贵族世家，保留原骨架原地重装修成远洋行商旗舰立即启航**（无需再等 15 年新建龙骨）。
- **注（路线图诚实标注）**：民间小船订单飞轮当前由 `CivilianDemandRegistry` 聚合模型直接驱动 10 家独立 `ComponentVendor` 部件商的营收与自研，未来可进一步实体化为独立民间小船厂 NPC 实体。

### 理念 3：取消硬编码科技树与数量惩罚——用「过程化随机未来物理 + 组织专注度天花板 + 民间资本与社会发展咬合」自然涌现专精
- **每局随机过程化未来物理（`cosmos/generate.lua` + `cosmos/eval.lua`）**：当今已知基础物理已知，但未来高能区物理规律每局通过独立瞬态 `TruthHost` 沙箱确定性生成（高能曲面形态、尺度缩放极性、跨域协同/拮抗耦合与 2–3 条黄金 `Gen.6` 赛道 vs 中阶/陡崖赛道），严格做到 `0-bit` 低能侧信道隔离；公司必须派遣实证探针（`ScheduleScienceProbe`）收集带噪观测点，在 Rust 纯整数 `Q30 i128 LDLᵀ` 拟合引擎上分段建模、识别悬崖并推动科研边界。
- **民间资本 × 社会发展 × 税政 × 垄断专精咬合（`PolityPrivateInnovationClimate`）**：
  - 垄断巨企专精 1–2 个王牌方向后，其主动留白的其他领域在市场形成高额溢价；
  - 当母国维持**低税负 + 高星球发展度 + 扎实基础科研底座**时，充沛的民间风投资本会自发涌入这些高利润空白赛道，以高于官方/垄断实验室的敏捷效率（最高 `1.35×–1.55×`）推动独立部件商突破；
  - 反之若领主横征暴敛或星球荒废导致民间资本枯竭（`corp_forced_broad_rd`），则垄断巨企被迫自行拉宽至 3–4 条战线硬扛，付出组织专注度被稀释的代价。
- **废除人为数量罚款 & 真实工业天花板方程**（[patent_ecosystem.rs](../crates/sc-core/src/v2/patent_ecosystem.rs)）：
  - 公司可以自由给任意数量领域分配研发预算（`org_multiplier` 恒为 `1×`，没有 `N > 2` 强制罚款）；
  - 领域稳态可达物理上限由**组织专注度份额** $s_i = B_i / \sum_j B_j$ + 凹函数经费边际 $\sqrt{B_i}$ + 全银河实证样本飞轮 $V_i$ + 本局实证拟合宇宙天花板共同决定：**6 线平摊的全能大财阀**自然封顶在工业成熟级 **Gen.3**；**单点高专注 + 市场实装飞轮的大小厂**才能突破极限冲上 **Gen.5–Gen.6**；
  - 系统不硬编码某条科技树节点叫“第几代”，而是由实测物理参数计算**客观工程品质因数（`Figure of Merit, FoM`）**，跨过客观标尺线即被全银河认定为 `Gen.2–Gen.6`，并将**真实定型/授权 SKU 部件**装入积木船与 7 大车间 `part_bom`。

### 理念 4：原型机快造 vs 漫长可靠性测试 + 差量换件改装与真实扣船轮换 + 双层在役维保闭环
- **跨尺度物理质变（船越大，性价比与船企利润双升）**：大船不是小船的线性放大，而是破除小尺度物理约束产生质变——平方-立方容积经济（单位容积壳体料耗随尺度递减 `-18% ~ -48%`，货舱容积 `+35% ~ +160%`）、劳森聚变磁约束与废热回收（发电密度 `+35% ~ +140%`、废热 `-12% ~ -36%`）、长磁喷管比冲跃迁、公里级导轨炮破甲与厚重复合装甲**物理跳弹阈值（`armor > pen × 3`）**。物理盈余由买卖双方共享：领主单位信用点获得的综合战力/运力随船体增大单调提升，同时垄断大坞每船台日净利润达到小船台的 `3×–8×`。
- **为什么原型机造得快、军规批产交付慢？老船为什么越用越可靠？** 原型舰总装工时仅占标准量产的 **`62%`**，但初产部件可靠性（`reliability_bp`）低（磨合期仅 `~6,800–7,500 bp`），不仅月度维保费倍率高昂，实战高负载下还会直接触发机械/热控故障（`Malfunctioning`）。必须依靠**台架耐久试车 + 实船海试 + 实战应力报告 + 持续缴纳月度维保的在役件月积累**，沿 **Duane 可靠性增长曲线** 与舰体服役磨合红利逐步成熟至军规级（`9,400–9,920 bp`）。
- **零硬编码差量换件改装 + 非龙骨局部轮流改装 + 真实进坞扣船轮换**：
  - 改装价格与工期不再硬编码 `30%` 或 `1/10`，而是由 `compute_component_diff_refit_quote` 逐项比对旧舰已装部件与目标改型蓝图的差异，按 **新换件实时 JIT 料费 + 船坞拆装工时与泊位运营费 + 改造成本与工装摊销 + 科研摊销 + 垄断利润 − 旧部件按磨损自动折价回收抵扣** 叠加计算；未改动的原装部件原地保留其全部服役月数与高可靠性，被拆旧件自动退役停费（100% SFC 守恒）；
  - **两档施工体制**：凡未改动龙骨/核心结构且变更子系统占比 `<= 45%` 的局部换装，自动采用**非龙骨局部轮流/外舷改装（`RollingZoneExterior`）**——仅多 `+25%` 分区隔离施工工时，**不将巨舰抽离驻防编队**，商业租户照常营业（`85%` 租金）且相邻军事区照常训练；超过阈值的龙骨/全舰大拆才走**全舰干坞大拆（`FullDrydockOverhaul`）**，按星系跳数返航扣留船坞，领主 AI 依据星区数量与战备状态实施轮换进坞比例上限（战时至少保留 `75%` 在编、平时保留 `50%`）。
- **中大型舰和平期 7 模式平战结合运营与 4 套局势预设（`peacetime_ops.rs`）**：
  - 中/大型及泰坦舰在和平期无需白交巨额维保费空耗在港：可在 **全装战备待命 / 停港商用租舱+隔壁军训 / 武装商运带员外租 / 深空巡天与浮动科研母舰 / 轨道移动工厂与边疆基建 / 皇家巡狩威慑与反腐 / 轨道封存减负** 7 种模式间按单舰或一键局势推荐预设自由切换（所有租金、维保冲抵、科研实验费、星港改舱工费均严格遵守 100% SFC 守恒）；同时用真实战时动员清租延迟（`10–75` 日）与平战改舱战斗惩罚（猝不及防遇袭仅发挥 `45%–70%` 战力）形成深层战略权衡。
- **战场残骸矛/盾克制情报闭环 × 深空噬星虫潮三幕史诗危机（`combat_intel.rs` + `void_swarm.rs`）**：
  - 每次人类列强内战与抗虫海战都会按真实敌方武器/护甲/近防配比回收残骸样本（`EnemyCombatIntel`），实时转化为针对敌方弱盾通道的打击加成与受击减免，并驱动母国及盟国巨企的 `PRM+` 蓝图与改装研发，自然涌现“交战收集残骸 → 研发针对性反制方案 → 改装舰队克制敌手”的矛与盾演化博弈；
  - 噬星虫潮严格按**三幕史诗曲线**展开：第一幕突袭期未知生物再生使人类常规动能仅发挥 `45%` 杀伤（热能 `55%`），配合高强度多路虫群（最高 8 波 / 100 艘在场生物舰）深入席卷大片星海；第二幕联军总动员靠实战残骸、`TradePact` 情报共享与深空科研母舰推进生物弱点尸检（`40% / 75% / 100%` 节点）；第三幕巨企量产并改装抗虫热能+近防战舰，解锁 **`2.00×` 热能生物烧灼杀伤**与 `-30%` 强酸减免，顶住攻势后逐步反推焚毁全部母巢。
- **双层在役维保现金流 × 动态凸权重裁减与真实性能折损（PBL / SLA，100% SFC 守恒）**：
  - **第一层（买方势力/行商 → 承建巨企）**：在役舰船按月缴纳整舰维保 SLA 服务费（`base_hull_sla_fee >= 1.35×` 装舰零件基础维护之和），既成为造船巨企穿越订单周期的经常性现金流支柱，又构成领主常备舰队规模的天然财政天花板；
  - **第二层（承建巨企 → 外部部件商 / 内部驻场技工）**：每艘船按真实装舰零件清单（`InstalledPartLifecycleV2`）逐件按月计费（外购件付给 `ComponentVendor`，自产件付给 `Households`）；**一旦某零件在战斗中被击毁（`Destroyed`）或在进坞大修/改装换新退役（`Scrapped`），该零件维保费即刻归零！**
  - **动态凸权重维保裁减（`MEL` 最低放行清单）与性能折损**：当买方因和平期封存（`22%` SLA）或国库短缺而压低实际 SLA 实付额时，承建巨企按实收 `<= 76%` 封顶该舰零件维保预算，并从**最不影响核心性能的部件类别开始**以 `500 bp` 步长逐级裁减（基础重要度权重：`Cabin 60 < HullShell 85 < Weapon 105 < Control 120 < Thruster 135 < Radiator 155 < Reactor 185`）。每个部件的边际影响权重随裁减深度 $d = 10000 - f$ 呈凸函数上升（$\times (10000 + d^2 / 750) / 10000$）：当低权重部件 1 被裁至 `80%` 时，其动态权重自然反超仍处 `100%` 的部件 2，后续裁减自动平滑转移至部件 2 达成凸均衡。欠维保部件实时产生凸型性能折损（`effective_perf_bp` 与整舰加权 `deferred_maint_perf_bp`，`42%–100%`），直接作用于部位火力/护甲/推力/航速/燃耗、战时故障率、延保磨损累积并暂停 Duane 可靠性爬坡。

### 理念 5：百万人口太空移动城市、极难打爆与部位破坏 + 跳帮夺舰
- 大型舰承载 `15–50 万` 自然人、泰坦承载 `150–500 万+` 自然人，按 `OriginCohort` 聚合记账与来源星球人口池 100% 守恒；舰内真实运行商业街、水培园与随舰车间，过境星球必须由船东账户实盘付费买补给并缴港务税（且禁止买穿当地口粮）。
- 百万吨级蜂窝隔舱巨舰在常规海战中极难瞬间打爆，战斗按 **5 大部位**（`bow_armor / weapon_batteries / thruster_nozzles / reactor_radiators / airlocks_citadel`）独立结算战损与零件损毁；推进被打残则触发 **`LimpHome` 拖残躯返港**。想彻底剥夺敌国主力舰或泰坦，要么打残近防与气闸后派陆战队**逐格跳帮巷战整舰活捉**，要么**占领其母国全部补给港困死饿垮**。

### 理念 6：无唯一最优解的多层博弈 AI 与 `vtruth` 真值认知隔离
- **严格零作弊（`vtruth` 隔离）**：所有领主 AI 与公司 AI 严禁读取随机种子、未拟合的隐藏宇宙物理真值、对手未公开蓝图草稿、未侦破地下密约或未送达审计的贪腐真值，且有专门的自动化单测（`strict_vtruth_isolation_and_rayon_par_iter_bit_exact_determinism`）逐比特断言篡改隐藏真值后 AI 输出 100% 不变。
- **循环克制与动态均势**：
  - **地缘层**：遵循 Walt 威胁均势理论与 `socialsim B2` 稳定集条件结盟——无外患且均势时多极互殴扩张；单国独大触发反霸同盟遏制；噬星虫潮入侵触发全人类零内战联防；虫潮肃清（`Purged`）后同盟自然瓦解、重回多极博弈。
  - **内政层**：Olson 坐寇模型（用低价民生进口关税换取高人头/消费税空间，精准贴着罢工疲劳悬崖榨取最大可持续军费）+ Stackelberg 分而治之拆解四支柱地下叛乱同盟 + `1A` 议会共和制党鞭拉票求解。
  - **军工层**：尺度不变预测遗憾匹配（`PRM+`）驱动 5 大循环克制积木学说（`SpinalKineticKiter` / `HoneycombPDWall` / `BoardingAssaultCarrier` / `AntiSwarmThermalSweeper` / `ArmedLogisticsArk`）动态反制，虫潮一旦 `Purged` 立刻遗忘过期对虫战报，切回针对存活人类列强的克制构型。

### 理念 7：纯原创世界观文案与实事求是工程文化
- 全部玩家可见 UI、日志、事件、教学与设定文案必须 100% 留在 StarCompany 原创星际商业帝国世界观内，严禁混入任何外部游戏作品专有名词。
- 数值验证一律以实跑日志、单测与百年压测原始数据为准，严禁写外部脚本替代 Rust 内核计算结果或粉饰缺口。

---

## 3. 核心玩法子系统与数学/状态机实现细节

| 子系统 | 核心源码 | 关键机制与数据契约 |
|---|---|---|
| **闭环双账本（SFC `I1–I4`）** | [ledger.rs](../crates/sc-core/src/v2/ledger.rs) | 仅创世（`seal()` 前）允许 `External` 注入；之后任意账户转账严格零和（`I1` 总额守恒、`I2` 非负约束、`I3` 托管与债务对平、`I4` 终结单托管归零）。支持原子批次 `commit_batch`（微型增量 `BTreeMap` 预校验，零全账本深拷贝）。 |
| **8 行业国内企业经济与出清** | [planetary.rs](../crates/sc-core/src/v2/planetary.rs), [corporate_market.rs](../crates/sc-core/src/v2/corporate_market.rs), [vic3_economy.rs](../crates/sc-core/src/v2/vic3_economy.rs) | 每颗运营星球孕育 8 行业独立 `DomesticFirm`，通过纯整数注水出清（water-filling）决定产量、就业、工资与市场价格；开局纯国内闭环，签署 `TradePact` 互开市场条约后接入含跨跳运费与双边关税的星际行情；`c_safe` 安全垫保留 6 月固定费 + `rd_reserve`（下限 `680 Cr`）+ 最小龙骨料款 + 排队预付料款。 |
| **统一六大领域研发 × 10 部件商 × 专利交易所** | [patent_ecosystem.rs](../crates/sc-core/src/v2/patent_ecosystem.rs), [corp_science.rs](../crates/sc-core/src/v2/corp_science.rs) | 6 大领域（龙骨引力材料 / 火炬推进 / 超导排热 / 火控超算 / 脊柱重炮近防 / 闭环生态穹顶）；`SetActiveRdFrontiers` 同步推进领域 `FoM` 与底层物理定律/材料表征；10 家 `ComponentVendor` 吃民船单自研，支持 `15%–45%` 共生参股与战时断供/抗虫解禁。 |
| **三维多甲板分层造船、双通道重力与逐舱室战损** | [ship/mod.rs](../crates/sc-core/src/v2/ship/mod.rs) (`layout` / `geometry` / `physics` / `networks` / `damage` / `diagnose`), [ship_blocks.rs](../crates/sc-core/src/v2/ship_blocks.rs) | 1/2/3/4 层立体甲板（`6/18/36/60` 格）；**表面装甲护盾 × 外部武备小艇挂载 × 内部固定工程舱与可换毛坯空间舱**三域解耦；大型/泰坦封闭深核格（`2/6` 格）硬禁外挂；纯整数牛顿自引力/潮汐梯度 + 三态表观重力 + 质心偏航 + 三轴截面应力；7 步逐舱室穿透战损、弹药库直扣与 `<= 3500 bp` 殉爆封顶、连通分量电力/散热降载阶梯与 5 部位只读投影；支持 `DesignMultiDeckBlueprint` 命令与 `/api/v2/ship_deck.preview` 实时预演。 |
| **7 大车间 × 3 级船坞 × 零囤货 JIT 锁料** | [corp_industry.rs](../crates/sc-core/src/v2/corp_industry.rs), [locked_supply.rs](../crates/sc-core/src/v2/locked_supply.rs), [yard_orders.rs](../crates/sc-core/src/v2/yard_orders.rs) | 严禁囤货买料；`/api/v2/order.quote` 与 `StartShipBuild` 通过 `quote_hash` 锁价；7 车间支持 `DedicatedFlowLine`（-30% 工时/-10% 料耗）/ `FlexibleJobShop` / `OemOutsource`；3 级船台隔离小/中/大型与泰坦工期；`RollingMilestone` 三期托管 + 断供 `LayupMooring` 轨道封存。 |
| **路演推销、62% 原型机、Duane 可靠性与双层 SLA 维保** | [ship_pitch.rs](../crates/sc-core/src/v2/ship_pitch.rs), [corp_logistics.rs](../crates/sc-core/src/v2/corp_logistics.rs), [public_finance.rs](../crates/sc-core/src/v2/public_finance.rs) | `Draft -> Pitch -> 最多3轮议价 -> Prototype(62%工时) -> SeaTrial -> Block I`；Duane 曲线将试车/海试/实战/在役件月转化为 `reliability_bp`；月结执行 `Polity -> Corp` 整舰 SLA 维保与 `Corp -> Vendor/Households` 单零件维保（损毁/换装即停费）。 |
| **部位战损、三维多甲板跳帮、强制陆战与舰内情报** | [military.rs](../crates/sc-core/src/v2/military.rs), [occupation.rs](../crates/sc-core/src/v2/occupation.rs), [force_transfer.rs](../crates/sc-core/src/v2/force_transfer.rs), [ship/boarding_graph.rs](../crates/sc-core/src/v2/ship/boarding_graph.rs), [ship_intel.rs](../crates/sc-core/src/v2/ship_intel.rs), [boarding_combat.rs](../crates/sc-core/src/v2/boarding_combat.rs), [ground_warfare.rs](../crates/sc-core/src/v2/ground_warfare.rs), [regional_combat.rs](../crates/sc-core/src/v2/regional_combat.rs), [space_city.rs](../crates/sc-core/src/v2/space_city.rs), [ship_cohorts.rs](../crates/sc-core/src/v2/ship_cohorts.rs) | 单源占领推导（`orbital_control_by` vs `occupied_by`，豁免虫群）；零镜像两阶段兵力转移与单一 `finalize_ship_removal` 入口；三维 `u64/u128` 跳帮连通图 + 统一 `effective_defense()`（防爆门/供电耦合机枪塔/走廊重炮/放气阀）；拆波不变合并防空拦截 + 实时外舰增援（含 1–2 跳驰援）+ 4 跳帮任务计划 + 舰内情报迷雾/间谍渗透/改装过期诱饵（`vtruth` 零作弊）；强制地面登星、轨道封锁轰炸与持久化日级 AI `InvasionTask`；百万人口舰城与 `OriginCohort` 零漂移守恒。 |
| **封臣/总督/直辖治理、行商世家、地方船厂与 1A 议会革命** | [governance.rs](../crates/sc-core/src/v2/governance.rs), [voyagers.rs](../crates/sc-core/src/v2/voyagers.rs), [regional_shipyards.rs](../crates/sc-core/src/v2/regional_shipyards.rs), [rebellion_regime.rs](../crates/sc-core/src/v2/rebellion_regime.rs), [policy.rs](../crates/sc-core/src/v2/policy.rs) | 直辖距离效率衰减 $E(d,u)$ vs 驻地总督（按留存率缩放）/世袭贵族自主建设；贵族变产缴皇状特许金出海经商（跨航次抵亏净利贡税）；地方船厂静态底盘锚定 + T3 硬封顶；四支柱地下同盟起义、裂土独立与 `1A` 议会共和宪政转制及法案党鞭投票。 |
| **和平期巨舰平战运营、战场残骸克制情报与虫潮三幕危机** | [peacetime_ops.rs](../crates/sc-core/src/v2/peacetime_ops.rs), [combat_intel.rs](../crates/sc-core/src/v2/combat_intel.rs), [void_swarm.rs](../crates/sc-core/src/v2/void_swarm.rs), [ai.rs](../crates/sc-core/src/v2/ai.rs), [ai_sovereign_game.rs](../crates/sc-core/src/v2/ai_sovereign_game.rs), [ai_corp_game.rs](../crates/sc-core/src/v2/ai_corp_game.rs), [blind_box.rs](../crates/sc-core/src/v2/blind_box.rs) | 7 种中/大型舰和平期平战结合模式与 4 套局势推荐预设（含非龙骨局部轮流改装不停租不停训共存）；战场残骸取证与矛/盾武器克制倍率（接入 `military.rs` 与 `PRM+` 针对性反制改装）；深空噬星虫潮三幕危机弧线（`45% -> 200%` 热能弱点破译曲线 + 最高 8 波/100 生物舰）与威胁均势/`B2` 反霸/坐寇压榨/议会党鞭 AI。 |

---

## 4. 系统技术架构与五大工程铁律

### 4.1 Workspace 分层架构图

```mermaid
flowchart TB
    subgraph Clients["双端同源客户端 (零玩法数学)"]
        WebUI["Web / Tauri 2 界面<br/>web/js/*.js (24 V2 模块 + 28 张多甲板美术 + morphHtml)"]
        CLI["无头终端 / Agent 客户端<br/>crates/sc-cli (schema / state / cmd / watch)"]
    end

    subgraph Server["权威房间服务端 crates/sc-server"]
        HTTP["Axum HTTP API<br/>/api/room.* · /api/v2/schema · /api/v2/*.preview · /api/v2/order.quote"]
        WS["WebSocket 实时同步总线<br/>/ws/rooms/{room_id} (独立 lord_rev / corp_rev)"]
        Actor["RoomActor (每房间独立 OS 线程)<br/>SeatCommand 幂等执行 · 故障回滚 · 关键帧降速"]
    end

    subgraph Core["纯整数确定性内核 crates/sc-core"]
        Engine["v2::engine (apply_command / step_day_v2)"]
        Rayon["Rayon 多核并行求值 (只读快照 -> 排序归并提交)"]
        Ledger["SFC 闭环双账本 (I1-I4) + OriginCohort 人口守恒"]
        Proj["v2::projection (SeatView 席位隔离投影 & 脏段 Diff)"]
    end

    subgraph Infra["三层数据、Lua 5.4.7 沙箱与持久化"]
        Data["crates/sc-v2-data (Layer-1 纯整数 JSON)<br/>data/v2/** · mods/** · schemas/v2/**<br/>纯整数门禁 · 冲突合并 · Q30 拟合 · LUT 烘培 · 128兵种 UnitBitSet"]
        Lua["crates/sc-v2-lua & sc-script (Layer-2 确定性 Lua 5.4.7)<br/>scripts/v2/** (字节码门禁 · 瞬态 TruthHost 未来物理 · 常驻缓存 SeatHost 月结)<br/>严格日跳 0 Lua，高频曲线启动一次性烘培入 Rust LUT"]
        DB["crates/sc-storage (SQLite WAL)<br/>v2_rooms · v2_live_state · v2_snapshots · v2_cmd_log · v2_bundle_blobs · v2_room_epochs"]
    end

    WebUI <-->|WS + HTTP| HTTP
    WebUI <-->|实时 Patch| WS
    CLI <-->|HTTP + WS watch| HTTP
    CLI <-->|WS 协同观测| WS
    HTTP --> Actor
    WS --> Actor
    Actor --> Engine
    Engine --> Rayon
    Engine --> Ledger
    Actor --> Proj
    Proj -->|逐席位独立 Diff| WS
    Actor <--> Lua
    Lua <--> Data
    Actor <--> DB
```

### 4.2 五大不可违背的工程铁律

1. **铁律一：单一权威接口（Web UI 与 `sc-cli` 100% 同源共进）**
   - 全部玩法操作统一收口于 `SeatCommand`（[types.rs](../crates/sc-core/src/v2/types.rs)），全部可见状态统一由 Rust `SeatView`（[projection.rs](../crates/sc-core/src/v2/projection.rs)）投影。
   - WebSocket 浏览器玩家与 `sc-cli`（HTTP `POST /api/room.cmd`）进入同一个 `RoomActor::execute_seat_command()`，落盘 SQLite 并立即向所有连接浏览器广播无刷新 `Patch` / `ClockState`（`【CLI同步】` 提示严格隔离在当前操作席位，零跨席泄密）。
   - Agent 协同操控已打开浏览器房间用 `sc-cli room attach <room_id> --role <lord|corp>`（仅 loopback 开启 `copilot: true`，绝不踢掉人类玩家）；只读旁观用 `sc-cli watch`（`observer: true`，不影响 `TimedLease` 计时器）。

2. **铁律二：100% 纯整数确定性多核 Rust（`0` 浮点、`0` `HashMap`）**
   - `crates/sc-core/src/v2/` 内严禁出现任何 `f32`/`f64`、严禁出现任何 `HashMap`/`HashSet` 或系统时间/非确定性随机源。
   - 全部小数用 `Milli(i64)`（`1_000 = 1.0`）、基点 `bp`（`10_000 = 100%`）与中间 `i128` 防止乘法溢出；全部映射/集合使用有序 `BTreeMap` / `BTreeSet`；随机数仅用确定性 `DetRng`（FNV-1a / SplitMix）。
   - `rayon::par_iter()` 并行计算（多星系海战、7 国月度战略 AI、7 巨企月度博弈 AI）严格遵循 **“只读 `&WorldV2` 并行产出带确定性 Key 的指令列表 → 主线程按排序 Key 顺序提交”**，确保多核结果逐比特复现。

3. **铁律三：100% SFC 资金守恒与自然人 `OriginCohort` 守恒**
   - `world.ledger.seal()` 之后严禁任何模块通过 `External` 凭空造钱或销毁信用币；任何新消费、税收、违约金、维护费、特许金都必须有明确的**转出账户与转入账户**。
   - 任何涉及舰船船员、陆战队、乘客、俘虏、伤亡、移民、俘获或殖民的人口变动，必须与 `PlanetPopPool` 按来源星 `origin_planet` 精准核对。
   - `RoomActor` 内置故障熔断：一旦 `ledger.verify_invariants()` 失败，立即冻结时钟、写入 `v2_audit_incidents` 并回滚至最近已校验快照，绝不带病运行或 panic 崩服。

4. **铁律四：三层解耦（JSON 数值 × Lua 5.4.7 逻辑/公式 × Rust 基础算子/LUT）+ 严格 0-Lua 日跳**
   - `data/v2/` 承载全部静态纯整数参数（拒绝任何浮点数与重复键）；`scripts/v2/` 承载全部规则逻辑、公式 DAG（`formulas/daily_curves.lua` 启动一次性烘培进 `< 3 ms` / `~8 KB` 的 Rust LUT 查表库）、每局过程化未来物理（`cosmos/{generate,eval}.lua` 仅在瞬态隔离 `TruthHost` 执行）与月度策略导演（`directors/`、`ai/`、`governance/`、`economy/`、`world/`、`narrative/`，模块表在编译期一次性求值并常驻缓存）。
   - `step_day_v2` 的日常推进**严格 0 Lua 跨界**（`DailyLuaCalls == 0`）。
   - 热重载通过 `sc-cli lua-reload` 原子生效：先在临时校验 VM 跑字节码门禁（禁浮点、禁 `pairs`、禁 `OP_SETUPVAL`）、LUT 烘培、0-Tick 冒烟测试与 `dense_id_tables` 结构一致性门禁，任一步失败即 fail-closed 保留在线房间旧 VM 零受损；成功后连同内容寻址归档包一并原子写入 SQLite `v2_bundle_blobs` 与 `v2_room_epochs`，保障跨版本/重启比特级可回放（完整 Mod 规范见 [`docs/MODDING_GUIDE.md`](MODDING_GUIDE.md)）。

5. **铁律五：零前端玩法数学 + 无闪烁 `morphHtml` DOM 补丁**
   - 前端 `web/js/` 严禁重复任何物理验算、报价、税率、GDP、Voronoi 几何或教学判定逻辑（预览全部走 Rust 端点 `/api/v2/component.preview`、`/api/v2/blueprint.preview`、`/api/v2/ship_deck.preview`、`/api/v2/ship_refit.preview`、`/api/v2/order.quote`）。
   - 活跃 V2 面板必须通过 [`morphHtml`](../web/js/dom_morph.js) 做差量 DOM 补丁（禁止对主容器整块 `innerHTML` 导致闪烁和滚动条重置），美术底图使用 `decoding="sync"`，次级详情折叠进 `<details class="v2-fold">`。

---

## 5. 引擎主循环精确执行时序（日跳 × 月结）

入口函数：[`step_day_v2`](../crates/sc-core/src/v2/engine.rs#L2492-L2637)。新增任何按日或按月演化的系统时，**必须按因果依赖插到准确位置**：

### 5.1 每日 Tick（严格 0 Lua 调用）
1. `world.ledger.seal()` & `settle_legacy_orders`（检查游戏结束门控）
2. **公司工业与科研日推进**：
   - `corp_science::step_science_bench_tests_day`（试车台点火倒计时与实证样本产出）
   - `ship_pitch::step_ship_pitch_day`（原型舰海试校准与状态推进）
   - `corp_industry::step_corp_industry_day`（7 大车间 FIFO 排产、3 级船坞建造进度、JIT 锁料阶段推进）
   - `corp_logistics::step_corp_logistics_day`（物理商船队航行交付与采矿）
   - `contracts::settle_npc_procurement_deliveries`
3. **军事、部位战损、跳帮与太空城市日推进**：
   - `consolidate_idle_retreat_splinter_fleets`（闲置撤退/已满员预备分舰队自动归建主力舰队）
   - `military::step_military_day`（Rayon 并行多星系海战、补给、训练、撤退）
   - `boarding_combat::step_boarding_combat_day`（陆战队逐格跳帮夺舰，挂载在舰多兵种/曜髓基因禁卫狭廊克制倍率）
   - `ground_warfare::step_ground_warfare_day`（行星多兵种整编倒计时、`GenePaladin` 淬炼淘汰回流、6 战区 + 真空门禁有限战线登陆战日推）
   - `space_city::step_space_city_day`（百万级移动舰城随舰车间/过境星港付费补给）
   - `peacetime_ops::step_peacetime_ship_ops_day`（中大型舰星港平战改舱倒计时与状态切换）
   - `regional_combat::step_regional_combat_day`（五大部位修复、`LimpHome` 拖返与断港饿垮判定）
   - `policy::advance_support`（战争支持度日更）
4. **深空生态与政治危机日推进**：
   - `survey::tick_survey_agencies_day`（独立勘探局）
   - `voyagers::step_voyagers_and_nomads_day`（行商世家与中立游商航行套利）
   - `blind_box::step_blind_box_day`（深空盲盒奇遇）
   - `regional_shipyards::step_regional_shipyards_day`（地方船厂排产）
   - `rebellion_regime::step_rebellion_regime_day`（地下同盟起义、停战请愿、议会法案表决倒计时）
   - `void_swarm::step_void_swarm_day`（虫潮预警、破界、生物质吞噬与波次孵化）
   - `wild_factions::step_wild_factions_day`（第 3 年 4 大深空野生阵营觉醒、战报残骸一次性打捞与据点状态推进）
5. **纯 Rust 日级战术 AI（`ai::react_daily`）**：舰队机动、联军推进、接敌/撤退与船厂日级响应，通过标准 `apply_command` 执行。
6. **日历推进与银行日结**：`world.clock.day += 1` → `banking::settle`。

### 5.2 月末 1 日宏观边界（`day % 30 == 0`）
1. 重置各国月度财政累加器；全银河存活舰船 `age_months += 1`。
2. `policy::apply_pending` → `corp_science::settle_science_and_patents_month` → `governance::refresh_capital_distances`。
3. `contracts::settle_concessions_month` → `peacetime_ops::settle_peacetime_ship_ops_month`（**中大型舰和平期租舱租金/商运维保冲抵/边疆基建/深空科研残骸破译/巡狩反腐与非龙骨局部轮改共存月结**）→ `corp_logistics::settle_corp_logistics_and_finance_month`（**双层在役 SLA 整舰/单零件维保费在此按月结算，封存舰按 `22%` 计费**）。
4. `planetary::settle_planetary_economy_month`（8 行业国内企业注水出清）→ `policy::settle`（真实购买力驱动星球疲劳与骚乱）→ `settle_colonies_and_rd_month` → `governance::settle_governance_month`（直辖/总督/贵族税收与审计）。
5. 股权与资本市场：`exchange::tax` → `patrimony::invest` → `corporate_market::settle_post_tax_dividends_capex_and_ma` → `banking::rebalance` → `planetary::run_vassal_and_governor_planet_ai` → `vic3_economy::settle_monthly_markets_and_charter`（**`c_safe` 分红护栏与帝国宪章分成**）→ `banking::recover_month` → `vic3_economy::lift_solvent_receivership_post_recovery`（月结清偿逾期贷且恢复安全垫后自动解除托管）→ `dynasty::update` → `nobility::record`。
6. 高阶系统月结：`ship_pitch::step_admiralty_modernization_month` → `space_city::settle_space_city_month` → `patent_ecosystem::settle_patent_ecosystem_month`（**统一 6 领域专注度天花板 `FoM` 演化与 10 部件商研发**）→ `voyagers::settle_voyagers_and_nomads_month` → `regional_shipyards::settle_regional_shipyards_month` → `rebellion_regime::settle_rebellion_and_parliament_month` → `void_swarm::settle_void_swarm_month` → `ground_warfare::settle_ground_warfare_month`（常备陆军/禁卫稳定剂月度维护）→ `wild_factions::settle_wild_factions_month`（4 大野生阵营非对称生态流、受限舰船补给与边缘劫掠）。
7. **多文明 × 多巨企战略 AI 月度规划（Rayon 并行）**：`ai::plan_month_ai` + `blind_box::plan_ai_blind_box_sample_redemptions` → 按序通过 `apply_command` 提交。
8. `world.ledger.flush_month_report(month)`（强制执行月度账本守恒校验）& `world.total_months_settled += 1`。

---

## 6. 全代码库模块与文件地图

### 6.1 Workspace 7 个 Crate 与三层数据/Mod 目录总览
- [`crates/sc-v2-data`](../crates/sc-v2-data/src/lib.rs)：Layer-1 纯整数 JSON 编译器与合并器（42 份官方 JSON，拒浮点/拒重复键/冲突墓碑）、`fast_json_pointer` 零分配寻址、开放式 128 兵种 `UnitBitSet([u64; 2])`、纯整数数学算子、一维/二维 LUT 烘培库与 `Q30 i128 LDLᵀ` 经验拟合引擎。
- [`crates/sc-v2-lua`](../crates/sc-v2-lua/src/lib.rs)：Layer-2 确定性 Lua 5.4.7 沙箱运行时（48 份官方 Lua 脚本）、字节码门禁（拒浮点/`pairs`/`OP_SETUPVAL`）、指令 Gas 限制、瞬态 `TruthHost` 未来物理评估与线程局部常驻 `BUNDLE_LUA_RUNTIMES` 模块缓存池。
- [`crates/sc-core`](../crates/sc-core/src/v2/mod.rs)：Layer-3 纯整数确定性多核模拟算子与执行内核（`PolicyHost` 抽象支持多线程并行 `V2LuaPolicyHost` 与 `NullPolicyHost`，已彻底移除旧 V1 代码以及 `sc-app`/`sc-data` 历史遗留包）。
- [`crates/sc-script`](../crates/sc-script/src/v2.rs)：委托至 `sc-v2-data` / `sc-v2-lua` 的编译包加载门面（支持 `SC_MOD_DIRS` 多 Mod 栈加载）。
- [`crates/sc-storage`](../crates/sc-storage/src/v2.rs)：SQLite WAL 持久化（`v2_rooms` / `v2_live_state` / `v2_snapshots` / `v2_cmd_log` / `v2_audit_incidents` / `v2_bundle_blobs` / `v2_room_epochs`）。
- [`crates/sc-server`](../crates/sc-server/src/room.rs)：Axum HTTP + WebSocket 权威多人房间服务（每房间独立 OS 线程 `RoomActor`、多房间 Barrier 2PC 原子在线热重载、归档包重启恢复与故障自动回滚）。
- [`crates/sc-cli`](../crates/sc-cli/src/main.rs)：与 Web 同源的无头控制端与 Mod 校验工具（`schema` / `catalog` / `mod-check` / `room` / `state` / `cmd` / `batch` / `order-quote` / `step` / `clock` / `ai` / `lua-reload` / `rollback` / `watch`）。
- **数据、脚本与免编译扩展能力**：`data/v2/`（42 份基础纯整数 JSON，含 `ship/hull_topologies.json` 数据驱动三维船体拓扑与 `ui/dynamic_commands.json` 免编译动态交互命令）、`scripts/v2/`（48 份确定性 Lua 脚本，含 `commands/custom_actions.lua` 动态命令路由与 `ui/ext_view.lua` 免编译 `SeatView.ui_ext` 面板扩展）、`schemas/v2/`（JSON Schema 2020-12）、`mods/example_fast_crises/` 与 `mods/example_custom_physics_and_unit/`。

### 6.2 `crates/sc-core/src/v2/` 核心模块速查表

| 领域 | 关键文件 | 职责说明 |
|---|---|---|
| **数据结构与指令契约** | `types.rs` (5.7k)、`projection.rs` (5.9k)、`engine.rs` (5.3k) | `WorldV2`、`SeatCommand` + 穷举 Schema 注册表、`SeatView` 席位隔离投影与脏段 Diff、主命令分发与日/月主循环 |
| **账本、金融与宏观经济** | `ledger.rs`、`vic3_economy.rs`、`planetary.rs`、`corporate_market.rs`、`exchange.rs`、`banking.rs`、`public_finance.rs`、`policy.rs` | SFC `I1–I4` 双账本、8 行业国内企业注水出清、贸易门与关税、股权市场、国债与公司债、民生购买力与战争疲劳 |
| **统一研发、专利与部品** | `patent_ecosystem.rs` (5.5k)、`corp_science.rs` (2.9k) | 6 领域专注度天花板与 `FoM` 达标定代、10 部件商民单飞轮与共生股权、专利交易所、试车台与 Duane 可靠性爬坡 |
| **三维多甲板造船、异星/活体舰内构、积木、车间与 JIT** | `ship/{mod,layout,geometry,physics,networks,damage,diagnose,alien_hulls}.rs` (4.3k)、`ship_blocks.rs` (6.8k)、`ship_pitch.rs` (5.2k)、`corp_industry.rs` (4.0k)、`locked_supply.rs` (3.8k)、`yard_orders.rs`、`contracts.rs` (4.5k)、`corp_logistics.rs` (2.0k) | 1–4 层 `6/18/36/60` 格三域多甲板架构、双通道重力/截面应力与 7 步逐舱室穿透战损；5 族异星/活体虫舰确定性 SplitMix64 内构生成器（`IronfangScrap`/`StarweaveCrystal`/`SilicantForge`/`InversewakeRift`/`VoidOrganism`，27 种舱室语义与 26 张离线 `.webp` 素材）；积木宏块 4 约束求解、主动路演与 62% 原型海试、7 车间 × 3 级船台、零囤货锁料报价、分阶段托管与双层 SLA 维保 |
| **战争、陆战跳帮、和平运营、残骸克制与舰城** | `military.rs`、`occupation.rs`、`force_transfer.rs`、`ship/boarding_graph.rs`、`ship_intel.rs`、`ground_warfare.rs`、`combat_intel.rs`、`peacetime_ops.rs`、`regional_combat.rs`、`boarding_combat.rs`、`space_city.rs`、`ship_cohorts.rs`、`mobilization.rs` | 多星系并行海战与残骸矛/盾克制采样（含活体器官采样 `bio_excision_bonus_bp` 幕次/国家/银河三层封顶）；单源 `orbital_control_by`/`occupied_by` 占领推导与原子兵力转移（含 `carrying_sample` 不可合并携样切片）；三维多甲板逐格跳帮、统一 `active_neighbors` + `effective_defense_with_snap`（13 类工事 + 环境伤害 + 裂隙 3 相位 + 铁牙封堵墙 + 虫舰破口自愈/强切/深核定时斩首）、合并防空外舰驰援、舰内情报迷雾（双世界字节一致零泄漏）；21 兵种 × 6 战区强制陆战征服与日级 `InvasionTask`；中大型舰和平期 7 模式运营、5 部位战损与百万人口舰城 |
| **政体治理、行商、地方船厂、野生入侵与虫潮** | `governance.rs`、`voyagers.rs`、`rebellion_regime.rs`、`regional_shipyards.rs`、`blind_box.rs`、`wild_factions.rs`、`crisis_budget.rs`、`void_swarm.rs`、`survey.rs`、`galaxy_gen.rs`、`territory_geom.rs` | 直辖/总督/贵族、世家传承、远洋行商世家与中立游商、地方船厂与静态底盘防复利、四支柱叛乱与 `1A` 议会共和；4 大深空野生阵营不对称大入侵（`SporeCrusade`/`RiftIncursion`/`RelicCrusade`/`ProphecyStrike`）+ 4 半槽位 `CrisisDirector` + Y045 末星提交时守卫；深空盲盒与三幕噬星虫潮 |
| **多层博弈 AI** | `ai.rs` (4.5k)、`ai_sovereign_game.rs` (5.6k)、`ai_corp_game.rs` (5.1k) | 日/月调度、静态星图路由缓存、威胁均势/`B2` 反霸/坐寇压榨/议会党鞭、`PRM+` 非传递积木造船师与多企研发专利博弈 |
| **压测与基准示例** | `examples/two_century_7civ_swarm_bench.rs`、`examples/century_space_city_bench.rs`、`examples/closed_decade.rs` | 100/200 年 7 文明 × 7 巨企 + 虫群总压测、百年移动舰城压测、10 年闭环经济基准 |

### 6.3 前端 V2 全部 24 个原生 JS 模块（`web/js/`）与原创蓝图素材（`web/assets/ship_designer/`）
- **通讯与无闪烁渲染底座**：`v2_client.js`、`dom_morph.js`、`galaxy_v2_map.js`
- **领主侧 UI 与美术**：`lord_ui.js`、`lord_art.js`、`lord_tutorial.js`、`market_prices_panel.js`、`parliament_rebellion_ui.js`、`regional_shipyards_ui.js`、`void_swarm_ui.js`、`ground_wild_ui.js`（实时太空会战狙击一键下令、多兵种陆战自动最优配兵与登陆胜算推演、4 大野生阵营/熵蚀清剿共享视图）
- **公司侧 UI、三维多甲板设计院与美术**：`corp_v2_ui.js`、`corp_art.js`、`corp_v2_scene.js`、`corp_tutorial.js`、`ship_deck_svg.js`（共享三层多甲板 SVG 渲染器 + 电梯层切换器 + 4 种视觉滤镜，加载 `web/assets/ship_designer/` 下 28 张人族 `.webp` + `alien/` 下 26 张五族异星/活体虫舰 `.webp` 底图与脏器/舱室贴图，叠加铁牙封堵墙、裂隙折跃边、破口愈合度、环境危害与携样金标）、`ship_multideck_designer_ui.js`（三栏少字多图三维多甲板蓝图工作室，调用 `POST /api/v2/ship_deck.preview`）、`corp_lego_ui.js`（三维多甲板默认入口 + 2D 积木快拼 + 总师自动决策摘要与停港内饰 5 预设/实时 `POST /api/v2/ship_refit.preview` 差量核价）、`pitch_negotiation_ui.js`、`patent_exchange_ui.js`、`ship_cutaway_tabs_ui.js`（领主/公司双端五页签舰船剖面台，按 `allowed_plans` 自动显隐夺舰/活体采样/装药毁舰按钮并展示异星风格/免疫警报/裂隙相位倒计时）、`space_city_ui.js`、`voyager_charter_ui.js`、`blind_box_ui.js`

---

## 7. 性能工程经验与热点防劣化指南

本引擎在 Apple M1 Max（8 P 核 + 2 E 核，建议 `RAYON_NUM_THREADS=6` 避开宿主占用的 1–2 个大核、防止工作线程溢入小核引发自旋等待，详见 [`.agents/rules/multicore-cpu-saturation.md`](../.agents/rules/multicore-cpu-saturation.md)）本机上，在 100% 完成 42 份 JSON + 48 份 Lua 5.4.7 三层架构全迁移后，实测 **100 年（`36,000` 天）全银河多核仿真耗时 `164.96s`（`2.75 分钟`，较单核排队基线 `500.56s` 提速 `3.03×`）**（普通日 `P50 = 1.990ms`、`P95 = 3.199ms`，月结 `P50 = 71.889ms`），**400 年（`144,000` 天）完整长程仿真耗时 `655.78s`（`10.9 分钟`）**（全程无随年份二次方膨胀）。后续开发者写代码时务必严守以下性能纪律：

1. **绝不在每日循环中整对象 `.clone()` `WorldV2` 或 `Ledger`，账本日志用 `VecDeque` 零搬移**：
   - `Ledger::commit_batch`（[ledger.rs](../crates/sc-core/src/v2/ledger.rs)）仅记录受影响账户的微型 `BTreeMap<AccountId, i64>` 预校验叠加层，严禁恢复 `self.clone()`；
   - `Ledger::recent_postings` 已改为 `VecDeque<Posting>`（消除 `Vec::drain(0..1)` 每笔转账触发 200 条记录 `_platform_memmove`），且 `balances` 已有账户优先走 `get_mut` 零字符串克隆；
   - `ship_pitch::approve_and_fund_prototype` 等预演路径必须先做廉价材料/现金可行性预检，确认可行再做局部模拟。
2. **先做 `O(log N)` 非零库存/空队列拦截，再跑跨星系 BFS，并复用单遍运力与星球索引**：
   - 教训：`locked_supply::auto_replace_missing_materials` 曾因每天对空仓库做全星图航路 BFS 吃掉 `82.7%` CPU。现已改为先查库存 `> 0` 且在同日调用内复用 `BTreeMap` 路由缓存。
   - `corporate_market::DomesticFillCache` 与 `mobilization::all_polity_capacities` 在月末/日初一次性预建全银河政权运营星球列表、反向最短跳数表与各政权货船运力，直接透传给 `execute_domestic_fill_cached`，彻底消除 `O(fills × planets)` 与 `O(fills × ships)` 重复扫描（且 `mobilization::reserve_with_cap` 在已饱和时直接 `O(1)` 跳过重算）。
   - `military::step_military_day` 每政权用单源反向 BFS（`supply_good_core`）取代逐舰队全图寻路，并用单日空市缓存 + 预索引星球/运力缓存供日补给复用；仅对含 `>= 2` 派系的星系构建 `CombatShipSnap`，星堡围城仅遍历存在活跃舰队的星系。
   - `yard_orders::stage` 在无待料工单/无活跃采购单时必须 `O(1)` 早退；满船台时严禁调用跨星系 JIT 核价。
   - `space_city::step_space_city_day` 复用 Phase 1 预计算的 `DailySupplyNeeds`，避免 `execute_ship_port_call_resupply` 重复整船克隆与重算布局。
3. **每日迁移/兼容函数必须 `O(1)` 零拷贝早退**：
   - 如 `corp_industry::migrate_corp_v23` 与 `ship_cohorts::reconcile_or_migrate_ship_cohorts` 必须先做零堆分配只读检查，无脏数据时直接 `return`（曾合计吃掉 >15% CPU）。
4. **高频全局函数严禁 `O(fleets × all_ships)` 或在过滤所有权前解码能力**：
   - 教训：`mobilization::capacity` 曾先调用 `resolve_ship_capabilities` 再检查 `owned` / `cargo_cap_milli > 0`，`plan_tactical_fleet_aim_and_boarding_commands` 曾嵌套遍历 `fleets × ships`；改为单趟聚合与前置过滤后大幅提速。
5. **静态星图航路使用线程局部拓扑指纹缓存**：
   - 参考 `ai::StaticGalaxyRoutes` 与 `ai_sovereign_game::SovereignRouteTable::build_cached`，按星系拓扑与关键所有权哈希缓存全对最短跳数，不要在 7 国日循环里反复重算 BFS。
6. **防止百年共享技术池与蓝图目录无限膨胀**：
   - 地方船厂共享池扩散（`regional_shipyards::prune_superseded_shared_tech_entries`）按 `(creator_yard_id, hull_class)` 对已解锁扩散条目仅保留质量前 2 名（严格保护在建工单、在标 RFQ、活跃合同、帝国巨企条目及尚未解锁条目），将 35 年 `reg_rebel` 从 `15.04s` 压降至 **`0.42s`（35.8× 提速）**，400 年 `SharedTechEntries` 稳定封顶在 **`1,155`** 条；
   - `rebellion_regime.rs` 内政与议会判定直接读取 `O(1)` 的 `policy::support_bp` / `homeland_threatened`，避免重复构建完整 `policy::report()`。
7. **粗粒度 P 核并行，严禁高频日级微屏障（Apple Silicon 混合核铁律）**：
   - 实证教训：在 M1 Max（8 P 核 + 2 E 核）上，如果在日循环里对 `< 200 us` 的小列表高频触发 `rayon::par_iter()`，每天数次 Mach 内核线程唤醒 + E 核尾延迟会让内核态 `sys` 暴涨（35 年达 `41.18s`）反噬性能；
   - 正确模式：将 Rayon 严格用在粗粒度重计算上——`ai::plan_month_ai_buckets`（6 核实测 **3.31×–3.86× 提速**）、`corp_science::run_corp_science_ai_month`（7 家巨企纯数学拟合，**1.89×–1.95× 提速**）、月末 32+ 运营星球 `Phase 1+2` 与 24+ 路由对并行预计算，以及大星图 `>= 4` 战区并行海战；并验证 `RAYON_NUM_THREADS=1` 与 `6/10` 产出 100% 比特一致状态哈希（`hash=563a5cf96c660429`）。
8. **Rust 构建缓存管理（mandatory）**：
   - 固定使用仓库根目录共享 `CARGO_TARGET_DIR=<repo>/target` 与 `--release` 增量编译；**严禁无故 `cargo clean`**；如使用多 worktree，全部指向同一个 `CARGO_TARGET_DIR`。

---

## 8. 后续开发者与 AI Agent 接力开发 SOP

### 8.1 新 Agent 接手后的 5 分钟启动清单
1. 阅读 [`AGENTS.md`](../AGENTS.md)、[`.agents/rules/explicit-reasoning.md`](../.agents/rules/explicit-reasoning.md) 与 [`.agents/rules/multicore-cpu-saturation.md`](../.agents/rules/multicore-cpu-saturation.md)（输出可见思考过程、严守三层纯整数解耦、SFC 守恒与多核 CPU 满载排查纪律）。
2. 阅读本文档第 2–5 节以及 `data/v2/` 与 `scripts/v2/` 目录（旧 `scripts/rules/v2_rules.lua` 与 `scripts/ai/v2_ai.lua` 已彻底退役，全部数值在 `data/v2/**/*.json`，全部公式与逻辑在 `scripts/v2/**/*.lua`）。
3. 跑一次增量单测确认基线绿灯：
   ```bash
   CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace
   ```
4. 如需在线联调交互，启动 `sc-server` 并用 `sc-cli schema` / `sc-cli room create` / `sc-cli state` 实操：
   ```bash
   CARGO_TARGET_DIR="$(pwd)/target" ./target/release/sc-server --port 8765
   CARGO_TARGET_DIR="$(pwd)/target" ./target/release/sc-cli schema --seat corp
   ```

### 8.2 新增或改动任何玩法的四步同构演进清单（Mandatory）
每次增加新命令、新资源、新规则或新面板，必须在**同一个变更中**同步完成以下 4 层，不允许只改一半：

1. **Step 1 · 命令与自描述 Schema（`crates/sc-core/src/v2/types.rs`）**
   - 在 `SeatCommand` 增加/更新变体；
   - 补齐 `SeatCommand::kind_name()` 穷举分支与 `SeatCommand::schema_catalog()` 字段说明与 JSON 示例；
   - 补齐穷举往返单测 `seat_command_schema_catalog_is_exhaustive_and_roundtrips`；
   - 若新增规则/AI 权重字段，同步在 `V2RulesConfig` / `V2AiWeights` 加 `#[serde(default = "...")]`、`crates/sc-script/src/v2.rs` 加解析、`scripts/rules/v2_rules.lua` 或 `scripts/ai/v2_ai.lua` 加默认值。
2. **Step 2 · 纯整数权威执行与 SFC 账本（`crates/sc-core/src/v2/*.rs` + `crates/sc-server/src/room.rs`）**
   - 在 `sc-core/src/v2/` 实现纯整数状态变更（全部资金流经 `world.ledger.transfer` / `commit_batch`，全部人口变更同步 `PlanetPopPool` / `OriginCohort`）；
   - 在 `engine::apply_command` 接入执行路径（天然由 `RoomActor` 统一持久化与广播；若新增高危关键帧日志标签，同步加入 `room.rs` 的 `CRITICAL_KEYFRAME_TAGS`）；
   - 编写针对性单元测试（包含 `world.ledger.verify_invariants().unwrap()`、人口守恒及边界防刷校验）。
3. **Step 3 · 席位隔离投影与无头可读性（`projection.rs` + `sc-cli/src/render.rs`）**
   - 在 `SeatView` 增加只读字段，并在 **`diff_seat_views`（`projection.rs`）中同步登记脏段检测**（遗漏会导致 WebSocket 增量推送漏更！）；
   - 在 `crates/sc-cli/src/render.rs` 渲染该字段与可操作 ID，确保纯 CLI Agent 与浏览器人类拥有 100% 信息对等（严禁泄露隐藏真值或对方席位机密）。
4. **Step 4 · 零计算前端视图（`web/js/*.js`）**
   - 严格从 `SeatView` 字段渲染 UI，经由 `morphHtml` 更新 DOM；
   - 严禁在 JS 里重算公式；若需交互预览（拖拽积木、选材试算、实时核价），在 `sc-server/src/main.rs` 暴露只读 Rust 预览端点。

### 8.3 多 Agent 并发开发分工建议
本仓库模块化极清晰，适合用严格**无文件重叠**的并发子代理协作：
- 经济/治理线（`planetary.rs` / `governance.rs` / `rebellion_regime.rs` / `voyagers.rs`）
- 研发/造船/维保线（`patent_ecosystem.rs` / `corp_science.rs` / `ship_blocks.rs` / `corp_industry.rs` / `corp_logistics.rs`）
- 军事/虫潮/AI 线（`military.rs` / `regional_combat.rs` / `boarding_combat.rs` / `void_swarm.rs` / `ai_sovereign_game.rs` / `ai_corp_game.rs`）
- **统一由主协调者收口共享边界文件**：`types.rs`、`engine.rs`、`projection.rs`、`render.rs` 与 `web/js/corp_v2_ui.js` / `lord_ui.js`，避免合并冲突。

---

## 9. 强制验收门禁与百年基准压测标准

任何提交推送前，必须全部通过以下 **5 项门禁**：

### 门禁 1：纯整数与确定性容器静态红线
```bash
# 1. 确定性容器检查：结果必须为空（0 处 HashMap / HashSet）
rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ -g '!*.md' | rg -v "//"

# 2. 纯整数仿真算术检查：除创世螺旋坐标 (galaxy_gen.rs)、只读 Voronoi 疆域渲染 (territory_geom.rs)
#    以及少量日志文本格式化 (`as f64 / 100.0`) 外，全部仿真/经济/战斗/AI 模块必须为 0 处 f32/f64：
rg -n "\b(f32|f64)\b" crates/sc-core/src/v2/ -g '!galaxy_gen.rs' -g '!territory_geom.rs' | rg -v "//"
```

### 门禁 2：全部 24 个 V2 前端 JS 模块语法校验
```bash
node --check web/js/dom_morph.js web/js/lord_art.js web/js/lord_ui.js web/js/v2_client.js \
  web/js/corp_v2_ui.js web/js/corp_art.js web/js/corp_v2_scene.js web/js/corp_tutorial.js \
  web/js/galaxy_v2_map.js web/js/lord_tutorial.js web/js/market_prices_panel.js \
  web/js/corp_lego_ui.js web/js/pitch_negotiation_ui.js web/js/space_city_ui.js \
  web/js/patent_exchange_ui.js web/js/voyager_charter_ui.js web/js/ship_cutaway_tabs_ui.js \
  web/js/blind_box_ui.js web/js/regional_shipyards_ui.js web/js/parliament_rebellion_ui.js \
  web/js/void_swarm_ui.js web/js/ground_wild_ui.js web/js/ship_deck_svg.js \
  web/js/ship_multideck_designer_ui.js
```

### 门禁 3：全工作区测试 + 发布二进制零警告构建
```bash
CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace
CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli
```

### 门禁 4：活体 `sc-server` + `sc-cli` 端到端联调（改动命令/同步/UI 时必跑）
验证启动 `sc-server` 后，`sc-cli schema`、`sc-cli room create`、`sc-cli order-quote`、`sc-cli cmd`、`sc-cli step` 与浏览器同房零刷新实时同步。

### 门禁 5：100 年（`36,000` 天）七文明 × 七巨企 + 虚空虫群总基准压测（改动平衡/AI/经济/战争/研发时必跑）
```bash
CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-core --example two_century_7civ_swarm_bench
./target/release/examples/two_century_7civ_swarm_bench 100 45
```
**必须同时满足以下健康红线**：
- 完整运行至 `day = 36,000`（无早停、无 panic）；
- `Post-Genesis External Money Drift = 0 mCr` 且 `Human OriginCohort Drift = 0 persons`；
- 非泰坦单舰 `fp <= 35M / hp <= 95M`，泰坦单舰 `fp <= 110M / hp <= 450M`（零复利爆炸）；
- **战前（Y001–Y045）**：活跃多极攻伐、殖民、总督/分封/议会演化与远航世家涌现；
- **虫潮期（Y045–肃清）**：人类文明内战归零、全银河互签 `TradePact` 联防并实质击杀虫群直至 `FinalStage = Purged`（或可控良性拉锯）；
- **战后（肃清–Y100）**：重新涌现 `B2` 反霸同盟与多极均势竞争，公司 AI `PRM+` 切回人类克制流派，多国巨企研发呈现 `Gen.2–Gen.6` 健康专精梯度，整舰 SLA 维保净毛利为正。

---

## 10. 历史十大高频踩坑与反模式黑名单

以下 10 条均在过去真实开发与百年压测中踩过并彻底修复，**后续 Agent 严禁重犯**：

1. **地方船厂读共享池快照再乘系数（`1.18^N` 复利爆炸）**：曾导致 `empire_5` 在 Y100 战力膨胀至 `3.55B`（占全银河 `99.4%`）。所有创新/突破必须从静态标准底盘出发单次合成并做 T3 硬封顶。
2. **在 `RoomActor` 或 `projection.rs` 忘记更新 `diff_seat_views`**：给 `SeatView` 加了新字段却没加脏段比对，浏览器 WebSocket 永远收不到局部更新。
3. **日级循环克隆 `Ledger` 或做空库存全图 BFS**：轻易把 100 年模拟从 3.7 分钟拖慢到 25 分钟以上。
4. **遗忘 `VoidSwarm` 生物单位过滤**：虫群没有钱币、船员与民用商业街，`space_city.rs` 等模块必须跳过 `is_void_swarm_owner` 且禁止用裸索引 `map[&id]` / `.unwrap()`。
5. **新交付 0 船员舰艇塞进主力舰队**：整支舰队会因 `crew_ok == false` 永久瘫痪在家不出航！现已由 `military::move_fleet` 自动拆分未满员舰进 `待编预备分舰队`、补满后自动归建。
6. **AI 双份科研扣款或 `c_safe` 漏算研发准备金**：月结分红会把 `c_safe` 之上的现金抽干，若 `rd_reserve` 不足或旧 `ConfigureScienceBudgets` 重复扣费，中小国船企会永久停研。
7. **整舰 SLA 维保费低于零件维保之和（毛利倒挂）**：必须保证 `base_hull_sla_fee >= 1.35×` 装舰零件基础维护之和，否则造船越多、售后越亏。
8. **AI 玩家战败触发单人 `world.game_over_reason`**：全 AI 基准仿真中仅人类操控国灭亡才应终止游戏，绝不能让 AI 国家灭亡冻结后续几十年模拟；战败国必须立即清理外交关系并迁移驻地巨企。
9. **把虫群 `Purged` 后的历史对虫战报继续喂给 `PRM+`**：会导致战后几十年公司 AI 一直造抗虫热能船，忘记反制人类重甲/跳帮舰队。
10. **无视 `any_keel_laid` 复用过期 JIT 报价**：同一 `stage` 循环里铺了第一艘龙骨后本地库存与泊位已变，后续订单必须重新核价，否则触发 `QuoteStale`。
11. **共享 `NpcEco` 账户多批次余额快照过期与半途 `physical` 降级漏扣 `work.paid`**：`industrial_orders::stage()` 在逐批扣款时必须实时用 `w.ledger.balance(&p.account)` 重截断；若某个已预付部分料款的长单批次因首都企业清空导致 `physical` 转 `false`，`contracts.rs` 与 `public_finance::settle_yard()` 仍必须继承 `work.paid` 并以实时余额封顶结算，防止 `NpcEco("npc_shipyard_general")` 透支报错。

---

## 11. 当前成熟状态与后续推荐演进方向

### 当前已验证的成熟能力基线（P0–P3 全量落地）
- **三层纯整数数据与 Lua 5.4.7 架构 + 完整 Mod SDK（P0–P3）**：
  - 全部静态数值、兵种克制与地形适应表（开放 128 槽位 `UnitBitSet`）、治理/封臣/总督参数、和平期舰队模式与海试配置、远航世家/深空盲盒/议会叛乱与双层循环危机参数全部外置至 `data/v2/`；全部规则公式、过程化未来物理与月度战略/导演逻辑外置至 `scripts/v2/`；
  - 配备 6 份 `schemas/v2/*.schema.json`、`scripts/v2/types.lua`、[`docs/MODDING_GUIDE.md`](MODDING_GUIDE.md) 及两套可叠加示例 Mod（`example_fast_crises` 与新增 22 号兵种「轨降雷霆突击旅」的 `example_custom_physics_and_unit`），全部 4 组 `sc-cli mod-check` 均通过校验；
  - 已通过 **344 项全仓自动化测试**（含 100 轮交替热重载 + 5 类故障注入 + SQLite 归档包重启比特级重放测试、Mod 第 22 号兵种全链路招募/登舰/陆战测试、60 月连续 vs 30 月存盘冷重启新 VM 比特级一致测试）、实机挂载 Mod 2 的 `sc-server` / `sc-cli` / `ego-browser` 零刷新双向同步验收；
- **过程化随机未来物理 + 民间资本科研生态咬合（P2）**：每局独立生成隐藏未来物理曲面与跨领域耦合，由 `Q30 i128 LDLᵀ` 经验拟合 + 认知探索 AI 驱动；低税负与高星球发展度催生高效率民间资本涌入垄断留白高溢价赛道，重税则倒逼垄断巨企稀释专注度扩线自研；
- **100 年（36,000 天）与 400 年（144,000 天）全系统多核验收压测实测数据（统一零 `swtch_pri` 条件变量线程池 `daily_pool`，`409` 项全仓自动化测试全绿，`0` 失败、`1` 忽略）**：
  - **100 年全量压测（`RAYON_NUM_THREADS=5` 墙钟 `82.83s` / `user=167.53s` / `sys=6.78s` / `sys/real=0.082`；`6T` 墙钟 `84.53s` / `sys/real=0.104`；同版单核 `1T` `143.97s`，多核实测提速 `1.75×`，较优化前 `179.67s` 提速 `2.17×`，较早期基线 `500.56s` 提速 `6.04×`；`1T == 5T == 6T` 100% 比特级一致）**：
    - 延迟与并核：普通日 `P50 = 1.000ms` / `P95 = 1.852ms` / `P99 = 2.283ms`，月结 `P50 = 34.732ms`（`plan_ai` 6 核提速 `4.12×`：`46.50s -> 11.29s`，整月提速 `2.22×`：`89.04s -> 40.22s`）；
    - 玩法与守恒：`Post-Genesis External Money Drift = 0 mCr`、`Human OriginCohort Drift = 0 persons`、`StarweaveSouls = 18000/18000`、`DailyLuaCalls = 0`；战前多极战争（99 战争月）→ 虫潮期全人类零内战联防（互签 `9,499` 对月通商条约、100% 弱点破译、全歼 `115` 艘虫舰彻底肃清 `Purged`）→ 战后重回多极反霸与竞争（11 反霸同盟月 + 11 战后战争月）；7 家巨企形成 `G3–G6` 异构专精梯度，在役舰队 SLA 维保净毛利持续为正（`CumSlaRevenue = 171,402 Cr` vs 部件总成本 `101,364 Cr`）；
  - **400 年长程多周期压测（`two_century_7civ_swarm_bench 400 75`，`RAYON_NUM_THREADS=5` 墙钟 `336.38s` / `5m 36s`，`user=669.04s` / `sys=23.95s` / `sys/real=0.071` / `user/real=1.99×`，普通日 `P50 = 1.085ms` / `P95 = 1.737ms` / `P99 = 2.111ms`，月结 `P50 = 33.446ms`）**：
    - **三轮完整虫潮爆发与联军反推肃清闭环（`SwarmCycles = 3, PurgedCycles = 3, TotalWaves = 15`）**：第 1 轮（Y075–Y095，吞噬 38 星后肃清）→ 第 2 轮（Y160–Y290，峰值占领 `79/100` 星系将人类逼至绝境后于 Y275–Y290 翻盘清剿，随后 Y300 涌现 `B2` 反霸同盟）→ 第 3 轮变异株 `hyper_metabolic_brood`（Y345–Y385，再歼 115 艘虫舰肃清并自动排期第 4 轮 + 10 颗被吞噬星球再生中）；累计击杀虫舰 `345` 艘、战末人类常规常备舰队战力 `5,035,584`；
    - 跨越 4 个世纪严格保持 `0 mCr` 资金漂移、`0` 人口漂移、`18000/18000` 星织灵魂守恒、`0` 次日级 Lua 调用；`SharedTechEntries` 封顶 `1,582`、`TotalPolitiesEver = 21`、四大野生阵营完成 `175` 次远征与 `49` 次肃清/`1` 次卷土重来；400 年累计售后维保维持正毛利（`CumSlaRevenue = 543,253 Cr` vs 部件总成本 `506,593 Cr`，活跃维保舰 `69` 艘 / 零件 `774` 件 / 战损报废停费 `457` 件）。
- **当前已记录待跟进项（实事求是列出）**：
  1. **400 年第 2 轮虫潮中段拉锯较长（Y195–Y270）及晚世纪双用途/专精产线偏轻**：第 2 轮虫潮虽最终被联军于 Y290 完整反推肃清，但中段存在约 75 年高强度僵持拉锯；另外在 400 年超半数月份处于战时/危机状态的背景下，晚世纪和平期双用途租赁（`TrackedShips=4`）与大批量流水线车间（`flow_ws` 由 Y050 的 `20` 降至 Y400 的 `6`）占比偏低，后续可在 `scripts/v2/directors/swarm_director.lua` 与 `data/v2/crises/` 中按需微调节奏。
  2. **单局 1ms 日跳的 Amdahl 串行下限边界**：通过把全部日级与月级并行屏障统一到零 `swtch_pri` 条件变量线程池 `daily_pool`（macOS 内核空转 `sys/real` 从早期 `0.37` 压降至 `0.071–0.082`），单局月结核心重算已达 `2.22×–4.12×` 真实多核加速；而全盘 `1T -> 5T` 总提速 `1.75×` 受限于单世界 `1ms/天` 中约 `32%` 不可并发的跨账户 SFC 账本顺序提交与 `< 100 µs` 微阶段（Amdahl 理论上限约 `2.08×`），未采用任何虚高 CPU 的忙等自旋。若需跑多局蒙特卡洛调参，可按房间/进程级 `100%` 线性吃满全部物理核。

### 推荐下一阶段演进方向（供接力团队参考）
1. **浏览器端高密度 UI/UX 精雕与视觉打磨**：在零前端数学约束下，为积木宏块拖拽编辑器增加实时龙骨剪切受力热力动画、船体剖面 5 部位战损与跳帮逐格战况回放，以及双层 SLA 维保收支趋势折线图。
2. **多局种子蒙特卡洛平衡矩阵**：基于 `two_century_7civ_swarm_bench` 跑 10–20 个随机种子做统计分布检验（各国胜率、议会革命率、虫潮肃清时间分布、5 大 `PRM+` 学说长期熵值），通过纯 Lua 热重载微调 `v2_rules.lua` 与 `v2_ai.lua`。
3. **双人真联机对战/合作实测与断线重连压测**：强化 `TimedLease` 协商时钟、跨局域网 `--allow-lan-origins` 多人联机体验与长局 SQLite 存档迁移工具。
4. **更丰富的深空事件链与外交深度**：在 `scripts/events/v2_events.lua` 扩展星际金融危机、跨国专利诉讼、远洋行商发现古代遗迹船坞与战后星际裁军条约等动态事件链。

---

### 历史设计档案索引（按时间演进参考）
> 注：以下归档记录了各阶段三方盲写与演进决策过程；若早期设计稿中的某项旧规则（例如早期 `1 + max(0, N-2)^2` 研发数量罚款）与本文档及当前源码不一致，**一律以本文档及最新源码为准**。

- 工程契约与门禁清单：[`AGENTS.md`](../AGENTS.md)
- Mod 制作与校验开发手册：[`docs/MODDING_GUIDE.md`](MODDING_GUIDE.md)
- Lua 公式引擎与每局随机过程化未来物理架构定稿：[`docs/design/lua-formula-engine-and-procedural-physics/tri-party/06_final_design.md`](design/lua-formula-engine-and-procedural-physics/tri-party/06_final_design.md)
- 三层纯整数 JSON 数据驱动架构定稿：[`docs/design/json-data-driven-architecture/tri-party/06_final_design.md`](design/json-data-driven-architecture/tri-party/06_final_design.md)
- 非人野生势力与活体虫舰差异化内构设计定稿：[`docs/design/alien-bio-ship-architecture/tri-party/06_final_design.md`](design/alien-bio-ship-architecture/tri-party/06_final_design.md)
- 三维多甲板跳帮、舰内情报迷雾、强制陆战征服与四大野生阵营不对称入侵设计定稿：[`docs/design/boarding-ground-wild-invasions/tri-party/06_final_design.md`](design/boarding-ground-wild-invasions/tri-party/06_final_design.md)
- 三维多甲板分层造船、双通道重力与逐舱室战损设计定稿：[`docs/design/multideck-ship-architecture/tri-party/06_final_design.md`](design/multideck-ship-architecture/tri-party/06_final_design.md)
- 公司侧 V2.3（7 车间 × 3 级总装厂 × 零囤货 JIT）设计定稿：[`docs/design/corp-v23-workshops-jit/tri-party/06_final_design.md`](design/corp-v23-workshops-jit/tri-party/06_final_design.md)
- 领主侧硬核国内企业经济与互开市场设计定稿：[`docs/design/hardcore-firm-economy/tri-party/06_final_design.md`](design/hardcore-firm-economy/tri-party/06_final_design.md)
- 造船公司与太空移动舰城玩法总设计定稿：[`docs/design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md`](design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md)
- 陆战/跳帮多兵种与四大深空野生阵营设计定稿：[`docs/design/ground-boarding-and-wild-factions/tri-party/06_final_design.md`](design/ground-boarding-and-wild-factions/tri-party/06_final_design.md)
- Phase 5 七文明多层博弈 AI 与深空噬星虫潮规范：[`docs/design/PHASE5_GAME_THEORETIC_AI_AND_VOID_SWARM_SPEC.md`](design/PHASE5_GAME_THEORETIC_AI_AND_VOID_SWARM_SPEC.md)
- 2026-12-25 历史阶段交接归档：[`docs/HANDOFF.md`](HANDOFF.md)
