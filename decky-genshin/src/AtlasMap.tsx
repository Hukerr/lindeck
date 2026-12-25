import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { DialogButton, Focusable } from "@decky/ui";
import { overviewImage } from "./hud";
import type { ReturnPath } from "./returnPath";
import { plannedLeg, type Category, type PlannedRoute } from "./planner";
import { floors, geometry, hit, neighbours, player, type Geometry, type View, type XY } from "./atlasView";

type Props = {
  route: PlannedRoute;
  index: number;
  collected: number[];
  visited: number[];
  online: boolean;
  fix?: XY | null;
  heading?: number | null;
  stage?: number;
  bookmark?: XY;
  returning?: ReturnPath;
  preview?: boolean;
  onSelect: (index: number) => void;
};
const views = [["all", "全图"], ["part", "本段"], ["current", "当前"], ["origin", "起点"]] as const;
const ink = "#102535", gold = "#ffd16a", cyan = "#6fe9ff", mint = "#62e4a2", orange = "#ff9262";
const marks = {
  chest:  { icon:"■", label:"宝箱", color:gold },
  oculus: { icon:"◆", label:"神瞳", color:"#8bafff" },
  puzzle: { icon:"●", label:"解谜", color:"#d4a3ff" },
  extra:  { icon:"▲", label:"其他收集物", color:"#ff94b8" },
};

// Progress takes precedence over category colour. Keep the silhouette and
// hollow centre so category and floor remain readable once a pin is visited.
function mixedPin(ctx: CanvasRenderingContext2D, category: Category, {x,y}: XY,
                  radius: number, dense: boolean, hollow: boolean, status?: string) {
  const color = status ?? marks[category].color;
  const r = radius;
  ctx.beginPath();
  if (category === "chest") {
    ctx.rect(x-r*.86,y-r*.86,r*1.72,r*1.72);
  } else if (category === "oculus") {
    ctx.moveTo(x,y-r*1.26); ctx.lineTo(x+r*1.2,y);
    ctx.lineTo(x,y+r*1.26); ctx.lineTo(x-r*1.2,y); ctx.closePath();
  } else if (category === "extra") {
    ctx.moveTo(x,y-r*1.35); ctx.lineTo(x+r*1.2,y+r); ctx.lineTo(x-r*1.2,y+r); ctx.closePath();
  } else {
    ctx.arc(x,y,r,0,Math.PI*2);
  }
  ctx.fillStyle = hollow ? ink : color; ctx.fill();
  ctx.strokeStyle = hollow ? color : ink;
  ctx.lineWidth = dense ? (hollow ? 1.6 : 1.25) : (hollow ? 3 : 2.5); ctx.stroke();
}

