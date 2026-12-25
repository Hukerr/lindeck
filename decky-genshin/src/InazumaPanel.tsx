import { useState } from "react";
import { DialogButton, DropdownItem, Focusable, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { CheckedSources } from "./FieldPanel";
import { mapDirection } from "./returnPath";
import { ENKANOMIYA } from "./smartRoute";
import { beforeDrain, books, earlierVisit, libraryIds, poolCrates, prerequisites, sealGroups, sealNeeds, sealPhase, supplies } from "./inazumaProgress";
import { savedVisits, visitAt, visits } from "./inazumaVisits";

const note={fontSize:13,lineHeight:"19px",color:"#cbdce8",width:"100%"};
const row={display:"flex",gap:6,width:"100%"};
const button={flex:1,minWidth:0,padding:"8px 3px",fontSize:14};

function Supply({guide,id,label,jump=false}:{guide:Guide;id:number;label:string;jump?:boolean}) {
  const {inazumaItems,ledger}=guide.settings;
  const checked=inazumaItems.includes(id);
  const dest=jump && !checked ? guide.fieldSource(id,true) : undefined;
  const description=ledger.confirmed.includes(id) ? "来源点已确认" :
    ledger.visited.includes(id) ? "来源点待核" : "来源点未确认";
  return <PanelSectionRow>
    <div style={{width:"100%"}}>
      <ToggleField label={label} checked={checked} description={description}
        onChange={on=>guide.configure({inazumaItems:on ? [...inazumaItems.filter(k=>k!==id),id] : inazumaItems.filter(k=>k!==id)})}/>
      {dest && <DialogButton style={button} onClick={()=>guide.leaveField(id,dest.pending ? dest.target : undefined)}>
        {dest.pending ? "移回未到，去找" : "去找"} · {dest.meeting>=0 ? "木户与木奈第 "+(dest.meeting+1)+" 次对话" : label}
      </DialogButton>}
    </div>
  </PanelSectionRow>;
}

function Prerequisite({guide,item}:{guide:Guide;item:typeof prerequisites[number]}) {
  const {inazumaDone}=guide.settings;
  const {key,name,tip}=item;
  return <PanelSectionRow>
    <ToggleField label={name} checked={inazumaDone.includes(key)} description={tip}
      onChange={on=>guide.configure({inazumaDone:on ? [...inazumaDone.filter(k=>k!==key),key] : inazumaDone.filter(k=>k!==key)})}/>
  </PanelSectionRow>;
}

function BookNotes({guide,at}:{guide:Guide;at?:number}) {
  const [open,setOpen]=useState(false);
  const all=!at || libraryIds.includes(at) || at===70021637;
  const shown=all ? books : books.filter(b=>b.ids.includes(at));
  if (!shown.length) return null;
  const count=books.filter(b=>guide.settings.inazumaDone.includes(b.key)).length;
  return <>
    <PanelSectionRow><div style={note}>
      <div style={{color:"#ffdb95"}}>龙蛇藏归辑录 · 已记 {count}/5 本</div>
      {all ? "找齐五本后，交给绘真并放回书架，再穿过镜子。" : "拿到书后再勾选，确认沿途点位不会自动记书。"}
    </div></PanelSectionRow>
    {all && !!at && <PanelSectionRow><DialogButton style={button} onClick={()=>setOpen(!open)}>
      {open ? "收起五本书" : "查看缺书和取书路线"}
    </DialogButton></PanelSectionRow>}
    {all && (!at || open) && guide.canFindBook && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.showBook("library")}>
        {count===5 ? "交书" : "接任务或交书"} · 去二楼找绘真
      </DialogButton>
    </PanelSectionRow>}
    {(!at || !all || open) && shown.map(item=><div key={item.key}>
      <Prerequisite guide={guide} item={item}/>
      {guide.canFindBook && !guide.settings.inazumaDone.includes(item.key) &&
        <PanelSectionRow><DialogButton style={{...button,whiteSpace:"normal"}} onClick={()=>guide.showBook(item.key)}>
          {item.key==="bookDragon" ? "去稻妻城买书" : "带我去找"} · {item.name}
        </DialogButton></PanelSectionRow>}
    </div>)}
  </>;
}

