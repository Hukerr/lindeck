import test from "node:test";
import { buildPlans } from "../src/planner.ts";
import { migrate, resume, update } from "../src/journey.ts";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

test("all eight mixed walks resume after restarts and share every visited ID with individual maps", () => {
  const plans=buildPlans(JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8")));
  const choices=plans.flatMap(p=>[p.all,...p.sections]);
  let total=0;
  for (const plan of plans.filter(p=>p.kind==="mixed")) {
    const route=plan.all, ids=new Set();
    let log=migrate(choices), step=resume(route,log);
    for (let i=0; i<route.points.length; ++i) {
      const point=route.points[step.index];
      assert.ok(!ids.has(point.id), "repeated target " + point.id);
      ids.add(point.id);
      ({ledger:log,progress:step}=update(route,step,log,i%5===0 ? "collect" : "visit"));
      if ((i+1)%100===0) {
        log=migrate(choices,JSON.parse(JSON.stringify(log)));
        step=resume(route,log);
      }
    }
    assert.equal(ids.size,route.points.length);
    assert.equal(step.visited.length+step.collected.length,ids.size);
    for (const single of plans.filter(p=>p.nation===plan.nation && p.kind!=="mixed")) {
      const part=resume(single.all,log);
      assert.equal(part.visited.length+part.collected.length,single.all.points.length);
    }
    total+=ids.size;
  }
  assert.equal(total,9713);
});
