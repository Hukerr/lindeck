import { useEffect, useReducer, useState } from "react";
import { definePlugin } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, SliderField, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { calibration } from "./vision";
import { routes, segment } from "./routes";

const MAP = "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2";
const small = { fontSize: 12, lineHeight: "18px", color: "#b9c7d6" };
const half = { flex: 1, minWidth: 0, fontSize: 13, padding: "8px 4px" };
const row = { display: "flex", gap: 6 };

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [more, setMore] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [adjust, setAdjust] = useState(false);
  useEffect(() => guide.subscribe(refresh), [guide]);
  const s = guide.settings;
  const route = guide.route;
  const { collected, index } = guide.progress;
  const { target, start, direction } = segment(route, index);
  const done = collected.includes(target.id);
  const visual = guide.tracking;
  if (!guide.ready) return <PanelSection title={guide.saveError || "正在读取探索进度…"}>
    {guide.saveError && <PanelSectionRow>
      <DialogButton onClick={() => void guide.start()}>重试读取</DialogButton>
    </PanelSectionRow>}
  </PanelSection>;
  return <>
    <PanelSection title="宝箱与神瞳">
      <PanelSectionRow>
        <DropdownItem label="选择路线" layout="below" selectedOption={route.id}
          rgOptions={routes.map(r => ({
            label: r.area + " · " + r.kind + "  " + s.progress[r.id].collected.length + "/" + r.points.length,
            data: r.id,
          }))}
          onChange={({ data }) => { setConfirm(false); guide.configure({ route: data }); }}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <div style={{ width: "100%", paddingBottom: 6 }}>
          {guide.preview && <img style={{ width: "100%", display: "block" }} src={guide.preview} alt="当前探索路段，地图上方为北" />}
          <div style={{ ...small, display: "flex", justifyContent: "space-between", marginTop: 6 }}>
            <span>{visual ? "视觉导航" : guide.mapStatus}</span>
            <span style={{ color: "#83efcd" }}>已收集 {collected.length}/{route.points.length}</span>
          </div>
          <div style={{ ...small, marginTop: 4 }}>起点 · {route.start.name}</div>
          <div style={{ fontSize: 14, marginTop: 6, lineHeight: "21px" }}>
            {index+1}. {visual ? "目标" : start.name + " → " + direction} · {target.name}
          </div>
          <div style={{ ...small, color: "#e5edf6" }}>{target.tip}</div>
          {guide.saveError && <div style={{ ...small, color: "#ffbf79" }}>{guide.saveError}</div>}
        </div>
      </PanelSectionRow>
      <PanelSectionRow>
        <DialogButton style={done ? {} : { background: "#087964", color: "white" }}
          onClick={() => guide.move(done ? "undo" : "collect")}>
          {done ? "撤销该点的收集标记" : collected.length + 1 === route.points.length ? "收集并完成本线" : "已收集，前往下一点"}
        </DialogButton>
      </PanelSectionRow>
      <PanelSectionRow>
        <Focusable flow-children="row" style={row}>
          <DialogButton style={half} disabled={index === 0} onClick={() => guide.move("previous")}>上一点</DialogButton>
          <DialogButton style={half} disabled={index === route.points.length - 1} onClick={() => guide.move("next")}>下一点</DialogButton>
        </Focusable>
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="游戏内悬浮路线" checked={s.enabled}
          description={guide.showing ? "悬浮窗已显示，关掉侧栏即可继续跑图。" :
            !s.enabled ? "进入原神后显示，绿点为本段起点，数字为目标。" :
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
          description={!s.online ? "先开启「使用米游社底图」。" :
            !guide.showing ? "进入游戏并打开悬浮路线后可用。" :
            "请固定小地图北向上。开启后从 Gamescope 画面裁取左上角，仅本机识别，不保存或上传。"}
          onChange={value => { setAdjust(false); guide.setTracking(value); }} />
      </PanelSectionRow>
      {guide.trackingStatus && <PanelSectionRow>
        <div style={{...small, color: visual ? "#85efda" : "#ffd790"}}>
          {guide.trackingStatus}
          {visual && <div style={small}>绿箭头为角色朝向，金色目标为当前路点。提示为直线方位，需自行绕障。未定位时保留手动路线。</div>}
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
        <DialogButton onClick={() => setMore(!more)}>{more ? "收起设置" : "选点、位置与背键"}</DialogButton>
      </PanelSectionRow>
    </PanelSection>
    {more && <PanelSection title="指引设置">
      <PanelSectionRow>
        <DropdownItem label="跳到指定路点" layout="below" selectedOption={index}
          rgOptions={route.points.map((p, i) => ({ data: i, label: (collected.includes(p.id) ? "✓ " : "") + (i+1) + ". " + p.name }))}
          onChange={({data}) => guide.configure({ progress: {...s.progress, [route.id]: {index: data, collected}} })} />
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
        <ToggleField label="使用米游社底图" description="按需加载当前路段的地图。关闭后仍可跟随离线路线简图。"
          checked={s.online} onChange={online => guide.configure({ online })} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="背键切点（实验）" checked={s.buttons} onChange={buttons => guide.configure({buttons})}
          description={s.buttons && guide.showing && !guide.inputAvailable ? "当前 Steam 未提供背键事件，请用侧栏切点。" :
            "左背键回上点，右背键标记并前进。依赖 Steam 按键事件，建议使用未映射其他操作的背键。"} />
      </PanelSectionRow>
      <PanelSectionRow>
        <div style={small}>地图始终朝北。视觉导航只估算水平位置和方向，不读取游戏内存或操作角色。收集进度手动标记，仅保存在本机。</div>
      </PanelSectionRow>
      <PanelSectionRow>
        {confirm ? <Focusable flow-children="row" style={row}>
          <DialogButton style={half} onClick={() => setConfirm(false)}>取消</DialogButton>
          <DialogButton style={half} onClick={() => { guide.move("reset"); setConfirm(false); }}>确认清空本线</DialogButton>
        </Focusable> : <DialogButton onClick={() => setConfirm(true)}>重置本线进度</DialogButton>}
      </PanelSectionRow>
    </PanelSection>}
  </>;
}

export default definePlugin(() => {
  const guide = new Guide();
  void guide.start();
  return {
    name: "原神跑图助手",
    titleView: <div className={staticClasses.Title}>原神跑图助手</div>,
    content: <Panel guide={guide} />,
    icon: <FaMapMarkedAlt />,
    onDismount: () => guide.close(),
  };
});
