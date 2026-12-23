/**
 * StarCompany V2.2 · Chartered MegaCorp Precision CAD Visuals, Physics Curve Plotter & Localization
 * -------------------------------------------------------------------------------------------------
 * Pure declarative presentation helpers (ZERO gameplay, physics, or economy formulas in JS).
 * All curve points, confidence bands, slot coordinates, and engineering numbers come from Rust.
 */

export const CORP_ART = {
  shipyard: 'assets/drydock_vista_bg.jpg',
  blueprints: 'assets/blueprint_hangar_bg.jpg',
  science: 'assets/corp_science_lab.jpg',
  logistics: 'assets/corp_logistics_hub.jpg',
  boardroom: 'assets/corp_boardroom.jpg',
  launch: 'assets/ship_launch_vista.jpg',
};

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
};

export function resLabel(id) {
  return RESOURCE_ZH[id] || String(id || '');
}

export const HULL_META = {
  corvette: { label: '护卫舰 Corvette', short: '护卫舰', role: '高速护屏翼' },
  destroyer: { label: '驱逐舰 Destroyer', short: '驱逐舰', role: '重型护屏驱逐' },
  cruiser: { label: '巡洋舰 Cruiser', short: '巡洋舰', role: '中坚战列主力' },
  battleship: { label: '战列舰 Battleship', short: '战列舰', role: '星区旗舰主炮' },
  mining: { label: '采矿船 Mining', short: '采矿船', role: '特许矿区驻采增产' },
  freighter: { label: '货船 Freighter', short: '货船', role: '跨星系实体物流' },
  colony: { label: '殖民船 Colony', short: '殖民船', role: '皇家拓荒建城提速' },
};

export const PROCESS_META = [
  { id: 'proc_budget_cast', label: '模压廉价', tag: '成本-16% · 增重', accent: '#f59e0b', req: '基础解锁' },
  { id: 'proc_standard', label: '标准工业', tag: '均衡稳态基准', accent: '#38bdf8', req: '基础解锁' },
  { id: 'proc_precision_light', label: '精锻轻量', tag: '干重-17% · 高Δv', accent: '#22d3ee', req: '纳米复合表征≥50%' },
  { id: 'proc_mil_spec', label: '军规硬化', tag: '性能+16% · 高可靠', accent: '#34d399', req: '超合金/陶钢表征≥50%' },
  { id: 'proc_cryo_thermal', label: '超导微蚀', tag: '产热-22% · 高热控', accent: '#a78bfa', req: '强场超导表征≥56%' },
];

export const PHYSICS_LAW_META = {
  magnetoplasma: { name: '磁流体与等离子推进定律', short: '磁流体推进', color: '#38bdf8', governs: '推进器比冲与推重比' },
  fusion_energetics: { name: '高密度聚变与能量转换定律', short: '聚变高能物理', color: '#f59e0b', governs: '反应堆发电与废热比' },
  radiative_thermo: { name: '辐射传热与微通道相变热力学', short: '辐射相变热学', color: '#34d399', governs: '散热翼阵与装甲热容' },
  electrodynamics: { name: '超高速电磁弹道与量子飞控场论', short: '电磁弹道飞控', color: '#a78bfa', governs: '武备穿甲与自动减员舰桥' },
};

export const MATERIAL_META = {
  superalloy: { name: '单晶耐热超合金系', short: '单晶超合金', color: '#f97316', unlocks: '军规硬化工艺 / 耐高温室压' },
  nanocomposite: { name: '碳纳米与微晶复合材料系', short: '纳米复合材料', color: '#22d3ee', unlocks: '精锻轻量工艺 / 大幅减干重' },
  superconductor: { name: '高温强场超导晶格系', short: '强场超导晶格', color: '#38bdf8', unlocks: '超导微蚀工艺 / 聚变与AI舰桥' },
  metamaterial_armor: { name: '反应式纳米陶钢装甲系', short: '纳米陶钢装甲', color: '#34d399', unlocks: '军规硬化工艺 / 高抗穿甲密度' },
};

