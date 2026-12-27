# 04 Merged Design v1 — StarCompany V2 三层架构重构综合方案（JSON 纯数据 + Lua 策略编排 + Rust 纯执行内核）

> **来源归属**：由中立协调者综合 **Party A（`gpt-6.3-astra`）** [01_draft_astra.md](./01_draft_astra.md) 与 **Party B（`Gemini Carbon (High)`）** [01_draft_carbon.md](./01_draft_carbon.md) 的独立盲稿形成。所有分歧均给出单一自洽决策，并将剩余高风险点显式标出交由 Stage 5 双盲对抗红队审查（`gpt-6.3-astra high` + `Gemini Carbon High`）压力测试。

---

## 1. 跨模型对比矩阵（收敛点与分歧点）

| 架构维度 | Party A (`gpt-6.3-astra`) | Party B (`Gemini Carbon`) | 综合方案 v1 裁决与归属 |
|---|---|---|---|
| **三层核心宪法** | JSON=数据，Lua=月结策略与编排，Rust=状态合法性、守恒与日级物理求解；彻底退役 `v2_rules.lua`/`v2_ai.lua` | 同左（“变更频率 × 执行频率 × 守恒权责”正交切分），同样退役 `v2_rules.lua`/`v2_ai.lua` 并将 `v2_events.lua` 静态元数据抽入 JSON | **完全收敛**：严格单源事实，零跨层硬编码重复 |
| **Crate 依赖拓扑** | 新增 `sc-v2-data`（最底层）与 `sc-v2-runtime`（最顶层）：`sc-v2-runtime -> {sc-script, sc-storage, sc-core}`，`sc-core` **不依赖 `mlua`** | 新增 `sc-v2-data` 与 `sc-v2-lua` 均位于 `sc-core` 下方，使 `sc-core` 内部单测与压测直调 Lua | **采用 Party A 的无环顶层装配（`sc-v2-runtime`）并吸收 Party B 的全栈同构要求**：`sc-core` 保持 0 `mlua` 依赖并暴露 `PolicyHost` Trait；`sc-v2-runtime` 作为 Server/CLI/全链路测试/400 年压测唯一入口（见 §2.1 & 风险 F1 交红队核审） |
| **月结 Lua 调用时机** | **严格保留 `engine.rs:2953-3024` 原有因果顺序**，分阶段插槽逐段提交（封臣→海军部→远航→议会→虫潮→野怪→战略AI→叙事） | 在月度会计结算后汇总调用一轮 `Director -> Narrative -> Admiralty -> AI` | **采用 Party A 的多阶段因果插槽**：避免破坏“封臣投资早于市场出清、危机结算早于战略 AI 响应”的真实因果链 |
| **日级 vs 月级 AI 分工** | 指出 `ai.rs:560` 在日级调用企业提案，建议月初预授权计划 + 日级 Rust 响应 | 明确提出持久化 **`MonthlyStrategicBlackboard`**（月度 Lua 写入黑板，日级 Rust `react_daily` 零 Lua 毫秒反射） | **双强融合**：采用 `MonthlyStrategicBlackboard`（含主权战区/兵种配比/姿态与企业预授权策略），通过 `KernelIntent` 持久化进 `WorldV2` |
| **数据句柄注入方式** | `RoomRuntime { world, data, epoch }` + 顶层函数显式传 `&CompiledV2Data` + `SnapshotEnvelope`，反对静默 `#[serde(skip, default)]` | `WorldV2` 挂 `#[serde(skip)] Arc<CompiledV2Data>` 减少 178k 行签名改动，所有 `*.preview` 绑定房间数据 | **采用 Party A 显式传参为核心 + 渐进无静默回退过渡**：外部与新接口一律显式传 `&CompiledV2Data`；`WorldV2` 绝不挂静默回退 `default`；快照外包 `SnapshotEnvelope` |
| **Lua 确定性与算术防线** | AST 白名单禁 `/`/`^`/浮点字面量/动态加载、`spairs`、宿主 `i128` 算术、`rng_u64` 返回双 `u32` + 无偏 `rng_range`、每 hook 20 万指令 gas + 32 MiB | 字节码扫描禁 `OP_DIV`/`OP_POW`、纯整数 `math` + `CTX:mul_bp/mul_div/isqrt`（`i128`）、禁 `pairs` 覆写 `tostring`、按实体正交 RNG 流、冻结 `_G` + `mod_kv` 持久化 + 0-Tick 空跑自检 | **全面吸收双方防线**：AST+字节码双检禁浮点、宿主 `i128` 算术原语、实体正交无偏整数 RNG、冻结 `_G` + `mod_kv`、严格 `DATA.__index` 报错、指令 Gas + 32 MiB 硬限 |
| **Lua Mod 组合机制** | `replace(strategy_id)` 独占覆盖 + `subscribe(event_id, priority)` 多播；宿主强制绑定 `Scope` 权限 | 三种组合模式：目录谓词+权重修饰、`UtilityScorer` 可加性评分项管线、`DirectorSlot` 导演插槽 | **双强融合**：组合 Party B 的三类可叠加管线（让多 AI/事件 Mod 无冲突共存）与 Party A 的宿主强绑定 `Scope` 及冲突默认拒绝规则 |
| **JSON 补丁与开放 ID** | `definitions/` 仅新增（`namespace:id`）+ `patches/` 显式 `set`/`replace`/`remove`（禁 `null` 删除），冲突默认报错除非声明 `overrides`；`u32` 位掩码改动态 `Box<[u64]>` | Kahn 拓扑排序 + ID 键控字段级深合并 + `$op: append_unique/delete` + 稠密 `Vec<T>`；P0/1 开放事件/异常/危机模板，P3 开放兵种/野怪 | **融合**：分离 `definitions/` 与 `patches/`（严格禁 `null` 删键 + 冲突需显式 `overrides`），阶段化推进开放 ID（P0/1 开放事件/异常/虫株/AI 档，P2/3 升级动态位集后开放兵种/建筑/资源/野怪） |
| **回放、热重载与归档** | 双指纹 `(D, L)` + SQLite 去重归档 + `BundleActivated`；**双模式回放**（权威决策回放 vs 历史包审计重算）；白名单调参字段热切 | 双 BLAKE3 指纹 + `v2_bundle_blobs` zstd 归档 + 热重载前自动检查点；新增“连续 60 月 vs 30 月存读档重建 VM 续跑”哈希全等门禁 | **双强融合**：同时支持双模式回放、去重内容寻址归档、检查点定序与存读档换 VM 哈希全等门禁 |
| **首个业务里程碑** | **P0+P1 优先直接落地 400 年动态危机**（JSON+Lua+Rust 原生契约，避免临时 Rust 返工）；分桶测普通日 P95 与月结 P95/P99 | 同左（Phase 1 原生落地 400 年多周期虫潮与野怪轮番入侵并跑通 144,000 日压测） | **完全收敛**：停止临时 Rust 硬编码危机，先落 P0 底座再以 P1 直接原生交付 400 年动态危机 |

