import test from "node:test";
import assert from "node:assert/strict";
import { both, extra } from "./natlan.mjs";
import { natlanStages, zones } from "../src/natlanStages.ts";
import { natlanTips } from "../src/natlanTips.ts";
import { gates, groups, natlanDeparture, natlanRevisit, savedNatlan, savedTerrain, ringCounts, raceDelay, raceHint, vaults } from "../src/natlanProgress.ts";
import { calves, flames, jade, mountainOffset, natlanLaunch, natlanNeeds, nightRewards, stones, totems } from "../src/natlanLinks.ts";
import { returnPath, fromSurface } from "../src/returnPath.ts";
import { plannedLeg } from "../src/planner.ts";
import { Checkpoints } from "../src/checkpoints.ts";
import { compareWalks } from "../src/smartRoute.ts";

const [land,peak]=both();
const runs=d=>d===peak ? [d.main,...d.plan.variants] : d.plan.variants;
const all=[...runs(land),...runs(peak)];
const ids=r=>Array.from(r.points,p=>p.id);
const stops=new Map(all.flatMap(r=>r.points.map(p=>[p.id,p])));
const local=id=>id>mountainOffset ? id-mountainOffset : id;
const pin=(r,id)=>r.points.find(p=>p.id===id);
const geo=p=>[p.x,p.y,p.mode];

test("Natlan keeps the old video intact and every old cursor maps by pin, independently of route order",()=>{
  assert.deepEqual(ids(land.plan.all),ids(land.old.all));
  assert.equal(land.plan.sections.length,36);
  assert.equal(land.plan.sections.reduce((sum,r)=>sum+r.points.length,0),517);
  const old=new Set(ids(land.old.all));
  assert.equal(old.size,436);
  assert.equal(land.main.points.length,1307);
  assert.deepEqual(ids(land.route("added")),ids(land.main).filter(i=>!old.has(i)));
  assert.equal(land.route("added").points.length,871);
  for (const [i,id] of [...old].entries()) {
    const log={confirmed:[...old].slice(0,i),visited:[],cursor:{}};
    const plan=compareWalks(land.old.all,land.main,log,id);
    assert.equal(plan.match.oldStop,i+1);
    assert.equal(plan.next.id,id);
    assert.equal(plan.checked+plan.collected,i);
    assert.equal(plan.addedOpen,871);
    assert.equal(compareWalks(land.old.all,peak.main,log,id),undefined);
  }
});

test("sixty walks cover the thirteen regions, all public labels and only one reward per terrain pair",()=>{
  assert.equal(new Set(all.map(r=>r.id)).size,60);
  assert.equal(stops.size,1802);
  assert.equal(natlanStages.length,428);
  assert.equal(Object.keys(natlanTips).length,1803);
  assert.equal(stops.has(72095),false);
  const main=new Set([...ids(land.main),...ids(peak.main)]);
  assert.equal(main.size,1457);
  const extraIds=[...ids(land.route("stashes")),...ids(land.route("crates")),...ids(peak.route("stashes")),...ids(land.route("totems"))];
  assert.equal(extraIds.length,345);
  assert.equal(new Set([...main,...extraIds]).size,stops.size);
  assert.equal([...stops.values()].filter(p=>p.script.field==="check").length,96);
  assert.equal([...stops.values()].filter(p=>p.layer===4).length,43);
  for(const [d,regions,n,sections,warps,eyes,checked,offset] of [
    [land,zones.slice(0,9),1307,384,135,249,75,0],[peak,zones.slice(9),150,43,19,22,9,mountainOffset],
  ]) {
    assert.equal(d.main.points.length,n);
    assert.equal(new Set(d.main.points.map(p=>p.sectionId)).size,sections);
    assert.equal(d.main.points.filter(p=>p.script.field==="check").length,checked);
    assert.equal(d.plan.anchors.length,warps);
    assert.equal(d.route("oculi").points.length,eyes);
    assert.deepEqual(ids(d.route("oculi")),Array.from(d.main.points.filter(p=>p.category==="oculus"),p=>p.id));
    const group=regions.flatMap(z=>ids(d.route("zone:"+z)));
    assert.equal(group.length,n);
    assert.deepEqual(new Set(group),new Set(ids(d.main)));
    const anchors=new Set(d.plan.anchors.map(x=>x.id));
    for(const r of runs(d)) {
      assert.equal(new Set(ids(r)).size,r.points.length,r.id);
      assert.equal(r.mapId,offset ? 36 : 2);
      for (const p of r.points) {
        assert.equal(p.id,local(p.id)+offset);
        assert.equal(p.anchor.id,local(p.anchor.id)+offset);
        assert.ok(anchors.has(p.anchor.id));
        assert.ok(p.script.manual);
        assert.ok(Number.isFinite(p.x)&&Number.isFinite(p.y));
        assert.equal(p.script.no,stops.get(p.id).script.no);
        assert.ok(p.tip && !/[{}]|TODO|待补充/.test(p.tip),String(p.id));
        if (p.id!==72094 && p.id!==78349) assert.equal(p.tip,natlanTips[local(p.id)]);
      }
    }
  }
  assert.equal(extra.mountain.mapVersion,"bb19ccbed47e8d9dca730050219d0b90");
  for (const [id,x,y,label] of extra.mountain.points) {
    const p=label===3 ? peak.plan.anchors.find(a=>a.id===id+mountainOffset) : stops.get(id+mountainOffset);
    assert.deepEqual([p.x,p.y],[x,y]);
    assert.ok(!stops.has(id));
  }
});

