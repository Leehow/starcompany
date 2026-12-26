# Party A Blind First-Principles Design: Multi-Deck Boarding Siege & External Reinforcements, Mandatory Ground Conquest, and Four-Faction Asymmetric Wild Invasions

## 1. 核心论点与边界裁剪

### 核心论点：三层战场的统一闭环（“舰船即移动城堡，星球即终极要塞，异族即生态压力测试”）
1. **为什么巨舰战斗必须转向“高频双向增援的多甲板跳帮”？**
   - 当大型主力舰（`36` 格、15–50 万人）与泰坦（`60` 格、160–500 万人）凭借厚重表面装甲与重甲跳弹（`armor > pen × 3`）极难在常规炮战中被一轮打爆时，海战的胜负重心必然从“把血条打归零”迁移到**“打破局部外舷防空/护盾窗口 → 强行接舷登舰 → 逐层夺取指挥中枢（CitadelBridge）或动力/能量核心（EngineRoom/EnergyPool）”**。
   - 因此，跳帮不应是“残血 70% 以下才能点的罕见收尾技能”，而应成为**主力舰交火中的常态主战场**：只要目标舰护盾暂时被打穿、或任意外露 `FaceId` 表面破口、或局部近防阵地被压制，甚至在满血状态下靠强行突击艇集群（`AssaultShuttleHangar` / `ExternalCraftDockRack`）硬顶近防火力强登，都可以随时发起多甲板跳帮战！
   - 更关键的是**“船内战斗 ↔ 外部舰队实时联动”**：一艘承载几十万人的巨舰在舱内拉锯 3–15 天期间，绝不是一座与世隔绝的密室——**同星系内任意未跃迁的友军或盟军舰船（包括战斗中途新跃迁赶到支援的增援舰队！）都可以随时呼叫外部增援接驳**：
     - 进攻方外部舰船可以持续投送后续突击波次（穿越守方残存近防网，从已打开的破口 `FaceId` 或新切开的外部装甲面登舰），甚至在首波突击母舰撤退后由同星系盟舰接管补给与增援；
     - 防守方外部护航舰/救援舰队可以呼叫**“反跳帮救援接驳”**，经由尚未被攻方占领的友方外舷气闸（受攻方外圈近防/封锁船拦截损耗）直接向船内补充陆战队与曜髓基因禁卫，把一场快要失守的旗舰保卫战硬生生翻盘！
2. **为什么太空打爆星港绝不能等于占领星球？**
   - 太空海战与星港攻防决定的是**“制空权与轨道封锁（Orbital Supremacy）”**，不是行星地表主权。把 `System.orbital_supremacy_by`（或保留 `System.occupied_by` 仅在无运营星球或全部运营星球地表均失守时置位）彻底拆开，才能让陆军 19 兵种 × 6 地形 × 真空毒瘴门禁从“纸上谈兵”变成决定每一场灭国战、殖民争夺战和野生据点清剿战的必经环节。
3. **为什么四大野生阵营不能做成“4 个换皮虫潮”，而必须是 4 套截然不同的“入侵语法”？**
   - **铁牙孢子战帮（绿皮生态）** = **“越打越滚雪球的跨星系孢子大远征 + 跳帮夺船 + 占星产孢子”**（唯有靠持续压制+陆军清巢打断其战意与废料循环）；
   - **裂隙熵蚀战团（混沌生态）** = **“由内而外引爆星球腐化邪教内战 + 裂隙远征舰队破界强登 + 跳帮恐惧光环”**（专惩罚过度压榨民众的坐寇领主，逼出曜髓基因禁卫登星/护舰）；
   - **硅枢铸炉修会（机械教生态）** = **“科技红线/高品矿星触发的铸炉回收圣战 + 真空毒瘴强登 + 技贸赎买或强攻夺遗物”**（既可外交技贸破财消灾，也可强登抢巨额研发进度）；
   - **织星古舟遗裔（灵族生态）** = **“有限不可再生魂火约束下的反霸斩首奇袭 + 高速精锐跳帮突袭旗舰/抢遗物即撤”**（绝不无脑铺图，专治独大霸主与旗舰轻敌）。

### 明确边界裁剪（拒绝做什么）
- **拒绝 2D 即时微操棋盘**：玩家不逐个小队点地移动，只做高杠杆战略决策——配置**舰船外舷/舱内攻防方案**、下达**外部友舰增援接驳 / 应急抽真空放气阀 / 强行凿穿破口 / 自毁封舱**指令，其余由纯整数日跳核确定性演算。
- **拒绝给野生阵营塞人类人口或人类货币账户**：四大野生阵营与虫潮继续严格 `uses_human_population = false`，一切战利品/贡金/赎买严格通过人类现有 `Polity` / `Corp` / `Households` 账户结算，确保 0 `mCr` 资金漂移与 0 自然人 `OriginCohort` 漂移。
- **拒绝破坏无殖民星系的快节奏边境战**：没有运营中星球（`Operational`）的纯矿区/哨站星系，打爆星港依然立即确立占领，避免为了一座空哨站还要调陆军拖慢战争节奏。

