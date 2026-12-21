import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildPlans, guideSources, plannedLeg } from "../src/planner.ts";
import { approachAfterSkip, guideTeleport, guidedPlan, joinLiyue, oculusChapters, reference } from "../src/courses.ts";
import { Checkpoints } from "../src/checkpoints.ts";
import { CHENYU_ITEMS, GEO, PILLARS, TOUR, VIDEO, liyueWalks } from "../src/liyueTour.ts";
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
const natlan=data("natlan");
const nat=guidedPlan(plans,"纳塔",natlan);
const inazuma=data("inazuma");
const inaSources=guideSources(data("atlas"),["稻妻"]);
const ina=guidedPlan(inaSources,"稻妻",inazuma);
const sumeru=data("sumeru");
const sumSources=guideSources(data("atlas"),["须弥"]);
const sum=guidedPlan(sumSources,"须弥",sumeru);
const fontaine=data("fontaine");
const fonSources=guideSources(data("atlas"),["枫丹"]);
const fon=guidedPlan(fonSources,"枫丹",fontaine);
const nodkrai=data("nodkrai");
const nodSources=guideSources(data("atlas"),["挪德卡莱"]);
const nod=guidedPlan(nodSources,"挪德卡莱",nodkrai);
const snezhnaya=data("snezhnaya");
const snezSources=guideSources(data("atlas"),["至冬"]);
const snez=guidedPlan(snezSources,"至冬",snezhnaya);
const enkanomiyaGuide=data("enkanomiyaGuide");
const enSources=guideSources(data("enkanomiya"),["渊下宫"]);
const enk=guidedPlan(enSources,"渊下宫",enkanomiyaGuide);


test("Inazuma preserves video pages, skips only empty unresolved chapters, and keeps map 2 identity",()=>{
  assert.equal(inazuma.length,140);
  assert.equal(inazuma.filter(row=>row.stops.length===0).length,9);
  assert.equal(inazuma.reduce((n,row)=>n+row.stops.length,0),784);
  assert.equal(inazuma.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),123);
  assert.equal(inaSources.length,1);
  assert.equal(inaSources[0].mapId,2);
  assert.equal(ina.sections.length,131);
  assert.ok(ina.sections.every(route=>route.points.length>0 && route.mapId===2));
  assert.equal(ina.sections.reduce((n,route)=>n+route.points.length,0),784);
  assert.equal(ina.all.points.length,673);
  assert.equal(new Set(ina.all.points.map(point=>point.id)).size,673);
  assert.equal(inazuma.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),639);
  assert.equal(inazuma.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),111);
  assert.ok(ina.sections.every(route=>route.points.every(point=>point.chapter.bvid && point.script.t>=0)));
});

test("Sumeru keeps all verified source pages and records incomplete bindings explicitly",()=>{
  assert.equal(sumeru.length,113);
  assert.equal(sumeru.filter(row=>row.stops.length===0).length,10);
  assert.equal(sumeru.reduce((n,row)=>n+row.stops.length,0),634);
  assert.equal(sumeru.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),834);
  assert.equal(sumSources.length,1);
  assert.equal(sumSources[0].mapId,2);
  assert.equal(sum.sections.length,103);
  assert.equal(sum.sections.reduce((n,route)=>n+route.points.length,0),634);
  assert.equal(sum.all.points.length,594);
  assert.equal(new Set(sum.all.points.map(point=>point.id)).size,594);
  assert.equal(sumeru.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),265);
  assert.equal(sumeru.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),40);
  assert.ok(sum.sections.every(route=>route.mapId===2 && route.points.every(point=>/^BV(?:1jt4y1n7Rd|1JP411E7fV|1mY4y1Z7Ku|1P24y1A7J4)$/.test(point.chapter.bvid))));
});

