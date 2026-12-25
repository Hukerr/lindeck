import type { PlannedPoint, Plan } from "./planner";
import type { Via } from "./checkpoints";
import type { ReviewNote } from "./journey";

export const mondMemos:Record<string,string>={
  story:"已供奉首颗风神瞳，神像达到二级",
  dragon:"已解除风龙废墟外围风障",
  wind:"已到冒险等阶20并完成「巨龙与自由之歌」",
  boar:"已接「山有林猪粗嗅花」",
  tower:"「寂静之塔下的风向」已打开遗迹通道",
  start:"已接「山中之物」",gust:"已向玉霞回报洞口的气流",report:"已向玉霞交付「山中之物」",
  tree:"已启动忍冬之树碎片",pit:"已启动近郊地下碎片",lake:"已启动星荧洞底碎片",
  first:"已启动山顶第一枚碎片",second:"已启动山顶第二枚碎片",third:"已启动山顶第三枚碎片",
  lost:"已完成「雪山迷踪」",tooth:"已将第一颗牙齿交给营地的乌尔班查看",
  boxDoor:"已用三匣打开密室",sword:"已用八碑打开旧宫石门",
};
export const memoGroups=[
  {name:"蒙德与荆夫港",keys:["story","dragon","wind","boar","tower"]},
  {name:"山中之物",keys:["start","tree","gust","pit","lake"]},
  {name:"山顶再次解冻",keys:["first","second","third","report"]},
  {name:"雪山支线与两扇门",keys:["lost","tooth","boxDoor","sword"]},
];
export function savedMond(value:unknown) {
  return Array.isArray(value) ? Object.keys(mondMemos).filter(k=>value.includes(k)) : [];
}
export function mondCount(value:unknown,max:number) {
  return typeof value==="number" && Number.isInteger(value) && value>=0 && value<=max ? value : 0;
}
type Journal={mondDone:string[];mondFox:number;mondSeals:number};
export function mondVisit(id:number) {
  if (id===7592 || id===7591) return {name:"雪狐投喂",ids:[7592,7591]};
  if (id===95659) return {name:"古蒙德宗室之印",ids:[95659]};
  if (id===6451) return {name:"双人爱心岛",ids:[6451]};
  if (id===7615 || id===7628) return {name:"剧情暖仙灵",ids:[7615,7628]};
  return undefined;
}
export function foxHint(count:number) {
  return count<5 ? "已喂 "+count+"/5 次。现实每天交两颗树莓，调游戏时钟无效。不要攻击狐狸。" :
    "已喂五次。下次服务器日刷新后回营地查珍贵箱，再核对玉髓。";
}
export function mondRevisit(id:number,s:Journal) {
  if (id===7592 || id===7591) return foxHint(s.mondFox);
  if (id===95659) return "宗室之印 "+s.mondSeals+"/2。"+(s.mondSeals===2 ? "沿遗迹一层西侧找密藏。" : "掉落随机，以背包为准。");
  if (id===6451) return "联机两人同站心形圈内，由房主开箱。";
  if (id===7615 || id===7628) return "看阿贝多传说任务「实验之末，枯荣」的进度。";
  return undefined;
}

export const campTitles={
  start:"到北营地接任务",gust:"调查风口，再回营汇报",report:"调查钉子下方，再回营交任务",
};
export type CampKey=keyof typeof campTitles;

export function campChoices(p:PlannedPoint):CampKey[] {
  if (!p.script?.field || !p.sectionId.startsWith("guide:蒙德:field:")) return [];
  const gate=p.chapter?.gate;
  if (gate==="start") return ["start"];
  if (gate==="tree") return ["start","gust"];
  if (gate==="peak" || p.id===7444) return ["report"];
  if (["statue","arena","icePit","star","cavern","climb"].includes(gate ?? "")) return ["gust"];
  return [];
}

