"""Match Chinese in-game tracking text locally. Return catalog data, never OCR lines."""
from __future__ import annotations

from collections import Counter, defaultdict
import re
import time

COUNT = re.compile(r"(?<!\d)(\d{1,3})\s*[/／]\s*(\d{1,3})(?!\d)")
EMBEDDED_COUNT = re.compile(r"[(（]?\s*\d{1,3}\s*[/／]\s*\d{1,3}\s*[）)]?")
METRES = re.compile(r"(\d{1,5})\s*[mM米]$")
GENERIC = re.compile(r"^(?:前往(?:指定地点|目标地点|任务地点|目的地|指定位置)|与派蒙(?:交谈|对话)|"
                     r"(?:击败|打倒|消灭)(?:所有|出现的|附近的)?(?:魔物|敌人)|继续(?:向前)?(?:前进|探索)|"
                     r"与众人(?:对话|交谈)|调查(?:周围|附近|线索)?|离开|对话)$")
STALE = 75
DIRS = {"← 画面左侧", "画面右侧 →", "↑ 画面中央"} | {
    "小地图 · " + d for d in ("左", "右", "上", "下", "左上", "左下", "右上", "右下")}


def progress(lines):
    values = {(int(a), int(b)) for line in lines for a, b in COUNT.findall(line)
              if 0 <= int(a) <= int(b) <= 999 and int(b) > 0}
    return next(iter(values)) if len(values) == 1 else None


def variants(key):
    for i in range(len(key)):
        yield key[:i] + key[i+1:]


def near(a, b):
    if len(a) == len(b):
        return sum(x != y for x, y in zip(a, b)) <= 1
    if len(a) < len(b):
        a, b = b, a
    return len(a) == len(b) + 1 and b in variants(a)


class Index:
    def __init__(self, rows, normalize):
        self.rows = rows
        self.normalize = normalize
        self.titles = defaultdict(set)
        self.chapters = defaultdict(set)
        self.actions = defaultdict(list)
        self.grams = defaultdict(set)
        for i, row in enumerate(rows):
            self.titles[normalize(row["name"])].add(i)
            for field in ("chapter", "part"):
                if row.get(field):
                    self.chapters[normalize(row[field])].add(i)
            for j, text in enumerate(row["steps"]):
                key = normalize(text)
                if len(key) >= 2:
                    self.actions[key].append((i, j))
        # Some commissions have identical names, metadata and lengths.
        # Choose a distinguishing objective across the full catalog, including
        # variants that would fall on another search page. Never feed this
        # picker-only label into OCR or persist it as quest progress.
        groups = defaultdict(list)
        self.options = list(rows)
        for i, r in enumerate(rows):
            groups[(r["name"], r.get("kind"), r.get("area"), r.get("chapter"),
                    r.get("part"), len(r["steps"]))].append(i)
        for group in groups.values():
            if len(group) == 1:
                continue
            counts = [Counter(col) for col in zip(*(rows[i]["steps"] for i in group))]
            order = sorted(range(len(counts)), key=lambda j: len(counts[j]), reverse=True)
            for n, i in enumerate(group, 1):
                steps = rows[i]["steps"]
                label = next((steps[j] for j in order if counts[j][steps[j]] == 1), "")
                self.options[i] = dict(rows[i], choice=label or f"同名资料 {n}/{len(group)}")

        # This index is for lookup only. Branch titles, hint text and action
        # headings are never candidates for screen tracking.
        self.guide_search = {}
        for r in self.options:
            if r.get("paths"):
                self.guide_search[r["wiki"]] = [
                    (normalize(p.get("label", "")), [normalize(t) for pair in p["steps"] for t in pair])
                    for p in r["paths"]]

        # A one-character edit in six or more characters preserves at least
        # one of three disjoint bigrams. Do not scan every step per frame.
        for key in self.actions:
            if len(key) >= 5:
                for j in range(len(key)-1):
                    self.grams[key[j:j+2]].add(key)

    def related(self, topics, offset=0, size=9):
        # Route hints use exact catalog headings only. Chapter titles may
        # also be event names. Keep these candidates out of OCR's indexes.
        keys = list(dict.fromkeys(filter(None, map(self.normalize, topics))))
        if not keys:
            return []
        hits = []
        for row in self.options:
            if row["kind"] not in ("世界", "魔神", "传说", "隐藏", "部族", "伴月", "冰宫密令"):
                continue
            part = row.get("part", "")
            labels = {self.normalize(s) for s in (row["name"], row.get("chapter", ""), part, part.split("·")[0])}
            rank = next((i for i, k in enumerate(keys) if k in labels), None)
            if rank is not None:
                hits.append((rank, row))
        hits.sort(key=lambda h: h[0])
        return [row for _, row in hits[offset:offset+size]]

    def search(self, text, offset=0, size=20, kind=""):
        pool = [r for r in self.options if r["kind"] == kind] if kind else self.options
        key = self.normalize(text)
        if not key:
            return pool[offset:offset+size] if not text.strip() else []
        hits = []
        for row in pool:
            name = self.normalize(row["name"])
            paths = self.guide_search[row["wiki"]] if row.get("paths") else ()
            branch = next((n for n, (label, _) in enumerate(paths) if key == label), None)
            if branch is not None or key == name:
                rank = 0
            elif key in name:
                rank = 1
            elif any(key in label for label, _ in paths):
                branch = next(n for n, (label, _) in enumerate(paths) if key in label)
                rank = 2
            elif key in self.normalize(row.get("chapter", "")) or key in self.normalize(row.get("part", "")):
                rank = 2
            elif key in self.normalize(row.get("area", "")) or key == self.normalize(row.get("kind", "")):
                rank = 3
            elif key in self.normalize(row.get("npc", "")) or key in self.normalize(row.get("start", "")):
                rank = 4
            elif any(key in self.normalize(step) for step in row["steps"]):
                rank = 5
            elif paths:
                branch = next((n for n, (_, text) in enumerate(paths) if any(key in t for t in text)), None)
                if branch is None:
                    continue
                rank = 6
            else:
                continue
            hits.append((rank, dict(row, matchPath=branch) if branch is not None else row))
        hits.sort(key=lambda h: h[0])
        return [r for _, r in hits[offset:offset+size]]

    def closest(self, key):
        if not 6 <= len(key) <= 52:
            return ""
        grams = [self.grams.get(key[j:j+2], ()) for j in range(0, len(key)-1, 2)]
        # The two rarest disjoint bigrams suffice for a single edit.
        pool = set().union(*sorted(grams, key=len)[:2])
        # An ordinal or an item count can be the only difference between objectives.
        numbers = re.findall(r"\d+", key)
        hits = [v for v in pool if near(v, key) and re.findall(r"\d+", v) == numbers]
        return hits[0] if len(hits) == 1 else ""


