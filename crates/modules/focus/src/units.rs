use super::*;
#[derive(Debug, Clone, Copy)]
pub struct Unit {
    pub id: &'static str,
    pub name: &'static str,
    pub symbol: &'static str,
    pub kind: &'static str,
    scale: f64,
}
macro_rules! units{($( $kind:literal => [$(($id:literal,$name:literal,$symbol:literal,$scale:expr)),*]),*)=>{static UNITS:&[Unit]=&[$($(Unit{id:$id,name:$name,symbol:$symbol,kind:$kind,scale:$scale},)*)*];}}
units! {
"길이"=>[("mm","밀리미터","mm",0.001),("cm","센티미터","cm",0.01),("m","미터","m",1.),("km","킬로미터","km",1000.),("in","인치","in",0.0254),("ft","피트","ft",0.3048),("yd","야드","yd",0.9144),("mi","마일","mi",1609.344),("자","자","자",10./33.)],
"무게"=>[("mg","밀리그램","mg",0.001),("g","그램","g",1.),("kg","킬로그램","kg",1000.),("t","톤","t",1e6),("oz","온스","oz",28.349523125),("lb","파운드","lb",453.59237),("근","근","근",600.),("돈","돈","돈",3.75)],
"넓이"=>[("m2","제곱미터","m²",1.),("평","평","평",400./121.),("ha","헥타르","ha",10000.),("acre","에이커","ac",4046.8564224)],
"부피"=>[("ml","밀리리터","mL",1.),("l","리터","L",1000.),("cup_us","미국 컵","cup",236.5882365),("gal_us","미국 갤런","gal",3785.411784),("홉","홉","홉",180.3906837),("되","되","되",1803.906837)],
"온도"=>[("C","섭씨","°C",1.),("F","화씨","°F",5./9.),("K","켈빈","K",1.)],
"시간"=>[("ms","밀리초","ms",0.001),("s","초","s",1.),("min","분","min",60.),("h","시간","h",3600.),("day","일","일",86400.),("week","주","주",604800.)],
"속도"=>[("m/s","초속 미터","m/s",1.),("km/h","시속 킬로미터","km/h",1./3.6),("mph","시속 마일","mph",0.44704),("kn","노트","kn",1852./3600.)],
"데이터"=>[("B","바이트","B",1.),("KB","킬로바이트","KB",1e3),("MB","메가바이트","MB",1e6),("GB","기가바이트","GB",1e9),("TB","테라바이트","TB",1e12),("KiB","키비바이트","KiB",1024.),("MiB","메비바이트","MiB",1048576.),("GiB","기비바이트","GiB",1073741824.),("TiB","테비바이트","TiB",1099511627776.)]}
pub fn list() -> &'static [Unit] {
    UNITS
}
fn unit(s: &str) -> AppResult<&'static Unit> {
    UNITS.iter().find(|u| [u.id, u.name, u.symbol].contains(&s)).ok_or_else(invalid)
}
pub fn convert(value: f64, from: &str, to: &str) -> AppResult<f64> {
    let (a, b) = (unit(from)?, unit(to)?);
    if a.kind != b.kind {
        return Err(invalid());
    }
    let zero = |u: &Unit| match u.id {
        "C" => -273.15,
        "F" => -459.67,
        _ => 0.,
    };
    if a.kind == "온도" && value < zero(a) {
        return Err(invalid());
    }
    finite((value - zero(a)) * (a.scale / b.scale) + zero(b))
}
pub fn parse(s: &str) -> AppResult<(f64, &'static str, &'static str)> {
    let s = s.trim();
    let (n, units) =
        s.split_at(s.find(|c: char| !c.is_ascii_digit() && !matches!(c, '+' | '-' | '.')).ok_or_else(invalid)?);
    let value = n.parse().map_err(|_| invalid())?;
    let parts = units.split_whitespace().collect::<Vec<_>>();
    let (a, b) = match parts.as_slice() {
        [a, b] | [a, "in", b] => (unit(a)?, unit(b)?),
        _ => return Err(invalid()),
    };
    convert(value, a.id, b.id)?;
    Ok((value, a.id, b.id))
}
