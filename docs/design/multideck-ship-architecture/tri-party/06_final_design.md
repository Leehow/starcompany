# StarCompany 多甲板三维舰船架构、三域解耦、物理微重力区划、逐舱战损与视觉优先蓝图 UI — 最终定稿 (Stage 6 Final Design)

> **流程状态**：已完成 `standard` 档完整双盲跨模型流程（Party A 主代理 × Party B Codex `gpt-6.3-astra`：`Wave 1 盲写初稿` → `Stage 4 融合初稿` → `Wave 2 高强度盲对抗红队审查` → `Stage 6 100% 阻断项闭环定稿`）。
> **核心原则**：100% 纯整数确定性 Rust 内核（0 浮点、0 `HashMap`）｜0 前端玩法数学｜`sc-cli` 与 Web UI 同源｜100% SFC 资金与 `OriginCohort` 人口守恒｜全原创星海世界观。

---

## 1. 红队审查全量闭环矩阵（Review Closure Matrix）

双方 Wave 2 红队共识别 **11 项 `BLOCKER`**、**10 项 `MAJOR`**、**3 项 `MINOR`**，以下 **100% 全部闭环**，无任何遗留阻断项：

| 缺陷编号 | 来源 | 级别 | 核心问题摘要 | 最终闭环裁决与落地修复 |
|---|---|---|---|---|
| **B1** | Codex | `BLOCKER` | 实船布局/战损/人口/维保实际存在 `ledger.rs` 的 `AssetRegistry`（而非 `ShipInstance`），且现命令名为 `DesignMacroBlockBlueprint` | **Accepted & Fixed**：沿用 `BlueprintV2` 存设计态、`AssetRegistry` 按 `ShipId` 存实船多甲板覆盖/战损/子账；统一由升级版 `resolve_ship_macro_state` 读取；保留 `DesignMacroBlockBlueprint` 命令名，旧 `layout` 与新 `deck_layout` 互斥，同步 `schema_catalog()` 与 `sc-cli`。 |
| **B2** | Codex | `BLOCKER` | 旧 Titan `#15` 连 5 格而新六邻接只连 1 格；`SealedLegacyVoid` 可能误遮挡旧顶面或充当免费装甲 | **Accepted & Fixed**：旧档旧船显式标记 `LegacyTopologyV1`，冻结其历史邻接边、外露面、弹道深度与经济参数；`SealedLegacyVoid` 禁止参与包络外露判定、承伤、承力、占员与管网；增加加载→迁移→保存→重载幂等金样测试。 |
| **B3** | Codex | `BLOCKER` | `military.rs` 已先算 `pen/(pen+armor)` 与跳弹，再进七步穿透会双重扣甲且丢失入射谱 | **Accepted & Fixed**：将海战内核拆为两段：① 命中/近防/电子战产出 `HitPacket { target, channel, pen, energy_submilli, arc, ordinal }`；② `ship/damage.rs::resolve_hit_packet` 独占护盾、局部装甲、重甲跳弹与穿透，现役海战与 `simulate_fleet_duel_score` 共用同一函数。 |
| **B4** | Codex | `BLOCKER` | 弹药与 `OriginCohort` 为全舰总账、无分舱位归属；`military.rs` 另有独立船体伤亡逻辑会导致重复扣减 | **Accepted & Fixed**：建立按格索引的 `cell_ordnance_milli` 与 `cell_cohorts` 子账（硬不变量 `Σ子账 == 全舰权威总账`）；所有战斗损伤通过原子化 `DamageDelta` 单次结算并接管旧船体伤亡路径（沉舰仅结算剩余存活者），每次提交校验双守恒。 |
| **B5 / A2** | 双盲共识 | `BLOCKER` | 94 面片 + 22 外挂若每项建 `ShipInstalledPartRecord` 会撑爆存档/月结；若同 SKU 仅存一条记录则毁 1 座炮误停 8 座维保 | **Accepted & Fixed**：设计态生成 `Mount/Block → (component_id, revision, weight)` 绑定；实船仅存紧凑几何血量数组；月结与 `installed_parts` 保持按 **7 大车间 SKU 聚合组**，记录 `active_units / damaged_units / destroyed_units`，按 `active_units / total_units` 精确比例计费与停费。 |
| **B6** | Codex | `BLOCKER` | 单趟全局预算忽略孤立电网断路，且未先保障反应堆辅助/冷却泵自持电力 | **Accepted & Fixed**：六邻接按连通分量分别校验供电与排热；每连通子网先预留反应堆辅助与冷却泵自持预算，再沿路径剩余容量依次分配（维生→低推→护盾→车间→武器），按离散档位 + 滞回阈值联合升降档，杜绝断路误供电与震荡。 |
| **B7** | Codex | `BLOCKER` | `LimpHome` 撤退阈值（`<=1200 bp`）与跳帮条件存在多头裁决 | **Accepted & Fixed**：抽象唯一 `MobilityState`（合并结构安全推力、实际可用推力与 `<=1200 bp` 断腿锁定，保留龙骨保命规则）；破口只提供 `boarding_combat.rs` 候选突入点（仍须过近防/压制门禁）；同步改造 `step_dockyard_regional_repairs_for_ship` 按实件修复后重投影 5 区。 |
| **A1 / M1** | 双盲共识 | `BLOCKER` | 格数扩容至 `6/18/36/60` 若直接套用旧单格人口/质量/BOM 会导致 3×–4× 数值爆炸 | **Accepted & Fixed**：以旧版同尺度基准为锚，采用 `Q_new = Q_old × N_old / N_new` 重标定单格容量/质量/工时（见 §3.1 标定表），全舰汇总后统一量化至 `1k`；表面装甲+外挂划定为总造价 `25%–35%`，保证新旧同级参考舰总造价/工时/总人口偏差在 `±10%` 内。 |
| **A3** | Party A | `BLOCKER` | 百舰虫潮每发齐射重算 3D 管网与截面应力会打穿 100 年压测性能预算 | **Accepted & Fixed**：命中期只扣紧凑栈/固定数组血量与库存、仅置 `dirty_networks = true`；**每场海战每回合末每船最多重算 1 次**管网与安全推力，使用定长 `[u16; 60]` 栈缓冲零堆分配；压测同步考核全局 P95 (`<7.48ms/日`) 与战斗日 P99。 |
| **A4 / M7** | 双盲共识 | `BLOCKER` | 俯视 2D 蓝图上顶/底/侧外露面共存（尤其 1 层 `Small` 同时露顶与底），点击存在方向歧义 | **Accepted & Fixed**：外露侧边由 18px 独立外沿边带热区负责（`Port/Starboard/Fore/Aft`）；格中央仅控制顶/底盖，并配紧凑平面切换钮（多甲板顶层默认 `背甲板 Dorsal`、底层默认 `腹甲板 Ventral`、中夹层自动锁定仅亮侧边；1 层 `Small` 可一键切 `顶盖/腹底`）；Rust 端下发精确 `FaceId` 与去重镜像目标，装饰层 `pointer-events="none"`，热区误差 `<=2 CSS px`。 |
| **M2** | Codex | `MAJOR` | 刚体匀加速时舰首舰尾轴向表观加速度相同，不能靠“关掉舰首离心环”抵消推力 | **Accepted & Fixed**：区分 **滑行/停泊（`0g`）**、**巡航加速（`250–700 milli-g`）**、**战时满推（`1200–2200 milli-g`）** 三工况，按正交向量合成 `|a_app| = isqrt(a_thrust² + a_spin²)`；离心环用于在**滑行/低推巡航态**把蜂窝居住城拉入舒适带，无旋转大舱在滑行/低推期天然享真微重力；尾部振动单独建模为邻近 `EngineRoom` 机械噪振系数。 |
| **M3** | Codex | `MAJOR` | 开孔率既缩装甲厚度又按概率跳过装甲，造成二次重复削弱 | **Accepted & Fixed**：采用**局部命中区模型**——装甲质量按 `(10000 - q)/10000` 计重；命中实体装甲区时按**完整厚度**抗伤，命中开孔区（概率 `q`）时直接命中外挂基座，杜绝双重折减！ |
| **M4** | Codex | `MAJOR` | 多座相邻弹库同时殉爆可能突破单格 `35%` 溅射上限或空库重复引爆 | **Accepted & Fixed**：按 `(battle_id, round, target_cell)` 聚合本回合所有次生殉爆伤害并统一硬截断于 **`<= 3500 bp`**；爆能仅来自本次实际销毁的残弹量；次生伤害严禁递归触发新殉爆。 |
| **M5 / A5** | 双盲共识 | `MAJOR` | 跨格宏块（`2×2`）与底层原子格面片/挂件的编辑、缩放和失压去重语义不明确 | **Accepted & Fixed**：`BlockId` 管内部骨架与 `FitOut`（整舱失压事件按 `BlockId` 去重）；`CellId: u8` 管局部损伤；`FaceId = (CellId, Dir6)` 永远锚定底层原子格；缩放或替换宏块时，所有冲突挂件列入明确拆卸清单返回确认，绝不静默丢件。 |
| **M6 / A6** | 双盲共识 | `MAJOR` | 既有内饰预设会误改外部散热/近防，`ship_pitch` 存在评估不一致，玩家易混淆固定舱与可改舱 | **Accepted & Fixed**：统一 `validate_refit_delta` 守门所有玩家/AI/行商/跨代改装入口——停港快改严格仅限 `SpaceBay.fitout`，跨代改装独立核验固定件替换且必须从合并后布局重算评估；UI 用**深钢铆钉实线框（固定重舱）** vs **青色虚线卡槽（可改空间舱）**直观区分。 |
| **A7** | Party A | `MAJOR` | `ServiceTrunk` 若强必须，会挤压小/中型船格子 | **Accepted & Fixed**：上下相邻甲板默认支持基础直连（带 `10%` 跨层损）；`ServiceTrunk` 为可选强化结构（0% 跨层损 + `+40%` 垂向抗剪 + 跨层快速抢修/陆战增援通道）。 |
| **JSON 持久化** | Codex §4 | `MAJOR` | `BTreeMap<FaceId, _>` 结构体键无法被 `serde_json` 直接序列化为 JSON object | **Accepted & Fixed**：所有以结构体为键的 `BTreeMap` 统一使用项目既有 `map_as_vec` 序列化为排序键值数组，反序列化时显式拒绝重复键！ |
| **裁剪与精简** | 双盲共识 | `MINOR` | 裁掉“单面拆 1 大/2 轻基座”、连续 `ω` 滑条、凹形包络与列表全舰预览重算；`CellId` 保持 `u8` (`m1`)；区分舒适区 `650–1250` 与奖励区 `700–1150 milli-g` (`m2`)；操作步数改为实测目标 (`m3`) | **Accepted & Fixed**：每外露面固定 **1 个清晰外挂槽 `SocketId = FaceId`**（以复合轻型组件如“双联近防+传感器荚”满足轻装搭配）；`spin_grav_ring: bool` 一键开关；`CellId = u8`；列表仅传摘要，选中舰才下发详图与改装预演。 |

