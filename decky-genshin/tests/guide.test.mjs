import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import * as journey from "../src/journey.ts";
import * as smartRoute from "../src/smartRoute.ts";
import * as collection from "../src/collection.ts";
import * as questLinks from "../src/questLinks.ts";
import { sumeru } from "./sumeru.mjs";
import * as mondProgress from "../src/mondProgress.ts";
import * as mondLinks from "../src/mondLinks.ts";
import { mond } from "./mond.mjs";
import * as northProgress from "../src/northProgress.ts";
import { northern } from "./north.mjs";
import * as natlanProgress from "../src/natlanProgress.ts";
import * as natlanLinks from "../src/natlanLinks.ts";
import { both as natlanMaps } from "./natlan.mjs";
import * as fontaineProgress from "../src/fontaineProgress.ts";
import * as fontaineLinks from "../src/fontaineLinks.ts";
import * as fontaineAbilities from "../src/fontaineAbilities.ts";
import { both as fontaineMaps } from "./fontaine.mjs";
import * as sumeruProgress from "../src/sumeruProgress.ts";
import * as sumeruLinks from "../src/sumeruLinks.ts";
import * as sumeruTips from "../src/sumeruTips.ts";
import * as trips from "../src/sumeruTrips.ts";
import * as inazumaProgress from "../src/inazumaProgress.ts";
import * as inazumaVisits from "../src/inazumaVisits.ts";
import { maps as inazumaMaps } from "./inazuma.mjs";
import * as backkeys from "../src/backkeys.ts";
import * as heading from "../src/heading.ts";
import * as checkpoints from "../src/checkpoints.ts";
import * as returnGuide from "../src/returnPath.ts";
import { buildPlans, guideSources, plannedLeg } from "../src/planner.ts";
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
const questJS=compile("../src/quests.ts");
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
    "./smartRoute": smartRoute, "./collection":collection, "./questLinks":questLinks,
    "./mondProgress":mondProgress,"./mondLinks":mondLinks,
    "./northProgress":northProgress, "./natlanProgress":natlanProgress, "./natlanLinks":natlanLinks,
    "./fontaineProgress":fontaineProgress, "./fontaineLinks":fontaineLinks, "./fontaineAbilities":fontaineAbilities,
    "./sumeruProgress":sumeruProgress, "./sumeruTrips":trips, "./sumeruLinks":sumeruLinks, "./sumeruTips":sumeruTips,
    "./inazumaProgress": inazumaProgress,
    "./inazumaVisits": inazumaVisits,
    "./backkeys": backkeys,
    "./checkpoints": checkpoints,
    "./returnPath": returnGuide,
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
  mods["./quests"] = {};
  mods["./compass"] = {font:n=>n+"px sans-serif"};
  const brush={measureText:s=>({width:s.length*18}),beginPath(){},arcTo(){},closePath(){},moveTo(){},fill(){},fillText(){}};
  const document={createElement:()=>({getContext:()=>brush,toDataURL:()=>"data:image/png;base64,quest"})};
  vm.runInNewContext(questJS, {...environment, document, exports:mods["./quests"]});
  mods["./backInput"] = {};
  vm.runInNewContext(backInput, {...environment, exports:mods["./backInput"]});
  vm.runInNewContext(js, {...environment, exports, performance:{now:()=>now},
    setInterval(fn) { tick = fn; return 1; }, clearInterval() { tick = undefined; },
  });
  return { guide:new exports.Guide(plans,home), steam, frames, encodes, loads, saved, rpc, trackers, permissions, localReads, positions,
    window, watches, events, quests:mods["./quests"], steamInput: () => input,
    grip: (mask,at=now,session=watches.at(-1)?.[0]) => events.get("back_keys")?.(session,mask,at),
    clock: t => { now = t; },
    tick: () => tick?.(), button: (key,down,controller=0) => input?.(controller,key,down) };
}

test("quest links use fixed public destinations and reject arbitrary URLs",()=>{
  const {references,stepNumber,details}=harness().quests;
  const links=references({obc:3538,article:36254237,wiki:163589,video:"BV1uv411P7is"});
  assert.deepEqual(Array.from(links,p=>p[1]),[
    "https://www.miyoushe.com/ys/article/36254237","https://www.bilibili.com/video/BV1uv411P7is/",
    "https://baike.mihoyo.com/ys/obc/content/3538/detail","https://wiki.biligame.com/ys/index.php?curid=163589"
  ]);
  assert.equal(references({obc:-1,article:"1/page",wiki:"https://example.org",video:"BV1/other"}).length,0);
  assert.equal(stepNumber({step:-1,steps:["寻找线索","寻找线索"]}),"");
  assert.equal(details({areaReached:true,direction:"画面右侧 →",metres:4,count:"2/3"}),"已到任务区  ·  2/3");
});

test("quest OCR borrows only the overlay, ignores stale captures and never changes the map bookmark",async()=>{
  const h=harness({enabled:true,buttons:true},capeGuide()), g=h.guide, pending=[];
  h.rpc.capture_quest=(id,ms)=>new Promise(resolve=>pending.push({id,ms,resolve}));
  let stops=0;
  h.rpc.stop_capture=async()=>{stops++};
  await g.start();
  await flush();
  g.shiftAction(1);
  g.begin();
  await flush();
  const map=h.trackers.at(-1);
  const progress=JSON.stringify(g.settings), stage=g.checkpoint.index, saved=h.saved.length;
  assert.ok(map.permitted());
  const key=h.steamInput();
  g.setPanelOpen(true);g.startQuest();
  await flush();
  assert.ok(map.closed && !map.permitted() && !g.inputAvailable && !g.tracking);
  assert.equal(pending.length,0);
  g.setPanelOpen(false);
  await flush();
  assert.equal(pending.length,1);
  assert.equal(pending[0].ms,480);
  assert.equal(h.positions.at(-1),"right");
  assert.equal(h.frames.at(-1),"quest");
  h.tick();g.redraw();g.begin();g.move("collect");
  key?.(0,45,true);key?.(0,45,false);
  await map.output({fix:{x:5,y:7},heading:0,status:"ok"});
  assert.equal(pending.length,1);
  const match={ok:true,state:"active",name:"深锁之迹",step:1,steps:["一同前往地中之盐","与众人交谈"],
    target:"与众人交谈",direction:"画面右侧 →",metres:45};
  pending[0].resolve(match);
  await flush();
  assert.equal(pending.length,2);
  assert.equal(g.quest.reading.target,match.target);
  g.setPanelOpen(true);
  await flush();
  assert.equal(g.quest.reading.direction,"");
  assert.equal(h.frames.at(-1),"clear");
  assert.equal(stops,1);
  pending[1].resolve({...match,name:"stale"});
  await flush();
  assert.equal(g.quest.reading.name,match.name);
  assert.equal(pending.length,2);
  h.window.SteamUIStore={GetFocusedWindowInstance:()=>({MenuStore:{IsAnySideMenuVisible:()=>true}})};
  g.setPanelOpen(false);h.tick();
  await flush();
  assert.equal(pending.length,2);
  delete h.window.SteamUIStore;h.tick();
  await flush();
  assert.equal(pending.length,3);
  assert.equal(pending[0].id,pending[2].id);
  g.endQuest();await flush();
  pending[2].resolve(match);await flush();
  assert.ok(!g.quest && !g.tracking);
  assert.notEqual(h.frames.at(-1),"quest");
  assert.equal(JSON.stringify(g.settings),progress);
  assert.equal(g.checkpoint.index,stage);
  assert.equal(h.saved.length,saved);
  g.close();
});

test("manual quests show a selected step without a capture or map write, including after reopening QAM",async()=>{
  const h=harness({enabled:true,buttons:true},capeGuide()),g=h.guide;
  let captures=0,beats=0;
  h.rpc.capture_quest=()=>{captures++;throw Error("manual mode should never capture")};
  h.rpc.heartbeat=async()=>{beats++;return true;};
  await g.start();await flush();
  g.begin();await flush();
  const before=JSON.stringify(g.settings),saved=h.saved.length;
  const entry={kind:"传说",name:"深锁之迹",chapter:"盐花",story:11022,feed:2014,
    steps:["一同前往地中之盐","与众人交谈","前往封印解除的地方"],
    tips:{0:"向北走"},actions:{1:"找任务人物"},direction:"旧箭头",count:"1/2",areaReached:true,metres:35};
  g.setPanelOpen(true);
  for (const step of [-1,3,1.5,NaN]) assert.equal(g.startQuest({entry,step,follow:false}),false);
  assert.equal(g.startQuest({entry,step:1,follow:false}),true);
  const session=g.quest;
  await flush();
  assert.equal(session.reading.instruction,"找任务人物");
  assert.equal(h.quests.details(session.reading),"");
  assert.ok(!g.tracking && !g.inputAvailable);
  g.setPanelOpen(false);await flush();
  assert.equal(h.frames.at(-1),"quest");
  h.clock(106000);h.tick();await flush();assert.equal(beats,1);
  g.setPanelOpen(true);await flush();assert.equal(h.frames.at(-1),"clear");
  session.seek(0);await flush();
  assert.equal(session.reading.instruction,"向北走");
  assert.equal(session.reading.step,0);
  for(const n of [-1,3,NaN,1.3])session.seek(n);
  assert.equal(session.reading.step,0);
  session.seek(2);session.seek(3);
  g.setPanelOpen(false);await flush();
  assert.equal(session.reading.step,2);
  assert.equal(session.reading.target,entry.steps[2]);
  assert.equal(h.frames.at(-1),"quest");
  g.move("collect");h.tick();await flush();
  assert.equal(JSON.stringify(g.settings),before);
  assert.equal(h.saved.length,saved);
  assert.equal(captures,0);
  g.close();
  session.seek(0);assert.equal(session.reading.step,2);
});

test("fixed task follows only its own unambiguous step and drops stale arrows, captures and titles on switch",async()=>{
  const h=harness(),g=h.guide,reads=[];
  h.rpc.capture_quest=id=>new Promise(done=>reads.push({id,done}));
  h.rpc.stop_capture=async()=>{};
  await g.start();
  const entry={kind:"委托",name:"此路不通？",story:20011,feed:200,steps:["查看详情","与安东尼对话"]};
  const report={ok:true,state:"active",...entry,step:1,target:entry.steps[1],direction:"画面右侧 →",metres:45};
  const push=async r=>{reads.shift().done(r);await flush();};
  assert.ok(g.startQuest());await flush();
  const autoId=reads[0].id;
  assert.ok(g.startQuest({entry,step:0,follow:true}));await flush();
  const pinned=g.quest;
  await push(report);
  assert.notEqual(reads[0].id,autoId);
  assert.equal(pinned.reading.step,0);
  for (const change of [{story:20012},{feed:201},{kind:"传说"},{name:"远足"},{state:"ambiguous"},
      {state:"marker"},{step:2},{step:-1},{steps:["查看详情","不同目标"]}]) {
    await push({...report,...change});
    assert.equal(pinned.reading.step,0);
    assert.equal(h.quests.details(pinned.reading),"");
  }
  await push(report);assert.equal(pinned.reading.direction,report.direction);
  assert.equal(pinned.pin.step,1);
  await push({...report,story:20012,step:0});
  assert.equal(h.quests.details(pinned.reading),"");
  assert.equal(pinned.reading.target,entry.steps[1]);
  pinned.seek(0);assert.equal(pinned.reading.step,1);
  assert.ok(g.startQuest({...pinned.pin,follow:false}));await flush();
  await push({...report,step:0});
  assert.equal(reads.length,0);assert.equal(g.quest.reading.step,1);
  assert.ok(g.startQuest());await flush();
  assert.equal(g.quest.pin,undefined);
  await push({...report,name:"远足",story:99});assert.equal(g.quest.reading.name,"远足");
  g.close();
  await push(report);assert.equal(g.quest,undefined);
});

test("each local quest branch stays manual and every action can be pinned without writing progress",async()=>{
  const h=harness({enabled:true,buttons:true},capeGuide()),g=h.guide;
  let captures=0;
  h.rpc.capture_quest=()=>{captures++;throw Error("no capture for local notes")};
  await g.start();await flush();
  const guides=JSON.parse(readFileSync(new URL("../quest_guides.json",import.meta.url),"utf8"));
  const before=JSON.stringify(g.settings),saved=h.saved.length;
  let pages=0,paths=0;
  g.setPanelOpen(true);
  for(const [wiki,r] of Object.entries(guides)){
    const entry={wiki:Number(wiki),...r,steps:[]};
    for (const path of [undefined,NaN,-1,.1,r.paths.length])
      assert.equal(g.startQuest({entry,path,step:0,follow:false}),false);
    for(const [path,item] of r.paths.entries()){
      paths++;
      const last=item.steps.length-1, pin={entry,path,step:last,follow:false};
      assert.equal(g.startQuest({...pin,follow:true}),false);
      assert.equal(g.startQuest({...pin,step:last+1}),false);
      assert.equal(g.startQuest(pin),true);await flush();
      const session=g.quest;
      assert.equal(session.reading.path.label,item.label);
      assert.equal(session.reading.step,last);
      for(const [j,[head,text]] of item.steps.entries()){
        session.seek(j);
        const page=session.reading;
        assert.equal(page.target,head);
        assert.equal(page.instruction,text);
        assert.equal(h.quests.details(page),"");
        assert.equal(h.quests.stepNumber(page),(j+1)+" / "+item.steps.length);
        assert.equal(page.fixed,"手动");
        assert.ok(!page.steps);
        pages++;
      }
      session.seek(-1);session.seek(last+1);session.seek(NaN);
      assert.equal(session.reading.step,last);
      g.setPanelOpen(false);await flush();
      assert.equal(h.frames.at(-1),"quest");
      g.setPanelOpen(true);await flush();
      assert.equal(session.pin.path,path);
      assert.equal(session.reading.step,last);
    }
  }
  assert.equal(paths,340);
  assert.equal(pages,799);
  assert.equal(captures,0);
  assert.equal(h.saved.length,saved);
  assert.equal(JSON.stringify(g.settings),before);
  g.close();
});

test("untracked quests can pin leads but never synthesize steps or follow a different wiki branch",async()=>{
  const h=harness(),g=h.guide;
  await g.start();
  const entry={name:"重开之花",kind:"隐藏",steps:[],wiki:127,lead:"先找花种"};
  for(const [step,follow] of [[0,false],[-1,true]])assert.equal(g.startQuest({entry,step,follow}),false);
  assert.ok(g.startQuest({entry,step:-1,follow:false}));await flush();
  assert.equal(g.quest.reading.instruction,entry.lead);
  assert.equal(h.quests.stepNumber(g.quest.reading),"");
  g.quest.seek(0);assert.equal(g.quest.reading.step,-1);
  assert.ok(h.quests.sameQuest(entry,{...entry}));
  assert.ok(!h.quests.sameQuest(entry,{...entry,wiki:128}));
  assert.ok(!h.quests.sameQuest(entry,{...entry,obc:125}));
  h.steam.MainRunningApp.appid=0;h.tick();await flush();
  assert.equal(g.quest,undefined);
  h.steam.MainRunningApp.appid=801;h.tick();await flush();
  assert.equal(g.quest,undefined);g.close();
});

test("quest recognition requires a game and fresh consent after app changes, turn-off or unload",async()=>{
  const h=harness(),g=h.guide,reads=[];
  h.rpc.capture_quest=(id)=>new Promise(done=>reads.push({id,done}));
  h.steam.MainRunningApp.display_name="另一款游戏";
  await g.start();g.startQuest();
  assert.equal(g.quest,undefined);
  h.steam.MainRunningApp.display_name="原神";h.tick();await flush();
  assert.equal(g.quest,undefined);
  g.startQuest();await flush();
  assert.equal(reads.length,1);
  h.steam.MainRunningApp.appid=0;h.tick();await flush();
  assert.equal(g.quest,undefined);
  reads[0].done({ok:true,state:"active",name:"stale"});
  h.steam.MainRunningApp.appid=801;h.tick();await flush();
  assert.equal(reads.length,1);
  g.startQuest();await flush();
  assert.notEqual(reads[1].id,reads[0].id);
  g.turnOff();
  g.startQuest();
  reads[1].done({ok:true,state:"waiting"});await flush();
  assert.ok(!g.quest && g.settings.off);
  assert.equal(h.frames.at(-1),"hidden");
  g.wake();g.startQuest();
  await flush();
  g.close();
  reads[2].done({ok:true,state:"waiting"});await flush();
  assert.ok(!g.quest && !g.showing);
  assert.equal(h.frames.at(-1),"hidden");
  assert.equal(reads.length,3);
});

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
for (const name of ["fieldWalk","liyueStashes","liyueField","mineRoutes"]) {
  const exports=fields["./"+name]={};
  vm.runInNewContext(compile("../src/"+name+".ts"),{exports,require:id=>fields[id]});
}

const fontaineWorlds=fontaineMaps();
const fontainePlans=fontaineWorlds.map(d=>d.plan);
const fontaineRuns=d=>d.plan.mapId===34 ? [d.main,...d.plan.variants] : d.plan.variants;
const fieldStart=(route,id)=>({route:route.id,ledger:{confirmed:[],visited:[],cursor:{[route.id]:id}}});

const natlanWorlds=natlanMaps();
const natlanPlans=natlanWorlds.map(d=>d.plan);
const natlanRuns=d=>d.plan.mapId===36 ? [d.main,...d.plan.variants] : d.plan.variants;
const mondWorld=mond();
const northWorlds=northern();
const northPlans=northWorlds.map(d=>d.plan);
const nodWorlds=northWorlds.slice(0,2);
const snow=northWorlds[2],temple=northWorlds[3];
for(const region of [snow,nodWorlds[0]])
test(region.book.name+" protects every old cursor when choosing country and can switch back intact",async()=>{
  const {plan,all}=region;
  for (let i=0;i<plan.all.points.length;i++) {
    const saved=oldWalk(plan,i);
    const {ledger}=saved;
    ledger.visited=ledger.confirmed.splice(Math.max(0,i-4));
    const h=harness(saved,northPlans),g=h.guide;
    await g.start();
    assert.equal(g.route.id,plan.id);
    assert.ok(await g.selectCountry(plan.id));
    assert.equal(g.route.id,all.id);
    assert.equal(g.northStop.id,plan.all.points[i].id);
    assert.equal(g.countryTotals.pending,Math.min(i,4));
    assert.equal(g.inCopy,true);
    g.configure({northCounts:{fruit:18},northDone:["霜月/first"]});
    await g.saving;
    assert.equal(h.saved.length,0);
    assert.ok(await g.switchSave());
    assert.equal(g.route.id,plan.id);
    assert.equal(g.progress.index,i);
    assert.equal(g.settings.northCounts.fruit,undefined);
    assert.ok(await g.switchSave());
    assert.equal(g.settings.northCounts.fruit,18);
    g.close();
  }
});

test("northern video counters are replay windows, never a replacement for an atlas ID or its saved step",()=>{
  let played=0,checks=0,discs=0,auto=0,missing=0,shared=0;
  for (const {plan,old,all} of [nodWorlds[0],snow]) {
    const file=dataFile(plan===snow.plan ? "snezhnaya" : "nodkrai");
    const field=new Map(all.points.map(p=>[p.id,p]));
    for (const page of file) {
      const refs=[...page.stops,...page.unresolved].sort((a,b)=>Number(a.no.split(" ")[1])-Number(b.no.split(" ")[1]));
      const counts=new Map();
      let last=0;
      for (const row of refs) {
        assert.equal(row.counter?.length,2,page.id+" "+row.no);
        const [low,high]=row.counter;
        assert.ok(Number.isInteger(low) && Number.isInteger(high) && high>low && low>=last);
        last=low;
        counts.set(low,(counts.get(low) ?? 0)+1);
      }
      for(const row of page.unresolved) {
        missing++;
        if(counts.get(row.counter[0])>1)shared++;
      }
    }
    for (const [ri,r] of [plan.all,...plan.sections].entries()) {
      const before=[old.all,...old.sections][ri];
      assert.equal(r.id,before.id);
      for(const [i,p] of r.points.entries()) {
        const raw=before.points[i],src=field.get(p.id);
        assert.equal(p.id,raw.id);
        assert.equal(checkpoints.checkpointRevision(p),checkpoints.checkpointRevision(raw));
        assert.equal(p.script.t,p.chapter.counter[0]);
        assert.equal(p.tip,src.tip);
        assert.equal(p.script.tip,src.tip);
        assert.equal(p.script.field==="check",src.script.field==="check");
        if (p.chapter.counter[0]>raw.script.t || raw.script.t>p.chapter.counter[1]) assert.ok(p.script.manual);
        if(!ri)continue;
        played++;
        if (!p.script.manual) auto++;
        if(p.script.field==="check") checks++;
        if(p.name==="旋曜玉帛") {
          discs++;
          assert.ok(p.script.manual);
          assert.match(p.script.no,/玉帛/);
          assert.doesNotMatch(p.script.no,/箱/);
        }
      }
    }
  }
  assert.deepEqual([played,missing,shared,checks,discs,auto],[193,269,42,4,3,48]);
  const s=snow.plan.sections.find(r=>r.points[0].chapter.part===16).points;
  const p=s.find(x=>x.id===106751);
  assert.deepEqual([...p.chapter.counter],[73,78]);
  assert.match(p.chapter.note,/灵龛/);
  assert.equal(courses.reference(p.chapter.bvid,16,p.script.t,p.chapter.counter[1]),"至冬7.2宝箱 P16 · 01:13–01:18");
  assert.equal(courses.reference(p.chapter.bvid,16,55),"至冬7.2宝箱 P16 · 00:55");
  const [plant]=snow.plan.sections.find(r=>r.points[0].chapter.part===19).points;
  assert.match(plant.script.no,/析晶植被/);
  assert.match(plant.chapter.note,/地灵龛/);
});

test("northern video copies carry a verified teleport across renamed and shared anchors without skipping a new door",async()=>{
  for (const mode of ["collect","continue"]) {
    let shared=0,restart=0,door=0,inherited=0,noWarp=0;
    for(const {plan} of [nodWorlds[0],snow]) {
      for (const [i,p] of plan.all.points.entries()) {
        const h=harness(oldWalk(plan,i),northPlans),g=h.guide;
        await g.start();
        // Reloading halfway through an episode can attach a shared warp
        // from an earlier point. Check the live step, not only the script.
        if(!g.checkpoint.via) { noWarp++; g.close(); continue; }
        assert.equal(g.checkpoint.via.mode,"teleport");
        g.shiftAction(1);
        await g.saving;
        assert.equal(g.checkpoint.index,1);
        const writes=h.saved.length;
        assert.ok(mode==="collect" ? await g.selectCountry(plan.id) : await g.switchSave("continue",plan.id));
        const expected=g.northStop.anchor.id===p.anchor.id ? 1 : 0;
        if(expected) {
          shared++;
          if(!p.script.via.length)inherited++;
        } else restart++;
        const state=()=>[g.northStop.id,g.checkpoint.index,g.settings.ledger.confirmed.length];
        assert.deepEqual(state(),[p.id,expected,i],mode+" "+p.id);
        if(!expected)assert.equal(g.checkpoint.via?.mode,"teleport");
        if(p.id===106883) {assert.equal(g.checkpoint.via?.name,"支流影域出口");door++;}
        g.configure({auto:false});
        await g.saving;
        assert.equal(h.saved.length,writes);
        assert.ok(await g.switchSave());
        assert.equal(g.checkpoint.index,1);
        assert.ok(await g.switchSave());
        assert.deepEqual(state(),[p.id,expected,i]);
        g.close();
      }
    }
    assert.deepEqual([shared,restart,door,inherited,noWarp],[56,87,1,32,24]);
  }
});

test("an invalid shared video step never bypasses the new northern entrance",async()=>{
  const {plan}=nodWorlds[0];
  const old=oldWalk(plan,plan.all.points.findIndex(p=>p.id===93058));
  const h=harness(old,northPlans);
  await h.guide.start();
  h.guide.shiftAction(1);
  await h.guide.saving;
  const original=h.saved.at(-1);
  assert.equal(original.checkpoints.latest[0].viaFrom,94569);
  h.guide.close();
  for(const mode of ["collect","continue"]) {
    for(const change of [{signature:"00000000"},{viaFrom:undefined},{viaFrom:999999},{viaStart:1},{via:0}]) {
      const stale=structuredClone(original);
      Object.assign(stale.checkpoints.latest[0],change);
      const copy=harness(stale,northPlans),g=copy.guide;
      await g.start();
      assert.ok(mode==="collect" ? await g.selectCountry(plan.id) : await g.switchSave("continue",plan.id));
      assert.equal(g.northStop.id,93058);
      assert.equal(g.checkpoint.via?.mode,"teleport");
      assert.equal(g.checkpoint.index,0);
      assert.deepEqual([...g.settings.ledger.confirmed],old.ledger.confirmed);
      assert.equal(copy.saved.length,0);
      g.close();
    }
  }
});

test("Nod-Krai can put only the remaining story checks aside without ever pointing outside the instance",async()=>{
  const {all}=nodWorlds[0],moon=nodWorlds[1].all;
  const story=all.points.filter(p=>p.north.story);
  assert.equal(story.length,10);
  for (const p of story) {
    assert.equal(p.script.field,"check");
    assert.equal(p.script.via.length,0);
    const group=story.filter(i=>p.sectionId===i.sectionId).map(i=>i.id);
    const initial=fieldStart(all,p.id),{ledger}=initial;
    const [done,prior]=group.filter(k=>k!==p.id);
    ledger.confirmed=[done];ledger.visited=[prior];ledger.reasons={[prior]:"skip"};
    const h=harness(initial,northPlans),g=h.guide;
    await g.start();
    assert.equal(g.northStop.id,p.id);
    g.showReturn();
    assert.deepEqual(Array.from(g.returning.steps,t=>t.mode),["walk"]);
    g.deferStory(p.id);
    assert.equal(g.countryTotals.pending,1);
    g.finishReturn();
    g.deferStory(done);
    assert.equal(g.countryTotals.pending,1);
    g.deferStory(p.id);
    assert.ok(!group.includes(g.northStop.id));
    g.configure({route:moon.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.revisits.length,group.length-1);
    assert.equal(g.countryTotals.checked,1);
    assert.equal(g.countryTotals.collected,0);
    assert.equal(g.settings.ledger.reasons[prior],"skip");
    assert.equal(g.settings.ledger.reasons[p.id],"quest");
    await g.openRevisit("p"+p.id);
    assert.equal(g.northStop.id,p.id);
    assert.ok(g.progress.reviewing);
    g.confirmComplete();
    assert.equal(g.countryTotals.checked,2);
    assert.equal(g.countryTotals.pending,group.length-2);
    g.close();
  }
});

test("Nod-Krai handoff waits for map 40, keeper notes never award loot and a vault can be reopened from the moon",async()=>{
  const [land,moon]=nodWorlds.map(w=>w.all);
  const saved=fieldStart(land,89171);
  saved.northCounts={"89171":2,"89172":4,fruit:-5,bounties:1};
  const h=harness(saved,northPlans),g=h.guide;
  await g.start();
  assert.deepEqual(structuredClone(g.settings.northCounts),{"89171":2,bounties:1});
  assert.match(northProgress.northHint(g.northStop,g.settings),/随机/);
  g.deferVisit(89171);
  assert.equal(g.revisits[0].key,"d89171");
  g.configure({route:moon.id});
  await g.saving;
  g.applySave(structuredClone(h.saved.at(-1)));
  await g.openRevisit("d89171");
  assert.equal(g.northStop.id,89171);
  g.configure({northCounts:{89171:3}});
  assert.equal(g.countryTotals.collected,0);
  assert.equal(g.countryTotals.checked,0);
  saved.ledger.confirmed=land.points.map(p=>p.id);
  g.applySave(saved);
  assert.equal(g.route.mapId,2);
  assert.match(g.crossingMap.hint,/先驱/);
  g.continueMap("wrong");
  assert.equal(g.route.mapId,2);
  g.confirmComplete();
  await g.saving;
  g.applySave(structuredClone(h.saved.at(-1)));
  assert.equal(g.route.mapId,40);
  assert.equal(g.northStop.id,moon.points[0].id);
  assert.equal(g.countryTotals.open,555);
  g.close();
});

test("Snezhnaya holes still need entry after a confirmed approach, and reloading never credits wing drops",async()=>{
  const h=harness({},northPlans),g=h.guide;
  await g.start();
  for(const id of [101946,101947,101948,101949,101950]) {
    const route=snow.all,i=route.points.findIndex(p=>p.id===id);
    g.applySave(fieldStart(route,id));
    while(g.checkpoint.via) g.confirmComplete();
    g.confirmComplete();
    assert.equal(g.fieldStop.id,route.points[i+1].id);
    assert.equal(g.checkpoint.via.mode,"portal");
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.checkpoint.confirmTransfer,true);
    assert.equal(g.checkpoint.via.mode,"portal");
    g.confirmComplete();
    assert.equal(g.checkpoint.via,null);
    assert.deepEqual([...g.settings.ledger.confirmed],[id]);
    g.applySave(fieldStart(route,id));
    g.move("visit");
    assert.equal(g.checkpoint.via.mode,"teleport");
  }
  g.close();
});

