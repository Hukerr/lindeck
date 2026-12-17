import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { DialogButton, Focusable } from "@decky/ui";
import { overviewImage } from "./hud";
import { plannedLeg, type PlannedRoute } from "./planner";

type Props = {
  route: PlannedRoute;
  index: number;
  collected: number[];
  visited: number[];
  online: boolean;
  onSelect: (index: number) => void;
};
type XY = { x: number; y: number };
type View = "all" | "part" | "origin";
const views = [["all", "全图"], ["part", "本段"], ["origin", "起点"]] as const;
const ink = "#102535", gold = "#ffd16a", cyan = "#6fe9ff", mint = "#62e4a2", orange = "#ff9262";

// Each crop only depends on the public route. Changing progress or receiving a
// location fix must never result in a map request centred on the player's fix.
function geometry(route: PlannedRoute, mode: View, sectionId: string) {
  const rows = route.points.map((point, i) => ({ point, i }));
  const slice = mode === "part" ? rows.filter(r => r.point.sectionId === sectionId) : rows;
  const first = slice[0];
  const anchor = mode === "part" ? first.point.anchor : route.start;
  let left = anchor.x, right = left, top = anchor.y, bottom = top;
  const framed = mode === "origin" ? [first] : slice;
  for (const { point: p } of framed) {
    left = Math.min(left, p.x); right = Math.max(right, p.x);
    top = Math.min(top, p.y); bottom = Math.max(bottom, p.y);
  }
  const area = {
    x: Math.round((left + right) / 2),
    y: Math.round((top + bottom) / 2),
    span: Math.max(mode === "origin" ? 276 : 80, Math.ceil(Math.max(right - left, bottom - top) * 1.28)),
  };
  const project = (p: XY) => ({
    x: 256 + (p.x - area.x) * 512 / area.span,
    y: 256 + (p.y - area.y) * 512 / area.span,
  });
  const pins = slice.map(({ point, i }) => ({ point, i, ...project(point) }))
    .filter(p => p.x >= 5 && p.x <= 507 && p.y >= 5 && p.y <= 507);
  const names = new Map<string, XY>();
  for (const { point } of rows) {
    const a = point.anchor;
    const at = project(a);
    const place = a.place.replace(/·[东西南北]{1,2}$/, "");
    if (at.x > 18 && at.x < 494 && at.y > 18 && at.y < 494 && !names.has(place)) names.set(place, at);
  }
  return { area, pins, names, project, anchor, first: first.i, origin: project(anchor) };
}
type Geometry = ReturnType<typeof geometry>;

