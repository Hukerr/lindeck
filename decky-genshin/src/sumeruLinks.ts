// A prerequisite is only a way to get directions. These links never tick
// another marker, consume items or require all the player's boxes to be empty.
import type { Anchor, PlannedPoint, Target } from "./planner";

// Short continuations between independently addressable sections. Only
// the exact predecessor, confirmed on this trip, can bypass a transfer.
export const stashLinks=new Map<number,number>([[30588,30587],[68420,68419]]);
export const surfaceLinks=new Map<number,number>([
  [68361,68387], [32990,32795], [28826,28827],
  [36785,36837], [36883,36988], [37087,36767],
  [42027,43431], [42035,41943], [42229,41948], [42052,43377],
  [46869,46446], [46927,46560], [47029,46838], [46913,46883],
]);

// A confirmed stop immediately beside a cave, ramp or lift can lead
// straight to the next passage. Only skip the prefix both paths share.
// A manual jump, skip, retry or return still starts from the full route.
export const passageLinks=new Map<number,number>([
  [29164,29003],[29161,29069],[29334,28987],[36869,37157],
  [37078,36779],[36773,41252],[42028,48152],[69845,48145],[46570,46421],
  [31168,29140],[47043,47001],[32875,33065],[38812,38721],
  // Same doorway, then the actual waterway / lift is still required.
  // Do not treat the two floors of Khaj-Nisut as connected this way.
  [62469,29172],[46564,46829],
]);
export function nextPassage(from:PlannedPoint|undefined,to:PlannedPoint) {
  const path=to.script?.entrance, prior=from?.script?.entrance, via=to.script?.via;
  if (!from || !prior || !path || !via || passageLinks.get(to.id)!==from.id || via.length<2 ||
      via.length!==path.split("/").length || (path!==prior && !path.startsWith(prior+"/"))) return;
  const entry=via[via.length-1];
  return entry.mode==="walk" && entry.neededFor?.includes(to.id) ? via.length-1 : undefined;
}

// Filtered walks sometimes omit an entire arc of the main trail.
// Reuse its own start rather than choosing a nearer, unverified entrance.
export function shorterTransfer(from:Target,to:Target,anchor:Anchor) {
  if (from.layer || to.layer || anchor.layer || from.area!==to.area) return false;
  const direct=Math.hypot(from.x-to.x,from.y-to.y);
  return direct>=240 && direct-Math.hypot(anchor.x-to.x,anchor.y-to.y)>=100;
}

const range=(first:number,count:number)=>Array.from({length:count},(_,i)=>first+i);
export const pictures=[29146,29139,29138,29145,29143,29144,29141,29140];
export const latePictures=[36969,36818,36810,42169,42170];
export const room=[...range(28841,8),28926,28927,28928,28772,28773,28774,28787];
export const mora=[29134,29135,29136,29137,32791,32993,33001,33002,33413];
export const slates=[41946,41944,41945,41947,41948,41949];
export const slateBoxes=[42041,42017,42019,42039,42035,42021];
export const lenses=new Map([
  [29299,30692],[29300,30694],[29301,30689],[29302,30676],
  [29303,30701],[29304,30707],[29305,30724],[29306,30726],
]);
export const pieces=[43367,43366,43369,43368,43370];
export const devices=range(43371,7);
export const chessPrizes=new Map([
  [43372,42052],[43371,42053],[43374,42054],[43377,42055],
  [43376,42056],[43375,42057],[43373,42058],
]);
export const buds=[46445,46444,46443,46442,46441,46446];
export const locks=range(29319,16);
export const spirits=new Map([
  [46862,46425],[46863,46428],[46864,46419],[46865,46434],[46866,46435],
  [46867,46437],[46868,46438],[46869,46412],[47014,46423],[47015,46429],
]);

