"""Validate the original Fontaine pins and build the independent Sea of Bygone Eras index.

Store only public positions, labels and floor references. Route order, access paths,
mechanic instructions and quest notes are separate editorial data in src/fontaine*.
"""
import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

from import_atlas import ENDPOINTS, coord, fetch, label_index

SRC = Path(__file__).resolve().parent / 'src'
SEA = ('9af6a4747bab91f96c598f8e8a9b7ce5', [2144, 2140], [4096, 4096])
SPECIAL = {129: '木匣藏物箱', 329: '碎石藏物箱', 366: '枫丹藏物箱', 187: '枯竭之螺杯',
           188: '幽林枝', 189: '藏宝图', 584: '乐章', 587: '魔导书'}
REFERENCES = {410: '洞口', 521: '水洞', 488: '上级通路', 489: '下级通路', 490: '双向通路',
              341: '异色猎刀鳐', 363: '异色重甲蟹', 364: '异色膨膨兽', 370: '异色水母', 556: '异色球球章鱼'}
LANDMARKS = {51849: 52, 51859: 52, 51865: 52, 51868: 52, 54926: 52, 54934: 52, 56765: 52,
             56769: 52, 56786: 52, 69100: 52, 69102: 52, 69103: 52, 69228: 52, 69229: 52,
             85279: 685, 85334: 686, 88120: 761}
# Two records in the official list reference a tree and a text prompt. Neither is a doorway.
NON_ENTRIES = {62555, 69619}


def supplement(mid, read=fetch):
    if mid not in (2, 34):
        raise ValueError('Unsupported Fontaine map')
    sea = mid == 34
    area = 9 if sea else 8
    base = json.loads((SRC / 'atlas.json').read_bytes())
    areas = {a for a, nation, _ in base['areas'] if nation == '枫丹'}
    original = {} if sea else {p[0]: p for p in base['points'] if p[3] in areas}
    with ThreadPoolExecutor(max_workers=3) as pool:
        meta, categories, pins, groups = pool.map(lambda k: read(k, mid), ('metadata', 'categories', 'pins', 'floors'))
    view = meta['detail_v2']
    expected = SEA if sea else (base['mapVersion'], [24207, 16411], [36864, 32768])
    if meta['id'] != mid or (view['map_version'], view['origin'], view['total_size']) != expected:
        raise ValueError(f'Review projection of map {mid}')
    names = {c['id']: c['name'] for g in categories for c in g['children']}
    if any(names.get(k) != name for k, name in {**SPECIAL, **REFERENCES}.items()):
        raise ValueError('Fontaine label change')
    index, _ = label_index(categories)
    labels = {k: ('extra', v) for k, v in SPECIAL.items()}
    labels.update(index)
    points, refs, floors = [], [], []
    floor_ids = defaultdict(list)
    seen = set()
    for p in pins:
        if p['area_id'] != area or p['display_state'] != 1:
            continue
        i, tag, layer = p['id'], p['label_id'], p['icon_sign']
        ref = tag in REFERENCES or LANDMARKS.get(i) == tag
        if tag not in labels and not ref:
            continue
        if i in seen or not 0 < i < 10_000_000 or layer not in range(4):
            raise ValueError(f'Invalid Fontaine marker {i}')
        seen.add(i)
        row = [i, coord(p['x_pos']), coord(p['y_pos']), tag, layer]
        if ref:
            refs.append(row)
        elif i in original:
            old = original[i]
            if row[1:] != [old[1], old[2], abs(old[4]), old[5]]:
                raise ValueError(f'Changed base pin {i}')
        elif sea or tag in SPECIAL:
            points.append(row)
        else:
            raise ValueError(f'Unexpected mainland target {i}')
        floor = p.get('point_group')
        if floor:
            floor_ids[floor['group_id'], floor['floor_id']].append(i)
    for group in groups:
        for floor in group['floors']:
            pair = group['id'], floor['id']
            members = floor_ids.pop(pair, [])
            if not members:
                continue
            doors = set(floor['entrance_ids']) - NON_ENTRIES
            if not doors <= seen:
                raise ValueError(f'Unknown Fontaine entrance {doors - seen}')
            floors.append([*pair, floor['floor_name'], sorted(doors), sorted(members)])
    counts = Counter(p[3] for p in points)
    if (floor_ids or not original.keys() <= seen or len(points) != (243 if sea else 394)
            or (sea and (counts[3], counts[508], counts[509], counts[366]) != (17, 46, 2, 50))
            or (not sea and counts != {129: 68, 329: 3, 366: 295, 187: 4, 188: 6, 189: 8, 584: 2, 587: 8})):
        raise ValueError(f'Review map {mid} coverage and levels before updating')
    return dict(mapId=mid, mapVersion=expected[0], labels=[[k, *labels[k]] for k in sorted(counts)],
                points=sorted(points), references=sorted(refs), floors=sorted(floors))


def snapshot(read=fetch):
    ENDPOINTS['floors'] = ('v2/map/point_group', 'list')
    data = {name: supplement(mid, read) for name, mid in [('mainland', 2), ('sea', 34)]}
    if not LANDMARKS.keys() <= {p[0] for m in data.values() for p in m['references']}:
        raise ValueError('Review changed quest landmarks')
    return data


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Compare the live maps without writing')
    args = parser.parse_args()
    data = snapshot()
    path = SRC / 'fontaineExtras.json'
    payload = (json.dumps(data, ensure_ascii=False, separators=(',', ':')).replace('],[', '],\n[') + '\n').encode()
    if args.check:
        if path.read_bytes().replace(b'\r\n', b'\n') != payload:
            raise SystemExit('Check Fontaine map changes before replacing the index')
    else:
        path.write_bytes(payload)
    for name, group in data.items():
        print(name, len(group['points']), 'markers,', len(group['references']), 'references,', len(group['floors']), 'floors')
