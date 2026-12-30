use super::*;
use ol_share::desk::{snap,Desk,Screen};
use ol_platform_windows::{displays,push::Seam};
use std::collections::BTreeMap;

#[derive(Clone,PartialEq,serde::Serialize)]
pub struct Group {
 pub desk:Desk,pub x:i32,pub y:i32,pub known:bool
}
pub type Board=BTreeMap<String,Group>;

pub fn here()->Vec<Screen>{
 let mut screens=Vec::new();
 for d in displays::list().unwrap_or_default().into_iter().take(32){
 let r=d.frame;
 let dpi=(d.scale*96.).round().max(1.) as i32;
 let mm=|v:f64|(v*254./f64::from(dpi)).round() as i32;
 let mut a=Screen{x:mm(r.x),y:mm(r.y),w:mm(r.w).max(1),h:mm(r.h).max(1),px:r.x as i32,py:r.y as i32,width:r.w as i32,height:r.h as i32,dpi};
 if !screens.is_empty(){
 let Some((x,y))=snap(&screens,std::slice::from_ref(&a),0,0)else{continue};
 a=a.shift(x,y);
 }
 screens.push(a);
 }
 screens
}
pub fn seams(local:&[Screen],g:&Group)->Vec<(Seam,u16,Screen,Screen)>{
 let mut seams=Vec::new();
 for a in local{
 for (i,b) in g.desk.screens.iter().enumerate(){
 let dest=b.shift(g.x,g.y);
 for side in 1..=4{
 if let Some((start,end))=a.interval(&dest,side){
 seams.push((Seam{side,origin:(a.px,a.py),start,end},i as u16,a.clone(),dest.clone()));
 }
 }
 }}
 seams
}
impl Shares {
 pub fn position(&self,p:&Peer,x:i32,y:i32)->AppResult<()>{
 if x.unsigned_abs()>500000 || y.unsigned_abs()>500000{return Err(AppError::invalid("?? ??? ?? ???."))}
 self.app.store().set_setting(&format!("desk.{}",p.id),&format!("{x},{y}"))?;
 self.changed();
 Ok(())
 }
 pub fn board(&self)->Board{
 let screens=here();
 let mut fixed=screens.clone();
 let mut board=Board::new();
 board.insert(String::new(),Group{desk:Desk{screens,pointer:true,keyboard:true,clipboard:true,files:true},x:0,y:0,known:true});
 let Ok(s)=self.running() else{return board};
 let linked=s.status().linked;
 let cache=lock(&self.desks);
 let mut peers=self.peers();
 peers.sort_by_key(|p|self.app.store().setting(&format!("desk.{}",p.id)).ok().flatten().is_none());
 for p in peers.into_iter().filter(|p|linked.contains(&p.id)){
 let known=cache.contains_key(&p.id);
 let desk=cache.get(&p.id).cloned().unwrap_or_else(||Desk{screens:vec![Screen{w:5080,h:2858,width:1920,height:1080,dpi:96,..Default::default()}],files:true,clipboard:p.clipboard,..Default::default()});
 let saved=self.app.store().setting(&format!("desk.{}",p.id)).ok().flatten().and_then(|v|{
 let (x,y)=v.split_once(',')?;
 Some((x.parse::<i32>().ok()?,y.parse::<i32>().ok()?))
 });
 let preferred=match p.side{1=>(-30000,0),2=>(0,-30000),4=>(0,30000),_=>(30000,0)};
 if let Some((x,y))=snap(&fixed,&desk.screens,saved.unwrap_or(preferred).0,saved.unwrap_or(preferred).1){
 fixed.extend(desk.screens.iter().map(|a|a.shift(x,y)));
 board.insert(p.id,Group{desk,x,y,known});
 }
 }
 board
 }
 pub fn survey(&self,s:&Share){
 let mut next=BTreeMap::new();
 for id in s.status().linked{
 if let Ok(d)=s.desk(&id,None){next.insert(id,d);}
 }
 let mut cache=lock(&self.desks);
 let screens=here();
 if *cache!=next || *lock(&self.monitors)!=screens{
 *cache=next;
 *lock(&self.monitors)=screens;
 drop(cache);
 self.changed();
 }
 }
}