---

## 2. 最终架构与三维多甲板契约

### 2.1 四级船壳有限三维甲板拓扑（`crates/sc-core/src/v2/ship/geometry.rs`）

坐标系：`x` 舰首 (`0`) → 舰尾 (`rows-1`)，`y` 左舷 (`0`) / 中轴 (`1`) / 右舷 (`2`)，`z` 甲板垂向层（正值向上/背，负值向下/腹）。`CellId = u8`（`0..60`，100% 兼容既有 `BTreeMap<u8, FitOutKind>`）。

| 船壳档位 (`BlockChassisTier`) | 甲板层数 | `z` 层级序列（自顶向下） | 每层尺寸 | 原子格总数 | 真空外露面数 `FaceId` | 全六面封闭核心格（绝对禁表面/外挂） | 编号兼容锚点 |
|---|---:|---|---|---:|---:|---:|---|
| **`Small`**（小型） | **1 层** | `[0]` 主甲板 | `2 × 3` | **6** | **22** | **0** | `0..5` 原位不变 |
| **`Medium`**（中型） | **2 层** | `[+1, 0]` 上甲板 / 主甲板 | `3 × 3` | **18** | **42** | **0**（中轴仅单面露顶/底） | `z=0` 留 `0..8`；`z=+1` 为 `9..17` |
| **`Capital`**（大型主力） | **3 层** | `[+1, 0, -1]` 顶甲板 / **核心中层** / 底甲板 | `4 × 3` | **36** | **66** | **2 格**（`z=0`: `(1,1)`、`#4` 与 `(2,1)`、`#7`） | `z=0` 留 `0..11`；`z=+1` 为 `12..23`；`z=-1` 为 `24..35` |
| **`Titan`**（泰坦舰城） | **4 层** | `[+1, 0, -1, -2]` 穹顶层 / **上核心层** / **下核心层** / 龙骨底层 | `5 × 3` | **60** | **94** | **6 格**（`z=0,-1`: `(1..=3, 1)`） | `z=0` 留 `0..14`；`#15` 原位留给 `(2,1,-1)`；其余按 `(z,x,y)` 跳号顺排 |

