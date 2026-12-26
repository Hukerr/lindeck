import { useEffect, useRef, useState } from "react";
import { DialogButton, DropdownItem, Focusable, Navigation, TextField } from "@decky/ui";
import type { Guide } from "./guide";
import { matchesRoute } from "./questLinks";
import { library, search, references, title, details, stepNumber, sameQuest, pinLength, type Entry, type Library, type Reading, type QuestPin } from "./quests";

const text={fontSize:13,lineHeight:"19px",color:"#c9d9e6",overflowWrap:"anywhere" as const};
const card={...text,background:"#102532",borderRadius:7,padding:11,margin:"8px 0 6px"};
const label={fontSize:16,lineHeight:"22px",fontWeight:600,color:"#f6f9fc"};
const action={fontSize:14,width:"100%",whiteSpace:"normal" as const,minWidth:0,padding:"9px 5px",marginTop:6};
const primary={...action,background:"#087562",color:"#fff"};
const row={display:"flex",gap:6,width:"100%"};
const half={...action,flex:1};
const alert={color:"#ffd898",margin:"5px 0"};
const accent={color:"#8ce8d4"};
const meta=(r:Partial<Entry>)=>[r.area,r.kind,r.chapter!==r.name?r.chapter:"",r.part].filter(Boolean).join(" · ");

function hasEntry(r?:Reading):r is Reading & Entry {
  return !!(r?.name && r.kind && r.steps);
}

function PickStep({item,active,launch}:{item:Entry;active?:number;launch:(pin:QuestPin)=>void}) {
  const steps=item.steps;
  const [step,setStep]=useState(active!=null && active>=0 && active<steps.length ? active : steps.length ? 0 : -1);
  const start=(follow:boolean)=>launch({entry:item,step,follow});
  const tip=item.tips?.[step] || item.actions?.[step];
  return <div style={{...card,marginBottom:10}}>
    <div style={accent}>{meta(item)}</div>
    <div style={label}>{item.name}</div>
    {item.choice && <div style={accent}>{item.choice}</div>}
    {item.kind==="活动" && <div style={alert}>往期活动可能已结束。</div>}
    {step>=0 ? <>
      {steps.length>1 && <DropdownItem label="从哪一步开始" layout="below" selectedOption={step}
        rgOptions={steps.map((s,data)=>({data,label:(data+1)+". "+s}))} onChange={({data})=>setStep(data)}/>}
      <div style={{fontSize:15,color:"#fff",marginTop:6}}>{step+1}. {steps[step]}</div>
      {tip && <div style={alert}>{tip}</div>}
      <DialogButton style={primary} onClick={()=>start(false)}>从这一步开始 · 手动翻步</DialogButton>
      <DialogButton style={action} onClick={()=>start(true)}>只自动跟这条</DialogButton>
      <div style={{marginTop:7}}>手动翻步不读画面。自动跟随会在本机识别，认不准时停在原步骤。</div>
    </> : <>
      <div style={{marginTop:6}}>{item.lead || item.start || (item.kind==="邀约" ?
        "对话选项决定结局，可在下方查看邀约分支。" : "这条记录暂时没有分步目标。")}</div>
      <DialogButton style={primary} onClick={()=>start(false)}>固定任务提示</DialogButton>
      <div style={{marginTop:6}}>仅显示资料提示，不读画面。</div>
    </>}
  </div>;
}

function guideLabel(item:Entry) {
  if (!item.paths?.length) return item.steps.length ? item.steps.length+" 步" : "线索";
  if (item.paths.length>1) return item.paths.length+(item.kind==="邀约"?" 个结局":" 条分支");
  return item.paths[0].steps.length===1 ? "到场提示" : "攻略 "+item.paths[0].steps.length+" 步";
}

