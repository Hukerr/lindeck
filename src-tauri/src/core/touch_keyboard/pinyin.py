"""Offline pinyin. Only the compiled dictionary is persistent."""

from bisect import bisect_left
from functools import lru_cache
import gzip
from heapq import nlargest
from typing import NamedTuple


LIMIT = 48
# Physical neighbours on the three staggered QWERTY rows.
_KEYS = {letter: (x + offset, y)
         for y, (offset, row) in enumerate(((0, "qwertyuiop"), (.5, "asdfghjkl"), (1.5, "zxcvbnm")))
         for x, letter in enumerate(row)}
NEAR = {a: "".join(b for b, (u, v) in _KEYS.items()
                   if a != b and abs(x - u) <= 1 and abs(y - v) <= 1)
        for a, (x, y) in _KEYS.items()}


class Choice(NamedTuple):
    word: str
    used: int


class Correction(Choice):
    """A spelling suggestion the user can distinguish from exact readings."""


def entries(line):
    return tuple((ord(item[0]) - 64, item[1:]) for item in line.split(" ") if item)


class Table:
    """Sorted rows from build_touch_pinyin.py, decoded only when requested."""
    def __init__(self, block):
        self.rows = block.split(b"\n")
        self.get = lru_cache(maxsize=192)(self.lookup)

    def lookup(self, code):
        key = code.encode() + b"\t"
        i = bisect_left(self.rows, key)
        if i < len(self.rows) and self.rows[i].startswith(key):
            return entries(self.rows[i][len(key):].decode())
        return ()


def edits(code):
    # One typo only. Do not recursively correct a correction.
    for i, letter in enumerate(code):
        before, after = code[:i], code[i+1:]
        if after and after[0] != letter:
            yield before + after[0] + letter + after[1:], 0
        yield before + after, 0 if before.endswith(letter) or after.startswith(letter) else 5
        for other in NEAR[letter]:
            yield before + other + after, 3
        # A dropped vowel, a missing h after z/c/s or the g in an -ng.
        for other in "aiuoe" + ("h" if letter in "zcs" else "g" if letter == "n" else ""):
            yield before + letter + other + after, 5


