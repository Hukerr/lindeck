import { useState } from "react";
import { DialogButton, DropdownItem, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { feeding, fontaineVisit, gateGroups, gates, supplies, terrainKeys } from "./fontaineProgress";
import { abilityAt } from "./fontaineAbilities";
import { FieldSources } from "./FieldPanel";
import { mapDirection } from "./returnPath";

const text={width:"100%",fontSize:13,lineHeight:"19px",color:"#cbdce8"};
const button={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
const accent={fontSize:12,color:"#9ef1d9"};
type Props={guide:Guide};

function Note({guide,id,tip}:{guide:Guide;id:string;tip:string}) {
  const done=guide.settings.fontaineDone;
  return <PanelSectionRow>
    <ToggleField label={tip} checked={done.includes(id)} onChange={on=>{
      const rest=done.filter(key=>key!==id);
      guide.configure({fontaineDone:on ? [...rest,id] : rest});
    }}/>
  </PanelSectionRow>;
}

function Terrain({guide,place}:{guide:Guide;place:typeof terrainKeys[number]}) {
  const before=guide.settings.earlierTerrain.includes(place);
  const tower=place==="tower";
  return <PanelSectionRow>
    <ToggleField label={tower ? "按沉塔前指路" : "按凝水体移位前指路"} checked={before}
      description={(tower ? (before ? "高塔仍在水面" : "高塔已沉入水下") :
        (before ? "科学院剧情前" : "科学院剧情后"))+"。切换六处位置，已收和待核保留。"}
      onChange={on=>guide.setTerrain(place,on)}/>
  </PanelSectionRow>;
}

function Feeding({guide}:Props) {
  const n=guide.settings.feeding;
  return <>
    <PanelSectionRow><div style={text}>
      <div style={{color:"#ffdb95"}}>已照料 {n}/5 次</div>
      {feeding[n] ?? "最后回水族馆挖箱。拿到后再确认收集。"}
    </div></PanelSectionRow>
    {n<5 && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.configure({feeding:n+1})}>
      记下第 {n+1} 次
    </DialogButton></PanelSectionRow>}
    {n>0 && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.configure({feeding:n-1})}>
      撤回一次
    </DialogButton></PanelSectionRow>}
  </>;
}

const amount=(done:string[],group:typeof supplies[number])=>group.items.reduce((n,_,i)=>
  n+(done.includes(group.id+i) ? group.id==="machine" && !i ? 2 : 1 : 0),0);

function Supply({guide,group}:Props&{group:typeof supplies[number]}) {
  const done=guide.settings.fontaineDone;
  const first=group.items.findIndex((_,i)=>!done.includes(group.id+i));
  const [pick,setPick]=useState<number>();
  const index=pick ?? Math.max(0,first);
  return <>
    <PanelSectionRow><DropdownItem label="核对来源" layout="below" selectedOption={index}
      rgOptions={group.items.map((tip,i)=>({data:i,label:tip.split(" · ")[0]+(done.includes(group.id+i) ? " · 已记" : "")}))}
      onChange={({data})=>setPick(data)}/></PanelSectionRow>
    <Note guide={guide} id={group.id+index} tip={group.items[index]}/>
  </>;
}

export function FontaineNotes({guide,sea}:Props&{sea:boolean}) {
  const [open,setOpen]=useState("");
  const done=guide.settings.fontaineDone;
  const fold=(label:string,id:string)=><PanelSectionRow><DialogButton style={button}
    onClick={()=>setOpen(open===id ? "" : id)}>{open===id ? "收起 · " : ""}{label}</DialogButton></PanelSectionRow>;
  return <>
    <PanelSectionRow><div style={text}>
      只记自己核对过的条件。手记不代收，也不会跳过目标。
    </div></PanelSectionRow>
    {!sea && <>
      {fold("切换剧情地形","terrain")}
      {open==="terrain" && terrainKeys.map(place=><Terrain key={place} place={place} guide={guide}/>)}
      {supplies.map(group=><div key={group.id}>
        {fold(group.name+" · 已记 "+amount(done,group)+"/7",group.id)}
        {open===group.id && <Supply guide={guide} group={group}/>}
      </div>)}
      {fold("水族馆照料 · "+guide.settings.feeding+"/5","feed")}
      {open==="feed" && <Feeding guide={guide}/>}
    </>}
    {gateGroups.filter(g=>g.keys.includes("oldsea")===sea).map(group=><div key={group.name}>
      {fold(group.name+" · "+group.keys.filter(k=>done.includes(k)).length+"/"+group.keys.length,group.name)}
      {open===group.name && group.keys.map(id=><Note key={id} id={id} guide={guide} tip={gates[id]}/>)}
    </div>)}
  </>;
}

