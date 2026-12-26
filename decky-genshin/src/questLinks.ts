import type { PlannedPoint } from "./planner";
import type { Entry } from "./quests";

// Deliberately opt in by region. Names of enemies, books and furniture in
// route notes can also be quest titles. Never send OCR text or a position.
// A key names a route gate, not a completed quest. Several keys can open
// the same chapter. The catalog resolves the requested headings at read time.
type Topic = [title:string, gates?:string];
export const headings:Record<string,Topic[]>={
  蒙德:[
    ["捕风的异乡人","story"],["探索剑冢封印","swords"],["时与风","island"],["海盗秘宝","kaeya"],
    ["巨龙与自由之歌","dragon wind"],["山有林猪粗嗅花","boar"],["寂静之塔下的风向","tower"],
    ["山中之物","start tree icePit cavern climb summit peak"],["雪山迷踪","fox"],["腐殖之牙","tooth"],
    ["覆雪之国","journal"],["啊，新鲜的肉！","boarKing"],["实验之末，枯荣","albedo"],
  ],
  璃月:[
    ["深锁之迹"],["盐花"],["采撷掇拾，沉玉浮琼"],["巧瞒七星解磐键"],["祀珑在昔，灵锦歆诚"],["沉玉祝珑"],["宝藏归离"],["古云有「螭」"],
    ["靖世九柱"],["渌华景画"],["循仙踪兮天遒"],["潜身敌营无人知"],["千年千岩"],["藏石者言"],
    ["攸望三叠"],["哐哐锵锵王山行"],["古华书剑谱"],["秘谷侠隐"],["云云椒椒"],
    ["彩蝶翩然过谷中"],["天遒宝迹"],["夜叉之愿"],["独木难支"],
    ["赤望所居，锦落云程"],["孤木孑立，无林可依"],["九霄之石悬残片"],
  ],
  地下矿区:[
    ["方入巨渊初探勘"],["黑翳渐浓隐凶险"],["回响渊底的安魂曲"],["九霄之石悬残片"],["层岩巨渊深游记"],["黯淡蘑菇的求救"],
  ],
  稻妻:[
    ["离岛逃离计划"],["千里之信"],["绀田事话"],["祭神奏上"],["神樱大祓"],["影向祓行"],["深林狸囃子"],
    ["月浴之渊"],["清籁逐雷记"],["踏鞴物语"],["远吕羽氏遗事"],["雾海纪行"],["特别的御神签"],
    ["映影书写札记"],["医樱"],["孤岛诊疗谭"],["执望三千里"],["险恶的教喻"],["海渊仙草灵验记"],
    ["孤独的海兽"],["清籁旧宝"],["寝子是只猫"],["手鞠游戏"],["农民的宝藏"],
    ["踏鞴物语·终幕"],["寝子是只猫·神社食谱"],
  ],
  渊下宫:[
    ["止水之潘"],["月浴之渊"],["龙蛇洞宫试炼记"],["白夜国晨昏记"],["寻得龙蛇踪"],["八衢彦之试炼"],
    ["厄瑞玻斯的秘密"],["八衢姬之试炼"],["许伯利翁哀歌"],["龙蛇藏归辑录"],["三色档案"],["食莲者"],
    ["伊达的挑战状"],["法厄同们全跳舞"],["庙前的供奉"],["蛇心的供奉"],
    ["安提戈努斯"],
  ],
  须弥:[
    ["林中奇遇","forest"],["兰那罗的世界","dream"],["静态风景·后篇","treasure mail2"],["静态风景","mail"],
    ["通往黯道的曲调","portal"],["揭示兽径的曲调","beast"],["新芽迸发的曲调","sprout"],
    ["星夜之章","sutra"],["月升之章","moon"],["正法炬书","sutraEnd"],["吉祥具书","vimana"],
    ["水天供书","varuna"],["失梦的苗圃","lost"],["直到「桓那」痊愈","cured"],["石锁机关秘话","locks"],
    ["新蓓萌生","nursery"],["黄金梦乡","gold"],["阿弗拉图之惑","giant"],["二重证据","power birth breath swallow summit"],
    ["隐匿的佣兵","merc"],["比勒琪丝的哀歌","dirge dunes oasis"],["鹰猎","hawk"],["已逝去的末日","chess"],
    ["仇敌仿佛众水翻腾","tanit"],["善恶的赫瓦雷纳","sorush"],["觉醒的正声","drum"],["微暗之火","flowers"],
    ["如是灵光悉示现","songs"],["蒂尔·亚什特的赞歌","tree"],["碑铭的研究","inscription"],
    ["埋葬丰饶的沙丘·中"],["因为她的罪恶滔天"],["如是灵光悉示现·灭"],
    ["愿为一炊之梦"],["室内派考古入门"],["热砂之梦"],["流沙如泪的神殿"],["兰纳迦的回忆"],["兰纳真的老友"],["画家漂流记"],
    ["迷失的孩子"],["罗因贾篇·阴卷"],["兽有失蹄"],["石头的记忆"],["忿怒的铁块"],["沙海迷踪"],["旧语新知"],["普尔比鲁尼之诫"],
  ],
  枫丹:[
    ["古老的颜色","colors"],["细雨将至","rain"],["秘诲揭示之书","pages mirror"],["真是让人垂涎欲滴！","henry"],
    ["水仙的安·第一幕","ann"],["安的故事","ann2"],["玛丽安的故事","ann3"],["水色潮痕","tide society"],
    ["未完成的喜剧","unpaid"],["海渊封缠的乖离光","light"],["枫丹科学院纪事","research lab"],
    ["通往奇点之路","road cores"],["伊黎耶的野精灵","erin"],["在伊黎耶深处","root"],
    ["藻海的寻踪","cross"],["大梦的醒转","robot"],["救世者的守灵","tower towerDown"],["溪舟的尾波","wake mirror"],
    ["佩特莉可的阴霾","song"],["水下夜想曲","castle play"],["一报还一报"],["梅洛彼得生活场景"],
    ["问题美露莘与答案机器人 第三幕"],["一条枫丹信息"],["旧世遗音"],["往事追迹"],["智勇双拳"],["曙红即兴诗"],
  ],
  旧日之海:[
    ["水下夜想曲","oldsea"],["雷穆利亚的最后一日","prison statue"],["法沙利亚狂想曲","waterway gold"],
    ["哀悼命运之疮","requiem"],
  ],
  纳塔:[
    ["迷林之子","arrival"],["将夜晚放还于夜晚","temple templeDone"],["宝物和收藏家","collector"],
    ["群山的影子","crystal"],["在晶岩下","collapse flood"],["令眠者得安宁","rest"],["燃素开采研究所","mine lab shutdown swim"],
    ["熟是生非","root pass"],["火中取梦的故事","river"],["溯往者不可追","current"],["溯寻者不可得","sky pieces"],
    ["勇敢者的仪式","trial"],["自过往的启示","vow"],["合成台疑案","alchemy"],["踏虹破浪！","rainbow"],
    ["龙的归巢","nest"],["浮羽之滨的迷局","mist seal"],["换羽时节","molt"],["流灰之国的迷旅人","ash heartway protect"],
    ["天蛇颤动","high ship"],["为我敞开心扉","flint down"],["扭曲的延伸","twist"],["寻回小突角龙","calves"],
    ["碎岩及其往事","rocks crown"],["古遗迹的调查者","crown"],["纳华钦之跃","leap"],["流彩的踪迹","traces"],
    ["闪耀！皮皮潘偶像大赛！","idol"],["提提奇遇","titi"],["美梦帕依提提","dream"],["终有独行之日"],
    ["寻找神秘岛的人"],["嵴锋龙躲猫猫"],["沉重的翅膀"],["名为夜的孤岛"],["石子、椰子、龙贩子"],
    ["翻越朝霭之墙"],["被灰烬掩埋的城市"],["从一案到另一案"],["遥望苍天之梦"],["极速竞先留影"],
    ["哦！伟大的脂肪！"],["烈度，有用吗？"],["最后的特诺奇兹托克人"],
  ],
  远古圣山:[
    ["纳华钦之跃","summit"],["荒弃的智海","sea seaDone"],["祭验封绝之所","altar altarDone"],
    ["追寻深藏之心","city"],["昔时演算阵列之处","array"],["昔时逆转力向之处","falls fallsDone"],
    ["昔时武备充盈之处","arms"],["昔时裁决的圣座","court"],["终途的道路","end"],["如烈日彻照阴霾","heart"],["冷薪与重燃之地"],
  ],
  挪德卡莱:[
    ["望月·第一幕","forerunner"],["在夜的阴影中","story1"],["月亮回家的夜晚","story6"],["转行总是令人焦虑","career"],
    ["莫雷谷的伙伴们","factory"],["是严谨派还是悟性派？","lab"],["告密的心","heart"],["浪底的低语","wave"],
    ["旧世界的蓝调","blue"],["赤色涤净","red"],["镜子、迷宫与国王","crab"],["蜃楼之获","mirror"],
    ["为一座绿色的岛屿","green"],["事犹未了","unreal"],["鞋匠的孩子总是光脚","shoe"],["飞向天空的约定","research"],
    ["物归原主","shelter"],["逆位之塔","tower"],["魔女的小屋","witch"],["寒鸦的系谱","raven"],
    ["战歌吟唱时","song"],["终至破晓","dawn"],["古老的阵眼·其一"],["古老的阵眼·其二"],["居于门户之石"],
    ["空寂的色彩"],["月之东，日之西"],["哀铃的余响"],["科研的动力"],["厨子的诉说"],["援助小队的诉说"],
    ["放逐者的荒歌"],["以罪行惩戒罪人"],["眺望世界之窗"],["英灵的残响"],["到灯塔去"],["月下的守望者"],
    ["无月之夜"],["巨龙与自由之歌"],["多鲁德的长诗"],["散于晨雾的月芒"],
  ],
  霜月:[
    ["望月·第一幕","first"],["望月·第二幕","rising"],["望月者计划","shipyard"],["序列之始","terminal"],
    ["月海之下","labsea"],["伴月的小画家·其一"],
  ],
  空之神殿:[
    ["风停了","start hub"],["圣殿的一日春秋","hub"],["赝作古典","classic leave"],["沙上楼阁稗记","sand reflection sandExit"],
    ["生命万岁","life"],["狮子奋迅","hell"],["最后的审判","trial"],["潜龙飞凤"],
  ],
  至冬:[
    ["沉寂之地的枪声","hunt"],["为寻一块冰镜的碎片","cold"],["爱憎的赫斯珀利德斯","icehouse canvas attic afterhouse"],
    ["在生命的寓所","halls"],["忧伤的门扉不允许","prayer"],["卑劣者的穷街陋巷","grave"],
    ["如迷宫囚禁她的奴仆","isle"],["为她所颂轻柔之歌"],["小小霜精大大烦恼","snowtown"],["死魂灵的夜曲","night"],["她的宫殿正坍塌向风雪","winter"],
    ["一边是宫殿一边是陵阙","tomb"],["向晶矿之城而去","city"],["尘中的眠者该醒来歌唱","mine"],
    ["跨越崩岩的通途","save"],["接续断绝的生路","save"],["为时尚早的埋葬","save"],["自阴影中脱身","shadow aftermine"],
    ["绿洲旁的美丽假日","holiday"],["酒瓶里的乌云","brew"],["不可使一切江河干涸","lamp"],
    ["为了更甜美的未来","sugar"],["沉入塔中的阴影","spires"],["沉入谷底的阴影","valley"],["往日亦是风雪之日","past"],
    ["手中雀胜天上鹤","bird"],["穿越星贯之谷","cross"],["遗鳞与灾厄之晶的空城","township"],
    ["曾抵挡黑流的城垣","wall"],["曾观望疆场的高塔","tower"],["憎恨与憎恨者的宝座","mirror afterglass"],
    ["曾为灵魂的木舟"],["长峡深处的晶石城"],["累卵的高处"],["遗留悲响的旧街"],["映向仇雠的镜影"],
    ["无仁义的争执"],["伟大的心锁于纤细之链"],["像一个雪球一样"],["时常于水波之下"],["沉船驶过，没有敲钟"],
    ["林场雪原"],["槲寄生"],
    ["在回环的宁静中"],["雪球躲避大舞台"],["送回雪橇犬"],["冰雕舞道"],["暴走的浮燃鸟"],["被偷衣服的温泉老板"],
  ],
};

