//! File d'attente et égaliseur.

use super::{
    App,
    library::{hint, thumb},
    theme::*,
    widgets::*,
};
use crate::lang::tr;
use crate::{
    audio::{BANDS, FREQS, response_db},
    config::EngineKind,
    model::{Cmd, TrackRef, fmt_time},
};
use egui::{
    Align, Align2, CursorIcon, Mesh, Rect, RichText, ScrollArea, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2,
};

const PAD: f32 = 28.0;

const PRESETS: &[(&str, [f32; BANDS])] = &[
    ("Neutre", [0.0; BANDS]),
    ("Basses", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Voix", [-3.0, -2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 2.0, 0.0, -1.0]),
    ("Aigus", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Soirée", [5.0, 4.0, 2.0, 0.0, -2.0, -1.0, 0.0, 2.0, 4.0, 4.0]),
    ("Nuit", [-6.0, -4.0, -2.0, 0.0, 1.0, 2.0, 1.0, 0.0, -2.0, -3.0]),
];

fn title(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::hover());
    text_at(ui, r.left() + PAD, r.top() + 50.0, text, heavy(36.0), p().text, r.width() - 2.0 * PAD);
}

impl App {
    pub(super) fn queue_view(&mut self, ui: &mut Ui) {
        title(ui, t!("File d'attente"));
        if self.pb.user_queue.is_empty() && self.pb.upcoming.is_empty() {
            hint(ui, t!("Rien à suivre. Ajoute un titre avec + depuis une liste."));
            return;
        }
        let mut cmd = None;
        ScrollArea::vertical().id_salt("file").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let art = &mut self.art;
            if !self.pb.user_queue.is_empty() {
                section(ui, t!("Ajoutés par toi"));
                for (i, t) in self.pb.user_queue.iter().enumerate() {
                    let (play, remove) = queue_row(ui, art, t, true);
                    if remove {
                        cmd = Some(Cmd::RemoveQueued(i));
                    } else if play {
                        cmd = Some(Cmd::PlayQueued(i));
                    }
                }
                ui.add_space(20.0);
            }
            if !self.pb.upcoming.is_empty() {
                section(ui, &t!("À suivre dans {}", self.pb.source));
                for (i, t) in self.pb.upcoming.iter().enumerate() {
                    if queue_row(ui, art, t, false).0 {
                        cmd = Some(Cmd::SkipTo(i));
                    }
                }
            }
            ui.add_space(60.0);
        });
        if let Some(c) = cmd {
            self.send(c);
        }
    }

    pub(super) fn eq_view(&mut self, ui: &mut Ui) {
        title(ui, t!("Égaliseur"));
        let inner = ui.available_rect_before_wrap().shrink2(vec2(PAD, 0.0));
        if self.cfg.engine == EngineKind::Soloist {
            hint(ui, t!("Soloist gère le son lui-même : l'égaliseur ne marche qu'avec le moteur intégré."));
            return;
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            let row = vec2(ui.available_width(), 32.0);
            ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(Align::Center), |ui| {
                if switch(ui, &mut self.cfg.eq_on).changed() {
                    self.cfg_dirty = true;
                }
                ui.label(if self.cfg.eq_on { t!("Activé") } else { t!("Désactivé") });
                ui.add_space(16.0);
                let mut pick = PRESETS.iter().position(|p| p.1 == self.cfg.eq);
                let options: Vec<_> = PRESETS.iter().enumerate().map(|(i, p)| (Some(i), tr(p.0))).collect();
                if choice(ui, &mut pick, &options)
                    && let Some(i) = pick
                {
                    self.cfg.eq = PRESETS[i].1;
                    self.cfg.eq_on = true;
                    self.cfg_dirty = true;
                }
            });
            ui.add_space(24.0);
            let h = (ui.available_height() - 60.0).clamp(160.0, 440.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            self.eq_graph(ui, rect);
        });
    }

    /// Les dix curseurs, posés sur la vraie courbe du filtre.
    fn eq_graph(&mut self, ui: &mut Ui, rect: Rect) {
        let plot = Rect::from_min_max(rect.min + vec2(40.0, 8.0), rect.max - vec2(8.0, 28.0));
        let c = p();
        let on = self.cfg.eq_on;
        // Du grave à l'aigu, la courbe passe d'un accent à l'autre.
        let ink = |f: f32| if on { c.accent.lerp_to_gamma(c.accent2, f) } else { c.faint };
        let y_of = |db: f32| egui::remap_clamp(db, -14.0..=14.0, plot.bottom()..=plot.top());
        let step = plot.width() / BANDS as f32;
        let x_of = |band: f32| plot.left() + step * (band + 0.5);
        for db in [-12.0, 0.0, 12.0] {
            ui.painter().hline(plot.x_range(), y_of(db), Stroke::new(1.0, c.line));
            let label = if db > 0.0 { format!("+{db}") } else { format!("{db}") };
            ui.painter().text(
                pos2(plot.left() - 12.0, y_of(db)),
                Align2::RIGHT_CENTER,
                label,
                regular(12.0),
                c.faint,
            );
        }
        let mut hot_band = None;
        for i in 0..BANDS {
            let x = x_of(i as f32);
            let hit = Rect::from_center_size(pos2(x, plot.center().y), vec2(step, plot.height()));
            let r = ui
                .interact(hit, ui.scope_id().with(("bande", i)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeVertical);
            if r.double_clicked() {
                self.cfg.eq[i] = 0.0;
                self.cfg_dirty = true;
            } else if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                let db = egui::remap_clamp(p.y, plot.top()..=plot.bottom(), 14.0..=-14.0).clamp(-12.0, 12.0);
                let db = (db * 2.0).round() / 2.0;
                if db != self.cfg.eq[i] {
                    self.cfg.eq[i] = db;
                    self.cfg.eq_on = true;
                    self.cfg_dirty = true;
                }
            }
            let hot = r.hovered() || r.dragged();
            if hot {
                hot_band = Some(i);
            }
            let g = self.cfg.eq[i];
            ui.painter().vline(x, plot.y_range(), Stroke::new(1.0, c.line));
            let f = FREQS[i];
            let label = if f >= 1000.0 { format!("{} kHz", f / 1000.0) } else { format!("{f} Hz") };
            let label = if hot { format!("{g:+.1} dB") } else { label };
            ui.painter().text(
                pos2(x, rect.bottom() - 6.0),
                Align2::CENTER_BOTTOM,
                label,
                regular(12.0),
                if hot { c.text } else { c.muted },
            );
        }
        let (a, zero) = (if on { 0.45 } else { 0.15 }, y_of(0.0));
        let mut fill = Mesh::default();
        let mut last = None;
        for n in 0..=140u32 {
            let f = n as f32 / 140.0;
            let band = f * BANDS as f32 - 0.5;
            let freq = (31.0 * 2f32.powf(band)).min(21_000.0);
            let at = pos2(x_of(band), y_of(response_db(&self.cfg.eq, freq)));
            fill.colored_vertex(at, ink(f).gamma_multiply(a));
            fill.colored_vertex(pos2(at.x, zero), ink(f).gamma_multiply(0.04));
            if let Some(before) = last {
                let i = 2 * n;
                fill.add_triangle(i - 2, i - 1, i);
                fill.add_triangle(i - 1, i + 1, i);
                ui.painter().line_segment([before, at], Stroke::new(3.0, ink(f)));
            }
            last = Some(at);
        }
        ui.painter().add(Shape::mesh(fill));
        for i in 0..BANDS {
            let at = pos2(x_of(i as f32), y_of(self.cfg.eq[i]));
            let big = hot_band == Some(i);
            ui.painter().circle_filled(at, if big { 10.0 } else { 8.0 }, c.text);
            ui.painter().circle_filled(at, if big { 6.5 } else { 5.0 }, ink(i as f32 / (BANDS - 1) as f32));
        }
    }
}