export function FontaineNotice({guide}:Props) {
  const [open,setOpen]=useState("");
  const p=guide.fontaineStop;
  if (!p || guide.finished) return null;
  const gate=p.chapter?.gate, need=guide.fontaineNeed;
  const {ledger,fontaineDone}=guide.settings;
  const seen=ledger.visited.includes(p.id) || ledger.confirmed.includes(p.id);
  const surface=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  const loc=gate==="towerDown" ? "tower" : terrainKeys.find(k=>gate===k);
  const group=gate==="cores" ? supplies[1] : gate==="ore" || gate==="bravais" ? supplies[0] : undefined;
  const visit=fontaineVisit(p.id);
  const later=visit && guide.nextAfterVisit;
  const gateTip=gate && gates[gate] && !fontaineDone.includes(gate) ? gates[gate] : undefined;
  const fold=(key:string,label:string)=><PanelSectionRow><DialogButton style={button}
    onClick={()=>setOpen(open===key ? "" : key)}>{open===key ? "收起 · " : ""}{label}</DialogButton></PanelSectionRow>;
  return <>
    {loc && <Terrain guide={guide} place={loc}/>}
    {surface && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.showSurfaceEntrance()}>
      <div>锚点没开，先找入口</div><div style={accent}>从{surface[0].name}出发</div>
    </DialogButton></PanelSectionRow>}
    {!guide.checkpoint.via && abilityAt(p.id).map(skill=>{
      const id=skill.source;
      const source=id && guide.plan?.references?.get(id);
      return <PanelSectionRow key={skill.name}>
        <div style={text}>
          <div style={{color:"#9ef1d9"}}>借力 · {skill.name}</div>
          {skill.tip}
          {!!id && source && !guide.progress.reviewing && <DialogButton style={{...button,marginTop:6}} onClick={()=>guide.showAbility(id,p.id)}>
            找附近的{skill.device ? "生态研究装置" : skill.name}<div style={accent}>从目标算起 · {mapDirection(p,source)}</div>
          </DialogButton>}
        </div>
      </PanelSectionRow>;
    })}
    {visit && <PanelSectionRow><div style={text}>
      <div style={{color:"#ffdb95"}}>{visit.name}</div>{visit.tip}
    </div></PanelSectionRow>}
    {p.id===50309 && <Feeding guide={guide}/>}
    {later && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.deferVisit(p.id)}>
      留待回访，继续跑图<div style={accent}>先去{later.point.script?.no}</div>
    </DialogButton></PanelSectionRow>}
    {group && <>
      {fold("supply",group.name+" · 已记 "+amount(fontaineDone,group)+"/7")}
      {open==="supply" && <Supply guide={guide} group={group}/>}
    </>}
    {need && !seen && !guide.progress.reviewing && <>
      {fold("need",need.name+(need.one ? "" : " · 已记 "+need.ids.filter(id=>ledger.confirmed.includes(id)).length+"/"+need.ids.length))}
      {open==="need" && <FieldSources guide={guide} need={need}/>}
    </>}
    {gate && gateTip && !seen && <>
      {fold("gate","核对任务前置")}
      {open==="gate" && <Note guide={guide} id={gate} tip={gateTip}/>}
    </>}
  </>;
}
