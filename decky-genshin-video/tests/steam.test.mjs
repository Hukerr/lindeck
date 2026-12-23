import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { VideoGuide } from "../src/guide.ts";
import { loginURL } from "../src/login.ts";
import * as steam from "../src/steam.ts";

// Exercise the actual Decky entry point. A fake Host.openViews would hide an
// accidental dependency on a Steam React hook before creating the browser.
const entry = ts.transpileModule(readFileSync(new URL("../src/index.tsx", import.meta.url), "utf8"), {
  fileName: "index.tsx", compilerOptions: {
    target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX,
  },
}).outputText;
const catalog = [{ bvid: "BV1cE4m197fY", parts: [{ page: 1, cid: 101, duration: 60 }] }];

function makeView() {
  const events = new Map();
  const view = {
    events, loads: [], destroyed: 0,
    GetBrowser: () => popup,
    LoadURL: url => view.loads.push(url),
    Destroy() { this.destroyed++; },
  };
  const popup = {
    on: (event, callback) => events.set(event, callback),
    off: (event, callback) => { if (events.get(event) === callback) events.delete(event); },
    LoadURL: view.LoadURL,
    SetBounds: (...bounds) => { view.bounds = bounds; },
    SetVisible: visible => { view.visible = visible; },
  };
  return view;
}

async function plugin({ router, main = {}, legacyHook } = {}) {
  const ui = { MainRunningApp: { appid: 81, display_name: "原神" }, WindowStore: { GamepadUIMainWindowInstance: main } };
  const components = new Map();
  const win = globalThis.window = {
    innerWidth: 1280, innerHeight: 800, SteamUIStore: ui,
    setInterval(fn) { win.tick = fn; return 1; }, clearInterval() { delete win.tick; },
  };
  const mods = {
    react: { Component: class {} }, "react/jsx-runtime": { jsx: (type, props) => ({ type, props }) },
    "react-icons/fa": {}, "./Panel": {}, "./catalog.json": { default: catalog },
    "./guide.ts": { VideoGuide }, "./steam.ts": steam,
    "@decky/ui": { Router: router, findModuleExport: () => legacyHook, staticClasses: {} },
    "@decky/api": {
      definePlugin: init => init, callable: () => async () => null,
      routerHook: {
        addGlobalComponent: (name, fn) => components.set(name, fn),
        removeGlobalComponent: name => components.delete(name),
      },
    },
  };
  const exports = {};
  vm.runInNewContext(entry, { window: win, exports, require: name => mods[name] });
  const instance = exports.default();
  const guide = instance.content.props.guide;
  await new Promise(resolve => setImmediate(resolve));
  guide.setPanel(true);
  return { guide, ui, win, components, unload: instance.onDismount };
}

test("login opens without the composition hook, keeps the same browser and stops panel-only playback on close", async () => {
  const view = makeView();
  const { guide, win } = await plugin({ main: { CreateBrowserView(name, options) {
    assert.equal(name, steam.overlayName);
    assert.equal(options.bOnlyAllowTrustedPopups, true);
    return view;
  } } });
  guide.beginLogin();
  assert.equal(guide.error, "");
  assert.deepEqual(view.loads, [loginURL]);
  assert.ok(view.visible && guide.signingIn && !guide.panelOnly);
  view.events.get("finished-request")("https://www.bilibili.com/");
  assert.ok(guide.play(guide.selected));
  assert.equal(new URL(view.loads.at(-1)).origin, "https://player.bilibili.com");
  assert.equal(guide.panelOnly, true);
  win.tick();
  view.events.get("set-title")("LDGV:101:1:playing:21:0:720:signed");
  guide.setPanel(false);
  assert.equal(guide.state.positions[101], 21);
  assert.ok(!view.visible && !view.events.size && !win.tick && !guide.current);
  assert.equal(view.destroyed, 1);
});

test("the active gamepad window replaces a stale main window, composition belongs only to visible video", async () => {
  const calls = [];
  const bad = makeView();
  delete bad.GetBrowser().SetVisible;
  const { guide, ui, win, unload } = await plugin({ main: { CreateBrowserView: () => bad } });
  const view = makeView();
  ui.GetFocusedWindowInstance = () => ({
    IsGamepadUIWindow: () => true, CreateBrowserView: () => view,
    CompositionStateStore: {
      AddMinimumCompositionStateRequest: (...args) => calls.push(["add", ...args]),
      RemoveMinimumCompositionStateRequest: (...args) => calls.push(["remove", ...args]),
    },
  });
  guide.beginLogin();
  assert.equal(bad.destroyed, 1);
  assert.deepEqual(view.loads, [loginURL]);
  assert.deepEqual(calls, []);
  guide.finishLogin();
  assert.ok(guide.play(guide.selected) && !guide.panelOnly);
  guide.setPanel(false);
  win.tick();
  view.events.get("set-title")("LDGV:101:1:playing:17:0");
  guide.action("hide");
  guide.action("hide");
  unload();
  assert.equal(view.destroyed, 1);
  assert.deepEqual(calls, ["add", "remove", "add", "remove"].map(action => [action, 1, steam.overlayName]));
});

