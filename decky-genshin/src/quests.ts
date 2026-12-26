import { callable } from "@decky/api";
import { font } from "./compass";
import { transparentFrame } from "./hud";

export type GuidePath = { label?:string; steps:[string,string][] };
export type Entry = {
  paths?:GuidePath[]; matchPath?:number;
  kind:string; name:string; chapter?:string; part?:string; area?:string;
  lead?:string; before?:string; start?:string; npc?:string; after?:string; steps:string[]; tips?:Record<number,string>;
  story?:number; choice?:string; actions?:Record<number,string>;
  obc?:number; article?:number; wiki?:number; video?:string; feed?:number;
};
export type Library = {
  ok:boolean; error?:string; records:number; titles:number; indexed:number; steps:number;
  guided?:number; guidesMissing?:boolean; endings?:number; date:string; kinds?:string[]; checked:number; pending:number; failures:number; fallback:boolean; change:number;
};
export type Reading = Partial<Entry> & {
  state:"waiting"|"checking"|"ambiguous"|"active"|"marker";
  path?:GuidePath; step?:number; target?:string; direction?:string; count?:string; areaReached?:boolean;
  metres?:number; instruction?:string; fixed?:"手动"|"已固定";
};
type Reply = {ok:boolean; error?:string};
export const library = callable<[boolean],Library>("quest_library");
export const search = callable<[string,number,string,string[]?],Entry[]>("quest_search");
const capture = callable<[number,number],Reading & Reply>("capture_quest");
const stop = callable<[],void>("stop_capture");
const hide = callable<[],void>("hide_overlay");
const show = callable<[string,string,string,number],Reply>("show_overlay");
const heartbeat = callable<[],boolean>("heartbeat");

export function references(row:Partial<Entry>) {
  const links:Array<[string,string]>=[];
  const id=(v?:number)=>v && Number.isSafeInteger(v) && v>0 && v<1e12;
  if (id(row.article)) links.push([row.kind==="邀约" ? "邀约分支攻略" : "米游社图文","https://www.miyoushe.com/ys/article/"+row.article]);
  if (row.video && /^BV[a-zA-Z0-9]{10}$/.test(row.video))
    links.push(["哔哩哔哩视频","https://www.bilibili.com/video/"+row.video+"/"]);
  if (id(row.obc)) links.push(["米游社观测枢","https://baike.mihoyo.com/ys/obc/content/"+row.obc+"/detail"]);
  if (id(row.wiki)) links.push(["哔哩哔哩百科","https://wiki.biligame.com/ys/index.php?curid="+row.wiki]);
  return links;
}

export function details(r:Reading) {
  return [r.areaReached ? "已到任务区" : r.direction,
    r.metres!==undefined && !r.areaReached ? r.metres+" 米" : "",r.count].filter(Boolean).join("  ·  ");
}
export function stepNumber(r:Reading) {
  const length=r.path?.steps.length ?? r.steps?.length;
  return (r.step ?? -1)>=0 && length ? (r.step!+1)+" / "+length : "";
}
export function title(r:Reading) {
  if(r.state==="marker") return "已找到任务标记";
  return r.name || (r.state==="ambiguous" ? "目标相似 · 等待新线索" :
    r.state==="checking" ? "正在核对目标…" : "等待游戏中的追踪提示");
}

// Use the fixed 360×510 transparent overlay format. Keep the card on the
// right, clear of both the HUD text and the tracker button OCR rectangles.
export function questFrame(r:Reading) {
  const canvas=document.createElement("canvas");
  canvas.width=360;
  canvas.height=510;
  const c=canvas.getContext("2d")!;
  const lines=(text:string,size:number,n:number,width=324)=>{
    c.font=font(size);
    const words=Array.from(text);
    const out:string[]=[];
    while(words.length && out.length<n) {
      let line=words.shift()!;
      while(words.length && c.measureText(line+words[0]).width<=width) line+=words.shift();
      if (words.length && out.length<n-1) {
        // Move an entire short phrase to the next line. Keep closing marks
        // with the preceding character even at the edge of the card.
        const cut=Math.max(...["，","。","、","；","！","？"].map(s=>line.lastIndexOf(s)))+1;
        if(cut>=line.length*0.5 && words.length<=line.length && line.length>cut) {
          words.unshift(...Array.from(line.slice(cut)));
          line=line.slice(0,cut);
        }
        while(line.length>4 && (words.length<3 || /^[，。！、？；：」）]/.test(words[0]))) {
          words.unshift(line.slice(-1));
          line=line.slice(0,-1);
        }
      }
      if(words.length && out.length===n-1) {
        while(line && c.measureText(line+"…").width>width) line=line.slice(0,-1);
        line+="…";
      }
      out.push(line);
    }
    return out;
  };
  const order=stepNumber(r);
  const first=lines((r.fixed ? r.fixed+" · " : "")+(r.path?.label || title(r)),21,1,order ? 225 : 322)[0];
  const target=lines(r.target||"",24,2);
  const hint=lines(r.instruction || (r.state==="ambiguous" ? "让游戏显示当前追踪的任务详情。" : ""),20,4);
  const status=details(r);
  const height=52+target.length*31+(status ? 38 : 0)+(hint.length ? 10+hint.length*26 : 0);
  const top=8;
  c.fillStyle="rgba(9,24,35,.94)";
  c.beginPath();
  c.moveTo(20,top);
  for (const [x,y,x2,y2] of [[356,top,356,top+height],[356,top+height,4,top+height],
    [4,top+height,4,top],[4,top,356,top]]) c.arcTo(x,y,x2,y2,16);
  c.closePath(); c.fill();
  c.fillStyle="#90ecd9";
  c.font=font(21); c.fillText(first,18,top+31);
  c.font=font(18); c.fillText(order,341-c.measureText(order).width,top+31);
  let y=top+38;
  c.fillStyle="#fff"; c.font=font(24);
  for(const s of target) c.fillText(s,18,y+=31);
  if(status) {
    c.font=font(23); c.fillStyle="#ffda80";
    c.fillText(status,18,y+=36,324);
  }
  c.font=font(20); c.fillStyle="#d0e0ec"; y+=8;
  for(const s of hint) c.fillText(s,18,y+=26);
  return canvas.toDataURL("image/png").split(",")[1];
}

