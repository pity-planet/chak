import { rolldown } from "rolldown";
import { compile } from "svelte/compiler";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { resolve, join } from "node:path";
import { spawn, execFile } from "node:child_process";
import { pathToFileURL } from "node:url";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { inflateSync } from "node:zlib";

// Windows only. A separate temporary profile and a single component fixture.
const dir = resolve(mkdtempSync(".ambient-scene-"));
const edge = process.env["ProgramFiles(x86)"] + "/Microsoft/Edge/Application/msedge.exe";
const entry = `
  import { mount, unmount, flushSync } from "svelte";
  import { writable, fromStore } from "svelte/store";
  import Tune from "./src/look/Tune.svelte";
  let mounted, timer;
  window.scene = (scene, ground, swatch, framing = "medium", playing = false) => {
    clearInterval(timer);
    if (mounted) unmount(mounted);
    const s = { prefs: {scene,ground,swatch,words:"large",sound:false,framing,detail:"fine"},cover:null,
      track:{state:playing ? "playing" : "paused",title:"Album",artist:"Player",position:12,seconds:180},
      slots:[{id:1,place:0,cover:null},{id:2,place:-1,cover:null}] };
    const store = writable(12), position = fromStore(store);
    const old = writable(s), state = fromStore(old);
    const props = { get s(){return state.current}, desktop:true, active:true, get position(){ return position.current } };
    window.moveToSlot = (now, pending) => {
      old.set({...s,slots:[0,1,2].slice(0, pending ? now+1 : 3).map(id=>({id,place:id-now,cover:null}))});
      flushSync();
      return [...document.querySelectorAll(".card:not([data-fill])")].map(c => [Number(c.style.getPropertyValue("--n")),Number(c.style.zIndex)]);
    };
    if(playing) timer=setInterval(()=>store.update(v=>v+1),1000);
    mounted = mount(Tune, {target:document.body, props});
    flushSync();

    const box = sel => document.querySelector(sel)?.getBoundingClientRect();
    const root=document.querySelector(".tune"), style=getComputedStyle(root);
    const card=box('.card[data-place="0"]'), total=box(".total"), wheel=box(".wheel");
    return { color:getComputedStyle(document.querySelector(".names b")).color, bg:style.backgroundColor,
      needle:wheel && getComputedStyle(document.querySelector(".wheel i")).backgroundColor,
      ok: !card || card.bottom <= wheel.top && total.top >= card.bottom &&
        [...document.querySelectorAll(".card")].every(c => {
          const r = c.getBoundingClientRect();
          return r.left >= 0 && r.right <= innerWidth;
        }),
      blend:getComputedStyle(document.querySelector(".names")).mixBlendMode,
      size:card?.height/innerHeight, time:document.querySelector(".clock")?.innerText };
  };
`;

function pixel(png) {
  const buf = Buffer.from(png, "base64");
  const parts = [];
  for (let at = 8; at < buf.length;) {
    const len = buf.readUInt32BE(at);
    if (buf.toString("ascii",at+4,at+8) === "IDAT") parts.push(buf.subarray(at+8, at+8+len));
    at += len + 12;
  }
  return [...inflateSync(Buffer.concat(parts)).subarray(1,4)];
}

