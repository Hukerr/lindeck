import { useState } from "react";
import { DialogButton, DropdownItem, PanelSectionRow, ToggleField } from "@decky/ui";
import type { Guide } from "./guide";
import { atGate, campId, notebooks, stateTrip, sumeruVisit, type Memo } from "./sumeruProgress";
import { SUMERU } from "./smartRoute";
import { obelisks } from "./sumeruTips";
import { room, sourcePages, stoneSets } from "./sumeruLinks";
import { partSites, partTrips, tripByKey, utilityTrips } from "./sumeruTrips";
import { NurseryHelp, RoomHelp } from "./SumeruDiagrams";
import { CheckedSources } from "./FieldPanel";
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

function Directions({guide,tripKey,hint}:{guide:Guide;tripKey:string;hint?:string}) {
  const trip=tripByKey(tripKey);
  if (!trip || !guide.sumeruStop) return null;
  return <PanelSectionRow>
    <DialogButton style={button} onClick={()=>guide.showSumeruTrip(trip.key)}>
      <div>带我去 · {trip.name}</div>
      {hint && <div style={{fontSize:12,color:mint}}>{hint}</div>}
    </DialogButton>
  </PanelSectionRow>;
}

function Parts({guide}:{guide:Guide}) {
  const items=notebooks.find(n=>n.items[0].key==="partHall")!.items;
  const done=guide.settings.sumeruDone;
  const first=items.find(item=>!done.includes(item.key)) ?? items[0];
  const [key,setKey]=useState(first.key);
  const item=items.find(c=>c.key===key) ?? first;
  return <>
    <PanelSectionRow><div style={text}>
      {items.every(c=>done.includes(c.key)) ? "五处已记。开门前请再核对背包。" : "打过构装体后按实际掉落勾选，开箱不代记。"}
    </div></PanelSectionRow>
    <PanelSectionRow>
      <DropdownItem label="核对地点" layout="below" selectedOption={item.key}
        rgOptions={items.map(c=>({data:c.key,label:c.name+(done.includes(c.key) ? " · 已记" : "")}))}
        onChange={({data})=>setKey(data)}/>
    </PanelSectionRow>
    <MemoItem key={item.key} guide={guide} item={item}/>
    <Directions guide={guide} tripKey={item.key} hint="沿途不记收集，原断点保留"/>
    {items.every(c=>done.includes(c.key)) && <Directions guide={guide} tripKey="parts"/>}
  </>;
}

function Utilities({guide}:{guide:Guide}) {
  const [key,setKey]=useState("rain");
  const trip=tripByKey(key)!;
  if (!guide.sumeruStop) return <PanelSectionRow>
    <div style={text}>选一条须弥分区、专项或四区连跑后，可从这里临时指路，再回原断点。</div>
  </PanelSectionRow>;
  return <>
    <PanelSectionRow>
      <DropdownItem label="常用指路" layout="below" selectedOption={key}
        rgOptions={utilityTrips.map(t=>({data:t.key,label:t.name}))}
        onChange={({data})=>setKey(data)}/>
    </PanelSectionRow>
    <PanelSectionRow><div style={text}>{trip.note}</div></PanelSectionRow>
    <Directions guide={guide} tripKey={key}/>
  </>;
}

export function SumeruNotes({guide}:{guide:Guide}) {
  const [open,setOpen]=useState<number>();
  const done=new Set(guide.settings.sumeruDone);
  return <>
    <PanelSectionRow><div style={text}>按游戏进度勾选。勾选后收起对应的出发提醒，路线和收集记录不变。</div></PanelSectionRow>
    <PanelSectionRow>
      <DialogButton style={{...button,color:open===-1 ? mint : undefined}} onClick={()=>setOpen(open===-1 ? undefined : -1)}>
        <div>{open===-1 ? "收起常用指路" : "常用指路"}</div>
        <div style={{fontSize:12}}>晴雨、梦境、供奉、权能与密室</div>
      </DialogButton>
    </PanelSectionRow>
    {open===-1 && <Utilities guide={guide}/>}
    {notebooks.map(({name,items},i)=><div key={name}>
      <PanelSectionRow>
        <DialogButton style={{...button,color:open===i ? mint : undefined}} onClick={()=>setOpen(open===i ? undefined : i)}>
          <div>{name}</div>
          <div style={{fontSize:12}}>{open===i ? "收起" : "展开"} · 已记 {items.filter(t=>done.has(t.key)).length}/{items.length}</div>
        </DialogButton>
      </PanelSectionRow>
      {open===i && (items[0].key==="partHall" ? <Parts guide={guide}/> :
        items.map(item=><MemoItem key={item.key} guide={guide} item={item}/>))}
      {open===i && i===0 && <Camp guide={guide}/>}
    </div>)}
  </>;
}

