import { morphHtml } from '../../dom_morph.js';
import { esc } from '../ui/primitives.js';
import { choices, post, fields } from '../ui/desk.js';
import { commodity } from '../shared/market_prices.js';

// Shift the displayed decimal point only. The quote supplies the labor factor.
function laborPercent(bp) {
  if (!Number.isSafeInteger(bp)) return '—';
  const digits = String(bp).padStart(3,'0');
  const fraction = digits.slice(-2).replace(/0+$/, '');
  return digits.slice(0,-2) + (fraction ? '.'+fraction : '') + '%';
}

export function jitDrawer(el, { commands, auth, signal, s, getView, closeDrawer, notify }) {
  let anchor,
    rev = 0,
    quote,
    request,
    intent,
    status;
  const fresh = () =>
    !!quote && request?.fresh() && !!quote.quote_hash && (quote.valid || quote.can_stage) && quote.affordable;
  const result = () => el.querySelector('.quote-result');
  function expire() {
    quote = null;
    status = '行情、船坞或规则已更新，请刷新报价。';
    if (!el.hidden) paint();
  }
  function reset() {
    ++rev;
    commands.cancel('order.quote');
    quote = request = null;
  }
  function close() {
    reset();
    el.hidden = true;
    anchor?.focus({ preventScroll: true });
    anchor = null;
  }
  function paint() {
    const q = quote;
    morphHtml(
      result(),
      `<p role="status">${esc(status)}</p>
   ${
     q
       ? `<h2>${esc(q.blueprint_name)} · ${esc(q.grand_total_cash_due)} Cr</h2>
   <p>可用现金 ${esc(q.corp_cash_available)} Cr · 预计 ${esc(q.estimated_build_days)} 日</p>
   <p>${q.is_prototype_trial ? '原型海试' : '系列生产'} · 工时系数 ${laborPercent(q.series_learning_bp)} · ${esc(q.effective_labor_hours)} 工时</p>
   <p>料款 ${esc(q.materials_total)} · 税关 ${esc(q.tariff_net_total)} · 外协 ${esc(q.components_oem_surcharge)}</p>
   ${q.can_stage ? `<p>分批备料 · 本批 ${esc(q.batch_due)} Cr</p>` : ''}
   ${(q.material_lines || []).map((m) => `<p>${commodity(m.resource_id)} × ${esc(m.order_qty)}　${esc(m.subtotal)} Cr<br><small>${esc(m.note)}</small></p>`).join('')}
   ${(q.component_lines || []).map((c) => `<p>${esc(c.component_name)} × ${esc(c.quantity)} · 排队 ${esc(c.queue_wait_days)} 日</p>`).join('')}
   <p class="warn">${esc(q.errors?.join(' · '))}</p>`
       : ''
   }
   <button data-confirm-jit-build ${fresh() ? '' : 'disabled'}>确认锁料并开工</button>`,
    );
  }
  async function refresh() {
    reset();
    const id = rev;
    intent = fields(el.querySelector('form'));
    if (!intent.blueprint_id) {
      status = '请先点击定型新蓝图。';
      paint();
      return;
    }
    const pc = getView().contracts.procurements.find((p) => p.id === intent.contract_id);
    if (intent.contract_id) {
      const lot = pc?.lots.find((l) => l.lot_id === intent.lot_id && l.status === 'queued');
      if (!lot || (pc.blueprint_id && pc.blueprint_id !== intent.blueprint_id)) {
        status = '批次与蓝图不符或已开工，请重新选择。';
        paint();
        return;
      }
      intent.deployment_mode = 'contract';
    } else {
      intent.contract_id = null;
      intent.lot_id = null;
    }
    status = '正在联络船坞…';
    paint();
    try {
      const r = await commands.request('/api/v2/order.quote', post(auth, intent));
      const q = await r.json();
      if (id !== rev) return;
      if (!r.fresh()) return expire();
      if (!r.ok || q.blueprint_id !== intent.blueprint_id) throw Error(q.error?.message || '未取得报价');
      request = r;
      quote = q;
      status = '本次报价仅在当前行情与泊位下有效。';
      r.ticket.controller.signal.addEventListener(
        'abort',
        () => {
          if (id === rev) expire();
        },
        { once: true },
      );
      paint();
    } catch (err) {
      if (id === rev) {
        if (err.name === 'AbortError') return expire();
        status = err.message;
        paint();
      }
    }
  }
  el.addEventListener(
    'change',
    (e) => {
      if (e.target.closest('form')) refresh();
    },
    { signal },
  );
  el.addEventListener(
    'submit',
    (e) => {
      e.preventDefault();
      refresh();
    },
    { signal },
  );
  el.addEventListener(
    'click',
    (e) => {
      if (e.target.closest('[data-dismiss]')) return closeDrawer();
      if (!e.target.closest('[data-confirm-jit-build]')) return;
      if (!fresh()) return expire();
      const { blueprint_id, deployment_mode, contract_id, channel } = intent;
      const cmd = {
        type: 'start_ship_build',
        blueprint_id,
        contract_id,
        lot_id: intent.lot_id,
        deployment_mode,
        procurement_channel: channel,
        expected_quote_hash: quote.quote_hash,
        max_quote_total: quote.grand_total_cash_due,
      };
      reset();
      const sent = rev;
      status = '已送船坞，等待回执。';
      paint();
      if (
        !commands.submit(cmd, (r) => {
          if (sent !== rev) return;
          if (r.ok) {
            s.workContext.blueprintId = blueprint_id;
            closeDrawer();
            return;
          }
          status = /quote.?stale|报价|过期/i.test([r.code, r.message, r.error?.code].join(' '))
            ? '船坞已拒绝旧报价，未开工。请点击「刷新报价」后重新确认。'
            : '未开工，请核对条件后重新核价。';
          paint();
        })
      ) {
        status = '连接中断，请核对工单。';
        paint();
        notify(status, 'err');
      }
    },
    { signal },
  );
  return {
    close,
    open(btn, bpId, contractId, lotId) {
      const v = getView();
      anchor = btn;
      s.drawer = 'jit_quote';
      el.hidden = false;
      const id = [bpId, s.workContext.blueprintId].find((id) => v.corp.blueprints.some((b) => b.id === id))
        ?? v.corp.blueprints[0]?.id;
      morphHtml(
        el,
        `<button class="exit" data-dismiss aria-label="关闭核价">×</button><h2>船坞核价</h2>
   <form data-tutorial-target="drydock_launch" class="quote"><label>定型蓝图<select name="blueprint_id">${choices(
     v.corp.blueprints.map((b) => [b.id, b.name]),
     id,
   )}</select></label>
   <input name="contract_id" type="hidden" value="${esc(contractId)}"><input name="lot_id" type="hidden" value="${esc(lotId)}">${lotId ? '军购批次 ' + esc(lotId) : ''}
   <label ${lotId ? 'hidden' : ''}>用途<select name="deployment_mode">${choices(
     [
       ['export', '交付'],
       ['corp_fleet', '自营船队'],
     ],
     'export',
   )}</select></label>
   <label>采购渠道<select name="channel">${choices(
     [
       ['auto_cheapest', '择优'],
       ['domestic_only', '本地'],
       ['international_only', '星际'],
     ],
     'auto_cheapest',
   )}</select></label>
   <button>刷新报价</button></form><section class="quote-result"></section>`,
      );
      el.querySelector('form').reset();
      el.focus();
      refresh();
    },
  };
}
