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
  {key:"mirror",name:"镜中图书馆",tip:"常夜在图书馆找绘真接「龙蛇藏归辑录」。交书后放回书架，穿过镜子，内外的键纹分别拾取。"},
  {key:"children",name:"法厄同们全跳舞",tip:"常夜找久利由卖，向七座御陵各献一颗珊瑚真珠。交付「许伯利翁哀歌」取得的神舆之辔，任务完成后再找七位残影。"},
];

// Some of the books come from a different map or from a follow-up puzzle.
// Keep these flags separate from both the chest ledger and the mirror unlock.
export const books=[
  {key:"bookDragon",name:"常世国龙蛇传",ids:[70021637],tip:"出发前可在稻妻城八重堂购买。已有这本书就不用再回城。"},
  {key:"bookLight",name:"光昼影底集",ids:[70021680,70026452],tip:"大日御舆密室切常夜激活墙上图案。去蛇心祭坛按墙上三角数从少到多穿门，开箱取书。"},
  {key:"bookSun",name:"日月前事",ids:[70023430,70023431],tip:"常夜先与大仓、大岛交谈。去蛇心南岛找安贞，捡核心启动守卫，调查守卫原先坐的位置，再向安贞回报。"},
  {key:"bookLab",name:"深海龙蜥实验记录",ids:[70022358],tip:"从大日御舆北面乘蛇回捷径去研究所。找宫地接「三色档案」，开冰碑的门，击败龙蜥后调查。"},
  {key:"bookWater",name:"白夜国地理水文考",ids:[70021687,70021653],tip:"完成伊达两座迷宫，交两份认可状，进常夜灵庙密室开书箱。"},
];

// The island walk is geographic. Some second visits are encountered long
// before the first one, especially Chouji in Inazuma City. Offer a detour
// to an actual source marker, never assume that a quest was completed.
export const followUps=[
  {at:[16318],source:16319,label:"东北侧的雷灵"},
  {at:[12670],source:26714,label:"空中的继电石"},
  {at:[19544],source:19415,label:"千来神祠找音乃"},
  {at:[19559],source:19413,label:"伊部的钓鱼点"},
  {at:[19558],source:19412,label:"蛎罗的藏宝线索"},
  {at:[19561],source:19414,label:"找岻伽拼藏宝图"},
  {at:[19560],source:19408,label:"找知世点雷石"},
  {at:[70021606,70022742],source:70022752,label:"西侧巨石下的洞口"},
  {at:[70022905],source:70023075,label:"两支火把的密室"},
  {at:[70022903,70021754],source:70022751,label:"入口的三盏吊灯"},
  {at:[14028],source:14027,label:"踏鞴砂找长次"},
  {at:[14468],source:14026,label:"保本家门口的竹篮"},
  {at:[14494],source:13904,label:"蛇神之首的异人龛"},
  {at:[17740,17744,17756],source:17618,label:"小卷首日占卜地点"},
  {at:[19241,19236,19237],source:19219,label:"知比山地下宝珠壁画"},
  {at:[14545],source:14512,label:"花圃第一箱"},
  {at:[14546],source:14545,label:"花圃第二箱"},
  {at:[70021687,70021653],source:70021737,label:"伊达的第二座迷宫"},
  {at:[70026452],source:70021680,label:"大日御舆密室的图案"},
  {at:[70022299],source:70021691,label:"西北侧的飘浮灵箱"},
  {at:[70022300],source:70021694,label:"中庭的法师箱"},
  {at:[70022301],source:70021692,label:"三枚键纹解锁的箱子"},
];

// Only contiguous interactions at the same obstacle are safe shortcuts.
// Proximity alone cannot tell two heights or the sides of a locked door apart.
const besideReward=new Set([14600,14601,14029,17301,16346,19191,70022356]);
export function islandPair(source:PlannedPoint|undefined,reward:PlannedPoint) {
  return !!source && besideReward.has(source.id) && source.script?.relatedId===reward.id &&
    source.layer===reward.layer && source.sectionId===reward.sectionId &&
    source.script.entrance===reward.script?.entrance &&
    Math.hypot(source.x-reward.x,source.y-reward.y)<=12;
}

