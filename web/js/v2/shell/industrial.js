import { morphHtml } from '../../dom_morph.js';
import { handleVoyagerUiClick } from '../../voyager_charter_ui.js';
import { handleBlindBoxUiClick } from '../../blind_box_ui.js';
import { handleGroundWildUiClick } from '../../ground_wild_ui.js';
import {
  handleVanguardUiChange,
  handleVanguardUiClick,
  handleVanguardUiSubmit,
  bindVanguardDragAndDrop,
} from '../../vanguard_wargear_ui.js';
import { deskHost, fields } from '../ui/desk.js';
import { shipStudioShell } from '../shared/ship_studio_shell.js';
import { marketPrices } from '../shared/market_prices.js';
import { financeHall } from '../shared/finance_hall.js';
import { starmap, mapTabs } from '../corp/starmap.js';
import { engineering, engineeringTabs, prototype, benchCurve } from '../corp/engineering.js';
import { production, productionTabs, deliveryBook } from '../corp/production.js';
import { contracts, contractTabs, serviceTable } from '../corp/contracts.js';
import { jitDrawer } from '../corp/jit_drawer.js';
import { corpFinance, financeTabs as corpTabs } from '../corp/finance.js';
import { lordFinance, financeTabs as lordTabs } from '../lord/finance.js';
import { warroom, warTabs } from '../lord/warroom.js';

