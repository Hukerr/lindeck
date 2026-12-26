import type { Plan, PlannedPoint, PlannedRoute, Script, Target } from "./planner";
import type { Via } from "./checkpoints";

export type Stop = Script & { id:number; counter?:[number,number]; finish?:{x:number;y:number}; region?:string; repeat?:boolean; quality?:number; distance?:number };
export type ChapterData = {
  id:string; title:string; bvid:string; page:number; anchor:number; region?:string;
  origin?:{x:number;y:number;name:string}; note?:string; sourceNote?:string;
  unresolved?:{no:string;t?:number|null;counter?:[number,number];reason:string}[]; stops:Stop[];
};
type Oculi = Pick<ChapterData,"page"|"anchor"|"origin"|"note"|"title"> & { order:number[][] };

// The old video numbers and the atlas IDs are independent. Only the latter
// belong in the shared ledger. Each series has its own page and number sequence.
const series:Record<string,string> = {
  BV1cE4m197fY:"蒙德", BV1Ah41117hc:"璃月宝箱", BV13A4m1j7d8:"沉玉谷", BV1Df4y1i7jB:"岩神瞳", BV14Z421L7DN:"纳塔5.0",
  BV1zV411p7Y7:"稻妻2.0宝箱", BV16A411c7Pn:"稻妻2.1宝箱", BV1qU4y1w77W:"稻妻鹤观宝箱",
  BV143411e7Wk:"渊下宫宝箱", BV1NV411p7wp:"稻妻神瞳",
  BV1jt4y1n7Rd:"须弥3.0宝箱", BV1JP411E7fV:"须弥3.1宝箱", BV1mY4y1Z7Ku:"须弥3.4宝箱", BV1P24y1A7J4:"须弥3.6宝箱",
  BV1Cm4y1n7VS:"枫丹4.0宝箱", BV16z4y137cn:"枫丹4.1宝箱", BV1ww411x7rm:"枫丹4.2宝箱", BV1qH4y1A74y:"枫丹4.6宝箱",
  BV1gNZMYREG8:"纳塔5.5宝箱", BV1qprpBcEZN:"挪德卡莱月四宝箱", BV1PyxQ6sEbH:"至冬7.2宝箱",
};

export function reference(bvid:string, page:number, seconds?:number, until?:number) {
  const part = (series[bvid] ?? bvid)+" P"+page;
  if (seconds==null) return part;
  const clock=(t:number)=>String(Math.floor(t/60)).padStart(2,"0")+":"+String(t%60).padStart(2,"0");
  return part+" · "+clock(seconds)+(until!=null && until>seconds ? "–"+clock(until) : "");
}

// For a puzzle with several chests and one atlas ID, show the next numbered
// reward even on the approach. Only its final step writes the shared marker.
export function nextReward(script: Script, stage: number) {
  const reward=script.via?.find((v,i)=>i>=stage && v.t!=null);
  return reward ? {no:reward.name,t:reward.t} : script;
}

export function oculusChapters(rows:Oculi[], tips:Record<string,Omit<Script,"no"> & Pick<Stop,"finish">>): ChapterData[] {
  return rows.map(row=>({
    ...row, id:"geo-"+row.page, title:"岩神瞳 · "+row.title, bvid:"BV1Df4y1i7jB",
    stops:row.order.map(([n,id])=>({
      id, no:"岩神瞳 "+n, ...tips[id], manual:true,
      tip:tips[id]?.tip ?? row.note ?? "按标记接近，留意上下层和山洞入口。",
    })),
  }));
}

function requirePoint<T>(point:T|undefined, id:number) {
  if (!point) throw Error("找不到跟跑点位 "+id);
  return point;
}