// Where the map lists an action AND its resulting chest, use the check
// action on the first marker. A confirmed mechanism isn't a looted chest.
export const mechanisms=new Map<number,number>([
  [31177,29186],[31179,29186],[31178,29186],[31201,29189],[31189,29250],[31175,31152],[28986,31169],
  [42118,48176],[48177,48176],[37028,39563],[48145,69845],
  [33505,29088],[33508,29088],[33507,29088],[33509,29088],[33506,29088],
  [28988,28872],[28989,29272],[36923,37141],[43414,42235],[42107,42106],
  [31167,28796],[31166,28796],[31165,28796],
  [29008,31126],[29009,31126],[29010,31126],[29102,31133],[29036,31157],[29037,31157],
  [33510,32513],[33511,32510],
  [48057,36954],[48059,36954],[48058,36954],
  [48060,36939],[48061,36939],[48062,36939],[48063,36939],
  [48073,36924],[48074,36924],[48072,36924],
  [37009,36926],[48089,36926],[48090,36926],[48091,36926],[48092,36926],[48093,36926],
  [36943,62466],[48077,62466],[48078,62466],[48079,62466],
  [36927,41252],[36928,41254],[36940,41251],[36994,39446],[36996,41253],
  [48194,42166],[48195,42166],[48196,42166],
  [48156,42168],[48157,42168],[48158,42168],
  [42211,43432],[48143,43432],[48144,43432],
  [48166,62462],[48167,62462],[48168,62462],[48169,62462],[48179,62462],[48180,62462],[42225,62462],
  [48171,42167],[48172,42167],[48173,42167],
  [48186,43434],[48187,43434],[48188,43434],
  [48209,46923],[48210,46923],[48211,46923],
  [48207,62468],[46818,62468],[48206,62468],
  [29072,28788],[29074,28788],[29075,28788],
  [37025,39456],[37024,39456],[37023,39456],
  [98937,37012],[36966,37012],[37017,36867],
  [48086,36965],[48088,37010],[48087,37010],[48085,37019],[48084,37019],[37010,36965],[37019,36965],
  [42235,42237],[42236,42237],[42239,42238],
  [29269,29022],[82093,28794],[36176,33504],[36932,39445],[29101,31134],[31185,31154],
  [36236,36735],[36237,36735],[36238,36735],
  [36879,36925],[36880,36925],[36881,36925],
  [36918,48071],[36919,48070],[36920,48069],
  [48069,36938],[48070,36938],[48071,36938],[36938,39533],[36998,39280],
  [43416,48184],[43415,48185],[48184,43412],[48185,43412],
  [43428,42049],[43429,42049],[77774,42114],[43419,42114],[43417,42114],[43418,42114],
  [46830,47000],[46831,47000],[46832,47000],
  [46874,46873],[46875,46873],[46876,46873],
  [47008,47121],[46834,47121],[47006,47121],[47007,47121],
]);
export const checks=new Set([32803,81509,33409,32516,32517,32518,29297,40884,29003,28980,28981,28979,28977,28990,28991,28992,28993,29048,29049,29335,33407,
  37020,37021,52036,52035,48152,48153,48190,48191,48192,48197,48198,48199,48204,48205,48208,
  34415,36936,36937,36945,39552,40117,43413,53210,99017]);

export function isSumeruCheck(id:number) {
  return mechanisms.has(id) || checks.has(id);
}

export const companions=new Map<number,number>([
  ...lenses,...slateBoxes.map((id,i)=>[id,slates[i]] as const),
  [29045,28988],[37032,37124],[36887,36216],
  // Each drum and mushroom trial pays separately before the shared chest.
  [47012,46856],[46853,46856],[46852,46856],
  ...spirits,...chessPrizes,[42008,43367],[42036,43366],[42016,43369],[42013,43368],[42034,43370],
  [47019,47008],[47020,46834],[47021,47006],[46886,47007],
  [46879,47017],[46880,46882],[46881,47018],[47029,46883],
  [46903,47012],[46904,46853],[46905,46852],
  [36905,39259],[36870,37020],[33411,33412],
]);

// Only these compact puzzles share a physical site beyond the immediate
// neighbour. Long mechanisms (especially the multi-level light beams) must
// still be entered normally, even if their projections overlap on the map.
const singleSite=new Set([29186,29189,29250,31133,36939,36924,36925,42166,42167,42168,43432,43434,46923,62466,36954,31126,62468]);
export function localPair(source:PlannedPoint|undefined,reward:PlannedPoint) {
  return !!source && source.script?.relatedId===reward.id &&
    source.sectionId===reward.sectionId && source.layer===reward.layer &&
    source.script.entrance===reward.script?.entrance &&
    Math.hypot(source.x-reward.x,source.y-reward.y)<=(singleSite.has(reward.id) ? 50 : 16);
}

