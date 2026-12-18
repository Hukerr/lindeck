import { callable } from "@decky/api";
import { segment, type Route } from "./routes";
import { nextReward } from "./courses";
import { plannedLeg, type PlannedRoute } from "./planner";
import type { Step } from "./journey";
import type { CheckpointState } from "./checkpoints";
import { turnCue, type Area, type Fix } from "./vision";

type Tile = { x: number; y: number; side: number; webp: string };
type Picture = Tile & { image: HTMLImageElement };
const fetchMap = callable<[number, number, number, boolean,boolean], Tile[]>("map_tiles");
const fetchOverview = callable<[number, number, number, boolean], Tile[]>("overview_tiles");
const mapPermission = callable<[boolean], boolean>("set_map_online");
let mapEpoch=0;
let mapReady=Promise.resolve(true);

// A request issued under an earlier preference must not start a network
// download after an offline transition, including rapid off/on toggling.
export function setMapOnline(online:boolean) {
  ++mapEpoch;
  mapReady=mapReady.then(()=>mapPermission(online)).then(value=>value===online).catch(()=>false);
  return mapReady;
}
export type Chart = Area & { canvas: HTMLCanvasElement; city: boolean };
export type NavigationFrame = { chart: Chart; fix: Fix | null; heading: number | null; status: string };

// The displayed guide never waits for tiles. The same canvas is used for the
// QAM preview and the external plane, so the two cannot show different steps.
export function legFor(route: Route, index: number, from = index - 1, stage = 0) {
  if ("anchor" in route.points[index]) return plannedLeg(route as PlannedRoute,index,from,stage);
  const leg = segment(route,index);
  return { ...leg, teleport:index===0, crossing:false, clipped:false, distance:Math.round(Math.hypot(
    leg.target.x-leg.start.x,leg.target.y-leg.start.y)) };
}

export async function mapImages(route: Route, index: number, from?: number, online=true, stage=0): Promise<Picture[]> {
  return images(legFor(route, index, from, stage), false, online);
}

async function images({ x,y,span }: Area, detail: boolean, online:boolean, overview = false): Promise<Picture[]> {
  const epoch=mapEpoch;
  if (!await mapReady || epoch!==mapEpoch) return [];
  const tiles = overview ? await fetchOverview(x,y,span,online) : await fetchMap(x,y,span,detail,online);
  if (epoch!==mapEpoch) return [];
  return Promise.all(tiles.map(async tile => {
    const image = new Image();
    image.src = "data:image/webp;base64," + tile.webp;
    await image.decode();
    return { ...tile, image };
  }));
}

// Request a fixed area around the public route once, independent of the
// player's position. Never send a live fix or any pixels to the map provider.
export async function chartFor(route: Route, online=true): Promise<Chart> {
  const points = [route.start, ...route.points];
  const middle = (a: number[]) => Math.round((Math.max(...a)+Math.min(...a))/2);
  const city = route.kind === "宝箱";
  const span = city ? 512 : 1024;
  return chartForArea({ x: middle(points.map(p => p.x)), y: middle(points.map(p => p.y)), span }, city,online);
}

export async function chartForArea(area: Area, city = false, online=true): Promise<Chart> {
  return { ...area, city, canvas: await buildCanvas(area,false,online) };
}

export function overviewImage(area: Area, online=true): Promise<HTMLCanvasElement> {
  return buildCanvas(area, true,online);
}

async function buildCanvas(area: Area, overview:boolean,online:boolean) {
  const tiles = await images(area, true, online,overview);
  if (!tiles.length) throw Error("未能加载本路线的参考地图，请联网后重试");
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 512;
  const ctx = canvas.getContext("2d", { willReadFrequently: !overview })!;
  for (const t of tiles) ctx.drawImage(t.image, Math.round(t.x*512), Math.round(t.y*512), t.side*512, t.side*512);
  return canvas;
}

type Cues = { paused:boolean; nearby:boolean; recent:number; buttons:boolean; unsaved:boolean;
  cameraStatus?:string; stage?:CheckpointState; careful?:boolean; auto?:boolean };
