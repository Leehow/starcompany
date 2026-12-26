# Party A Blind Adversarial Red-Team Review (`05_review_party_a.md`)

> **Reviewer**: Party A (independent self-critique written strictly BEFORE reading `05_review_codex.md`)
> **Target**: `04_merged_design_v1.md`

---

## 1. 总体结论

**`REVISE_BEFORE_IMPLEMENT`**
- 架构整体非常优雅（`DeckLayout.alien: Option<AlienLayout>` 零侵入兼容 + 生成树 `T` 连通保障 + 五族各改一条核心战术变量），但在 **样本携带者拆分克隆、虫舰炮火误杀采样队、织星战损双口径核销、空间战斗误走 7 步 3D 损伤导致百年压测突破 `420s`** 四个点上存在真实 `BLOCKER` 级漏洞，必须在写代码前彻底收口。

---

## 2. 分级缺陷清单

### [PA-B1] `BLOCKER` — `ShipDeckRuntimeState` 挂载到野生舰/虫舰后，会触发 `military.rs` 现有 7 步 3D 穿透循环，直接导致百年压测超时且意外改写野生/虫舰炮战战损曲线！
- **位置**：`04_merged_design_v1.md §2.1 & §3.2`
- **失效推演**：
  1. `04_merged_design_v1.md` 决定在 `spawn_wild_fleet` 与 `void_swarm.rs` 孵化时直接向 `world.assets.ship_deck_states` 注册 `ShipDeckRuntimeState`。
  2. **但当前 `military.rs` 空间炮战结算中，只要 `world.assets.ship_deck_states.contains_key(ship_id)` 为 `true`，就会进入 7 步 3D 逐舱穿透战损 + `recompute_end_of_round_systems` 连通分量重算！**
  3. 后果双重致命：(a) 100 年压测中上百场野生/虫潮会战（161+ 艘生物舰）全部落入 3D 穿透路径，直接吃掉 +15–30s 把总耗时顶破 `420s`；(b) `ship_deck_states` 护盾/装甲/弹药库逻辑会覆盖野生/虫舰原已校准好的 `FrozenShipSpecs` 炮战存活率（甚至让无弹药库虫舰或护盾为 0 的异族舰暴毙或锁死推进）！
- **精确修法**：
  - 在 `military.rs` 3D 空间穿透战损分支显式增加守卫：`if rt.layout.alien.is_none()`（仅对人类 `ImperialModular` 舰船在空间炮战运行 7 步 3D 穿透）；异族/生物舰的空间炮战继续 100% 走高速 `FrozenShipSpecs`，仅在**发起跳帮或受外部重创时按 `ship.hp_milli / max_hp_milli` 同步外层破口与 `cell_hp_bp`**！这保证静默日与纯空间炮战增量开销严格为 `0.00 ms` 且不破坏已校准的三幕虫潮战力曲线！

### [PA-B2] `BLOCKER` — `sample_carrier_cell: Option<u8>` 在多支切片撤离、细胞分兵或部分阵亡时会引发样本克隆或提前结算漏洞
- **位置**：`04_merged_design_v1.md §2.2 C & §3.1 (5)`
- **失效推演**：
  1. 攻方 `cell #14` 有 2 支切片（帝国 A 的 `ExoHazmatRanger` + 盟友 B 的 `VoidBreacher`）完成采样，`sample_carrier_cell = Some(14)`。
  2. `Extracting` 阶段若部队被 `distribute_slices_across_weighted_cells` 分流到两个相邻格，或只有部分人员从破口撤出，仅靠一个 `Option<u8>` 无法判断样本到底跟着哪一拨人移动，可能出现“人还在格内但格号变了样本丢失”或“两拨人都带样本”。
