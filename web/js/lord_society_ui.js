/**
 * StarCompany · Space Lord Social Science, Living 4-Layer Ideology Ecosystem,
 * Social Academy (4-Color Diagnostic Cards via POST /api/v2/society.preview),
 * Deconstructed Composable Royal Council Chamber, Versailles Capital Compact,
 * Ceremonial Wings (*The Great Dictator* Self-Crowning), and Ascension Signals UI.
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, diffusion, NPV, or probability math in JS.
 *     Every number, emergent regime name, sovereign title, and 4-color preview card
 *     comes verbatim from Rust `SeatView.society` and `POST /api/v2/society.preview`.
 *   - Pure declarative HTML rendered through parent `morphHtml` (`data-morph-key`).
 *   - Authentic StarCompany original in-universe terminology only.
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

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function fmtPop(persons) {
  const n = num(persons, 0);
  const a = Math.abs(n);
  if (a >= 100_000_000) return `${(n / 100_000_000).toFixed(2)}亿`;
  if (a >= 10_000) return `${(n / 10_000).toFixed(1)}万`;
  if (a >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(Math.round(n));
}

const SECTOR_ZH = {
  mining: '矿业开采',
  energy_grid: '电网能源',
  agri_food: '星际农产',
  rare_gas: '星云采气',
  heavy_alloy: '重工冶金',
  hi_tech: '精密高科',
  light_consumer: '轻工民生',
  luxury_atelier: '奢华精品',
  machine_works: '机械制造',
  ordnance_works: '军工武备',
  ai_compute: '智脑算力',
};

const LAYER_ZH = {
  ontology_faith: '一层·信仰本体',
  culture_epistemology: '二层·文化认知',
  political_ideology: '三层·政治思潮',
  institutional_decree: '四层·政令制度',
};

const EVIDENCE_GRADE_ZH = {
  within_planet_split: '同星群组分层（高置信）',
  WithinPlanetSplit: '同星群组分层（高置信）',
  within_planet_cohort_split: '同星群组分层（高置信）',
  cross_planet_matched: '跨星匹配双重差分',
  cross_planet_di_d: '跨星匹配双重差分',
  cross_planet_did: '跨星匹配双重差分',
  CrossPlanetDiD: '跨星匹配双重差分',
  single_planet_descriptive: '单星描述观察',
  descriptive_only: '单星描述观察',
  DescriptiveOnly: '单星描述观察',
  confounded: '受外部混杂干扰',
  Confounded: '受外部混杂干扰',
  scenario_band: '公开区间推演',
  public_check: '公开合规核验',
};

const EXEC_SOURCE_ZH = {
  crown: '皇权直理',
  cabinet: '御前内阁',
  assembly: '议会执政',
};

const MINISTER_SOURCE_ZH = {
  hereditary: '世袭贵族',
  court: '御前廷臣',
  majority: '议会多数',
  merit: '科举贤能',
  machine: '硅基协理',
};

const TELEMETRY_SOURCE_ZH = {
  capital_direct: '首都直辖核报',
  silicon_telemetry: '硅基实时遥测',
  assembly_audit: '议会巡查核账',
  cabinet_dispatch: '内阁快驿奏报',
  governor_memorial: '总督折子奏报',
};

const SELF_CROWN_MODE_ZH = {
  none: '常规礼仪',
  normal: '常规礼仪',
  personality_cult_theater: '低识字崇拜剧场（贵族竞购御作）',
  satire_and_brain_drain: '高识字讽刺潮与学者外流',
  ascended_omniscience: '飞升神圣全知统御',
};

const CRISIS_STAGE_ZH = {
  dormant: '潜伏孕育',
  rumor: '星域异闻',
  outbreak_intent_queued: '临界积蓄',
  outbreak_active: '危机爆发',
  contained: '暂获遏制',
};

const COMMODITY_ZH = {
  food: '战略粮食',
  energy: '能源电池',
  minerals: '矿石原料',
  rare_gas: '星云稀有气',
  alloys: '重工合金',
  chips: '精密芯片',
  consumer_goods: '民用消费品',
  luxury_goods: '奢华精品',
  machinery: '重型机械',
  armaments: '军工武备',
  ai_cores: '智脑算力核',
  cultural_media: '典籍星媒',
  superconductors: '超导材料',
  fuel: '星舰燃料',
};

const LAUREATE_META = [
  { id: 'grand_philosopher', label: '首席大哲学家', hint: '推动思想解放与理论演进' },
  { id: 'laureate_of_letters', label: '桂冠大文学家', hint: '大幅加速星域思潮传播扩散' },
  { id: 'chief_savant', label: '皇家大科学家', hint: '促进高阶学者与产业科研协同' },
  { id: 'master_artisan', label: '绝世大艺术家', hint: '凝聚星域审美威望与宫廷文化' },
];

const SUB_TABS = [
  { id: 'academy', label: '🔬 社科院与四层思潮' },
  { id: 'council', label: '🏛 皇家商议厅宪章' },
  { id: 'compact', label: '👑 凡尔赛首都契约' },
  { id: 'wings', label: '🎭 圣殿与桂冠殿堂' },
  { id: 'ascension', label: '✨ 飞升相变征兆' },
];

const CHARTER_PRESETS = {
  autocracy: {
    revision: 1,
    executive_source: 'crown',
    minister_seats: [],
    chambers: [],
    speaker_role: 'crown',
    authority_rules: [],
    open_procurement_mandate: false,
  },
  noble_cabinet: {
    revision: 1,
    executive_source: 'cabinet',
    minister_seats: [
      { seat_id: 'chancellor', title_zh: '帝国御前宰相', domain_mask: 3, source: 'hereditary', has_discretion: true, holder_id: null, holder_name_zh: null },
      { seat_id: 'lord_marshal', title_zh: '兵部大元帅', domain_mask: 4, source: 'hereditary', has_discretion: true, holder_id: null, holder_name_zh: null },
      { seat_id: 'treasurer', title_zh: '度支财政大臣', domain_mask: 2, source: 'court', has_discretion: true, holder_id: null, holder_name_zh: null },
    ],
    chambers: [
      { chamber_id: 'noble_house', name_zh: '星域贵族上院', franchise: 'noble_houses', domain_mask: 18 },
    ],
    speaker_role: 'crown',
    authority_rules: [
      { domain_bit: 2, propose: 'cabinet', approve: 'assembly', execute: 'cabinet', veto: 'crown', veto_timeout_months: 1 },
    ],
    open_procurement_mandate: false,
  },
  constitutional_bicameral: {
    revision: 1,
    executive_source: 'cabinet',
    minister_seats: [
      { seat_id: 'prime_minister', title_zh: '立宪内阁首辅', domain_mask: 7, source: 'majority', has_discretion: true, holder_id: null, holder_name_zh: null },
      { seat_id: 'civic_minister', title_zh: '内务文教大臣', domain_mask: 1, source: 'merit', has_discretion: true, holder_id: null, holder_name_zh: null },
    ],
    chambers: [
      { chamber_id: 'upper_nobles', name_zh: '世袭贵族上院', franchise: 'noble_houses', domain_mask: 36 },
      { chamber_id: 'lower_citizens', name_zh: '识字公民下院', franchise: 'literate_citizens', domain_mask: 19 },
    ],
    speaker_role: 'procedural',
    authority_rules: [
      { domain_bit: 2, propose: 'cabinet', approve: 'assembly', execute: 'cabinet', veto: 'crown', veto_timeout_months: 1 },
      { domain_bit: 4, propose: 'crown', approve: 'assembly', execute: 'cabinet', veto: 'assembly', veto_timeout_months: 1 },
    ],
    open_procurement_mandate: false,
  },
  parliamentary_republic: {
    revision: 1,
    executive_source: 'assembly',
    minister_seats: [
      { seat_id: 'chancellor', title_zh: '议会内阁首辅', domain_mask: 127, source: 'majority', has_discretion: true, holder_id: null, holder_name_zh: null },
    ],
    chambers: [
      { chamber_id: 'federal_assembly', name_zh: '联省公民议会', franchise: 'literate_citizens', domain_mask: 127 },
      { chamber_id: 'guild_chamber', name_zh: '星港产业行会院', franchise: 'industrial_guilds', domain_mask: 66 },
    ],
    speaker_role: 'chancellor',
    authority_rules: [
      { domain_bit: 2, propose: 'assembly', approve: 'assembly', execute: 'cabinet', veto: 'none', veto_timeout_months: 1 },
      { domain_bit: 4, propose: 'assembly', approve: 'assembly', execute: 'cabinet', veto: 'none', veto_timeout_months: 1 },
      { domain_bit: 16, propose: 'assembly', approve: 'assembly', execute: 'assembly', veto: 'none', veto_timeout_months: 1 },
    ],
    open_procurement_mandate: true,
  },
};

export function createSocietyUiState() {
  return {
    subTab: 'academy',
    previewResult: null,
    previewError: '',
    previewLoading: false,
    compactPreviewResult: null,
  };
}

/**
 * Public Sovereign Grand Title & Capital Monopoly Banner for Chartered MegaCorp views (`corp_v2_ui.js`).
 * Consumes strictly public fields from `view.society` (ZERO private Lord telemetry or court leaks!).
 */
