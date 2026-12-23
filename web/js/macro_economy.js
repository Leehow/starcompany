/**
 * StarCompany Consumption-Side & Monetary/Fiscal System UI Controller
 * - Currency (`trade`) vs Physical Resource (`energy`) separation & 2A Semi-Open Monetary Monitor
 * - Cross-Sector Trade Gate Bidirectional Relief Valve (<0.70x floor / >1.65x ceiling)
 * - 6 Independent Empire/Polity Fiscal Treasuries (3–12m reserve, capped war bonds, crowding-out)
 * - Five-Layer End-Consumer Dashboard (Pop, Defense, 1A Commercial Fleet Lifecycle, Megaprojects, System Buy Orders)
 * - Pure-Rust Daily DemandLedger progress readout & direct 1-click System Buy Order fulfillment
 */

const CONSUMER_LAYER_META = {
  planetary_pop: { icon: '🌍', label: '星球人口基建', cls: '' },
  defense_upkeep: { icon: '⚔️', label: '帝国军工国防', cls: 'danger' },
  commercial_maint: { icon: '🚢', label: '商船维修换新', cls: 'amber' },
  megaproject: { icon: '🏗️', label: '星区重大工程', cls: 'emerald' },
};

const MP_KIND_META = {
  orbital_defense: { icon: '🛡️', label: '轨道防线' },
  mining_port: { icon: '⛏️', label: '巨型矿港' },
  stargate: { icon: '🌀', label: '星门中继' },
  colony: { icon: '🌐', label: '殖民穹顶' },
};

