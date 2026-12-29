/**
 * StarCompany V2.3 · Chartered MegaCorp Precision CAD Visuals, 7 Workshops × 3 Yards & Physics Curves
 * ---------------------------------------------------------------------------------------------------
 * Pure declarative presentation helpers (ZERO gameplay, physics, or economy formulas in JS).
 * All curve points, confidence bands, slot coordinates, quotes, and engineering numbers come from Rust.
 */

export const CORP_ART = {
  shipyard: 'assets/drydock_vista_bg.jpg',
  blueprints: 'assets/blueprint_hangar_bg.jpg',
  science: 'assets/corp_science_lab.jpg',
  logistics: 'assets/corp_logistics_hub.jpg',
  boardroom: 'assets/corp_boardroom.jpg',
  launch: 'assets/ship_launch_vista.jpg',
  // V2.3: 7 Dedicated 1:1 Component Workshops
  workshop_propulsion: 'assets/workshop_propulsion.jpg',
  workshop_power: 'assets/workshop_power.jpg',
  workshop_structures: 'assets/workshop_structures.jpg',
  workshop_habitat: 'assets/workshop_habitat.jpg',
  workshop_electronics: 'assets/workshop_electronics.jpg',
  workshop_thermal: 'assets/workshop_thermal.jpg',
  workshop_ordnance: 'assets/workshop_ordnance.jpg',
  // V2.3: 3 Size-Scaled Final Assembly Yards
  yard_slipway: 'assets/yard_slipway.jpg',
  yard_drydock: 'assets/yard_drydock.jpg',
  yard_megadock: 'assets/yard_megadock.jpg',
};

export const WORKSHOP_META = [
  {
    id: 'propulsion_shop',
    category: 'thruster',
    title: '推进引擎车间',
    short: '推进车间',
    art: CORP_ART.workshop_propulsion,
    accent: '#f59e0b',
    role: '化学矢量 / 磁等离子 / 霍尔离子 / 聚变火炬',
  },
  {
    id: 'power_shop',
    category: 'reactor',
    title: '能源反应堆车间',
    short: '能源堆车间',
    art: CORP_ART.workshop_power,
    accent: '#fbbf24',
    role: '重水裂变 / 紧凑聚变 / 脉冲爆发电容堆',
  },
  {
    id: 'structures_shop',
    category: 'hull_shell',
    title: '船壳与装甲铸造车间',
    short: '船壳铸造',
    art: CORP_ART.workshop_structures,
    accent: '#c084fc',
    role: '陶钢重甲 / 反激光镜面 / 纳米轻骨 / 吸波隐身壳',
  },
  {
    id: 'habitat_shop',
    category: 'cabin',
    title: '功能舱室制造车间',
    short: '舱室车间',
    art: CORP_ART.workshop_habitat,
    accent: '#34d399',
    role: '维生舱 / 损管舱 / 旗舰指挥 / 货采殖与燃料舱',
  },
  {
    id: 'electronics_shop',
    category: 'control',
    title: '飞控与航电洁净车间',
    short: '飞控洁净室',
    art: CORP_ART.workshop_electronics,
    accent: '#38bdf8',
    role: '人工冗余桥 / 自动减员桥 / 电子战火控核心',
  },
  {
    id: 'thermal_shop',
    category: 'radiator',
    title: '热控与散热器车间',
    short: '热控车间',
    art: CORP_ART.workshop_thermal,
    accent: '#22d3ee',
    role: '液态金属散热翼 / 超导微通道 / 封闭隐身吸热罐',
  },
  {
    id: 'ordnance_shop',
    category: 'weapon',
    title: '重型武备兵工厂',
    short: '武备兵工厂',
    art: CORP_ART.workshop_ordnance,
    accent: '#f87171',
    role: '电磁轨道炮 / 饱和导弹架 / 相控脉冲激光 / 近防反导',
  },
];

export const WORKSHOP_META_MAP = new Map(WORKSHOP_META.map((w) => [w.id, w]));

