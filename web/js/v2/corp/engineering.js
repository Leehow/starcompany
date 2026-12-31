import { esc, why } from '../ui/primitives.js';
import { facts, button, number, fold, choices, fields, post } from '../ui/desk.js';
import { spark } from '../ui/viz.js';
import { morphHtml, resetMorphCache } from '../../dom_morph.js';
import { renderCorpWargearWorkshopHtml } from '../../vanguard_wargear_ui.js';
import { processLabel } from './production.js';
export const engineeringTabs = [
  ['focus', '领域专注'],
  ['laws_bench', '探针与试车'],
  ['patents_vendors', '专利与供应商'],
];
function focus(v) {
  const e = v.patent_ecosystem,
    cl = e.private_innovation_climate,
    marks = v.corp.science.fom_thresholds_bp || [];
  return `<h2 data-tutorial-target="science_budget">研发专注 · 工程品质</h2><form data-submit="set_active_rd_frontiers" data-form-id="frontiers">
 <div class="line rd-budget">${number('单领域月度预算 / Cr', 'monthly_budget_per_frontier', e.monthly_budget_per_frontier)}
 <button>核定研发方向</button><span>当前月度科研总预算 <b>${esc(e.total_monthly_required_cost)} Cr</b></span></div>
 <div class="work-cards">${e.frontiers
   .map(
     (f) => `<article>
 <label><input type="checkbox" name="frontiers" value="${esc(f.id)}" ${f.active ? 'checked' : ''}>${esc(f.label_zh)}</label> ${why({ kind: 'fom_ceiling', id: f.id }, '专注度天花板')}
 <p>经费 ${f.monthly_budget} Cr · 占比 ${f.focus_share_bp} bp</p><progress max="10000" value="${f.focus_share_bp}"></progress>
 <p>品质 ${f.figure_of_merit_bp} · 可达第 ${f.achievable_ceiling_gen} 代 / ${f.achievable_ceiling_bp} bp</p>
 ${
   marks.length
     ? `<svg class="ruler" viewBox="0 0 320 30"><line x1="0" x2="320" y1="7" y2="7" stroke="currentColor"/>
 ${marks.map((n, i) => `<g transform="translate(${10 + (n * 291) / Math.max(...marks, f.achievable_ceiling_bp)},0)"><title>${n} bp</title><path d="M0 1v12" stroke="currentColor"/><text y="27">${i + 2}</text></g>`).join('')}
 <circle class="good" cx="${10 + (f.achievable_ceiling_bp * 291) / Math.max(...marks, f.achievable_ceiling_bp)}" cy="7" r="4"/></svg>`
     : ''
 }
 <small>${esc(f.route_zh)} · 实证 ${f.empirical_samples} 份</small></article>`,
   )
   .join('')}</div>
 </form>
 <h3>民间创新气候</h3>${facts([
   ['实际税负 / bp', cl.effective_tax_bp],
   ['民间资本 / bp', cl.private_capital_index_bp],
   ['民间研发效率 / bp', cl.private_rd_efficiency_bp],
   ['上月创投资金', cl.last_month_venture_inflow],
 ])}`;
}
function vendors(v) {
  const e = v.patent_ecosystem;
  return `<h2>专利交易所</h2><form data-submit="publish_patent_listing" class="line"><select name="frontier_or_patent_id">${choices([...e.frontiers.map((f) => [f.id, f.label_zh]), ...v.corp.science.patents.map((p) => [p.id, p.title || p.name || '注册专利'])])}</select>
 <select name="license_mode">${choices([
   ['per_hull', '按船计件'],
   ['regional_exclusive', '区域独占'],
   ['buyout', '买断'],
 ])}</select>
 ${number('首付 / Cr', 'upfront_fee', '', 0, '', { placeholder: '一次性费用' })}
 ${number('版税 / Cr', 'per_hull_royalty', '', 0, '', { placeholder: '每艘授权费' })}<button>挂牌</button></form>
 ${e.listings.length ? `<table class="patents"><thead><tr><th>领域 / 专利</th><th>代际</th><th>许可方式</th><th>首付 / Cr</th><th>版税 / Cr</th></tr></thead>
 <tbody>${e.listings.map((p) => `<tr data-morph-key="${esc(p.id)}">
 <td>${esc(p.frontier_zh)}<small>${esc(p.title)}</small></td><td>第 ${esc(p.tech_gen)} 代</td><td>${esc(p.mode_zh)}</td>
 <td>${esc(p.upfront_fee)}</td><td>${esc(p.per_hull_royalty)}</td></tr>`).join('')}</tbody></table>` : '<p class="muted">暂无挂牌专利。</p>'}
 ${fold('在手授权', e.corp_vendor_licenses.map((l) => `<p>${esc(l.vendor_name)} · ${esc(l.mode_zh)} · 第 ${l.licensed_gen} 代 · 版税 ${l.per_hull_royalty} Cr</p>`).join('') || '暂无授权')}<h2>部件商 · 共生参股</h2><div class="work-cards">${e.vendors
   .map(
     (w) => `<article><h3>${esc(w.name)}</h3>
 <p>${esc(w.primary_frontier_zh)} · 第 ${w.tech_gen} 代 · 持股 ${w.corp_equity_bp} bp</p>
 ${
   !w.can_license
     ? `<p class="warn">▲ ${esc(w.blocked_reason || '暂停授权')}</p>`
     : `<form class="line" data-submit="license_vendor_patent"><input name="vendor_id" type="hidden" value="${esc(w.id)}"><select name="license_mode">${choices(
         [
           ['single_hull', '单船 ' + w.quote_single_hull_fee],
           ['per_hull', '首付 ' + w.quote_per_hull_upfront + ' + 每船 ' + w.quote_per_hull_royalty],
           ['exclusive', '独占 ' + w.quote_exclusive_fee],
         ],
       )}</select><button>购买授权</button></form>`
 }
 <form data-submit="acquire_vendor_equity" class="line"><input name="vendor_id" type="hidden" value="${esc(w.id)}">${number('参股 15%–45% / bp', 'target_share_bp', 1500, 1500, 4500)}<button>参股</button></form>
 <small>估值 ${w.enterprise_valuation} · 15% 报价 ${w.quote_buy_15pct_cost} · 30% 报价 ${w.quote_buy_30pct_cost} Cr</small></article>`,
   )
   .join('')}</div>`;
}
export function engineering(v, sub, ctx) {
  if (sub === 'focus') return focus(v);
  if (sub === 'patents_vendors') return vendors(v);
  const sc = v.corp.science;
  const c = sc.components.find((c) => c.id === ctx.componentId) || sc.components[0];
  return `<h2 data-tutorial-target="prototype_bench">部件试车台</h2><select aria-label="部件" data-component>${choices(
    sc.components.map((c) => [c.id, c.name]),
    c?.id,
  )}</select>
 ${
   c
     ? `<article><h3>${esc(c.name)} ${why({ kind: 'duane', id: c.id }, '可靠性增长')}</h3>
 ${facts([
   ['台架试车', c.bench_test_cycles],
   ['原型海试', c.sea_trial_cycles],
   ['实测可靠性 / bp', c.measured_specs?.reliability_bp],
   ['在役件月', c.fleet_operating_part_months],
 ])}
 ${button('台架试车', { type: 'run_component_bench_test', design_id: c.id })}
 ${button('注册专利', { type: 'register_patent', target_kind: 'component', target_id: c.id, policy: 'open_license' })}
 <form data-submit="design_component_prototype" data-tutorial-target="component" data-form-id="${esc(c.id)}" class="line">
 <input type="hidden" name="category" value="${esc(c.category)}"><input type="hidden" name="subtype" value="${esc(c.subtype)}">
 <input required name="name" placeholder="改型名称"><select name="material_family">${choices(
   sc.materials.map((m) => [m.family, m.label_zh]),
   c.material_family,
 )}</select>
 <select name="process_id">${choices(
   sc.unlocked_processes.map((p, i) => [p, processLabel(p, i)]),
   c.process_id,
 )}</select>
 ${number('强度 / bp', 'intensity_bp', c.intensity_bp)}${number('调谐 / bp', 'tuning_bp', c.tuning_bp)}
 <button type="button" data-try>预演</button><button>立项研制</button><output></output></form></article>`
     : ''
 }
 ${fold('综合试验舰', v.corp.corp_ships.map((sh) => button(sh.name + ' · 改为试验舰', { type: 'configure_testbed_ship', ship_id: sh.id, action: 'convert' })).join('') + v.contracts.pitch_book.testbed_ships.map((sh) => `<p>${esc(sh.ship_name)} ${button('挂载所选部件', { type: 'configure_testbed_ship', ship_id: sh.ship_id, action: 'mount', component_id: c?.id })}${button('退役', { type: 'configure_testbed_ship', ship_id: sh.ship_id, action: 'retire' })}</p>`).join(''))}
 <h2>物理探针 · 拟合切片</h2><div class="work-cards">${sc.cosmic_domains
   .map(
     (d) => `<article><h3>${esc(d.label_zh)}</h3>
 有效观测 ${d.n_ok_observations} · 残差 ${d.residual_rms_bp} bp
 ${fittedCurve(d)}
 ${d.recommended_probes.map((p) => `<p>${button('探测 ' + p.x1_bp + ' / ' + p.x2_bp, { type: 'schedule_science_probe', domain_id: d.domain_id, intensity_bp: p.x1_bp, tuning_bp: p.x2_bp, scale_bp: d.slice.scale_bp, material_family: d.slice_material_id })} ${esc(p.rationale)}</p>`).join('')}</article>`,
   )
   .join('')}</div>
 ${renderCorpWargearWorkshopHtml(v)}`;
}
export async function prototype(form, { auth, commands }) {
  const out = form.querySelector('output');
  const clear = () => {
    commands.cancel('component.preview');
    out.textContent = '条件已变，请重新预演。';
  };
  form.addEventListener('input', clear, { once: true });
  try {
    const res = await commands.request('/api/v2/component.preview', post(auth, fields(form)));
    const x = await res.json();
    if (!res.fresh() || !res.ok) return;
    res.ticket.controller.signal.addEventListener('abort', () => (out.textContent = '预演已过期'), {
      once: true,
    });
    resetMorphCache(out);
    morphHtml(
      out,
      facts([
        ['预期产出 / bp', x.predicted_yield_bp],
        ['不确定度 / bp', x.uncertainty_band_bp],
        ['失稳风险 / bp', x.p_fail_est_bp],
        ['安全强度 / bp', x.estimated_safe_intensity_bp],
        ['最佳强度 / bp', x.estimated_sweet_spot_bp],
        ['预计可靠性 / bp', x.predicted_specs?.reliability_bp],
      ]),
    );
  } catch (e) {
    if (e.name !== 'AbortError') out.textContent = '未取得预演结果。';
  }
}

