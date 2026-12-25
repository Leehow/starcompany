# StarCompany Phase 5 架构定稿：七文明多层博弈 AI 体系与「深空噬星虫潮」两百年演化规范

> **最新权威入口**：本文档记录 Phase 5 博弈 AI 与虫潮初始设计规范（注：§2.5 中早期 `[1 + max(0, N-2)^2]` 研发罚款表述已被统一组织专注度天花板替代，且战后虫潮 `Purged` 已加入 `PRM+` 过期战报遗忘）。最新完整系统实现与接力开发请直接阅读 [**`docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md`**](../MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md)。

> **设计基石与理论来源**：
> 1. **`socialsim`《设计宪法》（`DESIGN_CONSTITUTION` §1–§7）与《22 部专著历史社会逻辑三方会诊》（`LIT_SOCIAL_LOGIC_3WAY_AUDIT`）**：严格遵守 **`vtruth` 真值认知隔离**（AI 严禁读取隐藏随机数、未拟合真实物理甜点、未侦破地下同盟或未审计贪腐真值，仅凭公开战报遥测、市场价格、外交照会与已送达审计报告决策）、**统一边际得失单尺**、**二阶制度反噬**（过度皇室垄断庇护滋生帝国船厂退化或逼出总督议会制革命）与 **`B2` §2.2 非单调稳定集条件签押联盟求解器**（`D(n) ⊆ S ⊆ E(n)`）。
> 2. **国际关系均势与战争讨价还价博弈论**：Stephen Walt (1987) *Origins of Alliances*（**威胁均势理论 Balance-of-Threat**：综合实力份额 × 地理跳数邻近度 × 进攻扩张姿态）、Niou & Ordeshook (1986, *APSR*) 国际体系均势博弈、Robert Powell (1999) *In the Shadow of Power* 战争讨价还价模型。
> 3. **国家财政抽取与委托—代理博弈**：Mancur Olson (1993) **坐寇理论（Stationary Bandit）** 边际拉弗—厌战前沿最优抽取、Stackelberg 君主—封臣/总督分而治之瓶颈拆解博弈。
> 4. **无优势策略非传递对抗与工业排产博弈**：Hart & Mas-Colell (2000) / **尺度不变预测遗憾匹配（Scale-Invariant Predictive Regret Matching+, `PRM+`, Li & Huang 2026 `arXiv:2611.36410`）**、AlphaStar League 反主流最佳响应组合（Best-Response Counter-Meta Portfolio）、以及多寡头比较优势研发专精与 `15%–45%` 供应商共生持股博弈。
> 5. **全工程铁律（`AGENTS.md`）**：100% 纯整数定点运算（`Milli(i64)` / `i128` / `bp`，**零 `f64`/`f32`**）、100% 确定性有序容器（`BTreeMap` / `BTreeSet`，**零 `HashMap`/`HashSet`**）、`rayon` 多核并行只读求值 + 排序归并逐字节确定、存量—流量金钱守恒（`External` 创世后净流 = `0 mCr`）、自然人守恒（`PlanetPopPool` + `OriginCohort` 漂移 = `0`）、100% 原创星际商业帝国世界观文本（零外部作品名词）。

---

## 1. 七文明 × 七大特许造船巨企对称仿真底座（`7 Polities × 7 Chartered MegaCorps`）

为使初始 **7 个文明（`empire_0 .. empire_6`）** 在两百年尺度上展开真正对等的国家与军工复合体博弈（零 AI 凭空刷船作弊）：
1. **对称特许巨企创世**：`new_world_v2` 为每一个文明 `empire_k`（`0 <= k < empire_count`）同步创世其专属特许造船巨企 `corp_k`（`corp_0` 为玩家/托管席位，`corp_1 .. corp_6` 为各列强 AI 造船巨企，全部在 `ledger.seal()` 前经 `ExternalTxKind::Genesis` 注入初始营运资金，配备完整科学拟合账本、七大组件车间、三级总装船坞与基础蓝图）。
2. **多巨企合同与跨国军贸路由**：消除 `contracts.rs` / `ship_pitch.rs` / `patent_ecosystem.rs` 中将买方默认绑定至 `player_corp_id` 的单公司假设，统一通过 `host_corp_id_for_polity(world, polity_id)` 与投标方 `quoted_corp_id` 结算；当两国缔结 `TradePact` 且宪章开放 `arms_export` 时，7 大巨企可跨国竞标军购/行商方舟大单、双向购买 `PatentExchange` 专利授权并争夺 10 家部件供应商股权。