**不可违背的 5 条几何铁律（Rust `geometry.rs` 硬拦截）**：
1. **外露唯一判定**：`FaceId { cell, dir: Dir6 }` 为合法外露面 **当且仅当** 邻格 `cell + Δ(dir)` 落在包络之外；
2. **中夹核心铁壁**：`exposed_dirs(cell).is_empty()` 的全封闭格（`Capital` 2 格、`Titan` 6 格）**严禁任何表面模块与外挂模块**；
3. **推进尾流净空**：`EngineRoom` 必须占据拥有 `Aft` 外露面的舰尾末排格，且其 `Aft` 面不可挂其他冲突外挂；
4. **脊柱发射轴线**：`SpinalEmitter` 仅可挂于中轴（`y=1`）`Fore` 外露面，且其后方须串联 `>=1` 格 `EnergyPool` / `OrdnanceMagazine` / `ServiceTrunk`；
5. **破舱不生面**：战损穿透外层舱室仅开放弹道穿透路径与跳帮破口，绝不赋予内层格任何新建表面/外挂资格。

### 2.2 模块目录与单源数据落位（符合真实 `AssetRegistry` 与 `serde_json` 契约）

```text
crates/sc-core/src/v2/ship/
├── mod.rs          // 公共导出 + LegacyTopologyV1 无损适配器（幂等金样校验）
├── layout.rs       // DeckLayout, BlockId, CellId(u8), FaceId, SurfaceMount, ExternalMount, FixedCompartment
├── geometry.rs     // 4级拓扑、外露面/封闭核心、归一化 SVG viewBox/热区/锚点、对称镜像目标表
├── physics.rs      // 重标定容量/质量、软化自引力(nm/s²)、三工况正交表观重力(milli-g)、质心/惯量/三轴截面
├── networks.rs     // 共享邻接+掩码的 5 管网、按连通分量自持优先降载梯与滞回档位
├── damage.rs       // HitPacket 独占承伤、局部开孔命中、7步穿透、分舱库存/人口子账原子扣减、非递归殉爆、5区只读投影
└── diagnose.rs     // 局部硬约束初筛 → 完整重算 → 最多返回 3 个非重复可行修复方案（低价/生存/少改）
```

