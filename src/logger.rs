//! Journal dans un fichier, sans données de connexion. Il sert aussi à repérer
//! le refus de clé audio, que librespot ne signale que par un message.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::{
    fs::{self, File},
    io::Write,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Instant,
};

static KEY_DENIED: AtomicBool = AtomicBool::new(false);
static DENIED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Se réveille dès que Spotify refuse une clé audio.
pub async fn key_denied() {
    DENIED.notified().await;
}

/// Vrai si une clé audio a été refusée depuis le dernier appel.
pub fn take_key_denied() -> bool {
    KEY_DENIED.swap(false, Relaxed)
}

struct Logger {
    file: Option<Mutex<File>>,
    start: Instant,
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        let ours = m.target().starts_with("lueur");
        let lib = m.target().starts_with("librespot") || m.target().starts_with("spotify_player_librespot");
        // Le décodeur écrit une ligne par octet illisible : des milliers pour un seul refus.
        if m.target().starts_with("symphonia") {
            return m.level() <= Level::Error;
        }
        m.level()
            <= if ours {
                Level::Debug
            } else if lib {
                Level::Info
            } else {
                Level::Warn
            }
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let text = r.args().to_string();
        if r.target().ends_with("audio_key") && text.contains("error audio key") {
            KEY_DENIED.store(true, Relaxed);
            DENIED.notify_one();
        }
        let line =
            format!("{:9.3} {:5} {} {text}\n", self.start.elapsed().as_secs_f32(), r.level(), r.target());
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Some(f) = &self.file
            && let Ok(mut f) = f.lock()
        {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

pub fn path() -> std::path::PathBuf {
    crate::config::data_dir().join("lueur.log")
}

pub fn init() {
    let _ = fs::create_dir_all(crate::config::data_dir());
    let file = File::create(path()).ok().map(Mutex::new);
    let _ = log::set_boxed_logger(Box::new(Logger { file, start: Instant::now() }));
    log::set_max_level(LevelFilter::Debug);
    // Une panique dans un fil de fond doit laisser une trace.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panique : {info}");
        previous(info);
    }));
}