---

## 2. 整体架构与模块契约

### 2.1 三域战争耦合数据流

```mermaid
flowchart TB
    subgraph Space["1. 太空海战与制空层 (military.rs + ship/damage.rs)"]
        Naval["多星系并行海战<br/>护盾击穿 / FaceId 表面破口 / 外挂 PD 损毁"]
        Orbital["制空权与轨道封锁<br/>starbase_hp==0 -> orbital_control_by<br/>(无运营星 -> 立即 occupied_by)"]
    end

    subgraph Board["2. 三维多甲板跳帮层 (boarding_combat.rs + ship/geometry.rs)"]
        ExtPlan["外部攻防层<br/>进攻: 突击艇群 / 凿甲破舱 / 近防压制<br/>防守: 外挂 PD 拦截 / 护航截击 / 封锁气闸"]
        IntPlan["内部多甲板逐格攻防<br/>1-4层 6/18/36/60格 + 垂直井道<br/>抽真空放气阀 / 舱壁死守 / 核心舱保卫"]
        Reinf["同星系外部友舰实时增援队列<br/>攻方续派突击波次 / 守方友舰反跳帮救援"]
    end

    subgraph Ground["3. 行星陆战征服层 (ground_warfare.rs)"]
        Land["强制陆军强登 (LaunchPlanetaryInvasion)<br/>6战区地形 + 真空毒瘴门禁 + 有限战线"]
        Capture["地表陷落 -> surface_controller 变更<br/>所有运营星陷落 -> sys.occupied_by 确立"]
    end

    subgraph Wild["4. 四大野生阵营大入侵 × 噬星虫潮 (wild_factions.rs + void_swarm.rs)"]
        W1["铁牙: 孢子大远征 + 跳帮夺船 + 孢子占星"]
        W2["裂隙: 腐化引爆地表邪教叛乱 + 裂隙远征"]
        W3["硅枢: 遗物回收圣战 + 真空机甲强登"]
        W4["织星: 魂火限额反霸斩首跳帮 + 奇袭撤离"]
        Swarm["深空噬星虫潮 (Y45三幕主危机)"]
    end

    Naval -->|破口/护盾归零/强行突击| ExtPlan
    Naval -->|清场拆星港| Orbital
    ExtPlan --> IntPlan
    Reinf <-->|每日接驳/PD拦截| ExtPlan
    Reinf -->|进入未占气闸/破口格| IntPlan
    Orbital -->|有运营星球| Land
    Land --> Capture
    W1 & W2 & W3 & W4 -->|大远征/奇袭/跳帮/强登| Naval
    W1 & W2 & W3 & W4 -->|地表起义/强登| Land
    Swarm -->|主危机错峰协同| Naval
```

### 2.2 模块边界与新增权威接口

