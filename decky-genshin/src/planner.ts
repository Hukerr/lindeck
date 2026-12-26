// Pure planning for independent public map snapshots. All coordinates are in
// the map's zero-zoom plane: east is +x and south is +y. No network or game I/O.
import type { NorthStop } from "./northTypes";
import type { RetiredDetour, Via } from "./checkpoints";
type Single = "chest" | "oculus" | "puzzle";
export type Category = Single | "extra";
export type PlanKind = Single | "mixed" | "guided";
type AnchorKind = "waypoint" | "statue";
export type MapData = {
  mapId: number;
  mapVersion?: string;
  areas: readonly (readonly [number, string, string])[];
  labels: readonly (readonly [number, Category | AnchorKind, string])[];
  points: readonly (readonly [number, number, number, number, number, number, string?])[];
};
type XY = { x: number; y: number };
type Pin = XY & { id: number; area: string; layer: number; name: string; tip: string };
export type Anchor = Pin & { kind: AnchorKind | "passage"; place: string };
export type Target = Pin & { category: Category };
export type Script = {
  no: string; t?: number; tip: string; via?: Via[]; manual?: boolean; joined?: boolean; viaFrom?: number; viaStart?: number;
  field?: "collect" | "check"; relatedId?: number; entrance?: string; reentry?: Via; walkStage?: number;
  retiredDetour?: RetiredDetour;
  // Keep the old video label in checkpoint signatures after correcting the item type.
  checkpointNo?: string;
  // A pickup carries its own restart instructions inside an older video section.
  pickupAfter?: number;
};
export type PlannedPoint = Target & { anchor: Anchor; sectionId: string; north?:NorthStop; chapter?: Chapter; script?: Script };
export type PlannedRoute = {
  id: string; area: string; kind: string; start: Anchor; points: PlannedPoint[]; mapId?: number;
};
export type Plan = {
  id: string; nation: string; kind: PlanKind; label: string;
  entrances?: ReadonlyMap<number,Via[]>;
  references?: ReadonlyMap<number,XY>;
  // One continuous walk per map. Legacy routes retain their own IDs and cursors.
  collection?: PlannedRoute;
  terrainCollection?:(state:readonly string[])=>PlannedRoute;
  terrain?: (settings:readonly string[],walks?:PlannedRoute[])=>PlannedRoute[];
  anchors: Anchor[]; all: PlannedRoute; sections: PlannedRoute[]; variants?: PlannedRoute[]; mapId?: number;
};

const categories = { chest: "宝箱", oculus: "神瞳", puzzle: "解谜", mixed:"一条龙" };
export const categoryNames = {chest:"宝箱",oculus:"神瞳",puzzle:"解谜",extra:"其他收集物"};
const floors = ["", "地下", "水下", "水下洞穴", "高空"];
const directions = ["东", "东南", "南", "西南", "西", "西北", "北", "东北"];
const byId = (a: { id: number }, b: { id: number }) => a.id - b.id;
const squared = (a: XY, b: XY) => (a.x - b.x) ** 2 + (a.y - b.y) ** 2;
const distance = (a: XY, b: XY) => Math.sqrt(squared(a, b));

function bearing(a: XY, b: XY) {
  if (a.x === b.x && a.y === b.y) return "原地";
  return directions[(Math.round(Math.atan2(b.y - a.y, b.x - a.x) * 4 / Math.PI) + 8) % 8];
}

// These landmarks are also starting points of the original short walks.
// Match both public ID and location before adding a more specific description.
const landmarks = new Map<number, [number, number, string]>([
  [55, [2.5, 70.5, "蒙德城骑士团楼顶锚点"]],
  [57, [128, 47, "蒙德城东侧锚点"]],
  [13, [516.5, 404, "风起地七天神像"]],
  [17, [1254, 897.5, "誓言岬西南锚点"]],
  [18, [689, 875.5, "达达乌帕谷西北锚点"]],
  [10, [889, -483.5, "望风角北侧锚点"]],
  [51, [-1075, 1449.5, "望舒客栈锚点"]],
  [33, [-1004, 1056, "荻花洲七天神像"]],
  [94, [-1039, 2573.5, "璃月港北郊锚点"]],
  [937, [-1119.5, 2844, "璃月港北侧锚点"]],
]);

