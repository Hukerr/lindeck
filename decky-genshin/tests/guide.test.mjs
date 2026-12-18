import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import * as journey from "../src/journey.ts";
import * as backkeys from "../src/backkeys.ts";
import * as checkpoints from "../src/checkpoints.ts";
import { buildPlans } from "../src/planner.ts";
import { guidedPlan } from "../src/courses.ts";

// Exercise the controller with fake Steam input, tiles, time and Decky RPC.
// Nothing here can talk to an X display or launch a real plugin.
const source = readFileSync(new URL("../src/guide.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, {compilerOptions: {
  target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS,
}}).outputText;
const flush = () => new Promise(resolve => setImmediate(resolve));

function harness(initial = {}, plans = []) {
  const steam = { MainRunningApp: { appid: 801, display_name: "原神 (国服官服)" } };
  const frames = [], loads = [], saved = [], trackers = [], permissions = [], localReads = [], positions=[];
  let tick, input;
  const rpc = {
    get_progress: async () => initial,
    save_progress: async state => { saved.push(state); },
    hide_overlay: async () => { frames.push("hidden"); },
    show_overlay: async (png,position) => { frames.push(png); positions.push(position); return {ok: true}; },
    heartbeat: async () => true,
  };
  const mods = {
    "@decky/api": { callable: name => (...args) => rpc[name](...args) },
    "@decky/ui": { Router: steam },
    "./routes": routes,
    "./journey": journey,
    "./backkeys": backkeys,
    "./checkpoints": checkpoints,
    "./vision": vision,
    "./tracking": {
      Tracking: class {
        constructor(crop, permitted, output, fail, pending,online) {
          Object.assign(this,{crop,permitted,output,fail,pending,online});
          trackers.push(this);
        }
        start(route) { this.route = route; }
        focus(point,_from,next) { this.focused = point; this.next=next; }
        close() { this.closed = true; }
        recalibrate(crop) { this.crop = crop; }
      }
    },
    "./hud": {
      paint: (route,p,tiles) => "data:image/png;base64," + [route.id,p.index,tiles.length].join("/"),
      setMapOnline: async allowed => {permissions.push(allowed);return true;},
      mapImages: (_r,_i,_p,online) => new Promise(resolve => (online ? loads : localReads).push(resolve)),
    },
  };
  const exports = {};
  const Input = { RegisterForControllerInputMessages(cb) {
    input = cb;
    return { unregister() { input = undefined; } };
  }};
  let now = 100000;
  vm.runInNewContext(js, {require: id => mods[id], exports, Date:{now:()=>now}, window: {SteamClient: {Input}},
    setInterval(fn) { tick = fn; return 1; }, clearInterval() { tick = undefined; },
  });
  return { guide:new exports.Guide(plans), steam, frames, loads, saved, rpc, trackers, permissions, localReads, positions,
    clock: t => { now = t; },
    tick: () => tick?.(), button: (key,down,controller=0) => input?.(controller,key,down) };
}

function capeGuide() {
  const data=name=>JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
  const plans=buildPlans(data("atlas"));
  return [...plans,guidedPlan(plans,"蒙德",data("cape"))];
}

