// IDs come from the active room's lord_tutorial.steps. Never mark a step done here.
export const lordSteps = {
  survey_frontier: { tab: 'map', pick: (s) => s.can_survey },
  claim_and_colonize: {
    tab: 'map',
    pick: (s, v) =>
      s.settle_quote?.can_settle ||
      (['visible', 'surveyed'].includes(s.visibility) &&
        s.uncolonized_habitable_count > 0 &&
        (!s.owner_polity || s.owner_polity === v.seat.polity_id)),
  },
  fiscal_and_concession: { tab: 'finance', section: 'fiscal' },
  charter_and_rfq: { tab: 'warroom', section: 'procurement' },
  warroom_sortie: { tab: 'warroom', section: 'army' },
  court_graduation: { tab: 'council', section: 'outer' },
};
export const lordLesson = (view) => view.lord_tutorial;
export const lordProgress = (changes) => ({
  type: 'update_lord_tutorial',
  mark_court_visited: false,
  claim_reward: false,
  ...changes,
});

export function lordGuideText(text = '') {
  return text
    .replaceAll('财政物价 · 财政财报与税政', '财政金融 · 国库与税关')
    .replaceAll('「行星建设」', '「行业企业」')
    .replaceAll('军务战区 · 军购招标', '军务战区 · 军购展厅')
    .replaceAll('军务战区 · 陆军与登陆', '军务战区 · 陆军与跳帮')
    .replaceAll('皇家议事厅内外廷', '皇家朝廷')
    .replaceAll('皇家议事厅 · 外廷', '皇家朝廷 · 封臣、贵族名册与审计')
    .replaceAll('「主体思想」', '「社科思潮 · 四层主体思想与政令」')
    .replaceAll('「内廷」', '「皇家朝廷 · 内廷与议会」');
}
