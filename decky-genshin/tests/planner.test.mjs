import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { buildPlans, plannedLeg } from "../src/planner.ts";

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

test("bundled atlas has complete, continuous, non-duplicating nationwide walks", () => {
  const atlas = JSON.parse(readFileSync(process.env.GENSHIN_ATLAS ?? new URL("../src/atlas.json", import.meta.url), "utf8"));
  const plans = buildPlans(atlas);
  const ids = new Set();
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
          assert.ok(!ids.has(p.id));
          ids.add(p.id);
          assert.equal(p.sectionId, route.id);
          assert.equal(p.area, route.points[0].area);
          assert.equal(p.layer, route.points[0].layer);
          assert.ok(plan.anchors.includes(p.anchor));
          assert.ok(p.tip.includes(p.anchor.name));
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
  assert.equal(ids.size + anchors.size, atlas.points.length);
  const mond = plans.find(p => p.label === "蒙德宝箱一览");
  assert.match(mond.all.start.name, /骑士团楼顶/);
  assert.match(plans.find(p => p.label === "蒙德神瞳一览").all.start.name, /风起地/);
  assert.match(plans.find(p => p.label === "璃月宝箱一览").all.start.name, /璃月港/);
  assert.match(plans.find(p => p.label === "璃月神瞳一览").all.start.name, /望舒客栈/);
});
