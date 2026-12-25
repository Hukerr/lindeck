import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { guideSources } from "../src/planner.ts";
import * as courses from "../src/courses.ts";
import * as smart from "../src/smartRoute.ts";
import * as stages from "../src/mondStages.ts";
import * as tips from "../src/mondTips.ts";
import * as links from "../src/mondLinks.ts";
import * as entrances from "../src/mondEntrances.ts";
const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const json=name=>JSON.parse(read(name+".json"));
export const extra=json("mondstadtExtras");
export const pages=["cape","valley","mondstadt","islands","starfell","highlands","crown","mondExtra"].flatMap(json).sort((a,b)=>a.page-b.page);
const modules={"./mondEntrances":entrances,"./smartRoute":smart,"./mondStages":stages,"./mondTips":tips,
  "./mondLinks":links,"./courses":courses,"./mondstadtExtras.json":{default:extra}};
const api={};
const js=ts.transpileModule(read("mondWalk.ts"),{compilerOptions:{
  target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
}}).outputText;
vm.runInNewContext(js,{exports:api,require:id=>modules[id]},{filename:"mondWalk.ts"});
export const {mondPlan}=api;
export function mond() {
  const sources=guideSources(json("atlas"),["蒙德","璃月"]);
  const old=courses.guidedPlan(sources,"蒙德",pages);
  const source=sources.find(s=>s.nation==="蒙德");
  const plan=mondPlan(source,old);
  const route=key=>plan.variants.find(r=>r.id===plan.id+":"+key);
  return {plan,old,main:route("complete"),route,source};
}
