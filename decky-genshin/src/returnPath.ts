import type { CheckpointState, Via } from "./checkpoints";
import type { Anchor, Plan, PlannedPoint, PlannedRoute } from "./planner";
import type { Route } from "./routes";
import type { Step } from "./journey";
import type { campSteps, CampKey } from "./mondProgress";
import type { sumeruSteps } from "./sumeruTrips";

// These older chapters describe the shared entrance only on the first
// reward. Keep that information separate from the original walk, including
// its signatures, numbering and inherited actions after a skip.
const sharedEntrances = new Map<number, string>([
  [11569,"盐封入口"], [1133,"瀑布入口"], [65021,"山洞入口"],
  [65137,"王山厅入口"], [67656,"瀑布下的洞口"],
  [67669,"地下水路出口"], [66981,"南岸洞口"],
]);

// These old videos start at a domain landing. Keep the landing for the
// live fix and expose the actual map pin instead of the fallback statue.
const liyueDomains=new Map<string,[number,number,number,string]>([
  ["-333.6,1584.4",[7173,-335,1600,"震雷连山密宫"]],
  ["214,2615",[7215,219,2609,"孤云凌霄之处"]],
  ["214.3,2615.3",[7215,219,2609,"孤云凌霄之处"]],
  ["-1139,633",[7121,-1142.5,632,"无妄引咎密宫"]],
  ["-1002,3230",[7218,-1004.5,3227,"黄金屋"]],
  ["-924,1934",[7190,-927.5,1936.5,"墟散人离之处"]],
  ["-2187,1030",[7114,-2174,1032,"华池岩岫"]],
]);
const chiCave=new Set([1133,2135,3924,3929,1124,3930,2134,267,1145,3931]);
const outsideHall=new Set([64998,65080,64904,64796]);
const innerHall=new Set([64974,64982,64809,65138,65126,64905,64851,65124,65090]);
const yellowRuins=new Set([64947,67669,66981,64882,65061]);

const floors = ["","地下","水下","水下洞穴","高空"];
const directions = ["东","东南","南","西南","西","西北","北","东北"];

export function returnDirection(from:Via | undefined, to:Via) {
  if (to.mode==="teleport") return "手动传送";
  if (to.mode==="portal") return to.portalCue ?? "穿过传送门";
  if (from?.name==="蛇回捷径") return "穿过蛇回捷径后在岛上找";
  if (!from) return "先到入口";
  return mapDirection(from,to);
}

export function mapDirection(from:Pick<Via,"x"|"y">,to:Pick<Via,"x"|"y">) {
  const dx=to.x-from.x, dy=to.y-from.y;
  const dist=Math.round(Math.hypot(dx,dy));
  if (dist<4) return "原地核对高差";
  const direction=directions[(8+Math.round(Math.atan2(dy,dx)*4/Math.PI))%8];
  return "向"+direction+"约"+dist+"格";
}

function saltTip(id:number) {
  switch(id) {
    case 11569: return "解封后进洞，走到洞口北边的台阶上，打碎石壳再开箱。";
    case 11511: return "进洞后从北边台阶跳下，沿小路到第一根大柱，往左绕到背面。";
    case 11510: return "进洞后下到第一根大柱旁，往东走向石珀，右转看草丛。";
    default: return undefined;
  }
}

