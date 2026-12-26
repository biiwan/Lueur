//! Sortie audio : tampon court, égaliseur 10 bandes, volume et conversion de
//! fréquence. Pause, volume et égaliseur agissent dans le flux de la carte son,
//! donc sans le délai du tampon de décodage.

use librespot_playback::{
    audio_backend::{Sink, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
};
use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait},
};
use std::{
    collections::VecDeque,
    f64::consts::PI,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub const BANDS: usize = 10;
pub const FREQS: [f32; BANDS] = [31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.];
const RATE: f64 = 44_100.0;
const CHUNK: usize = 256;
/// Un quart de seconde stéréo.
const BUFFER: usize = 22_050;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    /// Filtre « peaking » (formules RBJ), une octave de large.
    fn peak(freq: f64, db: f64) -> Self {
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * freq / RATE;
        let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
        let a0 = 1.0 + alpha / a;
        Self {
            b: [(1.0 + alpha * a) / a0, -2.0 * w.cos() / a0, (1.0 - alpha * a) / a0],
            a: [-2.0 * w.cos() / a0, (1.0 - alpha / a) / a0],
        }
    }

    fn gain_db(&self, freq: f64) -> f64 {
        let w = 2.0 * PI * freq / RATE;
        let mag = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re * re + im * im
        };
        10.0 * (mag(self.b[0], self.b[1], self.b[2]) / mag(1.0, self.a[0], self.a[1])).log10()
    }
}

/// Courbe réelle de l'égaliseur, en dB, à une fréquence donnée.
pub fn response_db(gains: &[f32; BANDS], freq: f32) -> f32 {
    FREQS
        .iter()
        .zip(gains)
        .filter(|(_, g)| g.abs() > 0.01)
        .map(|(f, g)| Biquad::peak(f64::from(*f), f64::from(*g)).gain_db(f64::from(freq)))
        .sum::<f64>() as f32
}

struct Eq {
    filters: Vec<Biquad>,
    state: Vec<[[f64; 2]; 2]>,
    preamp: f64,
}

impl Eq {
    fn new(gains: Option<[f32; BANDS]>) -> Self {
        let gains = gains.unwrap_or([0.0; BANDS]);
        let filters: Vec<_> = FREQS
            .iter()
            .zip(&gains)
            .filter(|(_, g)| g.abs() > 0.01)
            .map(|(f, g)| Biquad::peak(f64::from(*f), f64::from(*g)))
            .collect();
        // Baisse le niveau d'autant que le pic de la courbe, pour ne jamais saturer.
        let peak = (0..=120)
            .map(|i| response_db(&gains, 20.0 * 1000f32.powf(i as f32 / 120.0)))
            .fold(0.0f32, f32::max);
        Self {
            state: vec![[[0.0; 2]; 2]; filters.len()],
            filters,
            preamp: 10f64.powf(-f64::from(peak) / 20.0),
        }
    }

    fn run(&mut self, frame: &mut [f32]) {
        if self.filters.is_empty() {
            return;
        }
        for (ch, s) in frame.iter_mut().enumerate() {
            let mut x = f64::from(*s) * self.preamp;
            for (f, st) in self.filters.iter().zip(&mut self.state) {
                let z = &mut st[ch];
                let y = f.b[0] * x + z[0];
                z[0] = f.b[1] * x - f.a[0] * y + z[1];
                z[1] = f.b[2] * x - f.a[1] * y;
                x = y;
            }
            *s = x as f32;
        }
    }
}

const TAPS: usize = 32;
const PHASES: usize = 256;

/// Rééchantillonnage par sinus cardinal fenêtré (la plupart des cartes son sous
/// Windows tournent à 48 kHz, Spotify diffuse en 44,1 kHz).
struct Resampler {
    table: Vec<[f32; TAPS]>,
    hist: VecDeque<[f32; 2]>,
    pos: f64,
    step: f64,
}

