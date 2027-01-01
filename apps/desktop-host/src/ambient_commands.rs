//! Music on the desktop: which player, what is playing, and the scene behind the icons.

use crate::app::App;
use crate::commands::{read, write, NoArgs, ANYWHERE, UI_AND_HOTKEY};
use base64::Engine;
use ol_core::player::{Levels, PlayState, PlayerAction, PlayerId, Players, Track, Wanted};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router, Source};
use ol_file::images::{self, Encode, ImageFormat, Picture};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const KEY: &str = "ambient";
/// The playlist the last song came from, so that music can go on there another day.
const LAST_LIST: &str = "ambient_list";
const LABEL: &str = "ambient";

macro_rules! choice {
    ($name:ident { $($(#[$m:meta])* $v:ident),* }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$m])* $v),* }
    };
}
choice!(Scene {
    /// A fluted sheet over the chosen ground.
    #[default]
    #[serde(alias = "day_studio", alias = "night_studio", alias = "record_focus")]
    Glass,
    /// A solid background with the player and clock.
    #[serde(alias = "glow")]
    Color,
    /// Covers in playback order over a wheel.
    Cards,
    /// The cover in rounded squares.
    Pixels
});
choice!(Words {
    /// How the song is named: written large on the screen, small in the card of the buttons, or not at all.
    #[default]
    Large,
    Card,
    None
});
choice!(Ground {
    #[default]
    Dark,
    Light,
    Color
});
choice!(Framing {
    Wide,
    #[default]
    Medium,
    Close,
    Larger,
    Full
});
choice!(Detail {
    /// Into how many squares the cover is cut: 16, 32 or 56 to a side.
    Coarse,
    Medium,
    #[default]
    Fine
});
choice!(Season {
    #[default]
    None,
    Spring,
    Summer,
    Autumn,
    Winter,
    Auto
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub on: bool,
    pub scene: Scene,
    pub ground: Ground,
    pub swatch: Option<String>,
    pub words: Words,
    pub framing: Framing,
    /// `None` means the primary display.
    pub display: Option<String>,
    pub only_playing: bool,
    pub browser_music: bool,
    pub detail: Detail,
    pub season: Season,
    pub photo: Option<PathBuf>,
    /// Players the user connected; only these are ever asked for covers.
    pub connected: Vec<PlayerId>,
    /// The light follows how loud the player is.
    pub sound: bool,
    /// Show playback controls on the desktop.
    pub remote: bool,
    /// Heard songs are written down.
    pub history: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            on: false,
            scene: Scene::default(),
            ground: Ground::default(),
            swatch: None,
            words: Words::default(),
            framing: Framing::default(),
            display: None,
            only_playing: false,
            browser_music: false,
            detail: Detail::default(),
            season: Season::default(),
            photo: None,
            // Windows has one way to all of them, and Spotify comes first there.
            connected: if cfg!(windows) { vec![PlayerId::System] } else { Vec::new() },
            sound: false,
            remote: true,
            history: true,
        }
    }
}

/// What a player said last, and when.
struct Known {
    id: PlayerId,
    track: Track,
    at: Instant,
}
impl Known {
    /// As it is by now: while a song plays, its position moves on.
    fn track(&self) -> Track {
        let mut t = self.track.clone();
        if t.state == PlayState::Playing {
            let on = self.at.elapsed().as_secs_f64();
            t.position = t.position.map(|p| (p + on).min(t.seconds.unwrap_or(f64::MAX)));
        }
        t
    }
}
#[derive(Clone)]
struct Played {
    seq: u64,
    song: Track,
    cover: Option<String>,
}

fn playback_order(previous: &[Played], seq: u64, song: &Track) -> Vec<Played> {
    // Returning to a track uses its picture immediately. Keep separate plays even when artwork is identical.
    let cover = previous.iter().filter(|p| same(&p.song, song)).find_map(|p| p.cover.clone());
    let current = Played { seq, song: song.clone(), cover };
    std::iter::once(current).chain(previous.iter().take(4).cloned()).collect()
}

impl Now {
    fn step(&mut self, seq: u64, song: &Track) {
        // A back step restores the previous card, even if its image is still pending.
        if self.recent.get(1).is_some_and(|p| same(&p.song, song)) {
            self.ahead.insert(0, self.recent.remove(0));
        } else if self.ahead.first().is_some_and(|p| same(&p.song, song)) {
            self.recent.insert(0, self.ahead.remove(0));
        } else {
            self.ahead.clear();
            self.recent = playback_order(&self.recent, seq, song);
        }
    }
}

fn favourite_event(old: Option<bool>, read: Option<bool>, pressed: bool, history: bool) -> bool {
    history && read.is_some_and(|on| old != Some(on) && (pressed || on || old.is_some()))
}

#[test]
fn favourite_only_after_confirmation() {
    let mut events = Vec::new();
    let mut old = None;
    for (pressed, confirmed) in [(true, None), (true, Some(true)), (false, Some(true))] {
        if favourite_event(old, confirmed, pressed, true) {
            events.push(confirmed);
            old = confirmed;
        }
    }
    assert_eq!(events, [Some(true)]);
    assert!(!favourite_event(None, None, true, true));
    assert!(!favourite_event(old, Some(false), true, false));
    assert!(favourite_event(old, Some(false), false, true));
}

fn same(a: &Track, b: &Track) -> bool {
    (&a.title, &a.artist, &a.album) == (&b.title, &b.artist, &b.album)
}

#[derive(Default)]
struct Now {
    tracks: BTreeMap<u8, Known>,
    current: Option<PlayerId>,
    cover: Option<String>,
    // Reserve places at playback time. Only this session keeps artwork.
    recent: Vec<Played>,
    ahead: Vec<Played>,
    artwork: Vec<Played>,
    queue: Vec<(String, String)>,
    play_id: u64,
    next_id: u64,
    liked: Option<bool>,
    photo: Option<String>,
}

/// Adds up how long a song was heard, pauses left out. It counts after half a minute, a short one after half of it.
#[derive(Default)]
struct Heard {
    song: Option<(PlayerId, Track)>,
    before: f64,
    since: Option<f64>,
    counted: bool,
}
impl Heard {
    fn sum(&self, at: f64) -> f64 {
        self.before + self.since.map_or(0.0, |s| at - s)
    }
    fn enough(track: &Track) -> f64 {
        track.seconds.filter(|s| *s > 0.0).map_or(30.0, |s| (s / 2.0).min(30.0))
    }
    /// Answers in how many seconds the song will count, unless something changes before.
    fn news(&mut self, at: f64, id: PlayerId, track: &Track) -> Option<f64> {
        #[cfg(windows)]
        if track.excluded_from_music {
            *self = Self::default();
            return None;
        }
        if self.song.as_ref().is_some_and(|(i, t)| *i == id && same(t, track)) {
            self.before = self.sum(at);
        } else {
            (self.before, self.counted) = (0.0, false);
        }
        self.song = Some((id, track.clone()));
        let plays = track.state == PlayState::Playing && !track.title.is_empty();
        self.since = plays.then_some(at);
        (plays && !self.counted).then(|| (Self::enough(track) - self.before).max(0.0))
    }
    /// The song, once it has been heard for long enough, and only once.
    fn due(&mut self, at: f64) -> Option<(PlayerId, Track)> {
        let (_, track) = self.song.as_ref()?;
        if self.counted || self.sum(at) + 0.01 < Self::enough(track) {
            return None;
        }
        self.counted = true;
        self.song.clone()
    }
}

/// How long music has played today, pauses left out.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Listened {
    day: i64,
    seconds: f64,
    #[serde(skip)]
    since: Option<f64>,
}
impl Listened {
    /// Adds up what has played until now. Another day begins at nothing.
    fn news(&mut self, at: f64, day: i64, plays: bool) {
        self.seconds = if day == self.day { self.sum(at) } else { 0.0 };
        (self.day, self.since) = (day, plays.then_some(at));
    }
    fn sum(&self, at: f64) -> f64 {
        self.seconds + self.since.map_or(0.0, |s| (at - s).max(0.0))
    }
}
const TODAY: &str = "music_today";

/// A part of the scene the pointer can touch, in points of the page.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

pub struct Ambient {
    app: Arc<App>,
    players: Arc<dyn Players>,
    prefs: Mutex<Prefs>,
    now: Mutex<Now>,
    heard: Mutex<Heard>,
    begun: Instant,
    remote: Mutex<Option<Area>>,
    areas: Mutex<Vec<Area>>,
    day: Mutex<Listened>,
    /// Which asking for the cover is the latest.
    favourite_lock: Mutex<()>,
    asking: AtomicU64,
    /// Whose sound is measured, and how often that has changed.
    measured: Mutex<(u64, Option<PlayerId>)>,
    /// One at a time starts or stops measuring; macOS may ask the user meanwhile.
    measuring: Mutex<()>,
    /// Music plays, but nothing of it arrives: the user has most likely said no.
    silent: AtomicBool,
}

#[cfg(target_os = "macos")]
fn players() -> Arc<dyn Players> {
    Arc::<ol_platform_macos::MacPlayers>::default()
}
#[cfg(windows)]
fn players() -> Arc<dyn Players> {
    Arc::<ol_platform_windows::WinPlayers>::default()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn players() -> Arc<dyn Players> {
    struct Nobody;
    impl Players for Nobody {}
    Arc::new(Nobody)
}

fn slot(id: PlayerId) -> u8 {
    id as u8
}

/// Northern hemisphere months; one of the four fixed tints.
fn season_of(month: u8) -> Season {
    match month {
        3..=5 => Season::Spring,
        6..=8 => Season::Summer,
        9..=11 => Season::Autumn,
        _ => Season::Winter,
    }
}

fn month_now() -> u8 {
    ol_core::now_rfc3339().get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1)
}

fn picture_url(p: Picture, side: u32) -> AppResult<String> {
    let mut jpeg = Vec::new();
    let small = Picture { image: p.image.thumbnail(side, side), icc: None, exif: None };
    images::encode(&small, Encode { format: ImageFormat::Jpeg, quality: 86, keep_metadata: false }, &mut jpeg)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}

impl Ambient {
    pub fn load(app: &Arc<App>) -> AppResult<Self> {
        let prefs: Prefs = app.store().setting(KEY)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let day = app.store().setting(TODAY)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        #[cfg(windows)]
        ol_platform_windows::BROWSER_MUSIC.store(prefs.browser_music, std::sync::atomic::Ordering::Relaxed);
        let me = Self {
            app: app.clone(),
            players: players(),
            prefs: Mutex::new(prefs),
            now: Mutex::default(),
            heard: Mutex::default(),
            begun: Instant::now(),
            remote: Mutex::default(),
            areas: Mutex::default(),
            day: Mutex::new(day),
            favourite_lock: Mutex::new(()),
            asking: AtomicU64::new(0),
            measured: Mutex::default(),
            measuring: Mutex::default(),
            silent: AtomicBool::new(false),
        };
        me.read_photo();
        Ok(me)
    }
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    fn save(&self, next: Prefs) -> AppResult<()> {
        let text = serde_json::to_string(&next).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        self.app.store().set_setting(KEY, &text)?;
        #[cfg(windows)]
        ol_platform_windows::BROWSER_MUSIC.store(next.browser_music, std::sync::atomic::Ordering::Relaxed);
        *self.prefs.lock().unwrap_or_else(PoisonError::into_inner) = next;
        Ok(())
    }

    /// For tests: a photo without the dialog.
    #[cfg(all(feature = "selftest", target_os = "macos"))]
    pub fn pose(&self, photo: &std::path::Path) {
        let _ = self.save(Prefs { photo: Some(photo.to_owned()), ..self.prefs() });
        self.read_photo();
    }
    /// A made-up song for photographs of the scenes. Only the demo's own store ever sees it.
    #[cfg(feature = "selftest")]
    pub fn pose_song(&self, cover: &std::path::Path) {
        let picture = ol_file::sniff::of_file(cover)
            .and_then(|(kind, _)| images::load(cover, kind, &*crate::file_commands::native()))
            .and_then(|p| picture_url(p, 640));
        // Asked for again it is the next song, with another length.
        let again = self.current().is_some();
        let track = Track {
            state: PlayState::Playing,
            title: if again {
                "오래 기다린 끝에 만난 제목이 아주 긴 노래 (Live)"
            } else {
                "가상의 노래"
            }
            .into(),
            artist: "시험용 밴드".into(),
            album: "없는 앨범".into(),
            year: Some(if again { 2026 } else { 1998 }),
            seconds: Some(if again { 725.0 } else { 214.0 }),
            position: Some(if again { 2.0 } else { 83.0 }),
            key: String::new(),
            #[cfg(windows)]
            excluded_from_music: false,
        };
        {
            let mut n = self.now();
            let id = PlayerId::AppleMusic;
            n.tracks.insert(slot(id), Known { id, track, at: Instant::now() });
            n.current = Some(PlayerId::AppleMusic);
            n.cover = picture.ok();
            n.next_id += 1;
            n.play_id = n.next_id;
            n.ahead.clear();
            n.artwork.clear();
            n.queue.clear();
            n.recent = vec![Played { seq: n.play_id, song: n.tracks[&slot(id)].track.clone(), cover: n.cover.clone() }];
            n.liked = Some(true);
        }
        self.announce();
    }

    fn read_photo(&self) {
        let photo = self.prefs().photo.and_then(|p| {
            let (kind, _) = ol_file::sniff::of_file(&p).ok()?;
            picture_url(images::load(&p, kind, &*crate::file_commands::native()).ok()?, 900).ok()
        });
        self.now().photo = photo;
    }

    /// The playing track, or else the one heard of last.
    fn current(&self) -> Option<(PlayerId, Track)> {
        Self::current_in(&self.now())
    }

    fn current_in(n: &Now) -> Option<(PlayerId, Track)> {
        let playing = n.tracks.values().find(|k| k.track.state == PlayState::Playing);
        playing.or_else(|| n.current.and_then(|c| n.tracks.get(&slot(c)))).map(|k| (k.id, k.track()))
    }

    pub fn state(&self) -> Value {
        let prefs = self.prefs();
        let season = if prefs.season == Season::Auto { season_of(month_now()) } else { prefs.season };
        let n = self.now();
        let current = Self::current_in(&n);
        let player = current.as_ref().map(|c| c.0).or(prefs.connected.first().copied());
        json!({
            "prefs": {
                "on": prefs.on, "scene": prefs.scene, "framing": prefs.framing, "display": prefs.display,
                "browserMusic":prefs.browser_music,"onlyPlaying": prefs.only_playing, "detail": prefs.detail, "ground": prefs.ground, "swatch": prefs.swatch, "words": prefs.words, "season": prefs.season,
                "connected": prefs.connected, "hasPhoto": prefs.photo.is_some(),
                "sound": prefs.sound, "history": prefs.history, "remote": prefs.remote,
            },
            "tint": season,
            "player": current.as_ref().map(|c| c.0),
            "track": current.as_ref().map(|c| &c.1),
            "cover": n.cover,
            "slots": (prefs.scene == Scene::Cards).then(|| {
                let past = n.recent.iter().enumerate().map(|(i, p)| (p, -(i as i32)));
                let future = n.ahead.iter().enumerate().map(|(i, p)| (p, i as i32 + 1));
                let mut slots = past.chain(future).filter(|(_, place)| place.abs() <= 2)
                    .map(|(p, place)| json!({"id":p.seq,"place":place,"cover":p.cover})).collect::<Vec<_>>();
                for (i, (title, artist)) in n.queue.iter().skip(n.ahead.len()).take(2).enumerate() {
                    let place = n.ahead.len() + i + 1;
                    if place > 2 { break; }
                    if let Some(p) = n.artwork.iter().find(|p| p.song.title == *title && p.song.artist == *artist) {
                        slots.push(json!({"id":-(place as i32)-10,"place":place,"cover":p.cover}));
                    }
                }
                slots
            }),
            "covers": (prefs.scene == Scene::Cards).then(|| n.artwork.iter().map(|p| &p.cover).collect::<Vec<_>>()),
            "today": self.today(),
            "liked": n.liked,
            // Only this player takes a favourite or a song for a playlist from others.
            "spotify": cfg!(windows) && current.as_ref().is_some_and(|(_, t)| t.key == "spotify:desktop"),
            "keeps": player == Some(PlayerId::AppleMusic),
            // A press on the desktop reaches the controls of the scene.
            "pressable": cfg!(target_os = "macos"),
            "soundMissing": self.players.deaf(),
            "soundSilent": self.silent.load(Ordering::Relaxed),
            "photo": n.photo,
        })
    }

    /// The day by the clock on the wall.
    fn date(&self) -> i64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let now = i64::try_from(now).unwrap_or(0);
        (now + i64::from(self.app.platform.local_offset(now)) * 60).div_euclid(86_400)
    }
    /// Seconds of music today; nothing when the person wants no record of it.
    fn today(&self) -> Option<f64> {
        let d = *self.day.lock().unwrap_or_else(PoisonError::into_inner);
        let same = d.day == self.date();
        self.prefs().history.then(|| if same { d.sum(self.begun.elapsed().as_secs_f64()) } else { 0.0 })
    }
    fn count_day(&self, plays: bool) {
        let now = {
            let mut d = self.day.lock().unwrap_or_else(PoisonError::into_inner);
            d.news(self.begun.elapsed().as_secs_f64(), self.date(), plays && self.prefs().history);
            *d
        };
        if let Ok(text) = serde_json::to_string(&now) {
            let _ = self.app.store().set_setting(TODAY, &text);
        }
    }

    fn announce(&self) {
        self.app.bus.publish("ambient.changed", None, self.state());
    }

    fn heard(self: &Arc<Self>, app: &AppHandle, id: PlayerId, mut track: Track) {
        let connected = self.prefs().connected.contains(&id);
        #[cfg(windows)]
        if track.excluded_from_music {
            self.forget_video(id);
            return;
        }
        let unplaced = track.position.is_none();
        let changed = {
            let mut n = self.now();
            // A background player's pause or metadata update is not a new play.
            if track.state != PlayState::Playing
                && Self::current_in(&n)
                    .is_some_and(|(source, playing)| source != id && playing.state == PlayState::Playing)
            {
                n.tracks.insert(slot(id), Known { id, track, at: Instant::now() });
                return;
            }
            let old = n.tracks.get(&slot(id));
            let other = n.current != Some(id)
                || old.is_none_or(|o| !same(&o.track, &track) || (cfg!(windows) && o.track.key != track.key));
            // Players repeat themselves; the same news twice is no news. Another place in the song is.
            let less = |t: &Track| (t.state, t.seconds.map(|s| s as i64));
            let moved =
                |o: &Known| track.position.is_some_and(|p| (o.track().position.unwrap_or(-9.0) - p).abs() > 2.0);
            if !other && old.is_some_and(|o| less(&o.track) == less(&track) && !moved(o)) {
                return;
            }
            if !other {
                track.year = track.year.or(old.and_then(|o| o.track.year));
                if unplaced {
                    track.position = old.and_then(|o| o.track().position);
                }
            }
            n.tracks.insert(slot(id), Known { id, track: track.clone(), at: Instant::now() });
            n.current = Some(id);
            if other {
                n.next_id += 1;
                let play = n.next_id;
                n.queue.clear();
                n.step(play, &track);
                n.play_id = n.recent[0].seq;
                n.cover = n.recent[0].cover.clone();
                n.liked = None;
            }
            other
        };
        self.count(id, &track);
        self.count_day(connected && track.state == PlayState::Playing);
        self.announce();
        let _ = refresh(app);
        if !connected || track.state == PlayState::Stopped {
            return;
        }
        if changed {
            self.fetch_extras(id, unplaced);
        } else if unplaced {
            let me = self.clone();
            std::thread::spawn(move || me.ask_place(id));
        }
    }

    #[cfg(windows)]
    fn forget_video(&self, id: PlayerId) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Heard::default();
        self.count_day(false);
        {
            let mut n = self.now();
            n.tracks.remove(&slot(id));
            if n.current == Some(id) {
                n.current = None;
                n.cover = None;
                n.liked = None;
            }
        }
        self.announce();
    }

    /// Where in the song the player is; Music does not say so by itself.
    fn ask_place(&self, id: PlayerId) {
        let Some((_, previous)) = self.current().filter(|(player, _)| *player == id) else { return };
        let Ok(t) = self.players.now(id) else { return };
        #[cfg(windows)]
        if t.excluded_from_music {
            if self.current().is_none_or(|(i, now)| i != id || !same(&now, &previous)) {
                return;
            }
            self.forget_video(id);
            return;
        }
        {
            let mut n = self.now();
            let Some(k) = n.tracks.get_mut(&slot(id)).filter(|k| same(&k.track, &previous) && same(&k.track, &t))
            else {
                return;
            };
            k.track.year = t.year.or(k.track.year);
            (k.track.position, k.track.seconds, k.at) = (t.position, t.seconds.or(k.track.seconds), Instant::now());
        }
        self.announce();
    }

    /// Writes the song down once it has been heard for long enough.
    fn count(self: &Arc<Self>, id: PlayerId, track: &Track) {
        let heard =
            |me: &Self| me.heard.lock().unwrap_or_else(PoisonError::into_inner).due(me.begun.elapsed().as_secs_f64());
        let at = self.begun.elapsed().as_secs_f64();
        let Some(left) = self.heard.lock().unwrap_or_else(PoisonError::into_inner).news(at, id, track) else { return };
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(left));
            let Some((id, t)) = heard(&me) else { return };
            let p = me.prefs();
            if !p.history || !p.connected.contains(&id) {
                return;
            }
            #[cfg(windows)]
            if id == PlayerId::System {
                let Ok(live) = me.players.now(id) else { return };
                if live.excluded_from_music || !same(&live, &t) {
                    return;
                }
            }
            me.write_down(id, t, ol_storage::SongEvent::Heard);
        });
    }
    /// Puts something that happened to a song into the archive.
    fn favourite(&self, id: PlayerId, song: &Track, request: Option<bool>) -> AppResult<()> {
        let _guard = self.favourite_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let current = || self.current().is_some_and(|(i, t)| i == id && same(&t, song) && t.key == song.key);
        if !current() {
            return Ok(());
        }
        let old = self.now().liked;
        let confirmed = match request {
            Some(on) => {
                if cfg!(windows) && (old.is_none() || song.key != "spotify:desktop") {
                    return Err(AppError::unsupported("Spotify에서 좋아요를 확인할 수 없습니다."));
                }
                #[cfg(target_os = "macos")]
                if id != PlayerId::AppleMusic || old.is_none() {
                    return Err(AppError::unsupported("음악 앱의 즐겨찾기를 확인할 수 없습니다."));
                }
                {
                    let live = self.players.now(id)?;
                    let known = cfg!(windows) || (!live.key.is_empty() && !song.key.is_empty());
                    if (known && live.key != song.key) || !same(&live, song) {
                        return Err(AppError::unsupported("재생 중인 곡이 바뀌었습니다."));
                    }
                }
                if let Err(e) = self.players.like(id, on) {
                    if current() {
                        self.now().liked = None;
                        self.announce();
                    }
                    return Err(e);
                }
                Some(on)
            }
            None => self.players.liked(id)?,
        };
        if !current() {
            return Ok(());
        }
        self.now().liked = confirmed;
        let prefs = self.prefs();
        if prefs.history && prefs.connected.contains(&id) && !song.title.is_empty() {
            if let Some(on) = confirmed {
                let prior = if cfg!(windows) {
                    self.app.store().last_favourite("system", &song.title, &song.artist, &song.album)?
                } else {
                    self.app.store().last_favourite("apple_music", &song.title, &song.artist, &song.album)?
                };
                if favourite_event(prior, Some(on), request.is_some(), prefs.history) {
                    let what = if on { ol_storage::SongEvent::Liked } else { ol_storage::SongEvent::Unliked };
                    self.write_down(id, song.clone(), what);
                }
            }
        }
        self.announce();
        Ok(())
    }

    fn write_down(&self, id: PlayerId, t: Track, what: ol_storage::SongEvent) {
        #[cfg(windows)]
        if t.excluded_from_music {
            return;
        }
        let song = ol_storage::Song {
            player: json!(id).as_str().unwrap_or_default().to_owned(),
            title: t.title,
            artist: t.artist,
            album: t.album,
            key: t.key,
            what,
            ..ol_storage::Song::default()
        };
        if self.app.store().add_song(&song).is_ok() {
            self.app.bus.publish("songs.changed", None, Value::Null);
        }
    }
    /// How many minutes the clock on the wall is ahead.
    fn offset(&self) -> i32 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.app.platform.local_offset(i64::try_from(now).unwrap_or(0))
    }

    /// Cover and whatever else the current song has, from the player itself. What it fails to answer stays as
    /// it was.
    fn fetch_extras(self: &Arc<Self>, id: PlayerId, unplaced: bool) {
        let me = self.clone();
        let (play, song, turn) = {
            let n = self.now();
            let Some((_, song)) = Self::current_in(&n).filter(|c| c.0 == id) else { return };
            (n.play_id, song, self.asking.fetch_add(1, Ordering::SeqCst) + 1)
        };
        std::thread::spawn(move || {
            // The song may have moved on while we were asking.
            let still = |me: &Self| {
                me.asking.load(Ordering::SeqCst) == turn
                    && me.current().is_some_and(|(i, t)| i == id && same(&t, &song))
            };
            if cfg!(windows) && song.key == "spotify:desktop" && still(&me) {
                let _ = me.favourite(id, &song, None);
                #[cfg(windows)]
                if still(&me) && me.prefs().scene == Scene::Cards {
                    let queue = ol_platform_windows::spotify_queue();
                    if !queue.is_empty() && still(&me) {
                        let mut n = me.now();
                        if n.play_id == play {
                            n.queue = queue;
                            drop(n);
                            me.announce();
                        }
                    }
                }
            }
            #[cfg(target_os = "macos")]
            if id == PlayerId::AppleMusic && still(&me) {
                let _ = me.favourite(id, &song, None);
            }
            if unplaced {
                me.ask_place(id);
            }
            // The picture of a streamed song comes a little after the song.
            for wait in [0, 2] {
                std::thread::sleep(Duration::from_secs(wait));
                // A delayed response may still fill its own slot. Do not start another read for an old song.
                if !still(&me) {
                    return;
                }
                let Ok(Some(bytes)) = me.players.artwork(id) else { continue };
                if me.current().is_none_or(|(player, track)| player != id || !same(&track, &song)) {
                    return;
                }
                let image = image::load_from_memory(&bytes).ok();
                let cover = image.and_then(|image| picture_url(Picture { image, icc: None, exif: None }, 640).ok());
                if let Some(url) = cover {
                    let mut guard = me.now();
                    let n = &mut *guard;
                    n.artwork.retain(|p| p.cover.as_ref() != Some(&url));
                    n.artwork.insert(0, Played { seq: play, song: song.clone(), cover: Some(url.clone()) });
                    n.artwork.truncate(12);
                    if let Some(entry) = n.recent.iter_mut().chain(&mut n.ahead).find(|p| p.seq == play) {
                        entry.cover = Some(url.clone());
                        if n.play_id == play {
                            n.cover = Some(url);
                        }
                    }
                    drop(guard);
                    me.announce();
                    break;
                }
            }
            if !still(&me) {
                return;
            }
            if let Some(list) = me.players.list_now(id).ok().filter(|l| !l.is_empty()) {
                if still(&me) && me.app.store().setting(LAST_LIST).ok().flatten().as_ref() != Some(&list) {
                    let _ = me.app.store().set_setting(LAST_LIST, &list);
                }
            }
        });
    }
    /// Asks again for what is still missing.
    fn fill(self: &Arc<Self>) {
        let p = self.prefs();
        let Some((id, _)) = self.current().filter(|c| p.connected.contains(&c.0)) else { return };
        let missing = {
            let n = self.now();
            n.cover.is_none()
        };
        if missing {
            self.fetch_extras(id, false);
        }
    }

    /// The player a press is meant for: the one that was heard, one that was connected, or whichever there is.
    fn choose(&self) -> AppResult<PlayerId> {
        let all = self.players.list();
        let runs = |id: &PlayerId| all.iter().any(|p| p.id == *id && p.running);
        let connected = self.prefs().connected;
        self.current()
            .map(|c| c.0)
            .filter(|id| runs(id) || connected.contains(id))
            .or_else(|| connected.iter().copied().find(runs))
            .or_else(|| connected.first().copied())
            .or_else(|| all.iter().find(|p| p.running).map(|p| p.id))
            .or_else(|| all.iter().find(|p| p.installed).map(|p| p.id))
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "설치된 음악 앱이 없습니다."))
    }

    /// The song to go on with when the player has forgotten its own.
    fn last(&self, id: PlayerId) -> Wanted {
        let store = self.app.store();
        let songs = store.songs(200, None).unwrap_or_default();
        let song = songs.into_iter().find(|s| json!(id) == json!(s.player)).unwrap_or_default();
        let list = store.setting(LAST_LIST).ok().flatten().unwrap_or_default();
        Wanted { title: song.title, artist: song.artist, key: song.key, list }
    }

    /// Starts or pauses. Pressing play starts music whatever state the player is in, as long as it has any.
    fn play_pause(&self, id: PlayerId) -> AppResult<()> {
        let before = match self.players.now(id) {
            Ok(t) if t.state != PlayState::Stopped && !t.title.is_empty() => t.state,
            Ok(_) => PlayState::Stopped,
            Err(e) if matches!(e.code, ErrorCode::PermissionDenied | ErrorCode::Timeout | ErrorCode::Unsupported) => {
                return Err(e)
            }
            Err(_) => PlayState::Stopped,
        };
        if before != PlayState::Stopped {
            self.players.control(id, PlayerAction::PlayPause)?;
            let plays = || {
                std::thread::sleep(Duration::from_millis(250));
                self.players.now(id).is_ok_and(|t| t.state == PlayState::Playing)
            };
            if before == PlayState::Playing || (0..4).any(|_| plays()) {
                return Ok(());
            }
        }
        self.players.start(id, &self.last(id))
    }

    /// Whoever lets us steer a player has connected it.
    fn connect(&self, id: PlayerId) -> AppResult<()> {
        let mut p = self.prefs();
        if p.connected.contains(&id) {
            return Ok(());
        }
        p.connected.push(id);
        self.save(p)
    }

    /// The player announces the real change itself; reading back covers one that does not.
    fn read_back(self: &Arc<Self>, app: &AppHandle, id: PlayerId) -> Value {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(t) = self.players.now(id) {
            self.heard(app, id, t);
        }
        self.fill();
        self.state()
    }

    /// Measures the sound exactly while a scene that wants it is there and music plays.
    fn follow_sound(self: &Arc<Self>, app: &AppHandle, scene: bool) {
        let p = self.prefs();
        let playing = self.current().filter(|(_, t)| t.state == PlayState::Playing).map(|c| c.0);
        let wanted = playing.filter(|id| scene && p.sound && p.connected.contains(id) && self.players.deaf().is_none());
        let turn = {
            let mut m = self.measured.lock().unwrap_or_else(PoisonError::into_inner);
            if m.1 == wanted {
                return;
            }
            *m = (m.0 + 1, wanted);
            m.0
        };
        let (me, app) = (self.clone(), app.clone());
        std::thread::spawn(move || {
            let _one = me.measuring.lock().unwrap_or_else(PoisonError::into_inner);
            let still = || me.measured.lock().unwrap_or_else(PoisonError::into_inner).0 == turn;
            if still() {
                me.players.unlisten();
            }
            let Some(id) = wanted else { return };
            // A player that has just begun is known to Core Audio only a moment later.
            for _ in 0..6 {
                if !still() {
                    return;
                }
                if me.players.listen(id, loud(&me, &app)).is_ok() {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    fn stop(&self) {
        self.count_day(false);
        self.players.unwatch();
        *self.now() = Now::default();
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Heard::default();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Day {
    /// Year, month and day; without one the latest day with music.
    day: Option<String>,
}

/// A day of music as one would write it into a diary: the hour, the song, and a star where it became a favourite. The
/// same song twice in a row is one line.
fn diary(day: &str, songs: &[ol_storage::Song], offset: i32) -> String {
    use ol_storage::SongEvent::{Heard, Liked, Unliked};
    let mut lines: Vec<(String, String, bool)> = Vec::new();
    for s in songs {
        let name = if s.artist.is_empty() { s.title.clone() } else { format!("{} - {}", s.title, s.artist) };
        let known = lines.iter().rposition(|l| l.1 == name);
        match (s.what, known) {
            (Liked | Unliked, Some(i)) => lines[i].2 = s.what == Liked,
            (Unliked, None) => {}
            (Heard, Some(i)) if i + 1 == lines.len() => {}
            (what, _) => lines.push((ol_core::wall_clock(&s.at, offset).unwrap_or_default(), name, what == Liked)),
        }
    }
    let part = |n: usize| day.split('-').nth(n).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let mut text = format!("{}년 {}월 {}일에 들은 음악\n", part(0), part(1), part(2));
    for (at, name, star) in lines {
        text += &format!("{at} {name}{}\n", if star { " ★" } else { "" });
    }
    text
}

/// Passes the levels on to the scene, and to nobody else. They come thirty times a second, and the louder of two goes on:
/// what lies between them the scene makes up by itself.
fn loud(me: &Arc<Ambient>, app: &AppHandle) -> ol_core::player::LevelListener {
    let (me, app) = (Arc::downgrade(me), app.clone());
    let (count, quiet, seen) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(true));
    let kept = Mutex::new(None);
    Arc::new(move |levels| {
        let Some(me) = me.upgrade() else { return };
        // Behind windows that cover it all, nobody looks at it.
        if count.fetch_add(1, Ordering::Relaxed) % 30 == 0 {
            seen.store(layer::is_seen(), Ordering::Relaxed);
        }
        let nothing = levels.iter().all(|l| *l == 0.0);
        let before = if nothing { quiet.fetch_add(1, Ordering::Relaxed) } else { quiet.swap(0, Ordering::Relaxed) };
        // Ten seconds of nothing while a song plays.
        let silent = nothing && before >= 300;
        if me.silent.swap(silent, Ordering::Relaxed) != silent {
            me.announce();
        }
        if !seen.load(Ordering::Relaxed) || (nothing && before > 1) {
            return;
        }
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        match kept.take() {
            None => *kept = Some(levels),
            Some(old) => {
                let louder: Levels = std::array::from_fn(|i| f32::max(old[i], levels[i]));
                let _ = app.emit_to(LABEL, "ol:sound", louder);
            }
        }
    })
}

/// Starts or stops listening and shows or removes the layer, whatever the settings say now.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    let me = app.state::<Arc<Ambient>>().inner().clone();
    let live = me.app.is_enabled(ModuleId::Media) && !me.app.is_paused();
    if !live {
        me.stop();
        me.follow_sound(app, false);
        #[cfg(target_os = "macos")]
        if !me.app.is_enabled(ModuleId::Media) {
            ol_platform_macos::on_main(ol_platform_macos::backdrop::remove)?;
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
            return Ok(());
        }
        return layer::hide(app);
    }
    let p = me.prefs();
    let track = me.current();
    let playing = track.as_ref().is_some_and(|(_, t)| t.state == PlayState::Playing && !t.title.is_empty());
    #[cfg(windows)]
    let scene = {
        static GRACE: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        static WAS_PLAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let was = WAS_PLAYING.swap(playing && p.on, std::sync::atomic::Ordering::SeqCst);
        let mut since = GRACE.lock().unwrap_or_else(PoisonError::into_inner);
        let paused = track.as_ref().is_some_and(|(_, t)| t.state == PlayState::Paused && !t.title.is_empty());
        if playing || !p.on {
            *since = None;
        } else if was && since.is_none() {
            *since = Some(Instant::now());
            let h = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(3001));
                let _ = refresh(&h);
            });
        }
        p.on && (playing
            || (paused && !p.only_playing)
            || since.is_some_and(|start| start.elapsed() < Duration::from_secs(3)))
    };
    #[cfg(not(windows))]
    let scene = p.on && (!p.only_playing || playing);
    me.follow_sound(app, scene);
    if scene {
        let displays = me.app.platform.list_displays()?;
        let d = displays
            .iter()
            .find(|d| p.display.as_ref() == Some(&d.id))
            .or_else(|| displays.iter().find(|d| d.primary))
            .ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        layer::show(app, d.frame)
    } else {
        layer::hide(app)
    }
}

pub fn start(app: &AppHandle) -> AppResult<()> {
    let me = app.state::<Arc<Ambient>>().inner().clone();
    if me.app.is_enabled(ModuleId::Media) && !me.app.is_paused() {
        let handle = app.clone();
        let target = Arc::downgrade(&me);
        me.players.watch(Arc::new(move |id, track| {
            let (Some(me), app) = (target.upgrade(), handle.clone()) else { return };
            // Notifications arrive on the main thread, which must stay free.
            std::thread::spawn(move || me.heard(&app, id, track));
        }))?;
        me.read_photo();
        // What is already playing is only known by asking, and only connected players are asked.
        for id in me.prefs().connected {
            let (me, app) = (me.clone(), app.clone());
            std::thread::spawn(move || {
                if let Ok(t) = me.players.now(id) {
                    me.heard(&app, id, t);
                    me.fill();
                }
            });
        }
    }
    refresh(app)
}

#[cfg(target_os = "macos")]
mod layer {
    use super::*;
    use ol_core::window::Rect;
    use ol_platform_macos::{backdrop, on_main, panel};

    pub fn show(app: &AppHandle, area: Rect) -> AppResult<()> {
        if app.get_webview_window(LABEL).is_none() {
            let ui = |_| AppError::internal("음악 배경화면을 만들지 못했습니다.");
            let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#ambient".into()))
                .title("Ambient")
                .decorations(false)
                .skip_taskbar(true)
                .visible(false)
                .on_navigation(crate::shell::own_page)
                .build()
                .map_err(ui)?;
            w.with_webview(|view| {
                if let Some(m) = panel::main_thread() {
                    // SAFETY: Tauri hands out its live WKWebView, which is an NSView, for the duration of this call.
                    unsafe { backdrop::install(m, view.inner()) };
                }
            })
            .map_err(ui)?;
        }
        on_main(move |m| backdrop::show(m, area))?;
        listen(app)?;
        app.state::<Arc<App>>().bus.publish("ambient.visible", None, json!({ "visible": true }));
        Ok(())
    }
    /// Lets the pointer touch those parts of the scene, and only them, while it is there.
    pub fn listen(app: &AppHandle) -> AppResult<()> {
        let areas: Vec<Rect> = app
            .state::<Arc<Ambient>>()
            .areas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|a| Rect::new(a.x, a.y, a.w, a.h))
            .collect();
        let app = app.clone();
        on_main(move |m| {
            let seen = backdrop::is_visible(m);
            let tell = Arc::new(move |touch: backdrop::Touch, x: f64, y: f64| {
                // Only the page of the scene hears it; the main thread waits for nobody.
                let _ =
                    app.emit_to(LABEL, "ol:hand", json!({ "kind": touch.name(), "x": x, "y": y, "by": touch.by() }));
            });
            backdrop::catch(m, if seen { &areas } else { &[] }, tell);
        })
    }
    pub fn is_seen() -> bool {
        on_main(backdrop::is_seen).unwrap_or(false)
    }
    pub fn hide(app: &AppHandle) -> AppResult<()> {
        if on_main(backdrop::is_visible)? {
            on_main(backdrop::hide)?;
            app.state::<Arc<App>>().bus.publish("ambient.visible", None, json!({ "visible": false }));
        }
        Ok(())
    }
}
#[cfg(windows)]
mod layer {
    use super::*;
    use ol_core::window::Rect;
    use ol_platform_windows::backdrop;