function specificName(pin: XY & { id: number }) {
  const entry = landmarks.get(pin.id);
  return entry && Math.hypot(entry[0] - pin.x, entry[1] - pin.y) <= 3 ? entry[2] : "";
}

function nameAnchors(nation: string, anchors: Anchor[]) {
  const groups = new Map<string, Anchor[]>();
  for (const a of anchors) {
    const key = [a.area, a.place, a.kind, a.layer].join("/");
    const group = groups.get(key) ?? [];
    group.push(a);
    groups.set(key, group);
  }
  for (const group of groups.values()) {
    const axis = (key: keyof XY) => Math.max(...group.map(a => a[key])) - Math.min(...group.map(a => a[key]));
    const eastWest = axis("x") >= axis("y");
    group.sort((a, b) => (eastWest ? a.x - b.x : a.y - b.y) || byId(a, b));
    group.forEach((a, i) => {
      const tag = a.kind === "statue" ? "七天神像" : "锚点";
      const place = a.place.replace(/·([东西南北]{1,2})$/, "$1侧");
      const number = group.length > 1 ? `${i + 1}号` : "";
      a.name = specificName(a) || place + floors[a.layer] + number + tag;
      const order = group.length > 1 ? `，附近${group.length}个同类点从${eastWest ? "西往东" : "北往南"}数第${i + 1}个` : "";
      a.tip = `${nation} · ${a.area}，${a.name}${order}。`;
    });
  }
}

function nearest(point: Pin, anchors: Anchor[]) {
  let best = anchors[0], cost = Infinity;
  for (const a of anchors) {
    // Prefer a reference on the same level. A distant cave entrance is still
    // less useful than a nearby surface landmark for a manual route.
    const score = squared(a, point) + (a.layer === point.layer ? 0 : 180 ** 2);
    if (score < cost) { cost = score; best = a; }
  }
  return best;
}

function describe(point: Pin, anchor: Anchor) {
  const d = Math.round(distance(point, anchor));
  const area = point.area === anchor.area ? "" : point.area + "，";
  const where = d < 4 ? "附近" : `往${bearing(anchor, point)}约${d}格`;
  const floor = floors[point.layer];
  return area + anchor.name + where + (floor ? "，" + floor : "") +
    (point.layer !== anchor.layer ? "，留意入口与高差。" : "。");
}

// Keep walks short and geographically bounded. Prefer a natural gap near
// the median of the longer axis to avoid splitting tightly clustered chests.
function split(points: PlannedPoint[], walks: PlannedPoint[][]) {
  const extent = (key: keyof XY) => {
    let lo = Infinity, hi = -Infinity;
    for (const p of points) { lo = Math.min(lo, p[key]); hi = Math.max(hi, p[key]); }
    return hi - lo;
  };
  const w = extent("x"), h = extent("y");
  if (points.length <= 32 && Math.max(w, h) <= 620) {
    walks.push(points);
    return;
  }
  const axis = w >= h ? "x" : "y";
  points.sort((a, b) => a[axis] - b[axis] || byId(a, b));
  const half = points.length / 2;
  let mid = Math.floor(half), best = -Infinity;
  for (let i = Math.ceil(half * 0.55); i <= Math.floor(half * 1.45); i++) {
    const gap = points[i][axis] - points[i - 1][axis];
    const value = gap - Math.abs(i - half) / half * 90;
    if (value > best) { best = value; mid = i; }
  }
  split(points.slice(0, mid), walks);
  split(points.slice(mid), walks);
}

function cheapest<T>(items: T[], cost: (item: T) => number) {
  let index = 0, min = Infinity;
  for (let i = 0; i < items.length; i++) {
    const score = cost(items[i]);
    if (score < min) { index = i; min = score; }
  }
  return index;
}