---

## 2. 统一三层架构规范（Single Coherent Architecture）

### 2.1 三层边界宪法（Zero-Overlap Constitution）

三条正交判定铁律（任一概念只能归属一层，**严禁重复定义、严禁跨层硬编码**）：
1. **Layer 1 · JSON（`data/v2/` + `mods/*/data|patches/`）= 唯一静态纯整数事实源**：
   所有标量规则、阈值数组、实体属性目录、配方 BOM、分段折线坐标、AI 人格权重包、危机缩放边界与本地化文本模板。**0 逻辑、0 浮点、0 重复 Rust `default_xxx()` 常数**。
2. **Layer 2 · Lua（`scripts/v2/` + `mods/*/scripts/`）= 低频月结/事件策略与编排层**：
   给定相同只读事实可以合理做出不同取舍的**多维效用打分、目标排序、月度国家/巨企战略决策、海军部评标、平时双用推荐、400 年危机导演调度、叙事/盲盒/远航/议会叛乱触发编排**。只读消费 `DATA`（来自 JSON）与 `WORLD`（来自 Rust），仅返回强类型 `Proposal { scope, ordinal, intent }`；**严禁硬编码平衡数值、严禁直接修改世界状态、严禁进入日级热循环**。
3. **Layer 3 · Rust（`crates/sc-core/src/v2/`）= 纯确定性执行与守恒内核**：
   全部日级物理/市场/太空战/陆战/三维跳帮求解、Rayon 并行计算与特征预聚合、SFC 复式账本（`0 mCr`）、`OriginCohort` 自然人队列（`0 persons`）、星图 BFS/占领权/Voronoi 几何、实时物理预览（`*.preview` / `order.quote`）、`SeatCommand` 与 `KernelIntent` 合法性校验提交、SQLite 持久化与 `SeatView` 投影。

**明确拒绝**：JSON 内嵌表达式/公式 DSL；日级循环调用 Lua；Lua 持有 `&mut WorldV2` 或任意印钞/刷人原语；长期并存 Rust 与 Lua 两套重复策略实现；复用 V1 含 `f64` 的旧 `sc-data` 结构。

### 2.2 Workspace 无环 Crate 依赖与目录布局

