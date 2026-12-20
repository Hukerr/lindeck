import assert from "node:assert/strict";
import test from "node:test";
import {readFileSync} from "node:fs";
import {buildPlans} from "../src/planner.ts";
import { calibration, cropWindow, Locator, Lock, bearing, turnCue,
  locateAmong, publicCells, referenceAreas, sampleIndices } from "../src/vision.ts";

// Synthetic terrain only. No user photos, cropped game images or tile data in fixtures.
function terrain(x,y) {
  const a = Math.sin(x/18+y/27)*Math.cos(y/31) + .7*Math.sin((x-y)/11);
  const b = Math.sin(x/8+y/11) * Math.cos((x-y)/19);
  if (Math.abs(y-204-45*Math.sin(x/44)-x*.18)<12+8*Math.sin(x/21)) return [48,126+b*15,171];
  if (Math.abs(x-103-67*Math.cos(y/55))<4) return [209,177,89];
  return [105+37*a,135+25*a+25*b,71+25*b];
}
function image(n, at) {
  const out = new Uint8ClampedArray(n*n*4);
  for(let y=0;y<n;y++) for(let x=0;x<n;x++) out.set([...at(x,y),255],(y*n+x)*4);
  return out;
}
const atlas=image(512,terrain);
function mini(x,y,span) {
  return image(160,(i,j)=>{
    const r = Math.hypot(i-80,j-80);
    if (r>59) return [245,157,77]; // elements outside the usable circle
    if (r<14) return [14,193,253]; // player + waypoint
    const c=terrain(x+(i-80)*span/160,y+(j-80)*span/160);
    const noise=3*Math.sin(i*j);
    return c.map((v,k)=>v*.84+noise+8*k+(Math.abs(i-80)<80-j ? 15 : 0));
  });
}

test("calibrated 800p center, letterboxing, scaling and old settings", () => {
  const c=calibration();
  const box=cropWindow(1280,800,c);
  assert.equal(Math.round(box.x*1280),80);
  assert.equal(Math.round(box.y*800),31);
  assert.equal(Math.round(box.width*1280),119);
  assert.equal(box.height*800,119);
  assert.equal(cropWindow(2560,1600,c).width,box.width);
  assert.ok(cropWindow(1280,800,{...c, layout:"letterbox"}).y>box.y);
  assert.deepEqual(calibration({layout:"invalid",scale:999,dx:-200,dy:NaN}),{...c,scale:120,dx:-45});
});

test("map correlation handles the outdoor and city zoom, player movement and HUD occlusion",async()=>{
  for (const city of [false,true]) {
    const unit=city?1:2, size=unit*512;
    const locator=new Locator(atlas,512,{x:0,y:0,span:size},city);
    const span=city?119:357;
    const a=await locator.locate(mini(282,221,span/unit));
    assert.ok(a && Math.hypot(a.x-26*unit,a.y+35*unit)<6);
    const b=await locator.locate(mini(286,220,span/unit),a);
    assert.ok(b && Math.hypot(b.x-30*unit,b.y+36*unit)<5);
    assert.equal(await locator.locate(new Uint8ClampedArray(160*160*4),b),null);
    assert.equal(await locator.locate(mini(286,220,span/unit),b,()=>true),null);
  }
});

test("an outdoor minimap spanning 300 units can lock without a manual scale adjustment",async()=>{
  const locator=new Locator(atlas,512,{x:0,y:0,span:1024},false);
  const a=await locator.locate(mini(282,221,150));
  assert.ok(a && Math.hypot(a.x-52,a.y+70)<6);
  assert.ok(Math.abs(a.span-300)<9);
});

test("uniform or repeated terrain is insufficient for a fix",async()=>{
  const locator=new Locator(atlas,512,{x:0,y:0,span:1024},false);
  assert.equal(await locator.locate(image(160,()=>[60,110,90])),null);
  const repeat=(x,y)=>terrain(x%128,y%128);
  const duplicates=new Locator(image(512,repeat),512,{x:0,y:0,span:512},true);
  assert.equal(await duplicates.locate(image(160,(x,y)=>repeat(192+(x-80)*119/160,192+(y-80)*119/160))),null);
});

test("300-unit outdoor views reject repeated terrain within and across reference windows",async()=>{
  const repeat=(x,y)=>terrain(x%213,y);
  const ref=new Locator(image(512,repeat),512,{x:0,y:0,span:1024},false);
  // The two identical patches fall between different coarse search positions.
  const copy=image(160,(i,j)=>repeat(107+(i-80)*150/160,154+(j-80)*150/160));
  assert.equal(await ref.locate(copy),null);

  const near=region(0,0), far=region(6400,0,512,0);
  const frame=mini(212,233,300);
  const first=await near.locate(frame);
  assert.ok(first && Math.hypot(first.x-212,first.y-233)<6);
  assert.equal(await locateAmong([near,far],frame),null);
  assert.equal(await locateAmong([far,near],frame,first,()=>false,1,true),null);
});

