import type { MapData, Plan, PlannedPoint, PlannedRoute } from "./planner";
import { fieldBuilder, type FieldSource, type FieldStage } from "./fieldWalk";
import { ADDED, COMPLETE, LIYUE, TOUR } from "./liyueTour";
import { approachAfterSkip } from "./courses";
import { stoneStages, surfaceStages } from "./chasmSurface";
import extras from "./liyueExtras.json";
import { addStashes } from "./liyueStashes";
import type { Via } from "./checkpoints";

export function withLiyueExtras(atlas: MapData): MapData {
  if (atlas.mapId !== extras.mapId || atlas.mapVersion !== extras.mapVersion)
    throw Error("璃月补充点位与地图版本不一致");
  const supplement = extras as unknown as Pick<MapData,"points"|"labels">;
  return {...atlas, labels:[...atlas.labels,...supplement.labels], points:[...atlas.points,...supplement.points]};
}

export const LOST = LIYUE + ":lost";
export const CHECK = LIYUE + ":check";
export const SHRINES = LIYUE + ":shrines";
export const CARP = LIYUE + ":carp";
export const SURFACE = LIYUE + ":surface";
export const STONES = LIYUE + ":stones";

const lost: FieldStage[] = [
  [50,"碧水原 · 东侧山脚",[
    [7513,"去东北侧愚人众营地清怪。蒙德攻略也经过这里，已确认会自动略过。"],
    [7499,"到幼岩龙蜥附近的坡地找普通箱，检查岩石两侧。"],
  ]],
  [33,"荻花洲 · 独木难支",[
    [18261,"先接「独木难支」。跟任务到标记处，清掉丘丘人、萨满和暴徒再看封印。"],
  ]],
  [34,"明蕴镇 · 路牌与红枫",[
    [7467,"从锚点向东走，到图标找仙灵。没找到时在仙灵座用元素视野看方向，归座后开箱。"],
    [7464,"向南到路牌边，贴近地面找「挖掘」，开精致箱。"],
    [6521,"「孤木孑立，无林可依」读完四处祖训后到红枫树，击败盗宝团再挖宝。"],
  ]],
  [47,"珉林 · 西界",[
    [29005,"带草元素往西南到边界山地。找齐并点亮四座草方碑，再取普通箱。"],
  ]],
  [108,"璃沙郊 · 岩种子",[
    [25065,"向西到石灯阵，逐次敲碎岩种子，把四团星光带回灯旁。石灯全亮再开箱。"],
  ]],
  [107,"遁玉陵 · 天遒宝迹",[
    [69703,"先在「天遒宝迹」里调查奇怪的纸条。向北到两名愚人众旁，在石路中间挖掘。"],
    [69704,"向东到废墟台阶下挖掘，清掉出现的水史莱姆。"],
    [48003,"沿路往南，贴着树根找草石交界处。挖出第三箱后回璃月港交任务。"],
  ]],
  [49,"铜雀庙 · 哨塔",[
    [2136,"先看哨塔前的盗宝团。「身后事」未完成时改查铜雀庙前、传送锚点旁。"],
  ]],
  [64832,"沉珑渊 · 洞内三仙灵",[
    [107810,"「采撷掇拾，沉玉浮琼」进入地下。先向东清怪开笼，再送回附近另外两只仙灵，最后到此开精致箱。"],
  ]],
];

const shrines: FieldStage[] = [
  [30,"石门 · 坡上",[[334,"从锚点向东沿坡找龛。璃月篇 P2 箱 9 的火方碑附近可见。"]]],
  [31,"轻策庄 · 瀑布",[[335,"往南下到瀑布旁。顺着璃月篇 P43 箱 513 的仙灵座找。"]]],
  [38,"碧水原 · 丹迪",[[341,"沿山脊向南，在丹迪的飞行挑战出发处旁查看。"]]],
  [119,"奥藏山东北 · 山脚",[[342,"从东侧沿山脚往西北，找通道口。沿地下通道走，别爬到山顶。"]]],
  [39,"奥藏山 · 山坡",[[340,"从锚点向东北沿山坡往上，留意坡顶平台。"]]],
  [46,"南天门 · 山谷",[[338,"向西南飞入山谷，在两坡之间的平地找龛。"]]],
  [34,"明蕴镇 · 水边",[[337,"往东北靠近瀑布，在水边查找。进矿洞前先看露天一侧。"]]],
  [108,"遁玉陵西北 · 岩坡",[[339,"往东到岩坡，璃月篇 P80 箱 994 的三只蜥蜴附近。"]]],
  [105,"曲径通幽之处 · 洞内",[[333,"先下到秘境下方的河道。沿水流进山洞，在洞内找龛，切勿从上方直降。"]]],
  [54,"孤云阁 · 南侧离岛",[[336,"先到孤云阁南侧海岸，选最近的小岛作跳板。可用凯亚铺冰或乘船渡海，别直接游完整段。"]]],
];