// The atlas marks the icon. The player appears a short distance away.
// Only override guide warps with repeatable post-load fixes (example cuts
// below). Match exact coordinates, including explicitly scripted returns.
// Never change atlas pins, ordinary walk targets or the arrival radius.
const guideLandings:Record<string,[number,number]> = {
  "1254,897.5":[1247,885],          // 蒙德 P2 6s
  "756.5,46.5":[756,24],            // 蒙德 P12 6s
  "889,-483.5":[880,-515],          // 蒙德 P18 6s
  "-366,45.7":[-364,24],            // 蒙德 P30 9s
  "-513,63":[-498,64],              // 蒙德 P31 9s
  "-949.5,767":[-956,748],          // 蒙德 P41 201s
  "-1004,1056":[-1003,1036],        // 蒙德 P41 227s
  "-489.5,1706.5":[-495,1691],      // 蒙德 P41 346s
  "-76.5,2418.5":[-93,2410],        // 蒙德 P41 392s
  "-772.5,2449":[-777,2430],        // 蒙德 P41 547s
  "-1860.5,1155.5":[-1870,1129],    // 蒙德 P42 6s
  "-2549,1619":[-2544,1602],        // 蒙德 P42 224s
  "-2228,1572.5":[-2223,1556],      // 蒙德 P42 263s
  "-1930.5,1710":[-1932,1692],      // 蒙德 P42 382s
  "-560.5,1364.76":[-564,1349],     // 璃月宝箱 P7 3s
  "-269,1890":[-278,1877],          // 璃月宝箱 P15 3s
  "-1119.5,2844":[-1118,2822],      // 璃月宝箱 P21 3s
  "-998.5,2347":[-1011,2334],       // 璃月宝箱 P30 3s
  "-805,2196.5":[-806,2179],        // 璃月宝箱 P33 3s
  "-1083,1790.5":[-1091,1771],      // 璃月宝箱 P37 3s
  "-1554.5,548":[-1552,524],        // 璃月宝箱 P47 3s
  "-1289,567":[-1297,555],          // 璃月宝箱 P48 3s
  "-2181.5,1498":[-2182,1482],      // 璃月宝箱 P61 213s
  "-1796,1393":[-1796,1370],        // 璃月宝箱 P66 3s
  "-2134,1821.5":[-2139,1804],      // 璃月宝箱 P73 3s
  "-1897.5,2191.5":[-1904,2178],    // 璃月宝箱 P78 3s
  "-1574,2918":[-1578,2902],        // 璃月宝箱 P85 3s
  "-1870,3324":[-1877,3303],        // 璃月宝箱 P87 3s
  "-2750,256":[-2752,238],          // 沉玉谷 P3 6s
  "-2611.37,744.63":[-2614,730],    // 沉玉谷 P4 601s
  "-2436.24,686":[-2440,668],       // 沉玉谷 P6 6s
  "-2815.75,855.75":[-2816,836],    // 沉玉谷 P21 7s
};

export function guideLanding<T extends {x:number;y:number}>(marker:T, mapId:number):T {
  if (mapId!==2) return marker;
  const xy=guideLandings[marker.x+","+marker.y];
  return xy ? {...marker,x:xy[0],y:xy[1]} : marker;
}

// Match the player at the observed landing. Keep the public waypoint for
// checkpoint signatures so a corrected offset never invalidates a saved step.
export function guideTeleport(step:Via, mapId:number):Via {
  if (step.mode!=="teleport" || step.warpPin) return step;
  const dest=guideLanding(step,mapId);
  return dest===step ? step : {...dest,warpPin:{x:step.x,y:step.y}};
}

