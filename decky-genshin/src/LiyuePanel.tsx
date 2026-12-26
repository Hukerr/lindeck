import { useState } from "react";
import { DialogButton, Focusable, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { MINE, CACHES } from "./mineRoutes";
import { CHECK } from "./liyueField";
import { CHENYU_ITEMS, OFFERINGS, COMPLETE, GEO, LIYUE, PILLARS, TOUR, VIDEO } from "./liyueTour";

const note={fontSize:13,lineHeight:"19px",color:"#cadbe7",width:"100%"};
const row={display:"flex",gap:6,width:"100%"};
const button={flex:1,minWidth:0,padding:"8px 3px",fontSize:14};
const active={...button,background:"#087562",color:"#fff"};

function ItemNote({guide,item}:{guide:Guide;item:typeof CHENYU_ITEMS[number]}) {
  const recorded=guide.settings.chenyuItems;
  const checked=recorded.includes(item.id);
  return <PanelSectionRow>
    <ToggleField label={item.name+(checked ? " · 已取过" : " · 未确认")}
      description={item.source+" → "+item.use}
      checked={checked} onChange={value=>guide.configure({
        chenyuItems:value ? [...recorded.filter(id=>id!==item.id),item.id] : recorded.filter(id=>id!==item.id),
      })} />
  </PanelSectionRow>;
}

function Offerings({guide,at}:{guide:Guide;at?:number}) {
  const [open,setOpen]=useState(false);
  const saved=guide.settings.offerings;
  const nearby=OFFERINGS.find(item=>item.at===at);
  if (at && at!==24963 && !nearby) return null;
  const rows=nearby ? [nearby] : open ? OFFERINGS : [];
  return <>
    {!nearby && <PanelSectionRow><DialogButton onClick={()=>setOpen(!open)}>
      {open ? "收起" : "千年千岩 · "}六件供物 {saved.length}/{OFFERINGS.length}
    </DialogButton></PanelSectionRow>}
    {rows.map(item=><PanelSectionRow key={item.key}>
      <ToggleField label={item.name+" · 曾取得"} checked={saved.includes(item.key)}
        description={item.tip} onChange={value=>guide.configure({offerings:value
          ? [...saved.filter(k=>k!==item.key),item.key] : saved.filter(k=>k!==item.key)})} />
    </PanelSectionRow>)}
  </>;
}

export function LiyueNotes({guide}:{guide:Guide}) {
  const [notes,setNotes]=useState(false);
  return <>
    <PanelSectionRow><ToggleField label="靖世九柱 · 追叙之石已备齐"
      description="共九颗，已嵌入石柱的也算。"
      checked={guide.settings.pillarsReady}
      onChange={pillarsReady=>guide.configure({pillarsReady})} /></PanelSectionRow>
    <Offerings guide={guide}/>
    <PanelSectionRow><DialogButton onClick={()=>setNotes(!notes)}>
      {notes ? "收起沉玉谷道具" : "沉玉谷道具 "+guide.settings.chenyuItems.length+"/"+CHENYU_ITEMS.length}
    </DialogButton></PanelSectionRow>
    {notes && <>
      <PanelSectionRow><div style={note}>沉玉谷只记录曾经取得的道具。使用后保留勾选，不影响开箱进度。</div></PanelSectionRow>
      {CHENYU_ITEMS.map(item=><ItemNote key={item.id} guide={guide} item={item}/>)}
    </>}
  </>;
}

// Stay on the active map. The player chooses when to leave the current
// route and may still need to review its pending markers first.
function ContinueWalk({guide}:{guide:Guide}) {
  if (!guide.finished) return null;
  const {id}=guide.route;
  const next=id===MINE ? [CACHES] : id===COMPLETE ? [CHECK] :
    [LIYUE,VIDEO,TOUR].includes(id) ? [COMPLETE,CHECK] : [];
  if (!next.length) return null;
  const {confirmed,visited}=guide.settings.ledger;
  const seen=new Set([...confirmed,...visited]);
  for (const name of next) {
    const route=guide.plan?.variants?.find(r=>r.id===name);
    if (!route) continue;
    const left=route.points.filter(p=>!seen.has(p.id)).length;
    if (left) return <PanelSectionRow>
      <DialogButton onClick={()=>guide.configure({route:route.id})}>
        接着跑 · {route.area} · 余 {left} 点
      </DialogButton>
    </PanelSectionRow>;
  }
  return null;
}

export function LiyueNotice({guide}:{guide:Guide}) {
  const {index,reviewing}=guide.progress;
  const point=guide.regional?.points[index];
  if (guide.plan?.id===MINE) return <ContinueWalk guide={guide}/>;
  if (guide.plan?.id!==LIYUE || !point) return null;
  if (guide.needsStones) {
    const eyes=guide.plan.variants?.find(r=>r.id===GEO);
    const {confirmed,visited}=guide.settings.ledger;
    const done=new Set(confirmed), pending=new Set(visited);
    const count=eyes?.points.filter(p=>done.has(p.id)).length ?? 0;
    const review=eyes?.points.filter(p=>pending.has(p.id)).length ?? 0;
    const canCheck=eyes && count<eyes.points.length;
    const canDefer=guide.canDeferPillars;
    return <>
      <PanelSectionRow><div style={{...note,color:"#ffdb95"}}>
        <div style={{fontSize:16,fontWeight:600,marginBottom:3}}>靖世九柱 · 箱 954–964</div>
        <div>璃月神像升到十级需供奉 130 颗，另有 1 颗多余。请在游戏中核对九颗追叙之石，已嵌入的也算。</div>
        {eyes && <div>岩神瞳已确认 {count}/{eyes.points.length} · 待核 {review}</div>}
        <div>自动切点已停。{canDefer ? "暂缓不会改动本段记录。" : "可从「地区」进入更多功能选择分段。"}</div>
      </div></PanelSectionRow>
      <PanelSectionRow><DialogButton style={active} preferredFocus
        onClick={()=>guide.configure({pillarsReady:true,pillarsReturn:undefined})}>已备齐，继续九柱</DialogButton></PanelSectionRow>
      {(canCheck || canDefer) && <PanelSectionRow><Focusable flow-children="row" style={row}>
        {canCheck && <DialogButton style={button} onClick={()=>guide.leavePillars(true)}>
          {count+review===eyes.points.length ? "复核神瞳" : count>=130 ? "查看神瞳" : "先补神瞳"}
        </DialogButton>}
        {canDefer && <DialogButton style={button} onClick={()=>guide.leavePillars(false)}>暂缓整段</DialogButton>}
      </Focusable></PanelSectionRow>}
    </>;
  }
  const back=point.sectionId!==PILLARS && guide.pillarsDestination;
  const items=reviewing ? [] : CHENYU_ITEMS.filter(item=>item.id===point.id || item.needed.includes(point.id));
  return <>
    <ContinueWalk guide={guide}/>
    {guide.surfaceEntrance && <PanelSectionRow><DialogButton style={button}
      onClick={()=>guide.showSurfaceEntrance()}>地下锚点没开，从地表走</DialogButton></PanelSectionRow>}
    {!reviewing && <Offerings guide={guide} at={point.id}/>}
    {back && <PanelSectionRow>
      <DialogButton onClick={()=>guide.returnToPillars()}>返回靖世九柱</DialogButton>
    </PanelSectionRow>}
    {point.sectionId===PILLARS && guide.settings.pillarsReady && !reviewing && !guide.finished &&
      <PanelSectionRow><DialogButton onClick={()=>guide.configure({pillarsReady:false})}>重新核对追叙之石</DialogButton></PanelSectionRow>}
    {items.map(item=><ItemNote key={item.id} guide={guide} item={item}/>)}
  </>;
}