function paintAtlas(
  ctx: CanvasRenderingContext2D, view: Geometry, route: PlannedRoute, index: number,
  done: Set<number>, seen: Set<number>, background: HTMLCanvasElement | null,
) {
  const { origin, pins, first } = view;
  const current = pins.find(p => p.i === index);
  const target = current ?? pins.find(p => p.i === first)!;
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
    if (prev.i + 1 !== p.i || prev.point.sectionId !== p.point.sectionId || plannedLeg(route, p.i).teleport) continue;
    ctx.moveTo(prev.x, prev.y); ctx.lineTo(p.x, p.y);
  }
  ctx.lineWidth = dense ? 1.5 : 3;
  ctx.strokeStyle = dense ? "#ffebaf82" : "#ffebafda";
  ctx.stroke();
  // The current walk begins at the anchor when zoomed into a section.
  const lead = target.i === first ? origin : view.project(plannedLeg(route, target.i).start);
  if (lead.x >= 0 && lead.x < 512 && lead.y >= 0 && lead.y < 512) {
    ctx.beginPath(); ctx.moveTo(lead.x, lead.y); ctx.lineTo(target.x, target.y);
    ctx.setLineDash([7, 7]); ctx.lineWidth = 4; ctx.strokeStyle = "#fff"; ctx.stroke();
    ctx.setLineDash([]);
  }
  const radius = dense ? (pins.length > 500 ? 3.4 : 4.6) : 7;
  for (const p of pins) {
    const color = done.has(p.point.id) ? mint : seen.has(p.point.id) ? cyan : gold;
    circle(p, radius, color, ink, dense ? 1.25 : 2.5);
  }
  // Use a leader if both symbols would otherwise hide the first nearby chest.
  const near = Math.hypot(origin.x - target.x, origin.y - target.y) < 38;
  // Offset the label away from the target, retaining an exact anchor dot.
  const angle = Math.atan2(origin.y-target.y, origin.x-target.x);
  const clamp = (v: number) => Math.max(21,Math.min(491,v));
  const diamond = near ? {
    x: clamp(origin.x + Math.cos(angle)*48),
    y: clamp(origin.y + Math.sin(angle)*48),
  } : origin;
  if (near) {
    ctx.beginPath(); ctx.moveTo(origin.x, origin.y); ctx.lineTo(diamond.x, diamond.y);
    ctx.strokeStyle = "#fff"; ctx.lineWidth = 3; ctx.stroke();
    circle(origin,5,cyan,ink,2);
  }
  ctx.save();
  ctx.translate(diamond.x, diamond.y); ctx.rotate(Math.PI / 4);
  ctx.fillStyle = ink; ctx.fillRect(-11, -11, 22, 22);
  ctx.strokeStyle = "#fff"; ctx.lineWidth = 4; ctx.strokeRect(-11, -11, 22, 22);
  ctx.fillStyle = cyan; ctx.fillRect(-5, -5, 10, 10);
  ctx.restore();
  circle(target, 14, ink, "#fff", 3);
  circle(target, 9, done.has(target.point.id) ? mint : orange, ink, 1);

  // Keep text off the two most important map symbols and other labels.
  const occupied = [
    [0, 0, 54, 54],
    ...[target, diamond].map(p => [p.x - 18, p.y - 18, p.x + 18, p.y + 18]),
  ];
  function label(at: XY, value: string, color: string, primary = false) {
    ctx.font = `${primary ? 700 : 500} ${primary ? 21 : 19}px "Noto Sans CJK SC", sans-serif`;
    const width = Math.min(205, Math.ceil(ctx.measureText(value).width) + 18);
    const height = 32;
    for (const [dx, dy] of [[0,-1],[0,1],[1,0],[-1,0],[1,-1],[-1,1],[1,1],[-1,-1]]) {
      const gap = primary ? 22 : 6;
      const x = Math.round(at.x - width / 2 + dx * (width / 2 + gap));
      const y = Math.round(at.y - height / 2 + dy * (height / 2 + gap));
      if (x < 4 || y < 4 || x + width > 508 || y + height > 508) continue;
      if (occupied.some(([l, t, r, b]) => x < r && x + width > l && y < b && y + height > t)) continue;
      occupied.push([x - 5, y - 5, x + width + 5, y + height + 5]);
      ctx.beginPath(); ctx.roundRect(x, y, width, height, 8);
      ctx.fillStyle = primary ? "#071823ed" : "#0a2439be"; ctx.fill();
      ctx.textAlign = "center"; ctx.textBaseline = "middle"; ctx.fillStyle = color;
      ctx.fillText(value, x + width / 2, y + height / 2, width - 14);
      return true;
    }
    return false;
  }
  label(diamond, "起点", cyan, true);
  label(target, `${current ? "当前" : "首点"} ${target.i + 1}`, "#ffdfac", true);
  let count = 0;
  for (const [name, at] of view.names) {
    if (name && label(at, name, "#f3f8ff") && ++count >= (dense ? 5 : 3)) break;
  }
  circle({ x: 27, y: 27 }, 19, "#102535e8", "#d2e6ef88", 1);
  ctx.textAlign = "center"; ctx.textBaseline = "middle";
  ctx.font = "bold 22px sans-serif"; ctx.fillStyle = "#fff"; ctx.fillText("N", 27, 28);
  ctx.restore();
}