function SupplyNotes({guide,depths}:{guide:Guide;depths:boolean}) {
  const [open,setOpen]=useState("");
  const groups=supplies.filter(g=>(g.items[0][0]>=70_000_000)===depths);
  return <>
    <PanelSectionRow><div style={note}>沿途道具手记 · 按实际取得或读过的内容勾选。用掉后可保留记录。</div></PanelSectionRow>
    {groups.map(({name,items})=><div key={name}>
      <PanelSectionRow>
        <DialogButton style={button} onClick={()=>setOpen(open===name ? "" : name)}>
          {name} · {items.filter(([id])=>guide.settings.inazumaItems.includes(id)).length}/{items.length} {open===name ? "▴" : "▾"}
        </DialogButton>
      </PanelSectionRow>
      {open===name && items.map(([id,label])=><Supply key={id} guide={guide} id={id} label={label}/>)}
    </div>)}
  </>;
}

function VisitCard({guide,visit,here=false}:{guide:Guide;visit:typeof visits[number];here?:boolean}) {
  const log=guide.settings.inazumaVisits;
  const count=log[visit.key] ?? 0;
  const next=visit.steps[count];
  const set=(n:number)=>guide.configure({inazumaVisits:savedVisits({...log,[visit.key]:n})});
  const later=here && guide.nextAfterVisit;
  const id=guide.inazumaStop?.id;
  return <>
    <PanelSectionRow><div style={note}>
      <div style={{color:"#ffdb95"}}>{visit.name} · 手记 {count}/{visit.steps.length}</div>
      {next ? "第 "+(count+1)+" 步 · "+next : "已记完。实际拿到的宝箱仍要单独确认。"}
      {here && next && <div>按游戏进度记录，跨日不会自动推进。</div>}
    </div></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {count>0 && <DialogButton style={button} onClick={()=>set(count-1)}>撤回一步</DialogButton>}
      {next && <DialogButton style={button} onClick={()=>set(count+1)}>记完第 {count+1} 步</DialogButton>}
    </Focusable></PanelSectionRow>
    {later && id!==undefined && <PanelSectionRow>
      <DialogButton onClick={()=>guide.deferVisit(id)}>
        <div>留待回访，继续跑图</div>
        <div style={{fontSize:12}}>下一点 · {later.point.script?.no}</div>
      </DialogButton>
    </PanelSectionRow>}
  </>;
}

function VisitNotes({guide}:{guide:Guide}) {
  const [open,setOpen]=useState("");
  const log=guide.settings.inazumaVisits;
  const active=visits.filter(v=>log[v.key] && log[v.key]!<v.steps.length);
  return <>
    <PanelSectionRow><DialogButton onClick={()=>setOpen(open ? "" : "all")}>
      {open ? "收起" : ""}跨日回访 · 进行中 {active.length} 项
    </DialogButton></PanelSectionRow>
    {open && <>
      <PanelSectionRow><div style={note}>按已做完的步骤手动记录。多次对话可能在同一天，是否刷新以游戏为准。改手记不改宝箱进度。</div></PanelSectionRow>
      {visits.map(v=><div key={v.key}>
        <PanelSectionRow>
          <DialogButton style={button} onClick={()=>setOpen(open===v.key ? "all" : v.key)}>
            {v.name} · {log[v.key] ?? 0}/{v.steps.length} {open===v.key ? "▴" : "▾"}
          </DialogButton>
        </PanelSectionRow>
        {open===v.key && <VisitCard guide={guide} visit={v}/>}
      </div>)}
    </>}
  </>;
}

export function InazumaNotes({guide,depths}:{guide:Guide;depths:boolean}) {
  const [list,setList]=useState("");
  const {inazumaDone}=guide.settings;
  const checks=prerequisites.filter(item=>["gate","cycle","trials","mirror","children"].includes(item.key)===depths);
  const show=(id:string,label:string)=><PanelSectionRow>
    <DialogButton onClick={()=>setList(list===id ? "" : id)}>{list===id ? "收起" : ""}{label}</DialogButton>
  </PanelSectionRow>;
  return <>
    <PanelSectionRow><div style={note}>按游戏里的进度手动记录，不会跳过或解锁点位。</div></PanelSectionRow>
    {show("checks","前置任务 · "+checks.filter(c=>inazumaDone.includes(c.key)).length+"/"+checks.length)}
    {list==="checks" && checks.map(item=><Prerequisite key={item.key} guide={guide} item={item}/>)}
    {depths && show("books","镜中图书馆 · 五本书")}
    {list==="books" && <BookNotes guide={guide}/>}
    {show("items","沿途道具手记")}
    {list==="items" && <SupplyNotes guide={guide} depths={depths}/>}
    {!depths && <VisitNotes guide={guide}/>}
  </>;
}

