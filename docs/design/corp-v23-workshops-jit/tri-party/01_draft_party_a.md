# Party A Blind First-Principles Draft — StarCompany V2.3: Multi-Component Workshops, Size-Scaled Final Assembly Yards, Bespoke-Capital vs Mass-Small Lifecycle & JIT Zero-Hoarding

## 1. 核心论点与边界裁剪

### 核心洞见（First-Principles Thesis）
星际造船巨企的真正策略深度，不是“倒买倒卖囤积矿物”，而是 **“在持续演进的物理/材料科技前沿下，如何用有限的专精车间与分级总装厂，在‘标准化量产小船’与‘一舰一型定制大船’之间做工业路线决策”**：
1. **组件解剖即分工，车间即视觉与工艺壁垒**：把舰船彻底拆解为 **7 类正交组件**（推进引擎、能源反应堆、舰体外壳装甲、功能舱室、控制系统、热控散热、舰载武备），每类组件既有独立物理定律/材料系归属，也对应一座**专属视觉车间**（7 座专精车间各自拥有独立 UI 工业实景图与产线模式配置，但在 UI 中分两组呈现避免杂乱：核心动力与热控 3 厂 + 结构/舱室/航电/武备 4 厂，或者合并为 **6 座清晰且视觉反差极强的核心专精车间**，见第 2 节权衡）。
2. **三级总装厂按船体吨位硬隔离，自然涌现“小船量产、中大船一舰一型”**：
   - 只要**小型滑道（Small Slipway）**、**中型轨道干船坞（Medium Drydock）**、**巨型主力舰船坞（Capital Megadock）**在物理设施、工期尺度与学习曲线上彻底解耦：
     - **小型舰（Corvette / Mining / Freighter）**：基础工期 **8–14 天**，支持 **Series Mass-Production（标准化流水线量产）**——同一蓝图越造越熟（`maturity_bp` 降工时 `-25%`、降单价 `-12%`），且专精车间绑定其核心组件 SKU 后可再降总装工时 `-30%`；
     - **中型舰（Destroyer / Cruiser / Colony）**：基础工期 **45–90 天（1.5–3 个月）**，**弱学习曲线（最多 -8%）**，引入 **Block 批次派生（Flight I → Flight II → Flight III）**——船厂在造 01 号舰的两个月里，你的定律与原型机已经升级，造 02 号舰时一键“基于现舰型派生新批次并换装最新定型组件”，天然形成每艘性能/代际不同的单舰谱系；
     - **巨型舰（Battleship）**：基础工期 **135–210 天（4.5–7 个月）**，必须在**巨型主力舰船坞**建造，**无量产降本曲线**，改为 **“孤品工程（Bespoke Capital Craftsmanship）”**——支持**单舰命名与龙骨时代铭牌（Keel Epoch）**、支持建造中途在 Stage 2（舾装前）执行一次**“在建技术插装（Mid-Build Tech Insertion）”**替换刚定型的新引擎/新火控/新主炮，且下水后获得旗舰试航大数据反哺四大物理定律与独立旗舰溢价/声望！
3. **严格反“最优解”（多轴正交帕累托前沿 + 战斗/任务分工）**：
   - 把战斗与战略指标从单一“战力标量”拆为 **5 条互克正交轴**：
     1. **机动/航程轴**：高推重比（短距突击/高闪避） vs 高比冲（跨星区深空远征/少补给）；
     2. **防护谱系轴（外壳组件决定）**：重型复合陶瓷甲（高抗动能穿甲、重质量拖机动） vs 镜面反射/烧蚀外壳（高抗激光热伤、脆于重磁轨） vs 轻量化纳米桁架壳（极低干重、高闪避高 $\Delta v$、脆血低甲）；
     3. **武器克制轴**：磁轨炮（高穿甲克重甲、高后坐高电耗） vs 导弹群（饱和齐射压制无近防舰、被近防网大幅拦截） vs 高能激光（高命中克高速小船、产热巨大且被反射壳削弱） vs 近防矩阵（低对舰伤害、极强舰队护屏防导弹）；
     4. **舱室取舍轴（有限内部槽位）**：舰员维生/长航程补给舱（低日耗、高远征续航） vs 损管应急舱（战损减伤/高生存/高维修折扣） vs 旗舰战术指挥舱（舰队命中/护屏光环） vs 货舱/选矿舱/殖民休眠舱；
     5. **控制系统取舍轴**：人工重冗余舰桥（省电省超导、耐电子战干扰、极高可靠度、吃领主大量兵员） vs 神经自动减员核心（省 40%+ 兵员，但暴涨功耗、发热、超导造价，且在敌方强电子战/高强度交火下存在过载可靠度惩罚） vs 电子战/火控传感阵列（大幅加命中与破闪避、但极占电耗且不减员）。
