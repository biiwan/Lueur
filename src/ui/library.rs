//! Accueil, listes de morceaux et recherche.

use super::{App, ambient::top_tint, theme::*, widgets::*};
use crate::pulse::Beat;
use crate::{
    art::{self, Art},
    config::Tint,
    model::{Cmd, Playback, Status, TrackRef, fmt_time, liked_uri},
};
use egui::{Align2, CursorIcon, Rect, RichText, ScrollArea, Sense, Ui, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

const ROW: f32 = 56.0;
const PAD: f32 = 28.0;
const COVER: f32 = 176.0;

/// Ce qu'un clic dans une liste demande.
enum Act {
    Play(usize),
    Open(String, String),
    Enqueue(TrackRef),
    PlayAll,
    Shuffle,
    Retry,
}

impl App {
    /// Image d'une liste : la sienne, celle de son premier morceau, ou un dégradé.
    pub(super) fn list_art(&mut self, uri: &str, name: &str) -> egui::TextureId {
        let url = self.list_cover(uri);
        url.and_then(|u| self.art.texture(&u)).unwrap_or_else(|| self.art.fill(name))
    }

    fn tint_force(&self) -> f32 {
        match self.cfg.tint {
            Tint::None => 0.0,
            Tint::Soft => 1.0,
            Tint::Strong => 2.0,
        }
    }

    fn list_cover(&self, uri: &str) -> Option<String> {
        if uri.ends_with(":collection") {
            return None;
        }
        let own = self.playlists.iter().flatten().find(|p| p.uri == uri).and_then(|p| p.cover.clone());
        own.or_else(|| self.lists.get(uri)?.tracks.first()?.cover_large.clone())
    }

    pub(super) fn home_view(&mut self, ui: &mut Ui) {
        let user = match &self.auth {
            crate::model::Auth::Ready { user } => user.clone(),
            _ => return,
        };
        let mut cards = vec![(liked_uri(&user), t!("Titres likés").to_string())];
        cards.extend(self.playlists.iter().flatten().map(|p| (p.uri.clone(), p.name.clone())));
        let panel = ui.max_rect();
        let c = p();
        let force = self.tint_force();
        let tint = Rect::from_min_size(panel.min, vec2(panel.width(), 260.0));
        top_tint(
            ui.painter(),
            tint,
            RADIUS,
            c.accent.gamma_multiply(0.09 * force),
            c.accent.gamma_multiply(0.05 * force),
        );
        let mut open = None;
        ScrollArea::vertical().id_salt("accueil").auto_shrink(false).show_viewport(ui, |ui, view| {
            let gap = 22.0;
            let width = ui.available_width() - 2.0 * PAD;
            let cols = ((width + gap) / (176.0 + gap)).floor().max(2.0);
            let side = (width - gap * (cols - 1.0)) / cols;
            let cell = side + 48.0;
            let rows = (cards.len() as f32 / cols).ceil();
            let head = 92.0;
            ui.set_height(head + rows * cell + 40.0);
            let min = ui.min_rect().min;
            text_at(ui, min.x + PAD, min.y + 50.0, t!("Ta musique"), heavy(36.0), c.text, width);
            for (i, (uri, name)) in cards.iter().enumerate() {
                let (col, row) = ((i as f32) % cols, (i as f32 / cols).floor());
                let at = vec2(PAD + col * (side + gap), head + row * cell);
                if at.y > view.bottom() + 100.0 || at.y + cell < view.top() {
                    continue;
                }
                let sq = Rect::from_min_size(min + at, Vec2::splat(side));
                let all = Rect::from_min_max(sq.min, sq.max + vec2(0.0, 36.0));
                let r = ui.interact(all, ui.scope_id().with(("carte", i)), Sense::CLICK);
                let hot = r.hovered() || ui.rect_contains_pointer(all);
                let grow = ui.ctx().animate_bool_with_time(r.id, hot, 0.14);
                let sq = sq.expand(3.0 * grow);
                let shadow = egui::Shadow {
                    offset: [0, 8],
                    blur: 22,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(70 + (50.0 * grow) as u8),
                };
                ui.painter().add(shadow.as_shape(sq, egui::CornerRadius::same(10)));
                let tex = self.list_art(uri, name);
                image(ui, sq, tex, 10.0);
                if uri.ends_with(":collection") {
                    let ink = egui::Color32::WHITE;
                    ui.painter().text(
                        sq.center(),
                        Align2::CENTER_CENTER,
                        icon::HEART,
                        icons_fill(side * 0.36),
                        ink,
                    );
                }
                text_at(ui, all.left(), all.bottom() - 13.0, name, bold(15.0), c.text, side);
                if grow > 0.01 {
                    let b = pos2(sq.right() - 34.0, sq.bottom() - 34.0 + 8.0 * (1.0 - grow));
                    let br = Rect::from_center_size(b, Vec2::splat(46.0));
                    let play = ui.interact(br, r.id.with("lire"), Sense::CLICK);
                    if grow > 0.5 {
                        play_circle(ui, b, 22.0, false, play.hovered());
                    }
                    if play.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        open = Some((uri.clone(), name.clone(), true));
                    }
                }
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    open = Some((uri.clone(), name.clone(), false));
                }
            }
        });
        if let Some((uri, name, play)) = open {
            if play {
                self.play_list(uri, name);
            } else {
                self.open_list(uri, name);
            }
        }
    }

    pub(super) fn list_view(&mut self, ui: &mut Ui, uri: &str, name: &str) {
        let (count, total, done, error) = match self.lists.get(uri) {
            Some(l) => (l.tracks.len(), l.total_ms, l.done, l.error.clone()),
            None => (0, 0, false, None),
        };
        let tex = self.list_art(uri, name);
        let colors = self.list_cover(uri).and_then(|u| self.art.colors(&u)).map(|c| c.accent);
        let a = colors.unwrap_or_else(|| art::fill_colors(name).0);
        let force = self.tint_force();
        let mut act = None;
        let head = COVER + 84.0;
        let panel = ui.max_rect();
        let c = p();
        ScrollArea::vertical().id_salt(uri).auto_shrink(false).show_viewport(ui, |ui, view| {
            ui.set_height(head + count as f32 * ROW + 40.0);
            let (top, left, width) = (ui.min_rect().top(), ui.min_rect().left(), ui.available_width());
            if view.top() < head + 60.0 {
                // La teinte de la liste s'efface en défilant.
                let k = 1.0 - (view.top() / (head + 60.0)).clamp(0.0, 1.0);
                // Sur un thème choisi, la teinte reste discrète pour garder ses contrastes.
                let k = if c.dynamic { k } else { k * 0.45 };
                let tint = Rect::from_min_size(panel.min, vec2(panel.width(), 360.0));
                top_tint(
                    ui.painter(),
                    tint,
                    RADIUS,
                    a.gamma_multiply(0.24 * k * force),
                    a.gamma_multiply(0.14 * k * force),
                );
            }
            if view.top() < head {
                let sq = Rect::from_min_size(pos2(left + PAD, top + PAD), Vec2::splat(COVER));
                let shadow = egui::Shadow {
                    offset: [0, 10],
                    blur: 30,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(110),
                };
                ui.painter().add(shadow.as_shape(sq, egui::CornerRadius::same(10)));
                image(ui, sq, tex, 10.0);
                if uri.ends_with(":collection") {
                    let ink = egui::Color32::WHITE;
                    ui.painter().text(sq.center(), Align2::CENTER_CENTER, icon::HEART, icons_fill(66.0), ink);
                }
                let x = sq.right() + 26.0;
                let w = left + width - PAD - x;
                // Le titre rétrécit pour tenir, avant d'être coupé.
                let fit = |s: f32| ui.painter().layout_no_wrap(name.into(), heavy(s), c.text).size().x <= w;
                let size = [48.0, 40.0, 34.0].into_iter().find(|s| fit(*s)).unwrap_or(30.0);
                text_at(ui, x, sq.top() + 58.0, name, heavy(size), c.text, w);
                let sub = match (&error, count, done) {
                    (Some(_), ..) => t!("Impossible de charger cette liste.").to_string(),
                    (_, 0, false) => t!("Chargement…").into(),
                    (_, 0, true) => t!("Rien ici pour l'instant.").into(),
                    _ => {
                        let time = long_time(total) + if done { "" } else { "…" };
                        if count > 1 {
                            t!("{} titres · {}", count, time)
                        } else {
                            t!("{} titre · {}", count, time)
                        }
                    }
                };
                text_at(ui, x, sq.top() + 98.0, &sub, regular(15.0), c.muted, w);
                let row = Rect::from_min_size(pos2(x, sq.bottom() - 40.0), vec2(w, 40.0));
                within(ui, row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if error.is_some() {
                        if button(ui, None, t!("Réessayer"), true).clicked() {
                            act = Some(Act::Retry);
                        }
                    } else if count > 0 {
                        if button(ui, Some(icon::PLAY), t!("Lire"), true).clicked() {
                            act = Some(Act::PlayAll);
                        }
                        if button(ui, Some(icon::SHUFFLE), t!("Aléatoire"), false).clicked() {
                            act = Some(Act::Shuffle);
                        }
                    }
                });
            }
            let Some(list) = self.lists.get(uri) else { return };
            let area = Rect::from_min_size(pos2(left, top + head), vec2(width, 0.0));
            let on_album = uri.starts_with("spotify:album:");
            let range = (view.top() - head, view.bottom() - head);
            rows(ui, area, range, &list.tracks, &self.pb, &mut self.art, self.beat, on_album, &mut act);
        });
        self.act(act, uri, name);
    }

    pub(super) fn search_view(&mut self, ui: &mut Ui) {
        let c = p();
        ui.add_space(22.0);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let field = bar.shrink2(vec2(PAD, 0.0));
        ui.painter().rect_filled(field, 26, c.hover);
        paint_icon(ui, pos2(field.left() + 28.0, field.center().y), icon::SEARCH, 21.0, c.muted);
        let input = Rect::from_min_max(field.min + vec2(52.0, 10.0), field.max - vec2(20.0, 8.0));
        let edit = egui::TextEdit::singleline(&mut self.search.text)
            .font(bold(20.0))
            .hint_text(RichText::new(t!("Un titre, un artiste, un album")).color(c.faint))
            .frame(egui::Frame::NONE)
            .desired_width(input.width());
        let r = ui.put(input, edit);
        if std::mem::take(&mut self.focus_search) {
            r.request_focus();
        }
        if r.changed() {
            self.search.edited = Some(Instant::now());
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        // On attend une courte pause dans la frappe avant d'interroger Spotify.
        if let Some(t) = self.search.edited {
            let wait = Duration::from_millis(450);
            if enter || t.elapsed() >= wait {
                self.search.edited = None;
                let q = self.search.text.trim().to_string();
                if q != self.search.sent {
                    self.search.sent = q.clone();
                    self.search.result = None;
                    if !q.is_empty() {
                        self.send(Cmd::Search(q));
                    }
                }
            } else {
                ui.ctx().request_repaint_after(wait - t.elapsed());
            }
        }
        ui.add_space(14.0);
        let mut act = None;
        match &self.search.result {
            _ if self.search.sent.is_empty() => {}
            None => hint(ui, t!("Recherche…")),
            Some(Err(_)) => {
                hint(ui, t!("La recherche a échoué."));
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    if button(ui, None, t!("Réessayer"), false).clicked() {
                        act = Some(Act::Retry);
                    }
                });
            }
            Some(Ok(t)) if t.is_empty() => {
                hint(ui, &t!("Aucun titre pour « {} ». Vérifie l'orthographe.", self.search.sent));
            }
            Some(Ok(tracks)) => {
                ScrollArea::vertical().id_salt("recherche").auto_shrink(false).show_viewport(
                    ui,
                    |ui, view| {
                        ui.set_height(tracks.len() as f32 * ROW + 40.0);
                        let area = Rect::from_min_size(ui.min_rect().min, vec2(ui.available_width(), 0.0));
                        rows(
                            ui,
                            area,
                            (view.top(), view.bottom()),
                            tracks,
                            &self.pb,
                            &mut self.art,
                            self.beat,
                            false,
                            &mut act,
                        );
                    },
                );
            }
        }
        if matches!(act, Some(Act::Retry)) {
            self.search.result = None;
            self.send(Cmd::Search(self.search.sent.clone()));
            act = None;
        }
        let name = t!("Recherche : {}", self.search.sent);
        self.act(act, "", &name);
    }

    fn act(&mut self, act: Option<Act>, uri: &str, name: &str) {
        match act {
            None => {}
            Some(Act::Play(i)) => {
                let same = match self.lists.get(uri) {
                    Some(l) => l.tracks.get(i),
                    None => self.search.result.as_ref().and_then(|r| r.as_ref().ok()).and_then(|t| t.get(i)),
                }
                .is_some_and(|t| self.pb.track.as_ref().is_some_and(|c| c.uri == t.uri));
                if same
                    && self.pb.source == name
                    && matches!(self.pb.status, Status::Playing | Status::Paused)
                {
                    self.send(Cmd::Toggle);
                } else {
                    self.play_from(uri, name, Some(i));
                }
            }
            Some(Act::PlayAll) => {
                self.send(Cmd::Shuffle(false));
                self.play_from(uri, name, Some(0));
            }
            Some(Act::Shuffle) => {
                self.send(Cmd::Shuffle(true));
                self.play_from(uri, name, None);
            }
            Some(Act::Open(u, n)) => self.open_list(u, n),
            Some(Act::Enqueue(t)) => {
                self.notice = Some((t!("« {} » ajouté à la file.", t.name), Instant::now()));
                self.send(Cmd::Enqueue(t));
            }
            Some(Act::Retry) => {
                self.lists.remove(uri);
                self.open_list(uri.to_string(), name.to_string());
            }
        }
    }
}

