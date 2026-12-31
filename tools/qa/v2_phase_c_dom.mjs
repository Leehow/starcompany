// Run after building --release -p sc-core --example phase_b_qa_views.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { app, win, views, run, tick, frame, sent, snap, $, click, errors } from './v2_dom_env.mjs';
import { tutorialBridge } from '../../web/js/v2/shell/tutorial_bridge.js';
import { groups, orderPayload } from '../../web/js/v2/shell/orders.js';
const schema = run(['schema']);
const dynamic = Object.entries(
  JSON.parse(readFileSync('data/v2/commands/custom_commands.json')).commands,
).map(([command, spec]) => ({ command, ...spec }));
const api = globalThis.fetch;
globalThis.fetch = async (url, opt) =>
  url === '/api/v2/schema'
    ? { ok: true, json: async () => ({ commands: [...schema, ...dynamic] }) }
    : api(url, opt);
const [lord, corp] = views;
process.env.SC_QA_CONTACT = '1';
const [contact] = run([]).views;
const rail = (id) => click('.rail [data-domain="' + id + '"]');
const tab = (id) => click('.brow [data-subtab="' + id + '"]');
const all = (q) => Array.from(document.querySelectorAll(q));
const visible = (el) => !!el && !el.closest('[hidden],details:not([open])');
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const art = new Set(),
  forms = new Set();
