//! Mise en route de Soloist, le lecteur officiel de Spotify, en trois étapes.

use super::{App, View, theme::*, widgets::*};
use crate::{
    config::EngineKind,
    link,
    model::{Cmd, Link, SoloistState},
    soloist,
};
use egui::{Align, Align2, Layout, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};

/// Étape à faire : 0 installer, 1 clé, 2 associer, 3 terminé.
fn stage(s: &SoloistState) -> usize {
    match s {
        SoloistState::Off
        | SoloistState::Missing
        | SoloistState::Installing(_)
        | SoloistState::InstallFailed(_) => 0,
        SoloistState::NeedsKey | SoloistState::KeyRejected => 1,
        SoloistState::Starting | SoloistState::NeedsPairing | SoloistState::Failed(_) => 2,
        SoloistState::Ready => 3,
    }
}

fn say(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(p().muted).size(15.0)).wrap());
}

impl App {
    /// Passe sur Soloist ; le moteur répond par ce qu'il manque encore.
    pub(super) fn begin_soloist(&mut self) {
        self.install_if_missing = true;
        if self.cfg.engine == EngineKind::Soloist {
            self.send(Cmd::SoloistRestart);
        } else {
            // Changer de moteur suffit à lancer Soloist.
            self.cfg.engine = EngineKind::Soloist;
            self.send(Cmd::Config(Box::new(self.cfg.clone())));
        }
    }

    pub(super) fn setup_view(&mut self, ui: &mut Ui) {
        let state =
            if self.cfg.engine == EngineKind::Soloist { self.soloist.clone() } else { SoloistState::Off };
        let now = stage(&state);
        ScrollArea::vertical().id_salt("soloist").auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(28, 22)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(660.0));
                let title = if now == 3 { t!("C'est prêt") } else { t!("Activer la lecture") };
                ui.label(RichText::new(title).font(heavy(36.0)));
                if now == 3 {
                    say(ui, t!("Lueur joue maintenant avec Soloist, le lecteur officiel de Spotify."));
                    ui.add_space(12.0);
                    if button(ui, None, t!("Retour à la musique"), true).clicked() {
                        self.go(View::Home);
                    }
                    return;
                }
                say(
                    ui,
                    t!("Spotify n'autorise pas ton compte à lire avec le moteur intégré. Son lecteur \
                     officiel, Soloist, le remplace. C'est à faire une seule fois."),
                );
                ui.add_space(18.0);

                step(ui, 0, now, t!("Installer le lecteur"), |ui| {
                    say(
                        ui,
                        t!("Lueur télécharge Soloist sur le site de Spotify et le range dans son dossier. \
                         En l'installant, tu acceptes les conditions d'utilisation de Spotify."),
                    );
                    if let SoloistState::InstallFailed(why) = &state {
                        let text =
                            t!("Le téléchargement a échoué : {}. Vérifie ta connexion et réessaie.", why);
                        ui.add(egui::Label::new(RichText::new(text).color(p().accent_ink)).wrap());
                    }
                    if let SoloistState::Installing(f) = state {
                        let (r, _) = ui.allocate_exact_size(vec2(300.0, 22.0), Sense::hover());
                        let bar = Rect::from_center_size(r.center(), vec2(300.0, 6.0));
                        ui.painter().rect_filled(bar, 3, p().line);
                        let done = bar.with_max_x(bar.left() + bar.width() * f.clamp(0.02, 1.0));
                        ui.painter().rect_filled(done, 3, p().accent);
                        say(ui, &t!("Téléchargement… {} %", (f * 100.0).round()));
                    } else if button(ui, None, t!("Installer Soloist"), true).clicked() {
                        self.begin_soloist();
                    }
                });

