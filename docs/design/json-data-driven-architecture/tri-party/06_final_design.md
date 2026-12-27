# 06 Final Hardened Design — StarCompany V2 三层架构重构定稿（JSON 纯数据 + Lua 策略编排 + Rust 纯执行内核）

> **会审元数据**：双盲跨模型架构设计 + 双盲对抗红队闭环定稿  
> - **Party A**：`gpt-6.3-astra`（Codex CLI，Stage 1 `medium` + Stage 5 `high`）→ [01_draft_astra.md](./01_draft_astra.md) / [05_review_astra.md](./05_review_astra.md)  
> - **Party B**：`Gemini Carbon (High)`（独立盲隔离子代理，Stage 1 + Stage 5）→ [01_draft_carbon.md](./01_draft_carbon.md) / [05_review_carbon.md](./05_review_carbon.md)  
> - **前置基线与综合初稿**：[00_context_pack.md](./00_context_pack.md) / [04_merged_design_v1.md](./04_merged_design_v1.md)  
> - **闭环状态**：两路红队提出的 **12 项 `BLOCKER`（Astra B1–B7 + Carbon C-B1..C-B5）** 与 **13 项 `MAJOR`（Astra M1–M7 + Carbon C-M1..C-M6）** 已 **100% 显式闭环**，所有拼盘冗余已裁剪，实质分歧完整保留。

---

## 1. 三层架构宪法（零混用、零重复、单向真源）

依据**执行频率（日级 144,000 次 vs 月级 4,800 次）× 变更与 Mod 频率 × 守恒写权限**正交划分三层职责：

| 层级 | 载体路径 | 唯一职责 | 严禁越界红线 |
|---|---|---|---|
| **Layer 1 · JSON** | `data/v2/` + `mods/*/definitions\|patches/` | **100% 静态纯整数事实源**：全局规则、AI 人格权重、实体属性目录（兵种/资源/建筑/船壳/模块/异星舰体/科研前沿/部件商/野生阵营/虫潮阶层与变异株系）、配方 BOM、分段折线锚点、参数化文案模板 | 严禁任何浮点字面量（含 `1.0` / `1e3`）、严禁表达式/公式 DSL、严禁在 Rust/Lua 中保留重复默认常数 |
| **Layer 2 · Lua** | `scripts/v2/` + `mods/*/scripts/` | **低频月结与离散事件的策略、评分、导演与叙事编排大脑**：400 年双层危机节奏与目标调度、月度帝国/巨企战略 AI、海军部标书评审、平时双用推荐、封臣/总督基建投资、议会叛乱/远航/盲盒/双端叙事事件触发与分支 | 严禁硬编码平衡数字（全读只读 `DATA`）、严禁在日级循环调用、严禁直接持有 `&mut WorldV2` 或绕过守恒账本、严禁保留跨调用可变闭包状态（Upvalue） |
| **Layer 3 · Rust** | `crates/sc-core/src/v2/` | **纯确定性物理求解与守恒执行内核**：日级高频主循环（0 Lua）、Rayon 多核太空战/陆战/三维多甲板跳帮/市场出清求解、SFC 复式账本（`0 mCr`）、`OriginCohort` 人口队列（`0 persons`）、星图 BFS/占领推导、实时物理预览（`*.preview` / `order.quote`）、原子事务提交、SQLite 持久化与 `SeatView` 唯一投影 | 严禁硬编码平衡数值表、严禁堆砌高频调参的月度启发式 `if/else` 丛林 |

**现有脚本去留裁决**：
- `scripts/rules/v2_rules.lua` 与 `scripts/ai/v2_ai.lua` → **全部迁入 `data/v2/rules/*.json` 与 `data/v2/ai/*.json` 后退役**，同时删除 `crates/sc-script/src/v2.rs` 中 550 行手工解析胶水。
- `scripts/events/v2_events.lua` → **静态字段/文案/数值拆入 `data/v2/events/narrative_events.json`**，触发谓词与动态绑定迁入 `scripts/v2/narrative/events.lua`，并**移除 `sc-server` 外层重复调用**，统一收口到引擎月结边界。

---

## 2. 硬化后的整体架构与跨 Crate 契约

### 2.1 Workspace 无环依赖图（单向两新 Crate 栈，全栈 100% 同构）

