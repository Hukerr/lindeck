import { useEffect, useReducer, useState } from "react";
import { definePlugin, useQuickAccessVisible } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { QuestPanel } from "./QuestPanel";
import { isReviewNote, ledgerId, reviewNotes, type ReviewNote } from "./journey";
import { CalibrationPanel, SettingsPanel } from "./Controls";
import { routes } from "./routes";
import { buildPlans, guideSources, type MapData, type Plan } from "./planner";
import { guidedPlan, joinLiyue, nextReward, oculusChapters, reference, type ChapterData } from "./courses";
import cape from "./cape.json";
import mondExtra from "./mondExtra.json";
import valley from "./valley.json";
import starfell from "./starfell.json";
import highlands from "./highlands.json";
import crown from "./crown.json";
import islands from "./islands.json";
import mondstadt from "./mondstadt.json";
import liyue from "./liyue.json";
import harbor from "./harbor.json";
import treasure from "./treasure.json";
import oculiOrder from "./oculiOrder.json";
import oculiTips from "./oculiTips.json";
import natlan from "./natlan.json";
import inazuma from "./inazuma.json";
import { addInazumaWalks } from "./inazumaWalk";
import sumeru from "./sumeru.json";
import { addSumeruWalks } from "./sumeruWalk";
import fontaine from "./fontaine.json";
import { fontainePlan } from "./fontaineWalk";
import { mondPlan } from "./mondWalk";
import { MondNotice } from "./MondPanel";
import { NorthNotice } from "./NorthPanel";
import { northPlan } from "./northWalk";
import { nodBook } from "./nodBook";
import { moonBook } from "./moonBook";
import { templeBook } from "./templeBook";
import { snowBook } from "./snowBook";
import { natlanPlan } from "./natlanWalk";
import { NatlanNotice } from "./NatlanPanel";
import nodkrai from "./nodkrai.json";
import snezhnaya from "./snezhnaya.json";
import enkanomiya from "./enkanomiya.json";
import chasm from "./chasm.json";
import { minePlan } from "./mineRoutes";
import enkanomiyaGuide from "./enkanomiyaGuide.json";
import { legFor } from "./hud";
import { RoutePicker } from "./RoutePicker";
import { puzzleHelp } from "./puzzleHelp";
import type { RoutePage } from "./routeMenu";
import { ReturnPanel, TaskActions } from "./TaskReturn";
import { liyueWalks } from "./liyueTour";
import { supportsSwitch } from "./smartRoute";
import { InazumaNotice } from "./InazumaPanel";
import { FieldDefer, FieldNext, FieldReturns } from "./FieldPanel";
import { FontaineNotice } from "./FontainePanel";
import { SumeruNotice } from "./SumeruPanel";
import { addFieldWalks, withLiyueExtras } from "./liyueField";
import { LiyueNotice } from "./LiyuePanel";
import atlas from "./atlas.json";

const noteOptions=(Object.keys(reviewNotes) as ReviewNote[]).map(data=>({data,label:reviewNotes[data]}));
const small = { fontSize: 13, lineHeight: "19px", color: "#c7d7e4" };
const half = { flex: 1, minWidth: 0, fontSize: 14, padding: "8px 4px" };
const primary = { ...half, background:"#087562", color:"#fff" };
const row = { display: "flex", gap: 6 };