**权威存储落位（闭环 B1 & JSON 序列化约束）**：
- **设计态**：`BlueprintV2` 新增 `#[serde(default)] pub deck_layout: Option<DeckLayout>` 与运行期只读缓存 `#[serde(skip)] pub compiled: Option<Arc<CompiledBlueprint>>`（设计保存时编一次，日循环 0 重算）。
- **实船态**：沿用 `ledger.rs` 中 `AssetRegistry` 按 `ShipId` 索引的实船映射表，新增 `ship_deck_states: BTreeMap<ShipId, ShipDeckRuntimeState>`，内部存储：
  - `layout_override: Option<DeckLayout>`（停港改装 `FitOut` 变更时更新）；
  - `cell_hp_bp: Vec<u16>`（长度 `6/18/36/60`）、`face_hp_bp: Vec<(FaceId, u16)>`、`mount_hp_bp: Vec<(FaceId, u16)>`（**全部用 `map_as_vec` / 排序 `Vec` 序列化，反序列化严拒重复键**，零 `serde_json` 结构体键故障）；
  - `shield_pool_milli: i64`、`cell_ordnance_milli: Vec<i64>`（`Σ == supply_hold.ordnance_milli`）、`cell_cohorts: BTreeMap<CellId, Vec<ShipOriginCohort>>`（`Σ == ship_cohorts`）；
  - `mount_sku_bindings`（记录每类安装位对应的 `component_id@rev`，月结按 **7 大车间 SKU 聚合组** 精确按 `active_units / total_units` 扣维保费，单舰 `installed_parts` 保持 `7–14` 条紧凑记录）。
- **三域核心枚举**：
  - **模块表面 `SurfaceMountKind`**（6 类）：`CompositeKineticArmor`（复合动能甲）、`AblativeThermalArmor`（烧蚀热能/抗虫甲）、`DeflectorShieldEmitter`（偏导护盾阵列）、`StealthEcmSkin`（隐身吸波蒙皮）、`ReactiveSpallLiner`（反应式导弹/破片防壁）、`BareReinforcedHull`（基础裸壳）。
  - **模块外部 `ExternalMountKind`**（8 类，每外露面固定 1 清晰槽 `SocketId = FaceId`）：`HeavyRailTurret`（重电磁炮塔）、`SpinalEmitter`（脊柱超炮发射口）、`ThermalLanceBattery`（高能烧灼热能炮阵）、`MissileSalvoPod`（外挂导弹荚舱）、`PointDefenseCluster`（双联密集近防阵）、`ExternalCraftDockRack`（小飞船/登陆艇/护航无人机外挂坞）、`DeployableRadiatorFin`（外置展开式液滴散热鳍）、`LightReconPdPod`（轻型传感器+点防复合荚）。
  - **内部固定功能舱 `FixedCompartment`**（下水永不移动，支持 `BlockId` 跨 `1×2/2×1/2×2` 同层宏块）：
    - **固定重工程舱（6 类，不可停港改行，只可进坞同功能升级换件）**：`EngineRoom { is_auxiliary_backup }`（动力室，支持独立备用推进）、`EnergyPool`（能量池/聚变堆）、`ThermalChamber`（主散热室）、`OrdnanceMagazine`（主弹药库）、`CitadelBridge`（中央装甲舰桥）、`ServiceTrunk`（跨层能源/热管/升降主竖井，0% 跨层损 + `+40%` 垂向抗剪）；
    - **固定骨架可变内饰舱（2 类，骨架锁定，`FitOut` 停港随时可秒改）**：`SpaceBay { shell: OpenMegaBay | HoneycombCellDeck, fitout: Option<FitOutKind>, spin_grav_ring: bool }`；
    - **旧档封存空腔**：`SealedLegacyVoid`（仅旧档兼容，不参与包络、承伤、承力、占员与收益）。

