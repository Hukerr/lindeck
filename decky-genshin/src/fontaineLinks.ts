import type { Plan, PlannedPoint } from "./planner";

// Pin IDs in the authoring tables are local to a single official map.
// Only global IDs leave this module and the walk builder.
export const seaOffset=340_000_000;
export const cores=[51013,50976,50984,51023,51080,51084,51085];
export const otters=[50226,50262,50289,50292,50314,51001,52063];
export const buoys=[52194,52195,52196,52197,52198,52199,52200];
export const treasureMaps=[
  [56242,55987],[56243,55983],[56244,55979],[56245,55997],
  [56246,55981],[56247,55985],[56248,71348],[56249,55998],
];
export const branches=[
  [55911,56239],[55949,56240],[56006,56241],[55916,56237],[55917,58466],[55884,56238],
];
const books=[68431,68432,68433,68434,68435,68436,68437,68438];
const shelves=[68388,68389,68390,68391,68392,68393,68394,68395];
export const needs=new Map<number,{name:string;ids:number[];one?:boolean}>();
export const related=new Map<number,number>();
const checks=new Set<number>();
function link(name:string,targets:number[],sources:number[],check=false,sea=false,one=false) {
  const base=sea ? seaOffset : 0;
  const ids=sources.map(id=>base+id);
  for (const target of targets) {
    const id=base+target;
    if (needs.has(id)) throw Error("重复的前置记录 "+id);
    needs.set(id,{name,ids,one});
  }
  for (const id of ids) {
    if (check) checks.add(id);
    if (!one && !related.has(id)) related.set(id,base+targets[0]);
  }
}
link("海面浮标",[52201],buoys,true);
link("湖心浮台",[58180],[52201],true);
link("营救悠悠海獭",[50284],otters);
link("神秘的核心",[50258,50259],cores);
link("湖心三晶体",[50190],[50980]);
link("灭火和水碑",[50107,50189,50087,50188],[50190]);
link("遗迹仙灵",[50237,50131,50191],[50969,50968,50967],true);
link("海滩仙灵",[50318,50117],[50964,50963,50962],true);
link("三处空中平台",[50330],[50333,50332,50331]);
link("晶体解谜",[53555],[50367,50369,50370]);
link("书中四仙灵",[50251],[51042,51044,51048,51046],true);
for (const id of [51042,51044,51048,51046]) link("开启挑战箱",[id],[id-1]);
link("希望之路挑战",[50312,53468,53469],[51055,51056,51054]);
link("学院某处的钥匙",[50266],[50272]);
link("沉船仙灵",[50274,50147],[51008,51007,51006],true);
link("岩石上的挑战",[51095],[51004]);
link("海底屏障",[50298,50146],[51095,51003,51005]);
checks.add(51095); checks.add(51003);
link("海谷四仙灵",[50364],[50971,50970,50973,50972],true);
link("水面与水底仙灵",[50288],[51034,51035,51033],true);
link("共鸣和音波挑战",[50283],[50286,51062,51063]);
link("储能装置仓库",[54148],[53962]);
link("正齿轮 C、T、C",[54032],[54160,54109,54161]);
link("山坡两仙灵",[54033],[54041,54042],true);
link("凝水体四仙灵",[54031],[54087,54088,54089,54090],true);
link("锻造工坊",[53925,54034,54035,53935,54036,54440],[54011]);
link("水与土之眼",[55925],[55935,55936,55934],true);
link("断桥三仙灵",[55921],[55941,55939,55940],true);
link("东崖势能球",[55810,58466],[56274]);
link("池底漩涡",[55917,58577],[55810]);
link("水渠涨水",[55849],[55926]);
for (const [map,chest] of treasureMaps) link("海螺藏宝图",[chest],[map]);
for (const [chest,branch] of branches) {
  if (branch!==58466) link("装有幽林枝的箱子",[branch],[chest]);
  checks.add(branch);
}
for (const [chest,cup] of [[50278,56367],[50272,56366],[55909,56364],[54036,56365]]) {
  link("装有螺杯的箱子",[cup],[chest]);
  checks.add(cup);
}
// The books are interchangeable. A shelf needs one, never all eight.
link("任取一本魔导书",shelves,books,false,false,true);
link("底层书柜",[68352],[68389]);
link("剧场楼梯书柜",[69245],[68391]);
link("中层书柜",[69369],[68392],true);
link("顶层书柜",[68355],[68395]);
link("长梯书柜",[69246,68348],[68390],true);
link("无名石像挑战",[68696,68703,68709,68915],[68767],true,true);
link("外海三只章鱼",[68702],[68786,68787,68788],true,true);
link("雅努斯门前两只章鱼",[68705],[68783,68784],true,true);
link("旧港上层三仙灵",[68704],[68799,68798,68800],true,true);
link("跟随第一只章鱼",[69237],[68791],true,true);
link("跟随第二只章鱼",[69238],[68792],true,true);
link("两只蓝章鱼",[68707],[68791,68792],true,true);
link("三次护送",[68708,68688,68689],[68794,68795,68796],true,true);
export const isFontaineCheck=(id:number)=>checks.has(id);
export const fieldMain=(plan:Plan)=>plan.mapId===34 ? plan.all : plan.variants?.find(r=>r.id===plan.id+":complete");

// Only skip steps already reached in this exact sequence. An independent
// jump still needs the full entrance. In particular, keep both the whirlpool
// and its exit even when the point just confirmed is beside the water.
export const continuations=new Map<number,[number,number]>([
  // destination, [confirmed predecessor, first remaining step]
  [50190,[50980,1]], [50107,[50190,2]], [50334,[50339,2]],
  [51041,[50244,1]], [53978,[54158,2]], [54027,[53933,3]],
  [54403,[54456,2]], [54404,[54450,3]], [55917,[58466,1]],
  [53021,[52813,1]], [seaOffset+68786,[seaOffset+68633,1]],
]);
export function nextFontainePassage(from:PlannedPoint,to:PlannedPoint) {
  const pair=continuations.get(to.id),via=to.script?.via;
  if (!pair || from.id!==pair[0] || !via || pair[1]>via.length ||
      from.anchor.id!==to.anchor.id || via[0]?.mode!=="teleport") return;
  const shared=to.script!.entrance?.split("/").slice(0,pair[1]).join("/");
  if (shared && (from.script?.entrance===shared || from.script?.entrance?.startsWith(shared+"/")))
    return pair[1];
  return;
}

// No short cut between a submerged entrance and its surface, or between
// targets that only happen to overlap in the horizontal projection.
export function besideReward(source:PlannedPoint|undefined,reward:PlannedPoint) {
  return !!source && source.sectionId===reward.sectionId && source.layer===reward.layer &&
    needs.get(reward.id)?.ids.includes(source.id)===true && !needs.get(reward.id)?.one &&
    source.script?.entrance===reward.script?.entrance && Math.hypot(source.x-reward.x,source.y-reward.y)<12;
}
