import test from "node:test";
import assert from "node:assert/strict";
import { VideoGuide } from "../src/guide.ts";
import { defaults } from "../src/model.ts";
import { loginURL } from "../src/login.ts";

const flush = () => new Promise(resolve => setImmediate(resolve));
const series = { bvid: "BV1cE4m197fY", name: "蒙德", region: "蒙德", parts: [1, 2, 3].map(page => ({
  page, cid: 100 + page, duration: 60, title: String(page), cues: [],
})) };

async function harness(initial = null, write) {
  const context = { views: [], saves: [], game: { id: 81, name: "原神" }, menu: false };
  globalThis.window = {
    innerWidth: 1280, innerHeight: 800,
    setInterval: fn => { context.tick = fn; return 1; },
    clearInterval: () => { context.tick = undefined; },
  };
  const host = {
    read: async () => initial,
    write: write ?? (async value => context.saves.push(structuredClone(value))),
    game: () => context.game,
    menuOpen: () => context.menu,
    requestComposition() { return () => {}; },
    openLoginPage() { return false; },
    listen(handler) {
      context.input = handler;
      return { unregister() { context.input = undefined; } };
    },
    *openViews(preferred) {
      if (preferred) yield preferred;
      const events = new Map();
      const commands = [];
      const view = {
        commands, events,
        GetBrowser: () => ({
          SetFocus: value => assert.equal(value, false),
          SetBounds: (...bounds) => { view.bounds = bounds; },
          SetVisible: visible => { view.visible = visible; },
          on: (name, callback) => events.set(name, callback),
          off(name, callback) { assert.equal(events.get(name), callback); events.delete(name); },
          LoadURL(url) { commands.push(JSON.parse(url.match(/\((\{[^\n]+\})\)$/)[1])); },
        }),
        LoadURL(url) {
          this.url = url;
          this.query = new URL(url).searchParams;
          this.loads = (this.loads ?? 0) + 1;
        },
        Destroy() { this.destroyed = true; },
        report(value) { events.get("set-title")(`LDGV:${this.query.get("cid")}:${commands.length}:${value}`); },
      };
      context.views.push(view);
      yield view;
    },
  };
  const guide = new VideoGuide([series], host);
  await guide.start();
  context.guide = guide;
  return context;
}

test("only explicit play creates a view, browsing is independent and menu unmount does not stop it", async () => {
  const state = { ...defaults(), positions: { 102: 18 }, last: 102 };
  const h = await harness(state);
  const g = h.guide;
  assert.equal(g.selected.part.cid, 102);
  assert.equal(h.tick, undefined);
  g.setPanel(true);
  assert.equal(h.views.length, 0);
  assert.ok(g.play(g.selected));
  const v = h.views[0];
  assert.equal(v.query.get("t"), "18");
  assert.ok(v.bounds[0] < 100);
  g.select(103);
  assert.equal(g.current.part.cid, 102);
  g.setPanel(false);
  assert.ok(v.visible && v.bounds[0] > 600);
  h.tick();
  v.report("playing:21:0");
  h.tick();
  v.report("buffering:21:0");
  assert.equal(g.time, 21);
  assert.equal(g.selected.part.cid, 103);
  g.stop();
  await flush();
  assert.equal(h.saves.at(-1).positions[102], 21);
  assert.equal(h.saves.at(-1).last, 102);
  assert.ok(v.destroyed && !v.visible && !v.events.size && !h.tick);
});

