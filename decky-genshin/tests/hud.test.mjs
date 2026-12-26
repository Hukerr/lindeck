import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as planner from "../src/planner.ts";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import * as compass from "../src/compass.ts";
import {Layers} from "../src/layers.ts";
import {partTrips,utilityTrips,sumeruSteps} from "../src/sumeruTrips.ts";
import {cityRiddle,fromSurface,libraryPath,returnPath,returnStage,sumeruPath} from "../src/returnPath.ts";
import { maps as inazumaMaps } from "./inazuma.mjs";
import { books, departureHint } from "../src/inazumaProgress.ts";
import { both as fontaine } from "./fontaine.mjs";
import { Checkpoints } from "../src/checkpoints.ts";
import { mond } from "./mond.mjs";
import { campSteps, quartzSteps, mondDeparture } from "../src/mondProgress.ts";
import { northern } from "./north.mjs";
import { both as natlan } from "./natlan.mjs";
import { natlanLaunch } from "../src/natlanLinks.ts";
import { natlanDeparture } from "../src/natlanProgress.ts";
import { abilityAt,abilityPath } from "../src/fontaineAbilities.ts";
import { fontaineDeparture } from "../src/fontaineProgress.ts";
import { campPath, sidePath } from "../src/returnPath.ts";
import { sumeru } from "./sumeru.mjs";
import { sumeruDeparture } from "../src/sumeruProgress.ts";
import { guidedPlan, nextReward } from "../src/courses.ts";

const plans=planner.buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
const source=readFileSync(new URL("../src/hud.ts",import.meta.url),"utf8");
const js=ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;

function renderer(tiles=()=>[],permission=value=>value) {
  const labels=[], requests=[], draws=[], rotations=[];
  const context = new Proxy({
    fillText(text,x,y,maxWidth){ assert.ok(maxWidth>0); labels.push([text,x,y]); },
    measureText(text){return {width:[...text].length*13};},
    createRadialGradient(){ return {addColorStop(){}}; },
    drawImage(...args){draws.push(args);},
    rotate(radians){rotations.push(radians);},
    roundRect(x,y,w,h){assert.ok(w>=0 && h>=0);},
    arc(x,y,r){ assert.ok(Number.isFinite(x+y+r) && r>0); },
  }, {get(obj,key){ return obj[key] ?? (()=>{}); }});
  const document={createElement(){return {getContext:()=>context,toDataURL:()=>"png"};}};
  const exports={};
  const mods={"./compass":compass,"./courses":{nextReward},"./planner":planner,"./routes":routes,"./vision":vision,
    "@decky/api":{callable:name=>async (...args)=>{
      requests.push([name,...args]); return name==="set_map_online" ? permission(args[0]) : tiles(...args);
    }}};
  class Image { async decode(){ if(this.src.endsWith(",broken"))throw Error("bad webp"); } }
  vm.runInNewContext(js,{document,exports,Image,require:key=>mods[key]});
  return {hud:exports,labels,requests,draws,rotations,document};
}
const step={index:0,from:-1,visited:[],collected:[]};

test("map transfer replaces the compass, distinguishes correction and never draws a bearing across maps",()=>{
  const {hud,draws,labels,document}=renderer();
  const route=plans[0].all;
  const crossingMap={label:"渊下宫",hint:"跟任务走，到蛇肠之路再确认。"};
  const prev=globalThis.document;
  try {
    globalThis.document=document;
    const layers=new Layers();
    for(const recent of [-1,0]){
      labels.length=0;
      const frame={fix:{x:0,y:0,span:250,score:1,margin:1},heading:40,status:"已定位"};
      const scene=hud.compose(layers,route,step,[],frame,{recent,crossingMap});
      assert.equal(scene.put.length,1);
      const text=labels.map(([t])=>t).join("");
      assert.match(text,/切图 · 渊下宫/);
      assert.match(text,recent<0 ? /到达后确认/ : /确认键补记已收/);
      assert.ok(text.includes(crossingMap.hint));
      assert.ok(!text.includes("°") && !text.includes("格"));
      assert.equal(draws.length,0);
    }
  } finally {globalThis.document=prev;}
});

