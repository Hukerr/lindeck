import test from "node:test";
import { buildPlans } from "../src/planner.ts";
import { ledgerId, migrate, resume, update } from "../src/journey.ts";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

test("all eight mixed walks resume after restarts and share every visited ID with individual maps", () => {
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const choices=plans.flatMap(p=>[p.all,...p.sections]);
  let total=0,raw=0;
  for (const plan of plans.filter(p=>p.kind==="mixed")) {
    const route=plan.all, ids=new Set();
    let log=migrate(choices), step=resume(route,log);
    const goals=new Set(route.points.map(t=>ledgerId(t.id)));
    assert.equal(route.points.length-goals.size,({蒙德:4,枫丹:12,纳塔:1})[plan.nation]??0);
    for (let i=0; i<goals.size; ++i) {
      const point=route.points[step.index];
      assert.ok(!ids.has(ledgerId(point.id)), "repeated target " + point.id);
      ids.add(ledgerId(point.id));
      ({ledger:log,progress:step}=update(route,step,log,i%5===0 ? "collect" : "visit"));
      if ((i+1)%100===0) {
        log=migrate(choices,JSON.parse(JSON.stringify(log)));
        step=resume(route,log);
      }
    }
    assert.deepEqual(ids,goals);
    assert.equal(log.confirmed.length+log.visited.length,ids.size);
    assert.deepEqual(new Set([...step.visited,...step.collected]),new Set(route.points.map(p=>p.id)));
    raw+=route.points.length;
    for (const single of plans.filter(p=>p.nation===plan.nation && p.kind!=="mixed")) {
      const part=resume(single.all,log);
      assert.equal(part.visited.length+part.collected.length,single.all.points.length);
    }
    total+=ids.size;
  }
  assert.equal(raw,9713);
  assert.equal(total,9696);
});