export function renderCorpSovereignTitleBannerHtml(view) {
  const soc = view?.society;
  if (!soc || !soc.sovereign_grand_title_zh) return '';
  const mono = Array.isArray(soc.capital_monopoly_sectors) ? soc.capital_monopoly_sectors : [];
  return `
    <div class="v2-card" data-morph-key="corp-sovereign-society-banner" style="border-color:rgba(245,158,11,0.42);padding:10px 12px;margin-bottom:10px">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
          <span class="v2-pill v2-pill-gold">👑 御号通告</span>
          <strong style="color:#fef3c7;font-size:13px">${escapeHtml(soc.sovereign_grand_title_zh)}</strong>
          ${soc.living_deity_proclaimed ? '<span class="v2-pill v2-pill-danger">⚡ 活体真神宣称</span>' : ''}
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-cyan">政体：${escapeHtml(soc.emergent_regime_zh || '星际封建君主专制')}</span>
          ${mono.length > 0 ? `<span class="v2-pill v2-pill-warn">首都专营：${escapeHtml(mono.map((s) => SECTOR_ZH[s] || s).join(' / '))}</span>` : ''}
        </div>
      </div>
      ${soc.active_compact_summary_zh && mono.length > 0 ? `<div class="v2-muted" style="font-size:11.5px;margin-top:5px">${escapeHtml(soc.active_compact_summary_zh)}</div>` : ''}
    </div>
  `;
}

function renderDiagnosticCardHtml(preview, keyPrefix = 'preview') {
  if (!preview || !preview.card) return '';
  const c = preview.card;
  const actions = Array.isArray(c.actions) ? c.actions : [];
  const warns = Array.isArray(preview.warnings_zh) ? preview.warnings_zh : [];
  return `
    <div class="v2-card" data-morph-key="soc-diag-${escapeHtml(keyPrefix)}" style="border-color:rgba(56,189,248,0.45);background:rgba(15,23,42,0.72)">
      <div class="v2-between" style="margin-bottom:6px;flex-wrap:wrap;gap:6px">
        <strong style="color:#e0f2fe">🧭 社会科学院四色诊断卡 · ${escapeHtml(c.headline_zh || '试点预演')}</strong>
        <span class="v2-pill v2-pill-cyan">证据档位：${escapeHtml(EVIDENCE_GRADE_ZH[c.evidence_grade] || c.evidence_grade || '同星群组分层')}</span>
      </div>
      <div class="v2-col" style="gap:5px;font-size:12.5px">
        ${c.green_zh ? `<div style="color:#86efac">🟢 ${escapeHtml(c.green_zh)}</div>` : ''}
        ${c.red_zh ? `<div style="color:#fca5a5">🔴 ${escapeHtml(c.red_zh)}</div>` : ''}
        ${c.amber_zh ? `<div style="color:#fcd34d">🟠 ${escapeHtml(c.amber_zh)}</div>` : ''}
        ${c.white_zh ? `<div style="color:#cbd5e1">⚪ ${escapeHtml(c.white_zh)}</div>` : ''}
      </div>
      ${preview.compact_acceptance_band_zh ? `<div class="v2-pill v2-pill-gold" style="margin-top:8px">📜 ${escapeHtml(preview.compact_acceptance_band_zh)}</div>` : ''}
      ${warns.length > 0 ? warns.map((w) => `<div class="v2-muted" style="color:#fbbf24;font-size:11.5px;margin-top:4px">⚠ ${escapeHtml(w)}</div>`).join('') : ''}
      ${actions.length > 0 ? `
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-top:8px">
          ${actions.map((a, idx) => `
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary"
              data-soc-quick-cmd="${escapeHtml(a.command_type)}"
              data-soc-quick-args="${escapeHtml(a.args_hint_json || '{}')}"
              data-morph-key="soc-qact-${escapeHtml(keyPrefix)}-${idx}">
              ⚡ ${escapeHtml(a.label_zh)}
            </button>
          `).join('')}
        </div>
      ` : ''}
    </div>
  `;
}

