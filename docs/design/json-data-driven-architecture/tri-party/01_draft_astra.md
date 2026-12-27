# StarCompany V2 三层架构重构 · Stage 1 独立设计稿

## 1. 核心论点与三层边界宪法

**以决策权、执行权和参数所有权划界，以月结阶段作为策略事务边界。** 最重要的设计决定是保留 Rust 对模拟时间和状态变更的唯一控制权，允许 Lua 替换任意战略决策，但不能重排经济结算顺序。

三条硬判据：

- **JSON**：改变数值、实体定义、曲线或文案即可表达的变化，全部属于数据。
- **Lua**：给定相同事实，可以合理选择不同目标、行动、优先级或触发时机的部分，属于策略。
- **Rust**：决定行动是否合法、执行后世界如何变化、资源如何守恒，以及日级反应与计算密集型求解的部分，属于内核。

拒绝通用 ECS 重写、自研脚本 VM、JSON 表达式语言、每实体 Lua 回调、Lua 直接持有世界引用、长期维护 Rust/Lua 两套策略。

### 1.1 逐模块归属矩阵

本地 `crates/sc-core/src/v2/` 实际清点为 **65 个 `.rs` 文件**，包括 `ship/` 下 9 个。以下按目标职责分组覆盖，文件名省略 `.rs`。属于迁移设计，尚未逐函数完成审计。

| Rust 模块 | JSON 迁出 | Lua 迁出 | Rust 保留 |
|---|---|---|---|
| `mod, engine, types` | 全部规则默认值 | 无 | 类型、时间、阶段调度、命令 |
| `catalog, galaxy_gen, planet_surface, territory_geom` | 目录、生成分布、地貌参数 | 无 | 生成算法、几何 |
| `ai, ai_corp_game, ai_sovereign_game` | 权重、阈值、偏好 | 月度战略、外交、PRM+、研发 | 日级反应、可行集、路线 |
| `banking, ledger, exchange, public_finance` | 利率、税表、费率 | 自主融资选择 | 复式记账、清算、征税 |
| `buyers, haulers, locked_supply, corporate_market, vic3_economy` | 弹性、运价、供给参数 | 月度资本配置、产业偏好 | 撮合、运输、破产处理 |
| `contracts, corp_industry, corp_logistics, industrial_orders, yard_orders` | BOM、产能、合同参数 | 月度采购与扩产选择 | 排产、交付、违约结算 |
| `corp_science, patent_ecosystem` | 前沿、供应商、技术曲线 | 研发聚焦、授权、定价 | 解锁、进度、专利结算 |
| `dynasty, governance, nobility, patrimony, policy` | 制度、疲劳、税档 | 任命、法案、投资偏好 | 继承、资格、财政与支持度 |
| `planetary, land, space_city, survey` | 建筑、人口、勘探参数 | 封臣投资、项目选择 | 人口池、生产、日级勘探 |
| `military, mobilization, force_transfer, occupation` | 动员、损耗参数 | 战略动员目标 | 转移、BFS、占领推导 |
| `ground_warfare, boarding_combat, regional_combat` | 21 兵种、环境矩阵、战斗参数 | 战役优先级 | 日级战术、伤亡、跳帮 |
| `ship/{mod,alien_hulls,boarding_graph,damage,diagnose,geometry,layout,networks,physics}` | 舰体、网格、模块、材料参数 | 无 | 拓扑、物理、损伤、设计验证 |
| `ship_blocks, ship_cohorts, ship_intel, combat_intel, projection` | 部件、显示模板、情报参数 | 无 | 舰员归属、可见性、投影 |
| `ship_pitch, regional_shipyards, peacetime_ops` | 评分权重、租金、基准 | 评标、提案、舰队用途推荐 | 性能计算、合同执行、日级响应 |
| `crisis_budget, wild_factions, void_swarm` | 势力、种姓、三幕曲线、槽位参数 | 周期、目标、变体、远征 | 战力指标、预算约束、生成与移动 |
| `blind_box, voyagers, rebellion_regime` | 事件池、奖励、文本 | 遭遇、赎回、叛乱与请愿触发 | 资产、航行、政权转换 |

