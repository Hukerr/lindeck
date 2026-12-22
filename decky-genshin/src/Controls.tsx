import { useState } from "react";
import { DialogButton, DropdownItem, Focusable, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { calibration } from "./vision";
import { BACK_ACTION_OPTIONS, BACK_BUTTONS, defaultBackBindings, type BackAction, type BackButton } from "./backkeys";

const small = {fontSize:13, lineHeight:"19px", color:"#c6d7e4"};
const row = {display:"flex", gap:6, width:"100%"};
const half = {flex:1, minWidth:0, fontSize:14, padding:"8px 4px"};
const primary = {...half, background:"#087562", color:"#fff"};

export function CalibrationPanel({guide, done}: {guide:Guide; done:()=>void}) {
  const [manual,setManual]=useState(false);
  const [original]=useState(guide.settings.crop);
  const crop=guide.settings.crop;
  const set=(next:typeof crop)=>guide.configure({crop:next});
  return <>
    <PanelSectionRow>
      <div style={{width:"100%",...small}}>
        <div style={{color:"#fff",fontSize:16,fontWeight:600}}>对准小地图</div>
        <div>让左上角小地图的角色箭头对准十字。</div>
        <div style={{width:160,height:160,margin:"12px auto",position:"relative"}}>
          <canvas width={160} height={160} ref={guide.attachCalibration} aria-label="小地图实时取景"
            style={{borderRadius:"50%",background:"#121e28",outline:"2px solid #f6ce70"}} />
          <div style={{position:"absolute",left:0,right:0,top:79,height:1,background:"#ffec9da8"}} />
          <div style={{position:"absolute",top:0,bottom:0,left:79,width:1,background:"#ffec9da8"}} />
        </div>
        <div style={{minHeight:38,color:guide.alignmentStatus ? "#ffe0a4" : undefined}}>
          {guide.alignmentStatus || "保持小地图可见，点一下自动对准。只在本机处理。"}
        </div>
      </div>
    </PanelSectionRow>
    <PanelSectionRow>
      <Focusable flow-children="row" style={row}>
        <DialogButton style={{...primary,flex:1.5}} preferredFocus onClick={()=>guide.alignArrow()}>
          {guide.aligning ? "对准中…" : "自动对准"}
        </DialogButton>
        <DialogButton style={half} onClick={done}>完成</DialogButton>
      </Focusable>
    </PanelSectionRow>
    <PanelSectionRow>
      <DropdownItem label="画面布局" selectedOption={crop.layout}
        rgOptions={[{data:"deck",label:"掌机手柄"}, {data:"letterbox",label:"上下黑边"}, {data:"pc",label:"键鼠界面"}]}
        onChange={({data})=>set(calibration({layout:data}))} />
    </PanelSectionRow>
    <PanelSectionRow>
      <Focusable flow-children="row" style={row}>
        <DialogButton style={half} onClick={()=>setManual(!manual)}>{manual ? "收起微调" : "手动微调"}</DialogButton>
        <DialogButton style={half} onClick={()=>set(original)}>撤销调整</DialogButton>
      </Focusable>
    </PanelSectionRow>
    {manual && <>
      {(["dx","dy","scale"] as const).map(k => <PanelSectionRow key={k}>
        <SliderField label={{dx:"左右偏移",dy:"上下偏移",scale:"取景大小"}[k]} value={crop[k]} showValue
          min={k==="scale"?80:-45} max={k==="scale"?120:45} step={1} resetValue={k==="scale"?100:0}
          onChange={value=>set(calibration({...crop,[k]:value}))} />
      </PanelSectionRow>)}
      <PanelSectionRow><DialogButton onClick={()=>set(calibration())}>恢复掌机默认取景</DialogButton></PanelSectionRow>
    </>}
  </>;
}

export function SettingsPanel({guide, adjust}: {guide:Guide; adjust:()=>void}) {
  const s=guide.settings;
  const [detail,setDetail]=useState<"浮窗" | "背键" | "更多" | null>(null);
  const visual=guide.tracking;
  const timing=detail==="更多" && visual ? guide.timings : undefined;
  const setBackAction=(button:BackButton, action:string) => guide.configure({
    bindings:{...guide.settings.bindings,[button]:action as BackAction},
  });
  const resetBackActions=()=>guide.configure({bindings:{...defaultBackBindings}});
  return <>
    <PanelSectionRow>
      <DropdownItem label="到点后" selectedOption={s.auto ? s.dwell : 0}
        rgOptions={[{data:1,label:"1 秒切点"}, {data:3,label:"3 秒切点"}, {data:5,label:"5 秒切点"},
          {data:9,label:"9 秒切点"}, {data:0,label:"手动切点"}]}
        onChange={({data})=>guide.configure(data ? {auto:true,dwell:data} : {auto:false})} />
    </PanelSectionRow>
    <PanelSectionRow>
      <div style={small}>{s.auto ? "自动切点只记为待核，拿到后再确认已收。" : "到点后用侧栏或背键确认。"}
        {s.auto && (guide.route.mapId===9 || guide.regional?.points[guide.progress.index].script?.field) &&
          <div>当前路线的地图补充点和地下矿区终点需手动确认，传送步骤可自动推进。</div>}
      </div>
    </PanelSectionRow>
    {s.auto && guide.guided && <PanelSectionRow>
      <ToggleField label="解谜等我确认" checked={s.careful}
        description="开启后，机关、高差和任务点停下等你。"
        onChange={careful=>guide.configure({careful})} />
    </PanelSectionRow>}
    <PanelSectionRow>
      <ToggleField label="自动收起侧栏" checked={s.autoReturn} description="出发或确认完成后回到游戏。"
        onChange={autoReturn=>guide.configure({autoReturn})} />
    </PanelSectionRow>
    <PanelSectionRow>
      <DialogButton disabled={!guide.recognized || guide.starting} onClick={adjust}>
        {visual ? "校准小地图" : guide.recognized ? "开启定位并校准" : "进入原神后可校准"}
      </DialogButton>
    </PanelSectionRow>
    {guide.starting && <PanelSectionRow><div style={small}>正在准备定位…</div></PanelSectionRow>}
    {guide.trackingStatus && !visual && <PanelSectionRow>
      <div style={small}>{guide.trackingStatus}</div>
    </PanelSectionRow>}
    <PanelSectionRow>
      <Focusable flow-children="row" style={row}>
        {(["浮窗","背键","更多"] as const).map(name=>
          <DialogButton key={name} style={detail===name ? primary : half} onClick={()=>setDetail(name===detail ? null : name)}>{name}</DialogButton>)}
      </Focusable>
    </PanelSectionRow>
    {detail==="浮窗" && <>
      <PanelSectionRow>
        <ToggleField label="游戏内显示浮窗" checked={s.enabled}
          description="关掉浮窗也会停止定位。下次开始跟跑时会自动打开。"
          onChange={enabled=>guide.configure({enabled})} />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="位置" selectedOption={visual && s.position==="left" ? "right" : s.position}
          rgOptions={[{data:"right",label:"右上方"},{data:"center",label:"顶部居中"},...(visual ? [] : [{data:"left",label:"左上方"}])]}
          onChange={({data})=>guide.configure({position:data})} />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField label="放大浮窗" checked={s.size==="large"} onChange={big=>guide.configure({size:big ? "large" : "small"})} />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem label="不透明度" selectedOption={s.opacity}
          rgOptions={[{data:1,label:"100%"},{data:0.82,label:"82%"},{data:0.65,label:"65%"}]}
          onChange={({data})=>guide.configure({opacity:data})} />
      </PanelSectionRow>
    </>}
    {detail==="背键" && <>
      <PanelSectionRow>
        <ToggleField label="启用背键操作" checked={s.buttons} onChange={buttons=>guide.configure({buttons})}
          description="直接读取 Deck 内置背键，松开时执行。收起侧栏后生效。" />
      </PanelSectionRow>
      {s.buttons && <>
        <PanelSectionRow>
          <div style={small}>
            <div style={{color:guide.inputAvailable ? "#95eeda" : "#ffdb95"}}>{guide.inputStatus}</div>
            <div>四键都交给助手时，在原神的手柄布局里关掉「启用背部握把按键」，无需占位键。</div>
            <div>Steam 已绑定的动作仍会执行。要保留某个游戏按键，请在下方选「不使用」。</div>
          </div>
        </PanelSectionRow>
        {BACK_BUTTONS.map(button => <PanelSectionRow key={button.id}>
          <DropdownItem label={button.label} selectedOption={s.bindings[button.id]}
            rgOptions={[...BACK_ACTION_OPTIONS]}
            description={s.bindings[button.id]==="none" ? "助手忽略此键。" : guide.verifiedButton(button.id) ?
              `游戏中已收到 ${button.id} 按下和松开。` : `回游戏后按下并松开 ${button.id}。`}
            onChange={({data})=>setBackAction(button.id,data)} />
        </PanelSectionRow>)}
        <PanelSectionRow>
          <DialogButton onClick={resetBackActions}>恢复默认背键布局</DialogButton>
        </PanelSectionRow>
      </>}
      <PanelSectionRow>
        <div style={small}>
          <div>默认 L4 后退，R4 确认，L5 暂停或继续，R5 跳过待核。</div>
          <div>有途经步骤时，「确认完成」先推进这一步。其余时候按提示确认刚到过的上一站或当前点。</div>
          <div>要始终针对当前目标，可选「确认当前点」。四个键都能交换、重复绑定或停用。</div>
        </div>
      </PanelSectionRow>
    </>}
    {detail==="更多" && <>
      {visual && <PanelSectionRow>
        <DialogButton onClick={()=>guide.setTracking(false)}>停止定位，保留路线浮窗</DialogButton>
      </PanelSectionRow>}
      <PanelSectionRow>
        <ToggleField label="联网加载米游社地图" checked={s.online}
          description="切换会停止定位。关闭后仅使用本机缓存的公开地图，每张地图最多 32 MiB。"
          onChange={online=>guide.configure({online})} />
      </PanelSectionRow>
      {guide.game.id>0 && guide.game.id===s.binding && <PanelSectionRow>
        <DialogButton onClick={()=>guide.configure({binding:0})}>解除当前快捷方式绑定</DialogButton>
      </PanelSectionRow>}
      {timing?.interval && <PanelSectionRow>
        <div style={{...small,width:"100%",fontVariantNumeric:"tabular-nums"}}>
          <div>定位间隔 {timing.interval.median} 毫秒 · P95 {timing.interval.p95}</div>
          {timing.render && <div>收到画面至绘制 {timing.render.median} 毫秒 · P95 {timing.render.p95}</div>}
          <div>收起侧栏后的中位数和第 95 百分位。静止时自动降低刷新频率。</div>
        </div>
      </PanelSectionRow>}
      <PanelSectionRow><div style={small}>角色小地图仅在本机识别。攻略断点在本机保存估算位置。不同游戏会话需要重新开始跟跑。</div></PanelSectionRow>
    </>}
  </>;
}
