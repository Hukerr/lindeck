import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { buildPlans, plannedLeg, videoReference } from "../src/planner.ts";

const base = {
  mapId: 2,
  areas: [[1, "甲国", "东境"], [2, "甲国", "西境"], [3, "乙国", "岛上"]],
  labels: [[1, "waypoint", "传送锚点"], [2, "statue", "七天神像"], [3, "chest", "普通的宝箱"],
    [4, "oculus", "风神瞳"], [-5, "puzzle", "限时挑战"]],
  points: [
    [1, 0, 0, 1, 1, 0, "河谷·东"], [2, 0, 190, 1, 1, 0, "河谷·东"],
    [3, -900, -500, 2, 2, 0, "西山"], [4, 0, 2, 3, 2, 0, "对岸"],
    [10, 3, 0, 1, 3, 0], [11, 10, 0, 1, 3, 0], [12, -900, -480, 2, 3, 0],
    [13, -910, -482, 2, 4, 0], [14, 30, 20, 1, -5, 1], [15, 3, 0, 3, 3, 0],
  ],
};

test("plans use country-local anchors, disambiguate names and flag layer changes", () => {
  const [chest, oculus, puzzle, island] = buildPlans(base);
  assert.equal(chest.label, "甲国宝箱一览");
  assert.deepEqual(chest.all.points.map(p => p.id), [10, 11, 12]);
  assert.equal(chest.all.start.id, 1);
  assert.match(chest.all.start.tip, /河谷东侧.*从北往南数第1/);
  assert.notEqual(chest.anchors[0].name, chest.anchors[1].name);
  assert.equal(oculus.all.kind, "风神瞳");
  assert.match(oculus.all.points[0].tip, /西山七天神像往西南约21格/);
  assert.match(puzzle.all.points[0].tip, /地下.*入口/);
  assert.equal(island.all.start.id, 4);
  assert.equal(island.all.points[0].id, 15);
});

test("walk close legs, suggest a useful teleport, and restart from an anchor on resume", () => {
  const route = buildPlans(base)[0].all;
  assert.equal(plannedLeg(route, 0).teleport, true);
  assert.equal(plannedLeg(route, 1).teleport, false);
  assert.equal(plannedLeg(route, 1).start.id, 10);
  assert.equal(plannedLeg(route, 1, -1).start.id, 1);
  const jump = plannedLeg(route, 2, 0);
  assert.equal(jump.teleport, true);
  assert.equal(jump.start.id, 3);
  assert.equal(jump.direction, "南");
  assert.equal(jump.distance, 20);
  assert.throws(() => plannedLeg(route, 3), RangeError);
  const far = buildPlans({ ...base, points: [[1, 0, 0, 1, 2, 0], [10, 2000, 0, 1, 3, 0]] })[0].all;
  const edge = plannedLeg(far, 0);
  assert.equal(edge.clipped, true);
  assert.equal(edge.span, 1024);
  assert.equal(edge.x, edge.target.x);
});

test("splitting is deterministic, preserves collocated points and does not mutate the input", () => {
  const points = [[1, 0, 0, 1, 1, 0], ...Array.from({ length: 101 }, (_, i) =>
    [100 + i, Math.floor(i / 2) * 6, i % 3 === 0 ? 0 : 3, 1, 3, 0])];
  const snapshot = JSON.stringify(points);
  const [a] = buildPlans({ ...base, points });
  const [b] = buildPlans({ ...base, points: [...points].reverse() });
  assert.equal(JSON.stringify(points), snapshot);
  assert.deepEqual(a, b);
  assert.equal(new Set(a.all.points.map(p => p.id)).size, 101);
  assert.ok(a.sections.length > 1 && a.sections.every(s => s.points.length <= 32));
});

test("invalid map, ID collision and missing anchors are not silently accepted", () => {
  assert.throws(() => buildPlans({ ...base, mapId: 3 }));
  assert.throws(() => buildPlans({ ...base, points: [...base.points, base.points[0]] }));
  assert.throws(() => buildPlans({ ...base, points: [[42, 0, 0, 1, 3, 0]] }));
  assert.throws(() => buildPlans({ ...base, points: [[42, NaN, 0, 1, 3, 0]] }));
});

