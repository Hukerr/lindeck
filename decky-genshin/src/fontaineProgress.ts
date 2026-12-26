import type { PlannedPoint } from "./planner";
import type { ReviewNote } from "./journey";

export const isFontaineField=(p:PlannedPoint)=>!!p.script?.field && /^guide:(枫丹|旧日之海):field:/.test(p.sectionId);
export const terrainKeys=["lab","tower"] as const;
export const gates:Record<string,string>={
  dive:"先点亮枫丹神像解锁潜水。水下普攻瞄准异色生物借力。",
  poisson:"白淞镇进洞走木平台，注意头顶和脚下的层差。",
  colors:"湖边救画家，跟「古老的颜色」下潜进海沫村。",
  rain:"先随「细雨将至」修好西摩尔，沿水路去南区。",
  pages:"海沫村先接「秘诲揭示之书」。交页和冥想在两侧。",
  heat:"沸腾湖先别下水。把三个侦测晶体推回湖心。",
  cool:"先在下层灭火、激活水碑。湖水降温后再潜。",
  otters:"先救七只海獭。到团聚点找中层，不要沉底。",
  buoys:"七座海面浮标清完，再进湖心水环找高空宝箱。",
  henry:"先做「真是让人垂涎欲滴！」并核对七个神秘的核心。",
  ann:"先在希望之路附近找纯水精灵，完成安眠处降水。",
  ann2:"水仙的安第二幕。回旋长廊按圈数认箱，不按地图重合点跳。",
  ann3:"完成水仙的安第三幕，再回到塔下。",
  tide:"先在枫丹廷神像旁接「水色潮痕」，跟任务下潜开门。",
  society:"完成水色潮痕，回到学院尽头读桌上的书。",
  fort:"先随剧情或探照灯入堡。监舍、管理、生产区分层。",
  unpaid:"先推进未完成的喜剧。从生产区下层坐北侧电梯。",
  light:"推进「海渊封缠的乖离光」，从水洞进入下层实验室。",
  gears:"先找两枚正齿轮 C 和一枚 T，再上大机器人顶部。",
  research:"推进「枫丹科学院纪事」，按任务开门、取回锚桩。",
  road:"到山洞乘电梯接「通往奇点之路」。别爬山。",
  cores:"机芯元件共七枚。任务给两枚，另外五处见手记。",
  forge:"从骏麟王庭后潜入水道，沿管道去南侧工坊。",
  ore:"先集齐七块神秘的矿石，自动合成胚料后再锻造。",
  bravais:"先在水下岩道锻造始基矿辉晶，再去藏书室。",
  erin:"在茉洁站以东喷泉看石碑，接伊黎耶的野精灵。",
  root:"收齐三把水滴钥匙，完成「在伊黎耶深处」。再按本段入口回访。",
  rudder:"先在锈舵回答问题，用炮击打开石壁入口。",
  cross:"先完成水仙十字结社前置，跟藻海的寻踪进入象限。",
  robot:"跟随「大梦的醒转」进入设施，勿从地表直走。",
  towerDown:"完成「救世者的守灵」并确认高塔已沉，再潜到塔底。",
  wake:"先完成「溪舟的尾波」，再找飞行器上空中平台。",
  mirror:"先做「秘诲揭示之书」及「溪舟的尾波」再进镜。",
  maps:"先开水下大蚌拿藏宝图，再按图去陆地领奖。",
  song:"从佩特莉可镇码头接「谐律上的咏叙诗」。",
  castle:"先解锁乐章。短按定住书页，回书柜长按开门。",
  play:"随第一章进剧场完成演奏，台前的箱子分开拿。",
  oldsea:"先完成古堡第一章，从底层进入旧日之海。",
  prison:"跟「被缚的囚徒」解除斯库拉的锁链。",
  statue:"先解开宫内锁链，再找无名石像开启挑战。",
  waterway:"跟随第三章修好水道，校准后再跟飞鸟。",
  gold:"跟随「安魂曲」进宫，别从外海直游。",
  requiem:"先完成终章，回来检查上层墙边和乐章。",
};
export const gateGroups=[
  {name:"初到枫丹",keys:["dive","poisson","colors","rain","pages","heat","cool","otters","buoys","henry"]},
  {name:"安眠处与学院",keys:["ann","ann2","ann3","tide","society"]},
  {name:"黎翡与科学院",keys:["fort","unpaid","light","gears","research","road","cores","forge","ore","bravais"]},
  {name:"幽林与高塔",keys:["erin","root","rudder","cross","robot","towerDown","wake","mirror","maps"]},
  {name:"佩特莉可与古堡",keys:["song","castle","play"]},
  {name:"旧日之海",keys:["oldsea","prison","statue","waterway","gold","requiem"]},
];
export const oreNotes=[
  "废弃生产区 · 随「一报还一报」逃离，矿道里取。",
  "发条工坊 · 完成奇点之路，回中层大厅。",
  "遗址下层 · 完成乖离光，查实验室水道。",
  "黎翡西侧 · 破坏棘球孢囊全部发光连接点。",
  "实验室上空 · 入东侧水体，借水母炸碎石。",
  "东侧大机器人 · 爬上手臂，或转阀浇花开水环。",
  "学术会堂 · 场力装置外侧的环形建筑顶。",
];
export const partNotes=[
  "工坊双机 · 奇点任务战，掉落两枚。",
  "北边爱心湖 · 击败 S-4711 和 E-13，合掉一枚。",
  "山脉西侧 · 击败新式建造机关 A-112。",
  "西北角 · 用荒元素打机关，唤醒 R-101。",
  "水底 · 用水母贴近潜艇 M-7，放弹再引爆。",
  "千年珍珠骏麟东边 · 潜水捡鸭腿，唤醒 D-503。",
];
export const feeding=[
  "读水族馆的工程师笔记，给幼兽一块鱼肉。",
  "右侧玻璃边对话，去西侧用猎刀鳐救同伴，回来喂鱼。",
  "在珊瑚后找它，去馆外东南清发条机关，回来喂鱼。",
  "去馆外东南借刀鳐能力救同伴，回馆喂鱼。",
  "送它回大海，回馆内海螺旁挖出华丽箱。",
];
const visits=[
  {ids:[50309],name:"呜呜葡萄 · 五次照料",tip:"按现实时间分次来。未触发可约七小时后再试，调游戏时钟无效。"},
  {ids:[52152],name:"心形花丛 · 双人",tip:"需要两位玩家一起站进花丛。"},
  {ids:[54194],name:"长日留痕 · 等傍晚",tip:"把游戏时间调到 17 至 19 点再坐下。"},
  {ids:[50239],name:"海螺 · 调查次数",tip:"若已到调查上限，等服务器次日刷新再来。"},
];
export const fontaineVisit=(id:number)=>visits.find(v=>v.ids.includes(id));
export const supplies=[
  {id:"mineral",name:"神秘的矿石",items:oreNotes},
  {id:"machine",name:"聚能式机芯元件",items:partNotes},
];
const noteIds=new Set([...Object.keys(gates),...supplies.flatMap(s=>s.items.map((_,i)=>s.id+i))]);
function keys(raw:unknown,allow:(id:string)=>boolean) {
  return Array.isArray(raw) ? [...new Set<string>(raw.filter(k=>typeof k==="string" && allow(k)))] : [];
}
export const savedFontaine=(raw:unknown)=>keys(raw,key=>noteIds.has(key));
export const terrainState=(raw:unknown)=>keys(raw,key=>key==="tower" || key==="lab");

