import { useEffect, useReducer, useState, type ReactNode } from "react";
import { useQuickAccessVisible } from "@decky/api";
import { DialogButton, DropdownItem, Focusable, Navigation, PanelSection, PanelSectionRow, ToggleField } from "@decky/ui";
import type { VideoGuide } from "./guide.ts";
import { actions, clock, corners, keys, qualities, speeds, volumes, widths, type Button, type Episode } from "./model.ts";

const row = { display: "flex", gap: 6 };
const btn = { flex: 1, minWidth: 0, fontSize: 14, padding: "9px 3px" };
const primary = { ...btn, background: "#136e76", color: "#fff" };
const muted = { color: "#b9cbdc", fontSize: 13, lineHeight: "19px" };
const accent = "#73e3d6";
const tabs = ["播放", "章节", "设置"] as const;
const phases = {
  loading: "连接中", playing: "播放中", paused: "已暂停", buffering: "缓冲中", ended: "已播完",
  failed: "播放失败", unavailable: "未收到进度",
};
const allRegions = (guide: VideoGuide) => [...new Set(guide.series.map(s => s.region))];
const options = (choices: Record<string, string>) => Object.entries(choices).map(([data, label]) => ({ data, label }));
const groupSize = 12;

type Props = { guide: VideoGuide };
type Play = (episode: Episode, from?: number) => void;

function Row({ children }: { children: ReactNode }) {
  return <PanelSectionRow><Focusable style={row}>{children}</Focusable></PanelSectionRow>;
}

function Note({ children, warning }: { children: ReactNode; warning?: boolean }) {
  return <PanelSectionRow><div style={{ ...muted, color: warning ? "#ffc894" : muted.color }}>{children}</div></PanelSectionRow>;
}

function Summary({ guide, episode }: Props & { episode: Episode }) {
  const { series, part } = episode;
  const active = guide.current?.part.cid === part.cid;
  const elapsed = active ? guide.time : guide.position(episode);
  const done = guide.state.completed.includes(part.cid);
  const status = active ? (guide.hidden ? "已隐藏" : phases[guide.phase]) : done ? "已跟完" : elapsed ? "有断点" : "待播放";
  return <PanelSectionRow>
    <div style={{ borderRadius: 7, padding: "11px 12px", background: "#192f3d", width: "100%", boxSizing: "border-box" }}>
      <div style={{ ...muted, display: "flex", justifyContent: "space-between", gap: 6 }}>
        <span>{series.region} · {series.name}</span><span style={{ color: accent, flexShrink: 0 }}>{status}</span>
      </div>
      <div style={{ fontSize: 16, fontWeight: 600, margin: "6px 0 10px", lineHeight: "22px" }}>P{part.page}　{part.title}</div>
      <div style={{ height: 4, borderRadius: 2, background: "#395363", overflow: "hidden" }}>
        <div style={{ height: "100%", background: accent, width: `${100 * elapsed / part.duration}%` }} />
      </div>
      <div style={{ ...muted, display: "flex", justifyContent: "space-between", marginTop: 6, fontVariantNumeric: "tabular-nums" }}>
        <span>{clock(elapsed)} / {clock(part.duration)}</span><span>共 {series.parts.length} P</span>
      </div>
    </div>
  </PanelSectionRow>;
}

function Mark({ guide, episode }: Props & { episode: Episode }) {
  return <PanelSectionRow><ToggleField label="本 P 已跟完" checked={guide.state.completed.includes(episode.part.cid)}
    onChange={() => guide.mark(episode)} /></PanelSectionRow>;
}

function SignIn({ guide }: Props) {
  return <>
    <PanelSectionRow><div style={{ fontWeight: 600 }}>B 站扫码登录</div></PanelSectionRow>
    <Note>打开手机哔哩哔哩，用「扫一扫」扫描左侧官方页面的二维码，在手机上确认登录。</Note>
    <Note>登录后会自动返回。若没有跳转，确认扫码后按下方按钮。收起侧栏会关闭登录页。</Note>
    <Row><DialogButton style={primary} onClick={() => guide.finishLogin()}>已扫码，返回</DialogButton></Row>
    <Row>
      <DialogButton style={btn} onClick={() => guide.refreshLogin()}>刷新二维码</DialogButton>
      <DialogButton style={btn} onClick={() => guide.stop()}>取消登录</DialogButton>
    </Row>
    <Note>如果看不到二维码，可换用 Steam 网页。扫码后返回这里，重新播放确认登录状态。</Note>
    <Row><DialogButton style={btn} onClick={() => guide.openLoginPage()}>用 Steam 网页登录</DialogButton></Row>
    <Note>官方页面来自 passport.bilibili.com。请只扫描自己的设备。登录会话由 Steam 浏览器管理，插件不读取账号、密码或 Cookie。</Note>
  </>;
}

