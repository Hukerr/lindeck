import type { Plan, PlannedPoint, PlannedRoute, Target } from "./planner";
import type { Via } from "./checkpoints";
import type { ReviewNote } from "./journey";

export const LIYUE = "guide:璃月";
export const TOUR = LIYUE + ":tour";
export const VIDEO = LIYUE + ":video";
export const GEO = LIYUE + ":oculi";
export const PILLARS = LIYUE + ":ly-box-77";
export const COMPLETE = LIYUE + ":complete";
export const ADDED = LIYUE + ":added";

// Each group shares one entrance or item. Match by marker, including on
// older walks and in the middle of a filtered one, never by a radius.
type Obstacle={name:string; ids:readonly number[]; note:ReviewNote; hint:string};
const blockers:Obstacle[]=[
  {name:"盐封未解",ids:[11569,11511,11510],note:"quest",hint:"冒险等阶 40，钟离「盐花」推进到「深锁之迹」解除封印。已开可直接进。"},
  {name:"未开密道",ids:[90025504,90025314,90025318],note:"path",hint:"先集齐两张藏宝图碎片，去地表营地烧开草垛，从帐篷暗门下去。"},
  {name:"触媒未到 6 级",ids:[90026468,90025425,90025426,90025499,90025427,90025473,90025446,90025341,
    90025340,90026472,90025542,90025346,90025530,90025431,90025434],note:"key",
    hint:"这组要清二级淤泥。找瑾武把触媒升到 6 级，补充光能后再来。"},
  {name:"渊青宝珠不足",ids:[90025360,90025361,90026478],note:"key",hint:"开门用九颗渊青宝珠，来自矿区九处黑蛇众。门已开可直接取三箱。"},
];
const barrierById=new Map(blockers.flatMap(b=>b.ids.map(id=>[id,b] as const)));
export const liyueObstacle=(id:number)=>barrierById.get(id);

export function liyueDeparture(p:PlannedPoint) {
  const blocked=liyueObstacle(p.id);
  if (blocked) return blocked.hint;
  const chapter=p.chapter?.name ?? "";
  if (p.id>=90000000 && p.id<100000000) {
    if (p.id===90025482) return "跟「方入巨渊初探勘」到营地，先拿第一枚晶石再装备触媒。";
    if (chapter.includes("密室回程")) return "先去巨蛇岩洞上层通道调查零件拿矿工的钥匙。带 2 级触媒。";
    if (chapter.includes("开山炮") || chapter.includes("火药库"))
      return "「九霄之石悬残片」要两把库房钥匙。解炮闩时高、中灯慢闪，低灯快闪。";
    if (chapter.includes("钟楼")) return "「黑翳渐浓隐凶险」要敲两处遗迹的钟。先补光，带触媒清淤泥。";
    if (chapter.includes("倒悬建筑")) return "跟「回响渊底的安魂曲」爬到倒悬遗迹，贴柱往上爬到出现交互。";
    if (/北部栈道|高台 · 木梯|下方通道|水池和裂谷/.test(chapter) || p.tip.includes("黑泥"))
      return "清一级淤泥需 2 级触媒。先补光，靠近涌口用纯光绽放，别站在黑泥里耗光。";
  }
  if (p.id===64855) return "完成「沉玉祝珑」，游戏内过一天再跟「赤望所居，锦落云程」上赤望台进锦落庭。";
  if (chapter.startsWith("沉珑渊")) return "首次跟「采撷掇拾，沉玉浮琼」查两座石龛，回玉玦下用仙力。漩涡消失后传地下锚点。";
  if (p.script?.pickupAfter!==undefined && p.layer) return p.chapter?.note;
  if (p.id===6451) return "爱心岛需要两位玩家同时站进心形石圈。单人先留待回访。";
  if (p.id===24963) return "核对「千年千岩」六件供物。缺共饮之杯先做「潜身敌营无人知」。";
  if (p.id===24961) return "入口在地下矿区。在第二把火药库钥匙旁，调查酒桶背后的墙，穿过密道再对照地表位置。";
  return undefined;
}