// Unvisited points are the default, but retrying a pending point must be
// explicit. A source confirmation has no bearing on the player's inventory.
function Sources({guide}:{guide:Guide}) {
  const groups=guide.sumeruNeeds;
  const {confirmed,visited}=guide.settings.ledger;
  const id=guide.sumeruStop!.id;
  const stones=stoneSets.get(id);
  const [group,setGroup]=useState(()=>{
    const suggested=groups.findIndex(g=>g.suggested?.some(n=>!confirmed.includes(n) && !visited.includes(n)));
    return suggested>=0 ? suggested : Math.max(0,groups.findIndex(g=>g.ids.some(n=>!confirmed.includes(n))));
  });
  const [page,setPage]=useState(0);
  const [pin,setPin]=useState<number>();
  const options=groups.map(({name,ids,suggested},i)=>{
    const set=suggested ?? ids;
    return {data:i,label:name+(suggested ? " · 本组已记 " : " · 已核 ")+set.filter(n=>confirmed.includes(n)).length+"/"+set.length};
  });
  const current=groups[group] ?? groups[0];
  const main=guide.plan!.variants!.find(r=>r.id===SUMERU+":complete")!;
  const pages=sourcePages(current.ids,main.points,guide.sumeruStop!,confirmed,visited,!!obelisks[guide.sumeruStop!.id]);
  const range=pages[page] ?? pages[0];
  const available=range?.items ?? [];
  const selected=available.find(s=>s.data===pin) ?? available[0];
  const dest=selected && guide.fieldSource(selected.data,true);
  const target=dest?.route.points[dest.index];
  return <>
    {stones && <PanelSectionRow>
      <div style={text}>
        <div style={{color:mint}}>推荐六处 · 已记 {stones.filter(n=>confirmed.includes(n)).length}/6</div>
        在尖碑选「标记」，按缺的图案找。同纹可替代，已记的石头可能已经用掉。
      </div>
    </PanelSectionRow>}
    {groups.length>1 ? <PanelSectionRow>
      <DropdownItem label={stones ? "缺哪种图案" : "选择关联项"} layout="below" selectedOption={group} rgOptions={options}
        onChange={({data})=>{setGroup(data);setPage(0);setPin(undefined);}}/>
    </PanelSectionRow> :
      <PanelSectionRow><div style={{...text,color:mint}}>{options[0].label}</div></PanelSectionRow>}
    <PanelSectionRow><div style={text}>
      {stones && selected && <div>{selected.suggested ? "优先找本组推荐点。" : "这是其他同纹石，可按需补找。"}</div>}
      {current.tip}
      {!selected && <div>来源点均已确认。仍未解锁可回查，或核对任务和背包。</div>}
    </div></PanelSectionRow>
    {pages.length>1 && <PanelSectionRow>
      <DropdownItem label="候选范围" layout="below" selectedOption={range.data}
        rgOptions={pages.map(({data,label})=>({data,label}))}
        onChange={({data})=>{setPage(data);setPin(undefined);}}/>
    </PanelSectionRow>}
    {selected && available.length>1 && <PanelSectionRow>
      <DropdownItem label="去哪里找" layout="below" selectedOption={selected.data}
        rgOptions={available.map(({data,label,pending,suggested})=>({data,label:(pending ? "待核 · " : "")+(suggested ? "推荐 · " : "")+label}))}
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
    <CheckedSources key={group} guide={guide} kind={stones ? "同纹石" : "点"} ids={current.ids} preferred={current.suggested}/>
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
    <LocalTrip guide={guide}/>
    <GateActions guide={guide} key={point.id}/>
  </>;
}

function LocalTrip({guide}:{guide:Guide}) {
  const p=guide.sumeruStop!;
  const {sumeruDone,ledger}=guide.settings;
  const weather=stateTrip(p.id);
  if (weather) return <Directions guide={guide} tripKey={weather} hint="切换后可按原路返回这里"/>;
  if (p.id===29157) return <Directions guide={guide} tripKey="dream" hint="在梦境里种植，现实中回访"/>;
  if (p.chapter?.gate==="gurabad" || p.id===41931) return <Directions guide={guide} tripKey="gurabad"/>;
  const part=partSites.get(p.id);
  if (part && !sumeruDone.includes(part)) return <Directions guide={guide} tripKey={part} hint="顺路核对闪烁的零件"/>;
  if (p.name==="净光翎" || guide.route.id===SUMERU+":plumes") {
    const plumes=guide.plan?.variants?.find(v=>v.id===SUMERU+":plumes");
    const count=plumes?.points.filter(q=>ledger.confirmed.includes(q.id)).length ?? 0;
    if (count>=30 || guide.route.id===SUMERU+":plumes")
      return <Directions guide={guide} tripKey="pool" hint={"净光翎已记 "+count+"/36 · 供奉 30 枚可查漏"}/>;
  }
  return null;
}

function GateActions({guide}:{guide:Guide}) {
  const [open,setOpen]=useState<"sources"|"parts">();
  const point=guide.sumeruStop;
  if (!point || guide.finished || guide.progress.reviewing) return null;
  const gate=atGate(point);
  const {sumeruDone,ledger}=guide.settings;
  if (ledger.confirmed.includes(point.id) || ledger.visited.includes(point.id)) return null;
  const groups=guide.sumeruNeeds;
  const parts=gate?.key==="parts";
  const stoneSet=stoneSets.get(point.id);
  const visit=sumeruVisit(point.id);
  const later=visit && guide.nextAfterVisit;
  const batch=later && guide.stateBatch;
  const notes=!!(groups.length || (!parts && gate && !sumeruDone.includes(gate.key)) || point.id===campId);
  const surface=guide.checkpoint.via?.mode==="teleport" && guide.surfaceEntrance;
  if (!notes && !parts && !later && !surface) return null;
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
    {parts && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>setOpen(open==="parts" ? undefined : "parts")}>
        {open==="parts" ? "收起零件" : "查看五枚零件"} · 已记 {partTrips.filter(t=>sumeruDone.includes(t.key)).length}/5
      </DialogButton>
    </PanelSectionRow>}
    {notes && <PanelSectionRow>
      <DialogButton style={button} onClick={()=>setOpen(open==="sources" ? undefined : "sources")}>
        {open==="sources" ? "收起" : stoneSet ? "缺圣章石？按图案找" : groups.length ? "查看前置与来源" : "任务手记"}
        {stoneSet ? " · 已记 "+stoneSet.filter(id=>ledger.confirmed.includes(id)).length+"/6" :
          point.id===campId ? " · 已清 "+guide.settings.sumeruCamp+"/4 天" :
          groups.length===1 ? " · "+groups[0].name : gate ? " · "+gate.name : ""}
        {open!=="sources" && groups.length===1 && groups[0].ids.length>1 && <div style={{fontSize:12,color:mint}}>
          已核 {groups[0].ids.filter(id=>ledger.confirmed.includes(id)).length}/{groups[0].ids.length}
        </div>}
      </DialogButton>
    </PanelSectionRow>}
    {open==="parts" && parts && <>
      <Parts guide={guide}/>
      <MemoItem guide={guide} item={gate} inline/>
    </>}
    {open==="sources" && notes && <>
      {point.id===campId && <Camp guide={guide}/>}
      {gate && !parts && <MemoItem guide={guide} item={gate} inline/>}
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
      {groups.length>0 && <Sources guide={guide}/>}
    </>}
  </>;
}
