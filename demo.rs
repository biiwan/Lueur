//! Faux moteur avec une bibliothèque inventée, pour travailler l'interface sans compte.

use crate::{config::Config, engine, lyrics, model::*, queue::Queue};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const NAMES: &[(&str, &str, &str, u32)] = &[
    ("Marée basse", "Lune Ferrand", "Les Heures creuses", 214),
    ("Néons sous la pluie", "Atelier Nord", "Périphérique", 187),
    ("Ce qu'il reste du soir", "Camille Osterman", "Chambre 12", 251),
    ("Paper Lanterns", "The Quiet Freight", "Slow Harbour", 233),
    ("Diagonale", "Atelier Nord", "Périphérique", 198),
    ("Sous les tilleuls", "Lune Ferrand, Ivo Marques", "Les Heures creuses", 276),
    (
        "Un titre vraiment très long pour vérifier que la ligne se coupe proprement",
        "Collectif des Longs Noms de Scène Impossibles",
        "Compilation des titres interminables, volume 4",
        342,
    ),
    ("夜の環状線", "Kaori Minase", "都市の余白", 205),
    ("Contre-jour", "Camille Osterman", "Chambre 12", 164),
    ("Salt & Static", "The Quiet Freight", "Slow Harbour", 221),
];

fn tracks(seed: usize, n: usize) -> Vec<TrackRef> {
    (0..n)
        .map(|i| {
            let (name, artists, album, s) = NAMES[(i * 3 + seed) % NAMES.len()];
            Arc::new(Track {
                uri: format!("spotify:track:{seed}-{i}"),
                name: name.into(),
                artists: artists.into(),
                main_artist: artists.split(',').next().unwrap_or("").into(),
                artist_uri: format!("spotify:artist:{artists}"),
                album: album.into(),
                album_uri: format!("spotify:album:{album}"),
                duration_ms: s * 1000,
                cover_small: Some(format!("demo:{album}")),
                cover_large: Some(format!("demo:{album}")),
                cover_xl: Some(format!("demo:{album}")),
                ..Default::default()
            })
        })
        .collect()
}

const LRC: &str = "[00:00.00]\n[00:03.00]Le port s'est vidé sans un bruit\n[00:07.00]Les bateaux dorment sur le flanc\n[00:11.00]On a rangé l'été d'un geste\n[00:15.00]Et le sel est resté longtemps\n[00:19.50]\n[00:26.00]Marée basse, on voit le fond\n[00:30.00]Tout ce qu'on avait laissé là\n[00:34.00]Deux chaises, un vieux ballon\n[00:38.00]Et la trace de nos pas";

