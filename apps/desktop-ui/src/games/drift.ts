export const start=()=>({x:50, y:0, pot:25, wind:0, score:0, round:0, paused:true, ms:0, rest:0})
type Garden=ReturnType<typeof start>
export function step(s:Garden, input:'pause'|'reset'|number|null, dt:number){
  if(input==='reset')return start()
  if(input==='pause')return {...s, paused:!s.paused}
  if(s.paused||s.round>=12)return s
  const n={...s, wind:input??s.wind, rest:s.rest+dt}
  while(n.rest>=20&&n.round<12){
    n.rest-=20
    n.ms+=20
    n.x=Math.min(98, Math.max(2, n.x+n.wind*0.55))
    n.y+=0.4
    if(n.y>=90){
      if(Math.abs(n.x-n.pot)<=10)n.score++
      n.round++
      n.pot=15+(n.round*43)%71
      n.x=50;n.y=0;n.wind=0
    }
  }
  return n
}
