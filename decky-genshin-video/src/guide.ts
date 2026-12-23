import { defaults, indexCatalog, keys, matches, restore, seconds, type Action, type Button,
  type Episode, type Game, type Save, type Series, type Settings } from "./model.ts";
import { Login } from "./login.ts";
import { Player, type Command, type Phase, type Report, type Access, type View } from "./player.ts";

type Handler = (controller: number, key: number, pressed: boolean) => void;
type Subscription = { unregister(): void };
export interface Host {
  read(): Promise<unknown>;
  write(state: Save): Promise<void>;
  game(): Game;
  menuOpen(): boolean;
  openViews(preferred?: View): Iterable<View>;
  openLoginPage(): boolean;
  requestComposition(): (() => void) | undefined;
  listen(handler: Handler): Subscription;
}

export class VideoGuide {
  readonly series: Series[];
  readonly index: Map<number, Episode>;
  selected: Episode;
  current?: Episode;
  state = defaults();
  phase: Phase = "loading";
  time = 0;
  hidden = false;
  ready = false;
  error = "";
  saveError = "";
  inputError = false;
  game: Game = { id: 0, name: "" };
  private host: Host;
  private player?: Player;
  private login?: Login;
  private idleView?: View;
  private interrupted?: { episode: Episode; time: number; paused: boolean };
  private loginOpened = 0;
  private releaseComposition?: () => void;
  panelOnly = false;
  offerLoginPage = false;
  loginHint = "";
  access: Access = "unknown";
  height = 0;
  private activeId = 0;
  private panel = false;
  private resumeOnShow = false;
  private disposed = false;
  private readOnly = true;
  private lastSave = 0;
  private writing = false;
  private dirty = false;
  private timer?: number;
  private listeners = new Set<() => void>();
  private input?: Subscription;
  private held = new Set<string>();

  constructor(series: Series[], host: Host) {
    this.host = host;
    this.series = series;
    this.index = indexCatalog(series);
    this.selected = { series: series[0], part: series[0].parts[0] };
  }

