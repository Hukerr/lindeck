import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as courses from "../src/courses.ts";
import * as planner from "../src/planner.ts";
import * as liyue from "../src/liyueTour.ts";
import * as routes from "../src/routes.ts";
import * as smart from "../src/smartRoute.ts";
import * as collection from "../src/collection.ts";
import * as journey from "../src/journey.ts";
import * as visits from "../src/inazumaVisits.ts";
import * as inazumaProgress from "../src/inazumaProgress.ts";
import * as fontaineProgress from "../src/fontaineProgress.ts";
import * as sumeruProgress from "../src/sumeruProgress.ts";
import { addSumeruWalks } from "./sumeru.mjs";
import * as mondLinks from "../src/mondLinks.ts";
import * as mondProgress from "../src/mondProgress.ts";
import { mondPlan } from "./mond.mjs";
import * as natlanLinks from "../src/natlanLinks.ts";
import * as northProgress from "../src/northProgress.ts";
import * as natlanProgress from "../src/natlanProgress.ts";
import { natlanPlan } from "./natlan.mjs";
import { fontainePlan } from "./fontaine.mjs";
import { addWalks } from "./inazuma.mjs";

// Load the real plan factory and UI without starting Steam or registering a plugin.
const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const jsx=(type,props)=>({type,props});
const mods={
  "./courses":courses, "./planner":planner, "./liyueTour":liyue, "./routes":routes,
  "./inazumaProgress":inazumaProgress,
  "./smartRoute":smart, "./collection":collection, "./inazumaVisits":visits, "./sumeruProgress":sumeruProgress, "./inazumaWalk":{addInazumaWalks:addWalks},
  "@decky/api":{definePlugin:()=>{},callable:()=>()=>{}}, "./compass":{font:size=>size+"px"}, "./vision":{}, "@decky/ui":{DialogButton:"button",DropdownItem:"select"},
  "react/jsx-runtime":{jsx,jsxs:jsx}, "react-icons/fa":{}, "./AtlasMap":{AtlasMap:"map"},
  "./NorthPanel":{},"./northProgress":northProgress,
  "./MondPanel":{},"./mondLinks":mondLinks,"./mondProgress":mondProgress,"./mondWalk":{mondPlan},
  "./NatlanPanel":{},"./natlanLinks":natlanLinks,"./natlanProgress":natlanProgress,"./natlanWalk":{natlanPlan},
  "./FontainePanel":{},"./fontaineProgress":fontaineProgress,"./fontaineWalk":{fontainePlan}, "./sumeruWalk":{addSumeruWalks}, "./SumeruPanel":{}, "./FieldPanel":{}, "./QuestPanel":{},
  "./InazumaPanel":{}, "./LiyuePanel":{}, "./SmartRoutes":{}, "./guide":{},
  "./journey":journey, "./Controls":{}, "./TaskReturn":{}, "./hud":{},
};
function compile(name,append="",imports=mods) {
  const exports={};
  const js=ts.transpileModule(read(name)+append,{fileName:name,compilerOptions:{
    target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,
  }}).outputText;
  vm.runInNewContext(js,{exports,require:id=>{
    if (id.endsWith(".json")) return {default:JSON.parse(read(id))};
    assert.ok(id in imports,"Missing test module "+id);
    return imports[id];
  }},{filename:name});
  return exports;
}
for (const name of ["puzzleHelp","northWalk","nodBook","moonBook","snowBook","templeBook","fieldWalk","chasmSurface","mineRoutes","liyueStashes","liyueField","routeMenu"])
  mods["./"+name]=compile(name+".ts");
const {sectionGroups,currentSections,singleSections,regionOf,pointLabel,shortWalkMap}=mods["./routeMenu"];
// The pickers hold a local selection until the explicit action button.
let selection;
mods.react={useMemo:f=>f(),useState:x=>[selection??x,v=>{selection=v;}]};
const stops=mods["./RouteStops"]=compile("RouteStops.tsx");
mods["./RoutePicker"]=compile("RoutePicker.tsx");
const plans=compile("index.tsx","\nexport {createPlans};").createPlans();
const ly=plans.find(p=>p.id===liyue.LIYUE);
const seen=new Set(ly.all.points.slice(0,75).map(p=>p.id));