export const AtlasMap = memo(function AtlasMap({ route, index, collected, visited, online, onSelect }: Props) {
  const [zoom, setZoom] = useState<{ routeId: string; mode: View }>({ routeId: route.id, mode: "all" });
  const mode = route.id === zoom.routeId ? zoom.mode : "all";
  const sectionId = mode === "part" ? route.points[index].sectionId : "";
  const view = useMemo(() => geometry(route, mode, sectionId), [route, mode, sectionId]);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [tiles, setTiles] = useState<{ key: string; image: HTMLCanvasElement | null }>();
  const { x, y, span } = view.area;
  const key = online && span <= 32768 ? `${x}/${y}/${span}` : "";
  useEffect(() => {
    if (!key) return;
    let stale = false;
    const timer = setTimeout(() => {
      void overviewImage({ x, y, span }).then(image => {
        if (!stale) setTiles({ key, image });
      }).catch(() => { if (!stale) setTiles({ key, image: null }); });
    }, 100);
    return () => { stale = true; clearTimeout(timer); };
  }, [key, x, y, span]);
  const image = tiles?.key === key ? tiles.image : null;
  useLayoutEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (ctx) paintAtlas(ctx, view, route, index, new Set(collected), new Set(visited), image);
  }, [view, route, index, collected, visited, image]);

  // A second tap at the same place can select stacked or very close targets.
  const lastTap = useRef<{ view: Geometry; x: number; y: number; time: number; i: number }>();
  function pick(e: MouseEvent<HTMLCanvasElement>) {
    const rect = e.currentTarget.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const px = (e.clientX - rect.left) * 512 / rect.width;
    const py = (e.clientY - rect.top) * 512 / rect.height;
    const hits = view.pins.map(p => ({ i: p.i, d: Math.hypot(p.x - px, p.y - py) * rect.width / 512 }))
      .filter(p => p.d <= 14).sort((a, b) => a.d - b.d || a.i - b.i);
    if (!hits.length) return;
    const close = hits.filter(p => p.d < hits[0].d + 4);
    const last = lastTap.current;
    const repeated = last && last.view === view && e.timeStamp - last.time < 1600 &&
      Math.hypot(px - last.x, py - last.y) < 12;
    const selected = repeated ? (close.findIndex(p => p.i === last.i) + 1) % close.length : 0;
    const i = close[selected].i;
    lastTap.current = { view, x: px, y: py, time: e.timeStamp, i };
    onSelect(i);
  }
  const mapLabel = image ? "米游社底图" : key && tiles?.key !== key ? "加载底图…" : "离线简图";
  return <div style={{ width: "100%", minWidth: 0, fontSize: 12, lineHeight: "18px", color: "#d0dce6" }}>
    <Focusable flow-children="row" style={{ display: "flex", gap: 5 }}>
      {views.map(([value, title]) => <DialogButton key={value}
        style={{ flex: 1, minWidth: 0, padding: "7px 0", fontSize: 13,
          ...(mode === value ? { background: "#126878", color: "#fff" } : {}) }}
        onClick={() => setZoom({ routeId: route.id, mode: value })}>{title}</DialogButton>)}
    </Focusable>
    <div style={{ marginTop: 6, color: cyan, overflowWrap: "anywhere" }}>
      ◆ {mode === "part" ? "本段起点" : "路线起点"} · {view.anchor.name}
    </div>
    <div style={{ display: "flex", justifyContent: "space-between", margin: "2px 0 5px" }}>
      <span>{view.pins.length} 个目标 · 触摸选点</span>
      <span>{mapLabel}</span>
    </div>
    <canvas ref={canvas} onClick={pick} width={512} height={512}
      aria-label={`${route.area}路线图，北向上，起点${view.anchor.name}，共${view.pins.length}个目标`}
      style={{ width: "100%", height: "auto", display: "block", borderRadius: 9, cursor: "pointer", touchAction: "manipulation" }} />
    <div style={{ display: "flex", flexWrap: "wrap", gap: "0 10px", marginTop: 4 }}>
      <span style={{ color: orange }}>◎ 当前</span><span style={{ color: gold }}>● 待找</span>
      <span style={{ color: cyan }}>● 已到</span><span style={{ color: mint }}>● 已收</span>
    </div>
  </div>;
});
