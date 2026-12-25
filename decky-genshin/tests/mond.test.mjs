import test from "node:test";
import assert from "node:assert/strict";
import { mond,extra,pages } from "./mond.mjs";
import * as links from "../src/mondLinks.ts";
import { mondStages,zones } from "../src/mondStages.ts";
import { mondTips } from "../src/mondTips.ts";
import { compareWalks } from "../src/smartRoute.ts";
import { returnPath,fromSurface } from "../src/returnPath.ts";
import { campSteps,campChoices,quartzSteps,iceSite,mondKeys,mondDeparture,mondReview,savedMond,mondCount,foxHint } from "../src/mondProgress.ts";

const {source,plan,old,main,route}=mond();
const walks=plan.variants,all=walks.flatMap(r=>r.points);
const ids=r=>Array.from(r.points,p=>p.id);
const byId=new Map(main.points.map(p=>[p.id,p]));
const at=id=>byId.get(id);
const xy=p=>[p.x,p.y];
const blank={mondDone:[],mondSeals:0,mondFox:0};

test("Mondstadt matches public marker coordinates, merges only the nursery duplicates and keeps all 43 video pages",()=>{
  assert.equal(source.all.points.length,968);
  assert.equal(old.sections.length,43);
  assert.equal(old.all.points.length,605);
  assert.equal(extra.points.length,45);
  assert.equal(extra.references.length,363);
  assert.equal(extra.floors.length,3);
  const pos=new Map(source.all.points.map(p=>[p.id,xy(p)]));
  for(const [id,x,y] of extra.points) {
    assert.ok(!pos.has(id));
    pos.set(id,[x,y]);
  }
  const missing=old.all.points.filter(p=>!pos.has(p.id));
  assert.equal(missing.length,23);
  for(const p of missing) {
    assert.ok([41,42].includes(p.chapter.part));
    pos.set(p.id,xy(p));
  }
  // A recorded finish can be the reward, the statue for the initial
  // story check, or a Seelie court, rather than the public trigger.
  const finishes=pages.flatMap(page=>page.stops.filter(s=>s.finish));
  for(const {id,finish} of finishes) {
    assert.ok(pos.has(id));
    pos.set(id,xy(finish));
  }
  assert.equal(finishes.filter(s=>source.all.points.some(p=>p.id===s.id &&
    (s.finish.x!==p.x || s.finish.y!==p.y))).length,69);
  for(const id of [96886,96887,96888,96889]) assert.ok(pos.delete(id));
  assert.deepEqual(new Set(all.map(p=>p.id)),new Set(pos.keys()));
  assert.equal(pos.size,1032);
  assert.equal(byId.size,1010);
  assert.deepEqual(new Set(ids(route("garden"))),new Set([530,1118,85637,1115]));
  assert.equal(route("stashes").points.length,22);
  assert.equal(route("stashes").points.filter(p=>p.name==="石堆藏物箱").length,20);
  assert.ok(route("stashes").points.every(p=>!byId.has(p.id)));
  assert.equal(Object.keys(mondTips).length,427);
  for(const p of all) {
    assert.deepEqual(xy(p),pos.get(p.id));
    assert.equal(p.tip,p.script.tip);
    assert.ok(p.tip.trim() && !/[{}]|TODO|待补/.test(p.tip),p.id);
    assert.equal(p.script.field,links.isMondCheck(p.id) ? "check" : "collect");
    assert.ok(p.script.manual);
  }
  for(const p of old.all.points) {
    const next=at(p.id);
    assert.deepEqual([next.script.no,next.script.t,next.chapter.part,next.chapter.bvid],
      [p.script.no,p.script.t,p.chapter.part,p.chapter.bvid]);
    assert.equal(p.script.field,undefined);
  }
  assert.deepEqual(ids(plan.all),ids(old.all));
  assert.deepEqual(ids(route("added")),ids(main).filter(id=>!ids(old.all).includes(id)));
  assert.equal(route("added").points.length,405);
  assert.equal(at(6451).anchor.id,53);
  assert.equal(mondReview(at(6451)),"coop");
});

