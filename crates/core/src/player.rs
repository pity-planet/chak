//! Music players the user already has. This app shows and steers them; it never plays anything itself.

use crate::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerId {
    AppleMusic,
    Spotify,
    /// Whatever the operating system reports as the current media session.
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    #[cfg(windows)]
    #[serde(skip)]
    pub excluded_from_music: bool,
    pub state: PlayState,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// When it came out, where the player says so.
    pub year: Option<u16>,
    pub seconds: Option<f64>,
    pub position: Option<f64>,
    /// What the player itself calls the song. Only ever handed back to it.
    #[serde(skip)]
    pub key: String,
}

/// A song to go on with, as far as it is known.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wanted {
    pub title: String,
    pub artist: String,
    pub key: String,
    /// The playlist it was heard in, by the name the player gives it.
    pub list: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
}

/// What became of a song that was to go into a playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Added {
    New,
    /// It was there already and is not put in twice.
    Already,
}

/// How loud four parts of the sound are, low to high, from 0 to 1, and 1 at a beat, fading after it.
pub type Levels = [f32; 5];
pub type LevelListener = Arc<dyn Fn(Levels) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlayerInfo {
    pub id: PlayerId,
    pub name: &'static str,
    pub installed: bool,
    pub running: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerAction {
    PlayPause,
    Next,
    Previous,
}

pub type TrackListener = Arc<dyn Fn(PlayerId, Track) + Send + Sync>;

fn missing<T>() -> AppResult<T> {
    Err(AppError::unsupported("이 운영체제에서는 아직 음악 앱을 연결할 수 없습니다."))
}

pub trait Players: Send + Sync {
    fn list(&self) -> Vec<PlayerInfo> {
        Vec::new()
    }
    /// Reports changes until `unwatch`. Event driven; must not poll.
    fn watch(&self, _listener: TrackListener) -> AppResult<()> {
        missing()
    }
    fn unwatch(&self) {}
    /// Asks a running player. Never opens one.
    fn now(&self, _id: PlayerId) -> AppResult<Track> {
        missing()
    }
    fn control(&self, _id: PlayerId, _action: PlayerAction) -> AppResult<()> {
        missing()
    }
    /// Starts music whatever state the player is in: opens it out of sight when it is closed, and finds something to
    /// play when nothing is loaded. Waits until it plays.
    fn start(&self, id: PlayerId, _last: &Wanted) -> AppResult<()> {
        self.control(id, PlayerAction::PlayPause)
    }
    /// Plays exactly this song, or says that the player cannot.
    fn play(&self, _id: PlayerId, _song: &Wanted) -> AppResult<()> {
        missing()
    }
    /// The playlist the current song is played from.
    fn list_now(&self, _id: PlayerId) -> AppResult<String> {
        Ok(String::new())
    }
    /// Whether the current song is a favourite; nothing where the player does not tell.
    fn liked(&self, _id: PlayerId) -> AppResult<Option<bool>> {
        Ok(None)
    }
    fn like(&self, _id: PlayerId, _on: bool) -> AppResult<()> {
        Err(AppError::unsupported("이 음악 앱에서는 즐겨찾기를 바꿀 수 없습니다."))
    }
    /// Playlists a song can be put into.
    fn playlists(&self, _id: PlayerId) -> AppResult<Vec<Playlist>> {
        Err(AppError::unsupported("이 음악 앱의 플레이리스트는 사용할 수 없습니다."))
    }
    fn add_to(&self, _id: PlayerId, _playlist: &str) -> AppResult<Added> {
        Err(AppError::unsupported("이 음악 앱의 플레이리스트는 사용할 수 없습니다."))
    }
    /// Why the sound of a player cannot be measured here, or nothing when it can.
    fn deaf(&self) -> Option<&'static str> {
        Some("이 운영체제에서는 사용할 수 없습니다.")
    }
    /// Measures how loud this player is until `unlisten`. No sound is kept anywhere.
    fn listen(&self, _id: PlayerId, _listener: LevelListener) -> AppResult<()> {
        missing()
    }
    fn unlisten(&self) {}
    /// Cover of the current track as an encoded picture, when the player hands it over without the network.
    fn artwork(&self, _id: PlayerId) -> AppResult<Option<Vec<u8>>> {
        Ok(None)
    }
    /// Goes on from another place of the current song.
    fn seek(&self, _id: PlayerId, _seconds: f64) -> AppResult<()> {
        Err(AppError::unsupported("이 음악 앱에서는 재생 위치를 바꿀 수 없습니다."))
    }
}
