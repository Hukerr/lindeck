import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { createHash } from "node:crypto";
import ts from "typescript";
import { readFileSync } from "node:fs";
import * as vision from "../src/vision.ts";
import { reliable } from "../src/journey.ts";
import { buildPlans } from "../src/planner.ts";

// Fake the Decky RPC and timers. No live video device or Steam UI is involved.
const source = readFileSync(new URL("../src/tracking.ts", import.meta.url), "utf8");
const program = ts.transpileModule(source, { compilerOptions:{
  target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.CommonJS,
}}).outputText;

function frame(pointer = true, texture = true) {
  const raw = Buffer.alloc(160*160*3);
  if (pointer) {
    if (texture) for (let i=0;i<160*160;i++) raw.set([60,115+i%71,69],i*3);
    for (let y=75; y<85; y++) for (let x=75; x<85; x++) raw.set([20,200,255],(y*160+x)*3);
  }
  return { ok:true, screen_width:1280, screen_height:800, rgb:raw.toString("base64") };
}

function harness(online=true) {
  const timers = new Map(), events = [], errors = [], calls = [], previews=[];
  const areas = [], scans = [], pending = [], requests = [];
  const canvas = {getContext:()=>({getImageData:()=>({data:[]})})};
  let seq=0, now=0;
  const io = {
    capture_minimap: async () => frame(),
    cached_regions: async () => [],
    stop_capture: async () => {},
    allowed: true,
    heading: { degrees:90 },
    fix:{x:7,y:3,score:.85,margin:.3,span:357},
    load: async area => ({...area,canvas}),
  };
  const mods = {
    "@decky/api": { callable: name => (...args) => {calls.push(name); return io[name](...args);} },
    "./vision": {...vision, Locator:class {
      constructor(_pixels,_side,area) {this.area=area;}
      async locate() {return io.fix;}
    }, locateAmong:async (refs,_pixels,hint,_cancelled,_scale,confirm)=>{
      scans.push({centers:refs.map(ref=>ref.area.x),hint,confirm});
      if (!io.fix || (hint && Math.abs(io.fix.x-hint.x)>34)) return null;
      return refs.some(ref=>Math.max(Math.abs(io.fix.x-ref.area.x),Math.abs(io.fix.y-ref.area.y))<355) ? io.fix : null;
    }},
    "./journey": {reliable},
    "./heading": {estimateHeading:()=>io.heading},
    "./hud": {chartFor:async(_route,network)=>{
      requests.push({network,now});return io.load({x:0,y:0,span:512});
    }, chartForArea:async (area,_city,network)=>{
      requests.push({network,now});
      areas.push({...area}); return io.load(area);
    }},
  };
  const exports = {};
  vm.runInNewContext(program,{
    exports, Uint8ClampedArray, atob, require:id=>mods[id], performance:{now:()=>now},
    document:{get hidden(){return io.hidden;}},
    setTimeout(fn,ms) {timers.set(++seq,{fn,ms});return seq;},
    clearTimeout(id) {timers.delete(id);},
  });
  const t=new exports.Tracking(vision.calibration(),()=>io.allowed,
    async (event,pixels)=>{events.push(event);previews.push(pixels);},reason=>{ errors.push(reason); t.close(); },
    message=>pending.push(message),online,()=>!!io.full);
  return { t,io,calls,events,errors,timers,areas,scans,pending,requests,previews,get now(){return now;},
    elapse(ms){now+=ms;},
    async advance(ms) {
      const until=now+ms;
      while(now<until) await this.next();
    }, async next(stale=false) {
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

const zone = {start:{x:0,y:0},points:[{x:7,y:3},{x:1879,y:25}]};
const anchors = [{x:633,y:15},{x:1890,y:30},{x:-1280,y:0}];

test("changing the target never fabricates a fix and teleporting requires two fresh frames",async()=>{
  const h=harness();
  await h.t.start(zone,0,anchors);
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,7);
  h.t.focus(zone.points[1],zone.points[0]);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,7);
  assert.equal(h.events.at(-1).chart.x,0);
  assert.equal(h.areas.length,1);
  await h.advance(750-h.now);
  assert.equal(h.requests[1].now,750);
  assert.equal(h.areas.at(-1).x,1920);
  h.io.fix={...h.io.fix,x:1837,y:43};
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,1837);
  assert.equal(h.events.at(-1).chart.x,1920);
  assert.ok(h.areas.every(a=>a.x%640===0 && a.y%640===0 && a.span===1024));
  assert.equal(h.scans.at(-1).hint.x,1837);
  h.t.close();
});