// Two shorelines with similar colours. Only one has the right bends in
// the paths and ridges. The fan and pins are drawn only on the minimap.
function landscape(x,y,coast=false,shift=0) {
  const sand=coast && x<117+Math.sin(y/31)*17+Math.cos(y/12)*4
  if(sand)return [55,110,123]
  const a= Math.sin((x+shift)/13)*Math.cos((y+shift)/19)+.6*Math.cos((2*x+y)/19)
  const edge=Math.abs(y-163-17*Math.cos(x/19)-x*.07+shift)<3 ? -32 : 0
  const path=Math.abs(x-149-10*Math.cos(y/11)+.06*y-shift)<4 ? 27:0
  const h=9*a+path+edge
  return [116+h,148+h*.9,75+h*.7]
}
function occupied(x,y,span,coast=false){
  const pins=[[36,71],[101,98],[52,114],[121,56],[104,44]]
  return image(160,(i,j)=>{
    if(Math.hypot(i-80,j-80)<13)return [0,209,247];
    for(const [u,v]of pins) {
      const d=Math.abs(i-u)+Math.abs(j-v);
      if(d<8)return [255,255,255]
      if(d<10)return [34,46,54]
    }
    const fan=80-j>Math.abs(i-80)*1.1 ? 24:0;
    return landscape(x+(i-80)*span/320,y+(j-80)*span/320,coast).map((v,k)=>v+fan+2*k)
  })
}

test("masked minimap details distinguish a coast and a faint path from similar terrain",async()=>{
  const keep=sampleIndices();
  for (const coast of [true,false]) {
    const map=new Locator(image(512,(x,y)=>landscape(x,y,coast)),512,{x:0,y:0,span:1024},false);
    const decoy=new Locator(image(512,(x,y)=>landscape(x,y,coast,117)),512,{x:1920,y:0,span:1024},false);
    for (const span of [300,357]) {
      let prior;
      const lock=new Lock();
      for (let i=0;i<4;i++) {
        const raw=occupied(145+i,182,span,coast);
        const sparse=new Uint8ClampedArray(raw.length);
        for (const p of keep) sparse.set(raw.subarray(p*4,p*4+4),p*4);
        const fix=await locateAmong([decoy,map],sparse,prior,undefined,1,i===1);
        assert.ok(fix && Math.hypot(fix.x+222-i*2,fix.y+148)<6,JSON.stringify({coast,span,i,fix}));
        assert.ok(Math.abs(fix.span-span)<12);
        assert.equal(!!lock.update(fix,100+i*150),i>0);
        prior=fix;
      }
      assert.equal(await decoy.locate(occupied(145,182,span,coast)),null);
    }
  }
});

test("an icon-covered flat fill or blank patch cannot produce a landmark fix",async()=>{
  const map=new Locator(atlas,512,{x:0,y:0,span:1024},false);
  const frame=image(160,(x,y)=>Math.hypot(x-80,y-80)<14 ? [20,195,254] :
    (x%32<8 && y%41<9) ? [253,254,254] : [100,153,75]);
  assert.equal(await map.locate(frame),null);
});

test("two consistent fixes to acquire, no stale directions, reacquire after teleport",()=>{
  const lock=new Lock();
  const a={x:0,y:0,span:357,score:.8,margin:.12};
  assert.equal(lock.update(a,0),null);
  assert.equal(lock.update(a,0),null);
  assert.equal(lock.stable,false);
  assert.ok(lock.update({...a,x:3},400));
  assert.equal(lock.stable,true);
  assert.equal(lock.update(null,800),null);
  assert.equal(lock.stable,false);
  assert.equal(lock.update(a,1200),null);
  assert.ok(lock.update(a,1600));
  const jump={...a,x:190};
  assert.equal(lock.update(jump,2000),null);
  assert.ok(lock.update(jump,2400));
  assert.equal(lock.update(jump,5000),null);
  lock.update(null,5400);
  lock.update(null,5800);
  assert.equal(lock.hint,undefined);
});

test("identical measurements settle exactly after a stop without masking the next step",()=>{
  const lock=new Lock();
  const fix={x:577,y:-233,span:300,score:.9,margin:.11};
  lock.update({...fix,x:fix.x-3,y:fix.y+4},0);
  for(let i=1;i<=10;++i) lock.update(fix,40*i);
  assert.deepEqual(lock.hint,fix);
  assert.ok(lock.update({...fix,y:fix.y-1},440).y<fix.y);
  assert.equal(lock.update(null,480),null);
});

