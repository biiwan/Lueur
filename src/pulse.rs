//! Le battement du logo. Lueur écoute le son qui sort du PC, car Soloist joue
//! de son côté, et n'en garde que deux nombres : la frappe des basses et le
//! niveau général. Aucun son n'est enregistré ni envoyé.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::Thread,
};

/// Tout entre 0 et 1 ; zéro au repos.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Beat {
    pub kick: f32,
    pub level: f32,
}

#[derive(Default)]
struct Shared {
    on: AtomicBool,
    kick: AtomicU32,
    level: AtomicU32,
}

impl Shared {
    fn put(&self, b: Beat) {
        self.kick.store(b.kick.to_bits(), Relaxed);
        self.level.store(b.level.to_bits(), Relaxed);
    }
}

#[derive(Default)]
pub struct Pulse {
    shared: Arc<Shared>,
    /// Créé au premier morceau.
    thread: Option<Thread>,
}

impl Pulse {
    /// À appeler à chaque image : n'écoute que quand c'est utile.
    pub fn listen(&mut self, on: bool) {
        if self.shared.on.swap(on, Relaxed) == on || !on {
            return;
        }
        match &self.thread {
            Some(t) => t.unpark(),
            None => {
                let s = self.shared.clone();
                self.thread = Some(std::thread::spawn(move || run(&s)).thread().clone());
            }
        }
    }

    pub fn get(&self) -> Beat {
        let f = |a: &AtomicU32| f32::from_bits(a.load(Relaxed));
        if !self.shared.on.load(Relaxed) {
            return Beat::default();
        }
        Beat { kick: f(&self.shared.kick), level: f(&self.shared.level) }
    }
}

