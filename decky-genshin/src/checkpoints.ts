import type { Step } from "./journey";
import type { Point, Route } from "./routes";
import type { Fix, XY } from "./vision";

// Intermediate instructions never enter the atlas ledger. A return to the
// same coordinates after another action is identified by its ordinal.
export type Via = XY & { name: string; tip: string; checkpointName?: string; warpPin?: XY; portalCue?: string; requireCrossing?: boolean; t?: number; manual?: boolean; neededFor?: number[]; mode?: "walk" | "glide" | "teleport" | "portal" };
export type RetiredDetour = { entrance: string; stop: Via };
type ScriptPoint = Point & {
  anchor?: XY;
  sectionId?: string;
  script?: { pickupAfter?: number; no: string; checkpointNo?: string; t?: number; tip: string; field?: "check" | "collect"; via?: readonly Via[]; viaFrom?: number; viaStart?: number; entrance?: string; walkStage?: number; retiredDetour?: RetiredDetour };
};

export type Checkpoint = {
  // Reopening a detour protects the walk's current cursor, not a saved copy of it.
  borrowed?: true;
  route: string; id: number; via: number; at: number; x?: number; y?: number; signature?: string; viaFrom?: number; viaStart?: number;
};
export type CheckpointData = { latest: Checkpoint[]; history: Checkpoint[] };
export type CheckpointState = {
  via: Via | null; index: number; total: number;
  frozen: boolean; advanced: boolean; changed: boolean; status: string; last?: Checkpoint;
  rewardOnly?: boolean; confirmTransfer?: boolean;
};

// Keep the last action for each guided section and both continuous routes.
const MAX_ROUTES = 256, MAX_HISTORY = 10, MAX_VIA = 256;
const transportRadius=14;
const validTime = (n: number) => Number.isSafeInteger(n) && n >= 0;
const coord = (n: number | undefined): n is number => typeof n === "number" && Number.isFinite(n) && Math.abs(n) <= 30000;
const distance = (a: XY, b: XY) => Math.hypot(a.x - b.x, a.y - b.y);
const located = (point?: Checkpoint): point is Checkpoint & XY => !!point && coord(point.x) && coord(point.y);

export function validRecord(source: unknown): Checkpoint | undefined {
  if (!source || typeof source !== "object") return;
  const c = source as Checkpoint;
  if (typeof c.route !== "string" || !c.route || c.route.length > 128 || /[\x00-\x1f]/.test(c.route)
      || !Number.isSafeInteger(c.id) || c.id <= 0 || !Number.isInteger(c.via) || c.via < 0 || c.via > MAX_VIA
      || !validTime(c.at)) return;
  const result: Checkpoint = { route:c.route, id:c.id, via:c.via, at:c.at };
  if (c.borrowed===true) result.borrowed=true;
  if (located(c)) { result.x=c.x; result.y=c.y; }
  if (c.viaFrom!==undefined && Number.isSafeInteger(c.viaFrom) && c.viaFrom>0) result.viaFrom=c.viaFrom;
  if (result.viaFrom && c.viaStart!==undefined && Number.isInteger(c.viaStart) && c.viaStart>0 && c.viaStart<=MAX_VIA) {
    result.viaStart=c.viaStart;
  }
  if (typeof c.signature === "string" && /^[a-f0-9]{8}$/.test(c.signature)) result.signature=c.signature;
  return result;
}

const sameStage = (a: Checkpoint, b: Checkpoint) =>
  a.route === b.route && a.id === b.id && a.via === b.via && a.viaFrom === b.viaFrom && a.viaStart === b.viaStart && a.signature === b.signature;
const sameRecord = (a: Checkpoint, b: Checkpoint) => sameStage(a,b) && a.borrowed===b.borrowed && a.at === b.at && a.x === b.x && a.y === b.y;

function clean(source: unknown, perRoute: boolean) {
  const out: Checkpoint[] = [];
  const limit = perRoute ? MAX_ROUTES : MAX_HISTORY;
  if (Array.isArray(source)) for (const item of source.slice(0, limit * 2)) {
    const c = validRecord(item);
    if (c && !out.some(p => perRoute ? p.route === c.route : sameStage(p,c))) out.push(c);
    if (out.length === limit) break;
  }
  return out;
}

