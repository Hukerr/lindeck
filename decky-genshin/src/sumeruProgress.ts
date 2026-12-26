import type { PlannedPoint } from "./planner";
import type { ReviewNote } from "./journey";

// Short instructions fit the overlay. Extra task and item notes live in
// the sidebar. Checking a note never changes a route or a map pin.
export type Memo = { key:string; name:string; tip:string };
type Entry=[key:string,name:string,tip:string];
const list=(items:Entry[]):Memo[]=>items.map(([key,name,tip])=>({key,name,tip}));
export const notebooks=[
  {name:"雨林 · 森林书",items:list([
    ["forest","林中奇遇","从化城郭往维摩庄，路口救拉娜。跟到远足营地，沿途查箱。"],
    ["dream","老旧的诗琴","到维摩庄推进「兰那罗的世界」，跟绿痕入梦，取得森林书。"],
    ["mail","静态风景","桓那兰那查信箱，换现实到神像挖第一幅。回信箱拿其余画片。"],
    ["portal","黯道的曲调","梦中的苗圃里做「通往黯道的曲调」，在空心树干前弹琴。"],
    ["beast","兽径的曲调","做「揭示兽径的曲调」，在紫色花前弹琴，露出藏起来的通道。"],
    ["sprout","新芽的曲调","完成「新芽迸发的曲调」。在枯枝前弹琴，取健壮的草种子。"],
    ["sutra","正法炬书 · 星夜","化城郭神像以北找镀金旅团。苦舍桓能修石碑，之后改用苏生曲。"],
    ["moon","正法炬书 · 月升","跟兰迦鲁进洞，用苦舍桓击碎带藤石块，沿仙灵找符文。"],
    ["sutraEnd","正法炬书 · 终章","随兰纳迦到无郁稠林。按任务换苦舍桓能力，清死域再查洞底。"],
    ["cured","直到「桓那」痊愈","吉祥具书后推进森林书到觉王之殿。找兰利遮，进洞后按遇见动物的顺序解谜。"],
    ["vimana","吉祥具书","降诸魔山找兰利遮。学会桓摩的曲调，弹琴后攻击桓摩达转开。"],
    ["varuna","水天供书","水天丛林找兰般度，完成祈雨。地下法留纳神机可切换晴雨。"],
    ["drain","山中洞窟 · 排水","瀑布顶机关先降一次。跟仙灵进洞，点亮四座草碑再降一次。"],
    ["lost","失梦的苗圃","完成森林书第二章及无忧节，再跟兰罗摩进往昔的桓那兰那。"],
    ["locks","石锁机关秘话","烧完十六处石锁并打倒机关，回湖底清阵列。弹大梦再挑战四次。"],
    ["nursery","新蓓萌生","水天供书后到梦中苗圃找兰那库拉。十二处苗圃各带回一颗种子。"],
    ["planted","梦中苗圃 · 已播种","梦境种完十二颗桓斯弥利底，等服务器刷新后回来查看。"],
    ["grown","予人以花","开花后切现实看甜甜花，去觉王之殿西南的地下找女孩法莎。"],
    ["seed","干枯的种子","去层岩巨渊地下矿区主矿区东南。元素视野找三片叶子，点碑开箱。"],
    ["treasure","静态风景 · 后篇","前八幅与第十幅种子齐后，到南侧小径排水。在花前弹兽径进密室。"],
    ["mail2","剪贴簿 11 至 15","后篇结束再查桓那兰那信箱。没刷出下一张就等次日再来。"],
    ["extractors","愚人者人愚之","关停八处营地提取器后回谒颂幽境，找镀金旅团查后续。"],
  ])},
  {name:"大赤沙海 · 赤沙石板",items:list([
    ["gold","黄金梦乡","在阿如村桥边找博尼法兹，跟「沙海迷踪」到舍身陷坑拿赤沙石板。"],
    ["hospital","活力之家地下","到医院边神瞳下方，击碎地板。地下另一端先从内部开。"],
    ["giant","阿弗拉图之惑","去荼诃落谷找学者，借炮击开洞。进驾驶舱改手动，轰开发光石块。"],
    ["power","二重证据","黄金梦乡后等现实次日，回阿如村七天神像。用赤沙石板追踪。"],
    ["birth","再生之间","赤沙石板选再生之间，送回三枚火种降水，确认获得权能。"],
    ["breath","气息之间","按赤沙石板从秘仪圣殿下到权杖厅。留意风扇停转，再送火种。"],
    ["swallow","吞咽之间","渡厄厅沿两侧平台送火种。看风扇明灭，风停再放。"],
    ["summit","衡准大厅与赤王陵顶","核对石板三处权能，跟任务到渡厄厅对面，开启大门登顶。"],
    ["merc","隐匿的佣兵","二重证据后回阿如村找索赫尔。尾随女佣兵听口令，再开石门。"],
    ["parts","闪烁的零件 · 已核对","五个有独立血条的构装体各给一枚。集齐后到赤王陵西南地下密室。"],
  ])},
  {name:"五枚闪烁的零件",items:list([
    ["partHall","权杖厅","东南地下锚点出发，到权杖厅先降水，找最下层的构装体。"],
    ["partTomb","赤王陵","从正门往西进，在中央深坑下方找有名字的构装体。"],
    ["partHall2","圣显厅","先推进黄金梦乡。回圣显厅从左侧往下找，检查下层。"],
    ["partPit","舍身陷坑","从地下锚点进赤沙石板开启的区域，注意乘升降梯下层。"],
    ["partDune","避让之丘","从正门进去，接通恒光元件，坐升降梯往下走。"],
  ])},
  {name:"千壑沙地 · 镇灵",items:list([
    ["dirge","比勒琪丝的哀歌","黄金梦乡后到塔尼特露营地接任务。推进到神的棋盘下取得镇灵。"],
    ["gurabad","居尔之邦权能","巨人峡谷元能尖碑往西北。找两支火把，读台阶旁木箱上的《远途勘探者留书·其六》。"],
    ["dunes","埋葬丰饶的沙丘","随任务依次开上、中、下三处遗迹。检查精致箱里的三枚棋子。"],
    ["oasis","永恒绿洲","从达马山核心锚点去正前方升降台。跟三朵花调时间，拿三份记忆。"],
    ["hawk","鹰猎","哀歌后等现实次日到营地找马塞拉。推进鹰猎，拿碎片和第五枚棋子。"],
    ["slates","无名之城的过往","镇灵补满三点，元素视野找假墙。六块石板分两扇门交付。"],
    ["chess","已逝去的末日","猎鹰系列后把五枚棋子放回棋盘，清理构装体，完成镇灵的后续。"],
    ["tanit","仇敌仿佛众水翻腾","推进猎鹰及棋盘后续，留意营地尤夫腾的任务。结局回原址找钥匙。"],
  ])},
  {name:"苍漠囿土 · 斯露莎",items:list([
    ["sorush","善恶的赫瓦雷纳","在荒石苍漠入口锚点边查鼓，回须弥城问凯瑟琳。按任务装备斯露莎。"],
    ["drum","觉醒的正声","收集鼓谱，取回俱利鼓。每次光圈一拍，空叶等、半叶普攻、满叶下落。"],
    ["flowers","微暗之火","用斯露莎长按崖壁心形绿印。角色采六枚花蕊，地上、地下各交三枚。"],
    ["songs","如是灵光悉示现","跟任务找灵光绝唱，打开遗迹。拿灵芯解灰晶，接通电路再乘梯。"],
    ["tree","蒂尔·亚什特的赞歌","先集齐绝唱，再到荼泥黑渊。跟任务进入万种母树，完成花灵主线后再查地表。"],
    ["inscription","碑铭的研究","先找索希调查愚人众营地。进入搜寻阶段，操纵斯露莎才能看见残片。"],
  ])},
];
const notes=notebooks.flatMap(g=>g.items);
const known=new Map(notes.map(item=>[item.key,item]));
export function savedMemos(input:unknown) {
  return Array.isArray(input) ? notes.filter(n=>input.includes(n.key)).map(n=>n.key) : [];
}
export function isSumeruField(point:PlannedPoint) {
  return !!point.script?.field && point.sectionId.startsWith("guide:须弥:field:");
}
export function atGate(point:PlannedPoint) {
  return point.chapter?.gate ? known.get(point.chapter.gate) : undefined;
}
// A missed rain bubble is neither a collected stash nor a completed visit.
// Never infer a day from the Deck's local clock or from a teleport.
export const campId=34414;
export const rainStashes=[30615,30616,30617,30618,30662,34245,34247,34711,34712,34772,35676,36196,41102,41124];
const mail=[36969,36818,36810,42169,42170];
// Tag the actual interaction, not the entire chapter. Nearby pickups may
// require the opposite weather or be available regardless of the weather.
const states=[
  {trip:"real",ids:[29072,29146,28789,29074,28851,28849,34106,29114,29075,28788,28771,100496,30591,30592,30593,30594],
    name:"桓那兰那 · 现实",tip:"在修梨薜那前弹大梦的曲调。见不到兰那罗时才是现实。"},
  {trip:"sun",ids:[28888,28891,28897,31143,31145,30663],name:"晴天树洞",tip:"树干里有水先等晴天。完成水天供书后可在法留纳神机调晴。"},
  {trip:"sun",ids:[28953],name:"晴天守卫",tip:"到法留纳神机调晴，回来清守卫。"},
  {trip:"rain",ids:[28889],name:"雨天降水位",tip:"到法留纳神机调雨，回来等水位下降。"},
  {trip:"rain",ids:[29121,29122],name:"雨天挑战",tip:"先调雨，找到水泡再启动限时挑战。"},
  {trip:"rain",ids:[...rainStashes,31147,31149],name:"雨天水泡",tip:"雨天再打水泡。没出奖励可以留待回访，不要直接确认。"},
];
const conditions=new Map(states.flatMap(s=>s.ids.map(id=>[id,s] as const)));
export function sumeruVisit(id:number) {
  const state=conditions.get(id);
  if (state) return {name:state.name,ids:[id],reason:"dream" as const};
  if (id===campId) return {name:"香醉坡营地",ids:[id],reason:"day" as const};
  if (id===33015 || id===47092) return {name:id===33015 ? "双人弹弹菇" : "双人入湖",ids:[id],reason:"coop" as const};
  if (mail.includes(id)) return {name:"剪贴簿 · 第"+(11+mail.indexOf(id))+"幅",ids:mail,reason:"day" as const};
  return undefined;
}
export function stateTip(id:number) { return conditions.get(id)?.tip; }
export function stateTrip(id:number) { return conditions.get(id)?.trip; }