function LocalGuide({item,active,selected,launch}:{item:Entry;active?:number;selected?:number;
  launch?:(pin:QuestPin)=>void}) {
  const paths=item.paths!;
  const [path,setPath]=useState(selected ?? item.matchPath ?? 0);
  const [step,setStep]=useState(selected!=null && active!=null && active>=0 ? active : 0);
  const route=paths[path], choices=route.steps;
  const hangout=item.kind==="邀约";
  return <>
    {paths.length>1 && <>
      <DropdownItem label={hangout?"想达成的结局":"当前分支"} layout="below" selectedOption={path}
        rgOptions={paths.map((p,data)=>({data,label:p.label!}))}
        onChange={({data})=>{setPath(data);setStep(0);}}/>
      {hangout && <div style={{marginTop:5}}>首次解锁需两把传说钥匙。重玩可从最近的分岔开始。</div>}
    </>}
    {item.kind==="旅闻" && <div style={alert}>开放时间和人物是否在场以游戏为准。</div>}
    <div style={{...accent,marginTop:10}}>{route.label || (choices.length>1?"行动步骤":"现场提示")}</div>
    {choices.map(([heading,note],n)=>{
      const here=launch && step===n;
      const style={borderLeft:"2px solid "+(here?"#72ebce":"#405768"),padding:"6px 9px",
        marginTop:7,background:here?"#153e45":"#172f40",borderRadius:3};
      const body=<><div style={{color:here?"#8ce8d4":"#f3f7fa",fontWeight:600}}>
        {choices.length>1 && (n+1)+". "}{heading}</div>
        <div style={{...text,marginTop:3}}>{note}</div></>;
      return launch && choices.length>1 ?
        <DialogButton key={n} style={{...action,...style,textAlign:"left",height:"auto"}}
          onClick={()=>setStep(n)}>{body}</DialogButton> : <div key={n} style={style}>{body}</div>;
    })}
    {launch && <>
      <DialogButton style={primary} onClick={()=>launch({entry:item,path,step,follow:false})}>
        {choices.length>1?"从第 "+(step+1)+" 步开始 · 手动翻步":"固定现场提示"}</DialogButton>
      <div style={{marginTop:6}}>{choices.length>1?"点上方任一步更换起点。":""}仅显示攻略，不读取画面。</div>
    </>}
  </>;
}

function Walk({entry,active,guide,picker=false,selected,launch}:{entry:Entry;active?:number;guide:Guide;
  picker?:boolean;selected?:number;launch?:(pin:QuestPin)=>void}) {
  const [start,setStart]=useState(Math.max(0,(active??0)-1));
  const steps=entry.steps??[], links=references(entry);
  const [failed,setFailed]=useState(false);
  function browse(url:string) {
    // Do not scan an external browser or treat it as game progress.
    guide.endQuest();
    try { Navigation.NavigateToExternalWeb(url); }
    catch { setFailed(true); }
  }
  return <>
    <div style={card}>
      {!picker && <><div style={accent}>{meta(entry)}</div>
        <div style={label}>{entry.name}</div></>}
      {entry.before && <div style={{marginTop:5}}>前置 · {entry.before}</div>}
      {entry.start && <div>接取 · {entry.start}</div>}
      {entry.npc && entry.npc!==entry.start && <div>起点人物或地点 · {entry.npc}</div>}
      {!picker && entry.kind==="活动" && <div style={alert}>包含往期活动，能否接取以游戏内开放时间为准。</div>}
      {entry.paths?.length ?
        <LocalGuide item={entry} active={active} selected={selected} launch={launch}/> :
        steps.length>0 ? <>
        <div style={{margin:"10px 0 4px",...accent}}>流程参考 · 共 {steps.length} 项</div>
        {steps.slice(start,start+6).map((step,i)=>{
          const n=start+i, here=n===active;
          return <div key={n} style={{borderLeft:"2px solid "+(here?"#72ebce":"#405768"),marginBottom:8,paddingLeft:7}}>
            <div style={{color:here?"#7df7d7":"#f2f7fb"}}>{here?"当前 · ":""}{n+1}. {step}</div>
            {entry.tips?.[n] && <div style={alert}>{entry.tips[n]}</div>}
          </div>;
        })}
        {(start>0 || start+6<steps.length) && <Focusable flow-children="row" style={row}>
          <DialogButton disabled={start===0} style={half} onClick={()=>setStart(Math.max(0,start-6))}>前几步</DialogButton>
          <DialogButton disabled={start+6>=steps.length} style={half} onClick={()=>setStart(start+6)}>后几步</DialogButton>
        </Focusable>}
        <div>分支和并行目标以游戏左侧为准。</div>
      </> : <>
        {!picker && entry.lead && <div style={{marginTop:8,color:"#ffdfa6"}}>{entry.lead}</div>}
        <div style={{marginTop:6}}>{entry.kind==="邀约" ? "不同对话选项会进入不同结局。下方可查各条分支。" :
          entry.kind==="旅闻" ? "旅闻受开放进度和时间影响。到附近时先看人物是否出现。" :
          "没有持续追踪文字时无法自动切步。下方可查详细攻略。"}</div>
      </>}
      {entry.after && <div style={{marginTop:6}}>后续 · {entry.after}</div>}
      {!links.length && <div>目标文字来自 Project Amber 公开任务目录。</div>}
    </div>
    {links.length>0 && <div style={text}>
      {guide.quest ? "打开来源会停止任务指引，返回游戏后可重新开启。" : "下列来源会在 Steam 网页中打开。"}
      {links.map(([name,url])=><DialogButton key={name} style={action} onClick={()=>browse(url)}>{name} ↗</DialogButton>)}
      {failed && <div style={alert}>Steam 网页暂时打不开，仍可查看本地步骤。</div>}
    </div>}
  </>;
}