function Account({ guide }: Props) {
  const active = !!guide.current && guide.controllable;
  const signed = active && guide.access === "signed";
  const status = !active ? "B 站账号" : signed ? "B 站已登录" : guide.access === "guest" ? "B 站游客" : "登录状态未知";
  return <>
    <Row>
      <div style={{ ...muted, flex: 1, alignSelf: "center" }}>
        {status}{active && guide.height > 0 && <div style={{ color: accent }}>实际播放 {guide.height}P</div>}
      </div>
      {!signed && <DialogButton style={btn} onClick={() => guide.beginLogin()}>扫码登录</DialogButton>}
    </Row>
    {guide.offerLoginPage && <Row>
      <DialogButton style={primary} onClick={() => guide.openLoginPage()}>用 Steam 网页登录</DialogButton>
    </Row>}
    {guide.loginHint && <Note>{guide.loginHint}</Note>}
    {active && guide.access === "guest" && <Note>可先试看。登录后按视频和账号权限选择高清档位。</Note>}
    <PanelSectionRow><DropdownItem label="清晰度" selectedOption={guide.settings.quality} rgOptions={options(qualities)}
      onChange={v => guide.configure({ quality: v.data })} /></PanelSectionRow>
  </>;
}

function Playback({ guide, play, browse }: Props & { play: Play; browse: () => void }) {
  const episode = guide.current ?? guide.index.get(guide.state.last) ?? guide.selected;
  const { series, part } = episode;
  const pos = guide.position(episode);
  const s = guide.settings;
  return <>
    <Summary guide={guide} episode={episode} />
    {guide.current ? <>
      {guide.panelOnly && <Note warning>当前 Steam 无法在游戏中保持浮窗。请保持侧栏打开，收起后视频将关闭。</Note>}
      {guide.phase === "unavailable" && <Note warning>Steam 未返回播放状态。可尝试触屏操作或重新加载。自动续播和背键控制暂不可用。</Note>}
      {guide.phase === "loading" && <Note>正在打开 B 站播放器。若长时间无画面，请检查网络、播放权限或客户端解码支持。</Note>}
      {guide.controllable && !guide.hidden && <Row>
        <DialogButton style={btn} onClick={() => guide.action("back")}>−10 秒</DialogButton>
        <DialogButton style={primary} onClick={() => guide.action("toggle")}>{guide.phase === "paused" ? "继续" : "暂停"}</DialogButton>
        <DialogButton style={btn} onClick={() => guide.action("ahead")}>+10 秒</DialogButton>
      </Row>}
      <Row>
        {guide.controllable || guide.hidden ? <DialogButton style={btn} onClick={() => guide.action("hide")}>
          {guide.hidden ? "显示浮窗" : "暂停并隐藏"}</DialogButton> :
          <DialogButton style={btn} onClick={() => play(episode)}>重新加载</DialogButton>}
        <DialogButton style={btn} onClick={() => guide.stop()}>关闭视频</DialogButton>
      </Row>
    </> : <>
      {!guide.recognized && <Note>{guide.game.id ? `当前为「${guide.game.name}」。若是原神，可在设置中绑定。` : "请先启动原神。现在可以浏览章节。"}</Note>}
      <Row>
        <DialogButton style={primary} disabled={!guide.recognized} onClick={() => play(episode)}>
          {pos ? `续播 ${clock(pos)}` : "开始播放"}</DialogButton>
        <DialogButton style={btn} onClick={browse}>选择章节</DialogButton>
      </Row>
    </>}
    <Row>
      <DialogButton style={btn} disabled={part.page === 1 || !guide.recognized}
        onClick={() => play({ series, part: series.parts[part.page - 2] })}>上一 P</DialogButton>
      <DialogButton style={btn} disabled={!guide.recognized} onClick={() => play(episode, 0)}>从头播</DialogButton>
      <DialogButton style={btn} disabled={part.page === series.parts.length || !guide.recognized}
        onClick={() => play({ series, part: series.parts[part.page] })}>下一 P</DialogButton>
    </Row>
    <Account guide={guide} />
    <PanelSectionRow><DropdownItem label="倍速" selectedOption={s.speed}
      rgOptions={speeds.map(data => ({ data, label: `${data} ×` }))} onChange={v => guide.configure({ speed: v.data })} /></PanelSectionRow>
    <PanelSectionRow><DropdownItem label="视频音量" selectedOption={s.volume}
      rgOptions={volumes.map(data => ({ data, label: data === 0 ? "静音" : `${data}%` }))} onChange={v => guide.configure({ volume: v.data })} /></PanelSectionRow>
    <Mark guide={guide} episode={episode} />
    {guide.inputError && <Note warning>无法监听背键，可用侧栏操作。</Note>}
    <Note>B 站 · 你的影月月　{series.bvid}<br />使用官方在线播放器，画质与权限由 B 站决定。</Note>
  </>;
}

