import { useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
import { DialogButton, Focusable, PanelSectionRow } from "@decky/ui";
import { FaChevronLeft, FaChevronRight, FaHistory, FaMapMarkedAlt, FaRoute } from "react-icons/fa";
import type { Guide } from "./guide";
import type { Route } from "./routes";
import type { Plan } from "./planner";
import { nextReward } from "./courses";
import { LIYUE, TOUR, VIDEO, COMPLETE, GEO } from "./liyueTour";
import { CARP, CHECK, LOST, SHRINES, STONES, SURFACE } from "./liyueField";
import { MINE } from "./mineRoutes";
import { INAZUMA, ENKANOMIYA, SUMERU, supportsSwitch } from "./smartRoute";
import { SmartRoutes } from "./SmartRoutes";
import { InazumaNotes } from "./InazumaPanel";
import { visitAt } from "./inazumaVisits";
import { sumeruVisit } from "./sumeruProgress";
import { LiyueNotes } from "./LiyuePanel";
import { JumpPicker, RouteMap, SingleSection } from "./RouteStops";
import { SumeruNotes } from "./SumeruPanel";
import { ReturnList } from "./FieldPanel";
import { regionOf, sumeruGroups, walkName, type SumeruGroup, type RoutePage } from "./routeMenu";

const ink="#f6fbff", muted="#c4d5e0", mint="#9ef1d9";
const text={width:"100%",color:muted,fontSize:14,lineHeight:"20px"};
const row={display:"flex",alignItems:"center",gap:6,width:"100%"};
const spread={...row,justifyContent:"space-between"};
const base={...text,color:ink,padding:"9px 11px",height:"auto",minHeight:40,minWidth:0,
  fontSize:15,whiteSpace:"normal",overflowWrap:"anywhere",textAlign:"left",borderRadius:6,
  background:"#314556",boxShadow:"none",fontVariantNumeric:"tabular-nums"} as const;
const current={background:"#134d4d",boxShadow:"inset 0 0 0 1px #57c9ae"};
const secondary={fontSize:13,lineHeight:"19px",fontWeight:400,color:muted};
const tag={...secondary,color:mint,flexShrink:0};
const keyOf=(page:RoutePage)=>page.kind+("plan" in page ? page.plan.id : "")+(page.kind==="specialGroup" ? page.group.title : "");

function Note({children}:{children:ReactNode}) {
  return <PanelSectionRow><div style={text}>{children}</div></PanelSectionRow>;
}

function Label({children}:{children:ReactNode}) {
  return <div style={{...row,...secondary,fontWeight:600,margin:"6px 0 1px"}}>
    {children}<span style={{height:1,background:"#455967",flex:1}}/>
  </div>;
}

function Item({title,hint,meta,link,selected,click}:{
  title:string;hint?:string;meta?:string;link?:RoutePage;selected?:boolean;click:()=>void;
}) {
  return <DialogButton className="ld-route" style={{...base,...(selected && current)}} onClick={click}>
    <div data-destination={link && keyOf(link)}>
      <div style={spread}>
        <span style={{fontWeight:600}}>{title}</span>
        {selected ? <span style={tag}>当前</span> : link ?
          <FaChevronRight size={12} color={muted}/> : meta && <span style={tag}>{meta}</span>}
      </div>
      {hint && <div style={{...secondary,marginTop:3,color:selected ? "#cdf0ea" : muted}}>{hint}</div>}
    </div>
  </DialogButton>;
}

function Current({guide,done}:{guide:Guide;done:()=>void}) {
  const {route,regional,plan}=guide;
  const {collected,visited,index}=guide.progress;
  const point=regional?.points[index];
  const total=route.points.length;
  const name=point?.chapter?.name ?? route.points[index].name;
  const target=point?.script ? (visited.includes(point.id) ? point.script : nextReward(point.script,guide.checkpoint.index)).no : "第 "+(index+1)+" 点";
  return <DialogButton className="ld-route" style={{...base,...current,padding:"12px 13px"}} preferredFocus onClick={done}>
    <div style={spread}>
      <span style={{...secondary,color:mint}}>{plan?.nation} · {walkName(plan,route)}</span>
      {guide.inCopy && <span style={{...tag,color:"#ffe09c"}}>副本</span>}
    </div>
    <div style={{fontSize:17,fontWeight:600,lineHeight:"24px",margin:"4px 0 9px"}}>{name} · {target}</div>
    <div style={{display:"flex",height:4,borderRadius:3,background:"#427071",overflow:"hidden"}}>
      <span style={{width:(100*collected.length/total)+"%",background:"#73ebcb"}}/>
      <span style={{width:(100*visited.length/total)+"%",background:"#f8cb7c"}}/>
    </div>
    <div style={{...spread,marginTop:7,flexWrap:"wrap",rowGap:0}}>
      <span style={{...secondary,color:"#ddf3ef"}}>{guide.confirmedLabel} · 待核 {visited.length}</span>
      <span style={tag}>返回跟跑 <FaChevronRight size={10}/></span>
    </div>
  </DialogButton>;
}

type Nav={guide:Guide;push:(page:RoutePage)=>void;done:()=>void};

function Home({guide,push,done}:Nav) {
  const regions=guide.plans.filter(p=>p.kind==="guided" && p.id!==MINE);
  const active=regionOf(guide.plan);
  const shortcuts=[
    {kind:"jump",title:"分段跳转",Icon:FaRoute},
    {kind:"recent",title:"最近断点",Icon:FaHistory},
    {kind:"map",title:"路线地图",Icon:FaMapMarkedAlt},
  ] as const;
  return <Stack>
    <Current guide={guide} done={done}/>
    <Focusable flow-children="row" style={row}>
      {shortcuts.map(({kind,title,Icon})=>
        <DialogButton className="ld-route" key={kind} style={{...base,flex:1,textAlign:"center",padding:"9px 0 7px"}}
          onClick={()=>push({kind})}>
          <div data-destination={kind}><Icon color={mint} size={17}/></div>
          <div style={{fontSize:14}}>{title}</div>
        </DialogButton>)}
    </Focusable>
    <Label>选择地区</Label>
    {regions.map((plan,i)=>i%3===0 && <Focusable key={plan.id} flow-children="row" style={row}>
      {regions.slice(i,i+3).map(p=><DialogButton className="ld-route" key={p.id}
        style={{...base,flex:1,textAlign:"center",padding:"10px 0",...(p.id===active && current)}}
        onClick={()=>push({kind:"region",plan:p})}>
        <span data-destination={"region"+p.id}>{p.nation}</span>
      </DialogButton>)}
    </Focusable>)}
    {guide.hasCopy && <Item title={guide.inCopy ? "智能换线 · 补收或切回原档" : "智能换线 · 继续副本"}
      link={{kind:"smart",source:guide.copySource}} click={()=>push({kind:"smart",source:guide.copySource})}/>}
  </Stack>;
}

function Stack({children}:{children:ReactNode}) {
  return <PanelSectionRow>
    <Focusable flow-children="column" style={{display:"flex",flexDirection:"column",gap:7,width:"100%",minWidth:0}}>
      {children}
    </Focusable>
  </PanelSectionRow>;
}

function Choices({guide,push,plan,kind,pick,seen,group}:Pick<Nav,"guide"|"push">&{
  plan:Plan;kind:RoutePage["kind"];group?:SumeruGroup;pick:(id:string)=>void;seen:Set<number>;
}) {
  const {id,all,variants=[]}=plan;
  const liyue=id===LIYUE, islands=id===INAZUMA, depths=id===ENKANOMIYA, sumeru=id===SUMERU;
  const variant=(key:string)=>variants.find(r=>r.id===key);
  const main=variant(id+":complete") ?? all;
  const reached=(r:Route)=>r.points.reduce((sum,p)=>sum+Number(seen.has(p.id)),0);
  const walk=(r:Route,title=r.area,hint?:string)=>{
    const count=reached(r);
    const meta=count ? "已到 "+count+"/"+r.points.length : r.points.length+" 点";
    return <Item key={r.id} title={title} hint={hint} meta={meta} selected={guide.route.id===r.id} click={()=>pick(r.id)}/>;
  };
  const link=(page:RoutePage,title:string,hint?:string)=>
    <Item key={keyOf(page)} title={title} hint={hint} link={page} click={()=>push(page)}/>;
  const single=plan.sections.length>0 && link({kind:"sections",plan},"只跑一段",
    plan.kind==="guided" ? "按攻略分集选一段，单独记断点" : "按地名和传送点选一段");
  const maps=link({kind:"maps",plan},"按地图选线","全境、宝箱、解谜等地图路线");
  if (kind==="byType") return <Stack>
    {walk(all,"全境连跑","按地标和距离规划")}
    {single}
    {guide.walksFor(plan).map(r=>walk(r,r.area,"精选短线"))}
  </Stack>;
  if (kind==="maps") return <Stack>
    <div style={text}>按地标和距离规划。选好类型后，可跑全境或只跑一段。</div>
    {guide.plans.filter(p=>p.nation===plan.nation && p.kind!=="guided")
      .sort((a,b)=>Number(b.kind==="mixed")-Number(a.kind==="mixed"))
      .map(p=>link({kind:"byType",plan:p},p.label,p.all.points.length+" 个点 · "+p.sections.length+" 段"))}
  </Stack>;
  if (kind==="zones") return <Stack>
    <div style={text}>四区各自保留断点，与连跑共用收集记录。</div>
    {variants.filter(r=>r.id.startsWith(id+":zone:")).map(r=>walk(r))}
  </Stack>;
  if (kind==="specialGroup" && group) return <Stack>
    <div style={text}>{group.keys.includes("rocks") ? "两条藏物箱路线均独立于四区连跑。" : "与四区连跑共用收集记录，已确认的点会跳过。"}</div>
    {group.keys.map(k=>walk(variant(id+":"+k)!))}
  </Stack>;
  if (kind==="special" && sumeru) return <Stack>
    {sumeruGroups.map(group=>link({kind:"specialGroup",plan,group},group.title,group.hint))}
  </Stack>;
  if (kind==="islands") return <Stack>
    <div style={text}>只跑选中的岛。各岛单独记断点，与六岛连跑共用收集记录。</div>
    {variants.filter(r=>r.id.startsWith(id+":island:")).map(r=>walk(r))}
  </Stack>;
  if (kind==="special") {
    const targets=liyue ? [GEO,CARP,SHRINES,LOST,CHECK].map(k=>variant(k)!) :
      variants.filter(r=>r!==main && !r.id.startsWith(id+":island:") && r.id!==id+":added");
    return <Stack>
      <div style={text}>{liyue ? "机关核对单独跑，其他项目已包含在地表全收里。" :
        "木匣单独跑，其他项目已包含在六岛连跑里。"}</div>
      {targets.map(r=>walk(r))}
    </Stack>;
  }
  const old=walk(all,"旧版连跑",liyue ? "沿用原来的顺序和断点" : "沿用原片顺序，保留旧断点");
  if (kind==="other") return <Stack>
    {liyue ? <>
      {walk(variant(TOUR)!,"顺路收集","沿途穿插神瞳和玉帛")}
      {walk(variant(VIDEO)!,"原片顺序","对照攻略视频逐集跑")}
    </> : old}
    {guide.inCopy && guide.copySource===id && walk(variant(id+":added")!,"只跑新增")}
    {single}
    {maps}
  </Stack>;
  if (id===MINE) return <Stack>
    <Label>层岩地表</Label>
    {guide.plans.find(p=>p.id===LIYUE)?.variants?.filter(v=>v.id===SURFACE || v.id===STONES).map(v=>walk(v))}
    <Label>地下矿区</Label>
    <div style={text}>完成「巧瞒七星解磐键」，进入地下后再选。上下层重叠，注意核对高度。</div>
    {walk(all,"矿区连跑","含晶石、原矿、宝箱和解谜")}
    {variants.map(r=>walk(r))}
    {maps}
  </Stack>;
  if (!supportsSwitch(id)) return <Stack>
    {walk(all,"攻略连跑","按影月月攻略顺序一直跑")}
    {single}
    {maps}
  </Stack>;
  const returns=(islands || depths || sumeru) ? guide.returnsFor(id) : [];
  const mine=guide.plans.find(p=>p.id===MINE);
  const hasOld=guide.settings.ledger.cursor[id] || (!guide.settings.ledger.cursor[main.id] &&
    !variants.some(v=>guide.settings.ledger.cursor[v.id]) && reached(all)>0);
  const started=guide.settings.ledger.cursor[main.id] || reached(main)>0;
  return <Stack>
    {depths && <div style={text}>先做「止水之潘」。建议带七颗珊瑚真珠，在八重堂买《常世国龙蛇传》。</div>}
    {liyue ? walk(variant(COMPLETE)!,"地表全收","含神瞳、沉玉谷和层岩地表") :
      sumeru ? walk(main,"四区连跑",started ? "从雨林到苍漠囿土，按进度续跑" : "从化城郭出发，先开七天神像") :
      islands ? walk(main,"六岛连跑",started ? "鸣神岛至鹤观，按进度续跑" : "从离岛开始，先点亮七天神像") :
      walk(main,"渊下宫连跑",started ? "含键纹，封锁点另跑" : "从蛇肠之路开始，含键纹")}
    {liyue && old}
    {sumeru && link({kind:"zones",plan},"只跑一个区","雨林、大赤沙海、千壑沙地、苍漠囿土")}
    {islands && link({kind:"islands",plan},"只跑一座岛","鸣神岛、神无冢等六岛")}
    {depths ? <>
      {walk(variant(id+":keys")!,"键纹","只找散落的五种键纹")}
      {walk(variant(id+":seals")!,"键纹封锁点","使用键纹解封，按昼夜分组")}
    </> : link({kind:"special",plan},"专项补收",liyue ? "岩神瞳、苍灵鲤、地灵龛等" :
      sumeru ? "草神瞳、兰那罗、圣章石、净光翎等" : "雷神瞳、奇馈宝箱、木匣等")}
    {liyue && mine && link({kind:"region",plan:mine},"层岩巨渊","地表、老石、地下矿区")}
    {link({kind:"other",plan},"其他跑法",liyue ? "顺路收集、原片、单段、地图" : "旧版连跑、单段、地图")}
    <Label>进度与手记</Label>
    {returns.length>0 && link({kind:"returns",plan},"暂缓与回访 · "+returns.length+" 处",
      returns[0].point.chapter?.name+" · "+returns[0].point.script?.no)}
    {link({kind:"notes",plan},"任务与道具",liyue ? "靖世九柱、沉玉谷、千年千岩" :
      sumeru ? "森林书、赤沙石板、镇灵、斯露莎" :
      depths ? "前置任务、五本书、沿途道具" : "前置任务、跨日回访、沿途道具")}
    {!guide.hasCopy && hasOld && link({kind:"smart",source:id},"智能换线","预览旧版进度，保留原存档")}
  </Stack>;
}

function heading(page:RoutePage) {
  switch (page.kind) {
    case "region": return page.plan.id===MINE ? "层岩巨渊" : page.plan.nation;
    case "byType": return page.plan.label;
    case "special": return page.plan.nation+" · 专项补收";
    case "maps": return page.plan.nation+" · 地图路线";
    case "other": return page.plan.nation+" · 其他跑法";
    case "notes": return page.plan.nation+" · 任务与道具";
    case "returns": return page.plan.nation+" · 暂缓与回访";
    case "sections": return page.plan.nation+" · 只跑一段";
    case "islands": return "稻妻 · 选择岛屿";
    case "zones": return "须弥 · 选择分区";
    case "specialGroup": return page.group.title+" · 补收";
    case "recent": return "最近断点";
    case "jump": return "分段跳转";
    case "map": return "路线地图";
    case "smart": return "智能换线";
    case "reset": return "重置本线进度";
  }
}

export function RoutePicker({guide,path,push,back,done}:Nav&{path:RoutePage[];back:()=>void}) {
  const page=path[path.length-1];
  const ledger=guide.settings.ledger;
  const seen=useMemo(()=>new Set([...ledger.confirmed,...ledger.visited]),[ledger]);
  const container=useRef<HTMLDivElement>(null);
  const previous=useRef(path);
  // Steam tracks focus per button. On B, return to the row that opened
  // this page instead of falling back to the top of the quick access menu.
  useLayoutEffect(()=>{
    const old=previous.current;
    previous.current=path;
    const root=container.current;
    if (!root || path===old) return;
    const from=old.length>path.length ? old[old.length-1] : undefined;
    const entry=from && Array.from(root.querySelectorAll<HTMLElement>("[data-destination]"))
      .find(el=>el.dataset.destination===keyOf(from));
    const button=entry?.closest<HTMLElement>(".ld-route") ?? root.querySelector<HTMLElement>(".ld-route");
    button?.focus({preventScroll:true});
    button?.scrollIntoView({block:"nearest"});
  },[path]);
  const pick=(id:string)=>{
    if (id!==guide.route.id) guide.configure({route:id});
    done();
  };
  const content=()=>{
    if (!page) return <Home guide={guide} push={push} done={done}/>;
    switch(page.kind) {
      case "smart": return <SmartRoutes guide={guide} source={page.source} done={done} cancel={back}/>;
      case "recent": {
        const items=guide.bookmarks;
        if (!items.length) return <Note>还没有攻略断点。跟跑时会自动保留最近十个步骤。</Note>;
        return <Stack>
          {items.map(({label,mark},i)=><Item key={i} title={label} hint={i===0 ? "最近保存" : undefined}
            click={()=>{guide.restoreBookmark(mark);done();}}/>)}
        </Stack>;
      }
      case "returns": return <Stack>
        <div style={text}>选中后回到当时的路线，从锚点重新指路。已收和待核不变。</div>
        <ReturnList rows={guide.returnsFor(page.plan.id)} render={({mark,route,point})=>{
          const visit=visitAt(point.id);
          const label=sumeruVisit(point.id)?.name ?? (visit && !visit.reminderOnly ? visit.name : undefined);
          const name=label ?? point.chapter!.name;
          const subtitle=label ? point.chapter!.name : route.area;
          return <Item key={mark.route+"/"+mark.id} title={name}
            hint={subtitle+" · "+point.script!.no}
            click={()=>{guide.returnToField(mark,{planId:page.plan.id});done();}}/>;
        }}/>
      </Stack>;
      case "map": return <RouteMap guide={guide} done={done}/>;
      case "jump": return <JumpPicker guide={guide} seen={seen} reset={()=>push({kind:"reset"})} done={done}/>;
      case "reset": return <Stack>
        <div style={{...text,color:"#ffda90"}}>清除「{guide.route.area}」的断点、已收和待核？其他路线里相同点位的标记也会清除。</div>
        <Item title="取消，保留进度" click={back}/>
        <Item title="确认清除" click={()=>{guide.move("reset");done();}}/>
      </Stack>;
      case "sections": return <SingleSection guide={guide} plan={page.plan} pick={pick} seen={seen}/>;
      case "notes": return page.plan.id===LIYUE ? <LiyueNotes guide={guide}/> :
        page.plan.id===SUMERU ? <SumeruNotes guide={guide}/> :
        <InazumaNotes guide={guide} depths={page.plan.id===ENKANOMIYA}/>;
      default: return <Choices guide={guide} push={push} plan={page.plan} kind={page.kind} pick={pick} seen={seen}
        group={page.kind==="specialGroup" ? page.group : undefined}/>;
    }
  };
  return <div ref={container} style={{width:"100%",minWidth:0}}>
    <style>{".ld-route:hover{filter:brightness(1.16)} .ld-route:focus-visible,.ld-route.gpfocus{outline:2px solid #f1fbff;outline-offset:1px}"}</style>
    {page && <PanelSectionRow>
      <DialogButton className="ld-route" style={{...base,padding:"8px 5px",background:"transparent"}}
        onClick={back} onOKActionDescription="返回上一级">
        <div style={row}>
          <span style={{...tag,marginRight:4}}><FaChevronLeft size={11}/> 返回</span>
          <span style={{fontSize:16,fontWeight:600}}>{heading(page)}</span>
        </div>
      </DialogButton>
    </PanelSectionRow>}
    {content()}
  </div>;
}
