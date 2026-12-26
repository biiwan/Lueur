//! Le moteur : session Spotify, file de lecture et choix du lecteur.
//! Il vit dans son propre fil ; l'interface lui envoie des `Cmd` et reçoit des `Ev`.

use crate::{
    audio::{DeviceSink, Output},
    config::{Config, EngineKind, Quality, cache_dir, secret},
    discord::{self, Presence},
    fader::Fader,
    link, logger, lyrics,
    model::*,
    queue::Queue,
    soloist::{self, SolEv, Soloist},
    spotify,
};
use librespot_core::{Session, SessionConfig, SpotifyUri, authentication::Credentials, cache::Cache};
use librespot_playback::{
    config::{Bitrate, NormalisationType, PlayerConfig},
    mixer::NoOpVolume,
    player::{Player, PlayerEvent, PlayerEventChannel},
};
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const REDIRECT: &str = "http://127.0.0.1:8898/login";
const REDIRECT_ADDR: &str = "127.0.0.1:8898";
const SCOPES: &[&str] = &[
    "streaming",
    "playlist-read",
    "playlist-read-private",
    "playlist-read-collaborative",
    "user-library-read",
    "user-read-private",
];
/// Durée des fondus courts, en millisecondes : on passe un morceau, on met en
/// pause, on se déplace dans le titre.
const SKIP_OUT: u32 = 650;
const SKIP_IN: u32 = 1100;
const PAUSE: u32 = 220;
const SEEK: u32 = 110;

/// Vrai quand la fin du morceau est assez proche pour baisser le son. La moitié du
/// fondu ferme un morceau, l'autre ouvre le suivant : aucun des deux moteurs ne
/// sait en jouer deux à la fois. Un titre très court y échappe.
fn closing(half: u32, pos: u32, dur: u32) -> bool {
    // Bien après la fin annoncée, c'est la durée qui était fausse.
    half > 0 && dur >= half * 4 && pos + half >= dur && pos < dur + 1500
}

/// Ce qui attend que le son soit descendu.
enum Due {
    Play(TrackRef, u32),
    Pause,
    Seek(u32),
}

async fn until(at: Option<Instant>) {
    match at {
        Some(t) => tokio::time::sleep_until(t.into()).await,
        None => std::future::pending().await,
    }
}

fn login_page() -> String {
    let page = "<!doctype html><meta charset=utf-8><title>Lueur</title>\
<body style=\"margin:0;height:100vh;display:grid;place-content:center;background:#121113;color:#edeae6;\
font:18px system-ui\"><p>{}</p>";
    page.replace("{}", t!("C'est bon. Tu peux fermer cet onglet et revenir dans Lueur."))
}

/// Envoi vers l'interface, qui se réveille à chaque message.
#[derive(Clone)]
pub struct Out {
    tx: std::sync::mpsc::Sender<Ev>,
    ctx: egui::Context,
}

impl Out {
    pub fn send(&self, e: Ev) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }
}

/// Résultats des tâches lancées à côté de la boucle principale.
enum Int {
    Token(Result<String, String>, u64),
    Connected(Result<Session, String>, bool),
    Retry(u64),
    Progress(f32),
    Link(u64, Link),
    Installed(Result<(), String>),
    /// Fin du dernier morceau de la liste, avec Soloist.
    SolEnd(u64),
    /// Niveau du fondu, quand il faut passer par le volume de Soloist.
    SolFade(f32),
}

#[cfg(feature = "demo")]
pub fn demo_channel(ctx: egui::Context) -> (Out, std::sync::mpsc::Receiver<Ev>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (Out { tx, ctx }, rx)
}

pub fn spawn(cfg: Config, ctx: egui::Context) -> (UnboundedSender<Cmd>, std::sync::mpsc::Receiver<Ev>) {
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let (tx, rx) = std::sync::mpsc::channel();
    let out = Out { tx, ctx };
    std::thread::Builder::new()
        .name("moteur".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("démarrage du moteur");
            rt.block_on(Engine::new(cfg, out).run(cmd_rx));
            rt.shutdown_timeout(Duration::from_millis(300));
        })
        .expect("démarrage du moteur");
    (cmd_tx, rx)
}

struct Engine {
    ui: Out,
    cfg: Config,
    int_tx: UnboundedSender<Int>,
    int_rx: Option<UnboundedReceiver<Int>>,
    cache: Option<Cache>,
    creds: Option<Credentials>,
    session: Option<Session>,
    connecting: bool,
    next_connect: Instant,
    backoff: u64,
    login_id: u64,

    output: Arc<Output>,
    player: Option<Arc<Player>>,
    events: Option<PlayerEventChannel>,
    /// Chargements envoyés dont le lecteur n'a pas encore accusé réception :
    /// les évènements reçus d'ici là parlent du morceau d'avant.
    pending: u32,
    failures: u32,
    retried: bool,
    load_id: u64,
    silent: bool,

    sol: Option<Soloist>,
    sol_rx: Option<UnboundedReceiver<SolEv>>,
    sol_ready: bool,
    sol_active: bool,
    /// Lancé depuis peu : la session enregistrée met quelques secondes à revenir.
    sol_since: Instant,
    sol_reinstalled: bool,
    /// Un morceau attend que Soloist soit prêt.
    sol_wanted: bool,
    /// Fin déjà programmée pour ce chargement.
    sol_ending: u64,
    /// On vient d'arrêter : Soloist peut encore lancer une suggestion.
    sol_hush: Option<Instant>,
    sol_awaiting: Option<Instant>,
    sol_uri: String,
    sol_queued: Option<String>,
    /// Dernier volume demandé à Soloist, en pour cent.
    sol_volume: u8,
    /// Le morceau suit le précédent : il monte en fondu.
    /// Part du fondu dans ce volume : 1, sauf sans mélangeur de Windows.
    sol_fade: f32,
    /// Soloist fait lui-même le fondu enchaîné, tant qu'on n'a pas constaté l'inverse.
    sol_blends: bool,
    /// Où reprendre le morceau demandé à Soloist.
    sol_from: u32,
    fader: Fader,
    due: Option<(Instant, Due)>,
    /// Le son descend parce que le morceau finit.
    closing: bool,
    /// Durée de la montée qui attend les premières notes, et depuis quand.
    opening: Option<(u32, Instant)>,
    link: Link,
    link_since: Instant,
    /// Mis à vrai pour arrêter la liaison en cours.
    link_stop: Arc<AtomicBool>,
    link_id: u64,
    /// La clé vient d'être donnée : la liaison part toute seule.
    link_auto: bool,

    queue: Queue,
    source: String,
    status: Status,
    pos: (u32, Instant),
    discord: std::sync::mpsc::Sender<Option<Presence>>,
}

/// Attend le prochain message, ou pour toujours s'il n'y a pas de canal.
async fn next<T>(rx: &mut Option<UnboundedReceiver<T>>) -> T {
    if let Some(r) = rx
        && let Some(v) = r.recv().await
    {
        return v;
    }
    std::future::pending().await
}

