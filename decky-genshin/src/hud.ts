import { callable } from "@decky/api";
import { segment, type Route } from "./routes";
import { nextReward } from "./courses";
import { plannedLeg, type Anchor, type PlannedRoute } from "./planner";
import { font, paintCompass } from "./compass";
import type { Step } from "./journey";
import type { CheckpointState } from "./checkpoints";
import { turnCue, type Area, type Fix } from "./vision";

type Tile = { x: number; y: number; side: number; webp: string };
type Picture = Tile & { image: HTMLImageElement };
type Terrain = Area & { image: HTMLImageElement };
const fetchMap = callable<[number, number, number, boolean,boolean], Tile[]>("map_tiles");
const fetchOverview = callable<[number, number, number, boolean], Tile[]>("overview_tiles");
const mapPermission = callable<[boolean], boolean>("set_map_online");
let mapEpoch=0;
let mapReady=Promise.resolve(true);
let mapOnline=true;

function syncPermission(online:boolean) {
  mapReady=mapReady.then(()=>mapPermission(online)).then(value=>value===online).catch(()=>false);
  return mapReady;
}

// A request issued under an earlier preference must not start a network
// download after an offline transition, including rapid off/on toggling.
export function setMapOnline(online:boolean) {
  ++mapEpoch;
  mapOnline=online;
  return syncPermission(online);
}
export type Chart = Area & { canvas: HTMLCanvasElement; city: boolean };
export type NavigationFrame = { chart: Chart; fix: Fix | null; heading: number | null; status: string };

// The displayed guide never waits for tiles. The same canvas is used for the
// QAM preview and the external plane, so the two cannot show different steps.
export function legFor(route: Route, index: number, from = index - 1, stage = 0) {
  const leg="anchor" in route.points[index] ? plannedLeg(route as PlannedRoute,index,from,stage)
    : { ...segment(route,index),teleport:index===0,crossing:false,clipped:false };
  const {start,target}=leg;
  const distance=Math.hypot(target.x-start.x,target.y-start.y);
  // A circular preview needs radial clearance even on diagonal legs.
  // Never zoom so far in that the surrounding terrain disappears.
  const scripted="script" in target && !!target.script;
  const transfer=leg.crossing || (scripted && leg.teleport);
  const clipped=!transfer && distance>700;
  const span=transfer || clipped ? 240 : Math.max(208,Math.ceil(distance*1.45));
  return {...leg,distance:Math.round(distance),clipped,span,scripted,
    x:transfer || clipped ? target.x : (start.x+target.x)/2,
    y:transfer || clipped ? target.y : (start.y+target.y)/2};
}

// A remote transfer previews its destination on both the panel and the
// overlay. Once across the sea a regular atlas walk resumes normal guidance.
export function transferView(leg:ReturnType<typeof legFor>, fix:Fix|null) {
  const from=fix ?? leg.start;
  const distance=Math.hypot(leg.target.x-from.x,leg.target.y-from.y);
  const {scripted}=leg;
  const crossing=leg.crossing && (scripted || !fix || distance>240);
  const transport=scripted && (leg.teleport || crossing);
  return {crossing,transport,previewTransfer:(transport || crossing) && distance>80};
}

export async function mapImages(route: Route, index: number, from?: number, online=true, stage=0): Promise<Terrain[]> {
  const leg=legFor(route,index,from,stage);
  // Project each tile once, in world coordinates. Previous tiles can remain
  // visible while an adjacent leg loads without shifting under the player.
  const epoch=mapEpoch;
  const attempts=[
    {span:Math.max(448,leg.span),detail:true},
    {span:leg.span,detail:false},
  ];
  // Short legs use P0 for both requests. If the central tile itself is
  // missing, only a different zoom can recover the view. This fallback
  // is for drawing, never for minimap matching.
  if(leg.span<=256) attempts.push({span:512,detail:false});
  for(const {span,detail} of attempts){
    const tiles=await images({...leg,span},detail,online).catch(()=>[]);
    if(epoch!==mapEpoch)return [];
    if(tiles.length)return tiles.map(t=>({
      image:t.image,x:leg.x+(t.x+t.side/2-.5)*span,
      y:leg.y+(t.y+t.side/2-.5)*span,span:t.side*span,
    }));
  }
  return [];
}