// Suggest a condition to check, never claim to know what is in the player's bag.
const amber = new Set([26629,2744,43488,2754,2756,26628,26627,2746,26626,26625]);
export function skipNote(id: number, point?: PlannedPoint): ReviewNote {
  const obstacle=liyueObstacle(id);
  if (obstacle) return obstacle.note;
  if (id===6451) return "coop";
  if (amber.has(id) || [26458,26459,26460].includes(id)) return "day";
  if (point?.anchor.kind==="passage" || id===24961) return "path";
  if ((id>=333 && id<=342) || [24963,64898,64901,64902,90025320,90025480,90025559,90026699].includes(id)
      || CHENYU_ITEMS.some(item=>item.needed.includes(id))) return "key";
  if (point?.sectionId===PILLARS || [18261,6521,69703,69704,48003,107810,26513,64905,64899,64900].includes(id)) return "quest";
  if (point?.script?.pickupAfter!==undefined && point.layer) return "quest";
  return "skip";
}

export const OFFERINGS = [
  {key:"cup", name:"共饮之杯", at:26513, tip:"琉璃峰西侧清盗宝团，完成「潜身敌营无人知」，开珍贵箱。"},
  {key:"feather", name:"高翔之翎", at:24944, tip:"从琉璃峰锚点上高处山崖，调查鸟巢。"},
  {key:"sundial", name:"岁时之晷", at:24917, tip:"地面矿区锚点西北高处，清盗宝团后调查桌面。"},
  {key:"helm", name:"庇佑之冠", at:26072, tip:"跟仙灵进木屋，下到一楼，烧掉干草后调查。"},
  {key:"flower", name:"远眺之花", at:24992, tip:"到丹砂崖高处唐无仇旁，采下清心丛里的花。"},
  {key:"spear", name:"同泽之枪", at:24959, tip:"到阿望南边的山顶，拔起倒插的长枪。"},
];

// User notes are independent of the shared reward ledger. A checked box
// means "I obtained this along the way", even after the item is turned in.
export const CHENYU_ITEMS = [
  {id:65045, name:"鹈鹕的鱼", source:"P3 箱22 · 木桥头找鹈鹕", use:"P7 喂大橘", needed:[67164]},
  {id:65212, name:"古城垣钥匙", source:"P4 箱38 · 传香开门", use:"P23 开库门", needed:[64786,64785,64954]},
  {id:64855, name:"玉玦断片·右", source:"P17 箱233 后 · 地下锚点西北水道", use:"P24 修玉玦", needed:[65087]},
  {id:66981, name:"玉玦断片·左", source:"P22 箱293 后 · 西南塔底", use:"P24 修玉玦", needed:[65087]},
  {id:68049, name:"香木·黄琮", source:"P23 箱314 · 调查香炉", use:"P24 开门", needed:[64792]},
  {id:67709, name:"香木·赤璋", source:"P24 箱326 · 调查香炉", use:"P24 开门", needed:[64792]},
];

export type PillarsMark = {route:string; id:number};
export function validPillarsMark(mark?:PillarsMark) {
  return mark && [TOUR,VIDEO,LIYUE,PILLARS,COMPLETE,LIYUE+":collect"].includes(mark.route) && Number.isSafeInteger(mark.id)
    ? {route:mark.route,id:mark.id} : undefined;
}

export function nextOutsidePillars(route:PlannedRoute,index:number,checked:Set<number>) {
  for (let offset=1; offset<route.points.length; offset++) {
    const next=(index+offset)%route.points.length;
    const point=route.points[next];
    if (point.sectionId!==PILLARS && !checked.has(point.id)) return next;
  }
  return -1;
}