impl Resampler {
    fn new(out_rate: f64) -> Option<Self> {
        if (out_rate - RATE).abs() < 0.5 {
            return None;
        }
        let cutoff = (out_rate / RATE).min(1.0) * 0.95;
        let half = TAPS as f64 / 2.0;
        let table = (0..=PHASES)
            .map(|p| {
                let frac = p as f64 / PHASES as f64;
                let mut row = [0f64; TAPS];
                for (i, v) in row.iter_mut().enumerate() {
                    let x = i as f64 - (half - 1.0) - frac;
                    let sinc = if x.abs() < 1e-9 { cutoff } else { (PI * x * cutoff).sin() / (PI * x) };
                    let t = (x / half).clamp(-1.0, 1.0);
                    let win = 0.42 + 0.5 * (PI * t).cos() + 0.08 * (2.0 * PI * t).cos();
                    *v = sinc * win;
                }
                let sum: f64 = row.iter().sum();
                row.map(|v| (v / sum) as f32)
            })
            .collect();
        Some(Self {
            table,
            hist: std::iter::repeat_n([0.0; 2], TAPS - 1).collect(),
            pos: 0.0,
            step: RATE / out_rate,
        })
    }

    fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.hist.extend(input.chunks_exact(2).map(|f| [f[0], f[1]]));
        let hist = self.hist.make_contiguous();
        let mut base = self.pos as usize;
        while base + TAPS <= hist.len() {
            let ph = (self.pos - base as f64) * PHASES as f64;
            let (i, f) = (ph as usize, ph.fract() as f32);
            let (a, b) = (&self.table[i], &self.table[i + 1]);
            let mut acc = [0f32; 2];
            for (k, h) in hist[base..base + TAPS].iter().enumerate() {
                let c = a[k] + (b[k] - a[k]) * f;
                acc[0] += h[0] * c;
                acc[1] += h[1] * c;
            }
            out.extend_from_slice(&acc);
            self.pos += self.step;
            base = self.pos as usize;
        }
        let drop = base.min(self.hist.len());
        self.hist.drain(..drop);
        self.pos -= drop as f64;
    }
}

/// Réglages et tampon partagés entre le moteur, le décodeur et la carte son.
pub struct Output {
    buf: Mutex<VecDeque<f32>>,
    paused: AtomicBool,
    failed: AtomicBool,
    no_device: AtomicBool,
    volume: AtomicU32,
    /// Fondu en cours, entre 0 et 1.
    fade: AtomicU32,
    eq: Mutex<Option<[f32; BANDS]>>,
    eq_version: AtomicU32,
}

impl Output {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            buf: Mutex::default(),
            paused: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            no_device: AtomicBool::new(false),
            volume: AtomicU32::new(0f32.to_bits()),
            fade: AtomicU32::new(1f32.to_bits()),
            eq: Mutex::new(None),
            eq_version: AtomicU32::new(0),
        })
    }

    pub fn set_volume(&self, v: f32) {
        self.volume.store((v * v).to_bits(), Relaxed);
    }

    pub fn set_fade(&self, v: f32) {
        self.fade.store(v.to_bits(), Relaxed);
    }

    pub fn fade(&self) -> f32 {
        f32::from_bits(self.fade.load(Relaxed))
    }

    pub fn set_eq(&self, gains: Option<[f32; BANDS]>) {
        let mut eq = lock(&self.eq);
        if *eq != gains {
            *eq = gains;
            self.eq_version.fetch_add(1, Relaxed);
        }
    }

    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Relaxed);
    }

    pub fn no_device(&self) -> bool {
        self.no_device.load(Relaxed)
    }

    /// Jette ce qui attend : on change de morceau ou de position.
    pub fn flush(&self) {
        lock(&self.buf).clear();
    }

    /// Avance du décodeur sur ce qu'on entend vraiment.
    pub fn latency_ms(&self) -> u32 {
        (lock(&self.buf).len() as u64 * 1000 / 88_200) as u32
    }
}