4. **JIT 按单即时核价订货 + 硬性禁止囤货**：
   - 撤销一切“手动买原料囤仓库 / 车间预先加工囤半成品”的玩法；
   - 公司只设计**科技、组件、舰船蓝图、生产线架构（自炼垂直整合 vs 外购成品、专精流水线绑 SKU vs 柔性工坊、工艺专精）**；
   - 任何造船/试车/工装/大修动作在点击确认前，由后端 `POST /api/v2/order.quote` 实时按当前物价、关税/补贴/禁运、走私姿态、产线自制折扣与矿权自产抵扣算出**逐项核价清单**，玩家确认后原子扣款下单，**仓库零投机存货**。

### 明确边界裁剪（Explicit Non-Goals）
- **不做**每座零件车间独立维护实体中间品库存与车间间手动搬运物流（那会把游戏变回 Factorio 搬砖，与“弱化采购、不准囤货”直接冲突）；车间通过**实时产线配置（自制深度、工艺专精、绑定 SKU、等级产能权重）**直接作用于造船核价与总装工时！
- **不做**复杂的 2D 网格俄罗斯方块拼图（保持简洁清晰的分区槽位 CAD：`stern / core / hull_shell / cabin / control / thermal / hardpoint`），既有真实解剖结构又能在 30 秒内配完一艘船。
- **不做** 15 种细分小车间铺满屏幕：精准收敛为 **6 座视觉极具辨识度的专精组件车间 + 3 级船体总装厂**，共 9 张高质感定制工业实景美术图。

---

## 2. 整体架构与模块契约

### 2.1 组件分类 × 专精车间 × 物理/材料归属 × 三级总装厂映射

```
[科学研究院: 4大物理定律 + 4大材料本构 + 部件台架试车 + 专利局]
                            │ (定型 Certified 组件 + 解锁工艺)
                            ▼
┌──────────────────────────────────────────────────────────────────────┐
│                   6 座专属视觉组件生产车间 (可升级 Lv1-4 + 产线配置)      │
│  1. 推进动力车间 (propulsion_shop)  ── 引擎 (Thruster) + 反应堆 (Reactor) │
│  2. 船壳与装甲铸造车间 (hull_shop)   ── 舰体外壳与装甲 (HullShell)        │
│  3. 功能舱室制造车间 (cabin_shop)    ── 舱室 (Cabin: 居住/损管/指挥/货/矿/殖)│
│  4. 飞控与电子洁净车间 (control_shop)── 控制系统 (Control: 人工/AI减员/EW火控)│
│  5. 热控与超导车间 (thermal_shop)    ── 散热与热控 (Radiator)             │
│  6. 重型武备兵工厂 (ordnance_shop)   ── 舰载武备 (Weapon: 磁轨/导弹/激光/近防)│
└──────────────────────────────────────────────────────────────────────┘
                            │ (JIT 实时核价: 自制产线内供 vs 外部 OEM 采购)
                            ▼
┌──────────────────────────────────────────────────────────────────────┐
│                   3 级按船体规模分立的最终组装厂 (独立泊位池 + 独立美术)    │
│  A. 小型舰流水滑道 (small_yard)   ─ Corvette / Mining / Freighter      │
│     • 开局 2 座泊位 · 工期 8-14天 · 强量产学习曲线 (最高 -25% 工时/-12%料耗)│
│  B. 中型舰轨道干船坞 (medium_yard) ─ Destroyer / Cruiser / Colony      │
│     • 开局 1 座泊位 · 工期 45-90天 · 弱学习曲线 · 支持 Block 批次改型谱系   │
│  C. 巨型主力舰船坞 (capital_yard)  ─ Battleship                        │
│     • 开局 0 座(需投资 2200 扩建，或 1 座低级泊位可选) · 工期 135-210天     │
│     • 零量产折扣 · 一舰一型孤品铭牌 · 支持建造中期技术插装 (Mid-Build Refit)│
└──────────────────────────────────────────────────────────────────────┘
```