function FindKey({guide}:{guide:Guide}) {
  const [glyph,setGlyph]=useState("");
  const [index,setIndex]=useState(0);
  const choices=guide.missingKeys;
  const checked=guide.checkedKeys;
  // A group can still need glyph I even if every I was checked on another
  // trip and only glyph II has unvisited points. Keep both types reachable.
  const types=[...new Set([...choices,...checked].map(p=>p.name.slice(-1)))].sort();
  if (!types.length) return null;
  const matches=choices.filter(p=>p.name.endsWith(glyph));
  const n=index<matches.length ? index : 0;
  const point=glyph ? matches[n] : undefined;
  const pending=point && guide.settings.ledger.visited.includes(point.id);
  return <>
    <PanelSectionRow><DialogButton style={button} onClick={()=>{
      setGlyph(glyph ? "" : choices[0]?.name.slice(-1) ?? types[0]);setIndex(0);
    }}>{glyph ? "收起补键纹" : choices.length ? "缺键纹？找同形未收点" : "缺键纹？回查同形点"}</DialogButton></PanelSectionRow>
    {glyph && types.length>1 && <PanelSectionRow>
      <Focusable flow-children="row" style={row}>
        {types.map(k=><DialogButton key={k} style={{...button,background:k===glyph ? "#087562" : undefined}}
          onClick={()=>{setGlyph(k);setIndex(0);}}>{k}</DialogButton>)}
      </Focusable>
    </PanelSectionRow>}
    {glyph && !point && <PanelSectionRow><div style={note}>
      键纹{glyph}的点位均已确认。已拿过的可能已经用掉，先看背包。
    </div></PanelSectionRow>}
    {point && <>
      <PanelSectionRow><div style={note}>
        <div style={{color:"#ffdb95"}}>{point.name} · 候选 {n+1}/{matches.length} {pending ? " · 待核" : ""}</div>
        <div>{point.chapter?.name} · 从当前点{mapDirection(guide.inazumaStop!,point)}</div>
        <div>{point.tip}</div>
      </div></PanelSectionRow>
      <PanelSectionRow><Focusable flow-children="row" style={row}>
        <DialogButton style={{...button,flex:2,whiteSpace:"normal"}} onClick={()=>guide.leaveField(point.id,pending ? point.id : undefined)}>
          {pending ? "移回未到，复核此处" : "保留这里，去取"+glyph}
        </DialogButton>
        {matches.length>1 && <DialogButton style={button} onClick={()=>setIndex((n+1)%matches.length)}>换一处</DialogButton>}
      </Focusable></PanelSectionRow>
    </>}
    {glyph && <CheckedSources key={glyph} guide={guide} kind={"键纹"+glyph} ids={checked.filter(p=>p.name.endsWith(glyph)).map(p=>p.id)}/>}
  </>;
}

function PoolWarning({guide}:{guide:Guide}) {
  const {confirmed,visited}=guide.settings.ledger;
  const left=poolCrates.filter(id=>!confirmed.includes(id));
  if (!left.length) return null;
  const id=left.find(n=>!visited.includes(n)) ?? left[0];
  const dest=guide.fieldSource(id,true);
  if (!dest) return null;
  return <PanelSectionRow><div style={note}>
    <div style={{color:"#ffdb95"}}>第二次排水前 · 水道木匣已收 {4-left.length}/4</div>
    <div>第一次降水后先游进水道，捞完再开上层闸门。已排干可留待核。</div>
    <DialogButton style={{...button,width:"100%",whiteSpace:"normal"}} onClick={()=>guide.leaveField(id,dest.pending ? id : undefined,dest.nearby)}>
      {dest.pending ? "移回未到，复核木匣" : dest.nearby ? "我在水月池，直接捞木匣" : "先去找木匣，保留这里"}
    </DialogButton>
  </div></PanelSectionRow>;
}

