# 01 Draft — Party A (First-Principles JSON Data-Driven & Moddable Architecture)

## 1. 核心论点与边界裁剪

### 最锋利的工程洞见
1. **“编译型数据层 + 纯执行内核”分离（Compile-at-Load, Zero-Overhead-at-Tick）**：
   StarCompany V2 的日 Tick 延迟红线（400 年 144,000 天 `P95 <= 12ms`）与 100% 纯整数确定性决定了：**JSON 只是权威源文件与 Mod 交换格式，绝不是运行期查询容器**。系统必须在启动/热重载时将 `data/v2/*.json` 与有序 `mods/` 补丁层一次性编译、校验、链接成不可变的强类型 Rust 结构 `Arc<CompiledGameData>`（含稠密整型索引与枚举直查数组），日级与 Rayon 并行热点路径只做零分配指针解引用与数组下标读取。
2. **三层开闭边界（3-Tier Open/Closed Moddability Seam）**——避免把 178k 行宏大模拟改造成缓慢又脆弱的通用解释器：
   - **Tier 1 · 规则与曲线参数（Closed Schema，100% JSON）**：宏观经济/税制/外交/治理规则、AI 效用权重、危机节奏与缩放上限、科研专注天花板与达标定代线、战斗/跳帮/后勤修正曲线。
   - **Tier 2 · 数据驱动实体目录（ID-Keyed JSON，可 Mod 改参 + 受控扩展）**：资源与基准价、星球区划与建筑配方、陆战/跳帮兵种及地形适配矩阵、舰船底盘/舱室/外挂/内饰与异星舰体配置、四大野生阵营与虫潮生物变种、科研前沿路线与上游部件商、盲盒与月度事件表。采用“**声明式数据 + 行为标签（Behavior Archetype Tags）**”组合：Mod 既可单字段微调已有实体，也可复用内核行为标签新增新兵种、新建筑、新野生势力或新虫潮变种。
   - **Tier 3 · 纯 Rust 执行内核（Closed Logic，0 硬编码平衡常数）**：复式 SFC 账本、`OriginCohort` 自然人守恒引擎、BFS 跳点/占领推导、三维多甲板跳帮求解器、兰彻斯特海战齐射内核、Rayon 确定性归约、博弈 AI 算法骨架（`PRM+`、反霸权均势评估）。所有原本写死在 `const`/`match` 中的魔数均改为从 `&CompiledGameData` 读取。
3. **JSON 取代 Lua 作为全部参数载体，彻底收拢配置双轨**：
   - 当前 `scripts/rules/v2_rules.lua` + `scripts/ai/v2_ai.lua` 本质上是用 Lua 当静态配置表，却额外付出了 550 行手工 `mlua` 解析胶水代码、无法做静态 JSON Schema 补全、且难以对多层 Mod 做确定性字段级合并。
   - 应将全部参数与声明式目录迁入 `data/v2/*.json`；若未来仍保留 Lua，仅限定为**月度复杂叙事脚本钩子（只读上下文 -> 声明式效果列表）**，彻底禁止用 Lua 承载任何数值表或 AI 权重。

### 明确拒绝做什么（防过度工程裁剪）
- **拒绝通用表达式脚本/公式 DSL 塞进 JSON**：不在 JSON 里写 `"formula": "sqrt(a*b)/c"` 解析执行器（既破坏纯整数可审计性又拖慢热路径）；公式结构留在 Rust，系数/分段表/上下限全放 JSON。
- **拒绝在 `WorldV2` SQLite 快照中内嵌全量静态目录**：避免每次存盘膨胀数 MB 且锁死存档内静态文案/数值无法热更新。
- **拒绝 `RFC 6902` 下标数组补丁**：数组下标在多 Mod 叠加时极易错位损坏，所有可 Mod 集合必须采用**稳定字符串 ID 键控对象**。
- **拒绝大爆炸式一次性停工重写**：绝不为了重构阻塞当前 400 年动态危机功能与 312 个测试的持续绿色。

---

## 2. 整体架构与模块契约

### 2.1 目录与 Crate 职责边界