### 2.2 为什么合并 `Thruster + Reactor` 为「推进与反应堆动力车间」形成 6 车间 + 3 总装厂？
- 如果拆 7 车间，推进器与反应堆在视觉与工程上高度同源（高温等离子腔体/超导磁约束环），合为 6 座专业车间（`propulsion_shop`, `hull_shop`, `cabin_shop`, `control_shop`, `thermal_shop`, `ordnance_shop`）在前端刚好排成 **3×2 对称工业卡片矩阵**，每座都有清晰独立的美术主题与明确的组件职责，零冗余！
- 同时 `ComponentCategory` 在 Rust 数据模型中依然保持 **7 个正交枚举变体**：
  `Thruster | Reactor | HullShell | Cabin | Control | Radiator | Weapon`（彻底取代原来笼统的 `Avionics` 与 `Payload`，并在反序列化上提供 `#[serde(alias = "avionics")]` / `#[serde(alias = "payload")]` 平滑兼容旧存档与旧脚本！）。

### 2.3 统一权威接口契约（Web UI + `sc-cli` + `RoomActor`）
- **新增 / 演进 `SeatCommand`（同步登记 `kind_name` + `schema_catalog` + 穷尽测试）**：
  1. `ConfigureComponentWorkshop { workshop_id, line_mode, specialized_process, assigned_component_ids }` — 配置 6 座组件车间的运行模式（`DedicatedFlowLine` 专精流水线绑 SKU / `FlexibleCustomShop` 柔性定制工坊 / `OemOutsource` 外包采购）与工艺专精；
  2. `UpgradeComponentWorkshop { workshop_id }` — 升级 6 座组件车间（Lv.1→4：增加绑定 SKU 槽位与 JIT 内制效率/降本）；
  3. `ExpandAssemblyYard { scale: YardScale }` — 按规模分别扩建 `Small` / `Medium` / `Capital` 最终组装厂泊位（替代笼统的 `ExpandShipyardBay`，旧 `ExpandShipyardBay` 自动映射为扩建 `Small` 滑道以保兼容）；
  4. `StartShipBuild { blueprint_id, ..., hull_custom_name: Option<String>, procurement_channel: Option<JitProcurementChannel>, max_quote_total: Option<Milli> }` — 确认实时报价后 JIT 订货入对应规模总装厂；
  5. `InsertMidBuildTech { job_id, slot_id, new_component_id }` — **中/巨型舰建造中期技术插装**（仅在舾装前 `stage_index <= 1` 允许，按差价即时核价补料，将刚定型的新代组件直接装上正在船台上的巡洋舰/战列舰！）；
  6. `CloneBlueprintBlock { source_blueprint_id, new_name, slot_overrides }` — 一键基于上一艘中/大船派生 `Block II / Flight II` 改型蓝图。
  7. `MarketTrade`: `side == "buy"` 在 `SeatCommand` 入口硬拒绝（严禁囤货），仅保留 `side == "sell"` 用于清仓矿权自产矿石；`QueueFactory` 硬拒绝囤货并提示改用产线配置。
