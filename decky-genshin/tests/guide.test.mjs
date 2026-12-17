import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";

// Exercise the controller with fake Steam input, tiles, time and Decky RPC.
// Nothing here can talk to an X display or launch a real plugin.
const source = readFileSync(new URL("../src/guide.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, {compilerOptions: {
  target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS,
}}).outputText;
const flush = () => new Promise(resolve => setImmediate(resolve));

function harness(initial = {}) {
  const steam = { MainRunningApp: { appid: 801, display_name: "原神 (国服官服)" } };
  const frames = [], loads = [], saved = [], trackers = [];
  let tick, input;
  const rpc = {
    get_progress: async () => initial,
    save_progress: async state => { saved.push(state); },
    hide_overlay: async () => { frames.push("hidden"); },
    show_overlay: async png => { frames.push(png); return {ok: true}; },
    heartbeat: async () => true,
  };
  const mods = {
    "@decky/api": { callable: name => (...args) => rpc[name](...args) },
    "@decky/ui": { Router: steam },
    "./routes": routes,
    "./vision": vision,
    "./tracking": {
      Tracking: class {
        constructor(crop, permitted, output, fail) {
          Object.assign(this,{crop,permitted,output,fail});
          trackers.push(this);
        }
        start(route) { this.route = route; }
        close() { this.closed = true; }
        recalibrate(crop) { this.crop = crop; }
      }
    },
    "./hud": {
      paint: (route,p,tiles) => "data:image/png;base64," + [route.id,p.index,tiles.length].join("/"),
      mapImages: () => new Promise(resolve => loads.push(resolve)),
    },
  };
  const exports = {};
  const Input = { RegisterForControllerInputMessages(cb) {
    input = cb;
    return { unregister() { input = undefined; } };
  }};
  vm.runInNewContext(js, {require: id => mods[id], exports, window: {SteamClient: {Input}},
    setInterval(fn) { tick = fn; return 1; }, clearInterval() { tick = undefined; },
  });
  return { guide:new exports.Guide(), steam, frames, loads, saved, rpc, trackers,
    tick: () => tick?.(), button: (key,down) => input?.(0,key,down) };
}

test("offline frame is immediate, late tiles are ignored, QAM close keeps HUD until game exit", async () => {
  const h = harness({ enabled:true });
  await h.guide.start();
  const unsub = h.guide.subscribe(() => {});
  await flush();
  assert.deepEqual(h.frames, ["knights/0/0"]);
  h.guide.move("collect");
  await flush();
  h.loads[1]([{}]);
  await flush();
  h.loads[0]([{}]);
  await flush();
  assert.deepEqual(h.frames, ["knights/0/0","knights/1/0","knights/1/1"]);
  unsub();
  assert.equal(h.guide.showing,true);
  h.steam.MainRunningApp = undefined;
  h.tick();
  await flush();
  assert.equal(h.frames.at(-1),"hidden");
  assert.equal(h.guide.showing,false);
  assert.equal(h.saved.at(-1).progress.knights.collected[0],2118);
  h.guide.close();
});

test("capture needs a new user action per game, never persists and stops before switching apps", async () => {
  const h = harness({enabled:true,tracking:true});
  await h.guide.start();
  await flush();
  assert.equal(h.trackers.length,0);
  h.guide.setTracking(true);
  const first = h.trackers[0];
  assert.ok(first.permitted());
  h.guide.move("next");
  await flush();
  assert.equal(h.trackers.length,1);
  assert.equal("tracking" in h.saved[0],false);
  h.steam.MainRunningApp = {appid: 909, display_name: "Genshin Impact"};
  assert.equal(first.permitted(),false);
  h.tick();
  assert.ok(first.closed);
  assert.equal(h.guide.tracking,false);
  assert.equal(h.trackers.length,1);
  h.guide.setTracking(true);
  h.guide.configure({online:false});
  assert.ok(h.trackers[1].closed);
  h.guide.setTracking(true);
  assert.equal(h.trackers.length,2);
  h.guide.close();
});

test("default off, explicit binding, offline mode, a held button advances only once", async () => {
  const h = harness({online:false});
  h.steam.MainRunningApp = { appid:1200, display_name:"My shortcut" };
  await h.guide.start();
  h.guide.configure({ enabled:true, buttons:true });
  await flush();
  assert.equal(h.frames.length,0);
  h.guide.configure({binding:1200});
  await flush();
  assert.equal(h.frames.length,1);
  h.button(33,true); h.button(33,true); h.button(33,false);
  assert.equal(h.guide.progress.index,1);
  h.button(32,true); h.button(32,false);
  assert.equal(h.guide.progress.index,0);
  assert.equal(h.loads.length,0);
  h.guide.configure({ enabled:false });
  h.button(33,true);
  await flush();
  assert.equal(h.guide.progress.index,0);
  assert.equal(h.frames.at(-1),"hidden");
  h.guide.close();
});

test("a failed progress read cannot replace previous progress with defaults", async () => {
  const h = harness();
  h.rpc.get_progress = async () => { throw Error("read failed"); };
  await h.guide.start();
  assert.equal(h.guide.ready,false);
  assert.equal(h.saved.length,0);
  h.rpc.get_progress = async () => ({progress:{knights:{index:2,collected:[2118]}}});
  await h.guide.start();
  assert.equal(h.guide.progress.index,2);
  assert.equal(h.guide.progress.collected.length,1);
  h.guide.close();
});

test("a reclaimed overlay is restored once, without an endless restart loop", async () => {
  const h = harness({enabled:true, online:false});
  h.rpc.heartbeat = async () => false;
  await h.guide.start();
  await flush();
  h.guide.lastBeat = 0;
  h.tick();
  await flush();
  assert.equal(h.frames.length,2);
  assert.equal(h.guide.showing,true);
  h.guide.lastBeat = 0;
  h.tick();
  await flush();
  assert.equal(h.frames.length,2);
  assert.equal(h.guide.showing,false);
  assert.ok(h.guide.error);
  h.guide.close();
});
