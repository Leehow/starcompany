# StarCompany V2 UI 重构 — Phase B 执行指令（巨企 6 域全量工业闭环 + 共享舰船工作室 + 领主财政与军务）

你现在作为 StarCompany UI 重构的**审美与实现主责工程师**，继续在 Phase A 已落地代码的基础上完成 **Phase B（对应 `06_final_design.md` 的 Phase 2）**。

## 必读上下文与硬约束

1. **权威蓝图**：先阅读 `docs/design/ui_refactor/tri-party/06_final_design.md`（§2.3–§2.5、§3、§4.2 Phase 2）、`docs/design/ui_refactor/codex_phase_a_report.md`、`docs/design/ui_refactor/art_requests.json` 与 `AGENTS.md`。
2. **严守仓库工程纪律**：
   - 绝对不要运行 `git checkout` / `git reset` / `git clean` 破坏已有工作树改动，也不要执行 `git commit` 或 `git push`。
   - Rust 编译/测试一律复用 `CARGO_TARGET_DIR="$(pwd)/target"`，严禁 `cargo clean`。
   - `crates/sc-core/src/v2/` 严禁 `HashMap`/`HashSet` 与新增 `f32`/`f64`。
   - **零前端玩法数学**：所有数值预演、报价、因果因子、安全带、税率与改装差量一律来自后端 `SeatView` / `.preview` / `order.quote` / `explain`，前端只做纯坐标映射与展示；`availability != "ok"` 时直接隐藏图形，绝不伪造零值或前端外推。
   - **无构建零依赖原生 ESM + CSS `@layer`**：严禁引入 Vite/Webpack/React/npm 构建链；所有新样式落在 `web/css/v2/` 对应 `@layer` 内，严禁在新建/迁移模块中使用静态内联 `style="..."`（仅允许动态进度条宽度、SVG 坐标、CSS 自定义属性 `--*`）与业务 `dialog.showModal()`。
   - **100% 原创设定文案**：玩家可见文本严禁出现外部游戏名或开发内部术语。
   - **所有美术图强制 `decoding="sync"`**。

## 已落盘的 8 张定制原画资产（可直接接入，已按 `art_requests.json` 精准裁切并四边羽化融入对应底色）

- `web/assets/v2/lobby_hero.jpg` (`1680x720`, `21:9`, `#0b0d16`) -> 双席位大厅横幅 (`web/js/v2/shell/lobby.js`)
- `web/assets/v2/lord_investiture.jpg` (`1600x900`, `16:9`, `#1b152a`) -> 领主行星治理透镜分封/委派诏令区 (`web/js/v2/lord/territory.js`)
- `web/assets/v2/corp_design_studio.jpg` (`1680x720`, `21:9`, `#081018`) -> 舰船设计院选型与蓝图空态 (`web/js/v2/shared/ship_studio_shell.js`，绝不干扰甲板画布)
- `web/assets/v2/corp_contracts.jpg` (`1600x900`, `16:9`, `#0e1824`) -> 巨企合约谈判/军购招标与路演场景 (`web/js/v2/corp/contracts.js`)
- `web/assets/v2/corp_exchange.jpg` (`1680x720`, `21:9`, `#0e1824`) -> 巨企财报与共享证券大厅眉带 (`web/js/v2/corp/finance.js` / `web/js/v2/shared/finance_hall.js`)
- `web/assets/v2/corp_delivery.jpg` (`1600x900`, `16:9`, `#081018`) -> 非模态竣工交付通知卡片与编年回看 (`web/js/v2/corp/production.js` / shell 非模态浮层)
- *(另 2 张 `web/assets/v2/lord_doctrine.jpg` 与 `web/assets/v2/lord_diplomacy.jpg` 也已落盘，留待 Phase C 迁移对应领主域时接入，或按需预先挂接眉带样式。)*

## Phase B 核心交付范围

### 1. 美术接入与视觉精致化
- 将上述 6 张本阶段对应的 `web/assets/v2/*.jpg` 以 `decoding="sync"` 优雅接入对应页面，严格保留左侧文字阅读暗区与高对比度（正文 `>=4.5:1`，控件边界 `>=3:1`），无生硬矩形边框。

### 2. 共享舰船设计工作室 `ShipStudioShell` + 4 独立异构引擎（`web/js/v2/shared/`）
按 `06_final_design.md` §1(M2) 与 §2.4/§2.5 实现，**每个引擎 `<600` 行，禁止跨模型自动迁移草稿**：
- `web/js/v2/shared/ship_studio_shell.js`（薄壳 `<300` 行）：
  - 进入工作室自动把右侧 Outliner 收折为 44px P0 态势轨；
  - 响应式布局：`<1600px` 严格双栏（中画布 + 右侧可切换「部件库 ⇄ 遥测」单栏），`>=1600px` 展开三栏；
  - 按蓝图/舰船的显式 `modelKind` 分发到对应引擎；
  - 提供直接动作入口：`向领主路演`、`打开右侧滑出 JIT 核价抽屉（不跳页、不丢编辑上下文）`。
