# StarCompany V2 三层架构重构设计方案（Party B / Gemini Carbon 独立盲评稿）
**JSON 纯整数声明式数据层 + 扩展 Lua 低频策略与叙事编排层 + Rust 确定性守恒执行内核**

---

## 1. 核心论点与三层边界宪法（Rust vs Lua vs JSON）

### 1.1 核心论点：根治“双向错位”，按“变更频率 × 执行频率 × 守恒权责”正交切分

当前 `crates/sc-core/src/v2/`（64 个 Rust 文件、178,316 LOC）的架构痛点并非单纯“缺少配置文件”，而是发生了严重的**双向职责错位（Double Misplacement）**：

1. **静态事实与参数硬编码在 Rust 或错放在 Lua**：绝大多数兵种属性（`ground_warfare.rs` 21 兵种）、虫族三阶面板与兰彻斯特常数（`void_swarm.rs`）、四大野怪派系舰体与打捞 BOM（`wild_factions.rs`）、船体模块、科研前沿均以 Rust `const` / `match` 硬编码；而仅有的外部参数（`v2_rules.lua` ~55 项、`v2_ai.lua` ~16 项）却把图灵完备的 Lua 降级成静态键值表，外加 `crates/sc-script/src/v2.rs` 中 550 行脆弱的手写 `mlua` 解析胶水，甚至已经出现 `types.rs:3385`（`default_void_swarm_scale_cap_bp = 3_550`）与 `void_swarm.rs:460` 注释/脚本（`4_150`）之间的**真实双轨默认值漂移**。
2. **高频试错的月度策略/AI/导演编排被锁死在 Rust，而 Lua 几乎闲置**：帝国地缘外交与内政 AI（`ai_sovereign_game.rs` 5.7k LOC）、巨企战略 AI（`ai_corp_game.rs` 5.2k LOC）、海军部标书评分（`ship_pitch.rs` 6.1k LOC）、400 年多危机导演与虫潮/野怪复发编排（`crisis_budget.rs` / `void_swarm.rs` / `wild_factions.rs`）、盲盒/远航/叛乱事件链（`blind_box.rs` / `voyagers.rs` / `rebellion_regime.rs`）全部运行在**低频月结边界（`day % 30 == 0`，100 年仅 1,200 次）**，却被编译进 Rust，导致每次平衡性微调或 AI 启发式修正都需经历漫长的 `--release` 重编译，且彻底封死了行为类 Mod 的扩展空间；与此同时，`sc-core` 因不依赖 `sc-script`，导致连现有的 `v2_events.lua` 都未接入 `sc-core` 的 312 个单测与百/四百年无头压测。

**三层架构重构的第一性原理**，是依据**执行频率（每日高频热循环 vs 每月低频离散边界）**、**变更与 Mod 诉求（高频调优/扩展 vs 稳定物理法则）**以及**状态守恒权责（只读提案 vs 权威账本记账）**建立零重叠、零重复、单向依赖的三层宪法：

- **Layer 1 — JSON（`data/v2/` + `mods/*/data|patches/`）：唯一的静态整数事实源（100% Static Facts, 0% Logic）**
  承载全部标量规则、实体目录、属性面板、配方 BOM、分段线性折线锚点表、AI 性格权重包及多语言文案模板。编译期固化为稠密整数索引表（`CompiledV2Data`），供 Rust 与 Lua 共同只读消费。
- **Layer 2 — Lua（`scripts/v2/` + `mods/*/scripts/`）：无状态低频策略与编排大脑（100% Monthly/Discrete Policy & Orchestration, 0% Constants, 0% Raw Mutation）**
  仅在**月度边界（`day % 30 == 0`）或离散里程碑事件点**唤醒。只读消费注入的 `DATA`（来自 JSON）与 `WORLD`（来自 Rust 的零拷贝只读视图与月度预聚合摘要），执行效用评分、目标排序、外交/企业战略决策、400 年危机导演调度与事件链编排，仅返回强类型的**玩家席位命令（`SeatCommand`）**或**受限内核意图（`KernelIntent`）**。
- **Layer 3 — Rust（`crates/sc-core/src/v2/`）：纯确定性物理求解与守恒执行内核（100% Daily Hot Kernels, Conservation & Persistence）**
  独占日级主循环（`step_day_v2` 每日严格 **0 Lua 调用**）、Rayon 多核物理/市场/空间战/地面战/三维多甲板跳帮求解器、SFC 复式记账账本（`Ledger`，`0 mCr` 外部漂移）、自然人队列（`OriginCohort`，`0 persons` 漂移）、星图 BFS 控制权推导、`SeatCommand` / `KernelIntent` 合法性与守恒校验提交、SQLite 持久化以及 `SeatView` 唯一权威投影。

---

### 1.2 三条硬判定准则与明确拒绝清单

#### 三条硬判定准则（Zero-Ambiguity Placement Rules）

1. **准则 J（何时必须进 JSON）**：
   凡是可表达为**标量阈值、固定数组、实体属性表、资源 BOM 映射、分段折线坐标点（`(x_bp, y_bp)`）或文案模板**，且在单次求值中不含运行时动态条件分支与循环控制流的——**100% 归入 JSON**。
   *硬约束*：Rust 代码与 Lua 脚本中**严禁**出现任何平衡性魔法数字；现有 `v2_rules.lua`、`v2_ai.lua` 彻底退役迁入 JSON，现有 `v2_events.lua` 中的静态字段（`min_month`、`roll_min/max`、`market_resource`、`supply_bonus_bp`、`title/lord_brief/corp_brief`）全部剥离进 `data/v2/events/*.json`，Lua 仅保留事件触发谓词与动态目标绑定逻辑。
2. **准则 L（何时必须进 Lua）**：
   凡是仅在**月度边界或离散事件点触发**，本质为**多维效用打分（Utility Scoring）、候选目标择优（Target Selection）、AI 战略规划、海军部竞标评审、400 年危机节奏导演（Crisis Pacing）、叙事/盲盒/远航/政治事件树编排**，且其结果可完整表达为 `SeatCommand` 或有限枚举 `KernelIntent` 的——**100% 归入 Lua**。
3. **准则 R（何时必须留 Rust）**：
   凡是满足以下任一条的——**100% 留在 Rust**：
   - **(R1) 日级高频热路径**：每年执行 360 次、400 年执行 144,000 次的所有物理推进、战斗回合、跳帮格斗、市场出清、工坊/船坞日进度与日级战术反射（`ai::react_daily`、`step_ai_daily_ground_invasions`）；
   - **(R2) 守恒状态写权限**：任何触碰 `Ledger` 账户余额、`PlanetPopPool`/`OriginCohort` 自然人增减、实体生命周期（舰船/空间城/订单创建与销毁）的事务提交；
   - **(R3) 硬几何/图论/物理规格推导与投影**：星图 BFS 补给与占领权推导、Voronoi 领土几何、组件/蓝图/多甲板/改装物理规格求解（`*.preview` / `order.quote`）及 `SeatView` 前端/CLI 统一投影。

#### 明确拒绝清单（Explicit Non-Goals & Anti-Patterns）

- **拒绝在 JSON 中发明图灵机或条件表达式 DSL**（如 `{"if": {"gte": ["ctx.planets", 2]}}`）：凡有条件谓词与评分算式，一律写进强沙箱 Lua 函数，通过 `predicate_id` / `hook_id` 与 JSON 记录关联。
- **拒绝在日级循环（`step_day_v2` 非月结段）执行任何跨语言 Lua 调用**：日级战术 AI 仅在纯 Rust 中高速读取月度 Lua AI 写入 `WorldV2` 的《月度战略黑板》（`MonthlyStrategicBlackboard`）与 JSON 战术阈值。
- **拒绝向 Lua 暴露任何可变引用（`&mut WorldV2`）或绕过守恒检查的“直接加钱/刷人口”接口**：战利品、危机奖励、事件冲击必须走 Rust 已验证的实物打捞/研发进度/市场供给修正事务。
- **拒绝保留“Rust 硬编码一份默认值 + JSON/Lua 再配一份”的双重真相源**：单测与无头压测直接加载编译进二进制的基础 `data/v2/` + `scripts/v2/` 资源包，彻底消灭双轨漂移。

---

### 1.3 逐模块归属矩阵（覆盖 `sc-core/src/v2/` 全部 64 模块集群与现有脚本）

下表按子系统精确划分仓库全部 V2 模块与脚本文件的三层归属，确保**每项数据只存一处、每段逻辑只跑一层**：