export const COMPONENT_SUBTYPES = [
  { category: 'thruster', subtype: 'plasma_pinch', label: '磁约束等离子推进器', zone: 'stern', defaultMat: 'superalloy' },
  { category: 'thruster', subtype: 'fusion_torch', label: '大推力聚变火炬推进器', zone: 'stern', defaultMat: 'superconductor' },
  { category: 'reactor', subtype: 'fission_pile', label: '重水增殖裂变反应堆', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'reactor', subtype: 'compact_fusion', label: '紧凑磁镜聚变堆芯', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'radiator', subtype: 'liquid_metal_fin', label: '液态金属外壁散热翼', zone: 'exterior', defaultMat: 'nanocomposite' },
  { category: 'radiator', subtype: 'cryo_microchannel', label: '超导微通道主动散热阵', zone: 'exterior', defaultMat: 'superconductor' },
  { category: 'weapon', subtype: 'railgun', label: '超高速电磁轨道穿甲炮', zone: 'hardpoint', defaultMat: 'superalloy' },
  { category: 'weapon', subtype: 'missile', label: '多联装破屏战术导弹架', zone: 'hardpoint', defaultMat: 'nanocomposite' },
  { category: 'weapon', subtype: 'laser', label: '高能相控脉冲激光阵', zone: 'hardpoint', defaultMat: 'superconductor' },
  { category: 'weapon', subtype: 'point_defense', label: '近防电磁速射护屏阵', zone: 'hardpoint', defaultMat: 'superalloy' },
  { category: 'avionics', subtype: 'neural_auto_bridge', label: '量子神经自动减员舰桥', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'avionics', subtype: 'manual_cic', label: '强化战术飞控指挥核心', zone: 'internal', defaultMat: 'superconductor' },
  { category: 'payload', subtype: 'reactive_armor', label: '反应式复合外挂装甲包', zone: 'exterior', defaultMat: 'metamaterial_armor' },
  { category: 'payload', subtype: 'keel_brace', label: '龙骨承力加强结构桁架', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'payload', subtype: 'fuel_tank', label: '高压低温推进剂增程舱', zone: 'internal', defaultMat: 'nanocomposite' },
  { category: 'payload', subtype: 'mining_rig', label: '深空大功率激光选矿舱', zone: 'internal', defaultMat: 'superalloy' },
  { category: 'payload', subtype: 'cargo_bay', label: '模块化重载集装箱货舱', zone: 'internal', defaultMat: 'nanocomposite' },
  { category: 'payload', subtype: 'colony_pod', label: '生态维生建城休眠舱', zone: 'internal', defaultMat: 'nanocomposite' },
];

export const DOCTRINE_META = [
  { id: 'vertical_titan', label: '全产业链纵向重工', desc: '四大车间日工时 +15%，特许矿场基建升级费 -15%' },
  { id: 'skunk_works', label: '前沿原型臭鼬院', desc: '基础/材料科学拟合速度 +20%，原型机台架试车周期缩短 + 经验 +25%' },
  { id: 'defense_prime', label: '皇家军工主承包商', desc: '国家军购船坞总装工时 -12%，主力战列线交付效率拔群' },
  { id: 'patent_syndicate', label: '星区专利与标准寡头', desc: '对外开放授权技术专利月度版税收益 +30%' },
  { id: 'free_trader', label: '星际航运与贸易财团', desc: '自营货船单趟运力 +35%，第三方物流运费 -25%，外销商船溢价 +8%' },
];

export const SMUGGLING_META = [
  { id: 'none', label: '合规报关', desc: '100% 依法缴纳进出口关税，0 缉私风险' },
  { id: 'discreet', label: '隐蔽夹带 (-40%税)', desc: '逃避 40% 惩罚性关税，每笔交易 +8% 缉私热度' },
  { id: 'aggressive', label: '暗道走私 (-75%税)', desc: '逃避 75% 惩罚性关税，热度飙升（宪章开启审计权时高热度将被重罚）' },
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
      <img class="v2-corp-hero-bg" src="${esc(art)}" alt="${esc(title)}" loading="lazy" onerror="this.style.display='none'">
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
 * Render an authoritative Rust-sampled Physics Law regression curve SVG with
 * confidence band `[lower_bound_bp, upper_bound_bp]`, sweet-spot vertical guide,
 * and empirical hardware bench-test scatter points!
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
 * Renders any of the 7 V2 HullClasses with clickable slot nodes positioned strictly from Rust `hullLayout`.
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
  };
  const zoneColors = {
    stern: '#f59e0b',
    internal: '#34d399',
    exterior: '#38bdf8',
    hardpoint: '#f87171',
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
    <text x="10" y="13" fill="#7dd3fc" font-family="ui-monospace,monospace" font-size="9">SLOT-CAD // ${esc(String(hullClass).toUpperCase())} · 点击任意槽位换装定型部件</text>
  </svg>`;
}
