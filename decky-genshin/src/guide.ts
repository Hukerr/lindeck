import { callable } from "@decky/api";
import { Router } from "@decky/ui";
import { isGenshin, routes, type Progress, type Route } from "./routes";
import { Arrival, NearbyStart, correctVisit, migrate, nearestOpen, reliable, resume, upcoming, update, type Change, type Ledger, type Step } from "./journey";
import type { Plan, PlannedRoute } from "./planner";
import { approachAfterSkip, nextReward } from "./courses";
import { mapImages, paint, setMapOnline, transparentFrame, type NavigationFrame } from "./hud";
import { Tracking } from "./tracking";
import { calibration, type Calibration } from "./vision";
import { BackKeys, type BackPair } from "./backkeys";
import { Checkpoints, type Checkpoint, type CheckpointData, type Via } from "./checkpoints";

type Position = "left" | "center" | "right";
type Size = "small" | "large";
type Settings = {
  route: string; ledger: Ledger; position: Position; size: Size;
  auto: boolean; careful: boolean; dwell: number; pair: BackPair;
  opacity: number; online: boolean; enabled: boolean; buttons: boolean; binding: number;
  crop: Calibration;
  checkpoints?: CheckpointData;
};
type Reply = { ok: boolean; error?: string };
type Saved = Partial<Settings> & {progress?: Record<string,Progress>};
const read = callable<[], Saved>("get_progress");
const write = callable<[Settings], void>("save_progress");
const hide = callable<[], void>("hide_overlay");
const heartbeat = callable<[], boolean>("heartbeat");
const terrainDelays = [3000,9000,24000];
const show = callable<[string, Position, Size, number], Reply>("show_overlay");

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
  return {
    crop: calibration(saved.crop),
    route: choices.find(r => r.id === saved.route)?.id ?? choices.find(r=>r.kind==="攻略跟跑")?.id ??
      choices.find(r=>r.kind==="一条龙")?.id ?? choices[0].id,
    pair:saved.pair==="upper" ? "upper" : "lower",
    ledger: migrate(choices, saved.ledger, saved.progress),
    auto: saved.auto !== false, careful:saved.careful!==false, dwell: [3,5,9].includes(saved.dwell!) ? saved.dwell! : 5,
    position: saved.position === "left" || saved.position === "center" ? saved.position : "right",
    size: saved.size === "large" ? "large" : "small",
    opacity: [0.65, 0.82, 1].includes(Number(saved.opacity)) ? Number(saved.opacity) : 1,
    online: saved.online !== false, enabled: saved.enabled === true, buttons: saved.buttons === true,
    binding: Number.isSafeInteger(saved.binding) && saved.binding! > 0 ? saved.binding! : 0,
  };
}

function currentGame() {
  try {
    const app = Router.MainRunningApp;
    return { name: app?.display_name ?? "", id: app?.appid ?? 0 };
  } catch {
    return { name: "", id: 0 };
  }
}

// The plugin, not the quick-access panel, owns the session. Closing QAM must
// not tear down a guide while a game is running.
export class Guide {
  settings: Settings;
  progress: Step;
  readonly plans: Plan[];
  private choices: Route[];
  private byRoute = new Map<string,Plan>();
  private arrival = new Arrival();
  private nearbyStart = new NearbyStart();
  private nearMode = false;
  private pendingNear = false;
  private pendingGame = 0;
  private lastAuto?: {index:number; until:number};
  private autoPaused = false;
  private panelOpen = false;
  private lookup = new Map<string,Route>();
  private book = new Checkpoints();

