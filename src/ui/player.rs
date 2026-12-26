use super::{App, View, library::link, theme::*, widgets::*};
use crate::{
    config::EngineKind,
    model::{Cmd, Repeat, Status, fmt_time},
};
use egui::{Align, Align2, CursorIcon, Id, Layout, Rect, Sense, Ui, Vec2, pos2, vec2};

impl App {
    pub(super) fn player_bar(&mut self, ui: &mut Ui, area: Rect) {
        let c = p();
        let track = self.pb.track.clone();
        let dur = track.as_ref().map_or(0, |t| t.duration_ms);
        let pos = self.pb.position();
        let mid = area.center().y;
        let center_w = (area.width() * 0.4).clamp(280.0, 620.0);
        let side_w = (area.width() - center_w) / 2.0;

        // Morceau en cours ; la pochette ouvre les paroles.
        if let Some(t) = &track {
            let img = Rect::from_center_size(pos2(area.left() + 14.0 + 30.0, mid), Vec2::splat(60.0));
            let tex = t.cover_large.as_deref().and_then(|u| self.art.texture(u));
            let tex = tex.unwrap_or_else(|| self.art.fill(&t.album));
            image(ui, img, tex, 8.0);
            let r = ui.interact(img, Id::unique("pochette"), Sense::CLICK).on_hover_text(t!("Paroles"));
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.toggle_view(View::Lyrics);
            }
            let x = img.right() + 14.0;
            let w = area.left() + side_w - x - 12.0;
            let title = elided(ui, &t.name, bold(15.0), c.text, w);
            let rect = Rect::from_min_size(pos2(x, mid - 20.0), title.size());
            let r = ui.interact(rect, Id::unique("titre en cours"), Sense::CLICK);
            ui.painter().galley(rect.min, title, c.text);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && !t.album_uri.is_empty() {
                self.open_list(t.album_uri.clone(), t.album.clone());
            }
            if link(ui, x, mid + 11.0, &t.artists, w, "artiste en cours", !t.artist_uri.is_empty()) {
                self.open_list(t.artist_uri.clone(), t.main_artist.clone());
            }
        } else {
            text_at(ui, area.left() + 24.0, mid, t!("Rien en lecture"), regular(14.0), c.faint, side_w);
        }

