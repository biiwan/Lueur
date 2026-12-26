//! La fenêtre d'installation. À gauche le signe de Lueur, qui sert aussi de
//! jauge ; à droite les étapes, éclairées mot à mot comme des paroles.

use super::{
    ambient::{Ambient, Wash},
    frame,
    karaoke::Karaoke,
    theme::{self, *},
    widgets::*,
};
use crate::{
    install::{self, Mode},
    lang::{self, Lang, tr},
    lyrics::{Line, Lyrics},
};
use egui::{
    Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, ViewportCommand,
    epaint::PathShape, pos2, vec2,
};
use std::{
    f32::consts::TAU,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

pub const SIZE: [f32; 2] = [880.0, 540.0];
/// La copie est presque instantanée ; on laisse aux trois lignes le temps d'être lues.
const SHOW: f32 = 2.7;

enum Step {
    Ask,
    Work(Receiver<Result<(), String>>, Option<Result<(), String>>),
    Done,
    Failed(String),
}

pub struct Installer {
    mode: Mode,
    old: Option<String>,
    step: Step,
    since: Instant,
    song: Lyrics,
    name: String,
    lang: Lang,
    karaoke: Karaoke,
    ambient: Ambient,
    running: bool,
    checked: Instant,
    desktop: bool,
    erase: bool,
    /// Jauge affichée, qui suit la vraie en douceur.
    gauge: f32,
}

/// Des lignes chantées l'une après l'autre.
fn song(lines: &[(&'static str, u32)]) -> Lyrics {
    let mut at = 350;
    let lines = lines.iter().map(|&(text, ms)| {
        let mut l = Line { start: at, end: at + ms, text: tr(text).into(), words: vec![] };
        l.words = l.estimated_words();
        at += ms + 120;
        l
    });
    Lyrics { lines: lines.collect(), synced: true, instrumental: false }
}

impl Installer {
    pub fn new(cc: &eframe::CreationContext, mode: Mode, lang: Lang) -> Self {
        frame::prepare(cc);
        theme::install(&cc.egui_ctx);
        let old = install::installed();
        let mut s = Self {
            mode,
            running: install::running(),
            // Une mise à jour ne remet pas un raccourci que l'utilisateur a retiré.
            desktop: old.is_none(),
            old,
            step: Step::Ask,
            since: Instant::now(),
            song: Lyrics::default(),
            name: String::new(),
            lang,
            karaoke: Karaoke::default(),
            ambient: Ambient::default(),
            checked: Instant::now(),
            erase: false,
            gauge: 0.0,
        };
        s.karaoke.covered = true;
        s.karaoke.look.size = Some(40.0);
        s.karaoke.look.pinned = true;
        s.welcome();
        s
    }

    fn welcome(&mut self) {
        match self.mode {
            Mode::Uninstall => self.sing("retrait", &[("Désinstaller Lueur", 1100)]),
            Mode::Install => self.sing(
                "accueil",
                &[("Spotify, repensé,", 1200), ("redesigné,", 750), ("et plus optimisé", 1100)],
            ),
        }
    }

    fn sing(&mut self, name: &str, lines: &[(&'static str, u32)]) {
        // La langue fait partie du nom : en changer redessine les lignes.
        self.name = format!("{name} {:?}", self.lang);
        (self.song, self.since) = (song(lines), Instant::now());
    }

    fn start(&mut self) {
        let (tx, rx) = channel();
        let (mode, desktop, erase, lang) = (self.mode, self.desktop, self.erase, self.lang);
        std::thread::spawn(move || {
            let r = match mode {
                Mode::Install => install::install(desktop, lang),
                Mode::Uninstall => install::uninstall(erase),
            };
            let _ = tx.send(r.map_err(|e| format!("{e:#}")));
        });
        self.step = Step::Work(rx, None);
        self.gauge = 0.0;
        match self.mode {
            Mode::Install => self.sing(
                "travail",
                &[("Je copie Lueur", 800), ("Je pose les raccourcis", 850), ("Encore un instant", 700)],
            ),
            Mode::Uninstall => self.sing("travail", &[("Je range tout", 1100), ("Encore un instant", 900)]),
        }
    }

    fn advance(&mut self) {
        let Step::Work(rx, got) = &mut self.step else { return };
        if got.is_none() {
            *got = rx.try_recv().ok();
        }
        if self.since.elapsed().as_secs_f32() < SHOW {
            return;
        }
        match got.take() {
            Some(Ok(())) => {
                self.step = Step::Done;
                match self.mode {
                    Mode::Install => self.sing("fini", &[("C'est prêt", 900)]),
                    Mode::Uninstall => self.sing("fini", &[("Lueur est désinstallé", 1200)]),
                }
            }
            Some(Err(why)) => {
                self.step = Step::Failed(why);
                self.sing("rate", &[("Ça n'a pas marché", 1000)]);
            }
            None => {}
        }
    }

    /// Le signe : halo qui respire, jauge pendant le travail, coche à la fin.
    fn sign(&mut self, ui: &Ui, c: Pos2, dt: f32) {
        let pal = p();
        let t = ui.input(|i| i.time) as f32;
        let breath = 0.5 + 0.5 * (t * 1.35).sin();
        glow(ui, c, 178.0 + 10.0 * breath, pal.accent.gamma_multiply(0.15 + 0.05 * breath));
        let r = 62.0;
        let painter = ui.painter();
        painter.circle_filled(c, r * (1.0 + 0.035 * breath), pal.accent2.gamma_multiply(0.16));
        painter.circle_filled(
            c,
            r * (0.71 + 0.02 * breath),
            pal.accent.lerp_to_gamma(pal.accent2, 0.5).gamma_multiply(0.42),
        );
        let done = matches!(self.step, Step::Done);
        let k = ui.ctx().animate_bool_with_time(Id::unique("coche"), done, 0.35);
        painter.circle_filled(c, r * (0.41 + 0.09 * k), pal.accent);
        if k > 0.0 {
            paint_icon(ui, c, icon::CHECK, 34.0 * k, pal.on_accent);
        }

        let goal = match &self.step {
            Step::Work(..) => (self.since.elapsed().as_secs_f32() / SHOW).min(1.0),
            Step::Done => 1.0,
            _ => 0.0,
        };
        self.gauge += (goal - self.gauge) * (1.0 - (-dt * 9.0).exp());
        let show =
            ui.ctx().animate_bool_with_time(Id::unique("jauge"), matches!(self.step, Step::Work(..)), 0.4);
        if show > 0.01 {
            let ring = r + 15.0;
            painter.circle_stroke(c, ring, Stroke::new(3.0, Color32::WHITE.gamma_multiply(0.10 * show)));
            let n = 96;
            let at = |i: usize| {
                let a = -TAU / 4.0 + TAU * self.gauge * i as f32 / n as f32;
                c + vec2(a.cos(), a.sin()) * ring
            };
            let line = Stroke::new(3.0, pal.accent.gamma_multiply(show));
            painter.add(PathShape::line((0..=n).map(at).collect(), line));
            painter.circle_filled(
                at(n),
                4.5,
                pal.accent.lerp_to_gamma(Color32::WHITE, 0.35).gamma_multiply(show),
            );
        }
    }

    /// Choix de la langue, pour l'installateur comme pour Lueur ensuite.
    fn languages(&mut self, ui: &mut Ui, at: Pos2) {
        if self.mode != Mode::Install {
            return;
        }
        let mut pick = self.lang;
        // Aligne le premier nom sur les paroles, pas le bord de sa pastille.
        let row = Rect::from_min_size(at - vec2(12.0, 16.0), vec2(500.0, 32.0));
        within(ui, row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            choice(ui, &mut pick, &Lang::ALL);
        });
        if pick != self.lang {
            self.lang = pick;
            lang::set(pick);
            self.welcome();
        }
    }

    fn left(&mut self, ui: &mut Ui, col: Rect) {
        let c = p();
        let x = col.center().x;
        let center = |ui: &Ui, y: f32, text: &str, font, color| {
            let g = elided(ui, text, font, color, col.width() - 20.0);
            ui.painter().galley(pos2(x - g.size().x / 2.0, y - g.size().y / 2.0), g, color);
        };
        center(ui, col.top() + 292.0, "Lueur", heavy(38.0), c.text);
        let new = env!("CARGO_PKG_VERSION");
        let version = match (&self.old, self.mode) {
            (Some(o), Mode::Install) if o != new => format!("{o}  →  {new}"),
            _ => format!("Version {new}"),
        };
        center(ui, col.top() + 326.0, &version, regular(14.0), c.muted);

        let y = col.top() + 392.0;
        let install = self.mode == Mode::Install;
        match &self.step {
            Step::Ask | Step::Failed(_) => {
                let label = match (&self.step, &self.old) {
                    (Step::Failed(_), _) => t!("Réessayer"),
                    _ if !install => t!("Désinstaller"),
                    (_, Some(_)) => t!("Mettre à jour"),
                    _ => t!("Installer"),
                };
                let go = big_button(ui, pos2(x, y), label);
                if go || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.start();
                    return;
                }
                if install {
                    option(ui, pos2(x, y + 52.0), t!("Raccourci sur le Bureau"), &mut self.desktop);
                } else {
                    option(
                        ui,
                        pos2(x, y + 52.0),
                        t!("Effacer aussi mes réglages et ma clé"),
                        &mut self.erase,
                    );
                }
                if self.running {
                    center(ui, y + 88.0, t!("Lueur est ouvert, il sera fermé."), regular(13.0), c.muted);
                }
            }
            Step::Work(..) => {}
            Step::Done => {
                let label = if install { t!("Ouvrir Lueur") } else { t!("Fermer") };
                if big_button(ui, pos2(x, y), label) || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if install {
                        install::launch();
                    }
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
}

impl eframe::App for Installer {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let area = ui.max_rect();
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        if self.checked.elapsed() > Duration::from_secs(1) {
            self.checked = Instant::now();
            self.running = install::running();
        }
        self.advance();
        self.ambient.clock += dt;
        self.ambient.paint(ui.painter(), area, Wash { level: 0.115, color: 0.3, unity: 0.92 });

        let col = Rect::from_min_size(area.min, vec2(360.0, area.height()));
        self.sign(ui, pos2(col.center().x, col.top() + 176.0), dt);
        let words =
            Rect::from_min_max(pos2(col.right() + 8.0, area.top() + 50.0), area.max - vec2(36.0, 110.0));
        let pos = self.since.elapsed().as_secs_f32() * 1000.0;
        let words =
            if matches!(self.step, Step::Failed(_)) { words.with_max_y(words.top() + 180.0) } else { words };
        self.karaoke.show(ui, words, &self.name, &self.song, pos, true, false);
        if let Step::Failed(why) = &self.step {
            let text = t!("Raison : {}. Ferme Lueur s'il est ouvert, puis réessaie.", why);
            let g = ui.painter().layout(text, regular(16.0), p().muted, words.width() - 24.0);
            ui.painter().galley(pos2(words.left() + 12.0, words.top() + 200.0), g, p().muted);
        }

        // Sans barre de titre, on déplace la fenêtre par n'importe quel vide.
        if ui.interact(area, Id::unique("deplacer"), Sense::drag()).drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        self.left(ui, col);
        if matches!(self.step, Step::Ask) {
            self.languages(ui, pos2(words.left() + 12.0, area.bottom() - 84.0));
        }
        if self.mode == Mode::Install {
            let at = pos2(area.right() - 24.0, area.bottom() - 20.0);
            let note = t!("Projet indépendant, sans lien avec Spotify");
            ui.painter().text(at, Align2::RIGHT_CENTER, note, regular(12.0), p().faint);
        }
        let busy = matches!(self.step, Step::Work(..));
        if !busy {
            let corner = Rect::from_min_size(area.right_top() + vec2(-50.0, 14.0), Vec2::splat(36.0));
            within(ui, corner, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if icon_button(ui, icon::CLOSE, 18.0, false, t!("Fermer")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
        }
        frame::finish(ui, area);
        ui.ctx().request_repaint();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        frame::CLEAR
    }
}

/// Halo rond qui s'éteint vers le bord.
fn glow(ui: &Ui, c: Pos2, radius: f32, color: Color32) {
    let (rings, n) = (14u32, 72u32);
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    for k in 1..=rings {
        let f = k as f32 / rings as f32;
        let fade = (1.0 - f * f).powi(2);
        for i in 0..n {
            let a = TAU * i as f32 / n as f32;
            m.colored_vertex(c + vec2(a.cos(), a.sin()) * radius * f, color.gamma_multiply(fade));
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        m.add_triangle(0, 1 + i, 1 + j);
        for k in 0..rings - 1 {
            let (a, b) = (1 + k * n, 1 + (k + 1) * n);
            m.add_triangle(a + i, b + i, a + j);
            m.add_triangle(a + j, b + i, b + j);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

fn big_button(ui: &mut Ui, center: Pos2, label: &str) -> bool {
    let c = p();
    let rect = Rect::from_center_size(center, vec2(212.0, 50.0));
    let r = ui.interact(rect, Id::unique("action"), Sense::CLICK);
    let hot = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.12);
    ui.painter().rect_filled(rect.expand(1.5 * hot), 26, c.accent.lerp_to_gamma(Color32::WHITE, 0.16 * hot));
    ui.painter().text(center, Align2::CENTER_CENTER, label, bold(16.0), c.on_accent);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Libellé suivi de son interrupteur, centrés ensemble ; le libellé se clique aussi.
fn option(ui: &mut Ui, center: Pos2, label: &str, on: &mut bool) {
    let g = ui.painter().layout_no_wrap(label.into(), regular(14.0), p().muted);
    let w = g.size().x + 12.0 + 38.0;
    let left = center.x - w / 2.0;
    let text = Rect::from_min_size(pos2(left, center.y - g.size().y / 2.0), g.size());
    ui.painter().galley(text.min, g, p().muted);
    if ui.interact(text, Id::unique(label), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand).clicked()
    {
        *on = !*on;
    }
    let at = Rect::from_min_size(pos2(text.right() + 12.0, center.y - 11.0), vec2(38.0, 22.0));
    within(ui, at, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        switch(ui, on);
    });
}
