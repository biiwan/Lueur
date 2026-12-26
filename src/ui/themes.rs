//! Galerie de thèmes : couleurs de la pochette, ou palettes Spicetify.

use super::{App, theme::*, widgets::*};
use crate::spicetify;
use egui::{
    Align, Color32, CursorIcon, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

const PAD: f32 = 28.0;
const CARD: egui::Vec2 = vec2(172.0, 104.0);

impl App {
    pub(super) fn themes_view(&mut self, ui: &mut Ui) {
        let c = p();
        let mut pick = None;
        let mut remove = None;
        ScrollArea::vertical().id_salt("thèmes").auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(PAD as i8, 22)).show(ui, |ui| {
                ui.label(RichText::new(t!("Thèmes")).font(heavy(36.0)));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.theme_link)
                            .hint_text(RichText::new(t!("Lien GitHub d'un thème Spicetify")).color(c.faint))
                            .margin(egui::Margin::symmetric(14, 10))
                            .desired_width((ui.available_width() - 170.0).clamp(160.0, 420.0)),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let label = if self.theme_busy { t!("Import…") } else { t!("Importer") };
                    if (button(ui, None, label, true).clicked() || enter)
                        && !self.theme_busy
                        && !self.theme_link.trim().is_empty()
                    {
                        self.import_theme_link(ui.ctx());
                    }
                });
                let help = t!("Ou glisse le dossier du thème, ou son color.ini, sur la fenêtre. \
                            Lueur en reprend les couleurs ; le CSS et les scripts sont propres à Spotify.");
                ui.add(egui::Label::new(RichText::new(help).color(c.muted).size(13.0)).wrap());
                ui.add_space(18.0);

                let auto = Palette::album(self.ambient.accents().0, self.ambient.accents().1, Color32::BLACK);
                ui.label(RichText::new("Lueur").font(bold(17.0)));
                let on = self.cfg.theme.is_empty();
                if self.card(ui, t!("Selon la pochette"), &auto, on).clicked() {
                    pick = Some(String::new());
                }
                // Les thèmes à palette unique se partagent une grille ; les autres ont leur section.
                let (many, one): (Vec<_>, Vec<_>) =
                    self.themes.iter().partition(|t| t.imported || t.schemes.len() > 1);
                let mut sections: Vec<(String, bool, Vec<(String, &spicetify::Scheme, String)>)> = many
                    .iter()
                    .map(|t| {
                        let id = |s: &spicetify::Scheme| format!("{}/{}", t.name, s.name);
                        let cards = t.schemes.iter().map(|s| (s.name.clone(), s, id(s))).collect();
                        (t.name.clone(), t.imported, cards)
                    })
                    .collect();
                let one = one.iter().map(|t| {
                    let s = &t.schemes[0];
                    (t.name.clone(), s, format!("{}/{}", t.name, s.name))
                });
                sections.push((t!("Et aussi").into(), false, one.collect()));
                for (title, imported, cards) in &sections {
                    if cards.is_empty() {
                        continue;
                    }
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).font(bold(17.0)));
                        if *imported
                            && icon_button(ui, icon::CLOSE, 13.0, false, t!("Supprimer ce thème")).clicked()
                        {
                            remove = Some(title.clone());
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(16.0, 14.0);
                        for (name, s, id) in cards {
                            let on = self.cfg.theme == *id;
                            if self.card(ui, name, &Palette::from_scheme(s), on).clicked() {
                                pick = Some(id.clone());
                            }
                        }
                    });
                }
                ui.add_space(30.0);
                let credit = t!("Palettes : spicetify/spicetify-themes, licence MIT.");
                ui.label(RichText::new(credit).color(c.faint).size(13.0));
                ui.add_space(20.0);
            });
        });
        if let Some(id) = pick {
            self.cfg.theme = id;
            self.cfg_dirty = true;
            self.apply_theme();
        }
        if let Some(name) = remove {
            spicetify::remove(&name);
            self.themes = spicetify::load_all();
            self.apply_theme();
        }
    }

    /// Miniature de l'appli dans cette palette.
    fn card(&self, ui: &mut Ui, name: &str, t: &Palette, on: bool) -> egui::Response {
        let c = p();
        let (all, r) = ui.allocate_exact_size(CARD + vec2(0.0, 28.0), Sense::CLICK);
        let box_ = Rect::from_min_size(all.min, CARD);
        if !ui.is_rect_visible(all) {
            return r;
        }
        let paint = ui.painter();
        if t.dynamic {
            self.ambient.paint(
                &paint.with_clip_rect(box_.intersect(ui.clip_rect())),
                box_,
                super::Wash::app(self.cfg.tint),
            );
            // Arrondit les coins du dégradé avec la couleur du panneau.
            paint.rect_stroke(
                box_.expand(3.0),
                12,
                Stroke::new(6.0, Color32::from_black_alpha(60)),
                StrokeKind::Middle,
            );
        } else {
            paint.rect_filled(box_, 10, t.panel);
        }
        let side = Rect::from_min_max(box_.min, pos2(box_.left() + 48.0, box_.bottom() - 24.0));
        let nw = egui::CornerRadius { nw: 10, ..Default::default() };
        paint.rect_filled(side, nw, t.side);
        let bar = Rect::from_min_max(pos2(box_.left(), box_.bottom() - 24.0), box_.max);
        paint.rect_filled(bar, egui::CornerRadius { sw: 10, se: 10, ..Default::default() }, t.player);
        let pill = |x: f32, y: f32, w: f32, col: Color32| {
            paint.rect_filled(Rect::from_min_size(box_.min + vec2(x, y), vec2(w, 5.0)), 3, col);
        };
        for (i, w) in [26.0, 20.0, 28.0, 17.0].into_iter().enumerate() {
            pill(10.0, 14.0 + 13.0 * i as f32, w, if i == 0 { t.side_text } else { t.side_muted });
        }
        pill(60.0, 14.0, 62.0, t.text);
        pill(60.0, 27.0, 40.0, t.muted);
        paint.rect_filled(Rect::from_min_size(box_.min + vec2(60.0, 42.0), vec2(34.0, 13.0)), 7, t.accent);
        pill(60.0, 66.0, 80.0, t.muted);
        let mid = bar.center().y;
        paint.circle_filled(pos2(box_.left() + 16.0, mid), 6.0, t.accent);
        let line = Rect::from_min_size(pos2(box_.left() + 32.0, mid - 1.5), vec2(CARD.x - 46.0, 3.0));
        paint.rect_filled(line, 2, t.line);
        gradient(paint, line.with_max_x(line.left() + line.width() * 0.45), t.accent, t.accent2);
        let ring = if on {
            Stroke::new(3.0, c.accent)
        } else if r.hovered() {
            Stroke::new(2.0, c.muted)
        } else {
            Stroke::new(1.0, c.line)
        };
        paint.rect_stroke(box_, 10, ring, StrokeKind::Outside);
        let mut x = all.left() + 2.0;
        let y = box_.bottom() + 16.0;
        if on {
            paint_icon(ui, pos2(x + 7.0, y), icon::CHECK, 14.0, c.accent_ink);
            x += 20.0;
        }
        text_at(ui, x, y, name, regular(14.0), if on { c.text } else { c.muted }, all.right() - x);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        r.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn import_theme_link(&mut self, ctx: &egui::Context) {
        self.theme_busy = true;
        let (link, tx, ctx) = (self.theme_link.clone(), self.theme_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(spicetify::import_link(&link).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
    }

    /// Range le résultat d'un import et passe tout de suite sur le nouveau thème.
    pub(super) fn theme_imported(&mut self, r: Result<String, String>) {
        self.theme_busy = false;
        match r {
            Ok(name) => {
                self.themes = spicetify::load_all();
                if let Some(t) = self.themes.iter().find(|t| t.name == name) {
                    self.cfg.theme = format!("{}/{}", t.name, t.schemes[0].name);
                    self.cfg_dirty = true;
                }
                self.theme_link.clear();
                self.view = super::View::Themes;
                self.apply_theme();
                self.notice = Some((t!("Thème « {} » importé.", name), std::time::Instant::now()));
            }
            Err(e) => self.notice = Some((t!("Import impossible : {}.", e), std::time::Instant::now())),
        }
    }

    pub(super) fn apply_theme(&mut self) {
        let found = self.cfg.theme.split_once('/').and_then(|(t, s)| {
            let theme = self.themes.iter().find(|x| x.name == t)?;
            theme.schemes.iter().find(|x| x.name == s)
        });
        self.fixed = found.map(Palette::from_scheme);
        if self.fixed.is_none() {
            self.cfg.theme.clear();
        }
    }

    pub(super) fn side_footer(&mut self, ui: &mut Ui, rect: Rect) {
        use super::View;
        let items =
            [(View::Themes, icon::THEMES, t!("Thèmes")), (View::Settings, icon::SETTINGS, t!("Réglages"))];
        if super::side_is_narrow(rect) {
            within(ui, rect, Layout::top_down(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (v, ch, tip) in items {
                    if super::side_icon(ui, ch, tip, self.view == v).clicked() {
                        self.toggle_view(v);
                    }
                }
            });
            return;
        }
        within(ui, rect, Layout::left_to_right(Align::Center), |ui| {
            for (v, ch, tip) in items {
                let on = self.view == v;
                let c = p();
                // Les Réglages prennent la place de leur nom, plus long dans certaines langues.
                let need =
                    |t: &str| ui.painter().layout_no_wrap(t.into(), regular(14.0), c.text).size().x + 39.0;
                let room = rect.width() - 8.0;
                let names = need(t!("Thèmes")) + need(t!("Réglages")) <= room + 1.0;
                let wide = if names { need(t!("Réglages")).max(room / 2.0) } else { room / 2.0 };
                let w = if v == View::Settings { wide } else { room - wide };
                let (r, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::CLICK);
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 10, if on { c.side_pressed() } else { c.side_hover() });
                }
                let color = if on || resp.hovered() { c.side_text } else { c.side_muted };
                let x = if names { r.left() + 19.0 } else { r.center().x };
                paint_icon(ui, pos2(x, r.center().y), ch, 18.0, color);
                if names {
                    text_at(ui, r.left() + 35.0, r.center().y, tip, regular(14.0), color, w - 34.0);
                }
                let resp = if names { resp } else { resp.on_hover_text(tip) };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.toggle_view(v);
                }
            }
        });
    }
}
