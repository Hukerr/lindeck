import { nextReward, reference } from "./courses";
import type { Plan, PlannedPoint, PlannedRoute } from "./planner";
import type { Route } from "./routes";
import { ledgerId } from "./journey";
import { LIYUE } from "./liyueTour";
import { MINE } from "./mineRoutes";
import { TEMPLE, NOD, MOON, MONDSTADT, FONTAINE, OLD_SEA, NATLAN, SACRED_MOUNTAIN, supportsSwitch } from "./smartRoute";

// Browsing owns only the menu stack. No plan or cursor is applied until the
// player picks a walk or explicitly jumps to a point.
export const nodGroups=[
  {title:"全境收集",hint:"月神瞳、灵龛、盈藏、玉帛和藏物箱",keys:["oculi","shrines","vaults","music","timed","remarkable","stashes"]},
  {title:"月矩力与古月力",hint:"显像、盈月之镜、碑铭、识别卡和源珠",keys:["power","mirrors","inscriptions","parts","beads"]},
  {title:"交付与委托",hint:"章鱼中士、旗舰酒馆、西格德与铁钱",keys:["fruit","bounty","sigurd","raven"]},
  {title:"地下与剧情",hint:"绝海、避难所、前进站与限定秘境",keys:["sea","shelter","station","story"]},
];
export const moonGroups=[
  {title:"月面收集",hint:"月神瞳、月灵龛、盈藏与藏物箱",keys:["oculi","shrines","vaults","music","timed","stashes"]},
  {title:"古月力与换行站",hint:"源珠、终端、造像与质料库",keys:["beads","ancient","terminals","transport"]},
  {title:"深入霜月",hint:"龙蛇、动力引擎与月之暗面",keys:["dragon","engine","dark"]},
];
export const snowGroups=[
  {title:"全境收集",hint:"冰神瞳、灵龛、玉帛和藏物箱",keys:["oculi","shrines","music","remarkable","stashes"]},
  {title:"影域与机关",hint:"翼滴、遗物宝库、灯晶、造物与挑战",keys:["wings","vaults","light","blueprints","seelies","timed"]},
  {title:"山中之馆与白冕宫",hint:"挂画、天顶、小镇、礼堂和门扉",keys:["villa","town","white"]},
  {title:"新基捷城与旧城",hint:"矿底、溶洞、圣原、镜宫",keys:["mine","grotto","valley","palace"]},
];
export const mondGroups=[
  {title:"全境收集",hint:"风神瞳、地灵龛、玉帛、仙灵、限时挑战",keys:["oculi","shrines","music","spirits","timed","remarkable"]},
  {title:"平原与海岛",hint:"剑冢、藏宝图、苗圃、跨海与传送门",keys:["swords","kaeya","garden","cape","isles"]},
  {title:"风息山与荆夫港",hint:"三灵退水、靶场、遗迹与宗室之印",keys:["drain","range","tower","seals"]},
  {title:"雪山收集",hint:"绯红玉髓、温暖仙灵、古代坚冰",keys:["agates","warm","ice"]},
  {title:"解冻与密室",hint:"山中之物、三匣、八碑与露台机关",keys:["thaw","cases","tablets","terrace"]},
  {title:"雪山支线",hint:"奇异的牙齿、逆子的归乡、雪狐、漂流瓶",keys:["fangs","journal","fox","bottles"]},
  {title:"石堆与木匣",hint:"沿风息山单独跑",keys:["stashes"]},
];
export const sumeruGroups=[
  {title:"全境收集",hint:"草神瞳、地灵龛、玉帛、奇馈宝箱",keys:["oculi","shrines","music","remarkable"]},
  {title:"雨林",hint:"兰那罗、剪贴簿、石柱封印、苗圃、死域",keys:["aranara","pictures","locks","nursery","withering"]},
  {title:"大赤沙海与千壑沙地",hint:"圣章石、尖碑、棋子、神秘石板",keys:["stones","chess","slates"]},
  {title:"苍漠囿土",hint:"净光翎、灵谷木、碑铭残片",keys:["plumes","trees","inscriptions"]},
  {title:"藏物箱",hint:"石堆和木匣，按需补收",keys:["rocks","crates"]},
];
export const fontaineGroups=[
  {title:"全境收集",hint:"水神瞳、地灵龛、玉帛、奇馈宝箱、乐章",keys:["oculi","shrines","music","remarkable","symphony"]},
  {title:"海面与水下",hint:"海獭、浮标、神秘的核心、海螺藏宝图",keys:["otters","buoys","cores","maps"]},
  {title:"机关和挑战",hint:"仙灵、限时挑战、终端、簧管与势能球",keys:["seelies","timed","factory","tuning"]},
  {title:"任务与道具",hint:"回旋长廊、幽林枝、螺杯、谜镜和书柜",keys:["corridor","branches","cups","mirrors","books"]},
  {title:"藏物箱",hint:"木匣与水下藏物箱",keys:["crates","stashes"]},
];
export const natlanGroups=[
  {title:"全境收集",hint:"火神瞳、地灵龛、玉帛、奇馈宝箱",keys:["oculi","shrines","music","remarkable"]},
  {title:"挑战与秘藏",hint:"幻写灵、限时、勇士、部族、钥匙",keys:["spirits","timed","warriors","vaults","keys"]},
  {title:"夜魂试炼",hint:"十二处图腾独立核对，奖励在特殊空间",keys:["totems","night"]},
  {title:"裂石、碎玉与残片",hint:"画壁、夜之玉与茜卡",keys:["mural","jade","fragments"]},
  {title:"洞窟与浮岛",hint:"开采研究所、火榴树、庙宇、地下河",keys:["mine","roots","temple","river"]},
  {title:"迷雾与流灰",hint:"出魂、陈旧的剑、燧石钥匙、夸恩因",keys:["soul","sword","flint","twist"]},
  {title:"沃陆与火山",hint:"八只幼龙、流火实验地、天火之冠",keys:["calves","experiment","volcano"]},
  {title:"悠悠度假村",hint:"徽章、颜料、刺梨岩与西洞织物",keys:["badges","palette","pear","cloth"]},
  {title:"藏物箱",hint:"木匣、帐篷、纳塔藏物箱",keys:["crates","stashes"]},
];
export const mountainGroups=[
  {title:"圣山收集",hint:"火神瞳、玉帛、奇馈宝箱、限时、幻写灵",keys:["oculi","music","remarkable","timed","spirits"]},
  {title:"龙像与机关",hint:"悬核、冲撞岩、喷口、燃素、铭印",keys:["cores","rocks","fuel","inscriptions"]},
  {title:"任务与分层",hint:"裁决、瀑布、圣山之心",keys:["court","waterfall","heart"]},
  {title:"藏物箱",hint:"只找圣山的藏物箱",keys:["stashes"]},
];
export type SpecialGroup=typeof sumeruGroups[number];
export type RoutePage =
  | { kind:"recent"|"jump"|"map"|"reset"|"advanced"|"revisits" }
  | { kind:"smart"; source:string }
  | { kind:"specialGroup"; plan:Plan; group:SpecialGroup }
  | { kind:"region"|"special"|"zones"|"islands"|"other"|"notes"|"returns"|"sections"|"maps"|"byType"; plan:Plan };