// A skip may have copied earlier actions (by reference) onto this point.
// Put them back in chronological order before selecting the active leg.
// Otherwise a repeated warp erases a shared cave, or an inherited portal
// appears on both sides of the saved step.
function approach(route:Route,index:number,stage:number,plan?:Plan) {
  const points=(route as PlannedRoute).points;
  const point=points[index];
  const own=point.script?.via ?? [];
  if (point.north?.story) {
    return {steps:[] as Via[],end:0,sign:point,name:"随剧情进入秘境",landmark:undefined,
      passage:false,reward:undefined,includeTarget:true,note:point.north.gate?.[1],tip:point.tip,layer:0};
  }
  const active=own[stage];
  const actions:Via[]=[];
  if (point.script) {
    let first=index;
    while (point.script.pickupAfter===undefined && first>0 && points[first-1].sectionId===point.sectionId) first--;
    for(let i=first;i<index;i++) {
      const earlier=points[i];
      if (earlier.script?.pickupAfter!==undefined) continue;
      for(const v of earlier.script?.via ?? []) {
        if (v.t==null && (v.mode==="teleport" || v.mode==="portal" ||
            v.neededFor?.includes(point.id) || sharedEntrances.get(earlier.id)===v.name ||
            (earlier.id===1133 && v.name==="石门") ||
            (point.script.viaFrom && own.includes(v)))) actions.push(v);
      }
    }
    const {reentry}=point.script;
    if (reentry && !own.includes(reentry)) actions.push(reentry);
    for (const v of own) if (!point.script.viaFrom || !actions.includes(v)) actions.push(v);
  }
  const at=active ? actions.indexOf(active) : actions.length;
  const anchor=point.anchor ?? route.start;
  const passage=point.anchor?.kind==="passage";
  const chi=point.sectionId==="guide:璃月:ly-box-50" && chiCave.has(point.id);
  let start:Via|undefined;
  const prefix:Via[]=[];
  for(let i=0;i<at;i++) {
    const v=actions[i];
    if (v.mode==="teleport") {
      start=v;
      prefix.length=0;
    } else if (v.t==null && (!v.neededFor || v.neededFor.includes(point.id) ||
               v.mode==="portal" || actions[i+1]?.mode==="portal" ||
               (chi && (v.name==="瀑布入口" || v.name==="石门")))) {
      prefix.push(v);
    }
  }
  if (active?.mode==="teleport") {
    start=active;
    prefix.length=0;
  }
  // A continuous route may walk straight from the preceding rooftop.
  // Use the standalone chapter's start rather than call the roof a warp.
  if (!start && !passage && point.script) {
    const base=plan?.sections.find(r=>r.id===point.sectionId);
    const head=base?.points[0].script?.via?.[0];
    if (head?.mode==="teleport") start=head;
  }
  if (point.sectionId==="guide:璃月:ly-valley-11" && outsideHall.has(point.id)) {
    const door=prefix.findIndex(v=>v.name==="王山厅入口");
    if (door>=0) prefix.splice(door,1);
    const outside=plan?.anchors.find(a=>a.id===64831);
    if (outside && active?.mode!=="teleport") start={...outside,mode:"teleport"};
  }
  const origin:Via=start ?? {x:anchor.x,y:anchor.y,mode:passage ? "walk" : "teleport",
    name:anchor.name,tip:anchor.tip};
  const pin=origin.warpPin ?? origin;
  const domain=plan?.id==="guide:璃月" && !passage && liyueDomains.get(pin.x+","+pin.y);
  const sign=domain ? {x:domain[1],y:domain[2]} : pin;
  const landmark=domain ? {...anchor,...sign,id:domain[0],name:domain[3],layer:0,kind:"waypoint" as const}
    : plan?.anchors.find(a=>Math.hypot(a.x-sign.x,a.y-sign.y)<1);
  // The atlas numbers Enkanomiya anchors by latitude. Field walks name
  // the same pins after their landmarks, which players can find in game.
  const fieldName=(route.mapId===7 || route.mapId===34 || route.mapId===36 || /^guide:(蒙德|须弥|枫丹|纳塔|挪德卡莱|霜月|至冬|空之神殿):field:/.test(point.sectionId)) && point.script?.field && landmark?.id===anchor.id ? anchor.name : undefined;
  const name=passage ? "跨图密道" : fieldName ?? landmark?.name ?? origin.name;
  const region=[...new Set([plan?.nation,landmark?.area ?? point.area].filter(Boolean))].join(" · ");
  const first:Via={...origin,name,warpPin:domain ? sign : origin.warpPin,tip:passage ? point.chapter?.note ?? point.tip :
    (region ? region+"。 " : "")+"打开游戏地图，传送到"+name+"。"};
  // Return-only directions must not alter old chapter signatures. Keep
  // any confirmed transfer as the first action, and resume at the real gate.
  if (point.sectionId==="guide:璃月:ly-valley-6" && [64976,64773].includes(point.id))
    prefix.unshift({x:-2356.75,y:693,name:"伏仙洞入口",mode:"walk",tip:"从锚点往东过树根。清掉洞口氲气，带上灵枢庭古树的树枝，再进洞找破罐。"});
  if (point.sectionId==="guide:璃月:ly-valley-22" && yellowRuins.has(point.id))
    prefix.unshift({x:-3102,y:543,name:"黄琮墟北洞口",mode:"walk",tip:"从锚点向东到河边，贴水面走右侧山洞，进洞后往东南找遗迹守卫。"});
  if (point.sectionId==="guide:璃月:ly-valley-11" && innerHall.has(point.id))
    prefix.splice(prefix[0]?.name==="王山厅入口" ? 1 : 0,0,{x:-2801.62,y:176,name:"王山厅密阁",mode:"walk",tip:"从正堂下到水池，沿任务进藏书阁。把古华书卷按颜色放回书格，降水后沿台阶走。"});
  const steps=[first,...prefix];
  const reward=own.slice(stage).find(v=>v.t!=null);
  for(let i=at;i<actions.length;i++) {
    const v=actions[i];
    if (i===at && v.mode==="teleport") continue;
    if (v.mode==="teleport") break;
    steps.push(v);
    if (v.t!=null) break;
  }
  const includeTarget=!reward && !actions.slice(at+1).some(v=>v.mode==="teleport");
  // A restored cursor can inherit only the transfer, with no entrance
  // left in the regular walk. Keep guiding through the shared entrance.
  const warpOnly=active?.mode==="teleport" && own.length===stage+1 && includeTarget;
  const end=warpOnly ? steps.length : active?.mode==="teleport" ? 0 : prefix.length+1;
  return {steps,end,sign,name,landmark,passage,reward,includeTarget,
    note:point.chapter?.note,tip:point.tip,layer:point.layer};
}

