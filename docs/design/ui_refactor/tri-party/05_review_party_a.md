# Stage 5 盲对抗红队评审（Party A · 独立自审）

> **盲隔离声明**：本红队评审在阅读 Codex `05_review_codex.md` 之前独立完成，严格对照 `00_context_pack.md`、`02_evidence_pack.md` 与仓库实测源码（`projection.rs`、`v2_client.js`、`dom_morph.js`、`ship_multideck_designer_ui.js`、`ship_cutaway_tabs_ui.js`、`corp_lego_ui.js`）逐条攻击 `04_merged_design_v1.md`。

---

## 1. 总体结论

**`REVISE_BEFORE_IMPLEMENT`**

`04_merged_design_v1.md` 在空间常驻、三正交状态轴、功能/感知分离与文献锚定上方向正确，但存在 **3 个直接导致落地翻车的 `BLOCKER` 级硬伤**（`ui_ext` 整段日跳重传放大、`1280×720` 顶栏物理像素溢出、把三套异构后端端点的造船 UI 强塞进单一 `ship_workspace.js`）以及 **4 个 `MAJOR` 级工程盲区**，必须在进入代码实现前逐条修正。

---

## 2. 分级缺陷清单

### BLOCKER-A1：`ui_ext["decision_v1"]` 混装高频日变动与低频历史曲线，直接打爆 `100×` 带宽与序列化开销
- **靶点章节**：`04_merged_design_v1.md §3.4`
- **源码与失效轨迹**：
  1. `crates/sc-core/src/v2/projection.rs:6384` 中 `diff_seat_views` 对 `ui_ext` 是**整张 `BTreeMap` 粗粒度比对**（`if prev.ui_ext != next.ui_ext { dirty.push("ui_ext".to_string()); }`）。
  2. `v1` 方案把**每日都会变动的 `hud_summary`（日现金流/兵员）、`alerts`（到期天数）** 与 **月末才变的 12 期 `series` 数组 + 全量 `metrics` 因果拆解**全部塞进 `ui_ext["decision_v1"]`。
  3. 实跑后果：在 `100×` 倍速下，只要任意一天国库/告警变了 1 个数字，后端每天都会把整张 `ui_ext`（含所有 14 种商品 × 12 期历史数组与数十条因果因子 JSON）全量序列化并通过 WebSocket 广播，严重拖垮服务端投影、WS 带宽和前端 JSON parse，直接违背 `§3.4` 自己声称的“日跳不重传历史数组”！
- **精确修复**：
  1. **物理拆段**：在 `SeatView` 上增加两个独立的轻量 `#[serde(default)]` 顶层投影段（或让 `diff_seat_views` 支持 `ui_ext` 子键差分），把高频段（`hud_pulse`：4 KPI 数值 + `alerts` 精简清单，`< 1.5KB`）与低频月末段（`history_series`：仅 `day % 30 == 0` 更新的 12 期微图数组）彻底拆开！
  2. **按需拉取因果拆解（Lazy Explain）**：不要把几十个实体/指标的 `factors` 塞进每个日跳推送的 `SeatView`！改为新增轻量只读端点 `POST /api/v2/explain`（或仅在 `metrics` 中保留顶栏 4 KPI 的 4 项拆解，实体级因果明细在用户悬停 220ms 时按需请求 `POST /api/v2/explain { room_id, token, kind, id }` 并按 `day` 做短缓存）。这样普通日跳 WS 增量接近 0 字节！

### BLOCKER-A2：`1280×720` 下 48px 单行顶栏物理像素算爆，双人联机必换行或横向溢出
- **靶点章节**：`04_merged_design_v1.md §2.1, §2.3, §2.4`
- **像素算账与失效轨迹**：
  - 按 `v1` 方案在 `1280px` 宽度下排单行顶栏：
    - 席位徽记 + 国号/司名 + 在线状态徽章 ≈ `185px`
    - 4 枚组块 KPI（带标题 + 数值 + 增幅 + `24px` Sparkline/生态条）≈ `4 × 138px = 552px`
    - 常驻 P0 危机条（如 `⚠ 虫潮入侵·2处`）≈ `155px`
    - 时钟区（日期 `2245.06.14` + 暂停/就绪按钮 + 双人投票徽点 + 速度不一致提示 + 5 档倍速 `1× 2× 5× 20× 100×` + `+1日 +1月`）≈ `410px`
    - 右侧按钮（切席 + 菜单）≈ `145px`
    - 合计：`185 + 552 + 155 + 410 + 145 = 1,447px > 1,280px`（超宽 **`+167px`**，必然在 1280px / 1366px 笔记本上挤爆或截断时钟！）。
