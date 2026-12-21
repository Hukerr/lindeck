// All coordinates are in the official north-up surface map. No screen pixels
// or estimated player coordinates are needed outside this process.
export type XY = { x: number; y: number };
export type Area = XY & { span: number; mapId?: number };
export type Fix = XY & { span: number; score: number; margin: number };

// Public reference windows overlap by 384 world units. Do not feed a live
// player fix into this function. The output drives remote tile requests.
export function publicCells(points: readonly XY[]): Area[] {
  const cells = new Map<string, Area>();
  for (const p of points) {
    if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y) ||
        Math.abs(p.x) > 30000 || Math.abs(p.y) > 30000) continue;
    const x = Math.round(p.x / 640) * 640 || 0;
    const y = Math.round(p.y / 640) * 640 || 0;
    cells.set(x + "/" + y, { x, y, span: 1024 });
  }
  return [...cells.values()];
}

export function referenceAreas(target: XY, previous: XY | undefined, anchors: readonly XY[]): Area[] {
  // Prefer anchors along this leg, including both ends. Never assume that
  // the player actually teleported to the chosen waypoint.
  const start = previous ?? target;
  const dx = target.x - start.x, dy = target.y - start.y;
  const distance = (p: XY) => {
    const t = Math.min(1, Math.max(0, ((p.x-start.x)*dx + (p.y-start.y)*dy) / (dx*dx+dy*dy || 1)));
    return Math.hypot(p.x-start.x-dx*t, p.y-start.y-dy*t);
  };
  return publicCells([target, start, ...[...anchors].sort((a, b) => distance(a) - distance(b))]);
}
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

export function alignedCrop(c: Calibration, offset: XY): Calibration | null {
  const size = (c.layout === "pc" ? 200*800/1080 : 119) * c.scale/100;
  const dx = Math.round(c.dx + offset.x*size/160);
  const dy = Math.round(c.dy + offset.y*size/160);
  if (Math.abs(dx)>45 || Math.abs(dy)>45) return null;
  return calibration({...c,dx,dy});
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
  get stable() { return this.confirmed; }
  private misses = 0;
  private lastAt = 0;
  update(next: Fix | null, now: number): Fix | null {
    const last = this.hint;
    if (!next || ![next.x, next.y, next.span, next.score, next.margin, now].every(Number.isFinite) ||
        next.span <= 0 || next.score < .58 || next.margin < .035) {
      if (++this.misses >= 2) this.hint = undefined;
      this.confirmed = false;
      return null;
    }
    const interrupted = this.misses > 0;
    this.misses = 0;
    const elapsed = now - this.lastAt;
    this.lastAt = now;
    if (!last || interrupted || elapsed <= 0 || elapsed > 1500 || Math.abs(next.span/last.span - 1) > .13 ||
        Math.hypot(next.x-last.x, next.y-last.y) > Math.min(32, 10 + elapsed*.025)) {
      this.hint = next;
      this.confirmed = false;
      return null;
    }
    // Damp stationary quantization noise, but don't drag a moving marker
    // behind a sprinting player.
    const movement = Math.hypot(next.x-last.x, next.y-last.y);
    // Snap the last fraction of a pixel to the actual sample. Otherwise
    // repeated readings can move a half-pixel boundary for dozens of ticks.
    if (movement < .05) this.hint = next;
    else {
      const weight = this.confirmed ? Math.min(.92, .42 + movement * .1) : .5;
      this.hint = { ...next, x: last.x+(next.x-last.x)*weight, y: last.y+(next.y-last.y)*weight };
    }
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
    if (rgba[p*4+3] < 192) {
      color[p] = light[p] = NaN;
      continue;
    }
    const r = rgba[p*4], g = rgba[p*4+1], b = rgba[p*4+2];
    color[p] = b - 0.58*r - 0.42*g;
    light[p] = 0.3*r + 0.52*g + 0.18*b;
  }
  // A small box filter suppresses compression and resampling noise.
  for (const channel of [color, light]) {
    const copy = channel.slice();
    for (let y = 1; y < side - 1; y++) {
      for (let x = 0; x < side; ++x) {
        const p = y * side + x;
        if (x < 2) continue;
        // Explicit sums keep a transparent map gap local to its own pixels.
        channel[p-1] = (copy[p-side-2]+copy[p-side-1]+copy[p-side] +
          copy[p-2]+copy[p-1]+copy[p] + copy[p+side-2]+copy[p+side-1]+copy[p+side]) / 9;
      }
    }
  }
  return { color, light, side };
}