  constructor(plans: Plan[] = []) {
    this.plans = plans;
    this.choices = plans.flatMap(p => [p.all, ...p.sections] as Route[]).concat(routes);
    for (const route of this.choices) this.lookup.set(route.id,route);
    for (const p of plans) {
      this.byRoute.set(p.id, p);
      for (const section of p.sections) this.byRoute.set(section.id, p);
      if (p.kind!=="mixed" && p.kind!=="guided") {
        for (const r of routes) if (p.all.points.some(point => point.id === r.points[0].id)) this.byRoute.set(r.id,p);
      }
    }
    this.settings = restore({},this.choices);
    this.progress = resume(this.route,this.settings.ledger);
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
  inputAvailable = false;
  get keysVerified() { return this.keys.verified; }
  // Capture consent and images are session-only. Stable route bookmarks
  // can contain a local map position, never a frame or a heading.
  private tracker?: Tracking;
  private nav?: NavigationFrame;
  private trackingGame = 0;
  private cameraStatus = "";
  calibrationCanvas: HTMLCanvasElement | null = null;
  get tracking() { return !!this.tracker; }
  get nearby() { return this.nearMode; }
  get paused() { return this.autoPaused; }
  get located() { return reliable(this.nav?.fix); }
  get position() { return this.located ? this.nav!.fix : null; }
  get heading() { return this.located ? this.nav!.heading : null; }
  get recentIndex() {
    const now=Date.now();
    return this.lastAuto && now<=this.lastAuto.until && now>=this.lastAuto.until-8000 &&
      !this.progress.countdown ? this.lastAuto.index : -1;
  }
  get trackingStatus() { return this.nav?.status ?? this.cameraStatus; }
  get canTrack() { return this.active && this.showing && this.recognized; }
  private active = false;
  private disposed = false;
  private reading = false;
  private revision = 0;
  private reconnecting = false;
  private queued = Promise.resolve();
  private saving = Promise.resolve();
  private tick?: ReturnType<typeof setInterval>;
  private input?: { unregister(): void };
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
  private bookmarkRoute(mark:Checkpoint) {
    const route=this.lookup.get(mark.route);
    if (!route || !mark.viaFrom || this.byRoute.get(mark.route)?.kind!=="guided") return route;
    const index=route.points.findIndex(p=>p.id===mark.id);
    const first=route.points.findIndex(p=>p.id===mark.viaFrom);
    if (index<0 || first<0) return route;
    const {confirmed,visited}=this.settings.ledger;
    const checked=new Set([...confirmed,...visited]);
    // Returning to an earlier bookmark can revisit a now-confirmed reward.
    checked.delete(mark.id);
    return approachAfterSkip(route as PlannedRoute,index,first,checked,mark.viaStart);
  }

  get bookmarks() {
    return this.book.alignedHistory(mark=>{
      const route=this.bookmarkRoute(mark) as PlannedRoute | undefined;
      return route?.points.find(p=>p.id===mark.id);
    }).map(({mark,point})=>{
      const via=point.script?.via?.[mark.via];
      const title=point.chapter?.name ?? point.area;
      const number=point.script ? nextReward(point.script,mark.via).no : point.name;
      const action=via?.t!=null ? "开箱" : via?.name ?? "目标";
      return {mark,label:title+" · "+number+" · "+action};
    });
  }
  restoreBookmark(mark:Checkpoint) {
    if (!this.ready || this.disposed) return;
    const route=this.bookmarkRoute(mark);
    if (!route) return;
    const index=this.book.restore(route,mark,Date.now());
    if (index===null) return;
    // Set route + cursor together. A transient focus on the default target
    // would replace the restored via before the second render.
    if (this.route.id!==route.id) {
      this.stopTracking();
      this.settings={...this.settings,route:route.id};
    }
    this.progress=resume(route,this.settings.ledger);
    this.move(index);
  }
  shiftAction(delta:1|-1) {
    if (!this.ready || this.disposed || !this.guided || this.progress.reviewing) return;
    if (!this.book.shift(this.route,this.progress,delta,Date.now()).advanced) return;
    this.keys.clear();
    this.lastAuto=undefined;
    this.progress.countdown=undefined;
    this.arrival.reset();
    this.planAhead();
    this.save();
    this.redraw();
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
    if (base && this.guided && !step.reviewing) {
      const point=base.points[step.index];
      const last=this.book.data.latest.find(c=>c.route===base.id && c.id===point.id);
      // Distinguish a new jump past checked markers from a normal arrival.
      // On reload the previous index is gone, so use the saved map ID.
      if (last?.viaFrom) this.approach=this.bookmarkRoute(last) as PlannedRoute;
      else if (!last && step.index>0 && (unfinished || step.from!==step.index-1)) {
        const checked=new Set([...step.collected,...step.visited]);
        let first=step.index, viaStart=0;
        while (first>0 && first-1!==step.from && base.points[first-1].sectionId===point.sectionId &&
               checked.has(base.points[first-1].id)) first--;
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

  async start() {
    if (this.ready || this.disposed || this.reading) return;
    this.reading=true;
    try {
      const saved = await read();
      if (this.disposed) return;
      if (!validProgress(saved)) throw Error("进度记录格式异常");
      this.book = new Checkpoints(saved.checkpoints);
      this.settings = restore(saved,this.choices);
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
      this.saveError = "";
      await setMapOnline(this.settings.online);
    } catch {
      this.saveError = "读取进度失败，原有记录未改动。";
      this.notify();
      return;
    } finally {
      this.reading=false;
    }
    if (this.disposed || this.ready) return;
    this.ready = true;
    this.updateGame(true);
    this.tick = setInterval(() => this.updateGame(false), 1500);
  }

  subscribe(listener: () => void) {
    this.listeners.add(listener);
    if (this.ready && !this.preview) this.redraw();
    listener();
    return () => { this.listeners.delete(listener); };
  }

  private notify() { for (const listener of this.listeners) listener(); }

  configure(change: Partial<Settings>) {
    if (!this.ready || this.disposed || (change.route && !this.lookup.has(change.route))) return;
    const changed = !!change.route && change.route !== this.settings.route;
    const switchRoute = changed && this.tracking && currentGame().id===this.trackingGame;
    const wasNearby = this.nearMode;
    const wasPaused = this.autoPaused;
    const mapChange = change.online!==undefined && change.online!==this.settings.online;
    if (change.pair!==undefined && change.pair!==this.settings.pair) this.keys.reset();
    if (changed || change.enabled === false || mapChange ||
        change.binding !== undefined) this.stopTracking();
    this.settings = { ...this.settings, ...change };
    if (mapChange) {
      this.terrain=undefined;
      void setMapOnline(this.settings.online);
    }
    if (changed) {
      this.progress = resume(this.route, this.settings.ledger);
      this.planAhead();
    }
    if (change.auto !== undefined) this.autoPaused=false;
    if (change.crop || change.auto !== undefined || change.careful!==undefined || change.dwell !== undefined) {
      this.book.pause();
      this.arrival.reset();
      this.progress.countdown = undefined;
    }
    if (change.crop) {
      this.nav = undefined;
      this.cameraStatus = this.tracking ? "正在校准" : "";
      this.tracker?.recalibrate(change.crop);
    }
    this.save();
    this.updateGame(true);
    if (switchRoute && this.canTrack) this.setTracking(true,wasNearby,wasPaused);
  }

  private save() {
    const snapshot = {...this.settings,checkpoints:this.book.data};
    this.saving = this.saving.then(() => write(snapshot)).then(
      () => this.writeStatus(""),
      () => this.writeStatus("本次进度未写入，请检查插件设置目录。"),
    );
  }

  private writeStatus(error: string) {
    if (this.disposed || this.saveError===error) return;
    this.saveError=error;
    // Updating the panel alone leaves the in-game HUD showing the old state.
    if (this.active || this.listeners.size) this.redraw();
    else this.notify();
  }

  retrySave() {
    if (this.ready && !this.disposed && this.saveError) this.save();
  }

  private stopTracking(reason = "") {
    this.book.pause();
    this.pendingGame = 0;
    this.pendingNear = this.nearMode = this.autoPaused = false;
    this.lastAuto=undefined;
    this.keys.clear();
    this.nearbyStart.reset();
    this.arrival.reset();
    this.progress.countdown = undefined;
    this.tracker?.close();
    this.tracker = undefined;
    this.nav = undefined;
    this.trackingGame = 0;
    this.cameraStatus = reason;
    this.calibrationCanvas?.getContext("2d")?.clearRect(0,0,160,160);
  }

  // Only an explicit panel action can start visual guidance, even on a previously bound game.
  begin(nearby = false) {
    if (!this.ready || !this.recognized || currentGame().id !== this.game.id || this.tracking) return;
    this.pendingGame = this.game.id;
    this.pendingNear=nearby;
    this.configure({ enabled:true });
    if (this.canTrack) this.setTracking(true,nearby);
  }

  setTracking(enable: boolean, nearby = false, paused = false) {
    this.stopTracking();
    this.nearMode = enable && nearby && !this.guided && this.canTrack;
    this.planAhead();
    if (!enable || !this.canTrack || currentGame().id !== this.game.id) {
      this.redraw();
      return;
    }
    this.autoPaused = paused && (this.guided || this.settings.auto);
    this.trackingGame = this.game.id;
    this.cameraStatus = "正在准备本路线地图…";
    const tracker: Tracking = new Tracking(this.settings.crop,
      () => this.canTrack && this.tracker === tracker && !this.disposed &&
        currentGame().id === this.trackingGame,
      async (nav, pixels) => {
        if (this.tracker !== tracker || currentGame().id !== this.trackingGame) return;
        this.nav = nav.fix && !reliable(nav.fix)
          ? { ...nav, fix:null, heading:null, status:"正在复核位置" }
          : nav;
        if (this.calibrationCanvas && pixels) {
          const ctx = this.calibrationCanvas.getContext("2d");
          const image = ctx?.createImageData(160,160);
          if (image && ctx) {
            image.data.set(pixels);
            ctx.putImageData(image, 0, 0);
          }
        }
        const step = this.progress;
        const target = this.route.points[step.index];
        const now=Date.now();
        const pressing=this.keys.pressing(now);
        const canGuide = !this.finished && !step.reviewing && !this.calibrationCanvas &&
          !this.autoPaused && !this.panelOpen && !pressing;
        const canAdvance = canGuide && this.settings.auto &&
          !step.collected.includes(target.id) && !step.visited.includes(target.id);
        const nearby=this.nearMode ? this.nearbyStart.sample(this.route,step,canGuide ? nav.fix : null,now) : null;
        const stage=this.guided ? this.book.sample(this.route,step,canGuide ? this.position : null,now,this.settings.auto,this.settings.careful) : undefined;
        if (stage?.advanced) {
          this.arrival.reset();
          this.planAhead();
        }
        if (stage?.changed) this.save();
        const waiting=stage?.via || stage?.frozen || stage?.advanced ||
          (this.settings.careful && this.regional?.points[step.index].script?.manual);
        step.countdown = this.arrival.sample(target, canAdvance && !waiting ? this.position : null, now, this.settings.dwell);
        if (nearby!==null) this.move(nearby,true);
        else if (step.countdown === 0) this.move("visit",true);
        else if (stage?.advanced) this.redraw();
        else this.previewFrame();
        await this.queued;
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
      }, this.settings.online);
    this.tracker = tracker;
    this.redraw();
    void tracker.start(this.route, this.progress.index, this.plan?.anchors);
    this.planAhead();
  }

  private get cues() {
    return { stage:this.guided ? this.checkpoint : undefined, careful:this.settings.careful, auto:this.settings.auto,
      paused:this.autoPaused, nearby:this.nearMode, recent:this.recentIndex,
      buttons:this.settings.buttons && this.keys.verified, unsaved:Boolean(this.saveError),
      cameraStatus:this.cameraStatus, anchors:this.plan?.anchors,
      loading:this.terrain?.loading,offline:!this.settings.online,retrying:this.terrain?.retryAt!==undefined };
  }

  private previewFrame() {
    if (!this.nav) return;
    const image = paint(this.route,this.progress,this.terrain?.pictures ?? [],this.nav,this.cues);
    if (image !== this.preview || !this.showing) this.publish(image, this.revision);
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

  move(action: Change | number, automatic = false) {
    if (!this.ready || this.disposed) return;
    this.keys.clear();
    const route = this.route;
    const previous=this.progress.index;
    const unfinished=this.guided && (action==="visit" || action==="next") ? this.checkpoint.via : null;
    if (action==="reset") this.book.clear(route);
    const {ledger,progress} = update(route,this.progress,this.settings.ledger,action,this.nearMode);
    this.lastAuto=action==="visit" && automatic ? {index:previous,until:Date.now()+8000} : undefined;
    if (action==="collect" || (action==="visit" && !automatic) || action==="retry") this.arrival.hold(this.nav?.fix);
    else if (action !== "visit") this.arrival.reset();
    if (!automatic && action!=="visit" && action!=="collect") this.nearbyStart.pin();
    else this.nearbyStart.nextLeg();
    this.progress = progress;
    this.planAhead(unfinished ?? undefined);
    this.configure({ ledger });
  }

  private updateGame(force: boolean) {
    if (this.disposed) return;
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

  private updateInput() {
    if (!this.active || !this.settings.buttons) {
      this.input?.unregister();
      this.input = undefined;
      this.keys.reset();
    } else if (!this.input) {
      // Steam's public controller UI messages, LBACK and RBACK. No simulated
      // input and no changes to the game's Steam Input configuration.
      try {
        this.input = window.SteamClient.Input.RegisterForControllerInputMessages((controller, key, pressed) => {
          if (!this.active || !this.showing || this.disposed || this.panelOpen || !this.settings.buttons ||
              currentGame().id !== this.game.id) {
            this.keys.clear();
            return;
          }
          const id=this.route.points[this.progress.index].id;
          const action=this.keys.event(controller,key,pressed,{
            pair:this.settings.pair, game:this.game.id, id, recent:this.recentIndex, now:Date.now(),
          });
          switch (action) {
            case "pause": this.togglePause(); break;
            case "visit":
              if (!this.progress.reviewing && !this.progress.collected.includes(id)) this.move("visit");
              break;
            case "undoRecent": this.correctLast(true); break;
            case "confirmRecent": this.correctLast(false); break;
            case "previous":
              if (this.checkpoint.index>0) this.shiftAction(-1);
              else this.move(action);
              break;
            case "collect":
              if (this.checkpoint.via) this.shiftAction(1);
              else this.move(action);
              break;
          }
        });
      } catch { this.input = undefined; }
    }
    this.inputAvailable = !!this.input;
  }

  private publish(image: string, revision: number) {
    this.preview = image;
    this.notify();
    if (!this.active) return;
    // Serialize frames so a late tile response cannot resurrect an old step.
    this.queued = this.queued.then(async () => {
      if (this.disposed || this.revision !== revision || !this.active) return;
      const s = this.settings;
      const position = this.tracking && s.position === "left" ? "right" : s.position;
      const frame = this.panelOpen ? transparentFrame() : image;
      const result = await show(frame.slice(frame.indexOf(",") + 1), position, s.size, s.opacity);
      if (this.disposed || this.revision !== revision) return;
      this.showing = result.ok;
      if (!result.ok) this.stopTracking();
      this.lastBeat = Date.now();
      this.error = result.ok ? "" : (result.error || "无法开启游戏浮窗");
      if (this.pendingGame && this.canTrack && this.pendingGame === currentGame().id)
        this.setTracking(true,this.pendingNear);
      this.notify();
    }).catch(() => {
      if (this.revision !== revision) return;
      this.error = "无法连接叠加层，请确认 Decky 服务正在运行。";
      this.stopTracking();
      this.showing = false;
      this.notify();
    });
  }

  private renderStep() {
    const {pictures,loading}=this.terrain!;
    this.mapStatus=loading ? "正在加载地形" : pictures.length
      ? (this.settings.online ? "米游社地形" : "离线地形")
      : this.settings.online ? "地形加载失败" : "该区域未缓存";
    try {
      this.publish(paint(this.route,this.progress,pictures,this.nav,this.cues),this.revision);
    } catch {
      this.preview = "";
      this.error = "地图绘制失败，请使用下方文字指引。";
      if (this.active) this.queued = this.queued.then(() => hide()).catch(() => {});
      this.showing = false;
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
    if (this.disposed) return;
    ++this.revision;
    const route=this.route, progress=this.progress;
    const script=this.regional?.points[progress.index].script;
    const stage=progress.reviewing ? script?.via?.length : this.checkpoint.index;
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
    this.terrain=undefined;
    this.active = false;
    ++this.revision;
    clearInterval(this.tick);
    this.input?.unregister();
    this.listeners.clear();
    void this.queued.then(() => hide()).catch(() => {});
  }
}
