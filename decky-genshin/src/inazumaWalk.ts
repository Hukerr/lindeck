import { INAZUMA, ENKANOMIYA } from "./smartRoute";
import type { Via } from "./checkpoints";
import type { FieldSource } from "./fieldWalk";
import type { Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import { chapters } from "./inazumaStages";
import { sealGroups } from "./inazumaProgress";
import { inazumaTips } from "./inazumaTips";
import supplement from "./inazumaExtras.json";

export const islands = Object.keys(chapters).filter(name => name !== "渊下宫");

const hints: Record<string,string> = {
  雷灵:"先看好雷灵的飞行方向，跟到终点再确认。",
  指引仙灵:"跟随仙灵回到仙灵之庭，留意附近其他空庭。",
  限时挑战:"先看清挑战目标，完成后领箱。可标待核再试。",
  元素方碑:"看方碑图案选对应元素，留意点亮顺序。",
  火炬机关:"用火元素点燃周围的火炬，检查遮挡物后方。",
  微解谜:"在标记附近找可交互物、发光点或异常摆放的物件。",
  机关立方:"先看各方块联动关系，再统一朝向或亮片数量。",
  雷霆探针:"带雷种子或附雷，让指针与底座凸起对齐，再离开感应范围。",
  电气传导:"移动继电石，接通放电石和聚电石。缺一段时可用附雷角色。",
  连线石板:"从发光石板开始，一笔走完所有需要点亮的格子。",
  剑柄:"附近先取雷种子，再触碰剑柄，留意雷击和武士。",
  鲸井小弟:"对话后连续找三次手鞠。找不到时先看高差。",
  首杀敌人:"清理标记附近的目标，确认是否掉落宝箱。",
  巨型碎石:"用双手剑或岩元素打碎石堆，检查后方。",
  挖掘宝箱:"贴近地面找「挖掘」提示，挖出后开箱。",
  奇馈宝箱:"鹤观部分宝箱按现实日轮换。今日未出现就待核，改日回访。",
  木匣藏物箱:"检查水边或水面的小木匣，调查取物后确认。",
  碎石藏物箱:"找可调查的碎石堆，取物后确认。",
};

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
  [13393,13391],[13394,13391],[13289,13391],[13391,14030],
  [13528,13506],[12946,13506],[12948,13506],[14029,91887],[16380,17616],
  [47980,47983],[47979,47983],[47981,47984],[47982,47984],[17360,16366],
  [47782,15849],[16408,16136],[16801,15850],[19253,19190],[19191,19203],
  [18690,18628],[18691,18628],[18692,18628],[70022752,70021606],
  [70022854,70022928],[70022304,70021698],[70022305,70021698],
  [70022301,70021735],[70022302,70021735],[70022303,70021735],
  [70022354,70021736],[70022356,70021651],
]);
function instructions(pin:Target,refs:Ref[],depths:boolean,names:Map<number,string>) {
  if (depths) {
    const hint=sealInstructions(pin,refs,names);
    if (hint) return hint;
  }
  const tip=inazumaTips[pin.id];
  if (pin.name==="稻妻地灵龛") return tip+"需稻妻地灵龛之钥。";
  if (tip) return tip;
  if (pin.name==="幻影") return depths ? "切常夜与残影交谈，完成对应要求后再确认。" :
    "先完成「雾海纪行」第四日，再找幻影。部分委托需要跨日。";
  if (pin.name==="雷霆探针" || pin.name==="剑柄") return hints[pin.name]+nearestHint(pin,refs,208,"雷种子");
  return hints[pin.name] ?? (pin.layer ? "在下层找"+pin.name+"，先核对洞口和高度。" :
    "寻找"+pin.name+"，检查周围地形及守卫。开箱后确认。");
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
  const refs=extra.references.map(([id,x,y,,label])=>({id:id-offset,x,y,label}));
  const lower=new Set(extra.underground);
  const previous=new Set(plan.all.points.map(p=>p.id));
  const numbered=new Map<string,number>();
  const stages=(depths ? ["渊下宫"] : islands).flatMap(island=>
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
        const number=(numbered.get(pin.name) ?? 0)+1;
        numbered.set(pin.name,number);
        const target={...pin,area:island,layer:lower.has(pin.id) ? 1 : pin.layer};
        return {target,tip:instructions(target,refs,depths,names),no:pin.name.replace("的宝箱","箱")+" "+number};
      });
      return {anchor,title,note,entries,targets,sectionId:plan.id+":field:"+ids[0]};
    }));
  if (pins.size) throw Error("稻妻存在未编入分段的标记");

  function walk(suffix:string,area:string,include:(pin:Target)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    stages.forEach(({anchor,title,note,entries,targets,sectionId},order)=>{
      const stops=targets.filter(p=>include(p.target));
      if (!stops.length) return;
      const via:Via[]=[{x:anchor.x,y:anchor.y,mode:"teleport",name:anchor.name,
        tip:depths && order===0 ? "完成「止水之潘」，从珊瑚宫的漩涡进入渊下宫。到蛇肠之路后继续。" :
          anchor.id===12740 && order===0 ? "乘船抵达离岛，先点亮东北侧七天神像。已在神像旁可继续。" :
          "从"+anchor.name+"出发。未解锁先按分段提示前往。"}];
      for (const ref of entries) {
        const name=ref.label===190 ? "浪船锚点" : ref.label===322 ? "蛇回捷径" : "洞口";
        via.push({x:ref.x,y:ref.y,mode:"walk",manual:true,name,tip:entries.length>1 && ref.label===190 ? "在岸边召唤浪船，再往东北的小岛开。" : note ?? "先到"+name+"。",neededFor:stops.map(s=>s.target.id)});
      }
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
        const entrance=noteIndex>=i ? "note/17535" : shared;
        const relatedId=checks.get(target.id);
        const check=!!relatedId || target.name.startsWith("封锁点") || target.name==="幻影" ||
          [14599,91887,14144,14145,70023429].includes(target.id);
        points.push({...target,anchor,sectionId,tip,chapter:{name:title,note,order},
          script:{tip,no,manual:true,field:check ? "check" : "collect",relatedId,entrance,via:i ? [] : via}});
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
  return {...plan,variants:[main,...groups,...specials,added]};
}
