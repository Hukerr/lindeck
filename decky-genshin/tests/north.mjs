import {readFileSync} from "node:fs";
import ts from "typescript";
import vm from "node:vm";
import {guideSources} from "../src/planner.ts";
import {guidedPlan} from "../src/courses.ts";
import {nodBook} from "../src/nodBook.ts";
import {templeBook} from "../src/templeBook.ts";
import {snowBook} from "../src/snowBook.ts";
import {moonBook} from "../src/moonBook.ts";
const read=file=>readFileSync(new URL("../src/"+file,import.meta.url),"utf8");
const json=name=>JSON.parse(read(name+".json"));
export const extra=json("northExtras");
const modules={"./northExtras.json":{default:extra}};
const js=ts.transpileModule(read("northWalk.ts"),{compilerOptions:{
  target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,
}}).outputText;
const api={};
vm.runInNewContext(js,{exports:api,require:id=>modules[id]},{filename:"northWalk.ts"});
export const books=[nodBook,moonBook,snowBook,templeBook];
export function northern() {
  const sources=guideSources(json("atlas"),["挪德卡莱","至冬"]);
  return books.map(book=>{
    const source=sources.find(s=>s.nation===book.name);
    const old=source && guidedPlan(sources,book.name,json(book===nodBook ? "nodkrai" : "snezhnaya"));
    const plan=api.northPlan(book,source,old);
    const route=k=>plan.variants.find(r=>r.id===plan.id+":"+k);
    const main=route("complete") ?? plan.all;
    return {book,source,old,plan,route,main,all:plan.collection,routes:[plan.collection,...(old ? [] : [main]),...plan.variants]};
  });
}