/// Ce que la carte son lit en continu.
struct Stream {
    out: Arc<Output>,
    eq: Eq,
    eq_version: u32,
    gain: f32,
    resampler: Option<Resampler>,
    rate: u32,
    input: Vec<f32>,
    block: Vec<f32>,
    at: usize,
}

impl Stream {
    fn new(out: Arc<Output>, rate: u32) -> Self {
        let eq_version = out.eq_version.load(Relaxed);
        let eq = Eq::new(*lock(&out.eq));
        Self {
            out,
            eq,
            eq_version,
            gain: 0.0,
            resampler: Resampler::new(f64::from(rate)),
            rate,
            input: Vec::with_capacity(CHUNK * 2),
            block: Vec::with_capacity(CHUNK * 4),
            at: 0,
        }
    }

    fn refill(&mut self) {
        let version = self.out.eq_version.load(Relaxed);
        if version != self.eq_version {
            self.eq_version = version;
            self.eq = Eq::new(*lock(&self.out.eq));
        }
        let paused = self.out.paused.load(Relaxed);
        let target =
            if paused { 0.0 } else { f32::from_bits(self.out.volume.load(Relaxed)) * self.out.fade() };

        self.input.clear();
        // En pause on finit le fondu, puis on garde le reste pour la reprise.
        if !paused || self.gain > 0.0 {
            let mut buf = lock(&self.out.buf);
            let n = buf.len().min(CHUNK * 2) & !1;
            self.input.extend(buf.drain(..n));
        }
        self.input.resize(CHUNK * 2, 0.0);

        let step = (target - self.gain) / CHUNK as f32;
        for frame in self.input.chunks_exact_mut(2) {
            self.eq.run(frame);
            self.gain += step;
            for s in frame {
                *s = (*s * self.gain).clamp(-1.0, 1.0);
            }
        }
        self.gain = target;

        self.block.clear();
        self.at = 0;
        match &mut self.resampler {
            Some(r) => r.run(&self.input, &mut self.block),
            None => self.block.extend_from_slice(&self.input),
        }
    }
}

impl Iterator for Stream {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        while self.at >= self.block.len() {
            self.refill();
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl rodio::Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        2
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Côté décodeur. Rouvre la sortie si le périphérique par défaut change ou
/// disparaît (casque débranché, enceinte Bluetooth…).
pub struct DeviceSink {
    out: Arc<Output>,
    stream: Option<rodio::OutputStream>,
    device: String,
    checked: Instant,
}

fn default_name() -> String {
    cpal::default_host().default_output_device().and_then(|d| d.name().ok()).unwrap_or_default()
}

impl DeviceSink {
    pub fn new(out: Arc<Output>) -> Self {
        Self { out, stream: None, device: String::new(), checked: Instant::now() }
    }

    fn open(&mut self) {
        self.try_open();
        self.out.no_device.store(self.stream.is_none(), Relaxed);
    }

    fn try_open(&mut self) {
        self.stream = None;
        self.checked = Instant::now();
        self.out.failed.store(false, Relaxed);
        let Some(device) = cpal::default_host().default_output_device() else {
            log::warn!("aucune sortie audio");
            return;
        };
        self.device = device.name().unwrap_or_default();
        let flag = self.out.clone();
        let result = rodio::OutputStreamBuilder::from_device(device).and_then(|b| {
            b.with_error_callback(move |e| {
                log::warn!("sortie audio : {e}");
                flag.failed.store(true, Relaxed);
            })
            .open_stream()
        });
        match result {
            Ok(mut s) => {
                s.log_on_drop(false);
                let rate = s.config().sample_rate();
                log::info!("sortie audio « {} » à {rate} Hz", self.device);
                s.mixer().add(Stream::new(self.out.clone(), rate));
                self.stream = Some(s);
            }
            Err(e) => log::warn!("ouverture de la sortie audio impossible : {e}"),
        }
    }