function suggestTeleport(from: PlannedPoint, target: PlannedPoint) {
  // Short legs do not justify a loading screen. On longer legs recommend
  // teleporting only when the horizontal saving exceeds 100 map units.
  const walk = distance(from, target);
  const afterTeleport = distance(target.anchor, target);
  return walk > 210 && afterTeleport + 100 < walk;
}

function orderWalk(points: PlannedPoint[], first: number) {
  const ordered = points.splice(first, 1);
  while (points.length) {
    const tail = ordered[ordered.length - 1];
    const next = cheapest(points, p => squared(tail, p));
    ordered.push(points.splice(next, 1)[0]);
  }
  // Two short 2-opt passes uncross the greedy walk without changing the
  // chosen start or making the next section depend on an unstable endpoint.
  for (let pass = 0; pass < 2; pass++) {
    for (let i = 1; i < ordered.length - 2; i++) {
      for (let j = i + 1; j < ordered.length - 1; j++) {
        const a = ordered[i - 1], b = ordered[i], c = ordered[j], d = ordered[j + 1];
        if (distance(a, c) + distance(b, d) + 0.01 < distance(a, b) + distance(c, d)) {
          for (let l = i, r = j; l < r; l++, r--) [ordered[l], ordered[r]] = [ordered[r], ordered[l]];
        }
      }
    }
  }
  return ordered;
}

// Region-level cross references to the creator's public chapter index.
// These are not video point numbers. The actual walk uses our own map IDs,
// clustering, distance and floor constraints, independent of video playback.
type Chapter = { name:string; order:number; counter?:[number,number]; gate?:string; bvid?:string; part?:number; end?:number; note?:string };
const MOND = "BV1cE4m197fY";
const chapter = (name:string, part:number, end=part, note?:string):Chapter =>
  ({name,order:part,bvid:MOND,part,end,note});

// Source: https://www.bilibili.com/list/ml3324613945 . Match only stated
// regions. These links are opened on demand, never fetched while navigating.
const references: [string,string,string[]][] = [
  ["璃月","BV13A4m1j7d8",["沉玉谷·上谷","沉玉谷·南陵","来歆山"]],
  ["须弥","BV1xw4m1v7cf",["阿陀河谷","善见地","桓那兰那","二净甸","道成林","护世森","失落的苗圃"]],
  ["须弥","BV1P24y1A7J4",["荒石苍漠","浮罗囿"]],
  ["枫丹","BV1Cm4y1n7VS",["枫丹廷区","苍晶区","白露区"]],
  ["枫丹","BV16z4y137cn",["黎翡区","枫丹动能工程科学研究院区"]],
  ["枫丹","BV1ww411x7rm",["伊黎耶林区","莫尔泰区"]],
  ["枫丹","BV1qH4y1A74y",["诺思托伊区"]],
  ["纳塔","BV14Z421L7DN",["踞石山","涌流地","万火之瓯","坚岩隘谷"]],
  ["纳塔","BV1P6SNYREo8",["镜璧山","翘枝崖","奥奇卡纳塔"]],
  ["纳塔","BV13zoeYeEuJ",["安饶之野"]],
  ["纳塔","BV1AihAz5EsW",["悠悠度假村"]],
  ["挪德卡莱","BV1CMHQzsEJV",["伦波岛","希汐岛","帕哈岛"]],
  ["挪德卡莱","BV1qprpBcEZN",["烟硌山峰","逐浪野","虚海望"]],
  ["挪德卡莱","BV1uMTY6aEZv",["杜南纳深坑"]],
  ["至冬","BV1BMgj6MEz4",["焰羽谷","古兽冰原","霜殛寒峰","永凝冻土","白桦雪藏地"]],
  ["至冬","BV1PyxQ6sEbH",["新基捷城","如翼之峰"]],
];

