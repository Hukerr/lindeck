"""Offline import tests. Reads the generated point index and synthetic API fixtures only."""

from collections import Counter
import json
import math
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import import_atlas as importer


def mock_map():
    def label(key, name, count):
        return {"id": key, "point_count": count, "name": name, "icon": "excluded"}

    def region(key, nation, name, x):
        return {"id": str(key), "area_id": nation, "map_id": 2, "name": name,
                "l_x": x, "r_x": x+100, "l_y": 0, "r_y": 100, "children": []}

    def marker(key, label_id, nation, attrs=None):
        return {"id": key, "label_id": label_id, "area_id": nation, "display_state": 1,
                "x_pos": 31.567, "y_pos": key, "icon_sign": 0, "author_name": "excluded",
                "ext_attrs_map": attrs or {}, "description": "excluded"}

    return dict(
        metadata={"id": 2, "detail_v2": {"map_version": "sample", "origin": [500, 500], "total_size": [1000, 1000]}},
        nations=[{"id": 1, "name": "甲国", "map_id": 2}, {"id": 2, "name": "乙国", "map_id": 2},
                 {"id": 9, "name": "独立地下地图", "map_id": 9}],
        categories=[
            {"id": 1, "children": [label(3, "传送锚点", 1), label(154, "秘境", 1)]},
            {"id": 4, "children": [label(5, "风神瞳", 1), label(834, "影生翼滴", 1)]},
            {"id": 13, "children": [label(44, "精致的宝箱", 2)]},
            {"id": 186, "children": [label(547, "地方传奇", 1), label(18, "指引仙灵", 2)]},
        ],
        locations=[region(10, 1, "甲区", 0), region(20, 2, "乙区", 100)],
        pins=[marker(1, 3, 1), marker(2, 5, 2), marker(3, 44, 2), marker(4, 44, 2, {"3": 43}),
              marker(5, 18, 1), marker(6, 18, 0), marker(7, 547, 2), marker(8, 834, 1), marker(9, 154, 1)],
    )