// This is a local revision check, not an authentication token. An edited or
// reordered chapter must not reinterpret the old via index as a different task.
function revision(point: ScriptPoint) {
  if (!point.script) return undefined;
  // A normal step inside an Inazuma cave has no local via. Its entrance
  // may still have moved since the last version. An inherited approach
  // already includes the full waypoint geometry in its own signature.
  const {entrance,via}=point.script;
  const no=point.script.checkpointNo ?? point.script.no;
  const label=entrance && !via?.length ? [no,entrance] : no;
  const text = JSON.stringify([point.x, point.y, label,
    point.script.via?.map(p => {
      // Save the identity of the waypoint, independent of its observed spawn offset.
      const pin=p.mode==="teleport" && p.warpPin ? p.warpPin : p;
      return [pin.x,pin.y,p.mode,p.checkpointName ?? p.name];
    })]);
  let hash = 2166136261;
  for (let i=0; i<text.length; ++i) hash = Math.imul(hash ^ text.charCodeAt(i), 16777619);
  return (hash >>> 0).toString(16).padStart(8,"0");
}

export { revision as checkpointRevision };

export function matchesApproach(point:ScriptPoint, c:Checkpoint) {
  return point.id===c.id && revision(point)===c.signature &&
    point.script?.viaFrom===c.viaFrom && point.script?.viaStart===c.viaStart &&
    c.via <= (point.script?.via?.length ?? 0);
}

// Sumeru uses one explicit surface/cave approach for the entire floor.
// Other regions can interleave unrelated tasks or change puzzle order
// behind the same doorway. Keep their existing restart rule.
function sharedEntrance(point:ScriptPoint,v:Via) {
  return !!point.sectionId && (point.script?.pickupAfter!==undefined || /^guide:(蒙德|须弥|枫丹|旧日之海|纳塔|远古圣山|挪德卡莱|霜月|至冬|空之神殿):field:/.test(point.sectionId)) &&
    v.mode==="walk" && v.neededFor?.includes(point.id);
}

export function alignCheckpoint(point: ScriptPoint, c: Checkpoint): Checkpoint {
  if (matchesApproach(point,c)) return c;
  const signature = revision(point);
  const {viaFrom,viaStart,via,field}=point.script ?? {};
  // A section can change its leading marker without moving the entrance.
  // Rebind the lender only when the target, number and *entire* path of
  // named coordinates match. Never transfer a partial skip or a reward.
  if (field && point.id===c.id && signature===c.signature && !viaStart && !c.viaStart &&
      via?.[0]?.mode==="teleport" && c.via>0 && c.via<=via.length &&
      via.every((v,i)=>v.t==null && (!i || sharedEntrance(point,v))))
    return {...c,viaFrom};
  // A section split can retire a side errand after a warp. Only restore
  // that warp when the former approach can be reproduced exactly. Never
  // carry credit across a new door, transfer, or collectible.
  const old=point.script?.retiredDetour;
  let stage=0;
  if (old && field && point.id===c.id && !viaStart && via?.length===1 &&
      via[0].mode==="teleport" && via[0].t==null && old.stop.mode==="walk" && old.stop.t==null) {
    const prior=(steps:Via[])=>revision({...point,script:{...point.script!,entrance:old.entrance,via:steps}});
    const start=c.viaStart ?? 0;
    const steps=[via[0],old.stop].slice(start);
    // An ordinary arrival inside the old section had no approach. A
    // skipped first point could also leave just the errand to do.
    if ((!start && !c.viaFrom && !c.via && c.signature===prior([])) ||
        (start<=1 && start+c.via>0 && c.via<=steps.length && c.signature===prior(steps))) stage=1;
  }
  return { route:c.route, id:point.id, via:stage, at:c.at, signature, viaFrom, viaStart, ...(c.borrowed && {borrowed:true}) };
}

function corridor(p: XY, a: XY, b: XY, transport: boolean) {
  // A warp goes from A to B without visiting the intervening terrain.
  if (transport) return Math.min(distance(p,a),distance(p,b));
  const dx=b.x-a.x, dy=b.y-a.y;
  const t=Math.max(0,Math.min(1,((p.x-a.x)*dx+(p.y-a.y)*dy)/(dx*dx+dy*dy || 1)));
  return Math.hypot(p.x-a.x-t*dx,p.y-a.y-t*dy);
}

type Reading = XY & { at: number; span: number; count: number; since: number; inside?: number };
type Session = {
  route: string; id: number; index: number; signature?: string;
  frozen: boolean; reading?: Reading; hold?: XY;
};

export class Checkpoints {
  private saved: CheckpointData;
  private live?: Session;

