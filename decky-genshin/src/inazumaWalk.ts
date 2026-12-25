import { INAZUMA, ENKANOMIYA } from "./smartRoute";
import type { Via } from "./checkpoints";
import type { FieldSource } from "./fieldWalk";
import type { Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import { chapters } from "./inazumaStages";
import { poolCrates, sealGroups } from "./inazumaProgress";
import { inazumaTips } from "./inazumaTips";
import supplement from "./inazumaExtras.json";

export const islands = Object.keys(chapters).filter(name => name !== "渊下宫");

type Ref = {id:number; x:number; y:number; label:number};
function nearestHint(pin:Target,refs:Ref[],label:number,name:string) {
  let shortest=100, direction="";
  for (const ref of refs) {
    if (ref.label!==label) continue;
    const x=ref.x-pin.x, y=ref.y-pin.y, distance=Math.hypot(x,y);
    if (distance>=shortest) continue;
    shortest=distance;
    direction=["东","东南","南","西南","西","西北","北","东北"][(Math.round(Math.atan2(y,x)*4/Math.PI)+8)%8];
  }
  return direction ? (shortest<6 ? "附近" : "目标"+direction+"约"+Math.round(shortest)+"格")+"有"+name+"，注意高差。" : "";
}

function sealInstructions(pin:Target,refs:Ref[],names:Map<number,string>) {
  if (pin.name.startsWith("封锁点")) {
    const group=sealGroups.find(g=>g.night.includes(pin.id) || g.day.includes(pin.id));
    if (!group) throw Error("缺少封锁点昼夜提示 "+pin.id);
    const phase=group.day.includes(pin.id) ? "白夜" : "常夜";
    const approach=group.reward===70022756 ? "从北或东洞口下到废墟。" :
      group.reward===70021697 ? "从锚点下滑到洞口左转。" :
      [70022748,70022921].includes(group.reward) ? "在悬崖下的洞里。" : "";
    return "切"+phase+"，用键纹"+pin.name.slice(-1)+"解除此印。"+approach+nearestHint(pin,refs,323,"昼夜机关");
  }
  const group=sealGroups.find(g=>g.reward===pin.id);
  if (!group) return;
  const need=(phase:string,ids:number[])=>ids.length ? phase+ids.map(id=>{
    const type=names.get(id);
    if (!type) throw Error("缺少封锁点 "+id);
    return type.slice(-1);
  }).join("、") : "";
  return "键纹解印 · "+[need("白夜",group.day),need("常夜",group.night)].filter(Boolean).join("，")+"。"+group.tip;
}

// Mechanisms and associated rewards are confirmed separately. Neither
// position nor ticking an item in the notebook can award another marker.
const checks=new Map<number,number>([
  [26714,12670],[16319,16318],[13397,15702],[14600,14202],[14601,14198],
  [13393,13391],[13394,13391],[13289,13391],[13391,14030],
  [12940,13503],[13523,13503],[13524,13503],[13738,13737],[14186,16779],
  [13784,13758],[13777,13758],[13776,13758],[14515,12912],
  [12978,15678],[12975,15678],[12980,15678],[12963,12896],[12971,12896],
  [16381,17616],[16382,17616],[17301,15872],[16346,15893],[17365,16349],
  [18748,18594],[18745,18594],[18746,18594],[18747,18594],[19255,19232],
  [19250,18562],[19251,18562],[19252,18562],[18715,18566],[18716,18566],[18714,18566],
  [19241,19256],[19236,19256],[19237,19256],
  [13528,13506],[12946,13506],[12948,13506],[14029,91887],[16380,17616],
  [47980,47983],[47979,47983],[47981,47984],[47982,47984],[17360,16366],
  [47782,15849],[16408,16136],[16801,15850],[19253,19190],[19191,19203],
  [18690,18628],[18691,18628],[18692,18628],
  [19409,19562],[19414,19561],[19413,19559],[19415,19544],[19412,19558],[19408,19560],
  [70022752,70021606],[70022751,70021754],[70023075,70022905],
  [70022854,70022928],[70022304,70021698],[70022305,70021698],
  [70022312,70026451],[70022311,70026451],
  [70022301,70021735],[70022299,70021735],[70022300,70021735],
  [70022302,70024380],[70022303,70024380],
  [70022354,70021736],[70022356,70021651],
]);
function instructions(pin:Target,refs:Ref[],depths:boolean,names:Map<number,string>) {
  if (depths) {
    const hint=sealInstructions(pin,refs,names);
    if (hint) return hint;
  }
  const tip=inazumaTips[pin.id];
  if (!tip) throw Error("缺少点位提示 "+pin.id);
  return pin.name==="稻妻地灵龛" ? tip+"需稻妻地灵龛之钥。" : tip;
}

// All four approaches start on the same map as the destination. Public
// puzzle and chest markers are landmarks only. Never award them on arrival.
function firstVisits(walk:PlannedRoute,refs:Ref[]) {
  const paths=new Map<number,Via[]>();
  const stop=(id:number)=>walk.points.find(p=>p.id===id)!;
  const anchor=(id:number)=>walk.points.find(p=>p.anchor.id===id)!.anchor;
  const step=({x,y}:{x:number;y:number},name:string,tip:string,mode:Via["mode"]="walk"):Via=>
    ({x,y,name,tip,mode,manual:true});
  if (walk.mapId===2) {
    const start=anchor(12735), end=anchor(47990);
    const well=refs.find(p=>p.id===46253 && p.label===410)!;
    paths.set(end.id,[
      step(start,start.name,"先带留念镜和雷元素角色。从荒海地表锚点往北偏东去残井。","teleport"),
      step(well,"荒海残井","点亮四座雷碑启动井边机关。下井用镜子照三只地狐，按墙上开关。"),
      step(stop(14030),"初次排水","面北看立方。初始状态打左下两次、右上两次。跳进宝箱旁的水洞。"),
      step(stop(14199),"再次排水","游到尽头上台阶。五块排成一行时，初始状态打中间两次。"),
      step(end,end.name,"下到排空的水道，往东北沿遗迹通道走。到平台先点亮锚点。"),
    ]);
  } else {
    const launch=(startId:number,poolId:number,endId:number,tip:string)=>{
      const start=anchor(startId),end=anchor(endId);
      paths.set(end.id,[
        step(start,start.name,tip,"teleport"),
        step(stop(poolId),"天光流泻处 · 龙蜥池","切常夜。清掉龙蜥，从池边高处开翼飞进冥鱼群，保持在正中。"),
        step(end,end.name,"停在鱼群中等上升，穿过空中传送门。抵达试炼岛再点亮锚点。","portal"),
      ]);
    };
    launch(70021577,70021719,70021593,"从图书馆山顶往东北滑，找绿色低地里的圆形水池。");
    launch(70021589,70021723,70021594,"从常夜灵庙中部往北略偏西，越过坡沿往下看圆池。");
    launch(70021584,70021728,70021592,"从蛇心南部锚点往东北，跳入坑洞，水池在下层。");
  }
  return paths;
}

// The optional seal walk keeps each reward together. Within an island,
// finish at the phase needed by the next group when possible. The IDs
// and marker numbers assigned by the main itinerary stay unchanged.
function sealSequence() {
  const rank=new Map<number,number>();
  const order=[
    22738,22731,22746,             // 狭间之街
    22749,22748,22921,             // 大日御舆
    22762,22761,22756,22760,22757,22759,22764, // 蛇心之地
    21692,22922,21688,21697,22758,23031,
  ];
  for (const reward of order) {
    const group=sealGroups.find(g=>g.reward===70_000_000+reward)!;
    const steps=reward===22760 ? [...group.night,...group.day] : [...group.day,...group.night];
    for (const id of steps) rank.set(id,rank.size);
  }
  return rank;
}

// Each projection (island, collectible or added-only) keeps the entrance of
// its first remaining stop. A cave mouth or boat is never a ledger target.
export function addInazumaWalks(plan:Plan,source:FieldSource):Plan {
  const depths=plan.id===ENKANOMIYA;
  const extra=depths ? supplement.depths : supplement.islands;
  if ((!depths && plan.id!==INAZUMA) || plan.mapId!==extra.mapId || source.mapId!==extra.mapId)
    throw Error("稻妻分区与地图不符");
  const offset=depths ? 70_000_000 : 0;
  const anchors=new Map(source.anchors.map(a=>[a.id-offset,a]));
  // Map 7's source labels all 24 anchors simply “渊下宫”. Distinguish
  // adjacent waypoints without depending on a generated atlas sort order.
  if (depths) {
    const places=["蛇肠南部","蛇肠西部","蛇肠出口","狭间南部","狭间西北","狭间中部","图书馆山顶",
      "大日北部","大日西侧","大日中央","大日东侧","蛇心北缘","蛇心祭坛","蛇心南部","蛇心东侧",
      "蛇心东岛","蛇心南岛","灵庙南峰","灵庙中部","灵庙西北","灵庙东北","歧之地","八衢彦之地","八衢姬之地"];
    places.forEach((place,i)=>{
      const a=anchors.get(21571+i);
      if (a) anchors.set(21571+i,{...a,place,name:place+"锚点"});
    });
  }
  const pins=new Map(source.all.points.map(p=>[p.id-offset,p]));
  const optional=new Set<number>();
  const names=new Map<number,string>();
  for (const [id,x,y,,label,layer] of extra.points) {
    const name=extra.labels.find(row=>row[0]===label)?.[2];
    if (typeof name!=="string" || pins.has(id-offset)) throw Error("稻妻补收标记异常 "+id);
    pins.set(id-offset,{id,x,y,name,area:plan.nation,layer,category:"extra",tip:""});
    optional.add(id);
    names.set(id,name);
  }
  const notebook=pins.get(17535);
  const shore=pins.get(14186);
  const refs=extra.references.map(([id,x,y,,label])=>({id:id-offset,x,y,label}));
  // Several pins are marked as surface by the index although their public
  // directions explicitly put them in a cellar, tunnel or underground room.
  // Apply these corrections only to field walks, never to the base atlas.
  const lower=new Set([...extra.underground,...(depths ? [
    70023262,70023036,70021606,70022742,70021680,70023035,70023429,70023075,70022905,
    70022853,70021728,70021648,70023430,70023431,70023182,70021737,70021687,70021653,
    70022748,70022750,70022754,70022921,70022259,70022293,
    70022264,70022241,70022240,70022265,70022268,70022281,
  ] : [
    12841,13409,13914,15696,12205,17347,15858,17343,12809,12803,12797,13915,
    12858,15877,12884,17345,18641,
  ])]);
  const previous=new Set(plan.all.points.map(p=>p.id));
  const areas=depths ? ["渊下宫"] : islands;
  // Keep the printed numbers from 0.9.5 when a gate or a reward moves
  // past another pin of the same kind. This affects labels only.
  const originalSlots=new Map<number,number[]>(depths ? [
    [22745,[23431,23430,22742]], [22900,[22333]], [21648,[26451]], [21702,[21735]], [23182,[21687,21653]],
  ] : [[15594,[16779]], [18564,[19241]], [18573,[19544]], [19559,[19415,19412]]]);
  const moved=new Set([...originalSlots.values()].flat());
  const labels=new Map<number,string>(), counts=new Map<string,number>();
  for (const island of areas) {
    for (const [, ,ids] of chapters[island]) {
      for (const key of ids) {
        if (moved.has(key)) continue;
        for (const id of [key,...(originalSlots.get(key) ?? [])]) {
          const pin=pins.get(id);
          if (!pin) throw Error("分段目标重复或缺失 "+island+"/"+id);
          const n=(counts.get(pin.name) ?? 0)+1;
          counts.set(pin.name,n);
          labels.set(id,pin.name.replace("的宝箱","箱")+" "+n);
        }
      }
    }
  }
  const stages=areas.flatMap(island=>
    chapters[island].map(([warp,title,ids,note,entry])=>{
      const anchor=anchors.get(warp);
      if (!anchor) throw Error("缺少传送点 "+title);
      const entries=(Array.isArray(entry) ? entry : entry ? [entry] : []).map(id=>{
        const ref=refs.find(r=>r.id===id);
        if (!ref || ![190,322,410].includes(ref.label)) throw Error("缺少分段入口 "+title);
        return ref;
      });
      const targets=ids.map(key=>{
        const pin=pins.get(key);
        if (!pin) throw Error("分段目标重复或缺失 "+title+"/"+key);
        pins.delete(key);
        const target={...pin,area:island,layer:lower.has(pin.id) ? 1 : pin.id===12848 ? 2 : pin.layer};
        return {target,tip:instructions(target,refs,depths,names),no:labels.get(key)!};
      });
      return {anchor,title,note,entries,targets,sectionId:plan.id+":field:"+ids[0]};
    }));
  if (pins.size) throw Error("稻妻存在未编入分段的标记");

  function walk(suffix:string,area:string,include:(pin:Target)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    const groups=stages.map((stage,order)=>({...stage,order,stops:stage.targets.filter(p=>include(p.target))}))
      .filter(stage=>stage.stops.length);
    if (suffix==="collect" && depths) {
      // The outer trials, library mirror and second maze supply the last
      // scarce glyphs. Order by the original first pin, not by a page number.
      const chapters=[
        21740,22316,22329,21749,21639,22319,22111,22751,22904,
        21718,24435,22930,21753,22747,22109,22741,21614,21683,
        22891,23185,22343,22287,21618,23262,24437,22105,
        21775,21731,21710,21770,21737,21687,21734,23011,22282,
        21739,22304,22918,23177,
      ];
      const rank=(g:typeof groups[number])=>chapters.indexOf(Number(g.sectionId.split(":").pop()));
      groups.sort((a,b)=>rank(a)-rank(b));
      if (groups.length!==chapters.length || groups.some((g,i)=>rank(g)!==i)) throw Error("渊下宫全收集分段不符");
      const byId=new Map(groups.flatMap(g=>g.stops.map(s=>[s.target.id,s] as const)));
      // The keys move the central temple later. Walk north for the
      // Whitenight Seelie here, before its Evernight partner and chest.
      const court=groups.find(g=>g.sectionId.endsWith(":22282"))!;
      const south=groups.find(g=>g.sectionId.endsWith(":21775"))!;
      const north=byId.get(70_022_302)!;
      court.stops=court.stops.filter(s=>s!==north);
      court.note="常夜靠近法师箱，开箱放出第三只仙灵。本段末尾回中央领箱。";
      south.stops.splice(south.stops.findIndex(s=>s.target.id===70_022_303),0,north);
      const stamp=sealSequence();
      for (const group of groups) {
        const stops=group.stops.filter(t=>!optional.has(t.target.id));
        // Take the nearby key before spending it, including the fourth
        // glyph behind the research lab and the first glyph on South Isle.
        for (const [reward,key] of [[23031,21625],[22922,21622],[22764,21650]]) {
          const i=stops.findIndex(s=>s.target.id===offset+reward);
          if (i<0) continue;
          const [prize]=stops.splice(i,1);
          stops.splice(stops.findIndex(s=>s.target.id===offset+key)+1,0,prize);
        }
        group.stops=stops.flatMap(stop=>{
          const seal=sealGroups.find(s=>s.reward===stop.target.id);
          if (!seal) return [stop];
          const ids=[...seal.day,...seal.night].sort((a,b)=>stamp.get(a)!-stamp.get(b)!);
          return [...ids.map(i=>byId.get(i)!),stop];
        });
      }
    } else if (suffix==="collect") {
      // One descent. Search the flooded corridor before opening the sluice.
      const edge=groups.find(g=>g.sectionId.endsWith(":17997"))!;
      const pool=groups.find(g=>g.sectionId.endsWith(":68272"))!;
      const crates=poolCrates.map(id=>pool.stops.find(s=>s.target.id===id)!);
      pool.stops=pool.stops.filter(s=>!poolCrates.includes(s.target.id));
      edge.stops.splice(edge.stops.findIndex(s=>s.target.id===17756),0,...crates);
      edge.note="先取岸边两只木匣。调探针、点雷碑，降水一次后进水道取四只。先别开闸。";
      pool.note="水道四只木匣都查过再继续。从树根上去开三面墙的开关，进铁门向上爬，二次排水后下到池底。";
    }
    if (suffix==="seals") {
      const rank=sealSequence();
      const index=(t:typeof groups[number]["stops"][number])=>rank.get(t.target.id)!;
      for (const g of groups) g.stops.sort((a,b)=>index(a)-index(b));
      groups.sort((a,b)=>index(a.stops[0])-index(b.stops[0]));
    }
    groups.forEach(({anchor,title,note:chapterNote,entries,stops,sectionId,order},sequence)=>{
      // Several seal groups share one chapter but require opposite phases.
      // Carry over physical entrances, never the main walk's puzzle order.
      const pool=sectionId==="guide:稻妻:field:68272";
      const note=suffix==="seals" && !entries.length && sectionId!=="guide:渊下宫:field:22918" ? undefined :
        pool && suffix==="crates" ? "只排第一次水。游到水道尽头前捞齐四只木匣，再上楼开闸。已排干就标待核。" :
        chapterNote;
      const via:Via[]=[{x:anchor.x,y:anchor.y,mode:"teleport",name:anchor.name,
        tip:depths && anchor.id===70_021_571 ? "完成「止水之潘」，从珊瑚宫的漩涡进入渊下宫。到蛇肠之路后继续。" :
          anchor.id===12740 && order===0 ? "乘船抵达离岛，先点亮东北侧七天神像。已在神像旁可继续。" :
          "从"+anchor.name+"出发。"+(note ? "未解锁先看分段提示。" : "还没点亮就先在游戏地图找它。")}];
      for (const ref of entries) {
        const name=ref.label===190 ? "浪船锚点" : ref.label===322 ? "蛇回捷径" : "洞口";
        via.push({x:ref.x,y:ref.y,mode:"walk",manual:true,name,tip:entries.length>1 && ref.label===190 ? "在岸边召唤浪船，再往东北的小岛开。" : note ?? "先到"+name+"。",neededFor:stops.map(s=>s.target.id)});
      }
      // Both banks form one puzzle. After solving the mainland side the
      // next step is the island. A direct jump still needs the launch site.
      const coast:Via|undefined=!depths && shore && stops.some(s=>s.target.id===16779) ?
        {x:shore.x,y:shore.y,mode:"walk",manual:true,name:"岸边立方",
         tip:"先看海岸两块立方的亮片数，取雷种子，沿雷极飞向东南岛。",neededFor:[16779]} : undefined;
      if (coast && stops[0].target.id===16779) via.push(coast);
      // Read the note in the cave on the first pass. The same coordinates
      // only yield a chest after retrieving the letter on the north coast.
      if (!depths && notebook && stops.some(s=>s.target.id===16388)) {
        via.push({x:notebook.x,y:notebook.y,name:"盗宝团笔记",mode:"walk",manual:true,
          tip:"到南边洞窟清掉盗宝团，读笔记。拿到林藏的信后会回来挖宝。",
          neededFor:[16388]});
      }
      // An update can move a whole group to another entrance while leaving
      // its individual targets unchanged. Keep this identity on interior stops.
      const shared=entries.length ? [anchor.id,...entries.map(ref=>ref.id)].join("/") : undefined;
      const noteIndex=stops.findIndex(s=>s.target.id===16388);
      stops.forEach(({target,no,tip},i)=>{
        const reentry=target.id===16779 && i>0 ? coast : undefined;
        // The fourth Seelie moved from the shrine to the east-coast
        // group. Both old and new stops are interior (no local via), so
        // an old walking checkpoint also needs the new waypoint identity.
        const entrance=target.id===70022742 ? "west/22752" : target.id===19544 ? "ghost/19415" : reentry ? "shore/14186" : noteIndex>=i ? "note/17535" :
          target.id===18747 ? "warp/"+anchor.id : shared;
        const relatedId=checks.get(target.id);
        const check=!!relatedId || target.name.startsWith("封锁点") || target.name==="幻影" ||
          [14518,14599,91887,14144,14145,13772,14146,17272,70023429,70023134,70022358].includes(target.id);
        points.push({...target,anchor,sectionId,tip,chapter:{name:title,note,order:suffix==="seals" || suffix==="collect" ? sequence : order},
          script:{tip,no,manual:true,field:check ? "check" : "collect",relatedId,entrance,reentry,via:i ? [] : via}});
      });
    });
    if (!points.length) throw Error("空分区 "+area);
    return {id:plan.id+":"+suffix,area,kind:"攻略跟跑",mapId:extra.mapId,start:points[0].anchor,points};
  }

  const main=walk("complete",depths ? "渊下宫连跑" : "稻妻六岛连跑",p=>!optional.has(p.id));
  const groups=depths ? [] : islands.map(island=>{
    const points=main.points.filter(p=>p.area===island);
    return {...main,id:plan.id+":island:"+island,area:island,start:points[0].anchor,points};
  });
  const specials=depths ? [
    walk("keys","键纹",p=>p.name.startsWith("键纹")),
    walk("seals","键纹封锁点",p=>optional.has(p.id)),
  ] : [
    walk("oculi","雷神瞳",p=>p.name==="雷神瞳"),
    walk("shrines","稻妻地灵龛",p=>p.name==="稻妻地灵龛"),
    walk("music","旋曜玉帛",p=>p.name==="旋曜玉帛"),
    walk("remarkable","奇馈宝箱",p=>p.name==="奇馈宝箱"),
    walk("crates","木匣藏物箱",p=>optional.has(p.id)),
  ];
  const added=walk("added",plan.nation+"仅跑新增",p=>!optional.has(p.id) && !previous.has(p.id));
  const references=new Map(extra.references.map(([id,x,y])=>[id,{x,y}]));
  const collection=walk("collect",plan.nation+" · 全收集",()=>true);
  return {...plan,collection,references,entrances:firstVisits(main,refs),variants:[main,...groups,...specials,added]};
}
