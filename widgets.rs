//! Petits composants dessinés à la main, communs à toutes les vues.

use super::theme::*;
use crate::pulse::Beat;
use egui::{
    Align2, Color32, CursorIcon, FontId, Galley, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape,
    TextureId, Ui, Vec2, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use std::sync::Arc;

pub const RADIUS: f32 = 14.0;

/// Texte sur une ligne, coupé par « … » s'il dépasse.
pub fn elided(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// Dessine une ligne centrée en hauteur sur `y` et renvoie sa zone.
pub fn text_at(ui: &Ui, x: f32, y: f32, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let g = elided(ui, text, font, color, width);
    let pos = pos2(x, (y - g.size().y / 2.0).round());
    let rect = Rect::from_min_size(pos, g.size());
    ui.painter().galley(pos, g, color);
    rect
}

pub fn paint_icon(ui: &Ui, center: Pos2, ch: char, size: f32, color: Color32) {
    ui.painter().text(center, Align2::CENTER_CENTER, ch, icons(size), color);
}

pub fn image(ui: &Ui, rect: Rect, tex: TextureId, radius: f32) {
    egui::Image::new((tex, rect.size())).corner_radius(radius as u8).paint_at(ui, rect);
}

/// Rectangle fondu de gauche à droite.
pub fn gradient(painter: &Painter, rect: Rect, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), a);
    m.colored_vertex(rect.right_top(), b);
    m.colored_vertex(rect.left_bottom(), a);
    m.colored_vertex(rect.right_bottom(), b);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(m));
}

/// Bouton icône ; allumé, il prend la couleur vive.
pub fn icon_button(ui: &mut Ui, ch: char, size: f32, on: bool, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size + 14.0), Sense::CLICK);
    let c = p();
    let color = if on {
        c.accent_ink
    } else if r.hovered() {
        c.text
    } else {
        c.muted
    };
    if r.hovered() {
        ui.painter().circle_filled(rect.center(), rect.width() / 2.0, c.hover);
    }
    paint_icon(ui, rect.center(), ch, size, color);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    r.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

/// Rond plein avec le symbole lecture ou pause.
pub fn play_circle(ui: &Ui, center: Pos2, radius: f32, playing: bool, hot: bool) {
    let c = p();
    let r = if hot { radius * 1.06 } else { radius };
    ui.painter().circle_filled(center, r, c.accent);
    let ch = if playing { icon::PAUSE } else { icon::PLAY };
    let nudge = if playing { 0.0 } else { radius * 0.05 };
    ui.painter().text(
        center + vec2(nudge, 0.0),
        Align2::CENTER_CENTER,
        ch,
        icons_fill(radius * 0.95),
        c.on_accent,
    );
}

/// Bouton texte. `primary` : couleur vive, une seule fois par écran.
pub fn button(ui: &mut Ui, icon: Option<char>, label: &str, primary: bool) -> Response {
    let c = p();
    let (fg, font) = if primary { (c.on_accent, bold(14.0)) } else { (c.text, regular(14.0)) };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let left = if icon.is_some() { 24.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + left + 34.0, 38.0), Sense::CLICK);
    let fill = match (primary, r.hovered()) {
        (true, false) => c.accent,
        (true, true) => c.accent.lerp_to_gamma(Color32::WHITE, 0.2),
        (false, false) => c.hover,
        (false, true) => c.pressed,
    };
    ui.painter().rect_filled(rect, 19, fill);
    if let Some(ch) = icon {
        let font = if primary { icons_fill(16.0) } else { icons(16.0) };
        ui.painter().text(rect.left_center() + vec2(25.0, 0.0), Align2::CENTER_CENTER, ch, font, fg);
    }
    let pos = pos2(rect.left() + 17.0 + left, rect.center().y - g.size().y / 2.0);
    ui.painter().galley(pos, g, fg);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let c = p();
    let (rect, mut r) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::CLICK);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(r.id, *on, 0.12);
    ui.painter().rect_filled(rect, 11, c.pressed.lerp_to_gamma(c.accent, t));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.5, c.muted.lerp_to_gamma(c.on_accent, t));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, ""));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Choix exclusif sur une ligne.
pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let c = p();
    let mut changed = false;
    // Largeur calculée d'avance, pour rester de gauche à droite même calé à droite.
    let width: f32 = options
        .iter()
        .map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), regular(14.0), c.text).size().x + 28.0)
        .sum();
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(width - 4.0, 32.0), layout, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, label) in options {
            let on = value == v;
            let g = ui.painter().layout_no_wrap(label.to_string(), regular(14.0), c.text);
            let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 32.0), Sense::CLICK);
            if on || r.hovered() {
                ui.painter().rect_filled(rect, 16, if on { c.accent } else { c.hover });
            }
            let color = if on { c.on_accent } else { c.muted };
            ui.painter().galley_with_override_text_color(rect.center() - g.size() / 2.0, g, color);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// Barre horizontale fine. Renvoie la valeur pendant le glissement, et vrai au relâchement.
pub fn slider(ui: &mut Ui, id: Id, hit: Rect, line: Rect, value: f32) -> (Option<f32>, bool) {
    let c = p();
    let r = ui.interact(hit, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let at = r.interact_pointer_pos().map(|p| ((p.x - line.left()) / line.width().max(1.0)).clamp(0.0, 1.0));
    let active = r.hovered() || r.dragged();
    let h = if active { 6.0 } else { 4.0 };
    let bar = Rect::from_center_size(line.center(), vec2(line.width(), h));
    let v = at.unwrap_or(value).clamp(0.0, 1.0);
    let x = bar.left() + bar.width() * v;
    ui.painter().rect_filled(bar, h / 2.0, c.line);
    if v > 0.0 {
        let done =
            Rect::from_min_max(bar.min + vec2(h / 2.0, 0.0), pos2(x.max(bar.left() + h / 2.0), bar.bottom()));
        ui.painter().circle_filled(done.left_center(), h / 2.0, c.accent);
        gradient(ui.painter(), done, c.accent, c.accent.lerp_to_gamma(c.accent2, v));
        ui.painter().circle_filled(done.right_center(), h / 2.0, c.accent.lerp_to_gamma(c.accent2, v));
    }
    if active {
        ui.painter().circle_filled(pos2(x, bar.center().y), 7.0, c.text);
    }
    (at, r.drag_stopped() || r.clicked())
}

/// Signe de Lueur : un point de lumière et son halo, un peu comme un disque.
///
/// Avec la musique, le cœur frappe sur les basses et les anneaux suivent.
pub fn mark(painter: &Painter, left: Pos2, height: f32, a: Color32, b: Color32, beat: Beat) -> f32 {
    let c = left + vec2(height / 2.0, 0.0);
    let Beat { kick, level } = beat;
    painter.circle_filled(c, height * (0.5 + 0.09 * kick), b.gamma_multiply(0.22 + 0.2 * kick));
    let ring = a.lerp_to_gamma(b, 0.5).gamma_multiply(0.5 + 0.12 * level);
    painter.circle_filled(c, height * (0.355 + 0.055 * kick + 0.02 * level), ring);
    painter.circle_filled(c, height * (0.205 + 0.085 * kick), a.lerp_to_gamma(Color32::WHITE, 0.25 * kick));
    height
}

/// Zone de travail dans un rectangle donné.
pub fn within<R>(ui: &mut Ui, rect: Rect, layout: egui::Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add).inner
}
