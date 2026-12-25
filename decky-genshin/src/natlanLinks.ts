import type { PlannedPoint, PlannedRoute } from "./planner";
import type { Via } from "./checkpoints";

// Local IDs from map 36 must never share a cursor, history or a mark with map 2.
export const mountainOffset=360_000_000;
const summit=(...ids:number[])=>ids.map(id=>id+mountainOffset);
export const totems=[74424,74423,74425,74422,74421,74420,78779,78778,78777,78780,83012,83013];
export const calves=[82678,82679,82721,82680,82637,82701];
export const stones=[73218,73216,73217,73479,73215,73219];
export const jade=[73228,73229,73227];
export const flames=[79848,79846,79847,79843,79844];
export const encounters=[79116,79257,79525,81963,81960];
export const nightRewards=[84907,84908,84909];
export const natlanNeeds=new Map<number,{name:string;ids:number[]}>();
const checks=new Set<number>([
  ...totems, ...stones,...jade, ...calves.slice(0,2),82680,82701,
  71989,72009,72022,72192,72193,72194,72200,72201,72202,72203,72204,72207,72215,72221,72223,72231,
  72280,72281,72284,72285,72286,73224,73225,73226,73836,76927,78532,78533,78534,
  79084,79085,79088,79089,79093,79094,79095,79096,79316,79335,79338,79359,79360,79361,79383,
  79384,79385,79452,79454,79455,79663,79664,79665,79845,80045,80518,85192,85203,
  86082,86111,86121,86142,87747,
  ...summit(84070,84133,84429,84430,84540,84676,85223,85224,85225),
]);
export const isNatlanCheck=(id:number)=>checks.has(id);
function link(name:string,targets:number[],ids:number[]) {
  for (const id of targets) {
    if (natlanNeeds.has(id)) throw Error("纳塔前置重复 "+id);
    natlanNeeds.set(id,{name,ids});
  }
}

// Only deterministic sources belong here. Obsidian fragments come from
// random chests. The fourth inscribed fragment is a quest reward.
link("圆孔对画",[71988],[71989]);
link("幼崽回窝",[72187],[72221]);
link("运龙车钥匙",[72223,72316],[76540]);
link("两只幼崽",[71935],[72221,72223]);
link("树梢卷叶符印",[71940],[72327]);
link("西南树顶留影",[72796],[72231]);
link("崖边钩索",[72137],[72215]);
link("牵引钩三灵",[71962],[71987,71985,71986]);
link("水泡挑战",[72072,71960],[72202]);
link("拿走两个苹果",[73837],[73836]);
link("空中符印",[72336],[72058]);
link("洞内刻印碑",[71947],[72009]);
for (const [box,item] of [[73214,73218],[72240,73216],[72211,73217],[71936,73479],[72234,73215],[72237,73219],
  [72028,73224],[72026,73226],[72027,73225],[72767,78533],[72073,78532],[72847,78534],[72847,73228],
  [79299,80518]]) link("箱内道具",[item],[box]);