function PuzzleSteps({steps}:{steps:readonly string[]}) {
  const [expanded,setExpanded]=useState(false);
  return <PanelSectionRow><div style={{width:"100%"}}>
    <DialogButton style={{...half,width:"100%"}} onClick={()=>setExpanded(v=>!v)}>
      {expanded ? "收起机关操作" : "查看机关操作"}
    </DialogButton>
    {expanded && steps.map((line,i)=><div key={i} style={{...small,marginTop:6}}>{i+1}. {line}</div>)}
  </div></PanelSectionRow>;
}

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [page, setPage] = useState<"跟跑" | "路线" | "任务" | "设置">(guide.quest ? "任务" : "跟跑");
  const [linked,setLinked]=useState(false);
  const choose=page==="路线";
  const [path,setPath]=useState<RoutePage[]>([]);
  const popPage=()=>setPath(p=>p.slice(0,-1));
  const pushPage=(next:RoutePage)=>{
    if (next.kind==="maps") guide.expandPlans();
    setPath(p=>[...p,next]);
  };
  const [adjust, setAdjust] = useState(false);
  const open=(next:typeof page,related=false) => {
    setLinked(related);
    if (next!=="任务" && guide.quest) guide.endQuest();
    setAdjust(false);
    setPath([]);
    setPage(next);
  };
  const visible = useQuickAccessVisible();
  useEffect(() => guide.subscribe(refresh), [guide]);
  useEffect(() => {
    guide.setPanelOpen(visible);
    if (!visible) open(guide.quest ? "任务" : "跟跑");
    return () => guide.setPanelOpen(false);
  },[guide,visible]);
  const s = guide.settings;
  const route = guide.route;
  const { collected, visited, index, from, reviewing, countdown } = guide.progress;
  const stage = guide.checkpoint;
  const plan = guide.plan;
  const variant=plan?.variants?.find(v=>v.id===route.id);
  const continuous=route.id===plan?.id || !!variant;
  const stats=guide.countryTotals;
  const country=guide.country;
  const total=stats?.total ?? route.points.length;
  const marked=stats ? stats.collected+stats.checked : collected.length;
  const waiting=stats?.pending ?? visited.length;
  const nextMap=guide.crossingMap;
  const canJoin=country && !stats && !s.inazumaTrip && !reviewing && (route.id===plan?.id || route.id===plan?.id+":complete");
  const needStones=guide.needsStones;
  const region = guide.regional;
  const pin = region?.points[index];
  const script = pin?.script;
  const leg=legFor(route,index,from,stage.index);
  const { target, start, teleport } = leg;
  const floorManual = !stage.via && (route.mapId===9 || !!pin?.layer);
  const manual = stage.rewardOnly || stage.confirmTransfer || needStones || floorManual || (!stage.via && !!script?.field) || !s.auto || (s.careful && (stage.via ? stage.via.manual : script?.manual));
  const reward = script && nextReward(script,stage.index);
  const headingUp=guide.located && guide.heading!=null;
  const done = collected.includes(target.id);
  const pending = visited.includes(target.id);
  const checking = script?.field==="check";
  const relatedLabel=script?.relatedId && (stats || guide.fieldStop) ?
    (stats ? plan?.collection : plan?.mapId===34 ? plan.all : plan?.variants?.find(r=>r.id===plan.id+":complete"))?.points.find(p=>p.id===script.relatedId)?.script?.no : undefined;
  const reason = pending ? s.ledger.reasons?.[ledgerId(target.id)] : undefined;
  const visual = guide.tracking;
  const calibrating=adjust && visual && visible;
  useEffect(()=>{
    if (!visual && !guide.starting) setAdjust(false);
  },[visual,guide.starting]);
  const recentIndex = guide.recentIndex;
  const recentLabel = recentIndex>=0 ? region?.points[recentIndex].script?.no ?? "第 "+(recentIndex+1)+" 点" : "";
  const backToGame=()=>{
    if(s.autoReturn && !guide.saveError && !guide.error && (guide.tracking || guide.starting))
      Navigation.CloseSideMenus?.();
  };
  const startRun=(nearby=false)=>{
    if (s.off) guide.wake(true);
    else guide.begin(nearby);
    backToGame();
  };
  if (!guide.ready) return <PanelSection title={guide.saveError || "正在读取探索进度…"}>
    {guide.saveError && <PanelSectionRow>
      <DialogButton onClick={() => void guide.start()}>重试读取</DialogButton>
    </PanelSectionRow>}
  </PanelSection>;
  if (guide.switching) return <PanelSection title="正在切换跟跑存档…" />;
  if (s.off) return <PanelSection title={guide.inCopy ? "跑图助手已关闭 · 换线副本" : "跑图助手已关闭"}>
    <PanelSectionRow>
      <div style={{...small,width:"100%",fontSize:14,lineHeight:"22px"}}>
        <div style={{color:"#a5f6df",fontSize:16,fontWeight:600}}>{pin?.chapter?.name ?? route.area} · {reward?.no ?? target.name}</div>
        <div>{guide.confirmedLabel} · 待核 {visited.length}</div>
        {guide.saveError ? <div style={{color:"#ffca89"}}>{guide.saveError}
          <DialogButton onClick={()=>guide.retrySave()}>重试保存</DialogButton></div>
          : <div>定位已停止，断点保留。</div>}
        {guide.error && <div style={{color:"#ffca89"}}>{guide.error}</div>}
      </div>
    </PanelSectionRow>
    {guide.recognized && <PanelSectionRow>
      <DialogButton style={primary} onClick={()=>startRun()}>从断点继续导航</DialogButton>
    </PanelSectionRow>}
    <PanelSectionRow>
      <DialogButton onClick={()=>{guide.wake();guide.showReturn(!!guide.taskDestination);}}>
        {s.taskReturn ? "带我回去" : "怎么回到当前点"}
      </DialogButton>
    </PanelSectionRow>
    <PanelSectionRow><DialogButton onClick={()=>guide.wake()}>打开路线预览</DialogButton></PanelSectionRow>
    <PanelSectionRow><DialogButton onClick={()=>{guide.wake();open("任务");}}>打开任务指引</DialogButton></PanelSectionRow>
  </PanelSection>;
  const tabs=<PanelSectionRow>
    <Focusable flow-children="row" style={{...row,width:"100%"}}>
      {(["跟跑","路线","任务","设置"] as const).map(name=><DialogButton key={name}
        style={{...half,...(page===name && {background:"#274c58",color:"#a5ffeb",boxShadow:"inset 0 -3px #60d6b9"})}}
        onClick={()=>open(name)}>{name==="路线" ? "地区" : name}</DialogButton>)}
    </Focusable>
  </PanelSectionRow>;
  const showRevisits=()=>{open("路线");pushPage({kind:"revisits"});};
  const status=visual ? guide.located ? (headingUp ? "实时跟随 · 朝前" : "实时跟随 · 北向上")
    : guide.trackingStatus || "正在定位…" : guide.starting ? "定位准备中" : "路线预览";
  const title=script ? pin?.chapter?.name ?? route.area : route.id===plan?.id ? plan.label : route.area;
  const progress=<div style={{width:"100%",...small}}>
    {guide.inCopy && <div style={{color:"#9feddf",marginBottom:4}}>换线副本 · 原存档保留</div>}
    <div style={{...row,justifyContent:"space-between",alignItems:"center",marginBottom:6}}>
      <span style={{color:"#f3f7fd",fontSize:15,fontWeight:600}}>{title}</span>
      <span style={{flexShrink:0,color:"#9feddf",fontVariantNumeric:"tabular-nums"}}>{stats ? marked : index+1} / {total}</span>
    </div>
    <div style={{display:"flex",height:4,background:"#425363",borderRadius:4,overflow:"hidden"}}>
      <div style={{width:(100*marked/total)+"%",background:"#67dec3"}}/>
      <div style={{width:(100*waiting/total)+"%",background:"#f9ce7b"}}/>
    </div>
    <div style={{...row,justifyContent:"space-between",marginTop:4,flexWrap:"wrap",rowGap:0}}>
      <span style={{color:"#8ee8d7"}}>{guide.confirmedLabel}</span>
      <span style={{color:waiting ? "#ffda90" : undefined}}>待核 {waiting}</span>
      <span>{stats ? country?.title+" · 全收集" : variant?.area ?? (route.mapId===34 || route.mapId===36 || route.mapId===40 || route.mapId===37 ? route.area : (plan?.nation ?? "")+(script ? (continuous ? plan && supportsSwitch(plan.id) ? " · 旧版连跑" : " · 攻略连跑" : " · 单段") : ""))}</span>
    </div>
  </div>;
  const warnings=<>
    {guide.switchError && <PanelSectionRow><div style={{...small,color:"#ffbf79"}}>{guide.switchError}</div></PanelSectionRow>}
    {guide.error && <PanelSectionRow>
      <div style={{...small,color:"#ffcd8a"}}>{guide.error}</div>
      <DialogButton onClick={()=>guide.redraw()}>重试浮窗</DialogButton>
    </PanelSectionRow>}
    {guide.saveError && <PanelSectionRow>
      <div style={{...small,color:"#ffbf79"}}>{guide.saveError}
        <DialogButton onClick={()=>guide.retrySave()}>重试保存当前进度</DialogButton>
      </div>
    </PanelSectionRow>}
  </>;
  if (guide.returning) return <ReturnPanel guide={guide} path={guide.returning} warnings={warnings}/>;
  if (page==="任务") return <PanelSection>
    {tabs}
    <PanelSectionRow>
      <QuestPanel guide={guide} linked={linked} resume={()=>open("跟跑")} back={()=>guide.quest ? Navigation.CloseSideMenus?.() : open("跟跑")}/>
    </PanelSectionRow>
  </PanelSection>;
  const align=()=>{
    setAdjust(true);
    if (!visual) guide.begin();
  };
  const dismiss=()=>{
    if (calibrating) setAdjust(false);
    else if (path.length) popPage();
    else open("跟跑");
  };
  if (page!=="跟跑" || calibrating) return (
    <Focusable flow-children="column" onCancelActionDescription="返回" onCancelButton={event=>{
      event.preventDefault();
      event.stopPropagation();
      dismiss();
    }}>
      <PanelSection>
        {tabs}
        {warnings}
        {calibrating ? <CalibrationPanel guide={guide} done={()=>setAdjust(false)} /> :
          choose ? <RoutePicker guide={guide} path={path} push={pushPage} back={popPage} done={()=>open("跟跑")}/> :
          <SettingsPanel guide={guide} adjust={align} />}
      </PanelSection>
    </Focusable>
  );
  const correction=recentIndex>=0 && <PanelSectionRow>
    <div style={{width:"100%"}}>
      <div style={{...small,color:"#ffde91",marginBottom:5}}>刚到过 {recentLabel} · {route.points[recentIndex].name}</div>
      <Focusable flow-children="row" style={row}>
        <DialogButton style={half} onClick={()=>guide.correctLast(true)}>撤回切点</DialogButton>
        <DialogButton style={half} onClick={()=>guide.correctLast(false)}>补记已收</DialogButton>
      </Focusable>
    </div>
  </PanelSectionRow>;
  const related=guide.questStop?.terms;
  const lookup=related?.length ? <PanelSectionRow><DialogButton style={{...small,width:"100%",whiteSpace:"normal",height:"auto",padding:"8px 5px"}}
    onClick={()=>open("任务",true)}>查相关任务 · {related[0]}{related.length>1 ? " 等" : ""}</DialogButton></PanelSectionRow> : null;
  if (nextMap) return <PanelSection>
    {tabs}
    {warnings}
    <PanelSectionRow><div style={{...small,width:"100%"}}>
      <div style={{fontSize:17,fontWeight:600,color:"#92f4df",marginBottom:6}}>下一站 · {nextMap.label}</div>
      <div style={{fontSize:15,color:"#fff",lineHeight:"22px"}}>{nextMap.hint}</div>
      <div style={{marginTop:7}}>{country?.title} · 余 {stats?.open} 处{waiting ? " · 待核 "+waiting : ""}</div>
    </div></PanelSectionRow>
    {correction}
    <PanelSectionRow><DialogButton preferredFocus style={primary} onClick={()=>{guide.continueMap(nextMap.to);backToGame();}}>
      {recentIndex>=0 ? "已切图，上一站留待核对" : "已切图，继续跑图"}
    </DialogButton></PanelSectionRow>
    {lookup}
    {nextMap.optional && <PanelSectionRow><DialogButton onClick={()=>guide.postponePassage()}>{nextMap.target ? "稍后进密道，先跑矿区" : "留在地表，先补藏物"}</DialogButton></PanelSectionRow>}
    <PanelSectionRow><DialogButton onClick={()=>open("路线")}>暂不切图，保留断点</DialogButton></PanelSectionRow>
    <PanelSectionRow><DialogButton onClick={()=>guide.turnOff()}>关闭跑图助手</DialogButton></PanelSectionRow>
  </PanelSection>;
  const showSteps=script && pin && !stage.rewardOnly && !guide.finished && !needStones;
  const puzzle=pin && !stage.via && (showSteps || (pending && script)) ? puzzleHelp(pin) : undefined;
  const hasMap=!!guide.preview || (visual && visible);
  const departure=showSteps ? guide.departureReminder : undefined;
  // A save warning or a completed detour temporarily takes the map card.
  // Keep the prerequisite below it until the card can show it again.
  const mapReminder=hasMap && teleport && !guide.saveError && !guide.detourReminder ? departure : undefined;
  const mapLabel=(headingUp ? "角色朝前，地形随朝向旋转" : "当前路线，北向上")+(mapReminder ? "。"+mapReminder : "");
  const locked=showSteps ? guide.lockedGroup : undefined;
  // The live race clock and daily hand-in each have their own panel.
  // Do not leave a second, stale countdown above the ticking one.
  const visitPanel=guide.natlanStop && (pin?.id===82665 || pin?.id===72845);
  const actions=showSteps && (stage.total>0 || (!done && !pending)) && (
    <Focusable flow-children="row" style={{...row,marginTop:4,width:"100%"}}>
      {stage.total>0 && <DialogButton style={half} disabled={!stage.index}
        onClick={()=>guide.shiftAction(-1)}>退一步</DialogButton>}
      {stage.via ? <DialogButton style={{...primary,flex:2}} preferredFocus={visual} onClick={()=>{
        guide.shiftAction(1);
        backToGame();
      }}>完成这一步</DialogButton> : !done && !pending && <DialogButton style={{...primary,flex:2}} preferredFocus={visual}
        onClick={()=>{guide.confirmComplete(); backToGame();}}>
        {recentIndex>=0 ? "确认刚到过 · "+recentLabel : checking ? "确认已核对该标记" : /\d+[–-]\d+/.test(script.no) ? "确认整组已收" : "确认完成 · "+script.no.replace(" · 主线核对","")}
      </DialogButton>}
    </Focusable>
  );
  return (
    <PanelSection>
      {tabs}
      {canJoin && country && <PanelSectionRow>
        <DialogButton preferredFocus={!visual} style={{...primary,whiteSpace:"normal",height:"auto"}} onClick={async()=>{
          if (!await guide.selectCountry(country.id) || !guide.recognized) return;
          if (!guide.tracking) startRun();
          else backToGame();
        }}>
          <div>接着全收集 · {country.title}</div>
          <div style={{fontSize:12}}>{guide.protectLegacy ? "保留原档，从副本接着跑" : guide.hasCopy && !guide.inCopy ? "沿用当前原档进度" : "已确认的不再跑，待核保留"}</div>
        </DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <Focusable flow-children="row" style={{...row,width:"100%"}}>
          {guide.recognized && !visual && <DialogButton style={canJoin ? half : primary} preferredFocus={!canJoin} disabled={guide.starting}
            onClick={()=>startRun()}>{guide.starting ? "正在开启…" : stats ? marked+waiting ? "继续跑图" : "开始跑图" : canJoin ? "沿原路线跑" : "开始跟跑"}</DialogButton>}
          {visual && !s.auto && <DialogButton style={half} onClick={()=>Navigation.CloseSideMenus?.()}>回到游戏</DialogButton>}
          {visual && s.auto && <DialogButton style={guide.paused ? primary : half}
            disabled={reviewing || guide.finished} onClick={()=>guide.togglePause()}>
            {guide.paused ? "继续切点" : "暂停切点"}
          </DialogButton>}
          <DialogButton style={{...half,color:"#ffe2c2"}} onClick={()=>{open("跟跑");guide.turnOff();}}>关闭跑图助手</DialogButton>
        </Focusable>
      </PanelSectionRow>
      {guide.game.id>0 && !guide.recognized && <PanelSectionRow>
        <ToggleField label="绑定为原神" description={"仅当「"+(guide.game.name || "当前游戏")+"」是原神时开启。"}
          checked={false} onChange={bind=>{if(bind) guide.configure({binding:guide.game.id});}} />
      </PanelSectionRow>}
      {warnings}
      {s.taskReturn && <TaskActions guide={guide}/>}
      <LiyueNotice guide={guide}/>
      {!done && lookup}
      <FieldNext guide={guide}/>
      {stats && !reviewing && waiting>0 && <PanelSectionRow><DialogButton onClick={showRevisits}>待回访{waiting ? " · 本地区待核 "+waiting+" 处" : ""}</DialogButton></PanelSectionRow>}
      <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          {progress}
          <div style={{margin:"4px 0",color:guide.located ? "#95eeda" : "#ffdb95"}}>
            {visual ? status : guide.starting ? "正在开启定位…" : guide.recognized ?
              "小地图请固定北向上。取景仅在本机识别，断点会保存估算位置。" : "路线预览 · 进入原神后可跟跑"}
            {visual && (needStones ? " · 等待核对追叙之石" : guide.paused ? " · 已暂停切点" : guide.located && !reviewing && !guide.finished &&
              (manual ? " · 等待确认" : stage.via ? " · 到达后继续" : " · "+s.dwell+" 秒切点"))}
          </div>
          {visual && guide.trackingHelp && !guide.located && <div style={{marginBottom:6}}>
            <div style={{marginBottom:5}}>{guide.trackingHelp}</div>
            <DialogButton style={primary} onClick={align}>校准小地图</DialogButton>
          </div>}
          {visual && visible ? <canvas width={360} height={510} ref={guide.attachPanel}
            role="img" aria-label={mapLabel}
            style={{width:"100%",maxWidth:216,display:"block",margin:"0 auto"}} /> :
            guide.preview && <img style={{width:"100%",maxWidth:216,display:"block",margin:"0 auto"}}
              src={guide.preview} alt={mapLabel} />}
          {visual && actions}
          {visual && guide.located && !manual && !guide.paused && !reviewing && !guide.finished &&
            <div style={{marginTop:5}}>收起侧栏后自动切点。</div>}
          {guide.mapStatus==="地形加载失败" && !guide.located &&
            <DialogButton onClick={()=>guide.retryTerrain()}>重新加载地形</DialogButton>}
        </div>
      </PanelSectionRow>
      {guide.recognized && !script && <PanelSectionRow>
        {visual ? <DialogButton disabled={!guide.located || guide.finished} onClick={()=>guide.fromHere()}>指向最近点</DialogButton>
          : <DialogButton disabled={reviewing || guide.finished || guide.starting} onClick={()=>startRun(true)}>就近连跑</DialogButton>}
      </PanelSectionRow>}
      {guide.trackingStatus && !visual && <PanelSectionRow>
        <div style={{...small,color:"#ffcf86"}}>{guide.trackingStatus}</div>
      </PanelSectionRow>}
      {showSteps && <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          {!hasMap && <div style={{color:"#80efdc",fontSize:14}}>{reward?.no} · {target.name}</div>}
          {pin.chapter?.bvid && pin.chapter.part && <div>影月月 · {reference(pin.chapter.bvid,pin.chapter.part,reward?.t,pin.chapter.counter?.[1])}
            {script.joined && " · 顺路收集"}</div>}
          {departure && !visitPanel && !mapReminder &&
            <div style={{color:"#8ee8d7"}}>出发前 · {departure}</div>}
          {pin.chapter?.note && pin.chapter.note!==departure && !((guide.mondStop || guide.fontaineStop || guide.natlanStop) && stage.via && pin.chapter.note===target.tip) &&
            <div style={{color:"#ffdb95"}}>{pin.chapter.note}</div>}
          {(!hasMap || floorManual || script.field) && !(hasMap && guide.sumeruStop && stage.via) && <div style={{color:"#fff"}}>
            {script.field && !stage.via ? target.name+" · " : ""}{target.tip}
          </div>}
          {script.relatedId && <div style={{color:"#a2dede"}}>关联目标 {relatedLabel ?? script.relatedId} · {s.ledger.confirmed.includes(script.relatedId) ? "已确认" : s.ledger.visited.includes(script.relatedId) ? "待核" : "未记录"}，进度独立。</div>}
          {stage.frozen && <div style={{color:"#ffdb95"}}>偏离路线，已保留断点。返回原路后继续。</div>}
          {!visual && actions}
          {manual && !done && !pending && <div style={{color:"#ffdb95"}}>
            {guide.northStop?.north?.story ? "随剧情核对，离开前检查。地图位置不代表秘境内方向。" : floorManual ? route.mapId===9 ? "矿区只定位平面位置，核实上下层后手动确认。" : pin.layer===4 ? "高空目标请核对平台高度，定位只参考平面位置。" : "地下或水下目标需要你确认，定位只参考平面位置。" :
              stage.via?.requireCrossing ? "在游戏中完成「"+stage.via.name+"」后，再点「完成这一步」。" :
              stage.confirmTransfer ? "出入口在地图上很近。确认已通过后，点「完成这一步」。" :
              stage.via?.t!=null ? `开箱后点「完成这一步」。整组随${script.no}登记，当前步骤会单独保存。`
                : stage.via ? "完成提示中的动作后，点「完成这一步」。" : checking ? "核对后确认，仅标记这一项。" : "拿到目标后点「确认完成」。"}
          </div>}
        </div>
      </PanelSectionRow>}
      {locked && <PanelSectionRow><DialogButton style={{width:"100%",whiteSpace:"normal",height:"auto"}}
        onClick={()=>guide.deferLocked(locked.route,locked.at)}>{locked.name} · 暂缓这 {locked.ids.length} 处</DialogButton></PanelSectionRow>}
      {puzzle && <PuzzleSteps key={route.id+":"+target.id} steps={puzzle}/>}
      {guide.fieldStop && <FieldReturns guide={guide}/>}
      {guide.inazumaStop && <InazumaNotice guide={guide}/>}
      {guide.sumeruStop && <SumeruNotice guide={guide}/>}
      {guide.northStop && <NorthNotice key={pin?.id} guide={guide}/>}
      {guide.mondStop && <MondNotice key={pin?.id} guide={guide}/>}
      {guide.natlanStop && <NatlanNotice key={pin?.id} guide={guide}/>}
      {guide.fontaineStop && <FontaineNotice key={target.id} guide={guide}/>}
      {correction}
      {(!script || !!countdown || reviewing || guide.finished) && <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          {!script && teleport && !guide.located && <div>建议传送 · {start.name}</div>}
          {!script && pin?.chapter?.note && <div>{pin.chapter.note}</div>}
          <div style={{color:"#ffdf9c"}}>{countdown ? "到达附近 · "+countdown+" 秒后切点" :
            guide.finished ? stats ? waiting ? "全境已走完，仍有 "+waiting+" 处待核。可打开待回访逐项检查。" : "本地区已收录的目标均已确认。" :
            visited.length ? "路线已走完，可复核尚未确认的点。" : "本线已全部确认。" :
            reviewing ? "只复核待核的点，确认后回到原进度。" : floorManual ? "定位只参考平面位置，核实上下层后手动确认。" : "自动切点只记待核，拿到后可手动确认。"}</div>
        </div>
      </PanelSectionRow>}
      {((!stats && visited.length > 0) || reviewing) && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("review")}>{reviewing ? "返回原进度" : "只看待核的 " + visited.length + " 个点"}</DialogButton>
      </PanelSectionRow>}
      {pending && script && <PanelSectionRow>
        <div style={{...small,width:"100%"}}>
          <div style={{color:"#ffdb95"}}>{reward?.no} · {pin?.name}</div>
          {pin?.chapter?.note && <div>{pin.chapter.note}</div>}
          <div style={{color:"#fff"}}>{pin?.tip}</div>
        </div>
      </PanelSectionRow>}
      {pending && (reason || reviewing) && <PanelSectionRow>
        <DropdownItem label="待核事项" layout="below" selectedOption={reason ?? ""}
          rgOptions={reason ? noteOptions : [{data:"",label:"未备注"},...noteOptions]}
          onChange={({data})=>{if(isReviewNote(data)) guide.setReviewNote(target.id,data);}} />
      </PanelSectionRow>}
      {pending && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("retry")}>移回未到，重新指引该点</DialogButton>
      </PanelSectionRow>}
      {(!script || reviewing || done || pending) && <PanelSectionRow>
        <DialogButton style={done ? {} : { background: "#087964", color: "white" }}
          onClick={()=>{
            if (done) guide.move("undo");
            else if (!reviewing) guide.confirmComplete();
            else guide.move("collect");
            if(!done && !reviewing) backToGame();
          }}>
          {done ? (checking ? "撤销该点的核对标记" : "撤销该点的收集标记") : recentIndex>=0 ? "确认刚到过 · "+recentLabel : checking ? "确认已核对该标记" : script ? "确认完成 · "+script.no : "确认第 " + (index+1) + " 点已收集"}
        </DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <Focusable flow-children="row" style={{...row,width:"100%"}}>
          <DialogButton style={half} disabled={reviewing ? visited.length<2 : index === 0 && from < 0} onClick={() => guide.move("previous")}>上一点</DialogButton>
          <DialogButton style={half} disabled={!guide.progress.ahead?.length} onClick={() => guide.move("next")}>下一点</DialogButton>
        </Focusable>
      </PanelSectionRow>
      {guide.fieldStop && <FieldDefer guide={guide}/>}
      {!pending && !done && !reviewing && !needStones && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("visit")}>先跳过，留待复核</DialogButton>
      </PanelSectionRow>}
      {!s.taskReturn && <TaskActions guide={guide}/>}
    </PanelSection>
  );
}