---

## 3. 核心纯整数物理、微重力区划与逐舱战损规范

### 3.1 防数值爆炸的重标定基线（闭环 A1 / M1）

以现有 `6/9/12/16` 格参考船为锚点，按格数倍率重标定单格容量与结构基数（全船求和后统一量化至 `1k`），同时规定**表面装甲 + 外部挂件**总计占参考船造价与质量的 `25%–35%`：

| 船壳档位 | 旧格数 → 新格数 | 新单格居住容量 (`CivilianHabitatCity`) | 新单格陆战容量 (`HeavyMarineBarracks`) | 新单格基础执勤船员 | 典型全舰人口范围（不变！） | 典型工期尺度（不变！） |
|---|---:|---:|---:|---:|---|---|
| `Small` | 6 → 6 | `1,000` (`1k`) | `1,000` (`1k`) | `500` | `2k–4k` | 数月 |
| `Medium` | 9 → 18 | `6,000` (`6k`) | `1,000` (`1k`) | `1,000` | `2.4万–5万` | 数年 |
| `Capital` | 12 → 36 | `33,000` (`3.3万`) | `7,000` (`7k`) | `1,800` | `20万–50万` | 十几年 |
| `Titan` | 16 → 60 | `215,000` (`21.5万`) | `40,000` (`4万`) | `5,500` | `150万–500万+` | 百年级 |

> **大船性价比硬门禁**：同科技、同装载率下，`Capital / Titan` 的单位泊位日净收益、有效表面防护面积、深层核心平均穿透深度与火力/造价比必须严格优于前一级（源于平方-立方容积经济、聚变规模效率与深层核心保护，严禁直接写死船级免伤系数）。

### 3.2 物理诚实的双通道引力、刚体三工况与三轴截面应力（闭环 M2）

1. **真实质量自引力与潮汐梯度（`nm/s²`）**：
   - 将抽象质量按版本化常数映射至真实千克 `mass_kg: i128`（`Small ~ 10^7`、`Medium ~ 2×10^8`、`Capital ~ 5×10^9`、`Titan ~ 2×10^11 kg`），所有中间计算使用 `checked_* i128`。
   - 对每个舱格中心及 6 面中心采样（同底盘预计算距离核）：
     $$\mathbf{d} = \mathbf{r}_j - \mathbf{p},\quad R = \operatorname{isqrt}(\mathbf{d}\cdot\mathbf{d} + \varepsilon_j^2),\quad \mathbf{g}_{\text{self}}(\mathbf{p}) = \sum_j \frac{66743 \cdot m_j \cdot \mathbf{d}}{10^6 \cdot R^3}$$
     $$\Delta g_{\text{tidal}}(i) = \max_{\text{faces}} \left|\mathbf{g}_{\text{self}}(\mathbf{p}_+) - \mathbf{g}_{\text{self}}(\mathbf{p}_-)\right|$$
   - **玩法作用**：高密 `EnergyPool` / 重装甲核附近潮汐梯度高——**精密部件车间（`ShipboardComponentWorkshop`）与重矿无重力精炼厂（`HeavyOreSolarRefinery`）远离主质量核（低潮汐梯度区）享 `+15%` 良率/产率加成**！
2. **三工况正交表观重力（`milli-g`）**：
   - 明确区分三大工况：**滑行/停泊态（`a_thrust = 0`）**、**常态巡航态（`a_thrust = 250–700 milli-g`）**、**战时满推态（`a_thrust = 1200–2200 milli-g`）**；
   - 开启 `spin_grav_ring: bool` 的 `HoneycombCellDeck` 提供正交离心分量 `a_spin = ω_μ² · r_⊥ / 9_806_650_000`（稳态约 `900 milli-g`），合成表观重力严格按正交向量范数计算：`g_app = isqrt(a_thrust² + a_spin²)`；
   - **空间区划乐趣**：
     - 滑行/低推巡航时：未开启离心环的 `OpenMegaBay` 与 `ExternalCraftDockRack` 天然处于 **`<= 250 milli-g` 真微重力黄金带**（装卸/精炼/小艇出击 `+15%`）；开启 `spin_grav_ring` 的蜂窝居住城/医院/商业街稳定落入 **`700–1150 milli-g` 奖励舒适带**（士气与商街收入 `+12%`，`650–1250 milli-g` 为可接受带）；
     - 紧邻 `EngineRoom` 的舱室叠加**独立尾部机械噪振与推力剪切惩罚**（居住城紧贴动力室舒适度 `-25%`），自然引导玩家把动力室留给舰尾、核心能量/弹药埋进中夹深层、人居居中段蜂窝、货舱/机库/精炼放前部与外舷微重力区！
