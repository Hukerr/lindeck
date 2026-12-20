// Screen coordinates: +x east, +y south. The minimap must be locked north-up.
// Only the central glyph is measured. The outer fan tracks the camera instead.
type Pixel = { x: number; y: number; tint: number };
type Heading = { degrees: number; confidence: number };
const clamp = (x: number) => Math.min(1, Math.max(0, x));

type Marker = Heading & { x: number; y: number };

function direction(points: Pixel[], size: number, cyan: boolean, calibrating: boolean): Marker | null {
  const area = points.length;
  if (area < Math.max(18, size * size * 0.0014) || area > size * size * 0.017) return null;
  const cx = points.reduce((s, p) => s + p.x, 0) / area;
  const cy = points.reduce((s, p) => s + p.y, 0) / area;
  const center = (size - 1) / 2;
  const offset = Math.hypot(cx - center, cy - center) / size;
  if (offset > (calibrating ? 0.23 : 0.035)) return null;

  // The three corners are often almost equidistant. The phase of the third
  // central moment of (north + i*east) gives their common angle modulo 120°.
  let real = 0, imag = 0, r2 = 0, r3 = 0;
  for (const p of points) {
    const n = cy - p.y, e = p.x - cx, rr = n * n + e * e;
    real += n * (n * n - 3 * e * e);
    imag += e * (3 * n * n - e * e);
    r2 += rr;
    r3 += rr * Math.sqrt(rr);
  }
  const triangularity = Math.hypot(real, imag) / r3;
  const density = area * area / (2 * Math.PI * r2);
  if (triangularity < 0.25 || density < 0.38 || density > 0.96) return null;

  const scale = Math.sqrt(area);
  const phase = Math.atan2(imag, real) / 3;
  const candidates: { angle: number; tint: number; shape: number }[] = [];
  for (let i = 0; i < 3; ++i) {
    const angle = phase + i * (2 * Math.PI / 3);
    const sin = Math.sin(angle), cos = Math.cos(angle);
    let axial = 0, tail = 0, body = 0, nt = 0, nb = 0;
    let back = 0, left = 0, right = 0;
    for (const p of points) {
      const n = cy - p.y, e = p.x - cx;
      const along = n * cos + e * sin, across = e * cos - n * sin;
      axial += along * along - across * across;
      // A greener wedge at the rear distinguishes the player from three
      // equally plausible directions. Ignore the rim, where white, terrain
      // and nearby icons tend to bleed into resampled pixels.
      if (n * n + e * e < area * 0.19) {
        if (Math.abs(across) < -along * 0.65) { tail += p.tint; ++nt; }
        else { body += p.tint; ++nb; }
      }
      if (Math.abs(across) < scale * 0.085) back = Math.max(back, -along);
      if (across < -scale * 0.26) left = Math.max(left, -along);
      if (across > scale * 0.26) right = Math.max(right, -along);
    }
    const tint = nt >= 3 && nb > 0 ? tail / nt - body / nb : 0;
    // A monochrome, more elongated pointer can instead have a central notch.
    const notch = clamp((Math.min(left, right) - back) / scale - 0.06);
    const shape = axial / r2 + 1.6 * notch;
    candidates.push({ angle, tint, shape });
  }
  const colored = candidates.some(c => c.tint > (cyan ? 6 : 9));
  const score = (c: typeof candidates[number]) =>
    colored ? c.tint / (cyan ? 24 : 30) + 0.22 * c.shape : c.shape;
  candidates.sort((a, b) => score(b) - score(a));
  const [best, next] = candidates;
  const gap = score(best) - score(next);
  if (gap < 0.23 || (!colored && best.shape < 0.2)) return null;
  const confidence = 0.45 + 0.28 * clamp((triangularity - 0.25) / 0.3)
    + 0.27 * clamp(gap / (colored ? 0.8 : 0.45)) - (calibrating ? 0 : 0.13 * offset / 0.035);
  if (confidence < (calibrating ? 0.7 : 0.58)) return null;
  return { degrees: (best.angle * 180 / Math.PI + 360) % 360, confidence, x:cx-center, y:cy-center };
}

/** Estimate character heading in degrees clockwise from north, or abstain. */
export function estimateHeading(rgba: Uint8ClampedArray, size: number): Heading | null {
  const mark = findMarker(rgba, size, false);
  return mark && { degrees:mark.degrees, confidence:mark.confidence };
}

// Only an explicit calibration may look outside the normal centre mask.
// Return the offset in preview pixels, never a live heading or position.
export function calibrationOffset(rgba: Uint8ClampedArray) {
  const mark = findMarker(rgba, 160, true);
  return mark && { x:mark.x, y:mark.y };
}

function findMarker(rgba: Uint8ClampedArray, size: number, calibrating: boolean): Marker | null {
  if (!Number.isInteger(size) || size < 48 || rgba.length !== 4 * size * size) return null;
  const origin = Math.floor(size * (calibrating ? 0.18 : 0.36));
  const side = size - origin * 2;
  const mask = new Uint8Array(side * side);
  const queue = new Int32Array(mask.length);
  const index = (j: number) => 4 * ((origin + Math.floor(j / side)) * size + origin + j % side);
  // Keep cyan and deeper blue separate: merging the two can attach a
  // neighboring waypoint, or a whole body of water, to the player marker.
  for (let j = 0; j < mask.length; ++j) {
    const k = index(j);
    const r = rgba[k], g = rgba[k + 1], b = rgba[k + 2];
    if (rgba[k + 3] < 170 || b < 175 || b - r < 74 || g > b + 26) continue;
    if (g >= 169 && g - r >= 71 && b >= 199) mask[j] = 1;
    else if (b - r >= 112 && b - g >= 50 && g >= r - 16) mask[j] = 2;
  }
  let result: Marker | null = null;
  for (let j = 0; j < mask.length; ++j) {
    const kind = mask[j];
    if (!kind) continue;
    let end = 1, edge = false;
    queue[0] = j;
    mask[j] = 0;
    const points = [];
    for (let cursor = 0; cursor < end; ++cursor) {
      const pos = queue[cursor];
      const x = pos % side, y = Math.floor(pos / side);
      if (!x || !y || x === side - 1 || y === side - 1) { edge = true; continue; }
      const k = index(pos);
      // On the cyan glyph the rear wedge brightens both G and B. Subtracting
      // blue cancels the cue on a scaled or compressed minimap. Compare G
      // within the same glyph. Deep blue pointers retain the hue test.
      const tint = kind === 1 ? rgba[k + 1] : rgba[k + 1] - rgba[k + 2];
      points.push({ x: origin + x, y: origin + y, tint });
      for (const next of [pos - 1, pos + 1, pos - side, pos + side]) {
        if (mask[next] !== kind) continue;
        if (kind === 2 && Math.abs(rgba[index(next)] - rgba[k]) > 44) continue;
        queue[end++] = next;
        mask[next] = 0;
      }
    }
    if (edge) continue;
    const found = direction(points, size, kind === 1, calibrating);
    if (!found) continue;
    if (calibrating && kind===1) {
      // The wider search also sees pale, triangular waypoint highlights.
      // Require a saturated blue core before allowing a saved offset.
      let strong=0;
      for (const p of points) {
        const k=4*(p.y*size+p.x);
        if (rgba[k+2]-rgba[k]>=112) ++strong;
      }
      if (strong*2<points.length) continue;
    }
    if (result) return null;
    result = found;
  }
  return result;
}