    pub fn show(app: &AppHandle, area: Rect) -> AppResult<()> {
        let ui = |_| AppError::internal("음악 배경화면을 열지 못했습니다.");
        let window = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#ambient".into()))
                .title("Ambient")
                .decorations(false)
                .skip_taskbar(true)
                .focused(false)
                .focusable(false)
                .transparent(true)
                .always_on_bottom(true)
                .shadow(false)
                .resizable(false)
                .visible(false)
                .on_navigation(crate::shell::own_page)
                .build()
                .map_err(ui)?,
        };
        let h = window.hwnd().map_err(ui)?.0 as isize;
        let _guard = FADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        CLOSING.store(false, Ordering::SeqCst);
        app.state::<Arc<App>>().bus.publish("ambient.fade", None, json!({"on":true}));
        if !READY.load(Ordering::SeqCst) {
            return Ok(());
        }
        if !ATTACHED.swap(true, Ordering::SeqCst) {
            if let Err(e) = backdrop::show(h, area) {
                ATTACHED.store(false, Ordering::SeqCst);
                return Err(e);
            }
        } else {
            ol_platform_windows::overlay::put(h, area)?;
        }
        fade_to(h, true);
        wake(app, backdrop::is_seen(h));
        mind(app, h);
        Ok(())
    }
    /// Which watch counts, and whether the scene draws.
    static ATTACHED: AtomicBool = AtomicBool::new(false);
    static LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    static DIRECTION: AtomicBool = AtomicBool::new(false);
    static CYCLE: AtomicU64 = AtomicU64::new(0);
    fn fade_to(h: isize, on: bool) {
        if DIRECTION.swap(on, Ordering::SeqCst) == on {
            return;
        }
        let cycle = CYCLE.fetch_add(1, Ordering::SeqCst) + 1;
        let from = f64::from(LEVEL.load(Ordering::SeqCst)) / 255.;
        let goal = if on { 1. } else { 0. };
        let duration = if on { 0.60 } else { 0.40 };
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            loop {
                let t = (start.elapsed().as_secs_f64() / duration).min(1.);
                let v = from + (goal - from) * t * t * (3. - 2. * t);
                {
                    let _guard = FADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if CYCLE.load(Ordering::SeqCst) != cycle {
                        return;
                    }
                    let alpha = (255. * v).round() as u8;
                    backdrop::opacity(h, alpha);
                    LEVEL.store(alpha, Ordering::SeqCst);
                }
                if t >= 1. {
                    return;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        });
    }
    static READY: AtomicBool = AtomicBool::new(false);
    static CLOSING: AtomicBool = AtomicBool::new(false);
    static FADE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    pub fn ready(app: &AppHandle) {
        if !READY.swap(true, Ordering::SeqCst) {
            let _ = super::refresh(app);
        }
    }
    static TURN: AtomicU64 = AtomicU64::new(0);
    static AWAKE: AtomicBool = AtomicBool::new(false);
    /// The page draws, or rests and gives back what it holds on the graphics card.
    fn wake(app: &AppHandle, on: bool) {
        AWAKE.store(on, Ordering::SeqCst);
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.with_webview(move |view| {
                // SAFETY: the live page of this window, on its own thread, for the length of this call.
                let _ = unsafe { view.controller().SetIsVisible(on) };
            });
        }
        app.state::<Arc<App>>().bus.publish("ambient.visible", None, json!({ "visible": on }));
    }
    /// Behind windows that cover it nobody looks at it, and it rests until they are gone.
    fn mind(app: &AppHandle, h: isize) {
        let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
        let app = app.clone();
        std::thread::spawn(move || {
            let mut held = false;
            let mut last = None;
            let mut remote = backdrop::Remote::default();
            let _apt = ol_platform_windows::backdrop::automation();
            let mut check = Instant::now();
            loop {
                let awake = AWAKE.load(Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(if held {
                    24
                } else if awake {
                    48
                } else {
                    700
                }));
                if TURN.load(Ordering::SeqCst) != turn {
                    return;
                }
                if check.elapsed() >= Duration::from_millis(700) {
                    check = Instant::now();
                    let seen = backdrop::is_seen(h);
                    if seen != awake {
                        wake(&app, seen);
                    }
                }
                let ambient = app.state::<Arc<Ambient>>();
                let bounds = *ambient.remote.lock().unwrap_or_else(PoisonError::into_inner);
                let k = app.get_webview_window(LABEL).and_then(|w| w.scale_factor().ok()).unwrap_or(1.);
                let buttons = bounds
                    .filter(|_| awake && ambient.prefs().remote && !CLOSING.load(Ordering::SeqCst))
                    .map(|a| Rect::new(a.x * k, a.y * k, a.w * k, a.h * k));
                if let Some((kind, x, y)) = remote.poll(h, buttons) {
                    let _ = app.emit_to(LABEL, "ol:hand", json!({ "kind":kind, "x":x/k, "y":y/k, "by":0 }));
                }
                if let Some(icons) = remote.icon_changes(h) {
                    let _ = app.emit_to(LABEL, "ol:hand", json!({ "kind":"icons", "icons":icons, "scale":k }));
                }
                if !awake && !held {
                    continue;
                }
                let Some((x, y, down)) = backdrop::desktop_pointer(h, held) else {
                    last = None;
                    continue;
                };
                if last == Some((x, y, down)) {
                    continue;
                }
                let start = last.is_none_or(|(_, _, was_down)| !was_down);
                last = Some((x, y, down));
                let Some(w) = app.get_webview_window(LABEL) else { return };
                let scale = w.scale_factor().unwrap_or(1.0);
                let (x, y) = (f64::from(x) / scale, f64::from(y) / scale);
                if !held {
                    let ambient = app.state::<Arc<Ambient>>();
                    if !start
                        || !ambient
                            .areas
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .iter()
                            .any(|a| (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y))
                    {
                        continue;
                    }
                }
                let kind = if !down {
                    "up"
                } else if held {
                    "drag"
                } else {
                    "down"
                };
                held = down;
                let _ = app.emit_to(LABEL, "ol:hand", json!({ "kind": kind, "x": x, "y": y, "by": 0 }));
            }
        });
    }

    pub fn listen(_: &AppHandle) -> AppResult<()> {
        Ok(())
    }
    pub fn is_seen() -> bool {
        AWAKE.load(Ordering::SeqCst)
    }
    pub fn hide(app: &AppHandle) -> AppResult<()> {
        if let Some(window) = app.get_webview_window(LABEL) {
            let hwnd = window.hwnd().map_err(|_| AppError::internal("음악 배경화면을 찾지 못했습니다."))?;
            let _guard = FADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if CLOSING.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
            app.state::<Arc<App>>().bus.publish("ambient.fade", None, json!({"on":false}));
            let handle = app.clone();
            let h = hwnd.0 as isize;
            fade_to(h, false);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(415));
                let _guard = FADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if TURN.load(Ordering::SeqCst) == turn && CLOSING.load(Ordering::SeqCst) {
                    ATTACHED.store(false, Ordering::SeqCst);
                    LEVEL.store(0, Ordering::SeqCst);
                    let _ = backdrop::hide(h);
                    wake(&handle, false);
                }
            });
        }
        Ok(())
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
mod layer {
    use super::*;
    use ol_core::window::Rect;
    pub fn show(_: &AppHandle, _: Rect) -> AppResult<()> {
        Err(AppError::unsupported("음악 배경화면은 아직 Windows에서 사용할 수 없습니다."))
    }
    pub fn listen(_: &AppHandle) -> AppResult<()> {
        Ok(())
    }
    pub fn is_seen() -> bool {
        false
    }
    pub fn hide(_: &AppHandle) -> AppResult<()> {
        Ok(())
    }
}

