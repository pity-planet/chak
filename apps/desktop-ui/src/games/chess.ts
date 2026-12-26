// a8 = 0. Uppercase pieces belong to White.
export type Move={from:number, to:number, promotion:string}
export type State={b:string[], white:boolean, rights:string, ep:number, half:number, full:number, history:string[]}
export const square=(i:number)=>'abcdefgh'[i%8]!+(8-(i>>3))
export function read(fen='rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1'):State{
  const [board='', side, rights='', ep='-', half=0, full=1]=fen.split(' ')
  const b=board.replaceAll('/', '').replace(/\d/g, n=>'.'.repeat(+n)).split('')
  if(b.length!==64||!b.includes('K')||!b.includes('k'))throw Error('FEN')
  return {b, white:side==='w', rights:rights.replace('-', ''), ep:ep==='-'?-1:(8-Number(ep[1]))*8+'abcdefgh'.indexOf(ep[0]!), half:+half, full:+full, history:[]}
}
export function write(s:State){
  return [s.b.join('').match(/.{8}/g)!.join('/').replace(/\.+/g, x=>String(x.length)), s.white?'w':'b', s.rights||'-', s.ep<0?'-':square(s.ep), s.half, s.full].join(' ')
}
const straight=[1, -1, 8, -8], diagonal=[7, -7, 9, -9], knight=[6, -6, 10, -10, 15, -15, 17, -17], rays=[...straight, ...diagonal]
const valid=(a:number, b:number)=>b>=0&&b<64&&Math.abs(a%8-b%8)<=2
const own=(p:string, w:boolean)=>p!=='.'&&(p===p.toUpperCase())===w
function attacked(b:string[], i:number, w:boolean){
  for(const d of knight)if(valid(i, i+d)&&b[i+d]===(w?'n':'N'))return true
  for(const d of rays){
    for(let j=i+d;valid(j-d, j);j+=d){
      const p=b[j]!
      if(p==='.')continue
      if(own(p, !w)){
        const t=p.toLowerCase()
        if(t==='q'||t===(straight.includes(d)?'r':'b')||(j===i+d&&(t==='k'||(t==='p'&&diagonal.includes(d)&&(d<0)===w))))return true
      }
      break
    }
  }
  return false
}
export const check=(s:State)=>attacked(s.b, s.b.indexOf(s.white?'K':'k'), s.white)
function boardAfter(s:State, {from:a, to:z, promotion}:Move){
  const b=s.b.slice(), p=b[a]!
  b[a]='.'
  b[z]=promotion?(s.white?promotion.toUpperCase():promotion):p
  if(p.toLowerCase()==='p'&&z===s.ep)b[z+(s.white?8:-8)]='.'
  if(p.toLowerCase()==='k'&&Math.abs(a-z)===2){
    const r=z>a?a+3:a-4
    b[(a+z)/2]=b[r]!
    b[r]='.'
  }
  return b
}
export function legal(s:State){
  const {b, white:w}=s, out:Move[]=[], king=b.indexOf(w?'K':'k')
  for(let a=0;a<64;a++){
    const p=b[a]!
    if(!own(p, w))continue
    const t=p.toLowerCase()
    function add(z:number){
      for(const promotion of t==='p'&&(z<8||z>=56)?['q', 'r', 'b', 'n']:['']){
        const m={from:a, to:z, promotion}
        if(!attacked(boardAfter(s, m), t==='k'?z:king, w))out.push(m)
      }
    }
    if(t==='p'){
      const d=w?-8:8
      if(b[a+d]==='.'){
        add(a+d)
        if((a>>3)===(w?6:1)&&b[a+2*d]==='.')add(a+2*d)
      }
      for(const z of [a+d-1, a+d+1])if(valid(a, z)&&(own(b[z]!, !w)||(z===s.ep&&b[z-d]===(w?'p':'P'))))add(z)
      continue
    }
    if(t==='k'&&a===(w?60:4)&&!check(s)){
      for(const d of [1, -1]){
        const r=a+(d>0?3:-4)
        if(s.rights.includes(d>0?(w?'K':'k'):(w?'Q':'q'))&&b[r]===(w?'R':'r')&&b[a+d]==='.'&&b[a+2*d]==='.'&&(d>0||b[a-3]==='.')&&!attacked(b, a+d, w))add(a+2*d)
      }
    }
    for(const d of t==='n'?knight:t==='b'?diagonal:t==='r'?straight:rays){
      for(let z=a+d;valid(z-d, z)&&!own(b[z]!, w);z+=d){
        add(z)
        if(b[z]!=='.'||t==='k'||t==='n')break
      }
    }
  }
  return out
}
function key(s:State){
  const ep=s.ep>=0&&legal(s).some(m=>m.to===s.ep&&s.b[m.from]!.toLowerCase()==='p')?s.ep:-1
  return s.b.join('')+s.white+s.rights+ep
}
// Takes a move from legal(s).
export function play(s:State, m:Move):State{
  const {from:a, to:z}=m, p=s.b[a]!, pawn=p.toLowerCase()==='p'
  const reset=pawn||s.b[z]!=='.'
  let rights=s.rights
  for(const [i, r] of ['Q', 'K', 'q', 'k'].entries()){
    const corner=[56, 63, 0, 7][i]!
    if(a===corner||z===corner||p===(i<2?'K':'k'))rights=rights.replace(r, '')
  }
  return {b:boardAfter(s, m), white:!s.white, rights, ep:pawn&&Math.abs(a-z)===16?(a+z)/2:-1, half:reset?0:s.half+1, full:s.full+Number(!s.white), history:reset?[]:[...s.history, key(s)]}
}
export function result(s:State, moves=legal(s)){
  if(!moves.length)return check(s)?'체크메이트':'스테일메이트'
  if(s.half>=100)return '50수 무승부'
  const k=key(s)
  if(s.history.filter(x=>x===k).length>=2)return '3회 반복 무승부'
  const pieces=s.b.join('').toLowerCase().replace(/[.k]/g, '')
  if(!/[prq]/.test(pieces)&&(pieces.length<=1||(!pieces.includes('n')&&new Set(s.b.flatMap((p, i)=>p.toLowerCase()==='b'?[(i+(i>>3))%2]:[])).size<=1)))return '기물 부족 무승부'
  return ''
}
export function opponent(s:State, depth=2){
  const end=performance.now()+235, values=[1, 3, 3, 5, 9]
  let best:Move|undefined
  function search(x:State, n:number, alpha:number, beta:number):number{
    if(performance.now()>end)throw end
    const moves=legal(x), done=result(x, moves)
    if(done)return done==='체크메이트'?-1000-n:0
    if(!n)return x.b.reduce((v, p)=>v+(values['pnbrq'.indexOf(p.toLowerCase())]??0)*(own(p, x.white)?1:-1), 0)
    for(const m of moves){
      const score=-search(play(x, m), n-1, -beta, -alpha)
      if(score>alpha){alpha=score;if(n===depth)best=m}
      if(alpha>=beta)break
    }
    return alpha
  }
  try{search(s, depth, -Infinity, Infinity)}catch(e){if(e!==end)throw e}
  return best??legal(s)[0]
}