test("a turn rotates the ground, north and destination together while the player stays facing up",()=>{
  const fix={x:577,y:-233,span:357};
  const north={x:577,y:-303};
  for(let h=0;h<360;h+=5){
    const area={...fix,span:208};
    const v=compass.compassView(area,north,fix,h);
    assert.equal(v.facing,true);
    const angle=h*Math.PI/180;
    assert.ok(Math.abs(v.north.x-(120-98*Math.sin(angle)))<1e-6);
    assert.ok(Math.abs(v.north.y-(115-98*Math.cos(angle)))<1e-6);
    const ahead=v.project({x:fix.x+50*Math.sin(angle),y:fix.y-50*Math.cos(angle)});
    assert.ok(Math.abs(ahead.x-v.pivot.x)<1e-6 && ahead.y<v.pivot.y);
    const far=compass.compassView(area,{x:fix.x+1500,y:fix.y},fix,h);
    assert.ok(far.offscreen);
    assert.ok(Math.abs(Math.hypot(far.end.x-120,far.end.y-115)-75)<1e-6);
    const east=far.project({x:fix.x+1500,y:fix.y});
    const determinant=(east.x-far.pivot.x)*(far.end.y-far.pivot.y)-
      (east.y-far.pivot.y)*(far.end.x-far.pivot.x);
    assert.ok(Math.abs(determinant)<1e-5);
  }
  for(const h of [null,NaN,Infinity]){
    const v=compass.compassView(fix,north,fix,h);
    assert.equal(v.facing,false);
    assert.equal(v.angle,0);
    assert.equal(v.north.x,v.pivot.x);
  }
});

test("turning on the spot never pumps zoom or turns a visible goal into an edge arrow",()=>{
  for(const span of [119,300,357]) for(const length of [0,34,48,57,70,77,82,113,125,149,500]) {
    const fix={x:577,y:-233,span};
    const area={...fix,span:208};
    const goal={x:fix.x+.6*length,y:fix.y-.8*length};
    for(const chart of [undefined,{x:fix.x+423,y:fix.y,span:1024}]) {
      const start=compass.compassView(area,goal,fix,0,chart);
      for (let heading=1;heading<360;heading++) {
        const v=compass.compassView(area,goal,fix,heading,chart);
        assert.equal(v.scale,start.scale);
        assert.equal(v.offscreen,start.offscreen);
        assert.equal(v.pivot.y,start.pivot.y);
        assert.ok(Math.hypot(v.end.x-120,v.end.y-115)<=75.01);
        if(!v.offscreen) assert.deepEqual(v.end,v.project(goal));
      }
    }
  }
});

test("a link on the 75px projection radius uses one strip through a complete rotation",()=>{
  const target={x:608.5,y:-303.5};
  for(const d of [70,90,220]){
    const fix={x:target.x-d*.68,y:target.y+d,span:300};
    const keys=new Set();
    const layers={stamp:key=>{if(key.startsWith("link")) keys.add(key);}};
    for(let heading=0;heading<360;++heading){
      compass.paintCompass(null,{area:fix,fix,heading,start:fix,target,tiles:[],anchors:[],
        label:"185",link:true,done:false},layers);
    }
    assert.equal(keys.size,1,Array.from(keys).join(" / "));
  }
});

test("Starfell Lake keeps its terrain while the arrow is lost, then rotates again on recovery",()=>{
  const {hud,labels,draws,rotations,requests}=renderer();
  const data=JSON.parse(readFileSync(new URL("../src/starfell.json",import.meta.url),"utf8"));
  const route=guidedPlan(plans,"蒙德",[data.find(r=>r.page===17)]).all;
  const index=route.points.findIndex(p=>p.id===881);
  const pin=route.points[index];
  const tile={x:578,y:-255,span:448,image:{}};
  const fix={x:577,y:-233,span:357};
  const heading=vision.bearing(fix,pin);
  const chart={x:640,y:0,span:1024,canvas:{}};
  const cues={recent:-1,stage:{index:pin.script.via.length,total:pin.script.via.length}};
  for(const [pos,angle,tip,marker] of [[fix,heading,"直行",false],
    [fix,heading+90,"左转 90°",false],[fix,null,"往东北",false],
    [null,heading,"未见角色箭头",true],[fix,heading-90,"右转 90°",false]]){
    draws.length=rotations.length=labels.length=0;
    hud.paint(route,{...step,index,from:index-1},[tile],{chart,fix:pos,heading:angle,status:"未见角色箭头"},cues);
    assert.equal(draws.at(-1)[0],tile.image);
    assert.equal(rotations[0],pos && angle!==null ? -angle*Math.PI/180 : 0);
    assert.ok(labels.some(([s])=>s===tip),tip);
    assert.equal(labels.some(([s])=>s==="起"),marker);
    assert.equal(labels.some(([s])=>s==="185"),true);
  }
  assert.equal(requests.length,0);
});

test("the quick access canvas resets each frame and never serializes the live map",()=>{
  const {hud,document,rotations}=renderer();
  const c=document.createElement("canvas");
  const ctx=c.getContext("2d");
  let clears=0,depth=0;
  ctx.save=()=>depth++;
  ctx.restore=()=>depth--;
  ctx.clearRect=()=>clears++;
  c.toDataURL=()=>assert.fail("unexpected encode");
  const route=plans[0].all, p=route.points[1];
  const fix={x:p.x-70,y:p.y,span:300};
  const terrain=[{...fix,span:448,image:{}}];
  for(const heading of [90,0,180,null,75]) {
    hud.paintPanel(c,route,{...step,index:1,from:0},terrain,{fix:heading==null ? null : fix,heading,status:""});
    assert.equal(depth,0);
  }
  assert.equal(clears,5);
  assert.ok(rotations.includes(-Math.PI/2) && rotations.includes(-Math.PI));
});