pub fn spawn(cfg: Config, ctx: egui::Context) -> (UnboundedSender<Cmd>, std::sync::mpsc::Receiver<Ev>) {
    let (tx, mut cmds) = unbounded_channel();
    let (ui, rx) = engine::demo_channel(ctx);
    std::thread::spawn(move || {
        let mut q = Queue::default();
        q.repeat = cfg.repeat;
        let (mut status, mut pos, mut src) = (Status::Stopped, (0u32, Instant::now()), String::new());
        if std::env::var("LUEUR_LOGIN").is_ok() {
            ui.send(Ev::Auth(Auth::LoggedOut));
        } else {
            ui.send(Ev::Auth(Auth::Ready { user: "demo".into() }));
        }
        let names = [
            "Trajet du matin",
            "Concentration",
            "Dimanche",
            "À écouter plus tard",
            "Cuisine",
            "Courir",
            "2019",
            "Pour la route de nuit et les longs trajets",
            "Découvertes",
        ];
        ui.send(Ev::Playlists(
            names
                .iter()
                .map(|n| PlaylistRef {
                    uri: format!("spotify:playlist:{n}"),
                    name: n.to_string(),
                    cover: (n.len() % 3 != 0).then(|| format!("demo:{n}")),
                })
                .collect(),
        ));
        loop {
            let mut tries = 0;
            let mut start = None;
            match cmds.try_recv() {
                Ok(c) => match c {
                    Cmd::Quit => break,
                    Cmd::Login => ui.send(Ev::Auth(Auth::WaitingBrowser)),
                    Cmd::CancelLogin | Cmd::Logout => ui.send(Ev::Auth(Auth::LoggedOut)),
                    Cmd::Open { uri } => {
                        let t = tracks(uri.len(), if uri.contains("collection") { 3000 } else { 24 });
                        let n = t.len();
                        for (i, c) in t.chunks(1000).enumerate() {
                            ui.send(Ev::Tracks {
                                uri: uri.clone(),
                                tracks: c.to_vec(),
                                first: i == 0,
                                done: (i + 1) * 1000 >= n,
                            });
                            std::thread::sleep(Duration::from_millis(300));
                        }
                    }
                    Cmd::Search(query) => {
                        let r = if query == "erreur" {
                            Err("test".into())
                        } else if query == "zzz" {
                            Ok(vec![])
                        } else {
                            Ok(tracks(query.len(), 30))
                        };
                        ui.send(Ev::Search { query, result: r });
                    }
                    Cmd::Play { .. } if std::env::var("LUEUR_REFUS").is_ok() => ui.send(Ev::KeyDenied),
                    Cmd::Play { tracks, index, source } => {
                        src = source;
                        start = Some(q.set(tracks, index));
                    }
                    Cmd::Extend(t) => q.extend(&t),
                    Cmd::Toggle => {
                        let p = if status == Status::Playing {
                            pos.0 + pos.1.elapsed().as_millis() as u32
                        } else {
                            pos.0
                        };
                        pos = (p, Instant::now());
                        status = if status == Status::Playing { Status::Paused } else { Status::Playing };
                    }
                    Cmd::Next => start = Some(q.next(false)),
                    Cmd::Prev => start = Some(q.prev()),
                    Cmd::Seek(ms) => pos = (ms, Instant::now()),
                    Cmd::Shuffle(s) => q.set_shuffle(s),
                    Cmd::Repeat(r) => q.repeat = r,
                    Cmd::Enqueue(t) => q.enqueue(t),
                    Cmd::PlayQueued(i) => start = Some(q.play_queued(i)),
                    Cmd::RemoveQueued(i) => q.remove_queued(i),
                    Cmd::SkipTo(i) => start = Some(q.skip_to(i)),
                    Cmd::Lyrics(t) => ui.send(Ev::Lyrics {
                        uri: t.uri.clone(),
                        lyrics: Ok(lyrics::Lyrics { lines: demo_lines(), synced: true, instrumental: false }),
                    }),
                    Cmd::Config(c) => {
                        if c.engine == crate::config::EngineKind::Soloist {
                            ui.send(Ev::Soloist(SoloistState::Missing));
                        }
                        if false {
                            ui.send(Ev::KeyDenied);
                        }
                        continue;
                    }
                    // Déroule l'assistant Soloist pour en voir chaque étape.
                    Cmd::SoloistInstall => {
                        for i in 0..=20 {
                            ui.send(Ev::Soloist(SoloistState::Installing(i as f32 / 20.0)));
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        ui.send(Ev::Soloist(SoloistState::NeedsKey));
                    }
                    Cmd::SoloistKey(_) => {
                        ui.send(Ev::Soloist(SoloistState::NeedsPairing));
                    }
                    // Premier essai sans succès, second réussi, pour voir les deux.
                    Cmd::SoloistLink => {
                        use crate::model::Link::*;
                        tries += 1;
                        for l in [Opening, Looking, if tries == 1 { NoDevice } else { Connecting }] {
                            ui.send(Ev::Link(l));
                            std::thread::sleep(Duration::from_secs(2));
                        }
                        if tries > 1 {
                            ui.send(Ev::Soloist(SoloistState::Ready));
                        }
                    }
                    _ => continue,
                },
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(30));
                    let end = q.current().map_or(u32::MAX, |t| t.duration_ms);
                    if status == Status::Playing && pos.0 + pos.1.elapsed().as_millis() as u32 >= end {
                        start = Some(q.next(true));
                    } else {
                        continue;
                    }
                }
            }
            if let Some(t) = start {
                pos = (0, Instant::now());
                status = if t.is_some() { Status::Playing } else { Status::Stopped };
            }
            ui.send(Ev::Playback(Playback {
                track: q.current().cloned(),
                status,
                pos_ms: pos.0,
                at: pos.1,
                shuffle: q.shuffle(),
                repeat: q.repeat,
                user_queue: q.user(),
                upcoming: q.upcoming(50),
                source: src.clone(),
            }));
        }
    });
    (tx, rx)
}

/// Paroles inventées : mot à mot, sauf si LUEUR_LIGNES est défini.
fn demo_lines() -> Vec<lyrics::Line> {
    let mut l = lyrics::parse_lrc(LRC, 214_000);
    if std::env::var("LUEUR_LIGNES").is_err() {
        for x in &mut l {
            x.words = x.estimated_words();
        }
    }
    l
}

/// Pochette abstraite tirée du nom.
pub fn cover(name: &str) -> image::RgbImage {
    let h = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let f = |n: u32| (h >> n & 255) as f32 / 255.0;
    let base = f(0) * 360.0;
    let turn = 18.0 + 30.0 * f(8);
    let tone = |d: f32, s: f32, l: f32| crate::art::hsl(base + d, s * 0.7, l);
    let cols =
        [tone(0.0, 0.5, 0.3), tone(turn, 0.55, 0.38), tone(45.0 + turn, 0.7, 0.66), tone(-turn, 0.45, 0.2)];
    image::RgbImage::from_fn(300, 300, |x, y| {
        let (u, v) = (x as f32 / 300.0, y as f32 / 300.0);
        let d = ((u - 0.3 - 0.4 * f(4)).powi(2) + (v - 0.5).powi(2)).sqrt();
        let k = if d < 0.26 {
            2
        } else if d < 0.34 {
            3
        } else if (u * 2.0 + v * (1.0 + f(12))).fract() < 0.5 {
            0
        } else {
            1
        };
        let c = cols[k];
        image::Rgb([c.r(), c.g(), c.b()])
    })
}
