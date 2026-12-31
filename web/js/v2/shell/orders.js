// Supplemental controls for infrequent orders. Never offer an alternate path for
// quote-bound trades, construction, draft editors or System-only commands.
import { morphHtml } from '../../dom_morph.js';
import { esc } from '../ui/primitives.js';
import { choices } from '../ui/desk.js';

export const groups = {
  国库与税关: [
    'toggle_consumption_tax',
    'set_resource_tariff',
    'set_rd_subsidy',
    'set_economic_policy',
    'set_payroll_plan',
    'issue_war_bond',
    'resolve_receivership',
  ],
  军购与动员: ['issue_requisition', 'cancel_procurement_contract'],
  战役与情报: [
    'set_ship_boarding_doctrine',
    'request_boarding_support',
    'dispatch_boarding_wave',
    'infiltrate_ship_intel',
    'manage_ship_prisoners',
    'reverse_engineer_captured_ship',
  ],
  舰型档案与试制: ['build_demonstrator', 'showcase_blueprint', 'save_blueprint', 'clone_blueprint_block'],
  研发与专利: [
    'assign_rd_teams',
    'configure_science_budgets',
    'iterate_component_prototype',
    'cancel_component_bench_test',
    'set_patent_policy',
    'toggle_vendor_export_embargo',
  ],
  船厂与扩建: [
    'foreclose_layup_hull',
    'expand_shipyard_bay',
    'unlock_tooling_improvement',
    'build_branch_facility',
    'cancel_corp_infra_build',
  ],
  财务与商路: [
    'market_trade',
    'divest_domestic_firm_equity',
    'sell_corp_ship',
    'set_smuggling_posture',
    'issue_corp_bond',
    'repay_corp_bond',
  ],
  地方交涉: ['reply_kickback', 'respond_house_deal', 'lobby_noble_house'],
};
const captions = {
  assign_rd_teams: '分配课题团队',
  toggle_consumption_tax: '定向消费税',
  set_rd_subsidy: '科研补贴',
  showcase_blueprint: '展示或撤回蓝图',
  foreclose_layup_hull: '结清封存船体',
  clone_blueprint_block: '派生改型蓝图',
  set_payroll_plan: '代扣与居民债券',
  set_smuggling_posture: '关务策略',
  issue_requisition: '战时紧急征用',
  dispatch_boarding_wave: '派遣跳帮增援',
  request_boarding_support: '呼叫跳帮增援',
  cancel_procurement_contract: '违约解除军购合同',
  reverse_engineer_captured_ship: '拆解研究战利舰',
  toggle_vendor_export_embargo: '部件商出口禁令',
  divest_domestic_firm_equity: '减持实业股权',
  expand_shipyard_bay: '扩建轨道泊位',
  configure_science_budgets: '基础与材料科研经费',
  build_branch_facility: '开设区域分厂',
  sell_corp_ship: '出售自营舰船',
  set_patent_policy: '专利授权政策',
  lobby_noble_house: '赠送商务礼金',
  iterate_component_prototype: '改进原型机',
  infiltrate_ship_intel: '侦察敌舰',
  respond_house_deal: '答复贵族订单',
  unlock_tooling_improvement: '工装改造',
  resolve_receivership: '裁决托管方案',
  set_ship_boarding_doctrine: '舰队与单舰跳帮教范',
  manage_ship_prisoners: '战俘安置与赎回',
  save_blueprint: '按槽位定型舰船',
  set_economic_policy: '下月经济政策',
  set_resource_tariff: '调整进出口关税档位',
  market_trade: '出售自产余矿',
  set_seat_custom_note: '席位战术标签',
  grant_civilian_festival_bounty: '发放庆典抚恤',
  set_corp_rd_custom_banner: '设计院排产标记',
};
const labels = {
  planet_id: '行星',
  job_id: '工单',
  fleet_id: '舰队',
  ship_id: '舰船',
  contract_id: '合同',
  blueprint_id: '蓝图',
  resource_id: '商品',
  rates: '八项税率 / bp',
  branch: '裁决方案',
};
const cargo = {
  consumer_goods: '民用品',
  food: '粮食',
  luxury_goods: '奢侈品',
  pay: '支付',
  report: '举报',
  refuse: '拒绝',
  force_breach: '强行破舱',
  suppress_and_dock: '火力压制接舷',
  spearhead_core: '突袭核心',
  methodical_clear: '逐舱肃清',
  point_defense_screen: '点防拦截',
  escort_intercept: '护卫拦截',
  bulkhead_hold: '舱壁固守',
  counter_sortie: '出舱反击',
  corvette: '护卫舰',
  destroyer: '驱逐舰',
  cruiser: '巡洋舰',
  battleship: '战列舰',
  mining: '采矿船',
  freighter: '货船',
  colony: '殖民船',
  sell: '出售',
  domestic: '国内',
  international: '星际',
  protect: '保护',
  encourage: '鼓励',
  balanced: '均衡',
  attack: '进攻',
  defend: '防守',
  repatriate: '遣返',
  ransom: '赎回',
  none: '停止',
  discreet: '谨慎',
  aggressive: '激进',
  open_license: '开放授权',
  proprietary_monopoly: '专有垄断',
  peace: '和平',
  mobilization: '动员',
  war: '战时',
  regional_refinery: '区域精炼厂',
  forward_shipyard: '前进分船坞',
};
function candidates(v, type, name) {
  const c = v.corp,
    m = v.military,
    g = v.governance;
  const pairs = (items, key = 'id', label = 'name') =>
    (items || []).map((x) => [x[key], x[label] || x[key]]).filter(([id]) => id);
  switch (name) {
    case 'planet_id':
      return pairs(
        v.galaxy.systems
          .flatMap((s) => s.planets)
          .filter((p) => p.owner_polity === (v.seat.polity_id || c.host_polity_id)),
      );
    case 'component_id':
    case 'design_id':
      return pairs(c.science?.components);
    case 'patent_id':
      return pairs(c.science?.patents, 'id', 'title');
    case 'blueprint_id':
    case 'source_blueprint_id':
      return pairs(c.blueprints);
    case 'project_id':
      return pairs(c.rd_projects);
    case 'campaign_id':
      return pairs(m.active_boardings, 'campaign_id', 'target_ship_name');
    case 'contract_id':
      return pairs(
        type === 'cancel_procurement_contract' ? v.contracts.procurements : v.contracts.tenders,
        'id',
        'title',
      );
    case 'job_id':
      return pairs(
        type === 'cancel_corp_infra_build' ? c.infra_build_queue : c.shipyard_jobs,
        'id',
        'hull_custom_name',
      );
    case 'ship_id':
    case 'source_ship_id':
      return pairs(type === 'sell_corp_ship' ? c.corp_ships : [...c.corp_ships, ...m.ships]);
    case 'target_ship_id':
      return [
        ...pairs(m.active_boardings, 'target_ship_id', 'target_ship_name'),
        ...pairs(m.boarding_targets, 'target_ship_id', 'target_ship_name'),
        ...pairs(m.ships),
      ];
    case 'fleet_id':
    case 'source_fleet_id':
      return pairs(m.fleets);
    case 'demand_id':
      return pairs(g.active_kickbacks, 'id', 'gov_name');
    case 'deal_id':
      return pairs(g.active_house_deals);
    case 'house_id':
      return pairs(g.houses);
    case 'firm_id':
      return pairs(v.markets.domestic_firms, 'firm_id');
    case 'vendor_id':
      return pairs(v.patent_ecosystem.vendors);
    case 'resource_id':
      return pairs(v.markets.rows, 'resource_id');
    case 'mode':
      return pairs(v.fiscal.policy?.presets, 'mode');
    default:
      return [];
  }
}
function control(f, spec, v) {
  const type = spec.command,
    { ty, name } = f;
  const label = labels[name] || f.desc?.split(' (')[0] || name;
  const attr = `name="${esc(name)}" ${f.required ? 'required' : ''}`;
  const options = ty.match(/^enum\(([^()]+)\)$/)?.[1].split('|');
  let field;
  if (ty === 'bool') field = `<input name="${esc(name)}" type="checkbox">`;
  else if (options || name === 'branch') {
    const items = options?.map((id) => [id, cargo[id] || id]) || [
      [1, '注资增股'],
      [2, '开放变现'],
      [3, '纯变现'],
    ];
    field = `<select ${attr}>${f.required ? '' : '<option value="">不指定</option>'}${choices(items)}</select>`;
  } else if (/^(object|array)/.test(ty)) {
    const sample =
      JSON.parse(spec.example_json)[name] ?? (name === 'rates' ? v.fiscal.policy?.active.rates : null);
    field = `<textarea ${attr} rows="3" placeholder="${esc(JSON.stringify(sample))}"></textarea>`;
  } else if (/^(number|[ui]\d+)/.test(ty)) {
    field = `<input type="number" step="${ty === 'number' ? 'any' : '1'}" ${attr}>`;
  } else {
    const list = candidates(v, type, name);
    field = `<input ${attr} list="options-${esc(name)}"><datalist id="options-${esc(name)}">${choices(list)}</datalist>`;
  }
  return `<label>${esc(label)}${field}</label>`;
}
export function orderPayload(form, spec) {
  const values = new FormData(form),
    data = {};
  for (const { name, ty, required } of spec.fields) {
    const value = values.get(name);
    if (ty === 'bool') data[name] = values.has(name);
    else if (value !== '' && value != null) {
      if (/^(number|[ui]\d+)/.test(ty)) data[name] = Number(value);
      else if (/^(object|array)/.test(ty)) data[name] = JSON.parse(value);
      else data[name] = value;
    } else if (required) throw Error('请填写必需项');
  }
  return spec.dynamic
    ? { type: 'custom_action', action_id: spec.command, params: data }
    : { type: spec.command, ...data };
}
export function orders(el, { signal, getView, sendCmd, closeDrawer, go, role }) {
  let specs = new Map(),
    revision = 0;
  function render(id) {
    const spec = specs.get(id);
    const sections = {
      ...groups,
      席位委托: [...specs.values()].filter((x) => x.dynamic).map((x) => x.command),
    };
    const title = (x) => captions[x.command] || x.summary.split(/[（(，：]/)[0];
    const menu = Object.entries(sections)
      .map(([label, ids]) => {
        const subset = ids.filter((x) => specs.has(x));
        return subset.length
          ? `<optgroup label="${esc(label)}">${choices(
              subset.map((x) => [x, title(specs.get(x))]),
              id,
            )}</optgroup>`
          : '';
      })
      .join('');
    morphHtml(
      el,
      `<button data-dismiss class="exit">关闭</button><h2>专项指令</h2>
      <select aria-label="选择专项指令" data-order><option value="">选择事项</option>${menu}</select>
      ${
        spec
          ? `<form data-morph-key="${esc(id)}" data-order-kind="${esc(id)}">
        <p>${esc(title(spec))}</p>${spec.fields.map((f) => control(f, spec, getView())).join('')}
        <button>确认下达</button><output role="status"></output></form>`
          : ''
      }
      ${role === 'corp' ? '<p>仓储排队已退役，组件按单生产。</p><button data-replaces="queue_factory">配置组件车间 →</button>' : ''}`,
    );
  }
  async function open() {
    const rev = ++revision;
    el.hidden = false;
    morphHtml(el, '<button data-dismiss class="exit">关闭</button><p>正在调取指令目录…</p>');
    el.focus();
    try {
      const res = await fetch('/api/v2/schema', { signal, cache: 'no-store' });
      if (!res.ok) throw Error();
      const { commands } = await res.json();
      if (signal.aborted || rev !== revision) return;
      const allowed = new Set(Object.values(groups).flat());
      specs = new Map();
      for (const spec of commands) {
        if (![role, 'shared'].includes(spec.seat)) continue;
        const dynamic =
          spec.command !== 'custom_action' &&
          !allowed.has(spec.command) &&
          /"type"\s*:\s*"custom_action"/.test(spec.example_json);
        if (dynamic || allowed.has(spec.command)) specs.set(spec.command, { ...spec, dynamic });
      }
      render('');
    } catch {
      if (!signal.aborted && rev === revision)
        morphHtml(el, '<button data-dismiss>关闭</button> 目录暂不可用 <button data-retry>重试</button>');
    }
  }
  el.addEventListener(
    'click',
    (e) => {
      if (e.target.closest('[data-dismiss]')) closeDrawer();
      if (e.target.closest('[data-retry]')) open();
      if (e.target.closest('[data-replaces]')) go({ domain: 'production', subtab: 'component_workshops' });
    },
    { signal },
  );
  el.addEventListener(
    'change',
    (e) => {
      if (e.target.matches('[data-order]')) render(e.target.value);
    },
    { signal },
  );
  el.addEventListener(
    'submit',
    (e) => {
      e.preventDefault();
      const form = e.target,
        spec = specs.get(form.dataset.orderKind);
      if (!spec) return;
      const out = form.querySelector('output'),
        b = form.querySelector('button');
      if (b.disabled) return;
      try {
        const cmd = orderPayload(form, spec);
        b.disabled = true;
        if (
          !sendCmd(cmd, (r) => {
            if (!form.isConnected || signal.aborted || el.hidden) return;
            out.textContent = r.message;
            b.disabled = false;
          })
        )
          b.disabled = false;
      } catch {
        out.textContent = '请核对必填项与结构化参数格式。';
      }
    },
    { signal },
  );
  return {
    open,
    close() {
      revision++;
      el.hidden = true;
      specs.clear();
    },
  };
}