// A jump to the first of several nearby switches may only walk past other
// switches for this exact reward. No other collectable, room or transfer.
export function localSource(points:readonly PlannedPoint[],index:number,reward:PlannedPoint) {
  if (!localPair(points[index],reward)) return false;
  const count=singleSite.has(reward.id) ? 4 : 1;
  for (let n=1;n<=count;n++) {
    const next=points[index+n];
    if (!next || next.script?.via?.length) return false;
    if (next.id===reward.id) return next.sectionId===reward.sectionId && next.layer===reward.layer;
    if (!localPair(next,reward) || next.script?.field!=="check") return false;
  }
  return false;
}

// A navigation recommendation, not a binding between a stone and a door.
// In the western caves the matching sets cross numbered ranges and floors.
export const stoneSets=new Map<number,number[]>([
  [36980,range(37039,6)],[36979,range(37045,6)],[36978,range(37051,6)],
  [36981,range(37057,6)],[36977,range(37063,6)],[36984,range(37069,6)],
  [36982,range(37075,6)],[36983,[37081,37082,37083,37084,37086,37092]],
  [36986,[37085,37087,37088,37089,37090,37091]],[36985,range(37093,6)],
  [42229,[41896,41897,41898,41899,41900,41943]],[42231,range(41901,6)],
  [42230,range(41907,6)],[42232,range(41913,6)],[42227,range(41919,6)],
  [42233,range(41925,6)],[42228,range(41931,6)],[42234,range(41937,6)],
]);

// Keep large source lists usable with a D-pad. Preserve the itinerary for
// ordered clues. For interchangeable tablets prefer the same region, then
// the same entrance and nearby pins. XY proximity alone cannot select a floor.
export function sourcePages(ids:readonly number[],main:readonly PlannedPoint[],point:PlannedPoint,
  confirmed:readonly number[],visited:readonly number[],interchangeable:boolean) {
  const done=new Set(confirmed),pending=new Set(visited),wanted=new Set(ids);
  const pins=new Map(main.filter(p=>wanted.has(p.id)).map(p=>[p.id,p]));
  const preferred=interchangeable ? stoneSets.get(point.id) : undefined;
  const ordered=singleSite.has(point.id) ? Array.from(pins.keys()) : ids;
  const options=ordered.flatMap(id=>{
    const p=pins.get(id);
    if (!p || done.has(id)) return [];
    const area=p.area===point.area ? 0 : 1;
    const access=p.script?.entrance===point.script?.entrance ? 0 : p.layer===point.layer ? 1 : 2;
    const suggested=preferred?.includes(id) ?? false;
    return [{data:id,label:p.script!.no+" · "+p.chapter!.name,pending:pending.has(id),suggested,
      area,access,distance:Math.hypot(p.x-point.x,p.y-point.y)}];
  }).sort((a,b)=>Number(a.pending)-Number(b.pending) ||
    (interchangeable ? Number(b.suggested)-Number(a.suggested) || a.area-b.area || a.access-b.access || a.distance-b.distance : 0));
  const pages=[];
  for (let start=0;start<options.length;start+=12) {
    const items=options.slice(start,start+12);
    pages.push({data:pages.length,label:(start+1)+"–"+(start+items.length)+" / "+options.length,items});
  }
  return pages;
}

