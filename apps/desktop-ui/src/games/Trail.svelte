<script lang="ts">
  import {step, start, turn, N, type Trail, type Way} from './trail'
  import {save, load, frames} from './shared'
  import Pix from '../look/Pix.svelte'
  let {active, paused=$bindable(false)}:{active:boolean, paused:boolean}=$props()
  let t=$state.raw<Trail>({...load('trail', start(Date.now())), paused:true})
  let best=$state(load('trail.best', 0))
  const score=$derived(t.body.length-3), running=$derived(active&&!t.paused&&!t.over)
  $effect(()=>{paused=!running})
  $effect(()=>{
    if(!running){save('trail', t);return}
    let last=performance.now()
    const stop=frames(true, now=>{const n=step(t, Math.min(200, now-last));last=now;t=n;if(n.body.length-3>best){best=n.body.length-3;save('trail.best', best)}})
    return ()=>{stop();save('trail', t)}
  })
  const toggle=()=>{t=t.over?{...start(Date.now()), paused:false}:{...t, paused:!t.paused}}
  const KEYS:Record<string, Way>={ArrowUp:'up', ArrowDown:'down', ArrowLeft:'left', ArrowRight:'right'}
  function key(e:KeyboardEvent){
    if(e.key===' '){e.preventDefault();e.stopPropagation();toggle();return}
    const way=KEYS[e.key]
    if(way&&running){e.preventDefault();e.stopPropagation();t=turn(t, way)}
  }
</script>
<svelte:window onkeydowncapture={key} onblur={()=>{if(running)toggle()}}/>
<span class="spoken" role="status">{t.over?`끝, ${score}개`:''}</span><div class="row"><b>{score}개</b><span class="dim">최고 {best}</span></div>
<div class="field"><svg viewBox={`0 0 ${N} ${N}`} role="img" aria-label={`길이 ${t.body.length}, 빛 가로 ${t.light[0]+1} 세로 ${t.light[1]+1}`}>
  {#each {length:N*N} as _, i (i)}<rect class="cell" x={i%N+.06} y={Math.floor(i/N)+.06} width=".88" height=".88" rx=".16"/>{/each}
  {#each t.body as [x, y], i (i)}<rect class={{on:true, head:i===0}} x={x+.04} y={y+.04} width=".92" height=".92" rx=".18"/>{/each}
  <circle cx={t.light[0]+.5} cy={t.light[1]+.5} r=".36"/></svg>{#if !running}<button class="play" onclick={toggle}>{t.over?'다시 하기':'시작'}</button>{/if}</div>
<div class="pads">{#each ['up','left','down','right'] as const as w (w)}<button class={w} aria-label={{up:'위', left:'왼쪽', down:'아래', right:'오른쪽'}[w]} title={{up:'↑', left:'←', down:'↓', right:'→'}[w]} onpointerdown={()=>{t=turn(t, w)}} onclick={()=>{t=turn(t, w)}}><Pix name={w} size={13}/></button>{/each}</div>
<style>
  .field{position:relative} svg{display:block;width:100%} .cell{fill:color-mix(in srgb,var(--text),transparent 94%)} .on{fill:var(--mark)} .head{fill:color-mix(in srgb,var(--mark),#000 22%)} circle{fill:var(--text)}
  .play{position:absolute;left:50%;top:72%;transform:translate(-50%,-50%);min-height:40px;padding:0 24px;border-radius:20px;background:var(--selected);color:var(--on-selected);font-weight:650}
  .pads{display:grid;grid-template-areas:'. up .' 'left down right';gap:6px} .pads button{display:grid;place-items:center;min-height:40px;border-radius:20px;touch-action:none} .up{grid-area:up}.left{grid-area:left}.down{grid-area:down}.right{grid-area:right} .row{justify-content:space-between}
</style>
