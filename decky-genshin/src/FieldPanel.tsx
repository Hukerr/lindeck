import { useState, type ReactNode } from "react";
import { DialogButton, DropdownItem, PanelSectionRow } from "@decky/ui";
import type { Guide } from "./guide";
import { sumeruVisit } from "./sumeruProgress";
import { ENKANOMIYA, INAZUMA, SUMERU } from "./smartRoute";

const note={fontSize:13,lineHeight:"19px",color:"#cbdce8",width:"100%"};

type Destinations = Guide["fieldDestinations"];
const pageSize=8;

// The same compact list is used from the live walk and the region menu.
// Filtering changes only which buttons are visible, never the stored order.
export function ReturnList({rows,render}:{rows:Destinations;render:(entry:Destinations[number])=>ReactNode}) {
  const [area,setArea]=useState("");
  const [page,setPage]=useState(0);
  if (rows.length<=pageSize) return <>{rows.map(render)}</>;
  const areas=new Map<string,number>();
  for (const {point} of rows) areas.set(point.area,(areas.get(point.area) ?? 0)+1);
  const active=areas.size>1 && areas.has(area) ? area : "";
  const filtered=active ? rows.filter(r=>r.point.area===active) : rows;
  const pages=Array.from({length:Math.ceil(filtered.length/pageSize)},(_,data)=>{
    const first=data*pageSize;
    return {data,label:(first+1)+"–"+Math.min(first+pageSize,filtered.length)+" / "+filtered.length};
  });
  const selected=Math.min(page,pages.length-1);
  return <>
    {areas.size>1 && <DropdownItem label="按区域找" layout="below" selectedOption={active}
      rgOptions={[{data:"",label:"全部 · "+rows.length+" 处"},...Array.from(areas,([data,n])=>({data,label:data+" · "+n+" 处"}))]}
      onChange={({data})=>{setArea(data);setPage(0);}}/>}
    {pages.length>1 && <DropdownItem label="暂缓记录 · 最近在前" layout="below"
      selectedOption={selected} rgOptions={pages} onChange={({data})=>setPage(data)}/>}
    {filtered.slice(selected*pageSize,(selected+1)*pageSize).map(render)}
  </>;
}

export function FieldReturns({guide}:{guide:Guide}) {
  const [expanded,setExpanded]=useState(false);
  const returns=guide.fieldDestinations;
  const local=guide.sealReturn ?? guide.sumeruReturn;
  return <>
    {guide.settings.inazumaTrip && <PanelSectionRow>
      <div style={note}>临时补收中。离开后恢复原断点，保留新进度。</div>
    </PanelSectionRow>}
    {returns.length>0 && <>
      {returns.length>1 && <PanelSectionRow>
        <DialogButton onClick={()=>setExpanded(!expanded)}>{expanded ? "收起" : "查看"}暂缓记录 · {returns.length} 处</DialogButton>
      </PanelSectionRow>}
      <ReturnList key={expanded ? "all" : "latest"} rows={expanded ? returns : returns.slice(0,1)} render={({mark,point,route})=>
        <PanelSectionRow key={mark.route+"/"+mark.id}>
          <DialogButton onClick={()=>guide.returnToField(mark)}>
            <div>{local===mark ? "从锚点返回" : "返回"} · {sumeruVisit(point.id)?.name ?? point.chapter?.name}</div>
            <div style={{fontSize:12}}>{sumeruVisit(point.id) ? point.chapter?.name : route.area} · {point.script?.no}</div>
          </DialogButton>
        </PanelSectionRow>}/>
    </>}
  </>;
}

export function FieldDefer({guide}:{guide:Guide}) {
  const next=guide.nextFieldSection;
  if (!next) return null;
  return <PanelSectionRow>
    <DialogButton onClick={()=>guide.leaveField()}>
      <div>暂缓本段，不记已到</div>
      <div style={{fontSize:12}}>下一段 · {next.name}</div>
    </DialogButton>
  </PanelSectionRow>;
}

export function FieldNext({guide}:{guide:Guide}) {
  // The seal cursor may already be pointing to a different group.
  // Put the completed reward above that group's instructions.
  const local=guide.sealReturn;
  const reward=local && guide.fieldDestinations.find(d=>d.mark===local)?.point;
  if (local && reward) return <PanelSectionRow>
    <DialogButton style={{background:"#087562",color:"white"}} onClick={()=>guide.returnToField(local,{onSite:true})}>
      <div style={{fontSize:12}}>{reward.chapter?.name} · {reward.script?.no} 已解印</div>
      <div>我在现场，回本组奖励点</div>
      <div style={{fontSize:12}}>不用传送，领奖后再确认</div>
    </DialogButton>
  </PanelSectionRow>;
  const here=guide.sumeruReturn;
  if (here) return <PanelSectionRow>
    <DialogButton style={{background:"#087562",color:"white"}} onClick={()=>guide.returnToField(here,{onSite:true})}>
      <div>我在现场，切回原线</div>
      <div style={{fontSize:12}}>保留已核步骤，单独确认{guide.sumeruStop?.name}</div>
    </DialogButton>
  </PanelSectionRow>;
  const plan=guide.plan;
  if (!guide.finished || !plan || ![INAZUMA,ENKANOMIYA,SUMERU].includes(plan.id)) return null;
  const {confirmed,visited}=guide.settings.ledger;
  const seen=new Set([...confirmed,...visited]);
  const routes=plan.variants ?? [];
  const prefix=plan.id+(plan.id===SUMERU ? ":zone:" : ":island:");
  const regions=routes.filter(r=>r.id.startsWith(prefix));
  const index=regions.findIndex(r=>r.id===guide.route.id);
  // Offer the next region, then any remaining main or optional points.
  // Crossing into map 7 always requires a separate explicit selection.
  const next=[...(index<0 ? [] : regions.slice(index+1)),...routes.filter(r=>
    r.id===plan.id+":complete" || r.id===plan.id+":rocks" || r.id===plan.id+":crates" || r.id===plan.id+":seals")];
  for (const r of next) {
    const left=r.points.filter(p=>!seen.has(p.id)).length;
    if (left) return <PanelSectionRow>
      <DialogButton onClick={()=>guide.configure({route:r.id})}>接着跑 · {r.area} · 余 {left} 点</DialogButton>
    </PanelSectionRow>;
  }
  return null;
}
