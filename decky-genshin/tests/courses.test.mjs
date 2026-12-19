import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildPlans, guideSources, plannedLeg } from "../src/planner.ts";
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

test("direct lookup and the full planner resolve identical guides, including cross-border pins",()=>{
  const quick=guideSources(data("atlas"),["蒙德","璃月"]);
  assert.equal(quick.length,2);
  assert.deepEqual(guidedPlan(quick,"蒙德",mon),md);
  assert.deepEqual(joinLiyue(guidedPlan(quick,"璃月",[...mainland,...tea,...eyes])),ly);
});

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

test("a split episode can continue on foot while its second section retains its own teleport",()=>{
  const single=ly.sections.find(s=>s.id.endsWith(":ly-qiaoying-lodge"));
  const i=ly.all.points.findIndex(p=>p.id===65022);
  const prev=ly.all.points[i-1], point=ly.all.points[i];
  assert.equal(prev.id,64799);
  assert.equal(point.sectionId,single.id);
  assert.equal(plannedLeg(single,0).teleport,true);
  assert.equal(plannedLeg(single,0,undefined,1).target.name,"草丛仙灵");
  const leg=plannedLeg(ly.all,i);
  assert.equal(leg.teleport,false);
  assert.deepEqual([leg.start.x,leg.start.y],[prev.x,prev.y]);
  assert.equal(leg.target.name,"草丛仙灵");
  assert.equal(leg.target.id,65022);
  assert.deepEqual([point.x,point.y],[-2190,-114]);
  assert.equal(plannedLeg(ly.all,ly.all.points.findIndex(p=>p.id===65172)).teleport,true);
});

test("the Wuwang and Jueyun walks go directly to the next oculus",()=>{
  for(const route of [ly.all,...ly.sections.filter(s=>s.id.endsWith(":geo-21") || s.id.endsWith(":geo-30"))]) {
    for(const [previous,id] of [[263,262],[180,179],[179,227]]) {
      const i=route.points.findIndex(p=>p.id===id);
      if(i<0)continue;
      const leg=plannedLeg(route,i);
      assert.equal(leg.start.id,previous);
      assert.equal(leg.teleport,false);
      assert.ok(route.points[i].script.via.every(v=>v.mode!=="teleport"));
      if(id===227) {
        assert.equal(leg.direction,"北");
        assert.equal(plannedLeg(route,i,i-1,1).target.name,"水池机关");
      }
    }
  }
});

test("the Windrise escort runs southeast and the reward replaces the mechanism on the last leg",()=>{
  const i=md.all.points.findIndex(p=>p.id===1055);
  const first=plannedLeg(md.all,i),end=plannedLeg(md.all,i,i-1,1);
  assert.equal(first.direction,"西北");
  assert.equal(end.direction,"东南");
  assert.deepEqual([end.target.x,end.target.y],[482,304]);
  for(const [id,x,y] of [[65070,-2035,487],[65042,-2760,320],[67162,-2301,255],[65081,-2322,69],
      [65115,-2237,-97],[65083,-3217,-333]]) {
    const j=ly.all.points.findIndex(p=>p.id===id), p=ly.all.points[j];
    const pin=plans.find(o=>o.kind==="mixed" && o.nation==="璃月").all.points.find(o=>o.id===id);
    const via=p.script.via;
    assert.ok(via.some(v=>v.x===pin.x && v.y===pin.y && v.mode!=="teleport"),String(id));
    const last=plannedLeg(ly.all,j,j-1,via.length);
    assert.deepEqual([last.target.id,last.target.x,last.target.y],[id,x,y]);
    assert.equal(last.target.script.manual,true);
  }
});

