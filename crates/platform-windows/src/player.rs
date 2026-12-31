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

mod library;
pub use library::spotify_queue;
// UIA can stall inside a provider. Bound the caller as well as the retry schedule.
fn spotify_state(id: PlayerId, request: Option<bool>) -> AppResult<Option<bool>> {
    let start = std::time::Instant::now();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let read = || {
                let _apartment = Apartment::enter()?;
                favourite(id, request, start)
            };
            let _ = tx.send(read().map_err(|e| e.0));
        })
        .map_err(|_| AppError::internal("Spotify 상태를 확인할 수 없습니다."))?;
    rx.recv_timeout(std::time::Duration::from_secs(3).saturating_sub(start.elapsed())).unwrap_or(Ok(None))
}

fn favourite(id: PlayerId, request: Option<bool>, start: std::time::Instant) -> Result<Option<bool>> {
    let current = || track(&choose(&manager()?, true).or_else(|_| session(id))?);
    let before = current()?;
    if before.key != "spotify:desktop" || before.title.is_empty() {
        return Ok(None);
    }
    let result = library::button(&before.title, request, start);
    let after = current()?;
    Ok(result.filter(|_| {
        before.key == after.key
            && before.title == after.title
            && before.artist == after.artist
            && before.album == after.album
    }))
}

fn manager() -> Result<Manager> {
    Ok(Manager::RequestAsync()?.join()?)
}
/// The desktop app and the one from the store both have the name in their id.
fn is_spotify(app: &str) -> bool {
    app.to_ascii_lowercase().contains("spotify")
}
/// Which of the sessions counts: Spotify, so that a video in the browser does not take the place of the music, unless
/// only another one plays. Each is given as its app and whether it plays; `current` is the one Windows holds up.
fn preferred(all: &[(String, bool)], current: Option<usize>) -> Option<usize> {
    let spotify = all.iter().position(|(app, _)| is_spotify(app));
    let plays = |i: &usize| all[*i].1;
    spotify.filter(plays).or_else(|| current.filter(plays)).or(spotify).or(current)
}
use std::sync::atomic::{AtomicBool, Ordering};
pub static BROWSER_MUSIC: AtomicBool = AtomicBool::new(false);

fn music(app: &str, kind: Option<i32>, album: &str, browser: bool) -> bool {
    if kind.is_some_and(|value| value != 1) {
        return false;
    }
    let id = app.to_ascii_lowercase();
    let has = |names: &[&str]| names.iter().any(|s| id.contains(s));
    if has(&[
        "spotify",
        "applemusic",
        "apple music",
        "youtube music",
        "youtubemusic",
        "melon",
        "geniemusic",
        "genie.exe",
        "bugs.exe",
        "nhn.bugs",
        "flo.exe",
        "dreamus",
        "vibe.exe",
        "naver.vibe",
        "foobar2000",
    ]) {
        return true;
    }
    if has(&["youtube", "netflix", "disneyplus", "movies", "zunevideo"]) {
        return false;
    }
    let web = has(&["msedge", "microsoftedge", "chrome", "firefox", "whale", "brave", "opera"]);
    if web && browser && kind == Some(1) {
        return true;
    }
    if web || has(&["vlc", "potplayer", "mpv.exe"]) {
        return kind == Some(1) && !album.trim().is_empty();
    }
    kind == Some(1)
}
#[test]
fn music_sources() {
    for app in ["chrome.exe", "msedge", "firefox", "whale", "opera", "brave"] {
        assert!(!music(app, Some(1), "", false));
        assert!(!music(app, Some(2), "album", false));
        assert!(music(app, Some(1), "album", false));
        assert!(!music(app, Some(2), "", true));
        assert!(music(app, Some(1), "", true));
    }
    assert!(!music("Spotify", Some(2), "album", true));
    assert!(!music("YouTube", None, "", true));
    assert!(!music("YouTube", Some(1), "playlist", true));
    assert!(!music("unknown", None, "", false));
    assert!(music("YouTube Music", None, "", false));
    assert!(!music("VLC", None, "", true));
    assert!(!music("unknown", Some(2), "", false));
    assert!(music("unknown", Some(1), "", false));
}
fn eligible(s: &Session) -> bool {
    let album = s
        .TryGetMediaPropertiesAsync()
        .and_then(|v| v.join())
        .and_then(|p| p.AlbumTitle())
        .map(|a| a.to_string_lossy())
        .unwrap_or_default();
    eligible_with_album(s, &album)
}

fn eligible_with_album(s: &Session, album: &str) -> bool {
    let id = s.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default();
    let kind = s.GetPlaybackInfo().and_then(|i| i.PlaybackType()).and_then(|v| v.Value()).ok().map(|v| v.0);
    music(&id, kind, album, BROWSER_MUSIC.load(Ordering::Relaxed))
}
fn pick(m: &Manager) -> Result<Session> {
    choose(m, false)
}
fn choose(m: &Manager, songs: bool) -> Result<Session> {
    let all: Vec<Session> = m.GetSessions()?.into_iter().filter(|s| !songs || eligible(s)).collect();
    let app = |s: &Session| s.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default();
    let plays = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing);
    let held = m.GetCurrentSession().ok().filter(|s| !songs || eligible(s));
    let named: Vec<_> = all.iter().map(|s| (app(s), plays(s))).collect();
    let current = held.as_ref().and_then(|h| named.iter().position(|(a, _)| *a == app(h)));
    preferred(&named, current)
        .map(|i| all[i].clone())
        .or(held)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "재생 중인 음악이 없습니다.").into())
}
fn session(id: PlayerId) -> Result<Session> {
    if id != PlayerId::System {
        return Err(AppError::unsupported("Windows에서는 이 음악 앱을 따로 연결할 수 없습니다.").into());
    }
    pick(&manager()?)
}