type Samples = {
  u: number[]; v: number[]; color: number[]; light: number[];
  weight: number;
};

function grid(spacing: number) {
  const points = [];
  for (let j = -60; j <= 60; j += spacing) {
    for (let i = -60; i <= 60; i += spacing) {
      const r2 = i*i + j*j;
      if (r2 >= 18*18 && r2 <= 56*56) points.push({p:(80+j)*160+80+i,u:i/160,v:j/160});
    }
  }
  return points;
}
const coarseGrid=grid(12), fineGrid=grid(5);
const neighbours=[-161,-160,-159,-1,0,1,159,160,161];

// Same row-major mask as capture.sample_rows. Keep the whole central 46px
// square for the heading detector, including its edge-rejection pixels.
export function sampleIndices() {
  const keep = new Uint8Array(160*160);
  for (let y=57; y<103; ++y) keep.fill(1,y*160+57,y*160+103);
  for (const {p} of [...coarseGrid,...fineGrid]) {
    for (const d of neighbours) keep[p+d]=1;
  }
  const indices=[];
  for (let i=0; i<keep.length; ++i) if (keep[i]) indices.push(i);
  return new Uint16Array(indices);
}

function normalize(values: number[]) {
  const norm=Math.sqrt(values.reduce((sum,x)=>sum+x*x,0));
  for (let i=0;i<values.length;i++) values[i]/=norm || 1;
  return norm;
}

