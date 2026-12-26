<script lang="ts">
  import {deal, draw, move, auto, undo, won, suit, rank, type Deal} from './solitaire'
  import {load, save} from './shared'
  let stack=$state.raw(load('cards', [deal()])), s=$derived(stack.at(-1)!)
  let a=$state(-1), i=$state(-1)
  /** Every deal that was begun counts once: won with so many moves, or given up. */
  let record=$state(load('cards.record', {played:0, won:0, best:0, streak:0}))
  let counted=$state(load('cards.counted', false))
  function count(win:boolean){record={played:record.played+1, won:record.won+(win?1:0), best:win?Math.min(record.best||Infinity, stack.length-1):record.best, streak:win?record.streak+1:0};save('cards.record', record)}
  $effect(()=>{if(won(s)&&!counted){counted=true;count(true)}})
  $effect(()=>save('cards.counted', counted))
  function fresh(){if(stack.length>1&&!counted)count(false);counted=false;stack=[deal()];a=-1}
  const suits=['스페이드', '하트', '클럽', '다이아몬드']
  const paths=['M8 1Q-5 12 6 11L4 15H12L10 11Q21 12 8 1', 'M8 15C-6 4 4 -2 8 5C12 -2 22 4 8 15', 'M6 11C-2 15 0 5 5 6C1 -1 15 -1 11 6C16 5 18 15 10 11L12 15H4Z', 'M8 0L15 8L8 16L1 8Z']
  const face=(c:number)=>['A', '2', '3', '4', '5', '6', '7', '8', '9', '10', 'J', 'Q', 'K'][rank(c)]
  function update(n:Deal){if(n!==s)stack=[...stack, n];a=-1}
  function pick(z:number, j:number){
    if(z===7)return update(draw(s))
    if(a>=0){
      const n=move(s, a, i, z)
      if(n!==s||a===z&&i===j)return update(n)
    }
    a=j<0?-1:z;i=j
  }
  $effect(()=>save('cards', stack))
</script>
<div class="row">
  <button onclick={fresh}>새 판</button>
  <button disabled={stack.length<2} onclick={()=>{stack=undo(stack);a=-1}}>되돌리기</button>
  <button onclick={()=>update(auto(s))}>자동으로 올리기</button>
</div>
<div role="status">{won(s)?'완성!':''}</div>
{#if record.played}<small>{record.played}판 중 {record.won}판 완성 · {Math.round(record.won/record.played*100)}%{record.best?` · 최소 이동 ${record.best}번`:''}{record.streak>1?` · ${record.streak}판 연속`:''}</small>{/if}
<div class="table">
  {#each [7,8,9,10,11,12,0,1,2,3,4,5,6] as z}
  {const pile=$derived(s.p[z]!)}
  {const hidden=$derived(s.hidden[z]??0)}
  {const label=$derived(z<7?(z+1)+'열, 뒷면 '+hidden+'장':z===7?'한 장 넘기기':z===8?'넘긴 카드':suits[z-9]+' 모음')}
  <div style:grid-column={z===9?'4':z===0?'1':'auto'}>
  {#if z===7}
  <button class={{back:pile.length>0}} aria-label={label+' '+pile.length+'장'} onclick={()=>pick(z,-1)}>{pile.length||'다시'}</button>
  {:else}
  {#if hidden}<div class="under" style:height={hidden*6+'px'}></div>{/if}
  {#each (pile.length?pile.slice(z<7?hidden:-1):[-1]) as c,k}
  {const j=$derived(c<0?-1:z<7?k+hidden:pile.length-1)}
  {const u=$derived(c<0?z-9:suit(c))}
  <button class={{red:u>=0&&u%2===1, none:c<0}} aria-pressed={a===z&&i===j} onclick={()=>pick(z,j)}
  aria-label={label+' '+(c<0?'빈칸':suits[u]+' '+face(c))}>
  {c<0?(z<7?'K':''):face(c)}
  {#if u>=0}<svg aria-hidden="true" viewBox="0 0 16 16"><path d={paths[u]}/></svg>{/if}
  </button>
  {/each}
  {/if}
  </div>
  {/each}
</div>
<style>
  .table{display:grid;grid-template-columns:repeat(7,minmax(0,1fr));gap:14px 5px}
  .table button{width:100%;height:62px;padding:5px 0;display:flex;justify-content:center;gap:2px;border-radius:8px;background:#fbfaf6;box-shadow:0 0 0 .5px #0003,0 1px 3px #0003;color:#17181b;font-weight:650;position:relative}
  .table button:not(:last-child){height:25px;border-radius:8px 8px 0 0}
  .table .back,.under{background:linear-gradient(160deg,var(--l3),var(--l2))!important;color:#fff!important} .table .back{align-items:center}
  /* What lies face down looks out a little, one edge for each card. */
  .under{border-radius:8px 8px 0 0;background:repeating-linear-gradient(var(--l3) 0 4.8px,var(--l1) 4.8px 6px)!important} .under+:global(button){border-radius:8px}
  .table button:focus-visible{outline:3px solid var(--l3)} .table button[aria-pressed="true"]{outline:none;background:var(--l5);box-shadow:0 0 0 2px var(--l4),0 6px 14px #0006;transform:translateY(-3px)} .table button[aria-pressed="true"]:focus-visible{outline:3px solid var(--l3)}
  .table .red{color:#c02a26} .table .red[aria-pressed="true"]{color:#8a1010} .table .none{background:color-mix(in srgb,var(--text),transparent 90%);box-shadow:none;color:var(--dim)}
  svg{width:13px;fill:currentColor}
</style>
