export const corpSteps = {
  science_budget: { tab: 'rd_design', section: 'focus' },
  prototype_bench: { tab: 'rd_design', section: 'laws_bench' },
  modular_blueprint: { tab: 'rd_design', section: 'blueprints' },
  workshop_supply: { tab: 'shipyard', section: 'component_workshops' },
  drydock_launch: { tab: 'shipyard', section: 'assembly_slipways', open: 'quote_entry' },
  patent_or_mine: { tab: 'starmap', section: 'mines' },
};
export const corpLesson = (view) => view.corp.tutorial;
export const corpProgress = (changes) => ({ type: 'update_corp_tutorial', claim_reward: false, ...changes });

// Translate legacy room copy only. Step IDs, tab aliases and completion still belong to the room.
export function corpGuideText(text = '') {
  return text
    .replaceAll('「研发蓝图 · 研发与专利」登记专利赚取月度版税', '「工程研发 · 探针与试车」注册专利，再到「工程研发 · 专利与供应商」挂牌收取版税')
    .replaceAll('研发蓝图 · 研发与专利', '工程研发 · 领域专注')
    .replaceAll('应用研发专注配置', '核定研发方向')
    .replaceAll('「探针与试车」', '「工程研发 · 探针与试车」')
    .replaceAll('研发蓝图 · 舰船蓝图设计', '设计院 · 立体甲板')
    .replaceAll('在蓝图设计院', '在设计院')
    .replaceAll('在「船厂产线」切换到「七大组件车间」子页', '前往「船坞产线 · 组件车间」')
    .replaceAll('「船厂产线」', '「船坞产线 · 总装船坞」')
    .replaceAll(
      '从已标绿的可立即开工蓝图里选一艘采矿船、货船或护卫舰点击「建造」，船厂会自动按单订料开工！',
      '打开「船坞核价」，选择定型蓝图并核对材料和报价，再点击「确认锁料并开工」。',
    )
    .replaceAll('星区商路 · 矿权拍卖与矿区', '星区商路 · 矿权与矿区');
}
