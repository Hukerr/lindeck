import type { Router } from "@decky/ui";
import { bounds, seconds, type Episode, type Settings } from "./model.ts";

export type Phase = "loading" | "playing" | "paused" | "buffering" | "ended" | "failed" | "unavailable";
export type Access = "guest" | "signed" | "unknown";
export type Report = { phase: Phase; time?: number; muted?: boolean; height?: number; access?: Access };
export type Command = "poll" | "toggle" | "back" | "ahead" | "pause" | "play";
type SteamView = ReturnType<typeof Router.WindowStore.GamepadUIMainWindowInstance.CreateBrowserView>;
export type View = Pick<SteamView, "GetBrowser" | "LoadURL" | "Destroy"> & { readonly Title?: string };
type Popup = ReturnType<View["GetBrowser"]>;

// Some Steam clients expose focus/activation methods but reject their use
// on a non-interactive popup. The page can still be shown and controlled.
export function releaseFocus(popup?: Popup) {
  try { popup?.SetFocus?.(false); } catch { /* The side menu owns focus. */ }
}

function activate(popup: Popup) {
  try { popup.NotifyUserActivation?.(); } catch { /* User can start playback manually. */ }
}

type Params = {
  bvid: string; cid: number; duration: number; seq: number; command: Command; volume: number; speed: number;
  quality: Settings["quality"];
};

export function playerURL({ series, part }: Episode, from: number, paused = false) {
  const url = new URL("https://player.bilibili.com/player.html");
  // A stable CID still identifies this chapter if the creator reorders the series.
  url.search = new URLSearchParams({
    bvid: series.bvid, cid: String(part.cid), p: String(part.page), t: String(seconds(part, from)),
    autoplay: paused ? "0" : "1", muted: "1", danmaku: "0",
  }).toString();
  return url.href;
}

// Runs in the dedicated player document. Keep this function self-contained.
// No page text, page-provided code, account data or stream URLs cross into Steam UI.
function control(input: Params) {
  const url = new URL(location.href);
  if (url.origin !== "https://player.bilibili.com" || url.pathname !== "/player.html" ||
      url.searchParams.get("bvid") !== input.bvid || url.searchParams.get("cid") !== String(input.cid)) return;
  const prefix = "LDGV:" + input.cid + ":" + input.seq + ":";
  const video = document.querySelector("video");
  if (!video || !video.readyState || !Number.isFinite(video.duration)) {
    document.title = prefix + (video?.error ? "failed" : "loading");
    return;
  }
  if (video.error || Math.abs(video.duration - input.duration) > 5) {
    document.title = prefix + "failed";
    return;
  }
  const v = video;
  const menu = document.querySelector<HTMLElement>(".bpx-player-ctrl-quality-menu");
  const bar = document.querySelector(".bpx-player-video-inputbar");
  const guest = bar?.classList.contains("unlogin") || !!menu?.querySelector(".bpx-player-ctrl-quality-badge-needlogin");
  const available = (q: number) => {
    const item = menu?.querySelector<HTMLElement>('.bpx-player-ctrl-quality-menu-item[data-value="' + q + '"]');
    if (!item || item.matches('[disabled], [aria-disabled="true"], .bpx-state-disabled') ||
        item.querySelector(".bpx-player-ctrl-quality-badge")) return;
    return item;
  };
  const access = guest ? "guest" : bar && [32, 64, 80].some(available) ? "signed" : "unknown";
  if (menu && !v.ended && v.readyState >= 2 && input.command === "poll") {
    const target = { auto: 0, low: 16, sd: 32, hd: 64, full: 80 }[input.quality];
    const choices = target <= 16 ? [target] : access === "signed" ? [80, 64, 32].filter(q => q <= target) : [];
    for (const q of choices) {
      const item = available(q);
      if (!item) continue;
      const key = input.quality + ":" + access + ":" + q;
      if (menu.dataset.ldgvChoice !== key) {
        menu.dataset.ldgvChoice = key;
        if (!item.classList.contains("bpx-state-active")) item.click();
      }
      break;
    }
  }
  const report = () => {
    const phase = v.ended ? "ended" : v.paused ? "paused" : v.readyState < 3 ? "buffering" : "playing";
    document.title = prefix + phase + ":" + Math.floor(v.currentTime) + ":" + Number(v.muted) +
      ":" + (v.videoHeight || 0) + ":" + access;
  };
  if (v.volume !== input.volume / 100) v.volume = input.volume / 100;
  if (v.muted !== (input.volume === 0)) v.muted = input.volume === 0;
  if (v.playbackRate !== input.speed) v.playbackRate = input.speed;
  if (input.command === "ahead" || input.command === "back") {
    v.currentTime = Math.max(0, Math.min(v.duration - 0.2, v.currentTime + (input.command === "ahead" ? 10 : -10)));
  } else if (input.command === "pause" || (input.command === "toggle" && !v.paused)) {
    v.pause();
  } else if (input.command === "play" || input.command === "toggle") {
    void v.play().then(report, report);
  }
  report();
}