export function paint(route: Route, progress: Step, tiles: Picture[], live?: NavigationFrame, cues?: Cues): string {
  const canvas = document.createElement("canvas");
  canvas.width = 600;
  canvas.height = 248;
  const ctx = canvas.getContext("2d")!;
  ctx.scale(2, 2);
  function box(x: number, y: number, w: number, h: number, r: number, fill: string) {
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, r);
    ctx.fillStyle = fill;
    ctx.fill();
  }
  function text(str: string, x: number, y: number, size: number, width: number, color: string, weight = 600) {
    ctx.font = weight + " " + size + 'px "Noto Sans CJK SC", "Source Han Sans CN", sans-serif';
    ctx.fillStyle = color;
    ctx.fillText(str, x, y, width);
  }
  function dot(x: number, y: number, radius: number, color: string) {
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
  }
  const { index, collected, visited, countdown } = progress;
  const pin = (route as PlannedRoute).points[index];
  const stage=cues?.stage;
  const leg = legFor(route, index, progress.from, progress.reviewing ? pin.script?.via?.length : stage?.index);
  const { start, direction } = leg;
  const fix = live?.fix;
  // A saved fix only affects the local canvas. Never use it to request tiles.
  const mark=stage?.last;
  const back=stage?.frozen && fix && mark?.x!==undefined && mark.y!==undefined
    ? { ...leg.target,x:mark.x,y:mark.y,name:"上次停留处" } : null;
  const target=back ?? leg.target;
  const searching = !fix && Boolean(live || cues?.cameraStatus);
  const from = fix ?? start;
  const x = fix?.x ?? leg.x, y = fix?.y ?? leg.y;
  const distance = Math.hypot(target.x-from.x,target.y-from.y);
  const crossing = leg.crossing && (!!pin.script || !fix || distance>240);
  const transport=!!pin.script && (leg.teleport || crossing);
  const span = fix ? Math.max(62, Math.min(fix.span*.85,distance*2.65)) : leg.span;
  const checked = new Set([...visited, ...collected]);
  const finished = !progress.reviewing && checked.size === route.points.length;
  const done = collected.includes(target.id);
  const gold = "#ffdb84", mint = "#74f2cb", white = "#f8fbff";
  box(0, 0, 300, 124, 13, "#182736f5");
  box(6, 6, 112, 112, 9, "#253e49");
  ctx.save();
  ctx.clip();
  ctx.translate(6, 6);
  const project = (a: number, b: number) => [56 + (a - x) * 112 / span, 56 + (b - y) * 112 / span] as const;
  const chartVisible = live && Math.abs(live.chart.x-x)<(live.chart.span+span)/2 &&
    Math.abs(live.chart.y-y)<(live.chart.span+span)/2;
  if (live && chartVisible) {
    const chart = live.chart;
    const [left, top] = project(chart.x-chart.span/2, chart.y-chart.span/2);
    ctx.drawImage(chart.canvas, left, top, chart.span*112/span, chart.span*112/span);
    box(0, 0, 112, 112, 0, "#04132135");
  } else if (tiles.length) {
    for (const t of tiles) ctx.drawImage(t.image, t.x*112, t.y*112, t.side*112 + .35, t.side*112 + .35);
    box(0, 0, 112, 112, 0, "#04132130");
  } else {
    for (let k = 0; k < 112; k += 14) {
      box(k, 0, .5, 112, 0, "#b4e5ee2e");
      box(0, k, 112, .5, 0, "#b4e5ee2e");
    }
  }
  const [ax, ay] = project(from.x, from.y);
  const [tx, ty] = project(target.x, target.y);
  const scale = Math.min(1,44/Math.max(Math.abs(tx-56),Math.abs(ty-56),1));
  const bx = 56+(tx-56)*scale, by = 56+(ty-56)*scale;
  // Keep the direction readable even when the next stop is outside the viewport.
  ctx.lineCap = "round";
  let previous = target;
  for (const i of pin.script ? [] : progress.ahead ?? []) {
    const point = route.points[i];
    if (!point || (checked.has(point.id) && !progress.reviewing)) continue;
    if (Math.hypot(point.x-previous.x, point.y-previous.y)>210) break;
    ctx.beginPath();
    ctx.moveTo(...project(previous.x, previous.y));
    ctx.lineTo(...project(point.x, point.y));
    ctx.strokeStyle="#0e2636aa"; ctx.lineWidth=3; ctx.stroke();
    ctx.strokeStyle="#f5f6e3cc"; ctx.lineWidth=1.4; ctx.stroke();
    previous=point;
  }
  for (const p of route.points) {
    if (p === start || p === target) continue;
    const [px, py] = project(p.x, p.y);
    if (px < -3 || px > 115 || py < -3 || py > 115) continue;
    dot(px, py, 3.5, "#172638");
    const category = (p as Partial<PlannedRoute["points"][number]>).category;
    const color = route.kind!=="一条龙" && !pin.script ? white : category==="oculus" ? "#7ce3ff"
      : category==="puzzle" ? "#e4baff" : category==="extra" ? "#ffaea1" : white;
    dot(px, py, 2.2, checked.has(p.id) ? "#82adad" : color);
  }
  if (!searching && !crossing && !transport && !finished) {
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.lineTo(bx, by);
    ctx.lineWidth = 4.5;
    ctx.strokeStyle = "#102333";
    ctx.stroke();
    ctx.setLineDash([3, 3]);
    ctx.lineWidth = 2.4;
    ctx.strokeStyle = gold;
    ctx.stroke();
    ctx.setLineDash([]);
  }
  if (scale < 1 && !searching && !crossing && !transport) {
    ctx.save();
    ctx.translate(bx,by);
    ctx.rotate(Math.atan2(ty-56,tx-56));
    ctx.beginPath();
    ctx.moveTo(11,0); ctx.lineTo(1,-8); ctx.lineTo(1,8); ctx.closePath();
    ctx.strokeStyle="#0e2736"; ctx.lineWidth=3; ctx.stroke(); ctx.fillStyle=gold; ctx.fill();
    ctx.restore();
  }
  const atTarget = Math.hypot(ax-bx,ay-by) < 15;
  // At arrival keep the direction arrow inside the target ring.
  if (!transport || scale===1) {
    dot(bx, by, atTarget ? 12 : 9, "#0e2736");
    dot(bx, by, atTarget ? 10 : 7, done ? mint : gold);
    if (atTarget) dot(bx, by, 7, "#0e2736");
    ctx.textAlign = "center";
    if (!atTarget) text(done ? "✓" : "◆", bx, by+3.5, 10, 12, "#0e2736", 700);
    ctx.textAlign = "left";
  }
  if (fix && live && live.heading !== null) {
    ctx.save();
    ctx.translate(ax,ay);
    ctx.rotate(live.heading*Math.PI/180);
    ctx.beginPath();
    ctx.moveTo(0,-10); ctx.lineTo(7,7); ctx.lineTo(0,4); ctx.lineTo(-7,7); ctx.closePath();
    ctx.strokeStyle = "#0c2434"; ctx.lineWidth = 3; ctx.stroke();
    ctx.fillStyle = mint; ctx.fill();
    ctx.restore();
  } else if (!searching) {
    dot(ax, ay, 6, "#0e2736");
    dot(ax, ay, 4, mint);
  }
  box(2, 2, 16, 16, 6, "#0d1a2bbf");
  text("N", 6, 14, 11, 10, white, 800);
  if (!chartVisible && !tiles.length) text("简图", 84, 106, 11, 25, white);
  ctx.restore();
  const mode = progress.reviewing ? "复核" : cues?.paused ? "暂停" : cues?.nearby ? "就近" : route.kind;
  const place=pin.chapter?.name.replace(/^岩神瞳 · /,"").split(" · ")[0] ?? pin.area;
  const manual=stage?.via ? stage.via.manual : pin.script?.manual;
  const reward=pin.script && !progress.reviewing ? nextReward(pin.script,stage?.index ?? 0) : null;
  const title=reward
    ? (cues?.paused ? "暂停" : place)+" · "+reward.no
    : (pin.chapter?.name || pin.anchor?.place || pin.area || route.area) + " · " + mode;
  text(title, 127, 19, 12, 104, "#bee1ee");
  ctx.textAlign = "right";
  // In nearest-first mode the target number can move backwards. Show
  // distinct stops reached instead of implying that skipped IDs are done.
  text((cues?.nearby ? checked.size : index + 1) + "/" + route.points.length, 292, 19, 12, 58, white);
  ctx.textAlign = "left";
  const cue = searching ? (live?.status || (cues?.cameraStatus?.includes("正在") ? "等待定位" : "定位暂停"))
    : back && !transport && fix && live ? "回断点 · "+turnCue(fix,back,live.heading)
    : transport ? (leg.teleport ? "请手动传送" : "穿过空中传送门")
    : stage?.frozen ? "偏航 · 断点已保留"
    : pin.script && fix && distance<7 ? (stage?.via ? "已到途经点" : "附近 · 核对高差")
    : crossing ? "先走空中传送门"
    : fix && live ? turnCue(fix,target,live.heading)
    : leg.teleport ? "从锚点出发" : "往" + direction;
  const message = finished ? (collected.length===route.points.length ? "本线已收齐" : "已走完 · 待核 " + visited.length)
    : done ? "已收集" : countdown ? "已到附近 · " + countdown + " 秒后切换" : cue;
  text(message, 127, 43, 17, 164, done || finished ? mint : gold, 700);
  const tag = pin.layer ? ["","地下","水下","水下洞穴"][pin.layer]+" · " : "";
  const goalName=transport && crossing && !back ? "前往马斯克礁" : target.name;
  text((stage?.via && !back ? (stage.index+1)+"/"+stage.total+" " : tag) + goalName,127,62,13,transport ? 164 : 113,white);
  ctx.textAlign="right";
  text(transport ? "" : pin.script && !back && (cues?.auto===false || (manual && cues?.careful!==false)) ? "手动确认" :
    fix ? "约 " + Math.round(distance) + " 格" : "北向上",292,62,11,52,mint);
  ctx.textAlign="left";
  const lines: string[] = [];
  let line = "";
  ctx.font = '500 13px "Noto Sans CJK SC", sans-serif';
  const showAnchor = leg.teleport && (!fix || distance > 140) && !finished;
  const last = cues && cues.recent >= 0 ? route.points[cues.recent] : null;
  const next = countdown && progress.ahead?.length ? legFor(route,progress.ahead[0],index) : null;
  const outgoing = !next ? "" : next.crossing ? "乘风场进入空中传送门" : next.teleport ? "建议传送 · " + next.start.name
    : next.distance < 4 ? "同一位置，留意高差" : "往" + next.direction + "约" + next.distance + "格";
  const hint = cues?.unsaved ? "进度保存失败，请检查本机存储。"
    : last && cues?.buttons ? "刚到过 · " + last.name + "\n左背键撤回  右背键补记"
    : finished ? (visited.length ? "本线待核 " + visited.length + " 个，已确认 " + collected.length + " 个。" : "本条路线的目标均已确认。")
    : pin.script ? target.tip
    : searching ? (live ? "暂停切点 · 等待可靠位置" : cues?.cameraStatus ?? "等待定位")
    : crossing ? "誓言岬三只仙灵归位后，乘风场进入传送门。"
    : showAnchor ? start.name + "\n传送后往" + direction + (leg.distance ? "约" + leg.distance + "格" : "")
    : next ? "下一站 · " + next.target.name + "\n" + outgoing
    : target.tip;
  // Leave space for three legible lines on long instructions.
  const detailed = pin.script && hint.length>24 && !hint.includes("\n");
  if (detailed) ctx.font = '500 11px "Noto Sans CJK SC", sans-serif';
  for (const char of hint) {
    if (char === "\n" || (!hint.includes("\n") && !/[，。！？、」）]/.test(char) &&
        ctx.measureText(line + char).width > 162 && lines.length < (detailed ? 2 : 1))) {
      lines.push(line);
      line = "";
      if (char === "\n") continue;
    }
    line += char;
  }
  lines.push(line);
  lines.forEach((l,i) => detailed ? text(l,127,77+i*14,11,165,white,500) : text(l, 127, 82+i*17, 13, 165, white, 500));
  box(127,110,164,4,2,"#536774");
  if (checked.size) box(127,110,164*checked.size/route.points.length,4,2,gold);
  if (collected.length) box(127,110,164*collected.length/route.points.length,4,2,mint);
  return canvas.toDataURL("image/png");
}
