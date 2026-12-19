import { useEffect, useMemo, useReducer, useState } from "react";
import { definePlugin, useQuickAccessVisible } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, SliderField, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { calibration } from "./vision";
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
import { legFor, transferView } from "./hud";
import { AtlasMap } from "./AtlasMap";
import atlas from "./atlas.json";

const MAP = "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2";
const small = { fontSize: 13, lineHeight: "19px", color: "#c7d7e4" };
const half = { flex: 1, minWidth: 0, fontSize: 14, padding: "8px 4px" };
const primary = { ...half, background:"#087562", color:"#fff" };
const row = { display: "flex", gap: 6 };

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [more, setMore] = useState(false);
  const [choose, setChoose] = useState(false);
  const [atlasOpen, setAtlasOpen] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [adjust, setAdjust] = useState(false);
  const visible = useQuickAccessVisible();
  useEffect(() => guide.subscribe(refresh), [guide]);
  useEffect(() => {
    guide.setPanelOpen(visible);
    if (!visible) { setAdjust(false); setConfirm(false); setChoose(false); setAtlasOpen(false); setMore(false); }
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
  const {previewTransfer}=transferView(leg,guide.position);
  const manual = !s.auto || (s.careful && (stage.via ? stage.via.manual : script?.manual));
  const reward = script && nextReward(script,stage.index);
  const bookmarks = choose ? guide.bookmarks : [];
  const guides=guide.plans.filter(p=>p.kind==="guided");
  const home=guides.find(p=>p.nation===plan?.nation);
  const nations=[...new Set(guide.plans.map(p=>p.nation))];
  const headingUp=!previewTransfer && guide.located && guide.heading!=null;
  const done = collected.includes(target.id);
  const pending = visited.includes(target.id);
  const visual = guide.tracking;
  const timing = more && visible && visual ? guide.timings : undefined;
  const recentIndex = guide.recentIndex;
  const select = (id: string) => {
    setConfirm(false);
    setAdjust(false);
    setAtlasOpen(false);
    setChoose(false);
    guide.configure({route:id});
  };
  const selectNation = (nation:string) => {
    const next=guide.plans.find(p=>p.nation===nation && p.kind==="guided") ??
      guide.plans.find(p=>p.nation===nation && p.kind==="mixed");
    if (next) select(next.id);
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
    if (!plan || !choose) return [];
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
  },[guide,plan,s.ledger,choose]);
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
      <DialogButton style={primary} onClick={()=>guide.wake(true)}>从断点继续导航</DialogButton>
    </PanelSectionRow>}
    <PanelSectionRow><DialogButton onClick={()=>guide.wake()}>打开路线预览</DialogButton></PanelSectionRow>
  </PanelSection>;
  const routeSelector=plan && <>
    <PanelSectionRow>
      <DropdownItem label="国家与地区" selectedOption={plan.nation}
        rgOptions={guides.map(p=>p.nation).concat(home ? [] : [plan.nation]).map(n=>({data:n,label:n}))}
        onChange={({data})=>selectNation(data)} />
    </PanelSectionRow>
    {home && route.id!==home.id && <PanelSectionRow>
      <DialogButton onClick={()=>select(home.id)}>切回{home.nation}攻略连跑</DialogButton>
    </PanelSectionRow>}
  </>;
  const showSteps=script && pin && !reviewing && !guide.finished;
  const hasMap=!!guide.preview || (visual && visible);
  const actions=showSteps && (stage.total>0 || (!done && !pending)) && (
    <Focusable flow-children="row" style={{...row,marginTop:6,width:"100%"}}>
      {stage.total>0 && <DialogButton style={half} disabled={!stage.index}
        onClick={()=>guide.shiftAction(-1)}>上一步</DialogButton>}
      {stage.via ? <DialogButton style={{...primary,flex:2}} onClick={()=>guide.shiftAction(1)}>
        完成这一步
      </DialogButton> : !done && !pending && <DialogButton style={{...primary,flex:2}}
        onClick={()=>guide.move("collect")}>
        {/\d+[–-]\d+/.test(script.no) ? "确认整组已收" : "确认完成 · "+script.no.replace(" · 主线核对","")}
      </DialogButton>}
    </Focusable>
  );
  return <>
    <PanelSection title={plan?.kind==="guided" ? "影月月 · 攻略跟跑" : "跑图助手"}>
      <PanelSectionRow>
        <Focusable flow-children="row" style={{...row,width:"100%"}}>
          {guide.recognized && !visual && <DialogButton style={primary} onClick={()=>guide.begin()}>按路线出发</DialogButton>}
          {visual && <DialogButton style={guide.paused ? primary : half}
            disabled={(!s.auto && !script) || reviewing || guide.finished} onClick={()=>guide.togglePause()}>
            {guide.paused ? "继续切点" : "暂停切点"}
          </DialogButton>}
          <DialogButton style={{...half,color:"#ffe2c2"}} onClick={()=>{
            setChoose(false); setAdjust(false); setAtlasOpen(false); setMore(false); setConfirm(false);
            guide.turnOff();
          }}>关闭跑图助手</DialogButton>
        </Focusable>
      </PanelSectionRow>
      {!visual && routeSelector}
      <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          <div style={{...row,justifyContent:"space-between",alignItems:"center",marginBottom:6}}>
            <span style={{color:"#f3f7fd",fontSize:15,fontWeight:600}}>{script
              ? (pin?.chapter?.name ?? route.area)
              : route.id===plan?.id ? plan.label : route.area}</span>
            <span style={{flexShrink:0,color:"#9feddf",fontVariantNumeric:"tabular-nums"}}>{index+1} / {route.points.length}</span>
          </div>
          <div style={{display:"flex",height:4,background:"#425363",borderRadius:4,overflow:"hidden"}}>
            <div style={{width:(100*collected.length/route.points.length)+"%",background:"#67dec3"}}/>
            <div style={{width:(100*visited.length/route.points.length)+"%",background:"#f9ce7b"}}/>
          </div>
          <div style={{...row,justifyContent:"space-between",margin:"4px 0 6px"}}>
            <span style={{color:"#8ee8d7"}}>已收 {collected.length}</span>
            <span style={{color:visited.length ? "#ffda90" : undefined}}>待核 {visited.length}</span>
            <span>{script && (visual && plan ? plan.nation+" · " : "")}{script && (route.id===plan?.id ? "攻略连跑" : "单段")}</span>
          </div>
          {visual && visible ? <canvas width={360} height={510} ref={guide.attachPanel}
            role="img" aria-label={headingUp ? "角色朝前，地形随朝向旋转" : "当前路线，北向上"}
            style={{width:"100%",maxWidth:240,display:"block",margin:"0 auto"}} /> :
            guide.preview && <img style={{width:"100%",maxWidth:240,display:"block",margin:"0 auto"}}
              src={guide.preview} alt="当前路线，北向上" />}
          {visual && actions}
          {visual ?
            <div style={{marginTop:5,color:guide.located ? "#95eeda" : "#ffdb95"}}>
              {guide.located ? (previewTransfer ? "目的地 · 北向上" : headingUp ? "朝前导航" : "北向上")
                : guide.trackingStatus || "正在定位…"}
              {guide.paused ? " · 已暂停切点" : guide.located && !reviewing && !guide.finished &&
                (manual ? " · 等待确认" : " · 收起侧栏后自动切点")}
            </div> :
            <div style={{marginTop:5}}>{guide.recognized
              ? "小地图请固定北向上。画面仅在本机识别，断点会保存估算位置。"
              : "路线预览 · 进入原神后可开始导航"}</div>}
          {guide.mapStatus==="地形加载失败" && !guide.located &&
            <DialogButton onClick={()=>guide.retryTerrain()}>重新加载地形</DialogButton>}
        </div>
      </PanelSectionRow>
      {guide.recognized && !script && <PanelSectionRow>
        {visual ? <DialogButton disabled={!guide.located || guide.finished} onClick={()=>guide.fromHere()}>指向最近点</DialogButton>
          : <DialogButton disabled={reviewing || guide.finished} onClick={()=>guide.begin(true)}>就近连跑</DialogButton>}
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
              : stage.via ? "完成提示中的动作后，点「完成这一步」。" : "拿到目标后再确认，避免误切。"}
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
      {guide.saveError && <PanelSectionRow>
        <div style={{...small,color:"#ffbf79"}}>{guide.saveError}
          <DialogButton onClick={()=>guide.retrySave()}>重试保存当前进度</DialogButton>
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
          onClick={() => guide.move(done ? "undo" : "collect")}>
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
      {visual && routeSelector}
      {region && <PanelSectionRow>
        <DialogButton onClick={()=>setAtlasOpen(!atlasOpen)}>{atlasOpen ? "收起地图" : "查看路线全图"}</DialogButton>
      </PanelSectionRow>}
      {atlasOpen && region && <PanelSectionRow>
        <AtlasMap route={region} index={index} collected={collected} visited={visited}
          online={s.online} fix={guide.position} heading={guide.heading} stage={reviewing ? script?.via?.length : stage.index}
          bookmark={stage.last?.x!==undefined && stage.last.y!==undefined ? {x:stage.last.x,y:stage.last.y} : undefined}
          onSelect={i => guide.move(i)} />
      </PanelSectionRow>}
      <PanelSectionRow>
        <DialogButton onClick={()=>{ if(!choose) guide.expandPlans(); setChoose(!choose); }}>{choose ? "收起路线" : "更多路线与断点"}</DialogButton>
      </PanelSectionRow>
      {choose && <>
      {plan && <>
      <PanelSectionRow>
        <DropdownItem label="全部地区" selectedOption={plan.nation}
          rgOptions={nations.map(n=>({data:n,label:n}))}
          onChange={({data})=>selectNation(data)} />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="收集地图" layout="below" selectedOption={plan.id}
          rgOptions={guide.plans.filter(p => p.nation === plan.nation)
            .sort((a,b)=>Number(b.kind==="guided")-Number(a.kind==="guided") ||
              Number(b.kind==="mixed")-Number(a.kind==="mixed")).map(p => ({
            label:p.label+" · "+p.all.points.length, data:p.id
          }))}
          onChange={({data}) => select(data)}
        />
      </PanelSectionRow>
      {tour && pin && <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          <div style={{color:"#91ecdb"}}>{tour.totals}</div>
          <div>{script ? "编号和时间对应原片，进度按地图点记录。" : "同一段里顺路收集，已记录的点会跳过。数字为地图标记数。"}</div>
        </div>
      </PanelSectionRow>}
      <PanelSectionRow>
        <DropdownItem label="范围" layout="below" selectedOption={route.id}
          rgOptions={options} onChange={({data}) => select(data)} />
      </PanelSectionRow>
      {tour && pin && region?.id===plan.id && tour.stages.size>1 && <PanelSectionRow>
        <DropdownItem label="从这段接着跑" layout="below" selectedOption={pin.chapter?.name ?? pin.area}
          rgOptions={[...tour.stages].map(([name,stage])=>({
            data:name,label:name+" · "+stage.visited+"/"+stage.total,
          }))}
          onChange={({data})=>{
            const stage=tour.stages.get(data);
            if (stage) guide.move(stage.next>=0 ? stage.next : stage.first);
          }} />
      </PanelSectionRow>}
      </>}
      {bookmarks.length>0 && <PanelSectionRow>
        <DropdownItem label="从最近断点继续" layout="below" selectedOption={-1}
          rgOptions={[{data:-1,label:"选择已保存的步骤"},...bookmarks.map(({mark,label},i)=>({
            data:i,label:(i===0 ? "最近 · " : "")+label+(mark.x===undefined ? "" : " ⚑"),
          }))]}
          onChange={({data})=>{if (bookmarks[data]) {
            setConfirm(false); setAdjust(false); setChoose(false); setAtlasOpen(false);
            guide.restoreBookmark(bookmarks[data].mark);
          }}} />
      </PanelSectionRow>}
      <PanelSectionRow>
        <DropdownItem label="跳到本段路点" layout="below" selectedOption={index}
          rgOptions={jump} onChange={({data}) => guide.move(data)} />
      </PanelSectionRow>
      </>}
      {guide.game.id > 0 && (!guide.recognized || guide.game.id === s.binding) && <PanelSectionRow>
        <ToggleField label="绑定当前快捷方式" description={guide.game.name || "请确认当前正在运行原神"}
          checked={s.binding === guide.game.id} onChange={bind => guide.configure({ binding: bind ? guide.game.id : 0 })} />
      </PanelSectionRow>}
      {guide.error && <PanelSectionRow>
        <div style={{...small,color:"#ffcd8a"}}>{guide.error}</div>
        <DialogButton onClick={() => guide.redraw()}>重试浮窗</DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <DialogButton onClick={()=>{setMore(!more);setAdjust(false);setConfirm(false);}}>
          {more ? "收起设置" : "导航、校准与背键"}
        </DialogButton>
      </PanelSectionRow>
    </PanelSection>
    {more && <PanelSection title="指引设置">
      <PanelSectionRow>
        <ToggleField label="游戏内悬浮路线" checked={s.enabled}
          description={guide.showing ? "悬浮窗已显示，关掉侧栏即可继续跑图。" :
            !s.enabled ? "进入原神后显示，白圈为路线起点，金色菱形为目标。" :
            guide.recognized ? "正在准备浮窗" : "等待原神启动。快捷方式改过名可在下方绑定。"}
          onChange={enabled => guide.configure({ enabled })} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="视觉导航 · 本次游戏" checked={visual}
          disabled={!visual && !guide.canTrack}
          description={!s.online ? "仅在已有本地参考图的区域定位。" :
            !guide.showing ? "进入游戏并打开悬浮路线后可用。" :
            "固定小地图北向上。取景画面仅在本机识别，不保存或上传。攻略断点在本机记录估算位置。"}
          onChange={value => { setAdjust(false); guide.setTracking(value); }} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="到点自动切换" checked={s.auto}
          description="实时导航中稳定靠近后倒计时。已开过的箱子也能走到后跳过。仅凭小地图无法确认开箱，按已收集可手动确认。"
          onChange={auto => guide.configure({auto})} />
      </PanelSectionRow>
      {s.auto && <PanelSectionRow>
        <DropdownItem label="停留时间" selectedOption={s.dwell}
          rgOptions={[3,5,9].map(n => ({data:n,label:n+" 秒"}))}
          onChange={({data}) => guide.configure({dwell:data})} />
      </PanelSectionRow>}
      {script && s.auto && <PanelSectionRow>
        <ToggleField label="复杂目标等我确认" checked={s.careful}
          description="攻略中的高差、机关和任务步骤默认手动切换。关闭后，稳定靠近也会切到下一站，只记为待核。"
          onChange={careful=>guide.configure({careful})} />
      </PanelSectionRow>}
      {timing?.interval && <PanelSectionRow>
        <div style={{...small,width:"100%",fontVariantNumeric:"tabular-nums"}}>
          <div>定位间隔 {timing.interval.median} 毫秒 · P95 {timing.interval.p95} 毫秒</div>
          {timing.render && <div>收到画面至绘制 {timing.render.median} 毫秒 · P95 {timing.render.p95} 毫秒</div>}
          <div>收起侧栏后统计，显示中位数和第 95 百分位。静止时会降低刷新频率。</div>
        </div>
      </PanelSectionRow>}
      {visual && <PanelSectionRow>
        <DialogButton onClick={() => setAdjust(!adjust)}>{adjust ? "完成校准" : "校准小地图取景"}</DialogButton>
      </PanelSectionRow>}
      {visual && adjust && <>
        <PanelSectionRow>
          <div style={{width:"100%"}}>
            <div style={{...small,marginBottom:6}}>让小地图外圈尽量贴合圆框，中央箭头对准十字。画面变暗时可关掉侧栏再定位。</div>
            <div style={{width:160,height:160,margin:"0 auto",position:"relative"}}>
              <canvas width={160} height={160} ref={element => { guide.calibrationCanvas = element; }}
                style={{borderRadius:"50%",background:"#121e28",outline:"2px solid #f6ce70"}} />
              <div style={{position:"absolute",left:0,right:0,top:79,height:1,background:"#ffec9da8"}} />
              <div style={{position:"absolute",top:0,bottom:0,left:79,width:1,background:"#ffec9da8"}} />
            </div>
          </div>
        </PanelSectionRow>
        <PanelSectionRow>
          <DropdownItem label="画面布局" layout="below" selectedOption={s.crop.layout}
            rgOptions={[{data:"deck",label:"Steam Deck 手柄"}, {data:"letterbox",label:"16:9 上下黑边"}, {data:"pc",label:"键鼠界面"}]}
            onChange={({data}) => guide.configure({crop:calibration({layout:data})})} />
        </PanelSectionRow>
        {(["dx","dy","scale"] as const).map(k => <PanelSectionRow key={k}>
          <SliderField label={{dx:"左右偏移",dy:"上下偏移",scale:"取景大小"}[k]} value={s.crop[k]} showValue
            min={k==="scale"?80:-45} max={k==="scale"?120:45} step={1} resetValue={k==="scale"?100:0}
            onChange={value => guide.configure({crop:calibration({...s.crop,[k]:value})})} />
        </PanelSectionRow>)}
        <PanelSectionRow>
          <DialogButton onClick={() => guide.configure({crop:calibration()})}>恢复掌机默认取景</DialogButton>
        </PanelSectionRow>
      </>}
      <PanelSectionRow>
        <DialogButton onClick={() => Navigation.NavigateToExternalWeb(MAP)}>打开米游社大地图</DialogButton>
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="位置" selectedOption={visual && s.position === "left" ? "right" : s.position}
          rgOptions={[{data:"right", label:"右上方"}, {data:"center",label:"顶部居中"}, ...(visual ? [] : [{data:"left",label:"左上方"}])]}
          onChange={({data}) => guide.configure({ position: data })} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="放大浮窗" checked={s.size === "large"} onChange={big => guide.configure({size: big ? "large" : "small"})} />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="不透明度" selectedOption={s.opacity}
          rgOptions={[{data:1,label:"100%"},{data:0.82,label:"82%"},{data:0.65,label:"65%"}]}
          onChange={({data}) => guide.configure({opacity: data})} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="联网加载米游社底图" description="本地最多缓存 32 MiB 公开地图。切换后需重新开启定位。关闭联网后仅使用缓存，缺图时显示目标与文字。"
          checked={s.online} onChange={online => guide.configure({ online })} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="背键切点（实验）" checked={s.buttons} onChange={buttons => guide.configure({buttons})}
          description={s.buttons && guide.showing && !guide.inputAvailable ? "当前 Steam 未提供背键事件，请用侧栏切点。" :
            "短按左键返回，右键完成当前步骤或确认目标。自动切点后按浮窗提示撤回或补记。长按左键暂停或继续，长按右键跳过待核。使用未映射的背键。"} />
      </PanelSectionRow>
      {s.buttons && <PanelSectionRow>
        <DropdownItem label="使用哪组背键" layout="below" selectedOption={s.pair}
          rgOptions={[{data:"upper",label:"上排 L4 / R4"},{data:"lower",label:"下排 L5 / R5"}]}
          description={guide.keysVerified ? "已收到游戏中的背键事件。" : "等待首次有效按键。部分 Steam 版本在游戏中不转发事件。"}
          onChange={({data})=>guide.configure({pair:data})} />
      </PanelSectionRow>}
      <PanelSectionRow>
        <div style={small}>攻略跟跑按分集走，其他路线按地标和距离规划。独立地图不在范围内，解谜点未必直接出箱。各路线共用进度，重置会清除此范围在其他路线的标记。</div>
      </PanelSectionRow>
      <PanelSectionRow>
        {confirm ? <Focusable flow-children="row" style={row}>
          <DialogButton style={half} onClick={() => setConfirm(false)}>取消</DialogButton>
          <DialogButton style={half} onClick={() => { guide.move("reset"); setConfirm(false); }}>清除 {collected.length+visited.length} 个标记</DialogButton>
        </Focusable> : <DialogButton onClick={() => setConfirm(true)}>重置本线进度</DialogButton>}
      </PanelSectionRow>
    </PanelSection>}
  </>;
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
