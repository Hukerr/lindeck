// Hand-planned walks. Each point is a public map_id=2 point ID and map-space
// coordinates (east = +x, south = +y). The guide never tracks the player's position.
export type Point = { id: number; x: number; y: number; name: string; tip: string };
export type Route = { id: string; area: string; kind: "宝箱" | "风神瞳" | "岩神瞳"; start: Point; points: Point[] };

const pin = (id: number, x: number, y: number, name: string, tip = ""): Point => ({ id, x, y, name, tip });
const wind = pin(13, 516.5, 404, "风起地七天神像");
const harbor = pin(937, -1119.5, 2844, "璃月港北侧锚点");

export const routes: Route[] = [
  {
    id: "knights", area: "蒙德城 · 骑士团", kind: "宝箱", start: pin(55, 2.5, 70.5, "骑士团楼顶锚点"),
    points: [
      pin(2118, 5.5, 77, "骑士团屋顶", "传送后先别跳下，沿屋顶找华丽宝箱。"),
      pin(2082, 29, 84.5, "屋顶东侧", "沿楼顶向东，留意低一层的屋瓦。"),
      pin(2087, 10, 91, "骑士团西侧", "折回西边，沿骑士团外侧寻找。"),
      pin(2078, 23.4, 115.4, "风车顶层", "爬到风车最高一圈木平台。"),
      pin(2063, 87.4, 58.9, "红顶屋", "向东北滑翔，宝箱在红色屋顶。"),
    ],
  },
  {
    id: "ramparts", area: "蒙德城 · 城墙", kind: "宝箱", start: pin(57, 128, 47, "蒙德城东侧锚点"),
    points: [
      pin(2083, 130.9, 37.4, "北侧屋顶", "从锚点往北，先检查屋顶。"),
      pin(2065, 125.3, 3.9, "沿街高处", "继续向北，从相邻屋顶过去。"),
      pin(2046, 109.8, -20.1, "西北屋脊", "斜向西北，沿屋脊找箱子。"),
      pin(2081, 176.4, 3.4, "城东北角", "朝东侧城墙方向移动。"),
      pin(2086, 204, 33, "东侧城墙", "爬上城墙，不要走到城外。"),
      pin(2080, 193.9, 103.4, "城门上方", "沿城墙南行，检查城门上层。"),
      pin(2088, 170.5, 122.5, "铁匠铺", "从城门降到街道，找铁匠铺旁边。"),
      pin(2079, 128.5, 137, "南侧街角", "沿南侧街道往西找最后一箱。"),
    ],
  },
  {
    id: "wind-tree", area: "风起地 · 大树", kind: "风神瞳", start: wind,
    points: [
      pin(115, 511.2, 437.9, "大树枝头", "神像南侧，沿粗树干爬上树枝。"),
      pin(114, 478.6, 494.4, "风种子", "收集风种子，借生成的风场上升。"),
      pin(113, 603.2, 463.4, "石柱上空", "先爬上石柱，再向空中的神瞳滑翔。"),
      pin(858, 625, 595.5, "山坡风场", "蒙德神像升至二级后，乘风场升高。"),
      pin(68, 676.8, 692, "东南树林", "落到树林里，在树木之间寻找。"),
    ],
  },
  {
    id: "wind-cliff", area: "风起地 · 崖边", kind: "风神瞳", start: wind,
    points: [
      pin(87, 519.7, 349.5, "神像北面", "沿北侧草地走，目标接近地面。"),
      pin(66, 516, 256.5, "北侧断崖", "到崖边再起飞，留意半空中的神瞳。"),
      pin(86, 361.1, 400.9, "西南崖边", "先到高处，朝崖外的标记滑翔。"),
      pin(129, 362.5, 590, "悬崖下方", "贴近崖壁缓慢滑降，向下看。"),
      pin(99, 376.5, 640.5, "谷地风场", "找齐风种子，借风场升空。"),
    ],
  },
  {
    id: "watch", area: "望风角 · 高塔", kind: "风神瞳", start: pin(10, 889, -483.5, "望风角北侧锚点"),
    points: [
      pin(89, 840.5, -484, "塔顶平台", "爬到塔顶，神瞳在平台边的半空。"),
      pin(133, 1062, -629.5, "海边悬崖", "走到海边崖顶，向下滑翔寻找。"),
      pin(88, 892, -181, "南侧碎石", "先传送望风角南侧锚点，再南行击碎巨石。"),
    ],
  },
  {
    id: "inn", area: "望舒客栈", kind: "岩神瞳", start: pin(51, -1075, 1449.5, "望舒客栈锚点"),
    points: [
      pin(256, -1085.5, 1433.5, "客栈屋脊", "沿大树爬到客栈最高的屋顶。"),
      pin(257, -1122.5, 1433, "楼梯下方", "向西下行，到木楼梯底下找。"),
      pin(145, -1022.9, 1504.5, "东南水边", "回客栈锚点，从高处向东南滑翔。"),
      pin(146, -910.9, 1378.4, "风车机关", "用风元素启动小风车，乘风场升空。"),
    ],
  },
  {
    id: "marsh", area: "荻花洲", kind: "岩神瞳", start: pin(33, -1004, 1056, "荻花洲七天神像"),
    points: [
      pin(137, -943.8, 1046.8, "树桩上方", "找水边树桩，站上去再跳。"),
      pin(260, -1049.9, 957.9, "北侧高点", "用岩主荒星垫脚，跳起拾取。"),
      pin(262, -1192, 1030, "西侧高空", "可从高处滑翔，或用岩主造物垫高。"),
      pin(264, -1101, 1101, "营地帐篷", "从营地侧面靠近，目标在帐篷上。"),
      pin(259, -1171, 1254, "斜树枝头", "往客栈方向走，爬上倾斜的树干。"),
    ],
  },
  {
    id: "harbor-water", area: "璃月港 · 水岸", kind: "宝箱", start: harbor,
    points: [
      pin(676, -1163.5, 2793, "临水建筑", "水面上方，留意建筑底下的平台。"),
      pin(899, -1197, 2792, "桥底", "向西到桥下检查精致宝箱。"),
      pin(890, -1204.5, 2780.5, "水下桥墩", "靠近桥墩，调整视角看水面下。"),
      pin(2137, -1168, 2861.5, "假山旁", "从萍姥姥附近的假山向标记滑翔。"),
      pin(551, -1151.1, 2880.8, "红屋后方", "上到高平台，绕到红屋顶建筑背面。"),
    ],
  },
  {
    id: "harbor-bank", area: "璃月港 · 商街", kind: "宝箱", start: harbor,
    points: [
      pin(422, -1121.5, 2897, "大钟前", "南行上平台，到大钟前找精致宝箱。"),
      pin(4944, -1099, 2909.5, "北国银行内", "进银行后沿楼梯上楼，走到尽头。"),
      pin(4837, -1104.5, 2916, "银行外平台", "出银行，下楼梯检查旁边的平台。"),
      pin(420, -1109, 2952.5, "平台缝隙", "走到平台下方，注意墙边夹缝。"),
      pin(419, -1087.1, 2948.3, "往生堂屋檐", "向东绕到往生堂的屋檐下。"),
      pin(418, -1079.6, 2941.3, "往生堂二楼", "爬到二楼，检查建筑右侧。"),
    ],
  },
];

