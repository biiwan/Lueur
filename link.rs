//! Relie Soloist au compte en choisissant « Lueur » dans l'appli Spotify du PC.
//! Spotify n'offre pas d'autre voie que ce choix. Lueur passe par
//! l'accessibilité de Windows, comme un lecteur d'écran : il ouvre la liste des
//! appareils et active la ligne « Lueur », sans toucher à la souris ni au compte.

use crate::model::Link;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

/// Nom de Soloist dans la liste des appareils.
pub const DEVICE: &str = "Lueur";

/// L'appli Spotify de ce PC : version du site, ou du Microsoft Store.
pub fn app() -> Option<PathBuf> {
    let at = |var: &str, rest: &str| std::env::var_os(var).map(|d| PathBuf::from(d).join(rest));
    [at("APPDATA", r"Spotify\Spotify.exe"), at("LOCALAPPDATA", r"Microsoft\WindowsApps\Spotify.exe")]
        .into_iter()
        .flatten()
        .find(|p| p.symlink_metadata().is_ok())
}

/// Le bouton qui ouvre la liste des appareils, en français, anglais ou allemand.
#[cfg_attr(not(windows), allow(dead_code))]
fn opens_devices(name: &str) -> bool {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    n.len() < 60
        && has(&["connect", "conect", "connett", "verbind"])
        && has(&["appareil", "device", "gerät", "dispositiv"])
}

/// La ligne « Lueur », parfois suivie d'une précision, mais pas un titre qui
/// commencerait pareil.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_device(name: &str) -> bool {
    let name = name.trim();
    let joins = ["Se connecter à", "Connecter", "Connect to"];
    if joins.iter().any(|j| name.strip_prefix(j).is_some_and(|r| r.trim() == DEVICE)) {
        return true;
    }
    let Some(rest) = name.strip_prefix(DEVICE) else { return false };
    let rest = rest.trim_start();
    rest.is_empty() || rest.starts_with("Spotify Connect") || rest.starts_with(['(', ',', '\n'])
}

