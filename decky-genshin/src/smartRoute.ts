import type { Ledger } from "./journey";
import type { PlannedPoint, PlannedRoute } from "./planner";

export const SNEZHNAYA = "guide:至冬";
export const NOD = "guide:挪德卡莱";
export const TEMPLE = "guide:空之神殿";
export const MOON = "guide:霜月";
export const MONDSTADT = "guide:蒙德";
export const NATLAN = "guide:纳塔";
export const SACRED_MOUNTAIN = "guide:远古圣山";
export const FONTAINE = "guide:枫丹";
export const OLD_SEA = "guide:旧日之海";
export const SUMERU = "guide:须弥";
export const INAZUMA = "guide:稻妻";
export const ENKANOMIYA = "guide:渊下宫";
export const switchNames:Readonly<Record<string,string>> = {
  [SNEZHNAYA]:"至冬七区连跑", [NOD]:"挪德卡莱七区连跑", [MONDSTADT]:"蒙德与雪山连跑", "guide:璃月":"地表全收", [INAZUMA]:"稻妻六岛连跑", [ENKANOMIYA]:"渊下宫连跑", [SUMERU]:"须弥四区连跑", [FONTAINE]:"枫丹八区连跑", [NATLAN]:"纳塔九区连跑",
};
export function supportsSwitch(id:string) {
  return typeof id==="string" && Object.prototype.hasOwnProperty.call(switchNames,id);
}

// Explicit side pickups, never a nearest-neighbour sort. Keep each
// section's first stop (door/warp owner) and every scripted action intact.
export function samePathStashes(walk:PlannedRoute,after:Readonly<Record<number,number>>) {
  const stops=new Map(walk.points.map(p=>[p.id,p]));
  const points=walk.points.slice();
  for (const [key,at] of Object.entries(after)) {
    const pin=stops.get(Number(key)),origin=stops.get(at);
    if (!origin || !pin || !pin.name.includes("藏物箱") || pin.script?.via?.length ||
        pin.sectionId!==origin.sectionId || pin.layer!==origin.layer || pin.anchor.id!==origin.anchor.id)
      throw Error("藏物箱分层或入口不符 "+key);
    points.splice(points.indexOf(pin),1);
    points.splice(points.indexOf(origin)+1,0,pin);
  }
  return {...walk,points};
}

export type SwitchMode = "continue" | "fill" | "added";

// The anchor is the first open reward on the old walk at the time of the
// switch. Keep that ID fixed even as the new walk advances past it.
export function compareWalks(old: PlannedRoute, target: PlannedRoute, log: Ledger, anchor: number | null) {
  if ((old.mapId ?? 2) !== (target.mapId ?? 2)) return;
  const previous = new Set(old.points.map(p => p.id));
  const boundary = anchor === null ? -1 : target.points.findIndex(p => p.id === anchor);
  if (anchor !== null && (!previous.has(anchor) || boundary < 0)) return;
  const confirmed = new Set(log.confirmed), visited = new Set(log.visited);
  const earlier: PlannedPoint[] = [];
  let collected = 0, checked = 0, pending = 0, added = 0, addedOpen = 0;
  let first: PlannedPoint | undefined, next: PlannedPoint | undefined;
  for (const [i, point] of target.points.entries()) {
    const extra = !previous.has(point.id);
    if (extra) added++;
    if (confirmed.has(point.id)) {
      if (point.script?.field==="check") checked++;
      else collected++;
    } else if (visited.has(point.id)) pending++;
    else {
      first ??= point;
      if (extra) addedOpen++;
      if (i < boundary) earlier.push(point);
      else next ??= point;
    }
  }
  const match = anchor === null ? undefined : {
    oldStop: old.points.findIndex(p => p.id === anchor) + 1, newStop: boundary + 1,
  };
  return { collected, checked, pending, added, addedOpen, earlier, first, next: next ?? first, anchor, match };
}
