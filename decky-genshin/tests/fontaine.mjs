import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { guideSources } from "../src/planner.ts";
import { guidedPlan } from "../src/courses.ts";
import * as smart from "../src/smartRoute.ts";
import * as stages from "../src/fontaineStages.ts";
import * as tips from "../src/fontaineTips.ts";
import * as links from "../src/fontaineLinks.ts";
import * as entrances from "../src/fontaineEntrances.ts";
const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const json=name=>JSON.parse(read(name+".json"));
export const extra=json("fontaineExtras");
const modules={"./fontaineEntrances":entrances,"./smartRoute":smart,"./fontaineStages":stages,"./fontaineTips":tips,
  "./fontaineLinks":links,"./fontaineExtras.json":{default:extra}};
const api={};
const js=ts.transpileModule(read("fontaineWalk.ts"),{compilerOptions:{
  target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
}}).outputText;
vm.runInNewContext(js,{exports:api,require:id=>modules[id]},{filename:"fontaineWalk.ts"});
export const {fontainePlan}=api;
export function both() {
  const [source]=guideSources(json("atlas"),["枫丹"]);
  const old=guidedPlan([source],"枫丹",json("fontaine"));
  return [fontainePlan(source,old),fontainePlan()].map(plan=>({
    plan,old,main:links.fieldMain(plan),route:key=>plan.variants.find(r=>r.id===plan.id+":"+key),
  }));
}