test("map 7 uses namespaced IDs and a separate route identity", () => {
  const data = JSON.parse(readFileSync(new URL("../src/enkanomiya.json", import.meta.url), "utf8"));
  const plans = buildPlans(data);
  assert.equal(plans.length, 3);
  assert.ok(plans.every(plan => plan.mapId === 7 && plan.id.startsWith("map7:")));
  assert.ok(plans.every(plan => plan.all.mapId === 7 && plan.sections.every(route => route.mapId === 7)));
  const points = plans.flatMap(plan => plan.all.points);
  assert.equal(points.length, 559);
  assert.equal(new Set(points.map(point => point.id)).size, 340);
  assert.ok(points.every(point => point.id >= 70_000_000));
  assert.equal(plans.find(plan => plan.kind === "chest")?.all.points.length, 108);
  assert.equal(plans.find(plan => plan.kind === "puzzle")?.all.points.length, 111);
  assert.equal(plans.find(plan => plan.kind === "mixed")?.all.points.length, 340);
});
test("bundled atlas has complete, continuous, non-duplicating nationwide walks", () => {
  const atlas = JSON.parse(readFileSync(process.env.GENSHIN_ATLAS ?? new URL("../src/atlas.json", import.meta.url), "utf8"));
  const plans = buildPlans(atlas);
  const ids = new Set();
  const mixed = new Set();
  const routes = new Set();
  const anchors = new Set();
  for (const plan of plans) {
    const all = plan.all;
    assert.equal(new Set(plan.anchors.map(a => a.name)).size, plan.anchors.length);
    plan.anchors.forEach(a => anchors.add(a.id));
    assert.equal(all.start, plan.sections[0].start);
    assert.deepEqual(all.points, plan.sections.flatMap(s => s.points));
    for (const route of [all, ...plan.sections]) {
      assert.ok(!routes.has(route.id));
      routes.add(route.id);
      assert.equal(route.start, route.points[0].anchor);
      assert.ok(route.start.name && route.start.tip.includes(plan.nation));
      if (route !== all) {
        assert.ok(route.points.length <= 32);
        for (const axis of ["x", "y"]) {
          const values = route.points.map(p => p[axis]);
          assert.ok(Math.max(...values) - Math.min(...values) <= 620);
        }
        for (const p of route.points) {
          const pool=plan.kind==="mixed" ? mixed : ids;
          assert.ok(!pool.has(p.id));
          pool.add(p.id);
          assert.equal(p.sectionId, route.id);
          assert.equal(p.area, route.points[0].area);
          assert.equal(p.layer, route.points[0].layer);
          assert.ok(plan.anchors.includes(p.anchor));
          if (plan.kind!=="mixed") assert.ok(p.tip.includes(p.anchor.name));
          else assert.ok(p.tip.trim() && p.category);
        }
      }
      for (let i = 0; i < route.points.length; i++) {
        const leg = plannedLeg(route, i);
        assert.ok(leg.span >= 40 && leg.span <= 1024);
        assert.ok(leg.teleport ? leg.start === leg.target.anchor : leg.start === route.points[i - 1]);
        assert.ok(Math.abs(leg.x - leg.target.x) < leg.span / 2 && Math.abs(leg.y - leg.target.y) < leg.span / 2);
      }
    }
  }
  assert.equal(ids.size,9488);
  assert.equal(mixed.size,9713);
  assert.equal(mixed.size + anchors.size, atlas.points.length);
  assert.ok([...ids].every(id=>mixed.has(id)));
  assert.equal(plans.filter(p=>p.kind==="mixed").length,8);
  const mond = plans.find(p => p.label === "蒙德宝箱一览");
  assert.match(mond.all.start.name, /骑士团楼顶/);
  assert.match(plans.find(p => p.label === "蒙德神瞳一览").all.start.name, /风起地/);
  assert.match(plans.find(p => p.label === "璃月宝箱一览").all.start.name, /璃月港/);
  assert.match(plans.find(p => p.label === "璃月神瞳一览").all.start.name, /望舒客栈/);
});

test("mixed routes interleave types by location, with approximate regional references only",()=>{
  const data=JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8"));
  const mixed=buildPlans(data).filter(p=>p.kind==="mixed");
  const mond=mixed.find(p=>p.nation==="蒙德");
  const route=mond.all;
  assert.equal(route.points.length,968);
  assert.equal(route.start.id,17);
  assert.match(route.start.name,/誓言岬/);
  assert.equal(new Set(mond.sections[0].points.map(p=>p.category)).size,3);
  assert.equal(route.points.filter(p=>p.name==="绯红玉髓").length,80);
  assert.equal(route.points.filter(p=>p.name==="旋曜玉帛").length,10);
  const at=id=>route.points.find(p=>p.id===id);
  assert.match(videoReference("蒙德",at(393)).url,/BV1cE4m197fY\/\?p=2$/);
  assert.match(videoReference("蒙德",at(2118)).url,/\?p=23$/);
  assert.match(videoReference("蒙德",at(115)).url,/\?p=9$/);
  assert.match(videoReference("蒙德",route.points.find(p=>p.name==="绯红玉髓")).url,/BV1BWknYKEgB/);
  assert.equal(videoReference("璃月",mixed.find(p=>p.nation==="璃月").all.points[0]),null);
  const sources=new Set();
  for(const plan of mixed) for(const p of plan.all.points){
    const video=videoReference(plan.nation,p);
    if (!video) continue;
    assert.match(video.url,/^https:\/\/www\.bilibili\.com\/video\/BV[A-Za-z0-9]{10}\/(\?p=[1-9]\d?)?$/);
    sources.add(video.url.split("?")[0]);
  }
  assert.equal(sources.size,19);
  const reef=route.points.findIndex(p=>p.chapter.name==="马斯克礁");
  assert.equal(plannedLeg(route,reef).crossing,true);
  assert.equal(plannedLeg(route,reef+1).crossing,false);
  assert.equal(route.points.slice(0,reef).filter(p=>p.name==="指引仙灵").length,3);
  for(let i=1;i<route.points.length;i++) assert.ok(route.points[i].chapter.order>=route.points[i-1].chapter.order);
});