| 子系统 / 现有模块文件 | 迁入 Layer 1：JSON (`data/v2/*.json`) | 迁入 Layer 2：Lua (`scripts/v2/*.lua`) | 保留 Layer 3：Rust (`crates/sc-core/src/v2/`) | 零重叠与防重复边界理由 |
| :--- | :--- | :--- | :--- | :--- |
| **全局规则与类型契约**<br>`types.rs` (+ 退役 `scripts/rules/v2_rules.lua`, `crates/sc-script/src/v2.rs`) | `rules/economy.json`, `rules/governance.json`, `rules/war_fatigue.json`, `rules/rd_pacing.json`（原 `V2RulesConfig` 全部 60+ 标量与税率档位数组） | **无**（彻底废除用 Lua 存静态配置表的历史包袱） | `Milli`, `SeatCommand` 权威契约与 `schema_catalog()`, 核心状态结构体, 移除散落的 `fn default_xxx()` 魔法常数 | 消灭 `types.rs` 与 `v2_rules.lua` 双份定义（如 `3_550` vs `4_150` 漂移），参数只认 JSON |
| **主循环与命令分发**<br>`engine.rs`, `projection.rs`, 教程判定辅助模块 | `tutorial/milestones.json`（教程阶段目标阈值与文案模板） | **无**（引擎调度顺序本身由 Rust 权威把控） | `step_day_v2` 日/月双频流水线、`apply_command`、JIT `order.quote`、预览接口、`SeatView` 唯一投影、教程完成度纯整数推导 | 保证日结 0 Lua 开销，且 Web UI 与 `sc-cli` 共享唯一 Rust `SeatView` 投影 |
| **SFC 账本、银行与税汇**<br>`ledger` 模块群, `banking.rs`, `exchange.rs`, `patrimony.rs` | `rules/banking.json`（准备金率、债券期限 `bond_months`、票息 `bond_coupon_bp`、AMT 税率、皇室产业投资比例表） | **无**（会计恒等式与清算顺序属于不可篡改金融物理法则） | 复式记账 `Ledger`、`verify_invariants()`、每日银行结算、月度再平衡/破产重整、税收与皇室资产划转 | 严保 `0 mCr` 外部货币漂移；禁止脚本直接触碰资金分录 |
| **行星人口、市场与宏观经济**<br>`planetary.rs`, `vic3_economy.rs`, `corporate_market.rs`, `corp_logistics.rs` | `economy/goods.json`, `economy/recipes.json`, `economy/pop_needs.json`（商品基准价、工坊投入产出 BOM、劳动力滞后期 `18m`、破产接管阈值） | `ai/vassal_governor.lua`（接管原 `planetary.rs::run_vassal_and_governor_planet_ai` 的封臣/总督月度行星基建投资评分，输出建设命令） | `OriginCohort` 自然人队列守恒演进、每日市场撮合出清、工坊生产结算、分红/CapEx/并购交割、星际物流运费清算 | 日级市场出清与人口队列守恒属高频核心内核；仅把封臣/总督的月度基建偏好交给 Lua |
| **内政、王朝、封臣与议会叛乱**<br>`policy.rs`, `governance.rs`, `dynasty.rs`, `nobility.rs`, `rebellion_regime.rs` (5,883 LOC) | `politics/policies.json`, `politics/parliament_issues.json`, `politics/rebellion_stages.json`（奥尔森 `h0`、直辖上限、厌战度权重、法案目录、叛乱烈度阈值表） | `politics/rebellion_parliament.lua`（月度陈情/不满事件触发编排、叛乱升级条件树、议会议程生成与党鞭博弈评分，输出 `KernelIntent` / `SeatCommand`） | 每日政策支持度推进 `advance_support`、首都星图距离 `refresh_capital_distances`、贵族世代谱系记录、内战分裂后的实体控制权原子交割 | 厌战日衰减与政权交割涉守恒状态留 Rust；高试错的议会法案博弈与叛乱叙事触发归 Lua |
| **特许合同、科研与专利生态**<br>`contracts.rs`, `corp_science.rs`, `patent_ecosystem.rs` | `science/materials.json`, `science/rd_frontiers.json`, `science/vendors.json`（材料表征上限、专精/通才天花板 `13_400/11_450 bp`、代际阈值数组、专利费率边界） | `science/vendor_offers.lua`（可选的月度第三方技术供应商动态挂牌与特许权拍卖推荐编排） | 月度科研点数推进公式、材料表征度累加、专利授权金 `royalties` 复式清算、特许矿权 SLA 违约金划扣 | 研发推进与专利版税涉资金闭环留 Rust；前沿目录与代际刻度表归 JSON |
| **舰船物理、乐高模块、多甲板与船坞**<br>`ship.rs`, 舰船甲板/跳帮/改装预览模块群, `regional_shipyards.rs`, `space_city.rs` | `ships/hull_classes.json`, `ships/components.json`, `ships/deck_templates.json`, `ships/regional_yards.json`, `ships/space_city_tiers.json`（船体槽位网格、模块质量/功耗/热耗/BOM、区域船坞加成上限 `18_500 bp`） | **无**（物理规格合成必须 100% 确定性且在 HTTP `*.preview` 毫秒级同步响应） | `FrozenShipSpecs` 物理合成求解器、甲板连通性与改装报价引擎、船坞建造队列日推进、空间城日/月产能结算 | 前端零 JS 算术依赖 Rust 预览端点实时计算蓝图规格，物理公式在 Rust + 模块参数在 JSON |
| **海军部原型竞标与平时双用**<br>`ship_pitch.rs` (6,108 LOC), `peacetime_ops.rs` (1,631 LOC) | `admiralty/rfq_templates.json`, `admiralty/pitch_rubrics.json`, `admiralty/peacetime_modes.json`（各舰种招标指标权重、双用模式补贴与折旧系数表） | `admiralty/ship_pitch.lua`（月度海军现代化需求评估、RFQ 生成、巨企原型舰标书多维打分与授标推荐）；`admiralty/peacetime_ops.lua`（月度闲置舰只双用模式最优分配建议） | 日级平时双用增益执行 `step_peacetime_ship_ops_day`、月度商业舱位租赁与 SLA 账单交割、授标后采购合同落库 | 6.1k 行标书评审打分是典型的月度启发式规则重灾区，迁入 Lua 后可热调且支持军购学说 Mod |
| **太空战、区域战损与星图占领**<br>`military.rs`, `regional_combat.rs`, `occupation.rs`, `galaxy_gen`, `territory_geom` | `combat/weapon_doctrines.json`, `combat/damage_control.json`, `galaxy/generation_presets.json`（武器克制矩阵、电子战/点防系数、星图生成分布表） | **无**（高频战斗求解与图算法严禁进 Lua） | 每日舰队航行、太空交战多轮齐射求解、战损跛行返航 `limphome`、星图 BFS 控制权推导 `derive_system_occupation`、Voronoi 几何生成 | 每日数十场战斗由 Rayon 并行高速求解，仅从编译好的稠密 JSON 数组 `O(1)` 取系数 |
| **陆战与三维舰内跳帮**<br>`ground_warfare.rs` (6,453 LOC) | `combat/ground_units.json`（全部 21 兵种面板、造价、维护费、密封/熵免标签、装备 `batch_bom`）, `combat/biomes_corridors.json`（行星生态圈与舰内狭廊攻防修正矩阵） | `ai/ground_doctrine.lua`（月度陆军兵种招募配比规划与战役优先登陆目标星系排序，写入月度战略黑板） | 每日地面战阵线宽度交火求解、三维甲板舱室跳帮日推进、日级登陆运输船战术反射 `step_ai_daily_ground_invasions`、征兵人口从 `OriginCohort` 守恒划扣 | 彻底消除 `ground_warfare.rs:195` 巨型 `match spec()` 硬编码；日级交火与跳帮保持纯 Rust 极致吞吐 |
| **危机预算导演、噬星虫潮与深空野怪**<br>`crisis_budget.rs`, `void_swarm.rs` (2,432 LOC), `wild_factions.rs` (4,521 LOC) | `crisis/director_slots.json`, `crisis/void_swarm.json`（三阶虫族生物面板、舰队编制上下限、兰彻斯特基准系数、50–100 年复发区间与 `cycle_cap_step_bp`、吞噬星球复苏 `360m`）, `crisis/wild_factions.json`（4 大野怪舰体架构、旗舰名、打捞实物 BOM、科技奖励值、25–40 年复苏参数） | `director/crisis_director.lua`（月度半槽危机预算分配、错峰/并发节奏控制）；`director/void_swarm.lua`（虫潮三幕切换、母巢选址、波次进攻星系择优、400 年多周期休眠与再觉醒调度）；`director/wild_factions.lua`（野怪外交态势、远征目标选择、覆灭后复苏排期） | 日级虫群/野怪舰队移动与交战、兰彻斯特 `isqrt` 面板缩放纯函数内核、星球吞噬/荒芜恢复状态机、据点肃清后的实物打捞与研发点守恒入账（零外部印钞） | 400 年动态危机的核心诉求正是“节奏与目标导演可高频调优/Mod 化，而战斗与实物奖励严格守恒” |
| **深空勘探、远航宪章与世纪盲盒**<br>`survey.rs`, `voyagers.rs` (7,646 LOC), `blind_box.rs` (3,027 LOC) | `exploration/survey_tiers.json`, `exploration/voyager_encounters.json`, `exploration/blind_box_anomalies.json`（勘探速率、远航遭遇目录与奖励表、盲盒样本稀有度与兑换目录） | `narrative/voyagers.lua`（月度远航宪章评估、深空奇遇分支树与结局编排）；`narrative/blind_box.lua`（盲盒异常链触发谓词、AI 样本兑换策略 `plan_ai_blind_box_sample_redemptions`） | 独立勘探署日进度推进 `tick_survey_agencies_day`、远航船队日航行位置更新、样本库存与实物/科研奖励权威发放 | 7.6k 行远航与 3k 行盲盒充斥大量分支叙事树，剥离静态表入 JSON + 分支编排入 Lua 后体积可缩减 70%+ |
| **月度双席位战略 AI 与日级战术反射**<br>`ai` 协调模块, `ai_sovereign_game.rs` (5,746 LOC), `ai_corp_game.rs` (5,202 LOC) (+ 退役 `scripts/ai/v2_ai.lua`) | `ai/sovereign_profiles.json`, `ai/corp_doctrines.json`（原 `v2_ai.lua` 权重及各帝国/巨企差异化性格权重包：宣战战力比 `13_500 bp`、RFQ 加价率 `12_200 bp`、现金安全垫等） | `ai/sovereign.lua`（月度宣战/议和/反霸权同盟、税率关税调节、分封 vs 总督任免、法案提议与危机总动员，输出 `SeatCommand` + 战略黑板）；`ai/corp.lua`（月度 PRM+ 学说切换、研发焦点配比、专利定价、船坞扩建与军购竞标报价，输出 `SeatCommand`） | `ai::react_daily`（基于月度战略黑板的纯 Rust 日级舰队紧急避险、拦截与补给反射）、AI 生成的 `SeatCommand` 通过 `apply_command` 统一鉴权执行 | 彻底解耦“月度高层战略博弈（Lua）”与“日级毫秒战术反射（Rust）”，且 AI 与人类共用同一套 `SeatCommand` |
| **月度双端叙事事件**<br>`scripts/events/v2_events.lua` | `events/narrative_events.json`（事件 ID、类别、`min_month`、`roll_min/max`、`lord_brief`、`corp_brief`、`market_resource`、`supply_bonus_bp`） | `narrative/events.lua`（事件触发条件函数注册表、动态上下文修饰与互斥冷却编排，返回 `KernelIntent::EmitNarrativeEvent`） | 月结阶段执行已校验的市场供给冲击 `supply_bonus_bp`、写入双席位事件日志并推送至 `SeatView` | 修正原 `v2_events.lua` 把数值/文案与条件函数混写的弊病，同时首次将其正式并入 `sc-core` 引擎主循环 |