---

## 2. 六大无最优解多层博弈 AI 算法规范

### 2.1 领主间地缘政治博弈：威胁均势（Balance-of-Threat）、反霸同盟与抗虫统一战线
对任意文明 $i$，按月在纯整数 `bp` 下评估对其他文明 $j$ 的**感知威胁度** $T_{i \leftarrow j}$ 与**深空噬星虫潮外部生存威胁** $T_{i \leftarrow \text{Swarm}}$：
$$T_{i \leftarrow j} = \frac{\text{PowerShare}_j \times \text{ProximityBp}(d_{ij}) \times \text{AggressionPostureBp}_j}{10\,000^2}$$
其中 $\text{PowerShare}_j \in [0, 10\,000]$ 为 $j$ 占全银河文明总军工战力（现役战舰火力装甲综合值 + 工业总产出）的份额。

同一套边际效用公式在不同态势下**自然涌现三种截然不同的国际秩序（零剧本硬编码）**：
1. **无外部危机且多极均势期（$\max_k \text{PowerShare}_k < 2\,800\text{ bp}$ 且 $T_{\text{Swarm}} < 1\,500\text{ bp}$）——机会主义扩张与兼并**：
   - 各领主按边际领土收益减去厌战损耗与侧翼被第三国偷袭风险：$U_{\text{war}}(i \to j) = p_{ij}^{\text{win}} \cdot V_{\text{border}}(j) - C_{\text{fatigue}}(i) - R_{\text{flank}}(i)$，主动向陷入内乱、舰队受损或落单的邻国宣战扩张。
2. **霸权冒头期（某文明 $H$ 的 $\text{PowerShare}_H \ge 2\,800\text{ bp}$ 且持续吞并邻国）——反霸均势同盟（Anti-Hegemon Containment Coalition）**：
   - 非霸权文明 $i, j \ne H$ 互相厮杀会产生高额**霸权相对获益惩罚**（$-\lambda_{\text{BoP}} \cdot \text{PowerShare}_H$），导致非霸权国之间的停战效用 $U_{\text{peace}}(i, j) > 0$；
   - 采用 `socialsim B2` **有界稳定集条件结盟判定**：当 $m \ge 2$ 个受威胁文明联合战力满足遏制门槛（$\sum_{s \in S} \text{Power}_s \ge 8\,500\text{ bp} \times \text{Power}_H / 10\,000$）时，联盟成员自动停战结盟（缔结 `TradePact` 互通战略物资与专利），并对霸主 $H$ 发起协同多线遏制战争！
3. **深空噬星虫潮入侵期（$T_{\text{Swarm}} \ge 2\,200\text{ bp}$）——全银河抗虫联防阵线（Pan-Galactic Defense Front）**：
   - 虫潮吞噬行星人口增殖母巢对所有文明构成共同灭顶负效用；人类文明间内战净收益降为深度负值，交战国自发议和停战（`offer_peace`）、全面互开军工贸易条约（`trade_pact`），并将主力机动舰队调往虫潮突破口、咽喉星系与友邦受围前线协同清剿母巢；
   - **危机退潮后的联盟瓦解**：一旦虫潮被击溃肃清（$T_{\text{Swarm}} \to 0$），共同外部威胁项消失，抗虫战争中坐大的头号强国立即重新触发其余国家的威胁均势警觉，银河重新分岔回多极冷战与新一轮均势博弈！

### 2.2 领主与贵族/总督内部博弈：Stackelberg 分而治之与 `1A` 议会执政博弈
1. **四支柱闭环瓶颈拆解（Divide-and-Rule）**：AI 领主监控各封臣/总督的可观测不满度与行星产业结构（对高风险重工大省定向拨款 `AuditPlanet` 反间谍）；当若干不满行省接近凑齐「原矿粮能 + 精炼高科 + 活跃地方船厂 + 地方武装」四支柱地下同盟闭环时，领主按**最小维稳成本**优先对掌握「精炼工业或地方船厂」的关键枢纽行省提留存（`SetGovernorRetention`）或抚慰（`AppeaseHouse`），釜底抽薪拆散闭环；仅在中央舰队具备压倒优势且需保主船厂现金流时才动用 `SetGovernorShipyardShutdown`；面对低支持度下的《停战请愿书》（`RespondPeacePetition`），比较“强行续战预期收益”与“正统性危机 + 四支柱叛乱期望损失”理性准奏或驳回。
2. **`1A` 议会共和制党鞭拉票求解**：改制为 `ParliamentaryRepublic` 后，AI 内阁首辅在宣战、加税或发紧急国防债前自动提交 `ProposeParliamentBill`，并按**每席位边际拉票成本最低排序**向摇摆行星省库精准拨付 `WhipParliamentVote` 地方基建经费以凑足过半票数。

