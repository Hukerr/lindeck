import { nextReward, reference } from "./courses";
import type { Plan, PlannedPoint, PlannedRoute } from "./planner";
import type { Route } from "./routes";
import { LIYUE } from "./liyueTour";
import { MINE } from "./mineRoutes";
import { supportsSwitch } from "./smartRoute";

// Browsing owns only the menu stack. No plan or cursor is applied until the
// player picks a walk or explicitly jumps to a point.
export const sumeruGroups=[
  {title:"全境收集",hint:"草神瞳、地灵龛、玉帛、奇馈宝箱",keys:["oculi","shrines","music","remarkable"]},
  {title:"雨林",hint:"兰那罗、剪贴簿、石柱封印、苗圃、死域",keys:["aranara","pictures","locks","nursery","withering"]},
  {title:"大赤沙海与千壑沙地",hint:"圣章石、尖碑、棋子、神秘石板",keys:["stones","chess","slates"]},
  {title:"苍漠囿土",hint:"净光翎、灵谷木、碑铭残片",keys:["plumes","trees","inscriptions"]},
  {title:"藏物箱",hint:"石堆和木匣，单独跑",keys:["rocks","crates"]},
];
export type SumeruGroup=typeof sumeruGroups[number];
export type RoutePage =
  | { kind:"recent"|"jump"|"map"|"reset" }
  | { kind:"smart"; source:string }
  | { kind:"specialGroup"; plan:Plan; group:SumeruGroup }
  | { kind:"region"|"special"|"zones"|"islands"|"other"|"notes"|"returns"|"sections"|"maps"|"byType"; plan:Plan };

export function walkName(plan:Plan|undefined,route:Route) {
  if (!plan) return route.area;
  if (route.id===plan.id) {
    if (supportsSwitch(plan.id)) return "旧版连跑";
    if (plan.id===MINE) return "矿区连跑";
    return plan.kind==="guided" ? "攻略连跑" : plan.label.slice(plan.nation.length);
  }
  if (plan.variants?.some(v=>v.id===route.id)) return route.area.startsWith(plan.nation)
    ? route.area.slice(plan.nation.length) || route.area : route.area;
  if (plan.sections.some(s=>s.id===route.id)) return "单段"+(plan.kind==="guided" ? "" : " · "+plan.label.slice(plan.nation.length));
  return route.area;
}

export function regionOf(plan?:Plan) {
  return plan?.mapId===9 || plan?.id===MINE ? LIYUE : "guide:"+plan?.nation;
}

// Short hand-planned walks keep their own names, precision and order. Borrow
// only the public map metadata needed to draw them in the route picker.
export function shortWalkMap(route:Route,plan?:Plan):PlannedRoute|undefined {
  if (!plan || (route.mapId ?? 2)!==(plan.mapId ?? 2)) return;
  const start=plan.anchors.find(a=>a.id===route.start.id);
  if (!start) return;
  const points:PlannedPoint[]=[];
  for (const point of route.points) {
    const pin=plan.all.points.find(p=>p.id===point.id);
    if (!pin) return;
    points.push({...pin,...point,sectionId:route.id});
  }
  return {...route,start:{...start,...route.start},points};
}

export function pointLabel(p:PlannedPoint|Route["points"][number],index:number) {
  const script="script" in p && p.script;
  if (!script) return "第 "+(index+1)+" 点";
  if (script.no==="玉帛" && script.t!=null) {
    // Several of these share the same unnumbered title in one episode.
    return "玉帛 "+Math.floor(script.t/60)+":"+String(script.t%60).padStart(2,"0");
  }
  const first=nextReward(script,0).no;
  return first===script.no ? first : first+"–"+script.no.replace(/^箱 /,"");
}

export type Section = {
  label:string; group:string; part?:number;
  indices:number[]; next?:number; reached:number;
};

function sectionInfo(point:PlannedPoint,name:string) {
  const chapter=point.chapter;
  const part=chapter?.part;
  const series=chapter?.bvid && part ? reference(chapter.bvid,part).replace(/ P\d+$/,"") : "";
  const label=part && !name.includes("P"+part) ? "P"+part+" · "+name : name;
  const area=point.area==="渊下宫" && chapter?.name.includes(" · ") ? chapter.name.split(" · ")[0] : point.area;
  return {label,part,group:series || area};
}

// A joined chapter can appear in multiple runs. Use actual indices, never
// assume all its stops are consecutive, or renumber grouped rewards.
export function currentSections(route:Route,regional:PlannedRoute|null,seen:Set<number>,plan?:Plan) {
  // The same anchor can serve several floors or walks. Keep the planner's
  // area, floor and sequence number in both places that list these walks.
  const names=plan && plan.kind!=="guided" && new Map(plan.sections.map(s=>[s.id,s.area]));
  const sections=new Map<string,Section>();
  route.points.forEach((p,i)=>{
    const point=regional?.points[i];
    const id=point?.sectionId ?? route.id;
    let section=sections.get(id);
    if (!section) {
      const info=point ? sectionInfo(point,(names && names.get(id)) || point.chapter?.name || point.anchor.name) :
        {label:route.area,group:route.area};
      section={...info,indices:[],reached:0};
      sections.set(id,section);
    }
    section.indices.push(i);
    if (seen.has(p.id)) section.reached++;
    else section.next ??= i;
  });
  const rows=[...sections.values()];
  // A specialist walk may return to the same anchor in the middle of a
  // chapter. Identify *both* legs by their first displayed target.
  if (regional?.points[0]?.script?.field) {
    const counts=new Map<string,number>();
    for (const s of rows) counts.set(s.label,(counts.get(s.label) ?? 0)+1);
    for (const s of rows) if (counts.get(s.label)!>1) {
      const first=s.indices[0];
      s.label+=" · "+pointLabel(regional.points[first],first)+" 起";
    }
  }
  return rows;
}

export function singleSections(plan:Plan,seen:Set<number>):Section[] {
  return plan.sections.map((r,i)=>({
    ...sectionInfo(r.points[0],r.area),indices:[i],
    reached:r.points.filter(p=>seen.has(p.id)).length,
  }));
}

// Long guide lists are grouped by video series, island or map area first.
// Sort only the menu indices for numbered episodes. Liyue deliberately puts
// P77 after P88 on the ground, but players look it up by video number.
export function sectionGroups(sections:Section[]) {
  const groups=new Map<string,number[]>();
  sections.forEach(({group},i)=>{
    const name=sections.length<=24 ? "" : group;
    if (!groups.has(name)) groups.set(name,[]);
    groups.get(name)!.push(i);
  });
  return [...groups].flatMap(([name,items])=>{
    const result:{label:string;items:number[]}[]=[];
    if (items.every(i=>sections[i].part && sections[i].group===sections[items[0]].group))
      items.sort((a,b)=>sections[a].part!-sections[b].part!);
    const size=Math.ceil(items.length/Math.ceil(items.length/24));
    for (let at=0;at<items.length;at+=size) {
      const page=items.slice(at,at+size);
      const first=sections[page[0]].part,last=sections[page[page.length-1]].part;
      const range=first && last ? "P"+first+(first===last ? "" : "–"+last) : "第 "+(at+1)+"–"+(at+page.length)+" 段";
      result.push({label:items.length>24 ? name+" · "+range : name,items:page});
    }
    return result;
  });
}
