import { morphHtml } from '../../dom_morph.js';
import { mountCorpDrydockScene } from '../../corp_v2_scene.js';
import { esc, why } from '../ui/primitives.js';
import { art, button, choices, deskHost } from '../ui/desk.js';
import { commodity, commodityName } from '../shared/market_prices.js';
export const productionTabs = [
  ['assembly_slipways', '总装船坞'],
  ['component_workshops', '组件车间'],
  ['delivery', '竣工交付'],
];
export function deliveryBook(history) {
  const [latest, ...older] = history;
  if (!latest) return '';
  return art('corp_delivery', latest.title, latest.note) + (older.length ? `
    <table class="delivery-log"><thead><tr><th>日期</th><th>交接记录</th><th>累计交付</th><th>待验收</th></tr></thead>
    <tbody>${older.map((r) => r.date
      ? `<tr><td>${esc(r.date)}</td><td>${esc(r.title)} · ${esc(r.ship)}</td><td>${esc(r.total)} 艘</td><td>${esc(r.waiting)} 艘</td></tr>`
      : `<tr><td colspan="4">${esc(r.note)}</td></tr>`).join('')}</tbody></table>` : '');
}

function materials(j, expanded) {
  const active = new Map(), received = [], cancelled = [];
  for (const o of j.material_orders) {
    if (o.in_transit_qty > 0 || o.pending_qty > 0) {
      if (!active.has(o.resource_id)) active.set(o.resource_id, []);
      active.get(o.resource_id).push(`在途 ${o.in_transit_qty} · 待发 ${o.pending_qty} · 预计第 ${o.latest_eta_day} 日`);
    } else if (o.cancelled_qty > 0 || o.status?.includes('cancelled')) cancelled.push(o);
    else received.push(o);
  }
  function archive(label, orders, kind) {
    if (!orders.length) return '';
    const key = j.id + '-' + kind;
    // One text block per open ledger, no per-batch SVG trees or hidden rows.
    const lines = expanded.has(key) ? orders.map((o) =>
      `${commodityName(o.resource_id)}　收 ${o.received_qty}${o.cancelled_qty ? ' · 撤 ' + o.cancelled_qty : ''}　订于第 ${o.order_day} 日`
    ).join('\n') : '';
    return `<details class="v2-fold receipts" data-fold-key="${esc(key)}" data-morph-key="${esc(key)}">
      <summary>${label}（${orders.length} 项）</summary><div>${esc(lines)}</div></details>`;
  }
  return [...active].map(([id, lines]) => `<p class="incoming">${commodity(id)}　${esc(lines.join(' ／ '))}</p>`).join('')
    + j.material_gaps.map((g) => `<p class="warn">▲ ${commodity(g.resource_id)} 缺 ${g.gap_qty} · ${esc(g.reason)}</p>`).join('')
    + archive('已齐备材料', received, 'received') + archive('撤销及部分撤销', cancelled, 'cancelled');
}
const yardNames = { small: '轻型船坞', medium: '中型船坞', capital: '主力船坞' };
const labor = (j) =>
  `<progress value="${j.completed_labor}" max="${j.total_labor}"></progress>工时 ${j.completed_labor} / ${j.total_labor}`;
