//! Tries the link by hand: `near <index> <own address> <folder> <seconds> [file to give]`. Takes everything that comes.
use ol_drop::{hello, link, send, serve};
use std::net::{Ipv6Addr, SocketAddrV6, TcpListener};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [index, own, into, secs, rest @ ..] = &a[..] else { return Err("index, address, folder, seconds".into()) };
    let way = link::Way { index: index.parse().map_err(|_| "index")?, own: own.parse().map_err(|_| "address")? };
    let l = TcpListener::bind(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 8771, 0, 0)).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let ask = Arc::new(move |o: &ol_drop::Offer| {
        println!("{:.1} asked: {} files, {} links", t.elapsed().as_secs_f32(), o.files.len(), o.links.len());
        true
    });
    let came = Arc::new(move |r: Result<Vec<std::path::PathBuf>, String>| match r {
        Ok(all) => {
            for p in all {
                println!("{:.1} came: {} bytes", t.elapsed().as_secs_f32(), p.metadata().map_or(0, |m| m.len()));
            }
        }
        Err(e) => println!("{:.1} did not come: {e}", t.elapsed().as_secs_f32()),
    });
    serve(l, "Chak", into.as_ref(), ask, came)?;
    let n = link::Near::new(way, "c4a50c4a5001", Some(8771))?;
    n.look(true);
    println!("on the link");
    let (mut known, mut given) = (Vec::new(), rest.is_empty());
    while t.elapsed() < Duration::from_secs(secs.parse().map_err(|_| "seconds")?) {
        std::thread::sleep(Duration::from_millis(300));
        for to in n.there() {
            if known.contains(&to) {
                continue;
            }
            let who = hello(to);
            println!(
                "{:.1} somebody at port {}: {}",
                t.elapsed().as_secs_f32(),
                to.port(),
                who.as_ref().map_or_else(Clone::clone, |_| "has a name".into())
            );
            if who.is_ok() {
                known.push(to);
                if !std::mem::replace(&mut given, true) {
                    let went = send(to, "Chak", &[rest[0].clone().into()]);
                    println!("{:.1} given: {went:?}", t.elapsed().as_secs_f32());
                }
            }
        }
    }
    Ok(())
}
