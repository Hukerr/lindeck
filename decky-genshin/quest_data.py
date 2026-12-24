"""Small, offline Chinese quest index and data-only updates. No screen inputs here."""
from __future__ import annotations

from hashlib import sha256
import html
import json
from pathlib import Path
import re
import time
import unicodedata
from urllib.parse import urlencode

WIKI = "https://wiki.biligame.com/ys/api.php?"

CHAPTERS = "https://gi.yatta.moe/api/v2/chs/quest"
DIRECTORY = ("https://api-takumi-static.mihoyo.com/common/blackboard/ys_obc/v1/home/"
             "content/list?channel_id=43&app_sn=ys_obc")
PAGE = "https://act-api-takumi-static.mihoyo.com/hoyowiki/genshin/wapi/entry_page?entry_page_id="
KINDS = {"aq": "魔神", "lq": "传说", "iq": "委托", "eq": "活动", "wq": "世界"}
BAD = re.compile(r"\$|(?:^|\b)test\b|beta测试|未实装|废弃|测试专用|^[0-9_]+$", re.I)
TAG = re.compile(r"<[^>]{0,512}>")
NUM = re.compile(r"[(（]?\s*\d+\s*/\s*\d+\s*[）)]?")
SAVE_LIMIT = 4 << 20


def normalize(label):
    return "".join(c for c in NUM.sub("", unicodedata.normalize("NFKC", label)).lower()
                   if "\u3400" <= c <= "\u9fff" or c.isascii() and c.isalnum())


def plain(value, limit=50):
    if not isinstance(value, str) or len(value) > 1024:
        return ""
    value = html.unescape(TAG.sub("", value)).strip().lstrip("#")
    if BAD.search(value):
        return ""
    value = re.sub(r"\{M#([^}]+)\}\{F#([^}]+)\}", r"\1或\2", value)
    value = re.sub(r"\{(?:REALNAME|NICKNAME|PLAYERAVATAR)[^}]*\}", "旅行者", value)
    value = " ".join(value.split())
    if len(value) > limit or any(c in value for c in "{}<>|\\") or not normalize(value):
        return ""
    return value


WIKI_KINDS = {"地图事件": "世界", "世界任务": "世界", "活动事件": "活动", "活动任务": "活动",
         "传说任务": "传说", "魔神任务": "魔神", "委托事件": "委托", "委托任务": "委托",
         "隐藏任务": "隐藏", "游逸旅闻": "旅闻", "部族纪闻": "部族", "邀约事件": "邀约",
         "热点事件": "热点", "伴月纪闻": "伴月", "突发事件": "突发", "彩蛋剧情": "隐藏",
         "冰宫密令": "冰宫密令"}


def field(raw, name):
    m = re.search(r"(?m)^\|\s*" + name + r"[ \t]*=([^\n]*)", raw)
    return m[1].strip() if m else ""


def clean(t):
    t = re.sub(r"\[\[(?:[^][|]*\|)?([^][|]+)\]\]", r"\1", t.strip(" *\t\r\n"))
    t = re.sub(r"\{\{(?:颜色|图标|color)\|(?:[^{}|]*\|)?([^{}|]+)\}\}", r"\1", t)
    return plain(t.rstrip("}").replace("'''", "").replace("''", ""))


def wiki_steps(text):
    result = []
    for line in text.splitlines():
        if not line.strip().startswith(("*", "#")):
            continue
        label = clean(re.split(r"(?i)<br|<ref|\{\{提示", line)[0])
        if (2 <= len(label) <= 36 and not any(k in label for k in ("。", "：", "文件", "相关任务", "注："))
                and (not result or result[-1] != label)):
            result.append(label)
    return result