test("live layers reuse terrain and glyphs across a full turn, replace it on a chart change, and bound the LRU",()=>{
  const {hud,document}=renderer();
  const original=globalThis.document;
  globalThis.document=document;
  try {
    const layers=new Layers();
    const route=plans[0].all, p=route.points[1];
    const fix={x:p.x-70,y:p.y,span:300};
    const guide={...step,index:1,from:0};
    const tiles=[{x:p.x,y:p.y,span:448,image:{}}];
    const chart={...fix,span:1024,canvas:{}};
    const render=(heading,ref=chart)=>hud.compose(layers,route,guide,tiles,{fix,heading,chart:ref,status:"ok"},{recent:-1});
    const map=frame=>frame.put?.some(([id])=>id===0);
    const first=render(0);
    assert.ok(map(first));
    assert.equal(render(0).put,undefined);
    const still=render(24);
    for(const sign of [1,-1]){
      const tiny={...fix,x:fix.x+sign*1e-8};
      const scene=hud.compose(layers,route,guide,tiles,{fix:tiny,heading:24,chart,status:"ok"},{recent:-1});
      assert.equal(scene.draw,still.draw,"subpixel noise moved a stationary map");
      assert.equal(scene.put,undefined);
    }
    const positions=new Set();
    for(let heading=0;heading<360;heading+=2) {
      const scene=render(heading);
      const bytes=Buffer.from(scene.draw,"base64");
      assert.equal(bytes[0],128);
      assert.equal(bytes.readUInt16BE(7),Buffer.from(first.draw,"base64").readUInt16BE(7));
      assert.equal(bytes.readInt16BE(5),Math.round(-heading*Math.PI/180*1000) || 0);
      assert.ok(bytes.length<=282);
      positions.add(scene.draw);
    }
    assert.equal(positions.size,180);
    assert.ok(map(render(358,{...chart,canvas:{}})));
    for(let i=0;i<400;i++){
      layers.begin();
      layers.stamp("item"+i,{x:50,y:50},16,16,()=>{});
      assert.ok(layers.finish().put[0][0]<128);
    }
    assert.ok(layers.slots.size<=127);
  } finally {
    if(original)globalThis.document=original;
    else delete globalThis.document;
  }
});