- **新增纯 Rust 实时核价端点与 `sc-cli` 命令**：
  - `POST /api/v2/order.quote` ↔ `sc-cli order-quote --blueprint <id> [--channel auto_cheapest|domestic_only|international_only]`
  - `POST /api/v2/component.preview` ↔ `sc-cli component-preview`
  - `POST /api/v2/blueprint.preview` ↔ `sc-cli blueprint-preview`

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 7 大组件类型与多轴“反最优解”帕累托矩阵

| 组件类别 (`ComponentCategory`) | 专属车间 | 子型号 (Subtypes) | 核心正交权衡（为什么没有绝对最优解） |
|---|---|---|---|
| **1. `Thruster` 推进引擎** | `propulsion_shop` | `chemical_vector`（高推力化学矢量）/ `plasma_pinch`（均衡磁等离子）/ `ion_cruiser`（超高比冲离子巡航）/ `fusion_torch`（高推高耗聚变火炬） | **机动闪避 vs 远征航程 vs 热电负担**：离子引擎 $\Delta v$ 极高但加速慢易挨打；化学矢量机动爆表但航程短；聚变火炬推重比强但电耗产热双爆且贵。 |
| **2. `Reactor` 能源堆芯** | `propulsion_shop` | `fission_pile`（稳健重水裂变）/ `compact_fusion`（高功率紧凑聚变）/ `capacitor_pulse`（峰值脉冲储能堆） | **稳态发电 vs 散热压力 vs 干重造价**：裂变廉价耐打少超导但功率低；聚变功率高但产热猛、依赖超导；脉冲堆轻巧适合导弹/激光短波爆发但持续供电弱。 |
| **3. `HullShell` 外壳装甲** | `hull_shop` | `composite_ceramic`（重型抗穿甲陶钢壳）/ `ablative_mirror`（镜面烧蚀抗激光壳）/ `nanoweave_frame`（轻质高机动桁架壳）/ `stealth_ram`（吸波低特征隐身壳） | **动能护甲 vs 抗激光热伤 vs 干重机动 vs 隐身闪避**：在 `military.rs` 战斗结算中引入分伤型减免——陶钢克磁轨但重且慢；镜面壳克激光但脆于磁轨；轻质壳减重 +25% 拉高机动闪避但血薄；吸波壳压低被锁定命中率但成本高且承重低。 |
| **4. `Cabin` 功能舱室** | `cabin_shop` | `crew_habitat`（长航程维生舱）/ `damage_control`（装甲损管隔离舱）/ `flag_command`（舰队战术指挥舱）/ `fuel_bunker`（远洋推进剂舱）/ `cargo_bay` / `mining_rig` / `colony_pod` | **槽位互斥**：内部舱位有限！装损管舱可降战损并给战斗回血/免爆，但挤占燃料舱和指挥舱；装维生舱大幅降低日补给消耗，适合远征；装指挥舱给同舰队提供命中+护屏光环，但自身不加火力。 |
| **5. `Control` 控制系统** | `control_shop` | `manual_cic`（人工冗余战情室）/ `neural_auto_bridge`（AI 自动减员舰桥）/ `ew_firecontrol`（量子火控与电子战套件） | **人力 vs 电热 vs 抗干扰与命中**：人工桥省电省超导、抗电子战、可靠度最高但吃大量领主兵员；AI 自动桥减员 35–50%，但高电耗、高超导成本且在敌方 EW 压制下命中衰减；EW 火控大幅加精准与破闪避但不减员。 |
| **6. `Radiator` 热控系统** | `thermal_shop` | `droplet_fin`（液态金属散热翼）/ `cryo_microchannel`（超导微通道热控）/ `heatsink_bank`（封闭内冷相变蓄热槽） | **持续散热 vs 外壁隐身/脆性**：散热翼散热高但增质量且易受高爆溅射；超导微通道效率高但贵且耗电；封闭蓄热槽不增外壁弱点且保隐身，适合短促突击但持久战会过热。 |
| **7. `Weapon` 舰载武备** | `ordnance_shop` | `railgun`（高穿甲磁轨）/ `missile`（饱和反舰导弹）/ `laser`（精准高能激光）/ `point_defense`（近防拦截阵列） | **经典四元剪刀石头布**：磁轨高穿甲克重甲慢船，但打高速小船命中低；导弹爆发极高但被敌方近防网大幅拦截；激光命中极高克小船，但被镜面烧蚀壳大幅衰减且产热惊人；近防专护舰队克导弹。 |