```mermaid
flowchart TD
    V2DATA["crates/sc-v2-data<br/>纯整数 JSON 词法/AST 禁浮点门禁 · 多 Mod DeepMerge<br/>分类 bp/外键/单调性校验 · CompiledV2Data · Schema 导出<br/>(零 sc-core 依赖, 零 mlua 依赖)"]
    V2LUA["crates/sc-v2-lua<br/>确定性 Lua 5.4 沙箱 (mlua 0.10.5 set_memory_limit)<br/>Function::dump Proto 禁浮点/OP_SETUPVAL 字节码门禁<br/>原生冻结 DATA 表 · i128 CTX 原语 · 实体正交 RNG · Gas 计费<br/>(仅依赖 sc-v2-data + mlua, 零 sc-core 依赖!)"]
    CORE["crates/sc-core (v2)<br/>WorldV2 (受控非默认绑定句柄 Option&lt;Arc&lt;CompiledV2Data&gt;&gt;)<br/>PolicyHost Trait (默认装配 V2LuaHost, 单测可按需换 Mock)<br/>ScopedFacts 信息隔离视图 · ValidatedAction 原子提交 · SeatView<br/>(276+ 存量单测原地保留 · two_century_7civ_swarm_bench 原生跑满三层!)"]
    STORAGE["crates/sc-storage<br/>v2_cmd_log (仅外部命令 + 严格 INSERT + nonce 幂等)<br/>v2_bundle_blobs (zstd 去重) · v2_room_epochs · checkpoint_seq"]
    SERVER["crates/sc-server (RoomActor 线程本地 VM + 后台热编译)"]
    CLI["crates/sc-cli (mod-check / data-reload / catalog)"]

    V2DATA --> V2LUA
    V2DATA --> CORE
    V2LUA --> CORE
    CORE --> STORAGE
    V2DATA --> STORAGE
    CORE --> SERVER
    STORAGE --> SERVER
    CORE --> CLI
    STORAGE --> CLI
```

> **实质分歧保留说明（Substantive Minority Dissent）**：
> - **方案采纳（Gemini Carbon `C-B1` / `CUT-1`）**：将零 `sc-core` 依赖的泛型沙箱 `sc-v2-lua` 置于 `sc-core` 下方（同时保留 `PolicyHost` Trait 与可选 feature 开关），砍掉胶水层 `sc-v2-runtime`。核心理由：仓库 276+ 存量单测位于 `sc-core` 内部依赖 `pub(crate)`，且 `AGENTS.md §4` 法定压测入口就是 `cargo build --release -p sc-core --example two_century_7civ_swarm_bench`；`mlua 0.10` 本已在 workspace 依赖中并常驻 `CARGO_TARGET_DIR` 热缓存。
> - **保留异议（Astra）**：倾向新增顶层 `sc-v2-runtime` 保持 `sc-core` 绝对零 C/FFI（`mlua`）依赖，代价是需将 44+ 策略单测及压测 example 迁出 `sc-core`。若未来需要把 `sc-core` 编译至 `wasm32` 无 Lua 目标，可通过 `#[cfg(feature = "lua-runtime")]`（默认开启）条件隔离 `sc-v2-lua` 依赖，无需改动业务架构。

### 2.2 `WorldV2` 受控非默认数据绑定（终结 1,000 处签名雪崩且 0 静默回退）

- `WorldV2` 内部持有私有字段 `#[serde(skip)] data: Option<Arc<CompiledV2Data>>`（`Option` 默认值严格为 `None`，**绝不静默回退到 `official_base()`**！）；提供 `#[inline] pub fn data(&self) -> &CompiledV2Data`（未绑定直接 panic，Fail-Closed）。
- 唯一合法构造路径：
  1. `new_world_v2(..., data: Arc<CompiledV2Data>)`（单测辅助函数统一使用编译期 `include_str!` 嵌入 `data/v2/` 的 `CompiledV2Data::official_base()`，彻底消灭 Rust `default_xxx()` 双重真相！）；
  2. `SnapshotEnvelope::into_bound_world(self, data: Arc<CompiledV2Data>) -> Result<WorldV2, BundleMismatchError>`（先强制核验 `data_hash_b3` 与 `catalog_id_table` 完全匹配，再注入 `Some(data)`）。
- 无 `WorldV2` 的纯无状态 HTTP 预览/报价端点（`*.preview` / `order.quote`）显式接收 `&CompiledV2Data`。

### 2.3 严格保真 `engine.rs` 因果顺序的月结插槽协议（闭环 `B5`、`C-M1`、`C-M2`）

绝不强行凑固定 7 槽、绝不打乱 `void_swarm -> ground_warfare -> wild_factions` 真实因果序，按实际业务因果点精确切分：