```text
star/
├── data/
│   ├── v1/                        # （隔离或保留旧 V1 JSON，不与 V2 混用）
│   └── v2/                        # V2 官方基础数据包（Base Pack）
│       ├── pack.json              # pack_id="base", schema_version=1, engine_compat
│       ├── rules/
│       │   ├── economy_rules.json # 原 v2_rules.lua 经济/税制/治理/政策参数
│       │   ├── ai_weights.json    # 原 v2_ai.lua + 战略/公司 AI 阈值
│       │   ├── combat_rules.json  # 海战/跳帮/情报/三幕破译曲线
│       │   └── crisis_rules.json  # 400年双层危机节奏、实力缩放、复归与复发周期
│       ├── catalogs/
│       │   ├── resources.json     # 全部资源/基准价/货运属性
│       │   ├── planetary.json     # 区划、建筑、气候地形定义
│       │   ├── ground_units.json  # 21+ 陆战/跳帮兵种及环境克制矩阵
│       │   ├── ship_hulls.json    # 船壳尺度、多层网格、工期、重力/应力约束
│       │   ├── ship_modules.json  # 舱室、内饰、外挂、表面护甲与美术资源映射
│       │   ├── alien_hulls.json   # 5 阵营异星/生物舰解剖轮廓与图标资产
│       │   ├── rd_ecosystem.json  # 六大前沿、异构路线、10 部件商与试车参数
│       │   ├── wild_factions.json # 四大野生阵营舰船/守军/生态/外交表
│       │   ├── void_swarm.json    # 虫潮生物阶层基础数值与 5 种变异株系
│       │   ├── peacetime_ops.json # 和平双用预设与租金/维保系数
│       │   └── narrative.json     # 盲盒池、行商特许档位、月度声明式事件
│       └── schemas/               # 自动导出的 JSON Schema（供 VS Code / Modder 自动补全）
├── mods/
│   ├── load_order.json            # 启用列表与优先级（后加载覆盖先加载）
│   └── <mod_id>/
│       ├── mod.json               # 元数据、依赖、冲突、mod_class("tuning"|"content")
│       └── ...                    # 仅放置需覆盖或新增的局部 JSON 补丁文件（同相对路径）
└── crates/
    ├── sc-data/src/v2/            # 纯数据编译器：JSON 读取、整数 AST 门禁、分层合并、外键校验、Schema 导出
    ├── sc-core/src/v2/            # 纯执行引擎：通过 `world.data: Arc<CompiledGameData>` 零开销读取
    ├── sc-storage/src/v2.rs       # 持久化仅存 `data_manifest` + `data_fingerprint`；读档时校验并注入 `Arc`
    ├── sc-server/src/room.rs      # 持有全局 `Arc<CompiledGameData>`，支持原子热重载与 `/api/v2/catalog`
    └── sc-cli/ + web/js/          # 统一从 `/api/v2/catalog` & `SeatView` 消费标签、图标与规则元数据
```

### 2.2 三阶段数据流图

```text
[Stage A: Load & Merge (Boot / Reload)]
  data/v2/**/*.json + mods/<ordered>/**/*.json
        │
        ▼ (1) Strict Integer-Only JSON AST Gate (禁止任何浮点 1.5 / 1e-2)
        ▼ (2) Deterministic Keyed Deep-Merge (支持 $replace / $delete + 来源溯源)
        ▼ (3) Typed Deserialize (#[serde(deny_unknown_fields)] 防拼写静默失效)
        ▼ (4) Cross-File Foreign-Key, Range & Conservation Validator (Fail-Closed)
        ▼ (5) Compile Dense Tables + Canonical SHA-256 Fingerprint
        │
        ▼
  Arc<CompiledGameData>  (Immutable, Send + Sync, Zero-Lock Read)
        │
        ├──► sc-server / RoomActor (原子切换; 热重载仅放行 Tuning 兼容变更)
        ├──► WorldV2 { #[serde(skip, default = "builtin")] data: Arc<CompiledGameData>, data_fingerprint }
        ├──► Rayon Parallel Hot Loops (&CompiledGameData 纯下标/结构体只读访问)
        └──► GET /api/v2/catalog (带 ETag=data_fingerprint 缓存供 Web UI & sc-cli 消费)
```

