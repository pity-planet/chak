// Run with node from apps/desktop-ui. Only the browser fixture supplies IPC.
import {createServer} from "vite";
import {spawn} from "node:child_process";
import {mkdtempSync,readFileSync,rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {setTimeout as wait} from "node:timers/promises";
import assert from "node:assert/strict";

const profile = mkdtempSync(join(tmpdir(),"chak-fit-"));
const server = await createServer({server:{host:"127.0.0.1",port:0,open:false},logLevel:"silent"});
await server.listen();
const url = "http://127.0.0.1:"+server.httpServer.address().port;
const edge = spawn("C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",[
  "--headless","--disable-extensions","--disable-dev-shm-usage","--disable-features=msEdgeFirstRunExperience,msEdgeStartupBoost","--disable-gpu-compositing","--no-first-run","--no-default-browser-check","--disable-background-networking",
  "--user-data-dir="+profile,"--remote-debugging-port=0","about:blank"
],{stdio:"ignore"});
let ws;
try {
  let port;
  for(let i=0;i<80&&!port;i++){
    await wait(100);
    try { port = parseInt(readFileSync(join(profile,"DevToolsActivePort"),"utf8")); } catch {}
  }
  assert(port,"Edge did not open a debugging port");
  const tabs = await (await fetch("http://127.0.0.1:"+port+"/json/list")).json();

  ws = new WebSocket(tabs.find(t=>t.type==="page"&&t.url==="about:blank").webSocketDebuggerUrl);
  await new Promise(resolve=>ws.onopen=resolve);
  let seq = 0;
  const requests=new Map();
  ws.onclose=()=>{ for(const resolve of requests.values())resolve(Promise.reject(Error("closed"))); };
  ws.onmessage=({data})=>{
    const {id,result,error}=JSON.parse(data);
    if(id) { requests.get(id)?.(error?Promise.reject(Error(error.message)):result); requests.delete(id); }
  };
  function send(method,params={}){
    return new Promise(resolve=>{
      requests.set(++seq,resolve);
      ws.send(JSON.stringify({id:seq,method,params}));
    });
  }
  async function run(expression){
    const result=await send("Runtime.evaluate",{expression,awaitPromise:true,returnByValue:true,timeout:4500});
    if(result.exceptionDetails) throw Error(result.exceptionDetails.exception?.description);
    return result.result.value;
  }
  function mock(){
    window.failures=[];
    window.addEventListener("error",e=>failures.push((e.error?.stack||e.message).slice(0,220)));
    window.addEventListener("unhandledrejection",e=>failures.push(String(e.reason?.stack||e.reason).slice(0,220)));
    let id=0;
    window.openedTile=null;
    const sample={
      "projects.suggest":[],"projects.follow":{history:[]},"shelf.items":[],"media.state":null,
      "projects.list":{projects:[]},"slide.flow":null,"shelf.flow":null,"pomodoro.control":{settings:{work:25,short:5,long:15},completed:0,phase:"work",remaining:1500},"agent.status":null,
      "modules.list":[{id:"focus",enabled:true}],"recall.status":{projects:[],enabled:true,prefs:{clipboard:true}},"recall.search":[],
      "slide.get":{mode:location.search.includes("floating")?"floating":"docked",edge:"right",pinned:true},
      "focus.today":{schedule:{events:[],calendars:[],links:[],unreadable:[]},agenda:{reminders:"off",calendar:"off"},
        layout:[{id:"timer"},{id:"habits"},{id:"checks"},{id:"days"}],guard:{on:false,apps:[]},excluded:[],held:null},
      "window.here":{displayId:"d",screens:1},"window.slots":{slots:[],pendingRecovery:false},
      "window.foreground":null,"over.list":{items:[]},"near.get":{paired:true},
      "bar.get":{widgets:["calendar"],kind:"custom",order:[]},"shelf.fit":{room:innerWidth,visible:true},
      "app.status":{perf:false},"alarm.state":{alarms:[],ringing:null},"today.wish":{},
      "settings.get":{},"timer.view":{phase:location.search.includes("running")?"running":"idle",remaining:3599,elapsed:1,resting:false,plan:null},"weather.get":null
    };
    window.__TAURI_INTERNALS__={
      transformCallback:()=>++id,unregisterCallback:()=>{},convertFileSrc:()=>"",
      invoke:async (cmd,args)=>{
        if(cmd!=="dispatch")return 1;
        let key=args.request.command;
        if(key==="tile.open"){ window.openedTile=args.request.args.tile; return {ok:true,value:{open:true}}; }
        if(key==="settings.get")return {ok:true,value:(await import("/src/lib/api.ts")).DEFAULT_SETTINGS};
        return {ok:true,value:key in sample?sample[key]:key.endsWith(".list")||key==="dock.get"?[]:{}};
      }
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
  }

  await send("Page.enable");
  await send("Emulation.setFocusEmulationEnabled",{enabled:true});
  await send("Page.addScriptToEvaluateOnNewDocument",{source:"("+mock+")()"});
  const widths = {};
  const table = readFileSync("../desktop-host/src/slide.rs", "utf8");
  for(const [,page,min,normal,max] of table.matchAll(/"([a-z]+)" => \((\d+)\., (\d+)\., (\d+)\.\),/g)){
    widths[page]=[Number(min),Number(normal),Number(max)];
  }
  assert.equal(Object.keys(widths).length,7);
  async function size(width){
    await send("Emulation.setDeviceMetricsOverride",{width,height:850,deviceScaleFactor:1,mobile:false});
    await wait(90);
  }
  async function open(hash,width,selector){
    await size(width);
    const nav=await send("Page.navigate",{url:url+"/?case="+seq+(hash.includes("?")?"&"+hash.split("?")[1]:"")+"#"+hash.split("?")[0]});if(nav.errorText)throw Error(nav.errorText);
    for(let i=0;i<18;i++){
      await wait(100);
      if(await run("!!document.querySelector("+JSON.stringify(selector)+")"))break;
    }
    await wait(300);
  }
  function measure(){
    const root=document.getElementById("app");
    const issues=[];
    for(const el of document.querySelectorAll("main,header,main *,#app *, .day *, .memo-list *")){
      const r=el.getBoundingClientRect();
      if(!r.width||!r.height||el.closest("svg, .actions")||getComputedStyle(el).position==="fixed")continue;
      if(r.left < -1||r.right>innerWidth+1||el.scrollWidth>el.clientWidth+1&&el.clientWidth&&getComputedStyle(el).overflowX==="visible"){
        issues.push(el.tagName+"."+String(el.className).split(" ")[0]+" "+el.scrollWidth+"/"+el.clientWidth);
      }
    }
    for(const el of document.querySelectorAll(".card .head b,.card .keys,.card .figure,.card .minutes")){
      const p=el.closest(".card").getBoundingClientRect(),r=el.getBoundingClientRect();
      if(r.left<p.left-1||r.right>p.right+1||r.bottom>p.bottom+1||el.matches("b")&&r.height>24) issues.push("card "+el.className);
    }
    const timer=document.querySelector("#w-timer");
    if(timer && (!timer.closest(".card").querySelector(".minutes,.keys")||timer.querySelector("b").scrollWidth>timer.querySelector("b").clientWidth+1))issues.push("timer");
    return [root.innerText.length,document.querySelectorAll(".card").length,[...new Set(issues)].slice(0,6),failures.slice(0,2)];
  }
  const errors=[];
  for(const [page,sizes] of Object.entries(widths)){
    await open("slide/"+page,sizes[0],page==="today"?"#w-timer":"header");
    if(!await run("!!document.querySelector('header')"))throw Error(await run("document.body.innerHTML.slice(-320)"));
    for(const width of sizes){
      await size(width);
      const [len,count,bad,errorsOnPage]=await run("("+measure+")()");
      if(!len||bad.length||errorsOnPage.length||page==="today"&&!count)errors.push([page,width,len,count,bad,errorsOnPage,await run('document.body.innerText.slice(0,60)')]);
    }
  }
  await open("slide/today?running",384,"#w-timer");
  await run('document.documentElement.dataset.sheet="left"');
  assert(await run('!!document.querySelector("[role=timer]")'),"active timer missing");
  for (const width of [384,432,640,390,505]) {
    await size(width);
    const [len,count,bad,fail]=await run("("+measure+")()");
    if(!len||!count||bad.length||fail.length) errors.push(["left",width,len,count,bad,fail]);
  }
  await open("slide/today?floating",384,"#w-timer");
  for (const width of widths.today) {
    await size(width);
    const [len,count,bad,fail]=await run("("+measure+")()");
    if(!len||!count||bad.length||fail.length) errors.push(["floating",width,len,count,bad,fail]);
  }
  await size(384);
  await run(`(async()=>{
    const {mount}=await import(performance.getEntriesByType("resource").find(e=>e.name.includes("/svelte.js?")).name);
    const {default:List}=await import("/src/today/NoteList.svelte");
    const target=document.createElement("div");
    // Mount this list without the drawer's animated region, as a standalone component.
    const host=document.createElement("div");
    document.body.replaceChildren(host);
    document.documentElement.removeAttribute("data-sheet");
    document.documentElement.removeAttribute("data-page");
    const style=document.createElement("style");
    style.textContent="html,body{clip-path:none!important;pointer-events:auto!important;opacity:1!important;visibility:visible!important}";
    document.head.append(style);
    host.append(target);
    target.style.cssText="display:flex;position:fixed;inset:60px 30px;z-index:500;pointer-events:auto;background:#202020";
    const notes=Array.from({length:40},(_,i)=>({id:String(i),updatedAt:new Date().toISOString(),text:"긴 메모".repeat(70)+"\\n"+"본문".repeat(120)}));
    mount(List,{target,props:{notes}});
  })()`);
  await wait(300);
  const memo=await run(`(()=>{
    const rows=[...document.querySelectorAll("[data-note-row]")],list=rows[0]?.closest(".scroll");
    return [rows.length,Math.min(...rows.map(r=>r.offsetHeight)),list?.scrollHeight>list?.clientHeight,
      rows.every(r=>getComputedStyle(r.querySelector(".actions")).clipPath.includes("74px")),list?.scrollWidth<=list?.clientWidth+1];
  })()`);
  const position=await run('document.querySelector("[data-note-row] .entry").getBoundingClientRect().toJSON()');
  const x=position.x+160,y=position.y+20;
  assert(await run("!!document.elementFromPoint("+x+","+y+")?.closest('[data-note-row] .entry')"));
  await send("Input.dispatchMouseEvent",{type:"mouseMoved",x,y});
  for(const [type,delta] of [["mousePressed",0],["mouseMoved",15],["mouseMoved",74],["mouseReleased",74]]) {
    await send("Input.dispatchMouseEvent",{type,x:x-delta,y,button:"left",buttons:type==="mouseReleased"?0:1,clickCount:1});
  }
  await wait(300);
  const swipe=await run('(()=>{const a=document.querySelector("[data-note-row] .actions");return [a.inert,getComputedStyle(a).clipPath,getComputedStyle(a.nextElementSibling).transform]})()');
  console.log("swipe",swipe);
  assert(!swipe[0]&&swipe[1].endsWith("0px)")&&swipe[2].includes("-74"),JSON.stringify(swipe));
  console.log("memo",memo);
  if(memo[0]!==40||memo[1]<44||memo.slice(2).includes(false))errors.push(["memo",memo]);
  for(const width of [500,140]){
    await open("shelf",width,".calendar");
    const result=await run('[document.querySelectorAll(".calendar").length,document.querySelectorAll(".days>span").length,document.querySelectorAll(".date b").length,failures.map(s=>s.slice(0,95)).slice(0,1)]');
    await run('document.querySelector(".calendar")?.click()');
    await wait(60);
    if(await run("openedTile")!=="calendar")errors.push(["open",width]);
    console.log("calendar",width,result);
    if(result[3].length||result[0]!==1||result[1]!== (width===500?7:0)||result[2]!==Number(width===140)) errors.push(["calendar",width]);
  }
  assert.deepEqual(errors, []);
  console.log("21 drawer sizes, 5 active timer sizes and 3 floating sizes: zero overflow");
} finally {
  if(ws?.readyState===1){ws.send(JSON.stringify({id:99999,method:"Browser.close"}));ws.close();}
  else edge.kill();
  await server.close();
  await wait(450);
  rmSync(profile,{recursive:true,force:true,maxRetries:5});
}
