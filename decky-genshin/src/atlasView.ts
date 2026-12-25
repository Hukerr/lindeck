import type { PlannedRoute } from "./planner";

export type XY = { x: number; y: number };
export type View = "all" | "part" | "current" | "origin";
export const floors = ["主图", "地下", "水下", "水下洞穴", "高空"];

// The tile crop depends only on public points. Live measurements are projected
// separately and never contribute to the key, bounds or tile requests.
export function geometry(route: PlannedRoute, mode: View, index: number, minSpan = 0) {
  const rows = route.points.map((point, i) => ({ point, i }));
  const selected = rows[mode === "origin" ? 0 : index];
  const slice = mode === "part"
    ? rows.filter(r => r.point.sectionId === selected.point.sectionId) : rows;
  const close = mode === "current" || mode === "origin";
  const anchor = mode === "current" ? selected.point.anchor :
    mode === "part" ? slice[0].point.anchor : route.start;
  let left = anchor.x, right = left, top = anchor.y, bottom = top;
  for (const { point } of close ? [selected] : slice) {
    for (const p of [point,...point.script?.via ?? []]) {
      left = Math.min(left, p.x); right = Math.max(right, p.x);
      top = Math.min(top, p.y); bottom = Math.max(bottom, p.y);
    }
  }
  const area = {
    x: Math.round((left + right) / 2),
    y: Math.round((top + bottom) / 2),
    span: Math.max(minSpan, mode === "origin" ? 276 : mode === "current" ? 112 : 80,
      Math.ceil(Math.max(right - left, bottom - top) * 1.28)),
    mapId: route.mapId ?? 2,
  };
  const project = (point: XY) => ({
    x: 256 + (point.x - area.x) * 512 / area.span,
    y: 256 + (point.y - area.y) * 512 / area.span,
  });
  const pins = slice.map(row => ({ ...row, ...project(row.point) }))
    .filter(p => p.x >= 5 && p.x <= 507 && p.y >= 5 && p.y <= 507);
  const names = new Map<string, XY>();
  for (const { point } of pins) {
    const a = point.anchor;
    const at = project(a);
    const place = a.place.replace(/·[东西南北]{1,2}$/, "");
    if (at.x > 18 && at.x < 494 && at.y > 18 && at.y < 494 && !names.has(place)) names.set(place, at);
  }
  const target = pins.find(p => p.i === selected.i)!;
  return { area, pins, names, project, anchor, first: slice[0].i, origin: project(anchor), target, mode };
}
export type Geometry = ReturnType<typeof geometry>;

// Coordinates are CSS pixels relative to the displayed image. Keep the hit
// radius usable at Deck resolutions, without selecting a distant point in empty space.
export function hit(view: Geometry, tap: XY, width: number, height: number) {
  if (!(width > 0 && height > 0)) return;
  let best = 14, index: number | undefined;
  for (const pin of view.pins) {
    const d = Math.hypot(pin.x * width / 512 - tap.x, pin.y * height / 512 - tap.y);
    if (d < best) { best = d; index = pin.i; }
  }
  return index;
}

// Only cluster genuinely close targets in map space. Overlap caused solely by
// the scale of a nationwide overview is resolved by opening the detail view.
export function neighbours(route: PlannedRoute, index: number) {
  const target = route.points[index];
  return route.points.flatMap((p, i) =>
    Math.hypot(p.x - target.x, p.y - target.y) <= (route.mapId === 9 ? 9 : 7) ? [i] : []);
}

export function player(view: Geometry, fix?: XY | null) {
  if (!fix || !Number.isFinite(fix.x) || !Number.isFinite(fix.y)) return;
  const at = view.project(fix);
  return at.x >= 0 && at.x <= 512 && at.y >= 0 && at.y <= 512 ? at : undefined;
}
