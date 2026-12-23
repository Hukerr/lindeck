import type { PlannedPoint } from "./planner";
import type { ReviewNote } from "./journey";

// These are the player's own notes, not inferred quest flags. A route must
// remain playable even if every box is unchecked.
export const prerequisites = [
  {key:"permit",name:"离岛通行凭证",tip:"跟主线完成「离岛逃离计划」，再做「千里之信」领取凭证。"},
  {key:"lens",name:"留念镜",tip:"从绀田村开始「神樱大祓」，在「祭神奏上」中到鸣神大社取得。"},
  {key:"seed17",name:"神樱 17 级",tip:"供奉雷之印，解锁可通过中阶若雷结界的雷种子。"},
  {key:"seed37",name:"神樱 37 级",tip:"通过上阶若雷结界。仍需从枝条取得雷种子。"},
  {key:"furnace",name:"神无冢 · 炉心破障",tip:"从九条阵屋接「踏鞴物语」，用三座崩炮破障。后续任务跨现实日。"},
  {key:"rain",name:"八酝岛 · 雷雨解除",tip:"完成「远吕羽氏遗事」对应区域的镇物修复，再做火把等解谜。"},
  {key:"heart",name:"海祇岛 · 月浴之渊",tip:"收集四枚御灵珠，解除「海祇之心」的封印。"},
  {key:"storm",name:"清籁岛 · 雷暴解除",tip:"完成「清籁逐雷记」，封印四处镇石，解锁高空锚点。"},
  {key:"feather",name:"鹤观 · 奇特的羽毛",tip:"完成「清籁逐雷记」后推进「雾海纪行」，第二日取得小道具，装备后对雷鸟雕像使用。"},
  {key:"fog",name:"鹤观 · 迷雾解除",tip:"「雾海纪行」共四个现实日，完成后再找幻影。奇馈宝箱可改日核对。"},
  {key:"gate",name:"渊下宫 · 入口已开",tip:"完成「月浴之渊」和「止水之潘」，从珊瑚宫的漩涡进入。"},
  {key:"cycle",name:"白夜与常夜切换",tip:"跟随「龙蛇洞宫试炼记」解锁机关。遇到残影先切常夜，遇到遮挡检查昼夜。"},
  {key:"trials",name:"三处试炼岛",tip:"完成「龙蛇洞宫试炼记」，常夜到蛇心之地接「厄瑞玻斯的秘密」。"},
  {key:"mirror",name:"镜中图书馆",tip:"在「龙蛇藏归辑录」交齐五本书，镜子内外的键纹需分别拾取。"},
];

export function savedPrerequisites(value:unknown) {
  return prerequisites.filter(item=>Array.isArray(value) && value.includes(item.key)).map(item=>item.key);
}

export function isInazumaField(point:PlannedPoint) {
  return !!point.script?.field && (point.sectionId.startsWith("guide:稻妻:field:") || point.sectionId.startsWith("guide:渊下宫:field:"));
}

// Each seal, its reward and the key picked up elsewhere have independent
// ledger IDs. A switch changes visibility, never the player's inventory.
export const sealGroups: {reward:number; night:number[]; day:number[]; tip:string}[] = [
  {reward:70022738, night:[70022251,70022237,70022261,70022274,70022236], day:[], tip:"解封后与阿倍良久对话，完成试炼再领箱。"},
  {reward:70022731, night:[], day:[70022260,70022235], tip:"解开两处封锁后在原地找普通箱。"},
  {reward:70022746, night:[70022275], day:[70022262,70022238], tip:"在同一遗迹切换昼夜，解齐三印后开箱。"},
  {reward:70022748, night:[], day:[70022750,70022754], tip:"从高处滑到悬崖夹层，两印都在洞里。"},
  {reward:70022749, night:[70022285,70022263,70022252,70022276,70022239], day:[], tip:"五印全开后核对珍贵箱。"},
  {reward:70022921, night:[], day:[70022259,70022293], tip:"两印在悬崖下的洞穴里。"},
  {reward:70022760, night:[70022286], day:[70022266,70022277], tip:"切换一次昼夜，检查祭坛附近精致箱。"},
  {reward:70022756, night:[70022264,70022241,70022240,70022265], day:[], tip:"在地下废墟解印，不要到上层祭坛找。"},
  {reward:70022757, night:[70022287,70022288], day:[70022244], tip:"切换昼夜解三印，再核对精致箱。"},
  {reward:70022759, night:[70022245,70022254], day:[], tip:"两印全开后检查普通箱。"},
  {reward:70022761, night:[70022253,70022279,70022242,70022278,70022267], day:[], tip:"与阿倍良久对话，准备击败火、水、雷三名深渊法师。"},
  {reward:70022762, night:[], day:[70022273,70022250,70022284], tip:"解三印后核对精致箱。"},
  {reward:70022764, night:[70022280,70022289,70022243], day:[], tip:"解三印后核对精致箱。"},
  {reward:70021692, night:[70022256,70022269,70022247], day:[], tip:"开箱后出现仙灵，关系到中间的华丽箱。"},
  {reward:70022922, night:[70022282,70022270,70022257,70022248,70022271], day:[], tip:"找阿倍良久接试炼，准备击败三只兽境猎犬。"},
  {reward:70021688, night:[70022290,70022258,70022283], day:[], tip:"迷宫旁解三印后开精致箱。"},
  {reward:70021697, night:[70022268,70022281], day:[], tip:"从锚点下滑，洞口左转，在下层开精致箱。"},
  {reward:70022758, night:[70022246,70022255], day:[], tip:"解两印后核对精致箱。"},
  {reward:70023031, night:[70022272,70022291], day:[], tip:"在研究所解开两印，领取普通箱。"},
];

