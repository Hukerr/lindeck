"""Rebuild the public Natlan and Ancient Sacred Mountain position supplement.

Keep the original atlas and both video files immutable. No account, descriptions,
images, quest text or inferred walk order enter the public marker snapshot.
"""
import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

from import_atlas import ENDPOINTS, coord, fetch, label_index

SRC = Path(__file__).resolve().parent / 'src'
MOUNTAIN = ('bb19ccbed47e8d9dca730050219d0b90', [2200, 1823], [4096, 4096])
SPECIAL = {129: '木匣藏物箱', 366: '枫丹藏物箱', 596: '纳塔藏物箱', 574: '钥匙', 601: '残夜的碎玉',
           602: '绘有涂鸦的裂石', 639: '部族秘藏之所', 640: '通行证', 641: '迅使试炼的钥石', 647: '图腾挑战',
           672: '单位燃素', 684: '镌光铭印', 691: '悠悠徽章', 692: '颜料弹'}
REFERENCES = {52: '世界任务', 410: '洞口', 488: '上级通路', 489: '下级通路', 490: '双向通路',
              658: '天蛇船', 659: '曜石图腾柱'}
EXPECTED = {
    2: {129: 29, 366: 2, 596: 280, 574: 17, 601: 3, 602: 6, 639: 6, 640: 1, 641: 3,
        647: 12, 684: 18, 691: 8, 692: 3},
    36: {3: 19, 17: 10, 44: 15, 45: 1, 64: 4, 69: 2, 70: 1, 77: 28, 79: 9, 269: 6, 356: 1,
         596: 22, 597: 4, 626: 22, 666: 19, 667: 1, 668: 14, 672: 3, 680: 5, 681: 2, 684: 3},
}


def supplement(mid, read=fetch):
    if mid not in EXPECTED:
        raise ValueError('Unsupported Natlan map')
    mountain = mid == 36
    area = 12 if mountain else 11
    atlas = json.loads((SRC / 'atlas.json').read_bytes())
    regions = {a for a, nation, _ in atlas['areas'] if nation == '纳塔'}
    original = {} if mountain else {p[0]: p for p in atlas['points'] if p[3] in regions}
    with ThreadPoolExecutor(max_workers=3) as pool:
        meta, categories, pins, groups = pool.map(lambda k: read(k, mid), ('metadata', 'categories', 'pins', 'floors'))
    view = meta['detail_v2']
    expected = MOUNTAIN if mountain else (atlas['mapVersion'], [24207, 16411], [36864, 32768])
    if meta['id'] != mid or (view['map_version'], view['origin'], view['total_size']) != expected:
        raise ValueError(f'Review projection of map {mid}')
    names = {c['id']: c['name'] for g in categories for c in g['children']}
    if any(names.get(k) != v for k, v in {**SPECIAL, **REFERENCES, 626: '火神瞳'}.items()):
        raise ValueError('Review Natlan labels')
    labels, _ = label_index(categories)
    labels.update({k: ('extra', v) for k, v in SPECIAL.items()})
    points, refs, floors = [], [], []
    membership = defaultdict(list)
    seen = set()
    for p in pins:
        if p['display_state'] != 1 or p['area_id'] != area:
            continue
        i, tag, layer = p['id'], p['label_id'], p['icon_sign']
        if tag not in labels and tag not in REFERENCES:
            continue
        x, y = coord(p['x_pos']), coord(p['y_pos'])
        ox, oy = expected[1]
        width, height = expected[2]
        if (i in seen or not 0 < i < 10_000_000 or layer not in (0, 1)
                or not (0 <= x+ox < width and 0 <= y+oy < height)):
            raise ValueError(f'Invalid Natlan marker {i}')
        seen.add(i)
        row = [i, x, y, tag, layer]
        if i in original:
            old = original[i]
            if row[1:] != [old[1], old[2], abs(old[4]), old[5]]:
                raise ValueError(f'Changed base pin {i}')
        elif tag in REFERENCES:
            refs.append(row)
        else:
            points.append(row)
        group = p.get('point_group')
        if group:
            membership[group['group_id'], group['floor_id']].append(i)
    for group in groups:
        for floor in group['floors']:
            pair = group['id'], floor['id']
            members = membership.pop(pair, [])
            if not members:
                continue
            doors = set(floor['entrance_ids'])
            if not doors <= seen:
                raise ValueError(f'Unknown entrance {doors - seen}')
            floors.append([*pair, floor['floor_name'], sorted(doors), sorted(members)])
    counts = Counter(p[3] for p in points)
    if (membership or not original.keys() <= seen or counts != EXPECTED[mid]
            or (len(refs), len(floors)) != ((16, 3) if mountain else (160, 58))):
        raise ValueError(f'Review map {mid} coverage and levels before updating')
    return dict(mapId=mid, mapVersion=expected[0], labels=[[k, *labels[k]] for k in sorted(counts)],
                points=sorted(points), references=sorted(refs), floors=sorted(floors))


def snapshot(read=fetch):
    ENDPOINTS['floors'] = ('v2/map/point_group', 'list')
    return {name: supplement(mid, read) for name, mid in [('mainland', 2), ('mountain', 36)]}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Compare live public positions without writing')
    args = parser.parse_args()
    data = snapshot()
    path = SRC / 'natlanExtras.json'
    payload = (json.dumps(data, ensure_ascii=False, separators=(',', ':')).replace('],[', '],\n[') + '\n').encode()
    if args.check:
        if path.read_bytes().replace(b'\r\n', b'\n') != payload:
            raise SystemExit('Review changes before replacing the Natlan index')
    else:
        path.write_bytes(payload)
    for name, group in data.items():
        print(name, len(group['points']), 'markers,', len(group['references']), 'references,', len(group['floors']), 'floors')