# Extra trigger conditions from location labels on the linked encounter pages.
TRIGGERS = {
    149323: "蒙德骑士团图书馆", 149324: "蒙德骑士团图书馆", 149325: "蒙德骑士团图书馆",
    149417: "归离原以南的山野", 149420: "璃月港以北的海边", 149422: "夜晚，天衡山以北",
    149504: "使用纳塔合成台后", 149505: "使用纳塔合成台后", 149506: "与纳塔凯瑟琳交谈后",
    149507: "与纳塔凯瑟琳交谈后",
    149508: "稻妻城 · 秋沙钱汤", 149509: "稻妻城 · 秋沙钱汤",
    149510: "璃月港 · 万民堂", 149511: "璃月港 · 万民堂",
    149514: "稻妻城 · 花见坂", 149515: "稻妻城 · 花见坂", 149516: "白狐之野",
    149517: "白狐之野", 149518: "稻妻城 · 小仓屋", 149519: "鸣神大社",
    149521: "稻妻城", 149522: "蒙德城 · 天使的馈赠", 149523: "稻妻城外",
    149755: "枫丹廷区", 149756: "枫丹廷", 149757: "须弥城外 · 二净甸", 149758: "须弥城外 · 二净甸",
    149759: "须弥城 · 寂静园", 149760: "教令院 · 智慧宫", 149762: "枫丹廷外",
    149769: "枫丹廷 · 瓦萨利回廊", 149770: "枫丹廷 · 纳博内区", 149771: "枫丹廷 · 利奥奈区",
    149772: "伊黎耶林区", 149773: "枫丹廷 · 瓦萨利回廊", 149774: "厄里那斯水边",
    149775: "塞洛海原水下", 149778: "枫丹廷 · 灰河", 150393: "那夏镇",
    150640: "与挪德卡莱凯瑟琳交谈后", 150695: "使用挪德卡莱合成台后",
    150785: "叮铃哐啷蛋卷工坊", 150821: "叮铃哐啷蛋卷工坊", 150820: "那夏镇",
    150787: "挑战霜凝的机枢后", 150904: "挑战霜凝的机枢后",
    150831: "希汐岛 · 霜月之坊", 151095: "希汐岛 · 霜月之坊", 151145: "希汐岛 · 霜月之坊",
    150874: "与秘谜书屋店主萨维特交谈后", 150890: "与伏尼契商会员工塔尔诺交谈后",
    150903: "苔骨荒原", 151148: "终夜长茔", 151211: "终夜长茔",
    161183: "与挪德卡莱凯瑟琳交谈后", 161219: "使用挪德卡莱合成台后",
    161242: "与秘谜书屋店主萨维特交谈后", 161250: "流泉之众",
    161546: "翘英庄", 161597: "挑战月童的库藏后", 161601: "与聚所·西风戍垒交互后",
    161629: "碧水原", 161658: "枫丹廷 · 瓦萨利回廊", 163403: "蒙德城",
    163836: "西风大教堂门口", 163937: "与蒙德城凯瑟琳交谈后", 164237: "与聚所·西风戍垒交互后",
    176684: "与至冬凯瑟琳交谈后", 176685: "科洛列夫茨基剧院室内", 176686: "科洛列夫茨基剧院外",
    176687: "科洛列夫茨基剧院外", 176690: "游雪的护刃附近", 176691: "游雪的护刃附近",
    176786: "挑战逆悬的冰河后", 176787: "海屑镇车站", 176885: "在列车总站召唤列车后",
    176886: "在列车总站召唤列车后", 176887: "挑战逆悬的冰河后", 176889: "挑战荒坠的圣迹后",
    176893: "在凝露镇召唤列车后", 176895: "科洛列夫茨基剧院", 176905: "至冬堡 · 老庭院餐厅",
    176906: "科洛列夫茨基剧院", 176907: "科洛列夫茨基剧院", 176908: "科洛列夫茨基剧院",
}


def wiki_record(k, title, raw, links, template="任务", series=None):
    if title in ("任务需要内容", "添加主线任务") or title.startswith(("用户:", "User:", "测试用")):
        return None
    kind = WIKI_KINDS.get(field(raw, "任务类型"), "委托" if title in ("邪恶的扩张", "波倾浪覆", "安全运输法则") else "其他")
    if template == "系列任务" and kind != "邀约":
        return None
    name = clean(field(raw, "任务名称")) or clean(re.sub(r"（(?:任务|世界任务|委托任务)）$", "", title))
    if not name:
        return None
    text = re.split(r"(?m)^(?:\|任务流程[ \t]*=|==\s*任务流程\s*==)", raw, maxsplit=1)
    flow = re.split(r"(?m)^(?:\|\w+=|==[^=])", text[-1], maxsplit=1)[0] if len(text) > 1 else ""
    chapter = clean(re.split("[,，]", field(raw, "系列任务"))[-1])
    if title == "帮派的日常任务" and kind == "邀约":
        name = "帮派的日常事务"
    q = dict(name=name, kind=kind, steps=wiki_steps(flow), wiki=int(k))
    area = clean(field(raw, "任务地区"))
    if area and len(area) <= 16:
        q["area"] = area
    if chapter and chapter != name:
        q["chapter"] = chapter
    location = re.sub(r"\d+px", "", clean(field(raw, "领取地点"))).strip()
    location = location.replace("（下图红圈处）", "")
    if location.startswith("由以下"):
        location = ""
    if kind == "旅闻":
        where = re.match(r"在([^，。…]{2,17})，", field(raw, "任务描述2"))
        if where and not re.search("建议|帮助|过程|监督|敦促|遇见|察觉", where[1]):
            location = clean(where[1])
        location = TRIGGERS.get(int(k), location)
    if location and len(location) <= 26 and not any(x in location for x in ("文件", "file:", "File:", "jpg", "png", "]]", "#", "位置", "NPC会移动", "任务条件", "任务：")):
        q["start"] = location
    before = re.search(r"\[\[([^#|\]]+)", field(raw, "前置任务"))
    if before and clean(before[1]):
        q["before"] = clean(before[1])
    for link in links + (series or {}).get(chapter, []):
        if link.startswith("bilibili.com/video/"):
            q.setdefault("video", link.split("/")[-1])
        if link.startswith("miyoushe.com/ys/article/"):
            q.setdefault("article", int(link.split("/")[-1]))
    return q


