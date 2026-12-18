import { callable } from "@decky/api";
import { estimateHeading } from "./heading";
import { chartFor, chartForArea, type Chart, type NavigationFrame } from "./hud";
import { cropWindow, locateAmong, Locator, Lock, publicCells, referenceAreas, type Area, type Calibration, type XY } from "./vision";
import type { Route } from "./routes";

type Frame = { ok: false; error: string } | {
  ok: true; screen_width: number; screen_height: number; rgb: string;
};
const capture = callable<[ReturnType<typeof cropWindow>], Frame>("capture_minimap");
const stop = callable<[], void>("stop_capture");

function unpack(rgb: string) {
  const raw = atob(rgb);
  if (raw.length !== 160*160*3) throw Error("小地图数据不完整");
  const pixels = new Uint8ClampedArray(160*160*4);
  for (let s=0, d=0; s<raw.length; s+=3,d+=4) {
    pixels[d] = raw.charCodeAt(s);
    pixels[d+1] = raw.charCodeAt(s+1);
    pixels[d+2] = raw.charCodeAt(s+2);
    pixels[d+3] = 255;
  }
  return pixels;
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

type Reference = { chart: Chart; locator: Locator };
const key = (p: XY) => p.x + "/" + p.y;
const distance = (a: XY, b: XY) => Math.max(Math.abs(a.x-b.x), Math.abs(a.y-b.y));
// Large regions cover up to 47 public cells. Two full-resolution references
// plus 46 at 224² occupy ~33 MiB of canvas and correlation buffers.
const CACHE_LIMIT = 48;
const OFFLINE_BATCH = 3;
const FIRST_RETRY_MS = 1200;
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
  const side = canvas.width || 512;
  const pixels = canvas.getContext("2d")!.getImageData(0,0,side,side).data;
  return {chart:{...chart, canvas}, locator:new Locator(pixels,side,chart,chart.city)};
}

export class Tracking {
  private closed = false;
  private timeout?: ReturnType<typeof setTimeout>;
  private stale?: ReturnType<typeof setTimeout>;
  private lock = new Lock();
  private active?: Reference;
  private anchors: readonly XY[] = [];
  private plan: Area[] = [];
  private priority = 0;
  private cache = new Map<string, Reference>();
  private retry = new Map<string, { failures: number; after: number }>();
  private failures = 0;
  private nextRequest = 0;
  private nextSweep = 0;
  private frameErrors = 0;
  private hidden = 0;
  private loading = "";
  private cursor = 0;
  private promoted = false;
  private misses = 0;
  private newest?: Reference;
  private width = 1280;
  private height = 800;
  private generation = 0;
  private options: Calibration;
  private permitted: () => boolean;
  private output: (nav: NavigationFrame, pixels?: Uint8ClampedArray) => Promise<void>;
  private fail: (message: string) => void;
  private pending?: (message: string) => void;
  private online: boolean;

  constructor(options: Calibration, permitted: () => boolean,
    output: (nav: NavigationFrame, pixels?: Uint8ClampedArray) => Promise<void>,
    fail: (message: string) => void, pending?: (message: string) => void, online = true) {
    this.options = options;
    this.permitted = permitted;
    this.output = output;
    this.fail = fail;
    this.pending = pending;
    this.online = online;
  }

  async start(route: Route, index = 0, anchors: readonly XY[] = []) {
    if (!this.valid()) return;
    if (anchors.length && route.points?.[index]) {
      // Some islands and map edges have no waypoint. Include each distinct
      // route cell once, without sorting thousands of targets on every leg.
      this.anchors = [route.start, ...anchors, ...publicCells(route.points)];
      this.focus(route.points[index],route.points[index-1] ?? route.start,route.points[index+1]);
    }
    await this.prepare(route,0);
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
    const priority = referenceAreas(target,previous,next ? [next] : []);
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
    this.plan = [...priority, ...referenceAreas(target,previous,this.anchors).filter(p => !seen.has(key(p)))];
    this.priority = priority.length;
    this.cursor = 0;
    const eligible = new Set(this.plan.map(key));
    for (const [id, state] of this.retry) {
      if (!eligible.has(id) || (seen.has(id) && state.after === Infinity)) this.retry.delete(id);
    }
    // Loading is triggered only by a frame with a visible minimap.
  }

