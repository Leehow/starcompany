import { esc, why } from '../ui/primitives.js';
import { choices, number, button, fold, fireControl } from '../ui/desk.js';
import { tenders, pitchBook } from '../corp/contracts.js';
import { city } from '../corp/finance.js';
import { renderLordSpaceBattlesHtml, renderLordGroundWarfareHtml } from '../../ground_wild_ui.js';
import { renderLordVanguardStudioHtml } from '../../vanguard_wargear_ui.js';
export const warTabs = [
  ['fleet', '皇家舰队'],
  ['refit', '单舰改装'],
  ['army', '陆军与跳帮'],
  ['procurement', '军购展厅'],
];
const modes = [
  ['combat_standby', '战备待命'],
  ['port_lease_and_drill', '租舱与军训'],
  ['armed_merchant_charter', '武装商运'],
  ['deep_space_science', '深空巡天'],
  ['orbital_mobile_factory', '移动工厂'],
  ['royal_circuit_inspection', '皇家巡狩'],
  ['orbital_mothball', '轨道封存'],
];
// Display only plans released by the room for this particular hull.
const objectives = {
  capture_hull: ['夺舰强占'],
  destroy_ship: ['装药毁舰'],
  delay_pinning: ['牵制锁船'],
  sabotage_sample: ['活体采样', 'visceral_sample'],
  sabotage_engine: ['切断动力', 'engine_room'],
  sabotage_energy: ['切断电网', 'energy_pool'],
  sabotage_magazine: ['破坏弹药库', 'ordnance_magazine'],
  sabotage_bridge: ['瘫痪舰桥', 'citadel_bridge'],
};
function campaign(b, owner) {
  const target = { campaign_id: b.campaign_id, target_ship_id: b.target_ship_id };
  const defender = b.defender_polity === owner;
  const plans =
    b.attacker_polity !== owner
      ? ''
      : (b.allowed_plans || [])
          .filter((plan) => Object.hasOwn(objectives, plan))
          .map((plan) => {
            const [name, part] = objectives[plan];
            const cmd = {
              type: 'set_boarding_mission_plan',
              ...target,
              mission_plan: part ? { plan: 'sabotage_special', target: part } : { plan },
            };
            return plan === 'destroy_ship' ? fold(name, button('确认装药', cmd)) : button(name, cmd);
          })
          .join('');
  const emergency = (action, label) =>
    button(label, { type: 'trigger_boarding_emergency', ...target, action, deck_z: null });
  return `<article data-morph-key="${esc(b.campaign_id)}">
    <h3>${esc(b.target_ship_name)} · ${esc(b.mission_plan_label_zh)}</h3>
    <p>攻 ${b.active_attacker_marines} / 守 ${b.active_defender_marines} · 情报覆盖 ${b.intel_coverage_pct}%</p>
    <div class="line">${plans}
    ${defender && b.can_vent ? emergency('vent_frontline', '前线抽真空') : ''}
    ${defender && b.can_seal_core ? emergency('seal_core', '封闭核心') : ''}
    ${defender && b.can_scuttle ? fold('自毁装药', emergency('scuttle_charge', '确认启动自毁')) : ''}</div>
    ${(b.available_reinforcement_fleets || []).map((f) => `<p>${esc(f.fleet_name)} · 可调 ${f.available_heads} 人 · 每日运力 ${f.shuttle_cap_per_day} · 预计拦截损失 ${f.est_pd_loss_pct}%</p>`).join('')}
    </article>`;
}
function procurement(v) {
  return `<h2>军购招标</h2><form data-tutorial-target="charter_and_rfq" data-submit="publish_rfq" data-form-id="tender" class="line">
 <label>标书名称<input name="title" required></label>
 <label>船型<select name="hull_class">${choices([
   ['corvette', '护卫舰'],
   ['destroyer', '驱逐舰'],
   ['cruiser', '巡洋舰'],
   ['battleship', '战列舰'],
   ['freighter', '货船'],
   ['mining', '采矿船'],
   ['survey', '勘探船'],
   ['colony', '殖民船'],
 ])}</select></label>
 ${number('数量', 'quantity', 1, 1)}${number('最低装甲 · 千分值', 'min_armor_milli', 0)}${number('最低火力 · 千分值', 'min_firepower_milli', 0)}
 ${number('最低航程 · 千分值', 'min_delta_v_milli', 0)}${number('编制上限', 'max_crew_nominal', '', 0, '', { required: false, placeholder: '不限' })}
 ${number('单舰限价 / Cr', 'price_cap_per_ship', '', 1, '', { placeholder: '每艘最高预算，如 1500' })}${number('截止日（今日 ' + v.day + '）', 'deadline_day', v.day + 360, v.day + 1)}
 <button>发布招标</button></form>${tenders(v)}<h2>原型与改装路演</h2>${pitchBook(v) || '<p>尚无路演。</p>'}
 ${fold('蓝图库', v.corp.blueprints.map((b) => `<p>${esc(b.name)} · 额定舰员 ${b.crew_nominal} · 装甲 ${b.armor_milli} · 火力 ${b.firepower_milli} · 可靠性 ${b.reliability_bp} bp</p>`).join(''))}`;
}
export function warroom(v, sub) {
  const m = v.military,
    peace = m.peacetime_ops,
    id = v.seat.polity_id;
  const fleets = m.fleets.filter((f) => f.owner_polity === id);
  const owned = v.galaxy.systems.flatMap((s) => s.planets).filter((p) => p.owner_polity === id);
  if (sub === 'procurement') return procurement(v);
  if (sub === 'army')
    return `<h2>海军征募与复员</h2>
    ${m.pop_pools
      .map(
        (p) => `<article data-morph-key="${esc(p.planet_id)}">
      <b>${esc(owned.find((x) => x.id === p.planet_id)?.name || p.planet_id)}</b> · 在训 ${p.training_persons} · 预备役 ${p.naval_reserve_persons}
      ${[
        ['draft_and_train_crew', '征召'],
        ['demobilize_crew', '复员'],
      ]
        .map(
          ([
            cmd,
            label,
          ]) => `<form class="line" ${cmd === 'draft_and_train_crew' ? 'data-tutorial-target="warroom_sortie"' : ''} data-submit="${cmd}" data-form-id="${cmd}-${esc(p.planet_id)}">
        <input type="hidden" name="planet_id" value="${esc(p.planet_id)}">${number(label + '人数', 'persons', '', 1)}<button>${label}</button></form>`,
        )
        .join('')}
      ${(p.demob_queue || [])
        .map(
          (j) => `<p>复员 ${j.persons} 人 · 剩 ${j.days_left} 日
        ${button('召回预备役', { type: 'cancel_demobilization', planet_id: p.planet_id, cohort_id: j.id })}</p>`,
        )
        .join('')}
      ${p.training_queue
        .map(
          (t) => `<p>${esc(t.label_zh)} · ${t.persons} 人 ${t.completed_days}/${t.total_days} 日
        ${button('取消训练', { type: 'cancel_ground_training', planet_id: p.planet_id, job_id: t.id })}</p>`,
        )
        .join('')}</article>`,
      )
      .join('')}
    <h2>跳帮战区</h2>${
      m.boarding_targets
        .map(
          (t) => `<p>${esc(t.target_ship_name)} · ${esc(t.breach_reason_zh)}
 ${button('派遣 ' + t.attacker_fleet_name, { type: 'launch_marine_boarding_assault', attacker_fleet_id: t.attacker_fleet_id, target_ship_id: t.target_ship_id })}</p>`,
        )
        .join('') || '<p>当前没有可突入目标。</p>'
    }
 ${m.active_boardings.map((b) => campaign(b, id)).join('')}
 ${renderLordGroundWarfareHtml(v, fleets, m.ships, new Set())}
 ${renderLordVanguardStudioHtml({ ...v, my_polity: v.polities.find((p) => p.id === id) }, fleets, m.ships, new Set(), owned)}`;
  return `<h2>皇家舰队 ${why({ kind: 'metric', id: 'fleet' }, '舰队与兵员')}</h2>
 ${renderLordSpaceBattlesHtml(v)}${button('整合战斗编队', { type: 'consolidate_strike_fleets' })}
 ${fleets
   .map(
     (f) => `<article><h3>${esc(f.name)} · ${esc(f.screen_status_zh)}</h3>
 <form data-submit="set_fleet_doctrine" class="line"><input type="hidden" name="fleet_id" value="${esc(f.id)}">
 <select name="doctrine">${choices(
   [
     ['battle_line', '战列'],
     ['raider_screen', '突袭'],
     ['patrol_escort', '巡护'],
   ],
   f.doctrine,
 )}</select>
 ${number('撤退耐久 / bp', 'retreat_threshold_bp', f.retreat_threshold_bp, 1000, 8000)}<button>调整条令</button></form>
 ${fireControl(f.id, f.target_region_doctrine)}
 <form class="line" data-submit="move_fleet"><input type="hidden" name="fleet_id" value="${esc(f.id)}"><select name="destination">${choices(
   v.galaxy.systems.map((s) => [s.id, s.name]),
   f.system_id,
 )}</select><button>调遣舰队</button>余 ${f.travel_days_left} 日</form>
 ${m.ships
   .filter((sh) => f.ship_ids.includes(sh.id))
   .map(
     (
       sh,
     ) => `<form class="line" data-submit="assign_ship_crew"><button type="button" data-refit="${esc(sh.id)}">${esc(sh.name)} →</button>
 <input type="hidden" name="ship_id" value="${esc(sh.id)}">${number('舰员', 'crew_count', sh.crew_assigned)}<button>配员</button> 额定 ${sh.crew_nominal}</form>`,
   )
   .join('')}</article>`,
   )
   .join('')}
 <h2>和平期运营</h2><div class="pair">${peace.presets.map((p) => `<article>${button(p.title_zh, { type: 'apply_fleet_peacetime_preset', preset_id: p.preset_id })}<p>${esc(p.reason_zh)} · 月收益估计 ${p.estimated_monthly_benefit} Cr · 动员最长 ${p.max_mobilization_days} 日</p></article>`).join('')}</div>
 ${peace.ships
   .map(
     (
       sh,
     ) => `<form class="line" data-submit="set_ship_peacetime_mode">${esc(sh.ship_name)}<input type="hidden" name="ship_id" value="${esc(sh.ship_id)}">
 <select name="mode">${choices(modes, sh.mode)}</select><button>调整运营</button> 余 ${sh.conversion_days_left} 日</form>`,
   )
   .join('')}
 ${fold(
   '随舰城市',
   m.ships
     .filter((sh) => sh.owner_polity === id)
     .map(city)
     .join(''),
 )}`;
}
