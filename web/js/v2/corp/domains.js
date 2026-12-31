export function corpDockIconSvg(kind) {
  const paths = {
    starmap:
      '<circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="6" r="2.2"/><circle cx="17" cy="17" r="1.8"/><path d="M7.8 16.2 16.2 7.8M8.2 17.8l7-.6"/>',
    shipyard: '<path d="M3 20h18"/><path d="M5 20V8l7-4 7 4v12"/><path d="M9 20v-6h6v6"/><path d="M9 10h6"/>',
    science:
      '<circle cx="12" cy="12" r="2.2"/><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(30 12 12)"/><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(-30 12 12)"/>',
    blueprints: '<path d="M4 17 17 4l3 3L7 20H4v-3Z"/><path d="m14 7 3 3"/><path d="M3 7h4M3 11h2M13 20h7"/>',
    orders: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M9 8h6M9 12h6M9 16h4"/>',
    supply:
      '<rect x="2" y="7" width="13" height="10" rx="1.8"/><path d="M15 10h4l3 3v4h-7Z"/><circle cx="6.5" cy="18.5" r="1.7"/><circle cx="18.5" cy="18.5" r="1.7"/>',
    prices: '<path d="M3 19h18"/><path d="m4 15 5-5 4 3 7-7"/><path d="M16 6h4v4"/>',
    concessions: '<polygon points="12 3 20 8 17 20 7 20 4 8"/><path d="M4 8h16M12 3l-3 5 3 12 3-12Z"/>',
  };
  return `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.shipyard}</svg>`;
}

export const corpDomains = [
  ['starmap', '星区商路', corpDockIconSvg('starmap')],
  ['engineering', '工程研发', corpDockIconSvg('science')],
  ['ship_studio', '设计院', corpDockIconSvg('blueprints')],
  ['production', '船坞产线', corpDockIconSvg('shipyard')],
  ['contracts', '合约维保', corpDockIconSvg('orders')],
  ['finance', '财报实业', corpDockIconSvg('prices')],
];