### 2.3 坐寇边际民众压榨算法（Olson Stationary-Bandit Marginal Extraction）
废除静态税档阈值，AI 领主利用 `policy::report` 的真实 `PolicyPreview` 与各星 `fatigue_bp / purchasing_power_loss_bp` 求解净财政剩余最大化：
$$\max_{\tau, S_{\text{sec}}, T_{\text{living}}} \Big[ \text{TreasuryNet}(\tau) - S_{\text{sec}} - \gamma \cdot \text{ExpectedUnrestAndBirthLoss}(\text{fatigue}) \Big]$$
- **「廉价民生换重税空间」组合拳**：AI 内生发现将 `food` 与 `consumer_goods` 进口关税设为 `Encourage`（补贴民生购买力、压低 `purchasing_power_loss_bp`）并配比精准 `security` 治安费后，可将人头税、城市消费税与高利行业税推高至 `fatigue_bp ≈ 4,200–4,600 bp`（恰好卡在 `Strike/Sabotage` 罢工悬崖下方），榨取最大可持续造舰军费而不崩盘！当国土遭虫潮或强敌兵临城下（`homeland_threatened`）时，折现因子 $\gamma$ 缩短，果断切换战时总动员与国防战债。

### 2.4 AI 积木造船师：尺度不变预测遗憾匹配（`PRM+`）与五系非传递克制演化
依托现有五大部位战损（`regional_combat`）、陆战队逐格跳帮（`boarding_combat`）与真空运动学（`ship_blocks`），定义 **5 种存在严格循环克制（无全局最优解）的积木舰船学说 $\mathcal{D}$**：
1. **`SpinalKineticKiter`（长磁火炬高速脊柱穿甲舰）**：高推重比 `SternNozzleBay` + 远程高穿甲重炮 → **克制**笨重的 `HoneycombPDWall` 铁乌龟；**被克制于**高闪避狼群与导弹饱和攻击切掉尾喷管（`thruster_nozzles` 断腿）。
2. **`HoneycombPDWall`（多分隔蜂窝重甲近防堡垒舰）**：高刚度 `HoneycombCellDeck` 承重隔舱 + 密集 `PointDefenseArray` → **克制** `BoardingAssaultCarrier`（击落登陆艇 + 气密门巷战绞肉）与导弹群；**被克制于** `SpinalKineticKiter` 远程重炮点名穿甲。
3. **`BoardingAssaultCarrier`（通高机库跳帮夺舰母舰）**：`OpenMegaBay`（`AssaultShuttleHangar`）+ `HeavyMarineBarracks` + `FieldHospitalBioLab` → **克制**高价值巨舱舰与落单主力舰/泰坦（瘫痪气闸后整船活捉编入己方舰队！）；**被克制于** `HoneycombPDWall` 防空近防网。
4. **`AntiSwarmThermalSweeper`（抗虫高热能近防清场巡洋/主力舰）**：高持续热能齐射 + 双重 `PointDefenseArray` + `ThermalRadiatorWing` + `Capital/Titan` 级 `ShipboardComponentWorkshop` 远征自持 → **克制**海量同质低甲有机的「噬星虫群」战群；**被克制于**人类文明的高穿甲 `SpinalKineticKiter` 决战舰。
5. **`ArmedLogisticsArk`（远洋巨舱工业补给母舰）**：高比例 `OpenMegaBay` 货舱/精炼/随舰车间 → 提供跨星区远征补给与商路暴利，无护航时易遭跳帮与狼群劫掠。

**`PRM+` 动态反制造船循环**：
- 每家 AI 巨企 $c$ 仅从公开战报（`world.battle_reports`）与可见敌方/虫群舰队统计敌方载荷画像 $E_c$，在纯整数下维护 5 学说的**累积正遗憾向量** $R_c^+[d] = \max\big(0, \lfloor \alpha R_c^+[d] \rfloor + u(d, E_c) - \bar{u}_c\big)$；
- 选出正遗憾最高的目标克制学说 $d^*$，调用确定性**积木拓扑合成与四约束自动修复器**生成 `6/9/12/16` 格 `MacroBlockLayout`（结合本公司已解锁最高技术代次部件），经 `DesignMacroBlockBlueprint` 定型并通过 `PitchBlueprintToPolity` 主动向领主及盟国推销原型舰与 `RefitShipInteriorFitOut` 现役老船换装包！