// These are real map IDs, but include mechanics, alternate descriptions and
// reward pins already represented by another ID. Never infer progress between them.
const checks: FieldStage[] = [
  [44,"夜叉之愿 · 碑与石灯",[
    [2742,"回石碑确认三个导光部件已交，南侧门已开。对照箱 672–680。",2021],
  ]],
  [119,"奥藏山 · 遗迹宝藏",[
    [2788,"触摸第一块石碑，开元素视野向西南追三波风史莱姆。到第二块圆盘核对箱 786。",2760],
  ]],
  [46,"南天门 · 石屋",[
    [2019,"从屋后打碎石堆进洞，点亮岩方碑。与箱 893 的珍贵箱核对。",3693],
  ]],
  [109,"天遒谷 · 三塔",[
    [2017,"北塔二层看五角星连线，核对火把机关与箱 982。",2669],
    [2020,"上三层，沿墙依次点遍四面火把，核对箱 983。",2675],
    [1870,"转到西塔三层木架，核对导光部件东侧平台的箱 987。",55759],
  ]],
  [107,"遁玉陵 · 降水与三仙灵",[
    [87850,"点亮四支火炬，再用岩元素激活方碑降水。这里没有独立宝箱。",4739],
    [891,"核对上层第一只仙灵是否归座。三只共用水池中央的奖励。",4739],
    [87849,"水位降下后检查方楼底层，放出第二只仙灵。",1964],
    [17745,"完成碉堡一层挑战再送第三只仙灵，回水池看风障。",2109],
  ]],
  [106,"灵矩关 · 五座岩碑",[
    [71344,"启动风车解除风障，点亮旁边岩碑。五碑共享箱 1043–1045。",4844],
    [71345,"到大树前清理阻挡，核对岩碑是否亮起。",4876],
    [71343,"用岩造物与角色同时压住两块踏板，激活岩碑。",71346],
    [71347,"核对水中岩碑与高处第五碑。全部点亮后看中央三箱。",71346],
  ]],
  [105,"曲径通幽之处 · 同一组石灯",[
    [17741,"秘境旁打碎巨石，带岩种子回到石灯处。",23277],
    [23128,"再查秘境另一侧小石堆里的岩种子。两块石头都指向箱 1067。",23277],
  ]],
  [64825,"翘英庄 · 鱼与仙像",[
    [65114,"木桥边和鹈鹕「大盗」对话取鱼。确认鱼已取得或已喂大橘。",65045],
  ]],
  [64845,"药蝶谷北 · 石桌与三仙灵",[
    [64775,"把西边仙像放在圆桌边任一石凳，检查箱 42。",65186],
    [65006,"打掉史莱姆再送第一只仙灵，三只共用箱 58。",64975],
    [65005,"到西南树旁接第二只仙灵并护送回座。",64975],
    [65004,"继续向东南接第三只。回中央三棵树检查仙灵座。",64975],
  ]],
  [64845,"灵枢庭 · 彩蝶",[
    [64942,"进洞后移动两只玉璜鼎解除屏障，跟彩蝶回高台，核对箱 67。",67160],
    [65121,"复位仙像，按壁画站到尖石柱上，核对第四只彩蝶和箱 71。",67278],
  ]],
  [64841,"古茶树坡北 · 机关核心",[
    [65106,"打碎瀑布边的木箱后回到茶桌，倒茶并完成互动，核对箱 94。",64969],
    [65107,"清掉遗迹机兵，开箱后调查光点取核心。已用在山洞守卫上也算。",64920],
  ]],
  [66769,"遗珑埠 · 海龟",[
    [65091,"读古碑、到岛北投喂，摸海龟头后检查东侧的箱 161。",64983],
  ]],
  [66768,"暝垣山 · 三仙灵与仙像",[
    [65015,"树下调查没有亮光的洞，跟随仙灵回座。",64968],
    [67710,"与气鼓鼓仙像共鸣，向西边树顶的仙灵发射水珠。",64968],
    [65014,"接着用水珠追上树顶仙灵，沿空中轨迹送回。",64968],
    [65013,"清掉矿堆旁的丘丘游侠，送回第三只，核对箱 173。",64968],
  ]],
  [64834,"暝垣山南 · 断墙与玄机",[
    [65119,"采甜甜花后击败骗骗花，核对玄机的解谜进度。",65161],
    [65200,"两段断墙放回阶梯两侧，留一个空位，检查修复后出现的精致箱。",65089],
  ]],
  [66768,"暝垣山东 · 搬运仙像",[
    [67915,"把仙像贴右壁往南带到绿砖，核对箱 193–195。",67655],
  ]],
  [64826,"来歆山 · 瀑布上方",[
    [67711,"净化氲气并击败丘丘王，确认出现两座仙像。这里没有独立宝箱。",65078],
  ]],
  [64847,"悬练山 · 三座仙像",[
    [65165,"把洞外第一座仙像压到洞口机关上，先打开屏障。",64989],
    [65166,"进洞取第二座仙像。把两座都带到西南底座。",64990],
    [65167,"清掉地面丘丘游侠，复位第三座，核对箱 239。",65164],
  ]],
  [64832,"沉珑渊 · 三只仙灵",[
    [65018,"任务进入地下后，击败怪物、开笼送回第一只仙灵。",107810],
    [65019,"核对笼旁第二只仙灵是否回座。",107810],
    [65020,"向东北找第三只，三只都回座后查「本篇补漏」最后一箱。",107810],
  ]],
  [64824,"赤璋城垣 · 品茗",[
    [65105,"西坡挖到古老的玉盏后，带回石桌放好。",65104],
    [64962,"倒茶并品茗后，检查东北方的箱 288。",65104],
  ]],
  [64828,"赤璋城垣西 · 宝剑与香炉",[
    [64960,"从西南河石旁触碰宝剑，打龙蜥后再摸插地的剑，回来倒茶，核对箱 298。",65098],
    [64961,"断墙按位置复原，调查香炉取得赤璋香木，再查箱 326。",67709],
  ]],
  [64830,"赤璋城垣东 · 仙像与三仙灵",[
    [67658,"把路边仙像放到对面遗迹上方，补齐碎块并清怪，核对箱 277。",67280],
    [65008,"接第一只仙灵。留意路上的限时挑战，三只共用箱 311。",64955],
    [65007,"沿塔底接第二只仙灵，跟到石座。",64955],
    [65009,"跟第三只仙灵入塔，途中普通箱 310 和归座后的箱 311 分开核对。",64784],
  ]],
  [64830,"赤璋城垣 · 铁笼与双向挑战",[
    [65017,"清掉盗宝团开笼，护送第一只仙灵。",81206],
    [65016,"到树旁接第二只，回去核对箱 330。",81206],
    [65180,"检查仙像挑战。与东北端共用箱 318，已在另一端完成就不必重跑。",65181],
  ]],
];