  async start() {
    try {
      const state = restore(await this.host.read());
      if (this.disposed) return;
      this.state = state;
      this.selected = this.index.get(state.last) ?? this.selected;
      this.readOnly = false;
    } catch {
      this.saveError = "无法读取进度。可临时播放，本次不会覆盖原存档。";
    }
    if (this.disposed) return;
    this.ready = true;
    this.game = this.host.game();
    this.notify();
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  private notify() {
    for (const listener of this.listeners) listener();
  }

  get settings() { return this.state.settings; }
  get signingIn() { return !!this.login; }
  get recognized() { return matches(this.game, this.settings); }
  get controllable() { return this.phase === "paused" || this.phase === "playing" || this.phase === "buffering"; }

  position(episode: Episode) {
    return seconds(episode.part, this.state.positions[episode.part.cid] ?? 0);
  }

  // Serialize Decky RPCs and collapse progress updates while a write is in flight.
  private save() {
    if (this.readOnly) return;
    this.dirty = true;
    if (!this.writing) void this.flush();
  }

  private async flush() {
    this.writing = true;
    while (this.dirty) {
      this.dirty = false;
      this.lastSave = Date.now();
      const old = this.saveError;
      try {
        await this.host.write({ ...this.state, positions: { ...this.state.positions } });
        this.saveError = "";
      } catch {
        this.saveError = "进度写入失败，关闭前请检查 Decky 设置目录。";
      }
      if (old !== this.saveError) this.notify();
    }
    this.writing = false;
  }

  select(cid: number) {
    const episode = this.index.get(cid);
    if (!episode) return;
    this.selected = episode;
    this.notify();
  }

  mark(episode: Episode) {
    const cid = episode.part.cid;
    const done = this.state.completed;
    this.state.completed = done.includes(cid) ? done.filter(id => id !== cid) : [...done, cid];
    this.save();
    this.notify();
  }

  configure(change: Partial<Settings>) {
    if (!this.ready || this.disposed) return;
    this.state.settings = { ...this.settings, ...change };
    this.save();
    if (this.current && !this.recognized) this.stop();
    this.updateInput();
    this.place();
    if (this.current && (change.volume != null || change.speed != null || change.quality != null)) this.send("poll");
    this.notify();
  }

  bind(expectedId: number) {
    const game = this.host.game();
    if (!expectedId || expectedId !== game.id || this.current) return;
    this.game = game;
    this.configure({ gameId: expectedId });
  }

  setPanel(open: boolean) {
    this.panel = open;
    if (!open && (this.login || this.idleView)) this.stop();
    if (!open && this.panelOnly) this.stop("当前 Steam 只能在侧栏打开时显示视频，收起后已停止播放。");
    this.held.clear();
    this.updateTimer();
    this.tick(false);
  }

  private updateTimer() {
    const needed = !this.disposed && (this.current || this.panel);
    if (needed && this.timer === undefined) this.timer = window.setInterval(() => this.tick(true), 1000);
    if (!needed && this.timer !== undefined) {
      window.clearInterval(this.timer);
      this.timer = undefined;
    }
  }

  private tick(poll: boolean) {
    if (this.disposed) return;
    const game = this.host.game();
    const changed = this.game.id !== game.id || this.game.name !== game.name;
    this.game = game;
    if (this.idleView && game.id !== this.activeId) this.stop();
    if (this.login) {
      if (game.id !== this.activeId || Date.now() - this.loginOpened > 180000) {
        this.stop("登录页已关闭，可再次扫码。");
        return;
      }
      this.place();
    }
    if (this.current) {
      if (game.id !== this.activeId || !this.recognized) {
        this.stop("已退出或切换游戏，视频已关闭。");
        return;
      }
      this.place();
      if (poll && !this.hidden) this.send("poll");
    }
    if (changed) this.notify();
  }

  private updateComposition() {
    if (!this.current || this.hidden) {
      try { this.releaseComposition?.(); } catch { /* Window already closed. */ }
      this.releaseComposition = undefined;
    } else if (!this.releaseComposition) {
      try { this.releaseComposition = this.host.requestComposition(); }
      catch { /* Keep playback available while the side menu is open. */ }
    }
    this.panelOnly = !!this.current && !this.hidden && !this.releaseComposition;
  }

  private place() {
    try {
      this.login?.place();
      this.player?.place(this.settings, this.panel || this.host.menuOpen(), !this.hidden);
    } catch {
      if (this.login) this.loginFailed("Steam 无法显示扫码窗口，可改用 Steam 网页登录。");
      else this.stop("Steam 无法显示视频浮窗，请更新客户端后重试。");
    }
  }

  beginLogin() {
    if (!this.ready || this.disposed || !this.panel || this.login) return;
    this.game = this.host.game();
    const resume = this.current && this.activeId === this.game.id ? {
      episode: this.current, time: this.time, paused: this.phase === "paused" || this.hidden,
    } : undefined;
    this.release();
    this.updateInput();
    this.error = this.loginHint = "";
    this.access = "unknown";
    this.interrupted = resume;
    this.activeId = this.game.id;
    this.loginOpened = Date.now();
    let attempted = false;
    for (const view of this.host.openViews()) {
      attempted = true;
      const login = this.login = new Login(
        () => { if (this.login === login) this.finishLogin(); },
        () => { if (this.login === login) this.loginFailed("无法加载 B 站官方登录页，请检查网络或改用 Steam 网页。"); },
      );
      try {
        login.open(view);
      } catch {
        if (this.login !== login) return;
        this.login = undefined;
        try { login.close(); } catch { /* A stale window can reject cleanup too. */ }
        continue;
      }
      this.notify();
      return;
    }
    this.loginFailed(attempted ? "扫码窗口初始化失败，可改用 Steam 网页登录。" : "Steam 无法创建扫码窗口，可改用 Steam 网页登录。");
  }

  private loginFailed(message: string) {
    this.release();
    this.error = message;
    this.offerLoginPage = true;
    this.notify();
  }

  openLoginPage() {
    if (!this.panel || this.disposed || (!this.login && !this.offerLoginPage)) return;
    this.release();
    this.error = "";
    this.loginHint = "请重新播放以确认登录状态。Steam 网页与播放器可能不共享登录状态。";
    try {
      if (this.host.openLoginPage()) {
        this.notify();
        return;
      }
    } catch { /* No other browser can reliably share the Steam session. */ }
    this.loginFailed("Steam 网页也无法打开。请在游戏模式重启 Steam 和 Decky 后重试。");
  }

  refreshLogin() {
    if (!this.login) return;
    try {
      this.loginOpened = Date.now();
      this.login.refresh();
    } catch { this.loginFailed("登录页刷新失败，请重新打开或改用 Steam 网页。"); }
  }

  finishLogin() {
    if (!this.login || this.disposed) return;
    const resume = this.interrupted;
    if (resume && this.activeId === this.host.game().id) {
      this.startPlayer(resume.episode, resume.time, resume.paused);
    } else {
      // The user may sign in before choosing a chapter. Keep this exact browser
      // until play or panel dismissal, without running the login page off-screen.
      const view = this.login.takeView();
      this.release();
      if (view) {
        this.idleView = view;
        try { view.LoadURL("about:blank"); }
        catch { this.stop("登录页已关闭，请播放视频确认登录状态。"); return; }
      }
      this.loginHint = "已返回。播放时将显示 B 站登录状态和实际清晰度。";
      this.notify();
    }
  }

  play(episode: Episode, from = this.position(episode)) {
    if (this.login) return false;
    return this.startPlayer(episode, from, false);
  }

  private startPlayer(episode: Episode, from: number, paused: boolean) {
    if (!this.ready || this.disposed) return false;
    this.game = this.host.game();
    if (!this.recognized) {
      this.stop("请先启动原神。自定义快捷方式可在设置里绑定。");
      return false;
    }
    const view = this.login?.takeView() ?? this.idleView;
    this.idleView = undefined;
    this.release();
    this.error = this.loginHint = "";
    this.selected = this.current = episode;
    this.activeId = this.game.id;
    this.time = seconds(episode.part, from);
    this.phase = "loading";
    for (const candidate of this.host.openViews(view)) {
      const player = this.player = new Player(episode, report => {
        if (this.player === player && !this.disposed) this.onReport(report);
      });
      try {
        player.open(candidate, this.time, this.settings, this.panel, paused);
      } catch {
        if (this.player !== player) return false;
        this.player = undefined;
        try { player.close(); } catch { /* Continue with a fresh browser. */ }
        continue;
      }
      if (this.player !== player) return false;
      break;
    }
    if (!this.player) {
      this.stop("无法创建 Steam 视频浮窗。请在游戏模式下重试并检查客户端版本。");
      return false;
    }
    this.updateComposition();
    if (this.panelOnly && !this.panel) {
      this.stop("当前 Steam 只能在侧栏打开时显示视频。");
      return false;
    }
    this.updateTimer();
    this.updateInput();
    this.notify();
    return true;
  }

  private onReport(report: Report) {
    const episode = this.current;
    if (!episode) return;
    const previous = this.phase;
    this.phase = report.phase;
    if (report.phase === "failed") {
      this.stop("B 站未能播放该分 P。请检查网络、登录或地区限制，也可能是视频已更换或解码不受支持。");
      return;
    }
    if (report.phase === "ended") {
      this.state.positions[episode.part.cid] = 0;
      const next = episode.series.parts[episode.part.page];
      if (this.settings.autoNext && next && !this.hidden && this.host.game().id === this.activeId) {
        this.play({ series: episode.series, part: next }, 0);
      } else {
        this.stop();
      }
      return;
    }
    if (report.time !== undefined) {
      this.height = report.height ?? 0;
      this.access = report.access ?? "unknown";
      const cid = episode.part.cid;
      const changed = this.state.last !== cid || this.state.positions[cid] !== report.time;
      this.time = seconds(episode.part, report.time);
      this.state.last = cid;
      this.state.positions[cid] = this.time;
      if (changed && (previous === "loading" || this.phase === "paused" || Date.now() - this.lastSave >= 5000)) this.save();
    }
    if (previous !== this.phase || this.panel) this.notify();
  }

  private send(command: Command) {
    try {
      this.player?.send(command, this.settings);
    } catch {
      this.onReport({ phase: "unavailable" });
    }
  }

  action(action: Action) {
    const episode = this.current;
    if (!episode || this.disposed || this.host.game().id !== this.activeId) return;
    if (action === "hide" && (this.hidden || this.controllable)) {
      this.hidden = !this.hidden;
      if (this.hidden) {
        this.resumeOnShow = this.phase !== "paused";
        this.send("pause");
        this.save();
      }
      this.updateComposition();
      if (this.panelOnly && !this.panel) {
        this.stop("Steam 未能恢复视频浮窗，请打开侧栏重新播放。");
        return;
      }
      this.place();
      if (!this.hidden && this.resumeOnShow) this.send("play");
      this.notify();
    } else if (!this.hidden && (action === "previous" || action === "next")) {
      const part = episode.series.parts[episode.part.page + (action === "next" ? 0 : -2)];
      if (part) this.play({ series: episode.series, part });
    } else if (!this.hidden && this.controllable && (action === "toggle" || action === "back" || action === "ahead")) {
      this.send(action);
    }
  }

  private updateInput() {
    this.held.clear();
    this.inputError = false;
    if (!this.current || !this.settings.buttons || this.disposed) {
      this.input?.unregister();
      this.input = undefined;
    } else if (!this.input) {
      try {
        this.input = this.host.listen((controller, code, pressed) => {
          const key = (Object.keys(keys) as Button[]).find(name => keys[name] === code);
          if (!key || !this.input || this.disposed || !this.current) return;
          const id = `${controller}:${key}`;
          if (!pressed) { this.held.delete(id); return; }
          if (this.panel || this.host.menuOpen() || this.held.has(id)) return;
          this.held.add(id);
          this.action(this.settings.bindings[key]);
        });
      } catch {
        this.inputError = true;
      }
    }
  }

  private release() {
    if (this.current) this.save();
    this.current = undefined;
    this.updateComposition();
    this.offerLoginPage = false;
    const player = this.player;
    const login = this.login;
    const idleView = this.idleView;
    this.login = this.interrupted = this.player = this.idleView = undefined;
    this.loginHint = "";
    try { idleView?.Destroy(); } catch { /* Steam may already have closed the view. */ }
    this.height = 0;
    try { login?.close(); } catch { /* The browser may already have exited. */ }
    this.hidden = this.resumeOnShow = false;
    try { player?.close(); } catch { /* Steam may have closed the browser first. */ }
  }

  stop(message = "") {
    this.release();
    this.error = message;
    this.updateInput();
    this.updateTimer();
    this.notify();
  }

  close() {
    this.disposed = true;
    this.listeners.clear();
    this.stop();
  }
}