3. **质心偏置与三轴截面应力**：
   - 计算质心 $\mathbf{C}$ 与三轴转动惯量 $I_{\text{axis}}$（推力轴偏心 `>15%` 舰宽触发偏航减速告警并在蓝图显示质心准星 `⊕`）；
   - 沿 $X/Y/Z$ 切面做先乘后除的截面拉压/剪切/弯矩校验 $U_{\text{cut}} \le 10000\text{ bp}$；战损后动态反求**结构安全推力上限**。

### 3.3 局部开孔模型与按连通分量的自持降载管网（闭环 M3 / B6 / A3）

1. **局部命中区开孔模型（零双重削弱）**：
   - 外露面面积 $A_{\text{face}} = \text{span}^2$，该面单个外挂占孔率 $q = \lfloor 10000 \cdot A_{\text{open}} / A_{\text{face}} \rfloor$（上限 `6500 bp`）。
   - 表面装甲质量按 `(10000 - q)/10000` 减重；**实战命中该面时，以 `q` 概率直接命中外挂基座，以 `1 - q` 概率命中完整厚度的实体表面装甲**——绝不对剩余装甲再乘 `(1 - q)`！
2. **连通分量自持优先管网（零断路供电、零振荡）**：
   - 共享一套定长静态邻接表（6 邻接 + `ServiceTrunk` 无损标记，普通上下甲板跨层带 `10%` 损耗）；
   - 每个连通电/热分量独立求解：**Step 0 预留反应堆辅助与主散热泵自持功耗**（无法自持则该分量反应堆保护性降档）→ **Step 1 按固定优先级沿路径残量分配**：`① 维生与舰桥 → ② 最低保命推进 → ③ 偏导护盾 → ④ 随舰车间 → ⑤ 武器阵列`；
   - 武器按离散五档（`100% / 75% / 50% / 25% / 0%`）取 `min(供电可达档, 排热可达档)`，升降档设滞回阈值（降档即刻生效，升档需额外 `+10%` 裕度），并在**每回合末每船最多批量重算 1 次**（使用栈上定长数组 `[u16; 60]`）。

### 3.4 两段式海战与七步穿透逐舱功能战损（闭环 B3 / B4 / B7 / M4）

- **段 1（`military.rs` 命中分配）**：保留舰队命中率、电子战、舰队防空近防网与敌方残骸矛/盾克制倍率，不再做装甲减伤与跳弹，直接输出确定性 `HitPacket { target, channel, pen, energy_submilli, arc, ordinal }`；
- **段 2（`ship/damage.rs::resolve_hit_packet` 独占承伤）**：
  1. `Shield`：若护盾池 `> 0` 且处于第 ③ 档供电在线，按武器谱吸收（热能对盾 `+20%`，动能 `-15%`）；
  2. `Skin / Aperture`：按 `TargetRegionDoctrine` 权重从预编译 `HitRayTable` 抽取来袭外露面 `FaceId`；按开孔率 `q` 判定击中实体装甲（完整厚度 + `armor > pen * 3` 重甲跳弹 + 扣 `face_hp_bp`）或击中外挂基座；
  3. `External`：外挂承伤 → `<25%` 离线、`0%` 标该安装位 `Destroyed`（月结按 SKU 组自动扣减 `active_units` 停费！）；导弹荚受损按比例原子扣减对应格挂弹库存；散热鳍受损直降排热上限；小艇坞受损削减登陆/护航艇出击；
  4. `Bulkhead`：穿透舱壁（`HoneycombCellDeck` 高抗剪吸收，`OpenMegaBay` 脆性直穿）；
  5. `Cell`：扣减 `cell_hp_bp[c]` 并产出原子 `DamageDelta`：
     - **`EngineRoom`**：按剩余健康折减推力、左右推力不对称产生偏航减速；汇总至唯一 `MobilityState`（合并结构安全推力上限），总有效推力 `<= 1200 bp` 触发断腿禁撤退，`1201..=2500 bp` 触发 `LimpHome` 返航（若装有独立 `is_auxiliary_backup: true` 应急动力室可在主引擎毁损时保住 `15%` 撤退能力！）；
     - **`OrdnanceMagazine`**：按受损比例**原子扣除 `cell_ordnance_milli[c]` 并同步扣全舰 `supply_hold.ordnance_milli`**；若健康 `<30%` 且受高热穿透且残弹 `>0`，入队非递归殉爆事件——先清零残弹算爆能，对邻格次生伤害按 `(battle_id, round, target_cell)` **聚合硬截断 `<= 3500 bp`**，蜂窝隔墙减伤 `60%`，次生伤绝不再诱发殉爆；
     - **`EnergyPool`**：供电能力按 `(hp/10000)²` 下跌，标记 `dirty_networks = true`；
     - **`ThermalChamber`**：排热泵送能力按健康度下跌，标记 `dirty_networks = true`；
     - **`SpaceBay`（大舱/蜂窝）**：按 `BlockId` 去重触发失压与货损；按 `cell_cohorts[c]` + 最大余数法精确分摊阵亡/撤离/被俘，**100% 守恒 `OriginCohort`**；破口外露格注册为 `boarding_combat.rs` 候选接舷入口；
  6. `NextCell`：若剩余穿透能量 `E_out > 0` 且外格已被击穿（`<35%` 或 `OpenMegaBay`），继续沿射线贯入内层下一格（中夹核心层天然享有外甲板 + 表面甲 + 外舱三层硬掩护！）；
  7. **五区只读投影**：每回合末把实际舱格/外挂完整性投影回 `ShipRegionalDamageState` 五区百分比供既有 UI/AI 读取，**绝不二次乘区损**；进坞大修 `step_dockyard_regional_repairs_for_ship` 改为修复实际受损面/外挂/舱格并重投影。