1. **`crates/sc-core/src/v2/boarding_combat.rs`（核心重构升级）**
   - 弃用仅读旧 2D `MacroBlockLayout` 的单路径，改为**优先挂载 3D `MultiDeckLayout` + `ShipDeckRuntimeState`**（`crates/sc-core/src/v2/ship/geometry.rs` 现成 3D 6-邻接图 + `exposed_faces` + `enclosed_core`；无 `ship_deck_states` 的极少数旧存档舰自动回退到 2D 兼容桥）。
   - **内外攻防方案枚举**（持久化在 `ShipBoardingDoctrine` + `ShipBoardingCampaign`）：
     - 外部进攻方案 `BoardingExternalOffense`:
       - `ShuttleSwarm`（穿梭机饱和突击：高每日投送量，易受外挂 `PointDefenseArray` 杀伤）
       - `BreachPodPiercer`（重装甲破甲舱强插：无视轻型近防 45% 拦截，可强行在完好外露面撕开新破口 `FaceId`，但每日投送人数减半）
       - `SuppressAndDock`（火力压制近防后接驳：协同舰队优先压制目标舰外挂 PD，接驳损耗 `-55%`，首日启动慢 1 天）
     - 内部进攻方案 `BoardingInternalOffense`:
       - `SpearheadCitadel`（斩首直扑舰桥/深核：优先向 `CitadelBridge` 最短路推进，对沿途守军火力 `+18%`，自身暴露侧翼战损 `+15%`）
       - `EngineSabotage`（先断动力与能量池：优先攻取 `EngineRoom`/`EnergyPool`，夺下即切断守方动力与照明/炮塔供电并阻止逃逸）
       - `MethodicalClear`（逐舱清剿：稳步清扫每层甲板，自身战损 `-22%`，推进速度 `-20%`）
     - 外部防守方案 `BoardingExternalDefense`:
       - `PointDefenseScreen`（满载近防拦截网：外挂 PD / `ReconPdPod` 对接驳艇/破甲舱拦截杀伤 `+35%`，额外消耗热负荷）
       - `EscortIntercept`（护航舰外围截击：联合同星系友舰 `ExternalCraftDockRack` / 护卫舰拦截敌方增援通道，压低敌方接驳投送效率 `-30%`）
       - `EmergencyBreakaway`（紧急机动甩脱：只要主/备动力室尚存即以加速机动把敌方接驳损耗提高 `+40%`，但降低本舰主炮命中）
     - 内部防守方案 `BoardingInternalDefense`:
       - `BulkheadChokepoint`（装甲隔舱逐层死守：所有未破损舱壁防御 `+30%`，拖延时间等外部援军）
       - `TacticalDepressurize`（战术抽真空放气阀：主动将接敌前线 `OpenMegaBay` 与非核心舱室抽成真空——凡 `vacuum_sealed == false` 的敌方突击队承受严重缺氧减员与战力 `-45%`，而全密封部队如 `VoidRanger` / `GenePaladin` / `Silicant` 免疫！同时需承担该舱室未撤离平民的附带伤亡与士气代价）
       - `CounterAttackSortie`（精锐反冲击夺回破口：以舰内 `HeavyMarineBarracks` 守军与新登舰友方援军主动反推，若把所有破口格夺回即立即击退跳帮！）
   - **实时外部友舰增援机制（`BoardingReinforcementOrder`）**：
     - 攻守双方均可由**同星系任意友军/盟军（含 `TradePact`/同阵营反虫盟友）未跃迁舰船**发起 `ReinforceShipBoarding` 指令（AI 每日战术自动调用）。
     - **守方增援（反跳帮救援）**：从同星系友舰抽取已登舰陆战单位（`ship_ground_slices`）或富余海军陆战分队，经由目标舰**尚未被攻方占领且未被抽真空封死的友方外露气闸格**强行对接（受攻方舰队外圈近防拦截扣除真实接驳战损，战损严格同步 `OriginCohort` 死亡统计），直接作为真实守军投入目标舰 `ship_ground_slices` / `ship_cohorts` 参与次日舱内反击！
     - **攻方增援（多舰续波/换防接力）**：攻方除初始发起舰队外，同星系其他友舰/新赶到的增援舰队均可向 `camp.staged_attacker_pool`（由来源船只转移进入跳帮战区实兵池）追加投送突击队，通过已占破口或新破口涌入船内；**即便首波母舰被打沉或撤离，已登舰的突击队也不会凭空蒸发**，而是变为孤军继续作战直到战死、俘获目标舰或被后续友舰救出/接应！

2. **`crates/sc-core/src/v2/military.rs` + `crates/sc-core/src/v2/ground_warfare.rs`（制空与占星分离）**
   - 在 `StarSystemV2` 新增 `#[serde(default)] pub orbital_control_by: Option<PolityId>`（向后兼容旧存档）。
   - `military.rs:4250` 改写为两分支：
     - **若该星系没有任何 `ColonizationStage::Operational` 且属于敌方的星球**：打爆星港直接设置 `orbital_control_by = Some(att)` **且** `occupied_by = Some(att)`（保留哨站/矿区星系的轻快占领，且完美兼容现有无星球/纯星系单测！）；
     - **若该星系存在 >=1 颗敌方 `Operational` 星球**：打爆星港只设置 `orbital_control_by = Some(att)`（获得 `500 bp` 制空战分 + 切断该星系星港补给与贸易 + 允许轨道封锁轰炸削弱地表工事），**绝不提前设置 `sys.occupied_by`**！唯有等陆军登陆战役（`LaunchPlanetaryInvasion`）打下该星系全部敌方运营星球地表（`pf.surface_controller == Some(att)`）后，才确立 `sys.occupied_by = Some(att)` 并授予剩余 `1,000 bp` 占星战分！
   - **轨道压制轰炸（`OrbitalBombardment` 自动协同）**：当攻方掌控 `orbital_control_by` 且舰队留驻轨道时，每日按火力对敌方地表要塞等级（`fort_level`）与露天守军施加有限削弱（地下溶洞 `SubterraneanVaults` 对轰炸减伤 `75%`），迫使陆军入洞血战而非无脑轰平。
   - **AI 陆军两栖调度器（彻底消灭 `CompletedPlanetaryInvasions = 0`）**：
     - 升级为**日级快速触发 + 月级运兵编组**：
       1. 月结时，处于战争或准备对野生据点发动清剿的 AI 政权按目标星球的 `PlanetaryTheater` + `vacuum_toxic` 征募克制兵种，并将其装船编入主力舰队或专门的「两栖突击分舰队」；
       2. 日级 `ai::react_daily` 检查：**凡某星系已取得 `orbital_control_by == Some(pid)` 且存在未陷落敌星（含野生阵营据点）**，正在轨道上的带兵舰队**立刻当日发起 `LaunchPlanetaryInvasion`**（不再傻等月末或打完星港就开走！）；若当前制空舰队没带够兵，AI 锁定 1 支护航舰队留守轨道维持制空，同时从最近有兵的友好星球调度载兵舰队跃迁驰援登陆！

