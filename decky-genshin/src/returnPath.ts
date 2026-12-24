import type { CheckpointState, Via } from "./checkpoints";
import type { Plan, PlannedPoint, PlannedRoute } from "./planner";
import type { Route } from "./routes";
import type { Step } from "./journey";

// These older chapters describe the shared entrance only on the first
// reward. Keep that information separate from the original walk, including
// its signatures, numbering and inherited actions after a skip.
const sharedEntrances = new Map<number, string>([
  [11569,"盐封入口"], [1133,"瀑布入口"], [65021,"山洞入口"],
  [65137,"王山厅入口"], [67656,"瀑布下的洞口"],
  [67669,"地下水路出口"], [66981,"南岸洞口"],
]);

const floors = ["","地下","水下","水下洞穴"];
const directions = ["东","东南","南","西南","西","西北","北","东北"];

export function returnDirection(from:Via | undefined, to:Via) {
  if (to.mode==="teleport") return "手动传送";
  if (to.mode==="portal") return "穿过传送门";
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
  const active=own[stage];
  const actions:Via[]=[];
  if (point.script) {
    let first=index;
    while (first>0 && points[first-1].sectionId===point.sectionId) first--;
    for(let i=first;i<index;i++) {
      const earlier=points[i];
      for(const v of earlier.script?.via ?? []) {
        if (v.t==null && (v.mode==="teleport" || v.mode==="portal" ||
            v.neededFor?.includes(point.id) || sharedEntrances.get(earlier.id)===v.name ||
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
  let start:Via|undefined;
  const prefix:Via[]=[];
  for(let i=0;i<at;i++) {
    const v=actions[i];
    if (v.mode==="teleport") {
      start=v;
      prefix.length=0;
    } else if (v.t==null && (!v.neededFor || v.neededFor.includes(point.id) ||
               v.mode==="portal" || actions[i+1]?.mode==="portal")) {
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
  const origin:Via=start ?? {x:anchor.x,y:anchor.y,mode:passage ? "walk" : "teleport",
    name:anchor.name,tip:anchor.tip};
  const sign=origin.warpPin ?? origin;
  const landmark=plan?.anchors.find(a=>Math.hypot(a.x-sign.x,a.y-sign.y)<1);
  // The atlas numbers Enkanomiya anchors by latitude. Field walks name
  // the same pins after their landmarks, which players can find in game.
  const fieldName=(route.mapId===7 || point.sectionId?.startsWith("guide:须弥:field:")) && point.script?.field && landmark?.id===anchor.id ? anchor.name : undefined;
  const name=passage ? "跨图密道" : fieldName ?? landmark?.name ?? origin.name;
  const region=[...new Set([plan?.nation,landmark?.area ?? point.area].filter(Boolean))].join(" · ");
  const first:Via={...origin,name,tip:passage ? point.chapter?.note ?? point.tip :
    (region ? region+"。 " : "")+"打开游戏地图，传送到"+name+"。"};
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
    steps.push({x:point.x,y:point.y,name:label+" · "+point.name,mode:"walk",tip:saltTip(point.id) ?? tip});
  }
  // Expose a one-point view to the existing HUD. It is not registered as a
  // route and cannot acquire a ledger entry, cursor or checkpoint.
  const dest=steps[steps.length-1];
  const displayAnchor={...anchor,...point.anchor,x:sign.x,y:sign.y,name,place:name,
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

export type ReturnPath = ReturnType<typeof returnPath> & { trip?:"seed"|"entrance"|"riddle" };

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
export function fromSurface(path:ReturnPath,walk:Via[]):ReturnPath|undefined {
  const last=walk[walk.length-1], original=path.steps[0];
  if (path.index || path.trip || walk.length<3 || walk[0].mode!=="teleport" ||
      original.mode!=="teleport" || last?.mode!=="walk" ||
      last.x!==original.x || last.y!==original.y) return;
  const steps=[...walk,...path.steps.slice(1)];
  const {view}=path;
  const {name,x,y}=steps[0];
  const start={...view.start,x,y,layer:0,name,place:name};
  const point={...view.points[0],anchor:start,script:{no:path.label,tip:steps[steps.length-1].tip,via:steps,manual:true}};
  return {...path,steps,trip:"entrance",end:path.end+walk.length-1,
    view:{...view,id:"entrance/"+view.id,start,points:[point]}};
}

export function returnStage(path:ReturnPath):CheckpointState {
  return {via:path.steps[path.index],index:path.index,total:path.end+1,
    changed:false,frozen:false,advanced:false,status:"返程"};
}