def wiki_part(raw):
    raw = re.sub("<!--.*?-->", "", raw, flags=re.S)
    links = list(dict.fromkeys(re.findall(
        r"(?:miyoushe.com/ys/article/\d+|bilibili.com/video/BV[0-9a-zA-Z]{10})", raw)))
    text = re.split(r"(?m)^==\s*(?:任务剧情|剧情对话|对话|任务攻略|活动对话)\s*==", raw)[0][:7000]
    return text, links


def wiki_index(read):
    """Page revisions, not view counts. Only public template members are queried."""
    pages = []
    more = {}
    for _ in range(16):
        url = WIKI + urlencode(dict(action="query", format="json", generator="embeddedin",
                                    geititle="Template:任务", geilimit=500, geinamespace=0,
                                    prop="revisions", rvprop="ids|timestamp", **more))
        data = json.loads(read(url, 2 << 20))
        for page in data["query"]["pages"].values():
            key = page["pageid"]
            stamp = page["revisions"][0]["timestamp"]
            if type(key) is int and 0 < key < 10**8 and valid_stamp(stamp):
                pages.append((key, stamp))
        more = data.get("continue")
        if not more:
            return sorted(pages, key=lambda x: x[1], reverse=True)
        if set(more) != {"continue", "geicontinue"}:
            break
    raise ValueError("百科目录不完整")


def valid_stamp(value):
    return isinstance(value, str) and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", value)


def wiki_update(key, stamp, read):
    url = WIKI + urlencode(dict(action="query", format="json", prop="revisions",
                                rvprop="content|timestamp", pageids=key))
    page = json.loads(read(url, 4 << 20))["query"]["pages"][str(key)]
    rev = page["revisions"][0]
    if page["pageid"] != key or rev["timestamp"] != stamp:
        raise ValueError("百科任务已变更")
    item = wiki_record(key, page["title"], *wiki_part(rev["*"]))
    return [item] if item else []


def visible(item):
    return (item.get("type") in KINDS and type(item.get("id")) is int and
            0 < item["id"] < 100000000 and not BAD.search(str(item.get("chapterTitle") or "")))


def chapter_rows(chapter):
    info = chapter["info"]
    if not visible(info):
        return []
    chapter_name = plain(info["chapterTitle"])
    subtitle = plain(info.get("chapterNum"))
    if "无引用" in subtitle:
        chapter_name = subtitle = ""
    rows = []
    for quest in (chapter.get("storyList") or {}).values():
        name = plain(quest["info"].get("title"))
        if not name or not isinstance(quest.get("id"), int):
            continue
        steps = []
        for entry in (quest.get("story") or {}).values():
            label = plain(entry.get("title"), 68)
            if label and label not in ("预留", "备用") and not entry.get("isHidden") and (not steps or steps[-1] != label):
                steps.append(label)
        if name == "紧急修理" and steps and steps[-1] == "前去查看详情":
            steps.insert(0, steps.pop())
        if quest["id"] in ORDER:
            signature, order = ORDER[quest["id"]]
            if sha256("\n".join(steps).encode()).hexdigest().startswith(signature):
                steps = [steps[i] for i in order]
        row = dict(name=name, kind=KINDS[info["type"]], steps=steps,
                   feed=info["id"], story=quest["id"])
        if chapter_name and chapter_name != name:
            row["chapter"] = chapter_name
        if subtitle:
            row["part"] = subtitle
        rows.append(row)
    return rows


