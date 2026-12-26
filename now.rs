//! Panneau de droite : la pochette du morceau en cours, comme dans Spotify.

use super::{
    App, View,
    library::{link, thumb},
    theme::*,
    widgets::*,
};
use egui::{CornerRadius, CursorIcon, Id, Rect, Sense, Ui, Vec2, pos2, vec2};

/// En dessous, la liste du milieu deviendrait trop étroite.
pub const ROOM: f32 = 1060.0;

impl App {
    pub(super) fn now_panel(&mut self, ui: &mut Ui, area: Rect) {
        let Some(t) = self.pb.track.clone() else { return };
        let c = p();
        let inner = area.shrink(16.0);
        let source = if self.pb.source.is_empty() { t.album.clone() } else { self.pb.source.clone() };
        text_at(ui, inner.left(), inner.top() + 10.0, &source, bold(14.0), c.text, inner.width() - 36.0);
        let close = Rect::from_center_size(pos2(inner.right() - 9.0, inner.top() + 10.0), Vec2::splat(30.0));
        within(ui, close, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if icon_button(ui, icon::CLOSE, 15.0, false, t!("Masquer")).clicked() {
                self.cfg.now_panel = false;
                self.cfg_dirty = true;
            }
        });

        // La pochette cède de la place quand la fenêtre est basse.
        let top = inner.top() + 36.0;
        let side = inner.width().min(inner.bottom() - top - 76.0).max(90.0);
        let cover = Rect::from_min_size(pos2(inner.left(), top), Vec2::splat(side));
        let r = ui.interact(cover, Id::unique("grande pochette"), Sense::CLICK).on_hover_text(t!("Paroles"));
        let shadow =
            egui::Shadow { offset: [0, 8], blur: 26, spread: 0, color: egui::Color32::from_black_alpha(110) };
        ui.painter().add(shadow.as_shape(cover, CornerRadius::same(10)));
        let small = t.cover_large.as_deref().and_then(|u| self.art.texture(u));
        let tex = t.cover_xl.as_deref().and_then(|u| self.art.texture(u)).or(small);
        let tex = tex.unwrap_or_else(|| self.art.fill(&t.album));
        image(ui, cover, tex, 10.0);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.toggle_view(View::Lyrics);
        }

        let y = cover.bottom() + 28.0;
        text_at(ui, inner.left(), y, &t.name, heavy(21.0), c.text, inner.width());
        let known = !t.artist_uri.is_empty();
        if link(ui, inner.left(), y + 26.0, &t.artists, inner.width(), "artiste du panneau", known) {
            self.open_list(t.artist_uri.clone(), t.main_artist.clone());
        }

        let next = self.pb.user_queue.first().or(self.pb.upcoming.first()).cloned();
        let card = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 92.0), inner.max);
        if let Some(n) = next
            && card.top() > y + 48.0
        {
            let r = ui.interact(card, Id::unique("suite du panneau"), Sense::CLICK);
            ui.painter().rect_filled(card, 12, if r.hovered() { c.pressed } else { c.hover });
            text_at(ui, card.left() + 12.0, card.top() + 18.0, t!("À suivre"), bold(13.0), c.muted, 200.0);
            let sq = Rect::from_min_size(card.min + vec2(12.0, 36.0), Vec2::splat(44.0));
            thumb(ui, &mut self.art, sq, &n, 6.0);
            let (x, w) = (sq.right() + 12.0, card.right() - sq.right() - 24.0);
            text_at(ui, x, sq.center().y - 9.0, &n.name, bold(14.0), c.text, w);
            text_at(ui, x, sq.center().y + 10.0, &n.artists, regular(13.0), c.muted, w);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.toggle_view(View::Queue);
            }
        }
    }
}