export const libraryIds=[70021734,70021595,70022333];
export const poolCrates=[68272,68273,68270,68271];

export function beforeDrain(p:PlannedPoint) {
  return p.id===17756 || (p.sectionId==="guide:稻妻:field:68272" && !poolCrates.includes(p.id));
}

export function earlierVisit(id:number) {
  return followUps.find(lead=>lead.at.includes(id));
}

export function savedPrerequisites(value:unknown) {
  if (!Array.isArray(value)) return [];
  return [...prerequisites,...books].filter(item=>value.includes(item.key)).map(item=>item.key);
}

export function isInazumaField(point:PlannedPoint) {
  return !!point.script?.field && (point.sectionId.startsWith("guide:稻妻:field:") || point.sectionId.startsWith("guide:渊下宫:field:"));
}

// Each seal, its reward and the key picked up elsewhere have independent
// ledger IDs. A switch changes visibility, never the player's inventory.
export const sealGroups: {reward:number; night:number[]; day:number[]; tip:string}[] = [
  {reward:70022738, night:[70022251,70022237,70022261,70022274,70022236], day:[], tip:"试炼后找阿倍良久再谈，拿狭间的供奉。"},
  {reward:70022731, night:[], day:[70022260,70022235], tip:"解开两处封锁后在原地找普通箱。"},
  {reward:70022746, night:[70022275], day:[70022262,70022238], tip:"在同一遗迹切换昼夜，解齐三印后开箱。"},
  {reward:70022748, night:[], day:[70022750,70022754], tip:"从高处滑到悬崖夹层，两印都在洞里。"},
  {reward:70022749, night:[70022285,70022263,70022252,70022276,70022239], day:[], tip:"五印全开后核对珍贵箱。"},
  {reward:70022921, night:[], day:[70022259,70022293], tip:"两印在悬崖下的洞穴里。"},
  {reward:70022760, night:[70022286], day:[70022266,70022277], tip:"切换一次昼夜，检查祭坛附近精致箱。"},
  {reward:70022756, night:[70022264,70022241,70022240,70022265], day:[], tip:"在地下废墟解印，不要到上层祭坛找。"},
  {reward:70022757, night:[70022287,70022288], day:[70022244], tip:"切换昼夜解三印，再核对精致箱。"},
  {reward:70022759, night:[70022245,70022254], day:[], tip:"两印全开后检查普通箱。"},
  {reward:70022761, night:[70022253,70022279,70022242,70022278,70022267], day:[], tip:"战后再找阿倍良久，拿蛇心的供奉。"},
  {reward:70022762, night:[], day:[70022273,70022250,70022284], tip:"解三印后核对精致箱。"},
  {reward:70022764, night:[70022280,70022289,70022243], day:[], tip:"解三印后核对精致箱。"},
  {reward:70021692, night:[70022256,70022269,70022247], day:[], tip:"开箱后出现仙灵，关系到中间的华丽箱。"},
  {reward:70022922, night:[70022282,70022270,70022257,70022248,70022271], day:[], tip:"战后再找阿倍良久，拿庙前的供奉。"},
  {reward:70021688, night:[70022290,70022258,70022283], day:[], tip:"迷宫旁解三印后开精致箱。"},
  {reward:70021697, night:[70022268,70022281], day:[], tip:"从锚点下滑，洞口左转，在下层开精致箱。"},
  {reward:70022758, night:[70022246,70022255], day:[], tip:"解两印后核对精致箱。"},
  {reward:70023031, night:[70022272,70022291], day:[], tip:"在研究所解开两印，领取普通箱。"},
];