// Each visit ends at the same NPC but uses a different objective. Neither
// an unlocked waypoint nor a checked chest says which dialogue is current.
export function campSteps(plan:Plan,p:PlannedPoint,key:CampKey) {
  if (plan.id!=="guide:蒙德" || plan.mapId!==2 || !campChoices(p).includes(key)) return;
  const camp=plan.anchors.find(a=>a.id===6538),npc=plan.references?.get(7120);
  if (!camp || !npc) return;
  const steps:Via[]=[];
  const warp=(a:typeof camp,tip:string)=>steps.push({x:a.x,y:a.y,name:a.name,mode:"teleport",manual:true,tip});
  let start=camp,note="已经在任务栏看到「山中之物」就可以直接去调查奇怪的冰。";
  let talk="与玉霞对话，询问奇怪的冰。可顺便找乔尔接「雪山迷踪」。";
  if (key!=="start") {
    const wind=key==="gust";
    const origin=plan.anchors.find(a=>a.id===(wind ? 6537 : 6609));
    const goal=wind ? plan.references?.get(71012) :
      plan.variants?.find(r=>r.id==="guide:蒙德:complete")?.points.find(t=>t.id===6432);
    if (!origin || !goal) return;
    start=origin;
    note=wind ? "启动忍冬之树碎片后再去。任务已提示解冻其余碎片就可跳过。" :
      "先启动山顶三枚碎片，等寒天之钉升起、冰面裂开。";
    warp(origin,wind ? "传送到龙脊雪山神像，留在同层平台上。" :
      "从寒天之钉锚点出发。已经在平台上可直接往下看。");
    steps.push({x:goal.x,y:goal.y,mode:"walk",manual:true,
      name:wind ? "神像南侧洞口 · 调查气流" : "秘境前 · 调查下方区域",
      tip:wind ? "向西南进洞，岔路直走。遇强风停下，等任务提示向玉霞回报。" :
        "向东北下到冰面裂开的凹坑，走到秘境前，等任务提示回报。"});
    talk=wind ? "找玉霞说起洞中的气流。任务更新后，再去近郊和星荧洞窟。" :
      "找玉霞汇报山顶的情况。看到任务结算后再记下交付。";
  }
  warp(camp,"传送到雪山北营地锚点，沿路向西找帐篷。");
  steps.push({...npc,name:"北营地 · 玉霞",mode:"walk",manual:true,tip:talk});
  return {key,start,steps,title:campTitles[key],note};
}

type IceSite={key:string;name:string;rocks:[number,string][];action:string};
const sites:Record<number,IceSite>={
  7179:{key:"tree",name:"忍冬之树",rocks:[[6826,"西北坡"],[6735,"北边"],[6770,"东边"],[6764,"西南侧"]],
    action:"带红石回树根打蓝冰一次。"},
  7364:{key:"pit",name:"近郊地下",rocks:[[69700,"西边"],[69699,"北角"],[69698,"东侧"],[69697,"东北铁门内"]],
    action:"回坑底打中央蓝冰一次。"},
  6938:{key:"lake",name:"星荧洞底",rocks:[[6679,"湖西岸"],[6713,"南岸"],[7394,"背面西北通道"],[7390,"背面东北通道"]],
    action:"确认挑战已去罩，再带红石回湖中打一击。"},
  6636:{key:"first",name:"山顶第一处",rocks:[[7393,"南边守卫旁"]],
    action:"朝高处最近的碎片射一箭，飞过去点启动。"},
  6549:{key:"second",name:"山顶第二处",rocks:[[7395,"霜铠王平台"]],
    action:"击败霜铠王后取红石，瞄准上方第二枚碎片，射中后靠近启动。"},
  7444:{key:"third",name:"山顶第三处",rocks:[[7392,"风场对面的高台"]],
    action:"沿山脊点风碑，穿过风圈取红石，射最后一枚碎片，别忘了飞过去启动。"},
};
export const iceSite=(id:number)=>sites[id];
export function quartzSteps(plan:Plan,p:PlannedPoint):Via[]|undefined {
  const site=sites[p.id];
  if (!site || plan.id!=="guide:蒙德" || plan.mapId!==2 || !plan.references ||
      !p.script?.field || !p.sectionId.startsWith("guide:蒙德:field:")) return;
  const steps:Via[]=[];
  for (const [id,place] of site.rocks) {
    const rock=plan.references.get(id);
    if (!rock) return;
    const extra=id===69697 ? "先把两只暖仙灵送回座，进铁门。" :
      id===7394 || id===7390 ? "沿洞底绕到碎片背后，遇碎石先打破。" : "";
    const mining="打碎红矿并拾取，下一击留给碎片。";
    const single=site.rocks.length===1;
    steps.push({...rock,mode:"walk",name:place+" · 深赤之石",manual:true,
      tip:single ? site.action : extra+mining});
    if (!single) steps.push({x:p.x,y:p.y,mode:"walk",name:site.name+" · 碎片附近",manual:true,
      tip:site.action+(steps.length===7 ? "冰消失后交互启动，再记手记。" : "效果消失就重新取石。")});
  }
  if (site.rocks.length===1) steps.push({x:p.x,y:p.y,mode:"walk",name:"回原目标附近",manual:true,
    tip:"启动状态在任务栏核对，宝箱开过再确认。"});
  return steps;
}