test("single-route charts do not switch to an empty regional cache",async()=>{
  const h=harness();
  await h.t.start(zone);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  assert.equal(h.t.retarget(zone,anchors),false);
  h.t.close();
});

test("changing the active route keeps the current chart and lock while prioritising the next area",async()=>{
  const h=harness();
  await h.t.start(zone,0,anchors);
  await h.next();
  const chart=h.events.at(-1).chart;
  const next={start:{x:-1300,y:5},points:[{x:-1340,y:0}]};
  assert.ok(h.t.retarget(next,anchors));
  h.t.focus(next.points[0],next.start);
  h.io.fix={...h.io.fix,x:11};
  await h.next();
  assert.equal(h.events.at(-1).chart,chart);
  assert.ok(h.events.at(-1).fix.x>7);
  assert.ok(!h.calls.includes("stop_capture"));
  await h.advance(800);
  assert.equal(h.areas[1].x,-1280);
  assert.ok(!h.t.retarget(next,[]));
  h.t.close();
  assert.ok(!h.t.retarget(zone,anchors));
});

test("a different official map must restart its chart and locator",async()=>{
  const h=harness();
  const surface={...zone,mapId:2};
  const underground={...zone,mapId:7};
  await h.t.start(surface,0,anchors);
  await h.next();
  const chart=h.events.at(-1).chart;
  assert.equal(h.t.retarget(underground,anchors),false);
  assert.equal(h.events.at(-1).chart,chart);
  h.t.close();
});

test("sparse frames cover both terrain filters and the full heading detector, with fresh repeats only after lock",async()=>{
  const h=harness();
  const indices=vision.sampleIndices();
  const pairs=Array.from(indices,p=>[p%160,Math.floor(p/160)]).flat();
  assert.equal(indices.length,5337);
  assert.equal(createHash("sha256").update(Buffer.from(pairs)).digest("hex"),
    "55f0cb39f8cb85bc97fd5f5c90d51e0fd9f543a235fad1f2bef1c2bd8ed90c90");
  const token="0".repeat(32);
  const raw=Buffer.from(frame().rgb,"base64");
  const sparse=Buffer.concat(Array.from(indices,i=>raw.subarray(i*3,i*3+3))).toString("base64");
  const requested=[];
  h.io.capture_minimap=async area=>{
    requested.push(area.samples);
    if(area.samples===undefined)return frame();
    return {ok:true,token,screen_width:1280,screen_height:800,rgb:area.samples===token ? undefined : sparse};
  };
  await h.t.start(zone,0,[zone.start]);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  assert.equal(h.now,33);
  for(let i=0;i<6;++i) await h.next();
  assert.equal(h.scans.length,2);
  assert.deepEqual(requested.slice(0,3),["","",token]);
  assert.equal(h.events.at(-1).heading,90);
  await h.next();
  assert.equal(h.now,8*33); // first watch, worker returns early on movement
  assert.ok(h.previews.every(p=>p===undefined));
  h.io.full=true;
  await h.next();
  assert.equal(requested.at(-1),undefined);
  assert.equal(h.previews.at(-1).length,160*160*4);
  h.io.full=false;
  await h.next();
  assert.equal(requested.at(-1),"");
  h.t.recalibrate(vision.calibration({dx:5}));
  await h.next();
  assert.equal(requested.at(-1),"");
  assert.equal(h.events.at(-1).fix,null);
  h.t.close();
  assert.ok(h.t.pixels.every(x=>x===0));
});

test("turning in place only rechecks the arrow, but any terrain change forces a fresh search",async()=>{
  const h=harness();
  const indices=vision.sampleIndices();
  const raw=Buffer.from(frame().rgb,"base64");
  let n=0;
  const mutate=(x,y)=>{raw[(160*y+x)*3]^=1;};
  h.io.capture_minimap=async()=>({ok:true,screen_width:1280,screen_height:800,
    token:(++n).toString(16).padStart(32,"0"),
    rgb:Buffer.concat(Array.from(indices,i=>raw.subarray(3*i,3*i+3))).toString("base64")});
  await h.t.start(zone,0,[zone.start]);
  await h.next();
  assert.equal(h.scans.length,2);
  for(let i=1;i<=8;i++){
    h.io.heading={degrees:90+i*5};
    mutate(80,79);
    await h.next();
    assert.equal(h.events.at(-1).heading,90+i*5);
  }
  assert.equal(h.scans.length,2);
  assert.equal(h.now,9*33);
  mutate(80,99);
  await h.next();
  assert.equal(h.scans.length,3);
  h.t.focus(zone.start);
  await h.next();
  assert.equal(h.scans.length,4);
  for(let y=75;y<85;++y) raw.fill(0,(160*y+75)*3,(160*y+85)*3);
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  assert.equal(h.events.at(-1).heading,null);
  h.t.close();
});