  private async loadNext(nearbyOnly: boolean) {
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
    if (now < this.nextRequest) return;
    const eligible = this.plan.filter((a,i) => {
      if (i >= this.priority && (nearbyOnly || now < this.nextSweep)) return false;
      const id = key(a);
      return !this.cache.has(id) && now >= (this.retry.get(id)?.after ?? 0);
    });
    // If the initial chart is unavailable, try an untested candidate before
    // repeating it. Once active, favour the user's chosen leg on retries.
    const area = this.active ? eligible[0] : eligible.find(a => !this.retry.has(key(a))) ?? eligible[0];
    if (!area) return;
    const id = key(area);
    this.loading = id;
    try {
      // Only centers generated from public route points and waypoints enter
      // this RPC. At most one request can be outstanding across all polls.
      const chart = await chartForArea(area,false,this.online);
      if (!this.valid()) return;
      const ref = reference(chart,this.cache.size < 2 ? 512 : this.plan.length > 40 ? 224 : 256);
      this.failures = 0;
      this.retry.delete(id);
      this.nextRequest = performance.now() + (this.online ? 750 : 300);
      this.nextSweep = performance.now() + (this.online ? (this.cache.size < 3 ? 1200 : 2400) : 450);
      this.cache.set(id,ref);
      this.newest = ref;
      this.active ??= ref;
      if (this.cache.size > CACHE_LIMIT) {
        const keep = new Set([key(this.active.chart), id, ...this.plan.slice(0,this.priority).map(key)]);
        const old = [...this.cache.keys()].find(k => !keep.has(k));
        if (old) {
          this.cache.delete(old);
          // An exhaustive sweep must terminate, even if more charts exist
          // than fit in RAM. A later explicit focus can promote this chart.
          this.retry.set(old,{failures:0,after:Infinity});
        }
      }
    } catch {
      if (this.closed) return;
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

  private regions() {
    const hint = this.lock.hint;
    const refs = [...this.cache.values()];
    if (hint && this.lock.stable && !this.misses) {
      // Search overlapping neighbors at the seam without waiting for a miss.
      return refs.filter(r => distance(r.chart,hint) < r.chart.span/2 - hint.span*.35 + 34)
        .sort((a,b)=>distance(a.chart,hint)-distance(b.chart,hint)).slice(0,3);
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
    this.lock = new Lock();
    this.misses = 0;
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

  private async poll() {
    if (!this.valid() || !this.active) return;
    const begin = performance.now(), generation = this.generation;
    const chart = this.active.chart;
    let interval = 390;
    try {
      const area = cropWindow(this.width,this.height,this.options);
      const frame = await capture(area);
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
      this.frameErrors = 0;
      if (frame.screen_width !== this.width || frame.screen_height !== this.height) {
        this.width = frame.screen_width;
        this.height = frame.screen_height;
        this.lock = new Lock();
        clearTimeout(this.stale);
        await this.output({ chart, fix:null, heading:null, status:"正在调整画幅" });
        return;
      }
      const pixels = unpack(frame.rgb);
      const visible = pointerVisible(pixels);
      const readable = visible && textured(pixels);
      const heading = readable ? estimateHeading(pixels,160)?.degrees ?? null : null;
      const cancelled = () => this.closed || generation !== this.generation || performance.now()-begin > 1500;
      const refs = this.plan.length && readable ? this.regions() : [this.active];
      const local = this.misses ? undefined : this.lock.hint;
      const candidate = !readable ? null : this.plan.length
        ? await locateAmong(refs.map(r=>r.locator),pixels,local,cancelled,this.options.scale/100,
            !!local && !this.lock.stable)
        : await this.active.locator.locate(pixels,local,cancelled,this.options.scale/100);
      if (!this.valid() || generation !== this.generation) return;
      const measured = cancelled() ? null : candidate;
      const fix = this.lock.update(measured,performance.now());
      this.hidden = readable ? 0 : this.hidden+1;
      this.misses = measured ? 0 : !readable ? 1 : this.misses+1;
      if (this.hidden >= 3) interval = 950;
      else if (this.misses > 12) {
        // Bound CPU duty on slow devices during a sustained cold search.
        interval = Math.max(800, 2*(performance.now()-begin));
      }
      if (measured) {
        this.active = refs.sort((a,b) => distance(a.chart,measured)-distance(b.chart,measured))[0] ?? this.active;
      }
      if (readable && !cancelled() && this.plan.length) void this.loadNext(!!measured || this.misses < 2);
      const willRetry = this.failures && [...this.retry.values()].some(r => Number.isFinite(r.after));
      const search = this.loading ? (this.online ? "正在加载区域地标" : "正在读取离线地图")
        : willRetry ? "参考图加载失败，稍后重试"
        : !this.online ? "离线地图未匹配" : "未匹配到地形";
      const status = !visible ? "未见角色箭头" : !readable ? "小地图纹理不足" : !measured ? search
        : !fix ? "正在确认位置" : heading == null ? "已定位 · 按北向指引"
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
      await this.output({ chart:this.active.chart, fix, heading:fix ? heading : null, status }, pixels);
    } catch {
      if (!this.closed) this.fail("小地图取帧或识别失败，已切回手动路线。");
    } finally {
      // Never enqueue a second frame while capture, matching or display is busy.
      if (!this.closed) this.timeout = setTimeout(() => void this.poll(),
        Math.max(35, interval - (performance.now()-begin)));
    }
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.timeout);
    clearTimeout(this.stale);
    this.active = undefined;
    this.newest = undefined;
    this.cache.clear();
    this.retry.clear();
    this.anchors = [];
    this.plan = [];
    void stop().catch(() => {});
  }
}
