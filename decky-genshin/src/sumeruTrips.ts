import type { Via } from "./checkpoints";
import type { Plan } from "./planner";

// Temporary walks have no cursor or collection IDs. Reuse public landmarks
// even if the related chest or tablet is already checked on another walk.
type Stop=[id:number,name:string,tip:string];
type Trip={
  key:string; name:string; label:string; anchor:number; start:string; note:string;
  steps:Stop[];
};
const boss="建议先做完二重证据。找顶部有独立血条的构装体，首次击败才掉零件。";
const weather="完成「水天供书」后到发光的树前，用老旧的诗琴弹奏源水的曲调。";
const dream="先完成「兰那罗的世界」。从神像向南偏西走，找路边像洋葱的修梨薜那。";
export const partTrips:Trip[]=[
  {key:"partHall",name:"权杖厅",label:"零件",anchor:36695,note:boss,
    start:"进权杖厅，向北看断桥。先落到中间的平台，别直接跳进水里。",steps:[
      [37000,"中层 · 降水","移动两台恒光元件，同时照向两座水碑。水退后再下到底层。"],
      [38111,"底层 · 北端","沿退水后的大厅往北走到底，清掉有名字的构装体，核对掉落。"],
    ]},
  {key:"partTomb",name:"赤王陵",label:"零件",anchor:36696,note:boss,
    start:"从东侧入口锚点往西进正门，沿长廊到最深处大厅前。",steps:[
      [51955,"大厅前 · 下到底层","从中央深坑跳下或乘梯下去。别乘去楼上的升降梯。"],
      [38137,"底层 · 重塑仪","继续向西，进尖碑所在的大厅。击败重塑仪，核对掉落。"],
    ]},
  {key:"partHall2",name:"圣显厅",label:"零件",anchor:36679,
    note:"「热砂之梦」中可能已经击败它。找不到时先核对背包。",start:"从西边锚点向东到圣显厅正门。门没开先推进黄金梦乡。",steps:[
      [39266,"正厅 · 左边机关","进大厅看左侧机关，开启通往下层的开口。别走去顶层的路。"],
      [37105,"下层 · 神瞳通道","落到下层，进入右边房间。走到深处，再从角落的坑跳下。"],
      [85842,"最下层 · 力场发生器","击败大血条的构装体。零件和旁边珍贵箱各自核对。"],
    ]},
  {key:"partPit",name:"舍身陷坑",label:"零件",anchor:36683,note:boss,
    start:"赤沙石板选舍身步道。传到上层锚点，沿东南长廊进大厅。",steps:[
      [37045,"大厅 · 右梯下行","在羊首圣章石附近辨认大厅方向。面朝遗迹深处，坐右侧升降梯下去。"],
      [50005,"下层 · 右梯上行","沿下层通道走到深处，找右边通往上层的升降梯。"],
      [38139,"上层尽头 · 重塑仪","上来后沿通道到尽头。击败重塑仪，核对零件和附近的精致箱。"],
    ]},
  {key:"partDune",name:"避让之丘",label:"零件",anchor:36699,note:boss,
    start:"带雷元素角色。从东侧锚点往西南走，进正门。",steps:[
      [36722,"入口 · 换第二部梯","接通光束后乘梯下去。把空梯送上去，等第二部梯到，再乘它下降。"],
      [37013,"下层 · 左门","清怪后进左门。沿路释放火种，跟到风扇旁。"],
      [39552,"火种 · 开风场","先关风扇，让火种到烛台。再开风扇，借风场飞上洞口。"],
      [36924,"上层 · 四座雷碑","按每座雷碑旁的残骸堆数，从一到四点亮。沿坑边走，小心别掉下去。"],
      [36864,"门后 · 珍贵箱附近","去长廊尽头，清完连续出现的构装体。最后核对零件和珍贵箱。"],
    ]},
];
export const utilityTrips:Trip[]=[
  {key:"parts",name:"五枚零件 · 交付密室",label:"密室",anchor:36694,
    note:"先核对背包里的五枚闪烁的零件。开门后可得成就「大走廊的尽头」。",
    start:"从赤王陵西南地下锚点往西北进通道。到大厅后找左边的门。",steps:[
      [36732,"走廊尽头 · 密室","门前交五枚零件。房里有华丽箱和元能尖碑，回到跟跑后分别确认。"],
    ]},
  {key:"gurabad",name:"居尔之邦权能 · 留书其六",label:"权能",anchor:41827,
    note:"拿过旁边的圣章石也能来查留书。只需阅读，无需先复原尖碑。",
    start:"从巨人峡谷西侧锚点向北，滑到峡谷底部的遗迹。",steps:[
      [43029,"巨人峡谷 · 下层入口","在谷底找遗迹通道，沿通道向北找元能尖碑。"],
      [42228,"尖碑 · 找两支火把","从尖碑往西北看，走到两支火把旁的台阶。"],
      [41931,"危险圣章石附近","在台阶旁木箱上读《远途勘探者留书·其六》，打开石板核对权能。"],
    ]},
  {key:"rain",name:"雨的尽头 · 调雨",label:"调雨",anchor:28717,note:weather,
    start:"从地下锚点找发光的树，弹琴后与法留纳神机交互，选雨天再返回。",steps:[]},
  {key:"sun",name:"雨的尽头 · 调晴",label:"调晴",anchor:28717,note:weather,
    start:"到地下锚点附近发光的树旁，弹琴靠近法留纳神机，选晴天再返回。",steps:[]},
  {key:"real",name:"桓那兰那 · 换到现实",label:"现实",anchor:28701,note:dream,
    start:"往南偏西出神像洞，在修梨薜那前弹大梦的曲调。看不见兰那罗时是现实。",steps:[]},
  {key:"dream",name:"桓那兰那 · 进入梦境",label:"入梦",anchor:28701,note:dream,
    start:"往南偏西出神像洞，靠近修梨薜那弹大梦的曲调。看到兰那罗后再返回。",steps:[]},
  {key:"tree",name:"梦之树 · 交草之印",label:"供奉",anchor:28701,
    note:"先做「兰那罗的世界」。在现实和梦境都能交草之印。",
    start:"从桓那兰那神像向北走，上坡找到大屋附近的山洞，沿洞往东。",steps:[
      [28698,"洞内 · 梦之树","走到洞深处交草之印。入梦后可用故事换图纸，树前找兰随尼。"],
    ]},
  {key:"pool",name:"甘露池 · 交净光翎",label:"供奉",anchor:46528,
    note:"完成「甘露之心」后供奉。交够三十枚，甘露池可提示剩下六枚的大致位置。",
    start:"传送到甘露花海西南的地下锚点。往南走向大池。",steps:[
      [46466,"花海 · 甘露池","先与池边花灵对话。提交净光翎后查看提示，收齐三十六枚再领完奖励。"],
    ]},
];
// Offer a reminder where the player actually encounters the construct.
// A nearby chest cannot prove that the one-time drop is still in the bag.
export const partSites=new Map<number,string>([
  [37000,"partHall"],[37130,"partHall"],[36982,"partTomb"],
  [39276,"partHall2"],[36853,"partPit"],[36864,"partDune"],
]);
const trips=[...partTrips,...utilityTrips];
export function tripByKey(key:string) { return trips.find(t=>t.key===key); }

