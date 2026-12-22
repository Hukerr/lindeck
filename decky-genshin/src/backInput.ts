import { addEventListener, callable, removeEventListener } from "@decky/api";
import { BACK_BUTTONS } from "./backkeys";

const watch = callable<[number, boolean], boolean>("set_back_keys");
let nextSession = Date.now();
type State = "checking" | "deck" | "missing" | "denied" | "disconnected" | "unsupported";
type KeyHandler = (controller: number, key: number, down: boolean) => void;

// Steam's UI listener can go silent while a game owns focus. Prefer the
// built-in controller, and only subscribe to Steam when direct input fails.
export class BackInput {
  private readonly session = ++nextSession;
  private steam?: { unregister(): void };
  private subscribed = false;
  private timeout?: ReturnType<typeof setTimeout>;
  private closed = false;
  private mask?: number;
  private state: State = "checking";

  constructor(readonly game: number, private send: KeyHandler, private clear: () => void,
              private changed: () => void) {
    try {
      addEventListener("back_keys", this.frame);
      this.subscribed = true;
    } catch {
      this.use("unsupported");
      return;
    }
    // Some Decky versions acknowledge the RPC without delivering events.
    // A later real report will still supersede the fallback.
    this.timeout = setTimeout(() => this.use("disconnected"), 3500);
    void watch(this.session, true).catch(() => false).then(ok => {
      if (!this.closed && !ok && this.state === "checking") this.use("unsupported");
    });
  }

  get available() { return this.state === "deck" || !!this.steam; }
  get description() {
    if (this.state === "deck") return "已连接 Deck 内置手柄，直接读取背键。";
    if (this.state === "checking") return "正在检测 Deck 内置手柄…";
    const reason = { missing:"未找到内置手柄", denied:"无权读取内置手柄",
      disconnected:"内置手柄连接中断", unsupported:"无法直读背键" }[this.state];
    return reason + (this.steam ? "，已改用 Steam 监听，游戏内可能收不到按键。" : "，请用侧栏操作。");
  }

  private use(state: State) {
    if (this.state === state) return;
    clearTimeout(this.timeout);
    this.state = state;
    this.mask = undefined;
    this.clear();
    if (state === "deck") {
      this.steam?.unregister();
      this.steam = undefined;
    } else if (!this.steam) {
      try {
        this.steam = window.SteamClient.Input.RegisterForControllerInputMessages((controller, key, down) => {
          if (!this.closed && this.state !== "deck") this.send(controller, key, down);
        });
      } catch { /* The side panel remains available without either input source. */ }
    }
    this.changed();
  }

  private frame = (session: number, mask: number | string, at: number) => {
    if (this.closed || session !== this.session) return;
    if (mask === "missing" || mask === "denied" || mask === "disconnected") {
      this.use(mask);
      return;
    }
    if (typeof mask !== "number" || !Number.isInteger(mask) || mask < -1 || mask > 15) return;
    this.use("deck");
    const previous = this.mask;
    this.mask = mask;
    // A first report, a Steam/QAM chord or a delayed packet after waking
    // establishes a baseline. A button already held must not fire on release.
    if (previous === undefined || previous === -1 || mask === -1 ||
        !Number.isFinite(at) || Math.abs(Date.now() - at) > 1000) {
      this.clear();
      return;
    }
    for (const { key, bit } of BACK_BUTTONS) {
      if ((previous ^ mask) & bit) this.send(0, key, !!(mask & bit));
    }
  };

  unregister() {
    this.closed = true;
    clearTimeout(this.timeout);
    this.steam?.unregister();
    if (this.subscribed) {
      removeEventListener("back_keys", this.frame);
      void watch(this.session, false).catch(() => {});
    }
  }
}
