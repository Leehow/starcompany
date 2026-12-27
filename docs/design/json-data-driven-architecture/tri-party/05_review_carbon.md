# Stage 5 盲审对抗红队审查报告（Party B · Gemini Carbon）
**审查对象**：`04_merged_design_v1.md`（StarCompany V2 三层架构重构综合方案）  
**盲审声明**：严格仅基于 `00_context_pack.md`、`04_merged_design_v1.md` 及 4 处指定 Rust 核心源码片段（`engine.rs:2865-3030`、`sc-storage/src/v2.rs:1-180`、`ground_warfare.rs:47-180`、`sc-script/src/v2.rs:720-820`）独立完成，未接触任何 `01_draft_*` 或 `05_review_*`。

---

## 1. 总体结论

**裁决**：**`REVISE_BEFORE_IMPLEMENT`**

**三行核心理由**：
1. 综合方案的三层职责切分（JSON 唯一纯整数事实源 + Lua 月结/离散策略编排 + Rust 日级物理与守恒内核）、《月度战略黑板》与“P1 直接原生落地 400 年动态危机”的主方向扎实正确。
2. 但方案在合并两方草案时引入了 **5 个致命 `BLOCKER`**：`sc-v2-runtime` 顶层装配导致 `sc-core` 312 个内聚单测失明并直接破坏 `AGENTS.md` 强制压测命令；`v2_cmd_log` 强类型结构与内外混用 `last_applied_seq` 无法支撑“双模式回放”与月内 7 插槽因果重放；Lua 5.4 闭包词法 Upvalue 逃逸与 `OP_LOADF`/`OP_DIVK`/字符串元表隐式浮点会直接击穿确定性门禁；按字节序重排稠密索引在热重载“新增但不删 ID”时会静默篡改内存中现役兵种/实体。
3. 此外存在多项“双强融合”拼盘膨胀（如自研 Lua AST 解析器、双模式全量 AI 提案落库、Rust 宿主侧三套 `MOD_API` 求和框架、Phase 0 全仓千处函数改签名），必须在动工前砍除并修补契约漏洞，否则 P0–P1 就会陷入编译雪崩与回放失步。

---

## 2. 分级缺陷清单（`BLOCKER` / `MAJOR` / `MINOR`）

### 2.1 `BLOCKER` 级缺陷（动工前必须修正，否则架构无法闭环或破坏确定性/守恒）

#### `[C-B1]` Crate 依赖拓扑倒置导致 `sc-core` 312 个内聚单测失明，并直接违背 `AGENTS.md` 强制压测门禁
- **目标章节**：§1（Crate 依赖拓扑）、§2.2（Workspace 无环 Crate 依赖）、§4（开放风险 O1）
- **源码锚点与逐步失败推演**：
  1. 在 `engine.rs:2972-3002` 中，`step_day_v2` 的月结分支直接内联调用了 `run_vassal_and_governor_planet_ai`（2972 行）、`step_admiralty_modernization_month`（2980 行）、`settle_voyagers_and_nomads_month`（2986 行）、`settle_rebellion_and_parliament_month`（2990 行）、`settle_void_swarm_month`（2992 行）、`settle_wild_factions_month`（2996 行）、`ai::plan_month_ai`（2999 行）与 `plan_ai_blind_box_sample_redemptions`（3001 行）。
  2. 现有 312+ 单测大量分布在 `crates/sc-core/src/v2/*.rs` 文件内部的 `#[cfg(test)] mod tests` 中，直接访问各模块 `pub(crate)` 私有字段并调用 `step_day_v2` 验证虫潮升级、野怪远征、海军招标、主权宣战与巨企竞标。
  3. 按 §2.2 的拓扑 `sc-core -> sc-v2-lua -> sc-v2-runtime`，由于 `sc-v2-lua` 依赖 `sc-core`，**Cargo 依赖解析器严禁 `sc-core` 在 `[dev-dependencies]` 中反向引入 `sc-v2-lua`**（执行 `cargo test --workspace` 会直接报 `error: cyclic package dependency`）。
  4. 结果：一旦 P1/P2 把虫潮、野怪、评标、战略 AI 迁入 `scripts/v2/*.lua`，`sc-core` 内部单测只能挂载 `TestPolicyHost`（空桩或假桩）：用空桩会让上百个依赖月度策略行为的现有单测瞬间大面积挂掉，被迫剥离 `pub(crate)` 访问权搬家到 `sc-v2-runtime`；用假桩则在 Rust 里重新写一套山寨策略逻辑，直接违反硬约束 #1 与 #6。
  5. **更致命的是**：仓库工程契约 `AGENTS.md` §4 第 47 行硬性规定压测命令为：
     `cargo build --release -p sc-core --example two_century_7civ_swarm_bench && ./target/release/examples/two_century_7civ_swarm_bench 100 45`
     若 `sc-core` 无法调用 `sc-v2-lua`，该 `sc-core` example 要么因无 Lua 变成空壳（违背硬约束 #6 Headless Parity），要么直接破坏仓库法定验收入口！
- **精确修复方案**：
  **砍掉 `sc-v2-runtime`，将 `sc-v2-lua` 下沉至 `sc-core` 下方**：构建严格单向 DAG `sc-v2-data -> sc-v2-lua -> sc-core -> {sc-storage, sc-server, sc-cli}`。
  - `sc-v2-lua` **零 `sc-core` 依赖**：仅依赖 `sc-v2-data` 与 `mlua 0.10`（Lua 5.4 vendored C 代码仅约 30 个源文件，首次编译 < 1.5s 后常驻 `CARGO_TARGET_DIR` 增量缓存，零日常编译负担）。`sc-v2-lua` 负责确定性 VM（32 MiB 限额、Gas 钩子、字节码禁浮点校验、冻结环境、`CTX` `i128` 算术与正交 RNG、基于 `CompiledV2Data` 的 `DATA` 只读表、字节码缓存）并暴露泛型宿主接口：
    `pub fn eval_slot<W: mlua::UserData, Out: DeserializeOwned>(&mut self, slot: &str, ctx: &LuaCallMeta, world_view: &W) -> Result<Vec<Out>, LuaFault>`（内部通过 `lua.scope(|s| s.create_userdata_ref(world_view))` 零拷贝借用）。
  - `sc-core` 就地为只读视图（访问 `WorldV2` `pub(crate)` 字段无需跨 Crate 暴露内部结构！）实现 `mlua::UserData`，并默认装配真实 `V2LuaHost`（同时保留 `PolicyHost` Trait 供极轻量纯账本微单测按需注入 Mock）。
  - 收益：312 个单测 100% 原地保留且直跑真实 `JSON + Lua + Rust` 全栈；`-p sc-core --example two_century_7civ_swarm_bench` 原生跑满 400 年三层引擎；Workspace 少维护一个胶水 Crate。