export function fontaineDeparture(point:PlannedPoint,done:string[],earlier:string[]) {
  const gate=point.chapter?.gate;
  if (gate==="lab") return earlier.includes(gate) ? "按凝水体移位前导航。位置不符可在侧栏切换。" : "按凝水体移位后导航。位置不符可在侧栏切换。";
  if (gate==="tower") return earlier.includes(gate) ? "按沉塔前导航。水下阶段可在侧栏切换。" : "按沉塔后导航。塔还在水面时请切换到沉前。";
  if (gate==="towerDown" && earlier.includes("tower")) return "还在沉塔前。先推进剧情或暂缓本段。";
  return gate && !done.includes(gate) ? gates[gate] : undefined;
}
export function fontaineReview(point?:PlannedPoint):ReviewNote|undefined {
  if (!point || !isFontaineField(point)) return;
  const gate=point.chapter?.gate;
  if (point.name==="枫丹地灵龛") return "key";
  if (point.id===52152) return "coop";
  if (fontaineVisit(point.id)) return "day";
  if (gate==="tower" || gate==="towerDown" || gate==="lab") return "terrain";
  if (gate==="ore" || gate==="bravais" || gate==="cores" || gate==="gears") return "key";
  if (point.name==="限时挑战") return "challenge";
  if (point.layer===2 || point.layer===3) return "water";
  if (gate && gate!=="dive") return "quest";
  return point.layer ? "path" : undefined;
}
