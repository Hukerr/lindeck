import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildPlans, plannedLeg } from "../src/planner.ts";
import { approachAfterSkip, guidedPlan, joinLiyue, oculusChapters, reference } from "../src/courses.ts";
import { Checkpoints } from "../src/checkpoints.ts";
import { geometry } from "../src/atlasView.ts";
import { migrate, resume, update } from "../src/journey.ts";

const data = name => JSON.parse(readFileSync(new URL("../src/"+name+".json",import.meta.url),"utf8"));
const plans=buildPlans(data("atlas"));
const mon=["cape","valley","mondstadt","islands","starfell","highlands","crown","mondExtra"].flatMap(data).sort((a,b)=>a.page-b.page);
const eyes=oculusChapters(data("oculiOrder"),data("oculiTips"));
const md=guidedPlan(plans,"蒙德",mon);
const mainland=[...data("treasure"),...data("harbor")].sort((a,b)=>a.page-b.page);
const tea=data("liyue");
const ly=joinLiyue(guidedPlan(plans,"璃月",[...mainland,...tea,...eyes]));

test("both walkthroughs retain unique map IDs and time-coded actions in every chapter",()=>{
  const ids=new Set();
  for(const [plan,chapters,count] of [[md,43,605],[ly,158,1592]]) {
    assert.equal(plan.sections.length,chapters);
    const points=plan.all.points;
    assert.equal(points.length,count);
    assert.equal(plan.sections[0].id,points[0].sectionId);
    assert.equal(new Set(plan.sections.map(s=>s.area)).size,chapters);
    assert.deepEqual(new Set(points.map(p=>p.id)),new Set(plan.sections.flatMap(s=>s.points.map(p=>p.id))));
    assert.equal(new Set(points.map(p=>p.id)).size,count);
    const originals=new Map(plans.filter(p=>p.kind==="mixed").flatMap(p=>p.all.points.map(x=>[x.id,x])));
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
        const via=p.script.via;
        assert.ok(Number.isSafeInteger(p.script.t) && p.script.t>=0);
        if (route!==plan.all) {
          if (!i) assert.equal(via[0].mode,"teleport");
          for (const entry of [...via,p.script]) {
            if(entry.t==null) continue;
            assert.ok(Number.isSafeInteger(entry.t) && entry.t>=last,route.id+" / "+p.script.no);
            last=entry.t;
          }
        }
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
  assert.deepEqual(md.sections.map(r=>r.points[0].chapter.part),Array.from({length:43},(_,i)=>i+1));
  assert.equal(md.all.points.filter(p=>p.category==="oculus").length,66);
  assert.deepEqual(eyes.flatMap(s=>s.stops.map(x=>x.no)),Array.from({length:131},(_,i)=>"岩神瞳 "+(i+1)));
  assert.equal(ly.all.points.filter(p=>p.category==="oculus").length,131);
});

test("Liyue covers each source page and number, including shared rewards and intermediate chests",()=>{
  const range=(first,last)=>Array.from({length:last-first+1},(_,i)=>i+first);
  assert.deepEqual(eyes.map(o=>o.page),range(2,44));
  for(const [rows,bvid,last,total] of [[mainland,"BV1Ah41117hc",91,1136],[tea,"BV13A4m1j7d8",24,336]]) {
    assert.deepEqual([...new Set(rows.map(o=>o.page))],range(2,last));
    const numbers=[];
    for (const row of rows) {
      assert.equal(row.bvid,bvid);
      for (const s of row.stops) {
        for (const step of s.via ?? []) {
          if (!step.name.startsWith("箱 ")) continue;
          assert.ok(Number.isSafeInteger(step.t) && step.manual && s.manual);
          numbers.push(Number(step.name.slice(2)));
        }
        if (s.no==="玉帛") continue;
        const [,lo,hi]=s.no.match(/^箱 (\d+)(?:–(\d+))?$/);
        if (hi) assert.equal(s.manual,true);
        numbers.push(...range(+lo,+(hi ?? lo)));
      }
    }
    assert.deepEqual(numbers,range(1,total));
  }
  assert.equal(reference("BV1Ah41117hc",50,117),"璃月宝箱 P50 · 01:57");
  assert.equal(reference("BV13A4m1j7d8",5),"沉玉谷 P5");
  assert.equal(reference("BV1Df4y1i7jB",2,0),"岩神瞳 P2 · 00:00");
  assert.equal(reference("BV1cE4m197fY",1,8),"蒙德 P1 · 00:08");
});

test("each detour switches from the starting mechanism to its reward without moving the atlas pin",()=>{
  for (const [plan,id,start,end] of [
    [md,1981,[-1147,-443.1],[-984,-372]],
    [ly,1940,[-2255.5,1326.94],[-2513,1469]],
    [ly,2698,[-2435.52,1287.49],[-2379,1274]],
    [ly,64959,[-3073.25,1029.75],[-2870,969]],
  ]) {
    const route=plan.sections.find(s=>s.points.some(p=>p.id===id));
    const i=route.points.findIndex(p=>p.id===id);
    const p=route.points[i];
    const xy=point=>[point.x,point.y];
    const pin=plans.find(s=>s.nation===plan.nation && s.kind==="mixed").all.points.find(k=>k.id===id);
    assert.deepEqual(xy(pin),start);
    const via=p.script.via;
    const at=via.findIndex(v=>v.mode!=="teleport");
    assert.deepEqual(xy(plannedLeg(route,i,i-1,at).target),start);
    const last=plannedLeg(route,i,i-1,via.length);
    assert.equal(last.start,via.at(-1));
    assert.deepEqual(xy(last.target),end);
    assert.equal(last.target.id,id);
    if (id===2698) {
      assert.match(via[at].tip,/向西/);
      assert.match(last.target.tip,/往东/);
      assert.equal(last.direction,"东");
    }
  }
});

test("skips carry only directions needed by later rewards in this chapter",()=>{
  for(const route of [md.all,...md.sections,ly.all,...ly.sections]){
    for(const [i,p] of route.points.entries()){
      for(const v of p.script.via){
        if (!v.neededFor) continue;
        assert.ok(v.t==null && !v.manual);
        for(const id of v.neededFor){
          const j=route.points.findIndex(q=>q.id===id);
          assert.ok(j>i && route.points[j].sectionId===p.sectionId,p.script.no);
          const skipped=new Set(route.points.slice(i,j).map(q=>q.id));
          const rerouted=approachAfterSkip(route,j,i,skipped).points[j];
          assert.ok(rerouted.script.via.includes(v));
          assert.equal(rerouted.id,id);
          assert.equal(rerouted.script.t,route.points[j].script.t);
        }
      }
    }
  }
  const via=(source,target,checked)=>{
    const route=ly.all;
    const i=route.points.findIndex(p=>p.id===source), j=route.points.findIndex(p=>p.id===target);
    const result=approachAfterSkip(route,j,i,new Set(checked));
    return result.points[j].script.via;
  };
  assert.deepEqual(via(3670,3935,[3670]).map(v=>v.name),["接仙灵"]);
  assert.deepEqual(via(3670,3935,[3670,1417]),[]);
  assert.deepEqual(via(2657,6451,[2657,2656]).map(v=>v.name),["北岸风车","小岛风车"]);
  assert.deepEqual(via(2630,1270,[2630]).map(v=>v.name),["接仙灵"]);
  const quest=ly.all.points.findIndex(p=>p.id===11612);
  const next=approachAfterSkip(ly.all,quest+1,quest,new Set([11612])).points[quest+1];
  assert.ok(next.script.via.every(v=>v.t==null));
  assert.ok(next.script.via.filter(v=>v.mode==="teleport").length<=1);
  assert.equal(ly.all.points.find(p=>p.id===6451).script.via.length,1);
});

test("two approaches to one chest and both cross-border guides share only their real markers",()=>{
  const ids=route=>route.points.map(p=>p.id);
  const both=new Set([...ids(md.all),...ids(ly.all)]);
  assert.equal(both.size,2175);
  const island=ly.all.points.find(p=>p.script.no==="箱 202");
  assert.equal(island.id,6451);
  assert.ok(plans.find(p=>p.label==="蒙德一条龙").all.points.some(p=>p.id===island.id));
  const paths=ly.sections.filter(r=>ids(r).includes(65025));
  assert.deepEqual(paths.map(r=>r.points.at(-1).script.no),["箱 1136","箱 62"]);
  assert.equal(ids(ly.all).filter(id=>id===65025).length,1);
  const [original,repeat]=paths;
  const migrated=migrate(paths,{confirmed:[],visited:[],cursor:{[original.id]:65025}});
  const {ledger}=update(original,resume(original,migrated),migrated,"collect");
  assert.deepEqual(resume(repeat,ledger).collected,[65025]);
  const border=md.sections.find(r=>r.points[0].chapter.part===41);
  const shared=border.points.find(p=>ids(ly.all).includes(p.id));
  assert.ok(resume(ly.all,migrate([md.all,ly.all],{confirmed:[shared.id]})).collected.includes(shared.id));
  assert.throws(()=>guidedPlan(plans,"璃月",[tea.find(r=>r.page===5)]),/65025/);
});

test("all section cursors and action checkpoints survive a reload including older 0.5 marker IDs",()=>{
  const choices=[md.all,...md.sections,ly.all,...ly.sections];
  const book=new Checkpoints();
  for (const route of choices) {
    const step={index:0};
    book.focus(route,step,100);
    assert.equal(book.shift(route,step,1,101).advanced,true);
  }
  const loaded=new Checkpoints(JSON.parse(JSON.stringify(book.data)));
  for (const route of choices) assert.equal(loaded.latest(route)?.via,1,route.id);
  const lodge=choices.find(r=>r.id.endsWith(":ly-qiaoying"));
  const legacy=migrate(choices,{confirmed:[64972],visited:[64804],cursor:{[lodge.id]:65173,[ly.id]:65173}});
  for(const route of [ly.all,lodge]) {
    const step=resume(route,legacy);
    assert.equal(route.points[step.index].script.no,"箱 81");
    assert.deepEqual(step.collected,[64972]);
    assert.deepEqual(step.visited,[64804]);
  }
});

test("a numbered chest in a puzzle waits for confirmation and restores without a second ledger ID",()=>{
  const route=ly.sections.find(s=>s.id.endsWith(":ly-box-50"));
  const ledger=migrate([route]);
  const step=resume(route,ledger);
  const book=new Checkpoints();
  book.focus(route,step,1);
  book.shift(route,step,1,2);
  const {via}=book.shift(route,step,1,3);
  assert.equal(via.name,"箱 604");
  const fix={x:via.x,y:via.y,span:119,score:.95,margin:.2};
  for(const at of [400,800,1200,1600]) assert.equal(book.sample(route,step,fix,at).advanced,false);
  const restored=new Checkpoints(book.data);
  assert.equal(restored.current(route,step).via.t,117);
  assert.equal(restored.shift(route,step,1,1700).via.mode,"teleport");
  assert.equal(restored.shift(route,step,1,1800).via.name,"箱 605");
  assert.deepEqual(ledger.confirmed,[]);
  assert.deepEqual(ledger.visited,[]);
});

test("Mondstadt keeps the quest check separate and follows the temple and tower detours",()=>{
  const ch=page=>md.sections.find(r=>r.points[0].chapter.part===page).points;
  const order=page=>ch(page).map(p=>p.script.no);
  const numbers=md.all.points.filter(p=>p.script.no.startsWith("箱 ")).map(p=>Number(p.script.no.match(/\d+/)[0]));
  assert.deepEqual([...new Set(numbers)].sort((a,b)=>a-b),Array.from({length:521},(_,i)=>i+3));
  assert.equal(ch(1)[0].id,24676);
  assert.deepEqual(ch(13).filter(p=>[3664,2743].includes(p.id)).map(p=>p.script.no),["箱 134","箱 135"]);
  assert.deepEqual(ch(13).find(p=>p.script.no==="箱 131").script.via.map(v=>v.name),["门顶火方碑","南侧雷方碑"]);
  assert.ok(order(32).indexOf("神瞳 45")<order(32).indexOf("箱 368"));
  assert.ok(order(37).indexOf("神瞳 62")<order(37).indexOf("箱 453"));
  assert.deepEqual(order(39).slice(4,8),["箱 483","箱 484","箱 485","箱 486"]);
  assert.equal(ch(39)[2].script.via[0].mode,"teleport");
  const local=plans.find(p=>p.kind==="mixed" && p.nation==="璃月").all;
  for(const p of [...ch(41),...ch(42)]) assert.ok(local.points.some(pin=>pin.id===p.id));
  assert.equal(ch(43)[0].id,95951);
});

test("the cape has three separate returns and the second ascent alone goes through the portal",()=>{
  const r=md.sections.find(s=>s.points[0].chapter.part===2);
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
