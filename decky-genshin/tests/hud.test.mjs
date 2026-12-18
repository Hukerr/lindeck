import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as planner from "../src/planner.ts";
import * as routes from "../src/routes.ts";
import * as vision from "../src/vision.ts";
import * as compass from "../src/compass.ts";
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
  return {hud:exports,labels,requests,draws,rotations};
}
const step={index:0,from:-1,visited:[],collected:[]};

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

test("a remote portal preview only draws the destination terrain and stops giving turns",()=>{
  const {hud,labels,rotations,draws}=renderer();
  const route=guidedPlan(plans,"蒙德",JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"))).all;
  const via=route.points[8].script.via;
  const target=via[1];
  const tile={x:target.x,y:target.y,span:448,image:{}};
  const frame={fix:{x:target.x-1500,y:target.y,span:357},heading:90,status:"已定位"};
  hud.paint(route,{...step,index:8,from:7},[tile],frame,{recent:-1,stage:{index:1,total:2,via:target}});
  assert.equal(rotations[0],0);
  assert.equal(draws.at(-1)[0],tile.image);
  assert.ok(labels.some(([s])=>s==="门"));
  labels.length=draws.length=rotations.length=0;
  // A saved spot at the portal entrance must never replace the exit marker.
  const last={x:frame.fix.x,y:frame.fix.y};
  hud.paint(route,{...step,index:8,from:7},[tile],frame,{recent:-1,
    stage:{index:1,total:2,via:target,frozen:true,last}});
  assert.equal(rotations[0],0);
  assert.ok(labels.some(([s])=>s==="门"));
  assert.ok(labels.some(([s])=>s==="目的地 · 北向上"));
  assert.ok(!labels.some(([s])=>s==="断点" || s==="已到达附近"));
  assert.ok(!labels.some(([s])=>/^起$|转|直行/.test(s)));
});

test("Cape Oath chest 3 falls back to a different zoom at the same waypoint",async()=>{
  const data=JSON.parse(readFileSync(new URL("../src/cape.json",import.meta.url),"utf8"));
  const route=guidedPlan(plans,"蒙德",data).all;
  assert.equal(route.points[0].id,393);
  const {hud,requests,draws,labels}=renderer((_x,_y,span,detail)=>{
    if(span===512 && !detail)return [{x:-113/512,y:-156.5/512,side:1,webp:"ok"}];
    return detail ? [] : [{x:0,y:0,side:1,webp:"broken"}];
  });
  const tiles=await hud.mapImages(route,0,-1,true,0);
  assert.deepEqual(requests,[
    ["map_tiles",1254,897.5,448,true,true],
    ["map_tiles",1254,897.5,240,false,true],
    ["map_tiles",1254,897.5,512,false,true],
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
  await assert.rejects(hud.chartForArea({x:1254,y:897.5,span:512}));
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
    assert.equal(labels.filter(([,x,y])=>x===12 && y>=293).map(([s])=>s).join(""),via?.tip ?? script.tip);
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