```text
[日结热路径: step_day_v2 每日 0 Lua]
  Rust 太空战/地面战/三维跳帮/市场出清/船坞/空间城/日级虫潮与野怪移动
  -> Rust 日级战术反射 (ai::react_daily + step_ai_daily_ground_invasions，仅在 P2 起读取持久化战略计划)
  -> world.clock.day += 1 -> banking::settle

[月结边界: day % 30 == 0]
  1. Rust 会计重置 + 科研/专利/平时双用/后勤/行星经济/厌战/治理/税收/银行清算
  2. [Lua Slot: GovernorInvestment]  (仅传轻量局部摘要) -> Rust ValidatedAction 原子提交
  3. Rust 月度市场出清、破产恢复、世系与贵族记录
  4. [Lua Slot: Admiralty]           (仅传待评 RFQ/标书与闲置舰切片) -> Rust 原子提交
  5. Rust 空间城、专利生态月结
  6. [Lua Slot: Voyager]             (仅传远航宪章切片) -> Rust 原子提交
  7. Rust 地方船坞月结
  8. [Lua Slot: ParliamentRebellion] (仅传不满/法案/同盟切片) -> Rust 原子提交
  9a. Rust 现役虫潮月度推进与母巢/吞噬星360月复苏收口 (释放过期槽位!)
  9b. [Lua Slot: SwarmDirector]      (仅传 CrisisPowerSummary) -> Rust 原子提交新虫潮波次/周期
 10. Rust 地面战月结 (settle_ground_warfare_month —— 真实更新殖民地归属!)
 11a. Rust 现役野怪月度生态推进、退兵与覆灭收口 (释放过期半槽!)
 11b. [Lua Slot: WildDirector]       (基于最新殖民地归属与空闲半槽!) -> Rust 原子提交野怪远征/复归
 12. Rust Rayon 唯一一次并行预聚合 PolityMonthlyDigest / CorpMonthlyDigest (包含上述全部最新状态!)
 13. [Lua Slot: StrategicAi]         (按 Seat 严格隔离 ScopedFacts，执行主权 AI / 巨企 AI / 盲盒兑换) -> Rust 原子提交
 14. Rust flush_month_report
 15. [Lua Slot: NarrativeEvents]     (保持原 room.rs:2330 月结后时序，将 last_monthly_event_id 移入 WorldV2 持久化!) -> Rust 原子提交
 16. Lua 宿主执行一次 lua.gc_collect() 归零瞬态垃圾 (< 0.2ms) -> 检查点归档 -> SeatView 推送
```

---

## 3. 核心硬化机制（闭环全部 12 项 BLOCKER + 13 项 MAJOR）

### 3.1 JSON 编译、分层补丁、分类值域与防窜号（闭环 `C-B5`, `M4`, `M5`, `C-M5`, `m3`）
1. **词法级禁浮点 & 重复键门禁**：仅对 JSON 数字 Token 检查（不误杀文本中的 `.`/`e`），遇任何小数点/指数、超 `i64` 或同对象重复键立即报 `file + JSON Pointer` 拒载。
2. **显式分层与墓碑冲突检测**：
   - `definitions/` 仅新增（规范 ID `namespace:local_id`，重名拒载）；`patches/` 使用 `target` + `set` / `replace` / `remove`（禁止 `null` 删除；支持数组 `$op: "append_unique"`）；
   - 合并器记录每个叶子的 `(mod_id, file, pointer)` **及删除墓碑**（防止 Mod B 删除后重建绕过冲突检测）；无 `overrides` 声明的跨 Mod 同键冲突默认拒载。
3. **语义化整数类型校验（闭环 `M4`）**：
   - `ShareBp(0..=10_000)`：份额/概率/税率上限；
   - `RatioBp(0..=100_000)`：允许 `corp_rfq_markup_bp = 12_200`、`war_strength_ratio_bp = 13_500` 等大于 `1.0x` 的合法倍率；
   - `SignedRateBp(-5_000..=10_000)`：关税补贴与幸福度修正；
   - `ShareVectorBp`：分账向量求和 `<= 10_000`，所有除数 `>= 1`，折线横坐标严格递增，单舰上限受非泰坦 `45M FP / 140M HP` 反膨胀红线硬封顶。
