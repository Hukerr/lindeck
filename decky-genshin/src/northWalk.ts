import type { Via } from "./checkpoints";
import type { FieldSource } from "./fieldWalk";
import type { Anchor, Category, Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import type { NorthBook } from "./northTypes";
import extra from "./northExtras.json";

const stashes=new Set([129,329,359,366,596,723,819,838]);
const short:Record<string,string>={"挪德卡莱藏物箱":"藏物箱","霜月藏物箱":"月面藏物","至冬藏物箱":"藏物箱",
  "月灵盈藏之地":"盈藏","「碑铭」的碎片":"碑铭","「阳矩蕊」和「阴矩萼」":"阳矩蕊与阴矩萼",
  "印有海螺纹样的物品":"海螺纹","漂浮的风史莱姆":"风史莱姆","流溢的深渊之力":"深渊之力"};
const quantity:Record<number,number>={88356:1,88396:2,88492:12,88493:12};

export function northPlan(book:NorthBook,source?:FieldSource,old?:Plan):Plan {
  const nation=book.name,base="guide:"+nation;
  const data=extra[nation],mapId=data.mapId;
  const offset=mapId===2 ? 0 : mapId*10_000_000;
  if (offset ? source || old : !old || !source || source.mapId!==mapId || old.id!==base || old.mapId!==mapId)
    throw Error("北方地图来源不符 "+base);
  const anchors=new Map<number,Anchor>(),pins=new Map<number,Target>();
  const moved=new Map(data.moved.map(([i,x,y])=>[i,{x,y}]));
  const levels=new Map<number,[number,string]>();
  for (const [,floor,name,,members] of data.floors as [number,number,string,number[],number[]][])
    for (const i of members) levels.set(i,[floor,name]);
  function layer(i:number,raw:number) {
    const floor=levels.get(i)?.[0];
    if (mapId===37 && (floor===289 && i!==96564 ||
        [96670,96673,96674,96675,96677,96686,96690,96691,96692,96733,96736].includes(i))) return 4;
    if (mapId===40 && (floor===301 || floor===303)) return 4;
    if (mapId===2 && (floor===342 || floor===344 || i===100833 || i===100845)) return 4;
    return raw;
  }
  function waypoint(a:Anchor) {
    const i=a.id-offset,place=book.warps[i];
    if (!place || anchors.has(i)) throw Error("未识别的锚点 "+i);
    const name=place+(a.kind==="statue" ? "七天神像" : "锚点");
    anchors.set(i,{...a,...moved.get(i),layer:layer(i,a.layer),name,place,tip:nation+" · "+name});
  }
  for (const a of source?.anchors ?? []) waypoint(a);
  for (const p of source?.all.points ?? []) pins.set(p.id,p);
  const labels=new Map(data.labels.map(([k,category,name])=>[Number(k),{name:String(name),category:String(category)}]));
  for (const [i,x,y,tag,raw] of data.points) {
    const entry=labels.get(tag);
    if (!entry || pins.has(i)) throw Error("未识别的标记 "+i);
    const {name,category}=entry;
    const p={id:i+offset,x,y,name,area:nation,tip:"",layer:raw};
    if (category==="waypoint" || category==="statue") waypoint({...p,kind:category,place:name});
    else pins.set(i,{...p,category:category as Category});
  }
  const refs=new Map(data.references.map(([id,x,y])=>[id,{x,y}]));
  function warp(anchor:Anchor):Via {
    const {name,x,y}=anchor;
    return {x,y,name,mode:"teleport",tip:"从"+name+"出发。"};
  }
  function door(i:number,neededFor?:number[]):Via {
    const pos=refs.get(i) ?? pins.get(i) ?? anchors.get(i);
    if (!pos || !book.doors[i]) throw Error("入口不在本图 "+i);
    const [name,tip,portal]=book.doors[i];
    return {x:pos.x,y:pos.y,name,tip,manual:true,mode:portal ? "portal" : "walk",
      portalCue:portal ? name : undefined,requireCrossing:portal,neededFor};
  }
  const entrances=new Map<number,Via[]>();
  for (const [key,[[start,...path],tip]] of Object.entries(book.entries)) {
    const origin=anchors.get(start),dest=anchors.get(+key);
    if (!origin || !dest) throw Error("首次到达的锚点不符 "+key);
    const {x,y,name}=dest;
    const portal=[96368,96369,96374,96379,96381,96382,96383,99286,99296,99300,99308,100684,106190,106200,106213].includes(+key);
    entrances.set(dest.id,[warp(origin),...path.map(i=>door(i)),
      {x,y,name,tip,mode:portal ? "portal" : "walk",portalCue:portal ? name : undefined,requireCrossing:portal,manual:true}]);
  }

  const joined=new Map(book.joins.map(([a,b])=>[b,a+offset]));
  const checks=new Set(book.checks),seen=new Set<number>(),count=new Map<string,number>();
  const rows=book.stages.map(([[w,...steps],title,ids,gate,note],order)=>{
    const anchor=anchors.get(w);
    if (!anchor || !ids.length || (gate && !book.gates[gate])) throw Error("分段不符 "+title);
    const sectionId=base+":field:"+ids[0];
    const story=gate==="story1" || gate==="story6";
    const stops=ids.map(i=>{
      const pin=pins.get(i),row=book.pins[i];
      if (!pin || !row?.[2] || seen.has(i)) throw Error("重复或缺少目标 "+i);
      const [z,tag,tip]=row,area=book.zones[z],raw=book.needs[i];
      if (!area || raw && raw[1].some(j=>!seen.has(j))) throw Error("区域或前置顺序不符 "+i);
      const need=raw ? {name:raw[0],ids:raw[1].map(j=>j+offset),count:quantity[i] ?? raw[1].length} : undefined;
      seen.add(i);
      const level=levels.get(i)?.[1];
      const where=level && !title.includes(level) ? "所在层 · "+level+"。" : "";
      const label=short[pin.name] ?? pin.name.replace("的宝箱","箱");
      const index=(count.get(label) ?? 0)+1;
      count.set(label,index);
      const no=story ? "剧情核对 "+(ids.indexOf(i)+1) : label+" "+index;
      const p:PlannedPoint={...pin,area,layer:layer(i,pin.layer),anchor,tip,sectionId,
        chapter:{name:title,order,note:where+note,gate:gate || undefined},
        north:{tag,gate:book.gates[gate],need,join:joined.get(i),story},
        script:{no,tip,via:[],manual:true,field:checks.has(i) ? "check" : "collect",entrance:[w,...steps].join("/")}};
      return p;
    });
    return {anchor,steps,stops,story};
  });
  if (seen.size!==pins.size || seen.size!==Object.keys(book.pins).length) throw Error(nation+" 点位覆盖不符");
  type Match=(p:PlannedPoint)=>boolean;
  const major:Match=p=>!!p.north!.story || !stashes.has(p.north!.tag);
  function walk(suffix:string,area:string,select:Match):PlannedRoute {
    const points:PlannedPoint[]=[];
    for (const {anchor,steps,stops,story} of rows) {
      const [first,...tail]=stops.filter(select);
      if (!first) continue;
      const owners=[first.id,...tail.map(p=>p.id)];
      // Story instances have no navigable overworld coordinate. The anchor
      // is only an atlas reference, never a step in the playable walk.
      const via=story ? [] : [warp(anchor),...steps.map(i=>door(i,owners))];
      const transfer=book.transfers?.[stops[0].id-offset];
      if (transfer) {
        const [ref,name,tip]=transfer,landmark=stops.find(p=>p.id===ref+offset);
        if (!landmark || story) throw Error("换层位置不在本段 "+name);
        via.push({x:landmark.x,y:landmark.y,name,tip,mode:"portal",portalCue:name,
          requireCrossing:true,manual:true,neededFor:owners});
      }
      points.push({...first,script:{...first.script!,via}},...tail);
    }
    if (!points.length) throw Error(nation+" 空路线 "+area);
    return {id:base+(suffix ? ":"+suffix : ""),mapId,points,start:points[0].anchor,area,kind:"攻略跟跑"};
  }
  const main=walk(old ? "complete" : "",nation+"连跑",major);
  const collection=walk("collect",nation+" · 全收集",()=>true);
  const variants=old ? [main] : [];
  for (const area of new Set(rows.flatMap(r=>r.stops.map(p=>p.area))))
    if (Object.keys(book.zones).length>1) variants.push(walk("zone:"+area,area,p=>p.area===area));
  const group=(key:string,title:string,match:Match)=>variants.push(walk(key,title,match));
  const by=(key:string,title:string,...tags:number[])=>group(key,title,p=>tags.includes(p.north!.tag));
  const mission=(key:string,title:string,...keys:string[])=>group(key,title,p=>keys.includes(p.chapter!.gate ?? ""));
  by("music","旋曜玉帛",356);
  by("timed","限时挑战",64);
  group("stashes","藏物箱与石堆",p=>!major(p));
  if (nation==="挪德卡莱" || nation==="霜月") {
    by("oculi","月神瞳",694);
    by("shrines",offset ? "月灵龛" : "边域地灵龛",703,806);
    by("vaults","月灵盈藏之地",724);
    by("beads","古月源珠",682);
    if (offset) {
      by("ancient","古月力机关",798);
      by("terminals","终端与远古之花",825,828);
      mission("transport","换行站与质料库","transit","station4");
      mission("engine","发生站与动力引擎","labsea");
      mission("dragon","四处龙蛇与秘源龙像","terminal");
      mission("dark","月之暗面","shipyard");
    } else {
      by("remarkable","奇馈宝箱",269);
      by("inscriptions","碑铭与海螺纹",727,734);
      by("parts","识别卡与蛋卷螺栓",729,732);
      by("power","月矩力与组合模块",711,713,717);
      by("mirrors","显像与盈月之镜",714,716);
      by("sigurd","汐印石与西格德",715,735);
      group("fruit","星星果与章鱼中士",p=>p.north!.tag===730 || [88492,88493].includes(p.id));
      group("bounty","悬赏与旗舰酒馆",p=>p.north!.tag===733 || [88356,88396,88442].includes(p.id));
      group("raven","识者之证与铁钱",p=>p.north!.tag===731 || p.chapter!.gate==="raven");
      group("story","剧情限定核对",p=>p.north!.story);
      mission("shelter","废弃避难所","shelter");
      mission("station","杜南纳深坑与前进站","forerunner");
      mission("sea","绝海与石树","wave");
    }
  }
  if (nation==="空之神殿") {
    by("memory","技忆团块",791);
    by("remarkable","奇馈宝箱",269);
    mission("hall","前后厅与立方机关","start","hub");
    mission("library","图书馆与折页","classic","leave");
    mission("sand","沙上楼阁与倒影","sand","reflection","sandExit");
    mission("paint","书院与潜龙飞凤","life","after");
    mission("trial","中枢与最后的审判","hell","trial","offer","vault");
  }
  if (nation==="至冬") {
    by("oculi","冰神瞳",833);
    by("shrines","至冬地灵龛",835);
    by("vaults","影域遗物宝库",839);
    by("blueprints","造物图纸与臻冰机关",890,836);
    by("wings","影生翼滴与孔洞",834,842);
    by("remarkable","奇馈宝箱",269);
    by("seelies","指引仙灵",18);
    by("light","聚光台座与灯晶",885,879,880);
    mission("villa","山中之馆与五幅挂画","icehouse","canvas","attic","afterhouse");
    mission("town","受翼遮蔽的小镇","halls","prayer","locks");
    mission("white","白冕宫与高塔","winter","tomb");
    mission("mine","矿工救援与矿底阴影","mine","save","shadow","aftermine");
    mission("grotto","晶树溶洞与六处文字","lamp","river","words");
    mission("valley","慈皑圣原与影中塔谷","spires","valley","berry","past");
    mission("palace","旧城与冰映之镜宫","township","wall","tower","scales","mirror","afterglass");
  }
  const byId=new Map(main.points.map(p=>[p.id,p]));
  if (old) {
    const prior=new Set(old.all.points.map(p=>p.id));
    if ([...prior].some(id=>!byId.has(id))) throw Error("旧路线有遗漏 "+nation);
    group("added",nation+"仅跑新增",p=>major(p) && !prior.has(p.id));
  }
  // Original video slots have saved cursors. A corrected counter window
  // must never move a confirmed ID to a nearby chest or change its warp.
  function video(route:PlannedRoute):PlannedRoute {
    return {...route,points:route.points.map(p=>{
      const chapter=p.chapter,original=p.script,field=byId.get(p.id);
      if (!chapter?.counter || !original || !field) return p;
      const [low,high]=chapter.counter;
      const check=field.script?.field==="check";
      const physical=field.name.replace("的宝箱","箱");
      const no=physical+" · 旧"+original.no.replace(/^箱 /,"");
      const note=field.name==="旋曜玉帛" ? "此处只记玉帛，原片开箱计数仅供回看。" :
        p.id===107131 ? "此处记析晶植被。找三座龛请选「专项补收 → 全境收集 → 至冬地灵龛」。" :
        check ? "此处只核对交互，原片计数不代表另有宝箱。" :
        "时间段对应原片计数，按地图上的"+field.name+"确认。";
      const mismatch=original.t==null || original.t<low || original.t>high;
      const script={...original,no,checkpointNo:original.no,tip:field.tip,t:low,
        manual:original.manual || mismatch || check || field.category==="extra",
        field:check ? "check" as const : undefined};
      return {...p,tip:field.tip,chapter:{...chapter,note},script};
    })};
  }
  const plan:Plan=old ? {...old,all:video(old.all),sections:old.sections.map(video)}
    : {id:base,nation,mapId,kind:"guided",label:nation+"攻略跟跑",all:main,sections:[],anchors:[]};
  return {...plan,variants,collection,anchors:[...anchors.values()],entrances,
    references:new Map(Array.from(refs,([id,pos])=>[id+offset,pos]))};
}