// Insert an intact walk AFTER the named chest episode. Keep its original
// landing, climb, order and citation. A nearby 2D pin can be inside a cave
// while the oculus is on a treetop (Mingyun 2 / chest 91).
const afterEpisode: Record<number, number[]> = {
  5:[2], 7:[3], 9:[7], 10:[6], 12:[4], 15:[8], 16:[9], 18:[10],
  27:[14], 29:[39], 31:[15], 33:[16], 36:[17], 41:[19],
  44:[21], 45:[22], 46:[23], 47:[25], 52:[26],
  57:[28], 58:[29], 60:[30], 61:[31], 65:[33,34], 66:[27],
  69:[35], 70:[36], 76:[38], 79:[37], 81:[40], 83:[41], 85:[42], 86:[43],
};

// Explicit atlas IDs, never "nearest" and never the video ordinal.
// Only splice a shared approach or the tail of an oculus walk. An untouched
// prefix must still start with its own warp. P11 and P18 already travel
// with the ship and inn in the original joined route.
const onFoot: [chest: number, eye: number, tip: string][] = [
  [2775,135,"回石门锚点东北的瞭望台，爬木梯取神瞳。再向西北去风车。"],
  [24550,1714,"别急着出矿洞。到洞内岔口转东取神瞳，再原路回到隧道口。"],
  [4828,168,"从树旁朝南看崖下，贴崖下落取神瞳，下一箱在西南边。"],
  [2650,170,"射完气球沿崖往西下到崖脚。取神瞳后沿下层向东走。"],
  [4830,166,"到营地上方继续爬到山顶取神瞳，再朝东边小岛滑翔。"],
  [6451,1692,"爱心岛取瞳可单人完成。从石圈向北爬上石柱，检查柱顶。"],
  [10878,1720,"先别下甲板。转向中央主帆，沿桅杆往上爬，踩横绳回体力。"],
  [514,204,"在石阶直角转弯处进洞，沿木梯检查洞内神瞳。拿完向东出洞。"],
  [2627,243,"检查两尊石像右侧下方的坑。拿完回到门边，接着送仙灵。"],
  [1950,244,"挑战结束后沿东北树根爬到洞顶，回满体力再跳下开翼。"],
  [3682,196,"别离开浮台。走到神瞳下方，放荒星垫高，再继续护送仙灵。"],
  [4916,198,"从遗迹洞口向底层开翼下降，检查箱群门口的神瞳。"],
  [966,154,"从海螺背面爬梯登顶，在螺尖起跳拿神瞳。"],
  [4939,156,"清完守卫，沿塔柱爬到二层内部取神瞳，再去南边的遗迹。"],
  [6518,151,"在下层两个宝箱旁找神瞳。入口被堵时，引爆红桶炸开巨石。"],
  [18262,269,"留在瀑布后的洞内，从守卫背后的平台爬上东北侧石头，跳起滑翔。"],
  [1606,281,"从房子下方爬上房梁取神瞳，再往西北跳向岩碑。"],
  [2101,1744,"往东北去瀑布，先落在木桩群中间，垫荒星取瞳，再打木桩。"],
  [1459,286,"水车旁爬竹子上房顶，放荒星垫高，避开风车叶片起跳。"],
  [2134,267,"守卫挑战后的藏宝洞内，沿东南岩壁爬高，回身滑翔。接着去高处接仙灵。"],
  [2014,222,"先别离开浮空亭。在亭前取神瞳，再从高处飞往西北吊桥。"],
  [4529,231,"清完史莱姆，检查圆筒内部的神瞳。从断梯爬出，往东北走。"],
  [4739,246,"从第二层往东爬回遗迹高处，在第二根柱子上起跳。再回排水平台。"],
  [87851,234,"确认三只仙灵已归座。风障消失后，从中央宝箱旁乘风升起取瞳。"],
  [474,209,"绕到营地屋后山腰的小平台，回身飞到屋顶，再往南走。"],
  [6309,212,"在遗迹前沿石柱爬到顶端取神瞳，再回山顶激活岩印。"],
];

