import {frames} from './shared'
import {it, expect, vi} from 'vitest'
import {read, write, legal, play, result, opponent, type State} from './chess'
import {deal, move, undo, auto, won, draw} from './solitaire'
import {start, step} from './drift'

function perft(s:State, d:number):number{
  const m=legal(s)
  return d===1?m.length:m.reduce((n, x)=>n+perft(play(s, x), d-1), 0)
}
it('counts start and Kiwipete', ()=>{
  const k=read('r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1')
  expect(read(write(k))).toEqual(k)
  expect([1, 2, 3].map(d=>perft(read(), d))).toEqual([20, 400, 8902])
  expect([1, 2].map(d=>perft(k, d))).toEqual([48, 2039])
})
it('distinguishes terminal positions', ()=>{
  expect(result(read('7k/6Q1/6K1/8/8/8/8/8 b - - 0 1'))).toBe('체크메이트')
  expect(result(read('7k/5Q2/6K1/8/8/8/8/8 b - - 0 1'))).toBe('스테일메이트')
  expect(result(read('7k/8/6K1/8/8/8/8/8 b - - 0 1'))).toContain('기물 부족')
  expect(result(read('7k/8/6K1/8/8/8/8/R7 b - - 100 60'))).toContain('50수')
})
it('rejects castling out of, through and into check', ()=>{
  for(const row of ['k3r3', 'k4r2', 'k5r1', 'k7']){
    const s=read(row+'/8/8/8/8/8/8/4K2R w K - 0 1')
    expect(legal(s).some(m=>m.from===60&&m.to===62)).toBe(row==='k7')
  }
})
it('promotes and captures en passant', ()=>{
  const s=read('7k/P7/8/8/8/8/8/K7 w - - 0 1')
  expect(legal(s).filter(m=>m.from===8).map(m=>play(s, m).b[0])).toEqual(['Q', 'R', 'B', 'N'])
  const e=read('7k/8/8/3pP3/8/8/8/K7 w - d6 0 1')
  expect(play(e, legal(e).find(m=>m.to===19)!).b[27]).toBe('.')
})
it('detects repetition', ()=>{
  let s=read()
  for(const to of [45, 21, 62, 6, 45, 21, 62, 6])s=play(s, legal(s).find(m=>m.to===to&&s.b[m.from]!.toLowerCase()==="n")!)
  expect(result(s)).toContain('3회')
})
it('returns a legal reply within budget', ()=>{
  const s=read(), t=performance.now(), m=opponent(s)
  expect(performance.now()-t).toBeLessThan(300)
  expect(legal(s)).toContainEqual(m)
})
it('replays a deal and undoes moves', ()=>{
  const s=deal(4)
  expect(deal(4)).toEqual(s)
  expect(deal(5).p).not.toEqual(s.p)
  expect(draw(s).p[8]).toHaveLength(1)
  s.p[0]=[11];s.p[1]=[25];s.hidden[1]=0
  expect(move(s, 1, 0, 0)).toBe(s)
  const n=move(s, 0, 0, 1)
  expect(n.p[1]).toEqual([25, 11])
  expect(undo([s, n])).toEqual([s])
})
it('finishes foundations', ()=>{
  const s=deal(1)
  s.p=s.p.map((_, i)=>i<9?[]:Array.from({length:13}, (_, j)=>13*(i-9)+j))
  s.p[8]=[s.p[12]!.pop()!]
  expect(won(s)).toBe(false)
  expect(won(auto(s))).toBe(true)
})
it('scores landings and respects pause and reset', ()=>{
  const s={...start(), paused:false, y:89.9}
  expect(step(s, null, 20).score).toBe(0)
  const hit=step({...s, x:25}, null, 20)
  expect(hit.score).toBe(1)
  const paused=step(hit, 'pause', 0)
  expect(step(paused, 1, 500)).toEqual(paused)
  expect(step(paused, 'reset', 0)).toEqual(start())
  expect(step(s, 1, 40)).toEqual(step(step(s, 1, 20), null, 20))
})

it('does not schedule hidden frames or revive cancelled callbacks', ()=>{
  const request=vi.fn(()=>7), cancel=vi.fn(), tick=vi.fn()
  vi.stubGlobal('requestAnimationFrame', request)
  vi.stubGlobal('cancelAnimationFrame', cancel)
  try{
    frames(false, tick)()
    expect(request).not.toHaveBeenCalled()
    const stop=frames(true, tick)
    const callback=vi.mocked(requestAnimationFrame).mock.calls[0]![0]
    callback(20)
    stop()
    expect(cancel).toHaveBeenCalledWith(7)
    callback(40)
    expect(tick).toHaveBeenCalledTimes(1)
    expect(request).toHaveBeenCalledTimes(2)
  }finally{vi.unstubAllGlobals()}
})
