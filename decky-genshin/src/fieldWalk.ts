import type { Anchor, PlannedPoint, PlannedRoute, Target } from "./planner";
import type { Via } from "./checkpoints";
import { guideLanding, guideTeleport } from "./courses";

// Public map annotations have no video episode or timestamp. Keep the raw
// official IDs here, and resolve them only against the owning map.
export type FieldStage = [
  anchor: number | null, title: string, stops: [id: number, tip: string, relatedId?: number][], entry?: string,
];
export type FieldSource = {
  mapId?: number; anchors: Anchor[]; all: {points: Target[]};
};

export function fieldBuilder(source: FieldSource) {
  const mapId = source.mapId ?? 2;
  const offset = mapId === 2 ? 0 : mapId * 10_000_000;
  const pins = new Map(source.all.points.map(p => [p.id - offset, p]));
  const anchors = new Map(source.anchors.map(p => [p.id - offset, p]));
  return function build(id: string, area: string, prefix: string, note: string,
                        stages: FieldStage[], check = false): PlannedRoute {
    const points: PlannedPoint[] = [];
    const used = new Set<number>();
    stages.forEach(([warp, title, stops, entry], order) => {
      const first = pins.get(stops[0]?.[0]);
      // Only the first marker inside the passage is known. Do not draw a
      // line from a sealed door to a nearby, inaccessible waypoint.
      const origin: Anchor | undefined = warp !== null ? anchors.get(warp) : first && entry
        ? {...first,kind:"passage",name:"穿过密道后核对首站",place:"密室"} : undefined;
      if (!origin || !first || (warp !== null && entry)) throw Error("缺少分段起点 " + id + "/" + warp);
      const anchor = warp === null ? origin : guideLanding(origin, mapId);
      const sectionId = id + ":s" + stops[0][0];
      stops.forEach(([key, tip, relatedId], i) => {
        const pin = pins.get(key);
        if (!pin || used.has(key)) throw Error("地图点缺失或重复 " + id + "/" + key);
        used.add(key);
        // A cross-map passage cannot be replaced by a warp to the nearest point.
        const via: Via[] = i || warp === null ? [] : [guideTeleport({
          name: origin.name, x: origin.x, y: origin.y, mode: "teleport",
          tip: "传送到" + origin.name + "。已在附近可直接完成这一步。",
        }, mapId)];
        const no = prefix + " " + (points.length + 1);
        points.push({...pin, tip, anchor, sectionId, chapter: {name:title, order, note:entry ?? note},
          script:{no, tip, via, manual:true, field:check ? "check" : "collect", relatedId}});
      });
    });
    if (!points.length) throw Error("缺少地图路线 " + id);
    return {id, area, kind:"攻略跟跑", start:points[0].anchor, points, mapId};
  };
}