test("turn instructions wrap across north and avoid a direction when already near",()=>{
  const from={x:0,y:0}, north={x:0,y:-50};
  assert.equal(bearing(from,north),0);
  assert.equal(bearing(from,{x:90,y:0}),90);
  assert.equal(turnCue(from,north,354),"直行");
  assert.equal(turnCue(from,north,300),"右转 60°");
  assert.equal(turnCue(from,north,53),"左转 55°");
  assert.equal(turnCue(from,north,181),"向后转");
  assert.equal(turnCue(from,north,null),"往北");
  assert.equal(turnCue(from,{x:3,y:2},124),"已在目标附近");
});

function region(x, y, n=512, terrainX=x) {
  const unit = 1024/n;
  const data=image(n,(i,j)=>terrain(terrainX+(i-n/2)*unit,y+(j-n/2)*unit));
  return new Locator(data,n,{x,y,span:1024},false);
}

test("public targets and anchors produce overlapping, bounded and deduplicated windows",()=>{
  const pins=[{x:80,y:42}, {x:1292,y:648}, {x:-650,y:-645}, {x:NaN,y:1}];
  const areas=referenceAreas({x:318,y:241},{x:388,y:288},pins);
  assert.deepEqual(areas.slice(0,2), [{x:0,y:0,span:1024},{x:640,y:0,span:1024}]);
  assert.equal(areas.length,4);
  assert.ok(areas.every(a=>Math.max(Math.abs(a.x),Math.abs(a.y)) < 1500));
  assert.ok(areas.some(a=>a.x===-640 && a.y===-640));
  assert.deepEqual(pins[0],{x:80,y:42});
});

test("public map entries with no nearby waypoint are covered even before selecting them",()=>{
  const atlas=JSON.parse(readFileSync(new URL("../src/atlas.json",import.meta.url),"utf8"));
  const plans=buildPlans(atlas);
  assert.equal(plans.filter(p=>p.kind==="mixed").length,8);
  for (const p of plans) {
    const {start,points}=p.all;
    const cells=referenceAreas(points[0],start,[...p.anchors,...publicCells(points)]);
    assert.equal(new Set(cells.map(c=>c.x+"/"+c.y)).size,cells.length);
    for (const point of points) {
      assert.ok(cells.some(c=>Math.max(Math.abs(c.x-point.x),Math.abs(c.y-point.y))<=320),p.label+"/"+point.id);
    }
  }
});

test("seam duplicates agree while a second distant copy must block the fix", async()=>{
  const first=region(0,0), second=region(640,0);
  const frame=mini(314,230,357);
  const found=await locateAmong([first,second],frame);
  assert.ok(found && Math.hypot(found.x-314,found.y-230)<6);
  const next=await locateAmong([first,second],mini(336,230,357),found);
  assert.ok(next && Math.hypot(next.x-336,next.y-230)<6);
  const distant=region(6400,0,512,0);
  assert.equal(await locateAmong([first,distant],frame),null);
  // A chart arriving just after the first scan is still allowed to veto it.
  assert.equal(await locateAmong([first,distant],frame,found,()=>false,1,true),null);
  const overlap=region(640,0,512,0);
  assert.equal(await locateAmong([first,overlap],frame,found,()=>false,1,true),null);
  assert.equal(await locateAmong([overlap,first],frame,found,()=>false,1,true),null);
  assert.ok(await locateAmong([first,second],frame,found,()=>false,1,true));
  assert.equal(await locateAmong([first,second],frame,undefined,()=>true),null);
});

test("regional scans accept both city and outdoor zoom independent of item type",async()=>{
  const ref=region(0,0);
  for(const [span,scale] of [[119,1],[119,.82],[357,1.18]]) {
    const result=await locateAmong([ref],mini(212,233,span*scale),undefined,()=>false,scale);
    assert.ok(result && Math.hypot(result.x-212,result.y-233)<6);
  }
  for (const side of [224,256]) {
    const compact=region(0,0,side);
    const loc=await locateAmong([compact],mini(104,190,357));
    assert.ok(loc && Math.hypot(loc.x-104,loc.y-190)<7);
  }
});

test("transparent map holes and nonsensical or low-quality measurements are never promoted",async()=>{
  const hidden=new Uint8ClampedArray(atlas);
  for(let i=3;i<hidden.length;i+=4)hidden[i]=0;
  const empty=new Locator(hidden,512,{x:0,y:0,span:512},true);
  assert.equal(await empty.locate(mini(130,198,119)),null);
  assert.equal(await empty.locate(new Uint8ClampedArray(7)),null);
  const lock=new Lock();
  for(const f of [
    {x:NaN,y:2,span:119,score:.9,margin:.3},
    {x:1,y:2,span:357,score:.31,margin:.1},
    {x:1,y:2,span:119,score:.95,margin:.01},
  ]) {
    assert.equal(lock.update(f,0),null);
    assert.equal(lock.update(f,390),null);
  }
});