function region(nation:string, pin:Target):Chapter | undefined {
  const {x,y,area}=pin;
  // Mixed sections use their smallest point ID as their saved identity.
  // Keep new groups after the existing walks so no old section is re-split.
  if (nation==="璃月" && pin.category==="extra" && (pin.name==="苍灵鲤" || pin.name==="老石"))
    return {name:area+" · "+pin.name,order:pin.name==="苍灵鲤" ? 101 : 102};
  if (nation!=="蒙德") return;
  if (area==="风啸山坡") {
    if (x>1560) return {...chapter("马斯克礁",2),order:2.5,
      note:"先在誓言岬引导三只仙灵归位，乘风场进入空中的传送门。"};
    if (x>=1150) return chapter("誓言岬",2);
    if (y>=659 && x>=585) return chapter("达达乌帕谷",3,7);
    if (x>760 && y>=402) return chapter("鹰翔海滩",8);
    return chapter("风起地周边",9,12);
  }
  if (area==="坠星山谷") {
    if (x>1400) return chapter("无人岛",15,15,"离岸很远，先确认体力与过海路线。");
    if (x<245 && y>=-120) return chapter("蒙德城周边",23,24);
    if (y<-400 && x>757) return chapter("望风角",18,19);
    if (y<-370) return chapter("望风山地",20,22);
    if (x>835 && y<-127) return chapter("摘星崖",14);
    if (x>=753 && y>=-127) return chapter("千风神殿",13);
    if (y<-154 && x>410) return chapter("星落湖周边",17);
    if (x<245) return chapter("果酒湖周边",23,24);
    return chapter("低语森林周边",16);
  }
  if (area==="苍风高地") {
    if (x>=-72) return chapter("清泉镇周边",25,26);
    if (y>=360) return chapter("晨曦酒庄周边",27,28);
    return chapter("奔狼领周边",29,32);
  }
  if (area==="明冠山地") return x>-570 ? chapter("明冠峡",33) :
    chapter("风龙废墟",34,39,"风龙废墟需推进魔神任务后进入。");
  if (area==="龙脊雪山") return {name:area,order:44,bvid:"BV1BWknYKEgB",note:"注意严寒值，提前找好取暖点。"};
  if (area==="风息山") return {name:area,order:45,bvid:"BV1YiDjB8EK9"};
  return undefined;
}

export function videoReference(nation:string, point:PlannedPoint) {
  if (nation!=="蒙德") {
    const ref=references.find(([country,,areas])=>country===nation && areas.includes(point.area));
    return ref ? {title:point.area, url:"https://www.bilibili.com/video/"+ref[1]+"/"} : null;
  }
  const c = nation==="蒙德" && point.name==="蒙德地灵龛" ? chapter("蒙德地灵龛",40)
    : point.chapter ?? region(nation,point);
  if (!c?.bvid) return null;
  const range = c.part ? " P"+c.part+(c.end && c.end!==c.part ? "–"+c.end : "") : "";
  return { title:c.name+range, url:"https://www.bilibili.com/video/"+c.bvid+"/" + (c.part ? "?p="+c.part : "") };
}

// On-screen landmark notes are independent of the direction of approach.
// In particular the route to Musk Reef is a portal, not a straight swim.
function fieldNote(pin:Target) {
  if (pin.id===56) return "深境螺旋入口上方，借岛上风场升高。";
  if ([363,366,375].includes(pin.id)) return "跟随仙灵归位，三只齐后开风场。";
  if (pin.id===393) return "誓言岬锚点西侧，先找精致宝箱。";
  if (pin.id===383) return "誓言岬锚点北侧，沿坡找普通宝箱。";
  if (pin.id===5016) return "从高处滑进风障，留意下方宝箱。";
  if (pin.id===379) return "誓言岬东北端，检查崖边和高差。";
  if (pin.id===58) return "无人岛上空，先确认过海路线。";
  return "";
}

