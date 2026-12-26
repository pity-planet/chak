/** A line that grows with every light it picks up and must not meet itself or the wall. */
export const N=17
export type Way='up'|'down'|'left'|'right'
export interface Trail{body:[number, number][], way:Way, next:Way[], light:[number, number], seed:number, over:boolean, paused:boolean, rest:number}
const GO:Record<Way, [number, number]>={up:[0, -1], down:[0, 1], left:[-1, 0], right:[1, 0]}
function place(body:[number, number][], seed:number):{light:[number, number], seed:number}{
  const free:[number, number][]=[]
  for(let y=0;y<N;y++)for(let x=0;x<N;x++)if(!body.some(([a, b])=>a===x&&b===y))free.push([x, y])
  const next=(Math.imul(seed, 1664525)+1013904223)>>>0
  return {light:free[Math.floor(next/4294967296*free.length)]??[-1, -1], seed:next}
}
export function start(seed=1):Trail{
  const body:[number, number][]=[[4, 8], [3, 8], [2, 8]]
  return {body, way:'right', next:[], over:false, paused:true, rest:0, ...place(body, seed>>>0||1)}
}
/** Turning back on itself is ignored; two quick turns are both kept. */
export function turn(t:Trail, way:Way):Trail{
  const last=t.next.at(-1)??t.way
  const [a, b]=GO[last], [c, d]=GO[way]
  if(t.over||t.next.length>=2||way===last||(a===-c&&b===-d))return t
  return {...t, next:[...t.next, way]}
}
export const pace=(t:Trail)=>Math.max(75, 240-(t.body.length-3)*6)
export function step(old:Trail, dt:number):Trail{
  if(old.paused||old.over)return old
  let t={...old, rest:old.rest+dt}
  while(t.rest>=pace(t)&&!t.over){
    t={...t, rest:t.rest-pace(t), way:t.next[0]??t.way, next:t.next.slice(1)}
    const [hx, hy]=t.body[0]!, [dx, dy]=GO[t.way], head:[number, number]=[hx+dx, hy+dy]
    const ate=head[0]===t.light[0]&&head[1]===t.light[1]
    const rest=ate?t.body:t.body.slice(0, -1)
    if(head[0]<0||head[1]<0||head[0]>=N||head[1]>=N||rest.some(([x, y])=>x===head[0]&&y===head[1]))t={...t, over:true, paused:true}
    else{t={...t, body:[head, ...rest]};if(ate)t={...t, ...place(t.body, t.seed)}}
  }
  return t
}