  private readonly borrowedRoute?:()=>string|undefined;
  constructor(saved?: unknown, borrowedRoute?:()=>string|undefined) {
    this.borrowedRoute=borrowedRoute;
    const data = saved as Partial<CheckpointData> | undefined;
    this.saved = { latest:clean(data?.latest,true), history:clean(data?.history,false) };
  }

  get data() { return this.saved; }
  get history() { return this.saved.history; }

  // Resolve old action numbers before displaying names or position flags.
  // Several obsolete stages may now all lead to the same first action.
  alignedHistory<T extends ScriptPoint>(lookup: (mark: Checkpoint) => T | undefined) {
    const items: { mark: Checkpoint; point: T }[] = [];
    for (const saved of this.history) {
      const point=lookup(saved);
      if (!point) continue;
      const mark=alignCheckpoint(point,saved);
      if (!items.some(item=>sameStage(item.mark,mark))) items.push({mark,point});
    }
    return items;
  }

  latest(route: Route): Checkpoint | undefined {
    const last = this.saved.latest.find(p => p.route === route.id);
    if (!last) return;
    const point = route.points.find(p => p.id === last.id);
    return point ? alignCheckpoint(point,last) : undefined;
  }

  private put(input: Checkpoint) {
    const c=validRecord(input);
    if (!c) return false;
    if (this.borrowedRoute?.()===c.route) c.borrowed=true;
    else delete c.borrowed;
    // Replace both arrays, so queued asynchronous saves keep their own snapshot.
    this.saved = {
      latest:[c,...this.saved.latest.filter(p => p.route !== c.route)].slice(0,MAX_ROUTES),
      history:[c,...this.saved.history.filter(p => !sameStage(p,c))].slice(0,MAX_HISTORY),
    };
    return true;
  }

  current(route: Route, step: Step): CheckpointState {
    const point: ScriptPoint | undefined = route.points[step.index];
    // A pending marker is reviewed at its reward even outside the review
    // list (e.g. the final skip). Never replay an unfinished warp on confirm.
    // Older callers only supply the cursor when rebuilding a checkpoint.
    if (!point || step.reviewing || step.visited?.includes(point.id)) {
      const total=point?.script?.via?.length ?? 0;
      return {via:null,index:total,total,frozen:false,advanced:false,changed:false,status:"",rewardOnly:true};
    }
    const record = this.saved.latest.find(p => p.route === route.id);
    const last = record?.id === point.id ? alignCheckpoint(point,record) : undefined;
    const index = last?.via ?? 0;
    const steps=point.script?.via ?? [];
    const via=steps[index] ?? null;
    const frozen = !!this.live && this.live.route===route.id && this.live.id===point.id &&
      this.live.index===index && this.live.signature===revision(point) && this.live.frozen;
    const status = frozen ? "偏离路线，已保留断点" : via ? "途经 "+(index+1)+"/"+steps.length : "";
    // A 2D fix can belong to either floor where the transfer zones
    // overlap. Even fast tracking cannot establish that the player crossed.
    const prior=steps[index-1];
    const confirmTransfer=via?.mode==="portal" && !!via.manual && (!!via.requireCrossing || (!!prior && distance(prior,via)<=2*transportRadius));
    return {via,index,total:steps.length,frozen,advanced:false,changed:false,status,last,confirmTransfer};
  }

  private session(route: Route, point: ScriptPoint, index: number): Session {
    const signature=revision(point);
    const live=this.live;
    if (live && live.route===route.id && live.id===point.id && live.index===index && live.signature===signature) return live;
    const fresh: Session = {route:route.id,id:point.id,index,signature,frozen:false};
    // Do not skip stacked instructions just because the panel was closed
    // and restored while still at the previous stop.
    const prior=point.script?.via?.[index-1], next=point.script?.via?.[index];
    const last=this.saved.latest.find(c => c.route===route.id);
    if (prior && next && distance(prior,next)<5 && located(last) && last.id===point.id &&
        last.signature===signature && last.via===index && distance(last,prior)<=14) {
      fresh.hold={x:last.x,y:last.y};
    }
    this.live=fresh;
    return fresh;
  }

