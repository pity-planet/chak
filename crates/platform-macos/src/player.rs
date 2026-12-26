//! Music and Spotify on the Mac. Changes arrive as the notifications both apps broadcast; everything else goes through
//! their scripting interfaces, which macOS guards with its own Automation question.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNumber, NSObjectProtocol, NSString};
use ol_core::player::{
    Added, LevelListener, PlayState, PlayerAction, PlayerId, PlayerInfo, Players, Playlist, Track, TrackListener,
    Wanted,
};
use ol_core::{AppError, AppResult, ErrorCode};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

struct Token(Retained<ProtocolObject<dyn NSObjectProtocol>>);
// SAFETY: the token is only handed back to the notification centre, which is thread-safe.
unsafe impl Send for Token {}

#[derive(Default)]
pub struct MacPlayers {
    tokens: Mutex<Vec<Token>>,
    tap: Mutex<Option<crate::tap::Tap>>,
}

fn bundle(id: PlayerId) -> AppResult<&'static str> {
    match id {
        PlayerId::AppleMusic => Ok("com.apple.Music"),
        PlayerId::Spotify => Ok("com.spotify.client"),
        PlayerId::System => Err(AppError::unsupported("macOS에서는 다른 앱의 재생 정보를 확인할 수 없습니다.")),
    }
}

fn running(bundle: &str) -> bool {
    !NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle)).is_empty()
}

/// The whole script around a fixed body. Of what is handed over it knows only how many there are: they are `a1`, `a2`…
/// inside, so no name of a song can ever become part of the script.
fn wrap(bundle: &str, body: &str, handed: usize) -> String {
    let taken: String = (1..=handed).map(|n| format!("set a{n} to item {n} of argv\n")).collect();
    format!("on run argv\n{taken}tell application id \"{bundle}\"\n{body}\nend tell\nend run\n")
}

/// Runs a fixed script. A silent player cannot block us.
fn script(id: PlayerId, body: &str, handed: &[&str], limit: Duration) -> AppResult<Vec<u8>> {
    let bundle = bundle(id)?;
    // "tell application" would start the player, so look first.
    if !running(bundle) {
        return Err(AppError::new(ErrorCode::NotFound, "음악 앱이 열려 있지 않습니다."));
    }
    let failed = || AppError::internal("음악 앱을 조절하지 못했습니다.");
    let mut child = Command::new("/usr/bin/osascript")
        .arg("-")
        .args(handed)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| failed())?;
    let text = wrap(bundle, body, handed.len());
    child.stdin.take().ok_or_else(failed)?.write_all(text.as_bytes()).map_err(|_| failed())?;
    let (mut out, mut err) = (child.stdout.take().ok_or_else(failed)?, child.stderr.take().ok_or_else(failed)?);
    // Read on another thread: a cover picture is larger than the pipe.
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait().map_err(|_| failed())? {
            Some(s) => break s,
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::new(
                    ErrorCode::Timeout,
                    "음악 앱이 응답하지 않습니다. macOS의 권한 요청 창이 떠 있는지 확인하세요.",
                ));
            }
            None => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    if status.success() {
        return reader.join().map_err(|_| failed());
    }
    let mut message = String::new();
    let _ = err.read_to_string(&mut message);
    Err(if message.contains("-1743") {
        AppError::new(
            ErrorCode::PermissionDenied,
            "음악 앱을 조절할 권한이 없습니다. 시스템 설정 > 개인정보 보호 및 보안 > 자동화에서 허용하세요.",
        )
    } else if message.contains("-1728") || message.contains("-1719") {
        AppError::new(ErrorCode::NotFound, "재생 중인 곡이 없습니다.")
    } else {
        failed()
    })
}

const ASK: Duration = Duration::from_secs(60);
const QUICK: Duration = Duration::from_secs(5);