test("fast turns briefly increase cadence, but wraparound, jitter and standing still do not",async()=>{
  const h=harness();
  const raw=Buffer.from(frame().rgb,"base64");
  const sparse=Buffer.concat(Array.from(vision.sampleIndices(),i=>raw.subarray(i*3,i*3+3))).toString("base64");
  let n=0;
  h.io.capture_minimap=async()=>({ok:true,screen_width:1280,screen_height:800,
    token:(++n).toString(16).padStart(32,"0"),rgb:sparse});
  h.io.heading={degrees:359};
  await h.t.start(zone,0,[zone.start]);
  await h.next();
  const delay=()=>[...h.timers.values()].find(v=>v.ms!==1600).ms;
  h.io.heading={degrees:1};
  await h.next();
  assert.equal(delay(),33);
  h.io.heading={degrees:61};
  await h.next();
  assert.equal(delay(),17);
  for(let i=0;i<9;++i) await h.next();
  assert.equal(delay(),33);
  for(let i=0;i<4;++i) await h.next();
  assert.equal(delay(),33);
  // A 12° jump over a long interval does not justify a 60 Hz burst.
  h.io.heading={degrees:73};
  await h.next();
  assert.equal(delay(),33);
  for(let i=0;i<4;++i) { h.io.heading.degrees+=12; h.elapse(25); await h.next(); }
  assert.equal(delay(),33);
  h.io.heading={degrees:151};
  await h.next();
  assert.equal(delay(),17);
  h.io.heading=null;
  await h.next();
  assert.equal(delay(),33);
  h.t.close();
});

test("walking and fresh candidates use the worker clock, obscured samples wake on change without carrying a fix",async()=>{
  const h=harness(), calls=[];
  const answer=(seen,token)=>{
    const raw=Buffer.from(frame(seen).rgb,"base64");
    return {...frame(),token:token.repeat(32),
      rgb:Buffer.concat(Array.from(vision.sampleIndices(),i=>raw.subarray(i*3,i*3+3))).toString("base64")};
  };
  const live=answer(true,"a"), menu=answer(false,"b");
  let next=live;
  h.io.capture_minimap=async area=>{
    calls.push(area);
    return area.samples===next.token ? {...next,rgb:undefined} : next;
  };
  const delay=()=>[...h.timers.values()].find(v=>v.ms!==1600).ms;
  await h.t.start(zone,0,[zone.start]);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  next=menu;
  await h.next();
  for (let i=0;i<4;++i){
    assert.equal(h.events.at(-1).fix,null);
    assert.equal(h.events.at(-1).heading,null);
    assert.ok(delay()<=34,delay());
    await h.next();
    assert.equal(calls.at(-1).pace,"watch");
    assert.equal(calls.at(-1).samples,menu.token);
  }
  next=live;
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  assert.ok(delay()<=34);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  assert.ok(delay()<=34);
  assert.equal(h.errors.length,0);
  next=menu;
  await h.next();
  h.elapse(5000);
  for (let i=0;i<4;i++)await h.next();
  assert.ok(delay()>=200);
  assert.equal(calls.at(-1).pace,undefined);
  h.t.recalibrate(vision.calibration({dx:1}));
  await h.next();
  assert.equal(calls.at(-1).samples,"");
  h.t.close();
});

test("cache sweep tests fresh cells promptly and validates a hit against multiple regions",async()=>{
  const h=harness();
  const pins=Array.from({length:14},(_,i)=>({x:640*(i+1),y:0}));
  h.io.cached_regions=async refs=>refs.map((_,i)=>i);
  h.io.fix={...h.io.fix,x:pins.at(-1).x};
  await h.t.start(zone,0,pins);
  for(let i=0;i<30 && !h.events.at(-1).fix;i++)await h.next();
  assert.ok(h.events.at(-1).fix);
  const scans=h.scans.reduce((n,r)=>n+r.centers.length,0);
  assert.ok(scans<=25,"visited "+scans+" windows");
  assert.ok(h.scans.at(-1).confirm && h.scans.at(-1).centers.length>=2);
  assert.equal(h.requests.filter(r=>r.network).length,1);
  assert.ok(h.now<900);
  h.t.close();
});