function Current({r}:{r:Reading}) {
  const step=stepNumber(r);
  return <div style={card}>
    <div style={accent}>{r.state==="active" ? [r.fixed==="手动"?"手动翻步":r.fixed?"只跟这条":"自动识别",r.kind,step].filter(Boolean).join(" · ") : "自动识别"}</div>
    <div style={label}>{title(r)}</div>
    {r.chapter && r.chapter!==r.name && <div>{r.chapter}</div>}
    {r.path?.label && <div style={accent}>{r.kind==="邀约"?"结局":"分支"} · {r.path.label}</div>}
    {r.target && <div style={{fontSize:15,color:"#fff",marginTop:7}}>{r.target}</div>}
    {details(r) && <div style={{...alert,fontSize:16}}>{details(r)}</div>}
    {(r.instruction || !r.fixed) && <div style={{marginTop:6}}>{r.instruction || "收起侧栏，保持游戏左侧的目标文字可见。没有提示时，打开游戏里当前追踪的任务详情，停留两秒再返回。"}</div>}
    {r.state==="ambiguous" && r.target && <div style={alert}>多个任务有这一步。先显示通用做法，看到新线索后再确认任务名。</div>}
  </div>;
}

export function QuestPanel({guide,back,resume,linked}:{guide:Guide;back:()=>void;resume:()=>void;linked:boolean}) {
  const stop=guide.questStop;
  const key=stop?.terms.join("|") || "";
  const [info,setInfo]=useState<Library>();
  const [problem,setProblem]=useState("");
  const [pending,setPending]=useState(true);
  const [catalog,setCatalog]=useState<"manual"|"read"|"route"|undefined>(linked && key ? "route" : undefined);
  const related=catalog==="route";
  const [kind,setKind]=useState("");
  const [startError,setStartError]=useState("");
  const [expanded,setExpanded]=useState(false);
  const [query,setQuery]=useState("");
  const [matches,setMatches]=useState<Entry[]>();
  const [queryError,setQueryError]=useState(false);
  const [offset,setOffset]=useState(0);
  const [entry,setEntry]=useState<{item:Entry;step?:number;path?:number;pick?:boolean}>();
  const refreshId=useRef(0);
  async function refresh(update=false) {
    const id=++refreshId.current;
    setPending(true);setProblem("");
    try {
      const value=await library(update);
      if (id!==refreshId.current) return;
      if (value.ok) {
        setInfo(value);
        if(update) setOffset(0);
      } else setProblem(value.error || "本地任务库加载失败。");
    } catch {
      if(id===refreshId.current) setProblem("任务库连接中断，请稍后重试。");
    } finally { if(id===refreshId.current) setPending(false); }
  }
  useEffect(()=>{void refresh();return ()=>{++refreshId.current;};},[]);
  useEffect(()=>{
    if (!catalog) return;
    let cancelled=false;
    setMatches(undefined);setQueryError(false);
    const timer=setTimeout(()=>void (catalog==="route" ? search("",offset,"",key.split("|")) :
      search(query.trim(),offset,kind)).then(
      list=>{if(!cancelled) setMatches(list);},()=>{if(!cancelled) setQueryError(true);}),150);
    return ()=>{cancelled=true;clearTimeout(timer);};
  },[query,catalog,offset,info,kind,key]);
  const session=guide.quest;
  const current=session?.reading;
  const pin=session?.pin;
  const reading=hasEntry(current) ? current : session?.last;
  const recent=pin?.entry ?? (hasEntry(reading) ? reading : undefined);
  const active=pin?.step ?? reading?.step;
  const start=(choice?:QuestPin)=>{
    if (!guide.startQuest(choice)) {
      setStartError("请先回到原神，再开启任务指引。");
      return;
    }
    setStartError("");
    setExpanded(false);
    setEntry(undefined);
    setCatalog(undefined);
    Navigation.CloseSideMenus?.();
  };
  const pop=()=>{
    setStartError("");
    setExpanded(false);
    if (entry) setEntry(undefined);
    else if (related && linked && !session) resume();
    else if (catalog) {setCatalog(undefined);setOffset(0);}
    else back();
  };
  const manual=catalog==="manual";
  const relevant=!!(stop && (pin || current?.state==="active" && hasEntry(current)) && recent && matchesRoute(stop.terms,recent));
  const goBack=()=>{
    if (stop && guide.returnFromQuest(stop.route,stop.id,stop.via,stop.handoff)) resume();
    else setStartError("跟跑位置已变动，请回跟跑页核对。");
  };
  const picking=manual || !!entry?.pick;
  return <Focusable flow-children="column" style={{...text,width:"100%"}} onCancelButton={e=>{
    e.stopPropagation();e.preventDefault();pop();
  }} onCancelActionDescription="返回">
    {startError && <div style={alert}>{startError}</div>}
    {entry ? <>
      <DialogButton style={action} preferredFocus onClick={pop}>{related?"返回相关任务":manual?"返回选任务":catalog?"返回任务库":"返回实时指引"}</DialogButton>
      {entry.item.paths?.length ? <>
        {!guide.recognized && <div style={alert}>可离线查阅。进入原神后可固定到浮窗。</div>}
        <Walk entry={entry.item} active={entry.step} selected={entry.path} guide={guide}
          launch={guide.recognized?start:undefined}/>
      </> : <>
      {guide.recognized ? picking ?
        <PickStep item={entry.item} active={entry.step} launch={start}/> :
        <DialogButton style={action} onClick={()=>setEntry({...entry,pick:true})}>选这条任务</DialogButton> :
        <div style={alert}>可离线查阅。进入原神后可固定到浮窗。</div>}
      {picking && guide.recognized && entry.item.steps.length>0 &&
        <DialogButton style={action} onClick={()=>setExpanded(x=>!x)}>
          {expanded?"收起流程与来源":"展开完整流程与来源"}</DialogButton>}
      {(!picking || !guide.recognized || !entry.item.steps.length || expanded) &&
        <Walk entry={entry.item} active={entry.step} guide={guide} picker={picking && guide.recognized}/>}
      </>}
    </> : catalog ? <>
      <DialogButton style={action} onClick={pop}>{related && linked && !session ? "返回跟跑" : "返回实时指引"}</DialogButton>
      {related ? <div style={card}>
        <div style={accent}>跟跑 · {stop?.name}</div>
        <div style={label}>{stop?.terms.join(" · ")}</div>
        <div>依据当前路线提示列出。查阅不读画面，不会确认收集。</div>
        {problem && <div style={alert}>{problem}</div>}
      </div> : manual ? <div style={{margin:"8px 0"}}>
        <div style={label}>手动选任务</div>
        <div>可以只选类型，也可以搜任务名、人物、地点或邀约结局。</div>
        {problem && <div style={alert}>{problem}</div>}
      </div> : <div style={card}>
        <div style={label}>任务库</div>
        {info && <>
          <div style={accent}>{info.records.toLocaleString()} 条记录 · {info.steps.toLocaleString()} 项目标</div>
          <div>{info.indexed} 条含游戏目标{info.guided ? "，另有 "+info.guided+" 条手动攻略" : ""}。</div>
          {!!info.endings && <div>邀约可按结局查找，共 {info.endings} 个结局。</div>}
          {info.records>info.indexed+(info.guided||0) && <div>其余 {info.records-info.indexed-(info.guided||0)} 条可查线索与来源。</div>}
          <div>内置 {info.date}{info.checked ? " · 上次检查 "+new Date(info.checked*1000).toLocaleDateString() : ""}</div>
          {!!info.pending && <div style={alert}>还有 {info.pending} 项待获取，可继续更新。</div>}
          {!!info.failures && <div style={alert}>有 {info.failures} 个来源或条目未读取，旧资料仍可查。</div>}
          {info.guidesMissing && <div style={alert}>手动攻略文件缺失或损坏，请重新安装插件。游戏目标仍可查。</div>}
          {info.fallback && <div style={alert}>增量文件异常，正在使用内置资料。</div>}
          {info.change>0 && <div style={accent}>本次新增 {info.change} 条记录</div>}
        </>}
        {problem && <div style={alert}>{problem}</div>}
        <DialogButton style={action} disabled={pending} onClick={()=>void refresh(!!info)}>
          {pending?"正在读取…":!info?"重试加载":info.pending?"继续更新任务库":"联网检查更新"}</DialogButton>
        <div style={{marginTop:4}}>更新会读取米游社、哔哩哔哩百科和 Project Amber 的公开资料。查阅不会改变识别。</div>
      </div>}
      {!related && !!info?.kinds?.length && <DropdownItem label="任务类型" layout="below" selectedOption={kind}
        rgOptions={["",...info.kinds].map(data=>({data,label:data || "全部类型"}))}
        onChange={({data})=>{setKind(data);setOffset(0);}}/>}
      {!related && <TextField label={manual?"搜索（可选）":"本地查阅"} placeholder="任务名、人物、结局或目标" value={query}
        onChange={e=>{setQuery(e.target.value.slice(0,60));setOffset(0);}} />}
      {queryError ? <div style={alert}>查询失败，请重试。</div> : matches===undefined ? <div>正在查找…</div> :
        !matches.length ? <div>{related ? "本地库暂无对应章节，可查阅完整任务库。" : "没有找到，试试更短的关键词。"}</div> :
        matches.slice(0,8).map((r,i)=><DialogButton key={offset+i} style={{...action,textAlign:"left",padding:"7px 9px"}}
          onClick={()=>{
            const same=recent && sameQuest(r,recent) && (r.matchPath==null || r.matchPath===pin?.path);
            setEntry({item:r,step:same?active:undefined,path:same?pin?.path:undefined});
          }}>
          <div>{r.name}{related && recent && sameQuest(r,recent) && (pin || current?.state==="active") ? " · 当前指引" : ""}</div>
          {r.choice && <div style={{...accent,fontSize:13}}>{r.choice}</div>}
          {related && !r.choice && !!r.steps.length &&
            matches.some(x=>x!==r && x.name===r.name) && <div style={{...accent,fontSize:13}}>开头 · {r.steps[0]}</div>}
          {r.matchPath!=null && r.paths?.[r.matchPath]?.label && <div style={accent}>{r.paths[r.matchPath].label}</div>}
          <div style={{fontSize:12,color:"#bfdae4"}}>{[meta(r),guideLabel(r)].filter(Boolean).join(" · ")}</div>
        </DialogButton>)}
      {matches && (offset>0 || matches.length>8) && <Focusable flow-children="row" style={row}>
        <DialogButton style={half} disabled={!offset} onClick={()=>setOffset(offset-8)}>上一页</DialogButton>
        <DialogButton style={half} disabled={matches.length<=8} onClick={()=>setOffset(offset+8)}>下一页</DialogButton>
      </Focusable>}
      {related && <>
        {guide.recognized && !session && <DialogButton style={action} onClick={()=>start()}>直接自动识别当前任务</DialogButton>}
        <DialogButton style={action} onClick={()=>{setOffset(0);setKind("");setQuery("");setCatalog("read");}}>查阅完整任务库</DialogButton>
      </>}
    </> : <>
      {!session || session.error ? <>
        <div style={card}>
          <div style={{...accent,fontSize:16,marginBottom:6}}>任务指引</div>
          <div style={label}>跟随游戏，或自己选任务</div>
          <div style={{marginTop:6}}>自动识别游戏左侧的简中目标。手动选择可以从任意一步开始。</div>
          <div style={{marginTop:6}}>识别只在本机进行，不存图。任务期间暂停跑图和背键，保留断点。</div>
        </div>
        {session?.error && <div style={alert}>{session.error}</div>}
        {guide.recognized ? <>
          <DialogButton style={primary} preferredFocus onClick={()=>start()}>{session && !pin?"重新开启识别":"开启自动指引"}</DialogButton>
          {pin && session?.error && <DialogButton style={action} onClick={()=>start({...pin,follow:false})}>
            手动显示 · {pin.entry.name}</DialogButton>}
        </> :
          <div style={alert}>进入原神后可开启。若使用自定义游戏名，请先在「跟跑」中绑定。</div>}
      </> : <>
        <Current r={current!}/>
        {pin ? <>
          {pin.follow ? <div>只跟这条任务。目标不明确时保留当前步骤。</div> :
            (pinLength(pin)>1 || (pin.step>=0 && pin.path===undefined)) ? <Focusable flow-children="row" style={row}>
              <DialogButton style={half} disabled={!pin.step} onClick={()=>session.seek(pin.step-1)}>上一步</DialogButton>
              <DialogButton style={half} disabled={pin.step+1>=pinLength(pin)} onClick={()=>session.seek(pin.step+1)}>下一步</DialogButton>
            </Focusable> : <div>只显示现场提示，不读取画面。</div>}
          <DialogButton style={primary} preferredFocus onClick={()=>Navigation.CloseSideMenus?.()}>回游戏看提示</DialogButton>
          {pin.step>=0 && pin.path===undefined && <DialogButton style={action} onClick={()=>start({...pin,follow:!pin.follow})}>
            {pin.follow?"改为手动翻步":"只自动跟这条"}</DialogButton>}
          <DialogButton style={action} onClick={()=>start()}>切回自动识别</DialogButton>
        </> : <>
          <div>侧栏打开时暂停识别，收起后自动继续。</div>
          <DialogButton style={primary} preferredFocus onClick={()=>Navigation.CloseSideMenus?.()}>回游戏继续识别</DialogButton>
        </>}
        {recent && <DialogButton style={action} onClick={()=>setEntry({item:recent,step:active,path:pin?.path,pick:!!pin})}>
          {recent.paths && recent.paths.length>1 ? recent.kind==="邀约"?"查看攻略或换结局":"查看攻略或换分支" : pin?"查看步骤与攻略":current?.name ? "查看流程与攻略" : "上次识别 · "+recent.name}</DialogButton>}
      </>}
      {stop && (!!key || session) && <div style={card}>
        <div style={accent}>{relevant ? "当前任务与跟跑提示相关" : "跑图断点"}</div>
        <div>{stop.name} · {stop.action}</div>
        {session && <DialogButton style={action} onClick={goBack}>{stop.handoff ? "停止指引，回到切图提示" : "停止指引，带我回跑图点"}</DialogButton>}
        {!!key && <DialogButton style={action} onClick={()=>{setOffset(0);setCatalog("route");}}>
          查相关任务 · {stop.terms[0]}{stop.terms.length>1 ? " 等" : ""}</DialogButton>}
      </div>}
      <DialogButton style={action} onClick={()=>setCatalog("manual")}>{pin?"换一条任务":"手动选任务"}</DialogButton>
      {session && <DialogButton style={action} onClick={()=>guide.endQuest()}>停止任务指引</DialogButton>}
      <DialogButton style={action} onClick={()=>setCatalog("read")}>查阅任务库{info?" · "+info.records+" 条":""}</DialogButton>
      {problem && <div style={alert}>{problem}</div>}
    </>}
  </Focusable>;
}
