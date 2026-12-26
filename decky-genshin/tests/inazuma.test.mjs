import test from "node:test";
import assert from "node:assert/strict";
import { addWalks, maps, extra } from "./inazuma.mjs";
import { inazumaTips } from "../src/inazumaTips.ts";
import { books, departureHint, earlierVisit, followUps, inazumaReview, savedPrerequisites, savedReturns, savedSupplies, sealGroups, sealNeeds, sealPhase, supplies } from "../src/inazumaProgress.ts";
import { savedVisits, visitAt, visits } from "../src/inazumaVisits.ts";
import { migrate, resume, update } from "../src/journey.ts";

const [surface,depths]=maps();
const ids=r=>Array.from(r.points,p=>p.id);
const xy=p=>[p.x,p.y];

for (const [context,more,count,stages,optional,old,lower,checks] of [
  [surface,extra.islands,1008,114,"crates",673,121,81],
  [depths,extra.depths,340,39,"seals",81,42,36],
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
        [13772,14518,14599,91887,14144,14146,14145,17272,70023429,70023134,70022358].includes(p.id);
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
          } else if (step.name==="岸边立方") {
            assert.equal(r.id,route("added").id);
            assert.equal(p.id,16779);
            assert.deepEqual(xy(step),xy(surface.main.points.find(q=>q.id===14186)));
            assert.deepEqual([...step.neededFor],[16779]);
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

test("cubes, Seelies and associated rewards keep their own marker identities",()=>{
  const cubes=surface.main.points.filter(p=>p.name==="机关立方");
  assert.equal(cubes.length,53);
  assert.ok(cubes.every(p=>inazumaTips[p.id]));
  const fairies=depths.main.points.filter(p=>p.name==="指引仙灵");
  assert.equal(fairies.length,39);
  assert.ok(fairies.every(p=>inazumaTips[p.id]));
  const linked=[
    [16779,14186],[19256,19241,19236,19237],[18594,18748,18745,18746,18747],
    [13758,13784,13777,13776],[70026451,70022312,70022311],
    [70021735,70022301,70022299,70022300],[70024380,70022302,70022303],
    [70021698,70022304,70022305],
  ];
  for(const [reward,...sources] of linked) {
    const {main}=reward>=70_000_000 ? depths : surface;
    const linkedIds=main.points.filter(p=>p.script.relatedId===reward).map(p=>p.id);
    assert.deepEqual(new Set(linkedIds),new Set(sources));
    assert.equal(main.points.find(p=>p.id===reward).script.field,"collect");
  }
  assert.ok(visitAt(17740).ids.includes(17618));
  for (const {at,source} of followUps) {
    const main=source>=70_000_000 ? depths.main : surface.main;
    assert.ok(ids(main).includes(source));
    for (const id of at) {
      assert.ok(ids(main).includes(id) && source!==id);
      assert.equal(earlierVisit(id).source,source);
    }
  }
});

test("bookkeeping never points to an unrelated lock or claims an earlier reward",()=>{
  const items=supplies.flatMap(g=>g.items.map(([id])=>id));
  assert.equal(supplies.length,13);
  assert.equal(items.length,28);
  assert.equal(new Set(items).size,28);
  for (const {items,uses} of supplies) {
    const map=items[0][0]>=70_000_000 ? depths : surface;
    const positions=ids(map.main);
    for (const [source] of items) {
      assert.ok(positions.includes(source));
      for (const gate of uses) {
        if (gate===19410) continue; // Start Una's daily visits before collecting Kito's sachet.
        assert.ok(positions.indexOf(source)<positions.indexOf(gate),source+" before "+gate);
        assert.equal(inazumaReview(map.main.points[positions.indexOf(gate)]),[70023179,70023177].includes(gate) ? "quest" : "key");
      }
    }
  }
  assert.deepEqual(savedSupplies([13755,13755,null,12843,"12227",{},-1]),[13755]);
  assert.deepEqual(savedSupplies("13755"),[]);
  const mark={route:surface.main.id,id:13760};
  assert.deepEqual(savedReturns([null,mark,mark,{...mark,id:"13760"},{...mark,route:"guide:璃月:complete"}]),[mark]);
  assert.deepEqual(savedReturns({}),[]);
  const cross={...mark,route:surface.main.id.replace(":complete",":added")};
  assert.deepEqual(savedReturns([null,{...mark,id:-5},mark,cross]),[mark]);
  assert.deepEqual(savedReturns([cross,mark]),[cross]);
});

test("every marker has a custom cue or a seal-group instruction, including all floating crates",()=>{
  const points=[...surface.main.points,...surface.route("crates").points,...depths.main.points,...depths.route("seals").points];
  const generated=new Set(sealGroups.flatMap(g=>[g.reward,...g.day,...g.night]));
  const hand=points.filter(p=>!generated.has(p.id));
  assert.equal(hand.length,1456);
  assert.deepEqual(new Set(Object.keys(inazumaTips).map(Number)),new Set(hand.map(p=>p.id)));
  for (const p of hand) assert.ok(p.tip.startsWith(inazumaTips[p.id]),String(p.id));
  const byId=new Map(points.map(p=>[p.id,p]));
  for(const id of [70021606,70022742,70023430,70023431,70021737,70021653,70021687,12841])
    assert.equal(byId.get(id).layer,1);
  assert.equal(byId.get(12848).layer,2);
  assert.equal(byId.get(14518).script.field,"check");
  assert.match(byId.get(17317).tip,/半路.*补/);
});

test("first-time instructions survive island and collectible projections without becoming a quest gate",()=>{
  const byId=(r,id)=>r.points.find(p=>p.id===id);
  const lower=byId(depths.main,70023262);
  const waterfall=byId(depths.main,70022343);
  assert.notEqual(waterfall.sectionId,lower.sectionId);
  assert.equal(lower.layer,1);
  assert.equal(lower.script.via[1].name,"洞口");
  assert.notDeepEqual(xy(lower.script.via[1]),xy(waterfall.script.via[1]));
  assert.equal(byId(depths.main,70021687).script.no,"精致箱 25");
  assert.equal(byId(depths.route("keys"),70021653).script.no,"键纹Ⅰ 15");
  assert.match(byId(depths.main,70021737).tip,/关近闸.*关远闸.*常夜/);
  assert.match(byId(depths.main,70022358).tip,/冰碑/);
  for (const [route,id,flag,words] of [
    [surface.main,12890,"furnace",/崩炮/],
    [surface.route("island:鹤观"),19405,"fog",/雾海纪行/],
    [depths.main,70021753,"cycle",/白夜与常夜/],
    [depths.route("seals"),70022251,"cycle",/大日御舆/],
    [depths.route("keys"),70021595,"mirror",/五本书/],
    [depths.main,70023177,"children",/神舆之辔/],
  ]) {
    const pin=byId(route,id);
    assert.match(departureHint(pin,[]),words);
    assert.equal(departureHint(pin,[flag]),undefined);
  }
  const high=byId(surface.main,13365);
  assert.match(departureHint(high,[]),/留念镜.*37/);
  assert.match(departureHint(high,["lens","seed17"]),/37/);
  assert.equal(departureHint(high,["lens","seed37"]),undefined);
  const araumi=byId(surface.main,14030);
  assert.match(departureHint(araumi,[]),/留念镜/);
  assert.match(departureHint(araumi,["lens"]),/17/);
  assert.equal(departureHint(araumi,["lens","seed37"]),undefined);
  assert.equal(departureHint(surface.original.all.points[0],[]),undefined);
  assert.equal(books.length,5);
  const keys=books.map(b=>b.key);
  assert.deepEqual(savedPrerequisites([...keys,...keys,null]),keys);
  for (const b of books) for (const id of b.ids)
    assert.ok(ids(depths.main).indexOf(id)>=0 && ids(depths.main).indexOf(id)<ids(depths.main).indexOf(70021734));
});

test("multi-day records only accept explicit, bounded steps and cannot conflate separate rewards",()=>{
  assert.equal(visits.length,11);
  const all=visits.flatMap(v=>v.ids);
  assert.equal(new Set(all).size,all.length);
  for (const v of visits) for (const id of v.ids) {
    assert.ok(ids(surface.main).includes(id));
    assert.equal(visitAt(id),v);
    if (!v.reminderOnly) assert.equal(inazumaReview(surface.main.points.find(p=>p.id===id)),"day");
  }
  assert.deepEqual(visitAt(14545).ids,[14512,14545,14546]);
  assert.deepEqual(savedVisits({flowers:3,abe:3,outsider:1,mist:0,una:1.5,cats:"3",tatara:8}),{tatara:8,flowers:3});
  for (const invalid of [null,false,["una"],{},4]) assert.deepEqual(savedVisits(invalid),{});
});

test("seal walk keeps groups intact and counts outstanding glyphs, including repeated types",()=>{
  const points=depths.route("seals").points;
  let changes=0;
  for (const [i,p] of points.entries()) {
    if (i && sealPhase(p.id)!==sealPhase(points[i-1].id)) changes++;
    assert.ok(p.tip.startsWith("切"+sealPhase(p.id)));
  }
  assert.equal(changes,6);
  // A single section can cover different trials and opposing phases.
  assert.equal(points[0].sectionId,points[5].sectionId);
  assert.equal(sealPhase(points[0].id),"常夜");
  assert.equal(sealPhase(points[5].id),"白夜");
  for (const p of points) assert.doesNotMatch(p.chapter.note ?? "",/白夜|常夜|五印试炼|寻书任务/);
  for (const [id,direction] of [[70022264,/洞口/],[70022268,/下滑/],[70022272,/蛇回捷径/]]) {
    assert.match(points.find(p=>p.id===id).chapter.note,direction);
  }
  for (const {day,night} of sealGroups) {
    const location=points.flatMap((p,i)=>[...day,...night].includes(p.id) ? [i] : []);
    assert.equal(location.at(-1)-location[0]+1,location.length);
  }
  const first=points.slice(0,5);
  assert.equal(sealNeeds(first,[]),"Ⅰ×2、Ⅱ×1、Ⅳ×1、Ⅴ×1");
  assert.equal(sealNeeds(first,[70022236,70022251]),"Ⅰ×1、Ⅳ×1、Ⅴ×1");
  assert.equal(sealNeeds(first,first.map(p=>p.id)),"");
  assert.equal(sealPhase(70022738),undefined);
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
  order(surface.main,[26714,12670]);
  order(surface.main,[16319,16318]);
  order(surface.main,[19415,19544]);
  order(depths.main,[70022752,70021606,70022742]);
  order(depths.main,[70023430,70023431]);
  order(surface.main,[17360,16366]);
  order(surface.main,[16408,16136,16801]);
  order(surface.main,[17230,47781,17348,17369,15846]);
  order(surface.main,[17371,17370,17372]);
  order(surface.main,[19216,19215,19214,19219,19241,19236,19237,19256]);
  order(surface.main,[19250,19251,19252,18562]);
  order(surface.main,[19247,19248,19249,19245,19246,19244,19321,19257]);
  order(depths.main,[70021754,70022904,70022739,70022854,70022928]);
  order(depths.main,[70022304,70022305,70023179]);
  order(depths.main,[70023182,70021737,70021687,70021653,70021734,70021595]);
  order(depths.main,[70022738,70022761,70022922,70023179,70023177]);
  order(depths.main,[70021680,70026452,70022358,70021734]);
  order(depths.main,[70022356,70021651]);
  order(depths.main,[70021637,70021734,70021595,70022333]);
  order(depths.main,[70021680,70023035,70023429]);
  order(depths.main,[70021691,70022299,70021735]);
  order(depths.main,[70021692,70022301,70021735]);
  order(depths.main,[70021694,70022300,70021735]);
  assert.equal(depths.main.points.find(p=>p.id===70022333).sectionId,
    depths.main.points.find(p=>p.id===70021595).sectionId);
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
  for (const [map,refCount] of [[extra.islands,247],[extra.depths,79]]) {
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