test("returns from every specialty keep the full entrance, including sword, trial, tapestry and one-way lift",()=>{
  let count=0,transfers=0,entries=0;
  for(const d of [land,peak]) {
    const untested=new Set(d.plan.entrances.keys());
    for(const r of runs(d)) {
      let head;
      for (const [i,p] of r.points.entries()) {
        const via=p.script.via;
        if(!i || r.points[i-1].sectionId!==p.sectionId) {
          head=via;
          assert.equal(head[0].mode,"teleport");
          assert.deepEqual(geo(head[0]),[p.anchor.x,p.anchor.y,"teleport"]);
        } else assert.equal(via.length,0);
        const path=returnPath(r,i,via.length,d.plan);
        assert.equal(path.view.mapId,r.mapId);
        assert.deepEqual(Array.from(path.steps,geo),[...Array.from(head,geo),[p.x,p.y,"walk"]],String(p.id));
        if (untested.delete(p.anchor.id)) {
          const steps=d.plan.entrances.get(p.anchor.id);
          const first=fromSurface(returnPath(r,i,0,d.plan),steps);
          assert.equal(first.trip,"entrance");
          assert.equal(first.view.mapId,r.mapId);
          assert.ok(d.plan.anchors.some(a=>a.x===steps[0].x && a.y===steps[0].y));
          assert.deepEqual(Array.from(first.steps.slice(0,steps.length),geo),Array.from(steps,geo));
          entries++;
        }
        for(const [j,v] of via.entries()) {
          const leg=plannedLeg(r,i,-1,j);
          assert.equal(leg.crossing,v.mode==="portal");
          assert.equal(leg.teleport,v.mode==="teleport");
          if(leg.crossing) {
            assert.ok(v.manual && v.portalCue && !leg.teleport);
            transfers++;
          }
        }
        count++;
      }
    }
    assert.equal(untested.size,0);
  }
  assert.deepEqual([count,entries,transfers],[5129,42,45]);
  for (const [id,path] of [[79753,["试炼终点升降台"]],[79842,["拔剑传送"]],[84907,["觐见夜魂之柱"]],[86060,["穿过西洞织物","触摸高背座位"]],
    [360084434,["乘单向电梯"]],[80113,["交互传送印"]]]) {
    assert.deepEqual(Array.from(stops.get(id).script.via.filter(v=>v.mode==="portal"),v=>v.portalCue),path);
  }
  const target=pin(peak.main,360084404);
  assert.equal(target.anchor.id,360084117);
  assert.equal(target.script.entrance,"84117/84460");
  assert.match(target.tip,/重飞/);
});

test("overlapping Natlan transfers wait for confirmation even with fast mode and a fresh location after reload",()=>{
  const wait=new Set(["交互传送印","进入夜魂试炼","触摸高背座位","回到织物大厅","乘单向电梯"]);
  let manual=0, automatic=0;
  for(const r of all) for(const [index,p] of r.points.entries()) for(const [stage,via] of p.script.via.entries()) {
    if(via.mode!=="portal") continue;
    const step={index,from:index-1,collected:[],visited:[]};
    let book=new Checkpoints();
    book.focus(r,step,0);
    for(let i=0;i<stage;i++) book.shift(r,step,1,i+1);
    book=new Checkpoints(JSON.parse(JSON.stringify(book.data)));
    const fix={x:via.x,y:via.y,span:300,score:.95,margin:.2};
    for(const now of [100,300,500]) book.sample(r,step,fix,now,true,false,true);
    const state=book.current(r,step);
    if (wait.has(via.portalCue)) {
      assert.equal(state.index,stage,via.portalCue+" "+r.id);
      assert.ok(state.confirmTransfer);
      assert.equal(book.shift(r,step,1,1000).index,stage+1);
      manual++;
    } else {
      assert.equal(state.index,stage+1,via.portalCue+" "+r.id);
      automatic++;
    }
    assert.deepEqual([step.collected,step.visited],[[],[]]);
  }
  assert.deepEqual([manual,automatic],[25,20]);
});

