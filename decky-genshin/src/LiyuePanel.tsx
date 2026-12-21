import { useState } from "react";
import { DialogButton, Focusable, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { MINE, LUMEN, ORE, CAVERNS, CACHES } from "./mineRoutes";
import { CARP, CHECK, LOST, SHRINES, STONES, SURFACE } from "./liyueField";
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

export function LiyueModes({guide,select}:{guide:Guide;select:(id:string)=>void}) {
  const [notes,setNotes]=useState(false);
  const id=guide.route.id;
  const choose=(route:string,name:string)=><DialogButton style={id===route ? active : button}
    onClick={()=>select(route)}>{name}</DialogButton>;
  return <>
    <PanelSectionRow>
      <div style={note}>
        <div style={{fontSize:15,color:"#8ee8d7",marginBottom:3}}>璃月 · 选择跑法</div>
        <div>地表全收先跑顺路收集，再接补漏、地灵龛、苍灵鲤、老石和层岩地表。机关核对另列。</div>
        <div>各自保留断点，共用已收和待核记录。</div>
      </div>
    </PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(COMPLETE,"地表全收")}{choose(TOUR,"顺路收集")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(VIDEO,"原片顺序")}{choose(LIYUE,"旧版连跑")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(GEO,"神瞳补收")}{choose(CARP,"苍灵鲤")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(SHRINES,"地灵龛")}{choose(LOST,"本篇补漏")}{choose(CHECK,"机关核对")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(SURFACE,"层岩地表")}{choose(STONES,"老石")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><div style={note}>地下矿区 · 先完成「巧瞒七星解磐键」，在游戏中进入地下再选线。两张地图各有断点。</div></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(MINE,"矿区连跑")}{choose(CAVERNS,"宝箱与解谜")}
    </Focusable></PanelSectionRow>
    <PanelSectionRow><Focusable flow-children="row" style={row}>
      {choose(LUMEN,"流明晶石")}{choose(ORE,"原矿")}{choose(CACHES,"石堆藏物箱")}
    </Focusable></PanelSectionRow>
    <Offerings guide={guide}/>
    <PanelSectionRow><DialogButton onClick={()=>setNotes(!notes)}>
      {notes ? "收起道具记录" : "前置道具 · 沉玉谷 "+guide.settings.chenyuItems.length+"/"+CHENYU_ITEMS.length}
    </DialogButton></PanelSectionRow>
    {notes && <>
      <PanelSectionRow><ToggleField label="已备齐九颗追叙之石"
        description="在游戏中确认。已经嵌入石柱的也算。"
        checked={guide.settings.pillarsReady}
        onChange={pillarsReady=>guide.configure({pillarsReady})} /></PanelSectionRow>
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
    const canDefer=guide.afterPillars>=0;
    return <>
      <PanelSectionRow><div style={{...note,color:"#ffdb95"}}>
        <div style={{fontSize:16,fontWeight:600,marginBottom:3}}>靖世九柱 · 箱 954–964</div>
        <div>璃月神像升到十级需供奉 130 颗，另有 1 颗多余。请在游戏中核对九颗追叙之石，已嵌入的也算。</div>
        {eyes && <div>岩神瞳已确认 {count}/{eyes.points.length} · 待核 {review}</div>}
        <div>自动切点已停。{canDefer ? "暂缓不会改动本段记录。" : "可到「路线」选择其他分段。"}</div>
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
    {!reviewing && <Offerings guide={guide} at={point.id}/>}
    {back && <PanelSectionRow>
      <DialogButton onClick={()=>guide.returnToPillars()}>返回靖世九柱</DialogButton>
    </PanelSectionRow>}
    {point.sectionId===PILLARS && guide.settings.pillarsReady && !reviewing && !guide.finished &&
      <PanelSectionRow><DialogButton onClick={()=>guide.configure({pillarsReady:false})}>重新核对追叙之石</DialogButton></PanelSectionRow>}
    {items.map(item=><ItemNote key={item.id} guide={guide} item={item}/>)}
  </>;
}