3. **`crates/sc-core/src/v2/wild_factions.rs` + `crates/sc-core/src/v2/void_swarm.rs`（四大非对称大入侵事件链）**
   - 为 `WildFactionState` 增加状态机 `invasion_phase: WildInvasionPhase`（`Dormant / Probing / EscalatingCrusade / ActiveInvasion / CoolingDown / Purged`）、`controlled_systems: BTreeSet<SystemId>`、`controlled_planets: BTreeSet<PlanetId>`、`crusade_target_polity: Option<PolityId>`、`invasion_waves_spawned: u32`。
   - **四家各自的非对称大入侵算法**：
     1. **铁牙孢子战帮（`IronfangHolds` — 孢子大远征 `SporeWaaagh`）**：
        - 平时靠回收全银河海战残骸与边境劫掠积攒 `ecological_stock`（废料孢子）和 `momentum_bp`（战意）；
        - 当 `ecological_stock >= 2_400` 且 `momentum_bp >= 5_500`（或在 `Y14–Y28` 首次达标爆发），触发全银河关键帧公告 **`【铁牙孢子大远征】`**！
        - 舰队上限在大远征期从 `10` 扩至动态规模（随夺取的孢子前哨星数量增长，硬顶 `32` 艘主力废料战舰+重装跳帮冲撞船，**主动对人类主力舰发动高频跳帮夺船/砸舱**！）；
        - 打下星系制空后立即投放**孢子登陆舱**发动真实行星陆战（`IronfangMob + SlagLobber + Juggernaut`），攻陷星球后将其转化为**铁牙孢子占领星**（人类原住民转入地下抵抗/暂冻产出而不非法销毁自然人 `OriginCohort`！），该星每月向铁牙贡献额外废料孢子，形成真实滚雪球威胁；
        - 负反馈与反制：一旦铁牙连续 6 个月未打赢大战或主战群被击溃，`momentum_bp` 崩盘触发「部族内讧分裂」（每月自损 `-12%` 废料与散兵），人类联军趁机陆军登陆收复孢子星并清剿铁牙老巢。
     2. **裂隙熵蚀战团（`InversewakeCovenant` — 亚空间裂隙大入侵 `RiftIncursion`）**：
        - 持续向低幸福度/高疲劳度人类星球渗透 `planetary_corruption_bp`；
        - **由内而外地表暴动**：一旦某星球 `corruption_bp >= 7_500` 且未被领主清扫，不再只是扣 250 稳定度了事，而是**直接在该星球地表引爆「熵蚀异端起义战役」**（在本国星上生成一支由 `InverseHushZealot + RiftStalker + BoneGuard` 组成的叛军直接与当地驻军开打陆战！）；
        - 若邪教暴动得手或全银河腐化总积分突破阈值（约 `Y24–Y38` 或战乱期），撕开**「裂隙大远征」**，刷出高电子战+恐惧光环的裂隙战群（上限 `24` 艘）强攻腐化星系、高频跳帮人类战舰（常规船员受 `-25%` 恐惧士气惩罚，**唯有曜髓基因禁卫免疫并反杀**！），必须出动基因禁卫护舰/登星并清剿裂隙母巢。
     3. **硅枢铸炉修会（`SilicantConcord` — 遗物回收圣战 `RelicCrusade`）**：
        - 平时保持中立技贸；当任意人类巨企突破 **`Gen.4+`** 关键前沿、或某人类大国独占 `>= 3` 颗高品矿/火山/荒岩星且拒签技贸协议时，触发 **`【硅枢铸炉回收圣战】`**（典型窗口 `Y30–Y42` 或 `Y65–Y85` 战后科技爆发期）；
        - 派出重甲热能+强护盾铸炉舰队（上限 `20` 艘）与**全真空/极温免疫的机械陆战军团（`CyberGuard + AnvilWalker + SearAdept`）**强登目标矿星或对高科技战舰发起「蓝图提取跳帮」；
        - 独特双解博弈：目标领主可以选择**签署「遗物供奉协定」**（交出一次技术版税/矿产贡赋立刻止战换取研发协同），或集结装甲/极境游骑兵打赢登陆战并反推硅枢老巢夺取巨额材料/前沿突破遗产！
     4. **织星古舟遗裔（`StarweaveCourt` — 反霸斩首奇袭 `ProphecyStrike`）**：
        - 严格受限于不可再生的 `ark_souls`（初始 `18,000`，每失一舰或百名精锐永久扣减），因此**绝不打消耗占地战**；
        - 当某人类霸主星系占比 `>= 26%`（或有人对其宣战/骚扰古舟航线）时，发动 **`【织星预言斩首突袭】`**（上限 `12` 艘极速高闪避战舰），专挑霸主旗舰发动**高速精锐跳帮斩首**（试图瘫痪/夺取旗舰核心）或精准奇袭边境科研/高价值星球抢夺战略库存，打满 `12` 个月或魂火损失达 `15%` 阈值立刻全速跃迁撤回古舟！
   - **多危机错峰节奏控制（Lua `v2_rules.lua` 热重载）**：
     - 引入 `CrisisDirectorConfig`（外置 Lua 参数，支持 `staggered_multi_crisis` 默认全开错峰 / `swarm_only` / `all_out_chaos`）：
       - **早中期（Y08–Y42）**：铁牙孢子大远征 + 裂隙腐化起义/远征 + 织星反霸奇袭交替活跃，逼出各国陆军常备军、曜髓基因禁卫与跳帮防线，但通过**全银河野生侵略并发上限（同时最多 1 个大型野生大远征处于 `ActiveInvasion` 期，另加局部奇袭）**防止 Y025 把 7 文明一波团灭；
       - **中期主危机（Y45–肃清）**：深空噬星虫潮爆发；虫潮期铁牙与硅枢进入低烈度自保/偶发混战（甚至可能与虫潮互殴！），人类进入联防；
       - **后期再燃（Y68–Y100）**：虫潮肃清后，硅枢铸炉回收圣战（因各国此时已达 `Gen.4–6`）与残存野生阵营大远征再度点燃后期银河！

