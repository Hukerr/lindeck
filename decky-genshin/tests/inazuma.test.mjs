import test from "node:test";
import assert from "node:assert/strict";
import { addWalks, maps, extra } from "./inazuma.mjs";
import { inazumaTips } from "../src/inazumaTips.ts";
import { inazumaReview, savedPrerequisites, savedReturns, savedSupplies, sealGroups, supplies } from "../src/inazumaProgress.ts";
import { migrate, resume, update } from "../src/journey.ts";

const [surface,depths]=maps();
const ids=r=>Array.from(r.points,p=>p.id);
const xy=p=>[p.x,p.y];

for (const [context,more,count,stages,optional,old,lower,checks] of [
  [surface,extra.islands,1008,113,"crates",673,103,39],
  [depths,extra.depths,340,38,"seals",81,22,28],
]) {
  const {source,original,plan,map,main,route}=context;
  test(plan.nation+" covers the base map once and isolates helpers, optional targets and the video",()=>{
    assert.equal(plan.all,original.all);
    assert.equal(plan.sections,original.sections);
    assert.equal(more.mapVersion,map.mapVersion);
    assert.equal(more.mapId,source.mapId);
    assert.equal(new Set(ids(main)).size,count);
    assert.equal(main.points.length,count);
    assert.equal(main.points.filter(p=>p.script.field==="check").length,checks);
    assert.equal(main.points.filter(p=>p.layer).length,lower);
    assert.equal(new Set(main.points.map(p=>p.sectionId)).size,stages);
    assert.deepEqual(new Set(ids(main)),new Set(ids(source.all)));
    assert.deepEqual(new Set(ids(route(optional))),new Set(more.points.map(p=>p[0])));
    const video=new Set(ids(original.all));
    assert.equal(video.size,old);
    const added=ids(main).filter(id=>!video.has(id));
    assert.equal(added.length,count-old);
    assert.deepEqual(ids(route("added")),added);
    const all=main.points.concat(route(optional).points);
    const targets=new Set(all.map(p=>p.id));
    assert.equal(targets.size,count+more.points.length);
    assert.ok(more.references.every(([id])=>!targets.has(id)));
    assert.ok(source.anchors.every(p=>!targets.has(p.id)));
    const positions=new Map([...map.points,...more.points].map(([id,x,y])=>[id,[x,y]]));
    for (const p of all) {
      assert.deepEqual(xy(p),positions.get(p.id));
      assert.equal(p.id>=70_000_000,source.mapId===7);
      assert.ok(p.tip && !p.tip.includes("undefined"));
      assert.equal(p.script.manual,true);
      const check=p.script.relatedId || p.name==="幻影" || p.name.startsWith("封锁点") ||
        [14599,91887,14144,14145,70023429].includes(p.id);
      assert.equal(p.script.field,check ? "check" : "collect");
      if (p.script.relatedId) {
        assert.ok(targets.has(p.script.relatedId));
        assert.notEqual(p.id,p.script.relatedId);
      }
      assert.equal(p.chapter.bvid,undefined);
      assert.equal(p.script.t,undefined);
    }
  });

  test(plan.nation+" rebuilds every projection's entry without turning entrances into rewards",()=>{
    const refs=new Set(more.references.map(([,x,y])=>x+","+y));
    for (const r of plan.variants) {
      assert.equal(r.mapId,source.mapId);
      assert.equal(new Set(ids(r)).size,r.points.length);
      assert.equal(r.start.id,r.points[0].anchor.id);
      for (const [i,p] of r.points.entries()) {
        const via=p.script.via, prev=r.points[i-1];
        if (prev?.sectionId===p.sectionId) {
          assert.equal(via.length,0);
          if (r===main) assert.ok(Math.hypot(p.x-prev.x,p.y-prev.y)<215,p.chapter.name);
          continue;
        }
        assert.equal(via[0].mode,"teleport");
        assert.deepEqual(xy(via[0]),xy(p.anchor));
        for (const step of via.slice(1)) {
          assert.equal(step.manual,true);
          assert.equal(step.mode,"walk");
          if (step.name==="盗宝团笔记") {
            assert.deepEqual(xy(step),xy(surface.main.points.find(q=>q.id===17535)));
            assert.deepEqual([...step.neededFor],[16388]);
            assert.ok(r.points.some(q=>q.id===16388 && q.sectionId===p.sectionId));
          } else {
            assert.ok(refs.has(xy(step).join(",")));
            assert.deepEqual([...step.neededFor],ids(r).filter((_,j)=>r.points[j].sectionId===p.sectionId));
          }
        }
      }
    }
    assert.throws(()=>addWalks(original,{...source,mapId:9}),/地图不符/);
    assert.throws(()=>addWalks(original,{...source,all:{points:source.all.points.slice(1)}}),/目标重复或缺失/);
  });

  test(plan.nation+" survives repeated resumes, then reviews only genuinely pending stops",()=>{
    const choices=[plan.all,...plan.variants];
    let log=migrate(choices),step=resume(main,log);
    for (let i=0;i<count;i++) {
      assert.equal(step.index,i);
      ({ledger:log,progress:step}=update(main,step,log,i%5 ? "collect" : "visit",false,"quest"));
      if (i%60===59) {
        log=migrate(choices,structuredClone(log));
        step=resume(main,log);
      }
    }
    assert.equal(step.visited.length,Math.ceil(count/5));
    assert.equal(step.visited.length+step.collected.length,count);
    assert.equal(resume(route(optional),log).collected.length,0);
    step=resume(main,log,true);
    while (step.reviewing) {
      assert.ok(log.visited.includes(main.points[step.index].id));
      ({ledger:log,progress:step}=update(main,step,log,"collect"));
    }
    assert.equal(step.collected.length,count);
    assert.equal(log.reasons,undefined);
    assert.equal(resume(plan.all,log).collected.length,old);
  });
}