export function controlURL(episode: Episode, seq: number, command: Command, settings: Settings) {
  const input: Params = {
    bvid: episode.series.bvid, cid: episode.part.cid, duration: episode.part.duration, seq, command,
    volume: settings.volume, speed: settings.speed, quality: settings.quality,
  };
  return `javascript:void (${control.toString().replace(/[\r\n]+/g, " ")})(${JSON.stringify(input)})`;
}

export function parseReport(title: string, { part }: Episode, sent: number, received: number) {
  if (typeof title !== "string" || title.length > 96) return;
  const match = /^LDGV:(\d+):(\d+):(loading|failed|playing|paused|buffering|ended)(?::(\d+):([01])(?::(\d{1,4}):(guest|signed|unknown))?)?$/.exec(title);
  if (!match || Number(match[1]) !== part.cid) return;
  const seq = Number(match[2]);
  if (seq <= received || seq > sent) return;
  const phase = match[3] as Phase;
  if (phase === "loading" || phase === "failed") return { seq, report: { phase } as Report };
  const time = Number(match[4]);
  if (!Number.isSafeInteger(time) || time > part.duration + 5 || (phase === "ended" && time < part.duration - 5)) return;
  return { seq, report: {
    phase, time, muted: match[5] === "1", height: Number(match[6]) || undefined, access: match[7] as Access | undefined,
  } as Report };
}

// A player instance handles one part. Queued callbacks stop being valid on close.
export class Player {
  private view?: View;
  private browser?: Popup;
  private sent = 0;
  private received = 0;
  private lastReply = 0;
  private lastFrame = 0;
  private lastBounds = "";
  private visible = false;
  private startPaused = false;
  private readonly episode: Episode;
  private readonly notify: (report: Report) => void;

  constructor(episode: Episode, notify: (report: Report) => void) {
    this.episode = episode;
    this.notify = notify;
  }

  open(view: View, from: number, settings: Settings, panel: boolean, paused = false) {
    this.startPaused = paused;
    this.view = view;
    const popup = this.browser = view.GetBrowser();
    popup.on("set-title", this.onTitle);
    popup.on("load-error", this.onError);
    popup.on("focus-changed", this.onFocus);
    this.lastReply = this.lastFrame = Date.now();
    this.place(settings, panel, true);
    activate(popup);
    view.LoadURL(playerURL(this.episode, from, paused));
  }

  private onTitle = (title: string) => {
    if (!this.view) return;
    const data = parseReport(title, this.episode, this.sent, this.received);
    if (!data) return;
    if (data.report.time !== undefined) this.startPaused = false;
    this.received = data.seq;
    this.lastReply = Date.now();
    if (data.report.phase !== "loading") this.lastFrame = this.lastReply;
    else if (this.lastReply - this.lastFrame > 20000) data.report.phase = "failed";
    this.notify(data.report);
  };

  private onError = (code: number, url: string) => {
    if (this.view && code !== -3 && url?.startsWith("https://player.bilibili.com/player.html")) {
      this.notify({ phase: "failed" });
    }
  };

  private onFocus = (focused: boolean) => {
    if (focused) releaseFocus(this.browser);
  };

  place(settings: Settings, panel: boolean, visible: boolean) {
    const popup = this.browser;
    if (!popup) return;
    const box = bounds(window.innerWidth, window.innerHeight, settings, panel);
    if (this.lastBounds !== box.join()) {
      popup.SetBounds(...box);
      this.lastBounds = box.join();
    }
    if (visible !== this.visible) {
      popup.SetVisible(visible);
      releaseFocus(popup);
      this.visible = visible;
    }
  }

  send(command: Command, settings: Settings) {
    if (!this.browser || !this.view) return;
    if (command === "poll") {
      if (this.view.Title) this.onTitle(this.view.Title);
      if (!this.browser) return;
      if (Date.now() - this.lastReply > 15000) this.notify({ phase: "unavailable" });
    } else if (command === "toggle" || command === "play") {
      activate(this.browser);
    }
    const action = this.startPaused && command === "poll" ? "pause" : command;
    this.browser.LoadURL(controlURL(this.episode, ++this.sent, action, settings));
  }

  close() {
    const popup = this.browser;
    const view = this.view;
    this.browser = undefined;
    this.view = undefined;
    try {
      popup?.off("set-title", this.onTitle);
      popup?.off("load-error", this.onError);
      popup?.off("focus-changed", this.onFocus);
      popup?.SetVisible(false);
    } finally {
      view?.Destroy();
    }
  }
}
