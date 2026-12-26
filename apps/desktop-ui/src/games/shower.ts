/** Stones fall towards the ground line; the launcher below breaks them. Large ones split. All rules, no drawing. */
export const W=64, H=72, GROUND=H-6
export interface Stone{x:number, y:number, r:number, vx:number, vy:number}
export interface Shower{x:number, dir:-1|0|1, shots:{x:number, y:number}[], stones:Stone[], lives:number, score:number, wave:number, left:number, wait:number, cool:number, fire:boolean, seed:number, over:boolean, paused:boolean, rest:number}
export const start=(seed=1):Shower=>({x:W/2, dir:0, shots:[], stones:[], lives:3, score:0, wave:1, left:6, wait:600, cool:0, fire:false, seed:seed>>>0||1, over:false, paused:true, rest:0})
const STEP=20
/** A small repeatable random number, so a game can be replayed in a test. */
function roll(s:Shower){s.seed=(Math.imul(s.seed, 1664525)+1013904223)>>>0;return s.seed/4294967296}
function tick(s:Shower){
  s.x=Math.min(W-3, Math.max(3, s.x+s.dir*0.8))
  s.cool=Math.max(0, s.cool-STEP)
  if(s.fire&&s.cool===0&&s.shots.length<4){s.shots.push({x:s.x, y:GROUND-3});s.cool=240}
  for(const b of s.shots)b.y-=1.5
  s.wait-=STEP
  if(s.wait<=0&&s.left>0){
    const r=2+Math.floor(roll(s)*3)
    s.stones.push({x:r+roll(s)*(W-2*r), y:-r, r, vx:(roll(s)-0.5)*0.24, vy:0.12+s.wave*0.02+roll(s)*0.06})
    s.left--
    s.wait=Math.max(420, 1500-s.wave*120)
  }
  const pieces:Stone[]=[]
  for(const m of s.stones){
    m.x+=m.vx;m.y+=m.vy
    if(m.x<m.r||m.x>W-m.r)m.vx=-m.vx
    const hit=s.shots.findIndex(b=>Math.abs(b.x-m.x)<=m.r+0.6&&Math.abs(b.y-m.y)<=m.r+0.8)
    if(hit>=0){
      s.shots.splice(hit, 1)
      s.score+=5-m.r
      if(m.r>=4)for(const side of [-1, 1])pieces.push({x:m.x+side*2, y:m.y, r:2, vx:side*0.22, vy:m.vy*1.1})
      m.r=0
    }else if(m.y+m.r>=GROUND){s.lives--;m.r=0}
  }
  s.stones=[...s.stones.filter(m=>m.r>0), ...pieces]
  s.shots=s.shots.filter(b=>b.y>-2)
  if(s.lives<=0){s.lives=0;s.over=true;s.paused=true}
  else if(s.left===0&&!s.stones.length){s.wave++;s.left=5+s.wave*2;s.wait=1200}
}
export function step(old:Shower, dt:number):Shower{
  if(old.paused||old.over)return old
  const s={...old, shots:old.shots.map(b=>({...b})), stones:old.stones.map(m=>({...m})), rest:old.rest+dt}
  while(s.rest>=STEP&&!s.over){s.rest-=STEP;tick(s)}
  return s
}