test("Ritou first and the six island walks concatenate exactly to the main walk",()=>{
  const {main,plan,route}=surface;
  const islands=Array.from(plan.variants).filter(r=>r.id.startsWith(plan.id+":island:"));
  assert.deepEqual(islands.map(r=>r.area),["鸣神岛","神无冢","八酝岛","海祇岛","清籁岛","鹤观"]);
  assert.deepEqual(islands.map(r=>r.points.length),[209,151,135,134,147,232]);
  assert.deepEqual(islands.flatMap(ids),ids(main));
  assert.equal(main.start.id,12740);
  assert.match(main.start.name,/离岛.*七天神像/);
  assert.equal(main.points[0].id,12843);
  assert.match(main.points[0].tip,/勘定奉行.*屋脊/);
  for (const [suffix,total] of [["oculi",181],["shrines",10],["music",8],["remarkable",46],["crates",127]]) {
    const r=route(suffix);
    assert.equal(r.points.length,total);
    if (suffix!=="crates") assert.deepEqual(ids(r),ids(main).filter((_,i)=>main.points[i].name===r.area));
    if (suffix!=="crates") assert.ok(ids(r).every(id=>inazumaTips[id]));
  }
  assert.equal(inazumaReview(route("remarkable").points[0]),"day");
  assert.equal(inazumaReview(route("shrines").points[0]),"key");
  assert.equal(inazumaReview(main.points.find(p=>p.id===12762)),"barrier");
  assert.deepEqual(savedPrerequisites(["permit","lens","lens","cycle","unverified",null]),["permit","lens","cycle"]);
  assert.deepEqual(savedPrerequisites("permit"),[]);
});

test("bookkeeping never points to an unrelated lock or claims an earlier reward",()=>{
  const items=supplies.flatMap(g=>g.items.map(([id])=>id));
  assert.equal(supplies.length,12);
  assert.equal(items.length,25);
  assert.equal(new Set(items).size,25);
  for (const {items,uses} of supplies) {
    const map=items[0][0]>=70_000_000 ? depths : surface;
    const positions=ids(map.main);
    for (const [source] of items) {
      assert.ok(positions.includes(source));
      for (const gate of uses) {
        if (gate===19410) continue; // Start Una's daily visits before collecting Kito's sachet.
        assert.ok(positions.indexOf(source)<positions.indexOf(gate),source+" before "+gate);
        assert.equal(inazumaReview(map.main.points[positions.indexOf(gate)]),"key");
      }
    }
  }
  assert.deepEqual(savedSupplies([13755,13755,null,12843,"12227",{},-1]),[13755]);
  assert.deepEqual(savedSupplies("13755"),[]);
  const mark={route:surface.main.id,id:13760};
  assert.deepEqual(savedReturns([null,mark,mark,{...mark,id:"13760"},{...mark,route:"guide:璃月:complete"}]),[mark]);
  assert.deepEqual(savedReturns({}),[]);
  assert.equal(savedReturns(Array.from({length:300},(_,id)=>({...mark,id}))).length,256);
});

test("the 19 independent groups cover all 59 seals in the specified phases",()=>{
  const seals=depths.route("seals");
  const day=sealGroups.flatMap(g=>g.day);
  const night=sealGroups.flatMap(g=>g.night);
  assert.equal(new Set(sealGroups.map(g=>g.reward)).size,19);
  assert.equal(night.length,45);
  assert.deepEqual(day.slice().sort(),[70022235,70022238,70022244,70022250,70022259,70022260,70022262,
    70022266,70022273,70022277,70022284,70022293,70022750,70022754]);
  assert.deepEqual([...day,...night].sort(),ids(seals).sort());
  for (const {reward,day,night} of sealGroups) {
    const chest=depths.main.points.find(p=>p.id===reward);
    assert.equal(chest.script.field,"collect");
    assert.equal(inazumaReview(chest),"key");
    const group=seals.points.filter(p=>day.includes(p.id)||night.includes(p.id));
    assert.equal(new Set(group.map(p=>p.sectionId)).size,1);
    assert.equal(group[0].sectionId,chest.sectionId);
    for (const [phase,keys] of [["白夜",day],["常夜",night]]) {
      const labels=keys.map(id=>{
        const pin=group.find(p=>p.id===id);
        assert.ok(pin.tip.startsWith("切"+phase));
        assert.equal(pin.script.field,"check");
        return pin.name.at(-1);
      });
      if (keys.length) assert.ok(chest.tip.includes(phase+labels.join("、")));
    }
  }
});