function Cues({ episode, play, disabled }: { episode: Episode; play: Play; disabled: boolean }) {
  const [index, setIndex] = useState(0);
  const cues = episode.part.cues;
  if (!cues.length) return <Note>这个分 P 没有点位时间，可从片头或断点播放。</Note>;
  const from = Math.max(0, cues[index][0] - 5);
  return <>
    <PanelSectionRow><DropdownItem label={`点位 · ${cues.length} 个`} layout="below" selectedOption={index}
      rgOptions={cues.map(([t, label], data) => ({ data, label: `${clock(t)}　${label}` }))}
      onChange={v => setIndex(v.data)} /></PanelSectionRow>
    <Row><DialogButton style={btn} disabled={disabled} onClick={() => play(episode, from)}>提前 5 秒播放 · {clock(from)}</DialogButton></Row>
  </>;
}

function Chapters({ guide, play }: Props & { play: Play }) {
  const episode = guide.selected;
  const { series, part } = episode;
  const group = Math.floor((part.page - 1) / groupSize);
  const videos = guide.series.filter(v => v.region === series.region);
  const start = guide.position(episode);
  const total = series.parts.length;
  const completed = series.parts.filter(p => guide.state.completed.includes(p.cid)).length;
  return <>
    <PanelSectionRow><DropdownItem label="地区" selectedOption={series.region}
      rgOptions={allRegions(guide).map(data => ({ label: data, data }))}
      onChange={v => guide.select(guide.series.find(s => s.region === v.data)!.parts[0].cid)} /></PanelSectionRow>
    {videos.length > 1 && <PanelSectionRow><DropdownItem label="攻略" layout="below" selectedOption={series.bvid}
      rgOptions={videos.map(v => ({ data: v.bvid, label: v.name }))}
      onChange={v => guide.select(videos.find(s => s.bvid === v.data)!.parts[0].cid)} /></PanelSectionRow>}
    {total > groupSize && <PanelSectionRow><DropdownItem label="分 P 范围" selectedOption={group}
      rgOptions={Array.from({ length: Math.ceil(total / groupSize) }, (_, data) => ({
        data, label: `P${data * groupSize + 1} – P${Math.min(total, (data + 1) * groupSize)}`,
      }))} onChange={v => guide.select(series.parts[v.data * groupSize].cid)} /></PanelSectionRow>}
    <PanelSectionRow><DropdownItem label={`章节 · 已跟完 ${completed} / ${total}`} layout="below" selectedOption={part.cid}
      rgOptions={series.parts.slice(group * groupSize, (group + 1) * groupSize).map(p => ({
        data: p.cid, label: `${guide.state.completed.includes(p.cid) ? "✓ " : ""}P${p.page} ${p.title.split(" 共")[0].slice(0, 16)}`,
      }))} onChange={v => guide.select(v.data)} /></PanelSectionRow>
    <Summary guide={guide} episode={episode} />
    <Row>
      <DialogButton style={primary} disabled={!guide.recognized} onClick={() => play(episode, 0)}>从头播放</DialogButton>
      {start > 0 && <DialogButton style={btn} disabled={!guide.recognized} onClick={() => play(episode)}>续播 {clock(start)}</DialogButton>}
    </Row>
    <Cues key={part.cid} episode={episode} play={play} disabled={!guide.recognized} />
    <Mark guide={guide} episode={episode} />
    {guide.current && guide.current.part.cid !== part.cid && <Row><DialogButton style={btn}
      onClick={() => guide.current && guide.select(guide.current.part.cid)}>定位到正在播放的分 P</DialogButton></Row>}
    <Note>B 站 · 你的影月月　{series.bvid}</Note>
  </>;
}

