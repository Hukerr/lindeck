import assert from "node:assert/strict";
import test from "node:test";
import { migrate, nearestOpen, resume, update, Arrival } from "../src/journey.ts";
import { routes } from "../src/routes.ts";

test("route changes share confirmed ids, retain unrelated progress and resume by id", () => {
  const route = routes[0];
  const part = {...route,id:"part",points:route.points.slice(0,2)};
  const [first,second,third] = route.points.map(p=>p.id);
  const old = { [route.id]:{ index:2,collected:[first,third,first,-1] } };
  const log=migrate([route,part],undefined,old);
  assert.deepEqual(log.confirmed,[first,third]);
  assert.equal(resume(part,log).index,1);
  const next=update(part,resume(part,log),log,"visit");
  assert.deepEqual(next.ledger.visited,[second]);
  assert.equal(resume(route,next.ledger).index,3);
  const reset=update(part,next.progress,next.ledger,"reset");
  assert.deepEqual(reset.ledger.confirmed,[third]);
  assert.deepEqual(reset.ledger.visited,[]);
  const replay=migrate([route,part],reset.ledger,old);
  assert.deepEqual(replay.confirmed,[third]);
});

test("low scores, loss, stale frames, jumps or passing by cannot trigger completion", () => {
  const p = routes[0].points[0];
  const fix={...p,span:119,score:.9,margin:.2};
  for (const bad of [null,{...fix,score:.42},{...fix,margin:.01},{...fix,x:1000}]) {
    const gate = new Arrival();
    for (const ms of [0,400,800,1200,1600,2000]) assert.notEqual(gate.sample(p,fix,ms,3),0);
    assert.equal(gate.sample(p,bad,2400,3),undefined);
    assert.equal(gate.sample(p,fix,3000,3),3);
    assert.equal(gate.sample(p,fix,5400,3),3);
    assert.equal(gate.sample(p,{...fix,y:p.y+11},5800,3),undefined);
  }
});

test("departure after a stable visit can advance early, a stationary cluster only advances once", () => {
  const p=routes[0].points[0], gate=new Arrival();
  const fix={...p,span:119,score:.9,margin:.25};
  for (const ms of [0,400,800,1200,1600]) assert.ok(gate.sample(p,fix,ms,9)>0);
  const away={...fix,x:p.x+11};
  assert.equal(gate.sample(p,away,2000,9),0);
  for(let i=0;i<20;i++) assert.equal(gate.sample({...p,id:182,x:away.x},away,2400+i*400,3),undefined);
  gate.reset();
  assert.equal(gate.sample(p,fix,20000,3),3);
});

test("confirmed and tentative points are distinct, manual review never erases a confirmation", () => {
  const route=routes[0];
  const log=migrate([route],{confirmed:[2118,2118,0],visited:[2118,2082]});
  const r=resume(route,log);
  assert.deepEqual(r.collected,[2118]); assert.deepEqual(r.visited,[2082]); assert.equal(r.index,2);
  const review=update(route,r,log,"review");
  assert.equal(review.progress.index,1);
  const confirmed=update(route,review.progress,review.ledger,"collect");
  assert.deepEqual(confirmed.ledger.confirmed,[2118,2082]);
  assert.equal(confirmed.ledger.visited.length,0);
  assert.equal(confirmed.progress.index,2);
});

test("start near me only uses fresh reliable positions and respects local history", () => {
  const route=routes[0];
  const log=migrate([route],{confirmed:[2118],visited:[2082]});
  const r=resume(route,log);
  const fix={...route.points[1],span:119,score:.9,margin:.22};
  assert.equal(nearestOpen(route,r,null),-1);
  assert.equal(nearestOpen(route,r,{...fix,margin:.03}),-1);
  assert.ok(nearestOpen(route,r,fix) >= 2);
  assert.equal(nearestOpen(route,{...r,reviewing:true},fix),1);
});
