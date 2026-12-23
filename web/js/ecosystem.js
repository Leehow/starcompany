/**
 * StarCompany Full-Chain Corporate Ecosystem & Make-vs-Buy Supply Chain Controller
 * - Player Corporate Specialization vs Vertical Integration Control Tower
 * - Live 8-Niche Sector Profit Margin & Climate Radar
 * - Filterable Active Sector Companies Matrix (Buy Raw/L1/L2, Buy Studio Blueprints, Outsource Assembly)
 * - Player B2B Sales & Blueprint Licensing Desk (Monthly Royalties)
 * - Ecosystem Evolution Chronicle (Founded / Expanded / Pivoted / Bankrupt / Player Deals)
 */

const FOCUS_MODES = [
  {
    id: 'integrated',
    icon: '🏛️',
    title: '全产业链纵向一体化',
    badge: '均衡稳健',
    summary: '矿料、加工、设计、总装均衡推进，抗价格波动能力最强。',
    effects: '船坞产能 100% · 产线产能 100% · 无短板惩罚',
  },
  {
    id: 'design_house',
    icon: '📐',
    title: '高端蓝图设计工作室',
    badge: '版税 +30%',
    summary: '专注研发高成熟度舰船蓝图，向星区船厂与航运公司出售授权坐收月版税。',
    effects: '蓝图首期授权 +25% · 月度版税 +30% · 自建船坞产能 -15%',
  },
  {
    id: 'parts_specialist',
    icon: '⚙️',
    title: '特种部件专精制造商',
    badge: '外销 +28%',
    summary: '依托先进制造工艺量产推进器/散热/装甲部件，高溢价供给星区下游。',
    effects: '工厂产线产能 +25% · L2 零部件 B2B 外销溢价 +28%',
  },
  {
    id: 'pure_assembler',
    icon: '🚀',
    title: '纯总装快速交付船坞',
    badge: '船坞 +22%',
    summary: '外购星区预制材料与部件，专注总装交付急单并享有外包加速折扣。',
    effects: '船坞产能 +22% · B2B 外购 94 折 · 外包总装工时 85 折',
  },
  {
    id: 'raw_materials',
    icon: '⛏️',
    title: '上游资源与工业品霸主',
    badge: '产线 +30%',
    summary: '依托母星矿能与精炼加工优势，向星区大规模外销基础工业品赚取现金流。',
    effects: '工厂产线产能 +30% · L1 工业品 B2B 外销溢价 +12%',
  },
];

const SOURCING_LAYERS = [
  { id: 'layer0', label: 'L0 基础原料（矿/合金/能源）' },
  { id: 'layer1', label: 'L1 工业品（复材/超导/装甲）' },
  { id: 'layer2', label: 'L2 工艺零部件（推进/散热/武器）' },
  { id: 'assembly', label: 'L3 轨道船体总装工时' },
];

const SOURCING_OPTIONS = [
  ['auto', '自动平衡'],
  ['in_house', '自研自造优先'],
  ['outsource', '星区外购/外包优先'],
];

const TYPE_META = {
  mining_corp: { icon: '⛏️', label: '采矿公司', group: 'upstream' },
  energy_corp: { icon: '⚡', label: '能源采集公司', group: 'upstream' },
  materials_processor: { icon: '🧪', label: '材料加工公司', group: 'midstream' },
  parts_manufacturer: { icon: '⚙️', label: '核心部件制造', group: 'midstream' },
  design_studio: { icon: '📐', label: '飞船设计工作室', group: 'design' },
  assembly_contractor: { icon: '🏗️', label: '总装代工船坞', group: 'downstream' },
  shipyard: { icon: '🚢', label: '区域综合船厂', group: 'downstream' },
  transport_line: { icon: '🛰️', label: '星际航运物流', group: 'downstream' },
};

const FILTER_TABS = [
  ['all', '全部公司'],
  ['upstream', '⛏ 上游矿能'],
  ['midstream', '⚙ 中游材料与部件'],
  ['design', '📐 设计工作室'],
  ['downstream', '🚀 下游总装 · 船厂 · 航运'],
];

