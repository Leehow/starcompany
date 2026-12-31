# StarCompany V2 UI — 真机 Chromium 巡检缺陷精准抛光指令

Host Agent 已启动本地 `sc-server` 并用真实 Chromium（`ego-browser`）在 `1440×900` 与 `1280×720` 下对大厅、领主 6 域、行星 5 透镜、巨企 6 域、舰船设计院、JIT 核价抽屉及 `sc-cli` 零刷新同步做了逐屏截屏审视。

整体框架、双主题配色、48px 顶栏零溢出、8 张原画质感和 CLI 零刷新同步表现都很稳，但真机截图暴露了 **7 项具体的视觉/CSS/交互细瑕**。请你作为审美与实现主责工程师一次性精准修复（只动相关前端 CSS/JS，尽量不改仿真逻辑，严禁引入静态内联样式、业务 `showModal()`、`!important` 滥用或破坏现有 33 项 Node / 483 项 Rust 测试）：

## 必修复的 7 项真机实拍缺陷

1. **【严重】领主军务 → 陆军与跳帮：先锋军 4 路线立绘展示区 CSS 布局缺失**
   - **实拍现象**：Phase C 删除旧 `vanguard_wargear.css` 导入后，`web/js/vanguard_wargear_ui.js` 渲染出的 `.vg-*` 区域在 `web/css/v2/equipment.css` 中缺少完整的卡片栅格与图片尺寸约束，导致 4 张高分辨率先锋路线立绘在页面里原始撑满并叠成巨大竖条。
   - **修复要求**：对比原 `web/css/vanguard_wargear.css`，在 `web/css/v2/equipment.css`（`@layer domains`）中完整补全 `.vg-*` 全部卡片栅格、立绘容器比例（`object-fit: cover`、合理高度上限）、37 战具卡槽、荣勋殿堂（Hall of Laureates）与皇帝亲征改造区样式，统一使用 `.sc-v2-root` 领主紫金暗色 Token，零 `!important`、零横向溢出。

2. **【严重】巨企教学浮窗遮挡 JIT 核价抽屉 + 工程研发首行被吸顶栏裁切 + 教学文案旧页签名 + 巨企开局落地页**
   - **实拍现象**：
     - (a) 打开右侧滑出 JIT 核价抽屉（`船坞核价`）时，右下角「总师指引 · 1/6」浮窗盖在核价抽屉上面，直接挡住材料清单和开工按钮；
     - (b) 在巨企 `工程研发 · 领域专注` 顶部，标题行 `研发专注 · 七大领域` 被上方吸顶的二级子页栏裁掉上半截；
     - (c) 「总师指引」文案仍写着旧版名称 `前往「研发蓝图 · 研发与专利」`，与新版 V2 的 `工程研发 · 领域专注` 不一致（请同步审计 `web/js/corp_tutorial.js` 与 `web/js/lord_tutorial.js` 中所有残留旧标签名并更新为现行 V2 导航名）；
     - (d) 首次进入巨企房间（`?v2room=...&role=corp`）时自动落在了 `工程研发` 而非 `星区商路`（请确保未主动点「定位」前，巨企初始默认停在 `starmap` 星区商路常驻星图，教学浮窗默认贴底左或可一键折叠，且当右侧抽屉 `jit_quote` / `explain_panel` / `chronicle` 打开时自动让位至左下角或收起，**绝不遮挡任何右侧抽屉或底部按钮**）。

3. **【高】星系档案右侧检查器键值行粘连无间距**
   - **实拍现象**：在领主右栏 `星系档案`（`galaxy_v2_map.js` 渲染）中，`恒星光谱G型黄矮星`、`首都航道距0 跳`、`直辖征税效率100%`、`星堡防御1200/1200` 键名与数值紧贴在一起零空隙（原 `imperial.css` 的 flex 两端对齐规则随旧表移除而丢失）。
   - **修复要求**：在 `web/css/v2/dossier.css` 中为星系/行星档案所有键值行恢复优雅的 `display: flex; justify-content: space-between; align-items: baseline; gap: 10px;` 及柔和标签色/等宽数值排版。

