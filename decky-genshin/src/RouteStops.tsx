import { useMemo, useState } from "react";
import { DialogButton, DropdownItem, Navigation, PanelSectionRow } from "@decky/ui";
import type { Guide } from "./guide";
import { categoryNames, type Category, type Plan } from "./planner";
import { AtlasMap } from "./AtlasMap";
import { currentSections, pointLabel, sectionGroups, shortWalkMap, singleSections, walkName, type Section } from "./routeMenu";

const note={fontSize:14,lineHeight:"21px",width:"100%",color:"#cbdde8"};
const primary={width:"100%",fontSize:15,padding:"10px 5px",background:"#087562",color:"white"};

export function RouteMap({guide,done}:{guide:Guide;done:()=>void}) {
  const {index,collected,visited}=guide.progress;
  const {last,index:stage}=guide.checkpoint;
  const {regional:active,route,plan}=guide;
  const regional=useMemo(()=>active ?? shortWalkMap(route,plan),[active,route,plan]);
  const [choice,select]=useState(index);
  const preview=choice!==index;
  const totals=useMemo(()=>{
    if (!regional || !guide.guided && guide.plan?.kind!=="mixed") return "";
    const counts:Record<Category,number>={chest:0,oculus:0,puzzle:0,extra:0};
    for (const p of regional.points) counts[p.category]++;
    return (Object.keys(counts) as Category[]).filter(k=>counts[k]).map(k=>categoryNames[k]+" "+counts[k]).join(" · ");
  },[regional,guide]);
  return <>
    {!regional && <PanelSectionRow><div style={note}>这条路线暂无简图，可在「分段跳转」查看路点。</div></PanelSectionRow>}
    {regional && <>
      <PanelSectionRow>
        <AtlasMap route={regional} index={choice} collected={collected} visited={visited}
          online={guide.settings.online} fix={guide.position} heading={guide.heading} stage={preview ? 0 : stage}
          bookmark={last?.x!==undefined && last.y!==undefined ? {x:last.x,y:last.y} : undefined}
          preview={preview} onSelect={select} />
      </PanelSectionRow>
      {preview ? <>
        <PanelSectionRow><div style={note}>
          预览 · {pointLabel(regional.points[choice],choice)} · {regional.points[choice].name}
        </div></PanelSectionRow>
        <PanelSectionRow><DialogButton style={primary} onClick={()=>{guide.move(choice);done();}}>跳到这里</DialogButton></PanelSectionRow>
        <PanelSectionRow><DialogButton onClick={()=>select(index)}>看回当前点</DialogButton></PanelSectionRow>
      </> : <PanelSectionRow><div style={note}>
        点地图可预览路点。{totals && <div>{totals}</div>}
      </div></PanelSectionRow>}
    </>}
    <PanelSectionRow><DialogButton onClick={()=>Navigation.NavigateToExternalWeb(
      "https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/"+(guide.route.mapId ?? 2)
    )}>打开米游社大地图</DialogButton></PanelSectionRow>
  </>;
}

// Both the chapter picker and the jump picker let the player look around
// freely. Only the button at the bottom applies the selected destination.
function Chapters({sections,selected,select,counts}:{
  sections:Section[];selected:number;select:(index:number)=>void;counts:(index:number)=>string;
}) {
  const groups=useMemo(()=>sectionGroups(sections),[sections]);
  const group=groups.findIndex(g=>g.items.includes(selected));
  if (sections.length<2) return null;
  return <>
    {groups.length>1 && <PanelSectionRow><DropdownItem label="范围" layout="below" selectedOption={group}
      rgOptions={groups.map((g,data)=>({data,label:g.label}))}
      onChange={({data})=>select(groups[data].items[0])}/></PanelSectionRow>}
    <PanelSectionRow><DropdownItem label="选择分段" layout="below" selectedOption={selected}
      rgOptions={groups[group].items.map(data=>({data,label:sections[data].label+" · "+counts(data)}))}
      onChange={({data})=>select(data)}/></PanelSectionRow>
  </>;
}

