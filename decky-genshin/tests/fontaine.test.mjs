import test from "node:test";
import assert from "node:assert/strict";
import { both,extra } from "./fontaine.mjs";
import { returnDirection,returnPath,sidePath } from "../src/returnPath.ts";
import { earlierLocations,fontaineStages } from "../src/fontaineStages.ts";
import { fontaineTips } from "../src/fontaineTips.ts";
import { abilityAt,abilityPath } from "../src/fontaineAbilities.ts";
import { gates,gateGroups,fontaineDeparture,fontaineReview,savedFontaine } from "../src/fontaineProgress.ts";
import { needs,seaOffset,isFontaineCheck,otters,cores,buoys,treasureMaps } from "../src/fontaineLinks.ts";

const [land,sea]=both(), worlds=[land,sea];
const views=d=>d===sea ? [d.main,...d.plan.variants] : d.plan.variants;
const ids=r=>Array.from(r.points,p=>p.id);
const xy=p=>[p.x,p.y];
const unique=d=>[d.main,d.route("stashes"),d.route("crates")].filter(Boolean).flatMap(r=>r.points);
const pins=worlds.flatMap(unique);

test("the two maps partition the independent pins and keep every old Fontaine ID",()=>{
  assert.equal(land.plan.all,land.old.all);
  assert.equal(land.plan.sections,land.old.sections);
  assert.equal(land.main.start.id,50033);
  assert.equal(sea.main.start.id,seaOffset+68599);
  assert.equal(fontaineStages.length,291);
  assert.deepEqual(worlds.map(d=>views(d).length),[30,12]);
  assert.deepEqual(worlds.map(d=>d.main.points.length),[1167,176]);
  assert.deepEqual(worlds.map(d=>new Set(d.main.points.map(p=>p.sectionId)).size),[249,30]);
  assert.deepEqual(worlds.map(d=>d.route("oculi").points.length),[225,46]);
  assert.deepEqual(worlds.map(d=>d.route("shrines").points.length),[8,2]);
  assert.deepEqual(worlds.map(d=>unique(d).length),[1533,226]);
  assert.deepEqual(worlds.map(d=>d.plan.anchors.length),[100,17]);
  assert.equal(new Set(pins.map(p=>p.id)).size,1759);
  assert.equal(pins.filter(p=>p.script.field==="check").length,68);
  const old=new Set(ids(land.old.all));
  assert.equal(old.size,330);
  assert.deepEqual(ids(land.route("added")),ids(land.main).filter(id=>!old.has(id)));
  assert.equal(land.route("added").points.length,837);
  for(const d of worlds) {
    const zones=views(d).filter(r=>r.id.startsWith(d.plan.id+":zone:"));
    // Treasure charts and the post-quest return to Janus deliberately revisit
    // an earlier region. Each region keeps its own subsequence.
    assert.deepEqual(Array.from(zones).flatMap(ids).sort(),ids(d.main).sort());
    for(const zone of zones) {
      assert.deepEqual(ids(zone),ids(d.main).filter((_,i)=>d.main.points[i].area===zone.area));
      for(const [i,p] of zone.points.entries()) {
        if(d.main.points[d.main.points.indexOf(p)-1]!==zone.points[i-1])
          assert.equal(p.script.via[0].mode,"teleport");
      }
    }
    assert.equal(d.plan.mapId,d===sea ? 34 : 2);
    for(const id of [...d.plan.references.keys(),...d.plan.anchors.map(p=>p.id),...unique(d).map(p=>p.id)])
      assert.equal(id>=seaOffset,d===sea);
  }
});