test("a distant portal follows the player, keeps the exit on the rim and only previews on loss",()=>{
  const {hud,labels,rotations,draws,requests}=renderer();
  const route=guidedPlan(plans,"蒙德",JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"))).all;
  const target=route.points[8].script.via[1];
  const tile={x:target.x,y:target.y,span:448,image:{}};
  const fix={x:target.x-1500,y:target.y,span:357};
  const chart={...fix,span:1024,canvas:{}};
  const progress={...step,index:8,from:7};
  // A saved spot at the portal entrance must never replace the exit marker.
  const cues={recent:-1,stage:{index:1,total:2,via:target,frozen:true,last:fix}};
  for (const heading of [90,null,270]) {
    labels.length=draws.length=rotations.length=0;
    hud.paint(route,progress,[tile],{chart,fix,heading,status:"已定位"},cues);
    assert.equal(rotations[0],heading===null ? 0 : -heading*Math.PI/180);
    assert.deepEqual(draws.map(d=>d[0]),[chart.canvas]);
    assert.ok(labels.some(([s])=>s==="门"));
    assert.ok(labels.some(([s])=>s.includes("1500 格")));
    assert.ok(labels.some(([s])=>s.includes("传送门")));
    assert.ok(!labels.some(([s])=>/断点|已到达附近|目的地|^起$|转|直行/.test(s)));
  }
  labels.length=draws.length=rotations.length=0;
  hud.paint(route,progress,[tile],{chart,fix:null,heading:70,status:"未见角色箭头"},cues);
  assert.equal(rotations[0],0);
  assert.deepEqual(draws.map(d=>d[0]),[tile.image]);
  assert.ok(labels.some(([s])=>s==="目的地 · 北向上"));
  assert.ok(labels.some(([s])=>s==="未见角色箭头"));
  assert.equal(requests.length,0);
});

test("Cape chest 3 moves the actual terrain on walks and turns before a distant warp",()=>{
  const {hud,document,requests}=renderer();
  const route=guidedPlan(plans,"蒙德",JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"))).all;
  const target=route.points[0].script.via[0];
  const cues={recent:-1,stage:{index:0,total:1,via:target}};
  const chart={x:1280,y:640,span:1024,canvas:{}};
  const tiles=[{x:target.x,y:target.y,span:448,image:{}}];
  const original=globalThis.document;
  globalThis.document=document;
  try {
    const layers=new Layers();
    const render=(x,h)=>{
      const frame={fix:{x,y:399,span:300},heading:h,status:"已定位",chart};
      const scene=hud.compose(layers,route,step,tiles,frame,cues);
      const bytes=Buffer.from(scene.draw,"base64");
      assert.equal(bytes[0],128,"terrain must be drawn");
      return {x:bytes.readInt16BE(1),y:bytes.readInt16BE(3),rotation:bytes.readInt16BE(5)};
    };
    const a=render(1216,0), b=render(1232,0);
    assert.ok(b.x<a.x && b.y===a.y,"eastward movement must shift the ground west");
    const angles=new Set();
    for(let h=0;h<360;h+=6) angles.add(render(1232,h).rotation);
    assert.equal(angles.size,60);
    assert.equal(requests.length,0);
  } finally {
    if(original)globalThis.document=original;
    else delete globalThis.document;
  }
});

test("manual HUD shows how to start tracking, and does not label a live or lost fix as manual",()=>{
  const {hud,labels}=renderer();
  const route=plans[0].all, cues={recent:-1,manualPreview:true};
  hud.paint(route,step,[],undefined,cues);
  assert.ok(labels.some(([s])=>s.includes("定位未开")));
  assert.ok(labels.some(([s])=>s.includes("开始跟跑")));
  for(const fix of [null,{x:0,y:0,span:119}]) {
    labels.length=0;
    hud.paint(route,step,[],{fix,heading:null,status:"等待新画面"},cues);
    assert.ok(!labels.some(([s])=>s.includes("定位未开")));
  }
});

test("Cape Oath chest 3 falls back to a different zoom at the same waypoint",async()=>{
  const data=JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"));
  const route=guidedPlan(plans,"蒙德",data).all;
  assert.equal(route.points[0].id,393);
  const {hud,requests,draws,labels}=renderer((_x,_y,span,detail)=>{
    if(span===512 && !detail)return [{x:-106/512,y:-144/512,side:1,webp:"ok"}];
    return detail ? [] : [{x:0,y:0,side:1,webp:"broken"}];
  });
  const tiles=await hud.mapImages(route,0,-1,true,0);
  assert.deepEqual(requests,[
    ["map_tiles",1247,885,448,true,true],
    ["map_tiles",1247,885,240,false,true],
    ["map_tiles",1247,885,512,false,true],
  ]);
  assert.equal(tiles.length,1);
  assert.equal(tiles[0].span,512);
  assert.equal(tiles[0].x,1141);
  assert.equal(tiles[0].y,741);
  hud.paint(route,step,tiles,undefined,{recent:-1,stage:{index:0,total:1,via:route.points[0].script.via[0]}});
  assert.ok(draws.length);
  assert.ok(labels.some(([s])=>s==="宝箱 3"));
  assert.ok(labels.some(([s])=>s==="请手动传送"));
  assert.ok(!labels.some(([s])=>/加载失败|暂缺/.test(s)));
  await assert.rejects(hud.chartForArea({x:1247,y:885,span:512}));
});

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
  assert.deepEqual(requests,[["map_tiles",leg.x,leg.y,Math.max(448,leg.span),true,true],
    ["map_tiles",leg.x,leg.y,208,false,true],["map_tiles",leg.x,leg.y,512,false,true]]);
});

test("return HUD previews the official waypoint, entrance and underground chest without chasing a remote fix",async()=>{
  const {hud,labels,requests}=renderer();
  const data=JSON.parse(readFileSync(new URL("../src/treasure.json",import.meta.url),"utf8"));
  const plan=guidedPlan(plans,"璃月",[data.find(r=>r.page===6)]);
  const path=returnPath(plan.all,1,0,plan);
  const fix={x:1221.1234,y:1931.5678,span:119},frame={fix,heading:25,status:"ok"};
  for(const [index,detail] of ["地中之盐南侧锚点","盐封入口","箱 77"].entries()){
    path.index=index;
    const cues={returning:path,stage:returnStage(path),recent:-1};
    labels.length=0;
    hud.paint(path.view,path.progress,[],index===0 ? frame : undefined,cues);
    assert.ok(labels.some(([s])=>s==="返程 "+(index+1)+"/3"));
    assert.ok(labels.some(([s])=>s.includes(detail)));
    assert.ok(!labels.some(([s])=>/已收集|待核|手动确认|直行|左转|右转/.test(s)));
    if (!index) assert.ok(labels.some(([s])=>s==="请手动传送"));
    const hint=labels.filter(([,x,y])=>x===11 && y>=293).map(([s])=>s).join("");
    assert.ok(hint.includes(["碧水原","解封","大柱"][index]),hint);
    await hud.mapImages(path.view,0,-1,true,index);
  }
  assert.ok(requests.length && requests.every(([kind,x,y])=>kind==="map_tiles" && x<0 && y<1200));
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
    assert.ok(labels.some(([s,,y])=>y===255 && s===number.replace("箱 ","宝箱 ")));
    assert.equal(labels.some(([s])=>s==="手动确认"),index===2 || index===4 || index===7);
    assert.equal(labels.filter(([,x,y])=>x===11 && y>=293).map(([s])=>s).join(""),via?.tip ?? script.tip);
  }
});

