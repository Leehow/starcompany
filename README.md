# StarCompany · 星海皇权 × 轨道垄断巨企

基于 **纯整数确定性多核 Rust 内核（`rayon`）+ Lua 5.4 热重载规则脚本 + SQLite 实时持久化 + 零构建原生 HTML/CSS/JS（支持 Web 与 Tauri 2 桌面端）+ 无头 CLI（`sc-cli`）** 构建的双人非对称星际大战略 × 硬核造船工业模拟引擎。

> **核心特色**：同一片确定性生成的螺旋星海，两套完全不同的沉浸式核心玩法——**太空领主**执掌疆域拓荒、行星国内产业、封臣/总督/议会政治与星海战争，**国家垄断公司**深耕统一六大领域专注度研发（客观 `FoM` 达标定代）、毛坯×内装解耦积木造船、62% 快速原型海试与 Duane 可靠性爬坡、7 大组件车间零囤货 JIT 排产，以及全生命周期双层在役 SLA 维保。支持 7 文明 × 7 巨企多层博弈 AI、深空噬星虫潮、双人实时 WebSocket 联机，以及无头 `sc-cli` 与浏览器零刷新实时协同操控。
>
> **新开发者 / AI Agent 接力必读总纲**：[`docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md`](docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md)（完整覆盖项目定位、设计理念、实现架构、全模块地图、四步同构演进 SOP 与百年压测门禁）。

---

## 一、V2.3 双人非对称模式核心玩法

### 1. 太空领主（Space Lord · 政治、国内产业与星海战争）
- **螺旋星海勘探与战争迷雾**：单星开局、深空探测器勘探、星系宣称、行星殖民建城与有界 Voronoi 疆域渲染。
- **硬核国内闭环企业经济与地方保护**：
  - 每颗运营星球孕育 **8 大行业独立行星企业**（矿业、电网、农产、采气、重工冶金、精密高科、轻工民生、奢华精品），基于真实产能、成本与库存自由竞争出清，所有交易通过 `DomesticCorpPool` / `DomesticFirm` 账本闭环核算（严格守恒 `I1–I4`）。
  - 领主可分行业调整税率与城市消费税、定向资助国内企业或国家垄断公司、修筑行星公共基建与**帝国星际奇观**，并制定单星地方保护政策（输入壁垒、本地配额、6 个月反恶意收购保护令）。
- **外交星际互开市场条约门 & 共享实时物价行情板**：
  - 开局默认纯国内产业闭环，仅在星图初接触其他文明并签署「互开市场条约（`open_market`）」后，才开启双边跨文明贸易与含税比价矩阵；领主与公司共享 10 种全产业链物资实时行情看板（环比涨跌、12 月走势折线、供需平衡与最低厂价）。
- **世袭分封与流官治国**：直辖领地限额约束下的世袭贵族分封（动态忠诚度与领地再投资）与流官总督任免、滞后 1 月财务审计与反腐查抄。
- **兵员守恒与军购博弈**：人口兵员严格守恒征募/复员，72 小时公开军购招标（RFQ）与多批次托管付款，双边协商《帝国特许宪章》（税率、利润分成、查账审计权、贵族军售许可）。

### 2. 国家垄断公司 V2.3（Chartered MegaCorp · 科研、产线与硬核造船）
- **第一性原理科研（告别走格子科技树）**：
  - 按月投入**基础科学**与**材料科学**经费，拟合 4 大宇宙物理定律与 4 大材料本构曲线（含真实置信误差带，隐藏宇宙真值严格零泄密）。
  - 针对 **7 大类 30 种工程子构型**立项部件原型机，JIT 订购试件上高能试车台点火实测，依据台架诊断残差迭代调谐（Rev.N）直至定型（Certified），定型后冻结版本快照并可申请**开放授权（收版税）**或**独占保密**技术专利。
- **弱化采购 · 严格零囤货实时核价下单（JIT）**：
  - 全面禁止手动买料囤货（`MarketTrade(buy)` 与旧版仓库囤料队列已被内核硬拒绝，仅保留清仓变现自采矿功能）。
  - 造船、试车、工装改造与战损大修均在确认瞬间由 Rust 权威端点 `POST /api/v2/order.quote`（CLI 对应 `sc-cli order-quote`）按当前实时市场价、特许矿自采抵扣、共享递减补贴池与不可绕过的硬进口禁运逐项核价并生成 `quote_hash`；提交 `StartShipBuild` 时校验 `expected_quote_hash` 锁价防漂移，取消自建订单仅按 45% 已付材料残值折现，绝不退料囤货。
- **7 大专属组件车间 × 3 级按体量区分最终总装厂（附 10 张专属实景美术）**：
  - **7 大组件车间** 1:1 对应 7 类部件（推进引擎 / 能源反应堆 / 船壳装甲 / 功能舱室 / 飞控航电 / 热控散热 / 重型武备），均具真实有限日产能与 FIFO 按单排队队列，可在三种产线模式间权衡切换：
    - `DedicatedFlowLine`（专精流水线）：锁定本类已定型 SKU（上限 `Lv×2`），享受 0% 附加费、-30% 组件工时与 -10% 材料消耗，换线需 `120` 信用 + `15` 日换模期——最适合小船标准化量产。
    - `FlexibleJobShop`（柔性定制工坊）：零换模承接本类任意定型部件（+8% 装夹、-10% 工时）——最适合中/巨型主力舰一舰一型迭代。
    - `OemOutsource`（外部 OEM 协作）：大幅压缩车间固定运维、标准件直采绕开车间排队（+26% 溢价），自研独门件仍保持手工小批。
  - **3 级最终总装厂**按船体尺度隔离泊位与工期：
    - **小型滑道**（护卫舰/采矿船/货船，8–15 日/艘）：享有最高 -25% 同型量产学习曲线。
    - **中型干船坞**（驱逐舰/巡洋舰/殖民船，42–95 日/艘）与 **巨构总装坞**（战列舰，165–195 日/艘）：0% 整舰量产折扣，下龙骨即冻结不可变单舰基因 `ShipOriginV2`（序列号、部件版本快照、建造周期），支持自定义舰名与 `CloneBlueprintBlock` 一键派生 `Block II/III` 谱系。
