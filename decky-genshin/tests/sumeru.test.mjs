import test from "node:test";
import assert from "node:assert/strict";
import { sumeru, extra } from "./sumeru.mjs";
import { fieldGrid, nurseries, roomGrid } from "../src/sumeruGrids.ts";
import { SUMERU, compareWalks } from "../src/smartRoute.ts";
import { fromSurface, returnPath } from "../src/returnPath.ts";
import { notebooks, atGate, savedMemos, sumeruVisit, sumeruReview, rainStashes } from "../src/sumeruProgress.ts";
import { sumeruStages, zones, passages } from "../src/sumeruStages.ts";
import { obelisks, stoneTypes, sumeruTips } from "../src/sumeruTips.ts";
import {
  requirementsAt, mechanisms, companions, locks, pictures, room, latePictures,
  pieces, devices, chessPrizes, slates, spirits, buds, localPair, localSource, sourcePages, stoneSets,
} from "../src/sumeruLinks.ts";

const {plan,main,route,original,source}=sumeru();
const ids=r=>Array.from(r.points,p=>p.id);
const walk=ids(main);
const all=[...main.points,...route("rocks").points,...route("crates").points];
const pins=new Map(all.map(p=>[p.id,p]));
const needs=id=>requirementsAt(id,main.points,stoneTypes,obelisks);
const before=(first,second)=>{
  const a=walk.indexOf(first),b=walk.indexOf(second);
  assert.ok(a>=0 && b>a,first+" before "+second);
};
const sequence=values=>values.slice(1).forEach((id,i)=>before(values[i],id));
const groups=r=>new Set(Array.from(r.points,p=>p.sectionId));

test("Sumeru keeps the old chapters and coordinates, adds each distinct public marker once",()=>{
  assert.equal(plan.id,SUMERU);
  assert.equal(plan.all,original.all);
  assert.equal(plan.sections,original.sections);
  assert.equal(plan.sections.length,103);
  assert.equal(new Set(ids(plan.all)).size,594);
  assert.equal(main.points[0].anchor.id,28704);
  assert.equal(main.points[0].anchor.kind,"statue");
  assert.equal(main.points[0].id,28835);
  assert.equal(plan.variants.length,23);
  assert.equal(main.points.length,2202);
  assert.equal(groups(main).size,320);
  assert.equal(main.points.filter(p=>p.layer).length,820);
  assert.equal(all.length,2767);
  assert.equal(pins.size,all.length);
  assert.equal(source.all.points.length,1954);
  const rows=[...source.all.points.map(p=>[p.id,p.x,p.y]),...extra.points];
  assert.equal(rows.length,all.length);
  for (const [id,x,y] of rows) {
    assert.equal(pins.get(id)?.x,x,String(id));
    assert.equal(pins.get(id)?.y,y,String(id));
  }
  assert.equal(new Set(all.map(p=>p.script.no)).size,all.length);
  for (const [id] of extra.references) assert.ok(!pins.has(id));
  const old=new Set(ids(plan.all));
  assert.ok([...old].every(id=>walk.includes(id)));
  assert.deepEqual(ids(route("added")),walk.filter(id=>!old.has(id)));
  const details=compareWalks(plan.all,main,{confirmed:[],visited:[],cursor:{}},ids(plan.all)[37]);
  assert.equal(details.added,1608);
  assert.equal(walk[details.match.newStop-1],details.anchor);
  const parts=zones.map(zone=>route("zone:"+zone));
  assert.deepEqual(parts.map(r=>r.points.length),[819,557,473,353]);
  assert.deepEqual(parts.map(r=>groups(r).size),[101,87,77,55]);
  assert.deepEqual(parts.flatMap(ids),walk);
});