test("turn, distance and manual action stay readable together with a three-line instruction",()=>{
  const {hud,labels}=renderer();
  const data=JSON.parse(readFileSync(new URL("../src/liyue.json",import.meta.url),"utf8"));
  // Use the moving censer, independent of the length of nearby challenge hints.
  const route=guidedPlan(plans,"璃月",[data.find(r=>r.stops.some(s=>s.id===65208))]).all;
  const index=route.points.findIndex(p=>p.id===65208);
  assert.equal(route.points[index].script.tip.length,46);
  const pin=route.points[index], end=pin.script.finish ?? pin;
  const fix={x:end.x-50,y:end.y,span:300};
  const frame={chart:{...fix,span:1024,canvas:{}},fix,heading:0,status:"已定位"};
  const total=pin.script.via?.length ?? 0;
  hud.paint(route,{...step,index,from:index-1},[],frame,{recent:-1,stage:{total,index:total},auto:false});
  assert.ok(labels.some(([s,x])=>s==="右转 90°" && x<120));
  assert.ok(labels.some(([s,x])=>s==="约 50 格" && x<120));
  assert.ok(labels.some(([s,x])=>s==="手动确认" && x>120));
  const lines=labels.filter(([,x,y])=>x===11 && y>=292);
  assert.equal(lines.length,3);
  assert.equal(lines.map(([s])=>s).join(""),pin.script.tip);
  assert.ok(lines.every(([s,,y])=>y<=335 && !/^[，。！？、」）]/.test(s)));
});

test("Inazuma entry actions, seal phases and rewards fit in the overlay and require separate confirmation",()=>{
  const {hud,labels}=renderer();
  const [surface,depths]=inazumaMaps();
  let targets=0;
  for (const route of [surface.main,surface.route("crates"),depths.main,depths.route("seals")]) {
    for (const [index,pin] of route.points.entries()) {
      const steps=pin.script.via;
      for (let i=0;i<=steps.length;i++) {
        const via=steps[i];
        labels.length=0;
        hud.paint(route,{...step,index,from:index-1},[],undefined,{
          recent:-1,auto:true,stage:{total:steps.length,index:i,via},
        });
        const lines=labels.filter(([,x,y])=>x===11 && y>=292);
        assert.equal(lines.map(([s])=>s).join(""),via?.tip ?? pin.tip,String(pin.id));
        assert.ok(lines.length<=3 && lines.every(([,,y])=>y<=335));
        if (!via || via.manual) assert.ok(labels.some(([s])=>s==="手动确认"),String(pin.id));
        if (!via) targets++;
      }
    }
  }
  assert.equal(targets,1534);
});

test("departure reminders fit alongside the waypoint, and never replace the actual puzzle",()=>{
  const {hud,labels}=renderer();
  const [islands,depths]=inazumaMaps();
  let count=0;
  for (const route of [islands.main,depths.main]) for (const [index,pin] of route.points.entries()) {
    const steps=pin.script.via, departure=departureHint(pin,[]);
    if (!departure || steps[0]?.mode!=="teleport") continue;
    count++;
    for (const i of [0,steps.length]) {
      labels.length=0;
      hud.paint(route,{...step,index},[],undefined,{
        recent:-1,departure,auto:true,stage:{total:steps.length,index:i,via:steps[i]},
      });
      const lines=labels.filter(([,x,y])=>x===11 && y>=292).map(([s])=>s);
      assert.equal(lines.join(""),i ? pin.tip : departure,String(pin.id));
      assert.ok(lines.length<=3);
    }
  }
  assert.equal(count,49);
});

test("all four first visits, the librarian and the five book detours fit the three-line card",()=>{
  const {hud,labels}=renderer(), [islands,deep]=inazumaMaps();
  const paths=[];
  for(const {plan,main} of [islands,deep]) for (const [id,walk] of plan.entrances) {
    const i=main.points.findIndex(p=>p.anchor.id===id);
    paths.push(fromSurface(returnPath(main,i,0,plan),walk));
  }
  for (const {key,name} of books)
    paths.push(libraryPath(key==="bookDragon"?islands.plan:deep.plan,key,name));
  paths.push(libraryPath(deep.plan,"library","龙蛇藏归辑录 · 绘真"));
  assert.equal(paths.length,10);
  const bad=[];
  for (const path of paths) {
    const title=path.trip==="book" ? "找书" : path.view.mapId===7 ? "登岛" : "进洞";
    for (const [index,v] of path.steps.entries()) {
      if(index>path.end) break;
      labels.length=0;
      const returning={...path,index};
      hud.paint(path.view,path.progress,[],undefined,{recent:-1,returning,stage:returnStage(returning)});
      const lines=labels.filter(([,x,y])=>x===11 && y>=292);
      if(lines.length>3 || lines.map(([s])=>s).join("")!==v.tip || lines.some(([,,y])=>y>335))
        bad.push([title,v.tip]);
      assert.ok(labels.some(([s])=>s===title+" "+(index+1)+"/"+(path.end+1)));
    }
  }
  assert.deepEqual(bad,[]);
});

