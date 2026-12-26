//! Paroles animées. Les lettres sont dessinées en lumière additive, ce qui
//! permet le balayage doux dans un mot, le flou des lignes éloignées et un
//! mouvement au dixième de pixel, que le texte normal d'egui ne permet pas.

use super::theme::{heavy, p};
use crate::{
    config::LyricAnim,
    lyrics::{Lyrics, Word},
};
use egui::{Color32, CursorIcon, Galley, Mesh, Pos2, Rect, Sense, Shape, Ui, Vec2, pos2, vec2};
use std::{sync::Arc, time::Instant};

/// Silence à partir duquel les trois points apparaissent.
const PAUSE_MS: u32 = 4500;

struct Unit {
    text: String,
    x: f32,
    row: usize,
    start: f32,
    end: f32,
}

struct Row {
    start: f32,
    end: f32,
    units: Vec<Unit>,
    height: f32,
    /// Interlude : trois points au lieu de mots.
    dots: bool,
    timed: bool,
    // Animation.
    y: f32,
    vel: f32,
    target: f32,
    wait: f32,
    glow: f32,
    open: f32,
    blur: f32,
    /// Présence, quand le style ne montre que quelques lignes.
    seen: f32,
}

#[derive(PartialEq, Clone)]
struct Key {
    uri: String,
    width: u32,
    size: u32,
    estimate: bool,
    center: bool,
    scale: u32,
}

/// Mise en scène des lignes, choisie par chaque style d'affichage.
#[derive(Clone, Copy)]
pub struct Look {
    /// Taille du texte, sinon déduite de la largeur.
    pub size: Option<f32>,
    /// Bloc fixe et centré : les lignes chantées restent allumées.
    pub pinned: bool,
    pub center: bool,
    /// Hauteur de la ligne chantée, en part de la vue ; `None` : au milieu.
    pub anchor: Option<f32>,
    /// Nombre de lignes montrées avant et après celle qui est chantée.
    pub window: Option<(usize, usize)>,
    pub anim: LyricAnim,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            size: None,
            pinned: false,
            center: false,
            anchor: Some(0.34),
            window: None,
            anim: LyricAnim::Sweep,
        }
    }
}

