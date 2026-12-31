# Codex Phase A 工程实施任务单（Phase 0 + Phase 1：地基、后端只读契约、双主题新壳与领主垂直切片）

请先完整通读：
1. `AGENTS.md`（工程铁律与验证门禁）
2. `docs/design/ui_refactor/tri-party/06_final_design.md`（本轮已审批的终稿硬化设计）

## 绝对不可违反的仓库红线
- **严禁执行 `git checkout` / `git reset` / `git clean`**，仓库中存在用户未提交的已有修改，严禁覆盖或回退与本 UI 重构无关的文件。
- **严禁引入 npm / Webpack / Vite / React 等前端构建工具链**，坚持零构建原生 ES Modules + 原生 CSS `@layer`。
- **严禁在前端 JS 编写任何玩法数学公式**（含人口增速、兵员汇总、税汇总、物理/价格/报价计算），必须由 Rust/Lua 后端提供。
- **严禁在 `crates/sc-core/src/v2/` 中引入 `HashMap`/`HashSet` 或 `f32`/`f64`**（纯整数 `Milli(i64)` / `i128` / `bp` + `BTreeMap`/`BTreeSet`）。
- **100% 原创 StarCompany 世界观文案**，所有玩家可见文案严禁出现外部游戏名。
- 所有 Cargo 命令必须共享 `CARGO_TARGET_DIR="$(pwd)/target"`（严禁 `cargo clean`）。

---

## 本阶段（Phase A）必须落地的 5 项交付

### 交付 1：后端强类型只读投影扩展（`hud_pulse` + `history_series` + `/api/v2/explain`）
1. 在 `crates/sc-core/src/v2/projection.rs` 的 `SeatView` 新增两个独立顶层 `#[serde(default)]` 字段（并在 `diff_seat_views` 与 `crates/sc-server/src/room.rs` 的脏段抽取中独立注册）：
   - `pub hud_pulse: ViewHudPulse`：
     - `kpis: Vec<ViewHudKpi>`：领主 4 枚（`皇家国库`、`可工作人口`含后端加权年化增速、`军力与舰队`含后端汇总兵员、`直辖负载`含生态安全带 `ViewGaugeSpec`）；巨企 4 枚（`公司现金 / c_safe`含生态安全带、`船坞泊位负载`、`活跃商机与交付`、`月度 SLA 净毛利`）。彻底替代 `v2_client.js:822-836` 的客户端计算。
     - `alerts: Vec<ViewAlertItem>`：含 `id`, `episode_id`, `severity` (`P0` / `P1`), `intervention_required`, `group_key`, `escalation_stage`, `handled_state`, `title`, `due_day`, `target: ViewRouteTarget`, `explain_ref`。同 `group_key` 合并防洪峰；常规 `timed_ops` 留作 P2 不进 P0/P1；严格遵守席位隐私隔离。
   - `pub history_series: ViewHistorySeries`：
     - **仅在月末更新**（或依赖月末已落盘的历史账本/物价快照，保证普通日跳前后 `prev.history_series == next.history_series`，普通日跳 WS 传输 **0 字节**！），提供 12 期顶栏 KPI 整数序列、14 宗商品均价序列、近 8 期公司损益/SLA 序列及 `availability`。
2. 在 `crates/sc-server/src/main.rs` & `room.rs` 新增只读端点 `POST /api/v2/explain`（入参 `{ room_id, token, kind, id }`，按 token 校验当前席位权限，返回 `ViewExplainResponse` 含 `availability`, `unit`, `scale`, `value_num`, `composition_kind`, `bands`, `markers`, `factors`, `fix_route`）。先完整覆盖顶栏 4 KPI、直辖税效/超限、`c_safe` 安全垫、人口增速与告警项拆解，严格禁止通过因子残差泄露对方机密。
3. 在 `crates/sc-cli/src/render.rs` 中将 `hud_pulse.alerts`（P0/P1）与关键 `hud_pulse.kpis` 同步渲染到 `sc-cli state` 输出，保持 CLI 与 Web 100% 同源。
4. 补充 Rust 单元测试验证：① 连续普通日跳中 `diff_seat_views` 对 `history_series` 产生 **0 次**脏标记；② 领主与巨企的 `hud_pulse` / `alerts` / `explain` 零跨席泄密。