test("mechanism help is local to the puzzle, and timers are visible before the first jump",()=>{
  const {puzzleHelp}=mods["./puzzleHelp"];
  const points=new Map(plans.flatMap(p=>p.collection?.points??[]).map(p=>[p.id,p]));
  for (const [id,term] of [[429,"外圈"],[65217,"小炉"],[15698,"尖角"],[37008,"光束"],[54172,"取能"],[72004,"涂鸦"],[88596,"月灵"],[107137,"裂口"],[370096725,"小右"]]) {
    const note=puzzleHelp(points.get(id));
    assert.ok(note?.join("").includes(term),String(id));
  }
  assert.equal(puzzleHelp(points.get(11569)),undefined);
  for(const [id,term] of [[65076,"7秒"],[65067,"90秒"],[65041,"18桶"],[65062,"90秒"],[1970,"60秒"],[1997,"20秒"]]){
    const p=points.get(id);
    assert.ok(p.script.via.some(v=>v.mode!=="teleport"&&v.tip.includes(term)),String(id));
  }
  assert.match(points.get(65043).tip,/120秒.*16.*4.*4/);
  for (const id of [65073,29132]) assert.match(points.get(id).tip,/30秒.*5/);
});

test("the panel keeps prerequisites visible once when the map is missing, interrupted or showing a warp",()=>{
  const ui={...mods,react:{useState:s=>[s,()=>{}],useReducer:()=>[0,()=>{}],useEffect:()=>{}},
    "@decky/api":{...mods["@decky/api"],useQuickAccessVisible:()=>true},"./hud":compile("hud.ts")};
  const {Panel}=compile("index.tsx","\nexport {Panel};",ui);
  const route=ly.collection, index=route.points.findIndex(p=>p.id===11569), via=route.points[index].script.via;
  const reminder=liyue.liyueDeparture(route.points[index]);
  const guide={plan:ly,regional:route,route,ready:true,game:{id:0},settings:{ledger:{}},
    progress:{index,from:-1,visited:[],collected:[]},checkpoint:{index:0,total:via.length,via:via[0]},
    departureReminder:reminder,recentIndex:-1};
  function visible(node){
    if(Array.isArray(node)) return node.map(visible).join("");
    if(typeof node==="string") return node;
    if(node?.type==="img") return node.props.alt??"";
    if(node?.type==="canvas") return node.props["aria-label"]??"";
    return node?.props ? visible(node.props.children) : "";
  }
  for(const state of [{},{preview:"preview"},{tracking:true},{tracking:true,saveError:"写入失败"},
      {preview:"preview",detourReminder:"刚完成前置"},{tracking:true,checkpoint:{index:via.length,total:via.length}}]){
    const text=visible(Panel({guide:{...guide,...state}}));
    assert.equal(text.split(reminder).length,2);
    assert.equal(text.includes("出发前 · "),!state.preview && !state.tracking ||
      !!(state.saveError||state.detourReminder||state.checkpoint));
    assert.match(text,/岸/);
  }
});

test("long instructions fit the three-line HUD on the complete walks and their variants",()=>{
  const {instruction}=compile("hud.ts","\nexport {instruction};");
  const labels=[],bad=[],tips=new Map();
  const ctx={fillText:(s,x,y)=>labels.push([s,y]), measureText:s=>({
    width:Array.from(s).reduce((w,c)=>w+(c.charCodeAt(0)<128 ? 0.6 : 1),0)*parseInt(ctx.font,10)
  })};
  for(const plan of plans) for(const route of [plan.all,...plan.variants??[],plan.collection]) {
    if (!route) continue;
    for(const p of route.points) for(const text of [p.tip,p.script?.tip,...p.script?.via?.map(v=>v.tip)??[]])
      if (text && (text.length>36 || text.includes("\n"))) tips.set(text,p.id);
  }
  assert.ok(tips.size>200);
  for(const [text,id] of tips) {
    labels.length=0;
    instruction(ctx,text);
    if (labels.length>3 || labels.some(([,y])=>y<292 || y>335) ||
        labels.map(([s])=>s).join("")!==text.replaceAll("\n","")) bad.push([id,text]);
  }
  assert.deepEqual(bad,[]);
});

