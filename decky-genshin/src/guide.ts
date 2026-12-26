import { callable } from "@decky/api";
import { Router } from "@decky/ui";
import { isGenshin, routes, type Progress, type Route } from "./routes";
import { Arrival, NearbyStart, correctVisit, migrate, ledgerId, isReviewNote, nearestOpen, reliable, resume, reviewNotes, upcoming, update, type Change, type Ledger, type ReviewNote, type Step } from "./journey";
import type { Plan, PlannedPoint, PlannedRoute } from "./planner";
import { countries, totals, handoff, tunnel, cellar, type Country } from "./collection";
import { approachAfterSkip, nextReward } from "./courses";
import { CHENYU_ITEMS, LIYUE, OFFERINGS, GEO, PILLARS, nextOutsidePillars, liyueObstacle, liyueDeparture, skipNote, validPillarsMark, type PillarsMark } from "./liyueTour";
import { savedVisits, visitAt, type VisitLog } from "./inazumaVisits";
import { beforeDrain, books, canBorrow, departureHint, earlierVisit, inazumaReview, isInazumaField, islandPair,
  keySources, kitoMeetings, poolCrates, savedPrerequisites, savedReturns, savedSupplies, sealGroups, supplies, type FieldMark } from "./inazumaProgress";
import { isSumeruField, savedMemos, sumeruDeparture, sumeruReview, sumeruVisit, stateRun } from "./sumeruProgress";
import { isSumeruCheck, localPair, localSource, nextPassage, requirementsAt, shorterTransfer, stashLinks, surfaceLinks } from "./sumeruLinks";
import { stoneTypes, obelisks } from "./sumeruTips";
import { sumeruSteps } from "./sumeruTrips";
import { isFontaineField, fontaineDeparture, fontaineVisit, fontaineReview, savedFontaine, terrainState } from "./fontaineProgress";
import { fieldMain, needs, besideReward, nextFontainePassage } from "./fontaineLinks";
import { abilityPath } from "./fontaineAbilities";
import { isMondField, mondCopyStage, mondSwordApproach, mondNeeds, mondBeside, nextMondPassage } from "./mondLinks";
import { mondDeparture, mondReview, mondVisit, savedMond, mondCount, quartzSteps, campSteps, type CampKey } from "./mondProgress";
import { isNatlanField, mountainOffset, natlanLaunch, natlanNeeds, natlanBeside, nextNatlanPassage, totems } from "./natlanLinks";
import { natlanDeparture, natlanReview, natlanVisit, savedNatlan, savedTerrain, ringCounts } from "./natlanProgress";
import { besideNorth, nextNorth, northHint, northItem, northReview, savedNorth, type Notes } from "./northProgress";
import { TEMPLE, SNEZHNAYA, NOD, MOON, MONDSTADT, ENKANOMIYA, INAZUMA, SUMERU, FONTAINE, OLD_SEA, NATLAN, SACRED_MOUNTAIN, compareWalks, supportsSwitch, type SwitchMode } from "./smartRoute";
import { Layers, type Scene } from "./layers";
import { compose, mapImages, paint, paintPanel, setMapOnline, transparentFrame, type NavigationFrame } from "./hud";
import { Tracking } from "./tracking";
import { QuestSession, validPin, type QuestPin } from "./quests";
import { routeQuests } from "./questLinks";
import { alignedCrop, calibration, type Calibration, type XY } from "./vision";
import { calibrationOffset } from "./heading";
import { BackKeys, BACK_BUTTONS, defaultBackBindings, normalizeBackBindings, type BackBindings, type BackButton } from "./backkeys";
import { BackInput } from "./backInput";
import { campPath, cityRiddle, fromSurface, libraryPath, returnPath, returnStage, seedPath, sumeruPath, sidePath, type ReturnPath } from "./returnPath";
import { Checkpoints, alignCheckpoint, checkpointRevision, matchesApproach, validRecord, type Checkpoint, type CheckpointData, type Via } from "./checkpoints";

type Position = "left" | "center" | "right";
type Size = "small" | "large";
// When a region or specialty route borrows the main walk to locate a
// prerequisite, only the active excursion gets a new cursor. Put back
// the borrowed route's own cursor and action when the player leaves it.
type Excursion = {route:string; cursor?:number; latest?:Checkpoint};

function restoreExcursion(value:Excursion|undefined,route:Route) {
  if (!value || value.route!==route.id ||
      !canBorrow(route.id)) return;
  const cursor=value.cursor;
  if (cursor!==undefined && !route.points.some(p=>p.id===cursor)) return;
  const last=new Checkpoints({latest:[value.latest]}).data.latest[0];
  const latest=last?.route===route.id && route.points.some(p=>p.id===last.id) ? last : undefined;
  return {route:route.id,cursor,latest};
}

function endExcursion(settings:Settings,book:CheckpointData) {
  const trip=settings.inazumaTrip;
  if (!trip) return {ledger:settings.ledger,checkpoints:book};
  const cursor={...settings.ledger.cursor};
  if (trip.cursor===undefined) delete cursor[trip.route];
  else cursor[trip.route]=trip.cursor;
  const latest=book.latest.filter(c=>c.route!==trip.route);
  if (trip.latest) latest.unshift(trip.latest);
  return {ledger:{...settings.ledger,cursor},checkpoints:{latest,history:book.history}};
}

function isField(p:PlannedPoint) {
  return !!p.north || isInazumaField(p) || isSumeruField(p) || isFontaineField(p) || isNatlanField(p) || isMondField(p);
}
// Inserted field stops can end one section immediately beside the next.
// Keep the signed approach for jumps, other variants and unconfirmed visits.
const collectionJoins=new Map<number,number>([
  [28789,29146], [53303,74941], [340068786,340068888], [72026,74995], [82659,82883],
]);
// Reuse viaFrom to identify a confirmed approach on foot. Rebuild it only
// when the same two markers are still neighbours on this exact walk. The
// original anchor stays available for return navigation and manual jumps.
function walkingApproach(route:PlannedRoute,index:number,from:number) {
  const point=route.points[index], prior=route.points[index-1];
  const script=point.script;
  const beside=route.id.endsWith(":collect") && collectionJoins.get(point.id)===from &&
    prior?.layer===point.layer && prior?.anchor.id===point.anchor.id &&
    !!script?.entrance && (prior?.script?.entrance===script.entrance ||
      (point.id===28789 && script.entrance==="28701" && prior?.script?.entrance==="28701/30412")) &&
    script.via?.length===1 && script.via[0].mode==="teleport";
  if (script && (script.pickupAfter===from || beside) && prior?.id===from) {
    const points=route.points.slice();
    points[index]={...point,script:{...script,viaFrom:from,walkStage:script.via!.length}};
    return {...route,points};
  }
  const fontaine=isFontaineField(point), natlan=isNatlanField(point), mond=isMondField(point);
  if (!prior || prior.id!==from || !script || (!point.north && !fontaine && !natlan && !mond && !isSumeruField(point))) return;
  const walkStage=point.north ? nextNorth(prior,point) : mond ? nextMondPassage(prior,point) : natlan ? nextNatlanPassage(prior,point) : fontaine ? nextFontainePassage(prior,point) : nextPassage(prior,point);
  if (walkStage===undefined && (point.north || mond || fontaine || natlan || prior.layer || point.layer ||
      (surfaceLinks.get(point.id) ?? stashLinks.get(point.id))!==from || script.via?.length!==1 || script.via[0].mode!=="teleport")) return;
  // A passage keeps the full approach for Back / return navigation. Only
  // the remaining walk starts at the previous stop rather than the warp.
  const points=route.points.slice();
  points[index]={...point,script:{...script,viaFrom:from,walkStage,via:walkStage===undefined ? [] : script.via}};
  return {...route,points};
}

// The first target can own an instruction solely for a later reward.
// Apply the same rule as inherited approaches without changing the
// shared route, even for a bookmark or a restart.
function localApproach(route:PlannedRoute,index:number,confirmed:number[],visited:number[]) {
  const point=route.points[index], script=point.script;
  if (!script?.via?.length || !isField(point)) return route;
  const via=script.via.filter(v=>!v.neededFor ||
    v.neededFor.some(id=>id===point.id || (!confirmed.includes(id) && !visited.includes(id))));
  if (via.length===script.via.length) return route;
  const points=route.points.slice();
  points[index]={...point,script:{...script,via}};
  return {...route,points};
}

type Settings = Notes & {
  route: string; ledger: Ledger; position: Position; size: Size;
  auto: boolean; careful: boolean; dwell: number; bindings: BackBindings; bindingVersion: 2; autoReturn: boolean;
  opacity: number; online: boolean; enabled: boolean; off: boolean; buttons: boolean; binding: number;
  crop: Calibration;
  minePassage?:boolean;
  pillarsReady: boolean; pillarsReturn?: PillarsMark; chenyuItems: number[]; offerings: string[];
  sumeruDone:string[]; sumeruCamp:number;
  fontaineDone:string[]; earlierTerrain:string[]; feeding:number;
  mondDone:string[]; mondFox:number; mondSeals:number;
  natlanDone:string[]; natlanBefore:string[]; natlanOre:number; natlanRace:number; obsidian:number[];
  // Keep the existing serialized inazumaReturns / inazumaTrip keys: these
  // hold the shared return stack and the single active borrowed cursor.
  inazumaDone: string[]; inazumaItems: number[]; inazumaReturns: FieldMark[];
  inazumaVisits: VisitLog; inazumaTrip?: Excursion;
  taskReturn?: Checkpoint;
  checkpoints?: CheckpointData;
};
type Reply = { ok: boolean; error?: string; generation?: number };
type Saved = Partial<Settings> & {progress?: Record<string,Progress>};
const read = callable<[], Saved>("get_progress");
const write = callable<[Settings], void>("save_progress");
type SmartSave = { version:1; source?:string; active:boolean; anchor:number | null; state:Settings };
const readSmart = callable<[], SmartSave | null>("get_smart_progress");
const writeSmart = callable<[SmartSave, boolean | null], void>("save_smart_progress");
const hide = callable<[], void>("hide_overlay");
const heartbeat = callable<[], boolean>("heartbeat");
const terrainDelays = [3000,9000,24000];
const show = callable<[string|Scene, Position, Size, number], Reply>("show_overlay");

// Permit absent fields from older versions, but never treat a damaged
// collection as an empty one and overwrite it on the next settings change.
function validProgress(saved: Saved) {
  const record=(v:unknown)=>!!v && typeof v==="object" && !Array.isArray(v);
  const ids=(v:unknown)=>v===undefined || (Array.isArray(v) && v.every(Number.isSafeInteger));
  if (!record(saved)) return false;
  const {ledger,progress,checkpoints}=saved;
  if (ledger!==undefined) {
    if (!record(ledger) || !ids(ledger.confirmed) || !ids(ledger.visited) ||
        (ledger.cursor!==undefined && !record(ledger.cursor))) return false;
  } else if (progress!==undefined && (!record(progress) ||
      Object.values(progress).some(p=>!record(p) || !ids(p.collected)))) return false;
  return checkpoints===undefined || (record(checkpoints) &&
    (checkpoints.latest===undefined || Array.isArray(checkpoints.latest)) &&
    (checkpoints.history===undefined || Array.isArray(checkpoints.history)));
}

function restore(saved: Saved, choices: Route[]): Settings {
  // Only a missing progress file yields an empty object. A legacy save
  // without a route may still carry a page cursor or a shared ledger.
  const preferred=Object.keys(saved).length===0 ? MONDSTADT+":collect" : saved.route;
  const route=choices.find(r => r.id === preferred) ?? choices.find(r=>r.kind==="攻略跟跑") ??
    choices.find(r=>r.kind==="一条龙") ?? choices[0];
  const ledger=migrate(choices,saved.ledger,saved.progress);
  const inazumaTrip=restoreExcursion(saved.inazumaTrip,route);
  const inazumaReturns=savedReturns(saved.inazumaReturns);
  const taskReturn=validRecord(saved.taskReturn);
  // Before 0.12.2 a task pin didn't say whether it was temporary. Only
  // recover an active loan with both its source and its parent still saved.
  if (inazumaTrip && taskReturn?.route===route.id && taskReturn.id===ledger.cursor[route.id] &&
      taskReturn.id!==inazumaTrip.cursor && inazumaReturns.some(m=>needs.get(m.id)?.ids.includes(taskReturn.id))) {
    taskReturn.borrowed=true;
  }
  // Older saves didn't flag a borrowed main walk. Recover this at load,
  // before changing maps can discard the active seal excursion. Require
  // the two linked offering stops and an independent main-walk cursor.
  const [offering,parent]=inazumaReturns;
  if (offering?.route===ENKANOMIYA+":complete" && !offering.borrowed &&
      parent?.route===ENKANOMIYA+":added" && ledger.cursor[offering.route]!==offering.id &&
      (inazumaTrip?.route===ENKANOMIYA+":seals" ||
       (ledger.cursor[offering.route]!==undefined && ledger.cursor[parent.route]===parent.id)) &&
      supplies.some(g=>g.uses.includes(parent.id) && g.items.some(([id])=>id===offering.id))) {
    offering.borrowed=true;
  }
  return {
    crop: calibration(saved.crop), autoReturn: saved.autoReturn !== false,
    route:route.id, inazumaTrip, taskReturn, minePassage:saved.minePassage===true || undefined,
    // Migrate at load only. A player may explicitly select the old four-key layout.
    bindings:normalizeBackBindings(saved.bindings ?? defaultBackBindings, saved.bindingVersion===undefined),
    bindingVersion:2,
    ledger,
    pillarsReady:saved.pillarsReady===true, pillarsReturn:validPillarsMark(saved.pillarsReturn),
    fontaineDone:savedFontaine(saved.fontaineDone), earlierTerrain:terrainState(saved.earlierTerrain),
    feeding:Number.isInteger(saved.feeding) && saved.feeding!>=0 && saved.feeding!<=5 ? saved.feeding! : 0,
    ...savedNorth(saved),
    mondDone:savedMond(saved.mondDone), mondFox:mondCount(saved.mondFox,5), mondSeals:mondCount(saved.mondSeals,2),
    natlanDone:savedNatlan(saved.natlanDone), natlanBefore:savedTerrain(saved.natlanBefore),
    natlanOre:[1,2,3,4].includes(saved.natlanOre!) ? saved.natlanOre! : 0,
    natlanRace:Number.isSafeInteger(saved.natlanRace) && saved.natlanRace!>0 && saved.natlanRace!<=8640000000000000 ? saved.natlanRace! : 0,
    obsidian:ringCounts(saved.obsidian),
    sumeruDone:savedMemos(saved.sumeruDone),
    sumeruCamp:[1,2,3,4].includes(saved.sumeruCamp!) ? saved.sumeruCamp! : 0,
    inazumaDone:savedPrerequisites(saved.inazumaDone), inazumaVisits:savedVisits(saved.inazumaVisits),
    inazumaItems:savedSupplies(saved.inazumaItems), inazumaReturns,
    offerings:OFFERINGS.map(item=>item.key).filter(key=>Array.isArray(saved.offerings) && saved.offerings.includes(key)),
    chenyuItems:CHENYU_ITEMS.map(item=>item.id).filter(id=>Array.isArray(saved.chenyuItems) && saved.chenyuItems.includes(id)),
    auto: saved.auto !== false, careful:saved.careful!==false, dwell: [1,3,5,9].includes(saved.dwell!) ? saved.dwell! : 1,
    position: saved.position === "left" || saved.position === "center" ? saved.position : "right",
    size: saved.size === "large" ? "large" : "small",
    opacity: [0.65, 0.82, 1].includes(Number(saved.opacity)) ? Number(saved.opacity) : 1,
    online: saved.online !== false, off: saved.off === true, enabled: saved.off !== true && saved.enabled === true, buttons: saved.buttons === true,
    binding: Number.isSafeInteger(saved.binding) && saved.binding! > 0 ? saved.binding! : 0,
  };
}

function sideMenuOpen() {
  // The Decky panel may be unmounted while Steam's main menu or another
  // quick-access tab is open. Check the active Steam window as well.
  try {
    return window.SteamUIStore?.GetFocusedWindowInstance?.()?.MenuStore?.IsAnySideMenuVisible?.() === true;
  } catch { return false; }
}

function currentGame() {
  try {
    const app = Router.MainRunningApp;
    return { name: app?.display_name ?? "", id: app?.appid ?? 0 };
  } catch {
    return { name: "", id: 0 };
  }
}

// Time the two ends we can actually observe on Deck. Store durations only,
// in memory, and sort only when opening settings. Never time calibration or
// include the time spent in the quick-access panel between two samples.
class Timings {
  private samples=new Uint16Array(120);
  private count=0;

