import type { FieldSource } from "./fieldWalk";
import type { Via } from "./checkpoints";
import type { Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import { samePathStashes, SUMERU } from "./smartRoute";
import { sumeruEntrances } from "./sumeruEntrances";
import { passages, sumeruStages, waypoints, zones } from "./sumeruStages";
import { obelisks, stoneTypes, sumeruTips } from "./sumeruTips";
import { isSumeruCheck, chessPrizes, companions, latePictures, mechanisms, mora, pictures, room, shorterTransfer, slates } from "./sumeruLinks";
import extra from "./sumeruExtras.json";

const cards=new Map([...pictures,0,0,...latePictures].map((id,i)=>[id,i+1]));
const lower=new Set([29040,41853,41934,42060,42173,42174,42175,36992,37113,29297,32516,32517,32518,33510]);

function advice(pin:Target) {
  const {id,name}=pin;
  if (obelisks[id]) {
    const types=obelisks[id].split(" ");
    const list=Array.from(new Set(types),type=>{
      const count=types.filter(t=>t===type).length;
      return count>1 ? type+"×"+count : type;
    });
    return "复原需"+list.join("、")+"。在尖碑选「标记」查看缺石。";
  }
  if (stoneTypes[id]) return "「"+stoneTypes[id]+"」"+sumeruTips[id];
  if (slates.includes(id)) return "神秘石板 "+(slates.indexOf(id)+1)+"。"+(id===41944 ?
    "神龛内部墙角直接开精致箱。" : "鹰猎后镇灵补满，用元素视野找墙上痕迹，穿过幻墙开箱。");
  if (mora.includes(id)) return "一摩拉箱。"+sumeruTips[id]+"挖齐九处得藏宝图。";
  if (cards.has(id)) return "剪贴簿第"+cards.get(id)+"幅。"+sumeruTips[id];
  if (room.includes(id)) return "宝箱房 "+(room.indexOf(id)+1)+"/15。"+sumeruTips[id];
  if (name==="须弥地灵龛") return (sumeruTips[id] ?? "")+"用须弥地灵龛之钥开门，拿完箱子再确认。";
  if (name==="野外的苗圃") return "发光格起步，每格走一次。侧栏选形状看走法，终点取种子开箱。";
  const tip=sumeruTips[id];
  if (!tip) throw Error("缺少须弥点位提示 "+id);
  return tip;
}

// Reserve the original numbers of the groups moved since 0.10.0.
// Unmoved pins fill the gaps in order, including stash-only projections.
const originalNumbers=new Map<number,number>([
  [42031,114],[48152,73],[46883,1],[41934,69],
  [29008,12],[29009,11],
  [43417,14],[43418,15],[43419,16],[77774,17],[48072,54],[48073,55],[48074,56],
  [36773,179],[37096,44],[36205,101],[37095,60],[36886,95],[36927,62],[41252,64],[37097,46],
  [29088,1],[33506,2],[33509,3],[33507,4],[33508,5],[33505,6],
  [68361,11],[36837,68],[42027,105],[42041,119],[42017,121],[42019,118],[42039,97],[42035,102],[42021,116],
  [36883,90],[36880,91],[36879,92],[36881,93],[36925,61],[36929,60],
  [37087,42],[42229,13],[47096,68],[46968,32],[46897,11],
  [68420,75],[68421,76],[69115,77],[68418,78],[68423,79],[68414,24],[68413,25],
  [33389,23],[38790,256],[38763,257],[38764,258],[38789,319],
]);

// IDs and ordinals belong to the full itinerary, including in short walks.
// Each projection rebuilds its first approach even when the original lead
// target was filtered out. Never make a passage, quest or elevator a reward.
export function addSumeruWalks(plan:Plan,source:FieldSource):Plan {
  if (plan.id!==SUMERU || plan.mapId!==extra.mapId || source.mapId!==extra.mapId) throw Error("须弥地图不符");
  const pins=new Map(source.all.points.map(p=>[p.id,p]));
  const labels:Record<number,string>={...extra.labels,395:"兰那罗游戏",424:"帮助兰那罗",466:"棋子激活器件",472:"碑铭残片"};
  const stash=new Set<number>();
  for (const [id,x,y,label,layer] of extra.points) {
    if (pins.has(id) || !labels[label]) throw Error("须弥补充标记异常 "+id);
    pins.set(id,{id,x,y,layer,name:labels[label],area:"须弥",category:"extra",tip:""});
    if (label===129 || label===359) stash.add(id);
  }
  const refs=new Map(extra.references.map(([id,x,y,label])=>[id,{id,x,y,label}]));
  const floors=new Map<number,string>();
  for (const [, ,title,,ids] of extra.floors as [number,number,string,number[],number[]][]) {
    for (const id of ids) floors.set(id,title);
  }
  const anchors=new Map(source.anchors.map(a=>[a.id,a]));
  const reserved=new Map<string,Set<number>>();
  for (const [id,n] of originalNumbers) {
    const name=pins.get(id)?.name;
    if (!name || reserved.get(name)?.has(n)) throw Error("须弥原编号异常 "+id);
    const set=reserved.get(name) ?? new Set<number>();
    set.add(n);
    reserved.set(name,set);
  }
  const counts=new Map<string,number>();
  function number(pin:Target) {
    const fixed=originalNumbers.get(pin.id);
    if (fixed) return fixed;
    let n=(counts.get(pin.name) ?? 0)+1;
    while (reserved.get(pin.name)?.has(n)) n++;
    counts.set(pin.name,n);
    return n;
  }
  const stages=sumeruStages.map(([z,path,title,ids,gate,note],order)=>{
    const [warp,...entries]=path;
    const base=anchors.get(warp);
    if (!base || !zones[z]) throw Error("须弥起点无效 "+title);
    const place=waypoints[warp];
    const anchor=place ? {...base,place,name:place+(base.layer ? "地下" : "")+"锚点"} : base;
    const stops=ids.map(id=>{
      const pin=pins.get(id);
      if (!pin) throw Error("须弥目标重复或缺失 "+id);
      pins.delete(id);
      const target={...pin,area:zones[z],layer:lower.has(id) ? 1 : pin.layer};
      const floor=floors.get(id) ?? (id===46435 ? floors.get(46866) : id===46437 ? floors.get(46867) : undefined);
      const ordinal=number(pin);
      const no=pin.name.replace("的宝箱","箱")+" "+ordinal;
      const tip=advice(target);
      const relatedId=mechanisms.get(id) ?? companions.get(id);
      const field=isSumeruCheck(id) ? "check" as const : "collect" as const;
      return {target,no,floor,script:{no,tip,manual:true,field,relatedId,entrance:path.join("/")}};
    });
    const pathSteps=entries.map(id=>{
      const ref=refs.get(id);
      if (!ref || !passages[id]) throw Error("缺少须弥入口 "+id);
      return ref;
    });
    return {anchor,order,title,gate,note,sectionId:SUMERU+":field:"+ids[0],pathSteps,stops};
  });
  if (pins.size) throw Error("须弥分段遗漏 "+pins.size);

  function walk(suffix:string,area:string,include:(target:Target)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    for (const {anchor,order,title,note,gate,sectionId,pathSteps,stops} of stages) {
      const group=stops.filter(s=>include(s.target));
      if (!group.length) continue;
      const via:Via[]=[{x:anchor.x,y:anchor.y,mode:"teleport",name:anchor.name,
        tip:order===0 ? "从层岩巨渊西侧隧道进须弥，点亮化城郭七天神像。" :
          "从"+anchor.name+"出发。"+(note ? "未解锁先看分段提示。" : "")}];
      const neededFor=group.map(s=>s.target.id);
      for (const {x,y,id,label} of pathSteps) {
        const name=id===39266 ? passages[id]+(neededFor.includes(39277) ? " · 上楼" : " · 左侧下行") : passages[id];
        const action=label===52 ? "到"+name+"。已推进可直接继续。" :
          label===410 ? "先到"+name+"，核对洞口。" : "走"+name+"，留意楼层切换。";
        const tip=note ? name+"。"+note : action;
        // The public doorway has not moved. Preserve in-progress visits saved with its old name.
        via.push({x,y,name,mode:"walk",manual:true,neededFor,tip,checkpointName:id===39266 ? "莱勒洞" : undefined});
      }
      let section=sectionId;
      group.forEach(({target,floor,script},i)=>{
        const split=i>0 && !pathSteps.length && shorterTransfer(group[i-1].target,target,anchor);
        if (split) section=sectionId+":"+target.id;
        const level=floor && !title.includes(floor) ? "所在层 · "+floor+"。" : "";
        points.push({...target,anchor,tip:script.tip,sectionId:section,
          chapter:{name:title,order,gate:target.id===43579 || target.id===43580 ? "gurabad" : gate || undefined,note:level+note || undefined},
          script:{...script,via:!i || split ? via : []}});
      });
    }
    if (!points.length) throw Error("空须弥路线 "+area);
    return {id:SUMERU+":"+suffix,area,start:points[0].anchor,points,kind:"攻略跟跑",mapId:extra.mapId};
  }
  const main=walk("complete","须弥四区连跑",p=>!stash.has(p.id));
  const regions=zones.map(area=>{
    const points=main.points.filter(p=>p.area===area);
    return {...main,id:SUMERU+":zone:"+area,area,points,start:points[0].anchor};
  });
  const previous=new Set(plan.all.points.map(p=>p.id));
  const special=(key:string,area:string,...names:string[])=>walk(key,area,p=>names.includes(p.name));
  const variants=[main,...regions,
    special("oculi","草神瞳","草神瞳"),
    special("shrines","须弥地灵龛","须弥地灵龛"),
    special("music","旋曜玉帛","旋曜玉帛"),
    special("remarkable","奇馈宝箱","奇馈宝箱"),
    special("aranara","兰那罗","兰那罗游戏","帮助兰那罗"),
    walk("pictures","剪贴簿与宝箱房",p=>cards.has(p.id) || room.includes(p.id)),
    special("locks","石柱封印与湖底","石柱的封印"),
    special("nursery","野外的苗圃","野外的苗圃"),
    special("withering","死域","死域"),
    special("stones","圣章石与元能尖碑","圣章石","元能尖碑"),
    walk("chess","棋子、器件与奖励",p=>p.name==="棋盘棋子" || chessPrizes.has(p.id) || [...chessPrizes.values()].includes(p.id)),
    walk("slates","石板与两间密室",p=>slates.includes(p.id) || p.id===42043 || p.id===42044),
    special("plumes","净光翎","净光翎"),
    special("trees","忧昙花与灵谷木","忧昙花","灵谷木"),
    special("inscriptions","碑铭残片","碑铭残片"),
    special("rocks","石堆藏物箱","石堆藏物箱"),
    special("crates","木匣藏物箱","木匣藏物箱"),
    walk("added","须弥仅跑新增",p=>!stash.has(p.id) && !previous.has(p.id))];
  const entrances=sumeruEntrances(source.anchors,extra.references,waypoints);
  // Put the rock pile by the thing that identifies it, before leaving
  // its cave, pillar, tree or puzzle. Keep the original stash-only order.
  const collection=samePathStashes(walk("collect","须弥 · 全收集",()=>true),{
    30585:28839,30562:32035,30564:28830,30563:29181,30591:29073,
    32857:32846,32858:32844,30578:29064,30581:30582,32927:29321,
    32871:33080,32870:31124,32940:29145,32864:29033,30575:29190,30561:32030,
    32848:29206,32924:29323,30673:28910,33069:31136,32886:28911,
    30650:29311,30636:30708,30638:29151,30634:41094,33438:32910,
    30619:29290,30664:28892,32883:29042,30656:29257,33195:30695,
    30613:29242,30603:28864,32876:31176,32889:28854,
    // Search the huts, broken arch and bridge on the outward journey.
    30560:28798,30555:30682,30626:28936,30625:31154,30627:30625,30624:32889,
    32862:29109,34247:29124,68421:68361,47093:46407,
    42378:41970,43424:42197,43579:48193,43580:48199,
    38803:36961,38712:36869,38801:39534,38719:36856,38720:37028,
    38762:36850,38730:36807,38806:39445,38733:36792,38756:37038,38755:81722,
    38723:36838,38809:36835,38808:36784,38800:48073,40609:36204,38766:36202,
    38774:37083,38813:36946,43471:42194,42382:42042,42375:41880,
    43474:42131,42395:42094,42370:41844,42357:41855,42363:42242,43575:42244,
    43481:43368,42392:42241,43460:42209,46638:46409,47107:47008,
    46612:46827,46649:46546,47132:46922,46636:47037,47573:46839,46637:46437,
    47128:46438,47129:46567,46645:47091,46648:47003,
  });
  return {...plan,variants,collection,entrances,references:refs};
}