```mermaid
flowchart TD
    V2DATA["crates/sc-v2-data<br/>纯整数 JSON 解析/禁浮点门禁/Mod 补丁合并<br/>外键与数值边界校验/CompiledV2Data/Schema 导出<br/>(零 sc-core 依赖, 零 mlua 依赖)"]
    CORE["crates/sc-core (v2)<br/>纯确定性内核 / WorldV2 / Ledger / OriginCohort<br/>PolicyHost Trait + MonthlyBoundary + KernelIntent<br/>Scoped Facts / 权威提交 / SeatView 投影<br/>(零 mlua 依赖!)"]
    V2LUA["crates/sc-v2-lua<br/>确定性 Lua 5.4 沙箱 / AST+字节码禁浮点门禁<br/>字节码常驻缓存 / MOD_API 管线 / Gas+32MiB<br/>实现 sc_core::v2::PolicyHost"]
    STORAGE["crates/sc-storage<br/>SnapshotEnvelope / v2_cmd_log / v2_bundle_blobs"]
    RUNTIME["crates/sc-v2-runtime<br/>统一 Session::advance_day() & Bundle 编译器<br/>热重载事务协调 / 双模式回放 / 400年压测入口"]

    V2DATA --> CORE
    V2DATA --> V2LUA
    CORE --> V2LUA
    CORE --> STORAGE
    V2DATA --> STORAGE
    CORE --> RUNTIME
    V2LUA --> RUNTIME
    STORAGE --> RUNTIME
    RUNTIME --> SERVER["crates/sc-server"]
    RUNTIME --> CLI["crates/sc-cli"]
```

- **保留旧 V1 隔离**：原 `crates/sc-data` 与 `crates/sc-script`（V1 路径）不做混染，避免 V1 浮点 schema 污染 V2 纯整数边界；V2 全部新能力收口至 `sc-v2-data`、`sc-v2-lua` 与 `sc-v2-runtime`。
- **单测与压测全栈同构**：
  - `sc-core` 内部 312+ 内核单测使用内置基准 `CompiledV2Data::official_base()`（编译期嵌入 `data/v2/`，零双重默认常数！）+ 确定性 `TestPolicyHost` 测试纯执行与守恒内核；
  - `sc-v2-runtime` 承载完整三层（Rust + JSON + Lua）集成测试、1T vs MT 确定性测试、热重载回放测试及 **400 年 7 文明基准压测**，`sc-server` 与 `sc-cli` 均调用同一 `Session::advance_day()`！

```text
star/
├── data/v2/                      # Layer 1 官方基础纯整数 JSON 包
│   ├── manifest.json             # id="base", schema_epoch, ordered file list
│   ├── rules/                    # economy.json, governance.json, science.json, crisis.json, combat.json
│   ├── catalogs/                 # resources.json, buildings.json, ground_units.json, biomes.json
│   ├── ships/                    # chassis.json, modules.json, fitouts.json, alien_hulls.json, peacetime.json
│   ├── factions/                 # wild_factions.json, void_swarm.json, swarm_strains.json
│   ├── ai/                       # sovereign_profiles.json, corp_doctrines.json, admiralty_rubrics.json
│   ├── events/                   # narrative_events.json, blind_boxes.json, voyagers.json, parliament_issues.json
│   └── locales/zh-CN/            # 参数化模板文案（零硬编码过期数字）
├── scripts/v2/                   # Layer 2 官方无状态月度策略与编排 Lua
│   ├── types.lua                 # 自动生成的 LuaLS / EmmyLua 强类型补全桩
│   ├── init.lua                  # 官方 Hook 注册入口
│   ├── directors/                # crisis_director.lua, void_swarm.lua, wild_factions.lua
│   ├── ai/                       # sovereign.lua, corp.lua, vassal_governor.lua, ground_doctrine.lua
│   ├── admiralty/                # ship_pitch.lua, peacetime_ops.lua
│   ├── politics/                 # rebellion_parliament.lua
│   └── narrative/                # events.lua, blind_box.lua, voyagers.lua
├── schemas/v2/                   # sc-v2-data 自动导出的 JSON Schema
└── mods/
    ├── load_order.json           # 显式启用顺序
    └── <mod_id>/                 # manifest.json + definitions/ + patches/ + scripts/ + locales/
```

### 2.3 逐模块三层归属摘要（65 个 V2 `.rs` 文件全覆盖）