export function industrial(root, env) {
  const { commands, s, signal, go, draw, getView, auth } = env;
  const lord = auth.scope.seat === 'lord',
    ctx = s.workContext;
  const $ = (sel) => root.querySelector(sel);
  const tabs = lord
    ? { warroom: warTabs, finance: lordTabs }
    : {
        starmap: mapTabs,
        engineering: engineeringTabs,
        production: productionTabs,
        contracts: contractTabs,
        finance: corpTabs,
      };
  const stage = $('.industrial');
  morphHtml(
    stage,
    '<div class="bench-curve line" hidden></div><div class="work-page"></div><section class="finance" hidden></section><section class="market" hidden></section><section class="service" hidden></section><section class="production" hidden></section><section class="studio" hidden></section>',
  );
  const plot = benchCurve($('.bench-curve'), env);
  const main = $('.work-page'),
    render = deskHost(main, signal, env.initialState?.deskDrafts);
  const hall = financeHall($('.finance'), env),
    market = marketPrices($('.market'), signal),
    service = serviceTable($('.service'), signal);
  const studioEl = $('.studio'), studio = shipStudioShell(studioEl, env);
  const dock = lord ? null : production($('.production'), $('.delivery'), env);
  const jit = lord ? null : jitDrawer($('.jit'), env);
  const send = (cmd) => commands.submit(cmd);
  bindVanguardDragAndDrop(main, send);
  main.addEventListener(
    'change',
    (e) => {
      if (e.target.matches('[data-component]')) {
        ctx.componentId = e.target.value;
        draw();
      } else if (e.target.name === 'blueprint_id') ctx.blueprintId = e.target.value;
      else handleVanguardUiChange(e.target, draw, () => auth);
    },
    { signal },
  );
  stage.addEventListener(
    'submit',
    (e) => {
      e.preventDefault();
      const f = e.target;
      if (handleVanguardUiSubmit(f, e.submitter, send)) return;
      const type = f.dataset.submit;
      if (!type) return;
      const data = fields(f);
      if (type === 'set_active_rd_frontiers') data.frontiers = new FormData(f).getAll('frontiers');
      if (type === 'configure_production_line') {
        const ids = [data.assigned_component_ids, ...new FormData(f).getAll('extra_model')];
        data.assigned_component_ids = data.line_mode === 'dedicated_flow_line' ? [...new Set(ids.filter(Boolean))] : [];
        delete data.extra_model;
      }
      if (type === 'reply_pitch_counter_offer') data.accept = false;
      if (type === 'respond_survey_ship_order') data.accept = true;
      if (data.blueprint_id) ctx.blueprintId = data.blueprint_id;
      if (type === 'publish_rfq') {
        const { title, ...spec } = data;
        if (f.elements.max_crew_nominal.value === '') spec.max_crew_nominal = 0;
        send({ type, title, spec });
      } else send({ type, ...data });
    },
    { signal },
  );
  root.addEventListener(
    'click',
    (e) => {
      if (!e.target.closest('.industrial,.dossier,.jit')) return;
      if (e.target.closest('.planet-file,.jit')) return;
      if (handleVanguardUiClick(e.target, main, send, draw, () => auth)) return;
      const b = e.target.closest('button');
      if (!b) return;
      const d = b.dataset;
      if (d.command) {
        const cmd = JSON.parse(d.command);
        if (cmd.type === 'schedule_science_probe')
          cmd.idempotency_key = crypto.randomUUID?.() || crypto.getRandomValues(new Uint32Array(4)).join('-');
        send(cmd);
      } else if (d.jit != null && jit) {
        env.closeDrawer();
        if (d.contract) {
          ctx.orderId = d.contract;
          ctx.opId = d.lot;
          ctx.blueprintId = d.jit;
        }
        jit.open(b, d.jit, d.contract, d.lot);
      } else if (d.job) dock?.inspect(d.job);
      else if (d.refit) {
        ctx.shipId = d.refit;
        go({
          domain: lord ? 'warroom' : 'ship_studio',
          subtab: 'refit',
          focus: { kind: 'ship', id: d.refit },
        });
      } else if (d.rfq) {
        ctx.orderId = d.rfq;
        ctx.blueprintId = b.form.elements.blueprint_id.value;
        go({
          domain: 'ship_studio',
          subtab: 'blueprints',
          focus: { kind: 'blueprint', id: ctx.blueprintId },
        });
      } else if (d.try != null) prototype(b.form, env);
      else if (!handleVoyagerUiClick(b, main, send) && !handleBlindBoxUiClick(b, root, send))
        handleGroundWildUiClick(b, b.closest('.dossier') || main, send);
    },
    { signal },
  );
  return {
    tabs,
    close: () => jit?.close(),
    chronicle: () => dock ? deliveryBook(dock.history) : '',
    observe: (v) => dock?.observe(v),
    capture() {
      const dockSnap = dock?.capture?.() || null;
      return {
        deskDrafts: render.snapshot?.() || [],
        productionHistory: dockSnap?.history || [],
        productionDeskDrafts: dockSnap?.deskDrafts || [],
        shipStudio: studio.capture?.() || null,
      };
    },
    render(v, sub, sys, route) {
      const domain = s.domain,
        fin = domain === 'finance';
      const editing = domain === 'ship_studio' || (domain === 'warroom' && sub === 'refit');
      stage.hidden = !tabs[domain] && !editing;
      $('.desk').classList.toggle('editing', editing);
      hall(fin ? sub : null);
      $('.market').hidden = !fin || sub !== 'prices';
      if (!$('.market').hidden) market(v);
      const inDock = domain === 'production';
      // Don't keep the previous desk's tables or a full editor on the shipyard page.
      // deskHost keeps the form drafts. The editor owns a live canvas, so retain its node.
      if (inDock && studioEl.parentNode) {
        render(route, '');
        studioEl.remove();
      } else if (!inDock && !studioEl.parentNode) stage.append(studioEl);
      service(v, domain === 'contracts' && sub === 'service', inDock);
      dock?.render(v, domain === 'production' ? sub : null);
      studio(editing, route);

      plot(
        domain === 'engineering' && sub === 'laws_bench'
          ? v.corp.science.components.find((c) => c.id === ctx.componentId) || v.corp.science.components[0]
          : null,
      );
      const map = domain === 'starmap' && sub === 'routes';
      if (!lord) {
        $('.dossier').hidden = !map;
        if (map) morphHtml($('.dossier'), starmap(v, sub, sys));
      }
      main.hidden =
        stage.hidden ||
        map ||
        editing ||
        domain === 'production' ||
        !$('.finance').hidden ||
        !$('.market').hidden;
      if (!main.hidden) {
        if (domain === 'engineering' && sub === 'laws_bench' && !ctx.componentId)
          ctx.componentId = v.corp.science?.components[0]?.id;
        const page = {
          finance: () => (lord ? lordFinance(v, sub) : corpFinance(v, sub)),
          warroom: () => warroom(v, sub),
          starmap: () => starmap(v, sub, sys),
          contracts: () => contracts(v, sub, ctx),
          engineering: () => engineering(v, sub, ctx),
        };
        render(route, page[domain]());
      }
    },
  };
}