test("Fontaine keeps verified video pages and leaves uncertain bindings for manual review",()=>{
  assert.equal(fontaine.length,99);
  assert.equal(fontaine.filter(row=>row.stops.length===0).length,12);
  assert.equal(fontaine.reduce((n,row)=>n+row.stops.length,0),425);
  assert.equal(fontaine.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),633);
  assert.equal(fonSources.length,1);
  assert.equal(fonSources[0].mapId,2);
  assert.equal(fon.sections.length,87);
  assert.equal(fon.sections.reduce((n,route)=>n+route.points.length,0),425);
  assert.equal(fon.all.points.length,330);
  assert.equal(new Set(fon.all.points.map(point=>point.id)).size,330);
  assert.equal(fontaine.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),266);
  assert.equal(fontaine.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),95);
  assert.ok(fon.sections.every(route=>route.mapId===2 && route.points.every(point=>/^BV(?:1Cm4y1n7VS|16z4y137cn|1ww411x7rm|1qH4y1A74y)$/.test(point.chapter.bvid))));
});

test("Nodkrai keeps the verified 7.2 video order and isolates unresolved or repeated candidates",()=>{
  assert.equal(nodkrai.length,16);
  assert.equal(nodkrai.filter(row=>row.stops.length===0).length,1);
  assert.equal(nodkrai.reduce((n,row)=>n+row.stops.length,0),102);
  assert.equal(nodkrai.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),127);
  assert.equal(nodSources.length,1);
  assert.equal(nodSources[0].mapId,2);
  assert.equal(nod.sections.length,15);
  assert.equal(nod.sections.reduce((n,route)=>n+route.points.length,0),102);
  assert.equal(nod.all.points.length,95);
  assert.equal(new Set(nod.all.points.map(point=>point.id)).size,95);
  assert.equal(nodkrai.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),56);
  assert.equal(nodkrai.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),7);
  assert.ok(nod.sections.every(route=>route.mapId===2 && route.points.every(point=>point.chapter.bvid==="BV1qprpBcEZN")));
});

test("Snezhnaya keeps the verified 7.2 page order and excludes unresolved candidates from navigation",()=>{
  assert.equal(snezhnaya.length,19);
  assert.equal(snezhnaya.filter(row=>row.stops.length===0).length,1);
  assert.equal(snezhnaya.reduce((n,row)=>n+row.stops.length,0),91);
  assert.equal(snezhnaya.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),142);
  assert.equal(snezSources.length,1);
  assert.equal(snezSources[0].mapId,2);
  assert.equal(snez.sections.length,18);
  assert.equal(snez.sections.reduce((n,route)=>n+route.points.length,0),91);
  assert.equal(snez.all.points.length,72);
  assert.equal(new Set(snez.all.points.map(point=>point.id)).size,72);
  assert.equal(snezhnaya.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),62);
  assert.equal(snezhnaya.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),19);
  assert.ok(snez.sections.every(route=>route.mapId===2 && route.points.every(point=>point.chapter.bvid==="BV1PyxQ6sEbH")));
});

test("渊下宫 keeps map 7 identity and records duplicated video locations without reusing ledger IDs",()=>{
  assert.equal(enkanomiyaGuide.length,16);
  assert.equal(enkanomiyaGuide.filter(row=>row.stops.length===0).length,2);
  assert.equal(enkanomiyaGuide.reduce((n,row)=>n+row.stops.length,0),84);
  assert.equal(enkanomiyaGuide.reduce((n,row)=>n+(row.unresolved?.length ?? 0),0),104);
  assert.equal(enSources.length,1);
  assert.equal(enSources[0].nation,"渊下宫");
  assert.equal(enSources[0].mapId,7);
  assert.equal(enk.mapId,7);
  assert.equal(enk.sections.length,14);
  assert.ok(enk.sections.every(route=>route.mapId===7 && route.points.length>0));
  assert.equal(enk.sections.reduce((n,route)=>n+route.points.length,0),84);
  assert.equal(enk.all.points.length,81);
  assert.equal(new Set(enk.all.points.map(point=>point.id)).size,81);
  assert.ok(enk.all.points.every(point=>point.id>=70_000_000));
  assert.equal(enkanomiyaGuide.reduce((n,row)=>n+row.stops.filter(stop=>stop.manual).length,0),45);
  assert.equal(enkanomiyaGuide.reduce((n,row)=>n+row.stops.filter(stop=>stop.repeat).length,0),3);
  assert.ok(enk.sections.every(route=>route.points.every(point=>point.chapter.bvid==="BV143411e7Wk")));
});