export function walkName(plan:Plan|undefined,route:Route) {
  if (!plan) return route.area;
  if (plan.collection?.id===route.id) return "全收集";
  if (route.id===plan.id) {
    if (supportsSwitch(plan.id)) return "旧版连跑";
    if (plan.id===TEMPLE) return "神殿连跑";
    if (plan.id===MOON) return "霜月连跑";
    if (plan.id===SACRED_MOUNTAIN) return "远古圣山连跑";
    if (plan.id===OLD_SEA) return "旧日之海连跑";
    if (plan.id===MINE) return "矿区连跑";
    return plan.kind==="guided" ? "攻略连跑" : plan.label.slice(plan.nation.length);
  }
  if (plan.id===MONDSTADT && plan.variants?.some(v=>v.id===route.id)) return route.area;
  if (plan.variants?.some(v=>v.id===route.id)) return route.area.startsWith(plan.nation)
    ? route.area.slice(plan.nation.length) || route.area : route.area;
  if (plan.sections.some(s=>s.id===route.id)) return "单段"+(plan.kind==="guided" ? "" : " · "+plan.label.slice(plan.nation.length));
  return route.area;
}

export function regionOf(plan?:Plan) {
  if (plan?.id===TEMPLE) return MONDSTADT;
  if (plan?.id===MOON) return NOD;
  if (plan?.id===SACRED_MOUNTAIN) return NATLAN;
  if (plan?.id===OLD_SEA) return FONTAINE;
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
  return {label,part,group:point.sectionId.startsWith("guide:蒙德:field:") ? area : series || area};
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
    if (seen.has(ledgerId(p.id))) section.reached++;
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
    reached:r.points.filter(p=>seen.has(ledgerId(p.id))).length,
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