pub(super) fn hint(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(RichText::new(text).color(p().muted).size(15.0));
    });
}

fn long_time(ms: u64) -> String {
    let m = ms / 60_000;
    if m >= 60 { format!("{} h {:02}", m / 60, m % 60) } else { format!("{m} min") }
}

/// Vignette d'un morceau, avec un dégradé en attendant l'image.
pub(super) fn thumb(ui: &Ui, art: &mut Art, rect: Rect, t: &crate::model::Track, radius: f32) {
    let tex = t.cover_small.as_deref().and_then(|u| art.texture(u)).unwrap_or_else(|| art.fill(&t.album));
    image(ui, rect, tex, radius);
}

/// Ne dessine que les lignes visibles : une liste de 10 000 titres coûte autant qu'une de 20.
#[expect(clippy::too_many_arguments)]
fn rows(
    ui: &mut Ui,
    area: Rect,
    (from, to): (f32, f32),
    tracks: &[TrackRef],
    pb: &Playback,
    art: &mut Art,
    beat: Beat,
    on_album: bool,
    act: &mut Option<Act>,
) {
    let c = p();
    let first = (from / ROW).floor().max(0.0) as usize;
    let last = ((to / ROW).ceil().max(0.0) as usize).min(tracks.len());
    let playing = pb.track.as_ref().map(|t| t.uri.as_str());
    let (l, r) = (area.left() + PAD, area.right() - PAD);
    let w = r - l;
    let show_album = w > 560.0 && !on_album;
    let text_x = l + 60.0;
    let cols = r - text_x - 100.0;
    let cw_title = if show_album { cols * 0.58 } else { cols };
    for (i, t) in tracks.iter().enumerate().take(last).skip(first) {
        let y = area.top() + i as f32 * ROW;
        let rect = Rect::from_min_max(pos2(l - 10.0, y), pos2(r + 10.0, y + ROW));
        let resp = ui.interact(rect, ui.scope_id().with(("titre", i)), Sense::CLICK);
        let hovered = resp.hovered() || resp.context_menu_opened() || ui.rect_contains_pointer(rect);
        let on = playing == Some(t.uri.as_str());
        if hovered || on {
            ui.painter().rect_filled(
                rect.shrink2(vec2(0.0, 1.0)),
                10,
                if hovered { c.pressed } else { c.hover },
            );
        }
        let cy = rect.center().y;
        let sq = Rect::from_center_size(pos2(l + 22.0, cy), Vec2::splat(42.0));
        thumb(ui, art, sq, t, 6.0);
        if on || hovered {
            ui.painter().rect_filled(sq, 6, egui::Color32::from_black_alpha(130));
            if on && !hovered {
                mark(ui.painter(), pos2(sq.center().x - 12.0, cy), 24.0, c.accent, c.accent2, beat);
            } else {
                let ch = if on && pb.status == Status::Playing { icon::PAUSE } else { icon::PLAY };
                let ink = egui::Color32::WHITE;
                ui.painter().text(sq.center(), Align2::CENTER_CENTER, ch, icons_fill(17.0), ink);
            }
        }
        let color = if on { c.accent_ink } else { c.text };
        text_at(ui, text_x, cy - 10.0, &t.name, bold(15.0), color, cw_title - 20.0);
        if link(ui, text_x, cy + 11.0, &t.artists, cw_title - 20.0, ("artiste", i), !t.artist_uri.is_empty())
        {
            *act = Some(Act::Open(t.artist_uri.clone(), t.main_artist.clone()));
        }
        if show_album {
            let x = text_x + cw_title;
            if link(ui, x, cy, &t.album, cols * 0.42 - 20.0, ("album", i), !t.album_uri.is_empty()) {
                *act = Some(Act::Open(t.album_uri.clone(), t.album.clone()));
            }
        }
        ui.painter().text(pos2(r, cy), Align2::RIGHT_CENTER, fmt_time(t.duration_ms), regular(13.0), c.muted);
        if hovered {
            let b = Rect::from_center_size(pos2(r - 62.0, cy), vec2(30.0, 30.0));
            let add = ui.interact(b, ui.scope_id().with(("ajouter", i)), Sense::CLICK);
            paint_icon(ui, b.center(), icon::PLUS, 17.0, if add.hovered() { c.text } else { c.muted });
            if add.on_hover_text(t!("Ajouter à la file")).clicked() {
                *act = Some(Act::Enqueue(t.clone()));
            }
        }
        if resp.clicked() {
            *act = Some(Act::Play(i));
        }
        resp.context_menu(|ui| {
            let mut item = |ui: &mut Ui, label: &str, a: Act| {
                if ui.button(label).clicked() {
                    *act = Some(a);
                    ui.close();
                }
            };
            item(ui, t!("Lire"), Act::Play(i));
            item(ui, t!("Ajouter à la file"), Act::Enqueue(t.clone()));
            if !t.album_uri.is_empty() {
                item(ui, t!("Voir l'album"), Act::Open(t.album_uri.clone(), t.album.clone()));
            }
            if !t.artist_uri.is_empty() {
                item(ui, t!("Voir l'artiste"), Act::Open(t.artist_uri.clone(), t.main_artist.clone()));
            }
            if ui.button(t!("Copier le lien")).clicked() {
                let id = t.uri.rsplit(':').next().unwrap_or_default();
                ui.ctx().copy_text(format!("https://open.spotify.com/track/{id}"));
                ui.close();
            }
        });
    }
}

/// Texte cliquable, souligné au survol. La zone se limite aux mots.
pub(super) fn link(
    ui: &mut Ui,
    x: f32,
    y: f32,
    text: &str,
    width: f32,
    id: impl std::hash::Hash + std::fmt::Debug,
    active: bool,
) -> bool {
    let c = p();
    let g = elided(ui, text, regular(14.0), c.muted, width);
    let rect = Rect::from_min_size(pos2(x, (y - g.size().y / 2.0).round()), g.size());
    if !active || text.is_empty() {
        ui.painter().galley(rect.min, g, c.muted);
        return false;
    }
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
    let color = if r.hovered() { c.text } else { c.muted };
    ui.painter().galley_with_override_text_color(rect.min, g, color);
    if r.hovered() {
        ui.painter().hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0, c.text));
    }
    r.clicked()
}
