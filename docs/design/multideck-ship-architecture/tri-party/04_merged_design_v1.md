# StarCompany 多甲板三维舰船架构、三域解耦、微重力约束、逐舱战损与视觉优先蓝图 UI — Merged Design v1 (Stage 4)

> **来源归属说明**：本文融合 **Party A（主协调者）** [`01_draft_party_a.md`](./01_draft_party_a.md) 与 **Party B（Codex `gpt-6.3-astra`）** [`01_draft_codex.md`](./01_draft_codex.md) 的双盲独立设计，解决所有分歧并形成单一自洽工程规范，供 Wave 2 双盲红队对抗审查（`Stage 5`）集中爆破验证。

---

## 1. 跨模型收敛与分歧对照矩阵

| 设计维度 | Party A 盲稿 | Party B (Codex) 盲稿 | 融合裁决（Merged v1）与理由 |
|---|---|---|---|
| **多甲板层数与网格** | `1/2/3/4` 层（`6 / 16 / 28 / 48` 格，略收口） | `1/2/3/5` 层完整长方体（`6 / 18 / 36 / 75` 格，保留 `z=0` 原编号与 Titan `#15`） | **折中融合（Codex 几何编号 + Party A 防疲劳封顶）**：采用 **`1/2/3/4` 层完整正交包络（`6 / 18 / 36 / 60` 格）**：`Small` 1 层 `z=0` (6格)、`Medium` 2 层 `z=0,+1` (18格)、`Capital` 3 层 `z=+1,0,-1` (36格，2 封闭核心格)、`Titan` 4 层 `z=+1,0,-1,-2` (60格，6 封闭核心格且原位保留 `#15=(2,1,-1)`）。既避免 75 格与 5 层美术/操作膨胀，又严密保留旧 `z=0` 坐标与双层深埋核心！ |
| **三域分离模型** | `SurfaceMountKind` × `ExternalMountKind` × `InternalCompartmentKind`（含 `OpenMegaBay`/`Honeycomb` 内饰可换） | `FaceId=(CellId,Dir6)` 精确面片 + `SocketId` 外挂基座（1大或2轻）+ `FixedCompartment`（含 `ServiceTrunk` 竖井） | **双采精华**：底层采用 Codex 的精确 `FaceId=(CellId,Dir6)` 与 `SocketId` 模型 + `ServiceTrunk` 竖向管井；保留两类 `SpaceBay`（大舱/蜂窝）停港快改 `FitOut`；UI 层叠加 Party A 的**左右镜像刷 + 一键包覆本层外皮**，消除逐面点击疲劳。 |
| **质量与引力物理** | 合成 `local_gravity_milli_g` 划分微重力/舒适/高过载带（存在高估纯自引力风险） | **关键物理纠偏**：指出 $10^{12}\text{ kg}$ 在 100m 处自引力仅 `0.0067 m/s²`，应拆分为真实软化质量自引力/潮汐梯度（`nm/s²`）+ 推力/离心表观重力 | **采纳 Codex 物理诚实模型 + Party A 玩法区划映射**：严格分离两条纯整数通道——① **真实自引力与潮汐微梯度 `g_self / Δg` (`nm/s²`)**（驱动大船微重力精密车间、超纯冶炼与液态工质稳定）；② **表观工况重力 `g_app` (`milli-g`)** = 巡航轴向加速 $a_{\text{thrust}}$ + 旋转离心环 $\omega^2 r_\perp$（驱动居住舒适带 `0.65–1.25g` 与微重力装卸带 `<=0.25g`）。真实硬科幻且好玩！ |
| **电/热管网与防振荡** | 3D 曼哈顿管线距离损 + 邻接弹药高温警报 | 六邻接 5 种独立边集 + 固定优先级残量分配（维生→低推→冷却→护盾→武器）+ 离散工作档位防递归振荡 | **采纳 Codex 防振荡降载梯 + Party A 紧邻直供加成**：引入固定优先级降载与滞回阈值，杜绝“缺电→停冷→断电”死循环；保留弹药库紧邻主炮直供加成与高温隔爆警示。 |
| **逐层穿透与战损** | 4 层穿透（护盾→装甲→外挂→内舱）、单回合殉爆上限 `35%` 不递归、回写 5 大 `DamageRegion` | 7 步射线 `Shield→Skin→External→Bulkhead→Cell→Part→NextCell`、先扣库存再算殉爆、最大余数法 `OriginCohort` 守恒、禁止重复乘区损系数 | **全量融合**：以 Codex 7 步射线 + 先扣库存再算非递归殉爆 + 最大余数法 `OriginCohort` + 5 区仅作投影（禁止双重乘区损）作为硬核战斗内核；保留单回合殉爆溅射硬顶（`<=35%`）与应急备用推进保底 `LimpHome`。 |
| **旧存档升级迁移** | `normalize_to_v2_multideck()` 自动升维 | 旧船新增层设为 `SealedLegacyVoid`（封存无收益，防免费扩容），保留原质量/造价/人员基线 | **采纳 Codex 防白嫖护栏**：旧存档旧船新增层默认 `SealedLegacyVoid`（零免费产能、零漂移）；玩家新建蓝图或 AI 新造舰使用完整 `schema_version = 2` 多层容量。 |
| **沉浸式视觉蓝图 UI** | 10 张分层工程底图 + 20 张舱室插画 + 电梯层切换 + 结构/引力/热流/战损 4 滤镜 + 详表默认折叠 | 无字正交船坞底纹 + 独立彩图 + Rust 单一 `viewBox` 与 SVG `clipPath` 严格共路径（热区误差 `<=2px`）+ 合法位发光/非法位压暗 + 悬停仅显 1 个主原因 | **全量融合**：严格实行“**AI 离线生成无字正交底图与模块彩图 + Rust 唯一规范几何 + SVG `clipPath` 裁剪 + 极简 4 仪表首屏 + 电梯式层切换 + 折叠详表**”。 |

---

## 2. 融合架构总规范（Unified Architecture）

### 2.1 三维有限多甲板格架（Deterministic 3D Deck Lattice）

坐标系定义（严格沿用 `ship_blocks.rs` 现有约定）：
- `x (row)`：`0..rows`，舰首 (`0`) → 舰尾 (`rows - 1`)；
- `y (col)`：`0..3`，左舷 (`0`)、中轴脊柱 (`1`)、右舷 (`2`)；
- `z (deck)`：甲板垂向层级（正值偏背/顶甲板，负值偏腹/底甲板）。

| 底盘档位 (`BlockChassisTier`) | 甲板数 | `z` 层级列表（从顶到底） | 每层尺寸 | 总舱格数 | 外露面片数 `2(LW+LH+WH)` | 全六面封闭核心格数（绝对禁表面/外挂） | 旧编号兼容映射 |
|---|---:|---|---|---:|---:|---:|---|
| **`Small`** | **1 层** | `[0]`（主甲板） | `2 × 3` | **6** | **22** | **0** | `0..5` 原位不变 |
| **`Medium`** | **2 层** | `[+1, 0]`（上甲板 / 主甲板） | `3 × 3` | **18** | **42** | **0**（中轴格仅单面露背/腹） | `z=0` 保留 `0..8`；`z=+1` 编 `9..17` |
| **`Capital`** | **3 层** | `[+1, 0, -1]`（顶甲板 / **中夹核心层** / 底甲板） | `4 × 3` | **36** | **66** | **2**（`z=0`: `(1,1)` 与 `(2,1)`） | `z=0` 保留 `0..11`；`z=+1` 编 `12..23`；`z=-1` 编 `24..35` |
| **`Titan`** | **4 层** | `[+1, 0, -1, -2]`（穹顶层 / **上核心层** / **下核心层** / 龙骨底层） | `5 × 3` | **60** | **94** | **6**（`z=0,-1`: `(1..=3, 1)`） | `z=0` 保留 `0..14`；`#15` 原位留给 `(2,1,-1)`；其余按 `(z,x,y)` 跳过已占号递增 |

> **为什么是 `1 / 2 / 3 / 4` 层（6 / 18 / 36 / 60 格）而非 5 层 75 格？**
> 1. `Capital`（3 层）即出现真正的全封闭中夹核心层（2 格）；`Titan`（4 层）即拥有双层深埋核心（6 格）与近百块外露面片（`94` 面），同时离线底图总计只需 **10 张**（`1+2+3+4`）；
> 2. 配合 **`1×2` / `2×1` / `2×2` 同层宏块**与默认开启的**左右镜像对称画笔**，玩家拼装整艘泰坦只需约 16–24 次操作，兼顾史诗体量与清爽手感。

#### 外露几何判定不变量（`geometry.rs`）
- 令六向单位位移 `Dir6 = { Fore(-x), Aft(+x), Port(-y), Starboard(+y), Dorsal(+z), Ventral(-z) }`；
- 格 $c = (x, y, z)$ 的面 `FaceId(c, d)` 为**真空外露面**当且仅当邻格 $c + \Delta(d)$ 处于当前船体有效包络之外（且预留从包围盒外部 flood-fill 可达真空的扩展口，确保未来即使支持凹形舰体，内部封闭空洞也绝不产生合法外挂面）；
- **硬件拓扑红线（Rust 强校验，拒绝越权提交）**：
  1. **全封闭内舱禁令**：`exposed_dirs(c).is_empty()` 的格（如 `Capital` 中夹层 `#4/#7`、`Titan` `z=0/-1` 中轴 6 格）**禁止挂载任何 `SurfaceMount` 与 `ExternalMount`**；
  2. **非外露面禁令**：任何处于两格交界处的内部隔墙面 `FaceId(c, d)` 禁止安装表面或外挂；
  3. **推进尾流净空**：`EngineRoom` 必须位于舰尾末排（拥有 `Aft` 外露面），且后方无阻挡；
  4. **脊柱炮轴向要求**：`SpinalEmitter` 必须位于中轴 `Fore` 外露面，且后方至少串联 1 格连续 `EnergyPool` / `OrdnanceMagazine` / `ServiceTrunk` 脊柱支撑；
  5. **破舱不造面**：战斗击穿外层舱室只会打通穿透路径与跳帮破口，**绝不会**让内层核心格变成可建设外挂面。

### 2.2 三域解耦与单源数据契约（`crates/sc-core/src/v2/ship/`）

为了避免 `ship_blocks.rs`（当前已 6,708 行）继续膨胀为单文件巨兽，拆出清晰子模块目录 `crates/sc-core/src/v2/ship/`（由 `ship_blocks.rs` re-export 兼容全部现有调用方）：

```text
crates/sc-core/src/v2/ship/
├── mod.rs          // 导出契约 + LegacyAdapter (v1 MacroBlockLayout <-> v2 DeckLayout 幂等迁移)
├── layout.rs       // DeckLayout, CellId, FaceId, SocketId, SurfaceMount, ExternalMount, FixedCompartment
├── geometry.rs     // 1/2/3/4层拓扑表、外露面/封闭核心推导、统一归一化 SVG viewBox & 锚点坐标生成
├── physics.rs      // 纯整数质量标定、软化自引力/潮汐梯度、推力/离心表观重力、质心/惯量、三轴截面应力
├── networks.rs     // 6邻接五管网（结构/电力/热量/供弹/人员）、固定优先级降载梯、滞回防振荡
├── damage.rs       // 7步射线穿透、逐舱功能降载、非递归单扣库存殉爆、OriginCohort守恒、5区投影
└── diagnose.rs     // 最多24局部候选生成 → 完整重算 → 返回【最低造价 / 最高生存 / 最少改动】非重复修复方案
```

#### 核心结构体契约（纯整数、`BTreeMap`、`#[serde(default)]`）

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir6 { Fore, Aft, Port, Starboard, Dorsal, Ventral }

pub type CellId = u16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FaceId { pub cell: CellId, pub dir: Dir6 }

/// 每块外露面默认 1 个大型基座 (slot_index=0) 或 2 个轻型基座 (slot_index=0,1)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SocketId { pub face: FaceId, pub slot_index: u8 }

/// 域 1：模块表面（贴附外露面片；越大船外露面越多、能源越足，可装越多）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceMountKind {
    CompositeKineticArmor,    // 复合动能装甲板（高动能抗性 + 重甲跳弹）
    AblativeThermalArmor,     // 烧蚀热能/抗虫装甲板（高热能与强酸抗性）
    DeflectorShieldEmitter,   // 偏导护盾发生器（耗电形成可再生表层护盾池）
    StealthEcmSkin,           // 隐身吸波与电子干扰蒙皮（降敌方命中）
    ReactiveSpallLiner,       // 反应式破片与导弹防壁（削减导弹与邻格溅射）
    BareReinforcedHull,       // 基础裸壳（无附加表面模块，轻且廉价）
}

