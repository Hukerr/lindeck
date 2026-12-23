import { releaseFocus, type View } from "./player.ts";

// The QR code, consent and sign-in all stay inside Bilibili's own page. The
// redirect is a cue to return to the player, never proof of authentication.
export const loginURL = "https://passport.bilibili.com/login?gourl=https%3A%2F%2Fwww.bilibili.com%2F";

export function isReturnPage(raw: string) {
  try {
    const url = new URL(raw);
    return url.origin === "https://www.bilibili.com" && url.pathname === "/";
  } catch { return false; }
}

export class Login {
  private view?: View;
  private onReturn: () => void;
  private onError: () => void;
  private lastBounds = "";

  constructor(onReturn: () => void, onError: () => void) {
    this.onReturn = onReturn;
    this.onError = onError;
  }

  open(view: View) {
    this.view = view;
    const browser = view.GetBrowser();
    browser.on("finished-request", this.finished);
    browser.on("load-error", this.failed);
    this.place();
    releaseFocus(browser);
    browser.SetVisible(true);
    this.refresh();
  }

  private finished = (url: string) => {
    if (this.view && isReturnPage(url)) this.onReturn();
  };

  private failed = (code: number, url: string) => {
    if (this.view && code !== -3 && url?.startsWith("https://passport.bilibili.com/")) this.onError();
  };

  place() {
    const width = Math.min(770, Math.max(400, window.innerWidth - 360), window.innerWidth - 16);
    const height = Math.min(610, window.innerHeight - 16);
    const key = `${width}x${height}`;
    if (key === this.lastBounds) return;
    this.view?.GetBrowser().SetBounds(8, Math.round((window.innerHeight - height) / 2), width, height);
    this.lastBounds = key;
  }

  refresh() { this.view?.LoadURL(loginURL); }

  // Transfer the same Steam browser to playback after the user confirms on their phone.
  takeView() {
    const view = this.view;
    if (!view) return;
    this.view = undefined;
    try {
      const browser = view.GetBrowser();
      browser.off("finished-request", this.finished);
      browser.off("load-error", this.failed);
      browser.SetVisible(false);
      return view;
    } catch {
      try { view.Destroy(); } catch { /* The Steam window was already closed. */ }
      return undefined;
    }
  }

  close() { this.takeView()?.Destroy(); }
}
