<script lang="ts">
  import {read, legal, play, check, result, square, opponent, type Move} from './chess'
  import {load, save} from './shared'
  let {active}:{active:boolean}=$props()
  let stack=$state.raw(load('chess', [read()])), cpu=$state(load('cpu', false))
  let s=$derived(stack.at(-1)!), moves=$derived(legal(s)), end=$derived(result(s, moves))
  let from=$state(-1), choices=$state<Move[]>([])
  const names=['폰', '나이트', '비숍', '룩', '퀸', '킹']
  const index=(p:string)=>'pnbrqk'.indexOf(p.toLowerCase())
  const paths=[
  'M9 19Q9 14 11 12A4 4 0 1 1 15 12Q17 14 17 19Z', 
  'M6 19L14 11L8 13L5 10L11 5V2Q21 5 20 19Z M11 8h2', 
  'M6 19Q14 16 9 13Q5 9 13 2L16 6L12 11L17 7Q20 12 15 14L20 19Z', 
  'M7 19L9 10H6V4H9V7H12V4H14V7H17V4H20V10H17L19 19Z', 
  'M7 19L3 5L10 12L13 3L16 12L23 5L19 19Z', 
  'M13 2V9M10 5H16M8 19Q0 5 13 10Q26 5 18 19Z']
  let last=$state('')
  function reset(next:typeof stack){stack=next;from=-1;choices=[];last=''}
  function go(m:Move){const p=s.b[m.from]!, who=s.white?'백':'흑';reset([...stack, play(s, m)]);last=`${who} ${names[index(p)]} ${square(m.from)}에서 ${square(m.to)}. `}
  function pick(i:number){
    if(end||cpu&&!s.white)return
    const options=moves.filter(m=>m.from===from&&m.to===i)
    if(options.length>1)choices=options
    else if(options.length)go(options[0]!)
    else {choices=[];from=from===i?-1:i}
  }
  $effect(()=>{save('chess', stack);save('cpu', cpu)})
  $effect(()=>{
    if(!active||!cpu||s.white||end)return
    const id=setTimeout(()=>{const m=opponent(s);if(m)go(m)}, 100)
    return ()=>clearTimeout(id)
  })
</script>
<div class="row">
  <div class="seg" role="radiogroup" aria-label="상대">{#each [[false,'두 사람'],[true,'컴퓨터']] as const as [v, name] (name)}<button role="radio" aria-checked={cpu===v} onclick={()=>{cpu=v;reset(stack)}}>{name}</button>{/each}</div>
  <button disabled={stack.length===1} onclick={()=>reset(stack.slice(0,Math.max(1,stack.length-(cpu&&s.white?2:1))))}>되돌리기</button>
  <button onclick={()=>reset([read()])}>새 판</button>
</div>
<div role="status"><span class="spoken">{last}</span>{end||((s.white?'백':'흑')+' 차례'+(check(s)?' · 체크':''))}</div>
<div class="board">
  {#each s.b as p,i}
  {const target=$derived(moves.some(m=>m.from===from&&m.to===i))}
  {const white=$derived(p===p.toUpperCase())}
  <button data-cols="8" class={{dark:(i+(i>>3))%2===1,target}} aria-pressed={i===from}
  aria-label={square(i)+' '+(p==='.'?'빈칸':(white?'백 ':'흑 ')+names[index(p)])+(target?' 이동 가능':'')} onclick={()=>pick(i)}>
  {#if p!=='.'}
  <svg viewBox="0 0 26 26" aria-hidden="true" fill={white?'#f7f6f0':'#17181b'} stroke={white?'#17181b':'#e9e8e0'} stroke-width="1.5" stroke-linejoin="round">
  <path d={paths[index(p)]}/><path d="M5 22H21L19 19H7Z"/>
  </svg>
  {/if}
  </button>
  {/each}
</div>
{#if choices.length}<div class="row">승격 {#each choices as m}<button onclick={()=>go(m)}>{names[index(m.promotion)]}</button>{/each}</div>{/if}
<style>
  /* The whole board has to be in sight, however wide the panel is. */
  .board{display:grid;grid-template-columns:repeat(8,1fr);justify-self:center;width:min(100%,calc(100vh - 306px));overflow:hidden;border-radius:20px}
  .board button{aspect-ratio:1;min-height:0;padding:0;border:2px solid;border-radius:0;position:relative;border-color:transparent;background:color-mix(in srgb,var(--lit) 30%,#8d9087)}
  .board .dark{background:color-mix(in srgb,var(--lit) 22%,#565a55)}
  .board button[aria-pressed="true"]{outline:none;background:var(--l5)} .board button[aria-pressed="true"]:focus-visible{outline:2px solid #17181b}
  .target:after{content:'';position:absolute;inset:6%;border:2px dashed #17181b;border-radius:50%}
  svg{display:block;width:100%}
</style>