4. **热路径零分配位集与防窜号门禁（闭环 `C-B5`, `M5`, `C-M5`）**：
   - 兵种位掩码采用栈上 16 字节 `Copy` 值类型 **`UnitBitSet([u64; 2])`**（零堆分配，上限 128 种兵种，编译期校验 `len <= 128`）；
   - `ground_units.json` 从 P1 起采用资源键映射 `batch_bom: { "alloys": ... }`（不再写死四元组）；P1 开放现有 21 兵种属性，待 P2 完成 `SeatCommand` 规范字符串 ID 与目录投影升级后再开放第 22+ 新兵种；
   - **在线热重载严格锁死稠密 ID 表**：热切必须满足 `old_data.dense_id_tables == staged_data.dense_id_tables`（增/删/重排实体 ID 一律要求新开房间，彻底消灭内存中 `UnitId(21)` 静默窜号！）。

### 3.2 Lua 5.4 确定性沙箱、无状态铁律与信息隔离（闭环 `B3`, `B4`, `C-B3`, `C-B4`, `M2`, `M3`, `C-M1`, `C-M4`, `C-N2`）
1. **彻底根绝闭包 Upvalue 隐藏状态（闭环 `B3`, `C-B3`）**：
   - 加载期校验所有注册进 `MOD_API` 的回调函数原型及子 `Proto`，**直接禁止 `OP_SETUPVAL` 指令**；
   - 注册结束后对全部闭包 Upvalue 表递归冻结，并且**缓存不可变字节码 chunk，每次决策调用均在全新隔离函数环境中执行**（零跨调用可变闭包存活）；
   - 全部 Mod 跨月自定义整数状态统一经 `WORLD:mod_kv(key)` 与 `SetModKv { key, value }`（`namespace` 由 Rust 宿主按调用方 `mod_id` 强制绑定！）持久化进 `WorldV2`（单 Mod 上限 256 个 `i64` 键）；
   - **0-Tick 空跑自检仅在编译校验期的一次性临时 VM 上针对标准夹具世界执行后即刻销毁**，绝不触碰房间正式 VM！
2. **150 行封死 Lua 5.4 全部浮点逃逸（闭环 `B4`, `C-B4`, `CUT-2`）**：
   - 砍掉自研完整 Lua AST 解析器，直接对 `Function::dump(false)` 产出的 Lua 5.4 字节码递归扫描 `Proto`：拒绝 `Proto::k[]` 中任何 `LUA_VNUMFLT`（`0x13`），拒绝指令 **`OP_LOADF`、`OP_DIV`、`OP_DIVK`、`OP_POW`、`OP_POWK`** 及 `OP_MMBIN/I/K(TM_DIV|TM_POW)`，拒绝 `OP_SETUPVAL`；
   - 白名单沙箱初始化：清空字符串默认元表全部算术元方法（`__add..__unm`）；`math` 仅保留 `{abs, max, min, type, maxinteger, mininteger}`；替换 `tonumber` 为纯 Rust 严格十进制 `i64::from_str`；删除 `string.pack/unpack/packsize`、`load/loadfile/dofile`、`pairs/next`、`os/io/debug/package`；覆写 `tostring` 禁止输出堆指针地址；包装 `string.format` 拒绝 `%e/%E/%f/%g/%G/%a/%A`；
   - 宿主 `CTX` 注入纯 Rust `i128` / `u128::isqrt` 原语：`mul_bp`、`mul_div_floor`（安全捕获 `d <= 0` 与 `i64::MIN // -1`）、`isqrt`、`clamp`、`sort_scored(list, score_key, id_key)`（规避 Lua 非稳定快排 `C-N2`）、以及正交派生无偏整数 `rng_range(tag, min, max)`；
   - 返回解码层拒绝任何 `mlua::Value::Number`（浮点）及稀疏数组 `#`。
3. **零 FFI 穿透的 `DATA` + 按席位隔离的 `ScopedFacts`（闭环 `M3`, `C-M1`）**：
   - `DATA` 在加载期一次性物化为 VM 内原生 Lua 表 + 纯 Lua 严格 `__index` 防拼写报错元表 + `__newindex` 冻结（运行期查表 0 Rust FFI 开销！）；
   - `StrategicAi` 等席位 Hook 仅接收按当前 `Seat` 投影的只读 **`ScopedFacts` `UserData`**（严格屏蔽竞品私有蓝图与隐藏科研真值，继承 `ai_corp_game.rs:5041` 信息隔离测试）；仅 `SwarmDirector` / `WildDirector` 获授全局宏观只读视图。
