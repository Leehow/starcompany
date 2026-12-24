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
const style = `
dialog.nr{width:min(1040px,95vw);max-width:none;max-height:92dvh;margin:auto;padding:0;border:1px solid #a08351;border-radius:14px;overflow:auto;color:#ede9dc;background:#0b151e;box-shadow:0 32px 100px #000b;font:14px/1.55 system-ui,sans-serif;font-variant-numeric:tabular-nums;scrollbar-color:#61757b #101e28;color-scheme:dark}
.nr::backdrop{background:#02070de0;backdrop-filter:blur(5px)}
.nr *{box-sizing:border-box}
.nr header,.nr .nr-line,.nr .nr-title{display:flex;align-items:center;justify-content:space-between;gap:12px}
.nr header{padding:15px 24px;border-bottom:1px solid #aa945345;background:linear-gradient(110deg,#23374688,#14233133)}
.nr h2,.nr h3{font-family:"Songti SC","Noto Serif CJK SC",serif;color:#ffe5b2;font-weight:600;margin:0;letter-spacing:.09em;overflow-wrap:anywhere}
.nr h2{font-size:22px}.nr h3{font-size:29px}
.nr small,.nr .nr-sub{font-size:13px;color:#b0c3cc}
.nr button{color:inherit;cursor:pointer;border:1px solid #3b4e58;background:#14212b;font:inherit;border-radius:8px}
.nr button:hover{background:#243543;border-color:#c8aa71}
.nr button:focus-visible{outline:2px solid #7be0da;outline-offset:-3px}
.nr .nr-exit{font-size:23px;width:38px;height:38px;line-height:1;color:#ebd7ae}
.nr .nr-main{display:grid;grid-template-columns:minmax(295px,34%) minmax(0,1fr)}
.nr nav{display:block;padding:22px 16px;background:#0d1a24;border-right:1px solid #2d3c45;max-height:75dvh;overflow:auto}
.nr .nr-smallcaps{font-size:12px;letter-spacing:.17em;color:#dbbf86}
.nr .nr-family{display:grid;width:100%;grid-template-columns:54px 1fr;gap:11px;align-items:center;margin-top:12px;padding:12px 11px;text-align:left;overflow-wrap:anywhere}
.nr .nr-family[aria-pressed=true]{border-color:#d1ac6b;background:linear-gradient(110deg,#403a2b88,#1e3039);box-shadow:inset 3px 0 #eac785}
.nr .nr-family strong{font-size:16px;color:#f6e9cc}
.nr .nr-family small{display:block;margin:2px 0 6px}
.nr .nr-family .nr-line{flex-wrap:wrap;gap:4px;font-size:13px}
.nr .nr-avatar-wrap{position:relative;width:54px;height:54px;display:flex;align-items:center;justify-content:center}
.nr .nr-avatar-crest{position:absolute;right:-4px;bottom:-3px;width:22px;height:25px;filter:drop-shadow(0 2px 4px #000c)}
.nr .nr-gain{color:#86e2cb}.nr .nr-loss{color:#ffa490}
.nr .nr-star{position:relative;isolation:isolate;overflow:hidden;background:radial-gradient(ellipse at 85% 30%,#27505b99,transparent 65%),linear-gradient(135deg,#192c38,#0d1926);padding:22px 24px;display:flex;align-items:center;gap:18px}
.nr .nr-stars{position:absolute;inset:0;z-index:-1;width:100%;height:100%}
.nr .nr-star .nr-hero-portrait{width:92px;height:92px;flex-shrink:0;filter:drop-shadow(0 6px 14px #000a)}
.nr .nr-star .nr-hero-crest{margin-left:auto;width:54px;flex-shrink:0;filter:drop-shadow(1px 5px 8px #0009)}
.nr .nr-head-line{display:flex;align-items:center;flex-wrap:wrap;gap:8px;margin-top:6px}
.nr .nr-pill{display:inline-block;border:1px solid #72999380;border-radius:5px;padding:2px 8px;background:#11302e;color:#b5e7d9;font-size:12px}
.nr .nr-pill.nr-free{color:#f5d496;border-color:#a68856;background:#372f21}
.nr .nr-body{padding:0 24px 20px;overflow-wrap:anywhere}
.nr .nr-stats{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));border-bottom:1px solid #344752;padding:18px 0;gap:12px}
.nr .nr-stats b{font-size:clamp(16px,2vw,22px);font-weight:520;display:block}
.nr .nr-label{display:block;color:#aac0c9;font-size:13px;margin-bottom:4px}
.nr .nr-section{font-size:15px;font-weight:600;color:#e2c891;margin:19px 0 8px;letter-spacing:.08em}
.nr .nr-ledger{display:grid;grid-template-columns:1fr 1fr;gap:0 25px}
.nr .nr-ledger .nr-line{border-bottom:1px solid #30404b;padding:8px 0}
.nr .nr-ledger .nr-line>span:first-child{color:#b9cbd2}
.nr .nr-history{display:flex;align-items:center;gap:6px;overflow:auto;margin-top:10px;padding-bottom:6px}
.nr .nr-history>span{padding:7px 10px;white-space:nowrap;border-radius:5px;background:#1b2a34}
.nr .nr-note{margin:16px 0 0;font-size:13px;line-height:1.75;padding:10px 14px;border-left:2px solid #be9c5c;background:#dabb8310;color:#d7cbb3}
@media(max-width:720px){
.nr .nr-main{display:block}.nr header{padding:11px 14px}.nr nav{display:flex;padding:12px;gap:9px;overflow:auto;border:0;scroll-snap-type:x proximity}.nr nav>.nr-smallcaps{display:none}
.nr .nr-family{scroll-snap-align:center;min-width:min(240px,76vw);margin:0;grid-template-columns:44px 1fr;padding:9px}
.nr .nr-avatar-wrap{width:44px;height:44px}
.nr .nr-star{padding:14px;gap:12px}.nr .nr-star .nr-hero-portrait{width:68px;height:68px}.nr .nr-star .nr-hero-crest{width:40px}
.nr h2{font-size:18px}.nr h3{font-size:22px}.nr .nr-body{padding:0 14px 14px}.nr .nr-ledger{gap:0 14px}.nr .nr-ledger .nr-line{gap:5px}.nr .nr-stats{gap:6px}
.nr .nr-ledger .nr-line{flex-wrap:wrap}.nr .nr-stats b{font-size:15px}.nr .nr-label{font-size:12px}
}
`;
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
 ${h.detail?`<p class="nr-note">${esc(h.detail)}</p>`:''}</div></section>`;
}
export function createNobleRoll(){
 let dialog=null,selected=null,current=null;
 function close(){if(dialog){dialog.close();dialog.remove();}dialog=null;current=null;selected=null;}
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
   morphHtml(dialog,`<style>${style}</style><header><div class="nr-title"><h2 id="nr-heading">帝国贵族名册</h2><small>${houses.length} 家</small></div><button type="button" class="nr-exit" data-close-roll aria-label="关闭名册">×</button></header>
   ${h?`<div class="nr-main"><nav aria-label="贵族家族"><div class="nr-smallcaps">家族 · 首领与月收入</div>${cards}</nav>${ledger(h, govMap.get(h.id))}</div>`:'<p class="nr-note">暂无在册家族</p>'}`);
 }
 function open(view, houseId){
   if(houseId)selected=houseId;
   if(dialog){update(view);return;}
   const d=document.createElement('dialog');dialog=d;d.className='nr';d.dataset.nobleRoll='';d.setAttribute('aria-labelledby','nr-heading');
   d.onclick=e=>{if(e.target.closest('[data-close-roll]'))return close();const btn=e.target.closest('[data-house]');if(btn){selected=btn.dataset.house;update(current);btn.scrollIntoView({block:"nearest",inline:"center"});}};
   d.onclose=()=>{if(dialog===d)close();};
   document.body.appendChild(d);update(view);if(dialog)d.showModal();
 }
 return {open,update,close};
}
