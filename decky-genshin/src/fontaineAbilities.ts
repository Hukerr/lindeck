import type { Plan, PlannedPoint } from "./planner";
import type { Via } from "./checkpoints";
import type { ReturnPath } from "./returnPath";
import type { sidePath } from "./returnPath";

const instructions:Record<number,[string,string]>={
  341:["猎刀鳐","长按技能瞄准。将海草亮点排成一线，再松开一次切断。"],
  363:["重甲蟹","蓄力举盾，接住攻击后松开反击。破石可贴近后冲击。"],
  364:["膨膨兽","长按持续发出音波，转动视角扫过目标。可隔栅栏打机关。"],
  370:["异色水母","长按瞄准安放炸弹，再按引爆。红恶棍要同时清掉。"],
  556:["球球章鱼","对准装置长按引导，转到目标方向再松开。推球先站球后。"],
};
// Curated by the action at the pin, not a word match. Only same-map,
// same-floor reference locations are offered. A missing second number
// means borrow at the puzzle itself (e.g. an onshore apparatus).
const bySkill:[number,[number,number?][]][]=[
  [341, [
    [50238,51880],[50354],[51067],[51028,51739],[50304],[50302,51775],[51075],
    [50263,51785],[51037,51771],[50281,51797],[53663,51787],[50297,51787],[50292,51790],[53221,51789],
    [50299,51787],[54039,54387],[55028],[53987,54387],[51005,51789],[53200],[50086],
    [51085,51796],[52649,51790],[53991,54348],[54075,54348],[53960,54347],[53997,54362],[54444,54372],
    [53983,54366],[56225],[55982],[55908],[55970],[56325,57227],
  ]],
  [363, [
    [50185],[50134],[53015],[50132,51725],[52663,51724],[50262,51735],[53320],
    [52210,51757],[50126,51758],[52209,51757],[50209,51757],[51001,51757],[50098],[51069],
    [52250],[53217,51767],[51025,51740],[51024,51740],[51027,51767],[51031,51822],[50225,51743],
    [51065,51763],[50261,51765],[50276,51782],[50275,51826],[50264,51786],[51007,51769],[51060,51798],
    [50285],[55029],[69705,54346],[54198],[54180,54357],[55976],[56345],
    [56324,99041],[340068639],[340068656],
  ]],
  [364, [
    [51018,51728],[50216,51727],[51020,51731],[51002,51756],[51055,51752],[50313,51749],[50314,51750],
    [50227,51759],[51034,51792],[50286,51793],[51062,51794],[51063,51795],[50283,51794],[53917,54368],
    [54419,54368],
  ]],
  [370, [
    [54192,54349],[54171,54349],[54055],[54177,54360],[54176],[54174,54350],[54173,54350],
    [53957,54351],[54451,54359],[53966],[54052],[70922,54354],[54012,54354],[54073,54422],
    [54013,54354],[54072,54355],[54179,54384],[54181],[54116,54355],[55187,54355],[53891,54364],
    [55047,54371],[54166,54370],[70921,54367],[53985],[54428,54420],[54086,54413],[54087,54416],
    [54137],[55951,57598],[55851,61288],[55994,57241],[55989,57246],[340068887],[340068659],
    [54025,54383],
  ]],
  [556, [
    [56273],[57087],[56275],[56267],[55802],[56259],[56270],
    [55968],[55952,57595],[55805,57595],[55806],[56276],[56260],[55795],
    [62068],[56271],[55954],[56274],[55810],[55841],[56279],
    [62479],[56327],[55965],[56318],[55986],[55966],[56332],
    [55843,61317],[56277,57242],[56272,67974],[59813,57260],[55989,57245],[63554,57245],[56331,57234],
    [56324,99040],[55991],[56357,98939],[340068809],
  ]],
];
export type Skill={name:string;tip:string;source?:number;device:boolean};
const skills=new Map<number,Skill[]>();
for (const [kind,pairs] of bySkill) {
  const [name,tip]=instructions[kind];
  for (const [id,source] of pairs) {
    const entries=skills.get(id) ?? [];
    const device=kind===556 && source===57595;
    entries.push({name,tip,source,device});
    skills.set(id,entries);
  }
}
export function abilityAt(id:number):readonly Skill[] { return skills.get(id) ?? []; }

// Borrow an ability on the current floor. Do not point straight across
// another map, or to an ocean creature from a land-based receiver.
export function abilityPath(plan:Plan,p:PlannedPoint,original:ReturnPath,id:number,trip:typeof sidePath):ReturnPath|undefined {
  const source=plan.references?.get(id), skill=abilityAt(p.id).find(s=>s.source===id);
  if (!source || !skill || plan.mapId!==original.view.mapId) return;
  const {x,y}=source;
  const device=skill.device;
  const steps:Via[]=[{name:p.script!.no+"附近",x:p.x,y:p.y,manual:true,mode:"walk",
    tip:device ? "先到目标附近的草坡，再按图找装置。" : "先到本段所在水层。已在现场就确认这一步，按图找异色生物。"},
    {x,y,name:device ? "生态研究装置" : skill.name,manual:true,mode:"walk",
      tip:device ? "与地面上的生态研究装置交互，借球球章鱼的能力。" : "找带蓝色标志的"+skill.name+"，用水下普攻瞄准借力。"},
    {x:p.x,y:p.y,name:p.script!.no,manual:true,mode:"walk",tip:p.tip}];
  return trip(original,"ability","借力 · "+skill.name,steps,skill.tip);
}