export type Progress = { index: number; collected: number[] };
export type Action = "next" | "previous" | "collect" | "undo" | "reset";
export function clean(route: Route, value?: Partial<Progress>): Progress {
  return {
    index: Number.isInteger(value?.index) ? Math.max(0, Math.min(route.points.length - 1, value!.index!)) : 0,
    collected: route.points.filter(p => Array.isArray(value?.collected) && value.collected.includes(p.id)).map(p => p.id),
  };
}

export function advance(route: Route, current: Progress, action: Action): Progress {
  if (action === "reset") return clean(route);
  const { index, collected } = clean(route, current);
  const points = route.points;
  if (action === "next" || action === "previous") {
    return clean(route, { index: index + (action === "next" ? 1 : -1), collected });
  }
  if (action === "undo") return { index, collected: collected.filter(id => id !== points[index].id) };
  if (!collected.includes(points[index].id)) collected.push(points[index].id);
  for (let step = 1; step < points.length; step++) {
    const next = (index + step) % points.length;
    if (!collected.includes(points[next].id)) return { index: next, collected };
  }
  return { index, collected };
}

export function segment(route: Route, index: number) {
  const start = route.points[index - 1] ?? route.start;
  const target = route.points[index];
  const dx = target.x - start.x, dy = target.y - start.y;
  const direction = ["东", "东南", "南", "西南", "西", "西北", "北", "东北"][
    (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) + 8) % 8
  ];
  const span = Math.max(40, Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) * 1.65));
  return { start, target, direction, span, x: start.x + dx / 2, y: start.y + dy / 2 };
}

export function isGenshin(name: string) {
  return /原神|genshin\s*impact|yuanshen/i.test(name);
}
