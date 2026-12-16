import type { DarkTint, ThemeMode } from "./types";

export type ReadingScale = "standard" | "comfort" | "large";

const SCALE_STORAGE_KEY = "lindeck_reading_scale_v1";

function loadSavedScale(): ReadingScale {
  if (typeof window === "undefined") return "comfort";
  try {
    const raw = window.localStorage.getItem(SCALE_STORAGE_KEY);
    if (raw === "standard" || raw === "comfort" || raw === "large") {
      return raw;
    }
  } catch {
    // Ignore storage restriction
  }
  return "comfort";
}

class ThemeStore {
  mode = $state<ThemeMode>("dark");
  tint = $state<DarkTint>("dusk");
  resolved = $state<"dark" | "light">("dark");
  scale = $state<ReadingScale>(loadSavedScale());

  private mq: MediaQueryList | null = null;

  init(mode: ThemeMode, tint: DarkTint) {
    this.mode = mode;
    this.tint = tint;
    this.scale = loadSavedScale();
    if (typeof window !== "undefined" && !this.mq) {
      this.mq = window.matchMedia("(prefers-color-scheme: dark)");
      this.mq.addEventListener("change", () => {
        if (this.mode === "system") this.apply();
      });
    }
    this.apply();
  }

  set(mode: ThemeMode, tint: DarkTint) {
    this.mode = mode;
    this.tint = tint;
    this.apply();
  }

  setScale(scale: ReadingScale) {
    this.scale = scale;
    if (typeof window !== "undefined") {
      try {
        window.localStorage.setItem(SCALE_STORAGE_KEY, scale);
      } catch {
        // Ignore storage error
      }
    }
    this.apply();
  }

  cycleScale() {
    const order: ReadingScale[] = ["standard", "comfort", "large"];
    const next = order[(order.indexOf(this.scale) + 1) % order.length];
    this.setScale(next);
    return next;
  }

  apply() {
    if (typeof document === "undefined") return;
    const isDark =
      this.mode === "dark" ||
      (this.mode === "system" && (this.mq ? this.mq.matches : true));
    this.resolved = isDark ? "dark" : "light";
    document.documentElement.dataset.theme = this.resolved;
    document.documentElement.dataset.glassTint = this.tint;
    document.documentElement.dataset.scale = this.scale;
  }
}

export const themeStore = new ThemeStore();