test("Snezhnaya residual scent is local to each vault, survives a revisit and never consumes the next walk",async()=>{
  const h=harness({},northPlans),g=h.guide;
  await g.start();
  for(const id of [101943,101944,101945,107103,107104]) {
    g.applySave({...fieldStart(snow.all,id),northCounts:{[id]:2,fruit:12}});
    assert.match(northProgress.northHint(g.northStop,g.settings),/残香之引.*2.*3/);
    const key=(id===107103 ? "p" : "d")+id;
    g.deferVisit(id);
    assert.equal(g.revisits[0]?.key,key,String(id));
    if (id===107103) assert.equal(g.settings.ledger.reasons[id],"key");
    g.configure({route:nodWorlds[1].all.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    await g.openRevisit(key);
    assert.equal(g.northStop.id,id);
    g.configure({northCounts:{...g.settings.northCounts,[id]:3}});
    assert.match(northProgress.northHint(g.northStop,g.settings),/已记够/);
    assert.equal(g.settings.northCounts.fruit,12);
    assert.equal(g.countryTotals.collected,0);
    assert.equal(g.countryTotals.checked,0);
  }
  g.close();
});

const walkSuites=[
  {name:"Temple",worlds:[temple],plans:northPlans,runs:d=>d.routes,entries:19,skipped:88},
  {name:"Snezhnaya",worlds:[snow],plans:[...northPlans,natlanWorlds[1].plan],runs:d=>d.routes,entries:38,skipped:349},
  {name:"Nod-Krai",worlds:nodWorlds,plans:northPlans,runs:d=>d.routes,entries:36,skipped:423},
  {name:"Mondstadt",worlds:[mondWorld],plans:[mondWorld.plan,natlanWorlds[1].plan],
    runs:world=>world.plan.variants,entries:10,skipped:271},
  {name:"Fontaine",worlds:fontaineWorlds,plans:fontainePlans,runs:fontaineRuns,entries:28,skipped:268},
  {name:"Natlan",worlds:natlanWorlds,plans:natlanPlans,runs:natlanRuns,entries:42,skipped:548},
];

for(const {name,worlds,plans,runs} of walkSuites) test(name+" walks can finish in order and resume at a target or a portal without double credit",async()=>{
  const h=harness({},plans),g=h.guide;
  await g.start();
  for(const route of worlds.flatMap(runs)) {
    g.applySave(fieldStart(route,route.points[0].id));
    for(const [i,p] of route.points.entries()) {
      const label=route.id+" → "+p.id;
      assert.equal(g.fieldStop.id,p.id,label);
      const restore=async()=>{
        const stage=g.checkpoint.index;
        await g.saving;
        assert.equal(g.saveError,"");
        g.applySave(structuredClone(h.saved.at(-1)));
        assert.equal(g.fieldStop.id,p.id,label);
        assert.equal(g.checkpoint.index,stage,label);
      };
      for(let n=0;g.checkpoint.via;n++) {
        assert.ok(n<p.script.via.length,label);
        if(g.checkpoint.via.mode==="portal") await restore();
        g.confirmComplete();
        assert.equal(g.fieldStop.id,p.id,label);
      }
      if(i===Math.floor(route.points.length/2) && i>0) await restore();
      assert.equal(g.settings.ledger.confirmed.length,i,label);
      g.confirmComplete();
    }
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.ok(g.finished,route.id);
    assert.deepEqual([...g.settings.ledger.confirmed],Array.from(route.points,p=>p.id),route.id);
    assert.equal(g.settings.ledger.visited.length,0);
  }
  g.close();
});

test("0.13.0 Natlan saves keep completed warps after renaming the race and removing the west coast errand",async()=>{
  const [land]=natlanWorlds;
  const {main,route}=land;
  // Signatures from the shipped data in the local 0.13.0 ZIP, including
  // a skip just after the warp and a direct arrival from the preceding stop.
  const cases=[
    [main,82678,"ae489a99",1,1],
    [main,82679,"e6e2c540",1,1,82678],
    [main,82724,"0eeb39c7",1,1,82594],
    [route("oculi"),82609,"1bc45e05",0,0],
    [route("oculi"),82609,"1bc45e05",1,1],
    [route("timed"),82663,"afd4b49d",2,1],
    [route("stashes"),82955,"3fa92300",2,1],
    [main,82652,"49dba079",1,1,82703],
    [main,82652,"2e513cec",0,1,82703,1],
    [main,82652,"3196818c",0,1],
    [main,82609,"a87d5668",0,1],
    [main,82609,"ffffffff",1,0,82703],
    [main,82609,"1bc45e05",3,0,82703],
    [main,82703,"bf71deb8",1,1],
    [main,79753,"6647264b",2,2],
  ];
  for(const [r,id,signature,via,expected,viaFrom,viaStart] of cases) {
    const mark={route:r.id,id,signature,viaFrom,viaStart,via,at:8100,x:101,y:345};
    const log={confirmed:[82594],visited:[72094],cursor:{[r.id]:id},reasons:{72094:"coop"}};
    const h=harness({route:r.id,checkpoints:{latest:[mark],history:[mark]},taskReturn:mark,ledger:log},natlanPlans);
    const g=h.guide;
    await g.start();
    const label=[r.id,id,signature,via].join("/");
    const verify=()=>{
      assert.equal(g.natlanStop.id,id,label);
      assert.equal(g.checkpoint.index,expected,label);
      if(id===79753) assert.equal(g.checkpoint.via.name,"试炼终点升降台");
      else if(id===82703) assert.equal(g.checkpoint.total,2);
      else assert.equal(g.checkpoint.total,1,label);
      assert.deepEqual([...g.settings.ledger.confirmed],[82594]);
      assert.deepEqual([...g.settings.ledger.visited],[72094]);
      assert.equal(g.settings.ledger.reasons[72094],"coop");
    };
    verify();
    assert.equal(g.taskDestination.mark.via,expected,label);
    g.move("next");
    const recent=g.bookmarks.find(item=>item.mark.id===id).mark;
    assert.equal(recent.via,expected,label);
    g.restoreBookmark(recent);
    verify();
    g.move("next");
    g.showReturn(true);
    verify();
    g.finishReturn();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    verify();
    g.close();
  }
});

test("a blank install starts the new Mondstadt walk while old page cursors remain on their original walk",async()=>{
  const {plan}=mondWorld,main=plan.collection;
  const old=oldWalk(plan,75);
  const {ledger}=old;
  const page=plan.sections.find(s=>s.points[0].chapter.part===15);
  for(const [saved,route,first] of [[{},main.id,24676],[old,plan.id,1004],[{ledger},plan.id,1004],
      [{route:page.id,ledger},page.id,6319],[{route:plan.id},plan.id,24676]]) {
    const h=harness(saved,[plan]),g=h.guide;
    await g.start();
    assert.equal(g.route.id,route);
    assert.equal(g.route.points[g.progress.index].id,first);
    assert.equal(g.inCopy,false);
    assert.equal(h.saved.length,0);
    g.close();
  }
});

test("Mondstadt smart copies keep all legacy progress separate from the mountain journal",async()=>{
  const {plan,route}=mondWorld;
  for(const mode of ["continue","fill","added"]) {
    const initial=oldWalk(plan,75);
    initial.ledger.visited=initial.ledger.confirmed.splice(71);
    const original=structuredClone(initial),h=harness(initial,[plan]),g=h.guide;
    await g.start();
    const preview=g.smartPreview(plan.id);
    assert.deepEqual([preview.collected,preview.checked,preview.pending,preview.addedOpen],[64,7,4,405]);
    assert.deepEqual([preview.match.oldStop,preview.match.newStop,preview.next.id],[76,79,1004]);
    assert.ok(await g.switchSave(mode,plan.id));
    const active=g.route.id,pin=g.fieldStop.id;
    assert.equal(pin,mode==="added" ? route("added").points[0].id : mode==="fill" ? preview.first.id : 1004);
    if(mode!=="added") assert.equal(g.confirmedLabel,"已收 64 · 已核 7");
    g.configure({route:route("fox").id,mondFox:5,mondSeals:1,mondDone:["tree","lost"]});
    await g.saving;
    const copy=await h.rpc.get_smart_progress();
    assert.equal(copy.source,plan.id);
    assert.equal(h.saved.length,0);
    g.close();
    const reopened=harness(initial,[plan],undefined,copy),r=reopened.guide;
    await r.start();
    assert.equal(r.mondStop.id,7592);
    assert.match(r.departureReminder,/服务器日刷新/);
    assert.deepEqual([r.settings.mondFox,r.settings.mondSeals,...r.settings.mondDone],[5,1,"tree","lost"]);
    r.configure({route:active});
    assert.equal(r.mondStop.id,pin);
    assert.deepEqual([...r.settings.ledger.visited],original.ledger.visited);
    assert.ok(await r.switchSave());
    assert.equal(r.route.id,plan.id);
    assert.equal(r.route.points[r.progress.index].id,1004);
    assert.deepEqual([r.settings.mondFox,r.settings.mondSeals,...r.settings.mondDone],[0,0]);
    assert.equal(reopened.saved.length,0);
    assert.deepEqual(initial,original);
    r.close();
  }
});

test("Mondstadt smart continuation keeps every finished video action, including the island crossing and the portal",async()=>{
  const {plan}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  const old=plan.all;
  let moved=0,separate=0;
  for(const p of old.points) {
    const steps=p.script.via;
    for(let j=1;j<=steps.length;j++) {
      g.applySave(fieldStart(old,p.id));
      for(let k=0;k<j;k++)g.confirmComplete();
      assert.equal(g.checkpoint.index,j);
      await g.saving;
      const orig=structuredClone(h.saved.at(-1)),copy=g.createCopy("continue",plan.id);
      assert.ok(copy);
      g.applySave(structuredClone(copy.state));
      assert.equal(g.mondStop.id,p.id);
      const split=[423,442,763].includes(p.id);
      const stage=split ? 0 : p.id===3665 ? j+1 : j;
      assert.equal(g.checkpoint.index,stage,"video step "+p.id+" / "+j);
      assert.equal(g.checkpoint.via?.mode,steps[j]?.mode,"next action "+p.id+" / "+j);
      assert.equal(g.checkpoint.total-g.checkpoint.index,steps.length-j);
      assert.deepEqual([...g.settings.ledger.confirmed,...g.settings.ledger.visited],[]);
      assert.deepEqual(structuredClone(h.saved.at(-1)),orig);
      if(!split) moved++;else separate++;
    }
  }
  assert.deepEqual([moved,separate],[145,3]);
  g.close();
});

test("Mondstadt resumes on foot only after a matching confirmed neighbor, including the far side of the sea",async()=>{
  const {plan}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  const old=plan.all;
  g.applySave(fieldStart(old,old.points[0].id));
  g.configure({auto:false});
  let walked=0;
  for(const p of old.points) {
    assert.equal(g.route.points[g.progress.index].id,p.id);
    if(!p.script.via.length || p.id===3665) {
      await g.saving;
      const before=structuredClone(h.saved.at(-1));
      const copy=g.createCopy("continue",plan.id);
      g.applySave(structuredClone(copy.state));
      assert.equal(g.mondStop.id,p.id);
      if(p.id===3665) {
        assert.equal(g.checkpoint.index,1);
        assert.equal(g.checkpoint.via.mode,"walk");
        assert.equal(g.checkpoint.total,3);
      } else {
        assert.equal(g.checkpoint.via,null,"unexpected warp on "+p.id);
        walked++;
      }
      g.applySave(before);
    }
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
  }
  assert.equal(walked,468);
  for(const visited of [[],[6319]]) {
    const start=fieldStart(old,6317);
    start.ledger.visited=visited;
    g.applySave(start);
    g.applySave(g.createCopy("continue",plan.id).state);
    assert.equal(g.mondStop.id,6317);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.equal(g.checkpoint.total,3);
  }
  g.close();
});

test("pending sword monuments survive the copy, task return and restart without taking credit for the chest",async()=>{
  const {plan,main}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  for(const [id,monument] of [[423,82134],[442,84784],[763,84728]]) {
    const original=plan.all.points.find(p=>p.id===id);
    const prior=plan.all.points[plan.all.points.indexOf(original)-1];
    const frame=fieldStart(plan.all,id);
    frame.ledger.confirmed=[prior.id];
    g.applySave(frame);
    g.applySave(g.createCopy("continue",plan.id).state);
    const leg=original.script.via[0];
    assert.equal(g.mondStop.id,id);
    assert.equal(g.checkpoint.via?.name,leg.name);
    assert.equal(g.checkpoint.via.mode,"walk");
    assert.equal(g.checkpoint.total,1);
    assert.equal(main.points.find(p=>p.id===id).script.via.length,0);
    g.rememberTask();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.checkpoint.via?.name,leg.name);
    assert.equal(g.taskDestination.route.points[g.taskDestination.index].script.via[0].name,leg.name);
    g.confirmComplete();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.mondStop.id,id);
    assert.equal(g.checkpoint.via,null);
    assert.deepEqual([...g.settings.ledger.confirmed],[prior.id]);
    assert.equal(g.fieldSource(monument)?.target,monument);
    g.confirmComplete();
    assert.deepEqual([...g.settings.ledger.confirmed],[prior.id,id]);
    frame.ledger.confirmed=[];
    g.applySave(frame);
    g.applySave(g.createCopy("continue",plan.id).state);
    assert.equal(g.checkpoint.via.mode,"teleport");
  }
  g.close();
});

test("stale video checkpoints cannot bypass the Cape Oath portal on a smart switch",async()=>{
  const {plan}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  g.applySave(fieldStart(plan.all,3665));
  g.confirmComplete();
  g.confirmComplete();
  await g.saving;
  const saved=structuredClone(h.saved.at(-1));
  for(const changes of [{signature:"12345678"},{signature:undefined},{via:3},{viaFrom:379},{viaFrom:379,viaStart:1}]) {
    const stale=structuredClone(saved);
    Object.assign(stale.checkpoints.latest[0],changes);
    g.applySave(stale);
    g.applySave(g.createCopy("continue",plan.id).state);
    assert.equal(g.mondStop.id,3665);
    assert.equal(g.checkpoint.index,0,JSON.stringify(changes));
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.equal(g.checkpoint.total,3);
    assert.deepEqual([...g.settings.ledger.confirmed],[]);
  }
  g.close();
});

test("Mondstadt shared approaches need a fresh confirmation and preserve onward travel and full returns",async()=>{
  const {plan}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  let count=0;
  const pairs=new Set();
  for(const r of plan.variants) for(const [i,p] of r.points.entries()) {
    const prior=r.points[i-1];
    const stage=prior && mondLinks.nextMondPassage(prior,p);
    if(!stage) continue;
    count++;
    pairs.add(prior.id+"/"+p.id);
    const start=fieldStart(r,prior.id);
    g.applySave(structuredClone(start));
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.mondStop.id,p.id);
    assert.equal(g.checkpoint.index,stage,String(p.id));
    assert.equal(plannedLeg(g.route,g.progress.index,-1,stage).start.id,prior.id);
    if(p.id===3665) assert.equal(g.checkpoint.via.mode,"walk");
    g.showReturn();
    assert.equal(g.returning.steps[0].mode,"teleport");
    assert.equal(g.returning.steps.length,p.script.via.length+1);
    g.finishReturn();
    g.applySave(start);
    g.move("visit");
    assert.equal(g.mondStop.id,p.id);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.deepEqual([...g.settings.ledger.visited],[prior.id]);
  }
  assert.deepEqual([count,pairs.size],[132,31]);
  g.close();
});

test("Dragonspine camp visits keep the waypoint, dialogue and manual notes separate from the original walk",async()=>{
  const {plan,main,route}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  const counts={start:0,gust:0,report:0};
  for(const r of plan.variants) for(const p of r.points) for(const key of mondProgress.campChoices(p)) {
    g.applySave(fieldStart(r,p.id));
    const before=JSON.stringify(g.settings),stage=g.checkpoint.index;
    g.showCamp(key,-1);
    g.showCamp("unknown",p.id);
    assert.equal(g.returning,undefined);
    g.showCamp(key,p.id);
    const path=g.returning;
    assert.equal(path.camp,key);
    assert.equal(path.view.start.id,{start:6538,gust:6537,report:6609}[key]);
    assert.equal(path.floor,"");
    assert.equal(path.view.points[0].layer,0);
    assert.equal(path.steps.at(-1).name,"北营地 · 玉霞");
    assert.deepEqual(Array.from(path.steps,s=>s.mode),key==="start" ? ["teleport","walk"] :
      ["teleport","walk","teleport","walk"]);
    g.confirmComplete();
    g.showCamp(key,p.id);
    assert.equal(g.returning.index,1);
    g.finishReturn();
    assert.equal(g.checkpoint.index,stage);
    g.showCamp(key,p.id);
    for(const step of path.steps) g.confirmComplete();
    assert.equal(g.returning.trip,undefined);
    assert.equal(g.returning.steps[0].mode,"teleport");
    assert.equal(g.returning.view.points[0].id,p.id);
    g.finishReturn();
    assert.equal(g.mondStop.id,p.id);
    assert.equal(JSON.stringify(g.settings),before);
    counts[key]++;
  }
  assert.deepEqual(counts,{start:45,gust:200,report:66});
  for(const [id,key,via] of [[85813,"gust",[6601,6538]],[6917,"report",[6537,6601,6538]]]) {
    g.applySave(fieldStart(route("thaw"),id));
    g.confirmComplete();
    const stage=g.checkpoint.index;
    g.rememberTask();
    const pin=structuredClone(g.settings.taskReturn);
    g.showCamp(key,id);
    for(const start of via) {
      assert.ok(g.surfaceEntrance);
      g.showSurfaceEntrance();
      assert.equal(g.returning.view.start.id,start);
      assert.equal(g.returning.camp,key);
      assert.equal(g.returning.steps.at(-2).mode,"teleport");
    }
    assert.equal(g.surfaceEntrance,undefined);
    while(g.returning.index<g.returning.end) g.confirmComplete();
    g.configure({mondDone:[key]});
    assert.equal(g.returning.camp,key);
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.returning,undefined);
    assert.equal(g.mondStop.id,id);
    assert.equal(g.checkpoint.index,stage);
    assert.deepEqual([...g.settings.mondDone],[key]);
    assert.deepEqual([...g.settings.ledger.confirmed,...g.settings.ledger.visited],[]);
    assert.deepEqual(structuredClone(g.settings.taskReturn),pin);
  }
  g.applySave(fieldStart(main,7592));
  g.showCamp("report",7592);
  assert.equal(g.returning,undefined);
  g.close();
});

test("Dragonspine quartz directions work at each shard and during a revisit without crediting anything",async()=>{
  const {main,plan}=mondWorld,h=harness({},[plan]),g=h.guide;
  await g.start();
  let direct=0,rechecks=0;
  const follow=(at,home)=>{
    const before=JSON.stringify(g.settings),length=g.quartzWalk.length;
    g.showQuartz(at+1);
    assert.notEqual(g.returning?.trip,"quartz");
    g.showQuartz(at);
    assert.equal(g.returning.trip,"quartz");
    assert.equal(g.returning.view.points[0].id,at);
    assert.equal(g.returning.end+1,length);
    g.returnStep(1);
    g.returnStep(-1);
    assert.equal(g.returning.index,0);
    for(let i=0;i<length;i++) g.confirmComplete();
    assert.equal(g.mondStop.id,home);
    if(home!==at) {
      assert.equal(g.returning.view.points[0].id,home);
      assert.equal(g.returning.steps[0].mode,"teleport");
      g.finishReturn();
    }
    assert.equal(g.returning,undefined);
    assert.equal(JSON.stringify(g.settings),before);
  };
  for(const r of plan.variants) for(const p of r.points) if(mondProgress.iceSite(p.id)) {
    g.applySave(fieldStart(r,p.id));
    g.showQuartz(p.id);
    assert.equal(g.returning,undefined);
    while(g.checkpoint.via) g.confirmComplete();
    assert.ok(g.quartzWalk);
    g.showQuartz(p.id);
    g.confirmComplete();
    g.finishReturn();
    assert.equal(g.checkpoint.via,null);
    follow(p.id,p.id);
    direct++;
  }
  for(const [home,need] of mondLinks.mondNeeds) for(const id of need.ids) if(mondProgress.iceSite(id)) {
    const start=fieldStart(main,home);
    start.ledger.confirmed=[id];
    g.applySave(start);
    g.showCheckedSource(id,home);
    assert.equal(g.quartzWalk,undefined);
    while(g.returning.index<g.returning.end)g.confirmComplete();
    follow(id,home);
    assert.deepEqual([...g.settings.ledger.confirmed],[id]);
    rechecks++;
  }
  assert.deepEqual([direct,rechecks],[32,41]);
  g.close();
});