impl Engine {
    fn new(cfg: Config, ui: Out) -> Self {
        let (int_tx, int_rx) = unbounded_channel();
        let output = Output::new();
        output.set_volume(cfg.volume);
        let tx = int_tx.clone();
        let fader = Fader::new(output.clone(), move |v| {
            let _ = tx.send(Int::SolFade(v));
        });
        output.set_eq(cfg.eq_on.then_some(cfg.eq));
        let mut queue = Queue::default();
        queue.repeat = cfg.repeat;
        queue.set_shuffle(cfg.shuffle);
        let cache = Cache::new(None, None, Some(cache_dir().join("audio")), Some(512 << 20))
            .map_err(|e| log::warn!("cache audio indisponible : {e}"))
            .or_else(|()| Cache::new(None::<&str>, None, None, None))
            .ok()
            .map(Cache::with_memory_credentials);
        Self {
            ui,
            cfg,
            int_tx,
            int_rx: Some(int_rx),
            cache,
            creds: None,
            session: None,
            connecting: false,
            next_connect: Instant::now(),
            backoff: 1,
            login_id: 0,
            output,
            player: None,
            events: None,
            pending: 0,
            failures: 0,
            retried: false,
            load_id: 0,
            silent: false,
            sol: None,
            sol_rx: None,
            sol_ready: false,
            sol_active: false,
            sol_since: Instant::now(),
            sol_reinstalled: false,
            sol_wanted: false,
            sol_ending: 0,
            sol_hush: None,
            sol_awaiting: None,
            sol_uri: String::new(),
            sol_queued: None,
            sol_volume: 0,
            sol_fade: 1.0,
            sol_blends: true,
            sol_from: 0,
            fader,
            due: None,
            closing: false,
            opening: None,
            link: Link::Idle,
            link_since: Instant::now(),
            link_stop: Default::default(),
            link_id: 0,
            link_auto: false,
            queue,
            source: Default::default(),
            status: Status::Stopped,
            pos: (0, Instant::now()),
            discord: discord::spawn(),
        }
    }