const clean=(s:string)=>s.normalize("NFKC").toLowerCase().replace(/[^a-z0-9\u3400-\u9fff]/g,"");
const regions=new Map(Object.entries(headings).map(([area,cues])=>[area,cues.map(([title,keys])=>
  ({title,key:clean(title),gates:keys?.split(" ")}))]));

export function routeQuests(area:string,p:PlannedPoint,reminder?:string) {
  const candidates=regions.get(area);
  if (!p.script || !candidates) return [];
  const gate=p.chapter?.gate;
  const lines=[p.tip,p.script.tip,p.chapter?.note,p.chapter?.name,reminder,...p.north?.gate ?? [],
    ...(p.script.via ?? []).map(v=>v.tip)].filter((s):s is string=>!!s).map(clean);
  const named:string[]=[],mentioned:string[]=[];
  for (const {title,key,gates} of candidates) {
    if (gate && gates?.includes(gate)) named.push(title);
    // Both acts have a quest called 先驱. A reminder that the previous act
    // must be finished is not an invitation to follow it again here.
    else if (!title.startsWith("望月·") && lines.some(s=>s.includes(key))) mentioned.push(title);
  }
  // Only use the quoted objective in the point itself. The chapter-wide
  // reminder names 星空访客 even for unrelated stops in the second act.
  if (area==="霜月" && p.tip.includes("「星空访客」")) mentioned.push("星空访客");
  // A heading may include a shorter title ("静态风景·后篇"). Prefer the
  // specific one. Do not collapse separate, similarly named quest records.
  // Lead with a task quoted at this exact stop, before broad chapter context.
  const specific=mentioned.filter(title=>p.tip.includes("「"+title+"」"));
  const terms=[...new Set([...specific,...named,...mentioned])];
  return terms.filter(t=>!terms.some(other=>other!==t && other.includes(t))).slice(0,8);
}

export function matchesRoute(terms:string[],entry:Partial<Entry>) {
  if (!["世界","魔神","传说","隐藏","部族","伴月","冰宫密令"].includes(entry.kind ?? "")) return false;
  const labels=[entry.name,entry.chapter,entry.part,entry.part?.split("·")[0]].map(s=>clean(s ?? ""));
  return terms.some(t=>labels.includes(clean(t)));
}