test("Mondstadt delayed encounters, manual supplies and co-op notes survive chapter and map switches",async()=>{
  const {plan,main}=mondWorld,peak=natlanWorlds[1].main,h=harness({},[plan,natlanWorlds[1].plan]),g=h.guide;
  await g.start();
  for(const [id,skip,note] of [[7592,2,"day"],[7591,1,"day"],[95659,1,"key"],[7615,2,"quest"],[7628,1,"quest"]]) {
    g.applySave({...fieldStart(main,id),mondFox:7,mondSeals:-1,mondDone:["pit","other","pit"]});
    assert.deepEqual([g.settings.mondFox,g.settings.mondSeals,...g.settings.mondDone],[0,0,"pit"]);
    g.configure({mondFox:3,mondSeals:1});
    const next=main.points[g.progress.index+skip].id;
    g.deferVisit(id+1);
    assert.equal(g.mondStop.id,id);
    g.deferVisit(id);
    assert.equal(g.mondStop.id,next);
    g.configure({route:peak.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    const ret=g.returnsFor(plan.id).find(d=>d.mark.id===id);
    assert.equal(ret.point.id,id);
    // A different country only offers this return through the region menu.
    g.returnToField(ret.mark);
    assert.equal(g.route.id,peak.id);
    g.returnToField(ret.mark,{planId:plan.id});
    assert.equal(g.mondStop.id,id);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.deepEqual([g.settings.mondFox,g.settings.mondSeals,...g.settings.mondDone],[3,1,"pit"]);
    assert.deepEqual([...g.settings.ledger.confirmed,...g.settings.ledger.visited],[]);
    g.move("visit");
    assert.equal(g.settings.ledger.reasons[id],note);
  }
  g.applySave(fieldStart(main,6451));
  g.move("visit");
  assert.equal(g.settings.ledger.reasons[6451],"coop");
  g.close();
});

test("Natlan switch preview, independent copy and restore agree on checked, collected and pending marks",async()=>{
  const [land,peak]=natlanWorlds;
  for(const mode of ["continue","fill","added"]) {
    const initial=oldWalk(land.plan,75);
    initial.ledger.visited=initial.ledger.confirmed.splice(71);
    const original=structuredClone(initial);
    const h=harness(initial,natlanPlans),g=h.guide;
    await g.start();
    const preview=g.smartPreview(land.plan.id);
    assert.deepEqual([preview.collected,preview.checked,preview.pending,preview.addedOpen],[69,2,4,871]);
    assert.deepEqual([preview.match.oldStop,preview.match.newStop,preview.next.id],[76,172,72355]);
    assert.equal(g.smartPreview(peak.plan.id),undefined);
    assert.equal(h.saved.length,0);
    assert.ok(await g.switchSave(mode,land.plan.id));
    assert.equal(g.natlanStop.id,mode==="added" ? land.route("added").points[0].id :
      mode==="fill" ? preview.first.id : preview.next.id);
    if (mode!=="added") assert.equal(g.confirmedLabel,"已收 69 · 已核 2");
    const active=g.route.id,pin=g.natlanStop.id;
    g.setTerrain("collapse",true);
    g.configure({route:peak.main.id,natlanDone:["startSummer","summit"],natlanOre:3,natlanRace:1777000000200,obsidian:[1,2,3,2,1,0]});
    await g.saving;
    assert.equal(g.saveError,"");
    const copy=await h.rpc.get_smart_progress();
    assert.equal(copy.source,land.plan.id);
    assert.equal(h.saved.length,0);
    g.close();
    const reopened=harness(initial,natlanPlans,undefined,copy),r=reopened.guide;
    await r.start();
    assert.equal(r.route.id,peak.main.id);
    assert.equal(r.settings.natlanRace,1777000000200);
    assert.equal(r.settings.natlanOre,3);
    assert.deepEqual([...r.settings.natlanBefore],["collapse"]);
    assert.deepEqual([...r.settings.natlanDone],["startSummer","summit"]);
    assert.deepEqual([...r.settings.obsidian],[1,2,3,2,1,0]);
    r.configure({route:active});
    assert.equal(r.natlanStop.id,pin);
    assert.deepEqual([...r.settings.ledger.visited],original.ledger.visited);
    assert.ok(await r.switchSave());
    assert.equal(r.route.id,land.plan.id);
    assert.equal(r.route.points[r.progress.index].id,72355);
    assert.equal(r.settings.natlanOre,0);
    assert.equal(r.settings.natlanRace,0);
    assert.deepEqual([...r.settings.natlanDone],[]);
    assert.equal(reopened.saved.length,0);
    assert.deepEqual(initial,original);
    r.close();
  }
});

test("Natlan sources retry only the named unresolved point and can be checked again on their own map",async()=>{
  const [land,peak]=natlanWorlds,all=natlanWorlds.flatMap(natlanRuns);
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  let count=0;
  for(const [target,need] of natlanLinks.natlanNeeds) {
    const route=all.find(r=>r.points.some(p=>p.id===target));
    for(const source of need.ids) {
      const label=target+" ← "+source;
      const initial=fieldStart(route,target);
      initial.ledger.visited=[source,72355];
      initial.ledger.reasons={[source]:"key",72355:"height"};
      g.applySave(initial);
      assert.equal(g.natlanNeed,need,label);
      const dest=g.fieldSource(source,true);
      const expected=source>natlanLinks.mountainOffset ? peak.main :
        natlanLinks.totems.includes(source) ? land.route("totems") : land.main;
      assert.equal(dest.route.id,expected.id,label);
      assert.equal(dest.route.points[dest.index].id,source,label);
      assert.equal(g.fieldSource(source),undefined,label);
      assert.equal(dest.pending,true,label);
      g.leaveField(source,source+1);
      assert.equal(g.natlanStop.id,target,label);
      g.leaveField(source,source);
      assert.equal(g.natlanStop.id,source,label);
      assert.equal(g.route.mapId,expected.mapId,label);
      assert.equal(g.checkpoint.via.mode,"teleport",label);
      while(g.checkpoint.via)g.confirmComplete();
      g.confirmComplete();
      const parent=g.fieldDestinations.find(d=>d.mark.id===target);
      if(parent)g.returnToField(parent.mark);
      assert.equal(g.route.id,route.id,label);
      assert.equal(g.natlanStop.id,target,label);
      assert.deepEqual([...g.settings.ledger.visited],[72355],label);
      assert.equal(g.settings.ledger.reasons[72355],"height",label);
      assert.deepEqual([...g.settings.ledger.confirmed],[source],label);
      const before=JSON.stringify(g.settings.ledger);
      g.showCheckedSource(source,target+1);
      assert.equal(g.returning,undefined,label);
      g.showCheckedSource(source,target);
      assert.equal(g.returning.trip,"recheck",label);
      assert.equal(g.returning.view.mapId,expected.mapId,label);
      assert.ok(g.displayAnchors.every(a=>(a.id>natlanLinks.mountainOffset)===(expected.mapId===36)),label);
      while(g.returning.trip==="recheck")g.confirmComplete();
      assert.equal(g.returning.view.mapId,route.mapId,label);
      assert.equal(g.returning.view.points[0].id,target,label);
      g.finishReturn();
      assert.equal(JSON.stringify(g.settings.ledger),before,label);
      count++;
    }
  }
  assert.equal(count,419);
  g.close();
});

test("Natlan hands off only a shared approach and keeps the remaining passage after reloading either walk",async()=>{
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  const restore=async()=>{await g.saving;g.applySave(structuredClone(h.saved.at(-1)));};
  const moves=new Map([[79753,"试炼终点升降台"],[79842,"拔剑传送"],[82599,"深层风场出口"],[86059,"西洞织物"],[360084540,"降液后撞岩"]]);
  const warp=new Set([79527]);
  let direct=0,remaining=0,restarts=0;
  for(const r of natlanWorlds.flatMap(natlanRuns)) for(const {id} of r.points) {
    for(const source of natlanLinks.natlanNeeds.get(id)?.ids ?? []) {
      g.applySave(fieldStart(r,id));
      g.leaveField(source);
      if(!g.settings.inazumaTrip) continue;
      while(g.checkpoint.via) g.confirmComplete();
      g.confirmComplete();
      if(g.natlanStop.id!==id) continue;
      await restore();
      const mark=g.fieldDestinations.find(d=>d.mark.id===id).mark;
      if(warp.has(id)) {
        assert.equal(g.localReturn,undefined);
        g.returnToField(mark,{onSite:true});
        assert.notEqual(g.route.id,r.id);
        g.returnToField(mark);
        assert.equal(g.checkpoint.via.mode,"teleport");
        restarts++;
      } else {
        assert.equal(g.localReturn,mark);
        assert.equal(g.natlanLocal.next,moves.get(id));
        const step=g.natlanLocal.stage;
        g.returnToField(mark,{onSite:true});
        await restore();
        assert.equal(g.checkpoint.index,step);
        assert.equal(g.checkpoint.via?.name,moves.get(id));
        moves.has(id) ? remaining++ : direct++;
      }
      assert.equal(g.route.id,r.id);
      assert.equal(g.natlanStop.id,id);
      assert.deepEqual([...g.settings.ledger.confirmed],[source]);
    }
  }
  assert.deepEqual([direct,remaining,restarts],[171,15,4]);
  g.close();
});

for(const {name,plans,runs,links,homes,totals} of [
  {name:"Nod-Krai",plans:northPlans,runs:nodWorlds.flatMap(d=>d.routes),
    links:new Map(nodWorlds.flatMap(d=>d.all.points.map(p=>[p.id,p.north.need]))),
    homes:nodWorlds.flatMap(d=>[d.main,d.route("stashes")].map(r=>[r,r.points[0].id])),
    totals:[724,355,281,290,433,380,60]},
  {name:"Snezhnaya",plans:northPlans,runs:snow.routes,
    links:new Map(snow.all.points.map(p=>[p.id,p.north.need])),
    homes:[snow.main,snow.route("stashes")].map(r=>[r,r.points[0].id]),
    totals:[599,199,118,5]},
  {name:"Temple",plans:northPlans,runs:temple.routes,
    links:new Map(temple.all.points.map(p=>[p.id,p.north.need])),
    homes:[temple.main,temple.route("stashes")].map(r=>[r,r.points[0].id]),
    totals:[195,20,16]},
  {name:"Natlan",plans:natlanPlans,runs:natlanWorlds.flatMap(natlanRuns),links:natlanLinks.natlanNeeds,
    homes:[[natlanWorlds[0].main,72094],[natlanWorlds[1].main,360084404],[natlanWorlds[0].route("totems"),74422]],
    totals:[966,432,224,22]},
  {name:"Mondstadt",plans:[mondWorld.plan],runs:mondWorld.plan.variants,links:mondLinks.mondNeeds,
    homes:[[mondWorld.main,6319]],totals:[423,351,226,550,150,75]},
]) test("each nested "+name+" prerequisite returns through its parents and restores unrelated borrowed walks",async()=>{
  const h=harness({},plans),g=h.guide;
  await g.start();
  const restore=async()=>{await g.saving;g.applySave(structuredClone(h.saved.at(-1)));};
  const checkpoint=()=>[g.fieldStop.id,g.checkpoint.index,g.checkpoint.via?.name];
  function* paths(id,prior=[]) {
    assert.ok(!prior.includes(id),"circular prerequisite "+id);
    const ids=[...prior,id],need=links.get(id);
    if(need) for(const source of need.ids) yield* paths(source,ids);
    else if(prior.length) yield ids;
  }
  const counts=totals.map(()=>0);
  for(const r of runs) for(const p of r.points) for(const ids of paths(p.id)) {
    counts[ids.length-2]++;
    g.applySave({...fieldStart(r,p.id),mondFox:4,mondSeals:1,mondDone:["lost","pit"],natlanOre:3,natlanRace:1700000000000,obsidian:[1,2,3,1,0,0]});
    const expected=[];
    for(const [route,home] of homes) {
      if(route.id===r.id || ids.includes(home)) continue;
      g.configure({route:route.id});
      g.move(route.points.findIndex(q=>q.id===home));
      g.confirmComplete();
      expected.push([route.id,checkpoint()]);
    }
    g.configure({route:r.id});
    g.move(r.points.indexOf(p));
    for(const id of ids.slice(1)) {
      g.leaveField(id);
      if(ids.length>2 || g.route.mapId!==r.mapId) {
        g.confirmComplete();
        await restore();
      }
      assert.equal(g.fieldStop.id,id);
    }
    for(let i=ids.length-1;i>0;i--) {
      while(g.checkpoint.via) g.confirmComplete();
      g.confirmComplete();
      if(ids.length>2 || g.route.mapId!==r.mapId) await restore();
      const parent=g.fieldDestinations.find(d=>d.mark.id===ids[i-1]);
      if(parent) g.returnToField(parent.mark,{onSite:g.localReturn===parent.mark});
      assert.equal(g.fieldStop.id,ids[i-1]);
    }
    assert.equal(g.route.id,r.id);
    assert.deepEqual(new Set(g.settings.ledger.confirmed),new Set(ids.slice(1)));
    assert.deepEqual([g.settings.natlanOre,g.settings.natlanRace,...g.settings.obsidian],[3,1700000000000,1,2,3,1,0,0]);
    assert.deepEqual([g.settings.mondFox,g.settings.mondSeals,...g.settings.mondDone],[4,1,"pit","lost"]);
    for(const [route,stage] of expected) {
      g.configure({route});
      assert.deepEqual(checkpoint(),stage);
    }
  }
  assert.deepEqual(counts,totals);
  g.close();
});

test("the Natlan shortcut requires the last actual confirmation, including the final totem and the mountain relic",async()=>{
  const [land]=natlanWorlds;
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  for(const [route,target,source] of [
    [land.route("night"),84907,83013],[land.main,82674,360084429],[land.route("added"),82665,82664],
  ]) {
    const start=fieldStart(route,target);
    start.ledger.confirmed=natlanLinks.natlanNeeds.get(target).ids.filter(i=>i!==source);
    for(const pending of [true,false]) {
      g.applySave(structuredClone(start));
      g.leaveField(source);
      assert.equal(g.natlanReturn,undefined);
      while(g.checkpoint.via) g.confirmComplete();
      if(pending) g.move("visit"); else g.confirmComplete();
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      assert.equal(g.localReturn,undefined);
      if(pending) {
        assert.equal(g.natlanReturn,undefined);
        assert.ok(g.settings.ledger.visited.includes(source));
      } else {
        assert.equal(g.natlanReturn.mark.id,target);
        assert.equal(g.natlanReturn.route.mapId,2);
        if(target===84907) assert.ok(g.finished);
        g.returnToField(g.natlanReturn.mark);
        assert.equal(g.natlanStop.id,target);
        assert.equal(g.checkpoint.via.mode,"teleport");
        assert.ok(!g.settings.ledger.confirmed.includes(target));
      }
    }
  }
  g.close();
});

test("Natlan preserves the mountain dive and the totem walk when leaving a borrowed source through a task pin",async()=>{
  const [land,peak]=natlanWorlds;
  for(const [origin,target,borrowed,home,source] of [
    [land.main,82674,peak.main,360084404,360084429],
    [land.route("night"),84907,land.route("totems"),74422,83012],
  ]) {
    const h=harness(fieldStart(borrowed,home),natlanPlans),g=h.guide;
    await g.start();
    g.confirmComplete();
    const via=g.checkpoint.via?.name,stage=g.checkpoint.index;
    g.configure({route:origin.id});
    g.move(origin.points.findIndex(p=>p.id===target));
    g.leaveField(source);
    assert.equal(g.natlanStop.id,source);
    g.confirmComplete();
    g.rememberTask();
    g.configure({route:peak.route("court").id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    g.showReturn(true);
    assert.equal(g.natlanStop.id,source);
    assert.equal(g.returning.view.mapId,borrowed.mapId);
    while(g.returning)g.confirmComplete();
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    const dest=g.fieldDestinations.find(d=>d.mark.id===target);
    assert.ok(dest);
    g.returnToField(dest.mark);
    assert.equal(g.natlanStop.id,target);
    assert.deepEqual([...g.settings.ledger.confirmed],[source]);
    g.configure({route:borrowed.id});
    assert.equal(g.natlanStop.id,home);
    assert.equal(g.checkpoint.index,stage);
    assert.equal(g.checkpoint.via?.name,via);
    g.close();
  }
});

test("Natlan on-site oculus directions can be replayed, reversed and abandoned without changing a single checkpoint",async()=>{
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  const seen=new Set();
  let cases=0;
  for(const world of natlanWorlds) for(const route of natlanRuns(world)) for(const p of route.points) {
    const steps=natlanLinks.natlanLaunch(p,world.main);
    if(!steps) continue;
    const initial=fieldStart(route,p.id);
    const pending=route.mapId===2 ? 76540 : 360084154;
    initial.ledger.visited=[pending];
    initial.ledger.reasons={[pending]:"coop"};
    g.applySave(initial);
    while(g.checkpoint.via) {
      g.showOculusStart(p.id);
      assert.equal(g.returning,undefined);
      g.confirmComplete();
    }
    g.rememberTask();
    const before=JSON.stringify(g.settings);
    g.showOculusStart(p.id+1);
    assert.equal(g.returning,undefined);
    g.showOculusStart(p.id);
    assert.equal(g.returning.trip,"oculus");
    assert.equal(g.returning.view.mapId,route.mapId);
    assert.deepEqual(g.returning.steps,steps);
    assert.equal(g.surfaceEntrance,undefined);
    g.confirmComplete();
    g.returnStep(-1);
    assert.equal(g.returning.index,0);
    g.move("collect");
    g.move("visit");
    g.finishReturn();
    assert.equal(JSON.stringify(g.settings),before);
    g.showOculusStart(p.id);
    for(let i=0;i<steps.length;i++)g.confirmComplete();
    assert.equal(g.returning,undefined);
    assert.equal(g.natlanStop.id,p.id);
    assert.equal(g.checkpoint.via,null);
    assert.equal(JSON.stringify(g.settings),before);
    g.showOculusStart(p.id);
    g.confirmComplete();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.returning,undefined);
    assert.equal(g.natlanStop.id,p.id);
    assert.equal(g.checkpoint.via,null);
    assert.equal(g.taskDestination.mark.id,p.id);
    assert.equal(g.settings.ledger.reasons[pending],"coop");
    assert.equal(g.settings.ledger.confirmed.length,0);
    g.confirmComplete();
    assert.deepEqual([...g.settings.ledger.confirmed],[p.id]);
    seen.add(p.id);cases++;
  }
  assert.deepEqual([seen.size,cases],[25,90]);
  g.close();
});

test("Natlan continuation is conditional on confirming the exact predecessor and never skips a required transfer",async()=>{
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  const joins=new Map([[72013,2],[72016,2],[71949,2],[80240,2],[79354,3],[80898,2],[78908,2],
    [80113,3],[85209,2],[79842,2],[82599,2],[87300,2],[86059,2],[86060,4],[86042,3],[360084149,3],
    [72204,1],[79753,2],[82682,1],[82672,1],[72026,1],[72090,1],[72393,2],[72406,2],[72153,1],[72375,3],
    [78920,1],[79299,2],[79309,2],[79313,2],[80045,2],[79265,1],[81435,3],
    [82652,1],[82724,1],[87033,1],[86028,1],[86031,2],[86131,2],[360084540,1],[360084404,1]]);
  const found=new Set();
  let joined=0;
  for(const world of natlanWorlds) for(const main of natlanRuns(world)) for(const [i,p] of main.points.entries()) {
    const from=main.points[i-1],stage=joins.get(p.id);
    if(!stage || !from || world.main.points[world.main.points.findIndex(t=>t.id===p.id)-1]?.id!==from.id) continue;
    joined++;
    const initial=fieldStart(main,from.id);
    g.applySave(structuredClone(initial));
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.natlanStop.id,p.id);
    assert.equal(g.checkpoint.index,stage,String(p.id));
    assert.equal(plannedLeg(g.route,i,-1,stage).start.id,from.id,String(p.id));
    if ([78908,79753,79842,86060,86042].includes(p.id)) assert.equal(g.checkpoint.via.mode,"portal");
    g.showReturn();
    assert.equal(g.returning.steps[0].mode,"teleport");
    assert.equal(g.returning.steps.length,p.script.via.length+1);
    g.finishReturn();
    g.applySave(initial);
    g.move("visit");
    assert.equal(g.natlanStop.id,p.id);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.deepEqual([...g.settings.ledger.visited],[from.id]);
    found.add(p.id);
  }
  assert.equal(found.size,41);
  assert.equal(joined,139);
  const route=natlanWorlds[0].main;
  g.applySave({...fieldStart(route,78349),natlanBefore:["collapse"]});
  while(g.checkpoint.via)g.confirmComplete();
  g.confirmComplete();
  assert.equal(g.natlanStop.id,72393);
  assert.equal(g.checkpoint.via.mode,"teleport");
  g.confirmComplete();
  assert.equal(g.checkpoint.via.name,"漫水古迹塌口");
  g.close();
});

test("Natlan terrain switches invalidate old approach steps but keep a single bookmark across all variants",async()=>{
  const [land,peak]=natlanWorlds;
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  let count=0;
  for(const route of natlanRuns(land)) for(const [id,key] of [[72094,"heat"],[78349,"collapse"]]) {
    if(!route.points.some(p=>p.id===id)) continue;
    for(const before of [true,false]) {
      g.applySave({...fieldStart(route,id),natlanBefore:before ? [] : [key],earlierTerrain:["tower"]});
      const old=g.natlanStop;
      while(g.checkpoint.via)g.confirmComplete();
      g.rememberTask();
      g.setTerrain(key,before);
      assert.equal(g.natlanStop.id,id);
      assert.notEqual(old.script.entrance,g.natlanStop.script.entrance);
      assert.equal(g.checkpoint.index,0);
      if (key==="heat") assert.notEqual(g.natlanStop.x,old.x);
      else assert.equal(g.natlanStop.script.via.length,before ? 1 : 2);
      g.configure({route:peak.main.id});
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      g.showReturn(true);
      assert.equal(g.returning.view.mapId,2);
      assert.equal(g.returning.steps.at(-1).x,g.natlanStop.x);
      assert.equal(g.returning.steps.length,g.natlanStop.script.via.length+1);
      while(g.returning)g.confirmComplete();
      while(g.checkpoint.via)g.confirmComplete();
      g.confirmComplete();
      g.setTerrain(key,!before);
      assert.deepEqual([...g.settings.earlierTerrain],["tower"]);
      assert.deepEqual([...g.settings.ledger.confirmed],[id]);
      count++;
    }
  }
  assert.equal(count,10);
  g.close();
});

test("each unready tribal vault can be deferred alone without skipping the nearby enemy chest",async()=>{
  const [land,peak]=natlanWorlds;
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  const route=land.main;
  for(const {id} of land.route("vaults").points) {
    const i=route.points.findIndex(p=>p.id===id);
    for(const onSite of [false,true]) {
      g.applySave(fieldStart(route,id));
      if(onSite) while(g.checkpoint.via) g.confirmComplete();
      g.deferVisit(id);
      assert.equal(g.natlanStop.id,route.points[i+1].id);
      if(id===78776) {
        assert.equal(g.natlanStop.id,79459);
        if(!onSite) assert.match(g.departureReminder,/屏障外/);
      }
      g.configure({route:peak.main.id});
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      const ret=g.fieldDestinations.find(d=>d.mark.id===id);
      assert.ok(ret);
      g.returnToField(ret.mark);
      assert.equal(g.natlanStop.id,id);
      assert.equal(g.checkpoint.via.mode,"teleport");
      assert.deepEqual([...g.settings.ledger.confirmed,...g.settings.ledger.visited],[]);
      g.move("visit");
      assert.equal(g.settings.ledger.reasons[id],"key");
    }
  }
  g.close();
});

test("Natlan visit reminders survive a change of map without earning or skipping a chest",async()=>{
  const [land,peak]=natlanWorlds;
  const h=harness({},natlanPlans),g=h.guide;
  await g.start();
  for(const id of [72845,82665,82694,86127]) {
    g.applySave({...fieldStart(land.main,id),natlanOre:5,natlanRace:-1,obsidian:[-1,2,3,"2"]});
    assert.equal(g.settings.natlanOre,0);
    assert.equal(g.settings.natlanRace,0);
    assert.deepEqual([...g.settings.obsidian],[0,2,3,0,0,0]);
    g.configure({natlanOre:2,natlanRace:1700000000000});
    const next=g.nextAfterVisit.point.id;
    g.deferVisit(id);
    assert.equal(g.natlanStop.id,next);
    g.configure({route:peak.main.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    g.returnToField(g.fieldDestinations.find(d=>d.mark.id===id).mark);
    assert.equal(g.natlanStop.id,id);
    assert.equal(g.settings.natlanOre,2);
    assert.equal(g.settings.natlanRace,1700000000000);
    assert.deepEqual([...g.settings.ledger.confirmed,...g.settings.ledger.visited],[]);
    g.move("visit");
    assert.equal(g.settings.ledger.reasons[id],"day");
  }
  g.close();
});

test("Fontaine migrates by ID without writing pending markers, terrain or notes to the old save",async()=>{
  const [{plan,main}]=fontaineWorlds;
  for(const mode of ["continue","fill","added"]) {
    const initial=oldWalk(plan,29),target=initial.ledger.cursor[plan.id];
    initial.ledger.visited=[initial.ledger.confirmed.pop()];
    const original=structuredClone(initial);
    const h=harness(initial,fontainePlans),g=h.guide;
    await g.start();
    assert.equal(g.route.id,plan.id);
    assert.equal(g.fontaineStop,undefined);
    const preview=g.smartPreview(plan.id);
    assert.equal(preview.added,837);
    assert.equal(preview.pending,1);
    assert.equal(preview.next.id,target);
    assert.equal(h.saved.length,0);
    assert.ok(await g.switchSave(mode,plan.id));
    assert.equal(g.route.id,mode==="added" ? plan.id+":added" : main.id);
    if(mode!=="added") assert.equal(g.fontaineStop.id,mode==="fill" ? preview.first.id : target);
    g.setTerrain("tower",true);
    g.configure({feeding:3,fontaineDone:["dive","machine0","mineral6"]});
    const current=g.fontaineStop.id;
    await g.saving;
    const copy=await h.rpc.get_smart_progress();
    assert.equal(copy.source,plan.id);
    assert.equal(h.saved.length,0);
    g.close();
    const h2=harness(initial,fontainePlans,undefined,copy),r=h2.guide;
    await r.start();
    assert.equal(r.fontaineStop.id,current);
    assert.deepEqual([...r.settings.earlierTerrain],["tower"]);
    assert.equal(r.settings.feeding,3);
    assert.deepEqual([...r.settings.ledger.visited],original.ledger.visited);
    assert.ok(await r.switchSave());
    assert.equal(r.route.id,plan.id);
    assert.equal(r.route.points[r.progress.index].id,target);
    assert.equal(r.settings.feeding,0);
    assert.deepEqual([...r.settings.fontaineDone],[]);
    assert.equal(h2.saved.length,0);
    assert.deepEqual(initial,original);
    r.close();
  }
});

for(const {name,worlds,plans,runs,entries} of walkSuites) test(name+" first visits use all "+entries+" mapped approaches without crediting a treasure",async()=>{
  const g=harness({},plans).guide;
  await g.start();
  let count=0;
  for(const d of worlds) for(const [id,steps] of d.plan.entrances) {
    const r=runs(d).find(r=>r.points.some(p=>p.anchor.id===id));
    if (!r && d.book) {
      // The first landing is a story transfer. Only the following
      // suspended-rock waypoint starts a collectible chapter.
      const dest=d.all.points.find(p=>d.plan.entrances.get(p.anchor.id)?.[0].name===steps.at(-1).name);
      assert.ok(dest,"unreachable approach "+id);
      g.applySave(fieldStart(d.all,dest.id));
      g.showSurfaceEntrance();
      assert.equal(g.returning.view.start.id,id);
      g.showSurfaceEntrance();
      assert.equal(g.returning.steps[0].name,steps[0].name);
      while(g.returning) g.confirmComplete();
      assert.equal(g.fieldStop.id,dest.id);
      assert.equal(g.checkpoint.index,1);
      assert.equal(g.settings.ledger.confirmed.length,0);
      count++;
      continue;
    }
    const p=r.points.find(t=>t.anchor.id===id);
    g.applySave(fieldStart(r,p.id));
    const ledger=JSON.stringify(g.settings.ledger);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.equal(g.surfaceEntrance.length,steps.length);
    g.showSurfaceEntrance();
    assert.equal(g.returning.trip,"entrance");
    assert.equal(g.returning.view.mapId,r.mapId);
    assert.equal(g.returning.steps[steps.length-1].x,p.anchor.x);
    assert.equal(g.returning.steps[steps.length-1].y,p.anchor.y);
    g.confirmComplete();
    g.finishReturn();
    assert.equal(g.checkpoint.index,0);
    g.showReturn();
    g.showSurfaceEntrance();
    const end=g.returning.end;
    for(let i=0;i<=end;i++) g.confirmComplete();
    assert.equal(g.returning,undefined);
    assert.equal(g.checkpoint.index,1);
    assert.equal(g.fieldStop.id,p.id);
    assert.equal(JSON.stringify(g.settings.ledger),ledger);
    count++;
  }
  assert.equal(count,entries);
  g.close();
});

test("Fontaine joins only confirmed consecutive passages and retains the ship portal after reload",async()=>{
  const h=harness({},fontainePlans),g=h.guide;
  const other=harness({},fontainePlans).guide;
  await Promise.all([g.start(),other.start()]);
  assert.equal(fontaineLinks.continuations.size,11);
  for(const [target,[from,stage]] of fontaineLinks.continuations) {
    const r=fontaineWorlds.flatMap(fontaineRuns).find(r=>r.points.some((p,i)=>p.id===target && r.points[i-1]?.id===from));
    const start=fieldStart(r,from);
    g.applySave(structuredClone(start));
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    assert.equal(g.fontaineStop.id,target);
    assert.equal(g.checkpoint.index,stage,String(target));
    assert.equal(plannedLeg(g.route,g.progress.index,-1,stage).start.id,from);
    await g.saving;
    other.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(other.fontaineStop.id,target);
    assert.equal(other.checkpoint.index,stage);
    assert.equal(plannedLeg(other.route,other.progress.index,-1,stage).start.id,from);
    other.showReturn();
    assert.equal(other.returning.steps[0].mode,"teleport");
    assert.equal(other.returning.steps.length,g.fontaineStop.script.via.length+1);
    other.finishReturn();
    if(target===55917) {
      assert.equal(other.checkpoint.via.mode,"walk");
      other.confirmComplete();
      assert.equal(other.checkpoint.via.mode,"portal");
      assert.ok(plannedLeg(other.route,other.progress.index,-1,2).crossing);
      other.confirmComplete();
      assert.equal(other.fontaineStop.id,55917);
    }
    assert.deepEqual([...other.settings.ledger.confirmed],[from]);
    other.applySave(start);
    other.move("visit");
    assert.equal(other.fontaineStop.id,target);
    assert.equal(other.checkpoint.via.mode,"teleport");
    assert.deepEqual([...other.settings.ledger.visited],[from]);
  }
  g.close();other.close();
});

test("Fontaine ability trips reject stale buttons and never mark the original puzzle",async()=>{
  const [land]=fontaineWorlds;
  const h=harness({},fontainePlans),g=h.guide;
  await g.start();
  const pairs=new Set();
  let cases=0;
  for(const route of fontaineRuns(land)) for(const p of route.points) for(const {source} of fontaineAbilities.abilityAt(p.id)) {
    if(!source) continue;
    const {id}=p;
    g.applySave(fieldStart(route,id));
    g.showAbility(source,id);
    assert.equal(g.returning,undefined);
    while(g.checkpoint.via)g.confirmComplete();
    const snapshot=JSON.stringify(g.settings);
    g.showAbility(source,id+1);g.showAbility(99,id);
    assert.equal(g.returning,undefined);
    g.showAbility(source,id);
    assert.equal(g.returning.trip,"ability");
    const ref=land.plan.references.get(source);
    assert.deepEqual(Array.from(g.returning.steps,s=>[s.x,s.y]),[[p.x,p.y],[ref.x,ref.y],[p.x,p.y]]);
    g.confirmComplete();
    g.returnStep(-1);
    assert.equal(g.returning.index,0);
    g.confirmComplete();
    g.finishReturn();
    assert.equal(g.returning,undefined);
    g.showAbility(source,id);
    for(let i=0;i<3;i++)g.confirmComplete();
    assert.equal(g.returning,undefined);
    assert.equal(g.fontaineStop.id,id);
    assert.equal(g.checkpoint.via,null);
    assert.equal(JSON.stringify(g.settings),snapshot);
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.fontaineStop.id,id);
    assert.equal(g.checkpoint.via,null);
    pairs.add(id+"/"+source);
    cases++;
  }
  assert.equal(cases,298);
  assert.equal(pairs.size,100);
  g.close();
});

for(const {name,worlds,plans,runs,skipped} of walkSuites) test(name+" task returns retain each unfinished entrance after skipping the first stop and changing maps",async()=>{
  const [land,sea=natlanWorlds[1]]=worlds;
  const h=harness({},plans),g=h.guide;
  await g.start();
  let cases=0;
  for(const route of worlds.flatMap(runs)) for(const [i,p] of route.points.entries()) {
    const next=route.points[i+1], steps=p.script.via;
    if(steps.length<2 || next?.sectionId!==p.sectionId) continue;
    // A private climb / trigger on an old video point need not be replayed
    // to reach a later marker. Only shared doors carry over on these tests.
    if(name==="Mondstadt" && !steps.slice(1).every(v=>v.neededFor?.includes(next.id))) continue;
    for(let k=0;k<steps.length;k++) {
      const label=route.id+" / "+p.id+" / "+k;
      g.applySave(fieldStart(route,p.id));
      for(let j=0;j<k;j++)g.confirmComplete();
      g.move("visit");
      g.rememberTask();
      g.configure({route:(route.mapId===2 ? sea : route.mapId===37 ? snow : land).main.id});
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      g.showReturn(true);
      assert.equal(g.returning.view.mapId,route.mapId,label);
      assert.equal(g.returning.end,k,label);
      const leg=s=>[s.name,s.mode,s.x,s.y];
      const approach=name==="Mondstadt" ? [...steps,...next.script.via] : steps;
      assert.deepEqual(Array.from(g.returning.steps.slice(0,-1),leg),Array.from(approach,leg),label);
      for(let j=0;j<=k;j++)g.confirmComplete();
      assert.equal(g.returning,undefined,label);
      assert.equal(g.fieldStop.id,next.id,label);
      // Only confirming a warp can advance the active route action.
      assert.deepEqual(leg(g.checkpoint.via),leg(steps[Math.max(k,1)]),label);
      assert.deepEqual([...g.settings.ledger.visited],[p.id],label);
      assert.equal(g.settings.ledger.confirmed.length,0,label);
      cases++;
    }
  }
  assert.equal(cases,skipped);
  g.close();
});

test("Fontaine source lookups reach all 235 choices, including pending and checked items, without awarding parents",async()=>{
  const g=harness({},fontainePlans).guide;
  await g.start();
  let count=0;
  for(const [target,need] of fontaineLinks.needs) {
    const d=fontaineWorlds[Number(target>fontaineLinks.seaOffset)];
    const r=fontaineRuns(d).find(v=>v.points.some(p=>p.id===target));
    g.applySave(fieldStart(r,target));
    assert.equal(g.fontaineNeed,need);
    for(const source of need.ids) {
      const dest=g.fieldSource(source);
      assert.equal(dest.route.id,d.main.id);
      assert.equal(dest.route.points[dest.index].id,source);
      assert.equal(dest.nearby,false);
      count++;
    }
    const id=need.ids[0];
    const retry=fieldStart(r,target);
    retry.ledger.visited=[id];
    retry.ledger.reasons={[id]:"water"};
    g.applySave(retry);
    assert.equal(g.fieldSource(id),undefined);
    assert.equal(g.fieldSource(id,true).pending,true);
    g.leaveField(id,id+1);
    assert.equal(g.fontaineStop.id,target);
    g.leaveField(id,id);
    assert.equal(g.fontaineStop.id,id);
    assert.equal(g.checkpoint.via.mode,"teleport");
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    const back=g.fieldDestinations.find(x=>x.mark.id===target);
    if(back) {
      g.returnToField(back.mark);
      assert.equal(g.checkpoint.via.mode,"teleport");
    } else {
      // Consecutive stops on the same walk can already be at the reward.
      assert.equal(g.route.id,r.id);
      assert.equal(r.points[g.progress.index-1]?.id,id);
    }
    assert.equal(g.fontaineStop.id,target);
    assert.equal(g.fieldSource(id,true),undefined);
    const snapshot=JSON.stringify(g.settings.ledger);
    g.showCheckedSource(id,target);
    assert.equal(g.returning.trip,"recheck");
    assert.equal(g.returning.view.mapId,d.plan.mapId);
    while(g.returning.trip==="recheck")g.confirmComplete();
    assert.equal(g.returning.view.points[0].id,target);
    g.finishReturn();
    assert.equal(JSON.stringify(g.settings.ledger),snapshot);
    assert.deepEqual([...g.settings.ledger.confirmed],[id]);
  }
  assert.equal(count,235);
  g.close();
});

test("Fontaine borrows both maps, restores the original route cursor, and keeps the two kinds of markers separate",async()=>{
  const [land,sea]=fontaineWorlds;
  const h=harness({},fontainePlans),g=h.guide;
  await g.start();
  const fresh=fieldStart(land.route("otters"),50284);
  fresh.ledger.cursor[land.main.id]=50088;
  fresh.ledger.cursor[sea.main.id]=340068626;
  g.applySave(fresh);
  g.leaveField(50314);
  assert.equal(g.fontaineStop.id,50314);
  g.configure({route:sea.route("octopus").id});
  assert.equal(g.settings.ledger.cursor[land.main.id],50088);
  g.move(g.route.points.findIndex(p=>p.id===340068707));
  g.leaveField(340068792);
  assert.equal(g.fontaineStop.id,340068792);
  assert.equal(g.displayRoute.mapId,34);
  assert.equal(g.fontaineStop.script.field,"check");
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),fontainePlans).guide;
  await r.start();
  assert.equal(r.fontaineStop.id,340068792);
  assert.equal(r.returnsFor(land.plan.id)[0].mark.id,50284);
  assert.equal(r.returnsFor(sea.plan.id)[0].mark.id,340068707);
  while(r.checkpoint.via)r.confirmComplete();
  r.confirmComplete();
  assert.equal(r.localReturn.id,340068707);
  r.returnToField(r.localReturn,{onSite:true});
  assert.equal(r.route.id,sea.route("octopus").id);
  assert.equal(r.checkpoint.via,null);
  assert.equal(r.settings.ledger.cursor[sea.main.id],340068626);
  r.returnToField(r.returnsFor(land.plan.id)[0].mark,{planId:land.plan.id});
  assert.equal(r.displayRoute.mapId,2);
  assert.equal(r.fontaineStop.id,50284);
  assert.equal(r.checkpoint.via.mode,"teleport");
  assert.deepEqual([...r.settings.ledger.confirmed],[340068792]);
  g.close();r.close();
});

// The route used to find the prerequisite may have its own unfinished
// entrance. Neither reopening the detour nor leaving it may take that slot.
for (const via of ["task","history"]) test("Fontaine "+via+" returns preserve a borrowed walk through map switches in both directions",async()=>{
  for(const [d,other,key,home,stage,reward,source] of [
    [fontaineWorlds[0],fontaineWorlds[1],"otters",55917,2,50284,50314],
    [fontaineWorlds[1],fontaineWorlds[0],"octopus",340068794,1,340068707,340068792],
  ]) {
    const main=d.main,side=d.route(key);
    const h=harness(fieldStart(main,home),fontainePlans),g=h.guide;
    await g.start();
    const reload=async()=>{await g.saving;g.applySave(structuredClone(h.saved.at(-1)));};
    const detour=()=>{
      g.configure({route:side.id});
      g.move(side.points.findIndex(p=>p.id===reward));
      g.leaveField(source);
      assert.equal(g.fontaineStop.id,source);
    };
    const restore=id=>{
      if(via==="task") {g.showReturn(true);assert.equal(g.returning.view.mapId,main.mapId);g.finishReturn();}
      else g.restoreBookmark(g.bookmarks.find(b=>b.mark.id===id).mark);
      assert.equal(g.fontaineStop.id,id);
    };
    for(let k=0;k<stage;k++)g.confirmComplete();
    const atHome=structuredClone(g.checkpoint.last);
    detour();
    g.confirmComplete();
    if(via==="task") g.rememberTask();
    g.configure({route:other.main.id});
    if(via==="task") for(let i=0;i<12;i++)g.move(i);
    await reload();
    restore(source);
    assert.equal(g.checkpoint.index,1);
    assert.equal(g.settings.inazumaTrip?.cursor,home);
    await reload();
    g.returnToField(g.fieldDestinations.find(row=>row.mark.id===reward).mark);
    assert.equal(g.route.id,side.id);
    g.configure({route:main.id});
    assert.equal(g.fontaineStop.id,home);
    assert.deepEqual(structuredClone(g.checkpoint.last),atHome);
    // The inverse jump must end the loan even though the route ID is unchanged.
    g.forgetTask();
    if(via==="task")g.rememberTask();
    detour();
    await reload();
    restore(home);
    assert.equal(g.settings.inazumaTrip,undefined);
    assert.equal(g.checkpoint.index,stage);
    g.confirmComplete();
    g.configure({route:other.main.id});
    await reload();
    g.configure({route:main.id});
    assert.equal(g.fontaineStop.id,home);
    assert.equal(g.checkpoint.index,stage+1);
    assert.equal(g.settings.ledger.visited.length+g.settings.ledger.confirmed.length,0);
    g.close();
  }
});

test("all Fontaine specialty detours can be reopened without replacing the main walk's progress",async()=>{
  const h=harness({},fontainePlans),g=h.guide;
  await g.start();
  const reload=async()=>{await g.saving;g.applySave(structuredClone(h.saved.at(-1)));};
  let cases=0,nested=0,shared=0;
  for(const r of fontaineWorlds.flatMap(fontaineRuns)){
    const [d,other,home,stage]=r.mapId===2 ? [...fontaineWorlds,55917,2] : [...fontaineWorlds.toReversed(),340068794,1];
    if(r===d.main)continue;
    const elsewhere=other.main.points[1].id;
    for(const [i,p] of r.points.entries()) for(const source of fontaineLinks.needs.get(p.id)?.ids ?? []) {
      for(const via of ["task","history"]) {
        const label=r.id+" / "+p.id+" → "+source+" / "+via;
        const initial=fieldStart(d.main,home);
        // A walk waiting at the source itself hasn't marked it pending yet.
        initial.ledger.visited=source===home ? [elsewhere] : [elsewhere,source];
        initial.ledger.reasons={[elsewhere]:"coop",[source]:"water"};
        g.applySave(initial);
        for(let k=0;k<stage;k++)g.confirmComplete();
        g.configure({route:r.id});
        g.move(i);
        g.leaveField(source,source===home ? undefined : source);
        assert.equal(g.checkpoint.via.mode,"teleport",label);
        g.confirmComplete();
        if(via==="task")g.rememberTask();
        g.configure({route:other.main.id});
        await reload();
        if(via==="task") {g.showReturn(true);assert.ok(g.returning,label);g.finishReturn();}
        else g.restoreBookmark(g.bookmarks.find(b=>b.mark.id===source).mark);
        assert.equal(g.checkpoint.index,1,label);
        assert.equal(g.fontaineStop.id,source,label);
        assert.equal(g.settings.inazumaTrip?.cursor,home,label);
        const next=fontaineLinks.needs.get(source)?.ids[0];
        if(next) {
          g.leaveField(next);
          assert.equal(g.fontaineStop.id,next,label);
          g.configure({route:other.main.id});
          await reload();
          const mid=g.returnsFor(d.plan.id).find(t=>t.mark.id===source);
          g.returnToField(mid.mark,{planId:d.plan.id});
          assert.equal(g.fontaineStop.id,source,label);
          assert.equal(g.settings.inazumaTrip?.cursor,home,label);
          nested++;
        }
        while(g.checkpoint.via)g.confirmComplete();
        g.confirmComplete();
        g.returnToField(g.fieldDestinations.find(t=>t.mark.id===p.id).mark);
        assert.equal(g.fontaineStop.id,p.id,label);
        assert.equal(g.route.id,r.id,label);
        assert.equal(g.settings.ledger.cursor[d.main.id],home,label);
        g.configure({route:d.main.id});
        if(home===source) {
          assert.equal(g.progress.index,d.main.points.findIndex(t=>t.id===home)+1,label);
          assert.equal(g.checkpoint.via.mode,"teleport",label);
          shared++;
        } else {
          assert.equal(g.fontaineStop.id,home,label);
          assert.equal(g.checkpoint.index,stage,label);
        }
        assert.deepEqual([...g.settings.ledger.confirmed],[source],label);
        assert.deepEqual([...g.settings.ledger.visited],[elsewhere],label);
        assert.deepEqual(structuredClone(g.settings.ledger.reasons),{[elsewhere]:"coop"},label);
        cases++;
        await g.saving;
        h.saved.length=0;
        h.loads.length=0;
      }
    }
  }
  assert.deepEqual([cases,nested,shared],[1116,92,12]);
  g.close();
});

test("an active 0.12.1 Fontaine loan survives opening either old return after an upgrade",async()=>{
  const [land,sea]=fontaineWorlds;
  const h=harness(fieldStart(land.main,55917),fontainePlans),g=h.guide;
  await g.start();
  g.confirmComplete();g.confirmComplete();
  g.configure({route:land.route("otters").id});
  g.move(g.route.points.findIndex(p=>p.id===50284));
  g.leaveField(50314);
  g.confirmComplete();
  g.rememberTask();
  await g.saving;
  const old=structuredClone(h.saved.at(-1));
  for(const row of [old.taskReturn,...old.checkpoints.latest,...old.checkpoints.history])delete row.borrowed;
  for(const via of ["task","history"]) {
    g.applySave(old);
    g.configure({route:sea.main.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    if(via==="task"){g.showReturn(true);g.finishReturn();}
    else g.restoreBookmark(g.bookmarks.find(b=>b.mark.id===50314).mark);
    assert.equal(g.fontaineStop.id,50314);
    assert.equal(g.settings.inazumaTrip?.cursor,55917);
    g.returnToField(g.fieldDestinations.find(t=>t.mark.id===50284).mark);
    g.configure({route:land.main.id});
    assert.equal(g.fontaineStop.id,55917);
    assert.equal(g.checkpoint.via.mode,"portal");
  }
  assert.equal(old.taskReturn.borrowed,undefined);
  assert.ok(old.checkpoints.history.every(c=>!c.borrowed));
  g.close();
});

test("rechecking a pending Fontaine bookmark after a map change keeps the ongoing portal or cave step",async()=>{
  for(const [d,other,home,stage,pending] of [
    [fontaineWorlds[0],fontaineWorlds[1],55917,2,50314],
    [fontaineWorlds[1],fontaineWorlds[0],340068794,1,340068792],
  ]) for(const via of ["task","history"]) {
    const r=d.main;
    const initial=fieldStart(r,pending);
    const elsewhere=other.main.points[1].id;
    initial.ledger.visited=[elsewhere];
    initial.ledger.reasons={[elsewhere]:"coop"};
    const h=harness(initial,fontainePlans),g=h.guide;
    await g.start();
    if(via==="task")g.rememberTask();
    g.move("visit");
    g.move(r.points.findIndex(p=>p.id===home));
    for(let i=0;i<stage;i++)g.confirmComplete();
    const atHome=structuredClone(g.checkpoint.last);
    g.configure({route:other.main.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    if(via==="task") {g.showReturn(true);while(g.returning)g.confirmComplete();}
    else g.restoreBookmark(g.bookmarks.find(b=>b.mark.id===pending).mark);
    assert.equal(g.fontaineStop.id,pending);
    assert.ok(g.checkpoint.rewardOnly);
    assert.equal(g.settings.ledger.cursor[r.id],home);
    assert.deepEqual([...g.settings.ledger.visited],[elsewhere,pending]);
    g.confirmComplete();
    assert.equal(g.fontaineStop.id,home);
    assert.deepEqual(structuredClone(g.checkpoint.last),atHome);
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.fontaineStop.id,home);
    assert.equal(g.checkpoint.index,stage);
    assert.deepEqual([...g.settings.ledger.confirmed],[pending]);
    assert.deepEqual(structuredClone(g.settings.ledger.reasons),{[elsewhere]:"coop"});
    g.close();
  }
});

test("Fontaine changes terrain mid-walk without inheriting a stale position or duplicating the reward",async()=>{
  const [d]=fontaineWorlds;
  const h=harness({},fontainePlans),g=h.guide;
  await g.start();
  for(const [key,id] of [["lab",54137],["tower",56337]]) {
    const initial=fieldStart(d.main,id);
    initial.ledger.confirmed=[50088];initial.ledger.visited=[50309];
    g.applySave(initial);
    const after=g.fontaineStop;
    while(g.checkpoint.via)g.confirmComplete();
    g.setTerrain(key,true);
    const before=g.fontaineStop;
    assert.notEqual(after.x,before.x);
    assert.equal(before.id,after.id);
    assert.equal(g.checkpoint.via.mode,"teleport");
    g.showReturn();
    assert.equal(g.returning.steps.at(-1).x,before.x);
    g.setTerrain(key,false);
    assert.equal(g.fontaineStop.x,before.x);
    g.finishReturn();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.fontaineStop.x,before.x);
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    g.setTerrain(key,false);
    assert.deepEqual([...g.settings.ledger.confirmed],[50088,id]);
    assert.deepEqual([...g.settings.ledger.visited],[50309]);
    assert.equal(g.route.points.find(p=>p.id===id).x,after.x);
  }
  g.close();
});

test("Fontaine task flags follow the active terrain without overwriting the original fix",async()=>{
  const [land,sea]=fontaineWorlds;
  const h=harness({},fontainePlans),g=h.guide;
  await g.start();
  let cases=0;
  for(const p of land.main.points) {
    const key=p.chapter.gate;
    if(key!=="lab" && key!=="tower") continue;
    g.applySave(fieldStart(land.main,p.id));
    while(g.checkpoint.via)g.confirmComplete();
    g.begin();
    await flush();
    const tracker=h.trackers.at(-1);
    const fix={x:p.x+.345,y:p.y+.23,score:.92,margin:.11,span:120};
    for(let i=1;i<=4;i++) {
      h.clock(100000+cases*5000+i*400);
      await tracker.output({fix,heading:0,status:"ok"});
    }
    g.rememberTask();
    const saved=structuredClone(g.taskDestination.mark);
    assert.equal(saved.x,fix.x);
    assert.equal(saved.y,fix.y);
    assert.equal(saved.via,1);
    g.setTerrain(key,true);
    g.configure({route:sea.main.id});
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    const pin=g.taskDestination.mark;
    assert.equal(pin.id,p.id);
    assert.equal(pin.x,undefined);
    assert.equal(pin.y,undefined);
    assert.equal(pin.via,0);
    g.showReturn(true);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.equal(g.returning.steps.at(-1).x,g.fontaineStop.x);
    assert.notEqual(g.fontaineStop.x,p.x);
    assert.equal(g.taskDestination.mark.x,undefined);
    g.finishReturn();
    g.setTerrain(key,false);
    assert.deepEqual(structuredClone(g.taskDestination.mark),saved);
    assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
    cases++;
  }
  assert.equal(cases,12);
  g.close();
});

test("Fontaine feeding and return reminders survive a sea visit and do not imply completion",async()=>{
  const [land,sea]=fontaineWorlds;
  const h=harness({...fieldStart(land.main,50309),feeding:6,earlierTerrain:["tower","tower","bogus"]},fontainePlans);
  const g=h.guide;
  await g.start();
  assert.equal(g.settings.feeding,0);
  assert.deepEqual([...g.settings.earlierTerrain],["tower"]);
  g.configure({feeding:5,fontaineDone:["dive","machine0","mineral1"]});
  assert.equal(g.departureReminder,undefined);
  g.deferVisit(50309);
  assert.notEqual(g.fontaineStop.id,50309);
  g.configure({route:sea.main.id});
  assert.match(g.departureReminder,/古堡/);
  await g.saving;
  g.applySave(structuredClone(h.saved.at(-1)));
  assert.equal(g.settings.feeding,5);
  g.returnToField(g.returnsFor(land.plan.id)[0].mark,{planId:land.plan.id});
  assert.equal(g.fontaineStop.id,50309);
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  g.move("visit");
  assert.equal(g.settings.ledger.reasons[50309],"day");
  g.close();
});

function liyuePlan() {
  const data=dataFile;
  const {withLiyueExtras,addFieldWalks}=fields["./liyueField"];
  const sources=guideSources(withLiyueExtras(data("atlas")),["蒙德","璃月"]);
  const chapters=[...data("treasure"),...data("harbor")].sort((a,b)=>a.page-b.page);
  const video=guidedPlan(sources,"璃月",[...chapters,...data("liyue"),...oculusChapters(data("oculiOrder"),data("oculiTips"))]);
  const source=sources.find(p=>p.nation==="璃月");
  return addFieldWalks(liyue.liyueWalks(video,joinLiyue(video),source.all.points),source);
}

const allMaps=[mondWorld.plan,liyuePlan(),
  fields["./mineRoutes"].minePlan(guideSources(dataFile("chasm"),["地下矿区"])[0]),
  ...inazumaMaps().map(x=>x.plan),sumeru().plan,...fontainePlans,...natlanPlans,...northPlans];

test("entrance and return previews use their own map landmark even after a mid-chapter warp",()=>{
  let expanded=0;
  for (const m of allMaps) {
    const walk=m.collection;
    for (const [i,p] of walk.points.entries()) {
      if (p.north?.story) continue;
      for (let j=0;j<=(p.script.via?.length??0);j++){
        const path=returnGuide.returnPath(walk,i,j,m,allMaps);
        if(path.passage) continue;
        const s=path.view.start;
        const warp=m.anchors.find(a=>a.x===s.x&&a.y===s.y);
        if (warp) assert.equal(s.id,warp.id,m.nation+" "+p.id+" "+j);
        else assert.ok(m.id==="guide:璃月" && [7173,7215,7121,7218,7190,7114].includes(s.id),p.id+" "+s.name);
        const entry=m.entrances?.get(s.id);
        if(!entry)continue;
        const branch=returnGuide.fromSurface(path,entry,m.anchors);
        assert.ok(branch,m.nation+" "+p.id+" "+s.id);
        const start=branch.view.start;
        const source=m.anchors.find(a=>a.x===start.x&&a.y===start.y);
        assert.equal(source?.id,start.id,String(p.id));
        assert.equal(source.layer,start.layer);
        assert.equal(start.name,entry[0].name);
        assert.equal(branch.view.points[0].anchor,start);
        assert.equal(branch.steps[branch.end],path.end ? path.steps[path.end] : entry[entry.length-1]);
        expanded++;
      }
    }
  }
  assert.ok(expanded>3200);
});

test("Chenyu first entrances and old Liyue cave returns keep the actual door and never grant the reward",async()=>{
  const m=allMaps[1],r=m.collection,g=harness({},allMaps).guide;
  await g.start();
  for(const [id,anchor,first,door] of [[67081,64832,64831,"漩涡"],[65484,66979,64840,"王山厅"],[64855,64849,64826,"锦落庭"]]) {
    g.applySave(fieldStart(r,id));
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.match(g.surfaceEntrance[1].name,new RegExp(door));
    g.showReturn();
    assert.equal(g.returning.view.start.id,anchor);
    g.showSurfaceEntrance();
    assert.equal(g.returning.view.start.id,first);
    assert.equal(g.surfaceEntrance,undefined);
    g.finishReturn();
    assert.equal(g.checkpoint.index,0);
    g.showSurfaceEntrance();
    while(g.returning)g.returnStep(1);
    assert.equal(g.checkpoint.index,1);
    assert.equal(g.regional.points[g.progress.index].id,id);
    assert.equal(g.settings.ledger.confirmed.length,0);
    assert.equal(g.settings.ledger.visited.length,0);
  }
  const back=id=>{
    const i=r.points.findIndex(p=>p.id===id);
    const path=returnGuide.returnPath(r,i,r.points[i].script.via.length,m,allMaps);
    return path.steps.map(s=>s.name).join(" ");
  };
  for (const id of [1133,2135,3924,3929,1124,3930,2134,267,1145]) assert.match(back(id),/瀑布入口 石门/);
  for (const id of [64976,64773]) assert.match(back(id),/伏仙洞/);
  for (const id of [64947,67669,66981,64882,65061]) assert.match(back(id),/黄琮墟/);
  for (const id of [64998,65080,64904,64796]) assert.doesNotMatch(back(id),/王山厅/);
  assert.match(back(64950),/王山厅/);
  assert.match(back(64905),/王山厅.*密阁/);
  for(const [id,domain] of [[192,7173],[4890,7215],[5222,7218],[2186,7190],[1942,7114]]){
    const i=r.points.findIndex(p=>p.id===id);
    assert.equal(returnGuide.returnPath(r,i,0,m,allMaps).view.start.id,domain);
  }
  g.close();
});

test("every shrine identifies its local key before walking or warping, and skips keep the key note",async()=>{
  const g=harness({},allMaps).guide;
  await g.start();
  let count=0;
  for(const {collection} of allMaps) for(const p of collection.points) {
    if(!p.name.endsWith("灵龛")) continue;
    g.applySave(fieldStart(collection,p.id));
    assert.ok(g.departureReminder?.includes(p.name+"之钥"),p.id+" "+g.departureReminder);
    g.move("visit");
    assert.equal(g.settings.ledger.reasons[p.id],"key",String(p.id));
    count++;
  }
  assert.equal(count,77);
  g.close();
});

test("locked Salt and mine groups park only untouched stops and cannot consume a stale click",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  for(const [plan,id,count,note,re] of [
    [1,11569,3,"quest",/深锁之迹/],[2,90025504,3,"path",/藏宝图/],
    [2,90026468,15,"key",/6 级/],[2,90025360,3,"key",/九颗/],
  ]) {
    const route=allMaps[plan].collection;
    const save=fieldStart(route,id),ids=liyue.liyueObstacle(id).ids;
    assert.equal(ids.length,count);
    for(const k of [0,1,2]) {
      const s=structuredClone(save);
      if(k===1) s.ledger.confirmed=[ids[1]];
      if(k===2) Object.assign(s.ledger,{visited:[ids[1]],reasons:{[ids[1]]:"coop"}});
      g.applySave(s);
      assert.match(g.departureReminder,re);
      const batch=g.lockedGroup;
      assert.equal(batch.ids.length,count-(k?1:0));
      g.showReturn();
      g.deferLocked(route.id,id);
      assert.equal(g.settings.ledger.visited.length,k===2?1:0);
      g.finishReturn();
      g.deferLocked("another",id);
      g.deferLocked(route.id,id+1);
      assert.equal(g.lockedGroup.at,id);
      g.deferLocked(route.id,id);
      g.deferLocked(route.id,id);
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      assert.deepEqual([...g.settings.ledger.confirmed],k===1?[ids[1]]:[]);
      assert.equal(g.settings.ledger.visited.length,count-(k===1?1:0));
      assert.ok(!ids.includes(g.route.points[g.progress.index].id));
      for(const target of ids) assert.equal(g.settings.ledger.reasons[target],
        target===ids[1] && k ? (k===2?"coop":undefined) : note);
    }
  }
  g.close();
});

test("collection shortcuts start only on a fresh confirmation and retain the full warp after a skip",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  for (const [from,to] of [[29146,28789],[74941,53303],[340068888,340068786],
    [74995,72026],[82883,82659],[106321,106625]]) {
    const r=allMaps.find(m=>m.collection.points.some(t=>t.id===from)).collection;
    const i=r.points.findIndex(t=>t.id===from);
    assert.equal(r.points[i+1].id,to);
    const start=fieldStart(r,from);
    g.applySave(structuredClone(start));
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    await g.saving;
    for (const reload of [false,true]){
      if(reload)g.applySave(structuredClone(h.saved.at(-1)));
      assert.equal(g.route.points[g.progress.index].id,to);
      assert.equal(g.checkpoint.index,1,String(to));
      assert.ok(!g.checkpoint.via);
      assert.deepEqual([...g.settings.ledger.confirmed],[from]);
    }
    g.showReturn();
    assert.equal(g.returning.steps[0].mode,"teleport");
    g.finishReturn();
    g.applySave(structuredClone(start));
    g.move("visit");
    assert.equal(g.checkpoint.via?.mode,"teleport",String(to));
    g.applySave(fieldStart(r,to));
    assert.equal(g.checkpoint.via?.mode,"teleport",String(to));
  }
  g.close();
});

test("shoreline crates, stone piles and the cavern entrance precede the long outward leg",()=>{
  for (const seq of [[65178,65441,65177,65489],[65471,65394,65393,65392,65077],
      [1946,6381,2095],[65162,64872],[64807,65453,65495],[88949,88328,88950],[88469,88378,88559],[88210,88429,88329],
      [31154,30625,30627],[46407,47093],[41897,42047],[28798,30560]]) {
    const r=allMaps.find(m=>m.collection.points.some(t=>t.id===seq[0])).collection;
    const at=r.points.findIndex(t=>t.id===seq[0]);
    assert.deepEqual(Array.from(r.points.slice(at,at+seq.length),p=>p.id),seq);
  }
});

test("Liyue pickups keep independent returns, require a fresh predecessor and never add credits on a restart",async()=>{
  const plan=allMaps[1], h=harness({},allMaps), g=h.guide;
  await g.start();
  const pins=new Map(dataFile("liyueExtras").stashes.map(r=>[r[0],r]));
  const side=plan.variants.find(r=>r.id===plan.id+":stashes");
  assert.equal(side.points.length,238);
  const ids=new Set();
  let cave=0;
  for(const [i,p] of plan.collection.points.entries()) {
    if (!pins.has(p.id)) continue;
    const prior=plan.collection.points[i-1], key=p.id;
    const [id,x,y,tag,layer,floor]=pins.get(key);
    assert.deepEqual([p.x,p.y,p.layer,p.script.pickupAfter],[x,y,layer,prior.id]);
    assert.equal(side.points[ids.size].id,id);
    ids.add(id);
    const start=fieldStart(plan.collection,prior.id);
    g.applySave(structuredClone(start));
    while(g.checkpoint.via) g.confirmComplete();
    g.confirmComplete();
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.route.points[g.progress.index].id,key,String(key));
    assert.equal(g.checkpoint.index,p.script.via.length,String(key));
    assert.deepEqual([...g.settings.ledger.confirmed],[prior.id]);
    g.showReturn();
    assert.equal(g.returning.steps[0].mode,"teleport");
    assert.equal(g.returning.steps.length,p.script.via.length+1,String(key));
    if(floor) {
      cave++;
      if([148,153,156].includes(floor)) assert.equal(g.returning.steps[1].mode,"walk");
    }
    g.finishReturn();
    g.applySave(start);
    g.move("visit");
    assert.equal(g.route.points[g.progress.index].id,key);
    assert.equal(g.checkpoint.via?.mode,"teleport",String(key));
    assert.deepEqual([...g.settings.ledger.visited],[prior.id]);
    assert.deepEqual([...g.settings.ledger.confirmed],[]);
    g.applySave(fieldStart(side,key));
    assert.equal(g.checkpoint.via?.mode,"teleport",String(key));
  }
  assert.deepEqual([ids.size,cave],[238,21]);
  g.close();
});

