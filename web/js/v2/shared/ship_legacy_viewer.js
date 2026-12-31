import { morphHtml } from '../../dom_morph.js';
import { esc } from '../ui/primitives.js';
import { facts } from '../ui/desk.js';
export function legacyBlueprintViewer(env, source) {
  return {
    render(v, canvas) {
      const bp = v.corp.blueprints.find((b) => b.id === source?.id);
      const components = new Map(v.corp.science?.components.map((c) => [c.id, c.name]));
      const slots = bp?.slots || bp?.bpDraft?.slots || [];
      morphHtml(
        canvas,
        `<h2>${esc(bp?.name || '档案已撤回')}</h2><ol>${slots.map((c) => `<li>${esc(components.get(c.component_id) || '未装配')}</li>`).join('')}</ol>`,
      );
      return {
        tools: '槽位蓝图 · 只读',
        library: '原始设计已归档。新建方案将保留这份档案。',
        telemetry: bp
          ? facts([
              ['额定舰员', bp.crew_nominal],
              ['预估造价 / Cr', bp.estimated_cost],
              ['可靠性 / bp', bp.reliability_bp],
              ['建造工时', bp.labor_hours],
              ['火力', bp.firepower_milli],
            ])
          : '',
      };
    },
  };
}
