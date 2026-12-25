"""Refresh Sumeru point, floor and passage references without changing old routes.

The order, quest hints and choice of entrances live separately in src/sumeruStages.ts.
Only public map facts go in the offline supplement. No descriptions, images or accounts.
"""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from import_atlas import ENDPOINTS, coord, encode, fetch

SRC = Path(__file__).resolve().parent / "src"
EXTRA = {
    395: ("兰那罗1", 12), 424: ("兰那罗2", 64), 429: ("圣章石", 108),
    458: ("棋盘棋子", 5), 465: ("神秘的石板", 6), 466: ("「棋子」激活器件", 7),
    470: ("净光翎", 36), 471: ("忧昙花", 6), 472: ("灵光铭文的残片", 4),
    359: ("石堆藏物箱", 500), 129: ("木匣藏物箱", 65),
}
REFS = {410: ("洞口", 139), 489: ("下级通路", 3), 490: ("双向通路", 46)}
# Point markers for starting quests are navigation references only.
QUESTS = {30402, 30412, 30419, 30421, 30427, 30453, 39005, 39016, 39286,
          42336, 42343, 47052, 47066}


# Detours point at the construct, tree or pool but never count it as loot.
LANDMARKS = {28698: 414, 46466: 467, 38111: 434, 38137: 434, 38139: 434, 85842: 434}


def supplement():
    base = json.loads((SRC / "atlas.json").read_bytes())
    areas = {i for i, nation, _ in base["areas"] if nation == "须弥"}
    original = {p[0]: p for p in base["points"] if p[3] in areas}
    meta = fetch("metadata")
    if meta["id"] != 2 or meta["detail_v2"]["map_version"] != base["mapVersion"]:
        raise ValueError("Review the map projection before refreshing Sumeru")
    names = {c["id"]: c["name"] for group in fetch("categories") for c in group["children"]}
    expected = {**EXTRA, **REFS}
    if any(names[k] != name for k, (name, _) in expected.items()):
        raise ValueError("Sumeru label mismatch")
    points, refs, seen = [], [], set()
    groups = defaultdict(list)
    for pin in fetch("pins"):
        if pin["area_id"] != 4 or pin["display_state"] != 1:
            continue
        i, tag = pin["id"], pin["label_id"]
        if i not in original and tag not in expected and i not in QUESTS and i not in LANDMARKS:
            continue
        x, y, layer = coord(pin["x_pos"]), coord(pin["y_pos"]), pin["icon_sign"]
        if i in seen or not 0 < i < 10_000_000 or layer not in (0, 1):
            raise ValueError(f"Invalid Sumeru pin {i}")
        seen.add(i)
        if i in original:
            row = original[i]
            if [x, y, tag, layer] != [row[1], row[2], abs(row[4]), row[5]]:
                raise ValueError(f"Review changed base pin {i}")
        elif tag in EXTRA:
            points.append([i, x, y, tag, layer])
        elif tag in REFS or (i in QUESTS and tag == 52) or LANDMARKS.get(i) == tag:
            refs.append([i, x, y, tag])
            continue
        else:
            raise ValueError(f"Review quest pin {i}")
        group = pin.get("point_group")
        if group:
            groups[group["group_id"], group["floor_id"]].append(i)
    counts = Counter(row[3] for row in points + refs)
    if not (original.keys() | QUESTS | LANDMARKS.keys()) <= seen or counts != {
        **{k: n for k, (_, n) in expected.items()}, 52: len(QUESTS), **Counter(LANDMARKS.values())
    }:
        raise ValueError("Review Sumeru coverage before updating")
    floors = []
    for group in fetch("floors"):
        for floor in group["floors"]:
            pair = group["id"], floor["id"]
            if pair not in groups:
                continue
            entries = sorted(floor["entrance_ids"])
            if not set(entries) <= seen:
                raise ValueError(f"Unknown entry for {pair}")
            floors.append([*pair, floor["floor_name"], entries, sorted(groups.pop(pair))])
    if groups:
        raise ValueError(f"Unknown floors {groups.keys()}")
    return dict(mapId=2, mapVersion=base["mapVersion"],
                labels={k: name for k, (name, _) in EXTRA.items()},
                references=sorted(refs), floors=sorted(floors), points=sorted(points))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Verify without writing")
    args = parser.parse_args()
    ENDPOINTS["floors"] = ("v2/map/point_group", "list")
    data = supplement()
    payload = encode(data)
    path = SRC / "sumeruExtras.json"
    if args.check:
        if path.read_bytes().replace(b"\r\n", b"\n") != payload:
            raise SystemExit("Sumeru data changed. Check floor assignments and entrances.")
    else:
        path.write_bytes(payload)
    print(len(data["points"]), "extra targets,", len(data["floors"]), "floors,",
          len(data["references"]), "references")
