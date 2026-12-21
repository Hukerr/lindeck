"""Build a small offline point index from the public Teyvat map, with no login.

Only the map, region, location, label and point list APIs are read. No point
details, routes, author content, images or raw API responses are downloaded
separately or written to disk. Python 3.10+, standard library only.
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import gzip
import json
import math
from pathlib import Path
import tempfile
from urllib.request import Request, urlopen


SOURCE = "https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/"
QUERY = "?map_id=2&app_sn=ys_obc&lang=zh-cn"
ENDPOINTS = {
    "metadata": ("v3/map/info", "info"),
    "nations": ("v1/map/get_area_pageLabel", "list"),
    "locations": ("v1/map/map_anchor/list", "list"),
    "categories": ("v2/map/label/tree", "tree"),
    "pins": ("v3/map/point/list", "point_list"),
}
DEFAULT_ATLAS = Path(__file__).resolve().parent / "src" / "atlas.json"
CHESTS = {17, 44, 45, 46, 269}
TRAVEL = {2: "statue", 3: "waypoint"}
CRIMSON_AGATE = 141
EXTRA_LABELS = {CRIMSON_AGATE: "绯红玉髓", 356: "旋曜玉帛"}
MAX_RESPONSE = 64 * 1024 * 1024


def fetch(key, map_id=2):
    path, field = ENDPOINTS[key]
    query = QUERY if map_id == 2 else f"?map_id={int(map_id)}&app_sn=ys_obc&lang=zh-cn"
    request = Request(SOURCE + path + query, headers={
        "Referer": "https://act.mihoyo.com/",
        "User-Agent": "LinDeckGenshinRoutes/0.2",
        "Accept-Encoding": "gzip",
    })
    with urlopen(request, timeout=50) as response:
        if not response.geturl().startswith(SOURCE):
            raise ValueError(f"Unexpected API redirect for {path}")
        stream = gzip.GzipFile(fileobj=response) if response.headers.get("Content-Encoding") == "gzip" else response
        body = stream.read(MAX_RESPONSE + 1)
    if len(body) > MAX_RESPONSE:
        raise ValueError(f"Oversized {path} response")
    data = json.loads(body)
    if data.get("retcode") != 0:
        raise ValueError(f"{path} returned {data.get('retcode')}")
    return data["data"][field]


def label_index(categories):
    labels, counts = {}, {}
    for group in categories:
        for item in group["children"]:
            label = item["id"]
            name = item["name"]
            if group["id"] == 1 and label in TRAVEL:
                kind = TRAVEL[label]
            elif group["id"] == 4 and label in EXTRA_LABELS:
                if name != EXTRA_LABELS[label]:
                    raise ValueError(f"Unexpected collectible name for label {label}")
                kind = "extra"
            elif group["id"] == 4 and name.endswith("神瞳"):
                kind = "oculus"
            elif group["id"] == 13 and label in CHESTS:
                kind = "chest"
            elif group["id"] == 186 and label != 547:  # Exclude local legends.
                kind = "puzzle"
            else:
                continue
            if label in labels or not name:
                raise ValueError(f"Ambiguous label {label}")
            labels[label] = (kind, name)
            counts[label] = item["point_count"]
    return labels, counts


@dataclass(frozen=True)
class Place:
    id: int
    name: str
    x: float
    y: float
    rx: float
    ry: float

    @classmethod
    def parse(cls, raw):
        l, t, r, b = (raw[key] for key in ("l_x", "l_y", "r_x", "r_y"))
        if l >= r or t >= b or not raw["name"]:
            raise ValueError(f"Invalid location bounds for {raw['id']}")
        return cls(int(raw["id"]), raw["name"], (l+r)/2, (t+b)/2, (r-l)/2, (b-t)/2)

    def distance(self, x, y):
        return math.hypot(max(0, abs(x-self.x) - self.rx), max(0, abs(y-self.y) - self.ry))

    def radial(self, x, y):
        return math.hypot((x-self.x) / self.rx, (y-self.y) / self.ry)


def partition_index(locations, nations):
    partitions = defaultdict(list)
    areas = {}
    for raw in locations:
        nation = raw["area_id"]
        if nation not in nations or int(raw["map_id"]) != 2:
            continue
        place = Place.parse(raw)
        if place.id in areas:
            raise ValueError(f"Duplicate region id {place.id}")
        areas[place.id] = (nations[nation], place.name)
        partitions[nation].append((place, [Place.parse(child) for child in raw["children"]]))
    return areas, partitions


def region_for(choices, x, y):
    # Nation is always the point's official area_id. The location rectangles
    # are search extents, not borders. Some small places lie outside their parent.
    def score(item):
        area, landmarks = item
        inside = [p.radial(x, y) for p in landmarks if p.distance(x, y) == 0]
        if inside:
            return 0, min(inside), area.id
        return 1, area.distance(x, y) + area.radial(x, y) * 48, area.id
    return min(choices, key=score)


def anchor_name(area, landmarks, x, y):
    place = min(landmarks, key=lambda p: (p.distance(x, y), p.radial(x, y), p.id), default=area)
    if place.distance(x, y) > 140:
        place = area
    if place.radial(x, y) < 0.34 and place != area:
        return place.name
    angle = math.atan2(y-place.y, x-place.x)
    side = ("东", "东南", "南", "西南", "西", "西北", "北", "东北")[round(angle*4/math.pi) % 8]
    return place.name + "·" + side


def coord(value):
    if type(value) not in (float, int) or not math.isfinite(value):
        raise ValueError("Invalid coordinate")
    rounded = round(value, 2)
    return int(rounded) if int(rounded) == rounded else rounded


def build(metadata, nations, categories, locations, pins):
    if metadata["id"] != 2:
        raise ValueError("This import is only for Teyvat map_id=2")
    info = metadata["detail_v2"]
    ox, oy = info["origin"]
    width, height = info["total_size"]
    countries = {n["id"]: n["name"] for n in nations if n["map_id"] == 2}
    areas, partitions = partition_index(locations, countries)
    labels, totals = label_index(categories)
    seen, used, counts = set(), set(), Counter()
    points = []
    skipped = []
    for point in pins:
        pid, label, nation = point["id"], point["label_id"], point["area_id"]
        if label not in labels or point["display_state"] != 1:
            continue
        counts[label] += 1
        if type(pid) is not int or pid <= 0 or pid in seen:
            raise ValueError(f"Duplicate or invalid point {pid}")
        seen.add(pid)
        if nation not in countries:
            if label in EXTRA_LABELS:
                raise ValueError(f"Missing nation for collectible {pid}")
            skipped.append(pid)
            continue
        if not partitions[nation]:
            raise ValueError(f"No official locations for {countries[nation]}")
        x, y = coord(point["x_pos"]), coord(point["y_pos"])
        if not (0 <= x + ox < width and 0 <= y + oy < height):
            raise ValueError(f"Point {pid} outside atlas")
        sign = point["icon_sign"]
        if type(sign) is not int or sign not in (0, 1, 2, 3):
            raise ValueError(f"Unknown icon_sign on {pid}")
        choices = partitions[nation]
        if label == CRIMSON_AGATE:
            # The generic rectangle heuristic places two border points outside
            # Dragonspine. This collectible belongs to that region exclusively.
            choices = [pair for pair in choices if pair[0].name == "龙脊雪山"]
            if countries[nation] != "蒙德" or len(choices) != 1:
                raise ValueError(f"No unique Dragonspine region for collectible {pid}")
        area, landmarks = region_for(choices, x, y)
        # A chest explicitly flagged as requiring a puzzle is not a free-standing one.
        kind, name = labels[label]
        if kind == "chest" and point.get("ext_attrs_map", {}).get("3") == 43:
            label = -label
            labels[label] = ("puzzle", name + "·微解谜")
        row = [pid, x, y, area.id, label, sign]
        if label in TRAVEL:
            row.append(anchor_name(area, landmarks, x, y))
        points.append(row)
        used.add(label)
    mismatch = {k: (v, counts[k]) for k, v in totals.items() if counts[k] != v}
    if mismatch:
        raise ValueError(f"Label totals and API point counts differ: {mismatch}")
    if skipped:
        print("No confirmed nation, excluded point IDs:", sorted(skipped))
    return {
        "mapId": 2,
        "mapVersion": info["map_version"],
        "areas": [[area, *data] for area, data in sorted(areas.items())],
        "labels": [[label, *labels[label]] for label in sorted(used)],
        "points": sorted(points),
    }


def summarize(atlas):
    nations = {area: country for area, country, _ in atlas["areas"]}
    kinds = {key: kind for key, kind, _ in atlas["labels"]}
    counts = defaultdict(Counter)
    for row in atlas["points"]:
        counts[nations[row[3]]][kinds[row[4]]] += 1
    return counts


def encode(atlas):
    # Keep one short row per line for reviewable, stable updates.
    def compact(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    prefix = compact({k: v for k, v in atlas.items() if k != "points"})[:-1]
    return (prefix + ',"points":[\n' + ",\n".join(map(compact, atlas["points"])) + "\n]}\n").encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DEFAULT_ATLAS)
    parser.add_argument("--check", action="store_true", help="Compare to the live API without replacing the file")
    args = parser.parse_args()
    with ThreadPoolExecutor(max_workers=3) as pool:
        atlas = build(**dict(zip(ENDPOINTS, pool.map(fetch, ENDPOINTS))))
    counts = summarize(atlas)
    if counts["蒙德"]["oculus"] < 66 or counts["璃月"]["oculus"] < 131:
        raise ValueError("Incomplete map: missing known Mondstadt or Liyue oculi")
    extra = Counter(row[4] for row in atlas["points"] if row[4] in EXTRA_LABELS)
    if extra[CRIMSON_AGATE] < 80 or extra[356] < 145:
        raise ValueError("Incomplete map: missing known Crimson Agates or Radiant Spincrystals")
    for nation, data in counts.items():
        print(nation, dict(data))
    payload = encode(atlas)
    print(atlas["mapVersion"], len(atlas["points"]), "points,", len(payload), "bytes")
    if args.check:
        if payload != args.out.read_bytes().replace(b"\r\n", b"\n"):
            raise SystemExit("Atlas differs from the latest data")
        return
    with tempfile.NamedTemporaryFile(dir=args.out.parent, delete=False) as temp:
        path = Path(temp.name)
        temp.write(payload)
    try:
        path.replace(args.out)
    finally:
        path.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
