import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import * as planner from "../src/planner.ts";
import * as view from "../src/atlasView.ts";

const atlas = JSON.parse(readFileSync(new URL("../src/atlas.json", import.meta.url), "utf8"));
const plans = planner.buildPlans(atlas);

test("all atlas views keep public markers within the map, including remote islands", () => {
  for (const {all, sections} of plans) {
    const overview = view.geometry(all, "all", 0);
    assert.equal(overview.pins.length, all.points.length);
    const last = all.points.length - 1;
    assert.deepEqual(view.geometry(all, "all", last).area, overview.area);
    const start = view.geometry(all, "origin", last);
    assert.equal(start.target.i, 0);
    assert.equal(start.anchor, all.start);
    let i = 0;
    for (const section of sections) {
      const segment = view.geometry(all, "part", i);
      assert.equal(segment.pins.length, section.points.length);
      assert.ok(segment.pins.every(pin => pin.point.sectionId === section.id));
      const selected = i + section.points.length - 1;
      const detail = view.geometry(all, "current", selected);
      assert.equal(detail.target.point, all.points[selected]);
      assert.equal(detail.anchor, all.points[selected].anchor);
      for (const crop of [segment, detail]) {
        assert.ok(crop.area.span >= 40 && crop.area.span <= 32768);
        for (const p of [crop.origin, crop.target]) {
          assert.ok(p.x > 26 && p.x < 486 && p.y > 26 && p.y < 486);
        }
      }
      i += section.points.length;
    }
  }
});

test("touch selection scales with the panel and the nearby list can reach stacked layers", () => {
  const p = plans[0].all.points[0];
  const points = [p, {...p, layer:1, id:121}, {...p, x:p.x+6, id:122}, {...p,x:p.x+27,id:123}];
  const route = {...plans[0].all,points};
  const detail = view.geometry(route, "current", 1);
  assert.deepEqual(view.neighbours(route,1), [0,1,2]);
  assert.equal(detail.target.point.layer, 1);
  assert.equal(view.floors[1], "地下");
  for (const [width,height] of [[224,224],[264,288],[512,512]]) {
    const pin = detail.pins[3];
    assert.equal(view.hit(detail,{x:pin.x*width/512,y:pin.y*height/512},width,height),3);
    assert.equal(view.hit(detail,{x:2,y:2},width,height),undefined);
  }
});

// Exercise just the canvas functions. No game, live tile connection or React host.
const source = readFileSync(new URL("../src/AtlasMap.tsx",import.meta.url),"utf8");
const js = ts.transpileModule(source+"\nexport {paintAtlas, drawPlayer, mixedPin, marks};", {
  fileName:"AtlasMap.tsx",
  compilerOptions:{target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.CommonJS, jsx:ts.JsxEmit.ReactJSX},
}).outputText;
const renderer = {};
const mods = {react:{memo:f=>f}, "./planner":planner, "./atlasView":view, "./hud":{}, "@decky/ui":{}};
vm.runInNewContext(js,{exports:renderer,require:k=>mods[k]});

function canvas() {
  const calls = [];
  const ctx = new Proxy({measureText:s=>({width:s.length*20})}, {
    get: (t,k) => t[k] ?? ((...args) => calls.push([k,...args])),
  });
  return {ctx,calls};
}

test("mixed routes keep four shapes and colours, with progress colours and hollow floors", () => {
  const mixed = plans.filter(p=>p.all.kind==="一条龙");
  assert.equal(mixed.length,8);
  const colours = new Set(), silhouettes = new Set();
  for (const category of ["chest","oculus","puzzle","extra"]) {
    const {ctx,calls} = canvas();
    const point = {x:10,y:10};
    renderer.mixedPin(ctx,category,point,6,false,false);
    colours.add(ctx.fillStyle);
    silhouettes.add(calls.map(([method])=>method).join(","));
    assert.equal(ctx.fillStyle,renderer.marks[category].color);
    const normalOutline = ctx.strokeStyle;
    renderer.mixedPin(ctx,category,point,6,false,true);
    assert.equal(ctx.strokeStyle,renderer.marks[category].color);
    assert.equal(ctx.fillStyle,normalOutline);
    renderer.mixedPin(ctx,category,point,3,true,true,"#6fe9ff");
    assert.equal(ctx.strokeStyle,"#6fe9ff");
    renderer.mixedPin(ctx,category,point,3,true,false,"#62e4a2");
    assert.equal(ctx.fillStyle,"#62e4a2");
  }
  assert.equal(colours.size,4);
  assert.equal(silhouettes.size,4);
  for (const {all} of mixed) {
    const i = all.points.findIndex(p=>p.category==="extra");
    assert.ok(i >= 0);
    const {ctx,calls} = canvas();
    renderer.paintAtlas(ctx,view.geometry(all,"current",i),all,i,new Set(),new Set(),null);
    assert.ok(calls.some(([key,value])=>key==="fillText" && value.includes(all.points[i].name)));
  }
});

test("the first Mondstadt chest and the roof waypoint both draw at their actual positions", () => {
  const route = plans.find(p=>p.label==="蒙德宝箱一览").all;
  for (const mode of ["all","origin","current"]) {
    const crop = view.geometry(route, mode, 0);
    const {ctx,calls} = canvas();
    renderer.paintAtlas(ctx,crop,route,0,new Set(),new Set(),null);
    const expected = crop.project(route.start);
    assert.deepEqual(calls.find(([k])=>k==="translate"),["translate",expected.x,expected.y]);
    assert.ok(calls.some(([k,x,y])=>k==="arc" && x===crop.target.x && y===crop.target.y));
    assert.ok(calls.some(([k,s])=>k==="fillText" && /起点|锚点/.test(s)));
  }
});

test("a missing or off-map fix clears the player layer without recentering public tiles", () => {
  const crop = view.geometry(plans[0].all,"current",0);
  const original = {...crop.area};
  const {ctx,calls} = canvas();
  renderer.drawPlayer(ctx,view.player(crop,crop.area),90);
  assert.ok(calls.some(([k,x,y])=>k==="translate" && x===256 && y===256));
  assert.ok(calls.some(([k,a])=>k==="rotate" && a===Math.PI/2));
  calls.length = 0;
  renderer.drawPlayer(ctx,view.player(crop,crop.area),null);
  assert.ok(calls.some(([k])=>k==="arc"));
  assert.ok(!calls.some(([k])=>k==="rotate"));
  calls.length = 0;
  renderer.drawPlayer(ctx,crop.target,null,true);
  assert.ok(calls.some(([k])=>k==="stroke"));
  assert.ok(!calls.some(([k])=>k==="fill"),"a close player must leave the target visible");
  for (const fix of [null,{x:NaN,y:10},{x:crop.area.x+crop.area.span,y:crop.area.y}]) {
    calls.length = 0;
    renderer.drawPlayer(ctx,view.player(crop,fix),90);
    assert.deepEqual(calls,[["clearRect",0,0,512,512]]);
  }
  assert.deepEqual(crop.area,original);
});