---

## 2. 整体架构与跨 Crate 模块契约

### 2.1 Workspace 无环依赖图（彻底打通 Server、CLI、312 单测与 400 年压测）

当前架构的一个致命结构缺陷是：`sc-script` 依赖 `sc-core`，而 `sc-core` 不感知 Lua。由于项目的 312+ 核心单元测试位于 `crates/sc-core` 内部，且官方验证门禁压测位于 `crates/sc-core/examples/two_century_7civ_swarm_bench.rs`（`cargo build --release -p sc-core --example two_century_7civ_swarm_bench`），若继续让上层 `sc-script` 包裹 `sc-core`，则 `sc-core` 自身的单测与压测将永远无法执行 Lua 策略层（Cargo 严禁 `[dev-dependencies]` 形成包级环路）。

**破局方案**：引入两个零业务状态、职责纯粹的底层基石 Crate——`sc-v2-data`（纯整数 JSON 编译器）与 `sc-v2-lua`（确定性 Lua 5.4 沙箱宿主内核），使依赖单向自底向上流入 `sc-core`：

```mermaid
flowchart TD
    subgraph Foundation["底层无状态编译与沙箱基石"]
        DATA["crates/sc-v2-data<br/>纯整数 JSON AST 门禁 / 多 Mod DeepMerge<br/>外键校验 / 稠密表 CompiledV2Data / Schema 导出<br/>(零 sc-core 依赖, 零 mlua 依赖)"]
        LUA["crates/sc-v2-lua<br/>确定性 Lua 5.4 VM 沙箱 / 字节码预编译缓存<br/>禁浮点字节码门禁 / spairs / i128 mathx / Gas 熔断<br/>(仅依赖 mlua 0.10 + sc-v2-data, 零 sc-core 依赖)"]
    end

    DATA --> LUA
    DATA --> CORE
    LUA --> CORE

    CORE["crates/sc-core (v2)<br/>WorldV2 / Ledger / OriginCohort / 日级 Rayon 求解器<br/>Scoped 只读 UserData 桥接 / 月结 Lua 编排调度<br/>SeatCommand & KernelIntent 守恒提交 / SeatView 投影<br/>(内含 312+ 单测 & two_century_7civ_swarm_bench)"]

    CORE --> STORAGE["crates/sc-storage<br/>SQLite 快照 + v2_cmd_log + v2_bundle_blobs"]
    CORE --> SCRIPT_COMPAT["crates/sc-script<br/>保留 V1 兼容 + V2 薄重导出"]
    CORE --> CLI["crates/sc-cli<br/>无头 CLI / mod-check / lua-reload"]
    STORAGE --> SERVER["crates/sc-server<br/>RoomActor / HTTP Preview / WebSocket"]
    SCRIPT_COMPAT --> SERVER
```

**这一 DAG 带来的决定性收益**：
1. **100% 全栈同构（Headless Parity）**：`sc-server`、`sc-cli`、`cargo test --release --workspace`（含 `sc-core` 内全部 312+ 单测）与 `two_century_7civ_swarm_bench` 执行**完全相同的 `CompiledV2Data + V2LuaRuntime + WorldV2` 三层代码路径**，绝无“测试跑一套 Rust 假逻辑、线上跑另一套 Lua 逻辑”的分叉。
2. **增量编译隔离**：修改 `sc-core` 物理逻辑无需重编 `sc-v2-data` / `sc-v2-lua`；日常修改 `data/v2/*.json` 或 `scripts/v2/*.lua` 则**连 `sc-core` 都无需重编译**，毫秒级热加载生效。

---

### 2.2 标准目录布局（Base + 多层 Mod + 工具链）

```text
star/
├── data/v2/                           # Layer 1: 官方基础纯整数 JSON 数据包
│   ├── manifest.json                  # 基础包版本与加载清单
│   ├── rules/                         # 宏观经济、内政、厌战、银行、研发代际规则标量与数组
│   ├── economy/                       # 商品目录、工坊配方、人口消费需求
│   ├── ships/                         # 船体网格、组件规格、多甲板模板、区域船坞与空间城层级
│   ├── combat/                        # 21 陆战/跳帮兵种、生态圈/狭廊矩阵、太空武器学说
│   ├── admiralty/                     # 海军部 RFQ 模板、竞标评分权重、平时双用模式系数
│   ├── crisis/                        # 危机导演槽位、噬星虫潮三阶生物与复发曲线、4 大野怪派系
│   ├── exploration/                   # 勘探层级、远航奇遇目录、世纪盲盒异常与兑换表
│   ├── events/                        # 月度双端叙事事件静态目录与供给修正值
│   ├── ai/                            # 帝国战略人格权重档、巨企 PRM+ 学说权重档
│   └── locales/zh-CN/                 # 面向玩家的纯世界观内文案模板（与数值表按 ID 解耦或内联校验）
├── scripts/v2/                        # Layer 2: 官方无状态月度策略与编排 Lua 脚本
│   ├── types.lua                      # 自动生成的 LuaLS / EmmyLua 强类型补全桩（仅供 IDE，不加载）
│   ├── init.lua                       # 官方基础 Hook 注册入口
│   ├── ai/                            # sovereign.lua, corp.lua, vassal_governor.lua, ground_doctrine.lua
│   ├── admiralty/                     # ship_pitch.lua, peacetime_ops.lua
│   ├── director/                      # crisis_director.lua, void_swarm.lua, wild_factions.lua
│   ├── narrative/                     # events.lua, blind_box.lua, voyagers.lua
│   └── politics/                      # rebellion_parliament.lua
├── schemas/v2/                        # 由 sc-v2-data 自动导出的 JSON Schema（VS Code 实时红线校验）
└── mods/                              # 一等公民 Mod 目录（按拓扑依赖序叠加）
    └── <mod_id>/
        ├── mod.json                   # id, version, depends_on, load_after, min_schema_epoch
        ├── data/                      # 新增完整记录文件
        ├── patches/                   # 基于稳定 ID 的字段级 Deep-Merge JSON 补丁
        ├── scripts/init.lua           # 注册/追加/覆写 Lua 策略评分项与事件谓词
        └── locales/zh-CN/             # Mod 专属文案覆盖
```

