/**
 * StarCompany · Multi-Branch Ground & Boarding Warfare + 4 Original Deep-Space Wild Factions UI
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, combat, adaptability, cost, or ecological math in JS.
 *     Every unit stat, theater classification, garrison summary, faction stock,
 *     and corruption readout is projected verbatim from Rust `SeatView.military.ground_warfare`
 *     and `SeatView.wild_factions`.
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

function fmtBpPct(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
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

export function renderLordGroundWarfareHtml(view, myFleets = [], myShips = [], openFoldKeys = new Set()) {
  const gw = view?.military?.ground_warfare;
  if (!gw || typeof gw !== 'object') return '';

  const doc = gw.doctrine || {};
  const catalog = Array.isArray(gw.catalog) ? gw.catalog : [];
  const garrisons = Array.isArray(gw.garrisons) ? gw.garrisons : [];
  const campaigns = Array.isArray(gw.active_campaigns) ? gw.active_campaigns : [];
  const capitalShips = (Array.isArray(myShips) ? myShips : []).filter(
    (s) => s && num(s.hp_milli, 0) > 0,
  );
  const activeFleets = (Array.isArray(myFleets) ? myFleets : []).filter(
    (f) => f && Array.isArray(f.ship_ids) && f.ship_ids.length > 0 && !f.owner_house,
  );
  const firstPlanetId = garrisons[0]?.planet_id || '';
  const wildFactions = Array.isArray(view?.wild_factions?.factions) ? view.wild_factions.factions : [];
  const invasionTargets = wildFactions
    .filter((f) => !f.purged && f.enclave_planet_id)
    .map((f) => ({
      planet_id: f.enclave_planet_id,
      label: `${f.name_zh}据点 (${f.enclave_system_name})`,
    }));

  return `
    <div class="v2-card" data-morph-key="lord-ground-warfare" style="border-color:rgba(245,158,11,0.45)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:10px">
        <div>
          <strong class="v2-serif" style="font-size:15.5px;color:#fde68a">🪖 帝国多兵种陆战与跳帮近卫军团</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            6 类地表/舰内战区 + 真空毒瘴独立门禁 + 有限战线宽度（狭廊 6 / 平原 40）。所有征募、淘汰回流与登舰均严格锚定原籍行星 0 漂移守恒。
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-gold v2-mono">常备陆军 ${fmtInt(gw.total_standing_heads)} 人</span>
          <span class="v2-pill v2-pill-cyan v2-mono">在舰跳帮 ${fmtInt(gw.total_embarked_heads)} 人</span>
          <span class="v2-pill v2-pill-purple v2-mono">曜髓基因禁卫 ${fmtInt(gw.total_gene_paladins)} 人</span>
          <span class="v2-pill ${gw.paladin_supply_ok ? 'v2-pill-good' : 'v2-pill-danger'}">
            稳定剂保障：${gw.paladin_supply_ok ? '充足 100%' : '紧缺降效'}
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
            <div class="v2-stage-glass" data-morph-key="ground-camp-${escapeHtml(c.campaign_id)}" style="padding:8px 10px;border:1px solid rgba(239,68,68,0.5)">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <div>
                  <strong>${escapeHtml(c.planet_name)}</strong>
                  <span class="v2-pill" style="margin-left:4px">${escapeHtml(c.theater_label_zh)}</span>
                  ${c.vacuum_toxic ? '<span class="v2-pill v2-pill-danger" style="margin-left:4px">☣ 真空/毒瘴</span>' : ''}
                </div>
                <span class="v2-mono" style="font-size:12px">
                  占领度 <b class="v2-good">${num(c.occupation_progress_pct)}%</b> · 第 ${num(c.days_elapsed)} 日
                </span>
              </div>
              <div class="v2-muted v2-mono" style="font-size:11px;margin-top:4px">
                攻方 ${escapeHtml(c.attacker_polity)}（阵亡 ${fmtInt(c.attacker_casualties)}） vs 守方 ${escapeHtml(c.defender_polity)}（阵亡 ${fmtInt(c.defender_casualties)}）
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      <!-- Garrisons by Planet -->
      ${garrisons.length > 0 ? `
        <div class="v2-col" data-morph-key="ground-garrisons-list" style="gap:6px;margin-bottom:10px">
          ${garrisons.slice(0, 6).map((g) => `
            <div class="v2-between" data-morph-key="ground-gar-${escapeHtml(g.planet_id)}" style="padding:7px 9px;border-radius:7px;background:rgba(15,23,42,0.55);border:1px solid var(--v2-border);flex-wrap:wrap;gap:6px">
              <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                <strong>${escapeHtml(g.planet_name)}</strong>
                <span class="v2-pill">${escapeHtml(g.theater_label_zh)}</span>
                ${g.vacuum_toxic ? '<span class="v2-pill v2-pill-danger">☣ 真空/毒瘴</span>' : ''}
                <span class="v2-pill v2-mono">工事 Lv.${num(g.fort_level)}</span>
              </div>
              <div class="v2-mono" style="font-size:11.5px">
                驻军 <b>${fmtInt(g.total_garrison_heads)}</b> 人（${escapeHtml(g.units_summary_zh || '无常备编制')}）· 训中 ${num(g.training_count)} 批 · 预备役 ${fmtInt(g.free_reserve_persons)}
              </div>
            </div>
          `).join('')}
        </div>
      ` : '<div class="v2-empty" style="margin-bottom:8px">暂无已运营的帝国行星可编练陆军。</div>'}

      <!-- Recruit & Embark Controls -->
      ${firstPlanetId && catalog.length > 0 ? `
        <details class="v2-fold" data-fold-key="lord_ground_catalog" ${openFoldKeys.has('lord_ground_catalog') ? 'open' : ''}>
          <summary>
            <strong>⚔ 7 大兵种征募编练 &amp; 登舰跳帮整编</strong>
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
            <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:8px;margin-bottom:10px">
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

            ${capitalShips.length > 0 ? `
              <div class="v2-stage-glass" data-morph-key="ground-embark-bar" style="padding:8px 10px;margin-bottom:8px">
                <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
                  <strong style="font-size:12px;color:#7dd3fc">🚀 陆军登舰编入跳帮突击舱：</strong>
                  <select class="v2-select" data-embark-planet style="font-size:11.5px">
                    ${garrisons.map((g) => `<option value="${escapeHtml(g.planet_id)}">${escapeHtml(g.planet_name)}</option>`).join('')}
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

            ${activeFleets.length > 0 && invasionTargets.length > 0 ? `
              <div class="v2-stage-glass" data-morph-key="ground-invasion-bar" style="padding:8px 10px">
                <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
                  <strong style="font-size:12px;color:#fca5a5">🎯 发起星球/深空据点地表登陆强攻：</strong>
                  <select class="v2-select" data-invade-fleet style="font-size:11.5px">
                    ${activeFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name || f.id)}（${f.ship_ids.length}舰）</option>`).join('')}
                  </select>
                  <select class="v2-select" data-invade-planet style="font-size:11.5px">
                    ${invasionTargets.map((t) => `<option value="${escapeHtml(t.planet_id)}">${escapeHtml(t.label)}</option>`).join('')}
                  </select>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-launch-invasion-submit="1">发起登陆战役</button>
                </div>
              </div>
            ` : ''}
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
            <div class="v2-between" style="gap:6px">
              <strong class="v2-serif" style="font-size:15px;color:${escapeHtml(f.color_hex || '#e9d5ff')}">${escapeHtml(f.name_zh)}</strong>
              ${f.purged
                ? '<span class="v2-pill v2-pill-good">已彻底肃清</span>'
                : f.at_war_with_viewer
                  ? '<span class="v2-pill v2-pill-danger">⚔ 交战中</span>'
                  : f.truce_until_month
                    ? `<span class="v2-pill v2-pill-gold">📜 契约至月 ${num(f.truce_until_month)}</span>`
                    : '<span class="v2-pill">边缘活跃</span>'}
            </div>
            <div class="v2-muted" style="font-size:11.5px;margin-top:4px">${escapeHtml(f.archetype_summary_zh)}</div>
            <div class="v2-row v2-mono" style="gap:5px;margin-top:6px;flex-wrap:wrap;font-size:11px">
              <span class="v2-pill">🌌 据点 ${escapeHtml(f.enclave_system_name)}</span>
              <span class="v2-pill">⚓ 舰队 ${num(f.active_ships)} 艘</span>
              <span class="v2-pill">⚡ 生态存量 ${fmtInt(f.ecological_stock)}</span>
              <span class="v2-pill">⚔ 劫掠 ${num(f.raids_launched)} · 履约 ${num(f.contracts_fulfilled)}</span>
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

  if (btn.dataset.launchInvasionSubmit) {
    const fleetId = stageEl.querySelector('[data-invade-fleet]')?.value || '';
    const planetId = stageEl.querySelector('[data-invade-planet]')?.value || '';
    if (fleetId && planetId) {
      sendCmd({
        type: 'launch_planetary_invasion',
        attacker_fleet_id: fleetId,
        planet_id: planetId,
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
