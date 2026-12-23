# Merged Design v1 — StarCompany V2.3: 7 Component Workshops, 3-Tier Scaled Assembly Yards, Bespoke-Capital vs Mass-Small Lifecycle, Multi-Axis Anti-Meta Combat & JIT Zero-Hoarding

## 1. Cross-Model Comparison Matrix (Party A vs. Party B / Codex `gpt-6.3-astra`)

| 维度 | Party A 盲稿 | Party B (`gpt-6.3-astra`) 盲稿 | 融合决策与归属 |
|---|---|---|---|
| **组件解剖分类** | 7 大类 (`Thruster / Reactor / HullShell / Cabin / Control / Radiator / Weapon`)，替代旧 `Avionics / Payload` | 7 大类 (`Thruster / Reactor / Hull / Cabin / Avionics / Radiator / Weapon`)，每舰强制独立 `frame` 槽 | **融合**：Rust 枚举为 7 大类 (`Thruster / Reactor / HullShell / Cabin / Control / Radiator / Weapon`，带 `#[serde(alias = "avionics")]`、`#[serde(alias = "payload")]`、`#[serde(alias = "hull")]` 向后兼容)。每舰强制 1 处 `hull_shell` 槽。 |
| **专精车间数量与美术** | 6 座组件车间（引擎+堆芯合并）+ 3 总装厂 = 9 图 | **7 座组件车间（1:1 严格对应 7 类组件）+ 3 级总装厂 = 10 张独立工业美术图** | **采纳 Party B**：7 座 1:1 专精车间 (`propulsion / power / structures / habitat / electronics / thermal / ordnance`) + 3 级总装厂 (`slipway / drydock / megadock`)，完全直觉零歧义，共生成 10 张专属美术图！ |
| **最终组装厂分级与工期** | Small `8-14d` / Medium `45-90d` / Capital `135-210d` | Small `12-18d` / Medium `100-180d` / Capital `420d` | **折中校准**：Small `8-15d`（成熟流水线可压至 `6d`）；Medium 驱逐 `42-52d`、殖民 `50-60d`、巡洋 **`75-95d`（2.5–3 个月）**；Capital 战列 **`165-210d`（5.5–7 个月）**。既保证中巨舰跨代技术自然迭代，又不至于 1 艘战列舰造 1.2 年拖垮战局节奏与现有 90d E2E 巡洋测试！ |
| **小船量产 vs 中大船一舰一型** | 小船强学习曲线 (`-25%`) + 中船弱曲线 (`-8%`) + 巨船 `0%`；支持中途插装新件 | 小船学习曲线 `L(n)=max(7500, 10000-250*min(n,10))`（-25%）、可批量下单；中巨舰 `units=1`、`0%` 整舰学习折扣；**在建舰首版冻结不支持中途换件**，用「一键派生 Block II + 差异高亮」实现跨代演进 | **采纳 Party B 冻结纪律 + 单舰 `ShipOrigin` 快照**：小船享最高 `-25%` 整舰学习曲线与 `DedicatedFlowLine` 红利；中巨舰 `0%` 整舰学习折扣、开造即冻结 `ShipOrigin { serial, block_label, keel_day, commissioned_day, yard_scale, component_summary }`，下一次造同型平台时 UI/CLI 高亮展示自研最新认证部件差异并一键派生 `Block II/III`；首版不做在建中途换件以保账本/托管零漏洞！ |
| **产线配置模式** | `DedicatedFlowLine` / `FlexibleCustomShop` / `OemOutsource` + 工艺专精 | `DedicatedFlowLine`（锁版本，换线成本，-10% 料 / -25% 部件工时）/ `FlexibleJobShop`（通用认证版，+8% 换型成本）/ `OemOutsource`（外包标准件，专有自研禁外包） | **融合**：7 座组件车间各配 `line_mode` (`DedicatedFlowLine` / `FlexibleJobShop` / `OemOutsource`) + `specialized_process` + `assigned_component_ids`（上限 `level * 2`），开局默认 `Lv.1 · FlexibleJobShop` 零门槛开造；`DedicatedFlowLine` 锁 SKU 给小船量产提供 `-10%` 料耗 + `-30%` 总装部件工时 + `0%` 加价！ |
| **反最优解物理与战斗模型** | 5 轴互克：推重比 vs 比冲、陶钢/镜面/轻质/隐身外壳、舱室互斥、人工/AI/EW 控制、磁轨/导弹/激光/近防 | 同 5 轴 + 新增**战斗占空比 `duty_bp`** + 取消 `best_for()` 按 `innovation_score_bp` 选件，改按任务角色帕累托选件 + `∩s argmax U_s(x) = ∅` 支配性回归单测 | **全盘融合**：保留硬性供电/基础热控校验，扩展 `FrozenShipSpecs` 分类型抗性（`kinetic_resist_bp / thermal_resist_bp / evasion_bp / ew_power_bp / ew_resist_bp / damage_control_bp / fleet_cmd_bp / duty_bp`）接入 `military.rs` 战斗，用专项多任务回归单测证明无全胜通吃解！ |
| **JIT 核价与禁囤货** | 禁 `MarketTrade(buy)` 与 `QueueFactory` 囤货；矿权自产矿自动免费抵扣 JIT 核价；实时国内/国际比价 + 滑点上限 `max_quote_total` | 同上 + 强调 **QuoteStamp** 报价版本防静默加价、禁止低价下单后取消提货变相囤货、负关税（进口补贴）受国库实额上限约束、硬禁运不得默认穿透 | **全盘融合**：`SeatCommand::MarketTrade(buy)` 与 `QueueFactory` 在权威入口硬拒绝；`order.quote` 输出含 `quote_hash` 的明细报价；确认下单时校验 `max_quote_total`；取消订单严禁返还自由仓库货物；硬禁运严格生效（仅当显式开启 `Aggressive` 黑市走私时承受极高查扣风险，或由 Wave 2 审查确认是否应绝对不可穿透）。 |