def page_index(data):
    channel = data["data"]["list"][0]
    if channel["id"] != 43:
        raise ValueError("任务目录不匹配")
    pages = {}
    for item in channel["list"]:
        title = plain(item["title"], 80)
        key = item["content_id"]
        if not title or type(key) is not int or not 0 < key < 100000000:
            continue
        info = json.loads(json.loads(item["ext"])["c_43"]["filter"]["text"])
        fields = {k: plain(v) for k, v in (f.split("/", 1) for f in info if "/" in f)}
        kind = fields.get("任务类型", "世界").replace("任务", "").replace("限时", "活动")
        pages[key] = (title, kind or "世界", fields.get("任务区域", ""))
    return pages


# Route links listed under the "剧情对话" heading of the official hangout pages.
HANGOUTS = {501056: 50254019, 6880: 41704950, 6741: 39659393, 6472: 37901048, 6270: 36350461,
            6269: 14160451, 6268: 14173044, 4219: 25508670, 4190: 24454894, 3216: 12394872,
            3215: 12394872, 3192: 10925405, 3191: 10925405, 3190: 5767769, 3189: 5829514,
            1742: 5003545, 1729: 5023317, 1728: 5012121, 1727: 4996360}


def page_rows(page, meta):
    """Follow layout order. API modules themselves are not ordered by quest."""
    chapter, kind, area = meta
    modules = {m["id"]: m for m in page["modules"] if not m.get("is_hidden")}
    rows = []
    for tab in page["template_layout"]["tab"]:
        for group in tab["module_group"]:
            name = ""
            steps, links, context = [], [], {}
            for ref in group["module"]:
                mod = modules.get(ref["id"])
                if not mod or mod["name"] in ("剧情对话", "任务剧情", "任务奖励", "对话"):
                    continue
                for component in mod["components"]:
                    if component["component_id"] == "base_info":
                        name = re.sub(r"^[一二三四五六七八九十\d]+、", "", plain(mod["name"]))
                    if component["component_id"] == "rich_base_info":
                        for field in json.loads(component["data"]).get("list", []):
                            dest = {"前置任务": "before", "后续任务": "after", "起始npc": "npc",
                                    "接取npc": "npc"}.get(field["key"].lower())
                            if not dest:
                                continue
                            values = " ".join(field.get("value") or [])
                            # First paragraph is the starting NPC. Subsequent
                            # paragraphs often contain a landmark or a trigger.
                            pieces = re.split(r"(?i)</p>|<br\s*/?>", values)
                            labels = [s for p in pieces if (s := plain(p))]
                            if dest == "npc":
                                labels = labels[:1]
                            text = "、".join(dict.fromkeys(labels))
                            if (text and len(text) <= 48 and text not in
                                    ("无", "暂无", "待补充", "无前置任务", "无起始NPC", "无后续任务")):
                                context[dest] = text
                    if component["component_id"] != "collapse_panel":
                        continue
                    raw = json.loads(component["data"]).get("rich_text") or ""
                    links += re.findall(r"(?:mihoyo|miyoushe)\.com/ys/article/([0-9]{4,12})\b", raw)
                    if mod["name"] in ("任务过程", "任务流程", "任务步骤"):
                        for block in re.findall(r"<li\b[^>]*>(.*?)</li>|[➢➤](.*?)(?=</p>|<br|$)", raw, re.S):
                            text = plain(re.split(r"</p>|<br", block[0] or block[1])[0])
                            if text and len(text) <= 36 and "。" not in text and "：" not in text:
                                steps.append(text)
            if name and name not in ("基础信息", "基本信息", "任务信息", "任务名称"):
                if int(page["id"]) == 3854 and name == "巨渊的馈赠":
                    name = "黯淡蘑菇的求救"
                if name.startswith("黄金梦乡·"):
                    chapter, name = name.split("·", 1)
                if chapter == "献给某人的蔷薇系列任务" and "·" not in name:
                    name = "献给某人的蔷薇·" + name
                if chapter.startswith("邀约事件"):
                    kind = "邀约"
                    episode = re.search("「([^」]+)」", chapter)
                    if episode:
                        name = episode[1]
                elif kind == "其他" and "嵴锋" in chapter:
                    kind = "部族"
                    name = chapter
                row = dict(name=name, steps=steps, kind=kind, obc=int(page["id"]))
                if name != chapter:
                    row["chapter"] = chapter
                if area:
                    row["area"] = area
                if links:
                    row["article"] = int(links[0])
                for dest, text in context.items():
                    if normalize(text) not in (normalize(name), normalize(chapter)):
                        row[dest] = text
                rows.append(row)
    if not rows:
        title = re.search("「([^」]+)」", chapter) if chapter.startswith("邀约事件") else None
        rows.append(dict(name=title[1] if title else chapter, steps=[], kind="邀约" if title else kind,
                         obc=int(page["id"]), area=area))
    for row in rows:
        if row["obc"] in HANGOUTS:
            row.setdefault("article", HANGOUTS[row["obc"]])
    return rows


