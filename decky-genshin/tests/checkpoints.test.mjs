import assert from "node:assert/strict";
import test from "node:test";
import { Checkpoints } from "../src/checkpoints.ts";
import { migrate, resume, update } from "../src/journey.ts";

const via = (x,y,name,mode="walk") => ({x,y,name,mode,tip:name});
const point = (id,x,y,steps=[]) => ({
  id,x,y,name:"宝箱",tip:"核对目标",script:{no:String(id),t:100,tip:"前往目标",via:steps}
});
const route = {
  id:"mondstadt-1", area:"蒙德", kind:"宝箱",
  start:{...via(0,0,"锚点"),id:13},
  points:[
    point(101,110,0,[via(25,0,"圆盘"),via(80,0,"仙灵"),via(25,0,"返回圆盘")]),
    point(102,1540,0,[via(1510,0,"传送点","teleport")]),
    point(103,2600,0,[via(1550,0,"风场","glide"),via(2570,0,"传送门出口","portal")]),
    point(104,2610,0),
  ],
};
const step = (index=0) => ({index,from:index-1,visited:[],collected:[]});
const fix = (x,y=0) => ({x,y,span:119,score:.9,margin:.21});
function observe(c, s, x, at, y=0, r=route) {
  const sample=dt=>c.sample(r,s,fix(x,y),at+dt);
  sample(0);
  sample(400);
  return sample(800);
}
const reload = c => new Checkpoints(JSON.parse(JSON.stringify(c.data)));

test("fast arrival still needs three uninterrupted samples and respects deliberate actions",()=>{
  const c=new Checkpoints(), s=step();
  const read=(t,f=fix(25),r=route,auto=true)=>c.sample(r,s,f,t,auto,true,true);
  assert.equal(read(0).advanced,false);
  assert.equal(read(400).advanced,false);
  assert.equal(read(405,null).advanced,false);
  for (const t of [500,650,779]) assert.equal(read(t).advanced,false);
  assert.equal(read(780).advanced,true);
  const manual=structuredClone(route);
  manual.points[0].script.via[1].manual=true;
  for (let t=850;t<=3000;t+=100)assert.equal(read(t,fix(80),manual).advanced,false);
  for (let t=3100;t<=5000;t+=100)assert.equal(read(t,fix(80),route,false).advanced,false);
});

test("a round trip returns to the correct occurrence without recording a chest", () => {
  let c=new Checkpoints();
  const log=migrate([route]), s=resume(route,log);
  const untouched=JSON.stringify({log,s});
  assert.equal(c.focus(route,s,0).changed,true);
  assert.equal(c.current(route,s).via.name,"圆盘");
  const first=observe(c,s,25,400);
  assert.equal(first.index,1);
  assert.equal(first.via.name,"仙灵");
  assert.equal(first.advanced,true);
  const snapshot=c.data;
  const still=c.sample(route,s,fix(25),1600);
  assert.equal(still.advanced,false);
  assert.equal(still.changed,false);
  // The target is nearby on the map, but it cannot consume an intervening step.
  assert.equal(observe(c,s,110,2000).index,1);
  assert.equal(observe(c,s,80,3200).index,2);
  assert.equal(snapshot.latest[0].via,1);
  c=reload(c);
  assert.equal(c.focus(route,s,5000).changed,false);
  assert.equal(c.current(route,s).via.name,"返回圆盘");
  const reached=observe(c,s,25,6000);
  assert.equal(reached.via,null);
  assert.equal(reached.index,3);
  assert.deepEqual(c.history.slice(0,3).map(p=>p.via),[3,2,1]);
  for (let i=0;i<15;i++) assert.equal(c.sample(route,s,fix(110),7200+400*i).advanced,false);
  assert.equal(JSON.stringify({log,s}),untouched);
  const next=update(route,s,log,"visit");
  assert.deepEqual(next.ledger.confirmed,[]);
  assert.deepEqual(next.ledger.visited,[101]);
});

test("weak, stale, jumping and interrupted fixes cannot skip steps or write positions",()=>{
  for(const interruption of [null,{...fix(25),margin:.001},{...fix(25),score:.42},
    {...fix(25),span:NaN},fix(Infinity),fix(5)]) {
    const c=new Checkpoints(), s=step();
    c.focus(route,s,0);
    const snapshot=c.data;
    c.sample(route,s,fix(25),100);
    c.sample(route,s,fix(25),500);
    c.sample(route,s,interruption,900);
    assert.equal(c.sample(route,s,fix(25),1300).index,0);
    assert.equal(c.sample(route,s,fix(25),3500).index,0);
    assert.equal(c.sample(route,s,fix(25),3500).index,0);
    c.pause();
    assert.equal(c.sample(route,s,fix(25),3900).index,0);
    assert.equal(c.data,snapshot);
  }
});

test("a detour freezes the last on-route fix; a stable return automatically resumes",()=>{
  const c=new Checkpoints(), s=step();
  c.focus(route,s,0);
  assert.equal(observe(c,s,8,1000).last.x,8);
  const snapshot=c.data;
  assert.ok(observe(c,s,470,3000,200).frozen);
  assert.ok(observe(c,s,25,5000,32).frozen);
  assert.equal(c.sample(route,s,fix(25),9000).frozen,true);
  assert.equal(c.sample(route,s,fix(25),9400).frozen,true);
  assert.equal(c.data,snapshot);
  assert.equal(c.latest(route).x,8);
  const back=c.sample(route,s,fix(25),9800);
  assert.equal(back.frozen,false);
  assert.equal(back.advanced,true);
  assert.equal(back.index,1);
  assert.ok(observe(c,s,999,14000).frozen);
  assert.equal(c.resume(route,s).frozen,false);
  assert.ok(c.sample(route,s,fix(999),15800).frozen);
  assert.equal(c.latest(route).via,1);
});

