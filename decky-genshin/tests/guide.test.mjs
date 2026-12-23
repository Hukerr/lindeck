import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import * as journey from "../src/journey.ts";
import * as smartRoute from "../src/smartRoute.ts";
import * as inazumaProgress from "../src/inazumaProgress.ts";
import { maps as inazumaMaps } from "./inazuma.mjs";
import * as backkeys from "../src/backkeys.ts";
import * as heading from "../src/heading.ts";
import * as checkpoints from "../src/checkpoints.ts";
import { buildPlans, guideSources } from "../src/planner.ts";
import { approachAfterSkip, guidedPlan, joinLiyue, nextReward, oculusChapters } from "../src/courses.ts";
import * as liyue from "../src/liyueTour.ts";
import * as courses from "../src/courses.ts";
import * as chasm from "../src/chasmSurface.ts";

// Exercise the controller with fake Steam input, tiles, time and Decky RPC.
// Nothing here can talk to an X display or launch a real plugin.
function compile(file) {
  return ts.transpileModule(readFileSync(new URL(file, import.meta.url), "utf8"), {compilerOptions: {
    target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS,
  }}).outputText;
}
const js = compile("../src/guide.ts");
const backInput = compile("../src/backInput.ts");
const flush = () => new Promise(resolve => setImmediate(resolve));