test("all projections keep ordinals, manually confirmed stops and the approach to the correct floor",()=>{
  const sizes={oculi:271,shrines:10,music:26,remarkable:115,aranara:76,pictures:28,locks:17,
    nursery:12,withering:49,stones:126,chess:19,slates:8,plumes:36,trees:16,inscriptions:4,rocks:500,crates:65};
  for (const [name,count] of Object.entries(sizes)) assert.equal(route(name).points.length,count,name);
  const floors=new Map(extra.floors.flatMap(([, ,title,,members])=>members.map(id=>[id,title])));
  const marks=new Map(extra.references.map(([id,x,y])=>[id,[x,y]]));
  const memos=notebooks.flatMap(n=>n.items.map(m=>m.key));
  assert.equal(new Set(memos).size,51);
  assert.deepEqual(savedMemos(["a","gold","gold",3]),["gold"]);
  assert.deepEqual(savedMemos("gold"),[]);
  for (const [,path,title,members] of sumeruStages) {
    assert.ok(members.length && path.length,title);
    const names=members.map(id=>floors.get(id)).filter(Boolean);
    assert.ok(new Set(names).size<=1,title);
    for (const id of members) {
      const pin=pins.get(id);
      if (pin.chapter.gate) assert.ok(atGate(pin),String(id));
      if (floors.has(id)) assert.ok((pin.chapter.name+pin.chapter.note).includes(floors.get(id)),String(id));
    }
  }
  for (const r of plan.variants) {
    const seen=new Set();
    assert.equal(r.mapId,2);
    assert.equal(new Set(ids(r)).size,r.points.length);
    for (const [i,p] of r.points.entries()) {
      const {via,field,manual,no,entrance}=p.script;
      assert.equal(no,pins.get(p.id).script.no);
      assert.equal(field,pins.get(p.id).script.field);
      assert.ok(manual && p.tip && !/undefined|NaN|\{\{/.test(p.tip));
      const first=!i || p.sectionId!==r.points[i-1].sectionId;
      assert.equal(via.length>0,first);
      if (!first) continue;
      assert.ok(!seen.has(p.sectionId));
      seen.add(p.sectionId);
      const [start,...path]=entrance.split("/").map(Number);
      assert.equal(p.anchor.id,start);
      assert.equal(via[0].mode,"teleport");
      assert.deepEqual([via[0].x,via[0].y],[p.anchor.x,p.anchor.y]);
      assert.equal(via.length,path.length+1);
      for (const [n,id] of path.entries()) {
        const v=via[n+1];
        assert.deepEqual([v.x,v.y],marks.get(id));
        assert.equal(v.name,id===39266 ? passages[id]+(p.id===39277 ? " · 上楼" : " · 左侧下行") : passages[id]);
        assert.equal(v.mode,"walk");
        assert.ok(v.manual && v.neededFor.includes(p.id));
        assert.equal(v.t,undefined);
      }
    }
  }
});

test("underground starts have complete surface access with no fabricated or auto-confirmed intermediate stops",()=>{
  const xy=p=>p.x+","+p.y;
  const surface=new Set(source.anchors.filter(x=>!x.layer).map(xy));
  const valid=new Set([...source.anchors.map(xy),...extra.references.map(([,x,y])=>x+","+y)]);
  const starts=new Set(all.filter(p=>p.anchor.layer).map(p=>p.anchor.id));
  assert.equal(starts.size,31);
  assert.deepEqual(new Set(plan.entrances.keys()),starts);
  for(const [id,steps] of plan.entrances) {
    assert.ok(surface.has(xy(steps[0])),String(id));
    assert.equal(steps[0].mode,"teleport");
    assert.equal(xy(steps.at(-1)),xy(source.anchors.find(a=>a.id===id)));
    for(const v of steps.slice(1)) {
      assert.ok(valid.has(xy(v)),String(id));
      assert.equal(v.mode,"walk");
      assert.ok(v.manual && v.tip && v.name);
      assert.equal(v.t,undefined);
    }
  }
  for(const r of plan.variants) for(const [i,p] of r.points.entries()) {
    if(!p.anchor.layer)continue;
    const walk=plan.entrances.get(p.anchor.id);
    for(const stage of [0,p.script.via.length]) {
      const path=returnPath(r,i,stage,plan);
      const alt=fromSurface(path,walk);
      assert.deepEqual(alt.steps.map(xy),[...Array.from(walk,xy),...path.steps.slice(1).map(xy)]);
      assert.equal(alt.end,path.end+walk.length-1);
      assert.equal(xy(alt.view.start),xy(walk[0]));
      assert.equal(alt.view.start.layer,0);
      assert.equal(fromSurface(alt,walk),undefined);
      assert.equal(fromSurface(path,walk.slice(0,-1)),undefined);
    }
  }
});

test("only filtered long overland legs use an extra transfer and field numbers stay consistent",()=>{
  const splits=plan.variants.flatMap(r=>r.points.flatMap((p,i)=>p.sectionId.split(":").length>4 && p.script.via.length ? [[r,i]] : []));
  assert.equal(splits.length,35);
  for (const [r,i] of splits) {
    const p=r.points[i], prev=r.points[i-1];
    assert.ok(!p.layer && !prev.layer && !p.anchor.layer && !p.script.entrance.includes("/"));
    assert.ok(Math.hypot(p.x-prev.x,p.y-prev.y)-Math.hypot(p.x-p.anchor.x,p.y-p.anchor.y)>=100);
  }
  for (const [name,id] of [["oculi",29162],["remarkable",31144]]) {
    const p=route(name).points.find(p=>p.id===id);
    assert.equal(p.script.via[0].mode,"teleport");
    assert.equal(pins.get(id).script.via.length,0);
  }
  for(const [id,no] of [[29088,1],[33505,6],[42035,102],[68361,11],[41948,5],[42229,13],[46968,32]]) {
    assert.equal(+pins.get(id).script.no.split(" ").at(-1),no);
  }
});

test("the tunnel uses the northern descent before the lower wind lift, and the oasis pillars share one reward",()=>{
  sequence([42031,42029,43432,42076,41843,48152,42028,48145,69845]);
  assert.equal(pins.get(48152).script.entrance,"41839/43032/49986");
  assert.equal(pins.get(48145).script.entrance,"41839/43032/49986/49988");
  const chest=pins.get(69845);
  assert.equal(chest.script.entrance,"41839/43032/49986/49988/49989");
  assert.equal(chest.script.no,"普通箱 218");
  assert.match(chest.chapter.name,/中层/);
  assert.equal(chest.script.field,"collect");
  assert.equal(pins.get(48145).script.field,"check");
  assert.deepEqual(needs(69845)[0].ids,[48145]);
  assert.deepEqual(needs(48176)[0].ids,[42118,48177]);
  assert.equal(pins.get(48176).script.field,"collect");
});

test("the northwest stone door is opened from inside and each floor keeps its own approach",()=>{
  sequence([36202,36972,37097,36927,41252,36773,37096,36205,37095]);
  before(36887,36216);
  assert.equal(pins.get(36887).script.relatedId,36216);
  assert.match(pins.get(36216).tip,/挑战.*岩石/);
  assert.match(pins.get(42095).tip,/沙虫/);
  assert.match(pins.get(36215).tip,/渡厄厅/);
  assert.equal(pins.get(36202).script.entrance,"36694/52038");
  for(const id of [36773,37096,36205,37095]) {
    assert.equal(pins.get(id).script.entrance,"36694/52038/52040");
    assert.match(pins.get(id).chapter.note,/风场/);
  }
  const starts=plan.entrances;
  for(const id of [36694,36702]) {
    const walk=starts.get(id);
    const east=source.anchors.find(a=>a.id===36696);
    assert.deepEqual([walk[0].x,walk[0].y],[east.x,east.y]);
    assert.equal(walk[1].name,"赤王陵正门");
    assert.ok(walk.some(v=>v.tip.includes("开棺")));
  }
  assert.equal(pins.get(37011).script.entrance,"36692/36712");
});

test("return navigation replays shared entrances even at an interior target in a filtered route",()=>{
  for (const r of plan.variants) {
    let via;
    for (const [i,p] of r.points.entries()) {
      if (p.script.via.length) via=p.script.via;
      const result=returnPath(r,i,p.script.via.length,plan);
      const path=result.steps.map(v=>[v.x,v.y]);
      const expected=[...Array.from(via,v=>[v.x,v.y]),[p.x,p.y]];
      assert.deepEqual(path,expected,r.id+" "+p.id);
      assert.equal(result.progress.collected.length,0);
      assert.equal(result.view.points.length,1);
    }
  }
});

test("all linked sources exist, actions never claim their rewards and all non-fungible dependencies come first",()=>{
  assert.equal(main.points.filter(p=>p.script.field==="check").length,189);
  for (const [a,b] of [...mechanisms,...companions]) {
    before(a,b);
    assert.equal(pins.get(a).script.relatedId,b);
    assert.ok(needs(b).some(n=>n.ids.includes(a)));
    if (mechanisms.has(a)) assert.equal(pins.get(a).script.field,"check");
  }
  for (const p of all) for (const g of needs(p.id)) {
    assert.ok(g.ids.length && new Set(g.ids).size===g.ids.length,g.name);
    for (const id of g.ids) {
      assert.ok(id!==p.id && walk.includes(id));
      if (!obelisks[p.id] && walk.includes(p.id)) before(id,p.id);
    }
  }
  assert.equal(Object.keys(sumeruTips).filter(key=>!pins.has(+key)).length,0);
  for (const p of all) {
    if (sumeruTips[p.id]) assert.ok(p.tip.includes(sumeruTips[p.id]),String(p.id));
    if (["指引仙灵","须弥解谜","限时挑战","草神瞳","须弥地灵龛","旋曜玉帛","奇馈宝箱","净光翎"].includes(p.name))
      assert.ok(sumeruTips[p.id],String(p.id));
  }
  for (const i of ids(route("aranara"))) assert.ok(sumeruTips[i]);
});

test("forest gates separate the first cave, later riddle, seals, clipboard and all fifteen room chests",()=>{
  const aranara=ids(route("aranara"));
  assert.equal(aranara.filter(id=>pins.get(id).name.endsWith("游戏")).length,12);
  sequence([33409,31167,31166,31165,28796,28900]);
  assert.equal(atGate(pins.get(33409)).key,"forest");
  assert.equal(atGate(pins.get(31166)).key,"cured");
  sequence([29036,29037,31157]);
  sequence([31177,31179,31178,29186,29185]);
  assert.deepEqual(needs(29186)[0].ids,[31177,31179,31178]);
  assert.match(route("oculi").points.find(p=>p.id===29186).tip,/三个草靶/);
  assert.equal(atGate(pins.get(29244)).key,"portal");
  for (const [id,target] of [[31189,29250],[31201,29189],[31175,31152],[28986,31169]]) {
    assert.equal(pins.get(id).script.relatedId,target);
    assert.equal(pins.get(id).script.field,"check");
    assert.equal(pins.get(target).script.field,"collect");
  }
  for (const id of locks) before(id,29335);
  for (const id of room) {
    const [images,friends]=needs(id);
    assert.deepEqual(images.ids,pictures);
    assert.equal(friends.ids.length,64);
    assert.deepEqual([...friends.ids],aranara.filter(id=>!pins.get(id).name.endsWith("游戏")));
    assert.match(images.tip,/层岩巨渊/);
  }
  sequence([28787,...latePictures]);
  for (const id of [33015,47092]) assert.equal(sumeruReview(pins.get(id)),"coop");
  for (const id of [...rainStashes,31147,31149]) assert.equal(sumeruReview(pins.get(id)),"dream");
  for (const id of [34414,...latePictures]) assert.equal(sumeruVisit(id).reason,"day");
  assert.equal(sumeruVisit(47101),undefined);
});

test("rotated nursery paths cover each cell exactly once between the two flowers",()=>{
  assert.deepEqual(nurseries.map(c=>c.length-1),[16,17,18,19,19,22,23,28,34,35,37,41]);
  const grids=[
    "X####../....###/......#/......#/..O####/...##..",
    "..##./.X###/.####/##O##/###..",
    "..##../..##../######/####X#/...O##",
    "X..../#.###/#####/##.##/..#O#/..###",
    ".#####/.#..##/###X##/###O##",
    "...###/####X#/######/.#..../###O../###...",
    "##X.../###.../#...../######/##.###/##O###",
    "...###./...#X#./.##.##./#####../###O###/..#####/....##.",
    "...##.../...###../####.###/####.X##/...####./.###..#./.#O####./.##.....",
    "....###/....#X#/#######/#######/###O###/##..###/.####..",
    ".####./.####./.####./.X###./######/######/######/##..O#",
    "...X..../...####./...####./######../######../##.#####/########/....###./....O##.",
  ];
  for (const [i,path] of nurseries.entries()) {
    let expected=grids[i].split("/");
    for(let turn=0;turn<=4;turn++) {
      const {width,height,cells}=fieldGrid(path,turn);
      const grid=Array.from({length:height},()=>Array(width).fill("."));
      for (const [j,{x,y}] of cells.entries()) {
        if (j) assert.equal(Math.abs(x-cells[j-1].x)+Math.abs(y-cells[j-1].y),1);
        assert.equal(grid[y][x],".");
        grid[y][x]=j===0 ? "O" : j===path.length-1 ? "X" : "#";
      }
      assert.deepEqual(grid.map(row=>row.join("")),expected);
      expected=Array.from(expected[0],(_,j)=>expected.map(row=>row[j]).reverse().join(""));
    }
  }
});

test("chest diagrams use the same numbers, orientation and separate markers across projections",()=>{
  const grid=roomGrid(room.map(id=>pins.get(id)));
  assert.equal(grid.length,15);
  for (const [i,p] of grid.entries()) {
    assert.ok(p.x>=12 && p.y>=12 && p.x<=238 && p.y<=238);
    for (const q of grid) if (p.id!==q.id) {
      assert.ok(Math.hypot(p.x-q.x,p.y-q.y)>22,p.id+" / "+q.id);
      for (const key of ["x","y"]) assert.equal(Math.sign(p[key]-q[key]),
        Math.sign(pins.get(p.id)[key]-pins.get(q.id)[key]));
    }
    for (const r of plan.variants) {
      const target=r.points.find(t=>t.id===p.id);
      if (target) assert.equal(target.tip,"宝箱房 "+(i+1)+"/15。"+sumeruTips[p.id]);
    }
  }
  assert.equal(new Set(room.map(id=>sumeruTips[id])).size,15);
  for (const p of main.points.filter(p=>["苦离果","忧昙花"].includes(p.name))) assert.ok(sumeruTips[p.id]);
});

test("handwritten landmarks reach the actual overlay on every projection, including all guarded chests",()=>{
  const cues=new Set(Object.keys(sumeruTips).map(Number));
  assert.equal(cues.size,2731);
  for(const id of cues) assert.ok(pins.has(id),String(id));
  const grouped=new Set(["野外的苗圃","元能尖碑","神秘的石板"]);
  for (const r of plan.variants) for(const p of r.points) {
    assert.ok(p.tip && p.tip===p.script.tip);
    if (cues.has(p.id)) assert.ok(p.script.tip.includes(sumeruTips[p.id]),String(p.id));
    else assert.ok(grouped.has(p.name),String(p.id));
    assert.doesNotMatch(p.tip,/清场后开|undefined|\{\{/);
  }
  assert.match(pins.get(28836).tip,/黄花/);
  assert.match(pins.get(36815).tip,/高台/);
  assert.match(pins.get(36845).tip,/木阶/);
  assert.match(pins.get(46951).tip,/翼部/);
});

test("Place of Rebirth drains before both underground beam controls, separate from the upper Pyro puzzle",()=>{
  sequence([36926,36945,52036,52035]);
  for (const id of [36945,52036,52035]) {
    const p=pins.get(id);
    assert.equal(p.script.field,"check");
    assert.equal(p.chapter.gate,"birth");
    assert.equal(p.script.entrance,"36701/52030/52031");
    if(id!==36945) assert.deepEqual(needs(id)[0].ids,[36945]);
  }
  assert.equal(pins.get(36926).script.entrance,"36701");
  assert.match(pins.get(36945).tip,/四支/);
  assert.match(pins.get(52035).tip,/同时/);
});

test("desert switches run in puzzle order, preserve printed numbers and keep the reward with its steps",()=>{
  const groups=[
    [42114,[77774,43419,43417,43418],[17,16,14,15]],
    [31126,[29008,29009,29010],[12,11,13]],
    [62468,[48207,46818,48206],[95,96,97]],
    [36924,[48073,48074,48072],[55,56,54]],
    [36954,[48057,48059,48058],[9,10,11]],
    [62466,[36943,48077,48078,48079],[23,24,25,26]],
  ];
  for (const [end,actions,numbers] of groups) {
    const index=walk.indexOf(end);
    assert.deepEqual(walk.slice(index-actions.length,index),actions);
    assert.deepEqual(needs(end)[0].ids,actions);
    assert.equal(pins.get(end).script.field,"collect");
    const hints=new Set();
    for (const [i,id] of actions.entries()) {
      const p=pins.get(id);
      assert.equal(p.script.field,"check");
      assert.equal(p.script.relatedId,end);
      assert.ok(p.script.no.endsWith(" "+numbers[i]));
      assert.equal(p.sectionId,pins.get(end).sectionId);
      if (end===42114) assert.ok(p.tip.startsWith("第 "+(i+1)+" 座"));
      hints.add(p.tip);
    }
    assert.equal(hints.size,actions.length);
  }
  assert.match(pins.get(39552).tip,/一堆残骸/);
  assert.match(pins.get(48073).tip,/对角两堆/);
  assert.match(pins.get(43418).tip,/宝箱两侧/);
  before(36954,37160);
  before(29184,29008);
  before(62468,46567);
  before(37138,36943);
  before(62466,36878);
});

test("rainforest and desert shared rewards are distinct from their individual puzzle steps",()=>{
  const balloons=[33505,33508,33507,33509,33506,29088];
  sequence(balloons);
  assert.deepEqual(balloons.map(id=>pins.get(id).script.field),[...Array(5).fill("check"),"collect"]);
  for (const id of balloons.slice(0,-1)) assert.equal(mechanisms.get(id),29088);
  for (const [i,slate] of slates.entries()) {
    const box=[42041,42017,42019,42039,42035,42021][i];
    assert.equal(walk.indexOf(box)+1,walk.indexOf(slate));
    assert.ok(needs(slate).some(g=>g.ids.includes(box)));
  }
  for (let id=29299;id<=29306;id++) {
    const helper=companions.get(id);
    assert.equal(pins.get(id).name,"死域");
    assert.match(pins.get(id).tip,/镜/);
    assert.equal(walk.indexOf(helper),walk.indexOf(id)+1);
    assert.ok(needs(helper).some(g=>g.name==="同塔种子镜" && g.ids.includes(id)));
  }
  const seeds=needs(29157)[0];
  assert.deepEqual(new Set(seeds.ids),new Set(ids(route("nursery"))));
  assert.match(seeds.tip,/不用集齐/);
  for (const p of main.points) assert.doesNotMatch(p.tip,/核对高低差和守卫后确认/);
});

test("local puzzle shortcuts cover the complete cluster and reject intervening stops and overlapping floors",()=>{
  const compact=[29186,29189,29250,31133,36939,36924,36925,42166,42167,42168,43432,43434,46923,62466,36954,31126,62468];
  let count=0;
  for (const id of compact) {
    const p=pins.get(id);
    const linked=main.points.filter(source=>source.script.relatedId===id);
    assert.ok(linked.length);
    for (const source of linked) {
      assert.ok(localSource(main.points,walk.indexOf(source.id),p),String(source.id));
      count++;
    }
  }
  assert.equal(count,47);
  const target=pins.get(29186), order=[31177,31179,31178];
  const options=sourcePages(order.toReversed(),main.points,target,[],[],false);
  assert.deepEqual(options[0].items.map(o=>o.data),order);
  const [first,second,third]=order.map(id=>pins.get(id));
  const can=(middle,reward=target)=>localSource([first,middle,third,target],0,reward);
  assert.ok(can(second));
  assert.ok(!can({...second,sectionId:"another"}));
  assert.ok(!can({...second,layer:0}));
  assert.ok(!can({...second,script:{...second.script,entrance:"different"}}));
  assert.ok(!can({...second,script:{...second.script,field:"collect"}}));
  assert.ok(!can({...second,script:{...second.script,via:first.script.via}}));
  assert.ok(!can(second,{...target,layer:0}));
  assert.ok(!can(second,{...target,x:first.x+51}));
  assert.ok(!can(pins.get(31167)));
});

test("a return to Tunigi Hollow opens the barrier before the mayflies, without conflating the two chests",()=>{
  const barrier=pins.get(47029),flies=pins.get(46883);
  sequence([46838,47029,46883,46913]);
  assert.equal(walk.indexOf(47029)+1,walk.indexOf(46883));
  assert.equal(barrier.sectionId,flies.sectionId);
  assert.equal(flies.script.no,"灵光游蜉 1");
  assert.equal(barrier.script.relatedId,46883);
  assert.deepEqual(needs(46883)[0].ids,[47029]);
  assert.match(barrier.tip,/草种子.*草环.*一轮/);
  assert.match(flies.tip,/三只.*带回/);
  assert.ok(flies.y<barrier.y);
  for(const p of [barrier,flies]) {
    assert.equal(atGate(p).key,"tree");
    assert.equal(p.script.field,"collect");
  }
  assert.equal(localPair(barrier,flies),false);
  for(const [flower,fly] of [[46879,47017],[46881,47018],[46880,46882]]) {
    assert.equal(walk.indexOf(flower)+1,walk.indexOf(fly));
    assert.match(pins.get(fly).tip,/晚|夜/);
    assert.ok(localPair(pins.get(flower),pins.get(fly)));
  }
});

test("the one-mora mounds and Tanit storeroom signs distinguish neighbouring chests",()=>{
  const dig=needs(33411)[0].ids.map(id=>pins.get(id));
  assert.equal(dig.length,9);
  assert.equal(new Set(dig.map(p=>p.tip)).size,9);
  assert.ok(dig.every(p=>p.tip.includes("一摩拉") && p.tip.includes("藏宝图")));
  const [s,e,n,w]=[43410,43495,43494,43496].map(id=>pins.get(id));
  for(const [p,side] of [[s,"南"],[e,"东"],[n,"北"],[w,"西"]]) {
    assert.ok(p.tip.includes(side+"侧"));
    assert.equal(p.script.field,"collect");
    assert.equal(atGate(p).key,"tanit");
  }
  assert.ok(n.y<e.y && n.y<w.y && s.y>e.y && s.y>w.y);
  assert.ok(w.x<n.x && w.x<s.x && e.x>n.x && e.x>s.x);
});

test("desert and forest encounters retain their own rewards, rooms and prerequisites",()=>{
  sequence([37105,39278,39276,39277]);
  const top=pins.get(39277);
  assert.notEqual(top.sectionId,pins.get(39276).sectionId);
  assert.match(top.chapter.name,/顶层/);
  assert.equal(top.script.via.length,2);
  for (const room of [37105,39278,39276]) assert.match(pins.get(room).chapter.name,/下层/);
  sequence([37000,37130,37067,37035,36870]);
  assert.deepEqual(needs(37130)[0].ids,[37000]);
  assert.deepEqual(needs(36733)[0].ids,[37020,37021]);
  assert.deepEqual(needs(42174)[0].ids,[42173,42175]);
  sequence([29335,33502,28960,28765,28795]);
  assert.ok([33502,28960,28765].every(id=>needs(28795).some(n=>n.ids.includes(id))));
  const seal=pins.get(41934);
  assert.equal(seal.layer,1);
  assert.equal(seal.sectionId,pins.get(42060).sectionId);
  assert.equal(seal.script.no,"圣章石 69");
  assert.equal(route("stones").points.find(p=>p.id===41934).layer,1);
});

test("the three drum chests, three jumping rewards and center chest are seven separate collections",()=>{
  const drums=[46903,46904,46905], jumps=[47012,46853,46852];
  assert.deepEqual(needs(46856).map(n=>n.ids),[drums,jumps]);
  for (const id of [...drums,...jumps,46856]) {
    assert.equal(pins.get(id).script.field,"collect");
    assert.equal(pins.get(id).chapter.gate,undefined);
    assert.match(pins.get(id).tip,/箱/);
  }
  const patterns=["1、4、6、7","1、3、5、7","3、6"];
  for(const [i,id] of jumps.entries()) {
    const drumTip=pins.get(drums[i]).tip, jumpTip=pins.get(id).tip;
    assert.ok(drumTip.includes(patterns[i]) && jumpTip.includes(patterns[i]));
    assert.match(drumTip,i===2 ? /其余每圈普攻/ : /只在第/);
    assert.match(jumpTip,i===2 ? /越过/ : /只踩/);
    assert.equal(walk[walk.indexOf(id)-1],drums[i]);
    assert.deepEqual(needs(id)[0].ids,[drums[i]]);
    assert.equal(pins.get(id).script.relatedId,46856);
  }
});

test("long source lists keep every outstanding pin accessible without hiding pending retries",()=>{
  const friends=needs(28787).at(-1).ids;
  const pages=sourcePages(friends,main.points,pins.get(28787),[friends[0]],[friends[1]],false);
  assert.equal(pages.length,6);
  assert.ok(pages.every(p=>p.items.length<=12));
  const items=pages.flatMap(p=>p.items);
  assert.deepEqual(items.map(p=>p.data),[...friends.slice(2),friends[1]]);
  assert.ok(items.at(-1).pending);
  const target=pins.get(36977);
  const stones=needs(target.id)[0].ids;
  const all=sourcePages(stones,main.points,target,[],[],true).flatMap(p=>p.items);
  assert.equal(all.length,stones.length);
  assert.equal(all[0].access,0);
  assert.equal(all[0].area,0);
  assert.deepEqual(sourcePages(stones,main.points,target,stones,[],true),[]);
});

test("18 recommended sets cover all 108 stones exactly once without hiding alternative glyphs",()=>{
  assert.equal(stoneSets.size,18);
  assert.deepEqual([...stoneSets.values()].flat().sort((a,b)=>a-b),Object.keys(stoneTypes).map(Number));
  for (const [id,set] of stoneSets) {
    assert.equal(set.length,6);
    assert.deepEqual(set.map(n=>stoneTypes[n]).sort(),obelisks[id].split(" ").sort());
    for (const need of needs(id)) {
      const primary=need.ids.filter(n=>set.includes(n));
      assert.ok(primary.length>0);
      assert.deepEqual([...need.suggested].sort(),[...primary].sort());
      const list=(confirmed,visited)=>sourcePages(need.ids,main.points,pins.get(id),confirmed,visited,true).flatMap(p=>p.items);
      const free=list([],[]);
      assert.equal(free.length,need.ids.length);
      assert.ok(free.slice(0,primary.length).every(row=>primary.includes(row.data)&&row.suggested));
      assert.ok(list(primary,[]).every(row=>!row.suggested && !primary.includes(row.data)));
      const mixed=list([],primary);
      assert.ok(mixed.slice(-primary.length).every(row=>row.suggested && row.pending));
      assert.ok(mixed.slice(0,-primary.length).every(row=>!row.pending));
    }
  }
});

test("each obelisk can be paid in order by exact type and the stone walk balances at both deserts",()=>{
  const stock=new Map();
  let sites=0;
  for (const id of ids(route("stones"))) {
    const stone=stoneTypes[id];
    if (stone) { stock.set(stone,(stock.get(stone)??0)+1); continue; }
    const recipe=obelisks[id].split(" ");
    assert.equal(recipe.length,6);
    assert.equal(needs(id).length,new Set(recipe).size);
    const labels=Array.from(new Set(recipe),t=>t+(recipe.filter(s=>s===t).length===2 ? "×2" : ""));
    assert.ok(pins.get(id).tip.startsWith("复原需"+labels.join("、")+"。"));
    for (const name of recipe) {
      assert.ok(stock.get(name)>0,id+" "+name);
      stock.set(name,stock.get(name)-1);
    }
    sites++;
    if (sites===10 || sites===18) assert.ok([...stock.values()].every(n=>n===0));
  }
  assert.equal(sites,18);
  sequence([37025,37024,37023,39456]);
  for (const source of [37020,37021]) for (const box of [36865,36866]) before(source,box);
  sequence([48088,37010,48085,37019,36965]);
  for (const id of [43579,43580]) {
    assert.equal(atGate(pins.get(id)).key,"gurabad");
    assert.deepEqual(needs(id)[0].ids,[41931]);
  }
});

test("Hadramaveth and northern desert distinguish sources, pickups and nearby rewards",()=>{
  for (const piece of pieces) for (const device of devices) before(piece,device);
  for (const [device,box] of chessPrizes) before(device,box);
  for (const [i,id] of slates.entries()) before(id,i<3?42043:42044);
  sequence([47099,47101,47100,46945]);
  for (const [tree,plume] of spirits) {
    assert.ok(localPair(pins.get(tree),pins.get(plume)));
    assert.equal(walk.indexOf(plume),walk.indexOf(tree)+1);
    assert.ok(!localPair(pins.get(tree),{...pins.get(plume),layer:2}));
    assert.ok(!localPair(pins.get(tree),{...pins.get(plume),x:pins.get(tree).x+35}));
  }
  for (const tree of [46867,46869]) assert.deepEqual(needs(tree)[0].ids,buds);
});