test("teleports and portals never record the map midpoint, and landing needs fresh fixes",()=>{
  for (const [index,stage,x,mid] of [[1,0,1510,750],[2,1,2570,2000]]) {
    const c=new Checkpoints(), s=step(index);
    c.focus(route,s,0);
    if (stage) c.shift(route,s,1,100);
    const prior=c.data;
    const away=observe(c,s,mid,400);
    assert.ok(away.frozen);
    assert.equal(c.data,prior);
    c.sample(route,s,fix(x),2400);
    c.sample(route,s,null,2800);
    assert.equal(c.sample(route,s,fix(x),3200).advanced,false);
    assert.equal(c.sample(route,s,fix(x),3600).advanced,false);
    const land=c.sample(route,s,fix(x),4000);
    assert.equal(land.frozen,false);
    assert.equal(land.advanced,true);
    assert.equal(land.via,null);
    assert.equal(land.last.x,x);
  }
});

test("coincident actions require motion or an explicit step and support backtracking",()=>{
  const c=new Checkpoints(), s=step(), local={...route,points:[point(113,42,0,[via(25,0,"去"),via(25,0,"回")])]};
  c.focus(local,s,0);
  assert.equal(observe(c,s,25,1000,0,local).index,1);
  const restarted=reload(c);
  restarted.focus(local,s,1900);
  assert.equal(observe(restarted,s,25,2000,0,local).index,1);
  assert.equal(observe(restarted,s,40,3100,0,local).index,1);
  assert.equal(observe(restarted,s,25,4300,0,local).index,2);
  for(let t=2000;t<10000;t+=400) assert.equal(c.sample(local,s,fix(25),t).index,1);
  assert.equal(c.shift(local,s,1,10000).index,2);
  assert.equal(c.shift(local,s,1,10001).changed,false);
  assert.equal(c.shift(local,s,-1,10002).via.name,"回");
  assert.equal(c.shift(local,s,-1,10003).via.name,"去");
  assert.equal(c.shift(local,s,-1,10004).changed,false);
});

test("restore uses point IDs across route reorder and resets a changed script's ordinal",()=>{
  const c=new Checkpoints(), s=step();
  c.focus(route,s,0);
  const bookmark=observe(c,s,25,10).last;
  c.focus(route,step(2),5000);
  const reordered={...route,points:route.points.toReversed()};
  assert.equal(c.restore(reordered,bookmark,6000),3);
  assert.equal(c.focus(reordered,step(3),6100).index,1);
  const modified={...route,points:[point(101,110,0,[via(25,0,"圆盘"),via(35,45,"新路线")])]};
  const reset=reload(c);
  assert.equal(reset.latest(modified).via,0);
  assert.equal(reset.latest(modified).x,undefined);
  assert.equal(reset.restore(modified,reset.latest(modified),7000),0);
  assert.equal(reset.focus(modified,step(),7001).index,0);
  assert.equal(c.restore({...route,id:"foreign"},bookmark,8000),null);
  assert.equal(c.restore(route,{...bookmark,id:9000},8001),null);
  assert.equal(c.restore(route,{...bookmark,via:200},8002),null);
});

test("per-route snapshots, ten recent stages, removal, and review are independent",()=>{
  let c=new Checkpoints();
  const s=step();
  const maps=Array.from({length:258},(_,i)=>({...route,id:"map"+i}));
  for (let i=0;i<maps.length;i++) c.focus(maps[i],s,100*i);
  c=reload(c);
  assert.equal(c.history.length,10);
  assert.equal(c.data.latest.length,256);
  assert.equal(c.latest(maps[0]),undefined);
  assert.equal(c.latest(maps[2]).id,101);
  const saved=c.data;
  c.focus(maps.at(-1),{...step(2),reviewing:true},26800);
  assert.equal(c.sample(maps.at(-1),{...step(2),reviewing:true},fix(1550),26900).changed,false);
  assert.equal(c.data,saved);
  const current=c.history[0], older=c.history[1];
  c.remove(current);
  assert.equal(c.latest(maps.at(-1)),undefined);
  assert.equal(c.restore(maps.at(-1),current,28100),null);
  assert.equal(c.latest(maps.at(-2)).via,older.via);
  c.clear(maps.at(-2));
  assert.equal(c.latest(maps.at(-2)),undefined);
  assert.equal(c.history.length,8);
  assert.equal(saved.history.length,10);
});

test("loaded records are validated and whitelist only local waypoint metadata",()=>{
  const original={route:route.id,id:101,via:250,at:13,x:10,y:9,pixels:"hidden",token:"hidden"};
  const c=new Checkpoints({
    latest:[null,{}, {...original,at:-1}, {...original,via:-3}, original],
    history:[{...original,x:NaN},{...original,via:999},{...original,id:-100}],
  });
  assert.equal(c.latest(route).via,0);
  assert.equal(c.current(route,step()).index,0);
  assert.equal(c.history.length,1);
  assert.equal(c.history[0].x,undefined);
  assert.doesNotMatch(JSON.stringify(c.data),/hidden|token|pixels/);
});
