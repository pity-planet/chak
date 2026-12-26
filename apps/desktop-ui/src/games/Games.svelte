<script lang="ts">
  import {onMount, tick} from 'svelte'
  import {call, subscribe, type TimerView} from '../lib/api'
  import Chess from './Chess.svelte'
  import Solitaire from './Solitaire.svelte'
  import Drift from './Drift.svelte'
  import Shower from './Shower.svelte'
  import Trail from './Trail.svelte'
  import Sketch from './Sketch.svelte'
  import type {Hue} from '../look/light'
  import {light} from '../look/light.svelte'
  import Pix from '../look/Pix.svelte'
  import {keyboard} from './shared'
  let {act}:{act:(work:()=>Promise<string|void>)=>Promise<void>}=$props()
  const GAMES:[string, string, Hue, string][]=[['유성 막기','떨어지는 돌을 쏘아 맞히세요','ink','shower'],['꼬리잡기','빛을 먹고 길어지세요','lime','trail'],['체스','둘이서, 또는 컴퓨터와 하세요','clay','chess'],['솔리테어','한 장씩 넘겨 카드를 맞추세요','rose','cards'],['바람뜰','바람을 바꿔 씨앗을 화분에 넣으세요','teal','seed']]
  let game=$state(''), visible=$state(true), shown=$state(!document.hidden), paused=$state(false)
  /** Games belong to the breaks: the timer opens them and closes them again. */
  let rule=$state<boolean|null>(null), timer=$state<TimerView|null>(null), late=$state(''), clock=$state(0)
  let heard=0
  const rests=(t:TimerView|null)=>!!t&&t.phase==='running'&&t.resting
  const open=$derived(rule===false||rests(timer))
  let active=$derived(visible&&shown&&open)
  const left=$derived(timer?.remaining==null?0:Math.max(0,timer.remaining-clock))
  const mmss=(s:number)=>`${Math.floor(Math.ceil(s)/60)}:${String(Math.ceil(s)%60).padStart(2,'0')}`
  function take(t:TimerView){
    // The game writes itself down the moment it stops being active, so the lock only has to say so.
    if(rests(timer)&&!rests(t)&&game)late=game
    if(rests(t))late=''
    timer=t;heard=performance.now();clock=0
  }
  const said=$derived(late?`${late} 게임을 저장했습니다`:timer?.phase!=='running'||timer.remaining==null?'':timer.plan?.kind==='pomodoro'?`${mmss(left)} 뒤에 쉬는 시간입니다`:`타이머 ${mmss(left)} 남음`)
  const begin=(m:number)=>act(async()=>{take(await call('timer.start',{plan:{kind:'break',seconds:m*60}}))})
  $effect(()=>{
    if(timer?.phase!=='running'||!visible||!shown)return
    const id=setInterval(()=>clock=(performance.now()-heard)/1000,250)
    return ()=>clearInterval(id)
  })
  let panel:HTMLElement
  async function select(name:string){
    game=name
    paused=false
    await tick()
    panel.querySelector('button')?.focus()
  }
  let elapsed=$state(0)
  onMount(()=>{
    const stop=subscribe(({type, payload})=>{
      if(type==='slide.visibility'){visible=(payload as {visible:boolean}).visible;if(visible)void call('games.rule',{}).then(r=>rule=r.breakOnly,()=>{})}
      else if(type==='timer.changed')take(payload as TimerView)
    }, ()=>{})
    void act(async()=>{await stop;rule=(await call('games.rule',{})).breakOnly;take(await call('timer.view',{}))})
    return ()=>void stop.then(f=>f())
  })
  $effect(()=>{
    if(!active||!game||paused||elapsed>=1200000)return
    const since=performance.now(), remaining=1200000-elapsed
    const id=setTimeout(()=>elapsed=1200000, remaining)
    return ()=>{clearTimeout(id);elapsed+=performance.now()-since}
  })