- **精确修复**：
  1. **顶栏瘦身与断档策略**：
     - P0 危机条**不再塞在 48px 单行顶栏中间**，而是改为仅在 `P0 > 0` 时出现在主舞台正上方边缘的 **28px 纤薄红底告警丝带（P0 Crisis Ribbon，不挤占顶栏宽，右栏收折 44px 时也在右栏顶格同步亮红菱形）**；
     - 顶栏 4 枚 KPI 在 `< 1520px` 时自动隐藏行内 24px Sparkline（保留 `主值 + 涨跌箭头/细进度下划线`，每枚压到 `104px`，4 枚共 `416px`），`>= 1520px` 展开行内 Sparkline；
     - 时钟倍速条在 `< 1440px` 合并 `+1日/+1月` 进暂停态悬浮/紧邻单步按钮，双人倍速不一致提示移入时钟悬浮气泡而非横塞胶囊；
     - 核实 `1280px` 新总宽：`160 + 416 + 310 + 120 + 间隔 48 = 1,054px <= 1,280px`（富裕 `226px` 绝不溢出！）。

### BLOCKER-A3：`shared/ship_workspace.js` 未区分后端 3 套异构造船/改装契约，强合必成 3,500 行新巨石
- **靶点章节**：`04_merged_design_v1.md §2.4, §2.5`
- **源码与失效轨迹**：
  - 核查仓库源码发现现有三个模块背后是 **3 套完全不同的 Rust 预览端点与数据模型**：
    1. `ship_multideck_designer_ui.js`（762 行）→ `/api/v2/ship_deck.preview` + `DesignMultiDeckBlueprint`（1–4 层 `6/18/36/60` 格立体甲板）；
    2. `corp_lego_ui.js`（1,550 行）→ `/api/v2/ship_layout.preview` + `DesignMacroBlockBlueprint`（`6/9/12/16` 格宏块毛坯×内装）；
    3. `ship_cutaway_tabs_ui.js`（1,772 行）→ `/api/v2/ship_refit.preview` + `RefitShipInteriorFitOut`（现役单舰 4 标签：战损/跳帮/舰城/换装）。
  - `v1` 把三者笼统合写为一个 `shared/ship_workspace.js`，既未说明巨企设计新船时“立体多甲板”和“宏块毛坯”的真实关系（目前 `corp_lego_ui.js` 内部导入 `createMultiDeckDesigner` 并用切换标签共存），也没说明领主与巨企在现役单舰改装时的权限差异。直接开写会造出一个比原来更难维护的超级文件。
- **精确修复**：
  - 改为 **薄壳 + 三个独立子引擎** 的组合架构（每个文件 `< 600` 行）：
    - `shared/ship_studio_shell.js`（250 行）：只管全舞台布局（左资产列表 + 中间画布挂载 + 右侧统一遥测/生态安全带 + 底部 CTA 唤出 JIT 抽屉/路演）；
    - `shared/ship_multideck_engine.js`（承接 `/api/v2/ship_deck.preview`，主推多甲板 1–4 层设计，复用 `ship_deck_svg.js`）；
    - `shared/ship_macroblock_engine.js`（承接 `/api/v2/ship_layout.preview`，作为经典宏块/旧蓝图编辑兼容模式，按需懒加载）；
    - `shared/ship_cutaway_inspector.js`（承接 `/api/v2/ship_refit.preview`，统一服务领主与巨企的现役单舰战损/跳帮/舰城/进港换装，按 `seat` 严格过滤可见成本与操作按钮）。

