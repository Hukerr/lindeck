"""Catalog, automatic step changes and local recognition. No live HTTP or personal saves."""
from __future__ import annotations

import ctypes as C
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch, Mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import main
import quest_capture as capture
import quest_data as data
from quest_marker import marker
from quest_match import Index, Tracker
from quest_notes import HELP, WIKI_HELP, hint, instruction, reference
from quest_ocr import decode, lines


def frame(*text, page=False, direction="", score=.99):
    return dict(lines=[[s, score] for s in text], direction=direction, page=page, ok=True)


class Recognition(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = data.snapshot(ROOT)
        cls.db = Index(cls.raw["rows"], data.normalize)

    def setUp(self):
        self.t = Tracker(self.db, instruction)
        self.now = 1000.

    def see(self, *text, **kw):
        self.now += .55
        return self.t.observe(frame(*text, **kw), now=self.now)

    def stable(self, *text, **kw):
        self.see(*text, **kw)
        return self.see(*text, **kw)

    def test_public_rows_are_traceable_and_all_handwritten_hints_still_match(self):
        self.assertGreaterEqual(len(self.db.rows), 2700)
        self.assertGreaterEqual(len(self.db.titles), 2500)
        self.assertGreaterEqual(sum(len(q["steps"]) for q in self.db.rows), 16900)
        self.assertGreaterEqual(sum(r.get("kind") == "邀约" and bool(r.get("article")) for r in self.db.rows), 19)
        self.assertGreaterEqual(sum(bool(r.get("video")) for r in self.db.rows), 120)
        self.assertGreaterEqual(sum(bool(r.get("article")) for r in self.db.rows), 190)
        data.validate({"rows": self.db.rows, "seen": {}})
        for row in self.db.rows:
            self.assertTrue(row.get("wiki") or row.get("obc") or row.get("feed") and row["steps"])
            self.assertNotEqual(row.get("before"), row["name"])
            self.assertNotEqual(row.get("after"), row["name"])
            self.assertTrue(all(instruction(row, s, j) for j, s in enumerate(row["steps"])))
            if not row["steps"]:
                self.assertTrue(reference(row) or row.get("start") or row.get("article"), row["name"])
            if row["kind"] == "旅闻":
                self.assertTrue(row.get("start"))
        for mapping, field in [(HELP, "story"), (WIKI_HELP, "wiki")]:
            lookup = {row.get(field): row["steps"] for row in self.db.rows}
            for key, items in mapping.items():
                for sub, text in items:
                    self.assertIn(text, [hint({field:key}, s) for s in lookup[key]], (key, sub))

    def test_every_untracked_title_has_local_actions_and_every_ending_can_be_found(self):
        with tempfile.TemporaryDirectory() as temp:
            info, tracker = main._quest_catalog(Path(temp) / "missing")
        self.assertFalse(info["guidesMissing"])
        manual = [r for r in tracker.db.rows if r.get("paths")]
        self.assertEqual(info["guided"], len(manual))
        self.assertEqual(info["guided"] + info["indexed"], info["records"])
        self.assertEqual(len(manual), 254)
        self.assertEqual(tracker.db.actions, self.db.actions)
        self.assertEqual(tracker.db.titles, self.db.titles)
        self.assertEqual(tracker.db.grams, self.db.grams)
        counts = {}
        endings = set()
        for r in manual:
            self.assertFalse(r["steps"])
            counts[r["kind"]] = counts.get(r["kind"], 0) + 1
            if r["kind"] == "邀约":
                self.assertIn("冒险等阶", r["before"])
                self.assertTrue(r.get("npc"))
                self.assertIn(len(r["paths"]), (5, 6))
            for i, p in enumerate(r["paths"]):
                for heading, text in p["steps"]:
                    self.assertTrue(heading and len(heading) <= 19)
                    self.assertTrue(5 <= len(text) <= 53, (heading, text))
                    self.assertNotRegex(text, r"[{}<>]|http")
                if len(r["paths"]) > 1:
                    if r["kind"] == "邀约":
                        endings.add(p["label"])
                    page = tracker.db.search(p["label"], size=8)
                    self.assertIn((r["wiki"], i), [(q.get("wiki"), q.get("matchPath")) for q in page])
            self.assertNotIn("matchPath", r)
        self.assertEqual(counts, {"隐藏":77, "旅闻":155, "邀约":19, "委托":2, "世界":1})
        self.assertEqual((len(endings), info["endings"]), (102, 102))
        self.assertEqual(sum(len(p["steps"]) for r in manual for p in r["paths"]), 799)
        self.assertEqual(tracker.db.search("问题")[0]["name"], "鬼话与甜酒")
        self.assertEqual(tracker.db.search("犬大将的特别行动")[0]["area"], "稻妻")
        self.assertEqual(tracker.db.search("幸运的可能性")[0]["matchPath"], 5)
        self.assertNotIn("paths", tracker.db.search("应付尽付")[0])
        self.assertIsNone(tracker.current)
        for _ in range(2):
            r = tracker.observe(frame("美妙旅程", page=True))
        self.assertEqual((r["step"], r["target"], r["direction"]), (-1, "", ""))
        self.assertIn("结局", r["instruction"])
        for _ in range(2):
            r = tracker.observe(frame("两人一起开门"))
        self.assertNotEqual(r["state"], "active")

    def test_local_guide_identity_and_refresh_cannot_create_game_targets(self):
        guides = json.loads((ROOT / "quest_guides.json").read_bytes())
        data.validate_guides(self.db.rows, guides)
        r = next(r for r in self.db.rows if r.get("wiki") == 81114)
        for change in ({"wiki": 1}, {"kind": "委托"}, {"name": "其他任务"}, {"steps": ["新目标"]}):
            revised = dict(r, **change)
            self.assertEqual(list(data.with_guides([revised], guides)), [revised])
        with self.assertRaises(ValueError):
            data.validate({"seen": {}, "rows": [dict(r, paths=[{"steps":[["x","y"]]}])]})
        newer = dict(schema=1, base=self.raw["date"], seen={}, rows=[dict(r,steps=["新的实际追踪目标"])])
        updated = list(data.with_guides(data.snapshot(ROOT,newer)["rows"],guides))
        action = next(q for q in updated if q.get("wiki")==81114)
        self.assertNotIn("paths",action)
        self.assertEqual(action["steps"],["新的实际追踪目标"])
        self.assertTrue(any(q.get("paths") and q["kind"]=="邀约" for q in updated))
        self.assertFalse(r["steps"])

    def test_route_chapters_use_exact_headings_and_keep_other_acts_out_of_ocr(self):
        db = self.db
        self.assertEqual(db.related(["盐"]), [])
        self.assertEqual(db.related(["！？"]), [])
        self.assertEqual([a["story"] for a in db.related(["望月·第一幕"])], [76132])
        self.assertEqual([a["story"] for a in db.related(["望月·第二幕"])], [76062, 76127, 76133])
        self.assertEqual([a["story"] for a in db.related(["望月者计划"])], [76131, 76143])
        self.assertTrue(all(a["kind"] == "世界" for a in db.related(["月浴之渊"])))
        self.assertEqual(len(db.related(["月浴之渊"])), 5)
        self.assertEqual(len(db.related(["古老的颜色"])), 3)
        self.assertEqual(len(db.related(["流灰之国的迷旅人"], size=100)),
                         sum(r.get("part", "").startswith("流灰之国的迷旅人·") for r in db.rows))
        merged = ["盐花", "月浴之渊", "盐花", "山中之物"]
        hits = db.related(merged, size=20)
        self.assertEqual(len(hits), 11)
        self.assertEqual(hits, db.related(merged, size=8)+db.related(merged, offset=8))
        self.assertNotIn(data.normalize("盐花"), db.titles)
        # Even a new catalog row cannot add a different trigger or loose prefix.
        new = Index([dict(hits[-1], name="盐花之后"), dict(hits[1], name="新线索")], data.normalize)
        self.assertEqual([r["name"] for r in new.related(["盐花"])], ["新线索"])

    def test_manual_catalog_filter_and_variant_labels_are_stable_across_pages(self):
        kinds = {r["kind"] for r in self.db.rows}
        for kind in kinds:
            expected = [r for r in self.db.rows if r["kind"] == kind]
            got = []
            for offset in range(0, len(expected), 8):
                got.extend(self.db.search("", offset, 8, kind))
            self.assertEqual([{k:v for k,v in r.items() if k != "choice"} for r in got], expected)
        commissions = self.db.search("此路不通", kind="委托")
        self.assertEqual(len(commissions), 4)
        self.assertEqual({r["choice"] for r in commissions}, {r["steps"][-1] for r in commissions})
        self.assertEqual(self.db.search("此路不通", offset=1, size=1, kind="委托"), commissions[1:2])
        self.assertFalse(self.db.search("此路不通", kind="传说"))
        options = [r for r in self.db.search("好东西，坏品味")
                   if r["name"] == "好东西，坏品味" and len(r["steps"]) == 1]
        self.assertEqual(len(options), 4)
        self.assertEqual(len({r["choice"] for r in options}), 4)
        self.assertFalse(any("choice" in r for r in self.db.rows))
        self.assertEqual([r["story"] for r in self.db.search("深锁之迹",kind="传说")], [11022])

    def test_offline_reference_matches_catalog_and_escapes_source_text(self):
        from export_quests import render
        def extract(raw):
            document = render(raw)
            payload = document.split('<script type="application/json" id="catalog">', 1)[1].split('</script>', 1)[0]
            return json.loads(payload)
        items = extract(self.raw)
        self.assertEqual([r["steps"] for r in items], [r["steps"] for r in self.db.rows])
        self.assertIn("南 → 东 → 西 → 北", next(r for r in items if r.get("story") == 11022)["tips"]["5"])
        manual = {str(r["wiki"]): r["paths"] for r in items if r.get("paths")}
        raw = json.loads((ROOT / "quest_guides.json").read_bytes())
        self.assertEqual(manual, {k:q["paths"] for k,q in raw.items()})
        self.assertIn("三朵甜甜花", manual["81114"][0]["steps"][-1][1])
        self.assertIn("智慧宫",manual["121714"][0]["steps"][3][0])
        name = "</script><em>示例</em>"
        escaped = extract(dict(date="2026-12-24", rows=[dict(kind="活动", name=name, steps=[])]))
        self.assertEqual(escaped[0]["name"], name)

    def test_each_exact_hud_or_detail_accepts_only_the_matching_task_or_defers(self):
        hits = [0, 0]
        for row in self.db.rows:
            for s in row["steps"]:
                for mode, names in enumerate([[], [row["name"]]]):
                    self.t.reset()
                    r = self.stable(*names, s)
                    if r["state"] != "active":
                        self.assertNotIn("name", r)
                        continue
                    self.assertEqual(data.normalize(row["name"]), data.normalize(r["name"]))
                    self.assertEqual(data.normalize(s), data.normalize(r["target"]))
                    if r["step"] >= 0:
                        self.assertEqual(data.normalize(r["steps"][r["step"]]), data.normalize(r["target"]))
                    hits[mode] += 1
        self.assertGreaterEqual(hits[0], 10500)
        self.assertGreaterEqual(hits[1], 16000)

    def test_catalog_detail_with_chapter_and_part_cannot_jump_to_a_sibling(self):
        for row in self.db.rows:
            headers = [row[k] for k in ("part", "chapter", "name") if row.get(k)]
            for step, target in enumerate(row["steps"]):
                self.t.reset()
                result = self.stable(*headers, target, page=True)
                if result["state"] == "active":
                    for key in ("name", "story", "feed", "wiki", "obc"):
                        self.assertEqual(result.get(key), row.get(key))
                    self.assertIn(result["step"], (-1, step))
                else:
                    self.assertNotIn("name", result)

    def test_conflicting_headings_never_choose_an_unrelated_quest_or_carry_old_evidence(self):
        for headings in [("维摩庄的孩子", "盐花"), ("慈盐之末", "盐花"),
                         ("深锁之迹", "望月·第二幕"), ("先驱", "望月·第一幕", "望月·第二幕")]:
            self.t.reset()
            self.stable("深锁之迹", page=True)
            result = self.stable(*headings, "一同前往地中之盐", page=True)
            self.assertEqual(result["state"], "ambiguous", headings)
            self.assertNotIn("name", result)
            self.assertEqual(self.stable("与众人交谈")["state"], "ambiguous")
        self.assertEqual(self.stable("先驱", "望月·第一幕", "返回大厅", page=True)["story"], 76132)
        self.assertEqual(self.stable("望月·第二幕", "先驱", "救出黑蛋", page=True)["story"], 76127)
        self.assertEqual(self.stable("碑铭的研究", "调查索希标记的愚人众营地", "前往主营地", page=True)["step"], 3)
        self.assertEqual(self.stable("宝藏归离", "其一", "与索拉雅对话", page=True)["story"], 21022)
        self.assertEqual(self.stable("宝藏归离", "其二", "与索拉雅对话", page=True)["story"], 21004)

    def test_inconsistent_distances_hide_the_arrow_even_for_a_known_target(self):
        for lines in [("38m", "80m"), ("38m", "38米")]:
            result = self.stable("收集柴禾", *lines, direction="画面右侧 →")
            self.assertEqual(result["state"], "active")
            self.assertFalse(result["direction"])
            self.assertNotIn("metres", result)
        self.assertFalse(self.see("收集柴禾", "31m", direction="画面右侧 →")["direction"])
        self.assertEqual(self.see("收集柴禾", "29m", direction="画面右侧 →")["metres"], 29)

    def test_current_counter_controls_the_step_and_never_invents_zero(self):
        for n in (0, 2, 5):
            r = self.stable("英雄的仪式", f"点燃传火盆（{n}／6）")
            self.assertEqual((r["step"], r["target"], r["count"]), (5+n, "点燃传火盆", f"{n}/6"))
        r = self.stable("英雄的仪式", "点燃传火盆", "3 / 6")
        self.assertEqual(r["step"], 8)
        for more in [[], ["3/6", "5/6"], ["7/6"]]:
            r = self.stable("点燃传火盆", *more)
            self.assertEqual((r["step"], r["target"]), (-1, "点燃传火盆"))
            self.assertNotIn("count", r)

    def test_same_titles_remain_distinct_after_guide_refresh(self):
        empty = dict(base=self.raw["date"], rows=[], schema=1, seen={})
        self.assertEqual(data.snapshot(ROOT, empty), self.raw)
        self.assertEqual(self.stable("后日谈", page=True)["state"], "ambiguous")
        for title, story in [("食梦者的忧郁", 12048), ("白垩与黑龙 第五幕", 41214)]:
            self.assertEqual(self.stable("后日谈", title, page=True)["story"], story)
        for story, wiki in [(20001,103049), (20011,103048), (20012,103052), (20013,103051)]:
            record = next(r for r in self.db.rows if r.get("story") == story)
            self.assertEqual(record["wiki"], wiki)

    def test_feed_refresh_preserves_verified_chronology_and_branches(self):
        rows = [next(q for q in self.db.rows if q.get("story") == i) for i in (351, 467, 20702, 70801)]
        refresh = [dict(name=q["name"], feed=q["feed"], story=q["story"], kind="委托",
                        steps=list(reversed(q["steps"]))) for q in rows]
        extra = dict(schema=1, base=self.raw["date"], seen={}, rows=refresh)
        self.assertEqual(data.snapshot(ROOT, extra), self.raw)
        refresh[0]["steps"].append("前往新地点")
        result = data.snapshot(ROOT, extra)["rows"]
        self.assertEqual(len(result), len(self.db.rows))
        first = next(q for q in result if q.get("story") == 351)
        self.assertEqual(first["steps"][-1], "前往新地点")
        self.assertEqual(first["wiki"], rows[0]["wiki"])

    def test_trigger_words_need_actual_time_and_context(self):
        self.assertNotIn("时钟", instruction({}, "前往塔德菈等候的地点", 0))
        self.assertIn("时钟", instruction({}, "调整时间到20:00-24:00", 0))
        self.assertIn("现实", instruction({}, "等待服务器刷新", 0))
        self.assertIn("美味", self.stable("留云", "供奉「美味的摩拉肉」")["instruction"])
        self.assertIn("Celi dada", self.stable("诗歌交流", "念诗给丘丘人听")["instruction"])

    def test_order_corrections_do_not_put_rewards_before_their_keys(self):
        for name, ordered in (
            ("送仙", ["去北国银行找钟离", "离开北国银行", "前往送仙典仪现场", "与参加典仪之人交谈", "在现场寻找钟离"]),
            ("灵矩有宝予何人", ["寻找失踪的学者", "打倒盗宝团，获得钥匙", "打开笼子", "获得宝藏"]),
            ("流浪者的足迹", ["跟随派蒙", "解锁传送锚点", "爬上岩台"]),
            ("归终", ["检查「归终机」", "从战备室获取材料", "修理「归终机」"]),
            ("语言交流", ["接近醒着的丘丘人，不能吵醒其他丘丘人", "击退生气的丘丘人"]),
        ):
            steps = self.db.search(name)[0]["steps"]
            self.assertEqual([s for s in steps if s in ordered], ordered)
        self.assertEqual(data.walkthrough_order(["甲", "乙", "甲"], ["乙", "乙", "甲"]), ["甲", "乙", "甲"])
        self.assertEqual(data.walkthrough_order(["「甲」", "乙", "甲"], ["甲", "甲", "乙"]), ["「甲」", "甲", "乙"])

    def test_no_user_choice_and_no_raw_screen_text_in_replies(self):
        packet = json.dumps(frame("一同前往地中之盐", "108m", "PrivateScreenText", direction="画面右侧 →"))
        self.assertEqual(main._quest_reply(packet, self.t)["state"], "checking")
        r = main._quest_reply(packet, self.t)
        self.assertEqual((r["story"],r["step"],r["direction"],r["metres"]), (11022, 0, "画面右侧 →", 108))
        self.assertIn("北稍偏东", r["instruction"])
        self.assertNotIn("PrivateScreenText", str(r))
        self.assertNotIn("lines", r)
        for obj in [frame("x", score=2), frame(*["x"]*7), frame("z"*257),
                    frame("x",score=False), frame("x",direction={}), {"ok": True}, []]:
            with self.assertRaises((ValueError, RuntimeError)):
                main._quest_reply(json.dumps(obj), self.t)

    def test_active_detail_title_disambiguates_next_objective_but_has_no_arrow(self):
        self.assertEqual(self.stable("与众人交谈")["state"], "ambiguous")
        self.assertEqual(self.stable("深锁之迹")["state"], "waiting")
        r = self.stable("深锁之迹", page=True, direction="画面右侧 →")
        self.assertEqual((r["story"], r["step"], r["direction"]), (11022, -1, ""))
        r = self.stable("与众人交谈")
        self.assertEqual((r["name"], r["step"]), ("深锁之迹", 1))
        self.now += 78
        self.assertEqual(self.stable("与众人交谈")["state"], "ambiguous")
        self.assertEqual(self.stable("深锁之迹", "收集柴禾")["state"], "ambiguous")

    def test_selected_menu_page_does_not_become_the_active_task(self):
        self.assertEqual(self.stable("维摩庄的孩子", page="hint")["state"], "waiting")
        self.assertEqual(self.stable("前往维摩庄")["name"], "维摩庄的孩子")
        self.stable(page=True)
        self.assertEqual(self.stable("前往维摩庄")["state"], "ambiguous")
        self.stable("维摩庄的孩子", page="hint")
        self.assertEqual(self.stable("远足", "收集柴禾")["name"], "远足")
        self.assertEqual(self.stable("前往维摩庄")["state"], "ambiguous")
        self.stable("维摩庄的孩子", page="hint")
        self.now += 16
        self.assertEqual(self.stable("前往维摩庄")["state"], "ambiguous")

    def test_conflicting_goals_repeat_text_and_sequential_progress(self):
        self.assertEqual(self.stable("收集柴禾", "一同前往地中之盐")["state"], "ambiguous")
        self.assertEqual(self.stable("消除死域")["state"], "ambiguous")
        r = self.stable("前往维摩庄")
        self.assertEqual(r["name"], "维摩庄的孩子")
        self.t.reset()
        self.assertEqual(self.stable("清理死域")["step"], -1)
        self.assertEqual(self.stable("收集柴禾", "1/3")["count"], "1/3")
        self.assertEqual(self.stable("与拉娜对话")["step"], 14)
        self.assertEqual(self.stable("与拉娜对话")["step"], 14)
        self.assertIn("篝火",self.stable("远足","点燃营地的篝火")["target"])
        self.assertEqual(self.stable("与拉娜对话")["step"], 14)

    def test_wrapping_confidence_numeric_guard_and_fuzzy_read(self):
        self.assertEqual(self.stable("收集柴禾",score=.45)["state"],"waiting")
        self.assertEqual(self.stable("一同前往地中之盆")["name"],"深锁之迹")
        r = self.stable("根据钟离提示，", "点亮附近的方碑")
        self.assertIn("南 → 东 → 西 → 北", r["instruction"])
        self.assertEqual(self.stable("调查索希标记的愚人众营地","前往主营地")["step"],3)
        custom = Index([dict(name="甲乙",steps=["取得第3处线索"])], data.normalize)
        self.assertFalse(custom.closest("取得第4处线索"))
        self.assertEqual(custom.closest("取碍第3处线索"),"取得第3处线索")

    def test_new_patch_can_show_verified_direction_without_revealing_unmatched_text(self):
        self.stable("一同前往地中之盐")
        direction = "画面右侧 →"
        private = "未收录的目标PrivateLabel"
        self.assertNotIn("direction", self.see(private, "101m", direction=direction))
        moved = self.see(private, "97m", direction=direction)
        self.assertEqual((moved["state"], moved["metres"], moved["direction"]), ("marker", 97, direction))
        self.assertNotIn("name", moved)
        self.assertNotIn("PrivateLabel", str(moved))
        self.assertNotIn("direction", self.see("另一个目标", "92m", direction=direction))
        for lines in [(private,), ("90m",), (private,"已到达任务区域","90m"), (private,"90m","80m")]:
            self.assertNotIn("direction", self.stable(*lines, direction=direction))
        self.assertEqual(self.stable("与众人交谈")["state"], "ambiguous")

    def test_only_a_stable_current_marker_can_suggest_a_direction(self):
        target = "收集柴禾"
        self.assertEqual(self.see(target, direction="画面右侧 →")["state"], "checking")
        self.assertFalse(self.see(target, direction="← 画面左侧")["direction"])
        self.assertEqual(self.see(target, direction="← 画面左侧")["direction"],"← 画面左侧")
        r = self.stable(target, "已到达任务区域", "30m", "4/3", direction="← 画面左侧")
        self.assertTrue(r["areaReached"])
        self.assertFalse(r["direction"])
        self.assertNotIn("metres",r)
        self.assertNotIn("count",r)
        self.assertFalse(self.stable(target, direction="other")["direction"])
        self.assertEqual(self.see()["state"],"waiting")
        self.assertNotIn("direction", self.see(target, direction="← 画面左侧"))
        self.t.pause()
        self.assertEqual(self.see(target)["state"],"checking")


class LocalVision(unittest.TestCase):
    def test_ctc_repeat_blank_and_geometry(self):
        import struct
        f = [(.01, .98, .01),(.02, .97, .01),(.96,.03,.01),(.01,.97,.02),(.01,.01,.98)]
        self.assertEqual(decode(b"".join(struct.pack("<fff",*v) for v in f), ["","一","步"])[0],"一一步")
        mask = b"".join(struct.pack("<f",float(8<=x<48 and 10<=y<19)) for y in range(40) for x in range(64))
        rect, = lines(mask,64,40)
        self.assertTrue(rect[0]<8 and rect[0]+rect[2]>48)
        with self.assertRaises(ValueError):
            list(lines(mask, 128,40))

    def test_unsupported_frames_never_reach_reader_and_letterbox_ignores_x(self):
        scanner = object.__new__(capture.Scanner)
        for w,h in [(320,240),(1280,800),(5000,2500)]:
            with self.assertRaises(RuntimeError):
                scanner.scan(b"",w,h)
        raw = b"\0\0\0\xff" * 1280*40 + b"\x80\x80\x80\0" * 1280*720 + b"\0\0\0\0" * 1280*40
        self.assertEqual(capture.viewport(raw,1280,800),(40,720))
        self.assertEqual(capture.viewport(bytes(4*1280*800),1280,800),(0,800))
        self.assertFalse(marker(b"\xff"*4*640*400,640,400))

    def test_tracked_vs_untracked_detail_and_mapped_memory_cleanup(self):
        scanner = object.__new__(capture.Scanner)
        scanner.reader = Mock()
        scanner.reader.read.side_effect = [[("远足",.95)],[("追踪目标",.99)]]
        self.assertEqual(scanner.scan(bytes(4*640*400),640,400)["lines"],[])
        scanner.reader.read.side_effect = [[("远足",.95)],[("停止追踪",.97)],[("深锁之迹",.98)]]
        r = scanner.scan(bytes(4*640*400),640,400)
        self.assertEqual(r["lines"], [("深锁之迹",.98)])
        self.assertTrue(r["page"])
        from capture import GstMapInfo
        buf = (C.c_ubyte * (4*640*400))()
        info = GstMapInfo()
        info.data = C.addressof(buf)
        info.size = len(buf)
        gst = Mock()
        gst.gst_buffer_n_memory.return_value = 1
        scanner.reader.read.side_effect = RuntimeError("halt")
        with self.assertRaisesRegex(RuntimeError,"halt"):
            scanner.read_buffer(gst,buf,640,400,info)
        gst.gst_buffer_unmap.assert_called_once()

    def test_moving_diamond_and_two_targets(self):
        # The small diamond at the left of the quest text is the reference.
        # A filled blue icon, or several candidates, must not direct a turn.
        def render(xs, ref=True, filled=False, mini=None, origin=None):
            w,h = 1064,596
            buf = bytearray(4*w*h)
            def diamond(x,y):
                for dy in range(-10,11):
                    for dx in range(-10,11):
                        radius=abs(dx)+abs(dy)
                        if radius <= 9:
                            k=((y+dy)*w+x+dx)*4
                            buf[k:k+3] = bytes((249,204,152) if radius <= 2 or filled else (185,132,72))
            if ref:
                diamond(50,150)
            for x in xs:
                diamond(x,300)
            if origin:
                x, y = origin
                for dy in range(-5,6):
                    for dx in range(-5,6):
                        if abs(dx) + abs(dy) <= 5:
                            k = ((y+dy)*w+x+dx)*4
                            buf[k:k+3] = bytes((250,210,33))
            if mini:
                diamond(*mini)
            return marker(bytes(buf),w,h)
        self.assertEqual(render([300]),"← 画面左侧")
        self.assertEqual(render([700]),"画面右侧 →")
        self.assertEqual(render([520]),"↑ 画面中央")
        self.assertFalse(render([300,700]))
        self.assertFalse(render([300],ref=False))
        self.assertFalse(render([300],filled=True))
        # Horizontally compressed HUD. A world diamond is not a map arrow.
        self.assertFalse(render([], mini=(97, 43)))
        self.assertEqual(render([], mini=(97, 43), origin=(97,69)), "小地图 · 上")
        self.assertEqual(render([], mini=(144, 65), origin=(97,69)), "小地图 · 右")


class Update(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.root = Path(home.name)
        self.base = {"schema":1, "date":"2026-12-24", "sources":["y1:1"],
                     "rows":[dict(name="旧任务", kind="世界", steps=["先与钟离对话"], feed=1,story=2,article=12345)]}
        (self.root / "quests.json").write_text(json.dumps(self.base),encoding="utf8")

    def test_offline_no_requests_and_invalid_data_never_override_builtin(self):
        path=self.root / "quest-index.json"
        modules = {key:main._quest_module(key) for key in ("quest_data", "quest_match", "quest_notes")}
        with (patch.object(main,"ROOT",self.root), patch.object(main, "_quest_module", side_effect=modules.__getitem__),
              patch.object(main,"_quest_read") as request):
            before,_ = main._quest_catalog(path)
            self.assertEqual(before["records"], 1)
            self.assertTrue(before["guidesMissing"])
            (self.root / "quest_guides.json").write_bytes(b"[]")
            self.assertTrue(main._quest_catalog(path)[0]["guidesMissing"])
            self.assertFalse(path.exists())
            for value in (b"[]",b"{", b'{"rows":[{"name":"bad"}],"seen":{}}'):
                path.write_bytes(value)
                info, tr = main._quest_catalog(path)
                self.assertTrue(info["fallback"])
                self.assertEqual(tr.db.rows,self.base["rows"])
            request.assert_not_called()
            request.side_effect=TimeoutError()
            old=path.read_bytes()
            with self.assertRaises(ValueError):
                main._quest_catalog(path,True)
            self.assertEqual(path.read_bytes(),old)
        e = dict(rows=[],seen={},schema=1,base=self.base["date"])
        row = dict(name="测试项目",kind="世界",steps=["来到门口"])
        for changes in ({"steps":["x"*69]}, {"article":"https://example.org"}, {"video":"BV1/other"},
                        {"story":2}, {"url":"https://example.org"}, {"wiki":True}, {"npc":[]}):
            with self.assertRaises(ValueError):
                data.validate({**e, "rows":[dict(row,**changes)]})

    def test_add_and_revise_in_batches_without_replacing_other_sources(self):
        visited=[]
        def read(url,limit):
            visited.append(url)
            if url==data.CHAPTERS:
                items={k:dict(id=k,chapterCount=2,type="wq") for k in range(1,51)}
                return json.dumps(dict(data=dict(items=items)))
            if url.startswith(data.CHAPTERS+"/"):
                k=int(url.split("/")[-1])
                info=dict(id=k,chapterTitle="新章节",type="wq")
                story={"0":dict(id=k+1,info={"title":"旧任务" if k==1 else f"新任务{k}"},
                                story={"0":dict(title="前往约定地点"),"1":dict(title="隐藏对话",isHidden=True)})}
                return json.dumps(dict(data=dict(info=info,storyList=story)))
            raise TimeoutError("offline")
        with patch.object(data.time,"sleep"):
            a,pending,errors=data.refresh(self.root,None,read,limit=3)
            self.assertEqual((len(a["rows"]),pending,errors),(3,47,2))
            b,pending,errors=data.refresh(self.root,a,read,limit=48)
            self.assertEqual((len(b["rows"]),pending,errors),(50,0,2))
            c,pending,errors=data.refresh(self.root,b,read)
        self.assertEqual(c["rows"], b["rows"])
        self.assertEqual(visited.count(data.CHAPTERS+"/1"),1)
        rows=data.snapshot(self.root,c)["rows"]
        self.assertEqual(len(rows),50)
        self.assertEqual(rows[0]["steps"],["前往约定地点"])
        self.assertEqual(rows[0]["article"],12345)
        self.assertEqual(data.snapshot(self.root,dict(c,base="old")), self.base)

    def test_wiki_revisions_and_official_layout(self):
        wiki=data.wiki_record(22,"新任务","|任务类型=世界任务\n|任务流程=\n*前往村口\n*与守卫对话\n==任务剧情==\n*忽略这里",
                              ["bilibili.com/video/BV1uv411P7is"])
        self.assertEqual(wiki["steps"],["前往村口","与守卫对话"])
        self.assertEqual(wiki["video"],"BV1uv411P7is")
        extra=dict(rows=[wiki],seen={},schema=1,base=self.base["date"])
        self.assertEqual(data.snapshot(self.root,extra)["rows"][-1]["wiki"],22)
        modules=[dict(id=i,name=name,components=[dict(component_id="base_info")])
                 for i,name in [(2,"末章"),(1,"序章")]]
        page=dict(id=1,modules=modules,template_layout={"tab":[{"module_group":[
            {"module":[{"id":1}]},{"module":[{"id":2}]}]}]})
        self.assertEqual([r["name"] for r in data.page_rows(page,("章节","传说","璃月"))], ["序章","末章"])


if __name__ == "__main__":
    unittest.main()