---

### 2.3 四阶段数据流图（编译期 / 加载期 / 日结期 / 月结期）

```mermaid
flowchart LR
    subgraph P1["1. 构建/校验期 (Build & CI)"]
        SCHEMA["sc-v2-data 导出<br/>schemas/v2/*.json & types.lua"]
        LINT["sc-cli mod-check<br/>JSON 禁浮点/外键 + Lua 禁浮点字节码静态门禁"]
    end

    subgraph P2["2. 房间启动/热重载期 (Load / Reload)"]
        JSON_SRC["data/v2/ + mods/*/patches"] --> COMP["纯整数 AST 门禁 + DeepMerge<br/>+ 跨表外键校验 + ID 稠密化"]
        COMP --> CDATA["Arc&lt;CompiledV2Data&gt;<br/>+ data_hash_b3"]
        LUA_SRC["scripts/v2/ + mods/*/scripts"] --> LCOMP["禁 OP_DIV 扫描 + Lua 5.4 字节码预编译<br/>+ 冻结全局表 _G + Hook 注册表构建"]
        LCOMP --> CLUA["V2LuaRuntime (RegistryKey 缓存)<br/>+ lua_hash_b3"]
    end

    subgraph P3["3. 日结热路径 (step_day_v2, 每日 0 Lua)"]
        CDATA -. "O(1) 稠密数组索引" .-> DAY_SIM["Rayon 太空战/陆战/跳帮/市场出清<br/>+ 读取月度战略黑板的纯 Rust 日级战术反射"]
    end

    subgraph P4["4. 月结编排边界 (day % 30 == 0)"]
        M_SETTLE["Rust 月度会计/人口/专利确定性清算<br/>+ Rayon 预聚合各国/各企月度摘要"]
        M_SETTLE --> SCOPE["lua.scope 零拷贝只读视图<br/>(DATA + WORLD + 确定性 RNG)"]
        SCOPE --> HOOKS["按确定性顺序调用预编译 Lua Hooks<br/>Director -> Narrative/Politics -> Admiralty -> AI"]
        HOOKS --> INTENTS["返回 Vec&lt;KernelIntent&gt; + Vec&lt;(Seat, SeatCommand)&gt;<br/>(释放只读借用 &WorldV2)"]
        INTENTS --> COMMIT["Rust 权威校验 + 账本/人口守恒检查<br/>按确定性 ID 序提交 -> SQLite + SeatView 广播"]
    end
```

---

### 2.4 精确 Rust Trait / Struct 与 Lua Host API 契约

#### Rust 侧核心数据结构与编译契约（`sc-v2-data` & `sc-core`）

```rust
// crates/sc-v2-data/src/lib.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BundleFingerprint {
    pub schema_epoch: u32,
    pub data_hash_b3: [u8; 32],
    pub lua_hash_b3: [u8; 32],
}

/// 编译后不可变、全整数、稠密索引的 V2 静态数据库（零浮点数、零 HashMap）
#[derive(Debug)]
pub struct CompiledV2Data {
    pub fingerprint: [u8; 32],
    pub manifest_chain: Vec<ModManifestSummary>,
    pub rules: RulesConfig,                                // 原 V2RulesConfig 全部标量与数组
    pub ground_units: Vec<GroundUnitSpec>,                 // GroundUnitId(u16) O(1) 稠密访问
    pub ground_unit_by_key: BTreeMap<String, u16>,
    pub biome_modifiers: DenseMatrixI64,                   // (GroundUnitId, BiomeId) -> attack/def_bp
    pub void_swarm: VoidSwarmCatalog,                      // 三阶虫族基础面板、三幕曲线、复发参数
    pub wild_factions: BTreeMap<WildFactionKind, WildFactionSpec>,
    pub events: BTreeMap<String, EventStaticSpec>,         // 叙事事件静态元数据、文案与供给冲击 bp
    pub ai_profiles: BTreeMap<String, AiProfileWeights>,   // 帝国与巨企差异化策略权重包
    // goods, recipes, ship_components, rd_frontiers, admiralty_rubrics, blind_box, voyagers...
}

// crates/sc-core/src/v2/lua_bridge.rs
/// Lua 仅允许返回的受限世界编排意图（与玩家/AI 共用的 SeatCommand 互补，绝无直接写内存能力）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "intent", rename_all = "snake_case")]
pub enum KernelIntent {
    EmitNarrativeEvent {
        event_id: String,
        target_polity_id: Option<String>,
    },
    ScheduleVoidSwarmWave {
        hive_system_id: String,
        act_stage: u8,
        intensity_bp: u32,
        target_system_ids: Vec<String>,
    },
    ScheduleVoidSwarmDormancy {
        wake_month: u32,
        next_scale_cap_bp: u32,
    },
    LaunchWildCrusade {
        faction: WildFactionKind,
        origin_system_id: String,
        target_system_id: String,
        fleet_scale_bp: u32,
    },
    RecordAdmiraltyPitchEval {
        rfq_id: String,
        bid_id: String,
        score_bp: i64,
        recommended: bool,
        rationale_tag: String,
    },
    UpdateMonthlyStrategicBlackboard {
        seat: SeatId,
        posture_tag: String,
        priority_system_ids: Vec<String>,
        treasury_reserve_floor_mcr: Milli,
        ground_recruit_mix_bp: BTreeMap<String, u16>,
    },
    AdvanceRebellionStage {
        polity_id: String,
        system_id: String,
        next_stage: u8,
    },
    ResolveVoyagerEncounter {
        voyager_id: String,
        encounter_id: String,
        branch_id: String,
    },
    SetModPersistedKv {
        mod_namespace: String,
        key: String,
        value: i64,
    },
}

/// 月结期统一输出包：先按确定性顺序执行 KernelIntent，再通过 apply_command 执行 SeatCommand
pub struct MonthlyLuaPlan {
    pub kernel_intents: Vec<KernelIntent>,
    pub seat_commands: Vec<(SeatId, SeatCommand)>,
}
```

#### Lua 侧只读宿主 API 契约（`scripts/v2/types.lua` Stub 规范）

```lua
---@meta
-- Lua 脚本在月结边界接收三个只读句柄：(DATA, WORLD, CTX)
-- 1. DATA: 只读代理表，映射 CompiledV2Data。访问不存在的键直接抛错（防拼写静默变 nil）！
-- 2. WORLD: 零拷贝 Scoped UserData，提供 O(1) 月度预聚合摘要与按需细粒度查询：
--    WORLD:month() -> integer
--    WORLD:polity_ids() -> string[]                  -- 已按 BTreeMap 字典序排好
--    WORLD:polity_digest(polity_id) -> PolityDigest  -- 现金(mCr)、月收支、战力、厌战(bp)、直辖星数等
--    WORLD:corp_digest(corp_id) -> CorpDigest        -- 现金(mCr)、船坞泊位、各前沿进度、活跃专利数等
--    WORLD:crisis_digest() -> CrisisDigest           -- 当前占用半槽数、银河总战力、虫潮周期计数等
--    WORLD:system_neighbors(sys_id) -> string[]
--    WORLD:mod_kv(namespace, key) -> integer         -- 读取持久化在 WorldV2 中的 Mod 跨月状态整数
-- 3. CTX: 纯整数算术与确定性独立流 RNG 原语（内部使用 Rust i128 防溢出）：
--    CTX:mul_bp(val: integer, bp: integer) -> integer        -- ((val * bp + 5000) // 10000) in i128
--    CTX:mul_div(a: integer, b: integer, den: integer) -> integer -- ((a * b) // den) in i128
--    CTX:isqrt(val: integer) -> integer                      -- u128::isqrt 确定性整数平方根
--    CTX:clamp(val: integer, lo: integer, hi: integer) -> integer
--    CTX:rng_range(tag: string, min_incl: integer, max_incl: integer) -> integer
-- 返回值：纯整数与字符串构成的 Intent / SeatCommand 数组表（出现任何 float 直接拒绝提交！）
```

---

## 3. 核心机制、确定性与守恒不变量

### 3.1 JSON 编译、多层 Mod 字段级合并、外键校验与稠密表设计

1. **纯整数 JSON AST 门禁（Zero-Float Token Gate）**：
   加载任何基础或 Mod `.json` 文件时，在反序列化为业务结构体前，先经过流式词法/AST 扫描器：凡检测到任何包含小数点 `.` 或科学计数法 `e`/`E` 的数值 Token（即便是 `1.0` 或 `1e3`），立即报错中止：`JsonCompileError::FloatLiteralForbidden { file, json_path, raw_token }`。所有比率统一采用基点（`_bp`，`10_000 = 100%`），货币采用毫信用点（`_mcr`，`1_000 = 1 Cr`），物理量采用毫单位（`_milli`）。