                step(ui, 1, now, t!("Créer ta clé Spotify"), |ui| {
                    if state == SoloistState::KeyRejected {
                        ui.label(
                            RichText::new(t!(
                                "Spotify refuse la clé enregistrée. Crées-en une autre et colle-la ici."
                            ))
                            .color(p().accent_ink),
                        );
                    }
                    say(
                        ui,
                        t!("Ouvre la page de Spotify, connecte-toi avec ton compte Premium, crée la clé et \
                         copie-la. Elle commence par « spak_ ». Garde-la pour toi."),
                    );
                    if button(ui, None, t!("Ouvrir la page de Spotify"), self.soloist_key.is_empty())
                        .clicked()
                    {
                        let _ = open::that_detached(soloist::KEY_URL);
                    }
                    // Un collage vaut pour cette étape, même sans avoir cliqué dans le champ.
                    ui.input_mut(|i| {
                        i.events.retain(|e| match e {
                            egui::Event::Paste(t) => {
                                self.soloist_key = t.trim().to_string();
                                false
                            }
                            _ => true,
                        });
                    });
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.soloist_key)
                                .password(true)
                                .hint_text(RichText::new(t!("Ta clé")).color(p().faint))
                                .margin(egui::Margin::symmetric(14, 10))
                                .desired_width(300.0),
                        );
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if button(ui, None, t!("Coller"), false).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                        }
                        if !self.soloist_key.trim().is_empty()
                            && (button(ui, None, t!("Valider"), true).clicked() || enter)
                        {
                            let key = std::mem::take(&mut self.soloist_key);
                            self.send(Cmd::SoloistKey(key));
                        }
                    });
                    if !self.soloist_key.is_empty() && !self.soloist_key.trim().starts_with("spak_") {
                        let text = t!("Ce n'est pas une clé Soloist : elle doit commencer par « spak_ ».");
                        ui.label(RichText::new(text).color(p().accent_ink));
                    }
                });

                step(ui, 2, now, t!("Relier Lueur à ton compte"), |ui| match &state {
                    SoloistState::Failed(why) => {
                        ui.add(
                            egui::Label::new(RichText::new(format!("{why}.")).color(p().accent_ink)).wrap(),
                        );
                        ui.horizontal(|ui| {
                            if button(ui, None, t!("Réessayer"), true).clicked() {
                                self.send(Cmd::SoloistRestart);
                            }
                            if button(ui, None, t!("Réinstaller"), false).clicked() {
                                self.send(Cmd::SoloistInstall);
                            }
                        });
                    }
                    SoloistState::Starting => say(ui, t!("Démarrage…")),
                    _ => self.link_step(ui),
                });
            });
        });
    }

    /// Dernière étape : Lueur se choisit lui-même dans l'appli Spotify du PC.
    fn link_step(&mut self, ui: &mut Ui) {
        let here = link::app().is_some() || cfg!(feature = "demo");
        let wait = match self.link {
            Link::Opening => t!("J'ouvre Spotify…"),
            Link::Looking => t!("Je cherche Lueur dans les appareils…"),
            Link::Connecting => t!("Spotify connecte Lueur…"),
            _ => "",
        };
        if !wait.is_empty() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.0).color(p().accent));
                ui.label(RichText::new(wait).font(bold(15.0)));
            });
            say(ui, t!("Ne touche à rien, ça prend moins d'une minute."));
            return;
        }
        let trouble = match self.link {
            Link::NoButton => t!("Je n'ai pas trouvé le bouton des appareils dans Spotify."),
            Link::NoDevice => t!("Spotify ne voit pas Lueur pour l'instant."),
            Link::Broken => t!("Spotify a trouvé Lueur, mais la connexion n'a pas abouti."),
            _ => "",
        };
        if !trouble.is_empty() {
            ui.label(RichText::new(trouble).color(p().accent_ink));
        }
        if here {
            if trouble.is_empty() {
                say(ui, t!("Lueur ouvre Spotify sur ce PC et s'y relie tout seul. Tu n'as rien à faire."));
            }
            let label = if trouble.is_empty() { t!("Relier Lueur") } else { t!("Réessayer") };
            if button(ui, None, label, true).clicked() {
                self.send(Cmd::SoloistLink);
            }
        }
        if !here || !trouble.is_empty() {
            say(
                ui,
                if here {
                    t!(
                        "Ou fais-le à la main : dans Spotify, clique sur l'icône des appareils, en bas à droite, \
                     puis sur « Lueur »."
                    )
                } else {
                    t!(
                        "Dans l'appli Spotify de ton téléphone, sur le même Wi-Fi, touche l'icône des appareils \
                     et choisis « Lueur ». Lueur s'occupe de la suite."
                    )
                },
            );
        }
    }
}

/// Une étape : numéro ou coche à gauche, contenu déplié seulement si c'est son tour.
fn step(ui: &mut Ui, n: usize, now: usize, title: &str, add: impl FnOnce(&mut Ui)) {
    let c = p();
    let on = n == now;
    let fill = if on { c.hover } else { egui::Color32::TRANSPARENT };
    egui::Frame::new().fill(fill).corner_radius(12).inner_margin(egui::Margin::symmetric(18, 16)).show(
        ui,
        |ui| {
            ui.set_min_width(ui.available_width());
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                if n < now {
                    ui.painter().circle_filled(r.center(), 14.0, c.pressed);
                    paint_icon(ui, r.center(), icon::CHECK, 15.0, c.accent_ink);
                } else {
                    ui.painter().circle_filled(r.center(), 14.0, if on { c.accent } else { c.pressed });
                    let ink = if on { c.on_accent } else { c.muted };
                    let at = pos2(r.center().x, r.center().y);
                    ui.painter().text(at, Align2::CENTER_CENTER, (n + 1).to_string(), bold(15.0), ink);
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    ui.add_space(4.0);
                    let color = if on { c.text } else { c.muted };
                    ui.label(RichText::new(title).font(bold(17.0)).color(color));
                    if on {
                        add(ui);
                    }
                });
            });
        },
    );
    ui.add_space(4.0);
}
