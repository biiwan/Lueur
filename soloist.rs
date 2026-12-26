//! Pilotage de Soloist, le lecteur officiel de Spotify pour les intégrations.
//! Lueur lance `soloist.exe` et lui parle par son WebSocket local.
//! Doc : https://developer.spotify.com/documentation/soloist

use crate::config;
use anyhow::{Context as _, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
};
use tokio_tungstenite::tungstenite::Message;

pub const KEY_URL: &str = "https://developer.spotify.com/dashboard/soloist";
/// Adresse publiée par Spotify. Lueur télécharge chez l'utilisateur, à sa
/// demande, et ne redistribue rien.
const BUILD_URL: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
/// Code de sortie d'une version de plus de 90 jours.
pub const EXPIRED: i32 = 10;

const EXE: &str = if cfg!(windows) { "soloist.exe" } else { "soloist" };

#[derive(Debug, Clone, PartialEq)]
pub enum SolEv {
    Auth {
        logged: bool,
        active: bool,
    },
    /// Spotify joue sur cet appareil, ou sur un autre.
    Active(bool),
    KeyRejected,
    /// Une application Spotify vient de choisir Lueur.
    Chosen,
    /// Ce choix n'a pas abouti à une connexion.
    ChoiceFailed,
    /// Morceau en cours, d'après Soloist.
    Track(String),
    Status(String),
    Position {
        ms: u32,
        speed: f32,
    },
    Error(String),
    Gone {
        why: String,
        expired: bool,
    },
}

pub struct Soloist {
    tx: UnboundedSender<Value>,
}

fn data_dir() -> PathBuf {
    config::data_dir().join("soloist")
}

/// Vrai si une clé a déjà été confiée à Soloist.
pub fn has_key() -> bool {
    std::fs::metadata(data_dir().join("credentials").join("api_key")).is_ok_and(|m| m.len() > 0)
}

/// Télécharge la version Windows et n'en garde que l'exécutable. Bloquant.
pub fn install(progress: impl Fn(f32)) -> Result<PathBuf> {
    if !cfg!(windows) {
        bail!(t!("installation automatique prévue pour Windows seulement"));
    }
    let archive = crate::net::download(BUILD_URL, 200 << 20, progress)?;
    unpack(&archive, &data_dir())
}

fn unpack(archive: &[u8], dir: &Path) -> Result<PathBuf> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).context(t!("archive illisible"))?;
    let is_exe =
        |n: &str| n.rsplit(['/', '\\']).next().is_some_and(|f| f.eq_ignore_ascii_case("soloist.exe"));
    let name =
        zip.file_names().find(|n| is_exe(n)).context(t!("soloist.exe absent de l'archive"))?.to_string();
    let mut program = vec![];
    zip.by_name(&name)?.take(200 << 20).read_to_end(&mut program)?;
    std::fs::create_dir_all(dir)?;
    // Écrit à côté puis renomme : jamais d'exécutable à moitié copié.
    let part = dir.join("soloist.part");
    std::fs::write(&part, program)?;
    let exe = dir.join("soloist.exe");
    std::fs::rename(&part, &exe).context(t!("Soloist est encore ouvert"))?;
    Ok(exe)
}

/// Une fermeture brutale de Lueur peut laisser Soloist tourner et bloquer son
/// dossier. On n'arrête que celui dont le numéro est écrit dans ce dossier.
async fn stop_leftover(dir: &Path) {
    let Ok(text) = std::fs::read_to_string(dir.join("soloist.pid")) else { return };
    let Ok(pid) = text.trim().parse::<u32>() else { return };
    if cfg!(windows) {
        let mut c = command(Path::new("taskkill"));
        c.args(["/F", "/FI", "IMAGENAME eq soloist.exe", "/PID", &pid.to_string()]);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = tokio::time::timeout(Duration::from_secs(5), c.status()).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// À côté de Lueur, dans son dossier de données, ou là où l'utilisateur l'a indiqué.
pub fn locate(chosen: Option<&Path>) -> Option<PathBuf> {
    let near = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(EXE)));
    let ours = Some(data_dir().join(EXE));
    chosen.map(Path::to_path_buf).into_iter().chain(near).chain(ours).find(|p| p.is_file())
}