| 模块群（`crates/sc-core/src/v2/`） | Layer 1 (JSON) | Layer 2 (Lua · 月结/事件) | Layer 3 (Rust · 内核) |
|---|---|---|---|
| `mod, engine, types` (+ 退役 `v2_rules.lua`, `v2_ai.lua`) | 全部规则/AI 默认参数（消灭双轨常数漂移） | 无 | 主循环阶段调度、类型契约、`SeatCommand`、权威提交 |
| `ledger, banking, exchange, public_finance, patrimony` | 税率、债券期限/票息、准备金、AMT | 自主发债/融资策略选择（月度 AI） | 复式 SFC 账本、`verify_invariants()`、清算、破产重整 |
| `vic3_economy, planetary, land, corporate_market, buyers, haulers, locked_supply, space_city, survey` | 商品基准价、建筑/区划配方、消费需求、运价弹性、勘探档位 | `vassal_governor.lua`（封臣/总督月度基建投资与产业偏好） | 每日市场撮合、`OriginCohort` 人口池、工坊/空间城日产、日级勘探 |
| `contracts, corp_industry, corp_logistics, industrial_orders, yard_orders, corp_science, patent_ecosystem` | 部件原型、六大前沿、代际 FoM 阈值、10 部件商、Duane 曲线、SLA 倍率 | `corp.lua`（月度研发聚焦、专利定价授权、扩产与采购决策） | 排产、交付、违约清算、科研点推进、版税/分红复式入账 |
| `ship/*` (9文件), `ship_blocks, ship_cohorts, ship_intel, combat_intel, projection, catalog` | 船壳尺度、多层网格、舱室/外挂/内饰、5 阵营异星轮廓、三幕破译曲线、教程里程碑 | 无 | 物理规格求解（`*.preview` / `order.quote`）、连通性/重力/损管、舰员队列、`SeatView` |
| `ship_pitch, regional_shipyards, peacetime_ops` | RFQ 模板、标书评分权重、地方船坞加成上限、双用租金/折旧系数 | `ship_pitch.lua`（月度海军需求与多维评标授标）；`peacetime_ops.lua`（双用模式分配） | 日级双用执行、月度租金/SLA 结算、合同落库与地方船坞制造 |
| `military, regional_combat, mobilization, force_transfer, occupation, ground_warfare, boarding_combat, galaxy_gen, planet_surface, territory_geom` | 21+ 陆战/跳帮兵种、生态圈/狭廊矩阵、武器克制与战损参数、星图分布 | `ground_doctrine.lua`（月度兵种招募配比与登陆优先星系，写入战略黑板） | 日级太空战/地面战/三维跳帮 Rayon 求解、BFS 寻路、占领推导、Voronoi |
| `crisis_budget, wild_factions, void_swarm` | 槽位配额、虫潮三阶面板与 5 种变异株系、50–100 年复发区间、4 大野怪舰体/守军/打捞 BOM/25–40 年复归 | `crisis_director.lua`, `void_swarm.lua`, `wild_factions.lua`（半槽分配、轮番队列与目标选择、多周期复发与株系轮换） | 银河综合战力 `isqrt` 缩放纯函数、日级舰队移动与吞噬/360月复苏状态机、守恒打捞奖励 |
| `dynasty, governance, nobility, policy, rebellion_regime, voyagers, blind_box` (+ 拆分 `v2_events.lua`) | 政体/奥尔森/厌战/议会法案表、盲盒与远航遭遇表、双端叙事事件静态目录 | `rebellion_parliament.lua`, `voyagers.lua`, `blind_box.lua`, `events.lua`（触发谓词、分支树、请愿与党鞭博弈） | 日级支持度/远航位置更新、世系记录、政权转换原子交割、受限事件效果执行 |
| `ai, ai_sovereign_game, ai_corp_game` | 帝国人格与巨企学说权重档 | `sovereign.lua`, `corp.lua`（月度外交/战争/同盟/税关/分封/PRM+/竞标，产出 `SeatCommand` + 战略黑板） | `ai::react_daily` & `step_ai_daily_ground_invasions`（读取黑板的纯 Rust 日级毫秒战术反射） |

### 2.4 保留因果序的多阶段月结协议（Multi-Phase Monthly Boundary Slots）

严禁把所有 Lua 调用堆到月末一把算完——严格沿用 `engine.rs:2953–3024` 的真实因果链，在 7 个精确相位插槽按序调用 `PolicyHost::decide()` 并立即校验提交：

