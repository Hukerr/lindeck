import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

export type Quality = { resolution: string; fps: number; mbps: number };
export type Host = { name: string; host: string };
export type Pc = Host & {
  id: string;
  apps: string[];
  selected: string | null;
  quality: Quality;
  fetched_at: number | null;
};
type Link = { pc: string; app: string; title: string; current: boolean };
type Account = { id: string; name: string; links: Link[]; readable: boolean };
type Status = {
  client: { available: boolean; scope: "--user" | "--system" | null; version: string };
  steam: { running: boolean; gamescope: boolean; accounts: Account[] };
  pcs: Pc[];
  last: string | null;
  found: Host[] | null;
  update: boolean | null;
  message: string;
};
type Request =
  | { action: "inspect" | "discover" | "install" | "check" | "repair" | "update" | "open" }
  | { action: "guide"; source: "sunshine" | "apollo" }
  | ({ action: "save"; id: string | null } & Host)
  | { action: "forget" | "pair" | "apps" | "stream"; id: string }
  | { action: "configure"; id: string; quality: Quality; app: string | null }
  | { action: "shortcut"; id: string; app: string; remove: boolean; account: string; restart: boolean };

export const presets = [
  { name: "网络优先", resolution: "1280x720", fps: 60, mbps: 8 },
  { name: "掌机标准", resolution: "1280x800", fps: 60, mbps: 15 },
  { name: "OLED 流畅", resolution: "1280x800", fps: 90, mbps: 25 },
  { name: "外接屏幕", resolution: "1920x1080", fps: 60, mbps: 30 },
];

export function sameQuality(a: Quality, b: Quality) {
  return a.resolution === b.resolution && a.fps === b.fps && a.mbps === b.mbps;
}

// Keep the current operation visible if the user leaves the view during a Flatpak install.
export const streaming = $state({
  status: null as Status | null,
  selected: "",
  account: "",
  busy: null as Request["action"] | null,
  error: "",
  found: null as Host[] | null,
  update: null as boolean | null,
});

export async function manage(request: Request): Promise<boolean> {
  if (streaming.busy) return false;
  streaming.error = "";
  streaming.busy = request.action;
  try {
    const result = isTauriRuntime()
      ? await invoke<Status>("manage_pc_streaming", { request })
      : preview(request);
    if (request.action === "save" || !result.pcs.some(p => p.id === streaming.selected)) {
      streaming.selected = result.last ?? result.pcs[0]?.id ?? "";
    }
    if (!result.steam.accounts.some(a => a.id === streaming.account)) {
      streaming.account = result.steam.accounts[0]?.id ?? "";
    }
    if (result.found !== null) streaming.found = result.found;
    if (request.action === "check" || ["install", "update", "repair", "inspect"].includes(request.action)) {
      streaming.update = result.update;
    }
    streaming.status = result;
    return true;
  } catch (error) {
    streaming.error = String(error);
    return false;
  } finally {
    streaming.busy = null;
  }
}

// Browser-only preview. No network discovery, process launches or Steam writes.
function preview(request: Request): Status {
  const s: Status = streaming.status ? $state.snapshot(streaming.status) : {
    client: { available: true, scope: null, version: "" },
    steam: { running: true, gamescope: false, accounts: [{ id: "12345", name: "Deck", readable: true, links: [] }] },
    pcs: [], last: null, found: null, update: null, message: "",
  };
  s.found = null;
  s.update = null;
  s.message = request.action === "inspect" ? "" : "浏览器预览仅演示操作，不会连接设备。";
  const pc = "id" in request ? s.pcs.find(p => p.id === request.id) : undefined;
  switch (request.action) {
    case "install":
    case "repair":
    case "update":
      s.client = { available: true, scope: "--user", version: "6.2.0" };
      break;
    case "check": s.update = false; break;
    case "discover":
      s.found = [{ name: "游戏电脑", host: "192.168.1.26" }, { name: "客厅 PC", host: "192.168.1.57" }];
      break;
    case "save": {
      const ip = request.host.split(".").map(Number);
      if (ip.length !== 4 || ip.some((n, i) => String(n) !== request.host.split(".")[i] || !(n >= 0 && n <= 255))
          || !(ip[0] === 10 || (ip[0] === 192 && ip[1] === 168) || (ip[0] === 172 && ip[1] >= 16 && ip[1] < 32))) {
        throw new Error("请填写电脑的局域网 IPv4 地址");
      }
      if (s.pcs.some(p => p.host === request.host && p.id !== request.id)) throw new Error("这台电脑已在列表中");
      const newPc = pc ?? { id: crypto.randomUUID(), name: "", host: "", selected: null,
        quality: { resolution: "1280x800", fps: 60, mbps: 15 }, apps: [], fetched_at: null };
      if (request.host !== newPc.host) {
        newPc.apps = []; newPc.selected = null; newPc.fetched_at = null;
        for (const a of s.steam.accounts) for (const l of a.links) if (l.pc === newPc.id) l.current = false;
      }
      newPc.name = request.name;
      newPc.host = request.host;
      if (!pc) s.pcs.push(newPc);
      s.last = newPc.id;
      break;
    }
    case "apps":
      if (pc) {
        pc.apps = ["Desktop", "Steam Big Picture", "Forza Horizon 5"];
        pc.selected ??= pc.apps[0];
        pc.fetched_at = Math.floor(Date.now() / 1000);
      }
      break;
    case "configure":
      if (pc) {
        if (!sameQuality(pc.quality, request.quality)) {
          for (const a of s.steam.accounts) for (const l of a.links) if (l.pc === pc.id) l.current = false;
        }
        pc.quality = { ...request.quality };
        pc.selected = request.app ?? pc.selected;
      }
      break;
    case "shortcut": {
      const a = s.steam.accounts.find(a => a.id === request.account);
      if (a && pc) {
        a.links = a.links.filter(l => l.pc !== pc.id || l.app !== request.app);
        if (!request.remove) a.links.push({pc: pc.id, app: request.app, title: pc.name + " · " + request.app, current: true});
      }
      break;
    }
    case "forget":
      s.pcs = s.pcs.filter(p => p.id !== request.id);
      s.last = s.pcs[0]?.id ?? null;
      break;
  }
  return s;
}