  focus(route: Route, step: Step, now: number) {
    const state=this.current(route,step);
    if (state.rewardOnly) { this.pause(); return state; }
    const point:ScriptPoint=route.points[step.index];
    const live=this.session(route,point,state.index);
    const old=this.saved.latest.find(p => p.route===route.id);
    // Rebind the current step on upgrades from saves without a loan flag.
    if (state.last && old && sameStage(old,state.last) && !!old.borrowed===(this.borrowedRoute?.()===route.id)) {
      // Re-entering a chart can resume exactly the same step. Remember which
      // chart is active without fabricating a new visit or location.
      if (route.id.endsWith(":collect") && this.saved.latest[0]!==old)
        this.saved={...this.saved,latest:[old,...this.saved.latest.filter(c=>c!==old)]};
      return state;
    }
    const changed=this.put(state.last ? {...state.last,at:now} :
      {route:route.id,id:point.id,via:state.index,at:now,signature:live.signature,viaFrom:point.script?.viaFrom,viaStart:point.script?.viaStart});
    return {...this.current(route,step),changed};
  }

  pause() {
    if (this.live) this.live.reading=undefined;
  }

  resume(route: Route, step: Step) {
    const state=this.current(route,step);
    if (!state.rewardOnly) {
      const live=this.session(route,route.points[step.index],state.index);
      live.frozen=false;
      live.reading=undefined;
    }
    return this.current(route,step);
  }

  private transition(route: Route, step: Step, index: number, now: number, fix?: XY) {
    const point:ScriptPoint=route.points[step.index];
    const record: Checkpoint={route:route.id,id:point.id,via:index,at:now,signature:revision(point),viaFrom:point.script?.viaFrom,viaStart:point.script?.viaStart};
    if (fix) { record.x=fix.x; record.y=fix.y; }
    // Going back before the joined leg puts the player on the regular
    // approach. The next traversal must start at its real waypoint again.
    if (point.script?.walkStage!==undefined && index<point.script.walkStage) delete record.viaFrom;
    if (!this.put(record)) return this.current(route,step);
    const live=this.session(route,point,index);
    if (fix) live.hold={x:fix.x,y:fix.y};
    return {...this.current(route,step),advanced:true,changed:true};
  }

  shift(route: Route, step: Step, delta: 1 | -1, now: number) {
    const state=this.current(route,step);
    const index=state.index+delta;
    if (state.rewardOnly || (delta!==1 && delta!==-1) || index<0 || index>state.total) return state;
    return this.transition(route,step,index,now,located(state.last) ? state.last : undefined);
  }

  sample(route: Route, step: Step, fix: Fix | null, now: number, auto = true, careful = true, fast = false): CheckpointState {
    const state=this.current(route,step);
    const point: ScriptPoint | undefined=route.points[step.index];
    if (!point || state.rewardOnly || !fix || !validTime(now) || !coord(fix.x) || !coord(fix.y)
      || ![fix.score,fix.margin,fix.span].every(Number.isFinite) || fix.span<=0 || fix.score<.63 || fix.margin<.045) {
      this.pause();
      return state;
    }
    const live=this.session(route,point,state.index);
    const target=state.via ?? point;
    const prior: ScriptPoint | undefined=route.points[step.index-1];
    const walkStart=point.script?.walkStage===state.index && prior?.id===point.script.viaFrom ? prior : undefined;
    const from=walkStart ?? point.script?.via?.[state.index-1] ??
      (prior?.sectionId===point.sectionId || prior?.id===point.script?.viaFrom ? prior : undefined) ?? point.anchor ?? route.start;
    const transport=state.via?.mode==="teleport" || state.via?.mode==="portal";
    const deviation=corridor(fix,from,target,transport);
    const width=fix.span<200 ? 36 : 64;
    if (point.script && deviation>width) {
      live.frozen=true;
      this.pause();
      return this.current(route,step);
    }
    const last=live.reading;
    const stable=last && now>last.at && now-last.at<=1500 &&
      Math.abs(fix.span/last.span-1)<.14 && distance(fix,last)<=16;
    const radius=transport ? transportRadius : state.via?.mode==="glide" ? 12 : fix.span<200 ? 6 : 9;
    const close=!!state.via && distance(fix,target)<=radius;
    const reading: Reading={
      x:fix.x,y:fix.y,at:now,span:fix.span,
      count:stable ? last.count+1 : 1,
      since:stable ? last.since : now,
      inside:close ? (stable ? last.inside ?? now : now) : undefined,
    };
    live.reading=reading;
    if (live.frozen && deviation>width*.65) {
      live.reading=undefined;
      return state;
    }
    if (live.hold && distance(fix,live.hold)>=5) live.hold=undefined;
    // A single high score after a map loading screen is not a checkpoint.
    const settle = fast && state.via ? 280 : 550;
    if (reading.count<3 || now-reading.since<settle) return state;
    live.frozen=false;
    if (auto && !state.confirmTransfer && !(careful && state.via?.manual) && !live.hold && reading.inside!==undefined && now-reading.inside>=settle) {
      return this.transition(route,step,state.index+1,now,fix);
    }
    const previous=state.last;
    if (deviation<=width*.65 && (!located(previous) ||
        (now-previous.at>=5000 && distance(fix,previous)>=8))) {
      const changed=this.put({route:route.id,id:point.id,via:state.index,at:now,
        signature:live.signature,viaFrom:point.script?.viaFrom,viaStart:point.script?.viaStart,x:fix.x,y:fix.y});
      return {...this.current(route,step),changed};
    }
    return this.current(route,step);
  }