fn section(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(RichText::new(text).color(p().muted).font(bold(15.0)));
    });
    ui.add_space(8.0);
}

fn queue_row(ui: &mut Ui, art: &mut crate::art::Art, t: &TrackRef, removable: bool) -> (bool, bool) {
    let c = p();
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    let rect = full.shrink2(vec2(PAD - 10.0, 0.0));
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let r = ui.interact(rect, id, Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
    let hot = r.hovered() || ui.rect_contains_pointer(rect);
    if hot {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 10, c.hover);
    }
    let (l, rt, cy) = (rect.left() + 10.0, rect.right() - 10.0, rect.center().y);
    let sq = Rect::from_center_size(pos2(l + 21.0, cy), Vec2::splat(42.0));
    thumb(ui, art, sq, t, 6.0);
    let x = sq.right() + 16.0;
    let w = rt - x - 110.0;
    text_at(ui, x, cy - 10.0, &t.name, bold(15.0), c.text, w);
    text_at(ui, x, cy + 11.0, &t.artists, regular(14.0), c.muted, w);
    ui.painter().text(pos2(rt, cy), Align2::RIGHT_CENTER, fmt_time(t.duration_ms), regular(13.0), c.muted);
    let mut remove = false;
    if removable && hot {
        let b = Rect::from_center_size(pos2(rt - 62.0, cy), vec2(30.0, 30.0));
        let x = ui.interact(b, id.with("retirer"), Sense::CLICK);
        paint_icon(ui, b.center(), icon::CLOSE, 15.0, if x.hovered() { c.text } else { c.muted });
        remove = x.on_hover_text(t!("Retirer de la file")).clicked();
    }
    (r.clicked(), remove)
}
