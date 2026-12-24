"""Look for the game's quest diamond, not a compass heading or a map coordinate."""
from __future__ import annotations

import math
import re

# Small bright cores. Scan only the blue component (gold uses the red one).
BRIGHT = re.compile(rb"[\xd0-\xff]{1,9}")


def _tone(b, g, r):
    if b >= 214 and 122 <= r <= 217 and g >= 177 and b - r >= 27 and g - r > 10 and b - g < 68:
        return "blue"
    if r >= 223 and g >= 172 and g - b > 35 and r - g < 80:
        return "gold"
    if b >= 224 and r > 170 and r - g >= 8 and b - g > 30:
        return "purple"
    return ""


def _diamond(img, pitch, x, y, kind, radius):
    i = 4*x + pitch*y
    b, g, r = img[i:i+3]
    core = b if kind != "gold" else r
    # Four coloured arms, a darker outer ring and a bright centre. Reject white
    # lettering, horizon lines, solid bars and the cyan four-leaf sigils.
    arm = max(2, round(radius * .55))
    outer = radius + 2
    contrast = coloured = outside = 0
    for step in (-4, 4, pitch, -pitch):
        j = i + step * arm
        b, g, r = img[j:j+3]
        contrast += core - (r if kind == "gold" else b)
        if kind == "blue":
            coloured += b - r > 34 and 20 < b - g < 101 and b >= 111
        elif kind == "gold":
            coloured += r - b > 45 and 7 < r - g < 119 and r >= 148
        else:
            coloured += b - g > 40 and r - g > 8 and b > 132
        j = i + step * outer
        b, g, r = img[j:j+3]
        outside += (r if kind == "gold" else b) < core - 52
    if coloured != 4 or contrast < 113 or outside < 3:
        return False
    channel = 2 if kind == "gold" else 0
    edge = max(4, round(radius*.77))
    strength = sum(img[i+channel+edge*d] for d in (4, -4, pitch, -pitch))
    corners = sum(img[i+channel+edge*d] for d in (pitch+4, pitch-4, -pitch+4, -pitch-4))
    return strength > 530 and strength - corners > 105