/// 域 2：模块外部挂件（仅限外露面基座，占用表面开孔面积）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalMountKind {
    HeavyRailTurret,          // 大型：外置双联电磁重炮塔（吃弹药+电力）
    SpinalEmitter,            // 大型：舰首脊柱超炮发射口（仅中轴舰首）
    ThermalLanceBattery,      // 大型：高能烧灼热能光束阵（高电高热、克虫再生甲）
    MissileSalvoPod,          // 轻/大型：外挂垂发导弹荚舱（强依赖弹库，被打掉直损挂弹）
    PointDefenseCluster,      // 轻型：密集近防反导炮阵（拦截导弹与接舷艇）
    ExternalCraftDockRack,    // 大型：外部小飞船/登陆艇/无人机挂载坞（外置护航与跳帮出击）
    DeployableRadiatorFin,    // 轻/大型：外置展开式液滴散热鳍（高效向真空排热，但极脆）
    DeepSensorBoom,           // 轻型：外置长距火控/侦察传感器桁架
}

/// 域 3：内部不可移动固定功能舱（下水后骨架与重工程舱位永久锁定）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedCompartment {
    // --- A. 固定重工程专舱（不可在港改为其他功能，仅可进坞同功能换新件升级） ---
    EngineRoom { is_auxiliary_backup: bool }, // 动力室（支持布置独立应急备用推进）
    EnergyPool,                               // 能量池（主聚变堆 + 超导储能井）
    ThermalChamber,                           // 散热室（液态金属主热交换与相变热沉）
    OrdnanceMagazine,                         // 弹药与供弹库（存实弹/导弹储备，需隔爆）
    CitadelBridge,                            // 中央装甲舰桥与主控中枢
    ServiceTrunk,                             // 跨层主竖井（上下甲板无损电/热/弹通道 + 升降梯，强化跨层抗剪）
    // --- B. 空间型固定骨架舱（骨架下水永不移动，内部 FitOut 停港随时可秒改！） ---
    SpaceBay {
        shell: SpaceBayShell,                 // OpenMegaBay（大仓） | HoneycombCellDeck（蜂窝格仓）
        fitout: Option<FitOutKind>,           // 停港可换内饰，100% 兼容 RefitShipInteriorFitOut 与 PeacetimeOps
        spin_grav_ring: bool,                 // 可选离心/重力配平设施（仅 HoneycombCellDeck 可开启）
    },
    // --- C. 旧存档兼容封存空腔（零免费质量/收益/容量，防旧船免费扩容） ---
    SealedLegacyVoid,
}
```

#### 单一权威接口与 `sc-cli` 共演化
- **命令扩展（`SeatCommand`）**：
  - `CreateMacroBlockBlueprint` 与 `POST /api/v2/ship_layout.preview` 新增可选 `deck_layout: Option<DeckLayout>` 字段；若仅传旧版扁平 `layout` 则经 `LegacyAdapter` 无损兼容。
  - `RefitShipInteriorFitOut` 严格只允许变更 `FixedCompartment::SpaceBay { fitout, .. }` 内的合法内饰，拒绝移动任何固定功能舱/外挂/龙骨，继续 100% 保持非龙骨局部轮流改装（`RollingZoneExterior`）特性。
  - `POST /api/v2/ship_refit.preview` 复用新模型输出精准改前→改后差量与实时报价。
- **投影与无头对等（`SeatView` + `sc-cli`）**：
  - `projection.rs` 对友方船只输出完整 `DeckLayout` + 预编译 `DeckGeometryCanvas` + 实时 `CompartmentDamageTelemetry`；对敌方船只严格裁剪内部舱格（仅暴露残骸情报破译后的外皮/外挂与已知破口！）。
  - `sc-cli state` 新增紧凑分层文本输出（`[D+1]..[D-2]` 每层单行紧凑码 + 表面装甲覆盖率 + 受损功能舱告警 + 一键修复编号），保证 Agent 与人类玩家 100% 决策对等。

---

## 3. 核心算法、物理约束与逐舱战损不变量

### 3.1 物理诚实的双通道引力与 3D 截面结构（100% `i128` / `bp` / `isqrt`）

1. **质量标定（防抽象单位混淆）**：
   - 先将各舱室/外皮/外挂的抽象质量通过版本化常数表映射为真实千克 `mass_kg: i128`（`Small ~ 10^7 kg`、`Medium ~ 2×10^8 kg`、`Capital ~ 5×10^9 kg`、`Titan ~ 2×10^11 kg`），所有中间计算使用 `checked_* i128` 并设硬上界，溢出一律拒绝蓝图。
2. **通道 A — 真实质量自引力与潮汐微梯度（`nm/s²`，软化点质量核）**：
   - 坐标以米（`cell_span_meters()`）表示，对每个舱格中心 $p$ 及其 6 面中心采样：
     $$\mathbf{d} = \mathbf{r}_j - \mathbf{p},\quad R = \operatorname{isqrt}(\mathbf{d}\cdot\mathbf{d} + \varepsilon_j^2)$$
     $$\mathbf{g}_{\text{self}}(\mathbf{p})\,[\text{nm/s}^2] = \sum_{j} \frac{66743 \cdot m_j \cdot \mathbf{d}}{10^6 \cdot R^3}$$
     $$\Delta g_{\text{tidal}}(i) = \max_{\text{faces}} \left|\mathbf{g}_{\text{self}}(\mathbf{p}_+) - \mathbf{g}_{\text{self}}(\mathbf{p}_-)\right|$$
   - **玩法意义（诚实而不造假）**：对大船与泰坦，贴近超密 `EnergyPool` / 厚甲 `CitadelBridge` 的区域会产生显著潮汐微梯度与磁-质量扰动——**微重力超精制造车间（`ShipboardComponentWorkshop`）与重矿无重力精炼厂（`HeavyOreSolarRefinery`）要求低潮汐梯度与低表观重力**，远离主质量核布置可享 **`+15%` 产率/良率加成**；紧贴聚变井则效率受损或需额外配平功耗！
3. **通道 B — 工况表观重力区划（`milli-g`，三工况：巡航 / 满推 / 战时规避）**：
   - 主火炬加速产生轴向表观重力 $a_{\text{thrust}}$（巡航态 `250–900 milli-g`，战斗满推态可达 `1,500–2,400 milli-g`）；
   - 开启 `spin_grav_ring` 的外圈蜂窝居住舱产生稳定离心重力 $\omega_\mu^2 r_\perp / 1000$（将巡航表观重力精准调平进 **`700–1150 milli-g` 人居黄金舒适区**，居住城士气与商业街创收 **`+12%`**）；
   - 舰首/外舷关闭重力配平的通高大舱与外部小艇坞在低巡航段保持 **`<= 250 milli-g` 微重力黄金带**，大宗装卸速度与小艇出击效率 **`+15%`**；
   - 尾部紧邻 `EngineRoom` 的高振动/高轴向过载区（`> 1450 milli-g`）放居住城或医院会触发**“高过载不适（舒适度 -25%）”**黄标提醒，逼迫玩家自然形成**“尾部重装动力 → 深层核心能量/弹药 → 中段蜂窝人居/兵营 → 外舷微重力货舱/机库”**的真实星舰分层美学！
4. **质心、转动惯量与三轴截面剪切应力**：
   - 计算全舰质心 $\mathbf{C} = \sum m_i \mathbf{r}_i / \sum m_i$ 与三轴转动惯量 $I_{\text{axis}} = \sum m_i |\mathbf{r}_{i,\perp} - \mathbf{C}_\perp|^2$（决定角敏捷与偏航惩罚：若动力推力合轴偏离质心超过 `15%` 舰宽，触发偏航减速告警并在蓝图显示橙色质心偏离准星 `⊕`）。
   - 沿 $X/Y/Z$ 三轴枚举每个整数切面，累加截面一侧惯性载荷与推力，先乘后除算截面利用度：
     $$U_{\text{cut}} = \left\lfloor \frac{10000 \cdot |\mathbf{F}_{\text{cut}}|}{\sum F_{\text{cap}}} \right\rfloor + \left\lfloor \frac{10000 \cdot |\mathbf{M}_{\text{cut}}|}{\sum M_{\text{cap}}} \right\rfloor$$
     跨面 `HoneycombCellDeck` 提供高抗剪，跨层 `ServiceTrunk` 提供高垂向弯矩承力；任何截面 $U_{\text{cut}} > 10000\text{ bp}$ 禁止下水（战损导致截面承力下降后，动态反求允许的**安全推力上限**，受损船必须降速保龙骨！）。

### 3.2 表面开孔率与五管网防振荡降载（`networks.rs`）

1. **表面开孔率权衡**：每块外露面面积 $A_{\text{face}} = \text{span}^2$，该面全部外部挂件占孔面积之和 $A_{\text{open}}$（不可超过 `70%` 面面积），开孔率 $q = \lfloor 10000 \cdot A_{\text{open}} / A_{\text{face}} \rfloor$：
   - 装甲质量按 $(10000 - q)/10000$ 减重，但等效面阻挡值同比例降至 $R_{\text{eff}} = R_{\text{mat}} \cdot t \cdot (10000 - q)/10000$；若命中点落在开孔区则直接由外挂基座接管抗伤！
2. **五管网与固定优先级降载梯（彻底零振荡）**：
   - 基于 3D 六邻接（同层 4 邻接 + `ServiceTrunk`/直连上下甲板）构建 **结构 / 电力 / 热量 / 供弹 / 人员** 5 套边集；
   - **电力与散热联合分配严格单趟无递归**：
     1. 确定当前健康 `EnergyPool` 可供总电（按健康度平方折减，体现受损反应堆降功率保护）与经由 `ThermalChamber → DeployableRadiatorFin` 的连通有效排热上限；
     2. 按严格固定优先级切分电力与排热预算：**① 维生与舰桥 → ② 最低安全推进（保 `LimpHome` 撤退） → ③ 散热泵循环 → ④ 偏导护盾 → ⑤ 随舰车间 → ⑥ 武器阵列**；
     3. 武器按离散档位（`100% / 75% / 50% / 25% / 0%`）取 `min(供电档, 排热档)`，彻底消除电热循环振荡！
   - **供弹直连加成与高温警示**：`OrdnanceMagazine` 到实弹/导弹外挂必须存在可达供弹路径；距离 $\le 2$ 享直供射速 `+8%`；弹药库紧贴 `EnergyPool`/`EngineRoom` 且中间无 `HoneycombCellDeck` 隔断时触发“高温殉爆风险”黄警。

### 3.3 七步穿透 × 逐舱功能性战损状态机（`damage.rs`）

战斗中每一组命中按确定性 PRNG（种子 = 战斗 ID + 回合 + 齐射序号 + 舰船 ID）与领主 `TargetRegionDoctrine` 权重，从预编译的 `HitRayTable` 抽取一条穿过三维包络的离散整数穿越路径：

```text
来袭火力 (E_in, 武器谱: 动能/热能/导弹, 穿甲值 pen)
  │
  ├─ Step 1 [Shield]    偏导护盾阵列优先吸收（需电力第④档在线；热能对盾 +20%，动能对盾 -15%）
  ├─ Step 2 [Skin]      命中最外层外露面 FaceId 表面装甲：校验重甲跳弹（armor_eff > pen * 3），
  │                     扣减 surface_hp_bp；若命中开孔区则跳入外挂基座护甲
  ├─ Step 3 [External]  同面外挂按占孔权重承伤 → 武器 <25% 离线，0% 标 InstalledPartCondition::Destroyed
  │                     并立刻停止零件维保费！导弹荚被打坏直接从权威库存扣减挂弹量！
  ├─ Step 4 [Bulkhead]  穿入最外层舱格前先扣舱壁抗剪壁垒（Honeycomb 强阻挡，OpenMegaBay 易直穿）
  ├─ Step 5 [Cell]      扣减目标舱格 compartment_hp_bp，立即激活对应功能性战损：
  │                     · EngineRoom       → 推力按健康度折减，左右不对称触发偏航减速；总安全推力 <15% 进 LimpHome，0% 禁撤退
  │                     · OrdnanceMagazine → 先按受损比例直接烧毁 space_city.ordnance_milli 储备！
  │                                          若剩余健康 <30% 且高热穿透，触发非递归殉爆事件队列：
  │                                          单库最多爆 1 次，先扣光残弹再算爆能，邻格溅射 <=35% 完整性，隔爆蜂窝墙减伤 60%
  │                     · EnergyPool       → 可供功率按 (hp/10000)^2 下跌，立刻重跑单趟优先级降载梯
  │                     · ThermalChamber   → 连通排热上限下跌，武器占空比实时下调
  │                     · SpaceBay(大舱/蜂窝) → OpenMegaBay 整格失压+货损+高伤亡；Honeycomb 局部闭锁减半伤亡；
  │                                          破口外露格直接注册为 boarding_combat.rs 合法接舷入口！
  ├─ Step 6 [Part]      绑定在该舱的 PartId 同步受损/毁损，触发可靠性实战样本积累或 Destroyed 停费
  └─ Step 7 [NextCell]  若 E_out = E_in - absorbed - deposited > 0 且外舱已被击穿 (<35% 或 OpenMegaBay)，
                        射线继续步进至下一层舱格（只有打穿外甲板，才可能伤到深埋的中间核心层！）