### 2.5 车间产线排产（流水线 vs 柔性工坊）与七巨企专利/供应商竞合博弈
1. **产线模式动态切换（`ConfigureProductionLine`）**：统计在手与预期订单的部件集中度——大批量同型护航舰或抗虫战时标准舰排产时切换 **`DedicatedFlowLine`（专精流水线：-30% 工时 / -10% 料耗）**；多变体定制巨舰、原型试航舰与行商改装单为主时切换 **`FlexibleJobShop`（柔性定制工坊）**；自动扩建瓶颈 `YardScale` 船台并将买方断供停工船移入 `LayupMooring` 防堵死船坞。
2. **比较优势科研专精与专利/供应商寡头博弈**：因多战线并发存在 `[1 + max(0, N-2)^2]` 二次方经费惩罚，7 家 AI 巨企各自依据本国资源禀赋与 `PatentExchange` 稀缺度挑选 **2 条最具比较优势的 `TechFrontier`** 深度突破并挂牌收专利费（`PublishPatentListing`），其余战线直接向友邦巨企、10 家部件商或行商世家购买专利许可（`LicenseVendorPatent`）；现金充裕时争夺 10 家部件供应商 **`15%–45%` 共生股权**（刻意避开 `100%` 全资收购导致的创新衰减陷阱），战时对敌国开启 `ToggleVendorExportEmbargo` 断供，抗虫联防期解除禁运协同保产能。

---

## 3. 「深空噬星虫潮」（`VoidSwarmInvasion`）危机机制规范

1. **纯正世界观设定**：星区外缘深空潜伏的硅基—有机共生吞噬生物群落**「噬星母巢虫群」**（代号 `void_swarm`），**全程严禁出现任何外部游戏专有名词**。
2. **四阶段演化**：
   - **潜伏期（`Dormant`）** → **深空引力震颤预警（`SubspaceTremors`）**：入侵前 18–24 个月在 1–3 个外环边缘星系发出生物引力脉冲预警，供各国与公司提前备战转型；
   - **母巢先锋破界（`VanguardBreach`）** → **全面虫潮席卷（`FullBroodInvasion`）**：从外环突破口涌入**大量同质化生物战群**（由统一的生物虫aste模板组成：`噬星撕裂幼虫`、`酸蚀喷吐战虫`、`利维坦母巢巨兽`，每支虫巢战群包含大批量同构生物战舰，走统一权威 `FleetV2 / ShipInstance` 与五大部位/跳帮/星图战斗管线）；
   - **生物质守恒增殖与可击败性**：虫群不使用信用币；初始破界携带固定外部生物质池，每占领/吞噬一颗殖民星系，按日抽取该星真实 `food / minerals` 库存与平民生物质（同步核减 `PlanetPopPool` 自然人，零账实漂移）在母巢星系孵化新的同质虫巢战群。若各文明联手封锁咽喉并反攻焚毁母巢节点，虫群失去生物质补给即逐渐枯竭直至**全面肃清（`Purged`）**。

---

## 4. 两百年（200-Year / 72,000-Day）七文明全自动博弈压测验收指标

构建 `crates/sc-core/examples/two_century_7civ_swarm_bench.rs`（`7` 文明、`7` 巨企、行星地方船厂、行商世家与中期「深空噬星虫潮」入侵，连续推进 `72,000` 日 = `200` 年）：
1. **阶段一（前虫潮多极博弈期）**：验证无外部威胁时 7 文明自发拓荒攻伐，且当任一文明实力占比冲破霸权线时自动涌现**反霸均势同盟**遏制一家独大；
2. **阶段二（深空噬星虫潮爆发期）**：验证虫潮入侵触发人类交战文明自发停战议和、互签通商军工条约、AI 巨企切换抗虫热能近防积木舰与专精流水线、联军协同反击虫群；
3. **阶段三（后虫潮秩序重组或长期拉锯）**：验证虫潮消退后外部粘合剂解除、重新恢复大国均势竞争，以及两百年内 5 大舰船学说随遗憾匹配动态轮转（无单一固定模板垄断 >75% 造舰量）；
4. **硬性工程红线**：`72,000` 日全程 **0 崩溃、0 死锁、SFC 创世后外部资金净流漂移 = `0 mCr`、全星系自然人 `OriginCohort` 守恒漂移 = `0 persons`**。