现有 `v2_rules.lua`、`v2_ai.lua` 全量迁 JSON 后删除；`v2_events.lua` 拆为 JSON 目录与 Lua 条件、选择器。`sc-script/src/v2.rs` 删除逐字段配置解析器。

特别注意 `ai.rs:560` 确实在日级调用企业提案逻辑。战略偏好改为月初生成持久化计划，日级 Rust 根据计划和实时合法性响应，禁止简单搬整个函数。

## 2. 整体架构与模块契约

增加两个 crate，保持 `sc-core` 无 Lua 依赖。

```text
sc-server / sc-cli / integration tests / benchmark
                    │
              sc-v2-runtime
              ├── sc-script ──→ sc-core ──→ sc-v2-data
              ├── sc-storage ─→ sc-core
              └── sc-core

data/v2/{rules,catalogs,curves,events,locales}/
scripts/v2/{ai,directors,events}/
mods/<id>/{manifest.json,data/,patches/,scripts/,locales/}
```

`sc-v2-data` 独立于 V1 `sc-data`，拥有纯整数 DTO、稳定 ID、Schema、编译器。`sc-core/v2/{boundary,facts,intent,commit}.rs` 定义协议与执行。`sc-script/v2/{sandbox,registry,host}.rs` 实现策略。`sc-v2-runtime/{session,bundle,replay}.rs` 作为唯一组装入口。

```rust
pub struct Bundle {
    pub data: Arc<CompiledData>,
    pub manifest: BundleManifest,
}

pub trait PolicyHost {
    fn decide(&mut self, at: Boundary,
              facts: Facts<'_>, data: &CompiledData)
        -> Result<Vec<Proposal>, PolicyFault>;
}

pub enum Intent {
    Command(SeatCommand),
    Director(DirectorIntent),
    Effect(EventEffect),
}

pub struct Proposal {
    pub scope: Scope,
    pub ordinal: u32,
    pub intent: Intent,
}
```

`Scope` 由宿主根据注册权限赋予，Lua 无法自行指定其他席位。`Session::advance_day()` 是所有正式入口调用的唯一推进函数。

```text
编译期  Rust DTO → JSON Schema + LuaLS types.lua
加载期  Mod解析 → 数据编译 → 脚本检查/预编译 → Bundle
日结期  Rust daily → tactical commands → banking → calendar
月结期  Rust settlement ⇄ Facts → Lua → proposals → Rust commit
        → flush_month_report → narrative → checkpoint
```

**禁止把所有 Lua 决策集中到月末。** 保留 `engine.rs:2953–3024` 的因果顺序，在 `GovernorInvestment`、`Admiralty`、`Voyager`、`Parliament`、`Swarm`、`Wild`、`StrategicAI` 等原位置插入阶段调用。同阶段共享不可变事实集，跨阶段读取已提交结果。

`room.rs:2235–2284` 的事件去重和市场冲击迁入共同运行时及内核，保持原有月结后执行位置。服务器仅负责输入、持久化和广播。

## 3. 核心算法与正确性不变量

### 3.1 数据编译与 Mod 合成

加载流程固定为：

```text
base → manifest依赖拓扑排序 → 显式mod顺序
     → 严格整数解析 → 字段补丁 → Schema → 跨表验证
     → StableId解析 → DenseId分配 → immutable tables
```

拒绝浮点词法、指数、重复键、未知字段及隐式数值转换。对象递归合并，数组整体替换，实体集合按 `namespace:id` 合并。删除必须显式声明，冲突需 `overrides` 指定目标，否则报告双方文件及 JSON Pointer 并拒载。

运行时 `UnitId(u32) → Box<[UnitSpec]>`，存档使用稳定 ID 或带版本映射的索引。当前 `GroundUnitKind::bit_mask()` 使用 `u32`，开放新增兵种前改动态位集，避免第 33 种单位越界。保留 Rust 对有限物理行为类型的枚举。

加载期验证 BOM、外键、曲线单调性、除数、范围及最坏乘积。调参值不允许再经 `serde(default=...)` 悄悄补齐。