function checkGroups(sections) {
  const groups=sectionGroups(sections);
  assert.equal(new Set(groups.map(g=>g.label)).size,groups.length);
  assert.equal(new Set(groups.flatMap(g=>g.items)).size,sections.length);
  for (const group of groups) {
    assert.ok(group.items.length>0 && group.items.length<=24);
    const rows=group.items.map(i=>sections[i]);
    assert.equal(new Set(rows.map(e=>e.label)).size,rows.length,group.label);
    if (rows.every(r=>r.part && r.group===rows[0].group))
      assert.ok(rows.every((r,i)=>!i || rows[i-1].part<=r.part),group.label);
  }
}
test("all atlas and guide pins in the supported countries resolve to a single itinerary without requiring specialist choices",()=>{
  const cs=collection.countries(plans);
  assert.equal(cs.length,8);
  const all=new Set(cs.flatMap(c=>c.walks.flatMap(r=>r.points.map(p=>p.id))));
  const regions=new Set(cs.flatMap(c=>c.plans.map(p=>p.nation)));
  const known=new Set(plans.filter(p=>regions.has(p.nation)).flatMap(p=>[p.all,...p.variants??[],...p.sections])
    .flatMap(r=>r.points.map(t=>t.id)));
  assert.equal(all.size,13979);
  const independent=plans.find(p=>p.id===smart.TEMPLE);
  assert.equal(regionOf(independent),smart.MONDSTADT);
  assert.equal(independent.collection.points.length,261);
  assert.ok(independent.collection.points.every(p=>!all.has(p.id) && p.id>=370000000));
  assert.equal(known.size,13996);
  assert.deepEqual(new Set([...known].map(journey.ledgerId)),all);
  const aliases=new Set([...known].filter(k=>!all.has(k)).map(journey.ledgerId));
  assert.equal(aliases.size,17);
  for(const plan of plans.filter(p=>p.kind==="mixed")) {
    const joined=currentSections(plan.all,plan.all,aliases,plan);
    const single=singleSections(plan,aliases);
    const covered=plan.all.points.filter(t=>aliases.has(journey.ledgerId(t.id))).length;
    assert.equal(joined.reduce((n,s)=>n+s.reached,0),covered);
    assert.equal(single.reduce((n,s)=>n+s.reached,0),covered);
  }
});

test("Sumeru shows each of the seventeen specialist walks once and keeps the old route separate",()=>{
  const plan=plans.find(p=>p.id===smart.SUMERU);
  const {sumeruGroups}=mods["./routeMenu"];
  const ids=sumeruGroups.flatMap(g=>g.keys.map(k=>plan.id+":"+k));
  assert.equal(ids.length,17);
  assert.equal(sumeruGroups.length,5);
  assert.equal(new Set(ids).size,17);
  assert.deepEqual([...ids].sort(),[...plan.variants].map(v=>v.id).filter(id=>!/:zone:|:complete$|:added$/.test(id)).sort());
  assert.equal(plan.all.id,smart.SUMERU);
  assert.ok(!ids.includes(plan.all.id));
});

test("Fontaine's five submenus cover all twenty specialist walks and the separate sea belongs under Fontaine",()=>{
  const land=plans.find(p=>p.id===smart.FONTAINE),sea=plans.find(p=>p.id===smart.OLD_SEA);
  const {fontaineGroups,walkName}=mods["./routeMenu"];
  const ids=fontaineGroups.flatMap(g=>g.keys.map(k=>land.id+":"+k));
  assert.equal(fontaineGroups.length,5);
  assert.equal(new Set(ids).size,20);
  assert.deepEqual([...ids].sort(),[...land.variants].map(v=>v.id).filter(id=>!/:zone:|:complete$|:added$/.test(id)).sort());
  assert.equal(regionOf(sea),land.id);
  assert.equal(walkName(land,land.all),"旧版连跑");
  assert.equal(walkName(sea,sea.all),"旧日之海连跑");
  assert.equal(sea.variants.filter(v=>!v.id.includes(":zone:")).length,9);
  assert.equal(smart.supportsSwitch(sea.id),false);
});

test("Natlan and Sacred Mountain show all specialties exactly once, without moving video or smart routes",()=>{
  const land=plans.find(p=>p.id===smart.NATLAN),mountain=plans.find(p=>p.id===smart.SACRED_MOUNTAIN);
  const {natlanGroups,mountainGroups,walkName}=mods["./routeMenu"];
  for(const [plan,groups,n] of [[land,natlanGroups,31],[mountain,mountainGroups,13]]) {
    const ids=groups.flatMap(g=>g.keys.map(k=>plan.id+":"+k));
    assert.equal(new Set(ids).size,n);
    assert.deepEqual([...ids].sort(),[...plan.variants].map(v=>v.id).filter(id=>!/:zone:|:complete$|:added$/.test(id)).sort());
    assert.equal(regionOf(plan),land.id);
    assert.equal(smart.supportsSwitch(plan.id),plan===land);
  }
  assert.equal(walkName(land,land.all),"旧版连跑");
  assert.equal(walkName(mountain,mountain.all),"远古圣山连跑");
});

