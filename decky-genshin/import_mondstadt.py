"""Refresh the public, position-only Mondstadt and Dragonspine supplement.

The 43 original chapters and the atlas are verification inputs only. Neither
account progress nor player descriptions or images are needed to rebuild it.
"""
import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

from import_atlas import ENDPOINTS, coord, fetch, label_index

SRC = Path(__file__).resolve().parent / 'src'
EXTRA = {129: '木匣藏物箱', 140: '奇异的「牙齿」', 156: '8个石碑', 158: '忍冬之树',
         159: '3个宝匣', 189: '藏宝图', 359: '石堆藏物箱', 664: '漂流瓶', 792: '宗室密藏之地'}
REFERENCES = {52: '世界任务', 142: '深赤之石', 144: '锅', 145: '篝火/火把', 146: '遗迹之烛',
              147: '仙灵之庭', 154: '秘境', 410: '洞口', 490: '双向通路'}
EXPECTED = {129: 2, 140: 4, 156: 8, 158: 1, 159: 3, 189: 3, 359: 20, 664: 3, 792: 1}
REF_COUNTS = {52: 44, 142: 69, 144: 77, 145: 72, 146: 36, 147: 30, 154: 13, 410: 20, 490: 2}


def snapshot(read=fetch):
    atlas = json.loads((SRC / 'atlas.json').read_bytes())
    regions = {i for i, nation, _ in atlas['areas'] if nation == '蒙德'}
    original = {p[0]: p for p in atlas['points'] if p[3] in regions}
    ENDPOINTS['floors'] = ('v2/map/point_group', 'list')
    with ThreadPoolExecutor(max_workers=4) as pool:
        meta, categories, pins, floors = pool.map(read, ('metadata', 'categories', 'pins', 'floors'))
    view = meta['detail_v2']
    if (meta['id'], view['map_version'], view['origin'], view['total_size']) != (
            2, atlas['mapVersion'], [24207, 16411], [36864, 32768]):
        raise ValueError('Review Mondstadt projection')
    names = {v['id']: v['name'] for group in categories for v in group['children']}
    labels, _ = label_index(categories)
    if any(names.get(k) != v for k, v in {**EXTRA, **REFERENCES, 141: '绯红玉髓'}.items()):
        raise ValueError('Review Mondstadt label names')
    membership = defaultdict(list)
    targets, refs, layers = [], [], []
    seen = set()
    for p in pins:
        if p['display_state'] != 1 or p['area_id'] != 1:
            continue
        i, tag, layer = p['id'], p['label_id'], p['icon_sign']
        if tag not in labels and tag not in EXTRA and tag not in REFERENCES:
            continue
        x, y = coord(p['x_pos']), coord(p['y_pos'])
        if (i in seen or not 0 < i < 10_000_000 or layer not in (0, 1)
                or not (0 <= x+24207 < 36864 and 0 <= y+16411 < 32768)):
            raise ValueError(f'Invalid Mondstadt pin {i}')
        seen.add(i)
        if tag in labels:
            old = original.get(i)
            if not old or [x, y, tag, layer] != [old[1], old[2], abs(old[4]), old[5]]:
                raise ValueError(f'Review base marker {i}')
        else:
            (targets if tag in EXTRA else refs).append([i, x, y, tag, layer])
        if group := p.get('point_group'):
            membership[group['group_id'], group['floor_id']].append(i)
    for group in floors:
        for floor in group['floors']:
            pair = group['id'], floor['id']
            ids = membership.pop(pair, [])
            if not ids:
                continue
            doors = set(floor['entrance_ids'])
            if not doors <= seen:
                raise ValueError(f'Unknown entrances {doors - seen}')
            layers.append([*pair, floor['floor_name'], sorted(doors), sorted(ids)])
    if (len(original) != 1019 or not original.keys() <= seen or membership or len(layers) != 3
            or Counter(t[3] for t in targets) != EXPECTED or Counter(t[3] for t in refs) != REF_COUNTS):
        raise ValueError('Review Mondstadt index and floor coverage')
    return dict(mapId=2, mapVersion=atlas['mapVersion'], labels=sorted(EXTRA.items()), points=sorted(targets),
                references=sorted(refs), floors=sorted(layers))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Compare live positions without writing')
    args = parser.parse_args()
    result = snapshot()
    payload = (json.dumps(result, ensure_ascii=False, separators=(',', ':')).replace('],[', '],\n[') + '\n').encode()
    path = SRC / 'mondstadtExtras.json'
    if args.check:
        if path.read_bytes().replace(b'\r\n', b'\n') != payload:
            raise SystemExit('Review changes before replacing the Mondstadt index')
    else:
        path.write_bytes(payload)
    print(len(result['points']), 'markers,', len(result['references']), 'references,', len(result['floors']), 'floors')