const STATUS_META = {
  growing: { label: '扩张中', cls: 'emerald' },
  stable: { label: '稳健经营', cls: '' },
  pivoting: { label: '战略转型', cls: 'amber' },
  distressed: { label: '盈利承压', cls: 'danger' },
};

const CLIMATE_META = {
  booming: { label: '🔥 蓝海高利', cls: 'emerald' },
  balanced: { label: '⚖ 供需平衡', cls: '' },
  crowded: { label: '⚠ 竞争拥挤', cls: 'danger' },
};

const EVENT_KIND_META = {
  founded: { icon: '🌱', label: '新设成立', cls: 'emerald' },
  expanded: { icon: '📈', label: '扩建产能', cls: '' },
  pivoted: { icon: '🔄', label: '赛道转型', cls: 'amber' },
  bankrupt: { icon: '💥', label: '破产退出', cls: 'danger' },
  player_deal: { icon: '🤝', label: '我方交易', cls: 'amber' },
};

function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text != null) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}

function fmt2(v) {
  if (v == null || Number.isNaN(Number(v))) return '0.00';
  return Number(v).toFixed(2);
}

function fmtSigned1(v) {
  const n = Number(v || 0);
  return `${n >= 0 ? '+' : ''}${n.toFixed(1)}%`;
}

