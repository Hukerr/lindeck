// Pure planning for the public map_id=2 point snapshot. All coordinates are in
// the map's zero-zoom plane: east is +x and south is +y. No network or game I/O.
export type PlanKind = "chest" | "oculus" | "puzzle";
type AnchorKind = "waypoint" | "statue";
export type MapData = {
  mapId: number;
  mapVersion?: string;
  areas: readonly (readonly [number, string, string])[];
  labels: readonly (readonly [number, PlanKind | AnchorKind, string])[];
  points: readonly (readonly [number, number, number, number, number, number, string?])[];
};
type XY = { x: number; y: number };
type Pin = XY & { id: number; area: string; layer: number; name: string; tip: string };
export type Anchor = Pin & { kind: AnchorKind; place: string };
export type PlannedPoint = Pin & { anchor: Anchor; sectionId: string };
export type PlannedRoute = {
  id: string; area: string; kind: string; start: Anchor; points: PlannedPoint[];
};
export type Plan = {
  id: string; nation: string; kind: PlanKind; label: string;
  anchors: Anchor[]; all: PlannedRoute; sections: PlannedRoute[];
};

const categories = { chest: "宝箱", oculus: "神瞳", puzzle: "解谜" };
const floors = ["", "地下", "水下", "水下洞穴"];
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

function makePlan(nation: string, kind: PlanKind, pins: Pin[], anchors: Anchor[]): Plan {
  const id = `map2:${nation}:${kind}`;
  const title = kind === "oculus" && pins.every(p => p.name === pins[0].name) ? pins[0].name : categories[kind];
  const groups = new Map<string, PlannedPoint[]>();
  for (const pin of pins.sort(byId)) {
    const key = pin.area + "/" + pin.layer;
    const group = groups.get(key) ?? [];
    const anchor = nearest(pin, anchors);
    group.push({ ...pin, tip: describe(pin, anchor), anchor, sectionId: "" });
    groups.set(key, group);
  }
  const walks: PlannedPoint[][] = [];
  for (const group of groups.values()) split(group, walks);
  const sections: PlannedRoute[] = [];
  const allPoints: PlannedPoint[] = [];
  const preferred = nation === "蒙德" ? (kind === "oculus" ? 13 : 55)
    : nation === "璃月" ? (kind === "oculus" ? 51 : 937) : 0;
  const counts = new Map<string, number>();
  while (walks.length) {
    const prev = allPoints[allPoints.length - 1];
    let wi = 0, pi = 0, best = Infinity;
    for (let i = 0; i < walks.length; i++) {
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
    const label = points[0].area + (points[0].layer ? " · " + floors[points[0].layer] : "");
    const number = (counts.get(label) ?? 0) + 1;
    counts.set(label, number);
    const area = `${label} ${number} · ${start.name}`;
    const sectionId = `${id}:${Math.min(...points.map(p => p.id))}`;
    for (const p of points) p.sectionId = sectionId;
    sections.push({ id: sectionId, kind: title, area, start, points });
    allPoints.push(...points);
  }
  const all = { id, kind: title, area: nation + "全境", start: sections[0].start, points: allPoints };
  return { id, nation, kind, label: nation + categories[kind] + "一览", anchors, all, sections };
}

export function buildPlans(data: MapData): Plan[] {
  if (data.mapId !== 2) throw Error("路线需要提瓦特 map_id=2 数据");
  const areas = new Map(data.areas.map(row => [row[0], row]));
  const labels = new Map(data.labels.map(row => [row[0], row]));
  const ids = new Set<number>();
  const groups = new Map<string, { anchors: Anchor[]; targets: Record<PlanKind, Pin[]> }>();
  for (const [, nation] of data.areas) {
    if (!groups.has(nation)) groups.set(nation, { anchors: [], targets: { chest: [], oculus: [], puzzle: [] } });
  }
  for (const [id, x, y, areaId, labelId, layer, place] of data.points) {
    const area = areas.get(areaId), label = labels.get(labelId);
    if (!area || !label || !Number.isSafeInteger(id) || id <= 0 || ids.has(id)
        || !Number.isFinite(x) || !Number.isFinite(y) || !Number.isInteger(layer) || floors[layer] === undefined) {
      throw Error(`地图点位无效或重复：${id}`);
    }
    ids.add(id);
    const group = groups.get(area[1])!;
    const pin = { id, x, y, layer, area: area[2], name: label[2], tip: "" };
    const kind = label[1];
    if (kind === "statue" || kind === "waypoint") {
      group.anchors.push({ ...pin, kind, place: place?.trim() || pin.area });
    } else {
      group.targets[kind].push(pin);
    }
  }
  const plans: Plan[] = [];
  for (const [nation, { anchors, targets }] of groups) {
    anchors.sort(byId);
    nameAnchors(nation, anchors);
    for (const kind of ["chest", "oculus", "puzzle"] as const) {
      if (!targets[kind].length) continue;
      if (!anchors.length) throw Error(`${nation}没有可用传送锚点`);
      plans.push(makePlan(nation, kind, targets[kind], anchors));
    }
  }
  return plans;
}

// Pass the actual last visited index when skipping completed targets. Passing
// -1 explicitly starts a resumed walk at the current target's nearest anchor.
export function plannedLeg(route: PlannedRoute, index: number, fromIndex = index - 1) {
  if (!Number.isInteger(index) || !route.points[index]) throw RangeError("目标序号超出路线");
  const target = route.points[index];
  const previous = route.points[fromIndex];
  const teleport = !previous || previous === target || suggestTeleport(previous, target);
  const start = teleport ? target.anchor : previous;
  const extent = Math.max(Math.abs(start.x - target.x), Math.abs(start.y - target.y));
  const span = Math.max(40, Math.min(1024, Math.ceil(extent * 1.65)));
  // On very remote islands the two pins may not fit into a single map request.
  // Keep the target visible and report that the origin is off the chart.
  const clipped = extent > 0.88 * span;
  return {
    start, target, direction: bearing(start, target), distance: Math.round(distance(start, target)),
    teleport, clipped, span,
    x: clipped ? target.x : (start.x + target.x) / 2,
    y: clipped ? target.y : (start.y + target.y) / 2,
  };
}
