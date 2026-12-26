import type { Anchor, Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import type { FieldSource } from "./fieldWalk";
import type { Via } from "./checkpoints";
import { guideTeleport } from "./courses";
import { MONDSTADT } from "./smartRoute";
import { mondStages, zones, type MondStage } from "./mondStages";
import { mondTips } from "./mondTips";
import { domains, mondDoor, mondEntrances, waypoints } from "./mondEntrances";
import { cape, cases, domainByHead, fangs, garden, isMondCheck, moths, sealCandidates, shards, summit, swordBeforeChest, swords, tablets } from "./mondLinks";
import extra from "./mondstadtExtras.json";

// The four nursery spirits have two public icons each. Keep the actual
// spirit IDs in every field walk. Neither the atlas nor the old video is edited.
const copies=new Set([96886,96887,96888,96889]);
const cave=new Set([71008,71000,71002,71003,71004,71012,71015,71009]);
const specialNames:Record<number,string>={
  7373:"祭司之匣",7376:"记事者之匣",7380:"公主之匣",82134:"火方碑",84784:"雷方碑",84728:"冰方碑",
  7592:"雪狐投喂奖励",95692:"挡风木箱",96055:"大锅仙灵",96056:"木笼仙灵",96057:"土中仙灵",
  96058:"三灵排水",85813:"五碑冰阵",7080:"星荧洞底挑战",7445:"露台四机关",
};
const newNames:Record<string,string>={"8个石碑":"古老石碑","奇异的「牙齿」":"奇异的牙齿","被束缚的宝箱":"覆冰箱"};
const shrineZones:Record<number,number>={330:1,331:1,324:0,323:0,325:0,326:2,327:2,332:2,328:2,329:3};
type Row={zone:number;door:Via[];list:PlannedPoint[];warp:Via};
// Filtered walks can lose the ridge, puzzle or camp that made an old
// instruction meaningful. The anchors here are intentional surface starts.
// Keep the original numbering, source coordinates and continuous walk intact.
const starts:Record<string,Record<number,[number,string]>>={
  oculi:{
    839:[18,"向西北看坡下大树，从高处滑过左侧，树后半空可借风种子起飞。"],
    74:[21,"往西北到丘丘人营地内侧，打碎石墙取神瞳。"],
    162:[22,"西南上坡，在山尖草丛里取神瞳，再去北面大崖口。"],
    70:[18,"往南进营地，查西南侧的大屋内。"],
    858:[7186,"向西北到圆盘。供奉蒙德神像到二级，乘风场垂直升空。"],
    117:[7,"从锚点朝东进千风神殿，抬头看拱门最高处，从侧面爬上去。"],
    88:[7201,"往东贴山壁，打碎巨石取神瞳。没看到碎石先走近。"],
    112:[3,"往东北到崖边，从高处滑向独立石柱顶。"],
    84:[10009,"向东北走到标记东边的坡上，用风点碑，拾风种子起飞穿圈。"],
    83:[19,"往西南到酒庄，从侧面廊架爬上主楼屋顶。"],
    64:[23,"向东南找大石柱，绕背面点风碑，乘风升顶。"],
    77:[23,"往西北登高崖，从上方滑入空心柱的开口，再往下降。"],
  },
  spirits:{
    468:[18,"从北侧崖边往东南飞向柱顶。碰到第一只后，先去找另两只。"],
    7575:[18,"跟着仙灵继续向西南走，下坡到石座旁开箱。"],
    6299:[14,"沿溪往西南送回仙灵，在中层平台石座旁开箱。"],
    1306:[15,"从石拱往东跟住仙灵，在树旁等它归座再开箱。"],
    1055:[7157,"跟着仙灵往东南回到草坡石座，等它归座。"],
    6296:[7157,"跟到石座后穿过风圈，落到金色光点所在的石柱上拿箱。"],
    868:[7201,"碎石后找到仙灵，再向南跟回座旁。"],
    986:[7,"柱上接到后往西北，沿途接力跟随，归座再开箱。"],
    10627:[116,"跟它往西到冰史莱姆中间，触碰后再接北面和西南湖岸的两只。"],
    765:[24,"沿墙跟紧仙灵。小心别掉下去，送到西南侧石座。"],
    714:[23,"跟到北面石座，等它归位。"],
  },
  timed:{
    1970:[7201,"开挑战后向西南穿风圈，60秒内到水池中央开箱。"],
    1976:[21,"回满体力开挑战，向北穿风圈，20秒内开箱。"],
    1971:[14,"向东北找挂灯石柱下的圆盘。60秒两波，先破火盾，再处理冰盾和水盾。"],
    1978:[28,"往东南开剑形挑战，30秒清三只水史莱姆。"],
    6984:[6540,"沿北岸往东偏北找挑战，30秒内用弓一次引爆三桶。"],
  },
  warm:{6926:[6540,"向东沿河找松树下的暖仙灵，碰到后跟着它往西。"]},
  swords:{84784:[18,"从北侧往南到营地水池，清怪后用丽莎点亮雷碑。"]},
  added:{84784:[18,"向南到湖的南侧营地，清怪后用丽莎点池中雷碑。"]},
};
const alternateTips:Record<string,Record<number,string>>={
  oculi:{
    71:"往西去断桥南侧，先爬到桥边高崖，再滑到断桥上方。",
    93:"从锚点向东到湖边高崖，先绕到神瞳东南高处，再向西北飞。",
    91:"往东南到湖心交叉树干。被风障挡住就先去北营点冰碑，再爬上交叉处。",
    95:"锚点东南爬上大树。树杈处歇脚，再绕背面登高，往西飞。",
    99:"向北找空中的神瞳。在正下方拾风种子，用风主战技升空。",
    114:"从大树往西南过河。捡神瞳下的风种子，放风元素战技。",
    86:"向西北到崖边，沿石壁裂纹爬高后开翼取瞳。",
    66:"从庙宇往东南找两棵树，沿坡边跳下，取树后的神瞳。",
    133:"往东北到望风角北崖。回满体力，向西北贴山体飞入岩壁凹槽。",
    89:"向西到平台边，贴西北岩壁缓慢滑降。",
    134:"往西北到高空神瞳下。找蒲公英旁的风种子，开风场再向东南飞。",
    131:"从屋顶向西看高坡。在草丛后捡风种子，用风主战技升空。",
    85:"沿湖岸往东北找水面神瞳，从岸边风车所在的高坡滑过去。",
    128:"往东南找枯树。爬到顶回满体力，再跳向上空的神瞳。",
    62:"沿营地向西，找大型风史莱姆。到它正下方跳起取瞳。",
    63:"向西南绕到山崖上方，先看崖下小平台。开元素视野查平台草丛。",
    121:"往东进树林，抬头找树干分叉处。",
    160:"锚点往南找悬崖下的大树，从高处滑进树冠中间再缓降。",
    78:"往西北到崖壁，打碎缺口处的岩石，进里面取瞳。",
    80:"折向东南回山间风场，升到最高处，留体力接着飞湖心岛。",
    164:"从断桥向西北到崖口，往下看，开翼取空中的神瞳。",
    76:"往西南到圆盘下，从东南面完整的柱子爬上去。留体力飞向神瞳。",
    75:"沿废墟西侧向南，借山壁登上倒墙，从高处滑向空中的神瞳。",
    165:"折向东北查断墙间的缺口，往山崖下方的角落看。",
    1743:"去锚点西南、仙灵旁的风碑。用风点亮，借风场穿圈取瞳。",
    124:"往西南找歪脖树，从断墙高处滑到树上。",
    81:"往东南走到高崖，低头看下层石柱，从上方滑过去。",
    122:"离开亭子往西北，爬上神瞳西南侧石柱，从柱顶飞向空中。",
  },
  music:{
    26364:"站上灯后朝北飞到右边较矮的红屋顶，找发光的唱片。",
    26367:"从城门沿街往北，在酒馆外桌椅旁找木桶。",
    26365:"从骑士团楼顶向西北，去城墙柱顶找唱片。",
    26368:"从神像往西南到葡萄棚，在木桶上找唱片。",
    26385:"从葡萄棚往西北找木车，跳进车里取唱片。",
    26386:"从木车往东北绕到酒庄北侧，在木桶上取唱片。",
  },
  spirits:{
    436:"从第三根石柱往西南回湖心，三只都归座后开箱。",
    688:"向北到山坡上碰第一只仙灵，再去北崖找第二只。",
    885:"跟着树边仙灵走，等归座再开箱。",
    723:"往北爬回海岬崖顶，查树丛里等候的仙灵，跟到座旁。",
    6300:"从棚顶接回等待的仙灵，跟到屋顶石座，落下领奖。",
    6305:"从烟囱绕到屋后，跟到西侧土路再送回座。",
    604:"在石门上碰到仙灵后跟紧它，等归座再开箱。",
    1023:"沿断桥往西跟到石座，查归位宝箱。",
    20311:"跟到石柱，从高处穿过水面风圈，上岸送回。",
  },
  swords:{
    82134:"从鹰之门往西到剑冢东南营地。清怪后用安柏点土坡上的火碑。",
    641:"往东北走到剑冢北营的擂台，挑战清敌后先取北侧箱。",
    84728:"从箱子往南回擂台中央，用凯亚点冰碑，确认湖心外层风障消散。",
    429:"往东南到湖心树干，核对三层封印。全解后开剑冢华丽箱。",
  },
  timed:{
    1966:"开挑战后向东北穿风圈，30秒内到终点开箱。",
    1967:"往东北开挑战，击碎挡路物，60秒内爬上塔顶开箱。",
    1968:"向西到高坡，带弓手，30秒内击破四个风史莱姆。",
    1972:"回满体力再开挑战，沿山路向东南跑，30秒内到终点开箱。",
    1973:"开挑战后乘风场，朝东北连穿风圈，30秒内开箱。",
    1974:"带安柏，30秒内向南沿路点燃七个火盆。",
    1975:"往东北游到小岛，等体力回满。60秒内清掉四只冰史莱姆。",
    1977:"往东北去断墙下层，别上高台。30秒内击败一大两小三只火史莱姆。",
    1979:"向西南到突出断墙，30秒内击败两只草史莱姆和一只大火史莱姆。留意出现的风场。",
    1980:"往北到远坡，开剑形挑战，20秒内清掉一大两小三只火史莱姆。",
    1981:"启动后乘风向东南飞，50秒内到终点开箱。",
    1982:"往西北到高坡，开挑战后抬头看，50秒内射掉三只风史莱姆。",
    1969:"从池塘向西开挑战，20秒内引爆四个炸药桶。",96014:"用风点亮四碑。180秒穿过25个风环，一次挑战后分别查三箱。"},
  agates:{6806:"沿海岸向西南到礁石重机平台。首次击败后，查珍贵箱里的玉髓。"},
  shrines:{328:"可从奔狼领北锚点往西南绕到龛前。未开苗圃也能走到，开龛只需钥匙。"},
  warm:{7085:"用火点燃火炬，带暖仙灵穿过未点亮的遗迹之烛，这里不找仙灵座。"},
};
// After filtering, the preceding chest or side trip can be miles away.
// Replace only the first interaction text here. Its real start coordinate
// and all subsequent puzzle / escort steps still belong to the map pin.
const approachTips:Record<string,Record<number,string>>={
  music:{26364:"从骑士团楼顶向东南沿城墙找圆塔，借高度落到墙上的小灯。"},
  spirits:{
    409:"从鹰之门往西北上坡，靠近第一只仙灵。",
    436:"从第二根柱子向东北看，爬上第三根柱子，碰到仙灵后跟下去。",
    7575:"从达达乌帕谷西北锚点沿山谷南行，在南营地外的草坡找仙灵。跟着它下坡。",
    925:"从营地向东找路南的日落果树，跳下碰树下的仙灵。",
    6299:"从清泉镇南锚点沿溪往南，沿崖下降到中间平台，靠近溪边仙灵。",
    932:"从雪山北营地往北上坡，在崖边找仙灵。它在空中风神瞳西侧。",
    1306:"从锚点往东几步，到石拱门下面碰仙灵。",
    1055:"从庙宇向南下草坡，靠近蓝色仙灵。",
    6296:"从西风之鹰的庙宇向东北进树林，在树下找仙灵。",
    868:"从仲夏庭园往东南到小树边，打碎岩石放出仙灵。",
    986:"从锚点向西北到石柱，跟着柱上仙灵，沿途碰三次。",
    885:"从星落湖神像往东北，在树旁碰两次仙灵。",
    729:"往东北到海岬北坡，击碎岩石接仙灵，跟到石塔。",
    723:"从海角沿北岸往西，向内陆一侧找仙灵。",
    838:"从锚点往东，绕过帐篷，到后面的小水坑接仙灵。",
    875:"往西到果酒湖东岸，找苹果树下的仙灵。",
    6303:"从清泉镇东北锚点往东找房子，爬上屋顶，去棚顶接仙灵。",
    6300:"向西南爬坡，中途开翼落到棚顶，靠近第二只仙灵。",
    6305:"神像南侧找路灯。爬到灯西边的树上，接仙灵后跟它去烟囱。",
    10627:"转身看锚点东南几步的湖岸，碰第一只仙灵。",
    6298:"锚点向南到坡边，低头找树根旁的仙灵。",
    604:"从秘境向西北找石门。沿门柱正面爬，斜坡处绕侧面，接顶上的仙灵。",
    622:"往南到果酒湖西岸，沿崖边找第二只仙灵。",
    20311:"从双座向东走向湖面，到石柱上碰仙灵。",
    1023:"往西北到悬崖，沿崖边往下找断桥上的仙灵。",
    1653:"沿崖向东，找细树下的小灯草，接附近的仙灵。",
    765:"从塔心的高处向东北飞，保留高度，在断墙上接仙灵。",
    1572:"从石座向东南找断墙，爬到墙顶接仙灵。",
    714:"从废墟东锚点往西，在朝东的崖边找树下的仙灵。",
    6297:"向西北到石柱下，爬到顶再接仙灵。",
    1366:"从西南锚点往北，靠近断墙转角的仙灵。",
    1062:"锚点往东南找图腾柱，在后面接仙灵，跟到凸石再碰一次。",
  },
  timed:{
    1970:"从仲夏庭园往东上坡，到摘星崖找挑战台。向西南穿圈，60秒到水池开箱。",
    1974:"向西绕到水塘南侧，先换安柏，30秒内点燃7个火盆。",
    1973:"神像西北侧大路上找挑战。先升到顶，30秒往东北穿圈开箱。",
    1976:"从奔狼领北锚点往西南走，看准北面风圈，20秒内开箱。",
  },
};
const field=(id:number)=>isMondCheck(id) ? "check" as const : "collect" as const;

export function mondPlan(source:FieldSource,old:Plan):Plan {
  const mapId=extra.mapId;
  if (source.mapId!==2 || old.id!==MONDSTADT || old.mapId!==mapId || mapId!==2) throw Error("蒙德地图不符");
  const anchors=new Map(old.anchors.map(a=>[a.id,a]));
  for (const [id,a] of anchors) {
    const place=waypoints[id];
    if (place) anchors.set(id,{...a,place,name:place+(a.kind==="statue" ? "七天神像" : "锚点"),
      layer:id===6603 || id===95803 ? 1 : a.layer});
  }
  const pins=new Map<number,Target>(source.all.points.map(p=>[p.id,p]));
  const refs=new Map(extra.references.map(([id,x,y])=>[id,{x,y}]));
  const stash=new Set<number>();
  const names=new Map(extra.labels.map(row=>[Number(row[0]),String(row[1])]));
  for (const [id,x,y,label,layer] of extra.points) {
    const name=names.get(label);
    if (pins.has(id) || !name) throw Error("蒙德补充点不符 "+id);
    if (label===129 || label===359) stash.add(id);
    pins.set(id,{id,x,y,name,layer,area:"蒙德",tip:"",category:"extra"});
  }
  for (const p of old.all.points) if (!pins.has(p.id)) pins.set(p.id,p);
  for (const [key,name] of Object.entries(domains)) {
    const id=+key,position=refs.get(id);
    if (!position || anchors.has(id)) throw Error("蒙德秘境不符 "+key);
    anchors.set(id,{id,...position,name,place:name,kind:"waypoint",tip:"传送到秘境入口。",layer:0,area:"蒙德"});
  }
  const positions=new Map([...refs,...anchors,...pins]);
  const rows:Row[]=[],seen=new Set<number>(),counts=new Map<string,number>();
  const teleport=(anchor:Anchor)=>guideTeleport({mode:"teleport",x:anchor.x,y:anchor.y,name:anchor.name,tip:"从"+anchor.name+"出发。"} as Via,mapId);
  function add(zone:number,anchor:Anchor,list:PlannedPoint[],door:Via[]=[]) {
    const warp=teleport(anchor);
    const sectionId=MONDSTADT+":field:"+list[0].id;
    const entrance=[anchor.id,...door.map(d=>d.x+","+d.y)].join("/");
    for (const p of list) {
      if (seen.has(p.id) || !p.tip) throw Error("蒙德点位重复或无提示 "+p.id);
      seen.add(p.id);
      p.sectionId=sectionId;
      p.anchor=anchor;
      p.area=zones[zone];
      p.chapter={...p.chapter!,order:rows.length};
      p.script={...p.script!,field:field(p.id),manual:true,entrance};
    }
    rows.push({zone,list,door,warp});
  }
  function point(id:number,anchor:Anchor,title:string,gate:string,note:string,layer?:number):PlannedPoint {
    const pin=pins.get(id),tip=mondTips[id];
    if (!pin || !tip) throw Error("蒙德缺少提示 "+id);
    const name=specialNames[id] ?? newNames[pin.name] ?? pin.name.replace("的宝箱","箱");
    const count=(counts.get(name) ?? 0)+1;
    counts.set(name,count);
    const no=specialNames[id] ?? name+" "+count;
    return {...pin,tip,anchor,sectionId:"",layer:layer ?? pin.layer,
      chapter:{name:title,order:0,gate,note},script:{no,tip,via:[]}};
  }
  function chapter([zone,path,title,ids,gate,note]:MondStage) {
    const [warp,...doors]=path,anchor=anchors.get(warp);
    if (!anchor || !zones[zone]) throw Error("蒙德缺少起点 "+title);
    // In the mountain, the public layer is often 0 for both floors.
    // Use the surveyed access only for the named interior or terrace.
    const inside=doors.some(id=>cave.has(id)) || warp===6603 || gate==="sword" || gate==="boxDoor";
    const list=ids.map(id=>point(id,anchor,title,gate,note,id===6917 ? 4 :
      inside && id!==7620 && id!==6767 && id!==6525 ? 1 : undefined));
    add(zone,anchor,list,doors.map(id=>mondDoor(id,positions)));
  }

  // Split at actual transfers, including the second half of a video
  // page. A filtered run must start at that transfer, not the page title.
  function page(part:number,z:number) {
    const group=old.sections.find(s=>s.points[0].chapter?.part===part)!;
    let list:PlannedPoint[]=[],door:Via[]=[],anchor:Anchor;
    const flush=()=>{
      if (!list.length) return;
      const zone=part===40 ? shrineZones[list[0].id] : z;
      add(zone,anchor,list,door);
      list=[]; door=[];
    };
    for (const original of group.points) {
      const id=original.id,raw=original.script!;
      const via=(raw.via ?? []).map(v=>({...v}));
      if (via[0]?.mode==="teleport" || id===3665) {
        flush();
        const start=via[0]?.mode==="teleport" ? via.shift()! : undefined;
        const xy=start?.warpPin ?? start;
        const key=domainByHead[id] ?? (xy && old.anchors.find(a=>a.x===xy.x && a.y===xy.y)?.id);
        if (!key && id!==3665) throw Error("蒙德起点未匹配 "+id);
        anchor=anchors.get(key ?? 17)!;
      }
      if (part===15 && id===6319 || id===3665) {
        // The island crossing is shared by every remaining reward. A
        // restart on the oculus alone still needs the cliff / portal.
        door=via.splice(0).map(v=>({...v,manual:true}));
        if (id===3665) {
          door[0]={...door[0],name:"誓言岬风场",tip:"从锚点向东北找石圈。送回三只仙灵，乘风场开翼，瞄准蓝色传送门。"};
          door[1]={...door[1],portalCue:"穿过蓝门去马斯克礁"};
        }
      }
      const gate=part===40 ? "shrine" : part>=41 && part<=42 ? "border" :
        part>=34 && part<=39 ? "dragon" : part===15 ? "island" : part===2 ? "cape" :
        part===3 || part===4 ? "swords" : part===31 ? "gardenOpen" : part===1 ? "story" : undefined;
      if (swordBeforeChest[id]) {
        const marker=point(swordBeforeChest[id],anchor!,original.chapter!.name,"swords","在碑旁核对封印，营地宝箱单独确认。");
        list.push(marker);
        via.shift();
      }
      // Earlier instructions that start an escort or an elemental
      // sequence must still exist if their original chest was collected.
      if (id===2657) for (const step of via) step.neededFor=[2657,2656];
      if (id===113) via[0].neededFor=[1332];
      if (id===887) via[0].neededFor=[604];
      if (id===837) for (const step of via) step.neededFor=[3664];
      list.push({...original,chapter:{...original.chapter!,gate},
        script:{...raw,via}});
    }
    flush();
  }
  for (let z=0;z<zones.length;z++) {
    const extraRows=mondStages.filter(r=>r[0]===z);
    if (z===2) chapter(extraRows[0]);
    const pages=[[1,11],[12,24],[25,32],[33,39]][z];
    if (pages) for (let part=pages[0];part<=pages[1];part++) page(part,z);
    if (z===3) page(43,z);
    if (z===11) { page(41,z); page(42,z); }
    if (z!==2) for (const item of extraRows) chapter(item);
  }
  page(40,0);
  rows.sort((a,b)=>a.zone-b.zone);
  rows.forEach(({list},order)=>{for (const p of list) p.chapter!.order=order;});
  if (seen.size+copies.size!==pins.size || [...copies].some(i=>!pins.has(i) || seen.has(i)) ||
      old.all.points.some(p=>!seen.has(p.id))) throw Error("蒙德旧版或补充点遗漏");

  function walk(suffix:string,area:string,take:(p:PlannedPoint,z:number)=>boolean):PlannedRoute {
    const points:PlannedPoint[]=[];
    for (const {zone,warp,door,list} of rows) {
      let restart:Anchor|undefined,branch="";
      const ids=list.filter(p=>take(p,zone)).map(p=>p.id);
      if (!ids.length) continue;
      let first=true;
      const waiting:Via[]=[];
      for (const p of list) {
        const script=p.script!,own=script.via ?? [];
        if (!ids.includes(p.id)) {
          for (const step of own) if (step.neededFor?.some(id=>ids.includes(id))) waiting.push(step);
          continue;
        }
        const carried=waiting.filter(v=>v.neededFor!.includes(p.id));
        const choice=starts[suffix]?.[p.id];
        if (choice) {
          restart=anchors.get(choice[0]);
          if (!restart || door.length || carried.some(v=>v.mode!=="walk") || restart.layer) throw Error("蒙德专项入口不符 "+p.id);
          branch=p.sectionId+":"+p.id;
        }
        const via:Via[]=choice ? [teleport(restart!)] : first ? [warp,...door.map(d=>({...d,neededFor:ids}))] : [];
        for (const v of carried) waiting.splice(waiting.indexOf(v),1);
        via.push(...carried,...own.filter(v=>!v.neededFor || v.neededFor.some(id=>ids.includes(id))));
        const approach=approachTips[suffix]?.[p.id];
        if (approach) {
          const i=via.findIndex(v=>v.mode!=="teleport");
          if (i<0) throw Error("蒙德专项缺少途经动作 "+p.id);
          via[i]={...via[i],tip:approach,...(p.id===1973 ? {name:"大路上的挑战"} : {})};
          if (p.id===7575) via[i+1]={...via[i+1],tip:"顺坡向西南，跟上草丛边等候的仙灵。"};
        }
        const tip=choice?.[1] ?? alternateTips[suffix]?.[p.id] ?? p.tip;
        points.push({...p,tip,anchor:restart ?? p.anchor,sectionId:branch || p.sectionId,
          script:{...script,tip,via,entrance:restart ? String(restart.id) : script.entrance}});
        first=false;
      }
    }
    if (!points.length) throw Error("蒙德空路线 "+suffix);
    return {id:MONDSTADT+":"+suffix,area,points,start:points[0].anchor,mapId,kind:"攻略跟跑"};
  }
  const prior=new Set(old.all.points.map(p=>p.id));
  const main=(p:PlannedPoint)=>!stash.has(p.id);
  const complete=walk("complete","蒙德与雪山连跑",main);
  const variants=[complete];
  function section(key:string,area:string,take:(z:number)=>boolean) {
    const points=complete.points.filter(p=>take(zones.indexOf(p.area)));
    variants.push({...complete,id:MONDSTADT+":"+key,area,points,start:points[0].anchor});
  }
  section("lowlands","蒙德平原与风息山",z=>z<5);
  section("snow","龙脊雪山连跑",z=>z>=5 && z<=10);
  zones.forEach((name,i)=>section("zone:"+name,name,z=>i===z));
  function focus(key:string,name:string,ids:number[]) {
    const selected=new Set(ids);
    variants.push(walk(key,name,p=>selected.has(p.id)));
  }
  function types(key:string,name:string,...labels:string[]) {
    variants.push(walk(key,name,p=>labels.length ? labels.includes(p.name) : name===p.name));
  }
  types("oculi","风神瞳");
  types("shrines","蒙德地灵龛");
  types("music","旋曜玉帛");
  types("spirits","指引仙灵");
  types("timed","限时挑战");
  types("remarkable","奇馈宝箱");
  types("agates","绯红玉髓");
  types("warm","温暖仙灵");
  types("ice","古代坚冰");
  focus("cape","誓言岬风场与马斯克礁",[...cape,5016,3665,56]);
  focus("swords","剑冢三碑与封印",[...swords,641,429]);
  focus("kaeya","凯亚的藏宝线索",[82139,82138,82140]);
  focus("garden","塞西莉亚苗圃四灵",garden);
  focus("drain","风息山三灵退水",[...moths,96058,96053,95949,95950]);
  focus("tower","西风骑士团遗迹",[96027,95692,95953,96028,96029,96030,95659]);
  focus("seals","宗室之印候选箱与密藏",[...sealCandidates,95659]);
  focus("range","四碑风环与三轮靶场",[96054,96014,96015,96016,96017,96018,96019]);
  focus("thaw","山中之物与再次解冻",[...shards,85813,7122,85812,7627,7624,7613,7080,6639,...summit,6432,7378,6917]);
  focus("cases","三匣与密室",[6467,6478,6463,...cases,6471,6535,7372,7440]);
  focus("tablets","八碑与雪葬的星银",[...tablets,6544]);
  focus("fangs","腐殖之牙",fangs);
  focus("journal","逆子的归乡",[6858,7388,6853,6860,6532,7439,7370]);
  focus("fox","雪狐与投喂奖励",[7592,7591]);
  focus("bottles","南岸漂流瓶",[82262,82263,82264]);
  focus("terrace","露台四机关与重机",[7485,7445,7446,7447,7448,7381]);
  focus("isles","无人岛与爱心岛",[6319,6317,26727,7078,58,2123,6451]);
  variants.push(walk("stashes","风息山石堆与木匣",p=>stash.has(p.id)),
    walk("added","蒙德与雪山仅跑新增",p=>main(p) && !prior.has(p.id)));
  const collection=walk("collect","蒙德与龙脊雪山 · 全收集",()=>true);
  return {...old,anchors:[...anchors.values()],variants,collection,references:refs,entrances:mondEntrances(anchors,positions)};
}