// Some rewards depend on multiple switches or Seelies. Follow the order
// on the main walk and keep pending records out of the default selection.
function Mechanisms({guide}:{guide:Guide}) {
  const [open,setOpen]=useState(false);
  const [pin,setPin]=useState<number>();
  const {confirmed,visited}=guide.settings.ledger;
  const point=guide.inazumaStop!;
  const lead=earlierVisit(point.id)?.source;
  const sources=guide.islandSources.filter(p=>p.id!==lead &&
    !supplies.some(g=>g.uses.includes(point.id) && g.items.some(([id])=>id===p.id)));
  if (!sources.length || guide.progress.reviewing || guide.finished ||
      confirmed.includes(point.id) || visited.includes(point.id)) return null;
  const left=sources.filter(p=>!confirmed.includes(p.id))
    .sort((a,b)=>Number(visited.includes(a.id))-Number(visited.includes(b.id)));
  const target=left.find(p=>p.id===pin) ?? left[0];
  const dest=target && guide.fieldSource(target.id,true);
  const actual=dest?.route.points[dest.index];
  if (!left.length) return <CheckedSources guide={guide} ids={sources.map(p=>p.id)}/>;
  return <>
    <PanelSectionRow><DialogButton style={{...button,whiteSpace:"normal"}} onClick={()=>setOpen(!open)}>
      <div>{open ? "收起关联步骤" : "找关联步骤"} · 已记 {sources.length-left.length}/{sources.length}</div>
      <div style={{fontSize:12,color:"#a2dede"}}>{dest && dest.meeting>=0 ? "木户与木奈第 "+(dest.meeting+1)+" 次对话" : actual?.script?.no} · {dest?.pending ? "待核" : actual?.chapter?.name}</div>
    </DialogButton></PanelSectionRow>
    {open && dest && actual && <>
      {left.length>1 && <PanelSectionRow>
        <DropdownItem label="去找哪一处" layout="below" selectedOption={target.id}
          rgOptions={left.map(p=>({data:p.id,label:(visited.includes(p.id) ? "待核 · " : "")+p.script!.no+" · "+p.chapter!.name}))}
          onChange={({data})=>setPin(data)}/>
      </PanelSectionRow>}
      <PanelSectionRow><div style={note}>
        <div style={{color:"#a2dede"}}>{dest.nearby ? "从当前点"+mapDirection(point,actual) : "起点 · "+actual.anchor.name}</div>
        <div>{actual.tip}</div>
      </div></PanelSectionRow>
      {dest.nearby && <PanelSectionRow><DialogButton style={{...button,background:"#087562",color:"white"}}
        onClick={()=>guide.leaveField(target.id,undefined,true)}>我在现场，先核对旁边的点</DialogButton></PanelSectionRow>}
      <PanelSectionRow><DialogButton style={button} onClick={()=>guide.leaveField(target.id,dest.pending ? dest.target : undefined)}>
        {dest.pending ? "移回未到，复核这一点" : dest.nearby ? "从锚点重新指路" : "先去找，保留这里"}
      </DialogButton></PanelSectionRow>
      <CheckedSources guide={guide} ids={sources.map(p=>p.id)}/>
    </>}
  </>;
}

