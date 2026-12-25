import type { Point, Progress, Route } from "./routes";
import type { Fix } from "./vision";

export const reviewNotes = {
  water:"潜水或异色能力", terrain:"核对剧情地形", skip:"手动跳过", coop:"双人联机", day:"改日再查", key:"钥匙或道具",
  quest:"任务前置", path:"密道入口", height:"核对高差", challenge:"挑战重试",
  clearance:"赤沙石板权能", dream:"梦境或晴雨",
  barrier:"雷种子或结界", cycle:"白夜与常夜",
} as const;
export type ReviewNote = keyof typeof reviewNotes;
export function isReviewNote(note:unknown):note is ReviewNote {
  return typeof note==="string" && Object.prototype.hasOwnProperty.call(reviewNotes,note);
}
export type Ledger = {
  confirmed: number[]; visited: number[]; cursor: Record<string, number>;
  reasons?: Record<number, ReviewNote>;
};

// The public atlas includes four second icons for nursery spirits and
// thirteen before/after quest locations. Keep original IDs for cursors,
// anchors and video scripts. Only progress is shared by the same reward.
const atlasAliases=new Map<number,number>([
  [96886,530],[96887,1118],[96888,85637],[96889,1115],
  [53982,53984],[95633,54078],[54138,54079],[54132,54133],[54136,54137],[54165,54164],
  [56335,56337],[56336,56338],[98638,56351],[56350,56353],[98971,56354],[98998,98999],
  [72095,72094],
]);
export const ledgerId=(id:number)=>atlasAliases.get(id) ?? id;

// A note only describes an outstanding map ID. Never resurrect it after a
// retry, correction, shared-route reset or a later automatic visit.
function pendingNotes(source: Ledger["reasons"], pending: Set<number>) {
  if (!source || typeof source !== "object" || Array.isArray(source)) return {};
  const reasons: NonNullable<Ledger["reasons"]> = {};
  for (const [key, note] of Object.entries(source)) {
    const id=ledgerId(Number(key));
    if (pending.has(id) && isReviewNote(note) && (!reasons[id] || id===Number(key)))
      reasons[id] = note;
  }
  return Object.keys(reasons).length ? {reasons} : {};
}
export type Step = Progress & {
  visited: number[]; from: number; countdown?: number; reviewing?: boolean;
  returnTo?: number; ahead?: number[];
};
export type Change = "collect" | "visit" | "undo" | "previous" | "next" | "reset" | "review" | "retry";

// Store IDs, never map positions, screen pixels or a claim of opened chests based on GPS.
export function migrate(all: Route[], saved?: Partial<Ledger>, legacy?: Record<string, Progress>): Ledger {
  const valid = new Set<number>();
  const confirmed = new Set<number>();
  const cursor: Record<string, number> = Object.create(null);
  for (const route of all) {
    for (const p of route.points) valid.add(ledgerId(p.id));
    const old = saved ? undefined : legacy?.[route.id];
    if (old && Array.isArray(old.collected)) {
      const ids = new Set(old.collected);
      for (const point of route.points) if (ids.has(point.id)) confirmed.add(ledgerId(point.id));
    }
    const id = old && Number.isInteger(old.index) ? route.points[old.index]?.id : saved?.cursor?.[route.id];
    if (id && route.points.some(p => p.id === id)) cursor[route.id] = id;
  }
  if (Array.isArray(saved?.confirmed)) {
    for (const id of saved.confirmed.map(ledgerId)) if (valid.has(id)) confirmed.add(id);
  }
  const visited = new Set<number>();
  if (Array.isArray(saved?.visited)) {
    for (const id of saved.visited.map(ledgerId)) if (valid.has(id) && !confirmed.has(id)) visited.add(id);
  }
  return { confirmed: [...confirmed], visited: [...visited], cursor, ...pendingNotes(saved?.reasons,visited) };
}

function nextOpen(route: Route, start: number, skip: Set<number>) {
  for (let i = 0; i < route.points.length; i++) {
    const j = (start + i) % route.points.length;
    if (!skip.has(ledgerId(route.points[j].id))) return j;
  }
  return -1;
}

// A review only visits actual pending observations. Never mix in targets the
// player has yet to approach, or replace their ongoing route's resume point.
function reviewIndex(route: Route, ids: Set<number>, start: number, direction = 1) {
  const total = route.points.length;
  for (let i=0; i<total; ++i) {
    const j = (start+direction*i+total)%total;
    if (ids.has(ledgerId(route.points[j].id))) return j;
  }
  return -1;
}