---

## 4. 沉浸式视觉优先蓝图 UI 与美术资产管线（闭环 A4 / M7 / UI 低文字目标）

### 4.1 布局草图与“3 秒上手”极简信息层级

```text
+---------------------------------------------------------------------------------------------------+
| [船壳4图标: 6/18/36/60格]  [6角色一键模板图标]          [⚡电余量] [❄热余量] [🧱结构] [💰估值/毛利] |
+---------------------+--------------------------------------------------------+--------------------+
| 左侧: 三域视觉图册    | 中央主舞台: 沉浸式甲板俯视工程蓝图画布 (占屏 65%+)        | 右侧: 电梯式层切器  |
| [🛡表面][🎯外挂][🏗舱] |  ┌─ 顶部快捷条: [顶盖/腹底/舷侧] [⇄镜像:开] [🖌包覆本层] ─┐  | ┌────────┐ [侧剖] |
|                     |  │  [底层: 无字正交船坞工程蓝图底图 .webp]              │  | │D+1 顶层│  ■■■  |
|  ┌────┐  ┌────┐     |  │     ▼ 外沿18px粗装甲边带 & 外探炮塔/小艇挂架          │  | ├────────┤       |
|  │插画│  │插画│     |  │    ╔══════╦══════╦══════╗                           │  | │D0 核心 │  ■★■  |
|  │动能甲│  │护盾阵│    |  │  ◀ ║ [图] ║ [图] ║ [图] ║ ▶  (每格居中贴彩图+2字标) │  | ├────────┤       |
|  └────┘  └────┘     |  │    ╠══════╬══════╬══════╣     (封闭内格选外挂显🔒暗纹)│  | │D-1 底层│  ■■■  |
|  ┌────┐  ┌────┐     |  │  ◀ ║ [图] ║ [🔒] ║ [图] ║ ▶                          │  | └────────┘       |
|  │插画│  │插画│     |  │    ╚══════╩══════╩══════╝                           │  |                  |
|  │热能甲│  │隐身皮│    |  └──────────────────────────────────────────────────┘  | [4滤镜图标]       |
|  └────┘  └────┘     |  (悬停微气泡仅显示 1 句关键指标/1 个报错主因；            | 🔧装配 🧲引力     |
|                     |   零满屏文字表！)                                        | ⚡能热 💥战损     |
|                     |                                                        |                  |
|                     |                                                        | [⚡一键修红线/定型]|
|                     |                                                        | [▶ 展开工程详表]   |
+---------------------+--------------------------------------------------------+--------------------+
```

### 4.2 视觉资产清单与零错位工程纪律
- **前端模块化**：拆出 `web/js/ship_deck_svg.js`（纯渲染引擎，无玩法数学，**蓝图设计院 + 五页签战损剖面 + 停港内饰改装三处 100% 复用！**）与精简后的 `web/js/corp_lego_ui.js`。
- **离线 AI 美术资产（经 `image-generator` 统一暗钢蓝 `#0b1220` + 琥珀工灯正交顶视风格生成并压成 `.webp`，仓库总增量 `< 1.4 MB`）**：
  1. **Phase 1 交付 4 张高质感船壳正交底图**（`Small` / `Medium` / `Capital` / `Titan` 各 1 张无字正交干船坞舰体轮廓底图，层间外观差由 SVG 龙骨高光与核心阴影精准表达；Phase 3 验收后可按需扩至 10 张逐层专属底图）；
  2. **22 张 `256×256` 模块居中插画彩图（`< 25 KB`/张）**：
     - 6 张固定重工程舱（动力室、能量池、散热室、弹药库、装甲舰桥、跨层主竖井）；
     - 8 张高频空间内饰（大宗货架、商业街、随舰兵工厂、精密车间、矿石精炼、平民居住城、陆战队兵营、超算火控/战地医院）；
     - 8 张外挂微图元（电磁重炮、脊柱发射口、热能光束、导弹荚舱、密集近防、小飞船挂载坞、展开散热鳍、侦察复合荚）；
  3. **零错位与零遮挡契约**：
     - 底图绝不画死格子线或文字；Rust `geometry.rs` 下发单一规范 `viewBox`、舱格矩形、18px 外沿边带路径与外挂锚点；
     - SVG 严格分三层：`Layer 1 背景底图 + clipPath 模块插画 (pointer-events="none")` → `Layer 2 动态装甲边带/护盾光弧/引力热力/战损焦黑蒙版 (pointer-events="none")` → `Layer 3 纯净交互热区层`（确保热区与视觉偏差 `<= 2 CSS px`，缺图时自动降级清晰矢量图标）。
