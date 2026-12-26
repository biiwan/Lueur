//! Statut Discord (« Écoute … »), dans son propre fil : Discord peut être fermé
//! ou lent sans gêner le reste.

use discord_rich_presence::{
    DiscordIpc, DiscordIpcClient,
    activity::{Activity, ActivityType, Assets, Timestamps},
};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq)]
pub struct Presence {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
}

impl Presence {
    /// Deux états identiques à une seconde près ne méritent pas un envoi.
    fn same(&self, o: &Self) -> bool {
        (self.start_ms - o.start_ms).abs() < 1500
            && Presence { start_ms: 0, end_ms: 0, ..self.clone() }
                == Presence { start_ms: 0, end_ms: 0, ..o.clone() }
    }
}

pub fn spawn() -> Sender<Option<Presence>> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("discord".into()).spawn(move || run(rx));
    tx
}

/// Discord exige entre 2 et 128 caractères.
fn fit(s: &str) -> String {
    let mut s: String = s.chars().take(128).collect();
    while s.chars().count() < 2 {
        s.push('\u{200b}');
    }
    s
}

fn run(rx: Receiver<Option<Presence>>) {
    let mut client: Option<(String, DiscordIpcClient)> = None;
    let mut want: Option<Presence> = None;
    let mut shown: Option<Presence> = None;
    let mut next_try = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(p) => want = p,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Ne garde que le dernier état si on a zappé plusieurs morceaux.
        while let Ok(p) = rx.try_recv() {
            want = p;
        }
        let up_to_date = match (&want, &shown) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same(b),
            _ => false,
        };
        if up_to_date || Instant::now() < next_try {
            continue;
        }
        if client.as_ref().is_some_and(|(id, _)| want.as_ref().is_some_and(|w| w.app_id != *id))
            && let Some((_, mut c)) = client.take()
        {
            let _ = c.close();
        }
        let Some(p) = &want else {
            if let Some((_, c)) = &mut client
                && c.clear_activity().is_err()
            {
                client = None;
            }
            shown = None;
            continue;
        };
        if client.is_none() {
            let mut c = DiscordIpcClient::new(&p.app_id);
            match c.connect() {
                Ok(()) => client = Some((p.app_id.clone(), c)),
                Err(e) => {
                    log::debug!("Discord indisponible : {e}");
                    next_try = Instant::now() + Duration::from_secs(15);
                    continue;
                }
            }
        }
        let Some((_, c)) = &mut client else { continue };
        let mut assets = Assets::new().large_text(fit(&p.album));
        if let Some(url) = &p.cover {
            assets = assets.large_image(url.as_str());
        }
        let activity = Activity::new()
            .activity_type(ActivityType::Listening)
            .details(fit(&p.title))
            .state(fit(&p.artist))
            .assets(assets)
            .timestamps(Timestamps::new().start(p.start_ms).end(p.end_ms));
        match c.set_activity(activity) {
            Ok(()) => {
                shown = want.clone();
                // Discord limite la fréquence des mises à jour.
                next_try = Instant::now() + Duration::from_secs(3);
            }
            Err(e) => {
                log::debug!("statut Discord refusé : {e}");
                client = None;
                shown = None;
                next_try = Instant::now() + Duration::from_secs(5);
            }
        }
    }
    if let Some((_, mut c)) = client {
        let _ = c.clear_activity();
        let _ = c.close();
    }
}