fn on(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::Media), allowed_when_paused: false, ..spec }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let me = |h: &AppHandle| h.state::<Arc<Ambient>>().inner().clone();

    let h = handle.clone();
    r.register(on(read("media.status")), move |_, args| {
        #[derive(Deserialize)]
        struct Status {
            #[serde(default)]
            card: bool,
        }
        let status: Status = parse_args(args)?;
        let m = me(&h);
        #[cfg(target_os = "macos")]
        if status.card {
            if let Some((PlayerId::AppleMusic, t)) = m.current().filter(|(id, _)| m.prefs().connected.contains(id)) {
                let _ = m.favourite(PlayerId::AppleMusic, &t, None);
            }
        }
        if cfg!(windows) && status.card {
            if let Some((id, t)) = m.current().filter(|(_, t)| t.key == "spotify:desktop") {
                m.favourite(id, &t, None)?;
            }
        }
        let mut s = m.state();
        s["players"] = json!(m.players.list());
        #[cfg(windows)]
        if s["player"] == "system" {
            s["sourceApp"] = json!(ol_platform_windows::WinPlayers::source());
        }
        Ok(s)
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: ANYWHERE, ..on(write("media.control")) }, move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            player: Option<PlayerId>,
            action: PlayerAction,
        }
        let Args { player, action } = parse_args(args)?;
        let m = me(&h);
        let id = player.map_or_else(|| m.choose(), Ok)?;
        match action {
            PlayerAction::PlayPause => m.play_pause(id)?,
            _ => m.players.control(id, action)?,
        }
        // The first press at this computer connects: macOS has asked, and the answer was yes.
        if matches!(ctx.source, Source::LocalUi | Source::Hotkey) {
            m.connect(id)?;
        }
        Ok(m.read_back(&h, id))
    });
    let h = handle.clone();
    r.register(on(write("media.like")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let Args { on } = parse_args(args)?;
        let m = me(&h);
        let id = m.choose()?;
        let song = m.current().filter(|c| c.0 == id).map(|c| c.1);
        let song = song.ok_or_else(|| AppError::unsupported("재생 중인 곡이 없습니다."))?;
        m.favourite(id, &song, Some(on))?;
        Ok(m.state())
    });
    let h = handle.clone();
    r.register(on(read("media.playlists")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let m = me(&h);
        Ok(json!(m.players.playlists(m.choose()?)?))
    });
    // Puts the current song into a playlist.
    let h = handle.clone();
    r.register(on(write("media.add")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            playlist: String,
        }
        let Args { playlist } = parse_args(args)?;
        let m = me(&h);
        Ok(json!({ "outcome": m.players.add_to(m.choose()?, &playlist)? }))
    });
    let h = handle.clone();
    r.register(on(read("media.heard")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            limit: u32,
        }
        let Args { limit } = parse_args(args)?;
        Ok(json!(me(&h).app.store().songs(limit.min(2000), None)?))
    });
    // The archive: all days with music, and everything of one of them.
    let h = handle.clone();
    r.register(on(read("media.archive")), move |_, args| {
        let Day { day } = parse_args(args)?;
        let m = me(&h);
        let (days, offset) = (m.app.store().song_days(m.offset())?, m.offset());
        let day = day.or_else(|| days.first().map(|d| d.day.clone()));
        let songs = day.as_ref().map_or(Ok(Vec::new()), |d| m.app.store().songs_of(d, offset))?;
        let favourites = m.app.store().favourites()?;
        Ok(json!({ "days": days, "day": day, "songs": songs, "favourites": favourites }))
    });
    let h = handle.clone();
    r.register(on(write("media.copy_day")), move |_, args| {
        let day = parse_args::<Day>(args)?.day.ok_or_else(|| AppError::invalid("날짜를 고르세요."))?;
        let m = me(&h);
        let offset = m.offset();
        let songs = m.app.store().songs_of(&day, offset)?;
        if songs.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "그날 들은 음악이 없습니다."));
        }
        crate::system_commands::copy(diary(&day, &songs, offset))?;
        Ok(json!({ "copied": songs.len() }))
    });
    let h = handle.clone();
    r.register(on(write("media.play")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: i64,
        }
        let Args { id } = parse_args(args)?;
        let m = me(&h);
        let song = m.app.store().songs(1, Some(id))?.pop();
        let song = song.ok_or_else(|| AppError::new(ErrorCode::NotFound, "기록에 없는 곡입니다."))?;
        let player: PlayerId = parse_args(json!(song.player))?;
        m.players
            .play(player, &Wanted { title: song.title, artist: song.artist, key: song.key, list: String::new() })?;
        m.connect(player)?;
        Ok(m.read_back(&h, player))
    });
    let h = handle.clone();
    r.register(on(write("media.forget")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let m = me(&h);
        *m.day.lock().unwrap_or_else(PoisonError::into_inner) = Listened::default();
        m.count_day(m.current().is_some_and(|(_, t)| t.state == PlayState::Playing));
        let removed = m.app.store().forget_songs()?;
        m.app.store().set_setting(LAST_LIST, "")?;
        m.app.bus.publish("songs.changed", None, Value::Null);
        Ok(json!({ "removed": removed }))
    });
    // The scene lies behind the icons and gets no pointer, so it says which parts of it can be touched.
    let h = handle.clone();
    r.register(on(read("ambient.areas")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            #[serde(default)]
            ready: bool,
            remote: Option<Area>,
            areas: Vec<Area>,
        }
        let Args { areas, ready, remote } = parse_args(args)?;
        #[cfg(target_os = "macos")]
        let _ = ready;
        let fits = |a: &Area| {
            let sizes = (1.0..=4000.0).contains(&a.w) && (1.0..=1600.0).contains(&a.h);
            sizes && a.x.is_finite() && a.y.is_finite()
        };
        if areas.len() > 8 || !areas.iter().all(fits) {
            return Err(AppError::invalid("버튼의 위치가 올바르지 않습니다."));
        }
        *me(&h).remote.lock().unwrap_or_else(PoisonError::into_inner) =
            remote.filter(|a| fits(a) && a.w <= 220. && a.h <= 64.);
        *me(&h).areas.lock().unwrap_or_else(PoisonError::into_inner) = areas;
        #[cfg(windows)]
        if ready {
            layer::ready(&h);
        }
        layer::listen(&h)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("media.seek")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            seconds: f64,
        }
        let Args { seconds } = parse_args(args)?;
        let m = me(&h);
        let (id, track) = m.current().ok_or_else(|| AppError::new(ErrorCode::NotFound, "재생 중인 곡이 없습니다."))?;
        // Not onto the very end: that would already be the next song.
        let last = track.seconds.map_or(86_400.0, |s| (s - 1.0).max(0.0));
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(AppError::invalid("재생할 위치가 올바르지 않습니다."));
        }
        m.players.seek(id, seconds.min(last))?;
        Ok(m.read_back(&h, id))
    });
    // Connecting asks the player once, which makes macOS put its question to the user.
    let h = handle.clone();
    r.register(on(write("media.connect")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            player: PlayerId,
            connected: bool,
        }
        let Args { player, connected } = parse_args(args)?;
        let m = me(&h);
        let mut p = m.prefs();
        p.connected.retain(|c| *c != player);
        if connected {
            let track = match m.players.now(player) {
                Ok(t) => Some(t),
                // Nothing playing is still a working connection.
                Err(e)
                    if e.code == ErrorCode::NotFound
                        && m.players.list().iter().any(|i| i.id == player && i.running) =>
                {
                    None
                }
                Err(e) => return Err(e),
            };
            p.connected.push(player);
            m.save(p)?;
            if let Some(t) = track {
                m.heard(&h, player, t);
                m.fill();
            }
        } else {
            m.save(p)?;
        }
        m.announce();
        Ok(m.state())
    });
    let h = handle.clone();
    r.register(on(write("ambient.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            on: Option<bool>,
            scene: Option<Scene>,
            framing: Option<Framing>,
            display: Option<String>,
            only_playing: Option<bool>,
            browser_music: Option<bool>,
            detail: Option<Detail>,
            ground: Option<Ground>,
            swatch: Option<String>,
            words: Option<Words>,
            season: Option<Season>,
            sound: Option<bool>,
            remote: Option<bool>,
            history: Option<bool>,
        }
        let a: Args = parse_args(args)?;
        let m = me(&h);
        let mut p = m.prefs();
        if let Some(why) = m.players.deaf().filter(|_| a.sound == Some(true)) {
            return Err(AppError::unsupported(why));
        }
        p.on = a.on.unwrap_or(p.on);
        p.scene = a.scene.unwrap_or(p.scene);
        p.framing = a.framing.unwrap_or(p.framing);
        p.browser_music = a.browser_music.unwrap_or(p.browser_music);
        p.only_playing = a.only_playing.unwrap_or(p.only_playing);
        p.detail = a.detail.unwrap_or(p.detail);
        p.ground = a.ground.unwrap_or(p.ground);
        if let Some(hex) = a.swatch {
            let valid = hex.len() == 7 && hex.starts_with('#') && hex[1..].bytes().all(|b| b.is_ascii_hexdigit());
            if !hex.is_empty() && !valid {
                return Err(AppError::invalid("색상 코드를 확인하세요."));
            }
            p.swatch = (!hex.is_empty()).then(|| hex.to_ascii_uppercase());
        }
        p.words = a.words.unwrap_or(p.words);
        p.season = a.season.unwrap_or(p.season);
        p.sound = a.sound.unwrap_or(p.sound);
        p.remote = a.remote.unwrap_or(p.remote);
        p.history = a.history.unwrap_or(p.history);
        if let Some(d) = a.display {
            p.display = Some(d).filter(|d| !d.is_empty());
        }
        #[cfg(windows)]
        let reread = p.browser_music != m.prefs().browser_music;
        m.save(p)?;
        #[cfg(windows)]
        if reread {
            if let Ok(t) = m.players.now(PlayerId::System) {
                m.heard(&h, PlayerId::System, t);
            }
        }
        m.announce();
        refresh(&h)?;
        m.fill();
        Ok(m.state())
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..on(write("ambient.toggle")) }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        let m = me(&h);
        let mut p = m.prefs();
        p.on = !p.on;
        m.save(p)?;
        m.announce();
        refresh(&h)?;
        Ok(m.state())
    });
    let h = handle.clone();
    r.register(on(write("ambient.photo")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            remove: bool,
        }
        let m = me(&h);
        let mut p = m.prefs();
        if parse_args::<Args>(args)?.remove {
            // Only our note of where it is; the picture file stays.
            p.photo = None;
        } else {
            let picked = rfd::FileDialog::new()
                .set_title("배경에 넣을 사진 선택")
                .add_filter("사진", &["png", "jpg", "jpeg", "webp", "heic", "gif", "tif", "tiff", "bmp"])
                .pick_file();
            let Some(path) = picked else { return Ok(m.state()) };
            let (kind, _) = ol_file::sniff::of_file(&path)?;
            images::load(&path, kind, &*crate::file_commands::native())?;
            p.photo = Some(path);
        }
        m.save(p)?;
        m.read_photo();
        m.announce();
        Ok(m.state())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_month_has_a_season() {
        assert_eq!(
            [1, 4, 7, 10, 12].map(season_of),
            [Season::Winter, Season::Spring, Season::Summer, Season::Autumn, Season::Winter]
        );
        assert!((1..=12).contains(&month_now()));
    }
    #[test]
    fn everything_is_off_until_chosen() {
        let p = Prefs::default();
        assert!(!p.on && p.photo.is_none() && !p.sound);
        // On Windows the music there is already connected, but nothing is drawn before it is chosen.
        assert_eq!(p.connected.is_empty(), !cfg!(windows));
    }
    #[test]
    fn earlier_settings_stay_and_earlier_scenes_are_known() {
        for (old, now) in [
            ("glow", Scene::Color),
            ("day_studio", Scene::Glass),
            ("night_studio", Scene::Glass),
            ("record_focus", Scene::Glass),
            ("glass", Scene::Glass),
        ] {
            let p: Prefs = serde_json::from_value(
                json!({ "on": true, "scene": old, "lyrics": "wall", "connected": ["apple_music"] }),
            )
            .unwrap();
            assert_eq!((p.scene, p.detail, p.ground), (now, Detail::Fine, Ground::Dark));
            assert!(p.on && p.history && !p.sound && p.connected == [PlayerId::AppleMusic]);
        }
        assert_eq!(json!(Scene::Glass), "glass");
    }

    fn song(title: &str, state: PlayState, seconds: f64) -> Track {
        Track { state, title: title.into(), seconds: Some(seconds), ..Track::default() }
    }
    #[cfg(windows)]
    #[test]
    fn video_cancels_the_pending_archive_entry() {
        let mut h = Heard::default();
        let track = song("A", PlayState::Playing, 180.);
        assert_eq!(h.news(0., PlayerId::System, &track), Some(30.));
        let video = Track { excluded_from_music: true, ..track };
        assert_eq!(h.news(29., PlayerId::System, &video), None);
        assert!(h.due(32.).is_none());
    }

    #[test]
    fn cards_go_back_one_place() {
        let mut n = Now::default();
        for (i, title) in ["A", "B", "C", "B"].iter().enumerate() {
            n.step(i as u64, &song(title, PlayState::Playing, 180.));
        }
        assert_eq!(n.recent.iter().map(|p| p.seq).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(n.ahead[0].seq, 2);
    }

    #[test]
    fn delayed_pictures_keep_their_place() {
        let mut first = song("A", PlayState::Playing, 180.);
        first.album = "one".into();
        let mut other = song("B", PlayState::Playing, 180.);
        other.album = "one".into();
        let mut rows = playback_order(&playback_order(&[], 1, &first), 2, &other);
        rows[1].cover = Some("first".into());
        assert!(rows[0].cover.is_none());
        let back = playback_order(&rows, 3, &first);
        assert_eq!(back[0].cover.as_deref(), Some("first"));
        assert_eq!(back[1].song.title, "B");
        assert_eq!(back[2].seq, 1);
    }

    #[test]
    fn a_song_counts_after_half_a_minute_or_half_of_it() {
        use PlayState::{Paused, Playing};
        const M: PlayerId = PlayerId::AppleMusic;
        let mut h = Heard::default();
        assert_eq!(h.news(0.0, M, &song("a", Playing, 200.0)), Some(30.0));
        assert!(h.due(29.0).is_none());
        // The pause does not count.
        assert_eq!(h.news(20.0, M, &song("a", Paused, 200.0)), None);
        assert!(h.due(500.0).is_none());
        assert_eq!(h.news(500.0, M, &song("a", Playing, 200.0)), Some(10.0));
        assert_eq!(h.due(510.0).unwrap().1.title, "a");
        assert!(h.due(520.0).is_none(), "only once");
        assert_eq!(h.news(521.0, M, &song("a", Playing, 200.0)), None);
        // A short one, and one that was skipped.
        assert_eq!(h.news(600.0, M, &song("b", Playing, 40.0)), Some(20.0));
        assert_eq!(h.news(605.0, M, &song("c", Playing, 100.0)), Some(30.0));
        assert!(h.due(620.0).is_none());
        assert_eq!(h.due(635.0).unwrap().1.title, "c");
        assert_eq!(h.news(700.0, M, &Track { state: Playing, ..Track::default() }), None);
    }
    #[test]
    fn the_position_goes_on_while_it_plays() {
        let at = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
        let known = |state, position| {
            let track = Track { position, ..song("a", state, 100.0) };
            Known { id: PlayerId::AppleMusic, track, at }.track().position
        };
        assert!((known(PlayState::Playing, Some(5.0)).unwrap() - 15.0).abs() < 1.0);
        assert_eq!(known(PlayState::Paused, Some(5.0)), Some(5.0));
        assert_eq!(known(PlayState::Playing, Some(95.0)), Some(100.0));
        assert_eq!(known(PlayState::Playing, None), None);
    }
    #[test]
    fn a_day_reads_like_a_page_of_a_diary() {
        use ol_storage::{Song, SongEvent};
        let song = |at: &str, title: &str, what| Song {
            at: at.into(),
            title: title.into(),
            artist: "가수".into(),
            what,
            ..Song::default()
        };
        let day = [
            song("2026-12-25T23:05:09.12Z", "하나", SongEvent::Heard),
            song("2026-12-25T23:09:00Z", "하나", SongEvent::Heard),
            song("2026-12-25T23:10:00Z", "하나", SongEvent::Liked),
            song("2026-12-26T00:00:00Z", "둘", SongEvent::Heard),
            song("2026-12-26T00:01:00Z", "둘", SongEvent::Liked),
            song("2026-12-26T00:02:00Z", "둘", SongEvent::Unliked),
            song("2026-12-26T01:00:00Z", "하나", SongEvent::Heard),
        ];
        assert_eq!(
            diary("2026-12-26", &day, 540),
            "2026년 12월 26일에 들은 음악\n08:05 하나 - 가수 ★\n09:00 둘 - 가수\n10:00 하나 - 가수\n"
        );
    }
    #[test]
    fn a_day_adds_up_what_played_and_the_next_begins_at_nothing() {
        let mut d = Listened::default();
        d.news(0.0, 5, true);
        d.news(100.0, 5, false);
        // A long pause does not count.
        d.news(500.0, 5, true);
        assert_eq!(d.sum(530.0), 130.0);
        d.news(530.0, 5, true);
        assert_eq!(d.sum(540.0), 140.0);
        // What was stored knows nothing of a song that plays.
        let kept: Listened = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!((kept.seconds, kept.since), (130.0, None));
        d.news(600.0, 6, true);
        assert_eq!(d.sum(605.0), 5.0);
    }
}
