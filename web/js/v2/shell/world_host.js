import { createGalaxyV2Map } from '../../galaxy_v2_map.js';
export function worldHost(canvas, role, select, viewport) {
  let layer, selected, focusAfterResize;
  const map = createGalaxyV2Map(canvas, { role, viewport, onSelectSystem: (s) => select(s.id) });
  return {
    map,
    update(view, mode, id, locate = false) {
      map.update(view);
      if (mode !== layer) {
        map.setOverlay(mode === 'resources' ? 'polity' : mode);
        map.setChipMode(mode === 'resources' ? 'resources' : role === 'lord' ? 'imperial' : 'none');
        layer = mode;
      }
      if (id && selected !== id) {
        map.setSelected(id);
        selected = id;
      }
      if (locate && id) {
        cancelAnimationFrame(focusAfterResize);
        map.focusSystem(id);
        focusAfterResize = requestAnimationFrame(() => {
          if (selected === id) map.focusSystem(id);
        });
      }
    },
    dispose() {
      cancelAnimationFrame(focusAfterResize);
      map.destroy();
    },
  };
}
