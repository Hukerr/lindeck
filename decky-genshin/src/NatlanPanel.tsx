import { useState } from "react";
import { DialogButton, DropdownItem, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { FieldSources, RaceClock } from "./FieldPanel";
import { gates, groups, mining, natlanGate, natlanVisit, terrainKeys, vaults } from "./natlanProgress";

type Props={guide:Guide};
const text={fontSize:13,lineHeight:"19px",width:"100%",color:"#cbdce8",overflowWrap:"anywhere"} as const;
const button={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
const accent={fontSize:12,color:"#9ef1d9"};
const warm={color:"#ffdb95"};

function Note({guide,id}:Props&{id:string}) {
  const done=guide.settings.natlanDone;
  return <PanelSectionRow>
    <ToggleField label={gates[id]} checked={done.includes(id)} onChange={on=>{
      const rest=done.filter(k=>k!==id);
      guide.configure({natlanDone:on ? [...rest,id] : rest});
    }}/>
  </PanelSectionRow>;
}

function Terrain({guide,place}:Props&{place:typeof terrainKeys[number]}) {
  const before=guide.settings.natlanBefore.includes(place);
  return <PanelSectionRow>
    <ToggleField label={place==="collapse" ? "按横裂塌陷前指路" : "按燃素上涨前指路"} checked={before}
      description={(place==="collapse" ? (before ? "上层 · 山脉的横裂" : "下层 · 漫水的古迹") :
        (before ? "西北 · 燃素较低" : "东南 · 燃素已涨"))+"。两处共用同一条收集记录。"}
      onChange={on=>guide.setTerrain(place,on)}/>
  </PanelSectionRow>;
}

function Ore({guide}:Props) {
  const n=guide.settings.natlanOre;
  return <>
    <PanelSectionRow><div style={text}><div style={warm}>已记 {n}/4 天 · 按现实日期</div>
      {n<4 ? "第 "+(n+1)+" 天，"+mining[n] : "已完成清敌。箱子要在现场单独确认。"}
    </div></PanelSectionRow>
    {n<4 && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.configure({natlanOre:n+1})}>
      记下第 {n+1} 天
    </DialogButton></PanelSectionRow>}
    {n>0 && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.configure({natlanOre:n-1})}>撤回一天</DialogButton></PanelSectionRow>}
  </>;
}

function Race({guide}:Props) {
  const start=guide.settings.natlanRace;
  return <>
    <PanelSectionRow><div style={text}>
      {start>0 && <div style={accent}>首场 · {new Date(start).toLocaleString("zh-CN",{hour12:false})}</div>}
      <RaceClock start={start}/>
    </div></PanelSectionRow>
    <PanelSectionRow><DialogButton style={button} onClick={()=>{
      guide.configure({natlanRace:start ? 0 : Date.now()});
    }}>{start ? "撤回首场时间" : "刚比完第一场，记下时间"}</DialogButton></PanelSectionRow>
  </>;
}

function Ring({guide,index}:Props&{index:number}) {
  const [_,tribe,color]=vaults[index];
  const {obsidian}=guide.settings;
  return <PanelSectionRow><DropdownItem label={tribe+" · "+color+"曜石"} layout="below" selectedOption={obsidian[index]}
    rgOptions={[0,1,2,3].map(data=>({data,label:data===3 ? "已凑齐或已合成" : data+" 枚断片"}))}
    onChange={({data})=>guide.configure({obsidian:obsidian.map((n,i)=>i===index ? data : n)})}/>
  </PanelSectionRow>;
}

function useFold() {
  const [open,setOpen]=useState("");
  const fold=(key:string,label:string)=><PanelSectionRow>
    <DialogButton style={button} onClick={()=>setOpen(open===key ? "" : key)}>
      {open===key ? "收起 · " : ""}{label}
    </DialogButton>
  </PanelSectionRow>;
  return {open,fold};
}

