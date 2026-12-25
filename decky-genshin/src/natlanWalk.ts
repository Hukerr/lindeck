import type { Via } from "./checkpoints";
import type { FieldSource } from "./fieldWalk";
import type { Anchor, Category, Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import { NATLAN, SACRED_MOUNTAIN } from "./smartRoute";
import { natlanStages, waypoints, zones } from "./natlanStages";
import { natlanTips } from "./natlanTips";
import { calves, encounters, isNatlanCheck, jade, mountainOffset, nightRewards, stones } from "./natlanLinks";
import { natlanDoor, natlanEntrances, transfers } from "./natlanEntrances";
import extra from "./natlanExtras.json";

const stash=new Set([129,366,596]);
const highFloors=new Set(["浮土静界","「天火之冠」","传说中的天蛇船"]);
const highPoints=new Set([72402,79842,85204,79250,82599,85991,84391,84149,84150,84140,84185,84434,84435]);
const highWarps=new Set([72447,72449,79548,80030,80035,80846,82567,82568,82569]);
const shortNames:Record<string,string>={
  "勇士的挑战":"勇士","被掩埋起来的":"共鸣","绘有涂鸦的裂石":"裂石","秘源龙像...首？":"龙像",
  "部族秘藏之所":"部族秘藏","迅使试炼的钥石":"钥石","纳塔藏物箱":"藏物","枫丹藏物箱":"帐篷藏物",
  "觐见夜魂之柱":"夜魂之柱",
};
export function natlanPlan(source?:FieldSource,old?:Plan):Plan {
  const mountain=!old;
  const info=mountain ? extra.mountain : extra.mainland;
  const {mapId}=info;
  const base=mountain ? SACRED_MOUNTAIN : NATLAN;
  const nation=mountain ? "远古圣山" : "纳塔";
  const offset=mountain ? mountainOffset : 0;
  if (mountain ? source || mapId!==36 : source?.mapId!==mapId || old.id!==base || old.mapId!==mapId)
    throw Error("纳塔路线地图不符");
  const anchors=new Map<number,Anchor>();
  function waypoint(anchor:Anchor) {
    const local=anchor.id-offset,place=waypoints[local];
    if (!place || anchors.has(local)) throw Error("纳塔锚点不符 "+local);
    const name=place+(anchor.kind==="statue" ? "七天神像" : "锚点");
    anchors.set(local,{...anchor,place,name,tip:nation+" · "+name,layer:highWarps.has(local) ? 4 : anchor.layer});
  }
  const pins=new Map<number,Target>();
  const labels=new Map<number,number>();
  for (const a of source?.anchors ?? []) waypoint(a);
  for (const p of source?.all.points ?? []) pins.set(p.id,p);
  const types=new Map(info.labels.map(row=>[+row[0],{name:String(row[2]),category:String(row[1])}]));
  for (const [id,x,y,label,layer] of info.points) {
    const entry=types.get(label);
    if (!entry || pins.has(id)) throw Error("纳塔标记不符 "+id);
    const {name,category}=entry;
    const point={id:id+offset,x,y,area:nation,tip:"",layer,name};
    if (category==="waypoint") waypoint({...point,kind:"waypoint",place:name});
    else {
      labels.set(id,label);
      pins.set(id,{...point,category:category as Category});
    }
  }
  const refs=new Map(info.references.map(([id,x,y])=>[id,{x,y}]));
  const positions=new Map([...refs,...pins]);
  const floors=new Map<number,string>();
  for (const [,,floor,,ids] of info.floors as [number,number,string,number[],number[]][]) {
    for (const id of ids) floors.set(id,floor);
  }

  // In 0.13.0 the west coast shared a quest approach with the geyser.
  // Keep that exact stop for old checkpoints, never for live directions.
  const westCoast=mountain ? undefined : {entrance:"82565/82970",stop:natlanDoor(82970,positions)};
  const counters=new Map<string,number>();
  const seen=new Set<number>();
  const mainId=(id:number)=>!stash.has(labels.get(id) ?? 0) && labels.get(id)!==647;
  const rows=natlanStages.filter(([z])=>mountain===(z>=9)).map(([z,path,title,ids,gate,note],order)=>{
    const [warp,...doors]=path;
    const anchor=anchors.get(warp);
    if (!anchor || !zones[z]) throw Error("纳塔分段起点不符 "+title);
    const sectionId=base+":field:"+ids[0];
    const stops=ids.map(id=>{
      const pin=pins.get(id), tip=natlanTips[id];
      if (!pin || !tip || seen.has(id)) throw Error("纳塔重复或缺少目标 "+id);
      seen.add(id);
      const floor=floors.get(id);
      const layer=highFloors.has(floor ?? "") || highPoints.has(id) ? 4 : pin.layer;
      const name=shortNames[pin.name] ?? pin.name.replace("的宝箱","箱");
      const n=(counters.get(name) ?? 0)+1;
      counters.set(name,n);
      const no=name==="勇士" ? "勇士 "+Math.ceil(n/3)+" · "+["普通","精致","珍贵"][(n-1)%3] : name+" "+n;
      const field=isNatlanCheck(pin.id) ? "check" as const : "collect" as const;
      const level=floor && !title.includes(floor) && id!==78349 ? "所在层 · "+floor+"。" : "";
      const point:PlannedPoint={...pin,tip,layer,area:zones[z],anchor,sectionId,
        chapter:{name:title,order,note:level+note,gate:gate || undefined},
        script:{no,tip,field,manual:true,entrance:path.join("/"),via:[],
          ...(warp===82565 && [82955,82652,82663,82609].includes(id) && {retiredDetour:westCoast})}};
      return {id,point};
    });
    return {anchor,doors,stops,title,note};
  });
  // 72094 is the original video ID. Its post-rise twin is never installed
  // as an independent reward, even in the new-only walk.
  if (seen.size+Number(!mountain)!==pins.size || (!mountain && !pins.has(72095))) throw Error("纳塔目标数不符");

  function walk(suffix:string,area:string,include:(id:number,p:PlannedPoint)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    for (const {anchor,doors,title,note,stops} of rows) {
      const selected=stops.filter(s=>include(s.id,s.point));
      if (!selected.length) continue;
      const needed=selected.map(s=>s.point.id);
      // The quest at the coast is useful before the race. Stash-only
      // walks never visit the race, and the hollow tree is beside the warp.
      const approach=doors[0]===82970 && !needed.includes(82703) ? [] : doors;
      const via:Via[]=[{x:anchor.x,y:anchor.y,mode:"teleport",name:anchor.name,
        // Display the corrected NPC name without invalidating an old warp.
        ...(anchor.id===82559 && {checkpointName:"乌娅赛道东锚点"}),tip:"从"+anchor.name+"出发。"+
        (approach.length ? "先按途经点走。" : "")},...approach.map(i=>natlanDoor(i,positions,needed,note))];
      const first=selected[0].point;
      if (title==="夜神之国裂隙") {
        const {x,y}=pins.get(86059)!;
        via.push({x,y,name:"织物大厅",mode:"portal",manual:true,portalCue:"穿过西洞织物",
          tip:"从西洞织物进入大厅，先找高背座位。",neededFor:needed});
      }
      const transfer=transfers[title];
      if (transfer) {
        // A clearer cue for an existing transfer retains the original save signature.
        const [portalCue,tip,checkpointName]=transfer;
        // Even filtered walks arrive at the same side of the transfer.
        const {x,y}=stops[0].point;
        via.push({x,y,name:portalCue,mode:"portal",manual:true,portalCue,tip,checkpointName,neededFor:needed});
      }
      const head=approach===doors ? first : {...first,chapter:{...first.chapter!,note:first.tip},
        script:{...first.script!,entrance:String(anchor.id-offset)}};
      points.push({...head,script:{...head.script!,via}},...selected.slice(1).map(s=>s.point));
    }
    if (!points.length) throw Error("纳塔专项为空 "+area);
    return {id:suffix ? base+":"+suffix : base,area,points,mapId,kind:"攻略跟跑",start:points[0].anchor};
  }
  const main=walk(mountain ? "" : "complete",mountain ? "远古圣山连跑" : "纳塔九区连跑",mainId);
  const variants=mountain ? [] : [main];
  for (const area of zones.slice(mountain ? 9 : 0,mountain ? zones.length : 9)) {
    const points=main.points.filter(p=>p.area===area);
    variants.push({...main,area,id:base+":zone:"+area,points,start:points[0].anchor});
  }
  function byName(key:string,name:string,...names:string[]) {
    variants.push(walk(key,name,(_,p)=>names.length ? names.includes(p.name) : p.name===name));
  }
  function focus(key:string,name:string,ids:number[]) {
    const selected=new Set(ids);
    variants.push(walk(key,name,id=>selected.has(id)));
  }
  function mission(key:string,name:string,...gates:string[]) {
    variants.push(walk(key,name,(id,p)=>mainId(id) && gates.includes(p.chapter?.gate ?? "")));
  }
  byName("oculi","火神瞳");
  byName("remarkable","奇馈宝箱");
  byName("music","旋曜玉帛");
  byName("timed","限时挑战");
  byName("spirits","幻写灵");
  if (mountain) {
    byName("cores","淤泥悬核");
    byName("rocks","冲撞岩和地热喷口","冲撞岩","地热喷口");
    byName("fuel","单位燃素");
    byName("inscriptions","镌光的遗记","镌光铭印");
    mission("court","裁决与固凝珠","court");
    mission("waterfall","逆转力向与瀑布","falls","fallsDone");
    mission("heart","终途与圣山之心","end","heart");
  } else {
    const prior=new Set(old!.all.points.map(p=>p.id));
    if ([...prior].some(id=>!seen.has(id) || !mainId(id))) throw Error("纳塔旧点位丢失");
    byName("shrines","纳塔地灵龛");
    byName("warriors","勇士的挑战");
    byName("vaults","六处部族秘藏","部族秘藏之所");
    byName("keys","钥匙和通行证","钥匙","通行证");
    byName("totems","图腾挑战");
    mission("mine","开采研究所","mine","lab","shutdown","swim");
    mission("roots","火榴树根系","pass","root","heat");
    mission("temple","遗留庙宇","balls","temple","templeDone");
    mission("river","地下河和浮土静界","river","current","sky");
    mission("soul","出魂试炼与升降台","thread","lift");
    mission("sword","烬火炽燃所与陈旧的剑","flame","sword");
    mission("flint","燧石钥匙与圣龙之心","flint","down");
    mission("volcano","天火之冠","crown","leap");
    mission("experiment","流火的实验地","experiment","deep","vent");
    mission("pear","刺梨岩分层","pear","pearDone");
    mission("cloth","西洞与夜神之国","cloth");
    focus("mural","裂石与幻写画之地",[...stones,71984,71981,71982,71983,72850,72404]);
    focus("jade","残夜的碎玉与试炼",[...jade,72143,72144,71946,72838,72839]);
    focus("fragments","铭印残片与茜卡",[72834,72832,72844,81276]);
    focus("twist","夸恩因与扭曲的延伸",[...encounters,79527]);
    focus("calves","乌鲁班巴与八只幼龙",[...calves,82681,82682,82683,82724,82726,82728]);
    focus("night","觐见夜魂之柱",nightRewards);
    focus("palette","七色颜料与雕像",[87517,87514,87313,86137,86139,86138]);
    byName("badges","悠悠徽章");
    variants.push(walk("crates","木匣和帐篷藏物箱",id=>[129,366].includes(labels.get(id) ?? 0)),
      walk("added","纳塔仅跑新增",id=>mainId(id) && !prior.has(id)));
  }
  variants.push(walk("stashes","纳塔藏物箱",id=>labels.get(id)===596));

  // Default to the post-quest terrain. Only these two rewards change;
  // a shared ID never invalidates another walk's confirmation.
  function terrain(before:readonly string[],walks=variants) {
    return walks.map(route=>{
      if (!route.points.some(p=>p.id===72094 || p.id===78349)) return route;
      const points=route.points.map(p=>{
        if ((p.id!==72094 && p.id!==78349) || before.includes(p.chapter!.gate!)) return p;
        const fallen=p.id===78349;
        const {x,y}=fallen ? p : pins.get(72095)!;
        const tip=fallen ? "从塌陷口下去，在漫水的古迹、原位置正下方查同一只普通箱。" : natlanTips[72095];
        const via=fallen ? [...p.script!.via!,natlanDoor(73168,positions,[p.id])] : p.script!.via;
        return {...p,x,y,tip,chapter:{...p.chapter!,note:fallen ? "已塌陷 · 从横裂入漫水的古迹，不在上层。" : p.chapter!.note},
          script:{...p.script!,tip,via,entrance:p.script!.entrance+(fallen ? "/73168" : "/raised")}};
      });
      return {...route,points};
    });
  }
  const plan:Plan=old ?? {id:base,nation,kind:"guided",mapId,all:main,sections:[],anchors:[],label:"远古圣山攻略跟跑"};
  const collection=walk("collect",nation+" · 全收集",()=>true);
  // The three relic rewards require the companion from the other map.
  // Finish the resort first, then return here from the mountain.
  if (!mountain) {
    const relic=collection.points.filter(p=>p.chapter?.gate==="relic");
    collection.points=[...collection.points.filter(p=>p.chapter?.gate!=="relic"),...relic];
  }
  return {...plan,collection:mountain ? collection : terrain([],[collection])[0],
    terrainCollection:mountain ? undefined : (state)=>terrain(state,[collection])[0],
    variants:mountain ? variants : terrain([]),anchors:[...anchors.values()],
    entrances:natlanEntrances(anchors,positions),terrain:mountain ? undefined : terrain,
    references:new Map(Array.from(refs,([i,pos])=>[i+offset,pos]))};
}