function renderAcademySubTab(soc, uiState) {
  const planets = Array.isArray(soc.planets) ? soc.planets : [];
  const catalog = Array.isArray(soc.practice_catalog) ? soc.practice_catalog : [];
  const amendments = Array.isArray(soc.amendment_catalog) ? soc.amendment_catalog : [];
  const versions = Object.values(soc.practice_versions || {});
  const surveys = Array.isArray(soc.surveys) ? soc.surveys : [];
  const activePilots = Array.isArray(soc.active_pilots) ? soc.active_pilots : [];
  const reports = Array.isArray(soc.pilot_reports) ? soc.pilot_reports : [];
  const steerList = Object.values(soc.steer_orders || {});

  const labelByPractice = {};
  for (const p of catalog) {
    if (p?.id) labelByPractice[p.id] = p.label_zh || p.id;
  }
  for (const v of versions) {
    const vid = v?.version_id || v?.id;
    if (vid) labelByPractice[vid] = v.label_zh || labelByPractice[v.base_practice_id] || vid;
  }
  const planetNameById = {};
  for (const p of planets) {
    if (p?.planet_id) planetNameById[p.planet_id] = p.planet_name || p.planet_id;
  }

  const planetOpts = planets.map((p) => `<option value="${escapeHtml(p.planet_id)}">${escapeHtml(p.planet_name)}${p.is_capital ? ' ★首都' : ''}</option>`).join('');
  const practiceOpts = catalog.map((p) => `<option value="${escapeHtml(p.id)}">[${escapeHtml(LAYER_ZH[p.layer] || p.layer)}] ${escapeHtml(p.label_zh)}</option>`).join('');
  const versionOpts = (versions.length > 0 ? versions : catalog).map((v) => {
    const vid = v.version_id || v.id;
    const baseLabel = v.label_zh || labelByPractice[vid] || vid;
    const revSuffix = Array.isArray(v.amendments) && v.amendments.length > 0 ? ' · 修订版' : '';
    return `<option value="${escapeHtml(vid)}">${escapeHtml(baseLabel + revSuffix)}</option>`;
  }).join('');

  return `
    <div class="v2-col" style="gap:12px" data-morph-key="soc-sub-academy">
      <!-- 1. Planet 4-Strata & Cultural Media Split -->
      <div class="v2-card" data-morph-key="soc-planets-strata">
        <div class="v2-card-title">
          <span>👥 各星四阶层自然人结构、轻工典籍印务切分与活跃思潮</span>
          <span class="v2-muted" style="font-size:11.5px">提升典籍印务占比将按比例切分民用消费品产能（零免费副产）</span>
        </div>
        ${planets.length === 0 ? '<div class="v2-empty">暂无运营星球。</div>' : `
          <div style="overflow-x:auto">
            <table class="v2-table" style="width:100%;font-size:12px">
              <thead>
                <tr>
                  <th>星球</th>
                  <th>普通劳工</th>
                  <th>识字劳动者</th>
                  <th>高级技工</th>
                  <th>科研学者</th>
                  <th>轻工典籍印务占比</th>
                  <th>主导思潮 (采纳 / 抵制)</th>
                </tr>
              </thead>
              <tbody>
                ${planets.map((p) => {
                  const st = p.strata || {};
                  const curShare = num(p.cultural_media_share_bp, 0);
                  const adopts = Object.entries(p.adoptions || {})
                    .filter(([, e]) => num(e?.x_bp, 0) > 0)
                    .sort((a, b) => num(b[1]?.x_bp, 0) - num(a[1]?.x_bp, 0))
                    .slice(0, 3);
                  return `
                    <tr data-morph-key="soc-pl-row-${escapeHtml(p.planet_id)}">
                      <td><strong>${escapeHtml(p.planet_name)}</strong>${p.is_capital ? ' <span class="v2-pill v2-pill-gold">首都</span>' : ''}</td>
                      <td class="v2-mono">${fmtPop(st.unskilled)}</td>
                      <td class="v2-mono">${fmtPop(st.literate)}</td>
                      <td class="v2-mono" style="color:#7dd3fc">${fmtPop(st.skilled)}</td>
                      <td class="v2-mono" style="color:#c4b5fd">${fmtPop(st.researcher)}</td>
                      <td>
                        <div class="v2-row" style="gap:4px;align-items:center">
                          <span class="v2-mono">${fmtBp(curShare)}</span>
                          ${[0, 2000, 4000, 6000].map((bp) => `
                            <button type="button" class="v2-btn v2-btn-xs ${curShare === bp ? 'v2-btn-primary' : ''}"
                              data-soc-media-planet="${escapeHtml(p.planet_id)}"
                              data-soc-media-bp="${bp}">${bp / 100}%</button>
                          `).join('')}
                        </div>
                      </td>
                      <td>
                        ${adopts.length === 0 ? '<span class="v2-muted">萌芽中</span>' : adopts.map(([vid, e]) => `
                          <span class="v2-pill ${num(e.r_bp, 0) >= 3000 ? 'v2-pill-warn' : 'v2-pill-good'}" style="margin:1px 2px">
                            ${escapeHtml(labelByPractice[vid] || vid)} ${fmtBp(e.x_bp)} / 阻${fmtBp(e.r_bp)}
                          </span>
                        `).join('')}
                      </td>
                    </tr>
                  `;
                }).join('')}
              </tbody>
            </table>
          </div>
        `}
      </div>

      <!-- 2. Social Academy Action Console: Survey / Graft / Pilot + Server Preview -->
      <div class="v2-grid-2" style="gap:10px">
        <form class="v2-card" data-soc-form="survey" data-morph-key="soc-form-survey">
          <div class="v2-card-title"><span>🔍 派遣社会科学院田野调查团</span></div>
          <div class="v2-col" style="gap:8px">
            <label class="v2-label">目标运营星球
              <select name="target_id" class="v2-input">${planetOpts}</select>
            </label>
            <label class="v2-label">调研经费 (Cr, 20–2000)
              <input name="budget_cr" type="number" min="20" max="2000" value="80" class="v2-input">
            </label>
            <button type="submit" class="v2-btn v2-btn-primary">派出调查团发掘底层思潮火种</button>
          </div>
        </form>

        <form class="v2-card" data-soc-form="register_version" data-morph-key="soc-form-graft">
          <div class="v2-card-title"><span>🧬 登记不可变条款修订版（因果嫁接）</span></div>
          <div class="v2-col" style="gap:8px">
            <label class="v2-label">基础社会实践
              <select name="base_practice_id" class="v2-input">${practiceOpts}</select>
            </label>
            <label class="v2-label">附加条款补丁（可空，或选条款消除抵制）
              <select name="amendment_id" class="v2-input">
                <option value="">（无附加条款 · 原版）</option>
                ${amendments.map((a) => `<option value="${escapeHtml(a.id)}">${escapeHtml(a.label_zh)}</option>`).join('')}
              </select>
            </label>
            <button type="submit" class="v2-btn v2-btn-primary">登记新实践版本</button>
          </div>
        </form>
      </div>

      <form class="v2-card" data-soc-form="pilot" data-morph-key="soc-form-pilot">
        <div class="v2-card-title">
          <span>🧪 社会实验试点（先预演四色诊断卡，看清利弊再立项）</span>
          <span class="v2-muted" style="font-size:11.5px">支持同星特区对照、跨星相似对照与单星观察三种试点方式</span>
        </div>
        <div class="v2-grid-2" style="gap:8px">
          <label class="v2-label">实践版本
            <select name="version_id" class="v2-input">${versionOpts}</select>
          </label>
          <label class="v2-label">实验组星球
            <select name="treatment_planet_id" class="v2-input">${planetOpts}</select>
          </label>
          <label class="v2-label">试点对照方式
            <select name="mode" class="v2-input">
              <option value="within_planet_cohort_split">同星划特区对照（结果最稳）</option>
              <option value="cross_planet_matched">跨星找相似星球对照</option>
              <option value="single_planet_descriptive">单星直接观察</option>
            </select>
          </label>
          <label class="v2-label">托管预算 (Cr) &amp; 周期 (月)
            <div class="v2-row" style="gap:6px">
              <input name="budget_cr" type="number" min="40" max="2000" value="140" class="v2-input" style="width:55%">
              <input name="months" type="number" min="2" max="6" value="4" class="v2-input" style="width:45%">
            </div>
          </label>
        </div>
        <div class="v2-row" style="gap:8px;margin-top:8px;flex-wrap:wrap">
          <button type="button" class="v2-btn" data-soc-action="preview-pilot">🧭 预演评估（生成四色诊断卡）</button>
          <button type="submit" class="v2-btn v2-btn-primary">🚀 正式启动试点</button>
          ${uiState.previewLoading ? '<span class="v2-muted">正在推演试点利弊与阶层反应...</span>' : ''}
          ${uiState.previewError ? `<span style="color:#fca5a5">${escapeHtml(uiState.previewError)}</span>` : ''}
        </div>
      </form>

      ${renderDiagnosticCardHtml(uiState.previewResult, 'pilot')}

      <!-- 3. Material Steering -->
      <form class="v2-card" data-soc-form="steering" data-morph-key="soc-form-steer">
        <div class="v2-card-title"><span>🌱 帝国思潮引导与正式政令颁行</span></div>
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:flex-end">
          <label class="v2-label" style="flex:1;min-width:170px">实践版本
            <select name="version_id" class="v2-input">${versionOpts}</select>
          </label>
          <label class="v2-label" style="min-width:130px">引导姿态
            <select name="posture" class="v2-input">
              <option value="catalyze">🌱 催化推广</option>
              <option value="enact_decree">📜 正式颁布政令</option>
              <option value="neutral">⚖ 中立观察</option>
              <option value="suppress">🛡 压制阻断</option>
              <option value="suspend">⏸ 暂缓撤销</option>
            </select>
          </label>
          <label class="v2-label" style="min-width:130px">作用范围
            <select name="scope_kind" class="v2-input">
              <option value="empire_wide">全帝国疆域</option>
              <option value="capital_core">仅首都核心圈</option>
              <option value="periphery_fiefs">仅边疆封地</option>
            </select>
          </label>
          <label class="v2-label" style="width:110px">月预算上限(Cr)
            <input name="monthly_budget_cap_cr" type="number" min="0" max="1000" value="40" class="v2-input">
          </label>
          <button type="submit" class="v2-btn v2-btn-primary">应用引导</button>
        </div>
      </form>

      <!-- 4. Active Pilots, Reports & Surveys (folded neatly) -->
      <details class="v2-fold" data-morph-key="soc-pilots-reports-fold" ${activePilots.length > 0 || reports.length > 0 ? 'open' : ''}>
        <summary>
          <span>📑 活跃试点 (${activePilots.length}) · 已结项诊断报告 (${reports.length}) · 调研记录 (${surveys.length}) · 当前引导 (${steerList.length})</span>
        </summary>
        <div class="v2-fold-body v2-col" style="gap:8px">
          ${activePilots.map((ap) => `
            <div class="v2-between" style="padding:6px 8px;border:1px solid rgba(148,163,184,0.2);border-radius:6px">
              <span>🧪 <strong>${escapeHtml(labelByPractice[ap.version_id] || ap.version_id)}</strong> @ ${escapeHtml(planetNameById[ap.treatment_planet_id] || ap.treatment_planet_id)} · 预计第 ${num(ap.completes_day)} 日结项</span>
              <button type="button" class="v2-btn v2-btn-xs v2-btn-danger" data-soc-cancel-pilot="${escapeHtml(ap.pilot_id)}">中止试点</button>
            </div>
          `).join('')}
          ${reports.slice(-4).reverse().map((r, i) => renderDiagnosticCardHtml({ card: r.card }, `rep-${i}`)).join('')}
          ${surveys.slice(-4).reverse().map((sv, idx) => `
            <div class="v2-muted" style="font-size:12px">🔍 田野调研 #${idx + 1} · ${escapeHtml(sv.summary_zh)}（${sv.completed ? '已回报' : `第 ${num(sv.completes_day)} 日回报`}）</div>
          `).join('')}
        </div>
      </details>
    </div>
  `;
}

