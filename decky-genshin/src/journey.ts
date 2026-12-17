import type { Point, Progress, Route } from "./routes";
import type { Fix } from "./vision";

export type Ledger = { confirmed: number[]; visited: number[]; cursor: Record<string, number> };
export type Step = Progress & {
  visited: number[]; from: number; countdown?: number; reviewing?: boolean;
};
export type Change = "collect" | "visit" | "undo" | "previous" | "next" | "reset" | "review";

// Store IDs, never map positions, screen pixels or a claim of opened chests based on GPS.
export function migrate(all: Route[], saved?: Partial<Ledger>, legacy?: Record<string, Progress>): Ledger {
  const valid = new Set<number>();
  const confirmed = new Set<number>();
  const cursor: Record<string, number> = Object.create(null);
  for (const route of all) {
    for (const p of route.points) valid.add(p.id);
    const old = saved ? undefined : legacy?.[route.id];
    if (old && Array.isArray(old.collected)) {
      const ids = new Set(old.collected);
      for (const point of route.points) if (ids.has(point.id)) confirmed.add(point.id);
    }
    const id = old && Number.isInteger(old.index) ? route.points[old.index]?.id : saved?.cursor?.[route.id];
    if (id && route.points.some(p => p.id === id)) cursor[route.id] = id;
  }
  if (Array.isArray(saved?.confirmed)) {
    for (const id of saved.confirmed) if (valid.has(id)) confirmed.add(id);
  }
  const visited = new Set<number>();
  if (Array.isArray(saved?.visited)) {
    for (const id of saved.visited) if (valid.has(id) && !confirmed.has(id)) visited.add(id);
  }
  return { confirmed: [...confirmed], visited: [...visited], cursor };
}

function nextOpen(route: Route, start: number, skip: Set<number>) {
  for (let i = 0; i < route.points.length; i++) {
    const j = (start + i) % route.points.length;
    if (!skip.has(route.points[j].id)) return j;
  }
  return -1;
}

export function resume(route: Route, log: Ledger, reviewing = false): Step {
  const confirmed = new Set(log.confirmed), checked = new Set(log.visited);
  const collected: number[] = [], visited: number[] = [];
  for (const p of route.points) {
    if (confirmed.has(p.id)) collected.push(p.id);
    else if (checked.has(p.id)) visited.push(p.id);
  }
  const cursor = Math.max(route.points.findIndex(p => p.id === log.cursor[route.id]), 0);
  const next = nextOpen(route, cursor, new Set(reviewing ? collected : [...collected, ...visited]));
  return { index: next < 0 ? cursor : next, from: -1, collected, visited, reviewing };
}

// Optional entry point for players who are already out exploring. A fix is
// consumed here only, never passed to the tile service or saved as a waypoint.
export function nearestOpen(route: Route, step: Step, fix: Fix | null) {
  if (!fix || fix.score < .63 || fix.margin < .045) return -1;
  const skip = new Set(step.reviewing ? step.collected : [...step.collected, ...step.visited]);
  let index = -1, best = Infinity;
  route.points.forEach((p,i) => {
    if (skip.has(p.id)) return;
    const d = Math.hypot(fix.x-p.x,fix.y-p.y);
    if (d < best) { best = d; index = i; }
  });
  return index;
}

export function update(route: Route, step: Step, log: Ledger, action: Change | number) {
  const { points } = route;
  const confirmed = new Set(log.confirmed), visited = new Set(log.visited);
  let { index, reviewing } = step;
  const prev = index, id = points[prev].id;
  if (action === "reset") {
    for (const p of points) { confirmed.delete(p.id); visited.delete(p.id); }
    reviewing = false;
    index = 0;
  } else if (action === "review") {
    // Return to all unconfirmed points in this selection, without affecting other regions.
    reviewing = !reviewing;
    index = Math.max(0, nextOpen(route, 0, reviewing ? confirmed : new Set([...confirmed, ...visited])));
  } else if (action === "collect" || action === "visit") {
    if (action === "collect") { visited.delete(id); confirmed.add(id); }
    else if (!confirmed.has(id)) visited.add(id);
    const next = nextOpen(route, prev + 1, reviewing ? confirmed : new Set([...confirmed,...visited]));
    if (next >= 0) index = next;
  } else if (action === "undo") {
    confirmed.delete(id);
    visited.delete(id);
  } else if (action === "next") index = Math.min(points.length - 1, index + 1);
  else if (action === "previous") index = step.from >= 0 ? step.from : Math.max(0, index - 1);
  else if (Number.isInteger(action) && points[action]) index = action;
  const ledger = {confirmed:[...confirmed], visited:[...visited], cursor:{...log.cursor, [route.id]:points[index].id}};
  const progress = resume(route, ledger, reviewing);
  progress.index = index;
  // A point chosen from a menu is approached from its named landmark.
  progress.from = action === "visit" || action === "collect" || action === "next" ? prev : -1;
  return {ledger, progress};
}

// A visual fix is a horizontal observation only. Separate reaching a point from
// collecting it. Discontinuous frames, ambiguity and teleports reset the timer.
export class Arrival {
  private near?: { id: number; at: number; last: number; count: number; x: number; y: number };
  private lastVisit?: { x: number; y: number };
  reset() { this.near = undefined; this.lastVisit = undefined; }

  sample(target: Point, fix: Fix | null, now: number, dwell = 5): number | undefined {
    if (!fix || ![fix.score,fix.margin,fix.x,fix.y,now].every(Number.isFinite) ||
        fix.score < .63 || fix.margin < .045) {
      this.near = undefined;
      return;
    }
    if (this.lastVisit) {
      if (Math.hypot(fix.x-this.lastVisit.x,fix.y-this.lastVisit.y) < 5) return;
      this.lastVisit = undefined;
    }
    const radius = fix.span < 200 ? 6 : 9;
    const distance = Math.hypot(fix.x-target.x,fix.y-target.y);
    const n = this.near;
    if (!n || n.id !== target.id || now <= n.last || now - n.last > 1500 ||
        Math.hypot(n.x-fix.x,n.y-fix.y) > 14) {
      this.near = distance <= radius ? {id:target.id,at:now,last:now,count:1,x:fix.x,y:fix.y} : undefined;
      return this.near ? dwell : undefined;
    }
    const elapsed = now - n.at;
    const left = distance > radius + 3;
    this.near = left ? undefined : {...n, last:now, count:n.count+1, x:fix.x,y:fix.y};
    if (n.count >= 3 && (elapsed >= dwell*1000 || (left && n.last-n.at >= 1400))) {
      this.lastVisit = {x:fix.x, y:fix.y};
      this.near = undefined;
      return 0;
    }
    return left ? undefined : Math.max(1, Math.ceil(dwell - elapsed/1000));
  }
}
