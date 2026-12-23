import { callable } from "@decky/api";
import { Router } from "@decky/ui";
import { isGenshin, routes, type Progress, type Route } from "./routes";
import { Arrival, NearbyStart, correctVisit, migrate, isReviewNote, nearestOpen, reliable, resume, reviewNotes, upcoming, update, type Change, type Ledger, type ReviewNote, type Step } from "./journey";
import type { Plan, PlannedRoute } from "./planner";
import { approachAfterSkip, nextReward } from "./courses";
import { CHENYU_ITEMS, LIYUE, OFFERINGS, GEO, PILLARS, nextOutsidePillars, skipNote, validPillarsMark, type PillarsMark } from "./liyueTour";
import { inazumaReview, isInazumaField, kitoMeetings, savedPrerequisites, savedReturns, savedSupplies, sealGroups, supplies, type InazumaMark } from "./inazumaProgress";
import { compareWalks, supportsSwitch, type SwitchMode } from "./smartRoute";
import { Layers, type Scene } from "./layers";
import { compose, mapImages, paint, paintPanel, setMapOnline, transparentFrame, type NavigationFrame } from "./hud";
import { Tracking } from "./tracking";
import { alignedCrop, calibration, type Calibration, type XY } from "./vision";
import { calibrationOffset } from "./heading";
import { BackKeys, BACK_BUTTONS, defaultBackBindings, normalizeBackBindings, type BackBindings, type BackButton } from "./backkeys";
import { BackInput } from "./backInput";
import { Checkpoints, matchesApproach, type Checkpoint, type CheckpointData, type Via } from "./checkpoints";

type Position = "left" | "center" | "right";
type Size = "small" | "large";
// When an island or specialty route borrows the main walk to locate a
// prerequisite, only the active excursion gets a new cursor. Put back
// the borrowed route's own cursor and action when the player leaves it.
type Excursion = {route:string; cursor?:number; latest?:Checkpoint};

