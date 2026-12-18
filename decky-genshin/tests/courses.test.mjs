import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildPlans, plannedLeg } from "../src/planner.ts";
import { guidedPlan, joinLiyue, oculusChapters } from "../src/courses.ts";
import { geometry } from "../src/atlasView.ts";
import { migrate, resume, update } from "../src/journey.ts";

const data = name => JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
const plans=buildPlans(data("atlas"));
const mon=["cape","valley","mondstadt","islands","starfell","highlands","crown"].flatMap(data).sort((a,b)=>a.page-b.page);
const eyes=oculusChapters(data("oculiOrder"),data("oculiTips"));
const md=guidedPlan(plans,"蒙德",mon);
const ly=joinLiyue(guidedPlan(plans,"璃月",[...data("harbor"),...data("liyue"),...eyes]));

test("both walkthroughs retain real unique markers and clearly distinguish chart order from action notes",()=>{
  const ids=new Set();
  for(const [plan,chapters,count,notes] of [[md,39,575,101],[ly,54,242,126]]) {
    assert.equal(plan.sections.length,chapters);
    const points=plan.all.points;
    assert.equal(points.length,count);
    assert.equal(points.filter(p=>p.script.t!=null).length,notes);
    assert.deepEqual(new Set(points.map(p=>p.id)),new Set(plan.sections.flatMap(s=>s.points.map(p=>p.id))));
    assert.equal(new Set(points.map(p=>p.id)).size,count);
    const atlas=plans.find(p=>p.nation===plan.nation && p.kind==="mixed");
    const originals=new Map(atlas.all.points.map(p=>[p.id,p]));
    for(const route of [plan.all,...plan.sections]) {
      assert.ok(!ids.has(route.id));
      ids.add(route.id);
      let last=-1;
      for(const [i,p] of route.points.entries()) {
        const pin=originals.get(p.id);
        assert.ok(pin && !pin.script && p!==pin);
        assert.equal(p.category,pin.category);
        assert.match(p.chapter.bvid,/^BV[0-9a-zA-Z]{10}$/);
        assert.ok(p.chapter.part>0 && p.script.tip && p.script.no);
        if (p.script.t==null) assert.equal(p.script.manual,true);
        else if(route!==plan.all) {
          assert.ok(p.script.t>=last && Number.isFinite(p.script.t));
          last=p.script.t;
        }
        const via=p.script.via;
        for(const [j,v] of [...via,p].entries()) {
          const leg=plannedLeg(route,i,i-1,j);
          assert.ok(Number.isFinite(leg.span+leg.x+leg.y) && leg.span<=1024);
          assert.equal(leg.target.id,p.id);
          assert.equal(leg.target.x,v.x);
          assert.equal(leg.target.y,v.y);
          assert.ok(v.name && v.tip && v.tip.length<=52);
          if(j<via.length) assert.ok(["walk","glide","teleport","portal",undefined].includes(v.mode));
          if(j>0) assert.equal(leg.start,via[j-1]);
        }
      }
    }
  }
  assert.deepEqual(md.sections.map(r=>r.points[0].chapter.part),Array.from({length:39},(_,i)=>i+2));
  assert.equal(md.all.points.filter(p=>p.category==="oculus").length,65);
  assert.deepEqual(eyes.flatMap(s=>s.stops.map(x=>x.no)),Array.from({length:131},(_,i)=>"岩神瞳 "+(i+1)));
  assert.equal(ly.all.points.filter(p=>p.category==="oculus").length,131);
});

test("the cape has three separate returns and the second ascent alone goes through the portal",()=>{
  const r=md.sections[0];
  assert.deepEqual(r.points.map(x=>x.id),[393,90,383,375,366,363,5016,379,3665,56]);
  assert.equal(plannedLeg(r,2).teleport,true);
  for(const i of [4,5,6]) {
    assert.match(plannedLeg(r,i).target.name,/送回第/);
    assert.equal(plannedLeg(r,i).target.x,1339);
  }
  assert.match(plannedLeg(r,6,5,1).target.tip,/先别进/);
  assert.equal(plannedLeg(r,8,7,0).crossing,false);
  assert.equal(plannedLeg(r,8,7,1).crossing,true);
  assert.equal(plannedLeg(r,8,7,2).crossing,false);
  assert.equal(plannedLeg(r,8,7,2).target.id,3665);
});

test("joined walk visits ship and inn once, independent oculus walks retain original approaches",()=>{
  const pins=ly.all.points;
  for (const [prev,id] of [[4728,152],[3963,256],[2106,257],[2548,145],[1207,146]]) {
    const index=pins.findIndex(p=>p.id===id);
    assert.equal(pins[index-1].id,prev);
    assert.equal(pins[index].sectionId,pins[index-1].sectionId);
    assert.equal(pins[index].script.joined,true);
    assert.ok(!plannedLeg(ly.all,index).teleport);
  }
  const ship=ly.sections.find(s=>s.id.endsWith(":geo-11"));
  assert.equal(ship.points[0].script.via.length,6);
  assert.equal(ship.start.id,104);
  const inn=ly.sections.find(s=>s.id.endsWith(":geo-18"));
  assert.deepEqual(inn.points.map(p=>p.id),[256,257,145,146]);
  assert.match(inn.points[2].tip,/桥底/);
  const crane=ly.sections.find(s=>s.id.endsWith(":geo-32"));
  const view=geometry(crane,"current",0);
  for(const v of crane.points[0].script.via) {
    const {x,y}=view.project(v);
    assert.ok(Math.min(x,y)>0 && Math.max(x,y)<512);
  }
  const ledger=migrate([ly.all,ship]);
  const s={...resume(ly.all,ledger),index:pins.findIndex(p=>p.id===152)};
  const updated=update(ly.all,s,ledger,"collect");
  assert.deepEqual(resume(ship,updated.ledger).collected,[152]);
});

test("inconsistent or foreign atlas references cannot silently create a route",()=>{
  assert.throws(()=>guidedPlan(plans,"蒙德",[mon[0],mon[0]]));
  assert.throws(()=>guidedPlan(plans,"璃月",[mon[0]]));
});