test("local quest headings resolve against the shipped catalog and every chart exposes relevant hints",()=>{
  const rows=JSON.parse(readFileSync(new URL("../quests.json",import.meta.url))).rows;
  const {headings,routeQuests,matchesRoute}=questLinks;
  const terms=new Set();
  for (const {id,collection} of allMaps) {
    const area=id.slice(6),hits=[];
    for (const [name] of headings[area]) assert.ok(rows.some(entry=>matchesRoute([name],entry)),area+" "+name);
    for (const p of collection.points) {
      const keys=routeQuests(area,p,area==="璃月" || area==="地下矿区" ? liyue.liyueDeparture(p) : inazumaProgress.departureHint(p,[]));
      assert.equal(new Set(keys).size,keys.length);
      if(keys.length) hits.push(p.id);
      for(const key of keys) {
        assert.ok(key && key.length<=60);
        terms.add(key);
      }
      if([11569,11511,11510].includes(p.id)) assert.deepEqual(keys,["深锁之迹","盐花"]);
      if(p.id===90025500) assert.deepEqual(keys,["九霄之石悬残片","层岩巨渊深游记"]);
      if(p.id===90025482) assert.equal(keys[0],"方入巨渊初探勘");
      if(p.id===64855) assert.ok(keys.includes("赤望所居，锦落云程"));
      if(p.id===17797) assert.ok(keys.includes("寝子是只猫·神社食谱"));
      if(p.id===400099525) assert.deepEqual(keys,["星空访客"]);
      if(p.id===33409) assert.equal(keys[0],"迷失的孩子");
      if(p.id===7364) assert.deepEqual(keys,["山中之物"]);
      if(p.id===99249) assert.deepEqual(keys,["望月·第一幕"]);
      if(p.id===400100372) assert.deepEqual(keys,["望月·第二幕"]);
      if(p.id===400099927) assert.deepEqual(keys,[]);
    }
    assert.ok(hits.length>0,id);
  }
  assert.ok(terms.size>280);
  assert.equal(matchesRoute(["望月·第一幕"],rows.find(r=>r.story===76127)),false);
  assert.equal(matchesRoute(["望月·第一幕"],rows.find(r=>r.story===76132)),true);
  assert.equal(matchesRoute(["月浴之渊"],{name:"月浴之渊",kind:"活动"}),false);
  assert.equal(matchesRoute(["盐花"],{name:"盐花之后",kind:"世界"}),false);
  assert.deepEqual(routeQuests("纳塔",{script:{},tip:"深渊法师、月花、圣山"}),[]);
});

