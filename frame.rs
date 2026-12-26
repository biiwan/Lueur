//! Le cadre de la fenêtre, dessiné par Lueur : coins arrondis, filet, boutons
//! réduire, agrandir et fermer, déplacement et redimensionnement par les bords.

use super::theme::*;
use eframe::{
    egui_glow::{self, ShaderVersion},
    glow::{self, HasContext as _},
};
use egui::{
    Color32, CursorIcon, Id, LayerId, PaintCallback, Pos2, Rect, ResizeDirection, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, ViewportBuilder, ViewportCommand, pos2, vec2,
};
use std::sync::{Arc, OnceLock};

/// Rayon des coins de la fenêtre.
const CORNER: f32 = 18.0;
/// Hauteur de la bande du haut, qui tient lieu de barre de titre.
pub const STRIP: f32 = 42.0;
const BUTTON: Vec2 = vec2(42.0, 30.0);
/// Place prise à droite par les trois boutons.
pub const CONTROLS: f32 = 3.0 * BUTTON.x + 12.0;

/// Fenêtre sans cadre système, dont les coins peuvent être transparents.
pub fn bare(b: ViewportBuilder) -> ViewportBuilder {
    b.with_decorations(false).with_transparent(true)
}

/// Fond transparent : tout ce qui se voit est peint par l'interface.
pub const CLEAR: [f32; 4] = [0.0; 4];

/// Empêche Windows 11 d'ajouter ses propres coins et son filet aux nôtres.
pub fn prepare(cc: &eframe::CreationContext) {
    #[cfg(windows)]
    if let Some(w) = handle(cc) {
        crate::win::plain_corners(w);
    }
    let _ = cc;
}

/// La fenêtre, vue de Windows.
#[cfg(windows)]
pub fn handle(cc: &eframe::CreationContext) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
}

