// Counts are player-entered milestones. No device clock, game server
// timezone, inventory or visit flag can establish that a quest advanced.
type Visit = {key:string; name:string; ids:number[]; steps:string[]; reminderOnly?:boolean};
export const visits:Visit[]=[
  {key:"tatara",name:"踏鞴物语",reminderOnly:true,ids:[13256,13755,12890,12227],steps:[
    "九条阵屋找阿幸和虎之助。调查炉心，带雷种子启动三座崩炮破障。",
    "侦察是第一要务。回去找泽维尔，按提示放置三个侦测信标。",
    "净化装置。准备三枚晶化骨髓交给泽维尔。",
    "数据大收集。到炉心取回三个侦测信标。",
    "流程为上。按指引到炉心拍摄两处画片。",
    "功能性测试。准备三只鬼兜虫交给泽维尔。",
    "最后的准备。取木板修复通路。",
    "终幕。到炉心底部守护装置，交任务后再去花圃。",
  ]},
  {key:"tanuki",name:"影向山 · 妖狸箱",ids:[14449],steps:[
    "从山路下方绕到箱子背后，迅速开箱。如果变成妖狸，等一天再回来试。",
  ]},
  {key:"flowers",name:"踏鞴砂 · 花圃",ids:[14512,14545,14546],steps:[
    "先做完「踏鞴物语·终幕」。从阿敬的海螺屋取一袋花种，送到高处花圃领首箱。",
    "首箱后的下一个现实日，回花圃打倒两只骗骗花，交谈领第二箱。",
    "再隔一日带三朵甜甜花回花圃，交花领第三箱。",
  ]},
  {key:"chouji",name:"长次 · 执望三千里",ids:[14027,14028],steps:[
    "先在八酝岛蛇骨矿洞做完「执望三千里」。",
    "现实次日先回原处找长次，再去踏鞴砂拿精致箱。",
    "到稻妻城找到长次，领取珍贵箱。",
  ]},
  {key:"medicine",name:"孤岛诊疗谭 · 鸣草",ids:[14026,14468],steps:[
    "任务结束后，在保本家门口的竹篮放十二株鸣草。",
    "次日领第一箱，再放十二株鸣草。",
    "再隔日领第二箱，第三次放十二株鸣草。",
    "若无人取药，开元素视野找齐三本药师笔记，再去南方沙洲领箱。",
  ]},
  {key:"shrine",name:"异人龛 · 参拜",ids:[13904,14494],steps:[
    "在蛇神之首的异人龛参拜三次，和鹫津对话。",
    "次日领第一箱，再参拜三次，与鹫津对话。",
    "次日领第二箱，再参拜三次，与鹫津对话。",
    "领第三箱，再参拜三次，击败鹫津。跟「险恶的教喻」到绯木村两座火盆间挖掘。",
  ]},
  {key:"fortune",name:"望泷村 · 小卷占卜",ids:[17618,17740,17744,17756],steps:[
    "完成「海渊仙草灵验记」后找小卷占卜。去曚云神社引导四只雷灵。",
    "再找小卷。去望泷村南侧洞窟查盗宝团笔记，接着查林藏的藏宝线索。",
    "占卜后到珊瑚宫附近，沿瀑布下滑，在水下方的平台找雷灵。",
    "占卜后到东侧荒废的神龛清敌开箱。",
    "最后一次占卜后去水月池。先排水，到遗迹内跟雷灵领三箱。",
  ]},
  {key:"cats",name:"清籁岛 · 猫的赠礼",ids:[17797],steps:[
    "完成「寝子是只猫·神社食谱」，次日带活力喵饭到猫爪石喂猫。",
    "隔日再喂一次，留意猫在石头上的位置。",
    "第三次回猫爪石喂活力喵饭。",
    "第四次喂猫后检查珍贵箱。",
  ]},
  {key:"mist",name:"鹤观 · 雾海纪行",reminderOnly:true,ids:[18789,19247,18717],steps:[
    "要求特别多的作家。先做完「清籁逐雷记」，跟随阿釜，供奉栖木。",
    "倾听木簧笛的八音曲。取得并装备奇特的羽毛，再查雷鸟像。",
    "雾海与树之祭。按任务指引处理栖木。",
    "日轮与菅名山。完成后切回鹤观，开始核对幻影。",
  ]},
  {key:"una",name:"鹤观 · 宇奈",ids:[19410],steps:[
    "雾海纪行结束后，第一次和宇奈对话。可顺路做木户、木奈的委托。",
    "下一现实日，第二次回茂知祭场附近和宇奈对话。",
    "第三次回访宇奈，听完对话。",
    "第四次对话，核对是否拿到木户的香包。再谈一次试试。",
    "再与宇奈交谈，交香包领奖。没有交付选项就次日再来。",
  ]},
  {key:"abe",name:"知比山 · 阿部",ids:[23044],steps:[
    "地下遗迹摘五朵幽灯蕈，和阿部对话。等特产重新长出，通常约两天。",
    "回原处再次采摘并对话，交蘑菇、慕风蘑菇各三个。",
  ]},
];

export type VisitLog=Partial<Record<string,number>>;

export function savedVisits(value:unknown):VisitLog {
  const result:VisitLog={};
  if (!value || typeof value!=="object" || Array.isArray(value)) return result;
  for (const {key,steps} of visits) {
    const n=(value as VisitLog)[key];
    if (typeof n==="number" && Number.isInteger(n) && n>0 && n<=steps.length) result[key]=n;
  }
  return result;
}

export function visitAt(id:number) {
  return visits.find(v=>v.ids.includes(id));
}