- `web/js/v2/shared/ship_multideck_engine.js`：对接 `/api/v2/ship_deck.preview`（1–4 层 6/18/36/60 格），当前甲板实体化 + 非截获点击的幽灵外层轮廓（`pointer-events: none`）+ 深核格直达；静态骨架/模块/选中/预览四 `<g>` 分层，编辑态位于 `morphHtml` 边界外，叠加 `AbortController` 与 `(sessionEpoch, entityId, draftRev)` 乱序防护。
- `web/js/v2/shared/ship_macroblock_engine.js`：对接 `/api/v2/ship_layout.preview`（6/9/12/16 宏格兼容模式），严格独立草稿态。
- `web/js/v2/shared/ship_cutaway_inspector.js`：对接 `/api/v2/ship_refit.preview`（现役单舰战损/跳帮/舰城/换装改装），状态严格隔离于 `(roomId, seat, sessionEpoch)`（彻底根除旧 `ship_cutaway_tabs_ui.js` 按 `role` 全局串态问题）。
- `web/js/v2/shared/ship_legacy_viewer.js`：旧 `bpDraft` 槽位蓝图只读兼容展示，绝不强行自动迁移。

### 3. 巨企 6 域全量工业闭环（`web/js/v2/corp/`）+ 非线性任务路径 + 右侧滑出 JIT 核价抽屉
全面替代 `web/js/v2/legacy/corp_adapter.js` 中旧渲染路径，所有 6 域进入新设计体系：
- `web/js/v2/corp/starmap.js`：与领主共用唯一常驻 `WorldHost` 星图锚点（矿脉分布、矿权拍卖、自采矿区、自营商船队航线，切域 0 次地图重建）。
- `web/js/v2/corp/engineering.js`：① 七大领域专注与 FoM（预算占比条 + 后端下发 `Gen.2–Gen.6` 天花板刻度 + 民间创新气候）；② 物理探针与台架试车（Q30 拟合曲线、试车台与 Duane 可靠性曲线、单兵战甲研造）；③ 专利交易所与 10 部件商（15%–45% 参股共生面板 + 断供告警）。
- `web/js/v2/corp/production.js`：顶部嵌入紧凑 `corp_v2_scene.js` 实景干船坞视窗（点击在建泊位直接聚焦至右侧检查器，零重复入口）+ ① 三级总装船坞泳道（JIT 锁料 PO `收/途/待` 进度与封存/复工）；② 七大组件车间泳道（专精/柔性/OEM 模式与 FIFO 排期）；③ 竣工交付时弹出可关闭/可回看的**非模态交付卡片**（使用 `corp_delivery.jpg`，严禁 `showModal()`）。
- `web/js/v2/corp/contracts.js`（配 `corp_contracts.jpg`）：① 领主军购招标 RFQ 与 3 轮路演议价、62% 原型海试；② 远洋行商、勘探与地方竞品船厂；③ 在役舰队 SLA 与改装大修（SLA 净毛利键控表、MEL 维保折损、非龙骨轮改 vs 干坞大改差量报价 → 一键跳 `ShipStudioShell/RefitEditor`）。
- `web/js/v2/corp/finance.js`（配 `corp_exchange.jpg`）：① 穿透损益与 `c_safe` 护栏（近 8 期损益 + 24px 迷你折线图、`c_safe` 生态仪表、应付分红/托管、经营信条）；② 嵌入共享 `finance_hall.js`（银行、证券、帝国宪章）；③ 国内实业并购、舰城与共享 `market_prices.js`。
- `web/js/v2/corp/jit_drawer.js`：**右侧滑出 JIT 核价抽屉**（`drawer === 'jit_quote'`），支持在 `ship_studio` / `contracts` / `production` 原地唤出而不丢设计院上下文；调用 `POST /api/v2/order.quote` 获取绑定 `quote_hash` 的权威报价；只要 `day` / `lua_revision` / `markets` / `corp` 版本任一变化即立刻标过期、置灰提交按钮并提示刷新报价；提交 `StartShipBuild { expected_quote_hash }` 并优雅处理服务端 `QuoteStale` 拒单，零静默重发。
- **底部 34px 非线性 `WorkContext` 路径栏**（`web/js/v2/shell/bottom_bar.js`）：`部件 → 试车 → 蓝图 → 路演/报价 → 备料 → 排产 → 交付 → 维保`，由 `WorkContext = { componentId?, blueprintId?, orderId?, shipId?, opId? }` 驱动，支持从 RFQ 或老船大修任意节点反向切入，相邻阶段切换 `<= 1` 次点击。