export function mondKeys(p:PlannedPoint) {
  const gate=p.chapter?.gate,site=sites[p.id];
  if (site) return [site.key];
  if (gate==="climb" || gate==="summit") return ["tree","pit","lake"];
  if (gate==="peak") return ["first","second","third"];
  if (gate==="fox") return ["lost"];
  if (p.id===858) return ["story"];
  if (p.area==="风息山与荆夫港" && !["tower","boar","seals"].includes(gate ?? "")) return ["wind"];
  if (gate==="seals") return ["tower"];
  if (gate==="eastCave" && p.anchor.id===6603) return ["lake"];
  if (gate==="tooth" && p.name!=="奇异的「牙齿」") return [];
  return gate && Object.prototype.hasOwnProperty.call(mondMemos,gate) ? [gate] : [];
}
export function mondDeparture(p:PlannedPoint,s:Journal) {
  const gate=p.chapter?.gate;
  if (gate==="fox" && !s.mondDone.includes("lost")) return "先回北营地找乔尔完成「雪山迷踪」，带两颗树莓。";
  const visit=mondRevisit(p.id,s);
  if (visit) return visit;
  const missing=mondKeys(p).filter(k=>!s.mondDone.includes(k));
  if (gate==="climb" || gate==="summit") {
    const lower=["tree","pit","lake"].filter(k=>!s.mondDone.includes(k));
    if (lower.length) return "上山前核对碎片是否启动 · "+lower.map(k=>mondMemos[k].slice(3,-2)).join("、")+"。";
    return "山顶三枚碎片各用一块红石。带弓箭和风元素，射中后还要靠近启动。";
  }
  if (gate==="westLake") return "先看暖仙灵的位置。上层让两只同时绕圈，下层按间隔依次碰三只。";
  if (p.id===85813 && !s.mondDone.includes("gust"))
    return "带冰、火元素。任务还在「继续向上调查」时，先去神像旁的风口，再回营。";
  if (gate==="arena" || gate==="jail") return "带冰元素点碑，另带火系融雪。";
  if (gate==="icePit") return "首次从五碑冰阵下去。无相之冰已出现时改走西洞，带火系找暖仙灵。";
  if (gate==="cavern") return "先送暖仙灵回三个火台，再开湖底限时挑战。带火系破冰盾。";
  if (gate==="tooth" && missing.includes("tooth"))
    return "首颗牙齿可从任一处拿。先回北营地找玉霞和乌尔班，再找其余三颗。";
  if (gate==="peak" && missing.length) return "钉子没升起时，查山顶三枚碎片的启动状态。";
  if (gate==="island") return "先回满体力，备减滑翔消耗和恢复体力的食物。体力不足可用凯亚铺冰。";
  if (gate==="shrine") return "准备蒙德地灵龛之钥，十座各用一把。";
  if (gate==="swords") return "备火、雷、冰。三个营地各有一座元素碑。";
  if (gate==="garden" || gate==="gardenOpen") return "带风元素。苗圃没开，先从奔狼领北边找四只仙灵。";
  if (gate==="scribe") return "先备三朵塞西莉亚花。献花石碑与八块古老石碑分开。";
  if (gate==="princess") return "拔剑前带火、冰破盾，60秒两波深渊法师。";
  if (gate==="cape") return "带风元素。先送回三只仙灵，过蓝门去马斯克礁。";
  if (gate==="kaeya") return "按凯亚传说任务「海盗秘宝」进度核对，瀑布上方需要冰元素。";
  if (missing.length) {
    const key=missing[0];
    if (key==="tree") return "先在树根找蓝冰。四处深赤之石各打一次，冰消后交互启动。";
    if (key==="boxDoor") return "去圆门前查公主、祭司和记事者之匣。门已开可直接进。";
    if (key==="sword") return "查旧宫石门边的八个符号。开门后还要点四角火把取剑。";
    if (key==="tower") return "跟随「寂静之塔下的风向」开通遗迹，从荆夫港南洞进入一层。";
    if (key==="lake") return "东口被冰封时，先从星荧西入口去洞底启动碎片。";
    if (key==="wind") return "初次进风息山，先达到冒险等阶20并完成「巨龙与自由之歌」。";
    return "先核对是否"+mondMemos[key].replace(/^已/,"")+"。";
  }
  if (p.anchor.area==="龙脊雪山" && gate!=="border" && gate!=="heart" && p.chapter?.part==null)
    return "带火系融雪，蓝冰要用深赤之石。严寒过半先找火堆或遗迹之烛。";
  return undefined;
}
export function mondReview(p?:PlannedPoint):ReviewNote|undefined {
  if (!p?.script?.field || !p.sectionId.startsWith("guide:蒙德:field:")) return;
  if (p.id===6451) return "coop";
  if (p.id===7592 || p.id===7591) return "day";
  const gate=p.chapter?.gate ?? "";
  if (p.name==="蒙德地灵龛" || ["boxDoor","sword","seals","scribe"].includes(gate)) return "key";
  if (p.name==="限时挑战" || p.id===6467) return "challenge";
  if (gate==="cape" || gate==="island" || gate==="drain") return "path";
  if (sites[p.id] || ["start","kaeya","tooth","tower","boar","albedo","climb","peak","dragon"].includes(gate)) return "quest";
  if (p.layer) return "height";
  return undefined;
}
