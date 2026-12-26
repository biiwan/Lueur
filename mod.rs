//! L'interface : fenêtre, barre latérale, lecteur et aiguillage des vues.

mod ambient;
pub mod frame;
pub mod installer;
mod karaoke;
mod library;
mod login;
mod looks;
mod now;
mod panels;
mod player;
mod settings;
mod setup;
mod stage;
pub mod theme;
mod themes;
mod widgets;

use crate::{
    art::Art,
    config::Config,
    lyrics::Lyrics,
    media::{self, Press},
    model::*,
    pulse::{Beat, Pulse},
    spicetify::{self, Theme},
};
use ambient::{Ambient, Wash};
use egui::{Align, Color32, CursorIcon, Key, Layout, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use karaoke::Karaoke;
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};
use theme::*;
use tokio::sync::mpsc::UnboundedSender;
use widgets::{RADIUS, within};

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Home,
    List {
        uri: String,
        name: String,
    },
    Search,
    Lyrics,
    Queue,
    Eq,
    Themes,
    Settings,
    /// Mise en route de Soloist.
    Setup,
}

struct Immersive {
    /// La fenêtre était déjà agrandie avant.
    was_max: bool,
    since: Instant,
}

/// Plus petite fenêtre utilisable.
pub const MIN_SIZE: [f32; 2] = [860.0, 560.0];

/// Barre latérale : pochettes seules, puis largeurs permises.
const SIDE_COMPACT: f32 = 68.0;
const SIDE_MIN: f32 = 176.0;
const SIDE_MAX: f32 = 420.0;

/// Tailles proposées pour l'affichage.
const ZOOMS: [f32; 5] = [0.8, 0.9, 1.0, 1.15, 1.3];

#[derive(Default)]
struct List {
    tracks: Vec<TrackRef>,
    total_ms: u64,
    done: bool,
    error: Option<String>,
}

#[derive(Default)]
struct SearchState {
    text: String,
    /// Dernière recherche envoyée.
    sent: String,
    edited: Option<Instant>,
    result: Option<Result<Vec<TrackRef>, String>>,
}

#[derive(Default)]
struct LyricsState {
    uri: String,
    data: Option<Result<Lyrics, String>>,
}

