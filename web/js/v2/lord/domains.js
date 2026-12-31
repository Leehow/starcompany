export function lordDockIconSvg(kind) {
  const paths = {
    map: '<circle cx="12" cy="12" r="2.2"/><circle cx="5" cy="7" r="1.5"/><circle cx="19" cy="8" r="1.5"/><circle cx="17" cy="18" r="1.6"/><circle cx="6" cy="17" r="1.4"/><path d="M6.4 7.8 10.1 10.6M13.9 10.9 17.6 8.8M13.6 13.7 15.9 16.7M10.2 13.4 7.2 16"/>',
    planets:
      '<circle cx="12" cy="12" r="6.5"/><ellipse cx="12" cy="12" rx="10.5" ry="3.4" transform="rotate(-18 12 12)"/><path d="M9 14v-3h2v3M13 14v-5h2v5"/>',
    court: '<path d="M3 18h18l-1.5-9-4.5 3.5L12 5l-3 7.5L4.5 9 3 18Z"/><path d="M5 21h14"/>',
    ideology:
      '<circle cx="12" cy="12" r="9"/><path d="M12 1v22M2 15l10-11 10 11-10 5Z"/><ellipse cx="12" cy="12" rx="11" ry="4" transform="rotate(-28 12 12)"/>',
    council:
      '<path d="M2 21h20M4 18h16M5 18v-6m5 6v-6m4 6v-6m5 6v-6M2 11h20M4 10a8 7 0 0 1 16 0M12 1v2M9 10q3-13 6 0"/>',
    treasury:
      '<path d="M12 3v18"/><path d="M5 7h14"/><path d="m7 7-3 6h6l-3-6Zm10 0-3 6h6l-3-6Z"/><path d="M8 21h8"/>',
    prices: '<path d="M3 19h18"/><path d="m4 15 5-5 4 3 7-7"/><path d="M16 6h4v4"/>',
    warroom:
      '<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.4 7.5 9.5 4.4-1.1 7.5-4.9 7.5-9.5V6L12 3Z"/><path d="m9 9 6 6M15 9l-6 6"/>',
    charter:
      '<path d="M6 3h10a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M8 8h8M8 12h8M8 16h4"/><circle cx="15.5" cy="16.5" r="2"/>',
    diplomacy:
      '<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"/>',
  };
  return `<svg viewBox="0 0 24 24" width="21" height="21" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.map}</svg>`;
}
export const lordDomains = [
  ['territory', '星海疆域', lordDockIconSvg('map')],
  ['court', '皇家朝廷', lordDockIconSvg('council')],
  ['doctrine', '社科思潮', lordDockIconSvg('ideology')],
  ['warroom', '军务战区', lordDockIconSvg('warroom')],
  ['diplomacy', '列强外交', lordDockIconSvg('diplomacy')],
  ['finance', '财政金融', lordDockIconSvg('treasury')],
];
