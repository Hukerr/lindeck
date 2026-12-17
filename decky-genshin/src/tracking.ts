import { callable } from "@decky/api";
import { estimateHeading } from "./heading";
import { chartFor, chartForArea, type Chart, type NavigationFrame } from "./hud";
import { cropWindow, locateAmong, Locator, Lock, referenceAreas, type Area, type Calibration, type XY } from "./vision";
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

// Keep only a few charts at full resolution. The compact regional cache
// retains enough context to find a previous waypoint without fetching it again.
function reference(chart: Chart, compact: boolean): Reference {
  let canvas = chart.canvas;
  if (compact && canvas.width > 256) {
    canvas = document.createElement("canvas");
    canvas.width = canvas.height = 256;
    canvas.getContext("2d", {willReadFrequently:true})!.drawImage(chart.canvas,0,0,256,256);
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
  private cache = new Map<string, Reference>();
  private tried = new Set<string>();
  private loading = "";
  private cursor = 0;
  private misses = 0;
  private newest?: Reference;
  private width = 1280;
  private height = 800;
  private generation = 0;
  private options: Calibration;
  private permitted: () => boolean;
  private output: (nav: NavigationFrame, pixels?: Uint8ClampedArray) => Promise<void>;
  private fail: (message: string) => void;

  constructor(options: Calibration, permitted: () => boolean,
    output: (nav: NavigationFrame, pixels?: Uint8ClampedArray) => Promise<void>,
    fail: (message: string) => void) {
    this.options = options;
    this.permitted = permitted;
    this.output = output;
    this.fail = fail;
  }

  async start(route: Route, index = 0, anchors: readonly XY[] = []) {
    try {
      if (anchors.length && route.points?.[index]) {
        this.anchors = [route.start, ...anchors];
        this.focus(route.points[index], route.points[index-1] ?? route.start);
        // A failed tile near a border need not disable the rest of the area.
        for (let i=0; i<3 && !this.active && this.valid(); ++i) {
          await this.loadNext();
        }
      } else {
        const chart = await chartFor(route);
        if (!this.valid()) return;
        this.active = reference(chart,false);
      }
      if (!this.valid()) return;
      if (!this.active) throw Error("no reference");
      await this.poll();
    } catch {
      if (!this.closed) this.fail("参考地图不可用，已切回手动路线。请联网后重试。");
    }
  }

  // A change of target only affects the order of public references. Never
  // move the marker, clear a valid lock, or use the target as a player fix.
  focus(target: XY, previous?: XY) {
    if (this.closed || !this.anchors.length) return;
    this.plan = referenceAreas(target, previous, this.anchors);
    this.cursor = 0;
    // A newly selected leg may retry a previously failed or evicted chart.
    for (const area of this.plan.slice(0,2)) {
      const id = key(area);
      if (!this.cache.has(id) && this.loading !== id) this.tried.delete(id);
    }
    if (this.active) void this.loadNext(true);
  }

  private async loadNext(nearbyOnly = false) {
    if (this.loading || !this.valid()) return;
    const windows = nearbyOnly ? this.plan.slice(0,2) : this.plan;
    const area = windows.find(a => !this.tried.has(key(a)));
    if (!area) return;
    const id = key(area);
    this.loading = id;
    this.tried.add(id);
    try {
      // Only centers generated from public route points and waypoints enter
      // this RPC. At most one request can be outstanding across all polls.
      const chart = await chartForArea(area);
      if (!this.valid()) return;
      const ref = reference(chart,this.cache.size >= 3);
      this.cache.set(id,ref);
      this.newest = ref;
      this.active ??= ref;
      if (this.cache.size > 48) {
        const old = [...this.cache.keys()].find(k => k !== key(this.active!.chart) && k !== key(this.plan[0]));
        if (old) this.cache.delete(old);
      }
    } catch {
      // Don't retry a failed public tile on every frame.
    } finally {
      this.loading = "";
    }
  }

  private regions() {
    const hint = this.lock.hint;
    const refs = [...this.cache.values()];
    if (hint && !this.misses) {
      // Search overlapping neighbors at the seam without waiting for a miss.
      return refs.filter(r => distance(r.chart,hint) < r.chart.span/2 - hint.span*.35 + 34);
    }
    // Sweep cached regions in bounded batches, always testing the latest
    // arrival. The previous chart helps reacquire after a short obstruction.
    const batch = new Set<Reference>();
    if (this.active && this.misses <= 2) batch.add(this.active);
    const target = this.cache.get(key(this.plan[0]));
    if (target && this.misses <= 2) batch.add(target);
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
    try {
      const area = cropWindow(this.width,this.height,this.options);
      const frame = await capture(area);
      if (!this.valid() || generation !== this.generation) return;
      if (!frame.ok) {
        this.fail(frame.error);
        return;
      }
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
      const heading = visible ? estimateHeading(pixels,160)?.degrees ?? null : null;
      const cancelled = () => this.closed || generation !== this.generation || performance.now()-begin > 1500;
      const refs = this.plan.length ? this.regions() : [this.active];
      const local = this.misses ? undefined : this.lock.hint;
      const candidate = !visible ? null : this.plan.length
        ? await locateAmong(refs.map(r=>r.locator),pixels,local,cancelled,this.options.scale/100)
        : await this.active.locator.locate(pixels,local,cancelled,this.options.scale/100);
      if (!this.valid() || generation !== this.generation) return;
      const measured = cancelled() ? null : candidate;
      const fix = this.lock.update(measured,performance.now());
      this.misses = measured ? 0 : this.misses+1;
      if (measured) {
        this.active = refs.sort((a,b) => distance(a.chart,measured)-distance(b.chart,measured))[0] ?? this.active;
      }
      if (visible && this.plan.length) void this.loadNext(!!measured);
      const search = this.loading ? "正在比对区域地标" : "未匹配到地形";
      const status = !visible ? "未见角色箭头" : !measured ? search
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
        Math.max(35, 390 - (performance.now()-begin)));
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
    this.tried.clear();
    this.anchors = [];
    this.plan = [];
    void stop().catch(() => {});
  }
}