- **精确修法**：
  - 样本归属改为单一确定性指针：`sample_carrier_cell: Option<u8>` + `sample_owner_polity: Option<PolityId>` + 移动铁律：**在 `Extracting` 阶段，持有样本格内的全部存活 `sample_owner_polity` 切片严禁分流（只能沿最短单路整队撤向最近 `breach_openness_bp > 0` 出口）**，移动时同步更新 `sample_carrier_cell = Some(nb)`；该格中 `sample_owner_polity` 存活人数归 `0` 时立即清空 `sample_carrier_cell = None`（日志“【活体样本毁损】”）；抵达出口成功撤出 `>= 1` 人时一次性原子消耗并置 `alien_runtime.sample_extracted = true`！

### [PA-B3] `BLOCKER` — `StarweaveCrystal` 跳帮魂火单源扣减与现有 `wild_factions::reconcile_starweave_souls` 存在口径冲突
- **位置**：`04_merged_design_v1.md §3.1 (2)`
- **失效推演**：
  1. 现有 `wild_factions::reconcile_starweave_souls` 每日按 `sum(active_ships * ship_cost) + enclave_garrison` 重算 `starweave_souls_committed`，然后把差额算进 `starweave_souls_lost`！
  2. 如果 `boarding_combat.rs` 提前在跳帮中把 `starweave_soul_quota` 扣了 `300`，而 `reconcile_starweave_souls` 仍按“1 艘存活巡洋舰 = 1_000 固定值”重算，下一天就会把那 `300` 又硬改回 `committed` 甚至触发魂火倒挂！
- **精确修法**：
  - 改造 `wild_factions::reconcile_starweave_souls` 为**唯一真源读取 `alien_runtime.starweave_soul_quota`**（当该舰有 `alien_runtime` 时用其 `starweave_soul_quota`，无 `alien_runtime` 的旧存档回退 `corv/cruiser` 默认值）！这样跳帮死亡减少 `quota`、`finalize_ship_removal` 归零 `quota`、`execute_starweave_withdrawal` 回收剩余 `quota` 到 `free`，与 `reconcile_starweave_souls` 100% 同口径，零双扣、零回弹！

### [PA-M1] `MAJOR` — 虫潮 `BioExcision` 期间缺乏防友军炮火瞬间轰碎虫舰的保底，且 `VoidOrganism` 未对 `boarding_combat.rs` 跳过 `SpaceCity`/人类平民回调做全链路核验
- **位置**：`04_merged_design_v1.md §3.1 (5) & §5.2`
- **失效推演**：
  1. 虫潮三幕期人类联军 30 艘抗虫热能舰围攻 1 只 `噬星母巢巨兽`，第 1 天人类特战队钻进虫肚采样本，结果第 2 天联军炮火齐射直接把巨兽打爆，把自家 `GenePaladin` 连同样本一起炸死！
  2. 另一方面，若允许 `boarding_suppression_modifiers` 对 `VoidOrganism` 无条件降 65% 炮伤，可能导致 1 个小队拖慢全银河联军清剿虫群的速度。
- **精确修法**：
  - 对 `VoidOrganism`：`boarding_suppression_modifiers` 仅在 `attacker_interior_heads >= 400 && camp.days_elapsed <= 6` 且任务为 `VisceralSample` / `DestroyShip` 时生效（将友军对该单舰的炮火伤害降至 `45%`，最多保护 6 天，绝不拖慢全局清剿），同时联军 AI 优先把火力转向同星系其他未跳帮虫舰！
  - 核查 `boarding_combat.rs` 全部 `uses_human_population` 守卫，确保对 `VOID_SWARM_POLITY_ID` 绝不触发平民伤亡、赎金、战俘或 `ship_cohorts` 操作。

### [PA-M2] `MAJOR` — `IronfangScrap` 拆解实物战利品的仓位落点与 SFC / 物流一致性未写明
- **位置**：`04_merged_design_v1.md §3.1 (1)`
- **失效推演**：
  - 攻方在距母星 6 跳的深空攻破铁牙巨舰，“向母星补给仓注入 `alloy + composites`” 若无明确落点数据结构（如 `polity.stockpiles` vs `planet.inventory`），容易误改不存在字段或绕过市场出清。