- **无唯一最优解的 7 角色正交对抗**：
  - 槽位级硬物理总装（强制 `hull_shell` 船壳、发电/功耗、散热/产热、湿重/承重平衡），覆盖 7 大任务角色（均衡、隐身吸热爆发突袭、脉冲激光猎手、镜面近防护航、陶钢重甲损管、饱和导弹齐射、自动减员远征）与纯整数战斗克制矩阵。
- **上游矿权、国内企业股权并购与政商博弈**：竞拍外环矿权、组建自营货/采/殖商船队、参股或控股国内独立行业企业享月度分红与 40% 优先直供、应对总督回扣、游说贵族与发行企业扩产债。

---

## 二、统一权威接口与无头 CLI（`sc-cli`）

Web UI（`web/`）与无头 CLI（`crates/sc-cli`）共用同一套 Rust `SeatCommand`、`SeatView`、`RoomActor` 与持久化总线：你在 `sc-cli` 中执行的每条命令、推进天数、产线切换或核价下单都会实时通过 WebSocket 同步到已打开的浏览器界面，无需刷新。

常用 `sc-cli` 指令：
```bash
# 查看所有合法指令、字段与 JSON 示例（单一权威 Schema）
./target/release/sc-cli schema --seat corp

# 创建房间并直接以公司席位进入（领主由 AI 托管）
./target/release/sc-cli room create --role corp --lord-ai --name "工业实测局"

# 查看七大组件车间、三级总装厂与蓝图状态
./target/release/sc-cli state --section workshops

# 实时物价核价（返回逐项物料/车间排队与 quote_hash）
./target/release/sc-cli order-quote --blueprint bp_corvette_mk1

# 配置推进车间为专精流水线并锁定指定部件 SKU
./target/release/sc-cli cmd configure_production_line \
  workshop_id=propulsion_shop line_mode=dedicated_flow_line \
  specialized_process=proc_standard 'assigned_component_ids=["comp_gen0_thruster"]'

# 协同附着到已打开的浏览器房间（不踢掉网页玩家）或只读观测
./target/release/sc-cli room attach <room_id> --role corp
./target/release/sc-cli watch
```

---

## 三、架构与工程不变量

- **纯整数确定性内核**：`crates/sc-core` 全程使用定点数 `Milli(i64)` / `i128` / 基点 `bp` 与有序 `BTreeMap` / `BTreeSet`（零 `f64`、零 `HashMap`），`world.ledger.verify_invariants()` 保障账本严格守恒（`I1–I4`）。
- **零前端玩法逻辑**：所有物理验算（`/api/v2/component.preview`、`/api/v2/blueprint.preview`）、实时 JIT 核价（`/api/v2/order.quote`）、经济出清、星图 Voronoi 几何与新手教学判定 100% 由 Rust 计算，前端仅做无闪烁 `morphHtml` 视图渲染。
- **Rust 高频日跳 + Lua 5.4 月结热重载**：每日 tick 零 Lua 跨界；经济/AI 权重与月度叙事事件保留在 `scripts/rules/*.lua` 与 `scripts/events/*.lua`，支持运行期原子热重载。
- **保留 Classic 单人兼容模式**：原有单人四层工业链、世界包解耦与 10 年无头压测底座完整保留，可在网页大厅一键切换。

### 设计文档索引
- **总架构设计、核心理念与 Agent 接力开发指南（首选必读）**：[docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md](docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md)
- 工程与 Agent 协作契约：[AGENTS.md](AGENTS.md)
- 造船公司与太空移动舰城总设计定稿：[docs/design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md](docs/design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md)
- Phase 5 七文明多层博弈 AI 与深空噬星虫潮规范：[docs/design/PHASE5_GAME_THEORETIC_AI_AND_VOID_SWARM_SPEC.md](docs/design/PHASE5_GAME_THEORETIC_AI_AND_VOID_SWARM_SPEC.md)
- 公司侧 V2.3（7 车间 × 3 级总装厂 × 零囤货 JIT × 抗唯一最优解）终稿设计：[docs/design/corp-v23-workshops-jit/tri-party/06_final_design.md](docs/design/corp-v23-workshops-jit/tri-party/06_final_design.md)
- 领主侧硬核国内企业经济与星际互开市场终稿设计：[docs/design/hardcore-firm-economy/tri-party/06_final_design.md](docs/design/hardcore-firm-economy/tri-party/06_final_design.md)
- Classic 单人飞船公司系统设计归档：[docs/SHIP_COMPANY_DESIGN.md](docs/SHIP_COMPANY_DESIGN.md)

---

## 四、快速运行与验证

### 1. 运行全工作区测试（含 120 月稳态、24 月零作弊闭环与 SFC 账本守恒）
```bash
cargo test --workspace
```

### 2. 编译并启动网页端服务器与无头 CLI
```bash
cargo build --release -p sc-server -p sc-cli
./target/release/sc-server --port 8765
# 浏览器打开 http://127.0.0.1:8765/
```

### 3. 启动 Tauri 2 桌面端（需本机安装 Tauri 2 系统依赖与 `tauri-cli`）
```bash
cd src-tauri
cargo tauri dev
```