---

#### `[C-B2]` `v2_cmd_log` 强类型表结构冲突、内外混用 `last_applied_seq` 漂移与月内 7 插槽无法按 `day` 回放
- **目标章节**：§2.4（多阶段月结协议）、§2.5（核心 Rust 契约）、§3.4（双指纹归档、双模式回放与原子热重载）、§4（开放风险 O5）
- **源码锚点与逐步失败推演**：
  1. 查看 `sc-storage/src/v2.rs:35-44` 与 `102-112`：`v2_cmd_log` 的 Rust 结构 `V2CmdLogEntry` 与 SQLite 列严格绑定为 `(room_id, server_seq, day, seat_json: Seat, cmd_json: SeatCommand)`。
  2. **冲突一（Schema 与契约污染）**：§3.4 要求向 `v2_cmd_log` 写入 `BundleActivated(seq, day, boundary, old_fp, new_fp)`。它既没有 `Seat`，也不是玩家/Agent 动作 `SeatCommand`。若硬塞进 `cmd_json`，现有 `serde_json::from_str::<SeatCommand>` 读取回放直接反序列化崩溃；若把 `BundleActivated` 加进 `SeatCommand` 枚举，根据 `AGENTS.md` §1，`GET /api/v2/schema` 与 `sc-cli cmd` 会自动将其暴露为玩家可调命令。
  3. **冲突二（“权威回放不重跑 AI”漏掉非 `SeatCommand` 意图导致次日即刻失步）**：§2.5 明确规定 Lua 产出五类 `PolicyIntent`（含 `DirectorIntent`、`NarrativeIntent`、`UpdateBlackboard`、`SetModKv`），而非仅有 `SeatCommand`。若按 §3.4“权威回放直接消费已记录的 `SeatCommand`，不重跑 AI”，则虫潮波次、野怪远征、叙事效果、`mod_kv` 以及**驱动次日 Rust `react_daily` 的 `MonthlyStrategicBlackboard`** 全部丢失，回放在次日 `engine.rs:2898` 立即分叉！反之若把每月 7 插槽全部提案都塞进 `v2_cmd_log`，400 年压测/长局将产生超 **100 万行** SQLite 写放大。
  4. **冲突三（同日多子阶段时序不可表达 + 内外 `last_applied_seq` 撞号）**：查看 `engine.rs:2898-3022`：
     - 进入 `step_day_v2`（设当前 `day = 29`）→ 第 2898-2918 行日级 AI 执行并自增 `world.last_applied_seq`（`day = 29`）→ **第 2932 行 `world.clock.day += 1` 变为 `30`** → 第 2938 行**在同一次 `step_day_v2` 调用内**立即进入月结边界（此时 `clock.day == 30`），依次穿插执行 Rust 结算与 7 个 Lua 插槽，第 3001-3015 行月度 AI 再次自增 `world.last_applied_seq`（`target_day = 30`）→ `step_day_v2` 返回后，人类玩家在 `day = 30` 下达的命令同样标记 `day = 30`！
     - `v2_cmd_log` 只有 `day` 列没有月内子阶段列，根本无法区分“29→30 日交界月结 Slot 1（必须在 `banking::rebalance` 后、`settle_monthly_markets_and_charter` 前执行）”与“30 日白天人类命令”。
     - 更要命的是：当热重载修改了调参 JSON（例如某兵种造价），第 14 天日级 AI（`engine.rs:2902`）可能比热重载前多发或少发 1 条命令，导致内部 `world.last_applied_seq` 偏移 `+1`，随后与外部客户端或 `v2_cmd_log` 中人类命令的 `server_seq` 正面撞号！
- **精确修复方案**：
  1. **彻底拆分外部输入序号与内部仿真序号**：
     - `world.last_applied_seq`（外部权威输入序号）**仅**由 `RoomActor` 接收外部人类/CLI `SeatCommand` 时递增并写入 `v2_cmd_log`；
     - `engine.rs:2902, 3002` 内部日级 AI 与月度 Lua 提案改用独立的内部单调计数器 `world.internal_sim_seq += 1`（构造内部 `CommandEnvelope` 时不触碰 `last_applied_seq`，也不写 `v2_cmd_log`）。
  2. **独立建表 `v2_room_epochs`，零污染 `v2_cmd_log`**：
     ```sql
     CREATE TABLE IF NOT EXISTS v2_room_epochs (
         room_id TEXT NOT NULL,
          bundle_epoch INTEGER NOT NULL,
         activated_at_day INTEGER NOT NULL,
         after_external_seq INTEGER NOT NULL,
         data_hash_b3 TEXT NOT NULL,
         lua_hash_b3 TEXT NOT NULL,
         PRIMARY KEY (room_id, bundle_epoch)
     );
     ```
     硬性规定热重载**只能在两次 `step_day_v2` 之间的静默边界（且同一 `(day, after_external_seq)` 锚点确定）切换**，严禁在日内或月结 7 插槽中途切包，并在切换瞬间强制落盘 `v2_live_state` / 检查点快照。
  3. **砍掉“双模式回放”，统一为单一确定性纪元回放**：既然 `v2_bundle_blobs` 已按内容寻址归档历史 `(data, lua)` 包，且 `Rust + JSON + Lua` 对给定状态与纪元包是 100% 纯函数，回放只需加载最近检查点快照 → 按 `v2_room_epochs` 挂载对应归档包 → 在精确 `(day, external_seq)` 注入外部人类 `SeatCommand` 并调用 `step_day_v2`，月内 7 插槽与战略黑板自然在原始代码行位置比特级重现，SQLite 零 AI 日志膨胀。

---

