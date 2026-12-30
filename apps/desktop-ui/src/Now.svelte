<script lang="ts">
  import { alarmSentence } from "./today/alarms";
  import { onMount } from "svelte";
  import { call, subscribe, type TimerView, type AmbientState, type AlarmState, type TodayState } from "./lib/api";
  import { today,tomorrow } from "./today/items";
  import { clock,run,nextEvent } from "./look/cards";
  import Ground from "./look/Ground.svelte";
  import Pix from "./look/Pix.svelte";
  let visible=$state(true);
  let now=$state(new Date());
  let timer=$state<TimerView|null>(null);
  let alarm=$state<AlarmState|null>(null);
  let media=$state<AmbientState|null>(null);
  let day=$state<TodayState|null>(null);
  const event=$derived(day?nextEvent({today:day,now} as Parameters<typeof nextEvent>[0]):null);
  function refresh(){
    void call("focus.today",{today:today(),tomorrow:tomorrow()}).then(v=>day=v,()=>day=null);
    void call("media.status",{}).then(v=>media=v,()=>media=null);
    void call("alarm.state",{}).then(v=>alarm=v,()=>alarm=null);
    void call("timer.view",{}).then(v=>timer=v,()=>timer=null);
  }
  onMount(()=>{
    const stop=subscribe(({type,payload})=>{
      if(type==="slide.visibility"){visible=(payload as {visible:boolean}).visible;}
      if(type==="alarm.changed") alarm=payload as AlarmState;
      if(type==="timer.changed") timer=payload as TimerView;
      if(type==="ambient.changed") media=payload as AmbientState;
    },refresh);
    return ()=>void stop.then(f=>f());
  });
  $effect(()=>{
    if(!visible)return;
    now=new Date();
    refresh();
    const id=setInterval(()=>{now=new Date();if(timer?.phase==="running")void call("timer.view",{}).then(v=>timer=v,()=>timer=null);},1000);
    const slow=setInterval(refresh,30000);
    return ()=>{clearInterval(id);clearInterval(slow);};
  });
  function control(action:"previous"|"play_pause"|"next"){void call("media.control",{action}).then(v=>media=v,refresh);}
  /** The search itself opens at once: nothing is typed here first. */
  function find(){void call("palette.toggle",{}).catch(()=>{});}
</script>
<svelte:window onkeydown={e=>{if(e.key==="Escape" && !e.isComposing)void call("slide.hide",{}).catch(()=>{});}}/>
<Ground hue="sky" x={0.5} y={0.14} rx={0.72} ry={0.7} rest={0.42} root={["top"]} />
<section aria-label="음악과 타이머">
  {#if media?.track && media.prefs.connected.length}
    <div><strong>{media.track.title} {media.track.artist??""}</strong>
    <button aria-label="이전 곡" onclick={()=>control("previous")}><Pix name="back" size={15}/></button>
    <button aria-label={media.track.state==="playing"?"일시 정지":"재생"} onclick={()=>control("play_pause")}><Pix name={media.track.state==="playing"?"pause":"play"} size={16}/></button>
    <button aria-label="다음 곡" onclick={()=>control("next")}><Pix name="next" size={15}/></button></div>
  {/if}
  {#if alarm?.ringing}
    <div><strong>{alarmSentence(alarm.ringing)}</strong><button onclick={()=>void call("alarm.stop",{token:alarm!.ringing!.token}).then(v=>alarm=v,refresh)}>확인</button><button onclick={()=>void call("alarm.snooze",{token:alarm!.ringing!.token}).then(v=>alarm=v,refresh)}>5분 더</button></div>
  {:else if timer?.phase==="running"}
    <div><strong>타이머　{run(Math.ceil(timer.remaining??timer.elapsed))}</strong><button onclick={()=>void call("timer.reset",{}).then(v=>timer=v,refresh)}>중지</button></div>
  {/if}
  {#if event?.startUnix}
    <div><strong>{clock(new Date(event.startUnix*1000))}　{event.title}</strong></div>
  {:else if !media?.track && !alarm?.ringing && timer?.phase!=="running"}
    <div><b>{clock(now)}</b>{now.toLocaleDateString("ko-KR",{month:"long",day:"numeric",weekday:"long"})}</div>
  {/if}
  <button type="button" class="find" onclick={find}><span>검색</span><Pix name="search" size={17}/></button>
</section>
<style>
 section{height:100%;padding:32px calc(var(--end) + 18px) 18px;display:flex;flex-direction:column;justify-content:center;gap:7px}
 div,.find{display:flex;align-items:center;gap:10px;min-height:34px}
 strong,.find span{flex:1;min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
 b{font-size:32px;font-variant-numeric:tabular-nums}
 button{background:transparent;color:inherit;border:0;padding:9px}
 .find,button:hover{background:color-mix(in srgb,currentColor 10%,transparent);border-radius:16px}
 .find{padding:0 12px 0 16px;text-align:left;font:inherit}
</style>
