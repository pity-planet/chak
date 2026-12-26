<script lang="ts">
  import {step, start, W, H, GROUND, type Shower} from './shower'
  import {save, load, frames} from './shared'
  import {light} from '../look/light.svelte'
  import Pix from '../look/Pix.svelte'
  import Switch from '../lib/Switch.svelte'
  let {active, paused=$bindable(false)}:{active:boolean, paused:boolean}=$props()
  let s=$state.raw<Shower>({...load('shower', start(Date.now())), paused:true, dir:0, fire:false})
  let best=$state(load('shower.best', 0)), limited=$state(load('limit', false)), spent=$state(0)
  const expired=$derived(limited&&spent>=300000)
  const running=$derived(active&&!s.paused&&!s.over&&!expired)
  $effect(()=>save('limit', limited))
  $effect(()=>{paused=!running})
  $effect(()=>{
    if(!running){save('shower', s);return}
    let last=performance.now()
    const stop=frames(true, now=>{const dt=Math.min(100, now-last);last=now;spent+=dt;s=step(s, dt);if(s.score>best){best=s.score;save('shower.best', best)}})
    return ()=>{stop();save('shower', s)}
  })
  const toggle=()=>{if(s.over)s={...start(Date.now()), paused:false};else s={...s, paused:!s.paused, dir:0, fire:false}}
  const held=new Set<string>()
  function key(e:KeyboardEvent){
    if(e.key==='p'||e.key==='ㅔ'){e.preventDefault();toggle();return}
    if(!running||!['ArrowLeft','ArrowRight',' '].includes(e.key))return
    e.preventDefault();e.stopPropagation()
    if(e.type==='keydown')held.add(e.key);else held.delete(e.key)
    s={...s, dir:held.has('ArrowLeft')?-1:held.has('ArrowRight')?1:0, fire:held.has(' ')}
  }
  const hold=(c:Partial<Shower>, off:Partial<Shower>)=>({onpointerdown:()=>{s={...s, ...c}}, onpointerup:()=>{s={...s, ...off}}, onpointerleave:()=>{s={...s, ...off}}})
  /** Stones are drawn in whole squares, a little uneven by their place in the list. */
  const stone=(x:number, y:number, r:number, i:number)=>{let d='';for(let a=-r;a<r;a++)for(let b=-r;b<r;b++)if((a+.5)**2+(b+.5)**2<r*r&&!((a*3+b*5+i)%7===0))d+=`M${Math.round(x)+a} ${Math.round(y)+b}h1v1h-1z`;return d}
</script>
<svelte:window onkeydowncapture={key} onkeyupcapture={key} onblur={()=>{held.clear();if(running)toggle()}}/>
<span class="spoken" role="status">{s.over?`끝, ${s.score}점`:''}</span><div class="row"><b>{s.score}점</b><span>{s.wave}단계</span><span role="img" aria-label={`남은 방어막 ${s.lives}개`}>{'■'.repeat(s.lives)}{'□'.repeat(3-s.lives)}</span><span class="dim">최고 {best}</span></div>
<div class="sky" {@attach light(()=>({hue:'ink',x:(s.x/W),y:1.02,rx:.8,ry:.72,rest:.46}))}><svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`발사대 ${Math.round(s.x)}, 돌 ${s.stones.length}개`} shape-rendering="crispEdges">
  <path class="far" d="M6 9h1v1h-1zM19 22h1v1h-1zM33 6h1v1h-1zM51 15h1v1h-1zM58 34h1v1h-1zM12 43h1v1h-1zM42 38h1v1h-1z"/>
  {#each s.stones as m, i (i)}<path class="stone" d={stone(m.x, m.y, m.r, i)}/>{/each}
  {#each s.shots as b, i (i)}<rect class="shot" x={Math.round(b.x)} y={b.y} width="1" height="3"/>{/each}
  <path class="me" transform={`translate(${Math.round(s.x)} ${GROUND-3})`} d="M0 0h1v1h-1zM-1 1h3v1h-3zM-3 2h7v1h-7z"/><rect class="ground" y={GROUND} width={W} height="1"/>
  </svg>{#if !running}<button class="play" onclick={toggle} disabled={expired}>{s.over?'다시 하기':expired?'5분이 지났습니다':'시작'}</button>{/if}</div>
<div class="row pads"><button {...hold({dir:-1}, {dir:0})} aria-label="왼쪽" title="←"><Pix name="left" size={13}/></button><button class="wide" {...hold({fire:true}, {fire:false})} title="스페이스">쏘기</button><button {...hold({dir:1}, {dir:0})} aria-label="오른쪽" title="→"><Pix name="right" size={13}/></button><button onclick={toggle} aria-label={running?'일시 정지':'시작'} title="P"><Pix name={running?'pause':'play'} size={13}/></button></div>
<div class="rule"><span>5분만 하기</span><Switch checked={limited} label="5분만 하기" onchange={on=>{limited=on;spent=0}}/></div>
<style>
  .sky>:global(svg){display:block;width:100%} .stone{fill:#f3efe4} .far{fill:#ffffff55} .shot,.me{fill:var(--l5)} .ground{fill:#ffffff88}
  .play{position:absolute;left:50%;top:46%;transform:translate(-50%,-50%);min-height:40px;padding:0 24px;border-radius:20px;background:var(--selected);color:var(--on-selected);font-weight:650}
  .row{justify-content:space-between} .pads button{display:grid;flex:1;place-items:center;min-height:42px;border-radius:21px;touch-action:none} .pads .wide{flex:2} .rule{display:flex;align-items:center;justify-content:space-between;padding:0 4px}
  :global(:root:not([data-palette="neutral"])[data-palette]) :is(.stone,.far,.shot,.me,.ground){fill:var(--text)}
</style>
