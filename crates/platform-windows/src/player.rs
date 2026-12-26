use crate::media::{run, Apartment, Result};
use ol_core::{player::*, AppError, AppResult, ErrorCode};
use std::sync::{
    mpsc::{self, Sender},
    Mutex,
};
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
};

fn manager() -> Result<Manager> {
    Ok(Manager::RequestAsync()?.join()?)
}
fn session(id: PlayerId) -> Result<Session> {
    if id != PlayerId::System {
        return Err(AppError::unsupported("Windows에서는 이 음악 앱을 따로 연결할 수 없습니다.").into());
    }
    Ok(manager()?.GetCurrentSession().map_err(|_| AppError::new(ErrorCode::NotFound, "재생 중인 음악이 없습니다."))?)
}

fn track(s: &Session) -> Result<Track> {
    let state = match s.GetPlaybackInfo()?.PlaybackStatus()? {
        Status::Playing => PlayState::Playing,
        Status::Paused => PlayState::Paused,
        _ => PlayState::Stopped,
    };
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let time = s.GetTimelineProperties().ok();
    Ok(Track {
        state,
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album: props.AlbumTitle()?.to_string_lossy(),
        year: None,
        seconds: time.as_ref().and_then(|t| t.EndTime().ok()).map(|v| v.duration as f64 / 1e7).filter(|s| *s > 0.),
        position: time.and_then(|t| t.Position().ok()).map(|v| v.duration as f64 / 1e7).filter(|s| *s >= 0.),
        key: String::new(),
    })
}

enum Event {
    Switch,
    Update,
    Stop,
}
struct Subscription(Box<dyn Fn()>);
impl Drop for Subscription {
    fn drop(&mut self) {
        (self.0)()
    }
}

// Callbacks only wake the worker. Keep all WinRT objects and revocations on it.
macro_rules! subscribe {
    ($source:expr,$add:ident,$remove:ident,$tx:expr,$event:expr) => {{
        let source = $source.clone();
        let tx = $tx.clone();
        let token = source.$add(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send($event);
            Ok(())
        }))?;
        Subscription(Box::new(move || {
            let _ = source.$remove(token);
        }))
    }};
}

fn bind(m: &Manager, tx: &Sender<Event>) -> Result<Option<(Session, [Subscription; 3])>> {
    let Ok(s) = m.GetCurrentSession() else { return Ok(None) };
    let tokens = [
        subscribe!(s, PlaybackInfoChanged, RemovePlaybackInfoChanged, tx, Event::Update),
        subscribe!(s, MediaPropertiesChanged, RemoveMediaPropertiesChanged, tx, Event::Update),
        subscribe!(s, TimelinePropertiesChanged, RemoveTimelinePropertiesChanged, tx, Event::Update),
    ];
    Ok(Some((s, tokens)))
}

struct Watch(Sender<Event>, std::thread::JoinHandle<()>);
impl Watch {
    fn stop(self) {
        let _ = self.0.send(Event::Stop);
        if self.1.thread().id() != std::thread::current().id() {
            let _ = self.1.join();
        }
    }
}
#[derive(Default)]
pub struct WinPlayers(Mutex<Option<Watch>>);
impl Drop for WinPlayers {
    fn drop(&mut self) {
        self.unwatch()
    }
}
impl Players for WinPlayers {
    fn list(&self) -> Vec<PlayerInfo> {
        let status = run(|| Ok(manager()?.GetCurrentSession().is_ok()));
        vec![PlayerInfo {
            id: PlayerId::System,
            name: "Windows",
            installed: status.is_ok(),
            running: matches!(status, Ok(true)),
        }]
    }
    fn watch(&self, listener: TrackListener) -> AppResult<()> {
        self.unwatch();
        let (tx, rx) = mpsc::channel();
        let stop = tx.clone();
        let (ready, start) = mpsc::channel();
        let failed = || AppError::internal("재생 정보를 불러오지 못했습니다.");
        let worker = std::thread::Builder::new()
            .spawn(move || {
                let setup = || -> Result<_> {
                    let apt = Apartment::enter()?;
                    let manager = manager()?;
                    let changes =
                        subscribe!(manager, CurrentSessionChanged, RemoveCurrentSessionChanged, tx, Event::Switch);
                    let current = bind(&manager, &tx)?;
                    Ok((apt, manager, changes, current))
                };
                let (_apt, manager, _changes, mut current) = match setup() {
                    Ok(value) => value,
                    Err(e) => {
                        let _ = ready.send(Err(e.0));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                while let Ok(event) = rx.recv() {
                    match event {
                        Event::Stop => break,
                        Event::Switch => current = bind(&manager, &tx).ok().flatten(),
                        Event::Update => {}
                    }
                    let value = current.as_ref().and_then(|(s, _)| track(s).ok()).unwrap_or_default();
                    listener(PlayerId::System, value);
                }
            })
            .map_err(|_| failed())?;
        start.recv().map_err(|_| failed())??;
        let old = self.0.lock().unwrap_or_else(|e| e.into_inner()).replace(Watch(stop, worker));
        if let Some(old) = old {
            old.stop()
        }
        Ok(())
    }
    fn unwatch(&self) {
        let old = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(old) = old {
            old.stop()
        }
    }
    fn now(&self, id: PlayerId) -> AppResult<Track> {
        run(|| track(&session(id)?))
    }
    fn control(&self, id: PlayerId, action: PlayerAction) -> AppResult<()> {
        run(|| {
            let s = session(id)?;
            let ok = match action {
                PlayerAction::PlayPause => s.TryTogglePlayPauseAsync()?,
                PlayerAction::Next => s.TrySkipNextAsync()?,
                PlayerAction::Previous => s.TrySkipPreviousAsync()?,
            }
            .join()?;
            if !ok {
                return Err(AppError::unsupported("음악 앱을 조절하지 못했습니다.").into());
            }
            Ok(())
        })
    }
    fn artwork(&self, id: PlayerId) -> AppResult<Option<Vec<u8>>> {
        run(|| {
            let props = session(id)?.TryGetMediaPropertiesAsync()?.join()?;
            let Ok(reference) = props.Thumbnail() else { return Ok(None) };
            let stream = reference.OpenReadAsync()?.join()?;
            let size = stream.Size()?;
            if !(1..=16 * 1024 * 1024).contains(&size) {
                return Ok(None);
            }
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            if reader.LoadAsync(size as u32)?.join()? as u64 != size {
                return Ok(None);
            }
            let mut bytes = vec![0; size as usize];
            reader.ReadBytes(&mut bytes)?;
            Ok(Some(bytes))
        })
    }
}
