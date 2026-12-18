import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as planner from "../src/planner.ts";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import { guidedPlan, nextReward } from "../src/courses.ts";

const plans=planner.buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
const source=readFileSync(new URL("../src/hud.ts",import.meta.url),"utf8");
const js=ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;

function renderer() {
  const labels=[], requests=[];
  const context = new Proxy({
    fillText(text,x,y,maxWidth){ assert.ok(maxWidth>0); labels.push([text,x,y]); },
    measureText(text){return {width:[...text].length*13};},
    roundRect(x,y,w,h){assert.ok(w>=0 && h>=0);},
    arc(x,y,r){ assert.ok(Number.isFinite(x+y+r) && r>0); },
  }, {get(obj,key){ return obj[key] ?? (()=>{}); }});
  const document={createElement(){return {getContext:()=>context,toDataURL:()=>"png"};}};
  const exports={};
  const mods={"./courses":{nextReward},"./planner":planner,"./routes":routes,"./vision":vision,
    "@decky/api":{callable:name=>async (...args)=>{
      requests.push([name,...args]); return name==="set_map_online" ? args[0] : [];
    }}};
  vm.runInNewContext(js,{document,exports,require:key=>mods[key]});
  return {hud:exports,labels,requests};
}
const step={index:0,from:-1,visited:[],collected:[]};

test("guided HUD follows the active step and only projects saved fixes locally",async()=>{
  const {hud,labels,requests}=renderer();
  const data=JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"));
  const route=guidedPlan(plans,"蒙德",data).all;
  const chart={x:1280,y:640,span:1024,canvas:{}};
  const frame={chart,fix:{x:1339,y:783,span:119},heading:0,status:"ok"};
  const via=route.points[8].script.via;
  const cues={recent:-1,stage:{index:1,total:2,via:via[1]}};
  hud.paint(route,{...step,index:8},[],frame,cues);
  assert.ok(labels.some(([text])=>text.includes("传送门")));
  assert.ok(!labels.some(([text])=>/直行|右转|左转/.test(text)));
  labels.length=0;
  const last={x:1234.567,y:891.234};
  hud.paint(route,{...step,index:8},[],frame,{...cues,stage:{...cues.stage,index:0,via:via[0],last,frozen:true}});
  assert.ok(labels.some(([text])=>text.includes("回断点")));
  assert.equal(requests.length,0);
  await hud.mapImages(route,8,7,true,0);
  const leg=planner.plannedLeg(route,8,7,0);
  assert.deepEqual(requests,[["map_tiles",leg.x,leg.y,leg.span,false,true]]);
});

test("a multi-reward quest shows the right chest and manual cue before recording its map point",()=>{
  const {hud,labels}=renderer();
  const data=JSON.parse(readFileSync(new URL("../src/treasure.json",import.meta.url),"utf8"));
  const route=guidedPlan(plans,"璃月",[data.find(r=>r.page===50)]).all;
  const script=route.points[0].script;
  const frames=[[0,"箱 604",117],[1,"箱 604",117],[2,"箱 604",117],
    [3,"箱 605",203],[4,"箱 605",203],[5,"箱 606",401],[7,"箱 606",401]];
  for (const [index,number,t] of frames) {
    labels.length=0;
    const via=script.via[index];
    assert.equal(nextReward(script,index).t,t);
    hud.paint(route,step,[],undefined,{recent:-1,stage:{index,total:script.via.length,via}});
    assert.ok(labels.some(([s,,y])=>y===19 && s.endsWith(number)));
    assert.equal(labels.some(([s])=>s==="手动确认"),index===2 || index===4 || index===7);
    assert.equal(labels.filter(([,x,y])=>x===127 && y>=77).map(([s])=>s).join(""),via?.tip ?? script.tip);
  }
});

