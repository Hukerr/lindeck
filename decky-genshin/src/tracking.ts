import { callable } from "@decky/api";
import { estimateHeading } from "./heading";
import { chartFor, type Chart, type NavigationFrame } from "./hud";
import { cropWindow, Locator, Lock, type Calibration } from "./vision";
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
  let blue = 0;
  for (let y=70; y<90; y++) for (let x=70; x<90; x++) {
    const i = (y*160+x)*4;
    if (pixels[i+2] > 165 && pixels[i+2]-pixels[i] > 65 && pixels[i+1] > 95) blue++;
  }
  return blue >= 22 && blue < 375;
}

export class Tracking {
  private closed = false;
  private timeout?: ReturnType<typeof setTimeout>;
  private stale?: ReturnType<typeof setTimeout>;
  private lock = new Lock();
  private chart?: Chart;
  private locator?: Locator;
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

  async start(route: Route) {
    try {
      const chart = await chartFor(route);
      if (!this.valid()) return;
      this.chart = chart;
      const pixels = chart.canvas.getContext("2d")!.getImageData(0,0,512,512).data;
      this.locator = new Locator(pixels,512,chart,chart.city);
      await this.poll();
    } catch {
      if (!this.closed) this.fail("参考地图不可用，已切回手动路线。请联网后重试。");
    }
  }

  recalibrate(options: Calibration) {
    this.generation++;
    this.options = options;
    this.lock = new Lock();
    clearTimeout(this.stale);
  }

  private valid() {
    if (this.closed) return false;
    if (this.permitted()) return true;
    this.fail("游戏已切换，视觉导航已停止。");
    return false;
  }

  private async poll() {
    if (!this.valid() || !this.locator || !this.chart) return;
    const begin = performance.now(), generation = this.generation;
    const chart = this.chart;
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
        await this.output({ chart, fix:null, heading:null, status:"正在调整画幅" });
        return;
      }
      const pixels = unpack(frame.rgb);
      const visible = pointerVisible(pixels);
      const heading = visible ? estimateHeading(pixels,160)?.degrees ?? null : null;
      const candidate = visible ? await this.locator.locate(pixels, this.lock.hint,
        () => this.closed || generation !== this.generation) : null;
      if (!this.valid() || generation !== this.generation) return;
      const fix = this.lock.update(candidate,performance.now());
      const status = !visible ? "未见角色箭头" : !candidate ? "未匹配到地形"
        : !fix ? "正在确认位置" : heading == null ? "已定位 · 按北向指引"
        : "已定位 · 朝向 " + Math.round(heading)%360 + "°";
      clearTimeout(this.stale);
      if (fix) {
        this.stale = setTimeout(() => {
          if (this.valid() && generation === this.generation) {
            this.lock = new Lock();
            void this.output({ chart, fix:null, heading:null, status:"等待新画面" });
          }
        }, 1600);
      }
      await this.output({ chart, fix, heading, status }, pixels);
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
    this.chart = undefined;
    this.locator = undefined;
    void stop().catch(() => {});
  }
}