```

- **严格双重防呆不变量**：
  1. **严禁双重乘区损**：现有 `ShipRegionalDamageState` 的 5 大部位百分比**改为从实际舱格/外挂健康度投影派生**，战斗计算只吃实际功能折损，绝不再二次乘 5 区百分比！
  2. **100% 人口与库存守恒**：舱内人员死亡/撤离/被俘按来源桶 + 最大余数法分配，强制 `事前 = 存活 + 撤离 + 被俘 + 死亡`；弹药、货物、小艇仅从单一权威库存扣减一次，绝不重复扣减。

### 3.4 沉浸式视觉优先蓝图 UI 规范（`web/js/ship_blueprint_ui.js` + `ship_deck_svg.js`）

#### 核心视觉原则：**“80% 画布与插画 · 20% 关键仪表 · 0 满屏说明书”**
1. **双层混合渲染管线（零错位保证）**：
   - **底层（AI 离线精绘静态无字底图 `.webp`）**：通过 `image-generator` 离线生成 10 张正交俯视深空干船坞工程底图（`Small` 1 张、`Medium` 2 张、`Capital` 3 张、`Titan` 4 张），仅呈现船体装甲外廓流线、主龙骨暗影与船坞氛围灯光，**绝不在底图里画死格子线或文字**；
   - **中层（模块精绘贴图 + Rust 唯一规范几何）**：Rust `POST /api/v2/ship_layout.preview` 下发统一 `viewBox`、每格归一化矩形、外露面边带路径与外挂锚点；每个舱格正中通过 SVG `<image>` + `<clipPath>` 严丝合缝贴入对应的 **256×256 模块彩图**（共 ~24 张：6 类固定重工程舱、10 类高频内饰、8 类外部挂件），图片加载异常时自动优雅降级为程序化矢量图标；
   - **顶层（动态状态叠加层）**：
     - 表面装甲 = 外露边缘的**分色厚实装甲条**（动能冷钢 / 热能熔金 / 隐身暗紫）；偏导护盾 = 船壳外缘青蓝光弧；外部挂件 = 沿外露法线方向探出船舷的**挂架插画徽标与扇形射界虚线**；
     - 封闭核心格在玩家切换至「表面」或「外挂」画笔时，直接覆上**暗纹锁图标（🔒）**，合法位置则柔和呼吸发光，**不用读任何一行字就知道哪里能装、哪里不能装**！
2. **三步直觉操作心流（3 秒看懂怎么装）**：
   - **顶栏**：4 船壳图标切换 + 6 角色一键模板图标 + **仅 4 个核心数值灯（⚡电力余量 / ❄散热余量 / 🧱结构裕度 / 💰估值与毛利）**；
   - **左侧三域精简图册**：仅 3 个大图标页签（`🛡 表面` / `🎯 外挂` / `🏗 内舱与内饰`），下方直接排布**大图图标方格**（悬停才出 1 句核心参数气泡），配两颗效率开关：`⇄ 左右对称镜像（默认开）` 与 `🖌 一键包覆本层外皮`；
   - **右侧电梯式分层面板**：像大楼电梯按钮一样纵向排列 `D+1 顶甲板` / `D0 核心层` / `D-1 底甲板`（旁附微型全舰侧剖缩略图，实时标出哪一层有红警或战损火点！），下方配 4 颗滤镜小图标（`🔧 装配` / `🧲 引力带` / `⚡ 能流热流` / `💥 实船战损`）；切层时锁定当前 `(x, y)` 十字准星与跨层竖井高亮，永不迷航！
   - **折叠冗余信息**：所有造价分项、物理约束公式日志、三买家报价明细与完整参数表全部折叠在底部/侧边 `<details class="v2-fold">` 抽屉里（默认收起）；出现红线时只在右上角弹出紧凑的 **⚡ 一键修复胶囊（最低造价 / 最高生存 / 最少改动）**。
3. **造船与实船战损/改装 100% 共享同一套蓝图画布**：
   - 五页签舰船剖面台（`ship_cutaway_tabs_ui.js`）直接复用 `ship_deck_svg.js`：查看战损时点战报直接跳到被击穿的那一层甲板，焦黑破洞、漏弹红闪、断电暗区与跳帮突入箭一目了然；停港改装 `FitOut` 时，固定重工程舱自动暗化锁定，只让 `SpaceBay`（大舱/蜂窝）高亮可换装！

---

## 4. 决策日志（Decision Log）

| 决策项 | 采纳方案 | 否决方案 | 核心理由 |
|---|---|---|---|
| **泰坦层数** | 4 层 60 格（`z=+1,0,-1,-2`） | 5 层 75 格 | 4 层已具备 2 层共 6 格纯封闭核心与 94 块外露面，同时减少 20% 格子填表负担与底图资产数量，并原位保住 `#15`。 |
| **自引力算法** | 真实软化牛顿自引力（`nm/s²`）+ 工况表观重力（`milli-g`）双通道 | 单一夸张自引力伪造 `1.5g` | 遵循硬科幻物理诚实原则，既体现泰坦质量潮汐对微重力工业的真实影响，又用火炬推力/离心环合理塑造人居与装卸重力带。 |
| **战损汇总关系** | 5 大 `DamageRegion` 仅作逐舱战损的只读投影 | 逐舱战损与 5 区系数并行相乘 | 防止“双重扣血/双重降效”导致巨舰失衡暴毙，同时无缝兼容既有 `LimpHome` 与 UI 汇总条。 |
| **旧存档兼容** | 旧船新增层默认 `SealedLegacyVoid` | 自动填满免费空间舱 | 严防旧档白嫖 2–3 倍容量与破坏经济/人口守恒。 |
| **美术对齐方式** | 无字正交 AI 底图 + Rust 单一 `viewBox` + SVG `clipPath` 贴模块图 | 把格子线画进底图或 CSS 绝对像素硬凑 | 100% 消除不同分辨率与 DPI 下的热区错位，且缺图时无缝降级矢量图标。 |

