import type { PlannedPoint, PlannedRoute } from "./planner";

export const isMondField=(p:PlannedPoint)=>!!p.script?.field && p.sectionId.startsWith("guide:蒙德:field:");
export const swordBeforeChest:Record<number,number>={423:82134,442:84784,763:84728};
// Some video chapters used an approximate arrival instead of the
// public domain pin. Match only these surveyed pairs.
export const domainByHead:Record<number,number>={
  405:7210,68:7186,4461:7157,2561:7092,967:7111,1580:7111,
  331:7201,324:7186,332:10009,328:7092,7513:10009,
};
const videoDomains:Record<number,[number,number]>={
  7210:[1119,997.5],7186:[686,662],7157:[428,190],7092:[-513,63],
  7111:[-872,-337],7201:[804,-177],10009:[-431,844],
};

function sameVideoTarget(from:PlannedPoint,to:PlannedPoint) {
  return isMondField(to) && !from.script?.field && from.id===to.id &&
    from.layer===to.layer && from.x===to.x && from.y===to.y && from.script?.no===to.script?.no;
}

function swordStep(from:PlannedPoint,to:PlannedPoint,stone:PlannedPoint) {
  const steps=from.script?.via;
  return swordBeforeChest[to.id]===stone.id && stone.sectionId===to.sectionId &&
    stone.script?.field==="check" && steps?.length===1 && to.script?.via?.length===0 &&
    steps[0].mode==="walk" && steps[0].x===stone.x && steps[0].y===stone.y;
}

// The video can be paused between the camp and its monument. Keep that
// unfinished walk on the original chest, only on the copied checkpoint.
export function mondSwordApproach(walk:PlannedRoute,index:number,video:PlannedRoute,from:number) {
  const chest=walk.points[index],stone=walk.points[index-1],camp=walk.points[index-2];
  if (!stone || !camp || swordBeforeChest[chest.id]!==stone.id || camp.id!==from ||
      camp.sectionId!==chest.sectionId || !chest.script || walk.id!==video.id+":complete") return;
  const i=video.points.findIndex(p=>p.id===chest.id);
  const original=video.points[i],previous=video.points[i-1];
  if (!original?.script || !previous || previous.id!==camp.id || previous.sectionId!==original.sectionId ||
      !sameVideoTarget(original,chest) || !swordStep(original,chest,stone)) return;
  const points=walk.points.slice();
  points[index]={...chest,script:{...chest.script,viaFrom:from,via:original.script.via}};
  return {...walk,points};
}

// Only used at the explicit switch from the video to the full walk,
// after checking the saved action against the untouched video script.
export function mondCopyStage(from:PlannedPoint,to:PlannedPoint,via:number,prior?:PlannedPoint,confirmedFrom?:number) {
  const before=from.script?.via,after=to.script?.via;
  if (!before || !after || !sameVideoTarget(from,to) ||
      !Number.isInteger(via) || via<0 || via>before.length) return;
  // A field section has an entrance signature even when its video
  // counterpart just walks on. Only trust a confirmed, shared neighbor.
  if (!via && !before.length && !after.length && prior && confirmedFrom===prior.id &&
      prior.sectionId===to.sectionId && prior.script?.entrance===to.script?.entrance) return 0;
  // A finished sword monument was split out into a separate check.
  // Keep the chest in focus without crediting the new check.
  if (via && prior && swordStep(from,to,prior)) return 0;
  // The new Cape Oath section starts with a warp. A player already at
  // the wind current still needs the portal, one beyond it needs neither.
  const cape=to.id===3665;
  if (cape && (to.anchor.id!==17 || after[0]?.mode!=="teleport" || before.length!==2 ||
      before[0].mode!=="walk" || before[1].mode!=="portal")) return;
  if (!via && !(cape && prior && confirmedFrom===prior.id && nextMondPassage(prior,to)===1)) return;
  const offset=cape ? 1 : 0;
  if (after.length!==before.length+offset) return;
  for (const [i,old] of before.entries()) {
    const next=after[i+offset];
    if (old.mode!==next.mode || old.t!==next.t) return;
    if (old.mode==="teleport") {
      const a=old.warpPin ?? old,b=next.warpPin ?? next;
      if (a.x===b.x && a.y===b.y) continue;
      const origin=videoDomains[to.anchor.id];
      if (i || domainByHead[to.id]!==to.anchor.id || !origin || origin[0]!==a.x || origin[1]!==a.y ||
          to.anchor.x!==b.x || to.anchor.y!==b.y) return;
    } else if (old.x!==next.x || old.y!==next.y || (old.name!==next.name && !(cape && i===0))) return;
  }
  return via+offset;
}

export const tablets=[7375,7382,7379,7374,7377,7381,7372,7378];
export const cases=[7380,7373,7376];
export const fangs=[7099,7583,7102,7146];
export const shards=[7179,7364,6938];
export const summit=[6636,6549,7444];
export const garden=[1118,85637,530,1115];
export const swords=[82134,84784,84728];
export const moths=[96055,96056,96057];
export const cape=[375,366,363];
export const fox=[7592,7591];

