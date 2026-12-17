import { callable } from "@decky/api";
import { Router } from "@decky/ui";
import { isGenshin, routes, type Progress, type Route } from "./routes";
import { Arrival, migrate, nearestOpen, resume, update, type Change, type Ledger, type Step } from "./journey";
import type { Plan, PlannedRoute } from "./planner";
import { mapImages, paint, type NavigationFrame } from "./hud";
import { Tracking } from "./tracking";
import { calibration, type Calibration } from "./vision";

type Position = "left" | "center" | "right";
type Size = "small" | "large";
type Settings = {
  route: string; ledger: Ledger; position: Position; size: Size;
  auto: boolean; dwell: number;
  opacity: number; online: boolean; enabled: boolean; buttons: boolean; binding: number;
  crop: Calibration;
};
type Reply = { ok: boolean; error?: string };
type Saved = Partial<Settings> & {progress?: Record<string,Progress>};
const read = callable<[], Saved>("get_progress");
const write = callable<[Settings], void>("save_progress");
const hide = callable<[], void>("hide_overlay");
const heartbeat = callable<[], boolean>("heartbeat");
const show = callable<[string, Position, Size, number], Reply>("show_overlay");

function restore(saved: Saved, choices: Route[]): Settings {
  return {
    crop: calibration(saved.crop),
    route: choices.find(r => r.id === saved.route)?.id ?? choices[0].id,
    ledger: migrate(choices, saved.ledger, saved.progress),
    auto: saved.auto !== false, dwell: [3,5,9].includes(saved.dwell!) ? saved.dwell! : 5,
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
  private pendingGame = 0;

  constructor(plans: Plan[] = []) {
    this.plans = plans;
    this.choices = plans.flatMap(p => [p.all, ...p.sections] as Route[]).concat(routes);
    for (const p of plans) {
      this.byRoute.set(p.id, p);
      for (const section of p.sections) this.byRoute.set(section.id, p);
      for (const r of routes) if (p.all.points.some(point => point.id === r.points[0].id)) this.byRoute.set(r.id,p);
    }
    this.settings = restore({},this.choices);
    this.progress = resume(this.route,this.settings.ledger);
  }
  ready = false;
  preview = "";
  mapStatus = "路线简图";
  error = "";
  saveError = "";
  game = currentGame();
  showing = false;
  inputAvailable = false;
  // Never persist screen capture consent, coordinates or preview images.
  private tracker?: Tracking;
  private nav?: NavigationFrame;
  private trackingGame = 0;
  private cameraStatus = "";
  calibrationCanvas: HTMLCanvasElement | null = null;
  get tracking() { return !!this.tracker; }
  get located() { return !!this.nav?.fix && this.nav.fix.score >= .63 && this.nav.fix.margin >= .045; }
  get trackingStatus() { return this.nav?.status ?? this.cameraStatus; }
  get canTrack() { return this.active && this.showing && this.settings.online && this.recognized; }
  private active = false;
  private disposed = false;
  private revision = 0;
  private reconnecting = false;
  private queued = Promise.resolve();
  private saving = Promise.resolve();
  private tick?: ReturnType<typeof setInterval>;
  private input?: { unregister(): void };
  private held = new Set<number>();
  private lastBeat = 0;
  private listeners = new Set<() => void>();

  get route() { return this.choices.find(r => r.id === this.settings.route)!; }
  get plan() { return this.byRoute.get(this.settings.route); }
  get regional() { return "anchor" in this.route.points[0] ? this.route as PlannedRoute : null; }
  get walks() { return routes.filter(r => this.byRoute.get(r.id) === this.plan); }
  get finished() {
    const step = this.progress;
    return step.collected.length + (step.reviewing ? 0 : step.visited.length) === this.route.points.length;
  }

  fromHere() {
    if (!this.tracking || !this.located || currentGame().id !== this.trackingGame) return;
    const index = nearestOpen(this.route,this.progress,this.nav?.fix ?? null);
    if (index >= 0) this.move(index);
  }
  get recognized() {
    return !!this.game.id && (isGenshin(this.game.name) || this.settings.binding === this.game.id);
  }

  async start() {
    if (this.ready || this.disposed) return;
    try {
      const saved = await read();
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
      this.saveError = "";
    } catch {
      this.saveError = "读取进度失败，原有记录未改动。";
      this.notify();
      return;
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
    if (change.route && !this.choices.some(r => r.id === change.route)) return;
    const changed = !!change.route && change.route !== this.settings.route;
    const switchRoute = changed && this.tracking;
    if (changed || change.enabled === false || change.online === false ||
        change.binding !== undefined) this.stopTracking();
    this.settings = { ...this.settings, ...change };
    if (changed) this.progress = resume(this.route, this.settings.ledger);
    if (change.crop || change.auto !== undefined || change.dwell !== undefined) {
      this.arrival.reset();
      this.progress.countdown = undefined;
    }
    if (change.crop) {
      this.nav = undefined;
      this.cameraStatus = this.tracking ? "正在校准" : "";
      this.tracker?.recalibrate(change.crop);
    }
    const snapshot = this.settings;
    this.saving = this.saving.then(() => write(snapshot)).then(() => {
      if (this.saveError) { this.saveError = ""; this.notify(); }
    }).catch(() => { this.saveError = "本次进度未写入，请检查插件设置目录。"; this.notify(); });
    this.updateGame(true);
    if (switchRoute && this.canTrack) this.setTracking(true);
  }

  private stopTracking(reason = "") {
    this.pendingGame = 0;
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
  begin() {
    if (!this.ready || !this.recognized || currentGame().id !== this.game.id || this.tracking) return;
    this.pendingGame = this.game.id;
    this.configure({ enabled:true, online:true });
    if (this.canTrack) this.setTracking(true);
  }

  setTracking(enable: boolean) {
    this.stopTracking();
    if (!enable || !this.canTrack || currentGame().id !== this.game.id) {
      this.redraw();
      return;
    }
    this.trackingGame = this.game.id;
    this.cameraStatus = "正在准备本路线地图…";
    const tracker: Tracking = new Tracking(this.settings.crop,
      () => this.canTrack && this.tracker === tracker && !this.disposed &&
        currentGame().id === this.trackingGame,
      async (nav, pixels) => {
        if (this.tracker !== tracker) return;
        this.nav = nav;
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
        const canAdvance = this.settings.auto && !this.finished && !step.reviewing &&
          !step.collected.includes(target.id) && !step.visited.includes(target.id) && !this.calibrationCanvas;
        step.countdown = this.arrival.sample(target, canAdvance ? nav.fix : null, Date.now(), this.settings.dwell);
        if (step.countdown === 0) this.move("visit");
        else this.previewFrame();
        await this.queued;
      },
      message => {
        if (this.tracker !== tracker) return;
        this.stopTracking(message);
        this.redraw();
      });
    this.tracker = tracker;
    this.redraw();
    void tracker.start(this.route, this.progress.index, this.plan?.anchors);
  }

  private previewFrame() {
    if (!this.nav) return;
    const image = paint(this.route, this.progress, [], this.nav);
    if (image !== this.preview || !this.showing) this.publish(image, this.revision);
    else this.notify();
  }

  move(action: Change | number) {
    if (!this.ready || this.disposed) return;
    const route = this.route;
    const {ledger,progress} = update(route,this.progress,this.settings.ledger,action);
    if (action !== "visit") this.arrival.reset();
    this.progress = progress;
    const anchor = this.regional?.points[progress.index].anchor ?? route.start;
    this.tracker?.focus(route.points[progress.index],route.points[progress.from] ?? anchor);
    this.configure({ ledger });
  }

  private updateGame(force: boolean) {
    if (this.disposed) return;
    const old = this.game;
    this.game = currentGame();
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
      this.held.clear();
    } else if (!this.input) {
      // Steam's public controller UI messages, LBACK and RBACK. No simulated
      // input and no changes to the game's Steam Input configuration.
      try {
        this.input = window.SteamClient.Input.RegisterForControllerInputMessages((_index, key, pressed) => {
          if (key !== 32 && key !== 33) return;
          if (!pressed) { this.held.delete(key); return; }
          if (!this.active || !this.showing || this.disposed || !this.settings.buttons || this.held.has(key)) return;
          if (currentGame().id !== this.game.id) return;
          this.held.add(key);
          if (key === 32) this.move("previous");
          if (key === 33) this.move("collect");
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
      const result = await show(image.slice(image.indexOf(",") + 1), position, s.size, s.opacity);
      if (this.disposed || this.revision !== revision) return;
      this.showing = result.ok;
      if (!result.ok) this.stopTracking();
      this.lastBeat = Date.now();
      this.error = result.ok ? "" : (result.error || "无法开启游戏浮窗");
      if (this.pendingGame && this.canTrack && this.pendingGame === currentGame().id) this.setTracking(true);
      this.notify();
    }).catch(() => {
      if (this.revision !== revision) return;
      this.error = "无法连接叠加层，请确认 Decky 服务正在运行。";
      this.stopTracking();
      this.showing = false;
      this.notify();
    });
  }

  redraw() {
    const rev = ++this.revision;
    const route = this.route, progress = this.progress;
    if (this.nav) {
      this.mapStatus = "视觉导航";
      this.publish(paint(route, progress, [], this.nav), rev);
      return;
    }
    this.mapStatus = this.settings.online ? "加载底图…" : "离线简图";
    const draw = (pictures: Awaited<ReturnType<typeof mapImages>>) => {
      if (this.disposed || rev !== this.revision || this.nav) return;
      try { this.publish(paint(route, progress, pictures), rev); }
      catch {
        this.preview = "";
        this.error = "地图绘制失败，请使用下方文字指引。";
        if (this.active) this.queued = this.queued.then(() => hide()).catch(() => {});
        this.showing = false;
        this.notify();
      }
    };
    draw([]);
    if (!this.settings.online || this.tracking) return;
    void mapImages(route, progress.index, progress.from).catch(() => []).then(pictures => {
      if (this.disposed || rev !== this.revision) return;
      this.mapStatus = pictures.length ? "米游社底图" : "底图暂不可用 · 简图";
      if (pictures.length) draw(pictures);
      else this.notify();
    });
  }

  close() {
    this.stopTracking();
    this.disposed = true;
    this.active = false;
    ++this.revision;
    clearInterval(this.tick);
    this.input?.unregister();
    this.listeners.clear();
    void this.queued.then(() => hide()).catch(() => {});
  }
}