class Pinyin:
    def __init__(self, packed):
        version, full, short, tails, completions = gzip.decompress(packed).split(b"\n\n")
        if version != b"LD-PY1":
            raise ValueError("Unsupported pinyin dictionary")
        self.picks = {}
        self.follow_picks = {}
        self.short = Table(short)
        self.tails = Table(tails)
        self.completions = Table(completions)
        self.full = dict(line.split("\t", 1) for line in full.decode().split("\n"))
        self.spellings = list(self.full)
        self.longest = max(map(len, self.full))
        self.words = lru_cache(maxsize=256)(lambda code: entries(self.full.get(code, "")))
        self.remaining = lru_cache(maxsize=128)(self._remaining)
        self.suggest = lru_cache(maxsize=96)(self._suggest)
        self.correct = lru_cache(maxsize=96)(self._correct)

    @staticmethod
    def _record(table, key, word):
        if len(table) >= 128 and key not in table:
            table.pop(next(iter(table)))
        table[key] = word

    def remember(self, code, choice, context=""):
        if choice.used:
            self._record(self.picks, code[:choice.used], choice)
        if context and context[-1].isalnum() and not context[-1].isascii():
            self._record(self.follow_picks, context[-4:], choice.word)

    def predict(self, text):
        seen = {}
        for size in range(min(len(text), 4), 0, -1):
            tail = text[-size:]
            learned = self.follow_picks.get(tail)
            if learned:
                seen[learned] = None
            for _, word in self.tails.get(tail):
                seen.setdefault(word, None)
        return [Choice(word, 0) for word in list(seen)[:16]]

    def _remaining(self, code):
        # A single syllable can have hundreds of rare homophones. The same
        # prefix survives several taps; reuse its immutable later pages.
        return tuple(Choice(word, len(code)) for _, word in self.words(code)[6:])

    def _suggest(self, raw):
        n = len(raw)
        if n <= 4:
            return self.completions.get(raw)
        # Long prefixes have few continuations. No short-prefix scan per tap.
        begin = bisect_left(self.spellings, raw)
        end = bisect_left(self.spellings, raw + "{")
        matches = []
        for code in self.spellings[begin:end]:
            if code != raw:
                weight, word = self.words(code)[0]
                matches.append((weight - (len(code) - n), word))
        return nlargest(6, matches)

    def _correct(self, raw):
        found = {}
        for spelling, penalty in edits(raw):
            if spelling not in self.full:
                continue
            score, word = self.words(spelling)[0]
            if len(word) >= 2 and score >= 26:
                found[word] = max(found.get(word, 0), score - penalty)
        return nlargest(3, found.items(), key=lambda pair: pair[1])

    def _parse(self, raw):
        """Best complete spelling for each prefix, retaining exact word ends."""
        n = len(raw)
        best = {0: (0, "")}
        prefixes = []
        for start in range(n):
            if start not in best:
                continue
            score, text = best[start]
            for end in range(start + 1, min(start + self.longest, n) + 1):
                code = raw[start:end]
                if code not in self.full:
                    continue
                items = self.words(code)
                if start == 0:
                    prefixes.append((end, items))
                weight, word = items[0]
                learned = self.picks.get(code)
                if learned and any(w == learned.word for _, w in items):
                    word = learned.word
                # Standalone nasal interjections rarely belong inside a phrase.
                penalty = 25 if code in ("n", "ng", "m") else 0
                option = (score + weight - 68 - penalty, text + word)
                if end not in best or best[end][0] < option[0]:
                    best[end] = option
        return best, prefixes

    def _mixed(self, raw, best):
        # A word can itself mix initials and spelled-out syllables. Also
        # join a full prefix or suffix with a common abbreviated phrase.
        direct = self.short.get(raw)
        if raw in self.full or (direct and direct[0][0] >= 34):
            return [word for _, word in direct[:6]]
        scores = {word: score for score, word in direct}
        for start, (score, text) in best.items():
            if start and len(raw) - start >= 2 and text not in ("呒", "嗯"):
                for weight, word in self.short.get(raw[start:])[:2]:
                    if weight >= 28:
                        value = weight + min(score + 14, -6)
                        scores[text + word] = max(value, scores.get(text + word, -1000))
        for split in range(2, min(len(raw)-1, 9)):
            prefix = self.short.get(raw[:split])
            if not prefix or prefix[0][0] < 32:
                continue
            suffix = raw[split:]
            if suffix in ("n", "ng", "m"):
                continue
            items = self.words(suffix) or self.short.get(suffix)
            if items and items[0][0] >= 32:
                weight, ending = items[0]
                for w, word in prefix[:2]:
                    if w >= 32:
                        value = w + weight - 53
                        scores[word + ending] = max(value, scores.get(word + ending, -1000))
        return nlargest(6, scores, key=scores.get)

    def choices(self, raw, context=""):
        if not raw or len(raw) > LIMIT or not raw.isascii() or not raw.isalpha():
            return []
        raw = raw.lower()
        n = len(raw)
        ranked = {}

        def offer(word, used=n, kind=Choice):
            # Corrections consume the typo. An identical-looking ordinary
            # prefix must still be available without eating the next letter.
            key = (word, Correction) if kind is Correction else word
            if key not in ranked and (used < n or (word, Correction) not in ranked):
                ranked[key] = kind(word, used)

        best, prefixes = self._parse(raw)
        exact = self.words(raw)
        if raw in self.picks:
            learned = self.picks[raw]
            offer(learned.word, n, type(learned))
        if raw in ("n", "m"):
            offer("你" if raw == "n" else "没")
        if context and exact:
            # Never invent a reading from context. Promote only an exact
            # candidate when it continues a known or recently chosen word.
            matching = {w for score, w in exact if score >= exact[0][0] - 16}
            for tail in self.predict(context)[:4]:
                if tail.word in matching:
                    offer(tail.word)
                    break
        corrections = ()
        if 4 <= n <= self.longest + 1 and (not exact or exact[0][0] < 30):
            corrections = self.correct(raw)
        # Preserve full readings, familiar mixed spellings and plausible
        # phrases. A strong correction can outrank a forced syllable split.
        if corrections and not exact and not self.short.get(raw) and not self.suggest(raw):
            word, confidence = corrections[0]
            score, phrase = best.get(n, (-1000, ""))
            if (confidence >= 34 and confidence - 68 >= score + 20
                    and (not phrase or not phrase.startswith(word))):
                offer(word, n, Correction)
        if n in best:
            offer(best[n][1])
        for _, word in exact[:6]:
            offer(word)
        mixed = self._mixed(raw, best) if n >= 2 else ()
        suggestions = self.suggest(raw)
        if not exact and suggestions and not self.short.get(raw) and n not in best:
            offer(suggestions[0][1])
        for word in mixed[:2]:
            offer(word)
        for word, _ in corrections:
            if word not in ranked:
                offer(word, n, Correction)
        for _, word in suggestions:
            offer(word)
        for word in mixed[2:]:
            offer(word)
        used = max(best)
        if 0 < used < n:
            offer(best[used][1], used)
        for end, items in reversed(prefixes):
            if end < n:
                for _, word in items[:6]:
                    offer(word, end)
        for end, items in reversed(prefixes):
            if len(items) > 6:
                for choice in self.remaining(raw[:end]):
                    ranked.setdefault(choice.word, choice)
        return list(ranked.values())
