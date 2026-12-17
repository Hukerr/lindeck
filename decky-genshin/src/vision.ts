// All coordinates are in the official north-up surface map. No screen pixels
// or estimated player coordinates are needed outside this process.
export type XY = { x: number; y: number };
export type Area = XY & { span: number };
export type Fix = XY & { span: number; score: number; margin: number };
export type Calibration = { layout: "deck" | "letterbox" | "pc"; dx: number; dy: number; scale: number };
export function calibration(raw?: Partial<Calibration>): Calibration {
  const bound = (v: number | undefined, a: number, b: number, fallback: number) =>
    Number.isFinite(v) ? Math.max(a, Math.min(b, v!)) : fallback;
  return {
    layout: raw?.layout === "pc" || raw?.layout === "letterbox" ? raw.layout : "deck",
    dx: bound(raw?.dx, -45, 45, 0), dy: bound(raw?.dy, -45, 45, 0),
    scale: bound(raw?.scale, 80, 120, 100),
  };
}

// The controller HUD at 1280x800 is centered near (139.5,90.7), diameter 119.
// Adjustments are expressed in 800p pixels so they scale with an external display.
export function cropWindow(screenWidth: number, screenHeight: number, c: Calibration) {
  const h = c.layout === "letterbox" ? Math.min(screenHeight, screenWidth*9/16) : screenHeight;
  const unit = h/800;
  const pc = c.layout === "pc";
  const cx = (pc ? 168*h/1080 : 139.5*unit) + c.dx*unit;
  const cy = (screenHeight-h)/2 + (pc ? 125*h/1080 : 90.7*unit) + c.dy*unit;
  const d = (pc ? 200*h/1080 : 119*unit)*c.scale/100;
  return {
    x: Math.max(0, cx-d/2)/screenWidth, y: Math.max(0, cy-d/2)/screenHeight,
    width: d/screenWidth, height: d/screenHeight, size: 160,
  };
}

// Two consistent frames to acquire, one bad frame to suppress directions.
// The previous fix is a search hint only and never shown as a live measurement.
export class Lock {
  hint?: Fix;
  private confirmed = false;
  private misses = 0;
  private lastAt = 0;
  update(next: Fix | null, now: number): Fix | null {
    const last = this.hint;
    if (!next) {
      if (++this.misses >= 2) this.hint = undefined;
      this.confirmed = false;
      return null;
    }
    const interrupted = this.misses > 0;
    this.misses = 0;
    const elapsed = now - this.lastAt;
    this.lastAt = now;
    if (!last || interrupted || elapsed > 1500 || Math.abs(next.span/last.span - 1) > .13 ||
        Math.hypot(next.x-last.x, next.y-last.y) > Math.min(32, 10 + elapsed*.025)) {
      this.hint = next;
      this.confirmed = false;
      return null;
    }
    const weight = this.confirmed ? .72 : .5;
    this.hint = { ...next, x: last.x+(next.x-last.x)*weight, y: last.y+(next.y-last.y)*weight };
    this.confirmed = true;
    return this.hint;
  }
}
type Plane = { color: Float32Array; light: Float32Array; side: number };

function planes(rgba: Uint8ClampedArray, side: number): Plane {
  const n = side * side;
  if (rgba.length !== n * 4 || side < 32) throw Error("地图图像尺寸不正确");
  const color = new Float32Array(n), light = new Float32Array(n);
  // Blue vs warm terrain is more stable than RGB distance through the
  // translucent camera cone. Luminance preserves streets and cliff outlines.
  for (let p = 0; p < n; ++p) {
    const r = rgba[p*4], g = rgba[p*4+1], b = rgba[p*4+2];
    color[p] = b - 0.58*r - 0.42*g;
    light[p] = 0.3*r + 0.52*g + 0.18*b;
  }
  // A small box filter suppresses compression and resampling noise.
  for (const channel of [color, light]) {
    const copy = channel.slice();
    for (let y = 1; y < side - 1; y++) {
      let last = 0;
      for (let x = 0; x < side; ++x) {
        const p = y * side + x;
        last += copy[p-side] + copy[p] + copy[p+side];
        if (x >= 3) last -= copy[p-side-3] + copy[p-3] + copy[p+side-3];
        if (x >= 2) channel[p-1] = last / 9;
      }
    }
  }
  return { color, light, side };
}