fn state_of(word: &str) -> PlayState {
    match word.to_ascii_lowercase().as_str() {
        "playing" => PlayState::Playing,
        "paused" => PlayState::Paused,
        _ => PlayState::Stopped,
    }
}

const NOW: &str = "set s to (player state as text)
set p to player position
set t to current track
set k to \"\"
try
set k to KEY of t
end try
set y to \"\"
try
set y to YEAR
end try
return s & linefeed & (name of t) & linefeed & (artist of t) & linefeed & (album of t) & linefeed & ((duration of t) as text) & linefeed & (p as text) & linefeed & k & linefeed & (y as text)";

/// What is tried to get music out of a player that has none loaded, in this order. Each is handed title, artist, playlist
/// and the names Apple's own list of favourites goes by.
const MUSIC: &[&str] = &[
    // What was paused last.
    "set n to name of current track
play",
    // The playlist that was heard last, from that song on.
    "if a3 is \"\" then error number -1728
set l to first playlist whose persistent ID is a3
try
play (first track of l whose name is a1 and artist is a2)
on error
play l
end try",
    "if a1 is \"\" then error number -1728
play (first track of library playlist 1 whose name is a1 and artist is a2)",
    "repeat with n in {a4, a5}
if (exists (first track of playlist (n as text))) then
play playlist (n as text)
return
end if
end repeat
error number -1728",
    "play (some track of library playlist 1 whose favorited is true)",
    "play library playlist 1",
];
/// Handed the address of the last song instead of its playlist.
const SPOTIFY: &[&str] = &["play", "if a3 is \"\" then error number -1728\nplay track a3"];
const FAVOURITES: [&str; 2] = ["즐겨찾는 노래", "Favorite Songs"];

const PLAY: &str = "try
play (first track of library playlist 1 whose persistent ID is a3)
return
end try
play (first track of library playlist 1 whose name is a1 and artist is a2)";
/// Older systems call it loved.
const LIKED: &str = "set t to current track
try
return (favorited of t) as text
on error
return (loved of t) as text
end try";
const LIKE: &str = "set t to current track
try
set favorited of t to true
delay 0.2
return (favorited of t) as text
on error
set loved of t to true
delay 0.2
return (loved of t) as text
end try";
/// A song that is no favourite any more falls out of the list of favourites, and when it was played from there the music
/// stops with it. Then the same song goes on from the library, at the same place.
const UNLIKE: &str = "set t to current track
set n to name of t
set r to artist of t
set p to player position
set was to (player state is playing)
set k to \"\"
try
set k to persistent ID of t
end try
try
set favorited of t to false
on error
set loved of t to false
end try
if was then
repeat 5 times
delay 0.3
set still to false
try
set still to (player state is playing) and (name of current track is n)
end try
if not still then exit repeat
end repeat
if not still then
try
play (first track of library playlist 1 whose persistent ID is k)
on error
try
play (first track of library playlist 1 whose name is n and artist is r)
on error
play
end try
end try
delay 0.2
try
if name of current track is n then set player position to p
end try
end if
end if
return \"false\"";
/// Handed the place in tenths of a second.
const SEEK: &str = "set player position to (a1 as integer) / 10";
const LISTS: &str = "set out to \"\"
repeat with l in (every user playlist whose smart is false and special kind is none)
set out to out & (persistent ID of l) & tab & (name of l) & linefeed
end repeat
return out";
/// A song that is only streamed has to be in the library before a playlist takes it. The answer says what is really in the
/// playlist afterwards, not what was asked for.
const ADD: &str = "set l to first user playlist whose persistent ID is a1
set t to current track
set n to name of t
set r to artist of t
if (exists (first track of l whose name is n and artist is r)) then return \"already\"
try
duplicate t to l
end try
repeat 4 times
if (exists (first track of l whose name is n and artist is r)) then return \"new\"
delay 0.3
end repeat
duplicate t to (first source whose kind is library)
repeat 12 times
if (exists (first track of library playlist 1 whose name is n and artist is r)) then
duplicate (first track of library playlist 1 whose name is n and artist is r) to l
exit repeat
end if
delay 0.5
end repeat
repeat 6 times
if (exists (first track of l whose name is n and artist is r)) then return \"new\"
delay 0.3
end repeat
return \"refused\"";