- **零文字冗余策略**：
  - 舱格默认只呈现**模块插画 + 左上角结构锁/可改图标 + 右下角 2–4 字微角标**（或在滤镜下显示 `0.9g` / `64%`）；
  - 详细造价 BOM、物理约束公式日志、三买家报价明细、完整参数表全部默认折叠进 `<details class="v2-fold">` 抽屉；战报中点击任意战损事件直接跳转对应甲板并脉冲高亮命中舱格！

---

## 5. MVP 分阶段落地路线与硬验收门禁

| 阶段 | 核心交付 | 硬量化验收门禁 |
|---|---|---|
| **Phase 0：几何、三域契约与旧档无损迁移** | `crates/sc-core/src/v2/ship/{mod,layout,geometry}.rs`、`LegacyTopologyV1`、`AssetRegistry` 存储结构、`map_as_vec` JSON 序列化、`DesignMacroBlockBlueprint` / `sc-cli` 契约 | ① 原 `278` 项单测 100% 通过；② 新增 `>= 40` 项几何/封闭核心禁令/旧档双次迁移幂等金样测试；③ `0` `HashMap/HashSet`、`0` 浮点、旧档资金与人口漂移 `0`。 |
| **Phase 1：纯整数物理/微重力 + 视觉蓝图与美术资产** | `physics.rs`、`networks.rs`、`diagnose.rs`、`validate_refit_delta` 统一改装守门；离线生成 4 张底图 + 22 张模块彩图 `.webp`；落地 `ship_deck_svg.js` + 视觉优先低文字 `corp_lego_ui.js` 与停港改装联动 | ① `Capital/Titan` 预设与旧基线造价/人口偏差 `±10%` 内；② `Titan` preview 响应 `P95 <= 100ms`；③ 1000 次随机改装无结构越权；④ `ego-browser` 1440×900 实机验收每层切换、顶/腹/舷热区误差 `<= 2px`、封闭内格锁标、镜像涂装、缺图降级与 0 JS 报错。 |
| **Phase 2：两段式海战与七步穿透逐舱战损闭环** | `military.rs` 拆出 `HitPacket`、`damage.rs` 独占承伤、分格弹药/人口子账、`<=3500 bp` 聚合殉爆上限、统一 `MobilityState`、`boarding_combat.rs` 破口联动、`corp_logistics.rs` 7 车间 SKU 组按活跃比维保停费、五页签剖面复用 `ship_deck_svg.js` | ① 10 万次确定性命中回放哈希一致；② 重复扣弹药/人口 `0` 次，`OriginCohort` 与 `Ledger` 漂移 `0`；③ 动力室损减速/偏航/应急推进撤退、弹库损弹药与殉爆、能量池断电降载、散热室过热降占空比全部单测绿灯；④ 战损 UI 点击直达受损甲板。 |
| **Phase 3：AI 多层造船适配与 100 年 7 文明总压测** | 升级 `ai_corp_game.rs` 合成合法 3D 多层舰（20 组基线 + `PRM+` 模板与退路），补齐全船级多甲板对比平衡测试 | ① 20 组 AI 基线 100% 合法；② 大船单位泊位日净收益/有效防护面积/核心穿透深度随尺度单调提升；③ 同机同种子 `two_century_7civ_swarm_bench 100 45` 三轮中位耗时增幅 `< 15%`（`< 255s`），全局 `P95 < 7.48ms/日` 且额外报告战斗日 `P99`，静态布局逐日重算 `0` 次。 |

---

## 6. 需要用户拍板确认的 2 个轻决策（开写代码前）

在进入 Phase 0–3 动手写代码与生图前，只有 2 个体验偏好需要你确认：
1. **底图精绘步调**：Phase 1 先离线生成 **4 张船级俯视工程底图（小/中/大/泰坦各 1 张 + SVG 精准区分各层甲板）+ 22 张全套模块居中彩图**，先跑通全部交互并用 `ego-browser` 验收视觉手感；还是首版直接一步到位生满 **10 张每层独立底图** + 22 张模块彩图？
2. **开局体验**：要不要顺手把开局默认送给领主的 3 艘初始舰也直接走新多甲板蓝图生成（让领主开局第一天就能直接在五页签里分层看甲板、看战损与改装内饰）？
