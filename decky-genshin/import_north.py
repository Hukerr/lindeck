"""Validate the northern routes against public marker, floor and label metadata.

Keep mainland video coordinates and the original atlas immutable. The only
corrected travel pin is applied separately to the new walks. No guide prose,
player data or credentials are read by this importer.
"""
import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

from import_atlas import ENDPOINTS, coord, fetch, label_index

SRC = Path(__file__).resolve().parent / "src"
GEOMETRY = {
    2: ("bd70cde160dbd523926208d9fa8961a1", [24207, 16411], [36864, 32768]),
    37: ("03b79379a7f32cee23e5fed9e6a41e38", [1515, 1416], [3072, 3072]),
    40: ("ddd32df1233f47e4f6dd5bbf7294112f", [2617, 4155], [10240, 8192]),
}
# Public area ID, atlas nation, base markers, supplements, references, floors.
SCOPE = {13: (2, "挪德卡莱", 860, 291, 259, 36), 15: (40, "霜月", 331, 257, 50, 17),
         16: (2, "至冬", 971, 279, 581, 52), 14: (37, "空之神殿", 189, 92, 24, 16)}
EXTRA = {129, 359, 329, 366, 596, 574, 682, 723, 724, 727, 729, 730, 731, 732, 733, 734, 735,
         742, 766, 767, 791, 793, 794, 795, 819, 825, 828, 834, 838, 839, 842, 890}
REFERENCE = {52, 410, 488, 489, 490, 725, 726, 728, 760, 816, 817, 790, 821, 822, 832, 840, 886, 887}
MOVED = {107935: ([-3684, -6288.25], [-3669.5, -6302.76])}


def region(area, atlas, dataset):
    mid, name, base, added, references, levels = SCOPE[area]
    meta, categories, pins, groups = dataset
    view = meta["detail_v2"]
    if meta["id"] != mid or (view["map_version"], view["origin"], view["total_size"]) != GEOMETRY[mid]:
        raise ValueError(f"Review map {mid} projection")
    labels, _ = label_index(categories)
    extra = {item["id"]: ("extra", item["name"]) for group in categories for item in group["children"]
             if item["id"] in EXTRA}
    regions = {i for i, n, _ in atlas["areas"] if n == name}
    original = {r[0]: r for r in atlas["points"] if r[3] in regions}
    if mid == 2 and (atlas["mapVersion"] != view["map_version"] or len(original) != base):
        raise ValueError(f"Review {name} atlas")
    points, refs, floors, moved = [], [], [], []
    membership = defaultdict(list)
    seen = set()
    for pin in pins:
        if pin["display_state"] != 1 or pin["area_id"] != area:
            continue
        i, tag, layer = pin["id"], pin["label_id"], pin["icon_sign"]
        if tag not in labels and tag not in extra and tag not in REFERENCE:
            continue
        x, y = coord(pin["x_pos"]), coord(pin["y_pos"])
        ox, oy = view["origin"]
        width, height = view["total_size"]
        if (i in seen or not 0 < i < 10_000_000 or layer not in (0, 1) or
                not (0 <= x+ox < width and 0 <= y+oy < height)):
            raise ValueError(f"Invalid {name} marker {i}")
        seen.add(i)
        row = [i, x, y, tag, layer]
        if i in original:
            old = original[i]
            if [tag, layer] != [abs(old[4]), old[5]]:
                raise ValueError(f"Changed label or layer {i}")
            if old[1:3] != [x, y]:
                if tag != 3 or MOVED.get(i) != (old[1:3], [x, y]):
                    raise ValueError(f"Review moved marker {i}")
                moved.append(row[:3])
        elif tag in REFERENCE:
            refs.append(row)
        else:
            points.append(row)
        pair = pin.get("point_group")
        if pair:
            membership[pair["group_id"], pair["floor_id"]].append(i)
    for group in groups:
        for floor in group["floors"]:
            pair = group["id"], floor["id"]
            members = membership.pop(pair, [])
            if not members:
                continue
            doors = set(floor["entrance_ids"])
            if not doors <= seen:
                raise ValueError(f"Unresolved entrance {doors - seen}")
            floors.append([*pair, floor["floor_name"], sorted(doors), sorted(members)])
    if (membership or not original.keys() <= seen or len(points)+len(original) != base+added or
            sum(r[3] in EXTRA for r in points) != added or len(refs) != references or len(floors) != levels):
        raise ValueError(f"Review {name} targets, references and entrances")
    tags = labels | extra
    return dict(mapId=mid, mapVersion=view["map_version"], moved=sorted(moved),
                labels=[[k, *tags[k]] for k in sorted({r[3] for r in points})],
                points=sorted(points), references=sorted(refs), floors=sorted(floors))


def snapshot(read=fetch):
    ENDPOINTS["floors"] = ("v2/map/point_group", "list")
    result = {}
    for mid in GEOMETRY:
        with ThreadPoolExecutor(3) as pool:
            dataset = list(pool.map(lambda key: read(key, mid), ("metadata", "categories", "pins", "floors")))
        atlas = json.loads((SRC / "atlas.json").read_bytes())
        for area, (map_id, name, *_) in SCOPE.items():
            if map_id == mid:
                result[name] = region(area, atlas, dataset)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Compare without replacing the local file")
    args = parser.parse_args()
    data = snapshot()
    payload = (json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("],[", "],\n[") + "\n").encode()
    path = SRC / "northExtras.json"
    if args.check:
        if path.read_bytes().replace(b"\r\n", b"\n") != payload:
            raise SystemExit("Review public changes before updating northExtras.json")
    else:
        path.write_bytes(payload)
    for nation, item in data.items():
        print(nation, len(item["points"]), "markers,", len(item["references"]), "references,", len(item["floors"]), "floors")