4. **防饿死 + 防宿主机打穿的独立计费（闭环 `M2`, `C-M4`）**：
   - 使用 `mlua 0.10.5` 真实接口 **`Lua::set_memory_limit(32 * 1024 * 1024)`**（移除不存在的 `new_with_alloc`）；
   - **废除跨 Hook 共享的月度总 Gas 池**，改为**单次 Hook 独立预算**：`250,000` 条 VM 指令 + 宿主查询按行数计费（`host_query_units <= 8_000`）+ 每插槽注册 Hook 数量上限 `<= 64` + 禁止 `pcall` 吞掉预算异常；
   - 房间常驻单 VM 在该房间所属 OS 线程内创建（遵守 `mlua` `send` 与生命周期约束），每月 15 号收口后调用 `lua.gc_collect()` 归零瞬态垃圾；
   - **裁剪 Rust 侧三套 `MOD_API`（`CUT-4`）**：Rust 宿主每插槽仅调 1 次顶层分发入口；策略独占替换（`replace_strategy`）与有序事件订阅（`subscribe`）用约 150 行纯 Lua `scripts/v2/lib/mod_api.lua` 实现并在 `init.lua` 后冻结（可加性评分项待 P2 实际 AI 需求落地时在纯 Lua 库内按需开启）。

### 3.3 两级提交语义、跨域原子事务与危机预留仲裁（闭环 `B6`, `C-M4`, `M6`, `m2`）
1. **确定性全序键**：宿主为每条提案构建显式 `Ord` 排序键 `(boundary, priority, mod_order, hook_id_bytes, scope_key_bytes, ordinal)`，重复键直接拒收。
2. **两级隔离提交**：
   - **Level 1 · 契约/安全故障（`PolicyFault`）**：含浮点、越权 `ProposalScope`、非法 ID、Gas/内存超限、运行时报错 → **整次 Hook 调用提案全部丢弃**，记入房间审计告警并继续（污染风险时销毁重建干净 VM）；
   - **Level 2 · 业务原子单元（`ValidatedAction`）**：每个 `SeatCommand` / `DirectorIntent` / `NarrativeIntent` 在 Rust 内先预检全部受影响域（账户余额、人口池、库存、半槽配额、Y45 末殖民地保护、目标存活），**所有校验通过后一次性原子提交**；如单条命令因竞争或余额不足拒单（`ProposalRejected`），仅无副作用回滚该单条，绝不连坐同批其他合法命令，且杜绝“付了钱没给兵”的半提交残局！
3. **危机半槽预留跨期仲裁（闭环 `M6`）**：
   - 进入虫潮 `trigger_month - 24` 预留窗口时，若现有野怪已占满 `4/4` 半槽：**严禁强制和平正在进行的野怪战争**，冻结新开任何野怪战线，虫潮 2 个预留半槽作为高优先级保留配额登记（允许现有野怪自然结束退场释放，到破界日强制保障虫潮准时降临）。

### 3.4 统一单调定序、零膨胀 SQLite 归档与热重载崩溃恢复闭环（闭环 `B1`, `B2`, `B7`, `C-B2`, `C-N1`, `C-N3`）
1. **彻底分离外部命令序号与内部仿真序号（闭环 `B1`, `C-B2`）**：
   - `world.last_applied_seq` **仅由房间层处理外部人类/CLI `SeatCommand` 时单调递增**；`v2_cmd_log` 保持纯 `SeatCommand` 契约且 SQL 改为**严格 `INSERT`（严禁 `INSERT OR REPLACE` 静默覆盖！）**，并持久化 `(room_id, seat, nonce)` 幂等结果表；
   - `engine.rs` 内部日级 AI 与月结 Lua 提案改用独立的 `world.internal_sim_seq += 1`，绝不与外部 `server_seq` 撞号，也不写百万行 AI 日志进 `v2_cmd_log`。