4. **新增 `SeatCommand` & `SeatView` 契约**
   - `SetShipBoardingDoctrine { ship_id, ext_offense, int_offense, ext_defense, int_defense }`（按单舰或整支舰队预设内外跳帮攻防方案）
   - `ReinforceShipBoarding { target_ship_id, source_fleet_id, side_role: "attack"|"defend", unit_kind: Option<String>, heads: i64 }`（战中呼叫同星系外部友舰紧急增援接驳！）
   - `TriggerBoardingEmergency { target_ship_id, action: "vent_frontline"|"seal_core"|"counter_sortie"|"scuttle_charge" }`（舰内指挥官关键时刻应急决策：战术抽真空放气阀 / 锁死核心舱 / 反冲击夺破口 / 终极自毁防止旗舰落入敌手）
   - `SeatView` 新增投影：
     - `ViewBoardingCampaign` 升级为 **3D 多甲板态**：包含 `decks` 逐层格状态、`breach_faces`、`active_reinforcements`（正在接驳的外部友舰增援列表）、攻守双方的 `ext/int` 方案标签、可呼叫增援的同星系外部友舰列表 `available_reinforcement_fleets`、应急操作按钮状态；
     - `ViewStarSystem` 新增 `orbital_control_by` + `occupied_by` 明确区分「仅制空封锁（待登星）」与「完全占领」；
     - `ViewWildFactionCard` 新增 `invasion_phase`、`controlled_systems_count`、`controlled_planets`、`active_crusade_target`、`threat_meter_bp`。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 跳帮触发放宽 + 外部接驳损耗 + 内部多甲板战斗数学（纯整数定点）

1. **高频跳帮触发条件（`check_target_compromised_for_boarding` 升级）**：
   - 旧版要求 `hp <= 70%` 或推进瘫痪才允许跳帮，导致满编主力舰在炮战前几回合根本不触发跳帮。
   - 新版满足以下**任意一条**即允许发起多甲板跳帮：
     1. 目标舰当前护盾归零（`deck_runtime.shield_hp_milli == 0`）或任意外露 `FaceId` 表面破口（`surface_hp_bp < 5_000`）；
     2. 目标舰血量 `<= 85%`（大/泰坦舰外舷炮战 1–2 天即进入跳帮窗口！）；
     3. 推进瘫痪 / 燃料枯竭 / 缺员 / 外挂近防全部损毁；
     4. **强行突击模式（Assault Force-Entry）**：攻击舰队拥有专用 `AssaultShuttleHangar` 或 `ExternalCraftDockRack`（或为铁牙/织星/裂隙精锐跳帮舰队），即使目标舰完好也可硬顶满载近防网强行凿甲接舷（承担更高首波接驳拦截战损）！
2. **外部接驳拦截与投送公式（含外部友舰增援）**：
   - 每次初始登舰或战中外部增援呼叫，计算目标舰存活外挂防空值 `pd_screen = sum(active PointDefenseArray + ReconPdPod) * ext_def_mult_bp / 10_000`，叠加同星系敌对护航截击修正 `escort_mult_bp`：
   - 接驳拦截战损率：
     $$\text{transit\_loss\_bp} = \text{clamp}\left(\frac{\text{pd\_screen} \cdot 10000}{\text{pd\_screen} + \text{shuttle\_armor\_rating}}, \; 200, \; 4800\right)$$
   - 若为**守方友舰反跳帮增援**，改由**攻方封锁舰队外圈 PD**计算拦截率，且友方增援直接对接目标舰**尚未被攻方占领的友方外露气闸格**（若全部外露面均已被攻方封锁，则无法安全对接或必须硬闯破口，拦截损耗 `+1500 bp`）。
   - **每日接驳运力上限**：每艘外部增援船按自身 `AssaultShuttleHangar`（每舱 `2,500` 人/日）+ `ExternalCraftDockRack`（每架 `1,200` 人/日）+ 通用救生/交通艇（每船 `400` 人/日）决定单日可投送人数，杜绝一艘小护卫舰 1 天瞬间塞进 5 万人的穿帮现象！
