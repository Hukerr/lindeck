import type { PlannedPoint } from "./planner";
import type { ReviewNote } from "./journey";

// Checklists describe what the player has seen. They never stand in for a
// collected marker, a quest completion read from the game, or a bag count.
export const gates:Record<string,string>={
  arrival:"先跟「迷林之子」救出龙伙伴。出秘境后向西去回声之子。",
  shrine:"每座地灵龛各用一把纳塔地灵龛钥匙。缺钥匙可只留这座待核。",
  manco:"路上遇到曼科先对话，之后在圣火竞技场附近再找他。",
  cliff:"先找崖壁上层的幻写灵。入口在屏障北边的缝隙。",
  wing:"先从龙贩子手里救龙。任务完成再回头检查图纸箱。",
  balls:"匿叶龙接球后瞄准轨道发射。三处解谜的箱子都要开。",
  temple:"集齐讯使的试炼钥石，解除魂附，接「将夜晚放还于夜晚」。",
  templeDone:"先完成「将夜晚放还于夜晚」，再回到地面找勇士挑战。",
  collector:"从遗迹西侧找奎皮亚，接「宝物和收藏家」。",
  echo:"先从回声之子东边进入峡谷，舞台和山顶分层。",
  dig:"从古旧发掘处的西口进洞，落到岩浆边。",
  crystal:"横裂东口接「群山的影子」。嵴锋龙钻进岩壁，跟熔土裂隙。",
  flood:"「在晶岩下」塌陷后再下去，排水后在楼梯上捡钥匙。",
  red:"先在漫水的古迹拿赤色金属钥匙，再从南侧开铁门。",
  rest:"完成「在晶岩下」，接「令眠者得安宁」进众岩之里。",
  arena:"先进入圣火竞技场下层市集，休憩处从西侧通道进。",
  mine:"研究所北口开箱拿钥匙，救匿叶龙，把蓝球送回底座。",
  lab:"开研究所铁门后在实验区找两枚传接球仿制品。",
  shutdown:"装好两枚仿制品再关机关。清敌后检查华丽箱内的碎玉。",
  swim:"在实验区西侧救出鳍游龙，顺游隙灵道离开。",
  pass:"找「边缘绿油油的纸」，是火榴树根系的通行证。",
  root:"带上通行证，跟「熟是生非」进洞，先到温热洞窟。",
  spirits:"洞口埋柱用嵴锋龙敲出，注入燃素再下洞。",
  wall:"灵壁洞窟七只幻写灵归位后，和聚在一起的四只互动。",
  river:"在神像南边接「火中取梦的故事」，沿地下河走上层。",
  current:"跟「溯往者不可追」开下层水道，查西岸射流漩涡。",
  sky:"「溯寻者不可得」随鳍游龙借漩涡上浮土静界。留意悬空平台下方。",
  trial:"先做迷林之子、群山的影子和火中取梦的故事，再找曼科。按游戏时间过两天。",
  vow:"推进「自过往的启示」，走金色阶梯前往始灾的边界。",
  cavern:"水边三只幻写灵归位再击碎地板，从上方下洞。",
  alchemy:"先到圣火竞技场调查合成台，再跟任务找人。",
  iron:"进铁门前查笼子和垂绳，两把某处的钥匙都在门外。",
  boss:"铁门里有地方传奇巴拉奇科。只找藏物箱时也要先开门。",
  rainbow:"在南岸找朗戈接「踏虹破浪」，先把鸟赶回岸上。",
  pool:"找到木笼、风场和守卫处的三只幻写灵，退水后再下去。",
  island:"先做窃火者密岛三处挑战，每次记得触碰铭印，再去中央。",
  pieces:"三枚来自箱子，另一枚由「溯寻者不可得」结算。四枚都齐再找茜卡。",
  paint:"先把六块绘有涂鸦的裂石交到石壁，才能进幻写画之地。",
  jade:"三枚碎玉合成夜之玉。提交后再交互，进试炼找猫灵。",
  weave:"先推进烟谜主部族纪闻第一幕，再回编织处。",
  poolWest:"从东边跟灵进洞。用暝视龙的灵觉移动风场，退水后下去。",
  nest:"在高处木栈道接「龙的归巢」，回来再找曼尤雅。",
  mist:"从岸边向西渡海，进入迷雾接「浮羽之滨的迷局」。",
  seal:"先解开岛上第二道封印，锚点才会出现。",
  rescue:"先打开东面笼子，跟着获救的小龙找后两把钥匙。",
  photo:"先去花羽会东边帐篷找马尼菲科，按顺序完成四次拍照。",
  biscuit:"留影前先备好美味的龙龙饼干。图纸在灵壁洞窟外。",
  molt:"击退龙贩子后先问洞里的人，魂附再问棚里的龙。从冒热气的崖边下去，敲门一、三、二。",
  mural:"西北洞口进第一室，用元素视野和灵觉找机关，带颜色时绕开水面。",
  thread:"先跟幻写灵退水，再找三块织物。交互时会进入试炼。",
  lift:"升降台在出魂试炼终点。传到织物内，别从地表跳。",
  ash:"跟「流灰之国的迷旅人」点亮神像，推进到火鹦之塔。",
  brazier:"屏障左边看冒气的缝隙。保持外面两个火盆亮着。",
  heartway:"跟流灰任务打开统律之心密道。第一次不要走峡谷后门。",
  protect:"先做保护统律之心，完成后才能从峡谷反向进入。",
  high:"先随剧情到达高空层，再从祭坛向西南下降。",
  ship:"天蛇船要跟「天蛇颤动」登上去。下方是统律之心。",
  flint:"从建筑内部往下，跟着松果接「为我敞开心扉」。",
  down:"古老的燧石钥匙先后降水两次，从东面机关进入。",
  ring:"先激活刻录环，再逐个开三处开关。记得看装置是否复位。",
  sentinel:"东边建筑内、巨石下各一部哨机，西边另有两部。",
  twist:"夸恩因五处都见过再回峡谷。被占用就先完成流灰。",
  flame:"准备火元素和绒翼龙。西南塔先交互传送印，上下层各一枚铭印。",
  sword:"五处烬火炽燃所点亮后，在半山拔剑传送。天蛇船到不了云层箱。",
  calves:"六处带回八只幼突角龙，再找乌鲁班巴。谢礼和挑战分开收。",
  experiment:"在实验地洞口引爆炸药桶，跟着龙仆进浅层。",
  deep:"开龙首上的精致箱，稍等后在头顶交互下行。",
  vent:"在深层换绒翼龙，借气态燃素起飞。出口不能反向进入。",
  rocks:"完成「碎岩及其往事」可开启上山灵道。先对齐四枚铭印。",
  statue:"北岛激活秘源龙像，站在头顶去南岛，开锚点再回访。",
  night:"完成十二处图腾挑战。回访可从任一图腾进试炼再中断，选觐见夜魂之柱。",
  crown:"从「碎岩及其往事」或「古遗迹的调查者」解锁的灵道上天火之冠。",
  leap:"跟「纳华钦之跃」到环形遗迹，点亮锚点、归位四枚铭印。",
  relic:"先去远古圣山拾取旧龙仆。回到纳塔西侧遗迹，向空台提交。",
  startSummer:"先从度假村南边的锚点进场，接绘夏其一，学习控制阿夏。",
  traces:"咖啡店旁让阿夏给墙上色，等对话结束接「流彩的踪迹」。",
  palette:"累计七色再回七彩悠悠像。紫、绿、橙要另外寻找。",
  idol:"从锚点北面开始偶像大赛，任务中的箱子要在路上单独找。",
  invite:"先拿地下挑战场邀请函，在北口交给奇怪看守。",
  pear:"推进绘夏其二的刺梨岩剧情。先救警长，再从北区去西区。",
  pearDone:"完成刺梨岩剧情，再从主洞近路进西区回收。",
  titi:"完成彩彩崖、刺梨岩、浪浪湾三项挑战，回度假屋休息后等提提岛开放。",
  dream:"完成美梦任务后，再回到地面找挖掘点。",
  festival:"先回集市推进绘夏其三，再找夏夜舞台。",
  cloth:"完成绘夏其四，从瀑布进西洞找陌生人。先查大厅，再碰高背座位。",
  summit:"先完成「纳华钦之跃」。切到远古圣山地图，跟龙仆点亮地图。",
  sea:"接智海支线，沿象拟聚星的光束清黑泥、找回能量。",
  seaDone:"完成智海支线，回液态燃素水面找移动方块。",
  altar:"祭验所用突角龙看裂纹，从下往上对齐石台。",
  altarDone:"从祭验所东北小窗连降两层，开龙首箱后乘龙像到峰顶。",
  city:"重燃、智海、祭验三处完成后回中央，通过天轴进入龙居地。",
  array:"接通光束炮，击破悬核取得第一份单位燃素。",
  falls:"「昔时逆转力向之处」先救龙仆。跟龙伙伴爬完四层瀑布，拿到单位燃素前别传送。",
  fallsDone:"先跟龙伙伴走到瀑布尽头，再回访智海上层。",
  arms:"在武备场收好单位燃素。返回中央前核对三份是否都齐。",
  court:"跟「昔时裁决的圣座」从正门进庭。中央升降梯只向上。",
  end:"带齐三份单位燃素和许可，从龙居地下潜。隧道中的神瞳要在途中取。",
  heart:"跟「如烈日彻照阴霾」追击悬核。错过隧道神瞳从龙居地重飞。",
};

