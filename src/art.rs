//! Pochettes : téléchargement, cache disque, textures et couleurs dominantes.

use crate::config;
use egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use image::{RgbImage, imageops::FilterType};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
};

pub const GRID: usize = 8;
/// La pochette réduite à quelques taches de couleur (0..1).
pub type Grid = [[[f32; 3]; GRID]; GRID];

#[derive(Clone, Copy)]
pub struct Colors {
    pub grid: Grid,
    pub accent: Color32,
    pub accent2: Color32,
}

struct Item {
    texture: Option<TextureHandle>,
    colors: Option<Colors>,
    bytes: usize,
    used: u64,
}

type Loaded = (String, Option<(ColorImage, Colors)>);

pub struct Art {
    ctx: Context,
    items: HashMap<String, Item>,
    fills: HashMap<u64, TextureHandle>,
    ask: Sender<String>,
    got: Receiver<Loaded>,
    clock: u64,
    bytes: usize,
}

/// Textures gardées en mémoire vidéo au plus.
const BUDGET: usize = 48 << 20;

impl Art {
    pub fn new(ctx: Context) -> Self {
        let (ask, rx) = channel::<String>();
        let (tx, got) = channel::<Loaded>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, tx, ctx) = (rx.clone(), tx.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("pochettes".into()).spawn(move || {
                loop {
                    let Ok(url) = rx.lock().map_err(|_| ()).and_then(|r| r.recv().map_err(|_| ())) else {
                        break;
                    };
                    let img = load(&url).map_err(|e| log::debug!("pochette {url} : {e:#}")).ok();
                    if tx.send((url, img)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        std::thread::spawn(prune_disk);
        Self { ctx, items: HashMap::new(), fills: HashMap::new(), ask, got, clock: 0, bytes: 0 }
    }

    /// À appeler une fois par image.
    pub fn update(&mut self) {
        self.clock += 1;
        while let Ok((url, img)) = self.got.try_recv() {
            let Some(item) = self.items.get_mut(&url) else { continue };
            if let Some((img, colors)) = img {
                item.bytes = img.pixels().len() * 4;
                self.bytes += item.bytes;
                item.texture = Some(self.ctx.load_texture(&url, img, TextureOptions::LINEAR));
                item.colors = Some(colors);
            }
        }
        if self.bytes > BUDGET {
            let mut old: Vec<_> = self
                .items
                .iter()
                .filter(|(_, i)| i.used + 120 < self.clock)
                .map(|(u, i)| (i.used, u.clone()))
                .collect();
            old.sort();
            for (_, url) in old {
                if self.bytes <= BUDGET * 3 / 4 {
                    break;
                }
                if let Some(i) = self.items.remove(&url) {
                    self.bytes -= i.bytes;
                }
            }
        }
    }

    fn item(&mut self, url: &str) -> &Item {
        if !self.items.contains_key(url) {
            let _ = self.ask.send(url.to_string());
            self.items.insert(url.into(), Item { texture: None, colors: None, bytes: 0, used: 0 });
        }
        let i = self.items.get_mut(url).expect("insérée juste avant");
        i.used = self.clock;
        i
    }

    /// Demande l'image si besoin ; `None` tant qu'elle n'est pas là.
    pub fn texture(&mut self, url: &str) -> Option<TextureId> {
        self.item(url).texture.as_ref().map(TextureHandle::id)
    }

    pub fn colors(&mut self, url: &str) -> Option<Colors> {
        self.item(url).colors
    }

    /// Dégradé stable tiré d'un nom, pour ce qui n'a pas d'image.
    pub fn fill(&mut self, name: &str) -> TextureId {
        let seed = hash(name);
        let ctx = &self.ctx;
        let make = || {
            let (a, b) = fill_colors(name);
            let n = 24;
            let at = |i: usize| (i % n + i / n) as f32 / (2 * n - 2) as f32;
            let img = ColorImage::new([n, n], (0..n * n).map(|i| a.lerp_to_gamma(b, at(i))).collect());
            ctx.load_texture(format!("dégradé {seed}"), img, TextureOptions::LINEAR)
        };
        self.fills.entry(seed).or_insert_with(make).id()
    }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

pub fn fill_colors(name: &str) -> (Color32, Color32) {
    let h = hash(name);
    let hue = (h % 360) as f32;
    let turn = 35.0 + (h >> 12) as u8 as f32 / 255.0 * 50.0;
    (hsl(hue, 0.34, 0.46), hsl(hue + turn * 0.5, 0.36, 0.28))
}

pub fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h.rem_euclid(360.0) / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgb(f(0.0), f(8.0), f(4.0))
}

fn to_hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-4 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if max == r {
        (g - b) / d
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0).rem_euclid(360.0), s.min(1.0), l)
}

/// Les deux teintes les plus présentes parmi les couleurs franches.
pub fn analyse(img: &RgbImage) -> Colors {
    let small = image::imageops::resize(img, GRID as u32, GRID as u32, FilterType::Triangle);
    let mut grid = Grid::default();
    for (x, y, p) in small.enumerate_pixels() {
        let c = p.0.map(|v| f32::from(v) / 255.0);
        // La moyenne ternit : on redonne de la saturation.
        let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        grid[y as usize][x as usize] = c.map(|v| (grey + (v - grey) * 1.55).clamp(0.0, 1.0));
    }
    let mut bins = [0f32; 24];
    let probe = image::imageops::resize(img, 40, 40, FilterType::Triangle);
    for p in probe.pixels() {
        let (h, s, l) = to_hsl(p.0.map(|v| f32::from(v) / 255.0));
        // Les tons très sombres ou très clairs ne disent rien de la teinte.
        let weight = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if weight > 0.12 {
            bins[(h / 15.0) as usize % 24] += weight;
        }
    }
    let near = |i: usize| bins[i] + 0.5 * (bins[(i + 23) % 24] + bins[(i + 1) % 24]);
    let best = (0..24).max_by(|&a, &b| near(a).total_cmp(&near(b))).unwrap_or(0);
    let (accent, accent2) = if near(best) < 12.0 {
        // Pochette en noir et blanc : un accent clair et neutre.
        (Color32::from_rgb(0xf0, 0xe9, 0xdf), Color32::from_rgb(0xb9, 0xb2, 0xab))
    } else {
        let far = |i: usize| {
            let d = i.abs_diff(best);
            d.min(24 - d) >= 3
        };
        let second = (0..24).filter(|&i| far(i)).max_by(|&a, &b| near(a).total_cmp(&near(b)));
        let hue = |i: usize| i as f32 * 15.0 + 7.5;
        // Une teinte opposée donnerait un dégradé gris en son milieu : on s'en
        // rapproche sans aller jusqu'au bout.
        let turn = match second.filter(|&i| near(i) > near(best) * 0.12) {
            Some(i) => ((hue(i) - hue(best) + 540.0).rem_euclid(360.0) - 180.0).clamp(-28.0, 28.0),
            None => 20.0,
        };
        let other = hue(best) + turn;
        (hsl(hue(best), 0.62, 0.7), hsl(other, 0.58, 0.72))
    };
    Colors { grid, accent, accent2 }
}

fn cache_file(url: &str) -> Option<PathBuf> {
    let id = url.rsplit('/').next()?;
    let ok = id.len() >= 16 && id.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then(|| config::cache_dir().join("covers").join(id))
}

fn load(url: &str) -> anyhow::Result<(ColorImage, Colors)> {
    #[cfg(feature = "demo")]
    if let Some(name) = url.strip_prefix("demo:") {
        let img = crate::demo::cover(name);
        let c = analyse(&img);
        let size = [img.width() as usize, img.height() as usize];
        return Ok((ColorImage::from_rgb(size, &img), c));
    }
    let file = cache_file(url);
    let data = match file.as_ref().and_then(|f| std::fs::read(f).ok()) {
        Some(d) => d,
        None => {
            let d = crate::net::get_bytes(url)?;
            if let Some(f) = &file {
                let _ = f.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(f, &d);
            }
            d
        }
    };
    let img = image::load_from_memory(&data)
        .inspect_err(|_| {
            // Fichier tronqué : on le retéléchargera.
            let _ = file.as_ref().map(std::fs::remove_file);
        })?
        .to_rgb8();
    let img = if img.width() > 640 { image::imageops::thumbnail(&img, 640, 640) } else { img };
    let colors = analyse(&img);
    Ok((ColorImage::from_rgb([img.width() as usize, img.height() as usize], &img), colors))
}

/// Garde 80 Mo de pochettes au plus, les plus anciennes partent d'abord.
fn prune_disk() {
    let Ok(dir) = std::fs::read_dir(config::cache_dir().join("covers")) else { return };
    let mut files: Vec<_> = dir
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= 80 << 20 {
            break;
        }
        total -= len;
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_hue_is_found() {
        let img = RgbImage::from_fn(64, 64, |x, _| {
            if x < 40 { image::Rgb([200, 30, 40]) } else { image::Rgb([190, 150, 20]) }
        });
        let c = analyse(&img);
        assert!(c.accent.r() > 200 && c.accent.b() < 170, "{:?}", c.accent);
        assert!(c.accent2.g() > c.accent.g() + 15, "{:?}", c.accent2);
    }

    #[test]
    fn grey_covers_get_a_neutral_accent() {
        let c = analyse(&RgbImage::from_fn(32, 32, |x, _| image::Rgb([(x * 8) as u8; 3])));
        assert!(c.accent.r().abs_diff(c.accent.b()) < 30);
    }

    #[test]
    fn hsl_round_trip() {
        let c = hsl(210.0, 0.8, 0.5);
        let (h, s, l) = to_hsl([c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0));
        assert!((h - 210.0).abs() < 1.5 && (s - 0.8).abs() < 0.02 && (l - 0.5).abs() < 0.02);
    }
}
