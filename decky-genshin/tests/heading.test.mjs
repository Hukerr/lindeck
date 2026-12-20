import assert from "node:assert/strict";
import test from "node:test";
import { estimateHeading, calibrationOffset } from "../src/heading.ts";

// Synthetic polygons only. All dimensions are fractions of the crop.
function frame(angle, shape = "cyan", size = 160, noise = 0, shift = 0) {
  const pixels = new Uint8ClampedArray(size * size * 4);
  const sin = Math.sin(angle * Math.PI / 180), cos = Math.cos(angle * Math.PI / 180);
  let seed = 913;
  const random = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
  for (let j = 0; j < size * size; ++j) {
    const x = (j % size + 0.5 - size / 2 - shift) / (size / 16);
    const y = (size / 2 - Math.floor(j / size) - 0.5) / (size / 16);
    const f = x * sin + y * cos, w = Math.abs(x * cos - y * sin);
    let rgb = [82, 133, 94];
    if (noise) {
      if (Math.hypot(x - 1.72, y - 0.55) < 0.58) rgb = [94, 215, 255];
      if (Math.hypot(x, y + 1.54) < 0.85) rgb = [87, 158, 249];
      if (random() < 0.03) rgb = [7, 235, 249];
    }
    if (shape === "blue") {
      if (w < (1.1 - f) * 0.34 && f > -0.29 - w * 0.65) rgb = [31, 121, 247];
    } else if (shape === "disk" && Math.hypot(f, w) < 0.72) rgb = [96, 218, 247];
    else if (shape === "diamond" && w + Math.abs(f) < 1) rgb = [96, 218, 247];
    else if (shape === "cyan" || shape === "symmetric" || shape === "bright") {
      if (w < (1.18 - f) / Math.sqrt(3) && f > -0.6) rgb = [250, 252, 255];
      if (w < (1 - f) / Math.sqrt(3) && f > -0.5) {
        const tail = w < -f * 0.7;
        if (shape === "bright") rgb = tail ? [45, 252, 252] : [45, 237, 237];
        else rgb = shape === "cyan" && tail ? [102, 250, 253] : [104, 223, 253];
      }
    }
    for (let k = 0; k < 3; ++k) pixels[4 * j + k] = rgb[k] + noise * (random() - 0.5);
    pixels[4 * j + 3] = 255;
  }
  return pixels;
}

function check(angle, shape, size, noise, shift) {
  const result = estimateHeading(frame(angle, shape, size, noise, shift), size);
  assert.ok(result, `missing ${shape} at ${angle}°`);
  assert.ok(result.degrees >= 0 && result.degrees < 360);
  assert.ok(result.confidence >= 0.58 && result.confidence <= 1);
  const error = Math.abs((result.degrees - angle + 540) % 360 - 180);
  assert.ok(error < 8, `${angle}° expected, got ${result.degrees}°`);
}

test("clockwise compass angles, white border, other icons, noise and crop offsets", () => {
  for (const angle of [0, 23, 45, 90, 135, 180, 203, 225, 270, 315, 359]) {
    check(angle, "cyan", 160, 14, 2);
    check(angle, "cyan", 224, 8, -2);
  }
});

test("a bright tail still resolves all three corners when cyan channels brighten together", () => {
  for (let angle = 0; angle < 360; angle += 5) {
    check(angle, "bright", 160, 6, 1);
    assert.equal(estimateHeading(frame(angle, "symmetric", 160, 6), 160), null);
  }
});

test("a longer blue pointer with a rear notch needs no color accent", () => {
  for (const angle of [0, 65, 90, 180, 270, 330]) check(angle, "blue", 160, 10, 0);
});

test("calibration can find an off-centre player without relaxing live heading rules",()=>{
  for(const angle of [0,45,90,135,180,225,270,315]){
    const picture=frame(angle,"cyan",160,0,-24);
    const offset=calibrationOffset(picture);
    assert.ok(offset && Math.abs(offset.x+24)<1 && Math.abs(offset.y)<1,JSON.stringify({angle,offset}));
    assert.equal(estimateHeading(picture,160),null);
  }
  for(const shape of ["missing","disk","diamond","symmetric"]) assert.equal(calibrationOffset(frame(0,shape)),null);
  // A pale blue waypoint with the same geometry must not change a crop.
  const pale=frame(0,"cyan",160,0,18);
  for(let j=0;j<pale.length;j+=4) if(pale[j+2]===253) { pale[j]=152; pale[j+1]+=10; }
  assert.equal(calibrationOffset(pale),null);
  assert.ok(calibrationOffset(frame(120,"blue",160,0,18)));
  const pair=frame(0,"cyan",160,0,-24),other=frame(0,"cyan",160,0,24);
  for(let y=0;y<160;y++)pair.set(other.subarray((y*160+80)*4,(y+1)*160*4),(y*160+80)*4);
  assert.equal(calibrationOffset(pair),null);
  assert.equal(calibrationOffset(frame(0,"cyan",160,0,45)),null);
});

test("missing, transparent, off-center, symmetric and malformed frames are not headings", () => {
  for (const shape of ["missing", "disk", "diamond", "symmetric"]) {
    assert.equal(estimateHeading(frame(33, shape), 160), null, shape);
  }
  assert.equal(estimateHeading(frame(90, "cyan", 160, 0, 12), 160), null);
  assert.equal(estimateHeading(frame(180, "symmetric", 112), 112), null);
  const transparent = frame(0);
  for (let i = 3; i < transparent.length; i += 4) transparent[i] = 0;
  assert.equal(estimateHeading(transparent, 160), null);
  assert.equal(estimateHeading(transparent, 161), null);
  assert.equal(estimateHeading(new Uint8ClampedArray(0), 0), null);
});
