import { useEffect, useReducer, useState } from "react";
import { definePlugin } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, staticClasses, ToggleField } from "@decky/ui";
import { FaMapMarkedAlt } from "react-icons/fa";
import { Guide } from "./guide";
import { routes, segment } from "./routes";

const MAP = "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2";
const small = { fontSize: 12, lineHeight: "18px", color: "#b9c7d6" };
const half = { flex: 1, minWidth: 0, fontSize: 13, padding: "8px 4px" };
const row = { display: "flex", gap: 6 };

function Panel({ guide }: { guide: Guide }) {
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const [more, setMore] = useState(false);
  const [confirm, setConfirm] = useState(false);
  useEffect(() => guide.subscribe(refresh), [guide]);
  const s = guide.settings;
  const route = guide.route;
  const { collected, index } = guide.progress;
  const { target, start, direction } = segment(route, index);
  const done = collected.includes(target.id);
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
            <span>{guide.mapStatus}</span>
            <span style={{ color: "#83efcd" }}>已收集 {collected.length}/{route.points.length}</span>
          </div>
          <div style={{ ...small, marginTop: 4 }}>起点 · {route.start.name}</div>
          <div style={{ fontSize: 14, marginTop: 6, lineHeight: "21px" }}>
            {index+1}. {start.name} → {direction} · {target.name}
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
        <DropdownItem label="位置" selectedOption={s.position}
          rgOptions={[{data:"right", label:"右上方"}, {data:"center",label:"顶部居中"}, {data:"left",label:"左上方"}]}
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
        <div style={small}>地图始终朝北，只指示两点间的方向。进度由你手动标记，并保存在本机，不与账号或游戏同步。</div>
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
