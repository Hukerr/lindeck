import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as planner from "../src/planner.ts";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";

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
  const mods={"./planner":planner,"./routes":routes,"./vision":vision,
    "@decky/api":{callable:name=>async (...args)=>{requests.push([name,...args]); return [];}}};
  vm.runInNewContext(js,{document,exports,require:key=>mods[key]});
  return {hud:exports,labels,requests};
}
const step={index:0,from:-1,visited:[],collected:[]};

test("all overview walks render a bounded north-up first leg, even offline",async()=>{
  const {hud,labels,requests}=renderer();
  for (const {all} of plans) {
    assert.equal(hud.paint(all,step,[]),"png");
    await hud.mapImages(all,0,-1);
    const [method,x,y,span]=requests.at(-1);
    assert.equal(method,"map_tiles");
    assert.ok(Number.isFinite(x+y) && span<=1024 && span>=40);
  }
  assert.equal(labels.filter(([s])=>s==="N").length,24);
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