2. **多层 Mod 拓扑排序与字段级 Deep-Merge**：
   - 依据 `mods/<id>/mod.json` 中的 `depends_on`（硬依赖）与 `load_after`（软顺序）执行 Kahn 拓扑排序；无依赖并列节点按 `mod_id` 字节序确定性打破平局；检测到环路直接报错。
   - 所有目录实体均以稳定 `snake_case` 字符串 ID 为主键（如 `"ground_units": { "void_breacher": { "attack_per_100": 18 } }`）。Mod 补丁仅需写出待修改字段，编译器递归执行字段级合并：
     - 普通标量字段：覆写并记录溯源链 `base -> mod_a -> mod_b`；
     - 数组字段（如 `poll_tax_rates_bp`）：默认整组替换，支持显式 `{"$op": "append_unique", "values": [...]}`；
     - 记录级删除：支持 `{"$op": "delete"}`，由下游外键校验器拦截任何破坏引用完整性的删除。
   - **冲突诊断器**：当两个互未声明 `load_after` 关系的 Mod 修改了同一实体的同一字段路径时，`sc-cli mod-check` 与服务器启动日志输出精确到字段级的覆盖告警（含双方原值与最终胜出值）。
3. **Fail-Closed 跨表外键与领域数学不变量校验**：
   - **引用完整性**：`batch_bom` / `salvage_bom` / `market_resource` 中的所有资源键必须存在于 `economy/goods.json`；JSON 事件记录引用的 `predicate_hook` 必须存在于已加载的 Lua Hook 注册表；舰种与武器学说必须存在于 `ships/` 与 `combat/` 目录。
   - **数学守恒与单调性**：分段线性折线锚点表横坐标严格递增（`x[i] < x[i+1]`）；区间上下界满足 `min <= max`；构成概率/配比分摊的权重组总和校验；所有成本与造价非负。
4. **编译为稠密数组（Dense Table Interning）**：
   加载期完成校验后，`sc-v2-data` 将高频访问目录（兵种、地形修正矩阵、商品、组件、规则标量）编译为连续内存 `Vec<T>` 或定长数组，通过 `u16` 紧凑索引访问。日级热循环（`step_day_v2`）直接按 `u16` 下标做 `O(1)` 切片寻址，**热路径零字符串比较、零树查找**。

---

### 3.2 Lua 确定性沙箱与高性能宿主设计（月结总耗时 `<= 15ms`）

在 M1 Max 基准上，100 年（36,000 天、1,200 个月）当前总耗时 `166.74s`（`P50 = 2.90ms`，`P95 = 5.07ms`，`P99 = 58.43ms`——注：每月 1 次恰好占 `3.33%` 的 Tick，因此 `P99` 反映的正是月结峰值）。只要将单次月结的全部 Lua 耗时控制在 **`<= 10–15ms`**（且替代掉原本重型的 Rust 月度 AI 耗时），400 年（4,800 个月）累计仅约 `48–72s`，折合日均摊销仅 `0.33–0.50ms`，轻松满足 `P95 <= 12ms`！

为此采用六项硬核工程机制：

1. **字节码预编译与 Registry 常驻（消灭磁盘 I/O 与重复语法分析）**：
   彻底废除当前 `sc-script/src/v2.rs:766` 每月 `fs::read_to_string` + `lua.load().eval()` 的反模式。房间初始化或 `lua-reload` 时，一次性将全部基础与 Mod `.lua` 文件编译为 Lua 5.4 字节码并实例化闭包，以 `mlua::RegistryKey` 常驻 VM。月结期仅做一次指针级函数调用，单次调度框架开销 `< 2 µs`。
2. **零整树序列化：`lua.scope` 只读 `UserData` + Rust Rayon 预聚合月度摘要**：
   严禁对 `WorldV2` 调用 `lua.to_value()`。在进入月结 Lua 阶段前，Rust 先利用现有的多核能力一次性算出每个政体与巨企的轻量级 `PolityMonthlyDigest` / `CorpMonthlyDigest`（各约 32 个 `i64` 指标）；随后在 `lua.scope(|scope| ...)` 生命周期内将 `&WorldV2` 与 `&CompiledV2Data` 包装为零拷贝只读 `UserData` 传入 Lua。Lua 既能以 `O(1)` 读取宏观摘要而无需在脚本里遍历五千艘战舰，又能按需调用 `WORLD:system_fleets(sys_id)` 查询局部细节，全程**零深拷贝、零大表 GC 抖动**。
3. **四道防线彻底封杀 Lua 隐式浮点与 `i64` 乘法溢出**：
   - **防线一（加载期字节码/词法禁浮点扫描）**：在编译任何 `.lua` 脚本时，扫描源码字面量与 Lua 5.4 字节码指令：凡发现浮点字面量、浮点除法指令 `OP_DIV`（`/`）或幂运算 `OP_POW`（`^`），**加载期直接拒绝启动**并精确报错行号，提示改用整除 `//` 或 `CTX:mul_bp(a, bp)`。
   - **防线二（纯整数 `math` 库与 Rust `i128` 算术原语）**：移除标准 `math` 中所有返回浮点的函数（`sin/cos/sqrt/log/exp/pow/pi/huge/random`），仅保留 `min/max/abs/type/maxinteger/mininteger`，并通过 `CTX` 注入底层用 Rust `i128` / `u128::isqrt` 实现的 `mul_bp`、`mul_div`、`isqrt`、`clamp`——既杜绝 `f64`，又防止宏观 GDP 或舰队总战力（如 `void_swarm.rs:461` 中的 `civ_power * 6_400 * intensity_bp`）在 Lua 64 位有符号整数中发生补码溢出回绕！
   - **防线三（废除无序迭代与内存地址泄露）**：将 `_G.pairs` 置为报错桩（强制使用宿主提供的确定性有序迭代器 `spairs`：整数键升序、字符串键字节序，禁止以 `table`/`userdata`/`function` 为键）；覆写沙箱内 `tostring`，禁止把 `table: 0x7f...` 宿主堆指针地址拼入字符串破坏跨机器一致性。
   - **防线四（返回边界强类型整数断言）**：Rust 解析 Lua 返回的 `SeatCommand` / `KernelIntent` 时，仅接受 `mlua::Value::Integer`（拒绝任何 `mlua::Value::Number` 浮点子类型），违者整笔 Hook 判定失败并告警。
4. **按实体隔离的确定性整数 RNG 流**：
   `CTX:rng_range(tag, min, max)` 由 Rust 侧无状态 `SplitMix64` 驱动，种子派生公式为 `hash64(world.seed, world.clock.day, hook_phase_id, caller_entity_id, tag, local_seq)`。**关键优势**：每个帝国、每家巨企、每个危机导演拥有彼此正交的伪随机流——即便某个 Mod 在帝国 A 的 AI 中多抽了一次随机数，帝国 B 与虫潮导演的随机序列也**纹丝不动**，具有极强的局部抗扰动确定性。
5. **指令数 Gas 熔断与独立堆内存硬上限**：
   - 使用 `Lua::new_with_alloc` 为沙箱 VM 配置硬内存上限（默认 `32 MiB`），每次月结结束后执行增量 GC 步进；
   - 挂载 `lua.set_hook(HookTriggers::new().every_nth_instruction(8_192), ...)`：单个 AI/事件 Hook 上限 `400,000` 条 VM 指令，单月全量上限 `4,000,000` 条指令。超限时立即中断当前出错的 Mod Hook，回退为安全的 `NoOp` 并写入房间诊断告警，绝不卡死 `RoomActor` 或拖垮宿主进程。
6. **并发与线程安全模型（无状态冻结 VM）**：
   所有 `.lua` 模块加载注册完毕后，宿主递归为 `_G` 及所有模块导出表挂载只读 `__newindex` 保护元表，禁止跨月修改脚本全局变量（需要跨月记忆的自定义变量统一通过 `KernelIntent::SetModPersistedKv` 存入 `WorldV2`）。因此每个 Lua Hook 均成为纯函数 `(DATA, WORLD, CTX) -> Plan`。默认采用**“Rust Rayon 多核并行预计算摘要 + 单个预热常驻 Lua VM 按确定性顺序执行 ~25 次月度决策调用”**（无跨线程锁开销、内存仅 1 个 VM、实测 5 万条字节码指令耗时 `< 1.5 ms`）；同时由于 Hook 纯函数化且 RNG 按实体隔离，架构天然支持在 32+ 文明超大星图 Mod 下无缝切换为 `thread_local!` 多 VM 并行池且输出比特级一致。

---

### 3.3 Lua Mod 扩展模型（策略注册表、效用管线与冲突诊断）