fn now_of(id: PlayerId) -> String {
    // Spotify has no word for the year.
    let (key, year) = if id == PlayerId::Spotify { ("spotify url", "\"\"") } else { ("persistent ID", "year of t") };
    NOW.replace("KEY", key).replace("YEAR", year)
}

/// One playlist to a line: what the player calls it, a tab, and its name.
fn lists(text: &str) -> Vec<Playlist> {
    let one = |l: &str| {
        let (id, name) = l.split_once('\t')?;
        (is_list(id) && !name.trim().is_empty()).then(|| Playlist { id: id.into(), name: name.trim().into() })
    };
    text.lines().filter_map(one).collect()
}
fn is_list(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn only_music(id: PlayerId) -> AppResult<()> {
    if id == PlayerId::AppleMusic {
        return Ok(());
    }
    Err(AppError::unsupported("즐겨찾기와 플레이리스트는 Apple Music에서만 사용할 수 있습니다."))
}

/// Eight lines: state, title, artist, album, length, position, key, year. Spotify counts the length in milliseconds.
fn parse(id: PlayerId, text: &str) -> Track {
    let mut l = text.lines();
    let mut next = || l.next().unwrap_or_default().trim().to_owned();
    let (state, title, artist, album) = (next(), next(), next(), next());
    let (length, position, key, year) = (next(), next(), next(), next());
    let number = |s: &str| s.replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    let seconds = number(&length).map(|n| if id == PlayerId::Spotify { n / 1000.0 } else { n });
    Track {
        state: state_of(&state),
        title,
        artist,
        album,
        year: year_of(&year),
        seconds,
        position: number(&position),
        key,
    }
}

/// Music says 0 when it does not know.
fn year_of(text: &str) -> Option<u16> {
    text.parse().ok().filter(|y| (1000..3000).contains(y))
}

fn from_notification(id: PlayerId, n: &NSNotification) -> Option<Track> {
    let info = n.userInfo()?;
    let get = |k: &str| info.objectForKey(&*NSString::from_str(k));
    let text = |k: &str| get(k).and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
    let number = |k: &str| get(k).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.as_f64());
    let (length, position, key) = match id {
        PlayerId::Spotify => (number("Duration"), number("Playback Position"), text("Track ID")),
        _ => {
            let key = get("PersistentID").and_then(|v| v.downcast::<NSNumber>().ok());
            (number("Total Time"), None, key.map(|n| format!("{:016X}", n.as_i64())).unwrap_or_default())
        }
    };
    Some(Track {
        state: state_of(&text("Player State")),
        title: text("Name"),
        artist: text("Artist"),
        album: text("Album"),
        year: number("Year").and_then(|y| year_of(&y.to_string())),
        seconds: length.map(|ms| ms / 1000.0),
        position,
        key,
    })
}

impl Players for MacPlayers {
    fn list(&self) -> Vec<PlayerInfo> {
        [(PlayerId::AppleMusic, "음악 (Apple Music)"), (PlayerId::Spotify, "Spotify")]
            .into_iter()
            .filter_map(|(id, name)| {
                let b = bundle(id).ok()?;
                let installed = NSWorkspace::sharedWorkspace()
                    .URLForApplicationWithBundleIdentifier(&NSString::from_str(b))
                    .is_some();
                Some(PlayerInfo { id, name, installed, running: running(b) })
            })
            .collect()
    }

