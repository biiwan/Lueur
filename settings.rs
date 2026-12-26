use super::{App, theme::*, widgets::*};
use crate::{
    config::{self, EngineKind, Quality, Tint},
    lang::{self, Lang},
    model::{Auth, Cmd, SoloistState},
};
use egui::{Align, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

const PAD: f32 = 28.0;

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(28.0);
    ui.label(RichText::new(text).font(bold(18.0)));
    ui.add_space(4.0);
}

/// Une ligne : intitulé et explication à gauche, commande à droite, centrés entre eux.
fn line(ui: &mut Ui, label: &str, help: &str, control: f32, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let text_w = (width - control - 20.0).max(120.0);
    let title = ui.painter().layout(label.into(), regular(14.0), p().text, text_w);
    let sub = (!help.is_empty()).then(|| ui.painter().layout(help.into(), regular(13.0), p().muted, text_w));
    let text_h = title.size().y + sub.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, text_h.max(36.0) + 12.0), Sense::hover());
    let mut y = rect.center().y - text_h / 2.0;
    let h = title.size().y;
    ui.painter().galley(pos2(rect.left(), y), title, p().text);
    y += h + 2.0;
    if let Some(g) = sub {
        ui.painter().galley(pos2(rect.left(), y), g, p().muted);
    }
    let right = Rect::from_min_max(pos2(rect.right() - control, rect.top()), rect.max);
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), add);
}

fn field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(p().faint))
            .margin(egui::Margin::symmetric(12, 8))
            .desired_width(210.0),
    )
}