function makePlan(nation: string, kind: keyof typeof categories, pins: Target[], anchors: Anchor[], mapId = 2): Plan {
  const id = `map${mapId}:${nation}:${kind}`;
  const title = kind === "oculus" && pins.every(p => p.name === pins[0].name) ? pins[0].name : categories[kind];
  const groups = new Map<string, PlannedPoint[]>();
  for (const pin of pins.sort(byId)) {
    const chapter = kind==="mixed" ? region(nation,pin) : undefined;
    const key = pin.area + "/" + pin.layer + "/" + (chapter?.name ?? "");
    const group = groups.get(key) ?? [];
    const anchor = nearest(pin, anchors);
    const tip = (kind==="mixed" && fieldNote(pin)) || describe(pin, anchor);
    group.push({ ...pin, tip, anchor, sectionId: "", chapter });
    groups.set(key, group);
  }
  const walks: PlannedPoint[][] = [];
  for (const group of groups.values()) split(group, walks);
  const sections: PlannedRoute[] = [];
  const allPoints: PlannedPoint[] = [];
  const preferred = nation === "蒙德" ? (kind === "mixed" ? 17 : kind === "oculus" ? 13 : 55)
    : nation === "璃月" ? (kind === "oculus" ? 51 : 937) : 0;
  const counts = new Map<string, number>();
  // Finish each geographical group before moving on.
  const phase = (walk:PlannedPoint[])=>walk[0].chapter?.order ?? 100;
  walks.sort((a,b)=>phase(a)-phase(b));
  while (walks.length) {
    const prev = allPoints[allPoints.length - 1];
    let wi = 0, pi = 0, best = Infinity;
    for (let i = 0; i < walks.length; i++) {
      if (phase(walks[i])!==phase(walks[0])) break;
      for (let j = 0; j < walks[i].length; j++) {
        const p = walks[i][j];
        let cost: number;
        if (!prev) {
          const familiar = p.anchor.id === preferred && specificName(p.anchor);
          cost = squared(p, p.anchor) + (familiar ? 0 : 1e8) + (p.layer ? 1e7 : 0);
        } else {
          cost = squared(prev, p) + (prev.area === p.area ? 0 : 350 ** 2)
            + (prev.layer === p.layer ? 0 : 250 ** 2);
        }
        if (cost < best) { best = cost; wi = i; pi = j; }
      }
    }
    const walk = walks.splice(wi, 1)[0];
    // When a walk starts far away, prefer arriving directly at its anchor.
    if (prev && suggestTeleport(prev, walk[pi])) pi = cheapest(walk, p => squared(p.anchor, p));
    const points = orderWalk(walk, pi);
    const start = points[0].anchor;
    const label = (points[0].chapter?.name ?? points[0].area) + (points[0].layer ? " · " + floors[points[0].layer] : "");
    const number = (counts.get(label) ?? 0) + 1;
    counts.set(label, number);
    const area = `${label} ${number} · ${start.name}`;
    const sectionId = `${id}:${Math.min(...points.map(p => p.id))}`;
    for (const p of points) p.sectionId = sectionId;
    sections.push({ id: sectionId, kind: title, area, start, points, mapId });
    allPoints.push(...points);
  }
  const all = { id, kind: title, area: nation + "全境", start: sections[0].start, points: allPoints, mapId };
  return { id, nation, kind, label: nation + categories[kind] + (kind==="mixed" ? "" : "一览"), anchors, all, sections, mapId };
}

function groupAtlas(data: MapData, include?: (nation: string) => boolean) {
  if (data.mapId !== 2 && data.mapId !== 7 && data.mapId !== 9 && data.mapId !== 34 && data.mapId !== 36 && data.mapId !== 37 && data.mapId !== 40) throw Error("路线地图 ID 不受支持");
  const mapId = data.mapId;
  const areas = new Map(data.areas.map(row => [row[0], row]));
  const labels = new Map(data.labels.map(row => [row[0], row]));
  const ids = new Set<number>();
  const groups = new Map<string, { mapId:number; anchors: Anchor[]; targets: Record<Category, Target[]> }>();
  for (const [, nation] of data.areas) {
    if (!groups.has(nation) && (!include || include(nation))) groups.set(nation, { mapId, anchors: [], targets: { chest: [], oculus: [], puzzle: [], extra:[] } });
  }
  for (const [id, x, y, areaId, labelId, layer, place] of data.points) {
    const area = areas.get(areaId), label = labels.get(labelId);
    if (!area || !label || !Number.isSafeInteger(id) || id <= 0 || ids.has(id)
        || !Number.isFinite(x) || !Number.isFinite(y) || !Number.isInteger(layer) || floors[layer] === undefined) {
      throw Error(`地图点位无效或重复：${id}`);
    }
    ids.add(id);
    const group = groups.get(area[1]);
    if (!group) continue;
    const pin = { id, x, y, layer, area: area[2], name: label[2], tip: "" };
    const kind = label[1];
    if (kind === "statue" || kind === "waypoint") {
      group.anchors.push({ ...pin, kind, place: place?.trim() || pin.area });
    } else {
      group.targets[kind].push({...pin,category:kind});
    }
  }
  for (const [nation, {anchors}] of groups) {
    anchors.sort(byId);
    nameAnchors(nation, anchors);
  }
  return groups;
}