    fn watch(&self, listener: TrackListener) -> AppResult<()> {
        self.unwatch();
        let center = NSDistributedNotificationCenter::defaultCenter();
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        for (id, name) in [
            (PlayerId::AppleMusic, "com.apple.Music.playerInfo"),
            (PlayerId::Spotify, "com.spotify.client.PlaybackStateChanged"),
        ] {
            let listener = listener.clone();
            let block = RcBlock::new(move |n: NonNull<NSNotification>| {
                // SAFETY: the notification is valid for the duration of the block.
                if let Some(t) = from_notification(id, unsafe { n.as_ref() }) {
                    listener(id, t);
                }
            });
            // SAFETY: a plain observer without an object filter or queue.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(name)), None, None, &block)
            };
            tokens.push(Token(token));
        }
        Ok(())
    }

    fn unwatch(&self) {
        let center = NSDistributedNotificationCenter::defaultCenter();
        for t in self.tokens.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            // SAFETY: exactly the observers added above.
            unsafe { center.removeObserver((*t.0).as_ref()) };
        }
    }

    fn now(&self, id: PlayerId) -> AppResult<Track> {
        let out = script(id, &now_of(id), &[], ASK)?;
        Ok(parse(id, &String::from_utf8_lossy(&out)))
    }

    fn start(&self, id: PlayerId, last: &Wanted) -> AppResult<()> {
        self.wake(id)?;
        let third = if id == PlayerId::Spotify { &last.key } else { &last.list };
        let handed = [&last.title, &last.artist, third.as_str(), FAVOURITES[0], FAVOURITES[1]];
        for step in if id == PlayerId::Spotify { SPOTIFY } else { MUSIC } {
            match script(id, step, &handed, ASK) {
                Ok(_) if self.plays_soon(id) => return Ok(()),
                Err(e) if matches!(e.code, ErrorCode::PermissionDenied | ErrorCode::Timeout) => return Err(e),
                _ => {}
            }
        }
        Err(AppError::new(ErrorCode::NotFound, "재생할 곡을 찾지 못했습니다. 음악 앱에서 한 곡을 재생하세요."))
    }

    fn play(&self, id: PlayerId, song: &Wanted) -> AppResult<()> {
        let body = if id == PlayerId::Spotify {
            if !song.key.starts_with("spotify:track:") {
                return Err(AppError::new(ErrorCode::NotFound, "이 곡은 여기서 재생할 수 없습니다."));
            }
            "play track a3"
        } else {
            PLAY
        };
        self.wake(id)?;
        script(id, body, &[&song.title, &song.artist, &song.key], ASK).map(drop).map_err(|e| {
            if e.code == ErrorCode::NotFound {
                return AppError::new(e.code, "보관함에 없는 곡은 여기서 재생할 수 없습니다.");
            }
            e
        })
    }

    fn list_now(&self, id: PlayerId) -> AppResult<String> {
        if id != PlayerId::AppleMusic {
            return Ok(String::new());
        }
        let out = script(id, "return persistent ID of current playlist", &[], QUICK)?;
        Ok(Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|l| is_list(l)).unwrap_or_default())
    }

    fn liked(&self, id: PlayerId) -> AppResult<Option<bool>> {
        if id != PlayerId::AppleMusic {
            return Ok(None);
        }
        let out = script(id, LIKED, &[], QUICK)?;
        Ok(String::from_utf8_lossy(&out).trim().parse().ok())
    }

    fn like(&self, id: PlayerId, on: bool) -> AppResult<()> {
        only_music(id)?;
        let out = script(id, if on { LIKE } else { UNLIKE }, &[], ASK)?;
        if String::from_utf8_lossy(&out).trim().parse() == Ok(on) {
            return Ok(());
        }
        Err(AppError::new(ErrorCode::PartialFailure, "음악 앱이 이 곡의 즐겨찾기를 바꾸지 않았습니다."))
    }

    fn playlists(&self, id: PlayerId) -> AppResult<Vec<Playlist>> {
        only_music(id)?;
        Ok(lists(&String::from_utf8_lossy(&script(id, LISTS, &[], ASK)?)))
    }

    fn add_to(&self, id: PlayerId, playlist: &str) -> AppResult<Added> {
        only_music(id)?;
        if !is_list(playlist) {
            return Err(AppError::invalid("플레이리스트를 찾을 수 없습니다."));
        }
        let refused =
            || AppError::new(ErrorCode::PartialFailure, "음악 앱이 이 곡을 플레이리스트에 추가하지 않았습니다.");
        let out = script(id, ADD, &[playlist], ASK).map_err(|e| match e.code {
            ErrorCode::Internal => refused(),
            _ => e,
        })?;
        match String::from_utf8_lossy(&out).trim() {
            "new" => Ok(Added::New),
            "already" => Ok(Added::Already),
            _ => Err(refused()),
        }
    }

    fn deaf(&self) -> Option<&'static str> {
        (!crate::tap::possible()).then_some("macOS 14.4부터 사용할 수 있습니다.")
    }
    fn listen(&self, id: PlayerId, listener: LevelListener) -> AppResult<()> {
        self.unlisten();
        let tap = crate::tap::Tap::start(bundle(id)?, listener)?;
        *self.tap.lock().unwrap_or_else(PoisonError::into_inner) = Some(tap);
        Ok(())
    }
    fn unlisten(&self) {
        let old = self.tap.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(old);
    }

    fn control(&self, id: PlayerId, action: PlayerAction) -> AppResult<()> {
        let body = match action {
            PlayerAction::PlayPause => "playpause",
            PlayerAction::Next => "next track",
            PlayerAction::Previous => "previous track",
        };
        script(id, body, &[], ASK).map(drop)
    }

    fn artwork(&self, id: PlayerId) -> AppResult<Option<Vec<u8>>> {
        if id != PlayerId::AppleMusic {
            // Spotify only offers a web address, and nothing here goes online without being asked.
            return Ok(None);
        }
        // The picture comes back as «data tdta89504E47…», so it needs no temporary file.
        let out = script(id, "if (count of artworks of current track) is 0 then return \"\"\nreturn raw data of artwork 1 of current track", &[], QUICK)?;
        Ok(unhex(&out).filter(|v| v.len() > 100))
    }

    fn seek(&self, id: PlayerId, seconds: f64) -> AppResult<()> {
        // Whole tenths as an argument: a number is written differently from language to language.
        let tenths = format!("{:.0}", (seconds * 10.0).max(0.0));
        script(id, SEEK, &[&tenths], QUICK).map(drop)
    }
}