3. **100% 守恒的「在舰攻方实兵池（`EmbarkedBoarderCohort`）」**：
   - 旧版致命缺陷：攻方士兵没有真正离开攻方母舰，只是远程映射计算！
   - 新版严格执行**实兵转移守恒**：
     - 发起跳帮或调用 `ReinforceShipBoarding` 时，真实从来源舰船的 `ship_cohorts` + `ship_ground_slices` 扣除 `take` 名有源士兵 `(origin_planet, unit_kind)`：
       - 先扣除接驳拦截战损 `loss = take * transit_loss_bp / 10_000`，立即调用 `apply_cohort_casualties_by_origin` 同步核减 `PlanetPopPool`；
       - 剩余 `landed = take - loss` 真实写入目标舰上的 `camp.attacker_cohorts`（攻方在舰实兵池，按 `(origin_planet, unit_kind)` 记录）或守方目标舰的 `ship_cohorts` / `ship_ground_slices`（守方救援兵）；
     - **守恒不变式**：任意时刻 `PlanetPopPool.assigned_ship_persons` 必须精确等于「全银河所有舰船 `ship_cohorts` 之和 + 全银河所有活跃跳帮 `camp.attacker_cohorts` 之和」！
     - **战役结束自动结算**：
       - 若攻方夺舰成功：`camp.attacker_cohorts` 直接转为新夺取舰船的 `ship_cohorts` / `ship_ground_slices`（零损耗、零人口漂移！），残余守方军人/平民按现有机制转为 `Prisoner`；
       - 若攻方主动撤离或攻方全歼：幸存攻方自动搭乘同星系存活友舰撤回（写回友舰 `ship_cohorts`），若同星系无友舰可撤则就地投降转为目标舰 `Prisoner`！
       - 若目标舰在跳帮期间被炮火彻底击沉（`hp_milli == 0`）：目标舰守军 + `camp.attacker_cohorts` 全部同步执行 `apply_cohort_casualties_by_origin` 核销，绝不漏算 1 个人！
4. **3D 多甲板拓扑与内部胜负条件**：
   - 攻击方从 `entry_breach_cells`（外露面格）沿 3D 6-邻接图（同层 `±row/±col` + 跨层竖井 `±z`，其中有 `ServiceTrunk` 的格跨层推进速率 `1.35×`，无竖井的普通隔舱跨层需破甲钻孔 `0.65×`）逐格推进；
   - **战术抽真空（`vent_frontline`）**：把指定前线非深核格标记 `depressurized_cells`，持续 4 天；格内所有 `vacuum_sealed == false` 的双方部队承受额外每日 `6%` 窒息伤亡与 `-45%` 战力，且该格平民承受附带伤亡（引发人道/战争疲劳惩罚）；
   - **内部胜利判定**：攻方同时控制所有 `CitadelBridge` 格 **或** 控制 `>= 65%` 舰船总格数且夺下全部 `EngineRoom`/`EnergyPool`（或守方武装力量归零），即宣告**整舰夺取成功**！相反，若守方靠外部增援反推夺回全部 `entry_breach_cells` 且歼灭/俘获全部 `camp.attacker_cohorts`，即宣告**跳帮彻底击退**！

### 3.2 野生阵营占领人类星球时的自然人守恒协议（零漂移核心！）
- 当铁牙（孢子占领）或裂隙（邪教暴动陷落）或硅枢（铸炉接管）陆战攻陷一颗人类运营星球时：
  - **绝不直接销毁星球 `PlanetPopPool` 或改变人类总数！**
  - 保留 `pl.owner_polity` 的底层人类 `PlanetPopPool` 人口池完整不变，通过新增 `pl.wild_occupation_by: Option<PolityId>`（同步设 `sys.occupied_by = Some(wild_pid)` 与 `pf.surface_controller = Some(wild_pid)`）接管星球控制权：
    - 被占领期间，该星税收与国内企业不再向原人类政权缴税，转而为该野生阵营按月提供对应的非人类生态资源（如铁牙废料孢子 `+180/月`、裂隙熵蚀充能 `+150/月`、硅枢铸炉矿石 `+200/月`），且本地人口承受轻微战时压迫（不改变总人口账本守恒）；
    - 一旦人类联军打赢太空制空并发动 `LaunchPlanetaryInvasion` 击败野生守军，立即清除 `pl.wild_occupation_by`、归还原属政权（或解放者），并给予解放战利品与稳定度回升！

---

## 4. 关键风险、边界陷阱与逃生舱

1. **风险 1：增援接驳导致 `OriginCohort` 人口账本漂移（`!= 0 persons`）**
   - *失效场景*：跳帮中途目标舰被击沉、或某攻方舰队撤退、或和平条约强制终止跳帮时，`camp.attacker_cohorts` 里的士兵既没扣减 `PlanetPopPool` 也没还回船上，导致 `verify_ship_cohort_conservation` 报错。
   - *逃生舱*：将 `camp.attacker_cohorts` 正式纳入 `reconcile_or_migrate_ship_cohorts` 和 `verify_ship_cohort_conservation` 的一等公民审计项；抽取单一出口函数 `conclude_boarding_campaign(world, target_ship_id, outcome)` 统一处理夺舰/击退/和平遣返/船沉殉难四种终局，任何移除 `active_boardings` 条目的代码都禁止裸调 `.remove()`。