link("六块涂鸦裂石",[75043,71984,71981,71982,71983,72404],stones);
link("画中三灵",[72850],[71981,71982,71983]);
link("三枚讯使试炼钥石",[71963,72405,71967,71966,73227],[73224,73226,73225]);
link("赤色金属钥匙",[72763,71945,72762],[76928]);
link("豁口在前",[72203],[78533]);
link("开门用的匿叶龙",[76927],[72203]);
link("豁口在中",[71968],[78532]);
link("两个传接球仿制品",[72847],[72193,72194]);
link("豁口在后",[72204],[78534]);
link("游隙灵道",[72205,72392],[72204]);
link("火榴树根系通行证",[72096,72088,72092,72094,72382],[73223]);
link("升降平台",[72849],[72207]);
link("灵壁七灵",[71949,72840,71950],[72012,72013,72014,72015,72016,72017,72018]);
link("石门幻写灵",[72824],[72022]);
link("飞鼯落点",[72282],[72284,72286,72285]);
link("第二次共鸣",[72283],[72282]);
link("洞口七圈",[74421],[72219]);
link("硫晶三灵",[71937],[72006,72007,72008]);
link("供花战斗",[71928],[72070]);
link("限时三波",[72833],[71928]);
link("山洞三灵",[73875,73876,72153,72835,72154],[71999,71998,71997]);
link("三处移动共鸣点",[72191,74420],[72192,72281,72280]);
link("两把某处的钥匙",[73885,72375,71953,71457],[81927,81926]);
link("游泳圈",[72201],[72200]);
link("鳍游龙赛道",[72071,71955],[72201]);
link("水位下降",[72826,72841],[72023,72024,72025]);
link("窃火者三场挑战",[72844],[72478,72479,72480]);
link("三只残片箱，另有一枚由任务结算",[81276],[72834,72832,72844]);
link("夜之玉",[72143,72144,71946,72838,72839],jade);
link("染绘石前两轮",[80847],[79373,79374]);
link("台边的钥匙",[79375],[80847]);
link("泉边三灵",[79453],[79452,79454,79455]);
link("洞内三灵退水",[79528],[79081]);
link("气球平台钥匙",[80086],[80537]);
link("东笼的圆滑钥匙",[80520],[80519]);
link("东南笼的平直钥匙",[80521],[80520]);
link("三笼救龙",[79447,79449],[80519,80520,80521]);
link("三场幻写灵游戏",[79365],[79362,79364,79363]);
link("三只蕴色幻写灵",[79386],[79384,79383,79385]);
link("壁画石墙",[79344],[79335,79338]);
link("出魂试炼",[79753],[81459,81457,81458]);
link("水锈钥匙",[79301],[80518]);
link("古老的燧石钥匙",[80043,80044,80045,79316],[80899]);
link("两次降水",[79313,80046],[80043,80044]);
link("先激活刻录环",[79094,79095,79096],[79093]);
link("三处开关",[79097,80127],[79094,79095,79096]);
link("四道幻象",[79662],[79663,79664,79665]);
link("四部秘源哨机",[80096],[79085,79084,79089,79088]);
link("夸恩因的五处踪迹",[79527],encounters);
link("东方两枚铭印",[79846],[85205,85204]);
link("西南传送印",[85201,85202],[85203]);
link("西南两枚铭印",[79847],[85201,85202]);
link("北方两枚铭印",[79843],[85208,85209]);
link("西方两枚铭印",[79844],[85206,85207]);
link("五处烬火炽燃所",[79845],flames);
link("陈旧的剑传送",[79842],[79845]);
link("六处共八只幼突角龙",[82682,82681,82683,82724,82726,82728],calves);
link("流火实验地铭印",[82684],[85196]);
link("从深层乘风",[82599],[82684]);
link("山侧甬道四枚铭印",[82672,82921,82922,82923],[85192,85191,85190,85189]);
link("首场奖励",[82665],[82664]);
link("十二处图腾试炼",nightRewards,totems);
link("环形遗迹四枚铭印",[82688],[85197,85198,85199,85200]);
link("从远古圣山带回旧龙仆",[82674,82939,82938],summit(84429));
link("瑞安提的帽子",[86083],[86082]);
link("穿过热气球",[85991],[86158]);
link("七色颜料",[86138],[87517,87514,87313]);
link("纪念品摊次日",[86127],[86111]);
link("秋千三灵",[86096],[86141,86140,86142]);
link("地下挑战场邀请函",[87033,87034,87035],[87635]);
link("海边两灵",[86120],[86121]);
link("纸板钥匙",[87256],[87300]);
link("护送警长",[87255],[87256]);
link("三处度假挑战与休息",[87257],[87263,87261,87262]);
link("敲钟前先对话",[87748],[87747]);
link("美梦帕伊提提",[86193],[87515]);
link("解开织物",[86059,86060,86072,86042],[86131]);

