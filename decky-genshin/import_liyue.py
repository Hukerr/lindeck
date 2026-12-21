"""Rebuild the small, public Liyue supplements independently of the video guides."""

from collections import Counter
import json
from pathlib import Path

from import_atlas import (DEFAULT_ATLAS, Place, coord, encode, fetch, label_index,
                          partition_index, region_for)

SRC = Path(__file__).resolve().parent / "src"


def surface():
    original = json.loads(DEFAULT_ATLAS.read_bytes())
    meta = fetch("metadata")["detail_v2"]
    if meta["map_version"] != original["mapVersion"]:
        raise ValueError("Update the base atlas before changing its Liyue overlay")
    areas, regions = partition_index(fetch("locations"), {2: "璃月"})
    ids = {row[0] for row in original["points"]}
    labels = {184: "老石", 554: "苍灵鲤"}
    points = []
    for pin in fetch("pins"):
        label = pin["label_id"]
        if label not in labels or pin["display_state"] != 1:
            continue
        i = pin["id"]
        x, y = coord(pin["x_pos"]), coord(pin["y_pos"])
        area, _ = region_for(regions[2], x, y)
        if i in ids or pin["area_id"] != 2 or area.id not in areas:
            raise ValueError(f"Invalid Liyue collectible {i}")
        ids.add(i)
        points.append([i, x, y, 130 if label == 184 else area.id, label, pin["icon_sign"]])
    if Counter(row[4] for row in points) != {184: 9, 554: 50}:
        raise ValueError("Review changed counts for Archaic Stone and Spirit Carp")
    return dict(mapId=2, mapVersion=original["mapVersion"],
                labels=[[i, "extra", name] for i, name in labels.items()], points=sorted(points))


# The public label 357 covers two distinct resources. IDs below are the
# three ore descriptions, independently checked against v1/map/point/info.
ORE = {26455, 25560, 25550}
MINE = "地下矿区"
LANDINGS = {
    25265: "临时主矿道·入口", 25266: "临时主矿道·营地", 25267: "临时主矿道·高台",
    25264: "巨蛇岩洞", 25268: "巨渊主矿区·北", 25269: "巨渊主矿区·南",
    25277: "崎岖石厅·上层", 25276: "崎岖石厅·下层", 26463: "无名遗迹·倒悬",
    25270: "地下水泽", 25275: "南侧钟楼", 25274: "勘探队营地",
    25271: "荧光狭道", 25273: "深处通道", 25272: "巨渊深处·高台",
}


def mine():
    meta = fetch("metadata", 9)
    geo = meta["detail_v2"]
    if (meta["id"] != 9 or meta["name"] != "层岩巨渊·地下矿区"
            or geo["origin"] != [2016, 1956] or geo["total_size"] != [4096, 4096]
            or geo["map_version"] != "96733f1194aed673f3cdafee4f56b2d2"):
        raise ValueError("Review the underground projection and CHASM_META first")
    parent = next(row for row in fetch("locations", 9) if int(row["id"]) == 137)
    places = [(Place.parse(child), []) for child in parent["children"]]
    names = {place.id: place.name for place, _ in places}
    names[137] = "巨渊深处"
    categories = fetch("categories", 9)
    labels, _ = label_index(categories)
    labels.update({357: ("extra", "流明晶石"), -357: ("extra", "流明石原矿"),
                   359: ("extra", "石堆藏物箱")})
    points, seen, anchors, used = [], set(), set(), set()
    for pin in fetch("pins", 9):
        i, label = pin["id"], pin["label_id"]
        if label not in labels or pin["display_state"] != 1:
            continue
        if not 0 < i < 10_000_000 or i in seen or pin["area_id"] != 6:
            raise ValueError(f"Invalid underground marker {i}")
        seen.add(i)
        if i in ORE:
            if label != 357:
                raise ValueError(f"Check Lumenstone Ore {i}")
            label = -357
        x, y = coord(pin["x_pos"]), coord(pin["y_pos"])
        if not (0 <= x + 2016 < 4096 and 0 <= y + 1956 < 4096):
            raise ValueError(f"Marker out of bounds {i}")
        place, _ = region_for(places, x, y)
        # The western tunnel and final arena have no child search rectangle.
        area = 137 if x < -370 and y > 0 else place.id
        row = [90_000_000 + i, x, y, area, label, pin["icon_sign"]]
        if label == 3:
            anchors.add(i)
            row.append(LANDINGS[i])
        points.append(row)
        used.add(label)
    expected = Counter(waypoint=15, chest=90, puzzle=96, extra=111)
    if (anchors != set(LANDINGS) or not ORE <= seen or
            Counter(labels[p[4]][0] for p in points) != expected or
            Counter(p[4] for p in points if p[4] in (357, 359)) != {357: 80, 359: 28}):
        raise ValueError("Review the mine routes before updating the atlas")
    return dict(mapId=9, mapVersion=geo["map_version"],
                areas=[[i, MINE, name] for i, name in sorted(names.items())],
                labels=[[i, *labels[i]] for i in sorted(used)], points=sorted(points))


def main():
    data = {"liyueExtras": surface(), "chasm": mine()}
    for name, snapshot in data.items():
        target = SRC / f"{name}.json"
        target.write_bytes(encode(snapshot))
        print(target, snapshot["mapVersion"], len(snapshot["points"]))


if __name__ == "__main__":
    main()