test("guided finishes keep the original oculus ID and override only its approach coordinates",()=>{
  for(const [plan,id,x,y] of [[md,72,-469,640],[md,1743,-1090,-271],[ly,269,-1603,358],[ly,233,-1980,1375]]) {
    const base=plans.find(p=>p.kind==="mixed" && p.nation===plan.nation).all.points.find(p=>p.id===id);
    const standalone=plan.sections.flatMap(r=>r.points).find(p=>p.id===id);
    const point=plan.all.points.find(p=>p.id===id);
    assert.deepEqual([standalone.x,standalone.y,point.x,point.y],[x,y,x,y]);
    assert.ok(Math.hypot(base.x-x,base.y-y)>15);
    assert.equal(point.script.manual,true);
  }
});

test("the lake glider and both inn approaches end at the pickup, not the distant atlas pin",()=>{
  const lake=md.sections.find(s=>s.points[0].chapter.part===33);
  const end=lake.points.at(-1);
  assert.equal(end.id,60);
  assert.deepEqual([end.x,end.y],[-27,-272]);
  assert.ok(end.script.manual);
  const inn=ly.sections.find(s=>s.id.endsWith(":geo-18"));
  for(const route of [inn,ly.all]) {
    const i=route.points.findIndex(p=>p.id===145);
    const bridge=plannedLeg(route,i),under=plannedLeg(route,i,i-1,1);
    assert.deepEqual([bridge.target.x,bridge.target.y],[-1034,1484]);
    assert.deepEqual([under.target.id,under.target.x,under.target.y],[145,-1024,1490]);
    assert.match(under.target.tip,/桥底/);
  }
});

test("the Nine Pillars treasure room is entered from the northeast before doubling back",()=>{
  for(const route of [ly.all,ly.sections.find(s=>s.points.some(p=>p.id===6489))]) {
    const i=route.points.findIndex(p=>p.id===6489);
    const gate=plannedLeg(route,i);
    assert.equal(gate.start.id,6618);
    assert.equal(gate.direction,"东北");
    assert.deepEqual(route.points[i].script.via.map(v=>v.name),["遗迹大门","清理守卫"]);
    const after=approachAfterSkip(route,i+1,i,new Set([6489]));
    assert.equal(after.points[i+1].id,2124);
    assert.deepEqual(after.points[i+1].script.via.map(v=>v.name),["遗迹大门","清理守卫"]);
    assert.match(route.points[i].tip,/右边/);
    assert.match(route.points[i+1].tip,/左边/);
  }
});

test("the two Guyun visits line up at the fallen pillar and at all shared rewards",()=>{
  const byId=new Map(ly.all.points.map(p=>[p.id,p]));
  const shared=md.all.points.filter(p=>byId.has(p.id));
  const xy=p=>[p.x,p.y];
  assert.equal(shared.length,22);
  for(const p of shared) assert.deepEqual(xy(p),xy(byId.get(p.id)),String(p.id));
  for(const plan of [md,ly]){
    const i=plan.all.points.findIndex(p=>p.id===2657);
    const via=plan.all.points[i].script.via;
    assert.deepEqual(xy(via.at(-1)),[95,2194]);
    assert.equal(plannedLeg(plan.all,i,i-1,via.length).direction,"西");
    assert.equal(plannedLeg(plan.all,i+1,i).direction,"东北");
  }
});