test("native BrowserView fallback attaches to the Steam window, reuses login and destroys the exact popup", async () => {
  for (const id of [17, Promise.resolve(17)]) {
    const view = makeView();
    let options, destroyed;
    const owner = { SteamClient: { Browser: { GetBrowserID: () => id } } };
    const { guide, win, unload } = await plugin({ main: {
      BrowserWindow: owner, CreateBrowserView() { throw Error("no wrapper"); },
    } });
    win.SteamClient = { BrowserView: {
      Create(o) { options = o; return view.GetBrowser(); }, Destroy(popup) { destroyed = popup; },
    } };
    guide.beginLogin();
    assert.equal(options.bOnlyAllowTrustedPopups, true);
    assert.equal(options.parentPopupBrowserID, typeof id === "number" ? id : undefined);
    assert.equal(view.loads[0], loginURL);
    guide.finishLogin();
    assert.ok(guide.play(guide.selected));
    win.tick();
    view.events.get("set-title")("LDGV:101:1:paused:15:0:360:guest");
    assert.equal(guide.time, 15);
    unload();
    assert.equal(destroyed, view.GetBrowser());
    assert.ok(!view.events.size && !view.visible);
  }
});

test("the window list can supply both login routes without ever opening them on a desktop window", async () => {
  const { ui, guide, unload } = await plugin();
  const calls = [];
  const view = makeView();
  const desktop = {
    IsGamepadUIWindow: () => false,
    CreateBrowserView: () => { calls.push("desktop"); return makeView(); },
    Navigator: { ExternalWeb: () => calls.push("desktop-web") },
  };
  const gamepad = {
    IsGamepadUIWindow: () => true,
    CreateBrowserView: () => { calls.push("gamepad"); return view; },
    Navigator: { ExternalWeb: url => calls.push(url) },
  };
  ui.GetFocusedWindowInstance = () => { throw Error("no focus"); };
  ui.WindowStore = { SteamUIWindows: [desktop, gamepad, gamepad] };
  guide.beginLogin();
  assert.deepEqual(calls, ["gamepad"]);
  assert.deepEqual(view.loads, [loginURL]);
  guide.openLoginPage();
  assert.deepEqual(calls, ["gamepad", loginURL]);
  assert.equal(view.destroyed, 1);
  unload();
});

test("stale Steam UI getters still allow a live Decky router to open login and the fallback page", async () => {
  const view = makeView();
  const calls = [];
  const main = {
    CreateBrowserView: () => view,
    get Navigator() { throw Error("window replaced"); },
    m_Navigator: { ExternalWeb: url => calls.push(url) },
  };
  const router = { WindowStore: { GamepadUIMainWindowInstance: main } };
  const { guide, win, unload } = await plugin({ router });
  Object.defineProperty(win, "SteamUIStore", { get() { throw Error("Steam UI reloading"); } });
  guide.beginLogin();
  assert.deepEqual(view.loads, [loginURL]);
  guide.openLoginPage();
  assert.deepEqual(calls, [loginURL]);
  unload();
});

test("unsupported focus or user activation cannot block login, playback or a focus change", async () => {
  const view = makeView();
  const popup = view.GetBrowser();
  popup.SetFocus = popup.NotifyUserActivation = () => { throw Error("unsupported"); };
  let created = 0;
  const { guide, win, unload } = await plugin({ main: { CreateBrowserView: () => { created++; return view; } } });
  guide.beginLogin();
  assert.ok(guide.signingIn && view.visible);
  assert.deepEqual(view.loads, [loginURL]);
  guide.finishLogin();
  assert.ok(guide.play(guide.selected));
  assert.equal(created, 1);
  view.events.get("focus-changed")(true);
  win.tick();
  view.events.get("set-title")("LDGV:101:1:playing:18:0:720:signed");
  assert.equal(guide.time, 18);
  assert.equal(guide.access, "signed");
  unload();
  assert.equal(view.destroyed, 1);
});