export const YARD_SCALE_META = [
  {
    scale: 'small',
    title: '小型舰艇滑道总装厂',
    short: '小型滑道',
    hulls: '护卫舰 · 采矿船 · 货船 · 勘探船',
    art: CORP_ART.yard_slipway,
    accent: '#38bdf8',
    expandCost: 900,
    maxBerths: 6,
    seriesNote: '快节拍量产（数月/艘 · 载员数百~2千人 · 同型量产学习曲线最高 -25% 工时）',
  },
  {
    scale: 'medium',
    title: '中型主力舰轨道干船坞',
    short: '中型干船坞',
    hulls: '驱逐舰 · 巡洋舰 · 殖民船 · 中型武装商船',
    art: CORP_ART.yard_drydock,
    accent: '#f59e0b',
    expandCost: 1600,
    maxBerths: 4,
    seriesNote: '数年周期定制（3–6年/艘 · 载员数万人 · 0%整舰折扣 · 推荐返坞现代化迭代改装）',
  },
  {
    scale: 'capital',
    title: '巨型旗舰与泰坦星环巨构总装坞',
    short: '巨构总装坞',
    hulls: '主力战舰 · 远洋移动舰城 · 泰坦巨舰',
    art: CORP_ART.yard_megadock,
    accent: '#c084fc',
    expandCost: 1800,
    maxBerths: 2,
    seriesNote: '跨代旗舰工程（大型 14–19年/十余万~近五十万人 · 泰坦百年分段合拢/数百万人口移动都会）',
  },
];

export const YARD_SCALE_MAP = new Map(YARD_SCALE_META.map((y) => [y.scale, y]));

export const LINE_MODE_META = [
  {
    id: 'dedicated_flow_line',
    label: '专精流水线',
    badge: '流水线',
    cls: 'v2-pill-cyan',
    desc: '锁定本类已定型 SKU（上限 Lv×2）：0% 附加费、组件工时 -30%、材料 -10%；换线费 120 + 15 日换模期。最适合小船量产！',
  },
  {
    id: 'flexible_job_shop',
    label: '柔性定制工坊',
    badge: '柔性工坊',
    cls: 'v2-pill-good',
    desc: '可零换模制造本类任意定型部件（+8% 装夹费、组件工时 -10%）。最适合中/巨型主力舰一舰一型技术迭代！',
  },
  {
    id: 'oem_outsource',
    label: '外部 OEM 协作',
    badge: '外包OEM',
    cls: 'v2-pill-warn',
    desc: '大幅压缩车间固定月运维；标准件直采绕开本车间排队（+26% 外包溢价），自研独门专利件仍转手工小批（+18%）。',
  },
];

export const ROLE_PRESETS = [
  { id: 'balanced', label: '⚖ 均衡通用', hint: '标准稳态全能配装' },
  { id: 'stealth_raider', label: '🕶 隐身突袭', hint: '吸波船壳 + 封闭吸热罐 + 爆发堆（高闪避短回合突击）' },
  { id: 'laser_hunter', label: '⚡ 脉冲激光猎手', hint: '相控激光无视65%闪避 + 电子战火控（克制高速小船）' },
  { id: 'mirror_escort', label: '🛡 镜面近防护航', hint: '烧蚀镜面抗激光 + 电磁近防反导（克制激光与导弹）' },
  { id: 'heavy_brawler', label: '🧱 陶钢重甲决战', hint: '复合陶钢抗穿甲 + 轨道炮 + 自动化损管抢修' },
  { id: 'missile_barrage', label: '🚀 饱和导弹齐射', hint: '多联导弹破屏 + 脉冲爆发供电 + 远距压制' },
  { id: 'automated_expedition', label: '🤖 自动远征减员', hint: '霍尔离子高Δv + 神经自动舰桥（极低舰员，畏惧强电子战）' },
];

export const RESOURCE_ZH = {
  minerals: '基础矿物',
  energy: '能源电池',
  food: '战略粮食',
  alloys: '星舰合金',
  consumer_goods: '民用消费品',
  composites: '轻量化复合材料',
  superconductors: '高温超导元件',
  armor_plate: '舰用复合装甲板',
  rare_gas: '稀有气体',
  luxury_goods: '贵族奢侈品',
  machinery: '重型机械装备',
  armaments: '军工制式武备',
  ai_cores: '智脑算力核',
  cultural_media: '典籍与星媒',
};

export function resLabel(id) {
  return RESOURCE_ZH[id] || String(id || '');
}

export const HULL_META = {
  corvette: { label: '护卫舰', short: '护卫舰', role: '高速护屏翼', scale: 'small' },
  destroyer: { label: '驱逐舰', short: '驱逐舰', role: '重型护屏驱逐', scale: 'medium' },
  cruiser: { label: '巡洋舰', short: '巡洋舰', role: '中坚战列主力', scale: 'medium' },
  battleship: { label: '战列舰', short: '战列舰', role: '星区旗舰主炮', scale: 'capital' },
  mining: { label: '采矿船', short: '采矿船', role: '特许矿区驻采增产', scale: 'small' },
  freighter: { label: '货船', short: '货船', role: '跨星系实体物流', scale: 'small' },
  colony: { label: '殖民船', short: '殖民船', role: '皇家拓荒建城提速', scale: 'medium' },
  survey: { label: '探测艇', short: '探测艇', role: '廉价高速深空测绘', scale: 'small' },
};