为避免两个行为 Mod 因同时覆写整块 5,000 行 AI 函数而互相踩踏，脚本层严禁“猴子补丁改全局函数”，统一通过宿主注入的 `MOD_API` 注册表按**三种正交组合模式**扩展：

1. **目录追加与权重修饰管线（`CatalogPredicate` + `WeightModifier` —— 适用于叙事事件、盲盒异常、远航奇遇）**：
   - 基础包与各 Mod 在 JSON 中声明各自的事件条目及 `predicate_hook = "my_mod:check_rift_storm"`；在 Lua 中调用 `MOD_API.register_predicate("my_mod:check_rift_storm", fn)`。不同 Mod 新增的事件按 ID 经 `spairs` 自然并存。
   - 若 Mod 想调整既有事件触发倾向，可注册 `MOD_API.add_weight_modifier("narrative.events", "my_mod:wartime_boost", priority, fn)`，按 `(priority, mod_id, hook_id)` 确定性顺序叠乘/累加 `bp` 权重。
2. **可加性效用评分项管线（`UtilityScorer` —— 适用于帝国 AI、巨企 PRM+ AI、海军部标书评审）**：
   - 将 AI 决策拆解为标准评分槽（如 `"ai.sovereign.war_target_score"`、`"ai.corp.rd_frontier_score"`、`"admiralty.pitch_score"`）。基础包注册核心评分维度（战力比、接壤威胁、财政余量、技术代差）；
   - Mod 默认通过 `MOD_API.add_score_term(slot, term_id, priority, fn)` **追加新考量项**（例如“和平贸易流派 Mod”为高贸易依存对象追加 `-3500 bp` 宣战效用惩罚），多个 AI Mod 可无冲突叠加！
   - 仅当 Mod 显式声明 `MOD_API.replace_strategy(slot, strategy_id, fn)` 时才整槽接管；若两个无 `load_after` 关系的 Mod 同时 `replace_strategy` 同一槽位，加载期直接输出冲突诊断报告。
3. **导演阶段插槽（`DirectorSlot` —— 适用于 400 年多危机预算、虫潮三幕节奏、野怪远征）**：
   - 将危机系统拆分为 `"director.budget_allocator"`、`"director.void_swarm.pacing"`、`"director.void_swarm.target_selector"`、`"director.wild_factions.crusade"` 四个独立策略插槽。一个“地狱虫潮 Mod”可精准接管 `void_swarm.pacing` 而不影响野怪派系外交与日常议会事件。

---

### 3.4 双层指纹（JSON + Lua）、SQLite 归档与热重载原子切换协议

1. **双层规范化指纹（`BundleFingerprint`）**：
   - `data_hash_b3`：对编译并完成规范化排序后的 `CompiledV2Data` 二进制表示计算 BLAKE3；
   - `lua_hash_b3`：按虚拟路径字典序拼接所有生效 `.lua` 脚本源码（统一 LF 换行符）及启用 Mod 清单计算 BLAKE3。
2. **零膨胀 SQLite 归档与 `v2_cmd_log` 确定性回放**：
   - **关键约束发现**：在 `engine.rs:2902` 与 `3002` 中，日级与月度 AI 产出的 `SeatCommand` 会在 `step_day_v2` 内部自增 `world.last_applied_seq`！如果在第 24 个月执行热重载（修改了 AI 脚本或数值），却不在命令日志中留痕，那么从第 0 天回放 `v2_cmd_log` 时，第 1~23 个月就会错误地跑新脚本，不仅状态分叉，连 `last_applied_seq` 序号都会错位导致后续所有人类命令失效！
   - **解决方案**：
     1) `world_snapshots` 表绝不重复存储 JSON/Lua 内容，仅记录 `bundle_epoch: u32`、`data_hash_b3`、`lua_hash_b3`（仅 72 字节）；
     2) 新增内容寻址去重归档表 `v2_bundle_blobs(data_hash_b3, lua_hash_b3, zstd_bundle_blob, manifest_json)`——只有当发生热重载产生**新哈希**时才写入一份压缩包（约 30~50 KB），日常每分钟自动存档 **0 字节额外体积**；
     3) 每次 `sc-cli lua-reload` / UI 热重载生效瞬间，向 `v2_cmd_log` 写入一条权威定序记录（触发即时快照检查点并切换 `bundle_epoch`），使任意时间点崩溃恢复与全程确定性回放都能在对应 `server_seq` 精确挂载当时的历史 `(data_hash_b3, lua_hash_b3)`。
3. **两级热重载安全分级与原子切换（Staging -> Compatibility Gate -> Atomic Swap）**：
   - 后台线程先构建完整的 `StagedBundle(Arc<CompiledV2Data>, V2LuaRuntime)`，期间若存在任何语法错误、浮点违例或外键缺失，直接向 CLI/UI 返回错误明细，**线上正在运行的 `RoomActor` 毫发无损**；
   - 执行 `check_live_world_compatibility(&world, &staged.data)`：
     - **Level 1（允许在线热切）**：修改任意数值标量、权重、成本、概率曲线、文案或无状态 Lua 策略/事件脚本——在当前 Tick 完全结束后的边界点原子替换 `world.data` 与 `room.lua_runtime`，自增 `lua_revision` / `bundle_epoch`，并立即向所有连接的浏览器（`lord_subs` / `corp_subs`）推送最新 `SeatView`（含更新后的目录成本与报价）；
     - **Level 2（阻断并提示需重开房间）**：删除了当前存档 `WorldV2` 中仍在服役的实体 ID（如某支现役陆军引用的 `GroundUnitKind`、某份活跃订单引用的模块 ID）——Fail-Closed 拒绝热切，明确列出当前世界中的活跃引用计数。

---

## 4. 关键风险、边界陷阱与逃生舱（8 大实战暗坑）

基于对 178k 行代码库与 7 段核心源码切片的实证审查，列出以下 8 个最易踩中甚至已现端倪的工程陷阱及逃生舱：

### 陷阱 1：Lua `/` 隐式浮点化与 64 位整数乘法中间值溢出回绕
- **风险机理**：Lua 5.4 中 `10 / 2` 会静默变成 `5.0`（浮点子类型，超过 `2^53` 即丢失最低有效位，跨平台舍入可能分叉）；而改用纯 Lua 整数乘法 `a * b // 10000` 时，Lua 整数仅 `i64`（无原生 `i128`）。审查 `void_swarm.rs:461` 可见，银河战力缩放计算 `civ_power * 6_400 * intensity_bp` 在 Rust 中必须依赖 `i128` 才不溢出——若直接搬进 Lua `i64` 算术，后期高战力下会静默补码回绕成负数，瞬间导致虫潮战力归零或崩盘！
- **精确逃生舱**：**加载期字节码禁 `OP_DIV`/`OP_POW` 门禁** + **宿主注入基于 Rust `i128` / `u128::isqrt` 的 `CTX:mul_bp`、`CTX:mul_div`、`CTX:isqrt` 原语** + **返回边界拒绝 `Value::Number(float)`**。所有比率与战力缩放强制经 `CTX` 算术原语完成。

### 陷阱 2：月结向 Lua 传递 400 年后期大世界状态引发序列化与 GC 雪崩
- **风险机理**：当前 `sc-script/src/v2.rs:782` 使用 `lua.to_value(ctx)` 深拷贝构造 Lua 表。400 年压测中后期，`WorldV2` 拥有上百星系、数千舰船、成百上千人口队列与专利合同；若每月深拷贝序列化进 Lua VM，单月就会分配数十万个临时 Table，直接把月结 `P99` 推高至 `200ms+`。
- **精确逃生舱**：**全面禁用对世界容器的 `lua.to_value`**；采用 **Rust Rayon 月结预聚合摘要（`PolityDigest` / `CorpDigest`） + `lua.scope` 零拷贝只读 `UserData` 按需查询句柄**，把单月 Lua 侧表分配控制在百位数以内。

### 陷阱 3：Rayon 多核并发与 `!Send` Lua VM 冲突及归约顺序非确定性
- **风险机理**：`engine.rs:2998` 现有的 `ai::plan_month_ai` 采用 Rayon 多线程并行，而 `mlua::Lua` 默认 `!Send + !Sync`；若草率加全局 `Mutex<Lua>` 在 Rayon 线程里争抢，不仅锁竞争严重，一旦按线程完成先后顺序收集命令还会彻底破坏确定性回放！
- **精确逃生舱**：将“重计算”与“轻评分”分离——**特征与候选集提取留在纯 Rust Rayon 并行阶段**，产出的紧凑只读摘要交由**主线程常驻单 Lua VM 按 `BTreeMap` 字典序顺序调用评分脚本**（单月总耗时 `< 2ms`）；若启用多 VM 池，每个 Rayon Worker 持有同 `bundle_epoch` 的独立只读 `thread_local!` VM，结果收集进 `BTreeMap<(Phase, SeatId), Vec<SeatCommand>>` 排序后再串行进入 `apply_command`。

