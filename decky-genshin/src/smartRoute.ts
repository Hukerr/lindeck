import type { Ledger } from "./journey";
import type { PlannedPoint, PlannedRoute } from "./planner";

export const SUMERU = "guide:须弥";
export const INAZUMA = "guide:稻妻";
export const ENKANOMIYA = "guide:渊下宫";
export const switchNames:Readonly<Record<string,string>> = {
  "guide:璃月":"地表全收", [INAZUMA]:"稻妻六岛连跑", [ENKANOMIYA]:"渊下宫连跑", [SUMERU]:"须弥四区连跑",
};
export function supportsSwitch(id:string) {
  return typeof id==="string" && Object.prototype.hasOwnProperty.call(switchNames,id);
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
  let collected = 0, pending = 0, added = 0, addedOpen = 0;
  let first: PlannedPoint | undefined, next: PlannedPoint | undefined;
  for (const [i, point] of target.points.entries()) {
    const extra = !previous.has(point.id);
    if (extra) added++;
    if (confirmed.has(point.id)) collected++;
    else if (visited.has(point.id)) pending++;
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
  return { collected, pending, added, addedOpen, earlier, first, next: next ?? first, anchor, match };
}