export const PROCESS_META = [
  { id: 'proc_budget_cast', label: '模压廉价', tag: '成本-14% · 增重', accent: '#f59e0b', req: '基础解锁' },
  { id: 'proc_standard', label: '标准工业', tag: '均衡稳态基准', accent: '#38bdf8', req: '基础解锁' },
  { id: 'proc_precision_light', label: '精锻轻量', tag: '干重-15% · 高Δv', accent: '#22d3ee', req: '纳米复合表征≥50%' },
  { id: 'proc_mil_spec', label: '军规硬化', tag: '性能+16% · 高可靠', accent: '#34d399', req: '超合金/陶钢表征≥50%' },
  { id: 'proc_cryo_thermal', label: '超导微蚀', tag: '产热-22% · 高热控', accent: '#a78bfa', req: '强场超导表征≥56%' },
];

export const PHYSICS_LAW_META = {
  magnetoplasma: { name: '磁流体与等离子推进定律', short: '磁流体推进', color: '#38bdf8', governs: '推进器比冲、推重比与爆发机动' },
  fusion_energetics: { name: '高密度聚变与能量转换定律', short: '聚变高能物理', color: '#f59e0b', governs: '反应堆持续发电、爆发电容与废热比' },
  radiative_thermo: { name: '辐射传热与结构热力学', short: '辐射结构热学', color: '#34d399', governs: '船壳抗热/抗动能、散热翼阵与功能舱室' },
  electrodynamics: { name: '超高速电磁弹道与量子飞控场论', short: '电磁弹道飞控', color: '#a78bfa', governs: '动能/激光/导弹/近防武备与电子战飞控' },
};

export const MATERIAL_META = {
  superalloy: { name: '单晶耐热超合金系', short: '单晶超合金', color: '#f97316', unlocks: '军规硬化工艺 / 耐高温室压' },
  nanocomposite: { name: '碳纳米与微晶复合材料系', short: '纳米复合材料', color: '#22d3ee', unlocks: '精锻轻量工艺 / 大幅减干重' },
  superconductor: { name: '高温强场超导晶格系', short: '强场超导晶格', color: '#38bdf8', unlocks: '超导微蚀工艺 / 聚变与电子战飞控' },
  metamaterial_armor: { name: '反应式纳米陶钢装甲系', short: '纳米陶钢装甲', color: '#34d399', unlocks: '军规硬化工艺 / 高抗穿甲与吸波隐身' },
};

export const CATEGORY_ZH = {
  thruster: '推进引擎',
  reactor: '能源反应堆',
  hull_shell: '船壳与装甲',
  cabin: '功能舱室',
  control: '飞控与航电',
  radiator: '热控散热',
  weapon: '舰载武备',
};

