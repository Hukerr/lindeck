// Books contain only public map-local numbers. Conversion to a durable ID
// happens once, in the projection, including borrowed steps and thresholds.
export type NorthBook = {
  name:"挪德卡莱" | "霜月" | "至冬" | "空之神殿";
  zones:Record<number,string>;
  warps:Record<number,string>;
  entries:Record<number,[approach:number[],tip:string]>;
  doors:Record<number,[name:string,tip:string,transfer?:boolean]>;
  // Use a known landmark in the destination area for a change of scene.
  // A transfer never awards the landmark or implies it is the exact exit.
  transfers?:Record<number,[reference:number,cue:string,tip:string]>;
  gates:Record<string,[name:string,tip:string]>;
  needs:Record<number,[name:string,sources:number[]]>;
  checks:number[];
  joins:[from:number,to:number][];
  stages:[path:number[],name:string,ids:number[],gate:string,note:string][];
  pins:Record<number,[zone:number,label:number,tip:string]>;
};
export type NorthStop = {
  tag:number;
  gate?:[name:string,tip:string];
  need?:{name:string;ids:number[];count:number};
  join?:number;
  story:boolean;
};