### MAJOR-A4：`@layer legacy` 实操暗坑——`web/index.html` 中直接 `<link>` 引入的旧 CSS 不在任何 `@layer` 内
- **靶点章节**：`04_merged_design_v1.md §2.5`
- **失效轨迹**：当前 `web/index.html` 用 7 个 `<link rel="stylesheet" href="css/...">` 加载旧样式；浏览器中 `<link>` 本身不支持 `layer` 属性（原生只支持 CSS 内的 `@import url(...) layer(legacy);`）。若按常规继续写 `<link>`，所有未分层的旧 CSS（93KB `imperial.css`）在 CSS Cascade Level 5 中优先级**高于全部 `@layer`**，新设计的 `tokens/primitives` 会被旧规则全面碾压！
- **精确修复**：在 `web/index.html` 改为只 `<link>` **单一入口表 `web/css/entry_v2.css`**，由 `entry_v2.css` 第一行声明 `@layer legacy, reset, tokens, themes, base, primitives, layout, domains, states;`，再用 `@import url("./imperial.css") layer(legacy);` 等语句将所有旧表装进最低层 `legacy`，同时给 `legacy` 阶段做好单文件校验（HTTP/1.1 本地环回无阻塞，且彻底根除 `!important` 战争）。

### MAJOR-A5：巨企与领主的新手引导（`lord_tutorial.js` / `corp_tutorial.js`）在新壳迁移期会全面断链
- **靶点章节**：`04_merged_design_v1.md §2.1–2.4`（完全遗漏教程定位契约！）
- **失效轨迹**：现有 `lord_tutorial.js` / `corp_tutorial.js` 与 `SeatView.lord_tutorial.steps[].target_tab` 硬编码绑定了旧标签 ID（如 `'map'`, `'planets'`, `'court'`, `'charter'`, `'rd_design'`）和旧 DOM 选择器。改为新 6 域路由（`'territory'`, `'court'`, `'doctrine'`, `'warroom'`, `'diplomacy'`, `'finance'`）且右栏可收折后，引导高亮框会指空、点击“带我去”失效，甚至 `ViewLordTutorial.target_tab` 后端返回值与前端路由名失配！
- **精确修复**：
  1. 在 `shell/workspace.js` 建立权威**语义目标注册表（`data-guide-target="survey_system|open_planet_rule|issue_rfq|set_rd_focus|open_jit_quote"`）**与旧 `target_tab` 别名映射表（兼容 Rust `ViewLordTutorial.target_tab` 零破坏）；
  2. 新手引导气泡挂在 `--z-tip` 层之上、自动在引导前先展开目标域/透镜并等待 `rAF` 定位，且按 Andersen CHI '12 `[703]` 仅在非常规复杂步骤展示 1 句行动指令 + 可选 `了解更多` 按钮。

### MAJOR-A6：巨企“双态常驻世界锚点（轨道船坞全景 ⇄ 星区商路图）”在 `corp_v2_scene.js` 上存在渲染语义重复
- **靶点章节**：`04_merged_design_v1.md §2.4`
- **失效轨迹**：当前 `corp_v2_scene.js`（328 行）仅是一个静态/轻动画干船坞场景组件；如果把它同时塞进 `[1] 总坞与商路` 当常驻锚点、又在 `[4] 产线与船坞` 里再展示三级船坞泊位，会造成玩家疑惑“看船坞进度到底该点 `[1]` 还是 `[4]`？”，违背单源入口原则。
- **精确修复**：明确职责分工——`[1] 星区商路` 的 `WorldHost` 锚点聚焦**星区矿脉/商队/拍卖实时星图**（与领主共享同一套地图引擎和空间心智！），而 `corp_v2_scene.js` 作为 **`[4] 产线与船坞` 顶部 180px 紧凑实时船坞可视化视窗**（点击实景船坞泊位直接选中对应在建工单到右侧检查器）。这样双席位都以“活着的星海”作为唯一 `WorldHost` 世界底图，巨企船坞实景又紧贴排产操作零重复！

