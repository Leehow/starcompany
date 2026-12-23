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
4. **Lua 沙盒与热重载**
   - `sc-script` 使用 `mlua` 静态内嵌 Lua 5.4，禁用 `os`/`io`/`debug` 并限制单次指令预算；修改 `scripts/*.lua` 后点击界面「热重载 Lua」即可原子生效，语法错误自动回滚保留旧 VM。
5. **双端共用前端与单一应用服务**
   - `web/` 为零构建原生 HTML/CSS/ES Modules，通过 `web/js/transport.js` 自动识别 Tauri 2 IPC 或 Web HTTP，共享同一套 `sc-app` RPC 服务。

## 快速运行

### 1. 运行单元测试与集成测试
```bash
cargo test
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