pub struct App {
    cmd: UnboundedSender<Cmd>,
    rx: Receiver<Ev>,
    cfg: Config,
    /// Réglages modifiés, envoyés au moteur après un court calme.
    cfg_dirty: bool,
    auth: Auth,
    playlists: Option<Vec<PlaylistRef>>,
    lists: HashMap<String, List>,
    view: View,
    /// Dernière liste ou recherche, où l'on revient en fermant un panneau.
    home: View,
    search: SearchState,
    focus_search: bool,
    pb: Playback,
    /// Liste en cours de lecture et nombre de morceaux déjà transmis au moteur.
    feeding: Option<(String, usize)>,
    lyrics: LyricsState,
    /// Liste à lancer dès que ses premiers morceaux arrivent.
    autoplay: Option<(String, String)>,
    art: Art,
    ambient: Ambient,
    karaoke: Karaoke,
    frame: Instant,
    themes: Vec<Theme>,
    /// Palette d'un thème choisi ; sinon, celle de la pochette.
    fixed: Option<Palette>,
    theme_link: String,
    theme_busy: bool,
    theme_tx: Sender<Result<String, String>>,
    theme_rx: Receiver<Result<String, String>>,
    notice: Option<(String, Instant)>,
    install_if_missing: bool,
    soloist: SoloistState,
    link: Link,
    soloist_key: String,
    /// Paroles plein cadre, barre des tâches visible.
    immersive: Option<Immersive>,
    pulse: Pulse,
    beat: Beat,
    /// La fenêtre est assez large pour le panneau du morceau en cours.
    now_fits: bool,
    /// Pages quittées et pages d'où l'on est revenu, comme dans un navigateur.
    past: Vec<View>,
    ahead: Vec<View>,
    /// Page affichée à l'image d'avant.
    shown: View,
    /// Agrandissement déjà appliqué à la fenêtre.
    zoomed: f32,
    min_size_due: bool,
    seeking: Option<f32>,
    unmuted: f32,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Config,
        cmd: UnboundedSender<Cmd>,
        rx: Receiver<Ev>,
    ) -> Self {
        frame::prepare(cc);
        #[cfg(windows)]
        if let Some(w) = frame::handle(cc) {
            crate::media::attach(w, cmd.clone());
        }
        theme::install(&cc.egui_ctx);
        let home = View::Home;
        let (theme_tx, theme_rx) = channel();
        let mut app = Self {
            cmd,
            rx,
            unmuted: cfg.volume.max(0.3),
            cfg,
            cfg_dirty: false,
            auth: Auth::Restoring,
            playlists: None,
            lists: HashMap::new(),
            view: home.clone(),
            home,
            search: SearchState::default(),
            focus_search: false,
            pb: Playback::default(),
            feeding: None,
            lyrics: LyricsState::default(),
            autoplay: None,
            art: Art::new(cc.egui_ctx.clone()),
            ambient: Ambient::default(),
            karaoke: Karaoke::default(),
            frame: Instant::now(),
            themes: spicetify::load_all(),
            fixed: None,
            theme_link: String::new(),
            theme_busy: false,
            theme_tx,
            theme_rx,
            notice: None,
            install_if_missing: false,
            soloist: SoloistState::Off,
            link: Link::Idle,
            soloist_key: String::new(),
            immersive: None,
            pulse: Pulse::default(),
            beat: Beat::default(),
            now_fits: false,
            past: vec![],
            ahead: vec![],
            shown: View::Home,
            zoomed: 0.0,
            min_size_due: false,
            seeking: None,
        };
        app.apply_theme();
        app
    }

    fn send(&self, c: Cmd) {
        let _ = self.cmd.send(c);
    }

    fn open_list(&mut self, uri: String, name: String) {
        let stale = self.lists.get(&uri).is_none_or(|l| l.error.is_some());
        if stale {
            self.lists.insert(uri.clone(), List::default());
            self.send(Cmd::Open { uri: uri.clone() });
        }
        self.go(View::List { uri, name });
    }

    fn go(&mut self, v: View) {
        if matches!(v, View::Home | View::List { .. } | View::Search) {
            self.home = v.clone();
        }
        self.focus_search = v == View::Search;
        self.view = v;
    }

    /// Ouvre un panneau, ou le referme s'il est déjà là.
    fn toggle_view(&mut self, v: View) {
        if self.view == v {
            self.close_panel();
        } else {
            self.view = v;
        }
    }

    fn close_panel(&mut self) {
        self.view = self.home.clone();
    }

    /// Retour et avance : boutons latéraux de la souris, ou Alt et flèches.
    fn travel(&mut self, ui: &Ui) {
        // Toute page ouverte autrement que par ici s'ajoute à l'historique.
        if self.view != self.shown {
            let left = std::mem::replace(&mut self.shown, self.view.clone());
            self.past.push(left);
            self.ahead.clear();
            if self.past.len() > 60 {
                self.past.remove(0);
            }
        }
        let (back, forth) = ui.input_mut(|i| {
            use egui::PointerButton::{Extra1, Extra2};
            (
                i.pointer.button_pressed(Extra1) || i.consume_key(Modifiers::ALT, Key::ArrowLeft),
                i.pointer.button_pressed(Extra2) || i.consume_key(Modifiers::ALT, Key::ArrowRight),
            )
        });
        if back {
            self.step(true);
        } else if forth {
            self.step(false);
        }
    }

    fn step(&mut self, back: bool) {
        let to = if back { self.past.pop() } else { self.ahead.pop() };
        let Some(v) = to else { return };
        let left = std::mem::replace(&mut self.shown, v.clone());
        if back { &mut self.ahead } else { &mut self.past }.push(left);
        self.go(v);
        self.focus_search = false;
    }

    /// Paroles plein cadre. La fenêtre est agrandie et non mise en plein écran
    /// total, pour que la barre des tâches de Windows reste utilisable ; F11
    /// couvre tout.
    fn expand(&mut self, ui: &Ui) {
        self.immersive = Some(Immersive { was_max: frame::maximized(ui), since: Instant::now() });
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }

    /// Revient à la fenêtre d'avant.
    fn shrink(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        if let Some(i) = self.immersive.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(i.was_max));
        }
    }

    /// Taille de l'affichage : celle des réglages, ou Ctrl +, Ctrl - et Ctrl 0.
    fn zoom(&mut self, ctx: &egui::Context) {
        use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_IN_SECONDARY, ZOOM_OUT, ZOOM_RESET};
        let hit = |s| ctx.input_mut(|i| i.consume_shortcut(s));
        let now = self.cfg.zoom;
        let to = if hit(&ZOOM_IN) || hit(&ZOOM_IN_SECONDARY) {
            ZOOMS.into_iter().find(|z| *z > now + 0.01)
        } else if hit(&ZOOM_OUT) {
            ZOOMS.into_iter().rev().find(|z| *z < now - 0.01)
        } else if hit(&ZOOM_RESET) {
            Some(1.0)
        } else {
            None
        };
        if let Some(z) = to {
            self.cfg.zoom = z;
            self.cfg_dirty = true;
        }
        if self.zoomed != self.cfg.zoom {
            self.zoomed = self.cfg.zoom;
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            ctx.set_zoom_factor(self.cfg.zoom.clamp(ZOOMS[0], ZOOMS[4]));
            self.min_size_due = true;
            ctx.request_repaint();
        } else if std::mem::take(&mut self.min_size_due) {
            // En points, donc à renvoyer une image plus tard, à la nouvelle échelle.
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(MIN_SIZE.into()));
        }
    }

    /// Lance une liste sans l'ouvrir ; attend ses morceaux s'il le faut.
    fn play_list(&mut self, uri: String, name: String) {
        if self.lists.get(&uri).is_some_and(|l| !l.tracks.is_empty()) {
            self.play_from(&uri, &name, None);
            return;
        }
        if self.lists.get(&uri).is_none_or(|l| l.error.is_some()) {
            self.lists.insert(uri.clone(), List::default());
            self.send(Cmd::Open { uri: uri.clone() });
        }
        self.autoplay = Some((uri, name));
    }

    fn play_from(&mut self, uri: &str, name: &str, index: Option<usize>) {
        let tracks = if uri.is_empty() {
            match &self.search.result {
                Some(Ok(t)) => t.clone(),
                _ => return,
            }
        } else {
            match self.lists.get(uri) {
                Some(l) => l.tracks.clone(),
                None => return,
            }
        };
        self.feeding = (!uri.is_empty()).then(|| (uri.to_string(), tracks.len()));
        self.send(Cmd::Play { tracks, index, source: name.to_string() });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Ev::Auth(a) => {
                    match &a {
                        Auth::LoggedOut | Auth::Failed(_) => {
                            self.playlists = None;
                            self.lists.clear();
                            self.search = SearchState::default();
                            self.feeding = None;
                            self.go(View::Home);
                        }
                        _ => {}
                    }
                    self.auth = a;
                }
                Ev::Playlists(p) => self.playlists = Some(p),
                Ev::PlaylistCover { uri, url } => {
                    if let Some(p) = self.playlists.iter_mut().flatten().find(|p| p.uri == uri) {
                        p.cover = Some(url);
                    }
                }
                Ev::Tracks { uri, tracks, first, done } => {
                    let list = self.lists.entry(uri.clone()).or_default();
                    if first {
                        list.tracks.clear();
                        list.total_ms = 0;
                    }
                    list.error = None;
                    list.done = done;
                    list.total_ms += tracks.iter().map(|t| u64::from(t.duration_ms)).sum::<u64>();
                    list.tracks.extend(tracks);
                    if let Some((u, n)) = &mut self.feeding
                        && *u == uri
                        && *n < list.tracks.len()
                    {
                        let more = list.tracks[*n..].to_vec();
                        *n = list.tracks.len();
                        let _ = self.cmd.send(Cmd::Extend(more));
                    }
                    if let Some((u, name)) = self.autoplay.take_if(|a| a.0 == uri) {
                        self.play_from(&u, &name, None);
                    }
                }
                Ev::TracksFailed { uri, error } => {
                    self.lists.entry(uri).or_default().error = Some(error);
                }
                Ev::Search { query, result } => {
                    if query == self.search.sent {
                        self.search.result = Some(result);
                    }
                }
                Ev::Playback(p) => self.pb = p,
                Ev::Lyrics { uri, lyrics } => {
                    if uri == self.lyrics.uri {
                        self.lyrics.data = Some(lyrics);
                    }
                }
                Ev::Notice(n) => self.notice = Some((n, Instant::now())),
                Ev::KeyDenied => self.view = View::Setup,
                Ev::Soloist(s) => {
                    if s == SoloistState::Missing && std::mem::take(&mut self.install_if_missing) {
                        self.send(Cmd::SoloistInstall);
                    }
                    // Lié : on quitte Spotify des yeux et on revient à la musique.
                    if s == SoloistState::Ready && self.link.busy() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    self.soloist = s;
                }
                Ev::Link(l) => {
                    if self.link.busy() && !l.busy() && l != Link::Idle {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    self.link = l;
                }
            }
        }
        while let Ok(r) = self.theme_rx.try_recv() {
            self.theme_imported(r);
        }
    }

    fn shortcuts(&mut self, ui: &Ui) {
        let (find, back) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::F) || i.consume_key(Modifiers::COMMAND, Key::K),
                i.key_pressed(Key::Escape),
            )
        });
        if find {
            self.go(View::Search);
        }
        if back {
            // Échap quitte d'abord le plein écran, puis le panneau ouvert.
            if self.immersive.is_some() || frame::fullscreen(ui) {
                self.shrink(ui.ctx());
            } else {
                self.close_panel();
            }
        }
        if ui.input(|i| i.key_pressed(Key::F11)) {
            if frame::fullscreen(ui) {
                self.shrink(ui.ctx());
            } else {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }
        self.travel(ui);
        for (key, press) in [
            (Key::MediaPlayPause, Press::Toggle),
            (Key::MediaTrackNext, Press::Next),
            (Key::MediaTrackPrevious, Press::Prev),
        ] {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                media::press(&self.cmd, press, media::From::Window);
            }
        }
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        if self.view == View::Lyrics && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::V)) {
            self.cfg.lyric_style = self.cfg.lyric_style.next();
            self.cfg_dirty = true;
            self.notice = Some((looks::style_name(self.cfg.lyric_style).into(), Instant::now()));
        }
        let step = ui.input_mut(|i| {
            i.count_and_consume_key(Modifiers::COMMAND, Key::ArrowUp) as f32
                - i.count_and_consume_key(Modifiers::COMMAND, Key::ArrowDown) as f32
        });
        if step != 0.0 {
            // Par pas de 5 %, sur des valeurs rondes.
            self.cfg.volume = ((self.cfg.volume * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
            self.cfg_dirty = true;
            let percent = (self.cfg.volume * 100.0).round();
            self.notice = Some((t!("Volume : {} %", percent), Instant::now()));
        }
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::Space) {
                let _ = self.cmd.send(Cmd::Toggle);
            }
            if i.consume_key(Modifiers::COMMAND, Key::ArrowRight) {
                let _ = self.cmd.send(Cmd::Next);
            }
            if i.consume_key(Modifiers::COMMAND, Key::ArrowLeft) {
                let _ = self.cmd.send(Cmd::Prev);
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, rect: Rect) {
        let c = p();
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(14.0);
        // D'après la largeur du moment : pendant l'animation, les noms n'ont pas encore la place.
        let compact = side_is_narrow(rect);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let (a, b) = if c.dynamic { (c.accent, c.accent2) } else { (c.side_text, c.side_text) };
        let x = if compact { r.center().x - 13.0 } else { r.left() + 9.0 };
        let w = widgets::mark(ui.painter(), pos2(x, r.center().y), 26.0, a, b, self.beat);
        if !compact {
            widgets::text_at(ui, r.left() + 18.0 + w, r.center().y, "Lueur", heavy(19.0), c.side_text, 200.0);
        }
        ui.add_space(14.0);
        let item = if compact { side_icon } else { side_item };
        if item(ui, icon::HOME, t!("Accueil"), self.view == View::Home).clicked() {
            self.go(View::Home);
        }
        if item(ui, icon::SEARCH, t!("Rechercher"), self.view == View::Search).clicked() {
            self.go(View::Search);
        }
        let Auth::Ready { user } = &self.auth else { return };
        let mut items = vec![(liked_uri(user), t!("Titres likés").to_string())];
        let loading = self.playlists.is_none();
        items.extend(self.playlists.iter().flatten().map(|p| (p.uri.clone(), p.name.clone())));
        ui.add_space(10.0);
        let mut open = None;
        let row = 50.0;
        let foot_h = if compact { 90.0 } else { 48.0 };
        egui::ScrollArea::vertical()
            .id_salt("playlists")
            .max_height(rect.bottom() - foot_h - 8.0 - ui.cursor().top())
            .auto_shrink(false)
            .show_rows(ui, row, items.len(), |ui, range| {
                for (uri, name) in &items[range] {
                    let on = matches!(&self.view, View::List { uri: u, .. } if u == uri);
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::CLICK);
                    if on || resp.hovered() {
                        ui.painter().rect_filled(r, 10, if on { c.side_pressed() } else { c.side_hover() });
                    }
                    let x = if compact { r.center().x } else { r.left() + 27.0 };
                    let sq = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(38.0));
                    let tex = self.list_art(uri, name);
                    widgets::image(ui, sq, tex, 6.0);
                    if uri.ends_with(":collection") {
                        let (a, f) = (egui::Align2::CENTER_CENTER, icons_fill(18.0));
                        ui.painter().text(sq.center(), a, icon::HEART, f, Color32::WHITE);
                    }
                    let color = if on || resp.hovered() { c.side_text } else { c.side_muted };
                    let x = sq.right() + 12.0;
                    let font = if on { bold(14.0) } else { regular(14.0) };
                    if !compact {
                        widgets::text_at(ui, x, r.center().y, name, font, color, r.right() - 8.0 - x);
                    }
                    let resp = if compact { resp.on_hover_text(name) } else { resp };
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        open = Some((uri.clone(), name.clone()));
                    }
                }
                if loading && !compact {
                    ui.label(egui::RichText::new(format!("   {}", t!("Chargement…"))).color(c.side_muted));
                }
            });
        if let Some((uri, name)) = open {
            self.open_list(uri, name);
        }
        let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - foot_h), rect.max - vec2(0.0, 8.0));
        self.side_footer(ui, foot);
    }

    /// Message passager, en bas au centre.
    /// Part visible de la barre en plein écran, de 0 à 1.
    fn bar_shown(&mut self, ui: &Ui, area: Rect, bar: Rect) -> f32 {
        let id = egui::Id::unique("barre en plein écran");
        let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        // Une fois sortie, elle reste tant que la souris est dessus ou juste à côté.
        let from = if was { bar.top() - 40.0 } else { area.bottom() - 70.0 };
        let near = ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| m.y >= from);
        let held = was && ui.input(|i| i.pointer.any_down());
        let on = near || held;
        ui.data_mut(|d| d.insert_temp(id, on));
        ui.ctx().animate_bool_with_time(id, on, 0.18)
    }

    fn notices(&mut self, ui: &Ui, area: Rect) {
        let Some((text, since)) = &self.notice else { return };
        let left = Duration::from_secs(6).saturating_sub(since.elapsed());
        if left.is_zero() {
            self.notice = None;
            return;
        }
        ui.ctx().request_repaint_after(left);
        let g = widgets::elided(ui, text, regular(14.0), p().text, area.width() - 80.0);
        let rect =
            Rect::from_center_size(pos2(area.center().x, area.bottom() - 36.0), g.size() + vec2(32.0, 20.0));
        ui.painter().rect_filled(rect, 20, p().popup);
        ui.painter().rect_stroke(rect, 20, egui::Stroke::new(1.0, p().line), egui::StrokeKind::Inside);
        ui.painter().galley(rect.center() - g.size() / 2.0, g, p().text);
    }
}