  add(ms:number) {
    if (ms>=0 && Number.isFinite(ms)) {
      this.samples[this.count++ % this.samples.length]=Math.min(65535,Math.round(ms));
    }
  }
  summary() {
    if(this.count<5) return undefined;
    const values=this.samples.slice(0,this.count).sort();
    return {count:values.length, median:values[Math.floor(values.length/2)], p95:values[Math.ceil(.95*values.length)-1]};
  }
}

// The plugin, not the quick-access panel, owns the session. Closing QAM must
// not tear down a guide while a game is running.
export class Guide {
  settings: Settings;
  progress: Step;
  plans: Plan[] = [];
  private choices: Route[] = [];
  private readonly makePlans?: (only?:string) => Plan[];
  private byRoute = new Map<string,Plan>();
  countries:Country[]=[];
  private summary?:{country:Country;ledger:Ledger;value:ReturnType<typeof totals>};
  private transition?:{route:string;point:number;ledger:Ledger;passage:boolean;deferred?:string;value:ReturnType<typeof handoff>};
  private arrival = new Arrival();
  private nearbyStart = new NearbyStart();
  private nearMode = false;
  private pendingNear = false;
  private pendingGame = 0;
  private lastAuto?: {index:number};
  private autoPaused = false;
  private panelOpen = false;
  private lookup = new Map<string,Route>();
  // Look up a deferred pin once per immutable itinerary, not once per
  // reminder per redraw. Released plans can still be garbage collected.
  private fieldIndices = new WeakMap<PlannedRoute,Map<number,number>>();
  private related = new WeakMap<PlannedRoute,Map<number,PlannedPoint[]>>();
  private openBook(data?:CheckpointData) {
    return new Checkpoints(data,()=>this.settings.inazumaTrip?.route);
  }
  private book = this.openBook();

  private limited=false;
  constructor(source: Plan[] | ((only?:string) => Plan[]) = [], private readonly homePlans?:()=>Plan[]) {
    if (typeof source === "function") this.makePlans=source;
    this.installPlans(typeof source === "function" ? [] : source);
    this.settings = restore({},this.choices);
    this.progress = resume(this.route,this.settings.ledger);
  }

  private installPlans(plans:Plan[]) {
    this.lookup.clear();
    this.byRoute.clear();
    this.plans = plans;
    this.countries=countries(plans);
    // The Temple has its own total. Entering it never reopens a finished
    // Mondstadt run or changes the order of the main country buttons.
    const temple=plans.find(p=>p.id===TEMPLE);
    if (temple?.collection) this.countries.push({id:TEMPLE,title:temple.nation,plans:[temple],walks:[temple.collection]});
    this.summary=this.transition=undefined;
    this.choices = plans.flatMap(p => [p.all, ...(p.collection ? [p.collection] : []), ...(p.variants ?? []), ...p.sections] as Route[]).concat(routes);
    for (const route of this.choices) this.lookup.set(route.id,route);
    for (const p of plans) {
      this.byRoute.set(p.id, p);
      if (p.collection) this.byRoute.set(p.collection.id,p);
      for (const variant of p.variants ?? []) this.byRoute.set(variant.id,p);
      for (const section of p.sections) this.byRoute.set(section.id, p);
      if (p.kind!=="mixed" && p.kind!=="guided") {
        for (const r of routes) if (p.all.points.some(point => point.id === r.points[0].id)) this.byRoute.set(r.id,p);
      }
    }
  }

  // A fresh start or a guide-only save needs no distance planning. Never
  // validate a legacy save or discard a foreign cursor against this subset.
  private projectTerrain(saved:Saved,only?:string) {
    const plans=this.plans.map(p=>{
      if (!p.terrain || (only && only!==p.id)) return p;
      const state=p.id===NATLAN ? savedTerrain(saved.natlanBefore) : terrainState(saved.earlierTerrain);
      const collection=p.terrainCollection?.(state) ?? p.collection;
      return {...p,variants:p.terrain(state),collection};
    });
    this.installPlans(plans);
  }