### 2.3 核心 Rust 契约（零签名雪崩设计）

- **在 `WorldV2` 上挂载非序列化不可变句柄**：
  ```rust
  pub struct WorldV2 {
      // ... 现有持久化状态字段 ...
      /// 持久化保存：创建/上次合法迁移该存档时生效的数据包清单与 SHA-256 指纹
      #[serde(default)]
      pub data_manifest: LoadedDataManifest,
      /// 运行期零开销只读编译数据表（永不写入 SQLite 快照！）
      #[serde(skip, default = "CompiledGameData::builtin_default")]
      pub data: Arc<CompiledGameData>,
  }
  ```
- **内置基准兜底（`include_str!` + `OnceLock`）**：
  `sc-data` 在编译期将 `data/v2/*.json` 嵌入为只读字节切片，`CompiledGameData::builtin_default()` 首次调用即走完整编译+校验管线并缓存在全局 `OnceLock<Arc<CompiledGameData>>`。由此保证：
  1. 312+ 单元测试与 400 年压测二进制无论在何种工作目录都能零配置运行；
  2. 基准 JSON 本身若有任何语法/外键/范围错误，在第一次 `cargo test` 就会立刻爆红，杜绝“代码默认一套、磁盘 JSON 另一套”的漂移（**单一事实源：JSON 即 `Default`！**）。
- **向后兼容现有 `V2RulesConfig` 与 `V2AiWeights`**：
  在渐进迁移期间，`CompiledGameData` 内直接包含 `pub rules: V2RulesConfig` 与 `pub ai: V2AiWeights`（由 `rules/*.json` 反序列化生成），原有调用 `world.rules_cfg` 的代码可在过渡期同步镜像，迁移完成后统一收口到 `world.data.rules`。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 严格无浮点 JSON 预检（Integer-Only AST Gate）
由于 `serde_json` 解析整数/浮点有隐式转换风险，在反序列化前先递归遍历 `serde_json::Value` 树：
- 遇到 `Value::Number(n)` 时强制要求 `n.is_i64() || n.is_u64()`（即 `n.as_f64()` 带有小数点或科学计数法的数字全部**硬拒绝**），报错精确到 `file_path + json_pointer`（如 `mods/balance/combat_rules.json#/swarm/thermal_max_mult_bp: 检测到浮点数 2.0，请改用整数万分比 20000`）。
- 保证整个编译产物 100% 纯整数，从源头杜绝跨平台 IEEE-754 漂移。

### 3.2 确定性键控合并与 Patch 语义（Keyed Deep-Merge）
所有实体列表（兵种、资源、建筑、舱室、野生势力、虫潮株系）在 JSON 顶层均为 `Map<EntityId, Object>` 而非匿名 `Array`：
- **Object vs Object**：递归按键合并；若子层对象含 `"$replace": true`，则整对象替换为子层内容（去掉指令键）；若含 `"$delete": true`，则从父层删除该键。
- **Scalar / Array（如 `[10650, 11300, ...]` 固定阈值表）**：子层整值覆盖父层，不做模糊拼接，保证语义一眼透明。
- **Provenance 溯源表**：合并器同步记录每个最终 JSON Pointer 的来源包（`base` / `mod_a` / `mod_b`），一旦校验失败或 Mod 冲突，直接输出完整覆写链。