export function createEcosystemController({ getRules, getState, doAct, runBusy, selectTab, focusMapSystem }) {
  let groupFilter = 'all';
  let nicheFilter = null;
  let preselectedBuyerId = '';

  function sysName(rules, sysId) {
    return rules?.systems?.find((s) => s.id === sysId)?.name || sysId;
  }

  function renderStrategyAndNiche(state, rules) {
    const sc = state.ship_company || {};
    const eco = sc.ecosystem || { companies: [], niche_health: [], events: [] };
    const profile = sc.corporate_profile || {
      focus_mode: 'integrated',
      sourcing_policies: {},
      blueprint_licenses: [],
      total_b2b_sales: 0,
      total_b2b_purchases: 0,
      total_blueprint_royalties: 0,
    };

    // Header KPI strip
    const kpiHost = document.getElementById('ecoKpiStrip');
    if (kpiHost) {
      kpiHost.replaceChildren();
      const monthlyBpRoyalty = (profile.blueprint_licenses || []).reduce((s, l) => s + Number(l.royalty_per_month || 0), 0);
      const kpis = [
        ['活跃生态公司', `${(eco.companies || []).length} 家`, `累计新设 ${eco.total_births || 0} · 转型 ${eco.total_pivots || 0} · 退市 ${eco.total_exits || 0}`],
        ['累计 B2B 外销收入', `${fmt2(profile.total_b2b_sales)}`, '自产工业品 / 工艺部件对外供货'],
        ['累计供应链外购', `${fmt2(profile.total_b2b_purchases)}`, '外购原料 / 部件 / 蓝图 / 外包工时'],
        ['蓝图授权月版税', `+${fmt2(monthlyBpRoyalty)}/月`, `有效授权 ${(profile.blueprint_licenses || []).length} 份 · 累计 ${fmt2(profile.total_blueprint_royalties)}`],
      ];
      for (const [lbl, val, sub] of kpis) {
        const box = el('div', null, 'metric-box');
        box.append(el('small', lbl), el('strong', val), el('small', sub));
        kpiHost.append(box);
      }
    }

    const activeSummary = document.getElementById('ecoActiveFocusSummary');
    if (activeSummary) {
      const fm = FOCUS_MODES.find((x) => x.id === profile.focus_mode) || FOCUS_MODES[0];
      activeSummary.textContent = `${fm.title} · ${fm.badge}`;
    }

    // 5 Corporate Focus Cards
    const focusHost = document.getElementById('ecoFocusGrid');
    if (focusHost) {
      focusHost.replaceChildren();
      for (const fm of FOCUS_MODES) {
        const active = profile.focus_mode === fm.id;
        const card = el('div', null, `eco-focus-card${active ? ' is-active' : ''}`);
        const top = el('div', null, 'row');
        top.append(
          el('strong', `${fm.icon} ${fm.title}`),
          el('span', active ? '当前战略' : fm.badge, active ? 'badge emerald' : 'badge amber')
        );
        card.append(top, el('small', fm.summary), el('p', fm.effects, 'eco-focus-effect'));
        const btn = el('button', active ? '✓ 战略生效中' : '切换为此定位', active ? '' : 'primary');
        btn.type = 'button';
        btn.disabled = active;
        btn.onclick = () =>
          runBusy(() =>
            doAct(
              {
                type: 'set_corporate_strategy',
                focus_mode: fm.id,
                sourcing_policies: profile.sourcing_policies || {},
              },
              `切换公司战略定位为「${fm.title}」`
            )
          );
        card.append(btn);
        focusHost.append(card);
      }
    }

    // 4-Layer Make-vs-Buy Sourcing Policy Selectors
    const policyHost = document.getElementById('ecoSourcingBar');
    if (policyHost) {
      policyHost.replaceChildren();
      for (const layer of SOURCING_LAYERS) {
        const wrap = el('label', layer.label, 'eco-policy-item');
        const sel = document.createElement('select');
        const cur = profile.sourcing_policies?.[layer.id] || 'auto';
        for (const [val, txt] of SOURCING_OPTIONS) {
          sel.add(new Option(txt, val));
        }
        sel.value = cur;
        sel.onchange = () => {
          const nextPolicies = { ...(profile.sourcing_policies || {}), [layer.id]: sel.value };
          runBusy(() =>
            doAct(
              {
                type: 'set_corporate_strategy',
                focus_mode: profile.focus_mode || 'integrated',
                sourcing_policies: nextPolicies,
              },
              `更新「${layer.label}」采购策略`
            )
          );
        };
        wrap.append(sel);
        policyHost.append(wrap);
      }
    }

    // 8-Niche Sector Profit Margin & Climate Radar
    const nicheHost = document.getElementById('ecoNicheGrid');
    if (nicheHost) {
      nicheHost.replaceChildren();
      for (const nh of eco.niche_health || []) {
        const meta = TYPE_META[nh.company_type] || { icon: '🏢', label: nh.label, group: 'all' };
        const clim = CLIMATE_META[nh.climate] || CLIMATE_META.balanced;
        const isPicked = nicheFilter === nh.company_type;
        const card = el('button', null, `eco-niche-card${isPicked ? ' is-selected' : ''}`);
        card.type = 'button';
        const top = el('div', null, 'row');
        top.append(el('strong', `${meta.icon} ${nh.label}`), el('span', clim.label, `badge ${clim.cls}`));
        const mid = el('div', null, 'row');
        mid.style.marginTop = '4px';
        mid.append(
          el('small', `活跃 ${nh.company_count} 家`),
          el('strong', `利润率 ${fmtSigned1(nh.margin_pct)}`, nh.margin_pct >= 10 ? 'pos' : nh.margin_pct <= 1 ? 'neg' : '')
        );
        card.append(top, mid);
        card.onclick = () => {
          nicheFilter = nicheFilter === nh.company_type ? null : nh.company_type;
          groupFilter = 'all';
          renderCompaniesMatrix(getState(), getRules());
          renderStrategyAndNiche(getState(), getRules());
        };
        nicheHost.append(card);
      }
    }
  }

  function renderCompaniesMatrix(state, rules) {
    if (!state || !rules) return;
    const sc = state.ship_company || {};
    const eco = sc.ecosystem || { companies: [] };
    const profile = sc.corporate_profile || { focus_mode: 'integrated' };
    const companies = eco.companies || [];

    // Filter tabs
    const tabsHost = document.getElementById('ecoFilterTabs');
    if (tabsHost) {
      tabsHost.replaceChildren();
      for (const [key, label] of FILTER_TABS) {
        const btn = el('button', label, !nicheFilter && groupFilter === key ? 'primary' : '');
        btn.type = 'button';
        btn.onclick = () => {
          groupFilter = key;
          nicheFilter = null;
          renderCompaniesMatrix(getState(), getRules());
          renderStrategyAndNiche(getState(), getRules());
        };
        tabsHost.append(btn);
      }
      if (nicheFilter) {
        const clearBtn = el('button', `✕ 清除赛道筛选（${TYPE_META[nicheFilter]?.label || nicheFilter}）`, 'cyan');
        clearBtn.type = 'button';
        clearBtn.onclick = () => {
          nicheFilter = null;
          renderCompaniesMatrix(getState(), getRules());
          renderStrategyAndNiche(getState(), getRules());
        };
        tabsHost.append(clearBtn);
      }
    }

    const host = document.getElementById('ecoCompaniesGrid');
    if (!host) return;
    host.replaceChildren();

    const filtered = companies.filter((c) => {
      if (nicheFilter) return c.company_type === nicheFilter;
      if (groupFilter === 'all') return true;
      return (TYPE_META[c.company_type]?.group || 'all') === groupFilter;
    });

    if (!filtered.length) {
      host.append(el('small', '当前筛选条件下暂无活跃星区公司（每月 1 日市场缺口会自动催生新企业入驻）。'));
      return;
    }

    const activeBuilds = sc.shipyard_builds || [];
    const asmDisc = profile.focus_mode === 'pure_assembler';

    for (const c of filtered) {
      const meta = TYPE_META[c.company_type] || { icon: '🏢', label: c.company_type };
      const st = STATUS_META[c.status] || STATUS_META.stable;
      const card = el('div', null, `eco-company-card is-${c.status || 'stable'}`);

      // Header row
      const head = el('div', null, 'row');
      const titleBox = el('div');
      titleBox.append(
        el('strong', `${meta.icon} ${c.name}`),
        document.createElement('br'),
        el('small', `${meta.label} · 存续 ${c.age_months} 月 · 现金 ${fmt2(c.cash)}`)
      );
      const pills = el('div', null, 'controls');
      pills.append(el('span', st.label, `badge ${st.cls}`));
      const mapBtn = el('button', `🌌 ${sysName(rules, c.system_id)}`, 'eco-map-jump');
      mapBtn.type = 'button';
      mapBtn.title = '在战锤星图上定位该公司所在星系';
      mapBtn.onclick = () => focusMapSystem?.(c.system_id);
      pills.append(mapBtn);
      head.append(titleBox, pills);
      card.append(head);

      // Specialty & quote details
      const marketRef = sc.market_prices?.[c.specialty_item];
      let quoteNote = '';
      if (['mining_corp', 'energy_corp', 'materials_processor'].includes(c.company_type) && marketRef) {
        const effPrice = Number(c.unit_price) * (asmDisc ? 0.94 : 1.0);
        const diffPct = ((effPrice / marketRef - 1) * 100).toFixed(0);
        quoteNote = `（星区均价 ${fmt2(marketRef)}，${Number(diffPct) <= 0 ? `省 ${Math.abs(Number(diffPct))}%` : `+${diffPct}%`}）`;
      } else if (c.company_type === 'parts_manufacturer') {
        quoteNote = asmDisc ? '（纯总装 94 折采购）' : '（直接入库 L2 预制部件）';
      } else if (c.company_type === 'assembly_contractor') {
        quoteNote = asmDisc ? '（纯总装外包 85 折）' : '（立即推进在建船工时）';
      }

      const info = el('div', null, 'eco-company-meta');
      const priceLabel =
        c.company_type === 'design_studio'
          ? `蓝图售价 ${fmt2(c.unit_price)} 信用`
          : c.company_type === 'assembly_contractor'
            ? `代工单价 ${fmt2(c.unit_price * (asmDisc ? 0.85 : 1))} 信用/工时 ${quoteNote}`
            : c.company_type === 'shipyard' || c.company_type === 'transport_line'
              ? `产能 ${c.capacity} · 净资产 ${fmt2(c.net_worth)}`
              : `报价 ${fmt2(c.unit_price * (asmDisc ? 0.94 : 1))} 信用/单位 ${quoteNote}`;

      info.append(
        el('div', `主营业务：${c.specialty_label}`),
        el('small', `${priceLabel} · 利润率 ${fmtSigned1(c.margin_pct)} · 本月余量 ${c.available_stock}/${c.capacity}`),
        el('small', `动态：${c.last_event || '正常运营中'}`, 'eco-last-ev')
      );
      card.append(info);

      // Contextual Make-vs-Buy Action Bar
      const actions = el('div', null, 'controls eco-company-actions');
      if (['mining_corp', 'energy_corp', 'materials_processor'].includes(c.company_type)) {
        for (const qty of [5, 15]) {
          const cost = (Number(c.unit_price) * (asmDisc ? 0.94 : 1.0) * qty).toFixed(1);
          const b = el('button', `🛒 采购 ×${qty} (${cost})`, qty === 5 ? 'primary' : '');
          b.type = 'button';
          b.disabled = c.available_stock < qty;
          b.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'buy_from_ecosystem_company', company_id: c.id, quantity: qty },
                `向「${c.name}」采购 ${c.specialty_label} ×${qty}`
              )
            );
          actions.append(b);
        }
      } else if (c.company_type === 'parts_manufacturer') {
        for (const qty of [1, 2]) {
          const cost = (Number(c.unit_price) * (asmDisc ? 0.94 : 1.0) * qty).toFixed(1);
          const b = el('button', `🛒 外购部件 ×${qty} (${cost})`, qty === 1 ? 'primary' : '');
          b.type = 'button';
          b.disabled = c.available_stock < qty;
          b.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'buy_from_ecosystem_company', company_id: c.id, quantity: qty },
                `向「${c.name}」外购预制部件 ${c.specialty_label} ×${qty}`
              )
            );
          actions.append(b);
        }
      } else if (c.company_type === 'design_studio') {
        const b = el('button', `📐 购入成品验证蓝图 (${fmt2(c.unit_price)})`, 'cyan');
        b.type = 'button';
        b.onclick = () =>
          runBusy(async () => {
            await doAct({ type: 'buy_studio_blueprint', company_id: c.id }, `向「${c.name}」购入成品蓝图`);
          });
        actions.append(b);
      } else if (c.company_type === 'assembly_contractor') {
        if (!activeBuilds.length) {
          actions.append(el('small', '当前无在建飞船；开建后可随时向该公司外包总装工时加速交付。'));
        } else {
          const sel = document.createElement('select');
          sel.style.flex = '1';
          for (const j of activeBuilds) {
            sel.add(new Option(`${j.blueprint_name} (${Number(j.completed_labor_exact ?? j.completed_labor).toFixed(0)}/${j.total_labor}h)`, j.id));
          }
          const hrs = Math.min(25, c.available_stock);
          const cost = (Number(c.unit_price) * (asmDisc ? 0.85 : 1.0) * hrs).toFixed(1);
          const b = el('button', `⚡ 外包 +${hrs}h (${cost})`, 'primary');
          b.type = 'button';
          b.disabled = hrs <= 0;
          b.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'outsource_build_assembly', build_id: sel.value, company_id: c.id, labor_hours: hrs },
                `向「${c.name}」外包 ${hrs}h 船体总装工时`
              )
            );
          actions.append(sel, b);
        }
      } else if (c.company_type === 'shipyard' || c.company_type === 'transport_line') {
        const b = el('button', '📜 推销己方蓝图授权（收月版税）', 'cyan');
        b.type = 'button';
        b.onclick = () => {
          preselectedBuyerId = c.id;
          renderSalesAndLicensing(getState(), getRules());
          document.querySelector('[data-subtab="ecosystem:licensing"]')?.click();
          document.getElementById('ecoLicensingCard')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
        };
        actions.append(b);
      }

      card.append(actions);
      host.append(card);
    }
  }

  function renderSalesAndLicensing(state, rules) {
    if (!state || !rules) return;
    const sc = state.ship_company || {};
    const eco = sc.ecosystem || { companies: [] };
    const profile = sc.corporate_profile || { focus_mode: 'integrated', blueprint_licenses: [] };
    const focus = profile.focus_mode || 'integrated';

    // 1. Player B2B Sales (L1 goods & L2 crafted parts)
    const sellHost = document.getElementById('ecoSellHost');
    if (sellHost) {
      sellHost.replaceChildren();

      // L1 industrial goods
      for (const g of rules.manufacturing?.industrial_goods || []) {
        const stock = Number(sc.industrial_goods?.[g.id] || 0);
        const marketP = Number(sc.market_prices?.[g.id] || g.base_price);
        const unitSell = marketP * (focus === 'raw_materials' ? 1.12 : 0.98);
        const row = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        info.append(
          el('strong', `L1 ${g.name}（库存 ${stock.toFixed(1)}）`),
          el('small', `B2B 收购价 ${fmt2(unitSell)}/件${focus === 'raw_materials' ? '（上游资源战略 +12%）' : ''}`)
        );
        const acts = el('div', null, 'controls');
        for (const q of [5, 10]) {
          const btn = el('button', `外销 ×${q} (+${(unitSell * q).toFixed(1)})`, q === 5 ? 'primary' : '');
          btn.type = 'button';
          btn.disabled = stock + 0.001 < q;
          btn.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'sell_to_ecosystem', item_kind: 'layer1', item_id: g.id, quantity: q },
                `向星区外销 ${g.name} ×${q}`
              )
            );
          acts.append(btn);
        }
        row.append(info, acts);
        sellHost.append(row);
      }

      // L2 crafted parts inventory
      const partEntries = Object.entries(sc.parts_inventory || {}).filter(([, q]) => q > 0);
      if (partEntries.length) {
        sellHost.append(el('h3', 'L2 预制工艺零部件外销（高附加值）'));
        for (const [key, qty] of partEntries) {
          const [pid, procId] = key.split('@');
          const part = rules.ship_parts?.parts?.find((p) => p.id === pid);
          const proc = rules.manufacturing?.processes?.find((p) => p.id === procId);
          const matVal = Object.entries(part?.base_materials || {}).reduce(
            (sum, [m, mqty]) => sum + Number(mqty) * Number(sc.market_prices?.[m] || 6),
            0
          );
          const specMult = focus === 'parts_specialist' ? 1.28 : 1.14;
          const unitSell = Math.max(16, matVal * Number(proc?.cost_mult || 1) * specMult);

          const row = el('div', null, 'item-row');
          const info = el('div', null, 'item-info');
          info.append(
            el('strong', `L2 ${part?.name || pid} [${proc?.name || procId}] ×${qty}`),
            el('small', `星区部件收购价 ${fmt2(unitSell)}/套${focus === 'parts_specialist' ? '（部件专精 +28%）' : ''}`)
          );
          const btn = el('button', `外销 ×1 (+${unitSell.toFixed(1)})`, 'cyan');
          btn.type = 'button';
          btn.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'sell_to_ecosystem', item_kind: 'layer2', item_id: key, quantity: 1 },
                `向星区外销零部件 ${part?.name || pid} ×1`
              )
            );
          row.append(info, btn);
          sellHost.append(row);
        }
      } else {
        const hint = el('small', '提示：在「⚙️ 产线与专利工坊」预制工艺零部件后，可在此高溢价外销给星区造船厂（切换「特种部件专精」溢价 +28%）。');
        hint.style.display = 'block';
        hint.style.marginTop = '8px';
        sellHost.append(hint);
      }
    }

    // 2. Player Blueprint Licensing Out Desk
    const bpSel = document.getElementById('ecoLicenseBpSelect');
    const buyerSel = document.getElementById('ecoLicenseBuyerSelect');
    const signBtn = document.getElementById('ecoSignLicenseBtn');
    const listHost = document.getElementById('ecoActiveLicensesHost');

    if (bpSel && buyerSel && signBtn) {
      const prevBp = bpSel.value;
      const prevBuyer = preselectedBuyerId || buyerSel.value;
      preselectedBuyerId = '';

      bpSel.replaceChildren(
        ...(sc.blueprints || []).map((b) => new Option(`${b.name}（成熟度 Lv.${b.maturity}）`, b.id))
      );
      if ((sc.blueprints || []).some((b) => b.id === prevBp)) bpSel.value = prevBp;

      const buyers = [
        ...(eco.companies || [])
          .filter((c) => ['shipyard', 'transport_line', 'assembly_contractor'].includes(c.company_type))
          .map((c) => ({ id: c.id, label: `${c.name}（${TYPE_META[c.company_type]?.label || c.company_type} · ${sysName(rules, c.system_id)}）` })),
        ...(sc.npc_companies || []).map((n) => ({ id: n.id, label: `${n.name}（主力竞争船厂）` })),
      ];
      buyerSel.replaceChildren(...buyers.map((b) => new Option(b.label, b.id)));
      if (buyers.some((b) => b.id === prevBuyer)) buyerSel.value = prevBuyer;

      signBtn.disabled = !(sc.blueprints || []).length || !buyers.length;
      signBtn.onclick = () =>
        runBusy(() =>
          doAct(
            {
              type: 'license_blueprint_out',
              blueprint_id: bpSel.value,
              buyer_company_id: buyerSel.value,
            },
            '对外签署飞船蓝图授权合同'
          )
        );
    }

    if (listHost) {
      listHost.replaceChildren();
      const lics = profile.blueprint_licenses || [];
      if (!lics.length) {
        listHost.append(el('small', '尚未对外出售蓝图授权。切换「高端蓝图设计工作室」可使首期授权费 +25%、月度版税 +30%！'));
      } else {
        for (const l of [...lics].reverse()) {
          const row = el('div', null, 'item-row');
          const info = el('div', null, 'item-info');
          info.append(
            el('strong', `📜 ${l.blueprint_name} → ${l.buyer_name}`),
            el('small', `签约日 ${l.signed_on} · 累计收益 ${fmt2(l.total_earned)} 信用`)
          );
          row.append(info, el('span', `+${fmt2(l.royalty_per_month)}/月`, 'badge emerald'));
          listHost.append(row);
        }
      }
    }
  }

  function renderChronicle(state, rules) {
    const host = document.getElementById('ecoChronicleHost');
    if (!host) return;
    host.replaceChildren();
    const events = [...(state?.ship_company?.ecosystem?.events || [])].reverse();
    if (!events.length) {
      host.append(el('small', '星区生态刚刚建立。随着按月结算推进，高利润赛道将诞生新公司，亏损企业将自动转型或破产退市。'));
      return;
    }
    for (const ev of events.slice(0, 18)) {
      const meta = EVENT_KIND_META[ev.kind] || { icon: '•', label: ev.kind, cls: '' };
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${meta.icon} ${ev.date} · ${ev.company_name}`),
        el('small', ev.summary)
      );
      const right = el('div', null, 'controls');
      right.append(el('span', meta.label, `badge ${meta.cls}`));
      if (ev.system_id && rules?.systems?.some((s) => s.id === ev.system_id)) {
        const jump = el('button', sysName(rules, ev.system_id), 'eco-map-jump');
        jump.type = 'button';
        jump.onclick = () => focusMapSystem?.(ev.system_id);
        right.append(jump);
      }
      row.append(info, right);
      host.append(row);
    }
  }

  return {
    render() {
      const state = getState();
      const rules = getRules();
      if (!state || !rules) return;
      renderStrategyAndNiche(state, rules);
      renderCompaniesMatrix(state, rules);
      renderSalesAndLicensing(state, rules);
      renderChronicle(state, rules);
    },
  };
}
