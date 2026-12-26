//! Couleurs, polices et icônes. La palette vient de la pochette en cours, ou
//! d'un thème Spicetify.

use crate::spicetify::{Rgb, Scheme};
use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::{cell::Cell, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Fond de la fenêtre quand il n'y a pas d'ambiance.
    pub bg: Color32,
    pub side: Color32,
    pub panel: Color32,
    pub player: Color32,
    /// Menus et messages : toujours opaque.
    pub popup: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub side_text: Color32,
    pub side_muted: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    /// `accent` assombri ou éclairci pour servir de texte.
    pub accent_ink: Color32,
    /// Encre lisible posée sur `accent`.
    pub on_accent: Color32,
    pub dynamic: bool,
}

pub const BRAND: Color32 = Color32::from_rgb(0xff, 0x7a, 0x66);
pub const BRAND2: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);

thread_local! {
    static CURRENT: Cell<Palette> = Cell::new(Palette::album(BRAND, BRAND2, Color32::from_rgb(0x2a, 0x16, 0x1c)));
}

/// Palette en cours.
pub fn p() -> Palette {
    CURRENT.get()
}
pub fn set(p: Palette) {
    CURRENT.set(p);
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    if a > b { a / b } else { b / a }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Encre la plus lisible sur ce fond.
pub fn ink_on(bg: Color32) -> Color32 {
    let (dark, light) = (Color32::BLACK, Color32::WHITE);
    if contrast(bg, dark) >= contrast(bg, light) { dark } else { light }
}

/// Éloigne `fg` de `bg` juste assez pour rester lisible.
fn readable(fg: Color32, bg: Color32, min: f32) -> Color32 {
    let to = ink_on(bg);
    (0..=20).map(|i| mix(fg, to, i as f32 / 20.0)).find(|c| contrast(*c, bg) >= min).unwrap_or(to)
}

impl Palette {
    /// Surfaces translucides posées sur l'ambiance de la pochette.
    pub fn album(accent: Color32, accent2: Color32, shade: Color32) -> Self {
        let white = Color32::from_white_alpha;
        Self {
            bg: Color32::from_rgb(0x12, 0x11, 0x13),
            side: Color32::from_black_alpha(118),
            panel: Color32::from_black_alpha(118),
            player: Color32::from_black_alpha(130),
            popup: shade,
            hover: white(20),
            pressed: white(34),
            line: white(38),
            text: Color32::from_rgb(0xfa, 0xf8, 0xf7),
            muted: white(178),
            faint: white(118),
            side_text: Color32::from_rgb(0xfa, 0xf8, 0xf7),
            side_muted: white(188),
            accent,
            accent2,
            accent_ink: accent,
            on_accent: ink_on(accent),
            dynamic: true,
        }
    }

    pub fn from_scheme(s: &Scheme) -> Self {
        let get = |keys: &[&str]| {
            keys.iter().find_map(|k| s.colors.get(*k)).map(|&[r, g, b]: &Rgb| Color32::from_rgb(r, g, b))
        };
        let bg = get(&["main", "background"]).unwrap_or(Color32::BLACK);
        let text = readable(get(&["text"]).unwrap_or(ink_on(bg)), bg, 4.5);
        let muted = readable(get(&["subtext"]).unwrap_or(mix(text, bg, 0.3)), bg, 4.5);
        let side = get(&["sidebar"]).unwrap_or(bg);
        let side_text = readable(get(&["sidebar-text"]).unwrap_or(text), side, 4.5);
        let player = get(&["player"]).unwrap_or(bg);
        // La barre de lecture partage l'encre du panneau : si son fond s'en
        // écarte trop, on reprend celui du panneau.
        let player = if contrast(text, player) >= 4.5 { player } else { bg };
        let accent = get(&["accent", "play-button", "button", "nav-active"]).unwrap_or(BRAND);
        // Certains thèmes donnent un accent de la couleur du fond.
        let accent = if contrast(accent, bg) < 1.6 { text } else { accent };
        let accent2 = get(&["accent-active", "button-active", "tab-active"]).unwrap_or(accent);
        let accent2 = if contrast(accent2, bg) < 1.6 { accent } else { accent2 };
        let popup = get(&["main-elevated", "card", "notification"]).unwrap_or(bg);
        let popup = if contrast(text, popup) >= 4.5 { popup } else { bg };
        Self {
            bg: mix(bg, ink_on(ink_on(bg)), 0.12),
            side,
            panel: bg,
            player,
            popup: mix(popup, text, 0.05),
            hover: mix(bg, text, 0.09),
            pressed: mix(bg, text, 0.17),
            line: mix(bg, text, 0.2),
            text,
            muted,
            faint: readable(mix(bg, text, 0.5), bg, 3.0),
            side_text,
            side_muted: readable(mix(side_text, side, 0.25), side, 4.5),
            accent,
            accent2,
            accent_ink: readable(accent, mix(bg, text, 0.17), 3.5),
            on_accent: ink_on(accent),
            dynamic: false,
        }
    }

    pub fn side_hover(&self) -> Color32 {
        if self.dynamic { self.hover } else { mix(self.side, self.side_text, 0.1) }
    }
    pub fn side_pressed(&self) -> Color32 {
        if self.dynamic { self.pressed } else { mix(self.side, self.side_text, 0.2) }
    }
}

pub mod icon {
    pub const PLAY: char = '\u{e3d0}';
    pub const PAUSE: char = '\u{e39e}';
    pub const PREV: char = '\u{e5a4}';
    pub const NEXT: char = '\u{e5a6}';
    pub const SHUFFLE: char = '\u{e422}';
    pub const REPEAT: char = '\u{e3f6}';
    pub const REPEAT_ONE: char = '\u{e3f8}';
    pub const LYRICS: char = '\u{e75c}';
    pub const QUEUE: char = '\u{e6ac}';
    pub const EQ: char = '\u{e434}';
    pub const VOLUME: char = '\u{e44a}';
    pub const VOLUME_LOW: char = '\u{e44c}';
    pub const MUTE: char = '\u{e45c}';
    pub const SETTINGS: char = '\u{e272}';
    pub const SEARCH: char = '\u{e30c}';
    pub const HEART: char = '\u{e2a8}';
    pub const PLUS: char = '\u{e3d4}';
    pub const CLOSE: char = '\u{e4f6}';
    pub const HOME: char = '\u{e2c2}';
    pub const THEMES: char = '\u{e6c8}';
    pub const DOWN: char = '\u{e136}';
    pub const EXPAND: char = '\u{e1d0}';
    pub const SHRINK: char = '\u{e1ce}';
    pub const CHECK: char = '\u{e182}';
    pub const BACK: char = '\u{e138}';
    pub const FORTH: char = '\u{e13a}';
    pub const STYLE: char = '\u{e6ee}';
    pub const PANEL: char = '\u{e2cc}';
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heavy".into()))
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn icons_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons-fill".into()))
}

pub fn install(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    let mut add = |name: &str, data: &'static [u8], family: FontFamily| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        f.families.insert(family, vec![name.into()]);
    };
    let named = |n: &str| FontFamily::Name(n.into());
    add("regular", include_bytes!("../../assets/regular.ttf"), FontFamily::Proportional);
    add("bold", include_bytes!("../../assets/semibold.ttf"), named("bold"));
    add("heavy", include_bytes!("../../assets/heavy.ttf"), named("heavy"));
    add("icons", include_bytes!("../../assets/icons.ttf"), named("icons"));
    add("icons-fill", include_bytes!("../../assets/icons-fill.ttf"), named("icons-fill"));
    f.families.insert(FontFamily::Monospace, vec!["regular".into()]);
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Dark);
    style(ctx);
}

