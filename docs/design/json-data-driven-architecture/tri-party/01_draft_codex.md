# StarCompany V2 全量数据驱动重构｜Stage 1 独立设计稿

## 1. 核心论点与边界裁剪

**把 JSON 当作游戏定义的源代码，把加载器当作离线编译器，把 Rust 当作具有固定指令集的确定性执行引擎。** Mod 的表达能力取决于引擎提供的行为原语及其组合能力。数据外置率与内容可扩展性须分别验收。

划分三个正交维度：

| 维度 | 闭合 Rust 内核 | 开放 JSON 定义 |
|---|---|---|
| 身份 | 账户类型、所有权类型、命令种类 | 资源、兵种、建筑、舰装、阵营、虫株、事件 ID |
| 行为 | 清算、伤害结算、人口迁移、寻路、随机采样 | 行为选择、触发条件、效果组合、目标筛选 |
| 数值 | 整数单位、舍入规则、溢出策略、守恒约束 | 系数、阈值、上下界、矩阵、曲线、配方 |

判断原则：增加一个实例若只需提供已有算法的输入，就应开放 ID；若需要引入新的状态转移或守恒关系，必须增加 Rust 行为原语。

例如 `GroundUnitKind` 最终拆成 `UnitId + UnitSpec + UnitCapabilities`，`HullArchitectureStyle` 暂保留闭合枚举，因为不同舰内布局可能需要独立生成算法。新增野生阵营可复用现有布局，自定义舰队、驻军、奖励与生态参数。

**Lua 最终退出 V2 权威模拟。** 规则、AI 权重迁入 JSON；月度事件迁为有界 `Trigger → Condition[] → Effect[]`，禁止循环、递归、动态代码及直接写世界。迁移期间保留旧事件适配器，冻结版本并纳入回放身份。拒绝通用公式解释器、运行时 ECS 重写、全局可变 Registry、自动猜测存档迁移以及复用 V1 浮点 schema。

## 2. 整体架构与模块契约

新增独立 `sc-v2-data`，单向依赖，避免 V1 污染及 `sc-core ↔ sc-data` 循环。

```text
编译期
  sc-v2-data/src/{ids,raw,spec,units,opcodes}.rs
       ├── 生成 schema/v2/*.schema.json
       └── 定义 CompiledGameData 与行为参数 ABI
加载期
  data/v2/manifest.json + mods/<id>/manifest.json
       ↓ resolve → parse → patch → link → validate → compile
  sc-v2-data/src/{loader,patch,link,validate,compile,fingerprint}.rs
       ↓                         ↓
  Arc<CompiledGameData>      CanonicalPack → sc-storage
运行期
  sc-server/RoomActor ──┬── WorldV2（动态状态）
                        ├── Arc<CompiledGameData>（只读）
                        └── SeatCommand → sc-core → SeatView
                                    ↓             ↓
                              SQLite 日志     web/js + sc-cli
```

```text
data/v2/
  manifest.json
  rules/{economy,governance,science,crisis}.json
  catalogs/{resources,buildings,recipes,ground_units}.json
  ships/{chassis,modules,fitouts,architectures}.json
  combat/{terrain,damage,boarding}.json
  factions/{wild,swarm,strains}.json
  ai/{sovereign,corp}.json
  events/*.json
  locales/zh-CN.json
mods/<id>/{manifest.json,definitions/,patches/,locales/}
```

建议核心接口：

```rust
pub struct UnitId(pub(crate) u32);
pub struct CompiledGameData {
    pub identity: DataIdentity,
    pub rules: Rules,
    pub ai: AiWeights,
    pub units: Dense<UnitId, UnitSpec>,
    pub bom: Box<[Ingredient]>,
    pub events: Box<[EventPlan]>,
    pub catalog: Catalog,
}
pub struct RoomRuntime {
    pub world: WorldV2,
    pub data: Arc<CompiledGameData>,
    pub epoch: u64,
}
pub fn compile(stack: &PackStack)
    -> Result<CompiledGameData, Vec<Diagnostic>>;
pub fn step_day_v2(w: &mut WorldV2, d: &CompiledGameData)
    -> Result<DayReport, CoreError>;
pub fn apply_command(w: &mut WorldV2, d: &CompiledGameData,
    cmd: SeatCommand) -> Result<(), CoreError>;
pub fn project(w: &WorldV2, d: &CompiledGameData,
    seat: SeatId) -> SeatView;
```

`RoomRuntime` 不实现 `Serialize`。`WorldV2` 最终删除 `rules_cfg`，快照通过外层 `SnapshotEnvelope{schema_version,engine_abi,data_fingerprint,epoch,last_seq,world}` 绑定定义。显式借用 `&CompiledGameData`，避免 `#[serde(skip)]` 反序列化后隐式装入错误默认值。