function renderCouncilSubTab(soc, view) {
  const c = soc.council || {};
  const ch = c.charter || {};
  const seats = Array.isArray(ch.minister_seats) ? ch.minister_seats : [];
  const chambers = Array.isArray(ch.chambers) ? ch.chambers : [];
  const cases = Array.isArray(c.standing_cases) ? c.standing_cases : [];
  const rules = Array.isArray(c.contingency_rules) ? c.contingency_rules : [];
  const planets = Array.isArray(soc.planets) ? soc.planets : [];
  const planetNameById = {};
  for (const p of planets) {
    if (p?.planet_id) planetNameById[p.planet_id] = p.planet_name || p.planet_id;
  }
  const houses = Array.isArray(view?.governance?.houses) ? view.governance.houses : [];
  const notables = Array.isArray(soc.wings?.notable_pool) ? soc.wings.notable_pool : [];

  return `
    <div class="v2-col" style="gap:12px" data-morph-key="soc-sub-council">
      <!-- 1. Emergent Constitution Overview & Preset Assembly -->
      <div class="v2-card" data-morph-key="soc-charter-builder">
        <div class="v2-card-title">
          <span>🏛 皇家商议厅宪章组装台（自由拼装权限结构，自然演化出对应政体）</span>
          <span class="v2-pill v2-pill-gold">当前政体：${escapeHtml(c.emergent_regime_zh || soc.emergent_regime_zh)}</span>
        </div>
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;margin-bottom:10px">
          <span class="v2-pill v2-pill-cyan v2-mono">👑 皇权并发通道：${num(c.crown_channels_total, 2)}</span>
          <span class="v2-pill v2-pill-good v2-mono">💼 实权大臣通道：+${num(c.minister_channels_total, 0)}</span>
          <span class="v2-pill ${c.silicon_coprocessor_online ? 'v2-pill-cyan' : ''}">🤖 硅基行政协处理器：${c.silicon_coprocessor_online ? '在线 (+通道)' : '未启动'}</span>
          <span class="v2-pill">议院数：${chambers.length} · 行政中枢：${escapeHtml(EXEC_SOURCE_ZH[ch.executive_source] || ch.executive_source || '皇权直理')}</span>
          ${c.puppet_monarch_active ? `<span class="v2-pill ${c.turmoil_stage === 'regent_terror' ? 'v2-pill-danger' : 'v2-pill-warn'}">🎭 傀儡虚君 · 摄政权臣：${escapeHtml(c.regent_house_name || '权臣')}${c.turmoil_stage === 'regent_terror' ? '（恐怖清算中）' : ''} · 动荡政变 ${num(c.turmoil_coup_count)} 次 / 已抄家 ${num(c.purged_houses_count)} 族</span>` : (num(c.strongman_consolidations) > 0 ? `<span class="v2-pill v2-pill-good">⚔ 强人定鼎收束乱世（累计抄没 ${num(c.purged_houses_count)} 族）</span>` : '')}
        </div>
        <div class="v2-row" style="gap:8px;flex-wrap:wrap">
          <button type="button" class="v2-btn v2-btn-sm" data-soc-charter-preset="autocracy">👑 绝对皇权独裁</button>
          <button type="button" class="v2-btn v2-btn-sm" data-soc-charter-preset="noble_cabinet">⚜ 大贵族御前内阁</button>
          <button type="button" class="v2-btn v2-btn-sm" data-soc-charter-preset="constitutional_bicameral">⚖ 君主立宪两院</button>
          <button type="button" class="v2-btn v2-btn-sm" data-soc-charter-preset="parliamentary_republic">🏛 议会共和宪政</button>
          <label style="font-size:12px;display:flex;align-items:center;gap:4px;margin-left:auto">
            <input type="checkbox" id="socForceOverrideCheck"> 绕过旧宪章强行改制（高叛乱风险）
          </label>
        </div>
      </div>

      <!-- 2. Minister Seats Appointment -->
      <div class="v2-card" data-morph-key="soc-ministers-card">
        <div class="v2-card-title"><span>💼 内阁大臣席位任命（仅独立实权大臣增加并发执行通道，禁止空壳兼职刷通道）</span></div>
        ${seats.length === 0 ? '<div class="v2-empty">当前为纯独裁直理制，未设常任大臣席位（所有政务均须占用皇权通道）。</div>' : `
          <div class="v2-col" style="gap:8px">
            ${seats.map((s) => `
              <div class="v2-between" style="padding:8px;border:1px solid rgba(148,163,184,0.2);border-radius:6px;flex-wrap:wrap;gap:8px" data-morph-key="soc-mseat-${escapeHtml(s.seat_id)}">
                <div>
                  <strong>${escapeHtml(s.title_zh)}</strong>
                  <span class="v2-pill" style="margin-left:6px">来源：${escapeHtml(MINISTER_SOURCE_ZH[s.source] || s.source)}</span>
                  <span class="v2-pill ${s.has_discretion ? 'v2-pill-good' : 'v2-pill-warn'}">${s.has_discretion ? '有裁量实权 (+1通道)' : '礼仪空壳 (+0)'}</span>
                  <div class="v2-muted" style="font-size:12px;margin-top:3px">现任：${escapeHtml(s.holder_name_zh || '空缺')}</div>
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                  ${houses.slice(0, 3).map((h) => `
                    <button type="button" class="v2-btn v2-btn-xs"
                      data-soc-appoint-kind="minister" data-soc-appoint-seat="${escapeHtml(s.seat_id)}"
                      data-soc-appoint-hkind="noble_house" data-soc-appoint-hid="${escapeHtml(h.id)}">
                      任 ${escapeHtml(h.name)}
                    </button>
                  `).join('')}
                  ${notables.slice(0, 2).map((n) => `
                    <button type="button" class="v2-btn v2-btn-xs"
                      data-soc-appoint-kind="minister" data-soc-appoint-seat="${escapeHtml(s.seat_id)}"
                      data-soc-appoint-hkind="notable" data-soc-appoint-hid="${escapeHtml(n.id)}">
                      任 ${escapeHtml(n.name_zh)}
                    </button>
                  `).join('')}
                  <button type="button" class="v2-btn v2-btn-xs v2-btn-warn"
                    data-soc-appoint-kind="minister" data-soc-appoint-seat="${escapeHtml(s.seat_id)}"
                    data-soc-appoint-hkind="crown">朕亲兼</button>
                </div>
              </div>
            `).join('')}
          </div>
        `}
      </div>

      <!-- 3. Zero-Popup Autocracy Standing Risk Board & Contingency Rules -->
      <div class="v2-grid-2" style="gap:10px">
        <div class="v2-card" data-morph-key="soc-telemetry-risk">
          <div class="v2-card-title"><span>📡 奏报失真与常设短缺风险板（零弹窗设计）</span></div>
          <div class="v2-col" style="gap:6px;font-size:12px">
            ${planets.map((p) => {
              const t = p.telemetry;
              if (!t) return '';
              return `
                <div class="v2-between" style="padding:4px 0;border-bottom:1px solid rgba(148,163,184,0.12)">
                  <span><strong>${escapeHtml(p.planet_name)}</strong>（${escapeHtml(TELEMETRY_SOURCE_ZH[t.source] || t.source || '奏报')}）</span>
                  <span>
                    滞后 ${num(t.lag_months)} 月 · 报动荡 ${fmtBp(t.reported_unrest_bp)}
                    ${t.sycophancy_masked ? ' <span class="v2-pill v2-pill-warn">🎭 报喜不报忧</span>' : ''}
                  </span>
                </div>
              `;
            }).join('') || '<div class="v2-muted">尚无月度奏报。</div>'}
            ${cases.length > 0 ? `
              <div style="margin-top:6px">
                <strong>待处置短缺案 (${cases.length})：</strong>
                ${cases.map((sc) => `<span class="v2-pill v2-pill-danger" style="margin:2px">${escapeHtml(planetNameById[sc.planet_id] || sc.planet_id)} 缺 ${escapeHtml(COMMODITY_ZH[sc.resource_id] || sc.resource_id)} (${fmtBp(sc.shortage_bp)})</span>`).join('')}
              </div>
            ` : ''}
          </div>
        </div>

        <form class="v2-card" data-soc-form="contingency" data-morph-key="soc-form-contingency">
          <div class="v2-card-title"><span>⚙ 常设物资短缺应急预案（零弹窗自动托底）</span></div>
          <div class="v2-col" style="gap:7px">
            <div class="v2-row" style="gap:6px">
              <label class="v2-label" style="width:85px">槽位(0-2)
                <input name="rule_index" type="number" min="0" max="2" value="0" class="v2-input">
              </label>
              <label class="v2-label" style="flex:1">监控物资
                <select name="commodity_id" class="v2-input">
                  <option value="food">战略粮食</option>
                  <option value="energy">能源电池</option>
                  <option value="machinery">重型机械</option>
                  <option value="armaments">军工武备</option>
                  <option value="cultural_media">典籍星媒</option>
                </select>
              </label>
            </div>
            <div class="v2-row" style="gap:6px">
              <label class="v2-label" style="flex:1">触发短缺阈值 (bp)
                <input name="threshold_shortage_bp" type="number" min="500" max="8000" value="1500" class="v2-input">
              </label>
              <label class="v2-label" style="flex:1">月支出上限 (Cr)
                <input name="max_monthly_spend_cr" type="number" min="10" max="2000" value="120" class="v2-input">
              </label>
            </div>
            <button type="submit" class="v2-btn v2-btn-primary">保存应急规则</button>
            ${rules.length > 0 ? `<div class="v2-muted" style="font-size:11.5px">已设规则：${rules.map((r) => `#${r.rule_index} ${COMMODITY_ZH[r.commodity_id] || r.commodity_id}>=${fmtBp(r.threshold_shortage_bp)}`).join(' · ')}</div>` : ''}
          </div>
        </form>
      </div>
    </div>
  `;
}