/// Bloquant. S'arrête dès que `stop` devient vrai.
pub fn run(stop: &AtomicBool, say: impl Fn(Link)) {
    let Some(exe) = app() else {
        say(Link::NoApp);
        return;
    };
    say(Link::Opening);
    if let Err(e) = std::process::Command::new(&exe).spawn() {
        log::warn!("ouverture de Spotify : {e}");
        say(Link::NoApp);
        return;
    }
    #[cfg(windows)]
    match win::choose(stop, &say) {
        Ok(l) => say(l),
        Err(e) => {
            log::warn!("liaison par Spotify : {e}");
            say(Link::NoButton);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = stop;
        say(Link::NoButton);
    }
}

/// Ce qu'on peut faire d'une appli ouverte : lire ses boutons, en actionner un.
#[cfg_attr(not(windows), allow(dead_code))]
trait Screen {
    type Item: Clone;
    fn items(&mut self) -> Vec<(String, Self::Item)>;
    fn same(&self, a: &Self::Item, b: &Self::Item) -> bool;
    fn press(&mut self, i: &Self::Item) -> bool;
    fn sleep(&mut self, d: Duration);
}

/// Pas entre deux lectures de l'écran.
const STEP: Duration = Duration::from_millis(700);
/// Environ 40 s pour démarrer Spotify à froid, et autant pour qu'il voie Soloist.
const PATIENCE: u32 = 57;
/// Environ 10 s avant de rappuyer sur le bouton des appareils.
const AGAIN: u32 = 14;
/// Environ 7 s laissées à une ligne choisie avant d'essayer la suivante.
const REACT: u32 = 10;

#[cfg_attr(not(windows), allow(dead_code))]
fn search<S: Screen>(s: &mut S, stop: &AtomicBool, say: &impl Fn(Link)) -> Link {
    let mut waited = 0;
    let mut opened = false;
    let mut since = 0;
    // Ce qui s'appelait déjà « Lueur » avant d'ouvrir la liste n'est pas l'appareil.
    let mut before: Vec<S::Item> = vec![];
    let mut tried: Vec<S::Item> = vec![];
    while !stop.load(Relaxed) {
        let found = s.items();
        if opened {
            let line = found
                .iter()
                .filter(|(n, _)| is_device(n))
                .find(|(_, i)| !before.iter().chain(&tried).any(|b| s.same(b, i)))
                .map(|(_, i)| i.clone());
            if let Some(line) = line {
                tried.push(line.clone());
                if s.press(&line) {
                    say(Link::Connecting);
                    // `stop` arrive dès que Soloist reçoit le choix.
                    for _ in 0..REACT {
                        if stop.load(Relaxed) {
                            return Link::Connecting;
                        }
                        s.sleep(STEP);
                    }
                }
                continue;
            }
            if !tried.is_empty() {
                return Link::Broken;
            }
        }
        // La liste était peut-être déjà ouverte, et l'appui l'a fermée : on rappuie.
        since += 1;
        if (!opened || since > AGAIN)
            && let Some((_, b)) = found.iter().find(|(n, _)| opens_devices(n))
        {
            before = found.iter().filter(|(n, _)| is_device(n)).map(|(_, i)| i.clone()).collect();
            if s.press(b) {
                since = 0;
                if !opened {
                    opened = true;
                    waited = 0;
                    say(Link::Looking);
                }
            }
        }
        waited += 1;
        if waited > PATIENCE {
            log::warn!("liaison : {} boutons lus dans Spotify", found.len());
            return if opened { Link::NoDevice } else { Link::NoButton };
        }
        s.sleep(STEP);
    }
    Link::Connecting
}

#[cfg(windows)]
mod win {
    use super::{Screen, search};
    use crate::model::Link;
    use std::{sync::atomic::AtomicBool, time::Duration};
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
            },
            UI::Accessibility::*,
        },
        core::Result,
    };

    struct Spotify {
        uia: IUIAutomation,
        wanted: IUIAutomationCondition,
        cache: IUIAutomationCacheRequest,
    }

    impl Spotify {
        fn new() -> Result<Self> {
            unsafe {
                let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                let kind = |k: UIA_CONTROLTYPE_ID| {
                    uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &k.0.into())
                };
                let buttons = uia.CreateOrCondition(
                    &kind(UIA_ButtonControlTypeId)?,
                    &kind(UIA_RadioButtonControlTypeId)?,
                )?;
                let lines = uia.CreateOrCondition(
                    &kind(UIA_ListItemControlTypeId)?,
                    &kind(UIA_MenuItemControlTypeId)?,
                )?;
                let wanted = uia.CreateOrCondition(&buttons, &lines)?;
                let cache = uia.CreateCacheRequest()?;
                cache.AddProperty(UIA_NamePropertyId)?;
                cache.AddProperty(UIA_ControlTypePropertyId)?;
                Ok(Self { uia, wanted, cache })
            }
        }
    }

    impl Screen for Spotify {
        type Item = IUIAutomationElement;

        /// Boutons d'abord, puis lignes de liste, des fenêtres de Spotify.
        fn items(&mut self) -> Vec<(String, Self::Item)> {
            let mut out = vec![];
            unsafe {
                for w in crate::win::windows().iter().filter(|w| w.exe == "spotify.exe") {
                    let Ok(root) = self.uia.ElementFromHandle(w.handle) else { continue };
                    let Ok(list) = root.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.cache)
                    else {
                        continue;
                    };
                    for i in 0..list.Length().unwrap_or(0) {
                        let Ok(e) = list.GetElement(i) else { continue };
                        let line = e.CachedControlType() == Ok(UIA_ListItemControlTypeId);
                        let name = e.CachedName().map(|n| n.to_string()).unwrap_or_default();
                        out.push((line, name, e));
                    }
                }
            }
            out.sort_by_key(|o| o.0);
            out.into_iter().map(|(_, n, e)| (n, e)).collect()
        }

        fn same(&self, a: &Self::Item, b: &Self::Item) -> bool {
            unsafe { self.uia.CompareElements(a, b) }.is_ok_and(|s| s.as_bool())
        }

        fn press(&mut self, e: &Self::Item) -> bool {
            unsafe {
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    return p.Invoke().is_ok();
                }
                e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                    .and_then(|p| p.DoDefaultAction())
                    .is_ok()
            }
        }

        fn sleep(&mut self, d: Duration) {
            std::thread::sleep(d);
        }
    }

    pub fn choose(stop: &AtomicBool, say: &impl Fn(Link)) -> Result<Link> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let done = Spotify::new().map(|mut s| search(&mut s, stop, say));
        unsafe { CoUninitialize() };
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Faux Spotify : l'appli s'ouvre, sa liste se remplit après un délai.
    #[derive(Default)]
    struct Fake {
        clock: u32,
        ready: u32,
        open: bool,
        opened_at: u32,
        /// Numéro propre à chaque ouverture de la liste.
        opening: u32,
        finds: Option<u32>,
        dead_line: bool,
        pressed: Vec<&'static str>,
        stop: AtomicBool,
    }

    impl Fake {
        fn run(mut self) -> (Vec<Link>, Link, Vec<&'static str>) {
            let said = RefCell::new(vec![]);
            // `stop` vit dans le faux : on le partage par un second drapeau.
            let stop: &'static AtomicBool = Box::leak(Box::default());
            struct Shared<'a>(&'a mut Fake, &'a AtomicBool);
            impl Screen for Shared<'_> {
                type Item = (u32, &'static str);
                fn items(&mut self) -> Vec<(String, Self::Item)> {
                    let f = &mut self.0;
                    if f.clock < f.ready {
                        return vec![];
                    }
                    let mut v = vec![(0, "Lueur"), (0, "Lire Lueur"), (0, "Se connecter à un appareil")];
                    if f.open {
                        v.push((f.opening, "Cet ordinateur"));
                        if f.finds.is_some_and(|d| f.clock >= f.opened_at + d) {
                            v.push((f.opening + 100, "Lueur"));
                            if f.dead_line {
                                v.push((f.opening + 200, "Lueur Spotify Connect"));
                            }
                        }
                    }
                    v.into_iter().map(|i| (i.1.to_string(), i)).collect()
                }
                fn same(&self, a: &Self::Item, b: &Self::Item) -> bool {
                    a == b
                }
                fn press(&mut self, i: &Self::Item) -> bool {
                    let f = &mut self.0;
                    if i.1.starts_with("Se connecter") {
                        f.open = !f.open;
                        f.opened_at = f.clock;
                        f.opening += 1;
                        f.pressed.push("liste");
                    } else if i.0 == 0 || i.1 == "Cet ordinateur" {
                        f.pressed.push("MAUVAIS");
                    } else {
                        let works = !f.dead_line || i.0 >= 200;
                        f.pressed.push(if works { "appareil" } else { "rien" });
                        self.1.store(works, Relaxed);
                    }
                    true
                }
                fn sleep(&mut self, _: Duration) {
                    self.0.clock += 1;
                }
            }
            stop.store(self.stop.load(Relaxed), Relaxed);
            let end = search(&mut Shared(&mut self, stop), stop, &|l| said.borrow_mut().push(l));
            (said.into_inner(), end, self.pressed)
        }
    }

    #[test]
    fn lueur_is_chosen_in_the_device_list() {
        let (said, end, pressed) = Fake { ready: 20, finds: Some(5), ..Default::default() }.run();
        assert_eq!(said, [Link::Looking, Link::Connecting]);
        assert_eq!((end, pressed), (Link::Connecting, vec!["liste", "appareil"]));
    }

    #[test]
    fn a_list_left_open_is_opened_again() {
        let f = Fake { open: true, opening: 1, finds: Some(0), ..Default::default() };
        let (_, end, pressed) = f.run();
        assert_eq!((end, pressed), (Link::Connecting, vec!["liste", "liste", "appareil"]));
    }

    #[test]
    fn a_dead_line_leads_to_the_next_one() {
        let (_, end, pressed) = Fake { finds: Some(2), dead_line: true, ..Default::default() }.run();
        assert_eq!((end, pressed), (Link::Connecting, vec!["liste", "rien", "appareil"]));
    }

    #[test]
    fn failures_say_what_was_missing() {
        assert_eq!(Fake { ready: 9999, ..Default::default() }.run().1, Link::NoButton);
        let (_, end, pressed) = Fake::default().run();
        assert_eq!(end, Link::NoDevice);
        assert!(!pressed.contains(&"MAUVAIS"));
        let stopped = Fake { stop: AtomicBool::new(true), ..Default::default() };
        assert!(stopped.run().2.is_empty());
    }

    #[test]
    fn the_right_buttons_are_recognised() {
        for n in ["Se connecter à un appareil", "Connect to a device", "Mit einem Gerät verbinden"] {
            assert!(opens_devices(n), "{n}");
        }
        assert!(!opens_devices("Lire Lueur"));
        assert!(!opens_devices("Se connecter"));
        for n in ["Lueur", " Lueur ", "Lueur Spotify Connect", "Lueur\nSpotify Connect", "Connect to Lueur"] {
            assert!(is_device(n), "{n}");
        }
        for n in ["Lueurs", "Lueur d'espoir", "Lire Lueur", "lueur"] {
            assert!(!is_device(n), "{n}");
        }
    }
}
