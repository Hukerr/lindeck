import { callable } from "@decky/api";
import { segment, type Route, type Progress } from "./routes";

type Tile = { x: number; y: number; side: number; webp: string };
type Picture = Tile & { image: HTMLImageElement };
const fetchMap = callable<[number, number, number], Tile[]>("map_tiles");

// The displayed guide never waits for tiles. The same canvas is used for the
// QAM preview and the external plane, so the two cannot show different steps.
export async function mapImages(route: Route, index: number): Promise<Picture[]> {
  const { x, y, span } = segment(route, index);
  const tiles = await fetchMap(x, y, span);
  return Promise.all(tiles.map(async tile => {
    const image = new Image();
    image.src = "data:image/webp;base64," + tile.webp;
    await image.decode();
    return { ...tile, image };
  }));
}

export function paint(route: Route, progress: Progress, tiles: Picture[]): string {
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
  const { index, collected } = progress;
  const { start, target, direction, x, y, span } = segment(route, index);
  const finished = collected.length === route.points.length;
  const done = collected.includes(target.id);
  const gold = "#ffdb84", mint = "#74f2cb", white = "#f8fbff";
  box(0, 0, 300, 124, 13, "#182736f5");
  box(6, 6, 112, 112, 9, "#253e49");
  ctx.save();
  ctx.clip();
  ctx.translate(6, 6);
  const project = (a: number, b: number) => [56 + (a - x) * 112 / span, 56 + (b - y) * 112 / span] as const;
  if (tiles.length) {
    for (const t of tiles) ctx.drawImage(t.image, t.x*112, t.y*112, t.side*112 + .35, t.side*112 + .35);
    box(0, 0, 112, 112, 0, "#04132130");
  } else {
    for (let k = 0; k < 112; k += 14) {
      box(k, 0, .5, 112, 0, "#b4e5ee2e");
      box(0, k, 112, .5, 0, "#b4e5ee2e");
    }
  }
  const [ax, ay] = project(start.x, start.y);
  const [bx, by] = project(target.x, target.y);
  for (const p of route.points) {
    if (p === start || p === target) continue;
    const [px, py] = project(p.x, p.y);
    dot(px, py, 3.5, "#172638");
    dot(px, py, 2.2, collected.includes(p.id) ? mint : white);
  }
  ctx.lineCap = "round";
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
  dot(ax, ay, 6, "#0e2736");
  dot(ax, ay, 4, mint);
  dot(bx, by, 10, "#0e2736");
  dot(bx, by, 8, done ? mint : gold);
  ctx.textAlign = "center";
  text(done ? "✓" : String(index+1), bx, by+4, 11, 14, "#0e2736", 800);
  ctx.textAlign = "left";
  box(2, 2, 16, 16, 6, "#0d1a2bbf");
  text("N", 6, 14, 11, 10, white, 800);
  if (!tiles.length) text("简图", 84, 106, 11, 25, white);
  ctx.restore();
  const accent = done ? mint : gold;
  text(route.kind + "  ·  " + route.area, 127, 20, 12, 126, "#bee1ee");
  text((index + 1) + "/" + route.points.length, 265, 20, 12, 29, white);
  text((finished ? "本线已收齐" : (done ? "已收集" : "往" + direction)) + "  " + target.name,
    127, 43, 16, 165, accent, 750);
  text("从" + start.name + "出发", 127, 62, 12, 165, mint);
  const lines: string[] = [];
  let line = "";
  ctx.font = '500 13px "Noto Sans CJK SC", sans-serif';
  for (const char of target.tip) {
    if (ctx.measureText(line + char).width > 162 && lines.length === 0) {
      lines.push(line);
      line = "";
    }
    line += char;
  }
  lines.push(line);
  lines.forEach((l,i) => text(l, 127, 82+i*17, 13, 165, white, 500));
  route.points.forEach((point, i) => {
    const width = 164 / route.points.length;
    box(127 + i*width, 110, width-2, 4, 2, collected.includes(point.id) ? mint : i === index ? gold : "#536774");
  });
  return canvas.toDataURL("image/png");
}