fn track(s: &Session) -> Result<Track> {
    let state = match s.GetPlaybackInfo()?.PlaybackStatus()? {
        Status::Playing => PlayState::Playing,
        Status::Paused => PlayState::Paused,
        _ => PlayState::Stopped,
    };
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let time = s.GetTimelineProperties().ok();
    let album = props.AlbumTitle()?.to_string_lossy();
    Ok(Track {
        excluded_from_music: !eligible_with_album(s, &album),
        state,
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album,
        year: None,
        seconds: time.as_ref().and_then(|t| t.EndTime().ok()).map(|v| v.duration as f64 / 1e7).filter(|s| *s > 0.),
        position: time.and_then(|t| t.Position().ok()).map(|v| v.duration as f64 / 1e7).filter(|s| *s >= 0.),
        key: if s.SourceAppUserModelId().is_ok_and(|a| is_spotify(&a.to_string_lossy())) {
            "spotify:desktop".into()
        } else {
            String::new()
        },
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
    let Ok(s) = choose(m, true).or_else(|_| pick(m)) else { return Ok(None) };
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
impl WinPlayers {
    /// Resolve the media session against the same Start catalog used by apps.launch.
    pub fn source() -> Option<ol_core::window::AppInfo> {
        let source = run(|| Ok(pick(&manager()?)?.SourceAppUserModelId()?.to_string_lossy())).ok()?;
        let apps = crate::apps::list().ok()?;
        apps.iter().find(|a| a.id.eq_ignore_ascii_case(&source)).cloned().or_else(|| {
            let mut candidates = apps.into_iter().filter(|a| is_spotify(&source) && is_spotify(&a.id));
            let app = candidates.next()?;
            candidates.next().is_none().then_some(app)
        })
    }
}
impl Players for WinPlayers {
    fn list(&self) -> Vec<PlayerInfo> {
        let status = run(|| Ok(manager()?.GetCurrentSession().is_ok()));
        vec![PlayerInfo {
            id: PlayerId::System,
            name: "Spotify와 다른 음악 앱",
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
                    let others = subscribe!(manager, SessionsChanged, RemoveSessionsChanged, tx, Event::Switch);
                    let current = bind(&manager, &tx)?;
                    Ok((apt, manager, [changes, others], current))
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
                        // Another one may count now that this one stopped.
                        Event::Update => {
                            let app = |s: &Session| s.SourceAppUserModelId().ok();
                            if choose(&manager, true).or_else(|_| pick(&manager)).ok().as_ref().map(app)
                                != current.as_ref().map(|(s, _)| app(s))
                            {
                                current = bind(&manager, &tx).ok().flatten();
                            }
                        }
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
        run(|| track(&choose(&manager()?, true).or_else(|_| session(id))?))
    }
    fn liked(&self, id: PlayerId) -> AppResult<Option<bool>> {
        spotify_state(id, None)
    }
    fn like(&self, id: PlayerId, on: bool) -> AppResult<()> {
        if spotify_state(id, Some(on))? != Some(on) {
            return Err(AppError::unsupported("Spotify에서 좋아요를 확인할 수 없습니다."));
        }
        Ok(())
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
    /// With nothing there to go on with, Spotify is opened behind everything else and begins.
    fn start(&self, id: PlayerId, _last: &Wanted) -> AppResult<()> {
        if self.now(id).is_ok() {
            return self.control(id, PlayerAction::PlayPause);
        }
        let app = crate::apps::list()?.into_iter().find(|a| is_spotify(&a.id)).ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, "재생 중인 음악이 없습니다. 윈도우에서는 Spotify를 추천합니다.")
        })?;
        crate::apps::launch(&app.id, true)?;
        run(|| {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(300));
                let Ok(s) = pick(&manager()?) else { continue };
                if s.TryPlayAsync()?.join()? {
                    return Ok(());
                }
            }
            Err(AppError::new(ErrorCode::Timeout, "Spotify를 열었습니다. Spotify에서 곡을 한 번 재생하세요.").into())
        })
    }
    fn artwork(&self, id: PlayerId) -> AppResult<Option<Vec<u8>>> {
        run(|| {
            let props = choose(&manager()?, true).or_else(|_| session(id))?.TryGetMediaPropertiesAsync()?.join()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spotify_comes_first_unless_only_another_one_plays() {
        let all =
            |spotify, video| [("Chrome".to_owned(), video), ("SpotifyAB.SpotifyMusic_x!Spotify".to_owned(), spotify)];
        assert_eq!(preferred(&all(true, true), Some(0)), Some(1));
        assert_eq!(preferred(&all(false, true), Some(0)), Some(0));
        assert_eq!(preferred(&all(false, false), Some(0)), Some(1));
        assert_eq!(preferred(&all(false, false)[..1], Some(0)), Some(0));
        assert_eq!(preferred(&[], None), None);
    }
}