/// La démo n'a pas de son : un tempo régulier la remplace.
#[cfg(feature = "demo")]
fn run(s: &Shared) {
    let start = std::time::Instant::now();
    loop {
        let t = start.elapsed().as_secs_f32() * 1.7;
        let kick = (-(t.fract()) * 5.0).exp();
        s.put(Beat { kick, level: 0.55 + 0.3 * (t * 0.9).sin() });
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(all(not(feature = "demo"), not(windows)))]
fn run(s: &Shared) {
    s.put(Beat::default());
}

#[cfg(all(not(feature = "demo"), windows))]
fn run(s: &Arc<Shared>) {
    use std::time::Duration;
    loop {
        if !s.on.load(Relaxed) {
            s.put(Beat::default());
            std::thread::park();
            continue;
        }
        let quiet = Arc::new(AtomicU32::new(0));
        let stream = match open(s, &quiet) {
            Ok(x) => x,
            Err(e) => {
                log::warn!("battement du logo : {e}");
                std::thread::sleep(Duration::from_secs(20));
                continue;
            }
        };
        // Rien depuis trois secondes alors que ça joue : la sortie audio a sans
        // doute changé, on se branche sur la nouvelle.
        while s.on.load(Relaxed) && quiet.fetch_add(1, Relaxed) < 30 {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(stream);
        s.put(Beat::default());
    }
}

/// Ouvre la sortie du PC en écoute (« loopback » de Windows).
#[cfg(all(not(feature = "demo"), windows))]
fn open(s: &Arc<Shared>, quiet: &Arc<AtomicU32>) -> anyhow::Result<rodio::cpal::Stream> {
    use anyhow::Context as _;
    use rodio::cpal::{
        self, SampleFormat,
        traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _},
    };
    let device = cpal::default_host().default_output_device().context("aucune sortie audio")?;
    let format = device.default_output_config()?;
    anyhow::ensure!(format.sample_format() == SampleFormat::F32, "format {}", format.sample_format());
    let mut ear = Ear::new(format.sample_rate().0, format.channels());
    let (s, quiet) = (s.clone(), quiet.clone());
    let stream = device.build_input_stream(
        &format.into(),
        move |data: &[f32], _: &_| {
            if let Some(b) = ear.hear(data) {
                if b.level > 0.0 {
                    quiet.store(0, Relaxed);
                }
                s.put(b);
            }
        },
        |e| log::warn!("battement du logo : {e}"),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

/// Repère les frappes de basse par tranches de 10 ms, quel que soit le volume.
#[cfg_attr(any(feature = "demo", not(windows)), allow(dead_code))]
struct Ear {
    channels: usize,
    hop: usize,
    /// Coefficient du passe-bas, vers 140 Hz.
    k: f32,
    low: [f32; 2],
    sum: [f32; 2],
    n: usize,
    slow: f32,
    peak: [f32; 2],
    out: Beat,
}

#[cfg_attr(any(feature = "demo", not(windows)), allow(dead_code))]
impl Ear {
    fn new(rate: u32, channels: u16) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            hop: (rate / 100).max(1) as usize,
            k: 1.0 - (-std::f32::consts::TAU * 140.0 / rate as f32).exp(),
            low: [0.0; 2],
            sum: [0.0; 2],
            n: 0,
            slow: 0.0,
            peak: [0.0; 2],
            out: Beat::default(),
        }
    }

    fn hear(&mut self, data: &[f32]) -> Option<Beat> {
        let mut got = None;
        for frame in data.chunks_exact(self.channels) {
            let x = frame.iter().sum::<f32>() / self.channels as f32;
            self.low[0] += (x - self.low[0]) * self.k;
            self.low[1] += (self.low[0] - self.low[1]) * self.k;
            self.sum[0] += self.low[1] * self.low[1];
            self.sum[1] += x * x;
            self.n += 1;
            if self.n == self.hop {
                got = Some(self.step());
            }
        }
        got
    }

    fn step(&mut self) -> Beat {
        let [bass, full] = self.sum.map(|s| (s / self.hop as f32).sqrt());
        (self.sum, self.n) = ([0.0; 2], 0);
        if full < 1e-5 {
            self.out = Beat { kick: self.out.kick * 0.9, level: 0.0 };
            return self.out;
        }
        // Les maximums récents servent d'échelle : le volume ne compte pas.
        self.peak[0] = bass.max(self.peak[0] * 0.9985);
        self.peak[1] = full.max(self.peak[1] * 0.9985);
        // Une frappe dépasse nettement la basse moyenne de la dernière demi-seconde.
        let hit = ((bass - self.slow * 1.15) / (self.peak[0] * 0.55)).clamp(0.0, 1.0);
        self.slow += (bass - self.slow) * 0.03;
        self.out.kick = hit.max(self.out.kick * 0.9);
        self.out.level += (full / self.peak[1] - self.out.level) * 0.2;
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux frappes par seconde sur un fond aigu, à un volume donné.
    fn track(gain: f32) -> Vec<f32> {
        (0..48_000 * 6)
            .flat_map(|i| {
                let t = i as f32 / 48_000.0;
                let since = t % 0.5;
                let kick = (std::f32::consts::TAU * 60.0 * t).sin() * (-since * 14.0).exp();
                let hat = (std::f32::consts::TAU * 5000.0 * t).sin() * 0.12;
                [(kick + hat) * gain; 2]
            })
            .collect()
    }

    fn beats(gain: f32) -> usize {
        let mut ear = Ear::new(48_000, 2);
        let out: Vec<_> = track(gain).chunks(960).filter_map(|c| ear.hear(c)).collect();
        // Montées au-dessus de la moitié, après une seconde de mise en route.
        out[100..].windows(2).filter(|w| w[0].kick < 0.5 && w[1].kick >= 0.5).count()
    }

    #[test]
    fn follows_the_kick_at_any_volume() {
        for gain in [0.9, 0.05, 0.005] {
            assert!((9..=11).contains(&beats(gain)), "{gain} : {}", beats(gain));
        }
    }

    #[test]
    fn silence_and_steady_tones_do_not_beat() {
        let mut ear = Ear::new(48_000, 2);
        assert_eq!(ear.hear(&[0.0; 9600]), Some(Beat::default()));
        let tone: Vec<f32> = (0..96_000 * 3).map(|i| (i as f32 * 0.004).sin() * 0.4).collect();
        let last = ear.hear(&tone).unwrap();
        assert!(last.kick < 0.15, "{last:?}");
    }
}