export function resume(route: Route, log: Ledger, reviewing = false): Step {
  const confirmed = new Set(log.confirmed), checked = new Set(log.visited);
  const collected: number[] = [], visited: number[] = [];
  for (const p of route.points) {
    const key=ledgerId(p.id);
    if (confirmed.has(key)) collected.push(p.id);
    else if (checked.has(key)) visited.push(p.id);
  }
  const cursor = Math.max(route.points.findIndex(p => p.id === log.cursor[route.id]), 0);
  const next = nextOpen(route, cursor, new Set([...collected, ...visited].map(ledgerId)));
  const index = next < 0 ? cursor : next;
  if (reviewing && visited.length) {
    return {index:reviewIndex(route,checked,0),returnTo:index,from:-1,collected,visited,reviewing};
  }
  return { index, from: -1, collected, visited, reviewing:false };
}

export function reliable(fix: Fix | null | undefined): fix is Fix {
  return !!fix && [fix.x,fix.y,fix.span,fix.score,fix.margin].every(Number.isFinite) &&
    fix.span > 0 && fix.score >= .63 && fix.margin >= .045;
}

// Optional entry point for players who are already out exploring. A fix is
// consumed here only, never passed to the tile service or saved as a waypoint.
export function nearestOpen(route: Route, step: Step, fix: Fix | null) {
  if (!reliable(fix)) return -1;
  const seen = new Set(step.visited);
  const collected = new Set(step.collected);
  let index = -1, best = Infinity;
  route.points.forEach((p,i) => {
    if (collected.has(p.id) || seen.has(p.id) !== !!step.reviewing) return;
    const d = Math.hypot(fix.x-p.x,fix.y-p.y);
    if (d < best) { best = d; index = i; }
  });
  return index;
}

// A leg is chosen once, using public point coordinates. Keep following it
// through turns and small detours. Changing floors costs more than a short walk.
export function upcoming(route: Route, step: Step, nearby: boolean, count = 4) {
  const skip = new Set([...step.collected, ...step.visited, route.points[step.index].id].map(ledgerId));
  const pending = new Set(step.visited.map(ledgerId));
  const result: number[] = [];
  let last = step.index;
  while (result.length < count) {
    if (step.reviewing) pending.delete(ledgerId(route.points[last].id));
    let next = step.reviewing ? reviewIndex(route,pending,last+1) : nextOpen(route,last+1,skip);
    if (next < 0) break;
    if (nearby && !step.reviewing) {
      const origin = route.points[last] as Point & {layer?:number};
      const cost = (p:Point & {layer?:number}) => Math.hypot(p.x-origin.x,p.y-origin.y) +
        (p.layer===origin.layer ? 0 : 120);
      let best=cost(route.points[next]) - 6; // Prefer the curated path on near ties.
      route.points.forEach((point,i) => {
        if (skip.has(ledgerId(point.id))) return;
        const score=cost(point);
        if (score < best) { next=i; best=score; }
      });
    }
    result.push(next);
    skip.add(ledgerId(route.points[next].id));
    last=next;
  }
  return result;
}

export function update(route: Route, step: Step, log: Ledger, action: Change | number, nearby = false, note?: ReviewNote) {
  const { points } = route;
  const confirmed = new Set(log.confirmed), visited = new Set(log.visited);
  let { index, reviewing, returnTo } = step;
  const prev = index, id = ledgerId(points[prev].id);
  const exitReview = () => {
    reviewing = false;
    const start = returnTo ?? prev;
    const next = nextOpen(route,start,new Set([...confirmed,...visited]));
    index = next < 0 ? start : next;
    returnTo = undefined;
  };
  if (action === "reset") {
    for (const p of points) { confirmed.delete(ledgerId(p.id)); visited.delete(ledgerId(p.id)); }
    reviewing = false;
    index = 0;
  } else if (action === "review") {
    if (reviewing) exitReview();
    else if (step.visited.length) {
      returnTo = index;
      reviewing = true;
      index = reviewIndex(route,visited,0);
    }
  } else if (action === "collect" || action === "visit") {
    if (action === "collect") { visited.delete(id); confirmed.add(id); }
    else if (!confirmed.has(id)) visited.add(id);
    if (reviewing) {
      const next = reviewIndex(route,visited,prev+1);
      if (next < 0) exitReview();
      else index=next;
    } else index=upcoming(route,step,nearby,1)[0] ?? prev;
  } else if (action === "undo") {
    confirmed.delete(id);
    visited.delete(id);
  } else if (action === "retry") {
    visited.delete(id);
    reviewing=false;
  } else if (action === "next") index = upcoming(route,step,nearby,1)[0] ?? index;
  else if (action === "previous") index = reviewing ? reviewIndex(route,visited,index-1,-1)
    : step.from >= 0 ? step.from : Math.max(0, index - 1);
  else if (Number.isInteger(action) && points[action]) {
    index = action;
    if (!visited.has(ledgerId(points[index].id))) reviewing=false;
  }
  const resumeAt = reviewing ? returnTo ?? index : index;
  const reasons=action==="visit" && note && !log.reasons?.[id] ? {...log.reasons,[id]:note} : log.reasons;
  const ledger:Ledger = {confirmed:[...confirmed], visited:[...visited], cursor:{...log.cursor, [route.id]:points[resumeAt].id},
    ...pendingNotes(reasons,visited)};
  const progress = resume(route, ledger, reviewing);
  progress.index = index;
  if (progress.reviewing) progress.returnTo = returnTo;
  // A point chosen from a menu is approached from its named landmark.
  progress.from = !step.reviewing && index !== prev &&
    (action === "visit" || action === "collect" || action === "next") ? prev : -1;
  return {ledger, progress};
}