function job(j, c, expanded) {
  const bp = c.blueprints.find((b) => b.id === j.blueprint_id);
  const held = j.milestone_schedule?.in_layup_mooring;
  return `<section class="work-job" data-morph-key="${esc(j.id)}"><strong>${esc(j.hull_custom_name || bp?.name)}</strong>
 ${labor(j)}
 ${materials(j, expanded)}
 ${j.milestone_schedule ? button(held ? '复工' : '封存', { type: 'move_build_job_to_layup_mooring', job_id: j.id, resume_to_slipway: !!held }) : ''}
 ${j.can_cancel ? button('取消建造', { type: 'cancel_ship_build', job_id: j.id }) : ''}</section>`;
}
function assembly(c, expanded) {
  return `<div class="line"><h2>总装泊位 ${why({ kind: 'metric', id: 'dock_load' }, '泊位负载')}</h2><button data-tutorial-target="quote_entry" data-jit>船坞核价</button>
 ${button(c.overtime_shift ? '恢复单班' : '双班赶工', { type: 'set_shift_policy', overtime: !c.overtime_shift })}</div>
 ${c.assembly_yards
   .map(
     (
       y,
     ) => `<article class="lane"><header><strong>${yardNames[y.scale]}</strong><p>${y.berths} 泊 · 每泊 ${y.daily_labor_per_berth} 工时 / 日</p>
 ${button('扩建', { type: 'expand_assembly_yard', scale: y.scale })}</header><div>${
   c.shipyard_jobs
     .filter((j) => j.yard_scale === y.scale)
     .map((j) => job(j, c, expanded))
     .join('') || '暂无在建舰船'
 }</div></article>`,
   )
   .join('')}`;
}
function models(c, w) {
  const parts = c.science.components.filter((t) => t.category === w.category);
  const [primary, ...extra] = w.assigned_component_ids;
  const options = parts.map((t) => [t.id, t.name]);
  return `<label>专精型号<select name="assigned_component_ids">
    ${choices([['', '未指定'], ...options], primary || '')}</select></label>
    ${parts.length > 1 ? `<details class="v2-fold models" data-fold-key="models-${esc(w.id)}">
      <summary>附加型号</summary>${parts.map((t) => `<label><input type="checkbox" name="extra_model" value="${esc(t.id)}" ${extra.includes(t.id) ? 'checked' : ''}>${esc(t.name)}</label>`).join('')}</details>` : ''}`;
}
function workshops(c) {
  return `<h2>组件车间 · 先到先制</h2>${c.workshops
    .map(
      (
        w,
      ) => `<article class="lane"><header><strong>${esc(w.name)}</strong><p>等级 ${w.level}　换模剩 ${w.retool_days_left} 日</p>
 ${button('升级车间', { type: 'upgrade_workshop', workshop_id: w.id })}</header><div>
 ${
   c.workshop_tasks
     .filter((t) => t.workshop_id === w.id)
     .map(
       (t) =>
         `<div class="work-task"><button data-job="${esc(t.ship_job_id)}">${esc(t.component_name)} × ${t.quantity}</button><div>${labor(t)}</div></div>`,
     )
     .join('') || '等待生产单'
 }
 <form class="line" data-form-id="${esc(w.id)}" data-tutorial-target="workshop_supply" data-submit="configure_production_line">
 <input type="hidden" name="workshop_id" value="${esc(w.id)}">
 <select name="line_mode">${choices(
   [
     ['dedicated_flow_line', '专精流水线'],
     ['flexible_job_shop', '柔性工坊'],
     ['oem_outsource', '外协代工'],
   ],
   w.line_mode,
 )}</select>
 <select name="specialized_process">${choices(
   c.science.unlocked_processes.map((p, i) => [p, processLabel(p, i)]),
   w.specialized_process,
 )}</select>
 ${models(c, w)}<button>配置产线</button></form></div></article>`,
    )
    .join('')}`;
}
export const processLabel = (p, i) =>
  ({ proc_standard: '标准工艺', proc_budget_cast: '经济铸造' })[p] || '工艺 ' + (i + 1);