test("unlock quests return to the map prompt, never to an already finished chest or the destination automatically",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  h.rpc.stop_capture=async()=>{};
  const rows=JSON.parse(readFileSync(new URL("../quests.json",import.meta.url))).rows;
  const first={7:"止水之潘",9:"巧瞒七星解磐键",34:"佩特莉可的阴霾",36:"纳华钦之跃",40:"望月·第一幕"};
  const existing={route:allMaps[0].collection.id,id:7364,via:0,at:9000};
  const pairs=g.countries.filter(c=>c.walks.length===2);
  assert.equal(pairs.length,5);
  for (const {walks:[land,side]} of pairs) {
    const confirmed=land.points.slice(1).map(p=>p.id),visited=[land.points[0].id];
    g.applySave({route:land.id,taskReturn:existing,ledger:{confirmed,visited,cursor:{}}});
    const store=JSON.stringify(g.settings),writes=h.saved.length;
    const stop=g.questStop;
    assert.equal(stop?.handoff,side.id);
    assert.equal(stop.terms[0],first[side.mapId]);
    for(const term of stop.terms)assert.ok(rows.some(r=>questLinks.matchesRoute([term],r)),term);
    if(side.mapId===40)assert.deepEqual(rows.filter(r=>questLinks.matchesRoute(stop.terms,r)).map(r=>r.part),["望月·第一幕"]);
    const entry=rows.find(r=>questLinks.matchesRoute(stop.terms,r));
    g.setPanelOpen(true);
    assert.ok(g.startQuest({entry,step:0,follow:false}));
    assert.equal(g.crossingMap,undefined);
    assert.equal(g.questStop.handoff,side.id);
    assert.equal(g.returnFromQuest(stop.route,stop.id,stop.via,"wrong"),false);
    assert.equal(g.returnFromQuest(stop.route,stop.id,stop.via),false);
    g.continueMap(side.id);
    assert.equal(g.route.id,land.id);
    assert.ok(g.quest);
    assert.ok(g.returnFromQuest(stop.route,stop.id,stop.via,side.id));
    assert.equal(g.quest,undefined);
    assert.equal(g.returning,undefined);
    assert.equal(g.crossingMap.to,side.id);
    await flush();
    assert.equal(JSON.stringify(g.settings),store);
    assert.equal(h.saved.length,writes);
    g.continueMap(side.id);
    assert.equal(g.route.id,side.id);
    await g.saving;
  }
  g.close();
});

test("a deferred Salt chest can look up its quest and return without replacing the live cursor",async()=>{
  const h=harness({},allMaps),g=h.guide,walk=allMaps[1].collection;
  h.rpc.stop_capture=async()=>{};
  await g.start();
  g.applySave(fieldStart(walk,11569));
  g.deferLocked(walk.id,11569);
  await g.saving;
  const active=g.route.points[g.progress.index].id;
  const mark=g.revisits.find(row=>row.point.id===11569);
  await g.openRevisit(mark.key);
  await g.saving;
  assert.ok(g.progress.reviewing);
  const before=JSON.stringify(g.settings),writes=h.saved.length;
  const stop=g.questStop;
  assert.equal(stop?.terms[0],"深锁之迹");
  assert.equal(stop.id,11569);
  g.setPanelOpen(true);
  assert.ok(g.startQuest({entry:{kind:"传说",name:stop.terms[0],steps:["一同前往地中之盐"]},step:0,follow:false}));
  assert.ok(g.returnFromQuest(stop.route,stop.id,stop.via));
  assert.equal(g.returning.view.points[0].id,11569);
  assert.ok(g.returning.steps.some(v=>v.name.includes("盐封")));
  while(g.returning) g.returnStep(1);
  await g.saving;
  assert.equal(JSON.stringify(g.settings),before);
  assert.equal(h.saved.length,writes);
  assert.ok(g.progress.reviewing);
  g.move("review");
  assert.equal(g.route.points[g.progress.index].id,active);
  assert.equal(g.settings.ledger.reasons[11569],"quest");
  assert.equal(g.settings.ledger.confirmed.length,0);
  g.close();
});

test("route quest guidance returns to the suspended step without touching another task flag or the ledger",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  const existing={route:allMaps[0].collection.id,id:7364,via:0,at:9000};
  h.rpc.stop_capture=async()=>{};
  for (const id of [11569,64855,90025500,17797,33409,82664,90959,99249,400100372,370096675,101874]) {
    const r=allMaps.find(m=>m.collection.points.some(p=>p.id===id)).collection;
    g.applySave({route:r.id,taskReturn:existing,ledger:{confirmed:[],visited:[6451],cursor:{[r.id]:id},reasons:{6451:"coop"}}});
    if (g.checkpoint.via) g.shiftAction(1);
    await flush();
    const {terms,route,via}=g.questStop;
    assert.ok(terms.length>0,id);
    const store=JSON.stringify(g.settings),writes=h.saved.length;
    g.setPanelOpen(true);
    assert.ok(g.startQuest({entry:{kind:"世界",name:terms[0],steps:["跟随指引"]},step:0,follow:false}));
    // Late callbacks from the walk must not consume a portal or rewind
    // a saved action while quest guidance owns the overlay.
    g.shiftAction(-1);
    assert.equal(g.checkpoint.index,via);
    g.confirmComplete();
    assert.equal(g.checkpoint.index,via);
    assert.equal(g.returnFromQuest(route,id,via+1),false);
    assert.equal(g.returnFromQuest(route,id+1,via),false);
    assert.equal(g.returnFromQuest("other",id,via),false);
    assert.ok(g.quest);
    g.showReturn(true);
    assert.equal(g.returning,undefined);
    assert.ok(g.returnFromQuest(route,id,via));
    assert.equal(g.quest,undefined);
    assert.equal(g.returning.view.points[0].id,id);
    assert.equal(g.questStop,undefined);
    g.finishReturn(false);
    await flush();
    assert.equal(g.questStop.id,id);
    assert.equal(g.checkpoint.index,via);
    assert.equal(g.taskDestination.mark.id,7364);
    assert.equal(JSON.stringify(g.settings),store);
    assert.equal(h.saved.length,writes);
  }
  g.close();
});

test("country walks include the complete union, prerequisite order and spendable glyphs, without double credits",()=>{
  const unique=new Set(),extra=new Set(),check=new Set();
  for (const p of allMaps) {
    const r=p.collection,ids=new Set(r.points.map(t=>t.id));
    assert.equal(ids.size,r.points.length);
    assert.deepEqual(ids,new Set([p.all,...p.variants,...p.sections].flatMap(w=>w.points.map(t=>t.id))));
    const main=new Set((p.variants.find(v=>v.id===p.id+":complete")??p.all).points.map(t=>t.id));
    const at=id=>r.points.findIndex(t=>t.id===id);
    const keys=new Map();
    for (const [index,t] of r.points.entries()) {
      assert.ok(t.tip && t.script && !t.tip.includes("{{") && t.anchor);
      unique.add(t.id);
      if (!main.has(t.id)) {
        extra.add(t.id);
        if (t.script.field==="check") check.add(t.id);
      }
      if (t.script.relatedId) {
        // The exposed core is retrieved after opening its chest.
        if (t.id===65107) assert.ok(index>at(64920) && index<at(64898));
        else assert.ok(index<at(t.script.relatedId),String(t.id));
      }
      if (r.mapId===7 && /^(键纹|封锁点)/.test(t.name)) {
        const glyph=t.name.slice(-1),n=(keys.get(glyph)??0)+(t.name.startsWith("键纹")?1:-1);
        assert.ok(n>=0,"Not enough "+glyph+" for "+t.id);keys.set(glyph,n);
      }
    }
    if (r.mapId===7) {
      assert.deepEqual([...keys.values()],[0,0,0,0,0]);
      for (const g of inazumaProgress.sealGroups) for (const id of [...g.day,...g.night]) assert.ok(at(id)<at(g.reward));
    }
    if (p.id==="guide:稻妻") for(const id of inazumaProgress.poolCrates) assert.ok(at(id)<at(17756));
    if (p.id==="guide:璃月") assert.ok(at(66981)<at(64882) && at(64882)<at(65061));
    if (p.id==="guide:须弥") assert.equal(at(30585),at(28839)+1);
    if (p.id==="guide:枫丹") assert.equal(at(55036),at(53963)+1);
  }
  assert.deepEqual([unique.size,extra.size,check.size],[14240,2334,122]);
});

test("revisiting a legacy observation can enter a full country without changing the original file",async()=>{
  const r=allMaps[1].all;
  const first=r.points[7].id, next=r.points[75].id;
  const old={route:r.id,ledger:{cursor:{[r.id]:next},confirmed:[],visited:[first],reasons:{[first]:"coop"}}};
  for (const fail of [false,true]) {
    const h=harness(old,allMaps),g=h.guide;
    await g.start();
    if(fail) h.rpc.save_smart_progress=async()=>{throw Error("disk full")};
    await g.openRevisit("p"+first);
    assert.equal(g.inCopy,!fail);
    assert.equal(!!g.progress.reviewing,!fail);
    if (fail) {
      assert.ok(g.switchError);
      assert.equal(g.route.id,r.id);
    } else {
      assert.equal(g.route.id,allMaps[1].collection.id);
      assert.equal(g.route.points[g.progress.index].id,first);
      g.confirmComplete();
      assert.equal(g.route.points[g.progress.index].id,next);
      assert.deepEqual(Array.from(g.settings.ledger.confirmed),[first]);
      assert.ok(await g.switchSave());
    }
    assert.equal(g.route.points[g.progress.index].id,next);
    assert.deepEqual(Array.from(g.settings.ledger.visited),[first]);
    await g.saving;
    assert.equal(h.saved.length,0);
    g.close();
  }
});

test("a raw map cursor at either version of a changed reward enters the country at that same reward",async()=>{
  const raw=buildPlans(dataFile("atlas"));
  const ids=new Map(allMaps.flatMap(plan=>plan.collection.points.map(t=>[t.id,plan])));
  let checked=0;
  for(const p of raw.filter(r=>r.kind==="mixed")) for(const {id} of p.all.points) {
    const key=journey.ledgerId(id);
    if(key===id) continue;
    const own=ids.get(key);
    assert.ok(own);
    const initial={route:p.id,ledger:{cursor:{[p.id]:id},confirmed:[],visited:[]}};
    const h=harness(initial,[p,own]),g=h.guide;
    await g.start();
    assert.ok(await g.selectCountry(own.id));
    assert.equal(g.route.points[g.progress.index].id,key);
    assert.equal(g.settings.ledger.cursor[p.id],id);
    g.move("visit");
    assert.equal(g.revisits.length,1);
    assert.equal(g.revisits[0].point.id,key);
    g.configure({route:p.id});
    g.move("review");
    assert.ok(g.progress.visited.includes(id));
    g.move(p.all.points.findIndex(t=>t.id===id));
    g.rememberTask();
    assert.equal(g.taskDestination.mark.id,id);
    g.confirmComplete();
    assert.equal(g.taskDestination,undefined);
    assert.equal(g.revisits.length,0);
    assert.deepEqual(Array.from(g.settings.ledger.confirmed),[key]);
    await g.saving;
    assert.equal(h.saved.length,0);
    g.close();
    checked++;
  }
  assert.equal(checked,17);
});

test("country switch protects a real legacy cursor in a separate copy even from a mid-action or partial old guide",async()=>{
  for(const p of allMaps) {
    const r=p.variants.find(v=>v.id===p.id+":complete")??p.all;
    const t=r===allMaps[1].variants.find(v=>v.id.endsWith(":complete")) ? r.points.find(p=>p.id===4739) :
      r.points.slice(10).find(t=>t.script.via?.length);
    const initial=fieldStart(r,t.id);
    initial.ledger.visited.push(r.points[0].id);
    initial.ledger.confirmed.push(r.points[1].id);
    const h=harness(initial,allMaps),g=h.guide;
    await g.start();
    g.shiftAction(1);
    await g.saving;
    const saved=structuredClone(h.saved.at(-1)),count=h.saved.length;
    assert.equal(g.protectLegacy,true);
    const id=g.country.id;
    assert.ok(await g.selectCountry(id));
    assert.equal(g.inCopy,true);
    assert.equal(g.route.id,p.collection.id);
    assert.equal(g.route.points[g.progress.index].id,t.id);
    assert.equal(g.checkpoint.index,1);
    assert.equal(g.countryTotals.pending,1);
    assert.equal(g.settings.ledger.cursor[r.id],t.id);
    g.move("visit");
    await g.saving;
    assert.equal(h.saved.length,count);
    assert.ok(await g.switchSave());
    assert.equal(g.route.id,r.id);
    assert.equal(g.checkpoint.index,1);
    assert.deepEqual(structuredClone(h.saved.at(-1)),saved);
    assert.ok(await g.switchSave());
    assert.ok(g.settings.ledger.visited.includes(t.id));
    g.close();
  }
});

test("country transitions wait for confirmation, survive shutdown, keep pending and return to mine and relics",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  assert.deepEqual(Array.from(g.countries,c=>collection.totals(c,g.settings.ledger).total),[1032,2352,1534,2767,1759,1802,1616,1141,261]);
  for (const c of g.countries.filter(c=>c.walks.length===2)) {
    const [land,side]=c.walks;
    const leave=side.mapId===9 ? [24961,90025500] : side.mapId===36 ? [82674,82939,82938,360084429] : [];
    const todo=[...leave,side.points.at(-1).id];
    const visited=[land.points[3].id];
    const confirmed=[...land.points,...side.points].map(p=>p.id).filter(id=>!visited.includes(id)&&!todo.includes(id));
    g.applySave({route:land.id,ledger:{confirmed,visited,cursor:{},reasons:{[visited[0]]:"coop"}}});
    let transfers=0;
    const order=[];
    for(let i=0;i<35;i++){
      const hand=g.crossingMap;
      if (!hand && g.finished) break;
      const before=g.countryTotals.open;
      if (hand) {
        transfers++;
        assert.equal(g.route.mapId===side.mapId,hand.to===land.id);
        g.continueMap("wrong");
        assert.equal(g.crossingMap,hand);
        g.move("visit",true);
        assert.equal(g.countryTotals.open,before);
      } else if(!g.checkpoint.via) order.push(g.route.points[g.progress.index].id);
      g.confirmComplete();
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      if(hand) {
        assert.equal(g.route.id,hand.to);
        assert.equal(g.countryTotals.open,before);
      }
    }
    assert.equal(transfers,side.mapId===9 ? 3 : side.mapId===36 ? 2 : 1);
    if(side.mapId===9) assert.deepEqual(order.slice(0,2),[90025500,24961]);
    if(side.mapId===36) assert.deepEqual(order.slice(-3),[82674,82939,82938]);
    assert.equal(g.countryTotals.open,0);
    assert.equal(g.countryTotals.pending,1);
    assert.equal(g.revisits.length,1);
    assert.match(g.revisits[0].detail,/双人/);
    g.openRevisit(g.revisits[0].key);
    assert.ok(g.progress.reviewing);
    assert.equal(g.route.points[g.progress.index].id,visited[0]);
    g.confirmComplete();
    assert.equal(g.countryTotals.pending,0);
    assert.equal(g.revisits.length,0);
  }
  g.close();
});

test("a return from another country still asks to switch charts until the player actually confirms", async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  for (const country of g.countries.filter(c=>c.walks.length===2)) {
    const [land,side]=country.walks;
    const last=land.points.at(-1).id;
    const open=side.points[3].id;
    const cursor={[land.id]:last,[side.id]:open};
    const confirmed=land.points.slice(0,-1).map(p=>p.id);
    // An old visit to the underground map must not cause an automatic
    // switch, nor should we ask twice after actually changing charts.
    g.applySave({route:side.id,ledger:{confirmed,visited:[],cursor}});
    g.shiftAction(1);
    const via=g.checkpoint.index;
    g.configure({route:land.id});
    for (let i=0;i<12 && !g.crossingMap;i++) g.confirmComplete();
    assert.equal(g.crossingMap?.to,side.id);
    for(const switched of [false,true]) {
      if (switched) g.continueMap(side.id);
      await g.selectCountry("guide:蒙德");
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
      assert.ok(await g.selectCountry(country.id));
      assert.equal(g.route.id,switched ? side.id : land.id,country.title);
      assert.equal(g.crossingMap?.to,switched ? undefined : side.id);
      if (switched) {
        assert.equal(g.route.points[g.progress.index].id,open);
        assert.equal(g.checkpoint.index,via);
      }
    }
  }
  g.close();
});

test("Temple remains optional when returning to a completed Mondstadt and protecting an older save",async()=>{
  const mond=allMaps[0],ids=mond.collection.points.map(p=>p.id);
  const legacy=oldWalk(mond,75);
  const h=harness(legacy,allMaps),g=h.guide;
  await g.start();
  assert.ok(await g.selectCountry(temple.plan.id));
  assert.equal(g.copySource,mond.id);
  assert.equal(g.countryTotals.total,261);
  assert.equal(g.route.mapId,37);
  g.confirmComplete();
  const home=g.northStop.id;
  await g.saving;
  assert.ok(await g.switchSave());
  assert.equal(g.route.id,mond.id);
  assert.equal(g.progress.index,75);
  assert.ok(await g.switchSave());
  assert.equal(g.northStop.id,home);
  assert.equal(g.checkpoint.index,1);
  assert.equal(h.saved.length,0);
  g.applySave({route:mond.collection.id,ledger:{confirmed:ids,visited:[],cursor:{}}});
  assert.equal(g.countryTotals.open,0);
  assert.equal(g.crossingMap,undefined);
  assert.ok(await g.selectCountry(temple.plan.id));
  assert.equal(g.countryTotals.open,261);
  assert.ok(await g.selectCountry(mond.id));
  assert.equal(g.countryTotals.total,1032);
  assert.equal(g.countryTotals.open,0);
  assert.equal(g.crossingMap,undefined);
  g.close();
});

test("a border revisit keeps the active country and returns to its own cursor", async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  const [mond,ly]=allMaps.map(p=>p.collection);
  const border=ly.points.filter(p=>mond.points.some(m=>m.id===p.id)).map(p=>p.id);
  assert.equal(border.length,24);
  for (const [r,id] of [[ly,11569],[mond,7364]]) {
    g.applySave({route:r.id,ledger:{confirmed:[],visited:border,cursor:{[r.id]:id}}});
    assert.equal(g.revisits.length,24);
    assert.ok(g.revisits.every(t=>t.route===r.id));
    await g.openRevisit("p6451");
    assert.equal(g.route.id,r.id);
    assert.equal(g.route.points[g.progress.index].id,6451);
    g.move("review");
    assert.equal(g.route.points[g.progress.index].id,id);
  }
  g.close();
});

test("older Liyue cellar saves can finish their mine detour before picking up the new surface stashes",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  const [land,mine]=allMaps.slice(1,3).map(p=>p.collection);
  const original=land.points.filter(p=>p.script.pickupAfter===undefined).map(p=>p.id);
  const extra=land.points.filter(p=>p.script.pickupAfter!==undefined).map(p=>p.id);
  const last=mine.points.at(-1).id;
  const inMine=mine.points.map(p=>p.id).filter(id=>id!==90025500 && id!==last);
  const load=async()=>{
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
  };
  const read=()=>g.route.points[g.progress.index].id;
  const before={route:land.id,auto:false,pillarsReady:true,ledger:{
    confirmed:[...original.filter(id=>id!==24961),...inMine],visited:[],
    cursor:{[land.id]:24961,[mine.id]:90025500}}};
  for (const mode of ["detour","stay","oldReturn","postpone"]) {
    g.applySave(structuredClone(before));
    assert.equal(read(),24961);
    assert.equal(g.crossingMap?.to,mine.id,mode);
    g.confirmComplete();
    await load();
    assert.equal(read(),90025500);
    while(g.checkpoint.via) g.confirmComplete();
    g.confirmComplete();
    await load();
    assert.equal(g.crossingMap?.target,24961);
    if (mode==="postpone") {
      g.postponePassage();
      while(g.checkpoint.via) g.confirmComplete();
      g.confirmComplete();
      await load();
      assert.equal(g.crossingMap?.target,24961);
    }
    g.confirmComplete();
    await load();
    assert.equal(read(),24961);
    assert.equal(g.crossingMap,undefined);
    if(mode==="oldReturn"){
      const v=structuredClone(before);
      v.ledger.confirmed.push(90025500,24961);
      v.ledger.cursor[mine.id]=last;
      g.applySave(v);
    } else {
      g.confirmComplete();
      await load();
    }
    assert.equal(read(),extra[0]);
    if(mode!=="postpone") {
      assert.equal(g.crossingMap?.to,mine.id,mode);
      assert.equal(g.crossingMap.optional,true);
      if(mode==="stay"){
        g.postponePassage();
        await load();
        assert.equal(g.crossingMap,undefined);
        assert.equal(read(),extra[0]);
        assert.equal(g.countryTotals.open,239);
        continue;
      }
      g.confirmComplete();
      await load();
      assert.equal(read(),last);
      while(g.checkpoint.via) g.confirmComplete();
      g.confirmComplete();
      assert.equal(g.crossingMap?.to,land.id);
      g.confirmComplete();
      await load();
    }
    assert.equal(g.crossingMap,undefined);
    assert.equal(read(),extra[0]);
    assert.equal(g.countryTotals.open,238);
    assert.ok(!g.settings.ledger.confirmed.some(id=>extra.includes(id)));
    assert.equal(g.settings.ledger.visited.length,0);
  }
  g.close();
});

