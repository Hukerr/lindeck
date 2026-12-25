import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { guideSources } from "../src/planner.ts";
import { guidedPlan } from "../src/courses.ts";
import * as smart from "../src/smartRoute.ts";
import * as stages from "../src/natlanStages.ts";
import * as tips from "../src/natlanTips.ts";
import * as links from "../src/natlanLinks.ts";
import * as entrances from "../src/natlanEntrances.ts";
const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const json=name=>JSON.parse(read(name+".json"));
export const extra=json("natlanExtras");
const modules={"./natlanEntrances":entrances,"./smartRoute":smart,"./natlanStages":stages,"./natlanTips":tips,
  "./natlanLinks":links,"./natlanExtras.json":{default:extra}};
const api={};
const js=ts.transpileModule(read("natlanWalk.ts"),{compilerOptions:{
  target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
}}).outputText;
vm.runInNewContext(js,{exports:api,require:id=>modules[id]},{filename:"natlanWalk.ts"});
export const {natlanPlan}=api;
export function both() {
  const [source]=guideSources(json("atlas"),["纳塔"]);
  const old=guidedPlan([source],"纳塔",json("natlan"));
  return [natlanPlan(source,old),natlanPlan()].map(plan=>({
    plan,old,main:plan.mapId===36 ? plan.all : plan.variants.find(r=>r.id===plan.id+":complete"),route:key=>plan.variants.find(r=>r.id===plan.id+":"+key),
  }));
}