function renderCompactSubTab(soc, view, uiState) {
  const active = soc.active_compact;
  const eq = soc.equity_summary || {};
  const houses = Array.isArray(view?.governance?.houses) ? view.governance.houses : [];

  return `
    <div class="v2-col" style="gap:12px" data-morph-key="soc-sub-compact">
      <div class="v2-card" data-morph-key="soc-compact-status">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <div>
            <div class="v2-card-title" style="margin-bottom:4px"><span>👑 凡尔赛式《首都特许与封地专营契约》</span></div>
            <div class="v2-muted" style="font-size:12px">${escapeHtml(soc.active_compact_summary_zh || '当前无生效契约')}</div>
            <div class="v2-row" style="gap:6px;margin-top:6px;flex-wrap:wrap">
              <span class="v2-pill v2-mono">首都优先股分红账本：${num(eq.total_books)} 家</span>
              <span class="v2-pill v2-pill-gold v2-mono">生效优先股凭证：${num(eq.active_compact_claims)} 笔 (${fmtBp(eq.total_compact_residual_bp)})</span>
              <span class="v2-pill v2-mono">单企分红池上限：${fmtBp(eq.max_preferred_pool_bp || 4500)}</span>
            </div>
          </div>
          ${active && active.active ? `
            <button type="button" class="v2-btn v2-btn-danger" data-soc-terminate-compact="${escapeHtml(active.compact_id)}">撕毁/提前终止契约</button>
          ` : ''}
        </div>
      </div>

      <form class="v2-card" data-soc-form="compact" data-morph-key="soc-form-compact">
        <div class="v2-card-title"><span>📜 拟定新首都特许契约（贵族与总督按自身长期收益独立表决是否签字）</span></div>
        <div class="v2-col" style="gap:8px">
          <div class="v2-row" style="gap:10px;flex-wrap:wrap;font-size:12.5px">
            <span>首都专营锁定行业：</span>
            ${['hi_tech', 'machine_works', 'ordnance_works', 'ai_compute', 'luxury_atelier'].map((sec) => `
              <label style="display:flex;align-items:center;gap:4px">
                <input type="checkbox" name="monopoly_sectors" value="${sec}" ${sec === 'hi_tech' || sec === 'ordnance_works' ? 'checked' : ''}>
                ${escapeHtml(SECTOR_ZH[sec] || sec)}
              </label>
            `).join('')}
          </div>
          <div class="v2-grid-2" style="gap:8px">
            <label class="v2-label">首都优先分红池上限（万分点，上限 4500 即 45%）
              <input name="preferred_pool_cap_bp" type="number" min="500" max="4500" value="3000" class="v2-input">
            </label>
            <label class="v2-label">总督外运原料回扣（万分点，上限 2500 即 25%）
              <input name="governor_rebate_bp" type="number" min="0" max="2500" value="1200" class="v2-input">
            </label>
            <label class="v2-label">每位受邀贵族优先股配额（万分点，如 1000 = 10%）
              <input name="invite_residual_bp" type="number" min="200" max="2500" value="1000" class="v2-input">
            </label>
            <label class="v2-label">12 月分期履约安家补贴 (Cr) &amp; 契约期 (月)
              <div class="v2-row" style="gap:6px">
                <input name="sweetener_cr" type="number" min="0" max="2000" value="120" class="v2-input" style="width:55%">
                <input name="expiry_months" type="number" min="24" max="120" value="60" class="v2-input" style="width:45%">
              </div>
            </label>
          </div>
          <div class="v2-row" style="gap:14px;font-size:12.5px;flex-wrap:wrap">
            <label><input type="checkbox" name="periphery_labor_attachment" checked> 锁定边疆劳工迁徙</label>
            <label><input type="checkbox" name="customs_ideology_quarantine"> 边疆海关典籍思潮隔离</label>
            <span class="v2-muted">自动邀请全部忠诚世袭贵族 (${houses.length} 家)</span>
          </div>
          <div class="v2-row" style="gap:8px;flex-wrap:wrap">
            <button type="button" class="v2-btn" data-soc-action="preview-compact">🧭 推演公开接受粗区间</button>
            <button type="submit" class="v2-btn v2-btn-primary">📜 正式颁布首都特许契约</button>
          </div>
        </div>
      </form>

      ${renderDiagnosticCardHtml(uiState.compactPreviewResult, 'compact')}
    </div>
  `;
}