### 3.2 规模分级总装厂 × 工期尺度 × 小船量产 vs 中大船“一舰一型”
- **三种最终组装厂 (`YardScale`: `Small` / `Medium` / `Capital`)**：
  - `Small`（小型舰流水滑道）：开局 `2` 座泊位（扩建费 `900`），仅建 `Corvette / Mining / Freighter`，日工时 `30h/泊位` → 护卫舰标准工期 **`8–12 天`**（成熟流水线可压至 `6 天`），**强学习曲线**（`maturity_bp: 0 → 10000`，最高降总装工时 `-25%`、降制造成本 `-10%`）。
  - `Medium`（中型舰轨道干船坞）：开局 `1` 座泊位（扩建费 `1600`），建 `Destroyer / Cruiser / Colony`，日工时 `24h/泊位` → 驱逐舰 **`~38–50 天`**、殖民船 **`~45–55 天`**、巡洋舰 **`~75–105 天（2.5–3.5 个月）`**，**弱学习曲线**（最多 `-8%`）。
  - `Capital`（巨型主力舰干船坞）：开局 `0` 座（玩家首建费 `2200`，后续扩建 `2800`；若领主挂出战列舰军购，前夕 UI 清晰提示需先投建巨型干船坞），建 `Battleship`，日工时 `22h/泊位` → 战列舰 **`~150–200 天（5–6.5 个月）`**，**0% 量产降本**，但自带：
    - **唯一单舰名与时代谱系**（`ShipInstance` 记录 `keel_laid_day`, `block_label`, `installed_components` 快照，领主与公司均可在舰队中看到每艘巡洋舰/战列舰独一无二的组件代际！）；
    - **建造中期技术插装 (`InsertMidBuildTech`)**：在 `stage_index <= 1`（龙骨与舱段期，约前 50% 工期）可随时用刚定型的新版组件替换原定槽位，仅补差价与微量改图工时，无需推倒重造！
- **与 `contracts.rs` 军购截止期耦合保护**：
  - 领主发 RFQ（`PublishRfq`）时，最小合理工期下限按舰型规模约束（护卫舰 ≥ 45天，驱逐舰 ≥ 90天，巡洋舰 ≥ 140天，战列舰 ≥ 240天），防止因中大型舰生产慢而导致军购合同天生必然违约！

### 3.3 车间产线模式 × 按单即时核价（JIT Quote）数学不变量
- 6 座组件车间各自维护 `line_mode`:
  1. `DedicatedFlowLine`（专精流水线）：绑定 `assigned_component_ids`（槽位上限 `level * 2`）。命中绑定组件时：**0% OEM 加价、单件料耗 `-10%`、总装工时 `-30%`**（最适合小船量产件与高频主力部件！）。
  2. `FlexibleCustomShop`（柔性定制工坊）：不限 SKU，所有该类别的已定型自研/标准组件均可内制，仅收 **`+8%` 柔性换装工费、总装工时 `-14%`**（最适合一舰一型的中/巨型主力舰定制部件！）。
  3. `OemOutsource`（外包采购）：不占车间运维升级费，直接按外部 OEM 市场价（实时料价 `+26%` 外包加价）即时订货，总装工时 `0%` 减免（自研独有部件无法外包给外部 OEM）。