test("Nod-Krai and the moon show every specialty once, without a duplicate country",()=>{
  const {nodGroups,moonGroups,snowGroups}=mods["./routeMenu"];
  for (const [id,groups] of [[smart.NOD,nodGroups],[smart.MOON,moonGroups],[smart.SNEZHNAYA,snowGroups]]) {
    const d=plans.find(p=>p.id===id);
    const keys=groups.flatMap(g=>g.keys.map(k=>id+":"+k));
    assert.equal(regionOf(d),id===smart.SNEZHNAYA ? id : smart.NOD);
    assert.equal(new Set(keys).size,keys.length);
    assert.deepEqual([...keys].sort(),Array.from(d.variants,r=>r.id).filter(s=>!/:zone:|:(complete|added)$/.test(s)).sort());
  }
});

test("Mondstadt offers the complete run, mountain, plains and all 27 specialties without moving P1–43",()=>{
  const {mondGroups,walkName}=mods["./routeMenu"];
  const p=plans.find(p=>p.id==="guide:蒙德");
  const ids=mondGroups.flatMap(g=>g.keys.map(k=>p.id+":"+k));
  const other=["complete","lowlands","snow","added"].map(k=>p.id+":"+k);
  assert.equal(new Set(ids).size,27);
  assert.equal(p.variants.filter(r=>r.id.includes(":zone:")).length,12);
  assert.deepEqual([...ids,...other].sort(),Array.from(p.variants,r=>r.id).filter(id=>!id.includes(":zone:")).sort());
  assert.equal(p.sections.length,43);
  assert.ok(smart.supportsSwitch(p.id));
  assert.equal(walkName(p,p.all),"旧版连跑");
  for(const r of p.variants) assert.equal(walkName(p,r),r.area);
});

test("all regions share room for one deferred return per independent field marker",()=>{
  const walks=plans.flatMap(p=>[p.all,...(p.variants??[])])
    .filter(r=>/^guide:(蒙德|稻妻|渊下宫|须弥|枫丹|旧日之海|纳塔|远古圣山|挪德卡莱|霜月|至冬|空之神殿):field:/.test(r.points[0].sectionId));
  const raw=walks.flatMap(r=>r.points.map(p=>({route:r.id,id:p.id})));
  const expected=Array.from(new Set(raw.map(m=>m.id)));
  const saved=inazumaProgress.savedReturns(raw);
  assert.equal(walks.length,269);
  assert.equal(expected.length,11912);
  assert.deepEqual(saved.map(m=>m.id),expected);
  assert.deepEqual(inazumaProgress.savedReturns([...saved,{route:walks[0].id,id:999999999}]),saved);
});

test("all menu entries use real indices, with distinct chapter, floor and point labels",()=>{
  for (const plan of plans) {
    assert.ok(plans.some(p=>p.id===regionOf(plan)));
    checkGroups(singleSections(plan,seen));
    for (const route of [plan.all,...(plan.variants??[]),...plan.sections]) {
      const sections=currentSections(route,route,seen,plan);
      checkGroups(sections);
      assert.equal(sections.reduce((n,s)=>n+s.indices.length,0),route.points.length);
      for (const s of sections) {
        const labels=s.indices.map(i=>pointLabel(route.points[i],i)+route.points[i].name);
        assert.equal(new Set(labels).size,labels.length,s.label);
        assert.equal(s.next,s.indices.find(i=>!seen.has(route.points[i].id)));
      }
    }
  }
  for (const r of routes.routes) {
    const groups=currentSections(r,null,seen);
    assert.equal(groups.length,1);
    assert.equal(groups[0].indices.length,r.points.length);
  }
});