---

## 2. Unified Target Architecture

### 2.1 Component Taxonomy × 7 Dedicated Visual Workshops × 3 Scaled Final Assembly Yards

```text
                ┌──────────────────────────────────────────────────────┐
                │   First-Principles Science & Test-Stand Lab          │
                │   4 Physics Laws · 4 Material Families · Patents     │
                │   Design → Bench Test → Iterate → Certified Rev.N    │
                └──────────────────────────┬───────────────────────────┘
                                           ▼
  ┌────────────────────────────────────────────────────────────────────────────┐
  │            7 Dedicated Component Workshops (1:1 Visual Artworks)           │
  │  1. propulsion_shop   [workshop_propulsion.jpg]  → Thruster   (推进引擎)    │
  │  2. power_shop        [workshop_power.jpg]       → Reactor    (能源反应堆)  │
  │  3. structures_shop   [workshop_structures.jpg]  → HullShell  (舰体外壳装甲)│
  │  4. habitat_shop      [workshop_habitat.jpg]     → Cabin      (功能舱室)    │
  │  5. electronics_shop  [workshop_electronics.jpg] → Control    (飞控与航电)  │
  │  6. thermal_shop      [workshop_thermal.jpg]     → Radiator   (热控与散热)  │
  │  7. ordnance_shop     [workshop_ordnance.jpg]    → Weapon     (舰载武备)    │
  │  * Each workshop: Lv.1–4, mode (DedicatedFlowLine / FlexibleJobShop / OEM),│
  │    specialized_process, assigned_component_ids (cap = level * 2)           │
  └────────────────────────────────────────┬───────────────────────────────────┘
                                           │ Live JIT Quote (POST /api/v2/order.quote)
                                           │ Make-in-House vs OEM · Live 10-Good Tariffs
                                           │ Concession Self-Ore Credit · ZERO Hoarding!
                                           ▼
  ┌────────────────────────────────────────────────────────────────────────────┐
  │            3 Size-Scaled Final Assembly Yards (3 Visual Artworks)          │
  │  A. Small Slipway    [yard_slipway.jpg]   (Start: 2 berths, capex 900)     │
  │     → Corvette / Mining / Freighter · 8–15d · Strong Series Learning (-25%)│
  │  B. Medium Drydock   [yard_drydock.jpg]   (Start: 1 berth,  capex 1600)    │
  │     → Destroyer / Colony / Cruiser · 42–95d · 0% Series · Block Lineage    │
  │  C. Capital Megadock [yard_megadock.jpg]  (Start: 0 berths, capex 1800)    │
  │     → Battleship · 165–210d · 0% Series · Bespoke Named Flagship + Origin  │
  └────────────────────────────────────────────────────────────────────────────┘
```

### 2.2 7 Component Categories & Multi-Axis Anti-Dominant-Meta Design Matrix

Every component design inherits Physics Law fitting + Materials Science constitutive ceiling (`corp_science.rs`):

