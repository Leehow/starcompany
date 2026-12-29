# Party A Quick Blind Analysis: 解构式皇家商议厅、零弹窗独裁与桂冠/宗座机制

> 独立撰写于阅读 `08_council_chamber_codex.md` 之前。

## 1. 核心判断与推荐方案

1. **用 `CouncilCharter` 取代硬编码政体枚举，并将既有 `RegimeKind` 降级为兼容派生视图**：
   - 将权力架构解构为 6 个正交数据字段：`sovereign_role`（亲政/共治/否决元首/合议首辅）、`minister_bench`（无/亲信廷臣/封地贵族/技术流官/议会多数派/硅基算法副脑）、`assembly_form`（无/贵族枢密院/等级三级会议/两院制/公民众议院/产业法团院）、`mandate_mask`（位掩码：`LOCAL_CIVIC | TAX_BUDGET | WAR_PEACE | MINISTER_VETO | CHARTER_AMEND`）、`speaker_power`（君主兼任/程序议长/强权首辅）、`ceremonial_wings`（宗座归属 × 4 桂冠归属）。
   - **铁律（权责守恒，杜绝逃课）**：绝不允许“零放权白嫖无限并发”。每新增 1 条大臣并发通道必须绑定真实的派系/个人执行偏置；无根基亲信最多仅扩 `+1` 辅助通道且激怒被排挤大贵族；唯有真正放权给贵族/议会，或后期投入真实超导/机械/电力建成**机械飞升中枢超算**，才可突破并发天花板。
   - **兼容 `rebellion_regime.rs`**：`ParliamentState` 复用为商议厅实例容器，根据 `assembly_form` 决定席位加权来源（贵族/教团/星球识字市民/产业法团），`1A` 共和革命不再是二元切换，而是将 `sovereign_role` 与 `mandate_mask` 强制改组为议会主导宪章。
2. **零弹窗独裁三机制的清晰体验边界**：
   - **并发通道**像公司船台位一样展示在顶栏（如 `御案通道 2/2 占用`），零弹窗骚扰；
   - **报喜不报忧粉饰**严禁篡改国库/市场物价等硬账本，**仅作用于远方星球政治/社会遥测**（未核验贪腐、底层怨气、地下密约、外思潮渗透），并在 UI 明确标注 `【奏报滞后 X 月 · 未经钦差实核】`，让玩家明明白白做“派通道亲查还是赌信任”的抉择，绝不误判为 UI Bug；
   - **地方躺平**表现为：分权大臣/地方议会在授权预算内自动处理 `UnrestStage::Warning` 级局部缺粮与产线微调，纯独裁则关闭地方自动微调。
3. **人物池零膨胀与《大独裁者》闭环**：
   - 贵族/总督直接复用现有 `NobleHouse` / `Governor`；仅新增硬封顶 `<= 12` 人的轻量 `NotableCharacter` 池（零 `PlanetPopPool` 耦合，津贴走 `Polity -> Households`）。
   - 全部桂冠/宗座支持 `SelfHeldCrown`（自封），把浮夸全称直接同步至外交界面与联机公司 `Seat::Corp` 的军购公文抬头；高识字社会触发经由 `strata::move_persons()` 严格守恒的真人才外流敌国 + 地下讽刺读物反噬，低识字神权社会触发贵族高价抢购陛下御作（`NobleHouse -> Households/Polity`）与个人崇拜剧场，后期机械/灵能飞升达标则逆转为真实超人能力。

## 2. 关键权衡与避坑
- **改宪防白嫖**：改组 `CouncilCharter` 须经过 `AmendCouncilCharter` 政治博弈——扩权顺风，**收权（裁撤议会/剥夺贵族内阁席位/自封活神）**直接触发既得利益方阻击、威望扣除乃至 `UndergroundPact` 政变。
- **粉饰遥测性能与确定性**：每星仅用 6 个 `i32` 字段做定长环形滞后缓存（每国 ~1 KB），纯整数衰减计算，完全并入 `SeatObservation` 白名单，零性能负担且 1T/6T 比特一致。
- **防议会弹窗轰炸**：常规低争议民生案由议会月结自动表决落地写进月报；只有触发 `VetoWorthy`（砍军费、废首都契约、高税变、宣战）才推入领主关键决策卡。

## 3. 最小分期接入 `06_final_design.md`
- **Phase 2B**：落 `CouncilCharter` + 兼容 `rebellion_regime.rs` + 并发国务通道 + 遥测滞后与地方自动兜底开关；
- **Phase 3B**：落 `NotableCharacter`（<=12 人上限）+ 宗座活神 + 桂冠殿《大独裁者》全衔自封与人才外流；飞升超算/灵能直连走既有 `AscensionSignal` 钩子。