        // Commandes, puis progression juste en dessous.
        let buttons = Rect::from_center_size(pos2(area.center().x, mid - 13.0), vec2(236.0, 44.0));
        within(ui, buttons, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(3.0);
            if icon_button(ui, icon::SHUFFLE, 18.0, self.pb.shuffle, t!("Lecture aléatoire")).clicked() {
                self.send(Cmd::Shuffle(!self.pb.shuffle));
            }
            if icon_button(ui, icon::PREV, 20.0, false, t!("Précédent")).clicked() {
                self.send(Cmd::Prev);
            }
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::CLICK);
            let on = track.is_some();
            let playing = matches!(self.pb.status, Status::Playing | Status::Loading);
            if on {
                play_circle(ui, r.center(), 20.0, playing, resp.hovered());
            } else {
                ui.painter().circle_filled(r.center(), 20.0, c.hover);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLAY, icons_fill(19.0), c.faint);
            }
            let tip = if playing { t!("Pause") } else { t!("Lire") };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.send(Cmd::Toggle);
            }
            if icon_button(ui, icon::NEXT, 20.0, false, t!("Suivant")).clicked() {
                self.send(Cmd::Next);
            }
            let (ch, tip, to) = match self.pb.repeat {
                Repeat::Off => (icon::REPEAT, t!("Répéter la liste"), Repeat::All),
                Repeat::All => (icon::REPEAT, t!("Répéter ce titre"), Repeat::One),
                Repeat::One => (icon::REPEAT_ONE, t!("Ne plus répéter"), Repeat::Off),
            };
            if icon_button(ui, ch, 18.0, self.pb.repeat != Repeat::Off, tip).clicked() {
                self.send(Cmd::Repeat(to));
            }
        });

        let y = mid + 27.0;
        let line = Rect::from_center_size(pos2(area.center().x, y), vec2(center_w - 104.0, 4.0));
        let mut shown = pos;
        if dur > 0 {
            let v = self.seeking.unwrap_or(pos as f32 / dur as f32);
            let (at, released) = slider(ui, Id::unique("progression"), line.expand2(vec2(4.0, 8.0)), line, v);
            if let Some(a) = at {
                self.seeking = Some(a);
                shown = (a * dur as f32) as u32;
            }
            if released && let Some(a) = self.seeking {
                let ms = (a * dur as f32) as u32;
                self.send(Cmd::Seek(ms));
                // Évite un retour en arrière d'une image, le temps que le moteur réponde.
                self.pb.pos_ms = ms;
                self.pb.at = std::time::Instant::now();
            }
            if at.is_none() || released {
                self.seeking = None;
            }
            let time = |x: f32, a: Align2, ms: u32| {
                ui.painter().text(pos2(x, y), a, fmt_time(ms), regular(12.0), c.muted);
            };
            time(line.left() - 10.0, Align2::RIGHT_CENTER, shown);
            time(line.right() + 10.0, Align2::LEFT_CENTER, dur);
        } else {
            ui.painter().rect_filled(line, 2, c.line);
        }

        // Panneaux et volume.
        let right = Rect::from_min_max(pos2(area.right() - side_w, area.top()), area.max - vec2(20.0, 0.0));
        within(ui, right, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let vw = 88.0;
            let (r, _) = ui.allocate_exact_size(vec2(vw, 32.0), Sense::hover());
            let line = Rect::from_center_size(r.center(), vec2(vw, 4.0));
            let (at, _) = slider(ui, Id::unique("volume"), r, line, self.cfg.volume);
            let scroll =
                if ui.rect_contains_pointer(r) { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
            let v = at.unwrap_or((self.cfg.volume + scroll / 600.0).clamp(0.0, 1.0));
            if v != self.cfg.volume {
                self.cfg.volume = v;
                self.cfg_dirty = true;
            }
            let ch = match self.cfg.volume {
                0.0 => icon::MUTE,
                v if v < 0.5 => icon::VOLUME_LOW,
                _ => icon::VOLUME,
            };
            let tip = if self.cfg.volume == 0.0 { t!("Rétablir le son") } else { t!("Couper le son") };
            if icon_button(ui, ch, 18.0, false, tip).clicked() {
                if self.cfg.volume > 0.0 {
                    self.unmuted = self.cfg.volume;
                    self.cfg.volume = 0.0;
                } else {
                    self.cfg.volume = self.unmuted;
                }
                self.cfg_dirty = true;
            }
            ui.add_space(4.0);
            if self.now_fits && self.pb.track.is_some() {
                let r = icon_button(ui, icon::PANEL, 19.0, self.cfg.now_panel, t!("Morceau en cours"));
                if r.clicked() {
                    self.cfg.now_panel = !self.cfg.now_panel;
                    self.cfg_dirty = true;
                }
            }
            for (view, ch, tip) in [
                (View::Eq, icon::EQ, t!("Égaliseur")),
                (View::Queue, icon::QUEUE, t!("File d'attente")),
                (View::Lyrics, icon::LYRICS, t!("Paroles")),
            ] {
                let eq_live = view == View::Eq && self.cfg.eq_on && self.cfg.engine == EngineKind::Builtin;
                let open = self.view == view;
                let r = icon_button(ui, ch, 19.0, open || eq_live, tip);
                if open {
                    // Le point dit « panneau ouvert » ; la couleur seule, « actif ».
                    ui.painter().circle_filled(r.rect.center_bottom(), 2.0, c.accent);
                }
                if r.clicked() {
                    self.toggle_view(view);
                }
            }
        });
    }
}