test("a guided detour survives menu, game exit, reload and switching between modes",async()=>{
  const plans=capeGuide(), course=plans.at(-1);
  const h=harness({},plans);
  await h.guide.start();
  assert.equal(h.guide.route.id,course.id);
  h.guide.move(8);
  h.guide.begin(true);
  await flush();
  const tracker=h.trackers[0];
  assert.equal(h.guide.nearby,false);
  assert.equal(tracker.focused.name,"第二次升空");
  const sample=async (x,y,time)=>{
    for(let i=0;i<3;i++) {
      h.clock(time+400*i);
      await tracker.output({fix:{x,y,score:.91,span:119,margin:.12},heading:30,status:"ok"});
    }
  };
  h.guide.setPanelOpen(true);
  await sample(1339,783,101000);
  assert.equal(h.guide.checkpoint.index,0);
  h.guide.setPanelOpen(false);
  await sample(1339,783,102000);
  assert.equal(h.guide.checkpoint.index,1);
  assert.equal(tracker.focused.mode,"portal");
  await sample(500,100,104000);
  assert.ok(h.guide.checkpoint.frozen);
  assert.equal(h.guide.checkpoint.last.x,1339);
  assert.equal(h.guide.progress.visited.length,0);
  h.steam.MainRunningApp=undefined;
  h.tick();
  await flush();
  h.guide.close();
  const saved=JSON.parse(JSON.stringify(h.saved.at(-1)));
  assert.equal(saved.checkpoints.latest[0].via,1);
  assert.equal(saved.checkpoints.latest[0].x,1339);
  assert.ok(!JSON.stringify(saved).includes("heading"));
  const r=harness(saved,plans);
  await r.guide.start();
  assert.equal(r.trackers.length,0);
  assert.equal(r.guide.progress.index,8);
  assert.equal(r.guide.checkpoint.via.mode,"portal");
  const entry=r.guide.bookmarks[0].mark;
  r.guide.configure({route:plans[0].id});
  r.guide.restoreBookmark(entry);
  assert.equal(r.guide.checkpoint.index,1);
  r.guide.shiftAction(1);
  assert.equal(r.guide.checkpoint.via,null);
  assert.equal(r.guide.progress.collected.length,0);
  r.guide.move("collect");
  assert.equal(r.guide.progress.index,9);
  assert.deepEqual(r.guide.progress.collected,[3665]);
  r.guide.restoreBookmark(entry);
  assert.equal(r.guide.progress.index,9,"ignore stale copies superseded by a newer bookmark");
  const current=r.guide.bookmarks.find(b=>b.mark.id===3665 && b.mark.via===1);
  r.guide.restoreBookmark(current.mark);
  assert.equal(r.guide.progress.index,8);
  assert.equal(r.guide.checkpoint.via.mode,"portal");
  assert.deepEqual(r.guide.progress.collected,[3665]);
  r.guide.close();
});

test("manual actions, back keys, guarded locations and optional automatic visits stay distinct",async()=>{
  const plans=capeGuide();
  const h=harness({auto:false,buttons:true,dwell:3},plans);
  await h.guide.start();
  h.guide.begin();
  await flush();
  const tracker=h.trackers[0];
  const observe=async (p,start)=>{
    for(let i=0;i<14;i++) {
      h.clock(start+i*400);
      await tracker.output({fix:{x:p.x,y:p.y,score:.92,span:119,margin:.16},heading:10,status:"ok"});
    }
  };
  await observe(tracker.focused,100000);
  assert.equal(h.guide.checkpoint.index,0);
  h.button(33,true); h.button(33,false);
  assert.equal(h.guide.checkpoint.index,1);
  assert.equal(h.guide.progress.collected.length,0);
  h.button(32,true); h.button(32,false);
  assert.equal(h.guide.checkpoint.index,0);
  h.guide.move(6);
  h.guide.configure({auto:true});
  h.guide.togglePause();
  await observe(tracker.focused,109000);
  assert.equal(h.guide.checkpoint.index,0);
  h.guide.togglePause();
  await observe(tracker.focused,116000);
  assert.equal(h.guide.checkpoint.index,1);
  await observe(tracker.focused,123000);
  assert.equal(h.guide.progress.index,6);
  assert.equal(h.guide.progress.countdown,undefined);
  h.guide.configure({careful:false});
  await observe(tracker.focused,130000);
  assert.equal(h.guide.progress.index,7);
  assert.deepEqual(h.guide.progress.visited,[5016]);
  assert.deepEqual(h.guide.progress.collected,[]);
  h.guide.move("review");
  h.guide.move("review");
  assert.equal(h.guide.progress.index,7);
  h.guide.move("reset");
  assert.equal(h.guide.bookmarks.length,1);
  assert.equal(h.guide.checkpoint.index,0);
  assert.equal(h.guide.checkpoint.last.x,undefined);
  h.guide.close();
});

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
  assert.equal(h.saved.at(-1).ledger.confirmed[0],2118);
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
  assert.equal(h.trackers.length,3);
  assert.equal(h.trackers[2].online,false);
  assert.deepEqual(h.permissions,[true,false]);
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
  assert.ok(h.localReads.length>0);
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