// Trace the public route only. The numbered badges move away from stacked
// entrances and rewards, while their leader lines stay on the real pins.
function paintReturn(ctx:CanvasRenderingContext2D,view:Geometry,path:ReturnPath,background:HTMLCanvasElement|null) {
  ctx.save();
  ctx.fillStyle=ink;
  ctx.fillRect(0,0,512,512);
  if (background) {
    ctx.globalAlpha=.85;
    ctx.drawImage(background,0,0,512,512);
    ctx.globalAlpha=1;
  } else {
    ctx.strokeStyle="#87ced432";
    for(let n=32;n<512;n+=32) {
      ctx.beginPath();
      ctx.moveTo(0,n);ctx.lineTo(512,n);
      ctx.moveTo(n,0);ctx.lineTo(n,512);
      ctx.stroke();
    }
  }
  const points=path.steps.map((s,i)=>view.project(i===0 ? s.warpPin ?? s : s));
  const dot=(p:XY,r:number,fill:string,stroke:string)=>{
    ctx.beginPath();ctx.arc(p.x,p.y,r,0,Math.PI*2);
    ctx.fillStyle=fill;ctx.fill();ctx.strokeStyle=stroke;ctx.lineWidth=4;ctx.stroke();
  };
  const line=(a:XY,b:XY,color:string,width:number)=>{
    ctx.beginPath();ctx.moveTo(a.x,a.y);ctx.lineTo(b.x,b.y);
    ctx.strokeStyle=color;ctx.lineWidth=width;ctx.stroke();
  };
  for(let i=1;i<points.length;++i) {
    if(path.steps[i].mode==="portal" || path.steps[i].mode==="teleport" ||
        path.steps[i-1].name==="蛇回捷径") continue;
    line(points[i-1],points[i],ink,9);
    ctx.setLineDash([14,8]);
    line(points[i-1],points[i],i===path.index ? gold : "#f5f5ee",5);
    ctx.setLineDash([]);
  }
  const badges:XY[]=[{x:31,y:31}];
  for(const p of points) {
    let at=p;
    // Leave room at every pin for the player and the last-fix flag.
    // Alternate sides before moving further away on crowded floors.
    for(let r=64;r<=480;r+=32) {
      const count=r/4;
      const spots=Array.from({length:count},(_,i)=>{
        const a=Math.PI*(i%2+2*Math.floor(i/2)/count);
        return {x:p.x+r*Math.cos(a),y:p.y+r*Math.sin(a)};
      });
      const spot=spots.find(q=>q.x>32 && q.x<480 && q.y>32 && q.y<480 &&
        badges.every(b=>Math.hypot(q.x-b.x,q.y-b.y)>62) &&
        points.every(b=>Math.hypot(q.x-b.x,q.y-b.y)>56));
      if (spot) {at=spot;break;}
    }
    badges.push(at);
    if(at.x!==p.x || at.y!==p.y) {
      line(p,at,ink,7);line(p,at,"#fff",3);
    }
  }
  points.forEach((p,i)=>dot(p,9,i===path.index ? gold : "#fff",ink));
  ctx.textAlign="center";ctx.textBaseline="middle";
  ctx.font="bold 27px sans-serif";
  dot(badges[0],22,ink,"#c7e4ff");ctx.fillStyle="#fff";ctx.fillText("N",31,32);
  points.forEach((_,i)=>{
    const at=badges[i+1];
    const color=i===0 ? cyan : i===path.end ? "#ff99bd" : "#def9ee";
    if(i===path.index) dot(at,29,gold,ink);
    dot(at,22,color,ink);
    ctx.fillStyle=ink;ctx.fillText(String(i+1),at.x,at.y+1);
  });
  ctx.restore();
}

