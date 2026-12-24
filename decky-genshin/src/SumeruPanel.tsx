import { useState } from "react";
import { DialogButton, DropdownItem, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { atGate, campId, notebooks, sumeruVisit, type Memo } from "./sumeruProgress";
import { SUMERU } from "./smartRoute";
import { obelisks } from "./sumeruTips";
import { room, sourcePages } from "./sumeruLinks";
import { NurseryHelp, RoomHelp } from "./SumeruDiagrams";
import { mapDirection } from "./returnPath";

const text={width:"100%",fontSize:13,lineHeight:"19px",color:"#cbdce8"};
const button={width:"100%",minWidth:0,height:"auto",padding:"9px 6px",fontSize:14,
  lineHeight:"20px",whiteSpace:"normal",overflowWrap:"anywhere"} as const;
const mint="#9ef1d9";

function MemoItem({guide,item,inline=false}:{guide:Guide;item:Memo;inline?:boolean}) {
  const {sumeruDone}=guide.settings;
  const {key,name,tip}=item;
  return <PanelSectionRow>
    <ToggleField label={name} description={inline && guide.departureReminder===tip ? undefined : tip} checked={sumeruDone.includes(key)}
      onChange={on=>{
        const rest=sumeruDone.filter(k=>k!==key);
        guide.configure({sumeruDone:on ? [...rest,key] : rest});
      }}/>
  </PanelSectionRow>;
}

function Camp({guide}:{guide:Guide}) {
  const count=guide.settings.sumeruCamp;
  return <>
    <PanelSectionRow><div style={text}>
      <div style={{color:"#ffdb95"}}>香醉坡营地 · 已清 {count}/4 天</div>
      {count===4 ? "下次刷新后看四盏火把。拿到宝箱再确认。" :
        "按亮起的火把核对。每次刷新最多算一天，不要求连续。这里只记次数。"}
    </div></PanelSectionRow>
    {count<4 && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.configure({sumeruCamp:count+1})}>记下第 {count+1} 天</DialogButton>
    </PanelSectionRow>}
    {count>0 && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.configure({sumeruCamp:count-1})}>撤回一天</DialogButton>
    </PanelSectionRow>}
  </>;
}

export function SumeruNotes({guide}:{guide:Guide}) {
  const [open,setOpen]=useState<number>();
  const done=new Set(guide.settings.sumeruDone);
  return <>
    <PanelSectionRow><div style={text}>按游戏进度勾选。勾选后收起对应的出发提醒，路线和收集记录不变。</div></PanelSectionRow>
    {notebooks.map(({name,items},i)=><div key={name}>
      <PanelSectionRow>
        <DialogButton style={{...button,color:open===i ? mint : undefined}} onClick={()=>setOpen(open===i ? undefined : i)}>
          <div>{name}</div>
          <div style={{fontSize:12}}>{open===i ? "收起" : "展开"} · 已记 {items.filter(t=>done.has(t.key)).length}/{items.length}</div>
        </DialogButton>
      </PanelSectionRow>
      {open===i && items.map(item=><MemoItem key={item.key} guide={guide} item={item}/>)}
      {open===i && i===0 && <Camp guide={guide}/>}
    </div>)}
  </>;
}

