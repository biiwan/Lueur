//! Fond coloré tiré de la pochette, qui ondule lentement derrière les paroles.

use crate::{
    art::{Colors, GRID, Grid},
    config::Tint,
};
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, pos2};
use std::time::Instant;

const FADE: f32 = 1.1;

pub struct Ambient {
    from: Colors,
    to: Colors,
    since: Instant,
    /// Horloge des ondulations ; elle s'arrête quand rien ne bouge.
    pub clock: f32,
}

/// Couleurs de départ, avant la première pochette.
fn brand() -> Colors {
    let corners = [[1.0, 0.42, 0.34], [1.0, 0.66, 0.26], [0.86, 0.16, 0.5], [0.45, 0.2, 0.85]];
    let mut grid = Grid::default();
    for (y, row) in grid.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            let (u, v) = (x as f32 / (GRID - 1) as f32, y as f32 / (GRID - 1) as f32);
            for (k, out) in c.iter_mut().enumerate() {
                let top = corners[0][k] * (1.0 - u) + corners[1][k] * u;
                let low = corners[2][k] * (1.0 - u) + corners[3][k] * u;
                *out = top * (1.0 - v) + low * v;
            }
        }
    }
    Colors { grid, accent: super::theme::BRAND, accent2: super::theme::BRAND2 }
}

/// Dosage du fond : clarté, saturation, et attirance vers une teinte unique.
#[derive(Clone, Copy)]
pub struct Wash {
    pub level: f32,
    pub color: f32,
    pub unity: f32,
}

impl Wash {
    /// Derrière l'appli : presque noir, à peine teinté.
    pub fn app(t: Tint) -> Self {
        match t {
            Tint::None => Self { level: 0.075, color: 0.0, unity: 1.0 },
            Tint::Soft => Self { level: 0.105, color: 0.24, unity: 0.9 },
            Tint::Strong => Self { level: 0.2, color: 0.45, unity: 0.7 },
        }
    }

    /// Derrière les paroles, où la pochette a plus de place.
    pub fn stage(t: Tint) -> Self {
        match t {
            Tint::None => Self { level: 0.1, color: 0.0, unity: 1.0 },
            Tint::Soft => Self { level: 0.2, color: 0.36, unity: 0.8 },
            Tint::Strong => Self { level: 0.28, color: 0.58, unity: 0.5 },
        }
    }
}

impl Default for Ambient {
    fn default() -> Self {
        Self { from: brand(), to: brand(), since: Instant::now(), clock: 0.0 }
    }
}

impl Ambient {
    fn t(&self) -> f32 {
        let t = (self.since.elapsed().as_secs_f32() / FADE).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }

    pub fn fading(&self) -> bool {
        self.since.elapsed().as_secs_f32() < FADE + 0.1
    }

    pub fn show(&mut self, c: Colors) {
        if c.grid == self.to.grid {
            return;
        }
        self.from = self.now();
        self.to = c;
        self.since = Instant::now();
    }

    fn now(&self) -> Colors {
        let t = self.t();
        let mut grid = self.from.grid;
        for (row, to) in grid.iter_mut().zip(&self.to.grid) {
            for (c, d) in row.iter_mut().zip(to) {
                for k in 0..3 {
                    c[k] += (d[k] - c[k]) * t;
                }
            }
        }
        Colors {
            grid,
            accent: self.from.accent.lerp_to_gamma(self.to.accent, t),
            accent2: self.from.accent2.lerp_to_gamma(self.to.accent2, t),
        }
    }

    pub fn accents(&self) -> (Color32, Color32) {
        let c = self.now();
        (c.accent, c.accent2)
    }

    /// Teinte sombre et opaque pour les menus.
    pub fn shade(&self) -> Color32 {
        let g = self.now().grid;
        let mut sum = [0f32; 3];
        for c in g.iter().flatten() {
            for k in 0..3 {
                sum[k] += c[k] / (GRID * GRID) as f32;
            }
        }
        let c = tone(sum, 0.12, 0.18);
        Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
    }