def _area(image, pitch, cx, cy, scale):
    """Locate an outlined gold search area, not yellow land or the camera cone."""
    radius = int(.37*scale)
    samples = []
    for y in range(cy-radius, cy+radius):
        base = y*pitch
        for x in range(cx-radius, cx+radius):
            i = base+4*x
            r = image[i+2]
            if r < 144:
                continue
            b, g = image[i], image[i+1]
            if not (r-b >= 51 and 4 < r-g < 86 and g-b > 23):
                continue
            if (x-cx)**2 + (y-cy)**2 > radius**2:
                continue
            # The outline is thin even over grass and sand.
            if any(r - max(image[i+2+d],image[i+2-d]) >= 17 for d in (12,3*pitch)):
                samples.append((x-cx,y-cy))
    n = len(samples)
    if not 27 <= n <= 470:
        return None
    circles = []
    for j in range(min(n,80)):
        a,b = samples[j*n//min(80,n)]
        c,d = samples[(j*73+19)%n]
        e,f = samples[(j*29+7)%n]
        # Circumcircle from three widely separated rim pixels.
        det = 2*((c-a)*(f-b)-(d-b)*(e-a))
        if abs(det) < 95:
            continue
        p,q = c*c+d*d-a*a-b*b, e*e+f*f-a*a-b*b
        x,y = (p*(f-b)-q*(d-b))/det, (q*(c-a)-p*(e-a))/det
        r = ((x-a)**2+(y-b)**2)**.5
        if not 9 <= r <= .24*scale or x*x+y*y >= radius*radius:
            continue
        sectors = set()
        hits = 0
        low, high = (r-1.55)**2, (r+1.55)**2
        for u,v in samples:
            if low < (u-x)**2+(v-y)**2 < high:
                hits += 1
                sectors.add(round(math.atan2(v-y,u-x)*6/math.pi)%12)
        if len(sectors) >= 9 and hits >= max(26, r*1.75):
            circles.append((hits,x,y))
    if len(circles) < 2:
        return None
    _,x,y = max(circles)
    if any(abs(x-u)+abs(y-v)>7 for _,u,v in circles):
        return None
    return x,y


def _player(image, pitch, left, top):
    # The HUD and the map can have different horizontal scaling. Validate
    # the origin with the cyan player icon before using a map offset.
    cx, cy = round(left + .42*top), round(.46*top)
    rx, ry = round(.18*top), round(.085*top)
    pixels = []
    for y in range(cy-ry, cy+ry+1):
        for x in range(cx-rx, cx+rx+1):
            i = y*pitch + 4*x
            b, g, r = image[i:i+3]
            if b > 185 and g > 154 and b-r >= 70 and g-r >= 62 and -6 < b-g < 75:
                pixels.append((x, y))
    n = len(pixels)
    if not .001 * top**2 <= n <= .007 * top**2:
        return None
    xs, ys = zip(*pixels)
    if any(not top*.029 <= max(samples)-min(samples) <= top*.117 for samples in (xs, ys)):
        return None
    return round(sum(xs)/n), round(sum(ys)/n)


def _quadrant(dx, dy, scale):
    if .105*scale <= (dx*dx+dy*dy)**.5 < .46*scale:
        ew = "左" if dx < -.071*scale else "右" if dx > .071*scale else ""
        ns = "上" if dy < -.071*scale else "下" if dy > .071*scale else ""
        if ew or ns:
            return "小地图 · " + ew + ns
    return ""


def marker(image, width, height):
    """Scaled BGRx view. Return no direction unless one matching icon is visible."""
    if min(width, height) < 400 or width < height * .75 or len(image) != 4*width*height:
        return ""
    pitch = 4*width
    # The ribbon icon is our colour reference. It is never a destination.
    votes = {}
    for y in range(round(.215*height), round(.345*height)):
        row = image[y*pitch:(y+1)*pitch]
        for x in range(max(15, round(.018*width)), round(.094*width)):
            kind = _tone(*row[4*x:4*x+3])
            if kind and any(_diamond(image, pitch, x, y, kind, r) for r in (9, 7, 11)):
                votes.setdefault(kind, []).append((x,y))
    if not votes:
        return ""
    # A few bright grass/lettering pixels can sit left of the real ribbon.
    # Prefer its dense core. Never pick an isolated leftmost pixel.
    kind = max(votes, key=lambda k: len(votes[k]))
    core = votes[kind]
    if len(core) < 3 or len(core) > 90 or max(x for x,y in core)-min(x for x,y in core) > 10:
        return ""
    if max(y for x,y in core)-min(y for x,y in core) > 10:
        return ""
    left = round(sum(x for x,y in core)/len(core))
    top = round(sum(y for x,y in core)/len(core))
    offset = 2 if kind == "gold" else 0
    found, mini = [], []
    for y in range(round(.058*height), round(.84*height), 2):
        row = image[y*pitch+offset:(y+1)*pitch:4]
        for match in BRIGHT.finditer(row):
            x = (match.start()+match.end())//2
            if x < 15 or x >= width-15 or (x >= width*.866 and y < .59*height):
                continue
            inset = x < left+height*.24 and y < top-12
            if (x < width*.245 and top - 13 < y < .41*height) or abs(x-left)+abs(y-top) < 28:
                continue
            i = pitch*y+4*x
            if _tone(*image[i:i+3]) != kind:
                continue
            matches = mini if inset else found
            if any(abs(x-a)+abs(y-b) <= 16 for a,b in matches):
                continue
            if any(_diamond(image, pitch, x, y, kind, r) for r in ((6, 7, 8) if inset else (9, 11, 7, 13))):
                matches.append((x, y))
                if len(found) > 1:
                    return ""
    if found:
        fraction = found[0][0] / width
        if fraction < .42:
            return "← 画面左侧"
        if fraction > .58:
            return "画面右侧 →"
        return "↑ 画面中央"
    center = _player(image, pitch, left, top)
    if not center:
        return ""
    cx, cy = center
    if len(mini) == 1:
        return _quadrant(mini[0][0]-cx, mini[0][1]-cy, top)
    if not mini:
        area = _area(image, pitch, cx, cy, top)
        if area:
            return _quadrant(*area, top)
    return ""
