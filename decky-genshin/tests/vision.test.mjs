import assert from "node:assert/strict";
import test from "node:test";
import { calibration, cropWindow, Locator, Lock, bearing, turnCue } from "../src/vision.ts";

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

test("uniform or repeated terrain is insufficient for a fix",async()=>{
  const locator=new Locator(atlas,512,{x:0,y:0,span:1024},false);
  assert.equal(await locator.locate(image(160,()=>[60,110,90])),null);
  const repeat=(x,y)=>terrain(x%128,y%128);
  const duplicates=new Locator(image(512,repeat),512,{x:0,y:0,span:512},true);
  assert.equal(await duplicates.locate(image(160,(x,y)=>repeat(192+(x-80)*119/160,192+(y-80)*119/160))),null);
});

test("two consistent fixes to acquire, no stale directions, reacquire after teleport",()=>{
  const lock=new Lock();
  const a={x:0,y:0,span:357,score:.8,margin:.12};
  assert.equal(lock.update(a,0),null);
  assert.ok(lock.update({...a,x:3},400));
  assert.equal(lock.update(null,800),null);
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