export type Need={name:string; ids:number[]; tip?:string; suggested?:number[]};
const requirements=new Map<number,Need[]>();
function needs(uses:number[],name:string,ids:number[],tip?:string) {
  for (const id of uses) {
    const list=requirements.get(id) ?? [];
    list.push({name,ids,tip});
    requirements.set(id,list);
  }
}
needs([40117,29282,28766,29335,33502,28960,28765,28795,33148,33406],"石柱封印",locks,"烧断全部石锁并击败机关，才会开放湖底挑战。");
needs([33502,28960,28765,28795,33148,33406],"石锁机关秘话",[29335]);
needs([52036,52035],"再生之间 · 先降水",[36945],"先把入口和西屋的火种送回大厅。退水后进侧室，两边元件要连续移动。");
needs([29157],"顺路播种 · 十二处苗圃",range(29307,12),"梦境种完后等服务器刷新，再看开花。拿草神瞳不用集齐种子。");
needs(room,"剪贴簿前八幅",pictures,"第十幅在层岩巨渊地下矿区。背包里要有干枯的种子。");
needs([42050],"绿洲记忆旁的宝箱",[41984,41987,41982],"三朵花调回原处，各自收取记忆，回湖中央的椅子上放好。");
needs([33411],"一摩拉箱",mora);
needs([42043],"石板一至三",slates.slice(0,3));
needs([42044],"石板四至六",slates.slice(3));
needs([...devices,48188,48186,43434,48187,41894],"五枚棋子",pieces,"在神的棋盘放好棋子，推进「已逝去的末日」。");
needs([46869,46867],"忧昙花蕊",buds,"每棵灵谷木需要三枚。先看背包，交一处不用等六枚齐。");
needs([46916],"四处灵光游蜉",[47019,47020,47021,46886]);
needs([37130,36870],"权杖厅 · 先开风场",[37000],"接通两座风碑，激活风场。升空后看神瞳和挑战桩。");
needs([38786],"权杖厅 · 水碑降水",[37000],"水碑和风碑共用一套光束。拿过雷碑的箱子也要检查水位。");
needs([36733,36865,36866],"权杖厅两处火种",[37020,37021],"先完成上层风场与限时挑战，检查两座火炬。两只箱子分别确认。");
needs([28796],"洞内的三处谜题",[31167,31166,31165],"按任务里看见动物的先后顺序解谜，再弹黯道的曲调进入迷宫。");
needs([43579,43580],"居尔之邦权能旁的圣章石",[41931],"巨人峡谷尖碑西北，有两支火把。读木箱上的《远途勘探者留书·其六》，拿过圣章石也要读。");
needs([42226],"下层恒光元件",[48166,48167,48179,48168,48169,48180,42225],"解谜有两处奖励，华丽箱和图纸箱各自确认。");
needs([42108],"四座方碑旁的营地",[42012,41973,43436,42011],"从方碑上方的四叶印飞到对应营地。清怪后回中心核对。");
needs([47101],"浮光鸣召第一场",[47099]);
needs([47100],"浮光鸣召第二场",[47101]);
needs([46945],"浮光鸣召第三场",[47100]);
needs([39533],"雷元素方碑",[48069,48070,48071,36938]);
needs([46856],"三面俱利鼓",[46903,46904,46905]);
needs([42175],"阶池第一轮",[42173]);
needs([42174],"阶池前两轮",[42173,42175]);
needs([28960,28765,28795],"梦境挑战 · 兰提沙",[33502]);
needs([28765,28795],"梦境挑战 · 兰耶多",[28960]);
needs([28795],"梦境挑战 · 兰沙陀",[28765]);

const related=new Map<number,number[]>();
for (const [source,target] of [...mechanisms,...companions]) {
  const ids=related.get(target) ?? [];
  ids.push(source);
  related.set(target,ids);
}
for (const [target,ids] of related) {
  if (target!==39533 && target!==28796) needs([target],spirits.has(ids[0]) ? "对应灵谷木" :
    target===46856 ? "三次跳菇挑战" : target===46883 ? "解开绿色屏障" : target===29186 ? "屏障周围的三个草靶" : slates.includes(target) ? "装有石板的宝箱" : lenses.has(ids[0]) ? "同塔种子镜" :
    pieces.includes(target) ? "装有棋子的宝箱" : devices.includes(ids[0]) ? "对应激活器件" : "关联步骤",ids);
}
// Reuse itinerary order. Same-type tablets are interchangeable, so offer
// every marker of the requested type, without assuming inventory or usage.
export function requirementsAt(id:number,main:readonly PlannedPoint[],stones:Record<number,string>,obelisks:Record<number,string>):readonly Need[] {
  const base=requirements.get(id) ?? [];
  if (room.includes(id)) return [...base,{
    name:"帮助兰那罗",ids:main.filter(p=>p.name==="帮助兰那罗").map(p=>p.id),
    tip:"按解锁进度逐箱核对。查漏看 64 处求助，12 处小游戏另算。",
  }];
  const stoneList=obelisks[id];
  if (!stoneList) return base;
  const types=stoneList.split(" ");
  return [...base,...Array.from(new Set(types),type=>({
    name:type+" × "+types.filter(t=>t===type).length,
    ids:main.filter(p=>stones[p.id]===type).map(p=>p.id),
    suggested:stoneSets.get(id)?.filter(pin=>stones[pin]===type),
  }))];
}
