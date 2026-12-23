# StarCompany

基于 **Rust 基底 + Lua 5.4 高频热重载脚本 + SQLite + 原生 HTML/CSS/JS（同时支持 Tauri 2 桌面端与 Web 网页端）** 构建的星际公司策略模拟底座。

## 核心设计特点

1. **《群星》4.6.1 基础层兼容**
   - `data/` 目录内置结构化 JSON 规则（资源、星球类别、10 类岗位、建筑、舰船、星系与 Defines 常量），保留 `stellaris_id` 与原版 `source` 映射；`sc-data` 预留只读探测外部 `assets.sqlite` 快照的接口。
   - `sc-core` 采用千分位定点数 `Milli(i64)` 执行月结经济，彻底杜绝浮点误差。
2. **重构后的项目制研发（Enterprise R&D）**
   - 摒弃原版抽卡科技，改以公司课题制立项（`data/rd_projects.json`）：按课题分配 1~3 支并行研发团队，按月消耗贸易信用与消费品预算，多团队并行效率曲线由 `scripts/rules/economy.lua` 动态控制。
3. **传统确定性游戏 AI（无 LLM）**
   - 采用「Rust 合法候选动作枚举 + Lua `ai_weight` 效用评分（`scripts/ai/utility_ai.lua`）」两阶段架构，支持 4 种经营性格档案（`balanced` / `industrial` / `rd_rush` / `security_first`），所有候选动作得分拆解实时可视化并写入 SQLite。
4. **飞船公司系统与世界观解耦（M1）**
   - **世界包解耦**（`data/world_packs.json` + `scripts/rules/world_pack.lua`）：内置「边境商路纪元 (`frontier_trade`)」与「铁幕军备纪元 (`iron_bastion`)」，可在开局或局内切换；不同世界包独立控制资源稀缺度、订单类型权重、军工溢价以及飞船验收门槛（如铁幕纪元强制要求货船加厚装甲，倒逼工程权衡）。
   - **硬工程约束的模块化飞船设计**（`crates/sc-core/src/ship_design.rs` + `data/ship_parts.json`）：按槽位区域（`stern` 尾部推进、`exterior` 外壁散热/装甲、`internal` 内部反应堆/货舱/燃料/航电、`hardpoint` 武器挂点）与邻接拓扑校验，强制平衡发电/功耗、产热/外壁散热、结构承重、满载加速度与齐奥尔科夫斯基 Delta-v 航程，拦住“面板好看但跑不起来”的船，支持蓝图保存/复用与原型试航熟化。
   - **四层工业经济与工艺差异化**（`data/manufacturing.json` + `crates/sc-core/src/ship_company.rs`）：以群星基础资源为 L0 底座，经 L1 工业品（复合材料/超导组件/装甲板）→ L2 工艺差异化零部件（标准/廉价铸造/轻量化精密/军规重甲/低温超导 5 种工艺配方）→ L3 多阶段船坞造船（`备料排产 → 龙骨总装 → 动力热控集成 → 试航验收`）；交付结算获得贸易信用、工程研发点与派系声望，并支持工艺专利登记与月度授权费。
   - **纯 NPC 无头 10 年经济仿真**：`scripts/ai/npc_companies.lua` 驱动 3 家不同经营策略的 NPC 船厂（薄利走量 / 军工重装 / 研发专利授权）参与区域市场出清；支持一键运行 120 个月无头压测（`sim.headless_benchmark`），验证物价有界稳定与策略分化。详见 [docs/SHIP_COMPANY_DESIGN.md](docs/SHIP_COMPANY_DESIGN.md)。
5. **Lua 沙盒与热重载**
   - `sc-script` 使用 `mlua` 静态内嵌 Lua 5.4，禁用 `os`/`io`/`debug` 并限制单次指令预算；Rust ↔ Lua 保持按月/订单/事件粗粒度交互（不逐帧逐零件跨语言调用）；修改 `scripts/*.lua` 后点击界面「热重载 Lua」即可原子生效，语法错误自动回滚保留旧 VM。
6. **双端共用前端与单一应用服务**
   - `web/` 为零构建原生 HTML/CSS/ES Modules，通过 `web/js/transport.js` 自动识别 Tauri 2 IPC 或 Web HTTP，共享同一套 `sc-app` RPC 服务。

## 快速运行

### 1. 运行单元测试、集成测试与 10 年无头压测
```bash
cargo test --workspace -- --nocapture
```

### 2. 启动网页端控制台
```bash
cargo run -p sc-server -- --port 8765
# 浏览器打开 http://127.0.0.1:8765/
```

### 3. 运行 Tauri 2 桌面端（需本机安装 Tauri 2 系统依赖与 `tauri-cli`）
```bash
cd src-tauri
cargo tauri dev
```