function restoreExcursion(value:Excursion|undefined,route:Route) {
  if (!value || value.route!==route.id ||
      !/^guide:(稻妻:complete|渊下宫:(complete|seals))$/.test(route.id)) return;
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

// The first target can own an instruction solely for a later reward
// (e.g. Rinzou's notebook). Apply the same rule as inherited approaches
// without changing the shared route, even for a bookmark or a restart.
function localApproach(route:PlannedRoute,index:number,confirmed:number[],visited:number[]) {
  const point=route.points[index], script=point.script;
  if (!script?.via?.length || !isInazumaField(point)) return route;
  const via=script.via.filter(v=>!v.neededFor ||
    v.neededFor.some(id=>id===point.id || (!confirmed.includes(id) && !visited.includes(id))));
  if (via.length===script.via.length) return route;
  const points=route.points.slice();
  points[index]={...point,script:{...script,via}};
  return {...route,points};
}

type Settings = {
  route: string; ledger: Ledger; position: Position; size: Size;
  auto: boolean; careful: boolean; dwell: number; bindings: BackBindings; bindingVersion: 2; autoReturn: boolean;
  opacity: number; online: boolean; enabled: boolean; off: boolean; buttons: boolean; binding: number;
  crop: Calibration;
  pillarsReady: boolean; pillarsReturn?: PillarsMark; chenyuItems: number[]; offerings: string[];
  inazumaDone: string[]; inazumaItems: number[]; inazumaReturns: InazumaMark[];
  inazumaTrip?: Excursion;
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
  const route=choices.find(r => r.id === saved.route) ?? choices.find(r=>r.kind==="攻略跟跑") ??
    choices.find(r=>r.kind==="一条龙") ?? choices[0];
  return {
    crop: calibration(saved.crop), autoReturn: saved.autoReturn !== false,
    route:route.id, inazumaTrip:restoreExcursion(saved.inazumaTrip,route),
    // Migrate at load only. A player may explicitly select the old four-key layout.
    bindings:normalizeBackBindings(saved.bindings ?? defaultBackBindings, saved.bindingVersion===undefined),
    bindingVersion:2,
    ledger: migrate(choices, saved.ledger, saved.progress),
    pillarsReady:saved.pillarsReady===true, pillarsReturn:validPillarsMark(saved.pillarsReturn),
    inazumaDone:savedPrerequisites(saved.inazumaDone),
    inazumaItems:savedSupplies(saved.inazumaItems), inazumaReturns:savedReturns(saved.inazumaReturns),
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
  private arrival = new Arrival();
  private nearbyStart = new NearbyStart();
  private nearMode = false;
  private pendingNear = false;
  private pendingGame = 0;
  private lastAuto?: {index:number};
  private autoPaused = false;
  private panelOpen = false;
  private lookup = new Map<string,Route>();
  private book = new Checkpoints();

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
    this.choices = plans.flatMap(p => [p.all, ...(p.variants ?? []), ...p.sections] as Route[]).concat(routes);
    for (const route of this.choices) this.lookup.set(route.id,route);
    for (const p of plans) {
      this.byRoute.set(p.id, p);
      for (const variant of p.variants ?? []) this.byRoute.set(variant.id,p);
      for (const section of p.sections) this.byRoute.set(section.id, p);
      if (p.kind!=="mixed" && p.kind!=="guided") {
        for (const r of routes) if (p.all.points.some(point => point.id === r.points[0].id)) this.byRoute.set(r.id,p);
      }
    }
  }

  // A fresh start or a guide-only save needs no distance planning. Never
  // validate a legacy save or discard a foreign cursor against this subset.
  private loadActive(saved:Saved) {
    const useHome=this.homePlans && this.makePlans && !saved.progress &&
      (saved.route===undefined || typeof saved.route==="string" && saved.route.startsWith("guide:"));
    this.limited=!!useHome;
    if (this.makePlans) this.installPlans(useHome ? this.homePlans!() : this.makePlans());
    const settings=restore(saved,this.choices);
    const log=saved.ledger;
    if (this.limited && ((saved.route && settings.route!==saved.route) ||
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
      paintPanel(canvas,this.route,this.progress,this.terrain.pictures,this.nav,this.cues);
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
  get regional() { return "anchor" in this.route.points[0] ? this.route as PlannedRoute : null; }
  get walks() { return routes.filter(r => this.byRoute.get(r.id) === this.plan); }
  get guided() { return this.plan?.kind==="guided"; }
  get checkpoint() { return this.book.current(this.route,this.progress); }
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
  leavePillars(forOculi:boolean) {
    if (!this.ready || this.disposed || this.settings.off || !this.needsStones) return;
    const pillarsReturn={route:this.route.id,id:this.route.points[this.progress.index].id};
    if (forOculi) {
      if (!this.lookup.has(GEO)) return;
      this.configure({route:GEO,pillarsReturn});
      if (this.finished && this.progress.visited.length) this.move("review");
    } else {
      const next=this.afterPillars;
      if (next<0) return;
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
  get inazumaStop() {
    const point=this.regional?.points[this.progress.index];
    return point && isInazumaField(point) ? point : undefined;
  }
  get nextInazumaSection() {
    const point=this.inazumaStop;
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
  // A diversion is always explicit, within this map, and only to an
  // outstanding prerequisite for the current stop. Do not consume a pending
  // observation or change a confirmed item merely to show its location.
  inazumaSource(id:number,includePending=false) {
    const point=this.inazumaStop,plan=this.plan;
    if (!point || !plan || this.progress.reviewing || this.finished) return;
    const {confirmed,visited}=this.settings.ledger;
    if (visited.includes(point.id) || confirmed.includes(point.id) || confirmed.includes(id)) return;
    const seal=sealGroups.find(g=>g.reward===point.id);
    const isSeal=seal && (seal.day.includes(id) || seal.night.includes(id));
    if (!isSeal && !supplies.some(g=>g.uses.includes(point.id) && g.items.some(([key])=>key===id))) return;
    const route=plan.variants?.find(r=>r.id===plan.id+(isSeal ? ":seals" : ":complete"));
    if (!route) return;
    const meeting=id===19409 ? kitoMeetings.findIndex(n=>!confirmed.includes(n)) : -1;
    const target=meeting>=0 ? kitoMeetings[meeting] : id;
    const pending=visited.includes(target);
    if (pending && !includePending) return;
    const index=route.points.findIndex(p=>p.id===target);
    return index>=0 ? {route,index,target,pending,meeting} : undefined;
  }
  leaveInazuma(source?:number,retryId?:number) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    const point=this.inazumaStop;
    const dest=source===undefined ? this.nextInazumaSection : this.inazumaSource(source,retryId!==undefined);
    if (!point || !dest) return;
    // An explicit retry button names precisely one pending marker. Ignore
    // clicks that no longer match the current gate or the note shown.
    if (retryId!==undefined && (!("route" in dest) || !dest.pending || retryId!==dest.target)) return;
    const mark={route:this.route.id,id:point.id};
    const rest=this.settings.inazumaReturns.filter(m=>m.id!==mark.id);
    this.settings={...this.settings,inazumaReturns:savedReturns([mark,...rest])};
    if ("route" in dest) this.jumpToRoute(dest.route,dest.index,dest.pending ? "retry" : "excursion");
    else this.move(dest.index);
  }
  get inazumaDestinations() {
    const plan=this.plan;
    if (!plan || !this.inazumaStop || this.progress.reviewing || !this.settings.inazumaReturns.length) return [];
    const {confirmed,visited}=this.settings.ledger;
    const seen=new Set([...confirmed,...visited]);
    return this.settings.inazumaReturns.flatMap(mark=>{
      const route=plan.variants?.find(r=>r.id===mark.route);
      if (!route) return [];
      const index=route.points.findIndex(p=>p.id===mark.id);
      const point=route.points[index];
      if (!point || !isInazumaField(point) || seen.has(point.id) ||
          (route.id===this.route.id && index===this.progress.index)) return [];
      return [{mark,route,index,point}];
    });
  }
  returnToInazuma(mark:InazumaMark) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    const dest=this.inazumaDestinations.find(d=>d.mark.route===mark.route && d.mark.id===mark.id);
    if (!dest) return;
    this.settings={...this.settings,inazumaReturns:this.settings.inazumaReturns.filter(m=>m!==dest.mark)};
    this.jumpToRoute(dest.route,dest.index,"return");
  }
  private bookmarkRoute(mark:Checkpoint) {
    const route=this.lookup.get(mark.route);
    if (!route || this.byRoute.get(mark.route)?.kind!=="guided") return route;
    const index=route.points.findIndex(p=>p.id===mark.id);
    if (index<0) return route;
    const {confirmed,visited}=this.settings.ledger;
    const base=localApproach(route as PlannedRoute,index,confirmed,visited);
    const point=base.points[index];
    const field=isInazumaField(point);
    if (!mark.viaFrom && (!field || matchesApproach(point,mark))) return base;
    const checked=new Set([...confirmed,...visited]);
    // Returning to an earlier bookmark can revisit a now-confirmed reward.
    checked.delete(mark.id);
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
      if (!pending.has(mark.id)) return true;
      const key=mark.route+"/"+mark.id;
      if (shown.has(key)) return false;
      shown.add(key);
      return true;
    }).map(({mark,point})=>{
      const via=point.script?.via?.[mark.via];
      const title=point.chapter?.name ?? point.area;
      const number=point.script ? (pending.has(mark.id) ? point.script : nextReward(point.script,mark.via)).no : point.name;
      const action=pending.has(mark.id) ? "待核" : via?.t!=null ? "开箱" : via?.name ?? "目标";
      const variant=this.byRoute.get(mark.route)?.variants?.find(v=>v.id===mark.route);
      return {mark,label:(variant ? variant.area+" · " : "")+title+" · "+number+" · "+action};
    });
  }
  restoreBookmark(mark:Checkpoint) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    if (!this.lookup.has(mark.route)) this.expandPlans();
    const route=this.bookmarkRoute(mark);
    if (!route) return;
    const index=this.book.restore(route,mark,Date.now());
    if (index!==null) this.jumpToRoute(route,index);
  }
  private jumpToRoute(route:Route,index:number,trip?:"excursion"|"retry"|"return") {
    // Set route + cursor together. A transient focus on the default target
    // would replace the restored via before the second render.
    const restart=this.route.id!==route.id ? this.switchTrackingRoute(route) : undefined;
    if ((trip==="excursion" || trip==="retry") && route.id!==this.route.id) {
      const cursor=this.settings.ledger.cursor[route.id];
      const latest=this.book.data.latest.find(mark=>mark.route===route.id);
      this.settings={...this.settings,inazumaTrip:{route:route.id,cursor,latest}};
    }
    // On a return the player is at the prerequisite, not inside the cave
    // where they last stopped. Explicit history bookmarks keep their stage.
    if (trip) this.book.restartPoint(route,route.points[index].id);
    this.settings={...this.settings,route:route.id};
    this.progress=resume(route,this.settings.ledger);
    if (trip==="retry") {
      this.progress.index=index;
      this.move("retry");
    } else this.move(index);
    if (restart && this.canTrack) this.setTracking(true,restart.nearby,restart.paused);
  }
  shiftAction(delta:1|-1) {
    if (!this.ready || this.disposed || this.switching || this.settings.off || !this.guided || this.progress.reviewing || this.needsStones) return;
    if (!this.book.shift(this.route,this.progress,delta,Date.now()).advanced) return;
    this.keys.clear();
    this.lastAuto=undefined;
    this.progress.countdown=undefined;
    this.arrival.reset();
    this.planAhead();
    this.save();
    this.redraw();
  }
  confirmComplete() {
    if (!this.ready || this.disposed || this.settings.off) return;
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

  private planAhead(unfinished?: Via) {
    const step=this.progress;
    this.approach=undefined;
    const base=this.regional;
    if (base && this.guided && !step.reviewing && !step.visited.includes(base.points[step.index].id)) {
      const point=base.points[step.index];
      const last=this.book.data.latest.find(c=>c.route===base.id && c.id===point.id);
      // Distinguish a new jump past checked markers from a normal arrival.
      // On reload the previous index is gone, so use the saved map ID.
      if (last && (last.viaFrom || isInazumaField(point))) this.approach=this.bookmarkRoute(last) as PlannedRoute;
      else if (!last && step.index>0 && (unfinished || step.from!==step.index-1)) {
        const checked=new Set([...step.collected,...step.visited]);
        let first=step.index, viaStart=0;
        // A fresh jump (including a smart switch into the middle of a cave)
        // needs its entrance even when earlier markers are still open.
        const entering=step.from<0 && isInazumaField(point);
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
    const stage=this.guided ? this.book.focus(route,step,Date.now()) : undefined;
    const via=this.regional?.points[step.index].script?.via;
    this.tracker?.focus(stage?.via ?? target,via?.[(stage?.index ?? 0)-1] ?? route.points[step.from] ?? anchor,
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
    const walk=this.lookup.get(route);
    if (!walk) return;
    const {ledger,checkpoints}=endExcursion(this.settings,this.book.data);
    const target=mode==="added" ? walk.points[resume(walk,ledger).index] :
      mode==="fill" ? plan.first : plan.next;
    if (!target || (mode==="added" && !plan.addedOpen)) return;
    const cursor={...ledger.cursor,[complete]:plan.next.id,[route]:target.id};
    const stage=checkpoints.latest.find(c=>c.route===source && c.id===target.id);
    // Checkpoints.current also checks the new action signature. Never carry
    // an approach inherited from a different sequence of skipped stops.
    const carry=stage && !stage.viaFrom && !checkpoints.latest.some(c=>c.route===route && c.id===target.id);
    const state={...this.settings,route,inazumaTrip:undefined,ledger:{...ledger,cursor},
      checkpoints:carry ? {...checkpoints,latest:[{...stage,route},...checkpoints.latest]} : checkpoints};
    return {version:1, source, active:true, anchor:plan.anchor, state};
  }

  // Choose the starting point once. Existing copies can only be resumed.
  // The original file is read again on return and never saved by this action.
  async switchSave(mode?:SwitchMode,source=this.copySource) {
    if (!this.ready || this.disposed || this.switching || this.settings.off ||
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
        this.createCopy(mode!,source);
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
    this.approach=undefined;
    if (!validProgress(saved)) throw Error("进度记录格式异常");
    this.book = new Checkpoints(saved.checkpoints);
    // Filter only a modern, already migrated save. A missing/renamed
    // route and older saves must take the full migration path.
    const ledger=saved.ledger;
    const only=this.makePlans && saved.off===true && typeof saved.route==="string" &&
      ledger?.confirmed && ledger.visited && ledger.cursor ? saved.route : undefined;
    if (only && this.makePlans) this.installPlans(this.makePlans(only));
    if (only && this.lookup.has(only)) {
      // The resume card may read a single route, but its saved ledger is
      // shared by all countries. Validate it on wake before saving.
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
    clearInterval(this.tick);
    this.tick=undefined;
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
    this.book.pause();
    this.lastAuto=undefined;
    this.keys.clear();
    this.nearbyStart.reset();
    this.arrival.reset();
    this.progress.countdown=undefined;
  }

  private switchTrackingRoute(route:Route) {
    if (this.settings.inazumaTrip) {
      const {ledger,checkpoints}=endExcursion(this.settings,this.book.data);
      this.settings={...this.settings,ledger,inazumaTrip:undefined};
      this.book=new Checkpoints(checkpoints);
    }
    this.resetLeg();
    if ((this.route.mapId ?? 2)!==(route.mapId ?? 2)) {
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
    if (!this.ready || this.disposed || this.settings.off || !this.recognized || currentGame().id !== this.game.id || this.tracking) return;
    this.pendingGame = this.game.id;
    this.pendingNear=nearby;
    this.configure({ enabled:true });
    if (this.canTrack) this.setTracking(true,nearby);
  }

  setTracking(enable: boolean, nearby = false, paused = false) {
    if (!this.ready || this.disposed || this.settings.off) return;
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
        const canGuide = !this.finished && !step.reviewing && !this.calibrationCanvas &&
          !this.switching && !this.autoPaused && !this.panelOpen && !pressing && !this.needsStones;
        // Map 9's markers all carry layer 0, including stacked chambers.
        const canAdvance = canGuide && this.settings.auto && this.route.mapId!==9 &&
          !("layer" in target && target.layer) &&
          !step.collected.includes(target.id) && !step.visited.includes(target.id);
        const nearby=this.nearMode ? this.nearbyStart.sample(this.route,step,canGuide ? nav.fix : null,now) : null;
        const stage=this.guided ? this.book.sample(this.route,step,canGuide ? this.position : null,now,this.settings.auto,this.settings.careful,this.settings.dwell===1) : undefined;
        if (stage?.advanced) {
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
    void tracker.start(this.route, this.progress.index, this.plan?.anchors);
    this.planAhead();
  }

  private get cues() {
    const note=this.settings.ledger.reasons?.[this.route.points[this.progress.index].id];
    const recent=this.recentIndex;
    const recentKey=recent>=0 && this.settings.buttons && this.inputAvailable
      ? (BACK_BUTTONS.find(b=>this.settings.bindings[b.id]==="confirm") ??
         BACK_BUTTONS.find(b=>this.settings.bindings[b.id]==="confirmRecent"))?.id
      : undefined;
    return { reviewNote:note && reviewNotes[note], stage:this.guided ? this.checkpoint : undefined, careful:this.settings.careful, auto:this.settings.auto,
      paused:this.autoPaused, nearby:this.nearMode, recent, recentKey, needsStones:this.needsStones,
      unsaved:Boolean(this.saveError),
      cameraStatus:this.cameraStatus, anchors:this.plan?.anchors,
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
      if (this.panelCanvas) paintPanel(this.panelCanvas,this.route,this.progress,this.terrain.pictures,this.nav,this.cues);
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
    const image=paint(this.route,this.progress,this.terrain?.pictures ?? [],this.nav,this.cues);
    if(image!==this.preview || !this.showing) this.publish(image);
    else this.notify();
  }

  correctLast(undo:boolean) {
    const result=correctVisit(this.route,this.progress,this.settings.ledger,this.recentIndex,undo);
    if (!result) return;
    this.lastAuto=undefined;
    this.progress=result.progress;
    if (undo) {
      this.nearbyStart.pin();
      this.arrival.hold(this.nav?.fix);
    }
    this.planAhead();
    this.configure({ledger:result.ledger});
  }

  setReviewNote(id:number,note:ReviewNote) {
    const ledger=this.settings.ledger;
    if (!this.ready || this.disposed || this.settings.off || this.route.points[this.progress.index].id!==id ||
        !ledger.visited.includes(id) || !isReviewNote(note)) return;
    this.configure({ledger:{...ledger,reasons:{...ledger.reasons,[id]:note}}});
  }

  move(action: Change | number, automatic = false) {
    if (!this.ready || this.disposed || this.switching || this.settings.off) return;
    this.keys.clear();
    const route = this.route;
    const previous=this.progress.index;
    const unfinished=this.guided && (action==="visit" || action==="next") ? this.checkpoint.via : null;
    if (this.needsStones && (action==="collect" || action==="visit")) return;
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
    const note=action==="visit" && !automatic ? inazumaReview(point) ?? skipNote(route.points[previous].id,point) : undefined;
    const {ledger,progress} = update(route,this.progress,this.settings.ledger,action,this.nearMode,note);
    if (this.settings.inazumaReturns.length && (action==="reset" || action==="visit" || action==="collect")) {
      const touched=action==="reset" ? new Set(route.points.map(p=>p.id)) : new Set([route.points[previous].id]);
      this.settings={...this.settings,inazumaReturns:this.settings.inazumaReturns.filter(m=>!touched.has(m.id))};
    }
    this.lastAuto=action==="visit" && automatic ? {index:previous} : undefined;
    if (action==="collect" || (action==="visit" && !automatic) || action==="retry") this.arrival.hold(this.nav?.fix);
    else if (action !== "visit") this.arrival.reset();
    if (!automatic && action!=="visit" && action!=="collect") this.nearbyStart.pin();
    else this.nearbyStart.nextLeg();
    this.progress = progress;
    this.planAhead(unfinished ?? undefined);
    this.configure({ ledger });
  }

  private updateGame(force: boolean) {
    if (this.disposed || this.settings.off) return;
    const old = this.game;
    this.game = currentGame();
    if (old.id !== this.game.id) this.keys.reset();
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
        const args=[this.route,this.progress,this.terrain!.pictures,this.nav,this.cues] as const;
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
        if(this.panelCanvas) paintPanel(this.panelCanvas,this.route,this.progress,pictures,this.nav,this.cues);
        this.notify();
        this.publish();
      } else if(this.active && this.tracking && !this.panelOpen && this.nav?.chart) this.publish();
      else this.publish(paint(this.route,this.progress,pictures,this.nav,this.cues));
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
    if (this.disposed || this.settings.off) return;
    ++this.revision;
    const route=this.route, progress=this.progress;
    const script=this.regional?.points[progress.index].script;
    const stage=this.checkpoint.index;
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