### 3.2 Lua 宿主与确定性

首版采用**单房间单线程 VM，Rust 并行生成事实，Lua 顺序决策**。14 个战略主体不足以预先证明需要多 VM。

```lua
return function(ctx, DATA)
  local cfg = DATA:strategy("base:sovereign")
  for _, p in ipairs(ctx:targets()) do
    if p.power_bp < cfg.attack_ratio_bp then
      return {ctx:declare_war(p.id)}
    end
  end
  return {}
end
```

- 高频字段使用精简、排序后的列式事实快照，低频查询使用有生命周期限制的只读 `UserData`。禁止 `WorldV2 → Lua Table` 全量转换。路径、战力、可达性由 Rust 批量计算，禁止 Rust 偷做政策排名。
- 仅允许文本源码，经 Lua AST 白名单检查，拒绝 `/`、`^`、浮点字面量、动态加载、字符串数值运算及浮点库。提供 `mul_div_floor`、`isqrt`、`checked_add` 等宿主整数函数。风险算术表达式转换为检查运算，防止 Lua 整数回绕。返回值递归检查实际 `Integer` 类型。
- 禁止 `pairs/next`、地址字符串化、非确定性元方法和跨调用可变闭包；允许密集数组、宿主 `spairs`。预编译 chunk，每次决策创建隔离环境，持续状态必须由 Rust 托管。
- RNG 按 `seed, epoch, month, phase, scope, hook, tag, draw_index` 派生。`ctx:rng_u64(tag)` 返回两个 `u32`，另提供无偏 `rng_range`，避免有符号溢出及共享随机序列错位。
- 初始预算每 hook 20 万指令、每月 500 万指令、VM 32 MiB，宿主查询按访问行数收费。脚本错误丢弃整批提案并记录，禁止按墙钟决定游戏结果。

Mod 注册采用 `replace(strategy_id)` 独占覆盖与 `subscribe(event_id, priority)` 多播。按 `(phase,priority,mod_order,hook_id,seat_id,ordinal)` 全序提交。禁止隐式覆盖，新增事件必须声明数据依赖及允许的效果种类。

### 3.3 危机与事务

Lua 管理 `Dormant → Reserved → Active → Recovery` 的转换建议，Rust 保存 `cycle_id,next_due_month,reservation,stage`，检查转换合法性及幂等键。

\[
\sum activeHalfSlots+\sum reservedHalfSlots\le cap(mode)
\]

同一周期预留转激活只计一次。Lua 决定强度、敌人和时机，Rust 使用 JSON 曲线及 `i128` 保留现有分步取整、`isqrt`、上下限与 `FrozenShipSpecs`，禁止重新关联乘除改变历史结果。

每项提案先生成 `Delta`，校验权限、当前余额、目标存活、末殖民地保护、预算，再原子提交。

\[
\sum_a\Delta Ledger_a=0,\quad\Delta External=0
\]

\[
P_{t+1}-P_t=Births-Deaths
\]

按 `OriginCohort` 对全体互斥人口容器逐来源核对，舰员、征兵、俘虏、遣返只允许转移。事件奖励引用注册效果，禁止任意账户增发。

### 3.4 指纹、回放与热切换

`D=H(canonical_compiled_data)`，`L=H(ordered_sources,registry,sandbox_ABI)`。Manifest 另记内核版本、Schema、RNG 版本及 Mod 顺序。

内容寻址归档保存不可变数据和源码，每版本一次；SQLite 快照仅存动态状态、`epoch,D,L`。扩展日志记录 `BundleActivated(day,phase,seq,D,L)`、决策批次和拒绝结果。

后台完整编译候选包，只有白名单调参和无状态脚本可在完整日边界切换。先确保归档可恢复，再原子写入激活记录及检查点，最后替换运行时引用。结构 ID、单位语义、持久状态布局变化要求新房间。

回放分两种：权威回放消费已记录决策，禁止重复运行 AI；审计回放按历史包重新决策，逐批比较摘要与月末世界哈希。历史包缺失必须停止。

## 4. 关键风险与逃生舱