test("Sumeru's entrances, departure notes and individual targets stay inside the three-line card",()=>{
  const {hud,labels}=renderer();
  const {plan}=sumeru();
  const covered=new Set(), checked=new Set(),bad=[];
  for (const route of plan.variants) for (const [index,pin] of route.points.entries()) {
    const steps=pin.script.via;
    for (let i=0;i<=steps.length;i++) {
      const via=steps[i];
      const note=via?.mode==="teleport" && sumeruDeparture(pin,[]);
      for(const departure of note ? [undefined,note] : [undefined]) {
        const expected=departure ?? via?.tip ?? pin.tip;
        if (!via) covered.add(pin.id);
        if (checked.has(expected)) continue;
        checked.add(expected);
        labels.length=0;
        hud.paint(route,{...step,index,from:index-1},[],undefined,{
          recent:-1,departure,auto:true,stage:{total:steps.length,index:i,via},
        });
        const lines=labels.filter(([,x,y])=>x===11 && y>=292);
        if (lines.length>3 || lines.map(([s])=>s).join("")!==expected || lines.some(([,,y])=>y>335))
          bad.push([pin.id,expected]);
        if (!via || via.manual) assert.ok(labels.some(([s])=>s==="手动确认"),String(pin.id));
      }
    }
  }
  assert.deepEqual(bad,[]);
  assert.equal(covered.size,2767);
});

for (const [name,worlds,reminder,terrain,expected] of [
  ["Fontaine",fontaine,fontaineDeparture,["lab","tower"],[1759,28,100]],
  ["Natlan",natlan,natlanDeparture,["collapse","heat"],[1802,42,25]],
  ["Mondstadt",()=>[mond()],p=>mondDeparture(p,{mondDone:[],mondFox:0,mondSeals:0}),[],[1032,10,6]],
]) test(name+" actions, terrain and detours display the full instruction on a three-line card",()=>{
  const {hud,labels}=renderer(), bad=[],covered=new Set(),printed=new Set();
  let visits=0,trips=0;
  function verify(hint) {
    const lines=labels.filter(([,x,y])=>x===11 && y>=292);
    if (lines.length>3 || lines.map(([s])=>s).join("")!==hint || lines.some(([,,y])=>y>335))
      bad.push(hint);
  }
  function verifyTrip(path,name) {
    for(let index=0;index<=path.end;index++) {
      const returning={...path,index},via=path.steps[index];
      labels.length=0;
      hud.paint(path.view,path.progress,[],undefined,{recent:-1,returning,stage:returnStage(returning)});
      verify(via.tip);
      assert.ok(labels.some(([s])=>s===name+" "+(index+1)+"/"+(path.end+1)),name);
      if (via.mode==="portal") assert.ok(labels.some(([s])=>s===(worlds===fontaine ? "穿门进入黄金宫殿" : via.portalCue)));
    }
  }
  for(const {plan,main} of worlds()) {
    const approaches=new Set(plan.entrances.keys());
    for(const r of new Set([main,...plan.variants,...(plan.terrain?.(terrain) ?? [])])) {
      for(const [index,p] of r.points.entries()) {
        const steps=p.script.via;
        if(steps.length && approaches.delete(p.anchor.id)) {
          verifyTrip(fromSurface(returnPath(r,index,0,plan),plan.entrances.get(p.anchor.id)),"入口");
          visits++;
        }
        if(plan.id==="guide:蒙德" && !covered.has(p.id)) {
          const camp=new Map([[7179,"start"],[85813,"gust"],[6917,"report"]]).get(p.id);
          if(camp) {
            let path=campPath(returnPath(r,index,0,plan),campSteps(plan,p,camp));
            verifyTrip(path,"营地");
            while(plan.entrances.has(path.view.start.id)) {
              path=fromSurface(path,plan.entrances.get(path.view.start.id),plan.anchors);
              verifyTrip(path,"营地");
            }
          }
          const directions=quartzSteps(plan,p);
          if (directions) {
            verifyTrip(sidePath(returnPath(r,index,steps.length,plan),"quartz","找红石",directions,""),"红石");
            trips++;
          }
        }
        if(worlds===natlan && !covered.has(p.id)) {
          const launch=natlanLaunch(p,main);
          if(launch) {
            verifyTrip(sidePath(returnPath(r,index,steps.length,plan),"oculus","取瞳",launch,""),"取瞳");
            trips++;
          }
        }
        if(worlds===fontaine && !covered.has(p.id)) for(const {source} of abilityAt(p.id)) if(source) {
          verifyTrip(abilityPath(plan,p,returnPath(r,index,steps.length,plan),source,sidePath),"借力");
          trips++;
        }
        covered.add(p.id);
        for(let i=0;i<=steps.length;i++) {
          const via=steps[i];
          const notes=via?.mode==="teleport" ? [undefined,reminder(p,[],[]),reminder(p,[],terrain)] : [undefined];
          for(const departure of notes) {
            const hint=departure ?? via?.tip ?? p.tip;
            if(printed.has(hint)) continue;
            printed.add(hint);
            labels.length=0;
            hud.paint(r,{...step,index,from:index-1},[],undefined,{
              recent:-1,auto:true,departure,stage:{total:steps.length,index:i,via},
            });
            verify(hint);
            if (!via || via.manual) assert.ok(labels.some(([s])=>s==="手动确认"),String(p.id));
            if (via?.mode==="portal") assert.ok(labels.some(([s])=>s===(worlds===fontaine ? "穿过池底漩涡" : via.portalCue)));
          }
        }
      }
    }
    assert.equal(approaches.size,0);
  }
  assert.deepEqual(bad,[]);
  assert.deepEqual([covered.size,visits,trips],expected);
});