function renderWingsSubTab(soc) {
  const w = soc.wings || {};
  const notables = Array.isArray(w.notable_pool) ? w.notable_pool : [];
  const ecc = w.ecclesiastical_seat || { kind: 'vacant' };
  const lSeats = w.laureate_seats || {};

  const seatLabel = (st) => {
    if (!st || st.kind === 'vacant') return '<span class="v2-muted">空缺</span>';
    if (st.kind === 'self_held_crown') return '<span class="v2-pill v2-pill-gold">👑 朕亲自兼任</span>';
    return `<span class="v2-pill v2-pill-good">⭐ ${escapeHtml(st.name_zh || st.char_id)} (才华 ${fmtBp(st.skill_bp)})</span>`;
  };

  return `
    <div class="v2-col" style="gap:12px" data-morph-key="soc-sub-wings">
      <!-- Sovereign Grand Title & Great Dictator Telemetry -->
      <div class="v2-card" data-morph-key="soc-wings-title" style="border-color:rgba(245,158,11,0.45)">
        <div class="v2-card-title">
          <span>👑 当前帝国御号（外交与国家垄断公司页眉同步公示）</span>
          <span class="v2-pill v2-pill-gold">自封荣誉数：${num(w.self_held_title_count)}</span>
        </div>
        <div style="font-size:15px;font-weight:700;color:#fef08a;margin:4px 0 8px">
          「${escapeHtml(soc.sovereign_grand_title_zh)}」
        </div>
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;font-size:12px">
          <span class="v2-pill">社会反响模式：${escapeHtml(SELF_CROWN_MODE_ZH[w.last_self_crown_mode] || w.last_self_crown_mode || '常规礼仪')}</span>
          <span class="v2-pill ${num(w.cumulative_brain_drain_persons) > 0 ? 'v2-pill-danger' : ''}">高识字学者累计外流：${fmtPop(w.cumulative_brain_drain_persons)} 人</span>
          <span class="v2-muted">低识字率下引发贵族高价竞购御作；高识字率下触发讽刺潮与真实自然人学者外流通商邻国！</span>
        </div>
      </div>

      <!-- 1. Sanctum Ecclesiastical Wing -->
      <div class="v2-card" data-morph-key="soc-sanctum-wing">
        <div class="v2-card-title">
          <span>⛪ 星域圣殿宗座</span>
          ${w.living_deity_proclaimed ? '<span class="v2-pill v2-pill-danger">⚡ 朕即人民活体真神（战败/饥荒将引爆 L1 幻灭危机）</span>' : ''}
        </div>
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <div>现任大祭司：${seatLabel(ecc)}</div>
          <div class="v2-row" style="gap:6px;flex-wrap:wrap">
            ${notables.slice(0, 3).map((n) => `
              <button type="button" class="v2-btn v2-btn-xs"
                data-soc-appoint-kind="prelate" data-soc-appoint-seat="prelate"
                data-soc-appoint-hkind="notable" data-soc-appoint-hid="${escapeHtml(n.id)}">
                立 ${escapeHtml(n.name_zh)} 为独立大祭司
              </button>
            `).join('')}
            <button type="button" class="v2-btn v2-btn-xs v2-btn-warn"
              data-soc-appoint-kind="prelate" data-soc-appoint-seat="prelate" data-soc-appoint-hkind="crown">
              👑 政教合一（朕兼大祭司）
            </button>
            <button type="button" class="v2-btn v2-btn-xs v2-btn-danger"
              data-soc-appoint-kind="prelate" data-soc-appoint-seat="prelate" data-soc-appoint-hkind="living_deity">
              ⚡ 宣称「朕即人民活神」
            </button>
          </div>
        </div>
      </div>

      <!-- 2. Hall of Laureates -->
      <div class="v2-card" data-morph-key="soc-laureates-wing">
        <div class="v2-card-title"><span>🎭 桂冠荣誉殿堂（名人表率 / 《大独裁者》式自封全桂冠）</span></div>
        <div class="v2-col" style="gap:8px">
          ${LAUREATE_META.map((m) => {
            const st = lSeats[m.id];
            return `
              <div class="v2-between" style="padding:8px;border:1px solid rgba(148,163,184,0.2);border-radius:6px;flex-wrap:wrap;gap:8px" data-morph-key="soc-laur-${m.id}">
                <div>
                  <strong>${escapeHtml(m.label)}</strong>
                  <span class="v2-muted" style="font-size:11.5px;margin-left:6px">${escapeHtml(m.hint)}</span>
                  <div style="margin-top:4px">${seatLabel(st)}</div>
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                  ${notables.slice(0, 2).map((n) => `
                    <button type="button" class="v2-btn v2-btn-xs"
                      data-soc-appoint-kind="laureate" data-soc-appoint-seat="${m.id}"
                      data-soc-appoint-hkind="notable" data-soc-appoint-hid="${escapeHtml(n.id)}">
                      授 ${escapeHtml(n.name_zh)}
                    </button>
                  `).join('')}
                  <button type="button" class="v2-btn v2-btn-xs v2-btn-gold"
                    data-soc-appoint-kind="laureate" data-soc-appoint-seat="${m.id}" data-soc-appoint-hkind="crown">
                    👑 朕亲自兼任
                  </button>
                  <button type="button" class="v2-btn v2-btn-xs"
                    data-soc-appoint-kind="laureate" data-soc-appoint-seat="${m.id}" data-soc-appoint-hkind="vacant">
                    空缺
                  </button>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      </div>
    </div>
  `;
}

function renderAscensionSubTab(soc) {
  const routes = Object.values(soc.ascension_routes || {});
  return `
    <div class="v2-col" style="gap:10px" data-morph-key="soc-sub-ascension">
      <div class="v2-card">
        <div class="v2-card-title">
          <span>✨ 跨层思潮共振 · 文明飞升相变征兆与深空危机反噬</span>
          <span class="v2-muted" style="font-size:11.5px">极化飞升将因果引动统一野生势力导演（硅铸/绿皮/织星/逆潮）</span>
        </div>
        ${routes.length === 0 ? '<div class="v2-empty">尚未观测到显著飞升相变信号（随四层思潮与巨企前沿演进自动浮现）。</div>' : `
          <div class="v2-grid-2" style="gap:10px">
            ${routes.map((r) => `
              <div class="v2-card" style="margin:0;border-color:${r.eligible ? 'rgba(56,189,248,0.55)' : 'rgba(148,163,184,0.22)'}" data-morph-key="soc-asc-${escapeHtml(r.route_id)}">
                <div class="v2-between" style="margin-bottom:6px">
                  <strong>${escapeHtml(r.label_zh || r.route_id)}</strong>
                  <span class="v2-pill ${r.eligible ? 'v2-pill-cyan' : ''}">${r.eligible ? '相变就绪' : escapeHtml(CRISIS_STAGE_ZH[r.crisis_stage] || r.crisis_stage || '潜伏孕育')}</span>
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap;font-size:12px">
                  <span class="v2-pill v2-mono">跨层共振：${num(r.covered_layers)}/3</span>
                  <span class="v2-pill v2-mono">累积强度：${fmtBp(r.tag_coverage_bp)}</span>
                  <span class="v2-pill v2-mono">物质承载：${fmtBp(r.material_coverage_bp)}</span>
                  <span class="v2-pill v2-mono">持续：${num(r.sustained_months)}月</span>
                  <span class="v2-pill ${num(r.blowback_pressure_bp) >= 4000 ? 'v2-pill-danger' : 'v2-pill-warn'} v2-mono">反噬压：${fmtBp(r.blowback_pressure_bp)}</span>
                </div>
                ${Array.isArray(r.blockers_zh) && r.blockers_zh.length > 0 ? `
                  <div class="v2-muted" style="font-size:11.5px;margin-top:6px">未满足条件：${escapeHtml(r.blockers_zh.join('；'))}</div>
                ` : ''}
              </div>
            `).join('')}
          </div>
        `}
      </div>
    </div>
  `;
}

export function renderLordSocietyTabHtml(view, uiState, { art = 'assets/lord_council.jpg', helpOpen = false } = {}) {
  const soc = view?.society;
  if (!soc || !soc.is_lord_view) {
    return '<div class="v2-card"><div class="v2-empty">正在等待社会科学与皇家商议厅数据...</div></div>';
  }
  const activeSub = uiState?.subTab || 'academy';

  let bodyHtml = '';
  if (activeSub === 'academy') bodyHtml = renderAcademySubTab(soc, uiState);
  else if (activeSub === 'council') bodyHtml = renderCouncilSubTab(soc, view);
  else if (activeSub === 'compact') bodyHtml = renderCompactSubTab(soc, view, uiState);
  else if (activeSub === 'wings') bodyHtml = renderWingsSubTab(soc);
  else if (activeSub === 'ascension') bodyHtml = renderAscensionSubTab(soc);

  return `
    <div class="v2-col" style="gap:12px" data-morph-key="lord-society-root">
      <div class="v2-chamber-stage" data-morph-key="stage-society" style="background-image:url('${escapeHtml(art)}');background-size:cover;background-position:center 35%">
        <img class="v2-chamber-art" src="${escapeHtml(art)}" alt="帝国社会科学院与皇家商议厅" decoding="sync">
        <div class="v2-chamber-scrim"></div>
        <div class="v2-chamber-top">
          <div class="v2-chamber-title-block">
            <div class="v2-chamber-kicker">IMPERIAL ACADEMY OF SOCIAL SCIENCES &amp; ROYAL COUNCIL</div>
            <h2>🏛 帝国社会科学院与皇家商议厅</h2>
          </div>
          <div class="v2-chamber-kpis">
            <span class="v2-pill v2-pill-gold">👑 ${escapeHtml(soc.sovereign_grand_title_zh)}</span>
            <span class="v2-pill v2-pill-cyan">政体：${escapeHtml(soc.emergent_regime_zh)}</span>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-toggle-help="society" title="展开或收起社科与商议厅玩法说明">${helpOpen ? '✕ 收起说明' : 'ⓘ 制度'}</button>
          </div>
        </div>
        ${helpOpen ? `
          <div class="v2-chamber-note">
            玩法指引：① 在「社科院与四层思潮」派调查团发现民间火种，先用四色诊断卡看清收益与阶层抵制，再通过局部试点和物质引导改变社会风潮；② 在「皇家商议厅宪章」自由组合内阁、议会或独裁架构，权衡办事并发通道与权力让渡；③ 用「凡尔赛首都契约」把高端产业集中到首都并给贵族分红；④ 在「圣殿与桂冠殿堂」任命名人表率或体验把荣誉全归自己的大独裁者玩法；⑤ 跨层极化思潮最终会触发文明飞升与深空危机。
          </div>
        ` : ''}
        <div class="v2-chamber-bottom">
          <div class="v2-row" style="gap:6px;flex-wrap:wrap">
            ${SUB_TABS.map((t) => `
              <button type="button" class="v2-btn v2-btn-sm ${activeSub === t.id ? 'v2-btn-primary' : ''}" data-soc-subtab="${t.id}">
                ${escapeHtml(t.label)}
              </button>
            `).join('')}
          </div>
        </div>
      </div>
      ${bodyHtml}
    </div>
  `;
}

async function fetchSocietyPreview(getRoomAuth, cmd, uiState, targetField, rerender) {
  const auth = getRoomAuth?.();
  const roomId = auth?.room_id || auth?.roomId;
  if (!roomId || !auth?.token) {
    uiState.previewError = '未获取房间鉴权信息，无法调用后端预演';
    rerender?.();
    return;
  }
  uiState.previewLoading = true;
  uiState.previewError = '';
  rerender?.();
  try {
    const res = await fetch('/api/v2/society.preview', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        room_id: roomId,
        token: auth.token,
        cmd,
        horizon_months: 6,
      }),
    });
    const data = await res.json();
    if (!res.ok || data.ok === false) {
      uiState.previewError = data.error_zh || '预演失败';
    } else {
      uiState[targetField] = data;
    }
  } catch (err) {
    uiState.previewError = String(err?.message || err);
  } finally {
    uiState.previewLoading = false;
    rerender?.();
  }
}

function buildCompactCmdFromForm(form, view) {
  const fd = new FormData(form);
  const sectors = fd.getAll('monopoly_sectors').map(String).filter(Boolean);
  const houses = Array.isArray(view?.governance?.houses) ? view.governance.houses : [];
  const resBp = Math.max(200, Math.min(2500, Math.round(num(fd.get('invite_residual_bp'), 1000))));
  const sweetener = Math.max(0, Math.round(num(fd.get('sweetener_cr'), 120)));
  const invites = houses.map((h) => ({
    beneficiary_kind: 'noble_house',
    target_id: h.id,
    residual_bp: resBp,
    priority_cap_bp: resBp,
    sweetener_cr: sweetener,
  }));
  return {
    type: 'offer_capital_compact',
    monopoly_sectors: sectors.length > 0 ? sectors : ['hi_tech'],
    preferred_pool_cap_bp: Math.max(500, Math.min(4500, Math.round(num(fd.get('preferred_pool_cap_bp'), 3000)))),
    governor_rebate_bp: Math.max(0, Math.min(2500, Math.round(num(fd.get('governor_rebate_bp'), 1200)))),
    periphery_labor_attachment: fd.get('periphery_labor_attachment') != null,
    customs_ideology_quarantine: fd.get('customs_ideology_quarantine') != null,
    invites,
    expiry_months: Math.max(24, Math.min(120, Math.round(num(fd.get('expiry_months'), 60)))),
  };
}

export function handleLordSocietyUiClick(btn, stageEl, { sendCmd, getView, getRoomAuth, uiState, rerender }) {
  if (btn.dataset.socSubtab) {
    uiState.subTab = btn.dataset.socSubtab;
    rerender?.();
    return true;
  }
  if (btn.dataset.socMediaPlanet) {
    sendCmd?.({
      type: 'set_civic_line_directive',
      planet_id: btn.dataset.socMediaPlanet,
      cultural_media_share_bp: Math.round(num(btn.dataset.socMediaBp, 0)),
    });
    return true;
  }
  if (btn.dataset.socCancelPilot) {
    sendCmd?.({ type: 'cancel_social_pilot', pilot_id: btn.dataset.socCancelPilot });
    return true;
  }
  if (btn.dataset.socTerminateCompact) {
    sendCmd?.({ type: 'terminate_capital_compact', compact_id: btn.dataset.socTerminateCompact });
    return true;
  }
  if (btn.dataset.socQuickCmd) {
    let args = {};
    try {
      args = JSON.parse(btn.dataset.socQuickArgs || '{}');
    } catch {}
    sendCmd?.({ type: btn.dataset.socQuickCmd, ...args });
    return true;
  }
  if (btn.dataset.socCharterPreset) {
    const preset = CHARTER_PRESETS[btn.dataset.socCharterPreset];
    if (preset) {
      const force = Boolean(stageEl.querySelector('#socForceOverrideCheck')?.checked);
      sendCmd?.({
        type: 'amend_council_charter',
        charter: preset,
        force_override: force,
      });
    }
    return true;
  }
  if (btn.dataset.socAppointKind) {
    sendCmd?.({
      type: 'appoint_council_seat',
      seat_kind: btn.dataset.socAppointKind,
      seat_id: btn.dataset.socAppointSeat || '',
      holder_kind: btn.dataset.socAppointHkind || 'vacant',
      holder_id: btn.dataset.socAppointHid || null,
    });
    return true;
  }
  if (btn.dataset.socAction === 'preview-pilot') {
    const form = btn.closest('form');
    if (form) {
      const fd = new FormData(form);
      const cmd = {
        type: 'start_social_pilot',
        version_id: String(fd.get('version_id') || 'l2_night_school_craft'),
        treatment_planet_id: String(fd.get('treatment_planet_id') || ''),
        mode: String(fd.get('mode') || 'within_planet_cohort_split'),
        control_planet_id: null,
        budget_cr: Math.max(40, Math.round(num(fd.get('budget_cr'), 140))),
        months: Math.max(2, Math.min(6, Math.round(num(fd.get('months'), 4)))),
      };
      fetchSocietyPreview(getRoomAuth, cmd, uiState, 'previewResult', rerender);
    }
    return true;
  }
  if (btn.dataset.socAction === 'preview-compact') {
    const form = btn.closest('form');
    if (form) {
      const cmd = buildCompactCmdFromForm(form, getView?.());
      fetchSocietyPreview(getRoomAuth, cmd, uiState, 'compactPreviewResult', rerender);
    }
    return true;
  }
  return false;
}

export function handleLordSocietyUiSubmit(form, { sendCmd, getView }) {
  const kind = form?.dataset?.socForm;
  if (!kind) return false;
  const fd = new FormData(form);
  if (kind === 'survey') {
    sendCmd?.({
      type: 'launch_social_survey',
      target_kind: 'domestic_planet',
      target_id: String(fd.get('target_id') || ''),
      focus_strata: ['unskilled', 'skilled'],
      budget_cr: Math.max(20, Math.min(2000, Math.round(num(fd.get('budget_cr'), 80)))),
    });
    return true;
  }
  if (kind === 'register_version') {
    const amend = String(fd.get('amendment_id') || '').trim();
    sendCmd?.({
      type: 'register_practice_version',
      base_practice_id: String(fd.get('base_practice_id') || 'l2_night_school_craft'),
      amendments: amend ? [amend] : [],
    });
    return true;
  }
  if (kind === 'pilot') {
    sendCmd?.({
      type: 'start_social_pilot',
      version_id: String(fd.get('version_id') || 'l2_night_school_craft'),
      treatment_planet_id: String(fd.get('treatment_planet_id') || ''),
      mode: String(fd.get('mode') || 'within_planet_cohort_split'),
      control_planet_id: null,
      budget_cr: Math.max(40, Math.round(num(fd.get('budget_cr'), 140))),
      months: Math.max(2, Math.min(6, Math.round(num(fd.get('months'), 4)))),
    });
    return true;
  }
  if (kind === 'steering') {
    sendCmd?.({
      type: 'set_social_steering',
      version_id: String(fd.get('version_id') || 'l2_night_school_craft'),
      posture: String(fd.get('posture') || 'catalyze'),
      scope_kind: String(fd.get('scope_kind') || 'empire_wide'),
      scope_planet_id: null,
      monthly_budget_cap_cr: Math.max(0, Math.round(num(fd.get('monthly_budget_cap_cr'), 40))),
    });
    return true;
  }
  if (kind === 'contingency') {
    sendCmd?.({
      type: 'set_contingency_rule',
      rule_index: Math.max(0, Math.min(2, Math.round(num(fd.get('rule_index'), 0)))),
      commodity_id: String(fd.get('commodity_id') || 'food'),
      threshold_shortage_bp: Math.max(500, Math.min(8000, Math.round(num(fd.get('threshold_shortage_bp'), 1500)))),
      max_monthly_spend_cr: Math.max(10, Math.round(num(fd.get('max_monthly_spend_cr'), 120))),
      enabled: true,
    });
    return true;
  }
  if (kind === 'compact') {
    sendCmd?.(buildCompactCmdFromForm(form, getView?.()));
    return true;
  }
  return false;
}
