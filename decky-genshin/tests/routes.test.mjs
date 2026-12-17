import assert from "node:assert/strict";
import test from "node:test";
import { routes, advance, clean, segment, isGenshin } from "../src/routes.ts";

test("every leg fits its north-up tile crop and has distinct IDs and a hint", () => {
  const ids = new Set();
  assert.equal(new Set(routes.map(r => r.id)).size, routes.length);
  assert.deepEqual([...new Set(routes.map(r => r.kind))].sort(), ["宝箱", "岩神瞳", "风神瞳"].sort());
  for (const route of routes) {
    route.points.forEach((point, i) => {
      assert.ok(!ids.has(point.id) && point.tip && point.name);
      ids.add(point.id);
      const leg = segment(route, i);
      assert.equal(leg.start, i ? route.points[i-1] : route.start);
      assert.ok(leg.direction && leg.span >= 40 && leg.span <= 1024);
      for (const p of [leg.start, leg.target]) {
        assert.ok(Math.abs(leg.x - p.x) < leg.span * .4);
        assert.ok(Math.abs(leg.y - p.y) < leg.span * .4);
      }
    });
  }
  assert.equal(ids.size, 46);
});

test("navigation never marks items, collection loops to a missed item and supports undo", () => {
  for (const route of routes) {
    let state = advance(route, clean(route), "next");
    assert.deepEqual(state, { index: 1, collected: [] });
    for (let i = 1; i < route.points.length; i++) state = advance(route, state, "collect");
    assert.equal(state.index, 0);
    assert.equal(state.collected.length, route.points.length - 1);
    state = advance(route, state, "collect");
    assert.equal(state.collected.length, route.points.length);
    assert.deepEqual(advance(route, state, "collect"), clean(route, state));
    assert.equal(advance(route, state, "undo").collected.length, route.points.length - 1);
    assert.deepEqual(advance(route, state, "reset"), clean(route));
  }
});

test("stale progress, duplicate IDs and shortcuts are handled conservatively", () => {
  const r = routes[0], id = r.points[0].id;
  assert.deepEqual(clean(r, { index: -1, collected: [id, id, -1] }), {index:0, collected:[id]});
  assert.deepEqual(clean(r, { index: 999, collected: null }), {index:r.points.length-1, collected:[]});
  assert.ok(isGenshin("原神 (国服官服)") && isGenshin("Genshin Impact") && isGenshin("云·原神"));
  assert.ok(!isGenshin("Steam") && !isGenshin("崩坏：星穹铁道") && !isGenshin(""));
});
