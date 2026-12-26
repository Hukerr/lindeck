import type { Plan, PlannedRoute } from "./planner";
import type { Ledger } from "./journey";

// A country has one play order, but each projection keeps its own map,
// tracking anchors and checkpoint. Never concatenate unlike coordinates.
export type Country = {id:string; title:string; plans:Plan[]; walks:PlannedRoute[]};
export const tunnel=90_025_500;
export const cellar=24961;
const companion=360_084_429;
const relics=[82674,82939,82938];

const groups=[
  ["蒙德与龙脊雪山","蒙德"],["璃月与层岩巨渊","璃月","地下矿区"],
  ["稻妻与渊下宫","稻妻","渊下宫"],["须弥","须弥"],
  ["枫丹与旧日之海","枫丹","旧日之海"],["纳塔与远古圣山","纳塔","远古圣山"],
  ["挪德卡莱与霜月","挪德卡莱","霜月"],["至冬","至冬"],
];
export function countries(plans:Plan[]):Country[] {
  const known=new Map(plans.filter(p=>p.collection).map(p=>[p.id,p]));
  return groups.flatMap(([title,...names])=>{
    const parts=names.map(n=>known.get("guide:"+n)).filter((p):p is Plan=>!!p);
    return parts.length ? [{title,id:"guide:"+names[0],plans:parts,walks:parts.map(p=>p.collection!)}] : [];
  });
}

export function totals(country:Country,log:Ledger) {
  const confirmed=new Set(log.confirmed),visited=new Set(log.visited);
  let total=0,checked=0,collected=0,pending=0;
  const remaining=country.walks.map(walk=>{
    let open=0;
    for (const p of walk.points) {
      total++;
      if (confirmed.has(p.id)) {
        if (p.script?.field==="check") checked++;
        else collected++;
      } else if (visited.has(p.id)) pending++;
      else open++;
    }
    return open;
  });
  return {total,collected,checked,pending,remaining,open:total-collected-checked-pending};
}

export type Handoff={to:string; label:string; hint:string; target?:number; optional?:boolean; quests?:string[]};
// Only the outward trip can need an unlock. Prioritize the quest that
// gets the player in, and keep chapters with identical titles separate.
const unlockQuests:Record<number,string[]>={
  7:["止水之潘","月浴之渊"],9:["巧瞒七星解磐键"],
  34:["佩特莉可的阴霾","水下夜想曲","雷穆利亚的最后一日"],
  36:["纳华钦之跃"],40:["望月·第一幕"],
};
const unlock:Record<number,string>={
  7:"完成「止水之潘」，从珊瑚宫的漩涡进入渊下宫，抵达蛇肠之路后确认。",
  9:"先做「巧瞒七星解磐键」，从巨渊之口进入地下矿区，切到矿区地图后确认。",
  34:"从佩特莉可镇跟「谐律上的咏叙诗」，经褪色古堡进旧日之海，切图后确认。",
  40:"在杜南纳深坑靠近雾灵渚新月神像，跟「望月」中的「先驱」到霜月。切到霜月地图后再确认。",
  36:"从天火之冠跟「纳华钦之跃」进入远古圣山。点亮地图后确认。",
};

// A return to Teyvat can be the very last reward, or an earlier open
// point on an old save. A visit doesn't prove that a key was collected.
export function handoff(country:Country,route:string,current:number,log:Ledger,passage:boolean,deferredSection?:string):Handoff|undefined {
  const [land,other]=country.walks;
  if (!other || (route!==land.id && route!==other.id)) return;
  const seen=new Set([...log.confirmed,...log.visited]);
  const open=land.points.filter(t=>!seen.has(t.id));
  const inside=other.points.some(t=>!seen.has(t.id));
  const map=other.mapId!;
  // A deferred ruin remains open for the return journey. It must not
  // prevent access to the mine, which is itself the way into the cellar.
  const nowOpen=map===9 && deferredSection ? open.filter(p=>p.sectionId!==deferredSection) : open;
  // On upgrades the old surface can already be complete apart from the
  // cellar. New pickups must not interrupt a trip through the barrel wall.
  const cellarOnly=map===9 && !seen.has(cellar) && nowOpen.every(p=>p.id===cellar || p.script?.pickupAfter!==undefined);
  if (route===land.id) {
    if (!inside) return;
    if (map===9 && log.cursor[land.id]===cellar && log.cursor[other.id] && seen.has(cellar) &&
        log.confirmed.includes(tunnel) && nowOpen.length && nowOpen.every(p=>p.script?.pickupAfter!==undefined))
      return {to:other.id,label:country.plans[1].nation,optional:true,
        hint:"切回地下矿区，接着密道前的断点跑。地表还有 "+nowOpen.length+" 处木匣和石堆，跑完矿区再补。"};
    const last=map===9 ? current===cellar && cellarOnly && !seen.has(tunnel) :
      map===36 && relics.includes(current) && open.every(t=>relics.includes(t.id)) && !seen.has(companion);
    if (nowOpen.length && !last) return;
    const back=map===9 && seen.has(tunnel);
    const hint=back ? "切回地下矿区，接着上次的断点继续。密室和九柱的记录都保留。" :
      map===36 && last ? "西遗迹要圣山的龙仆。先从天火之冠入山，切到远古圣山后确认。" : unlock[map];
    return {to:other.id,label:country.plans[1].nation,hint,quests:back ? undefined : unlockQuests[map]};
  }
  if (!open.length) return;
  const now=map===9 && passage && log.confirmed.includes(tunnel) && !seen.has(cellar);
  if (now) return {to:land.id,label:"天工峡密室",target:cellar,optional:inside,
    hint:"查第二把钥匙旁酒桶后的墙，穿过密道到天工峡。看到地表密室后确认。"};
  if (inside) return;
  const door=map===9 && (nowOpen[0]?.id===cellar || cellarOnly);
  return {to:land.id,label:country.plans[0].nation,target:door ? cellar : undefined,
    hint:door ? "回火药库第二把钥匙处，从酒桶后的密道到天工峡密室。到地表后确认。" :
      map===36 && open.every(t=>relics.includes(t.id)) ?
      "带上「曾是厄卡特尔之物」，切回提瓦特后确认，再去西遗迹。" :
      "切回提瓦特地图再确认。继续"+country.plans[0].nation+"还没走过的目标。"};
}
