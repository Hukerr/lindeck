"""Touch keyboard model. The display and the delivery mechanism are replaceable."""
from typing import NamedTuple
from pinyin import Correction, LIMIT


class Key(NamedTuple):
    action: str
    label: str
    weight: float = 1
    color: str = "key"


def key(action, label, weight=1, color="tool"):
    return Key(action, label, weight, color)


def chars(keys):
    return [Key("type:" + k, k) for k in keys]


class Keyboard:
    def __init__(self, lexicon, output):
        self.lexicon = lexicon
        self.output = output
        self.chinese = True
        self.symbols = 0
        self.shift = 0
        self.page = 0
        self.raw = ""
        self.caret = 0
        self.choices = []
        self.context = ""
        self.buffering = False
        self.draft = ""
        self.cursor = 0
        self.notice = ""
        self.top = False
        self.folded = False
        self.expanded = False

    @property
    def composing(self):
        return bool(self.raw or self.draft)

    def compose(self, raw="", caret=None):
        self.raw = raw
        self.caret = len(raw) if caret is None else min(len(raw), max(0, caret))
        self.page = 0
        self.expanded = False
        if raw and self.buffering:
            self.context = self.draft[max(0, self.cursor - 4):self.cursor]
        self.choices = self.lexicon.choices(raw, self.context) if raw else []

    def cancel(self):
        self.context = ""
        self.compose()

    def insert(self, text):
        if not text:
            return
        if not self.buffering:
            error = self.output("text", text)
            if not error:
                self.context = (self.context + text)[-4:] if self.chinese else ""
                return
            self.notice = error
        self.edit_draft(text, self.cursor)

    def edit_draft(self, text, at):
        # An unsent paste predates any text typed while it was queued.
        # Inserting it at the front keeps the user's current caret in place.
        self.buffering = True
        self.draft = self.draft[:at] + text + self.draft[at:]
        self.cursor += len(text)
        self.context = self.draft[max(0, self.cursor - 4):self.cursor] if self.chinese else ""

    def choose(self, idx):
        if not (0 <= idx < len(self.choices)):
            return
        choice = self.choices[idx]
        self.lexicon.remember(self.raw, choice, self.context)
        self.insert(choice.word)
        self.compose(self.raw[choice.used:])
        if not self.raw:
            self.choices = self.lexicon.predict(self.context)

    def flush(self):
        # Selecting a prefix must leave its suffix editable. Only explicit
        # punctuation, mode switches and the send button finish all syllables.
        while self.raw:
            if self.choices:
                self.choose(0)
            else:
                self.insert(self.raw)
                self.compose()
        self.cancel()

    def keypress(self, action):
        self.notice = ""
        if action == "review":
            return
        if action.startswith("pick:"):
            self.choose(int(action[5:]))
        elif action.startswith("type:"):
            text = action[5:]
            if self.chinese and not self.symbols and text.isascii() and text.isalpha():
                if len(self.raw) < LIMIT:
                    i = self.caret
                    self.compose(self.raw[:i] + text + self.raw[i:], i + 1)
                else:
                    self.notice = "先选词，再继续输入"
                return
            self.flush()
            self.insert(text)
            if self.shift == 1:
                self.shift = 0
        elif action.startswith("literal:"):
            self.flush()
            self.insert(action[8:])
        elif action == "space":
            if self.raw:
                if self.choices:
                    self.choose(0)
                else:
                    self.flush()
            else:
                self.cancel()
                self.insert(" ")
        elif action == "back":
            if self.raw:
                i = self.caret
                if i:
                    self.compose(self.raw[:i-1] + self.raw[i:], i - 1)
            else:
                self.cancel()
                if self.buffering:
                    if self.cursor:
                        self.draft = self.draft[:self.cursor - 1] + self.draft[self.cursor:]
                        self.cursor -= 1
                else:
                    self.notice = self.output("backspace", "") or ""
        elif action in ("left", "right"):
            offset = -1 if action == "left" else 1
            if self.raw:
                self.caret = max(0, min(len(self.raw), self.caret + offset))
                return
            self.cancel()
            if self.buffering:
                self.cursor = max(0, min(len(self.draft), self.cursor + offset))
            else:
                self.notice = self.output(action, "") or ""
        elif action == "enter":
            if self.raw:
                self.flush()
            elif self.buffering:
                self.submit("text")
            else:
                self.cancel()
                self.notice = self.output("enter", "") or ""
        elif action == "copy":
            self.submit("copy")
        elif action == "buffer":
            # This key only switches modes. A draft recovered between press
            # and release needs a fresh, explicit tap on the send button.
            if not self.draft:
                self.buffering = not self.buffering
        elif action == "raw":
            if self.raw:
                self.insert(self.raw)
                self.cancel()
        elif action == "clear":
            self.cancel()
        elif action == "shift":
            if self.chinese:
                self.flush()
                self.chinese = False
            self.shift = (self.shift + 1) % 3
        elif action == "lang":
            self.flush()
            self.chinese = not self.chinese
            self.shift = self.symbols = 0
        elif action == "symbol":
            self.symbols = 0 if self.symbols else 1
        elif action == "more":
            self.symbols = 3 - self.symbols
        elif action == "flip":
            self.top = not self.top
        elif action == "fold":
            self.folded = not self.folded
            self.notice = ""
        elif action in ("prev", "next"):
            self.page = max(0, self.page + (1 if action == "next" else -1))
        elif action == "expand":
            self.expanded = not self.expanded
            self.page = 0

    def submit(self, mode):
        self.flush()
        if not self.draft:
            return
        error = self.output(mode, self.draft)
        if error:
            self.notice = error
            return
        self.draft = ""
        self.cursor = 0
        if mode == "copy":
            self.notice = "已复制，请在目标输入框粘贴"

    def rows(self, width):
        if self.folded:
            return [[key("fold", "键盘", 1, "accent")]]
        slots = 7 if width >= 1100 else 6 if width >= 820 else 4
        # A long first phrase needs enough space to review before committing.
        if self.choices and len(self.choices[0].word) > 5:
            slots = max(3, slots - 2)
        # Show the spelling at the insertion point, including when editing
        # the middle of a long draft. Keep its caret inside the visible slice.
        before, after = self.raw[:self.caret], self.raw[self.caret:]
        if self.buffering and self.draft:
            before = self.draft[:self.cursor] + (" " if self.raw else "") + before
            after += (" " if self.raw and self.cursor < len(self.draft) else "") + self.draft[self.cursor:]
        caret = bool(after or (self.buffering and self.draft))
        if caret:
            radius = max(5, int(width / 110))
            if len(before) > radius:
                before = "…" + before[-radius:]
            if len(after) > radius:
                after = after[:radius] + "…"
        hint = self.notice or (before + ("│" if caret else "") + after)
        if not hint:
            hint = "整句编辑" if self.buffering else ("中文拼音" if self.chinese else "English")
        if self.notice and self.draft:
            tools = [key("review", hint + " · 点此查看草稿", 6.75, "notice")]
        else:
            tools = [key("", hint, 6.75, "notice" if self.notice else "display")]
        if self.raw:
            tools += [key("raw", "原文"), key("clear", "取消")]
        tools += [key("left", "←", .84), key("right", "→", .84)]
        if self.buffering:
            tools.append(key("copy" if self.draft or self.raw else "buffer",
                             "复制" if self.draft or self.raw else "返回", 1.05, "active"))
        else:
            tools.append(key("buffer", "整句", 1.05))
        tools += [key("flip", "下移" if self.top else "上移"), key("fold", "收起"),
                  key("close", "×", .8)]
        rows = [tools]
        if self.choices and not self.symbols:
            count = slots * (5 if self.expanded else 1)
            self.page = min(self.page, (len(self.choices)-1) // count)
            start = self.page * count
            for row in range(5 if self.expanded else 1):
                buttons = []
                for i in range(start + row*slots, start + (row+1)*slots):
                    if i < len(self.choices):
                        choice = self.choices[i]
                        label = ("≈ " if isinstance(choice, Correction) else "") + choice.word
                        weight = min(3.2, max(1, len(label) / 4)) if not i else 1
                        buttons.append(key(f"pick:{i}", label, weight, "first" if not i else "word"))
                    else:
                        buttons.append(key("", "", 1, "empty"))
                if row == 0:
                    buttons += [key("prev" if start else "", "‹", .55),
                                key("next" if start + count < len(self.choices) else "", "›", .55),
                                key("expand", "收拢" if self.expanded else "更多", .83)]
                rows.append(buttons)
            if self.expanded:
                return rows
        else:
            rows.append([key("literal:" + c, c, 1, "digit") for c in "1234567890"])

        back = key("back", "退格", 1.4)
        enter = key("enter", "选词" if self.raw else "上屏" if self.buffering else "回车",
                    1.65, "accent")
        space = key("space", "选首词" if self.raw else "空格", 4.1, "space")
        lang = key("lang", "英" if self.chinese else "中", 1.25)
        sym = key("symbol", ("拼音" if self.chinese else "ABC") if self.symbols else "符号", 1.32)
        comma, period = chars("，。" if self.chinese and not self.symbols else ",.")
        if self.symbols:
            page = self.symbols == 1
            rows += [chars("！？，。、：；“”…" if page else "!@#$%^&*()"),
                     chars("（）【】《》「」—·" if page else "-_+=[]{}|~"),
                     [key("more", "英文" if page else "中文", 1.4)] +
                     chars("～￥♡★✓×→" if page else "'\":;/?\\") + [back]]
        else:
            upper = not self.chinese and self.shift
            for row in ("qwertyuiop", "asdfghjkl", "zxcvbnm"):
                letters = chars(row.upper() if upper else row)
                if len(row) == 7:
                    side = key(
                        "shift", ("⇧", "大写", "锁定")[self.shift], 1.4, "active" if upper else "tool")
                    letters = [side, *letters, back]
                elif len(row) == 9:
                    pad = key("", "", .5, "empty")
                    letters = [pad, *letters, pad]
                rows.append(letters)
        rows.append([sym, lang, comma, space, period, enter])
        return rows
