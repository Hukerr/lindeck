import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { guideSources } from "../src/planner.ts";
import { guidedPlan } from "../src/courses.ts";
import * as smart from "../src/smartRoute.ts";
import * as stages from "../src/sumeruStages.ts";
import * as tips from "../src/sumeruTips.ts";
import * as links from "../src/sumeruLinks.ts";
import * as progress from "../src/sumeruProgress.ts";

const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const data=name=>JSON.parse(read(name+".json"));
export const extra=data("sumeruExtras");
const imports={"./sumeruEntrances":compile("sumeruEntrances"),"./smartRoute":smart,"./sumeruStages":stages,"./sumeruTips":tips,
  "./sumeruLinks":links,"./sumeruProgress":progress,"./sumeruExtras.json":{default:extra}};
function compile(name) {
  const api={};
  const js=ts.transpileModule(read(name+".ts"),{compilerOptions:{
    target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
  }}).outputText;
  vm.runInNewContext(js,{exports:api,require:id=>imports[id]});
  return api;
}
export const {addSumeruWalks}=compile("sumeruWalk");
export function sumeru() {
  const [source]=guideSources(data("atlas"),["须弥"]);
  const original=guidedPlan([source],"须弥",data("sumeru"));
  const plan=addSumeruWalks(original,source);
  return {source,original,plan,main:plan.variants[0],route:suffix=>plan.variants.find(r=>r.id===plan.id+":"+suffix)};
}
