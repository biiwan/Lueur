//! Styles d'affichage des paroles : mise en scène et sélecteur.

use super::{App, karaoke::Look, theme::*, widgets::*};
use crate::config::{LyricAnim, LyricStyle, TextSize};
use egui::{
    Color32, CursorIcon, Popup, PopupCloseBehavior, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

const THUMB: egui::Vec2 = vec2(96.0, 62.0);

pub fn style_name(s: LyricStyle) -> &'static str {
    match s {
        LyricStyle::Classic => t!("Classique"),
        LyricStyle::Wide => t!("Paroles seules"),
        LyricStyle::Duo => t!("Karaoké"),
        LyricStyle::Focus => t!("Géant"),
        LyricStyle::Cinema => t!("Cinéma"),
    }
}

/// Réglages de l'animation pour un style et une zone de texte.
pub fn look(style: LyricStyle, view: Rect, size: TextSize, center: bool, anim: LyricAnim) -> Look {
    let w = view.width();
    let zoom = match size {
        TextSize::Small => 0.8,
        TextSize::Medium => 1.0,
        TextSize::Large => 1.28,
    };
    let base = |div: f32, min: f32, max: f32| Some(((w / div).clamp(min, max) * zoom).round());
    let wide = Look { anim, center, ..Look::default() };
    match style {
        LyricStyle::Classic => Look { size: base(15.5, 24.0, 46.0), ..wide },
        LyricStyle::Wide => Look { size: base(17.0, 30.0, 64.0), ..wide },
        LyricStyle::Duo => Look {
            size: base(17.0, 30.0, 68.0),
            center: true,
            anchor: Some(0.36),
            window: Some((0, 1)),
            ..wide
        },
        LyricStyle::Focus => {
            Look { size: base(11.5, 40.0, 116.0), center: true, anchor: None, window: Some((0, 0)), ..wide }
        }
        LyricStyle::Cinema => {
            let size = base(24.0, 26.0, 48.0);
            // Deux lignes au ras du bas, quelle que soit leur taille.
            let two = size.unwrap_or(40.0) * 1.94 * 2.0 + 10.0;
            let anchor = Some(1.0 - two / view.height().max(1.0));
            Look { size, center: true, anchor, window: Some((0, 1)), ..wide }
        }
    }
}

impl App {
    /// Le bouton « Aa » et sa fenêtre.
    pub(super) fn look_button(&mut self, ui: &mut Ui, size: f32) {
        let r = icon_button(
            ui,
            icon::STYLE,
            size,
            Popup::is_id_open(ui.ctx(), popup_id()),
            t!("Style des paroles"),
        );
        Popup::from_toggle_button_response(&r)
            .id(popup_id())
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(5.0 * THUMB.x + 4.0 * 8.0);
                    self.look_menu(ui);
                });
            });
    }

    fn look_menu(&mut self, ui: &mut Ui) {
        let before = self.cfg.clone();
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for s in LyricStyle::ALL {
                if thumb(ui, s, self.cfg.lyric_style == s, self.cfg.cover_right).clicked() {
                    self.cfg.lyric_style = s;
                }
            }
        });
        ui.add_space(6.0);
        head(ui, t!("Animation"));
        choice(
            ui,
            &mut self.cfg.lyric_anim,
            &[
                (LyricAnim::Sweep, t!("Balayage")),
                (LyricAnim::Bounce, t!("Rebond")),
                (LyricAnim::Wave, t!("Vague")),
                (LyricAnim::Neon, t!("Néon")),
                (LyricAnim::Type, t!("Machine à écrire")),
                (LyricAnim::Plain, t!("Sobre")),
            ],
        );
        head(ui, t!("Taille du texte"));
        choice(
            ui,
            &mut self.cfg.lyric_size,
            &[
                (TextSize::Small, t!("Petite")),
                (TextSize::Medium, t!("Moyenne")),
                (TextSize::Large, t!("Grande")),
            ],
        );
        if matches!(self.cfg.lyric_style, LyricStyle::Classic | LyricStyle::Wide) {
            head(ui, t!("Alignement"));
            choice(ui, &mut self.cfg.lyric_center, &[(false, t!("À gauche")), (true, t!("Au centre"))]);
        }
        if self.cfg.lyric_style == LyricStyle::Classic {
            head(ui, t!("Pochette"));
            choice(ui, &mut self.cfg.cover_right, &[(false, t!("À gauche")), (true, t!("À droite"))]);
        }
        ui.add_space(4.0);
        if self.cfg != before {
            self.cfg_dirty = true;
        }
    }
}

fn popup_id() -> egui::Id {
    egui::Id::unique("style des paroles")
}

fn head(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text).font(bold(13.0)).color(p().muted));
}

/// Croquis d'un style : pochette et lignes de texte réduites à des barres.
fn thumb(ui: &mut Ui, s: LyricStyle, on: bool, cover_right: bool) -> Response {
    let c = p();
    let (r, resp) = ui.allocate_exact_size(THUMB + vec2(0.0, 22.0), Sense::CLICK);
    let card = Rect::from_min_size(r.min, THUMB);
    let paint = ui.painter();
    let (lit, dim) = (Color32::WHITE.gamma_multiply(0.92), Color32::WHITE.gamma_multiply(0.28));
    let art = c.accent.gamma_multiply(0.75);
    paint.rect_filled(card, 8, Color32::from_black_alpha(110));
    if resp.hovered() && !on {
        paint.rect_filled(card, 8, c.hover);
    }
    let bar = |x: f32, y: f32, w: f32, h: f32, col: Color32| {
        paint.rect_filled(Rect::from_min_size(card.min + vec2(x, y), vec2(w, h)), h / 2.0, col);
    };
    let mid = |y: f32, w: f32, h: f32, col: Color32| bar((THUMB.x - w) / 2.0, y, w, h, col);
    match s {
        LyricStyle::Classic => {
            let (cover, text) = if cover_right { (58.0, 10.0) } else { (10.0, 46.0) };
            paint.rect_filled(Rect::from_min_size(card.min + vec2(cover, 17.0), vec2(28.0, 28.0)), 4, art);
            for (i, w) in [32.0, 38.0, 26.0, 34.0].into_iter().enumerate() {
                bar(text, 13.0 + 10.0 * i as f32, w, 4.0, if i == 1 { lit } else { dim });
            }
        }
        LyricStyle::Wide => {
            for (i, w) in [52.0, 70.0, 44.0, 60.0].into_iter().enumerate() {
                bar(12.0, 11.0 + 11.0 * i as f32, w, 5.0, if i == 1 { lit } else { dim });
            }
        }
        LyricStyle::Duo => {
            mid(23.0, 66.0, 7.0, lit);
            mid(37.0, 48.0, 5.0, dim);
        }
        LyricStyle::Focus => {
            mid(19.0, 74.0, 10.0, lit);
            mid(34.0, 50.0, 10.0, lit);
        }
        LyricStyle::Cinema => {
            paint.rect_filled(card.shrink(5.0), 5, art.gamma_multiply(0.55));
            mid(41.0, 52.0, 4.0, lit);
            mid(48.0, 36.0, 3.0, dim);
        }
    }
    if on {
        paint.rect_stroke(card, 8, Stroke::new(2.0, c.accent), StrokeKind::Inside);
    }
    let color = if on || resp.hovered() { c.text } else { c.muted };
    let g = elided(ui, style_name(s), if on { bold(12.5) } else { regular(12.5) }, color, THUMB.x);
    ui.painter().galley(pos2(card.center().x - g.size().x / 2.0, card.bottom() + 5.0), g, color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, style_name(s)));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