1. **`Thruster` (`propulsion_shop`, zone `stern`, law `Magnetoplasma`)**:
   - `chemical_vector`: High thrust/accel (+evasion), low Isp (short $\Delta v$), low superconductor need.
   - `plasma_pinch`: Balanced thrust & Isp, moderate heat/power.
   - `ion_cruiser`: Very high Isp (long expedition $\Delta v$), low thrust/accel (poor combat evasion).
   - `fusion_torch`: Highest thrust + high Isp, heavy mass + huge power draw & waste heat + high superconductor cost.
2. **`Reactor` (`power_shop`, zone `internal:core`, law `FusionEnergetics`)**:
   - `fission_pile`: Cheap, rugged, low heat/superconductor, modest power output.
   - `compact_fusion`: High steady power, heavy waste heat, needs superconductors.
   - `capacitor_pulse`: Lightweight high peak power for burst weapons, lower sustained reliability & higher heat spike.
3. **`HullShell` (`structures_shop`, zone `hull_shell`, law `RadiativeThermo` + Material `MetamaterialArmor/Superalloy/Nanocomposite`)** — *Mandatory 1 slot on every hull*:
   - `composite_ceramic`: High kinetic armor & HP (+kinetic resistance), heavy mass (hurts accel/evasion & $\Delta v$).
   - `ablative_mirror`: High thermal/laser resistance (`+3500 bp`), lower kinetic armor against heavy railguns.
   - `nanoweave_frame`: `-20%` shell mass & extra structural load margin (+evasion, +$\Delta v$), thinner raw armor/HP.
   - `stealth_ram`: Low signature (`+1800 bp` evasion/anti-lock), expensive, weaker structural capacity & lower raw HP.
4. **`Cabin` (`habitat_shop`, zone `internal:cabin`, law by subtype)**:
   - `crew_habitat`: Cuts daily supply consumption `-35%`, supports long expeditions.
   - `damage_control`: `+1800 bp` combat damage mitigation & post-battle repair efficiency.
   - `flag_command`: Fleet-wide accuracy `+600 bp` & screen coordination aura (cruiser/battleship flagship role).
   - `fuel_bunker`: Adds propellant tankage (+$\Delta v$, adds wet mass).
   - `cargo_bay` (required for `Freighter`), `mining_rig` (required for `Mining`), `colony_pod` (required for `Colony`).
5. **`Control` (`electronics_shop`, zone `internal:bridge`, law `Electrodynamics`)**:
   - `manual_cic`: Low power, zero superconductor bottleneck, highest EW resistance (`+2000 bp`) & reliability, consumes full nominal crew.
   - `neural_auto_bridge`: Cuts crew requirement `-35%..-50%` (saves Lord manpower!), high power/superconductor cost, suffers EW vulnerability penalty when jammed (`-1200 bp` EW resist).
   - `ew_firecontrol`: High accuracy (`+1100 bp`) & active EW jamming (`+1600 bp` disrupts enemy automated bridges!), heavy power draw, zero crew reduction.
6. **`Radiator` (`thermal_shop`, zone `exterior`, law `RadiativeThermo`)**:
   - `droplet_fin`: High steady heat dissipation, adds exterior mass/signature.
   - `cryo_microchannel`: Highest steady heat dissipation per ton, expensive superconductors & power draw.
   - `heatsink_bank`: Internal closed thermal sink — zero signature penalty (pairs with `stealth_ram`!), high burst cooling but lower sustained `duty_bp` in protracted fleet slugfests.
7. **`Weapon` (`ordnance_shop`, zone `hardpoint`, law `Electrodynamics` / `RadiativeThermo`)**:
   - `railgun`: High kinetic penetration (crushes `composite_ceramic` slow heavy ships), poor tracking vs high-evasion corvettes.
   - `missile`: High volley alpha & standoff, heavily countered by enemy `point_defense` screen (`leakers = max(0, missiles - pd_cap)`).
   - `laser`: High tracking accuracy (shreds fast evasive corvettes!), massive power/heat load, heavily mitigated by `ablative_mirror` hull shell.
   - `point_defense`: Low anti-ship damage, massive fleet missile interception screen (`screen_bonus_bp`).