// Additional atlas markers have no video time or guaranteed floor.
// Names describe the search area, not an unverified furnishing or room.
const discs: [chest:number, id:number, place:string, tip:string][] = [
  [412,26371,"璃月港东","从春香窑背面往东北到标记处找玉帛。再往东南去船厂。"],
  [4847,26370,"璃月港中","从灰砖小院往东南找玉帛，留意建筑上下层。取完回小院。"],
  [676,26369,"璃月港西","从水道石台往西南找玉帛。下一步传回城内去北国银行。"],
  [2112,26374,"客栈西北","从岸边岩壁沿栈道往西北找玉帛，留意栈道和水岸的高度差。"],
  [2112,26372,"客栈北","到客栈北侧木栈道附近找玉帛，再往东北回桥头。"],
  [85860,26373,"客栈东","从丹迪所在桥头向南走，沿客栈东侧找玉帛。再往南去桥头风车。"],
  [1365,26375,"轻策庄东","送回仙灵后，从石座往东南找玉帛，下一段从村内锚点出发。"],
  [1371,26376,"轻策庄西","沿房屋往西略偏南，到标记处找玉帛。继续向西穿门。"],
];

export function liyueWalks(video:Plan, joined:Plan, targets:readonly Target[]):Plan {
  const byId = new Map(joined.all.points.map(p=>[p.id,p]));
  const atlas = new Map(targets.map(p=>[p.id,p]));
  const geo = video.sections.filter(s=>s.id.startsWith(LIYUE+":geo-"));
  const chapters = new Map(geo.map(s=>[s.points[0].chapter!.part!,s]));
  const grouped = new Map<string,PlannedPoint[]>();
  const inserts = new Map<number,PlannedPoint[]>();
  const moved = new Set<number>();
  const host = (id:number) => {
    const point=byId.get(id);
    if (!point?.script || !point.chapter) throw Error("璃月攻略缺少接入点 "+id);
    return point;
  };
  function insert(id:number, point:PlannedPoint) {
    if (moved.has(point.id)) throw Error("璃月顺路点重复 "+point.id);
    moved.add(point.id);
    const row=inserts.get(id) ?? [];
    row.push(point);
    inserts.set(id,row);
  }
  function addEye(id:number, eyeId:number, tip?:string) {
    const prev=host(id), eye=host(eyeId);
    if (eye.category!=="oculus" || eye.script?.joined) throw Error("璃月神瞳来源异常 "+eyeId);
    const text=tip ?? eye.tip;
    insert(id,{...eye,anchor:prev.anchor,sectionId:prev.sectionId,tip:text,
      chapter:{...eye.chapter!,name:prev.chapter!.name,note:prev.chapter!.note},
      script:{...eye.script!,tip:text,via:[],joined:true,manual:true}});
  }
  for (const [id,eye,tip] of onFoot) addEye(id,eye,tip);
  // 100/101 are a continuous descent from the pavilion. Do not start
  // either from a second warp to the summit.
  addEye(2014,219);
  addEye(2014,218);
  for (const [id,disc,place,tip] of discs) {
    const pin=atlas.get(disc), prev=host(id);
    if (pin?.category!=="extra" || byId.has(disc)) throw Error("璃月玉帛点位异常 "+disc);
    insert(id,{...pin,anchor:prev.anchor,sectionId:prev.sectionId,tip,
      chapter:{name:prev.chapter!.name,order:prev.chapter!.order,note:"米游社点位 · 核对高度，取得玉帛后确认。"},
      script:{no:"玉帛 · "+place,tip,via:[],manual:true,joined:true,field:"collect"}});
  }

  // Transfer prerequisites to the first reward that actually needs them.
  // neededFor lets approachAfterSkip carry the unfinished steps when an
  // earlier chest has already been collected on a different walk.
  function depend(id:number, more:number[]) {
    const point=host(id), script=point.script!;
    const via=script.via?.map(v=>v.t!=null || v.mode==="teleport" ? v :
      {...v,neededFor:[...new Set([...(v.neededFor ?? []),...more])]});
    byId.set(id,{...point,script:{...script,via}});
  }
  depend(2657,[1692]); // Windmill to the island, even when skipping co-op.
  depend(6451,[1692]);
  depend(10878,[1720]);
  depend(3682,[196]);
  depend(1133,[267]);
  depend(2135,[267]);
  for (const id of [4739,1964,2109]) depend(id,[234]);
  function redirect(id:number, tip:string, via?:Via[]) {
    const point=host(id), script=point.script!;
    byId.set(id,{...point,tip,script:{...script,tip,via:via ?? script.via}});
  }
  redirect(4760,"从帆顶往小屋檐下降，先开靠西侧的普通箱。");
  redirect(2613,"在瀑布旁打掉木桩，点齐火把。若还没取神瞳，先检查木桩上方。");
  redirect(1145,"在洞内高处接仙灵，向西南送回石座。");
  const cranes=host(222).script!.via!;
  redirect(23294,"三只石鹤对准后，在山顶启动风场，先开机关旁的箱子。",cranes);
  redirect(2015,"乘风跳过三级浮石，到浮空亭开第一只珍贵箱。");
  depend(23294,[2015,2016,2014,222,219,218]);
  const summit=cranes[0];
  redirect(2705,host(2705).tip,[{...summit,tip:"传回庆云顶锚点，再去北侧下层。"},
    ...(host(2705).script!.via ?? [])]);

  // Keep unresolved high/low approaches in the same local outing, without
  // cutting off the first leg of a video chapter or inventing a shortcut.
  for (const [episode,pages] of Object.entries(afterEpisode)) {
    const remaining:PlannedPoint[]=[];
    for (const page of pages) {
      const chapter=chapters.get(page);
      if (!chapter) throw Error("缺少岩神瞳 P"+page);
      for (const point of chapter.points) {
        if (moved.has(point.id)) continue;
        if (chapter.points[0]!==point && remaining[remaining.length-1]?.sectionId!==chapter.id)
          throw Error("缺少神瞳起点 "+point.id);
        remaining.push(point);
      }
    }
    grouped.set(LIYUE+":ly-box-"+episode,remaining);
  }
  const points:PlannedPoint[]=[];
  const seen=new Set<number>();
  function append(p:PlannedPoint) {
    if (seen.has(p.id)) throw Error("璃月顺路目标重复 "+p.id);
    seen.add(p.id);
    points.push(p);
  }
  // Run the southern chapters before the Pillars. The player can now
  // offer the oculi at a statue before travelling back to Cuijue Slope.
  const joinedSections=new Map<string,PlannedPoint[]>();
  for (const point of joined.all.points) {
    if (point.sectionId.startsWith(LIYUE+":geo-")) continue;
    const section=joinedSections.get(point.sectionId) ?? [];
    section.push(point);
    joinedSections.set(point.sectionId,section);
  }
  const pillars=joinedSections.get(PILLARS);
  if (!pillars?.length) throw Error("缺少靖世九柱章节");
  for (const [sectionId,section] of joinedSections) {
    if (sectionId===PILLARS) continue;
    if (sectionId===LIYUE+":ly-box-89") {
      for (const point of pillars) append(point);
    }
    for (const point of section) {
      append(host(point.id));
      for (const next of inserts.get(point.id) ?? []) append(next);
    }
    for (const point of grouped.get(sectionId) ?? []) append(point);
  }
  if (seen.size!==byId.size+discs.length || [...byId.keys()].some(id=>!seen.has(id)))
    throw Error("璃月顺路路线缺少目标");
  const variant=(id:string,area:string,walk:PlannedPoint[]):PlannedRoute=>({
    ...video.all,id,area,points:walk,start:walk[0].anchor,
  });
  return {...joined,variants:[
    variant(TOUR,"璃月顺路收集",points),
    variant(VIDEO,"璃月原片顺序",video.all.points),
    variant(GEO,"岩神瞳补收",geo.flatMap(s=>s.points)),
  ]};
}