fn side_is_narrow(rect: Rect) -> bool {
    rect.width() < SIDE_MIN - 24.0
}

/// Élément de la barre réduite : l'icône seule, son nom au survol.
fn side_icon(ui: &mut Ui, ch: char, label: &str, on: bool) -> egui::Response {
    let c = p();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::CLICK);
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 10, if on { c.side_pressed() } else { c.side_hover() });
    }
    let color = if on || r.hovered() { c.side_text } else { c.side_muted };
    widgets::paint_icon(ui, rect.center(), ch, 20.0, color);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand)
}

fn side_item(ui: &mut Ui, ch: char, label: &str, on: bool) -> egui::Response {
    let c = p();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::CLICK);
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 10, if on { c.side_pressed() } else { c.side_hover() });
    }
    let color = if on || r.hovered() { c.side_text } else { c.side_muted };
    widgets::paint_icon(ui, pos2(rect.left() + 21.0, rect.center().y), ch, 19.0, color);
    let font = if on { bold(15.0) } else { regular(15.0) };
    widgets::text_at(ui, rect.left() + 42.0, rect.center().y, label, font, color, rect.width() - 50.0);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

impl App {
    /// Met à jour l'ambiance et la palette, puis peint le fond de la fenêtre.
    fn dress(&mut self, ui: &mut Ui, area: Rect, stage: bool) {
        self.art.update();
        let url = self.pb.track.as_ref().and_then(|t| t.cover_large.clone());
        if let Some(c) = url.and_then(|u| self.art.colors(&u)) {
            self.ambient.show(c);
        }
        let dt = self.frame.elapsed().as_secs_f32().min(0.1);
        self.frame = Instant::now();
        if stage && self.cfg.rich_lyrics && self.pb.status == Status::Playing {
            self.ambient.clock += dt;
        }
        if self.ambient.fading() {
            ui.ctx().request_repaint();
        }
        // Les paroles gardent toujours les couleurs de la pochette.
        let palette = match self.fixed {
            Some(f) if !stage => f,
            _ => {
                let (a, b) = self.ambient.accents();
                Palette::album(a, b, self.ambient.shade())
            }
        };
        if palette != p() {
            theme::set(palette);
            theme::style(ui.ctx());
        }
        if palette.dynamic {
            let t = self.cfg.tint;
            self.ambient.paint(ui.painter(), area, if stage { Wash::stage(t) } else { Wash::app(t) });
        } else {
            ui.painter().rect_filled(area, 0, palette.bg);
        }
    }

