#!/usr/bin/env python3
"""Export the bundled quest catalog as a searchable, self-contained local reference."""
from pathlib import Path
import html
import json

from quest_data import snapshot, validate, with_guides
from quest_notes import hint, reference

ROOT = Path(__file__).resolve().parent


def render(data):
    validate({"rows": data["rows"], "seen": {}})
    rows = []
    guides = json.loads((ROOT / "quest_guides.json").read_bytes())
    for row in with_guides(data["rows"], guides):
        item = dict(row)
        if not item["steps"] and not item.get("paths"):
            item["lead"] = reference(row)
        tips = {str(i): note for i, text in enumerate(row["steps"]) if (note := hint(row, text))}
        if tips:
            item["tips"] = tips
        rows.append(item)
    # Never allow a source label to terminate the JSON element.
    payload = json.dumps(rows, ensure_ascii=False, separators=(",", ":")).replace("<", r"\u003c")
    template = (ROOT / "quest_library.html").read_text("utf-8")
    return template.replace("@DATE@", html.escape(data["date"])).replace("@ROWS@", payload)


if __name__ == "__main__":
    dest = ROOT / "out" / "LinDeck-Quests.html"
    dest.parent.mkdir(exist_ok=True)
    content = render(snapshot(ROOT)).encode("utf-8")
    dest.write_bytes(content)
    print(dest, len(content))