class ImportTests(unittest.TestCase):
    def test_extra_labels_preserve_coordinates_and_dragonspine_region(self):
        fixture = mock_map()
        fixture["nations"][0]["name"] = "蒙德"
        fixture["locations"].append(dict(fixture["locations"][0], id="69", name="龙脊雪山", l_x=100, r_x=300))
        labels = fixture["categories"][1]["children"]
        labels.extend([{"id": 141, "point_count": 1, "name": "绯红玉髓"},
                       {"id": 356, "point_count": 1, "name": "旋曜玉帛"}])
        pin = fixture["pins"][0]
        fixture["pins"].extend([dict(pin, id=10, label_id=141), dict(pin, id=11, label_id=356, icon_sign=1)])
        # Both points are near the other region. Only the Agate overrides it.
        built = importer.build(**fixture)
        self.assertEqual(built["points"][-2:], [[10, 31.57, 1, 69, 141, 0], [11, 31.57, 1, 10, 356, 1]])
        self.assertEqual([row for row in built["labels"] if row[1] == "extra"],
                         [[141, "extra", "绯红玉髓"], [356, "extra", "旋曜玉帛"]])
        fixture["locations"].pop()
        with self.assertRaisesRegex(ValueError, "Dragonspine"):
            importer.build(**fixture)
        labels[-1]["name"] = "其它收集物"
        with self.assertRaisesRegex(ValueError, "collectible name"):
            importer.build(**fixture)

    def test_filters_unassigned_records_and_preserves_official_nation_over_distance(self):
        fixture = mock_map()
        atlas = importer.build(**fixture)
        self.assertEqual([p[0] for p in atlas["points"]], [1, 2, 3, 4, 5])
        self.assertEqual(atlas["points"][1], [2, 31.57, 2, 20, 5, 0])
        self.assertEqual(atlas["points"][3][4], -44)
        self.assertIn([-44, "puzzle", "精致的宝箱·微解谜"], atlas["labels"])
        self.assertNotIn(b"excluded", importer.encode(atlas))
        self.assertNotIn("独立地下地图", str(atlas))
        fixture["pins"].reverse()
        fixture["locations"].reverse()
        self.assertEqual(importer.encode(importer.build(**fixture)), importer.encode(atlas))

    def test_integrity_errors_abort_rather_than_emit_a_partial_snapshot(self):
        for field, value in [("id", 2), ("x_pos", float("nan")), ("y_pos", -999),
                             ("icon_sign", 9), ("display_state", 0)]:
            fixture = mock_map()
            fixture["pins"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                importer.build(**fixture)
        fixture = mock_map()
        fixture["metadata"]["id"] = 7
        with self.assertRaises(ValueError):
            importer.build(**fixture)

    def test_packaged_snapshot(self):
        data = json.loads(importer.DEFAULT_ATLAS.read_bytes())
        self.assertEqual(set(data), {"mapId", "mapVersion", "areas", "labels", "points"})
        self.assertEqual(data["mapId"], 2)
        self.assertRegex(data["mapVersion"], r"^[a-f0-9]{32}$")
        areas = {key: nation for key, nation, name in data["areas"]}
        labels = {key: kind for key, kind, name in data["labels"]}
        self.assertEqual(len(areas), len(data["areas"]))
        self.assertEqual(len(labels), len(data["labels"]))
        self.assertNotIn(547, labels)
        self.assertEqual({key for key, kind in labels.items() if kind == "chest"}, importer.CHESTS)
        self.assertEqual(set(labels.values()), {"waypoint", "statue", "chest", "oculus", "puzzle", "extra"})
        self.assertEqual({key:name for key, kind, name in data["labels"] if kind == "extra"},
                         {141:"绯红玉髓", 356:"旋曜玉帛"})
        extras = [row for row in data["points"] if labels[row[4]] == "extra"]
        self.assertEqual(Counter(row[4] for row in extras), {141:80, 356:145})
        self.assertEqual({row[3] for row in extras if row[4] == 141}, {69})
        self.assertIn([69, "蒙德", "龙脊雪山"], data["areas"])
        self.assertEqual(Counter(areas[row[3]] for row in extras if row[4] == 356),
                         {"蒙德":10, "璃月":14, "稻妻":8, "须弥":26, "枫丹":22, "纳塔":25, "挪德卡莱":20, "至冬":20})
        self.assertEqual({row[3] for row in data["points"] if row[4] in importer.TRAVEL and row[5] == 0}, set(areas))
        last = 0
        for row in data["points"]:
            point_id, x, y, area, label, sign, *landmark = row
            self.assertGreater(point_id, last)
            last = point_id
            self.assertTrue(math.isfinite(x) and math.isfinite(y))
            self.assertIn(area, areas)
            self.assertIn(label, labels)
            self.assertIn(sign, (0, 1, 2, 3))
            if label in importer.TRAVEL:
                self.assertEqual(len(landmark), 1)
                self.assertTrue(0 < len(landmark[0]) < 48)
            else:
                self.assertEqual(landmark, [])
        counts = importer.summarize(data)
        self.assertEqual(counts["蒙德"]["oculus"], 66)
        self.assertEqual(counts["璃月"]["oculus"], 131)
        self.assertGreaterEqual(counts["蒙德"]["chest"], 480)
        self.assertGreaterEqual(counts["璃月"]["chest"], 710)
        self.assertGreaterEqual(len(counts), 8)
        self.assertGreaterEqual(sum(counts.values(), Counter())["statue"], 64)

    def test_snapshot_matches_existing_mondstadt_and_liyue_control_points(self):
        data = json.loads(importer.DEFAULT_ATLAS.read_bytes())
        points = {row[0]: row for row in data["points"]}
        for key, x, y, label in [
            (55, 2.5, 70.5, 3), (13, 516.5, 404, 2), (2118, 5.5, 77, 46),
            (937, -1119.5, 2844, 3), (676, -1163.5, 2793, 17),
            (115, 511.22, 437.95, 5), (145, -1022.91, 1504.45, 6),
        ]:
            row = points[key]
            self.assertAlmostEqual(row[1], x, delta=0.01)
            self.assertAlmostEqual(row[2], y, delta=0.01)
            self.assertEqual(row[4], label)


if __name__ == "__main__":
    unittest.main()