let proc;
try {
  const bundle = await rolldown({input:"example",resolve:{conditionNames:["svelte","browser","import","default"]},
    plugins:[{
      name:"tune-test",
      resolveId(id){ if(id==="example")return resolve("test-entry.js"); },
      load(id){ if(id.endsWith("test-entry.js"))return entry; },
      transform(code,id) {
        if(!id.endsWith(".svelte"))return;
        return {code:compile(code,{filename:id,css:"injected"}).js.code, moduleType:"js"};
      }
    }]});
  const {output} = await bundle.generate({format:"iife"});
  await bundle.close();
  const file = join(dir,"test.html");
  writeFileSync(file,'<!doctype html><style>body{margin:0;width:100vw;height:100vh}</style><body><script>'+output[0].code.replaceAll("</script","<\\/script")+'</script>');
  proc=spawn(edge,["--headless=new","--no-first-run","--no-default-browser-check","--disable-background-networking","--remote-debugging-pipe","--user-data-dir="+dir,"about:blank"],{windowsHide:true,stdio:["ignore","ignore","ignore","pipe","pipe"]});
  let id=0,rest="",sessionId;
  const awaiting=new Map();
  proc.stdio[4].setEncoding("utf8").on("data", chunk=>{
    const msgs=(rest+chunk).split("\0");rest=msgs.pop();
    for(const msg of msgs){
      const e=JSON.parse(msg);
      if(e.id)awaiting.get(e.id)?.(e);
      if(e.method==="Runtime.exceptionThrown") console.error(e.params.exceptionDetails.exception?.description?.slice(0,210));
    }
  });
  function send(method,params={},sid=sessionId) {
    return new Promise((yes,no)=>{
      const n=++id;
      const timeout=setTimeout(()=>no(Error(method)),8000);
      awaiting.set(n,e=>{clearTimeout(timeout);awaiting.delete(n);e.error?no(Error(e.error.message)):yes(e.result)});
      proc.stdio[3].write(JSON.stringify({method,params,id:n,sessionId:sid||undefined})+"\0");
    });
  }
  const {targetId}=await send("Target.createTarget",{url:"about:blank"});
  ({sessionId}=await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride",{width:1440,height:900,deviceScaleFactor:1,mobile:false});
  await send("Page.navigate",{url:pathToFileURL(file).href});
  await wait(520);
  async function evaluate(expression){
    const r=await send("Runtime.evaluate",{expression,returnByValue:true});
    if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description);
    return r.result.value;
  }
  let count=0;
  const scenes=["glass","color","cards","pixels"];
  for(const scene of scenes) for(const [ground,hex] of [["dark","000000"],["light","ffffff"],["color","4189d4"]]){
    const out=await evaluate('scene("'+scene+'","'+ground+'","#'+hex+'")');
    await wait(75);
    const {data}=await send("Page.captureScreenshot",{format:"png",clip:{x:2,y:2,width:1,height:1,scale:1}});
    const got=pixel(data);
    if (scene !== "glass") assert.equal(Buffer.from(got).toString("hex"),hex,scene+" "+ground);
    assert.equal(out.blend,"difference");
    if(scene==="cards"){
      const pixels=await evaluate(`(() => {
        const head=document.querySelector(".names"), title=head.querySelector("b");
        const style=getComputedStyle(head);
        return [getComputedStyle(title).color,style.backgroundColor,style.textShadow,document.querySelectorAll(".card").length];
      })()`);
      assert.deepEqual(pixels,["rgb(255, 255, 255)","rgba(0, 0, 0, 0)","none",5]);
    }
    if(scene==="cards") assert.equal(out.needle,"rgb(255, 106, 0)");
    count++;
  }
  console.log(count+" scenes, title blending and needles passed");
  for(const framing of ["wide","medium","close","larger","full"]){
    const out=await evaluate('scene("cards","light",null,"'+framing+'")');
    assert.ok(out.ok,framing+" overlap "+JSON.stringify(out));
    if(framing==="full")assert.ok(Math.abs(out.size-Math.min(.70,.43*1440/900))<.005);
  }
  console.log("5 sizes passed");
  await send("Performance.enable");
  await evaluate('scene("cards","dark",null)');
  for(const [now, slots] of [[0,[[0,10]]],[1,[[-1,9],[0,10]]],[2,[[-2,8],[-1,9],[0,10]]],[1,[[-1,9],[0,10],[1,9]]]]){
    assert.deepEqual(await evaluate('moveToSlot('+now+','+(slots.length<3)+')'),slots);
  }
  console.log("cards in DOM and stacking passed");
  await evaluate('scene("cards","dark",null,"medium",true)');
  await wait(1050);
  const sample=async()=>Object.fromEntries((await send("Performance.getMetrics")).metrics.map(m=>[m.name,m.value]));
  const processes=async()=> (await send("SystemInfo.getProcessInfo",{},'')).processInfo;
  const gpu=async()=> (await processes()).find(p=>p.type==="GPU");
  const usage = pid => new Promise(done=>{
    if(!pid) return done("missing GPU process");
    const script = "1..4 | ForEach-Object { Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -Filter \"Name LIKE 'pid_"+pid+"[_]%'\" -ErrorAction Stop | Where-Object { $_.Name -match 'engtype_3D' } | Measure-Object -Property UtilizationPercentage -Maximum | Select-Object -ExpandProperty Maximum; Start-Sleep -Milliseconds 650 }";
    execFile("powershell.exe",["-NoProfile","-Command",script],{windowsHide:true,timeout:7500},(err,out)=>{
      const samples=out.trim().split(/\s+/).map(Number);
      done(err || !out.trim() ? "unavailable" : samples.reduce((a,b)=>a+b,0)/samples.length);
    });
  });
  const g0=await gpu();
  const gpuUse=usage(g0?.id);
  const angle = () => evaluate('document.querySelector(".wheel svg").style.transform');
  const a0=await angle();
  const start=await sample();
  await wait(5000);
  const end=await sample();
  const g1=await gpu();
  assert.notEqual(await angle(),a0);
  console.log("wheel",a0,"to",await angle());
  console.log("GPU 3D %", await gpuUse, "GPU process CPU seconds",g1?.cpuTime-g0?.cpuTime);
  console.log("5s CPU task % of one core",((end.TaskDuration-start.TaskDuration)/(end.Timestamp-start.Timestamp)*100).toFixed(2),"layouts",end.LayoutCount-start.LayoutCount);
} finally {
  if(proc){
    proc.stdio[3].write(JSON.stringify({id:9999,method:"Browser.close"})+"\0");
    await Promise.race([new Promise(done=>proc.once("exit",done)),wait(1500)]);
  }
  rmSync(dir,{recursive:true,force:true,maxRetries:3});
}