| 失效场景 | 精确防线与回退 |
|---|---|
| `/` 中间浮点最终转回整数 | AST 禁用危险操作，单测覆盖间接浮点及负数整除 |
| 世界序列化导致月结雪崩 | 按阶段事实投影、批量查询、限制返回行数 |
| Rayon 捕获 `!Send` VM | VM 固定所属线程，Rayon 只处理纯 Rust 数据 |
| 热重载后回放分叉 | 归档旧包、记录精确激活阶段、双模式回放 |
| 死循环、巨大字符串、递归 | 不可绕过的 gas、分配上限、禁危险库，故障后销毁 VM |
| JSON 删除 Lua 引用实体 | 声明依赖、装载期链接、动态 ID 提交复验 |
| 312 项测试沿用旧默认值 | 同一基础包构造测试世界，旧存档独立迁移器 |
| 政策搬迁改变结算因果 | 原阶段插槽、阶段摘要逐月差分，按域撤回 |
| 多方同时抢占危机槽位 | 提交时重新核算，失败不消耗周期或资源 |
| Lua 结果通过越权席位作弊 | 宿主绑定主体、能力白名单、复用权威命令验证 |
| 注释与运行参数不一致 | 以实际加载结果为迁移基线；虫潮上限当前为 `3550`，旧注释 `4150` 不采信 |

## 5. 待文献、开源实现及评审核验

1. **Lua 整数子集**：核验 Lua 5.4 隐式类型转换、整数回绕、`mlua` hook 异常捕获边界，决定静态受限语法与宿主检查运算的最小组合。
2. **快照与查询成本**：实测 400 年后期实体规模下，列式 DTO、作用域 `UserData` 的交叉点及缓存失效成本。
3. **并发策略**：只有单 VM 超预算且 Lua 占主导时，评估固定分片多 VM、环境隔离与确定性归并。
4. **回放成本**：比较全量决策日志与仅输入、版本归档重算的存储增长及历史内核维护成本。
5. **游戏语义**：评审日级提案响应改月度预授权是否牺牲短时投标机会，以及哪些旧行为必须逐日等价。

## 6. MVP 优先迁移与验收门禁

所有阶段独立合入，均要求 `cargo test --release --workspace` 原有 312+ 测试全绿，新增用例不可替代旧覆盖。

| 阶段 | 交付 | 硬门禁 |
|---|---|---|
| **P0 统一入口** | 数据编译器、运行时、基础规则与 AI 权重 JSON 化；迁移五个事件；统一服务器、CLI、测试与 benchmark | 相同种子和输入，四入口连续 1,200 月摘要一致；日级 Lua 调用及月结脚本磁盘读取均为 0 |
| **P1 400 年危机 MVP** | 虫潮、四野势力目录、曲线、Lua 双层导演、槽位事务、版本归档 | 144,000 日完整运行；构造场景验证连续两次以上复发、预留与释放；槽位越界、重复激活、守恒漂移均为 0 |
| **P2 战略迁移** | 依次迁移封臣、评标、巨企、主权、政治与探索；迁移目录和兵种 ID | 各域先影子比较、只提交一个实现；等价迁移决策差异为 0，明确批准的行为变化独立验收 |
| **P3 收口** | 删除历史策略与配置副本；完整 Mod、Schema、LuaLS、热重载及跨平台回放 | 100 次交替热切换及故障注入后摘要一致；不同线程数、ARM64/x86-64 回放差异为 0 |

性能门禁统一使用 M1 Max、7+7、相同 release 参数，分别统计普通日、月结日和 Lua 全链路。目标 **400 年全日 P95 ≤12 ms，月度策略含事实构建与解码 P95 ≤15 ms、P99 ≤25 ms，100 年总耗时 ≤191.75 s**（相对给定基准增加不超过 15%）。月结仅占约 3.33%，全日 P95 无法单独揭示月结退化。

**优先交付 P0+P1。** 400 年动态危机直接使用最终 JSON、Lua、Rust 契约，避免先增加一轮临时 Rust 导演再迁移。以上为只读核查后的独立设计，性能与确定性指标均为待验证门禁，本轮未修改代码、运行压测或引入外部方案。