import { callable } from "@decky/api";
import { estimateHeading } from "./heading";
import { reliable } from "./journey";
import { chartFor, chartForArea, type Chart, type NavigationFrame } from "./hud";
import { cropWindow, locateAmong, Locator, Lock, publicCells, referenceAreas, sampleIndices, type Fix, type Area, type Calibration, type XY } from "./vision";
import type { Route } from "./routes";

type Frame = { ok: false; error: string } | {
  ok: true; screen_width: number; screen_height: number; rgb?: string; token?: string; grid?: [number,number];
};
const capture = callable<[ReturnType<typeof cropWindow> & {samples?:string;pace?:"watch"|"turn"}, number?], Frame>("capture_minimap");
const stop = callable<[], void>("stop_capture");
const cachedRegions = callable<[[number,number][], number?],number[]>("cached_regions");

const indices=sampleIndices();
// Terrain uses 3×3 neighbourhoods at radius >=18 and texture checks
// at radius >=24. A change strictly inside 16px can only affect heading.
const terrainMask=Uint8Array.from(indices,p=>
  (p%160-80)**2+(Math.floor(p/160)-80)**2>=16*16 ? 1 : 0);
// Map repeated detector pixels to their first appearance on the wire.
// The cache contains only offsets, never pixels. Larger grids need no remap.
let remap: {w:number;h:number;size:number;offsets:Uint16Array}|undefined;
function sampleLayout([w,h]:[number,number]) {
  if (remap && w===remap.w && h===remap.h) return remap;
  if (![w,h].every(n=>Number.isInteger(n) && n>=1 && n<=160)) throw Error("取景尺寸无效");
  const slots=new Uint16Array(w*h), offsets=new Uint16Array(indices.length);
  let size=0;
  for (let i=0; i<indices.length; ++i) {
    const x=indices[i]%160, y=Math.floor(indices[i]/160);
    const k=Math.floor((y+.5)*h/160)*w+Math.floor((x+.5)*w/160);
    if(!slots[k]) slots[k]=++size;
    offsets[i]=3*(slots[k]-1);
  }
  return remap={w,h,size,offsets};
}

function unpack(rgb: string, sparse: boolean, pixels: Uint8ClampedArray, grid?:[number,number], compare=false) {
  const raw = atob(rgb);
  const plan=sparse && grid ? sampleLayout(grid) : undefined;
  const count=sparse ? indices.length : 160*160;
  if (raw.length !== (plan?.size ?? count)*3) throw Error("小地图数据不完整");
  for (let i=0; i<count; ++i) {
    const s=plan ? plan.offsets[i] : i*3;
    const d=(sparse ? indices[i] : i)*4;
    const r=raw.charCodeAt(s), g=raw.charCodeAt(s+1), b=raw.charCodeAt(s+2);
    if(compare && terrainMask[i] && (pixels[d]!==r || pixels[d+1]!==g || pixels[d+2]!==b))
      compare=false;
    pixels[d] = r;
    pixels[d+1] = g;
    pixels[d+2] = b;
    pixels[d+3] = 255;
  }
  return compare;
}

// No terrain-only direction when a menu, loading screen or cutscene replaces the HUD.
function pointerVisible(pixels: Uint8ClampedArray) {
  let blue = 0, core = 0;
  for (let y=70; y<90; y++) for (let x=70; x<90; x++) {
    const i = (y*160+x)*4;
    const r = pixels[i], g = pixels[i+1], b = pixels[i+2];
    if (b > 174 && b-r > 74 && g >= r-16 && g < b+26 && (g-r > 63 || b-r > 112)) {
      ++blue;
      if (x>=76 && x<84 && y>=76 && y<84) ++core;
    }
  }
  return core >= 15 && blue >= 28 && blue < 375;
}

