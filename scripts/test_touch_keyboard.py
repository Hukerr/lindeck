"""Offline IME and touch state tests. No desktop or input privileges needed."""
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1] / "src-tauri/src/core/touch_keyboard"
sys.path.insert(0, str(ROOT))
from pinyin import Choice, Correction, LIMIT, Pinyin
from keyboard import Keyboard


class TouchKeyboardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.lex = Pinyin((ROOT / "pinyin.gz").read_bytes())

    def setUp(self):
        self.lex.picks.clear()
        self.lex.follow_picks.clear()
        self.sent = []
        self.k = Keyboard(self.lex, lambda action, text: self.sent.append((action, text)))

    def type(self, text):
        for letter in text:
            self.k.keypress("type:" + letter)

    def test_compounds_full_and_initials(self):
        for raw, expected in [("nihao", "你好"), ("nihaoshijie", "你好世界"),
                              ("bilibili", "哔哩哔哩"), ("woaini", "我爱你"),
                              ("zhongwen", "中文"), ("yuanshen", "原神"),
                              ("shouji", "手机"), ("jintiantianqi", "今天天气")]:
            with self.subTest(code=raw):
                self.assertEqual(self.lex.choices(raw)[0], (expected, len(raw)))
        for code, word in (("nh", "你好"), ("nhsj", "你好世界"), ("nv", "女"),
                           ("lvse", "绿色"), ("xian", "先"), ("woxiangwanyouxi", "我想玩游戏")):
            self.assertEqual(self.lex.choices(code)[0].word, word)

    def test_prefix_consumes_only_matching_letters(self):
        self.type("nihaoshijie")
        idx = next(i for i, c in enumerate(self.k.choices) if c.word == "你好")
        self.k.keypress("pick:" + str(idx))
        self.assertEqual(self.k.raw, "shijie")
        self.k.keypress("space")
        self.type("。")
        self.assertEqual(self.sent, [("text", "你好"), ("text", "世界"), ("text", "。")])

    def test_ambiguous_syllable_and_prediction(self):
        self.type("xian")
        idx = next(i for i, c in enumerate(self.k.choices) if c.word == "西安")
        self.k.keypress("pick:" + str(idx))
        self.assertEqual(self.lex.choices("xian")[0].word, "西安")
        self.type("ni")
        self.k.keypress("space")
        self.assertIn("好", {c.word for c in self.k.choices})
        self.k.keypress("space")
        self.assertEqual(self.sent[-1], ("text", " "))

    def test_only_qwerty_and_literal_number_row(self):
        for action in ("", "lang", "shift", "symbol", "symbol", "lang", "fold", "fold"):
            self.k.keypress(action)
            if self.k.symbols or self.k.folded:
                continue
            rows = self.k.rows(1280)
            letters = ["".join(k.label.lower() for k in row if k.action.startswith("type:"))
                       for row in rows[2:5]]
            self.assertEqual(letters, ["qwertyuiop", "asdfghjkl", "zxcvbnm"])
            self.assertEqual([k.action for k in rows[0]],
                             ["", "left", "right", "buffer", "flip", "fold", "close"])
        for key in self.k.rows(1280)[1]:
            self.k.keypress(key.action)
        self.assertFalse(self.k.raw)
        self.assertEqual("".join(text for _, text in self.sent), "1234567890")
        self.assertEqual(self.lex.choices("2345"), [])

    def test_full_keyboard_commit_and_edit(self):
        self.type("nihao")
        self.assertEqual(self.k.rows(1280)[0][0].label, "nihao")
        self.k.keypress("enter")
        self.assertEqual(self.sent, [("text", "你好")])
        self.type("ni")
        self.k.keypress("back")
        self.assertEqual(self.k.raw, "n")
        self.k.keypress("clear")
        self.k.keypress("back")
        self.assertEqual(self.sent[-1], ("backspace", ""))

    def test_draft_correction_copy_and_cursor(self):
        self.k.keypress("buffer")
        self.type("nihao")
        self.k.keypress("space")
        self.type("！")
        self.k.keypress("left")
        self.k.keypress("back")
        self.type("men")
        self.k.keypress("space")
        self.assertEqual(self.sent, [])
        self.k.keypress("copy")
        self.assertEqual(self.sent, [("copy", "你们！")])
        self.assertFalse(self.k.composing)
        self.assertEqual(self.k.cursor, 0)
        self.k.keypress("buffer")
        self.assertFalse(self.k.buffering)

    def test_unavailable_target_keeps_text_and_failed_retry_is_non_destructive(self):
        self.k.output = lambda key, text: "unavailable"
        self.type("nihao")
        self.k.keypress("space")
        self.assertTrue(self.k.buffering)
        self.k.keypress("enter")
        self.assertEqual(self.k.draft, "你好")
        self.assertTrue(self.k.notice)
        self.k.output = lambda key, text: self.sent.append((key, text))
        self.k.keypress("enter")
        self.assertEqual(self.sent, [("text", "你好")])
        self.assertFalse(self.k.composing)

    def test_candidate_pages_and_fold_preserve_preedit(self):
        self.type("shi")
        self.k.keypress("expand")
        self.k.keypress("next")
        before = self.k.rows(1280)
        self.assertEqual(before[1][0].action, "pick:35")
        self.k.keypress("fold")
        self.assertEqual(len(self.k.rows(76)), 1)
        self.k.keypress("fold")
        self.assertEqual(self.k.rows(1280), before)
        self.k.keypress("flip")
        self.assertEqual(self.k.raw, "shi")
        self.k.keypress("pick:99999")
        self.assertFalse(self.sent)

    def test_mixed_input_numbers_shift_and_symbols(self):
        self.k.keypress("lang")
        self.k.keypress("shift")
        self.type("L")
        self.assertEqual(self.k.shift, 0)
        self.type("in")
        self.k.keypress("literal:2")
        self.k.keypress("symbol")
        self.k.keypress("more")
        self.type("@")
        self.k.keypress("symbol")
        self.k.keypress("lang")
        self.type("nihao")
        self.k.keypress("space")
        self.assertEqual("".join(t for _, t in self.sent), "Lin2@你好")

    def test_mixed_spelling_compounds_and_exact_priority(self):
        for raw, word in [("nihaosj", "你好世界"), ("nhshijie", "你好世界"),
                          ("zhongwenpy", "中文拼音"), ("shurf", "输入法"),
                          ("zhuomianms", "桌面模式"), ("jttq", "今天天气"),
                          ("jintiantq", "今天天气"), ("woxiangwanyx", "我想玩游戏"),
                          ("jintianwanshangyoukongma", "今天晚上有空吗"),
                          ("woyaokanshipin", "我要看视频"), ("pengyouquan", "朋友圈"),
                          ("yijian", "意见"), ("zimu", "字母"), ("anjian", "案件"),
                          ("yijiananzhuang", "一键安装"), ("dakaizimu", "打开字幕")]:
            with self.subTest(raw=raw):
                first = self.lex.choices(raw)[0]
                self.assertEqual(first, (word, len(raw)))
                self.assertNotIsInstance(first, Correction)

    def test_typos_and_original_letters(self):
        for code, word in [("nihoa", "你好"), ("nuhao", "你好"),
                           ("jintain", "今天"), ("zhognwen", "中文"),
                           ("shouij", "手机"), ("yoxui", "游戏"),
                           ("xieixe", "谢谢"), ("bilibilii", "哔哩哔哩"),
                           ("yuanshne", "原神"), ("shurufaa", "输入法")]:
            with self.subTest(code=code):
                options = self.lex.choices(code)
                self.assertIn((word, len(code)), [x for x in options[:3] if isinstance(x, Correction)])
        self.type("nihoa")
        self.assertIn("≈", self.k.rows(1280)[1][0].label)
        self.k.keypress("space")
        self.type("steam")
        self.k.keypress("raw")
        self.assertEqual(self.sent, [("text", "你好"), ("text", "steam")])
        self.assertEqual(self.k.raw, "")

    def test_correction_does_not_steal_prefix(self):
        self.type("nihaop")
        short = next(i for i, c in enumerate(self.k.choices) if c == ("你好", 5))
        self.assertIn(("你好", 6), self.k.choices)
        self.k.choose(short)
        self.assertEqual(self.k.raw, "p")
        self.assertEqual(self.sent, [("text", "你好")])

    def test_learned_correction_and_prefix_remain_distinct(self):
        self.type("nihaop")
        idx = self.k.choices.index(("你好", 6))
        self.k.choose(idx)
        self.type("nihaop")
        self.assertIsInstance(self.k.choices[0], Correction)
        self.assertEqual(self.k.rows(1280)[1][0].label, "≈ 你好")
        short = self.k.choices.index(("你好", 5))
        self.assertNotIsInstance(self.k.choices[short], Correction)
        self.k.choose(short)
        self.assertEqual(self.k.raw, "p")

    def test_recovery_preserves_draft_order_and_requires_explicit_send(self):
        self.k.keypress("buffer")
        self.k.keypress("lang")
        self.type("cd")
        self.k.keypress("left")
        self.k.edit_draft("ab", 0)
        self.assertEqual((self.k.draft, self.k.cursor), ("abcd", 3))
        self.k.keypress("buffer")
        self.assertEqual(self.sent, [])
        self.assertTrue(self.k.buffering)
        self.type("x")
        self.k.keypress("enter")
        self.assertEqual(self.sent, [("text", "abcxd")])

    def test_edit_spelling_without_committing_or_deleting_previous_text(self):
        self.type("niho")
        self.k.keypress("left")
        self.type("a")
        self.assertEqual((self.k.raw, self.k.caret), ("nihao", 4))
        self.assertIn("niha│o", self.k.rows(720)[0][0].label)
        for _ in range(12):
            self.k.keypress("left")
        self.k.keypress("back")
        self.assertEqual((self.sent, self.k.raw, self.k.caret), ([], "nihao", 0))
        self.k.keypress("right")
        self.k.keypress("back")
        self.assertEqual(self.k.raw, "ihao")
        self.type("n")
        self.k.keypress("space")
        self.assertEqual(self.sent, [("text", "你好")])

    def test_context_rerank_and_session_memory(self):
        self.assertEqual(self.lex.choices("fa")[0].word, "发")
        self.assertEqual(self.lex.choices("fa", "输入")[0].word, "法")
        self.assertEqual(self.lex.choices("jie", "世")[0].word, "界")
        self.k.keypress("buffer")
        self.type("nihao")
        self.k.keypress("space")
        self.type("zhongguo")
        self.k.keypress("space")
        self.assertEqual(self.lex.predict("你好")[0].word, "中国")
        for i in range(160):
            self.lex.remember(str(i), Choice("好", len(str(i))), str(i) + "前")
        self.assertLessEqual(len(self.lex.picks), 128)
        self.assertLessEqual(len(self.lex.follow_picks), 128)
        new = Pinyin((ROOT / "pinyin.gz").read_bytes())
        self.assertFalse(new.picks or new.follow_picks)

    def test_lexicon_integrity_and_bounded_input(self):
        self.assertLessEqual((ROOT / "pinyin.gz").stat().st_size, 2_000_000)
        self.assertGreater(len(self.lex.full), 38000)
        for raw in ("q" * 49, "n-i", "拼音", "123", ""):
            self.assertEqual(self.lex.choices(raw), [])
        for raw in ("a" * 48, "s" * 48, "ni" * 24, "shi" * 16, "NiHao"):
            for c in self.lex.choices(raw):
                self.assertTrue(0 < c.used <= len(raw))
        self.assertEqual(self.lex.choices("NiHao")[0].word, "你好")
        for raw in ("nihoa", "xian", "jintianwanshangyoukongma", "nihaoshijie"):
            self.k.compose(raw)
            for width in (720, 1280):
                rows = self.k.rows(width)
                self.assertEqual(len(rows), 6)
                self.assertTrue(all((width - 8) * k.weight / sum(t.weight for t in row) >= 35
                                    for row in rows for k in row if k.action))

    def test_layout_bounds_and_limit(self):
        for width in (720, 920, 1180, 1280):
            for action in ("lang", "shift", "symbol", "more", "symbol", "lang"):
                self.k.keypress(action)
                rows = self.k.rows(width)
                self.assertEqual(len(rows), 6)
                self.assertTrue(all((width - 8) * key.weight / sum(k.weight for k in row) >= 35
                                    for row in rows for key in row if key.action))
        self.k = Keyboard(self.lex, lambda *_: None)
        self.type("a" * (LIMIT + 3))
        self.assertEqual(len(self.k.raw), LIMIT)
        self.k.keypress("clear")
        self.assertFalse(self.k.composing)


if __name__ == "__main__":
    unittest.main()
