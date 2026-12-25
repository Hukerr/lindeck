import type { Via } from "./checkpoints";
import type { FieldSource } from "./fieldWalk";
import type { Anchor, Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import { FONTAINE, OLD_SEA, samePathStashes } from "./smartRoute";
import { earlierLocations, fontaineStages, waypoints, zones } from "./fontaineStages";
import { fontaineTips } from "./fontaineTips";
import { branches, buoys, cores, isFontaineCheck, otters, related, seaOffset, treasureMaps } from "./fontaineLinks";
import { doors, fontaineEntrances } from "./fontaineEntrances";
import extra from "./fontaineExtras.json";

const stash=new Set([129,329,366]);
const entryNotes:Record<number,string>={
  50980:"先回到湖心三晶体旁。若水仍烫，先解晶体再进水环。",
  53846:"下层灭火、注水后进单向洋流，游向上层。",
  55810:"在东崖推球入环，让岩石破开。下潜到池底找漩涡。",
  55917:"从池底穿漩涡，传到沉船下方。向上找船底破口。",
  53971:"由北向南游到锻压塔。先核实水位，再进下层。",
  68708:"先同箱边章鱼对话，再按顺序跟它三次。",
  51902:"水仙的安第二幕，从高塔进入长廊。按绕行圈次取箱。",
  81675:"第三圈逆走，从电梯后方的窗口跳出长廊。",
  85279:"到揭示之书前。交页在外面，找四仙灵要选冥想。",
  85334:"完成水色潮痕后，阅读学院尽头桌上的书进入结社。",
};
// Filtering can remove the entire walk between two targets. These are
// deliberate restarts on the short walks only, never across a cave gate.
const restarts:Record<string,Record<number,[number,string?]>>={
  oculi:{50167:[50046],50164:[50046],50112:[50045],50150:[50058],50116:[50056],
    53918:[53864],55805:[55774],55807:[55783]},
  timed:{50982:[50040],55952:[55774]},
  seelies:{51074:[52029]},
  stashes:{53020:[50054],54401:[53853],55037:[53853],54424:[53863]},
  added:{54192:[53867,"黎翡神像 · 东南岸下潜"]},
  buoys:{52200:[50065,"塞洛海原 · 上浮找浮标"]},
  tuning:{56277:[55773,"秋分山东北 · 向东南下潜"],56272:[55772,"卡布狄斯堡 · 西北下潜"]},
};
function trip(id:number,x:number,y:number,neededFor:number[],note:string):Via {
  const name=doors[id];
  if (!name) throw Error("缺少枫丹通路 "+id);
  return {x,y,name,neededFor,manual:true,...(id===55917 ? {mode:"portal" as const,portalCue:"穿过池底漩涡"} : {mode:"walk" as const}),
    tip:entryNotes[id] ?? (note && note.length<=32 ? note : "到"+name+"，先核对入口和楼层。")};
}
const byName=(name:string)=>name.replace("的宝箱","箱").replace("枫丹藏物箱","藏物箱");

// Snapshot IDs for map 34 are local. Keep the atlas, the old video script,
// and even the two raw positions of rewards moved by a quest immutable.
export function fontainePlan(source?:FieldSource,old?:Plan):Plan {
  const sea=!old;
  const info=sea ? extra.sea : extra.mainland;
  const {mapId}=info;
  const base=sea ? OLD_SEA : FONTAINE;
  const nation=sea ? "旧日之海" : "枫丹";
  const offset=sea ? seaOffset : 0;
  if (!sea && (source?.mapId!==mapId || old?.id!==base || old.mapId!==mapId)) throw Error("枫丹地图不符");
  const pins=new Map((source?.all.points ?? []).map(p=>[p.id,p]));
  const tag=new Map<number,number>();
  const anchors=new Map<number,Anchor>();
  function waypoint(a:Anchor) {
    const place=waypoints[a.id-offset];
    if (!place) throw Error("未命名锚点 "+a.id);
    const name=place+(a.kind==="statue" ? "七天神像" : "锚点");
    anchors.set(a.id-offset,{...a,place,name,tip:nation+" · "+name});
  }
  for (const a of source?.anchors ?? []) waypoint(a);
  const labels=new Map(info.labels.map(row=>[Number(row[0]),String(row[2])]));
  for (const [id,x,y,label,layer] of info.points) {
    const name=labels.get(label);
    if (!name || pins.has(id)) throw Error("枫丹增补标记无效 "+id);
    const point={id:id+offset,x,y,area:nation,tip:"",layer,name};
    if (label===3) { waypoint({...point,kind:"waypoint",place:name}); continue; }
    tag.set(id,label);
    pins.set(id,{...point,category:label===508 ? "oculus" : [17,44,45,46,269].includes(label) ? "chest" : "extra"});
  }
  const refs=new Map(info.references.map(([id,x,y,label,layer])=>[id,{x,y,label,layer}]));
  const positions=new Map<number,{x:number;y:number}>([...refs,...pins]);
  const floors=new Map<number,string>();
  for (const [,,floor,,ids] of info.floors as [number,number,string,number[],number[]][]) {
    for (const id of ids) floors.set(id,floor);
  }
  const counts=new Map<string,number>();
  const seen=new Set<number>();
  const alternate=new Map<number,{before:Target;key:string}>();
  const rows=fontaineStages.filter(([z])=>(z>=8)===sea).map(([z,path,title,ids,gate,note],order)=>{
    const [warp,...entries]=path;
    const anchor=anchors.get(warp);
    if (!anchor || !zones[z]) throw Error("枫丹路线起点无效 "+title);
    const stops=ids.map(id=>{
      const pin=pins.get(id), tip=fontaineTips[id];
      if (!pin || !tip || seen.has(id)) throw Error("枫丹重复或缺少目标 "+id);
      seen.add(id);
      const name=byName(pin.name),n=(counts.get(name) ?? 0)+1;
      counts.set(name,n);
      const area=zones[z];
      const moved=earlierLocations[id];
      if (moved) {
        const earlier=pins.get(moved);
        if (!earlier || !fontaineTips[moved] || earlier.name!==pin.name) throw Error("移位目标不符 "+id);
        // Two pre-submersion icons inherit the post-quest water flag.
        const layer=moved===56335 || moved===56336 ? 0 : earlier.layer;
        alternate.set(id,{key:gate,before:{...earlier,id,area,layer,tip:fontaineTips[moved]}});
      }
      const target:Target={...pin,area,tip,layer:id===69234 ? 2 : pin.layer};
      const no=name+" "+n;
      const field=isFontaineCheck(target.id) ? "check" as const : "collect" as const;
      return {id,target,script:{no,tip,manual:true,field,relatedId:related.get(target.id),entrance:path.join("/")}};
    });
    const doorSteps=entries.map(id=>{
      const location=positions.get(id);
      if (!location) throw Error("枫丹通道缺失 "+id);
      return {id,x:location.x,y:location.y};
    });
    return {anchor,order,sectionId:base+":field:"+ids[0],title,note,gate,stops,doorSteps};
  });
  if (seen.size+alternate.size!==pins.size) throw Error("枫丹待核点数不符");
  const isStash=(i:number)=>stash.has(tag.get(i) ?? 0);
  function walk(suffix:string,area:string,include:(id:number,p:Target)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    for (const {anchor,order,sectionId,title,note,gate,stops,doorSteps} of rows) {
      const selected=stops.filter(({id,target})=>include(id,target));
      if (!selected.length) continue;
      const needed=selected.map(s=>s.target.id);
      const via:Via[]=[{x:anchor.x,y:anchor.y,mode:"teleport",name:anchor.name,
        tip:!order ? note : "从"+anchor.name+"出发。"+(doorSteps.length ? "先按途经点找入口。" : "")},
        ...doorSteps.map(d=>trip(d.id,d.x,d.y,needed,note))];
      let start=anchor, section=sectionId, name=title, entrance=selected[0].script.entrance;
      for (const [i,{id,target,script}] of selected.entries()) {
        let approach=i===0 ? via : [];
        const restart=restarts[suffix]?.[id];
        if (restart) {
          const [warp,label]=restart;
          const next=anchors.get(warp);
          if (!next || doorSteps.length) throw Error("枫丹专项起点不符 "+id);
          start=next;
          section=base+":field:"+id;
          name=label ?? title;
          entrance=String(warp);
          approach=[{x:start.x,y:start.y,mode:"teleport",name:start.name,
            tip:"回到"+start.name+"。"+(label?.split(" · ")[1] ?? "从这里出发更近。")}];
        }
        const floor=floors.get(id);
        const level=floor && !name.includes(floor) && !alternate.has(id) ? "所在层 · "+floor+"。" : "";
        points.push({...target,anchor:start,sectionId:section,chapter:{order,name,note:level+note || undefined,gate:gate || undefined},
          script:{...script,entrance,via:approach}});
      }
    }
    if (!points.length) throw Error("枫丹空路线 "+area);
    return {id:suffix ? base+":"+suffix : base,area,points,mapId,kind:"攻略跟跑",start:points[0].anchor};
  }
  const main=walk(sea ? "" : "complete",sea ? "旧日之海连跑" : "枫丹八区连跑",id=>!isStash(id));
  const areas=zones.slice(sea ? 8 : 0,sea ? 10 : 8).map(area=>{
    const points=main.points.filter(p=>p.area===area);
    return {...main,area,id:base+":zone:"+area,points,start:points[0].anchor};
  });
  const focus=(key:string,label:string,ids:number[])=>{
    const wanted=new Set(ids);
    return walk(key,label,id=>wanted.has(id));
  };
  const kind=(key:string,name:string)=>walk(key,name,(_,t)=>t.name===name);
  const variants=[...(sea ? [] : [main]),...areas,
    kind("oculi","水神瞳"),kind("shrines","枫丹地灵龛"),kind("music","旋曜玉帛"),kind("remarkable","奇馈宝箱"),
    kind("seelies","指引仙灵"),kind("timed","限时挑战"),kind("symphony","乐章")];
  if (sea) {
    variants.push(focus("octopus","螺帽章鱼与护送奖励",[...Array.from(tag).filter(([,v])=>v===588).map(([i])=>i),
      68702,68705,68707,68708,68688,68689]));
  } else {
    const previous=new Set(old!.all.points.map(p=>p.id));
    variants.push(focus("otters","悠悠海獭与团聚箱",[...otters,50284]),
      focus("cores","神秘的核心与亨利",[...cores,50258,50259]),
      focus("buoys","海面浮标与空中终点",[...buoys,52201,58180]),
      focus("maps","藏宝图与对应宝箱",treasureMaps.flat()),
      focus("branches","幽林枝与水池入口",[...branches.flat(),55810,56274]),
      focus("cups","枯竭之螺杯",[50278,56367,50272,56366,55909,56364,54036,56365]),
      walk("books","魔导书与书柜",(id,p)=>tag.get(id)===587 || p.name==="书柜"),
      focus("corridor","安眠处与回旋长廊",[50335,50341,50340,50339,50334,50329,50161]),
      focus("mirrors","谜镜回访",rows.filter(r=>r.gate==="mirror").flatMap(r=>r.stops.map(s=>s.id))),
      walk("tuning","谐律簧管与势能球",(_,p)=>p.name==="谐律簧管" || p.name==="势能球"),
      walk("factory","迁能终端与稳定器",(_,p)=>p.name==="迁能终端" || p.name==="稳定器"),
      walk("crates","木匣和碎石藏物箱",i=>[129,329].includes(tag.get(i) ?? 0)),
      walk("added","枫丹仅跑新增",i=>!isStash(i) && !previous.has(i)));
  }
  variants.push(walk("stashes","枫丹藏物箱",id=>tag.get(id)===366));
  // Reproject just the twelve moved markers, including specialist walks.
  // Do not mutate a plan cached by a previous save or the unfiltered atlas.
  function terrain(earlier:readonly string[],walks=variants) {
    if (!earlier.length) return walks;
    return walks.map(route=>{
      if (!route.points.some(p=>alternate.has(p.id))) return route;
      const points=route.points.map(p=>{
        const alt=alternate.get(p.id);
        if (!alt || !earlier.includes(alt.key)) return p;
        const target=alt.before;
        return {...p,...target,script:{...p.script!,tip:target.tip}};
      });
      return {...route,points};
    });
  }
  const plan:Plan=old ?? {id:base,nation,kind:"guided",mapId,all:main,sections:[],anchors:[],label:"旧日之海攻略跟跑"};
  // Search the warehouse while its transmission valve is open and take
  // the submerged-tower stash on the same visit to the decorated room.
  const collection=samePathStashes(walk("collect",nation+" · 全收集",()=>true),sea ? {
    340068898:340068675,340068890:340068806,340068900:340068617,
  } as Record<number,number> : {
    53220:50214,53292:53293,52202:50347,52162:50319,52214:52224,
    52232:52212,52233:52229,52241:52213,53025:50097,52251:50100,
    54431:53958,55036:53963,56790:56183,59816:55922,68425:68386,
  });
  return {...plan,variants,collection,terrainCollection:sea ? undefined : (state)=>terrain(state,[collection])[0],anchors:[...anchors.values()],terrain:sea ? undefined : terrain,
    references:new Map(Array.from(refs,([id,v])=>[id+offset,v])),entrances:fontaineEntrances(anchors,refs)};
}