type Samples = {
  u: number[]; v: number[]; color: number[]; light: number[];
  weight: number; contrast: number;
};

function samples(frame: Plane, spacing: number): Samples {
  const u: number[] = [], v: number[] = [], color: number[] = [], light: number[] = [];
  const n = frame.side;
  // Exclude rim, compass, character, quest icons and bright pin outlines.
  for (let j = -60; j <= 60; j += spacing) {
    for (let i = -60; i <= 60; i += spacing) {
      const r2 = i*i + j*j;
      if (r2 < 18*18 || r2 > 56*56) continue;
      const p = Math.floor(n/2+j*n/160)*n + Math.floor(n/2+i*n/160);
      if (frame.light[p] > 221 || frame.light[p] < 17) continue;
      u.push(i / 160); v.push(j / 160);
      color.push(frame.color[p]); light.push(frame.light[p]);
    }
  }
  function normalize(values: number[]) {
    const mean = values.reduce((a,b) => a+b, 0) / (values.length || 1);
    let sum = 0;
    for (let i = 0; i < values.length; ++i) {
      values[i] -= mean;
      sum += values[i] * values[i];
    }
    const norm = Math.sqrt(sum);
    for (let i = 0; i < values.length; ++i) values[i] /= norm || 1;
    return norm / Math.sqrt(values.length || 1);
  }
  const c = normalize(color), l = normalize(light);
  const weight = Math.min(0.9, Math.max(0.16, c*c*1.6 / (c*c*1.6 + l*l + 1)));
  return { u,v,color,light,weight,contrast: Math.max(c,l) };
}

function offsets(s: Samples, width: number, spanPixels: number) {
  const positions = new Int32Array(s.u.length);
  for (let i = 0; i < positions.length; i++)
    positions[i] = Math.round(s.v[i]*spanPixels)*width + Math.round(s.u[i]*spanPixels);
  return positions;
}

// Zero-mean normalized cross correlation on each channel, rejecting flat areas.
function score(ref: Plane, p: number, s: Samples, positions: Int32Array) {
  let ca = 0, la = 0, cc = 0, ll = 0, tc = 0, tl = 0;
  for (let j = 0; j < positions.length; ++j) {
    const k = p + positions[j];
    const a = ref.color[k], b = ref.light[k];
    ca += a; la += b; cc += a*a; ll += b*b;
    tc += a*s.color[j]; tl += b*s.light[j];
  }
  const n = positions.length;
  return s.weight*tc / Math.sqrt(Math.max(n*16, cc-ca*ca/n)) +
    (1-s.weight)*tl / Math.sqrt(Math.max(n*16, ll-la*la/n));
}

type Candidate = XY & { span: number; score: number };

// Keep distinct peaks, not the same peak with several nearly identical scales.
function keep(list: Candidate[], x: number, y: number, span: number, value: number) {
  if (value < 0.32 || (list.length >= 10 && list[list.length-1].score >= value)) return;
  const sep = Math.max(5, span * .055);
  for (let i=0; i<list.length; i++) {
    const other = list[i];
    if ((other.x-x)**2 + (other.y-y)**2 >= sep*sep) continue;
    if (other.score >= value) return;
    list.splice(i, 1);
    break;
  }
  list.push({ x, y, span, score: value });
  list.sort((a,b) => b.score-a.score);
  if (list.length > 10) list.pop();
}

export class Locator {
  private ref: Plane;
  private unit: number;
  private area: Area;
  private city: boolean;

  constructor(pixels: Uint8ClampedArray, size: number, area: Area, city: boolean) {
    this.ref = planes(pixels, size);
    this.area = area;
    this.unit = area.span / size;
    this.city = city;
  }

