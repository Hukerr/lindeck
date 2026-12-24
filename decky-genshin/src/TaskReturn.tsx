import { useState, type ReactNode } from "react";
import { DialogButton, Focusable, PanelSection, PanelSectionRow, Navigation } from "@decky/ui";
import type { Guide } from "./guide";
import { AtlasMap } from "./AtlasMap";
import { returnDirection, type ReturnPath } from "./returnPath";

const text={width:"100%",fontSize:13,lineHeight:"19px",color:"#ccdce9"};
const row={display:"flex",gap:5,width:"100%"};
const button={fontSize:14,minWidth:0,flex:1,padding:"8px 3px"};
const main={...button,color:"#fff",background:"#087562"};

export function TaskActions({guide}:{guide:Guide}) {
  const [remove,setRemove]=useState(false);
  const saved=guide.taskDestination;
  const point=guide.route.points[guide.progress.index];
  const here=saved?.route.id===guide.route.id && saved.mark.id===point.id;
  const done=guide.progress.collected.includes(point.id);
  if (saved) return <PanelSectionRow>
    <div style={text}>
      <div style={{color:"#ffadc9",marginBottom:4}}>任务返回点 · {saved.title}</div>
      {remove ? <>
        <div>移除返回点？跟跑进度会保留。</div>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={button} onClick={()=>setRemove(false)}>保留</DialogButton>
          <DialogButton style={button} onClick={()=>{setRemove(false);guide.forgetTask();}}>移除标记</DialogButton>
        </Focusable>
      </> : <>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={{...main,flex:2}} onClick={()=>guide.showReturn(true)}>带我回去</DialogButton>
          <DialogButton style={button} onClick={()=>setRemove(true)}>移除</DialogButton>
        </Focusable>
        {!here && <DialogButton style={{...button,width:"100%",marginTop:4}}
          onClick={()=>guide.showReturn()}>怎么回到当前点</DialogButton>}
      </>}
    </div>
  </PanelSectionRow>;
  return <PanelSectionRow>
    <div style={text}>
      <DialogButton style={{...button,width:"100%"}} onClick={()=>guide.showReturn()}>怎么回到当前点</DialogButton>
      {!done && <DialogButton style={{...button,width:"100%",marginTop:5}}
        onClick={()=>guide.rememberTask()}>记住这里，去做任务</DialogButton>}
    </div>
  </PanelSectionRow>;
}

export function ReturnPanel({guide,path,warnings}:{guide:Guide;path:ReturnPath;warnings:ReactNode}) {
  const {index,steps,end}=path;
  const step=steps[index], last=index===end;
  const saved=guide.taskDestination;
  const mark=saved?.route.id===guide.route.id && saved.index===guide.progress.index ? saved.mark : guide.checkpoint.last;
  const seed=path.trip==="seed", entrance=path.trip==="entrance", city=path.trip==="riddle";
  const bookmark=!seed && !city && mark?.x!==undefined && mark.y!==undefined ? {x:mark.x,y:mark.y} : undefined;
  const resume=()=>{
    if (guide.settings.autoReturn && !guide.saveError && !guide.error && (guide.tracking || guide.starting))
      Navigation.CloseSideMenus?.();
  };
  const next=city && last ? "回到原断点" : city && index===4 ? "已取第三张" : last && seed ? "查看回须弥的路" : last ? step.mode==="teleport" && !guide.needsStones ? "已传送，继续跟跑" : "已到，继续跟跑" :
    index===0 && path.passage ? "已过密道" : step.mode==="teleport" ? "已传送" : step.mode==="portal" ? "已过传送门" : "已到，下一步";
  return <Focusable flow-children="column" onCancelActionDescription="退出返程" onCancelButton={event=>{
    event.preventDefault();event.stopPropagation();guide.finishReturn();
  }}>
    <PanelSection title={city ? "临时指路 · 告示板" : seed ? "临时指路 · 地下矿区" : entrance ? "从地表进地下" : "返回跟跑位置"}>
      {warnings}
      <PanelSectionRow>
        <div style={text}>
          <div style={{fontSize:16,lineHeight:"22px",color:"#a0f2d8",fontWeight:600}}>{path.title}</div>
          {path.note && <div style={{color:"#ffdc94",marginTop:3}}>{path.note}</div>}
          <div style={{color:"#ffe392",fontSize:15,marginTop:6}}>{index+1}. {step.name}</div>
          <div style={{color:"#fff",margin:"3px 0 6px"}}>{step.tip}</div>
          {guide.surfaceEntrance && <DialogButton style={{...button,width:"100%",marginBottom:6,whiteSpace:"normal"}}
            onClick={()=>guide.showSurfaceEntrance()}>地下锚点没开，从地表走</DialogButton>}
          {index>0 && <div style={{marginBottom:5}}>{returnDirection(steps[index-1],step)} · 从上一步算起</div>}
          {guide.recognized && !guide.tracking &&
            <DialogButton style={{...main,width:"100%",marginBottom:6}} preferredFocus disabled={guide.starting}
              onClick={()=>{guide.begin();resume();}}>{guide.starting ? "正在开启…" : (seed || city) ? "开启临时导航" : "开启返程导航"}</DialogButton>}
          {guide.tracking && <div style={{marginBottom:4,color:"#94eee1"}}>{guide.located ? "已定位 · 收起侧栏看返程浮窗" : guide.trackingStatus || "正在定位…"} </div>}
          <AtlasMap route={path.view} index={0} collected={path.progress.collected} visited={path.progress.visited}
            online={guide.settings.online} returning={path} stage={index} bookmark={bookmark}
            fix={guide.position} heading={guide.heading} onSelect={()=>{}}/>
        </div>
      </PanelSectionRow>
      <PanelSectionRow>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={button} disabled={!index} onClick={()=>guide.returnStep(-1)}>上一步</DialogButton>
          <DialogButton style={{...main,flex:2}} preferredFocus={guide.tracking} onClick={()=>{guide.returnStep(1);resume();}}>{next}</DialogButton>
        </Focusable>
      </PanelSectionRow>
      <PanelSectionRow>
        <div style={text}>
          {steps.map((s,i)=><div key={i} style={{borderLeft:"3px solid "+(i===index ? "#ffda77" : "#446070"),
            marginBottom:5,paddingLeft:7,color:i===index ? "#ffda77" : i>end ? "#a6bccc" : "#f3f6f9"}}>
            <div>{i+1}. {s.name}{i===end ? (seed || city) ? " · 目的地" : " · 返回点" : ""}</div>
            <div style={{fontSize:12}}>{i>end ? "后续 · " : ""}{returnDirection(steps[i-1],s)}</div>
          </div>)}
          {path.floor && <div style={{color:"#ffda88"}}>{path.floor}目标，请按入口提示核对高低层。</div>}
          <div>{city ? "只带路。回原断点后按实际进度确认。学者的后续任务要等服务器次日刷新。" : seed ? "只带路，不改两边的进度。开箱后核对背包，最后一步会切回须弥地图。" :
            entrance ? "未解锁的门先做对应任务。到地下锚点后再确认，指路不登记收集。" :
            "返程手动切步，不登记收集或待核。距离按地图格估算。"}</div>
          {guide.trackingHelp && !guide.located && <div>{guide.trackingHelp}</div>}
        </div>
      </PanelSectionRow>
      <PanelSectionRow><DialogButton onClick={()=>guide.finishReturn()}>{city ? "退出指路，保留原断点" : seed ? "结束临时指路，切回须弥" : "退出返程，保留进度"}</DialogButton></PanelSectionRow>
    </PanelSection>
  </Focusable>;
}
