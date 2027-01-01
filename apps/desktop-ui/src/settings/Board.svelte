<script lang="ts">
  import type { ShareState } from "../lib/api";
  let {data,move,identify}:{data:ShareState;identify:()=>void;move:(id:string,position:[number,number])=>void}=$props();
  let drag=$state<{id:string;x:number;y:number;dx:number;dy:number}|null>(null);
  const panels=$derived(Object.entries(data.board??{}).flatMap(([id,g])=>g.desk.screens.map((r,i)=>({
    ...r,id,left:r.x+g.x,top:r.y+g.y,name:(id==="tablet"?"iPad":id?data.peers.find(p=>p.id===id)?.name:data.name)+' '+(i+1)
  }))));
  const left=$derived(Math.min(...panels.map(p=>p.left)));
  const top=$derived(Math.min(...panels.map(p=>p.top)));
  const width=$derived(Math.max(...panels.map(p=>p.left+p.w))-left);
  const height=$derived(Math.max(...panels.map(p=>p.top+p.h))-top);
  let pixels=$state(360);
  const scale=$derived(Math.min((pixels-16)/width,184/height));
  function shift(id:string,dx:number,dy:number){
    const g=data.board?.[id];
    if(g && id) move(id,[Math.round(g.x+dx),Math.round(g.y+dy)]);
  }
  function key(id:string,e:KeyboardEvent){
    const step=e.shiftKey?100:10;
    const offsets:Record<string,[number,number]>={ArrowLeft:[-step,0],ArrowRight:[step,0],ArrowUp:[0,-step],ArrowDown:[0,step]};
    const delta=offsets[e.key];
    if(delta){e.preventDefault();shift(id,...delta)}
  }
</script>
<div class="card">
  <div class="board-title"><b>화면 배치 · 시험 중</b>
  <button class="btn" type="button" onclick={identify}>화면 확인</button></div>
  <span class="note">기기를 끌거나 화살표로 옮기세요. Shift를 누르면 1cm씩 옮깁니다.</span>
  <div class="board" bind:clientWidth={pixels}>
    {#each panels as p}

      <button type="button" disabled={!p.id} title={p.name}
        style:left={(pixels-width*scale)/2+(p.left-left)*scale+(drag?.id===p.id?drag.dx:0)+'px'}
        style:top={(200-height*scale)/2+(p.top-top)*scale+(drag?.id===p.id?drag.dy:0)+'px'}
        style:width={p.w*scale+'px'} style:height={p.h*scale+'px'}
        onkeydown={e=>key(p.id,e)}
        onpointerdown={e=>{e.currentTarget.setPointerCapture(e.pointerId);drag={id:p.id,x:e.clientX,y:e.clientY,dx:0,dy:0}}}
        onpointermove={e=>{if(drag && e.currentTarget.hasPointerCapture(e.pointerId)){drag.dx=e.clientX-drag.x;drag.dy=e.clientY-drag.y}}}
        onpointercancel={()=>drag=null}
        onpointerup={()=>{if(drag && (drag.dx||drag.dy))shift(p.id,drag.dx/scale,drag.dy/scale);drag=null}}>
        <span>▣ {p.name}</span>
      </button>
    {/each}
  </div>
  {#if data.board?.["tablet"]}<span class="note">iPad · 마우스 · 키보드{data.board["tablet"].desk.clipboard?" · 텍스트 클립보드":""}</span>{/if}
  {#each data.peers.filter(p=>p.linked) as p}
    {#each [data.board?.[p.id]] as g}
    {#if g}
      <span class="note">{p.name} · {g.desk.pointer && g.desk.keyboard ? "마우스 · 키보드" : g.known ? "상대 기기에서 조작 허용이 꺼져 있습니다." : "화면 정보를 받을 수 없어 한 화면으로 표시합니다."}{g.desk.clipboard && p.clipboard?" · 클립보드":""}{g.desk.files?" · 파일":""}</span>
    {/if}
    {/each}
  {/each}
</div>
<style>
.board-title{display:flex;align-items:center;justify-content:space-between;gap:12px}
.board{position:relative;height:200px;overflow:hidden;background:color-mix(in srgb,currentColor 5%,transparent);border-radius:12px;margin:10px 0}
.board button{position:absolute;color:inherit;border:1px solid currentColor;border-radius:5px;background:color-mix(in srgb,#559bee 24%,transparent);cursor:grab;touch-action:none;overflow:hidden;padding:0;font:inherit;font-size:12px}
button:disabled{background:transparent;cursor:default;opacity:1}
button:focus-visible{outline:2px solid currentColor;z-index:1}
span{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
</style>
