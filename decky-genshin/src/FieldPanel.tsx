import { useEffect, useState, type ReactNode } from "react";
import { DialogButton, DropdownItem, PanelSectionRow } from "@decky/ui";
import type { Guide } from "./guide";
import { sumeruVisit } from "./sumeruProgress";
import { isMondField } from "./mondLinks";
import { mondRevisit, mondVisit } from "./mondProgress";
import { natlanRevisit, natlanVisit, raceDelay, raceHint } from "./natlanProgress";
import { isNatlanField, natlanNeeds } from "./natlanLinks";
import { fontaineVisit } from "./fontaineProgress";
import { poolCrates } from "./inazumaProgress";
import { northHint } from "./northProgress";
import { TEMPLE, SNEZHNAYA, NOD, MOON, MONDSTADT, ENKANOMIYA, INAZUMA, SUMERU, FONTAINE, OLD_SEA, NATLAN, SACRED_MOUNTAIN } from "./smartRoute";

const note={fontSize:13,lineHeight:"19px",color:"#cbdce8",width:"100%"};

type Destinations = Guide["fieldDestinations"];
const pageSize=8;

export function RaceClock({start}:{start:number}) {
  const [,refresh]=useState(0);
  const now=Date.now();
  useEffect(()=>{
    if (!start || now>=start+raceDelay) return;
    // Wake on the next displayed minute boundary, including the exact finish.
    const left=start+raceDelay-now;
    const timer=setTimeout(()=>refresh(Date.now()),now<start ? Math.min(60000,start-now) : left%60000 || 60000);
    return ()=>clearTimeout(timer);
  },[start,now]);
  return <>{raceHint(start,now)}</>;
}

export function ReturnNote({guide,point}:{guide:Guide;point:Destinations[number]["point"]}) {
  if (point.north) {
    const detail=northHint(point,guide.settings);
    return detail ? <div style={{fontSize:12,color:"#ffdb95"}}>{detail}</div> : null;
  }
  if (!isNatlanField(point) && !isMondField(point)) return null;
  const hint=isMondField(point) ? mondRevisit(point.id,guide.settings) : point.id===82665 ? <RaceClock start={guide.settings.natlanRace}/> :
    natlanRevisit(point.id,guide.settings,natlanNeeds.get(point.id)?.ids);
  return hint ? <div style={{fontSize:12,lineHeight:"17px",color:"#ffe09c"}}>{hint}</div> : null;
}

// The same compact list is used from the live walk and the region menu.
// Filtering changes only which buttons are visible, never the stored order.
export function ReturnList<T extends {point:{area:string}}>({rows,render,title}:{rows:T[];render:(entry:T)=>ReactNode;title?:string}) {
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
    {pages.length>1 && <DropdownItem label={title ?? "暂缓记录 · 最近在前"} layout="below"
      selectedOption={selected} rgOptions={pages} onChange={({data})=>setPage(data)}/>}
    {filtered.slice(selected*pageSize,(selected+1)*pageSize).map(render)}
  </>;
}

// Offer directions for a checked source without undoing it. Keep the
// larger lists (e.g. the forest treasure room) usable on the D-pad.
export function CheckedSources({guide,ids,kind="点",preferred=[]}:{
  guide:Guide;ids:readonly number[];kind?:string;preferred?:readonly number[];
}) {
  const [expanded,setExpanded]=useState(false);
  const [page,setPage]=useState(0);
  const [pin,setPin]=useState<number>();
  const at=guide.fieldStop?.id;
  const {confirmed,visited}=guide.settings.ledger;
  if (!at || guide.progress.reviewing || guide.finished || confirmed.includes(at) || visited.includes(at)) return null;
  const seen=new Set(confirmed);
  const checked=[...new Set([...preferred.filter(id=>ids.includes(id)),...ids].filter(id=>seen.has(id)))];
  if (!checked.length) return null;
  const pages=Array.from({length:Math.ceil(checked.length/pageSize)},(_,data)=>{
    const start=data*pageSize;
    return {data,label:(start+1)+"–"+Math.min(start+pageSize,checked.length)+" / "+checked.length};
  });
  const n=page<pages.length ? page : 0;
  const wanted=new Set(checked.slice(n*pageSize,(n+1)*pageSize));
  // Preserve the offered order across pages, including nearby keys first.
  const points=expanded ? Array.from(wanted).flatMap(id=>guide.checkedSource(id) ?? []) : [];
  const active=points.find(p=>p.id===pin) ?? points[0];
  const label=(p:typeof points[number])=>(preferred.includes(p.id) ? "本组 · " : "")+p.script!.no+" · "+p.chapter!.name;
  return <>
    <PanelSectionRow><DialogButton onClick={()=>setExpanded(!expanded)}>
      {expanded ? "收起回查" : "回查已确认的"+kind} · {checked.length} 处
    </DialogButton></PanelSectionRow>
    {expanded && active && <>
      {pages.length>1 && <PanelSectionRow>
        <DropdownItem label="回查范围" layout="below" selectedOption={n} rgOptions={pages}
          onChange={({data})=>{setPage(data);setPin(undefined);}}/>
      </PanelSectionRow>}
      {points.length>1 && <PanelSectionRow>
        <DropdownItem label="已确认的点" layout="below" selectedOption={active.id}
          rgOptions={points.map(p=>({data:p.id,label:label(p)}))}
          onChange={({data})=>setPin(data)}/>
      </PanelSectionRow>}
      <PanelSectionRow><div style={note}>
        <div style={{color:"#9ef1d9"}}>{label(active)}</div>
        <div>{active.tip}</div>
      </div></PanelSectionRow>
      <PanelSectionRow><DialogButton style={{whiteSpace:"normal"}} onClick={()=>guide.showCheckedSource(active.id,at)}>
        <div>带我回查</div><div style={{fontSize:12}}>只看路线，不撤销记录</div>
      </DialogButton></PanelSectionRow>
    </>}
  </>;
}

