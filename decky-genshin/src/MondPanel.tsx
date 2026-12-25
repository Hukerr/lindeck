import { useState } from "react";
import { DialogButton, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { FieldSources } from "./FieldPanel";
import { campChoices, campTitles, foxHint, iceSite, memoGroups, mondKeys, mondMemos, mondRevisit, mondVisit } from "./mondProgress";
import { sealCandidates } from "./mondLinks";

type Props={guide:Guide};
const text={fontSize:13,lineHeight:"19px",width:"100%",color:"#cbdce8",overflowWrap:"anywhere"} as const;
const button={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
const small={fontSize:12,color:"#9ef1d9"};
const warm={color:"#ffdb95"};

function useDisclosure() {
  const [open,set]=useState("");
  const fold=(id:string,label:string)=><PanelSectionRow>
    <DialogButton style={button} onClick={()=>set(open===id ? "" : id)}>{open===id ? "收起 · " : ""}{label}</DialogButton>
  </PanelSectionRow>;
  return {open,fold};
}

export function MondMemo({guide,id}:Props&{id:string}) {
  const done=guide.settings.mondDone;
  return <PanelSectionRow><ToggleField label={mondMemos[id]} checked={done.includes(id)} onChange={yes=>{
    const rest=done.filter(k=>k!==id);
    guide.configure({mondDone:yes ? [...rest,id] : rest});
  }}/></PanelSectionRow>;
}

function Count({guide,fox=false}:Props&{fox?:boolean}) {
  const n=fox ? guide.settings.mondFox : guide.settings.mondSeals;
  const set=(v:number)=>guide.configure(fox ? {mondFox:v} : {mondSeals:v});
  return <>
    <PanelSectionRow><div style={text}>
      <div style={warm}>{fox ? foxHint(n) : mondRevisit(95659,guide.settings)}</div>
      {fox ? "完成「雪山迷踪」后，在帐篷旁的食盆投喂。按实际投喂次数记录。" :
        "已收候选箱不能证明拿到宗室之印。开过密藏可记两枚。"}
    </div></PanelSectionRow>
    {n<(fox ? 5 : 2) && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>set(n+1)}>{fox ? "记下第 "+(n+1)+" 次投喂" : "记下一枚宗室之印"}</DialogButton>
    </PanelSectionRow>}
    {n>0 && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>set(n-1)}>{fox ? "撤回一次投喂" : "撤回一枚"}</DialogButton>
    </PanelSectionRow>}
  </>;
}

export function MondNotes({guide}:Props) {
  const {open,fold}=useDisclosure();
  const {mondDone,mondFox,mondSeals}=guide.settings;
  return <>
    <PanelSectionRow><div style={text}>按游戏里的任务和背包填写。手记与沿途收集分开，开箱不会代记解冻。</div></PanelSectionRow>
    {fold("fox","雪狐投喂 · "+mondFox+"/5")}
    {open==="fox" && <Count guide={guide} fox/>}
    {fold("seals","古蒙德宗室之印 · "+mondSeals+"/2")}
    {open==="seals" && <Count guide={guide}/>}
    {memoGroups.map(g=><div key={g.name}>
      {fold(g.name,g.name+" · "+g.keys.filter(k=>mondDone.includes(k)).length+"/"+g.keys.length)}
      {open===g.name && g.keys.map(id=><MondMemo guide={guide} key={id} id={id}/>)}
    </div>)}
  </>;
}

export function MondNotice({guide}:Props) {
  const {open,fold}=useDisclosure();
  const p=guide.mondStop;
  if (!p || guide.finished) return null;
  const {ledger,mondDone,mondSeals}=guide.settings;
  const seen=ledger.visited.includes(p.id) || ledger.confirmed.includes(p.id);
  const need=guide.mondNeed, keys=mondKeys(p);
  const site=iceSite(p.id), steps=guide.quartzWalk;
  const camp=guide.progress.reviewing ? [] : campChoices(p);
  const first=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  const visit=mondVisit(p.id), next=visit && guide.nextAfterVisit;
  const fox=p.id===7592 || p.id===7591,seal=p.id===95659;
  const candidate=sealCandidates.includes(p.id);
  const missing=keys.filter(k=>!mondDone.includes(k));
  return <>
    {first && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.showSurfaceEntrance()}>
      传送点没开，先找入口<div style={small}>从{first[0].name}出发</div>
    </DialogButton></PanelSectionRow>}
    {site && <PanelSectionRow><div style={text}>
      <div style={warm}>{site.name} · {missing.length ? "启动情况未记" : "已记启动"}</div>
      {steps ? "打碎红矿后拾取。请先看路线，再拿红石。" : "到目标附近可查看深赤之石的位置。"}
    </div></PanelSectionRow>}
    {steps && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.showQuartz(p.id)}>
      带我找深赤之石<div style={small}>{steps.length===8 ? "四处红石，逐次回到碎片" : "山顶红石与射击位置"}</div>
    </DialogButton></PanelSectionRow>}
    {camp.length>1 && fold("camp","山中之物 · 接任务与回营")}
    {(camp.length===1 || open==="camp") && camp.map(key=><PanelSectionRow key={key}>
      <DialogButton style={button} onClick={()=>guide.showCamp(key,p.id)}>
        {campTitles[key]}<div style={small}>{mondDone.includes(key) ? "手记已勾选，可重新查看" :
          key==="start" ? "已接任务可跳过" : key==="gust" ? "启动树下碎片后，调查神像旁山洞" : "钉子升空后，先下到秘境前"}</div>
      </DialogButton>
    </PanelSectionRow>)}
    {fox && <Count guide={guide} fox/>}
    {seal && <Count guide={guide}/>}
    {candidate && <>
      {fold("seal","开箱后核对宗室之印 · "+mondSeals+"/2")}
      {open==="seal" && <Count guide={guide}/>}
    </>}
    {visit && !fox && !seal && <PanelSectionRow><div style={text}>{mondRevisit(p.id,guide.settings)}</div></PanelSectionRow>}
    {next && <PanelSectionRow><DialogButton style={button} onClick={()=>guide.deferVisit(p.id)}>
      {fox ? "雪狐先留到下次" : "留待回访，继续跑图"}<div style={small}>先去{next.point.script?.no}，保留这里的断点</div>
    </DialogButton></PanelSectionRow>}
    {site ? <MondMemo guide={guide} id={site.key}/> : !!keys.length && !seen && <>
      {fold("memo",keys.length>1 ? "核对解冻手记 · "+(keys.length-missing.length)+"/"+keys.length : missing.length ? "核对任务前置" : "查看已记的前置")}
      {open==="memo" && keys.map(id=><MondMemo guide={guide} key={id} id={id}/>)}
    </>}
    {need && !seen && !guide.progress.reviewing && <>
      {fold("need",need.name+" · 已核点位 "+need.ids.filter(i=>ledger.confirmed.includes(i)).length+"/"+need.ids.length)}
      {open==="need" && <FieldSources guide={guide} need={need}/>}
    </>}
  </>;
}