export function NatlanNotes({guide,mountain}:Props&{mountain:boolean}) {
  const {open,fold}=useFold();
  const {natlanDone,natlanOre,obsidian}=guide.settings;
  return <>
    <PanelSectionRow><div style={text}>手记只记录你核对的内容。已记的前置不再提醒，沿途目标仍要单独确认。</div></PanelSectionRow>
    {!mountain && <>
      {fold("terrain","切换剧情地形")}
      {open==="terrain" && terrainKeys.map(place=><Terrain key={place} guide={guide} place={place}/>)}
      {fold("ring","六部族曜石环 · 已齐 "+obsidian.filter(n=>n===3).length+"/6")}
      {open==="ring" && <>
        <PanelSectionRow><div style={text}>同色断片随机掉落，三枚合成一环。请按背包或已打开的秘藏填写。</div></PanelSectionRow>
        {vaults.map(([id],index)=><Ring key={id} guide={guide} index={index}/>)}
      </>}
      {fold("mineDays","四日矿单 · 已记 "+natlanOre+"/4 天")}
      {open==="mineDays" && <Ore guide={guide}/>}
      {fold("race","哦！伟大的脂肪！· 现实三小时")}
      {open==="race" && <Race guide={guide}/>}
    </>}
    {groups.filter(g=>!!g.mountain===mountain).map(g=><div key={g.title}>
      {fold(g.title,g.title+" · "+g.keys.filter(k=>natlanDone.includes(k)).length+"/"+g.keys.length)}
      {open===g.title && g.keys.map(k=><Note key={k} guide={guide} id={k}/>)}
    </div>)}
  </>;
}

export function NatlanNotice({guide}:Props) {
  const {open,fold}=useFold();
  const p=guide.natlanStop;
  if (!p || guide.finished) return null;
  const {ledger,natlanDone}=guide.settings;
  const seen=ledger.visited.includes(p.id) || ledger.confirmed.includes(p.id);
  const need=guide.natlanNeed, gate=natlanGate(p);
  const steps=guide.oculusSteps;
  const loc=gate==="flood" ? "collapse" : terrainKeys.find(key=>key===gate);
  const first=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  const visit=natlanVisit(p.id);
  const next=visit && guide.nextAfterVisit;
  const ring=vaults.findIndex(([id])=>id===p.id);
  return <>
    {loc && <Terrain guide={guide} place={loc}/>}
    {first && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.showSurfaceEntrance()}>
        锚点没开，先找入口<div style={accent}>从{first[0].name}出发</div>
      </DialogButton>
    </PanelSectionRow>}
    {steps && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.showOculusStart(p.id)}>
        先去取瞳起点<div style={accent}>{steps[0].name} · 共 {steps.length} 步</div>
      </DialogButton>
    </PanelSectionRow>}
    {visit && ring<0 && <PanelSectionRow><div style={text}><div style={warm}>{visit.name}</div>{visit.tip}</div></PanelSectionRow>}
    {p.id===72845 && <Ore guide={guide}/>}
    {(p.id===82664 || p.id===82665) && <Race guide={guide}/>}
    {ring>=0 && <Ring guide={guide} index={ring}/>}
    {next && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.deferVisit(p.id)}>
        {ring>=0 ? "只暂缓这处秘藏" : "留待回访，继续跑图"}<div style={accent}>先去{next.point.script?.no}</div>
      </DialogButton>
    </PanelSectionRow>}
    {need && !seen && !guide.progress.reviewing && <>
      {fold("need",need.name+" · 已确认 "+need.ids.filter(i=>ledger.confirmed.includes(i)).length+"/"+need.ids.length)}
      {open==="need" && <FieldSources guide={guide} need={need}/>}
    </>}
    {gate && gates[gate] && !natlanDone.includes(gate) && !seen && <>
      {fold("gate","核对任务前置")}
      {open==="gate" && <Note guide={guide} id={gate}/>}
    </>}
  </>;
}