```text
[日结热路径: day 1..30 每天] -> 纯 Rust 0 Lua (含读取 MonthlyStrategicBlackboard 的日级战术反射)
[月结边界: day % 30 == 0]
  1. Rust 会计重置、科研/专利/平时双用/后勤/行星经济/厌战/治理/税收/银行清算
  2. [Lua Slot 1: GovernorInvestment] -> 封臣/总督行星基建决策 -> Rust 权威提交
  3. Rust 月度市场出清、破产恢复、世系更新
  4. [Lua Slot 2: Admiralty]          -> 海军现代化、标书评审、平时双用分配 -> Rust 提交
  5. Rust 空间城、专利生态月结
  6. [Lua Slot 3: Voyager]            -> 远航宪章评估与深空遭遇分支 -> Rust 提交
  7. Rust 地方船坞月结
  8. [Lua Slot 4: ParliamentRebellion]-> 议会法案、请愿、地下同盟与叛乱升级 -> Rust 提交
  9. [Lua Slot 5: CrisisDirector]     -> 双层危机半槽配额、虫潮周期/株系/波次、野怪轮番远征/复归 -> Rust 提交
 10. Rust 地面战月结、虫潮/野怪状态机收口
 11. Rust Rayon 并行预聚合 PolityMonthlyDigest / CorpMonthlyDigest
 12. [Lua Slot 6: StrategicAi]        -> 帝国主权 AI + 巨企 PRM+ AI + 盲盒兑换 + 更新战略黑板 -> Rust 提交
 13. [Lua Slot 7: NarrativeEvents]    -> 月度双端叙事事件评估 -> Rust 提交
 14. Rust flush_month_report -> 检查点归档 -> SeatView 推送
```

### 2.5 核心 Rust 契约

```rust
// crates/sc-core/src/v2/policy_host.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonthlyBoundary {
    GovernorInvestment,
    Admiralty,
    Voyager,
    ParliamentRebellion,
    CrisisDirector,
    StrategicAi,
    NarrativeEvents,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalScope {
    Seat(Seat),
    Director { slot: String },
    SystemNarrative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolicyIntent {
    Command(SeatCommand),
    Director(DirectorIntent),
    Narrative(NarrativeIntent),
    UpdateBlackboard(MonthlyStrategicBlackboardPatch),
    SetModKv { namespace: String, key: String, value: i64 },
}

pub struct PolicyProposal {
    pub scope: ProposalScope,      // 由 Rust 宿主按注册权限强制绑定，Lua 不可伪造席位！
    pub hook_id: String,
    pub ordinal: u32,
    pub intent: PolicyIntent,
}

pub trait PolicyHost {
    fn decide(
        &mut self,
        boundary: MonthlyBoundary,
        world: &WorldV2,
        data: &CompiledV2Data,
        digests: &MonthlyFactDigests,
    ) -> Result<Vec<PolicyProposal>, PolicyFault>;
}
```

- **显式数据传入 + 零静默默认回退**：
  - `RoomRuntime { world: WorldV2, data: Arc<CompiledV2Data>, host: Box<dyn PolicyHost>, bundle_epoch: u64 }` 不实现 `Serialize`；
  - SQLite 快照外层包裹 `SnapshotEnvelope { schema_version, engine_abi, fingerprint: BundleFingerprint, bundle_epoch, last_seq, world }`；
  - `step_day_v2(world, data, host)`、`apply_command(world, data, env)`、`project_seat_view(world, data, seat)`、`preview_*` 全部显式接收 `&CompiledV2Data`（过渡期若某些深层辅助函数暂未改完签名，也绝不用静默 `builtin_default` 遮掩，而是明确以编译期错误逼迫逐模块迁移干净）。

---

## 3. 核心算法、确定性与守恒不变量

### 3.1 JSON 编译器与多 Mod 补丁算法
1. **严格无浮点词法/AST 门禁**：逐 Token 扫描所有 JSON，凡见 `.`、`e`/`E`（即便 `1.0` 或 `1e3`）、重复对象键或超 `i64` 范围整数，立即拒载并报精确 `file + JSON Pointer`。
2. **依赖拓扑 + 显式分层语义**：
   - `manifest.json` 声明 `id, version, schema_epoch, requires, load_after, conflicts, overrides`；Kahn 拓扑排序 + 显式 `load_order.json` 顺序验证；
   - `definitions/` 仅允许新增（规范 ID `namespace:local_id`，重名报错）；
   - `patches/` 显式声明 `target`, `set`（对象递归合并、标量覆写、数组默认整替或 `$op: "append_unique"`）, `replace`, `remove`（必须命中目标，禁止用 `null` 表达删除）；
   - **冲突默认拒绝（Conflict-by-Default）**：记录每个最终叶子的来源 `(mod_id, file, pointer)`；若两 Mod 写同一叶子或祖先后代冲突且后者未在 `overrides` 中声明覆写前者，直接拒载并报告双方来源路径。
