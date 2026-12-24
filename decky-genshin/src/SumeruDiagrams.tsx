import { useState } from "react";
import { DialogButton, Focusable, PanelSectionRow } from "@decky/ui";
import type { Guide } from "./guide";
import { fieldGrid, nurseries, roomGrid } from "./sumeruGrids";
import { room } from "./sumeruLinks";
import { SUMERU } from "./smartRoute";

const mint="#92f3d7",amber="#ffce7f",dark="#102331";
const note={width:"100%",fontSize:13,lineHeight:"19px",color:"#d0e2ea"};
const row={display:"flex",width:"100%",gap:5};
const action={minWidth:0,height:"auto",padding:"8px 2px",fontSize:14,lineHeight:"20px",flex:1};
const drawing={display:"block",background:dark,borderRadius:4,width:"100%"};

function Path({index,turns=0,small=false}:{index:number;turns?:number;small?:boolean}) {
  const {width,height,cells}=fieldGrid(nurseries[index],turns);
  const path=cells.map(({x,y})=>x+","+y).join(" ");
  return <svg viewBox={[-.6,-.6,width+.2,height+.2].join(" ")}
    style={{...drawing,height:small ? 57 : 210}} role="img" aria-label={"苗圃走法 "+(index+1)}>
    {cells.map(({x,y},i)=><rect key={i} x={x-.46} y={y-.46} width=".92" height=".92" rx=".13" fill="#305461"/>)}
    <polyline fill="none" points={path} stroke="#c8f7ef" strokeWidth={small ? .2 : .12} strokeLinejoin="round"/>
    {[cells[0],cells[cells.length-1]].map(({x,y},i)=><g key={i}>
      <circle cx={x} cy={y} r=".47" fill={i ? amber : mint}/>
      {!small && <text x={x} y={y+.23} textAnchor="middle" fontSize=".66" fontWeight={700} fill={dark}>{i ? "终" : "起"}</text>}
    </g>)}
  </svg>;
}

export function NurseryHelp() {
  const [open,setOpen]=useState(false);
  const [index,setIndex]=useState<number>();
  const [turns,setTurns]=useState(0);
  return <>
    <PanelSectionRow>
      <DialogButton onClick={()=>setOpen(!open)}>{open ? "收起苗圃走法" : "苗圃走法 · 按形状选图"}</DialogButton>
    </PanelSectionRow>
    {open && (index===undefined ? <>
      <PanelSectionRow><div style={note}>
        踩亮发光格，先看全形状。谜面随机，按轮廓选图放大。<span style={{color:mint}}>绿点起步</span>，走到<span style={{color:amber}}>橙点</span>。
      </div></PanelSectionRow>
      {[0,3,6,9].map(start=><PanelSectionRow key={start}>
        <Focusable flow-children="row" style={row}>
          {nurseries.slice(start,start+3).map((cells,i)=>
            <DialogButton key={i} style={{...action,padding:3,fontSize:12}}
              onClick={()=>{setTurns(0);setIndex(start+i);}}>
              <Path index={start+i} small/>
              <div>{cells.length-1} 步{start+i===3 ? " A" : start+i===4 ? " B" : ""}</div>
            </DialogButton>)}
        </Focusable>
      </PanelSectionRow>)}
    </> : <>
      <PanelSectionRow><div style={note}>
        <Path index={index} turns={turns}/>
        <div>从「起」沿线走 {nurseries[index].length-1} 步，每格只踩一次。到「终」取种子并开箱。</div>
      </div></PanelSectionRow>
      <PanelSectionRow><Focusable flow-children="row" style={row}>
        <DialogButton style={action} onClick={()=>setTurns((turns+1)%4)}>旋转 90°</DialogButton>
        <DialogButton style={action} onClick={()=>setIndex(undefined)}>换个形状</DialogButton>
      </Focusable></PanelSectionRow>
    </>)}
  </>;
}

export function RoomHelp({guide,id}:{guide:Guide;id:number}) {
  const [open,setOpen]=useState(false);
  const {confirmed,visited}=guide.settings.ledger;
  const count=room.filter(n=>confirmed.includes(n)).length;
  const grid=open ? roomGrid(guide.plan!.variants!.find(r=>r.id===SUMERU+":complete")!.points
    .filter(p=>room.includes(p.id))) : [];
  return <>
    <PanelSectionRow><DialogButton onClick={()=>setOpen(!open)}>
      {open ? "收起箱位图" : "查看宝箱房位置"} · 已收 {count}/15
    </DialogButton></PanelSectionRow>
    {open && <PanelSectionRow><div style={note}>
      <div style={{color:mint}}>第 {room.indexOf(id)+1} 箱 · {guide.sumeruStop?.script?.no}</div>
      <svg viewBox="0 0 250 250" style={drawing} role="img" aria-label="第九幅宝箱房位置，北向上">
        <text x="8" y="22" fill="#b8d9e7" fontSize={15}>北 ↑</text>
        {grid.map(({x,y,id:n})=>{
          const active=id===n,done=confirmed.includes(n),later=visited.includes(n);
          return <g key={n}>
            <circle cx={x} cy={y} r={active ? 11 : 10} fill={active ? mint : later ? amber : done ? "#214448" : "#3b5366"}
              stroke={active ? "white" : "none"} strokeWidth={2}/>
            <text x={x} y={y+5} fontWeight={700} fontSize={14} textAnchor="middle"
              fill={active || later ? dark : done ? mint : "white"}>
              {!active && done ? "✓" : room.indexOf(n)+1}
            </text>
          </g>;
        })}
      </svg>
      按地图标记示意，北朝上。<span style={{color:mint}}>绿圈当前</span>，✓ 已收，<span style={{color:amber}}>橙色待核</span>。按箱型和相对位置确认。
    </div></PanelSectionRow>}
  </>;
}
