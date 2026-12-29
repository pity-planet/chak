//! A phone in use: its pictures come out here, and fingers, keys and what was copied go in. Everything runs through one open
//! way, on the thread that asks for it, which also draws.

use crate::link::Way;
use crate::pair::Keys;
use idevice::services::core_device::hid::{
    ButtonState, IndigoHidClient, KeyboardUsage, MainKeyboardService, TouchscreenContact, UniversalHidServiceClient,
};
use idevice::services::core_device::{DataInclusionPolicy, PasteboardServiceClient, GENERAL_PASTEBOARD, UTI_PNG};
use idevice::ReadWrite;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

type Stream = Box<dyn ReadWrite>;
type Fault = String;

/// A finger on the glass: which one, and where as a share of it. `down` is false once, when it leaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finger {
    pub id: u8,
    pub x: f64,
    pub y: f64,
    pub down: bool,
}
#[derive(Debug)]
pub enum Give {
    /// All fingers of one moment.
    Touch(Vec<Finger>),
    /// All keys that are held, as a keyboard tells them: the ones that go with others, nothing, and up to six.
    Keys([u8; 8]),
    /// A button of the phone itself, by the page and the number that the standard has for it.
    Button(u16, u16, bool),
    /// Becomes what was copied on the phone. Says whether it did.
    Put(Copied, Sender<bool>),
    /// What was copied there since this app has looked last.
    Take(Sender<Option<Copied>>),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Copied {
    Text(String),
    /// As PNG, or as the phone has it.
    Picture(Vec<u8>),
}
pub enum Got<'a> {
    /// It can be used; which one it is, as Apple counts them.
    Open(String),
    /// Whole, as HEVC with its marks.
    Picture(&'a [u8]),
    /// Nothing has changed for a moment.
    Quiet,
}

/// Until the phone goes away or `got` says that it is enough.
pub fn live(
    keys: &Keys,
    dir: &Path,
    mut from: UnboundedReceiver<Give>,
    mut got: impl FnMut(Got) -> bool,
) -> Result<(), Fault> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let rt = rt.map_err(|e| format!("begin: {e:?}"))?;
    let r = rt.block_on(async {
        let to = crate::link::find(keys, Duration::from_secs(10)).await.ok_or("the phone does not show itself")?;
        let mut way = Way::ready(keys, to, dir).await?;
        let mut screen = way.screen().await?;
        let (touch, touches) = unbounded_channel();
        let (board, boards) = unbounded_channel();
        let (hid, pad) = (way.service().await?, way.service().await?);
        let copy: PasteboardServiceClient<Stream> = way.service().await?;
        let works = [tokio::spawn(hands(hid, pad, touches)), tokio::spawn(copies(copy, boards))];
        let sort = tokio::spawn(async move {
            while let Some(g) = from.recv().await {
                let to: &UnboundedSender<Give> =
                    if matches!(g, Give::Put(..) | Give::Take(_)) { &board } else { &touch };
                if to.send(g).is_err() {
                    break;
                }
            }
        });
        if !got(Got::Open(way.model())) {
            return Ok(());
        }
        let end = loop {
            match screen.next().await {
                Ok(p) => {
                    if !got(p.as_deref().map_or(Got::Quiet, Got::Picture)) {
                        break Ok(());
                    }
                }
                Err(e) => break Err(e),
            }
            if works[0].is_finished() {
                break Err("the hands are gone".into());
            }
        };
        sort.abort();
        // The keyboard is taken away again, so that the phone shows its own.
        let [hands, copies] = works;
        copies.abort();
        let _ = tokio::time::timeout(Duration::from_millis(600), hands).await;
        end
    });
    rt.shutdown_timeout(Duration::from_millis(300));
    r
}

/// What a keyboard says in eight bytes, as the keys that are held.
fn held(k: [u8; 8]) -> Vec<u16> {
    let with = (0..8u16).filter(|b| k[0] & (1 << b) != 0).map(|b| 0xE0 + b);
    with.chain(k[2..].iter().filter(|u| **u > 3).map(|u| u16::from(*u))).collect()
}
fn share(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}
async fn hands(
    mut hid: UniversalHidServiceClient<Stream>,
    mut pad: IndigoHidClient<Stream>,
    mut from: UnboundedReceiver<Give>,
) {
    let mut keyboard: Option<MainKeyboardService> = None;
    while let Some(g) = from.recv().await {
        let r = match g {
            Give::Touch(all) => {
                let all: Vec<_> = all
                    .iter()
                    .map(|f| TouchscreenContact { identity: f.id, touching: f.down, x: share(f.x), y: share(f.y) })
                    .collect();
                hid.send_multitouch(&all, None).await.map_err(|e| format!("touch: {e:?}"))
            }
            Give::Keys(k) => {
                if keyboard.is_none() {
                    match hid.create_main_keyboard().await {
                        Ok(k) => keyboard = Some(k),
                        Err(e) => eprintln!("near: keyboard: {e:?}"),
                    }
                }
                let Some(board) = keyboard.as_mut() else { continue };
                let all: Vec<_> = held(k).into_iter().filter_map(|u| KeyboardUsage::new(u).ok()).collect();
                hid.set_main_keyboard_usages(board, all).await.map_err(|e| format!("keys: {e:?}"))
            }
            Give::Button(page, code, down) => {
                let state = if down { ButtonState::Down } else { ButtonState::Up };
                pad.send_button(page.into(), code.into(), state).await.map_err(|e| format!("button: {e:?}"))
            }
            Give::Put(..) | Give::Take(_) => Ok(()),
        };
        if let Err(e) = r {
            eprintln!("near: {e}");
            return;
        }
    }
    if let Some(mut k) = keyboard {
        let _ = hid.remove_main_keyboard(&mut k).await;
    }
}
async fn copies(mut board: PasteboardServiceClient<Stream>, mut from: UnboundedReceiver<Give>) {
    async fn count(b: &mut PasteboardServiceClient<Stream>) -> Option<i64> {
        let look = b.get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllPromised);
        tokio::time::timeout(Duration::from_secs(4), look).await.ok()?.ok()?.change_count
    }
    // What was copied before this began stays there.
    let mut known = count(&mut board).await;
    while let Some(g) = from.recv().await {
        match g {
            Give::Put(what, done) => {
                let r = match &what {
                    Copied::Text(t) => board.set_text(t, GENERAL_PASTEBOARD).await,
                    Copied::Picture(p) => board.set_image(p, UTI_PNG, GENERAL_PASTEBOARD).await,
                };
                if let Err(e) = &r {
                    eprintln!("near: copy: {e:?}");
                }
                let _ = done.send(r.is_ok());
                known = count(&mut board).await;
            }
            Give::Take(to) => {
                let now = count(&mut board).await;
                if now.is_some() && now == known {
                    let _ = to.send(None);
                    continue;
                }
                let all = board.get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllResolved).await;
                let what = all
                    .ok()
                    .and_then(|s| s.text().map(Copied::Text).or_else(|| s.image().map(|(_, b)| Copied::Picture(b))));
                known = now;
                let _ = to.send(what);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_report_becomes_the_keys_that_are_held() {
        // Command and V, and Shift at the right side alone.
        assert_eq!(held([8, 0, 0x19, 0, 0, 0, 0, 0]), [0xE3, 0x19]);
        assert_eq!(held([0x20, 0, 0, 0, 0, 0, 0, 0]), [0xE5]);
        assert!(held([0; 8]).is_empty());
        assert_eq!((share(-1.0), share(0.5), share(2.0)), (0, 32768, 65535));
    }
}