test("Natlan cave chests precede deeper doors even on filtered walks",()=>{
  const paths=[
    [78920,"80036/80841"],[79299,"80036/80842/80826"],
    [79313,"79536/80827"],[80045,"79536/80827/80830"],
    [79265,"79541/80820/80837"],[81435,"79541/80820/80837/80838"],
  ];
  for (const [id,entry] of paths) {
    for (const route of runs(land)) {
      const p=pin(route,id);
      if (!p) continue;
      assert.equal(p.script.entrance,entry);
      const path=returnPath(route,route.points.indexOf(p),0,land.plan);
      assert.equal(path.steps.length,entry.split("/").length+1);
    }
  }
  assert.deepEqual(natlanNeeds.get(79313).ids,[80043,80044]);
});

test("prerequisites can be visited in order and never infer random stones or a fourth quest chest",()=>{
  assert.equal(natlanNeeds.size,183);
  let links=0;
  for(const [target,need] of natlanNeeds) {
    assert.ok(stops.has(target) && need.name && need.ids.length);
    assert.equal(new Set(need.ids).size,need.ids.length);
    for(const source of need.ids) {
      assert.ok(stops.has(source));
      for(const r of all) {
        const index=r.points.findIndex(p=>p.id===target);
        if(index>=0) assert.ok(r.points.findIndex(p=>p.id===source)<index,r.id+" "+source+" → "+target);
      }
      links++;
    }
  }
  assert.equal(links,419);
  assert.deepEqual(ids(land.route("totems")),totems);
  for(const id of nightRewards) assert.deepEqual(natlanNeeds.get(id).ids,totems);
  for(const id of [82674,82939,82938]) assert.deepEqual(natlanNeeds.get(id).ids,[360084429]);
  for(const [id,items] of [[71984,stones],[72143,jade],[79845,flames],[82681,calves],[81276,[72834,72832,72844]]])
    assert.deepEqual(natlanNeeds.get(id).ids,items);
  assert.deepEqual(new Set(ids(land.route("vaults"))),new Set(vaults.map(([id])=>id)));
  for(const [id,,color] of vaults) {
    assert.equal(natlanNeeds.has(id),false);
    assert.ok(natlanDeparture(stops.get(id),[],[]).includes(color+"曜石环"));
  }
  const warriors=land.route("warriors").points;
  assert.equal(warriors.length,54);
  warriors.forEach((p,i)=>{
    const first=warriors[i-i%3];
    assert.equal(p.script.no,"勇士 "+(1+Math.floor(i/3))+" · "+["普通","精致","珍贵"][i%3]);
    assert.equal(p.sectionId,first.sectionId);
    assert.ok(Math.hypot(p.x-first.x,p.y-first.y)<20);
    assert.equal(p.script.field,"collect");
  });
});

test("oculus approaches start at the correct challenge or mechanism in the same room and map",()=>{
  const anchors=new Map([
    [72316,[76540,72223]],[72336,[72058]],[72362,[73214]],[72366,[72021]],[72368,[72040]],
    [72369,[72780]],[72378,[72476]],[72392,[72204]],[72399,[72022]],[79515,[79356]],[80102,[79848]],
    [82587,[82659]],[82593,[82654]],[82605,[82719]],[82609,[82663]],[85990,[86155]],[85991,[86158]],[86009,[86175]],
    [84391,[84128]],[84397,[84154]],[84398,[84154,84397,84490]],[84406,[84139]],
    [84408,[84402,84070,84402]],[84409,[84136,84137,84138,84440]],[84410,[84329]],
  ]);
  for(const [i,source] of anchors) {
    const mountain=i>=84000 && i<85000;
    const offset=mountain ? mountainOffset : 0;
    const world=mountain ? peak : land;
    const p=pin(world.route("oculi"),i+offset);
    const steps=natlanLaunch(p,world.main);
    assert.ok(steps.every(s=>s.manual && s.mode==="walk" && s.tip && s.name));
    assert.deepEqual(steps.map(s=>[s.x,s.y]),[...source,i].map(id=>{
      const ref=pin(world.main,id+offset);
      assert.equal(ref.sectionId,p.sectionId);
      return [ref.x,ref.y];
    }));
    assert.equal(natlanLaunch(p,(mountain ? land : peak).main),undefined);
  }
  for(const [key,id] of [["oculi",82609],["timed",82663],["remarkable",82652],["stashes",82955]]) {
    const route=land.route(key),p=pin(route,id);
    assert.equal(p.script.entrance,"82565");
    assert.equal(returnPath(route,route.points.indexOf(p),0,land.plan).steps.length,2);
  }
  assert.equal(pin(land.main,82703).script.entrance,"82565/82970");
});