function mountain(name:string,targets:number[],sources:number[]) {
  link(name,summit(...targets),summit(...sources));
}
mountain("龙像头顶升空",[84391],[84128]);
mountain("从祭验峰顶飞",[84149,84150,84140,84185],[84391]);
mountain("下层放出哨机",[84133],[84139]);
mountain("归位龙身与龙首",[84446],[84364,84363,84676,84133]);
mountain("龙首启动",[84677],[84446]);
mountain("瀑布顶单位燃素",[84366,84423],[84490]);
mountain("洞内悬核",[84439,84408],[84070]);
mountain("东北龙像三处修复",[84440,84409],[84136,84137,84138]);
mountain("降下液态燃素",[84540],[84447]);
mountain("六座方碑",[84335,84336,84558],[84540]);
mountain("三份单位燃素",[84403,84404],[84489,84490,84491]);

// Optional on-site directions for oculi above a distant mechanism. Resolve
// the public launch points from the complete walk, even on a filtered run.
// These are not prerequisite credits and may be repeated after a timed run.
type Launch=[id:number,name:string,tip?:string];
const launches=new Map<number,Launch[]>();
function flight(id:number,...steps:Launch[]) { launches.set(id,steps); }
flight(72316,[76540,"运龙车东侧的钥匙"],[72223,"幼龙的笼门","开锁放走幼龙，再进车厢。"]);
flight(72336,[72058,"西北山顶图纸箱","先换匿叶龙爬上山顶，开箱放出卷叶符印。瞄准空中第一枚。"]);
flight(72362,[73214,"风车开关"]);
flight(72366,[72021,"东北岸的幻写灵"]);
flight(72368,[72040,"石柱下的图纸箱","清守卫，开箱后抬头找符印。换匿叶龙从第一枚开始钩。"]);
flight(72369,[72780,"柱底风场","先在低处击败看守普通箱的敌人。风场出现后原地起飞。"]);
flight(72378,[72476,"水上冲靶"]);
flight(72392,[72204,"鳍游龙的运龙车","用后豁口钥匙开车，魂附鳍游龙。从东侧水面的灵道刻印门出发。"]);
flight(72399,[72022,"高台幻写灵","先推进「溯往者不可追」。把灵送到石墙前，向石柱注入燃素。"]);
flight(79515,[79356,"东侧风场挑战"]);
flight(80102,[79848,"东南岛的核心","清冰法师后启动核心。绒翼龙沿焚风碰两枚铭印，回来再启动，打倒重机才有风场。"]);
flight(82587,[82659,"东北岸的驱速之环","开50秒挑战，魂附突角龙穿过加速环。也能自行二段冲刺。"]);
flight(82593,[82654,"南岸飞行挑战","开180秒微粒挑战，途中换绒翼龙上西北峰。已经在山顶就直接升空。"]);
flight(82605,[82719,"北岸的挑逗幻写灵","突角龙二段冲刺追撞三次，再撞开冲撞岩。换旁边的鳍游龙进入游隙灵道。"]);
flight(82609,[82663,"西岸微粒挑战"]);
flight(85990,[86155,"山顶冲刺挑战"]);
flight(85991,[86158,"热气球公告板"]);
flight(86009,[86175,"舞台公告板"]);
const high=(id:number,...steps:Launch[])=>flight(id+mountainOffset,...steps.map(
  ([pin,name,tip]):Launch=>[pin+mountainOffset,name,tip]));
high(84391,[84128,"地下龙首","东北地面小窗下两层，用突角龙撞岩。先开龙首顶的箱，再站上去启动。"]);
high(84397,[84154,"瀑底的龙仆"]);
high(84398,[84154,"瀑底的龙仆"],[84397,"固化瀑布中段","跟龙伙伴走。第一池先解除凝固，让燃素冲掉淤泥，再凝固向上爬。"],
  [84490,"顶层悬核","打管道上方红块破坏悬核，等瀑布凝固再爬。取到单位燃素前别传送。"]);
high(84406,[84139,"东侧山脚圆台"]);
high(84408,[84402,"洞中龙首"],[84070,"五颗淤泥悬核"],[84402,"龙像升空","等龙仆把方块补齐，站上龙首启动。留意残环中间的瞳。"]);
high(84409,[84136,"龙尾"],[84137,"龙身"],[84138,"龙首"],[84440,"环下的龙像","三处修好后站到龙首上，激活龙像。"]);
high(84410,[84329,"西南圆台的山鼬","把第一只打到六成血以下，躲开火球。两只都清掉以后，借风场上东北高台。"]);

