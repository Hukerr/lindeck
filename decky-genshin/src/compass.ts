import type { Anchor } from "./planner";
import type { Area, Fix, XY } from "./vision";

// Canvas units before scaling to the PNG. World x points east and y south.
// The camera looks a little ahead of the player. Terrain and every marker
// share this transform. Only their positions rotate, never their labels.
const center = { x:120, y:115 }, radius=111;
const ink="#102231", gold="#ffdb69", cyan="#50f3ee", white="#f9fcff";
const distance=(a:XY,b:XY)=>Math.hypot(a.x-b.x,a.y-b.y);

export function compassView(area: Area, target: XY, fix: Fix | null, heading: number | null,
  coverage?: Area) {
  const facing=!!fix && heading!==null && Number.isFinite(heading);
  const angle=facing ? -heading*Math.PI/180 : 0;
  const c=Math.cos(angle), s=Math.sin(angle);
  const origin=fix ?? area;
  const pivot={x:center.x,y:center.y+(facing ? 19 : 0)};
  const rotate=(x:number,y:number)=>({x:x*c-y*s,y:x*s+y*c});
  const ray=rotate(target.x-origin.x,target.y-origin.y);
  const length=Math.hypot(ray.x,ray.y);
  const offset=pivot.y-center.y;
  // Intersect the ray from the player (not the centre) with the inner
  // circle. Leave the outer band clear for the moving north indicator.
  const along=offset*ray.y/(length || 1);
  const reach=Math.sqrt(75**2-offset**2+along**2)-along;
  let span=area.span;
  if (fix) {
    span=Math.min(400,Math.max(fix.span<190 ? 138 : 194,2*radius*length/reach));
    if (coverage) {
      const room=coverage.span/2-Math.max(Math.abs(fix.x-coverage.x),Math.abs(fix.y-coverage.y));
      if (room>0) span=Math.min(span,Math.max(95,2*(room-1)*radius/(radius+offset)));
    }
  }
  const scale=2*radius/span;
  const project=(p:XY)=>{
    const delta=rotate(p.x-origin.x,p.y-origin.y);
    return {x:pivot.x+scale*delta.x,y:pivot.y+scale*delta.y};
  };
  const offscreen=length*scale>reach+.01;
  const end=offscreen ? {x:pivot.x+ray.x*reach/length,y:pivot.y+ray.y*reach/length} : project(target);
  const north={x:center.x+s*98,y:center.y-c*98};
  return {origin,pivot,north,facing,scale,angle,project,end,offscreen};
}

type Layer = Area & { image: CanvasImageSource };
type MapOptions = {
  area:Area; start:XY; target:XY; fix:Fix|null; heading:number|null;
  chart?:Layer; tiles:Layer[]; anchors:readonly Anchor[];
  label:string; link:boolean; done:boolean;
};

export const font=(size:number, weight=600)=>weight+" "+size+'px "Noto Sans CJK SC", "Source Han Sans CN", sans-serif';