export const groups=[
  {title:"从回声之子出发",keys:["arrival","shrine","manco","cliff","wing","balls","temple","templeDone","collector","echo","dig"]},
  {title:"硫晶支脉与研究所",keys:["crystal","flood","red","rest","arena","mine","lab","shutdown","swim"]},
  {title:"树根、地下河与浮岛",keys:["pass","root","spirits","wall","river","current","sky","trial","vow","cavern"]},
  {title:"碎玉、裂石与残片",keys:["alchemy","iron","boss","rainbow","pool","island","pieces","paint","jade"]},
  {title:"烟谜主与花羽会",keys:["weave","poolWest","nest","mist","seal","rescue","photo","biscuit","molt","mural","thread","lift"]},
  {title:"流灰之国与烬火",keys:["ash","brazier","heartway","protect","high","ship","flint","down","ring","sentinel","twist","flame","sword"]},
  {title:"沃陆之邦与天火之冠",keys:["calves","experiment","deep","vent","rocks","statue","night","crown","leap","relic"]},
  {title:"悠悠度假村",keys:["startSummer","traces","palette","idol","invite","pear","pearDone","titi","dream","festival","cloth"]},
  {title:"圣山上层",mountain:true,keys:["summit","sea","seaDone","altar","altarDone"]},
  {title:"龙居地与圣山之心",mountain:true,keys:["city","array","falls","fallsDone","arms","court","end","heart"]},
];