test("a deferred Nine Pillars segment never blocks the underground entrance or the optional barrel passage",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  const [surface,mine]=allMaps.slice(1,3).map(p=>p.collection);
  const blocked=surface.points.filter(t=>t.sectionId===liyue.PILLARS).map(t=>t.id);
  const last=mine.points.at(-1).id;
  for (const state of ["through","postpone","recorded","pending"]) {
    const todo=[...blocked,90025500,last];
    if(state!=="recorded") todo.push(24961);
    const visited=state==="pending"?[24961]:[];
    const confirmed=[...surface.points,...mine.points].map(p=>p.id).filter(id=>!todo.includes(id));
    const save={route:surface.id,ledger:{cursor:{[surface.id]:blocked[0]},confirmed,visited}};
    g.applySave(save);
    assert.equal(g.needsStones,true);
    assert.equal(g.crossingMap,undefined);
    g.leavePillars(false);
    await g.saving;
    g.applySave(structuredClone(h.saved.at(-1)));
    assert.equal(g.crossingMap?.to,mine.id,state);
    assert.equal(g.pillarsDestination.id,blocked[0]);
    assert.equal(g.countryTotals.open,todo.length-visited.length);
    const arrivals=[];
    for (let i=0;i<20;i++) {
      if (!g.crossingMap && g.needsStones) break;
      if (g.crossingMap?.optional && state==="postpone") g.postponePassage();
      else {
        if (!g.crossingMap && !g.checkpoint.via) arrivals.push(g.route.points[g.progress.index].id);
        g.confirmComplete();
      }
      await g.saving;
      g.applySave(structuredClone(h.saved.at(-1)));
    }
    assert.deepEqual(arrivals,state==="through"?[90025500,24961,last]:state==="postpone"?[90025500,last,24961]:[90025500,last]);
    assert.equal(g.countryTotals.open,blocked.length);
    assert.equal(g.countryTotals.pending,visited.length);
    assert.equal(g.needsStones,true);
    assert.equal(g.revisits.filter(row=>row.kind==="pillars").length,1);
    assert.equal(g.route.id,surface.id);
    assert.ok(!blocked.some(id=>g.settings.ledger.confirmed.includes(id)));
  }
  g.close();
});

test("a final automatic observation shows the next map and keeps undo, confirmation and pending distinct",async()=>{
  const h=harness({},allMaps),g=h.guide;
  await g.start();
  for (const c of g.countries.filter(c=>c.walks.length===2)) {
    const [land,side]=c.walks;
    const last=land.points.at(-1).id;
    const start={route:land.id,ledger:{cursor:{[land.id]:last},confirmed:land.points.slice(0,-1).map(t=>t.id),visited:[]}};
    // Prerequisites already in the bag, only the last mainland stop remains.
    start.ledger.confirmed.push(...side.points.slice(0,-1).map(t=>t.id));
    g.applySave(start);
    g.move("visit",true);
    assert.equal(g.crossingMap.to,side.id);
    assert.equal(g.countryTotals.pending,1);
    g.correctLast(true);
    assert.equal(g.crossingMap,undefined);
    assert.equal(g.route.points[g.progress.index].id,last);
    g.move("visit",true);
    g.confirmComplete();
    assert.equal(g.route.id,land.id);
    assert.ok(g.settings.ledger.confirmed.includes(last));
    assert.equal(g.countryTotals.pending,0);
    g.confirmComplete();
    assert.equal(g.route.id,side.id);
    g.applySave(start);
    g.move("visit",true);
    g.continueMap(side.id);
    assert.equal(g.route.id,side.id);
    assert.equal(g.countryTotals.pending,1);
    assert.equal(g.recentIndex,-1);
    assert.equal(g.revisits[0].point.id,last);
  }
  g.close();
});

test("country revisits merge multiple worlds and a task detour without replacing the primary progress",async()=>{
  const route=allMaps[0].collection;
  const initial=fieldStart(route,7364);
  initial.ledger.visited.push(50284,360084429,6451);
  initial.inazumaReturns=[{route:route.id,id:7592},{route:allMaps[6].collection.id,id:50284}];
  const h=harness(initial,allMaps),g=h.guide;
  await g.start();
  assert.equal(g.revisits.length,4);
  g.shiftAction(1);
  const mark=g.checkpoint.last;
  g.openRevisit("p360084429");
  assert.equal(g.route.mapId,36);
  assert.equal(g.route.points[g.progress.index].id,360084429);
  g.move("review");
  await g.selectCountry("guide:蒙德");
  assert.equal(g.route.points[g.progress.index].id,7364);
  assert.equal(g.checkpoint.index,mark.via);
  g.openRevisit("d7592");
  assert.equal(g.mondStop.id,7592);
  assert.equal(g.revisits.length,3);
  assert.deepEqual([...g.settings.ledger.visited],initial.ledger.visited);
  assert.equal(g.settings.ledger.confirmed.length,0);
  g.close();
});

function oldWalk(plan, n=55) {
  const {id,points}=plan.all;
  return {route:id,ledger:{confirmed:points.slice(0,n).map(p=>p.id),visited:[],cursor:{[id]:points[n]?.id}},
    position:"left",chenyuItems:[liyue.CHENYU_ITEMS[0].id]};
}

test("Sumeru can start from scratch without touching Liyue, and keeps quest notes apart from map progress",async()=>{
  const {plan,main}=sumeru();
  const ly=liyuePlan(),initial=oldWalk(ly);
  initial.sumeruDone=["gold","gold","storm",{},null];
  initial.sumeruCamp=9;
  const h=harness(initial,[ly,plan]),g=h.guide;
  await g.start();
  assert.equal(g.smartPreview(plan.id),undefined);
  assert.equal(h.saved.length,0);
  assert.equal(g.settings.sumeruCamp,0);
  assert.deepEqual([...g.settings.sumeruDone],["gold"]);
  g.configure({route:main.id});
  assert.equal(g.sumeruStop.id,28835);
  assert.match(g.checkpoint.via.name,/七天神像/);
  g.confirmComplete();
  assert.equal(g.progress.collected.length,0);
  g.confirmComplete();
  g.move(main.points.findIndex(p=>p.id===33409));
  assert.match(g.departureReminder,/拉娜/);
  g.configure({sumeruDone:["gold","forest"],sumeruCamp:3});
  assert.equal(g.departureReminder,undefined);
  assert.deepEqual([...g.progress.collected],[28835]);
  g.configure({route:ly.id});
  assert.equal(g.progress.index,55);
  assert.deepEqual([...g.progress.collected],initial.ledger.confirmed);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[ly,plan]).guide;
  g.close();
  await r.start();
  r.configure({route:main.id});
  assert.equal(r.settings.sumeruCamp,3);
  assert.ok(r.settings.sumeruDone.includes("forest"));
  assert.equal(r.sumeruStop.id,33409);
  assert.equal(r.departureReminder,undefined);
  assert.deepEqual([...r.progress.collected],[28835]);
  r.close();
});

test("0.10.0 desert cursors follow the actual cave, including a renamed entry lender and pinned returns",async()=>{
  const {plan,main,route}=sumeru();
  for(const [r,id,signature,viaFrom,lender] of [
    [main,37090,"edab0941",36773,37011],
    [main,37011,"29b2aa4f",36773,undefined],
    [route("stones"),37090,"edab0941",37096,undefined],
    [main,36773,"9e8d5016",undefined,undefined],
  ]) for (const via of [1,2]) {
    const changed=id===36773;
    const mark={route:r.id,id,signature,viaFrom,via,at:8100,x:101,y:345};
    const g=harness({route:r.id,checkpoints:{latest:[mark],history:[mark]},taskReturn:mark,
      ledger:{cursor:{[r.id]:id},confirmed:[28835],visited:[29185]}},[plan]).guide;
    await g.start();
    function verify(){
      assert.equal(g.sumeruStop.id,id);
      assert.equal(g.checkpoint.index,changed ? 0 : via);
      assert.equal(g.checkpoint.last.viaFrom,lender);
      assert.equal(g.checkpoint.last.x,changed ? undefined : 101);
      assert.equal(g.checkpoint.total,changed ? 3 : 2);
      assert.deepEqual([...g.settings.ledger.confirmed],[28835]);
      assert.deepEqual([...g.settings.ledger.visited],[29185]);
    }
    verify();
    g.move("next");
    g.showReturn(true);
    verify();
    g.close();
  }
});

test("Sumeru's 31 unlit underground warps offer a reversible surface walk and keep the original floor",async()=>{
  const {plan}=sumeru();
  const g=harness({},[plan]).guide;
  await g.start();
  const visited=new Set();
  for(const route of plan.variants) for(const [index,p] of route.points.entries()) {
    const id=p.anchor.id;
    if (!p.anchor.layer || visited.has(id)) continue;
    visited.add(id);
    g.configure({route:route.id});g.move(index);
    assert.equal(g.checkpoint.via.mode,"teleport");
    const original=JSON.stringify(g.settings.ledger);
    const length=g.surfaceEntrance.length;
    g.showSurfaceEntrance();
    assert.equal(g.returning.trip,"entrance");
    assert.equal(g.returning.steps[length-1].x,p.anchor.x);
    g.confirmComplete();g.finishReturn();
    assert.equal(g.sumeruStop.id,p.id);
    assert.equal(g.checkpoint.index,0);
    g.showReturn();g.showSurfaceEntrance();
    const count=g.returning.end+1;
    for(let j=0;j<count;j++)g.confirmComplete();
    assert.equal(g.returning,undefined);
    assert.equal(g.checkpoint.index,1);
    assert.equal(g.sumeruStop.id,p.id);
    assert.equal(JSON.stringify(g.settings.ledger),original);
    while(g.checkpoint.via) g.confirmComplete();
    g.showReturn();g.showSurfaceEntrance();
    assert.equal(g.returning.steps.at(-1).x,p.x);
    assert.equal(g.returning.steps.at(-1).y,p.y);
    assert.equal(g.returning.end,g.returning.steps.length-1);
    g.finishReturn();
    assert.equal(JSON.stringify(g.settings.ledger),original);
  }
  assert.equal(visited.size,31);
  g.close();
});

test("a connected surface leg starts at the real last stop, survives a reload and never erases the standalone warp",async()=>{
  const {plan,main:complete,route}=sumeru();
  const h=harness({route:complete.id},[plan]),g=h.guide;
  await g.start();
  for(const [id,from] of [...sumeruLinks.surfaceLinks,...sumeruLinks.stashLinks]) {
    const main=sumeruLinks.stashLinks.has(id) ? route("rocks") : complete;
    if (g.route.id!==main.id) g.configure({route:main.id});
    const index=main.points.findIndex(p=>p.id===id);
    const previous=main.points[index-1],point=main.points[index];
    assert.equal(previous.id,from);
    g.move(index-1);
    while(g.checkpoint.via)g.confirmComplete();
    g.confirmComplete();
    assert.equal(g.sumeruStop.id,id);
    assert.equal(g.checkpoint.via,null);
    assert.equal(g.checkpoint.last.viaFrom,from);
    assert.equal(plannedLeg(g.route,index).start.id,from);
    assert.ok(!g.settings.ledger.confirmed.includes(id));
    await g.saving;
    const restart=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
    await restart.start();
    assert.equal(restart.sumeruStop.id,id);
    assert.equal(restart.checkpoint.via,null);
    assert.equal(plannedLeg(restart.route,index,-1).start.id,from);
    restart.showReturn();
    assert.equal(restart.returning.steps[0].x,point.anchor.x);
    assert.equal(restart.returning.steps[1].x,point.x);
    restart.close();
    g.move(0);
    g.move(index);
    assert.equal(g.checkpoint.via.mode,"teleport");
    assert.equal(point.script.via.length,1);
  }
  g.close();
});

test("Sumeru passes only confirmed shared entrances and preserves the final cave or lift step on reload",async()=>{
  const {plan,main:complete,route}=sumeru();
  assert.equal(sumeruLinks.passageLinks.size,15);
  for(const [target,from] of sumeruLinks.passageLinks) {
    const main=[32875,38812].includes(target) ? route("rocks") : complete;
    const index=main.points.findIndex(p=>p.id===from);
    const next=main.points[index+1];
    assert.equal(next.id,target);
    const total=next.script.via.length;
    const g=harness({route:main.id},[plan]).guide;
    await g.start();
    g.move(index);
    while(g.checkpoint.via) g.confirmComplete();
    g.confirmComplete();
    assert.equal(g.sumeruStop.id,target);
    assert.equal(g.checkpoint.index,total-1);
    assert.equal(g.checkpoint.via.mode,"walk");
    assert.equal(g.checkpoint.via.name,next.script.via.at(-1).name);
    assert.equal(plannedLeg(g.route,index+1,index,total-1).start.id,from);
    const pin=main.points[index];
    assert.equal(g.book.sample(g.route,g.progress,{x:pin.x,y:pin.y,span:120,score:.96,margin:.1},4000).frozen,false);
    assert.deepEqual([...g.settings.ledger.confirmed],[from]);
    const again=harness(structuredClone({...g.settings,checkpoints:g.book.data}),[plan]).guide;
    await again.start();
    assert.equal(again.checkpoint.index,total-1);
    assert.equal(plannedLeg(again.route,index+1,-1,total-1).start.id,from);
    again.showReturn();
    assert.deepEqual(plannedLeg(again.returning.view,0,-1,total-1).start,again.returning.steps[total-2]);
    g.shiftAction(-1);
    g.confirmComplete();
    assert.equal(g.checkpoint.index,total-1);
    assert.equal(plannedLeg(g.route,index+1,index,total-1).start.name,next.script.via.at(-2).name);
    assert.equal(again.returning.steps[0].mode,"teleport");
    assert.equal(again.returning.steps.length,total+1);
    again.finishReturn();
    again.confirmComplete();
    assert.equal(again.sumeruStop.id,target);
    assert.equal(again.checkpoint.via,null);
    assert.deepEqual([...again.settings.ledger.confirmed],[from]);
    const other=harness({route:main.id},[plan]).guide;
    await other.start();other.move(index);other.move("visit");
    assert.equal(other.sumeruStop.id,target);
    assert.equal(other.checkpoint.via.mode,"teleport");
    for(const guide of [g,again,other]) guide.close();
  }
});

test("the fire-pillar chest leads straight to the fan but a skip or a fresh visit starts at the southwest entrance",async()=>{
  const {plan,main}=sumeru();
  const index=main.points.findIndex(p=>p.id===41252);
  const g=harness({route:main.id},[plan]).guide;
  await g.start();
  g.move(index);
  while (g.checkpoint.via) g.confirmComplete();
  g.confirmComplete();
  assert.equal(g.sumeruStop.id,36773);
  assert.equal(g.checkpoint.index,2);
  assert.match(g.checkpoint.via.name,/风场/);
  assert.deepEqual(g.book.history.filter(c=>c.id===36773).map(c=>c.via).join(","),"2");
  const resumed=harness(structuredClone({...g.settings,checkpoints:g.book.data}),[plan]).guide;
  await resumed.start();
  assert.equal(resumed.checkpoint.index,2);
  resumed.showReturn();
  assert.equal(resumed.returning.steps.length,4);
  assert.match(resumed.returning.steps[0].name,/西南/);
  assert.match(resumed.returning.steps[2].name,/风场/);
  resumed.finishReturn();
  assert.ok(!resumed.settings.ledger.confirmed.includes(36773));
  resumed.move(0);resumed.move(index+1);
  assert.equal(resumed.checkpoint.via.mode,"teleport");
  const skipped=harness({route:main.id},[plan]).guide;
  await skipped.start();
  skipped.move(index);skipped.move("visit");
  assert.equal(skipped.sumeruStop.id,36773);
  assert.equal(skipped.checkpoint.via.mode,"teleport");
  for (const guide of [g,resumed,skipped]) guide.close();
});

test("Sumeru detects a long gap when alternate walks already covered the middle, and keeps that via on reload",async()=>{
  const {plan,main}=sumeru();
  const from=main.points.findIndex(p=>p.id===29216), to=main.points.findIndex(p=>p.id===29162);
  const confirmed=main.points.slice(from+1,to).map(p=>p.id);
  assert.ok(confirmed.length>0);
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:29216},confirmed,visited:[]}},[plan]),g=h.guide;
  await g.start();
  while(g.checkpoint.via)g.confirmComplete();
  g.confirmComplete();
  assert.equal(g.sumeruStop.id,29162);
  assert.equal(g.checkpoint.via.mode,"teleport");
  assert.equal(g.checkpoint.via.x,main.points[to].anchor.x);
  g.confirmComplete();await g.saving;
  const next=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  await next.start();
  assert.equal(next.sumeruStop.id,29162);
  assert.equal(next.checkpoint.via,null);
  assert.deepEqual([...next.settings.ledger.confirmed],[...confirmed,29216]);
  next.close();g.close();
});

test("Sumeru clipboard cross-map directions use mine landmarks, not the mine cursor or capture",async()=>{
  const {plan,route}=sumeru(),album=route("pictures");
  const mine=fields["./mineRoutes"].minePlan(guideSources(dataFile("chasm"),["地下矿区"])[0]);
  const cursor={[mine.id]:90026466,[album.id]:28841};
  for (const track of [true,false]) {
    const h=harness({route:album.id,ledger:{cursor,confirmed:[90026480],visited:[90026465]}},[mine,plan]);
    const g=h.guide;
    await g.start();
    if (track) {g.begin();await flush();}
    assert.equal(g.canFindSeed,true);
    const previous=JSON.stringify(g.settings.ledger),stage=g.checkpoint.index;
    assert.equal(g.checkpoint.via.mode,"teleport");
    g.showSeed();
    const path=g.returning;
    assert.equal(path.view.mapId,9);
    assert.equal(path.steps.length,7);
    assert.equal(path.steps[0].mode,"teleport");
    assert.equal(path.steps.at(-1).name,"树洞宝箱");
    for(const [index,id] of [90025512,90025513,90026465,90026466,90026467,90026480].entries()) {
      const p=mine.all.points.find(p=>p.id===id);
      const step=path.steps[index+1];
      assert.deepEqual([step.x,step.y],[p.x,p.y]);
    }
    if (track) {
      assert.equal(h.trackers.at(-1).route.mapId,9);
      assert.ok(h.trackers.at(-2).closed);
    }
    g.returnStep(1);g.finishReturn();
    assert.equal(g.returning,undefined);
    assert.equal(g.checkpoint.index,stage);
    g.showSeed();
    for (let i=0;i<7;i++) g.confirmComplete();
    assert.equal(g.returning.view.mapId,2);
    assert.equal(g.returning.steps.at(-1).x,album.points.find(p=>p.id===28841).x);
    assert.equal(g.checkpoint.index,stage);
    if (track) assert.equal(h.trackers.at(-1).route.mapId,2);
    else assert.equal(h.trackers.length,0);
    g.finishReturn();
    assert.equal(g.sumeruStop.id,28841);
    assert.equal(JSON.stringify(g.settings.ledger),previous);
    g.close();
  }
});

test("Sumeru temporary trips preserve an in-progress cave, its warp and the original ledger",async()=>{
  const {plan,main}=sumeru();
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:33502},confirmed:[41931,36732,36864],visited:[47092]}},[plan]);
  const g=h.guide;
  await g.start();
  g.confirmComplete();
  const stage=g.checkpoint.index, entrance=g.checkpoint.via.name, ledger=JSON.stringify(g.settings.ledger);
  assert.equal(stage,1);
  g.showSumeruTrip("partMissing");
  g.showSumeruTrip("partHall",true);
  assert.equal(g.returning,undefined);
  const done=[];
  for (const trip of [...trips.partTrips,...trips.utilityTrips]) {
    const route=trips.sumeruSteps(plan,trip.key);
    const alternative=trips.sumeruSteps(plan,trip.key,true);
    g.showSumeruTrip(trip.key);
    const opening=g.returning;
    assert.equal(opening.errand.key,trip.key);
    assert.equal(opening.trip,"sumeru");
    assert.equal(opening.steps[0].mode,"teleport");
    assert.equal(opening.steps.length,route.steps.length);
    assert.equal(opening.errand.alternative,!!alternative);
    g.showSumeruTrip("tree");
    g.showSumeruTrip("invalid",true);
    g.showSurfaceEntrance();
    g.move("visit");
    assert.equal(g.returning,opening);
    if (alternative) {
      if (opening.end>0) {
        g.returnStep(1);
        g.showSumeruTrip(trip.key,true);
        assert.equal(g.returning.index,1);
        g.returnStep(-1);
      }
      g.showSumeruTrip(trip.key,true);
      assert.equal(g.returning.errand.alternative,false);
      assert.equal(g.returning.steps.length,alternative.steps.length);
      assert.equal(g.returning.steps[0].mode,"teleport");
      assert.equal(g.returning.view.start.layer,0);
      assert.equal(g.returning.steps.at(-1).x,opening.steps.at(-1).x);
      assert.equal(g.returning.steps.at(-1).y,opening.steps.at(-1).y);
    }
    const n=g.returning.end;
    for(let i=0;i<n;i++) g.confirmComplete();
    assert.deepEqual([...g.settings.sumeruDone],done);
    if (trips.partTrips.includes(trip)) {
      done.push(trip.key);
      g.configure({sumeruDone:[...done]});
      assert.equal(g.returning.index,n);
    }
    g.confirmComplete();
    assert.equal(g.returning.errand,undefined);
    assert.equal(g.returning.steps[1].name,entrance);
    g.finishReturn();
    assert.equal(g.sumeruStop.id,33502);
    assert.equal(g.checkpoint.via.name,entrance);
    assert.equal(g.checkpoint.index,stage);
    assert.equal(JSON.stringify(g.settings.ledger),ledger);
  }
  await g.saving;
  const reboot=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await reboot.start();
  assert.deepEqual([...reboot.settings.sumeruDone],done);
  assert.equal(reboot.checkpoint.via.name,entrance);
  assert.equal(reboot.sumeruStop.id,33502);
  assert.equal(reboot.returning,undefined);
  reboot.close();
});

test("stone detours retry only the chosen glyph, preserve the main cave and never restore an obelisk automatically",async()=>{
  const {plan,main,route}=sumeru(),stones=route("stones");
  for (const [id,ids] of sumeruLinks.stoneSets) {
    const h=harness({route:main.id,ledger:{cursor:{[main.id]:33502,[stones.id]:id},
      confirmed:[ids[1]],visited:[ids[0],47092],reasons:{[ids[0]]:"height",47092:"coop"}}},[plan]);
    const g=h.guide;
    await g.start();
    g.confirmComplete();
    const cave=g.checkpoint.via.name;
    g.configure({route:stones.id});
    assert.equal(g.sumeruStop.id,id);
    assert.ok(!g.fieldSource(ids[1],true));
    assert.ok(!g.fieldSource(ids[0]));
    assert.ok(g.fieldSource(ids[0],true).pending);
    g.leaveField(ids[0],47092);
    assert.equal(g.sumeruStop.id,id);
    g.leaveField(ids[0],ids[0]);
    assert.equal(g.sumeruStop.id,ids[0]);
    assert.equal(g.obeliskReturn.point.id,id);
    assert.equal(g.route.id,main.id);
    assert.deepEqual([...g.settings.ledger.visited],[47092]);
    assert.equal(g.settings.ledger.reasons[47092],"coop");
    for(let j=0;j<10 && g.checkpoint.via;j++) g.confirmComplete();
    assert.equal(g.checkpoint.via,null);
    g.confirmComplete();
    assert.match(g.detour.hint,/回尖碑/);
    g.showSumeruTrip("partTomb");
    assert.equal(g.obeliskReturn,undefined);
    g.finishReturn();
    await g.saving;
    const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
    g.close();
    await r.start();
    const saved=r.obeliskReturn;
    assert.equal(saved.point.id,id);
    r.returnToField(saved.mark,{onSite:true});
    assert.equal(r.route.id,main.id);
    r.returnToField(saved.mark);
    assert.equal(r.route.id,stones.id);
    assert.equal(r.sumeruStop.id,id);
    assert.equal(r.checkpoint.via.mode,"teleport");
    assert.deepEqual([...r.settings.ledger.confirmed].sort(),ids.slice(0,2).sort());
    assert.equal(r.fieldDestinations.length,0);
    r.configure({route:main.id});
    assert.equal(r.sumeruStop.id,33502);
    assert.equal(r.checkpoint.via.name,cave);
    r.close();
  }
});

test("a shield detour can start at any of three targets without treating their checks as oculi",async()=>{
  const {plan,main,route}=sumeru(),oculi=route("oculi");
  const marks=[31177,31179,31178];
  const h=harness({route:oculi.id,ledger:{cursor:{[main.id]:33502,[oculi.id]:29186},confirmed:[28835],visited:[]}},[plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.sumeruStop.id,29186);
  assert.ok(!g.fieldSource(marks[0]).nearby);
  while(g.checkpoint.via) g.confirmComplete();
  for (const id of marks) assert.ok(g.fieldSource(id).nearby);
  g.leaveField(marks[0],undefined,true);
  assert.equal(g.route.id,main.id);
  assert.equal(g.confirmedLabel,"已收 1");
  assert.equal(g.checkpoint.via,null);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await r.start();
  for (const [i,id] of marks.entries()) {
    assert.equal(r.sumeruStop.id,id);
    assert.equal(r.checkpoint.via,null);
    r.confirmComplete();
    assert.equal(r.confirmedLabel,"已收 1 · 已核 "+(i+1));
    assert.ok(!r.settings.ledger.confirmed.includes(29186));
  }
  assert.equal(r.sumeruReturn.id,29186);
  r.returnToField(r.sumeruReturn,{onSite:true});
  assert.equal(r.route.id,oculi.id);
  assert.equal(r.sumeruStop.id,29186);
  assert.equal(r.checkpoint.via,null);
  assert.equal(r.confirmedLabel,"已收 0");
  r.confirmComplete();
  assert.equal(r.confirmedLabel,"已收 1");
  r.configure({route:main.id});
  assert.equal(r.sumeruStop.id,33502);
  assert.equal(r.confirmedLabel,"已收 2 · 已核 3");
  r.close();
});

test("a pending flower can be retried on a nested detour without losing the previous cave or crediting a plume",async()=>{
  const {plan,main,route}=sumeru(),plumes=route("plumes");
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:33502},visited:[46445,47092],
    confirmed:[],reasons:{46445:"quest",47092:"coop"}}},[plan]),g=h.guide;
  await g.start();
  g.confirmComplete();
  const cave=g.checkpoint.via.name;
  g.configure({route:plumes.id});
  g.move(plumes.points.findIndex(p=>p.id===46437));
  assert.equal(g.fieldSource(46867).nearby,false);
  g.leaveField(46867,undefined,true);
  assert.equal(g.sumeruStop.id,46437);
  while(g.checkpoint.via) g.confirmComplete();
  assert.equal(g.fieldSource(46867).nearby,true);
  g.leaveField(46867,undefined,true);
  assert.equal(g.sumeruStop.id,46867);
  assert.equal(g.checkpoint.via,null);
  assert.equal(g.fieldSource(46445),undefined);
  g.leaveField(46445,47092);
  assert.equal(g.sumeruStop.id,46867);
  g.leaveField(46445,46445);
  assert.equal(g.sumeruStop.id,46445);
  assert.deepEqual([...g.progress.visited],[47092]);
  assert.equal(g.settings.ledger.reasons[47092],"coop");
  assert.equal(g.fieldDestinations.length,2);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await r.start();
  while(r.checkpoint.via) r.confirmComplete();
  r.confirmComplete();
  r.returnToField(r.fieldDestinations.find(d=>d.point.id===46867).mark);
  assert.equal(r.sumeruStop.id,46867);
  assert.equal(r.checkpoint.via.mode,"teleport");
  while(r.checkpoint.via) r.confirmComplete();
  r.confirmComplete();
  assert.equal(r.sumeruReturn.id,46437);
  r.returnToField(r.sumeruReturn,{onSite:true});
  assert.equal(r.route.id,plumes.id);
  assert.equal(r.sumeruStop.id,46437);
  assert.equal(r.checkpoint.via,null);
  assert.deepEqual([...r.settings.ledger.confirmed],[46445,46867]);
  assert.deepEqual([...r.progress.collected],[]);
  r.configure({route:main.id});
  assert.equal(r.sumeruStop.id,33502);
  assert.equal(r.checkpoint.via.name,cave);
  r.close();
});

