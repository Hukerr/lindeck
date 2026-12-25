import assert from "node:assert/strict";
import test from "node:test";
import { migrate, nearestOpen, resume, update, Arrival, correctVisit, upcoming, NearbyStart } from "../src/journey.ts";
import { routes } from "../src/routes.ts";

test("moving rewards retain one credit, tentative note and raw cursor across atlas and country walks",()=>{
  const raw={id:"raw",points:[{id:72095},{id:72094},{id:13},{id:96886},{id:95633}]};
  const route={id:"merged",points:[{id:72094},{id:13},{id:530},{id:54078}]};
  const log=migrate([raw,route],{confirmed:[95633,54078],visited:[72095,72094,54078,96886],
    reasons:{72094:"terrain",72095:"key",96886:"quest",54078:"day"},cursor:{raw:72095}});
  assert.deepEqual(log.confirmed,[54078]);
  assert.deepEqual(log.visited,[72094,530]);
  assert.deepEqual(log.reasons,{72094:"terrain",530:"quest"});
  assert.equal(log.cursor.raw,72095);
  assert.deepEqual(resume(route,log).visited,[72094,530]);
  assert.deepEqual(resume(raw,log).visited,[72095,72094,96886]);
  const s=resume(raw,log,true);
  assert.equal(s.index,0);
  assert.deepEqual(upcoming(raw,s,false),[3]);
  const corrected=correctVisit(raw,resume(raw,log),log,0,false);
  assert.deepEqual(corrected.ledger.confirmed,[54078,72094]);
  assert.deepEqual(corrected.ledger.reasons,{530:"quest"});
  const after=update(raw,s,log,"collect");
  assert.equal(after.progress.index,3);
  assert.deepEqual(after.ledger,corrected.ledger);
  const retry=update(raw,after.progress,after.ledger,"retry");
  assert.equal(retry.ledger.reasons,undefined);
  assert.equal(resume(route,retry.ledger).index,1);
  const cleared=update(raw,retry.progress,retry.ledger,"reset").ledger;
  assert.deepEqual(cleared.confirmed,[]);
  assert.deepEqual(cleared.visited,[]);
});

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

const track = {
  id:"walk", points:[[0,0],[50,0],[500,0],[4,0],[7,1],[501,1],[9,0]].map(([x,layer],i)=>({x,y:0,id:20+i,layer})),
};
const position = x=>({x,y:0,span:119,score:.9,margin:.2});

test("nearby order skips finished IDs, prefers the current floor and matches progression",()=>{
  const log=migrate([track],{confirmed:[23],visited:[21]});
  const step=resume(track,log);
  assert.equal(upcoming(track,step,false)[0],2);
  assert.deepEqual(upcoming(track,step,true).slice(0,2),[6,4]);
  const next=update(track,step,log,"visit",true);
  assert.equal(next.progress.index,6);
  assert.equal(next.progress.from,0);
  assert.deepEqual(next.progress.collected,[23]);
  assert.deepEqual(next.progress.visited,[20,21]);
  assert.equal(nearestOpen(track,step,{...position(0),score:NaN}),-1);
});

test("close-by start waits for consistency, stays on one leg and reacquires after teleport",()=>{
  const step=resume(track,migrate([track])), gate=new NearbyStart();
  const near=(x,t)=>gate.sample(track,step,position(x),t);
  assert.equal(near(50,0),null);
  assert.equal(near(50,300),null);
  gate.sample(track,step,null,700);
  assert.equal(near(50,1100),null);
  assert.equal(near(50,1500),null);
  assert.equal(near(50,1900),1);
  for(let t=2300;t<5000;t+=400) assert.equal(near(8,t),null);
  assert.equal(near(500,5200),null);
  assert.equal(near(500,5600),null);
  assert.equal(near(500,6000),2);
  gate.pin();
  for(let t=6400;t<=8800;t+=400) assert.equal(near(50,t),null);
});

test("review cycles only tentative items and returns to the exact in-progress index",()=>{
  let log=migrate([track],{visited:[21,24],confirmed:[22],cursor:{walk:26}});
  let step=resume(track,log);
  const jump=(action)=>{
    ({ledger:log,progress:step}=update(track,step,log,action,true));
    assert.equal(log.cursor.walk,26);
    return step.index;
  };
  assert.equal(jump("review"),1);
  assert.deepEqual(upcoming(track,step,true),[4]);
  assert.equal(jump("previous"),4);
  assert.equal(jump("next"),1);
  assert.equal(jump("review"),6);
  assert.equal(jump("review"),1);
  assert.equal(jump("collect"),4);
  assert.equal(jump("collect"),6);
  assert.equal(step.reviewing,false);
  assert.equal(step.visited.length,0);
  assert.deepEqual(step.collected,[21,22,24]);
});

test("correcting the automatic visit never confirms the next point or erases other progress",()=>{
  const log=migrate([track],{visited:[21],confirmed:[22]});
  const advanced=update(track,resume(track,log),log,"visit");
  const {progress,ledger}=advanced;
  assert.equal(progress.index,3);
  const back=correctVisit(track,progress,ledger,0,true);
  assert.equal(back.progress.index,0);
  assert.deepEqual(back.progress.visited,[21]);
  const done=correctVisit(track,progress,ledger,0,false);
  assert.equal(done.progress.index,3);
  assert.deepEqual(done.progress.collected,[20,22]);
  assert.equal(correctVisit(track,done.progress,done.ledger,0,true),undefined);
});

test("hovering just beyond the radius or a weak edge pass never completes a visit",()=>{
  const gate=new Arrival(), sample=(d,t)=>gate.sample(track.points[0],position(d),t,3);
  sample(5.9,0);
  for(let t=400;t<=4800;t+=400) assert.notEqual(sample(8,t),0);
  for(let t=5000;t<=7000;t+=400) assert.notEqual(sample(5.9,t),0);
  assert.equal(sample(10,7400),undefined);
});