for(const [region,worlds,expected] of [
  ["Natlan",natlan(),22],
  ["Northern",northern().flatMap(d=>d.routes.map(main=>({main,plan:d.plan}))),334]
]) test("location on a "+region+" portal never hides the required action in the HUD or the return view",()=>{
  const {hud,labels}=renderer();
  let count=0;
  for (const {main,plan} of worlds) for(const [index,p] of main.points.entries()) {
    const steps=p.script.via;
    for(const [i,via] of steps.entries()) {
      if(via.mode!=="portal") continue;
      const fix={x:via.x,y:via.y,span:357},live={fix,chart:{...fix,span:1024,canvas:{}},heading:45,status:"已定位"};
      const path={...returnPath(main,index,steps.length,plan),index:i};
      const book=new Checkpoints(),progress={...step,index,from:index-1};
      book.focus(main,progress,0);
      for(let j=0;j<i;j++) book.shift(main,progress,1,j+1);
      const active=book.current(main,progress);
      for(const returning of [undefined,path]) {
        labels.length=0;
        hud.paint(returning?.view ?? main,returning?.progress ?? progress,[],live,{
          returning,recent:-1,auto:true,careful:false,
          stage:returning ? returnStage(returning) : active,
        });
        assert.ok(labels.some(([s])=>s===via.portalCue),via.name);
        assert.ok(!labels.some(([s])=>/已到|直行|向后转/.test(s)),via.name);
        if(!returning) assert.equal(labels.some(([s])=>s==="手动确认"),active.confirmTransfer);
        assert.equal(labels.filter(([,x,y])=>x===11 && y>=292).map(([s])=>s).join(""),via.tip);
        count++;
      }
    }
  }
  assert.equal(count,expected);
});

test("every surface-to-underground direction fits during a temporary trip",()=>{
  const {hud,labels}=renderer();
  const {plan}=sumeru(), bad=[];
  const seen=new Set();
  for (const r of plan.variants) for(const [i,p] of r.points.entries()) {
    if (!p.anchor.layer || seen.has(p.anchor.id)) continue;
    seen.add(p.anchor.id);
    const path=fromSurface(returnPath(r,i,0,plan),plan.entrances.get(p.anchor.id));
    for(const [index,v] of path.steps.entries()){
      if(index>path.end)break;
      const returning={...path,index};
      labels.length=0;
      hud.paint(path.view,path.progress,[],undefined,{recent:-1,returning,stage:returnStage(returning)});
      const lines=labels.filter(([,x,y])=>x===11 && y>=292);
      if (lines.length>3 || lines.map(([s])=>s).join("")!==v.tip || lines.some(([,,y])=>y>335)) bad.push(v.tip);
    }
  }
  assert.equal(seen.size,31);
  assert.deepEqual(bad,[]);
});