- **精确修法**：
  - 明确落点：攻克/拆解铁牙舰后，直接写入攻方首都星系 `Depot` 的 `world.assets.inventories`（或直接给本国巨企加 `+1` 推进/船体台架实证样本与 `+1` 深空残骸战报样本 + 首都星 `military` 补给存量，完全免触碰市场出清价格且 100% 合法！）；硅枢 `RelicVault` 与织星 `StarCharts` 同理严格锚定到现有 `corp_rd_plans` 的 `empirical_samples` 与 `polity.surveyed_systems`！

### [PA-M3] `MAJOR` — 现有百年压测 `P95 = 12.490ms`（目标 `<= 12.0ms`），融合稿虽声明要消热点但尚未点名具体要消哪一处热点！
- **位置**：`04_merged_design_v1.md §1 & §5.1`
- **精确修法**：
  - 在 Phase 0 立即用分段计时（`military` / `corp_industry` / `boarding` / `ground` / `ai_daily` / `month_boundary`）实测 `two_century_7civ_swarm_bench` 的 P95 峰值来源，并在本次交付中同步消除排名第 1 的非功能性日跳开销（如 `ship_cohorts` 或 `ai::react_daily` 重复扫描/克隆），确保实跑总耗时 `<= 405s` 且 `P95 <= 12.0ms`！

### [PA-m1] `MINOR` — `VoidSwarm` 现有单元测试 `seat_view_projection_diff_and_boarding_immunity_invariants` 断言虫群不可跳帮
- **位置**：`crates/sc-core/src/v2/void_swarm.rs` 单测
- **精确修法**：
  - 更新该单测语义为：验证 **小型虫舰 (`Corvette`) 仍禁止跳帮**、**中/大型虫舰 (`Cruiser`/`Battleship`) 严格禁止 `CaptureHull` (`can_capture_hull == false`)**，但允许 `SabotageSpecial { target: VisceralSample }` 与 `DestroyShip`！

---

## 3. 过度设计裁剪审计

1. **裁剪硅枢 `VacuumServoFoundry` 的复杂单塔定向修理队列**：无需新建修理任务队列；只需每 3 日在有 `internal_reserve_heads >= 200` 且 `p > 0` 时，直接把本舰最小受损 `turret_hp_bp` 补 `+2_500 bp` 并在该格补充 `200` 义体守军即可（10 行确定性代码，效果完全一致）。
2. **裁剪 25 张贴图里过细的变体**：保留 **5 张专属船壳底图 + 15–20 张核心舱室/器官 `.webp`**（每势力 3–4 张足以覆盖全部 `AlienCellKind`，同族同类共用贴图叠加不同 SVG 图标徽章），控制生成时间与仓库总大小（总量 `< 1.2 MB`）。
3. **裁剪独立裂隙净化系统**：赞同 MVP 明确拒绝“裂隙舰净化后再编入舰队”，攻破直接触发圣火焚毁/封印采样，干净利落。

---

## 4. 最值得保护的核心设计（Top 3）

1. **`DeckLayout.alien: Option<AlienLayout>` + `FixedCompartment` 工程角色兼容层**：对人类造船系统零破坏、零分支污染，同时彻底解放异族/生物舰的视觉、防御与战术差异化。
2. **生成树骨架 `T` + 铁牙不对称废料障巷 + 裂隙 3 相位可预测折叠边**：100% 数学保连通，让每族真正改写路径与时间决策，而非纯数值换皮。
3. **噬星虫潮活体巨兽「有限免疫储备 + 渐进破口自愈 + 活着带回 `VisceralSample` 加速三幕尸检 + 深核 `NeuralKill`」**：把虫潮从“只能数值硬砸”升级成高燃特种敢死队解剖战，同时用 4 重上限锁死不破坏三幕危机弧线。