test("new map-2 guides keep independent numeric checkpoints across reloads",()=>{
  const first=sum.all.points[0];
  const second=sum.all.points[1];
  const legacy=md.all.points[0];
  const ledger=migrate([md.all,sum.all],{
    confirmed:[legacy.id,first.id],
    cursor:{[md.all.id]:legacy.id,[sum.all.id]:first.id},
  });
  assert.deepEqual(new Set(ledger.confirmed),new Set([legacy.id,first.id]));
  const step=resume(sum.all,ledger);
  assert.equal(step.collected.includes(first.id),true);
  assert.equal(step.index,1);
  const advanced=update(sum.all,step,ledger,"collect");
  assert.equal(advanced.ledger.confirmed.includes(second.id),true);
  const restored=resume(sum.all,advanced.ledger);
  assert.equal(restored.collected.includes(second.id),true);
  assert.equal(legacy.id,md.all.points[0].id);
  assert.equal(sum.all.mapId,2);
});

test("direct lookup and the full planner resolve identical guides, including cross-border pins",()=>{
  const quick=guideSources(data("atlas"),["蒙德","璃月","纳塔"]);
  assert.equal(quick.length,3);
  assert.deepEqual(guidedPlan(quick,"蒙德",mon),md);
  assert.deepEqual(joinLiyue(guidedPlan(quick,"璃月",[...mainland,...tea,...eyes])),ly);
  assert.deepEqual(guidedPlan(quick,"纳塔",natlan),nat);
});