type Reference = { chart: Chart };
const key = (p: XY & { mapId?: number }) => (p.mapId && p.mapId !== 2 ? p.mapId + "/" : "") + p.x + "/" + p.y;
const distance = (a: XY, b: XY) => Math.max(Math.abs(a.x-b.x), Math.abs(a.y-b.y));
// Keep small maps for the whole region, but correlation buffers only for
// one search batch and its neighbour. Rebuild from pixels, never the network.
const CACHE_LIMIT = 48;
const LOCATOR_LIMIT = 4;
const OFFLINE_BATCH = 3;
const FIRST_RETRY_MS = 1200;
const BURST_MS = 1000/60;
const TURN_MS = 1000/30;
// After a recent loss, let the local worker wake the next request on
// change. A long-lived map or cutscene still falls back to slow polling.
const WAKE_MS = 3000;
const PANEL_MS = 50;
const recoveryDelay = (attempt: number) => Math.min(30000, FIRST_RETRY_MS * 2 ** Math.min(attempt - 1, 5));
const transientCapture = /^(?:小地图取帧超时|小地图取帧失败|小地图取帧服务已退出|正在读取上一帧小地图|Gamescope 画面超时|读取 PipeWire 视频源超时)/;

// Menus can leave a blue patch at the crop centre. Refuse to start a remote
// map sweep for a black, uniform or washed-out surrounding ring.
function textured(pixels: Uint8ClampedArray) {
  let lo = 255, hi = 0, valid = 0;
  for (let y=-48; y<=48; y+=12) for (let x=-48; x<=48; x+=12) {
    const r = x*x + y*y;
    if (r<24*24 || r>52*52) continue;
    const i = ((y+80)*160 + x+80)*4;
    const level = (pixels[i] + 2*pixels[i+1] + pixels[i+2])/4;
    if (level < 16 || level > 227) continue;
    valid++;
    lo = Math.min(lo,level);
    hi = Math.max(hi,level);
  }
  return valid >= 18 && hi-lo >= 12;
}

// Keep only a few charts at full resolution. The compact regional cache
// retains enough context to find a previous waypoint without fetching it again.
function reference(chart: Chart, maxSide = 512): Reference {
  let canvas = chart.canvas;
  if (canvas.width > maxSide) {
    canvas = document.createElement("canvas");
    canvas.width = canvas.height = maxSide;
    canvas.getContext("2d", {willReadFrequently:true})!.drawImage(chart.canvas,0,0,maxSide,maxSide);
  }
  return {chart:{...chart, canvas}};
}

export class Tracking {
  private closed = false;
  private timeout?: ReturnType<typeof setTimeout>;
  private stale?: ReturnType<typeof setTimeout>;
  private lock = new Lock();
  private pixels = new Uint8ClampedArray(160*160*4);
  private repeat?: {token:string; candidate:Fix; heading:number|null};
  private obscured?: {token:string; visible:boolean};
  private lastLock = -Infinity;
  private steady = 0;
  private turnUntil = 0;
  private burstUntil = 0;
  private lastTurn = 0;
  private revision = 0;
  private active?: Reference;
  private anchors: readonly XY[] = [];
  private plan: Area[] = [];
  private priority = 0;
  private cache = new Map<string, Reference>();
  private locators = new Map<Reference, Locator>();
  private retry = new Map<string, { failures: number; after: number }>();
  private failures = 0;
  private nextRequest = 0;
  private cached = new Set<string>();
  private indexed = false;
  private checked = new Set<string>();
  private frameErrors = 0;
  private hidden = 0;
  private loading = "";
  private cursor = 0;
  private promoted = false;
  private misses = 0;
  private unconfirmed = 0;
  private newest?: Reference;
  private width = 1280;
  private height = 800;
  private generation = 0;
  private options: Calibration;
  private permitted: () => boolean;
  private output: (nav: NavigationFrame, pixels?: Uint8ClampedArray, receivedAt?: number) => Promise<void>;
  private fail: (message: string) => void;
  private pending?: (message: string) => void;
  private mapId = 2;
  private online: boolean;
  private fullFrame: () => boolean;

  constructor(options: Calibration, permitted: () => boolean,
    output: (nav: NavigationFrame, pixels?: Uint8ClampedArray, receivedAt?: number) => Promise<void>,
    fail: (message: string) => void, pending?: (message: string) => void, online = true, fullFrame=()=>false) {
    this.fullFrame=fullFrame;
    this.options = options;
    this.permitted = permitted;
    this.output = output;
    this.fail = fail;
    this.pending = pending;
    this.online = online;
  }

  async start(route: Route, index = 0, anchors: readonly XY[] = []) {
    if (!this.valid()) return;
    this.mapId = route.mapId ?? 2;
    if (route.points?.[index] && anchors.length) {
      this.setAnchors(route,anchors);
      this.focus(route.points[index],route.points[index-1] ?? route.start,route.points[index+1]);
    }
    await this.prepare(route,0);
  }