# Different quest releases and parallel objectives sometimes share a
# heading. Attach the reference to its actual branch, not the first match.
WIKI_BRANCH = {151296: 21022, 151297: 21004, 151300: 73294, 151301: 73295, 151302: 73296,
               160292: 14012, 163681: 12037, 163901: 76192}
PAGE_BRANCH = {(720, "宝藏归离（其一）"): 21022, (720, "宝藏归离（其二）"): 21004,
               (6546, "画家漂流记（第一日）"): 73294, (6546, "画家漂流记（第二日）"): 73295,
               (6546, "画家漂流记（第三日）"): 73296, (503916, "流燃的源火·其一"): 75170,
               (503916, "流燃的源火·其二"): 75171, (503916, "流燃的源火·其三"): 75172,
               (501326, "神秘信件"): 13035, (5896, "堕落之梦"): 13014,
               (2247, "非自愿的献祭"): 8000, (592, "澄清之泪"): 383,
               (7252, "瞳孔里和固形魔咒"): 79046, (3622, "三界路飨祭·后日谈"): 40051}


def _branch_score(row, source):
    """Use actual objectives, not publication order, for similarly named quest branches."""
    steps = [normalize(t) for t in row["steps"]]
    other = [normalize(t) for t in source["steps"]]
    overlap = len(set(steps).intersection(other))
    return (bool(steps and steps == other),
            overlap / max(1, len(set(steps).union(other))),
            bool(row.get("chapter") and row["chapter"] == source.get("chapter")),
            row["kind"] == source["kind"])


def merge(rows, *, existing=0):
    """Combine source metadata only for the same title. Keep different branches distinct."""
    index = {}
    result = []
    stories = {r["story"]: r for r in rows if r.get("story")}
    for pos, src in enumerate(rows):
        if pos < existing:
            # A shipped snapshot has already resolved homonyms. A fresh
            # revision must not collapse distinct quests from the base.
            result.append(src)
            index.setdefault(normalize(src["name"]), []).append(src)
            continue
        if not src.get("story"):
            branch = WIKI_BRANCH.get(src.get("wiki")) or PAGE_BRANCH.get((src.get("obc"), src["name"]))
            if branch in stories:
                src = dict(src, name=stories[branch]["name"])
        else:
            branch = None
        key = normalize(src["name"])
        if not key:
            continue
        matches = index.setdefault(key, [])
        if existing and src.get("story") and not (src.get("chapter") or src.get("part")) and any(
                r.get("wiki") and r["steps"] == src["steps"] for r in matches):
            # Mirrored event entries were merged before wiki type enrichment
            # in the shipped catalog. They are still duplicates on refresh.
            continue
        candidates = [r for r in matches if (not branch or r.get("story") == branch)
                   and not (src.get("story") and r.get("story") and
                   src["steps"] != r["steps"]) and not (src.get("obc") and r.get("obc") and
                   src["obc"] != r["obc"]) and (src["kind"] == r["kind"] or
                   src.get("wiki") or src.get("obc"))]
        if len(candidates) > 1 and not src.get("story"):
            old = max(candidates, key=lambda r: _branch_score(r, src))
        else:
            old = candidates[0] if candidates else None
        if old is None:
            old = dict(src)
            result.append(old)
            matches.append(old)
            continue
        for field in ("wiki", "obc", "area", "chapter", "part", "article", "video", "before", "start", "npc", "after"):
            if src.get(field) and not old.get(field):
                old[field] = src[field]
        if src.get("wiki") and src["kind"] != "其他" and old.get("wiki") == src["wiki"]:
            if old["kind"] != "活动" or src["kind"] not in ("传说", "世界"):
                old["kind"] = src["kind"]
        if not old["steps"] and src["steps"]:
            old["steps"] = src["steps"]
        elif src.get("wiki") and old.get("story") and src["steps"]:
            old["steps"] = walkthrough_order(old["steps"], src["steps"])
    # An overview can include several successive parts or daily variations.
    # Only reuse its link when it covers all the objectives of the other part.
    for src in rows[existing:]:
        if not src.get("wiki") or src.get("story") or not src["steps"]:
            continue
        matches = index.get(normalize(src["name"]), ())
        if len(matches) < 2:
            continue
        guide = {normalize(t) for t in src["steps"]}
        for dst in matches:
            if dst.get("wiki") or not dst.get("story") or not dst["steps"]:
                continue
            related = {normalize(t) for t in dst["steps"]}
            if (len(related) >= 2 and related < guide
                    and (dst["kind"] == src["kind"] or dst["kind"] == "活动" and src["kind"] == "传说")):
                dst["wiki"] = src["wiki"]
                if src.get("area"):
                    dst.setdefault("area", src["area"])
    return [r for r in result if r["steps"] or r.get("wiki") or r.get("obc")]