// Scripted guides already have a start and an exact order. Resolve just
// the landmark names and public IDs without planning any alternative walks.
export function guideSources(data:MapData, nations:readonly string[]) {
  const groups=groupAtlas(data,nation=>nations.includes(nation));
  return Array.from(groups,([nation,{mapId,anchors,targets}])=>({
    nation, mapId, anchors, kind:"mixed" as const, all:{points:Object.values(targets).flat()},
  }));
}

export function buildPlans(data: MapData, include?: (nation: string, kind: Exclude<PlanKind, "guided">) => boolean): Plan[] {
  const groups=groupAtlas(data, include ? nation=>
    (["chest","oculus","puzzle","mixed"] as const).some(kind=>include(nation,kind)) : undefined);
  const plans: Plan[] = [];
  for (const [nation, { anchors, targets, mapId }] of groups) {
    for (const kind of ["chest", "oculus", "puzzle"] as const) {
      if (!targets[kind].length || (include && !include(nation,kind))) continue;
      if (!anchors.length) throw Error(`${nation}没有可用传送锚点`);
      plans.push(makePlan(nation, kind, targets[kind], anchors, mapId));
    }
  }
  // Keep single-type ordering and IDs stable, especially for 0.2/0.3 saves.
  for (const [nation, {anchors,targets,mapId}] of groups) {
    if (include && !include(nation,"mixed")) continue;
    const all=Object.values(targets).flat();
    if (!all.length) continue;
    if (!anchors.length) throw Error(`${nation}没有可用传送锚点`);
    plans.push(makePlan(nation,"mixed",all,anchors,mapId));
  }
  return plans;
}

// Pass the actual last visited index when skipping completed targets. Passing
// -1 explicitly starts a resumed walk at the current target's nearest anchor.
export function plannedLeg(route: PlannedRoute, index: number, fromIndex = index - 1, stage = 0) {
  if (!Number.isInteger(index) || !route.points[index]) throw RangeError("目标序号超出路线");
  const point = route.points[index];
  const via = point.script?.via;
  const action = via?.[stage];
  // An action borrows only the public marker ID. It cannot create a new
  // collectible or affect another route's marker coordinates.
  const target = action ? { ...point, ...action } : point;
  const previous = route.points[fromIndex];
  const crossing = point.script ? action?.mode==="portal"
    : target.chapter?.name === "马斯克礁" && previous?.chapter?.name !== "马斯克礁";
  const teleport = point.script ? action?.mode==="teleport"
    : !previous || previous === target || suggestTeleport(previous, target);
  const prior = route.points[index-1];
  const walkStart=point.script?.walkStage===stage && prior?.id===point.script.viaFrom ? prior : undefined;
  const start = point.script ? walkStart ?? via?.[stage-1] ??
    (prior && (prior.sectionId===point.sectionId || prior.id===point.script.viaFrom) ? prior : point.anchor)
    : teleport ? target.anchor : previous;
  const extent = Math.max(Math.abs(start.x - target.x), Math.abs(start.y - target.y));
  const span = Math.max(40, Math.min(1024, Math.ceil(extent * 1.65)));
  // On very remote islands the two pins may not fit into a single map request.
  // Keep the target visible and report that the origin is off the chart.
  const clipped = extent > 0.88 * span;
  return {
    start, target, crossing, direction: bearing(start, target), distance: Math.round(distance(start, target)),
    teleport, clipped, span,
    x: clipped ? target.x : (start.x + target.x) / 2,
    y: clipped ? target.y : (start.y + target.y) / 2,
  };
}