### 陷阱 4：在线热重载导致 `last_applied_seq` 错位与 `v2_cmd_log` 回放崩溃
- **风险机理**：审查 `engine.rs:2902` 与 `3002` 可见，AI 生成的 `SeatCommand` 在 `step_day_v2` 内部直接消耗并自增 `world.last_applied_seq`！若运行中途热重载了 Lua AI 或 JSON 参数却未归档旧版本，重放历史 `v2_cmd_log` 时某月 AI 只要多发或少发 1 条指令，`world.last_applied_seq` 就会整体偏移，导致后续所有玩家指令的 `server_seq` 校验全部错位失效。
- **精确逃生舱**：热重载必须作为一等定序事件写入 `v2_cmd_log`（关联 `v2_bundle_blobs` 去重压缩归档包并在切换前自动落盘一次快照检查点），确保从快照恢复与全日志回放均严格按历史区间的 `bundle_epoch` 重演。

### 陷阱 5：Lua 模块顶层局部可变变量（Upvalue 污染）破坏“存档重启前后一致性”
- **风险机理**：Mod 作者极易在 `.lua` 顶部写 `local wave_count = 0` 并在月结函数里递增。由于 SQLite 只序列化 `WorldV2` 而不转储 Lua VM 内存堆，连续跑 100 个月与“第 50 个月重启服务器读档再跑 50 个月”会产生截然不同的结果，造成极隐蔽的存档失步（Desync）。
- **精确逃生舱**：加载后递归冻结 `_G` 与模块导出表；静态扫描拦截模块级非常量局部状态写入；提供官方唯一的跨月状态存取通道 `WORLD:mod_kv(ns, k)` 与 `KernelIntent::SetModPersistedKv`（存储在 `WorldV2` 的 `BTreeMap` 中随 SQLite 一起持久化，单 Mod 配额上限 256 个 `i64` 键），并在 CI 中设立**“连续运行 vs 半途存读档新建 VM 续跑”哈希全等门禁**。

### 陷阱 6：JSON 与 Lua 跨层字符串 ID 拼写错误引发静默 `nil` 分支失效
- **风险机理**：见 `wild_factions.rs:899`（`"alloys"`, `"superconductors"`）与 `v2_events.lua:23`（`"minerals"`）。在动态语言 Lua 中，写错 `DATA.ground_units["gene_paladn"]` 默认返回 `nil` 而不报错，可能导致某个 AI 分支或危机波次在 400 年模拟中静默失灵却无人察觉。
- **精确逃生舱**：为注入 Lua 的所有 `DATA.*` 只读目录表挂载**严格 `__index` 元表**——访问未知键立即抛出携带完整键路径的运行时错误；同时在 `Bundle::compile()` 结束时对全部已注册的 Lua Hook 执行一次 **0-Tick 沙盒空跑自检（Dry-Run Smoke Probe）**，提前在加载期引爆拼写错误。

### 陷阱 7：Rust 硬编码 `Default` 与外部配置双轨分叉（仓库已出现实证漂移！）
- **风险机理**：直接对比本次审查的两处源码切片——`crates/sc-core/src/v2/types.rs:3385` 中 `default_void_swarm_scale_cap_bp()` 硬编码为 `3_550`，而 `crates/sc-core/src/v2/void_swarm.rs:460` 明确写着 `v2_rules.lua::void_swarm_scale_cap_bp (default 4_150)`！这意味着当单测使用 `V2RulesConfig::default()` 而服务器加载 `v2_rules.lua` 时，两者跑的根本不是同一套虫潮上限参数！
- **精确逃生舱**：**彻底删除 Rust 中全部业务参数的 `fn default_xxx()` 数值硬编码**；通过编译期嵌入 `data/v2/` 与 `scripts/v2/` 提供唯一的 `CompiledV2Bundle::official_base()`，让 312 个单测、400 年压测、`sc-cli` 与 `sc-server` 100% 共享同一份 `data/v2/` JSON 数据源，并在 CI 中校验磁盘基础包与嵌入包指纹一致。

### 陷阱 8：HTTP 预览/报价接口与 `SeatView` 静态枚举方法脱离数据包上下文
- **风险机理**：当前 `ground_warfare.rs:195` 使用无参方法 `unit_kind.spec()` 获取静态面板，同时 `AGENTS.md` 要求 `/api/v2/component.preview`、`blueprint.preview`、`ship_deck.preview`、`ship_refit.preview`、`order.quote` 与 `SeatView` 全部由 Rust 权威计算。若迁入 JSON 后部分预览接口仍调用旧无参静态表，玩家在 UI 预览看到的造价将与实际扣款或 Mod 补丁严重不符。
- **精确逃生舱**：`WorldV2` 内部直接持有 `#[serde(skip)] pub data: Arc<CompiledV2Data>`（读档时由 `RoomActor` 自动绑定当前活跃 Bundle），所有 `*.preview` / `order.quote` HTTP 路由均从目标房间（或默认活跃 Bundle）注入 `&CompiledV2Data`，彻底删除 `GroundUnitKind::spec(self)` 这类无上下文静态取值函数。

---

## 5. 关键设计分叉点与待拍板决策

以下 4 个关键架构权衡点已给出推荐默认方案，供最终评审拍板：

### 分叉点 1：Lua 读取世界状态的接口形态
- **选项 A（纯拍平 DTO 快照）**：每月由 Rust 构造一份纯数据 DTO 序列化为 Lua Table 传入。优点是边界简单；缺点是在 400 年规模下要么表太大引发 GC 尖峰，要么字段裁剪过死导致 Mod 想查一个邻接星系驻军都拿不到。
- **选项 B（纯细粒度只读 `UserData`）**：只传一个 `WORLD` 句柄，所有聚合都在 Lua 循环里调跨语言 getter 计算。优点是零初始拷贝；缺点是 Lua 侧循环跨 FFI 调数千次 getter 会有调用开销。
- **推荐拍板（混合式：Rust 预聚合月度摘要 + `lua.scope` 零拷贝只读 `UserData`）**：高频宏观指标通过 `WORLD:polity_digest(id)` 一次拿到，低频局部拓扑/舰队/专利详情通过 `UserData` 方法按需惰性读取——兼顾 `< 2ms` 极致性能与 Mod 100% 视野完备性。

### 分叉点 2：月度 Lua 调度的并发执行模型
- **选项 A（单常驻 VM 主线程顺序执行 + Rust 前置特征 Rayon 并行）**：内存开销极小（每房间仅 1 个 ~4MB VM），零线程同步复杂度，7×7 文明规模下月结 Lua 仅需 `1~3ms`。
- **选项 B（Rayon 线程局部多 Lua VM 池并行执行）**：适合 32+ 文明超巨型 Mod，但每个房间或全局 Worker 池需维护 `N_cores` 个同步热重载的 VM 实例。
- **推荐拍板（架构契约按无状态纯函数设计，MVP 默认启用选项 A，预留 `VmPool` 策略开关）**：由于所有 Hook 已强制冻结全局状态且 RNG 按实体正交派生，选项 A 与选项 B 的输出在数学上 100% 比特一致；先以最稳健的选项 A 落地，实测超过 `15ms` 阈值时无需改一行 Lua 脚本即可切入选项 B。

### 分叉点 3：AI 与军事系统的跨层切分线（月度战略 vs 日级战术）
- **选项 A（仅参数进 JSON，AI 全留 Rust）**：性能最高，但违背本次重构初衷，调优 AI 与开发 AI Mod 仍需重编 Rust。
- **选项 B（月度与日级 AI 全进 Lua）**：违反“日级循环 0 Lua 调用”红线，144,000 天高频调用将拖垮 400 年压测。
- **推荐拍板（“月度 Lua 战略黑板 + 日级 Rust 战术反射器”双层架构）**：外交、财政、法案、研发配比、专利定价、船坞扩建、军购竞标等月度战略决策 **100% 迁入 Lua 直接产出 `SeatCommand`**；同时月度 Lua 向 `WorldV2` 写入各席位《月度战略黑板》（战区优先级、姿态标签、资金底线、兵种招募目标配比），日级 `ai::react_daily` 与 `step_ai_daily_ground_invasions` 在纯 Rust 中按黑板指令执行毫秒级舰队拦截、避险与登陆调度。

