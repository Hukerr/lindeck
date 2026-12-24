// The fields are shuffled between worlds. The twelve walks are indexed
// by shape, never by the twelve map IDs. Each run counts steps after 起.
const paths=[
  "R1D1R1U1R2U3L2U1L4", // 16
  "D1L2U1R1U1R2D1R1U2L1U1L1D1L1", // 17
  "R2U2L2U2L1D2L2D1R4", // 18
  "L1D1R2U2L1U1R1U1L2D1L1D1L1U3", // 19 A
  "R2U1L1U1R1U1L4D2L1D1R2U1R1", // 19 B
  "L1D1L2U1R1U2L1U1R2D1R3U2L2D1R1", // 22
  "R3U2L1D1L1U1L2D2L1U5R1D1R1U1", // 23
  "U1L1U1L1D1L1D1R2D1R2D1R1U1R1U1L2U2R1U2L2D1R1", // 28
  "D1L1U2R2D1R3U2L3U1L3U1R3U2R1D1R1D1R2D1L2", // 34
  "L1U1R1U1L3D1R1D1L1D1R1D1R3U1R2U5L2D4R1U3", // 35
  "R1U1L4D1L1U3R1D1R4U1L3U1R2U3L1D2L1U2L1D3", // 37
  "R2U1L2U1R3U1L4D1L3U1R1U1L1U1R2D1R3U1L2U1R3U1L3U1", // 41
];

export type Cell={x:number;y:number};
const delta:Record<string,Cell>={U:{x:0,y:-1},D:{x:0,y:1},L:{x:-1,y:0},R:{x:1,y:0}};
function expand(path:string) {
  const cells=[{x:0,y:0}];
  let x=0,y=0;
  for (let i=0;i<path.length;i+=2) {
    const step=delta[path[i]];
    for (let j=0;j<Number(path[i+1]);j++) {
      x+=step.x;
      y+=step.y;
      cells.push({x,y});
    }
  }
  return cells;
}

export const nurseries=paths.map(expand);
export function fieldGrid(cells:Cell[],turns:number) {
  const raw=cells.map(({x,y})=>{
    for (let i=0;i<turns;i++) [x,y]=[-y,x];
    return {x,y};
  });
  const xs=raw.map(c=>c.x),ys=raw.map(c=>c.y);
  const left=Math.min(...xs),top=Math.min(...ys);
  return {width:Math.max(...xs)-left+1,height:Math.max(...ys)-top+1,
    cells:raw.map(({x,y})=>({x:x-left,y:y-top}))};
}

// Use published map pins rather than the player's coordinates. Preserve
// north and the scale of both axes, even for the three central chests.
export function roomGrid(pins:(Cell & {id:number})[]) {
  const xs=pins.map(p=>p.x),ys=pins.map(p=>p.y);
  const left=Math.min(...xs),top=Math.min(...ys);
  const w=Math.max(...xs)-left,h=Math.max(...ys)-top;
  const scale=224/Math.max(1,w,h);
  return pins.map(({id,x,y})=>({id,x:125+(x-left-w/2)*scale,y:125+(y-top-h/2)*scale}));
}