function harness(initial = {}, plans = [], home, smart=null) {
  const steam = { MainRunningApp: { appid: 801, display_name: "原神 (国服官服)" } };
  const frames = [], loads = [], saved = [], trackers = [], permissions = [], localReads = [], positions=[], encodes=[];
  let tick, input;
  const events = new Map(), watches = [];
  const rpc = {
    get_smart_progress: async () => structuredClone(smart),
    save_smart_progress: async (copy,expected) => {
      assert.equal(expected,smart?.active ?? null);
      smart=structuredClone(copy);
    },
    set_back_keys: async (session,enabled) => { watches.push([session,enabled]); return false; },
    get_progress: async () => saved.at(-1) ?? initial,
    save_progress: async state => { saved.push(state); },
    hide_overlay: async () => { frames.push("hidden"); },
    show_overlay: async (png,position) => { frames.push(png); positions.push(position); return {ok: true, generation:1}; },
    heartbeat: async () => true,
  };
  const mods = {
    "@decky/api": {
      callable: name => (...args) => rpc[name](...args),
      addEventListener: (name,fn) => events.set(name,fn),
      removeEventListener: (name,fn) => { if (events.get(name) === fn) events.delete(name); },
    },
    "@decky/ui": { Router: steam },
    "./routes": routes,
    "./courses": {approachAfterSkip, nextReward},
    "./liyueTour": liyue,
    "./journey": journey,
    "./smartRoute": smartRoute,
    "./inazumaProgress": inazumaProgress,
    "./backkeys": backkeys,
    "./checkpoints": checkpoints,
    "./vision": vision,
    "./heading": heading,
    "./tracking": {
      Tracking: class {
        constructor(crop, permitted, output, fail, pending,online) {
          Object.assign(this,{crop,permitted,output,fail,pending,online});
          trackers.push(this);
        }
        start(route) { this.route = route; }
        retarget(route,anchors) { if(!anchors?.length) return false; this.route=route; return true; }
        focus(point,_from,next) { this.focused = point; this.next=next; }
        close() { this.closed = true; }
        recalibrate(crop) { this.crop = crop; }
      }
    },
    "./layers": { Layers: class {} },
    "./hud": {
      compose: (_layers,_route,step,_tiles,nav)=>({draw:[step.index,nav.heading].join("/")}),
      paintPanel: (canvas,_route,step,_tiles,nav)=>canvas.record(step.index,nav?.heading),
      transparentFrame: () => "data:image/png;base64,clear",
      paint: (route,p,tiles,_frame,cues) => { encodes.push(p.index); return "data:image/png;base64," + [route.id,p.index,tiles.length].join("/") +
        (cues.unsaved ? "/unsaved" : ""); },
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
  const window = {SteamClient: {Input}};
  const environment = {require: id => mods[id], Date:{now:()=>now}, window, setTimeout, clearTimeout};
  mods["./backInput"] = {};
  vm.runInNewContext(backInput, {...environment, exports:mods["./backInput"]});
  vm.runInNewContext(js, {...environment, exports, performance:{now:()=>now},
    setInterval(fn) { tick = fn; return 1; }, clearInterval() { tick = undefined; },
  });
  return { guide:new exports.Guide(plans,home), steam, frames, encodes, loads, saved, rpc, trackers, permissions, localReads, positions,
    window, watches, events, steamInput: () => input,
    grip: (mask,at=now,session=watches.at(-1)?.[0]) => events.get("back_keys")?.(session,mask,at),
    clock: t => { now = t; },
    tick: () => tick?.(), button: (key,down,controller=0) => input?.(controller,key,down) };
}

test("turning the assistant off ends capture, input, terrain retries and game polling until explicit resume",async()=>{
  const plans=capeGuide();
  const h=harness({enabled:true,buttons:true},plans);
  const g=h.guide;
  const unsub=g.subscribe(()=>{});
  await g.start();
  await flush();
  g.shiftAction(1);
  g.move("collect");
  g.begin();
  await flush();
  const t=h.trackers.at(-1);
  assert.ok(g.tracking && g.showing && t.permitted());
  const index=g.progress.index, pending=h.loads.length;
  const step=g.checkpoint.index;
  g.turnOff();
  assert.equal(t.permitted(),false);
  assert.ok(t.closed);
  assert.ok(!g.tracking && !g.showing && !g.inputAvailable && !g.settings.enabled && g.settings.off);
  h.loads.at(-1)([{}]);
  h.button(33,true);
  await t.output({fix:{x:12,y:14},heading:0,status:"ok"});
  h.clock(1000000);
  h.tick();
  g.redraw();
  g.begin();
  await flush();
  assert.equal(h.frames.at(-1),"hidden");
  assert.equal(h.permissions.at(-1),false);
  assert.equal(g.preview,"");
  assert.equal(h.loads.length,pending);
  assert.equal(g.progress.index,index);
  assert.equal(g.tick,undefined);
  const saved=structuredClone(h.saved.at(-1));
  assert.ok(saved.off && !saved.enabled);
  unsub();
  g.close();
  const other=harness(saved,plans);
  other.guide.subscribe(()=>{});
  await other.guide.start();
  other.tick();
  assert.equal(other.loads.length+other.frames.length+other.trackers.length,0);
  assert.equal(other.guide.tick,undefined);
  other.guide.wake(true);
  await flush();
  assert.equal(other.guide.checkpoint.index,step);
  assert.equal(other.guide.progress.index,index);
  assert.equal(other.guide.progress.collected.length,1);
  assert.equal(other.guide.tracking,true);
  assert.equal(other.permissions.at(-1),true);
  assert.equal(other.saved.at(-1).off,false);
  other.guide.turnOff();
  other.guide.wake();
  await flush();
  assert.ok(!other.guide.tracking && !other.guide.showing && other.guide.preview);
  other.guide.close();
});

test("the default menu plans only the guides until a different route or a foreign save requires the full atlas",async()=>{
  const plans=capeGuide(), home=()=>plans.slice(-1);
  const away=plans.find(p=>p.nation==="璃月" && p.kind==="mixed").all;
  let builds=0;
  const factory=id=>id ? home() : (++builds,plans);
  const h=harness({},factory,home),g=h.guide;
  await g.start();
  g.shiftAction(1);
  g.turnOff();
  await g.saving;
  g.wake();
  assert.equal(g.checkpoint.index,1);
  assert.equal(builds,0);
  assert.equal(g.plans.length,1);
  const active=g.route;
  g.expandPlans();
  g.expandPlans();
  assert.equal(g.route,active);
  assert.equal(g.checkpoint.index,1);
  assert.equal(builds,1);
  assert.equal(g.plans.length,plans.length);
  g.close();
  for (const ledger of [
    {confirmed:[away.points[0].id]}, {visited:[away.points[1].id]}, {cursor:{[away.id]:away.points[2].id}}
  ]) {
    const r=harness({route:active.id,ledger},factory,home);
    await r.guide.start();
    assert.equal(r.guide.plans.length,plans.length);
    r.guide.configure({route:away.id});
    const s=r.guide.progress;
    if(ledger.cursor) assert.equal(s.index,2);
    if(ledger.confirmed) assert.deepEqual(s.collected,ledger.confirmed);
    if(ledger.visited) assert.deepEqual(s.visited,ledger.visited);
    r.guide.close();
  }
  assert.equal(builds,4);
});

test("closing and restarting retain only the resume route and preserve progress in other countries",async()=>{
  const plans=capeGuide(), guide=plans.at(-1), route=guide.sections[0];
  const away=plans.find(p=>p.kind==="mixed" && p.nation==="璃月").all;
  const ledger={confirmed:[away.points[0].id],visited:[away.points[1].id],cursor:{[away.id]:away.points[2].id}};
  const loads=[];
  const make=id=>{loads.push(id);return !id ? plans : plans.filter(p=>p.id===id || p.sections.some(s=>s.id===id));};
  const h=harness({route:route.id,ledger},make);
  assert.equal(loads.length,0);
  await h.guide.start();
  h.guide.shiftAction(1);
  h.guide.turnOff();
  await h.guide.saving;
  const record=structuredClone(h.saved.at(-1));
  assert.equal(h.guide.lookup.size,1);
  assert.equal(h.guide.plans.length,0);
  h.guide.close();
  const r=harness(record,make),g=r.guide;
  await g.start();
  assert.deepEqual(loads,[undefined,route.id]);
  assert.equal(g.route.id,route.id);
  assert.deepEqual(g.settings.ledger.confirmed,ledger.confirmed);
  assert.deepEqual(g.settings.ledger.visited,ledger.visited);
  assert.equal(g.lookup.size,1);
  const stage=g.checkpoint.index;
  g.shiftAction(-1);
  g.restoreBookmark(record.checkpoints.history.at(-1));
  g.begin();
  g.setTracking(true);
  assert.equal(r.saved.length+r.trackers.length+r.loads.length,0);
  g.wake();
  assert.equal(g.checkpoint.index,stage);
  assert.deepEqual(loads,[undefined,route.id,undefined]);
  g.configure({route:away.id});
  assert.equal(g.progress.index,2);
  assert.deepEqual(g.progress.collected,ledger.confirmed);
  assert.deepEqual(g.progress.visited,ledger.visited);
  await g.saving;
  assert.equal(r.saved.at(-1).ledger.cursor[away.id],away.points[2].id);
  g.close();
});

test("close preempts a blocked writer and cancels a pending start even after a failed save",async()=>{
  const h=harness();
  const g=h.guide;
  await g.start();
  let ack;
  h.rpc.show_overlay=()=>new Promise(done=>{ack=done;});
  g.begin();
  await flush();
  assert.ok(ack);
  h.rpc.save_progress=async()=>{throw Error("full");};
  g.turnOff();
  await flush();
  assert.equal(h.frames.at(-1),"hidden");
  assert.ok(g.saveError);
  ack({ok:true});
  await flush();
  assert.equal(h.trackers.length,0);
  assert.equal(g.showing,false);
  h.rpc.save_progress=async state=>h.saved.push(state);
  g.retrySave();
  await flush();
  assert.equal(h.saved.at(-1).off,true);
  assert.equal(g.saveError,"");
  g.close();
});

const dataFile=name=>JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
const fields={"./courses":courses,"./chasmSurface":chasm,"./liyueTour":liyue,
  "./liyueExtras.json":{default:dataFile("liyueExtras")}};
for (const name of ["fieldWalk","liyueField"]) {
  const exports=fields["./"+name]={};
  vm.runInNewContext(compile("../src/"+name+".ts"),{exports,require:id=>fields[id]});
}

function liyuePlan() {
  const data=dataFile;
  const {withLiyueExtras,addFieldWalks}=fields["./liyueField"];
  const sources=guideSources(withLiyueExtras(data("atlas")),["蒙德","璃月"]);
  const chapters=[...data("treasure"),...data("harbor")].sort((a,b)=>a.page-b.page);
  const video=guidedPlan(sources,"璃月",[...chapters,...data("liyue"),...oculusChapters(data("oculiOrder"),data("oculiTips"))]);
  const source=sources.find(p=>p.nation==="璃月");
  return addFieldWalks(liyue.liyueWalks(video,joinLiyue(video),source.all.points),source);
}

function oldWalk(plan, n=55) {
  const {id,points}=plan.all;
  return {route:id,ledger:{confirmed:points.slice(0,n).map(p=>p.id),visited:[],cursor:{[id]:points[n]?.id}},
    position:"left",chenyuItems:[liyue.CHENYU_ITEMS[0].id]};
}

test("a first run starts at Ritou without offering migration or changing the Liyue cursor",async()=>{
  const ly=liyuePlan(), initial=oldWalk(ly);
  const [{plan,main,route},{plan:deep}]=inazumaMaps();
  const h=harness(initial,[ly,plan,deep]),g=h.guide;
  await g.start();
  assert.equal(g.smartPreview(plan.id),undefined);
  assert.equal(await g.switchSave("continue",plan.id),false);
  assert.equal(h.saved.length,0);
  assert.equal(g.progress.index,55);
  g.configure({route:main.id});
  assert.equal(g.route.points[g.progress.index].id,12843);
  assert.match(g.checkpoint.via.name,/离岛.*七天神像/);
  g.confirmComplete();
  assert.equal(g.progress.collected.length,0);
  assert.equal(g.checkpoint.via,null);
  g.confirmComplete();
  assert.equal(g.progress.index,1);
  g.configure({route:route("oculi").id});
  assert.equal(g.progress.index,1);
  assert.deepEqual([...g.progress.collected],[12843]);
  g.configure({route:route("remarkable").id});
  const first=g.route.points[0].id;
  g.move("visit");
  assert.equal(g.settings.ledger.reasons[first],"day");
  g.configure({route:deep.id+":keys",inazumaDone:["lens","cycle"]});
  assert.equal(g.route.mapId,7);
  assert.equal(g.progress.collected.length,0);
  await g.saving;
  assert.equal(await h.rpc.get_smart_progress(),null);
  const saved=structuredClone(h.saved.at(-1));
  g.close();
  const other=harness(saved,[ly,plan,deep]).guide;
  await other.start();
  assert.equal(other.route.mapId,7);
  assert.deepEqual([...other.settings.inazumaDone],["lens","cycle"]);
  other.configure({route:ly.id});
  assert.equal(other.progress.index,55);
  assert.equal(other.progress.collected.length,55);
  other.configure({route:main.id});
  assert.equal(other.progress.index,1);
  assert.deepEqual([...other.progress.visited],[first]);
  other.move("review");
  assert.equal(other.route.points[other.progress.index].id,first);
  other.confirmComplete();
  assert.equal(other.progress.index,1);
  assert.equal(other.settings.ledger.reasons?.[first],undefined);
  other.close();
});

test("mid-stage jumps and unfinished cave approaches restore the entrance after skips and reload",async()=>{
  const [{plan,main}]=inazumaMaps();
  const h=harness({route:main.id},[plan]),g=h.guide;
  await g.start();
  const start=main.points.findIndex(p=>p.chapter.name==="绀田村 · 井下");
  const second=main.points[start+1];
  g.move(start+1);
  assert.equal(g.checkpoint.via.mode,"teleport");
  g.confirmComplete();
  assert.equal(g.checkpoint.via.name,"洞口");
  g.move("visit");
  assert.equal(g.progress.index,start+2);
  assert.equal(g.checkpoint.via.name,"洞口");
  assert.equal(g.progress.collected.length,0);
  await g.saving;
  const next=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await next.start();
  assert.deepEqual([...next.progress.visited],[second.id]);
  assert.equal(next.checkpoint.via.name,"洞口");
  next.confirmComplete();
  assert.equal(next.checkpoint.via,null);
  next.confirmComplete();
  assert.equal(next.progress.index,start+3);
  assert.equal(next.checkpoint.via,null);
  next.move("review");
  next.move("retry");
  assert.equal(next.progress.index,start+1);
  assert.equal(next.checkpoint.via.mode,"teleport");
  next.close();
});

test("0.9.3 well cursors keep the original target and rebuild the entrance after reordering",async()=>{
  const [{plan,main}]=inazumaMaps();
  // Signatures from 0.9.3. The old first target 12322 moved behind 14025.
  for (const old of [{id:12322,signature:"a03d9607"},{id:14025,signature:"bb71e8ff",viaFrom:12322},
      {id:13793,signature:"1844c8e5",viaFrom:12322}]) {
    const mark={...old,route:main.id,at:1000,via:1};
    const ledger={confirmed:[12843],visited:[],cursor:{[main.id]:mark.id}};
    const h=harness({route:main.id,ledger,checkpoints:{latest:[mark],history:[mark]}},[plan]),g=h.guide;
    await g.start();
    assert.equal(g.inazumaStop.id,mark.id);
    assert.equal(g.checkpoint.via?.mode,"teleport",String(mark.id));
    assert.equal(h.saved.length,0);
    const bookmark=g.bookmarks.find(b=>b.mark.id===mark.id);
    assert.ok(bookmark);
    g.move(0);
    g.restoreBookmark(bookmark.mark);
    assert.equal(g.inazumaStop.id,mark.id);
    assert.equal(g.checkpoint.via?.mode,"teleport");
    g.confirmComplete();
    assert.equal(g.checkpoint.via?.name,"洞口");
    await g.saving;
    const next=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
    g.close();
    await next.start();
    assert.equal(next.inazumaStop.id,mark.id);
    assert.equal(next.checkpoint.via?.name,"洞口");
    assert.deepEqual([...next.settings.ledger.confirmed],[12843]);
    assert.deepEqual([...next.settings.ledger.visited],[]);
    next.close();
  }
});

test("old interior stops pick up changed cave, boat and note approaches exactly once",async()=>{
  const [{main,plan}]=inazumaMaps();
  // 0.9.3 signatures saved by *walking* from the prior stop. No viaFrom.
  for (const [id,signature,first] of [[13802,"659d4e7d","浪船锚点"],[13844,"a5bf291e","洞口"],
      [16388,"58603a49","盗宝团笔记"],[16136,"f8fd6495","洞口"],[16801,"74f29d0d","洞口"]]) {
    const mark={route:main.id,id,via:0,at:5000,signature};
    const ledger={confirmed:[12843],visited:[],cursor:{[main.id]:id}};
    const h=harness({route:main.id,ledger,checkpoints:{latest:[mark],history:[mark]}},[plan]),g=h.guide;
    await g.start();
    assert.equal(g.inazumaStop.id,id);
    assert.equal(g.checkpoint.via?.mode,"teleport");
    assert.equal(h.saved.length,0);
    g.confirmComplete();
    assert.equal(g.checkpoint.via?.name,first);
    while (g.checkpoint.via) g.confirmComplete();
    await g.saving;
    const next=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
    g.close();
    await next.start();
    assert.equal(next.inazumaStop.id,id);
    assert.equal(next.checkpoint.via,null);
    assert.deepEqual([...next.progress.collected],[12843]);
    next.close();
  }
});

test("a key detour restores the borrowed six-island approach across restart and returns via the cave",async()=>{
  const [{main,plan,route}]=inazumaMaps();
  const tsurumi=route("island:鹤观");
  const ledger={confirmed:[12843],visited:[19248,19249],cursor:{[main.id]:14025,[tsurumi.id]:19257},
    reasons:{19248:"quest",19249:"day"}};
  const h=harness({route:main.id,ledger},[plan]),g=h.guide;
  await g.start();
  g.confirmComplete();
  assert.equal(g.checkpoint.via.name,"洞口");
  const well=structuredClone(g.checkpoint.last);
  g.configure({route:tsurumi.id});
  while(g.checkpoint.via) g.confirmComplete();
  assert.equal(g.inazumaStop.id,19257);
  g.leaveInazuma(19248);
  g.leaveInazuma(19248,19249);
  assert.deepEqual([...g.settings.ledger.visited],[19248,19249]);
  assert.equal(g.inazumaStop.id,19257);
  g.leaveInazuma(19248,19248);
  assert.equal(g.route.id,main.id);
  assert.equal(g.inazumaStop.id,19248);
  assert.equal(g.settings.ledger.reasons[19248],undefined);
  assert.equal(g.settings.ledger.reasons[19249],"day");
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await r.start();
  assert.equal(r.inazumaStop.id,19248);
  while(r.checkpoint.via) r.confirmComplete();
  r.confirmComplete();
  r.returnToInazuma(r.inazumaDestinations[0].mark);
  assert.equal(r.inazumaStop.id,19257);
  assert.equal(r.checkpoint.via?.mode,"teleport");
  r.confirmComplete();
  assert.equal(r.checkpoint.via.name,"洞口");
  assert.equal(r.settings.inazumaTrip,undefined);
  r.configure({route:main.id});
  assert.equal(r.inazumaStop.id,14025);
  assert.deepEqual(structuredClone(r.checkpoint.last),well);
  assert.equal(r.checkpoint.via.name,"洞口");
  assert.deepEqual([...r.progress.collected],[12843,19248]);
  assert.deepEqual([...r.progress.visited],[19249]);
  r.close();
});

test("borrowing the seals walk keeps its own cursor on a manual switch or a normal return",async()=>{
  const [surface,{main,plan,route}]=inazumaMaps();
  const seals=route("seals");
  for(const action of ["return","change","reset"]) {
    const ledger={confirmed:[],visited:[70022266],cursor:{[seals.id]:70022267,[main.id]:70022760}};
    const h=harness({route:seals.id,ledger},[surface.plan,plan]),g=h.guide;
    await g.start();
    g.confirmComplete();
    g.configure({route:main.id});
    g.leaveInazuma(70022266,70022266);
    assert.equal(g.inazumaStop.id,70022266);
    if(action==="return") g.returnToInazuma(g.inazumaDestinations[0].mark);
    else {
      if (action==="reset") g.move("reset");
      g.configure({route:surface.main.id});
    }
    assert.equal(g.settings.inazumaTrip,undefined);
    g.configure({route:seals.id});
    assert.equal(g.inazumaStop.id,action==="reset" ? seals.points[0].id : 70022267);
    assert.equal(g.checkpoint.index,action==="reset" ? 0 : 1);
    assert.equal(g.progress.collected.length,0);
    g.close();
  }
});

test("Una sends the player to the first unfinished Kito meeting with a separate opt-in for pending",async()=>{
  const [{plan,main}]=inazumaMaps();
  const chain=[19405,19411,19407,19406,19409];
  for(const [i,id] of chain.entries()) {
    const ledger={confirmed:chain.slice(0,i),visited:i===2 ? [id] : [],cursor:{[main.id]:19410}};
    const h=harness({route:main.id,ledger},[plan]),g=h.guide;
    await g.start();
    assert.equal(g.inazumaSource(19409,true).target,id);
    if(i===2) {
      g.leaveInazuma(19409);
      assert.equal(g.inazumaStop.id,19410);
    }
    g.leaveInazuma(19409,i===2 ? id : undefined);
    assert.equal(g.inazumaStop.id,id);
    assert.equal(g.inazumaDestinations[0].point.id,19410);
    assert.deepEqual([...g.progress.collected],chain.slice(0,i));
    g.close();
  }
});

test("deferred sections survive restart and map changes without marking any of their targets",async()=>{
  const [surface,deep]=inazumaMaps(), plans=[surface.plan,deep.plan];
  const {main}=surface;
  const well=main.points.findIndex(p=>p.id===14025);
  const first=main.points.findIndex((p,i)=>i>well && p.sectionId!==main.points[well].sectionId);
  const initial={route:main.id,ledger:{confirmed:[12843,main.points[first].id],visited:[13793],
    cursor:{[main.id]:14025},reasons:{13793:"quest"}}};
  const h=harness(initial,plans),g=h.guide;
  await g.start();
  assert.equal(g.checkpoint.via.mode,"teleport");
  g.confirmComplete();
  assert.equal(g.checkpoint.via.name,"洞口");
  assert.equal(g.nextInazumaSection.index,first+1);
  g.leaveInazuma();
  assert.equal(g.progress.index,first+1);
  assert.equal(g.checkpoint.via.mode,"teleport");
  assert.deepEqual([...g.settings.ledger.confirmed],initial.ledger.confirmed);
  assert.deepEqual([...g.settings.ledger.visited],[13793]);
  const mark=g.inazumaDestinations[0].mark;
  assert.equal(mark.id,14025);
  g.leaveInazuma();
  assert.equal(g.inazumaDestinations.length,2);
  g.configure({route:deep.main.id});
  g.returnToInazuma(mark);
  assert.equal(g.route.id,deep.main.id);
  assert.equal(g.inazumaDestinations.length,0);
  await g.saving;
  const next=harness(structuredClone(h.saved.at(-1)),plans).guide;
  g.close();
  await next.start();
  next.configure({route:main.id});
  assert.equal(next.inazumaDestinations.length,2);
  next.returnToInazuma(mark);
  assert.equal(next.progress.index,well);
  assert.equal(next.checkpoint.via.mode,"teleport");
  next.confirmComplete();
  assert.equal(next.checkpoint.via.name,"洞口");
  assert.equal(next.settings.ledger.reasons[13793],"quest");
  next.move("review");
  assert.equal(next.nextInazumaSection,undefined);
  assert.equal(next.inazumaDestinations.length,0);
  next.leaveInazuma();
  assert.equal(next.progress.reviewing,true);
  next.move("review");
  next.move("reset");
  assert.equal(next.inazumaDestinations.length,0);
  next.close();
});

test("a missing furnace key can be located from the island walk and checked independently of its chest",async()=>{
  const [{plan,main,route}]=inazumaMaps();
  const walk=route("island:神无冢");
  const h=harness({route:walk.id,ledger:{cursor:{[walk.id]:13760},confirmed:[13755],visited:[12227]}},[plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.inazumaStop.id,13760);
  for (const id of [13755,12227,12843,70022251,NaN]) {
    assert.equal(g.inazumaSource(id),undefined);
    g.leaveInazuma(id);
  }
  assert.equal(h.saved.length,0);
  assert.equal(g.inazumaDestinations.length,0);
  g.leaveInazuma(13690);
  assert.equal(g.route.id,main.id);
  assert.equal(g.inazumaStop.id,13690);
  assert.equal(g.inazumaDestinations[0].point.id,13760);
  g.configure({inazumaItems:[13690]});
  assert.deepEqual([...g.settings.ledger.confirmed],[13755]);
  assert.deepEqual([...g.settings.ledger.visited],[12227]);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await r.start();
  assert.deepEqual([...r.settings.inazumaItems],[13690]);
  while (r.checkpoint.via) r.confirmComplete();
  r.confirmComplete();
  assert.ok(r.settings.ledger.confirmed.includes(13690));
  const saved=r.inazumaDestinations[0].mark;
  r.returnToInazuma({...saved,id:12923});
  assert.equal(r.route.id,main.id);
  r.returnToInazuma(saved);
  assert.equal(r.route.id,walk.id);
  assert.equal(r.inazumaStop.id,13760);
  assert.equal(r.settings.inazumaReturns.length,0);
  assert.ok(!r.settings.ledger.confirmed.includes(13760));
  assert.ok(!r.settings.ledger.visited.includes(13760));
  assert.equal(r.inazumaSource(13690),undefined);
  r.move("visit");
  assert.equal(r.settings.ledger.reasons[13760],"key");
  assert.equal(r.inazumaStop.id,12923);
  r.close();
});

test("seals, sigils and associated chests stay independent, including on a smart copy",async()=>{
  const [,deep]=inazumaMaps(), {main,plan,route}=deep;
  const initial={route:plan.id,ledger:{confirmed:[],visited:[],cursor:{}}};
  const original=structuredClone(initial);
  const state={route:main.id,ledger:{confirmed:[],visited:[],cursor:{[main.id]:70022760}}};
  const h=harness(initial,[plan],undefined,{version:1,source:plan.id,active:true,anchor:null,state});
  const g=h.guide;
  await g.start();
  assert.equal(g.inazumaStop.id,70022760);
  assert.equal(g.inazumaSource(70022251),undefined);
  g.leaveInazuma(70022286);
  assert.equal(g.route.id,route("seals").id);
  assert.equal(g.checkpoint.via.mode,"teleport");
  for (const id of [70022286,70022266,70022277]) {
    assert.equal(g.inazumaStop.id,id);
    while (g.checkpoint.via) g.confirmComplete();
    g.confirmComplete();
  }
  await g.saving;
  const saved=await h.rpc.get_smart_progress();
  assert.equal(h.saved.length,0);
  assert.equal(saved.state.inazumaReturns[0].id,70022760);
  assert.deepEqual(saved.state.ledger.confirmed,[70022286,70022266,70022277]);
  assert.deepEqual(saved.state.ledger.visited,[]);
  const next=harness(initial,[plan],undefined,saved),r=next.guide;
  g.close();
  await r.start();
  r.returnToInazuma(r.inazumaDestinations[0].mark);
  assert.equal(r.route.id,main.id);
  assert.equal(r.inazumaStop.id,70022760);
  assert.equal(r.progress.collected.length,0);
  assert.equal(r.inazumaSource(70022286),undefined);
  r.configure({route:route("keys").id});
  assert.equal(r.progress.collected.length,0);
  assert.ok(await r.switchSave());
  assert.equal(next.saved.length,0);
  assert.deepEqual(initial,original);
  assert.equal(r.settings.inazumaReturns.length,0);
  r.close();
});

test("a checked or pending dig skips the notebook on entry, reload and bookmark but an explicit retry restores it",async()=>{
  const [{plan,main}]=inazumaMaps();
  for (const route of [main,plan.variants.find(v=>v.id.includes(":island:") && v.points.some(p=>p.id===16413))]) {
    for (const pending of [false,true]) {
      const ledger={confirmed:pending ? [] : [16388],visited:pending ? [16388] : [],cursor:{[route.id]:16413}};
      const h=harness({route:route.id,ledger},[plan]),g=h.guide;
      await g.start();
      assert.equal(g.checkpoint.via?.mode,"teleport");
      g.confirmComplete();
      assert.equal(g.checkpoint.via,null);
      await g.saving;
      const next=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
      g.close();
      await next.start();
      assert.equal(next.inazumaStop.id,16413);
      assert.equal(next.checkpoint.via,null);
      const bookmark=next.bookmarks.find(b=>b.mark.id===16413 && b.mark.via===1);
      assert.ok(bookmark);
      next.move(0);
      next.restoreBookmark(bookmark.mark);
      assert.equal(next.inazumaStop.id,16413);
      assert.equal(next.checkpoint.via,null);
      if (pending) {
        next.move("review");
        next.move("retry");
        assert.equal(next.inazumaStop.id,16388);
        next.confirmComplete();
        assert.equal(next.checkpoint.via?.name,"盗宝团笔记");
      }
      assert.equal(route.points.find(p=>p.id===16413).script.via.length,2);
      next.close();
    }
  }
});

test("the note on the first visit to Rinzou's cave cannot collect the return chest",async()=>{
  const [{plan,main}]=inazumaMaps();
  const h=harness({route:main.id},[plan]),g=h.guide;
  await g.start();
  const dig=main.points.findIndex(p=>p.id===16388);
  g.move(dig);
  g.confirmComplete();
  assert.equal(g.checkpoint.via.name,"盗宝团笔记");
  g.confirmComplete();
  assert.equal(g.progress.index,dig);
  assert.equal(g.checkpoint.via,null);
  g.confirmComplete();
  assert.deepEqual([...g.settings.ledger.confirmed],[16388]);
  assert.equal(g.progress.index,dig+1);
  assert.equal(g.checkpoint.via,null);
  g.move(0);
  g.move(dig+1);
  assert.equal(g.checkpoint.via.mode,"teleport");
  g.confirmComplete();
  assert.equal(g.checkpoint.via,null);
  g.move(main.points.findIndex(p=>p.id===17535));
  assert.equal(g.inazumaSource(17537).route.id,main.id);
  g.leaveInazuma(17537);
  assert.equal(g.inazumaStop.id,17537);
  assert.equal(g.inazumaDestinations[0].point.id,17535);
  assert.deepEqual([...g.settings.ledger.confirmed],[16388]);
  g.close();
});

test("Inazuma and Enkanomiya migrate only on request and keep the source even when the active map changes",async()=>{
  const maps=inazumaMaps(),plans=maps.map(m=>m.plan);
  for (const [i,{plan,main}] of maps.entries()) {
    const initial=oldWalk(plan,12), other=maps[1-i];
    initial.inazumaDone=["permit","feather"];
    const h=harness(initial,plans),g=h.guide;
    await g.start();
    const target=initial.ledger.cursor[plan.id];
    const preview=g.smartPreview(plan.id);
    assert.equal(preview.added,i ? 259 : 335);
    assert.equal(preview.next.id,target);
    assert.equal(preview.match.newStop,main.points.findIndex(p=>p.id===target)+1);
    assert.equal(h.saved.length,0);
    assert.equal(await g.switchSave("continue",plan.id),true);
    assert.equal(g.route.id,main.id);
    assert.equal(g.route.points[g.progress.index].id,target);
    g.configure({route:other.main.id,inazumaDone:["permit","feather","storm"]});
    await g.saving;
    const copy=await h.rpc.get_smart_progress();
    assert.equal(copy.source,plan.id);
    assert.equal(h.saved.length,0);
    g.close();
    const r=harness(initial,plans,undefined,copy),p=r.guide;
    await p.start();
    assert.equal(p.route.id,other.main.id);
    assert.equal(p.smartPreview(other.plan.id),undefined);
    assert.equal(p.smartPreview().anchor,target);
    p.followCopy(false);
    assert.equal(p.route.id,main.id);
    assert.equal(await p.switchSave(),true);
    assert.equal(p.route.id,plan.id);
    assert.deepEqual([...p.settings.inazumaDone],["permit","feather"]);
    assert.equal(await p.switchSave("added",other.plan.id),false);
    assert.equal(await p.switchSave(undefined,other.plan.id),false);
    assert.equal(r.saved.length,0);
    p.close();
    for (const mode of ["fill","added"]) {
      const q=harness(initial,plans),a=q.guide;
      await a.start();
      assert.ok(await a.switchSave(mode,plan.id));
      assert.equal(a.route.id,mode==="added" ? plan.id+":added" : main.id);
      assert.equal(a.route.points[a.progress.index].id,mode==="added" ? maps[i].route("added").points[0].id : preview.first.id);
      assert.equal(q.saved.length,0);
      a.close();
    }
  }
});

test("a 0.9.2 Liyue copy without a source cannot be replaced by either new region",async()=>{
  const ly=liyuePlan(), initial=oldWalk(ly);
  const maps=inazumaMaps(),plans=[ly,...maps.map(r=>r.plan)];
  const legacy={version:1,anchor:3941,active:true,state:{...initial,route:liyue.COMPLETE}};
  const h=harness(initial,plans,undefined,legacy),g=h.guide;
  await g.start();
  assert.equal(g.copySource,ly.id);
  g.configure({route:maps[0].main.id});
  g.move("visit");
  await g.saving;
  assert.equal(g.smartPreview().anchor,3941);
  assert.equal(g.smartPreview(maps[0].plan.id),undefined);
  assert.ok(await g.switchSave());
  assert.equal(g.route.id,ly.id);
  assert.equal(g.progress.index,55);
  assert.equal(g.settings.ledger.visited.length,0);
  assert.equal(await g.switchSave("continue",maps[1].plan.id),false);
  assert.ok(await g.switchSave());
  assert.equal(g.route.id,maps[0].main.id);
  assert.deepEqual([...g.progress.visited],[12843]);
  assert.equal(h.saved.length,0);
  g.close();
});

test("smart preview matches the 56th old reward by ID without recording a checkpoint or writing either save",async()=>{
  const plan=liyuePlan(), initial=oldWalk(plan), {LIYUE,COMPLETE}=liyue;
  const h=harness(initial,[plan]), g=h.guide;
  await g.start();
  const before=structuredClone(g.book.data);
  const p=g.smartPreview();
  assert.equal(p.collected,55);
  assert.equal(p.added,174);
  assert.equal(p.addedOpen,174);
  assert.equal(p.anchor,3941);
  assert.deepEqual(p.match,{oldStop:56,newStop:57});
  assert.equal(p.next.script.no,"箱 56");
  assert.deepEqual(p.earlier.map(p=>p.id),[135]);
  assert.equal(p.earlier[0].script.no,"岩神瞳 51");
  assert.equal(g.route.id,LIYUE);
  assert.equal(g.progress.index,55);
  assert.deepEqual(structuredClone(g.book.data),before);
  assert.equal(await h.rpc.get_smart_progress(),null);
  assert.equal(await g.switchSave("continue"),true);
  assert.equal(g.route.id,COMPLETE);
  assert.equal(g.progress.index,56);
  assert.equal(g.route.points[g.progress.index].id,3941);
  assert.equal(g.settings.ledger.cursor[LIYUE],3941);
  assert.equal(g.settings.chenyuItems[0],initial.chenyuItems[0]);
  assert.equal(await g.switchSave("fill"),false);
  g.move("visit");
  g.configure({position:"right"});
  await g.saving;
  const copy=await h.rpc.get_smart_progress();
  assert.equal(copy.anchor,3941);
  assert.deepEqual(copy.state.ledger.visited,[3941]);
  assert.equal(copy.state.ledger.reasons[3941],"skip");
  assert.equal(copy.state.position,"right");
  assert.equal(h.saved.length,0);
  assert.deepEqual(initial,oldWalk(plan));
  g.close();

  // A reload must choose the last active slot, including independent settings.
  const r=harness(initial,[plan],undefined,copy), other=r.guide;
  await other.start();
  assert.equal(other.inCopy,true);
  assert.equal(other.progress.index,57);
  assert.equal(other.smartPreview().pending,1);
  assert.equal(other.smartPreview().earlier.length,1);
  assert.equal(await other.switchSave(),true);
  assert.equal(other.inCopy,false);
  assert.equal(other.route.id,LIYUE);
  assert.equal(other.progress.index,55);
  assert.equal(other.progress.visited.length,0);
  assert.equal(other.settings.position,"left");
  assert.equal(r.saved.length,0);
  assert.equal((await r.rpc.get_smart_progress()).active,false);
  other.move("collect");
  await other.saving;
  assert.equal(r.saved.length,1);
  assert.ok(r.saved[0].ledger.confirmed.includes(3941));
  assert.equal(await other.switchSave(),true);
  assert.deepEqual([...other.progress.visited],[3941]);
  assert.equal(other.progress.index,57);
  assert.equal(other.settings.position,"right");
  assert.equal(r.saved.length,1);
  other.close();
});

test("filling earlier points rejoins the old target, even when an old reward is still pending",async()=>{
  const plan=liyuePlan(), initial=oldWalk(plan);
  const [pending]=initial.ledger.confirmed.splice(15,1);
  initial.ledger.visited=[pending];
  initial.ledger.reasons={[pending]:"coop"};
  const h=harness(initial,[plan]),g=h.guide;
  await g.start();
  const p=g.smartPreview();
  assert.equal(p.pending,1);
  assert.equal(p.collected,54);
  assert.equal(p.earlier.length,1);
  assert.ok(await g.switchSave("fill"));
  assert.equal(g.progress.index,1);
  assert.equal(g.route.points[g.progress.index].id,135);
  g.move("collect");
  assert.equal(g.progress.index,56);
  assert.equal(g.smartPreview().earlier.length,0);
  assert.equal(g.settings.ledger.reasons[pending],"coop");
  assert.ok(await g.switchSave());
  assert.equal(g.progress.index,55);
  assert.equal(g.progress.collected.length,54);
  assert.equal(h.saved.length,0);
  g.close();
});

test("added-only follows the true set difference and never marks excluded rewards as visited",async()=>{
  const plan=liyuePlan(), {ADDED,COMPLETE}=liyue;
  const full=plan.variants.find(r=>r.id===COMPLETE);
  const added=plan.variants.find(r=>r.id===ADDED);
  const previous=new Set(plan.all.points.map(p=>p.id));
  assert.equal(previous.size,1592);
  assert.equal(full.points.length,1766);
  assert.equal(new Set(added.points.map(p=>p.id)).size,174);
  assert.deepEqual([...added.points].map(p=>p.id),[...full.points].filter(p=>!previous.has(p.id)).map(p=>p.id));
  assert.equal(added.points[0].script.via[0].mode,"teleport");
  const initial=oldWalk(plan);
  initial.ledger.visited=[added.points[0].id];
  const h=harness(initial,[plan]),g=h.guide;
  await g.start();
  assert.equal(g.smartPreview().addedOpen,173);
  assert.ok(await g.switchSave("added"));
  assert.equal(g.route.id,ADDED);
  assert.equal(g.progress.index,1);
  assert.deepEqual([...g.settings.ledger.visited],initial.ledger.visited);
  assert.deepEqual([...g.settings.ledger.confirmed],initial.ledger.confirmed);
  g.move("collect");
  g.followCopy(false);
  assert.equal(g.route.id,COMPLETE);
  assert.equal(g.progress.index,56);
  g.followCopy(true);
  assert.equal(g.progress.index,1);
  assert.equal(g.smartPreview().addedOpen,172);
  await g.saving;
  assert.equal(h.saved.length,0);
  g.close();
});

test("switching waits for the last old write, keeps the matching action and refuses duplicate clicks",async()=>{
  const plan=liyuePlan(), h=harness(oldWalk(plan,51),[plan]),g=h.guide;
  await g.start();
  let finish;
  h.rpc.save_progress=state=>new Promise(resolve=>{finish=()=>{h.saved.push(state); resolve();};});
  g.shiftAction(1);
  assert.equal(g.checkpoint.index,1);
  const opening=g.switchSave("continue");
  assert.equal(await g.switchSave("added"),false);
  g.move("visit");
  await flush();
  assert.equal(await h.rpc.get_smart_progress(),null);
  finish();
  assert.ok(await opening);
  assert.equal(g.checkpoint.index,1);
  assert.equal(g.route.points[g.progress.index].id,2614);
  g.move("visit");
  assert.ok(await g.switchSave());
  assert.equal(g.progress.index,51);
  assert.equal(g.checkpoint.index,1);
  assert.deepEqual([...g.settings.ledger.visited],[]);
  assert.equal(h.saved.length,1);
  g.close();
});

test("a failed copy, save or return never falls back to writing the original",async()=>{
  const plan=liyuePlan(), h=harness(oldWalk(plan),[plan]), g=h.guide;
  await g.start();
  const write=h.rpc.save_smart_progress, read=h.rpc.get_progress;
  const fail=async()=>{throw Error("disk full");};
  h.rpc.save_smart_progress=fail;
  assert.equal(await g.switchSave("continue"),false);
  assert.equal(g.hasCopy,false);
  assert.equal(g.route.id,liyue.LIYUE);
  assert.match(g.switchError,/未完成/);
  h.rpc.save_smart_progress=write;
  assert.ok(await g.switchSave("continue"));
  h.rpc.save_smart_progress=fail;
  g.move("visit");
  assert.equal(await g.switchSave(),false);
  assert.ok(g.saveError);
  assert.ok(g.inCopy);
  h.rpc.save_smart_progress=write;
  g.retrySave();
  await g.saving;
  h.rpc.get_progress=fail;
  assert.equal(await g.switchSave(),false);
  assert.ok(g.inCopy);
  assert.equal((await h.rpc.get_smart_progress()).active,true);
  h.rpc.get_progress=async()=>({});
  assert.equal(await g.switchSave(),false);
  assert.ok(g.inCopy);
  h.rpc.get_progress=read;
  assert.ok(await g.switchSave());
  assert.equal(g.progress.index,55);
  assert.equal(h.saved.length,0);
  g.close();
});

test("smart comparison rejects a different map or missing anchor and retains the finished old run",async()=>{
  const plan=liyuePlan(), full=plan.variants.find(r=>r.id===liyue.COMPLETE);
  const initial=oldWalk(plan,plan.all.points.length);
  assert.equal(smartRoute.compareWalks(plan.all,{...full,mapId:9},initial.ledger,null),undefined);
  assert.equal(smartRoute.compareWalks(plan.all,full,initial.ledger,-1),undefined);
  const h=harness(initial,[plan]),g=h.guide;
  await g.start();
  const p=g.smartPreview();
  assert.equal(p.anchor,null);
  assert.equal(p.addedOpen,174);
  assert.ok(await g.switchSave("continue"));
  assert.equal(g.progress.collected.length,1592);
  assert.equal(g.route.points[g.progress.index].id,p.first.id);
  assert.ok(await g.switchSave());
  assert.ok(g.finished);
  assert.equal(h.saved.length,0);
  g.close();
});

test("deferring the Pillars preserves all eleven rewards and remembers the intended return after reload",async()=>{
  const plan=liyuePlan(), {TOUR,PILLARS,CHENYU_ITEMS}=liyue;
  const tour=plan.variants.find(r=>r.id===TOUR);
  const first=tour.points.findIndex(p=>p.sectionId===PILLARS);
  const id=tour.points[first].id;
  const h=harness({route:TOUR,ledger:{confirmed:[],visited:[],cursor:{[TOUR]:id}}},[plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.needsStones,true);
  g.confirmComplete();
  g.shiftAction(1);
  g.move("collect");
  g.move("visit");
  assert.equal(g.progress.index,first);
  assert.equal(g.checkpoint.index,0);
  g.configure({chenyuItems:[CHENYU_ITEMS[0].id]});
  g.leavePillars(false);
  assert.equal(g.progress.index,first+11);
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  await flush();
  const r=harness(h.saved.at(-1),[plan]).guide;
  await r.start();
  assert.equal(r.progress.index,first+11);
  assert.deepEqual([...r.settings.chenyuItems],[CHENYU_ITEMS[0].id]);
  r.returnToPillars();
  assert.equal(r.progress.index,first);
  assert.equal(r.needsStones,true);
  r.configure({pillarsReady:true});
  r.confirmComplete();
  assert.equal(r.checkpoint.index,1);
  r.move("collect");
  assert.deepEqual([...r.settings.ledger.confirmed],[id]);
  assert.equal(r.settings.ledger.visited.length,0);
  g.close();
  r.close();
});

test("oculus review shares the ledger but returns to the requested standalone pillar",async()=>{
  const plan=liyuePlan(), {GEO,PILLARS}=liyue;
  const eyes=plan.variants.find(r=>r.id===GEO).points.map(p=>p.id);
  const first=plan.sections.find(r=>r.id===PILLARS).points[0].id;
  const h=harness({route:PILLARS,ledger:{confirmed:eyes.slice(1),visited:[eyes[0]],cursor:{}}},[plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.afterPillars,-1);
  g.leavePillars(true);
  assert.equal(g.route.id,GEO);
  assert.equal(g.progress.reviewing,true);
  g.confirmComplete();
  assert.equal(g.settings.ledger.confirmed.length,131);
  assert.equal(g.settings.pillarsReady,false);
  g.returnToPillars();
  assert.equal(g.route.id,PILLARS);
  assert.equal(g.route.points[g.progress.index].id,first);
  assert.equal(g.needsStones,true);
  assert.equal(g.settings.pillarsReturn,undefined);
  g.close();
});

function capeGuide() {
  const data=name=>JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
  const plans=buildPlans(data("atlas"));
  return [...plans,guidedPlan(plans,"蒙德",data("cape"))];
}

test("a final skipped marker confirms the reward directly and retry restarts its approach",async()=>{
  const plan=liyuePlan();
  const {GEO}=liyue;
  const eyes=plan.variants.find(r=>r.id===GEO);
  const first=eyes.points[0];
  const ledger={confirmed:eyes.points.slice(1).map(p=>p.id),visited:[],cursor:{}};
  const h=harness({route:GEO,ledger},[plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.checkpoint.via.mode,"teleport");
  g.move("visit");
  assert.equal(g.finished,true);
  assert.equal(g.checkpoint.via,null);
  assert.equal(g.checkpoint.index,first.script.via.length);
  assert.equal(g.settings.ledger.reasons[first.id],"skip");
  g.confirmComplete();
  assert.ok(g.settings.ledger.confirmed.includes(first.id));
  assert.equal(g.settings.ledger.reasons,undefined);
  g.move("undo");
  g.shiftAction(1);
  g.move("visit");
  g.move("review");
  g.move("retry");
  assert.equal(g.progress.reviewing,false);
  assert.equal(g.finished,false);
  assert.equal(g.settings.ledger.reasons,undefined);
  assert.equal(g.checkpoint.index,0);
  assert.equal(g.checkpoint.via.mode,"teleport");
  assert.equal(g.progress.collected.length,130);
  g.close();
});

test("a skipped section opener keeps its teleport but a normal arrival does not repeat it",async()=>{
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const rows=JSON.parse(readFileSync(new URL("../src/treasure.json",import.meta.url),"utf8"));
  const ly=guidedPlan(plans,"璃月",rows.filter(r=>[3,4].includes(r.page)));
  const route=ly.all, i=route.points.findIndex(p=>p.id===2614);
  assert.equal(route.points[i+1].script.no,"箱 53");
  const boot=async initial=>{
    const h=harness(initial,[ly]);
    await h.guide.start();
    return h;
  };
  const before=route.points[i-1].id;
  const h=await boot({ledger:{confirmed:[2614],visited:[],cursor:{[route.id]:before}}});
  h.guide.move("collect");
  assert.equal(h.guide.progress.index,i+1);
  assert.equal(h.guide.checkpoint.via.mode,"teleport");
  assert.equal(h.guide.checkpoint.via.x,ly.sections[1].start.x);
  assert.equal(h.guide.checkpoint.last.viaFrom,2614);
  assert.equal(ly.sections[1].points[1].script.via.length,0);
  const entry=h.guide.bookmarks[0].mark;
  h.guide.shiftAction(1);
  await flush();
  const r=await boot(structuredClone(h.saved.at(-1)));
  assert.equal(r.guide.checkpoint.via,null);
  assert.equal(r.guide.checkpoint.index,1);
  r.guide.configure({route:ly.sections[0].id});
  r.guide.restoreBookmark(entry);
  assert.equal(r.guide.route.id,route.id);
  assert.equal(r.guide.progress.index,i+1);
  assert.equal(r.guide.checkpoint.via.mode,"teleport");
  r.guide.shiftAction(1);
  r.guide.move("collect");
  assert.equal(r.guide.progress.index,i+2);
  assert.equal(r.guide.checkpoint.total,0);
  assert.deepEqual(r.guide.settings.ledger.confirmed,[2614,before,3703]);
  const direct=await boot({route:ly.sections[1].id});
  direct.guide.shiftAction(1);
  direct.guide.move("collect");
  assert.equal(direct.guide.checkpoint.total,0);
  await flush();
  const after=await boot(structuredClone(direct.saved.at(-1)));
  assert.equal(after.guide.progress.index,1);
  assert.equal(after.guide.checkpoint.total,0);
  for(const run of [h,r,direct,after])run.guide.close();
});

test("skipping a visited island chest keeps the portal for the oculus across a reload",async()=>{
  const plans=capeGuide(),route=plans.at(-1).all;
  const h=harness({ledger:{confirmed:[],visited:[3665],cursor:{[route.id]:379}}},plans);
  await h.guide.start();
  h.guide.move("collect");
  assert.equal(h.guide.progress.index,9);
  assert.equal(h.guide.checkpoint.via.name,"第二次升空");
  h.guide.shiftAction(1);
  await flush();
  const saved=structuredClone(h.saved.at(-1));
  h.guide.close();
  const r=harness(saved,plans);
  await r.guide.start();
  assert.equal(r.guide.checkpoint.via.mode,"portal");
  r.guide.shiftAction(1);
  assert.equal(r.guide.checkpoint.via.name,"登坡找风种子");
  const portal=r.guide.bookmarks.find(b=>b.mark.via===1).mark;
  assert.deepEqual(r.guide.progress.visited,[3665]);
  assert.deepEqual(r.guide.progress.collected,[379]);
  r.guide.shiftAction(1);
  r.guide.move("collect");
  r.guide.restoreBookmark(portal);
  assert.equal(r.guide.checkpoint.via.mode,"portal");
  assert.deepEqual(r.guide.progress.collected,[379,56]);
  r.guide.move("reset");
  assert.equal(r.guide.route,route);
  assert.equal(r.guide.checkpoint.via.mode,"teleport");
  r.guide.close();
});

test("skipping an unfinished approach carries only the outstanding directions across review and restart", async()=>{
  const plans=capeGuide(), course=plans.at(-1);
  for (const walked of [0,1,2]) {
    const h=harness({route:course.id},plans);
    await h.guide.start();
    h.guide.move(8);
    for(let i=0;i<walked;i++) h.guide.shiftAction(1);
    h.guide.move("visit");
    const expected=["第二次升空","穿过空中传送门","登坡找风种子"].slice(walked);
    const names=g=>g.route.points[g.progress.index].script.via.map(v=>v.name);
    assert.deepEqual(names(h.guide),expected);
    h.guide.move("review");
    assert.equal(h.guide.progress.index,8);
    h.guide.move("collect");
    assert.equal(h.guide.progress.index,9);
    assert.deepEqual(names(h.guide),expected);
    assert.equal(h.guide.checkpoint.via.name,expected[0]);
    if(!walked) h.guide.shiftAction(1);
    await flush();
    const r=harness(structuredClone(h.saved.at(-1)),plans);
    h.guide.close();
    await r.guide.start();
    assert.deepEqual(names(r.guide),expected);
    assert.equal(r.guide.checkpoint.via.name,expected[walked ? 0 : 1]);
    assert.deepEqual(r.guide.settings.ledger.confirmed,[3665]);
    assert.equal(r.guide.progress.visited.length,0);
    r.guide.close();
  }
});

test("skipping multiple targets preserves an unvisited teleport once and never replays a finished one",async()=>{
  const data=name=>JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
  const ly=guidedPlan(buildPlans(data("atlas")),"璃月",data("treasure").filter(r=>r.page===4));
  const h=harness({route:ly.id},[ly]);
  await h.guide.start();
  assert.equal(h.guide.route.points[0].script.no,"箱 52");
  const warp=h.guide.checkpoint.via;
  assert.equal(warp.mode,"teleport");
  h.guide.move("visit");
  assert.equal(h.guide.checkpoint.via,warp);
  h.guide.move("next");
  assert.equal(h.guide.checkpoint.via,warp);
  assert.equal(h.guide.progress.index,2);
  h.guide.shiftAction(1);
  h.guide.move("visit");
  assert.equal(h.guide.checkpoint.total,ly.all.points[3].script.via.length);
  assert.equal(h.guide.progress.collected.length,0);
  assert.deepEqual(h.guide.progress.visited,[2614,ly.all.points[2].id]);
  h.guide.close();
});

test("a bookmark on another route keeps live follow and pause only within the current game",async()=>{
  const plans=capeGuide(), course=plans.at(-1);
  const h=harness({},plans), g=h.guide;
  await g.start();
  g.move(8);
  g.shiftAction(1);
  const entry=g.bookmarks[0].mark;
  g.configure({route:course.sections[0].id});
  const other=g.bookmarks.find(b=>b.mark.route!==entry.route).mark;
  g.begin();
  await flush();
  g.togglePause();
  const old=h.trackers.at(-1);
  g.restoreBookmark(entry);
  await flush();
  assert.ok(g.tracking && g.paused && g.canTrack);
  assert.equal(g.progress.index,8);
  assert.equal(g.checkpoint.via.mode,"portal");
  const tracker=h.trackers.at(-1);
  assert.ok(tracker.permitted());
  assert.equal(tracker.focused.mode,"portal");
  assert.equal(tracker,old,"keep the running camera and its current map");
  await tracker.output({chart:{},fix:{x:1230,y:870,score:.95,margin:.14,span:119},heading:42,status:"ok"});
  await flush();
  assert.equal(h.frames.at(-1).draw,"8/42");
  h.steam.MainRunningApp={appid:808,display_name:"原神"};
  g.restoreBookmark(other);
  await flush();
  assert.ok(!g.tracking && !tracker.permitted());
  g.restoreBookmark(entry);
  assert.equal(g.tracking,false,"a saved step cannot authorize a new session");
  g.close();
});

test("a deliberate pause survives changing scope as well as closing quick access", async()=>{
  const plans=capeGuide();
  const h=harness({online:false},plans);
  await h.guide.start();
  h.guide.begin();
  await flush();
  h.guide.togglePause();
  h.guide.setPanelOpen(true);
  h.guide.configure({route:plans.at(-1).sections[0].id});
  h.guide.setPanelOpen(false);
  assert.equal(h.trackers.length,1);
  assert.ok(!h.trackers[0].closed);
  assert.equal(h.guide.paused,true);
  const t=h.trackers[0], {x,y}=t.focused;
  const sample=async start=>{
    for (let i=0;i<8;i++) {
      h.clock(start+i*400);
      await t.output({fix:{x,y,score:.91,span:119,margin:.12},heading:30,status:"ok"});
    }
  };
  await sample(101000);
  assert.equal(h.guide.checkpoint.index,0);
  assert.equal(h.guide.checkpoint.last.x,undefined);
  h.guide.togglePause();
  await sample(106000);
  assert.equal(h.guide.checkpoint.index,1);
  h.guide.close();
});

test("a malformed progress container never turns into a writable blank ledger", async()=>{
  for(const bad of [{ledger:[2118]}, {ledger:{confirmed:{"2118":true}}}, {ledger:{visited:"[2118]"}},
    {ledger:{confirmed:["2118"]}}, {ledger:{cursor:[2118]}}, {ledger:null},
    {progress:{knights:{collected:"2118"}}}, {checkpoints:{latest:{knights:1}}}]) {
    const h=harness(bad);
    await h.guide.start();
    h.guide.move("collect");
    h.guide.configure({size:"large"});
    await flush();
    assert.equal(h.guide.ready,false,JSON.stringify(bad));
    assert.match(h.guide.saveError,/读取进度失败/);
    assert.equal(h.saved.length,0);
    h.rpc.get_progress=async()=>({ledger:{confirmed:[2118],visited:[2082]}});
    await h.guide.start();
    assert.equal(h.guide.ready,true);
    assert.deepEqual(h.guide.progress.collected,[2118]);
    assert.deepEqual(h.guide.progress.visited,[2082]);
    h.guide.close();
  }
});

test("overlapping read retries cannot roll back a successful session", async()=>{
  const h=harness();
  let calls=0, unlock;
  h.rpc.get_progress=()=>{calls++;return new Promise(resolve=>{unlock=resolve;});};
  const request=h.guide.start(), repeat=h.guide.start();
  assert.equal(calls,1);
  unlock({online:false,ledger:{confirmed:[2118]}});
  await Promise.all([request,repeat]);
  h.guide.move("collect");
  await flush();
  assert.deepEqual(h.saved.at(-1).ledger.confirmed,[2118,2082]);
  h.guide.close();
});

test("a failed disk write is visible in the HUD and a retry writes the latest state without moving",async()=>{
  const h=harness({enabled:true,online:false});
  await h.guide.start();
  await flush();
  const save=h.rpc.save_progress;
  h.rpc.save_progress=async()=>{throw Error("disk full");};
  h.guide.move("collect");
  h.guide.move("visit");
  await flush();
  assert.match(h.guide.saveError,/未写入/);
  assert.match(h.frames.at(-1),/unsaved/);
  const index=h.guide.progress.index;
  h.rpc.save_progress=save;
  h.guide.retrySave();
  await flush();
  assert.equal(h.guide.progress.index,index);
  assert.equal(h.guide.saveError,"");
  assert.doesNotMatch(h.frames.at(-1),/unsaved/);
  assert.equal(h.saved.length,1);
  assert.deepEqual(h.saved[0].ledger.confirmed,[2118]);
  assert.deepEqual(h.saved[0].ledger.visited,[2082]);
  h.guide.close();
});

test("outdated bookmark labels, coordinates and duplicate stages agree with the action actually restored",async()=>{
  const plans=capeGuide(), route=plans.at(-1).all, point=route.points[8];
  const first={route:route.id,id:point.id,via:1,signature:"ffffffff",at:101,x:1339,y:783};
  const old={...first,via:2,at:102};
  const h=harness({route:route.id,checkpoints:{history:[old,first]}},plans);
  await h.guide.start();
  const choices=h.guide.bookmarks.filter(b=>b.mark.id===point.id);
  assert.equal(choices.length,1);
  assert.match(choices[0].label,/第二次升空$/);
  assert.equal(choices[0].mark.x,undefined);
  assert.equal(choices[0].mark.via,0);
  h.guide.restoreBookmark(choices[0].mark);
  assert.equal(h.guide.progress.index,8);
  assert.equal(h.guide.checkpoint.via.name,"第二次升空");
  assert.equal(h.guide.bookmarks[0].label,choices[0].label);
  assert.equal(h.guide.bookmarks.filter(b=>b.mark.id===point.id).length,1);
  h.guide.shiftAction(1);
  assert.equal(h.guide.bookmarks.filter(b=>b.mark.id===point.id).length,2);
  assert.equal(h.guide.checkpoint.via.mode,"portal");
  h.guide.close();
});

test("a guided detour survives menu, game exit, reload and switching between modes",async()=>{
  const plans=capeGuide(), course=plans.at(-1);
  const h=harness({},plans);
  await h.guide.start();
  assert.equal(h.guide.route.id,course.id);
  h.guide.move(8);
  h.guide.begin(true);
  await flush();
  const tracker=h.trackers[0];
  const pendingLoads=h.loads.length;
  assert.ok(pendingLoads>0);
  h.guide.togglePause();
  h.guide.togglePause();
  assert.equal(h.loads.length,pendingLoads);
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
  assert.equal(h.loads.length,pendingLoads);
  await sample(1339,783,102000);
  assert.equal(h.guide.checkpoint.index,1);
  assert.equal(h.loads.length,pendingLoads+1,"auto-advancing a step must load its terrain");
  h.loads.at(-1)([{},{}]);
  h.loads.at(-2)([{}]);
  await flush();
  assert.ok(h.frames.at(-1).endsWith("/8/2"),"arrival of stale terrain must not replace the active step");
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
  h.button(45,true); h.button(45,false);
  assert.equal(h.guide.checkpoint.index,1);
  assert.equal(h.guide.progress.collected.length,0);
  h.button(44,true); h.button(44,false);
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

test("first chest recovers in place after a transient outage without moving or writing progress",async()=>{
  const h=harness({enabled:true},capeGuide());
  await h.guide.start();
  assert.equal(h.guide.route.points[h.guide.progress.index].id,393);
  const led=structuredClone(h.guide.settings.ledger);
  const via=h.guide.checkpoint.via;
  assert.equal(via.mode,"teleport");
  h.loads[0]([]);
  await flush();
  h.guide.setPanelOpen(true);
  h.guide.setPanelOpen(false);
  h.clock(101500);
  h.tick();
  assert.equal(h.loads.length,1,"display changes must not hammer the network");
  h.clock(103000);
  h.tick();
  assert.equal(h.loads.length,2);
  h.tick();
  assert.equal(h.loads.length,2);
  h.loads[1]([{},{}]);
  await flush();
  assert.equal(h.guide.mapStatus,"米游社地形");
  assert.ok(h.frames.at(-1).endsWith("/0/2"));
  assert.equal(h.guide.checkpoint.via,via);
  assert.deepEqual(structuredClone(h.guide.settings.ledger),led);
  assert.equal(h.saved.length,0);
  h.clock(200000);
  h.tick();
  assert.equal(h.loads.length,2);
  h.guide.close();
});

test("map retries are bounded, restart by hand and stop immediately in cache-only mode",async()=>{
  const h=harness({enabled:true},capeGuide());
  await h.guide.start();
  for(let i=0;i<4;i++){
    assert.equal(h.loads.length,i+1);
    h.loads[i]([]);
    await flush();
    h.clock(150000+i*50000);
    h.tick();
  }
  assert.equal(h.loads.length,4);
  assert.equal(h.guide.mapStatus,"地形加载失败");
  h.guide.retryTerrain();
  assert.equal(h.loads.length,5);
  h.loads.at(-1)([]);
  await flush();
  h.guide.configure({online:false});
  h.localReads.at(-1)([]);
  await flush();
  h.clock(450000);
  h.tick();
  assert.equal(h.guide.mapStatus,"该区域未缓存");
  assert.equal(h.loads.length,5);
  assert.equal(h.localReads.length,1);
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
  h.button(45,true); h.button(45,true); h.button(45,false);
  assert.equal(h.guide.progress.index,1);
  h.button(44,true); h.button(44,false);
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

test("resuming in quick access goes directly to the live canvas and never encodes the discarded preview",async()=>{
  const h=harness({off:true});
  const g=h.guide;
  await g.start();
  g.subscribe(()=>{});
  g.setPanelOpen(true);
  g.wake(true);
  await flush();
  assert.ok(g.tracking && g.showing);
  assert.deepEqual(h.frames,["clear"]);
  assert.equal(h.encodes.length,0);
  const poses=[];
  g.attachPanel({record:(_,heading)=>poses.push(heading)});
  const chart={};
  const t=h.trackers.at(-1);
  const input=heading=>t.output({fix:{x:17,y:20,score:.95,span:300,margin:.12},heading,status:"ok",chart});
  await input(20);
  for(let i=0;i<200;++i) {h.clock(100100+134*i);await input(20);}
  assert.deepEqual(poses,[undefined,20]);
  await input(21);
  h.loads.at(-1)([{}]);
  await flush();
  await t.output({fix:null,heading:null,chart,status:"lost"});
  assert.deepEqual(poses.slice(-3),[21,21,null]);
  assert.equal(h.encodes.length,0);
  g.setPanelOpen(false);
  await input(23);
  await flush();
  assert.equal(h.frames.at(-1).draw,"0/23");
  g.turnOff();
  g.wake();
  assert.ok(g.preview);
  g.close();
});

test("new profiles step quickly, existing dwell and manual choices survive, arrivals stay unconfirmed",async()=>{
  for(const dwell of [undefined,1,3,5,9]){
    const h=harness(dwell===undefined ? {} : {dwell,auto:false,autoReturn:false});
    const g=h.guide;
    await g.start();
    assert.equal(g.settings.dwell,dwell ?? 1);
    assert.equal(g.settings.auto,dwell===undefined);
    assert.equal(g.settings.autoReturn,dwell===undefined);
    if(dwell===undefined){
      g.begin();
      await flush();
      const target=g.route.points[0];
      const value={chart:{},heading:0,status:"ok",fix:{x:target.x,y:target.y,span:119,score:.93,margin:.2}};
      for(const n of [0,330,660,999,1000]){
        h.clock(100000+n);
        await h.trackers[0].output(value);
        assert.equal(g.progress.index,n<1000?0:1);
      }
      assert.deepEqual(g.progress.visited,[target.id]);
      assert.equal(g.progress.collected.length,0);
    }
    g.close();
  }
});

test("one-button calibration changes the crop only on stable fresh arrows and cancels on exit",async()=>{
  const h=await readyWalk(),g=h.guide,t=h.trackers[0];
  const canvas={getContext:()=>({createImageData:()=>({data:new Uint8ClampedArray(160*160*4)}),
    putImageData(){},clearRect(){}})};
  const draw=async (shift)=>{
    const rgba=new Uint8ClampedArray(160*160*4);
    for(let y=-5;y<10;y++) for(let x=-8;x<=8;x++){
      if(Math.abs(x+.5)<(10-y-.5)/Math.sqrt(3))
        rgba.set([104,x+.5<-(y+.5)*.7 && x+.5>(y+.5)*.7 ? 250 : 223,253,255],4*((80+y+10)*160+80+shift+x));
    }
    await t.output({chart:{},fix:null,heading:null,status:"未见角色箭头"},rgba);
  };
  g.setPanelOpen(true);
  g.attachCalibration(canvas);
  await draw(20);
  assert.equal(g.settings.crop.dx,0);
  g.alignArrow();
  await draw(20); await draw(20);
  assert.equal(g.settings.crop.dx,0);
  await draw(-20);
  await draw(20); await draw(20);
  assert.equal(g.settings.crop.dx,0);
  await draw(20);
  assert.equal(g.settings.crop.dx,15);
  assert.ok([7,8].includes(g.settings.crop.dy));
  assert.equal(t.crop.dx,15);
  assert.match(g.alignmentStatus,/已对准/);
  g.alignArrow();
  await draw(10); await draw(10);
  g.attachCalibration(null);
  g.attachCalibration(canvas);
  await draw(10);
  assert.equal(g.settings.crop.dx,15);
  g.alignArrow();
  for(let n=0;n<14;n++)await draw(50);
  assert.equal(g.settings.crop.dx,15);
  assert.match(g.alignmentStatus,/未找到/);
  assert.equal(g.tracking,true);
  assert.equal(g.progress.index,0);
  g.close();
});

test("stationary fixes still advance dwell and change a countdown before a new target",async()=>{
  const h=await readyWalk();
  const g=h.guide,chart={},target=g.route.points[0];
  const frame={chart,heading:24,status:"ok",fix:{x:target.x,y:target.y,score:.95,span:119,margin:.13}};
  const seen=new Set();
  for(let i=0;i<35;++i){
    h.elapse(100);
    await h.trackers[0].output(frame);
    await flush();
    seen.add(g.progress.countdown);
  }
  assert.ok(seen.has(3) && seen.has(2) && seen.has(1));
  assert.equal(g.progress.index,1);
  assert.deepEqual(g.progress.visited,[target.id]);
  assert.equal(h.frames.at(-1).draw,"1/24");
  g.close();
});

test("on-device timings exclude the panel, lost fixes and tile-only redraws, retain 120 samples and clear on stop",async()=>{
  const h=await readyWalk();
  const g=h.guide,t=h.trackers[0];
  let now=1000;
  const turn=async (fix=true,dt=42,delay=4)=>{
    now+=dt;
    h.clock(now+delay);
    await t.output({fix:fix ? {x:0,y:0,span:300,score:.9,margin:.1} : null,heading:now%360,chart:{},status:"ok"},undefined,now);
    await flush();
  };
  for(let i=0;i<5;i++) await turn();
  assert.equal(g.timings.interval,undefined);
  await turn(true,80,20);
  assert.deepEqual({...g.timings.interval},{count:5,median:42,p95:80});
  assert.deepEqual({...g.timings.render},{count:6,median:4,p95:20});
  g.redraw();
  await flush();
  await turn(false);
  g.setPanelOpen(true);
  await turn();
  g.setPanelOpen(false);
  await turn(true,3000);
  assert.equal(g.timings.interval.count,5);
  assert.equal(g.timings.render.count,7);
  for(let i=0;i<121;i++) await turn();
  assert.deepEqual({...g.timings.interval},{count:120,median:42,p95:42});
  assert.deepEqual({...g.timings.render},{count:120,median:4,p95:4});
  g.turnOff();
  await flush();
  assert.equal(g.timings,undefined);
  assert.doesNotMatch(JSON.stringify(h.saved),/timing|receivedAt|p95/);
  g.close();
});

test("a slow X11 acknowledgement never queues old turns, duplicates or work after shutdown",async()=>{
  const h=await readyWalk();
  const g=h.guide,t=h.trackers[0],frames=[];
  let release;
  h.rpc.show_overlay=async frame=>{
    frames.push(frame);
    if(frames.length===1 || frames.length===3) await new Promise(resolve=>{release=resolve;});
    return {ok:true};
  };
  const turn=heading=>t.output({fix:{x:0,y:0,span:300,score:.9,margin:.1},heading,chart:{},status:"ok"});
  await turn(0);
  await flush();
  for (let i=1;i<=120;i++) await turn(i);
  assert.deepEqual(frames.map(f=>f.draw),["0/0"]);
  release();
  await flush();
  assert.deepEqual(frames.map(f=>f.draw),["0/0","0/120"]);
  for(let i=0;i<8;i++){await turn(120);await flush();}
  assert.equal(frames.length,2);
  await turn(130);
  await flush();
  await turn(140);
  g.turnOff();
  await flush();
  assert.equal(h.frames.at(-1),"hidden");
  release();
  await flush();
  assert.equal(frames.length,3);
  assert.equal(g.showing,false);
  assert.equal(g.tracking,false);
  g.close();
});

test("live panel turns and loses the arrow on the very next sample without PNG uploads or repeated notifications",async()=>{
  const h=await readyWalk();
  const g=h.guide,t=h.trackers[0],headings=[];
  g.setPanelOpen(true);
  g.attachPanel({record:(_index,heading)=>headings.push(heading)});
  let refresh=0;
  const unsub=g.subscribe(()=>refresh++);
  await flush();
  const frames=h.frames.length;
  refresh=0;
  const sample=heading=>t.output({fix:heading==null ? null : {x:0,y:0,span:300,score:.9,margin:.1},
    heading,chart:{},status:heading==null ? "lost" : "ok"});
  for(let i=0;i<=90;i+=3) await sample(i);
  assert.equal(refresh,1);
  await sample(null);
  assert.equal(refresh,2);
  await sample(123);
  await flush();
  assert.deepEqual(headings.slice(-5),[84,87,90,null,123]);
  assert.equal(refresh,3);
  assert.equal(h.frames.length,frames);
  assert.equal(h.frames.at(-1),"clear");
  g.attachPanel(null);
  g.setPanelOpen(false);
  await sample(150);
  await flush();
  assert.equal(headings.at(-1),123);
  assert.equal(h.frames.at(-1).draw,"0/150");
  unsub();
  g.close();
});

test("quick access pauses the countdown, keeps the panel map and clears the duplicate game overlay",async()=>{
  const h=await readyWalk();
  await h.see(0,6);
  h.guide.setPanelOpen(true);
  h.press(33);
  await h.see(0,18);
  assert.equal(h.frames.at(-1),"clear");
  assert.ok(h.guide.preview.includes("knights/0/"));
  assert.equal(h.guide.progress.countdown,undefined);
  assert.equal(h.guide.progress.index,0);
  h.guide.setPanelOpen(false);
  await h.see(0,9);
  assert.equal(h.guide.progress.index,1);
  assert.equal(h.positions.at(-1),"right");
  assert.ok(h.frames.at(-1).includes("knights/1/"));
  assert.equal(h.trackers.length,1);
  h.guide.close();
});

test("explicit correction bindings handle the previous automatic stop",async()=>{
  const h=await readyWalk();
  h.guide.configure({bindings:{L4:"undoRecent",R4:"confirmRecent",L5:"none",R5:"none"}});
  await h.see(0,9);
  assert.equal(h.guide.recentIndex,0);
  h.press(45);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  assert.equal(h.guide.progress.index,1);
  await h.see(1,9);
  h.press(44);
  assert.equal(h.guide.progress.index,1);
  assert.deepEqual(h.guide.progress.visited,[]);
  await h.see(1,12);
  assert.equal(h.guide.progress.index,1);
  h.guide.close();
});

test("layered targets require manual confirmation even with a matching horizontal fix",async()=>{
  const h=await readyWalk();
  const point=h.guide.route.points[0];
  const layer=point.layer;
  point.layer=1;
  await h.see(0,12);
  assert.equal(h.guide.progress.index,0);
  assert.deepEqual(h.guide.progress.visited,[]);
  if (layer === undefined) delete point.layer;
  else point.layer=layer;
  h.guide.close();
});

test("default confirmation remembers the most recently auto-visited target",async()=>{
  const h=await readyWalk();
  await h.see(0,9);
  assert.equal(h.guide.recentIndex,0);
  h.press(45);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  assert.deepEqual(h.guide.progress.visited,[]);
  assert.equal(h.guide.progress.index,1);
  h.guide.close();
});

async function withGrips() {
  const h=harness({online:false,buttons:true,auto:true});
  h.rpc.set_back_keys=async (session,enabled)=>{h.watches.push([session,enabled]);return true;};
  await h.guide.start();
  h.guide.begin();
  await flush();
  assert.equal(h.watches.length,1);
  assert.ok(h.watches[0][1]);
  assert.equal(h.steamInput(),undefined);
  return h;
}

test("all four physical grips work without a Steam mapping and verify only completed presses",async()=>{
  const h=await withGrips(), g=h.guide;
  h.grip(2); h.grip(0); // already held on entry
  assert.match(g.inputStatus,/直接读取/);
  assert.ok(g.inputAvailable && !g.keysVerified);
  h.grip(4); h.grip(4);
  assert.equal(g.paused,false);
  h.grip(0);
  assert.ok(g.paused && g.verifiedButton("L5") && !g.verifiedButton("R4"));
  h.grip(4); h.grip(0);
  assert.equal(g.paused,false);
  h.grip(2); h.grip(2); h.grip(0); h.grip(0);
  assert.deepEqual(g.progress.collected,[2118]);
  assert.equal(g.progress.index,1);
  h.grip(1); h.grip(0);
  assert.equal(g.progress.index,0);
  g.move("next");
  h.grip(8); h.grip(0);
  assert.ok(g.verifiedButton("R5") && g.verifiedButton("L4") && g.verifiedButton("R4"));
  assert.equal(g.progress.visited.length,1);
  assert.equal(h.watches.length,1);
  g.close();
  assert.deepEqual(h.watches.at(-1),[h.watches[0][0],false]);
  assert.equal(h.events.size,0);
});

test("Steam fallback and direct reports cannot combine strokes or double-advance after reconnection",async()=>{
  const h=await withGrips(), g=h.guide;
  h.grip("denied");
  assert.match(g.inputStatus,/无权.*Steam/);
  const old=h.steamInput();
  h.button(45,true);
  h.grip(2); h.grip(0);
  assert.equal(h.steamInput(),undefined);
  old(0,45,true); old(0,45,false);
  assert.equal(g.progress.index,0);
  h.grip(2); h.grip("disconnected"); h.button(45,false);
  assert.equal(g.progress.index,0);
  h.button(45,true); h.button(45,false);
  assert.equal(g.progress.index,1);
  h.grip(0);
  assert.ok(!g.keysVerified && !h.steamInput());
  h.grip(2); h.grip(0);
  assert.equal(g.progress.index,2);
  g.close();
});

test("menus, Steam chords, delayed events and a game switch cancel pending physical releases",async()=>{
  const h=await withGrips(), g=h.guide;
  h.grip(0);
  h.grip(2); h.grip(-1); h.grip(2); h.grip(0);
  h.grip(2); g.setPanelOpen(true); g.setPanelOpen(false); h.grip(0);
  h.window.SteamUIStore={GetFocusedWindowInstance:()=>({MenuStore:{IsAnySideMenuVisible:()=>true}})};
  h.grip(2); h.grip(0);
  delete h.window.SteamUIStore;
  h.grip(2,80000); h.grip(0);
  h.grip(2); h.grip(0,80000);
  h.grip(2); h.steam.MainRunningApp=undefined; h.grip(0);
  assert.ok(!g.keysVerified && !g.progress.collected.length);
  h.tick();
  assert.equal(h.events.size,0);
  assert.ok(!g.inputAvailable);
  g.close();
});

test("a repaint before the wake heartbeat reattaches grips only once to the new overlay",async()=>{
  const h=await withGrips(), g=h.guide;
  const first=h.watches[0][0];
  h.grip(0); h.grip(2);
  h.rpc.show_overlay=async()=>({ok:true,generation:2});
  g.configure({size:"large"});
  await flush();
  assert.equal(h.watches.length,3);
  assert.deepEqual(h.watches[1],[first,false]);
  assert.notEqual(h.watches[2][0],first);
  h.grip(0);
  assert.equal(g.progress.index,0);
  h.grip(2); h.grip(0);
  await flush();
  assert.equal(g.progress.index,1);
  assert.equal(h.watches.length,3);
  g.close();
});

test("disabled bindings, stale listener callbacks and old sessions cannot act after re-enabling grips",async()=>{
  const h=await withGrips(), g=h.guide;
  const old=h.events.get("back_keys"), first=h.watches[0][0];
  h.grip(0); h.grip(2);
  g.configure({bindings:{L4:"none",L5:"none",R4:"none",R5:"none"}});
  assert.equal(h.events.size,0);
  assert.deepEqual(h.watches.at(-1),[first,false]);
  g.configure({bindings:{L4:"collect",L5:"none",R4:"none",R5:"none"}});
  assert.notEqual(h.watches.at(-1)[0],first);
  h.grip(0); h.grip(2); h.grip(0);
  old(first,1,100000); old(first,0,100000);
  h.grip(1,100000,first); h.grip(0,100000,first);
  assert.equal(g.progress.index,0);
  h.grip(1); h.grip(0);
  assert.equal(g.progress.index,1);
  g.configure({buttons:false});
  assert.ok(!g.keysVerified && !g.inputAvailable && !h.events.size);
  g.close();
});

test("each assigned back key performs its selected action on release",async()=>{
  const h=await readyWalk();
  await h.see(0,3);
  h.press(32);
  await h.see(0,12);
  assert.equal(h.guide.paused,true);
  h.press(32);
  assert.equal(h.guide.paused,false);
  h.press(33);
  assert.deepEqual(h.guide.progress.visited,[2118]);
  assert.equal(h.guide.progress.index,1);
  h.button(33,true);
  h.guide.move("next");
  h.button(33,false);
  assert.equal(h.guide.progress.collected.length,0);
  h.guide.close();
});

test("custom back key assignments are independent and reset verification",async()=>{
  const h=await readyWalk();
  assert.ok(h.guide.inputAvailable && !h.guide.keysVerified);
  h.guide.configure({bindings:{L4:"none",R4:"collect",L5:"none",R5:"none"}});
  h.button(45,true,0);
  h.button(45,false,1);
  assert.equal(h.guide.keysVerified,false);
  assert.equal(h.guide.progress.collected.length,0);
  h.button(45,false,0);
  assert.equal(h.guide.keysVerified,true);
  assert.deepEqual(h.guide.progress.collected,[2118]);
  h.guide.configure({bindings:{L4:"none",R4:"none",L5:"none",R5:"collect"}});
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