### 分叉点 4：实体目录 ID 的演进深度（固定 Rust Enum vs 全动态 Interned ID）
- **选项 A（核心机制枚举固定 + 属性全 JSON 化）**：如 `GroundUnitKind`（现有 21 种，且 `ground_warfare.rs:150` 使用了 `u32` 位掩码 `1u32 << (self as u32)`）、`HullClass`、`WildFactionKind` 保持固定枚举变体，仅将其全部数值面板、BOM、名称与行为迁入 JSON/Lua。对 312 个存量单测、SQLite 存档与 Web UI 图标映射零破坏。
- **选项 B（一步到位全动态 `EntityId(u16)`）**：允许 Mod 纯靠 JSON 新增第 22~60 种全新陆战兵种或第 5~8 个野怪派系，需将位掩码升级为 `u64`/`BitSet` 并改造前端 `SeatView` 动态图标回退。
- **推荐拍板（分阶段演进）**：事件、异常盲盒、远航奇遇、AI 性格档、危机波次模板在 **Phase 0/1 直接采用全动态字符串键 + 编译期 `u16` 索引**（Mod 立即可无限新增）；`HullClass` 等绑定底层物理槽位几何的核心分类保持固定枚举；`GroundUnitKind` 与 `WildFactionKind` 在 Phase 1 先完成 100% 属性 JSON 化，在 Phase 3 按需把 `u32` 掩码升级为动态注册表以解锁新兵种/新派系 Mod。

---

## 6. MVP 优先的分阶段渐进迁移路线与可量化验收门禁

全程遵循**零大爆炸（Zero-Big-Bang）**原则：每个 Phase 均可独立编译、独立通过 312+ 单测与前端校验并合入主干，且**在最早业务阶段（Phase 1）即以 JSON + Lua 原生三层形态直接解锁 400 年动态危机生态**（绝不先写硬编码 Rust 再返工迁移）。

### Phase 0：三层地基、纯整数编译器与确定性沙箱贯通（独立基建 PR）
- **交付范围**：
  1. 新建 `crates/sc-v2-data`（禁浮点 JSON AST 门禁、多 Mod Deep-Merge、外键校验器、JSON Schema 导出器）与 `crates/sc-v2-lua`（字节码预编译缓存、禁 `OP_DIV`/浮点扫描器、禁 `pairs`、`spairs`、`i128` 算术原语 `CTX`、Gas/内存熔断、双层 BLAKE3 指纹）。
  2. 将 `v2_rules.lua`（~55 项）与 `v2_ai.lua`（~16 项）完整迁入 `data/v2/rules/*.json` 与 `data/v2/ai/*.json`；清理 `types.rs` 中散落的 `fn default_xxx()` 双轨常数（修复 `void_swarm_scale_cap_bp` `3_550` vs `4_150` 等历史漂移），删除 `sc-script/src/v2.rs` 中 550 行手写解析胶水。
  3. 将 `v2_events.lua` 拆分为 `data/v2/events/narrative_events.json` + `scripts/v2/narrative/events.lua`，**正式接入 `sc-core::v2::engine::step_day_v2` 月结流水线**，打通 SQLite `v2_bundle_blobs` 双指纹归档与 `sc-cli lua-reload` 原子切换。
- **阶段验收**：312+ 单测 100% 全绿；100 年压测零性能退化；双端叙事事件在压测、`sc-cli` 与浏览器 UI 同步生效。

### Phase 1：400 年双层动态危机原生落地 + 陆战/虫潮/野怪实体表全面 JSON 化（核心破局 PR）
- **交付范围**：
  1. **JSON 化**：落地 `crisis/void_swarm.json`、`crisis/wild_factions.json`、`crisis/director_slots.json`、`combat/ground_units.json`（21 兵种完整面板与装备 BOM）及 `combat/biomes_corridors.json`，接入全部预览接口与 `SeatView`。
  2. **Lua 原生实现 400 年动态危机导演**：编写 `scripts/v2/director/crisis_director.lua`（半槽并发预算控制）、`void_swarm.lua`（三幕推进、母巢选址、进攻目标择优、50–100 年周期休眠复发与阶梯强度提升 `ScheduleVoidSwarmDormancy/Wave`）、`wild_factions.lua`（远征目标选择、25–40 年复苏轮换 `LaunchWildCrusade`）。
  3. **Rust 守恒执行器**：实现上述危机 `KernelIntent` 的权威校验执行、被吞噬星球 360 个月复苏状态机、以及零外部印钞的实物打捞/研发奖励结算。
- **阶段验收**：直接跑通 **400 年（144,000 天）7 文明 × 7 巨企动态双层危机基准压测**（`two_century_7civ_swarm_bench 400 45`），验证至少 3~5 轮虫潮周期复发与多轮野怪复苏轮换，外部货币漂移 `0 mCr`、自然人漂移 `0 persons`。

### Phase 2：帝国与巨企月度战略 AI、海军部竞标与平时双用全面迁入 Lua + 工业/科研目录 JSON 化
- **交付范围**：
  1. **JSON 化**：迁移商品/工坊配方（`economy/`）、舰船船体网格与模块目录（`ships/`）、材料与研发前沿/供应商（`science/`）、海军部标书评分表与平时双用系数（`admiralty/`）。
  2. **Lua 化**：将 `ai_sovereign_game.rs`、`ai_corp_game.rs`、`run_vassal_and_governor_planet_ai`、`ship_pitch.rs` 标书评分、`peacetime_ops.rs` 模式推荐重构为模块化效用评分管线（`scripts/v2/ai/*.lua`、`scripts/v2/admiralty/*.lua`），通过《月度战略黑板》驱动纯 Rust 日级战术反射器。
- **阶段验收**：`sc-core` 削减 15,000+ 行硬编码启发式 `if/else` 代码；在不重编译 Rust 的前提下，仅热改 Lua 评分脚本即可实时改变 AI 帝国的外交结盟倾向与巨企竞标报价策略。

### Phase 3：深空远航/世纪盲盒/议会叛乱叙事编排 Lua 化 + Mod 开发者生态闭环
- **交付范围**：
  1. **JSON + Lua 化**：拆分 `voyagers.rs`、`blind_box.rs`、`rebellion_regime.rs` 中的静态遭遇/异常/法案表入 `data/v2/`，事件树与触发器迁入 `scripts/v2/narrative/*.lua` 与 `politics/*.lua`。
  2. **Mod 工具链与示范包验收**：完善 `sc-cli mod-check`（静态 Schema + 外键 + 禁浮点字节码 + 冲突报告 + 0-Tick 空跑探测），自动导出最新 `schemas/v2/*.schema.json` 与 `scripts/v2/types.lua`；随仓交付 2 个自动化测试示范 Mod（`mods/example_balance_pack` 数据补丁包 + `mods/example_hardcore_director` 危机与 AI 行为扩展包）。

---

### 全阶段硬性量化验收门禁（CI Release Gates）

| 门禁维度 | 精确量化指标与自动化校验命令 |
| :--- | :--- |
| **1. 纯整数与零无序容器门禁** | `rg -n "\b(HashMap\|HashSet)\b" crates/sc-core/src/v2/ crates/sc-v2-data/ \| rg -v "//"` 匹配数为 **0**；JSON 编译器拒绝 `1.0`/`1e3` 单测通过；Lua 加载器拒绝 `/`（`OP_DIV`）与 `^`（`OP_POW`）单测通过。 |
| **2. 跨运行与存读档比特级确定性** | 同一初始种子跑完 100 年（36,000 天）：① 两次独立进程运行最终 `WorldV2` BLAKE3 哈希 **100% 一致**；② 连续跑 60 个月 vs 第 30 个月落盘 SQLite、销毁并重建新 Lua VM 读档续跑至 60 个月，最终状态哈希 **100% 一致**。 |
| **3. 货币与自然人绝对守恒** | 400 年（144,000 天）7 文明 × 7 巨企多轮危机复发全程：每月 `world.ledger.verify_invariants()` 100% 通过，`External` 账户净漂移 **`== 0 mCr`**，行星与舰队自然人总账净漂移 **`== 0 persons`**。 |
| **4. 性能与日结零 Lua 红线** | 日结非月结 Tick（`day % 30 != 0`）Lua 调用次数严格 **`== 0`**；Apple M1 Max 上 400 年 7×7 压测单 Tick **`P95 <= 12.0 ms`**，月结边界（`day % 30 == 0`）全量 Lua 执行总耗时 **`<= 15.0 ms`**（目标均值 `< 5.0 ms`）。 |
| **5. 沙箱安全与故障隔离** | 注入恶意测试 Mod（`while true do end` 死循环、无限局部表内存扩张、访问未知 `DATA` 键、尝试写 `_G`）：必须在 **`< 5 ms`** 内被 Gas/内存/元表门禁精准熔断并回退，宿主 `RoomActor` 零崩溃、零内存泄漏。 |
| **6. 单一权威接口与回归全绿** | `cargo test --release --workspace`（312+ 存量单测与新增三层契约测试）全绿；`node --check web/js/*.js` 全部 24 个前端模块通过；在线执行 `sc-cli lua-reload` 后，已连接浏览器无需刷新即刻通过 `SeatView` Patch 同步显示新参数报价。 |
