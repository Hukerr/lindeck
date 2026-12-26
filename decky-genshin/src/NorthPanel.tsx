import { useState } from "react";
import { DialogButton, DropdownItem, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import type { Plan } from "./planner";
import { FieldSources } from "./FieldPanel";
import { northHint, northItem, northItems, northKey, northLimits } from "./northProgress";

const text={fontSize:13,lineHeight:"19px",width:"100%",color:"#cbdce8",overflowWrap:"anywhere"} as const;
const button={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
type Props={guide:Guide};
function Count({guide,item}:Props&{item:string}) {
  const {northCounts}=guide.settings;
  return <PanelSectionRow><DropdownItem layout="below" label={northItems[item]} selectedOption={northCounts[item] ?? 0}
    rgOptions={Array.from({length:northLimits[item]+1},(_,n)=>({data:n,label:n ? String(n) : "0 · 未记"}))}
    onChange={({data})=>guide.configure({northCounts:{...northCounts,[item]:data}})}/></PanelSectionRow>;
}
function Memo({guide,id,gate}:Props&{id:string;gate:[string,string]}) {
  const done=guide.settings.northDone;
  return <PanelSectionRow><ToggleField label={gate[0]+" · 已具备条件"} description={gate[1]} checked={done.includes(id)}
    onChange={v=>guide.configure({northDone:[...done.filter(k=>k!==id),...(v ? [id] : [])]})}/></PanelSectionRow>;
}
export function NorthNotes({guide,plan}:Props&{plan:Plan}) {
  const [open,set]=useState("");
  const gates=new Map<string,[string,string]>(),stock=new Set<string>();
  for (const p of plan.collection!.points) {
    const id=northKey(p),item=northItem(p);
    if (id && p.north?.gate && !p.north.story && !item) gates.set(id,p.north.gate);
    if (item) stock.add(item);
  }
  const items=[...gates];
  const fold=(id:string,title:string)=><PanelSectionRow><DialogButton style={button} onClick={()=>set(id===open ? "" : id)}>
    {id===open ? "收起 · " : ""}{title}</DialogButton></PanelSectionRow>;
  return <>
    <PanelSectionRow><div style={text}>按游戏里的背包和任务进度填写。手记只调整出发提醒，不会代拿物品或确认路线。</div></PanelSectionRow>
    {!!stock.size && fold("stock","背包与交付记录")}
    {open==="stock" && [...stock].map(item=><Count key={item} guide={guide} item={item}/>)}
    {items.map(([id,gate],i)=>i%5===0 && <div key={id}>
      {fold(id,gate[0]+(i+1<items.length ? " 等 "+Math.min(items.length-i,5)+" 项" : ""))}
      {id===open && items.slice(i,i+5).map(([k,v])=><Memo key={k} guide={guide} id={k} gate={v}/>)}
    </div>)}
  </>;
}
export function NorthNotice({guide}:Props) {
  const [open,set]=useState("");
  const p=guide.northStop;
  if (!p || guide.finished) return null;
  const {gate,need,story}=p.north!,item=northItem(p),id=northKey(p);
  const hint=northHint(p,guide.settings);
  const seen=guide.settings.ledger.confirmed;
  const touchable=!guide.progress.reviewing && !seen.includes(p.id) && !guide.settings.ledger.visited.includes(p.id);
  const first=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  const fold=(k:string,label:string)=><PanelSectionRow><DialogButton style={button} onClick={()=>set(open===k ? "" : k)}>
    {open===k ? "收起 · " : ""}{label}</DialogButton></PanelSectionRow>;
  return <>
    {first && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.showSurfaceEntrance()}>
      锚点没开，先找入口<div style={{fontSize:12,color:"#9ef1d9"}}>从{first[0].name}出发</div></DialogButton></PanelSectionRow>}
    {hint && hint!==guide.departureReminder && <PanelSectionRow><div style={{...text,color:"#ffdb95"}}>{hint}</div></PanelSectionRow>}
    {story && touchable && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.deferStory(p.id)}>
      本段剩余 {guide.remainingStory.length} 处转待核
      <div style={{fontSize:12}}>不记已收，可从待回访逐个核对</div></DialogButton></PanelSectionRow>}
    {item && <Count guide={guide} item={item}/>}
    {item && touchable && <PanelSectionRow><DialogButton style={button}
      onClick={()=>guide.deferVisit(p.id)}>{guide.nextAfterVisit ? "只留这处待回访，继续跑图" : "材料没齐，留待核对"}</DialogButton></PanelSectionRow>}
    {gate && id && !item && !story && touchable && <>
      {fold("memo",guide.settings.northDone.includes(id) ? "查看已记的条件" : "核对前置 · "+gate[0])}
      {open==="memo" && <Memo guide={guide} id={id} gate={gate}/>}
    </>}
    {need && touchable && <>
      {fold("need",need.name+" · 已核 "+need.ids.filter(k=>seen.includes(k)).length+"/"+need.ids.length+" 处")}
      {open==="need" && <>
        {need.count<need.ids.length && <PanelSectionRow><div style={text}>下列地点任选。已核的地点不代表背包还剩这些物品。</div></PanelSectionRow>}
        <FieldSources guide={guide} need={need}/>
      </>}
    </>}
  </>;
}