// Share the same departure checks across island, special and catch-up
// walks, even if the original first point isn't present in the subset.
const departureChecks=[
  {key:"",sections:[17997,68272],hint:"水月池第一次降水后，先捞四只木匣。第二次排水后可能消失。"},
  {key:"permit",sections:[13296,12272],hint:"离岛未放行，先做「离岛逃离计划」和「千里之信」。"},
  {key:"lens",sections:[12827,12744,12598,14030,14195,13365],hint:"带上留念镜。「祭神奏上」途中到鸣神大社领取。"},
  {key:"seed37",sections:[13365],hint:"本段有上阶结界。神樱 37 级后仍要携带雷种子，其余点可先收。"},
  {key:"seed17",sections:[14030,15874,68272],hint:"本段有中阶结界。神樱未到 17 级可先跑其余点。"},
  {key:"furnace",sections:[12890,12227],hint:"炉心有屏障时，先到九条阵屋接「踏鞴物语」，用三座崩炮破障。"},
  {key:"rain",sections:[13663,12360],hint:"雷雨妨碍解谜时，找梶接「远吕羽氏遗事」，修复镇物。"},
  {key:"heart",sections:[15883],hint:"先做「月浴之渊」，集齐四枚御灵珠再去瀑布旁的洞口。"},
  {key:"storm",sections:[15896,15875,17630,17236,18789],hint:"先做「清籁逐雷记」，封印四座镇石，解锁高空锚点。"},
  {key:"feather",sections:[19247,19248,18717,19241,19257],hint:"解雷鸟机关要奇特的羽毛。「雾海纪行」第二日领取并装备。"},
  {key:"fog",sections:[19410,23044,19405,19411,19407,19406,19409,19414,19561,19413,19408,19404],
    hint:"先完成「雾海纪行」第四日，再找鹤观幻影。"},
  {key:"gate",sections:[21740],hint:"先做「月浴之渊」和「止水之潘」，从珊瑚宫漩涡进入。"},
  {key:"cycle",sections:[21749,21753,22751,23185,21770],hint:"先跟「龙蛇洞宫试炼记」到大日御舆，解锁白夜与常夜切换。"},
  {key:"mirror",sections:[21734],hint:"先做「龙蛇藏归辑录」交齐五本书，再穿过图书馆的镜子。"},
  {key:"children",sections:[23177],hint:"先完成「法厄同们全跳舞」。七处各献一颗珊瑚真珠，交神舆之辔。"},
  {key:"trials",sections:[24435,24437,22105],hint:"先在常夜到蛇心之地接「厄瑞玻斯的秘密」，按分段提示上岛。"},
];

export function departureHint(point:PlannedPoint,done:string[],confirmed:number[]=[]) {
  if (!isInazumaField(point)) return;
  const section=Number(point.sectionId.split(":").pop());
  const checks=departureChecks.filter(c=>c.sections.includes(section) && !done.includes(c.key) &&
    (c.key!=="" || !poolCrates.every(id=>confirmed.includes(id))) &&
    !(c.key==="seed17" && done.includes("seed37")));
  if (checks[0]?.key==="lens" && checks[1]?.key==="seed37") return "带留念镜。上阶结界需神樱 37 级并携带雷种子，未达可先收其他点。";
  return checks[0]?.hint;
}

// Count only outstanding seals by their actual glyph. A confirmed pickup
// might already have been used, so don't present this as bag inventory.
export function sealNeeds(points:PlannedPoint[],confirmed:number[]) {
  const counts=new Map<string,number>();
  for (const p of points) {
    if (confirmed.includes(p.id)) continue;
    const glyph=p.name.slice(-1);
    counts.set(glyph,(counts.get(glyph) ?? 0)+1);
  }
  return [..."ⅠⅡⅢⅣⅤ"].filter(k=>counts.has(k)).map(k=>k+"×"+counts.get(k)).join("、");
}

// Suggest only the missing glyphs from this seal or its reward group.
// This is a list of unconfirmed locations, never an inventory estimate.
export function keySources(current:PlannedPoint,keys:PlannedPoint[],seals:PlannedPoint[],
    confirmed:number[],pending:number[],done:string[],includeChecked=false) {
  const group=sealGroups.find(g=>g.reward===current.id);
  const needed=group ? [...group.day,...group.night] : [current.id];
  const glyphs=new Set(seals.filter(s=>needed.includes(s.id) && !confirmed.includes(s.id)).map(s=>s.name.slice(-1)));
  if (!glyphs.size) return [];
  const score=(p:PlannedPoint)=>{
    const unavailable=(libraryIds.includes(p.id) && !done.includes("mirror")) ||
      (p.anchor.id>=70021592 && !done.includes("trials"));
    return Number(pending.includes(p.id))*20000+Number(unavailable)*10000+
      Math.hypot(p.x-current.x,p.y-current.y);
  };
  return keys.filter(p=>glyphs.has(p.name.slice(-1)) && (includeChecked || !confirmed.includes(p.id)))
    .sort((a,b)=>score(a)-score(b));
}