test("Mondstadt sections, roles and all legacy smart cursors agree, including the Liyue border",()=>{
  assert.equal(walks.length,43);
  assert.equal(all.length,3871);
  assert.equal(zones.length,12);
  assert.deepEqual(zones.flatMap(z=>ids(route("zone:"+z))),ids(main));
  assert.deepEqual([...ids(route("lowlands")),...ids(route("snow")),...ids(route("zone:"+zones.at(-1)))],ids(main));
  for(const [key,n] of Object.entries({lowlands:659,snow:327,oculi:66,shrines:10,music:10,spirits:52,timed:50,
    remarkable:6,agates:80,warm:33,ice:17,thaw:17,tablets:9,cases:10,fangs:4,fox:2,seals:10}))
    assert.equal(route(key).points.length,n,key);
  assert.equal(new Set(main.points.map(p=>p.sectionId)).size,185);
  assert.equal(main.points.filter(p=>p.script.field==="check").length,77);
  assert.equal(route("agates").points.filter(p=>p.script.field==="check").length,30);
  const confirmed=[];
  for (const [i,p] of old.all.points.entries()) {
    const logged={confirmed,visited:[],cursor:{[old.all.id]:p.id}};
    const preview=compareWalks(old.all,main,logged,p.id);
    assert.equal(preview.match.oldStop,i+1);
    assert.equal(main.points[preview.match.newStop-1].id,p.id);
    assert.equal(preview.next.id,p.id);
    assert.equal(preview.checked+preview.collected,i);
    assert.equal(preview.addedOpen,405);
    confirmed.push(p.id);
  }
});

test("Every Mondstadt return starts at a real transfer and retains the correct route through the sea or tower",()=>{
  const anchors=new Map(plan.anchors.map(a=>[a.id,a]));
  let ports=0;
  for(const r of walks) {
    assert.equal(r.mapId,2);
    assert.equal(new Set(ids(r)).size,r.points.length);
    for(const [i,p] of r.points.entries()) {
      const via=p.script.via;
      const path=returnPath(r,i,via.length,plan), head=path.steps[0];
      assert.equal(head.mode,"teleport");
      assert.deepEqual(xy(head.warpPin??head),xy(anchors.get(p.anchor.id)),r.id+" / "+p.id);
      assert.equal(path.end,path.steps.length-1);
      assert.deepEqual(xy(path.steps.at(-1)),xy(p));
      assert.equal(path.steps.filter(v=>v.mode==="teleport").length,1);
      assert.ok(path.steps.every(v=>v.tip && v.name && Number.isFinite(v.x) && Number.isFinite(v.y)));
      if ([3665,56].includes(p.id)) {
        assert.equal(path.steps[2].mode,"portal");
        assert.match(path.steps[1].tip,/三只仙灵/);
        assert.match(path.steps[2].portalCue,/蓝门/);
        ports+=Number(via.some(v=>v.mode==="portal"));
      }
      if ([6319,6317,26727,7078,58,2123].includes(p.id)) assert.equal(path.steps[2].mode,"glide");
      if ([95953,96028,96029,96030].includes(p.id))
        assert.deepEqual(Array.from(path.steps.slice(1,3),v=>v.name),["一层通三层","三层通二层"]);
      const walk=plan.entrances.get(p.anchor.id);
      if (walk) {
        const first=fromSurface(path,walk,plan.anchors);
        assert.ok(first,r.id+" / "+p.id);
        assert.deepEqual(xy(first.steps[walk.length-1]),xy(p.anchor));
        assert.deepEqual(Array.from(first.steps.slice(walk.length),xy),Array.from(path.steps.slice(1),xy));
      }
    }
  }
  assert.equal(ports,5);
  assert.ok(mondStages.length>100);
});