#### `[C-B3]` Lua 5.4 闭包词法 Upvalue 跨月状态逃逸 + 加载期 0-Tick 空跑自检自我污染，直接击穿“存读档换 VM 哈希全等”
- **目标章节**：§3.2 第 3–4 条（无状态冻结 `_G`、0-Tick 沙盒空跑自检、`thread_local!` VM 池展望）、§5（P0 门禁：“60 月连跑 vs 30 月存读档换新 VM 续跑”哈希全等）
- **源码锚点与逐步失败推演**：
  1. §3.2 第 3 条写到：“加载完成后递归冻结 `_G` 及模块导出表（禁止可变模块全局变量破坏存读档一致性）……加载期对所有注册 Hook 执行 0-Tick 沙盒空跑自检”。
  2. **致命盲区：冻结 `_G` 与模块返回表，根本冻不住 Lua 函数闭包捕获的模块级 `local` 词法上值（Lexical Upvalues）！**
  3. 构造一个仅 6 行的真实 Mod 脚本反例（`mods/smart_ai/scripts/init.lua`）：
     ```lua
     local seen_months = {} -- 模块级 local 表，作为闭包 Upvalue 被捕获，不在 _G 也不在导出表中！
     MOD_API.register_hook("strategic_ai", "polity_turn", function(ctx, world, data)
         local n = (seen_months[ctx.polity_id] or 0) + 1
         seen_months[ctx.polity_id] = n
         -- 利用 n 调整提案偏好
         return {}
     end)
     ```
  4. 追踪执行灾难：
     - `_G` 递归冻结检查：通过！模块返回表冻结检查：通过！无浮点检查：通过！
     - **污染一（0-Tick 自检污染正式局）**：若在房间正式 `V2LuaHost` VM 上执行“加载期 0-Tick 沙盒空跑自检”，自检在 Day 0 就把 `seen_months[1]` 改写成了 `1`！
     - **污染二（存读档失步）**：连续跑 60 个月时，第 60 月 `seen_months[1] == 61`；而在第 30 月存盘、销毁进程重建新 VM 读档续跑到第 60 月时，`seen_months[1]` 从 `0` 重新计数变为 `31`——**P0 核心门禁“60 月连跑 vs 30 月存读档换 VM”直接哈希分叉！**
     - **污染三（Gas 熔断脏状态与多线程不一致）**：某次 Hook 执行到一半改写了 `seen_months` 后触发 25 万指令 Gas 熔断被中止，即使丢弃返回提案，VM 内部闭包 Upvalue 已被半途篡改；未来切 `thread_local!` 多 VM 池时各线程 Upvalue 各自漂移，确定性彻底崩塌。
- **精确修复方案**：
  1. **字节码禁写 Upvalue + 注册后递归冻结全部闭包 Upvalue 表**：
     - 在加载期字节码校验器中，对所有注册进 `MOD_API` 的回调函数原型（及其嵌套子 `Proto`）**直接禁止 `OP_SETUPVAL` 指令**（禁止重新赋值局部上值变量）；
     - 在 `init.lua` 及所有 Mod 脚本注册完毕后，通过 Lua C API / `mlua` 遍历所有已注册 Hook 闭包关联的全部 Upvalue（`lua_getupvalue`），**对所有 `table` 类型的 Upvalue 递归注入只读冻结元表**（任何写入立即抛错：`"attempt to mutate frozen upvalue table; persist cross-month state via SetModKv"`），彻底在语言运行时层面强制 Hook 100% 纯函数无状态。
  2. **0-Tick 空跑自检隔离**：空跑自检**严禁在正式房间常驻 VM 上运行**，仅在 `StagedBundle::compile()` / `sc-cli mod-check` 阶段创建**一次性校验专用临时 VM**，且必须在上述 Upvalue 冻结**之后**、针对包含“至少 2 国 + 2 企 + 1 场战争 + 1 份标书 + 1 支虫潮/野怪”的标准迷你夹具世界执行后即刻销毁。

---

#### `[C-B4]` Lua 5.4 编译期常量折叠（`OP_LOADF` / `OP_DIVK`）与字符串元表/标准库隐式浮点绕过静态禁浮点门禁
- **目标章节**：§3.2 第 2 条（四道纯整数确定性铁闸）、§4（开放风险 O4）
- **源码锚点与逐步失败推演**：
  1. §3.2 声称“拒绝 `/`（`OP_DIV`）、`^`（`OP_POW`）、浮点字面量、`load`/`loadstring`、字符串隐式转数字算术及浮点 `math.*`”。
  2. **绕过路径 A（Lua 5.4 编译期常量折叠 + `OP_LOADF` 立即数指令）**：
     - 在 Lua 5.4 编译器（`lcode.c::constfolding`）中，脚本写 `local x = 10 / 2` 或 `local y = 2 ^ 3` 会在编译期直接折叠为浮点数 `5.0` 和 `8.0`，**生成的字节码里既没有 `OP_DIV`，也没有 `OP_POW`！**
     - 更隐蔽的是：Lua 5.4 为小范围整数值浮点数专门设计了立即数指令 **`OP_LOADF A sBx`**（将 17 位有符号整数直接作为 `lua_Number` 即 `f64` 载入寄存器，**完全不写入常量池 `Proto::k[]` 的 `LUA_VNUMFLT`**！）。若字节码检查器只扫 `Proto::k[]` 中的浮点常量和 `OP_DIV`/`OP_POW`，`local x = 10 / 2`（编译为 `OP_LOADF 0 5`）将 100% 漏网把 `f64` 送入寄存器！
  3. **绕过路径 B（Lua 5.4 立即数/常量变体指令遗漏）**：
     - 在 Lua 5.4（`lopcodes.h`）中，除以常量 `x / 2` 编译为 **`OP_DIVK`**（以及元方法尾随指令 `OP_MMBIN` / `OP_MMBINI` / `OP_MMBINK` 携带 `TM_DIV` / `TM_POW`），幂运算常量 `x ^ 2` 编译为 **`OP_POWK`**，只拦 `OP_DIV` 与 `OP_POW` 会漏掉所有右操作数为常量的除法和乘方！
  4. **绕过路径 C（运行时标准库与字符串默认元表产浮点）**：
     - `sc-script/src/v2.rs:812` 目前仅禁用了 `os/io/debug/math.random/math.randomseed`。
     - 在 Lua 5.4 中：`"1.5" + 1` 通过字符串默认元表 `getmetatable("").__add` 在运行时解析出 `float 2.5`；`tonumber("1.5")` / `tonumber("0x1.8p1")` / `tonumber("nan")` 产出 `float`；`math.huge` 与 `math.pi` 本身就是 `float` 常量；`string.unpack("d", bytes)` 可凭空反序列化任意 `NaN/Inf` 浮点；`string.format("%f", 1)` 走 C `snprintf` 浮点格式化。