test("both Seelies arrive before 285 and the plate is pressed before 1097, even on skips",()=>{
  for(const [first,next,step] of [[753,6308,"墓碑旁的仙灵"],[2715,2690,"地面圆盘"]]) {
    for(const route of [ly.all,ly.sections.find(r=>r.points.some(p=>p.id===first))]) {
      const i=route.points.findIndex(p=>p.id===first);
      const a=route.points[i], b=route.points[i+1];
      assert.equal(b.id,next);
      assert.equal(a.script.via.at(-1).name,step);
      assert.deepEqual(b.script.via,[]);
      const skipped=approachAfterSkip(route,i+1,i,new Set([first]));
      assert.deepEqual(skipped.points[i+1].script.via.map(s=>s.name),[step]);
      assert.equal(approachAfterSkip(route,i+1,i,new Set([first]),a.script.via.length),route);
    }
  }
  const i=ly.all.points.findIndex(p=>p.id===43487);
  const reached=approachAfterSkip(ly.all,i+2,i,new Set([43487,3682]));
  assert.deepEqual(reached.points[i+2].script.via.map(s=>s.name),["接仙灵","岩方碑","护送第一只","墓碑旁的仙灵"]);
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

test("repeated teleport arrivals advance at the spawn point without changing public anchors",()=>{
  // Reference positions from the first stable minimap after each load.
  for (const [plan,id,origin,fix] of [
    [md,3624,[889,-483.5],[877,-513]], [md,1966,[889,-483.5],[880,-515]],
    [md,3675,[-1860.5,1155.5],[-1870,1129]], [ly,2618,[-1860.5,1155.5],[-1872,1129]],
    [ly,2007,[-1860.5,1155.5],[-1870,1127]], [ly,272,[-1554.5,548],[-1551,522]],
  ]) {
    const route=plan.sections.find(r=>r.points[0].id===id);
    const anchor=plan.anchors.find(a=>a.id===route.start.id);
    assert.deepEqual([anchor.x,anchor.y],origin);
    const dest=plannedLeg(route,0).target;
    assert.deepEqual([route.start.x,route.start.y],[dest.x,dest.y]);
    const ledger=migrate([route]),step=resume(route,ledger);
    const book=new Checkpoints();
    book.focus(route,step,1);
    const signal={x:fix[0],y:fix[1],span:357,score:.94,margin:.2};
    for(const at of [100,400,700])book.sample(route,step,signal,at);
    assert.equal(book.current(route,step).index,1,route.id);
    assert.deepEqual(ledger.confirmed,[]);
  }
  for(const plan of [md,ly]) {
    for(const id of [3675,2628]) {
      const point=plan.all.points.find(p=>p.id===id);
      const via=point.script.via.find(v=>v.mode==="teleport");
      if(plan===md || via)assert.deepEqual([via.x,via.y],[-1870,1129]);
    }
  }
  const returnPoint=md.all.points.find(p=>p.id===2568).script.via[0];
  assert.deepEqual([returnPoint.x,returnPoint.y],[880,-515]);
});

test("moving the arrival arrow alone keeps a bookmark but changing the warp still restarts it",()=>{
  const route=md.sections.find(r=>r.points[0].id===3624);
  const point=route.points[0];
  const oldRoute=(x,y)=>{
    const original={x,y,name:point.script.via[0].name,tip:"传送",mode:"teleport"};
    return {...route,points:[{...point,script:{...point.script,via:[original]}}]};
  };
  const suspended=q=>{
    const book=new Checkpoints(), step=resume(q,migrate([q]));
    book.focus(q,step,1);
    book.shift(q,step,1,2);
    for (const at of [100,400,700]) book.sample(q,step,{x:894,y:-513,score:.96,margin:.4,span:357},at);
    assert.equal(book.latest(q).x,894);
    return new Checkpoints(book.data);
  };
  const same=suspended(oldRoute(889,-483.5));
  assert.equal(same.latest(route).via,1);
  assert.equal(same.latest(route).x,894);
  const other=suspended(oldRoute(756.5,46.5));
  assert.equal(other.latest(route).via,0);
  assert.equal(other.latest(route).x,undefined);
});

test("the lakeside Seelie and the walk east from Guyun follow the video on foot",()=>{
  for(const [plan,previous,id] of [[md,2055,10627],[ly,153,166]]) {
    for(const route of [plan.all,plan.sections.find(r=>r.points.some(p=>p.id===id))]) {
      const i=route.points.findIndex(p=>p.id===id);
      assert.equal(route.points[i-1].id,previous);
      assert.equal(plannedLeg(route,i).teleport,false);
      assert.ok(route.points[i].script.via.every(v=>v.mode!=="teleport"));
    }
  }
});

test("cave puzzles leave the activation point and finish where the reward appears",()=>{
  for(const [id,activation,finish] of [
    [67160,[-2542.62,847.62],[-2572,829]], [65122,[-2664.88,736.88],[-2674,764]],
    [65126,[-2849.75,120.5],[-2827,95]], [65124,[-2818.25,66.25],[-2827,90]],
    [65028,[-3128.26,673.24],[-3157,658]], [67669,[-3107.74,667.86],[-3145,648]],
    [65061,[-2948.12,762],[-2934,790]], [65076,[-2766.25,989],[-2785,1000]],
  ]) {
    for(const route of [ly.all,ly.sections.find(r=>r.points.some(p=>p.id===id))]) {
      const i=route.points.findIndex(p=>p.id===id), point=route.points[i];
      const via=point.script.via;
      assert.ok(via.some(v=>v.x===activation[0] && v.y===activation[1]),String(id));
      const target=plannedLeg(route,i,i-1,via.length).target;
      assert.deepEqual([target.x,target.y],finish);
      assert.equal(target.script.manual,true);
    }
  }
  const get=id=>ly.all.points.find(p=>p.id===id);
  for(const [id,x,y] of [[64855,-3562,773],[66981,-3168,673]]) {
    const piece=get(id).script.via.find(v=>v.name.startsWith("玉玦断片"));
    assert.deepEqual([piece.x,piece.y],[x,y]);
  }
  const skipped=ly.all.points.findIndex(p=>p.id===64989);
  const onward=approachAfterSkip(ly.all,skipped+2,skipped,new Set([64989,64990]));
  assert.deepEqual(onward.points[skipped+2].script.via.map(v=>v.name),
    ["洞口踏板","第一座仙像","第二座仙像","第二块绿砖","第三座仙像"]);
});

test("the inn, paired shore crossing and mountain balloon chest guide from trigger to pickup",()=>{
  for (const [id,x,y] of [[2548,-1070,1465],[2681,-1874,779],[2705,-2168,1467],[32806,-2391,2125]]) {
    for(const route of [ly.all,ly.sections.find(r=>r.points.some(p=>p.id===id))]) {
      const i=route.points.findIndex(p=>p.id===id);
      const via=route.points[i].script.via;
      assert.ok(via.some(v=>v.mode==="walk"),String(id));
      const last=plannedLeg(route,i,i-1,via.length).target;
      assert.deepEqual([last.id,last.x,last.y],[id,x,y]);
      assert.equal(last.script.manual,true);
    }
  }
  const i=ly.all.points.findIndex(p=>p.id===2548);
  assert.equal(ly.all.points[i+1].id,145);
  assert.equal(plannedLeg(ly.all,i+1).target.name,"客栈南桥");
  assert.equal(plannedLeg(ly.all,i+1).direction,"东南");
});

test("the offshore and aerial oculi keep the approach separate from the actual catch",()=>{
  for(const [id,x,y] of [[149,-597,2267],[276,-1479,468],[202,-2538,1645],[175,-1618,1680]]) {
    const point=ly.all.points.find(p=>p.id===id);
    assert.deepEqual([point.x,point.y],[x,y]);
    assert.equal(point.script.manual,true);
  }
  const bridge=ly.all.points.find(p=>p.id===276);
  assert.match(bridge.script.via.at(-1).name,/吊桥/);
  const deck=ly.sections.find(r=>r.id.endsWith(":geo-11")).points[0];
  assert.deepEqual([deck.x,deck.y],[-586,2960]);
  assert.equal(ly.all.points.find(p=>p.id===152).x,deck.x);
});

test("the twin Seelies pass the reward platform before the westbound return",()=>{
  for (const route of [ly.all,ly.sections.find(r=>r.id.endsWith(":ly-box-52"))]) {
    const i=route.points.findIndex(p=>p.id===1764);
    const pickup=plannedLeg(route,i);
    assert.equal(pickup.direction,"东");
    assert.equal(pickup.target.name,"路边双仙灵");
    assert.equal(pickup.target.x,-1889.5);
    const reward=plannedLeg(route,i,i-1,1);
    assert.equal(reward.direction,"西");
    assert.equal(reward.target.script.no,"箱 632–633");
    assert.equal(reward.target.script.manual,true);
  }
  const q=ly.all.points.findIndex(p=>p.id===3755);
  const next=approachAfterSkip(ly.all,q+1,q,new Set([3755]));
  assert.equal(next.points[q+1].script.via[0].name,"碎石旁的仙灵");
});

test("all four gated chests stay at the plate until the roof climb",()=>{
  const r=ly.sections.find(s=>s.id.endsWith(":ly-box-26"));
  const i=r.points.findIndex(p=>p.id===23608);
  const cluster=r.points.slice(i,i+4);
  assert.deepEqual(cluster.map(p=>p.id),[23608,47997,47996,47995]);
  assert.match(cluster[0].tip,/踏板/);
  for(const p of cluster) {
    assert.ok(p.script.manual && Math.hypot(p.x+1406,p.y-2696)<7);
    assert.doesNotMatch(p.tip,/最西|向西/);
  }
  assert.match(r.points[i+4].tip,/顶/);
});

test("Treasure Lost, Treasure Found visits the five tablets and reports back after both searches",()=>{
  for(const route of [ly.all,ly.sections.find(s=>s.id.endsWith(":ly-box-39"))]) {
    const i=route.points.findIndex(p=>p.id===6519);
    const via=route.points[i].script.via;
    const loop=via.slice(2,7);
    assert.deepEqual(loop.map(v=>[v.x,v.y]),[[-1016,1967],[-936,1947],[-916,2014],[-866,2031],[-976,2037]]);
    assert.ok(loop.every(v=>v.manual && v.mode==="walk" && v.t==null));
    assert.match(via[7].name,/回报/);
    assert.equal(via[8].mode,"teleport");
    const last=via.findIndex(v=>v.name==="补查西侧石碑");
    assert.ok(last>8);
    assert.equal(via[last+1].name,"归离原东侧秘境");
    assert.equal(via[last+2].name,"再见索拉雅");
    assert.equal(via[last+3].name,"客栈锚点");
    assert.equal(plannedLeg(route,i,i-1,via.length).target.id,6519);
  }
});

test("waiting Seelies and the cor lapis detour use distinct pickup and return positions",()=>{
  for(const [plan,id,x,y] of [
    [md,7508,760,1173],[md,7575,753,1183],[ly,3727,-1074,2114],[ly,6306,-1078,2127],
    [ly,23030,-1047,1398],[ly,2583,-2267,1329],[ly,2703,-2290,1326],
    [ly,65171,-2312,356],[ly,64975,-2326,748],[ly,65040,-3098,158],[ly,67668,-3127,708],
    [ly,222,-2191,1600],
  ]) {
    const point=plan.all.points.find(q=>q.id===id);
    const via=point.script.via.find(v=>v.mode!=="teleport");
    assert.deepEqual([via?.x,via?.y],[x,y],String(id));
  }
  const i=ly.all.points.findIndex(p=>p.id===2583);
  assert.equal(plannedLeg(ly.all,i,i-1,1).direction,"北");
  const j=ly.all.points.findIndex(p=>p.id===3727);
  const moved=approachAfterSkip(ly.all,j+1,j,new Set([3727]));
  assert.deepEqual(moved.points[j+1].script.via.map(v=>v.name),["接仙灵","追上仙灵"]);
});

test("inconsistent or foreign atlas references cannot silently create a route",()=>{
  assert.throws(()=>guidedPlan(plans,"蒙德",[mon[0],mon[0]]));
  assert.throws(()=>guidedPlan(plans,"璃月",[mon[0]]));
});