test("camp, co-op, rain and mailbox can be deferred from the field and resumed from another region",async()=>{
  const {main,plan,route}=sumeru(),[other]=inazumaMaps();
  const h=harness({route:main.id},[plan,other.plan]),g=h.guide;
  await g.start();
  for (const id of [34414,33015,31149,36969,47092,30615]) {
    if (id===30615) g.configure({route:route("rocks").id});
    g.move(g.route.points.findIndex(p=>p.id===id));
    const dest=g.nextAfterVisit.point.id;
    if (id===36969) assert.ok(!sumeruLinks.latePictures.includes(dest));
    if (id===34414) g.configure({sumeruCamp:2});
    g.deferVisit(id+1);
    assert.equal(g.sumeruStop.id,id);
    g.deferVisit(id);
    assert.equal(g.sumeruStop.id,dest);
  }
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  g.configure({route:other.main.id});
  assert.equal(g.fieldDestinations.length,0);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan,other.plan]).guide;
  g.close();
  await r.start();
  const deferred=r.returnsFor(plan.id);
  assert.equal(deferred.length,6);
  for (const {mark} of deferred) {
    r.returnToField(mark,{planId:plan.id});
    assert.equal(r.sumeruStop.id,mark.id);
    assert.equal(r.checkpoint.via.mode,"teleport");
    r.move("visit");
    assert.equal(r.settings.ledger.reasons[mark.id],sumeruProgress.sumeruVisit(mark.id).reason);
  }
  assert.equal(r.returnsFor(plan.id).length,0);
  assert.equal(r.settings.ledger.visited.length,6);
  assert.equal(r.settings.sumeruCamp,2);
  r.close();
});

test("all 319 deferrable Sumeru chapters and an earlier island reminder survive saving and changing maps",async()=>{
  const {main,plan}=sumeru(),[island]=inazumaMaps();
  const h=harness({route:island.main.id},[plan,island.plan]),g=h.guide;
  await g.start();
  const firstIsland=g.fieldStop.id;
  g.leaveField();
  g.configure({route:main.id});
  const ids=[];
  while (g.nextFieldSection) {
    ids.push(g.fieldStop.id);
    assert.ok(ids.length<main.points.length);
    g.leaveField();
  }
  assert.equal(ids.length,319);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan,island.plan]).guide;
  g.close();
  await r.start();
  const rows=r.returnsFor(plan.id);
  assert.deepEqual(Array.from(rows,d=>d.mark.id),ids.slice().reverse());
  assert.equal(r.returnsFor(island.plan.id)[0].mark.id,firstIsland);
  assert.equal(r.settings.ledger.confirmed.length+r.settings.ledger.visited.length,0);
  r.returnToField(rows.at(-1).mark);
  assert.equal(r.fieldStop.id,ids[0]);
  assert.equal(r.checkpoint.via.mode,"teleport");
  assert.equal(r.fieldDestinations.length,ids.length-1);
  r.close();
});

test("grouping weather or dream stops is explicit, section-local and reversible on another map",async()=>{
  const {plan,route}=sumeru(),rocks=route("rocks"),[other]=inazumaMaps();
  const h=harness({route:rocks.id},[plan,other.plan]),g=h.guide;
  await g.start();
  const target=id=>g.move(rocks.points.findIndex(p=>p.id===id));
  target(30592);
  assert.deepEqual(g.stateBatch.ids,[30592,30593,30594]);
  const stale=g.stateBatch.ids;
  target(41124);
  g.deferState(stale);
  assert.equal(g.sumeruStop.id,41124);
  const rain=[41124,30617,30618,36196,30615,30616];
  assert.deepEqual(g.stateBatch.ids,rain);
  g.deferState(rain.slice(1));
  assert.equal(g.fieldDestinations.length,0);
  g.deferState(rain);
  assert.equal(g.sumeruStop.id,32883);
  assert.deepEqual(Array.from(g.fieldDestinations,d=>d.mark.id),rain);
  target(30592);g.deferState(stale);
  assert.equal(g.sumeruStop.id,30595);
  assert.equal(g.stateBatch,undefined);
  target(30663);assert.equal(g.stateBatch,undefined);
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  g.configure({route:other.main.id});
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan,other.plan]).guide;
  await r.start();
  const rows=r.returnsFor(plan.id);
  assert.deepEqual(Array.from(rows,d=>d.point.id),[...stale,...rain]);
  r.returnToField(rows[5].mark,{planId:plan.id});
  assert.equal(r.sumeruStop.id,30618);
  assert.equal(r.checkpoint.via.mode,"teleport");
  r.move("visit");
  assert.equal(r.settings.ledger.reasons[30618],"dream");
  r.move(rocks.points.findIndex(p=>p.id===41124));
  assert.deepEqual(r.stateBatch.ids,rain.filter(id=>id!==30618));
  assert.equal(r.settings.ledger.confirmed.length,0);
  r.close();g.close();
});

test("board, three quest crates and indoor clue use temporary directions without auto-confirming the original step",async()=>{
  const {plan,main,route}=sumeru();
  const g=harness({route:main.id},[plan]).guide;
  await g.start();
  g.showCityRiddle(true);
  assert.equal(g.returning,undefined);
  for (const [id,first] of [[34945,0],[34710,2],[34830,3],[34831,4]]) {
    const r=id===34945 ? main : route("crates");
    if (g.route.id!==r.id) g.configure({route:r.id});
    g.move(r.points.findIndex(p=>p.id===id));
    const state=JSON.stringify(g.settings.ledger), stage=g.checkpoint.index;
    g.showCityRiddle();
    assert.equal(g.returning.index,first);
    g.confirmComplete();g.finishReturn();
    assert.equal(g.checkpoint.index,stage);
    g.showCityRiddle(true);
    const path=g.returning;
    assert.equal(path.index,0);
    assert.equal(path.trip,"riddle");
    assert.deepEqual(path.steps.filter(p=>p.mode==="teleport").map(p=>p.name),[path.steps[0].name,"纸条三 · 教令院起点","净善宫旁的锚点"]);
    assert.match(path.steps[4].tip,/进入智慧宫后/);
    const pins=[28736,34945,34710,34830,28737,28739,34831];
    for(const [j,num] of pins.entries()){
      const pin=[...main.points,...route("crates").points,...plan.anchors].find(p=>p.id===num);
      assert.equal(g.returning.index,j);
      assert.equal(path.steps[j].x,pin.x);
      assert.equal(path.steps[j].y,pin.y);
      g.move("collect");
      g.confirmComplete();
    }
    assert.equal(g.returning,undefined);
    assert.equal(g.sumeruStop.id,id);
    assert.equal(g.checkpoint.index,stage);
    assert.equal(JSON.stringify(g.settings.ledger),state);
  }
  g.close();
});

test("a Sumeru cave task pin retains the whole ingress and the unconfirmed reward across a restart",async()=>{
  const {main,plan}=sumeru(),[other]=inazumaMaps();
  const h=harness({route:main.id},[plan,other.plan]),g=h.guide;
  await g.start();
  g.move(main.points.findIndex(p=>p.id===33502));
  const via=[];
  while (g.checkpoint.via) {
    via.push(g.checkpoint.via.name);
    g.confirmComplete();
  }
  assert.equal(via.length,3);
  g.rememberTask();
  g.configure({route:other.main.id});
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan,other.plan]).guide;
  g.close();
  await r.start();
  r.showReturn(true);
  assert.equal(r.sumeruStop.id,33502);
  assert.deepEqual(Array.from(r.returning.steps.slice(0,-1),p=>p.name),via);
  for (let i=0;i<4;i++) r.confirmComplete();
  assert.equal(r.returning,undefined);
  assert.equal(r.sumeruStop.id,33502);
  assert.equal(r.settings.ledger.confirmed.length+r.settings.ledger.visited.length,0);
  r.confirmComplete();
  assert.deepEqual([...r.settings.ledger.confirmed],[33502]);
  assert.equal(r.taskDestination,undefined);
  r.close();
});

test("old Sumeru runs migrate only on request, keep previous pending pins and never overwrite the original",async()=>{
  const {plan,main}=sumeru();
  for (const mode of ["continue","fill","added"]) {
    const initial=oldWalk(plan,33),target=initial.ledger.cursor[plan.id];
    initial.ledger.visited=[initial.ledger.confirmed.pop()];
    const h=harness(initial,[plan]),g=h.guide;
    await g.start();
    const preview=g.smartPreview(plan.id);
    assert.equal(preview.added,1608);
    assert.equal(preview.pending,1);
    assert.equal(preview.next.id,target);
    assert.equal(h.saved.length,0);
    assert.ok(await g.switchSave(mode,plan.id));
    assert.equal(g.route.id,mode==="added"?plan.id+":added":main.id);
    if (mode!=="added") assert.equal(g.sumeruStop.id,mode==="fill"?preview.first.id:target);
    g.configure({sumeruCamp:4,sumeruDone:["power","gold"]});
    const next=g.sumeruStop.id;
    await g.saving;
    const state=await h.rpc.get_smart_progress();
    assert.equal(state.source,plan.id);
    assert.equal(h.saved.length,0);
    g.close();
    const h2=harness(initial,[plan],undefined,state),r=h2.guide;
    await r.start();
    assert.equal(r.sumeruStop.id,next);
    assert.equal(r.settings.sumeruCamp,4);
    assert.equal(await r.switchSave(),true);
    assert.equal(r.route.id,plan.id);
    assert.equal(r.settings.sumeruCamp,0);
    assert.equal(r.route.points[r.progress.index].id,target);
    assert.deepEqual([...r.settings.ledger.visited],initial.ledger.visited);
    assert.equal(h2.saved.length,0);
    r.close();
  }
});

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

test("an old walking checkpoint on the fourth Tsurumi Seelie picks up the revised east-coast entry",async()=>{
  const [islands]=inazumaMaps();
  for (const route of [islands.main.id,islands.route("added").id,islands.route("island:鹤观").id]) {
    const mark={route,id:18747,via:0,signature:"7e27dd26",at:5000,x:110,y:200};
    const g=harness({route,checkpoints:{latest:[mark]},ledger:{cursor:{[route]:18747},
      confirmed:[18575],visited:[18746]}},[islands.plan]).guide;
    await g.start();
    assert.equal(g.inazumaStop.id,18747);
    assert.equal(g.inazumaStop.anchor.id,18586);
    assert.equal(g.checkpoint.via.name,g.inazumaStop.anchor.name);
    assert.equal(g.checkpoint.last.x,undefined);
    assert.deepEqual([...g.settings.ledger.confirmed],[18575]);
    assert.deepEqual([...g.settings.ledger.visited],[18746]);
    g.close();
  }
});

test("the two-bank puzzle visits the mainland once on a jump, return or added-only walk",async()=>{
  const [surface]=inazumaMaps();
  for(const route of [surface.main,surface.route("island:神无冢"),surface.route("added")]) {
    const island=route.points.findIndex(p=>p.id===16779);
    const coast=route.points.findIndex(p=>p.id===14186);
    const h=harness({route:route.id},[surface.plan]),g=h.guide;
    await g.start();
    if (coast>=0) {
      assert.equal(coast+1,island);
      g.move(coast);
      assert.equal(g.inazumaStop.script.no,"机关立方 22");
      g.confirmComplete();
      assert.equal(g.checkpoint.via,null);
      g.confirmComplete();
      assert.equal(g.inazumaStop.id,16779);
      assert.equal(g.checkpoint.via,null);
      assert.deepEqual([...g.settings.ledger.confirmed],[14186]);
      g.showReturn();
      assert.deepEqual(Array.from(g.returning.steps.slice(0,2),s=>s.name),["踏鞴砂南侧锚点","岸边立方"]);
      assert.equal(g.returning.steps.length,3);
      g.finishReturn();
      g.move(island+1);
    }
    g.move(island);
    assert.equal(g.inazumaStop.script.no,"机关立方 19");
    assert.equal(g.checkpoint.via.name,"踏鞴砂南侧锚点");
    g.confirmComplete();
    assert.equal(g.checkpoint.via.name,"岸边立方");
    await g.saving;
    const resumed=harness(structuredClone(h.saved.at(-1)),[surface.plan]).guide;
    g.close();
    await resumed.start();
    assert.equal(resumed.checkpoint.via.name,"岸边立方");
    resumed.confirmComplete();
    assert.equal(resumed.checkpoint.via,null);
    assert.equal(resumed.inazumaStop.id,16779);
    assert.deepEqual([...resumed.settings.ledger.confirmed],coast>=0 ? [14186] : []);
    resumed.close();
  }
});

test("deferred flowers and Chouji's first chest are accessible after leaving the islands",async()=>{
  const [{plan,main},deep]=inazumaMaps();
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:14545},visited:[14027,14546]}},[plan,deep.plan]);
  const g=h.guide;
  await g.start();
  g.deferVisit(14545);
  g.move(main.points.findIndex(p=>p.id===14028));
  assert.equal(g.fieldSource(14027),undefined);
  g.leaveField(14027,14546);
  assert.equal(g.inazumaStop.id,14028);
  g.leaveField(14027,14027);
  assert.equal(g.inazumaStop.id,14027);
  assert.deepEqual([...g.settings.ledger.visited],[14546]);
  g.configure({route:deep.main.id});
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan,deep.plan]).guide;
  g.close();
  await r.start();
  assert.equal(r.fieldDestinations.length,0);
  assert.equal(r.returnsFor(deep.plan.id).length,0);
  const marks=r.returnsFor(plan.id).map(d=>d.mark);
  assert.deepEqual(Array.from(marks,m=>m.id),[14028,14545]);
  r.returnToField(marks[1],{planId:deep.plan.id});
  assert.equal(r.route.id,deep.main.id);
  r.returnToField(marks[1],{planId:plan.id});
  assert.equal(r.inazumaStop.id,14545);
  assert.equal(r.checkpoint.via.mode,"teleport");
  assert.equal(r.returnsFor(plan.id)[0].mark.id,14028);
  assert.equal(r.settings.ledger.confirmed.length,0);
  r.close();
});

test("Araumi and three trial islands can be approached from an unlocked side without claiming landmarks",async()=>{
  const [island,deep]=inazumaMaps();
  const starts=new Map([[47990,12735],[70021593,70021577],[70021594,70021589],[70021592,70021584]]);
  let seen=new Set(),count=0;
  for (const {plan,main} of [island,deep]) {
    const g=harness({route:main.id},[plan]).guide;
    await g.start();
    for(const route of plan.variants) for(const [index,p] of route.points.entries()){
      if(!starts.has(p.anchor.id)) continue;
      count++;
      seen.add(p.anchor.id);
      g.configure({route:route.id});
      g.move(index);
      const old=JSON.stringify(g.settings.ledger);
      const saved=g.checkpoint.index;
      const path=g.surfaceEntrance;
      assert.ok(path);
      const a=main.points.find(t=>t.anchor.id===starts.get(p.anchor.id)).anchor;
      assert.deepEqual([path[0].x,path[0].y],[a.x,a.y]);
      assert.equal(path.at(-1).mode,route.mapId===7 ? "portal":"walk");
      assert.equal(path.length,route.mapId===7 ? 3:5);
      g.showSurfaceEntrance();
      assert.equal(g.returning.trip,"entrance");
      assert.equal(g.returning.view.mapId,route.mapId);
      g.confirmComplete();g.finishReturn();
      assert.equal(g.checkpoint.index,saved);
      g.showReturn();g.showSurfaceEntrance();
      assert.equal(g.returning.trip,"entrance");
      assert.equal(g.returning.steps[path.length-1].x,p.anchor.x);
      const n=g.returning.end+1;
      for(let j=0;j<n;j++)g.confirmComplete();
      assert.equal(g.returning,undefined);
      assert.equal(g.inazumaStop.id,p.id);
      assert.equal(g.checkpoint.index,1);
      assert.equal(JSON.stringify(g.settings.ledger),old);
    }
    g.close();
  }
  assert.deepEqual(seen,new Set(starts.keys()));
  assert.ok(count>=40);
});

test("all five library trips keep both maps' progress intact and never tick the book",async()=>{
  const [island,deep]=inazumaMaps();
  const h=harness({route:deep.main.id,ledger:{cursor:{[island.main.id]:13760,[deep.main.id]:70021595},
    confirmed:[70021737,70022358],visited:[70021687,12843]},inazumaDone:["cycle","bookLight"]},[island.plan,deep.plan]);
  const g=h.guide;
  await g.start();
  while(g.checkpoint.via) g.confirmComplete();
  const state=()=>JSON.stringify([g.route.id,g.settings.ledger,g.settings.inazumaDone,g.settings.inazumaReturns,
    g.checkpoint.index,g.inazumaStop.id,g.settings.taskReturn]);
  const saved=state();
  g.showBook("bad");assert.equal(g.returning,undefined);
  for(const {key,name} of [...inazumaProgress.books,{key:"library",name:"龙蛇藏归辑录 · 绘真"}]){
    for(const abort of [true,false]){
      g.showBook(key);
      const path=g.returning;
      assert.equal(path.trip,"book");
      assert.equal(path.title,name);
      const expectSite=key==="bookDragon" ? 15145 : key==="library" ? 70022370 : key==="bookLab" ? 70022364 : null;
      if (expectSite) {
        const site=(key==="bookDragon" ? island : deep).plan.references.get(expectSite);
        assert.ok(path.steps.some(s=>s.x===site.x && s.y===site.y));
        if(key==="bookLab") assert.deepEqual(Array.from(path.steps.slice(1),s=>s.name),
          ["蛇回捷径","研究所 · 宫地","研究所 · 冰碑"]);
      }
      assert.equal(path.view.mapId,key==="bookDragon"?2:7);
      assert.equal(g.displayAnchors,key==="bookDragon"?island.plan.anchors:deep.plan.anchors);
      assert.equal(path.steps[0].mode,"teleport");
      assert.ok(path.steps.every(v=>v.manual && v.tip && Number.isFinite(v.x+v.y)));
      g.move("collect");g.move("visit");
      g.returnStep(1);g.returnStep(-1);
      if(abort) g.finishReturn();
      else {
        for(let i=0;i<=path.end;i++)g.confirmComplete();
        assert.equal(g.returning.trip,undefined);
        assert.equal(g.returning.view.mapId,7);
        assert.equal(g.returning.steps.at(-1).x,g.inazumaStop.x);
        g.finishReturn();
      }
      assert.equal(g.returning,undefined);
      assert.equal(state(),saved);
    }
  }
  g.configure({route:island.main.id});
  g.showBook("bookDragon");
  assert.equal(g.returning,undefined);
  assert.equal(g.inazumaStop.id,13760);
  g.close();
});

test("first water level crates can be borrowed in order, then restored through a restart",async()=>{
  const [island]=inazumaMaps();
  const {main,plan}=island,crates=island.route("crates");
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:17756,[crates.id]:crates.points[3].id}}},[plan]);
  const g=h.guide;
  await g.start();
  assert.match(g.departureReminder,/木匣/);
  g.leaveField(68272,undefined,true);
  assert.equal(g.inazumaStop.id,17756);
  while(g.checkpoint.via) g.confirmComplete();
  g.leaveField(68272,undefined,true);
  assert.equal(g.inazumaStop.id,68272);
  assert.equal(g.checkpoint.via,null);
  g.confirmComplete();
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();await r.start();
  assert.equal(r.settings.inazumaTrip.route,crates.id);
  for(const id of [68273,68270,68271]){
    assert.equal(r.inazumaStop.id,id);
    assert.equal(r.poolReturn,undefined);
    assert.equal(r.checkpoint.via,null);
    r.confirmComplete();
  }
  assert.equal(r.poolReturn.id,17756);
  assert.match(r.cues.detour,/四只木匣已收/);
  r.returnToField(r.poolReturn,{onSite:true});
  assert.equal(r.route.id,main.id);
  assert.equal(r.checkpoint.via,null);
  assert.equal(r.inazumaStop.id,17756);
  assert.equal(r.settings.ledger.cursor[crates.id],crates.points[3].id);
  assert.deepEqual([...r.settings.ledger.confirmed],inazumaProgress.poolCrates);
  r.showReturn();
  assert.equal(r.returning.steps[0].mode,"teleport");
  r.finishReturn();r.move(main.points.findIndex(p=>p.id===17756));
  assert.doesNotMatch(r.departureReminder ?? "",/木匣/);
  assert.equal(r.fieldSource(68272,true),undefined);
  r.close();
});

test("a skipped pool crate remains pending and never prompts a second drain",async()=>{
  const [island]=inazumaMaps(), {main,plan}=island;
  const occupied=inazumaProgress.poolCrates.slice(0,-1);
  const id=inazumaProgress.poolCrates.at(-1);
  const g=harness({route:main.id,ledger:{confirmed:occupied,cursor:{[main.id]:17756}}},[plan]).guide;
  await g.start();
  g.leaveField(id);
  while(g.checkpoint.via)g.confirmComplete();
  g.move("visit");
  assert.match(g.cues.detour,/待核.*先别开闸/);
  g.returnToField(g.poolReturn,{onSite:true});
  assert.equal(g.cues.detour,undefined);
  assert.ok(g.fieldSource(id,true).pending);
  assert.equal(g.fieldSource(id),undefined);
  assert.deepEqual([...g.settings.ledger.confirmed],occupied);
  g.close();
});

test("all island links work in reverse even from a walk that omits the source, without consuming pending notes",async()=>{
  let links=0,subset=0;
  for(const {main,plan} of inazumaMaps()) {
    const g=harness({},[plan]).guide;
    await g.start();
    for(const source of main.points.filter(p=>p.script.relatedId)) {
      const at=source.script.relatedId;
      const route=plan.variants.find(r=>r.points.some(p=>p.id===at)&&!r.points.some(p=>p.id===source.id)) ?? main;
      if(route!==main) subset++;
      const ledger={cursor:{[route.id]:at},confirmed:[],visited:[source.id],reasons:{[source.id]:"key"}};
      // The last Kito visit is only offered after the earlier meetings.
      if(source.id===19409) ledger.confirmed=inazumaProgress.kitoMeetings.slice(0,-1);
      g.applySave({route:route.id,ledger});
      assert.ok(g.islandSources.some(p=>p.id===source.id),source.id);
      assert.equal(g.fieldSource(source.id),undefined);
      const dest=g.fieldSource(source.id,true);
      assert.equal(dest.target,source.id);
      assert.ok(dest.pending && !dest.nearby);
      g.showCheckedSource(source.id,at);
      g.leaveField(source.id,at);
      g.leaveField(source.id);
      assert.equal(g.returning,undefined);
      assert.equal(g.fieldStop.id,at);
      assert.equal(g.settings.ledger.reasons[source.id],"key");
      g.leaveField(source.id,source.id);
      assert.equal(g.fieldStop.id,source.id);
      assert.equal(g.route.id,main.id);
      assert.deepEqual([...g.settings.ledger.visited],[]);
      assert.ok(!g.settings.ledger.confirmed.includes(at));
      assert.equal(g.fieldDestinations[0].mark.id,at);
      links++;
    }
    g.close();
  }
  assert.equal(links,81);
  assert.ok(subset>0);
});

test("nearby island checks require explicit on-site intent, keep the borrowed main cursor and never award the linked item",async()=>{
  let count=0;
  for(const {main,plan} of inazumaMaps()) {
    const g=harness({},[plan]).guide;
    await g.start();
    for(const [i,source] of main.points.entries()) {
      if(!source.script.relatedId) continue;
      const at=source.script.relatedId;
      const route=plan.variants.find(r=>r!==main && r.id!==main.id && r.points.some(p=>p.id===at)) ?? main;
      const saved=main.points[0].id;
      g.applySave({route:route.id,ledger:{cursor:{[main.id]:saved,[route.id]:at}}});
      while(g.checkpoint.via)g.confirmComplete();
      const nearby=g.fieldSource(source.id)?.nearby;
      g.leaveField(source.id,undefined,true);
      if(!nearby) {
        assert.equal(g.fieldStop.id,at);
        assert.equal(g.fieldDestinations.length,0);
        continue;
      }
      assert.notEqual(route.id,main.id);
      assert.equal(main.points[i+1].id,at);
      assert.equal(g.fieldStop.id,source.id);
      assert.equal(g.checkpoint.via,null);
      assert.equal(g.localReturn,undefined);
      g.confirmComplete();
      assert.equal(g.localReturn.id,at);
      assert.match(g.cues.detour,/奖励仍需单独确认/);
      g.returnToField(g.localReturn,{onSite:true});
      assert.equal(g.route.id,route.id);
      assert.equal(g.fieldStop.id,at);
      assert.equal(g.checkpoint.via,null);
      assert.equal(g.settings.ledger.cursor[main.id],saved);
      assert.deepEqual([...g.settings.ledger.confirmed],[source.id]);
      assert.equal(g.fieldDestinations.length,0);
      count++;
    }
    g.close();
  }
  assert.equal(count,7);
});

