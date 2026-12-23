import { useState } from "react";
import { DialogButton, Focusable, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import type { Plan, PlannedRoute } from "./planner";
import { ENKANOMIYA, INAZUMA } from "./smartRoute";
import { prerequisites, sealGroups, supplies } from "./inazumaProgress";

const note={fontSize:13,lineHeight:"19px",color:"#cbdce8",width:"100%"};
const row={display:"flex",gap:6,width:"100%"};
const button={flex:1,minWidth:0,padding:"8px 3px",fontSize:14};
const active={...button,background:"#087562",color:"#fff"};

function Supply({guide,id,label,jump=false}:{guide:Guide;id:number;label:string;jump?:boolean}) {
  const {inazumaItems,ledger}=guide.settings;
  const checked=inazumaItems.includes(id);
  const dest=jump && !checked ? guide.inazumaSource(id,true) : undefined;
  const description=ledger.confirmed.includes(id) ? "来源点已确认" :
    ledger.visited.includes(id) ? "来源点待核" : "来源点未确认";
  return <PanelSectionRow>
    <div style={{width:"100%"}}>
      <ToggleField label={label} checked={checked} description={description}
        onChange={on=>guide.configure({inazumaItems:on ? [...inazumaItems.filter(k=>k!==id),id] : inazumaItems.filter(k=>k!==id)})}/>
      {dest && <DialogButton style={button} onClick={()=>guide.leaveInazuma(id,dest.pending ? dest.target : undefined)}>
        {dest.pending ? "移回未到，去找" : "去找"} · {dest.meeting>=0 ? "木户与木奈第 "+(dest.meeting+1)+" 次对话" : label}
      </DialogButton>}
    </div>
  </PanelSectionRow>;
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

export function InazumaModes({guide,plan,select,preview}:{
  guide:Guide;plan:Plan;select:(id:string)=>void;preview:()=>void;
}) {
  const [notes,setNotes]=useState(false);
  const depths=plan.id===ENKANOMIYA;
  const variants=plan.variants ?? [];
  const main=variants.find(r=>r.id===plan.id+":complete");
  if (!main) return null;
  const islands=variants.filter(r=>r.id.startsWith(plan.id+":island:"));
  const special=variants.filter(r=>r!==main && !islands.includes(r) && r.id!==plan.id+":added");
  const {ledger,inazumaDone}=guide.settings;
  const seen=new Set([...ledger.confirmed,...ledger.visited]);
  const count=(r:PlannedRoute)=>r.points.filter(p=>seen.has(p.id)).length;
  const reached=count(main);
  const started=reached>0 || !!ledger.cursor[main.id];
  const previous=ledger.cursor[plan.id] || (!ledger.cursor[main.id] && !variants.some(v=>ledger.cursor[v.id]) && plan.all.points.some(p=>seen.has(p.id)));
  const checks=prerequisites.filter(item=>["gate","cycle","trials","mirror"].includes(item.key)===depths);
  const pairs=(items:PlannedRoute[])=>items.filter((_,i)=>i%2===0).map((first,i)=>
    <PanelSectionRow key={first.id}><Focusable flow-children="row" style={row}>
      {items.slice(i*2,i*2+2).map(r=><DialogButton key={r.id}
        style={guide.route.id===r.id ? active : button} onClick={()=>select(r.id)}>
        <div>{r.area}</div>
        <div style={{fontSize:12,opacity:.85}}>已到 {count(r)} / {r.points.length}</div>
      </DialogButton>)}
    </Focusable></PanelSectionRow>);
  return <>
    <PanelSectionRow><div style={note}>
      <div style={{fontSize:15,color:"#8ee8d7"}}>{main.area} · 已到 {reached} / {main.points.length}</div>
      {depths ? "完成「止水之潘」，进入渊下宫后再开跑。这里用独立地图，昼夜在机关处切换。" :
        "跟主线乘船到离岛，从七天神像起步。六岛、分岛和专项共用已收与待核，各自保留断点。"}
    </div></PanelSectionRow>
    <PanelSectionRow><DialogButton style={active} onClick={()=>select(main.id)}>
      {reached===main.points.length ? "查看"+main.area : started ? "继续"+main.area :
        depths ? "从蛇肠之路开始" : "从离岛开始 · 六岛连跑"}
    </DialogButton></PanelSectionRow>
    {pairs(islands)}
    <PanelSectionRow><div style={note}>
      {depths ? "键纹已在连跑内。解锁封锁点另记，使用键纹不会清除拾取记录。" :
        "专项补收 · 前四项已在六岛连跑内，木匣单独跑。"}
    </div></PanelSectionRow>
    {pairs(special)}
    <PanelSectionRow><DialogButton onClick={()=>setNotes(!notes)}>
      {notes ? "收起" : ""}前置任务与道具 · {checks.filter(c=>inazumaDone.includes(c.key)).length}/{checks.length}
    </DialogButton></PanelSectionRow>
    {notes && <>
      <PanelSectionRow><div style={note}>按游戏里的实际进度勾选。这里只做备忘，不会跳过或解锁点位。</div></PanelSectionRow>
      {checks.map(({key,name,tip})=><PanelSectionRow key={key}>
        <ToggleField label={name} checked={inazumaDone.includes(key)} description={tip}
          onChange={on=>guide.configure({inazumaDone:on ? [...inazumaDone.filter(k=>k!==key),key] : inazumaDone.filter(k=>k!==key)})}/>
      </PanelSectionRow>)}
      <SupplyNotes guide={guide} depths={depths}/>
    </>}
    {previous && !guide.hasCopy && <PanelSectionRow>
      <DialogButton onClick={preview}>智能换线 · 预览旧版进度</DialogButton>
    </PanelSectionRow>}
    <PanelSectionRow><DialogButton onClick={()=>select(plan.id)}>旧版连跑 · 原片顺序</DialogButton></PanelSectionRow>
  </>;
}

// Avoid a questionnaire on the first run. Only show supplies relevant to
// the current marker, with the full checklist at the corresponding gate.
export function InazumaNotice({guide}:{guide:Guide}) {
  const point=guide.inazumaStop;
  const [expanded,setExpanded]=useState(false);
  if (!point) return null;
  const {inazumaItems,ledger}=guide.settings;
  const group=supplies.find(g=>g.uses.includes(point.id) || g.items.some(([id])=>id===point.id));
  const gate=group?.uses.includes(point.id);
  const items=group?.items.filter(([id])=>gate || id===point.id) ?? [];
  const seals=sealGroups.find(g=>g.reward===point.id || g.day.includes(point.id) || g.night.includes(point.id));
  // Follow the actual walk within a group, including night-first groups.
  const ids=seals ? [...seals.day,...seals.night] : [];
  const order=seals?.reward===point.id ? guide.plan?.variants?.find(r=>r.id===ENKANOMIYA+":seals")
    ?.points.filter(p=>ids.includes(p.id)) : undefined;
  const open=order?.find(p=>guide.inazumaSource(p.id)) ?? order?.find(p=>guide.inazumaSource(p.id,true));
  const pending=open && ledger.visited.includes(open.id);
  const returns=guide.inazumaDestinations;
  return <>
    {guide.settings.inazumaTrip && <PanelSectionRow>
      <div style={note}>正在临时补收，离开这条路线后会恢复它原来的断点。新确认的标记会保留。</div>
    </PanelSectionRow>}
    {returns.length>0 && <>
      {returns.length>1 && <PanelSectionRow>
        <DialogButton onClick={()=>setExpanded(!expanded)}>{expanded ? "收起" : "查看"}暂缓记录 · {returns.length} 处</DialogButton>
      </PanelSectionRow>}
      {returns.slice(0,expanded ? returns.length : 1).map(({mark,point,route})=>
        <PanelSectionRow key={mark.route+"/"+mark.id}>
          <DialogButton onClick={()=>guide.returnToInazuma(mark)}>
            <div>返回 · {point.chapter?.name}</div>
            <div style={{fontSize:12}}>{route.area} · {point.script?.no}</div>
          </DialogButton>
        </PanelSectionRow>)}
    </>}
    {group && !guide.finished && <>
      <PanelSectionRow><div style={note}>
        <div style={{color:"#ffdb95"}}>{group.name} · 已记 {group.items.filter(([id])=>inazumaItems.includes(id)).length}/{group.items.length}</div>
        勾选只记备忘，点位仍需单独确认。
      </div></PanelSectionRow>
      {items.map(([id,label])=><Supply key={id} guide={guide} id={id} label={label} jump={gate}/>)}
    </>}
    {seals && !guide.finished && <PanelSectionRow>
      <div style={note}>
        <div style={{color:"#a2dede"}}>本组封锁点 · 已核 {ids.filter(id=>ledger.confirmed.includes(id)).length}/{ids.length}
          {" · 奖励"}{ledger.confirmed.includes(seals.reward) ? "已确认" : ledger.visited.includes(seals.reward) ? "待核" : "未确认"}</div>
        <div>白夜 {seals.day.length} 处 · 常夜 {seals.night.length} 处。拾取、解印和领奖分开确认。</div>
        {open && <DialogButton onClick={()=>guide.leaveInazuma(open.id,pending ? open.id : undefined)}>
          {pending ? "移回未到，复核 "+open.script?.no : "去核对这组封锁点"}
        </DialogButton>}
      </div>
    </PanelSectionRow>}
  </>;
}

export function InazumaDefer({guide}:{guide:Guide}) {
  const next=guide.nextInazumaSection;
  if (!next) return null;
  return <PanelSectionRow>
    <DialogButton onClick={()=>guide.leaveInazuma()}>
      <div>暂缓本段，不记已到</div>
      <div style={{fontSize:12}}>下一段 · {next.name}</div>
    </DialogButton>
  </PanelSectionRow>;
}

export function InazumaNext({guide}:{guide:Guide}) {
  const plan=guide.plan;
  if (!guide.finished || !plan || (plan.id!==INAZUMA && plan.id!==ENKANOMIYA)) return null;
  const {confirmed,visited}=guide.settings.ledger;
  const seen=new Set([...confirmed,...visited]);
  const routes=plan.variants ?? [];
  const islands=routes.filter(r=>r.id.startsWith(plan.id+":island:"));
  const island=islands.findIndex(r=>r.id===guide.route.id);
  // Offer the next island, then any remaining main or optional points.
  // Crossing into map 7 always requires a separate explicit selection.
  const next=[...(island<0 ? [] : islands.slice(island+1)),...routes.filter(r=>
    r.id===plan.id+":complete" || r.id===plan.id+":crates" || r.id===plan.id+":seals")];
  for (const r of next) {
    const left=r.points.filter(p=>!seen.has(p.id)).length;
    if (left) return <PanelSectionRow>
      <DialogButton onClick={()=>guide.configure({route:r.id})}>接着跑 · {r.area} · 余 {left} 点</DialogButton>
    </PanelSectionRow>;
  }
  return null;
}