// Unvisited points are the default, but retrying a pending point must be
// explicit. A source confirmation has no bearing on the player's inventory.
function Sources({guide}:{guide:Guide}) {
  const groups=guide.sumeruNeeds;
  const {confirmed,visited}=guide.settings.ledger;
  const [group,setGroup]=useState(()=>Math.max(0,groups.findIndex(g=>g.ids.some(id=>!confirmed.includes(id)))));
  const [page,setPage]=useState(0);
  const [pin,setPin]=useState<number>();
  const options=groups.map(({name,ids},i)=>({
    data:i,label:name+" · 已核 "+ids.filter(id=>confirmed.includes(id)).length+"/"+ids.length,
  }));
  const current=groups[group] ?? groups[0];
  const main=guide.plan!.variants!.find(r=>r.id===SUMERU+":complete")!;
  const pages=sourcePages(current.ids,main.points,guide.sumeruStop!,confirmed,visited,!!obelisks[guide.sumeruStop!.id]);
  const range=pages[page] ?? pages[0];
  const available=range?.items ?? [];
  const selected=available.find(s=>s.data===pin) ?? available[0];
  const dest=selected && guide.fieldSource(selected.data,true);
  const target=dest?.route.points[dest.index];
  return <>
    {groups.length>1 ? <PanelSectionRow>
      <DropdownItem label="选择关联项" layout="below" selectedOption={group} rgOptions={options}
        onChange={({data})=>{setGroup(data);setPage(0);setPin(undefined);}}/>
    </PanelSectionRow> :
      <PanelSectionRow><div style={{...text,color:mint}}>{options[0].label}</div></PanelSectionRow>}
    <PanelSectionRow><div style={text}>
      {obelisks[guide.sumeruStop!.id] && <div>先列同区和入口相同的石头。已核数含用掉的石头，请看背包和尖碑标记。</div>}
      {current.tip}
      {!selected && <div>来源点均已确认。若仍未解锁，请检查任务和背包。</div>}
    </div></PanelSectionRow>
    {pages.length>1 && <PanelSectionRow>
      <DropdownItem label="候选范围" layout="below" selectedOption={range.data}
        rgOptions={pages.map(({data,label})=>({data,label}))}
        onChange={({data})=>{setPage(data);setPin(undefined);}}/>
    </PanelSectionRow>}
    {selected && available.length>1 && <PanelSectionRow>
      <DropdownItem label="去哪里找" layout="below" selectedOption={selected.data}
        rgOptions={available.map(({data,label,pending})=>({data,label:(pending ? "待核 · " : "")+label}))}
        onChange={({data})=>setPin(data)}/>
    </PanelSectionRow>}
    {dest && target && <PanelSectionRow>
      <div style={{...text,borderLeft:"2px solid #579994",paddingLeft:8,boxSizing:"border-box"}}>
        <div style={{color:mint}}>{dest.nearby
          ? "从当前目标"+mapDirection(guide.sumeruStop!,target)
          : "起点 · "+target.anchor.name}</div>
        <div>{target.tip}</div>
      </div>
    </PanelSectionRow>}
    {dest?.nearby && <PanelSectionRow>
      <DialogButton style={{...button,background:"#087562",color:"white"}}
        onClick={()=>guide.leaveField(dest.target,undefined,true)}>
        <div>我在现场，先核对旁边的点</div>
        <div style={{fontSize:12}}>{selected.label}</div>
      </DialogButton>
    </PanelSectionRow>}
    {dest && <PanelSectionRow>
      <DialogButton style={{...button,background:"#087562",color:"white"}}
        onClick={()=>guide.leaveField(dest.target,dest.pending ? dest.target : undefined)}>
        <div>{dest.pending ? "移回未到，复核这一点" : dest.nearby ? "从锚点重新指路" : "先去找，保留这里"}</div>
        <div style={{fontSize:12}}>{selected.label}</div>
      </DialogButton>
    </PanelSectionRow>}
  </>;
}

// Keep the normal action buttons in place and disclose details only for
// the current gate. The optional notes never block a player's route.
export function SumeruNotice({guide}:{guide:Guide}) {
  const point=guide.sumeruStop;
  if (!point) return null;
  // Leave the diagram open during a sweep of the room. A new nursery
  // or a different prerequisite must never inherit a previous selection.
  return <>
    {[34945,34710,34830,34831].includes(point.id) && <PanelSectionRow>
      <div style={text}>
        <DialogButton style={button} onClick={()=>guide.showCityRiddle()}>
          <div>{point.id===34945 ? "告示板 · 带我找四张纸条" : "纸条指路 · 从这里继续"}</div>
          <div style={{fontSize:12}}>临时指路，保留原断点</div>
        </DialogButton>
        {point.id!==34945 && <DialogButton style={{...button,marginTop:4}}
          onClick={()=>guide.showCityRiddle(true)}>找不到木匣，从告示板开始</DialogButton>}
      </div>
    </PanelSectionRow>}
    {point.name==="野外的苗圃" && <NurseryHelp key={"nursery:"+point.id}/>}
    {room.includes(point.id) && <RoomHelp guide={guide} id={point.id}/>}
    <GateActions guide={guide} key={point.id}/>
  </>;
}