test("each native source pixel is sent once and expanded at the exact detector offsets",async()=>{
  const h=harness();
  for(const [w,height] of [[119,119],[104,93],[160,130],[117,160],[119,119]]){
    const raw=[], ids=new Map();
    const expected=[];
    for(const p of vision.sampleIndices()){
      const x=Math.floor((p%160+.5)*w/160), y=Math.floor((Math.floor(p/160)+.5)*height/160);
      const key=x+y*w;
      const color=[x+20,100+y%100,90];
      if(!ids.has(key)){ ids.set(key,true); raw.push(...color); }
      expected.push([p,color]);
    }
    if(w===119) assert.equal(ids.size,3373);
    h.io.capture_minimap=async()=>({ok:true,screen_width:1280,screen_height:800,
      token:"b".repeat(32),grid:[w,height],rgb:Buffer.from(raw).toString("base64")});
    if(!h.events.length) await h.t.start({});
    else await h.next();
    for(const [p,color] of expected) assert.deepEqual([...h.t.pixels.slice(4*p,4*p+4)],[...color,255]);
  }
  assert.deepEqual(h.errors,[]);
  h.io.capture_minimap=async()=>({ok:true,screen_width:1280,screen_height:800,
    token:"b".repeat(32),grid:[119,119],rgb:"AAAA"});
  await h.next();
  assert.equal(h.errors.length,1);
  assert.equal(h.timers.size,0);
});

test("a hidden panel paces motion, idle and occlusion without waiting on throttled page timers",async()=>{
  const h=harness(), requests=[], replies=[];
  const token="a".repeat(32);
  const raw=Buffer.from(frame().rgb,"base64");
  const sparse=Buffer.concat(Array.from(vision.sampleIndices(),i=>raw.subarray(i*3,i*3+3))).toString("base64");
  h.io.hidden=true;
  h.io.capture_minimap=(area,wait)=>new Promise(resolve=>{
    requests.push({area,wait}); replies.push(resolve);
  });
  const start=h.t.start(zone,0,[zone.start]);
  await new Promise(resolve=>setImmediate(resolve));
  const give=async visible=>{
    assert.equal(replies.length,1);
    const {area,wait}=requests.at(-1);
    h.elapse(Math.max(42,wait));
    replies.shift()(visible ? {ok:true,token,screen_width:1280,screen_height:800,
      rgb:area.samples===token ? undefined : sparse} : frame(false));
    await new Promise(resolve=>setImmediate(resolve));
    assert.ok([...h.timers.values()].every(item=>item.ms===1600));
  };
  await give(true);
  await start;
  await give(true);
  assert.equal(requests.at(-1).wait,0); // capture.py enforces 30 Hz
  for(let n=0;n<6;++n)await give(true);
  assert.ok(h.events.at(-1).fix);
  assert.equal(requests.at(-1).wait,0);
  assert.equal(requests.at(-1).area.pace,"watch");
  h.io.heading={degrees:270};
  const turnToken="c".repeat(32);
  h.elapse(33);
  replies.shift()({ok:true,token:turnToken,screen_width:1280,screen_height:800,rgb:sparse});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(h.events.at(-1).heading,270);
  assert.equal(requests.at(-1).wait,0);
  assert.equal(requests.at(-1).area.pace,"turn");
  await give(false);
  assert.equal(h.events.at(-1).fix,null);
  await give(false);
  await give(false);
  assert.equal(requests.at(-1).area.pace,undefined);
  assert.equal(requests.at(-1).wait,350); // the prior delay is outside the processing budget
  await give(true);
  assert.equal(h.events.at(-1).fix,null);
  await give(true);
  assert.ok(h.events.at(-1).fix);
  const count=h.events.length;
  h.t.close();
  await give(true);
  assert.equal(h.events.length,count);
  assert.equal(replies.length,0);
});

test("cold searches progressively cover anchors and an occlusion hides all directions",async()=>{
  const h=harness();
  h.io.fix={...h.io.fix,x:-1297,y:28};
  await h.t.start(zone,0,anchors);
  for (let i=0;i<16 && !h.events.at(-1).fix;i++) await h.next();
  assert.equal(h.events.at(-1).fix.x,-1297);
  assert.ok(h.scans.every(s=>s.centers.length<=3));
  assert.ok(h.areas.length<=4);
  h.io.capture_minimap=async()=>frame(false);
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  assert.equal(h.events.at(-1).heading,null);
  h.io.capture_minimap=async()=>frame();
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,-1297);
  h.t.close();
});