    fn check(&mut self) {
        let broken = self.stream.is_none() || self.out.failed.load(Relaxed);
        let every = if broken { Duration::from_millis(500) } else { Duration::from_secs(3) };
        if self.checked.elapsed() < every {
            return;
        }
        self.checked = Instant::now();
        if broken || default_name() != self.device {
            self.open();
        }
    }
}

impl Sink for DeviceSink {
    fn start(&mut self) -> SinkResult<()> {
        if self.stream.is_none() || self.out.failed.load(Relaxed) || default_name() != self.device {
            self.open();
        }
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, _: &mut Converter) -> SinkResult<()> {
        if let Ok(samples) = packet.samples() {
            lock(&self.out.buf).extend(samples.iter().map(|s| *s as f32));
        }
        self.check();
        // Ne bloque jamais en pause : le décodeur doit pouvoir lire ses ordres.
        while lock(&self.out.buf).len() > BUFFER && !self.out.paused.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
            self.check();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f64, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let s = (2.0 * PI * freq * i as f64 / RATE).sin() as f32 * 0.25;
                [s, s]
            })
            .collect()
    }
    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn band_gain_is_what_the_slider_says() {
        let mut g = [0.0; BANDS];
        g[5] = 6.0;
        assert!((response_db(&g, 1000.0) - 6.0).abs() < 0.05);
        assert!(response_db(&g, 60.0).abs() < 0.2);
    }

    #[test]
    fn eq_matches_its_curve_and_never_boosts_past_full_scale() {
        let mut g = [0.0; BANDS];
        g[1] = 12.0;
        g[2] = 12.0;
        let mut eq = Eq::new(Some(g));
        let mut s = tone(1000.0, 44_100);
        let before = rms(&s);
        for f in s.chunks_exact_mut(2) {
            eq.run(f);
        }
        let got = 20.0 * (rms(&s[20_000..]) / before).log10();
        let want = response_db(&g, 1000.0) + 20.0 * eq.preamp.log10() as f32;
        assert!((got - want).abs() < 0.1, "{got} vs {want}");
        for i in 0..200 {
            let f = 20.0 * 1000f32.powf(i as f32 / 200.0);
            assert!(response_db(&g, f) + 20.0 * eq.preamp.log10() as f32 <= 0.05);
        }
    }

    #[test]
    fn resampler_keeps_pitch_level_and_length() {
        for rate in [48_000.0, 96_000.0, 32_000.0] {
            let mut r = Resampler::new(rate).unwrap();
            let mut out = vec![];
            for c in tone(1000.0, 44_100).chunks(512) {
                r.run(c, &mut out);
            }
            let left: Vec<f32> = out.iter().step_by(2).copied().collect();
            assert!((left.len() as f64 - rate).abs() < 60.0, "{} à {rate}", left.len());
            assert!((rms(&left[200..]) - 0.25 / 2f32.sqrt()).abs() < 0.002);
            // Sans l'amorce du filtre, où le signal naît du silence.
            let steady = &left[200..];
            let crossings = steady.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
            let want = 1000.0 * steady.len() as f64 / rate;
            assert!((crossings - want).abs() <= 1.5, "{crossings} au lieu de {want}");
        }
        assert!(Resampler::new(44_100.0).is_none());
    }

    #[test]
    fn pause_is_silent_and_keeps_the_rest() {
        let out = Output::new();
        out.set_volume(1.0);
        lock(&out.buf).extend(tone(440.0, 4000));
        let mut s = Stream::new(out.clone(), 44_100);
        let played: Vec<f32> = s.by_ref().take(1024).collect();
        assert!(rms(&played) > 0.05);
        out.set_paused(true);
        let _fade: Vec<f32> = s.by_ref().take(512).collect();
        let left = lock(&out.buf).len();
        assert!(s.by_ref().take(4096).all(|x| x == 0.0));
        assert_eq!(lock(&out.buf).len(), left);
        out.set_paused(false);
        assert!(rms(&s.take(1024).collect::<Vec<_>>()) > 0.05);
    }
}