### 3.3 两阶段 Fail-Closed 校验管线
1. **语法与拼写防呆**：所有反序列化目标结构体启用 `#[serde(deny_unknown_fields)]`；`data/v2/schemas/*.schema.json` 由构建工具/单测自动校验同步。
2. **跨文件外键、值域与守恒护栏（`validate_compiled_game_data`）**：
   - **外键完备性**：检查所有 `GroundUnitDef.batch_bom`、`BuildingDef.inputs/outputs`、`WildFactionDef.salvage_bom`、`ShipModuleDef.bom` 引用的 `resource_id` 必存在于 `resources.json`；检查所有资产图标路径格式合法（防路径穿越 `..`）。
   - **除零与溢出防线**：所有将作为分母的周期/倍率/基数参数强制 `>= 1`；所有万分比概率/税率/比例严格限定在合法闭区间（例如税率 `0..=6000 bp`，反膨胀单舰上限硬封顶 `fp <= 45M, hp <= 140M`）。
   - **SFC 与人口守恒结构性校验**：检查分账比例之和 `<= 10_000 bp`，检查所有非人类实体（野生/虫潮）的 `crew_nominal == 0 && credit_cost == 0`，检查 `GenePaladin` 淘汰回流比例与批量人数是 `MILITARY_PERSON_QUANTUM` 的合法倍数。

### 3.4 热路径零开销数据结构（Dense Compiled Tables）
- **核心闭合枚举（如 4 大野生原型的核心 AI 路由、基础 `HullClass`）**：编译为定长数组 `[T; N]`，热路径通过 `table[kind as usize]` 实现 **O(1) 无分支直接索引**（比现在大 `match` 甚至更快！）。
- **开放可扩展目录（如 `GroundUnitDef`、`ResourceDef`、`BuildingDef`、`ShipFitOutDef`、`SwarmStrainDef`）**：
  - 编译期按 `BTreeMap` 字典序分配稠密整数句柄 `UnitTypeId(u16)`、`ResourceId(u16)`、`StrainId(u16)`；
  - 底层存放在 `Vec<Def>`（连续内存、CPU 缓存友好）+ `BTreeMap<String, Id>`（仅用于指令输入与存档边界转换）；
  - 这样在 144,000 天的日 Tick 和 Rayon 战斗循环里，查表永远是 `O(1)` 切片下标，且跨线程 100% 确定性（无 `HashMap`）。

### 3.5 存档指纹、Mod 分级与热重载契约
- 将编译产物拆出两枚确定性 SHA-256 指纹：
  - **`structural_fingerprint`**：仅对所有已注册的实体 ID 集合、网格维度与核心枚举映射求哈希；
  - **`content_fingerprint`**：对全部合并后的规范化数值与文本求哈希。
- **热重载规则（`POST /api/v2/data/reload` / `sc-cli data-reload`）**：
  1. 完整加载、合并、校验新 `Arc<CompiledGameData>`；任何错误直接返回 400 + 精确文件/路径报错，运行中房间零受影响。
  2. 对比 `new.structural_fingerprint == room.world.data.structural_fingerprint`：
     - **相等（Tuning 调参变更）**：原子替换房间 `world.data` 与 `data_manifest`，刷新派生缓存（如关税表、UI 目录 ETag），并通过 WebSocket 通知前端无缝更新。
     - **不等（Structural 结构变更，如增删兵种/资源/建筑 ID）**：对正在运行的房间**拒绝热重载**，提示“检测到结构型 Mod 变更，仅对新开房间生效”，彻底防止运行中存档出现悬空引用。
- **读档规则（SQLite Restore）**：
  - 若当前磁盘数据包 `structural_fingerprint` 与存档记录一致：自动注入当前 `Arc<CompiledGameData>`（调参 Mod 立即生效，并在日志提示指纹变更）。
  - 若 `structural_fingerprint` 不一致：显式告警并列出缺失/新增的 Mod ID，拒绝静默损坏存档。

---

## 4. 关键风险、边界陷阱与逃生舱