test("a cold search can find an already cached distant chart before the next download",async()=>{
  const h=harness();
  const pins=Array.from({length:25},(_,i)=>({x:(i+1)*640,y:0}));
  const far=pins.at(-1);
  h.io.cached_regions=async centers=>{
    assert.ok(centers.every(([x,y])=>x%640===0 && y%640===0));
    return [centers.findIndex(([x])=>x===far.x)];
  };
  h.io.fix={...h.io.fix,x:far.x-29};
  await h.t.start(zone,0,pins);
  for(let i=0;i<6 && !h.events.at(-1).fix;i++) await h.next();
  assert.equal(h.events.at(-1).fix?.x,far.x-29);
  assert.equal(h.calls.filter(s=>s==="cached_regions").length,1);
  assert.equal(h.requests.filter(r=>r.network).length,1);
  assert.ok(h.requests.some(r=>!r.network));
  assert.ok(h.now<750);
  h.t.close();
});

test("an invalid cache hint cannot block normal downloads or promote a false fix",async()=>{
  const h=harness();
  h.io.fix=null;
  h.io.cached_regions=async()=>[1,-1,100];
  const load=h.io.load;
  h.io.load=async area=>{
    if (!h.requests.at(-1).network) throw Error("evicted");
    return load(area);
  };
  await h.t.start(zone,0,anchors);
  await h.advance(2000);
  assert.ok(h.requests.some(r=>!r.network));
  assert.ok(h.requests.filter(r=>r.network).length>1);
  assert.ok(h.events.every(r=>r.fix===null && r.heading===null));
  assert.equal(h.errors.length,0);
  h.t.close();
});

test("calibration refreshes while the marker is outside the centre and doesn't scan unrelated areas",async()=>{
  const h=harness();
  h.io.full=true;
  const original=h.io.fix;
  h.io.fix=null;
  h.io.capture_minimap=async()=>frame(false);
  await h.t.start(zone,0,anchors);
  for(let n=0;n<6;n++) await h.next();
  assert.equal(h.now,750);
  h.io.capture_minimap=async()=>frame();
  for(let n=0;n<10;n++) await h.next();
  assert.equal(h.now,2000);
  assert.equal(h.requests.length,1);
  assert.equal(h.scans.length,0);
  assert.ok(h.previews.every(p=>p?.length===160*160*4));
  assert.ok(h.events.every(e=>e.fix===null));
  h.io.full=false;
  h.io.fix=original;
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  h.t.close();
});

test("search progress, calibration and occlusion are distinct from an actual position",async()=>{
  const h=harness();
  const prior=h.io.fix;
  h.io.fix=null;
  await h.t.start(zone,0,anchors);
  assert.match(h.events.at(-1).status,/搜.*1\/4/);
  await h.advance(4800);
  assert.ok(h.events.some(e=>e.help?.includes("北向上")));
  assert.ok(h.events.every(e=>!e.fix && e.heading===null));
  h.io.capture_minimap=async()=>frame(false);
  await h.next();
  assert.match(h.events.at(-1).status,/未见角色箭头/);
  const count=h.requests.length;
  for(let i=0;i<5;++i) await h.next();
  assert.equal(h.requests.length,count);
  h.io.capture_minimap=async()=>frame();
  h.io.fix=prior;
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  assert.ok(!h.events.at(-1).help);
  h.t.close();
});

test("a weak local resemblance cannot freeze the repeat token or suppress reacquisition",async()=>{
  for (const rejected of [{score:.62},{margin:.04}]) {
    const h=harness();
    const good=h.io.fix;
    await h.t.start(zone,0,anchors);
    await h.next();
    assert.ok(h.events.at(-1).fix);
    h.io.fix={...good,...rejected};
    await h.next();
    assert.equal(h.events.at(-1).fix,null);
    assert.equal(h.t.repeat,undefined);
    await h.advance(1800);
    assert.ok(h.requests.length>1);
    assert.ok(h.events.at(-1).help?.includes("北向上"));
    assert.ok(h.events.slice(2).every(e=>!e.fix && e.heading===null));
    h.io.fix=good;
    await h.next();
    assert.equal(h.events.at(-1).fix,null);
    await h.next();
    assert.equal(h.events.at(-1).fix?.x,good.x);
    h.t.close();
  }
});