- **精确修复方案**（**无需自研 Lua AST 解析器**，150 行内 100% 封死）：
  1. **完整 Lua 5.4 Dumped Chunk（`Function::dump(false)`）递归 `Proto` 字节码校验器**：
     - 拒绝常量表 `Proto::k[]` 中任何 `LUA_VNUMFLT`（tag `0x13`）；
     - 拒绝指令流 `Proto::code[]` 中所有浮点产生指令：**`OP_LOADF`、`OP_DIV`、`OP_DIVK`、`OP_POW`、`OP_POWK`**，以及事件号为 `TM_DIV` / `TM_POW` 的 `OP_MMBIN` / `OP_MMBINI` / `OP_MMBINK`。
  2. **VM 初始化沙箱裁剪清单（白名单制）**：
     - 清空字符串元表全部算术元方法：`local smt = debug_getmetatable(""); smt.__add=nil; smt.__sub=nil; smt.__mul=nil; smt.__mod=nil; smt.__pow=nil; smt.__div=nil; smt.__idiv=nil; smt.__unm=nil`（随后移除 `debug`）；
     - `math` 表**仅保留白名单** `{ abs, max, min, type, maxinteger, mininteger }`（彻底删除 `huge, pi, sqrt, floor, ceil, sin, cos, tan, asin, acos, atan, exp, log, fmod, modf, deg, rad, ult, tointeger`）；
     - 替换全局 `tonumber` 为纯 Rust 注入的严格十进制 `i64::from_str`（遇小数点/指数/溢出返回 `nil`）；移除 `string.pack` / `string.unpack` / `string.packsize`，并包装 `string.format` 拒绝 `%e/%E/%f/%g/%G/%a/%A` 转换符。

---

#### `[C-B5]` 扩展实体“按字节序分配稠密索引”与“未删现役 ID 即放行热重载 / 存档演化”正面冲突，引发内存中现役实体静默窜号
- **目标章节**：§3.1 第 3 条（稠密索引分配规则） vs §3.4（两级热重载 `compatibility_gate`）
- **源码锚点与逐步失败推演**：
  1. §3.1 第 3 条规定：“开放实体按稳定规则分配 `u16`/`u32` 稠密索引（基础项固定槽位 + 扩展项字节序），编译为连续 `Box<[T]>`”。
  2. §3.4 规定热重载兼容门禁为：“白名单调参字段 + 无状态 Lua 脚本 + **未删除任何现役实体 ID 方可放行**”。
  3. **逐步篡改反例**：
     - 开局启用 `mod_b`，其中新增兵种 `mod_b:laser_tank`。21 个官方基础兵种（`ground_warfare.rs:137` `ALL: [Self; 21]`）占用稠密槽位 `0..=20`，`mod_b:laser_tank` 分配到槽位 **`21`**，世界内行星驻军数组与队列记录 `UnitId(21) -> 5,000 人`。
     - 第 45 天，玩家热重载（或存盘重启挂载补丁包）新增了一个单位 `mod_a:arc_trooper`（**注意：未删除任何现役实体 ID！** `compatibility_gate` 放行！）。
     - 按 §3.1“扩展项字节序”，`"mod_a:arc_trooper" < "mod_b:laser_tank"`，于是新包将槽位 **`21`** 分配给 `mod_a:arc_trooper`，而 `mod_b:laser_tank` 顺延滑落到槽位 **`22`**！
     - 内存中存活的 `WorldV2` 驻军依然持有 `UnitId(21)`——**全银河所有 `5,000` 名激光坦克驻军在热重载瞬间静默变异成了电弧步兵，且无任何报错！**
- **精确修复方案**：
  1. **收紧活跃房间热重载门禁（Live Hot-Reload Gate）**：在线热重载不仅禁止删除 ID，**同时严禁新增或重排任何稠密索引目录的实体 ID**——即强制断言 `old_data.dense_id_tables == staged_data.dense_id_tables`（100% 槽位全等；增删目录实体 ID 一律要求新建房间，或走离线迁移）。
  2. **存档跨包防呆**：`SnapshotEnvelope` 必须持久化一份紧凑的 `catalog_id_table: BTreeMap<CatalogDomain, Vec<String>>`（仅几 KB 字符串列表）且 `WorldV2` 落盘 JSON 中的开放实体键使用规范字符串 ID `namespace:id`（或读档时严格校验 `envelope.catalog_id_table == compiled_data.catalog_id_table`，不一致时若走离线兼容加载必须显式按字符串 ID 重映射稠密槽位，绝不允许裸 `u16` 跨包直读）。

---

### 2.2 `MAJOR` 级缺陷（会导致性能爆表、月结因果错乱或巨大迁移返工）

#### `[C-M1]` `PolicyHost::decide` 签名强绑全局 `MonthlyFactDigests` 与 7 插槽时序自相矛盾，且 `DATA` 动态 FFI 代理引发跨界调用风暴
- **目标章节**：§2.4（步骤 2–13） vs §2.5（`PolicyHost::decide` 签名）、§3.2 第 1 条、§4（开放风险 O2）
- **源码锚点与失败推演**：
  1. 看 §2.4：步骤 2（Slot 1 `GovernorInvestment`）、步骤 4（Slot 2 `Admiralty`）、步骤 6（Slot 3 `Voyager`）、步骤 8（Slot 4 `ParliamentRebellion`）、步骤 9（Slot 5 `CrisisDirector`）**全部发生在步骤 11（`Rust Rayon 并行预聚合 PolityMonthlyDigest / CorpMonthlyDigest`）之前**！但 §2.5 的 `PolicyHost::decide(..., digests: &MonthlyFactDigests)` 却要求所有 7 个插槽都传入 `&MonthlyFactDigests`！
  2. 两难陷阱：若在步骤 2 前算一次 Digest 并一直复用到步骤 12（Slot 6 `StrategicAi`），那么步骤 8 刚爆发的叛乱政权更迭与步骤 9 刚降临的噬星虫潮波次**根本不在旧 Digest 里**，Slot 6 战略 AI 变成瞎子，彻底否定多插槽保因果序的初衷；若每跑完一个插槽就重跑一次全星系 Rayon Digest 预聚合（每月跑 6–7 次），在 400 年 × 4,800 个月结下会白白烧掉数倍线程同步与聚合开销，把月结 P99 推向 `25ms` 红线边缘。
  3. 同时，§3.2 将 `DATA` 设计为每次 `__index` 回调 Rust 校验未知键的代理：在 Slot 6 中，7 国 × 7 企对上百个候选星系/标书/科技打分，若每次读 `DATA.ai.sovereign.war_weight_bp` 都穿透 3 次 `mlua` C→Rust FFI 回调与临时 UserData 分配，单月会产生数万次无谓 FFI 跨越。