  // Selecting a different route changes the public search order, not the
  // player's location. The caller focuses the exact restored action next.
  retarget(route: Route, anchors: readonly XY[] = []) {
    if (this.closed || !this.plan.length || !anchors.length) return false;
    const mapId = route.mapId ?? 2;
    // A different official map is a different coordinate system. Do not keep
    // the old chart or locator alive while a new map is being selected.
    if (mapId !== this.mapId) return false;
    this.setAnchors(route,anchors);
    return true;
  }

  private setAnchors(route:Route, anchors: readonly XY[]) {
    this.mapId = route.mapId ?? 2;
    // Some islands and map edges have no waypoint of their own.
    this.anchors = [route.start, ...anchors, ...publicCells(route.points)];
    this.indexed = false;
    this.cached.clear();
    this.checked.clear();
  }

  // Don't start the screen reader until a usable chart has loaded. With no
  // map we cannot infer a user's location or even whether the HUD is visible.
  private async prepare(route: Route, attempt: number) {
    if (!this.valid()) return;
    if (this.plan.length) {
      await this.loadNext(false);
    } else {
      try {
        const chart = await chartFor(route,this.online);
        if (!this.valid()) return;
        this.active = reference(chart);
      } catch { /* retry below */ }
    }
    if (!this.valid()) return;
    if (this.active) return this.poll();
    const exhausted = this.online ? attempt+1 >= 6
      : !this.plan.some(area => !this.retry.has(key(area)));
    if (exhausted) {
      this.fail(this.online ? "地图连续加载失败，已暂停定位。网络恢复后请重试。"
        : "本区域没有完整的离线参考图，请联网开启实时导航加载后再试。");
      return;
    }
    const delay = this.online ? recoveryDelay(attempt+1) : 150;
    this.pending?.(this.online ? "参考图加载失败，"+Math.ceil(delay/1000)+" 秒后重试"
      : "查找离线参考图 "+this.retry.size+"/"+this.plan.length);
    this.timeout = setTimeout(() => void this.prepare(route,attempt+1),delay);
  }

  // A change of target only affects the order of public references. Never
  // move the marker, clear a valid lock, or use the target as a player fix.
  focus(target: XY, previous?: XY, next?: XY) {
    if (this.closed || !this.anchors.length) return;
    const priority = referenceAreas(target,previous,next ? [next] : [])
      .map(area => ({ ...area, mapId: this.mapId }));
    if (!priority.length) return;
    const selected = key(priority[0]);
    if (this.plan.length && selected !== key(this.plan[0])) {
      // A long sweep may have evicted the new target or left it at the end
      // of a 48-window scan. Give it one early attempt without inventing a fix.
      this.promoted = true;
      this.retry.delete(selected);
      this.nextRequest = Math.min(this.nextRequest, performance.now() + FIRST_RETRY_MS);
    }
    const seen = new Set(priority.map(key));
    ++this.revision;
    this.repeat=undefined;
    const rest = referenceAreas(target,previous,this.anchors)
      .map(area => ({ ...area, mapId: this.mapId }))
      .filter(p => !seen.has(key(p)));
    this.plan = [...priority, ...rest];
    this.priority = priority.length;
    this.cursor = 0;
    const eligible = new Set(this.plan.map(key));
    for (const [id, state] of this.retry) {
      if (!eligible.has(id) || (seen.has(id) && state.after === Infinity)) this.retry.delete(id);
    }
    // Loading is triggered only by a frame with a visible minimap.
  }