const GATE_STATUS_META = {
  silent: { label: '🟢 区间静默（0.70x~1.65x 市场自由出清）', cls: 'emerald' },
  floor_support: { label: '🔵 托底收购介入（价格跌破 0.70x）', cls: 'amber' },
  ceiling_release: { label: '🟠 限量应急投放（价格涨破 1.65x）', cls: 'danger' },
  dual_active: { label: '⚡ 双向泄压阀同时介入', cls: 'amber' },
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

function fmt1(v) {
  if (v == null || Number.isNaN(Number(v))) return '0.0';
  return Number(v).toFixed(1);
}

export function createMacroEconomyController({ getRules, getState, doAct, runBusy, focusMapSystem }) {
  function sysName(rules, sysId) {
    return rules?.systems?.find((s) => s.id === sysId)?.name || sysId;
  }

  function matName(rules, id) {
    return (
      rules?.resources?.find((r) => r.id === id)?.name ||
      rules?.manufacturing?.industrial_goods?.find((g) => g.id === id)?.name ||
      id
    );
  }

  function render() {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    const sc = state.ship_company || {};
    const me = sc.macro_economy;
    if (!me) return;

    const activePack = rules.world_packs?.find((w) => w.id === sc.world_pack_id);
    const prof = activePack?.consumption_profile || {
      civilian_share: 0.7,
      military_share: 0.3,
      route_piracy_threat: 0.25,
      trade_gate_floor_mult: 0.7,
      trade_gate_ceil_mult: 1.65,
      trade_gate_capacity_mult: 1.0,
    };

    // 1. Header KPI Strip
    const kpiHost = document.getElementById('macroKpiStrip');
    if (kpiHost) {
      kpiHost.replaceChildren();
      const mon = me.monetary || {};
      const tg = me.trade_gate || {};
      const totC = (me.contracts_physical_total || 0) + (me.contracts_event_total || 0);
      const physPct = totC > 0 ? ((me.contracts_physical_total / totC) * 100).toFixed(1) : '80.0';
      const energyPrice = sc.market_prices?.energy ?? 2.0;

      const kpis = [
        [
          '货币 vs 能源分离',
          `信用结算 · 能量 ${fmt2(energyPrice)}/u`,
          '贸易信用 (trade) 为唯一结算币；能量 (energy) 为可交易工业资源',
        ],
        [
          '2A 半开放货币稳态',
          `${mon.monetary_health || '稳态均衡'} (${mon.net_monetary_delta >= 0 ? '+' : ''}${fmt2(mon.net_monetary_delta)}/月)`,
          `星区总流动性 ${fmt2(mon.total_sector_liquidity)} · 6 国金库 ${fmt2(mon.total_polity_treasuries)}`,
        ],
        [
          '3A 物理溯源订单比',
          `${physPct}% 物理缺口`,
          `物理溯源 ${me.contracts_physical_total || 0} 单 · 突发/特单 ${me.contracts_event_total || 0} 单（目标 75~85%）`,
        ],
        [
          '跨星区贸易门泄压阀',
          `${tg.last_status === 'silent' ? '静默待命' : '已介入稳价'} (${fmt2(tg.floor_mult || 0.7)}x~${fmt2(tg.ceil_mult || 1.65)}x)`,
          `累计托底 ${tg.total_floor_interventions || 0} 次 · 应急投放 ${tg.total_ceil_interventions || 0} 次 · 吞吐 ${Math.round((tg.capacity_mult || 1) * 100)}%`,
        ],
      ];
      for (const [lbl, val, sub] of kpis) {
        const box = el('div', null, 'metric-box');
        box.append(el('small', lbl), el('strong', val), el('small', sub));
        kpiHost.append(box);
      }
    }

    // 2. Monetary Flows (2A) + Trade Gate Panel
    const monHost = document.getElementById('macroMonetaryHost');
    if (monHost) {
      monHost.replaceChildren();
      const mon = me.monetary || {};
      const mintedTot = (mon.minted_tax_base || 0) + (mon.minted_war_bonds || 0) + (mon.minted_gate_exports || 0);
      const sunkTot = (mon.sunk_upkeep_consumption || 0) + (mon.sunk_bond_service || 0) + (mon.sunk_gate_imports || 0);

      const cols = el('div', null, 'grid-2');
      const mintBox = el('div', null, 'macro-flow-box is-mint');
      mintBox.append(
        el('strong', `📈 贸易信用造币注入（+${fmt2(mintedTot)}/月）`),
        el('small', `• 帝国税基造币：+${fmt2(mon.minted_tax_base)}`),
        el('small', `• 封顶战争债券发行：+${fmt2(mon.minted_war_bonds)}`),
        el('small', `• 贸易门托底收购注入：+${fmt2(mon.minted_gate_exports)}`)
      );
      const sinkBox = el('div', null, 'macro-flow-box is-sink');
      sinkBox.append(
        el('strong', `📉 贸易信用消费回笼（-${fmt2(sunkTot)}/月）`),
        el('small', `• 人口基建/舰队维护/维修回笼：-${fmt2(mon.sunk_upkeep_consumption)}`),
        el('small', `• 战争债券付息与偿还：-${fmt2(mon.sunk_bond_service)}`),
        el('small', `• 贸易门应急进口回笼：-${fmt2(mon.sunk_gate_imports)}`)
      );
      cols.append(mintBox, sinkBox);
      monHost.append(cols);

      const tg = me.trade_gate || {};
      const gMeta = GATE_STATUS_META[tg.last_status] || GATE_STATUS_META.silent;
      const gateBox = el('div', null, 'macro-gate-box');
      const gateHead = el('div', null, 'row');
      gateHead.append(
        el('strong', `🚪 跨星区贸易门双向泄压阀（当前世界包：民用 ${Math.round(prof.civilian_share * 100)}% / 军用 ${Math.round(prof.military_share * 100)}%）`),
        el('span', gMeta.label, `badge ${gMeta.cls}`)
      );
      gateBox.append(
        gateHead,
        el(
          'small',
          `规则：价格跌破 ${fmt2(tg.floor_mult || 0.7)}x 启动托底收购（注入信用）；涨破 ${fmt2(tg.ceil_mult || 1.65)}x 限量应急投放（回笼信用）；中间区间完全静默不干预。当前吞吐系数 ${Math.round((tg.capacity_mult || 1) * 100)}%。`
        )
      );
      if (tg.recent_logs?.length) {
        for (const lg of [...tg.recent_logs].reverse().slice(0, 4)) {
          gateBox.append(
            el(
              'small',
              `• ${lg.date} · ${lg.action === 'floor_buy' ? '托底收购' : '应急投放'} ${lg.material_name} ×${fmt1(lg.volume)}（价位 ${fmt2(lg.price_ratio)}x，信用流 ${lg.trade_flow >= 0 ? '+' : ''}${fmt2(lg.trade_flow)}）`
            )
          );
        }
      }
      monHost.append(gateBox);
    }

    // 3. Visual Empire Fiscal Pulse Cards (surface visual-first layer) + Detailed Table (collapsed layer)
    const polVisual = document.getElementById('macroPolitiesVisual');
    if (polVisual) {
      polVisual.replaceChildren();
      for (const p of me.polities || []) {
        const resPct = Math.min(100, Math.round((Number(p.reserve_months || 0) / 12) * 100));
        const crowdPct = Math.min(100, Math.round(Number(p.crowding_out_pct || 0)));
        const fleetPct = Math.min(100, Math.round((Number(p.active_warships || 0) / Math.max(1, Number(p.target_warships || 1))) * 100));
        const resStatus = p.reserve_months < 3.5 ? 'danger' : p.reserve_months > 11 ? 'amber' : 'emerald';

        const card = el('div', null, 'polity-pulse-card');
        const head = el('div', null, 'row');
        const nameBtn = el('button', `${p.polity_name} ↗`, 'eco-map-jump');
        nameBtn.type = 'button';
        nameBtn.title = `在星图定位 ${p.polity_name}`;
        nameBtn.onclick = () => focusMapSystem?.(p.capital_system);
        head.append(nameBtn, el('span', `购买力 ${fmt2(p.purchasing_power_mult)}x`, 'badge'));

        const treasuryLine = el('div', null, 'polity-pulse-nums');
        treasuryLine.append(
          el('strong', `${fmt1(p.treasury)} 信用`),
          el('small', `税 +${fmt1(p.monthly_tax_revenue)} / 支 -${fmt1(p.monthly_civil_spend + p.monthly_military_spend)}`)
        );

        const mkBar = (label, valTxt, pct, cls = '') => {
          const w = el('div', null, 'mini-meter');
          const r = el('div', null, 'mini-meter-row');
          r.append(el('small', label), el('small', valTxt, cls === 'is-danger' ? 'neg' : cls === 'is-ok' ? 'pos' : ''));
          const tr = el('div', null, 'mini-meter-track');
          const fl = el('div', null, `mini-meter-fill ${cls}`);
          fl.style.width = `${Math.max(4, pct)}%`;
          tr.append(fl);
          w.append(r, tr);
          return w;
        };

        card.append(
          head,
          treasuryLine,
          mkBar('财政储备', `${fmt1(p.reserve_months)} 月`, resPct, resStatus === 'danger' ? 'is-danger' : 'is-ok'),
          mkBar('战时挤出', `${fmt1(p.crowding_out_pct)}%`, crowdPct, crowdPct > 45 ? 'is-danger' : crowdPct > 25 ? 'is-warn' : ''),
          mkBar('舰队编制', `${p.active_warships}/${p.target_warships} 艘`, fleetPct, fleetPct < 75 ? 'is-warn' : 'is-ok')
        );
        polVisual.append(card);
      }
    }

    const polBody = document.getElementById('macroPolitiesBody');
    if (polBody) {
      polBody.replaceChildren();
      for (const p of me.polities || []) {
        const tr = polBody.insertRow();
        const nameCell = tr.insertCell();
        const nameBtn = el('button', `${p.polity_name} 🌌`, 'eco-map-jump');
        nameBtn.type = 'button';
        nameBtn.title = `定位 ${p.polity_name} 首都星系`;
        nameBtn.onclick = () => focusMapSystem?.(p.capital_system);
        nameCell.append(nameBtn);

        tr.insertCell().textContent = `${fmt2(p.treasury)}`;
        tr.insertCell().textContent = `+${fmt1(p.monthly_tax_revenue)} / -${fmt1(p.monthly_civil_spend + p.monthly_military_spend)}`;

        const resCell = tr.insertCell();
        const resCls = p.reserve_months < 3.5 ? 'badge danger' : p.reserve_months > 11 ? 'badge amber' : 'badge emerald';
        resCell.append(el('span', `${fmt1(p.reserve_months)} 月`, resCls));

        tr.insertCell().textContent = `${fmt1(p.war_bonds_issued)} / ${fmt1(p.war_bond_cap)}`;
        tr.insertCell().textContent = `${fmt2(p.purchasing_power_mult)}x`;
        tr.insertCell().textContent = `${fmt1(p.crowding_out_pct)}%`;
        tr.insertCell().textContent = `${p.active_warships} / ${p.target_warships} 艘${p.monthly_attrition_losses ? ` (-${p.monthly_attrition_losses})` : ''}`;
      }
    }

    // 4. Five-Layer End-Consumer Baseline + Daily DemandLedger
    const layersHost = document.getElementById('macroLayersHost');
    if (layersHost) {
      layersHost.replaceChildren();
      const c = me.consumption || {};
      const dl = me.demand_ledger || {};
      const pillList = (obj) =>
        Object.entries(obj || {})
          .map(([k, v]) => `${matName(rules, k)} ${fmt1(v)}`)
          .join(' · ') || '—';

      const rows = [
        [
          'Layer 1 · 星球人口与基建（稳态底盘）',
          `覆盖星区人口 ${(c.total_sector_pop || 0).toLocaleString()} · L0 月耗：${pillList(c.monthly_l0_draw)} · L1 月耗：${pillList(c.monthly_l1_draw)} · L2 替换件：裂变堆×2 / 散热翼×3`,
        ],
        [
          'Layer 2 · 帝国军工与国防（周期引擎）',
          `月度维护消耗：${pillList(c.monthly_defense_draw)} · 累计战损补编 ${me.total_warships_lost || 0} 艘`,
        ],
        [
          'Layer 3 · 商业船队与资本品（1A 飞轮）',
          `在役商船 ${(me.commercial_fleets || []).length} 艘 · 累计因老化/低可靠拆船换新 ${me.total_commercial_scrapped || 0} 艘 · 月耗维修件 ~${c.monthly_commercial_parts_draw || 0} 套`,
        ],
        [
          'Layer 4 · 星区重大工程（12–36 月）',
          `在建 ${(me.megaprojects || []).length} 项 · 累计竣工 ${me.total_megaprojects_completed || 0} 项 · 月度工程料耗：${pillList(c.monthly_megaproject_draw)}`,
        ],
        [
          'Daily DemandLedger · 纯 Rust 日级账本',
          `本月已记录 ${dl.days_accumulated || 0}/30 天 · 累计商船里程 ${fmt1(dl.daily_commercial_mileage_ly || 0)} ly · 累计部件磨损 ${fmt2(dl.daily_fleet_wear_parts || 0)} · 边境摩擦磨损 ${fmt2(dl.daily_naval_skirmish_wear || 0)}`,
        ],
      ];
      for (const [title, desc] of rows) {
        const box = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        info.append(el('strong', title), el('small', desc));
        box.append(info);
        layersHost.append(box);
      }
    }

    // 5. Traceable Star System Buy Orders (Player 1-click direct supply!)
    const sboHost = document.getElementById('macroSystemBuyOrdersHost');
    if (sboHost) {
      sboHost.replaceChildren();
      const orders = me.system_buy_orders || [];
      if (!orders.length) {
        sboHost.append(el('small', '本月星系直供采购单已全部交割完毕，下月 1 日将根据 DemandLedger 自动生成新缺口买单。'));
      } else {
        for (const o of orders) {
          const lm = CONSUMER_LAYER_META[o.consumer_layer] || CONSUMER_LAYER_META.planetary_pop;
          const totalPay = (Number(o.unit_price) * Number(o.quantity)).toFixed(2);
          const have =
            o.item_kind === 'layer0'
              ? Number(state.resources?.[o.item_id] || 0)
              : Number(sc.industrial_goods?.[o.item_id] || 0);
          const canFulfill = have + 0.001 >= o.quantity;

          const row = el('div', null, 'item-row');
          const info = el('div', null, 'item-info');
          const topLine = el('div', null, 'controls');
          topLine.append(
            el('strong', `${lm.icon} ${o.item_label} ×${o.quantity}`),
            el('span', lm.label, `badge ${lm.cls}`)
          );
          const sysBtn = el('button', `🌌 ${o.system_name}`, 'eco-map-jump');
          sysBtn.type = 'button';
          sysBtn.onclick = () => focusMapSystem?.(o.system_id);
          topLine.append(sysBtn);

          info.append(
            topLine,
            el('small', `采购方：${o.polity_name} · 单价 ${fmt2(o.unit_price)} 信用（现有库存 ${fmt1(have)}）`),
            el('small', o.reason)
          );

          const btn = el('button', canFulfill ? `🚚 直供 (+${totalPay})` : `库存不足 (${fmt1(have)}/${o.quantity})`, canFulfill ? 'primary' : '');
          btn.type = 'button';
          btn.disabled = !canFulfill;
          btn.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'fulfill_system_buy_order', order_id: o.id },
                `向 ${o.system_name} 直供 ${o.item_label} ×${o.quantity}`
              )
            );
          row.append(info, btn);
          sboHost.append(row);
        }
      }
    }

    // 6. Layer 3 Commercial Fleet Lifecycle List (Scheme 1A: Age + Reliability -> Maint vs Scrap Threshold)
    const fleetHost = document.getElementById('macroCommercialFleetsHost');
    if (fleetHost) {
      fleetHost.replaceChildren();
      const sorted = [...(me.commercial_fleets || [])].sort(
        (a, b) => b.monthly_maintenance_trade / b.scrap_threshold_trade - a.monthly_maintenance_trade / a.scrap_threshold_trade
      );
      for (const v of sorted.slice(0, 12)) {
        const ratio = Math.min(100, Math.round((v.monthly_maintenance_trade / Math.max(1, v.scrap_threshold_trade)) * 100));
        const aging = ratio >= 80;
        const box = el('div', null, `macro-vessel-row${aging ? ' is-aging' : ''}`);
        const top = el('div', null, 'row');
        const left = el('div');
        left.append(
          el('strong', `${v.role === 'mining' ? '⛏️' : '📦'} ${v.name}${v.built_by_player ? ' ★我厂交付' : ''}`),
          el(
            'small',
            ` · ${v.owner_name} · ${sysName(rules, v.origin_system)}→${sysName(rules, v.dest_system)} (${v.route_hops}跳)`
          )
        );
        top.append(
          left,
          el(
            'span',
            aging ? `⚠ 维修 ${fmt1(v.monthly_maintenance_trade)}/${fmt1(v.scrap_threshold_trade)} (临近拆船)` : `维修 ${fmt1(v.monthly_maintenance_trade)}/${fmt1(v.scrap_threshold_trade)}`,
            aging ? 'badge danger' : 'badge'
          )
        );
        const sub = el(
          'small',
          `船龄 ${v.age_months} 月 · 里程 ${fmt1(v.mileage_ly)} ly · 工艺可靠度 ${fmt1(v.reliability)}%`
        );
        const bar = el('div', null, 'progress-track');
        bar.style.marginTop = '5px';
        const fill = el('div', null, `progress-fill${aging ? ' is-danger' : ''}`);
        fill.style.width = `${Math.max(5, ratio)}%`;
        bar.append(fill);
        box.append(top, sub, bar);
        fleetHost.append(box);
      }
    }

    // 7. Layer 4 Sector Megaprojects (12–36 months)
    const mpHost = document.getElementById('macroMegaprojectsHost');
    if (mpHost) {
      mpHost.replaceChildren();
      for (const mp of me.megaprojects || []) {
        const km = MP_KIND_META[mp.kind] || { icon: '🏗️', label: mp.kind };
        const pct = Math.min(100, Math.round((mp.months_completed / Math.max(1, mp.duration_months)) * 100));
        const card = el('div', null, 'macro-mp-card');
        const top = el('div', null, 'row');
        top.append(el('strong', `${km.icon} ${mp.name}`), el('span', `${km.label} · ${pct}%`, 'badge amber'));
        const mid = el('div', null, 'row');
        mid.style.marginTop = '4px';
        mid.append(
          el('small', `主办：${mp.sponsor_name} · 进度 ${mp.months_completed}/${mp.duration_months} 月 · 预算 ${fmt1(mp.budget_spent)}/${fmt1(mp.budget_total)}`),
          (() => {
            const b = el('button', `🌌 ${sysName(rules, mp.system_id)}`, 'eco-map-jump');
            b.type = 'button';
            b.onclick = () => focusMapSystem?.(mp.system_id);
            return b;
          })()
        );
        const draws = Object.entries(mp.monthly_material_draw || {})
          .map(([k, v]) => `${matName(rules, k)} ${fmt1(v)}/月`)
          .join(' · ');
        const bar = el('div', null, 'progress-track');
        bar.style.marginTop = '6px';
        const fill = el('div', null, 'progress-fill');
        fill.style.width = `${Math.max(4, pct)}%`;
        bar.append(fill);
        card.append(top, mid, el('small', `月度材料拉动：${draws}`), bar);
        mpHost.append(card);
      }
    }
  }

  return { render };
}