    async fn run(mut self, mut cmds: UnboundedReceiver<Cmd>) {
        self.creds = secret::load().and_then(|b| serde_json::from_slice(&b).ok());
        if self.creds.is_some() {
            self.ui.send(Ev::Auth(Auth::Restoring));
            self.connect(true);
        } else {
            self.ui.send(Ev::Auth(Auth::LoggedOut));
        }
        if self.cfg.engine == EngineKind::Soloist {
            self.start_soloist();
        }
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut fade = tokio::time::interval(Duration::from_millis(50));
        fade.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                c = cmds.recv() => match c {
                    None | Some(Cmd::Quit) => break,
                    Some(c) => self.command(c).await,
                },
                e = next(&mut self.events) => self.player_event(e),
                e = next(&mut self.sol_rx) => self.soloist_event(e),
                () = logger::key_denied() => self.key_denied(),
                i = next(&mut self.int_rx) => self.internal(i),
                _ = tick.tick() => self.tick(),
                () = until(self.due.as_ref().map(|d| d.0)) => self.run_due(),
                _ = fade.tick(), if self.status == Status::Playing => self.watch_fade(),
            }
        }
        self.output.set_paused(true);
        if let Some(s) = &self.sol {
            s.pause();
        }
        // Windows retient le niveau de Soloist : on le lui rend avant de partir.
        tokio::time::sleep(Duration::from_millis(80)).await;
        self.fader.go(1.0, 0, 0);
        tokio::time::sleep(Duration::from_millis(40)).await;
        self.cfg.save();
        let _ = self.discord.send(None);
    }

    // ---- Connexion ------------------------------------------------------

    fn login(&mut self) {
        self.cancel_login();
        self.login_id += 1;
        let (id, tx) = (self.login_id, self.int_tx.clone());
        self.ui.send(Ev::Auth(Auth::WaitingBrowser));
        // L'attente du navigateur est bloquante : elle a son propre fil.
        std::thread::spawn(move || {
            // Laisse à une tentative annulée le temps de libérer le port.
            std::thread::sleep(Duration::from_millis(150));
            let client = librespot_oauth::OAuthClientBuilder::new(
                &SessionConfig::default().client_id,
                REDIRECT,
                SCOPES.to_vec(),
            )
            .open_in_browser()
            .with_custom_message(&login_page())
            .build();
            let token = client.and_then(|c| c.get_access_token());
            let _ = tx.send(Int::Token(token.map(|t| t.access_token).map_err(|e| e.to_string()), id));
        });
    }

    /// Débloque une attente en cours en lui envoyant une réponse sans code.
    fn cancel_login(&mut self) {
        self.login_id += 1;
        std::thread::spawn(|| {
            let addr = REDIRECT_ADDR.parse().expect("adresse");
            if let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(100)) {
                let _ = s.write_all(b"GET /login?error=cancelled HTTP/1.1\r\n\r\n");
            }
        });
    }

    fn connect(&mut self, restore: bool) {
        let Some(creds) = self.creds.clone() else { return };
        if self.connecting {
            return;
        }
        self.connecting = true;
        let config = SessionConfig { device_id: self.cfg.device_id.clone(), ..Default::default() };
        let session = Session::new(config, self.cache.clone());
        let tx = self.int_tx.clone();
        tokio::spawn(async move {
            let r = match tokio::time::timeout(Duration::from_secs(30), session.connect(creds, true)).await {
                Ok(Ok(())) => Ok(session),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err(t!("délai dépassé").into()),
            };
            let _ = tx.send(Int::Connected(r, restore));
        });
    }

    fn connected(&mut self, r: Result<Session, String>, restore: bool) {
        self.connecting = false;
        if self.creds.is_none() {
            return; // déconnecté entre-temps
        }
        let session = match r {
            Ok(s) => s,
            Err(e) => {
                log::warn!("connexion : {e}");
                let bad = e.contains("BadCredentials") || e.contains("Bad credentials");
                if restore && !bad {
                    // Pas de réseau : on réessaie, sans déconnecter le compte.
                    self.backoff = (self.backoff * 2).min(60);
                    self.next_connect = Instant::now() + Duration::from_secs(self.backoff);
                    if self.session.is_none() {
                        self.ui
                            .send(Ev::Notice(t!("Spotify est injoignable, nouvel essai en cours.").into()));
                    }
                    return;
                }
                self.creds = None;
                self.session = None;
                secret::clear();
                let msg = if e.contains("Premium") {
                    t!("Ce compte n'a pas Spotify Premium.").to_string()
                } else if bad {
                    t!("La session a expiré, reconnecte-toi.").to_string()
                } else {
                    t!("Connexion refusée par Spotify ({}).", e)
                };
                self.ui.send(Ev::Auth(Auth::Failed(msg)));
                return;
            }
        };
        self.backoff = 1;
        if let Some(c) = self.cache.as_ref().and_then(Cache::credentials) {
            match serde_json::to_vec(&c).map_err(Into::into).and_then(|b| secret::save(&b)) {
                Ok(()) => {}
                Err(e) => log::warn!("session non enregistrée : {e}"),
            }
            self.creds = Some(c);
        }
        let first = self.session.is_none();
        self.session = Some(session.clone());
        match &self.player {
            Some(p) => p.set_session(session.clone()),
            None => self.make_player(),
        }
        if first {
            self.ui.send(Ev::Auth(Auth::Ready { user: session.username() }));
            self.refresh();
            let ui = self.ui.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(4)).await;
                if session.get_user_attribute("type").is_some_and(|t| t != "premium") {
                    ui.send(Ev::Notice(
                        t!("Ce compte n'est pas Premium : la lecture ne marchera pas.").into(),
                    ));
                }
            });
        }
    }

    fn logout(&mut self) {
        self.stop_audio();
        self.queue.clear();
        self.source = Default::default();
        if let Some(s) = self.session.take() {
            s.shutdown();
        }
        self.player = None;
        self.events = None;
        self.pending = 0;
        self.creds = None;
        secret::clear();
        self.publish();
        self.ui.send(Ev::Auth(Auth::LoggedOut));
    }

    fn refresh(&self) {
        let Some(s) = self.session.clone() else { return };
        let ui = self.ui.clone();
        tokio::spawn(async move {
            match spotify::playlists(&s).await {
                Ok(p) => {
                    let missing: Vec<_> =
                        p.iter().filter(|p| p.cover.is_none()).map(|p| p.uri.clone()).collect();
                    ui.send(Ev::Playlists(p));
                    // Une par une, sans se presser : ce n'est que de la décoration.
                    for uri in missing.into_iter().take(60) {
                        if let Ok(Some(url)) = spotify::first_cover(&s, &uri).await {
                            ui.send(Ev::PlaylistCover { uri, url });
                        }
                        tokio::time::sleep(Duration::from_millis(150)).await;
                    }
                }
                Err(e) => {
                    log::warn!("playlists : {e:#}");
                    ui.send(Ev::Notice(t!("Impossible de charger tes playlists.").into()));
                }
            }
        });
    }

    fn open(&self, uri: String) {
        let Some(s) = self.session.clone() else { return };
        let ui = self.ui.clone();
        tokio::spawn(async move {
            let load = async {
                let uris = spotify::track_uris(&s, &uri).await?;
                let mut first = true;
                let n = uris.chunks(spotify::BATCH).len();
                for (i, c) in uris.chunks(spotify::BATCH).enumerate() {
                    let tracks = spotify::metadata(&s, c).await?;
                    ui.send(Ev::Tracks { uri: uri.clone(), tracks, first, done: i + 1 == n });
                    first = false;
                }
                if first {
                    ui.send(Ev::Tracks { uri: uri.clone(), tracks: vec![], first, done: true });
                }
                anyhow::Ok(())
            };
            if let Err(e) = load.await {
                log::warn!("ouverture de {uri} : {e:#}");
                ui.send(Ev::TracksFailed { uri, error: e.to_string() });
            }
        });
    }

    fn search(&self, query: String) {
        let Some(s) = self.session.clone() else { return };
        let ui = self.ui.clone();
        tokio::spawn(async move {
            let find = async {
                let mut uris = spotify::track_uris(&s, &spotify::search_uri(&query)).await?;
                uris.truncate(spotify::BATCH);
                if uris.is_empty() { Ok(vec![]) } else { spotify::metadata(&s, &uris).await }
            };
            let result = find.await.map_err(|e: anyhow::Error| {
                log::warn!("recherche : {e:#}");
                e.to_string()
            });
            ui.send(Ev::Search { query, result });
        });
    }

    // ---- Lecture --------------------------------------------------------

    fn make_player(&mut self) {
        let Some(session) = self.session.clone() else { return };
        let config = PlayerConfig {
            bitrate: match self.cfg.quality {
                Quality::Low => Bitrate::Bitrate96,
                Quality::Normal => Bitrate::Bitrate160,
                Quality::High => Bitrate::Bitrate320,
            },
            normalisation: self.cfg.normalisation,
            normalisation_type: NormalisationType::Auto,
            #[cfg(test)]
            local_file_directories: std::env::var_os("LUEUR_TEST_DIR").map(Into::into).into_iter().collect(),
            ..Default::default()
        };
        if let Some(old) = self.player.take() {
            // Sa fermeture attend la fin du décodage en cours.
            old.stop();
            std::thread::spawn(move || drop(old));
        }
        self.output.flush();
        let output = self.output.clone();
        // Le volume est appliqué en sortie, pas ici.
        let player =
            Player::new(config, session, Box::new(NoOpVolume), move || Box::new(DeviceSink::new(output)));
        self.events = Some(player.get_player_event_channel());
        self.player = Some(player);
        self.pending = 0;
    }

    fn use_soloist(&self) -> bool {
        self.cfg.engine == EngineKind::Soloist
    }

    fn set_status(&mut self, status: Status, pos: u32) {
        self.status = status;
        self.pos = (pos, Instant::now());
    }

    fn position(&self) -> u32 {
        let extra = if self.status == Status::Playing { self.pos.1.elapsed().as_millis() as u32 } else { 0 };
        self.pos.0 + extra
    }

    fn apply_volume(&mut self) {
        self.output.set_volume(self.cfg.volume);
        let v = percent(self.cfg.volume * self.sol_fade);
        if let Some(s) = &self.sol
            && self.sol_volume != v
        {
            self.sol_volume = v;
            s.volume(v);
        }
    }

    // ---- Fondus ---------------------------------------------------------

    /// Moitié du fondu réglé, en millisecondes ; zéro si Soloist mêle les morceaux.
    fn half(&self) -> u32 {
        if self.use_soloist() && self.sol_blends { 0 } else { u32::from(self.cfg.fade_s) * 500 }
    }

    fn fade_ms(&self) -> u32 {
        u32::from(self.cfg.fade_s) * 1000
    }

    /// Baisse le son, puis fait `what`. Si le son descend déjà, l'heure ne change pas.
    fn after_fade(&mut self, ms: u32, what: Due) {
        let at = match self.due.take() {
            Some((at, _)) => at,
            None => {
                self.fader.go(0.0, 0, ms);
                // Le temps que le dernier son traverse la carte.
                Instant::now() + Duration::from_millis(u64::from(ms) + 40)
            }
        };
        self.closing = false;
        self.opening = None;
        self.due = Some((at, what));
    }

    fn run_due(&mut self) {
        match self.due.take() {
            Some((_, Due::Play(t, at_ms))) => self.start(t, false, at_ms),
            Some((_, Due::Pause)) => {
                if let Some(s) = &self.sol {
                    s.pause();
                }
            }
            Some((_, Due::Seek(ms))) => {
                self.seek_now(ms);
                self.fader.go(1.0, 60, 2 * SEEK);
            }
            None => {}
        }
    }

    /// Les premières notes sont là : le son monte. `wait` : retard de la carte son.
    fn audible(&mut self, wait: u32) {
        if let Some((ms, _)) = self.opening.take() {
            self.fader.go(1.0, wait, ms);
        } else if !self.closing && self.fader.target() < 1.0 {
            // Reprise demandée depuis une autre appli.
            self.fader.go(1.0, 0, PAUSE);
        }
    }

    fn watch_fade(&mut self) {
        if self.due.is_some() {
            return;
        }
        if let Some((_, since)) = self.opening {
            if since.elapsed() > Duration::from_millis(900) {
                self.audible(0);
            }
            return;
        }
        let (pos, dur) = (self.position(), self.queue.current().map_or(0, |t| t.duration_ms));
        let near = closing(self.half(), pos, dur);
        if near && !self.closing {
            self.closing = true;
            self.fader.go(0.0, 0, dur.saturating_sub(pos + 100));
        } else if !near && self.closing {
            self.closing = false;
            self.fader.go(1.0, 0, PAUSE);
        }
    }

    /// Un morceau en suit un autre tout seul. Sans fondu réglé, on n'y touche pas.
    fn follow(&mut self) {
        if std::mem::take(&mut self.closing) {
            self.opening = Some((self.half(), Instant::now()));
        }
    }

    fn stop_audio(&mut self) {
        self.load_id += 1;
        if let Some(p) = &self.player {
            p.stop();
        }
        self.output.flush();
        if let Some(s) = &self.sol {
            s.pause();
            self.sol_hush = Some(Instant::now());
        }
        (self.due, self.opening, self.closing) = (None, None, false);
        // Une fois le silence fait, le volume redevient normal.
        self.fader.go(1.0, 700, 0);
        self.set_status(Status::Stopped, 0);
    }

    /// Joue un morceau. `keep` : enchaînement naturel, on laisse finir le tampon.
    /// Sinon, ce qui joue s'efface d'abord en douceur.
    fn play(&mut self, t: Option<TrackRef>, keep: bool, at_ms: u32) {
        self.load_id += 1;
        let Some(t) = t else {
            if keep {
                (self.opening, self.closing) = (None, false);
                self.fader.go(1.0, 700, 0);
                self.set_status(Status::Stopped, 0);
            } else {
                self.stop_audio();
            }
            self.publish();
            return;
        };
        if !keep && (self.due.is_some() || self.status == Status::Playing) {
            self.after_fade(SKIP_OUT, Due::Play(t, at_ms));
            self.set_status(Status::Loading, at_ms);
            self.publish();
            return;
        }
        self.start(t, keep, at_ms);
    }

    fn start(&mut self, t: TrackRef, keep: bool, at_ms: u32) {
        if keep {
            self.follow();
        } else {
            self.closing = false;
            self.fader.go(0.0, 0, 0);
            self.opening = Some((SKIP_IN, Instant::now()));
        }
        if self.use_soloist() {
            if self.sol_ready
                && let Some(s) = &self.sol
            {
                if !self.sol_active {
                    s.activate();
                }
                s.play(&t.uri);
                self.sol_from = at_ms;
                self.sol_hush = None;
                self.sol_awaiting = Some(Instant::now());
                self.sol_queued = None;
                self.set_status(Status::Loading, at_ms);
            } else {
                self.set_status(Status::Stopped, 0);
                // Le morceau reste choisi : il partira dès que Soloist sera prêt.
                (self.sol_wanted, self.sol_from) = (true, at_ms);
                self.ui.send(Ev::KeyDenied);
                // Il ne manque que la liaison : autant la faire tout de suite.
                if self.sol.is_some()
                    && !self.cfg.soloist_paired
                    && self.link == Link::Idle
                    && link::app().is_some()
                {
                    self.start_link();
                }
            }
            self.publish();
            return;
        }
        if self.player.as_ref().is_some_and(|p| p.is_invalid()) {
            log::warn!("le lecteur s'est arrêté, on le relance");
            self.make_player();
        }
        let Some(uri) = spotify::parse_uri(&t.uri) else { return };
        let Some(p) = &self.player else {
            self.ui.send(Ev::Notice(t!("Connexion à Spotify en cours, réessaie dans un instant.").into()));
            return;
        };
        if !keep {
            self.output.flush();
        }
        self.output.set_paused(false);
        logger::take_key_denied();
        p.load(uri, true, at_ms);
        self.pending += 1;
        self.set_status(Status::Loading, at_ms);
        self.publish();
    }

    fn play_user(&mut self, t: Option<TrackRef>) {
        self.failures = 0;
        self.retried = false;
        self.play(t, false, 0);
    }

    fn toggle(&mut self) {
        match self.status {
            Status::Playing => {
                if let Some((_, Due::Seek(ms))) = self.due {
                    self.seek_now(ms);
                }
                let pos = self.position();
                if self.use_soloist() {
                    self.after_fade(PAUSE, Due::Pause);
                } else {
                    self.output.set_paused(true);
                    if let Some(p) = &self.player {
                        p.pause();
                    }
                }
                self.set_status(Status::Paused, pos);
                self.publish();
            }
            Status::Paused => {
                if self.use_soloist() {
                    if let Some((_, Due::Pause)) = self.due.take() {
                        // Pas encore en pause : il suffit de remonter le son.
                        self.fader.go(1.0, 0, PAUSE);
                    } else if let Some(s) = &self.sol {
                        self.fader.go(0.0, 0, 0);
                        self.opening = Some((2 * PAUSE, Instant::now()));
                        s.resume();
                    }
                } else {
                    self.output.set_paused(false);
                    if let Some(p) = &self.player {
                        p.play();
                    }
                }
                self.set_status(Status::Playing, self.pos.0);
                self.publish();
            }
            Status::Stopped => {
                let t = self.queue.current().cloned();
                if t.is_some() {
                    self.play_user(t);
                }
            }
            Status::Loading => {}
        }
    }

    fn seek(&mut self, ms: u32) {
        if !matches!(self.status, Status::Playing | Status::Paused) {
            return;
        }
        if self.status == Status::Playing && self.opening.is_none() {
            self.after_fade(SEEK, Due::Seek(ms));
            self.pos = (ms, Instant::now());
            self.publish();
        } else {
            self.seek_now(ms);
        }
    }

    fn seek_now(&mut self, ms: u32) {
        if self.use_soloist() {
            if let Some(s) = &self.sol {
                s.seek(ms);
            }
        } else if let Some(p) = &self.player {
            self.output.flush();
            p.seek(ms);
        }
        self.pos = (ms, Instant::now());
        self.publish();
    }

    fn player_event(&mut self, e: PlayerEvent) {
        if let PlayerEvent::PlayRequestIdChanged { .. } = e {
            self.pending = self.pending.saturating_sub(1);
            return;
        }
        if self.pending > 0 || self.use_soloist() || self.due.is_some() {
            return;
        }
        match e {
            PlayerEvent::Playing { position_ms, .. } => {
                self.failures = 0;
                self.retried = false;
                let lag = self.output.latency_ms();
                self.set_status(Status::Playing, position_ms.saturating_sub(lag));
                self.audible(lag.saturating_sub(position_ms));
                self.publish();
            }
            PlayerEvent::PositionCorrection { position_ms, .. } | PlayerEvent::Seeked { position_ms, .. } => {
                let lag = self.output.latency_ms();
                self.pos = (position_ms.saturating_sub(lag), Instant::now());
                self.publish();
            }
            PlayerEvent::Paused { position_ms, .. } => {
                // Aussi émis si la sortie audio lâche.
                if self.status != Status::Paused {
                    self.set_status(Status::Paused, position_ms);
                    self.publish();
                }
            }
            PlayerEvent::TimeToPreloadNextTrack { .. } => {
                if let (Some(p), Some(u)) =
                    (&self.player, self.queue.peek().and_then(|t| spotify::parse_uri(&t.uri)))
                {
                    p.preload(u);
                }
            }
            PlayerEvent::EndOfTrack { .. } => {
                let n = self.queue.next(true);
                self.play(n, true, 0);
            }
            PlayerEvent::Unavailable { track_id, .. } => self.unavailable(&track_id),
            _ => {}
        }
    }

    /// Spotify refuse la clé du morceau. Sans clé, librespot essaie de décoder du
    /// bruit pendant de longues secondes : on l'arrête net.
    fn key_denied(&mut self) {
        let fresh = logger::take_key_denied();
        // Pendant la lecture, ce refus concerne le morceau préchargé.
        if !fresh || self.use_soloist() || self.due.is_some() || self.status != Status::Loading {
            return;
        }
        self.load_id += 1;
        self.make_player();
        if self.retried {
            log::warn!("clé audio refusée deux fois : ce compte ne peut pas utiliser le moteur intégré");
            self.set_status(Status::Stopped, 0);
            self.sol_wanted = true;
            self.ui.send(Ev::KeyDenied);
        } else {
            // Refus parfois passager : un seul nouvel essai, puis on le dit.
            self.retried = true;
            let (id, tx) = (self.load_id, self.int_tx.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(800)).await;
                let _ = tx.send(Int::Retry(id));
            });
        }
        self.publish();
    }

    fn unavailable(&mut self, id: &SpotifyUri) {
        // Le préchargement peut échouer lui aussi : on verra à son tour.
        let current = self.queue.current().map(|t| t.uri.clone()).unwrap_or_default();
        if id.to_uri() != current {
            return;
        }
        self.failures += 1;
        if self.failures >= 4 {
            self.stop_audio();
            self.publish();
            self.ui.send(Ev::Notice(
                t!("Plusieurs morceaux de suite sont illisibles. Vérifie ta connexion.").into(),
            ));
            return;
        }
        if let Some(t) = self.queue.current() {
            self.ui.send(Ev::Notice(t!("« {} » n'est pas disponible.", t.name)));
        }
        let n = self.queue.next(false);
        self.play(n, false, 0);
    }

    // ---- Soloist --------------------------------------------------------

    fn sol_state(&self, s: SoloistState) {
        self.ui.send(Ev::Soloist(s));
    }

    fn start_soloist(&mut self) {
        self.stop_soloist();
        let Some(exe) = soloist::locate(self.cfg.soloist_path.as_deref()) else {
            self.sol_state(SoloistState::Missing);
            return;
        };
        if !soloist::has_key() {
            self.sol_state(SoloistState::NeedsKey);
            return;
        }
        self.sol_state(SoloistState::Starting);
        let (tx, rx) = unbounded_channel();
        self.sol_volume = percent(self.cfg.volume * self.sol_fade);
        self.sol = Some(Soloist::start(exe, self.sol_volume, self.cfg.normalisation, self.cfg.fade_s, tx));
        self.sol_rx = Some(rx);
        self.sol_since = Instant::now();
    }

    /// Certains réglages ne sont lus qu'au démarrage. Le morceau reprend où il en était.
    fn restart_soloist(&mut self) {
        let was = matches!(self.status, Status::Playing | Status::Loading);
        let pos = self.position();
        self.stop_audio();
        self.start_soloist();
        if was {
            (self.sol_wanted, self.sol_from) = (true, pos);
        }
        self.publish();
    }

    fn install_soloist(&mut self) {
        self.stop_soloist();
        self.sol_state(SoloistState::Installing(0.0));
        let tx = self.int_tx.clone();
        tokio::task::spawn_blocking(move || {
            // Laisse à une instance arrêtée le temps de libérer son fichier.
            std::thread::sleep(Duration::from_millis(400));
            let progress = |p| {
                let _ = tx.send(Int::Progress(p));
            };
            let done = soloist::install(progress).map(|_| ()).map_err(|e| {
                log::warn!("installation de Soloist : {e:#}");
                format!("{e:#}")
            });
            let _ = tx.send(Int::Installed(done));
        });
    }

    /// Ouvre Spotify sur ce PC et y choisit Lueur.
    fn start_link(&mut self) {
        self.end_link(Link::Opening);
        self.link_stop = Default::default();
        let (id, stop, tx) = (self.link_id, self.link_stop.clone(), self.int_tx.clone());
        std::thread::spawn(move || {
            link::run(&stop, |l| {
                let _ = tx.send(Int::Link(id, l));
            });
        });
    }

    /// Arrête la liaison en cours, s'il y en a une, et affiche où on en est.
    fn end_link(&mut self, l: Link) {
        self.link_stop.store(true, Relaxed);
        self.link_id += 1;
        self.set_link(l);
    }

    fn set_link(&mut self, l: Link) {
        if self.link != l {
            log::info!("liaison : {l:?}");
            self.link_since = Instant::now();
            self.link = l;
        }
        self.ui.send(Ev::Link(l));
    }

    /// Repart d'un Soloist neuf : après un échec, il refuse les choix suivants.
    fn link_broken(&mut self) {
        self.start_soloist();
        self.end_link(Link::Broken);
    }

    fn stop_soloist(&mut self) {
        self.sol = None;
        self.sol_rx = None;
        self.sol_ready = false;
        self.sol_active = false;
        self.sol_awaiting = None;
        self.sol_uri.clear();
        self.sol_queued = None;
        (self.due, self.opening, self.closing) = (None, None, false);
        self.fader.go(1.0, 700, 0);
    }

    fn soloist_event(&mut self, e: SolEv) {
        match e {
            SolEv::Auth { logged, active } => {
                self.sol_active = active;
                let was = std::mem::replace(&mut self.sol_ready, logged);
                if logged {
                    self.sol_state(SoloistState::Ready);
                    if !was {
                        self.end_link(Link::Idle);
                    }
                    if !self.cfg.soloist_paired {
                        self.cfg.soloist_paired = true;
                        self.cfg.save();
                    }
                    // Le morceau qui attendait la fin de la configuration part tout seul.
                    if !was && std::mem::take(&mut self.sol_wanted) && self.status == Status::Stopped {
                        let t = self.queue.current().cloned();
                        let from = std::mem::take(&mut self.sol_from);
                        self.play(t, false, from);
                    }
                } else if was || !self.cfg.soloist_paired {
                    self.sol_state(SoloistState::NeedsPairing);
                    if std::mem::take(&mut self.link_auto) {
                        self.start_link();
                    }
                }
            }
            SolEv::Chosen => {
                if !self.sol_ready {
                    log::info!("soloist : Lueur a été choisi dans Spotify");
                    self.end_link(Link::Connecting);
                }
            }
            SolEv::ChoiceFailed => {
                if !self.sol_ready {
                    log::warn!("soloist : la connexion n'a pas abouti");
                    self.link_broken();
                }
            }
            SolEv::Active(on) => {
                let was = std::mem::replace(&mut self.sol_active, on);
                if was && !on && self.sol_awaiting.is_none() && self.status == Status::Playing {
                    // La lecture est partie sur un autre appareil.
                    let pos = self.position();
                    self.set_status(Status::Paused, pos);
                    self.publish();
                }
            }
            SolEv::KeyRejected => {
                if !self.sol_ready {
                    log::warn!("soloist : clé refusée");
                    self.stop_soloist();
                    self.end_link(Link::Idle);
                    self.sol_state(SoloistState::KeyRejected);
                }
            }
            SolEv::Gone { why, expired } => {
                self.stop_soloist();
                self.set_status(Status::Stopped, 0);
                self.publish();
                if expired && !self.sol_reinstalled {
                    // Les versions durent 90 jours : on prend la suivante sans rien demander.
                    self.sol_reinstalled = true;
                    self.cfg.soloist_path = None;
                    self.install_soloist();
                } else {
                    self.sol_state(SoloistState::Failed(why));
                }
            }
            SolEv::Error(m) => {
                log::warn!("soloist : {m}");
                if self.sol_awaiting.take().is_some() {
                    self.set_status(Status::Stopped, 0);
                    self.publish();
                    self.ui.send(Ev::Notice(format!("Soloist : {m}")));
                }
            }
            // Rien demandé : lecture lancée depuis une autre application.
            _ if self.queue.current().is_none() => {}
            // Le son descend : ces nouvelles concernent encore ce qu'on quitte.
            SolEv::Track(uri) if self.due.is_some() => self.sol_uri = uri,
            SolEv::Status(_) | SolEv::Position { .. } if self.due.is_some() => {}
            SolEv::Track(uri) => self.soloist_track(uri),
            // À l'arrêt, ce que joue Soloist ne vient pas de nous.
            SolEv::Status(s) if self.status == Status::Stopped => {
                let just = self.sol_hush.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
                if just
                    && s == "playing"
                    && let Some(s) = &self.sol
                {
                    s.pause();
                }
            }
            SolEv::Position { .. } if self.status == Status::Stopped => {}
            SolEv::Status(s) => {
                let pos = self.position();
                match s.as_str() {
                    "playing" if self.sol_awaiting.is_none() => {
                        self.set_status(Status::Playing, pos);
                        self.audible(0);
                    }
                    "paused" if self.sol_awaiting.is_none() => self.set_status(Status::Paused, pos),
                    "idle" if self.sol_awaiting.is_none() && self.status == Status::Playing => {
                        let n = self.queue.next(true);
                        self.play(n, true, 0);
                    }
                    _ => return,
                }
                self.publish();
            }
            SolEv::Position { ms, speed } => {
                if self.sol_awaiting.is_none() {
                    self.pos = (ms, Instant::now());
                    if speed > 0.0 {
                        self.status = Status::Playing;
                        self.audible(0);
                    }
                    self.publish();
                }
            }
        }
    }

    fn soloist_track(&mut self, uri: String) {
        if self.sol_awaiting.is_some() {
            // Spotify peut remplacer un morceau par une autre édition : la
            // réponse à notre demande fait foi, sauf si c'est encore l'ancien.
            let wanted = self.queue.current().is_some_and(|t| t.uri == uri);
            if uri == self.sol_uri && !wanted {
                return;
            }
            self.sol_awaiting = None;
            self.sol_uri = uri;
            let from = std::mem::take(&mut self.sol_from);
            if from > 0
                && let Some(s) = &self.sol
            {
                s.seek(from);
            }
            self.set_status(Status::Playing, from);
            if let Some((_, since)) = &mut self.opening {
                *since = Instant::now();
            }
            self.publish();
            return;
        }
        if uri == self.sol_uri {
            return;
        }
        let left = self.queue.current().map_or(0, |t| t.duration_ms.saturating_sub(self.position()));
        if self.status != Status::Playing || left > 6_000 + self.fade_ms().max(6_000) {
            self.sol_uri = uri;
            // Au tout début, c'est le même morceau signalé sous une autre édition ;
            // plus loin, il a été changé depuis un autre appareil : on laisse la main.
            if self.position() > 4000 {
                (self.opening, self.closing) = (None, false);
                self.fader.go(1.0, 0, PAUSE);
                self.set_status(Status::Stopped, 0);
                self.publish();
                self.ui.send(Ev::Notice(t!("La lecture est pilotée depuis un autre appareil.").into()));
            }
            return;
        }
        // Fin naturelle : soit notre suite a pris le relais, soit on l'impose.
        let n = self.queue.next(true);
        match &n {
            Some(t) if self.sol_queued.as_ref() == Some(&t.uri) => {
                self.sol_queued = None;
                self.sol_uri = uri;
                if self.cfg.fade_s > 0 && self.sol_blends {
                    // Mêlés, le suivant arrive bien avant la fin. Sinon, Lueur s'en charge.
                    self.sol_blends = left >= self.fade_ms() / 2;
                    let how = if self.sol_blends { "mêlés par Soloist" } else { "sans fondu de Soloist" };
                    log::info!("morceaux enchaînés à {left} ms de la fin, {how}");
                }
                self.follow();
                self.set_status(Status::Playing, 0);
                self.publish();
            }
            Some(_) => self.play(n, true, 0),
            None => {
                self.stop_audio();
                self.publish();
            }
        }
    }

    // ---- Divers ---------------------------------------------------------

    fn tick(&mut self) {
        let lost = self.session.as_ref().is_none_or(Session::is_invalid);
        if lost && self.creds.is_some() && !self.connecting && Instant::now() >= self.next_connect {
            log::info!("reconnexion à Spotify");
            self.connect(true);
        }
        let silent = !self.use_soloist() && self.status == Status::Playing && self.output.no_device();
        if silent && !self.silent {
            self.ui.send(Ev::Notice(t!("Aucune sortie audio : branche un casque ou des enceintes.").into()));
        }
        self.silent = silent;
        if self.use_soloist() && self.status == Status::Playing && self.sol_queued.is_none() {
            let left =
                self.queue.current().map_or(u32::MAX, |t| t.duration_ms.saturating_sub(self.position()));
            // Après le dernier morceau, Soloist enchaîne sur une suggestion : on
            // l'arrête un souffle avant.
            if left < 1600 && self.queue.peek().is_none() && self.sol_ending != self.load_id {
                self.sol_ending = self.load_id;
                let (id, tx) = (self.load_id, self.int_tx.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(u64::from(left.saturating_sub(250)))).await;
                    let _ = tx.send(Int::SolEnd(id));
                });
            }
            if left < 8000 + self.fade_ms()
                && let (Some(s), Some(t)) = (&self.sol, self.queue.peek())
            {
                s.queue(&t.uri);
                self.sol_queued = Some(t.uri.clone());
            }
        }
        // Session enregistrée mais jamais revenue : il faut réassocier.
        if self.sol.is_some()
            && !self.sol_ready
            && self.cfg.soloist_paired
            && self.sol_since.elapsed() > Duration::from_secs(15)
        {
            self.cfg.soloist_paired = false;
            self.sol_state(SoloistState::NeedsPairing);
        }
        if self.link == Link::Connecting
            && !self.sol_ready
            && self.link_since.elapsed() > Duration::from_secs(30)
        {
            log::warn!("soloist : pas de connexion après 30 s");
            self.link_broken();
        }
        if self.sol_awaiting.is_some_and(|t| t.elapsed() > Duration::from_secs(12)) {
            self.sol_awaiting = None;
            self.set_status(Status::Stopped, 0);
            self.publish();
            self.ui.send(Ev::Notice(t!("Soloist ne répond pas.").into()));
        }
    }

    fn internal(&mut self, i: Int) {
        match i {
            Int::Token(_, id) if id != self.login_id => {}
            Int::Token(Ok(token), _) => {
                self.ui.send(Ev::Auth(Auth::Connecting));
                self.creds = Some(Credentials::with_access_token(token));
                self.connect(false);
            }
            Int::Token(Err(e), _) => {
                log::warn!("connexion par le navigateur : {e}");
                self.ui.send(Ev::Auth(Auth::Failed(t!("La connexion n'a pas abouti. Réessaie.").into())));
            }
            Int::Connected(r, restore) => self.connected(r, restore),
            Int::Retry(id) if id == self.load_id => {
                let t = self.queue.current().cloned();
                self.play(t, false, 0);
            }
            Int::Retry(_) => {}
            Int::SolFade(v) => {
                self.sol_fade = v;
                self.apply_volume();
            }
            Int::SolEnd(id) => {
                let left = self.queue.current().map_or(0, |t| t.duration_ms.saturating_sub(self.position()));
                // Rien si on a changé de morceau, avancé, ou ajouté une suite entre-temps.
                if id == self.load_id && self.status == Status::Playing && left < 600 {
                    if self.queue.peek().is_none() {
                        self.stop_audio();
                        self.publish();
                    }
                } else if id == self.load_id {
                    self.sol_ending = 0;
                }
            }
            Int::Link(id, l) => {
                if id == self.link_id && !self.sol_ready {
                    self.set_link(l);
                }
            }
            Int::Progress(p) => self.sol_state(SoloistState::Installing(p)),
            Int::Installed(Ok(())) => self.start_soloist(),
            Int::Installed(Err(e)) => self.sol_state(SoloistState::InstallFailed(e)),
        }
    }

    async fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Login => self.login(),
            Cmd::CancelLogin => {
                self.cancel_login();
                self.ui.send(Ev::Auth(Auth::LoggedOut));
            }
            Cmd::Logout => self.logout(),
            Cmd::Refresh => self.refresh(),
            Cmd::Open { uri } => self.open(uri),
            Cmd::Search(q) => self.search(q),
            Cmd::Play { tracks, index, source } => {
                self.source = source;
                let t = self.queue.set(tracks, index);
                self.play_user(t);
            }
            Cmd::Extend(tracks) => {
                self.queue.extend(&tracks);
                self.publish();
            }
            Cmd::Toggle => self.toggle(),
            Cmd::Next => {
                let n = self.queue.next(false);
                self.play_user(n);
            }
            Cmd::Prev => {
                if self.position() > 3000 {
                    self.seek(0);
                } else {
                    let p = self.queue.prev();
                    self.play_user(p);
                }
            }
            Cmd::Seek(ms) => self.seek(ms),
            Cmd::Shuffle(on) => {
                self.queue.set_shuffle(on);
                self.cfg.shuffle = on;
                self.publish();
            }
            Cmd::Repeat(r) => {
                self.queue.repeat = r;
                self.cfg.repeat = r;
                self.publish();
            }
            Cmd::Enqueue(t) => {
                self.queue.enqueue(t);
                if self.queue.current().is_none() {
                    let n = self.queue.next(false);
                    self.play_user(n);
                } else {
                    self.publish();
                }
            }
            Cmd::PlayQueued(i) => {
                if let t @ Some(_) = self.queue.play_queued(i) {
                    self.play_user(t);
                }
            }
            Cmd::RemoveQueued(i) => {
                self.queue.remove_queued(i);
                self.publish();
            }
            Cmd::SkipTo(i) => {
                if let t @ Some(_) = self.queue.skip_to(i) {
                    self.play_user(t);
                }
            }
            Cmd::Lyrics(t) => {
                let ui = self.ui.clone();
                tokio::task::spawn_blocking(move || {
                    let lyrics = lyrics::fetch(&t).map_err(|e| {
                        log::warn!("paroles : {e:#}");
                        e.to_string()
                    });
                    ui.send(Ev::Lyrics { uri: t.uri.clone(), lyrics });
                });
            }
            Cmd::Config(c) => self.configure(*c),
            Cmd::SoloistInstall => self.install_soloist(),
            Cmd::SoloistKey(key) => {
                let Some(exe) = soloist::locate(self.cfg.soloist_path.as_deref()) else {
                    self.sol_state(SoloistState::Missing);
                    return;
                };
                self.stop_soloist();
                self.sol_state(SoloistState::Starting);
                // Laisse à l'ancienne instance le temps de rendre son dossier.
                tokio::time::sleep(Duration::from_millis(400)).await;
                match soloist::save_key(&exe, &key).await {
                    Ok(()) => {
                        // Une autre clé peut être celle d'un autre compte.
                        self.link_auto = true;
                        self.start_soloist();
                    }
                    Err(e) => {
                        self.ui.send(Ev::Notice(t!("Clé refusée : {}.", e)));
                        self.sol_state(SoloistState::NeedsKey);
                    }
                }
            }
            Cmd::SoloistPath(p) => {
                self.cfg.soloist_path = Some(p);
                self.cfg.save();
                self.start_soloist();
            }
            Cmd::SoloistRestart => self.start_soloist(),
            Cmd::SoloistLink => self.start_link(),
            Cmd::Quit => {}
        }
    }

    fn configure(&mut self, new: Config) {
        let old = std::mem::replace(&mut self.cfg, new);
        // Ces champs-là appartiennent au moteur.
        self.cfg.shuffle = old.shuffle;
        self.cfg.repeat = old.repeat;
        self.cfg.device_id = old.device_id;
        self.cfg.soloist_path = old.soloist_path;
        self.cfg.soloist_paired = old.soloist_paired;
        self.apply_volume();
        self.output.set_eq(self.cfg.eq_on.then_some(self.cfg.eq));
        if old.engine != self.cfg.engine {
            let (was, pos) = (self.status, self.position());
            self.stop_audio();
            if self.use_soloist() {
                self.sol_wanted |= was == Status::Playing;
                self.start_soloist();
            } else {
                self.stop_soloist();
                self.ui.send(Ev::Soloist(SoloistState::Off));
                if was == Status::Playing {
                    let t = self.queue.current().cloned();
                    self.play(t, false, pos);
                }
            }
            self.publish();
        } else if self.use_soloist() {
            if old.normalisation != self.cfg.normalisation || old.fade_s != self.cfg.fade_s {
                self.sol_blends = true;
                self.restart_soloist();
            }
        } else if old.quality != self.cfg.quality || old.normalisation != self.cfg.normalisation {
            let (was, pos) = (self.status, self.position());
            self.output.flush();
            self.make_player();
            if matches!(was, Status::Playing | Status::Loading) {
                let t = self.queue.current().cloned();
                self.play(t, false, pos);
            } else {
                self.set_status(Status::Stopped, 0);
                self.publish();
            }
        }
        if (old.discord_on, &old.discord_app_id) != (self.cfg.discord_on, &self.cfg.discord_app_id) {
            self.presence();
        }
        self.cfg.save();
    }

    fn publish(&self) {
        self.ui.send(Ev::Playback(Playback {
            track: self.queue.current().cloned(),
            status: self.status,
            pos_ms: self.pos.0,
            at: self.pos.1,
            shuffle: self.queue.shuffle(),
            repeat: self.queue.repeat,
            user_queue: self.queue.user(),
            upcoming: self.queue.upcoming(50),
            source: self.source.clone(),
        }));
        crate::media::show(self.queue.current(), self.status);
        self.presence();
    }

    fn presence(&self) {
        let id = self.cfg.discord_app_id.trim();
        let ok = self.cfg.discord_on && id.len() >= 15 && id.bytes().all(|b| b.is_ascii_digit());
        // Pendant un chargement on garde l'ancien statut, pour éviter un clignotement.
        if ok && self.status == Status::Loading {
            return;
        }
        let p = self.queue.current().filter(|_| ok && self.status == Status::Playing).map(|t| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let start_ms = now - i64::from(self.position());
            Presence {
                app_id: id.to_string(),
                title: t.name.clone(),
                artist: t.artists.clone(),
                album: t.album.clone(),
                cover: t.cover_large.clone(),
                start_ms,
                end_ms: start_ms + i64::from(t.duration_ms),
            }
        });
        let _ = self.discord.send(p);
    }
}