2. **风险 2：强制陆军登星导致 AI 战争永久僵局（打爆星港但没带兵，耗死 50 年）**
   - *失效场景*：A 国清空了 B 国星系舰队并拆了星港，但 A 国主力舰队没装陆战队，结果 `occupied_by` 永远不变，战分不够签和约。
   - *逃生舱*：三层兜底——(a) 战争开启时 AI 每支主力舰队强制按 `15%–25%` 舰容配载克制兵种；(b) 若制空舰队兵力不足，日级 AI 自动将 1 艘护航留守维持封锁并呼叫最近载兵舰队驰援，同时允许**舰队富余海军陆战分队（超出 `crew_min` 的武装水兵）在紧急情况下作为临时海军陆战队强登**（战斗力打 65 折，防止绝对无兵卡死）；(c) 持续轨道封锁满 180 天后，守军补给枯竭战力阶梯衰减 `-35%`，确保强登必有结果。
3. **风险 3：老单测（`military.rs` 284 项测试）期望打爆星港即 `occupied_by`**
   - *失效场景*：部分测试构造的星系带有运营星球，直接测“舰队拆星港后 `sys.occupied_by == Some(att)`”或“和谈割星”。
   - *逃生舱*：无运营星球的星系保持拆星港即 `occupied_by`；同时检查 `military.rs` 现有单测——对明确测试“和谈割星逻辑”的单测，若其未测试陆战前置可直接预设 `surface_controller` 或给 `V2RulesConfig` 提供 `require_ground_invasion_for_operational_planets: bool`（默认 `true`），并在真实游戏与百年压测中严格开启 `true`！
4. **风险 4：跳帮无限拉锯拖死双方主力舰队（一艘泰坦在船内打 3 年，舰队动弹不得）**
   - *失效场景*：双方源源不断往一艘船里塞增援，造成几百天打不完的“凡尔登绞肉船”。
   - *逃生舱*：引入**舱内战损疲劳与结构失稳时钟**——同一场跳帮战最高上限 `45` 天（小船 `12` 天、中型 `20` 天、大型 `30` 天、泰坦 `45` 天），第 15 天起双方每日进入决战加压（火力 `+8%/天`），同时外部增援受每日气闸/破口吞吐上限约束，并记录单船单日增援次数上限 `1` 次/方，保证任何跳帮都在 1–6 周内打出惨烈而干脆的胜负。
5. **风险 5：四大野生阵营大入侵 + 噬星虫潮同时爆发，导致 Y030 人类提前灭绝**
   - *失效场景*：铁牙 30 艘 + 裂隙 24 艘 + 硅枢 20 艘 + 虫潮 100 艘同时砸向人类 7 国，直接灭世。
   - *逃生舱*：**银河危机导演并发配额（`CrisisDirector`）**——全银河同时最多允许 `1` 个野生阵营处于 `ActiveInvasion` 全面大远征态（其余只能处于 `Probing`/局部奇袭/腐化渗透态）；虫潮进入 `BroodInvasion` 时自动暂缓新开野生大远征（已在场孢子星保持驻防，且野生舰队与虫潮彼此敌对会互相厮杀！）；各野生阵营的占领星数设硬上限（铁牙 `<= 8` 星、裂隙 `<= 5` 星、硅枢 `<= 4` 星、织星 `0` 长期占星），既制造极大压迫感又永不提前毁局。
6. **风险 6：高频跳帮与日级两栖调度拖慢 100 年压测 `P95 > 12ms`**
   - *失效场景*：每天遍历全图 100 星系做 BFS 找运兵舰队或重建 3D 60 格跳帮图。
   - *逃生舱*：仅对「当前存在活跃战区或活跃跳帮」的星系执行日级检查（和平日 `O(1)` 跳过）；3D 跳帮图拓扑只读复用 `crates/sc-core/src/v2/ship/geometry.rs` 静态 `DeckGeometry`（零堆分配），且只在每场跳帮推进时访问活跃 `active_boardings` 集合。

---

## 5. 待核验的开放设计权衡

1. **正在进行跳帮的巨舰，能否同时继续承受外部太空炮火（以及友军炮火误伤风险）？**
   - 方案 1：跳帮进行期间，攻方舰队对正在被己方跳帮的敌舰自动转为“压制外舷近防（低船体毁伤、专打 PD/引擎）”以防把己方突击队和战利品一起炸毁，但第三方/虫潮火力照常轰击；
   - 方案 2：允许玩家选择“宁可玉碎继续齐射”或“停火保船夺舰”。哪种交互更简洁且不增加微操负担？
