import { useMemo } from "react";
import { DialogButton, PanelSectionRow } from "@decky/ui";
import type { Guide } from "./guide";
import { LIYUE } from "./liyueTour";
import type { PlannedPoint } from "./planner";
import { switchNames, type SwitchMode } from "./smartRoute";

const text={fontSize:13,lineHeight:"19px",color:"#c7d7e4",width:"100%"};
const button={fontSize:14,padding:"9px 4px",width:"100%"};
const primary={...button,background:"#087562",color:"#fff"};
const name=(p:PlannedPoint)=>p.script?.no ?? p.name;

export function SmartRoutes({guide,source,done,cancel}:{guide:Guide;source:string;done:()=>void;cancel:()=>void}) {
  const title=switchNames[source];
  const addedId=source+":added";
  const copy=guide.inCopy;
  const existing=guide.hasCopy && !copy;
  const plan=useMemo(()=>existing ? undefined : guide.smartPreview(source),[guide,source,existing,copy,guide.settings.ledger]);
  const disabled=guide.switching || !!guide.saveError;
  const change=async (mode?:SwitchMode)=>{
    if (await guide.switchSave(mode,source)) done();
  };
  const follow=(mode:SwitchMode)=>{
    if (!copy) return void change(mode);
    if (mode==="added") guide.configure({route:addedId});
    else guide.followCopy(mode==="fill");
    done();
  };
  const next=plan?.next;
  const earlier=plan?.earlier ?? [];
  const added=guide.route.id===addedId;
  const current=guide.route.points[guide.progress.index];
  return <>
    <PanelSectionRow>
      <div style={text}>
        <div style={{color:"#9feddf",fontSize:16,fontWeight:600,marginBottom:5}}>
          {copy ? "正在使用换线副本" : existing ? "已有独立的换线副本" : "旧版连跑 → "+title}
        </div>
        {guide.hasCopy && <div>换线目标 · {title}</div>}
        {existing ? <div>继续上次的副本。原档和副本各自保存，之后的进度互不合并。</div> :
          !plan ? <div>未找到可匹配的{source.slice(6)}旧版进度，已保留当前路线。</div> : <>
            <div>{title} · 已收 {plan.collected}{plan.checked ? " · 已核 "+plan.checked : ""} · 待核 {plan.pending}</div>
            <div>比旧版多 {plan.added} 个点，其中 {plan.addedOpen} 个未到。</div>
            {next ? <div style={{marginTop:9,padding:"8px 10px",borderRadius:5,background:"#213f49"}}>
              {!copy && plan.match && <div>旧版第 {plan.match.oldStop} 站 → {source===LIYUE ? "地表" : "新版"}第 {plan.match.newStop} 站</div>}
              <div style={{fontSize:15,color:"#a5f6df"}}>{copy ? title : "接着跑"} · {name(next)}</div>
              <div>{next.chapter?.name ?? next.area} · {next.name}</div>
            </div> : <div style={{marginTop:6}}>{title}已无未到点。待核点可在跟跑页复核。</div>}
            {earlier.length>0 && <div style={{marginTop:8}}>
              <div style={{color:"#ffda90"}}>旧断点之前还有 {earlier.length} 个未到点</div>
              {earlier.slice(0,3).map(point=><div key={point.id}>{name(point)} · {point.chapter?.name ?? point.area}</div>)}
              {earlier.length>3 && <div>另有 {earlier.length-3} 个点</div>}
              <div>可先补收，也可跑完后半程再回头补。</div>
            </div>}
            <div style={{marginTop:8}}>{copy ? "副本中的收集和设置不会写回原存档。" : "确认后创建独立副本。原存档和断点保留，可随时切回。"}</div>
          </>}
      </div>
    </PanelSectionRow>
    {guide.switchError && <PanelSectionRow><div style={{...text,color:"#ffbf79"}}>{guide.switchError}</div></PanelSectionRow>}
    {existing && <PanelSectionRow><DialogButton style={primary} disabled={disabled}
      onClick={()=>void change()}>继续换线副本</DialogButton></PanelSectionRow>}
    {plan && next && <>
      {(!copy || next.id!==current.id || added) && <PanelSectionRow><DialogButton style={primary} disabled={disabled}
        onClick={()=>follow("continue")}>
        {copy ? "继续"+title : earlier.length ? "继续跟跑，稍后补收" : "创建副本并继续跟跑"}
      </DialogButton></PanelSectionRow>}
      {earlier.length>0 && earlier[0].id!==next.id && (!copy || earlier[0].id!==current.id) &&
        <PanelSectionRow><DialogButton style={button} disabled={disabled}
          onClick={()=>follow("fill")}>
          先补收，再继续跟跑
        </DialogButton></PanelSectionRow>}
      {!added && plan.addedOpen>0 && <PanelSectionRow><DialogButton style={button} disabled={disabled}
        onClick={()=>follow("added")}>
        只跑新增 · 余 {plan.addedOpen} 点
      </DialogButton></PanelSectionRow>}
    </>}
    {copy && <PanelSectionRow><DialogButton style={button} disabled={disabled}
      onClick={()=>void change()}>保留副本，切回原存档</DialogButton></PanelSectionRow>}
    <PanelSectionRow><DialogButton style={button} onClick={cancel}>{copy ? "返回路线" : "取消，保留当前路线"}</DialogButton></PanelSectionRow>
  </>;
}