def walkthrough_order(steps, reference):
    """Use a walkthrough's order only for a complete permutation, retaining HUD spelling."""
    if len(steps) != len(reference):
        return steps
    by_name = {}
    for label in reversed(steps):
        by_name.setdefault(normalize(label), []).append(label)
    ordered = []
    for label in reference:
        choices = by_name.get(normalize(label))
        if not choices:
            return steps
        ordered.append(choices.pop())
    return ordered


# Where the public walkthrough combines or omits objectives, use verified
# transitions only. An update with a different sequence must not be shuffled.
ORDER = {
    20101: ("46ad3b543e795a92", (6, 0, 1, 2, 3, 4, 5)),
    389: ("68ec849c513b401b", (0, 4, 3, 1, 5, 2)),
    396: ("0ab351b9c5b97390", (0, 2, 1)),
    1021: ("32dcaae926c8c005", (0, 1, 6, 7, 8, 9, 2, 3, 5, 4, 11, 10)),
    1025: ("d595b56c5e2514f0", (6, 5, 8, 7, 0, 1, 2, 4, 3)),
    466: ("a2ff97c9046103c7", (0, 1, 2, 18, 19, 3, 4, 5, 6, 7, 8, 9, 17, 10, 11, 12, 13, 14, 15, 16)),
    484: ("3b3aae52cb1c6317", (0, 1, 2, 3, 8, 9, 4, 5, 6, 7)),
    10100: ("f5290ad342052004", (0, 1, 2, 9, 3, 4, 5, 6, 7, 10, 8)),
    12002: ("c503d3118cf23257", (0, 1, 2, 3, 4, 5, 8, 6, 7, 9)),
    465: ("a1fcf324c75975f7", (0, 1, 2, 3, 4, 5, 6, 7, 8, 14, 9, 13, 10, 16, 11, 12, 15)),
    7011: ("bb2bd9da67677c89", (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 30, 29, 31, 32)),
    7013: ("a2d5d01765ccd4b1", (1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24)),
    20009: ("cddc01f74d7bf09e", (6, 0, 1, 2, 5, 3, 4)),
    20010: ("cddc01f74d7bf09e", (6, 0, 1, 2, 5, 3, 4)),
    20015: ("cddc01f74d7bf09e", (6, 0, 1, 2, 5, 3, 4)),
    22021: ("c79f2f382babcfa1", (0, 1, 3, 11, 5, 7, 2, 4, 12, 6, 8, 9, 10)),
    71018: ("9ca8f21d396b8aab", (0, 14, 13, 12, 11, 10, 7, 8, 9, 2, 3, 4, 5, 6, 1, 15)),
    21021: ("bdfdf2c9e0784ece", (0, 1, 13, 2, 12, 7, 9, 8, 3, 4, 5, 10, 11, 6)),
    71059: ("7c955e70df1e626e", (6, 0, 1, 2, 3, 4, 5)),
    71555: ("63faea6bb6249f48", (0, 1, 2, 5, 3, 4)),
}


