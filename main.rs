#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[macro_use]
mod lang;
mod art;
mod audio;
mod config;
#[cfg(feature = "demo")]
mod demo;
mod discord;
mod engine;
mod fader;
mod install;
mod link;
mod logger;
mod lyrics;
mod media;
mod model;
mod net;
mod pulse;
mod queue;
mod soloist;
mod spicetify;
mod spotify;
mod ui;
#[cfg(windows)]
mod win;

fn main() -> eframe::Result {
    if let Some(mode) = install::mode() {
        return setup(mode);
    }
    config::migrate();
    lang::set(config::Config::load().lang);
    logger::init();
    log::info!("Lueur {}", env!("CARGO_PKG_VERSION"));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: ui::frame::bare(egui::ViewportBuilder::default())
            .with_title("Lueur")
            .with_app_id("lueur")
            .with_inner_size([1220.0, 780.0])
            .with_min_inner_size(ui::MIN_SIZE)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Lueur",
        options,
        Box::new(|cc| {
            let cfg = config::Config::load();
            #[cfg(feature = "demo")]
            let (cmd, rx) = demo::spawn(cfg.clone(), cc.egui_ctx.clone());
            #[cfg(not(feature = "demo"))]
            let (cmd, rx) = engine::spawn(cfg.clone(), cc.egui_ctx.clone());
            Ok(Box::new(ui::App::new(cc, cfg, cmd, rx)))
        }),
    )
}

/// La fenêtre d'installation, ou rien du tout avec `--quiet`.
fn setup(mode: install::Mode) -> eframe::Result {
    config::migrate();
    let lang = config::Config::load().lang;
    lang::set(lang);
    if mode == install::Mode::Uninstall && install::hand_over() {
        return Ok(());
    }
    if std::env::args().any(|a| a == "--quiet") {
        let done = match mode {
            install::Mode::Install => install::install(false, lang),
            install::Mode::Uninstall => install::uninstall(false),
        };
        install::clean_up();
        std::process::exit(i32::from(done.is_err()));
    }
    let title = match mode {
        install::Mode::Install => t!("Installer Lueur"),
        install::Mode::Uninstall => t!("Désinstaller Lueur"),
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: ui::frame::bare(egui::ViewportBuilder::default())
            .with_title(title)
            .with_inner_size(ui::installer::SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(icon),
        centered: true,
        ..Default::default()
    };
    let r = eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(ui::installer::Installer::new(cc, mode, lang)))),
    );
    install::clean_up();
    r
}