---

## 5. 供 Wave 2 红队对抗审查集中爆破的开放风险

请红队审查方（Party A 自我对抗 + Party B Codex `effort=high`）围绕以下高危边界进行无情攻击：
1. **三域自由度 × 经济/造价/工时与 7 大车间 `part_bom` 的映射**：新增 `SurfaceMount`、`ExternalMount`、`ServiceTrunk`、`OrdnanceMagazine` 后，如何映射回现有 7 大组件车间（推进/动力/船体/武备/电子/热控/居住）、试车台 SKU 绑定与 `InstalledPartCondition` 维保计费，而不引入套利漏洞或把单舰零件清单撑爆到上百件拖慢月结？
2. **多甲板 `SpaceBay` 的人口/容量标定与“越大船越划算”不变量**：`Capital` 从 12 格涨到 36 格、`Titan` 从 16 格涨到 60 格后，现有 `habitat_persons_per_cell`（大格 10 万、泰坦 80 万）与 `mass_scale` 若直接套用到 36/60 格会发生 3×–4× 数值爆炸！精确的重标定公式是什么？
3. **3D 射线战损与现有 `military.rs` 每日海战循环的性能与语义耦合**：现有 `military.rs` 一次大战可能有数十艘舰交火，每次齐射走 7 步 3D 射线 + 五管网重算，如何在百舰虫潮混战下保住 100 年压测 `P95 < 7.48ms/天`？
4. **跨格宏块（`span_rows × span_cols`）与 `FaceId`/`SocketId` 的交互边界**：当一个 `2×2` 大舱覆盖 4 个格子、占据 4 块外露边时，表面装甲/外挂是挂在单个底层原子格面上还是挂在宏块面上？改宏块跨度时已贴的表面/外挂如何处理才不丢数据、不报诡异错？
5. **UI 上“顶/底面外露”与“侧舷面外露”的交互冲突**：在俯视 2D 蓝图上，顶甲板（`D+1`）的每个外缘格同时拥有“顶盖面（`Dorsal`）”和“侧舷面（`Port`/`Starboard`/`Fore`）”，玩家点一格时怎么不糊涂地分辨自己是在贴顶甲还是侧甲、挂背炮还是舷炮？