// These point pairs name a reward and an inventory check at that reward.
// A check must never credit another marker, even at identical coordinates.
export const agateChests=new Map<number,number>([
  [7008,7134],[7591,7592],[7025,6584],[7074,7383],[6898,7323],
  [6892,85813],[6885,28652],[6880,6433],[6872,7115],[7369,7617],
  [6864,7414],[6853,7388],[6862,6523],[6819,7623],[6935,7080],
  [6989,7442],[6767,6525],[6776,6471],[6909,6549],[7366,6432],
  [6943,7599],[7000,6544],[6785,6565],[6792,7625],[6760,7479],
  [7367,7083],[6733,6515],[7368,6492],[6806,6468],[7370,7439],
]);
export const sealCandidates=[95790,96053,96026,96014,96019,96021,96020,96023,96028];
const checks=new Set([
  24676,...cape,409,468,356,688,660,10627,85336,...swords,...garden,82139,82138,82140,
  ...moths,96058,95692,7179,...tablets,...cases,...fangs,...agateChests.keys(),
  7085,7615,7628,82262,82263,
]);
export const isMondCheck=(id:number)=>checks.has(id);
export const mondNeeds=new Map<number,{name:string;ids:number[]}>();
function link(name:string,targets:number[],ids:number[]) {
  for (const id of targets) {
    if (mondNeeds.has(id) || ids.includes(id)) throw Error("蒙德前置重复 "+id);
    mondNeeds.set(id,{name,ids});
  }
}

link("誓言岬三只仙灵",[5016,3665,56],cape);
link("剑冢的火、雷、冰三碑",[429],swords);
for (const [chest,monument] of Object.entries(swordBeforeChest))
  link("可回查原片上一座方碑，开箱单独确认",[+chest],[monument]);
link("擂台挑战",[84728],[641]);
link("剑冢外层风障与北营冰碑",[91],[84728]);
link("断墙挑战后的风场",[1981],[1979]);
link("忍冬之树碎片",[7027],[7179]);
link("湖边另一只仙灵",[413],[409]);
link("湖心前两只仙灵",[436],[468,356]);
link("酒庄湖岸两只仙灵",[85335],[10627,85336]);
link("第一只仙灵",[531],[688]);
link("树下第一只仙灵",[622],[660]);
link("第一张藏宝线索",[82138],[82139]);
link("风车上的线索",[82140],[82138]);
link("苗圃未开时可查四灵，开龛只需钥匙",[328],garden);
link("三处羽球与仙灵",[96058],moths);
link("池水下降",[96053,95949,95950],[96058]);
link("花田驱赶林猪",[96059],[96026]);
link("四座风碑",[96014],[96054]);
link("同一轮风环领奖处",[96015,96016],[96014]);
link("靶场第一轮",[96018],[96017]);
link("靶场前两轮",[96019],[96017,96018]);
link("三层挡风木箱",[95953,96028],[95692]);
link("同场狂风之核",[96029,96030],[96028]);
// A random seal is never inferred from a chest. Only actual visits to
// the candidates are offered, separately from deterministic prerequisites.
for (const [id,box] of agateChests) link("核对对应的奖励",[id],[box]);
link("湖心拔剑挑战",[7380],[6467]);
link("断塔上的箱子",[7373],[6478]);
link("献上三朵塞西莉亚花",[7376],[6463]);
link("密室的三个匣子",[6471,6535,7372,7440],cases);
link("八块古老石碑",[6544],tablets);
link("地表五碑冰阵",[7122,85812],[85813]);
link("铁门前的两只暖仙灵",[7364],[7122,85812]);
link("近郊下层洞穴",[7374,7110],[85813]);
link("西湖下层取暖机关",[7377],[7623]);
link("从水牢追踪第一本记事",[6860],[7388]);
link("水牢与山坡两本记事",[7439],[7388,6860]);
link("火把引暖仙灵",[7083],[7085]);
link("四个开关启动重机",[7446,7447,7448],[7445]);
link("挑战场的三个取暖点",[7080],[7627,7624,7613]);
link("洞底限时挑战去罩",[6938],[7080]);
link("三处碎片，另查任务是否已启动",[6639,6636,6912,7520,6549,7444],shards);
link("山顶三处红石与碎片",[6432,6534,6542,6526,6642,7378,6917],summit);

export function mondBeside(a:PlannedPoint,b:PlannedPoint) {
  return isMondField(a) && isMondField(b) && a.sectionId===b.sectionId && a.layer===b.layer &&
    a.script?.entrance===b.script?.entrance && !!mondNeeds.get(b.id)?.ids.includes(a.id) &&
    Math.hypot(a.x-b.x,a.y-b.y)<12;
}

// Continue only when the exact preceding destination was just confirmed.
// The number is a shared prefix, never permission to skip a new doorway.
const joins=new Map<number,[number,number]>([
  [3665,[379,1]],[7134,[7518,1]],[7387,[7008,1]],
  [7592,[7375,1]],[6467,[81227,1]],[6627,[7380,1]],
  [7620,[7478,1]],[7500,[6885,1]],[7115,[6446,1]],
  [6621,[7103,1]],[6860,[6853,1]],[7580,[7377,1]],[7106,[7525,1]],
  [7627,[7450,1]],[7080,[7613,2]],[7600,[6959,1]],[6655,[6931,1]],
  [7483,[7124,1]],[6432,[7480,1]],
  [6917,[7378,1]],[6532,[7367,1]],
  [7523,[7063,1]],[95948,[96056,1]],
  [96058,[96057,1]],[96053,[96058,2]],[96026,[96041,1]],
  [96060,[96059,1]],[95952,[96016,1]],[96021,[96019,1]],
  [96049,[96050,1]],[95953,[95692,2]],
]);
export function nextMondPassage(from:PlannedPoint,to:PlannedPoint) {
  const pair=joins.get(to.id),via=to.script?.via;
  if (!pair || !isMondField(from) || !isMondField(to) || pair[0]!==from.id ||
      !via || via.length<pair[1] || via[0].mode!=="teleport" || from.anchor.id!==to.anchor.id) return;
  const a=from.script?.entrance?.split("/"),b=to.script?.entrance?.split("/");
  if (!a || !b || b.length<pair[1] || b.slice(0,pair[1]).some((key,i)=>key!==a[i] && key!==from.x+","+from.y)) return;
  return pair[1];
}