export const vaults=[
  [73222,"回声之子","明黄"],[73220,"悬木人","翠青"],[73221,"流泉之众","湛蓝"],
  [78776,"烟谜主","幽紫"],[78775,"花羽会","灼赤"],[82862,"沃陆之邦","青绛"],
] as const;
export const mining=[
  "向矿工交铁块或白铁块。","交萃凝晶、水晶块或紫晶块。","交万相石。","清掉出现的怪物，再开华丽箱。",
];
export const terrainKeys=["collapse","heat"] as const;
export const visits=[
  ...vaults.map(([id,tribe,color])=>({ids:[Number(id)],name:tribe+"秘藏",tip:color+"曜石环",reminderOnly:false})),
  {ids:[72845],name:"四日矿单",tip:"按现实日期分四次来。手记只记交矿进度，拿到箱子再确认。"},
  {ids:[82664],name:"第一场比试",tip:"拿到第一场的箱子就可以确认。记下时间，第二场还要等现实三小时。",reminderOnly:true},
  {ids:[82665],name:"三小时后再赛",tip:"第一场结束满现实三小时后才有第二场，调整游戏时钟无效。"},
  {ids:[82694],name:"等豚兽上岸",tip:"先消掉游泳圈。若误伤豚兽，等现实次日再来。"},
  {ids:[86127],name:"玩偶上色",tip:"先救出摊主，把游戏时间调至次日再来。"},
];
export const natlanVisit=(id:number)=>visits.find(v=>v.ids.includes(id));
export const raceDelay=3*60*60*1000;
export function raceHint(start:number,now:number) {
  if (!start) return "还没记下首场时间，已在游戏中完成的可直接核对。";
  if (now<start) return "设备时钟早于记录，请按游戏里的实际进度核对。";
  const minutes=Math.ceil((start+raceDelay-now)/60000);
  return minutes>0 ? "按手记估算，还要等 "+minutes+" 分钟。" : "已过三小时，可以回场看第二场。";
}
function savedKeys(raw:unknown,allow:(s:string)=>boolean) {
  return Array.isArray(raw) ? [...new Set<string>(raw.filter(k=>typeof k==="string" && allow(k)))] : [];
}
export const savedNatlan=(raw:unknown)=>savedKeys(raw,k=>Object.prototype.hasOwnProperty.call(gates,k));
export const savedTerrain=(raw:unknown)=>savedKeys(raw,k=>terrainKeys.some(key=>key===k));
export const ringCounts=(raw:unknown)=>vaults.map((_,i)=>Array.isArray(raw) && [1,2,3].includes(raw[i]) ? raw[i] as number : 0);