test("departure advice follows the matching tribe, mine day and race clock without suppressing separate tasks",()=>{
  const notes={obsidian:[0,0,0,0,0,0],natlanOre:0,natlanRace:0};
  const cue=(id,done=[])=>natlanDeparture(stops.get(id),done,[],notes);
  for(const [i,[id,,color]] of vaults.entries()) {
    notes.obsidian[i]=2;
    assert.match(cue(id),/2\/3/);
    notes.obsidian[i]=3;
    assert.ok(cue(id).includes(color+"曜石环已记齐"));
  }
  for(const [i,re] of [/白铁块/,/萃凝晶/,/万相石/,/清掉/,/记完/].entries()) {
    notes.natlanOre=i;
    assert.match(cue(72845),re);
  }
  assert.match(cue(82665),/还没/);
  notes.natlanRace=Date.now()-raceDelay;
  assert.match(cue(82665),/已过三小时/);
  assert.match(cue(79313),/降水/);
  assert.equal(cue(79313,["down"]),undefined);
  assert.match(cue(72306),/嵴锋龙/);
  const shrines=[...stops.values()].filter(p=>cue(p.id)?.includes("地灵龛钥匙"));
  assert.equal(shrines.length,10);
  assert.ok(shrines.every(p=>p.name==="纳塔地灵龛"));
  for(const [id,action] of [[72487,/北侧.*匿叶龙/],[72192,/嵴锋龙.*匿叶龙/],
    [82605,/突角龙.*鳍游龙/],[86183,/突角龙/],[86163,/阿夏/],[85989,/阿夏/],[86011,/鳍游龙/]])
    assert.match(cue(id),action);
});

test("deferred Natlan stops distinguish a real day, a game day, random fragments and unverified prerequisites",()=>{
  const notes={obsidian:[0,1,2,3,2,1],natlanOre:0,natlanRace:0,ledger:{confirmed:[],visited:[]}};
  const hint=id=>natlanRevisit(id,notes,natlanNeeds.get(id)?.ids);
  for(const [i,[id,,color]] of vaults.entries()) {
    assert.ok(hint(id).includes(color));
    const missing=3-notes.obsidian[i];
    assert.ok(hint(id).includes(missing ? "还差 "+missing+" 枚" : "已记齐"));
  }
  for(const [i,re] of [/白铁块/,/萃凝晶/,/万相石/,/清掉/,/四天已记完/].entries()) {
    notes.natlanOre=i;
    assert.match(hint(72845),re);
  }
  assert.match(hint(82694),/现实次日/);
  assert.match(hint(86127),/先救摊主/);
  notes.ledger.confirmed.push(86111);
  assert.match(hint(86127),/游戏时间调到次日/);
  notes.ledger.confirmed.push(...totems.slice(0,-1));
  notes.ledger.visited.push(totems.at(-1));
  assert.match(hint(84907),/11\/12 · 待核 1/);
  notes.ledger.confirmed.push(notes.ledger.visited.pop());
  assert.match(hint(84907),/核齐/);
  assert.match(hint(82674),/0\/1/);
  notes.ledger.confirmed.push(360084429);
  assert.match(hint(82674),/核齐/);
  assert.equal(hint(82664),undefined);
  notes.natlanRace=1700000000000;
  assert.match(hint(82664),/首场时间/);
});

test("task notes and the real-time race clock are independent from map confirmations",()=>{
  const keys=groups.flatMap(g=>g.keys);
  assert.equal(keys.length,98);
  assert.deepEqual(new Set(keys),new Set(Object.keys(gates)));
  for (const key of keys) assert.ok(natlanStages.some(s=>s[4]===key) && gates[key]);
  assert.deepEqual(savedNatlan(["end","end","heat","__proto__","toString",null,1,"flame"]),["end","flame"]);
  assert.deepEqual(savedTerrain(["heat","heat","lab",null,"collapse"]),["heat","collapse"]);
  assert.deepEqual(ringCounts([1,-1,0,4,3,"2",2]),[1,0,0,0,3,0]);
  const t=1_800_000_000_000;
  assert.equal(raceDelay,10800000);
  assert.match(raceHint(t,t-1),/时钟/);
  assert.match(raceHint(t,t+raceDelay-1),/1 分钟/);
  assert.match(raceHint(t,t+raceDelay),/已过三小时/);
  assert.match(raceHint(0,t),/还没/);
});