// A single-type atlas route has no script. Borrow a documented entrance
// only for the very same map, marker and coordinates. Never switch walks,
// replay a reward or send a private position to the map service.
function access(route:Route,index:number,stage:number,plan?:Plan,guides?:readonly Plan[]) {
  const point=(route as PlannedRoute).points[index];
  if (!point.script && plan && guides) {
    const guide=guides.find(p=>p.kind==="guided" && p.nation===plan.nation &&
      (p.mapId ?? 2)===(route.mapId ?? 2));
    if (guide) {
      const walk=guide.variants?.find(v=>v.id===guide.id+":complete") ?? guide.all;
      const i=walk.points.findIndex(p=>p.id===point.id && p.x===point.x && p.y===point.y);
      if (i>=0) {
        const leg=approach(walk,i,walk.points[i].script?.via?.length ?? 0,guide);
        if (leg.passage || leg.steps.length>1) return leg;
      }
    }
  }
  const leg=approach(route,index,stage,plan);
  if (!point.script && point.chapter?.name==="马斯克礁") {
    leg.steps.push({x:1339,y:783,mode:"walk",name:"誓言岬风场",tip:"引导三只仙灵归位，乘风场升空，对准蓝色传送门。"},
      {x:1850.5,y:661,mode:"portal",name:"马斯克礁",tip:"飞进蓝色传送门，落地后再找目标。不要游过去。"});
    leg.end=leg.steps.length;
  }
  return leg;
}

export function returnPath(route:Route,index:number,stage:number,plan?:Plan,guides?:readonly Plan[]) {
  const point=route.points[index] as Partial<PlannedPoint> & Route["points"][number];
  const anchor=point.anchor ?? route.start;
  const {steps,end,sign,name,landmark,passage,reward,includeTarget,note,tip,layer}=access(route,index,stage,plan,guides);
  const label=reward?.name ?? point.script?.no ?? "第 "+(index+1)+" 点";
  const floor=route.mapId===9 ? "地下矿区" : floors[layer ?? 0];
  const title=(point.chapter?.name ?? route.area)+" · "+label;
  if (includeTarget) {
    const name=point.script?.field && (label===point.name || label.startsWith(point.name+" ")) ? label : label+" · "+point.name;
    steps.push({x:point.x,y:point.y,name,mode:"walk",tip:saltTip(point.id) ?? tip});
  }
  // Expose a one-point view to the existing HUD. It is not registered as a
  // route and cannot acquire a ledger entry, cursor or checkpoint.
  const dest=steps[steps.length-1];
  const displayAnchor={...anchor,...landmark,x:sign.x,y:sign.y,name,place:name,
    area:point.area ?? route.area,layer:landmark?.layer ?? 0,kind:passage ? "passage" as const : landmark?.kind ?? "waypoint" as const};
  const view:PlannedRoute={
    id:"return/"+route.id+"/"+point.id+"/"+stage,kind:route.kind,mapId:route.mapId,
    area:title,start:displayAnchor,points:[{
      ...point,x:dest.x,y:dest.y,name:dest.name,tip:dest.tip,
      area:point.area ?? route.area,anchor:displayAnchor,layer:point.layer ?? 0,
      category:point.category ?? "extra",sectionId:point.sectionId ?? route.id,
      script:{no:label,tip:dest.tip,via:steps,manual:true},
    }],
  };
  const progress:Step={index:0,from:-1,collected:[],visited:[]};
  return {steps,end,title,label,floor,passage,note,view,progress,index:0};
}