export function paintCompass(ctx:CanvasRenderingContext2D, options:MapOptions) {
  const {area,fix,start,target,chart,tiles,anchors}=options;
  const v=compassView(area,target,fix,options.heading,chart);
  const {north,pivot,end,scale,origin,angle}=v;
  const player=fix ? pivot : null;
  const from=player ?? v.project(start);
  const close=!!fix && distance(fix,target)<=7;
  // When the player is nearly on top of a goal, keep its bearing visible
  // just outside the arrow until the arrival ring takes over.
  const gap=distance(pivot,end);
  if(player && !close && gap>0 && gap<28) {
    end.x=pivot.x+(end.x-pivot.x)*28/gap;
    end.y=pivot.y+(end.y-pivot.y)*28/gap;
  }
  const color=options.done ? cyan : gold;
  const turn=2*Math.PI;
  function dot(p:XY,r:number,fill:string|CanvasGradient,stroke?:string,sw=1.5) {
    ctx.beginPath(); ctx.arc(p.x,p.y,r,0,turn);
    ctx.fillStyle=fill; ctx.fill();
    if(stroke){ctx.strokeStyle=stroke;ctx.lineWidth=sw;ctx.stroke();}
  }
  function path(a:XY[],stroke:string,sw:number,fill?:string) {
    ctx.beginPath(); ctx.moveTo(a[0].x,a[0].y);
    for(const p of a.slice(1)) ctx.lineTo(p.x,p.y);
    if(fill)ctx.closePath();
    ctx.strokeStyle=stroke;ctx.lineWidth=sw;ctx.stroke();
    if(fill){ctx.fillStyle=fill;ctx.fill();}
  }
  function label(p:XY,value:string,size:number,fg=white,outline=true) {
    ctx.font=font(size,700);
    const w=Math.max(14,size*value.length+2);
    if(outline){ctx.lineWidth=3;ctx.strokeStyle=ink;ctx.strokeText(value,p.x,p.y,w);}
    ctx.fillStyle=fg;ctx.fillText(value,p.x,p.y,w);
  }
  function diamond(p:XY,r:number,fill:string) {
    path([{x:p.x,y:p.y-r},{x:p.x+r,y:p.y},{x:p.x,y:p.y+r},{x:p.x-r,y:p.y}],ink,3,fill);
    dot(p,r*.38,ink);
  }

  ctx.save();
  ctx.textAlign="center";ctx.textBaseline="middle";
  ctx.lineCap="round";ctx.lineJoin="round";
  dot(center,radius+2,ink,"#fff2cb",1.6);
  ctx.beginPath();ctx.arc(center.x,center.y,radius,0,turn);ctx.clip();
  ctx.save();
  ctx.translate(pivot.x,pivot.y);ctx.rotate(angle);ctx.scale(scale,scale);
  let terrain=false;
  function draw(t:Layer) {
    const x=t.x-origin.x-t.span/2,y=t.y-origin.y-t.span/2;
    const margin=(radius+19)/scale;
    if (x>margin || y>margin || x+t.span< -margin || y+t.span< -margin) return;
    ctx.drawImage(t.image,x,y,t.span+.35/scale,t.span+.35/scale);
    terrain=true;
  }
  if(chart)draw(chart);
  for(const tile of tiles)draw(tile);
  ctx.restore();
  if (terrain) {
    const shade=ctx.createRadialGradient(center.x,center.y,20,center.x,center.y,radius);
    shade.addColorStop(0,"#06182306");shade.addColorStop(.72,"#06182317");shade.addColorStop(1,"#06182360");
    dot(center,radius,shade);
  }
  // Only the active leg. No line across portals, teleports or an unverified
  // player position. The white ring in preview denotes a public route start.
  const originVisible=distance(from,center)<radius-11;
  const linked=options.link && originVisible && distance(from,end)>19;
  if(linked){
    path([from,end], "#182333c9",5.5);
    path([from,end], gold,2.9);
    const dx=end.x-from.x, dy=end.y-from.y;
    const len=Math.hypot(dx,dy);
    for(let t=26;t<len-14;t+=29){
      const pt=(a:number,b:number)=>({x:from.x+((t+a)*dx-b*dy)/len,y:from.y+((t+a)*dy+b*dx)/len});
      const arrow=[pt(-4,-4),pt(1,0),pt(-4,4)];
      path(arrow,ink,4);path(arrow,gold,2.2);
    }
    if(!player){
      dot(from,9,ink,white);label(from,"起",11,white,false);
    }
  }
  const busy=[{...north,w:24,h:24},{...end,w:25,h:25}];
  if (player || linked) busy.push({...from,w:31,h:34});
  function free(p:XY,w:number,h:number) {
    if(Math.hypot(Math.abs(p.x-center.x)+w/2,Math.abs(p.y-center.y)+h/2)>radius-3)return false;
    if(busy.some(b=>Math.abs(b.x-p.x)<(b.w+w)/2+2 && Math.abs(b.y-p.y)<(b.h+h)/2+2))return false;
    if(linked){
      // Don't let a badge cover the route or its chevrons.
      for(let k=1;k<15;k++){
        if(Math.abs(from.x+(end.x-from.x)*k/15-p.x)<w/2+3 &&
          Math.abs(from.y+(end.y-from.y)*k/15-p.y)<h/2+3)return false;
      }
    }
    return true;
  }
  function slot(p:XY,w:number,h:number,gap:number){
    for(const [x,y] of [[1,0],[-1,0],[0,-1],[0,1],[1,-1],[-1,-1],[1,1],[-1,1]]){
      const q={x:p.x+(w/2+gap)*x,y:p.y+(h/2+gap)*y};
      if(free(q,w,h)){busy.push({...q,w,h});return q;}
    }
    return undefined;
  }
  const badge=options.label;
  const badgeW=Math.max(27,Math.ceil(badge.length*8.8+10));
  const at=badge && slot(close ? pivot : end,badgeW,20,close ? 22 : 16);
  if(at){
    ctx.beginPath();ctx.roundRect(at.x-badgeW/2,at.y-10,badgeW,20,5);
    ctx.strokeStyle=ink;ctx.lineWidth=3;ctx.stroke();ctx.fillStyle=color;ctx.fill();
    label(at,badge,14,ink,false);
  }
  // Anchor coordinates come from the public atlas, including on a detour.
  // A custom chapter origin may be a cliff or a ship, not a waypoint.
  const visible=anchors.filter(a=>distance(a,origin)*scale<radius+20)
    .map(a=>({a,p:v.project(a)})).filter(({p})=>distance(p,center)<radius-9)
    .sort((a,b)=>distance(a.p,pivot)-distance(b.p,pivot));
  let named=0;
  for(const {a,p} of visible){
    if(named>=2)break;
    const near=distance(p,end)<14 || (player || linked) && distance(p,from)<18;
    if(!near){
      if(!free(p,12,14))continue;
      diamond(p,5,cyan);busy.push({...p,w:13,h:13});
    }
    const text=a.place.replace(/·[东西南北]{1,2}$/,"")+(a.kind==="statue" ? "神像" : "锚点");
    const q=slot(p,text.length*11+3,14,near ? 22 : 10);
    if(q){label(q,text,11);named++;}
  }
  if(v.offscreen){
    ctx.save();ctx.translate(end.x,end.y);
    ctx.rotate(Math.atan2(end.y-from.y,end.x-from.x));
    path([{x:10,y:0},{x:-6,y:8},{x:-3,y:0},{x:-6,y:-8}],ink,4,color);
    ctx.restore();
  } else if(!close){
    dot(end,12,"#ffdb693b",color,1.3);diamond(end,9,color);
  }
  if(player){
    if(v.facing){
      ctx.save();ctx.translate(player.x,player.y);
      const cone=ctx.createRadialGradient(0,0,6,0,0,40);
      cone.addColorStop(0,"#5ff1f7bc");cone.addColorStop(1,"#5ff1f700");
      ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(-27,-37);ctx.lineTo(27,-37);ctx.closePath();
      ctx.fillStyle=cone;ctx.fill();
      dot({x:0,y:0},14,"#0d3e4f60","#dbffffcc",1);
      const arrow=[{x:0,y:-13},{x:9,y:9},{x:0,y:5},{x:-9,y:9}];
      path(arrow,ink,5,cyan);path(arrow,white,1.8,cyan);
      ctx.restore();
    }else{
      dot(player,9,ink);dot(player,6,cyan,white);
    }
    if(close)dot(player,18,"#ffffff00",color,2.5);
  }
  dot(north,10.5,"#0e1c28dc","#fff1cd",1);
  label(north,"北",12,white,false);
  ctx.restore();
  return terrain;
}