// Avoid a questionnaire on the first run. Only show supplies relevant to
// the current marker, with the full checklist at the corresponding gate.
export function InazumaNotice({guide}:{guide:Guide}) {
  const point=guide.inazumaStop;
  if (!point) return null;
  const {inazumaItems,ledger}=guide.settings;
  const visit=visitAt(point.id);
  const lead=earlierVisit(point.id);
  const earlier=lead && guide.fieldSource(lead.source,true);
  const group=supplies.find(g=>g.uses.includes(point.id) || g.items.some(([id])=>id===point.id));
  const gate=group?.uses.includes(point.id);
  const items=group?.items.filter(([id])=>gate || id===point.id) ?? [];
  const seals=sealGroups.find(g=>g.reward===point.id || g.day.includes(point.id) || g.night.includes(point.id));
  // Follow the actual walk within a group, including night-first groups.
  const ids=seals ? [...seals.day,...seals.night] : [];
  const order=seals ? guide.plan?.variants?.find(r=>r.id===ENKANOMIYA+":seals")
    ?.points.filter(p=>ids.includes(p.id)) : undefined;
  const needs=order && sealNeeds(order,ledger.confirmed);
  const open=seals?.reward===point.id && order ?
    order.find(p=>guide.fieldSource(p.id)) ?? order.find(p=>guide.fieldSource(p.id,true)) : undefined;
  const phase=sealPhase(point.id);
  const next=phase && !guide.progress.reviewing ? guide.progress.ahead?.[0] : undefined;
  const nextPhase=next!==undefined ? sealPhase(guide.route.points[next].id) : undefined;
  const pending=open && ledger.visited.includes(open.id);
  const entrance=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  return <>
    {entrance && <PanelSectionRow><DialogButton style={{...button,whiteSpace:"normal"}} onClick={()=>guide.showSurfaceEntrance()}>
      <div>{guide.route.mapId===7 ? "岛上锚点没开，先找冥鱼" : "荒海锚点没开，从地表走"}</div>
      <div style={{fontSize:12}}>从{entrance[0].name}出发</div>
    </DialogButton></PanelSectionRow>}
    {beforeDrain(point) && <PoolWarning guide={guide}/>}
    {visit && !guide.finished && <VisitCard guide={guide} visit={visit} here/>}
    {lead && earlier && <PanelSectionRow>
      <DialogButton style={button}
        onClick={()=>guide.leaveField(lead.source,earlier.pending ? earlier.target : undefined)}>
        <div>{earlier.pending ? "移回未到，复核前置" : "先去前一站"}</div>
        <div style={{fontSize:13}}>{lead.label} · 保留这里</div>
      </DialogButton>
    </PanelSectionRow>}
    {!guide.finished && guide.route.mapId===7 && <BookNotes key={point.id} guide={guide} at={point.id}/>}
    <Mechanisms key={point.id} guide={guide}/>
    {lead && <CheckedSources key={"lead"+point.id} guide={guide} ids={[lead.source]}/>}
    {group && !guide.finished && <>
      <PanelSectionRow><div style={note}>
        <div style={{color:"#ffdb95"}}>{group.name} · 已记 {group.items.filter(([id])=>inazumaItems.includes(id)).length}/{group.items.length}</div>
        {group.uses.includes(70023179) ? (gate ?
          "三处试炼后分别再交谈。回大日御舆下层供奉，乘旋涡登顶找阿倍良久取神舆之辔。" :
          "开箱后再和阿倍良久对话。拿到供奉才勾选，宝箱单独确认。") :
          "勾选只记备忘，点位仍需单独确认。"}
      </div></PanelSectionRow>
      {items.map(([id,label])=><Supply key={id} guide={guide} id={id} label={label} jump={gate}/>)}
      {gate && <CheckedSources key={point.id} guide={guide} ids={items.map(([id])=>id)}/>}
    </>}
    {seals && !guide.finished && <PanelSectionRow>
      <div style={note}>
        <div style={{color:"#a2dede"}}>本组封锁点 · 已核 {ids.filter(id=>ledger.confirmed.includes(id)).length}/{ids.length}
          {" · 奖励"}{ledger.confirmed.includes(seals.reward) ? "已确认" : ledger.visited.includes(seals.reward) ? "待核" : "未确认"}</div>
        {phase && <div style={{color:"#ffdb95"}}>此印需要{phase}
          {nextPhase && (phase===nextPhase ? " · 下一印无需切换" : " · 下一印切"+nextPhase)}</div>}
        {needs && <div>本组未核对的印需要键纹 {needs}，请核实背包。</div>}
        <div>白夜 {seals.day.length} 处 · 常夜 {seals.night.length} 处。拾取、解印和领奖分开确认。</div>
        {open && !pending && !guide.checkpoint.via && <DialogButton style={{...button,background:"#087562",color:"white"}}
          onClick={()=>guide.leaveField(open.id,undefined,true)}>我在现场，直接去解印</DialogButton>}
        {open && <DialogButton onClick={()=>guide.leaveField(open.id,pending ? open.id : undefined)}>
          {pending ? "移回未到，复核 "+open.script?.no : guide.checkpoint.via ? "去核对这组封锁点" : "从锚点去解印"}
        </DialogButton>}
      </div>
    </PanelSectionRow>}
    {seals?.reward===point.id && <CheckedSources key={"seal"+point.id} guide={guide} kind="封锁点" ids={ids}/>}
    {seals && !guide.finished && !guide.progress.reviewing && needs && !ledger.confirmed.includes(point.id) &&
      !ledger.visited.includes(point.id) && <FindKey key={point.id} guide={guide}/>}
  </>;
}