### 2.3 Pure-Integer Combat Coupling (`military.rs`, ZERO `f64`)
Extend `FrozenShipSpecs` with backward-compatible `#[serde(default)]` combat profile fields:
- `kinetic_resist_bp: u32`, `thermal_resist_bp: u32`, `evasion_bp: u32`, `ew_power_bp: u32`, `ew_resist_bp: u32`, `damage_control_bp: u32`, `fleet_cmd_bp: u32`, `duty_bp: u32` (default `10_000`), `supply_save_bp: u32`.
- Pure-integer resolution in `military.rs`:
  - `hit_bp = clamp(7500 + attacker_accuracy + fleet_cmd - target_evasion - net_ew_jam, 1500, 9500)` where `net_ew_jam = max(0, enemy_ew_power - own_ew_resist)` (amplified `1.5×` on highly automated low-crew ships!).
  - Kinetic (`railgun`) checked against `kinetic_resist_bp` vs `penetration`; Thermal (`laser`) checked against `thermal_resist_bp`; Salvo (`missile`) reduced by opposing fleet `pd_screen_bp` first!
  - Surviving damage multiplied by `duty_bp / 10_000` (rewarding balanced thermal/power engineering!) and reduced by `damage_control_bp` (up to `-22%`).

### 2.4 Scale-Segregated Final Assembly Yards, Individual Ship Origin & Block Lineage
- Replace single flat `shipyard_bays` with `assembly_yards: BTreeMap<YardScale, AssemblyYardState>` (`Small`: start 2 berths, `Medium`: start 1 berth, `Capital`: start 0 berths; project `shipyard_bays` sum as legacy compatibility KPI).
- **Duration & Learning Curve**:
  - `Small` (`Corvette / Mining / Freighter`): base build `~8–15d` (`30h/d/berth`); strong learning curve `L(n) = max(7500, 10000 - 250 * min(n, 10))` (`-25%` labor & `-10%` non-raw cost by 10th unit!).
  - `Medium` (`Destroyer / Colony / Cruiser`): Destroyer `~45d`, Colony `~55d`, Cruiser `~78–92d` (`26h/d/berth`); **`0%` whole-ship mass-production discount** (component workshops still benefit if dedicated).
  - `Capital` (`Battleship`): **`~165–205d`** (`22h/d/berth`); **`0%` mass-production discount**, monumental bespoke construction, grants `+2×` Prototype Sea-Trial physics feedback to all 4 Physics Laws!
- **Individual Ship Origin (`ShipOriginV2`)**:
  - Every `ShipInstance` freezes `origin: Option<ShipOriginV2>` (`hull_serial`, `block_label` e.g. `"Block I"`, `keel_laid_day`, `commissioned_day`, `yard_scale`, `installed_summary: Vec<String>`).
  - `BlueprintV2` tracks `parent_blueprint_id: Option<BlueprintId>` & `block_number: u16`.
  - New command `CloneBlueprintBlock { source_blueprint_id, new_name, hull_custom_prefix, slot_overrides }` creates `Block II / III` from an existing Medium/Capital design in 1 click (pre-highlighting any slot where a newer `Certified` revision is available!).
  - In-progress builds stay **frozen on keel** (zero mid-build partial-refund/ledger complexity).

### 2.5 Zero-Hoarding JIT Ordering & `SeatCommand` / API / `sc-cli` Contract
- **Hard Anti-Hoarding Enforcement**:
  - `SeatCommand::MarketTrade { side: "buy", .. }` → **Hard rejected** at authoritative command entry (`engine.rs`) with clear JIT guidance. (`side: "sell"` permitted strictly for liquidating self-mined concession ore.)
  - `SeatCommand::QueueFactory` → **Hard rejected** at authoritative command entry (`engine.rs`) with clear guidance to use `ConfigureComponentWorkshop`.
  - `new_world_v2` starts Corp with **ZERO hoarded market commodities** (`alloys/composites/superconductors/armor_plate/minerals/energy = 0`) and `6,500` starting working capital.
  - `StartShipBuild`, `RunComponentBenchTest`, `UnlockToolingImprovement`, `ServiceNavalOverhaul` ALL call `vic3_economy::jit_procure_materials(...)` on confirmation!
- **Atomic JIT Quote (`POST /api/v2/order.quote` + `sc-cli order-quote`)**:
  - Evaluates each mounted component against its dedicated workshop (`DedicatedFlowLine` → 0% OEM surcharge, `-10%` component material, `-30%` component assembly labor; `FlexibleJobShop` → `+8%` setup, `-14%` labor; `OemOutsource` → `+26%` OEM surcharge, `0%` labor saving, custom proprietary parts cannot be outsourced to OEM and fall back to artisan prototype batch `+18%`).
  - Sums all required materials, deducts self-mined concession ore first (`concession_self`, 0 cash), quotes every deficit unit across Domestic vs International (`AutoCheapest / DomesticOnly / InternationalOnly`), checks `import_embargo` & `hq_blockaded`, computes `grand_total_cash_due` + `quote_hash`.
  - `StartShipBuild` verifies optional `max_quote_total` (no silent price jumps!) and executes all ledger transfers atomically (`I1–I4` preserved).