</script>
<svelte:document onvisibilitychange={()=>shown=!document.hidden}/>
<section bind:this={panel} aria-label="게임" {@attach keyboard}>
  {#if rule===null}<div></div>
  {:else if !open}
  <div class="lock" {@attach light('lime')}>
    <b>{late?'쉬는 시간이 끝났습니다':'게임은 쉬는 시간에 할 수 있습니다'}</b>
    {#if said}<p>{said}</p>{/if}
    {#if timer?.phase!=='running'}<div class="row">{#each [5,10,15] as m (m)}<button class="rest" onclick={()=>begin(m)}>{m}분 쉬기</button>{/each}</div>{/if}
  </div>
  {:else if game}
  <header><button class="back" data-esc aria-label="목록으로" title="목록" onclick={()=>select('')}><Pix name="left" size={14}/></button><strong>{game}</strong>{#if rule&&timer}<span class="left" role="timer">쉬는 시간 {mmss(left)}</span>{/if}</header>
  <div class="long" aria-live="polite">{elapsed>=1200000&&rule===false?'20분이 지났습니다':''}</div>
  {#if game==='체스'}<Chess {active}/>
  {:else if game==='솔리테어'}<Solitaire/>
  {:else if game==='유성 막기'}<Shower {active} bind:paused/>
  {:else if game==='꼬리잡기'}<Trail {active} bind:paused/>
  {:else}<Drift {active} bind:paused/>{/if}
  {/if}
  {#if rule!==null&&(!game||!open)}
  <!-- The lights are off outside the break and come on when it begins. -->
  <div class={['shelf',{shut:!open}]}>
  {#each GAMES as [name, note, look, pic] (name)}
  <button {@attach light(()=>({hue:look,rest:open?.5:.15}))} disabled={!open} data-tip onclick={()=>select(name)}><b>{name}</b><span class="why">{note}</span><Sketch {pic}/></button>
  {/each}
  </div>
  {/if}
  {#if rule!==null&&!game}<div class="rule"><button class="set" onclick={()=>act(async()=>{await call('surface.show',{page:'games'})})}>설정</button></div>{/if}
</section>
<style>
  section{display:grid;gap:12px;grid-template-columns:minmax(0,1fr);padding:0}
  header,section :global(.row){display:flex;align-items:center;gap:6px;flex-wrap:wrap;min-height:0;padding:0;border:0} header{gap:10px} strong{font-size:17px;font-weight:700} .back{display:grid;place-items:center;width:34px;padding:0}
  section :global(button:where(:not([role=switch]))){background:var(--surface);color:var(--text);border:0;border-radius:17px;min-height:34px;padding:0 14px}
  section :global(button:where(:not([role=switch])):hover){background:color-mix(in srgb,var(--text),var(--surface) 88%)}
  section :global(button:focus-visible),section :global(button[aria-pressed=true]){outline:2px solid var(--focus);outline-offset:-3px;z-index:2}
  section :global(.seg button){min-height:28px;background:none;padding:0 12px} section :global(.seg button[aria-checked=true]){color:var(--on-selected)}
  section :global(.shelf){display:grid;grid-template-columns:1fr 1fr;gap:8px}
  .shelf button{display:grid;grid-template-rows:auto 1fr;height:178px;padding:14px 16px;border:0;border-radius:20px;background:var(--f);color:var(--text);text-align:left;transition:transform 160ms}
  .shelf button:first-child{grid-column:span 2}
  .shelf button:active{transform:scale(.975)}
  .lock{display:grid;gap:10px;padding:22px} .lock b{font-size:21px} .lock p{margin:0;color:var(--dim)} section :global(.rest){flex:1;min-height:40px;border-radius:20px;background:#ffffff22;font-weight:600} section :global(.rest:hover){background:#ffffff33}
  .shelf button>:global(*:not(canvas)){transition:opacity .4s} .shut button>:global(*:not(canvas)){opacity:.5}
  .rule{display:flex;justify-content:center;padding:4px} .set{padding:0 18px} .left{margin-left:auto;color:var(--dim);font-variant-numeric:tabular-nums}
  .shelf b{font-size:15px;font-weight:700} .long:empty{position:absolute}
</style>