test("Filtered walks start at the local puzzle, without borrowed video directions or unrelated errands",()=>{
  for(const [name,id,anchor,match] of [
    ["spirits",10627,116,/湖岸/],["spirits",1306,15,/石拱门/],["spirits",1055,7157,/草坡/],
    ["spirits",7575,18,/南行/],["spirits",6299,14,/中间平台/],["spirits",986,7,/石柱/],
    ["timed",1976,21,/风圈/],["timed",1970,7201,/摘星崖/],["oculi",74,21,/营地/],
    ["oculi",91,18,/冰碑/],["music",26368,19,/葡萄棚/],
  ]) {
    const p=route(name).points.find(p=>p.id===id);
    assert.equal(p.anchor.id,anchor);
    assert.equal(p.script.via[0].mode,"teleport");
    assert.match(p.script.via[1]?.tip??p.tip,match);
  }
  for(const p of route("spirits").points) {
    const info=[...p.script.via.map(v=>v.tip),p.tip].join("");
    assert.doesNotMatch(info,/先去北边拿|刚才的坡顶|先去冰雾花|再往西去做挑战/);
  }
  for(const p of route("timed").points.filter(p=>p.chapter.part)) assert.match(p.tip,/秒/);
  assert.equal(at(10627).anchor.id,19);
  assert.equal(route("oculi").points.find(p=>p.id===113).script.via.length,2);
  assert.ok(route("spirits").points.find(p=>p.id===1332).script.via.some(v=>v.name==="先引仙灵"));
});

test("Mondstadt only transfers a video action across equivalent approaches",()=>{
  const prior=i=>old.all.points.find(p=>p.id===i);
  const copy=links.mondCopyStage;
  const portal=at(3665),domain=at(328),landing=at(6319);
  assert.equal(copy(prior(3665),portal,1),2);
  assert.equal(copy(prior(3665),portal,2),3);
  assert.equal(copy(prior(328),domain,1),1);
  assert.equal(copy(prior(6319),landing,3),3);
  assert.equal(copy(prior(423),at(423),1,at(82134)),0);
  assert.equal(copy(prior(423),at(423),1,at(84784)),undefined);
  for (const v of [0,-1,1.5,3]) assert.equal(copy(prior(3665),portal,v),undefined);
  for (const [p,j,change] of [[portal,2,{mode:"walk"}],[portal,2,{x:0}],
      [domain,0,{x:0}],[landing,0,{warpPin:{x:0,y:0}}],[landing,2,{name:"另一次滑翔"}]]) {
    const updated=structuredClone(p);
    Object.assign(updated.script.via[j],change);
    assert.equal(copy(prior(p.id),updated,1),undefined);
  }
  assert.equal(copy(prior(328),{...domain,anchor:landing.anchor},1),undefined);
  assert.equal(copy(prior(6319),{...landing,layer:1},1),undefined);
  assert.equal(copy(prior(6319),{...landing,y:0},1),undefined);
  assert.equal(copy(prior(6319),portal,1),undefined);
});

test("Dragonspine links run in order and distinguish the gate, reward, agate and random drops",()=>{
  const mainOrder=ids(main);
  let edges=0;
  assert.equal(links.mondNeeds.size,98);
  for (const [target,need] of links.mondNeeds) for(const id of need.ids) {
    assert.ok(byId.has(id) && mainOrder.indexOf(id)<mainOrder.indexOf(target),id+" → "+target);
    edges++;
  }
  assert.equal(edges,159);
  assert.deepEqual(links.mondNeeds.get(429).ids,links.swords);
  assert.deepEqual(links.mondNeeds.get(91).ids,[84728]);
  assert.deepEqual(links.mondNeeds.get(7372).ids,links.cases);
  assert.deepEqual(links.mondNeeds.get(6544).ids,links.tablets);
  assert.equal(links.mondNeeds.get(95659),undefined);
  assert.deepEqual(ids(route("seals")),[...links.sealCandidates,95659]);
  for(const [agate,box] of links.agateChests) {
    assert.equal(at(agate).name,"绯红玉髓");
    assert.equal(at(agate).script.field,"check");
    assert.equal(at(box).script.field,"collect");
    assert.deepEqual(links.mondNeeds.get(agate).ids,[box]);
  }
});