function Settings({ guide }: Props) {
  const s = guide.settings;
  const [pending, setPending] = useState(0);
  return <>
    <Account guide={guide} />
    <Note>扫码后可使用账号开放的清晰度，登录可能保留在这台设备的 Steam 浏览器中。</Note>
    <PanelSectionRow><DropdownItem label="浮窗位置" selectedOption={s.corner} rgOptions={options(corners)}
      onChange={v => guide.configure({ corner: v.data })} /></PanelSectionRow>
    <PanelSectionRow><DropdownItem label="浮窗大小" selectedOption={s.size} rgOptions={options(widths)}
      onChange={v => guide.configure({ size: v.data })} /></PanelSectionRow>
    <PanelSectionRow><ToggleField label="自动播放下一 P" description="仅限同一视频，不自动标记跟完。" checked={s.autoNext}
      onChange={autoNext => guide.configure({ autoNext })} /></PanelSectionRow>
    <PanelSectionRow><ToggleField label="背键控制" description="仅在播放且侧栏关闭时监听。请先取消同一背键的 Steam Input 和地图助手映射。"
      checked={s.buttons} onChange={buttons => guide.configure({ buttons })} /></PanelSectionRow>
    {s.buttons && (Object.keys(keys) as Button[]).map(key => <PanelSectionRow key={key}>
      <DropdownItem label={key} selectedOption={s.bindings[key]} rgOptions={options(actions)}
        onChange={v => guide.configure({ bindings: { ...s.bindings, [key]: v.data } })} />
    </PanelSectionRow>)}
    <Note>当前游戏　{guide.game.name || "未检测到"}{guide.recognized && " · 已识别"}</Note>
    {!guide.recognized && !!guide.game.id && (pending === guide.game.id ? <Row>
      <DialogButton style={btn} onClick={() => setPending(0)}>取消</DialogButton>
      <DialogButton style={primary} onClick={() => { guide.bind(pending); setPending(0); }}>确认是原神</DialogButton>
    </Row> : <Row><DialogButton style={btn} onClick={() => setPending(guide.game.id)}>绑定当前快捷方式</DialogButton></Row>)}
    {!!s.gameId && <Row><DialogButton style={btn} disabled={!!guide.current}
      onClick={() => guide.configure({ gameId: 0 })}>解除绑定 · {s.gameId}</DialogButton></Row>}
    <Note>进度只保存在本机。打开侧栏时浮窗暂移到左侧，切换游戏会自动关闭。</Note>
  </>;
}

export function Panel({ guide }: Props) {
  const visible = useQuickAccessVisible();
  const [, refresh] = useReducer(n => n + 1, 0);
  const [tab, setTab] = useState<typeof tabs[number]>("播放");
  useEffect(() => guide.subscribe(refresh), [guide]);
  useEffect(() => {
    guide.setPanel(visible);
    if (!visible) setTab("播放");
    refresh();
    return () => guide.setPanel(false);
  }, [guide, visible]);
  const play: Play = (episode, from) => {
    if (guide.play(episode, from)) {
      setTab("播放");
      if (!guide.panelOnly) Navigation.CloseSideMenus?.();
    }
  };
  if (guide.signingIn) return <PanelSection><SignIn guide={guide} /></PanelSection>;
  return <PanelSection>
    <Row>{tabs.map(t => <DialogButton key={t} style={tab === t ? primary : btn} onClick={() => setTab(t)}>{t}</DialogButton>)}</Row>
    {guide.saveError && <Note warning>{guide.saveError}</Note>}
    {guide.error && <Note warning>{guide.error}</Note>}
    {!guide.ready ? <Note>正在读取本地进度…</Note> : tab === "播放" ? <Playback guide={guide} play={play} browse={() => setTab("章节")} />
      : tab === "章节" ? <Chapters guide={guide} play={play} /> : <Settings guide={guide} />}
  </PanelSection>;
}