function inspect() {
  if (errors.length) throw errors[0];
  for (const img of all('img')) {
    assert.equal(img.getAttribute('decoding'), 'sync', img.outerHTML.slice(0, 130));
    if (visible(img) && img.src.includes('/assets/v2/')) art.add(img.src.split('/').pop());
  }
  for (const el of all('.statecraft > :not([hidden])').filter(visible)) {
    assert.doesNotMatch(el.textContent, /undefined|NaN|\[object Object\]/);
  }
}
function accepted(type, role = 'lord') {
  const { cmd, nonce } = sent.at(-1);
  assert.equal(cmd.type, type);
  const receipt = run([role], JSON.stringify(cmd));
  assert.ok(receipt.ok, JSON.stringify(receipt));
  frame({ type: 'cmd_ack', receipt: { ...receipt, nonce } });
  console.log('Rust OK', type, receipt.message.slice(0, 45));
}
async function open(v) {
  await app.joinRoom(v.room_id, v.seat.kind, 'test');
  snap(v);
  await tick();
  inspect();
}
async function checkOrders(role) {
  $('.commands').open = true;
  click('[data-action=orders]');
  await tick();
  const select = $('[data-order]');
  assert.ok(visible(select));
  const entries = [...select.options].map((o) => o.value).filter(Boolean);
  const wanted = [
    ...schema.filter((x) => Object.values(groups).flat().includes(x.command)),
    ...dynamic,
  ].filter((x) => [role, 'shared'].includes(x.seat));
  assert.deepEqual(entries.sort(), wanted.map((x) => x.command).sort());
  for (const item of wanted) {
    select.value = item.command;
    select.dispatchEvent(new Event('change', { bubbles: true }));
    inspect();
    const form = $('[data-order-kind]');
    assert.equal(form.dataset.orderKind, item.command);
    const example = JSON.parse(item.example_json),
      params = example.params || example;
    for (const field of item.fields) {
      const el = form.elements.namedItem(field.name);
      assert.ok(el, field.name);
      const val = params[field.name];
      if (val == null) continue;
      if (el.type === 'checkbox') el.checked = val;
      else el.value = typeof val === 'object' ? JSON.stringify(val) : String(val);
    }
    const cmd = orderPayload(form, { ...item, dynamic: !!example.action_id });
    assert.equal(cmd.type, example.type);
    for (const [name, val] of Object.entries(params))
      if (val != null && name !== 'type')
        assert.deepEqual((cmd.params || cmd)[name], val, item.command + ' ' + name);
    forms.add(cmd.type);
    if (['toggle_consumption_tax', 'set_smuggling_posture'].includes(cmd.type)) {
      form.requestSubmit();
      accepted(cmd.type, role);
    }
  }
  if (role === 'corp') {
    click('[data-replaces=queue_factory]');
    assert.ok(visible($('[data-submit=configure_production_line]')));
  } else click('.orders .exit');
}
async function guide(v) {
  const isLord = v === lord,
    role = v.seat.kind;
  const tut = isLord ? v.lord_tutorial : v.corp.tutorial;
  tut.active = true;
  const routes = isLord
    ? [
        'territory/map',
        'territory/map',
        'finance/fiscal',
        'warroom/procurement',
        'warroom/army',
        'court/outer',
      ]
    : [
        'engineering/focus',
        'engineering/laws_bench',
        'ship_studio',
        'production/component_workshops',
        'production/assembly_slipways',
        'starmap/mines',
      ];
  await open(v);
  if (!isLord) {
    assert.equal($('.bridge').dataset.domain, 'starmap');
    assert.equal($('.brow [aria-pressed=true]').dataset.subtab, 'routes');
    assert.equal($('.guided'), null);
    click('[data-guide=locate]');
  }
  const canvas = $('.world canvas');
  const check = (i) => {
    inspect();
    const [domain, sub] = routes[i].split('/');
    assert.equal($('.bridge').dataset.domain, domain);
    if (sub) assert.equal($('.brow [aria-pressed=true]').dataset.subtab, sub);
    const node = $('.guided');
    assert.equal(node?.dataset.tutorialTarget, tut.steps[i].id, tut.steps[i].id);
    assert.ok(visible(node), node.outerHTML.slice(0, 120));
    assert.equal(document.activeElement, node);
    if (isLord && i < 2) {
      const actions = node.closest('.frontier-actions');
      assert.ok(actions && actions.nextElementSibling.classList.contains('v2-stat-grid'));
    }
    if (i === 4 && !isLord) assert.ok(!$('.jit').hidden);
  };
  for (let i = 0; i < tut.steps.length; i++) {
    if (i === 1 && isLord) {
      // Supply a genuinely surveyed map before advancing to settlement.
      snap({ ...contact, lord_tutorial: tut });
    }
    if (i) click('[data-guide=next]');
    await tick();
    check(i);
  }
  if (isLord) snap(v);
  click('[data-guide=replay]');
  await tick();
  check(0);
  const baseline = sent.length;
  const absent = structuredClone(v);
  const altered = isLord ? absent.lord_tutorial : absent.corp.tutorial;
  altered.steps[0].id = 'absent_target';
  snap(absent);
  if (!isLord) click('[data-guide=locate]');
  await wait(820);
  assert.match($('.coach').textContent, /暂不可用/);
  click('[data-guide=next]');
  await tick();
  assert.match($('.coach').textContent, /2 \/ 6/);
  assert.equal(sent.length, baseline, 'browsing must not complete steps');
  click('[data-guide=skip]');
  accepted('update_' + role + '_tutorial', role);
  altered.active = false;
  snap(absent);
  assert.ok($('.coach').hidden);
  click('footer [data-action=tutorial]');
  accepted('update_' + role + '_tutorial', role);
  snap(v);
  await tick();
  if (!isLord) {
    assert.equal($('.guided'), null);
    click('[data-guide=locate]');
    await tick();
  }
  check(0);
  assert.equal($('.world canvas'), canvas);
  frame({ type: 'snapshot', rev: 2, view: absent, events: ['已回滚至初始快照'] });
  await tick();
  assert.notEqual($('.world canvas'), canvas);
  assert.equal($('.guided'), null);
  console.log(role, '6/6, missing, skip, replay, rollback OK');
}
async function delayedTarget() {
  const host = document.createElement('section');
  document.body.append(host);
  const life = new AbortController();
  const bridge = tutorialBridge(host, {
    role: 'lord',
    s: {},
    signal: life.signal,
    go(route) {
      assert.deepEqual(route, { domain: 'finance', subtab: 'fiscal' });
    },
  });
  bridge.render({ lord_tutorial: { active: true, steps: [{ id: 'late', target_tab: 'treasury' }] } });
  await tick();
  host.insertAdjacentHTML(
    'beforeend',
    '<details><details><button data-tutorial-target="late">税关</button></details></details>',
  );
  await tick();
  assert.equal(host.querySelectorAll('details[open]').length, 2);
  assert.equal(document.activeElement, host.querySelector('.guided'));
  life.abort();
  assert.equal(host.querySelector('.guided'), null);
  host.remove();
}
async function conditionalControls() {
  // Exercise conditional commands without pretending the day-0 fixture
  // has elected a parliament, suffered a rebellion or encountered a swarm.
  const v = structuredClone(contact);
  const p = v.governance.planets[0].planet_id;
  const b = { bill_id: 'bill', title_zh: '拨款', status: 'open_for_vote', yea_seats: 12 };
  Object.assign(v.regime_and_parliament, {
    regime: 'parliamentary_republic',
    active_bills: [b],
    peace_petitions: [{ status: 'pending', petition_id: 'petition' }],
  });
  v.governance.voyager_book.charters = [{ house_id: 'house', stage_kind: 'petitioned' }];
  v.governance.governors = [
    { id: 'g', name: '总督', planet_id: p, polity_id: v.seat.polity_id, term_end_month: 10 },
  ];
  v.governance.planets[0].local_retention_bp = 2500;
  v.regional_shipyards.yards = [{ yard_id: 'yard', planet_id: p, can_lord_toggle_shutdown: true }];
  v.wild_factions.awakened = true;
  v.wild_factions.factions = ['ironfang', 'starweave_court', 'silicant_concord', 'rift'].map(
    (faction_id) => ({ faction_id }),
  );
  v.void_swarm.stage = 'brood_invasion';
  v.void_swarm.nodes = [{ system_id: v.galaxy.systems[0].id }];
  v.military.active_boardings = [
    {
      campaign_id: 'b',
      target_ship_id: 'sh',
      attacker_polity: v.seat.polity_id,
      allowed_plans: ['sabotage_sample'],
      active_attacker_marines: 31,
      active_defender_marines: 5,
      intel_coverage_pct: 10,
    },
  ];
  await open(v);
  const dispatch = (q, type) => {
    const count = sent.length;
    click(q);
    assert.equal(sent.length, count + 1);
    assert.equal(sent.at(-1).cmd.type, type);
    return sent.at(-1).cmd;
  };
  rail('court');
  assert.match($('.court').textContent, /赞成 12/);
  dispatch('[data-p4c-propose-bill-form] button', 'propose_parliament_bill');
  dispatch('[data-p4c-whip-bill-form] button', 'whip_parliament_vote');
  tab('outer');
  const retain = $('[data-retain]');
  retain.value = '3500';
  retain.dispatchEvent(new Event('change', { bubbles: true }));
  assert.deepEqual(sent.at(-1).cmd, {
    type: 'set_governor_retention',
    planet_id: p,
    local_retention_bp: 3500,
  });
  dispatch('[data-command*="audit_planet"]', 'audit_planet');
  dispatch('[data-review-voyage-charter][data-approve=true]', 'review_voyage_charter');
  tab('rebellion');
  dispatch('[data-p4c-petition-id]', 'respond_peace_petition');
  dispatch('[data-reg-yard-shutdown-planet]', 'set_governor_shipyard_shutdown');
  rail('diplomacy');
  tab('wild');
  assert.equal(all('.wild-house').length, 4);
  dispatch('[data-wild-interact]', 'interact_wild_faction');
  tab('swarm');
  assert.ok($('[data-swarm-focus-sys]'));
  rail('warroom');
  tab('army');
  assert.equal(all('[data-command*="set_boarding_mission_plan"]').length, 1);
  const plan = dispatch('[data-command*="set_boarding_mission_plan"]', 'set_boarding_mission_plan');
  assert.equal(plan.mission_plan.target, 'visceral_sample');
  console.log('Conditional DOM dispatch OK (synthetic states, no kernel acceptance claim)');
}
try {
  await delayedTarget();
  await tick();
  inspect();
  await open(contact);
  for (const domain of ['court', 'doctrine', 'diplomacy']) {
    rail(domain);
    const tabs = all('.brow [data-subtab]');
    assert.equal(tabs.length, 3);
    for (const b of tabs) {
      b.click();
      await tick();
      inspect();
    }
  }
  rail('court');
  tab('inner');
  $('.court [data-fold-key=safety]').open = true;
  click('.court [data-soc*="set_contingency_rule"]');
  accepted('set_contingency_rule');
  tab('outer');
  assert.ok(visible($('.nr-family svg')));
  click('.nr-family:nth-of-type(2)');
  assert.equal(
    $('[data-house-detail]').dataset.houseDetail,
    $('.nr-family[aria-pressed=true]').dataset.house,
  );
  click('.roll-table [data-planet-link]');
  inspect();
  for (const lens of ['district', 'economy', 'rule']) {
    click('.brow [data-lens=' + lens + ']');
    inspect();
  }
  rail('doctrine');
  tab('ideology');
  click('.doctrine [data-soc*="survey"]');
  accepted('launch_social_survey');
  rail('diplomacy');
  tab('diplomacy');
  const pinned = $('[data-pin=empire_1]');
  pinned.focus();
  pinned.click();
  assert.equal(pinned.getAttribute('aria-pressed'), 'true');
  assert.equal(document.activeElement, pinned);
  click('[data-polity=empire_2]');
  assert.equal(all('.envoys article').length, 2);
  click('.envoys [data-command*="open_market"]');
  accepted('set_diplomacy');
  await checkOrders('lord');
  corp.corp.tutorial.active = false;
  await open(corp);
  for (const d of ['ship_studio', 'contracts', 'finance']) {
    rail(d);
    inspect();
  }
  corp.corp.total_deliveries++;
  frame({ type: 'patch', base_rev: 1, to_rev: 2, day: corp.day, sections: { corp: corp.corp } });
  assert.ok(!$('.delivery').hidden);
  click('.delivery [data-path]');
  assert.ok($('.delivery').hidden);
  assert.equal($('.bridge').dataset.domain, 'production');
  inspect();
  await checkOrders('corp');
  console.log('Supplemental form command types', forms.size);
  assert.equal(art.size, 8, [...art].join(','));
  console.log('Visible synchronous art', ...art);
  await conditionalControls();
  await guide(lord);
  await guide(corp);
  assert.deepEqual(errors, []);
} finally {
  app.destroy();
  win.close();
}
