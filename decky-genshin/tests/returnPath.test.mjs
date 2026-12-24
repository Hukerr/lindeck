import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {returnPath,returnDirection} from "../src/returnPath.ts";
import {buildPlans,plannedLeg} from "../src/planner.ts";
import {guidedPlan} from "../src/courses.ts";
import {geometry} from "../src/atlasView.ts";
import {routes} from "../src/routes.ts";
import {maps} from "./inazuma.mjs";

const data=name=>JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
const plans=buildPlans(data("atlas"));
const ly=guidedPlan(plans,"璃月",data("treasure"));
const cape=guidedPlan(plans,"蒙德",data("cape"));

test("an atlas walk can borrow the same cave entrance only for an exact marker on the same map",()=>{
  const src=plans.find(p=>p.id==="map2:璃月:mixed"),r=src.all;
  const i=r.points.findIndex(p=>p.id===11511);
  const path=returnPath(r,i,0,src,[src,ly]);
  assert.equal(path.steps[0].name,"地中之盐南侧锚点");
  assert.equal(path.steps[1].name,"盐封入口");
  assert.equal(path.end,2);
  assert.equal(path.view.points[0].id,11511);
  assert.equal(geometry(path.view,"current",0).area.mapId,2);
  const wide=geometry(path.view,"all",0,1280);
  assert.ok(wide.area.span>=1280);
  for(const s of path.steps) {
    const q=wide.project(s);
    assert.ok(q.x>0 && q.x<512 && q.y>0 && q.y<512);
  }
  const changed={...r,points:[{...r.points[i],x:999}]};
  for(const [route,index] of [[{...r,mapId:7},i],[changed,0]]){
    assert.ok(!returnPath(route,index,0,src,[ly]).steps.some(v=>v.name==="盐封入口"));
  }
  assert.equal(r.points[i].script,undefined);
});

test("return paths through the Cape portal skip earlier chests and keep a real waypoint",()=>{
  const r=cape.all,i=r.points.findIndex(p=>p.id===56);
  const path=returnPath(r,i,r.points[i].script.via.length,cape);
  assert.equal(path.steps[0].mode,"teleport");
  assert.equal(path.steps.filter(v=>v.mode==="portal").length,1);
  assert.ok(!path.steps.some(v=>v.t!=null));
  const portal=path.steps.findIndex(v=>v.mode==="portal");
  assert.ok(portal>0 && portal<path.end);
  assert.equal(plannedLeg(path.view,0,-1,portal).crossing,true);
  assert.equal(returnDirection(path.steps[portal-1],path.steps[portal]),"穿过传送门");
  assert.equal(path.steps.at(-1).x,r.points[i].x);
});

test("a passage is never presented as a teleport, and old hand-planned walks can return from their landmark",()=>{
  const anchor={x:4,y:5,name:"跨图密道",kind:"passage"};
  const chapter={name:"密室",note:"从地表暗门进入"};
  const mine={id:"mine",mapId:9,start:anchor,points:[{id:90025314,x:7,y:5,anchor,chapter,name:"宝箱",tip:"核对高度"}]};
  const path=returnPath(mine,0,0);
  assert.equal(path.passage,true);
  assert.equal(path.steps[0].tip,chapter.note);
  assert.equal(path.view.mapId,9);
  assert.equal(path.floor,"地下矿区");
  assert.equal(returnDirection(undefined,path.steps[0]),"先到入口");
  assert.ok(!path.steps.some(v=>v.mode==="teleport"));
  for(const r of routes) for(let i=0;i<r.points.length;i++){
    const path=returnPath(r,i,0);
    assert.equal(path.steps[0].name,r.start.name);
    assert.equal(path.steps[path.end].x,r.points[i].x);
    assert.equal(path.steps[path.end].y,r.points[i].y);
    assert.ok(path.view.points[0].anchor.place);
  }
});

test("every Inazuma and Enkanomiya variant keeps its floor, active action, map and public bounds",()=>{
  for(const {plan} of maps())for(const route of plan.variants){
    for(const [i,p] of route.points.entries()){
      for(let j=0;j<=p.script.via.length;j++){
        const path=returnPath(route,i,j,plan),active=p.script.via[j];
        const goal=active?.mode==="teleport" && j===p.script.via.length-1 ? p : active ?? p;
        const stop=path.steps[path.end];
        assert.deepEqual([stop.x,stop.y],[goal.x,goal.y]);
        assert.equal(path.view.mapId,route.mapId);
        assert.equal(path.view.points[0].layer,p.layer);
        const view=geometry(path.view,"current",0);
        for(const v of path.steps){
          const q=view.project(v);
          assert.ok(q.x>0 && q.x<512 && q.y>0 && q.y<512);
        }
      }
    }
  }
});