test("first candidate after a long regional search gets a confirmation frame before more downloads",async()=>{
  const h=harness(), found=h.io.fix;
  h.io.fix=null;
  await h.t.start(zone,0,anchors);
  for(let i=0;i<6;i++) await h.next();
  assert.ok(h.events.at(-1).help);
  h.io.fix=found;
  h.elapse(900);
  const n=h.requests.length;
  await h.next();
  const candidate=h.events.at(-1);
  assert.equal(candidate.status,"正在确认位置");
  assert.equal(candidate.fix,null);
  assert.equal(candidate.help,undefined);
  assert.equal(h.requests.length,n);
  await h.next();
  assert.equal(h.events.at(-1).fix?.x,found.x);
  h.t.close();
});

test("alternating strong lookalikes cannot keep a route in confirmation forever",async()=>{
  const h=harness();
  await h.t.start(zone,0,anchors);
  for(let i=0;i<14;i++){
    h.io.fix={...h.io.fix,x:i%2 ? 7 : 30};
    await h.next();
  }
  assert.ok(h.events.every(e=>!e.fix && e.heading===null));
  assert.match(h.events.at(-1).status,/搜图|位置不稳/);
  assert.ok(h.events.at(-1).help);
  assert.ok(h.requests.length>1);
  h.t.close();
});

test("a late reference never restarts capture after close",async()=>{
  const h=harness();
  let resume;
  h.io.load=async area=>new Promise(resolve=>{resume=()=>resolve({...area});});
  const pending=h.t.start(zone,0,anchors);
  await new Promise(resolve=>setImmediate(resolve));
  h.t.close();
  resume();
  await pending;
  assert.deepEqual(h.calls,["stop_capture"]);
  assert.equal(h.events.length,0);
  assert.equal(h.timers.size,0);
});

test("failed first chart retries before capture and respects cancellation",async()=>{
  for (const close of [false,true]) {
    const h=harness();
    const load=h.io.load;
    h.io.load=async()=>{throw Error("timeout");};
    await h.t.start(zone,0,anchors);
    assert.equal(h.calls.length,0);
    assert.equal(h.requests.length,1);
    assert.match(h.pending.at(-1),/重试/);
    if (close) {
      h.t.close();
      assert.equal(h.timers.size,0);
      assert.deepEqual(h.calls,["stop_capture"]);
      continue;
    }
    h.io.load=load;
    for(let i=0;i<16 && !h.events.at(-1)?.fix;i++) await h.next();
    assert.ok(h.requests[1].now >= 1000);
    assert.ok(h.areas.filter(a=>a.x===0).length>=2);
    assert.equal(h.events.at(-1).fix.x,7);
    assert.equal(h.scans.at(-1).confirm,true);
    assert.deepEqual(h.errors,[]);
    h.t.close();
  }
});

test("persistent failures back off and never start a worker without a usable map",async()=>{
  for (const region of [true,false]) {
    const h=harness();
    h.io.load=async()=>{throw Error("failed");};
    await h.t.start(zone,0,region?anchors:[]);
    for(let i=0; i<10 && h.timers.size;i++) await h.next();
    assert.ok(h.requests.length>=3 && h.requests.length<=6);
    assert.ok(h.requests.at(-1).now>=16000);
    assert.equal(h.timers.size,0);
    assert.deepEqual(h.calls,["stop_capture"]);
    assert.match(h.errors.at(-1),/地图连续加载失败/);
  }
});

test("offline mode reads only local charts, limits misses and works with one cached leg",async()=>{
  const absent=harness(false);
  absent.io.load=async()=>{throw Error("cache miss");};
  await absent.t.start(zone,0,anchors);
  for(let i=0;i<5 && absent.timers.size;i++) await absent.next();
  assert.match(absent.errors.at(-1),/离线参考图/);
  assert.equal(absent.requests.length,4);
  assert.ok(absent.requests.every(r=>r.network===false));
  assert.deepEqual(absent.calls,["stop_capture"]);
  for (const localOnly of [true,false]) {
    const h=harness(false);
    await h.t.start(zone,0,localOnly?[]:anchors);
    await h.next();
    assert.equal(h.events.at(-1).fix.x,7);
    assert.ok(h.requests.every(r=>r.network===false));
    h.t.close();
  }
});

