<script lang="ts">
  import {step, start} from './drift'
  import {save, load, frames} from './shared'
  import Switch from '../lib/Switch.svelte'
  let {active, paused=$bindable(false)}:{active:boolean, paused:boolean}=$props()
  let s=$state.raw({...load('garden', start()), paused:true})
  let limited=$state(load('limit', false)), spent=$state(load('spent', 0))
  let expired=$derived(limited&&spent>=300000)
  $effect(()=>save('limit', limited))
  let running=$derived(active&&!expired&&!s.paused&&s.round<12)
  function input(v:Parameters<typeof step>[1]){if(v==='reset'&&expired){spent=0;save('spent', 0)}
    s=step(s, v, 0)}
  $effect(()=>{paused=!running})
  $effect(()=>{
    if(!running){save('garden', s);return}
    let last=performance.now(), stored=last
    function tick(now:number){
      const reduced=document.documentElement.dataset.motion==='reduced'
      if(now-last>=(reduced?250:20)){
        spent+=now-last
        s=step(s, null, Math.min(500, now-last))
        last=now
        if(now-stored>=1000){save('spent', spent);save('garden', s);stored=now}
      }
    }
    const stop=frames(running, tick)
    return ()=>{stop();save('spent', spent);save('garden', s)}
  })
</script>
<div role="status">{s.round===12?'끝':(s.round+1)+' / 12'} · {s.score}점 · {s.paused?'일시 정지':['왼쪽 ←','바람 없음','오른쪽 →'][s.wind+1]}</div>
<svg viewBox="0 0 100 100" role="img" aria-label={'씨앗 가로 '+Math.round(s.x)+' 높이 '+Math.round(90-s.y)+' 화분 '+s.pot}>
  <path d="M0 99H100" stroke="var(--dim)"/>
  <path transform={'translate('+s.pot+' 90)'} d="M-10 0H10L7 9H-7Z" fill="var(--wait)"/>
  <g transform={'translate('+s.x+' '+s.y+')'} fill="var(--good)">
  <path d="M0 3Q-7 3 -6 -2Q0 -2 0 3Q0 -3 6 -3Q6 2 0 3"/>
  <circle cy="3" r="1.6"/>
  </g>
</svg>
<div class="row">
  <button onclick={()=>input('pause')} disabled={s.round===12||expired}>{s.paused?'시작':'일시 정지'}</button>
  {#each ['왼쪽','그대로','오른쪽'] as name,i}
  <button aria-pressed={s.wind===i-1} onclick={()=>input(i-1)}>{name}</button>
  {/each}
  <button onclick={()=>input('reset')}>처음부터</button>
</div>
<div class="rule"><span>{expired?'5분이 지났습니다':'5분만 하기'}</span><Switch checked={limited} label="5분만 하기" onchange={on=>limited=on}/></div>
<style>svg{justify-self:center;width:min(100%,calc(100vh - 352px));background:var(--surface);border-radius:20px} .rule{display:flex;align-items:center;justify-content:space-between;padding:0 4px}</style>
