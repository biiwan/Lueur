//! Les fondus. Un seul fil fait glisser le son, par pas de 10 ms : dans la sortie
//! de Lueur, et dans le mélangeur de Windows pour Soloist, qui joue de son côté.

use crate::audio::Output;
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

const STEP: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: f32,
    to: f32,
    start: Instant,
    len: Duration,
}

impl Ramp {
    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let x = if self.len.is_zero() { 1.0 } else { (t / self.len.as_secs_f32()).min(1.0) };
        self.from + (self.to - self.from) * x
    }
    fn done(&self, now: Instant) -> bool {
        now >= self.start + self.len
    }
}

/// Ordre : aller à `to` en `len`, après `wait`.
struct Order {
    to: f32,
    wait: Duration,
    len: Duration,
}

pub struct Fader {
    tx: Sender<Order>,
    target: f32,
}

impl Fader {
    /// `fallback` reçoit le niveau quand le mélangeur de Windows n'est pas joignable.
    pub fn new(out: Arc<Output>, fallback: impl Fn(f32) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("fondu".into()).spawn(move || run(rx, &out, fallback));
        Self { tx, target: 1.0 }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Le dernier ordre remplace les précédents, en partant du niveau du moment.
    pub fn go(&mut self, to: f32, wait_ms: u32, len_ms: u32) {
        self.target = to;
        let ms = |v: u32| Duration::from_millis(u64::from(v));
        let _ = self.tx.send(Order { to, wait: ms(wait_ms), len: ms(len_ms) });
    }
}

fn run(rx: Receiver<Order>, out: &Output, fallback: impl Fn(f32)) {
    let mut mixer = sys::Mixer::new();
    let mut level = 1.0f32;
    let mut sent = 1.0f32;
    let mut last_fallback = Instant::now();
    let mut last_order = Instant::now();
    let mut ramp: Option<Ramp> = None;
    let mut next: Option<(Instant, Order)> = None;
    loop {
        // Au repos à plein volume, rien à surveiller.
        let order = if ramp.is_some() || next.is_some() {
            rx.recv_timeout(STEP)
        } else if level < 1.0 {
            // Le prochain morceau peut démarrer d'un instant à l'autre, à plein volume.
            let soon = last_order.elapsed() < Duration::from_secs(12);
            rx.recv_timeout(if soon { STEP } else { Duration::from_millis(200) })
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let now = Instant::now();
        match order {
            Ok(o) => {
                last_order = now;
                next = Some((now + o.wait, o));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if next.as_ref().is_some_and(|(at, _)| now >= *at)
            && let Some((_, o)) = next.take()
        {
            ramp = Some(Ramp { from: level, to: o.to, start: now, len: o.len });
        }
        if let Some(r) = &ramp {
            level = r.at(now);
            if r.done(now) {
                if level >= 1.0 && mixer.resets > 0 {
                    log::info!("fondu : volume repris {} fois à Soloist", std::mem::take(&mut mixer.resets));
                }
                ramp = None;
            }
        }
        // L'oreille entend mieux les petits niveaux : au carré, le fondu paraît régulier.
        out.set_fade(level * level);
        let moving = ramp.is_some();
        // Sans curseur à bouger, le fondu passe par le volume de Soloist. Dès que le
        // curseur est là, ce volume revient à la normale.
        let want = if mixer.set(level * level) { 1.0 } else { level };
        if (sent - want).abs() > 0.001 && (!moving || last_fallback.elapsed() >= Duration::from_millis(100)) {
            sent = want;
            last_fallback = now;
            fallback(want);
        }
    }
    // Windows retient le niveau d'une appli : on ne laisse pas Soloist muet.
    mixer.set(1.0);
}

#[cfg(windows)]
mod sys {
    use std::time::{Duration, Instant};
    use windows::{
        Win32::{
            Media::Audio::{
                DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
                ISimpleAudioVolume, MMDeviceEnumerator, eRender,
            },
            System::Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            },
        },
        core::{Interface as _, Result},
    };

    /// Soloist dans le mélangeur, sur une sortie audio.
    struct Slot {
        id: String,
        volume: ISimpleAudioVolume,
        /// Niveau voulu par Soloist ou par l'utilisateur, sans fondu.
        base: f32,
        /// Dernier niveau posé par Lueur.
        set: Option<f32>,
    }

    pub struct Mixer {
        slots: Vec<Slot>,
        looked: Option<Instant>,
        ok: bool,
        /// Ce que dit déjà le journal.
        told: Option<bool>,
        /// Combien de fois Soloist a remis son niveau pendant un fondu.
        pub resets: u32,
    }

    impl Mixer {
        pub fn new() -> Self {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self { slots: vec![], looked: None, ok: true, told: None, resets: 0 }
        }

        /// Faux si Soloist n'est pas dans le mélangeur, ou si Windows le refuse.
        pub fn set(&mut self, gain: f32) -> bool {
            if self.looked.is_none_or(|t| t.elapsed() >= Duration::from_millis(60)) {
                self.looked = Some(Instant::now());
                match find() {
                    Ok(found) => {
                        self.ok = true;
                        let mut old = std::mem::take(&mut self.slots);
                        for (id, volume) in found {
                            let known = old.iter().position(|s| s.id == id).map(|i| old.swap_remove(i));
                            self.slots.push(match known {
                                Some(s) => Slot { volume, ..s },
                                None => Slot { id, volume, base: 1.0, set: None },
                            });
                        }
                    }
                    Err(e) => {
                        if self.ok {
                            log::warn!("mélangeur de Windows : {e}");
                        }
                        (self.slots, self.ok) = (vec![], false);
                    }
                }
            }
            for s in &mut self.slots {
                let Ok(now) = (unsafe { s.volume.GetMasterVolume() }) else { continue };
                match s.set {
                    // Presque muet au premier regard : reste d'un fondu interrompu.
                    None => s.base = if now < 0.05 { 1.0 } else { now },
                    // Soloist remet son niveau à chaque morceau : on le note, et on tient le fondu.
                    Some(v) if (now - v).abs() > 0.004 => {
                        s.base = now;
                        self.resets += 1;
                    }
                    Some(_) => {}
                }
                let want = s.base * gain;
                if (now - want).abs() > 0.0005 {
                    let _ = unsafe { s.volume.SetMasterVolume(want, std::ptr::null()) };
                }
                s.set = Some(want);
            }
            let here = !self.slots.is_empty();
            if self.told != Some(here) {
                self.told = Some(here);
                log::info!(
                    "fondu par {}",
                    if here { "le mélangeur de Windows" } else { "le volume de Soloist" }
                );
            }
            here
        }
    }

    fn find() -> Result<Vec<(String, ISimpleAudioVolume)>> {
        let mut found = vec![];
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut failed = None;
            for d in 0..devices.GetCount()? {
                // Une sortie qui refuse ne doit pas cacher les autres.
                let sessions = (|| {
                    let m: IAudioSessionManager2 = devices.Item(d)?.Activate(CLSCTX_ALL, None)?;
                    m.GetSessionEnumerator()
                })();
                let sessions = match sessions {
                    Ok(s) => s,
                    Err(e) => {
                        failed = Some(e);
                        continue;
                    }
                };
                for i in 0..sessions.GetCount()? {
                    let Ok(s) = sessions.GetSession(i) else { continue };
                    let Ok(c) = s.cast::<IAudioSessionControl2>() else { continue };
                    let ours = c
                        .GetProcessId()
                        .is_ok_and(|p| crate::win::exe_name(p).is_some_and(|n| n == "soloist.exe"));
                    if ours && let Ok(v) = s.cast::<ISimpleAudioVolume>() {
                        let id = c.GetSessionInstanceIdentifier().map_or(String::new(), |p| {
                            let id = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0.cast()));
                            id
                        });
                        found.push((id, v));
                    }
                }
            }
            match failed {
                Some(e) if found.is_empty() => Err(e),
                _ => Ok(found),
            }
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub struct Mixer {
        pub resets: u32,
    }

    impl Mixer {
        pub fn new() -> Self {
            Self { resets: 0 }
        }
        pub fn set(&mut self, _: f32) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn slides_without_steps_and_can_turn_back() {
        let seen: Arc<Mutex<Vec<f32>>> = Arc::default();
        let log = seen.clone();
        let out = Output::new();
        let mut f = Fader::new(out.clone(), move |v| log.lock().unwrap().push(v));
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        f.go(0.0, 0, 400);
        nap(200);
        // Demi-tour en plein milieu : repart du niveau du moment.
        f.go(1.0, 0, 400);
        nap(550);
        let v = std::mem::take(&mut *seen.lock().unwrap());
        assert!(v.iter().all(|x| *x > 0.25), "{v:?}");
        assert_eq!((*v.last().unwrap(), out.fade()), (1.0, 1.0));
        // L'ordre attendu passe, et un ordre plus récent annule celui qui attend.
        f.go(0.0, 0, 100);
        nap(150);
        f.go(1.0, 5000, 0);
        nap(50);
        assert_eq!(out.fade(), 0.0);
        f.go(1.0, 0, 100);
        nap(250);
        assert_eq!(out.fade(), 1.0);
    }

    /// Un `soloist.exe` doit déjà jouer.
    #[cfg(windows)]
    #[test]
    #[ignore = "demande un soloist.exe qui joue"]
    fn moves_the_windows_mixer() {
        let missing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = missing.clone();
        let mut f =
            Fader::new(Output::new(), move |_| flag.store(true, std::sync::atomic::Ordering::Relaxed));
        for to in [0.0, 1.0] {
            f.go(to, 0, 800);
            std::thread::sleep(Duration::from_millis(1500));
        }
        assert!(!missing.load(std::sync::atomic::Ordering::Relaxed), "mélangeur injoignable");
    }
}
