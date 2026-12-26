use super::{App, theme::*, widgets::*};
use crate::model::{Auth, Cmd};
use egui::{Align, Layout, RichText, Ui, UiBuilder, pos2, vec2};

impl App {
    pub(super) fn login_view(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let block = egui::Rect::from_center_size(area.center(), vec2(560.0, 260.0));
        // Le nom et son signe, qui s'éteint vers la droite.
        let title = ui.painter().layout_no_wrap("Lueur".into(), heavy(64.0), p().text);
        let x = area.center().x - (title.size().x + 72.0) / 2.0;
        let y = block.top() + 40.0;
        let end = x + title.size().x;
        ui.painter().galley(pos2(x, y - title.size().y / 2.0), title, p().text);
        mark(ui.painter(), pos2(end + 20.0, y + 3.0), 52.0, p().accent, p().accent2, Default::default());

        let body = egui::Rect::from_min_max(pos2(block.left(), y + 60.0), block.max);
        ui.scope_builder(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Center)), |ui| {
            let note = |ui: &mut Ui, t: &str| {
                ui.label(RichText::new(t).color(p().text).size(16.0));
                ui.add_space(20.0);
            };
            match self.auth.clone() {
                Auth::Restoring | Auth::Connecting => note(ui, t!("Connexion à Spotify…")),
                Auth::WaitingBrowser => {
                    note(ui, t!("Termine la connexion dans ton navigateur."));
                    if button(ui, None, t!("Annuler"), false).clicked() {
                        self.send(Cmd::CancelLogin);
                    }
                }
                a => {
                    match &a {
                        Auth::Failed(why) => note(ui, why),
                        _ => note(
                            ui,
                            t!("Spotify, repensé, redesigné, et plus optimisé. Il faut un compte Premium."),
                        ),
                    }
                    if button(ui, None, t!("Se connecter avec Spotify"), true).clicked() {
                        self.send(Cmd::Login);
                    }
                }
            }
        });
    }
}