  // Validate before switching walks. Writing here would replace the very
  // checkpoint the caller is about to put aside for a temporary detour.
  findBookmark(route: Route, checkpoint: Checkpoint) {
    const c=validRecord(checkpoint);
    if (!c || c.route!==route.id) return null;
    const index=route.points.findIndex(p => p.id===c.id);
    if (index<0) return null;
    const point=route.points[index];
    if (![...this.saved.latest,...this.saved.history].some(p =>
      p.route===route.id && p.id===c.id && (sameRecord(p,c) || sameRecord(alignCheckpoint(point,p),c)))) return null;
    return {index,mark:alignCheckpoint(point,c)};
  }

  restore(route: Route, checkpoint: Checkpoint, now: number): number | null {
    const entry=this.findBookmark(route,checkpoint);
    if (!entry || !validTime(now)) return null;
    this.restoreTask(route,entry.mark,now);
    return entry.index;
  }

  // The user explicitly pinned this step. It can outlive all ten history
  // entries. Validate its route, target and current action layout again.
  restoreTask(route:Route, pinned:Checkpoint, now:number) {
    const saved=validRecord(pinned);
    const point=route.points.find(p=>p.id===saved?.id);
    if (!point || !saved || saved.route!==route.id || !validTime(now)) return;
    this.put({...alignCheckpoint(point,saved),at:now});
    this.live=undefined;
  }

  remove(checkpoint: Checkpoint) {
    const c=validRecord(checkpoint);
    if (!c || ![...this.saved.latest,...this.saved.history].some(p => sameRecord(p,c))) return;
    this.saved = {
      latest:this.saved.latest.filter(p => !sameRecord(p,c)),
      history:this.saved.history.filter(p => !sameRecord(p,c)),
    };
    if (this.live?.route===c.route && this.live.id===c.id && this.live.index===c.via) this.live=undefined;
  }

  // The player explicitly chose to stay beside a linked field marker. Store
  // the local stage so reloading here won't send them back to a waypoint.
  // Never bypass a scripted reward or a non-field action.
  startOnSite(route:Route, index:number, now:number, stage?:number) {
    const point:ScriptPoint=route.points[index];
    const script=point?.script;
    if (!script?.field) return;
    const total=script.via?.length ?? 0;
    if (stage!==undefined && (!Number.isInteger(stage) || stage<0 || stage>total)) return;
    // A portal ahead must still be traversed. Only the prefix being
    // bypassed needs to consist exclusively of shared walking steps.
    // The scripted arrival above a portal proves it was already traversed.
    // A manual on-site return cannot make that assumption.
    const crossed=stage!==undefined && script.walkStage===stage && !!script.viaFrom &&
      /^guide:(纳塔|远古圣山|挪德卡莱|霜月|至冬|空之神殿):field:/.test(point.sectionId ?? "");
    if (script.via?.slice(0,stage ?? total).some(v=>v.t!=null ||
        (!(crossed && v.mode==="portal" && v.neededFor?.includes(point.id)) &&
        (v.mode!=="teleport" && v.name!=="洞口" && v.name!=="蛇回捷径" && !sharedEntrance(point,v))))) return;
    this.put({route:route.id,id:point.id,via:stage ?? total,at:now,signature:revision(point),viaFrom:script.viaFrom});
    this.live=undefined;
  }

  // Retry rebuilds the approach from the beginning, including a warp
  // inherited from another marker. Keep explicit bookmarks and other walks.
  restartPoint(route: Route, id: number) {
    const matches=(p: {route:string;id:number})=>p.route===route.id && p.id===id;
    this.saved={...this.saved,latest:this.saved.latest.filter(p=>!matches(p))};
    if (this.live && matches(this.live)) this.live=undefined;
  }

  clear(route: Route) {
    this.saved = {
      latest:this.saved.latest.filter(p => p.route!==route.id),
      history:this.saved.history.filter(p => p.route!==route.id),
    };
    if (this.live?.route===route.id) this.live=undefined;
  }
}