// An inactive plugin needs just the saved route for its resume card.
// Keep shared map-2 border markers available when rebuilding a single guide.
function createPlans(only?: string) {
  const key=only?.split(":");
  const guided=key?.[0]==="guide";
  const data=withLiyueExtras(atlas as unknown as MapData);
  const map7=enkanomiya as unknown as MapData;
  const map9=chasm as unknown as MapData;
  const result:Plan[]=guided ? [] : [
    ...buildPlans(data, only ? (nation,kind) =>
      key?.[0]==="map2" && key[1]===nation && key[2]===kind : undefined),
    ...buildPlans(map7, only ? (nation,kind) =>
      key?.[0]==="map7" && key[1]===nation && key[2]===kind : undefined),
    ...buildPlans(map9, only ? (nation,kind) =>
      key?.[0]==="map9" && key[1]===nation && key[2]===kind : undefined),
  ];
  const notes = new Map(routes.flatMap(r => r.points).map(p => [p.id,p]));
  for (const plan of result) for (const target of plan.all.points) {
    const note = notes.get(target.id);
    if (note) target.tip = note.name + " · " + note.tip;
  }
  const plans=guided ? [
    ...guideSources(data,["蒙德","璃月","稻妻","须弥","枫丹","纳塔","挪德卡莱","至冬"]),
    ...guideSources(map7,["渊下宫"]),
    ...guideSources(map9,["地下矿区"]),
  ] : result;
  // Keep the guide menu in the creator's progression order. 渊下宫 is the
  // map-7 chapter belonging after the surface 稻妻 source.
  if (!only || (guided && (!key[1] || key[1]==="蒙德"))) {
    const md = [...cape,...valley,...mondstadt,...islands,...starfell,...highlands,...crown,...mondExtra].sort((a,b)=>a.page-b.page);
    result.push(mondPlan(plans.find(p=>p.nation==="蒙德" && p.kind==="mixed")!,guidedPlan(plans,"蒙德",md as ChapterData[])));
  }
  if (!only || (guided && (!key[1] || key[1]==="璃月"))) {
    const ly = [...[...treasure,...harbor].sort((a,b)=>a.page-b.page),...liyue,...oculusChapters(oculiOrder,oculiTips as Parameters<typeof oculusChapters>[1])];
    const video=guidedPlan(plans,"璃月",ly as ChapterData[]);
    const source=plans.find(p=>p.nation==="璃月" && p.kind==="mixed")!;
    result.push(addFieldWalks(liyueWalks(video,joinLiyue(video),source.all.points),source));
  }
  if (!only || (guided && (!key[1] || key[1]==="地下矿区"))) {
    result.push(minePlan(plans.find(p=>p.mapId===9 && p.kind==="mixed")!));
  }
  if (!only || (guided && (!key[1] || key[1]==="稻妻"))) {
    result.push(addInazumaWalks(guidedPlan(plans,"稻妻",inazuma as ChapterData[]),
      plans.find(p=>p.nation==="稻妻" && p.kind==="mixed")!));
  }
  if (!only || (guided && (!key[1] || key[1]==="渊下宫"))) {
    result.push(addInazumaWalks(guidedPlan(plans,"渊下宫",enkanomiyaGuide as ChapterData[]),
      plans.find(p=>p.mapId===7 && p.kind==="mixed")!));
  }
  if (!only || (guided && (!key[1] || key[1]==="须弥"))) {
    result.push(addSumeruWalks(guidedPlan(plans,"须弥",sumeru as ChapterData[]),
      plans.find(p=>p.nation==="须弥" && p.kind==="mixed")!));
  }
  if (!only || (guided && (!key[1] || key[1]==="枫丹"))) {
    result.push(fontainePlan(plans.find(p=>p.nation==="枫丹" && p.kind==="mixed")!,
      guidedPlan(plans,"枫丹",fontaine as ChapterData[])));
  }
  if (!only || (guided && (!key[1] || key[1]==="旧日之海"))) {
    result.push(fontainePlan());
  }
  if (!only || (guided && (!key[1] || key[1]==="纳塔"))) {
    result.push(natlanPlan(plans.find(p=>p.nation==="纳塔" && p.kind==="mixed")!,
      guidedPlan(plans,"纳塔",natlan as ChapterData[])));
  }
  if (!only || (guided && (!key[1] || key[1]==="远古圣山"))) {
    result.push(natlanPlan());
  }
  if (!only || (guided && (!key[1] || key[1]==="挪德卡莱"))) {
    result.push(northPlan(nodBook,plans.find(p=>p.nation==="挪德卡莱" && p.kind==="mixed")!,
      guidedPlan(plans,"挪德卡莱",nodkrai as ChapterData[])));
  }
  if (!only || (guided && (!key[1] || key[1]==="霜月"))) {
    result.push(northPlan(moonBook));
  }
  if (!only || (guided && (!key[1] || key[1]==="空之神殿"))) {
    result.push(northPlan(templeBook));
  }
  if (!only || (guided && (!key[1] || key[1]==="至冬"))) {
    result.push(northPlan(snowBook,plans.find(p=>p.nation==="至冬" && p.kind==="mixed")!,
      guidedPlan(plans,"至冬",snezhnaya as ChapterData[])));
  }
  return result;
}

export default definePlugin(() => {
  const guide = new Guide(createPlans,()=>createPlans("guide:"));
  void guide.start();
  return {
    name: "原神跑图助手",
    titleView: <div className={staticClasses.Title}>原神跑图助手</div>,
    content: <Panel guide={guide} />,
    icon: <FaMapMarkedAlt />,
    onDismount: () => guide.close(),
  };
});