export function production(el, toast, env) {
  const { signal, s, draw } = env;
  morphHtml(el, '<div class="dock-scene"></div><div class="lanes"></div>');
  const render = deskHost(el.querySelector('.lanes'), signal, env.initialState?.productionDeskDrafts);
  const scene = mountCorpDrydockScene(el.querySelector('.dock-scene'), { onInspectJob: inspect });
  signal.addEventListener('abort', () => scene.destroy(), { once: true });
  const history = Array.isArray(env.initialState?.productionHistory)
    ? env.initialState.productionHistory.map((x) => ({ ...x }))
    : [];
  let deliveries, last, listed, timer;
  el.addEventListener('toggle', (e) => {
    if (e.target.matches('.receipts') && e.target.isConnected) draw();
  }, { signal, capture: true });
  function inspect(id) {
    const job = env.getView().corp.shipyard_jobs.find((j) => j.id === id);
    if (!job) return;
    Object.assign(s.workContext, { orderId: id, blueprintId: job.blueprint_id, opId: job.lot_id });
    s.rightCollapsed = false;
    draw();
  }
  function dismiss() {
    clearTimeout(timer);
    toast.hidden = true;
  }
  signal.addEventListener('abort', dismiss, { once: true });
  toast.addEventListener('click', dismiss, { signal });
  function observe(v) {
    const c = v.corp;
    if (deliveries != null && (c.total_deliveries > deliveries || c.unsold_hulls > listed)) {
      const delivered = c.total_deliveries > deliveries;
      const newLot = (l) => l.delivered_ship_id && !last.has(l.delivered_ship_id);
      const order = v.contracts.procurements.find((p) => p.seller_is_player_corp && p.lots.some(newLot));
      const lot = order?.lots.find(newLot);
      const ship = [...v.military.ships, ...c.corp_ships].find((sh) => sh.id === lot?.delivered_ship_id);
      const name = ship?.name || c.blueprints.find((b) => b.id === order?.blueprint_id)?.name || c.name;
      history.unshift({
        date: v.date, ship: name, total: c.total_deliveries, waiting: c.unsold_hulls ?? '—',
        title: delivered ? '舰船交付' : '完工挂牌',
        note: `${v.date} · ${name}　累计交付 ${c.total_deliveries} 艘 · 待验收 ${c.unsold_hulls ?? '—'} 艘`,
      });
      history.splice(40);
      if (lot) {
        s.workContext.shipId = lot.delivered_ship_id;
        s.workContext.opId = lot.lot_id;
      }
      dismiss();
      toast.hidden = false;
      timer = setTimeout(dismiss, 10000);
      morphHtml(toast, `<strong>${esc(history[0].title)}</strong><span>${esc(history[0].note)}</span>
        <button data-path="6">竣工交付</button><button class="exit" aria-label="关闭交付通知">×</button>`);
    }
    deliveries = c.total_deliveries;
    listed = c.unsold_hulls;
    last = new Set(v.contracts.procurements.flatMap((p) => p.lots.map((l) => l.delivered_ship_id)));
  }
  let prev;
  return {
    observe,
    history,
    inspect,
    capture: () => ({ history: history.map((x) => ({ ...x })), deskDrafts: render.snapshot() }),
    render(v, sub) {
      el.hidden = !sub;
      if (sub === 'delivery' && !toast.hidden) dismiss();
      if (!sub) return;
      const c = v.corp;
      if (c !== prev) {
        scene.update({
          assemblyYards: c.assembly_yards,
          shipyardJobs: c.shipyard_jobs,
          blueprints: c.blueprints,
          workshops: c.workshops,
          workshopTasks: c.workshop_tasks,
        });
        prev = c;
      }
      render(
        sub,
        sub === 'component_workshops'
          ? workshops(c)
          : sub === 'delivery'
            ? `<h2>竣工簿 · 累计交付 ${c.total_deliveries} 艘</h2>${deliveryBook(history) || '<p>本次值守尚无新船交接。</p>'}
   ${v.contracts.procurements
     .filter((p) => p.seller_is_player_corp)
     .flatMap((p) =>
       p.lots
         .filter((l) => l.delivered_ship_id)
         .map(
           (l) => `<button data-refit="${esc(l.delivered_ship_id)}">${esc(l.lot_id)} · 查看交付舰</button>`,
         ),
     )
     .join('')}`
            : assembly(c, new Set(Array.from(el.querySelectorAll('.receipts[open]'), (d) => d.dataset.foldKey))),
      );
    },
  };
}
