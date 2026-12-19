import type { Area, XY } from "./vision";

// Only the in-game worker retains these images. Slot 0 is a clipped public
// map, 1 the rim, 2 the instruction card. Other labels use a bounded LRU.
// Positions are in 360x510 pixels, rotations in milliradians.
export type Scene = { draw:string; put?:[number,string][] };
type Layer = Area & { image: CanvasImageSource };
type View = {origin:XY; project:(p:XY)=>XY; angle:number; scale:number};
const even=(n:number)=>Math.ceil(n*.75)*2;
// The map centre sits on a half pixel. Resolve floating-point ties the
// same way for the ground, rim, labels and player during a stop.
const pixel=(n:number)=>Math.round(n*1.5+1e-6);

export class Layers {
  private slots=new Map<string,number>();
  private ground?:Area & {tiles:Layer[]; chart?:CanvasImageSource};
  private scene:Scene={draw:""};
  private poses=new DataView(new ArrayBuffer(40*7+2));
  private end=0;
  private used=new Set<number>();
  private bytes=0;
  private scratch=document.createElement("canvas");

  begin() {
    this.used.clear();
    this.bytes=0;
    this.scene={draw:""};
    this.end=0;
  }

  private upload(id:number, width:number, height:number, paint:(ctx:CanvasRenderingContext2D)=>void) {
    const c=this.scratch;
    c.width=width; c.height=height;
    paint(c.getContext("2d")!);
    const url=c.toDataURL("image/png");
    const data=url.slice(url.indexOf(",")+1);
    this.bytes+=data.length;
    if (!data || this.bytes>940000) throw Error("浮窗图层过大");
    (this.scene.put??=[]).push([id,data]);
  }

  // Rasterize the map with overscan so ordinary turns and movement only
  // change the projection. Never fetch tiles using a measured position.
  map(v:View, chart:Layer|undefined, tiles:Layer[]) {
    const {scale,origin,angle}=v;
    const reach=131/scale;
    let cached=this.ground;
    if (!cached || cached.chart!==chart?.image || cached.tiles!==tiles ||
        Math.max(Math.abs(cached.x-origin.x),Math.abs(cached.y-origin.y))+reach>cached.span/2 ||
        cached.span>Math.max(560,reach*4)) {
      const span=Math.max(400,Math.ceil(reach*2.55));
      cached=this.ground={x:origin.x,y:origin.y,span,chart:chart?.image,tiles};
      this.upload(0,400,400,ctx=>{
        const draw=(t:Layer)=>{
          const side=t.span*400/span;
          ctx.drawImage(t.image,200+(t.x-origin.x)*400/span-side/2,
            200+(t.y-origin.y)*400/span-side/2,side+.5,side+.5);
        };
        if(chart) draw(chart);
        for(const tile of tiles) draw(tile);
      });
    }
    const p=v.project(cached);
    this.place(0,p,angle);
    this.poses.setUint16(this.end,pixel(cached.span*scale));
    this.end+=2;
  }

  stamp(key:string, p:XY, width:number, height:number, paint:(ctx:CanvasRenderingContext2D)=>void,
        angle=0, fixed?:1|2) {
    let id=this.slots.get(key);
    if(id===undefined) {
      id=fixed ?? 3;
      if (fixed) {
        for(const [k,v] of this.slots) if(v===fixed) this.slots.delete(k);
      } else if(this.slots.size<125) {
        const taken=new Set(this.slots.values());
        while(taken.has(id)) ++id;
      } else {
        for(const [k,v] of this.slots) if(v>=3 && !this.used.has(v)){
          this.slots.delete(k); id=v; break;
        }
      }
      const w=even(width), h=even(height);
      this.upload(id,w,h,ctx=>{
        ctx.translate(w/2,h/2);
        ctx.scale(1.5,1.5);
        ctx.translate(-p.x,-p.y);
        paint(ctx);
      });
    }
    this.slots.delete(key);
    this.slots.set(key,id);
    this.used.add(id);
    this.place(id,p,angle);
  }

  // Network byte order, mirrored by overlay.parse_scene. A complete pose
  // list is independent of earlier positions, so intermediate draws can drop.
  private place(id:number,p:XY,angle:number){
    const rotate=angle!==0 || id===0;
    this.poses.setUint8(this.end,id|(rotate ? 128 : 0));
    this.poses.setInt16(this.end+1,pixel(p.x));
    this.poses.setInt16(this.end+3,pixel(p.y));
    this.end+=5;
    if (rotate) {
      this.poses.setInt16(this.end,Math.round(angle*1000));
      this.end+=2;
    }
  }

  finish() {
    const data=new Uint8Array(this.poses.buffer,0,this.end);
    this.scene.draw=btoa(String.fromCharCode(...data));
    return this.scene;
  }
}
