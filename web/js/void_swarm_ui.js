/**
 * StarCompany Phase 5A · Deep-Space Void Bio-Swarm Crisis Command Panel (`深空噬星虫潮`)
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, threat-level, biomass, or power math in JS.
 *     Every indicator, hop distance, biomass threshold, caste count, and strategic
 *     advisory is projected verbatim from Rust `SeatView.void_swarm`.
 *   - Pure declarative HTML rendered through parent chamber `morphHtml`.
 *   - Visual-first presentation with secondary node telemetry folded into `<details class="v2-fold">`.
 *   - Strictly authentic StarCompany in-universe terminology ONLY.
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

function fmtBpPct(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function readVoidSwarm(view) {
  return view?.void_swarm || null;
}

function stageAccent(stage) {
  if (stage === 'brood_invasion') {
    return {
      border: '#e11d48',
      bg: 'linear-gradient(135deg, rgba(136,19,55,0.42), rgba(30,15,28,0.88))',
      pillClass: 'v2-wax-seal',
      icon: '☣',
    };
  }
  if (stage === 'subspace_tremors') {
    return {
      border: '#f59e0b',
      bg: 'linear-gradient(135deg, rgba(120,53,15,0.38), rgba(24,20,16,0.88))',
      pillClass: 'v2-pill v2-pill-gold',
      icon: '📡',
    };
  }
  if (stage === 'purged') {
    return {
      border: '#10b981',
      bg: 'linear-gradient(135deg, rgba(6,78,59,0.34), rgba(16,28,24,0.86))',
      pillClass: 'v2-pill v2-pill-good',
      icon: '🛡',
    };
  }
  return {
    border: 'rgba(148,163,184,0.28)',
    bg: 'rgba(15,23,42,0.55)',
    pillClass: 'v2-pill',
    icon: '🔭',
  };
}

export function isVoidSwarmAlertActive(view) {
  const vs = readVoidSwarm(view);
  if (!vs || !vs.enabled) return false;
  return vs.stage === 'subspace_tremors' || vs.stage === 'brood_invasion';
}

export function renderVoidSwarmMapAlertHtml(view) {
  const vs = readVoidSwarm(view);
  if (!vs || !vs.enabled || vs.stage === 'dormant') {
    return '';
  }
  const acc = stageAccent(vs.stage);
  const nodes = Array.isArray(vs.nodes) ? vs.nodes : [];
  const pct = Math.max(0, Math.min(100, num(vs.next_wave_progress_pct, 0)));

  return `
    <div class="v2-card" data-morph-key="void-swarm-map-alert" style="border-color:${acc.border};background:${acc.bg}">
      <div class="v2-between" style="gap:8px;flex-wrap:wrap">
        <div class="v2-row" style="gap:8px">
          <span style="font-size:16px">${acc.icon}</span>
          <strong style="color:#ffe4e6">深空噬星虫潮 · ${escapeHtml(vs.stage_label_zh)}</strong>
        </div>
        <span class="${acc.pillClass} v2-mono">威胁 ${fmtBpPct(vs.viewer_threat_bp)}</span>
      </div>
      <div class="v2-muted" style="font-size:11.5px;margin-top:6px;line-height:1.45">
        ${escapeHtml(vs.advisory_zh)}
      </div>
      ${vs.stage === 'brood_invasion' ? `
        <div style="margin-top:8px">
          <div class="v2-between v2-mono" style="font-size:11px;margin-bottom:3px">
            <span>母巢生物质孵化槽</span>
            <span>${fmtInt(vs.hive_biomass_units)} / ${fmtInt(vs.next_wave_biomass_threshold)} (${pct}%)</span>
          </div>
          <div style="height:6px;border-radius:4px;background:rgba(15,23,42,0.75);overflow:hidden">
            <div style="width:${pct}%;height:100%;background:linear-gradient(90deg,#fb7185,#e11d48)"></div>
          </div>
        </div>
      ` : ''}
      ${nodes.length > 0 ? `
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-top:8px">
          ${nodes.slice(0, 4).map((n) => `
            <button type="button" class="v2-btn v2-btn-sm" data-swarm-focus-sys="${escapeHtml(n.system_id)}" title="在星图聚焦该母巢/震颤星系">
              ${n.is_active_hive ? '☣' : '📡'} ${escapeHtml(n.system_name)}${num(n.stationed_brood_ships) > 0 ? ` (${fmtInt(n.stationed_brood_ships)})` : ''}
            </button>
          `).join('')}
        </div>
      ` : ''}
    </div>
  `;
}

export function renderLordVoidSwarmCrisisHtml(view, myFleets = []) {
  const vs = readVoidSwarm(view);
  if (!vs || !vs.enabled || vs.stage === 'dormant') {
    return '';
  }

  const acc = stageAccent(vs.stage);
  const nodes = Array.isArray(vs.nodes) ? vs.nodes : [];
  const pct = Math.max(0, Math.min(100, num(vs.next_wave_progress_pct, 0)));
  const royalFleets = (Array.isArray(myFleets) ? myFleets : []).filter(
    (f) => !f.owner_house && Array.isArray(f.ship_ids) && f.ship_ids.length > 0,
  );
  const hopsText = num(vs.viewer_nearest_hops, 99) < 90
    ? `${num(vs.viewer_nearest_hops)} 跳`
    : '外环深空';

  return `
    <section class="v2-card" data-morph-key="lord-void-swarm-panel" style="border:1px solid ${acc.border};background:${acc.bg};margin-bottom:14px">
      <div class="v2-between" style="gap:10px;flex-wrap:wrap">
        <div class="v2-row" style="gap:10px">
          <span style="font-size:20px">${acc.icon}</span>
          <div>
            <div class="v2-mono" style="font-size:10.5px;letter-spacing:0.08em;color:#fda4af">PAN-GALACTIC BIO-CRISIS · 噬星母巢虫群</div>
            <strong class="v2-serif" style="font-size:16px;color:#fff1f2">深空噬星虫潮 · ${escapeHtml(vs.stage_label_zh)}</strong>
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          ${num(vs.cycle_count) > 0 ? `<span class="v2-pill v2-pill-purple v2-mono">第 ${fmtInt(vs.cycle_count)} 轮虫潮</span>` : ''}
          ${vs.active_strain_label_zh ? `<span class="v2-pill v2-pill-warn v2-mono">🧬 ${escapeHtml(vs.active_strain_label_zh)}</span>` : ''}
          ${num(vs.dynamic_scale_bp) > 0 ? `<span class="v2-pill v2-mono">强度 ${fmtBpPct(vs.dynamic_scale_bp)}</span>` : ''}
          <span class="${acc.pillClass} v2-mono">生存威胁 ${fmtBpPct(vs.viewer_threat_bp)}</span>
          <span class="v2-pill v2-pill-cyan v2-mono">最近距离 ${escapeHtml(hopsText)}</span>
          ${vs.stage === 'subspace_tremors' ? `<span class="v2-pill v2-pill-gold v2-mono">破界倒计时 ${fmtInt(vs.months_until_breach)} 月</span>` : ''}
          ${vs.stage === 'purged' && vs.next_trigger_month ? `<span class="v2-pill v2-pill-gold v2-mono">深空潜伏复发：第 ${fmtInt(vs.next_trigger_month)} 月</span>` : ''}
          <span class="v2-pill v2-mono">累计歼灭虫舰 ${fmtInt(vs.brood_ships_destroyed_by_civs)}</span>
        </div>
      </div>

      <div style="font-size:12.5px;color:#fecdd3;margin-top:8px;line-height:1.5">
        ${escapeHtml(vs.advisory_zh)}
      </div>

      ${vs.stage === 'brood_invasion' ? `
        <div class="v2-grid-2" style="margin-top:10px;gap:10px">
          <div class="v2-stage-glass" style="padding:10px">
            <div class="v2-between v2-mono" style="font-size:11.5px">
              <span>同构虫巢战群 (${fmtInt(vs.active_brood_fleets)} 群 / 已孵化 ${fmtInt(vs.brood_waves_spawned)} 波)</span>
              <strong style="color:#fda4af">${fmtInt(vs.active_brood_ships)} 艘生物体</strong>
            </div>
            <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-top:7px">
              <span class="v2-pill v2-mono">噬星撕裂战虫 ×${fmtInt(vs.ripper_count)}</span>
              <span class="v2-pill v2-mono">酸蚀喷吐巨虫 ×${fmtInt(vs.acid_spitter_count)}</span>
              <span class="v2-pill v2-pill-gold v2-mono">利维坦母巢巨兽 ×${fmtInt(vs.leviathan_count)}</span>
            </div>
          </div>

          <div class="v2-stage-glass" style="padding:10px">
            <div class="v2-between v2-mono" style="font-size:11.5px;margin-bottom:5px">
              <span>活跃母巢 (${fmtInt((vs.hive_system_ids || []).length)} / 峰值 ${fmtInt(vs.peak_swarm_systems)} 星系) · 吞噬行星 ${fmtInt(vs.planets_devoured)}</span>
              <span>生物质 ${fmtInt(vs.hive_biomass_units)}/${fmtInt(vs.next_wave_biomass_threshold)}</span>
            </div>
            <div style="height:8px;border-radius:4px;background:rgba(15,23,42,0.8);overflow:hidden">
              <div style="width:${pct}%;height:100%;background:linear-gradient(90deg,#fb7185,#e11d48)"></div>
            </div>
            <div class="v2-between v2-mono" style="font-size:11px;margin-top:8px;margin-bottom:4px;color:#7dd3fc">
              <span>🧬 虫群残骸弱点破译进度 (${fmtInt(vs.wreckage_samples_collected)} 份残骸样本)</span>
              <strong>${fmtBpPct(vs.weakness_intel_bp)}</strong>
            </div>
            <div style="height:7px;border-radius:4px;background:rgba(15,23,42,0.8);overflow:hidden">
              <div style="width:${Math.max(0, Math.min(100, Math.round(num(vs.weakness_intel_bp) / 100)))}%;height:100%;background:linear-gradient(90deg,#38bdf8,#34d399)"></div>
            </div>
            <div class="v2-between v2-mono v2-muted" style="font-size:10.5px;margin-top:5px">
              <span>当前对虫杀伤倍率：动能 <b style="color:#fbbf24">${fmtBpPct(vs.effective_kinetic_mult_bp || 3800)}</b> · 热能 <b style="color:#34d399">${fmtBpPct(vs.effective_thermal_mult_bp || 4800)}</b></span>
              <span>虫潮 ${fmtInt(Math.round(num(vs.current_swarm_power) / 1000))}k vs 联军 ${fmtInt(Math.round(num(vs.civilized_galaxy_power) / 1000))}k</span>
            </div>
          </div>
        </div>
      ` : ''}

      ${nodes.length > 0 ? `
        <details class="v2-fold" style="margin-top:10px" ${vs.stage === 'brood_invasion' ? 'open' : ''}>
          <summary class="v2-mono" style="font-size:12px;cursor:pointer">
            🎯 虫巢突破口与受侵星系态势 (${nodes.length} 处星系 · 点击调遣皇家舰队清剿)
          </summary>
          <div style="display:flex;flex-direction:column;gap:6px;margin-top:8px">
            ${nodes.map((n) => `
              <div class="v2-stage-glass v2-between" style="padding:7px 10px;gap:8px;flex-wrap:wrap">
                <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                  <strong>${n.is_active_hive ? '☣ 母巢节点' : '📡 震颤突破口'} · ${escapeHtml(n.system_name)}</strong>
                  <span class="v2-mono v2-muted" style="font-size:11px">(${escapeHtml(n.system_id)})</span>
                  ${num(n.stationed_brood_fleets) > 0 ? `<span class="v2-wax-seal v2-mono">${fmtInt(n.stationed_brood_fleets)} 战群 / ${fmtInt(n.stationed_brood_ships)} 虫舰</span>` : '<span class="v2-pill v2-mono">暂无驻留战群</span>'}
                </div>
                <div class="v2-row" style="gap:6px">
                  ${royalFleets.length > 0 ? `
                    <select class="v2-select v2-mono" data-swarm-dispatch-sel="${escapeHtml(n.system_id)}" style="font-size:11.5px;padding:3px 6px">
                      ${royalFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name)} (${(f.ship_ids || []).length}艘)</option>`).join('')}
                    </select>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-swarm-dispatch-dest="${escapeHtml(n.system_id)}">⚔ 驰援清剿</button>
                  ` : ''}
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-swarm-focus-sys="${escapeHtml(n.system_id)}">🔭 星图定位</button>
                </div>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}
    </section>
  `;
}

export function handleVoidSwarmUiClick(btn, stageEl, sendCmd, onFocusSystem) {
  if (!btn) return false;
  if (btn.dataset.swarmFocusSys) {
    onFocusSystem?.(btn.dataset.swarmFocusSys);
    return true;
  }
  if (btn.dataset.swarmDispatchDest) {
    const dest = btn.dataset.swarmDispatchDest;
    const sel = stageEl?.querySelector(`[data-swarm-dispatch-sel="${CSS.escape(dest)}"]`);
    if (sel?.value) {
      sendCmd?.({
        type: 'move_fleet',
        fleet_id: sel.value,
        destination: dest,
      });
    }
    return true;
  }
  return false;
}