async function images({ x,y,span }: Area, detail: boolean, online:boolean, overview = false): Promise<Picture[]> {
  const epoch=mapEpoch;
  if (online && !mapOnline) return [];
  const permission=mapReady;
  const ready=await permission;
  if (epoch!==mapEpoch) return [];
  if (!ready) {
    // Replay only the current setting after a failed startup RPC. Concurrent
    // requests share that retry, even if one wants a cache-only lookup.
    if (permission===mapReady) syncPermission(mapOnline);
    if (!await mapReady || epoch!==mapEpoch) return [];
  }
  const tiles = overview ? await fetchOverview(x,y,span,online) : await fetchMap(x,y,span,detail,online);
  if (epoch!==mapEpoch) return [];
  const pictures=await Promise.all(tiles.map(async tile => {
    const image = new Image();
    image.src = "data:image/webp;base64," + tile.webp;
    await image.decode();
    return { ...tile, image };
  }));
  return epoch===mapEpoch ? pictures : [];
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

type Cues = {
  paused:boolean; nearby:boolean; recent:number; buttons:boolean; unsaved:boolean;
  cameraStatus?:string; stage?:CheckpointState; careful?:boolean; auto?:boolean;
  anchors?:readonly Anchor[]; loading?:boolean; offline?:boolean; retrying?:boolean;
};

function instruction(ctx:CanvasRenderingContext2D,hint:string) {
  const lines:string[]=[];
  ctx.font=font(14,500);
  let line="";
  for(const ch of hint){
    if(ch==="\n" || (ctx.measureText(line+ch).width>216 && !/[，。！？、」）]/.test(ch) && lines.length<2)){
      lines.push(line);line="";
      if(ch==="\n") continue;
    }
    line+=ch;
  }
  lines.push(line);
  ctx.fillStyle="#f9fcff";
  lines.forEach((s,i)=>ctx.fillText(s,12,293+18*i,216));
}

function hudCanvas() {
  const canvas=document.createElement("canvas");
  canvas.width=360;canvas.height=510;
  return canvas;
}

// Keep the Gamescope worker alive for capture while QAM shows the same
// map in the panel. Closing the worker would also end the tracking session.
let transparent:string | undefined;
export function transparentFrame() {
  return transparent ??= hudCanvas().toDataURL("image/png");
}

// Only the public route window is fetched. A saved location or a current
// player fix can change the canvas transform, never the map request.
export function paint(route: Route, progress: Step, tiles: Terrain[], live?: NavigationFrame, cues?: Cues): string {
  const canvas=hudCanvas();
  const ctx=canvas.getContext("2d")!;
  ctx.scale(1.5,1.5);
  const {index,collected,visited,countdown}=progress;
  const pin=(route as PlannedRoute).points[index];
  const stage=cues?.stage;
  const leg=legFor(route,index,progress.from,progress.reviewing ? pin.script?.via?.length : stage?.index);
  const {start,direction}=leg;
  const fix=live?.fix ?? null;
  const heading=fix && Number.isFinite(live?.heading) ? live!.heading : null;
  const {crossing,transport,previewTransfer}=transferView(leg,fix);
  const mark=stage?.last;
  const back=!transport && stage?.frozen && fix && mark?.x!==undefined && mark.y!==undefined
    ? {...leg.target,x:mark.x,y:mark.y,name:"上次停留处"} : null;
  const target=back ?? leg.target;
  const searching=!fix && Boolean(live || cues?.cameraStatus);
  const from=fix ?? start;
  const distance=Math.hypot(target.x-from.x,target.y-from.y);
  const completed=visited.length+collected.length;
  const finished=!progress.reviewing && completed===route.points.length;
  const done=collected.includes(target.id);
  const via=stage?.via;
  const reward=pin.script ? nextReward(pin.script,stage?.index ?? 0) : null;
  const manual=!!pin.script && !back && (cues?.auto===false || ((via ? via.manual : pin.script.manual) && cues?.careful!==false));
  const label=back ? "断点" : crossing ? "门" : transport ? "传" : via && via.t==null ? "途经" :
    reward?.no.match(/\d+(?:[–-]\d+)?/)?.[0] ?? String(index+1);
  const chart=live?.chart;
  const terrain=paintCompass(ctx,{
    area:leg,fix:previewTransfer ? null : fix,heading,start,target,
    chart:chart && {...chart,image:chart.canvas},tiles,anchors:cues?.anchors ?? [],
    label,link:!transport && !crossing && !finished && !done && !leg.clipped,done,
  });
  const gold="#ffdb74",mint="#7cf3df";
  function text(s:string,x:number,y:number,size:number,max:number,color:string,weight=600){
    ctx.fillStyle=color;ctx.font=font(size,weight);ctx.fillText(s,x,y,max);
  }
  ctx.textAlign="center";
  if(!terrain){
    const message=cues?.loading ? "正在加载地形" : cues?.offline ? "未缓存此处地形" :
      cues?.retrying ? "地形暂缺 · 将重试" : "地形加载失败";
    text(message,120,189,12,128,"#ffdd9a");
  }
  ctx.textAlign="left";
  ctx.beginPath();ctx.roundRect(1,234,238,105,13);
  ctx.fillStyle="#0c1b29ef";ctx.fill();
  ctx.lineWidth=1.2;ctx.strokeStyle="#fff3cf96";ctx.stroke();
  const cue=searching ? (live?.status || (cues?.cameraStatus?.includes("正在") ? "等待定位" : "定位暂停"))
    : back && fix ? "回断点 · "+turnCue(fix,back,heading)
    : transport && fix && distance<7 ? "已到达附近"
    : transport ? (leg.teleport ? "请手动传送" : "穿过空中传送门")
    : stage?.frozen ? "偏航 · 断点已保留"
    : pin.script && fix && distance<7 ? (via ? "已到途经点" : "附近 · 核对高差")
    : crossing ? "先走空中传送门"
    : fix ? turnCue(fix,target,heading)
    : leg.teleport ? "从锚点出发" : direction==="原地" ? "原地查看" : "往"+direction;
  const message=finished ? (collected.length===route.points.length ? "本线已收齐" : "已走完 · 待核 "+visited.length)
    : done ? "已收集" : countdown ? countdown+" 秒后切换" : cue;
  const title=reward ? reward.no.replace(/^箱 /,"宝箱 ") : target.name;
  text(title,12,255,17,109,gold,700);
  ctx.textAlign="right";
  text(message,228,255,15,103,done || finished ? mint : searching ? gold : mint,700);
  ctx.textAlign="left";
  const directionMode=previewTransfer ? "目的地 · 北向上" : "路线预览 · 北向上";
  const state=cues?.paused ? "切点暂停" : progress.reviewing ? "复核" : manual ? "手动确认" :
    !fix || previewTransfer ? directionMode : (heading==null ? "北向上 · " : "")+"约 "+Math.round(distance)+" 格";
  const place=pin.chapter?.name.replace(/^岩神瞳 · /,"").split(" · ")[0] ?? pin.anchor?.place ?? route.area;
  const tag=pin.layer ? ["","地下","水下","水下洞穴"][pin.layer]+" · " : "";
  const detail=back ? back.name : via ? (stage.index+1)+"/"+stage.total+" "+via.name : tag+place;
  const right=Math.min(107,Math.max(53,state.length*12));
  text(detail,12,274,12,209-right,"#c2ddeb");
  ctx.textAlign="right";
  text(state,228,274,12,right,manual ? gold : "#c2ddeb");
  ctx.textAlign="left";
  const showAnchor=leg.teleport && (!fix || distance>140) && !finished;
  const last=cues && cues.recent>=0 ? route.points[cues.recent] : null;
  const next=countdown && progress.ahead?.length ? legFor(route,progress.ahead[0],index) : null;
  const outgoing=!next ? "" : next.crossing ? "乘风场进入空中传送门" : next.teleport ? "建议传送 · "+next.start.name
    : next.distance<4 ? "同一位置，留意高差" : "往"+next.direction+"约"+next.distance+"格";
  const hint=cues?.unsaved ? "进度保存失败，请检查本机存储。"
    : last && cues?.buttons ? "刚到过 · "+last.name+"\n左背键撤回  右背键补记"
    : finished ? (visited.length ? "本线待核 "+visited.length+" 个，已确认 "+collected.length+" 个。" : "本条路线的目标均已确认。")
    : back ? "回到上次停留处后继续当前步骤。"
    : transport && fix && distance<7 ? "核对当前位置，已到达可完成这一步。"
    : pin.script ? target.tip
    : crossing ? "三只仙灵归位后，乘风场进入传送门。"
    : showAnchor ? start.name+"\n传送后往"+direction+(leg.distance ? "约"+leg.distance+"格" : "")
    : next ? "下一站 · "+next.target.name+"\n"+outgoing
    : target.tip;
  instruction(ctx,hint);
  return canvas.toDataURL("image/png");
}