- **精确修复方案**：
  1. **按插槽按需传入领域摘要（Domain-Scoped Digest Enum）**：将 `PolicyHost::decide` 的 `digests` 改为 `BoundaryDigest<'a>` 枚举——Slot 1~4 仅传零开销轻量局部视图（如待评标书切片、活跃远航切片）；Slot 5 前仅计算一次全银河战力 `CrisisPowerSummary`；**重型 `PolityMonthlyDigest / CorpMonthlyDigest` 严格只在步骤 11（Slot 5 危机落定之后、Slot 6 战略 AI 之前）由 Rayon 计算唯一一次**，供 Slot 6 与 Slot 7 共享最新事实。
  2. **`DATA` 纯 Lua 原生只读冻结表常驻**：在 `StagedBundle` 加载期一次性把 `CompiledV2Data` 转为 VM 内原生 Lua 表，挂上**纯 Lua 编写的只读防拼写错元表**（`__index` 在缺键时直接调 Lua `error("unknown DATA key")`、`__newindex` 抛错、`__metatable = false`），月结运行期访问 `DATA` 做到 **0 Rust FFI 穿透、0 临时对象分配**。

---

#### `[C-M2]` Slot 5 `CrisisDirector` 与步骤 10“虫潮/野怪状态机收口”因果顺序颠倒
- **目标章节**：§2.4（步骤 9–10） vs §3.3（危机半槽守恒）
- **源码锚点与失败推演**：
  1. 查看 `engine.rs:2991-2997`：现有顺序是 `settle_void_swarm_month` → `settle_ground_warfare_month` → `settle_wild_factions_month`。
  2. 在 §2.4 中，步骤 9 先跑 `[Lua Slot 5: CrisisDirector]`（分配半槽配额、发射新虫潮波次与野怪远征），步骤 10 才跑“Rust 地面战月结、虫潮/野怪状态机收口”。
  3. 因果错乱：首先，本月在地面战与太空战中已被全歼的野怪远征军/虫巢若在步骤 10 才执行“状态机收口”释放 `active_half_slots` 并推进吞噬星 360 个月复苏计时器，那么步骤 9 的 `CrisisDirector` 读到的半槽占用率是**未释放的过期脏值**，导致配额死锁少刷一轮；其次，步骤 9 刚刷出的新虫潮/野怪若紧接着进入步骤 10 的月度状态机收口，会在出生第 0 帧立刻被扣减 1 个月寿命/结算一次月度耗散！
- **精确修复方案**：
  将原 `settle_void_swarm_month` 与 `settle_wild_factions_month` 拆分为严格的前后两半：
  - **步骤 9a（Rust 现役危机月结与收口）**：先执行 `settle_ground_warfare_month`、现役虫潮/野怪月度推进、360 月复苏倒计时递减、已覆灭远征半槽回收；
  - **步骤 9b（`[Lua Slot 5: CrisisDirector]`）**：基于干净的最新空闲半槽与银河综合战力产出 `DirectorIntent`；
  - **步骤 9c（Rust 权威校验并生成新危机实体）**：原子校验半槽上限并落库新远征/新株系波次。

---

#### `[C-M3]` Phase 0 强推全仓显式传 `&CompiledV2Data` 在 178k 行代码中制造千处签名雪崩（风险 O3）
- **目标章节**：§1（数据句柄注入方式）、§2.5（显式数据传入）、§4（开放风险 O3）
- **源码锚点与失败推演**：
  1. 仅在 `engine.rs:2865-3020` 这 155 行内，`step_day_v2(world)` 就向下调用了跨 25 个模块的 **34 个子系统入口**（外加 `apply_command(world, &env)` 扇出的 60+ 命令处理函数与 312 个单测）。当前它们全部通过 `world.rules_cfg` 读取配置。
  2. 若按 §2.5 在 P0 拔掉 `WorldV2` 上的配置句柄，并“以编译期错误逼迫逐模块改签名为显式传 `&CompiledV2Data`”，P0 将被迫在单次提交中修改全仓 64 个文件超 **1,000+ 处函数签名**，直接违反硬约束 #7（Incremental Zero-Big-Bang Migration）。
  3. 方案排斥在 `WorldV2` 挂 `Arc<CompiledV2Data>` 的唯一真实理由是防止 `#[serde(skip, default)]` 在读档时静默回退到未打 Mod 的基础常数。**但防止静默默认回退根本不需要改动 1,000 个内部函数签名！**
- **精确修复方案**：
  采用**非默认绑定句柄（Non-Defaultable Bound Handle）**：
  - 在 `WorldV2` 内保留私有字段 `#[serde(skip)] data: Option<Arc<CompiledV2Data>>`（注意：`Option` 默认值是 `None`，**绝不回退到 `official_base()`**！），暴露 `#[inline] pub fn data(&self) -> &CompiledV2Data { self.data.as_deref().expect("WorldV2 used without bound CompiledV2Data") }`；
  - 将裸 `WorldV2` 反序列化收口为 `sc-core` 受控方法：`SnapshotEnvelope::into_bound_world(self, data: Arc<CompiledV2Data>) -> Result<WorldV2, BundleMismatchError>`（强制校验 `self.fingerprint.data_hash_b3 == data.hash_b3()` 后注入 `Some(data)`），且 `WorldV2::new(...)` 构造器必传 `Arc<CompiledV2Data>`；
  - 无 `WorldV2` 上下文的纯无状态接口（如 `/api/v2/component.preview`、`blueprint.preview`）显式接收 `&CompiledV2Data`。
  - 效果：**零静默默认回退漏洞、零 SQLite JSON 体积膨胀、热重载只需在日边界 `world.rebind_data(new_arc)`、P0 改动面从 1,000+ 处签名缩减为平滑替换 `world.rules_cfg` -> `world.data().rules`！**

---

#### `[C-M4]` 单月共享 `4,000,000` Gas 池破坏跨席位隔离与多线程等价性，且缺少“脚本故障整批丢弃 vs 业务拒单单笔跳过”双层提交语义
- **目标章节**：§3.2 第 3–4 条、§3.3（守恒由 Rust 事务边界强制保证）
- **源码锚点与失败推演**：
  1. **共享月度总 Gas 池漏洞**：§3.2 设定“每 Hook `250,000` 条、单月总计 `4,000,000` 条”。若某月议会/危机插槽或前 4 个帝国消耗了 `3,800,000` 条指令，第 5 个帝国执行到一半撞上 `4,000,000` 月度总墙被强行掐断，导致第 5~7 国与全部巨企当月战略 AI 集体瘫痪（跨实体饥饿攻击）；且一旦未来启用 §3.2 第 4 条的 `thread_local!` 多 VM 并行，并行线程无法获知串行累计月度总 Gas，**1T 与 MT 输出将直接不一致**！
  2. **批量提交与单笔业务拒单混淆**：查看 `engine.rs:2912-2914` 源码注释：
     `// Guarded AI commands (e.g. insufficient cash or duplicate bid) may legitimately reject;`
     由于 Lua 面对的是**插槽开始前的只读快照 `WORLD`**，同一个 AI 席位返回的第 1 条命令花掉现金后，第 2 条命令因手续费/动态报价差额余额不足被 `apply_command` 拒绝，或两个 AI 席位在同一插槽争抢同一稀缺标的导致后者失败，属于**100% 正常的运行期竞争**。若与 §3.2“整批提案丢弃”混为一谈，一条次要命令超支就会连坐废掉该国/该企整月所有合法研发、招标与外交命令；反之若对非原子的多步 `DirectorIntent` 逐条部分提交，又会导致半槽泄漏。
