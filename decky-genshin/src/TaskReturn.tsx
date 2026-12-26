import { useState, type ReactNode } from "react";
import { DialogButton, Focusable, PanelSection, PanelSectionRow, Navigation } from "@decky/ui";
import type { Guide } from "./guide";
import { AtlasMap } from "./AtlasMap";
import { partTrips } from "./sumeruTrips";
import { MondMemo } from "./MondPanel";
import { iceSite } from "./mondProgress";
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
  const story=path.view.points[0].north?.story;
  const saved=guide.taskDestination;
  const mark=saved?.route.id===guide.route.id && saved.index===guide.progress.index ? saved.mark : guide.checkpoint.last;
  const seed=path.trip==="seed", entrance=path.trip==="entrance", city=path.trip==="riddle";
  const book=path.trip==="book", island=path.view.mapId===7;
  const errand=path.errand;
  const recheck=path.trip==="recheck";
  const ability=path.trip==="ability";
  const quartz=path.trip==="quartz", oculus=path.trip==="oculus";
  const camp=path.camp;
  const temporary=!!(camp || quartz || seed || city || book || errand || recheck || ability || oculus);
  const part=last && errand && partTrips.find(p=>p.key===errand.key);
  const done=guide.settings.sumeruDone;
  const bookmark=!temporary && mark?.x!==undefined && mark.y!==undefined ? {x:mark.x,y:mark.y} : undefined;
  const resume=()=>{
    if (guide.settings.autoReturn && !guide.saveError && !guide.error && (guide.tracking || guide.starting))
      Navigation.CloseSideMenus?.();
  };
  const viaSource=quartz && path.view.points[0].id!==guide.mondStop?.id;
  const site=quartz && last && iceSite(path.view.points[0].id);
  const next=story ? "回到剧情核对" : (camp || viaSource) && last ? "查看回原点的路" : oculus || quartz ? (last ? "回到跟跑，手动确认" : "看下一步") : ability ? (last ? "已返回，继续跟跑" : index===1 ? "已借力，带我回去" : "我已在目标附近") : (book || errand || recheck) && last ? "查看回原点的路" : city && last ? "回到原断点" : city && index===4 ? "已取第三张" : last && seed ? "查看回须弥的路" : last ? step.mode==="teleport" && !guide.needsStones ? "已传送，继续跟跑" : "已到，继续跟跑" :
    index===0 && path.passage ? "已过密道" : step.mode==="teleport" ? "已传送" : step.mode==="portal" ? guide.natlanStop || guide.northStop || step.requireCrossing ? "已通过，下一步" : step.portalCue==="穿过池底漩涡" ? "已穿过漩涡" : "已过传送门" : "已到，下一步";
  return <Focusable flow-children="column" onCancelActionDescription="退出返程" onCancelButton={event=>{
    event.preventDefault();event.stopPropagation();guide.finishReturn();
  }}>
    <PanelSection title={camp ? "山中之物 · 北营地" : quartz ? "山中之物 · 找深赤之石" : oculus ? "火神瞳 · 从起点走" : ability ? "附近借力" : recheck ? "回查已确认的点" : errand ? "须弥指路 · "+errand.label : book ? "临时指路 · 找书" : city ? "临时指路 · 告示板" : seed ? "临时指路 · 地下矿区" : entrance ? island ? "第一次登岛" : guide.mondStop || guide.fontaineStop || guide.natlanStop ? "首次前往锚点" : "从地表进地下" : "返回跟跑位置"}>
      {warnings}
      <PanelSectionRow>
        <div style={text}>
          <div style={{fontSize:16,lineHeight:"22px",color:"#a0f2d8",fontWeight:600}}>{path.title}</div>
          {guide.natlanStop && <div style={{color:"#ffdb95"}}>{path.view.mapId===36 ? "远古圣山" : "提瓦特 · 纳塔"}地图 · {path.view.points[0].area}</div>}
          {path.note && <div style={{color:"#ffdc94",marginTop:3}}>{path.note}</div>}
          <div style={{color:"#ffe392",fontSize:15,marginTop:6}}>{index+1}. {step.name}</div>
          <div style={{color:"#fff",margin:"3px 0 6px"}}>{step.tip}</div>
          {errand?.alternative && index===0 && <DialogButton style={{...button,width:"100%",marginBottom:6,whiteSpace:"normal"}}
            onClick={()=>guide.showSumeruTrip(errand.key,true)}>地下锚点没开，从地表走</DialogButton>}
          {guide.surfaceEntrance && <DialogButton style={{...button,width:"100%",marginBottom:6,whiteSpace:"normal"}}
            onClick={()=>guide.showSurfaceEntrance()}>{path.view.mapId===36 || guide.mondStop || guide.northStop ? "未解锁，改从"+guide.surfaceEntrance[0].name+"出发" : island ? "岛上锚点没开，先找冥鱼" : guide.fontaineStop || guide.natlanStop ? "锚点没开，先找入口" : "地下锚点没开，从地表走"}</DialogButton>}
          {index>0 && <div style={{marginBottom:5}}>{returnDirection(steps[index-1],step)} · 从上一步算起</div>}
          {!story && guide.recognized && !guide.tracking &&
            <DialogButton style={{...main,width:"100%",marginBottom:6}} preferredFocus disabled={guide.starting}
              onClick={()=>{guide.begin();resume();}}>{guide.starting ? "正在开启…" : temporary ? "开启临时导航" : "开启返程导航"}</DialogButton>}
          {!story && guide.tracking && <div style={{marginBottom:4,color:"#94eee1"}}>{guide.located ? "已定位 · 收起侧栏看返程浮窗" : guide.trackingStatus || "正在定位…"} </div>}
          {!story && <AtlasMap route={path.view} index={0} collected={path.progress.collected} visited={path.progress.visited}
            online={guide.settings.online} returning={path} stage={index} bookmark={bookmark}
            fix={guide.position} heading={guide.heading} onSelect={()=>{}}/>}
        </div>
      </PanelSectionRow>
      {last && camp && <MondMemo guide={guide} id={camp}/>}
      {site && <MondMemo key={site.key} guide={guide} id={site.key}/>}
      {recheck && last && guide.quartzWalk && <PanelSectionRow>
        <DialogButton style={{...button,width:"100%",whiteSpace:"normal"}}
          onClick={()=>guide.showQuartz(path.view.points[0].id)}>还没解冻，带我找深赤之石</DialogButton>
      </PanelSectionRow>}
      {part && <PanelSectionRow>
        <DialogButton style={{...button,width:"100%",whiteSpace:"normal"}}
          onClick={()=>guide.configure({sumeruDone:done.includes(part.key) ? done.filter(k=>k!==part.key) : [...done,part.key]})}>
          {done.includes(part.key) ? "已记零件 · 点此撤回" : "已拿到，记下"+part.name+"零件"}
        </DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={button} disabled={!index} onClick={()=>guide.returnStep(-1)}>上一步</DialogButton>
          <DialogButton style={{...main,flex:2}} preferredFocus={guide.tracking} onClick={()=>{guide.returnStep(1);resume();}}>{next}</DialogButton>
        </Focusable>
      </PanelSectionRow>
      <PanelSectionRow>
        <div style={text}>
          {!story && steps.map((s,i)=><div key={i} style={{borderLeft:"3px solid "+(i===index ? "#ffda77" : "#446070"),
            marginBottom:5,paddingLeft:7,color:i===index ? "#ffda77" : i>end ? "#a6bccc" : "#f3f6f9"}}>
            <div>{i+1}. {s.name}{i===end ? temporary ? " · 目的地" : " · 返回点" : ""}</div>
            <div style={{fontSize:12}}>{i>end ? "后续 · " : ""}{(quartz || oculus) && !i ? "先到这里" : ability && !i ? "从原目标附近出发" : returnDirection(steps[i-1],s)}</div>
          </div>)}
          {path.floor && <div style={{color:"#ffda88"}}>{path.floor}目标，请按入口提示核对高低层。</div>}
          <div>{story ? "请跟随剧情进入。地图标记不能确定秘境内部的位置。" : camp ? "对话后可手动记下进度。最后一步可查看回原点的路，沿途收集另行确认。" : quartz ? "最后一步可手动记下启动状态。退出保留原断点，宝箱和玉髓要另行确认。" : oculus ? "只指路。沿途的箱子、机关和神瞳仍需在各自的跟跑点确认。" : ability ? "借力后按原路返回。到达目标还需手动确认。" : recheck ? "仅指路，已确认记录和原断点保留。最后一步可查看回去的路。" : errand ? "只指路。不会代记收集、背包或手记，原断点保留。" : book ? "拿书后手动勾选。指路不登记沿途的宝箱或机关。" : city ? "只带路。回原断点后按实际进度确认。学者的后续任务要等服务器次日刷新。" : seed ? "只带路，不改两边的进度。开箱后核对背包，最后一步会切回须弥地图。" :
            entrance && island ? "先切常夜，从蛇心祭坛锚点向东到楼梯边找乌帽子，接「厄瑞玻斯的秘密」。穿过传送门后再确认登岛。" :
            entrance ? "未解锁的门先做对应任务。到达锚点后再确认，指路不登记收集。" :
            "返程手动切步，不登记收集或待核。距离按地图格估算。"}</div>
          {guide.trackingHelp && !guide.located && <div>{guide.trackingHelp}</div>}
        </div>
      </PanelSectionRow>
      <PanelSectionRow><DialogButton onClick={()=>guide.finishReturn()}>{temporary && !seed ? "退出指路，保留原断点" : seed ? "结束临时指路，切回须弥" : "退出返程，保留进度"}</DialogButton></PanelSectionRow>
    </PanelSection>
  </Focusable>;
}