impl App {
    pub(super) fn settings_view(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("réglages").auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(PAD as i8, 22)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(680.0));
                ui.label(RichText::new(t!("Réglages")).font(heavy(36.0)));
                self.look_settings(ui);
                self.playback_settings(ui);
                if self.cfg.engine == EngineKind::Soloist {
                    self.soloist_settings(ui);
                }
                self.discord_settings(ui);
                self.account_settings(ui);
                ui.add_space(40.0);
            });
        });
    }

    fn look_settings(&mut self, ui: &mut Ui) {
        heading(ui, t!("Apparence"));
        let now = if self.cfg.theme.is_empty() {
            t!("Couleurs de la pochette en cours").to_string()
        } else {
            self.cfg.theme.replace('/', " · ")
        };
        line(ui, t!("Thème"), &now, 170.0, |ui| {
            if button(ui, Some(icon::THEMES), t!("Choisir"), false).clicked() {
                self.view = super::View::Themes;
            }
        });
        let mut dirty = false;
        line(ui, t!("Langue"), "", 430.0, |ui| {
            if choice(ui, &mut self.cfg.lang, &Lang::ALL) {
                lang::set(self.cfg.lang);
                dirty = true;
            }
        });
        let note = t!("Pour toute l'appli. Aussi avec Ctrl + ou -.");
        line(ui, t!("Taille de l'affichage"), note, 330.0, |ui| {
            let names = super::ZOOMS.map(|z| format!("{} %", (z * 100.0_f32).round()));
            let options: Vec<_> = super::ZOOMS.into_iter().zip(names.iter().map(String::as_str)).collect();
            dirty |= choice(ui, &mut self.cfg.zoom, &options);
        });
        let note = t!("Il suit le son du PC pendant la lecture. Rien n'est enregistré.");
        line(ui, t!("Logo qui bat avec la musique"), note, 60.0, |ui| {
            dirty |= switch(ui, &mut self.cfg.logo_beat).changed();
        });
        if self.cfg.theme.is_empty() {
            line(ui, t!("Couleur du fond"), t!("Teinte tirée de la pochette en cours."), 250.0, |ui| {
                let options =
                    [(Tint::None, t!("Aucune")), (Tint::Soft, t!("Discrète")), (Tint::Strong, t!("Vive"))];
                dirty |= choice(ui, &mut self.cfg.tint, &options);
            });
        }
        let help = t!("Flou, fond mouvant et lumière dans les paroles. À couper si ton PC peine.");
        line(ui, t!("Paroles animées"), help, 40.0, |ui| {
            dirty |= switch(ui, &mut self.cfg.rich_lyrics).changed();
        });
        let help = t!("Quand la base n'a que les lignes, devine le rythme des mots. C'est approximatif.");
        line(ui, t!("Estimer le mot à mot"), help, 40.0, |ui| {
            dirty |= switch(ui, &mut self.cfg.estimate_words).changed();
        });
        self.cfg_dirty |= dirty;
    }

    fn playback_settings(&mut self, ui: &mut Ui) {
        heading(ui, t!("Lecture"));
        let mut dirty = false;
        let help = match self.cfg.engine {
            EngineKind::Builtin => {
                t!("Rien à installer, avec égaliseur. Non officiel : Spotify le refuse sur certains comptes.")
            }
            EngineKind::Soloist => t!("Le lecteur officiel de Spotify. À installer à part, sans égaliseur."),
        };
        line(ui, t!("Moteur"), help, 170.0, |ui| {
            let options = [(EngineKind::Builtin, t!("Intégré")), (EngineKind::Soloist, "Soloist")];
            dirty |= choice(ui, &mut self.cfg.engine, &options);
        });
        if self.cfg.engine == EngineKind::Builtin {
            line(ui, t!("Qualité"), "", 290.0, |ui| {
                let options = [
                    (Quality::Low, "96 kbit/s"),
                    (Quality::Normal, "160 kbit/s"),
                    (Quality::High, "320 kbit/s"),
                ];
                dirty |= choice(ui, &mut self.cfg.quality, &options);
            });
        }
        let note = if self.cfg.engine == EngineKind::Soloist {
            t!("La fin d'un morceau se mêle au début du suivant.")
        } else {
            t!("Baisse le son à la fin d'un morceau et le remonte au début du suivant.")
        };
        line(ui, t!("Fondu entre les morceaux"), note, 300.0, |ui| {
            let names = [t!("Aucun").to_string(), "2 s".into(), "4 s".into(), "6 s".into(), "10 s".into()];
            let options: Vec<_> =
                [0u8, 2, 4, 6, 10].into_iter().zip(names.iter().map(String::as_str)).collect();
            dirty |= choice(ui, &mut self.cfg.fade_s, &options);
        });
        line(ui, t!("Volume égal entre les morceaux"), "", 40.0, |ui| {
            dirty |= switch(ui, &mut self.cfg.normalisation).changed();
        });
        self.cfg_dirty |= dirty;
    }

    fn soloist_settings(&mut self, ui: &mut Ui) {
        let status = match &self.soloist {
            SoloistState::Ready => t!("Prêt."),
            SoloistState::Off | SoloistState::Starting => t!("Démarrage…"),
            SoloistState::Installing(_) => t!("Téléchargement…"),
            SoloistState::Failed(_) | SoloistState::InstallFailed(_) | SoloistState::KeyRejected => {
                t!("Il y a un problème.")
            }
            _ => t!("Il reste une étape."),
        };
        line(ui, t!("Lecteur Soloist"), status, 200.0, |ui| {
            if self.soloist != SoloistState::Ready && button(ui, None, t!("Configurer"), true).clicked() {
                self.view = super::View::Setup;
            }
        });
    }

    fn discord_settings(&mut self, ui: &mut Ui) {
        heading(ui, "Discord");
        let mut dirty = false;
        line(
            ui,
            t!("Afficher ce que j'écoute"),
            t!("Titre, artiste et pochette sur ton profil, tant que Discord est ouvert."),
            40.0,
            |ui| {
                dirty |= switch(ui, &mut self.cfg.discord_on).changed();
            },
        );
        if self.cfg.discord_on {
            line(
                ui,
                t!("Identifiant d'application"),
                t!("Crée une application sur le portail Discord : son nom s'affichera après « Écoute »."),
                330.0,
                |ui| {
                    if button(ui, None, t!("Portail"), false).clicked() {
                        let _ = open::that_detached("https://discord.com/developers/applications");
                    }
                    dirty |= field(ui, &mut self.cfg.discord_app_id, "Application ID").changed();
                },
            );
            let id = self.cfg.discord_app_id.trim();
            if !id.is_empty() && !(id.len() >= 15 && id.bytes().all(|b| b.is_ascii_digit())) {
                ui.label(
                    RichText::new(t!("Cet identifiant ne contient que des chiffres, 17 ou plus."))
                        .color(p().accent_ink),
                );
            }
        }
        self.cfg_dirty |= dirty;
    }

    fn account_settings(&mut self, ui: &mut Ui) {
        heading(ui, t!("Compte"));
        let user = match &self.auth {
            Auth::Ready { user } => user.clone(),
            _ => String::new(),
        };
        line(ui, t!("Connecté à Spotify"), &user, 160.0, |ui| {
            if button(ui, None, t!("Se déconnecter"), false).clicked() {
                self.send(Cmd::Logout);
            }
        });
        line(
            ui,
            t!("Actualiser la bibliothèque"),
            t!("Si tu viens de modifier une playlist ailleurs."),
            160.0,
            |ui| {
                if button(ui, None, t!("Actualiser"), false).clicked() {
                    self.lists.clear();
                    self.feeding = None;
                    self.send(Cmd::Refresh);
                }
            },
        );
        line(ui, t!("Journal"), t!("À joindre si quelque chose ne marche pas."), 160.0, |ui| {
            if button(ui, None, t!("Ouvrir le dossier"), false).clicked() {
                let _ = open::that_detached(config::data_dir());
            }
        });
        ui.add_space(20.0);
        ui.label(
            RichText::new(t!(
                "Lueur {}. Projet indépendant, sans lien avec Spotify. Paroles : LRCLIB.",
                env!("CARGO_PKG_VERSION")
            ))
            .color(p().faint)
            .size(13.0),
        );
    }
}
