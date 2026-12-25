"""Rebuild the Inazuma field references without changing the video or base maps."""

import argparse
from collections import Counter
import json
from pathlib import Path

from import_atlas import coord, encode, fetch, partition_index, region_for

SRC = Path(__file__).resolve().parent / "src"
# Only the optional walks may write progress for these labels. Facilities such
# as cave mouths and day/night switches never become collection targets.
EXTRA = {
    2: {129: ("木匣藏物箱", 127)},
    7: {260: ("封锁点Ⅰ", 16), 321: ("封锁点Ⅱ", 9), 332: ("封锁点Ⅲ", 8),
        330: ("封锁点Ⅳ", 14), 331: ("封锁点Ⅴ", 12)},
}
REFERENCE = {2: {190: ("浪船锚点", 17), 208: ("雷种子", 194), 410: ("洞口", 35)},
             7: {323: ("「昼夜」转换机关", 41), 410: ("洞口", 18), 322: ("蛇回捷径", 18)}}
# Only the bookseller and the two quest locations used by the library walks.
BOOK_PINS = {2: (171, "商人", {15145}), 7: (52, "世界任务", {70022364, 70022370})}


def supplement(map_id):
    surface = map_id == 2
    area, offset = (3, 0) if surface else (5, 70_000_000)
    base = json.loads((SRC / ("atlas.json" if surface else "enkanomiya.json")).read_bytes())
    name = "稻妻" if surface else "渊下宫"
    areas = {a for a, nation, _ in base["areas"] if nation == name}
    original = {row[0]: row for row in base["points"] if row[3] in areas}
    meta = fetch("metadata", map_id)
    if meta["id"] != map_id or meta["detail_v2"]["map_version"] != base["mapVersion"]:
        raise ValueError(f"Review map {map_id} projection before refreshing the walks")
    if surface:
        _, regions = partition_index(fetch("locations"), {area: name})
    book_label, book_name, book_ids = BOOK_PINS[map_id]
    expected = {**EXTRA[map_id], **REFERENCE[map_id], book_label: (book_name, len(book_ids))}
    labels = {item["id"]: item["name"] for group in fetch("categories", map_id) for item in group["children"]}
    if any(labels[k] != v[0] for k, v in expected.items()):
        raise ValueError("Inazuma label mismatch")
    points, refs, underground, seen = [], [], [], set()
    for pin in fetch("pins", map_id):
        if pin["area_id"] != area or pin["display_state"] != 1:
            continue
        i, label = pin["id"] + offset, pin["label_id"]
        if label == book_label and i not in book_ids:
            continue
        if i not in original and label not in expected:
            continue
        x, y, layer = coord(pin["x_pos"]), coord(pin["y_pos"]), pin["icon_sign"]
        if i in seen or not 0 < pin["id"] < 10_000_000 or layer not in (0, 1):
            raise ValueError(f"Review Inazuma marker {i}")
        seen.add(i)
        if i in original:
            row = original[i]
            if row[1:3] != [x, y] or row[4] != label or (surface and row[5] != layer):
                raise ValueError(f"Review changed base marker {i}")
            if not surface and layer:
                underground.append(i)
            continue
        region = region_for(regions[area], x, y)[0].id if surface else area
        if region not in areas:
            raise ValueError(f"Unknown island for {i}")
        target = points if label in EXTRA[map_id] else refs
        target.append([i, x, y, region, label, layer])
    if (not original.keys() <= seen or Counter(p[4] for p in points + refs) !=
            {k: v[1] for k, v in expected.items()}):
        raise ValueError(f"Review map {map_id} coverage before updating")
    return dict(mapId=map_id, mapVersion=base["mapVersion"], points=sorted(points),
                references=sorted(refs), underground=sorted(underground),
                labels=[[k, "extra", v[0]] for k, v in EXTRA[map_id].items()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Compare to the live maps without writing")
    args = parser.parse_args()
    data = {key: supplement(mid) for key, mid in (("islands", 2), ("depths", 7))}
    rows = [b'"' + key.encode() + b'":' + encode(group).rstrip() for key, group in data.items()]
    payload = b"{\n" + b",\n".join(rows) + b"\n}\n"
    path = SRC / "inazumaExtras.json"
    if args.check:
        if path.read_bytes().replace(b"\r\n", b"\n") != payload:
            raise SystemExit("Inazuma or Enkanomiya data changed. Review the stages before updating.")
    else:
        path.write_bytes(payload)
    for key, group in data.items():
        print(key, len(group["points"]), "optional targets,", len(group["references"]), "references")