function paintAtlas(
  ctx: CanvasRenderingContext2D, view: Geometry, route: PlannedRoute, index: number,
  done: Set<number>, seen: Set<number>, background: HTMLCanvasElement | null, stage=0,
) {
  const { origin, pins, first, target, mode } = view;
  ctx.save();
  ctx.fillStyle = ink;
  ctx.fillRect(0, 0, 512, 512);
  if (background) {
    ctx.globalAlpha = .8;
    ctx.drawImage(background, 0, 0, 512, 512);
    ctx.globalAlpha = 1;
  } else {
    ctx.strokeStyle = "#87ced421";
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let n = 32; n < 512; n += 32) {
      ctx.moveTo(0, n); ctx.lineTo(512, n);
      ctx.moveTo(n, 0); ctx.lineTo(n, 512);
    }
    ctx.stroke();
  }
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  const circle = (at: XY, r: number, fill: string, stroke: string, width: number) => {
    ctx.beginPath(); ctx.arc(at.x, at.y, r, 0, Math.PI * 2);
    ctx.fillStyle = fill; ctx.fill();
    ctx.strokeStyle = stroke; ctx.lineWidth = width; ctx.stroke();
  };
  // No line joins unrelated shards or crosses a suggested fast-travel gap.
  const dense = pins.length > 90;
  ctx.beginPath();
  for (let j = 1; j < pins.length; j++) {
    const p = pins[j], prev = pins[j - 1];
    if (p.point.script || prev.i + 1 !== p.i || prev.point.sectionId !== p.point.sectionId || plannedLeg(route, p.i).teleport) continue;
    ctx.moveTo(prev.x, prev.y); ctx.lineTo(p.x, p.y);
  }
  ctx.lineWidth = dense ? 1.5 : 3;
  ctx.strokeStyle = dense ? "#ffebaf82" : "#ffebafda";
  ctx.stroke();
  // The current walk begins at the anchor when zoomed into a section.
  const lead = target.i === first || mode === "current" ? origin : view.project(plannedLeg(route, target.i).start);
  if (target.point.script) {
    for (const p of pins) {
      const points=p.point.script?.via ?? [];
      for (let j=0;j<=points.length;j++) {
        const leg=plannedLeg(route,p.i,p.i-1,j);
        const a=view.project(leg.start), b=view.project(leg.target);
        const active=p.i===index && j===stage;
        if (!leg.teleport && !leg.crossing) {
          ctx.beginPath(); ctx.moveTo(a.x,a.y); ctx.lineTo(b.x,b.y);
          if (points[j]?.mode==="glide") ctx.setLineDash([6,6]);
          ctx.strokeStyle=active ? gold : "#ffebafad";
          ctx.lineWidth=active ? 5 : dense ? 1.5 : 3;
          ctx.stroke(); ctx.setLineDash([]);
        }
        if (points[j]) circle(b,active ? 10 : dense ? 3 : 5,active ? gold : ink,active ? "#fff" : cyan,2);
      }
    }
  } else if (lead.x >= 0 && lead.x < 512 && lead.y >= 0 && lead.y < 512) {
    ctx.beginPath(); ctx.moveTo(lead.x, lead.y); ctx.lineTo(target.x, target.y);
    ctx.lineWidth = 6; ctx.strokeStyle = "#102535ca"; ctx.stroke();
    ctx.setLineDash([7, 7]); ctx.lineWidth = 3; ctx.strokeStyle = "#fff"; ctx.stroke();
    ctx.setLineDash([]);
  }
  const radius = dense ? (pins.length > 500 ? 3.4 : 4.6) : 7;
  const mixed = route.kind === "一条龙" || !!target.point.script;
  for (const p of pins) {
    const status = done.has(p.point.id) ? mint : seen.has(p.point.id) ? cyan : undefined;
    if (mixed) {
      mixedPin(ctx,p.point.category,p,radius,dense,p.point.layer!==0,status);
      continue;
    }
    const color = status ?? gold;
    // Hollow markers distinguish underground or underwater pins on the surface map.
    if (p.point.layer !== 0) circle(p, radius, ink, color, dense ? 1.5 : 3);
    else circle(p, radius, color, ink, dense ? 1.25 : 2.5);
  }
  // Both symbols stay on their exact coordinates. At very small distances,
  // use a shared caption and nest the target dot in the anchor outline.
  const separation = Math.hypot(origin.x - target.x, origin.y - target.y);
  const stacked = separation < 12;
  const occupied = [
    [0, 0, 54, 54],
    ...[target, origin].map(p => [p.x - 24, p.y - 24, p.x + 24, p.y + 24]),
  ];
  function label(at: XY, value: string, color: string, primary = false) {
    ctx.font = `${primary ? 700 : 500} ${primary ? 21 : 19}px "Noto Sans CJK SC", sans-serif`;
    const width = Math.min(205, Math.ceil(ctx.measureText(value).width) + 18);
    const height = 32;
    const gap = primary ? 35 : 6;
    const slots = [[0,-1],[0,1],[1,0],[-1,0],[1,-1],[-1,1],[1,1],[-1,-1]].map(([dx, dy]) => {
      const x = Math.round(at.x - width / 2 + dx * (width / 2 + gap));
      const y = Math.round(at.y - height / 2 + dy * (height / 2 + gap));
      // Prefer an open patch of terrain so a caption cannot hide the next tap.
      const blocked = !dense && pins.some(p => p.x >= x-7 && p.x <= x+width+7 && p.y >= y-7 && p.y <= y+height+7);
      return { x, y, blocked };
    });
    for (const {x, y, blocked} of slots.sort((a,b) => Number(a.blocked) - Number(b.blocked))) {
      if (blocked && !primary) continue;
      if (x < 4 || y < 4 || x + width > 508 || y + height > 508) continue;
      if (occupied.some(([l, t, r, b]) => x < r && x + width > l && y < b && y + height > t)) continue;
      occupied.push([x - 5, y - 5, x + width + 5, y + height + 5]);
      if (primary) {
        ctx.beginPath(); ctx.moveTo(at.x, at.y); ctx.lineTo(x+width/2, y+height/2);
        ctx.lineWidth = 6; ctx.strokeStyle = ink; ctx.stroke();
        ctx.lineWidth = 3; ctx.strokeStyle = color; ctx.stroke();
      }
      ctx.beginPath(); ctx.roundRect(x, y, width, height, 8);
      ctx.fillStyle = primary ? "#071823ed" : "#0a2439be"; ctx.fill();
      ctx.textAlign = "center"; ctx.textBaseline = "middle"; ctx.fillStyle = color;
      ctx.fillText(value, x + width / 2, y + height / 2, width - 14);
      return true;
    }
    return false;
  }
  const anchorName = view.anchor.kind==="passage" ? "密室" : mode === "current" ? (view.anchor.kind === "statue" ? "神像" : "锚点") : "起点";
  const category = target.point.category;
  const pointName = target.point.script?.no ?? ((mixed ? category === "extra" ? target.point.name : marks[category].label
    : target.i === index ? "当前" : "首站") + " " + (target.i + 1));
  const action=target.i===index ? target.point.script?.via?.[stage] : undefined;
  if (action?.t!=null) label(view.project(action),action.name,gold,true);
  if (stacked) label(origin, `${anchorName} · ${pointName}`, cyan, true);
  else {
    label(origin, anchorName, cyan, true);
    label(target, pointName, "#ffdfac", true);
  }
  const r = stacked ? 16 : Math.min(11, separation * .31);
  ctx.save();
  ctx.translate(origin.x, origin.y); ctx.rotate(Math.PI / 4);
  ctx.fillStyle = ink; ctx.fillRect(-r, -r, 2*r, 2*r);
  ctx.strokeStyle = cyan; ctx.lineWidth = 4; ctx.strokeRect(-r, -r, 2*r, 2*r);
  ctx.restore();
  if (!stacked) circle(origin,r*.5,cyan,ink,1);
  const size = stacked ? 8 : Math.min(13, separation*.4);
  circle(target, size, done.has(target.point.id) ? mint : orange, "#fff", 3);
  let count = 0;
  for (const [name, at] of view.names) {
    if (name && label(at, name, "#f3f8ff") && ++count >= (dense ? 5 : 3)) break;
  }
  circle({ x: 27, y: 27 }, 19, "#102535e8", "#d2e6ef88", 1);
  ctx.textAlign = "center"; ctx.textBaseline = "middle";
  ctx.font = "bold 22px sans-serif"; ctx.fillStyle = "#fff"; ctx.fillText("N", 27, 28);
  ctx.restore();
}