#[derive(Default)]
pub struct Karaoke {
    key: Option<Key>,
    rows: Vec<Row>,
    focus: usize,
    scroll: f32,
    /// Les paroles ne répondent pas à la souris, par exemple sous la barre de lecture.
    pub covered: bool,
    pub look: Look,
    touched: Option<Instant>,
    last: Option<Instant>,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

/// Coupe entre les caractères là où l'écriture n'a pas d'espaces.
fn split_cjk(words: Vec<Word>) -> Vec<Word> {
    let mut out = vec![];
    for w in words {
        let n = w.text.chars().count() as u32;
        if n < 2 || !w.text.chars().any(is_cjk) {
            out.push(w);
            continue;
        }
        let span = w.end - w.start;
        for (i, c) in w.text.chars().enumerate() {
            let i = i as u32;
            let (start, end) = (w.start + span * i / n, w.start + span * (i + 1) / n);
            out.push(Word { text: c.to_string(), start, end });
        }
    }
    out
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Karaoke {
    fn build(&mut self, ui: &Ui, key: Key, lyrics: &Lyrics, size: f32, width: f32) {
        let row_h = size * 1.22;
        let gap = size * 0.72;
        let mut rows: Vec<Row> = vec![];
        let blank = |start: u32, end: u32| Row {
            start: start as f32,
            end: end as f32,
            units: vec![],
            height: 0.0,
            dots: false,
            timed: false,
            y: 0.0,
            vel: 0.0,
            target: f32::NAN,
            wait: 0.0,
            glow: 0.0,
            open: 1.0,
            blur: 0.0,
            seen: 1.0,
        };
        let dots =
            |start: u32, end: u32| Row { dots: true, height: row_h + gap, open: 0.0, ..blank(start, end) };
        let mut sung_until = 0;
        for l in &lyrics.lines {
            if l.start > sung_until + PAUSE_MS {
                rows.push(dots(sung_until, l.start.saturating_sub(150)));
            }
            sung_until = sung_until.max(l.end);
            let timed = !l.words.is_empty() || key.estimate;
            let words = if !l.words.is_empty() {
                l.words.clone()
            } else if key.estimate {
                l.estimated_words()
            } else {
                let whole = |t: &str| Word { text: t.into(), start: l.start, end: l.start + 1 };
                l.text.split_inclusive(' ').map(whole).collect()
            };
            let words = split_cjk(words);
            let mut row = Row { timed, ..blank(l.start, l.end) };
            let (mut x, mut line) = (0.0, 0);
            let mut ends = vec![0.0f32];
            let mut i = 0;
            while i < words.len() {
                // Un mot peut être coupé en syllabes : on ne passe à la ligne qu'entre deux mots.
                let mut j = i;
                while j + 1 < words.len()
                    && !words[j].text.ends_with(char::is_whitespace)
                    && !words[j].text.ends_with(is_cjk)
                {
                    j += 1;
                }
                let sizes: Vec<f32> =
                    words[i..=j].iter().map(|w| layout(ui, &w.text, size).size().x).collect();
                let last = words[j].text.trim_end();
                let visible = sizes[..sizes.len() - 1].iter().sum::<f32>() + layout(ui, last, size).size().x;
                if x > 0.0 && x + visible > width {
                    x = 0.0;
                    line += 1;
                    ends.push(0.0);
                }
                ends[line] = x + visible;
                for (w, dx) in words[i..=j].iter().zip(sizes) {
                    let (start, end) = (w.start as f32, w.end as f32);
                    row.units.push(Unit { text: w.text.clone(), x, row: line, start, end });
                    x += dx;
                }
                i = j + 1;
            }
            if key.center {
                for u in &mut row.units {
                    u.x += ((width - ends[u.row]) / 2.0).max(0.0);
                }
            }
            row.height = (line + 1) as f32 * row_h + gap;
            rows.push(row);
        }
        self.rows = rows;
        self.key = Some(key);
        self.scroll = 0.0;
        self.touched = None;
        self.last = None;
    }

    fn started(&self, t: f32) -> Option<usize> {
        self.rows.iter().rposition(|r| r.start <= t)
    }

    /// Dessine la scène et renvoie l'instant demandé par un clic.
    #[expect(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        view: Rect,
        uri: &str,
        lyrics: &Lyrics,
        pos_ms: f32,
        rich: bool,
        estimate: bool,
    ) -> Option<u32> {
        let look = self.look;
        // Ces animations vivent du mot à mot : sans temps précis, on les estime.
        let estimate = estimate || matches!(look.anim, LyricAnim::Bounce | LyricAnim::Wave | LyricAnim::Type);
        let size = look.size.unwrap_or((view.width() / 15.5).clamp(24.0, 46.0).round());
        let width = view.width() - 24.0;
        let key = Key {
            uri: uri.into(),
            width: width as u32,
            size: size as u32,
            estimate,
            center: look.center,
            scale: (ui.ctx().pixels_per_point() * 100.0) as u32,
        };
        if self.key.as_ref() != Some(&key) {
            self.build(ui, key, lyrics, size, width);
        }
        let now = Instant::now();
        let fresh = self.last.is_none();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32()).min(0.05);
        self.last = Some(now);

        // Quelle ligne regarder.
        let started = self.started(pos_ms);
        let singing = |r: &Row| r.start <= pos_ms && pos_ms < r.end;
        let focus = self.rows.iter().position(singing).or(started).unwrap_or(0);
        let before = self.focus;
        self.focus = focus;

        // Molette : on suit la main, puis on revient au chant après trois secondes.
        let over = !self.covered && ui.rect_contains_pointer(view);
        let wheel = if over { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
        if wheel != 0.0 {
            self.scroll += wheel;
            self.touched = Some(now);
        }
        let browsing = self.touched.is_some_and(|t| t.elapsed().as_secs_f32() < 3.0);
        if !browsing {
            self.scroll *= (-dt * 7.0).exp();
        }

        // Place idéale de chaque ligne ; les interludes se déplient à leur tour.
        let mut top = 0.0;
        let mut ideal = Vec::with_capacity(self.rows.len());
        for r in &mut self.rows {
            if r.dots {
                let to = f32::from(u8::from(singing(r)));
                r.open += (to - r.open) * (1.0 - (-dt * 9.0).exp());
            }
            ideal.push(top);
            top += r.height * r.open;
        }
        let (anchor, at) = if look.pinned {
            (view.center().y - (top - size * 0.72) / 2.0, 0.0)
        } else {
            let own = self.rows.get(focus).map_or(0.0, |r| r.height * r.open);
            let middle = view.center().y - (own - size * 0.72) / 2.0;
            let y = look.anchor.map_or(middle, |a| view.top() + view.height() * a);
            (y, ideal.get(focus).copied().unwrap_or(0.0))
        };
        self.scroll = self.scroll.clamp(-(top - at).max(0.0), at);

        let far = focus.abs_diff(before) > 3;
        let settle = 1.0 - (-dt * 7.0).exp();
        // Rang de chaque ligne chantée, interludes à part.
        let mut rank = 0;
        let ranks: Vec<usize> = self
            .rows
            .iter()
            .map(|r| {
                rank += usize::from(!r.dots);
                rank
            })
            .collect();
        let here = ranks.get(focus).copied().unwrap_or(0);
        for (i, r) in self.rows.iter_mut().enumerate() {
            let near = |(before, after): (usize, usize)| {
                i == focus || (!r.dots && ranks[i] <= here + after && ranks[i] + before >= here && i != focus)
            };
            let seen = f32::from(u8::from(browsing || look.window.is_none_or(near)));
            r.seen += (seen - r.seen) * if fresh { 1.0 } else { settle };
            let target = anchor + ideal[i] - at;
            if fresh || r.target.is_nan() || far {
                r.wait = 0.0;
                if fresh || r.target.is_nan() {
                    r.y = target;
                    r.vel = 0.0;
                }
            } else if focus != before {
                // Les lignes partent l'une après l'autre, comme tirées par un fil.
                r.wait = (i as f32 - before as f32 + 1.0).clamp(0.0, 9.0) * 0.042;
            }
            if r.wait > 0.0 {
                r.wait -= dt;
            } else {
                r.target = target;
            }
            if r.target.is_nan() {
                r.target = target;
            }
            // Ressort légèrement souple, intégré par petits pas.
            for _ in 0..4 {
                let h = dt / 4.0;
                r.vel += (95.0 * (r.target - r.y) - 17.0 * r.vel) * h;
                r.y += r.vel * h;
            }
            let sung = started == Some(i) || (look.pinned && started.is_some_and(|s| i <= s));
            let on = singing(r) || (sung && !r.dots);
            r.glow += (f32::from(u8::from(on)) - r.glow) * settle;
            if fresh {
                r.glow = f32::from(u8::from(on));
            }
            let blur =
                if !rich || browsing || on { 0.0 } else { (0.35 + i.abs_diff(focus) as f32 * 0.8).min(4.0) };
            r.blur += (blur - r.blur) * settle;
        }

        let painter = ui.painter().with_clip_rect(view);
        let [tw, th] = ui.ctx().fonts(|f| f.font_image_resolution());
        let uv = vec2(1.0 / tw as f32, 1.0 / th as f32);
        let mut ink = Ink { mesh: Mesh::default(), uv, size, tint: [1.0; 3] };
        let accent = {
            // Assez clair pour rester lisible, même tiré d'une pochette sombre.
            let a = p().accent.lerp_to_gamma(Color32::WHITE, 0.25);
            [a.r(), a.g(), a.b()].map(|v| f32::from(v) / 255.0)
        };
        let mut caret = None;
        let mut seek = None;
        let left = view.left() + 12.0;
        for i in 0..self.rows.len() {
            let y = self.rows[i].y + self.scroll;
            let h = self.rows[i].height * self.rows[i].open;
            if y > view.bottom() + 20.0 || y + h < view.top() - 20.0 || h < 1.0 {
                continue;
            }
            let r = &self.rows[i];
            let mid = y + (r.height - size * 0.72) / 2.0;
            let edge = if look.window.is_some() && !browsing {
                r.seen
            } else {
                r.seen * smooth((mid - view.top()) / 90.0) * smooth((view.bottom() - mid) / 110.0)
            };
            if r.dots {
                let x = if look.center { view.center().x - size * 0.72 } else { left };
                ink.dots(pos2(x, y + size * 0.6), r, pos_ms, r.open * edge);
                continue;
            }
            if edge < 0.01 {
                continue;
            }
            let hit =
                Rect::from_min_size(pos2(view.left(), y - size * 0.3), vec2(view.width(), h)).intersect(view);
            let resp = ui.interact(hit, ui.scope_id().with(("ligne", i)), Sense::CLICK);
            let hovered = !self.covered && resp.hovered();
            if !self.covered && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                seek = Some(r.start as u32);
                self.touched = None;
            }
            let d = i.abs_diff(focus) as f32;
            let rest = if i < focus { 0.3 - 0.03 * d } else { 0.44 - 0.045 * d }.max(0.17);
            let rest = if hovered || browsing { rest.max(0.5) } else { rest };
            // À la machine, ce qui n'est pas encore tapé ne se voit presque pas.
            let typing = look.anim == LyricAnim::Type;
            let rest = if typing && i >= focus && !browsing { rest * 0.25 * (1.0 - r.glow) } else { rest };
            let scale = 0.965 + 0.035 * r.glow;
            let pivot = pos2(if look.center { view.center().x } else { left }, y + size * 0.6);
            let timed = r.timed && look.anim != LyricAnim::Plain;
            for u in &r.units {
                let g = layout(ui, &u.text, size);
                let pos = pos2(left + u.x, y + u.row as f32 * size * 1.22);
                let (since, held) = (pos_ms - u.start, (u.end - u.start).max(1.0));
                let p = if timed { (since / held).clamp(0.0, 1.0) } else { r.glow };
                let peak = rest + (1.0 - rest) * r.glow;
                let still = Place { pos, pivot, scale, warp: None };
                if !timed {
                    ink.blurred(&g, &still, r.blur, peak * edge);
                    continue;
                }
                // Le mot chanté se soulève un peu et retombe avec sa ligne.
                let lift = smooth(p) * r.glow * size * 0.055;
                let raised = Place { pos: pos - vec2(0.0, lift), ..still };
                match look.anim {
                    LyricAnim::Bounce => {
                        // Chaque mot saute à son tour, puis se pose.
                        let t = since.max(0.0) / 1000.0;
                        let hop = (-t * 5.5).exp() * (t * 14.0).sin() * r.glow;
                        let middle = vec2(g.size().x / 2.0, size * 0.75);
                        let warp = |v: Vec2, _: f32| {
                            middle + (v - middle) * (1.0 + 0.24 * hop) - vec2(0.0, size * 0.2 * hop.max(0.0))
                        };
                        let place = Place { warp: Some(&warp), ..still };
                        let on = smooth(t / 0.09);
                        let blur = if on > 0.0 { 0.0 } else { r.blur };
                        ink.blurred(&g, &place, blur, (rest + (peak - rest) * on) * edge);
                    }
                    LyricAnim::Wave => {
                        // Une bosse parcourt les lettres avec la voix et déborde sur les voisines.
                        let at = g.size().x * since / held;
                        let force = size * 0.2 * r.glow;
                        let warp = |v: Vec2, cx: f32| {
                            let d = (cx - at) / (size * 0.75);
                            v - vec2(0.0, force * (-d * d).exp())
                        };
                        let place = Place { warp: Some(&warp), ..still };
                        if p > 0.0 && p < 1.0 {
                            ink.sweep(&g, &place, p, rest * edge, peak * edge);
                        } else {
                            let blur = if r.glow > 0.5 { 0.0 } else { r.blur };
                            ink.blurred(&g, &place, blur, if p <= 0.0 { rest } else { peak } * edge);
                        }
                    }
                    LyricAnim::Neon if p > 0.0 && r.glow > 0.02 => {
                        // Le tube s'allume en clignotant, puis brille à la couleur de la pochette.
                        let blink = if since < 160.0 && (since / 40.0) as i32 % 2 == 1 { 0.45 } else { 1.0 };
                        ink.tint = std::array::from_fn(|k| 1.0 + (accent[k] - 1.0) * r.glow);
                        ink.sweep(&g, &still, p, rest * edge, peak * edge * blink);
                        if rich {
                            let halo = smooth(p * 3.0) * r.glow * edge * blink;
                            ink.blurred(&g, &still, size * 0.08, halo * 0.3);
                            ink.blurred(&g, &still, size * 0.24, halo * 0.45);
                        }
                        ink.tint = [1.0; 3];
                    }
                    LyricAnim::Type if i == focus && r.glow > 0.02 => {
                        let head = g.size().x * p;
                        ink.glyphs(
                            &g,
                            &still,
                            Vec2::ZERO,
                            |_, cx| if cx < head { peak * edge } else { rest * edge },
                        );
                        if p > 0.0 {
                            caret = Some((pos + vec2(typed(&g, head), 0.0), p));
                        }
                    }
                    _ if p > 0.0 && p < 1.0 => {
                        ink.sweep(&g, &raised, p, rest * edge, peak * edge);
                        if rich && held > 900.0 {
                            // Une note tenue rayonne.
                            let halo =
                                (p * std::f32::consts::PI).sin() * 0.3 * ((held - 900.0) / 900.0).min(1.0);
                            ink.blurred(&g, &raised, size * 0.17, halo * edge);
                        }
                    }
                    _ => ink.blurred(&g, &raised, r.blur, if p <= 0.0 { rest } else { peak } * edge),
                }
            }
        }
        if let Some((at, p)) = caret {
            // Le curseur reste plein pendant la frappe et clignote en attendant.
            if p < 1.0 || (pos_ms / 450.0) as i64 % 2 == 0 {
                let min = at + vec2(size * 0.05, size * 0.2);
                ink.bar(Rect::from_min_size(min, vec2(size * 0.07, size * 0.95)), accent);
            }
        }
        if !ink.mesh.is_empty() {
            painter.add(Shape::mesh(ink.mesh));
        }
        seek
    }

