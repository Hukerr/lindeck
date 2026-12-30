import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import { toast } from "./toast.svelte";

type Action = "inspect" | "tick" | "check" | "install" | "adopt" | "repair" | "rollback" | "remove";
type Preferences = { auto_check: boolean; auto_install: boolean };
type Request = { action: Action } | ({ action: "preferences" } & Preferences);

interface Status extends Preferences {
  installed: string | null;
  enabled: boolean;
  panel_ready: boolean;
  renderer: string | null;
  renderer_ready: boolean;
  standalone: boolean;
  blocked: string | null;
  managed: boolean;
  latest: string | null;
  catalog_source: "gitcode" | "github" | null;
  update: boolean;
  previous: string | null;
  downloaded: boolean;
  last_check: number;
  notice: string;
  changed: boolean;
}

// One operation at a time even if the view changes during a download.
export const mako = $state({
  status: null as Status | null,
  busy: null as Request["action"] | null,
  error: "",
  revision: 0,
  pauseUpdates: false,
  confirming: false,
});

// The backend owns the persisted 24-hour interval. Revisit deferred installs
// while the window is running, including on return from sleep or the tray.
export function startMakoUpdates() {
  if (!isTauriRuntime()) return;
  let lastTick = 0;
  function tick() {
    const now = Date.now();
    if (mako.busy || mako.pauseUpdates || mako.confirming || (now >= lastTick && now - lastTick < 60_000)) return;
    lastTick = now;
    void manageMako({ action: "tick" });
  }
  const initial = window.setTimeout(tick, 2000);
  const interval = window.setInterval(tick, 15 * 60_000);
  window.addEventListener("focus", tick);
  return () => {
    window.clearTimeout(initial);
    window.clearInterval(interval);
    window.removeEventListener("focus", tick);
  };
}

function preview(req: Request): Status {
  const s: Status = {
    installed: null, enabled: false, panel_ready: false, renderer: null, renderer_ready: false,
    standalone: false, blocked: null, managed: false, latest: null, catalog_source: null, update: false,
    previous: null, downloaded: false, auto_check: true, auto_install: true,
    last_check: 0, ...mako.status, changed: false,
    notice: "浏览器预览仅演示界面，不会安装或修改插件。",
  };
  if (req.action === "preferences") {
    s.auto_check = req.auto_check;
    s.auto_install = req.auto_check && req.auto_install;
  } else if (req.action === "remove") {
    s.installed = s.renderer = null;
    s.panel_ready = s.renderer_ready = s.managed = s.enabled = false;
  } else if (req.action === "install" || req.action === "adopt" || req.action === "check") {
    s.last_check = Math.floor(Date.now() / 1000);
    s.latest = "5.9.0";
    s.catalog_source = "gitcode";
    if (req.action !== "check") {
      s.installed = s.renderer = s.latest;
      s.panel_ready = s.renderer_ready = s.managed = s.enabled = true;
    }
  }
  return s;
}

async function send(request: Request): Promise<Status> {
  return isTauriRuntime() ? invoke<Status>("manage_mako", { request }) : preview(request);
}

export async function manageMako(request: Request) {
  if (mako.busy) return;
  const action = request.action;
  mako.busy = action;
  mako.error = "";
  try {
    const previous = mako.status;
    const status = await send(request);
    mako.status = status;
    if (status.changed) {
      mako.revision++;
      toast.ok(action === "remove" ? "已移除 MAKO 面板和渲染器" : "MAKO " + status.installed + " 已部署");
    } else if (action === "check") {
      toast.info("LinDeck 镜像中的 MAKO 稳定版为 v" + status.latest);
    } else if (action === "tick" && status.update && previous?.latest !== status.latest) {
      toast.info("MAKO 有可用更新，请到「游戏性能与画质」查看。");
    }
  } catch (err) {
    mako.error = String(err);
    if (action !== "tick" && action !== "inspect") toast.error(mako.error);
    if (action !== "inspect") {
      // The renderer may have failed after Decky already replaced the panel.
      mako.status = await send({ action: "inspect" }).catch(() => mako.status);
      if (action !== "check" && action !== "preferences") mako.revision++;
    }
  } finally {
    mako.busy = null;
  }
}