function samples(frame: Uint8ClampedArray, points: typeof coarseGrid) {
  const u: number[] = [], v: number[] = [], color: number[] = [], light: number[] = [];
  // Evaluate planes() only at queried pixels. Preserve its Float32 rounding
  // and alpha rejection without allocating four full buffers per frame.
  for (const point of points) {
    let c=0,l=0, brightest=0, darkest=255, saturation=1;
    for (let i=0;i<9;++i) {
      const k=(point.p+neighbours[i])*4;
      if (frame[k+3]<192) { l=NaN; break; }
      const r=frame[k],g=frame[k+1],b=frame[k+2];
      const hi=Math.max(r,g,b);
      brightest=Math.max(brightest,hi);
      darkest=Math.min(darkest,hi);
      saturation=Math.min(saturation,(hi-Math.min(r,g,b))/(hi || 1));
      c+=Math.fround(b-.58*r-.42*g);
      l+=Math.fround(.3*r+.52*g+.18*b);
    }
    l=Math.fround(l/9);
    c=Math.fround(c/9);
    // Discard a whole kernel touching a white pin, dark outline or cyan
    // marker. Averaging first used to turn these edges into fake terrain.
    if (!(l>=17) || c>115 || brightest>213 || darkest<32 ||
        (saturation<.1 && brightest>192)) continue;
    u.push(point.u); v.push(point.v); color.push(c); light.push(l);
  }
  function center(values: number[]) {
    const mean=values.reduce((a,b)=>a+b,0)/(values.length || 1);
    for (let i=0;i<values.length;i++) values[i]-=mean;
    return normalize(values);
  }
  const colorNorm=center(color), lightNorm=center(light);
  const n=Math.sqrt(u.length || 1);
  const c=colorNorm/n, l=lightNorm/n;
  const weight = Math.min(0.9, Math.max(0.16, c*c*1.6 / (c*c*1.6 + l*l + 1)));
  return { u,v,color,light,weight,contrast: Math.max(c,l),colorNorm,lightNorm };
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

// Adjacent candidates share the same detector offsets and query values.
// Advance them together in the original summation order.
function scorePair(ref: Plane, p:number, step:number, s: Samples, positions:Int32Array, out:Float64Array) {
  let ca=0,la=0,cc=0,ll=0,tc=0,tl=0;
  let cb=0,lb=0,cd=0,ld=0,td=0,tm=0;
  const color=ref.color, light=ref.light;
  const u=s.color,v=s.light,n=positions.length;
  for (let j=0;j<n;++j) {
    const k=p+positions[j], h=k+step;
    const a=color[k], b=light[k], d=color[h], f=light[h];
    const x=u[j], y=v[j];
    ca+=a; la+=b; cc+=a*a; ll+=b*b;
    tc+=a*x; tl+=b*y;
    cb+=d; lb+=f; cd+=d*d; ld+=f*f;
    td+=d*x; tm+=f*y;
  }
  out[0]=s.weight*tc / Math.sqrt(Math.max(n*16,cc-ca*ca/n)) +
    (1-s.weight)*tl / Math.sqrt(Math.max(n*16,ll-la*la/n));
  out[1]=s.weight*td / Math.sqrt(Math.max(n*16,cd-cb*cb/n)) +
    (1-s.weight)*tm / Math.sqrt(Math.max(n*16,ld-lb*lb/n));
}

type Candidate = XY & { span: number; score: number };

// Keep distinct peaks, not the same peak with several nearly identical scales.
function keep(list: Candidate[], x: number, y: number, span: number, value: number) {
  if (!(value >= 0.32) || (list.length >= 8 && list[list.length-1].score >= value)) return;
  const sep = Math.max(3, span * .07);
  for (let i=0; i<list.length; i++) {
    const other = list[i];
    if (Math.abs(span/other.span-1) > .22 || (other.x-x)**2 + (other.y-y)**2 >= sep*sep) continue;
    if (other.score >= value) return;
    list.splice(i, 1);
    break;
  }
  list.push({ x, y, span, score: value });
  list.sort((a,b) => b.score-a.score);
  if (list.length > 8) list.pop();
}

// The minimap shows paths, cliff edges and rivers even when the camera
// cone and pins change the dominant colour. Compare adjacent, unmasked
// pixels. On the 5px grid each step is 5/160 of the minimap diameter.
const stride = 32;
const cell = (s: Samples, i: number) =>
  (16 + s.v[i]*stride)*stride + 16 + s.u[i]*stride;
const localOffsets = [1,-1,stride,-stride,stride+1,stride-1,1-stride,-1-stride];
const clip = (v:number, limit:number) => Math.max(-limit,Math.min(limit,v));

function features(s: ReturnType<typeof samples>, cold:boolean) {
  const grid = new Int16Array(stride*stride).fill(-1);
  const from:number[]=[], to:number[]=[], dc:number[]=[], dl:number[]=[];
  const u:number[]=[], v:number[]=[], color:number[]=[], light:number[]=[];
  for (let i=0; i<s.u.length; ++i) grid[cell(s,i)] = i;
  for (let i=0; i<s.u.length; ++i) {
    const p=cell(s,i);
    let count=0, c=0, l=0;
    for (const offset of localOffsets) {
      const edge = offset===1 || offset===stride;
      if (!cold && !edge) continue;
      const j=grid[p+offset];
      if (j<0) continue;
      // Restore the original channel scale for local differences.
      const x=(s.color[i]-s.color[j])*s.colorNorm;
      const y=(s.light[i]-s.light[j])*s.lightNorm;
      if (edge) {
        from.push(i); to.push(j);
        dc.push(clip(x,24)); dl.push(clip(y,24));
      }
      c+=x; l+=y; ++count;
    }
    if (count>=5) {
      u.push(s.u[i]); v.push(s.v[i]);
      color.push(clip(c/count,22)); light.push(clip(l/count,22));
    }
  }
  const edges={from,to,dc,dl};
  if (u.length<110) return {edges};

  // Remove the local average to retain fine ridges and bends. Use alternate
  // grid squares for initial peaks, then all surviving squares to verify.
  function pattern(all:boolean): Samples {
    const s:Samples={u:[],v:[],color:[],light:[],weight:0};
    for (let i=0;i<u.length;i++) {
      if (!all && (u[i]+v[i])*stride%2) continue;
      s.u.push(u[i]); s.v.push(v[i]);
      s.color.push(color[i]); s.light.push(light[i]);
    }
    const c=normalize(s.color), l=normalize(s.light);
    s.weight=Math.min(.68,Math.max(.12,c*c/(c*c+l*l+1)));
    return s;
  }
  const coarse=pattern(false);
  return coarse.u.length>=40 ? {edges, detail:{coarse,fine:pattern(true)}} : {edges};
}

// A similar coastline in a different bay can win on colour alone. Require
// the edge directions to agree at the proposed centre and zoom as well.
function edgeAgreement(ref: Plane, s: Samples, edges: Query["edges"], peak: Candidate, highPass:boolean) {
  const pos=offsets(s,ref.side,peak.span);
  const p=peak.y*ref.side+peak.x;
  const {from,to,dc,dl}=edges;
  let dot=0, chart=0, frame=0, weight=0;
  for (let k=0;k<from.length;++k) {
    const i=p+pos[from[k]], j=p+pos[to[k]];
    const c=clip(ref.color[i]-ref.color[j],24), l=clip(ref.light[i]-ref.light[j],24);
    // A sharp overlay border can dominate the high-pass channel. Limit
    // its influence with a Cauchy weight, keeping the plain check unweighted.
    const w=highPass ? 784/(784+(c-dc[k])**2+(l-dl[k])**2) : 1;
    chart+=w*(c*c+l*l);
    frame+=w*(dc[k]*dc[k]+dl[k]*dl[k]);
    dot+=w*(c*dc[k]+l*dl[k]);
    weight+=w;
  }
  return weight ? dot/Math.sqrt(Math.max(weight*12,chart)*Math.max(weight*12,frame)) : 0;
}

function detailPlane(ref: Plane, radius:number): Plane {
  const side=ref.side;
  const d=radius*side;
  function band(src:Float32Array) {
    const out=new Float32Array(src.length).fill(NaN);
    for (let y=radius;y<side-radius;y++) {
      for (let p=y*side+radius;p<(y+1)*side-radius;p++) {
        const sum=src[p-radius]+src[p+radius]+src[p-d]+src[p+d]+
          src[p-d-radius]+src[p-d+radius]+src[p+d-radius]+src[p+d+radius];
        out[p]=clip(src[p]-sum/8,22);
      }
    }
    return out;
  }
  return {side,light:band(ref.light),color:band(ref.color)};
}

type Query = { coarse: Samples; fine: Samples } & ReturnType<typeof features>;

function query(pixels: Uint8ClampedArray, cold:boolean): Query | null {
  if (pixels.length !== 160 * 160 * 4) return null;
  const coarse = samples(pixels, coarseGrid), fine = samples(pixels, fineGrid);
  // Bright icons are excluded before counting the remaining evidence.
  if (coarse.u.length < 31 || fine.u.length < 185 || fine.contrast < 6) return null;
  const extra=features(fine,cold);
  if (extra.edges.from.length<120) return null;
  return { coarse, fine, ...extra };
}

// The same terrain is visible in two overlapping windows. Collapse those
// peaks in world units, but keep a distant lookalike or a different zoom.
function selectFix(peaks: Candidate[], local: boolean): Fix | null {
  const ordered = peaks.sort((a,b) => b.score - a.score);
  const best = ordered[0];
  if (!best || best.score < (local ? .58 : .66)) return null;
  const other = ordered.find(r => Math.abs(r.span/best.span-1) > .18 ||
    Math.hypot(r.x-best.x, r.y-best.y) > best.span*.08);
  const margin = best.score - (other?.score ?? .32);
  if (margin < (local ? .035 : .065)) return null;
  return { ...best, margin };
}

export async function locateAmong(
  refs: readonly Locator[], pixels: Uint8ClampedArray, previous?: Fix,
  cancelled = () => false, cropScale = 1, confirmAcrossRegions = false,
): Promise<Fix | null> {
  if (cancelled() || !refs.length) return null;
  const hint = confirmAcrossRegions && refs.length > 1 ? undefined : previous;
  const q = query(pixels, !hint || hint.span/cropScale>210);
  if (!q) return null;
  const peaks: Candidate[] = [];
  for (const ref of refs) {
    // A newly loaded chart may overlap the hint and still hold a distant
    // lookalike. Only narrow the search after a multi-window lock is stable.
    const matches = await ref.candidates(q, hint, cancelled, cropScale);
    if (cancelled()) return null;
    peaks.push(...matches);
  }
  return selectFix(peaks, !!previous && !confirmAcrossRegions);
}

// A hidden Steam panel can throttle setTimeout(0) to a second. Yield to
// other events during a cold scan without waiting for the next timer tick.
function yieldSearch():Promise<void> {
  if (typeof MessageChannel==="undefined") return new Promise(resolve=>setTimeout(resolve,0));
  return new Promise(resolve=>{
    const {port1,port2}=new MessageChannel();
    port1.onmessage=()=>{port1.close();port2.close();resolve();};
    port2.postMessage(0);
  });
}

export class Locator {
  private ref: Plane;
  private unit: number;
  private area: Area;
  private city: boolean;
  private detail?: Plane;

  constructor(pixels: Uint8ClampedArray, size: number, area: Area, city: boolean) {
    this.ref = planes(pixels, size);
    this.area = area;
    this.unit = area.span / size;
    this.city = city;
  }

  // Backwards-compatible single-chart entry point.
  async locate(pixels: Uint8ClampedArray, previous?: Fix, cancelled = () => false, cropScale = 1): Promise<Fix | null> {
    return locateAmong([this], pixels, previous, cancelled, cropScale);
  }

  async candidates(q: Query, previous: Fix | undefined, cancelled: () => boolean, cropScale: number) {
    const {coarse, fine} = q;
    const ref = this.ref, side = ref.side;
    const scratch=new Float64Array(2);
    function scan(list:Candidate[], y:number, left:number, right:number, step:number,
      span:number, s:Samples, positions:Int32Array, map=ref) {
      let x=left;
      for (; x+step<=right; x+=2*step) {
        scorePair(map,y*side+x,step,s,positions,scratch);
        keep(list,x,y,span,scratch[0]);
        keep(list,x+step,y,span,scratch[1]);
      }
      // Score the final unmatched pixel without crossing a border.
      if (x<=right) keep(list,x,y,span,score(map,y*side+x,s,positions));
    }
    const peaks: Candidate[] = [], outdoor: Candidate[] = [];
    // A whole-region chest list can cross the city boundary. Kind merely
    // orders the two scales and can never force a zoom or a world position.
    const scales = previous ? [previous.span,previous.span*.975,previous.span*1.025]
      : (this.city ? [119,357] : [357,119]).flatMap(base =>
          // Some HUD layouts show about 300 map units outdoors. Keep this
          // extra scale out of the denser city scan and subsequent fixes.
          (base===357 ? [1,.945,1.055,.89,1.11,.84] : [1,.945,1.055,.89,1.11])
            .map(s => base*s*cropScale));
    const cx = side/2 + (previous ? (previous.x-this.area.x)/this.unit : 0);
    const cy = side/2 + (previous ? (previous.y-this.area.y)/this.unit : 0);
    const radius = previous ? Math.ceil(34/this.unit) : side/2;
    let lastYield = performance.now();
    for (const worldSpan of scales) {
      if (cancelled()) return [];
      const span = worldSpan / this.unit;
      const step = Math.max(previous ? 1 : 2, Math.round(span / (previous ? 50 : 21)));
      const border = Math.ceil(span*.38)+2;
      const left = Math.max(border, Math.floor(cx-radius));
      const right = Math.min(side-1-border, Math.ceil(cx+radius));
      const bottom = Math.min(side-1-border, Math.ceil(cy+radius));
      const list=!previous && worldSpan/cropScale>210 ? outdoor : peaks;
      const indices = offsets(coarse, side, span);
      for (let y = Math.max(border, Math.floor(cy-radius)); y <= bottom; y+=step) {
        scan(list,y,left,right,step,span,coarse,indices);
        if (performance.now()-lastYield > 7) {
          await yieldSearch();
          if (cancelled()) return [];
          lastYield = performance.now();
        }
      }
    }
    const results: Candidate[] = [];
    function refine(peak: Candidate, range: number, step: number, unit: number) {
      for (const scale of [.975,1,1.025]) {
        const span = peak.span * scale;
        const width = span * unit / cropScale;
        const city = width < 210;
        const zoom = width / (city ? 119 : 357);
        if (zoom < (city ? .85 : .82) || zoom > 1.15) continue;
        const edge = Math.ceil(span*.38)+1;
        const indices = offsets(fine, side, span);
        let left=peak.x-range;
        while (left<edge) left+=step;
        const right=Math.min(side-1-edge,peak.x+range);
        for (let y = peak.y-range; y <= peak.y+range; y+=step) {
          if (y < edge || y >= side-edge) continue;
          scan(results,y,left,right,step,span,fine,indices);
        }
      }
    }
    // Reserve outdoor candidates even if several dense city patches score higher.
    for (const peak of [...peaks,...outdoor.slice(0,4)]) {
      if (cancelled()) return [];
      const range = Math.max(2, Math.ceil(peak.span / (previous ? 55 : 36)));
      refine(peak, range, Math.max(1, Math.floor(range / 3)), this.unit);
      if (performance.now()-lastYield > 7) {
        await yieldSearch();
        lastYield = performance.now();
      }
    }
    // A neighbouring zoom can suppress the optimal centre in the coarse pass.
    // Recenter competitive cold-search peaks with a one-pixel stride. Give
    // lookalikes the same refinement so they can still veto an ambiguous fix.
    if (!previous && results.length && results[0].score >= .58) {
      const cutoff = results[0].score - .1;
      for (const peak of results.slice()) {
        if (peak.score < cutoff) break;
        if (cancelled()) return [];
        refine(peak, Math.max(2, Math.ceil(peak.span / 42)), 1, this.unit);
      }
    }
    // Broad colour and high-pass matches use the same location and
    // ambiguity rules. Verify both against the original, unfiltered chart.
    const candidates:Candidate[]=[];
    const project=(peak:Candidate, detail:boolean) => {
      const edges=edgeAgreement(ref,fine,q.edges,peak,detail);
      const weight=detail ? .45 : .4;
      const score=weight*peak.score+(1-weight)*edges;
      if (!Number.isFinite(score)) return;
      candidates.push({
        x:this.area.x+(peak.x-side/2)*this.unit, y:this.area.y+(peak.y-side/2)*this.unit,
        span:peak.span*this.unit, score,
      });
    };
    for (const peak of results) project(peak,false);
    if (q.detail && !(previous && candidates.some(c=>c.score>=.72))) {
      // Outdoor fine-grid neighbours are about ten world units apart.
      // Search this channel on acquisition or a weak local match.
      const map=this.detail ??= detailPlane(ref,Math.max(1,Math.round(10/this.unit)));
      const low=q.detail.coarse, high=q.detail.fine;
      const rough:Candidate[]=[], verified:Candidate[]=[];
      for (const worldSpan of previous ? [previous.span] : [300*cropScale,357*cropScale]) {
        const span=worldSpan/this.unit;
        const step=Math.max(1,Math.round(span/(previous ? 58 : 42)));
        const border=Math.ceil(span*.38)+1;
        const indices=offsets(low,side,span);
        const left=Math.max(border,Math.floor(cx-radius)),right=Math.min(side-border-1,Math.ceil(cx+radius));
        const bottom=Math.min(side-border-1,Math.ceil(cy+radius));
        for (let y=Math.max(border,Math.floor(cy-radius));y<=bottom;y+=step) {
          scan(rough,y,left,right,step,span,low,indices,map);
          if (performance.now()-lastYield>7) {
            await yieldSearch();
            if (cancelled()) return [];
            lastYield=performance.now();
          }
        }
      }
      for (const peak of rough.slice(0,previous ? 2 : 4)) {
        if (cancelled()) return [];
        for (const scale of [.975,1,1.025]) {
          const span=peak.span*scale;
          const indices=offsets(high,side,span);
          const r=previous ? 2 : Math.max(2,Math.ceil(span/70));
          const border=Math.ceil(span*.38)+1;
          const left=Math.max(border,peak.x-r), right=Math.min(side-1-border,peak.x+r);
          for (let y=Math.max(border,peak.y-r);y<=Math.min(side-1-border,peak.y+r);++y)
            scan(verified,y,left,right,1,span,high,indices,map);
        }
      }
      for (const peak of verified) project(peak,true);
    }
    return candidates;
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