test("linked puzzles, multi-day requests and apparitions are visited in prerequisite order",()=>{
  const order=(main,list)=>{
    const positions=list.map(id=>ids(main).indexOf(id));
    assert.ok(positions.every((n,i)=>n>=0 && (!i || n>positions[i-1])),list.join(" → "));
  };
  order(surface.main,[13793,14025,13858,12322,13794,12827]);
  order(surface.main,[13393,13394,13289,13391,14030,14199]);
  order(surface.main,[13755,13690,12227,13760,12923]);
  order(surface.main,[15694,13528,14189,12946,13243,12948,13506,12876]);
  order(surface.main,[14512,14545,14546]);
  order(surface.main,[14599,14029,91887,14144,14145,13885]);
  order(surface.main,[16388,16379,16327,16324,17537,17535]);
  order(surface.main,[17360,16366]);
  order(surface.main,[16408,16136,16801]);
  order(surface.main,[17230,47781,17348,17369,15846]);
  order(surface.main,[17371,17370,17372]);
  order(surface.main,[19216,19215,19214,19219,19256]);
  order(surface.main,[19247,19248,19249,19245,19246,19244,19321,19257]);
  order(depths.main,[70021754,70022904,70022739,70022854,70022928]);
  order(depths.main,[70022304,70022305,70023179]);
  order(depths.main,[70023182,70021737]);
  order(depths.main,[70022356,70021651]);
  order(depths.main,[70021637,70021734,70021595]);
  for (const {main} of [surface,depths]) {
    for (const p of main.points) if (p.script.relatedId) order(main,[p.id,p.script.relatedId]);
  }
  const approach=surface.main.points.find(p=>p.id===12744).script.via;
  assert.deepEqual(Array.from(approach.slice(1),v=>v.name),["浪船锚点","洞口"]);
  order(surface.main,[16444,17357,17358]); // same spot, three rewards
  const ghosts=surface.main.points.filter(p=>p.name==="幻影");
  assert.equal(ghosts.length,13);
  assert.ok(ghosts.every(p=>inazumaTips[p.id] && p.script.field==="check"));
  assert.equal(surface.main.points.at(-1).id,19404);
  assert.equal(ghosts[0].id,19410);
  assert.equal(ghosts.at(-1).id,19404);
  assert.equal(inazumaReview(ghosts[0]),"day");
  assert.equal(inazumaReview(ghosts[1]),"day");
  assert.equal(inazumaReview(ghosts.at(-1)),"quest");
  order(surface.main,[19410,23044,19405,19411,19407,19406,19409,19562,19414,19561,19413,19559,19412,19558,19408,19560,19404]);
  const children=depths.main.points.filter(p=>p.chapter.name.includes("太阳之子"));
  assert.equal(children.length,7);
  assert.ok(children.every(p=>p.name==="幻影" && inazumaTips[p.id]));
  order(depths.main,[70023179,...children.map(p=>p.id)]);
  order(depths.main,[70023185,70024435,70024436,70024437,70024438,70024434]);
  for (const [map,refCount] of [[extra.islands,246],[extra.depths,77]]) {
    assert.equal(new Set(map.references.map(([id])=>id)).size,refCount);
  }
});

test("Enkanomiya matches the five sigil types to seals but never marks them together",()=>{
  const {main,route}=depths;
  assert.match(main.points[0].script.via[0].tip,/止水之潘/);
  const keys=route("keys"),seals=route("seals");
  for (const r of [keys,seals]) {
    assert.equal(r.points.length,59);
    assert.deepEqual([..."ⅠⅡⅢⅣⅤ"].map(t=>r.points.filter(p=>p.name.endsWith(t)).length),[16,9,8,14,12]);
  }
  assert.ok(ids(keys).every(id=>inazumaTips[id]));
  assert.ok(seals.points.every(p=>p.tip.includes("键纹"+p.name.at(-1))));
  const normal=keys.points.find(p=>p.id===70021637),mirror=keys.points.find(p=>p.id===70021595);
  assert.ok(Math.hypot(normal.x-mirror.x,normal.y-mirror.y)<1);
  assert.notEqual(normal.sectionId,mirror.sectionId);
  assert.match(mirror.tip,/镜子/);
  assert.equal(inazumaReview(mirror),"quest");
  assert.equal(inazumaReview(keys.points.find(p=>p.id===70021623)),"cycle");
  const log=migrate([main,keys,seals],{confirmed:[normal.id]});
  assert.deepEqual(resume(keys,log).collected,[normal.id]);
  assert.equal(resume(seals,log).collected.length,0);
});