test("checked sources are read-only directions even on locked underground entries and an interrupted detour",async()=>{
  const [,deep]=inazumaMaps(),su=sumeru();
  const keys=deep.route("keys"),seals=deep.route("seals");
  const glyph=Array.from(keys.points.filter(p=>p.name.endsWith("Ⅰ")),p=>p.id);
  const at=70022738,from=deep.main.id;
  const h=harness({route:from,ledger:{cursor:{[from]:at,[keys.id]:keys.points[0].id,[seals.id]:seals.points.at(-1).id},
    confirmed:glyph,visited:[]}},[deep.plan,su.plan]),g=h.guide;
  await g.start();
  assert.ok(g.missingKeys.length && g.missingKeys.every(p=>!p.name.endsWith("Ⅰ")));
  assert.deepEqual(Array.from(g.checkedKeys,p=>p.id).sort(),[...glyph].sort());
  const id=g.checkedKeys.at(-1).id;
  g.showCheckedSource(id,at+1);
  g.showCheckedSource(g.missingKeys[0].id,at);
  assert.equal(g.returning,undefined);
  g.leaveField(70022237);
  const mark=g.fieldDestinations[0].mark;
  const snapshot=JSON.stringify(g.settings);
  const original=g.checkpoint.index;
  g.showCheckedSource(id,70022237);
  assert.equal(g.returning.trip,"recheck");
  assert.equal(g.returning.view.points[0].id,id);
  g.move("collect");
  g.leaveField();
  g.returnToField(mark);
  assert.equal(g.fieldStop.id,70022237);
  while(g.returning?.trip==="recheck")g.confirmComplete();
  assert.equal(g.returning.view.points[0].id,70022237);
  g.finishReturn();
  assert.equal(g.checkpoint.index,original);
  assert.equal(JSON.stringify(g.settings),snapshot);
  g.showCheckedSource(id,70022237);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[deep.plan,su.plan]).guide;
  await r.start();
  assert.equal(r.returning,undefined);
  assert.equal(r.fieldStop.id,70022237);
  r.returnToField(r.fieldDestinations[0].mark);
  assert.equal(r.fieldStop.id,at);
  assert.deepEqual([...r.settings.ledger.confirmed].sort(),glyph.sort());
  assert.equal(r.settings.ledger.cursor[seals.id],seals.points.at(-1).id);
  assert.equal(r.settings.ledger.cursor[keys.id],keys.points[0].id);
  g.close();
  const route=su.main.id;
  r.applySave({route,ledger:{cursor:{[route]:29088},confirmed:[33505],visited:[33507],reasons:{33507:"key"}}});
  const state=JSON.stringify(r.settings);
  r.showCheckedSource(id,29088);
  r.showCheckedSource(33507,29088);
  assert.equal(r.returning,undefined);
  r.showCheckedSource(33505,29088);
  assert.equal(r.returning.view.points[0].id,33505);
  const surface=r.surfaceEntrance;
  assert.ok(surface?.length>2);
  r.showSurfaceEntrance();
  assert.equal(r.returning.trip,"recheck");
  assert.equal(r.returning.steps[0].x,surface[0].x);
  assert.equal(r.returning.steps[r.returning.end].x,su.main.points.find(p=>p.id===33505).x);
  while(r.returning?.trip)r.confirmComplete();
  assert.equal(r.returning.view.points[0].id,29088);
  r.finishReturn();
  assert.equal(JSON.stringify(r.settings),state);
  r.close();
});

test("keys are offered by actual glyph and a nested trip restores existing key and seal cursors",async()=>{
  const [,deep]=inazumaMaps();
  const {main,plan}=deep, seals=deep.route("seals"),keys=deep.route("keys");
  const at=70022738;
  const keyCursor=keys.points.at(-2).id,sealCursor=seals.points.at(-1).id;
  const h=harness({route:main.id,ledger:{cursor:{[main.id]:at,[keys.id]:keyCursor,[seals.id]:sealCursor}}},[plan]);
  const g=h.guide;await g.start();
  g.leaveField(70022251);
  assert.equal(g.route.id,seals.id);
  const glyph=g.inazumaStop.name.slice(-1);
  assert.ok(g.missingKeys.length>1);
  assert.ok(g.missingKeys.every(k=>k.name==="键纹"+glyph));
  assert.equal(g.fieldSource(keys.points.find(p=>!p.name.endsWith(glyph)).id),undefined);
  const id=g.missingKeys[0].id;
  g.leaveField(id,undefined,true);
  assert.equal(g.route.id,seals.id);
  g.leaveField(id);
  assert.equal(g.inazumaStop.id,id);
  assert.equal(g.route.id,keys.id);
  assert.equal(g.settings.ledger.cursor[seals.id],sealCursor);
  assert.equal(g.keyReturn.point.id,70022251);
  assert.equal(g.cues.detour,undefined);
  while(g.checkpoint.via)g.confirmComplete();
  g.confirmComplete();
  assert.match(g.cues.detour,/键纹.*回去解印/);
  h.clock(108000);h.tick();
  assert.equal(g.cues.detour,undefined);
  assert.equal(g.keyReturn.point.id,70022251);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();await r.start();
  assert.equal(r.settings.inazumaTrip.route,keys.id);
  assert.equal(r.keyReturn.point.id,70022251);
  assert.equal(r.cues.detour,undefined);
  assert.deepEqual(Array.from(r.fieldDestinations,d=>d.mark.id),[70022251,at]);
  r.returnToField(r.fieldDestinations[0].mark);
  assert.equal(r.settings.inazumaTrip.route,seals.id);
  assert.equal(r.settings.ledger.cursor[keys.id],keyCursor);
  assert.ok(r.missingKeys.every(p=>p.id!==id));
  assert.equal(r.inazumaStop.id,70022251);
  assert.deepEqual([...r.settings.ledger.confirmed],[id]);
  r.returnToField(r.fieldDestinations[0].mark);
  assert.equal(r.inazumaStop.id,at);
  assert.equal(r.settings.ledger.cursor[seals.id],sealCursor);
  assert.equal(r.settings.inazumaTrip,undefined);
  assert.equal(r.confirmedLabel,"已收 1");
  r.close();
});

test("both walks report checks and rewards separately regardless of current marker",async()=>{
  for(const {main,plan} of inazumaMaps()){
    const [a,b]=main.points.filter(p=>p.script.field==="check");
    const [c,d]=main.points.filter(p=>p.script.field==="collect");
    const g=harness({route:main.id,ledger:{confirmed:[a.id,c.id,12345678]}},[plan]).guide;
    await g.start();
    for(const p of [b,d]) {
      g.move(main.points.indexOf(p));
      assert.equal(g.confirmedLabel,"已收 1 · 已核 1");
    }
    g.close();
  }
});

test("all 19 seal groups offer an explicit local return only after the last seal",async()=>{
  const [,deep]=inazumaMaps();
  const seals=deep.route("seals");
  for(const {reward,day,night} of inazumaProgress.sealGroups) {
    const g=harness({route:deep.main.id,ledger:{cursor:{[deep.main.id]:reward}}},[deep.plan]).guide;
    await g.start();
    const order=seals.points.filter(p=>day.includes(p.id)||night.includes(p.id)).map(p=>p.id);
    g.leaveField(order[0],undefined,true);
    assert.equal(g.inazumaStop.id,reward);
    while(g.checkpoint.via) g.confirmComplete();
    g.leaveField(order[0],undefined,true);
    const mark=g.fieldDestinations[0].mark;
    g.returnToField(mark,{onSite:true});
    for(const id of order) {
      assert.equal(g.inazumaStop.id,id);
      assert.equal(g.checkpoint.via,null);
      assert.equal(g.sealReturn,undefined);
      g.confirmComplete();
    }
    assert.equal(g.sealReturn.id,reward);
    assert.match(g.cues.detour,/本组已核齐/);
    g.returnToField(mark,{onSite:true});
    assert.equal(g.inazumaStop.id,reward);
    assert.equal(g.checkpoint.via,null);
    assert.deepEqual([...g.settings.ledger.confirmed],[...order]);
    assert.equal(g.settings.inazumaTrip,undefined);
    g.close();
  }
});

test("a nested offering trip preserves both cave cursors across a map change even with old return records",async()=>{
  const [surface,deep]=inazumaMaps();
  const {plan,main,route}=deep, added=route("added"),seals=route("seals");
  for(const legacy of [false,true]) {
    const h=harness({route:main.id,ledger:{cursor:{[main.id]:70021616}}},[plan,surface.plan]),g=h.guide;
    await g.start();
    g.confirmComplete();
    assert.equal(g.checkpoint.via.name,"洞口");
    g.configure({route:seals.id});
    g.move(seals.points.findIndex(p=>p.id===70022264));
    g.confirmComplete();
    assert.equal(g.checkpoint.via.name,"洞口");
    g.configure({route:added.id});
    g.move(added.points.findIndex(p=>p.id===70023177));
    g.leaveField(70022738);
    g.leaveField(70022251);
    assert.equal(g.settings.inazumaReturns[0].borrowed,true);
    await g.saving;
    const saved=structuredClone(h.saved.at(-1));
    if(legacy) delete saved.inazumaReturns[0].borrowed;
    g.close();
    const next=harness(saved,[plan,surface.plan]),r=next.guide;
    await r.start();
    r.configure({route:surface.main.id});
    await r.saving;
    const reloaded=harness(structuredClone(next.saved.at(-1)),[plan,surface.plan]).guide;
    r.close();
    await reloaded.start();
    const [child,parent]=reloaded.returnsFor(plan.id);
    reloaded.returnToField(child.mark,{planId:plan.id});
    assert.equal(reloaded.inazumaStop.id,70022738);
    while(reloaded.checkpoint.via) reloaded.confirmComplete();
    reloaded.confirmComplete();
    reloaded.returnToField(parent.mark);
    assert.equal(reloaded.inazumaStop.id,70023177);
    reloaded.configure({route:main.id});
    assert.equal(reloaded.inazumaStop.id,70021616);
    assert.equal(reloaded.checkpoint.via.name,"洞口");
    reloaded.configure({route:seals.id});
    assert.equal(reloaded.inazumaStop.id,70022264);
    assert.equal(reloaded.checkpoint.via.name,"洞口");
    assert.deepEqual([...reloaded.settings.ledger.confirmed],[70022738]);
    reloaded.close();
  }
});

test("0.9.6 reordered seals and Date's book retain identical finished warps, changed caves restart",async()=>{
  const [,depths]=inazumaMaps();
  for (const [suffix,id,signature,viaFrom,via] of [
    ["complete",70021687,"c93611b3",70021770,1],
    ["seals",70022245,"0feeb4ee",70022287,1],
    ["seals",70022253,"c2cd29ba",undefined,1],
    ["complete",70023262,"016fc163",70022343,2],
    ["keys",70021616,"47504ecd",undefined,2],
    ["added",70021712,"ba45398a",70023262,2],
  ]) {
    const route=depths.route(suffix).id;
    const mark={route,id,signature,viaFrom,via,at:8100,x:101,y:345};
    const h=harness({route,checkpoints:{latest:[mark],history:[mark]},taskReturn:mark,
      ledger:{cursor:{[route]:id},confirmed:[70021740],visited:[70022346]}},[depths.plan]);
    const g=h.guide;
    await g.start();
    assert.equal(g.inazumaStop.id,id);
    assert.equal(g.checkpoint.index,via===2 ? 0 : 1);
    if (via===2) {
      assert.equal(g.checkpoint.via.mode,"teleport");
      assert.equal(g.inazumaStop.script.via[1].name,"洞口");
      assert.equal(g.checkpoint.last.x,undefined);
    } else {
      assert.equal(g.checkpoint.via,null);
      assert.equal(g.checkpoint.last.x,101);
      assert.equal(g.checkpoint.last.viaFrom,g.inazumaStop.script.viaFrom);
    }
    g.move("next");
    g.showReturn(true);
    assert.equal(g.inazumaStop.id,id);
    assert.equal(g.checkpoint.index,via===2 ? 0 : 1);
    assert.deepEqual([...g.settings.ledger.confirmed],[70021740]);
    assert.deepEqual([...g.settings.ledger.visited],[70022346]);
    g.close();
  }
});

test("a cross-day stop saves the next visit, bypasses all three flower rewards and can return after relaunch",async()=>{
  const [{plan,main}]=inazumaMaps();
  const h=harness({route:main.id},[plan]),g=h.guide;
  await g.start();
  const jump=id=>g.move(main.points.findIndex(p=>p.id===id));
  jump(13256);
  assert.equal(g.nextAfterVisit,undefined);
  jump(12890);
  assert.match(g.departureReminder,/踏鞴物语/);
  g.configure({inazumaDone:["furnace"]});
  assert.equal(g.departureReminder,undefined);
  jump(14512);
  while (g.checkpoint.via) g.confirmComplete();
  const from=g.progress.index;
  g.deferVisit(14545); // stale button from another flower
  assert.equal(g.progress.index,from);
  assert.equal(g.nextAfterVisit.point.id,13780);
  g.configure({inazumaVisits:{flowers:1}});
  g.deferVisit(14512);
  assert.equal(g.inazumaStop.id,13780);
  assert.equal(g.checkpoint.via,null);
  assert.equal(g.progress.from,from);
  assert.equal(g.fieldDestinations.length,1);
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  await g.saving;
  const r=harness(structuredClone(h.saved.at(-1)),[plan]).guide;
  g.close();
  await r.start();
  assert.equal(r.settings.inazumaVisits.flowers,1);
  assert.equal(r.inazumaStop.id,13780);
  r.returnToField(r.fieldDestinations[0].mark);
  assert.equal(r.inazumaStop.id,14512);
  assert.equal(r.checkpoint.via.mode,"teleport");
  while(r.checkpoint.via) r.confirmComplete();
  r.confirmComplete();
  r.deferVisit(14545);
  assert.equal(r.inazumaStop.id,13780);
  assert.deepEqual([...r.settings.ledger.confirmed],[14512]);
  assert.equal(r.fieldDestinations[0].mark.id,14545);
  assert.equal(r.settings.inazumaVisits.flowers,1);
  r.close();
});

test("a search for offerings can branch to seals without claiming a book, chest or apparition",async()=>{
  const [,d]=inazumaMaps();
  const h=harness({route:d.main.id,inazumaDone:["bookLab","bookWater","unknown"],
    inazumaVisits:{mist:2,flowers:4},ledger:{cursor:{[d.main.id]:70023179}}},[d.plan]);
  const g=h.guide;
  await g.start();
  assert.equal(g.inazumaStop.id,70023179);
  assert.deepEqual([...g.settings.inazumaDone],["bookLab","bookWater"]);
  assert.deepEqual(g.settings.inazumaVisits,{mist:2});
  g.leaveField(70022738);
  assert.equal(g.inazumaStop.id,70022738);
  g.leaveField(70022251);
  assert.equal(g.inazumaStop.id,70022251);
  assert.equal(g.fieldDestinations.length,2);
  g.returnToField(g.fieldDestinations[0].mark);
  assert.equal(g.inazumaStop.id,70022738);
  g.configure({inazumaItems:[70022738]});
  g.returnToField(g.fieldDestinations[0].mark);
  assert.equal(g.inazumaStop.id,70023179);
  assert.equal(g.fieldDestinations.length,0);
  assert.equal(g.settings.ledger.confirmed.length+g.settings.ledger.visited.length,0);
  assert.deepEqual([...g.settings.inazumaItems],[70022738]);
  assert.ok(!g.settings.inazumaDone.includes("mirror"));
  g.close();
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
  g.leaveField(19248);
  g.leaveField(19248,19249);
  assert.deepEqual([...g.settings.ledger.visited],[19248,19249]);
  assert.equal(g.inazumaStop.id,19257);
  g.leaveField(19248,19248);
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
  r.returnToField(r.fieldDestinations[0].mark);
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
    g.leaveField(70022266,70022266);
    assert.equal(g.inazumaStop.id,70022266);
    if(action==="return") g.returnToField(g.fieldDestinations[0].mark);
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
    assert.equal(g.fieldSource(19409,true).target,id);
    if(i===2) {
      g.leaveField(19409);
      assert.equal(g.inazumaStop.id,19410);
    }
    g.leaveField(19409,i===2 ? id : undefined);
    assert.equal(g.inazumaStop.id,id);
    assert.equal(g.fieldDestinations[0].point.id,19410);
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
  assert.equal(g.nextFieldSection.index,first+1);
  g.leaveField();
  assert.equal(g.progress.index,first+1);
  assert.equal(g.checkpoint.via.mode,"teleport");
  assert.deepEqual([...g.settings.ledger.confirmed],initial.ledger.confirmed);
  assert.deepEqual([...g.settings.ledger.visited],[13793]);
  const mark=g.fieldDestinations[0].mark;
  assert.equal(mark.id,14025);
  g.leaveField();
  assert.equal(g.fieldDestinations.length,2);
  g.configure({route:deep.main.id});
  g.returnToField(mark);
  assert.equal(g.route.id,deep.main.id);
  assert.equal(g.fieldDestinations.length,0);
  await g.saving;
  const next=harness(structuredClone(h.saved.at(-1)),plans).guide;
  g.close();
  await next.start();
  next.configure({route:main.id});
  assert.equal(next.fieldDestinations.length,2);
  next.returnToField(mark);
  assert.equal(next.progress.index,well);
  assert.equal(next.checkpoint.via.mode,"teleport");
  next.confirmComplete();
  assert.equal(next.checkpoint.via.name,"洞口");
  assert.equal(next.settings.ledger.reasons[13793],"quest");
  next.move("review");
  assert.equal(next.nextFieldSection,undefined);
  assert.equal(next.fieldDestinations.length,0);
  next.leaveField();
  assert.equal(next.progress.reviewing,true);
  next.move("review");
  next.move("reset");
  assert.equal(next.fieldDestinations.length,0);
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
    assert.equal(g.fieldSource(id),undefined);
    g.leaveField(id);
  }
  assert.equal(h.saved.length,0);
  assert.equal(g.fieldDestinations.length,0);
  g.leaveField(13690);
  assert.equal(g.route.id,main.id);
  assert.equal(g.inazumaStop.id,13690);
  assert.equal(g.fieldDestinations[0].point.id,13760);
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
  const saved=r.fieldDestinations[0].mark;
  r.returnToField({...saved,id:12923});
  assert.equal(r.route.id,main.id);
  r.returnToField(saved);
  assert.equal(r.route.id,walk.id);
  assert.equal(r.inazumaStop.id,13760);
  assert.equal(r.settings.inazumaReturns.length,0);
  assert.ok(!r.settings.ledger.confirmed.includes(13760));
  assert.ok(!r.settings.ledger.visited.includes(13760));
  assert.equal(r.fieldSource(13690),undefined);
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
  assert.equal(g.fieldSource(70022251),undefined);
  g.leaveField(70022286);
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
  r.returnToField(r.fieldDestinations[0].mark);
  assert.equal(r.route.id,main.id);
  assert.equal(r.inazumaStop.id,70022760);
  assert.equal(r.progress.collected.length,0);
  assert.equal(r.fieldSource(70022286),undefined);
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
  assert.equal(g.fieldSource(17537).route.id,main.id);
  g.leaveField(17537);
  assert.equal(g.inazumaStop.id,17537);
  assert.equal(g.fieldDestinations[0].point.id,17535);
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

test("a pre-upgrade Liyue cursor can return to each Salt chest without pinning or replaying a reward",async()=>{
  const plan=liyuePlan();
  for(const id of [11569,11511,11510]) {
    const i=plan.all.points.findIndex(p=>p.id===id);
    const start=oldWalk(plan,i);
    const h=harness(start,[plan]),g=h.guide;
    await g.start();
    if(id===11569) { g.shiftAction(1); g.shiftAction(1); }
    else assert.equal(g.checkpoint.via?.mode,"teleport");
    const before=JSON.stringify(g.settings.ledger);
    g.showReturn();
    const path=g.returning;
    assert.equal(path.end,2);
    assert.equal(path.steps[0].name,"地中之盐南侧锚点");
    assert.match(path.steps[0].tip,/璃月.*碧水原/);
    assert.equal(path.steps[1].name,"盐封入口");
    assert.equal(path.steps[2].x,plan.all.points[i].x);
    assert.equal(path.steps[2].y,plan.all.points[i].y);
    assert.match(path.steps[2].tip,id===11569 ? /台阶/ : id===11511 ? /背面/ : /草丛/);
    assert.ok(path.steps.every(p=>p.t==null));
    assert.match(path.note,/盐花/);
    g.confirmComplete();
    g.returnStep(-1);
    assert.equal(g.returning.index,0);
    for(let n=0;n<3;n++) g.confirmComplete();
    assert.equal(g.returning,undefined);
    assert.equal(g.taskDestination,undefined);
    assert.equal(g.checkpoint.via,null);
    assert.equal(g.route.id,plan.id);
    assert.equal(g.progress.index,i);
    assert.equal(JSON.stringify(g.settings.ledger),before);
    g.confirmComplete();
    assert.ok(g.settings.ledger.confirmed.includes(id));
    g.close();
  }
});

test("a pinned cave step survives a map change, history eviction, a cold closed start and explicit return",async()=>{
  const ly=liyuePlan(), en=inazumaMaps()[1].plan;
  const plans=[ly,en],n=75;
  const h=harness({...oldWalk(ly,n),buttons:true},plans);
  const g=h.guide;
  await g.start();
  g.shiftAction(1);
  g.begin();
  await flush();
  assert.equal(g.checkpoint.via.name,"盐封入口");
  const t=h.trackers.at(-1);
  for(let i=0;i<4;i++) {
    h.clock(100100+i*400);
    await t.output({fix:{x:-570.125,y:961.25,score:.91,span:119,margin:.19},heading:20,status:"ok"});
  }
  g.rememberTask();
  await flush();
  const pinned=structuredClone(h.saved.at(-1).taskReturn);
  assert.equal(pinned.id,11569);
  assert.equal(pinned.via,1);
  assert.equal(pinned.x,-570.125);
  assert.equal(g.tracking,false);
  assert.ok(t.closed && !g.active && h.frames.at(-1)==="hidden");
  assert.equal(g.progress.visited.length,0);
  g.move(n+1);
  g.rememberTask();
  assert.equal(g.taskDestination.mark.id,pinned.id);
  g.configure({route:en.id});
  for(let i=0;i<12;i++)g.move(i);
  assert.ok(g.bookmarks.every(b=>b.mark.id!==pinned.id));
  g.turnOff();
  await flush();
  const saved=structuredClone(h.saved.at(-1));
  assert.deepEqual(saved.taskReturn,pinned);
  g.close();
  const cold=harness(saved,only=>only===en.id ? [en] : plans,()=>plans);
  const r=cold.guide;
  await r.start();
  assert.equal(r.settings.off,true);
  assert.ok(!r.tracking);
  r.wake();
  assert.equal(r.taskDestination.route.id,ly.id);
  r.showReturn(true);
  assert.equal(r.progress.index,n);
  assert.equal(r.checkpoint.index,1);
  assert.equal(r.checkpoint.last.x,pinned.x);
  assert.equal(r.returning.steps[r.returning.end].name,"盐封入口");
  assert.ok(r.returning.steps.every(s=>s.x!==pinned.x));
  assert.equal(r.tracking,false);
  assert.equal(r.settings.ledger.cursor[en.id],saved.ledger.cursor[en.id]);
  r.confirmComplete();
  r.finishReturn();
  assert.equal(r.checkpoint.index,1);
  assert.equal(r.taskDestination.mark.id,pinned.id);
  r.showReturn(true);
  r.returnStep(1);
  r.returnStep(1);
  assert.equal(r.checkpoint.index,1);
  r.confirmComplete();
  assert.ok(r.taskDestination);
  r.confirmComplete();
  assert.equal(r.taskDestination,undefined);
  assert.equal(r.settings.taskReturn,undefined);
  assert.equal(r.progress.collected.length,n+1);
  r.close();
});

test("return-mode tracker and grips never visit or collect, even with automatic arrivals enabled",async()=>{
  const ly=liyuePlan(),h=harness({...oldWalk(ly,75),buttons:true,auto:true,dwell:1,careful:false},[ly]);
  const g=h.guide;
  await g.start();
  g.shiftAction(1);g.shiftAction(1);
  g.rememberTask();
  g.showReturn(true);
  g.begin();
  await flush();
  const t=h.trackers.at(-1);
  const press=key=>{h.button(key,true);h.button(key,false);};
  assert.equal(t.focused.name,"地中之盐南侧锚点");
  press(45);assert.equal(t.focused.name,"盐封入口");
  press(44);assert.equal(g.returning.index,0);
  press(33);assert.equal(g.progress.visited.length,0);
  press(45);press(45);
  assert.equal(g.returning.index,2);
  const pt=ly.all.points[75];
  for(let i=0;i<16;i++) {
    h.clock(100000+i*400);
    await t.output({fix:{x:pt.x,y:pt.y,score:.95,margin:.2,span:119},heading:0,status:"ok"});
  }
  press(33);
  assert.equal(g.returning.index,2);
  assert.ok(!g.progress.countdown);
  press(45);
  assert.equal(g.returning,undefined);
  assert.equal(g.progress.index,75);
  assert.equal(g.progress.collected.length,75);
  assert.equal(g.progress.visited.length,0);
  assert.equal(t.focused.id,pt.id);
  press(45);
  assert.ok(g.progress.collected.includes(pt.id));
  assert.equal(g.settings.taskReturn,undefined);
  g.close();
});

test("an intermediate reward has its own return label and may not be confirmed by finishing the return",async()=>{
  const plan=liyuePlan(),i=plan.all.points.findIndex(p=>p.chapter?.part===50 && p.script.via?.some(v=>v.name==="箱 605"));
  assert.ok(i>=0);
  const h=harness(oldWalk(plan,i),[plan]),g=h.guide;
  await g.start();
  for(let j=0;j<4;j++)g.shiftAction(1);
  assert.equal(g.checkpoint.via.name,"箱 605");
  g.rememberTask();
  assert.match(g.taskDestination.title,/箱 605$/);
  g.showReturn(true);
  assert.equal(g.returning.label,"箱 605");
  assert.ok(!g.returning.steps.some(s=>s.name==="箱 604"));
  for(let j=g.returning.end;j>=0;j--)g.returnStep(1);
  assert.equal(g.checkpoint.via.name,"箱 605");
  assert.equal(g.progress.collected.length,i);
  g.forgetTask();
  assert.equal(g.taskDestination,undefined);
  assert.equal(g.progress.index,i);
  g.close();
});

test("replaying a pending target retains its reason, smart copy pins cannot alter the original",async()=>{
  const pl=liyuePlan(),h=harness(oldWalk(pl,75),[pl]),g=h.guide;
  await g.start();
  g.rememberTask();
  g.move("visit");
  const before=JSON.stringify(g.settings.ledger.reasons);
  g.showReturn(true);
  assert.ok(g.checkpoint.rewardOnly);
  assert.equal(g.returning.end,2);
  for(let i=0;i<3;i++)g.confirmComplete();
  assert.equal(JSON.stringify(g.settings.ledger.reasons),before);
  assert.deepEqual([...g.progress.visited],[11569]);
  await flush();
  const n=h.saved.length;
  assert.equal(await g.switchSave("continue"),true);
  g.forgetTask();
  g.rememberTask();
  const other=g.taskDestination.mark.id;
  assert.notEqual(other,11569);
  assert.equal(await g.switchSave(),true);
  assert.equal(g.taskDestination.mark.id,11569);
  assert.equal(h.saved.length,n);
  assert.equal(await g.switchSave(),true);
  assert.equal(g.taskDestination.mark.id,other);
  g.move("reset");
  assert.equal(g.settings.taskReturn,undefined);
  g.close();
});

test("invalid task records cannot force a route switch or prevent setting a new pin",async()=>{
  const plan=liyuePlan();
  for (const p of [null,1,{}, {id:11569,route:plan.id,via:-1,at:12},
    {id:11569,route:"no such route",via:0,at:1234},
    {id:31415926,route:plan.id,via:0,at:1234}]) {
    const h=harness({...oldWalk(plan,75),taskReturn:p},[plan]);
    const g=h.guide;
    await g.start();
    g.showReturn(true);
    assert.ok(!g.taskDestination && !g.returning);
    assert.equal(g.progress.index,75);
    g.rememberTask();
    assert.equal(g.taskDestination.mark.id,11569);
    g.close();
  }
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