/// Le fondu enchaîné de Spotify n'a ni option ni commande : Soloist le lit, au
/// démarrage, dans les mêmes préférences que l'appli de bureau. Celles du compte
/// passent avant les générales, on écrit donc dans les deux.
fn write_fade(settings: &Path, fade_s: u8) {
    let users = std::fs::read_dir(settings.join("Users")).into_iter().flatten().flatten();
    let files = users.map(|d| d.path().join("prefs")).chain([settings.join("prefs")]);
    for f in files {
        let old = std::fs::read_to_string(&f).unwrap_or_default();
        let new = with_fade(&old, fade_s);
        if new == old {
            continue;
        }
        let part = f.with_extension("part");
        let done = f.parent().map_or(Ok(()), std::fs::create_dir_all);
        let done = done.and_then(|()| std::fs::write(&part, new)).and_then(|()| std::fs::rename(&part, &f));
        if let Err(e) = done {
            log::warn!("réglage du fondu de Soloist : {e}");
        }
    }
}

/// Le repère `migrated` est retiré pour que Soloist relise le réglage.
fn with_fade(old: &str, fade_s: u8) -> String {
    let ours = ["audio.crossfade_v2", "audio.crossfade.time_v2", "audio.crossfade_migrated_to_ps"];
    let kept = old.lines().filter(|l| !ours.contains(&l.split('=').next().unwrap_or_default()));
    let mut new: String = kept.flat_map(|l| [l, "\n"]).collect();
    if fade_s > 0 {
        new += &format!("audio.crossfade_v2=true\naudio.crossfade.time_v2={}\n", u32::from(fade_s) * 1000);
    } else {
        new += "audio.crossfade_v2=false\n";
    }
    new
}

fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // pas de console
    c
}

/// La clé passe par l'entrée standard : elle n'apparaît ni dans la liste des
/// processus, ni dans le journal, et Lueur ne la garde pas.
pub async fn save_key(exe: &Path, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        bail!(t!("elle n'a pas le bon format"));
    }
    if !key.starts_with("spak_") {
        bail!(t!("une clé Soloist commence par spak_"));
    }
    stop_leftover(&data_dir()).await;
    std::fs::create_dir_all(data_dir())?;
    let mut child = command(exe)
        .args(["setup-api-key", "--data-dir"])
        .arg(data_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context(t!("impossible de lancer Soloist"))?;
    let mut stdin = child.stdin.take().context("entrée fermée")?;
    stdin.write_all(format!("{key}\n").as_bytes()).await?;
    drop(stdin);
    let status = tokio::time::timeout(Duration::from_secs(20), child.wait())
        .await
        .context(t!("Soloist ne répond pas"))??;
    if !status.success() {
        bail!(exit_reason(status.code()));
    }
    Ok(())
}

fn exit_reason(code: Option<i32>) -> String {
    match code {
        Some(EXPIRED) => t!("cette version de Soloist a expiré").into(),
        Some(c) => t!("Soloist s'est arrêté (code {}). Vérifie la clé API", c),
        None => t!("Soloist s'est arrêté").into(),
    }
}

impl Soloist {
    /// `exe` doit exister et une clé être enregistrée. Les erreurs arrivent par `ev`.
    pub fn start(exe: PathBuf, volume: u8, normalise: bool, fade_s: u8, ev: UnboundedSender<SolEv>) -> Self {
        let (tx, rx) = unbounded_channel();
        tokio::spawn(async move {
            let (why, expired) = match live(&exe, volume, normalise, fade_s, rx, &ev).await {
                Ok(()) => return, // arrêt demandé, l'enfant est tué en sortant
                Err((_, Some(code))) => (exit_reason(Some(code)), code == EXPIRED),
                Err((e, None)) => (e.to_string(), false),
            };
            log::warn!("soloist : {why}");
            let _ = ev.send(SolEv::Gone { why, expired });
        });
        Self { tx }
    }

    fn send(&self, command: &str, mut args: Value) {
        args["type"] = "command".into();
        args["command"] = command.into();
        let _ = self.tx.send(args);
    }
    /// Sans cela, `play` part vers l'appareil Spotify utilisé en dernier.
    pub fn activate(&self) {
        self.send("activate", json!({}));
    }
    pub fn play(&self, uri: &str) {
        self.send("play", json!({ "uri": uri }));
    }
    pub fn resume(&self) {
        self.send("play", json!({}));
    }
    pub fn pause(&self) {
        self.send("pause", json!({}));
    }
    pub fn seek(&self, ms: u32) {
        self.send("seek", json!({ "position_ms": ms }));
    }
    pub fn volume(&self, v: u8) {
        self.send("set_volume", json!({ "volume": v }));
    }
    pub fn queue(&self, uri: &str) {
        self.send("add_to_queue", json!({ "uri": uri }));
    }
}