test("menus, a blank map and loss of game cannot cause regional downloads",async()=>{
  const h=harness();
  h.io.capture_minimap=async()=>frame(false);
  await h.t.start(zone,0,anchors);
  for(let i=0;i<7;i++) await h.next();
  assert.match(h.events.at(-1).status,/未见角色箭头/);
  assert.equal(h.areas.length,1);
  assert.equal(h.scans.length,0);
  h.t.focus(zone.points[1],zone.start,{x:-962,y:7});
  h.io.capture_minimap=async()=>frame(true,false);
  for(let i=0;i<5;i++) await h.next();
  assert.match(h.events.at(-1).status,/纹理不足/);
  assert.equal(h.areas.length,1);
  assert.equal(h.scans.length,0);
  h.io.allowed=false;
  h.io.capture_minimap=async()=>frame();
  await h.next();
  assert.equal(h.areas.length,1);
  assert.equal(h.timers.size,0);
  assert.deepEqual(h.calls.slice(-1),["stop_capture"]);
});

test("capture timeouts clear the last guide, recover with two fresh frames, and stop after repeated failures",async()=>{
  const h=harness();
  await h.t.start(zone,0,anchors);
  await h.next();
  assert.ok(h.events.at(-1).fix);
  const timeout=async()=>({ok:false,error:"小地图取帧超时，请重试"});
  h.io.capture_minimap=timeout;
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  assert.equal(h.events.at(-1).heading,null);
  assert.match(h.events.at(-1).status,/重试/);
  h.io.capture_minimap=async()=>frame();
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix.x,7);
  h.io.capture_minimap=timeout;
  for(let i=0;i<3;i++)await h.next();
  assert.equal(h.timers.size,0);
  assert.equal(h.errors.length,1);
  assert.equal(h.calls.at(-1),"stop_capture");
});

test("one pending chart at a time and no same-tile retry storm on an active route",async()=>{
  const h=harness();
  await h.t.start(zone,0,anchors);
  let fail;
  h.io.load=async()=>new Promise((_,reject)=>{ fail=reject; });
  await h.advance(750);
  assert.equal(h.requests.length,2);
  for(let i=0;i<8;i++)await h.next();
  assert.equal(h.requests.length,2);
  fail(Error("temporary outage"));
  await new Promise(resolve=>setImmediate(resolve));
  h.io.load=async area=>({ ...area, canvas:h.events[0].chart.canvas });
  await h.advance(2350);
  assert.equal(h.requests.length,2);
  await h.advance(50);
  assert.equal(h.requests.length,3);
  assert.equal(h.areas[1].x,h.areas[2].x);
  assert.ok(h.events.at(-1).fix);
  h.t.close();
});

test("offline search reaches a cached island beyond the first four anchors without scanning the whole region at once",async()=>{
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  for (const [label,id] of [["蒙德宝箱一览",726],["蒙德神瞳一览",56]]) {
    const plan=plans.find(p=>p.label===label), stop=plan.all.points.find(p=>p.id===id);
    assert.ok(stop && stop.layer===0);
    const cell=vision.publicCells([stop])[0];
    const h=harness(false);
    h.io.fix={...h.io.fix,x:stop.x,y:stop.y};
    const load=h.io.load;
    h.io.load=async area=>{
      if(area.x!==cell.x || area.y!==cell.y) throw Error("not cached");
      return load(area);
    };
    await h.t.start(plan.all,0,plan.anchors);
    assert.equal(h.requests.length,3);
    assert.equal(h.calls.length,0);
    for(let i=0;i<24 && h.timers.size && !h.events.at(-1)?.fix;i++) {
      const before=h.requests.length;
      await h.next();
      assert.ok(h.requests.length-before<=3);
    }
    assert.ok(h.requests.length>4);
    assert.ok(h.requests.every(r=>r.network===false));
    assert.equal(h.events.at(-1)?.fix?.x,stop.x);
    assert.equal(h.events.at(-1)?.fix?.y,stop.y);
    assert.equal(h.errors.length,0);
    h.t.close();
  }
});

test("closing or losing permission stops the next offline cache probes",async()=>{
  const h=harness(false);
  h.io.load=async()=>{ h.io.allowed=false; throw Error("not cached"); };
  await h.t.start(zone,0,anchors);
  assert.equal(h.requests.length,1);
  assert.deepEqual(h.calls,["stop_capture"]);
  assert.equal(h.timers.size,0);
});

