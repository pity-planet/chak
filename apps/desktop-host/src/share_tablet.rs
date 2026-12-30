//! Tablet pairing and input are opt-in for this run, independent of the phone.
use super::*;
use ol_near::{cable,live,pair::Keys};
use ol_platform_windows::{drive::{self,To,Told},iphone,push};
use ol_share::desk::{Desk,Screen};

const PAD_KEY:&str="share-tablet";
pub const ID:&str="tablet";
#[derive(Clone)]
pub struct Tablet{
 only:String,model:String,name:String,screen:Screen,copy:bool
}
fn panel(model:&str,portrait:bool)->Screen{
 // Approximate active glass, without the bezel. Unknown models use the common 11-inch class.
 let (w,h,width,height)=match model{
 "iPad8,5"|"iPad8,6"|"iPad8,7"|"iPad8,8"|"iPad8,11"|"iPad8,12"|"iPad13,8"|"iPad13,9"|"iPad13,10"|"iPad13,11"|"iPad14,5"|"iPad14,6"=>(2482,1862,1366,1024),
 "iPad14,1"|"iPad14,2"|"iPad16,1"|"iPad16,2"=>(1772,1156,1133,744),
 "iPad16,5"|"iPad16,6"=>(2640,1980,1376,1032),
 _=>(2300,1600,1194,834),
 };
 let (w,h,width,height)=if portrait{(h,w,height,width)}else{(w,h,width,height)};
 Screen{w,h,width,height,dpi:132,..Default::default()}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options{on:bool,clipboard:bool,portrait:bool}
impl Shares{
 pub fn tablet_set(&self,opt:Options)->AppResult<()>{
 if self.app.demo || !self.wanted(){return Err(gone())}
 if lock(&self.active).as_deref()==Some(ID){drive::stop()}
 lock(&self.pad).take();
 self.changed();
 if !opt.on{return Ok(())}
 let device=iphone::tablet().ok_or_else(||AppError::invalid("Bluetooth? ???? iPad? ? ??? ?????. ?? ??? ?? ? ??? ???."))?;
 if opt.clipboard{
 let mut keys=Keys::new("Chak iPad");
 let paired=cable::tablet(&mut keys,"Chak iPad",Duration::from_secs(40),|_|{}).map_err(|_| AppError::invalid("iPadOS 27 ??? ???? ???? ??? ?????."))?;
 if device.model!=paired.model || device.name.is_empty() || device.name!=paired.name || !keys.paired(){return Err(AppError::invalid("???? Bluetooth? ?? ??? ??? ?????."))}
 crate::data::vault().set(PAD_KEY,&keys.to_bytes())?;
 }
 if !self.wanted(){return Err(gone())}
 *lock(&self.pad)=Some(Tablet{screen:panel(&device.model,opt.portrait),model:device.model,only:device.id,name:device.name,copy:opt.clipboard});
 self.changed();
 Ok(())
 }
 pub fn tablet_group(&self,fixed:&[Screen])->Option<board::Group>{
 let pad=lock(&self.pad).clone()?;
 let desk=Desk{screens:vec![pad.screen],pointer:true,keyboard:true,clipboard:pad.copy,files:false};
 let goal=*lock(&self.pad_at);
 let (x,y)=ol_share::desk::snap(fixed,&desk.screens,goal.0,goal.1)?;
 Some(board::Group{desk,x,y,known:true})
 }
 pub fn tablet_edges(self:&Arc<Self>,layout:&board::Board,sides:&mut Vec<(push::Seam,u8,push::Cross)>){
 let Some(group)=layout.get(ID)else{return};
 for (edge,_,a,b) in board::seams(&layout[""].desk.screens,group){
 let weak=self.me.clone();
 sides.push((edge,110,Arc::new(move |side,along|{
 let Some(me)=weak.upgrade()else{return};
 let Some(entry)=a.map(&b,side,along)else{return};
 std::thread::spawn(move ||{let _=me.drive_tablet(side,entry);});
 })));
 }
 }
 pub fn drive_tablet(self:&Arc<Self>,side:u8,along:u16)->AppResult<()>{
 if self.app.demo || !self.wanted() || self.app.platform.is_locked() || self.running()?.receiving_input(){return Err(gone())}
 let pad=lock(&self.pad).clone().ok_or_else(gone)?;
 let weak=self.me.clone();
 let only=pad.only.clone();
 let live=Arc::new(move ||weak.upgrade().is_some_and(|me|me.wanted() && lock(&me.pad).as_ref().is_some_and(|p|p.only==only)));
 let goal=To::Tablet{only:pad.only.clone(),width:pad.screen.width,height:pad.screen.height,side,along,live};
 {
 let mut active=lock(&self.active);
 if active.is_some() || drive::is_on(){return Err(gone())}
 *active=Some(ID.into());
 }
 let me=self.clone();
 let answer=Arc::new(move|t:Told|{
 if t==Told::Began{
 if pad.copy{let x=me.clone();let model=pad.model.clone();std::thread::spawn(move||x.tablet_copy(&model));}
 }else{
 lock(&me.active).take();
 }
 match t{
 Told::Began=>me.tablet_notice("iPad ?? ? ? Ctrl+Alt+???? ?????"),
 Told::Refused=>me.tablet_notice("Bluetooth ???? ???? ???? ?????. ? PC? Bluetooth LE ?? ?? ??? ????? ?????."),
 Told::Lost=>me.tablet_notice("iPad ??? ?? ? PC? ??????."),
 Told::Ended=>{}
 }
 me.changed();
 });
 if let Err(e)=drive::start(goal,1.,false,answer){lock(&self.active).take();return Err(e)}
 Ok(())
 }
 fn tablet_notice(&self,text:&str){
 crate::alarm::say(&self.handle,crate::alarm::Note{about:crate::alarm::About::Phone,title:"iPad".into(),text:text.into(),buttons:Vec::new(),hold:Some(5.),page:"share",open:None});
 }
 fn tablet_copy(&self,model:&str){
 let Some(keys)=crate::data::vault().get(PAD_KEY).ok().flatten().and_then(|v|Keys::from_bytes(&v))else{return};
 let live=||self.wanted() && !self.app.platform.is_locked() && lock(&self.active).as_deref()==Some(ID) && lock(&self.pad).as_ref().is_some_and(|p|p.copy && p.model==model);
 let count=||self.app.platform.clipboard_count();
 let mut last=count();
 let local=||{
 let now=count();
 if now==last{return None}
 last=now;
 if *lock(&self.own)==now || now.is_none(){return None}
 self.app.platform.clipboard_text().filter(|t|!t.is_empty() && t.len()<=1024*1024 && count()==now)
 };
 let remote=|t:String|{
 let mut own=lock(&self.own);
 if crate::system_commands::copy(t).is_ok(){*own=count()}
 };
 if live::tablet_text(&keys,model,live,local,remote).is_err() && live(){self.tablet_notice("iPad ???? ???? ??? ? ????. Bluetooth ??? ?????.")}
 }
}
#[test]
fn rotate_tablet(){
 let a=panel("iPad14,2",false);
 let b=panel("iPad14,2",true);
 assert_eq!((a.w,a.height),(b.h,b.width));
 assert!(a.w<panel("iPad14,6",false).w);
}