3. **跨表外键、数值防呆与稠密编译**：
   - 所有目标 DTO 启用 `#[serde(deny_unknown_fields)]`；
   - 校验全部外键（资源 ID、兵种 ID、事件引用的 Lua `predicate_hook`、资产路径防 `..`）、所有除数 `>= 1`、曲线横坐标严格单调、百分比/分账和 `<= 10_000 bp`、反膨胀物理封顶（非泰坦 `fp <= 45M, hp <= 140M`）及最坏乘积防溢出上界；
   - 开放实体按稳定规则分配 `u16`/`u32` 稠密索引（基础项固定槽位 + 扩展项字节序），编译为连续 `Box<[T]>` 与二维扁平矩阵 `unit * N_biome + biome`；文本独立放冷表供 `/api/v2/catalog?fingerprint=...`（ETag 强缓存）与前端/CLI 动态消费。
   - **位掩码升级**：开放新增兵种前，将 `GroundUnitKind::bit_mask()` 的 `u32` 全面替换为按目录长度分配的动态 `BitSet`（`Box<[u64]>`），彻底消除 33+ 兵种溢出。

### 3.2 Lua 5.4 确定性沙箱与高性能宿主
1. **零 I/O 预编译常驻 + 零整树拷贝**：启动/热重载时一次性编译全部 `.lua` 源码为 Lua 5.4 字节码并以 `RegistryKey` 常驻 VM；月结期先由 Rust Rayon 并行算好 `PolityMonthlyDigest` / `CorpMonthlyDigest`，再在 `lua.scope` 内注入零拷贝只读 `UserData` (`WORLD`) 与严格 `__index` 报错的只读 `DATA` 代理表（访问未知键立即抛错，绝不静默返回 `nil`）。
2. **四道纯整数确定性铁闸**：
   - 加载期静态 AST + 字节码双检：拒绝 `/`（`OP_DIV`）、`^`（`OP_POW`）、浮点字面量、`load`/`loadstring`、字符串隐式转数字算术及浮点 `math.*`；
   - 宿主 `CTX` 提供 Rust `i128` / `u128::isqrt` 实现的 `mul_bp`, `mul_div_floor`, `isqrt`, `checked_add`, `clamp`（防 `civ_power * 6_400 * intensity_bp` 在 Lua 64 位整数回绕）；
   - 禁用 `pairs`/`next`（强制 `spairs`），覆写 `tostring` 禁止泄露堆指针地址，返回解码层仅接受 `mlua::Value::Integer`（遇浮点整批拒绝）；
   - 实体正交 RNG：`CTX:rng_range(tag, min, max)` 由 `SplitMix64(seed, bundle_epoch, month, boundary, scope_id, hook_id, tag, draw_idx)` 派生，跨实体随机流互不干扰。
3. **无状态冻结与安全熔断**：
   - 加载完成后递归冻结 `_G` 及模块导出表（禁止可变模块全局变量破坏存读档一致性）；跨月 Mod 自定义整数状态统一经 `WORLD:mod_kv(ns, k)` 与 `SetModKv` 存入 `WorldV2`（单 Mod 上限 256 个 `i64` 键）；
   - 宿主内存上限 `32 MiB`（`Lua::new_with_alloc`），指令 Gas 上限每 Hook `250,000` 条、单月总计 `4,000,000` 条；超限或异常立即中止该 Hook、整批提案丢弃、记录房间告警并安全继续（极端污染时重建干净 VM）；
   - 加载期对所有注册 Hook 执行 **0-Tick 沙盒空跑自检（Dry-Run Smoke Probe）**，提前拦截拼写与空指针错误。
4. **单常驻 VM 先行 + 三模式可叠加 Mod 注册表 (`MOD_API`)**：
   - 默认单房间单常驻 VM 按确定性键序顺序执行（7+7 规模单月 `< 3–8ms`）；由于无状态且 RNG 正交，未来超大星图可无痛切至 `thread_local!` VM 池且输出比特一致；
   - `MOD_API` 提供三种注册原语：`register_predicate / add_weight_modifier`（事件/盲盒/远航叠加）、`add_score_term`（AI 与评标可加性效用项叠加）、`replace_strategy`（导演或整槽独占替换，冲突需显式 `overrides`），提交前按 `(boundary, priority, mod_order, hook_id, scope, ordinal)` 全序排序。

### 3.3 守恒由 Rust 事务边界强制保证
- 任何 Lua 产出的 `SeatCommand` / `DirectorIntent` / `NarrativeIntent` 在 Rust 提交前必须逐项验证权限归属（`ProposalScope` 匹配）、余额充足、目标存活、Y45 末殖民地保护与危机半槽守恒（`Σ active_half_slots + Σ reserved_half_slots <= cap(mode)`，同周期预留转激活只计一次）；
- 全部货币与人口变动严格经过 `Ledger` 与 `OriginCohort` 事务接口，强制满足 `Σ Δbalance_mCr == 0`、`ΔExternal == 0`、`Σ Δpersons == births - deaths`；虫潮/野怪 `crew_nominal == 0` 与打捞零印钞由内核类型与事务强制执行。