  private async loadNext(nearbyOnly: boolean) {
    // On a visible miss, check the existing disk cache once for this route.
    // Hints can only schedule an offline read, never add a public centre or
    // grant network access. An old backend can safely fall back to the sweep.
    if (!nearbyOnly && this.online && this.active && !this.indexed) {
      this.indexed = true;
      const anchors=this.anchors;
      const cells=this.plan.slice(0,128);
      try {
        const ids=this.mapId === 2
          ? await cachedRegions(cells.map(({x,y})=>[x,y]))
          : await cachedRegions(cells.map(({x,y})=>[x,y]),this.mapId);
        if (!this.valid() || anchors!==this.anchors) return;
        for (const i of ids) {
          if (!Number.isInteger(i) || i<0 || i>=cells.length) continue;
          const id=key(cells[i]);
          if (!this.cache.has(id) && !this.retry.has(id)) this.cached.add(id);
        }
      } catch { /* normal controlled map requests remain available */ }
      // The panel may have closed or the minimap may have disappeared.
      // Let a fresh capture decide whether to read the next chart.
      return;
    }
    // A cache miss is cheap, but an entire country should never be read in
    // one tick. Stop on the first success, cancellation or throttled request.
    for (let i=0; i<(this.online ? 1 : OFFLINE_BATCH); i++) {
      if (!await this.loadOne(nearbyOnly)) break;
    }
  }

  private async loadOne(nearbyOnly: boolean) {
    if (this.loading || !this.valid()) return;
    // Timers can fire a fraction of a millisecond before the scheduled tick.
    const now = performance.now()+1;
    const local=!nearbyOnly && this.cached.size ? this.plan.find(p=>
      this.cached.has(key(p)) && !this.cache.has(key(p)) && !this.retry.has(key(p))) : undefined;
    if (!local && now < this.nextRequest) return;
    // Once locked, skip the regional sweep entirely. Prefer untested
    // charts only at startup, otherwise retry in the selected leg's order.
    const limit = local ? 0 : nearbyOnly ? this.priority : this.plan.length;
    let area=local;
    for (let i=0;i<limit;++i) {
      const candidate=this.plan[i], id=key(candidate);
      if (this.cache.has(id)) continue;
      const retry=this.retry.get(id);
      if (retry && now<retry.after) continue;
      if (this.active || !retry) { area=candidate; break; }
      area ??= candidate;
    }
    if (!area) return;
    const id = key(area);
    this.cached.delete(id);
    this.loading = id;
    try {
      // Only centers generated from public route points and waypoints enter
      // this RPC. At most one request can be outstanding across all polls.
      const chart = await chartForArea(area,false,this.online && !local);
      if (!this.valid()) return;
      // Give every new chart a full-resolution search. Keep the current
      // view and the two most recent windows sharp; compact the rest.
      const ref = reference(chart);
      const sharp = [...this.cache.values()].filter(r => r!==this.active && r.chart.canvas.width>256);
      for (const old of sharp.slice(0,-1)) {
        this.locators.delete(old);
        this.cache.set(key(old.chart),reference(old.chart,this.plan.length>40 ? 224 : 256));
      }
      if (!local) {
        this.failures = 0;
        this.nextRequest = performance.now() + (this.online ? 750 : 300);
      }
      this.retry.delete(id);
      ++this.revision;
      this.repeat=undefined;
      this.cache.set(id,ref);
      this.newest = ref;
      this.active ??= ref;
      if (this.cache.size > CACHE_LIMIT) {
        const keep = new Set([key(this.active.chart), id, ...this.plan.slice(0,this.priority).map(key)]);
        const old = [...this.cache.keys()].find(k => !keep.has(k));
        if (old) {
          this.locators.delete(this.cache.get(old)!);
          this.cache.delete(old);
          // An exhaustive sweep must terminate, even if more charts exist
          // than fit in RAM. A later explicit focus can promote this chart.
          this.retry.set(old,{failures:0,after:Infinity});
        }
      }
    } catch {
      if (this.closed || local) return;
      const attempt = (this.retry.get(id)?.failures ?? 0)+1;
      const ended = performance.now();
      this.nextRequest = ended + (this.online ? recoveryDelay(++this.failures) : 0);
      // Do not keep retrying a missing tile outside the current walk.
      const priority = this.plan.slice(0,this.priority).some(a=>key(a)===id);
      const exhausted = !this.online || (this.active && !priority && attempt >= 3);
      const delay = recoveryDelay(attempt) * (this.active ? 2 : 1);
      this.retry.set(id,{failures:attempt, after:exhausted ? Infinity : ended+delay});
      return !this.online;
    } finally {
      this.loading = "";
    }
    return false;
  }

