import { callable } from "@decky/api";
import { Router } from "@decky/ui";
import { advance, clean, isGenshin, routes, type Action, type Progress } from "./routes";
import { mapImages, paint, type NavigationFrame } from "./hud";
import { Tracking } from "./tracking";
import { calibration, type Calibration } from "./vision";

type Position = "left" | "center" | "right";
type Size = "small" | "large";
type Settings = {
  route: string; progress: Record<string, Progress>; position: Position; size: Size;
  opacity: number; online: boolean; enabled: boolean; buttons: boolean; binding: number;
  crop: Calibration;
};
type Reply = { ok: boolean; error?: string };
const read = callable<[], Partial<Settings>>("get_progress");
const write = callable<[Settings], void>("save_progress");
const hide = callable<[], void>("hide_overlay");
const heartbeat = callable<[], boolean>("heartbeat");
const show = callable<[string, Position, Size, number], Reply>("show_overlay");

function restore(saved: Partial<Settings>): Settings {
  const progress: Record<string, Progress> = {};
  for (const r of routes) progress[r.id] = clean(r, saved.progress?.[r.id]);
  return {
    crop: calibration(saved.crop),
    route: routes.find(r => r.id === saved.route)?.id ?? routes[0].id, progress,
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
  settings = restore({});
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

  get route() { return routes.find(r => r.id === this.settings.route)!; }
  get progress() { return this.settings.progress[this.settings.route]; }
  get recognized() {
    return !!this.game.id && (isGenshin(this.game.name) || this.settings.binding === this.game.id);
  }

  async start() {
    if (this.ready || this.disposed) return;
    try {
      this.settings = restore(await read());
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
    const switchRoute = !!change.route && change.route !== this.settings.route && this.tracking;
    if (switchRoute || change.enabled === false || change.online === false ||
        change.binding !== undefined) this.stopTracking();
    this.settings = { ...this.settings, ...change };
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
    this.tracker?.close();
    this.tracker = undefined;
    this.nav = undefined;
    this.trackingGame = 0;
    this.cameraStatus = reason;
    this.calibrationCanvas?.getContext("2d")?.clearRect(0,0,160,160);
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
        this.previewFrame();
        await this.queued;
      },
      message => {
        if (this.tracker !== tracker) return;
        this.stopTracking(message);
        this.redraw();
      });
    this.tracker = tracker;
    this.redraw();
    void tracker.start(this.route);
  }

  private previewFrame() {
    if (!this.nav) return;
    const image = paint(this.route, this.progress, [], this.nav);
    if (image !== this.preview || !this.showing) this.publish(image, this.revision);
    else this.notify();
  }

  move(action: Action) {
    this.configure({ progress: {
      ...this.settings.progress, [this.route.id]: advance(this.route, this.progress, action),
    } });
  }

  private updateGame(force: boolean) {
    if (this.disposed) return;
    const old = this.game;
    this.game = currentGame();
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
    void mapImages(route, progress.index).catch(() => []).then(pictures => {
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
