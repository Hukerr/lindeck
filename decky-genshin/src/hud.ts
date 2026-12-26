import { callable } from "@decky/api";
import { segment, type Route } from "./routes";
import { nextReward } from "./courses";
import { plannedLeg, type Anchor, type PlannedRoute } from "./planner";
import { font, paintCompass } from "./compass";
import type { Layers, Scene } from "./layers";
import type { Step } from "./journey";
import type { CheckpointState } from "./checkpoints";
import type { ReturnPath } from "./returnPath";
import { turnCue, type Area, type Fix } from "./vision";

type Tile = { x: number; y: number; side: number; webp: string };
type Picture = Tile & { image: HTMLImageElement };
type Terrain = Area & { image: HTMLImageElement };
const fetchMap = callable<[number, number, number, boolean, boolean, number?], Tile[]>("map_tiles");
const fetchOverview = callable<[number, number, number, boolean, number?], Tile[]>("overview_tiles");
const mapPermission = callable<[boolean,boolean?], boolean>("set_map_online");
let mapEpoch=0;
let mapReady=Promise.resolve(true);
let mapOnline=true;

function syncPermission(online:boolean, release=false) {
  mapReady=mapReady.then(()=>release ? mapPermission(false,true) : mapPermission(online)).then(value=>value===online).catch(()=>false);
  return mapReady;
}

// A request issued under an earlier preference must not start a network
// download after an offline transition, including rapid off/on toggling.
export function setMapOnline(online:boolean, release=false) {
  ++mapEpoch;
  mapOnline=online;
  return syncPermission(online,!online && release);
}
export type Chart = Area & { canvas: HTMLCanvasElement; city: boolean };
export type NavigationFrame = { chart: Chart; fix: Fix | null; heading: number | null; status: string; help?: string };

// The displayed guide never waits for tiles. Draw the same route in the
// two views via shared drawing routines, so they always show the same step.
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
    const tiles=await images({...leg,span,mapId:route.mapId ?? 2},detail,online).catch(()=>[]);
    if(epoch!==mapEpoch)return [];
    if(tiles.length)return tiles.map(t=>({
      image:t.image,x:leg.x+(t.x+t.side/2-.5)*span,
      y:leg.y+(t.y+t.side/2-.5)*span,span:t.side*span,
    }));
  }
  return [];
}

async function images({ x,y,span,mapId=2 }: Area, detail: boolean, online:boolean, overview = false): Promise<Picture[]> {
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
  const tiles = overview
    ? mapId === 2 ? await fetchOverview(x,y,span,online) : await fetchOverview(x,y,span,online,mapId)
    : mapId === 2 ? await fetchMap(x,y,span,detail,online) : await fetchMap(x,y,span,detail,online,mapId);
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
  return chartForArea({ x: middle(points.map(p => p.x)), y: middle(points.map(p => p.y)), span, mapId: route.mapId ?? 2 }, city,online);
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
  crossingMap?:{label:string;hint:string}; countryPending?:number;
  returning?:ReturnPath; departure?:string; detour?:string; paused:boolean; nearby:boolean; recent:number; recentKey?:string; unsaved:boolean; needsStones?:boolean;
  cameraStatus?:string; manualPreview?:boolean; reviewNote?:string; stage?:CheckpointState; careful?:boolean; auto?:boolean;
  anchors?:readonly Anchor[]; loading?:boolean; offline?:boolean; retrying?:boolean;
};

// Keep digits and punctuation together. Only unusually long tips step down.
function instruction(ctx:CanvasRenderingContext2D,hint:string) {
  const lines:string[]=[];
  const words=hint.match(/(?:\d+(?:[.\-–:]\d+)*|[^\n])[，。！：？、」）]*|\n/g) ?? [];
  for(const size of [16,15,14,13]) {
    ctx.font=font(size,500);
    lines.length=0;
    let line="";
    for(const word of words){
      if(word==="\n" || (line && ctx.measureText(line+word).width>218)) {
        lines.push(line);line="";
        if(word==="\n") continue;
      }
      line+=word;
    }
    lines.push(line);
    // Prefer a natural pause when the rest still fits on the next line.
    for(let i=lines.length-2;i>=0 && lines.length<=3;i--){
      const parts=lines[i].match(/^(.{5,}[，。！？])([^，。！？]+)$/);
      if(parts && ctx.measureText(parts[2]+lines[i+1]).width<=218) {
        lines[i]=parts[1];
        lines[i+1]=parts[2]+lines[i+1];
      }
    }
    if(lines.length<=3)break;
  }
  ctx.fillStyle="#f9fcff";
  const first=316-(lines.length-1)*9.5;
  lines.forEach((s,i)=>ctx.fillText(s,11,first+19*i,218));
}