test("filtered Sumeru chapters returning to one anchor show distinct first targets in the menu",()=>{
  const plan=plans.find(p=>p.id===smart.SUMERU);
  let splits=0;
  for(const r of plan.variants) {
    const sections=currentSections(r,r,new Set(),plan);
    const labels=new Set();
    for(const part of sections) {
      const lead=r.points[part.indices[0]];
      if (labels.has(lead.chapter.name)) {
        splits++;
        assert.ok(part.label.endsWith(lead.script.no+" 起"));
      }
      labels.add(lead.chapter.name);
    }
    assert.equal(new Set(sections.map(s=>s.label)).size,sections.length);
  }
  assert.equal(splits,35);
});

test("all nine short walks can preview their original coordinates and start on the inline map",()=>{
  assert.equal(routes.routes.length,9);
  for (const route of routes.routes) {
    const plan=plans.find(p=>p.kind!=="mixed" && p.kind!=="guided" &&
      p.all.points.some(point=>point.id===route.points[0].id));
    const view=shortWalkMap(route,plan);
    assert.equal(view.start.id,route.start.id);
    assert.equal(view.start.name,route.start.name);
    assert.equal(view.points.length,route.points.length);
    view.points.forEach((p,i)=>{
      const pin=route.points[i];
      assert.equal(p.sectionId,route.id);
      assert.ok(p.anchor.place);
      for (const key of ["id","x","y","name"]) assert.equal(p[key],pin[key]);
    });
    assert.equal(shortWalkMap({...route,mapId:7},plan),undefined);
  }
});

test("interleaved chapters keep their ground order but P39 is listed by episode",()=>{
  const r=ly.variants.find(r=>r.id===liyue.COMPLETE);
  const before=r.points.map(p=>p.id);
  const s=currentSections(r,r,seen,ly);
  const g=sectionGroups(s).find(g=>g.items.some(i=>s[i].part===39 && s[i].group==="岩神瞳"));
  assert.ok(g.label.endsWith("–43"));
  assert.ok(s.findIndex(t=>t.part===77)>s.findIndex(t=>t.part===88));
  assert.deepEqual(r.points.map(p=>p.id),before);
});

function controls(node) {
  if (Array.isArray(node)) return node.flatMap(controls);
  if (!node?.props) return [];
  if (typeof node.type==="function") return controls(node.type(node.props));
  return ["button","select","map"].includes(node.type) ? [node.props] : controls(node.props.children);
}
test("the quick return from key or crate hunting never silently credits a marker",()=>{
  const {FieldNext}=compile("FieldPanel.tsx");
  const events=[],back=(...args)=>events.push(args);
  const key={mark:{id:70022251},point:{script:{no:"封锁点Ⅱ 1"}}};
  const mark={id:17756};
  const [returnKey]=controls(FieldNext({guide:{keyReturn:key,returnToField:back}}));
  const [returnPool]=controls(FieldNext({guide:{poolReturn:mark,returnToField:back,settings:{ledger:{visited:[68272]}}}}));
  assert.equal(events.length,0);
  returnKey.onClick();
  assert.equal(events[0][0],key.mark);
  assert.equal(events[0].length,1);
  returnPool.onClick();
  assert.equal(events[1][0],mark);
  assert.equal(events[1][1].onSite,true);
});

function withMenuState() {
  const previous=mods.react;
  const state=[];
  let hook=0;
  mods.react={useState:value=>{
    const i=hook++;
    return [state[i]??value,v=>{state[i]=v;}];
  }};
  try {
    const components=compile("FieldPanel.tsx");
    return (component,props)=>{hook=0;return controls(components[component](props));};
  } finally { mods.react=previous; }
}

test("a full glyph page starts with the local tablet and retains every other checked location exactly once",()=>{
  const render=withMenuState();
  const plan=plans.find(p=>p.id===smart.SUMERU);
  const main=plan.variants.find(r=>r.id.endsWith(":complete"));
  const ids=Array.from(main.points.filter(p=>p.name==="圣章石").slice(0,24),p=>p.id);
  assert.equal(ids.length,24);
  const at=36985,events=[];
  const guide={fieldStop:{id:at},progress:{},plan,settings:{ledger:{confirmed:ids,visited:[]}},
    checkedSource:id=>main.points.find(p=>p.id===id),
    showCheckedSource:(...args)=>events.push(args)};
  const menu=()=>render("CheckedSources",{guide,ids,preferred:[ids[13]],kind:"同纹石"});
  const [toggle]=menu();toggle.onClick();
  const [,range,pins]=menu();
  assert.equal(range.rgOptions.length,3);
  assert.equal(pins.selectedOption,ids[13]);
  assert.match(pins.rgOptions[0].label,/本组/);
  const shown=[];
  for(const page of range.rgOptions) {
    range.onChange(page);
    const select=menu()[2];
    for(const option of select.rgOptions) {
      shown.push(option.data);
      select.onChange(option);
      menu().at(-1).onClick();
    }
  }
  assert.deepEqual(shown,[ids[13],...ids.filter(id=>id!==ids[13])]);
  assert.deepEqual(events,shown.map(id=>[id,at]));
  guide.progress.reviewing=true;
  assert.equal(menu().length,0);
});