    /// Faux quand tout est immobile : inutile alors de redessiner.
    pub fn moving(&self) -> bool {
        self.scroll.abs() > 0.5
            || self.rows.iter().any(|r| {
                (r.y - r.target).abs() > 0.3
                    || r.vel.abs() > 1.0
                    || (r.glow > 0.01 && r.glow < 0.99)
                    || (r.seen > 0.01 && r.seen < 0.99)
                    || r.wait > 0.0
            })
    }
}

fn layout(ui: &Ui, text: &str, size: f32) -> Arc<Galley> {
    ui.painter().layout_no_wrap(text.to_string(), heavy(size), Color32::WHITE)
}

/// Déplace un point de lettre, connaissant le milieu de cette lettre.
type Warp<'a> = &'a dyn Fn(Vec2, f32) -> Vec2;

#[derive(Clone, Copy)]
struct Place<'a> {
    pos: Pos2,
    pivot: Pos2,
    scale: f32,
    warp: Option<Warp<'a>>,
}

/// Bord droit de la dernière lettre déjà tapée.
fn typed(g: &Galley, head: f32) -> f32 {
    let mut end = 0.0f32;
    for row in &g.rows {
        for quad in row.visuals.mesh.vertices.chunks(4) {
            let (mut min, mut max) = (f32::MAX, f32::MIN);
            for v in quad {
                (min, max) = (min.min(v.pos.x), max.max(v.pos.x));
            }
            if row.pos.x + (min + max) / 2.0 < head {
                end = end.max(row.pos.x + max);
            }
        }
    }
    end
}

