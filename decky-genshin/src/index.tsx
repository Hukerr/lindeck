import { useEffect, useMemo, useReducer, useState } from "react";
import { definePlugin, useQuickAccessVisible } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { CalibrationPanel, SettingsPanel } from "./Controls";
import { routes } from "./routes";
import { buildPlans, categoryNames, guideSources, type Category, type MapData, type Plan } from "./planner";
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
import { legFor } from "./hud";
import { AtlasMap } from "./AtlasMap";
import atlas from "./atlas.json";

const MAP = "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2";
const small = { fontSize: 13, lineHeight: "19px", color: "#c7d7e4" };
const half = { flex: 1, minWidth: 0, fontSize: 14, padding: "8px 4px" };
const primary = { ...half, background:"#087562", color:"#fff" };
const row = { display: "flex", gap: 6 };

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [page, setPage] = useState<"跟跑" | "路线" | "设置">("跟跑");
  const choose=page==="路线";
  const [other,setOther]=useState(false);
  const [atlasOpen, setAtlasOpen] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [adjust, setAdjust] = useState(false);
  const open=(next:typeof page) => {
    setAdjust(false);
    setConfirm(false);
    setOther(false);
    setAtlasOpen(false);
    setPage(next);
  };
  const visible = useQuickAccessVisible();
  useEffect(() => guide.subscribe(refresh), [guide]);
  useEffect(() => {
    guide.setPanelOpen(visible);
    if (!visible) open("跟跑");
    return () => guide.setPanelOpen(false);
  },[guide,visible]);
  const s = guide.settings;
  const route = guide.route;
  const { collected, visited, index, from, reviewing, countdown } = guide.progress;
  const stage = guide.checkpoint;
  const plan = guide.plan;
  const region = guide.regional;
  const pin = region?.points[index];
  const script = pin?.script;
  const leg=legFor(route,index,from,reviewing ? script?.via?.length : stage.index);
  const { target, start, teleport } = leg;
  const manual = !s.auto || (s.careful && (stage.via ? stage.via.manual : script?.manual));
  const reward = script && nextReward(script,stage.index);
  const bookmarks = choose ? guide.bookmarks : [];
  const guides=guide.plans.filter(p=>p.kind==="guided");
  const home=guides.find(p=>p.nation===plan?.nation);
  const nations=[...new Set(guide.plans.map(p=>p.nation))];
  const headingUp=guide.located && guide.heading!=null;
  const done = collected.includes(target.id);
  const pending = visited.includes(target.id);
  const visual = guide.tracking;
  const calibrating=adjust && visual && visible;
  useEffect(()=>{
    if (!visual && !guide.starting) setAdjust(false);
  },[visual,guide.starting]);
  const recentIndex = guide.recentIndex;
  const select = (id: string) => {
    guide.configure({route:id});
    open("跟跑");
  };
  const backToGame=()=>{
    if(s.autoReturn && !guide.saveError && !guide.error && (guide.tracking || guide.starting))
      Navigation.CloseSideMenus?.();
  };
  const startRun=(nearby=false)=>{
    if (s.off) guide.wake(true);
    else guide.begin(nearby);
    backToGame();
  };
  const tour = useMemo(() => {
    if (!choose || !region || (plan?.kind!=="mixed" && plan?.kind!=="guided")) return null;
    const counts:Record<Category,number>={chest:0,oculus:0,puzzle:0,extra:0};
    const stages=new Map<string,{first:number; next:number; total:number; visited:number}>();
    const seen=new Set([...collected,...visited]);
    region.points.forEach((point,i)=>{
      counts[point.category]++;
      const label=point.chapter?.name ?? point.area;
      const stage=stages.get(label) ?? {first:i,next:-1,total:0,visited:0};
      stage.total++;
      if (seen.has(point.id)) stage.visited++;
      else if (stage.next<0) stage.next=i;
      stages.set(label,stage);
    });
    return {
      totals:(Object.keys(counts) as Category[]).filter(k=>counts[k]).map(k=>categoryNames[k]+" "+counts[k]).join(" · "),
      stages,
    };
  },[choose,plan,region,collected,visited]);
  const options = useMemo(() => {
    if (!plan || !choose || !other) return [];
    const skipped = new Set([...s.ledger.confirmed,...s.ledger.visited]);
    return [
      { data:plan.id, label:(plan.kind==="guided" ? "攻略连跑 · " : "全境连跑 · ") + plan.all.points.length + " 点" },
      ...guide.walks.map(r => ({data:r.id,label:"精选 · "+r.area})),
      ...plan.sections.map((r,i) => {
        const left=r.points.filter(p=>!skipped.has(p.id)).length;
        const chapter=r.points[0].chapter;
        const prefix=plan.kind==="guided" && chapter?.bvid && chapter.part
          ? reference(chapter.bvid,chapter.part)+" · " : "";
        return {data:r.id,label:(left ? i+1 : "✓") + "  " + prefix + r.area + " · " + (left ? "余 "+left : "已到齐")};
      }),
    ];
  },[guide,plan,s.ledger,choose,other]);
  const jump = useMemo(() => {
    if (!choose) return [];
    const candidates = region && region.id === plan?.id
      ? region.points[index].sectionId : null;
    const confirmed = new Set(collected), checked = new Set(visited);
    return route.points.flatMap((p,i) => {
      if (candidates && region?.points[i].sectionId !== candidates) return [];
      const script=region?.points[i].script;
      const first=script && nextReward(script,0).no;
      const number=script && first!==script.no ? first+"–"+script.no.replace(/^箱 /,"") : first;
      return [{data:i,label:(confirmed.has(p.id) ? "✓ " : checked.has(p.id) ? "◇ " : "")+(number ?? i+1)+". "+p.name}];
    });
  },[region,index,plan,route,collected,visited,choose]);
  if (!guide.ready) return <PanelSection title={guide.saveError || "正在读取探索进度…"}>
    {guide.saveError && <PanelSectionRow>
      <DialogButton onClick={() => void guide.start()}>重试读取</DialogButton>
    </PanelSectionRow>}
  </PanelSection>;
  if (s.off) return <PanelSection title="跑图助手已关闭">
    <PanelSectionRow>
      <div style={{...small,width:"100%",fontSize:14,lineHeight:"22px"}}>
        <div style={{color:"#a5f6df",fontSize:16,fontWeight:600}}>{pin?.chapter?.name ?? route.area} · {reward?.no ?? target.name}</div>
        <div>已收 {collected.length} · 待核 {visited.length}</div>
        {guide.saveError ? <div style={{color:"#ffca89"}}>{guide.saveError}
          <DialogButton onClick={()=>guide.retrySave()}>重试保存</DialogButton></div>
          : <div>定位已停止，断点保留。</div>}
        {guide.error && <div style={{color:"#ffca89"}}>{guide.error}</div>}
      </div>
    </PanelSectionRow>
    {guide.recognized && <PanelSectionRow>
      <DialogButton style={primary} onClick={()=>startRun()}>从断点继续导航</DialogButton>
    </PanelSectionRow>}
    <PanelSectionRow><DialogButton onClick={()=>guide.wake()}>打开路线预览</DialogButton></PanelSectionRow>
  </PanelSection>;
  const tabs=<PanelSectionRow>
    <Focusable flow-children="row" style={{...row,width:"100%"}}>
      {(["跟跑","路线","设置"] as const).map(name=><DialogButton key={name}
        style={{...half,...(page===name && {background:"#274c58",color:"#a5ffeb",boxShadow:"inset 0 -3px #60d6b9"})}}
        onClick={()=>open(name)}>{name}</DialogButton>)}
    </Focusable>
  </PanelSectionRow>;
  const status=visual ? guide.located ? (headingUp ? "实时跟随 · 朝前" : "实时跟随 · 北向上")
    : guide.trackingStatus || "正在定位…" : guide.starting ? "定位准备中" : "路线预览";
  const title=script ? pin?.chapter?.name ?? route.area : route.id===plan?.id ? plan.label : route.area;
  const progress=<div style={{width:"100%",...small}}>
    <div style={{...row,justifyContent:"space-between",alignItems:"center",marginBottom:6}}>
      <span style={{color:"#f3f7fd",fontSize:15,fontWeight:600}}>{title}</span>
      <span style={{flexShrink:0,color:"#9feddf",fontVariantNumeric:"tabular-nums"}}>{index+1} / {route.points.length}</span>
    </div>
    <div style={{display:"flex",height:4,background:"#425363",borderRadius:4,overflow:"hidden"}}>
      <div style={{width:(100*collected.length/route.points.length)+"%",background:"#67dec3"}}/>
      <div style={{width:(100*visited.length/route.points.length)+"%",background:"#f9ce7b"}}/>
    </div>
    <div style={{...row,justifyContent:"space-between",marginTop:4}}>
      <span style={{color:"#8ee8d7"}}>已收 {collected.length}</span>
      <span style={{color:visited.length ? "#ffda90" : undefined}}>待核 {visited.length}</span>
      <span>{plan?.nation}{script && (route.id===plan?.id ? " · 攻略连跑" : " · 单段")}</span>
    </div>
  </div>;
  const warnings=<>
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
  const align=()=>{
    setAdjust(true);
    if (!visual) guide.begin();
  };
  const dismiss=()=>{
    if (confirm) setConfirm(false);
    else if (calibrating) setAdjust(false);
    else if (atlasOpen) setAtlasOpen(false);
    else if (other) setOther(false);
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
          choose ? <>
            <PanelSectionRow>
              <Focusable flow-children="row" style={{...row,width:"100%"}}>
                {guides.map(p=><DialogButton key={p.id} style={p.id===route.id ? primary : half}
                  onClick={()=>select(p.id)}>{p.nation}连跑</DialogButton>)}
              </Focusable>
            </PanelSectionRow>
            <PanelSectionRow>{progress}</PanelSectionRow>
            {bookmarks.length>0 && <PanelSectionRow>
              <DropdownItem label="最近断点" layout="below" selectedOption={-1}
                rgOptions={[{data:-1,label:"选择上次保存的步骤"},...bookmarks.map(({label},i)=>({
                  data:i,label:(i===0 ? "最近 · " : "")+label,
                }))]}
                onChange={({data})=>{if (bookmarks[data]) {
                  guide.restoreBookmark(bookmarks[data].mark);
                  open("跟跑");
                }}} />
            </PanelSectionRow>}
            {tour && pin && region?.id===plan?.id && tour.stages.size>1 && <PanelSectionRow>
              <DropdownItem label="选择分段" layout="below" selectedOption={pin.chapter?.name ?? pin.area}
                rgOptions={[...tour.stages].map(([name,value])=>({
                  data:name,label:name+" · "+value.visited+"/"+value.total,
                }))}
                onChange={({data})=>{
                  const selected=tour.stages.get(data);
                  if (selected) { guide.move(selected.next>=0 ? selected.next : selected.first); open("跟跑"); }
                }} />
            </PanelSectionRow>}
            <PanelSectionRow>
              <DropdownItem label="本段路点" layout="below" selectedOption={index}
                rgOptions={jump} onChange={({data})=>{guide.move(data);open("跟跑");}} />
            </PanelSectionRow>
            {region && <PanelSectionRow>
              <DialogButton onClick={()=>setAtlasOpen(!atlasOpen)}>{atlasOpen ? "收起地图" : "查看路线全图"}</DialogButton>
            </PanelSectionRow>}
            {atlasOpen && region && <PanelSectionRow>
              <AtlasMap route={region} index={index} collected={collected} visited={visited}
                online={s.online} fix={guide.position} heading={guide.heading} stage={reviewing ? script?.via?.length : stage.index}
                bookmark={stage.last?.x!==undefined && stage.last.y!==undefined ? {x:stage.last.x,y:stage.last.y} : undefined}
                onSelect={i=>guide.move(i)} />
            </PanelSectionRow>}
            {plan && <PanelSectionRow>
              <DialogButton onClick={()=>{ if(!other) guide.expandPlans(); setOther(!other); }}>
                {other ? "收起其他路线" : "单段跑与其他地区"}
              </DialogButton>
            </PanelSectionRow>}
            {other && plan && <>
              <PanelSectionRow>
                <DropdownItem label="地区" selectedOption={plan.nation}
                  rgOptions={nations.map(n=>({data:n,label:n}))}
                  onChange={({data})=>{
                    const next=guide.plans.find(p=>p.nation===data && p.kind==="guided") ??
                      guide.plans.find(p=>p.nation===data && p.kind==="mixed");
                    if(next){setConfirm(false);setAtlasOpen(false);guide.configure({route:next.id});}
                  }} />
              </PanelSectionRow>
              <PanelSectionRow>
                <DropdownItem label="路线类型" layout="below" selectedOption={plan.id}
                  rgOptions={guide.plans.filter(p=>p.nation===plan.nation)
                    .sort((a,b)=>Number(b.kind==="guided")-Number(a.kind==="guided") ||
                      Number(b.kind==="mixed")-Number(a.kind==="mixed")).map(p=>({
                        label:p.label+" · "+p.all.points.length, data:p.id
                      }))}
                  onChange={({data})=>{setConfirm(false);setAtlasOpen(false);guide.configure({route:data});}} />
              </PanelSectionRow>
              <PanelSectionRow>
                <DropdownItem label="选择单段或连跑" layout="below" selectedOption={route.id}
                  rgOptions={options} onChange={({data})=>select(data)} />
              </PanelSectionRow>
              <PanelSectionRow>
                <div style={small}>
                  {tour && <div style={{color:"#91ecdb"}}>{tour.totals}</div>}
                  {home ? "影月月攻略按视频顺序走，其他路线按地标和距离规划。" : "按地标和距离规划。"}
                </div>
              </PanelSectionRow>
              <PanelSectionRow>
                <DialogButton onClick={()=>Navigation.NavigateToExternalWeb(MAP)}>打开米游社大地图</DialogButton>
              </PanelSectionRow>
              <PanelSectionRow>
                {confirm ? <div style={{width:"100%",...small}}>
                  <div style={{marginBottom:6,color:"#ffda90"}}>此路线与其他路线共用收集标记，清除后会一起移除。</div>
                  <Focusable flow-children="row" style={row}>
                    <DialogButton style={half} onClick={()=>setConfirm(false)}>取消</DialogButton>
                    <DialogButton style={half} onClick={()=>{guide.move("reset");setConfirm(false);}}>确认清除</DialogButton>
                  </Focusable>
                </div> : <DialogButton onClick={()=>setConfirm(true)}>重置本线进度</DialogButton>}
              </PanelSectionRow>
            </>}
            <PanelSectionRow><DialogButton onClick={()=>open("跟跑")}>返回跟跑</DialogButton></PanelSectionRow>
          </> : <SettingsPanel guide={guide} adjust={align} />}
      </PanelSection>
    </Focusable>
  );
  const showSteps=script && pin && !reviewing && !guide.finished;
  const hasMap=!!guide.preview || (visual && visible);
  const actions=showSteps && (stage.total>0 || (!done && !pending)) && (
    <Focusable flow-children="row" style={{...row,marginTop:4,width:"100%"}}>
      {stage.total>0 && <DialogButton style={half} disabled={!stage.index}
        onClick={()=>guide.shiftAction(-1)}>退一步</DialogButton>}
      {stage.via ? <DialogButton style={{...primary,flex:2}} preferredFocus={visual} onClick={()=>{
        guide.shiftAction(1);
        backToGame();
      }}>完成这一步</DialogButton> : !done && !pending && <DialogButton style={{...primary,flex:2}} preferredFocus={visual}
        onClick={()=>{guide.move("collect"); backToGame();}}>
        {/\d+[–-]\d+/.test(script.no) ? "确认整组已收" : "确认完成 · "+script.no.replace(" · 主线核对","")}
      </DialogButton>}
    </Focusable>
  );
  return (
    <PanelSection>
      {tabs}
      <PanelSectionRow>
        <Focusable flow-children="row" style={{...row,width:"100%"}}>
          {guide.recognized && !visual && <DialogButton style={primary} preferredFocus disabled={guide.starting}
            onClick={()=>startRun()}>{guide.starting ? "正在开启…" : "开始跟跑"}</DialogButton>}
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
      <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          {progress}
          <div style={{margin:"4px 0",color:guide.located ? "#95eeda" : "#ffdb95"}}>
            {visual ? status : guide.starting ? "正在开启定位…" : guide.recognized ?
              "小地图请固定北向上。取景仅在本机识别，断点会保存估算位置。" : "路线预览 · 进入原神后可跟跑"}
            {visual && (guide.paused ? " · 已暂停切点" : guide.located && !reviewing && !guide.finished &&
              (manual ? " · 等待确认" : stage.via ? " · 到达后继续" : " · "+s.dwell+" 秒切点"))}
          </div>
          {visual && guide.trackingHelp && !guide.located && <div style={{marginBottom:6}}>
            <div style={{marginBottom:5}}>{guide.trackingHelp}</div>
            <DialogButton style={primary} onClick={align}>校准小地图</DialogButton>
          </div>}
          {visual && visible ? <canvas width={360} height={510} ref={guide.attachPanel}
            role="img" aria-label={headingUp ? "角色朝前，地形随朝向旋转" : "当前路线，北向上"}
            style={{width:"100%",maxWidth:216,display:"block",margin:"0 auto"}} /> :
            guide.preview && <img style={{width:"100%",maxWidth:216,display:"block",margin:"0 auto"}}
              src={guide.preview} alt="当前路线，北向上" />}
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
          {pin.chapter?.bvid && pin.chapter.part && <div>影月月 · {reference(pin.chapter.bvid,pin.chapter.part,reward?.t)}
            {script.joined && " · 顺路收集"}</div>}
          {pin.chapter?.note && <div style={{color:"#ffdb95"}}>{pin.chapter.note}</div>}
          {!hasMap && <div style={{color:"#fff"}}>{target.tip}</div>}
          {stage.frozen && <div style={{color:"#ffdb95"}}>偏离路线，已保留断点。返回原路后继续。</div>}
          {!visual && actions}
          {manual && !done && !pending && <div style={{color:"#ffdb95"}}>
            {stage.via?.t!=null ? `开箱后点「完成这一步」。整组随${script.no}登记，当前步骤会单独保存。`
              : stage.via ? "完成提示中的动作后，点「完成这一步」。" : "拿到目标后点「确认完成」。"}
          </div>}
        </div>
      </PanelSectionRow>}
      {recentIndex>=0 && <PanelSectionRow>
        <div style={{width:"100%"}}>
          <div style={{...small,color:"#ffde91",marginBottom:5}}>刚到过 {recentIndex+1} · {route.points[recentIndex].name}</div>
          <Focusable flow-children="row" style={row}>
            <DialogButton style={half} onClick={()=>guide.correctLast(true)}>撤回切点</DialogButton>
            <DialogButton style={half} onClick={()=>guide.correctLast(false)}>补记已收</DialogButton>
          </Focusable>
        </div>
      </PanelSectionRow>}
      {(!script || !!countdown || reviewing || guide.finished) && <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          {!script && teleport && !guide.located && <div>建议传送 · {start.name}</div>}
          {!script && pin?.chapter?.note && <div>{pin.chapter.note}</div>}
          <div style={{color:"#ffdf9c"}}>{countdown ? "到达附近 · "+countdown+" 秒后切点" :
            guide.finished ? visited.length ? "路线已走完，可复核尚未确认的点。" : "本线已全部确认。" :
            reviewing ? "只复核到过的点，确认后回到原进度。" : "自动切点只记待核，拿到后可手动确认。"}</div>
        </div>
      </PanelSectionRow>}
      {(visited.length > 0 || reviewing) && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("review")}>{reviewing ? "返回原进度" : "只看待核的 " + visited.length + " 个点"}</DialogButton>
      </PanelSectionRow>}
      {pending && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("retry")}>移回未到，重新指引该点</DialogButton>
      </PanelSectionRow>}
      {(!script || reviewing || done || pending) && <PanelSectionRow>
        <DialogButton style={done ? {} : { background: "#087964", color: "white" }}
          onClick={()=>{guide.move(done ? "undo" : "collect");if(!done && !reviewing) backToGame();}}>
          {done ? "撤销该点的收集标记" : "确认第 " + (index+1) + " 点已收集"}
        </DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={half} disabled={reviewing ? visited.length<2 : index === 0 && from < 0} onClick={() => guide.move("previous")}>上一点</DialogButton>
          <DialogButton style={half} disabled={!guide.progress.ahead?.length} onClick={() => guide.move("next")}>下一点</DialogButton>
        </Focusable>
      </PanelSectionRow>
      {!pending && !done && !reviewing && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("visit")}>先跳过，留待复核</DialogButton>
      </PanelSectionRow>}
    </PanelSection>
  );
}