test("an existing short walk opens on its nationwide route after the upgrade", async () => {
  const plans = buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const old = {route:"knights",progress:{knights:{index:1,collected:[2118]}}};
  const h=harness(old,plans);
  await h.guide.start();
  assert.equal(h.guide.plan.label,"蒙德宝箱一览");
  assert.equal(h.guide.route,h.guide.plan.all);
  assert.equal(h.guide.route.points[h.guide.progress.index].id,2082);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  assert.equal(h.trackers.length,0);
  h.guide.close();
});

test("lost signal cancels a countdown and confirmed targets are skipped between sections",async()=>{
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const plan=plans.find(p=>p.label==="蒙德宝箱一览");
  const i=plan.sections[0].points.length-1;
  const origin=plan.all.points[i];
  const h=harness({route:plan.id,ledger:{confirmed:[plan.all.points[i+1].id],visited:[],cursor:{[plan.id]:origin.id}},dwell:3},plans);
  await h.guide.start();
  h.guide.begin();
  await flush();
  const t=h.trackers[0];
  const frame={fix:{x:origin.x,y:origin.y,span:119,score:.94,margin:.18},heading:0,status:"ok"};
  for(let j=1;j<=7;j++){h.clock(j*400);await t.output(frame);}
  assert.equal(h.guide.progress.countdown,1);
  await t.output({...frame,fix:null,heading:null});
  assert.equal(h.guide.progress.countdown,undefined);
  h.clock(4000);
  await t.output(frame);
  assert.equal(h.guide.progress.index,i);
  for(let j=11;j<=19;j++){h.clock(j*400);await t.output(frame);}
  assert.equal(h.guide.progress.index,i+2);
  assert.equal(h.guide.progress.visited[0],origin.id);
  assert.equal(t.focused.id,plan.all.points[i+2].id);
  assert.equal(h.trackers.length,1);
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

test("one consent starts HUD and following, moves without QAM, shares IDs and never auto-confirms", async () => {
  const plans = buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const plan = plans.find(p => p.label === "蒙德宝箱一览");
  const h = harness({route:plan.id,dwell:3}, plans);
  await h.guide.start();
  assert.equal(h.guide.route.id,plan.id);
  assert.equal(h.trackers.length,0);
  h.guide.begin();
  await flush();
  assert.equal(h.guide.showing,true);
  assert.equal(h.trackers.length,1);
  const [first,second]=plan.all.points;
  const frame = { fix:{ x:first.x,y:first.y,span:119,score:.91,margin:.17 }, heading:0, status:"ok" };
  const t=h.trackers[0];
  for (let i=1;i<=9;i++) {
    h.clock(i*400);
    await t.output(frame);
  }
  await flush();
  assert.equal(h.guide.progress.index,1);
  assert.equal(t.focused.id,second.id);
  assert.deepEqual(h.guide.progress.visited,[first.id]);
  assert.equal(h.guide.progress.collected.length,0);
  for(let i=10;i<=30;i++) {h.clock(i*400);await t.output(frame);}
  assert.equal(h.guide.progress.index,1);
  assert.equal(h.trackers.length,1);
  h.guide.move("collect");
  h.guide.configure({route:first.sectionId});
  await flush();
  assert.ok(h.guide.progress.collected.includes(second.id));
  assert.ok(h.guide.progress.visited.includes(first.id));
  assert.equal(h.guide.tracking,true);
  h.guide.move("review");
  assert.equal(h.guide.progress.index,0);
  for(let i=31;i<=50;i++) {h.clock(i*400);await h.trackers.at(-1).output(frame);}
  assert.equal(h.guide.progress.index,0);
  const encoded=JSON.stringify(h.saved.at(-1));
  assert.ok(!/heading|fix|margin|tracking|screen_width/.test(encoded));
  h.guide.close();
});

async function readyWalk(nearby=false) {
  const h=harness({online:false,buttons:true,dwell:3});
  await h.guide.start();
  h.guide.begin(nearby);
  await flush();
  let time=0;
  h.elapse=(dt)=>{time+=dt;h.clock(time);};
  h.see=async(index,n=1)=>{
    for(let i=0;i<n;i++) {
      const {x,y}=h.guide.route.points[index];
      h.elapse(400);
      await h.trackers[0].output({fix:{x,y,score:.9,span:119,margin:.2},heading:10,status:"已定位"});
    }
    await flush();
  };
  h.press=(key,dt=80)=>{h.button(key,true);h.elapse(dt);h.button(key,false);};
  return h;
}

test("cache-only consent keeps map networking off, nearby mode starts without opening the menu twice",async()=>{
  const h=await readyWalk(true);
  assert.deepEqual(h.permissions,[false]);
  assert.equal(h.trackers[0].online,false);
  assert.equal(h.loads.length,0);
  await h.see(4,3);
  assert.equal(h.guide.progress.index,4);
  assert.equal(h.guide.progress.visited.length,0);
  assert.equal(h.trackers[0].next.id,h.guide.route.points[h.guide.progress.ahead[0]].id);
  h.guide.close();
});

test("quick access pauses the countdown and moves the overlay away from the panel",async()=>{
  const h=await readyWalk();
  await h.see(0,6);
  h.guide.setPanelOpen(true);
  h.press(33);
  await h.see(0,18);
  assert.equal(h.positions.at(-1),"center");
  assert.equal(h.guide.progress.countdown,undefined);
  assert.equal(h.guide.progress.index,0);
  h.guide.setPanelOpen(false);
  await h.see(0,9);
  assert.equal(h.guide.progress.index,1);
  assert.equal(h.positions.at(-1),"right");
  assert.equal(h.trackers.length,1);
  h.guide.close();
});

test("short back keys correct the actual previous stop, without changing the new target",async()=>{
  const h=await readyWalk();
  await h.see(0,9);
  assert.equal(h.guide.recentIndex,0);
  h.press(33);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  assert.equal(h.guide.progress.index,1);
  await h.see(1,9);
  h.press(32);
  assert.equal(h.guide.progress.index,1);
  assert.deepEqual(h.guide.progress.visited,[]);
  await h.see(1,12);
  assert.equal(h.guide.progress.index,1);
  h.guide.close();
});

test("long back keys pause and resume, defer without confirmation and ignore stale releases",async()=>{
  const h=await readyWalk();
  await h.see(0,3);
  h.press(32,780);
  await h.see(0,12);
  assert.equal(h.guide.paused,true);
  assert.equal(h.guide.progress.index,0);
  h.press(32,850);
  assert.equal(h.guide.paused,false);
  h.press(33,900);
  assert.deepEqual(h.guide.progress.visited,[2118]);
  assert.equal(h.guide.progress.index,1);
  h.button(33,true);
  h.guide.move("next");
  h.button(33,false);
  assert.equal(h.guide.progress.collected.length,0);
  h.guide.close();
});

test("only matching active back keys on one controller can verify and record a pickup",async()=>{
  const h=await readyWalk();
  assert.ok(h.guide.inputAvailable && !h.guide.keysVerified);
  h.guide.configure({pair:"upper"});
  h.press(33);
  h.button(45,true,0);
  h.button(45,false,1);
  assert.equal(h.guide.keysVerified,false);
  assert.equal(h.guide.progress.collected.length,0);
  h.button(45,false,0);
  assert.equal(h.guide.keysVerified,true);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  h.guide.configure({pair:"lower"});
  assert.equal(h.guide.keysVerified,false);
  h.guide.close();
});

test("a mixed walk shares IDs with categories without stealing a legacy route or its resume point",async()=>{
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const h=harness({},plans);
  await h.guide.start();
  const mixed=h.guide.plan, first=mixed.all.points[0];
  assert.equal(mixed.label,"蒙德一条龙");
  assert.equal(first.name,"精致的宝箱");
  h.guide.move("collect");
  const second=h.guide.progress.index;
  const single=plans.find(p=>p.label==="蒙德宝箱一览");
  h.guide.configure({route:single.id});
  assert.ok(h.guide.progress.collected.includes(first.id));
  assert.ok(h.guide.walks.some(r=>r.id==="knights"));
  h.guide.configure({route:mixed.id});
  assert.equal(h.guide.progress.index,second);
  assert.equal(h.guide.walks.length,0);
  h.guide.close();
});