// All 7 Component Categories × 28 Orthogonal Subtypes matching Rust `corp_science.rs`
export const COMPONENT_SUBTYPES = [
  // 1. Thruster (propulsion_shop)
  { category: 'thruster', subtype: 'plasma_pinch', label: '磁约束等离子推进器 (均衡)', zone: 'stern', defaultMat: 'superalloy' },
  { category: 'thruster', subtype: 'chemical_vector', label: '高压化学矢量引擎 (高机动闪避/低Δv)', zone: 'stern', defaultMat: 'superalloy' },
  { category: 'thruster', subtype: 'ion_cruiser', label: '远航霍尔离子引擎 (超高Δv/省补给/低闪避)', zone: 'stern', defaultMat: 'nanocomposite' },
  { category: 'thruster', subtype: 'fusion_torch', label: '大推力聚变火炬推进器 (主力高推/高热)', zone: 'stern', defaultMat: 'superconductor' },
  // 2. Reactor (power_shop)
  { category: 'reactor', subtype: 'fission_pile', label: '重水增殖裂变反应堆 (稳健廉价)', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'reactor', subtype: 'compact_fusion', label: '紧凑磁镜聚变堆芯 (持续高供电)', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'reactor', subtype: 'capacitor_pulse', label: '轻质脉冲电容爆发堆 (前4回合爆发/轻量化)', zone: 'internal', defaultMat: 'superconductor' },
  // 3. HullShell (structures_shop)
  { category: 'hull_shell', subtype: 'composite_ceramic', label: '复合陶钢重装船壳 (高抗穿甲/重甲)', zone: 'hull_shell', defaultMat: 'metamaterial_armor' },
  { category: 'hull_shell', subtype: 'ablative_mirror', label: '烧蚀镜面抗激光船壳 (专克脉冲激光)', zone: 'hull_shell', defaultMat: 'nanocomposite' },
  { category: 'hull_shell', subtype: 'nanoweave_frame', label: '碳纳米轻量化龙骨船壳 (极轻高Δv高闪避)', zone: 'hull_shell', defaultMat: 'nanocomposite' },
  { category: 'hull_shell', subtype: 'stealth_ram', label: '低特征吸波隐身船壳 (高闪避+强抗电子战)', zone: 'hull_shell', defaultMat: 'metamaterial_armor' },
  { category: 'hull_shell', subtype: 'reactive_armor', label: '反应式复合外挂装甲包 (外挂动能抗性)', zone: 'exterior', defaultMat: 'metamaterial_armor' },
  // 4. Cabin (habitat_shop)
  { category: 'cabin', subtype: 'crew_habitat', label: '远征维生居住舱 (长航补给节省)', zone: 'internal', defaultMat: 'nanocomposite' },
  { category: 'cabin', subtype: 'damage_control', label: '自动化损管抢修舱 (战中抗毁减伤)', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'cabin', subtype: 'flag_command', label: '舰队旗舰战术指挥舱 (全舰队火控光环)', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'cabin', subtype: 'keel_brace', label: '龙骨承力加强舱 (大幅提升结构承重上限)', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'cabin', subtype: 'fuel_bunker', label: '高压推进剂增程燃料舱 (拉高全舰Δv)', zone: 'internal', defaultMat: 'nanocomposite' },
  { category: 'cabin', subtype: 'mining_rig', label: '深空激光选矿阵列舱 (特许矿区驻采增产)', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'cabin', subtype: 'cargo_bay', label: '模块化重载集装箱货舱 (跨星系货船运力)', zone: 'internal', defaultMat: 'nanocomposite' },
  { category: 'cabin', subtype: 'colony_pod', label: '边疆生态建城休眠舱 (殖民船提速建城)', zone: 'internal', defaultMat: 'nanocomposite' },
  // 5. Control (electronics_shop)
  { category: 'control', subtype: 'manual_cic', label: '人工冗余战术指挥桥 (高抗电子战干扰)', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'control', subtype: 'neural_auto_bridge', label: '神经自动减员舰桥 (大幅省兵员/惧强电子战)', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'control', subtype: 'ew_firecontrol', label: '相控阵电子战火控核心 (强力压制自动舰桥)', zone: 'internal', defaultMat: 'superconductor' },
  // 6. Radiator (thermal_shop)
  { category: 'radiator', subtype: 'droplet_fin', label: '外壁液态金属散热翼 (高持续散热/易暴露)', zone: 'exterior', defaultMat: 'nanocomposite' },
  { category: 'radiator', subtype: 'cryo_microchannel', label: '超导微通道主动散热阵 (极限持续散热)', zone: 'exterior', defaultMat: 'superconductor' },
  { category: 'radiator', subtype: 'heatsink_bank', label: '封闭相变隐身吸热罐 (高隐身闪避/仅限短爆发)', zone: 'exterior', defaultMat: 'nanocomposite' },
  // 7. Weapon (ordnance_shop)
  { category: 'weapon', subtype: 'railgun', label: '超高速电磁轨道穿甲炮 (高穿甲动能/惧闪避)', zone: 'hardpoint', defaultMat: 'superalloy' },
  { category: 'weapon', subtype: 'missile', label: '多联装饱和战术导弹架 (高伤齐射/惧近防拦截)', zone: 'hardpoint', defaultMat: 'nanocomposite' },
  { category: 'weapon', subtype: 'laser', label: '高能相控脉冲激光阵 (无视65%闪避/惧镜面壳)', zone: 'hardpoint', defaultMat: 'superconductor' },
  { category: 'weapon', subtype: 'point_defense', label: '近防电磁反导速射阵 (全舰队共享拦截导弹)', zone: 'hardpoint', defaultMat: 'superalloy' },
];

export const DOCTRINE_META = [
  { id: 'vertical_titan', label: '全产业链纵向重工', desc: '七大组件车间日产能 +15%，特许矿场基建升级费 -15%' },
  { id: 'skunk_works', label: '前沿原型臭鼬院', desc: '基础/材料科学拟合速度 +20%，部件台架试车加速 + 经验 +25%' },
  { id: 'defense_prime', label: '皇家军工主承包商', desc: '国家军购总装工时 -12%，主力舰交付效率拔群' },
  { id: 'patent_syndicate', label: '星区专利与标准寡头', desc: '对外开放授权技术专利月度版税收益 +30%' },
  { id: 'free_trader', label: '星际航运与贸易财团', desc: '自营货船单趟运力 +35%，外销商船溢价 +8%' },
];

