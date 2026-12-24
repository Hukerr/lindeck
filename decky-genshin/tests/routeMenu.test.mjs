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
import * as visits from "../src/inazumaVisits.ts";
import * as sumeruProgress from "../src/sumeruProgress.ts";
import { addSumeruWalks } from "./sumeru.mjs";
import { addWalks } from "./inazuma.mjs";

// Load the real plan factory and UI without starting Steam or registering a plugin.
const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const jsx=(type,props)=>({type,props});
const mods={
  "./courses":courses, "./planner":planner, "./liyueTour":liyue, "./routes":routes,
  "./smartRoute":smart, "./inazumaVisits":visits, "./sumeruProgress":sumeruProgress, "./inazumaWalk":{addInazumaWalks:addWalks},
  "@decky/api":{definePlugin:()=>{}}, "@decky/ui":{DialogButton:"button",DropdownItem:"select"},
  "react/jsx-runtime":{jsx,jsxs:jsx}, "react-icons/fa":{}, "./AtlasMap":{AtlasMap:"map"},
  "./sumeruWalk":{addSumeruWalks}, "./SumeruPanel":{}, "./FieldPanel":{}, "./QuestPanel":{},
  "./InazumaPanel":{}, "./LiyuePanel":{}, "./SmartRoutes":{}, "./guide":{},
  "./journey":{reviewNotes:{}}, "./Controls":{}, "./TaskReturn":{}, "./hud":{},
};
function compile(name,append="") {
  const exports={};
  const js=ts.transpileModule(read(name)+append,{fileName:name,compilerOptions:{
    target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,
  }}).outputText;
  vm.runInNewContext(js,{exports,require:id=>{
    if (id.endsWith(".json")) return {default:JSON.parse(read(id))};
    assert.ok(id in mods,"Missing test module "+id);
    return mods[id];
  }},{filename:name});
  return exports;
}
for (const name of ["fieldWalk","chasmSurface","mineRoutes","liyueField","routeMenu"])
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
test("large deferred lists page by region without hiding a stop or moving the player",()=>{
  const previous=mods.react;
  const state=[];
  let hook=0;
  mods.react={useState:value=>{
    const i=hook++;
    return [state[i]??value,v=>{state[i]=v;}];
  }};
  let ReturnList;
  try { ({ReturnList}=compile("FieldPanel.tsx")); } finally { mods.react=previous; }
  const {variants}=plans.find(p=>p.id===smart.SUMERU);
  const main=variants.find(r=>r.id===smart.SUMERU+":complete");
  const rows=Array.from(main.points.filter(p=>p.script.via.length).slice(0,-1).reverse(),point=>({point}));
  const before=rows.map(r=>r.point.id);
  const menu=()=>{
    hook=0;
    return controls(ReturnList({rows,render:({point})=>jsx("button",{id:point.id})}));
  };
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