// Pins never enter the map ledger or the backend OCR tracker. A manual card
// does not request capture, even when the previous session was automatic.
export type QuestPin = {entry:Entry; step:number; follow:boolean; path?:number};

export function pinLength(pin:QuestPin) {
  return pin.path===undefined ? pin.entry.steps.length : pin.entry.paths?.[pin.path]?.steps.length ?? 0;
}

export function validPin(pin:QuestPin) {
  if (pin.path!==undefined || pin.entry.paths?.length) {
    return !pin.follow && pin.entry.steps.length===0 && Number.isInteger(pin.path) &&
      Number.isInteger(pin.step) && pin.step>=0 && pin.step<pinLength(pin);
  }
  return pin.entry.steps.length ? Number.isInteger(pin.step) && pin.step>=0 && pin.step<pinLength(pin)
    : pin.step===-1 && !pin.follow;
}

export function pinnedReading(pin:QuestPin):Reading {
  const {entry,step,follow}=pin;
  const path=pin.path===undefined ? undefined : entry.paths?.[pin.path];
  if (path) {
    const [target,instruction]=path.steps[step];
    // These are local page numbers. Never copy them into the OCR step list.
    return {name:entry.name,kind:entry.kind,chapter:entry.chapter,state:"active",
      fixed:"手动",step,path,target,instruction};
  }
  const target=entry.steps[step];
  const instruction=target ? entry.tips?.[step] || entry.actions?.[step] : entry.lead ||
    (entry.start ? "接取 · "+entry.start : entry.kind==="邀约"
      ? "打开侧栏查看邀约分支攻略，结局取决于对话选项。" : "打开侧栏查阅资料和攻略来源。");
  // An automatic reading may be used as the initial selection. Keep
  // static catalog data only, never the camera-dependent direction or count.
  const {name,kind,chapter,steps}=entry;
  return {name,kind,chapter,steps,state:"active",fixed:follow?"已固定":"手动",step,target,instruction};
}

export function sameQuest(a:Entry,b:Partial<Entry>) {
  if (a.name!==b.name || a.kind!==b.kind) return false;
  if (a.story!=null || b.story!=null) return a.story===b.story && a.feed===b.feed;
  return a.wiki===b.wiki && a.obc===b.obc && a.chapter===b.chapter && a.part===b.part &&
    a.area===b.area && a.steps.length===b.steps?.length && a.steps.every((s,i)=>s===b.steps![i]);
}

let serial=0;

// A session belongs to the plugin, never the lifetime of an individual QAM
// render. The next sample is scheduled on the backend clock when QAM sleeps.
export class QuestSession {
  reading:Reading={state:"waiting"};
  last?:Reading;
  error="";
  private id=++serial;
  private stopped=false;
  private version=0;
  private busy=false;
  private shown="";
  private beat=0;
  private hidden=true;
  private quietSince=0;
  private pauseTimer?:ReturnType<typeof setTimeout>;
  private stale?:ReturnType<typeof setTimeout>;
  private retries=0;
  private pending?:Promise<unknown>;

  constructor(private readonly allowed:()=>boolean,private readonly blocked:()=>boolean,
    private readonly changed:()=>void,private readonly size:string,private readonly opacity:number,
    readonly pin?:QuestPin) {
    if (pin) {
      this.pin={...pin};
      this.reading=pinnedReading(this.pin);
    }
  }

  // Manual pages are changed by explicit controls only, never by a late
  // recognition result, a catalog refresh or time spent away from a panel.
  seek(step:number) {
    if (this.stopped || !this.pin || this.pin.follow || !Number.isInteger(step) ||
        step<0 || step>=pinLength(this.pin)) return;
    this.pin.step=step;
    this.reading=pinnedReading(this.pin);
    this.changed();
    // While QAM is open only the panel changes. The next unhide paints
    // the final choice without racing an extra transparent overlay frame.
    if (!this.hidden) this.sync();
  }