test("every filtered start, cave, warp and portal can be reconstructed from the end of every leg",()=>{
  let count=0;
  for(const d of worlds) {
    const byId=new Map(unique(d).map(t=>[t.id,t]));
    const offset=d===sea ? seaOffset : 0;
    for(const r of views(d)) {
      assert.equal(new Set(ids(r)).size,r.points.length);
      assert.equal(r.mapId,d.plan.mapId);
      for(const [i,p] of r.points.entries()) {
        const {script:s}=p;
        assert.equal(s.no,byId.get(p.id).script.no);
        assert.equal(s.tip,fontaineTips[p.id-offset]);
        assert.equal(s.tip,p.tip);
        assert.ok(s.manual && s.tip.length>=4 && !/[{}]/.test(s.tip));
        assert.equal(s.field,isFontaineCheck(p.id) ? "check" : "collect");
        assert.equal(!!s.via.length,r.points[i-1]?.sectionId!==p.sectionId);
        const path=returnPath(r,i,s.via.length,d.plan);
        const [warp,...doors]=s.entrance.split("/").map(x=>Number(x)+offset);
        assert.equal(warp,p.anchor.id);
        assert.equal(path.view.mapId,r.mapId);
        assert.equal(path.steps[0].mode,"teleport");
        assert.equal(path.steps[0].name,p.anchor.name);
        assert.equal(path.steps.length,doors.length+2);
        assert.deepEqual(xy(path.steps[0]),xy(p.anchor));
        for(const [n,id] of doors.entries()) {
          const step=path.steps[n+1];
          assert.deepEqual(xy(step),xy(byId.get(id) ?? d.plan.references.get(id)));
          assert.equal(step.mode,id===55917 ? "portal" : "walk");
          assert.ok(step.manual);
        }
        assert.deepEqual(xy(path.steps.at(-1)),xy(p));
        count++;
      }
    }
  }
  assert.equal(count,4709);
  const anchor=(r,id)=>land.route(r).points.find(p=>p.id===id).anchor.id;
  assert.equal(anchor("buoys",52200),50065);
  assert.equal(anchor("added",54192),53867);
  assert.equal(anchor("tuning",56277),55773);
  assert.equal(anchor("tuning",56272),55772);
  assert.equal(anchor("oculi",55840),55778);
});

test("a grouped reward has all prerequisites on its own main map, including stash and interchangeable shelf options",()=>{
  const seen=new Set();
  let options=0,shelves=0;
  for(const d of worlds) {
    const order=ids(d.main);
    for(const p of unique(d)) {
      const need=needs.get(p.id);
      if(!need) continue;
      seen.add(p.id);
      const indices=need.ids.map(id=>order.indexOf(id));
      assert.ok(indices.every(i=>i>=0));
      options+=indices.length;
      if(need.one) {
        assert.equal(indices.length,8);
        assert.equal(p.name,"书柜");
        shelves++;
      }
      const end=order.indexOf(p.id);
      if(end!==-1) assert.ok(need.one ? indices.some(i=>i<end) : indices.every(i=>i<end),String(p.id));
    }
  }
  assert.equal(seen.size,needs.size);
  assert.deepEqual([needs.size,options,shelves],[95,235,8]);
  for(const [key,required,last] of [["otters",otters,[50284]],["cores",cores,[50258,50259]],["buoys",buoys,[52201,58180]]]) {
    const walk=ids(land.route(key));
    assert.deepEqual(new Set(walk.slice(0,7)),new Set(required));
    assert.deepEqual(walk.slice(7),last);
  }
  const charts=ids(land.route("maps"));
  for(const [a,b] of treasureMaps) assert.ok(charts.indexOf(a)>=0 && charts.indexOf(a)<charts.indexOf(b));
  assert.deepEqual(ids(land.route("corridor")),[50335,50341,50340,50339,50334,50329,50161]);
  const wreck=land.main.points.find(p=>p.id===55917);
  assert.equal(wreck.script.entrance,"55781/55810/55917");
  assert.equal(wreck.script.via.at(-1).mode,"portal");
  assert.equal(returnDirection(...wreck.script.via.slice(1)),"穿过池底漩涡");
  for(const id of [68613,68614]) {
    const entrance=sea.plan.entrances.get(seaOffset+id);
    assert.equal(entrance[1].mode,"walk");
    assert.equal(entrance[1].name,"入宫传送门");
    assert.equal(entrance[2].mode,"portal");
    assert.equal(returnDirection(entrance[1],entrance[2]),"穿门进入黄金宫殿");
  }
  assert.deepEqual(needs.get(58466).ids,[56274]);
  assert.deepEqual(needs.get(58577).ids,[55810]);
});