// Some landmarks only have a reliable transfer. For them the final step
// gives directions from that transfer; never invent a point at the switch.
export function sumeruSteps(plan:Plan,key:string,surface=false) {
  if (plan.id!=="guide:须弥" || plan.mapId!==2) return;
  const trip=tripByKey(key);
  const route=plan.variants?.find(v=>v.id===plan.id+":complete");
  if (!trip || !route) return;
  const anchor=route.points.find(p=>p.anchor.id===trip.anchor)?.anchor ??
    plan.anchors.find(a=>a.id===trip.anchor);
  if (!anchor) return;
  const approach=plan.entrances?.get(trip.anchor);
  const steps:Via[]=[];
  if (surface) {
    if (!approach || approach.length<2) return;
    steps.push(...approach.slice(0,-1),{...approach[approach.length-1],tip:trip.start});
  } else {
    steps.push({x:anchor.x,y:anchor.y,name:anchor.name,mode:"teleport",tip:trip.start,manual:true});
  }
  for (const [id,name,tip] of trip.steps) {
    const pin=plan.references?.get(id) ?? route.points.find(p=>p.id===id);
    if (!pin) return;
    steps.push({x:pin.x,y:pin.y,name,tip,mode:"walk",manual:true});
  }
  const start=(surface ? plan.anchors.find(a=>a.x===steps[0].x && a.y===steps[0].y) : anchor);
  if (!start) return;
  return {trip,steps,start,alternative:!surface && !!approach};
}