| # | 具体失效场景（178k 行仓库实景） | 根因分析 | 精确缓解与逃生舱 |
|---|---|---|---|
| R1 | **SQLite `WorldV2` 快照体积暴涨 & 反序列化变慢** | 若把完整 `CompiledGameData` 序列化进 `WorldV2`，每次自动存盘与房间恢复都会重复读写数 MB 静态 JSON | `WorldV2.data` 严格标 `#[serde(skip)]`，仅持久化 `<1KB` 的 `data_manifest`（包名+版本+双指纹）；读档边界由 `sc-storage` 显式校验并重新绑定 `Arc` |
| R2 | **312 个现有单测脱离 `data/v2/` 目录运行失败或与 JSON 漂移** | Rust `Default::default()` 与磁盘 JSON 若各写一份数值，极易出现改了 JSON 但单测仍测旧 Rust 常数的双重真相 | `sc-data` 用 `include_str!` 内嵌官方 `data/v2/*.json` 作为唯一 `builtin_default()`，废除手写 Rust 数值 `Default`，并加单测断言磁盘文件与内嵌数据一致 |
| R3 | **Mod 作者手误填错字段名、漏单位或触发除零/数值爆炸** | `serde` 默认忽略未知字段；调大倍率可能冲破 `45M FP / 140M HP` 红线或让 `i64` 乘法溢出 | 强制 `#[serde(deny_unknown_fields)]` + 无浮点 AST 门禁 + 集中式范围/分母/溢出/反膨胀边界校验器 + 导出 JSON Schema 给编辑器即时标红 |
| R4 | **开放 ID 改造破坏已有 SQLite 存档中的 Enum 序列化格式** | 如 `GroundUnitKind` 当前在存档与 `SeatCommand` 中序列化为 `"line_infantry"`，若强改内部表示会破坏存量存档与 CLI 协议 | 开放 ID 在序列化边界统一使用**小写蛇形字符串 ID**（如 `"line_infantry"`），与原 Enum `serde(rename_all="snake_case")` 100% 线上格式同构；内建核心兵种保留常量 ID 映射 |
| R5 | **多 Mod 叠加改同一个兵种或野生势力时互相整块覆盖** | 若按文件级覆盖，Mod A 调攻防、Mod B 改造价会互相吞掉改动 | 全部目录采用 ID 键控递归深合并（Field-level Deep Merge），并在加载日志输出多 Mod 同键覆写冲突诊断清单 |
| R6 | **热重载瞬间与 Rayon 并行日 Tick 产生数据竞争或中途参数撕裂** | 若在日 Tick 中途替换 `world.data`，同一天前半段与后半段看到不同规则 | `RoomActor` 是单线程消息循环拥有 `&mut WorldV2`；热重载作为独立 Actor 消息仅在两日 Tick 边界之间原子替换 `Arc<CompiledGameData>`，Rayon 并行区间仅持有该日不可变 `&CompiledGameData` 借用 |
| R7 | **前端 `web/js/` 与 `sc-cli` 硬编码中文名称/文案/图标导致 Mod 新增内容显示空白** | 当前部分 JS 面板仍有硬编码兵种/阵营中文名与图标路径 | 新增 `GET /api/v2/catalog`（按 `content_fingerprint` 做 ETag 强缓存）统一输出全部实体显示名、描述、颜色、图标路径与分类；前端与 CLI 优先查目录表渲染 |

---

## 5. 关键设计权衡与待核验问题

1. **Lua 的最终去留边界**：
   - `v2_rules.lua` 与 `v2_ai.lua` 明显应彻底被 `data/v2/rules/*.json` 取代；但 `scripts/events/v2_events.lua`（月度叙事事件）是应一并改为纯声明式 `data/v2/catalogs/narrative.json`（让 V2 彻底零 Lua 运行时依赖），还是保留轻量沙箱 Lua 仅用于高级 Mod 的自定义事件脚本钩子？
2. **`WorldV2` 内持有 `#[serde(skip)] Arc<CompiledGameData>` vs 函数签名显式传参 `&CompiledGameData`**：
   - 持有 `#[serde(skip)] Arc` 对 178k 行、数千个函数调用点侵入性最低，但需严格靠 `data_fingerprint` 校验防“直接反序列化忘绑定 Mod 栈”的静默回退；显式传参纯度最高但需改动数百个函数签名。哪种折中在长期维护中更稳？
3. **哪些核心实体值得升级为“完全开放 ID（Mod 可新增）” vs “闭合枚举 + JSON 参数表（Mod 仅可调参）”**：
   - 例如 `GroundUnit`、`SwarmStrain`、`Building`、`Resource`、`ShipFitOut` 非常适合开放 ID；而 `HullClass`、`WildFactionKind`（4 大非对称专属生态状态机）或 `RegimeKind`（封建/议会宪政）若强行全开放，是否会让状态机退化为脆弱的通用脚本？应如何划分最稳的 Mod 扩展点？