// An inactive plugin needs just the saved route for its resume card.
// Both guides borrow markers across the border, but use no other nations.
function createPlans(only?: string) {
  const key=only?.split(":");
  const guided=key?.[0]==="guide";
  const data=atlas as unknown as MapData;
  const result:Plan[]=guided ? [] : buildPlans(data, only ? (nation,kind) =>
    key?.[0]==="map2" && key[1]===nation && key[2]===kind : undefined);
  const notes = new Map(routes.flatMap(r => r.points).map(p => [p.id,p]));
  for (const plan of result) for (const target of plan.all.points) {
    const note = notes.get(target.id);
    if (note) target.tip = note.name + " · " + note.tip;
  }
  const plans=guided ? guideSources(data,["蒙德","璃月"]) : result;
  if (!only || (guided && (!key[1] || key[1]==="蒙德"))) {
    const md = [...cape,...valley,...mondstadt,...islands,...starfell,...highlands,...crown,...mondExtra].sort((a,b)=>a.page-b.page);
    result.push(guidedPlan(plans,"蒙德",md as ChapterData[]));
  }
  if (!only || (guided && (!key[1] || key[1]==="璃月"))) {
    const ly = [...[...treasure,...harbor].sort((a,b)=>a.page-b.page),...liyue,...oculusChapters(oculiOrder,oculiTips as Parameters<typeof oculusChapters>[1])];
    result.push(joinLiyue(guidedPlan(plans,"璃月",ly as ChapterData[])));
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