// A movement skill or a supply is useful before a warp, but is not a
// permanent unlock. Keep these cues out of the quest checklist.
const preparations:Record<string,string>={
  rock:"先找嵴锋龙。钻进岩壁后可向上爬，遇到黄色共鸣圈再攻击。",
  leaf:"先找匿叶龙。对准卷叶符印飞过去，对准牵引钩可拉动机关。",
  water:"水面长距离移动可先找鳍游龙，遇到射流漩涡再跳起。",
  owl:"先找暝视龙，长按进入灵觉。观察缺口再移动灵谜体。",
  flight:"可换绒翼龙去高台。先找燃素补给，再飞往下一座岛。",
  dash:"突角龙开战技后再冲刺加速，过水前先在岸上起跑。",
  asha:"先找阿夏。长按瞄准涂色，留意场边的颜色提示。",
  warrior:"一场挑战分三档。已开的箱逐只确认，没拿到的可留待核对。",
  wind:"备好风元素角色，风车机关转起来后乘风场上升。",
  flower:"带一朵烬芯花和水元素角色。这段从地表走。",
};
// A chapter can span several transformations. These instructions also
// apply when a player jumps to the middle or reopens just one reward.
const localAction:Record<number,string>={
  72487:"去挑战北侧找匿叶龙魂烛，换好龙再开45秒计时。",
  72309:"从池边换匿叶龙，先瞄准瞳旁的卷叶符印。",
  72192:"先拿两只甲虫。嵴锋龙找共鸣，拉方石时再换匿叶龙。",
  72341:"到石柱旁换嵴锋龙，贴柱壁往上爬。",
  72293:"用嵴锋龙潜地。共鸣圈在地下，箱子在地面。",
  72345:"西北瀑布尽头换匿叶龙，先打水泡才会出现符印。",
  72348:"走山脊，或从西边用匿叶龙随挑战上峰顶。别进地下。",
  72373:"低柱先清敌，换匿叶龙借符印登高柱。",
  72367:"先到桥东岸换匿叶龙，再往桥上空钩。",
  72368:"先到柱下开图纸箱。匿叶龙要借箱子放出的符印上柱。",
  72396:"下层岩浆边换鳍游龙，避免直接落入岩浆。",
  82588:"从瞳下方换匿叶龙，找头顶的卷叶符印。",
  82594:"可在崖顶助跑起跳，或随西侧勇士挑战取瞳。单拿瞳不必先找齐幼龙。",
  82605:"北岸先用突角龙追灵，撞开岩石后再换鳍游龙上灵道。",
  82609:"西岸换匿叶龙，开40秒挑战可顺路取瞳。",
  85989:"去下方舞台依附阿夏，长按跳跃后连续用战技。",
  86125:"先换突角龙，二段加速后连续追撞幻写灵。",
  86176:"换匿叶龙接颜料弹再扔向两块壁画，计时125秒。",
  86183:"找突角龙，进入二段冲刺再撞爪牙。",
  86163:"给鱼上色要换阿夏，计时80秒。",
  86017:"在树下找阿夏，沿树干上去。",
  86011:"去北面小岛换鳍游龙，射流漩涡在水面上。",
  86170:"这场用匿叶龙接颜料弹，投向自家板也能加进度。",
  86171:"匿叶龙扔颜料弹，第二只查珍贵箱。",
  86172:"匿叶龙扔颜料弹，第三只查华丽箱。",
};
export function natlanGate(p:PlannedPoint) {
  if (p.name==="纳塔地灵龛") return "shrine";
  const key=p.chapter?.gate;
  if (key==="shrine" || (key==="calves" && p.id===82594) || (p.name==="勇士的挑战" && key==="manco")) return;
  return key;
}
type Supplies={obsidian:number[];natlanOre:number;natlanRace:number};
// Return cards summarize only recorded facts. A timed wait, a random
// fragment and an unresolved visit must not be treated as a quest flag.
export function natlanRevisit(id:number,notes:Supplies & {ledger:{confirmed:number[];visited:number[]}},ids?:readonly number[]) {
  const ring=vaults.findIndex(v=>v[0]===id);
  if (ring>=0) {
    const color=vaults[ring][2], n=notes.obsidian[ring];
    return n===3 ? color+"已记齐，合成后可去" : color+"断片 · 手记还差 "+(3-n)+" 枚";
  }
  if (id===72845) {
    const n=notes.natlanOre;
    return n===4 ? "四天已记完，回去核对箱子" : "现实第 "+(n+1)+" 天 · "+mining[n];
  }
  if (id===82694) return "若误伤豚兽，等现实次日";
  if (id===86127) return notes.ledger.confirmed.includes(86111) ? "把游戏时间调到次日" : "先救摊主，再调到游戏次日";
  if (id===82664 && notes.natlanRace) return "已记首场时间，核对首场奖励";
  if (!ids?.length) return;
  const {confirmed,visited}=notes.ledger;
  const done=ids.filter(i=>confirmed.includes(i)).length;
  const pending=ids.filter(i=>visited.includes(i)).length;
  return done===ids.length ? "前置点已核齐，回现场核对" :
    "前置点 "+done+"/"+ids.length+(pending ? " · 待核 "+pending : "");
}
export function natlanDeparture(p:PlannedPoint,done:string[],before:string[],notes?:Supplies) {
  const key=natlanGate(p);
  const ring=vaults.findIndex(v=>v[0]===p.id);
  if (ring>=0) {
    const color=vaults[ring][2], n=notes?.obsidian[ring] ?? 0;
    return n===3 ? color+"曜石环已记齐，若仍是三枚断片，先在背包合成再开屏障。" :
      color+"曜石环 · 手记 "+n+"/3 枚。同色断片随机掉落，可先暂缓。";
  }
  if (p.id===79459) return "精致箱在屏障外，没合成幽紫曜石环也能去。";
  if (p.id===72845 && notes) {
    const n=notes.natlanOre;
    return n===4 ? "四日矿单已记完。确认开过箱再记收集。" : "现实第 "+(n+1)+" 天，"+mining[n];
  }
  if (p.id===82665 && notes) return raceHint(notes.natlanRace,Date.now());
  if (key==="collapse") return before.includes(key) ? "按塌陷前在横裂找。已塌时切到漫水的古迹。" : "按塌陷后进入下层。地面完整时在侧栏切换。";
  if (key==="heat") return before.includes(key) ? "按液态燃素上涨前找西北旧址。" : "按液态燃素上涨后去东南。位置不符可切换。";
  if (key==="flood" && before.includes("collapse")) return "还在塌陷前，先推进「在晶岩下」或暂缓本段。";
  if (localAction[p.id]) return localAction[p.id];
  if (p.name==="勇士的挑战") {
    const task=key && !done.includes(key) && gates[key];
    return task || (key==="sign" || key==="mafan" ? p.chapter?.note : preparations.warrior);
  }
  if (!key || done.includes(key)) return;
  return gates[key] ?? preparations[key] ?? p.chapter?.note;
}
export function natlanReview(p?:PlannedPoint):ReviewNote|undefined {
  if (!p || !/^guide:(纳塔|远古圣山):field:/.test(p.sectionId)) return;
  const key=natlanGate(p);
  if (vaults.some(([id])=>id===p.id)) return "key";
  if (natlanVisit(p.id) && p.id!==82664) return "day";
  if (key==="heat" || key==="collapse" || key==="flood") return "terrain";
  if (p.name==="部族秘藏之所" || p.name==="纳塔地灵龛" || /^(jade|pieces|red|paint|relic|temple|invite|end)$/.test(key ?? "")) return "key";
  if (["限时挑战","图腾挑战","勇士的挑战","出魂试炼之所"].includes(p.name)) return "challenge";
  if (p.layer===4) return "height";
  if (key && gates[key]) return "quest";
  return p.layer ? "path" : "skip";
}