2. **单一确定性纪元回放与原子热切表结构（闭环 `B2`, `B7`, `C-B2`, `C-N3`, `CUT-3`）**：
   - 新增两张独立元数据表并通过 `ALTER TABLE` 兼容升级旧库：
     - `v2_bundle_blobs(data_hash_b3, lua_hash_b3, zstd_bundle_blob, manifest_json, PRIMARY KEY (data_hash_b3, lua_hash_b3))`（内容寻址去重，日常存盘 **0 额外膨胀**）；
     - `v2_room_epochs(room_id, bundle_epoch, activated_at_day, after_external_seq, data_hash_b3, lua_hash_b3, checkpoint_seq, PRIMARY KEY (room_id, bundle_epoch))`；
   - `v2_snapshots` 增加独立单调 `checkpoint_seq`（彻底解决同月两次热切主键 `(room_id, month_index)` 碰撞！），`v2_live_state` 同步携带 `bundle_epoch, data_hash_b3, lua_hash_b3, checkpoint_seq`；
   - **热重载后台预构建 + 临界区原子提交**：后台线程完成 JSON/Lua 编译、临时 VM 0-Tick 自检与 `zstd` 预压缩 → 进入两次 `step_day_v2` 之间的静默日边界，检查 `old.dense_id_tables == staged.dense_id_tables` 与白名单兼容性 → **单 SQLite 事务原子写入 `v2_bundle_blobs` + `v2_room_epochs` + `v2_snapshots(checkpoint_seq)` + `v2_live_state` 恢复游标** → 交换内存 `Arc<CompiledV2Data>` 与 `V2LuaHost` → 向前端推送携带新 `bundle_fingerprint` 的 `SeatView`；
   - **前端与 CLI 防闪烁同构（闭环 `C-N1`）**：`v2_client.js` 检测到 `SeatView.bundle_fingerprint` 变更后，先 `await fetch('/api/v2/catalog?fingerprint=...')` 预热本地字典再调 `morphHtml`；`sc-cli` 同步支持 `sc-cli catalog` 与 `sc-cli mod-check / data-reload`。
   - **历史默认值分叉裁决（闭环 Carbon 盲区 #5 & Astra 盲区 #3）**：实证盘点所有 Rust `default_xxx()` 与 `scripts/rules/v2_rules.lua` 差异（如 `void_swarm_wave_cooldown_days`：`types.rs=360` vs `v2_rules.lua=120`；`void_swarm_scale_cap_bp` 两者均为 `3550`，修正 `void_swarm.rs:483` 过期注释 `4150`），统一以**线上实际加载的 `v2_rules.lua` 值为官方基础包真值**并在 P0 PR 报告中逐项公示。

---

## 4. 红队审查闭环矩阵（Review Closure Matrix）