export type ReturnPath = ReturnType<typeof returnPath> & {
  trip?:"seed"|"entrance"|"riddle"|"book"|"sumeru"|"recheck"|"ability"|"oculus"|"quartz"|"camp";
  camp?:CampKey;
  errand?:{key:string;label:string;alternative:boolean};
};

export function campPath(path:ReturnPath,walk:NonNullable<ReturnType<typeof campSteps>>):ReturnPath {
  const {key,start,title,steps,note}=walk;
  const side=sidePath(path,"camp",title,steps,note);
  const {view}=side;
  const point={...view.points[0],layer:0,anchor:start};
  return {...side,camp:key,floor:"",passage:false,
    view:{...view,id:key+"/"+view.id,start,points:[point]}};
}

export function sumeruPath(path:ReturnPath,walk:NonNullable<ReturnType<typeof sumeruSteps>>):ReturnPath {
  const {trip,steps,start,alternative}=walk;
  const side=sidePath(path,"sumeru",trip.name,steps,trip.note);
  const view=side.view;
  // An unrelated starting floor or a saved private flag must not appear
  // on the temporary map, even if the side trip stays in the same region.
  const point={...view.points[0],layer:0,anchor:start};
  return {...side,floor:"",passage:false,errand:{key:trip.key,label:trip.label,alternative},
    view:{...view,id:trip.key+"/"+start.id+"/"+view.id,start,points:[point]}};
}

// The reference points below belong to the game map, not a second walk.
// Books have independent inventory flags. A confirmed chest, a solved
// puzzle or an open shop can never certify that a book is in the bag.
export function libraryPath(plan:Plan,key:string,title:string):ReturnPath|undefined {
  const shop=key==="bookDragon";
  if (plan.id!==(shop ? "guide:稻妻" : "guide:渊下宫") || plan.mapId!==(shop ? 2 : 7)) return;
  const route=plan.variants?.find(r=>r.id===plan.id+":complete");
  if (!route) return;
  const steps:Via[]=[];
  const add=(pin:Pick<Via,"x"|"y">,name:string,tip:string,mode:Via["mode"]="walk")=>
    steps.push({x:pin.x,y:pin.y,name,tip,mode,manual:true});
  const warp=(id:number,tip:string)=>{
    const a=route.points.find(p=>p.anchor.id===id)!.anchor;
    add(a,a.name,tip,"teleport");
  };
  const at=(id:number,name:string,tip?:string)=>{
    const p=route.points.find(p=>p.id===id)!;
    add(p,name,tip ?? p.tip);
  };
  switch(key) {
    case "library": {
      const librarian=plan.references?.get(70022370);
      if (!librarian) return;
      warp(70021577,"先切常夜。从山顶锚点向西南滑下，进图书馆，留在现实一侧。");
      add(librarian,"二楼 · 绘真","与绘真交谈。书齐后交给她，放回书架，再穿过镜子。");
      break;
    }
    case "bookDragon": {
      const vendor=plan.references?.get(15145);
      if (!vendor) return;
      warp(12724,"切到稻妻城地图，传到花见坂的锚点。沿街向北走。");
      add(vendor,"八重堂 · 黑田","和编辑黑田对话，购买《常世国龙蛇传》。若已买过，先查看背包。");
      break;
    }
    case "bookLight":
      warp(70021580,"从中央锚点向南偏东滑下，找遗迹守卫旁的炸药桶，炸开墙。");
      at(70021680,"密室 · 移墙");
      at(70023035,"墙上符号","爬到上层开口往下看，常夜激活墙上五个符号。记下每个符号旁的三角数。");
      warp(70021583,"传到蛇心祭坛。保持常夜，从祭坛内部走向蓝色屏障。");
      at(70026452,"祭坛 · 穿门","按刚才墙上三角数从少到多穿过五扇门。别用地上的顺序，开箱拿书。");
      break;
    case "bookSun":
      warp(70021582,"切常夜，从蛇心北缘往西北看，对面大日御舆崖壁中段有悬空牢。");
      at(70023430,"悬空牢 · 大仓");
      at(70023431,"悬空牢 · 大岛","问另一位残影大岛，跟踪「安提戈努斯」，再去蛇心南岛。");
      warp(70021587,"往北找安贞，在发光处捡核心。跟任务提示启动守卫，查原座取书，再找安贞。");
      break;
    case "bookLab":
      warp(70021578,"队伍带冰元素角色。传送到大日北部，往北去悬空小岛。");
      {
        const gate=plan.references?.get(70022913), scientist=plan.references?.get(70022364);
        if (!gate || !scientist) return;
        add(gate,"蛇回捷径","用蛇回捷径上北方隐岛。传送落地后再确认，不要直接飞过虚空。");
        add(scientist,"研究所 · 宫地","常夜在岛上找宫地接「三色档案」。往东南走到三座方碑前。");
      }
      at(70022358,"研究所 · 冰碑","点亮冰碑，击败龙蜥，进门调查取书。水碑和雷碑各开另一扇门。");
      break;
    case "bookWater":
      warp(70021591,"带水元素角色。俯瞰迷宫，切白夜。初始状态两个三角机关各打一次。");
      at(70022354,"第一座迷宫","切常夜进迷宫，点亮四座水碑。下到中心栅栏里开箱，拿第一份认可状。");
      at(70023182,"找伊达拿钥匙");
      warp(70021585,"传到蛇心东侧，用钥匙开地面栅栏。跳下去，背对宝箱面朝北。");
      at(70021737,"第二座迷宫");
      warp(70021591,"开箱拿第二份认可状。回第一座迷宫下层，找伊达交齐两份认可状。");
      at(70021687,"伊达的密室","从伊达身旁的门进去，开书箱取书。进密室后可顺路拿键纹。");
      break;
    default: return;
  }
  const start=route.points.findIndex(p=>p.anchor.x===steps[0].x && p.anchor.y===steps[0].y);
  const path=sidePath(returnPath(route,start,0,plan),"book",title,steps,
    key==="library" ? "完成「龙蛇洞宫试炼记」后，在常夜接任务或交书。" :
    shop ? "可提前买书。先核对背包，买到后手动勾选。" : "常夜找绘真接「龙蛇藏归辑录」。只指路，拿到书再勾选。");
  return {...path,floor:"",view:{...path.view,id:key+"/"+path.view.id}};
}