### 4. 共享市场与金融组件 + 领主 `finance` 与 `warroom` 域迁移
- `web/js/v2/shared/market_prices.js`：14 宗星区商品共享行情表（分类分组 + 图标 + 基于 `history_series` 的 12 期 24px 迷你折线图，使用 `keyed_table.js` 零抖动更新）。
- `web/js/v2/shared/finance_hall.js`：共享国家银行、证券大厅（`AcceptOffer` 绑定 `quote` 与 `fiscal`/`day` 过期防护）与巨企宪章视图，彻底替代 Phase A 过渡用的 `web/js/v2/legacy/finance.js`。
- `web/js/v2/lord/finance.js`：① 国库收支与税关（SFC 现金流分栏条、人头税、11 行业税率、关税）；② 人口民生拆解（原人口弹窗内容）；③ 共享 `finance_hall.js`；④ 共享 `market_prices.js`。
- `web/js/v2/lord/warroom.js`：① 皇家舰队与和平 7 模式（编队、4 局势预设）；② 单舰剖面与改装（复用共享 `ShipStudioShell/RefitEditor`）；③ 陆军、跳帮与单兵战甲；④ 军购招标 RFQ、3 轮路演议价与蓝图库。
- 更新 `web/js/v2/shell/command_shell.js` 路由：巨企全部 6 域走新模块（可清理或架空 `legacy/corp_adapter.js`），领主 `territory` / `warroom` / `finance` 走新模块（仅 `court` / `doctrine` / `diplomacy` 留给 Phase C）。

### 5. 后端 `POST /api/v2/explain` 覆盖补齐（必要且最小改动）
- 在 `crates/sc-core/src/v2/projection/hud.rs` 中补全巨企端核心指标/实体（`c_safe`、`dock_load`、`opportunities`、`sla_margin`、`fom_ceiling`、`jit_quote` 等）与领主 `finance` / `warroom` 对应因果解释因子与 `ViewGaugeSpec`，严格遵守席位隐私隔离与纯整数确定性（无 `HashMap`/`HashSet`，无新增浮点）。确保 `sc-cli` 若引用新增枚举/结构保持同步编译无警告。

## 强制自检门禁（全部跑通并如实写入报告）

1. **逐文件 JS 语法检查**：`find web/js -name '*.js' -print0 | xargs -0 -n1 node --check`（必须全部通过，禁止直接 `node --check web/js/*.js`）
2. **全部新/改模块 ESM 导入冒烟**：用 Node 动态导入所有 `web/js/v2/**/*.js`（含所有 `shared/`、`corp/`、`lord/`、`shell/`、`ui/`、`runtime/`）确认零解析/循环引用错误。
3. **行为与回放自动化测试（Node 测试脚本）**：
   - 预览乱序（旧 `draftRev` / 旧 `sessionEpoch` 晚到回包）拒收率 100%；
   - JIT 核价抽屉在 `markets`/`day`/`lua_revision`/`corp` 变动后立刻标过期并禁用提交；`AcceptOffer` 在 `fiscal`/`day` 变动后标过期；
   - 断线 `unknown` 态零盲目重发；
   - `ShipStudioShell` 4 种 `modelKind` 路由互不串草稿、`<1600px` 双栏切换与 `>=1600px` 三栏状态正确；
   - 键控表编辑/排序与中文 IME `compositionstart/end` 下无焦点丢失与滚动复位；
   - 双席位连续 100 次跨域切换地图重建次数 = 0；
   - 新建/迁移模块静态内联 `style="..."` = 0，业务 `showModal()` = 0；统计相对重构前 V2 静态内联样式削减比例（目标 `>= 70%`）。
4. **Rust 静态架构与完整编译测试**：
   - `rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"` -> 0 匹配
   - `CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli` -> 0 警告、0 错误
   - `CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace` -> 100% 通过
   - `./target/release/sc-cli mod-check` -> `MOD-CHECK OK`
   - 若修改了 Rust 投影代码，增跑 `RAYON_NUM_THREADS=5 CARGO_TARGET_DIR="$(pwd)/target" cargo test --release -p sc-core p0_gate_60_month_continuous_vs_30_month_reload_fresh_vm_is_bit_identical -- --nocapture` 确认零性能退步与位精确一致。

## 输出要求
完成后将简明、实事求是的中文实施报告输出为最终响应（会被落盘到 `docs/design/ui_refactor/codex_phase_b_report.md`），包含：
1. 本阶段实际交付的模块、接入的 6 张美术图位置与关键视觉/架构决策；
2. 全部自检门禁实测数字与结果（含 V2 内联样式削减实测值）；
3. 尚未闭环的缺口或风险（以及留给 Phase C 的确切清理清单），绝不粉饰。