- **JIT 即时核价与账本守恒（`I1–I4`）**：
  - 任何 `StartShipBuild` / `RunComponentBenchTest` / `UnlockToolingImprovement` / `ServiceNavalOverhaul` / `InsertMidBuildTech` 均经统一 `vic3_economy::jit_procure_materials` 实时计算当前国内 0 税价与国际含税价（尊重领主关税/补贴/禁运/走私姿态/总部封锁），先抵扣矿权自产矿（若有），剩余差额原子入账 `Ledger`（国内 `Corp -> Households`，国际 `Corp -> External(TradeGate)` + 关税/补贴 `Corp <-> Polity`），并实时写入 `monthly_demand` 驱动市场价格真实波动，**仓库绝不留存任何投机采购物资**。

---

## 4. 关键风险、边界陷阱与逃生舱

1. **风险 1：巨型舰工期 5–6 个月导致 RFQ 必违约或现有 90 天 E2E 测试失败**
   - **缓解**：① `PublishRfq` 按船体规模强制最低交付窗口（巡洋舰 ≥ 140d、战列舰 ≥ 240d），并在 AI 领主发标时按真实工期 × 1.6 设 `deadline_day`；② 检查并更新 `two_player_end_to_end` 的 `step_day_v2` 天数或标书舰型，确保所有 74+ 测试如实反映真实工期而非作弊缩短工期。
2. **风险 2：开局没有巨型总装厂导致玩家或 AI 接了战列舰单却造不了**
   - **缓解**：① `SubmitRfqQuote` 和 `RespondHouseDeal` 在报价/接单前校验公司是否已建成对应规模总装厂（若无 `Capital` 船坞直接明确提示“需先投建巨型主力舰干船坞（2200 Capex）方可承接战列舰订单”）；② 船坞界面清晰标出三级总装厂状态与一键扩建入口。
3. **风险 3：6 座车间全部要手动配置，前期点击负担过重**
   - **缓解**：开局给出合理的默认产线配置（6 座车间全部默认 `Lv.1 · FlexibleCustomShop`，零配置阻力直接可造全系船！玩家只在想压低小船量产成本时切 `DedicatedFlowLine` 绑核心 SKU，或在资金紧张/聚焦核心技术时把非核心车间切 `OemOutsource` 省运维费）。
4. **风险 4：禁止买料囤货后，特许矿权与企业自营货船失去价值**
   - **缓解**：矿权开采出的**自产原矿（`minerals/energy/rare_gas`）属于自有资源**而非市场投机囤货——货船免运费将自产矿运回总部后，① 下单造船时 JIT 核价器**自动免费抵扣所需原料**（直接在核价单上标绿显示“矿权自产抵扣 -XX 贸易额”），② 富余自产矿仍可通过 `MarketTrade(sell)` 清仓变现！矿权反而从“手动点卖”升级为“降低全厂造船 BOM 成本的垂直护城河”。
5. **风险 5：玩家只靠一个高强度聚变火炬 + 高强度磁轨炮打穿全游戏（伪帕累托）**
   - **缓解**：在 `military.rs` 战斗内核中实装真正的**分伤型与机动-精度耦合**：`kinetic_armor` vs `laser_resist` vs `evasion`（由 `accel / wet_mass` 与隐身壳决定）vs `pd_screen`（拦截导弹伤害），并通过专门的 Rust 战斗对比单测验证：磁轨重甲舰克激光/常规舰、导弹饱和舰克低近防重甲舰、高速激光小船克慢速磁轨舰、镜面烧蚀舰克激光舰——**数学证明不存在任意单一配装全胜**！

---

## 5. 待双模型对撞核验的开放问题