class Tracker:
    """Short-lived evidence. A stale dialogue or task list is never a new quest."""
    def __init__(self, index, instruction):
        self.db = index
        self.instruction = instruction
        self.reset()

    def reset(self):
        self.current = self.last = self.pending = None
        self.menu_hint = set()
        self.menu_until = 0
        self.at = self.observed = 0
        self.overlap = set()
        self.previous = ""
        self.arrow = ""
        self.marker_key = ""

    def pause(self):
        self.pending = self.last = None
        self.arrow = ""
        self.marker_key = ""
        self.overlap.clear()
        self.previous = ""

    def _read(self, frame):
        page = bool(frame.get("page"))
        words = [(self.db.normalize(t), score) for t, score in frame["lines"] if score >= .72]
        headings = {}
        banner = page or any("追踪" in t or t == "新任务" for t, _ in words)
        lines = []
        for text, score in words:
            if len(text) < 2 or "点击追踪" in text or "追踪目标" in text or text in ("新任务", "任务奖励"):
                continue
            if score >= .82:
                rows = self.db.titles.get(text, set()) | self.db.chapters.get(text, set())
                if rows:
                    headings[text] = rows
            lines.append(text)
        # A single label can be both a chapter and a quest. Different
        # labels on the same detail panel must describe the same record.
        scope = set.intersection(*headings.values()) if headings else set()
        if headings and not scope:
            self.current = None
            self.menu_hint.clear()
            return None, True
        if frame.get("page") == "hint":
            self.menu_hint = scope
            self.current = None
            self.menu_until = self.observed + 15
            return None, False
        # The menu reader includes *only* the active detail pane. In the
        # field, a name alone without the tracking banner can be a toast.
        # A long quest title can also be its first objective. Once there is
        # a separate objective, never let the heading outvote it by length.
        actions = [line for line in lines if line not in self.db.titles and line not in self.db.chapters
                   and "任务区" not in line and not METRES.fullmatch(line)]
        keys = actions + [a+b for a, b in zip(actions, actions[1:])]
        found = [key for key in keys if key in self.db.actions]
        if not found:
            found = [v for key in keys if (v := self.db.closest(key))]
        if not found and (not actions or not banner):
            found = [key for key in lines if key in self.db.actions]
        if not found:
            if page:
                self.menu_hint.clear()
                self.current = None
            if banner and len(scope) == 1:
                return (next(iter(scope)), -1, ""), False
            return None, bool(banner or len(scope) > 1)
        # When several objectives are visible, prefer an exact match to
        # the tracked title. Do not pick the longest of unrelated objectives.
        if len(set(found)) > 1:
            candidates = [v for v in found if any(i in scope for i, _ in self.db.actions[v])]
            found = candidates or found
            longest = max(found, key=len)
            if any(v not in longest for v in found):
                return None, True
        key = max(found, key=len)
        pairs = self.db.actions[key]
        matching = {i for i, _ in pairs}
        explicit = scope & matching
        if scope and not explicit and (banner or len(lines) > 1):
            self.current = None
            self.menu_hint.clear()
            return None, True
        # A passive menu preview is evidence for the very next HUD only.
        # It cannot override a different explicit title or a later quest.
        if explicit:
            self.menu_hint.clear()
        elif self.observed <= self.menu_until and not GENERIC.match(key):
            explicit = self.menu_hint & matching
        prior = self.current
        chosen = explicit or matching
        if not explicit and (len(chosen) > 1 or GENERIC.match(key) or len(key) < 4):
            # Adjacent stages can disambiguate an otherwise generic objective.
            if prior and prior[0] in chosen and any(i == prior[0] and (
                    prior[2] == key or (prior[1] < 0 and not prior[2]) or 0 <= prior[1] <= j <= prior[1] + 3) for i, j in pairs):
                chosen = {prior[0]}
            elif self.previous == key and self.pending and self.pending[0] in chosen and self.pending[2] == key:
                chosen = {self.pending[0]}
            elif self.previous != key and len(self.overlap & matching) == 1 and not GENERIC.match(key) and self.pending:
                chosen = self.overlap & matching
            else:
                self.previous, self.overlap = key, matching
                return (-1, -1, key), True
        self.previous, self.overlap = key, chosen
        if len(chosen) != 1:
            return (-1, -1, key), True
        i = next(iter(chosen))
        steps = [j for k, j in pairs if k == i]
        # A catalog may list each count separately. The counter on the
        # screen is the only evidence for which copy is currently tracked.
        row = self.db.rows[i]
        if any(COUNT.search(row["steps"][j]) for j in steps):
            count = progress(t for t, score in frame["lines"] if score >= .78)
            exact = [j for j in steps if count and progress([row["steps"][j]]) == count]
            return (i, exact[0] if len(exact) == 1 else -1, key), False
        j = steps[0]
        if len(steps) > 1:
            # A repeated instruction does not prove the first occurrence.
            j = -1
            if prior and prior[0] == i and prior[1] >= 0:
                candidates = [s for s in steps if prior[1] <= s <= prior[1]+3]
                if prior[2] == key and prior[1] in steps:
                    j = prior[1]
                elif prior[1]+1 in candidates and self.observed-self.at <= 6:
                    j = prior[1]+1
                elif len(candidates) == 1:
                    j = candidates[0]
        return (i, j, key), False

    def observe(self, frame, now=None):
        now = time.monotonic() if now is None else now
        if now - self.observed > 3:
            self.pause()
        if now - self.at > STALE:
            self.current = None
        self.observed = now
        pick, ambiguous = self._read(frame)
        direction = frame.get("direction", "")
        lines = [text for text, score in frame["lines"] if score >= .78]
        area = any("任务区" in s for s in lines)
        distances = [int(m[1]) for line in lines if (m := METRES.fullmatch(line.strip()))]
        if direction not in DIRS or area or frame.get("page") or len(distances) > 1:
            direction = ""
        arrow = direction if direction and direction == self.arrow and self.last == pick else ""
        self.arrow = direction
        self.last = pick
        previous_marker = self.marker_key
        self.marker_key = ""
        if not pick:
            self.pending = None
            self.previous = ""
            self.overlap.clear()
            # A new patch or a clipped objective may be absent from the catalog.
            # Allow only a verified moving marker and numeric distance here.
            # Do not expose the unread text or attribute it to the last quest.
            if direction and not ambiguous:
                labels = [self.db.normalize(line) for line in lines if not METRES.fullmatch(line.strip())]
                if len(distances) == 1 and len(labels) == 1 and len(labels[0]) >= 4:
                    self.marker_key = labels[0]
                    if arrow and self.marker_key == previous_marker:
                        self.current = None
                        self.menu_hint.clear()
                        return {"state": "marker", "direction": arrow, "metres": distances[0],
                                "instruction": "先跟随游戏标记。目标文字还没核对上，暂不显示任务名和步骤。"}
            return {"state": "ambiguous" if ambiguous else "waiting"}
        if pick != self.pending:
            self.pending = pick
            return {"state": "checking"}
        i, j, key = pick
        if i >= 0:
            self.menu_hint.clear()
            row = self.db.rows[i]
            if j >= 0 or not self.current or self.current[0] != i or key:
                self.current = pick
            self.at = now
        else:
            row = {}
        label = self.db.actions[key][0] if key else None
        target = self.db.rows[label[0]]["steps"][label[1]] if label else ""
        if j >= 0:
            target = row["steps"][j]
        target = EMBEDDED_COUNT.sub("", target).strip()
        advice = self.instruction(row, target, j)
        if i < 0 and key:
            # Some commissions share an action across multiple branches.
            # Give the common solution without guessing a branch or its source.
            notes = {self.instruction(self.db.rows[k], self.db.rows[k]["steps"][s], s)
                     for k, s in self.db.actions[key]}
            if len(notes) == 1:
                advice = next(iter(notes))
        result = {"state": "ambiguous" if ambiguous else "active", "step": j,
                  "target": target, "direction": arrow if key else "", "areaReached": area,
                  "instruction": advice, **row}
        # Only structured numeric progress leaves this boundary.
        count = progress(lines)
        if count:
            result["count"] = f"{count[0]}/{count[1]}"
        if len(distances) == 1 and not area and not frame.get("page"):
            result["metres"] = distances[0]
        return result