### 3.4 双指纹归档、双模式回放与原子热重载
- **双指纹**：`BundleFingerprint { schema_epoch, engine_abi, data_hash_b3, lua_hash_b3 }`（BLAKE3 over canonical sorted compiled data & normalized LF scripts + mod order）。
- **SQLite 去重归档**：新增 `v2_bundle_blobs(data_hash_b3, lua_hash_b3, zstd_blob, manifest_json)`（仅新指纹写一次，常规存盘 0 膨胀）；`v2_cmd_log` 写入权威定序事件 `BundleActivated(seq, day, boundary, old_fp, new_fp)` 并在热切换前落盘检查点，彻底防止 AI 行为变化导致 `last_applied_seq` 错位！
- **双模式回放**：
  - **权威回放**：直接消费已记录的 `SeatCommand` / 决策批次，不重跑 AI；
  - **审计回放**：从 `v2_bundle_blobs` 按历史 `BundleActivated` 边界挂载旧包重新运行 Lua 决策，逐月核对状态哈希。
- **两级热重载协议**：后台完整编译并校验候选 `StagedBundle` → 检查 `compatibility_gate(&world, &staged)`（白名单调参字段 + 无状态 Lua 脚本 + 未删除任何现役实体 ID 方可放行，否则 Fail-Closed 拒切并列出活跃引用计数）→ 在完整日边界暂停并等待 Rayon join → 单事务写入 `v2_bundle_blobs` + `BundleActivated` + 检查点 → 原子替换 `RoomRuntime` 的 `Arc<CompiledV2Data>` 与 `V2LuaHost` → 广播更新后的 `SeatView` 与目录指纹。

---

## 4. 关键决策日志（Decision Log）与提交 Stage 5 红队审查的高风险点

### 已拍板核心决策
1. **保留并扩容 Lua，但彻底剥离其静态配置职责**：`v2_rules.lua` / `v2_ai.lua` 全部迁 JSON，Lua 专注月结/离散策略、AI 评分、危机导演与叙事事件编排。
2. **引入 `sc-v2-data` + `sc-v2-lua` + `sc-v2-runtime` 三新 Crate 隔离 V1 污染**：保持 `sc-core` 零 `mlua` 依赖，并让 Server / CLI / 集成测试 / 400 年压测全部经由 `sc-v2-runtime::Session` 同构执行。
3. **保留 7 个月结因果插槽，不做月末批处理合并**：确保封臣投资、海军招标、远航、叛乱、双层危机与战略 AI 的既有因果顺序不被打乱。
4. **先交付 P0 底座 + P1 原生 400 年双层动态危机**，再按域渐进迁移战略 AI（P2）与叙事/全目录收口（P3）。

### 显式提请 Stage 5 双盲红队重点猛攻的开放风险（Open Risks for Adversarial Stress-Test）
1. **风险 O1（Crate 边界与 312 现有单测体验）**：若 `sc-core` 不依赖 `sc-v2-lua`，那么原本位于 `sc-core` 内部的 312 个单测里，有多少直接依赖 `ai::plan_month_ai` / `wild_factions` / `void_swarm` 行为？如果这些决策搬到了 `sc-v2-lua`，`sc-core` 内部单测用 `NoopPolicyHost` 会不会直接失效、被迫大规模搬家到 `sc-v2-runtime`？对比“`sc-v2-lua` 放在 `sc-core` 下方” vs “`sc-v2-runtime` 放在 `sc-core` 上方”，哪个对现有 312 单测迁移破坏更小、编译/维护综合成本更低？
2. **风险 O2（7 个月结插槽 × 144,000 天的实测开销与复杂度）**：7 个月结插槽每次都要进入 `lua.scope`、校验提案并提交；某些插槽（如 `GovernorInvestment` 和 `StrategicAi`）之间存在跨阶段状态变化，预聚合 `MonthlyFactDigests` 如果被多次失效重算，会不会反而把月结 P99 顶破 `25ms`？
3. **风险 O3（`WorldV2` 去掉 `rules_cfg` 与 `apply_command` / `*.preview` 全量改签名的迁移阵痛）**：在 178k 行代码库里，直接给所有 `sc-core` 顶层及内部函数加 `&CompiledV2Data` 参数，Phase 0~1 的改动面是否过于庞大？是否存在更安全且不引入“静默默认回退”漏洞的过渡绑定机制？
4. **风险 O4（静态 Lua AST/字节码禁浮点扫描的工程复杂度与边界绕过）**：Lua 5.4 中除了 `/` 和 `^`，还有哪些隐蔽方式会产生浮点（如 `tonumber("1.5")`, `string.unpack("d", ...)`, 整数溢出/十六进制浮点 `0x1.fp3`, `math.tointeger`）？自己写完整 Lua AST 解析器是不是过度工程？用字节码检查 + `mlua` 沙箱裁剪能否 100% 封死？
5. **风险 O5（`v2_cmd_log` 权威回放 vs `last_applied_seq` 与 AI 混合编号的真实兼容性）**：当前 `engine.rs` 把人类命令和 AI 命令混用同一条 `last_applied_seq`；在记录 `BundleActivated` 和热重载后，客户端发来的 `CommandEnvelope.server_seq` 与断线重连/审计回放是否存在竞态或序号冲突漏洞？
6. **风险 O6（178k 行巨型迁移的“影子双轨”膨胀风险）**：如果在 P2 期间同时维护 Rust 旧 AI 和 Lua 新 AI 做影子对比，如何防止影子阶段演变成长期双份维护泥潭？

