"""Refresh the local cue index from the route project, without touching its files or fetching media."""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
CATALOG = ROOT / "src/catalog.json"
ROUTES = ROOT.parent / "decky-genshin/src"
SOURCES = """cape valley mondstadt islands starfell highlands crown mondExtra treasure harbor
liyue inazuma enkanomiyaGuide sumeru fontaine natlan nodkrai snezhnaya""".split()


def read(name):
    return json.loads((ROUTES / f"{name}.json").read_text(encoding="utf-8"))


def chapters():
    for source in SOURCES:
        yield from read(source)
    tips = read("oculiTips")
    for chapter in read("oculiOrder"):
        stops = [{"no": f"岩神瞳 {n}", **tips[str(key)]} for n, key in chapter["order"]]
        yield {"bvid": "BV1Df4y1i7jB", "page": chapter["page"], "stops": stops}


def refresh(series):
    # One video part may span multiple walks. Keep each reward in a multi-chest puzzle.
    parts = {(video["bvid"], p["page"]): p for video in series for p in video["parts"]}
    for part in parts.values():
        part["cues"] = []
    for chapter in chapters():
        key = (chapter["bvid"], chapter["page"])
        part = parts[key]
        for stop in chapter["stops"]:
            for point in [*stop.get("via", []), stop]:
                if point.get("t") is None:
                    continue
                label = point.get("no") or point["name"]
                t = point["t"]
                if type(t) is not int or not 0 <= t < part["duration"]:
                    raise ValueError(f"{key} {label} at {t}s outside video")
                cue = [t, label]
                if cue not in part["cues"]:
                    part["cues"].append(cue)
    for part in parts.values():
        part["cues"].sort(key=lambda row: row[0])
    print(f"{len(series)} videos, {len(parts)} parts, {sum(len(p['cues']) for p in parts.values())} cues")


def render(series):
    def compact(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    rows = []
    for video in series:
        header = compact({k: v for k, v in video.items() if k != "parts"})[:-1]
        parts = ",\n".join("    " + compact(part) for part in video["parts"])
        rows.append('  ' + header + ',"parts":[\n' + parts + '\n  ]}')
    return "[\n" + ",\n".join(rows) + "\n]\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    original = CATALOG.read_text(encoding="utf-8")
    videos = json.loads(original)
    refresh(videos)
    updated = render(videos)
    if parser.parse_args().check:
        if updated != original:
            raise SystemExit("Run python sync_cues.py to update the catalog")
    else:
        CATALOG.write_bytes(updated.encode("utf-8"))