const carp: FieldStage[] = [
  [64825,"古茶树坡 · 船与山顶",[
    [64877,"往西沿水边找到小船，爬到桅杆顶。"],
    [64887,"向东南上山，射掉四只风史莱姆。先开普通箱，再乘风场拿高处的鲤。"],
    [64888,"向东北找瀑布顶的水珠，瞄准半空的鲤弹射。"],
  ]],
  [64843,"翘英庄 · 屋顶",[
    [64875,"走到茶壶形石雕，爬到壶顶。"],[64876,"继续向北，到屋顶检查屋脊。"],
  ]],
  [64842,"灵濛山东 · 双层亭",[
    [64874,"从锚点向东北滑翔，落在亭顶。"],
    [64869,"到西北双层亭，用西南水珠上顶。上檐收六颗微粒，再下檐收六颗，回亭顶激活金鲤。"],
    [64870,"往西南找水珠，瞄准高空的鲤弹射。"],
  ]],
  [64839,"灵濛山北 · 悬台",[
    [64867,"往北到瀑布底，经山腰连续借两座轻飘飘仙像起跳，落到有火方碑的浮台。"],
    [64871,"到树东北的崖边，用气鼓鼓仙像向树冠放水珠，弹射越过树顶。"],
  ]],
  [64841,"灵濛山东北 · 洞内核心",[
    [64868,"沿北面废墟到石门，打破门洞蛛网。记得先清南侧机兵，开箱后调查光点取核心。"],
    [64898,"回南面洞口，把遗迹机关的核心装入守卫，击败它才进洞。已开门就直接进去。"],
  ]],
  [66979,"王山厅 · 秘阁",[
    [64905,"完成「哐哐锵锵王山行」「古华书剑谱」，推进「秘谷侠隐」。通过秘阁挑战后借西北水珠升空。"],
  ]],
  [64838,"遗珑埠东 · 栈道",[
    [64866,"往西南检查栈道旁的树干。"],[64865,"往北找石门，沿侧墙凸起爬到门顶。"],
  ]],
  [66769,"遗珑埠北 · 高塔与大船",[
    [64862,"先做高塔东南路旁的 120 秒收 22 微粒挑战。开箱后激活塔顶金鲤，重返时从北侧水珠上梯。"],
    [64863,"从西侧崖上飞往大船，爬上桅杆顶。"],
    [64864,"往东北去海边古碑，检查碑顶。"],
  ]],
  [66768,"暝垣山北 · 云上平台",[
    [64897,"送回三仙灵并开箱 173。激活金鲤到浮台，边射风史莱姆边借风场、金鲤上最高一层。"],
    [64860,"往东南飞，到标记西侧的空中水珠处，对准苍灵鲤弹射。"],
    [64861,"沿南面山坡从高处飞到瞭望塔顶。"],
  ]],
  [64834,"暝垣山南 · 树与山顶",[
    [64859,"往西找树干旁的鲤。"],[64858,"往东南到山顶，借鲤正下方的轻飘飘仙像高跳。"],
  ]],
  [64840,"灵濛山南 · 三座仙像",[
    [64872,"看仙像台词，把三座慢悠悠仙像放回底座。开华丽箱后乘金鲤上浮台。"],
  ]],
  [64835,"宝玦口 · 巨环与洞窟",[
    [64873,"借锚点旁水珠到大玉玦上方，再弹一次，穿中间的孔。"],
    [64903,"回北侧山腰栈道，从栈道进洞，找水池上方。"],
  ]],
  [64831,"宝玦口 · 破璧",[
    [64904,"站在巨型玉玦断口旁的小孔中，面朝东南山腰的屏障，激活金鲤进洞。"],
  ]],
  [64845,"药蝶谷 · 破罐与残垣",[
    [64886,"从北锚点往东北找破药罐，从顶部缺口进入。"],
    [64885,"向西南去遗迹残垣底层，用风元素激活风车，乘风而上。"],
  ]],
  [64845,"灵枢庭 · 地下药壶",[
    [64889,"从药蝶谷下到灵枢庭，先查洞底岩石。"],
    [64890,"找到悬空药壶，从西侧水珠弹进壶口。"],
    [64891,"借南边水珠到北侧高洞口，打破蛛网进洞。"],
  ]],
  [64848,"悬练山东 · 湖上",[
    [64896,"与北边气鼓鼓仙像共鸣，朝鲤所在位置发射水珠，再弹射。"],
  ]],
  [64847,"悬练山 · 三处高空",[
    [64892,"用西侧水珠上顶，再激活山顶金鲤，途中拾取。"],
    [64893,"回锚点附近，借水珠跳上南面山顶的亭子。"],
    [64894,"从悬练山高处借轻飘飘仙像起跳，顺着连续水珠往西。"],
  ]],
  [64830,"赤璋城垣东 · 山洞与废墟",[
    [64906,"往东北上山，借山顶仙像起跳。"],
    [64895,"到山脚洞口，从高处向洞内滑翔。也可先做东岸仙像挑战，再借水珠进去。"],
    [64879,"到西边废墟底层，打碎墙角石堆。"],
    [64881,"东北崖边先做微粒挑战，激活仙像后把水珠放到高处。"],
  ]],
  [64830,"黄琮墟 · 地下",[
    [64882,"下到黄琮墟，找钟乳石尖。用洞内水珠弹过去，别停在地表。"],
  ]],
  [64829,"赤璋城垣南 · 空中",[
    [64883,"在标记东北侧岩石上用仙像向空中布置水珠，再弹射。"],
    [64884,"向西南到山顶，找鲤正下方的仙像，把水珠放在高空。"],
  ]],
  [64824,"赤璋城垣西 · 茶桌与钥匙",[
    [64857,"到神像西北侧的石桌上方，顺便核对古老的玉盏。"],
    [64878,"往南上山，检查煮锅上方。"],
    [64901,"移开东南水坑里的拱门残垣，调查光点拿生锈的钥匙，开遗迹房门。"],
    [64880,"向东到石门，沿门洞内侧攀爬。"],
    [64902,"先把两份香木供到南面香炉，进遗迹后往上看。可在「前置道具」查看来源。"],
  ]],
  [64827,"来歆山 · 赤望台",[
    [64899,"「祀珑在昔，灵锦歆诚」解雾登台后，从锚点向北下落到浮石上。"],
    [64900,"回高处，直接从赤望台往东南滑翔，留足高度。集齐后到锦落庭祀珑。"],
  ]],
];