test("large mixed routes can find the last offline reference and promote a manually selected evicted cell",async()=>{
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const plan=plans.find(p=>p.nation==="须弥" && p.kind==="mixed");
  const key=({x,y})=>x+"/"+y;
  const stops=new Map(plan.all.points.map(p=>[key(vision.publicCells([p])[0]),p]));
  assert.ok(stops.size>=40);
  const a=harness(false);
  const load=a.io.load;
  a.io.load=async area=>{
    const last=a.t.plan.filter(cell=>stops.has(key(cell))).at(-1);
    if(key(area)!==key(last)) throw Error("not cached");
    const stop=stops.get(key(last));
    a.io.fix={...a.io.fix,x:stop.x,y:stop.y};
    return load(area);
  };
  await a.t.start(plan.all,0,plan.anchors);
  assert.equal(a.requests.length,3);
  for(let i=0;i<30 && a.timers.size && !a.events.at(-1)?.fix;i++) await a.next();
  assert.ok(a.requests.length>=stops.size);
  assert.ok(a.requests.every(r=>r.network===false));
  assert.equal(a.events.at(-1)?.fix?.x,a.io.fix.x);
  assert.equal(a.events.at(-1)?.fix?.y,a.io.fix.y);
  a.t.close();

  // Additional public anchors simulate an expanded region without reducing
  // the production memory cap or depending on exact future atlas totals.
  const h=harness(false);
  h.io.fix=null;
  const extended=[...plan.anchors,...Array.from({length:10},(_,i)=>({x:19200+i*640,y:0}))];
  await h.t.start(plan.all,0,extended);
  for(let i=0;i<150 && h.requests.length<h.t.plan.length;i++) await h.next();
  assert.equal(h.t.cache.size,48);
  assert.equal(h.requests.length,h.t.plan.length);
  const count=h.requests.length;
  const evicted=[...stops].find(([id])=>!h.t.cache.has(id))[1];
  h.t.focus(evicted,plan.all.start);
  h.io.fix={x:evicted.x,y:evicted.y,score:.89,margin:.25,span:357};
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix?.x,evicted.x);
  assert.equal(h.requests.length,count+1);
  assert.equal(h.t.cache.size,48);
  assert.ok(h.t.locators.size>0 && h.t.locators.size<=4);
  for(const [ref,locator] of h.t.locators) {
    assert.equal(h.t.cache.get(key(ref.chart)),ref);
    assert.equal(locator.area.canvas,undefined);
  }
  assert.ok(h.requests.every(r=>r.network===false));
  h.t.close();
});

test("selecting a previously cached destination prioritizes it after an extended loss",async()=>{
  const h=harness(false);
  h.io.fix=null;
  const pins=Array.from({length:12},(_,i)=>({x:(i+1)*640,y:0}));
  await h.t.start(zone,0,pins);
  for(let i=0;i<35;i++) await h.next();
  const stop=pins.at(-1);
  h.t.focus(stop,zone.start);
  h.io.fix={...stop,score:.87,margin:.22,span:357};
  await h.next();
  assert.ok(h.scans.at(-1).centers.includes(stop.x));
  assert.equal(h.events.at(-1).fix,null);
  await h.next();
  assert.equal(h.events.at(-1).fix?.x,stop.x);
  assert.equal(h.requests.length,13);
  h.t.close();
});

test("a large reference sweep does not re-request its evicted windows or let the cache grow indefinitely",async()=>{
  const h=harness();
  h.io.fix=null;
  const pins=Array.from({length:54},(_,i)=>({x:(i%30+1)*640,y:Math.floor(i/30)*640}));
  await h.t.start(zone,0,pins);
  for(let i=0;i<205;i++) await h.next();
  assert.equal(h.requests.length,55);
  assert.equal(new Set(h.areas.map(a=>a.x+"/"+a.y)).size,55);
  assert.ok(h.requests.every((r,i)=>!i || r.now-h.requests[i-1].now>=750));
  assert.ok(h.t.cache.size<=48);
  assert.ok(h.scans.every(r=>r.centers.length<=3));
  assert.equal(h.events.at(-1).fix,null);
  assert.equal(h.events.at(-1).heading,null);
  h.t.close();
  assert.equal(h.t.cache.size,0);
  assert.equal(h.t.locators.size,0);
});

test("permission loss before loading or between retries prevents every subsequent request",async()=>{
  for (const initiallyAllowed of [false,true]) {
    const h=harness();
    h.io.allowed=initiallyAllowed;
    h.io.load=async()=>{throw Error("temporary");};
    await h.t.start(zone,0,anchors);
    h.io.allowed=false;
    if (initiallyAllowed) await h.next();
    assert.equal(h.requests.length,Number(initiallyAllowed));
    assert.equal(h.timers.size,0);
    assert.deepEqual(h.calls,["stop_capture"]);
  }
});