impl MacPlayers {
    /// Opens the player out of sight when it is closed, and waits until it answers.
    fn wake(&self, id: PlayerId) -> AppResult<()> {
        let bundle = bundle(id)?;
        if !running(bundle) {
            crate::apps::launch_hidden(bundle)?;
        }
        // Music answers before its library is there, and would then find nothing to play.
        let ready = match id {
            PlayerId::AppleMusic => "if (count of playlists) is 0 then error number -600",
            _ => "return player state as text",
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match script(id, ready, &[], ASK) {
                Ok(_) => return Ok(()),
                Err(e) if matches!(e.code, ErrorCode::PermissionDenied | ErrorCode::Timeout) => return Err(e),
                Err(_) if Instant::now() > deadline => {
                    return Err(AppError::new(ErrorCode::Timeout, "음악 앱이 열리지 않습니다. 다시 시도하세요."))
                }
                Err(_) => std::thread::sleep(Duration::from_millis(400)),
            }
        }
    }
    /// A song that has to be fetched first takes a moment.
    fn plays_soon(&self, id: PlayerId) -> bool {
        (0..12).any(|_| {
            std::thread::sleep(Duration::from_millis(250));
            self.now(id).is_ok_and(|t| t.state == PlayState::Playing)
        })
    }
}

fn unhex(out: &[u8]) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(out);
    let inner = text.trim().strip_prefix("«data ")?.strip_suffix('»')?;
    let hex = inner.get(4..)?.as_bytes();
    hex.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_players_answer() {
        let t = parse(PlayerId::Spotify, "playing\n노래\n가수\n앨범\n215000\n12,5\n");
        assert_eq!(
            (t.state, t.title.as_str(), t.seconds, t.position),
            (PlayState::Playing, "노래", Some(215.0), Some(12.5))
        );
        for (said, year) in [("1998", Some(1998)), ("0", None), ("", None), ("missing value", None)] {
            let text = format!("playing\na\nb\nc\n200\n0\n0011223344556677\n{said}");
            assert_eq!(parse(PlayerId::AppleMusic, &text).year, year);
        }
        let t = parse(PlayerId::AppleMusic, "paused\na\nb\nc\nmissing value\n0");
        assert_eq!((t.state, t.seconds, t.position), (PlayState::Paused, None, Some(0.0)));
        assert_eq!(parse(PlayerId::Spotify, "").state, PlayState::Stopped);
        let t = parse(PlayerId::Spotify, "playing\na\nb\nc\n1000\n0\nspotify:track:1\n");
        assert_eq!(t.key, "spotify:track:1");
    }

    #[test]
    fn what_is_handed_over_stays_outside_the_script() {
        let text = wrap("com.apple.Music", "play a2", 2);
        assert!(text.starts_with("on run argv\nset a1 to item 1 of argv\nset a2 to item 2 of argv\ntell application"));
        assert!(!wrap("com.apple.Music", "play", 0).contains("item"));
        for id in ["", "ABC", "0123456789ABCDE\"", "0123456789ABCDEF0"] {
            assert_eq!(
                MacPlayers::default().add_to(PlayerId::AppleMusic, id).unwrap_err().code,
                ErrorCode::InvalidInput
            );
        }
    }

    #[test]
    fn playlists_are_read_line_by_line() {
        let l = lists("0123456789ABCDEF\t운동할 때\nbroken\n0123456789ABCDEF\t \n\nFEDCBA9876543210\ta\tb\n");
        assert_eq!(l.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["운동할 때", "a\tb"]);
        assert_eq!(l[0].id, "0123456789ABCDEF");
    }

    #[test]
    fn spotify_offers_neither_favourites_nor_playlists() {
        let p = MacPlayers::default();
        assert_eq!(p.liked(PlayerId::Spotify).unwrap(), None);
        assert_eq!(p.like(PlayerId::Spotify, true).unwrap_err().code, ErrorCode::Unsupported);
        assert_eq!(p.playlists(PlayerId::Spotify).unwrap_err().code, ErrorCode::Unsupported);
    }

    /// Only looks whether the words are known; nothing is run. By hand, since it needs the player on this Mac.
    #[test]
    #[ignore]
    fn every_script_for_music_can_be_read() {
        let now = now_of(PlayerId::AppleMusic);
        for body in MUSIC.iter().copied().chain([PLAY, LIKED, LIKE, UNLIKE, SEEK, LISTS, ADD, now.as_str()]) {
            let out = Command::new("/usr/bin/osacompile")
                .args(["-o", "/dev/null", "-e", &wrap("com.apple.Music", body, 5)])
                .output()
                .unwrap();
            assert!(out.status.success(), "{body}\n{}", String::from_utf8_lossy(&out.stderr));
        }
    }

    #[test]
    fn picture_data_is_decoded() {
        assert_eq!(unhex("«data tdta89504E47»\n".as_bytes()), Some(vec![0x89, 0x50, 0x4e, 0x47]));
        assert_eq!(unhex(b""), None);
        assert_eq!(unhex("«data tdtaZZ»".as_bytes()), None);
    }

    #[test]
    fn a_player_that_is_not_running_is_never_started() {
        for p in MacPlayers::default().list().into_iter().filter(|p| !p.running) {
            assert_eq!(MacPlayers::default().now(p.id).unwrap_err().code, ErrorCode::NotFound);
            assert!(!running(bundle(p.id).unwrap()));
        }
    }
}