export function correctVisit(route:Route, step:Step, log:Ledger, previous:number, undo:boolean) {
  const raw=route.points[previous]?.id;
  if (!raw || !step.visited.includes(raw) || step.reviewing) return;
  const id=ledgerId(raw);
  if (!log.visited.includes(id)) return;
  const index=undo ? previous : step.index;
  const visited=log.visited.filter(p=>p!==id);
  const ledger:Ledger={
    visited,...pendingNotes(log.reasons,new Set(visited)),
    confirmed:undo ? log.confirmed : [...log.confirmed,id],
    cursor:{...log.cursor,[route.id]:route.points[index].id},
  };
  const progress=resume(route,ledger);
  progress.index=index;
  progress.from=undo ? -1 : step.from;
  return {ledger,progress};
}

// Do not change the user's goal just because another target happens to
// become closer along the way. Only acquire at the start or after a large
// discontinuity, and only with a short sequence of agreeing fixes.
export class NearbyStart {
  private last?: {x:number;y:number};
  private sampleAt?: {x:number;y:number; time:number; count:number};
  private held = false;
  reset() { this.last = this.sampleAt = undefined; this.held = false; }
  pin() { this.sampleAt=undefined; this.held=true; }
  nextLeg() { this.held=false; this.sampleAt=undefined; }
  sample(route:Route, step:Step, fix:Fix | null, now:number): number | null {
    if (step.reviewing || !reliable(fix) || fix.score < .66 || fix.margin < .065) {
      this.sampleAt=undefined;
      return null;
    }
    const {x,y}=fix;
    if (this.held || (this.last && Math.hypot(x-this.last.x,y-this.last.y) < 220)) {
      this.last={x,y};
      this.sampleAt=undefined;
      return null;
    }
    const p=this.sampleAt;
    const count=p && now>p.time && now-p.time<=1500 && Math.hypot(x-p.x,y-p.y)<15 ? p.count+1 : 1;
    this.sampleAt={x,y,count,time:now};
    if (count < 3) return null;
    const candidate=nearestOpen(route,step,fix);
    const dist = (i:number) => Math.hypot(route.points[i].x-x,route.points[i].y-y);
    this.sampleAt=undefined;
    const first=!this.last;
    this.last={x,y};
    if (candidate < 0 || candidate === step.index || dist(candidate)>220) return null;
    // Landing at the recommended anchor shouldn't steal a nearby selected stop.
    if (!first && dist(step.index)<dist(candidate)+90) return null;
    return candidate;
  }
}

// A visual fix is a horizontal observation only. Separate reaching a point from
// collecting it. Discontinuous frames, ambiguity and teleports reset the timer.
export class Arrival {
  private near?: { id: number; at: number; last: number; count: number; x: number; y: number; inside:number; closest:number };
  private lastVisit?: { x: number; y: number };
  reset() { this.near = undefined; this.lastVisit = undefined; }
  hold(fix:Fix | null | undefined) {
    this.near=undefined;
    this.lastVisit=reliable(fix) ? {x:fix.x,y:fix.y} : undefined;
  }

  sample(target: Point, fix: Fix | null, now: number, dwell = 5): number | undefined {
    if (!reliable(fix) || !Number.isFinite(now)) {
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
      this.near = distance <= radius ? {id:target.id,at:now,last:now,count:1,x:fix.x,y:fix.y,inside:now,closest:distance} : undefined;
      return this.near ? dwell : undefined;
    }
    const elapsed = now - n.at;
    const left = distance > radius + 3;
    const inside = distance <= radius ? now : n.inside;
    this.near = left || now-inside>900 ? undefined : {
      ...n, last:now, count:n.count+1, x:fix.x,y:fix.y, inside, closest:Math.min(n.closest,distance),
    };
    // The outer ring absorbs small oscillations only. Hovering outside it
    // must not complete a stop. An early departure requires a close approach.
    const departed = left && n.closest<=radius*.7 && n.inside-n.at>=1400;
    if (n.count >= 3 && ((inside===now && elapsed >= dwell*1000) || departed)) {
      this.lastVisit = {x:fix.x, y:fix.y};
      this.near = undefined;
      return 0;
    }
    return this.near ? Math.max(1, Math.ceil(dwell - elapsed/1000)) : undefined;
  }
}
