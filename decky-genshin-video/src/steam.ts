import type { Router } from "@decky/ui";
import { loginURL } from "./login.ts";
import type { View } from "./player.ts";

type SteamUI = typeof Router;
type SteamWindow = ReturnType<SteamUI["GetFocusedWindowInstance"]> & {
  Navigator?: { ExternalWeb(url: string): void };
  CompositionStateStore?: {
    AddMinimumCompositionStateRequest(mode: number, name: string): void;
    RemoveMinimumCompositionStateRequest(mode: number, name: string): void;
  };
};
export const overlayName = "LinDeckGenshinVideoOverlay";

// Steam can replace its windows on resume. Resolve them at the time of the click.
function attempt<T>(read: () => T): T | undefined {
  try { return read(); } catch { return undefined; }
}

function steamWindows(router: SteamUI) {
  const windows = new Set<SteamWindow>();
  for (const ui of new Set([attempt(() => window.SteamUIStore), router])) {
    if (!ui) continue;
    const main = attempt(() => ui.WindowStore.GamepadUIMainWindowInstance);
    if (main) windows.add(main);
    const focused = attempt(() => ui.GetFocusedWindowInstance());
    if (focused && attempt(() => focused.IsGamepadUIWindow?.()) !== false) windows.add(focused);
    // A replacement gamepad window can be listed before it is focused or
    // published as the main one. Never use an unrelated desktop/VR window.
    const listed = attempt(() => ui.WindowStore.SteamUIWindows);
    if (Array.isArray(listed)) {
      for (const win of listed) {
        if (attempt(() => win.IsMainGamepadUIWindow?.() || win.IsGamepadUIWindow?.())) windows.add(win);
      }
    }
  }
  return [...windows];
}

export function runningGame(router: SteamUI) {
  const app = attempt(() => window.SteamUIStore?.MainRunningApp) ?? attempt(() => router.MainRunningApp);
  return { id: app?.appid ?? 0, name: app?.display_name ?? "" };
}

export function menuOpen(router: SteamUI) {
  return steamWindows(router).some(win => attempt(() => win.MenuStore.IsAnySideMenuVisible()));
}

// Some Steam builds expose the native browser but not the gamepad wrapper.
function nativeView(owner: Window): View {
  const api = owner.SteamClient?.BrowserView ?? window.SteamClient.BrowserView;
  if (!api?.Create || !api.Destroy) throw Error("BrowserView unavailable");
  // Steam's gamepad UI supplies a numeric parent ID synchronously. Some
  // versions return a promise instead, in which case use the current window.
  const parent = attempt(() => owner.SteamClient.Browser?.GetBrowserID?.());
  if (typeof parent !== "number") void parent?.catch(() => {});
  const options = {
    bOnlyAllowTrustedPopups: true, strName: overlayName,
    ...(typeof parent === "number" ? { parentPopupBrowserID: parent } : {}),
  };
  const browser = api.Create(options);
  return {
    GetBrowser: () => browser,
    LoadURL: url => browser.LoadURL(url),
    Destroy: () => api.Destroy(browser),
  };
}

function tryView(create: () => View) {
  const view = attempt(create);
  if (!view) return;
  const usable = attempt(() => {
    const popup = view.GetBrowser();
    return [popup.on, popup.off, popup.SetBounds, popup.SetVisible, popup.LoadURL, view.LoadURL, view.Destroy]
      .every(method => typeof method === "function");
  });
  if (usable) return view;
  attempt(() => view.Destroy());
  return undefined;
}

// Lazily create one browser at a time. A stale view may have every method
// and still fail when the client tries to position it or load the first URL.
export function* openSteamViews(router: SteamUI, preferred?: View): Generator<View> {
  if (preferred) yield preferred;
  const windows = steamWindows(router);
  for (const win of windows) {
    const view = tryView(() => win.CreateBrowserView(overlayName, { bOnlyAllowTrustedPopups: true }));
    if (view) yield view;
  }
  const owners = new Set(windows.map(win => attempt(() => win.BrowserWindow ?? win.m_BrowserWindow)));
  owners.add(window);
  for (const owner of owners) {
    if (!owner) continue;
    const view = tryView(() => nativeView(owner));
    if (view) yield view;
  }
}

// Only needed for video over a running game. An open Quick Access menu already
// keeps the login page visible. Newer Steam bundles no longer export the hook.
export function requestVideoComposition(router: SteamUI) {
  for (const win of steamWindows(router)) {
    const store = attempt(() => win.CompositionStateStore);
    if (!store?.AddMinimumCompositionStateRequest || !store.RemoveMinimumCompositionStateRequest) continue;
    try {
      store.AddMinimumCompositionStateRequest(1, overlayName);
      return () => { attempt(() => store.RemoveMinimumCompositionStateRequest(1, overlayName)); };
    } catch { /* Try the next window or the legacy hook. */ }
  }
  return undefined;
}

// This is a separate Steam page. Never assume it shares the player's session.
export function openSteamLoginPage(router: SteamUI) {
  for (const win of steamWindows(router)) {
    const nav = attempt(() => win.Navigator) ?? attempt(() => win.m_Navigator);
    if (!nav) continue;
    try { nav.ExternalWeb(loginURL); } catch { continue; }
    attempt(() => win.MenuStore.CloseSideMenus());
    return true;
  }
  return false;
}