def correct(rows):
    # Some early quests contain parallel branches, in internal ID order.
    for row in rows:
        if not row["steps"] and row.get("wiki") in (9464, 9477):
            row["steps"] = ["与璃月港的凯瑟琳交谈"]
        elif not row["steps"] and row.get("wiki") == 8541:
            row["steps"] = ["将一袋货物送给风起地的艾迪丝博士"]
        for key in ("before", "after"):
            if normalize(row.get(key, "")) == normalize(row["name"]):
                row.pop(key, None)
        if row.get("story") in (21004, 21022):
            row["part"] = "其一" if row["story"] == 21022 else "其二"
        elif row.get("story") in (73294, 73295, 73296):
            row["part"] = "第" + "一二三"[row["story"]-73294] + "日"
        elif row.get("story") == 71012:
            first = ["解开无人岛的秘密", "观察日晷上的影子"]
            row["steps"] = first + [v for v in row["steps"] if v not in first]
        elif row["name"] == "山中之物" and row.get("area") == "龙脊雪山":
            row["steps"] = ["前往调查奇怪的冰", "继续向上调查", "到营地询问和奇怪的气流相关的线索",
                            "向玉霞回报", "解冻所有「碎片」", "寻找上山的路", "前往雪山山顶",
                            "再次解冻所有碎片", "调查下方的区域", "向玉霞回报"]
        elif row.get("story") == 71064:
            row["start"] = "层岩巨渊入口的纪念石旁，与阿望交谈"
        elif row["name"] == "夜叉之愿":
            row["steps"] = ["寻找开启石碑的线索", "将导光零件带回石碑"]
        elif row["name"].startswith("冒险等阶突破·") and not row["steps"]:
            row["steps"] = ["前往仲夏庭园", "完成突破秘境"]
        elif row["name"] == "远吕羽氏遗事·序" and not row["steps"]:
            row["steps"] = ["与梶对话"]
    return rows


def validate(extra):
    if not (isinstance(extra, dict) and isinstance(extra.get("seen"), dict)
            and isinstance(extra.get("rows"), list) and type(extra.get("time", 0)) is int
            and len(extra["rows"]) <= 12000):
        raise ValueError("增量目录格式异常")
    if not all(isinstance(k, str) and len(k) < 128 and v is True for k, v in extra["seen"].items()):
        raise ValueError("任务目录版本标记异常")
    for r in extra["rows"]:
        if not (isinstance(r, dict) and r.get("name") and r.get("kind")
                and isinstance(r.get("steps"), list) and len(r["steps"]) <= 200
                and all(isinstance(s, str) and 0 < len(s) <= 68 for s in r["steps"])):
            raise ValueError("任务条目格式异常")
        if "story" in r and "feed" not in r:
            raise ValueError("任务章节缺失")
        for k, v in r.items():
            if k == "video" and isinstance(v, str) and re.fullmatch("BV[a-zA-Z0-9]{10}", v):
                continue
            if k in {"feed", "story", "obc", "article", "wiki"}:
                if type(v) is int and 0 < v < 10**12:
                    continue
            elif k in {"kind", "name", "area", "chapter", "part", "before", "start", "npc", "after"}:
                if isinstance(v, str) and len(v) <= 80:
                    continue
            elif k == "steps":
                continue
            raise ValueError("任务来源格式异常")
    return extra


def validate_guides(rows, guides):
    if not isinstance(guides, dict) or not guides:
        raise ValueError("Missing local quest guides")
    matched = {}
    for row in with_guides(rows, guides):
        if "paths" in row:
            key = str(row["wiki"])
            matched[key] = matched.get(key, 0) + 1
    if set(matched) != set(guides) or any(n != 1 for n in matched.values()):
        raise ValueError("Unmatched or duplicate quest guide")
    for key, item in guides.items():
        paths = item.get("paths")
        if not isinstance(paths, list) or not paths:
            raise ValueError(f"Missing quest paths: {key}")
        labels = set()
        for p in paths:
            steps = p.get("steps")
            label = p.get("label", "")
            if (not isinstance(label, str) or (len(paths) > 1 and not label.strip()) or label in labels
                    or not isinstance(steps, list) or not steps or not all(
                        isinstance(pair, list) and len(pair) == 2 and
                        all(isinstance(s, str) and s.strip() for s in pair) for pair in steps)):
                raise ValueError(f"Invalid quest path: {key}")
            labels.add(label)


def with_guides(rows, guides):
    """Join bundled walkthroughs *after* refresh. Never turn prose into HUD objectives."""
    # A wiki page can underlie several variants. An ID alone is insufficient.
    for row in rows:
        guide = guides.get(str(row.get("wiki")))
        if (guide and not row["steps"] and row["kind"] == guide["kind"]
                and row["name"] == guide["name"]):
            yield {**row, **guide}
        else:
            yield row