/// Aligne les composants d'egui (menus, champs de texte) sur la palette.
pub fn style(ctx: &Context) {
    let c = p();
    ctx.all_styles_mut(|s| {
        for font in s.text_styles.values_mut() {
            *font = regular(14.0);
        }
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.5;
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.fade.strength = 0.0;
        s.spacing.menu_margin = 6.into();
        let v = &mut s.visuals;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = c.popup;
        v.window_stroke = Stroke::new(1.0, c.line);
        v.extreme_bg_color = if c.dynamic { Color32::from_black_alpha(90) } else { c.hover };
        v.text_edit_bg_color = Some(v.extreme_bg_color);
        v.override_text_color = Some(c.text);
        v.selection.bg_fill = c.accent.gamma_multiply(0.4);
        v.selection.stroke = Stroke::new(1.0, c.text);
        v.popup_shadow =
            egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(90) };
        v.menu_corner_radius = 10.into();
        v.text_cursor.stroke = Stroke::new(2.0, c.accent);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open]
        {
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = 6.into();
            w.weak_bg_fill = c.pressed;
            w.bg_fill = c.faint;
            w.expansion = 0.0;
        }
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.line);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_scheme_is_readable() {
        let mut n = 0;
        for t in crate::spicetify::load_all() {
            for s in &t.schemes {
                let c = Palette::from_scheme(s);
                let what = format!("{}/{}", t.name, s.name);
                assert!(contrast(c.text, c.panel) >= 4.5, "{what} texte");
                assert!(contrast(c.muted, c.panel) >= 4.5, "{what} secondaire");
                assert!(contrast(c.text, c.player) >= 4.5, "{what} lecteur");
                assert!(contrast(c.side_text, c.side) >= 4.5, "{what} menu");
                assert!(contrast(c.on_accent, c.accent) >= 4.5, "{what} bouton");
                assert!(contrast(c.accent_ink, c.pressed) >= 3.5, "{what} titre en cours");
                assert!(contrast(c.accent, c.panel) >= 1.6, "{what} accent");
                n += 1;
            }
        }
        assert!(n > 100);
    }
}