// A break in observed coverage must also break the plotted line.
export function fittedCurve(domain) {
  if (domain.availability != null && domain.availability !== 'ok') return '';
  const points = domain.curve_points;
  const fitted = points.filter((p) => p.point_kind === 'fitted');
  if (!fitted.length) return '<p>等待实测样本</p>';
  const lo = Math.min(...fitted.map((p) => p.lower_bound_bp));
  const hi = Math.max(...fitted.map((p) => p.upper_bound_bp));
  const x0 = points[0].x1_bp,
    x1 = points.at(-1).x1_bp;
  const x = (n) => (x1 === x0 ? 150 : 5 + ((n - x0) * 290) / (x1 - x0));
  const y = (n) => (lo === hi ? 36 : 66 - ((n - lo) * 60) / (hi - lo));
  const line = points
    .map((p, i) =>
      p.point_kind === 'fitted'
        ? `${points[i - 1]?.point_kind === 'fitted' ? 'L' : 'M'}${x(p.x1_bp)} ${y(p.y_bp)}`
        : '',
    )
    .join(' ');
  return `<svg class="fit-curve" viewBox="0 0 300 72" role="img" aria-label="实测拟合及置信范围">
 ${fitted
   .map(
     (
       p,
     ) => `<path stroke="currentColor" opacity=".7" d="M${x(p.x1_bp)} ${y(p.lower_bound_bp)} V${y(p.upper_bound_bp)}"/>
 <circle fill="currentColor" cx="${x(p.x1_bp)}" cy="${y(p.y_bp)}" r="3"><title>强度 ${p.x1_bp} · 产出 ${p.y_bp} bp</title></circle>`,
   )
   .join('')}
 <path stroke="currentColor" stroke-width="2" fill="none" d="${line}"/></svg>`;
}
export function benchCurve(host, env) {
  let key,
    version = 0;
  return async (component) => {
    const { commands, auth, signal } = env;
    const next =
      component &&
      JSON.stringify([
        component.id,
        component.revision,
        component.bench_test_cycles,
        component.sea_trial_cycles,
        component.combat_stress_cycles,
        component.fleet_operating_part_months,
        component.measured_specs?.reliability_bp,
        commands.stamp('ship_deck.preview'),
        component.initial_teething_rel_bp,
        component.target_mature_rel_bp,
      ]);
    if (key === next) return;
    key = next;
    const rev = ++version;
    commands.cancel('duane');
    host.hidden = true;
    if (!component) return;
    try {
      const r = await commands.request(
        '/api/v2/explain',
        post(auth, { kind: 'duane', id: component.id }),
        'duane',
      );
      const data = await r.json();
      if (rev !== version || signal.aborted || !r.ok || !r.fresh() || data.availability !== 'ok') return;
      const plot = spark({
        availability: data.availability,
        points: data.factors.map((f, i) => [i, f.value_num]),
      });
      if (!plot) return;
      morphHtml(
        host,
        `<small>试车可靠性 · ${esc(component.name)}</small> ${plot} <span>实测 ${esc(data.value_num)} bp</span>`,
      );
      host.hidden = false;
    } catch (e) {
      if (rev === version && e.name === 'AbortError') key = null;
    }
  };
}