// Separate overlay: a 3 Hz location stream must not redraw thousands of pins.
function drawPlayer(ctx: CanvasRenderingContext2D, at?: XY, heading?: number | null, overlap = false, mark?:XY) {
  ctx.clearRect(0,0,512,512);
  if (mark) {
    ctx.save();
    ctx.translate(mark.x,mark.y);
    ctx.beginPath(); ctx.moveTo(0,1); ctx.lineTo(0,-33); ctx.lineTo(24,-26); ctx.lineTo(0,-17);
    ctx.lineCap="round"; ctx.lineWidth=6; ctx.strokeStyle=ink; ctx.stroke();
    ctx.lineWidth=3; ctx.strokeStyle="#fff"; ctx.stroke(); ctx.fillStyle="#ff76ae"; ctx.fill();
    ctx.restore();
  }
  if (!at) return;
  ctx.save();
  ctx.translate(at.x, at.y);
  ctx.strokeStyle = ink; ctx.fillStyle = mint; ctx.lineWidth = 4;
  const direction = heading != null && Number.isFinite(heading);
  if (direction) ctx.rotate(heading * Math.PI / 180);
  if (overlap) {
    // Keep both the target and waypoint visible underneath a close player.
    ctx.beginPath(); ctx.arc(0,0,19,0,Math.PI*2);
    ctx.lineWidth = 6; ctx.stroke();
    ctx.lineWidth = 3; ctx.strokeStyle = mint; ctx.stroke();
    if (direction) {
      ctx.strokeStyle = ink;
      ctx.beginPath(); ctx.moveTo(0,-32); ctx.lineTo(10,-16); ctx.lineTo(-10,-16);
      ctx.closePath(); ctx.stroke(); ctx.fill();
    }
  } else if (direction) {
    ctx.beginPath(); ctx.moveTo(0,-22); ctx.lineTo(12,9); ctx.lineTo(0,4); ctx.lineTo(-12,9);
    ctx.closePath(); ctx.stroke(); ctx.fill();
  } else {
    ctx.beginPath(); ctx.arc(0,0,8,0,Math.PI*2); ctx.stroke(); ctx.fill();
  }
  ctx.restore();
}