### MAJOR-A7：全局键盘快捷键与 `v2_client.js` 既有快捷键、浏览器热键冲突风险
- **靶点章节**：`04_merged_design_v1.md §2.2`
- **失效轨迹**：`v1` 提出 `Alt+← / Alt+→` 做对象历史后退前进，但 macOS/浏览器默认将 `Alt+← / Alt+→` 或 `Cmd+[` 映射为浏览器历史页跳转，一按直接把玩家踢出游戏房间！同理单键 `O` 在输入表单或搜索框未严格拦截时会误折叠右栏。
- **精确修复**：统一快捷键表避开浏览器导航保留键——使用 `[` / `]` 做对象历史后退/前进，`\` 或 `Tab` 折叠右栏，`1–5` 调速、`Space` 暂停/继续、`Q/W/E/R/T/Y` 或 `F1–F6` 切 6 域、`Esc` 分级退栈（Tooltip → Drawer → Lens → Focus），并在 `workspace.js` 统一用 `isEditableTarget(ev.target)` + `ev.isComposing` 双重门控。

---

## 3. 过度设计与拼盘裁剪审计

1. **裁剪“固定对照对象 `pinned`”在 Phase 1–2 的全局复杂性**：`WorkspaceState.pinned` 若在所有 6 域都要求支持跨对象双列对比，会让每个域写两套布局。**建议**：`pinned` 仅在真正高价值对比场景（① 舰船蓝图/改装对比；② 列强外交双方对比）按局部功能实现，不要作为全框架强制全局抽象！
2. **裁剪“所有指标全量历史曲线”**：不需要为 14 种商品 × 全部星球都维护 12 期曲线；Phase 1 仅给 **顶栏 4 KPI + 14 宗星区均价 + 8 期公司损益** 提供 12 期/8 期紧凑曲线，控制后端内存与序列化体积。
3. **裁剪 `ui_ext` 全量下发因果因子**：改为“顶栏 4 KPI 随低频/按需投影 + 其余全部走按需 `POST /api/v2/explain`”，既省带宽又天然杜绝未访问实体的隐私面暴露。

---

## 4. 证据与实现盲区

- **盲区 1（`sc-cli` 与前端双端同步测试缺具体契约）**：`v1` 说 `sc-cli state` 复用 `ui_ext["decision_v1"].alerts`，但 `crates/sc-cli/src/render.rs` 目前只读 `SeatView` 强类型字段。若告警放在无类型 `ui_ext` JSON 中，Rust CLI 需重复反序列化且易漂移——**强烈建议将 `hud_summary` 和 `alerts` 做成 `SeatView` 上的强类型可选 `#[serde(default)]` Rust 结构体**，让 `sc-cli` 和 Web UI 共享编译期强类型契约！
- **盲区 2（遗留 V1 切换回归）**：当前 `v2_client.js` 有“返回经典单人版”按钮（`onReturnClassic`）。把 `web/index.html` 改为 V2-first 后，必须明确保留 `/legacy.html` 或按需开关，确保不静默破坏现有指向根 URL 的测试或用户习惯。
- **盲区 3（`node --check` 覆盖子目录）**：`AGENTS.md` 验证门禁写的是 `node --check web/js/*.js`（单层通配符！）。把新代码放进 `web/js/v2/runtime/*.js` 等多级子目录后，必须同步提醒更新检查命令为 `find web/js -name '*.js' -print0 | xargs -0 -n1 node --check` 并在 CI/验收脚本里覆盖全部子目录。

---

## 5. 最值得保护的核心设计（Top 3）

1. **`WorldHost` 永驻 + 三正交状态轴（`domain / focus / lens`）**：彻底治好星图销毁重建与“切页丢对象”的网页后台病。
2. **Kholmatova 功能模式共享 × 感知皮肤隔离 + `@layer legacy` 渐进迁移轨道**：既放大领主（暗紫鎏金）与巨企（冷钢电青）的气质反差，又保证双席位心智一致与零风险切片上线。
3. **`SeatStore` 顺序应用 + 脏段并集 + 键控大表 + 外部 Canvas/SVG 边界 + `draftRev/sessionEpoch` 异步防竞态**：从根上解决 `100×` 倍速卡顿、输入失焦、旧预览覆盖与席位串态问题。
