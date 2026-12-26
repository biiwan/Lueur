//! Vue paroles en plein cadre : pochette à gauche, texte animé à droite.

use super::{App, LyricsState, frame, looks::look, theme::*, widgets::*};
use crate::{
    config::LyricStyle,
    model::{Cmd, Status},
};
use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, ScrollArea, Ui, pos2, vec2};
use std::time::Duration;

impl App {
    pub(super) fn stage_view(&mut self, ui: &mut Ui, area: Rect) {
        self.stage_content(ui, area);
        // Après les paroles : posés dessous, leurs lignes prenaient le clic à la place des boutons.
        let full = self.immersive.is_some() || frame::fullscreen(ui);
        if full {
            // Dans le coin, assez grand pour s'attraper sans viser.
            let top = Rect::from_min_max(
                pos2(area.right() - 170.0, area.top() + 12.0),
                pos2(area.right() - 14.0, area.top() + 56.0),
            );
            within(ui, top, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if icon_button(ui, icon::SHRINK, 26.0, false, t!("Quitter le plein écran")).clicked() {
                    self.shrink(ui.ctx());
                }
                if icon_button(ui, icon::DOWN, 26.0, false, t!("Fermer les paroles")).clicked() {
                    self.shrink(ui.ctx());
                    self.close_panel();
                }
                self.look_button(ui, 26.0);
            });
            return;
        }
        // En fenêtre, sur la même ligne que ses boutons et à leur gauche.
        let top = Rect::from_min_max(
            area.min + vec2(20.0, 2.0),
            pos2(area.right() - frame::CONTROLS - 8.0, area.top() + 40.0),
        );
        within(ui, top, Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, icon::DOWN, 20.0, false, t!("Fermer les paroles")).clicked() {
                self.close_panel();
            }
            if icon_button(ui, icon::EXPAND, 19.0, false, t!("Plein écran")).clicked() {
                self.expand(ui);
            }
            self.look_button(ui, 20.0);
        });
    }

    fn stage_content(&mut self, ui: &mut Ui, area: Rect) {
        let Some(track) = self.pb.track.clone() else {
            message(ui, area, t!("Lance un morceau pour voir ses paroles."));
            return;
        };
        if self.lyrics.uri != track.uri {
            self.lyrics = LyricsState { uri: track.uri.clone(), ..Default::default() };
            self.send(Cmd::Lyrics(track.clone()));
        }

        let empty = match &self.lyrics.data {
            None => Some(t!("Recherche des paroles…")),
            Some(Err(_)) => Some(t!("Impossible de charger les paroles. Vérifie ta connexion.")),
            Some(Ok(l)) if l.instrumental => Some(t!("Morceau instrumental.")),
            Some(Ok(l)) if l.lines.is_empty() => Some(t!("Pas de paroles pour ce morceau.")),
            Some(Ok(_)) => None,
        };
        let small = track.cover_large.as_deref().and_then(|u| self.art.texture(u));
        let tex = track.cover_xl.as_deref().and_then(|u| self.art.texture(u)).or(small);
        let tex = tex.unwrap_or_else(|| self.art.fill(&track.album));

        // Sans paroles, tous les styles montrent la pochette au centre.
        let style = if empty.is_some() { LyricStyle::Classic } else { self.cfg.lyric_style };
        let wide = area.width() > 860.0;
        let mut words = area.shrink2(vec2(48.0, 0.0)).with_min_y(area.top() + 12.0);
        match style {
            LyricStyle::Classic if wide || empty.is_some() => {
                let right = self.cfg.cover_right && empty.is_none();
                let col = if empty.is_none() { area.width() * 0.40 } else { area.width() };
                let side = (col - 110.0).min(area.height() - 170.0).clamp(120.0, 460.0);
                let cx = match (empty.is_none(), right) {
                    (false, _) => area.center().x,
                    (true, false) => area.left() + 30.0 + col / 2.0,
                    (true, true) => area.right() - 30.0 - col / 2.0,
                };
                let cover = Rect::from_center_size(pos2(cx, area.center().y - 38.0), vec2(side, side));
                let shadow = egui::Shadow {
                    offset: [0, 18],
                    blur: 50,
                    spread: 0,
                    color: Color32::from_black_alpha(130),
                };
                ui.painter().add(shadow.as_shape(cover, CornerRadius::same(12)));
                image(ui, cover, tex, 12.0);
                let name = elided(ui, &track.name, heavy(24.0), p().text, side);
                let by = elided(ui, &track.artists, regular(16.0), p().muted, side);
                let y = cover.bottom() + 24.0;
                let center = empty.is_some();
                let x = |w: f32| if center { cover.center().x - w / 2.0 } else { cover.left() };
                let (nw, bw) = (name.size().x, by.size().x);
                ui.painter().galley(pos2(x(nw), y), name, p().text);
                ui.painter().galley(pos2(x(bw), y + 34.0), by, p().muted);
                if let Some(m) = empty {
                    let g = ui.painter().layout_no_wrap(m.into(), regular(15.0), p().faint);
                    ui.painter().galley(pos2(x(g.size().x), y + 62.0), g, p().faint);
                    if matches!(self.lyrics.data, Some(Err(_)))
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        self.lyrics.uri.clear();
                    }
                    return;
                }
                if right {
                    words.set_right(cover.left() - 60.0);
                } else {
                    words.set_left(cover.right() + 70.0);
                }
            }
            LyricStyle::Classic => {}
            LyricStyle::Wide => {
                let w = words.width().min(1180.0);
                words = Rect::from_center_size(words.center(), vec2(w, words.height()));
            }
            LyricStyle::Duo | LyricStyle::Focus => {
                let w = words.width().min(1500.0);
                words = Rect::from_center_size(words.center(), vec2(w, words.height()));
            }
            LyricStyle::Cinema => {
                self.backdrop(ui, area, tex);
                let w = words.width().min(1200.0);
                // Marge au-dessus, où la ligne finie s'efface sans être coupée.
                let h = (area.height() * 0.55).clamp(300.0, 480.0);
                words = Rect::from_min_size(pos2(area.center().x - w / 2.0, area.bottom() - h), vec2(w, h));
            }
        }
        if style != LyricStyle::Classic {
            // Rappel discret du morceau, en haut à gauche.
            let sq = Rect::from_min_size(area.min + vec2(20.0, 16.0), vec2(46.0, 46.0));
            image(ui, sq, tex, 7.0);
            let w = area.width() * 0.32;
            text_at(ui, sq.right() + 12.0, sq.center().y - 10.0, &track.name, bold(15.0), p().text, w);
            text_at(ui, sq.right() + 12.0, sq.center().y + 11.0, &track.artists, regular(13.0), p().muted, w);
            if style == LyricStyle::Wide {
                words.set_top(sq.bottom() + 8.0);
            }
        }

        let Some(Ok(lyrics)) = &self.lyrics.data else { return };
        if !lyrics.synced {
            within(ui, words.shrink2(vec2(0.0, 40.0)), Layout::top_down(Align::Min), |ui| {
                ScrollArea::vertical().id_salt(("texte", &track.uri)).auto_shrink(false).show(ui, |ui| {
                    for l in &lyrics.lines {
                        ui.add(egui::Label::new(RichText::new(&l.text).font(bold(22.0))).wrap());
                    }
                    ui.add_space(80.0);
                });
            });
            return;
        }
        // 120 ms d'avance : l'œil doit arriver sur le mot en même temps que la voix.
        let pos = self.pb.position() as f32 + 120.0;
        let (rich, estimate) = (self.cfg.rich_lyrics, self.cfg.estimate_words);
        self.karaoke.look =
            look(style, words, self.cfg.lyric_size, self.cfg.lyric_center, self.cfg.lyric_anim);
        if let Some(ms) = self.karaoke.show(ui, words, &track.uri, lyrics, pos, rich, estimate) {
            self.send(Cmd::Seek(ms));
            self.pb.pos_ms = ms;
            self.pb.at = std::time::Instant::now();
        }
        if self.pb.status == Status::Playing || self.karaoke.moving() {
            if rich {
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            }
        }
    }
}