    fn dropped(&mut self, ui: &Ui) {
        // `soloist.exe` s'installe, un dossier de thème ou un color.ini s'importe.
        let Some(path) = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) else {
            return;
        };
        if path.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("soloist")) && path.is_file() {
            self.send(Cmd::SoloistPath(path));
        } else {
            self.theme_imported(spicetify::import_path(&path).map_err(|e| e.to_string()));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let area = ui.max_rect();
        self.zoom(ui.ctx());
        self.content(ui, frame);
        if !self.alone(ui) {
            frame::controls(ui, area);
        }
        frame::finish(ui, area);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        frame::CLEAR
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.send(Cmd::Quit);
        // Le moteur coupe Soloist et lui rend son volume : un court instant suffit.
        let start = Instant::now();
        while !self.cmd.is_closed() && start.elapsed() < Duration::from_millis(800) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

impl App {
    /// Largeur de la barre latérale, avec une transition courte quand elle se replie.
    fn side_size(&self, ui: &Ui, area: Rect) -> f32 {
        let most = (area.width() * 0.36).min(SIDE_MAX);
        let to = if self.cfg.side_compact {
            SIDE_COMPACT
        } else if area.width() < 1000.0 {
            self.cfg.side_width.clamp(SIDE_MIN, 210.0)
        } else {
            self.cfg.side_width.clamp(SIDE_MIN, most)
        };
        ui.ctx().animate_value_with_time(egui::Id::unique("largeur latérale"), to, 0.09)
    }

    /// Bord que l'on tire pour élargir la barre latérale ou la réduire aux
    /// pochettes. Un double-clic passe de l'une à l'autre.
    fn side_edge(&mut self, ui: &Ui, side: Rect, gap: f32) {
        let grip =
            Rect::from_min_max(side.right_top() - vec2(3.0, 0.0), side.right_bottom() + vec2(gap, 0.0));
        let r = ui
            .interact(grip, egui::Id::unique("bord latéral"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if r.hovered() || r.dragged() {
            let line = Rect::from_center_size(
                pos2(side.right() + gap / 2.0, side.center().y),
                vec2(3.0, side.height() - 28.0),
            );
            ui.painter().rect_filled(line, 2, if r.dragged() { p().accent } else { p().pressed });
        }
        if r.double_clicked() {
            self.cfg.side_compact = !self.cfg.side_compact;
            self.cfg_dirty = true;
        } else if r.dragged()
            && let Some(m) = r.interact_pointer_pos()
        {
            let w = m.x - side.left();
            self.cfg.side_compact = w < (SIDE_MIN + SIDE_COMPACT) / 2.0;
            if !self.cfg.side_compact {
                self.cfg.side_width = w.clamp(SIDE_MIN, SIDE_MAX);
            }
        }
        if r.drag_stopped() {
            self.cfg_dirty = true;
        }
    }

    /// Précédent et suivant, au-dessus de la page.
    fn arrows(&mut self, ui: &mut Ui, at: egui::Pos2) {
        let row = Rect::from_min_size(at, vec2(72.0, 30.0));
        let (back, forth) = (!self.past.is_empty(), !self.ahead.is_empty());
        within(ui, row, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (ch, tip, on, b) in
                [(icon::BACK, t!("Retour"), back, true), (icon::FORTH, t!("Avancer"), forth, false)]
            {
                let button = |ui: &mut Ui| widgets::icon_button(ui, ch, 16.0, false, tip).clicked();
                if ui.add_enabled_ui(on, button).inner {
                    self.step(b);
                }
            }
        });
    }

    /// Paroles plein cadre, sans barre de lecture ni boutons de fenêtre.
    fn alone(&self, ui: &Ui) -> bool {
        let ready = matches!(self.auth, Auth::Ready { .. });
        ready && self.view == View::Lyrics && (self.immersive.is_some() || frame::fullscreen(ui))
    }

    fn content(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(feature = "demo")]
        if ui.ctx().cumulative_frame_nr() % 60 == 0 {
            log::info!("image : {:.2} ms de calcul", frame.info().cpu_usage.unwrap_or(0.0) * 1000.0);
        }
        let _ = frame;
        self.receive(ui.ctx());
        let area = ui.max_rect();
        let ready = matches!(self.auth, Auth::Ready { .. });
        let stage = !ready || self.view == View::Lyrics;
        self.dress(ui, area, stage);
        if let Some(i) = &self.immersive {
            // Quitter les paroles rend la fenêtre d'avant ; l'avoir réduite à la main suffit aussi.
            if !stage {
                self.shrink(ui.ctx());
            } else if i.since.elapsed() > Duration::from_secs(1)
                && !frame::maximized(ui)
                && !frame::fullscreen(ui)
            {
                self.immersive = None;
            }
        }
        if !self.alone(ui) {
            frame::drag(ui, area);
        }
        self.dropped(ui);
        if !ready {
            self.login_view(ui);
            return;
        }
        self.shortcuts(ui);
        let c = p();
        let gap = 10.0;
        let inner = area.shrink(gap);
        let bar = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 88.0), inner.max);
        let above = Rect::from_min_max(inner.min, pos2(inner.right(), bar.top() - gap));
        let down = Layout::top_down(Align::Min);
        // Paroles en plein écran : la barre ne se montre que si la souris vient en bas.
        let alone = self.alone(ui);
        let shown = if alone { self.bar_shown(ui, area, bar) } else { 1.0 };
        let hidden = (1.0 - shown) * (area.bottom() - bar.top() + 8.0);
        let bar = bar.translate(vec2(0.0, hidden));
        self.now_fits = !stage && area.width() >= now::ROOM;
        if stage {
            let full = Rect::from_min_max(
                area.min,
                pos2(area.right(), if alone { area.bottom() } else { bar.top() }),
            );
            self.karaoke.covered = alone && shown > 0.0 && ui.rect_contains_pointer(bar);
            within(ui, full, down, |ui| self.stage_view(ui, full));
            self.notices(ui, full.with_max_y(full.bottom().min(bar.top())));
        } else {
            let side = Rect::from_min_size(above.min, vec2(self.side_size(ui, area), above.height()));
            // Sous les boutons de la fenêtre, qui occupent la bande du haut.
            let top = area.top() + frame::STRIP;
            let mut main = Rect::from_min_max(pos2(side.right() + gap, top), above.max);
            if self.now_fits && self.cfg.now_panel && self.pb.track.is_some() {
                let w = (area.width() * 0.24).clamp(264.0, 340.0);
                let now = main.with_min_x(main.right() - w);
                main.set_right(now.left() - gap);
                ui.painter().rect_filled(now, RADIUS, c.panel);
                within(ui, now, down, |ui| {
                    ui.set_clip_rect(now);
                    self.now_panel(ui, now);
                });
            }
            self.arrows(ui, pos2(main.left(), area.top() + 6.0));
            ui.painter().rect_filled(side, RADIUS, c.side);
            ui.painter().rect_filled(main, RADIUS, c.panel);
            let nav = side.shrink2(vec2(8.0, 0.0));
            within(ui, nav, down, |ui| {
                ui.set_clip_rect(side);
                self.sidebar(ui, nav);
            });
            within(ui, main, down, |ui| {
                ui.set_clip_rect(main);
                match self.view.clone() {
                    View::Home => self.home_view(ui),
                    View::List { uri, name } => self.list_view(ui, &uri, &name),
                    View::Search => self.search_view(ui),
                    View::Queue => self.queue_view(ui),
                    View::Eq => self.eq_view(ui),
                    View::Themes => self.themes_view(ui),
                    View::Settings => self.settings_view(ui),
                    View::Setup => self.setup_view(ui),
                    View::Lyrics => {}
                }
            });
            self.notices(ui, main);
            self.side_edge(ui, side, gap);
        }
        if !alone {
            ui.painter().rect_filled(bar, RADIUS, c.player);
        }
        if alone && shown > 0.0 {
            // Posée sur les paroles : fond opaque, et les clics ne passent pas au travers.
            let shadow = egui::Shadow {
                offset: [0, 4],
                blur: 28,
                spread: 0,
                color: egui::Color32::from_black_alpha(140),
            };
            ui.painter().add(shadow.as_shape(bar, egui::CornerRadius::same(RADIUS as u8)));
            ui.painter().rect_filled(bar, RADIUS, c.bg);
            ui.painter().rect_filled(bar, RADIUS, c.player);
            ui.interact(bar, egui::Id::unique("fond de la barre"), Sense::CLICK);
        }
        if shown > 0.0 {
            within(ui, bar, down, |ui| self.player_bar(ui, bar));
        }
        // Un réglage glissé à la souris n'est écrit sur le disque qu'au relâchement ;
        // le volume et l'égaliseur, eux, passent tout de suite.
        if self.cfg_dirty {
            self.cfg_dirty = false;
            self.send(Cmd::Config(Box::new(self.cfg.clone())));
        }
        let playing = self.pb.status == Status::Playing;
        let hidden = ui.input(|i| i.viewport().minimized.unwrap_or(false));
        let beating = playing && self.cfg.logo_beat && !stage && !hidden;
        self.pulse.listen(beating);
        self.beat = self.pulse.get();
        if playing {
            let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
            let ms = match (beating, focused) {
                (true, true) => 25,
                (true, false) => 66,
                (false, true) => 200,
                (false, false) => 1000,
            };
            ui.ctx().request_repaint_after(Duration::from_millis(ms));
        }
    }
}