4. **遗留 V1 `crates/sc-data` 与 V2 数据层的关系**：
   - 是在 `crates/sc-data` 内新建 `src/v2/` 模块并保持 V1 `src/lib.rs` 隔离兼容，还是将 V1 彻底归档以简化依赖图？

---

## 6. MVP 优先的分阶段渐进迁移路线与可量化验收门禁

每阶段独立合入，**严禁破坏既有 312+ 单测与 100/400 年压测门禁**：

### Phase 0 — 底座落地与 Lua 规则替代（最小可行骨架，不改业务算法）
- **范围**：新建 `crates/sc-data/src/v2/` 编译器（无浮点 AST 门禁 + 键控深合并 + 外键/值域校验 + `include_str!` 基准内置 + 双指纹 + `mods/load_order.json` 支持）；新增 `data/v2/rules/{economy_rules,ai_weights,crisis_rules}.json` 取代 `v2_rules.lua` / `v2_ai.lua`；将 `#[serde(skip)] data: Arc<CompiledGameData>` 接入 `WorldV2`、`sc-storage`、`RoomActor` 与 `POST /api/v2/data/reload` / `sc-cli data-reload` / `GET /api/v2/catalog`。
- **量化验收**：
  - 312+ 单测 100% 通过；1T vs MT 比特级一致；
  - 覆盖测试：验证 2 个测试 Mod 叠加修改不同字段正确合并、浮点 JSON 被拒、未知字段被拒、结构变更拒绝活房间热重载、调参变更热重载 < 5ms 且 Web UI 即时生效。

### Phase 1 — 双层危机、野生阵营、陆战兵种与战斗曲线全量 JSON 化（直接承接 400 年动态危机！）
- **范围**：抽离 `crisis_rules.json`、`void_swarm.json`（含 50–100 年复发 + 5 种变异株系）、`wild_factions.json`（含轮番队列 + 实力缩放 + 25–40 年复归）、`ground_units.json`（21 兵种 + 地形/气候矩阵）与 `combat_rules.json`（含三幕破译曲线）。
- **量化验收**：
  - 完成 **400 年（144,000 天）7 文明压测**：`0 mCr` SFC 漂移、`0 persons` 人口漂移、织星魂石守恒、多轮虫潮 + 四大野生轮番入侵全记录、日 Tick `P95 <= 12ms`；
  - 实测一个 20 行 `mods/example_hardcore/` 补丁包无需重编 Rust 即可改变虫潮复发周期、野生缩放倍率与兵种属性并跑通校验。

### Phase 2 — 舰船积木/多层舱室/异星舰体、和平双用与巨企科研全量 JSON 化
- **范围**：抽离 `ship_hulls.json`、`ship_modules.json`、`alien_hulls.json`、`peacetime_ops.json`、`rd_ecosystem.json`（六大前沿、异构路线、10 部件商、试车台参数），并让 `web/js/` 通过 `/api/v2/catalog` 动态读取展示标签与图标。
- **量化验收**：`crates/sc-core/src/v2/{ship_blocks,ship/*,patent_ecosystem,corp_science,peacetime_ops}.rs` 零硬编码数值表；前端零 JS 玩法计算红线保持 100%；自动导出全部 `data/v2/schemas/*.schema.json`。

### Phase 3 — 经济资源/星球建筑、治理/行商/叛乱/盲盒、事件表收口与 Mod 文档交付
- **范围**：抽离 `resources.json`、`planetary.json`、`governance.json`、`voyagers.json`、`narrative.json`，清理 V2 对 Lua 规则的残留依赖，输出 `docs/MODDING_GUIDE.md` 与 `example_mod` 模板包。
- **量化验收**：全仓 `crates/sc-core/src/v2/` 审计确认零业务硬编码平衡参数表（仅保留纯物理/数学结构常量如 `10_000 bp` 精度基数），全量门禁 + 400 年压测 + `ego-browser` 实机验收全绿。