`GET /api/v2/catalog?fingerprint=...` 返回该版本可公开目录，隐藏情报由 `SeatView` 按席位投影。命令传稳定字符串 ID 与预期 epoch，Actor 校验后转密集 ID。CLI 共用 DTO，JS 只呈现服务端生成的数值、提示和可执行动作。

## 3. 核心算法、数据结构与正确性不变量

### 3.1 分层合并与链接

`manifest` 声明 `id/version/schema/requires/conflicts/files`。用户指定有序栈，验证依赖版本、拓扑顺序及冲突；文件只按清单顺序读取。禁止目录逃逸、重复 JSON 键、跨包冒名定义。

```json
{
  "patches": [
    {
      "target": "ground_units/base:line_infantry",
      "set": {"attack_per_100": 12},
      "remove": ["/batch_bom/base:rare_gas"]
    }
  ]
}
```

- `definitions` 只新增，ID 使用 `namespace:local_id`，重复即失败。
- `set` 对对象递归合并，标量覆盖；普通数组整体替换。BOM、配方、装备槽等按稳定键组织，禁止数组下标补丁。
- `replace` 整体替换目标，`remove` 必须命中；显式删除实体后重新检查全部引用。`null` 不承担删除语义。
- 记录每个叶子的 `(pack,file,JSON Pointer)`。不同 Mod 写同一叶子或覆盖祖先节点，默认报冲突；后者须声明针对前者的 `overrides` 才允许覆盖。

解析保留数字词法，拒绝小数、指数、超范围整数。每层检查字段和操作是否合法，合并后执行严格 DTO、必填字段、单位范围、跨字段约束、外键、科技依赖环、矩阵完备性及资源预算检查。错误同时报告引用处与定义来源。

### 3.2 密集表与整数算法

各类型独立分配 ID。基础条目固定兼容顺序，扩展条目按规范 ID 字节序排列。加载期使用 `BTreeMap<String,Id>` 链接，运行期使用 `Box<[T]>`；闭合枚举采用 `[T;N]`。BOM 编译为连续池及 `(offset,len)`，地形矩阵按 `unit*N_terrain+terrain` 索引。文本独立置于冷数据目录。

原 `GroundUnitKind::ALL` 实际 **21** 项，`bit_mask()` 使用 `u32`。开放前必须迁移到按目录长度分配的 `Box<[u64]>`，第 `i` 位定位为 `(i>>6,i&63)`，禁止旧枚举序号继续充当持久身份。

虫潮保留现有运算顺序。令 `B=10000`，`C` 为文明战力，`I` 为强度，`D` 为波次除数，`U` 为未缩放战力：

```text
T = floor(floor(C*k/B)*I/B)
R = max(r_min, floor(floor(T/max(D,1))*B/U))
S = clamp(isqrt(R*B), s_min, cap)
stat = clamp(floor((base*S+B/2)/B), lo, hi)
```

`k、r_min、s_min、cap、lo、hi` 外置，`U>0` 由编译及生成约束保证。保留逐次截断，禁止代数合并改变结果。非负量与有符号税率分别指定舍入策略。加载期依据允许的世界规模推导乘积上界，运行期 `checked_*` 和 `i128` 中间值兜底。

Rayon 共享同一日的不可变数据引用；并行阶段生成局部结果，按稳定实体 ID 与事件序号归并。保留既有 RNG 消耗顺序，禁止根据线程完成顺序抽样或提交。

### 3.3 守恒由写入权限保证

JSON 效果只能请求 `TransferMoney`、`MoveCohort`、`ConsumeGoods`、`GrantResearch` 等闭合操作。所有货币和人口写入经过账户及人口事务接口，提交前验证：

```text
Σ Δbalance_mCr = 0
ΔExternal_mCr = 0
Σ Δpersons = births − deaths
迁移、征兵、复员各自 Σ Δpersons = 0
```

分摊先计算整数商，余数按稳定 ID 顺序分配；余额不足、越界或非法来源使整笔事务失败。虫群零人类乘员由生物实体类型强制，野生奖励不得开放凭空发钱操作。未完成写入路径收口的领域禁止开放对应 Mod 效果。

### 3.4 指纹、存档与热重载

```text
F = SHA256(canonical(schema, engine_abi, ordered_stack,
                     merged_definitions, id_mapping, event_version))
L = SHA256(canonical(id_mapping, state_shapes, behavior_bindings))
```

规范编码固定字段顺序、整数表示、长度边界及数组顺序。SQLite 增加 `v2_data_packs(F PRIMARY KEY,manifest,canonical_blob)`，同一数据版本只存一次；快照引用 F，`v2_cmd_log` 增加有序 `DataChanged(seq,day,old_F,new_F)`。回放从快照起按序加载历史包，缺包或 ABI 不支持立即停止。

热更仅允许 `L` 相同且差异全部属于白名单字段。价格、未来生成权重可热更；ID、槽位、人口滞后队列长度、行为绑定及未分类字段默认新局生效。已签合同、在建订单、`FrozenShipSpecs` 保留签订或生成时数值。