async fn live(
    exe: &Path,
    volume: u8,
    normalise: bool,
    fade_s: u8,
    rx: UnboundedReceiver<Value>,
    ev: &UnboundedSender<SolEv>,
) -> std::result::Result<(), (anyhow::Error, Option<i32>)> {
    let dir = data_dir();
    stop_leftover(&dir).await;
    let _ = std::fs::remove_file(dir.join("ws.port"));
    write_fade(&dir.join("settings"), fade_s);
    let spawned = command(exe)
        .args(["--device-name", crate::link::DEVICE, "--integrator-name", "lueur"])
        .args(["--ws", "127.0.0.1:0", "--verbose"])
        .args(["--initial-volume", &volume.to_string()])
        .args(["--volume-normalization", if normalise { "auto" } else { "off" }])
        .args(["--cache-size", "512", "--cache-dir"])
        .arg(dir.join("cache"))
        .arg("--data-dir")
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(t!("impossible de lancer Soloist"));
    let mut child = spawned.map_err(|e| (e, None))?;
    // Vide les tuyaux pour que Soloist ne se bloque pas. Sa doc demande de ne
    // pas diffuser ses journaux : on n'y cherche que les étapes de la connexion.
    if let Some(o) = child.stdout.take() {
        tokio::spawn(watch(o, ev.clone()));
    }
    if let Some(e) = child.stderr.take() {
        tokio::spawn(watch(e, ev.clone()));
    }
    match run(&mut child, &dir, rx, ev).await {
        Ok(()) => Ok(()),
        Err(e) => {
            let end = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            Err((e, end.ok().and_then(Result::ok).and_then(|s| s.code())))
        }
    }
}

/// Les seules lignes du journal qui servent à guider la mise en route.
fn log_event(line: &str) -> Option<SolEv> {
    if line.contains("login failed") || line.contains("session_access_denied") {
        Some(SolEv::KeyRejected)
    } else if line.contains("received addUser") {
        Some(SolEv::Chosen)
    } else if line.contains("Connect session creation failed") {
        Some(SolEv::ChoiceFailed)
    } else {
        None
    }
}

async fn watch(out: impl tokio::io::AsyncRead + Unpin, ev: UnboundedSender<SolEv>) {
    let mut lines = BufReader::new(out).split(b'\n');
    while let Ok(Some(l)) = lines.next_segment().await {
        if let Some(e) = log_event(&String::from_utf8_lossy(&l)) {
            let _ = ev.send(e);
        }
    }
}

async fn run(
    child: &mut Child,
    dir: &Path,
    mut rx: UnboundedReceiver<Value>,
    ev: &UnboundedSender<SolEv>,
) -> Result<()> {
    // Soloist écrit le port choisi dans un fichier quand il est prêt.
    let mut port = None;
    for _ in 0..100 {
        if child.try_wait()?.is_some() {
            bail!(t!("arrêt au démarrage"));
        }
        port = std::fs::read_to_string(dir.join("ws.port")).ok().and_then(|s| s.trim().parse::<u16>().ok());
        if port.is_some() || rx.is_closed() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let port = port.context(t!("Soloist ne démarre pas"))?;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}")).await?;
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(v) => ws.send(Message::text(v.to_string())).await?,
                None => return Ok(()),
            },
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    if let Ok(v) = serde_json::from_str(&t) {
                        for e in parse(&v) {
                            let _ = ev.send(e);
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None => bail!(t!("connexion à Soloist perdue")),
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.into()),
            },
        }
    }
}