| 缺陷 ID | 来源 | 严重度 | 裁决状态 | 精确闭环措施（锚定本文章节） |
|---|---|---|---|---|
| **B1 / C-B2** | Astra + Carbon | BLOCKER | Accepted & Fixed | 拆分外部 `last_applied_seq` 与内部 `internal_sim_seq`；`v2_cmd_log` 严格 `INSERT` + `(room,seat,nonce)` 幂等；独立建表 `v2_room_epochs` 不污染 `SeatCommand`（§3.4） |
| **B2 / CUT-3** | Astra + Carbon | BLOCKER | Accepted & Fixed | 砍除百万行 AI 日志双模式回放；统一为“检查点 + `v2_room_epochs` + `v2_bundle_blobs` + 外部 `v2_cmd_log`”单一确定性纪元回放 + 月末状态哈希审计（§3.4） |
| **B3 / C-B3** | Astra + Carbon | BLOCKER | Accepted & Fixed | 字节码禁 `OP_SETUPVAL` + 注册后冻结 Upvalue 表 + 缓存字节码每次调用全新隔离环境 + 0-Tick 自检仅在临时校验 VM 执行 + 月末 `lua.gc_collect()`（§3.2） |
| **B4 / C-B4 / CUT-2** | Astra + Carbon | BLOCKER | Accepted & Fixed | 砍掉自研 AST 解析器；`Function::dump` 递归扫描拦截 `LUA_VNUMFLT`、`OP_LOADF`、`OP_DIV/DIVK`、`OP_POW/POWK`、`TM_DIV/POW`；白名单清空字符串算术元表、`math`、`tonumber`、`string.pack/format`（§3.2） |
| **B5 / C-M2** | Astra + Carbon | BLOCKER | Accepted & Fixed | 严格按 `engine.rs` 原因果点拆分 `SwarmSettle→SwarmDirector→GroundSettle→WildSettle→WildDirector→StrategicAi→NarrativeEvents`，并将 `last_monthly_event_id` 移入 `WorldV2`（§2.3） |
| **B6 / C-M4** | Astra + Carbon | BLOCKER | Accepted & Fixed | 引入 `ValidatedAction` 跨域预检+原子提交，区分 Level 1 `PolicyFault`（整 Hook 丢弃）与 Level 2 `ProposalRejected`（单条无副作用跳过）（§3.3） |
| **B7 / C-N3** | Astra + Carbon | BLOCKER | Accepted & Fixed | 检查点独立 `checkpoint_seq` + 单 SQLite 事务同步写入归档、纪元、检查点与 `v2_live_state` 恢复游标；`ALTER TABLE` 增加指纹索引列（§3.4） |
| **C-B1 / M1 / CUT-1** | Carbon + Astra | BLOCKER | Accepted & Fixed | 采纳 `sc-v2-data -> sc-v2-lua -> sc-core` 单向栈（保留 `PolicyHost` Trait + 可选 feature），312 单测与 `-p sc-core --example two_century_7civ_swarm_bench` 100% 原地跑满三层真栈（§2.1，保留 Astra 异议） |
| **C-B5** | Carbon | BLOCKER | Accepted & Fixed | 在线热重载强制断言 `old_data.dense_id_tables == staged_data.dense_id_tables`；存档携带 `catalog_id_table` 字符串映射，彻底防内存实体窜号（§3.1） |
| **M2** | Astra | MAJOR | Accepted & Fixed | 改用 `mlua 0.10.5` 真实 `Lua::set_memory_limit`；废除共享月度池改为单 Hook `250k` 指令 + 宿主查询按行数计费 + 禁止 `pcall` 吞异常（§3.2） |
| **M3** | Astra | MAJOR | Accepted & Fixed | 席位 AI 仅接收 `Seat` 隔离的只读 `ScopedFacts`；`SetModKv.namespace` 由宿主绑定；沿用隐藏数据扰动单测验证零信息泄露（§3.2） |
| **M4** | Astra | MAJOR | Accepted & Fixed | 拆分为 `ShareBp` / `RatioBp` / `SignedRateBp` / `ShareVectorBp` 分类校验，保留删除墓碑防冲突绕过（§3.1） |
| **M5 / C-M5 / CUT-5** | Astra + Carbon | MAJOR | Accepted & Fixed | P1 仅开放现有 21 兵种属性且采用键名 `batch_bom`；升级为栈上 16 字节 `Copy` `UnitBitSet([u64; 2])`（上限 128 兵种）；P2 同步更新 `SeatCommand` 规范字符串 ID 后开放新增兵种（§3.1） |
| **M6** | Astra | MAJOR | Accepted & Fixed | 明确定义虫潮 24 月预留与现役野怪满槽的仲裁规则（不强和现役战争、冻结新战线、允许自然退场释放并保障破界日准点触发）（§3.3） |
| **M7** | Astra | MAJOR | Accepted & Fixed | P0 先实测同配置三组基线（纯 Rust / 空宿主 / 真实 Lua），分别测量普通日 P95、月结各阶段与总墙钟后再固化阈值，不拍脑袋承诺数字（§5） |
| **C-M1** | Carbon | MAJOR | Accepted & Fixed | 插槽改为按需 `BoundaryDigest<'a>`，重型 Rayon Digest 全月仅算 1 次（危机落定后、战略 AI 前）；`DATA` 物化为 VM 内原生冻结 Lua 表（0 FFI 穿透）（§2.3, §3.2） |
| **C-M3 / CUT-6** | Carbon + Astra | MAJOR | Accepted & Fixed | `WorldV2` 采用非默认受控句柄 `Option<Arc<CompiledV2Data>>`（未绑定必报错，经 `SnapshotEnvelope::into_bound_world` 校验绑定），避免 P0 千处签名雪崩（§2.2） |
| **C-M6** | Carbon | MAJOR | Accepted & Fixed | 严禁 `main` 合入双轨开关；单域迁移在 PR 内以确定性夹具 + 100 年宏观基线达标即单轨切换并删旧 Rust（§5） |
| **m1–m3 / C-N1–C-N3 / CUT-4** | Astra + Carbon | MINOR | Accepted & Fixed | 补齐 65 文件精确口径、显式 `Ord` 排序键、数字 Token 级校验、`CTX:sort_scored` 稳定排序、前端先 fetch 目录再 `morphHtml`、纯 Lua `mod_api.lua` 裁剪（§3.1–3.4） |
| **跨平台创世浮点债 & 全局人口流量审计** | Astra 盲区 | Scope Note | Accepted into P0/P3 Gate | 在基准测试补齐全局自然人流量恒等式（`ΔPop == Births - Deaths`）与星图创世哈希基线；`galaxy_gen.rs` 历史 `f64` 迁纯整数列入 P3 专项清理，不阻塞 P0–P1 |

---

## 5. MVP 分阶段渐进迁移路线与可量化验收门禁

