// The roll reads the same signed monthly figures as the headless lord seat.
import { morphHtml } from './dom_morph.js';
import { portraitMedallionSvg } from './lord_art.js';
import { houseCrestColor, houseCrestSvg } from '../assets/planet/planet_heraldry.js';

const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({
  '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'
}[c]));
const money = new Intl.NumberFormat('zh-CN', {maximumFractionDigits:3});
const fmt = x => x == null ? '—' : money.format(x);
const delta = x => `<span class="${x < 0 ? 'nr-loss' : x > 0 ? 'nr-gain' : ''}">${x>0?'+':''}${fmt(x)}</span>`;

function noblePortraitProps(row, govHouse, size, instanceId) {
  const stance = String(govHouse?.stance_label || '').toLowerCase();
  const danger = stance === 'defiant' || stance === 'ultimatum' || stance === 'revolting';
  const gen1 = govHouse ? Number(govHouse.generation || 0) + 1 : Number(row.generation || 1);
  return {
    id: row.id,
    houseId: row.id,
    generation: gen1,
    headName: govHouse?.head_name || '',
    kind: 'noble',
    danger,
    color: govHouse?.crest_color || houseCrestColor(row.id),
    rank: row.rank,
    size,
    instanceId,
  };
}
const sky = `<svg aria-hidden="true" class="nr-stars" viewBox="0 0 690 155" preserveAspectRatio="xMaxYMid slice">
<g fill="#f4deac">${Array.from({length:96},(_,i)=>`<circle cx="${i*163%692}" cy="${(i*i*17+5*i+2)%155}" r="${i%6===0?1.1:.55}" opacity="${.2+i%4*.16}"/>`).join('')}</g>
<g transform="translate(555,94) rotate(-22)" stroke="#cfa665" fill="none" opacity=".5"><circle r="63"/><circle r="73" stroke-dasharray="1 6"/><ellipse rx="132" ry="28"/><ellipse rx="104" ry="94"/><circle cx="126" cy="9" r="4" fill="#ffda8e"/><path d="M0-53L5-5L45 0L5 5L0 53L-5 5L-45 0L-5-5Z"/></g></svg>`;
const line=(label,value)=>`<div class="nr-line"><span>${label}</span><span>${value}</span></div>`;
const stat=(label,value)=>`<div><span class="nr-label">${label}</span><b>${value}</b></div>`;
function ledger(h, govHouse){
 const stance = {loyal:'忠诚',restive:'躁动',defiant:'抗命',ultimatum:'最后通牒',revolting:'起兵'};
 const traits = [h.trait_hint, govHouse?.trait_hint, stance[govHouse?.stance_label], h.detail].filter(Boolean);

 const incomes=[['城市收入',h.urban],['农庄收入',h.farm],['上缴贡税',h.tribute],['股息',h.dividend],['特许收益',h.royalty],['实业收入',h.business]];
 if(h.parcel_income)incomes.push(['地租净收入',h.parcel_income]);
 const portrait = portraitMedallionSvg({
   ...noblePortraitProps(h, govHouse, 92, 'roll_hero_' + h.id),
   className: 'v2-portrait-medallion nr-hero-portrait',
 });
 const shield = houseCrestSvg(h.id, { size: 54, instanceId: 'roll-hero-crest-' + h.id, className: 'nr-hero-crest' });
 return `<section data-house-detail="${esc(h.id)}">
 <div class="nr-star">${sky}${portrait}<div>
 <span class="nr-smallcaps">${esc(h.rank)} · 第 ${esc(h.generation)} 代${govHouse?.head_name ? ' · 家主 ' + esc(govHouse.head_name) : ''}</span>
 <h3>${esc(h.name)}</h3>
 <div class="nr-head-line"><span class="nr-pill ${h.planet?'':'nr-free'}">${h.planet?'封地 · '+esc(h.planet):'尚未受封'}</span>${h.influence_bp!=null?`<span class="nr-pill">政治影响 ${(Number(h.influence_bp)/100).toFixed(1)}%</span>`:''}</div>
 </div>${shield}</div>
 <div class="nr-body"><div class="nr-stats">${stat('家族净资产',fmt(h.net_worth))}${stat('可用现金',fmt(h.cash))}${stat('月度收入',delta(h.monthly_income))}</div>
 <div class="nr-section">月度收支</div>
 <div class="nr-ledger">${incomes.map(([k,x])=>line(k,k==="上缴贡税"?(x>0?`<span class="nr-loss">−${fmt(x)}</span>`:fmt(x)):delta(x))).join('')}</div>
 <div class="nr-stats">${stat('地产估值',fmt(h.land_value))}${stat('企业数量',fmt(h.firm_count))}${stat('船厂持股',fmt(h.shares)+' 股')}</div>
 <div class="nr-line"><div class="nr-section">历月收入</div><small>由早至晚</small></div>
 <div class="nr-history">${h.history?.length?h.history.map(v=>`<span>${delta(v)}</span>`).join(''):'<small>等待首次月结</small>'}</div>
 ${traits.length ? `<p class="nr-note">家族特征 · ${traits.map(esc).join(' · ')}</p>` : ''}</div></section>`;
}
export function createNobleRoll(host,back){
 let dialog=null,selected=null,current=null;
 function close(){if(dialog){dialog.remove();}dialog=null;current=null;selected=null;}
 function update(view){
   if(!dialog)return;
   const houses=view?.fiscal?.exchange?.nobles;
   if(!Array.isArray(houses)){close();return;}
   current=view;
   const govMap=new Map();
   const govHouses=view?.governance?.houses;
   if(Array.isArray(govHouses))for(const g of govHouses)if(g?.id)govMap.set(g.id,g);
   else if(govHouses&&typeof govHouses==='object')for(const [k,g] of Object.entries(govHouses))if(g)govMap.set(g.id||k,g);
   const h=houses.find(x=>x.id===selected)||houses[0];selected=h?.id;
   const cards=houses.map(x=>{
     const gh=govMap.get(x.id);
     const portrait=portraitMedallionSvg(noblePortraitProps(x, gh, 50, 'roll_list_' + x.id));
     const miniCrest=houseCrestSvg(x.id, { size: 20, instanceId: 'roll-mini-' + x.id, className: 'nr-avatar-crest' });
     return `<button type="button" class="nr-family" data-house="${esc(x.id)}" aria-pressed="${x.id===selected}"><span class="nr-avatar-wrap">${portrait}${miniCrest}</span><span>
     <strong>${esc(x.name)}</strong><small>${gh?.head_name?esc(gh.head_name)+' · ':''}${esc(x.rank)} · ${esc(x.planet||'未受封')}</small>
     <span class="nr-line"><span>净资产 ${fmt(x.net_worth)}</span>${delta(x.monthly_income)}</span></span></button>`;
   }).join('');
   morphHtml(dialog,`<header><div class="nr-title"><h2 id="nr-heading">帝国贵族名册</h2><small>${houses.length} 家</small></div><button type="button" class="nr-exit" data-close-roll aria-label="关闭名册">×</button></header>
   ${h?`<div class="nr-main"><nav aria-label="贵族家族"><div class="nr-smallcaps">家族 · 首领与月收入</div>${cards}</nav>${ledger(h, govMap.get(h.id))}</div>`:'<p class="nr-note">暂无在册家族</p>'}`);
 }
 function open(view, houseId){
   if(houseId)selected=houseId;
   if(dialog){update(view);return;}
   const d=document.createElement('section');dialog=d;d.className='nr';d.dataset.nobleRoll='';d.setAttribute('aria-labelledby','nr-heading');
   d.onclick=e=>{if(e.target.closest('[data-close-roll]'))return back();const btn=e.target.closest('[data-house]');if(btn){selected=btn.dataset.house;update(current);btn.scrollIntoView({block:"nearest",inline:"center"});}};
   host.replaceChildren(d);update(view);
 }
 return {open,update,close};
}