  private locator(ref:Reference) {
    let locator=this.locators.get(ref);
    if(locator) this.locators.delete(ref);
    else {
      const {canvas,x,y,span,city}=ref.chart;
      const side=canvas.width || 512;
      const pixels=canvas.getContext("2d")!.getImageData(0,0,side,side).data;
      locator=new Locator(pixels,side,{x,y,span},city);
      if(this.locators.size>=LOCATOR_LIMIT) this.locators.delete(this.locators.keys().next().value!);
    }
    this.locators.set(ref,locator);
    return locator;
  }

  private regions() {
    const hint = this.lock.hint;
    const refs = [...this.cache.values()];
    if (hint && this.lock.stable && !this.misses) {
      // Search overlapping neighbors at the seam without waiting for a miss.
      return refs.filter(r => distance(r.chart,hint) < r.chart.span/2 - hint.span*.35 + 34)
        .sort((a,b)=>distance(a.chart,hint)-distance(b.chart,hint)).slice(0,3);
    }
    // During a disk sweep, do not scan the same two failed charts for
    // every new window. A candidate is never accepted on this pass. Its
    // next frame competes with the active and adjacent charts as usual.
    if (this.newest && this.misses>=2 && !this.promoted && !hint &&
        !this.checked.has(key(this.newest.chart))) {
      const next=this.newest;
      this.newest=undefined;
      return [next];
    }
    // Sweep cached regions in bounded batches, always testing the latest
    // arrival. The previous chart helps reacquire after a short obstruction.
    const batch = new Set<Reference>();
    if (this.active && this.misses <= 2) batch.add(this.active);
    const target = this.cache.get(key(this.plan[0]));
    if (target && (this.promoted || this.misses <= 2)) {
      batch.add(target);
      this.promoted = false;
    }
    if (this.newest) batch.add(this.newest);
    this.newest = undefined;
    for (let i=0; i<refs.length && batch.size<3; ++i)
      batch.add(refs[this.cursor++ % refs.length]);
    return [...batch];
  }

  recalibrate(options: Calibration) {
    this.generation++;
    this.options = options;
    this.repeat=undefined;
    this.obscured=undefined;
    this.lastLock=-Infinity;
    this.steady=0;
    this.lastTurn=this.turnUntil=this.burstUntil=0;
    this.lock = new Lock();
    this.misses = this.unconfirmed = 0;
    this.checked.clear();
    this.hidden = 0;
    this.frameErrors = 0;
    clearTimeout(this.stale);
  }

  private valid() {
    if (this.closed) return false;
    if (this.permitted()) return true;
    this.fail("游戏已切换，视觉导航已停止。");
    return false;
  }

