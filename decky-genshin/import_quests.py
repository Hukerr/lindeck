#!/usr/bin/env python3
"""Build a reproducible quest index. Cache only public references in a working directory."""
from __future__ import annotations

import argparse
from collections import Counter
from datetime import date
import json
from pathlib import Path
import re
import time
from urllib.parse import urlencode
from urllib.request import Request, urlopen

from quest_data import (CHAPTERS, DIRECTORY, PAGE, chapter_rows, correct, merge, normalize, page_index,
                        page_rows, source_key, visible, clean, wiki_part, wiki_record, wiki_steps)

ROOT = Path(__file__).resolve().parent
WIKI = "https://wiki.biligame.com/ys/api.php?"
DAILY = "|".join("委托任务/" + n for n in ("蒙德", "璃月", "稻妻", "须弥", "枫丹", "纳塔", "其他"))
ARTICLES = {"怀宝应自珍": 48810449, "盐花": 36254237, "林中奇遇": 27849926, "绀田事话": 7673885,
            "祭神奏上": 18180697, "远吕羽氏遗事": 7791109, "远吕羽氏遗事·其二": 33689288,
            "远吕羽氏遗事·其三": 33689288}


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    buf = json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n"
    temp = path.with_suffix(".pending")
    temp.write_bytes(buf.encode())
    temp.replace(path)


def read(path):
    return json.loads(path.read_bytes())


def request(url):
    req = Request(url, headers={"User-Agent": "LinDeck-QuestIndexer/1.0 (+https://github.com/Hukerr/lindeck)",
                                "x-rpc-wiki_app": "genshin"})
    for attempt in range(4):
        time.sleep(0.3 + attempt * 5)
        try:
            with urlopen(req, timeout=25) as resp:
                return json.load(resp)
        except (OSError, ValueError):
            if attempt == 3:
                raise


def wiki(**kwargs):
    return request(WIKI + urlencode({"action": "query", "format": "json", **kwargs}))


def download(cache):
    # Use a fresh cache to recheck changed guides. Interrupted imports can resume.
    for name, url in (("proj.dat", CHAPTERS), ("task.dat", DIRECTORY)):
        if not (cache / name).exists():
            write(cache / name, request(url))
    for name, keys, url, folder in (
        ("chapters", [v["id"] for v in read(cache / "proj.dat")["data"]["items"].values()
                      if visible(v)], CHAPTERS + "/", "raw"),
        ("guides", page_index(read(cache / "task.dat")), PAGE, "pages"),
    ):
        print(name, len(keys), flush=True)
        for key in keys:
            path = cache / folder / f"{key}.json"
            if path.is_file():
                continue
            data = request(url + str(key))["data"]
            if folder == "raw":
                for g in data["storyList"].values():
                    for k in list(g):
                        if k not in ("id", "info", "story"):
                            del g[k]
                    g["info"] = {"title": g["info"].get("title")}
                    for step in (g["story"] or {}).values():
                        for k in list(step):
                            if k not in ("id", "title", "isHidden"):
                                del step[k]
            else:
                data = data["page"]
                data = {k: data[k] for k in ("id", "name", "modules", "template_layout")}
                data["modules"] = [m for m in data["modules"]
                                   if m["name"] not in ("剧情对话", "任务剧情", "任务奖励", "对话")]
            write(path, data)
    manifest = {}
    for template in ("任务", "邀约事件", "系列任务", "多重系列任务"):
        more = {}
        while True:
            data = wiki(list="embeddedin", eititle="Template:" + template, eilimit=500, einamespace=0, **more)
            for item in data["query"]["embeddedin"]:
                manifest[str(item["pageid"])] = [template, item["title"]]
            if "continue" not in data:
                break
            more = data["continue"]
    write(cache / "wikilist.json", manifest)
    write(cache / "wd.dat", wiki(prop="revisions", rvprop="content|timestamp", titles=DAILY))
    missing = [k for k in manifest if not (cache / "wiki" / (k + ".json")).exists()]
    for i in range(0, len(missing), 28):
        batch = wiki(prop="revisions", rvprop="content|timestamp", pageids="|".join(missing[i:i + 28]))
        for k, g in batch["query"]["pages"].items():
            rev = g["revisions"][0]
            raw, links = wiki_part(rev["*"])
            write(cache / "wiki" / (k + ".json"), [g["title"], rev["timestamp"], raw, links])