export function natlanLaunch(point:PlannedPoint,main:PlannedRoute) {
  const markers=launches.get(point.id);
  if (!markers || point.name!=="火神瞳" || !isNatlanField(point)) return;
  const steps:Via[]=[];
  for (const [id,name,tip] of markers) {
    const start=main.points.find(p=>p.id===id);
    if (!start || start.sectionId!==point.sectionId || start.anchor.id!==point.anchor.id ||
        start.script?.entrance!==point.script?.entrance) return;
    steps.push({x:start.x,y:start.y,mode:"walk",manual:true,name,tip:tip ?? start.tip});
  }
  steps.push({x:point.x,y:point.y,mode:"walk",manual:true,name:point.script!.no,tip:point.tip});
  return steps;
}

export const isNatlanField=(p:PlannedPoint)=>!!p.script?.field && /^guide:(纳塔|远古圣山):field:/.test(p.sectionId);
// These are exact transitions between successive sections. Jumping to
// the destination from elsewhere must still visit the original entrance.
const passage=new Map<number,[number,number]>([
  [72026,[71991,1]],[72090,[72776,1]],[72393,[78349,2]],[72406,[72407,2]],
  [72204,[78534,1]],[79753,[81458,2]],[82682,[82701,1]],[82672,[85189,1]],
  [72153,[72338,1]],[72375,[81926,3]],
  [72013,[72124,2]],[72016,[71951,2]],[71949,[72018,2]],
  [80240,[79338,2]],[79354,[79347,3]],
  [78920,[79297,1]],[79299,[79298,2]],[79309,[80043,2]],[79313,[79312,2]],[80045,[79313,2]],
  [79265,[80124,1]],[81435,[79265,3]],
  [80898,[80032,2]],[78908,[85203,2]],
  [80113,[85201,3]],[85209,[85208,2]],[79842,[79845,2]],
  [82599,[82684,2]],[87300,[86063,2]],[86059,[86131,2]],[86060,[86059,4]],[86042,[86072,3]],
  [82652,[82703,1]],[82724,[82594,1]],[87033,[86047,1]],[86028,[86104,1]],[86031,[86191,2]],[86131,[86058,2]],
  [mountainOffset+84149,[mountainOffset+84391,3]],
  [mountainOffset+84540,[mountainOffset+84447,1]],[mountainOffset+84404,[mountainOffset+84403,1]],
]);
export function nextNatlanPassage(from:PlannedPoint,to:PlannedPoint) {
  const pair=passage.get(to.id),via=to.script?.via;
  if (!pair || from.id!==pair[0] || from.anchor.id!==to.anchor.id || !via || via[0]?.mode!=="teleport" ||
      pair[1]>via.length || !isNatlanField(from) || !isNatlanField(to)) return;
  // The summit already certifies the ascent. On the west cave quest
  // the stranger and the tapestry share only the outer cave.
  const start=from.script?.entrance?.split("/");
  const next=to.script?.entrance?.split("/");
  if (!start || !next) return;
  // The upper platform is already inside the altar, past the quest
  // trigger. Both ancient road openings lead to the same pre-gate room.
  if (to.id===72406) return start[start.length-1]==="73184" && next[1]==="73184" ? 2 : undefined;
  if (to.id===79299) return start[1]==="80841" && next[1]==="80842" && next[2]==="80826" ? 2 : undefined;
  const common=from.id===mountainOffset+84391 ? 1 : from.id===86131 ? 2 : Math.min(pair[1],next.length);
  if (next.slice(0,common).some((id,i)=>id!==start[i] && +id!==from.id)) return;
  return pair[1];
}
export function natlanBeside(source:PlannedPoint,reward:PlannedPoint) {
  return source.sectionId===reward.sectionId && source.layer===reward.layer &&
    source.script?.entrance===reward.script?.entrance &&
    !!natlanNeeds.get(reward.id)?.ids.includes(source.id) && Math.hypot(source.x-reward.x,source.y-reward.y)<12;
}