  private restrict(r:Reading):Reading {
    const pin=this.pin!;
    const n=r.step ?? -1;
    if (r.state==="active" && sameQuest(pin.entry,r) && Number.isInteger(n) && n>=0 &&
        n<pin.entry.steps.length && pin.entry.steps[n]===r.steps?.[n]) {
      pin.step=n;
      return {...r,fixed:"已固定"};
    }
    // Keep the last known step, but never reuse an arrow from another
    // quest, an unknown step, or a dialogue. No guess for repeated labels.
    return pinnedReading(pin);
  }

  start(after:Promise<void>) {
    this.pending=after;
    this.sync();
  }

  close() {
    this.stopped=true;
    clearTimeout(this.pauseTimer);
    clearTimeout(this.stale);
    ++this.version;
  }

  sync() {
    if (this.stopped || this.error || !this.allowed()) return;
    const hidden=this.blocked();
    if (hidden!==this.hidden) {
      this.hidden=hidden;
      ++this.version;
      clearTimeout(this.stale);
      clearTimeout(this.pauseTimer);
      if (hidden) {
        // A capture already being served must not replace the last reading
        // with the Steam menu. Retain only its catalog text, not its arrow.
        if (!this.pin || this.pin.follow) this.pending=stop().catch(()=>{});
        if (this.shown && this.shown!=="-") void this.draw().catch(()=>{this.shown="";});
        if (this.reading.direction || this.reading.metres!==undefined) {
          this.reading={...this.reading,direction:"",metres:undefined};
          this.changed();
        }
      } else {
        this.quietSince=0;
        this.reading=this.pin ? pinnedReading(this.pin) : {state:"waiting"};
      }
    }
    if (!this.busy) void this.loop();
  }

  private async draw(r?:Reading) {
    const key=r ? JSON.stringify([r.state,r.fixed,r.name,r.path?.label,r.target,stepNumber(r),details(r),r.instruction]) : "-";
    if (key===this.shown) {
      if (Date.now()-this.beat<5000) return;
      if (await heartbeat()) { this.beat=Date.now(); return; }
    }
    if(this.stopped || !this.allowed() || r && this.blocked()) return;
    const image=r ? questFrame(r) : transparentFrame().split(",").pop()!;
    const reply=await show(image,"right",this.size,this.opacity);
    if(!reply.ok) throw Error(reply.error || "无法开启游戏浮窗");
    this.shown=key; this.beat=Date.now();
  }

  private async loop() {
    this.busy=true;
    const rev=this.version;
    const valid=()=>!this.stopped && this.allowed() && this.version===rev;
    let wait=0;
    try {
      while (this.pending) {
        const p=this.pending;
        this.pending=undefined;
        await p;
      }
      if (!valid()) return;
      if (this.hidden) {
        if (this.shown) await this.draw();
        return;
      }
      if (this.pin && !this.pin.follow) {
        // Guide's game tick renews the overlay heartbeat. Do not start a
        // sampling loop, worker or recurring zero-delay timer for a pin.
        await this.draw(this.reading);
        this.retries=0;
        return;
      }
      if (!this.shown || this.shown==="-" && !this.quietSince) await this.draw(this.reading);
      while(valid() && !this.blocked()) {
        const reply=await capture(this.id,480);
        if (!valid() || this.blocked()) return;
        if (!reply.ok) throw Error(reply.error || "无法读取游戏画面");
        const r=this.pin ? this.restrict(reply) : reply;
        this.retries=0;
        clearTimeout(this.stale);
        if (r.state==="active" || r.state==="marker" || r.target) {
          this.quietSince=0;
          if (r.state==="active") this.last={...r,direction:"",metres:undefined};
        } else if(!this.quietSince) this.quietSince=Date.now();
        this.reading=r;
        this.changed();
        // Do not cover dialogue or cutscenes with a persistent waiting card.
        await this.draw(this.quietSince && Date.now()-this.quietSince>4000 ? undefined : r);
        if (valid() && (r.direction || r.metres!==undefined)) {
          this.stale=setTimeout(()=>{
            if(valid() && this.reading===r) {
              this.reading=this.pin ? pinnedReading(this.pin) : {state:"waiting"};
              this.changed();
              void this.draw(this.pin ? this.reading : undefined).catch(()=>{this.shown="";});
            }
          },2000);
        }
      }
    } catch (e) {
      if (valid() && !this.blocked()) {
        this.shown="";
        this.reading=this.pin ? pinnedReading(this.pin) : {state:"waiting"};
        clearTimeout(this.stale);
        if (++this.retries<3) { void this.draw().catch(()=>{this.shown="";}); wait=850; }
        else {
          this.error=e instanceof Error ? e.message : "任务识别已断开，请重新开启。";
          clearTimeout(this.stale);
          void hide().catch(()=>{});
        }
        this.changed();
      }
    } finally {
      this.busy=false;
      const sampling=!this.pin || this.pin.follow;
      if (!this.stopped && this.allowed() && !this.error &&
          (rev!==this.version || sampling && !this.hidden || this.blocked()!==this.hidden || wait>0)) {
        this.pauseTimer=setTimeout(()=>this.sync(),wait);
      }
    }
  }
}