impl App {
    /// Pochette plein cadre, qui dérive lentement et s'assombrit vers le bas.
    fn backdrop(&self, ui: &Ui, area: Rect, tex: egui::TextureId) {
        // Descend jusque sous la barre de lecture, translucide.
        let full = area.with_max_y(ui.ctx().content_rect().bottom());
        let drift = if self.cfg.rich_lyrics { self.ambient.clock } else { 0.0 };
        let zoom = 1.06 + 0.04 * (drift * 0.09).sin();
        // Part de l'image carrée qui remplit la fenêtre sans la déformer.
        let ratio = full.width() / full.height().max(1.0);
        let part = if ratio > 1.0 { vec2(1.0, 1.0 / ratio) } else { vec2(ratio, 1.0) } / zoom;
        let sway = vec2((drift * 0.07).cos(), (drift * 0.05).sin()) * 0.015;
        let uv = Rect::from_center_size((vec2(0.5, 0.5) + sway).to_pos2(), part);
        ui.painter().image(tex, full, uv, Color32::from_gray(150));
        let mut m = egui::Mesh::default();
        for (y, a) in [(full.top(), 90), (full.top() + full.height() * 0.45, 30), (full.bottom(), 235)] {
            m.colored_vertex(pos2(full.left(), y), Color32::from_black_alpha(a));
            m.colored_vertex(pos2(full.right(), y), Color32::from_black_alpha(a));
        }
        for i in [0, 2] {
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i + 1, i + 3, i + 2);
        }
        ui.painter().add(egui::Shape::mesh(m));
    }
}

fn message(ui: &Ui, area: Rect, text: &str) {
    let g = ui.painter().layout_no_wrap(text.into(), regular(16.0), p().muted);
    ui.painter().galley(area.center() - g.size() / 2.0, g, p().muted);
}
