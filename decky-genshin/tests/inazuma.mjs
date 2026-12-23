import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { guideSources } from "../src/planner.ts";
import { guidedPlan } from "../src/courses.ts";
import * as smart from "../src/smartRoute.ts";
import * as stages from "../src/inazumaStages.ts";
import * as tips from "../src/inazumaTips.ts";
import * as progress from "../src/inazumaProgress.ts";

const read=name=>readFileSync(new URL("../src/"+name,import.meta.url),"utf8");
const data=name=>JSON.parse(read(name+".json"));
export const extra=data("inazumaExtras");
const imports={"./smartRoute":smart,"./inazumaProgress":progress,"./inazumaStages":stages,"./inazumaTips":tips,
  "./inazumaExtras.json":{default:extra}};
const api={};
const js=ts.transpileModule(read("inazumaWalk.ts"),{compilerOptions:{
  target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
}}).outputText;
vm.runInNewContext(js,{exports:api,require:id=>imports[id]});
export const addWalks=api.addInazumaWalks;

export function maps() {
  return [["稻妻","atlas","inazuma"],["渊下宫","enkanomiya","enkanomiyaGuide"]].map(([name,area,chapters])=>{
    const map=data(area);
    const [source]=guideSources(map,[name]);
    const original=guidedPlan([source],name,data(chapters));
    const plan=addWalks(original,source);
    return {source,original,plan,map,main:plan.variants[0],route:suffix=>plan.variants.find(r=>r.id===plan.id+":"+suffix)};
  });
}
