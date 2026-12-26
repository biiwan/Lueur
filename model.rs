//! Types partagés entre le moteur et l'interface.

use std::{path::PathBuf, sync::Arc, time::Instant};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    /// Premier artiste seul, plus fiable pour chercher les paroles.
    pub main_artist: String,
    pub artist_uri: String,
    pub album: String,
    pub album_uri: String,
    pub cover_small: Option<String>,
    pub cover_large: Option<String>,
    /// 640 px, pour la vue paroles.
    pub cover_xl: Option<String>,
    pub duration_ms: u32,
    pub explicit: bool,
}

pub type TrackRef = Arc<Track>;

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistRef {
    pub uri: String,
    pub name: String,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Auth {
    /// Reconnexion avec la session enregistrée.
    Restoring,
    LoggedOut,
    WaitingBrowser,
    Connecting,
    Ready {
        user: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SoloistState {
    #[default]
    Off,
    /// Le programme n'a pas été trouvé.
    Missing,
    /// Téléchargement en cours, de 0 à 1.
    Installing(f32),
    InstallFailed(String),
    /// Installé, mais sans clé API.
    NeedsKey,
    Starting,
    /// Lancé, mais il faut le choisir une fois dans l'application Spotify.
    NeedsPairing,
    Ready,
    /// La clé enregistrée est refusée par Spotify.
    KeyRejected,
    Failed(String),
}

/// Où en est la liaison de Soloist au compte, faite dans l'appli Spotify du PC.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Link {
    #[default]
    Idle,
    /// Spotify s'ouvre, Lueur y cherche le bouton des appareils.
    Opening,
    /// Liste des appareils ouverte, « Lueur » n'y est pas encore.
    Looking,
    /// « Lueur » est choisi, Spotify et Soloist se parlent.
    Connecting,
    /// Pas de Spotify sur ce PC.
    NoApp,
    /// Bouton des appareils introuvable.
    NoButton,
    /// « Lueur » n'est pas apparu dans la liste.
    NoDevice,
    /// Choisi, mais la connexion n'a pas abouti.
    Broken,
}

impl Link {
    pub fn busy(self) -> bool {
        matches!(self, Self::Opening | Self::Looking | Self::Connecting)
    }
}

/// Photo de l'état de lecture envoyée à l'interface.
#[derive(Debug, Clone)]
pub struct Playback {
    pub track: Option<TrackRef>,
    pub status: Status,
    pub pos_ms: u32,
    pub at: Instant,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub user_queue: Vec<TrackRef>,
    pub upcoming: Vec<TrackRef>,
    pub source: String,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            track: None,
            status: Status::Stopped,
            pos_ms: 0,
            at: Instant::now(),
            shuffle: false,
            repeat: Repeat::Off,
            user_queue: vec![],
            upcoming: vec![],
            source: String::new(),
        }
    }
}

impl Playback {
    pub fn position(&self) -> u32 {
        let dur = self.track.as_ref().map_or(0, |t| t.duration_ms);
        let extra = if self.status == Status::Playing { self.at.elapsed().as_millis() as u32 } else { 0 };
        self.pos_ms.saturating_add(extra).min(dur)
    }
}

#[derive(Debug, Clone)]
pub enum Cmd {
    Login,
    CancelLogin,
    Logout,
    Refresh,
    Open {
        uri: String,
    },
    Search(String),
    Play {
        tracks: Vec<TrackRef>,
        index: Option<usize>,
        source: String,
    },
    /// Suite de la liste en cours, arrivée après le début de la lecture.
    Extend(Vec<TrackRef>),
    Toggle,
    Next,
    Prev,
    Seek(u32),
    Shuffle(bool),
    Repeat(Repeat),
    Enqueue(TrackRef),
    PlayQueued(usize),
    RemoveQueued(usize),
    SkipTo(usize),
    Lyrics(TrackRef),
    Config(Box<crate::config::Config>),
    SoloistInstall,
    SoloistKey(String),
    SoloistPath(PathBuf),
    SoloistRestart,
    /// Choisit Lueur dans l'appli Spotify de ce PC.
    SoloistLink,
    Quit,
}

#[derive(Debug, Clone)]
pub enum Ev {
    Auth(Auth),
    Playlists(Vec<PlaylistRef>),
    /// Image trouvée après coup pour une playlist qui n'en a pas.
    PlaylistCover {
        uri: String,
        url: String,
    },
    /// Morceaux d'une liste ; `done` passe à vrai avec le dernier lot.
    Tracks {
        uri: String,
        tracks: Vec<TrackRef>,
        first: bool,
        done: bool,
    },
    TracksFailed {
        uri: String,
        error: String,
    },
    Search {
        query: String,
        result: Result<Vec<TrackRef>, String>,
    },
    Playback(Playback),
    Lyrics {
        uri: String,
        lyrics: Result<crate::lyrics::Lyrics, String>,
    },
    Notice(String),
    /// Spotify refuse la lecture par le moteur intégré pour ce compte.
    KeyDenied,
    Soloist(SoloistState),
    Link(Link),
}

pub fn liked_uri(user: &str) -> String {
    format!("spotify:user:{user}:collection")
}

pub fn fmt_time(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