// Draw the manoeuvre with the word, independent of font coverage.
function turnIcon(ctx:CanvasRenderingContext2D,s:string,color:string) {
  ctx.save();
  ctx.translate(21,249);
  ctx.strokeStyle=color;
  ctx.lineWidth=3.2;
  ctx.lineCap=ctx.lineJoin="round";
  ctx.beginPath();
  if(s==="直行"){
    ctx.moveTo(0,8);ctx.lineTo(0,-8);
    ctx.moveTo(-6,-2);ctx.lineTo(0,-8);ctx.lineTo(6,-2);
  } else if(s==="向后转") {
    ctx.moveTo(-7,8);ctx.lineTo(-7,-2);ctx.arc(-1,-2,6,Math.PI,2*Math.PI);
    ctx.lineTo(5,7);ctx.moveTo(0,2);ctx.lineTo(5,7);ctx.lineTo(10,2);
  } else {
    if(s==="右转") ctx.scale(-1,1);
    ctx.moveTo(7,8);ctx.lineTo(7,0);ctx.quadraticCurveTo(7,-4,3,-4);
    ctx.lineTo(-8,-4);ctx.moveTo(-3,-9);ctx.lineTo(-8,-4);ctx.lineTo(-3,1);
  }
  ctx.stroke();
  ctx.restore();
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
type RenderArgs = [route: Route, progress: Step, tiles: Terrain[], live?: NavigationFrame, cues?: Cues];
// Live quick access owns a single 360×510 canvas. No roundtrip through a
// data URL or React on a turn. Reset the clip and transform between draws.
export function paintPanel(canvas:HTMLCanvasElement,...args:RenderArgs) {
  const context=canvas.getContext("2d")!;
  context.save();
  try {
    context.clearRect(0,0,canvas.width,canvas.height);
    context.scale(1.5,1.5);
    draw(context,undefined,...args);
  } finally {
    context.restore();
  }
}

export function paint(...args:RenderArgs):string {
  const canvas=hudCanvas();
  paintPanel(canvas,...args);
  return canvas.toDataURL("image/png");
}

export function compose(layers:Layers,...args:RenderArgs):Scene {
  layers.begin();
  draw(null,layers,...args);
  return layers.finish();
}

function draw(context:CanvasRenderingContext2D|null,layers:Layers|undefined,
    route:Route,progress:Step,tiles:Terrain[],live?:NavigationFrame,cues?:Cues) {
  let ctx=context!;
  const {index,collected,visited,countdown}=progress;
  const pin=(route as PlannedRoute).points[index];
  const stage=cues?.stage, path=cues?.returning;
  const transfer=cues?.crossingMap;
  // No target or line may bridge two unrelated coordinate systems.
  const story=pin.north?.story ? pin.north.gate : undefined;
  if (transfer || story) {
    const correction=(cues?.recent ?? -1)>=0;
    const title=transfer ? "切图 · "+transfer.label : story![0];
    const action=transfer ? "到达后确认，继续跑图" : "随剧情核对 · "+pin.script!.no;
    const hint=transfer ? transfer.hint : pin.tip;
    const card=(c:CanvasRenderingContext2D)=>{
      c.beginPath();c.roundRect(1,233,238,106,13);
      c.fillStyle="#081825f7";c.fill();
      c.textAlign="left";c.fillStyle="#7cf3df";c.font=font(17,700);
      c.fillText(title,11,255,218);
      c.fillStyle="#ffdb74";c.font=font(13,600);
      c.fillText(cues?.unsaved ? "进度未保存，请打开侧栏" : correction ? "上一站待核 · 确认键补记已收" : action,11,274,218);
      instruction(c,hint);
    };
    if (layers) layers.stamp("map"+title+hint+action+String(cues?.unsaved)+correction,{x:120,y:286},240,108,card,0,2);
    else card(ctx);
    return;
  }
  const leg=legFor(route,index,progress.from,progress.reviewing ? pin.script?.via?.length : stage?.index);
  const {start,direction}=leg;
  // A far-away player fix would put the teleport destination off the
  // compass. Show the public destination north-up until the player arrives.
  const remote=path && (leg.teleport || (path.passage && !path.index)) && live?.fix &&
    Math.hypot(live.fix.x-leg.target.x,live.fix.y-leg.target.y)>80;
  const fix=remote ? null : live?.fix ?? null;
  const heading=fix && Number.isFinite(live?.heading) ? live!.heading : null;
  // A transfer changes the instruction and suppresses walking directions.
  // It must never replace a live camera with the destination preview.
  const crossing=leg.crossing && (leg.scripted || !fix || Math.hypot(leg.target.x-fix.x,leg.target.y-fix.y)>240);
  const transport=leg.scripted && (leg.teleport || crossing);
  const mark=stage?.last;
  const back=!transport && stage?.frozen && fix && mark?.x!==undefined && mark.y!==undefined
    ? {...leg.target,x:mark.x,y:mark.y,name:"上次停留处"} : null;
  const target=back ?? leg.target;
  const searching=!remote && !fix && Boolean(live || cues?.cameraStatus);
  const from=fix ?? start;
  const distance=Math.hypot(target.x-from.x,target.y-from.y);
  const completed=visited.length+collected.length;
  const finished=!progress.reviewing && completed===route.points.length;
  const done=collected.includes(target.id);
  const via=stage?.via;
  const reward=pin.script && !progress.reviewing ? nextReward(pin.script,stage?.index ?? 0) : pin.script;
  const layerManual = !via && (route.mapId===9 || !!pin?.layer);
  const manual = !back && (stage?.rewardOnly || stage?.confirmTransfer || layerManual || (!via && !!pin.script?.field) || (!!pin.script && (cues?.auto===false || ((via ? via.manual : pin.script.manual) && cues?.careful!==false))));
  const label=path ? String(path.index+1) : back ? "断点" : crossing ? "门" : transport ? "传" : via && via.t==null ? "途经" :
    reward?.no.match(/\d+(?:[–-]\d+)?/)?.[0] ?? String(index+1);
  const chart=live?.chart;
  const terrain=paintCompass(context,{
    area:leg,fix,heading,start,target,
    chart:chart && {...chart,image:chart.canvas},tiles,anchors:cues?.anchors ?? [],
    label,link:!transport && !crossing && !finished && !done && !leg.clipped,done,
  },layers);
  const gold="#ffdb74",mint="#7cf3df";
  function text(s:string,x:number,y:number,size:number,max:number,color:string,weight=600){
    ctx.fillStyle=color;ctx.font=font(size,weight);ctx.fillText(s,x,y,max);
  }
  const missing=cues?.loading ? "正在加载地形" : cues?.offline ? "未缓存此处地形" :
    cues?.retrying ? "地形暂缺 · 将重试" : "地形加载失败";
  const status=live?.status?.replace("参考图加载失败，稍后重试","地图重试中")
    .replace("正在加载区域地标","加载地标中").replace("正在读取离线地图","读取离线图");
  const cue=path && !path.index && path.passage ? "先过密道"
    : path && leg.teleport && (!fix || distance>=14) ? "请手动传送"
    : fix && crossing && via?.portalCue ? via.portalCue
    : path && fix && distance<(leg.teleport ? 14 : 7) ? "已到附近"
    : searching ? (status || (cues?.cameraStatus?.includes("正在") ? "等待定位" : "定位暂停"))
    : back && fix ? "回断点 · "+turnCue(fix,back,heading)
    : transport && fix && distance<7 ? "已到达附近"
    : transport ? (leg.teleport ? "请手动传送" : via?.portalCue ?? "穿过空中传送门")
    : stage?.frozen ? "偏航 · 断点已保留"
    : pin.script && fix && distance<7 ? (via ? "已到途经点" : "附近 · 核对高差")
    : crossing ? "先走空中传送门"
    : fix ? turnCue(fix,target,heading)
    : leg.teleport ? "从锚点出发" : direction==="原地" ? "原地查看" : "往"+direction;
  const checking=pin.script?.field==="check";
  const message=cues?.needsStones ? "等待核对" : finished && cues?.countryPending!==undefined ?
    cues.countryPending ? "待核 "+cues.countryPending : "全境已确认" : finished ? (collected.length===route.points.length ? (pin.sectionId?.includes(":field:") ? "本线已确认" : checking ? "本线已核对" : "本线已收齐") : "已走完 · 待核 "+visited.length)
    : done ? (checking ? "已核对" : "已收集") : countdown ? countdown+" 秒后切换" : cue;
  const title=path ? (path.errand ? path.errand.label+" " : path.trip==="camp" ? "营地 " : path.trip==="quartz" ? "红石 " : path.trip==="oculus" ? "取瞳 " : path.trip==="ability" ? "借力 " : path.trip==="recheck" ? "回查 " : path.trip==="seed" ? "取种 " : path.trip==="riddle" ? "纸条 " : path.trip==="book" ? "找书 " : path.trip==="entrance" ? (path.view.mapId===7 ? "登岛 " : path.view.mapId===34 || path.view.mapId===36 || /^guide:(蒙德|枫丹|纳塔|挪德卡莱|霜月|至冬|空之神殿):field:/.test(pin.sectionId ?? "") ? "入口 " : "进洞 ") : "返程 ")+(path.index+1)+"/"+(path.end+1) : pin.script?.field && !via && route.mapId===9 ? pin.name.replace("的宝箱","箱")+" "+(index+1) : reward ? reward.no.replace(/^箱 /,"宝箱 ").replace(" · 主线核对"," · 主线") : target.name;
  const preview=!searching && cues?.manualPreview ? "定位未开 · 开始跟跑" :
    transport || crossing ? "目的地 · 北向上" : "路线预览 · 北向上";
  const state=progress.reviewing ? (cues?.reviewNote ? "复核 · "+cues.reviewNote : "复核") : cues?.paused ? "切点暂停" :
    !fix && live?.help ? "预览 · 侧栏看提示" : !fix ? preview : (heading==null ? "北向上 · " : "")+"约 "+Math.round(distance)+" 格";
  const place=pin.chapter?.name.replace(/^岩神瞳 · /,"").split(" · ")[0] ?? pin.anchor?.place ?? route.area;
  const tag=pin.layer ? ["","地下","水下","水下洞穴","高空"][pin.layer]+" · " : "";
  const action=via?.name.replace(/^沉玉谷·/,"").replace("七天神像","神像")
    .replace(/([东西南北])侧/,"$1").replace(/^先接近 /,"接近");
  // Keep the next target's directions visible while offering a correction.
  const last=cues && cues.recent>=0 ? (route as PlannedRoute).points[cues.recent] : null;
  const correction=last && cues?.recentKey && (!via || cues.needsStones)
    ? cues.recentKey+" 补记 "+(last.script?.no ?? "第 "+(cues.recent+1)+" 点") : "";
  const detail=path ? (path.index===path.steps.length-1 && path.floor ? path.floor+" · " : "")+target.name : correction || (back ? back.name : via && action
    ? action.length>6 ? action : (stage.index+1)+"/"+stage.total+" "+action
    : tag+place);
  const showAnchor=leg.teleport && (!fix || distance>140) && !finished;
  const next=countdown && progress.ahead?.length ? legFor(route,progress.ahead[0],index) : null;
  const outgoing=!next ? "" : next.crossing ? (route as PlannedRoute).points[progress.ahead![0]].script?.via?.[0]?.portalCue ?? "乘风场进入空中传送门" : next.teleport ? "建议传送 · "+next.start.name
    : next.distance<4 ? "同一位置，留意高差" : "往"+next.direction+"约"+next.distance+"格";
  const hint=cues?.unsaved ? "进度保存失败，请检查本机存储。"
    : path ? target.tip
    : cues?.needsStones ? "靖世九柱需九颗追叙之石。\n打开侧栏核对、补收或暂缓。"
    : cues?.detour ? cues.detour
    : finished && cues?.countryPending!==undefined ? (cues.countryPending ? "全境仍有 "+cues.countryPending+" 处待核，打开地区里的待回访查看。" : "本地区已收录的目标均已确认。")
    : finished ? (visited.length ? "本线待核 "+visited.length+" 个，已确认 "+collected.length+" 个。" : "本条路线的目标均已确认。")
    : layerManual && !pin.script ? "地下或水下目标等待确认 · 定位仅参考平面位置"
    : back ? "回到上次停留处后继续当前步骤。"
    : leg.teleport && cues?.departure ? cues.departure
    : transport && fix && distance<7 && !via?.portalCue ? "核对当前位置，已到达可完成这一步。"
    : pin.script ? target.tip
    : crossing ? "三只仙灵归位后，乘风场进入传送门。"
    : showAnchor ? start.name+"\n传送后往"+direction+(leg.distance ? "约"+leg.distance+"格" : "")
    : next ? "下一站 · "+next.target.name+"\n"+outgoing
    : target.tip;
  const tint=searching && !finished && !done ? gold : mint;
  const degrees=/^([左右]转) (\d+)°$/.exec(message);
  const units=/^约 (\d+) 格$/.exec(state);
  const arrow=degrees?.[1] ?? (message==="直行" || message==="向后转" ? message : "");
  const confirm=!path && manual && !correction && !cues?.needsStones && !finished && !done && !progress.reviewing && !cues?.paused;
  function card(){
    ctx.beginPath();ctx.roundRect(1,233,238,106,13);
    ctx.fillStyle="#081825f7";ctx.fill();
    ctx.lineWidth=1.2;ctx.strokeStyle="#b6d5e49c";ctx.stroke();
    ctx.textAlign="right";
    text(title,229,255,17,102,gold,700);
    if(confirm) {
      if(via) text((stage.index+1)+"/"+stage.total,164,274,13,39,"#d1e9f6");
      ctx.beginPath();ctx.roundRect(169,259,61,18,5);
      ctx.fillStyle="#ffdb7426";ctx.fill();
      text("手动确认",226,273,13,54,gold,700);
    } else text(detail,229,274,13,106,correction ? gold : "#d1e9f6");
    ctx.fillStyle="#aac8df4d";ctx.fillRect(11,280,218,1);
    ctx.textAlign="left";
    instruction(ctx,hint);
  }
  function turn(){
    ctx.textAlign="left";
    if(arrow)turnIcon(ctx,arrow,tint);
    text(message,arrow ? 37 : 11,256,arrow ? 20 : 17,arrow ? 86 : 110,tint,700);
  }
  function sub(){ctx.textAlign="left";text(state,11,274,13,108,"#d1e9f6");}
  function warning(){ctx.textAlign="center";text(missing,120,189,12,128,"#ffdd9a");}
  // Changing angles and distances reuse the same glyphs through a full turn.
  function reading(sheet:Layers,prefix:string,n:string,suffix:string,size:number,color:string) {
    const angle=suffix==="°",y=angle ? 256 : 274;
    let x=11;
    function put(s:string,advance:number,icon=false) {
      const anchor=x+advance/2;
      sheet.stamp("glyph"+size+color+s,{x:anchor,y:y-size*.36},advance+4,size+8,c=>{
        if(icon)turnIcon(c,s,color);
        c.textAlign="left";c.font=font(size,angle ? 700 : 600);c.fillStyle=color;
        c.fillText(s,x+(icon ? 26 : 0),y,advance-(icon ? 26 : 0));
      });
      x+=advance;
    }
    put(prefix,angle ? 66 : size,angle);
    x+=3;
    for(const digit of n) put(digit,angle ? 12 : 8.5);
    if(!angle) x+=3;
    put(suffix,angle ? 9 : size);
  }
  if(layers) {
    if(!terrain) layers.stamp("error"+missing,{x:120,y:185},136,22,c=>{ctx=c;warning();});
    layers.stamp(JSON.stringify([title,detail,!!correction,confirm,hint,confirm && via ? [stage.index,stage.total] : null]),{x:120,y:286},240,108,c=>{ctx=c;card();},0,2);
    if(degrees) reading(layers,degrees[1],degrees[2],"°",20,tint);
    else layers.stamp("cue"+tint+message,{x:66,y:249},116,28,c=>{ctx=c;turn();});
    if(units) reading(layers,"约",units[1],"格",13,"#d1e9f6");
    else layers.stamp("mode"+state,{x:66,y:270},116,22,c=>{ctx=c;sub();});
  } else {
    if(!terrain) warning();
    card();turn();sub();
  }
}