pub fn fullscreen(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

pub fn maximized(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// À appeler avant le contenu : la bande du haut déplace la fenêtre, et un
/// double-clic l'agrandit. Ce qui est posé dessus ensuite garde la priorité.
pub fn drag(ui: &Ui, area: Rect) {
    if fullscreen(ui) {
        return;
    }
    let strip = area.with_max_y(area.top() + STRIP);
    let r = ui.interact(strip, Id::unique("bande"), Sense::click_and_drag());
    if r.double_clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized(ui)));
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// À appeler après le contenu : boutons et bords. En plein écran, le bouton du
/// milieu ramène à la fenêtre.
pub fn controls(ui: &mut Ui, area: Rect) {
    let full = fullscreen(ui);
    let max = maximized(ui) || full;
    let mut at = pos2(area.right() - 8.0 - BUTTON.x, area.top() + 7.0);
    let mut spot = || {
        let r = Rect::from_min_size(at, BUTTON);
        at.x -= BUTTON.x;
        r
    };
    let (close, size, min) = (spot(), spot(), spot());
    if control(ui, close, t!("Fermer"), true, |c, s| {
        let d = 4.5;
        vec![
            Shape::line_segment([c + vec2(-d, -d), c + vec2(d, d)], s),
            Shape::line_segment([c + vec2(-d, d), c + vec2(d, -d)], s),
        ]
    })
    .clicked()
    {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
    let tip = if max { t!("Rétablir") } else { t!("Agrandir") };
    if control(ui, size, tip, false, |c, s| {
        let square = |c: Pos2, side: f32| {
            Shape::rect_stroke(Rect::from_center_size(c, Vec2::splat(side)), 2.0, s, StrokeKind::Middle)
        };
        if max {
            let (l, t) = (c.x - 2.0, c.y - 5.0);
            let back = vec![pos2(l, t), pos2(c.x + 5.0, t), pos2(c.x + 5.0, c.y + 2.0)];
            vec![square(c + vec2(-1.5, 1.5), 7.0), Shape::line(back, s)]
        } else {
            vec![square(c, 9.0)]
        }
    })
    .clicked()
    {
        ui.ctx().send_viewport_cmd(if full {
            ViewportCommand::Fullscreen(false)
        } else {
            ViewportCommand::Maximized(!max)
        });
    }
    if control(ui, min, t!("Réduire"), false, |c, s| {
        vec![Shape::line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s)]
    })
    .clicked()
    {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if !max {
        edges(ui, area);
    }
}

fn control(
    ui: &Ui,
    rect: Rect,
    name: &str,
    closes: bool,
    draw: impl Fn(Pos2, Stroke) -> Vec<Shape>,
) -> Response {
    let c = p();
    let r = ui.interact(rect, Id::unique("fenêtre").with(name), Sense::CLICK);
    let hot = r.hovered();
    if hot {
        let fill = if closes { Color32::from_rgb(196, 43, 28) } else { c.hover };
        ui.painter().rect_filled(rect.shrink2(vec2(1.0, 0.0)), 8, fill);
    }
    let ink = match (hot, closes) {
        (true, true) => Color32::WHITE,
        (true, false) => c.text,
        _ => c.muted,
    };
    ui.painter().extend(draw(rect.center(), Stroke::new(1.2, ink)));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    r
}

/// Bords et coins qui redimensionnent, comme ceux d'une fenêtre ordinaire.
fn edges(ui: &Ui, area: Rect) {
    use ResizeDirection as D;
    const EDGE: f32 = 5.0;
    const TIP: f32 = 10.0;
    let (l, t, r, b) = (area.left(), area.top(), area.right(), area.bottom());
    let zone = |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let zones = [
        (zone(l + TIP, t, r - TIP, t + EDGE), D::North, CursorIcon::ResizeVertical),
        (zone(l + TIP, b - EDGE, r - TIP, b), D::South, CursorIcon::ResizeVertical),
        (zone(l, t + TIP, l + EDGE, b - TIP), D::West, CursorIcon::ResizeHorizontal),
        (zone(r - EDGE, t + TIP, r, b - TIP), D::East, CursorIcon::ResizeHorizontal),
        (zone(l, t, l + TIP, t + TIP), D::NorthWest, CursorIcon::ResizeNwSe),
        (zone(r - TIP, b - TIP, r, b), D::SouthEast, CursorIcon::ResizeNwSe),
        (zone(r - TIP, t, r, t + TIP), D::NorthEast, CursorIcon::ResizeNeSw),
        (zone(l, b - TIP, l + TIP, b), D::SouthWest, CursorIcon::ResizeNeSw),
    ];
    for (i, (rect, dir, cursor)) in zones.into_iter().enumerate() {
        let e = ui.interact(rect, Id::unique("bord").with(i), Sense::drag()).on_hover_cursor(cursor);
        if e.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

/// À appeler en dernier : le filet, puis la découpe des coins par-dessus tout.
pub fn finish(ui: &Ui, area: Rect) {
    if fullscreen(ui) || maximized(ui) {
        return;
    }
    let top = ui.ctx().layer_painter(LayerId::debug());
    let line = Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.10));
    top.rect_stroke(area, CORNER, line, StrokeKind::Inside);
    static MASK: OnceLock<Option<Mask>> = OnceLock::new();
    top.add(PaintCallback {
        rect: area,
        callback: Arc::new(egui_glow::CallbackFn::new(|info, painter| {
            let gl = painter.gl();
            if let Some(m) = MASK.get_or_init(|| Mask::new(gl)) {
                let v = info.viewport_in_pixels();
                m.cut(gl, v.width_px as f32, v.height_px as f32, CORNER * info.pixels_per_point);
            }
        })),
    });
}

/// Multiplie ce qui est déjà peint par la couverture d'un rectangle arrondi :
/// hors des coins, l'image devient transparente, avec un bord lissé.
struct Mask {
    program: glow::Program,
    empty: glow::VertexArray,
    size: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
}

impl Mask {
    /// `None` sur un pilote trop ancien : les coins restent droits.
    fn new(gl: &glow::Context) -> Option<Self> {
        let v = ShaderVersion::get(gl);
        if !v.is_new_shader_interface() {
            return None;
        }
        let head = v.version_declaration().to_string()
            + if v.is_embedded() { "precision highp float;\n" } else { "" };
        // Quatre carrés, un par coin : le reste de l'image n'est pas touché.
        let vertex = "uniform vec2 size; uniform float radius;
            void main() {
                int corner = gl_VertexID / 6; int k = gl_VertexID % 6;
                vec2 q = vec2((k == 1 || k == 3 || k == 4) ? 1.0 : 0.0, (k == 2 || k == 4 || k == 5) ? 1.0 : 0.0);
                vec2 side = vec2(float(corner % 2), float(corner / 2));
                vec2 at = side * (size - radius) + q * radius;
                gl_Position = vec4(at / size * 2.0 - 1.0, 0.0, 1.0);
            }";
        let fragment = "uniform vec2 size; uniform float radius; out vec4 color;
            void main() {
                vec2 d = abs(gl_FragCoord.xy - size * 0.5) - (size * 0.5 - radius);
                color = vec4(clamp(radius - length(max(d, 0.0)) + 0.5, 0.0, 1.0));
            }";
        unsafe {
            let program = gl.create_program().ok()?;
            for (kind, text) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
                let s = gl.create_shader(kind).ok()?;
                gl.shader_source(s, &format!("{head}{text}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    log::warn!("coins arrondis : {}", gl.get_shader_info_log(s));
                    return None;
                }
                gl.attach_shader(program, s);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                log::warn!("coins arrondis : {}", gl.get_program_info_log(program));
                return None;
            }
            Some(Self {
                program,
                empty: gl.create_vertex_array().ok()?,
                size: gl.get_uniform_location(program, "size"),
                radius: gl.get_uniform_location(program, "radius"),
            })
        }
    }

    fn cut(&self, gl: &glow::Context, w: f32, h: f32, radius: f32) {
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.empty));
            gl.uniform_2_f32(self.size.as_ref(), w, h);
            gl.uniform_1_f32(self.radius.as_ref(), radius);
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ZERO, glow::SRC_ALPHA);
            gl.draw_arrays(glow::TRIANGLES, 0, 24);
        }
    }
}
