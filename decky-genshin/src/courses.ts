import type { Plan, PlannedPoint, PlannedRoute, Script } from "./planner";
import type { Via } from "./checkpoints";

export type Stop = Script & { id:number; finish?:{x:number;y:number} };
export type ChapterData = {
  id:string; title:string; bvid:string; page:number; anchor:number;
  origin?:{x:number;y:number;name:string}; note?:string; stops:Stop[];
};
type Oculi = Pick<ChapterData,"page"|"anchor"|"origin"|"note"|"title"> & { order:number[][] };

// The old video numbers and the atlas IDs are independent. Only the latter
// belong in the shared ledger. A chart-only point has no playback timestamp.
export function oculusChapters(rows:Oculi[], tips:Record<string,Omit<Script,"no">>): ChapterData[] {
  return rows.map(row=>({
    ...row, id:"geo-"+row.page, title:"岩神瞳 · "+row.title, bvid:"BV1Df4y1i7jB",
    stops:row.order.map(([n,id])=>({
      id, no:"岩神瞳 "+n, ...tips[id], manual:true,
      tip:tips[id]?.tip ?? row.note ?? "按标记接近，留意上下层和山洞入口。",
    })),
  }));
}

function requirePoint<T>(point:T|undefined, id:number) {
  if (!point) throw Error("找不到跟跑点位 "+id);
  return point;
}

export function guidedPlan(plans:Plan[], nation:string, chapters:ChapterData[]):Plan {
  const source=plans.find(p=>p.nation===nation && p.kind==="mixed")!;
  const pins=new Map(source.all.points.map(p=>[p.id,p]));
  const id="guide:"+nation;
  const sections:PlannedRoute[]=chapters.map((row,order)=>{
    const sectionId=id+":"+row.id;
    const anchor=requirePoint(source.anchors.find(p=>p.id===row.anchor),row.anchor);
    const start=row.origin ? {...anchor,...row.origin,place:row.origin.name,tip:row.note ?? ""} : anchor;
    const points=row.stops.map((stop,i):PlannedPoint=>{
      const pin=requirePoint(pins.get(stop.id),stop.id);
      pins.delete(stop.id);
      const via:Via[]=[...stop.via ?? []];
      // A new chapter starts independently. Do not draw a path between
      // two unrelated sections or ask the player to swim across a portal.
      if (!i && via[0]?.mode!=="teleport") {
        via.unshift({x:start.x,y:start.y,mode:"teleport",name:start.name,
          tip:"传送到"+start.name+"，到达后继续。"});
      }
      const manual=stop.manual ?? (stop.t==null || pin.category==="oculus" || pin.category==="puzzle" || !!pin.layer);
      const script:Script={no:stop.no,tip:stop.tip,t:stop.t,via,manual};
      return {...pin,...stop.finish,tip:stop.tip,anchor:start,sectionId,script,
        chapter:{name:row.title,order,bvid:row.bvid,part:row.page,note:row.note}};
    });
    return {id:sectionId,area:row.title,kind:"攻略跟跑",start,points};
  });
  const all={id,kind:"攻略跟跑",area:nation+"精选",start:sections[0].start,points:sections.flatMap(s=>s.points)};
  return {id,nation,kind:"guided",label:nation+"攻略跟跑",anchors:source.anchors,all,sections};
}

// In the continuous walk pick up nearby oculi during the chest runs.
// Standalone chapters retain their own starts, approaches and citations.
export function joinLiyue(plan:Plan):Plan {
  const points=plan.all.points;
  const byId=new Map(points.map(p=>[p.id,p]));
  const after=new Map<number,PlannedPoint>();
  function insert(previousId:number,oculusId:number,tip:string,via:Via[]=[]) {
    const prev=requirePoint(byId.get(previousId),previousId);
    const eye=requirePoint(byId.get(oculusId),oculusId);
    after.set(previousId,{...eye,anchor:prev.anchor,sectionId:prev.sectionId,tip,
      chapter:{...eye.chapter!,name:prev.chapter!.name,note:"顺路拿岩神瞳，单独跑本段可在范围里选岩神瞳。"},
      script:{...eye.script!,tip,via,joined:true}});
  }
  insert(4728,152,"先别下船。回到甲板，借圆鼓登上绿瓦屋脊，船位以现场为准。");
  insert(3963,256,"从木阳台沿树干爬高，跳上蓝瓦，沿屋脊去最高的尖顶。");
  insert(2106,257,"从平台往西贴檐下降，查看楼梯下层木梁之间。");
  insert(2548,145,"从南桥侧面跳下，面朝桥底开翼，贴水穿过两根桥柱。",[
    {x:-1023,y:1504,name:"客栈南桥",mode:"glide",tip:"从小石柱飞回南桥，落到桥面上回满体力。"},
  ]);
  insert(1207,146,"从营地沿岛链向北，到坡顶找小风车。用风元素激活，乘风场升空。");
  const moved=new Set([...after.values()].map(p=>p.id));
  const result:PlannedPoint[]=[];
  for (const point of points) {
    if (moved.has(point.id)) continue;
    if (point.id===2804) {
      const tip="从桥下回到南岸，沿西侧崖脚找碎石，打碎后取箱。";
      result.push({...point,tip,script:{...point.script!,tip,via:[],joined:true}});
    } else result.push(point);
    const next=after.get(point.id);
    if (next) result.push(next);
  }
  return {...plan,all:{...plan.all,points:result}};
}