1. **车间粒度权衡**：`6` 座专精组件车间（推进+反应堆合并为动力车间）vs `7` 座完全一一对应组件类别的车间，哪种在玩法决策深度、产线维护成本和 UI 信息密度上最优？
2. **中/巨型舰“一舰一型”的数据归属**：每艘中/巨型舰应该在开造时自动冻结一份轻量 `HullSpecSnapshot` + 所属谱系 `class_lineage_id`（避免 `corp.blueprints` 列表爆炸成 80 个一次性蓝图），还是每个改型都存成独立 `BlueprintV2`？
3. **JIT 核价滑点与双人联机竞态**：联机实时钟推进中，领主突然加关税或大盘跳价，玩家看到的核价单与点下“确认建造”之间发生价格波动时，滑点容忍度应设为严格 `0%`、`+3%` 还是显式由 `max_quote_total` 控制？
4. **外购成品 L1（合金/复材/超导）与自炼垂直整合的分工**：当车间全部按组件功能（引擎/外壳/舱室/控制/热控/武备）划分后，原本的“炼合金/合成复材/拉超导”应该融入对应组件车间的 `vertical_refining` 开关，还是保留独立材料精炼开关？
5. **战斗反最优解公式的纯整数数值稳定性**：如何在零 `f64` 纯整数 `bp` 运算下，让 `HullShell`（抗动能/抗激光/隐身闪避）+ `Control`（电子战压制/抗干扰）+ `Cabin`（损管减伤/指挥光环）+ `Weapon`（磁轨/导弹/激光/近防）形成稳定可感知的克制闭环而不出现溢伤或零伤死锁？

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

- **Phase 1（Rust 内核模型与 JIT 引擎）**：
  - `types.rs`: 升级 `ComponentCategory` 为 7 大类、定义 6 座组件车间 + 3 级总装厂（`AssemblyYardPool`）、`ShipBuildQuoteV2`、单舰时代谱系字段、`ConfigureComponentWorkshop` / `ExpandAssemblyYard` / `InsertMidBuildTech` / `CloneBlueprintBlock` 命令与 `schema_catalog` 穷尽测试；
  - `corp_science.rs`: 补全 7 类组件的 Gen-0 基线件与多子型号（涵盖 4 种外壳、4 种战用/民用舱室、3 种控制系统、3 种热控、4 种引擎、3 种堆芯、4 种武备）；
  - `corp_industry.rs` + `vic3_economy.rs`: 实现 JIT 核价器与原子下单、禁囤硬守卫、三级总装厂按规模分流与工期分化、建造中期技术插装；
  - `military.rs`: 实现分伤型（动能/激光/导弹/近防）× 外壳防护谱系 × 机动闪避 × EW 压制 × 损管/指挥舱的纯整数反最优解战斗模型。
- **Phase 2（专属视觉美术 + 无头 `sc-cli` + 重构公司 UI）**：
  - 使用图像生成子代理为 **6 座专精组件车间 + 3 级最终组装厂**（共 9 张高辨识度工业实景图）生成统一深空重工风格美术并逐张目视核验；
  - `sc-server` 暴露 `POST /api/v2/order.quote`，`sc-cli` 接入 `order-quote` 与所有新命令及车间/三级总装厂无头渲染；
  - 重构 `corp_v2_ui.js`：以「科技与原型院」「蓝图设计院（含一键派生 Block 改型）」「组件车间与三级总装厂（含每座车间专属实景卡 + 实时核价确认单 + 中期技术插装按钮）」「军购商单」「星区矿权」「董事会与只读关务行情」为核心，移除手动买料囤货界面。
- **Phase 3（量化验收门禁）**：
  1. `cargo test --workspace` 100% 通过且 0 告警，新增专项单测验证：**禁囤硬拒绝**、**JIT 核价精确含税/禁运/矿权抵扣**、**小船量产 vs 中大船长工期+中途技术插装**、**反最优解战斗克制矩阵（4 组互克对决无单一全胜解）**、**24 个月零囤货闭环现金流健康**；
  2. `cargo build --release -p sc-server -p sc-cli` 与全部 `node --check` 通过；
  3. 实机 `sc-cli` 跑通完整无囤货闭环（含 `order-quote`、配置专精车间、扩建中型/巨型船坞、建造中期技术插装）+ `ego-browser` 真浏览器截图验收全部 9 张车间/总装厂美术图与零报错实时同步。