// The third slip is inside the library, not at either of the nearby
// outdoor chests. Only mark the public transfer; describe the interior.
export function cityRiddle(plan:Plan,from:number):ReturnPath|undefined {
  if (plan.id!=="guide:须弥" || plan.mapId!==2) return;
  const main=plan.variants?.find(r=>r.id===plan.id+":complete");
  const crates=plan.variants?.find(r=>r.id===plan.id+":crates");
  if (!main || !crates) return;
  const index=main.points.findIndex(p=>p.id===34945);
  const board=main.points[index];
  const [dock,bazaar,lotus]=[34710,34830,34831].map(id=>crates.points.find(p=>p.id===id));
  const academy=plan.anchors.find(a=>a.id===28737);
  if (!board || !dock || !bazaar || !academy || !lotus || lotus.anchor.id!==28739) return;
  const path=returnPath(main,index,0,plan);
  const steps:Via[]=[path.steps[0]];
  const add=(pin:Pick<Via,"x"|"y">,name:string,tip:string,mode:Via["mode"]="walk")=>
    steps.push({x:pin.x,y:pin.y,name,tip,mode,manual:true});
  add(board,"冒险家协会对面","完成魔神任务第三章第二幕。先调查凯瑟琳对面的告示板。");
  add(dock,"纸条一 · 港口","往西南下到港口，游到灯塔前木桥下面，查水中的木匣。");
  add(bazaar,"纸条二 · 大巴扎","从城下层进大巴扎。到舞台前的喷泉，找灯柱后的木匣。");
  add(academy,"纸条三 · 教令院起点","传到须弥城东南锚点。进教令院走到底，进入智慧宫后再去桥下开精致箱。","teleport");
  add(lotus.anchor,"净善宫旁的锚点","拿到第三张再传到须弥城西侧锚点。向南下到水池。","teleport");
  add(lotus,"纸条四 · 莲花池","拿莲花旁木匣。沿路上到净善宫外的护栏，调到游戏正午见学者。");
  const start=from===board.id ? 0 : from===dock.id ? 2 : from===bazaar.id ? 3 : from===lotus.id ? 4 : -1;
  if (start<0) return;
  return {...sidePath(path,"riddle","须弥城 · 四张纸条",steps,
    "必须按顺序找。第三张在室内，地图只标出发锚点。"),index:start};
}

