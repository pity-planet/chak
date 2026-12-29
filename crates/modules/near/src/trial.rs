//! For whoever looks what a phone can do: small steps, one after the other, told on the command line.

use crate::link::{find, Way};
use crate::pair::Keys;
use idevice::services::core_device::hid::*;
use idevice::services::core_device::CoreDeviceServiceClient;
use idevice::ReadWrite;
use std::path::Path;
use std::time::{Duration, Instant};

type Stream = Box<dyn ReadWrite>;
struct Info(CoreDeviceServiceClient<Stream>);
impl idevice::RsdService for Info {
    fn rsd_service_name() -> std::borrow::Cow<'static, str> {
        "com.apple.coredevice.deviceinfo".into()
    }
    async fn from_stream(stream: Stream) -> Result<Self, idevice::IdeviceError> {
        Ok(Self(CoreDeviceServiceClient::new(stream).await?))
    }
}
/// On a thread with more room than the first one of a program has on Windows.
pub fn run(keys: &Keys, dir: &Path, steps: &[String]) {
    std::thread::scope(|s| {
        let _ = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || go(keys, dir, steps));
    });
}
fn go(keys: &Keys, dir: &Path, steps: &[String]) {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return };
    let r: Result<(), String> = rt.block_on(async {
        let to = find(keys, Duration::from_secs(10)).await.ok_or("not found")?;
        let mut way = Way::ready(keys, to, dir).await?;
        let mut pad: IndigoHidClient<Stream> = way.service().await?;
        let mut hid: UniversalHidServiceClient<Stream> = way.service().await?;
        let mut info: Info = way.service().await?;
        for s in steps {
            let w: Vec<&str> = s.split(':').collect();
            let n = |i: usize| w.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            match w[0] {
                "features" => way.features().iter().for_each(|f| println!("{f}")),
                "wait" => tokio::time::sleep(Duration::from_millis(n(1) as u64)).await,
                "button" => {
                    for state in [ButtonState::Down, ButtonState::Up] {
                        pad.send_button(n(1) as u64, n(2) as u64, state).await.map_err(|e| format!("{e:?}"))?;
                        tokio::time::sleep(Duration::from_millis(60)).await;
                    }
                }
                "edge" => {
                    let edge = match w[1] {
                        "top" => DigitizerEdge::Top,
                        "bottom" => DigitizerEdge::Bottom,
                        "left" => DigitizerEdge::Left,
                        "right" => DigitizerEdge::Right,
                        _ => DigitizerEdge::None,
                    };
                    let (a, b) = ((n(2), n(3)), (n(4), n(5)));
                    for i in 0..=14 {
                        let k = f64::from(i) / 14.0;
                        let p = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
                        let kind = if i == 0 { DigitizerEventType::Start } else { DigitizerEventType::Position };
                        pad.send_digitizer(p, None, kind, edge, DigitizerTarget::MainScreen)
                            .await
                            .map_err(|e| format!("{e:?}"))?;
                        tokio::time::sleep(Duration::from_millis(14)).await;
                    }
                    pad.send_digitizer(b, None, DigitizerEventType::End, edge, DigitizerTarget::MainScreen)
                        .await
                        .map_err(|e| format!("{e:?}"))?;
                }
                "swipe" => {
                    let v = |i: usize| (n(i) * 65535.0) as u16;
                    hid.drag(v(1), v(2), v(3), v(4), 14, 12).await.map_err(|e| format!("{e:?}"))?;
                }
                "hold" => {
                    let e = |e| format!("{e:?}");
                    pad.send_button(n(1) as u64, n(2) as u64, ButtonState::Down).await.map_err(e)?;
                    tokio::time::sleep(Duration::from_millis(n(3) as u64)).await;
                    pad.send_button(n(1) as u64, n(2) as u64, ButtonState::Up).await.map_err(e)?;
                }
                "displays" => {
                    let r = info.0.invoke(format!("com.apple.coredevice.feature.{}", w[1]), None).await;
                    let r = r.map(|v| format!("{v:?}")).unwrap_or_else(|e| format!("{e:?}"));
                    println!("{}", r.chars().take(3000).collect::<String>());
                }
                "pictures" => {
                    let mut screen = way.screen_of(if w.len() > 2 { n(2) as i64 } else { 1 }).await?;
                    let (began, mut many) = (Instant::now(), 0);
                    while began.elapsed() < Duration::from_millis(n(1) as u64) {
                        match screen.next().await {
                            Ok(p) => many += i32::from(p.is_some()),
                            Err(e) => {
                                screen.stop().await;
                                return Err(e);
                            }
                        }
                    }
                    let t = Instant::now();
                    let ok = screen.stop().await;
                    println!("{many} pictures, stop confirmed: {ok} after {} ms", t.elapsed().as_millis());
                }
                // What the phone says about its own sending: "status", "support" or "stop".
                "status" | "support" | "stop" => {
                    let mut c = way.display().await?;
                    let began = Instant::now();
                    let r = match w[0] {
                        "status" => {
                            tokio::time::timeout(Duration::from_secs(8), c.get_media_stream_server_status()).await
                        }
                        "support" => tokio::time::timeout(Duration::from_secs(8), c.get_media_support_info()).await,
                        _ => tokio::time::timeout(Duration::from_secs(8), c.stop_media_stream()).await,
                    };
                    let r = match r {
                        Err(_) => "no answer in 8 s".to_owned(),
                        Ok(Err(e)) => format!("refused: {e:?}"),
                        Ok(Ok(v)) => format!("{v:?}"),
                    };
                    println!(
                        "{} after {} ms: {}",
                        w[0],
                        began.elapsed().as_millis(),
                        r.chars().take(3500).collect::<String>()
                    );
                }
                _ => println!("? {s}"),
            }
        }
        Ok(())
    });
    if let Err(e) = r {
        println!("near: {e}");
    }
}