test("rear buttons require opt-in, release and game focus, hiding pauses, exit cleans up", async () => {
  const h = await harness();
  const g = h.guide;
  g.play(g.selected);
  const v = h.views[0];
  assert.equal(h.input, undefined);
  g.configure({ buttons: true });
  h.tick();
  v.report("playing:37:0");
  const press = code => { h.input(0, code, true); h.input(0, code, false); };
  h.menu = true;
  press(44);
  h.menu = false;
  g.setPanel(true);
  press(45);
  g.setPanel(false);
  h.input(0, 44, true);
  h.input(0, 44, true);
  h.input(0, 44, false);
  press(45);
  press(32);
  press(33);
  assert.equal(v.visible, false);
  press(44);
  press(33);
  assert.ok(v.visible);
  assert.deepEqual(v.commands.map(x => x.command), ["poll", "back", "ahead", "toggle", "pause", "play"]);
  h.game = { id: 82, name: "Other game" };
  press(32);
  assert.equal(v.commands.length, 6);
  h.tick();
  assert.ok(!h.tick && !h.input && v.destroyed);
  assert.equal(g.play(g.selected), false);
  g.bind(81);
  assert.equal(g.recognized, false);
  g.bind(82);
  assert.ok(g.play(g.selected));
  g.close();
  assert.ok(!h.tick && !h.input && h.views[1].destroyed);
});

test("manual completion, stale events, end of part and end of series", async () => {
  const h = await harness();
  const g = h.guide;
  g.configure({ autoNext: true });
  g.play(g.selected);
  g.mark(g.current);
  const old = h.views[0].events.get("set-title");
  h.tick();
  h.views[0].report("ended:59:0");
  assert.equal(g.current.part.page, 2);
  assert.ok(h.views[0].destroyed);
  old("LDGV:101:2:playing:45:0");
  assert.equal(g.time, 0);
  h.tick();
  h.views[1].report("ended:60:0");
  assert.equal(g.current.part.page, 3);
  h.tick();
  h.views[2].report("ended:60:0");
  assert.equal(g.current, undefined);
  assert.deepEqual(g.state.completed, [101]);
  assert.equal(h.views.length, 3);
  assert.equal(h.tick, undefined);
});

test("no fabricated progress on load failure, and damaged saves are not overwritten", async () => {
  const h = await harness({ ...defaults(), positions: { 102: 33 }, last: 102 });
  h.guide.play(h.guide.selected, 0);
  h.views[0].events.get("load-error")(-105, "https://player.bilibili.com/player.html");
  assert.ok(h.guide.error.includes("B 站") && h.views[0].destroyed);
  assert.equal(h.guide.state.positions[102], 33);
  const broken = await harness({ positions: "oops" });
  assert.ok(broken.guide.saveError);
  broken.guide.configure({ speed: 0.75 });
  broken.guide.play(broken.guide.selected);
  broken.tick();
  broken.views[0].report("paused:24:1");
  broken.guide.close();
  assert.equal(broken.saves.length, 0);
});

test("login before play keeps the same browser, requires explicit play and never stores credentials", async () => {
  const h = await harness();
  const g = h.guide;
  g.beginLogin();
  assert.equal(h.views.length, 0);
  g.setPanel(true);
  g.beginLogin();
  const v = h.views[0];
  assert.equal(v.url, loginURL);
  assert.equal(new URL(v.url).origin, "https://passport.bilibili.com");
  assert.equal(v.query.get("gourl"), "https://www.bilibili.com/");
  assert.ok(v.visible && g.signingIn && !g.current);
  assert.ok(v.bounds[2] >= 400 && v.bounds[3] >= 450 && v.bounds[0] + v.bounds[2] < 920);
  const finished = v.events.get("finished-request");
  for (const url of ["bad", "http://www.bilibili.com/", "https://www.bilibili.com.example.com/",
    "https://www.bilibili.com/video/", loginURL]) finished(url);
  h.tick();
  g.refreshLogin();
  assert.equal(v.loads, 2);
  assert.equal(g.play(g.selected), false);
  assert.ok(g.signingIn && !h.input && !v.commands.length);
  finished("https://www.bilibili.com/?from=login");
  assert.equal(g.access, "unknown");
  assert.equal(v.url, "about:blank");
  assert.ok(!g.signingIn && !g.current && !v.destroyed && !v.visible && !v.events.size);
  g.select(103);
  g.play(g.selected);
  assert.equal(h.views.length, 1);
  assert.equal(v.query.get("cid"), "103");
  finished("https://www.bilibili.com/");
  h.tick();
  v.report("playing:11:0:720:signed");
  assert.equal(g.access, "signed");
  assert.equal(g.height, 720);
  g.stop();
  await flush();
  assert.deepEqual(h.saves.at(-1), { ...defaults(), last: 103, positions: { 103: 11 } });
  assert.ok(v.destroyed && !v.visible && !v.events.size);
});

