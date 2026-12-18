import { useEffect, useMemo, useReducer, useState } from "react";
import { definePlugin, useQuickAccessVisible } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, SliderField, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { calibration } from "./vision";
import { routes } from "./routes";
import { buildPlans, videoReference, categoryNames, type Category, type MapData } from "./planner";
import { legFor } from "./hud";
import { AtlasMap } from "./AtlasMap";
import atlas from "./atlas.json";

const MAP = "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2";
const small = { fontSize: 12, lineHeight: "18px", color: "#b9c7d6" };
const half = { flex: 1, minWidth: 0, fontSize: 13, padding: "8px 4px" };
const row = { display: "flex", gap: 6 };

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [more, setMore] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [adjust, setAdjust] = useState(false);
  const visible = useQuickAccessVisible();
  useEffect(() => guide.subscribe(refresh), [guide]);
  useEffect(() => {
    guide.setPanelOpen(visible);
    if (!visible) { setAdjust(false); setConfirm(false); }
    return () => guide.setPanelOpen(false);
  },[guide,visible]);
  const s = guide.settings;
  const route = guide.route;
  const { collected, visited, index, from, reviewing, countdown } = guide.progress;
  const { target, start, direction, teleport, crossing } = legFor(route, index, from);
  const plan = guide.plan;
  const region = guide.regional;
  const pin = region?.points[index];
  const video = pin && plan ? videoReference(plan.nation,pin) : null;
  const needsPortal = crossing && (!guide.position || Math.hypot(guide.position.x-target.x,guide.position.y-target.y)>240);
  const done = collected.includes(target.id);
  const pending = visited.includes(target.id);
  const visual = guide.tracking;
  const recentIndex = guide.recentIndex;
  const select = (id: string) => {
    setConfirm(false);
    setAdjust(false);
    guide.configure({route:id});
  };
  const tour = useMemo(() => {
    if (!region || plan?.kind!=="mixed") return null;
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
  },[plan,region,collected,visited]);
  const options = useMemo(() => {
    if (!plan) return [];
    const skipped = new Set([...s.ledger.confirmed,...s.ledger.visited]);
    return [
      { data:plan.id, label:"全境连跑 · " + plan.all.points.length + " 点" },
      ...guide.walks.map(r => ({data:r.id,label:"精选 · "+r.area})),
      ...plan.sections.map((r,i) => {
        const left=r.points.filter(p=>!skipped.has(p.id)).length;
        return {data:r.id,label:(left ? i+1 : "✓") + "  " + r.area + " · " + (left ? "余 "+left : "已到齐")};
      }),
    ];
  },[guide,plan,s.ledger]);
  const jump = useMemo(() => {
    const candidates = region && region.id === plan?.id
      ? region.points[index].sectionId : null;
    const confirmed = new Set(collected), checked = new Set(visited);
    return route.points.flatMap((p,i) => !candidates || region?.points[i].sectionId === candidates
      ? [{ data:i, label:(confirmed.has(p.id) ? "✓ " : checked.has(p.id) ? "◇ " : "")+(i+1)+". "+p.name }] : []);
  },[region,index,plan,route,collected,visited]);
  if (!guide.ready) return <PanelSection title={guide.saveError || "正在读取探索进度…"}>
    {guide.saveError && <PanelSectionRow>
      <DialogButton onClick={() => void guide.start()}>重试读取</DialogButton>
    </PanelSectionRow>}
  </PanelSection>;
  return <>
    <PanelSection title="探索地图">
      {plan && <>
      <PanelSectionRow>
        <DropdownItem label="国家与地区" selectedOption={plan.nation}
          rgOptions={[...new Set(guide.plans.map(p => p.nation))].map(n => ({data:n,label:n}))}
          onChange={({data}) => {
            const plans = guide.plans.filter(p => p.nation === data);
            select((plans.find(p => p.kind === plan.kind) ?? plans[0]).id);
          }} />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="收集地图" layout="below" selectedOption={plan.id}
          rgOptions={guide.plans.filter(p => p.nation === plan.nation)
            .sort((a,b)=>Number(b.kind==="mixed")-Number(a.kind==="mixed")).map(p => ({
            label:p.label+" · "+p.all.points.length, data:p.id
          }))}
          onChange={({data}) => select(data)}
        />
      </PanelSectionRow>
      {tour && pin && <PanelSectionRow>
        <div style={{width:"100%",...small}}>
          <div style={{color:"#91ecdb"}}>{tour.totals}</div>
          <div>同一段里顺路收集，已记录的点会跳过。数字为地图标记数。</div>
          {pin.chapter?.note && <div style={{color:"#ffe09e"}}>{pin.chapter.note}</div>}
        </div>
      </PanelSectionRow>}
      <PanelSectionRow>
        <DropdownItem label="范围" layout="below" selectedOption={route.id}
          rgOptions={options} onChange={({data}) => select(data)} />
      </PanelSectionRow>
      {tour && pin && region===plan.all && tour.stages.size>1 && <PanelSectionRow>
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
      {guide.recognized && !visual && <PanelSectionRow>
        <div style={{width:"100%"}}>
          <div style={{...small,marginBottom:6}}>本次实时导航 · {s.online ? "米游社底图" : "仅用本地底图"}</div>
          <Focusable flow-children="row" style={row}>
            <DialogButton style={{...half,background:"#087964",color:"#fff"}}
              onClick={() => guide.begin()}>按路线出发</DialogButton>
            <DialogButton style={{...half,background:"#11627a",color:"#fff"}} disabled={reviewing || guide.finished}
              onClick={() => guide.begin(true)}>就近连跑</DialogButton>
          </Focusable>
          <div style={{...small,marginTop:5}}>固定小地图北向上，只在本机识别。{tour ? "按路线出发依次走各段，就近连跑优先找身边的点。" : "就近连跑会在定位后选附近的目标。"}{s.auto ? "停留后自动切点。" : "当前为手动切点。"}</div>
        </div>
      </PanelSectionRow>}
      {visual && <PanelSectionRow>
        <div style={{width:"100%"}}>
          <div style={{...small,marginBottom:6,color:"#8ce9d0"}}>{guide.nearby ? "就近连跑" : "按路线出发"} · {guide.trackingStatus || "正在定位…"}</div>
          {s.auto && !guide.paused && !reviewing && <div style={{...small,marginBottom:6}}>关闭侧栏后自动切点</div>}
          <Focusable flow-children="row" style={row}>
            <DialogButton style={half} disabled={!guide.located || guide.finished} onClick={() => guide.fromHere()}>指向最近点</DialogButton>
            <DialogButton style={half} disabled={!s.auto || reviewing || guide.finished} onClick={() => guide.togglePause()}>
              {guide.paused ? "继续切点" : "暂停切点"}
            </DialogButton>
          </Focusable>
        </div>
      </PanelSectionRow>}
      {guide.trackingStatus && !visual && <PanelSectionRow>
        <div style={{...small,color:"#ffcf86"}}>{guide.trackingStatus}</div>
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
      {region && <PanelSectionRow>
        <AtlasMap route={region} index={index} collected={collected} visited={visited}
          online={s.online} fix={guide.position} heading={guide.heading} onSelect={i => guide.move(i)} />
      </PanelSectionRow>}
      <PanelSectionRow>
        <div style={{ width: "100%", paddingBottom: 6 }}>
          {guide.preview && <img style={{ width: "100%", display: "block" }} src={guide.preview} alt="当前探索路段，地图上方为北" />}
          <div style={{ ...small, display: "flex", justifyContent: "space-between", marginTop: 6 }}>
            <span>{visual ? (guide.paused ? "切点暂停" : "实时导航") : guide.mapStatus}</span>
            <span style={{ color: "#83efcd" }}>已收 {collected.length} · 待核 {visited.length}</span>
          </div>
          <div style={{ ...small, marginTop: 4, color:"#8bdfea" }}>
            {needsPortal ? "誓言岬风场 → 空中传送门 → 马斯克礁" :
              guide.located ? "附近地标 · " + (region?.points[index].anchor.name ?? route.start.name)
              : teleport ? "建议传送 · " + start.name : "从" + start.name + "往" + direction}
          </div>
          {teleport && start.tip && !guide.located && <div style={small}>{start.tip}</div>}
          <div style={{ fontSize: 14, marginTop: 6, lineHeight: "21px" }}>
            标记 {index+1} · {target.name}
          </div>
          <div style={{ ...small, color: "#e5edf6" }}>{target.tip}</div>
          <div style={{ ...small, color:"#ffdf9c" }}>{countdown ? "到达附近 · "+countdown+" 秒后切点" :
            guide.finished && !visited.length ? "本线已全部确认。" :
            guide.finished && visited.length ? "路线已走完，可复核尚未确认的点。" :
            reviewing ? "只复核到过的点，确认后回到原进度。" :
            guide.paused ? "自动切换已暂停，仍会显示位置和方向。" :
            "到过的点只记为待核，已收集的点会自动跳过。"}</div>
          {guide.saveError && <div style={{ ...small, color: "#ffbf79" }}>{guide.saveError}</div>}
        </div>
      </PanelSectionRow>
      {(visited.length > 0 || reviewing) && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("review")}>{reviewing ? "返回原进度" : "只看待核的 " + visited.length + " 个点"}</DialogButton>
      </PanelSectionRow>}
      {pending && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("retry")}>移回未到，重新指引该点</DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <DialogButton style={done ? {} : { background: "#087964", color: "white" }}
          onClick={() => guide.move(done ? "undo" : "collect")}>
          {done ? "撤销该点的收集标记" : "确认第 " + (index+1) + " 点已收集"}
        </DialogButton>
      </PanelSectionRow>
      <PanelSectionRow>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={half} disabled={reviewing ? visited.length<2 : index === 0 && from < 0} onClick={() => guide.move("previous")}>上一点</DialogButton>
          <DialogButton style={half} disabled={!guide.progress.ahead?.length} onClick={() => guide.move("next")}>下一点</DialogButton>
        </Focusable>
      </PanelSectionRow>
      {!pending && !done && !reviewing && <PanelSectionRow>
        <DialogButton onClick={() => guide.move("visit")}>先跳过，留待复核</DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <ToggleField label="游戏内悬浮路线" checked={s.enabled}
          description={guide.showing ? "悬浮窗已显示，关掉侧栏即可继续跑图。" :
            !s.enabled ? "进入原神后显示，绿点为起点，金色菱形为目标。" :
            guide.recognized ? "正在准备浮窗" : "等待原神启动。快捷方式改过名可在下方绑定。"}
          onChange={enabled => guide.configure({ enabled })} />
      </PanelSectionRow>
      {guide.game.id > 0 && (!guide.recognized || guide.game.id === s.binding) && <PanelSectionRow>
        <ToggleField label="绑定当前快捷方式" description={guide.game.name || "请确认当前正在运行原神"}
          checked={s.binding === guide.game.id} onChange={bind => guide.configure({ binding: bind ? guide.game.id : 0 })} />
      </PanelSectionRow>}
      {guide.error && <PanelSectionRow>
        <div style={{...small,color:"#ffcd8a"}}>{guide.error}</div>
        <DialogButton onClick={() => guide.redraw()}>重试浮窗</DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <ToggleField label="视觉导航 · 本次游戏" checked={visual}
          disabled={!visual && !guide.canTrack}
          description={!s.online ? "仅在已有本地参考图的区域定位。" :
            !guide.showing ? "进入游戏并打开悬浮路线后可用。" :
            "请固定小地图北向上。开启后从 Gamescope 画面裁取左上角，仅本机识别，不保存或上传。"}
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
      {video && <PanelSectionRow>
        <div style={{width:"100%"}}>
          <DialogButton style={{width:"100%",fontSize:13}} onClick={()=>Navigation.NavigateToExternalWeb(video.url)}>
            影月月攻略 · {video.title}
          </DialogButton>
          <div style={small}>打开 B 站同区域原片。插件按米游社点位自行排路，编号与视频不对应。</div>
        </div>
      </PanelSectionRow>}
      <PanelSectionRow>
        <DialogButton onClick={() => Navigation.NavigateToExternalWeb(MAP)}>打开米游社大地图</DialogButton>
      </PanelSectionRow>
      <PanelSectionRow>
        <DialogButton onClick={() => setMore(!more)}>{more ? "收起设置" : "选点、位置与背键"}</DialogButton>
      </PanelSectionRow>
    </PanelSection>
    {more && <PanelSection title="指引设置">
      <PanelSectionRow>
        <DropdownItem label="跳到本段路点" layout="below" selectedOption={index}
          rgOptions={jump} onChange={({data}) => guide.move(data)} />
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
        <ToggleField label="联网加载米游社底图" description="本地最多缓存 32 MiB 公开地图。切换后需重新开启定位。关闭联网后可用已缓存的区域，缺图时显示简图。"
          checked={s.online} onChange={online => guide.configure({ online })} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="背键切点（实验）" checked={s.buttons} onChange={buttons => guide.configure({buttons})}
          description={s.buttons && guide.showing && !guide.inputAvailable ? "当前 Steam 未提供背键事件，请用侧栏切点。" :
            "短按左键返回、右键确认。自动切点后按浮窗提示撤回或补记。长按左键暂停或继续，长按右键跳过待核。使用未映射的背键。"} />
      </PanelSectionRow>
      {s.buttons && <PanelSectionRow>
        <DropdownItem label="使用哪组背键" layout="below" selectedOption={s.pair}
          rgOptions={[{data:"upper",label:"上排 L4 / R4"},{data:"lower",label:"下排 L5 / R5"}]}
          description={guide.keysVerified ? "已收到游戏中的背键事件。" : "等待首次有效按键。部分 Steam 版本在游戏中不转发事件。"}
          onChange={({data})=>guide.configure({pair:data})} />
      </PanelSectionRow>}
      <PanelSectionRow>
        <div style={small}>路线按地标和距离规划。独立地图不在范围内，解谜点未必直接出箱。单项、一条龙和分段共用进度，重置会清除此范围在其他路线的标记。</div>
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

export default definePlugin(() => {
  const plans = buildPlans(atlas as unknown as MapData);
  const notes = new Map(routes.flatMap(r => r.points).map(p => [p.id,p]));
  for (const plan of plans) for (const target of plan.all.points) {
    const note = notes.get(target.id);
    if (note) target.tip = note.name + " · " + note.tip;
  }
  const guide = new Guide(plans);
  void guide.start();
  return {
    name: "原神跑图助手",
    titleView: <div className={staticClasses.Title}>原神跑图助手</div>,
    content: <Panel guide={guide} />,
    icon: <FaMapMarkedAlt />,
    onDismount: () => guide.close(),
  };
});