type GuideSource = Pick<Plan,"nation"|"kind"|"anchors"|"mapId"> & {all:{points:Target[]}};
export function guidedPlan(plans:GuideSource[], nation:string, chapters:ChapterData[]):Plan {
  // P41–42 of the Mondstadt series visit Liyue. Validate each chapter
  // against the map where it takes place, still sharing a single ID ledger.
  const names=new Set(chapters.flatMap(row=>[row.region ?? nation,...row.stops.flatMap(s=>s.region ? [s.region] : [])]));
  const regions=new Map([...names].map(name=>{
    const plan=plans.find(p=>p.nation===name && p.kind==="mixed");
    if (!plan) throw Error("找不到跟跑地区 "+name);
    return [name,{mapId:plan.mapId ?? 2,anchors:plan.anchors,pins:new Map(plan.all.points.map(p=>[p.id,p]))}];
  }));
  const id="guide:"+nation;
  const seen=new Set<number>();
  const continuous:PlannedPoint[]=[];
  const sections:PlannedRoute[]=chapters.flatMap((row,order):PlannedRoute[]=>{
    // A source page can contain only unresolved video numbers. Keep that
    // evidence in ChapterData, but never install an empty navigable route.
    if (!row.stops.length) return [];
    const sectionId=id+":"+row.id;
    const region=regions.get(row.region ?? nation)!;
    const {anchors}=region;
    const anchor=requirePoint(anchors.find(p=>p.id===row.anchor),row.anchor);
    const entry=row.origin ? {...anchor,...row.origin,place:row.origin.name,tip:row.note ?? ""} : anchor;
    const start=guideLanding(entry,region.mapId);
    const local=new Set<number>();
    const points=row.stops.map((stop,i):PlannedPoint=>{
      // The co-op heart island is indexed in Mondstadt, accessed from Liyue.
      const source=stop.region ? regions.get(stop.region)! : region;
      const pin=requirePoint(source.pins.get(stop.id),stop.id);
      if (local.has(stop.id) || seen.has(stop.id)!==!!stop.repeat) throw Error("跟跑点位重复或缺少首次引用 "+stop.id);
      local.add(stop.id);
      seen.add(stop.id);
      const via:Via[]=[...stop.via ?? []];
      // A new chapter starts independently. Do not draw a path between
      // two unrelated sections or ask the player to swim across a portal.
      if (!i && via[0]?.mode!=="teleport") {
        via.unshift({x:entry.x,y:entry.y,mode:"teleport",name:start.name,
          tip:"传送到"+start.name+"，到达后继续。"});
      }
      for (const [j,step] of via.entries()) via[j]=guideTeleport(step,region.mapId);
      // A sampled counter brackets a replay, never a coordinate. Preserve
      // the old timestamp as evidence, and flag jumps spanning several rewards.
      const low=stop.counter?.[0];
      const shared=low!=null && (row.stops.some(other=>other!==stop && other.counter?.[0]===low) ||
        row.unresolved?.some(other=>other.counter?.[0]===low));
      const manual=shared || (stop.manual ?? (stop.t==null || pin.category==="oculus" || pin.category==="puzzle" || !!pin.layer));
      const script:Script={no:stop.no,tip:stop.tip,t:stop.t,via,manual};
      const point={...pin,...stop.finish,tip:stop.tip,anchor:start,sectionId,script,
        chapter:{name:row.title,order,bvid:row.bvid,part:row.page,note:row.note,counter:stop.counter}};
      // A second video can show the same puzzle. Keep both standalone
      // approaches, but count its atlas ID once on the continuous walk.
      if (!stop.repeat) continuous.push(point);
      return point;
    });
    return [{id:sectionId,area:row.title,kind:"攻略跟跑",start,points,mapId:region.mapId}];
  });
  if (!sections.length) throw Error("跟跑没有可用章节");
  const all={id,kind:"攻略跟跑",area:nation+"攻略连跑",start:sections[0].start,points:continuous,mapId:sections[0].mapId};
  return {id,nation,kind:"guided",label:nation+"攻略跟跑",anchors:[...regions.values()].flatMap(r=>r.anchors),all,sections,mapId:sections[0].mapId};
}

