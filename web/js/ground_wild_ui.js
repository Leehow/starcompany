/**
 * StarCompany · Live Space Battle Theater + Multi-Branch Ground/Boarding Decision Board
 *              + 4 Original Deep-Space Wild Factions UI
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, combat, win-odds, adaptability, cost, or ecological math in JS.
 *     Every win probability, recommended branch, recommended target-region aim, theater
 *     classification, garrison summary, faction stock, and corruption readout is projected
 *     verbatim from Rust `SeatView.military` and `SeatView.wild_factions`.
 *   - Pure declarative HTML with stable `data-morph-key` attributes for zero-flicker `morphHtml`.
 *   - Strictly original StarCompany in-universe terminology ONLY.
 */

function escapeHtml(val) {
  return String(val ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function fmtInt(v) {
  return Math.round(num(v, 0)).toLocaleString('zh-CN');
}

function fmtPop(v) {
  const n = Math.round(num(v, 0));
  if (Math.abs(n) >= 100_000_000) return `${(n / 100_000_000).toFixed(2)}亿`;
  if (Math.abs(n) >= 10_000) return `${(n / 10_000).toFixed(1)}万`;
  return n.toLocaleString('zh-CN');
}

function fmtBpPct(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function fmtMultFromBp(bp) {
  return `${(num(bp, 10000) / 10000).toFixed(2)}×`;
}

const TRAINING_RIGOR_OPTIONS = [
  ['standard', '常规编练（1.00× 战力 / 1.00× 周期）'],
  ['hardened', '严苛实弹（1.15× 战力 / 1.35× 周期经费）'],
  ['crucible', '熔炉淬炼（1.30× 战力 / 1.75× 周期经费）'],
];

const ENV_KIT_OPTIONS = [
  ['balanced', '均衡环境套件（全战区 1.00×）'],
  ['zero_g_boarding', '零重力跳帮套件（舰内狭廊 1.20×）'],
  ['cryo_thermal', '极寒/熔岩恒温套件（极端气候 1.22×）'],
  ['subterranean_siege', '坑道攻坚套件（地底/都市 1.18×）'],
];

const PALADIN_LINEAGE_OPTIONS = [
  ['boarding_vanguard', '禁卫谱系：接舷破袭先驱（舰内 1.22×）'],
  ['relic_slayer', '禁卫谱系：异域猎杀者（对野生阵营 1.20×）'],
  ['iron_bastion', '禁卫谱系：铁壁守望者（防守 1.22×）'],
];

/**
 * Live Space Battle Theater & Spear-vs-Shield Automated Aim Command Deck (zero JS math!).
 */
export function renderLordSpaceBattlesHtml(view, openFoldKeys = new Set()) {
  const battles = Array.isArray(view?.military?.active_battles) ? view.military.active_battles : [];
  const reports = Array.isArray(view?.military?.recent_reports) ? view.military.recent_reports : [];
  if (battles.length === 0 && reports.length === 0) return '';

  return `
    <div class="v2-card" data-morph-key="lord-space-battle-theater" style="border-color:${battles.length > 0 ? 'rgba(248,113,113,0.62)' : 'rgba(56,189,248,0.38)'};margin-bottom:10px">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong class="v2-serif" style="font-size:15.5px;color:${battles.length > 0 ? '#fecaca' : '#bae6fd'}">
            ${battles.length > 0 ? `🔥 实时星海会战与部位狙击决策台（${battles.length} 处激战）` : '📡 星海战况遥测与近期战报归档'}
          </strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            参谋部自动汇总双方舰数、耐久、火力、残骸矛/盾倍率，并针对敌阵结构直接给出「一键推荐部位狙击」——你只需拍板，无需手算。
          </div>
        </div>
        <div class="v2-row" style="gap:6px">
          ${battles.length > 0 ? `<span class="v2-pill v2-wax-seal v2-mono">交火中 ×${battles.length}</span>` : '<span class="v2-pill v2-pill-good">当前无活跃会战</span>'}
          <span class="v2-pill v2-pill-cyan v2-mono">近期战报 ${reports.length} 份</span>
        </div>
      </div>

      ${battles.length > 0 ? `
        <div class="v2-col" data-morph-key="space-active-battles-list" style="gap:9px;margin-bottom:10px">
          ${battles.map((b) => {
            const attHp = Math.max(0, Math.min(100, num(b.attacker_hp_pct, 100)));
            const defHp = Math.max(0, Math.min(100, num(b.defender_hp_pct, 100)));
            const fleetIds = Array.isArray(b.viewer_fleet_ids) ? b.viewer_fleet_ids : [];
            return `
              <div class="v2-stage-glass" data-morph-key="battle-card-${escapeHtml(b.id)}" style="padding:10px 12px;border:1px solid rgba(248,113,113,0.48)">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:7px">
                  <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                    <strong style="font-size:14px;color:#fef2f2">⚔ ${escapeHtml(b.system_name || b.system_id)} 星系会战</strong>
                    <span class="v2-pill v2-pill-danger v2-mono">第 ${num(b.rounds)} 回合</span>
                    ${b.viewer_is_involved ? '<span class="v2-pill v2-pill-gold">⚜ 本国主力参战</span>' : '<span class="v2-pill">第三方情报</span>'}
                  </div>
                  <span class="v2-mono" style="font-size:11.5px;color:#ddd6fe">${escapeHtml(b.intel_mult_summary_zh || '')}</span>
                </div>

                <div class="v2-grid-2" style="gap:10px;margin-bottom:8px">
                  <div style="padding:7px 9px;border-radius:7px;background:rgba(127,29,29,0.22);border:1px solid rgba(248,113,113,0.35)">
                    <div class="v2-between" style="font-size:12px">
                      <strong style="color:#fca5a5">攻方 · ${escapeHtml(b.attacker_name || b.attacker_polity)}</strong>
                      <span class="v2-mono"><b>${num(b.attacker_ship_count)}</b> 舰 · 战损 ${num(b.attacker_losses)}</span>
                    </div>
                    <div class="v2-bar" style="margin:5px 0"><div class="v2-bar-fill" style="width:${attHp}%;background:#f87171"></div></div>
                    <div class="v2-between v2-mono v2-muted" style="font-size:11px">
                      <span>舰队剩余耐久 ${attHp}%</span>
                      <span>总火力 ${fmtInt(b.attacker_firepower_k)}k</span>
                    </div>
                  </div>
                  <div style="padding:7px 9px;border-radius:7px;background:rgba(14,116,144,0.22);border:1px solid rgba(56,189,248,0.35)">
                    <div class="v2-between" style="font-size:12px">
                      <strong style="color:#7dd3fc">守方 · ${escapeHtml(b.defender_name || b.defender_polity)}</strong>
                      <span class="v2-mono"><b>${num(b.defender_ship_count)}</b> 舰 · 战损 ${num(b.defender_losses)}</span>
                    </div>
                    <div class="v2-bar" style="margin:5px 0"><div class="v2-bar-fill" style="width:${defHp}%;background:#38bdf8"></div></div>
                    <div class="v2-between v2-mono v2-muted" style="font-size:11px">
                      <span>舰队剩余耐久 ${defHp}%</span>
                      <span>总火力 ${fmtInt(b.defender_firepower_k)}k</span>
                    </div>
                  </div>
                </div>

                ${b.recommended_aim_region ? `
                  <div class="v2-between" style="padding:7px 10px;border-radius:7px;background:rgba(15,23,42,0.72);border:1px solid rgba(250,204,21,0.38);flex-wrap:wrap;gap:8px">
                    <div style="font-size:11.5px;flex:1;min-width:220px">
                      <strong style="color:#fde68a">🎯 参谋部自动推荐狙击部位：${escapeHtml(b.recommended_aim_label_zh)}</strong>
                      <div class="v2-muted" style="font-size:11px;margin-top:2px">${escapeHtml(b.recommended_aim_reason_zh)}</div>
                    </div>
                    ${fleetIds.length > 0 ? `
                      <button
                        type="button"
                        class="v2-btn v2-btn-sm v2-btn-amber"
                        data-battle-apply-aim="${escapeHtml(b.recommended_aim_region)}"
                        data-battle-fleets="${escapeHtml(fleetIds.join(','))}"
                      >
                        ⚡ 一键下令全战群切换狙击 (${fleetIds.length}支舰队)
                      </button>
                    ` : ''}
                  </div>
                ` : ''}
              </div>
            `;
          }).join('')}
        </div>
      ` : ''}

      ${reports.length > 0 ? `
        <details class="v2-fold" data-fold-key="lord_recent_battle_reports" ${openFoldKeys.has('lord_recent_battle_reports') ? 'open' : ''}>
          <summary>
            <strong>📜 近期星海战报速览（最新 ${Math.min(8, reports.length)} 场）</strong>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body v2-col" style="gap:5px">
            ${reports.slice(-8).reverse().map((r) => `
              <div class="v2-between" data-morph-key="bat-rep-${escapeHtml(r.id)}" style="padding:6px 9px;border-radius:6px;background:rgba(0,0,0,0.28);font-size:11.5px;flex-wrap:wrap;gap:6px">
                <div>
                  <strong>${escapeHtml(r.system_name || r.system_id)}</strong>
                  <span class="v2-muted v2-mono">（第 ${num(r.day)} 日 · ${num(r.rounds)} 回合）</span>
                  <span style="margin-left:6px">${escapeHtml(r.summary || '')}</span>
                </div>
                <span class="v2-pill ${r.winner_polity ? 'v2-pill-cyan' : ''} v2-mono">
                  损舰 攻${num(r.attacker_ships_lost)} / 守${num(r.defender_ships_lost)}
                </span>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}
    </div>
  `;
}

export function renderLordGroundWarfareHtml(view, myFleets = [], myShips = [], openFoldKeys = new Set()) {
  const gw = view?.military?.ground_warfare;
  if (!gw || typeof gw !== 'object') return '';

  const doc = gw.doctrine || {};
  const catalog = Array.isArray(gw.catalog) ? gw.catalog : [];
  const garrisons = Array.isArray(gw.garrisons) ? gw.garrisons : [];
  const campaigns = Array.isArray(gw.active_campaigns) ? gw.active_campaigns : [];
  const previews = Array.isArray(gw.invasion_previews) ? gw.invasion_previews : [];
  const counterMatrix = Array.isArray(gw.counter_matrix) ? gw.counter_matrix : [];

  const capitalShips = (Array.isArray(myShips) ? myShips : []).filter(
    (s) => s && num(s.hp_milli, 0) > 0,
  );
  const firstPlanetId = garrisons[0]?.planet_id || '';

  return `
    <div class="v2-card" data-morph-key="lord-ground-warfare" style="border-color:rgba(245,158,11,0.48)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:10px">
        <div>
          <strong class="v2-serif" style="font-size:15.5px;color:#fde68a">🪖 帝国多兵种陆战与跳帮决策指挥台</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            参谋部自动识别每颗星球的 6 类战区与真空毒瘴门禁，为你算好「最优兵种推荐」和「登陆胜算推演」——无需手算战宽或倍率，一键拍板即可。
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-gold v2-mono">常备陆军 ${fmtInt(gw.total_standing_heads)} 人</span>
          <span class="v2-pill v2-pill-cyan v2-mono">在舰跳帮 ${fmtInt(gw.total_embarked_heads)} 人</span>
          <span class="v2-pill v2-pill-purple v2-mono">曜髓基因禁卫 ${fmtInt(gw.total_gene_paladins)} 人</span>
          <span class="v2-pill ${gw.paladin_supply_ok ? 'v2-pill-good' : 'v2-pill-danger'}">
            稳定剂：${gw.paladin_supply_ok ? '充足 100%' : '紧缺降效'}
          </span>
        </div>
      </div>

      <!-- Doctrine Selector -->
      <div class="v2-stage-glass v2-between" data-morph-key="ground-doctrine-bar" style="padding:8px 10px;margin-bottom:10px;flex-wrap:wrap;gap:8px">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
          <span style="font-size:12px;color:#f6e3b4">📜 陆战教范：</span>
          <select class="v2-select" data-ground-training-rigor style="font-size:12px;min-width:190px">
            ${TRAINING_RIGOR_OPTIONS.map(([val, label]) => `
              <option value="${escapeHtml(val)}" ${doc.training_rigor === val ? 'selected' : ''}>${escapeHtml(label)}</option>
            `).join('')}
          </select>
          <select class="v2-select" data-ground-env-kit style="font-size:12px;min-width:190px">
            ${ENV_KIT_OPTIONS.map(([val, label]) => `
              <option value="${escapeHtml(val)}" ${doc.env_kit === val ? 'selected' : ''}>${escapeHtml(label)}</option>
            `).join('')}
          </select>
          <select class="v2-select" data-ground-paladin-lineage style="font-size:12px;min-width:200px">
            ${PALADIN_LINEAGE_OPTIONS.map(([val, label]) => `
              <option value="${escapeHtml(val)}" ${doc.paladin_lineage === val ? 'selected' : ''}>${escapeHtml(label)}</option>
            `).join('')}
          </select>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-apply-ground-doctrine="1">应用教范</button>
        </div>
      </div>

      <!-- Active Planetary Surface Invasions -->
      ${campaigns.length > 0 ? `
        <div class="v2-col" data-morph-key="ground-active-campaigns" style="gap:7px;margin-bottom:10px">
          <strong style="font-size:12.5px;color:#fca5a5">🔥 进行中的地表登陆战役 (${campaigns.length})</strong>
          ${campaigns.map((c) => `
            <div class="v2-stage-glass" data-morph-key="ground-camp-${escapeHtml(c.campaign_id)}" style="padding:8px 10px;border:1px solid rgba(239,68,68,0.55)">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <div>
                  <strong>${escapeHtml(c.planet_name)}</strong>
                  <span class="v2-pill" style="margin-left:4px">${escapeHtml(c.theater_label_zh)}</span>
                  ${c.vacuum_toxic ? '<span class="v2-pill v2-pill-danger" style="margin-left:4px">☣ 真空/毒瘴</span>' : ''}
                </div>
                <span class="v2-mono" style="font-size:12px">
                  占领进度 <b class="v2-good">${num(c.occupation_progress_pct)}%</b> · 第 ${num(c.days_elapsed)} 日
                </span>
              </div>
              <div class="v2-bar" style="margin:5px 0"><div class="v2-bar-fill is-good" style="width:${Math.min(100, num(c.occupation_progress_pct))}%"></div></div>
              <div class="v2-muted v2-mono" style="font-size:11px">
                攻方 ${escapeHtml(c.attacker_polity)}（阵亡 ${fmtInt(c.attacker_casualties)}） vs 守方 ${escapeHtml(c.defender_polity)}（阵亡 ${fmtInt(c.defender_casualties)}）
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      <!-- Auto-Calculated Planetary Garrisons + One-Click Recommended Recruitment -->
      ${garrisons.length > 0 ? `
        <div class="v2-col" data-morph-key="ground-garrisons-list" style="gap:7px;margin-bottom:10px">
          <strong style="font-size:12.5px;color:#fde68a">🛡 本国行星驻防态势与战区一键最优配兵</strong>
          ${garrisons.slice(0, 6).map((g, idx) => {
            const readyCls = g.readiness_label_zh === '防务稳固'
              ? 'v2-pill-good'
              : g.readiness_label_zh === '兵力偏薄'
                ? 'v2-pill-warn'
                : 'v2-pill-danger';
            return `
              <div class="v2-stage-glass" data-morph-key="ground-gar-${escapeHtml(g.planet_id)}" style="padding:8px 10px">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                    <strong>${escapeHtml(g.planet_name)}</strong>
                    <span class="v2-pill">${escapeHtml(g.theater_label_zh)} · 战宽 W=${num(g.frontage_limit, 24)}</span>
                    ${g.vacuum_toxic ? '<span class="v2-pill v2-pill-danger">☣ 真空/毒瘴门禁</span>' : ''}
                    <span class="v2-pill v2-mono">工事 Lv.${num(g.fort_level)}</span>
                    <span class="v2-pill ${readyCls}">${escapeHtml(g.readiness_label_zh || '待编')}</span>
                  </div>
                  <div class="v2-mono" style="font-size:11.5px">
                    驻军 <b>${fmtInt(g.total_garrison_heads)}</b>（${escapeHtml(g.units_summary_zh || '无常备')}）· 训中 ${num(g.training_count)} · 预备役 ${fmtPop(g.free_reserve_persons)}
                  </div>
                </div>
                <div class="v2-between" style="margin-top:6px;padding-top:6px;border-top:1px solid rgba(148,163,184,0.16);flex-wrap:wrap;gap:6px">
                  <div style="font-size:11px;color:#cbd5e1;flex:1;min-width:220px">
                    <strong style="color:#6ee7b7">⚡ 系统推荐：${escapeHtml(g.recommended_unit_label_zh || '驻界步军')} (${fmtMultFromBp(g.recommended_adapt_bp || 10000)})</strong>
                    <span class="v2-muted"> — ${escapeHtml(g.recommended_reason_zh || '')}</span>
                  </div>
                  <div class="v2-row" style="gap:5px;flex-wrap:wrap">
                    ${g.recommended_unit_kind ? `
                      <button
                        type="button"
                        class="v2-btn v2-btn-sm v2-btn-primary"
                        data-quick-recruit-planet="${escapeHtml(g.planet_id)}"
                        data-quick-recruit-unit="${escapeHtml(g.recommended_unit_kind)}"
                      >
                        ⚡ 一键征募推荐兵种 (1k)
                      </button>
                    ` : ''}
                    ${idx === 0 ? `
                      <button
                        type="button"
                        class="v2-btn v2-btn-sm v2-btn-amber"
                        data-quick-recruit-planet="${escapeHtml(g.planet_id)}"
                        data-quick-recruit-unit="gene_paladin"
                        title="抽调 1k 预备役入炉淬炼 100 名曜髓基因禁卫，900 名淘汰者零损耗回流预备役"
                      >
                        👑 一键淬炼曜髓基因禁卫 (100精锐)
                      </button>
                    ` : ''}
                  </div>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      ` : '<div class="v2-empty" style="margin-bottom:8px">暂无已运营的帝国行星可编练陆军。</div>'}

      <!-- Auto-Calculated Invasion Target Win-Odds Decision Cards -->
      ${previews.length > 0 ? `
        <div class="v2-col" data-morph-key="ground-invasion-previews" style="gap:7px;margin-bottom:10px">
          <strong style="font-size:12.5px;color:#fca5a5">🎯 敌对目标与野生据点 · 登陆胜算自动推演 (${previews.length})</strong>
          <div class="v2-grid-2" style="gap:8px">
            ${previews.map((pv) => {
              const winPct = Math.round(num(pv.estimated_win_bp, 0) / 100);
              const winCls = winPct >= 65 ? 'v2-pill-good' : winPct >= 45 ? 'v2-pill-warn' : 'v2-pill-danger';
              return `
                <div class="v2-stage-glass" data-morph-key="inv-prev-${escapeHtml(pv.planet_id)}" style="padding:9px 11px;border:1px solid ${pv.can_launch_now ? 'rgba(248,113,113,0.65)' : 'rgba(148,163,184,0.28)'}">
                  <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                    <div>
                      <strong style="color:#fef2f2">${pv.is_wild_enclave ? '☄ ' : '🚩 '}${escapeHtml(pv.planet_name)}</strong>
                      <span class="v2-muted" style="font-size:11px"> (${escapeHtml(pv.defender_name)} · ${escapeHtml(pv.system_name)})</span>
                    </div>
                    <span class="v2-pill ${winCls} v2-mono">胜算 ${winPct}% · ${escapeHtml(pv.win_verdict_zh)}</span>
                  </div>
                  <div class="v2-row v2-mono" style="gap:5px;margin-top:5px;flex-wrap:wrap;font-size:10.5px">
                    <span class="v2-pill">${escapeHtml(pv.theater_label_zh)} · W=${num(pv.frontage_limit)}</span>
                    ${pv.vacuum_toxic ? '<span class="v2-pill v2-pill-danger">☣ 真空/毒瘴</span>' : ''}
                    <span class="v2-pill">工事 Lv.${num(pv.fort_level)}</span>
                    <span class="v2-pill">守军 ${fmtInt(pv.defender_heads)}</span>
                  </div>
                  <div class="v2-muted" style="font-size:11px;margin-top:4px">
                    守军编成：${escapeHtml(pv.defender_summary_zh)}
                  </div>
                  <div class="v2-muted" style="font-size:11px;margin-top:3px">
                    我方突击舰队：<b>${escapeHtml(pv.best_fleet_name)}</b>（${pv.fleet_in_orbit ? '已在轨' : '待抵轨'} · 载兵 ${fmtInt(pv.attacker_embarked_heads)}）
                  </div>
                  <div style="font-size:11px;color:#fde68a;margin-top:4px">
                    💡 反制建议（推荐 ${escapeHtml(pv.recommended_counter_label_zh)}）：${escapeHtml(pv.tactical_advice_zh)}
                  </div>
                  <div class="v2-row" style="gap:6px;margin-top:7px;flex-wrap:wrap">
                    ${pv.can_launch_now && pv.best_fleet_id ? `
                      <button
                        type="button"
                        class="v2-btn v2-btn-sm v2-btn-danger"
                        data-quick-launch-fleet="${escapeHtml(pv.best_fleet_id)}"
                        data-quick-launch-planet="${escapeHtml(pv.planet_id)}"
                      >
                        ⚔ 一键发起地表登陆战役
                      </button>
                    ` : ''}
                    ${firstPlanetId && pv.recommended_counter_branch ? `
                      <button
                        type="button"
                        class="v2-btn v2-btn-sm v2-btn-primary"
                        data-quick-recruit-planet="${escapeHtml(firstPlanetId)}"
                        data-quick-recruit-unit="${escapeHtml(pv.recommended_counter_branch)}"
                      >
                        ⚡ 在首都征募反制兵种（${escapeHtml(pv.recommended_counter_label_zh)}）
                      </button>
                    ` : ''}
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        </div>
      ` : ''}

      <!-- Quick Embarkation Bar -->
      ${firstPlanetId && capitalShips.length > 0 ? `
        <div class="v2-stage-glass" data-morph-key="ground-embark-bar" style="padding:8px 10px;margin-bottom:8px">
          <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
            <strong style="font-size:12px;color:#7dd3fc">🚀 陆军登舰编入跳帮突击舱：</strong>
            <select class="v2-select" data-embark-planet style="font-size:11.5px">
              ${garrisons.map((g) => `<option value="${escapeHtml(g.planet_id)}">${escapeHtml(g.planet_name)}（驻军 ${fmtInt(g.total_garrison_heads)}）</option>`).join('')}
            </select>
            <select class="v2-select" data-embark-ship style="font-size:11.5px">
              ${capitalShips.slice(0, 20).map((s) => `<option value="${escapeHtml(s.id)}">${escapeHtml(s.name || s.id)}</option>`).join('')}
            </select>
            <select class="v2-select" data-embark-unit style="font-size:11.5px">
              ${catalog.map((u) => `<option value="${escapeHtml(u.unit_kind)}">${escapeHtml(u.label_zh)}</option>`).join('')}
            </select>
            <select class="v2-select" data-embark-heads style="font-size:11.5px">
              <option value="100">100 人（基因禁卫整连）</option>
              <option value="1000" selected>1,000 人（标准突击团）</option>
            </select>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-embark-ground-submit="1">登舰编组</button>
          </div>
        </div>
      ` : ''}

      <!-- Collapsible Non-Transitive Counter Matrix + Full 7-Branch Catalog -->
      ${counterMatrix.length > 0 ? `
        <details class="v2-fold" data-fold-key="lord_ground_counter_matrix" ${openFoldKeys.has('lord_ground_counter_matrix') ? 'open' : ''} style="margin-bottom:6px">
          <summary>
            <strong>📊 6 战区 × 真空门禁 × 非传递兵种克制速查表（一表看懂怎么配兵）</strong>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(270px,1fr));gap:7px">
              ${counterMatrix.map((row, idx) => `
                <div class="v2-stage-glass" data-morph-key="ctr-row-${idx}" style="padding:7px 9px;font-size:11.5px">
                  <div class="v2-between" style="gap:4px">
                    <strong style="color:#fde68a">${escapeHtml(row.theater_or_rule_zh)}</strong>
                    <span class="v2-pill v2-mono" style="font-size:10px">${escapeHtml(row.frontage_note_zh)}</span>
                  </div>
                  <div class="v2-good" style="margin-top:4px;font-size:11px">✓ 优势兵种：${escapeHtml(row.winners_zh)}</div>
                  <div class="v2-danger" style="margin-top:2px;font-size:11px">✕ 忌用 / 被克：${escapeHtml(row.avoid_zh)}</div>
                </div>
              `).join('')}
            </div>
          </div>
        </details>
      ` : ''}

      ${firstPlanetId && catalog.length > 0 ? `
        <details class="v2-fold" data-fold-key="lord_ground_catalog" ${openFoldKeys.has('lord_ground_catalog') ? 'open' : ''}>
          <summary>
            <strong>⚔ 手动自选 ${catalog.length} 大兵种详细编目与批量征募</strong>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-row" style="gap:8px;flex-wrap:wrap;margin-bottom:8px;align-items:center">
              <label style="font-size:12px">征募行星：
                <select class="v2-select" data-ground-recruit-planet style="font-size:12px">
                  ${garrisons.map((g) => `<option value="${escapeHtml(g.planet_id)}">${escapeHtml(g.planet_name)}（预备役 ${fmtInt(g.free_reserve_persons)}）</option>`).join('')}
                </select>
              </label>
              <label style="font-size:12px">编制批数（×1k 预备役）：
                <select class="v2-select" data-ground-recruit-count style="font-size:12px">
                  <option value="1">1 批（1k）</option>
                  <option value="2">2 批（2k）</option>
                  <option value="3">3 批（3k）</option>
                </select>
              </label>
            </div>
            <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:8px">
              ${catalog.map((u) => `
                <div class="v2-stage-glass" data-morph-key="ground-cat-${escapeHtml(u.unit_kind)}" style="padding:8px 10px;display:flex;flex-direction:column;justify-content:space-between;gap:6px">
                  <div>
                    <div class="v2-between" style="gap:4px">
                      <strong style="color:#f6e3b4;font-size:13px">${escapeHtml(u.label_zh)}</strong>
                      <span class="v2-pill v2-pill-gold v2-mono">${fmtInt(u.recruit_cost_cr)} Cr</span>
                    </div>
                    <div class="v2-mono v2-muted" style="font-size:11px;margin-top:3px">
                      攻 ${num(u.attack_per_100)} · 防 ${num(u.defense_per_100)} · 占 ${num(u.control_per_100)} · 战宽 ${num(u.frontage_per_100)}/百 · ${num(u.train_days)}日
                    </div>
                    <div class="v2-row" style="gap:4px;margin-top:4px;flex-wrap:wrap">
                      ${u.corridor_deployable ? '<span class="v2-pill v2-pill-cyan">可跳帮</span>' : '<span class="v2-pill">仅地表</span>'}
                      ${u.vacuum_sealed ? '<span class="v2-pill v2-pill-good">真空密闭</span>' : ''}
                      ${u.entropy_immune ? '<span class="v2-pill v2-pill-purple">免疫熵蚀恐惧</span>' : ''}
                    </div>
                    <div class="v2-muted" style="font-size:11px;margin-top:4px">${escapeHtml(u.role_summary_zh)}</div>
                  </div>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-recruit-ground-unit="${escapeHtml(u.unit_kind)}">征募该兵种</button>
                </div>
              `).join('')}
            </div>
          </div>
        </details>
      ` : ''}
    </div>
  `;
}

export function renderWildFactionsHtml(view, seatRole = 'lord') {
  const wf = view?.wild_factions;
  if (!wf || !wf.enabled) return '';

  const factions = Array.isArray(wf.factions) ? wf.factions : [];
  const corrupted = Array.isArray(wf.viewer_corrupted_planets) ? wf.viewer_corrupted_planets : [];

  if (!wf.awakened || factions.length === 0) {
    if (seatRole === 'corp') return '';
    return `
      <div class="v2-card" data-morph-key="wild-factions-dormant" style="border-color:rgba(148,163,184,0.35)">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px">
          <strong class="v2-serif" style="font-size:14.5px;color:#cbd5e1">🌌 深空边缘野生阵营监测网</strong>
          <span class="v2-pill">预计第 ${Math.ceil(num(wf.wake_month, 36) / 12)} 年（月 ${num(wf.wake_month, 36)}）后在星区外环显现</span>
        </div>
        <div class="v2-muted" style="font-size:11.5px;margin-top:4px">
          长距深空监听阵列尚未捕捉到铁牙孢子战帮、织星古舟遗裔、硅枢铸炉修会或裂隙熵蚀战团的活跃信标。
        </div>
      </div>
    `;
  }

  if (seatRole === 'corp') {
    const silicant = factions.find((f) => f.faction_id === 'silicant_concord');
    if (!silicant || silicant.purged) return '';
    return `
      <div class="v2-card" data-morph-key="corp-wild-silicant-forge" style="border-color:rgba(217,119,6,0.5);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <div>
            <strong class="v2-serif" style="font-size:14.5px;color:#fcd34d">⚙ 硅枢铸炉修会 · 古圣物技术置换协议</strong>
            <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
              驻地 ${escapeHtml(silicant.enclave_system_name)} · 舰队 ${num(silicant.active_ships)} 艘 · 已履约 ${num(silicant.contracts_fulfilled)} 次。支付 750 Cr 换取随机研发前沿进度点突破。
            </div>
          </div>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-wild-interact="relic_forge_exchange" data-wild-faction="silicant_concord">⚙ 古遗物技术置换 (750 Cr)</button>
        </div>
      </div>
    `;
  }

  return `
    <div class="v2-card" data-morph-key="lord-wild-factions" style="border-color:rgba(168,85,247,0.45)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:10px">
        <div>
          <strong class="v2-serif" style="font-size:15.5px;color:#e9d5ff">☄ 深空野生阵营与裂隙熵蚀态势（4 大异质势力）</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            野生阵营各自拥有非对称生态资源与专属陆战/跳帮兵种：既可签星图/护航/技术置换/买路借刀协议，也可宣布讨伐并登陆摧毁其深空据点彻底肃清。
          </div>
        </div>
        <span class="v2-pill v2-pill-purple v2-mono">全银河已肃清熵蚀 ${num(wf.total_purges_performed)} 次</span>
      </div>

      ${corrupted.length > 0 ? `
        <div class="v2-col" data-morph-key="wild-corrupted-planets" style="gap:6px;margin-bottom:10px">
          <strong style="font-size:12.5px;color:#f472b6">☣ 本国受裂隙熵蚀渗透行星（需及时清剿以防破境渗透与产出下降）</strong>
          ${corrupted.map((cp) => `
            <div class="v2-between" data-morph-key="wild-corr-${escapeHtml(cp.planet_id)}" style="padding:7px 10px;border-radius:7px;background:rgba(88,28,135,0.28);border:1px solid rgba(192,132,252,0.5);flex-wrap:wrap;gap:8px">
              <div>
                <strong>${escapeHtml(cp.planet_name)}</strong>
                <span class="v2-pill v2-pill-danger v2-mono" style="margin-left:6px">熵蚀度 ${fmtBpPct(cp.corruption_bp)}</span>
                ${num(cp.cooldown_days_left) > 0 ? `<span class="v2-muted v2-mono" style="font-size:11px;margin-left:6px">免疫冷却剩 ${num(cp.cooldown_days_left)} 日</span>` : ''}
              </div>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-purge-corruption="${escapeHtml(cp.planet_id)}">🛡 肃清裂隙熵蚀 (300 Cr)</button>
            </div>
          `).join('')}
        </div>
      ` : ''}

      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(300px,1fr));gap:10px">
        ${factions.map((f) => `
          <div class="v2-stage-glass" data-morph-key="wild-card-${escapeHtml(f.faction_id)}" style="padding:10px 12px;border:1px solid ${escapeHtml(f.color_hex || '#a855f7')}66;opacity:${f.purged ? '0.62' : '1'}">
            <div class="v2-between" style="gap:6px;flex-wrap:wrap">
              <strong class="v2-serif" style="font-size:15px;color:${escapeHtml(f.color_hex || '#e9d5ff')}">${escapeHtml(f.name_zh)}</strong>
              <div class="v2-row" style="gap:4px;flex-wrap:wrap">
                ${f.invasion_phase_label_zh ? `<span class="v2-pill ${f.invasion_phase === 'active_crusade' || f.invasion_phase === 'active_strike' || f.invasion_phase === 'incursion' ? 'v2-pill-danger' : f.invasion_phase === 'purged' ? 'v2-pill-good' : 'v2-pill-gold'}">${escapeHtml(f.invasion_phase_label_zh)}</span>` : ''}
                ${f.purged
                  ? '<span class="v2-pill v2-pill-good">已彻底肃清</span>'
                  : f.at_war_with_viewer
                    ? '<span class="v2-pill v2-pill-danger">⚔ 交战中</span>'
                    : f.truce_until_month
                      ? `<span class="v2-pill v2-pill-gold">📜 契约至月 ${num(f.truce_until_month)}</span>`
                      : '<span class="v2-pill">边缘活跃</span>'}
              </div>
            </div>
            <div class="v2-muted" style="font-size:11.5px;margin-top:4px">${escapeHtml(f.archetype_summary_zh)}</div>
            <div class="v2-row v2-mono" style="gap:5px;margin-top:6px;flex-wrap:wrap;font-size:11px">
              <span class="v2-pill">🌌 据点 ${escapeHtml(f.enclave_system_name)}</span>
              <span class="v2-pill">⚓ 舰队 ${num(f.active_ships)} 艘</span>
              <span class="v2-pill">⚡ 生态存量 ${fmtInt(f.ecological_stock)}</span>
              ${num(f.held_planets_count) > 0 ? `<span class="v2-pill v2-pill-danger">🚩 占星 ${num(f.held_planets_count)} 颗</span>` : ''}
              <span class="v2-pill">⚔ 远征 ${num(f.crusades_launched)} · 复归 ${num(f.resurgence_count)} · 劫掠 ${num(f.raids_launched)} · 履约 ${num(f.contracts_fulfilled)}</span>
              ${f.purged && f.resurgence_due_month ? `<span class="v2-pill v2-pill-gold">🌌 预计第 ${fmtInt(f.resurgence_due_month)} 月深空复归</span>` : ''}
              ${f.crusade_target_name ? `<span class="v2-pill v2-pill-warn">🎯 矛头：${escapeHtml(f.crusade_target_name)}</span>` : ''}
              ${f.faction_id === 'starweave_court' ? `<span class="v2-pill v2-pill-purple">💎 魂石 闲${fmtInt(f.ecological_stock)} / 战${fmtInt(f.starweave_souls_committed)} / 陨${fmtInt(f.starweave_souls_lost)}</span>` : ''}
            </div>
            <div class="v2-muted" style="font-size:11px;margin-top:5px">
              据点守军（${fmtInt(f.garrison_heads)}）：${escapeHtml(f.garrison_summary_zh || '无')}
            </div>
            ${!f.purged ? `
              <div class="v2-row" style="gap:6px;margin-top:8px;padding-top:7px;border-top:1px solid rgba(148,163,184,0.2);flex-wrap:wrap">
                ${f.primary_action && f.primary_action !== 'declare_crusade' ? `
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-wild-interact="${escapeHtml(f.primary_action)}" data-wild-faction="${escapeHtml(f.faction_id)}">${escapeHtml(f.primary_action_label_zh)}</button>
                ` : ''}
                ${f.faction_id === 'starweave_court' ? `
                  <button type="button" class="v2-btn v2-btn-sm" data-wild-interact="hire_escort" data-wild-faction="starweave_court">🛡 雇佣古舟护航 (900 Cr)</button>
                ` : ''}
                ${f.faction_id === 'silicant_concord' ? `
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-wild-interact="relic_tribute_truce" data-wild-faction="silicant_concord">⚙ 缴古遗物贡品换 48 月停战 (850 Cr)</button>
                ` : ''}
                ${!f.at_war_with_viewer ? `
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-wild-interact="declare_crusade" data-wild-faction="${escapeHtml(f.faction_id)}">⚔ 宣战清剿据点</button>
                ` : ''}
              </div>
            ` : ''}
          </div>
        `).join('')}
      </div>
    </div>
  `;
}

export function handleGroundWildUiClick(btn, stageEl, sendCmd) {
  if (!btn || !sendCmd) return false;

  if (btn.dataset.battleApplyAim && btn.dataset.battleFleets) {
    const region = btn.dataset.battleApplyAim;
    const fids = btn.dataset.battleFleets.split(',').map((s) => s.trim()).filter(Boolean);
    for (const fid of fids) {
      sendCmd({
        type: 'set_fleet_target_region_doctrine',
        fleet_id: fid,
        target_region: region,
      });
    }
    return true;
  }

  if (btn.dataset.quickRecruitPlanet && btn.dataset.quickRecruitUnit) {
    sendCmd({
      type: 'recruit_ground_regiment',
      planet_id: btn.dataset.quickRecruitPlanet,
      unit_kind: btn.dataset.quickRecruitUnit,
      count_k: 1,
    });
    return true;
  }

  if (btn.dataset.quickLaunchFleet && btn.dataset.quickLaunchPlanet) {
    sendCmd({
      type: 'launch_planetary_invasion',
      attacker_fleet_id: btn.dataset.quickLaunchFleet,
      planet_id: btn.dataset.quickLaunchPlanet,
    });
    return true;
  }

  if (btn.dataset.applyGroundDoctrine) {
    const trainingRigor = stageEl.querySelector('[data-ground-training-rigor]')?.value || 'standard';
    const envKit = stageEl.querySelector('[data-ground-env-kit]')?.value || 'balanced';
    const paladinLineage = stageEl.querySelector('[data-ground-paladin-lineage]')?.value || 'boarding_vanguard';
    sendCmd({
      type: 'configure_ground_doctrine',
      training_rigor: trainingRigor,
      env_kit: envKit,
      paladin_lineage: paladinLineage,
    });
    return true;
  }

  if (btn.dataset.recruitGroundUnit) {
    const planetId = stageEl.querySelector('[data-ground-recruit-planet]')?.value || '';
    const countK = Math.max(1, num(stageEl.querySelector('[data-ground-recruit-count]')?.value, 1));
    if (planetId) {
      sendCmd({
        type: 'recruit_ground_regiment',
        planet_id: planetId,
        unit_kind: btn.dataset.recruitGroundUnit,
        count_k: countK,
      });
    }
    return true;
  }

  if (btn.dataset.embarkGroundSubmit) {
    const planetId = stageEl.querySelector('[data-embark-planet]')?.value || '';
    const shipId = stageEl.querySelector('[data-embark-ship]')?.value || '';
    const unitKind = stageEl.querySelector('[data-embark-unit]')?.value || 'void_breacher';
    const heads = Math.max(100, num(stageEl.querySelector('[data-embark-heads]')?.value, 1000));
    if (planetId && shipId) {
      sendCmd({
        type: 'embark_ground_forces',
        planet_id: planetId,
        ship_id: shipId,
        unit_kind: unitKind,
        heads,
      });
    }
    return true;
  }

  if (btn.dataset.wildInteract && btn.dataset.wildFaction) {
    sendCmd({
      type: 'interact_wild_faction',
      faction_id: btn.dataset.wildFaction,
      action: btn.dataset.wildInteract,
      target_polity_id: null,
    });
    return true;
  }

  if (btn.dataset.purgeCorruption) {
    sendCmd({
      type: 'purge_rift_corruption',
      planet_id: btn.dataset.purgeCorruption,
    });
    return true;
  }

  return false;
}