// These stops are sequenced by the path from the video, including where
// it lands. A nearby icon can be in the vault underneath that path.
function collectLiyue(tour:PlannedRoute,combined:PlannedRoute,linked:PlannedRoute) {
  // Checks generally precede the reward. Move the two spirits at the tower
  // ahead of chest 310, and pick up the core only after looting chest 95.
  const before:Record<number,number[]>={
    4739:[891,87850],64784:[65008,65007,65009],64955:[],64920:[],65061:[64882],
    64799:[64876],68095:[64874],65054:[64884],64991:[64883],64978:[64893],
    67274:[64894],65027:[64881],64992:[64880],64981:[64902],
  };
  for (const check of linked.points) {
    const host=check.script!.relatedId!;
    if ([4739,64784,64955,64920,107810].includes(host)) continue;
    (before[host]??=[]).push(check.id);
  }
  // Keep active countdowns uninterrupted. If an oculus or carp is taken
  // mid-flight, confirm it alongside the reward on landing.
  const after:Record<number,number[]>={
    3670:[334],2162:[7513,7499],2214:[18261],2238:[337],2235:[7467,7464],4852:[6521],
    435:[336],6302:[335],252:[341],213:[342],3749:[340],1775:[338],11927:[339],
    4918:[25065],4870:[69703,69704,48003],497:[333],206:[2136],29063:[29005],
    65188:[64888],65067:[64873],65130:[64877],65072:[64886],65153:[64887],65021:[64889],
    65122:[64891],67278:[64890],64856:[64875],64920:[65107,64868,64898],65135:[64869],
    65218:[64870],64999:[64871],65162:[64872],65126:[64905],65080:[64904],
    64963:[64903],65030:[65018,65019,65020,107810],65024:[64867],65194:[64866],65000:[64865],
    64812:[64864],64923:[64863],65083:[64862],64925:[64897],64820:[64861],
    65204:[64860],65160:[64859],64822:[64858],65202:[64900],64935:[64899],
    65037:[64896],64783:[64892],65075:[64906],64939:[64885],67657:[64895],
    65104:[64857],64938:[64879],65187:[64878],65062:[64901],
    26513:[25221],24944:[25235],24962:[25222],24964:[25219],24992:[25218],
    26070:[25215],24985:[25242,25216,25217],
  };
  const tips:Record<number,string>={
    65018:"进入沉珑渊地下，再到东面清怪、开笼，送回第一只。",
    107810:"三只仙灵归座后，检查这里的精致箱。",
    891:"先在上层引第一只仙灵，留意它停下的方向。下一步再降水。",
    65008:"先到路旁接第一只仙灵。往塔里走前要接齐三只。",
    65020:"送完第三只，转身核对三只仙灵的共用奖励。",
    64873:"检查玉玦中孔。刚才挑战途中若已拿到就确认，漏了再借水珠从上方弹过中孔。",
    64868:"拿到核心就向北沿废墟到石门，打破门洞蛛网。",
    64898:"用刚拿的核心激活南面守卫，击败后进洞。用过核心直接查洞内。",
    64897:"刚才登顶时顺手拿鲤。漏了就从三仙灵座重新激活金鲤，借风场再上最高层。",
    64896:"核对刚才飞行途中收的鲤，漏了再用东边仙像朝湖面放水珠。",
    64882:"先别出洞。留在黄琮墟地下，找钟乳石尖，用洞内水珠弹过去取鲤。再回水路往东走。",
    64902:"进入香炉后的遗迹，开中间的箱子前先向南爬柱拿鲤。缺香木就看前置道具。",
    64876:"沿烟囱两侧爬到屋脊上取鲤，再向东下两层。",
    64874:"先在亭子顶层拿鲤，再去东北的溪边。",
    64893:"借金鲤到南边的亭顶，拿鲤后再下亭子。",
    64894:"从仙像向西跳，连用两次牵引接鲤。",
    64883:"把水珠放在空中苍灵鲤的上方，弹射后从高处穿过鲤。",
  };
  // Split the old approach at each real interaction. Keep a later
  // switch/escort available when the player skips a check on the way in.
  const split:Record<number,number>={
    64882:0,891:1,87850:2,71343:1,65006:1,65005:2,65015:1,67710:1,65014:2,
    67711:1,65165:1,65166:1,65008:0,65007:1,65017:1,
  };
  const independent=new Set([7513,18261,7467,29005,25065,69703,336,25221,25218]);
  const base=new Set(tour.points.map(t=>t.id));
  const pins=new Map([...combined.points,...linked.points].map(t=>[t.id,t]));
  const backbone=combined.points.filter(t=>base.has(t.id) || t.sectionId.startsWith(SURFACE+":"));
  const points:PlannedPoint[]=[];
  for (const p of backbone) {
    const via=p.script!.via ?? [];
    let start=0;
    function append(id:number,pre:boolean) {
      const pin=pins.get(id)!;
      const tip=tips[id] ?? pin.tip;
      const end=pre ? split[id] ?? via.length : start;
      const own=independent.has(id);
      const steps=own ? pin.script!.via : via.slice(start,end).map(v=>v.mode==="teleport" ? v :
        {...v,neededFor:[...new Set([...(v.neededFor ?? []),p.id,id])]});
      start=end;
      points.push({...pin,anchor:own ? pin.anchor : p.anchor,sectionId:p.sectionId,tip,
        chapter:{...p.chapter!,note:pin.script!.field==="check" ? "只核对机关，奖励另记。" :
          pin.sectionId.startsWith(STONES+":") ? "先接「藏石者言」，老石每三块交一次。" : pin.chapter?.note},
        script:{...pin.script!,tip,via:steps}});
    }
    for (const id of before[p.id] ?? []) append(id,true);
    const focus=p.script?.joined && p.chapter?.note?.includes("单独跑本段")
      ? {...p,chapter:{...p.chapter,note:undefined}} : p;
    points.push(start ? {...focus,script:{...p.script!,via:via.slice(start)}} : focus);
    for (const id of after[p.id] ?? []) append(id,false);
  }
  if (pins.size!==points.length || new Set(points.map(p=>p.id)).size!==pins.size) throw Error("璃月合并点位不符");
  return {...combined,id:LIYUE+":collect",area:"璃月地表 · 全收集",points};
}