type Zoom = { routeId: string; mode: View; group?: number[] };
export const AtlasMap = memo(function AtlasMap({ route, index, collected, visited, online, onSelect, fix, heading, stage, bookmark, returning, preview }: Props) {
  const guided=!!route.points[index].script;
  const initial=returning ? "current" : guided ? "part" : "all";
  const [zoom, setZoom] = useState<Zoom>({ routeId: route.id, mode: initial });
  const mode = route.id === zoom.routeId ? zoom.mode : initial;
  const wide=!!returning && mode==="all";
  const view = useMemo(() => geometry(route, mode, index, wide ? 1280 : 0), [route, mode, index, wide]);
  const group = useMemo(() => mode !== "current" ? []
    : zoom.group?.includes(index) ? zoom.group : neighbours(route,index), [mode,zoom,route,index]);
  const canvas = useRef<HTMLCanvasElement>(null);
  const overlay = useRef<HTMLCanvasElement>(null);
  const [tiles, setTiles] = useState<{ key: string; image: HTMLCanvasElement | null }>();
  const { x, y, span } = view.area;
  const key = span <= 32768 ? `${online}/${route.mapId ?? 2}/${x}/${y}/${span}` : "";
  useEffect(() => {
    if (!key) return;
    let stale = false;
    const timer = setTimeout(() => {
      void overviewImage(view.area, online).then(image => {
        if (!stale) setTiles({ key, image });
      }).catch(() => { if (!stale) setTiles({ key, image: null }); });
    }, 100);
    return () => { stale = true; clearTimeout(timer); };
  }, [key, online, x, y, span]);
  const image = tiles?.key === key ? tiles.image : null;
  useLayoutEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (!ctx) return;
    if (returning) paintReturn(ctx,view,returning,image);
    else paintAtlas(ctx, view, route, index, new Set(collected), new Set(visited), image,stage);
  }, [view, route, index, collected, visited, image, stage, returning]);
  const me = player(view,fix);
  const mark=player(view,bookmark);
  const overlap = !!me && [view.origin,view.target,...(returning?.steps.map(view.project) ?? [])].some(p=>Math.hypot(me.x-p.x,me.y-p.y)<25);
  useLayoutEffect(() => {
    const ctx = overlay.current?.getContext("2d");
    if (ctx) drawPlayer(ctx, me, heading, overlap,mark);
  }, [me?.x, me?.y, heading, overlap,mark?.x,mark?.y]);

  function cycle() {
    const next = group[(group.indexOf(index)+1) % group.length];
    setZoom({routeId:route.id, mode:"current", group});
    onSelect(next);
  }
  function pick(e: MouseEvent<HTMLCanvasElement>) {
    const rect = e.currentTarget.getBoundingClientRect();
    const i = hit(view,{x:e.clientX-rect.left, y:e.clientY-rect.top},rect.width,rect.height);
    if (i === undefined) return;
    if (group.length > 1 && group.includes(i) && (i === index ||
        route.points[i].x === route.points[index].x && route.points[i].y === route.points[index].y)) return cycle();
    setZoom({routeId:route.id, mode:"current"});
    if (i !== index) onSelect(i);
  }
  const mapLabel = image ? (online ? "米游社底图" : "本地底图") : key && tiles?.key !== key ? "加载底图…" : "简图";
  if (returning) return <div style={{width:"100%",fontSize:12,color:"#cedfec"}}>
    <div style={{position:"relative",borderRadius:9,overflow:"hidden"}}>
      <canvas ref={canvas} width={512} height={512}
        aria-label={"北向上，"+returning.steps.map((v,i)=>(i+1)+" "+v.name).join("，")}
        style={{width:"100%",height:"auto",display:"block"}}/>
      <canvas ref={overlay} width={512} height={512} aria-hidden="true"
        style={{position:"absolute",inset:0,width:"100%",height:"100%",pointerEvents:"none"}}/>
    </div>
    <div style={{marginTop:3}}>北向上 · {mapLabel} · <span style={{color:gold}}>黄圈为当前步骤</span></div>
    <DialogButton style={{fontSize:13,width:"100%",padding:5,marginTop:4}}
      onClick={()=>setZoom({routeId:route.id,mode:wide ? "current" : "all"})}>
      {wide ? "放大看返程路线" : "缩小看所在区域"}
    </DialogButton>
    {(fix || mark) && <div>{fix && <span style={{color:mint}}>{me ? "绿色为我" : "我在图外"}</span>}
      {mark && <span style={{color:"#ff99bd"}}> ⚑ 上次定位</span>}</div>}
  </div>;
  const anchorTitle = view.anchor.kind==="passage" ? "跨图" : mode === "current" ? "附近" : mode === "part" ? "本段起点" : "起点";
  const point = view.target.point;
  return <div style={{ width: "100%", minWidth: 0, fontSize: 12, lineHeight: "18px", color: "#d0dce6" }}>
    <Focusable flow-children="row" style={{ display: "flex", gap: 5 }}>
      {views.map(([value, title]) => <DialogButton key={value}
        style={{ flex: 1, minWidth: 0, padding: "7px 0", fontSize: 13,
          ...(mode === value ? { background: "#126878", color: "#fff" } : {}) }}
        onClick={() => setZoom({ routeId: route.id, mode: value })}>{value==="current" && preview ? "近看" : title}</DialogButton>)}
    </Focusable>
    <div style={{ marginTop: 6, color: cyan, overflowWrap: "anywhere" }}>
      ◆ {anchorTitle} · {view.anchor.name}
    </div>
    <div style={{ display: "flex", alignItems:"center", justifyContent:"space-between", gap:6, margin:"2px 0 5px" }}>
      <span>{mode === "current" || mode === "origin" ? (route.mapId===9 ? "地下矿区" : floors[point.layer])+" · "+point.name :
        view.pins.length + " 个目标 · 点选放大"}</span>
      {group.length > 1 ?
        <DialogButton style={{ flexShrink:0, width:"auto", minWidth:0, padding:"5px 8px", fontSize:12 }} onClick={cycle}>
          切换附近 {group.indexOf(index)+1}/{group.length}
        </DialogButton>
        : <span style={{flexShrink:0}}>{mapLabel}</span>}
    </div>
    <div style={{position:"relative", borderRadius:9, overflow:"hidden"}}>
      <canvas ref={canvas} onClick={pick} width={512} height={512}
        aria-label={`${route.area}，北向上，${anchorTitle}${view.anchor.name}，${view.pins.length}个目标，${mapLabel}`}
        style={{ width: "100%", height: "auto", display: "block", cursor: "pointer", touchAction: "manipulation" }} />
      <canvas ref={overlay} width={512} height={512} aria-hidden="true"
        style={{position:"absolute", inset:0, width:"100%", height:"100%", pointerEvents:"none"}} />
    </div>
    {(guided || route.kind === "一条龙") && <div style={{ display:"flex", flexWrap:"wrap", gap:"0 7px", marginTop:4 }}>
      {Object.values(marks).map(m => <span key={m.icon} style={{color:m.color}}>{m.icon} {m.label}</span>)}
    </div>}
    <div style={{ display: "flex", flexWrap: "wrap", gap: "0 8px", marginTop: 4 }}>
      <span style={{ color: orange }}>◎ {view.target.i !== index ? "首站" : preview ? "预览" : "当前"}</span>
      {guided ? <span style={{color:gold}}>● 途经</span> : route.kind !== "一条龙" && <span style={{ color: gold }}>● 待找</span>}
      {bookmark && <span style={{color:"#ff98bd"}}>⚑ {mark ? "断点" : "断点在图外"}</span>}
      <span style={{ color: cyan }}>● 待核</span><span style={{ color: mint }}>● {point.script?.field==="check" ? "已核" : "已收"}</span>
      {fix && <span style={{ color: mint }}>{me ? (Number.isFinite(heading) ? "▲ 我" : "● 我") : "我在图外"}</span>}
      {route.mapId===9 ? <span>上下层会重叠，按文字核对高度</span> : view.pins.some(p => p.point.layer !== 0) && <span>{view.pins.some(p=>p.point.layer===4) ? "空心含高空或地下，核对层位" : "空心为地下或水下"}</span>}
      {group.length > 1 && <span>{mapLabel}</span>}
    </div>
  </div>;
});