- **New / Updated `SeatCommand` (Exhaustive in `kind_name()` + `schema_catalog()` + `sc-cli`)**:
  - `ConfigureComponentWorkshop { workshop_id, line_mode, specialized_process, assigned_component_ids }`
  - `UpgradeWorkshop { workshop_id }` (now supports all 7 component workshops!)
  - `ExpandAssemblyYard { scale: YardScale }` (legacy `ExpandShipyardBay` aliases to `YardScale::Small`)
  - `CloneBlueprintBlock { source_blueprint_id, new_name, slot_overrides }`
  - `StartShipBuild` adds optional `hull_custom_name`, `procurement_channel`, `max_quote_total`.
  - `PublishRfq` enforces minimum realistic delivery windows by `YardScale` (Small ≥ 45d, Medium ≥ 110d, Capital ≥ 240d).

### 2.6 Bespoke Visual Artwork Plan (10 Dedicated Industrial Scenes via `image-generator`)
1. `web/assets/workshop_propulsion.jpg` — 推进引擎车间 (plasma thruster nozzle test bay & magnetic coils)
2. `web/assets/workshop_power.jpg` — 能源反应堆车间 (tokamak fusion core assembly chamber)
3. `web/assets/workshop_structures.jpg` — 船壳与装甲铸造车间 (molten ceramic-steel hull plating press & keel ribs)
4. `web/assets/workshop_habitat.jpg` — 功能舱室制造车间 (pressurized modular spacecraft cabins & life-support modules)
5. `web/assets/workshop_electronics.jpg` — 飞控与航电洁净车间 (cleanroom photonic quantum avionics & EW arrays)
6. `web/assets/workshop_thermal.jpg` — 热控与散热器车间 (golden-copper radiator fins & cryogenic microchannel manifolds)
7. `web/assets/workshop_ordnance.jpg` — 重型武备兵工厂 (electromagnetic railgun barrels & missile VLS canisters)
8. `web/assets/yard_slipway.jpg` — 小型舰流水滑道总装厂 (automated parallel corvette/freighter assembly slipway)
9. `web/assets/yard_drydock.jpg` — 中型舰轨道干船坞总装厂 (orbital gantry drydock enclosing a sleek cruiser hull)
10. `web/assets/yard_megadock.jpg` — 巨型主力舰干船坞总装厂 (monumental cathedral-scale orbital megadock welding a dreadnought battleship)

---

## 3. Decision Log & Open Risks Flagged for Wave 2 Adversarial Review

- **Open Risk 1 (Cruiser Duration vs Existing Tests & Lord War Tempo)**: Is `75–95d` for a Cruiser + `165–210d` for a Battleship slow enough to create authentic "every medium/capital ship differs by tech generation" while keeping multi-year gameplay punchy and existing tests green?
- **Open Risk 2 (7 Workshops Fixed Monthly Opex)**: Going from 4 workshops to 7 component workshops + 3 scaled yards could accidentally balloon fixed monthly payroll (`base_opex`) and bankrupt a Day-0 Corp unless `base_opex` is carefully re-anchored!
- **Open Risk 3 (Smuggling vs Hard Import Embargo)**: Should `SmugglingLevel::Aggressive` be allowed to punch through a Lord's hard `import_embargo` during JIT ordering, or should hard embargoes strictly force Domestic/Self-Ore sourcing (so Lord's embargo tool never feels broken)?
- **Open Risk 4 (Component Workshop Material Expansion vs 10-Commodity Market)**: Should workshops consume finished L1 commodities (`alloys`, `composites`, `superconductors`, `armor_plate`) directly via JIT (simpler, directly tied to Lord's 10-commodity tariffs!), OR also let a workshop convert raw `minerals/energy/rare_gas` into L1?
- **Open Risk 5 (Order Cancellation & Escrowed Funds)**: If a player cancels or defaults on a long-lead 180-day Battleship build, how do we guarantee zero money creation (`I1–I4`) AND zero backdoor hoarding of refunded parts/materials?