// The river whirlpool is temporary and the summit gate changes scenes.
// Show these only at the player's request, never on an ordinary return.
function chenyuEntrances(source:FieldSource) {
  const doors=new Map<number,Via[]>();
  function add(from:number,to:number,tip:string,via:Via[],last:string) {
    const start=source.anchors.find(a=>a.id===from),end=source.anchors.find(a=>a.id===to);
    if (!start || !end) throw Error("沉玉谷入口缺少锚点 "+to);
    doors.set(to,[{name:start.name,x:start.x,y:start.y,mode:"teleport",tip},
      ...via,{x:end.x,y:end.y,mode:"walk",name:end.name,manual:true,tip:last}]);
  }
  add(64831,64832,"传到宝玦口地表。首次跟「采撷掇拾，沉玉浮琼」调查两座石龛，回玉玦下用仙力。",
    [{x:-3103.75,y:368.25,mode:"walk",manual:true,name:"沉珑渊 · 河面漩涡",tip:"往东南下到河面。漩涡只在任务阶段出现，已解锁就从地下地图直传，别在河里找洞。"},
     {x:-3045.25,y:414.25,mode:"portal",manual:true,requireCrossing:true,name:"沉珑渊府",portalCue:"跳入任务漩涡",tip:"跳进漩涡，画面切到沉珑渊府后再继续。"}],
    "沿任务路线进洞，先点亮地下锚点。下次从地下层直接传送。");
  add(64840,66979,"传到灵濛山西侧地表锚点，先跟「哐哐锵锵王山行」找黄三爷开门。",
    [{x:-2836.5,y:238.25,mode:"walk",manual:true,name:"王山厅正门",tip:"从西向东走到正门，沿石阶下到正堂。跟任务开藏书阁的门。"},
     {x:-2801.62,y:176,mode:"walk",manual:true,name:"古华书架",tip:"「古华书剑谱」用元素视野看书卷和书格颜色，用仙力把书放进同色格，查看机关让水位降低。"}],
    "跟「秘谷侠隐」沿退水后的台阶下行，到圆盘前先开密阁锚点。");
  add(64826,64849,"先完成「沉玉祝珑」，把游戏内时间调到一天后，跟「赤望所居，锦落云程」回赤望台。",
    [{x:-3494.25,y:872.5,mode:"walk",manual:true,name:"锦落庭 · 山顶入口",tip:"从东侧锚点往西南登上赤望台顶，找灵渊。跟任务借金鲤进入玉玦，别从山腰往下跳。"},
     {x:-3533.5,y:800.88,mode:"portal",manual:true,requireCrossing:true,name:"进入锦落庭",portalCue:"随金鲤穿过玉玦",tip:"等场景切换到锦落庭，再沿水路前进。"}],
    "到供奉苍灵鲤的地下区域，点亮赤望台地下锚点。");
  return doors;
}