function GateActions({guide}:{guide:Guide}) {
  const [open,setOpen]=useState(false);
  const point=guide.sumeruStop;
  if (!point || guide.finished || guide.progress.reviewing) return null;
  const gate=atGate(point);
  const {sumeruDone,ledger}=guide.settings;
  if (ledger.confirmed.includes(point.id) || ledger.visited.includes(point.id)) return null;
  const groups=guide.sumeruNeeds;
  const parts=gate?.key==="parts" ? notebooks.find(n=>n.items[0].key==="partHall") : undefined;
  const visit=sumeruVisit(point.id);
  const later=visit && guide.nextAfterVisit;
  const batch=later && guide.stateBatch;
  const notes=!!(groups.length || (gate && !sumeruDone.includes(gate.key)) || parts || point.id===campId);
  const surface=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  if (!notes && !later && !surface) return null;
  return <>
    {surface && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.showSurfaceEntrance()}>
        <div>地下锚点没开，从地表走</div>
        <div style={{fontSize:12}}>从{surface[0].name}出发</div>
      </DialogButton>
    </PanelSectionRow>}
    {later && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.deferVisit(point.id)}>
        <div>留待回访，继续跑图</div>
        <div style={{fontSize:12}}>{visit.name} · 先去{later.point.script?.no}</div>
      </DialogButton>
    </PanelSectionRow>}
    {batch && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>guide.deferState(batch.ids)}>
        <div>一起暂缓这 {batch.ids.length} 处 · {batch.name}</div>
        <div style={{fontSize:12}}>逐点保留，先去{batch.point.script?.no}</div>
      </DialogButton>
    </PanelSectionRow>}
    {notes && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>setOpen(!open)}>
        {open ? "收起" : groups.length ? "查看前置与来源" : "任务手记"}
        {point.id===campId ? " · 已清 "+guide.settings.sumeruCamp+"/4 天" :
          groups.length===1 ? " · "+groups[0].name : gate ? " · "+gate.name : ""}
        {!open && groups.length===1 && groups[0].ids.length>1 && <div style={{fontSize:12,color:mint}}>
          已核 {groups[0].ids.filter(id=>ledger.confirmed.includes(id)).length}/{groups[0].ids.length}
        </div>}
      </DialogButton>
    </PanelSectionRow>}
    {open && notes && <>
      {point.id===campId && <Camp guide={guide}/>}
      {gate && <MemoItem guide={guide} item={gate} inline/>}
      {guide.canFindSeed && <>
        {notebooks[0].items.filter(item=>item.key==="seed").map(item=><MemoItem guide={guide} key={item.key} item={item}/>)}
        <PanelSectionRow>
          <DialogButton style={button} onClick={()=>guide.showSeed()}>
            <div>去矿区找干枯的种子</div>
            <div style={{fontSize:12}}>第十幅 · 临时指路，保留两边断点</div>
          </DialogButton>
        </PanelSectionRow>
      </>}
      {gate?.key==="nursery" && notebooks[0].items.filter(item=>item.key==="planted" || item.key==="grown")
        .map(item=><MemoItem key={item.key} guide={guide} item={item}/>)}
      {parts?.items.map(item=><MemoItem guide={guide} key={item.key} item={item}/>)}
      {groups.length>0 && <Sources guide={guide}/>}
    </>}
  </>;
}
