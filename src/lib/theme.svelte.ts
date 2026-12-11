import type { DarkTint, ThemeMode } from "./types";

class ThemeStore {
  mode = $state<ThemeMode>("dark");
  tint = $state<DarkTint>("dusk");
  resolved = $state<"dark" | "light">("dark");

  private mq: MediaQueryList | null = null;

  init(mode: ThemeMode, tint: DarkTint) {
    this.mode = mode;
    this.tint = tint;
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

  apply() {
    if (typeof document === "undefined") return;
    const isDark =
      this.mode === "dark" ||
      (this.mode === "system" && (this.mq ? this.mq.matches : true));
    this.resolved = isDark ? "dark" : "light";
    document.documentElement.dataset.theme = this.resolved;
    document.documentElement.dataset.glassTint = this.tint;
  }
}

export const themeStore = new ThemeStore();