// Use the mine's existing landmarks, including its map-9 namespace. These
// steps are directions only. They must not borrow the mine's actual cursor.
export function seedPath(mine:Plan):ReturnPath|undefined {
  if (mine.mapId!==9 || mine.kind!=="guided") return;
  const r=mine.all;
  const index=r.points.findIndex(p=>p.id===90026480);
  if (index<0) return;
  const chest=r.points[index];
  const path=returnPath(r,index,0,mine);
  const start=path.steps[0];
  if (start.mode!=="teleport" || chest.anchor.id!==90025269) return;
  const steps:Via[]=[{...start,tip:"切到层岩巨渊地下矿区，传送至"+start.name+"。"}];
  for (const [id,name] of [
    [90025512,"高架与起重机"],[90025513,"半山洞口"],[90026465,"风元素方碑"],
    [90026466,"岩元素方碑"],[90026467,"雷元素方碑"],[90026480,"树洞宝箱"],
  ] as const) {
    const p=r.points.find(t=>t.id===id);
    if (!p || p.sectionId!==chest.sectionId) return;
    const tip=id===90025512 ? "往东沿高架找起重机，向东南看半山洞口。" : p.tip;
    steps.push({x:p.x,y:p.y,name,tip,mode:"walk",manual:true});
  }
  return sidePath(path,"seed","第十幅 · 干枯的种子",steps,
    "带风、岩、雷。先推进「层岩巨渊深游记」进入地下矿区。");
}

export function sidePath(path:ReturnPath,trip:NonNullable<ReturnPath["trip"]>,
    title:string,steps:Via[],note:string):ReturnPath {
  const {view}=path;
  const last=steps[steps.length-1];
  const point={...view.points[0],x:last.x,y:last.y,name:last.name,tip:last.tip,
    script:{no:title,tip:last.tip,via:steps,manual:true}};
  return {...path,title,trip,steps,note,index:0,end:steps.length-1,
    view:{...view,id:trip+"/"+view.id,area:title,points:[point]}};
}

// Replace only the first transfer. Retain every later cave, floor change
// and destination. Reaching a waypoint by foot can acknowledge that
// waypoint, but never an interaction or reward at the same coordinates.
export function fromSurface(path:ReturnPath,walk:Via[],anchors?:readonly Anchor[]):ReturnPath|undefined {
  const north=!!path.view.points[0].north;
  const mountain=path.view.mapId===36 || north;
  const nested=mountain || !!path.view.points[0].sectionId?.startsWith("guide:蒙德:field:");
  const last=walk[walk.length-1], original=path.steps[0];
  if (path.index || (path.trip && path.trip!=="recheck" && !(nested && (path.trip==="entrance" || path.trip==="camp"))) ||
      walk.length<(mountain ? 2 : 3) || walk[0].mode!=="teleport" ||
      original.mode!=="teleport" || (last?.mode!=="walk" && !((north || path.view.mapId===7 || path.view.mapId===34 || path.view.mapId===36 || path.view.points[0].sectionId?.startsWith("guide:纳塔:field:")) && last?.mode==="portal")) ||
      last.x!==original.x || last.y!==original.y) return;
  const steps=[...walk,...path.steps.slice(1)];
  const {view}=path;
  const {name,x,y}=steps[0];
  // Entering the Dragon's Residence can require another locked waypoint.
  // Preserve the origin's ID and floor for a second explicit request.
  const pin=steps[0].warpPin ?? steps[0];
  const origin=anchors?.find(a=>a.x===pin.x && a.y===pin.y && (!nested || a.name===name));
  // The camp is also a later destination after investigating the wind
  // or the summit. Only an already-expanded approach can form a cycle.
  const nextWarp=path.trip==="camp" ? path.steps.findIndex((s,i)=>i>0 && s.mode==="teleport") : -1;
  const approach=nextWarp<0 ? path.steps : path.steps.slice(0,nextWarp);
  if (nested && anchors && (!origin || approach.some(s=>s.x===x && s.y===y && s.name===name))) return;
  const start=origin ? {...origin,name,place:name} : {...view.start,x,y,layer:0,name,place:name};
  const point={...view.points[0],anchor:start,script:{no:path.label,tip:steps[steps.length-1].tip,via:steps,manual:true}};
  return {...path,steps,trip:path.trip ?? "entrance",end:path.end+walk.length-1,
    view:{...view,id:"entrance/"+view.id,start,points:[point]}};
}

export function returnStage(path:ReturnPath):CheckpointState {
  return {via:path.steps[path.index],index:path.index,total:path.end+1,
    changed:false,frozen:false,advanced:false,status:"返程"};
}
