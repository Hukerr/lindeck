import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import ts from "typescript";
import { readFileSync } from "node:fs";
import * as vision from "../src/vision.ts";

// Fake the Decky RPC and timers. No live video device or Steam UI is involved.
const source = readFileSync(new URL("../src/tracking.ts", import.meta.url), "utf8");
const program = ts.transpileModule(source, { compilerOptions:{
  target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.CommonJS,
}}).outputText;

function frame(pointer = true) {
  const raw = Buffer.alloc(160*160*3);
  if (pointer) {
    for (let y=75; y<85; y++) for (let x=75; x<85; x++) raw.set([20,200,255],(y*160+x)*3);
  }
  return { ok:true, screen_width:1280, screen_height:800, rgb:raw.toString("base64") };
}

function harness() {
  const timers = new Map(), events = [], errors = [], calls = [];
  let seq=0, now=0;
  const io = {
    capture_minimap: async () => frame(),
    stop_capture: async () => {},
    allowed: true,
    heading: { degrees:90 },
    fix:{x:7,y:3,score:.85,margin:.3,span:357},
  };
  const mods = {
    "@decky/api": { callable: name => (...args) => {calls.push(name); return io[name](...args);} },
    "./vision": {...vision, Locator:class {async locate() {return io.fix;}}},
    "./heading": {estimateHeading:()=>io.heading},
    "./hud": {chartFor:async()=>({canvas:{getContext:()=>({getImageData:()=>({data:[]})})}})},
  };
  const exports = {};
  vm.runInNewContext(program,{
    exports, Uint8ClampedArray, atob, require:id=>mods[id], performance:{now:()=>now},
    setTimeout(fn,ms) {timers.set(++seq,{fn,ms});return seq;},
    clearTimeout(id) {timers.delete(id);},
  });
  const t=new exports.Tracking(vision.calibration(),()=>io.allowed,
    async event=>events.push(event),reason=>{ errors.push(reason); t.close(); });
  return { t,io,calls,events,errors,timers, async next(stale=false) {
    const [id, timer]=[...timers.entries()].find(([,v])=>stale?v.ms===1600:v.ms!==1600);
    now+=timer.ms;
    timers.delete(id);
    timer.fn();
    await new Promise(resolve=>setImmediate(resolve));
  }};
}

test("location acquires twice, heading may be unknown, black frames remove the fix",async()=>{
  const h=harness();
  await h.t.start({});
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,7);
  h.io.heading=null;
  await h.next();
  assert.equal(h.events.at(-1).heading,null);
  assert.equal(h.events.at(-1).fix.y,3);
  h.io.capture_minimap=async()=>frame(false);
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  h.t.close();
  assert.equal(h.timers.size,0);
  assert.equal(h.calls.at(-1),"stop_capture");
});

test("stop, loss of game or recalibration discards pending screen data",async()=>{
  for (const method of ["stop","switch","recalibrate"]) {
    const h=harness();
    let resolve;
    h.io.capture_minimap=()=>new Promise(r=>{resolve=r;});
    const start=h.t.start({});
    await new Promise(r=>setImmediate(r));
    if (method==="stop") h.t.close();
    if (method==="switch") h.io.allowed=false;
    if (method==="recalibrate") h.t.recalibrate(vision.calibration({dx:2}));
    resolve(frame());
    await start;
    assert.equal(h.events.length,0);
    h.t.close();
    assert.equal(h.timers.size,0);
    assert.equal(h.calls.filter(n=>n==="stop_capture").length,1);
  }
});

test("watchdog drops stale guidance and a capture failure releases the worker",async()=>{
  const h=harness();
  await h.t.start({});
  await h.next();
  await h.next(true);
  assert.equal(h.events.at(-1).fix,null);
  h.io.capture_minimap=async()=>({ok:false,error:"source lost"});
  await h.next();
  assert.deepEqual(h.errors,["source lost"]);
  assert.equal(h.calls.at(-1),"stop_capture");
  assert.equal(h.timers.size,0);
});