### 交付 2：隔离 V1 至 `web/legacy.html` + 建立高水准 CSS `@layer` 双主题设计体系
1. 将当前 `web/index.html` 的旧版 V1 单人模式完整迁移至 `web/legacy.html`（确保访问 `/legacy.html` 仍能正常使用 V1）；精简 `web/index.html` 为干净的 V2 双席位直入壳（顶栏/大厅保留跳转 `/legacy.html` 链接），并仅 `<link rel="stylesheet" href="css/entry_v2.css">` 单一入口表。
2. 构建 `web/css/entry_v2.css` 与 `web/css/v2/`：
   - 首行声明 `@layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;`；
   - 通过 `@import url(...) layer(legacy);` 装入迁移期尚需兜底的旧样式，并审计清除旧表中会引发级联反转的 `!important`；
   - 充分发挥你的最高审美水准打磨 `web/css/v2/tokens.css`, `themes.css`, `layout.css`, `primitives.css`, `domains.css`：
     - 严格限定在 `.sc-v2-root` 作用域；
     - **领主皮肤 (`[data-role="lord"]`)**：克制高级的暗绒紫黑（非纯黑 `#000`，如 `#0d0a14` → `#141020` → `#1b152a` 四档静谧明度层次）+ 哑光古铜鎏金（`#d8b15e`）+ 绯红蜡封点缀 + `>=16px` 精致衬线标题；
     - **巨企皮肤 (`[data-role="corp"]`)**：精密深空冷钢（`#081018` → `#0e1824` → `#142232`）+ 降饱和电青（`#58c4f6`）+ 工业琥珀（`#e5a440`）+ 细腻工程蓝图网格与等宽刻度；
     - **暗色排版与对比度硬标准**：正文与密集数字表一律高 x-height 无衬线 + `font-variant-numeric: tabular-nums`（禁细体 `<400`/窄体/小号衬线）；正文 `>=4.5:1`、控件与数据图形 `>=3:1`；用明度阶差与 1px 细腻 Hairline 取代满屏发光边框；状态语义色（绿/琥珀/红/青）与阵营色正交，且全配形状/图标冗余；
     - **`1280×720` 至 `2560×1440` 严防溢出**：48px 单行顶栏在 1280px 下总宽 `<= 1,180px`（P0 危机独立在 28px 按需红丝带，`<1520px` 隐藏 KPI 行内微图，`<1440px` 收敛单步菜单），全分辨率零横向滚动条。