// A skipped chest can own the warp or first part of an escort for a later
// reward. Reuse only those directions, never the chest or its timestamp.
// Keep both source routes immutable so a standalone walk still starts normally.
export function approachAfterSkip(route:PlannedRoute, index:number, first:number, checked:Set<number>, viaStart=0) {
  const point=route.points[index];
  const script=point.script;
  if (!script || script.pickupAfter!==undefined || first<0 || first>=index || route.points[first].sectionId!==point.sectionId) return route;
  const prefix:Via[]=[];
  const remaining=new Set<number>();
  for (let i=index;i<route.points.length && route.points[i].sectionId===point.sectionId;i++) {
    const id=route.points[i].id;
    if (!checked.has(id)) remaining.add(id);
  }
  let warp:Via|undefined;
  for (let i=first;i<index;i++) {
    if (route.points[i].script?.pickupAfter!==undefined) continue;
    const steps=route.points[i].script?.via ?? [];
    // A manual skip may happen halfway through the first approach.
    for (const v of i===first ? steps.slice(viaStart) : steps) {
      if (v.t!=null) continue;
      if (v.mode==="teleport") warp=v;
      else if (v.neededFor?.some(id=>remaining.has(id))) {
        if (warp) prefix.push(warp);
        prefix.push(v);
        warp=undefined;
      }
    }
  }
  if (warp && script.via?.[0]?.mode!=="teleport") prefix.push(warp);
  if (!prefix.length) return route;
  if (script.reentry) prefix.push(script.reentry);
  const points=route.points.slice();
  points[index]={...point,script:{...script,viaFrom:points[first].id,viaStart:viaStart || undefined,via:[...prefix,...script.via ?? []]}};
  return {...route,points};
}

// In the continuous walk pick up nearby oculi during the chest runs.
// Standalone chapters retain their own starts, approaches and citations.
export function joinLiyue(plan:Plan):Plan {
  const points=plan.all.points;
  const byId=new Map(points.map(p=>[p.id,p]));
  const after=new Map<number,PlannedPoint>();
  function insert(previousId:number,oculusId:number,tip:string,via:Via[]=[]) {
    const prev=requirePoint(byId.get(previousId),previousId);
    const eye=requirePoint(byId.get(oculusId),oculusId);
    after.set(previousId,{...eye,anchor:prev.anchor,sectionId:prev.sectionId,tip,
      chapter:{...eye.chapter!,name:prev.chapter!.name,note:"顺路拿岩神瞳，单独跑本段可在范围里选岩神瞳。"},
      script:{...eye.script!,tip,via,joined:true}});
  }
  insert(4728,152,"先别下船。回到甲板，借圆鼓登上绿瓦屋脊，船位以现场为准。");
  insert(3963,256,"从木阳台沿树干爬高，跳上蓝瓦，沿屋脊去最高的尖顶。");
  insert(2106,257,"从平台往西贴檐下降，查看楼梯下层木梁之间。");
  insert(2548,145,"从南桥侧面跳下，面朝桥底开翼，贴水穿过两根桥柱。",[
    {x:-1034,y:1484,name:"客栈南桥",mode:"glide",tip:"从小石柱飞回南桥，落到桥面上回满体力。"},
  ]);
  insert(1207,146,"从营地沿岛链向北，到坡顶找小风车。用风元素激活，乘风场升空。");
  const moved=new Set([...after.values()].map(p=>p.id));
  const result:PlannedPoint[]=[];
  for (const point of points) {
    if (moved.has(point.id)) continue;
    // P9 of Chenyu has two standalone sections, but the video walks
    // directly from the rooftop to the Seelie. Only a fresh start needs a warp.
    const prev=result[result.length-1];
    if (point.id===65022 && prev?.id===64799 && point.script?.via?.[0]?.mode==="teleport" && point.script.via[1]) {
      const anchor={...point.anchor,x:prev.x,y:prev.y,name:"翘英庄 · 晒茶屋",place:"翘英庄"};
      const via=point.script.via.slice(1);
      via[0]={...via[0],tip:"从晒茶屋向东北走过草丛，再往东南找蓝色仙灵。"};
      result.push({...point,anchor,script:{...point.script,via}});
    } else if (point.id===2804) {
      const tip="从桥下回到南岸，沿西侧崖脚找碎石，打碎后取箱。";
      result.push({...point,tip,script:{...point.script!,tip,via:[],joined:true}});
    } else result.push(point);
    const next=after.get(point.id);
    if (next) result.push(next);
  }
  return {...plan,all:{...plan.all,points:result}};
}