fn parse(v: &Value) -> Vec<SolEv> {
    let track = |i: &Value| i["uri"].as_str().filter(|u| !u.is_empty()).map(|u| SolEv::Track(u.to_string()));
    let position = |p: &Value| {
        let ms = p["position_ms"].as_f64()?;
        let speed = p["speed"].as_f64().unwrap_or(1.0);
        // L'horodatage dit quand la position a été relevée.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64;
        let age = p["timestamp_ms"].as_f64().map_or(0.0, |t| (now - t).clamp(0.0, 10_000.0));
        Some(SolEv::Position { ms: (ms + age * speed).max(0.0) as u32, speed: speed as f32 })
    };
    let status = |s: &Value| s.as_str().map(|s| SolEv::Status(s.to_string()));
    let active = |v: &Value| v["is_active"].as_bool().map(SolEv::Active);
    match v["type"].as_str().unwrap_or_default() {
        "auth_state" => {
            let active = v["is_active"].as_bool().unwrap_or(false);
            v["logged_in"].as_bool().map(|logged| SolEv::Auth { logged, active }).into_iter().collect()
        }
        "device_changed" => active(v).into_iter().collect(),
        "playback_state" => [active(v), track(&v["item"]), status(&v["status"]), position(&v["position"])]
            .into_iter()
            .flatten()
            .collect(),
        "track_changed" => track(&v["item"]).into_iter().collect(),
        "playback_changed" => status(&v["status"]).into_iter().collect(),
        "position_sync" => position(&v["position"]).into_iter().collect(),
        "error" => vec![SolEv::Error(v["message"].as_str().unwrap_or("erreur").to_string())],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_setting_keeps_the_other_preferences() {
        let old = "storage.size=512\naudio.crossfade_v2=false\naudio.crossfade_migrated_to_ps=true\na=b=c";
        let on = with_fade(old, 6);
        assert_eq!(on, "storage.size=512\na=b=c\naudio.crossfade_v2=true\naudio.crossfade.time_v2=6000\n");
        assert_eq!(with_fade(&on, 6), on);
        assert_eq!(with_fade(&on, 0), "storage.size=512\na=b=c\naudio.crossfade_v2=false\n");
    }

    #[test]
    fn events_are_understood() {
        let v = json!({"type":"playback_state","status":"playing","item":{"uri":"spotify:track:a"},
            "position":{"position_ms":1500,"speed":1.0}});
        assert_eq!(
            parse(&v),
            [
                SolEv::Track("spotify:track:a".into()),
                SolEv::Status("playing".into()),
                SolEv::Position { ms: 1500, speed: 1.0 }
            ]
        );
        let auth = parse(&json!({"type":"auth_state","logged_in":false}));
        assert_eq!(auth, [SolEv::Auth { logged: false, active: false }]);
        assert_eq!(parse(&json!({"type":"device_changed","is_active":true})), [SolEv::Active(true)]);
        assert!(parse(&json!({"type":"queue_changed"})).is_empty());
    }

    #[test]
    fn the_log_tells_how_pairing_goes() {
        let say = |l: &str| log_event(&format!("23:22:32.234 I [/f:170   ] {l}"));
        assert_eq!(say("zeroconf: received getInfo"), None);
        assert_eq!(say("zeroconf: received addUser"), Some(SolEv::Chosen));
        let failed = "Connect session creation failed: session_auth_info_not_found";
        assert_eq!(say(failed), Some(SolEv::ChoiceFailed));
        let denied = "Auth code grant failed, error: session_access_denied";
        assert_eq!(say(denied), Some(SolEv::KeyRejected));
    }

    #[test]
    fn only_the_program_is_taken_from_the_archive() {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let o = zip::write::SimpleFileOptions::default();
        for (name, data) in [("CHANGELOG.md", "x"), ("soloist/soloist.exe", "MZ")] {
            w.start_file(name, o).unwrap();
            w.write_all(data.as_bytes()).unwrap();
        }
        let bytes = w.finish().unwrap().into_inner();
        let dir = std::env::temp_dir().join(format!("lueur-zip-{}", std::process::id()));
        let exe = unpack(&bytes, &dir).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert!(unpack(b"rien", &dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Faux Soloist : écrit son port, puis échange de vrais messages WebSocket.
    #[cfg(unix)]
    #[tokio::test]
    async fn talks_to_a_running_instance() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("lueur-test-{port}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ws.port"), port.to_string()).unwrap();
        let fake = tokio::spawn(async move {
            let (s, _) = server.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            ws.send(Message::text(r#"{"type":"auth_state","logged_in":true}"#)).await.unwrap();
            ws.next().await.unwrap().unwrap().into_text().unwrap().to_string()
        });
        let mut child = Command::new("sleep").arg("30").kill_on_drop(true).spawn().unwrap();
        let (tx, rx) = unbounded_channel();
        let (etx, mut erx) = unbounded_channel();
        let sol = Soloist { tx };
        sol.play("spotify:track:a");
        let d = dir.clone();
        tokio::spawn(async move { run(&mut child, &d, rx, &etx).await });
        assert_eq!(erx.recv().await, Some(SolEv::Auth { logged: true, active: false }));
        let got: Value = serde_json::from_str(&fake.await.unwrap()).unwrap();
        assert_eq!(got, json!({"type":"command","command":"play","uri":"spotify:track:a"}));
        let _ = std::fs::remove_dir_all(dir);
    }
}
