# StarCompany V2 UI 重构 — Phase C 收口执行指令（领主剩余 3 域 + 双席位教学迁移 + 旧债清零）

你现在继续担任 StarCompany UI 重构的**审美与实现主责工程师**，在 Phase A 与 Phase B 的基础上完成 **Phase C（对应 `06_final_design.md` 的 Phase 3 全域收口）**。

## 必读上下文与硬约束

1. **权威蓝图**：遵守 `docs/design/ui_refactor/tri-party/06_final_design.md`（§2.3、§2.5、§3、§4.2 Phase 3）、`docs/design/ui_refactor/codex_phase_b_report.md`、`docs/design/ui_refactor/art_requests.json` 与 `AGENTS.md`。
2. **保护已有与同期改动**：
   - 严禁运行 `git checkout` / `git reset` / `git clean`，严禁 `git commit` / `git push`。
   - 完整保留并兼容同期的热重载改动（`crates/sc-server/src/dev_reload.rs`、`web/js/v2/runtime/hot_reload.js`、`web/js/v2/shell/ui_hot_entry.js`、`tools/qa/ui_hot_reload_unit.mjs`），确保热重载单测继续全部通过。
   - Rust 编译/测试一律复用 `CARGO_TARGET_DIR="$(pwd)/target"`，严禁 `cargo clean`。
3. **核心工程红线**：
   - `crates/sc-core/src/v2/` 严禁 `HashMap`/`HashSet` 与新增 `f32`/`f64`。
   - 零前端玩法数学；零构建原生 ESM；所有美术图 `decoding="sync"`；100% 原创设定文案（无外部游戏名）。
   - V2 静态内联 `style="..."` 清零（仅允许运行时必要的动态样式属性如进度条宽度、SVG 坐标、CSS 自定义属性 `--*`）；隐藏业务 `<dialog>` 与 `showModal()` 清零（仅极少数不可逆高危确认允许 `<dialog>` 且内部实时校验日期与目标有效性）。

## Phase C 核心交付范围

### 1. 领主剩余 3 大主域全量迁移至新设计体系（`web/js/v2/lord/`）
全面吸收原 `lord_ui.js` / `lord_institution_ui.js` / `lord_society_ui.js` / `noble_roll.js` / `parliament_rebellion_ui.js` / `regional_shipyards_ui.js` / `voyager_charter_ui.js` / `void_swarm_ui.js` / `ground_wild_ui.js` 等功能，确保 **100% 命令与玩法入口零丢失**，全部采用统一 `.sc-v2-root` Token、暗色四阶表面层次、`keyed_table.js` 键控更新与可交互因果解释面板：
- `web/js/v2/lord/court.js`（皇家朝廷）：
  - ① `内廷与议会`：王座内阁、1A 议会法案、党鞭与席位投票；
  - ② `封臣、贵族名册与审计`：完整吸收原贵族弹窗（含贵族肖像/头衔/封地/特质）、总督留存滑块、反腐审计、远洋行商皇状（`voyager`）；
  - ③ `叛乱监控与地方船厂`：叛乱风险监控与处置、地方船厂管理。
- `web/js/v2/lord/doctrine.js`（社科思潮，接入 **`web/assets/v2/lord_doctrine.jpg`**，`decoding="sync"`）：
  - ① `四层主体思想与政令`；
  - ② `社科院调研与试点`；
  - ③ `皇家商议厅与文明飞升`（保留独立大舞台可读性与信息密度，融入统一紫黑石材与古铜 Token）。
- `web/js/v2/lord/diplomacy.js`（列强外交，接入 **`web/assets/v2/lord_diplomacy.jpg`**，`decoding="sync"`）：
  - ① `多极列强矩阵`：主从双栏 + **局部双国对比** + `TradePact` 与条约操作；
  - ② `虫潮危机与残骸克制情报`：三幕态势与残骸解析克制；
  - ③ `深空野生势力`：四大野生势力态势与交互。
- 确保全部 **8 张定制原画**（`lobby_hero.jpg`、`lord_investiture.jpg`、`lord_doctrine.jpg`、`lord_diplomacy.jpg`、`corp_design_studio.jpg`、`corp_contracts.jpg`、`corp_exchange.jpg`、`corp_delivery.jpg`）全部在实际 V2 页面生效且均带 `decoding="sync"`。