export function addFieldWalks(plan: Plan, source: FieldSource): Plan {
  const build = fieldBuilder(source);
  const tour = plan.variants!.find(v => v.id === TOUR)!;
  const extra = build(LOST,"本篇补漏","补漏","含任务箱和跨区点。任务未到可跳过待核。",lost);
  const linked = build(CHECK,"机关核对","核对","核对机制或同处奖励，单独记录，不再给原片箱计数。",checks,true);
  const shrine = build(SHRINES,"地灵龛","地灵龛","每座需要一把璃月地灵龛之钥。没钥匙先跳过，开箱再确认。",shrines);
  const fish = build(CARP,"苍灵鲤","苍灵鲤","沉玉祝珑会开放部分区域。拿到后手动确认，交付过的也算。",carp);
  const chasm = build(SURFACE,"层岩地表","地表","先接「巧瞒七星解磐键」。备岩造物、弓和大剑，注意矿洞上下层。",surfaceStages);
  const stones = build(STONES,"老石","老石","完成「巧瞒七星解磐键」，找沐宁接「藏石者言」。",stoneStages);
  const surface = [extra,shrine,fish,stones,chasm];
  const seen = new Set(tour.points.map(p=>p.id));
  const unique = surface.flatMap(r=>r.points).filter(p=>{
    if (seen.has(p.id)) return false;
    seen.add(p.id);
    return true;
  });
  const combined = {...tour, id:COMPLETE, area:"璃月地表全收",points:[...tour.points,...unique]};
  // Keep directions needed by the extra rewards, not the surrounding old
  // chests. An extra-only walk has its own cursor, never synthetic visits.
  const previous = new Set(plan.all.points.map(p => p.id));
  const added = combined.points.flatMap((point, i) => {
    if (previous.has(point.id)) return [];
    let first = i;
    while (first > 0 && combined.points[first - 1].sectionId === point.sectionId &&
           previous.has(combined.points[first - 1].id)) first--;
    const stop = approachAfterSkip(combined, i, first, previous).points[i];
    if (stop === point || !stop.script) return [point];
    return [{...stop, script:{...stop.script, viaFrom:undefined}}];
  });
  const additions = {...combined, id:ADDED, area:"璃月仅跑新增", points:added, start:added[0].anchor};
  const {collection,stashes}=addStashes(collectLiyue(tour,combined,linked),source);
  return {...plan,collection,entrances:chenyuEntrances(source),variants:[...plan.variants!,combined,...surface,linked,additions,stashes]};
}