export function SingleSection({guide,plan,seen,pick}:{
  guide:Guide;plan:Plan;seen:Set<number>;pick:(id:string)=>void;
}) {
  const sections=useMemo(()=>singleSections(plan,seen),[plan,seen]);
  const here=guide.route.points[guide.progress.index];
  // The same pin can appear in several episodes. Prefer the exact episode.
  const episode=guide.regional?.points[guide.progress.index].sectionId;
  const initial=useMemo(()=>{
    const selected=plan.sections.findIndex(r=>r.id===guide.route.id);
    if (selected>=0) return selected;
    const chapter=plan.sections.findIndex(r=>r.id===episode);
    return chapter>=0 ? chapter : Math.max(0,plan.sections.findIndex(r=>r.points.some(p=>p.id===here.id)));
  },[plan,guide.route.id,episode,here.id]);
  const [index,setIndex]=useState(initial);
  const section=plan.sections[index];
  const counts=(i:number)=>sections[i].reached+"/"+plan.sections[i].points.length;
  return <>
    <PanelSectionRow><div style={note}>只跑选中的一段，单独保留断点。已收和待核与其他路线共用。</div></PanelSectionRow>
    <Chapters sections={sections} selected={index} select={setIndex} counts={counts}/>
    <PanelSectionRow><div style={note}>
      <div style={{color:"#9eead9"}}>{section.area} · 已到 {counts(index)}</div>
      起点 · {section.start.name}
    </div></PanelSectionRow>
    <PanelSectionRow><DialogButton style={primary} onClick={()=>pick(section.id)}>只跑这一段</DialogButton></PanelSectionRow>
  </>;
}

export function JumpPicker({guide,seen,reset,done}:{
  guide:Guide;seen:Set<number>;reset:()=>void;done:()=>void;
}) {
  const {route,regional,plan}=guide;
  const {index,collected,visited}=guide.progress;
  const sections=useMemo(()=>currentSections(route,regional,seen,plan),[route,regional,seen,plan]);
  const [choice,setChoice]=useState(index);
  const current=sections.findIndex(s=>s.indices.includes(choice));
  const section=sections[current];
  const state=(i:number)=>collected.includes(route.points[i].id) ? (regional?.points[i].script?.field==="check" ? "已核" : "已收") :
    visited.includes(route.points[i].id) ? "待核" : "未到";
  const label=(i:number)=>pointLabel(regional?.points[i] ?? route.points[i],i);
  return <>
    <PanelSectionRow><div style={note}>{walkName(plan,route)} · 当前 {label(index)}</div></PanelSectionRow>
    <Chapters sections={sections} selected={current} counts={i=>sections[i].reached+"/"+sections[i].indices.length}
      select={i=>setChoice(sections[i].next ?? sections[i].indices[0])}/>
    <PanelSectionRow><DropdownItem label="本段路点" layout="below" selectedOption={choice}
      rgOptions={section.indices.map(data=>({data,label:label(data)+" · "+route.points[data].name+" · "+state(data)}))}
      onChange={({data})=>setChoice(data)}/></PanelSectionRow>
    <PanelSectionRow><div style={note}>
      <div style={{color:"#a5efde"}}>{section.label}</div>
      {label(choice)} · {route.points[choice].name} · {state(choice)}
    </div></PanelSectionRow>
    <PanelSectionRow><DialogButton style={primary} onClick={()=>{if(choice!==index) guide.move(choice);done();}}>
      {choice===index ? "返回跟跑" : "跳到这里"}
    </DialogButton></PanelSectionRow>
    <PanelSectionRow><DialogButton className="ld-route" style={{marginTop:16,fontSize:14}} onClick={reset}>
      <span data-destination="reset">重置本线进度…</span>
    </DialogButton></PanelSectionRow>
  </>;
}