### 2. 双席位新手引导迁移与健壮化（`lord_tutorial.js`、`corp_tutorial.js`、`tutorial_bridge.js`）
- 将双席位全部教学步骤绑定到稳定的 `data-tutorial-target` 注册表，并保留后端旧 `target_tab` 别名兼容映射；
- 聚焦高亮前自动路由至目标域/二级页、展开对应透镜或抽屉并等待目标节点挂载；
- 若目标因局势变化暂未出现，提供优雅的跳过、下一步与重播兜底，绝不卡死在缺失节点上；
- 用 Node DOM 回放测试验证领主与巨企完整教学步骤（含自动路由展开、跳过、重播）100% 通过。

### 3. 退场旧适配器、旧 CSS 债务与静态内联样式清零
- 在 `command_shell.js` 中彻底移除对 `web/js/v2/legacy/lord_adapter.js`、`web/js/v2/legacy/corp_adapter.js` 与 `web/js/v2/legacy/finance.js` 的引用，并删除这 3 个过渡适配器文件；
- 审计并精简 `web/css/entry_v2.css`：移除不再需要的 `@import ... layer(legacy)`（`imperial.css`、`corp_v2.css`、`lord_institution.css`、`vanguard_wargear.css` 等，仅把仍在使用的 3D 星球画布/贵族徽章等极少量规则干净迁入 `web/css/v2/` 对应层级），确保新 V2 样式表中无滥用 `!important` 覆盖链；
- 沿着 `web/js/v2_client.js` 可达模块依赖图全面清零剩余的 **514 处静态内联 `style="..."`**，达到 **0 处静态内联样式** 与 **0 处隐藏业务 `<dialog>` / `showModal()`**（仅限不可逆高危确认弹窗，且如使用必须实时校验日期与目标）；
- 核对重构前全量 `SeatCommand` 与双席位界面入口清单，确认 **100% 覆盖率，零遗漏功能**；
- 视需要在 `crates/sc-core/src/v2/projection/hud.rs` 补全 `court` / `doctrine` / `diplomacy` 关键指标的 `/api/v2/explain` 解释，并保持零 `HashMap`/`HashSet`、零新增浮点、严格席位隐私隔离。

## 强制自检门禁（全部实测并如实写入报告）

1. **JS 逐文件语法检查**：`find web/js -name '*.js' -print0 | xargs -0 -n1 node --check`（100% 通过）
2. **全部 V2 ESM 模块动态导入冒烟**：逐一动态导入 `web/js/v2/**/*.js` 及 `web/js/v2_client.js` 依赖图，零错误。
3. **全面 Node 自动化验收测试**（含保留运行的 `tools/qa/ui_hot_reload_unit.mjs`）：
   - 沿 `v2_client.js` 可达依赖图验证：静态内联 `style="..."` **= 0**，隐藏业务 `<dialog>` / `showModal()` **= 0**，`legacy/*_adapter.js` 残留引用 **= 0**；
   - 8 张 `web/assets/v2/*.jpg` 均在 V2 可达代码中被引用且使用 `decoding="sync"`；
   - 双席位全 6 域（共 12 域）路由切换、连续 100 次切域地图重建 **= 0**、回滚后正常重建、`SessionScope` 隔离零串态；
   - 领主 `court` / `doctrine` / `diplomacy` 关键命令 DOM 回放经 Rust 内核真实执行验证通过；
   - 双席位教学（自动路由、展开、跳过、重播）全步骤通过；
   - 两套主题实测对比度报告（正文 `>= 4.5:1`，控件/数据图形 `>= 3:1`）。
4. **Rust 静态架构与编译/测试门禁**：
   - `rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"` -> 0 匹配
   - `CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli` -> 0 警告、0 错误
   - `CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace` -> 100% 通过
   - `./target/release/sc-cli mod-check` -> `MOD-CHECK OK`
   - 若修改了 Rust 代码，运行 `RAYON_NUM_THREADS=5 CARGO_TARGET_DIR="$(pwd)/target" cargo test --release -p sc-core p0_gate_60_month_continuous_vs_30_month_reload_fresh_vm_is_bit_identical -- --nocapture` 验证位精确一致与低延迟。
   - *(注：100 年 / 400 年长程基准与真实浏览器/CLI 实机联机验收将在 Phase C 结束后由 Host Agent 在宿主机空载环境统一跑全，本阶段你无需在受限沙箱重复耗时长程基准。)*

## 输出要求
完成后将简明、实事求是的中文实施报告作为最终响应（落盘到 `docs/design/ui_refactor/codex_phase_c_report.md`），列出：
1. 本阶段交付的所有模块、8 张原画落位表与旧债清退清单；
2. 全部自动化门禁的实测结果（含 V2 可达图内联样式计数、命令覆盖率、教学步骤覆盖率、对比度数值）；
3. 任何尚未闭环的问题或需要宿主机浏览器/实机重点验收的观察点，严禁粉饰。