test("all overview walks render a bounded north-up first leg, even offline",async()=>{
  const {hud,labels,requests}=renderer();
  for (const {all} of plans) {
    assert.equal(hud.paint(all,step,[]),"png");
    await hud.mapImages(all,0,-1);
    const [method,x,y,span]=requests.at(-1);
    assert.equal(method,"map_tiles");
    assert.ok(Number.isFinite(x+y) && span<=1024 && span>=40);
  }
  assert.equal(labels.filter(([s])=>s==="N").length,32);
  assert.ok(labels.some(([s])=>s.includes("骑士团")));
});

test("direction disappears with a lost fix and a long route stays local on screen",()=>{
  const {hud,labels,requests}=renderer();
  const route=plans[0].all;
  const p=route.points[0];
  const frame={chart:{x:0,y:0,span:1024,canvas:{}},fix:{x:p.x-500,y:p.y,span:119},heading:0,status:"定位中"};
  hud.paint(route,step,[],frame);
  assert.ok(labels.some(([s])=>s==="右转 90°"));
  labels.length=0;
  hud.paint(route,step,[],{...frame,fix:null,heading:null});
  assert.ok(!labels.some(([s])=>s.includes("右转")));
  assert.ok(labels.some(([s])=>s==="定位中"));
  assert.equal(requests.length,0);
});

test("offline HUD, overview and search all explicitly request local maps after a mode change",async()=>{
  const {hud,requests}=renderer();
  const area={x:0,y:0,span:512};
  const stale=hud.mapImages(plans[0].all,0,-1,true);
  await hud.setMapOnline(false);
  assert.equal((await stale).length,0);
  await hud.mapImages(plans[0].all,0,-1,false);
  await assert.rejects(hud.overviewImage(area,false));
  await assert.rejects(hud.chartForArea(area,false,false));
  assert.deepEqual(requests.map(r=>r[0]),["set_map_online","map_tiles","overview_tiles","map_tiles"]);
  assert.ok(requests.every(r=>r.at(-1)===false));
  await hud.setMapOnline(true);
  await hud.mapImages(plans[0].all,0,-1,true);
  assert.equal(requests.at(-1).at(-1),true);
});

test("countdown previews the actual upcoming stop, then explains both back keys",()=>{
  const {hud,labels}=renderer();
  const route=plans[0].all;
  const frame={chart:{x:0,y:0,span:512,canvas:{}},fix:{...route.points[0],span:119},heading:25,status:"已定位"};
  hud.paint(route,{...step,countdown:3,ahead:[3]},[],frame);
  assert.ok(labels.some(([t])=>t==="下一站 · "+route.points[3].name));
  labels.length=0;
  hud.paint(route,{...step,index:3,visited:[route.points[0].id]},[],frame,{recent:0,buttons:true,nearby:true});
  assert.ok(labels.some(([t])=>t.includes("左背键撤回") && t.includes("右背键补记")));
});

test("a missing chart cannot present the start dot or a stale bearing as live guidance",()=>{
  const {hud,labels}=renderer();
  hud.paint(plans[0].all,step,[],undefined,{cameraStatus:"地图连续加载失败，请重试",recent:-1});
  assert.ok(labels.some(([t])=>t==="定位暂停"));
  assert.ok(!labels.some(([t])=>/^往|右转|左转|从锚点出发/.test(t)));
});

test("the approach to Musk Reef prompts the portal instead of a cross-sea heading",()=>{
  const {hud,labels}=renderer();
  const route=plans.find(p=>p.label==="蒙德一条龙").all;
  const index=route.points.findIndex(p=>p.chapter.name==="马斯克礁");
  const frame={chart:{x:1280,y:640,span:1024,canvas:{}},fix:{x:1312,y:753,span:357},heading:0,status:"ok"};
  hud.paint(route,{...step,index,from:index-1},[],frame);
  assert.ok(labels.some(([t])=>t.includes("传送门")));
  assert.ok(!labels.some(([t])=>/直行|右转|左转/.test(t)));
});
