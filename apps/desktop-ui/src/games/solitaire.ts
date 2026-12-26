// 0..6 tableau, 7 stock, 8 waste, 9..12 foundations by suit
export type Deal={p:number[][], hidden:number[], seed:number}
export const suit=(c:number)=>Math.floor(c/13)
export const rank=(c:number)=>c%13
export function deal(seed=Date.now()):Deal{
  let x=seed>>>0
  const deck=Array.from({length:52}, (_, i)=>i)
  for(let i=51;i;i--){
    x=(Math.imul(x, 1664525)+1013904223)>>>0
    const j=Math.floor(x/4294967296*(i+1))
    ;[deck[i], deck[j]]=[deck[j]!, deck[i]!]
  }
  const hidden=[0, 1, 2, 3, 4, 5, 6]
  return {seed, hidden, p:[...hidden.map(i=>deck.splice(0, i+1)), deck, [], [], [], [], []]}
}
function copy(s:Deal){return {...s, p:s.p.map(a=>a.slice()), hidden:s.hidden.slice()}}
export function draw(s:Deal){
  const n=copy(s), stock=n.p[7]!, w=n.p[8]!
  if(stock.length)w.push(stock.pop()!)
  else {n.p[7]=w.reverse();n.p[8]=[]}
  return n
}
export function can(s:Deal, a:number, i:number, z:number){
  const src=s.p[a], dst=s.p[z]
  if(!src||!dst||a===z||a===7||z===7||z===8||i<(s.hidden[a]??0)||src[i]===undefined)return false
  const c=src[i]!, top=dst.at(-1)
  if((a>=8||z>=9)&&i!==src.length-1)return false
  if(z>=9)return suit(c)===z-9&&rank(c)===dst.length
  return top===undefined?rank(c)===12:suit(c)%2!==suit(top)%2&&rank(c)+1===rank(top)
}
export function move(s:Deal, a:number, i:number, z:number){
  if(!can(s, a, i, z))return s
  const n=copy(s)
  n.p[z]!.push(...n.p[a]!.splice(i))
  if(a<7&&n.hidden[a]===n.p[a]!.length&&n.hidden[a])n.hidden[a]!--
  return n
}
export function auto(s:Deal):Deal{
  for(const a of [0, 1, 2, 3, 4, 5, 6, 8]){
    const src=s.p[a]!, c=src.at(-1)
    if(c===undefined)continue
    const n=move(s, a, src.length-1, 9+suit(c))
    if(n!==s)return auto(n)
  }
  return s
}
export const won=(s:Deal)=>s.p.slice(9).every(a=>a.length===13)
export const undo=(stack:Deal[])=>stack.length>1?stack.slice(0, -1):stack