test("Natlan keeps the complete 5.0 video order and separates uncertain points for manual confirmation",()=>{
  assert.equal(nat.sections.length,36);
  assert.equal(nat.sections.reduce((n,r)=>n+r.points.length,0),517);
  assert.equal(nat.all.points.length,436);
  const boxes=nat.sections.flatMap(r=>r.points.filter(p=>p.script.no.startsWith("箱 ")).map(p=>Number(p.script.no.slice(2))));
  const fire=nat.sections.flatMap(r=>r.points.filter(p=>p.script.no.startsWith("火神瞳 ")).map(p=>Number(p.script.no.slice(4))));
  assert.deepEqual(boxes.sort((a,b)=>a-b),Array.from({length:409},(_,i)=>i+1));
  assert.deepEqual(fire.sort((a,b)=>a-b),Array.from({length:108},(_,i)=>i+1));
  assert.equal(new Set(nat.sections.flatMap(r=>r.points.map(p=>p.id))).size,517-81);
  for (const route of nat.sections) {
    const local=new Set();
    let last=-1;
    for (const point of route.points) {
      assert.equal(local.has(point.id),false,route.id+" / "+point.script.no);
      local.add(point.id);
      assert.equal(point.chapter.bvid,"BV14Z421L7DN");
      assert.ok(Number.isSafeInteger(point.chapter.part) && point.chapter.part>=2);
      assert.ok(Number.isSafeInteger(point.script.t) && point.script.t>=last);
      last=point.script.t;
      assert.ok(point.script.tip.length<=52,route.id+" / "+point.script.no);
      if (point===route.points[0]) assert.equal(point.script.via?.[0]?.mode,"teleport");
    }
  }
  assert.ok(nat.sections.flatMap(r=>r.points).some(p=>p.script.manual));
  assert.ok(nat.sections.flatMap(r=>r.points).some(p=>!p.script.manual));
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

test("Liyue tours retain each original ID and citation and put all oculi before the Pillars",()=>{
  const quick=guideSources(data("atlas"),["蒙德","璃月"]);
  const video=guidedPlan(quick,"璃月",[...mainland,...tea,...eyes]);
  const markers=quick.find(p=>p.nation==="璃月").all.points;
  const plan=liyueWalks(video,joinLiyue(video),markers);
  const tour=plan.variants.find(r=>r.id===TOUR);
  const original=plan.variants.find(r=>r.id===VIDEO);
  const oculi=plan.variants.find(r=>r.id===GEO);
  const ids=route=>route.points.map(p=>p.id);
  assert.deepEqual(plan.all,ly.all);
  assert.deepEqual(plan.sections,ly.sections);
  assert.deepEqual(original.points,video.all.points);
  assert.deepEqual(ids(oculi),eyes.flatMap(row=>row.stops.map(stop=>stop.id)));
  const discs=Array.from({length:8},(_,i)=>26369+i);
  assert.equal(tour.points.length,1600);
  assert.deepEqual(new Set(ids(tour)),new Set([...ids(ly.all),...discs]));
  for (const id of discs) {
    const p=tour.points.find(p=>p.id===id), m=markers.find(p=>p.id===id);
    assert.deepEqual([p.x,p.y,p.layer],[m.x,m.y,m.layer]);
    assert.equal(p.script.manual,true);
    assert.equal(p.script.field,"collect");
    assert.equal(p.script.t,undefined);
    assert.equal(p.chapter.bvid,undefined);
  }
  const pillars=tour.points.findIndex(p=>p.sectionId===PILLARS);
  assert.equal(tour.points[pillars-1].sectionId,ly.id+":ly-box-88");
  assert.equal(tour.points[pillars+11].sectionId,ly.id+":ly-box-89");
  assert.deepEqual(tour.points.slice(pillars,pillars+11).map(p=>p.script.no),
    Array.from({length:11},(_,i)=>"箱 "+(954+i)));
  const before=tour.points.slice(0,pillars).filter(p=>p.category==="oculus");
  assert.equal(before.length,131);
  assert.equal(before.filter(p=>p.script.joined).length,33);
  for (const p of before) {
    const source=oculi.points.find(q=>q.id===p.id);
    assert.deepEqual([p.script.no,p.script.t,p.chapter.bvid,p.chapter.part],
      [source.script.no,source.script.t,source.chapter.bvid,source.chapter.part]);
  }
  const full=plans.find(p=>p.kind==="mixed" && p.nation==="璃月");
  assert.deepEqual(liyueWalks(guidedPlan(plans,"璃月",[...mainland,...tea,...eyes]),ly,full.all.points).variants,
    plan.variants);
});

test("the shared island flight and stone cranes survive skips without changing standalone chapters",()=>{
  const video=guidedPlan(plans,"璃月",[...mainland,...tea,...eyes]);
  const markers=plans.find(p=>p.kind==="mixed" && p.nation==="璃月").all.points;
  const tour=liyueWalks(video,ly,markers).variants.find(r=>r.id===TOUR);
  const at=id=>tour.points.findIndex(p=>p.id===id);
  const island=approachAfterSkip(tour,at(1692),at(6451),new Set([6451]));
  assert.ok(island.points[at(1692)].script.via.some(v=>v.name==="小岛风车"));
  assert.deepEqual(tour.points.slice(at(2014),at(2705)+1).map(p=>p.id),[2014,222,219,218,2705]);
  const crane=video.all.points.find(p=>p.id===222);
  const detour=approachAfterSkip(tour,at(222),at(23294),new Set([23294,2015,2016,2014]));
  assert.deepEqual(detour.points[at(222)].script.via.map(v=>v.name),crane.script.via.map(v=>v.name));
  assert.equal(tour.points[at(222)].script.via.length,0);
  assert.equal(tour.points[at(2705)].script.via[0].mode,"teleport");
  for (const item of CHENYU_ITEMS) {
    assert.ok(at(item.id)>=0);
    assert.ok(item.needed.every(id=>at(id)>at(item.id)));
  }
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

test("the map-2 landing correction preserves the public pin and excludes other maps",()=>{
  const warp={x:-1860.5,y:1155.5,mode:"teleport",name:"锚点",tip:"传送"};
  const adjusted=guideTeleport(warp,2);
  assert.deepEqual([adjusted.x,adjusted.y],[-1870,1129]);
  assert.deepEqual(adjusted.warpPin,{x:warp.x,y:warp.y});
  assert.equal(guideTeleport(adjusted,2),adjusted);
  for (const mapId of [7,9]) assert.equal(guideTeleport(warp,mapId),warp);
  const walk={...warp,mode:"walk"};
  assert.equal(guideTeleport(walk,2),walk);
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