// Optional multi-stop defer. Never extend into a different room, weather,
// unmarked interaction or chapter, even on a filtered walk.
export function stateRun(points:PlannedPoint[],index:number,seen:Set<number>) {
  const point=points[index],state=conditions.get(point.id);
  if (!state || seen.has(point.id)) return;
  const ids=[point.id];
  for (let i=index+1;i<points.length;i++) {
    const p=points[i];
    if (seen.has(p.id)) continue;
    if (p.sectionId!==point.sectionId || conditions.get(p.id)!==state)
      return ids.length>1 ? {ids,name:state.name,index:i,point:p} : undefined;
    ids.push(p.id);
  }
  return undefined;
}
export function sumeruDeparture(point:PlannedPoint,done:string[]) {
  const gate=atGate(point);
  if (gate && !done.includes(gate.key)) {
    if (point.id===37048 || point.id===36951)
      return "这扇门需"+(point.id===37048 ? "四" : "三")+"级权能。打开赤沙石板核对，缺权能跟「二重证据」找三处试炼。";
    return gate.tip;
  }
  const visit=sumeruVisit(point.id);
  if (visit?.reason==="coop") return visit.name+"需要两名玩家，单人可先留待回访。";
  if (visit?.reason==="dream") return stateTip(point.id);
  if (point.id===campId) return "分四天清营地，火把全亮后再来开箱。侧栏可以手记次数。";
  return undefined;
}
export function sumeruReview(point?:PlannedPoint):ReviewNote|undefined {
  if (!point || !isSumeruField(point)) return;
  const gate=point.chapter?.gate;
  const visit=sumeruVisit(point.id);
  if (visit) return visit.reason;
  if (point.name==="限时挑战" || point.name==="灵宝铎" || point.name==="幻梦之门") return "challenge";
  if (["须弥地灵龛","元能尖碑","棋子激活器件","灵谷木"].includes(point.name) ||
      gate==="slates" || gate==="parts") return "key";
  if (gate==="power" || /权能|权限门/.test(point.tip)) return "clearance";
  if (/现实状态|切回现实|换现实|切换晴雨|换回现实|切到现实|换到梦境|切现实|调雨天/.test(point.tip)) return "dream";
  if (gate) return "quest";
  return point.layer ? "height" : undefined;
}