test("large deferred lists page by region without hiding a stop or moving the player",()=>{
  const render=withMenuState();
  const {variants}=plans.find(p=>p.id===smart.SUMERU);
  const main=variants.find(r=>r.id===smart.SUMERU+":complete");
  const rows=Array.from(main.points.filter(p=>p.script.via.length).slice(0,-1).reverse(),point=>({point}));
  const before=rows.map(r=>r.point.id);
  const menu=()=>render("ReturnList",{rows,render:({point})=>jsx("button",{id:point.id})});
  const [filter,page]=menu();
  assert.equal(filter.rgOptions.length,5);
  assert.equal(page.rgOptions.length,40);
  const visited=[];
  for(const zone of filter.rgOptions.slice(1)){
    filter.onChange(zone);
    const select=menu()[1];
    assert.equal(select.selectedOption,0);
    for(const group of select.rgOptions){
      select.onChange(group);
      const ids=menu().slice(2).map(o=>o.id);
      assert.ok(ids.length>0 && ids.length<=8);
      visited.push(...ids);
    }
  }
  assert.deepEqual(visited,before);
  assert.deepEqual(rows.map(r=>r.point.id),before);
});

function scenario() {
  selection=undefined;
  const events=[];
  const guide={route:ly.all,regional:ly.all,plan:ly,guided:true,settings:{online:false},
    progress:{index:75,collected:[...seen],visited:[]},checkpoint:{index:0},move:i=>events.push(i)};
  return {events,view:component=>controls(component({guide,plan:ly,seen,done:()=>events.push("done"),
    pick:id=>events.push(id),reset:()=>events.push("reset")}))};
}

test("browsing groups, sections, stops and an independent chapter only previews a destination",()=>{
  const {view,events}=scenario();
  const jump=()=>view(stops.JumpPicker);
  const field=name=>jump().find(c=>c.label===name);
  assert.equal(field("本段路点").selectedOption,75);
  field("范围").onChange(field("范围").rgOptions[1]);
  field("选择分段").onChange(field("选择分段").rgOptions[1]);
  const chosen=field("本段路点").rgOptions.at(-1);
  field("本段路点").onChange(chosen);
  assert.deepEqual(events,[]);
  jump().find(c=>c.children==="跳到这里").onClick();
  assert.deepEqual(events,[chosen.data,"done"]);
  const single=scenario(), list=()=>single.view(stops.SingleSection);
  const menu=list().find(c=>c.label==="选择分段");
  const last=menu.rgOptions.at(-1);
  menu.onChange(last);
  assert.deepEqual(single.events,[]);
  list().find(c=>c.children==="只跑这一段").onClick();
  assert.deepEqual(single.events,[ly.sections[last.data].id]);
});

test("a pin used by two episodes opens the currently selected one",()=>{
  const plan=plans.find(p=>p.id===smart.INAZUMA);
  const route=plan.sections[1];
  const index=route.points.findIndex(p=>plan.sections[0].points.some(v=>v.id===p.id));
  assert.ok(index>=0);
  const guide={route,regional:route,progress:{index}};
  selection=undefined;
  const menu=controls(stops.SingleSection({guide,plan,seen})).find(c=>c.label==="选择分段");
  assert.equal(menu.selectedOption,1);
});

test("map taps and returning to the current pin do not move the active checkpoint",()=>{
  const {view,events}=scenario();
  const map=()=>view(stops.RouteMap);
  map()[0].onSelect(76);
  assert.ok(map()[0].preview);
  map().find(c=>c.children==="看回当前点").onClick();
  assert.equal(map()[0].index,75);
  map()[0].onSelect(77);
  assert.deepEqual(events,[]);
  map().find(c=>c.children==="跳到这里").onClick();
  assert.deepEqual(events,[77,"done"]);
});