```text
Compile → Validate → Prepare(all target rooms)
→ 日界线暂停并等待 Rayon join
→ SQLite 单事务持久化包与各房间切换记录
→ Publish Arc → Resume
```

准备失败全部取消；提交后崩溃依据日志恢复。跨房间协调期间阻止目标房间跨越屏障，禁止逐房间边校验边发布。

## 4. 关键风险与逃生舱

| 失效场景 | 精确缓解与回退 |
|---|---|
| 默认参数历史分叉 | `types.rs` 虫潮冷却 360 日，Lua 为 120 日，源码注释与 cap 也有差异。分别导出实际加载值、测试默认值、旧档值，逐项确认基线，禁止静默统一。 |
| 旧档缺失历史参数 | 保留 `LegacyWorldV2` 解码器，以嵌入规则叠加对应版本历史基础包；无法证明来源时保留原档并拒绝推测恢复。 |
| 新兵种突破 32 位 | 开放前替换全部掩码、招募遍历、跳帮筛选及 AI 候选表；未迁完只允许修改现有 21 项。 |
| 修改资源导致库存错位 | ID 映射纳入 L；结构变化禁止原地切换，后续显式迁移按字符串键重映射，非零库存删除必须拒绝。 |
| 极端 Mod 触发除零或爆量 | 验证阈值严格递增、冷却正值、波次上限、乘积上界、事件展开预算；超限整包拒绝。 |
| 重载与存档竞争 | Actor 单写，快照与切换共享序列号；提交后发布失败则暂停恢复，禁止继续旧版本执行。 |
| 中文描述包含过期数值 | `+140`、`1.50×` 等改为 Rust 模板参数渲染；缺翻译回退稳定 ID，缺图标使用内置占位。 |
| 开放阵营仍依赖硬编码判断 | 将 `SilicantConcord` 特判拆为研究奖励效果；未迁移的特殊行为明确限制可绑定原型，禁止宣称完全开放。 |

## 5. 待文献与开源实现核验的分叉点

1. **持久 ID 策略**：比较固定基础槽位＋排序扩展与存档自带符号表，核验大型 Mod 栈更新时迁移成本及确定性。
2. **事件表达力**：检查现有月度 Lua 的实际控制流，验证有限条件树和效果列表能否覆盖全部事件，是否需要有界多阶段事件状态机。
3. **数据布局**：比较 AoS、冷热拆分与 SoA 在跳帮、市场清算实际访问模式下的缓存收益，避免未经测量全面改写。
4. **原子切换**：核验当前各房间 SQLite 连接及事务归属，确认单事务协调是否成立；若跨数据库，优先退回单房间显式热更。
5. **整数守恒证明**：核验现有 SFC 账户边界、出生死亡口径与舍入算法，确定哪些属性可由类型和事务构造保证，哪些需要全局审计。

## 6. MVP 分阶段迁移与硬门禁

| 阶段 | 交付范围 | 验收门槛 |
|---|---|---|
| **Phase 0 基线** | 建立编译器、Schema、指纹、旧配置导出及确定性对照，不改变执行路径 | 312+ 测试全绿；固定种子记录逐日状态摘要；实际配置与默认值差异全部登记；非法包测试全部拒绝 |
| **Phase 1 最小闭环** | 迁移规则、AI、21 兵种静态表，保留枚举；打通单字段 Mod、目录、SQLite 归档、热更回放 | 修改攻击力无需编译；基础包逐日摘要与旧引擎一致；切换前后存档重放一致；静态目录增量不进入快照 |
| **Phase 2 内容扩展** | 开放兵种、建筑、配方、舰装、野生原型、虫株，随后贯通资源库存与市场 | ≥65 兵种覆盖位集边界；新增资源贯通生产、交易、消耗、存读档；双 Mod 冲突定位准确；1 线程与多线程逐日一致 |
| **Phase 3 全域收口** | 完成经济、研发、战斗、AI、事件及剩余领域迁移，删除 V2 Lua 权威入口和重复默认值 | 参数清单覆盖率 100%，保留常量均有算法理由；400 年 144,000 日 P95 ≤12ms；资金与人口审计偏差均为 0 |

**每个 PR 独立可合并**：旧实现对照 → 新表等价 → 切换唯一读入口 → 删除重复来源。每步执行 `cargo test --release --workspace`，原有测试不得减少；同机同种子 100 年基准取三次中位数，建议墙钟回退不超过 5%（约 175.08s），目录查表单次堆分配为零。400 年动态危机继续使用现有规则入口开发，待对应领域对照通过后切换，避免将全域重构设为功能上线前置条件。

以上为基于共享源码摘录的独立盲稿，性能、迁移覆盖率与守恒指标均为拟定验收条件，尚未执行仓库验证或外部方案核验。