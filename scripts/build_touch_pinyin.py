"""Rebuild LinDeck's offline touch keyboard dictionary. No downloads at runtime."""

import argparse
import base64
import gzip
import hashlib
from collections import defaultdict
from itertools import product
import math
from pathlib import Path
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ("https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/"
          "+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/")
RAW = "jni/data/rawdict_utf16_65105_freq.txt"
HASH = "408700f28a56091fa07f3b849a0f134fbfc71e6b2ae9b3f52973a5b076f599ff"
NOTICE_HASH = "b5830d96fb5a7e7e7ebcc295f352846b4b998e78fdc8f9aa68e134d2e4b39986"


def read(source, checksum, local):
    if local:
        data = (local / Path(source).name).read_bytes()
    else:
        with urllib.request.urlopen(SOURCE + source + "?format=TEXT", timeout=45) as reply:
            data = base64.b64decode(reply.read())
    if hashlib.sha256(data).hexdigest() != checksum:
        raise ValueError(f"Unexpected upstream contents for {source}")
    return data


def pack(raw):
    # The Android source has one reading per line. Retain polyphonic readings,
    # store log frequencies in quarter nats and downrank uncommon glyphs.
    rows = []
    for line in raw.decode("utf-16").splitlines():
        word, freq, rare, *syllables = line.split()
        score = round(4 * math.log(float(freq))) - 12 * int(rare)
        rows.append(f"{word} {score} {' '.join(syllables)}\n")
    if len(rows) != 65105:
        raise ValueError("Incomplete source dictionary")
    return "".join(rows).encode("utf-8")


def index(words, phrases):
    """Compile the lookup tables once. Runtime never expands a word to variants."""
    full, short, tails, completions = (defaultdict(dict) for _ in range(4))

    def offer(table, code, word, score):
        table[code][word] = max(score, table[code].get(word, -100))

    for line in (words + phrases).splitlines():
        word, score, *sounds = line.split()
        weight = int(score)
        code = "".join(sounds)
        if not code.isascii() or not code.isalpha() or len(word) != len(sounds):
            raise ValueError(f"Invalid pinyin entry: {line}")
        offer(full, code, word, weight)
        if len(sounds) == 1:
            continue
        for size in range(1, len(word)):
            offer(tails, word[:size], word[size:], weight)
        offer(short, "".join(s[0] for s in sounds), word, weight)
        # Limit permutations for rare long entries. Their full readings and
        # all-initials spellings remain accessible.
        if len(sounds) == 2 or weight >= 25:
            for variant in product(*[(s, s[0]) for s in sounds]):
                abbreviation = "".join(variant)
                if abbreviation != code:
                    offer(short, abbreviation, word, weight)

    for code, items in full.items():
        word, score = max(items.items(), key=lambda pair: (pair[1], pair[0]))
        for size in range(1, min(5, len(code))):
            offer(completions, code[:size], word, score - (len(code) - size))

    # A row is key TAB score+word SPACE ... . The first byte of each entry
    # stores weight + 64. None of those bytes are separators.
    def encode(table, limit=None):
        lines = []
        for key in sorted(table):
            entries = sorted(((s, w) for w, s in table[key].items()), reverse=True)
            values = " ".join(chr(score + 64) + word for score, word in entries[:limit])
            lines.append(key + "\t" + values)
        return "\n".join(lines).encode("utf-8")

    return b"\n\n".join([b"LD-PY1", encode(full), encode(short, 10),
                         encode(tails, 12), encode(completions, 6)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", type=Path, help="Offline directory with the original files")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    words = pack(read(RAW, HASH, args.local))
    phrases = Path(__file__).with_name("touch_phrases.txt").read_text(encoding="utf-8")
    data = index(words.decode("utf-8"), phrases)
    notice = read("NOTICE", NOTICE_HASH, args.local)
    dst = ROOT / "src-tauri/src/core/touch_keyboard/pinyin.gz"
    attribution = ROOT / "src/lib/pinyin.NOTICE.txt"
    if args.check:
        if (gzip.decompress(dst.read_bytes()) != data or
                attribution.read_text(encoding="utf-8").strip() != notice.decode().strip()):
            raise ValueError("Rebuild dictionary or license file")
    else:
        compressed = gzip.compress(data, compresslevel=9, mtime=0)
        if len(compressed) > 2_000_000:
            raise ValueError("Dictionary exceeds the bundled asset size limit")
        dst.write_bytes(compressed)
        attribution.write_bytes(notice.strip(b"\n") + b"\n")
    print(f"{dst.name} · 65105 entries · {dst.stat().st_size} bytes")


if __name__ == "__main__":
    main()
