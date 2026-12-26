export function load<T>(key:string, fallback:T):T{
  try{return JSON.parse(localStorage.getItem('games.'+key)??'null')??fallback}catch{return fallback}
}
export function save(key:string, value:unknown){
  try{localStorage.setItem('games.'+key, JSON.stringify(value))}catch{/* Storage may be disabled. */}
}
export function arrows(e:KeyboardEvent){
  if(!e.key.startsWith('Arrow')||!(e.target instanceof HTMLButtonElement)||e.defaultPrevented)return
  const buttons=Array.from((e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>('button:enabled'))
  const i=buttons.indexOf(e.target)
  const cols=Number(e.target.dataset.cols??1)
  e.preventDefault()
  buttons[(i+buttons.length+({ArrowLeft:-1, ArrowRight:1, ArrowUp:-cols, ArrowDown:cols}[e.key]??0))%buttons.length]?.focus()
}
export function keyboard(node:HTMLElement){
  node.addEventListener('keydown', arrows)
  return ()=>node.removeEventListener('keydown', arrows)
}

// The caller owns the lifetime of this loop via a Svelte effect.
export function frames(active:boolean, tick:FrameRequestCallback){
  let id=0
  function next(time:number){
    if(!active)return
    tick(time)
    if(active)id=requestAnimationFrame(next)
  }
  if(active)id=requestAnimationFrame(next)
  return ()=>{
    if(active)cancelAnimationFrame(id)
    active=false
  }
}