    /// Tout le fond tire vers la teinte dominante : une pochette bariolée donne
    /// ainsi une ambiance unie, pas un arc-en-ciel.
    pub fn paint(&self, painter: &Painter, rect: Rect, wash: Wash) {
        let now = self.now();
        let a = now.accent;
        let hue = [a.r(), a.g(), a.b()].map(|v| f32::from(v) / 255.0);
        let mut g = now.grid;
        for c in g.iter_mut().flatten() {
            let y = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            let of_hue = 0.3 * hue[0] + 0.59 * hue[1] + 0.11 * hue[2];
            for k in 0..3 {
                // Même clarté que la pochette, mais dans la teinte dominante.
                let own = hue[k] * y / of_hue.max(0.05);
                c[k] += (own - c[k]) * wash.unity;
            }
        }
        let (nx, ny) = (36usize, 24usize);
        let mut mesh = Mesh::default();
        mesh.reserve_vertices((nx + 1) * (ny + 1));
        mesh.reserve_triangles(nx * ny * 2);
        let t = self.clock;
        let (sin, cos) = (t * 0.07).sin_cos();
        for j in 0..=ny {
            for i in 0..=nx {
                let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
                // Rotation lente, puis deux ondes croisées qui étirent les taches.
                let (cu, cv) = (u - 0.5, v - 0.5);
                let (ru, rv) = (cu * cos - cv * sin, cu * sin + cv * cos);
                let su = 0.5 + ru * 0.8 + 0.16 * (rv * 5.0 + t * 0.31).sin();
                let sv = 0.5 + rv * 0.8 + 0.16 * (ru * 4.2 - t * 0.23).cos();
                let c = tone(sample(&g, su, sv), wash.level, wash.color);
                let pos = Pos2::new(egui::lerp(rect.x_range(), u), egui::lerp(rect.y_range(), v));
                mesh.colored_vertex(
                    pos,
                    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8),
                );
            }
        }
        let w = (nx + 1) as u32;
        for j in 0..ny as u32 {
            for i in 0..nx as u32 {
                let a = j * w + i;
                mesh.add_triangle(a, a + 1, a + w);
                mesh.add_triangle(a + 1, a + w + 1, a + w);
            }
        }
        painter.add(Shape::mesh(mesh));
    }
}

fn sample(g: &Grid, u: f32, v: f32) -> [f32; 3] {
    let n = (GRID - 1) as f32;
    let (x, y) = (u.clamp(0.0, 1.0) * n, v.clamp(0.0, 1.0) * n);
    let (i, j) = ((x as usize).min(GRID - 2), (y as usize).min(GRID - 2));
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - i as f32), ease(y - j as f32));
    std::array::from_fn(|k| {
        let top = g[j][i][k] + (g[j][i + 1][k] - g[j][i][k]) * fx;
        let low = g[j + 1][i][k] + (g[j + 1][i + 1][k] - g[j + 1][i][k]) * fx;
        top + (low - top) * fy
    })
}

/// Ramène une couleur sous un plafond de clarté sans l'éteindre.
fn tone(c: [f32; 3], level: f32, color: f32) -> [f32; 3] {
    let y = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    // Tend vers `level` pour les teintes claires, garde du relief pour les sombres.
    let to = level * (0.35 + 0.65 * (y * 2.2).min(1.0));
    let k = to / y.max(0.02);
    // Au-delà d'une certaine saturation, la couleur devient criarde sur un grand fond.
    let c = c.map(|v| v * k);
    let far = c.iter().fold(0.0f32, |m, v| m.max((v - to).abs()));
    let keep = if far > 0.0 { (color * to).min(far) / far } else { 1.0 };
    c.map(|v| (to + (v - to) * keep).clamp(0.0, 1.0))
}

/// Dégradé vertical dans le haut d'un panneau aux coins arrondis.
pub fn top_tint(painter: &Painter, rect: Rect, radius: f32, a: Color32, b: Color32) {
    let mut mesh = Mesh::default();
    let steps = 28;
    for s in 0..=steps {
        let f = s as f32 / steps as f32;
        // Plus de tranches près du haut, où passe l'arrondi.
        let y = rect.top() + rect.height() * f * f;
        let d = (rect.top() + radius - y).max(0.0);
        let inset = radius - (radius * radius - d * d).max(0.0).sqrt();
        let k = (1.0 - f * f).powi(2);
        mesh.colored_vertex(pos2(rect.left() + inset, y), a.gamma_multiply(k));
        mesh.colored_vertex(pos2(rect.right() - inset, y), b.gamma_multiply(k));
        if s > 0 {
            let i = 2 * s as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_text_stays_readable_on_any_cover() {
        for r in [0.0, 0.5, 1.0] {
            for g in [0.0, 0.5, 1.0] {
                for b in [0.0, 0.5, 1.0] {
                    let c = tone([r, g, b], Wash::stage(Tint::Strong).level, 0.9).map(|v| (v * 255.0) as u8);
                    let c = Color32::from_rgb(c[0], c[1], c[2]);
                    assert!(super::super::theme::contrast(Color32::WHITE, c) > 4.5, "{c:?}");
                }
            }
        }
    }
}