test("failed window initialization releases callbacks and tries the native browser exactly once", async () => {
  for (const fail of ["bounds", "visible", "url"]) {
    const old = makeView(), next = makeView();
    const { guide, win, unload } = await plugin({ main: { CreateBrowserView: () => old } });
    let stale, created = 0;
    function reject() {
      stale ??= old.events.get("finished-request");
      throw Error("stale window");
    }
    if (fail === "bounds") old.GetBrowser().SetBounds = reject;
    if (fail === "visible") old.GetBrowser().SetVisible = reject;
    if (fail === "url") old.LoadURL = reject;
    win.SteamClient = { BrowserView: {
      Create() { created++; assert.equal(old.destroyed, 1); return next.GetBrowser(); },
      Destroy() { next.Destroy(); },
    } };
    guide.beginLogin();
    stale("https://www.bilibili.com/");
    assert.ok(guide.signingIn && next.visible && !guide.error && !guide.offerLoginPage);
    assert.deepEqual(next.loads, [loginURL]);
    assert.deepEqual(next.bounds, [8, 95, 770, 610]);
    guide.finishLogin();
    assert.ok(guide.play(guide.selected));
    assert.equal(created, 1);
    unload();
    assert.equal(old.destroyed, 1);
    assert.equal(next.destroyed, 1);
    assert.ok(!old.events.size && !next.events.size);
  }
});

test("a login window lost at resume is replaced without resetting the chapter, time or pause state", async () => {
  const first = makeView(), login = makeView(), replacement = makeView();
  const views = [first, login, replacement];
  const { guide, win, unload } = await plugin({ main: { CreateBrowserView: () => views.shift() } });
  assert.ok(guide.play(guide.selected));
  win.tick();
  first.events.get("set-title")("LDGV:101:1:paused:33:0:360:guest");
  guide.beginLogin();
  assert.deepEqual(login.loads, [loginURL]);
  login.LoadURL = () => { throw Error("expired while scanning"); };
  login.events.get("finished-request")("https://www.bilibili.com/");
  assert.equal(login.destroyed, 1);
  assert.equal(first.destroyed, 1);
  assert.ok(guide.current && !guide.error && !login.events.size && replacement.visible);
  const url = new URL(replacement.loads[0]);
  assert.equal(url.searchParams.get("t"), "33");
  assert.equal(url.searchParams.get("cid"), "101");
  assert.equal(url.searchParams.get("autoplay"), "0");
  assert.equal(guide.access, "unknown");
  unload();
  assert.equal(replacement.destroyed, 1);
});

test("a missing browser, a failed initialization and a blank page all allow explicit Steam web login", async () => {
  for (const issue of ["missing", "init", "blank", "network"]) {
    const view = makeView();
    const calls = [];
    const main = {
      m_Navigator: { ExternalWeb: url => calls.push(url) },
      MenuStore: { CloseSideMenus: () => calls.push("close") },
    };
    if (issue !== "missing") main.CreateBrowserView = () => view;
    if (issue === "init") view.GetBrowser().SetBounds = () => { throw Error("cannot place"); };
    const { guide, unload } = await plugin({ main });
    guide.beginLogin();
    if (issue === "network") view.events.get("load-error")(-105, loginURL);
    if (issue === "blank") assert.ok(guide.signingIn);
    else {
      assert.equal(guide.offerLoginPage, true);
      assert.match(guide.error, { missing: /创建/, init: /初始化/, network: /加载/ }[issue]);
    }
    assert.deepEqual(calls, []);
    guide.openLoginPage();
    guide.openLoginPage();
    assert.deepEqual(calls, [loginURL, "close"]);
    assert.ok(!guide.signingIn && !guide.current && !guide.offerLoginPage && !guide.error);
    assert.equal(guide.access, "unknown");
    assert.equal(view.destroyed, issue === "missing" ? 0 : 1);
    assert.ok(!view.events.size && !view.visible);
    unload();
  }
});

test("unavailable Steam web login can be retried after a window replacement, with legacy composition on play", async () => {
  const router = { WindowStore: {} };
  const { guide, components, unload } = await plugin({ router, legacyHook() {} });
  guide.beginLogin();
  guide.openLoginPage();
  assert.match(guide.error, /网页也无法打开/);
  const view = makeView();
  router.WindowStore.GamepadUIMainWindowInstance = { CreateBrowserView: () => view };
  guide.beginLogin();
  assert.ok(guide.signingIn && !guide.offerLoginPage && !guide.error);
  assert.equal(components.size, 0);
  guide.finishLogin();
  assert.ok(guide.play(guide.selected));
  assert.ok(!guide.panelOnly && components.has(steam.overlayName));
  unload();
  assert.equal(components.size, 0);
});