test("quest terrain has twelve alternative locations but one ledger identity and a consistent layer",()=>{
  const after=land.plan.variants;
  assert.equal(land.plan.terrain([]),after);
  for(const key of ["tower","lab"]) {
    const before=land.plan.terrain([key]);
    const affected=new Set();
    for(const [n,r] of before.entries()) {
      assert.deepEqual(ids(r),ids(after[n]));
      for(const [i,p] of r.points.entries()) {
        const old=after[n].points[i];
        if(p.chapter.gate!==key) {assert.equal(old,p);continue;}
        assert.notDeepEqual(xy(p),xy(old));
        assert.equal(p.script.no,old.script.no);
        assert.equal(p.script.tip,fontaineTips[earlierLocations[p.id]]);
        assert.equal(old.tip,fontaineTips[p.id]);
        assert.equal(fontaineReview(p),"terrain");
        if(p.id===56337 || p.id===56338) assert.deepEqual([p.layer,old.layer],[0,2]);
        assert.notEqual(fontaineDeparture(p,[],[key]),fontaineDeparture(old,[],[]));
        affected.add(p.id);
      }
    }
    assert.equal(affected.size,6);
  }
  const applied=new Set(pins.map(p=>p.chapter.gate).filter(k=>k && k!=="tower" && k!=="lab"));
  assert.deepEqual(applied,new Set(Object.keys(gates)));
  assert.deepEqual(gateGroups.flatMap(g=>g.keys).sort(),Object.keys(gates).sort());
  assert.deepEqual(savedFontaine(["oldsea","machine0","machine6","mineral6","mineral7","tower","dive","oldsea",null,{}]),
    ["oldsea","machine0","mineral6","dive"]);
  assert.equal(fontaineReview(pins.find(p=>p.id===52152)),"coop");
  assert.equal(fontaineReview(pins.find(p=>p.id===50309)),"day");
});

test("ability directions are same-map, same-floor round trips, with a separate interaction on dry land",()=>{
  let actions=0,sources=0,devices=0;
  const skills=new Set();
  for(const d of worlds) {
    const atlas=d===land ? extra.mainland : extra.sea;
    const floors=new Map(atlas.floors.flatMap(([group,id,,,pins])=>pins.map(p=>[p,[group,id]])));
    for(const r of [d.main,d.route("stashes"),d.route("crates")].filter(Boolean)) {
      for(const [index,p] of r.points.entries()) {
        const list=abilityAt(p.id);
        if(list.length) actions++;
        for(const s of list) {
          skills.add(s.name);
          if(!s.source) continue;
          const a=d.plan.references.get(s.source);
          assert.equal(a.layer,p.layer);
          assert.deepEqual(floors.get(p.id),floors.get(s.source));
          assert.ok(Math.hypot(p.x-a.x,p.y-a.y)<=92);
          const original=returnPath(r,index,p.script.via.length,d.plan);
          const path=abilityPath(d.plan,p,original,s.source,sidePath);
          assert.equal(path.trip,"ability");
          assert.equal(path.end,2);
          assert.deepEqual(path.steps.map(xy),[xy(p),xy(a),xy(p)]);
          assert.equal(abilityPath(d.plan,p,original,-1,sidePath),undefined);
          assert.equal(abilityPath(sea.plan,p,original,s.source,sidePath),undefined);
          if(!p.layer) {
            assert.match(path.steps[1].tip,/生态研究装置/);
            assert.doesNotMatch(path.steps[1].tip,/水下普攻/);
            devices++;
          } else assert.match(path.steps[1].tip,/水下普攻/);
          sources++;
        }
      }
    }
  }
  assert.deepEqual([actions,sources,devices,skills.size],[160,100,2,5]);
});