2. **铁牙孢子战帮（绿皮）跳帮夺取人类巨舰后，如何处理船体与归属？**
   - 铁牙是 `uses_human_population = false`，若夺下人类巡洋舰/战列舰，是直接将该舰改装为“铁牙改装掠夺巨舰”（原人类船员流亡/被俘、或原地转回逃生舱归还母国人口池保持 0 漂移），还是砸毁拆成巨额废料孢子 `ecological_stock`？
3. **和平条约签署时，仅掌握 `orbital_control_by`（未登星）的星系与已完成地表攻陷（`occupied_by`）的星系在战分与割地权重上如何配比？**
   - 建议：轨道封锁贡献少量战分（`500 bp`）但**不可割地**；唯有地表攻陷确立 `occupied_by` 才允许按 `Annex` 战争目标割让星系。是否需要针对 AI 在持久战里提供“围困投降阈值（如封锁 360 天+守军饿死自动开城）”？
4. **野生阵营大远征的时间轴编排：固定错峰剧本 vs 动态触发导演？**
   - 固定错峰容易每局雷同；纯动态触发怕 Y10 暴走或 Y90 都不触发。建议“**条件驱动 + 保底触发窗口 + 并发上限 1**”混合导演，如何确定四家默认触发窗口与 Lua 开关？

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

### Phase 0（基础底座与数据契约，零行为破坏）
- `StarSystemV2` 新增 `orbital_control_by`、`PlanetV2` 新增 `wild_occupation_by`、`ShipBoardingCampaign` 升级 3D 多甲板态与 `attacker_cohorts` 实兵池 + 攻防方案枚举、`WildFactionState` 增加大远征状态机、`V2RulesConfig`/`V2AiWeights` 补齐 Lua 热重载参数（全部 `#[serde(default)]`）。
- 验收：`cargo test --release --workspace` 全绿，旧存档反序列化兼容测试通过。

### Phase 1（三维多甲板高频跳帮 + 内外攻防 + 外部友舰实时增援）
- `boarding_combat.rs` 全面接入 `crates/sc-core/src/v2/ship/` 3D 多甲板拓扑；实现 4 组内外攻防方案、`ReinforceShipBoarding`（攻守双端外部友舰实时增援接驳 + PD 拦截 + 每日运力上限）、`TriggerBoardingEmergency`（战术抽真空/锁深核/反冲击/自毁）、统一终局结算器 `conclude_boarding_campaign`；解锁人类与野生阵营双向跳帮。
- 验收：专门单测覆盖「满血强登 vs 破口登舰」「战斗中途同星系友舰呼叫反跳帮救援逆转胜局」「攻方母舰撤离后在舰突击队续战与后续友舰增援」「战术抽真空对未密封部队杀伤 vs 极境游骑兵/基因禁卫免疫」「全程 `OriginCohort Drift == 0`」。

### Phase 2（制空封锁与强制陆军登星占领 + AI 两栖调度）
- `military.rs` 拆分 `orbital_control_by` vs `occupied_by`；`ground_warfare.rs` 接入轨道封锁轰炸与日级 AI 两栖登陆/野生据点清剿调度。
- 验收：单测验证「打爆星港仅得制空不占星 → 陆军登陆获胜才转 `occupied_by`」；10 年/100 年局不再出现 `CompletedPlanetaryInvasions == 0`。

### Phase 3（四大野生阵营非对称大入侵导演 + 少字多图 UI / CLI 同源联调 + 100 年压测）
- `wild_factions.rs` 升级 4 套非对称入侵机制（铁牙孢子大远征占星与跳帮、裂隙腐化引爆地表起义与远征、硅枢遗物回收圣战、织星限额魂火反霸斩首奇袭）+ `CrisisDirector` 并发节流 + 与虫潮协同；
- `projection.rs` + `sc-cli` + `ship_deck_svg.js` + `ship_cutaway_tabs_ui.js` + `ground_wild_ui.js` 同步渲染多甲板跳帮实时战况、外部增援一键呼叫按钮、制空/登星状态与 4 大入侵预警条。
- **100 年（36,000 天）基准压测硬验收门槛**：
  1. `Post-Genesis External Money Drift = 0 mCr` 且 `Human OriginCohort Drift = 0 persons`；
  2. 日跳延迟 `P95 <= 12.0 ms`，总耗时 `<= 420s`；
  3. **高频跳帮与增援**：100 年内真实发生跳帮战役 `>= 30` 场、外部友舰战中增援 `>= 10` 次、整舰成功夺取与击退并存；
  4. **真实行星陆战**：100 年内 `CompletedPlanetaryInvasions >= 20` 场（覆盖人类列强互攻 + 野生据点/孢子星收复清剿），至少 `>= 1` 个野生据点被人类联军成功清剿（`purges >= 1`）；
  5. **四大野生阵营均有实质存在感**：100 年内铁牙爆发大远征并占领过行星、裂隙引爆地表腐化起义/远征、硅枢触发遗物圣战或技贸博弈、织星发动斩首奇袭，且 7 文明在 Y045 前不被团灭、Y045 虫潮三幕正常上演并可被肃清。