  // Cold searches yield between scales. Once locked, only compare a small
  // neighborhood. No global best guess when the player leaves the route area.
  async locate(pixels: Uint8ClampedArray, previous?: Fix, cancelled = () => false): Promise<Fix | null> {
    const frame = planes(pixels, 160);
    const coarse = samples(frame, 10), fine = samples(frame, 5);
    if (coarse.u.length < 55 || fine.u.length < 250 || fine.contrast < 9) return null;
    const ref = this.ref, side = ref.side;
    const peaks: Candidate[] = [];
    const base = this.city ? 119 : 357;
    const scales = previous ? [previous.span,previous.span*.975,previous.span*1.025]
      : [.90,.95,.975,1,1.025,1.05,1.1].map(s => base*s);
    const cx = side/2 + (previous ? (previous.x-this.area.x)/this.unit : 0);
    const cy = side/2 + (previous ? (previous.y-this.area.y)/this.unit : 0);
    const radius = previous ? Math.ceil(26/this.unit) : side/2;
    let lastYield = performance.now();
    for (const worldSpan of scales) {
      if (cancelled()) return null;
      const span = worldSpan / this.unit;
      const step = Math.max(2, Math.round(span / (previous ? 64 : 36)));
      const border = Math.ceil(span*.38)+2;
      const left = Math.max(border, Math.floor(cx-radius));
      const right = Math.min(side-1-border, Math.ceil(cx+radius));
      const bottom = Math.min(side-1-border, Math.ceil(cy+radius));
      const indices = offsets(coarse, side, span);
      for (let y = Math.max(border, Math.floor(cy-radius)); y <= bottom; y+=step) {
        for (let x = left; x <= right; x+=step) {
          keep(peaks, x, y, span, score(ref, y*side+x, coarse, indices));
        }
        if (performance.now()-lastYield > 7) {
          await new Promise(resolve => setTimeout(resolve, 0));
          if (cancelled()) return null;
          lastYield = performance.now();
        }
      }
    }
    const results: Candidate[] = [];
    for (const peak of peaks) {
      const range = Math.max(2, Math.ceil(peak.span / 55));
      const step = Math.max(1, Math.floor(range / 3));
      for (const scale of [.975,1,1.025]) {
        const span = peak.span * scale;
        if (span * this.unit < base * .87 || span * this.unit > base*1.14) continue;
        const edge = Math.ceil(span*.38)+1;
        const indices = offsets(fine, side, span);
        for (let y = peak.y-range; y <= peak.y+range; y+=step) {
          if (y < edge || y >= side-edge) continue;
          for (let x = peak.x-range; x <= peak.x+range; x+=step) {
            if (x < edge || x >= side-edge) continue;
            keep(results,x,y,span,score(ref,y*side+x,fine,indices));
          }
        }
      }
    }
    const best = results[0];
    if (!best) return null;
    const other = results.find(r => Math.hypot(r.x-best.x, r.y-best.y) > best.span*.075);
    const margin = best.score - (other?.score ?? .32);
    if (best.score < (previous ? .58 : .66) || margin < (previous ? .035 : .065)) return null;
    const span = best.span * this.unit;
    return {
      x: this.area.x + (best.x-side/2)*this.unit,
      y: this.area.y + (best.y-side/2)*this.unit,
      span, score: best.score, margin,
    };
  }
}

export function bearing(from: XY, to: XY): number {
  return (Math.atan2(to.x-from.x, from.y-to.y)*180/Math.PI + 360) % 360;
}

export function turnCue(from: XY, target: XY, heading: number | null): string {
  if (Math.hypot(from.x-target.x, from.y-target.y) <= 6) return "已在目标附近";
  const az = bearing(from,target);
  if (heading == null) return "往" + ["北","东北","东","东南","南","西南","西","西北"][Math.round(az/45)%8];
  const delta = (az - heading + 540) % 360 - 180;
  const angle = Math.abs(delta);
  if (angle < 13) return "直行";
  if (angle >= 163) return "向后转";
  return (delta > 0 ? "右转 " : "左转 ") + Math.round(angle / 5)*5 + "°";
}