  setTerrain(key:"tower"|"lab"|"heat"|"collapse",before:boolean) {
    const natlan=key==="heat" || key==="collapse";
    const plan=natlan ? NATLAN : FONTAINE;
    const field=natlan ? "natlanBefore" : "earlierTerrain";
    const current=this.settings[field];
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.returning || this.quest ||
        !this.byRoute.get(plan)?.terrain || current.includes(key)===before) return;
    const earlier=(natlan ? savedTerrain : terrainState)([...current.filter(k=>k!==key),...(before ? [key] : [])]);
    const active=this.plan?.id===plan && this.fieldStop;
    const moving=active && (key==="heat" ? active.id===72094 : active.chapter?.gate===key);
    this.settings={...this.settings,[field]:earlier};
    this.projectTerrain(this.settings,plan);
    if (active) {
      this.resetLeg();
      if (moving) {
        this.terrain=undefined;
        this.preview="";
        this.progress.from=-1;
        this.book.restartPoint(this.route,this.route.points[this.progress.index].id);
      }
      this.planAhead();
    }
    this.configure({});
  }

  private loadActive(saved:Saved) {
    const useHome=this.homePlans && this.makePlans && !saved.progress &&
      (saved.route===undefined || typeof saved.route==="string" && saved.route.startsWith("guide:"));
    this.limited=!!useHome;
    if (this.makePlans) this.installPlans(useHome ? this.homePlans!() : this.makePlans());
    this.projectTerrain(saved);
    const settings=restore(saved,this.choices);
    const log=saved.ledger;
    if (this.limited && ((saved.route && settings.route!==saved.route) ||
        (settings.taskReturn && !this.lookup.has(settings.taskReturn.route)) ||
        settings.ledger.confirmed.length!==(log?.confirmed?.length ?? 0) ||
        settings.ledger.visited.length!==(log?.visited?.length ?? 0) ||
        Object.keys(settings.ledger.cursor).length!==Object.keys(log?.cursor ?? {}).length)) {
      this.expandPlans();
      return restore(saved,this.choices);
    }
    return settings;
  }

  expandPlans() {
    if (!this.limited || this.disposed || !this.makePlans) return;
    // Keep identities used by an active approach, bookmarks and map layers.
    const full=this.makePlans();
    this.installPlans([...full.filter(p=>p.kind!=="guided"),...this.plans]);
    this.limited=false;
  }

  private releasePlans() {
    if (!this.makePlans) return;
    // A closed panel reads only the current route and its progress. In
    // particular, a standalone section need not retain its entire country.
    const current=this.route;
    this.limited=false;
    this.approach=undefined;
    this.plans=[];
    this.countries=[];
    this.summary=this.transition=undefined;
    this.choices=[];
    this.lookup.clear();
    this.lookup.set(current.id,current);
    this.byRoute.clear();
  }

  ready = false;
  preview = "";
  mapStatus = "正在加载地形";
  private terrain?: {
    key:string; pictures:Awaited<ReturnType<typeof mapImages>>; loading:boolean;
    attempt:number; retryAt?:number;
  };
  error = "";
  saveError = "";
  game = currentGame();
  showing = false;
  get inputAvailable() { return this.input?.available ?? false; }
  get inputStatus() {
    if (!this.showing) return "进入原神并打开浮窗后开始检测。";
    return this.input?.description ?? "请选择至少一个要使用的背键。";
  }
  get keysVerified() { return this.keys.verified; }
  verifiedButton(button: BackButton) { return this.keys.verifiedButton(button); }
  // Capture consent and images are session-only. Stable route bookmarks
  // can contain a local map position, never a frame or a heading.
  private tracker?: Tracking;
  // The current route is already a durable checkpoint. A quest only borrows
  // the overlay, even when a different task-return flag has been saved.
  get questStop() {
    if (!this.ready || this.switching || this.disposed || this.settings.off || this.returning ||
        !this.guided) return;
    const p=this.regional?.points[this.progress.index];
    // Review borrows the pending reward. Its quest must lead back to this
    // marker without moving the active route cursor or clearing the reason.
    if (!p || (this.progress.reviewing && !this.progress.visited.includes(p.id))) return;
    const next=this.pendingCrossing;
    if (next) return {route:this.route.id,id:p.id,via:this.checkpoint.index,handoff:next.to,
      terms:next.quests ?? [],name:"切图 · "+next.label,action:next.hint};
    if (this.finished || !p.script || this.progress.collected.includes(p.id)) return;
    const stage=this.checkpoint;
    const reminder=this.plan?.id===LIYUE || this.route.mapId===9 ? liyueDeparture(p) : departureHint(p,[]);
    const terms=routeQuests(this.plan!.id.slice(6),p,reminder);
    return {route:this.route.id,id:p.id,via:stage.index,terms,
      name:(p.chapter?.name ?? p.area)+" · "+nextReward(p.script,stage.index).no,
      action:stage.via?.name ?? p.name};
  }

  returnFromQuest(route:string,id:number,via:number,handoff?:string) {
    const current=this.questStop;
    if (!current || current.route!==route || current.id!==id || current.via!==via || current.handoff!==handoff) return false;
    this.endQuest();
    if (handoff) return this.crossingMap?.to===handoff;
    this.showReturn();
    return !!this.returning;
  }

  quest?: QuestSession;
  startQuest(pin?:QuestPin) {
    if (!this.ready || this.disposed || this.switching || this.returning || this.settings.off ||
        !this.recognized || currentGame().id!==this.game.id) return false;
    if (!pin && this.quest && !this.quest.error && !this.quest.pin) return true;
    if (pin && !validPin(pin)) return false;
    const game=this.game.id;
    this.quest?.close();
    ++this.revision;
    this.active=this.showing=false;
    this.stopTracking();
    this.updateInput();
    this.terrain=this.pendingFrame=undefined;
    this.preview=this.error="";
    // Only lend the overlay. Do not change enabled, the task pin, checkpoints
    // or which save is active. An old map render cannot overwrite a quest.
    this.queued=hide().catch(()=>{});
    const session:QuestSession=new QuestSession(
      ()=>this.quest===session && !this.disposed && this.recognized && currentGame().id===game,
      ()=>this.panelOpen || sideMenuOpen(),()=>this.notify(),this.settings.size,this.settings.opacity,pin);
    this.quest=session;
    session.start(this.queued);
    this.notify();
    return true;
  }

  endQuest(restoreMap=true) {
    if (!this.quest) return;
    this.quest.close();
    this.quest=undefined;
    this.queued=hide().catch(()=>{});
    if (restoreMap) this.updateGame(true);
  }
  private nav?: NavigationFrame;
  private trackingGame = 0;
  private cameraStatus = "";
  private calibrationCanvas: HTMLCanvasElement | null = null;
  private alignment?: { points: XY[]; frames: number; timer: ReturnType<typeof setTimeout> };
  alignmentStatus = "";
  get aligning() { return !!this.alignment; }
  get tracking() { return !!this.tracker; }
  get starting() { return !!this.pendingGame; }
  get nearby() { return this.nearMode; }
  get paused() { return this.autoPaused; }
  get located() { return reliable(this.nav?.fix); }
  get position() { return this.located ? this.nav!.fix : null; }
  get heading() { return this.located ? this.nav!.heading : null; }
  get recentIndex() {
    const index=this.lastAuto?.index ?? -1;
    return !this.progress.countdown && !this.progress.reviewing &&
      index >= 0 && !!this.route.points[index] &&
      this.progress.visited.includes(this.route.points[index].id) ? index : -1;
  }
  get trackingStatus() { return this.nav?.status ?? this.cameraStatus; }
  get trackingHelp() { return this.nav?.help; }
  get canTrack() { return this.active && this.showing && this.recognized; }
  private active = false;
  private disposed = false;
  private reading = false;
  private revision = 0;
  private reconnecting = false;
  private queued = Promise.resolve();
  private pendingFrame?: {revision:number;image?:string;receivedAt?:number};
  private layers?:Layers;
  private lastProjection="";
  private timing?:{interval:Timings; render:Timings; receivedAt?:number};
  get timings() {
    if(!this.timing) return undefined;
    const {interval,render}=this.timing;
    return {interval:interval.summary(),render:render.summary()};
  }
  private panelPaint=0;
  private panelCanvas?:HTMLCanvasElement;
  private panelSignal="";

  attachPanel = (canvas: HTMLCanvasElement | null) => {
    this.panelCanvas=canvas ?? undefined;
    if(canvas && this.panelOpen && this.tracking && this.terrain) {
      paintPanel(canvas,this.displayRoute,this.displayProgress,this.terrain.pictures,this.nav,this.cues);
    }
  };
  private saving = Promise.resolve();
  private smart: SmartSave | null = null;
  switching = false;
  switchError = "";
  get inCopy() { return this.smart?.active === true; }
  get hasCopy() { return this.smart !== null; }
  // The first format only supported Liyue. The active route can belong to
  // a completely different region by the time the copy is opened again.
  get copySource() { return this.smart?.source ?? LIYUE; }
  private tick?: ReturnType<typeof setInterval>;
  private input?: BackInput;
  private overlayGeneration?: number;
  private keys = new BackKeys();
  private lastBeat = 0;
  private listeners = new Set<() => void>();

  private approach?: PlannedRoute;
  get route() {
    return this.approach?.id===this.settings.route ? this.approach : this.lookup.get(this.settings.route)!;
  }
  get plan() { return this.byRoute.get(this.settings.route); }
  get collecting() { return this.plan?.collection?.id===this.settings.route; }
  get country() {
    const plan=this.plan;
    return plan && this.countries.find(c=>c.plans.includes(plan) ||
      c.plans.some(p=>p.nation===plan.nation && p.mapId===plan.mapId));
  }
  get countryTotals() {
    const country=this.collecting && this.country;
    if (!country) return;
    const ledger=this.settings.ledger;
    if (this.summary?.country!==country || this.summary.ledger!==ledger)
      this.summary={country,ledger,value:totals(country,ledger)};
    return this.summary.value;
  }
  get crossingMap() {
    return this.quest ? undefined : this.pendingCrossing;
  }
  // While a quest owns the overlay, keep the pending crossing available
  // for lookup and return only. No input may actually switch the chart.
  private get pendingCrossing() {
    if (!this.collecting || this.progress.reviewing || this.returning) return;
    const country=this.country;
    if (!country || country.walks.length<2) return;
    const {route,ledger}=this.settings;
    const passage=!!this.settings.minePassage;
    const point=this.route.points[this.progress.index].id;
    const deferred=!this.settings.pillarsReady && this.settings.pillarsReturn?.route===LIYUE+":collect" ? PILLARS : undefined;
    if (!this.finished && !passage && point!==cellar && ledger.cursor[route]!==cellar && ![82674,82939,82938].includes(point) &&
        !(deferred && this.needsStones)) return;
    const prev=this.transition;
    if (!prev || prev.ledger!==ledger || prev.route!==route || prev.point!==point || prev.passage!==passage || prev.deferred!==deferred)
      this.transition={route,point,ledger,passage,deferred,value:handoff(country,route,point,ledger,passage,deferred)};
    return this.transition!.value;
  }

  // The country button chooses the appropriate projection. Resume an
  // existing full walk first, then inherit an older cursor from that map.
  // Never mark the points behind the cursor as collected.
  private countryState(country:Country) {
    const {ledger,checkpoints}=endExcursion(this.settings,this.book.data);
    const {remaining}=totals(country,ledger);
    const choices=country.walks.filter((_,i)=>remaining[i]>0);
    // A completed surface may still be waiting for the player's first
    // switch underground. Preserve the prompt as well as the next target.
    const recent=choices.length && checkpoints.latest.find(c=>country.walks.some(r=>r.id===c.route));
    const own=country.plans.find(p=>p===this.plan || p.mapId===this.plan?.mapId && p.nation===this.plan?.nation);
    const walk=choices.find(r=>r.id===this.settings.route) ?? country.walks.find(r=>recent && r.id===recent.route) ??
      choices.find(r=>ledger.cursor[r.id]) ?? choices.find(r=>r===own?.collection) ??
      choices[0] ?? country.walks.find(r=>r.points.some(p=>ledger.visited.includes(p.id))) ?? country.walks[0];
    const plan=country.plans[country.walks.indexOf(walk)];
    const previous=checkpoints.latest.find(c=>this.byRoute.get(c.route)===plan && !c.borrowed);
    const from=own===plan && !this.settings.inazumaTrip ? this.route as PlannedRoute :
      (previous ? this.lookup.get(previous.route) as PlannedRoute : undefined) ??
      plan.variants?.find(r=>r.id===plan.id+":complete" && ledger.cursor[r.id]) ?? plan.all;
    const cursor={...ledger.cursor};
    let carry:Checkpoint|undefined;
    if (from.id!==walk.id && !cursor[walk.id] && !checkpoints.latest.some(c=>c.route===walk.id)) {
      const old=resume(from,ledger);
      const prior=from.points[old.index];
      const mark=checkpoints.latest.find(c=>c.route===from.id && c.id===prior.id && !c.borrowed);
      const target=walk.points.find(p=>p.id===ledgerId(prior.id));
      if (target && !ledger.visited.includes(target.id) && !ledger.confirmed.includes(target.id) &&
          (cursor[from.id] || mark && (mark.via || old.index>0))) {
        cursor[walk.id]=target.id;
        if (mark) carry=this.collectionMark(walk,from,old.index,target,mark,ledger);
      }
    }
    const state:Settings={...this.settings,route:walk.id,inazumaTrip:undefined,ledger:{...ledger,cursor},
      checkpoints:carry ? {...checkpoints,latest:[carry,...checkpoints.latest]} : checkpoints};
    return state;
  }

  private collectionMark(walk:PlannedRoute,from:PlannedRoute,at:number,target:PlannedPoint,mark:Checkpoint,log:Ledger) {
    const source=this.bookmarkRoute(mark) as PlannedRoute|undefined;
    const old=source?.points[at];
    if (!old?.script || !matchesApproach(old,mark)) return;
    const carry={...mark,route:walk.id};
    if (matchesApproach(target,carry) || this.legacyLiyue(walk,carry)) return carry;
    const index=walk.points.indexOf(target);
    const previous=from.points[at-1];
    const neighbor=previous && previous.sectionId===old.sectionId && log.confirmed.includes(previous.id) ? previous.id : undefined;
    if (from.id===MONDSTADT && !mark.viaFrom) {
      const sword=!mark.via && neighbor && mondSwordApproach(walk,index,from,neighbor);
      if (sword) return {...carry,viaFrom:neighbor,signature:checkpointRevision(sword.points[index])};
      const via=mondCopyStage(old,target,mark.via,walk.points[index-1],neighbor);
      if (via!==undefined) return {...carry,via,signature:checkpointRevision(target)};
    }
    // A new stash can now own the warp. Try reconstructing the exact
    // approach from that new owner without copying a now unrelated step.
    const checked=new Set([...log.confirmed,...log.visited]);
    const first=mark.viaFrom ? walk.points.findIndex(p=>p.id===mark.viaFrom) : -1;
    let start=index;
    while (start>0 && walk.points[start-1].sectionId===target.sectionId) start--;
    const attempts=[
      mark.viaFrom && log.confirmed.includes(mark.viaFrom) ? walkingApproach(walk,index,mark.viaFrom) : undefined,
      first>=0 ? approachAfterSkip(walk,index,first,checked,mark.viaStart) : undefined,
      approachAfterSkip(walk,index,start,checked),
    ];
    for (const candidate of attempts) {
      if (!candidate) continue;
      const p=candidate.points[index];
      const next={...carry,viaFrom:p.script?.viaFrom,viaStart:p.script?.viaStart};
      if (matchesApproach(p,next)) return next;
      // Video labels differ from the new chapter names. The same signed
      // warp can now belong to an earlier stash. Carry just that action,
      // leaving any new cave entrance or portal for explicit confirmation.
      if (p.north && (from.id===NOD || from.id===SNEZHNAYA) && !mark.viaStart &&
          mark.via===1 && old.script.via?.length===1 && old.anchor.id===p.anchor.id) {
        const before=old.script.via[0],after=p.script?.via?.[0];
        if (before.mode==="teleport" && after?.mode==="teleport" &&
            before.x===after.x && before.y===after.y)
          return {...next,signature:checkpointRevision(p)};
      }
    }
    return;
  }

  get protectLegacy() {
    if (this.hasCopy || this.collecting || Object.keys(this.settings.ledger.cursor).some(id=>id.endsWith(":collect"))) return false;
    const {confirmed,visited,cursor}=this.settings.ledger;
    return !!(confirmed.length || visited.length || Object.keys(cursor).length || this.settings.taskReturn ||
      this.checkpoint.index || this.settings.inazumaReturns.length);
  }

  private collectionCopy(source:string):SmartSave|undefined {
    const country=this.countries.find(c=>c.id===source);
    // Reuse Mondstadt as the legacy backup source. The copy itself
    // still starts in the independent plan selected by the player.
    if (source===TEMPLE) source=MONDSTADT;
    if (!country || !supportsSwitch(source) || !this.protectLegacy) return;
    const state=this.countryState(country);
    const anchor=this.smartPreview(source)?.anchor ?? null;
    return {version:1,source,active:true,anchor,state};
  }

  async selectCountry(id:string) {
    const country=this.countries.find(c=>c.id===id);
    if (!country || !this.ready || this.disposed || this.switching || this.settings.off || this.quest || this.returning) return false;
    if (this.protectLegacy) return this.switchSave("collect",id);
    if (this.collecting && country===this.country && !this.progress.reviewing) return true;
    const state=this.countryState(country);
    if (state.route===this.settings.route) {
      if (this.progress.reviewing) this.move("review");
      return true;
    }
    const restart=this.switchTrackingRoute(this.lookup.get(state.route)!);
    this.settings=state;
    this.book=this.openBook(state.checkpoints);
    this.progress=resume(this.route,state.ledger);
    this.planAhead();
    this.configure({});
    if (restart && this.canTrack) this.setTracking(true,restart.nearby,restart.paused);
    return true;
  }

  continueMap(expected?:string) {
    const next=this.crossingMap;
    if (!next || (expected && next.to!==expected) || !this.ready || this.settings.off || this.disposed || this.switching) return;
    const route=this.lookup.get(next.to);
    if (!route) return;
    const ledger=this.settings.ledger;
    const target=next.target;
    const resume=next.optional && !target ? this.route.points[this.progress.index].id : undefined;
    this.configure({route:route.id,minePassage:undefined,
      ledger:target ? {...ledger,cursor:{...ledger.cursor,[route.id]:target}} :
        resume ? {...ledger,cursor:{...ledger.cursor,[this.route.id]:resume}} : ledger});
  }
  postponePassage() {
    const next=this.crossingMap;
    if (!next?.optional) return;
    if (next.target===cellar) this.configure({minePassage:undefined});
    else this.move(this.progress.index);
  }

  // Merge by map marker. A saved excursion can refer to the same reward as
  // a later manual skip. Pending observations take precedence over detours.
  get revisits() {
    const {ledger}=this.settings;
    const pending=new Set(ledger.visited);
    const rows:{key:string;name:string;detail:string;point:PlannedPoint;route:string;index:number;kind:"pending"|"later"|"pillars"}[]=[];
    const seen=new Set<number>();
    // A border chest can belong to two walks. Open the current country's
    // copy first so that leaving review brings back the same cursor.
    const current=this.country;
    const walks=[...current?.walks ?? [],...this.countries.filter(c=>c!==current).flatMap(c=>c.walks)];
    // A pending video or atlas point can predate the six full countries.
    // Prefer the guided projection when several walks contain the same ID.
    for (const walk of [...walks,...this.plans.filter(p=>!p.collection).map(p=>p.all)]) {
      if (seen.size===pending.size) break;
      for (const [index,p] of walk.points.entries()) {
        if (!pending.has(p.id) || seen.has(p.id)) continue;
        seen.add(p.id);
        const reason=ledger.reasons?.[p.id];
        rows.push({key:"p"+p.id,route:walk.id,index,kind:"pending",point:p,name:p.chapter?.name ?? p.area,
          detail:(p.script?.no ?? p.name)+" · "+(reason ? reviewNotes[reason] : "待核")});
      }
    }
    const pillar=this.pillarsDestination;
    if (pillar && !seen.has(pillar.id)) {
      const r=this.lookup.get(pillar.route) as PlannedRoute;
      const index=r.points.findIndex(p=>p.id===pillar.id);
      rows.push({key:"p"+pillar.id,route:r.id,index,point:r.points[index],
        kind:"pillars",name:"璃月 · 靖世九柱",detail:"核对九颗追叙之石"});
    }
    for (const plan of this.plans) {
      if (!plan.collection) continue;
      for (const {route,index,point} of this.returnsFor(plan.id)) {
        if (seen.has(point.id)) continue;
        seen.add(point.id);
        rows.push({key:"d"+point.id,route:route.id,index,point,kind:"later",name:point.chapter!.name,detail:point.script!.no+" · 已暂缓"});
      }
    }
    return rows;
  }

  async openRevisit(key:string) {
    if (!this.ready || this.settings.off || this.disposed || this.switching || this.returning || this.quest) return;
    let item=this.revisits.find(row=>row.key===key);
    if (!item) return;
    if (this.protectLegacy && item.route.endsWith(":collect")) {
      const target=item.route;
      const country=this.countries.find(c=>c.walks.some(w=>w.id===target));
      if (!country || !await this.selectCountry(country.id)) return;
      item=this.revisits.find(row=>row.key===key);
      if (!item || this.disposed || this.switching || this.settings.off) return;
    }
    if (item.kind==="pillars") return this.returnToPillars();
    const route=this.lookup.get(item.route)!;
    const id=route.points[item.index].id;
    if (item.kind==="later") return this.returnToField({route:item.route,id},{planId:this.byRoute.get(route.id)!.id});
    if (this.route.id!==route.id) this.configure({route:item.route});
    this.progress=resume(route,this.settings.ledger,true);
    this.move(item.index);
  }
  get regional() { return "anchor" in this.route.points[0] ? this.route as PlannedRoute : null; }
  walksFor(plan:Plan) { return routes.filter(r=>this.byRoute.get(r.id)===plan); }
  get walks() { return this.plan ? this.walksFor(this.plan) : []; }
  get guided() { return this.plan?.kind==="guided"; }
  get checkpoint() { return this.book.current(this.route,this.progress); }
  // A task pin belongs to the current save, independently of the rolling
  // history. Position data is optional and only drawn on the local canvas.
  get taskDestination() {
    const saved=this.settings.taskReturn;
    if (!saved || this.settings.ledger.confirmed.includes(ledgerId(saved.id))) return;
    const route=this.bookmarkRoute(saved);
    const index=route?.points.findIndex(p=>p.id===saved.id) ?? -1;
    if (!route || index<0) return;
    const point=(route as PlannedRoute).points[index];
    // Project the flag and step onto the same approach used for navigation.
    // Keep the saved fix intact in case the player switches terrain back.
    const mark=point.script ? alignCheckpoint(point,saved) : saved;
    const number=point.script ? (this.settings.ledger.visited.includes(ledgerId(mark.id)) ?
      point.script : nextReward(point.script,mark.via)).no : "第 "+(index+1)+" 点";
    return {route,index,mark,title:(point.chapter?.name ?? route.area)+" · "+number};
  }

  rememberTask() {
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.returning || this.taskDestination) return;
    const {index,collected}=this.progress;
    const point=this.route.points[index];
    if (collected.includes(point.id)) return;
    const stage=this.checkpoint;
    const taskReturn:Checkpoint=stage.last ?? {route:this.route.id,id:point.id,via:stage.index,at:Date.now()};
    // Stop both capture and the overlay before leaving the game route.
    // Never turn this into a pending visit or write the other save.
    const pin={...taskReturn};
    if (this.settings.inazumaTrip?.route===pin.route) pin.borrowed=true;
    this.configure({taskReturn:pin,enabled:false});
  }

  forgetTask() {
    if (!this.returning && this.settings.taskReturn) this.configure({taskReturn:undefined});
  }

  returning?:ReturnPath;
  private get displayRoute() { return this.returning?.view ?? this.route; }
  private get displayProgress() { return this.returning?.progress ?? this.progress; }

  showReturn(saved=false) {
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.returning || this.quest) return;
    if (saved) {
      const dest=this.taskDestination;
      if (!dest) return;
      const {mark,route,index}=dest;
      if (this.route.id!==route.id || this.progress.index!==index) {
        this.jumpToRoute(route,index,{record:mark,borrow:mark.borrowed});
      }
    }
    this.resetLeg();
    this.nearMode=false;
    this.returning=returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan,this.plans);
    this.focusReturn();
    this.redraw();
  }

  get surfaceEntrance() {
    const path=this.returning;
    const chenyu=this.plan?.id===LIYUE;
    const p=chenyu ? this.regional?.points[this.progress.index] : this.fieldStop;
    if (!p || p.north?.story || this.finished || this.quest || this.progress.reviewing || path?.index) return;
    if (path?.trip && path.trip!=="recheck" && !(path.trip==="entrance" && (path.view.mapId===36 || p.north || isMondField(p))) && !(path.trip==="camp" && isMondField(p))) return;
    // A Liyue video chapter can switch warps midway, e.g. to Chiwang Terrace.
    const via=this.checkpoint.via;
    if (chenyu && !path && via?.mode!=="teleport") return;
    const pin=via?.warpPin ?? via;
    const anchor=path?.view.start ?? (chenyu && pin ? this.plan?.anchors.find(a=>a.x===pin.x && a.y===pin.y) : p.anchor);
    const walk=anchor && this.displayPlan?.entrances?.get(anchor.id);
    return walk && (!path || (walk[0].x!==path.steps[0].x || walk[0].y!==path.steps[0].y)) ? walk : undefined;
  }

  showSurfaceEntrance() {
    const walk=this.surfaceEntrance;
    if (!walk || !this.ready || this.disposed || this.settings.off || this.switching) return;
    const path=fromSurface(this.returning ??
      returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan,this.plans),walk,this.displayPlan?.anchors);
    if (!path) return;
    this.resetLeg();
    this.nearMode=false;
    this.returning=path;
    this.focusReturn();
    this.redraw();
  }

  showSumeruTrip(key:string,surface=false) {
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.quest ||
        !this.sumeruStop || !this.plan) return;
    const old=this.returning;
    if (surface ? (!old?.errand?.alternative || old.errand.key!==key || old.index!==0) : !!old) return;
    const walk=sumeruSteps(this.plan,key,surface);
    if (!walk) return;
    const original=returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan,this.plans);
    this.crossMap(sumeruPath(original,walk));
  }

  showCamp(key:CampKey,at:number) {
    const point=this.mondStop;
    if (!point || point.id!==at || !this.ready || this.disposed || this.switching || this.settings.off ||
        this.returning || this.quest || this.finished || this.progress.reviewing || !this.plan) return;
    const walk=campSteps(this.plan,point,key);
    if (!walk) return;
    const home=returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan);
    this.crossMap(campPath(home,walk));
  }

  get quartzWalk() {
    const p=this.mondStop,path=this.returning;
    if (!p || !this.plan || this.quest || this.finished || this.progress.reviewing) return;
    // The chest / agate might already be checked while the shard is frozen.
    // Reuse its field record, not the temporary one-point rendering of it.
    if (path) {
      const id=path.view.points[0].id;
      if (path.trip!=="recheck" || path.index!==path.end || !this.mondNeed?.ids.includes(id) ||
          !this.settings.ledger.confirmed.includes(id)) return;
      const site=this.plan.variants?.find(r=>r.id===MONDSTADT+":complete")?.points.find(t=>t.id===id);
      return site && quartzSteps(this.plan,site);
    }
    if (this.checkpoint.via || this.progress.visited.includes(p.id) || this.progress.collected.includes(p.id)) return;
    return quartzSteps(this.plan,p);
  }
  showQuartz(at:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off ||
        (this.returning?.view.points[0].id ?? this.mondStop?.id)!==at) return;
    const steps=this.quartzWalk;
    if (!steps) return;
    const home=this.returning ?? returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan);
    this.crossMap(sidePath(home,"quartz",home.title,steps,"每颗红石只强化下一击。破冰后靠近碎片，交互启动。"));
  }

  get oculusSteps() {
    const p=this.natlanStop;
    if (!p || this.returning || this.quest || this.finished || this.progress.reviewing ||
        this.checkpoint.via || this.progress.visited.includes(p.id) || this.progress.collected.includes(p.id)) return;
    const main=this.lookup.get(this.route.mapId===36 ? SACRED_MOUNTAIN : NATLAN+":complete");
    return main && natlanLaunch(p,main as PlannedRoute);
  }

  showOculusStart(at:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.natlanStop?.id!==at) return;
    const steps=this.oculusSteps;
    if (!steps) return;
    const home=returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan);
    const note=steps[0].tip.includes("秒") ? "先看下一步再开计时，挑战途中不用切步。" :
      "从当前区域出发。已经做过的步骤可以直接翻过。";
    this.crossMap(sidePath(home,"oculus",home.title,steps,note));
  }

  showAbility(id:number,at:number) {
    const p=this.fontaineStop;
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.quest || !p || p.id!==at ||
        !this.plan || this.returning || this.finished || this.progress.reviewing || this.checkpoint.via) return;
    const path=abilityPath(this.plan,p,returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan),id,sidePath);
    if (path) this.crossMap(path);
  }

  showCityRiddle(fromStart=false) {
    const p=this.sumeruStop;
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.returning ||
        !this.plan || !p || ![34945,34710,34830,34831].includes(p.id)) return;
    const path=cityRiddle(this.plan,fromStart ? 34945 : p.id);
    if (!path) return;
    this.resetLeg();
    this.nearMode=false;
    this.returning=path;
    this.focusReturn();
    this.redraw();
  }

  private get mine() { return this.byRoute.get("guide:地下矿区"); }
  private get displayPlan() {
    if (this.returning?.trip==="recheck" && this.natlanStop)
      return this.byRoute.get(this.returning.view.mapId===36 ? SACRED_MOUNTAIN : NATLAN);
    return this.plan;
  }
  private get displayAnchors() {
    if (this.returning?.trip==="seed") return this.mine?.anchors;
    if (this.returning?.trip==="book" && this.returning.view.mapId===2) return this.byRoute.get(INAZUMA)?.anchors;
    return this.displayPlan?.anchors;
  }
  get canFindSeed() { return !!this.mine && this.sumeruStop?.chapter?.gate==="treasure"; }

  showSeed() {
    if (!this.ready || this.disposed || this.settings.off || this.switching || this.returning ||
        !this.canFindSeed || !this.mine || this.progress.reviewing || this.finished) return;
    const path=seedPath(this.mine);
    if (path) this.crossMap(path);
  }

  get canFindBook() {
    return !!this.inazumaStop && this.plan?.id===ENKANOMIYA && !this.quest &&
      !this.finished && !this.progress.reviewing && !this.returning;
  }
  showBook(key:string) {
    if (!this.ready || this.disposed || this.settings.off || this.switching || !this.canFindBook) return;
    const title=key==="library" ? "龙蛇藏归辑录 · 绘真" : books.find(b=>b.key===key)?.name;
    const plan=key==="bookDragon" ? this.byRoute.get(INAZUMA) : this.plan;
    if (!title || !plan) return;
    const path=libraryPath(plan,key,title);
    if (path) this.crossMap(path);
  }

  // A temporary trip uses its own chart, never the previous map's fix
  // or old terrain tiles. Keep both actual walks (and any borrowed walk) intact.
  private crossMap(path?:ReturnPath) {
    const tracking=this.tracking,paused=this.autoPaused;
    this.stopTracking();
    this.terrain=undefined;
    this.preview="";
    this.returning=path;
    this.nearbyStart.pin();
    if (tracking && this.canTrack) this.setTracking(true,false,paused);
    else {
      this.planAhead();
      this.redraw();
    }
  }

  private focusReturn() {
    const path=this.returning;
    if (!path) return;
    const {steps,index}=path;
    this.tracker?.focus(steps[index],steps[index-1] ?? steps[index],steps[index+1]);
  }

  returnStep(delta:1|-1) {
    const path=this.returning;
    if (!path || this.disposed || this.switching || this.settings.off) return;
    if (path.index===path.end && delta===1) {
      this.finishReturn(true);
      return;
    }
    if (path.index+delta<0 || path.index+delta>path.end) return;
    this.keys.clear();
    this.returning={...path,index:path.index+delta};
    this.focusReturn();
    this.redraw();
  }

  finishReturn(arrived=false) {
    const path=this.returning;
    if (!path || this.disposed || this.switching || this.settings.off) return;
    if ((path.trip==="quartz" && path.view.points[0].id===this.mondStop?.id) ||
        path.trip==="ability" || path.trip==="oculus") {
      this.crossMap();
      return;
    }
    if (path.trip==="seed" || path.trip==="book" || path.trip==="sumeru" || path.trip==="recheck" || path.trip==="quartz" || path.trip==="camp") {
      this.crossMap(arrived && path.index===path.end
        ? returnPath(this.route,this.progress.index,this.checkpoint.index,this.plan,this.plans)
        : undefined);
      return;
    }
    this.returning=undefined;
    this.resetLeg();
    this.nearbyStart.pin();
    // Only a transfer explicitly confirmed as such may advance an ordinary
    // via. All interactions and rewards still require normal confirmation.
    if (path.trip!=="riddle" && arrived && path.index===path.end && this.checkpoint.via?.mode==="teleport" && !this.needsStones) {
      this.shiftAction(1);
    } else {
      this.book.resume(this.route,this.progress);
      this.planAhead();
      this.redraw();
    }
    this.arrival.hold(this.position);
  }

  get needsStones() {
    const step=this.progress;
    const point=this.regional?.points[step.index];
    return point?.sectionId===PILLARS && !this.settings.pillarsReady && !step.reviewing &&
      !step.collected.includes(point.id) && !step.visited.includes(point.id);
  }
  get afterPillars() {
    if (!this.needsStones || !this.regional) return -1;
    const {visited,collected}=this.progress;
    return nextOutsidePillars(this.regional,this.progress.index,new Set([...visited,...collected]));
  }
  get canDeferPillars() {
    return this.needsStones && (this.afterPillars>=0 || !!this.countryTotals?.remaining[1]);
  }
  leavePillars(forOculi:boolean) {
    if (!this.ready || this.disposed || this.settings.off || !this.needsStones) return;
    const pillarsReturn={route:this.route.id,id:this.route.points[this.progress.index].id};
    if (forOculi) {
      if (!this.lookup.has(GEO)) return;
      this.configure({route:GEO,pillarsReturn});
      if (this.finished && this.progress.visited.length) this.move("review");
    } else {
      const next=this.afterPillars;
      if (next<0) {
        if (this.canDeferPillars) this.configure({pillarsReturn});
        return;
      }
      // Move only the cursor. Neither "visited" nor "collected" describes
      // the eleven rewards when the player never made the trip.
      this.settings={...this.settings,pillarsReturn};
      this.move(next);
    }
  }
  get pillarsDestination() {
    const mark=this.settings.pillarsReturn;
    if (!mark) return;
    const route=this.lookup.get(mark.route) as PlannedRoute | undefined;
    if (!route || !route.points.some(p=>p.id===mark.id && p.sectionId===PILLARS)) return;
    const {confirmed,visited}=this.settings.ledger;
    const open=route.points.filter(p=>p.sectionId===PILLARS && !confirmed.includes(p.id));
    const target=open.find(p=>p.id===mark.id && !visited.includes(p.id)) ??
      open.find(p=>!visited.includes(p.id)) ?? open[0];
    return target ? {route:route.id,id:target.id} : undefined;
  }
  returnToPillars() {
    if (!this.ready || this.disposed || this.settings.off) return;
    const dest=this.pillarsDestination;
    if (!dest) return;
    const route=this.lookup.get(dest.route)!;
    const index=route.points.findIndex(p=>p.id===dest.id);
    if (index<0) return;
    this.settings={...this.settings,pillarsReturn:undefined};
    this.jumpToRoute(route,index);
  }
  get fieldStop() {
    const point=this.regional?.points[this.progress.index];
    return point && isField(point) ? point : undefined;
  }
  get northStop() {
    const p=this.regional?.points[this.progress.index];
    return p?.north ? p : undefined;
  }
  get mondStop() {
    const p=this.regional?.points[this.progress.index];
    return p && isMondField(p) ? p : undefined;
  }
  get mondNeed() {
    const p=this.mondStop;
    return p && mondNeeds.get(p.id);
  }
  get natlanStop() {
    const p=this.regional?.points[this.progress.index];
    return p && isNatlanField(p) ? p : undefined;
  }
  get natlanNeed() {
    const p=this.natlanStop;
    return p && natlanNeeds.get(p.id);
  }
  get fontaineStop() {
    const point=this.regional?.points[this.progress.index];
    return point && isFontaineField(point) ? point : undefined;
  }
  get fontaineNeed() {
    const point=this.fontaineStop;
    return point && needs.get(point.id);
  }
  get sumeruStop() {
    const point=this.fieldStop;
    return point && isSumeruField(point) ? point : undefined;
  }
  // The ledger records both puzzles and rewards. Count them by identity
  // on the selected walk, never by the type of the current stop.
  get confirmedLabel() {
    const {collected}=this.progress;
    const total=this.countryTotals;
    if (total) return "已收 "+total.collected+(total.checked ? " · 已核 "+total.checked : "");
    if (this.northStop || this.mondStop || this.inazumaStop || this.fontaineStop || this.natlanStop ||
        this.regional?.points[0]?.chapter?.counter) {
      const seen=new Set(collected);
      const checks=this.regional!.points.reduce((n,p)=>n+Number(p.script?.field==="check" && seen.has(p.id)),0);
      if (this.route.id===ENKANOMIYA+":seals") return "已核 "+checks;
      return "已收 "+(collected.length-checks)+(checks ? " · 已核 "+checks : "");
    }
    if (!this.guided) return "已收 "+new Set(collected.map(ledgerId)).size;
    if (!this.sumeruStop) return (this.regional?.points[this.progress.index].script?.field==="check" ? "已核 " : "已收 ")+collected.length;
    const checked=collected.reduce((n,id)=>n+Number(isSumeruCheck(id)),0);
    return "已收 "+(collected.length-checked)+(checked ? " · 已核 "+checked : "");
  }
  get sumeruNeeds() {
    const point=this.sumeruStop;
    const main=point && this.plan?.variants?.find(r=>r.id===SUMERU+":complete");
    return point && main ? requirementsAt(point.id,main.points,stoneTypes,obelisks) : [];
  }
  get inazumaStop() {
    const point=this.regional?.points[this.progress.index];
    return point && isInazumaField(point) ? point : undefined;
  }
  get departureReminder() {
    if (!this.guided || this.returning || this.progress.reviewing || this.finished) return;
    const current=this.regional?.points[this.progress.index];
    const via=this.checkpoint.via;
    if (current?.name.endsWith("灵龛") && (!via || via.mode==="teleport"))
      return "查背包里的"+current.name+"之钥。缺钥匙先留这一处，已开门直接取箱。";
    if (current && (this.plan?.id===LIYUE || this.route.mapId===9)) {
      if (via && via.mode!=="teleport") return;
      return liyueDeparture(current);
    }
    const point=this.fieldStop;
    if (point && via?.mode==="teleport")
      return point.north ? northHint(point,this.settings) : isMondField(point) ? mondDeparture(point,this.settings) :
        isNatlanField(point) ? natlanDeparture(point,this.settings.natlanDone,this.settings.natlanBefore,this.settings) :
        isFontaineField(point) ? fontaineDeparture(point,this.settings.fontaineDone,this.settings.earlierTerrain) :
        isSumeruField(point) ? sumeruDeparture(point,this.settings.sumeruDone) :
        departureHint(point,this.settings.inazumaDone,this.settings.ledger.confirmed);
    return undefined;
  }
  // A story instance can close permanently. Only park remaining checks
  // from this instance, including when the player entered midway.
  get remainingStory() {
    const p=this.northStop;
    if (!p?.north?.story || this.progress.reviewing || this.finished || this.returning) return [];
    const {confirmed,visited}=this.settings.ledger;
    const seen=new Set([...confirmed,...visited]);
    if (seen.has(p.id)) return [];
    return this.regional!.points.filter(t=>t.north?.story && t.sectionId===p.sectionId && !seen.has(t.id)).map(t=>t.id);
  }
  deferStory(at:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.quest || at!==this.northStop?.id) return;
    const ids=this.remainingStory;
    if (ids.includes(at)) this.parkBatch(at,ids,"quest");
  }
  get lockedGroup() {
    if (this.returning || this.quest || this.progress.reviewing || this.finished || this.settings.off) return;
    if (!this.guided || (this.plan?.id!==LIYUE && this.route.mapId!==9)) return;
    const route=this.regional;
    if (!route) return;
    const at=route.points[this.progress.index].id, obstacle=liyueObstacle(at);
    if (!obstacle) return;
    const {confirmed,visited}=this.settings.ledger;
    if (confirmed.includes(at) || visited.includes(at)) return;
    const ids=obstacle.ids.filter(id=>!confirmed.includes(id) && !visited.includes(id) && route.points.some(p=>p.id===id));
    if (ids.length>1) return {at,route:route.id,ids,name:obstacle.name,note:obstacle.note};
    return;
  }
  deferLocked(route:string,at:number) {
    if (!this.ready || this.disposed || this.switching) return;
    const batch=this.lockedGroup;
    if (batch?.route===route && batch.at===at) this.parkBatch(at,batch.ids,batch.note);
  }
  private parkBatch(at:number,ids:number[],note:ReviewNote) {
    // Put the other untouched markers in the same pending queue before
    // advancing once. Preserve earlier confirmations and custom reasons.
    const {ledger,inazumaReturns}=this.settings;
    const rest=ids.filter(id=>id!==at);
    const reasons={...ledger.reasons};
    for (const id of rest) reasons[id]=note;
    this.settings={...this.settings,ledger:{...ledger,visited:[...ledger.visited,...rest],reasons},
      inazumaReturns:inazumaReturns.filter(m=>!ids.includes(m.id))};
    this.progress={...this.progress,visited:[...this.progress.visited,...rest]};
    this.move("visit");
  }
  // Multiple adjacent rewards may take several days. Continue at the
  // first unrelated stop without crediting later rewards in the group.
  get nextAfterVisit() {
    const point=this.fieldStop;
    if (!point || this.progress.reviewing || this.finished || this.returning) return;
    const visit=point.north ? (northItem(point) ? {ids:[point.id]} : undefined) : isMondField(point) ? mondVisit(point.id) : isNatlanField(point) ? natlanVisit(point.id) : isFontaineField(point) ? fontaineVisit(point.id) : isSumeruField(point) ? sumeruVisit(point.id) : visitAt(point.id);
    if (!visit || ("reminderOnly" in visit && visit.reminderOnly)) return;
    const {index,collected,visited}=this.progress;
    const seen=new Set([...collected,...visited]);
    if (seen.has(point.id)) return;
    const points=this.regional!.points;
    for (let i=index+1;i<points.length;i++) {
      if (!visit.ids.includes(points[i].id) && !seen.has(points[i].id))
        return {index:i,point:points[i]};
    }
    return undefined;
  }
  get stateBatch() {
    if (!this.sumeruStop || !this.nextAfterVisit) return;
    const {index,collected,visited}=this.progress;
    return stateRun(this.regional!.points,index,new Set([...collected,...visited]));
  }
  deferState(ids:number[]) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    const batch=this.stateBatch;
    if (!batch || ids.length!==batch.ids.length || ids.some((id,i)=>id!==batch.ids[i])) return;
    for (const id of batch.ids.slice().reverse()) this.markField(id);
    const walking=this.sumeruStop?.sectionId===batch.point.sectionId && !this.checkpoint.via;
    this.move(batch.index,false,walking ? this.progress.index : undefined);
  }
  deferVisit(id:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    const point=this.fieldStop, next=this.nextAfterVisit;
    if (!point || point.id!==id || this.quest || this.progress.reviewing || this.finished || this.returning) return;
    // The final vault cannot borrow a later cursor. Keep a pending marker
    // instead, so closing the walk or changing country never loses it.
    if (!next) {
      if (point.north && northItem(point) && !this.progress.collected.includes(id) &&
          !this.progress.visited.includes(id)) this.move("visit");
      return;
    }
    this.markField(id);
    const walking=point.sectionId===next.point.sectionId && !this.checkpoint.via;
    this.move(next.index,false,walking ? this.progress.index : undefined);
  }
  private markField(id:number) {
    const rest=this.settings.inazumaReturns.filter(m=>m.id!==id);
    const mark={route:this.route.id,id,borrowed:this.settings.inazumaTrip?.route===this.route.id};
    this.settings={...this.settings,inazumaReturns:savedReturns([mark,...rest])};
  }
  get nextFieldSection() {
    const point=this.fieldStop;
    if (!point || this.progress.reviewing || this.finished) return;
    const {collected,visited,index}=this.progress;
    const seen=new Set([...collected,...visited]);
    if (seen.has(point.id)) return;
    const points=this.regional!.points;
    for (let i=index+1;i<points.length;i++) {
      if (points[i].sectionId!==point.sectionId && !seen.has(points[i].id))
        return {index:i,name:points[i].chapter!.name};
    }
    return undefined;
  }
  // Build the reverse lookup once on the unfiltered walk. A specialty
  // route may contain the reward but none of the switches that unlock it.
  get islandSources():readonly PlannedPoint[] {
    const point=this.inazumaStop,plan=this.plan;
    if (!point || !plan) return [];
    const main=plan.variants?.find(r=>r.id===plan.id+":complete");
    if (!main) return [];
    let links=this.related.get(main);
    if (!links) {
      links=new Map();
      for (const p of main.points) {
        const id=p.script?.relatedId;
        if (!id) continue;
        const pins=links.get(id) ?? [];
        pins.push(p);
        links.set(id,pins);
      }
      this.related.set(main,links);
    }
    return links.get(point.id) ?? [];
  }

  get missingKeys() { return this.availableKeys(false); }
  get checkedKeys() {
    const seen=new Set(this.settings.ledger.confirmed);
    return this.availableKeys(true).filter(p=>seen.has(p.id));
  }
  private availableKeys(checked:boolean) {
    const p=this.inazumaStop;
    if (!p || this.plan?.id!==ENKANOMIYA || this.progress.reviewing || this.finished || this.returning ||
        (!p.name.startsWith("封锁点") && !sealGroups.some(g=>g.reward===p.id))) return [];
    const {ledger:{confirmed,visited},inazumaDone}=this.settings;
    if (confirmed.includes(p.id) || visited.includes(p.id)) return [];
    const keys=this.plan.variants?.find(r=>r.id===ENKANOMIYA+":keys");
    const seals=this.plan.variants?.find(r=>r.id===ENKANOMIYA+":seals");
    return keys && seals ? keySources(p,keys.points,seals.points,confirmed,visited,inazumaDone,checked) : [];
  }

  // A diversion is explicit and only to an
  // outstanding prerequisite for the current stop. Do not consume a pending
  // observation or change a confirmed item merely to show its location.
  fieldSource(id:number,includePending=false) {
    return this.source(id,includePending,false);
  }
  checkedSource(id:number) {
    const dest=this.source(id,false,true);
    return dest?.route.points[dest.index];
  }
  private source(id:number,includePending:boolean,checked:boolean) {
    const point=this.fieldStop,plan=this.plan;
    if (!point || !plan || this.progress.reviewing || this.finished || this.returning || this.quest) return;
    const {confirmed,visited}=this.settings.ledger;
    if (visited.includes(point.id) || confirmed.includes(point.id) || confirmed.includes(id)!==checked) return;
    const seal=sealGroups.find(g=>g.reward===point.id);
    const isSeal=seal && (seal.day.includes(id) || seal.night.includes(id));
    const isKey=!!this.inazumaStop && this.availableKeys(checked).some(key=>key.id===id);
    const isCrate=beforeDrain(point) && poolCrates.includes(id);
    const allowed=point.north ? point.north.need?.ids.includes(id) : isMondField(point) ? this.mondNeed?.ids.includes(id) : isNatlanField(point) ? this.natlanNeed?.ids.includes(id) : isFontaineField(point) ? this.fontaineNeed?.ids.includes(id) : isSumeruField(point) ? this.sumeruNeeds.some(g=>g.ids.includes(id)) :
      isSeal || isKey || isCrate || this.islandSources.some(p=>p.id===id) ||
      earlierVisit(point.id)?.source===id || supplies.some(g=>g.uses.includes(point.id) && g.items.some(([key])=>key===id));
    if (!allowed || point.id===id) return;
    const suffix=isSeal ? ":seals" : isKey ? ":keys" : isCrate ? ":crates" : ":complete";
    const route=point.north ? (plan.variants?.find(v=>v.id===plan.id+":complete") ?? plan.all).points.some(p=>p.id===id)
      ? plan.variants?.find(v=>v.id===plan.id+":complete") ?? plan.all : plan.variants?.find(v=>v.id===plan.id+":stashes") :
      isNatlanField(point) ? this.lookup.get(id>mountainOffset ? SACRED_MOUNTAIN :
      NATLAN+(totems.includes(id) ? ":totems" : ":complete")) as PlannedRoute|undefined :
      isFontaineField(point) ? fieldMain(plan) : plan.variants?.find(r=>r.id===plan.id+suffix);
    if (!route) return;
    const meeting=!checked && id===19409 ? kitoMeetings.findIndex(n=>!confirmed.includes(n)) : -1;
    const target=meeting>=0 ? kitoMeetings[meeting] : id;
    const pending=visited.includes(target);
    if (pending && !includePending) return;
    const index=route.points.findIndex(p=>p.id===target);
    const nearby=!pending && !this.checkpoint.via && index>=0 && (
      isSeal ? route.points[index].sectionId===point.sectionId :
      isCrate ? route.points[index].anchor.id===point.anchor.id :
      point.north ? route.points[index+1]?.id===point.id && besideNorth(route.points[index],point) :
      isMondField(point) ? route.points[index+1]?.id===point.id && mondBeside(route.points[index],point) :
      isNatlanField(point) ? route.mapId===plan.mapId && route.points[index+1]?.id===point.id && natlanBeside(route.points[index],point) :
      isFontaineField(point) ? route.points[index+1]?.id===point.id && besideReward(route.points[index],point) :
      isSumeruField(point) ? localSource(route.points,index,point) :
      route.points[index+1]?.id===point.id && islandPair(route.points[index],point));
    return index>=0 ? {route,index,target,pending,meeting,nearby} : undefined;
  }

  // Unlike a retry, a visit to an already checked source never borrows
  // another cursor. Route through its own cave/portal, even on a short walk.
  showCheckedSource(id:number,at:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.fieldStop?.id!==at) return;
    const dest=this.source(id,false,true);
    if (!dest || !this.plan) return;
    const {route,index}=dest;
    const pin=route.points[index];
    const path=returnPath(route,index,pin.script?.via?.length ?? 0,this.byRoute.get(route.id));
    this.crossMap({...path,trip:"recheck"});
  }
  leaveField(source?:number,retryId?:number,onSite=false) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.returning) return;
    const point=this.fieldStop;
    const dest=source===undefined ? this.nextFieldSection : this.fieldSource(source,retryId!==undefined);
    if (!point || !dest) return;
    // An explicit retry button names precisely one pending marker. Ignore
    // clicks that no longer match the current gate or the note shown.
    if (retryId!==undefined && (!("route" in dest) || !dest.pending || retryId!==dest.target)) return;
    if (onSite && (!("route" in dest) || !dest.nearby)) return;
    this.markField(point.id);
    if ("route" in dest) this.jumpToRoute(dest.route,dest.index,{
      restart:true, borrow:dest.route.id!==this.route.id || !!this.settings.inazumaTrip, retry:dest.pending, onSite,
    });
    else this.move(dest.index);
  }
  // The map picker can show saved detours even while another region or
  // an older video-based route is active. The follow panel stays local.
  returnsFor(planId:string) {
    if (![TEMPLE,SNEZHNAYA,NOD,MOON,MONDSTADT,INAZUMA,ENKANOMIYA,SUMERU,FONTAINE,OLD_SEA,NATLAN,SACRED_MOUNTAIN].includes(planId) || !this.settings.inazumaReturns.length) return [];
    const plan=this.byRoute.get(planId);
    if (!plan) return [];
    const {confirmed,visited}=this.settings.ledger;
    const seen=new Set([...confirmed,...visited]);
    const variants=new Map(plan.variants?.map(r=>[r.id,r]));
    if (plan.collection) variants.set(plan.collection.id,plan.collection);
    if (planId===TEMPLE || planId===MOON || planId===OLD_SEA || planId===SACRED_MOUNTAIN) variants.set(planId,plan.all);
    return this.settings.inazumaReturns.flatMap(mark=>{
      const route=variants.get(mark.route);
      if (!route || seen.has(mark.id)) return [];
      let positions=this.fieldIndices.get(route);
      if (!positions) {
        positions=new Map(route.points.map((p,i)=>[p.id,i]));
        this.fieldIndices.set(route,positions);
      }
      const index=positions.get(mark.id);
      if (index===undefined) return [];
      const point=route.points[index];
      if (!isField(point) ||
          (route.id===this.route.id && index===this.progress.index)) return [];
      return [{mark,route,index,point}];
    });
  }
  get fieldDestinations() {
    if (!this.fieldStop || this.progress.reviewing || !this.plan) return [];
    const rows=this.returnsFor(this.plan.id);
    if (!this.natlanStop || !this.settings.inazumaReturns.length) return rows;
    const other=this.returnsFor(this.plan.id===NATLAN ? SACRED_MOUNTAIN : NATLAN);
    if (!other.length) return rows;
    const byMark=new Map([...rows,...other].map(item=>[item.mark,item]));
    return this.settings.inazumaReturns.flatMap(m=>byMark.get(m) ?? []);
  }
  // Finishing a set advances the seals walk to the next set. Point back
  // to the nearby reward only on request, while a borrowed walk is active.
  get sealReturn() {
    if (this.settings.inazumaTrip?.route!==ENKANOMIYA+":seals" || this.progress.reviewing || this.returning) return;
    const mark=this.settings.inazumaReturns[0];
    const group=mark && sealGroups.find(g=>g.reward===mark.id);
    if (!group) return;
    const ids=[...group.day,...group.night];
    if (!ids.every(id=>this.settings.ledger.confirmed.includes(id))) return;
    const dest=this.fieldDestinations.find(d=>d.mark===mark);
    if (!dest) return;
    const section=dest.point.sectionId;
    return ids.every(id=>this.regional?.points.some(p=>p.id===id && p.sectionId===section)) ? mark : undefined;
  }
  get poolReturn() {
    if (this.settings.inazumaTrip?.route!==INAZUMA+":crates" || this.progress.reviewing || this.returning) return;
    const {confirmed,visited}=this.settings.ledger;
    if (!poolCrates.every(id=>confirmed.includes(id) || visited.includes(id))) return;
    const mark=this.settings.inazumaReturns[0];
    const dest=mark && this.fieldDestinations.find(d=>d.mark===mark);
    return dest && beforeDrain(dest.point) ? mark : undefined;
  }
  get sumeruReturn() {
    if (this.settings.inazumaTrip?.route!==SUMERU+":complete" || this.progress.reviewing || this.returning || this.checkpoint.via) return;
    const point=this.sumeruStop;
    const source=this.regional?.points[this.progress.index-1];
    if (!point || !source || !localPair(source,point) || !this.settings.ledger.confirmed.includes(source.id)) return;
    return this.fieldDestinations.find(d=>d.point.id===point.id && d.point.sectionId===point.sectionId)?.mark;
  }
  // A borrowed walk may already have reached the exact target on the
  // original walk. Transfer only the prefix proven by the last source.
  // The return may still start with a mandatory portal or a lower room.
  get natlanLocal() { return this.natlanStop ? this.linkedLocal : undefined; }
  get linkedLocal() {
    const point=this.northStop ?? this.mondStop ?? this.natlanStop, trip=this.settings.inazumaTrip;
    if (!point || !trip || trip.route!==this.route.id || this.progress.reviewing || this.returning ||
        this.quest || this.finished) return;
    const prior=this.regional?.points[this.progress.index-1];
    if (!prior || !(point.north?.need ?? this.mondNeed ?? this.natlanNeed)?.ids.includes(prior.id) ||
        !this.settings.ledger.confirmed.includes(prior.id)) return;
    const dest=this.fieldDestinations.find(d=>d.point.id===point.id && d.route.mapId===this.route.mapId);
    if (!dest || dest.point.sectionId!==point.sectionId || dest.point.anchor.id!==point.anchor.id ||
        dest.point.script?.entrance!==point.script?.entrance) return;
    const script=point.script!, via=dest.point.script?.via ?? [];
    let stage=via.length;
    if (prior.sectionId===point.sectionId) {
      if (script.via?.length || prior.script?.entrance!==script.entrance) return;
    } else {
      const joined=(point.north ? nextNorth : isMondField(point) ? nextMondPassage : nextNatlanPassage)(prior,dest.point);
      if (joined===undefined || script.viaFrom!==prior.id || script.walkStage!==joined ||
          this.checkpoint.index!==joined) return;
      stage=joined;
    }
    if (via.slice(0,stage).some(v=>v.t!=null || v.mode!=="teleport" &&
        (v.mode!=="walk" || !v.neededFor?.includes(point.id)))) return;
    return {mark:dest.mark,stage,next:via[stage]?.name};
  }
  // Once the last linked step is confirmed, put the original destination
  // ahead of unrelated walks. A pending totem never counts as confirmed.
  get natlanReturn() { return this.natlanStop ? this.linkedReturn : undefined; }
  get linkedReturn() {
    const point=this.northStop ?? this.mondStop ?? this.natlanStop;
    if (!point || !this.settings.inazumaTrip || this.progress.reviewing || this.returning || this.quest) return;
    const mark=this.settings.inazumaReturns[0];
    const dest=mark && this.fieldDestinations.find(d=>d.mark===mark);
    const need=dest?.point.north?.need ?? (mark && (isMondField(point) ? mondNeeds : natlanNeeds).get(mark.id));
    if (!need || need.ids.filter(id=>this.settings.ledger.confirmed.includes(id)).length<(dest?.point.north?.need?.count ?? need.ids.length) ||
        !this.route.points.some(p=>need.ids.includes(p.id))) return;
    return dest && dest.point.id!==point.id ? dest : undefined;
  }
  get localReturn() {
    if (this.northStop || this.natlanStop || this.mondStop) return this.linkedLocal?.mark;
    const point=this.fontaineStop ?? this.inazumaStop;
    if (!point) return this.sumeruReturn;
    if (this.settings.inazumaTrip?.route!==(this.plan?.id===OLD_SEA || this.plan?.id===SACRED_MOUNTAIN ? this.plan.id : this.plan?.id+":complete") ||
        this.progress.reviewing || this.returning || this.checkpoint.via) return;
    const source=this.regional?.points[this.progress.index-1];
    if (!source || !(isFontaineField(point) ? besideReward(source,point) : islandPair(source,point)) ||
        !this.settings.ledger.confirmed.includes(source.id)) return;
    return this.fieldDestinations.find(d=>d.point.id===point.id && d.point.sectionId===point.sectionId)?.mark;
  }
  get obeliskReturn() {
    const mark=this.settings.inazumaReturns[0];
    if (!mark || !obelisks[mark.id] || !this.sumeruStop || this.returning || this.progress.reviewing) return;
    return this.fieldDestinations.find(d=>d.mark===mark);
  }
  get keyReturn() {
    if (this.settings.inazumaTrip?.route!==ENKANOMIYA+":keys" || this.progress.reviewing || this.returning) return;
    const mark=this.settings.inazumaReturns[0];
    if (!mark || !sealGroups.some(g=>g.reward===mark.id || g.day.includes(mark.id) || g.night.includes(mark.id))) return;
    return this.fieldDestinations.find(d=>d.mark===mark);
  }
  // The next point can be on a different island. Remind players using
  // grips before they leave, without permanently hiding that point's cue.
  private detour?: {hint:string;until:number};
  get detourReminder() { return this.detour?.hint; }
  private detourCue(point:PlannedPoint,ledger:Ledger) {
    const parent=this.settings.inazumaReturns[0];
    if (!parent) return;
    const pattern=stoneTypes[point.id];
    if (pattern && obelisks[parent.id]?.split(" ").includes(pattern) &&
        ledger.confirmed.includes(point.id) && this.obeliskReturn)
      return "已记「"+pattern+"」。打开侧栏可回尖碑，缺几枚请以背包为准。";
    if (((point.north && this.fieldDestinations.find(d=>d.mark===parent)?.point.north?.need?.ids.includes(point.id)) ||
        point.script?.relatedId===parent.id || needs.get(parent.id)?.ids.includes(point.id) || natlanNeeds.get(parent.id)?.ids.includes(point.id) || mondNeeds.get(parent.id)?.ids.includes(point.id)) && ledger.confirmed.includes(point.id) &&
        this.fieldDestinations.some(d=>d.mark===parent))
      return "这一步已记。可从侧栏返回原点，奖励仍需单独确认。";
    if (!this.settings.inazumaTrip) return;
    if (this.keyReturn && ledger.confirmed.includes(point.id))
      return point.name+"已记。打开侧栏可回去解印，也可继续补收键纹。";
    if (this.settings.inazumaTrip.route===INAZUMA+":crates" && poolCrates.includes(point.id) &&
        poolCrates.every(id=>ledger.confirmed.includes(id) || ledger.visited.includes(id)) &&
        this.fieldDestinations.some(d=>d.mark===parent && beforeDrain(d.point))) {
      return poolCrates.some(id=>ledger.visited.includes(id))
        ? "还有木匣待核。先别开闸，打开侧栏可回水月池原线。"
        : "水道四只木匣已收。打开侧栏可回原线，再开闸排水。";
    }
    if (this.settings.inazumaTrip.route===ENKANOMIYA+":seals") {
      const group=sealGroups.find(g=>g.reward===parent.id);
      const ids=group && [...group.day,...group.night];
      if (ids?.includes(point.id) && ids.every(id=>ledger.confirmed.includes(id)))
        return "本组已核齐。还在现场可打开侧栏回奖励点。领奖后单独确认。";
    }
    return undefined;
  }
  returnToField(mark:FieldMark,{planId,onSite=false}:{planId?:string;onSite?:boolean}={}) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.returning) return;
    const options=planId===undefined ? this.fieldDestinations : this.returnsFor(planId);
    const dest=options.find(d=>d.mark.route===mark.route && d.mark.id===mark.id);
    if (!dest || (onSite && this.sealReturn!==dest.mark && this.localReturn!==dest.mark && this.poolReturn!==dest.mark)) return;
    // A borrowed main walk can itself borrow the seal walk. Switching to
    // seals restored the main cursor, so protect it again on the way back.
    const {inazumaReturns}=this.settings;
    const stage=onSite ? this.linkedLocal?.stage : undefined;
    this.settings={...this.settings,inazumaReturns:inazumaReturns.filter(m=>m!==dest.mark)};
    this.jumpToRoute(dest.route,dest.index,{restart:true,borrow:dest.mark.borrowed,onSite,stage});
  }
  // Several Liyue video actions used to belong to the chest and now
  // belong to the preceding mechanism. Finish the exact signed approach
  // once. The inserted mechanism is still open when this walk wraps.
  private legacyLiyue(route:PlannedRoute,mark:Checkpoint) {
    if (route.id!==LIYUE+":collect" || !mark.signature || mark.viaFrom) return;
    const old=this.lookup.get(LIYUE+":complete") as PlannedRoute|undefined;
    const p=old?.points.find(p=>p.id===mark.id);
    if (!p || !matchesApproach(p,mark)) return;
    const index=route.points.findIndex(t=>t.id===p.id);
    if (index<0 || matchesApproach(route.points[index],mark)) return;
    const points=route.points.slice();
    points[index]={...p,sectionId:points[index].sectionId};
    return {...route,points};
  }
  private bookmarkRoute(mark:Checkpoint) {
    const route=this.lookup.get(mark.route);
    if (!route || this.byRoute.get(mark.route)?.kind!=="guided") return route;
    const index=route.points.findIndex(p=>p.id===mark.id);
    if (index<0) return route;
    const {confirmed,visited}=this.settings.ledger;
    const base=localApproach(route as PlannedRoute,index,confirmed,visited);
    const point=base.points[index];
    const legacy=this.legacyLiyue(base,mark);
    if (legacy) return legacy;
    const field=isField(point);
    if (!mark.viaFrom && (!field || matchesApproach(point,mark))) return base;
    const checked=new Set([...confirmed,...visited]);
    // Returning to an earlier bookmark can revisit a now-confirmed reward.
    checked.delete(mark.id);
    if (mark.viaFrom && confirmed.includes(mark.viaFrom)) {
      const direct=walkingApproach(base,index,mark.viaFrom) ??
        (isMondField(point) ? mondSwordApproach(base,index,this.byRoute.get(mark.route)!.all,mark.viaFrom) : undefined);
      if (direct && matchesApproach(direct.points[index],mark)) return direct;
    }
    const first=mark.viaFrom ? base.points.findIndex(p=>p.id===mark.viaFrom) : -1;
    const previous=approachAfterSkip(base,index,first,checked,mark.viaStart);
    if (!field || matchesApproach(previous.points[index],mark)) return previous;
    // A reordered cave can move its old entrance behind the saved target.
    // Keep the target ID and rebuild from today's first stop in this section.
    let start=index;
    while (start>0 && base.points[start-1].sectionId===point.sectionId) start--;
    return approachAfterSkip(base,index,start,checked);
  }

  get bookmarks() {
    const pending=new Set(this.settings.ledger.visited);
    const shown=new Set<string>();
    return this.book.alignedHistory(mark=>{
      const route=this.bookmarkRoute(mark) as PlannedRoute | undefined;
      return route?.points.find(p=>p.id===mark.id);
    }).filter(({mark})=>{
      if (!pending.has(ledgerId(mark.id))) return true;
      const key=mark.route+"/"+mark.id;
      if (shown.has(key)) return false;
      shown.add(key);
      return true;
    }).map(({mark,point})=>{
      const via=point.script?.via?.[mark.via];
      const title=point.chapter?.name ?? point.area;
      const number=point.script ? (pending.has(ledgerId(mark.id)) ? point.script : nextReward(point.script,mark.via)).no : point.name;
      const action=pending.has(ledgerId(mark.id)) ? "待核" : via?.t!=null ? "开箱" : via?.name ?? "目标";
      const variant=mark.route.endsWith(":collect") ? this.lookup.get(mark.route) : this.byRoute.get(mark.route)?.variants?.find(v=>v.id===mark.route);
      return {mark,label:(variant ? variant.area+" · " : "")+title+" · "+number+" · "+action};
    });
  }
  restoreBookmark(mark:Checkpoint) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    if (!this.lookup.has(mark.route)) this.expandPlans();
    const route=this.bookmarkRoute(mark);
    if (!route) return;
    const entry=this.book.findBookmark(route,mark);
    if (entry) this.jumpToRoute(route,entry.index,{record:entry.mark,borrow:entry.mark.borrowed});
  }
  private jumpToRoute(route:Route,index:number,{restart:resetStage,borrow,retry,onSite,stage,record}:{
    restart?:boolean;borrow?:boolean;retry?:boolean;onSite?:boolean;stage?:number;record?:Checkpoint;
  }={}) {
    if (this.quest) return;
    // Set route + cursor together. A transient focus on the default target
    // would replace the restored via before the second render.
    // A normal bookmark can end a detour on the very same route. Restore
    // its original cursor before applying the selected action in either direction.
    const borrowing=borrow && canBorrow(route.id);
    const change=this.route.id!==route.id || (!!this.settings.inazumaTrip && !borrowing);
    const restart=change ? this.switchTrackingRoute(route) : undefined;
    if (borrowing && !this.settings.inazumaTrip) {
      const cursor=this.settings.ledger.cursor[route.id];
      const latest=this.book.data.latest.find(mark=>mark.route===route.id);
      this.settings={...this.settings,inazumaTrip:{route:route.id,cursor,latest}};
    }
    // On a return the player is at the prerequisite, not inside the cave
    // where they last stopped. Explicit history bookmarks keep their stage.
    if (resetStage) this.book.restartPoint(route,route.points[index].id);
    if (onSite) this.book.startOnSite(route,index,Date.now(),stage);
    // Opening a pending pin is a review. Keep the active action and cursor
    // until the player explicitly asks to retry the entire approach.
    const pending=!!record && this.settings.ledger.visited.includes(ledgerId(record.id));
    if (record && !pending && this.byRoute.get(route.id)?.kind==="guided")
      this.book.restoreTask(route,record,Date.now());
    this.settings={...this.settings,route:route.id};
    this.progress=resume(route,this.settings.ledger,pending);
    if (retry) {
      this.progress.index=index;
      this.move("retry");
    } else this.move(index);
    if (restart && this.canTrack) this.setTracking(true,restart.nearby,restart.paused);
  }
  shiftAction(delta:1|-1) {
    if (this.returning || this.quest) return;
    if (!this.ready || this.disposed || this.switching || this.settings.off || !this.guided || this.progress.reviewing || this.needsStones) return;
    if (!this.book.shift(this.route,this.progress,delta,Date.now()).advanced) return;
    this.keys.clear();
    this.lastAuto=undefined;
    this.detour=undefined;
    this.progress.countdown=undefined;
    this.arrival.reset();
    this.planAhead();
    this.save();
    this.redraw();
  }
  confirmComplete() {
    if (this.quest) return;
    if (this.returning) return this.returnStep(1);
    if (!this.ready || this.disposed || this.settings.off) return;
    if (this.crossingMap) {
      // A grip still confirms the recent automatic visit, never both it
      // and a change of map. The panel also allows leaving it pending.
      if (this.recentIndex>=0) return this.correctLast(false);
      return this.continueMap();
    }
    if (this.needsStones) {
      if (this.recentIndex>=0) this.correctLast(false);
      return;
    }
    if (this.checkpoint.via) {
      this.shiftAction(1);
    } else if (this.recentIndex >= 0) {
      this.correctLast(false);
    } else {
      this.move("collect");
    }
  }

  get finished() {
    const step = this.progress;
    return !step.reviewing && step.collected.length + step.visited.length === this.route.points.length;
  }

  fromHere() {
    if (this.guided || !this.tracking || !this.located || currentGame().id !== this.trackingGame) return;
    const index = nearestOpen(this.route,this.progress,this.nav?.fix ?? null);
    if (index >= 0) this.move(index);
  }
  togglePause() {
    if (!this.tracking || (!this.guided && !this.settings.auto) || this.progress.reviewing) return;
    this.autoPaused=!this.autoPaused;
    this.book.pause();
    this.arrival.reset();
    this.progress.countdown=undefined;
    this.redraw();
  }

  setPanelOpen(visible:boolean) {
    if (this.disposed || visible===this.panelOpen) return;
    this.panelOpen=visible;
    if(this.quest) {this.quest.sync(); return;}
    if (!visible) this.endAlignment();
    if(this.timing) this.timing.receivedAt=undefined;
    if (this.settings.off) {
      if (visible) { this.game=currentGame(); this.notify(); }
      return;
    }
    this.book.pause();
    this.keys.clear();
    this.arrival.sample(this.route.points[this.progress.index], null, Date.now());
    this.progress.countdown=undefined;
    // Switch the live map between the side panel and the external overlay.
    if (this.ready && this.active) this.redraw();
  }

  private planAhead(unfinished?: Via,walkFrom?:number) {
    if (this.returning) return this.focusReturn();
    const step=this.progress;
    this.approach=undefined;
    const base=this.regional;
    if (base && this.guided && !step.reviewing && !step.visited.includes(base.points[step.index].id)) {
      const point=base.points[step.index];
      const last=this.book.data.latest.find(c=>c.route===base.id && c.id===point.id);
      // Distinguish a new jump past checked markers from a normal arrival.
      // On reload the previous index is gone, so use the saved map ID.
      if (walkFrom) this.approach=walkingApproach(base,step.index,walkFrom);
      if (!this.approach && last && (last.viaFrom || isField(point) || base.id===LIYUE+":collect")) this.approach=this.bookmarkRoute(last) as PlannedRoute;
      else if (!last && step.index>0 && (unfinished || step.from!==step.index-1)) {
        const checked=new Set([...step.collected,...step.visited]);
        let first=step.index, viaStart=0;
        // A fresh jump (including a smart switch into the middle of a cave)
        // needs its entrance even when earlier markers are still open.
        const entering=step.from<0 && isField(point);
        while (first>0 && first-1!==step.from && base.points[first-1].sectionId===point.sectionId &&
               (entering || checked.has(base.points[first-1].id))) first--;
        // A skipped action may already be inherited from a previous skip.
        // It still references the original Via, even after several skips.
        if (unfinished && step.from>=0 && step.from<step.index) {
          for (let i=step.from;i>=0 && base.points[i].sectionId===point.sectionId;i--) {
            const offset=base.points[i].script?.via?.indexOf(unfinished) ?? -1;
            if (offset>=0) { first=i; viaStart=offset; break; }
          }
        }
        if (first<step.index && !checked.has(point.id)) this.approach=approachAfterSkip(base,step.index,first,checked,viaStart);
      }
      if (!this.approach) this.approach=localApproach(base,step.index,step.collected,step.visited);
    }
    const route=this.route;
    step.ahead=upcoming(route,step,this.nearMode);
    const target=route.points[step.index];
    const anchor=this.regional?.points[step.index].anchor ?? route.start;
    const script=this.regional?.points[step.index].script;
    const via=script?.via;
    if (walkFrom && script?.walkStage!==undefined) this.book.startOnSite(route,step.index,Date.now(),script.walkStage);
    const stage=this.guided ? this.book.focus(route,step,Date.now()) : undefined;
    const joined=script?.viaFrom && (!via?.length || script.walkStage===stage?.index);
    const previous=joined ? route.points[step.index-1] : via?.[(stage?.index ?? 0)-1] ?? route.points[step.from];
    this.tracker?.focus(stage?.via ?? target,previous ?? anchor,
      stage?.via ? via?.[stage.index+1] ?? target : route.points[step.ahead[0]]);
  }
  get recognized() {
    return !!this.game.id && (isGenshin(this.game.name) || this.settings.binding === this.game.id);
  }

  // Reading a preview must never focus a route or record a checkpoint.
  smartPreview(source=this.copySource) {
    if (!supportsSwitch(source) || (this.hasCopy && this.copySource!==source)) return;
    const old=this.lookup.get(source) as PlannedRoute | undefined;
    const full=this.lookup.get(source+":complete") as PlannedRoute | undefined;
    if (!old || !full || !this.ready || this.settings.off) return;
    const log=this.settings.ledger;
    const step=resume(old,log);
    const seen=step.collected.length+step.visited.length;
    if (!this.inCopy && !seen && !log.cursor[source]) return;
    const anchor=this.smart?.active ? this.smart.anchor :
      seen===old.points.length ? null : old.points[step.index].id;
    return compareWalks(old,full,log,anchor);
  }

  private createCopy(mode:SwitchMode,source:string): SmartSave | undefined {
    const plan=this.smartPreview(source);
    if (!plan?.next) return;
    const complete=source+":complete";
    const route=mode==="added" ? source+":added" : complete;
    const walk=this.lookup.get(route) as PlannedRoute | undefined;
    if (!walk) return;
    const {ledger,checkpoints}=endExcursion(this.settings,this.book.data);
    const target=mode==="added" ? walk.points[resume(walk,ledger).index] :
      mode==="fill" ? plan.first : plan.next;
    if (!target || (mode==="added" && !plan.addedOpen)) return;
    const cursor={...ledger.cursor,[complete]:plan.next.id,[route]:target.id};
    const stage=checkpoints.latest.find(c=>c.route===source && c.id===target.id);
    // Never copy the old skip owner into a new sequence. For northern
    // episodes, reconstruct and validate both approaches before rebinding.
    let carry:Checkpoint|undefined;
    if (stage && !checkpoints.latest.some(c=>c.route===route && c.id===target.id)) {
      if (route===complete && (source===NOD || source===SNEZHNAYA)) {
        const video=this.byRoute.get(source)!.all;
        carry=this.collectionMark(walk,video,video.points.findIndex(p=>p.id===target.id),target,stage,ledger);
      } else if (!stage.viaFrom) carry={...stage,route};
    }
    if (carry && source===MONDSTADT && route===complete && !matchesApproach(target,carry)) {
      const video=this.byRoute.get(source)!.all;
      const i=video.points.findIndex(p=>p.id===target.id);
      const original=video.points[i],previous=video.points[i-1];
      const confirmedFrom=previous && previous.sectionId===original.sectionId && ledger.confirmed.includes(previous.id)
        ? previous.id : undefined;
      const index=walk.points.indexOf(target);
      if (!original || !matchesApproach(original,carry)) carry=undefined;
      else {
        const sword=!carry.via && confirmedFrom && mondSwordApproach(walk,index,video,confirmedFrom);
        if (sword) carry={...carry,viaFrom:confirmedFrom,signature:checkpointRevision(sword.points[index])};
        else {
          const via=mondCopyStage(original,target,carry.via,walk.points[index-1],confirmedFrom);
          carry=via===undefined ? undefined : {...carry,via,signature:checkpointRevision(target)};
        }
      }
    }
    const state={...this.settings,route,inazumaTrip:undefined,ledger:{...ledger,cursor},
      checkpoints:carry ? {...checkpoints,latest:[carry,...checkpoints.latest]} : checkpoints};
    return {version:1, source, active:true, anchor:plan.anchor, state};
  }

  // Choose the starting point once. Existing copies can only be resumed.
  // The original file is read again on return and never saved by this action.
  async switchSave(mode?:SwitchMode|"collect",source=this.copySource) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.quest ||
        (this.hasCopy ? mode!==undefined || source!==this.copySource : mode===undefined)) return false;
    this.switchError="";
    this.switching=true;
    this.keys.clear();
    this.notify();
    try {
      await this.saving;
      if (this.disposed || this.saveError) return false;
      const current=this.smart;
      const copy=current ? {...current,active:!current.active,
        state:current.active ? {...this.settings,checkpoints:this.book.data} : current.state} :
        mode==="collect" ? this.collectionCopy(source) : this.createCopy(mode!,source);
      if (!copy) return false;
      const saved:Saved=copy.active ? copy.state : await read();
      if (this.disposed || !validProgress(saved) || (!saved.ledger && !saved.progress))
        throw Error("无法读取跟跑进度");
      await writeSmart(copy,current?.active ?? null);
      if (this.disposed) return false;
      this.smart=copy;
      this.stopTracking();
      this.terrain=undefined;
      this.preview="";
      this.applySave(saved);
      void setMapOnline(!this.settings.off && this.settings.online);
      this.updateGame(true);
      return true;
    } catch {
      this.switchError="换线未完成，请检查存档和可用空间后重试。";
      return false;
    } finally {
      this.switching=false;
      this.notify();
    }
  }

  // Normal ordered traversal wraps at the end. The earlier points stay
  // open, so a player can also return for them before finishing the walk.
  followCopy(fill:boolean) {
    if (!this.inCopy || this.switching || this.disposed) return;
    const plan=this.smartPreview();
    const next=fill ? plan?.earlier[0] : plan?.next;
    const route=this.lookup.get(this.copySource+":complete");
    if (route && next) this.jumpToRoute(route,route.points.indexOf(next));
  }

  private applySave(saved:Saved) {
    this.returning=undefined;
    this.approach=undefined;
    if (!validProgress(saved)) throw Error("进度记录格式异常");
    this.book = this.openBook(saved.checkpoints);
    // Filter only a modern, already migrated save. A missing/renamed
    // route and older saves must take the full migration path.
    const ledger=saved.ledger;
    const only=this.makePlans && saved.off===true && typeof saved.route==="string" &&
      ledger?.confirmed && ledger.visited && ledger.cursor ? saved.route : undefined;
    if (only && this.makePlans) this.installPlans(this.makePlans(only));
    if (only && this.lookup.has(only)) {
      // The resume card may read a single route, but its saved ledger is
      // shared by all countries. Validate it on wake before saving.
      this.projectTerrain(saved);
      this.settings={...restore(saved,this.choices),ledger:ledger!};
    } else this.settings=this.loadActive(saved);
    this.keys.setBindings(this.settings.bindings);
    // On upgrade keep the old cursor, but continue through the entire country.
    if (saved.progress && !saved.ledger && this.plan) {
      const oldId = this.settings.ledger.cursor[this.route.id];
      if (oldId && this.plan.all.points.some(p => p.id === oldId)) {
        this.settings.ledger.cursor[this.plan.id] = oldId;
      }
      this.settings.route = this.plan.id;
    }
    this.progress = resume(this.route,this.settings.ledger);
    this.planAhead();
    if (this.settings.off) this.releasePlans();
  }

  async start() {
    if (this.ready || this.disposed || this.reading) return;
    this.reading=true;
    try {
      const [original, smart] = await Promise.all([read(), readSmart()]);
      if (this.disposed) return;
      if (smart !== null && (smart.version !== 1 || typeof smart.active !== "boolean" ||
          (smart.source!==undefined && !supportsSwitch(smart.source)) ||
          !(smart.anchor === null || Number.isSafeInteger(smart.anchor)) ||
          !validProgress(smart.state) || !smart.state.ledger)) throw Error("智能换线副本格式异常");
      this.smart = smart;
      this.applySave(smart?.active ? smart.state : original);
      this.saveError = "";
      await setMapOnline(!this.settings.off && this.settings.online);
    } catch {
      this.saveError = "读取进度失败，原有记录未改动。";
      this.notify();
      return;
    } finally {
      this.reading=false;
    }
    if (this.disposed || this.ready) return;
    this.ready = true;
    if (this.settings.off) this.notify();
    else this.watchGame();
  }

  private watchGame(follow=false) {
    if (follow) this.game=currentGame();
    // begin() already refreshes the game, requests terrain and saves. Do
    // not render a manual preview immediately before the live panel.
    if (follow && this.recognized) this.begin();
    else this.updateGame(true);
    this.tick = setInterval(() => this.updateGame(false), 1500);
  }

  // Closing the assistant is different from hiding QAM or pausing auto-advance.
  // Keep progress and preferences, but leave no session, tile retry or game poll.
  turnOff() {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    this.endQuest(false);
    clearInterval(this.tick);
    this.tick=undefined;
    this.returning=undefined;
    this.settings={...this.settings,off:true,enabled:false};
    this.active=this.showing=false;
    ++this.revision;
    this.stopTracking();
    this.updateInput();
    this.terrain=undefined;
    this.preview=this.error="";
    this.releasePlans();
    this.save();
    void setMapOnline(false,true);
    // Invalidate the backend writer now, even if a previous frame is stalled.
    this.pendingFrame=undefined;
    this.queued=hide().catch(()=>{
      if (this.settings.off && !this.disposed) {
        this.error="未收到浮窗关闭确认，服务超时后会自动回收。";
        this.notify();
      }
    });
    this.notify();
  }

  wake(follow=false) {
    if (!this.ready || this.disposed || !this.settings.off) return;
    if (this.makePlans) {
      this.settings=this.loadActive(this.settings);
      this.keys.setBindings(this.settings.bindings);
      // Rebuild a raw atlas step if a suspended save used pre-quest IDs.
      if (!this.guided && !this.progress.reviewing) this.progress=resume(this.route,this.settings.ledger);
      this.planAhead();
    }
    this.settings={...this.settings,off:false};
    void setMapOnline(this.settings.online);
    this.watchGame(follow);
    if (!follow || !this.recognized) this.save();
  }

  subscribe(listener: () => void) {
    this.listeners.add(listener);
    if (this.ready && !this.preview) this.redraw();
    listener();
    return () => { this.listeners.delete(listener); };
  }

  private notify() { for (const listener of this.listeners) listener(); }

  configure(change: Partial<Settings>) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    if (this.quest) return;
    if (change.route && !this.lookup.has(change.route)) {
      this.expandPlans();
      if (!this.lookup.has(change.route)) return;
    }
    const changed = !!change.route && change.route !== this.settings.route;
    const mapChange = change.online!==undefined && change.online!==this.settings.online;
    const nextBindings = change.bindings ? normalizeBackBindings(change.bindings) : undefined;
    const bindingsChanged = nextBindings && BACK_BUTTONS.some(button =>
      nextBindings[button.id] !== this.settings.bindings[button.id]);
    if (bindingsChanged) this.keys.setBindings(nextBindings!);
    if (change.enabled === false || mapChange || change.binding !== undefined) this.stopTracking();
    const restart=changed ? this.switchTrackingRoute(this.lookup.get(change.route!)!) : undefined;
    this.settings = { ...this.settings, ...change,
      ...(nextBindings ? {bindings:nextBindings} : {}) };
    if (mapChange) {
      this.terrain=undefined;
      void setMapOnline(this.settings.online);
    }
    if (changed) {
      this.progress = resume(this.route, this.settings.ledger);
      this.planAhead();
    }
    if (change.auto !== undefined) this.autoPaused=false;
    if (change.pillarsReady!==undefined) this.keys.clear();
    if (change.crop || change.auto !== undefined || change.careful!==undefined || change.dwell !== undefined || change.pillarsReady!==undefined) {
      this.book.pause();
      this.arrival.reset();
      this.progress.countdown = undefined;
    }
    if (change.crop) {
      this.endAlignment();
      this.nav = undefined;
      this.cameraStatus = this.tracking ? "正在校准" : "";
      this.tracker?.recalibrate(change.crop);
    }
    this.save();
    this.updateGame(true);
    if (restart && this.canTrack) this.setTracking(true,restart.nearby,restart.paused);
  }

  private save() {
    // Capture the destination when queuing the write, not when the RPC runs.
    const snapshot = {...this.settings,checkpoints:this.book.data};
    const copy = this.smart?.active ? {...this.smart,state:snapshot} : null;
    this.saving = this.saving.then(() => copy ? writeSmart(copy,true) : write(snapshot)).then(
      () => this.writeStatus(""),
      () => this.writeStatus("本次进度未写入，请检查插件设置目录。"),
    );
  }

  private writeStatus(error: string) {
    if (this.disposed || this.saveError===error) return;
    this.saveError=error;
    // Updating the panel alone leaves the in-game HUD showing the old state.
    if (!this.settings.off && (this.active || this.listeners.size)) this.redraw();
    else this.notify();
  }

  retrySave() {
    if (this.ready && !this.disposed && this.saveError) this.save();
  }

  attachCalibration = (canvas: HTMLCanvasElement | null) => {
    if (this.calibrationCanvas === canvas) return;
    this.endAlignment();
    this.calibrationCanvas?.getContext("2d")?.clearRect(0,0,160,160);
    this.calibrationCanvas = canvas;
  };

  private endAlignment(message = "") {
    if (this.alignment) clearTimeout(this.alignment.timer);
    this.alignment = undefined;
    this.alignmentStatus = message;
    if (message) this.notify();
  }

  alignArrow() {
    if (!this.panelOpen || !this.calibrationCanvas || !this.tracking || this.alignment) return;
    this.alignmentStatus = "正在对准，请保持小地图可见…";
    this.alignment = {points:[], frames:0, timer:setTimeout(() => {
      this.endAlignment("未找到稳定箭头，请检查画面布局。");
    },3000)};
    this.notify();
  }

  // Require three consecutive full crops. Discard the frame that changed
  // the crop so its old coordinates cannot advance the guide.
  private alignFrame(pixels: Uint8ClampedArray) {
    const check = this.alignment;
    if (!check) return false;
    const point = calibrationOffset(pixels);
    const samples = check.points;
    if (!point || samples.some(p => Math.hypot(point.x-p.x,point.y-p.y)>2)) samples.length=0;
    if (point) samples.push(point);
    if (samples.length===3) {
      const mean = {x:0,y:0};
      for (const p of samples) { mean.x+=p.x/3; mean.y+=p.y/3; }
      const crop=alignedCrop(this.settings.crop,mean);
      if (!crop) this.endAlignment("偏移超出范围，请先选择画面布局。");
      else {
        if (crop.dx!==this.settings.crop.dx || crop.dy!==this.settings.crop.dy) this.configure({crop});
        this.endAlignment("已对准箭头，收起侧栏后继续跟随。");
        return true;
      }
    } else if (++check.frames>=12) this.endAlignment("未找到稳定箭头，请检查画面布局。");
    return false;
  }

  private resetLeg() {
    this.detour=undefined;
    this.book.pause();
    this.lastAuto=undefined;
    this.keys.clear();
    this.nearbyStart.reset();
    this.arrival.reset();
    this.progress.countdown=undefined;
  }

  private switchTrackingRoute(route:Route) {
    const previousMap=this.displayRoute.mapId ?? 2;
    this.returning=undefined;
    if (this.settings.inazumaTrip) {
      const {ledger,checkpoints}=endExcursion(this.settings,this.book.data);
      this.settings={...this.settings,ledger,inazumaTrip:undefined};
      this.book=this.openBook(checkpoints);
    }
    this.resetLeg();
    if (previousMap!==(route.mapId ?? 2)) {
      // A preview can be open even when the visual tracker has never run.
      // Only adjacent legs on the same map may reuse the previous tiles.
      this.terrain=undefined;
      this.preview="";
    }
    if (!this.tracker) return;
    if (!this.canTrack || currentGame().id!==this.trackingGame) {
      this.stopTracking();
      return;
    }
    const plan=this.byRoute.get(route.id);
    if (this.tracker.retarget(route,plan?.anchors)) {
      this.nearMode=this.nearMode && plan?.kind!=="guided";
      this.autoPaused=this.autoPaused && (plan?.kind==="guided" || this.settings.auto);
      return;
    }
    // Single-chart walks have no regional search plan. Start their own
    // chart only after the route and any bookmarked stage are both set.
    const restart={nearby:this.nearMode,paused:this.autoPaused};
    this.stopTracking();
    return restart;
  }

  private stopTracking(reason = "") {
    this.resetLeg();
    this.pendingGame = 0;
    this.pendingNear = this.nearMode = this.autoPaused = false;
    this.tracker?.close();
    this.tracker = undefined;
    this.timing=undefined;
    this.layers=undefined;
    if(this.lastProjection!=="hidden") this.lastProjection="";
    this.nav = undefined;
    this.trackingGame = 0;
    this.cameraStatus = reason;
    this.attachCalibration(null);
  }

  // Only an explicit panel action can start visual guidance, even on a previously bound game.
  begin(nearby = false) {
    if (!this.ready || this.disposed || this.settings.off || this.quest || !this.recognized || currentGame().id !== this.game.id || this.tracking) return;
    this.pendingGame = this.game.id;
    this.pendingNear=nearby;
    this.configure({ enabled:true });
    if (this.canTrack) this.setTracking(true,nearby);
  }

  setTracking(enable: boolean, nearby = false, paused = false) {
    if (this.quest || !this.ready || this.disposed || this.settings.off) return;
    this.stopTracking();
    this.nearMode = enable && nearby && !this.guided && this.canTrack;
    this.planAhead();
    if (!enable || !this.canTrack || currentGame().id !== this.game.id) {
      this.redraw();
      return;
    }
    this.autoPaused = paused && (this.guided || this.settings.auto);
    this.trackingGame = this.game.id;
    this.timing={interval:new Timings(),render:new Timings()};
    this.cameraStatus = "正在准备本路线地图…";
    let paintedRevision=-1, previousNotice="";
    const tracker: Tracking = new Tracking(this.settings.crop,
      () => this.canTrack && this.tracker === tracker && !this.disposed &&
        currentGame().id === this.trackingGame,
      async (nav, pixels, receivedAt) => {
        if (this.tracker !== tracker || currentGame().id !== this.trackingGame) return;
        const previous=this.nav;
        this.nav = nav.fix && !reliable(nav.fix)
          ? { ...nav, fix:null, heading:null, status:"正在复核位置" }
          : nav;
        if(this.timing) {
          const last=this.timing.receivedAt;
          this.timing.receivedAt=!this.panelOpen && this.nav.fix ? receivedAt : undefined;
          if(last!==undefined && this.timing.receivedAt!==undefined)
            this.timing.interval.add(this.timing.receivedAt-last);
        }
        if (this.calibrationCanvas && pixels) {
          const ctx = this.calibrationCanvas.getContext("2d");
          const image = ctx?.createImageData(160,160);
          if (image && ctx) {
            image.data.set(pixels);
            ctx.putImageData(image, 0, 0);
          }
          if (this.alignFrame(pixels)) return;
        }
        const step = this.progress;
        const target = this.route.points[step.index];
        const now=Date.now();
        const pressing=this.keys.pressing(now);
        const canGuide = !this.returning && !this.crossingMap && !this.finished && !step.reviewing && !this.calibrationCanvas &&
          !this.switching && !this.autoPaused && !this.panelOpen && !pressing && !this.needsStones;
        // Map 9's markers all carry layer 0, including stacked chambers.
        const canAdvance = canGuide && this.settings.auto && this.route.mapId!==9 &&
          !("layer" in target && target.layer) &&
          !step.collected.includes(target.id) && !step.visited.includes(target.id);
        const nearby=this.nearMode ? this.nearbyStart.sample(this.route,step,canGuide ? nav.fix : null,now) : null;
        const stage=this.guided ? this.book.sample(this.route,step,canGuide ? this.position : null,now,this.settings.auto,this.settings.careful,this.settings.dwell===1) : undefined;
        if (stage?.advanced) {
          this.detour=undefined;
          this.arrival.reset();
          this.planAhead();
        }
        if (stage?.changed) this.save();
        const waiting=stage?.via || stage?.frozen || stage?.advanced ||
          this.regional?.points[step.index].script?.field ||
          (this.settings.careful && this.regional?.points[step.index].script?.manual);
        step.countdown = this.arrival.sample(target, canAdvance && !waiting ? this.position : null, now, this.settings.dwell);
        // A new arrival or a completed approach replaces the previous leg.
        // Opening QAM or holding a key cancels the timer, not that change.
        if (stage?.advanced || step.countdown!==undefined) this.lastAuto=undefined;
        if (nearby!==null) this.move(nearby,true);
        else if (step.countdown === 0) this.move("visit",true);
        else if (stage?.advanced) this.redraw();
        else {
          // Run all arrival, watchdog and checkpoint logic on fresh frames.
          // Only a truly unchanged view can skip canvas and layer work.
          const next=this.nav;
          const notice=[step.countdown,stage?.frozen,this.recentIndex,this.keys.verified].join("/");
          if (next.chart && previous && paintedRevision===this.revision && !stage?.changed &&
              previousNotice===notice && previous.chart===next.chart && previous.status===next.status && previous.help===next.help &&
              previous.heading===next.heading && previous.fix?.x===next.fix?.x &&
              previous.fix?.y===next.fix?.y && previous.fix?.span===next.fix?.span) return;
          paintedRevision=this.revision;
          previousNotice=notice;
          this.previewFrame();
        }
        // The next capture need not wait for X11 or Decky's reply.
      },
      message => {
        if (this.tracker !== tracker) return;
        this.stopTracking(message);
        this.redraw();
      },
      message => {
        if (this.tracker!==tracker) return;
        this.cameraStatus=message;
        this.redraw();
      }, this.settings.online,()=>Boolean(this.calibrationCanvas));
    this.tracker = tracker;
    this.redraw();
    void tracker.start(this.displayRoute, this.displayProgress.index, this.displayAnchors);
    this.planAhead();
  }

  private get cues() {
    const note=this.settings.ledger.reasons?.[ledgerId(this.route.points[this.progress.index].id)];
    const recent=this.recentIndex;
    const recentKey=recent>=0 && this.settings.buttons && this.inputAvailable
      ? (BACK_BUTTONS.find(b=>this.settings.bindings[b.id]==="confirm") ??
         BACK_BUTTONS.find(b=>this.settings.bindings[b.id]==="confirmRecent"))?.id
      : undefined;
    return { crossingMap:this.crossingMap, countryPending:this.countryTotals?.pending, reviewNote:note && reviewNotes[note], returning:this.returning, departure:this.departureReminder, detour:this.detourReminder,
      stage:this.returning ? returnStage(this.returning) : this.guided ? this.checkpoint : undefined, careful:this.settings.careful, auto:this.settings.auto,
      paused:this.autoPaused && !this.returning, nearby:this.nearMode, recent, recentKey, needsStones:!this.returning && this.needsStones,
      unsaved:Boolean(this.saveError),
      cameraStatus:this.cameraStatus, anchors:this.displayAnchors,
      manualPreview:this.active && !this.tracking && !this.pendingGame,
      loading:this.terrain?.loading,offline:!this.settings.online,retrying:this.terrain?.retryAt!==undefined };
  }

  private previewFrame() {
    if (!this.nav) return;
    if(this.active && this.tracking && !this.panelOpen && this.nav.chart) {
      this.publish(undefined,this.timing?.receivedAt);
      return;
    }
    if(this.panelOpen && this.terrain && (this.panelCanvas || this.nav.chart)) {
      if (this.panelCanvas) paintPanel(this.panelCanvas,this.displayRoute,this.displayProgress,this.terrain.pictures,this.nav,this.cues);
      // Keep side text and controls responsive on loss/recovery, without
      // rebuilding the rest of the panel for every degree of a turn.
      const signal=this.located ? (this.heading==null ? "north" : "live") : this.nav.status+(this.nav.help ?? "");
      if(signal!==this.panelSignal || Date.now()-this.panelPaint>=(this.panelCanvas ? 250 : 1000)) {
        this.panelPaint=Date.now();
        this.panelSignal=signal;
        this.notify();
      }
      return;
    }
    const image=paint(this.displayRoute,this.displayProgress,this.terrain?.pictures ?? [],this.nav,this.cues);
    if(image!==this.preview || !this.showing) this.publish(image);
    else this.notify();
  }

  correctLast(undo:boolean) {
    const result=correctVisit(this.route,this.progress,this.settings.ledger,this.recentIndex,undo);
    if (!result) return;
    this.lastAuto=undefined;
    this.progress=result.progress;
    if (!undo && this.settings.taskReturn && result.ledger.confirmed.includes(ledgerId(this.settings.taskReturn.id)))
      this.settings={...this.settings,taskReturn:undefined};
    if (undo) {
      this.nearbyStart.pin();
      this.arrival.hold(this.nav?.fix);
    }
    this.planAhead();
    this.configure({ledger:result.ledger});
  }

  setReviewNote(id:number,note:ReviewNote) {
    const ledger=this.settings.ledger,key=ledgerId(id);
    if (!this.ready || this.disposed || this.settings.off || this.route.points[this.progress.index].id!==id ||
        !ledger.visited.includes(key) || !isReviewNote(note)) return;
    this.configure({ledger:{...ledger,reasons:{...ledger.reasons,[key]:note}}});
  }

  move(action: Change | number, automatic = false, walkFrom?:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || this.quest || this.returning?.trip) return;
    this.keys.clear();
    this.returning=undefined;
    const route = this.route;
    const previous=this.progress.index;
    const unfinished=this.guided && (action==="visit" || action==="next") ? this.checkpoint.via : null;
    if (this.needsStones && (action==="collect" || action==="visit")) return;
    if (this.crossingMap && (action==="visit" || action==="collect")) return;
    if (action==="retry") {
      const id=route.points[previous].id;
      if (!this.progress.visited.includes(id)) return;
      this.book.restartPoint(route,id);
    }
    if (action==="reset") {
      this.book.clear(route);
      if (this.settings.inazumaTrip) this.settings={...this.settings,inazumaTrip:undefined};
      if (this.regional?.points.some(p=>p.sectionId===PILLARS))
        this.settings={...this.settings,pillarsReady:false,pillarsReturn:undefined};
    }
    const point=this.regional?.points[previous];
    const note=action==="visit" && !automatic ? northReview(point) ?? mondReview(point) ?? natlanReview(point) ?? fontaineReview(point) ?? sumeruReview(point) ?? inazumaReview(point) ?? skipNote(route.points[previous].id,point) : undefined;
    const {ledger,progress} = update(route,this.progress,this.settings.ledger,action,this.nearMode,note);
    if (this.collecting && (point?.id===tunnel || action==="reset") && this.route.mapId===9)
      this.settings={...this.settings,minePassage:action==="collect" && !this.progress.reviewing || undefined};
    // Retain the old end-of-surface cursor until the player accepts the
    // return to the mine or chooses to start the newly added pickups.
    if (this.collecting && point?.id===cellar && !this.progress.reviewing &&
        (action==="collect" || action==="visit") && route.points[progress.index].id!==cellar &&
        this.regional?.points[progress.index].script?.pickupAfter!==undefined &&
        ledger.confirmed.includes(tunnel) && this.country?.walks[1] && ledger.cursor[this.country.walks[1].id])
      ledger.cursor[route.id]=cellar;
    // A local detour can bypass tomorrow's rewards without leaving the area.
    if (walkFrom===previous && typeof action==="number") progress.from=walkFrom;
    const pinned=this.settings.taskReturn;
    if (pinned && ((action==="collect" && ledgerId(route.points[previous].id)===ledgerId(pinned.id)) ||
        (action==="reset" && route.points.some(p=>ledgerId(p.id)===ledgerId(pinned.id))))) {
      this.settings={...this.settings,taskReturn:undefined};
    }
    if (this.settings.inazumaReturns.length && (action==="reset" || action==="visit" || action==="collect")) {
      const touched=action==="reset" ? new Set(route.points.map(p=>ledgerId(p.id))) : new Set([ledgerId(route.points[previous].id)]);
      this.settings={...this.settings,inazumaReturns:this.settings.inazumaReturns.filter(m=>!touched.has(m.id))};
    }
    this.lastAuto=action==="visit" && automatic ? {index:previous} : undefined;
    if (action==="collect" || (action==="visit" && !automatic) || action==="retry") this.arrival.hold(this.nav?.fix);
    else if (action !== "visit") this.arrival.reset();
    if (!automatic && action!=="visit" && action!=="collect") this.nearbyStart.pin();
    else this.nearbyStart.nextLeg();
    let direct:number|undefined;
    if (point && (isField(point) || this.regional?.points[progress.index].script?.pickupAfter===point.id) && progress.from===previous && !this.progress.reviewing) {
      const next=this.regional!.points[progress.index];
      // When all intermediate markers have been checked in a different
      // walk, use the same start as a direct jump to this distant pin.
      if (progress.index>previous+1 && point.sectionId===next.sectionId &&
          !next.script?.entrance?.includes("/") && shorterTransfer(point,next,next.anchor)) {
        progress.from=-1;
      }
      if (action==="collect" && !automatic && !this.checkpoint.via &&
          !this.progress.collected.includes(point.id) && !this.progress.visited.includes(point.id) &&
          progress.index===previous+1) direct=point.id;
    }
    const hint=point && !this.progress.reviewing && (action==="collect" || action==="visit") &&
      !this.progress.collected.includes(point.id) && this.detourCue(point,ledger);
    this.detour=hint ? {hint,until:Date.now()+7500} : undefined;
    this.progress = progress;
    this.planAhead(unfinished ?? undefined,direct);
    this.configure({ ledger });
  }

  private updateGame(force: boolean) {
    if (this.disposed || this.settings.off) return;
    if (this.detour && Date.now()>=this.detour.until) {
      this.detour=undefined;
      force=true;
    }
    const old = this.game;
    this.game = currentGame();
    if (old.id !== this.game.id) this.keys.reset();
    if (this.quest) {
      if (this.recognized && old.id===this.game.id) { this.quest.sync(); return; }
      this.endQuest(false);
      force=true;
    }
    if (this.pendingGame && this.pendingGame !== this.game.id) this.pendingGame = 0;
    const active = this.settings.enabled && this.recognized;
    if (this.tracker && (!active || this.trackingGame !== this.game.id)) this.stopTracking();
    if (force || active !== this.active || old.id !== this.game.id || old.name !== this.game.name) {
      const wasActive = this.active;
      this.active = active;
      this.reconnecting = false;
      this.error = "";
      if (!active && wasActive) {
        this.showing = false;
        this.queued = this.queued.then(() => hide()).catch(() => {});
      }
      this.updateInput();
      if (active || this.listeners.size) this.redraw();
      else { ++this.revision; this.preview = ""; }
      this.notify();
    }
    // The existing 1.5 s game tick owns the retry schedule. No timers
    // survive a route change, an offline transition or unloading the plugin.
    if ((this.active || this.listeners.size) && this.settings.online &&
        this.terrain?.retryAt!==undefined && Date.now()>=this.terrain.retryAt) {
      this.retryTerrain();
    }
    if (this.active && this.showing && Date.now() - this.lastBeat >= 5500) {
      this.lastBeat = Date.now();
      const rev = this.revision;
      void heartbeat().catch(() => false).then(alive => {
        if (!this.active || this.revision !== rev || currentGame().id !== this.game.id) return;
        if (alive) {
          this.reconnecting = false;
          return;
        }
        // If CEF slept through the watchdog, repaint once on resume. Avoid a
        // tight restart loop if Gamescope or the RPC server is unavailable.
        this.showing = false;
        this.updateInput();
        if (this.tracker) this.stopTracking("浮窗连接中断，请重新开启视觉导航。");
        if (!this.reconnecting) {
          this.reconnecting = true;
          this.redraw();
          return;
        }
        this.error = "浮窗连接已断开，请重试。";
        this.notify();
      });
    }
  }

  private updateInput(restart = false) {
    const enabled = this.active && this.showing && this.settings.buttons && !this.disposed &&
      BACK_BUTTONS.some(button => this.settings.bindings[button.id] !== "none");
    if (restart || !enabled || this.input?.game !== this.game.id) {
      this.input?.unregister();
      this.input = undefined;
      this.keys.reset();
    }
    if (enabled && !this.input) {
      this.input = new BackInput(this.game.id, this.onBackKey, () => this.keys.clear(), () => {
        this.keys.reset();
        this.notify();
      });
    }
  }

  private onBackKey = (controller: number, key: number, pressed: boolean) => {
    if (!this.active || !this.showing || this.disposed || this.switching || this.panelOpen || !this.settings.buttons ||
        currentGame().id !== this.game.id || sideMenuOpen()) {
      this.keys.clear();
      return;
    }
    const id=this.route.points[this.progress.index].id;
    const action=this.keys.event(controller,key,pressed,{
      game:this.game.id, id, recent:this.recentIndex, now:Date.now(),
    });
    if (this.returning) {
      if (action==="previous") this.returnStep(-1);
      if (action==="confirm" || action==="collect") this.returnStep(1);
      return;
    }
    if (this.crossingMap && (action==="collect" || action==="confirm")) {
      this.confirmComplete();
      return;
    }
    switch (action) {
      case "pause": this.togglePause(); break;
      case "visit":
        if (!this.progress.reviewing && !this.progress.collected.includes(id) && !this.progress.visited.includes(id)) this.move("visit");
        break;
      case "undoRecent": this.correctLast(true); break;
      case "confirmRecent": this.correctLast(false); break;
      case "confirm": this.confirmComplete(); break;
      case "previous": {
        const stage=this.checkpoint;
        if (!stage.rewardOnly && stage.index>0 && !this.needsStones) this.shiftAction(-1);
        else this.move(action);
        break;
      }
      case "collect":
        if (this.checkpoint.via) this.shiftAction(1);
        else this.move(action);
        break;
    }
  };

  // At most one RPC in flight and one replaceable pending draw. Compose at
  // send time so discarded frames never mutate the worker's image cache.
  private publish(image?:string, receivedAt?:number) {
    if (image!==undefined) {
      this.preview=image;
      this.notify();
    }
    if (!this.active) return;
    const pending=this.pendingFrame;
    if(pending) {
      pending.revision=this.revision;
      pending.image=image;
      pending.receivedAt=receivedAt;
      return;
    }
    const job={revision:this.revision,image,receivedAt};
    this.pendingFrame=job;
    this.queued=this.queued.then(async()=>{
      if (this.pendingFrame!==job) return;
      this.pendingFrame=undefined;
      const {revision}=job;
      if (this.disposed || this.revision!==revision || !this.active) return;
      const s=this.settings;
      const position=this.tracking && s.position==="left" ? "right" : s.position;
      let frame:string|Scene;
      let projection="";
      if (this.panelOpen) {
        if (this.showing && this.lastProjection==="hidden" && !this.pendingGame) return;
        frame=transparentFrame();
        projection="hidden";
      } else if(job.image!==undefined) frame=job.image;
      else {
        const args=[this.displayRoute,this.displayProgress,this.terrain!.pictures,this.nav,this.cues] as const;
        try {
          frame=compose(this.layers??=new Layers(),...args);
          projection=JSON.stringify([position,s.size,s.opacity,frame.draw]);
          if (!frame.put && this.showing && this.lastProjection===projection) return;
        } catch {
          this.layers=undefined;
          frame=paint(...args);
        }
      }
      if(typeof frame==="string") frame=frame.slice(frame.indexOf(",")+1);
      this.lastProjection="";
      // Snapshot at send time. A newer fix can arrive while this draw waits
      // for the X11 acknowledgement. A tile-only repaint is not a new fix.
      const sentAt=job.receivedAt;
      const result=await show(frame,position,s.size,s.opacity);
      if(this.disposed || this.revision!==revision) return;
      if(result.ok && sentAt!==undefined) this.timing?.render.add(performance.now()-sentAt);
      this.lastProjection=projection;
      // After sleep a repaint can recreate the worker before the heartbeat
      // sees the watchdog cleanup. Its old grip listener is gone as well.
      const restarted=result.ok && result.generation !== this.overlayGeneration;
      const wasShowing=this.showing;
      this.overlayGeneration=result.generation;
      this.showing=result.ok;
      if (restarted || wasShowing !== this.showing) this.updateInput(restarted);
      if (!result.ok) { ++this.revision; this.stopTracking(); }
      this.lastBeat=Date.now();
      this.error=result.ok ? "" : (result.error || "无法开启游戏浮窗");
      if (this.pendingGame && this.canTrack && this.pendingGame===currentGame().id)
        this.setTracking(true,this.pendingNear);
      if (this.panelOpen || !this.tracking || this.error) this.notify();
    }).catch(()=>{
      if (this.revision!==job.revision) return;
      ++this.revision;
      this.error="无法连接叠加层，请确认 Decky 服务正在运行。";
      this.stopTracking();
      this.showing=false;
      this.updateInput();
      this.notify();
    });
  }

  private renderStep() {
    const {pictures,loading}=this.terrain!;
    this.mapStatus=loading ? "正在加载地形" : pictures.length
      ? (this.settings.online ? "米游社地形" : "离线地形")
      : this.settings.online ? "地形加载失败" : "该区域未缓存";
    try {
      if(this.panelOpen && (this.pendingGame || this.tracking)) {
        if(this.panelCanvas) paintPanel(this.panelCanvas,this.displayRoute,this.displayProgress,pictures,this.nav,this.cues);
        this.notify();
        this.publish();
      } else if(this.active && this.tracking && !this.panelOpen && this.nav?.chart) this.publish();
      else this.publish(paint(this.displayRoute,this.displayProgress,pictures,this.nav,this.cues));
    } catch {
      this.preview = "";
      this.error = "地图绘制失败，请使用下方文字指引。";
      if (this.active) this.queued = this.queued.then(() => hide()).catch(() => {});
      this.showing = false;
      this.updateInput();
      this.notify();
    }
  }

  retryTerrain() {
    const previous=this.terrain;
    if (!previous || previous.loading || previous.pictures.length || !this.settings.online) return;
    this.terrain=undefined;
    this.redraw(previous.retryAt===undefined ? 0 : previous.attempt+1);
  }

  redraw(attempt=0) {
    if (this.quest || this.disposed || this.settings.off) return;
    ++this.revision;
    const route=this.displayRoute, progress=this.displayProgress;
    const script=this.regional?.points[this.progress.index].script;
    const stage=this.returning?.index ?? this.checkpoint.index;
    const online=this.settings.online;
    const key=[route.id,progress.index,progress.from,stage,script?.viaFrom,script?.viaStart,online].join("/");
    // Keep a single public leg alive through camera startup, lost frames and
    // panel toggles. A changing player position never starts a map request.
    if(this.terrain?.key===key){
      this.renderStep();
      return;
    }
    const terrain:NonNullable<typeof this.terrain>={key,attempt,loading:true,pictures:this.terrain?.pictures ?? []};
    this.terrain=terrain;
    this.renderStep();
    void mapImages(route,progress.index,progress.from,online,stage).catch(()=>[]).then(pictures=>{
      if(this.disposed || this.terrain!==terrain) return;
      terrain.pictures=pictures;
      terrain.loading=false;
      if(online && !pictures.length && attempt<terrainDelays.length)
        terrain.retryAt=Date.now()+terrainDelays[attempt];
      // Use the newest frame and the current settings, never replay the fix
      // from when a slow tile download was started.
      if(this.active || this.listeners.size) this.renderStep();
      else this.preview="";
    });
  }

  close() {
    this.endQuest(false);
    this.stopTracking();
    this.disposed = true;
    this.panelCanvas=undefined;
    this.terrain=undefined;
    this.active = false;
    ++this.revision;
    clearInterval(this.tick);
    this.updateInput();
    this.listeners.clear();
    void hide().catch(() => {});
  }
}