export const SMUGGLING_META = [
  { id: 'none', label: '合规报关', desc: '100% 依法缴纳进出口关税，0 缉私风险（硬禁运不可突破）' },
  { id: 'discreet', label: '隐蔽夹带 (-40%税)', desc: '逃避 40% 惩罚性关税，每笔交易 +8% 缉私热度（仍遵守硬禁运）' },
  { id: 'aggressive', label: '暗道走私 (-75%税)', desc: '逃避 75% 惩罚性关税，热度飙升（硬禁运仍严格不可绕过）' },
];

function esc(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

export function corpHeroHtml({ art, kicker, title, desc, actionsHtml = '' }) {
  return `
    <div class="v2-corp-hero">
      <img class="v2-corp-hero-bg" src="${esc(art)}" alt="${esc(title)}" decoding="sync" onerror="this.style.display='none'">
      <div class="v2-corp-hero-scrim"></div>
      <div class="v2-corp-hero-copy">
        <div class="v2-corp-kicker">${esc(kicker)}</div>
        <h2>${esc(title)}</h2>
        <p>${esc(desc)}</p>
      </div>
      ${actionsHtml ? `<div class="v2-corp-hero-actions">${actionsHtml}</div>` : ''}
    </div>
  `;
}

/**
 * Render an authoritative Rust-projected P2 Cosmic Physics Domain slice curve SVG:
 * - Breaks polylines strictly at `cliff_break` and `unknown` regime boundaries (never interpolates across cliffs!).
 * - Shades `unknown` extrapolation regions and marks `cliff_break` boundaries with crimson dashed vertical guides.
 * - Plots empirical raw observations (amber dots = ok, crimson crosses = failure_code != 0),
 *   cyan anomaly clusters, and violet pending-confirmation targets.
 * - ZERO JS physics math: reads 100% from Rust `dom.curve_points` and `dom.observations`.
 */
export function renderCosmicDomainCurveSvg(dom, color = '#38bdf8') {
  const pts = Array.isArray(dom?.curve_points) ? dom.curve_points : [];
  if (pts.length < 2) {
    return `<svg class="v2-law-svg" viewBox="0 0 300 128"></svg>`;
  }
  const W = 300;
  const H = 128;
  const padL = 30;
  const padR = 10;
  const padT = 14;
  const padB = 20;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const mapX = (inten) => padL + ((Math.max(2000, Math.min(10000, Number(inten))) - 2000) / 8000) * plotW;
  const minY = 7500;
  const maxY = 17200;
  const mapY = (yld) => padT + (1 - (Math.max(minY, Math.min(maxY, Number(yld))) - minY) / (maxY - minY)) * plotH;

  // Partition contiguous `fitted` runs vs `unknown` shaded spans vs `cliff_break` markers.
  const fittedRuns = [];
  let curRun = [];
  const unknownSpans = [];
  let curUnkStart = null;
  let curUnkEnd = null;
  const cliffXs = [];

  for (const p of pts) {
    const kind = String(p.point_kind || 'unknown');
    if (kind === 'fitted') {
      curRun.push(p);
      if (curUnkStart !== null) {
        unknownSpans.push([curUnkStart, curUnkEnd]);
        curUnkStart = null;
      }
    } else {
      if (curRun.length > 0) {
        fittedRuns.push(curRun);
        curRun = [];
      }
      if (kind === 'cliff_break') {
        cliffXs.push(p.x1_bp);
        if (curUnkStart !== null) {
          unknownSpans.push([curUnkStart, curUnkEnd]);
          curUnkStart = null;
        }
      } else {
        if (curUnkStart === null) curUnkStart = p.x1_bp;
        curUnkEnd = p.x1_bp;
      }
    }
  }
  if (curRun.length > 0) fittedRuns.push(curRun);
  if (curUnkStart !== null) unknownSpans.push([curUnkStart, curUnkEnd]);

  const unknownRects = unknownSpans.map(([x0, x1]) => {
    const px0 = mapX(Math.max(2000, x0 - 250));
    const px1 = mapX(Math.min(10000, x1 + 250));
    return `<rect x="${px0.toFixed(1)}" y="${padT}" width="${Math.max(4, px1 - px0).toFixed(1)}" height="${plotH}" fill="rgba(148,163,184,0.10)" stroke="rgba(148,163,184,0.18)" stroke-dasharray="2 2"/>`;
  }).join('');

  const fittedPaths = fittedRuns.map((run) => {
    if (run.length === 1) {
      const p = run[0];
      return `<circle cx="${mapX(p.x1_bp).toFixed(1)}" cy="${mapY(p.y_bp).toFixed(1)}" r="2.6" fill="${color}"/>`;
    }
    const up = run.map((p) => `${mapX(p.x1_bp).toFixed(1)},${mapY(p.upper_bound_bp).toFixed(1)}`);
    const lo = [...run].reverse().map((p) => `${mapX(p.x1_bp).toFixed(1)},${mapY(p.lower_bound_bp).toFixed(1)}`);
    const band = `M ${up.join(' L ')} L ${lo.join(' L ')} Z`;
    const line = `M ${run.map((p) => `${mapX(p.x1_bp).toFixed(1)},${mapY(p.y_bp).toFixed(1)}`).join(' L ')}`;
    return `<path d="${band}" fill="${color}" fill-opacity="0.18"/><path d="${line}" fill="none" stroke="${color}" stroke-width="2"/>`;
  }).join('');

  const cliffGuides = cliffXs.map((cx) => {
    const px = mapX(cx).toFixed(1);
    return `<line x1="${px}" y1="${padT}" x2="${px}" y2="${H - padB}" stroke="#ef4444" stroke-opacity="0.72" stroke-width="1.3" stroke-dasharray="3 2"/>`;
  }).join('');

  const obs = Array.isArray(dom?.observations) ? dom.observations : [];
  const obsSvg = obs.slice(-48).map((o) => {
    const ox = mapX(o.x1_bp).toFixed(1);
    const oy = mapY(o.y_bp).toFixed(1);
    if (Number(o.failure_code) !== 0) {
      return `<g stroke="#f87171" stroke-width="1.6"><line x1="${(Number(ox) - 3).toFixed(1)}" y1="${(Number(oy) - 3).toFixed(1)}" x2="${(Number(ox) + 3).toFixed(1)}" y2="${(Number(oy) + 3).toFixed(1)}"/><line x1="${(Number(ox) - 3).toFixed(1)}" y1="${(Number(oy) + 3).toFixed(1)}" x2="${(Number(ox) + 3).toFixed(1)}" y2="${(Number(oy) - 3).toFixed(1)}"/></g>`;
    }
    const fill = Number(o.source_kind) === 1 ? '#34d399' : (Number(o.source_kind) === 2 ? '#a78bfa' : '#fbbf24');
    return `<circle cx="${ox}" cy="${oy}" r="2.8" fill="${fill}" stroke="#08111d" stroke-width="0.9"/>`;
  }).join('');

  const clusters = Array.isArray(dom?.anomaly_clusters) ? dom.anomaly_clusters : [];
  const clusterSvg = clusters.map((cl) => {
    const cx = mapX(cl.center_x1_bp).toFixed(1);
    const cy = mapY(13000).toFixed(1);
    return `<circle cx="${cx}" cy="${cy}" r="5.5" fill="none" stroke="#22d3ee" stroke-width="1.4" stroke-dasharray="${cl.confirmed ? '' : '2 2'}"/>`;
  }).join('');

  const pend = Array.isArray(dom?.pending_confirmation_target) && dom.pending_confirmation_target.length === 2
    ? dom.pending_confirmation_target
    : null;
  const pendSvg = pend
    ? `<line x1="${mapX(pend[0]).toFixed(1)}" y1="${padT}" x2="${mapX(pend[0]).toFixed(1)}" y2="${H - padB}" stroke="#c084fc" stroke-width="1.3" stroke-dasharray="2 2"/>`
    : '';

  // Low/mid boundary guide at x1 = 6000 bp (known vs unknown high-energy horizon)
  const midX = mapX(6000).toFixed(1);
  return `<svg class="v2-law-svg" viewBox="0 0 ${W} ${H}" aria-label="${esc(dom?.label_zh || '宇宙物理切片曲线')}">
    ${unknownRects}
    <line x1="${padL}" y1="${mapY(10000).toFixed(1)}" x2="${W - padR}" y2="${mapY(10000).toFixed(1)}" stroke="rgba(148,163,184,0.25)" stroke-dasharray="3 3"/>
    <line x1="${midX}" y1="${padT}" x2="${midX}" y2="${H - padB}" stroke="rgba(250,204,21,0.38)" stroke-dasharray="3 3"/>
    ${cliffGuides}
    ${pendSvg}
    ${fittedPaths}
    ${obsSvg}
    ${clusterSvg}
    <text x="${padL}" y="${H - 4}" fill="#64748b" font-family="ui-monospace,monospace" font-size="8">20% 锚定</text>
    <text x="${midX}" y="${H - 4}" text-anchor="middle" fill="#eab308" font-family="ui-monospace,monospace" font-size="7.8">60% 未知前沿</text>
    <text x="${W - padR}" y="${H - 4}" text-anchor="end" fill="#64748b" font-family="ui-monospace,monospace" font-size="8">100%</text>
    <text x="3" y="${mapY(10000).toFixed(1)}" fill="#64748b" font-family="ui-monospace,monospace" font-size="7.8">1.0x</text>
    <text x="3" y="${mapY(15000).toFixed(1)}" fill="${color}" font-family="ui-monospace,monospace" font-size="7.8">1.5x</text>
  </svg>`;
}

/**
 * Render an authoritative Rust-sampled Physics Law regression curve SVG with
 * confidence band `[lower_bound_bp, upper_bound_bp]`, sweet-spot vertical guide,
 * and empirical hardware bench-test scatter points.
 */
export function renderPhysicsLawCurveSvg(law, color = '#38bdf8') {
  const pts = Array.isArray(law?.curve_points) ? law.curve_points : [];
  if (pts.length < 2) {
    return `<svg class="v2-law-svg" viewBox="0 0 280 116"></svg>`;
  }
  const W = 280;
  const H = 116;
  const padL = 28;
  const padR = 10;
  const padT = 12;
  const padB = 18;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const mapX = (inten) => padL + ((Math.max(2000, Math.min(10000, Number(inten))) - 2000) / 8000) * plotW;
  const minY = 4500;
  const maxY = 23500;
  const mapY = (yld) => padT + (1 - (Math.max(minY, Math.min(maxY, Number(yld))) - minY) / (maxY - minY)) * plotH;

  const upperPoly = pts.map((p) => `${mapX(p.intensity_bp).toFixed(1)},${mapY(p.upper_bound_bp).toFixed(1)}`);
  const lowerPoly = [...pts].reverse().map((p) => `${mapX(p.intensity_bp).toFixed(1)},${mapY(p.lower_bound_bp).toFixed(1)}`);
  const bandPath = `M ${upperPoly.join(' L ')} L ${lowerPoly.join(' L ')} Z`;
  const linePath = `M ${pts.map((p) => `${mapX(p.intensity_bp).toFixed(1)},${mapY(p.predicted_yield_bp).toFixed(1)}`).join(' L ')}`;

  const samples = Array.isArray(law?.samples) ? law.samples : [];
  const sweetX = mapX(law?.estimated_sweet_spot_bp || 6000).toFixed(1);

  return `<svg class="v2-law-svg" viewBox="0 0 ${W} ${H}" aria-label="${esc(law?.label_zh || '物理定律拟合曲线')}">
    <line x1="${padL}" y1="${mapY(10000).toFixed(1)}" x2="${W - padR}" y2="${mapY(10000).toFixed(1)}" stroke="rgba(148,163,184,0.22)" stroke-dasharray="3 3"/>
    <line x1="${sweetX}" y1="${padT}" x2="${sweetX}" y2="${H - padB}" stroke="${color}" stroke-opacity="0.45" stroke-dasharray="2 2"/>
    <path d="${bandPath}" fill="${color}" fill-opacity="0.16"/>
    <path d="${linePath}" fill="none" stroke="${color}" stroke-width="2"/>
    ${samples.map((s) => `<circle cx="${mapX(s.intensity_bp).toFixed(1)}" cy="${mapY(s.measured_yield_bp).toFixed(1)}" r="3.1" fill="#fbbf24" stroke="#08111d" stroke-width="1"/>`).join('')}
    <text x="${padL}" y="${H - 4}" fill="#64748b" font-family="ui-monospace,monospace" font-size="8.5">20% 强度</text>
    <text x="${W - padR}" y="${H - 4}" text-anchor="end" fill="#64748b" font-family="ui-monospace,monospace" font-size="8.5">100% 极限工况</text>
    <text x="4" y="${mapY(10000).toFixed(1)}" fill="#64748b" font-family="ui-monospace,monospace" font-size="8">1.0x</text>
    <text x="4" y="${padT + 6}" fill="${color}" font-family="ui-monospace,monospace" font-size="8">2.2x</text>
  </svg>`;
}

/**
 * Interactive Modular Hull Cross-Section CAD SVG:
 * Renders all 7 V2.3 HullClasses with clickable slot nodes (including mandatory `hull_shell`)
 * positioned strictly from Rust `hullLayout`.
 */
export function renderInteractiveHullCadSvg({
  hullClass = 'corvette',
  hullLayout = [],
  slots = [],
  componentsMap = new Map(),
  selectedSlotId = '',
  processId = 'proc_standard',
} = {}) {
  const proc = PROCESS_META.find((p) => p.id === processId) || PROCESS_META[1];
  const accent = proc.accent || '#38bdf8';
  const shapes = {
    corvette: 'M 32,54 L 92,34 L 204,40 L 284,66 L 298,75 L 284,84 L 204,110 L 92,116 L 32,96 L 46,75 Z',
    destroyer: 'M 28,46 L 94,28 L 214,35 L 292,62 L 308,75 L 292,88 L 214,115 L 94,122 L 28,104 L 42,75 Z',
    cruiser: 'M 22,40 L 88,22 L 218,28 L 300,56 L 316,75 L 300,94 L 218,122 L 88,128 L 22,110 L 38,75 Z',
    battleship: 'M 18,34 L 84,16 L 228,22 L 308,52 L 324,75 L 308,98 L 228,128 L 84,134 L 18,116 L 34,75 Z',
    mining: 'M 36,44 L 118,34 L 236,38 L 274,54 L 274,96 L 236,112 L 118,116 L 36,106 L 50,75 Z',
    freighter: 'M 28,40 L 102,30 L 252,32 L 288,54 L 288,96 L 252,118 L 102,120 L 28,110 L 42,75 Z',
    colony: 'M 26,44 L 96,24 L 232,26 L 294,58 L 304,75 L 294,92 L 232,124 L 96,126 L 26,106 L 40,75 Z',
    survey: 'M 42,58 L 96,42 L 210,48 L 284,68 L 306,75 L 284,82 L 210,102 L 96,108 L 42,92 L 56,75 Z',
  };
  const zoneColors = {
    stern: '#f59e0b',
    internal: '#34d399',
    exterior: '#38bdf8',
    hardpoint: '#f87171',
    hull_shell: '#c084fc',
  };

  const slotInstallMap = new Map();
  for (const s of slots || []) {
    if (s?.slot_id) slotInstallMap.set(s.slot_id, s.component_id);
  }

  return `<svg viewBox="0 0 336 152" style="width:100%;max-height:210px;display:block" role="img" aria-label="模块化船体槽位总装图">
    <line x1="10" y1="75" x2="326" y2="75" stroke="rgba(56,189,248,0.2)" stroke-dasharray="5 4"/>
    <path d="${shapes[hullClass] || shapes.corvette}" fill="rgba(10,28,46,0.84)" stroke="${accent}" stroke-width="2"/>
    ${[84, 132, 180, 228].map((x) => `<line x1="${x}" y1="36" x2="${x}" y2="114" stroke="rgba(56,189,248,0.14)"/>`).join('')}
    ${(hullLayout || []).map((sl) => {
      const cid = slotInstallMap.get(sl.slot_id) || '';
      const comp = componentsMap.get(cid);
      const zc = zoneColors[sl.zone] || '#38bdf8';
      const isSel = sl.slot_id === selectedSlotId;
      const shortName = comp ? String(comp.name).slice(0, 5) : '空槽';
      const customBadge = comp && !comp.is_baseline_gen0 ? '★' : '';
      return `
        <g class="v2-cad-slot-node" data-select-slot="${esc(sl.slot_id)}">
          <rect x="${sl.x - 23}" y="${sl.y - 11}" width="46" height="22" rx="4"
            fill="${isSel ? 'rgba(56,189,248,0.32)' : 'rgba(6,15,26,0.92)'}"
            stroke="${isSel ? '#ffffff' : zc}" stroke-width="${isSel ? 2.1 : 1.35}"/>
          <text x="${sl.x}" y="${sl.y + 3}" text-anchor="middle" fill="#e2e8f0"
            font-family="ui-monospace,monospace" font-size="7.8">${esc(customBadge + shortName)}</text>
        </g>
      `;
    }).join('')}
    <text x="10" y="12" fill="#7dd3fc" font-family="ui-monospace,monospace" font-size="8.1">SLOT-CAD // ${esc(String(hullClass).toUpperCase())} · 紫=船壳 橙=尾推 绿=堆/舱/控 蓝=热控/挂甲 红=武备</text>
  </svg>`;
}