- **精确修复方案**：
  1. **废除跨 Hook 共享的月度累计 Gas 池**：改为严格**每次独立 Hook 调用固定 `250,000` 指令上限** + **每个 `MonthlyBoundary` 注册 Hook 数量上限（如 `<= 64`）**。单次调用完全独立，天然保证跨席位零饥饿干扰且 1T == MT 比特一致。
  2. **明确定义两级校验提交契约**：
     - **Level 1 · 契约/安全故障（`PolicyFault`）**：含浮点、越权伪造 `ProposalScope`、非法未知 ID、Gas/32MiB 超限、Lua 运行时报错 → **整次 Hook 调用输出全部作废**，写 `V2AuditIncident` 告警；
     - **Level 2 · 业务前置条件拒单（`ProposalRejected`）**：通过 Level 1 校验后，按确定性全序逐条在 `&mut WorldV2` 上执行事务化提交；每个 `DirectorIntent` / `NarrativeIntent` / `SeatCommand` 自身必须是**自包含原子事务**（例如 `LaunchWildCrusade` 在同一事务内完成扣半槽与生成舰队，禁止拆成两条提案）；单条因余额/名额不足拒单时仅回滚该单条并静默跳过（`SC_DEBUG_AI=1` 可观测），绝不连坐同批其余合法提案。

---

#### `[C-M5]` `ground_warfare.rs` 开放兵种存在三重代码断层：堆分配 `Box<[u64]>` 劣化日级热路径、四元组 `batch_bom` 锁死配方 Schema、`SeatCommand` 枚举未解耦
- **目标章节**：§3.1 第 3 条（位掩码升级 `Box<[u64]>`）、§5（P1 vs P2 迁移边界）
- **源码锚点与失败推演**：
  1. 查看 `ground_warfare.rs:49-155`：`GroundUnitKind` 是 `Copy` 枚举，`bit_mask(self) -> u32`（第 152 行）在每日地面战与三维跳帮 Rayon 热循环中全是零堆分配寄存器位运算。若按 §3.1 全面替换为堆分配 `Box<[u64]>`（`!Copy`），每个行星战区、跳帮舱段与兵种过滤掩码每次克隆都在日级热循环制造堆分配与指针追逐。
  2. 查看 `ground_warfare.rs:124`：`pub batch_bom: (i64, i64, i64, i64)` 硬编码了 `(alloys, armor_plate, superconductors, rare_gas)` 固定四元组。若 P1 落地 `ground_units.json` 时照搬四元组 schema，到 P2 开放资源目录时就要破坏 `schema_epoch = 1` 的 Mod 兼容性推倒重写。
  3. 根据 `AGENTS.md` §1，`SeatCommand`（如陆军征募命令）直接序列化兵种字段并暴露在 `SeatCommand::schema_catalog()` 中。若 P2 开放新增兵种时内部改为 `u16` 而未同步将 `SeatCommand` 中的闭集 Rust 枚举 `GroundUnitKind` 升级为规范字符串 ID `UnitTypeId`（如 `"base:line_infantry"` / `"line_infantry"` 兼容解析），CLI 与前端根本无法下达新兵种征募命令！
- **精确修复方案**：
  1. **用栈上定长 `Copy` 位集 `UnitBitSet([u64; 2])` 替代堆分配 `Box<[u64]>`**：16 字节 `Copy` 值类型零堆分配，支持高达 **128 种陆战/跳帮兵种**（官方 21 种的 6 倍），`sc-v2-data` 编译期校验兵种总数 `<= 128` Fail-Closed 即可。
  2. **P1 起 `ground_units.json` 即采用资源键名映射 `batch_bom: { "alloys": ..., ... }`**，Rust 编译期转为定长小数组/切片，避免 P1→P2 JSON Schema 破坏性变更。
  3. 明确 P2 开放实体目录时同步执行 `AGENTS.md` 四步协同清单：将 `SeatCommand` 中对应闭集枚举平滑升级为带 `schema_catalog()` 动态枚举提示的规范 ID 字符串类型。

---

#### `[C-M6]` 在全新正交 RNG 契约下强求 P2“单域影子比对”是伪命题，极易拖入长期双轨泥潭（风险 O6）
- **目标章节**：§3.2 第 2 条（实体正交 RNG） vs §5 P2（单域影子比对通过即删旧 Rust）、§4（开放风险 O6）
- **源码锚点与失败推演**：
  1. §3.2 明确重构了随机数派生公式：`SplitMix64(seed, bundle_epoch, month, boundary, scope_id, hook_id, tag, draw_idx)`。这与现有 Rust 单体 AI（`ai_sovereign_game.rs` 5,746 行、`ai_corp_game.rs` 5,202 行）共享/顺序抽签的 RNG 序列**在数学上必然不同**。
  2. 若 P2 要求线上或主干同时保留旧 Rust AI 与新 Lua AI 做逐月命令级“影子比对（Shadow Diff）”，任何一次随机扰动或平局排序差异都会在 3 个月内放大为完全不同的世界线，导致开发者耗费数周去给 Lua 凑旧 Rust 的历史偶然细节，并在主干留下庞大的 `if use_lua_ai { ... } else { ... }` 双轨死代码。
- **精确修复方案**：
  **严禁在 `main` 分支合入任何 Rust/Lua 双轨并存开关！** 将“单域迁移验收”明确定义为 PR 分支内的**确定性夹具单测 + 100 年 7 文明宏观基线门禁**（在同一 PR 内直接删除对应旧 Rust 策略代码，验证：① 312+ 单测全绿；② `0 mCr` / `0 persons` 守恒；③ 100 年压测无崩溃、墙钟回退 `<= 10%`、宣战率/招标成交率/GDP 增长率/帝国存活数落在健康区间），达标即单轨切换合入并永久移除旧 Rust 实现。

---