// The sachet only appears at the fifth meeting. A player arriving from
// Una may not yet have completed any of the first four conversations.
export const kitoMeetings=[19405,19411,19407,19406,19409];

export const supplies: {name:string; uses:number[]; items:[number,string][]}[] = [
  {name:"绀田村 · 锈蚀的钥匙",uses:[12827],items:[[13794,"井下藏宝室桌上"]]},
  {name:"御影炉心 · 兵库钥匙",uses:[13760,12923],items:[
    [13755,"北边烟囱裂缝"],[13690,"炉心高屋顶"],[12227,"南边断桥桥头"]]},
  {name:"八酝岛 · 遗落的文本",uses:[13885],items:[
    [14599,"名椎滩西岸"],[91887,"西岸营地帐篷"],[14144,"绯木村附近"],[14145,"蛇骨矿洞南方"]]},
  {name:"林藏埋宝 · 信件",uses:[17535],items:[[17537,"珊瑚宫东北营地"]]},
  {name:"清籁丸 · 上层舱门",uses:[47781],items:[[17230,"上层 · 锈蚀的钥匙"]]},
  {name:"清籁丸 · 下层舱门",uses:[17369,15846],items:[[17348,"下层 · 完整的钥匙"]]},
  {name:"知比山 · 如星的宝珠",uses:[19219,19256],items:[
    [19216,"雷鸟壁画后"],[19215,"雷鸟像密室"],[19214,"沿破洞向上爬"]]},
  {name:"鹤观 · 七块石板",uses:[19257],items:[
    [19247,"千来神祠"],[19248,"知比山外 · 顺时针"],[19249,"知比山外 · 移石"],
    [19245,"菅名山"],[19246,"茂知祭场北侧"],[19244,"茂知祭场南侧"],[19321,"惑饲滩"]]},
  {name:"鹤观 · 木户的香包",uses:[19410],items:[[19409,"与木户、木奈第五次对话"]]},
  {name:"渊下宫 · 密室",uses:[70022904,70022739],items:[[70021754,"北部密室的钥匙"]]},
  {name:"渊下宫 · 蛇心祭坛",uses:[70022928],items:[[70022854,"西南密室符号顺序"]]},
  {name:"伊达的挑战 · 钥匙",uses:[70021737],items:[[70023182,"第一处迷宫下方找伊达"]]},
];

export function savedSupplies(value:unknown) {
  const known=supplies.flatMap(group=>group.items.map(([id])=>id));
  return Array.isArray(value) ? known.filter(id=>value.includes(id)) : [];
}

// These are only reminders. Validate the actual route and point on use,
// since the inactive resume card only loads one route.
export type InazumaMark={route:string;id:number};
export function savedReturns(value:unknown):InazumaMark[] {
  if (!Array.isArray(value)) return [];
  const result:InazumaMark[]=[];
  for (const mark of value) {
    if (typeof mark?.route!=="string" || mark.route.length>64 ||
        !/^guide:(稻妻|渊下宫):/.test(mark.route) || !Number.isSafeInteger(mark.id) ||
        result.some(m=>m.id===mark.id && m.route===mark.route)) continue;
    result.push({route:mark.route,id:mark.id});
    if (result.length>=256) break;
  }
  return result;
}

const multiDay=new Set([14512,14545,14546,14027,14028,14026,13904,14494,14468,17618,17756,17797,19410,23044]);
const supplyGates=new Set(supplies.flatMap(group=>group.uses));
const sealRewards=new Set(sealGroups.map(g=>g.reward));

export function inazumaReview(point?:PlannedPoint):ReviewNote | undefined {
  if (!point || !isInazumaField(point)) return;
  if (point.name==="奇馈宝箱" || multiDay.has(point.id)) return "day";
  if (point.name==="稻妻地灵龛" || point.name.startsWith("封锁点") || supplyGates.has(point.id) || sealRewards.has(point.id)) return "key";
  if (point.name==="限时挑战") return "challenge";
  if (point.name==="幻影" || point.id===14007 || point.id===70021595 || point.id===70021734 || /留念镜|羽毛|神樱大祓|踏鞴物语|清籁逐雷记|月浴之渊|任务「/.test(point.tip)) return "quest";
  if (/雷种子|若雷结界/.test(point.tip)) return "barrier";
  if (/白夜|常夜|昼夜/.test(point.tip)) return "cycle";
  if (point.layer) return "height";
  return undefined;
}