每阶段独立 PR 合入，`cargo test --release --workspace`（全部 312+ 存量单测与新增测试）全程保持 100% 全绿：

| 阶段 | 核心交付范围 | 可量化硬门禁 |
|---|---|---|
| **P0 · 三层地基、定序修复与基准摸底** | 新建 `crates/sc-v2-data` + `crates/sc-v2-lua` 并单向接入 `sc-core`；迁出 `v2_rules.lua` / `v2_ai.lua` 至 `data/v2/`（公示历史默认差值表并删除 Rust 重复 `default_xxx()`）；拆分 `v2_events.lua` 接入引擎并清理 `sc-server` 外层旧调用；修复 `last_applied_seq` vs `internal_sim_seq`、独立 `checkpoint_seq`、`v2_bundle_blobs`、`v2_room_epochs`、`sc-cli mod-check / data-reload / catalog` 与 `/api/v2/catalog` | ① 312+ 原有单测全绿 + 浮点 JSON/Lua（含 `10/2` `OP_LOADF`、`tonumber("1.5")`、`OP_SETUPVAL` 闭包计数、死循环/32MiB OOM）100% 拦截；<br>② “60 月连跑 vs 30 月存读档换新 VM 续跑”哈希 100% 全等；<br>③ 实测同配置三组基线（纯 Rust / 空宿主 / 真实 Lua）的普通日 P95、月结耗时与 100 年墙钟，日级 Lua 调用严格 = 0 |
| **P1 · 400 年双层动态危机原生落地** | 迁出 `wild_factions.json`、`void_swarm.json`、`swarm_strains.json`、`director_slots.json`、`ground_units.json`（21 兵种 + 键名 `batch_bom`）、`biomes.json`、`combat.json`；以 Lua 原生实现 `swarm_director.lua`（50–100 年复发、5 种变异株系、15% 基因基线回落、动态银河综合实力缩放）与 `wild_director.lua`（四大野怪轮番队列、25–40 年深空复归、织星姊妹方舟守恒）；Rust 执行 `ValidatedAction` 原子落库与被吞噬星 360 月复苏 | ① **`two_century_7civ_swarm_bench 400 45`（144,000 天）全绿**：`0 mCr` 外部货币漂移、`0 persons` 人口漂移、织星魂石 `free+committed+lost == total_ark_pool`、实测多轮虫潮复发与四大野怪轮番复归；<br>② 400 年普通日 `P95 <= 12ms`、月结 Lua 增量符合 P0 实测基线预算；<br>③ 20 行测试 Mod 无需重编 Rust 即可改动虫潮复发周期、野怪倍率与兵种面板 |
| **P2 · 战略 AI、海军评标、舰船与科研全面三层化** | 迁出 `ships/`、`science/`、`admiralty/`、`economy/` 至 JSON；按单域顺序（`vassal_governor` → `ship_pitch/peacetime` → `corp AI` → `sovereign AI`）迁入 Lua（保留 `ai.rs:3588-3622` 权威仲裁、单 PR 单轨切换即删旧 Rust，绝不留双轨开关），按需为日级消费者引入窄作用域持久化战略计划；升级 `UnitBitSet([u64; 2])` 与 `SeatCommand` 规范字符串 ID 开放新兵种 | ① `sc-core` 清除 15,000+ 行月度启发式代码；<br>② `ai_corp_game.rs:5041` 隐藏信息扰动单测通过（零跨席位泄露）；<br>③ 100 年墙钟相对 P0 基线回退 `<= 10%`；前端 24 JS 模块通过 `/api/v2/catalog` 无闪烁渲染 Mod 内容 |
| **P3 · 远航/盲盒/议会叛乱收口与 Mod 生态完备** | 迁出 `voyagers.rs`、`blind_box.rs`、`rebellion_regime.rs` 静态表入 JSON、触发/分支树入 Lua（明确真人待决队列+超时兜底 vs AI 当月同步择优）；清理 V2 残留 Lua 胶水；交付 `schemas/v2/*.schema.json`、`scripts/v2/types.lua`、`docs/MODDING_GUIDE.md` 与 2 个自动化测试示例 Mod（调参包 + 行为包）；专项评估清理 `galaxy_gen.rs` 创世浮点债 | 全仓 65 个 V2 `.rs` 文件业务硬编码平衡表归零；100 次交替热重载+故障注入后纪元回放与状态哈希 100% 一致；1T/MT 与 400 年基准 + 实机浏览器联调全绿 |