### 2.3 `MINOR` 级缺陷（边界遗漏与体验/运维隐患）

#### `[C-N1]` `/api/v2/catalog` 旁路接口遗漏 `sc-cli` 决策同构与浏览器热重载 `morphHtml` 时序防闪烁
- **目标章节**：§3.1 第 3 条、§3.4、§5 P2（锚定 `AGENTS.md` §1 & §3）
- **问题与修复**：`AGENTS.md` §1 铁律要求 Web UI 与 `sc-cli state` 享有完全决策同构。若新增 Mod 兵种/建筑/事件文案只挂在 HTTP `/api/v2/catalog?fingerprint=...`，`sc-cli` 渲染器（`crates/sc-cli/src/render.rs`）会打印裸 ID 丧失可读性；同时浏览器在热重载收到新 `SeatView` WebSocket `Patch` 时，若未先拉完新指纹的 `/api/v2/catalog` 就调 `morphHtml`，会出现一帧裸 ID/空文本闪烁。**修复**：① `sc-cli` 同步支持读取房间活跃 Catalog 渲染名称并新增 `sc-cli catalog` 子命令；② `SeatView` 携带 `bundle_fingerprint`，`v2_client.js` 检测到指纹变化时必须先 `await fetch('/api/v2/catalog?fingerprint=...')` 预热本地字典，再执行 `morphHtml` 刷 DOM。

#### `[C-N2]` Lua 5.4 原生 `table.sort` 为非稳定快速排序，同分平局存在排序脆弱性
- **目标章节**：§3.2 第 2 条
- **问题与修复**：Lua 5.4 `ltablib.c::auxsort` 是**非稳定快排（Unstable QuickSort）**。当多个 Mod 通过可加性效用项对候选目标打分出现同分并列时，若脚本作者只写 `a.score > b.score` 忘了二级主键平局决胜，候选顺序会随数组长度与枢轴位置发生非直觉跳变。**修复**：在 `CTX`（或冻结标准库）直接提供强制带唯一 ID 决胜的稳定排序辅助函数 `CTX:sort_scored(items, score_field, id_field)`，并在文档与代码审查中禁用无唯一键兜底的裸 `table.sort`。

#### `[C-N3]` SQLite `SnapshotEnvelope` 缺少旧库升级防呆与指纹索引列，导致 `v2_bundle_blobs` 垃圾回收需全表解包大 JSON
- **目标章节**：§2.5、§3.4（锚定 `sc-storage/src/v2.rs:68-125, 144-158`）
- **问题与修复**：`sc-storage/src/v2.rs:79-99` 的 `v2_snapshots` 与 `v2_live_state` 当前仅存裸 `WorldV2` 的 `state_json`，且 `V2Store::open` 通过 `ALTER TABLE` 原地升级老库。若直接将 `state_json` 换为 `SnapshotEnvelope`，升级后打开存量房间会报晦涩的 Serde 缺字段错误，且清理孤儿 `v2_bundle_blobs` 时不得不逐行反序列化数 MB 的 `state_json`。**修复**：在 `v2_rooms`、`v2_snapshots`、`v2_live_state` 显式通过 `ALTER TABLE` 增加 `bundle_epoch INTEGER`、`data_hash_b3 TEXT`、`lua_hash_b3 TEXT` 元数据索引列；对 `schema_version` 低于三层架构纪元的旧房间给出明确迁移或清晰版本拒载提示。

---

## 3. 过度设计与多方拼盘裁剪审计（Bloat & Mashup Cut-List）

综合方案中有 **6 处典型的“两方草案强行缝合（双强融合）”或纸面炫技设计**，编码前必须果断砍除：

| 编号 | 现方案中的拼盘/过度设计 | 为什么是累赘或自相矛盾 | 裁剪后极简替代方案 |
|---|---|---|---|
| **CUT-1** | 新增第 3 个顶层胶水 Crate **`sc-v2-runtime`** | 为同时讨好“A 方 `sc-core` 零 `mlua`”与“B 方全栈同构”强加的中间层，直接搞残 `sc-core` 312 个内部单测与 `AGENTS.md` 法定压测入口（见 `C-B1`） | **直接砍掉 `sc-v2-runtime`**，改为 `sc-v2-data -> sc-v2-lua -> sc-core` 两新 Crate 单向栈 |
| **CUT-2** | **自研静态 Lua 5.4 AST 解析器**（“AST + 字节码双检”） | `mlua` 已内置官方 Lua 5.4 编译器，再在 Rust 维护一套完整 Lua 5.4 语法 AST 解析器纯属重复造轮子，且连 `10 / 2` 的语义类型都不如编译器清楚 | **砍掉自研 Lua AST 解析器**，仅保留 ~120 行 `Function::dump` 递归 `Proto` 字节码指令/常量扫描 + 30 行沙箱元表/标准库白名单（见 `C-B4`） |
| **CUT-3** | **双模式回放**（既把 AI/Lua 全量决策写库做“权威回放”，又归档 `v2_bundle_blobs` 做“审计回放”） | 两方回放思路生拼硬凑：全量落库在 400 年局制造百万行 SQLite 膨胀，还撞毁 `v2_cmd_log` 类型与月内 7 插槽时序（见 `C-B2`） | **只保留唯一回放路径**：`v2_cmd_log` 仅记外部人类/CLI 命令 + `v2_room_epochs` 记切包纪元 + `v2_bundle_blobs` 归档包重放 |
| **CUT-4** | 在 **Rust 宿主侧（`sc-v2-lua`）** 实现三模式 `MOD_API`（含 `add_score_term` 可加性效用求和引擎） | 若由 Rust 宿主调度 `add_score_term` 求和，Rust 就被迫接管每种 AI 决策的候选枚举循环，把刚迁出的编排逻辑又塞回 Rust，且每个评分项都要跨一次 C↔Rust FFI | **Rust 宿主只认单一入口**：每个 `MonthlyBoundary` 仅调用 1 次 Lua 顶层分发函数；三类 Mod 组合器（谓词修饰、带饱和夹紧 `cap_bp` 的 `add_score_term`、整槽替换）用 **150 行纯 Lua 标准库 `scripts/v2/lib/mod_api.lua`** 实现并在 `init.lua` 后冻结，零额外 FFI 开销！ |
| **CUT-5** | 动态堆分配位掩码 **`Box<[u64]>`** + 允许活跃房间热重载动态扩展实体 ID | 没有房间需要 >128 种陆军兵种；堆分配劣化日级热循环，且在线增项与字节序稠密槽位正面相撞导致实体窜号（见 `C-B5`、`C-M5`） | 改用栈上 16 字节 `Copy` **`UnitBitSet([u64; 2])`**（上限 128 种）；活跃房间在线热重载**严格锁定 ID 注册表不变**（增删实体必须开新房间） |
| **CUT-6** | P0 全仓函数签名强推 **`&CompiledV2Data`** + 每次房间启动在活 VM 上跑 0-Tick 自检 | P0 千处改签名制造无谓合并灾难；活 VM 跑自检存在状态污染风险 | `WorldV2` 挂**无默认值的受控绑定句柄**（`SnapshotEnvelope::into_bound_world`）；0-Tick 自检仅在 `StagedBundle::compile()` 一次性临时校验 VM 上跑 |