4. **【高】消除原始 `mCr` 单位与 `待月结 mCr` + 因果解释抽屉改为紧凑自适应高度**
   - **实拍现象**：
     - (a) 点击顶栏 `皇家国库 ?` 打开因果解释面板时，数值显示原始 `23400000 mCr`（顶栏是 `2.34万 Cr`），且解释抽屉纵向拉满整屏留下约 85% 空白黑框；
     - (b) 巨企 `财报实业` 的 `八期轨迹 · 月结` 在开局显示 `营业收入 待月结 mCr` / `毛利 待月结 mCr`，月结后显示 `毛利 -58900 mCr`（下方损益表显示 `-58.9 Cr`）。
   - **修复要求**：
     - 在 `web/js/v2/ui/explain_panel.js` 与 `web/js/v2/corp/finance.js` 中，将所有面向玩家的 `mCr` 统一按纯展示规则格式化为人类可读的 `Cr`（与顶栏/损益表一致，如 `2.34万 Cr` / `-58.9 Cr` / `0 Cr`），且无数据时仅显示 `待月结`、不拼接单位后缀；
     - 优化因果解释抽屉（`.explain-panel` / 对应右侧浮层）的视觉高度与留白，改为按内容自适应（`height: auto; max-height: calc(100vh - 110px)` 或紧凑卡片式抽屉），信息紧凑耐看，不出现大片空黑箱。

5. **【中】两张定制原画眉带构图优化**
   - **实拍现象**：
     - (a) `列强外交` 顶部 `lord_diplomacy.jpg` 眉带高度偏窄且 `object-position` 偏上，石桥上相对走来的两支使团在底边被轻微裁切；
     - (b) `行星治理与矿权` 透镜里的 `lord_investiture.jpg` 目前被排在卡片左半格与右侧文字硬拼成两截，不如其余 5 张整幅全宽底图自然。
   - **修复要求**：
     - 调整 `lord_diplomacy.jpg` 眉带的 `object-position`（如 `center 58%`）与适当高度，让椭圆轨道窗、行星、护航艇与石桥使团完整入画；
     - 让 `lord_investiture.jpg` 作为 `分封与委派` 眉带的整幅全宽渐变底图（左侧暗区叠放「分封与委派 · 天枢星港主星」元数据，右侧放「返回轨道」按钮，漆封青铜印章自然落在右中焦点区），风格与 `lord_doctrine.jpg` / `corp_contracts.jpg` 完全统一。

6. **【中】舰船设计院 `<1600px`「部件库 ⇄ 遥测」双栏切换显眼化**
   - **实拍现象**：在 `1440×900`（`<1600px`）进入 `立体甲板` 时，右侧面板展示部件编辑区，但切换至 `遥测` 的按钮不够显眼或容易被右上角 Toast 盖住。
   - **修复要求**：确认在 `<1600px` 时，`部件库` / `遥测` 分段切换钮固定在右侧工具栏最顶部清晰可见、一键切换无遮挡；Toast 堆栈位置合理避免挡住设计院右侧工具栏首行。

7. **【中】领主财政 `行业税率 · 基点` 紧凑化与 `?` 按钮视觉微调**
   - **实拍现象**：领主财政页 8–11 个行业税率卡片每张过高、纵向滚屏较长；标题旁的 `?` 按钮在 `h2` 旁略显单薄。
   - **修复要求**：将 `行业税率 · 基点` 卡片收紧为紧凑 3 列（窄屏 2 列）网格，单行或紧凑两行展示「行业名 + 输入框 + 核定」；让标题旁的 `.why` (`?`) 圆形/胶囊微按钮有清晰轻边框、悬停态与对齐基线。

## 强制自检门禁（改完后立即执行）
1. `find web/js -name '*.js' -print0 | xargs -0 -n1 node --check`（全部通过）
2. 运行所有无外部依赖的 Node QA 单测：`node tools/qa/v2_phase_c_unit.mjs && node tools/qa/v2_phase_b_unit.mjs && node tools/qa/v2_runtime_unit.mjs && node tools/qa/ui_hot_reload_unit.mjs && node tools/qa/planet_view_unit.mjs`（全部通过，继续保证 `static inline style = 0`, `modals = 0`, `adapters = 0`, `art = 8`）
3. 如触及 Rust 则跑 `CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli && CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace`。

完成后输出简明中文修改清单（落盘到 `docs/design/ui_refactor/codex_visual_polish_report.md`）。