fn percent(v: f32) -> u8 {
    (v * 100.0).round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_close_only_near_their_end() {
        let c = |pos| closing(3000, pos, 200_000);
        assert_eq!((c(0), c(196_900), c(197_000), c(200_100)), (false, false, true, true));
        // Durée annoncée trop courte : le son revient.
        assert!(!c(202_000));
        assert!(!closing(0, 199_999, 200_000) && !closing(6000, 19_000, 20_000));
    }

    /// À écouter ou à enregistrer : morceau passé, déplacement, puis fin naturelle.
    #[test]
    #[ignore = "demande une sortie audio et LUEUR_TEST_DIR"]
    fn changes_are_soft() {
        let track = |name: &str| {
            let uri = format!("spotify:local:A:B:{name}:4");
            Arc::new(Track { uri, name: name.into(), duration_ms: 4000, ..Default::default() })
        };
        let (tx, _rx) = std::sync::mpsc::channel();
        let (cmd, cmds) = unbounded_channel();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let cfg = Config { volume: 1.0, normalisation: false, fade_s: 2, ..Default::default() };
            let mut e = Engine::new(cfg, Out { tx, ctx: egui::Context::default() });
            e.session = Some(Session::new(SessionConfig::default(), None));
            e.make_player();
            let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
            let script = async {
                let tracks = vec![track("T1"), track("T2"), track("T3")];
                cmd.send(Cmd::Play { tracks, index: Some(0), source: "test".into() }).unwrap();
                wait(2000).await;
                cmd.send(Cmd::Next).unwrap();
                wait(1500).await;
                cmd.send(Cmd::Seek(200)).unwrap();
                wait(9000).await;
                cmd.send(Cmd::Quit).unwrap();
            };
            tokio::join!(e.run(cmds), script);
        });
        rt.shutdown_timeout(Duration::from_millis(300));
    }

    /// Chaîne complète, sans compte : vrai lecteur, vraie sortie audio, fichiers
    /// locaux. Voir le README pour préparer les fichiers et l'enregistrement.
    #[test]
    #[ignore = "demande une sortie audio et LUEUR_TEST_DIR"]
    fn plays_pauses_seeks_and_chains_tracks() {
        logger::init();
        let track = |name: &str| {
            Arc::new(Track {
                uri: format!("spotify:local:A:B:{name}:4"),
                name: name.into(),
                duration_ms: 4000,
                ..Default::default()
            })
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let (cmd, cmds) = unbounded_channel();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let cfg = Config { volume: 1.0, normalisation: false, ..Default::default() };
            let mut e = Engine::new(cfg, Out { tx, ctx: egui::Context::default() });
            e.session = Some(Session::new(SessionConfig::default(), None));
            e.make_player();
            let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
            let script = async {
                let tracks = vec![track("T1"), track("T2"), track("absent"), track("T3")];
                cmd.send(Cmd::Play { tracks, index: Some(0), source: "test".into() }).unwrap();
                wait(2000).await;
                cmd.send(Cmd::Toggle).unwrap(); // pause à ~2 s
                wait(1000).await;
                cmd.send(Cmd::Toggle).unwrap();
                wait(3500).await; // T2 joue depuis ~1,5 s
                cmd.send(Cmd::Seek(3000)).unwrap();
                wait(6500).await; // fin de T2, « absent » sauté, T3 en entier, arrêt
                cmd.send(Cmd::Quit).unwrap();
            };
            tokio::join!(e.run(cmds), script);
        });
        rt.shutdown_timeout(Duration::from_millis(300));
        let mut names = vec![];
        let mut last = Status::Stopped;
        let mut notices = vec![];
        for ev in rx.try_iter() {
            match ev {
                Ev::Playback(p) => {
                    last = p.status;
                    let label =
                        format!("{} {:?}", p.track.map(|t| t.name.clone()).unwrap_or_default(), p.status);
                    if names.last() != Some(&label) {
                        names.push(label);
                    }
                }
                Ev::Notice(n) => notices.push(n),
                _ => {}
            }
        }
        println!("{names:?}\n{notices:?}");
        for want in ["T1 Playing", "T1 Paused", "T2 Playing", "T3 Playing"] {
            assert!(names.iter().any(|n| n == want), "manque {want}");
        }
        assert_eq!(last, Status::Stopped);
        assert_eq!(notices.len(), 1);
    }

    /// Refus de clé, puis passage à Soloist, simulé par `tests/faux_soloist.py`.
    #[test]
    #[ignore = "demande Python avec websockets"]
    fn denied_key_leads_to_soloist() {
        logger::init();
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/faux_soloist.py");
        let data = crate::config::data_dir().join("soloist");
        let _ = std::fs::remove_dir_all(&data);
        let track = |n: &str| {
            let uri = format!("spotify:track:{n}");
            Arc::new(Track { uri, name: n.into(), duration_ms: 3000, ..Default::default() })
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let (cmd, cmds) = unbounded_channel();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let cfg = Config { fade_s: 1, ..Default::default() };
            let mut e = Engine::new(cfg, Out { tx, ctx: egui::Context::default() });
            e.session = Some(Session::new(SessionConfig::default(), None));
            e.make_player();
            let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
            let refuse = || log::error!(target: "librespot_core::audio_key", "error audio key 0 1");
            let script = async {
                let id = |c: char| format!("0{}", c.to_string().repeat(21));
                let tracks = vec![track(&id('a')), track(&id('b'))];
                cmd.send(Cmd::Play { tracks, index: Some(0), source: "test".into() }).unwrap();
                wait(30).await;
                refuse();
                wait(300).await;
                refuse();
                wait(200).await;
                let cfg = Config { engine: EngineKind::Soloist, fade_s: 1, ..Default::default() };
                cmd.send(Cmd::Config(Box::new(cfg))).unwrap();
                wait(100).await;
                cmd.send(Cmd::SoloistPath(fake.into())).unwrap();
                wait(100).await;
                cmd.send(Cmd::SoloistKey("mauvaise".into())).unwrap();
                wait(700).await;
                cmd.send(Cmd::SoloistKey("spak_bonne".into())).unwrap();
                wait(8200).await; // un choix raté, association, puis le premier morceau joue
                cmd.send(Cmd::Toggle).unwrap();
                wait(400).await;
                cmd.send(Cmd::Toggle).unwrap();
                wait(7000).await; // fin du premier, second, arrêt
                cmd.send(Cmd::Quit).unwrap();
            };
            tokio::join!(e.run(cmds), script);
        });
        rt.shutdown_timeout(Duration::from_millis(300));
        let mut seen: Vec<String> = vec![];
        for ev in rx.try_iter() {
            let l = match ev {
                Ev::KeyDenied => "REFUS".into(),
                Ev::Soloist(s) => format!("{s:?}"),
                Ev::Link(l) => format!("lien {l:?}"),
                Ev::Playback(p) => {
                    let n = p.track.map_or("-".into(), |t| t.name[1..2].to_string());
                    format!("{n} {:?}", p.status)
                }
                Ev::Notice(n) => n,
                _ => continue,
            };
            if seen.last() != Some(&l) {
                seen.push(l);
            }
        }
        let got = std::fs::read_to_string(data.join("recu.txt")).unwrap_or_default();
        println!("{seen:#?}\n{got}");
        let order = [
            "REFUS",
            "Missing",
            "NeedsKey",
            "NeedsPairing",
            "lien Connecting",
            "lien Broken",
            "NeedsPairing",
            "lien Connecting",
            "Ready",
            "a Playing",
            "b Playing",
            "b Paused",
            "b Playing",
        ];
        let mut at = 0;
        for want in order {
            let i = seen[at..].iter().position(|s| s == want);
            at += i.unwrap_or_else(|| panic!("manque {want}"));
        }
        assert_eq!(seen.last().unwrap(), "b Stopped");
        // Le premier essai de lecture se faisait encore sans clé ni fondu réglé.
        assert!(got.contains("fondu 1000"), "Soloist n'a pas reçu le réglage du fondu");
        // Le volume descend et remonte autour de la pause.
        let volumes: Vec<u8> =
            got.lines().filter_map(|l| l.strip_prefix("set_volume ")?.trim().parse().ok()).collect();
        let low = volumes.iter().position(|v| *v < 15).expect("volume jamais baissé");
        assert!(volumes[low..].contains(&70), "volume jamais remonté : {volumes:?}");
        assert_eq!(seen.iter().filter(|s| *s == "REFUS").count(), 1);
        let first: Vec<_> = got
            .lines()
            .filter_map(|l| l.split(' ').next())
            .filter(|c| !["set_volume", "fondu"].contains(c))
            .take(2)
            .collect();
        assert_eq!(first, ["activate", "play"]);
    }
}