test("signing in mid-part preserves the exact chapter, time and pause state, suspends input and ignores stale events", async () => {
  for (const phase of ["paused", "playing"]) {
    const h = await harness();
    const g = h.guide;
    g.setPanel(true);
    g.configure({ buttons: true, quality: "full" });
    g.play(g.selected);
    const first = h.views[0];
    const old = first.events.get("set-title");
    h.tick();
    first.report(phase + ":34:0:360:guest");
    assert.equal(g.access, "guest");
    assert.equal(g.height, 360);
    g.select(103);
    g.beginLogin();
    assert.ok(first.destroyed && !h.input && !g.current && g.signingIn);
    const login = h.views[1];
    h.tick();
    assert.deepEqual(login.commands, []);
    old("LDGV:101:2:ended:60:1");
    g.finishLogin();
    assert.equal(h.views.length, 2);
    assert.equal(login.query.get("cid"), "101");
    assert.equal(login.query.get("t"), "34");
    assert.equal(login.query.get("autoplay"), phase === "paused" ? "0" : "1");
    assert.ok(!g.signingIn && h.input && !login.events.has("finished-request"));
    h.tick();
    assert.equal(login.commands[0].command, phase === "paused" ? "pause" : "poll");
    login.report(phase + ":34:0:1080:signed");
    assert.equal(g.height, 1080);
    assert.equal(g.phase, phase);
    assert.equal(g.time, 34);
    g.configure({ quality: "sd" });
    assert.equal(login.commands.at(-1).quality, "sd");
    g.close();
    assert.ok(!h.tick && !h.input && login.destroyed);
  }
});

test("closing the login page, changing games or failing to load never leaves a QR code or loses progress", async () => {
  for (const reason of ["close", "change", "stop", "error", "idle"]) {
    const h = await harness({ ...defaults(), positions: { 101: 11 }, last: 101 });
    const g = h.guide;
    g.setPanel(true);
    if (reason !== "idle") {
      g.play(g.selected);
      h.tick();
      h.views[0].report("playing:23:0:360:guest");
    }
    g.beginLogin();
    const v = h.views.at(-1);
    const stale = v.events.get("finished-request");
    if (reason === "change") {
      h.game = { id: 82, name: "Different" };
      h.tick();
    } else if (reason === "error") {
      v.events.get("load-error")(-105, loginURL);
      assert.ok(g.error.includes("登录页"));
    } else if (reason === "stop") g.stop();
    else {
      if (reason === "idle") g.finishLogin();
      g.setPanel(false);
    }
    stale("https://www.bilibili.com/");
    assert.ok(!g.signingIn && !g.current && !v.visible && !v.events.size && v.destroyed);
    assert.equal(g.state.positions[101], reason === "idle" ? 11 : 23);
    g.close();
  }
});

test("slow writes serialize and a final snapshot includes the most recent changes", async () => {
  let unblock;
  const records = [];
  const h = await harness(null, async data => {
    records.push(data);
    if (records.length === 1) await new Promise(resolve => { unblock = resolve; });
  });
  h.guide.play(h.guide.selected);
  h.tick();
  h.views[0].report("playing:3:0");
  h.tick();
  h.views[0].report("paused:37:0");
  h.guide.configure({ speed: 0.75 });
  h.guide.close();
  assert.equal(records.length, 1);
  assert.equal(records[0].positions[101], 3);
  unblock();
  await flush();
  assert.equal(records.length, 2);
  assert.equal(records[1].positions[101], 37);
  assert.equal(records[1].settings.speed, 0.75);
});