  private async poll(waitMs=0) {
    if (!this.valid() || !this.active) return;
    const begin = performance.now()+waitMs, generation = this.generation;
    const chart = this.active.chart;
    // Faster turns when locked. Avoid burning CPU on a cold regional scan.
    let interval = PANEL_MS, receivedAt:number|undefined;
    try {
      const area = cropWindow(this.width,this.height,this.options);
      const full=this.fullFrame();
      const revision=this.revision;
      const prior=!full && this.lock.stable ? this.repeat : undefined;
      this.repeat=undefined;
      const blank=!full && !prior ? this.obscured : undefined;
      this.obscured=undefined;
      const pace=blank ? "watch" : !prior ? undefined : this.steady>=6 ? "watch" :
        performance.now()<this.burstUntil ? "turn" : undefined;
      const frame = await capture(full ? area : {...area,samples:prior?.token ?? blank?.token ?? "",pace},waitMs);
      if (!this.valid() || generation !== this.generation) return;
      if (!frame.ok) {
        clearTimeout(this.stale);
        this.lock = new Lock();
        // Never retry a rejected source, unsupported layout or permission
        // failure. Only recover known transient faults within this session.
        if (transientCapture.test(frame.error) && ++this.frameErrors <= 2) {
          interval = performance.now()-begin + recoveryDelay(this.frameErrors);
          await this.output({chart,fix:null,heading:null,status:"取帧中断，正在重试"});
        } else this.fail(frame.error);
        return;
      }
      receivedAt=performance.now();
      this.frameErrors = 0;
      if (frame.screen_width !== this.width || frame.screen_height !== this.height) {
        this.width = frame.screen_width;
        this.height = frame.screen_height;
        this.lock = new Lock();
        clearTimeout(this.stale);
        await this.output({ chart, fix:null, heading:null, status:"正在调整画幅" });
        return;
      }
      if (full) {
        // Manual framing has a separate cadence. An offset player should
        // neither back off the preview nor trigger a search across regions.
        interval=125;
        if (!this.fullFrame()) return;
        if (!frame.rgb || frame.token) throw Error("缺少校准取景");
        unpack(frame.rgb,false,this.pixels);
        clearTimeout(this.stale);
        this.lock = new Lock();
        this.lastTurn=this.turnUntil=this.burstUntil=this.steady=0;
        await this.output({chart,fix:null,heading:null,status:"正在校准"},this.pixels);
        return;
      }
      // A repeat acknowledgement still requires a fresh Gamescope sample.
      // Never reuse a fix after a loss, a source change or a cold search.
      const same=prior && frame.token===prior.token && frame.rgb===undefined ? prior : undefined;
      const stillHidden=blank && frame.token===blank.token && frame.rgb===undefined;
      if (!same && !stillHidden && !frame.rgb) throw Error("缺少小地图画面");
      const pixels=this.pixels;
      const unchanged=same || (!stillHidden && unpack(frame.rgb!,!!frame.token,pixels,frame.grid,!!prior && !!frame.token)
        ? prior : undefined);
      const visible = stillHidden ? blank.visible : !!same || pointerVisible(pixels);
      const readable = !stillHidden && visible && (!!unchanged || textured(pixels));
      const heading = same ? same.heading : readable ? estimateHeading(pixels,160)?.degrees ?? null : null;
      const cancelled = () => this.closed || generation !== this.generation || performance.now()-begin > 1500;
      const refs = this.plan.length && readable && !unchanged ? this.regions() : [this.active];
      const local = this.misses ? undefined : this.lock.hint;
      const candidate = !readable ? null : unchanged ? unchanged.candidate : this.plan.length
        ? await locateAmong(refs.map(r=>this.locator(r)),pixels,local,cancelled,this.options.scale/100,
            !!local && !this.lock.stable)
        : await this.locator(this.active).locate(pixels,local,cancelled,this.options.scale/100);
      if (!this.valid() || generation !== this.generation) return;
      // A local candidate can pass the search threshold without passing
      // the UI's reliability gate. Never cache it as a stationary player.
      const measured = !cancelled() && reliable(candidate) ? candidate : null;
      const fix = this.lock.update(measured,performance.now());
      this.hidden = readable ? 0 : this.hidden+1;
      if (fix) this.lastLock=receivedAt;
      if (!readable && frame.token && receivedAt-this.lastLock<WAKE_MS)
        this.obscured={token:frame.token,visible};
      this.unconfirmed = fix || !readable ? 0 : this.unconfirmed+1;
      // One candidate deserves a prompt second look. Repeated jumps between
      // lookalikes must not suppress the regional search or the help prompt.
      const unstable = !!measured && !!local && !fix && this.unconfirmed>=4;
      const confirming = !!measured && !fix && !unstable;
      this.misses = measured ? 0 : !readable ? 1 : this.misses+1;
      if (fix && frame.token && measured && revision===this.revision) this.repeat={token:frame.token,candidate:measured,heading};
      // Pay for a higher cadence only during a turn. Ignore small heading
      // jitter and treat 359° → 1° as a two-degree change.
      if(!fix || heading==null) this.lastTurn=this.turnUntil=this.burstUntil=0;
      else if(prior?.heading!=null) {
        const delta=Math.abs((heading-prior.heading+540)%360-180);
        if(delta>3) {
          this.turnUntil=receivedAt+240;
          // Measure velocity between real changes, including repeated
          // frames. A slow pan on a 20 fps game cannot sustain 60 Hz.
          const elapsed=receivedAt-this.lastTurn;
          const turning=receivedAt<this.burstUntil;
          if (delta>=16 || (delta>=(turning ? 5 : 10) && elapsed>0 && delta/elapsed>=.25))
            this.burstUntil=receivedAt+150;
          this.lastTurn=receivedAt;
        }
      }
      this.steady=same ? this.steady+1 : 0;
      if (this.obscured) interval=TURN_MS;
      else if (this.hidden >= 3) interval = 350;
      else if (unstable) interval=Math.max(125,2*(performance.now()-begin));
      else if (this.misses > 12 && !this.cached.size)
        interval=Math.max(this.checked.size>=this.plan.length ? 650 : 410,3*(performance.now()-begin));
      else if (!measured && this.cached.size) interval=Math.max(TURN_MS,1.4*(performance.now()-begin));
      else if (!measured) interval=Math.max(this.misses>2 ? 250 : 95,2*(performance.now()-begin));
      else if (this.steady>=6) interval=TURN_MS; // worker coalesces identical frames
      else if (receivedAt<this.burstUntil) interval=BURST_MS;
      else if (frame.token || receivedAt<this.turnUntil) interval=TURN_MS;
      if (measured && !unchanged) {
        this.active = refs.sort((a,b) => distance(a.chart,measured)-distance(b.chart,measured))[0] ?? this.active;
      }
      if (!confirming && readable && !cancelled() && this.plan.length)
        void this.loadNext(!!fix || this.unconfirmed<2);
      const willRetry = this.failures && [...this.retry.values()].some(r => Number.isFinite(r.after));
      if (readable && !unchanged && !cancelled())
        for (const ref of refs) this.checked.add(key(ref.chart));
      const checked=!fix && readable ? this.plan.filter(a=>this.checked.has(key(a))).length : 0;
      const exploring=!fix && readable && checked<this.plan.length && (this.loading || this.plan.some(p=>
        !this.checked.has(key(p)) && this.retry.get(key(p))?.after!==Infinity));
      const search = willRetry ? "参考图加载失败，稍后重试"
        : exploring ? "搜图 "+checked+"/"+this.plan.length
        : !this.online && checked<this.plan.length ? "离线图不全" : "检查小地图";
      const help = fix || confirming ? undefined : this.hidden>=3
        ? (visible ? "回到地面，往能看见道路或河岸的位置走几步。" : "关掉游戏菜单，检查左上角小地图的蓝色箭头是否对准取景中心。")
        : this.unconfirmed<6 ? undefined
        : willRetry ? "参考图暂时没加载完，正在重试。请检查网络或切换到已缓存的区域。"
        : unstable ? "附近有相似地形。保持小地图北向上，走到路口或河岸再试。"
        : search==="离线图不全" ? "缺少离线底图。开启联网加载米游社底图，再点开始跟跑。"
        : "确认在所选地区的地面，游戏小地图固定北向上。收起侧栏走几步，仍未定位再校准取景。";
      const status = !visible ? "未见角色箭头" : !readable ? "小地图纹理不足" : !measured ? search
        : unstable ? "位置不稳" : !fix ? "正在确认位置" : heading == null ? "已定位 · 按北向指引"
        : "已定位 · 朝向 " + Math.round(heading)%360 + "°";
      clearTimeout(this.stale);
      if (fix) {
        this.stale = setTimeout(() => {
          if (this.valid() && generation === this.generation) {
            this.lock = new Lock();
            void this.output({ chart:this.active?.chart ?? chart, fix:null, heading:null, status:"等待新画面" });
          }
        }, 1600);
      }
      await this.output({ chart:this.active.chart, fix, heading:fix ? heading : null, status, help },
        undefined,receivedAt);
    } catch {
      if (!this.closed) this.fail("小地图取帧或识别失败，已切回手动路线。");
    } finally {
      // When Steam hides QAM, keep using a bounded backend clock even
      // after a standstill or an obscured frame. Wait *before* pulling
      // the newest sample. Failed requests still follow normal backoff.
      if (!this.closed) {
        const wait=Math.max(5,Math.round(interval-(performance.now()-begin)));
        if(receivedAt!==undefined && generation===this.generation && typeof document!=="undefined" && document.hidden && wait<=1000) {
          // The worker enforces both the walking and sharp-turn limits.
          void this.poll(interval<=TURN_MS ? 0 : wait);
        } else {
          this.timeout = setTimeout(() => void this.poll(),wait);
        }
      }
    }
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.timeout);
    clearTimeout(this.stale);
    this.active = undefined;
    this.obscured=undefined;
    this.newest = undefined;
    this.repeat=undefined;
    this.pixels.fill(0);
    this.cache.clear();
    this.locators.clear();
    this.cached.clear();
    this.checked.clear();
    this.retry.clear();
    this.anchors = [];
    this.plan = [];
    void stop().catch(() => {});
  }
}