export function sealPhase(id:number) {
  const group=sealGroups.find(g=>g.day.includes(id) || g.night.includes(id));
  return group ? group.day.includes(id) ? "白夜" : "常夜" : undefined;
}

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
  {name:"许伯利翁哀歌 · 三份供奉",uses:[70023179,70023177],items:[
    [70022738,"狭间的供奉"],[70022761,"蛇心的供奉"],[70022922,"庙前的供奉"]]},
  {name:"伊达的挑战 · 钥匙",uses:[70021737],items:[[70023182,"第一处迷宫下方找伊达"]]},
];

export function savedSupplies(value:unknown) {
  const known=supplies.flatMap(group=>group.items.map(([id])=>id));
  return Array.isArray(value) ? known.filter(id=>value.includes(id)) : [];
}

// These are only reminders. Validate the actual route and point on use,
// since the inactive resume card only loads one route.
export type FieldMark={route:string;id:number;borrowed?:true};
export const canBorrow=(id:string)=>/^guide:(蒙德:complete|稻妻:(complete|crates)|须弥:complete|枫丹:complete|旧日之海|纳塔:(complete|totems)|远古圣山|(挪德卡莱|至冬):(complete|stashes)|霜月|空之神殿(:stashes)?|渊下宫:(complete|seals|keys))$/.test(id);
// One reminder per public target, even across specialist walks. The old
// 256-row cutoff was smaller than Sumeru's main walk alone (319 chapters).
const maxReturns=1008+127+340+59+2202+500+65+1533+226+1630+172+1032+1061+555+1141+261;
export function savedReturns(value:unknown):FieldMark[] {
  if (!Array.isArray(value)) return [];
  const result:FieldMark[]=[],seen=new Set<number>();
  for (const mark of value) {
    if (typeof mark?.route!=="string" || mark.route.length>64 ||
        !/^guide:(?:(蒙德|稻妻|渊下宫|须弥|枫丹|纳塔|挪德卡莱|至冬):|(旧日之海|远古圣山|霜月|空之神殿)(?::|$))/.test(mark.route) || !Number.isSafeInteger(mark.id) ||
        mark.id<=0 || seen.has(mark.id)) continue;
    seen.add(mark.id);
    const borrowed=mark.borrowed===true && canBorrow(mark.route);
    result.push(borrowed ? {route:mark.route,id:mark.id,borrowed:true} : {route:mark.route,id:mark.id});
    if (result.length>=maxReturns) break;
  }
  return result;
}

const multiDay=new Set([14512,14545,14546,14027,14028,14026,13904,14494,14468,17618,17740,17744,17756,17797,14449,19410,23044]);
const supplyGates=new Set(supplies.flatMap(group=>group.uses));
const sealRewards=new Set(sealGroups.map(g=>g.reward));

export function inazumaReview(point?:PlannedPoint):ReviewNote | undefined {
  if (!point || !isInazumaField(point)) return;
  if (point.name==="奇馈宝箱" || multiDay.has(point.id)) return "day";
  if (point.name==="幻影" || earlierVisit(point.id)) return "quest";
  if (point.name==="稻妻地灵龛" || point.name.startsWith("封锁点") || supplyGates.has(point.id) || sealRewards.has(point.id)) return "key";
  if (point.name==="限时挑战") return "challenge";
  if (point.id===14007 || point.id===70021595 || point.id===70021734 || point.id===70022333 || /留念镜|羽毛|神樱大祓|踏鞴物语|清籁逐雷记|月浴之渊|任务「/.test(point.tip)) return "quest";
  if (/雷种子|若雷结界/.test(point.tip)) return "barrier";
  if (/白夜|常夜|昼夜/.test(point.tip)) return "cycle";
  if (point.layer) return "height";
  return undefined;
}