test("all five parts, eight utilities and six surface alternatives display every step in the HUD",()=>{
  const {hud,labels}=renderer(),{main,plan}=sumeru();
  const base=returnPath(main,main.points.findIndex(p=>p.id===33502),0,plan);
  const bad=[];
  let count=0;
  for(const trip of [...partTrips,...utilityTrips]) for(const surface of [false,true]) {
    const walk=sumeruSteps(plan,trip.key,surface);
    if (!walk && surface) continue;
    count++;
    const path=sumeruPath(base,walk);
    assert.equal(path.floor,"");
    assert.equal(path.view.points[0].layer,0);
    assert.equal(path.view.points[0].x,path.steps.at(-1).x);
    for(const [index,v] of path.steps.entries()) {
      const returning={...path,index};
      labels.length=0;
      hud.paint(path.view,path.progress,[],undefined,{recent:-1,returning,stage:returnStage(returning)});
      const lines=labels.filter(([,x,y])=>x===11 && y>=292);
      if(lines.length>3 || lines.map(([s])=>s).join("")!==v.tip || lines.some(([,,y])=>y>335)) bad.push([trip.key,index,v.tip]);
      assert.ok(labels.some(([s])=>s===trip.label+" "+(index+1)+"/"+(path.end+1)));
    }
  }
  assert.equal(count,19);
  assert.deepEqual(bad,[]);
});

test("the four Sumeru City clues never point inside at a different outdoor chest",()=>{
  const {hud,labels}=renderer();
  const path=cityRiddle(sumeru().plan,34945);
  for (const [index,v] of path.steps.entries()) {
    const returning={...path,index};
    labels.length=0;
    hud.paint(path.view,path.progress,[],undefined,{recent:-1,returning,stage:returnStage(returning)});
    const lines=labels.filter(([,x,y])=>x===11 && y>=292);
    assert.ok(lines.length<=3);
    assert.equal(lines.map(([s])=>s).join(""),v.tip);
    assert.ok(labels.some(([s])=>s==="纸条 "+(index+1)+"/7"));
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
  assert.equal(labels.filter(([s])=>s==="北").length,32);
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
  labels.length=0;
  hud.paint(route,step,[],{...frame,fix:null,heading:null,status:"搜图 4/47",help:"请保持北向上"});
  assert.ok(labels.some(([s])=>s==="搜图 4/47"));
  assert.ok(labels.some(([s])=>s==="预览 · 侧栏看提示"));
  assert.ok(!labels.some(([s])=>s.includes("右转")));
  assert.equal(requests.length,0);
});

test("an interrupted permission call can recover and a stale request cannot re-enable networking",async()=>{
  let failures=1;
  const {hud,requests}=renderer(()=>[],value=>{
    if(failures-- > 0) throw Error("Decky reconnecting");
    return value;
  });
  assert.equal(await hud.setMapOnline(true),false);
  await hud.mapImages(plans[0].all,0,-1,true);
  assert.deepEqual(requests.slice(0,2),[["set_map_online",true],["set_map_online",true]]);
  assert.equal(requests[2][0],"map_tiles");
  requests.length=0;
  failures=1;
  assert.equal(await hud.setMapOnline(false),false);
  await hud.mapImages(plans[0].all,0,-1,true);
  assert.deepEqual(requests,[["set_map_online",false]]);
  await hud.mapImages(plans[0].all,0,-1,false);
  assert.equal(requests[1][0],"set_map_online");
  assert.equal(requests[2][0],"map_tiles");
  assert.ok(requests.every(r=>r.at(-1)===false));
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
  assert.deepEqual(requests.map(r=>r[0]),["set_map_online","map_tiles","map_tiles","map_tiles","overview_tiles","map_tiles"]);
  assert.ok(requests.every(r=>r.at(-1)===false));
  await hud.setMapOnline(true);
  await hud.mapImages(plans[0].all,0,-1,true);
  assert.equal(requests.at(-1).at(-1),true);
});

test("overview requests preserve the selected official map",async()=>{
  const {hud,requests}=renderer(()=>[{x:0,y:0,side:256,webp:"ok"}]);
  for (const mapId of [7,9,34,36]) {
    await hud.overviewImage({x:0,y:0,span:512,mapId},false);
    assert.equal(requests.at(-1)[0],"overview_tiles");
    assert.equal(requests.at(-1).at(-1),mapId);
  }
});
test("countdown previews the actual upcoming stop, then explains the confirmation key",()=>{
  const {hud,labels}=renderer();
  const route=plans[0].all;
  const frame={chart:{x:0,y:0,span:512,canvas:{}},fix:{...route.points[0],span:119},heading:25,status:"已定位"};
  hud.paint(route,{...step,countdown:3,ahead:[3]},[],frame);
  assert.ok(labels.some(([t])=>t==="下一站 · "+route.points[3].name));
  labels.length=0;
  const next={...step,index:3,visited:[route.points[0].id]};
  hud.paint(route,next,[],frame,{recent:0,recentKey:"L5",nearby:true});
  assert.ok(labels.some(([t])=>t==="L5 补记 第 1 点"));
  const directions=()=>labels.filter(([,x,y])=>x===11 && y>=293).map(([t])=>t).join("");
  const hint=directions();
  assert.ok(hint.length>0);
  labels.length=0;
  hud.paint(route,next,[],frame,{recent:0,nearby:true});
  assert.ok(labels.every(([t])=>!t.includes("补记")));
  assert.equal(directions(),hint);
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