### 交付 3：新模块化运行时内核、统一指挥壳与共享 UI 原语（`web/js/v2/`）
按 `06_final_design.md §2.5 & §3` 搭建零构建原生 ESM 骨架：
- `web/js/v2/runtime/store.js`：顺序应用 WS patch、维护每段单调版本号 `sectionVersions`、严格绑定 `SessionScope(roomId, seat, sessionEpoch)`（切房/切席/回滚同步全清并递增 epoch）。
- `web/js/v2/runtime/scheduler.js`：每消费者独立 `lastRenderedVersions` + 尾沿刷新定时器（高速 `speed >= 4` 下 Tier 1 节流 100ms 且尾沿保底不丢帧；WS 消费与超时脱离 `rAF`）。
- `web/js/v2/runtime/commands.js`：`idle/pending/accepted/rejected/unknown` 命令状态机（断线转 `unknown` 绝不盲目重发）+ 预览请求 `draftRev + AbortController + 权威依赖段版本校验`。
- `web/js/v2/shell/workspace.js`：三正交状态轴 `{ domain, subtabByDomain, focus:{kind,id}, lens, history, drawer, rightCollapsed, viewport }` + 安全快捷键（`[`/`]` 历史后退前进、`\` 折叠右栏、`1-5` 调速、`Space` 暂停、`Esc` 逐层退栈；`isEditableTarget + isComposing` 双门控）。
- `web/js/v2/shell/hud.js`：48px 顶栏（4 枚后端直出 KPI + 统一双人时钟投票 + 简洁菜单，**彻底移除原 `🏛总署`/`🏦金融` 隐藏下拉框及 5 个原生 `<dialog>`**）+ 28px 按需 P0 危机丝带。
- `web/js/v2/shell/world_host.js`：单一常驻星图宿主（包装 `galaxy_v2_map.js`，同一有效会话内跨域切换零 `destroyMap()`，切房/切席严格销毁重建）。
- `web/js/v2/shell/outliner.js`：300–336px 右栏上下分区（上：P0/P1/P2 `timed_ops` 进度与公平退费取消；下：当前聚焦对象检查器；可收折为 44px P0 红菱形常驻轨）。
- `web/js/v2/shell/bottom_bar.js`：34px 底栏（`← →` 历史导航、巨企非线性 `WorkContext` 路径条 / 领主焦点快捷、教学与编年入口）。
- `web/js/v2/shell/tutorial_bridge.js`：兼容旧 `target_tab` 别名 + 稳定 `data-tutorial-target` 注册表。
- `web/js/v2/ui/{tooltip.js, explain_panel.js, primitives.js, keyed_table.js, viz.js}`：
  - 只读无焦点 220ms 单层 Tooltip + 可聚焦非模态因果解释面板（调用 `POST /api/v2/explain` 渲染后端可绘制因子条与纯导航修复按钮）；
  - 生态安全带仪表（仅在 `availability==='ok'` 时绘制）、24px 迷你折线图、键控表格更新器（编辑/排序/IME 期间稳住行序与焦点）；
  - 竣工仪式改非模态可关闭通知（不再 `showModal()` 锁死时钟）。
- 同步重写 `web/js/v2_client.js` 大厅视觉（保持开局/加房/教学入口 100% 可用，提升双阵营开局大厅质感！）并接入新 `v2/` 壳。

### 交付 4：领主端首个完整垂直切片（`territory`）+ 其余域零断档适配器
1. 实现 `web/js/v2/lord/territory.js`：
   - 无缝承接常驻 `WorldHost` 星图（5 互斥主图层：`势力/治理/跳数税衰/战区封锁/资源商路`）与右侧星系/星球上下文检查器；
   - 实现统一对象地址 `planet/:id` 的 **5 透镜工作区**（`orbit 轨道` · `surface 3D地貌[集成 planet_view]` · `district 区划基建` · `economy 11行业企业` · `rule 治理分封/总督留存滑块/矿权`）+ 可排序键控行星总表；
   - 完整打通闭环：**`直辖超限 P1 告警 → 星图定位 → 统一 planet/:id 治理透镜 → 分封贵族或委派总督 → 因果解释刷新`**，新代码静态内联 `style="..."` 为 **0**！
2. 实现 `web/js/v2/legacy/lord_adapter.js` 与 `web/js/v2/legacy/corp_adapter.js`：将尚未在 Phase B/C 重写的其余 5 个领主域与 6 个巨企域平滑挂入新壳（含把原 `贵族名册`/`证券大厅`/`国家银行`/`人口拆解` 路由进对应域视图），保证单一事件委托所有者与对称 `dispose()`，**Phase A 结束时领主与巨企全部既有玩法 100% 正常可用**。

### 交付 5：输出你的定制美术生图需求单（`docs/design/ui_refactor/art_requests.json`）
请检查 `web/assets/` 现有 24 张底图，针对重构后的领主与巨企视觉体系（如新版双席位大厅主视觉、领主 `社科思潮`/`列强外交` 眉带与场景插画、巨企 `舰船设计院`/`合约谈判`/`财报交易所` 场景图、或高质感空态/徽记背景），写出 `docs/design/ui_refactor/art_requests.json`（6–10 张最提气质的高价值图）：
```json
{
  "art_direction_notes": "总体暗色低饱和美术规范...",
  "assets": [
    {
      "id": "v2_lobby_hero",
      "target_path": "web/assets/v2/lobby_hero.jpg",
      "usage": "V2 双席位大厅顶部主视觉",
      "aspect_ratio": "21:9",
      "target_bg_hex": "#0b0d16",
      "prompt": "Detailed English image-generation prompt (no text, no letters, no UI widgets, dark cinematic lighting matching #0b0d16 edges)..."
    }
  ]
}
```
*(你只管定最高审美的提示词与目标路径，Phase A 完成后我会立刻用 Nano Banana 批量生图验收落盘到 `web/assets/v2/`，供你在 Phase B/C 直接挂进界面！)*

---

## Phase A 结束前你必须亲自跑通的自检门禁
1. `find web/js -name '*.js' -print0 | xargs -0 -n1 node --check`（零错误）
2. `rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"`（0 匹配）
3. `CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli`（0 警告 0 错误）
4. `CARGO_TARGET_DIR="$(pwd)/target" cargo test --release -p sc-core -p sc-server -p sc-cli`（全绿，含新增 `hud_pulse`/`history_series`/隐私隔离单测）
5. `./target/release/sc-cli mod-check`（`MOD-CHECK OK`）
6. 在最后输出一份清晰报告：改了哪些文件、跑了哪些验证、哪些指标通过、还有什么留到 Phase B。