const sourceButton={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
export function FieldSources({guide,need}:{guide:Guide;need:{ids:number[];one?:boolean}}) {
  const [pick,setPick]=useState<number>();
  const accent={fontSize:12,color:"#9ef1d9"};
  const options=need.ids.flatMap(id=>{
    const dest=guide.fieldSource(id,true);
    if (!dest) return [];
    const pin=dest.route.points[dest.index];
    return [{id,pin,dest,label:(dest.pending ? "待核 · " : "")+pin.script!.no+" · "+pin.chapter!.name}];
  });
  const selected=options.find(o=>o.id===pick) ?? options.find(o=>o.dest.nearby) ?? options[0];
  return <>
    {need.one && <PanelSectionRow><div style={note}>书柜每次需要一本。先看背包，缺书再选来源。</div></PanelSectionRow>}
    {options.length>1 && <PanelSectionRow>
      <DropdownItem label="选择要补的地点" layout="below" selectedOption={selected.id}
        rgOptions={options.map(o=>({data:o.id,label:o.label}))} onChange={({data})=>setPick(data)}/>
    </PanelSectionRow>}
    {selected && <>
      <PanelSectionRow><div style={note}>
        <div style={accent}>{selected.label}</div>
        {selected.dest.route.mapId!==guide.route.mapId && <div style={{color:"#ffdb95"}}>先在游戏内切到远古圣山地图，打开圣山上层。</div>}
        {selected.pin.tip}
      </div></PanelSectionRow>
      {selected.dest.nearby && <PanelSectionRow><DialogButton style={sourceButton}
        onClick={()=>guide.leaveField(selected.id,undefined,true)}>我在现场，直接补这处</DialogButton></PanelSectionRow>}
      <PanelSectionRow><DialogButton style={sourceButton}
        onClick={()=>guide.leaveField(selected.id,selected.dest.pending ? selected.id : undefined)}>
        {selected.dest.pending ? "重新跑这一处待核" : selected.dest.route.mapId!==guide.route.mapId ? "去远古圣山补这处" : "从锚点去补这处"}
        <div style={accent}>保留这里的断点</div>
      </DialogButton></PanelSectionRow>
    </>}
    <CheckedSources guide={guide} ids={need.ids}/>
  </>;
}

export function FieldReturns({guide}:{guide:Guide}) {
  const [expanded,setExpanded]=useState(false);
  const shortcut=guide.keyReturn ?? guide.obeliskReturn ?? guide.linkedReturn;
  const returns=guide.fieldDestinations.filter(d=>d.mark!==shortcut?.mark);
  const local=guide.sealReturn ?? guide.localReturn ?? guide.poolReturn;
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
          <DialogButton style={sourceButton} onClick={()=>guide.returnToField(mark)}>
            {route.mapId!==guide.route.mapId && <div style={{fontSize:12,color:"#ffdb95"}}>切回{route.mapId===36 ? "远古圣山" : "提瓦特 · 纳塔"}地图</div>}
            <div>{local===mark ? "从锚点返回" : "返回"} · {mondVisit(point.id)?.name ?? natlanVisit(point.id)?.name ?? fontaineVisit(point.id)?.name ?? sumeruVisit(point.id)?.name ?? point.chapter?.name}</div>
            <div style={{fontSize:12}}>{mondVisit(point.id) || natlanVisit(point.id) || fontaineVisit(point.id) || sumeruVisit(point.id) ? point.chapter?.name+" · " :
              point.script?.no.startsWith(route.area+" ") ? "" : route.area+" · "}{point.script?.no}</div>
            <ReturnNote guide={guide} point={point}/>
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
  const key=guide.keyReturn;
  if (key) return <PanelSectionRow>
    <DialogButton style={{background:"#087562",color:"white",whiteSpace:"normal"}} onClick={()=>guide.returnToField(key.mark)}>
      <div>回去解印 · {key.point.script?.no}</div>
      <div style={{fontSize:12}}>{key.point.chapter?.name} · 从锚点出发</div>
    </DialogButton>
  </PanelSectionRow>;
  const obelisk=guide.obeliskReturn;
  if (obelisk) return <PanelSectionRow>
    <DialogButton style={{background:"#087562",color:"white",whiteSpace:"normal"}} onClick={()=>guide.returnToField(obelisk.mark)}>
      <div>回去复原 · {obelisk.point.script?.no}</div>
      <div style={{fontSize:12}}>{obelisk.point.chapter?.name} · 先核对背包</div>
    </DialogButton>
  </PanelSectionRow>;
  const pool=guide.poolReturn;
  if (pool) return <PanelSectionRow>
    <DialogButton style={{background:"#087562",color:"white"}} onClick={()=>guide.returnToField(pool,{onSite:true})}>
      <div>我在水月池，回到原线</div>
      <div style={{fontSize:12}}>{poolCrates.some(id=>guide.settings.ledger.visited.includes(id)) ?
        "开闸前再看一遍待核木匣" : "四只木匣已收，可继续排水"}</div>
    </DialogButton>
  </PanelSectionRow>;
  const here=guide.localReturn;
  if (here) return <PanelSectionRow>
    <DialogButton style={{...sourceButton,background:"#087562",color:"white"}} onClick={()=>guide.returnToField(here,{onSite:true})}>
      <div>我在现场，切回原线</div>
      <div style={{fontSize:12}}>{guide.linkedLocal?.next ? "接着走 · "+guide.linkedLocal.next : "保留已核步骤，单独确认"+guide.fieldStop?.name}</div>
    </DialogButton>
  </PanelSectionRow>;
  const home=guide.linkedReturn;
  if (home) return <PanelSectionRow>
    <DialogButton style={{...sourceButton,background:"#087562",color:"white"}} onClick={()=>guide.returnToField(home.mark)}>
      <div>{home.route.mapId!==guide.route.mapId ? "切回提瓦特 · 纳塔" : "返回原线 · 从锚点出发"}</div>
      <div style={{fontSize:12}}>{home.point.chapter?.name} · {home.point.script?.no}</div>
      <ReturnNote guide={guide} point={home.point}/>
    </DialogButton>
  </PanelSectionRow>;
  const plan=guide.plan;
  if (guide.collecting || !guide.finished || !plan || ![TEMPLE,SNEZHNAYA,NOD,MOON,MONDSTADT,INAZUMA,ENKANOMIYA,SUMERU,FONTAINE,OLD_SEA,NATLAN,SACRED_MOUNTAIN].includes(plan.id)) return null;
  const {confirmed,visited}=guide.settings.ledger;
  const seen=new Set([...confirmed,...visited]);
  const routes=plan.variants ?? [];
  const prefix=plan.id+([SNEZHNAYA,NOD,MOON,MONDSTADT,SUMERU,FONTAINE,OLD_SEA,NATLAN,SACRED_MOUNTAIN].includes(plan.id) ? ":zone:" : ":island:");
  const regions=routes.filter(r=>r.id.startsWith(prefix));
  const index=regions.findIndex(r=>r.id===guide.route.id);
  // Offer the next region, then any remaining main or optional points.
  // Crossing into map 7 always requires a separate explicit selection.
  const next=[...(index<0 ? [] : regions.slice(index+1)),...(plan.id===TEMPLE || plan.id===MOON || plan.id===OLD_SEA || plan.id===SACRED_MOUNTAIN ? [plan.all] : []),...routes.filter(r=>
    r.id===plan.id+":stashes" || r.id===plan.id+":complete" || r.id===plan.id+":rocks" || r.id===plan.id+":totems" || r.id===plan.id+":crates" || r.id===plan.id+":seals")];
  for (const r of next) {
    const left=r.points.filter(p=>!seen.has(p.id)).length;
    if (left) return <PanelSectionRow>
      <DialogButton onClick={()=>guide.configure({route:r.id})}>接着跑 · {r.area} · 余 {left} 点</DialogButton>
    </PanelSectionRow>;
  }
  return null;
}
