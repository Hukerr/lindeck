import type { PlannedPoint } from "./planner";
import type { ReviewNote } from "./journey";

// The notebook records explicit observations, independently of visits. A
// chest can drop a seal, but collecting that chest proves no such drop.
export const northLimits:Record<string,number>={
  "370096385":3,fruit:24,bounties:3,
  "101943":3,"101944":3,"101945":3,"107103":3,"107104":3,
  "89171":3,"89172":3,"89173":3,"93475":3,"93476":3,"93477":3,
  "400099927":3,"400099928":3,
};
export const northItems:Record<string,string>={
  "370096385":"管控模块 · 零质点",
  "101943":"残香之引 · 雪葬之地","101944":"残香之引 · 寒峰之下","101945":"残香之引 · 冻土之上",
  "107103":"残香之引 · 特普洛绿洲","107104":"残香之引 · 新基捷城",
  fruit:"背包里的星星果",bounties:"酒馆累计已交证物",
  "89171":"恒月印磐 · 帕哈岛","89172":"恒月印磐 · 伦波岛","89173":"恒月印磐 · 希汐岛",
  "93475":"虹月印磐 · 烟硌山峰","93476":"虹月印磐 · 逐浪野","93477":"虹月印磐 · 虚海望",
  "400099927":"霜月印磐 · 月荡海","400099928":"霜月印磐 · 乌吉恩圈",
};
export type Notes={northDone:string[];northCounts:Record<string,number>};
export function savedNorth(saved:Partial<Notes>):Notes {
  const northCounts:Record<string,number>={};
  for (const [key,max] of Object.entries(northLimits)) {
    const n=saved.northCounts?.[key];
    if (Number.isInteger(n) && n!>0 && n!<=max) northCounts[key]=n!;
  }
  const northDone=Array.isArray(saved.northDone) ? [...new Set(saved.northDone.filter(k=>
    typeof k==="string" && /^(挪德卡莱|霜月|至冬|空之神殿)\/[a-zA-Z0-9]{1,32}$/.test(k)))].slice(0,160) : [];
  return {northCounts,northDone};
}
export function northKey(p:PlannedPoint) {
  return p.north?.gate && p.chapter?.gate ? p.sectionId.split(":")[1]+"/"+p.chapter.gate : undefined;
}
export function northItem(p:PlannedPoint) {
  if (!p.north) return;
  if (northLimits[p.id]) return String(p.id);
  if ([88492,88493].includes(p.id)) return "fruit";
  if ([88356,88396,88442].includes(p.id)) return "bounties";
  return undefined;
}
export function northHint(p:PlannedPoint,notes:Notes) {
  const gate=p.north?.gate,key=northKey(p),item=northItem(p);
  if (item) {
    const n=notes.northCounts[item] ?? 0;
    const amount=item==="fruit" ? 12 : item==="bounties" ? p.north!.need!.count : northLimits[item];
    return northItems[item]+" · 手记 "+n+"。"+(n<amount ?
      "这处需 "+amount+"，先看背包或任务进度。"+(item===String(p.id) ? (p.north?.tag===793 ? "零质点模块" : p.north?.tag===839 ? "残香之引" : "印磐")+"随机掉落，未齐可只留这处。" : "") :
      "数量已记够，现场确认后再记奖励。");
  }
  if (gate && key && (p.north?.story || !notes.northDone.includes(key))) return "「"+gate[0]+"」"+gate[1];
  if (p.north?.tag===682) return "先看基站是否已亮，送过的源珠只核对供能。";
  return undefined;
}
export function northReview(p?:PlannedPoint):ReviewNote|undefined {
  if (!p?.north) return;
  if (northItem(p) || p.name.endsWith("灵龛")) return "key";
  if (p.north.gate || p.north.story) return "quest";
  if (p.name==="限时挑战") return "challenge";
  return p.layer ? "height" : undefined;
}
export function nextNorth(from:PlannedPoint,to:PlannedPoint) {
  const via=to.script?.via;
  // The five holes are checkpoints in their own right. On a continuous
  // walk the user is at the hole, but must still enter the shadow realm.
  if (from.north?.tag===842 && to.north?.need?.ids.includes(from.id) &&
      from.anchor.id===to.anchor.id && via?.length===2 && via[0].mode==="teleport" &&
      via[1].mode==="portal" && via[1].x===from.x && via[1].y===from.y) return 1;
  // After the final wing, leave the cleared realm for its cave below.
  if (from.id===100745 && to.id===101934 && to.north?.join===from.id &&
      from.script?.entrance===to.script?.entrance && via?.length===2 && via[1].mode==="portal") return 2;
  if (to.north?.join!==from.id || !from.north || !via?.length || via[0].mode!=="teleport" ||
      from.anchor.id!==to.anchor.id || from.script?.entrance!==to.script?.entrance ||
      from.layer!==to.layer || via.some(v=>v.t!=null)) return;
  return via.length;
}
export function besideNorth(a:PlannedPoint,b:PlannedPoint) {
  return a.sectionId===b.sectionId && a.layer===b.layer && a.script?.entrance===b.script?.entrance &&
    !a.script?.via?.some(v=>v.mode==="portal") && Math.hypot(a.x-b.x,a.y-b.y)<16;
}