---

## 4. 证据与实现盲区（Missed Edge Cases & Undefined Contracts）

1. **双端/多分支叙事事件在全 AI 席位（400 年无头压测）与真人席位下的模态分叉未定义**：
   - `sc-script/src/v2.rs:744` 原 `evaluate_v2_month_events` 此前由 `sc-server` 在 `step_day_v2` 外部调用（甚至未接入 `sc-core` 压测）。
   - P0/P3 将叙事、远航深空遭遇（Slot 3）、议会请愿（Slot 4）统一迁入 `step_day_v2` 内部后：① **必须同步清理 `sc-server` 外层旧调用点**，严防月度事件双发；② 当事件含“玩家多选一分支（Modal Choice）”时，若目标席位是真人，应挂入 `WorldV2` 待决事件队列等待 `SeatCommand` 响应（并设置超时默认选项以防多人房卡死）；若目标席位是 AI（如 400 年 7 文明无头压测），必须在当月由 Lua AI 权重直接选定分支或同步落账，否则待决队列无限堆积或事件效果在压测中永远不生效。
2. **`mlua 0.10` + Lua 5.4 增量 GC 与 `32 MiB` 硬上限的非确定性交互**：
   - Lua 5.4 默认开启分代/增量 GC。若不固定 GC 步调，连续跑 60 个月的老 VM 与第 30 月新建的 VM 内存水位不同：老 VM 可能在某次大表构造时恰好撞上 `32 MiB` 分配器硬顶报错，而新 VM 因碎片少未触发，导致“60 月连跑 vs 30 月重开”在边界内存水位下行为分叉。
   - **契约补齐**：每个月结边界（全部 7 插槽执行完毕后）在宿主侧显式调用一次 `lua.gc_collect()` 归零瞬态垃圾（由于业务状态全在 Rust、Lua 仅留预编译字节码与冻结 `DATA` 表，单次全量 GC 耗时 `< 0.2ms`，且能 100% 消除跨月内存水位漂移与碎片累积！）。
3. **Lua 5.4 最小整数整除溢出异常（`LUA_MININTEGER // -1`）**：
   - 在 Lua 5.4 中，绝大多数整数加减乘溢出是确定性的二进制补码回绕，**唯独 `math.mininteger // -1` 与 `math.mininteger % -1` 以及除数为 `0` 会直接抛 Lua 运行时错误**。`CTX:mul_div_floor(a, b, d)` 与 `CTX:div_floor(a, d)` 必须在 Rust 侧显式处理 `d <= 0`（抛可读错误并由 Level 1 故障隔离接住）与 `i128` 中间态防溢出。
4. **热重载落盘期间的 `RoomActor` 锁竞争与 `zstd` 压缩阻塞**：
   - `sc-storage/src/v2.rs:61` 启用了 SQLite WAL（`synchronous = NORMAL`）。热重载协议（§3.4）要求“在完整日边界暂停 → 单事务写入 `v2_bundle_blobs` + 检查点”。**严禁在持有 `RoomActor` 主锁期间执行 JSON/Lua 编译与 `zstd` 压缩**——必须在后台任务完成 `StagedBundle` 编译、0-Tick 临时 VM 自检及 `zstd_blob` 预压缩，进入日边界临界区后仅做毫秒级 `compatibility_gate` 指针比对、SQLite WAL 落盘与 `Arc` 原子交换。
5. **P0 历史默认值分叉（`3_550` vs `4_150`、`360` vs `120`）的唯一裁决准则缺失**：
   - §5 P0 提到需解决 Rust 默认值与 `v2_rules.lua` 之间的历史分叉，但未规定以谁为准。必须明确立规：**凡 `sc-server` 线上实际加载 `scripts/rules/v2_rules.lua` 生效的值（见 `sc-script/src/v2.rs:796-808` 单测断言）为唯一权威线上真值**；更新那些原本因未加载 Lua 而误测了过期 Rust 硬编码常数的 `sc-core` 单测断言，并在 P0 PR 说明中逐项列出差值清单（遵守用户诚实汇报铁律，绝不暗改单测）。

---

## 5. 最值得保护的核心设计（Top 3）

在砍除上述拼盘累赘并修补 5 项 `BLOCKER` 后，本方案有以下 **3 项极具工程洞察力的核心设计必须在实现中毫不动摇地保留**：

1. **《月度战略黑板（`MonthlyStrategicBlackboard`）》+ 日级纯 Rust 毫秒战术反射（0 日级 Lua）**：
   彻底解开了“高层战略 AI 需要高频调参与 Mod 化”和“144,000 天日级热循环必须维持 `P95 <= 12ms`”之间的死结——让 Lua 在每月一次的低频边界专注战区姿态、兵种配比、PRM+ 学说与预算预授权，把结果固化进 `WorldV2` 持久化黑板，再由纯 Rust Rayon 在每日热路径完成零 FFI 开销的毫秒级战术执行。
2. **严格对齐 `engine.rs` 真实因果链的分阶段月结插槽 + Rust 唯一守恒事务层**：
   拒绝把月度策略粗暴拍扁为月末一次性批处理，保住了“封臣投资→月度市场出清→海军招标→议会叛乱→危机导演→战略 AI 响应”的真实经济与军事因果序；同时坚持 Lua 零 `&mut WorldV2` 权限、一切资金与人口变动必过 Rust `Ledger`（`0 mCr`）与 `OriginCohort`（`0 persons`）守恒校验的铁律。
3. **叫停临时硬编码返工，P0 筑底后在 P1 直接以三层原生形态交付 400 年双层动态危机**：
   拒绝先写几千行一次性 Rust 危机逻辑再重构的弯路，直接用“400 年（144,000 天）多周期虫潮株系轮换 + 四大野怪轮番远征 + 20 行示例 Mod 免重编验证”作为新架构的第一块试金石，确保架构在最早阶段就经受住最高强度的长周期守恒与性能实战检验。