test("Dragonspine separates the wind investigation from the final visit below the nail",()=>{
  assert.deepEqual(campChoices(at(7179)),["start","gust"]);
  assert.deepEqual(campChoices(at(85813)),["gust"]);
  assert.deepEqual(campChoices(at(7444)),["report"]);
  assert.equal(campSteps(plan,at(7179),"report"),undefined);
  assert.equal(campSteps({...plan,mapId:36},at(6432),"report"),undefined);
  assert.equal(campSteps({...plan,references:new Map()},at(7179),"start"),undefined);
  assert.deepEqual(campChoices(old.all.points[0]),[]);
  const ref=id=>plan.references.get(id) ?? plan.anchors.find(a=>a.id===id) ?? at(id);
  for(const [id,key,ids] of [[7179,"start",[6538,7120]],[85813,"gust",[6537,71012,6538,7120]],
      [6432,"report",[6609,6432,6538,7120]]]) {
    const {steps}=campSteps(plan,at(id),key);
    assert.ok(steps.every(v=>v.manual));
    assert.deepEqual(steps.map(xy),ids.map(i=>xy(ref(i))));
    assert.match(steps.at(-1).tip,{start:/奇怪的冰/,gust:/气流/,report:/山顶/}[key]);
  }
  assert.match(mondDeparture(at(85813),blank),/风口/);
  assert.doesNotMatch(mondDeparture(at(85813),{...blank,mondDone:["gust"]}),/风口/);
});

test("The six thaw sites use fifteen exact red quartz pins and separate lower and upper unlocks",()=>{
  const rocks=[[6826,6735,6770,6764],[69700,69699,69698,69697],[6679,6713,7394,7390],[7393],[7395],[7392]];
  const keys=["tree","pit","lake","first","second","third"];
  for(const [i,id] of [...links.shards,...links.summit].entries()) {
    const p=at(id),site=iceSite(id);
    assert.equal(site.key,keys[i]);
    const steps=quartzSteps(plan,p);
    assert.equal(steps.length,rocks[i].length*2);
    for (const [j,rock] of rocks[i].entries()) {
      assert.deepEqual(xy(steps[j*2]),xy(plan.references.get(rock)));
      assert.deepEqual(xy(steps[j*2+1]),xy(p));
    }
    assert.ok(steps.every(v=>v.manual && v.mode==="walk"));
    assert.equal(quartzSteps({...plan,references:new Map()},p),undefined);
    assert.equal(quartzSteps({...plan,mapId:36},p),undefined);
    if(i>=3) {
      assert.match(mondDeparture(p,blank),/忍冬之树、近郊地下、星荧洞底/);
      assert.match(mondDeparture(p,{...blank,mondDone:keys.slice(0,3)}),/弓箭/);
    }
  }
  for(const p of main.points.filter(p=>p.chapter.name==="西湖暖灵")) {
    assert.deepEqual(mondKeys(p),[]);
    assert.match(mondDeparture(p,blank),/暖仙灵/);
  }
  for(const p of route("fangs").points) assert.deepEqual(mondKeys(p),["tooth"]);
  assert.match(mondDeparture(at(6432),blank),/山顶三枚/);
  assert.deepEqual(savedMond(["lake","pit","pit","__proto__",null]),["pit","lake"]);
  assert.deepEqual([mondCount(5,5),mondCount(6,5),mondCount(-1,2),mondCount(1.5,5)],[5,0,0,0]);
  assert.match(foxHint(4),/两颗树莓/);
  assert.match(foxHint(5),/服务器日刷新/);
});
