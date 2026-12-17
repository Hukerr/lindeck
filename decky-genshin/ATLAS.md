# 提瓦特跑图点位索引

数据取自[米游社提瓦特大地图](https://act.mihoyo.com/ys/app/interactive-map/index.html?lang=zh-cn#/map/2)，于 2026-12-18 核对。仅包含 `map_id=2` 的公开点位，地图版本为 `bd70cde160dbd523926208d9fa8961a1`。插件可以离线读取点位与名称。在线底图由插件按需加载。

| 国家或大区 | 露天宝箱 | 神瞳 | 解谜点 | 传送锚点 | 七天神像 |
|---|---:|---:|---:|---:|---:|
| 蒙德 | 485 | 66 | 327 | 45 | 6 |
| 璃月 | 717 | 131 | 895 | 75 | 8 |
| 稻妻 | 356 | 181 | 463 | 47 | 6 |
| 须弥 | 645 | 271 | 1,012 | 112 | 13 |
| 枫丹 | 426 | 225 | 478 | 92 | 8 |
| 纳塔 | 448 | 249 | 521 | 126 | 9 |
| 挪德卡莱 | 248 | 197 | 305 | 83 | 7 |
| 至冬 | 274 | 230 | 338 | 102 | 7 |
| 合计 | 3,599 | 1,550 | 4,339 | 682 | 64 |

## 范围与限制

- 共 9,488 个目标和 746 个传送参考点。计数单位为米游社点位 ID。露天宝箱沿用官方分类，个别点可能有战斗等条件。解谜点包括仙灵、机关、挑战、地灵龛等，坐标可能指向谜题起点。一处谜题的奖励和宝箱数量会因条件而异。
- 包含大地图标注的地下和水下点位。渊下宫、层岩巨渊·地下矿区、旧日之海等单独地图，以及活动、任务、副本中未在该图标注的宝箱或神瞳，均不在这份索引内。地图标记不能判断玩家是否已完成收集。
- 国家直接采用每个点的官方 `area_id`。同一国家内按地名搜索框的包含关系、距离和相对中心位置划分 65 个近似区域，供规划时分组。边缘可能与游戏内区域边界不同。传送点短名采用附近地标与相对其中心的方位，供玩家在图上辨认。插件可给同名锚点加序号。
- 保留官方点位 ID、平面坐标、图层标志与分类，不包含用户账号、标记进度、作者攻略、路线、图片或截图。地图及相关内容归相应权利人所有。

## 公开数据源

1. [地图元数据](https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v3/map/info?map_id=2&app_sn=ys_obc&lang=zh-cn)提供原点、画布范围和版本。
2. [国家和地图列表](https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v1/map/get_area_pageLabel?map_id=2&app_sn=ys_obc&lang=zh-cn)限定国家归属和地图范围。[地名与范围](https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v1/map/map_anchor/list?map_id=2&app_sn=ys_obc&lang=zh-cn)用于分片与锚点方位。
3. [标签树](https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v2/map/label/tree?map_id=2&app_sn=ys_obc&lang=zh-cn)给出分类、子类和点数。[点位列表](https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v3/map/point/list?map_id=2&app_sn=ys_obc&lang=zh-cn)提供 ID、坐标与标签。只取可显示点位，不请求点位详情。

### 分类规则

- 传送参考仅选标签 2 与 3。神瞳仅选「贵重收集物」下以「神瞳」结尾的子类。
- 「露天宝箱」下的普通、精致、珍贵、华丽、奇馈五类归入 `chest`。点 46328 的获取方式为「微解谜」，归入 `puzzle`，其内部标签 `-44` 保留了原始标签 44 的对应关系。
- 「解谜宝箱」组归入 `puzzle`，同时排除「地方传奇」的 26 个点。点 40885 的国家字段为 0，归属不明，也已排除。其他根分类中的材料、敌人、调查点等一律不导入。

## 数据结构与复核

`atlas.json` 使用紧凑数组，便于前端一次加载。

- `areas` 每项为 `[分片ID, 国家或大区, 分片名]`。
- `labels` 每项为 `[标签ID, 分类, 子类名]`。分类取 `chest`、`oculus`、`puzzle`、`waypoint` 或 `statue`。
- `points` 每项为 `[点位ID, x, y, 分片ID, 标签ID, iconSign, 传送点短名?]`。仅锚点与神像带短名。坐标沿用大地图的相对原点，向东、向南为正方向，保留最多两位小数。图层标志 0 为默认，1 为地下，2 为水下，3 为涉水洞穴。

在本目录用 Python 3.10 或更高版本执行下列命令。第一条离线校验索引和模拟样本，第二条联网比对公开数据，第三条才会联网更新本地索引。更新前会校验官方标签计数、唯一 ID、坐标与已知神瞳数量。上游内容变化后应同步复核上表和测试。

```sh
python3 -m unittest discover -s tests -p test_import_atlas.py
python3 import_atlas.py --check
python3 import_atlas.py
```