def snapshot(root, extra=None):
    data = json.loads((root / "quests.json").read_bytes())
    if extra and extra.get("base") == data["date"] and extra.get("schema") == 1:
        additions = validate(extra)["rows"]
        # A changed chapter may reuse game IDs. Keep its existing guide
        # references but prefer the newly published, non-empty objective list.
        stories = {(r["feed"], r["story"]): r for r in data["rows"] if r.get("story")}
        pending = []
        for updated in additions:
            row = stories.get((updated.get("feed"), updated.get("story")))
            if row is None:
                pending.append(updated)
                continue
            # Feed order can be internal IDs. Keep the verified order when
            # the objectives are unchanged and don't lose the wiki category.
            if updated["steps"]:
                row["steps"] = walkthrough_order(updated["steps"], row["steps"])
                for k in ("name", "chapter", "part"):
                    if updated.get(k):
                        row[k] = updated[k]
        pages = {r["wiki"]: r for r in additions if r.get("wiki")}
        for row in data["rows"]:
            revised = pages.get(row.get("wiki"))
            if revised and normalize(revised["name"]) == normalize(row["name"]):
                for k in ("article", "video", "before", "start", "area"):
                    if revised.get(k) and (k not in ("before", "start", "area") or
                                            normalize(revised[k]) != normalize(row.get(k, ""))):
                        row[k] = revised[k]
                if revised["steps"]:
                    row["steps"] = (walkthrough_order(row["steps"], revised["steps"])
                                    if row.get("story") else revised["steps"])
        data["rows"] = correct(merge(data["rows"] + pending, existing=len(data["rows"])))
    return data


def refresh(root, old, read, limit=24):
    """Fetch public catalogs, never a search by the player's quest. Preserve old data on failure."""
    base = snapshot(root)
    if not old or old.get("base") != base["date"] or old.get("schema") != 1:
        old = {"schema": 1, "base": base["date"], "seen": {}, "rows": []}
    validate(old)
    seen = dict(old["seen"])
    rows = list(old["rows"])
    done = set(base["sources"]) | set(seen)
    work = []
    failures = []
    for src in ("obc", "feed", "wiki"):
        try:
            if src == "wiki":
                items = wiki_index(read)
            elif src == "obc":
                index = page_index(json.loads(read(DIRECTORY, 3 << 20)))
                items = [(i, v) for i, v in index.items()]
            else:
                index = json.loads(read(CHAPTERS, 3 << 20))["data"]["items"]
                items = [(v["id"], int(v["chapterCount"])) for v in index.values() if visible(v)]
                items.reverse()
            if not 50 <= len(items) <= 20000:
                raise ValueError("任务目录异常")
            for key, meta in items:
                token = source_key(src, key, meta)
                if token not in done:
                    work.append((src, key, meta, token))
        except (KeyError, ValueError, TypeError, OSError, IndexError, AttributeError):
            failures.append(src)
    if len(failures) == 3:
        raise ValueError("目录暂不可用，继续使用本地任务库")
    for src, key, meta, token in work[:limit]:
        try:
            time.sleep(0.25)
            if src == "wiki":
                new = wiki_update(key, meta, read)
            elif src == "obc":
                page = json.loads(read(PAGE + str(key), 12 << 20))["data"]["page"]
                if int(page["id"]) != key:
                    raise ValueError("任务页面不匹配")
                new = page_rows(page, meta)
            else:
                value = json.loads(read(CHAPTERS + "/" + str(key), 12 << 20))["data"]
                if value["info"]["id"] != key:
                    raise ValueError("任务章节不匹配")
                new = chapter_rows(value)
            if len(new) > 120 or any(len(r["steps"]) > 200 for r in new):
                raise ValueError("任务过长")
            if not new:
                raise ValueError("缺少有效任务")
            rows = [r for r in rows if r.get(src) != key] + new
            seen[token] = True
        except (KeyError, ValueError, TypeError, OSError, IndexError, AttributeError):
            failures.append(token)
    data = {**old, "seen": seen, "rows": rows, "time": int(time.time())}
    pending = max(0, len(work) - limit)
    return validate(data), pending, len(failures)


def source_key(source, key, meta):
    if source == "wiki":
        return "w%d:%s" % (key, meta)
    return ("m%d:%s" % (key, meta[0])) if source == "obc" else ("y%d:%s" % (key, meta))
