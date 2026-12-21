export type Part = {
  page: number; cid: number; title: string; duration: number;
  cues: [seconds: number, label: string][];
};
export type Series = { bvid: string; name: string; region: string; parts: Part[] };
export type Episode = { series: Series; part: Part };
export type Game = { id: number; name: string };

export const corners = { tr: "右上", br: "右下", tl: "左上", bl: "左下" };
export const widths = { small: "小 · 25%", medium: "中 · 30%", large: "大 · 40%" };
export const qualities = {
  auto: "B 站自动", hd: "优先 720P", full: "优先 1080P", sd: "优先 480P", low: "360P",
};
export const speeds = [0.5, 0.75, 1, 1.25, 1.5, 2];
export const volumes = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
export const keys = { L4: 44, R4: 45, L5: 32, R5: 33 };
export const actions = {
  back: "后退 10 秒", ahead: "前进 10 秒", toggle: "播放 / 暂停", hide: "隐藏 / 显示",
  previous: "上一 P", next: "下一 P", none: "不使用",
};
export type Action = keyof typeof actions;
export type Button = keyof typeof keys;
export type Settings = {
  corner: keyof typeof corners; size: keyof typeof widths; volume: number; speed: number;
  quality: keyof typeof qualities; autoNext: boolean; buttons: boolean; bindings: Record<Button, Action>; gameId: number;
};
export type Save = {
  version: 1; settings: Settings; last: number; positions: Record<number, number>; completed: number[];
};

export function defaults(): Save {
  return {
    version: 1, last: 0, positions: {}, completed: [],
    settings: {
      corner: "tr", size: "medium", volume: 50, speed: 1, quality: "hd", autoNext: false, buttons: false, gameId: 0,
      bindings: { L4: "back", R4: "ahead", L5: "toggle", R5: "hide" },
    },
  };
}

export function indexCatalog(series: Series[]) {
  const index = new Map<number, Episode>();
  for (const video of series) for (const part of video.parts) {
    index.set(part.cid, { series: video, part });
  }
  return index;
}

function object(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}
function id(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}
function choice<T extends string>(choices: Record<T, unknown>, value: unknown): value is T {
  return typeof value === "string" && Object.prototype.hasOwnProperty.call(choices, value);
}

// A missing save is null. A malformed one is read-only until the user recovers it.
export function restore(value: unknown): Save {
  const state = defaults();
  if (value === null) return state;
  if (!object(value) || value.version !== 1 || !object(value.settings) ||
      !(value.last === 0 || id(value.last)) || !object(value.positions) ||
      !Array.isArray(value.completed) || !value.completed.every(id)) throw Error("Invalid video save");
  state.last = value.last;
  state.completed = [...new Set<number>(value.completed)];
  for (const [cid, time] of Object.entries(value.positions)) {
    if (!id(Number(cid)) || String(Number(cid)) !== cid || typeof time !== "number" ||
        !Number.isSafeInteger(time) || time < 0) throw Error("Invalid video progress");
    state.positions[Number(cid)] = time;
  }
  const s = value.settings;
  const out = state.settings;
  if (choice(qualities, s.quality)) out.quality = s.quality;
  if (choice(corners, s.corner)) out.corner = s.corner;
  if (choice(widths, s.size)) out.size = s.size;
  if (typeof s.speed === "number" && speeds.includes(s.speed)) out.speed = s.speed;
  if (typeof s.volume === "number" && volumes.includes(s.volume)) out.volume = s.volume;
  out.autoNext = s.autoNext === true;
  out.buttons = s.buttons === true;
  out.gameId = id(s.gameId) ? s.gameId : 0;
  if (object(s.bindings)) for (const key of Object.keys(keys) as Button[]) {
    const action = s.bindings[key];
    out.bindings[key] = choice(actions, action) ? action : "none";
  }
  return state;
}

export function matches(game: Game, settings: Settings) {
  return id(game.id) && (game.id === settings.gameId || /原神|genshin\s*impact|yuanshen/i.test(game.name));
}

export function seconds(part: Part, time: number) {
  return Number.isFinite(time) ? Math.max(0, Math.min(part.duration - 1, Math.floor(time))) : 0;
}

export function clock(time: number) {
  const t = Math.max(0, Math.floor(time));
  return `${String(Math.floor(t / 60)).padStart(2, "0")}:${String(t % 60).padStart(2, "0")}`;
}

export function bounds(width: number, height: number, settings: Settings, panel: boolean) {
  const margin = Math.round(Math.min(width, height) * 0.022);
  const fraction = { small: 0.25, medium: 0.3, large: 0.4 }[settings.size];
  const w = Math.round(Math.min(width * fraction, height * 0.7));
  const h = Math.round(w * 9 / 16);
  // Keep the controls reachable when the quick-access panel covers the right side.
  const x = panel || settings.corner.endsWith("l") ? margin : width - w - margin;
  const y = settings.corner.startsWith("t") ? margin : height - h - margin;
  return [x, y, w, h] as const;
}