struct Ink {
    mesh: Mesh,
    uv: Vec2,
    size: f32,
    /// Couleur de la lumière.
    tint: [f32; 3],
}

impl Ink {
    fn light(&self, v: f32) -> Color32 {
        let [r, g, b] = self.tint.map(|t| ((v * t).clamp(0.0, 1.0) * 255.0).round() as u8);
        Color32::from_rgb_additive(r, g, b)
    }

    fn bar(&mut self, r: Rect, tint: [f32; 3]) {
        self.tint = tint;
        let color = self.light(1.0);
        self.tint = [1.0; 3];
        self.mesh.add_colored_rect(r, color);
    }

    /// `level` : lumière d'un point, selon son abscisse et le milieu de sa lettre.
    fn glyphs(&mut self, g: &Galley, at: &Place, shift: Vec2, level: impl Fn(f32, f32) -> f32) {
        for row in &g.rows {
            let src = &row.visuals.mesh;
            let base = self.mesh.vertices.len() as u32;
            // Quatre points par lettre.
            for quad in src.vertices.chunks(4) {
                let cx = row.pos.x + quad.iter().map(|v| v.pos.x).sum::<f32>() / quad.len() as f32;
                for v in quad {
                    let flat = (row.pos + v.pos.to_vec2()).to_vec2();
                    let local = at.warp.map_or(flat, |w| w(flat, cx));
                    let pos = at.pivot + (at.pos + local - at.pivot) * at.scale + shift;
                    let color = self.light(level(flat.x, cx));
                    self.mesh.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: (v.uv.to_vec2() * self.uv).to_pos2(),
                        color,
                    });
                }
            }
            self.mesh.indices.extend(src.indices.iter().map(|i| i + base));
        }
    }

    /// La lumière avance dans le mot avec un bord doux.
    fn sweep(&mut self, g: &Galley, at: &Place, p: f32, low: f32, high: f32) {
        let soft = self.size * 0.45;
        let edge = -soft + (g.size().x + 2.0 * soft) * p;
        self.glyphs(g, at, Vec2::ZERO, |x, _| low + (high - low) * smooth((edge - x) / (2.0 * soft) + 0.5));
    }

    /// Flou : la même lettre, répartie sur un petit disque, chaque copie portant
    /// sa part de lumière.
    fn blurred(&mut self, g: &Galley, at: &Place, radius: f32, level: f32) {
        if level < 0.004 {
            return;
        }
        if radius < 0.35 {
            self.glyphs(g, at, Vec2::ZERO, |_, _| level);
            return;
        }
        // Un grand flou demande plus de copies, sinon elles se distinguent.
        let taps = if radius > 2.0 { (radius * 2.2).clamp(14.0, 48.0) as usize } else { 9 };
        // Arrondi réparti entre les copies, sinon les lignes faibles s'éteignent.
        let total = (level * 255.0).round() as usize;
        for k in 0..taps {
            let share = total / taps + usize::from(k < total % taps);
            if share == 0 {
                continue;
            }
            let r = radius * ((k as f32 + 0.5) / taps as f32).sqrt();
            let (sin, cos) = (k as f32 * 2.399_963).sin_cos();
            let v = share.min(255) as f32 / 255.0;
            self.glyphs(g, at, vec2(cos, sin) * r, |_, _| v);
        }
    }

    fn dots(&mut self, at: Pos2, r: &Row, t: f32, level: f32) {
        let p = ((t - r.start) / (r.end - r.start)).clamp(0.0, 1.0);
        let breath = 1.0 + 0.09 * (t / 1000.0 * 2.4).sin();
        // Dernier souffle avant la reprise du chant.
        let out = smooth((r.end - t) / 350.0);
        for k in 0..3 {
            let lit = smooth(p * 3.0 - k as f32);
            let c = at + vec2(self.size * (0.2 + 0.52 * k as f32), 0.0);
            let radius = self.size * 0.15 * breath * (0.6 + 0.4 * out);
            let color = self.light((0.25 + 0.75 * lit) * level * out);
            let base = self.mesh.vertices.len() as u32;
            let n = 24u32;
            let white = egui::epaint::WHITE_UV;
            self.mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: white, color });
            for ring in [(radius - 0.6, color), (radius + 0.6, Color32::TRANSPARENT)] {
                for i in 0..n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    let pos = c + vec2(a.cos(), a.sin()) * ring.0;
                    self.mesh.vertices.push(egui::epaint::Vertex { pos, uv: white, color: ring.1 });
                }
            }
            for i in 0..n {
                let (a, b) = (base + 1 + i, base + 1 + (i + 1) % n);
                self.mesh.indices.extend([base, a, b, a, a + n, b, b, a + n, b + n]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_is_split_and_keeps_its_timing() {
        let w = split_cjk(vec![
            Word { text: "夜の街".into(), start: 0, end: 300 },
            Word { text: "love ".into(), start: 300, end: 500 },
        ]);
        let got: Vec<_> = w.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
        assert_eq!(got, [("夜", 0, 100), ("の", 100, 200), ("街", 200, 300), ("love ", 300, 500)]);
    }
}