---

## 5. MVP 分阶段渐进迁移与可量化验收门禁

| 阶段 | 核心交付 | 量化验收硬门禁 |
|---|---|---|
| **P0 · 三层底座与零漂移配置收敛** | `sc-v2-data` + `sc-v2-lua` + `sc-v2-runtime`；`v2_rules.lua` / `v2_ai.lua` 迁入 `data/v2/rules/*.json`（盘点并解决 `3_550` vs `4_150`、`360` vs `120` 历史分叉）；`v2_events.lua` 拆为 JSON 目录 + Lua 谓词并正式接入 `step_day_v2`；SQLite `v2_bundle_blobs` + `BundleActivated` + `sc-cli mod-check / data-reload` + `/api/v2/catalog` | 312+ 单测全绿；Server/CLI/测试/压测四入口同种子 1,200 月状态哈希一致；日级 Lua 调用 = 0；浮点 JSON/Lua、未知键、死循环/爆内存测试 100% 拦截；“60 月连跑 vs 30 月存读档换新 VM 续跑”哈希 100% 全等 |
| **P1 · 400 年双层动态危机原生落地** | `wild_factions.json`、`void_swarm.json`、`swarm_strains.json`、`director_slots.json`、`ground_units.json`（21 兵种）、`biomes.json`、`combat.json`；Lua 原生实现 400 年双层危机导演（4 大野怪轮番队列/实力缩放/25–40 年复归 + 虫潮 50–100 年复发/5 种株系变异/15% 基因基线）；Rust 执行守恒与 360 月吞噬星复苏 | **400 年（144,000 天）7 文明压测全绿**：`0 mCr` 外部货币漂移、`0 persons` 人口漂移、织星魂石守恒、至少 3–5 轮虫潮周期与多轮野怪轮番复归；普通日 `P95 <= 12ms`，月结全链路 `P95 <= 15ms / P99 <= 25ms`；不重编 Rust，用 20 行示例 Mod 即可改周期与兵种属性 |
| **P2 · 战略 AI、海军评标、舰船与科研全面三层化** | 迁出 `ships/`、`science/`、`admiralty/`、`economy/` 目录入 JSON；按域逐个将 `vassal_governor` → `ship_pitch/peacetime` → `corp AI` → `sovereign AI` 迁入 Lua（单域影子比对通过即删旧 Rust，绝不长期双轨），写入《月度战略黑板》驱动日级 Rust 战术反射；升级 `GroundUnitKind` 位掩码为动态 `Box<[u64]>` 开放新兵种 | 100 年墙钟耗时相对基线回退 `<= 10%`；单域切换后旧 Rust 立即清理；热改 Lua AI 评分脚本实时改变外交/竞标行为；`web/js/` 24 模块 `node --check` 全绿且通过 `/api/v2/catalog` 渲染 Mod 内容 |
| **P3 · 远航/盲盒/议会叛乱收口与 Mod 生态完备** | 迁出 `voyagers.rs`、`blind_box.rs`、`rebellion_regime.rs` 静态表入 JSON、触发/分支树入 Lua；删除全部 V2 遗留 Lua 配置胶水与 Rust 重复默认常数；交付完整 `schemas/v2/*.schema.json`、`scripts/v2/types.lua`、`docs/MODDING_GUIDE.md` 与 2 个自动化测试示例 Mod（调参包 + 行为包） | 全仓 `crates/sc-core/src/v2/` 业务硬编码平衡表归零；100 次交替热重载+故障注入后回放一致；ARM64/x86-64 与 1T/MT 比特级一致；400 年全量压测与实机浏览器联调全绿 |