def wiki_rows(cache):
    manifest = read(cache / "wikilist.json")
    series = {title: read(cache / "wiki" / f"{k}.json")[3] for k, (t, title) in manifest.items()
              if t == "邀约事件"}
    for k, (template, title) in manifest.items():
        if title in ("任务需要内容", "添加主线任务") or title.startswith(("用户:", "User:", "测试用")):
            continue
        if template in ("多重系列任务", "邀约事件"):
            continue
        _, _, raw, links = read(cache / "wiki" / f"{k}.json")
        q = wiki_record(k, title, raw, links, template, series)
        if q:
            yield q
    for p in read(cache / "wd.dat")["query"]["pages"].values():
        raw = re.sub("<!--.*?-->", "", p["revisions"][0]["*"], flags=re.S)
        parts = re.split(r"(?m)^===([^=\n]+?)===", raw)
        for title, body in zip(parts[1::2], parts[2::2]):
            name = clean(title)
            if not name or len(name) > 35:
                continue
            flow = body.partition("任务流程")[2].split("关联任务")[0]
            district = p["title"].split("/")[-1]
            row = dict(name=name, kind="委托", wiki=p["pageid"], steps=wiki_steps(flow))
            if district != "其他":
                row["area"] = district
            yield row


def compile_index(cache, stamp):
    rows, keys = [], []
    for info in read(cache / "proj.dat")["data"]["items"].values():
        if not visible(info):
            continue
        key = info["id"]
        data = read(cache / "raw" / f"{key}.json")
        if data["info"]["id"] != key:
            raise ValueError(key)
        rows.extend(chapter_rows(data))
        keys.append(source_key("feed", key, info["chapterCount"]))
    rows.extend(wiki_rows(cache))
    for k, (template, _) in read(cache / "wikilist.json").items():
        if template == "任务":
            keys.append(source_key("wiki", int(k), read(cache / "wiki" / f"{k}.json")[1]))
    for key, meta in page_index(read(cache / "task.dat")).items():
        page = read(cache / "pages" / f"{key}.json")
        if int(page["id"]) != key:
            raise ValueError(key)
        rows.extend(page_rows(page, meta))
        keys.append(source_key("obc", key, meta))
    rows = correct(merge(rows))
    for q in rows:
        article = ARTICLES.get(q["name"]) or ARTICLES.get(q.get("chapter"))
        if article:
            q["article"] = article
        if q["name"].startswith("清籁逐雷记·"):
            q["video"] = "BV1uv411P7is"
    return {"schema": 1, "date": stamp, "sources": keys, "rows": rows}


def report(data):
    rows = data["rows"]
    print("任务记录", len(rows), "不同标题", len({normalize(q["name"]) for q in rows}),
          "有目标", sum(bool(q["steps"]) for q in rows), "目标", sum(len(q["steps"]) for q in rows))
    print(Counter(q["kind"] for q in rows))
    print({field: sum(field in q for q in rows) for field in ("wiki", "feed", "obc", "article", "video")})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, default=ROOT / "out" / "quest-sources")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    target = ROOT / "quests.json"
    if not args.offline:
        download(args.cache)
    data = compile_index(args.cache, read(target)["date"] if args.check else date.today().isoformat())
    report(data)
    if args.check:
        if read(target) != data:
            raise SystemExit("公开资料或解析结果有变化，请核对后更新")
    elif len(data["rows"]) > 2000 and sum(len(q["steps"]) for q in data["rows"]) > 15000:
        write(target, data)
    else:
        raise SystemExit("资料不完整，保留原库")
