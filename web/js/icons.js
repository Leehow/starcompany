/**
 * StarCompany Aerospace Vector Icon Set
 * Crisp 1.65px geometric SVG icons (Lucide/IXION-inspired, zero external CDN dependencies).
 */

const SVG_NS = 'http://www.w3.org/2000/svg';

const PATHS = {
  dock: '<path d="M3 20h18"/><path d="M5 20V8l7-4 7 4v12"/><path d="M9 20v-6h6v6"/><path d="M9 10h6"/>',
  starmap: '<circle cx="12" cy="12" r="2.2"/><circle cx="5" cy="7" r="1.5"/><circle cx="19" cy="8" r="1.5"/><circle cx="17" cy="18" r="1.6"/><circle cx="6" cy="17" r="1.4"/><path d="M6.3 7.8 10.1 10.6M13.9 10.9 17.6 8.8M13.6 13.7 15.9 16.7M10.2 13.4 7.2 16"/>',
  blueprint: '<path d="M4 17 17 4l3 3L7 20H4v-3Z"/><path d="m14 7 3 3"/><path d="M3 7h4M3 11h2M13 20h7"/>',
  contracts: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M9 8h6M9 12h6M9 16h4"/>',
  supply: '<circle cx="6" cy="12" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M8.3 10.9 15.7 7.1M8.3 13.1 15.7 16.9"/>',
  rd: '<path d="M9 3h6M10 3v5.2L5.5 17a2.5 2.5 0 0 0 2.2 3.7h8.6a2.5 2.5 0 0 0 2.2-3.7L14 8.2V3"/><path d="M8.5 14h7"/>',
  ledger: '<path d="M4 19h16"/><path d="M7 16V10M12 16V6M17 16v-4"/>',
  events: '<path d="M12 3a7 7 0 0 1 7 7c0 3.5 1.2 5 2 6H3c.8-1 2-2.5 2-6a7 7 0 0 1 7-7Z"/><path d="M9.5 19a2.5 2.5 0 0 0 5 0"/>',
  ai: '<rect x="4" y="6" width="16" height="12" rx="2.5"/><path d="M9 12h.01M15 12h.01M9 15.5h6M12 3v3"/>',
  lobby: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="M16 17l5-5-5-5"/><path d="M21 12H9"/>',
  credits: '<polygon points="12 2 20 12 12 22 4 12"/><circle cx="12" cy="12" r="2.6"/>',
  energy: '<polygon points="13 2 4.5 13.5 11.5 13.5 11 22 19.5 10.5 12.5 10.5"/>',
  alloys: '<polygon points="12 2.5 20 7 20 17 12 21.5 4 17 4 7"/><path d="M12 12 20 7M12 12v9.5M12 12 4 7"/>',
  minerals: '<polygon points="12 3 19 9 16 20 8 20 5 9"/><path d="M5 9h14M12 3l-2.5 6L12 20l2.5-11Z"/>',
  goods: '<path d="M3 8.5 12 4l9 4.5-9 4.5-9-4.5Z"/><path d="M3 13.5 12 18l9-4.5"/><path d="M3 17.5 12 22l9-4.5"/>',
  shipyard: '<path d="M12 3v18"/><path d="M5 10h14"/><path d="M5 14a7 7 0 0 0 14 0"/>',
  play: '<polygon points="6 4 20 12 6 20" fill="currentColor" stroke="none"/>',
  pause: '<rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/>',
  theme: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M6.3 17.7l-1.4 1.4M19.1 4.9l-1.4 1.4"/>',
  snapshot: '<path d="M4 7a2 2 0 0 1 2-2h2l1.5-2h5L16 5h2a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7Z"/><circle cx="12" cy="12.5" r="3.5"/>',
  shield: '<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.4 7.5 9.5 4.4-1.1 7.5-4.9 7.5-9.5V6L12 3Z"/>',
  rocket: '<path d="M5 19c1.5-4 5-10 14-14-4 9-10 12.5-14 14Z"/><path d="M9 15l-4 1 1-4"/><circle cx="14.5" cy="9.5" r="1.5"/>',
  guide: '<path d="M12 3 2 8.5 12 14l10-5.5L12 3Z"/><path d="M6 11v5.2c0 1.4 2.7 2.8 6 2.8s6-1.4 6-2.8V11"/>',
  close: '<path d="M18 6 6 18M6 6l12 12"/>',
};

export function iconSvg(name, size = 16, cls = 'ui-ico') {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.75');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('class', cls);
  svg.innerHTML = PATHS[name] || PATHS.dock;
  return svg;
}

export function hydrateStaticIcons(root = document) {
  root.querySelectorAll('[data-icon]').forEach((slot) => {
    const name = slot.dataset.icon;
    const size = Number(slot.dataset.iconSize || 17);
    slot.replaceChildren(iconSvg(name, size));
  });
}
