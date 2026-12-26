import {it, expect} from 'vitest'
import * as shower from './shower'
import * as trail from './trail'

it('breaks a stone, splits a large one and counts what gets through', ()=>{
  const base={...shower.start(3), paused:false, left:0, wait:1e9}
  const shot={...base, x:20, shots:[{x:20, y:30}], stones:[{x:20, y:27, r:4, vx:0, vy:0.1}, {x:50, y:10, r:2, vx:0, vy:0}]}
  const a=shower.step(shot, 40)
  expect(a.stones.filter(m=>m.r===2)).toHaveLength(3)
  expect([a.shots.length, a.score]).toEqual([0, 1])
  const b=shower.step({...base, stones:[{x:9, y:shower.GROUND-1, r:2, vx:0, vy:0.1}, {x:50, y:5, r:2, vx:0, vy:0}]}, 40)
  expect([b.lives, b.over]).toEqual([2, false])
  expect(shower.step({...base, lives:1, stones:[{x:9, y:shower.GROUND-1, r:2, vx:0, vy:0.1}]}, 40).over).toBe(true)
  expect(shower.step({...base, paused:true}, 5000).stones).toEqual([])
})
it('can be played: a simple aim survives waves, doing nothing does not', ()=>{
  const play=(aim:boolean)=>{
    let s={...shower.start(11), paused:false}
    for(let i=0;i<6000&&!s.over;i++){
      const m=s.stones.filter(m=>m.y>0).sort((a, b)=>b.y-a.y)[0]
      if(aim)s={...s, fire:true, dir:!m||Math.abs(m.x-s.x)<1?0:m.x>s.x?1:-1}
      s=shower.step(s, 20)
    }
    return s
  }
  expect(play(true).wave).toBeGreaterThan(2)
  expect([play(false).over, play(false).score]).toEqual([true, 0])
})
it('grows, refuses to turn back, and ends at the wall or itself', ()=>{
  let t:trail.Trail={...trail.start(5), paused:false, light:[5, 8]}
  t=trail.step(t, trail.pace(t))
  expect([t.body.length, t.body[0]]).toEqual([4, [5, 8]])
  expect(t.body.some(([x, y])=>x===t.light[0]&&y===t.light[1])).toBe(false)
  expect(trail.turn(t, 'left')).toBe(t)
  for(let i=0;i<20;i++)t=trail.step(t, trail.pace(t))
  expect(t.over).toBe(true)
  let u:trail.Trail={...trail.start(5), paused:false, light:[0, 0], body:[[5, 5], [4, 5], [4, 6], [5, 6], [6, 6], [6, 5]]}
  u=trail.turn(u, 'down')
  expect(trail.step(u, trail.pace(u)).over).toBe(true)
})
