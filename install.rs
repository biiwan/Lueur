//! Installation, mise à jour et désinstallation. L'installateur est Lueur
//! lui-même : nommé « Lueur-Setup.exe », il se copie à sa place au lieu de
//! s'ouvrir. Tout reste dans le compte de l'utilisateur, sans droits
//! d'administrateur.

use crate::lang::Lang;
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Install,
    Uninstall,
}

/// Ce que le lancement demande ; rien pour ouvrir Lueur normalement.
pub fn mode() -> Option<Mode> {
    #[cfg(feature = "demo")]
    match std::env::var("LUEUR_SETUP").as_deref() {
        Ok("retirer") => return Some(Mode::Uninstall),
        Ok(_) => return Some(Mode::Install),
        Err(_) => {}
    }
    if !cfg!(windows) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_stem()?.to_string_lossy().to_lowercase();
    if std::env::args().any(|a| a == "--uninstall") {
        Some(Mode::Uninstall)
    } else if is_setup(&name) {
        Some(Mode::Install)
    } else {
        None
    }
}

/// Vrai aussi pour « Lueur-Setup (1) », le nom d'un second téléchargement.
fn is_setup(stem: &str) -> bool {
    stem.contains("setup")
}

/// Le programme d'une copie de Lueur ouverte, quel que soit l'endroit d'où elle vient.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_app(exe: &str) -> bool {
    exe.starts_with("lueur") && !exe.contains("setup") && !exe.contains("retrait")
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{config, win};
    use anyhow::Context as _;
    use std::{
        fs,
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::Command,
        time::Duration,
    };
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, IPersistFile,
            },
            UI::Shell::{
                FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
                ShellLink,
            },
        },
        core::{GUID, HSTRING, Interface},
    };
    use windows_registry::CURRENT_USER;

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Lueur";
    const NO_CONSOLE: u32 = 0x0800_0000;
    const NOTICES: &str = concat!(
        include_str!("../LICENSE"),
        "\n\n---- Hanken Grotesk ----\n\n",
        include_str!("../licenses/HankenGrotesk-OFL.txt"),
        "\n\n---- Phosphor ----\n\n",
        include_str!("../licenses/Phosphor-MIT.txt"),
        "\n\n---- spicetify-themes ----\n\n",
        include_str!("../licenses/spicetify-themes-MIT.txt"),
    );

    fn dir() -> Result<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA").context(t!("dossier personnel introuvable"))?;
        Ok(PathBuf::from(local).join("Programs").join("Lueur"))
    }

    /// Version déjà installée.
    pub fn installed() -> Option<String> {
        dir().ok().filter(|d| d.join("lueur.exe").is_file())?;
        CURRENT_USER.open(KEY).ok()?.get_string("DisplayVersion").ok()
    }

    /// Fenêtres de Lueur ouvertes, à part la nôtre.
    fn open_windows() -> Vec<win::Window> {
        let us = std::process::id();
        win::windows().into_iter().filter(|w| w.pid != us && is_app(&w.exe)).collect()
    }

    pub fn running() -> bool {
        !open_windows().is_empty()
    }

    fn close_all() {
        for w in open_windows() {
            win::close(&w);
        }
    }

    fn known(id: &GUID) -> Result<PathBuf> {
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
            let path = p.to_string();
            CoTaskMemFree(Some(p.0.cast()));
            Ok(path?.into())
        }
    }

    fn shortcut(folder: &GUID, exe: &Path) -> Result<()> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe))?;
            if let Some(d) = exe.parent() {
                link.SetWorkingDirectory(&HSTRING::from(d))?;
            }
            let at = known(folder)?.join("Lueur.lnk");
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_path()), true)?;
        }
        Ok(())
    }

    /// Un antivirus peut tenir le fichier un instant.
    fn insist<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
        for _ in 0..12 {
            if let Ok(v) = f() {
                return Ok(v);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        f()
    }

    pub fn install(desktop: bool, lang: Lang) -> Result<()> {
        close_all();
        // Après la fermeture, sinon Lueur réécrirait ses réglages par-dessus.
        let mut cfg = config::Config::load();
        cfg.lang = lang;
        cfg.save();
        let dir = dir()?;
        fs::create_dir_all(&dir)?;
        let program = fs::read(std::env::current_exe()?)?;
        let (part, exe) = (dir.join("lueur.part"), dir.join("lueur.exe"));
        // Écrit à côté puis renomme : jamais de programme à moitié copié.
        fs::write(&part, &program)?;
        insist(|| fs::rename(&part, &exe)).context(t!("l'ancienne version est encore ouverte"))?;
        fs::write(dir.join("LICENCES.txt"), NOTICES)?;

        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        shortcut(&FOLDERID_Programs, &exe)?;
        if desktop {
            shortcut(&FOLDERID_Desktop, &exe)?;
        }

        let exe = exe.display();
        let k = CURRENT_USER.create(KEY)?;
        k.set_string("DisplayName", "Lueur")?;
        k.set_string("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        k.set_string("Publisher", "Lueur")?;
        k.set_string("DisplayIcon", format!("{exe}"))?;
        k.set_string("InstallLocation", format!("{}", dir.display()))?;
        k.set_string("UninstallString", format!("\"{exe}\" --uninstall"))?;
        k.set_string("QuietUninstallString", format!("\"{exe}\" --uninstall --quiet"))?;
        k.set_u32("EstimatedSize", (program.len() / 1024) as u32)?;
        k.set_u32("NoModify", 1)?;
        k.set_u32("NoRepair", 1)?;
        Ok(())
    }

    /// `erase` : efface aussi réglages, clé Soloist et session Spotify.
    pub fn uninstall(erase: bool) -> Result<()> {
        close_all();
        let dir = dir()?;
        // Fichier par fichier : rien d'autre dans ce dossier n'est touché.
        let exe = dir.join("lueur.exe");
        if exe.exists() {
            insist(|| fs::remove_file(&exe)).context(t!("Lueur est encore ouvert"))?;
        }
        for f in ["lueur.part", "LICENCES.txt"] {
            let _ = fs::remove_file(dir.join(f));
        }
        let _ = fs::remove_dir(&dir);
        for id in [&FOLDERID_Programs, &FOLDERID_Desktop] {
            if let Ok(d) = known(id) {
                let _ = fs::remove_file(d.join("Lueur.lnk"));
            }
        }
        let _ = CURRENT_USER.remove_tree(KEY);
        if erase {
            stop_soloist();
            config::secret::clear();
            for d in [config::config_dir(), config::data_dir(), config::cache_dir()] {
                if d.is_dir() {
                    insist(|| fs::remove_dir_all(&d)).context(t!("des réglages sont encore utilisés"))?;
                }
                let _ = d.parent().map(fs::remove_dir);
            }
        }
        Ok(())
    }

    /// Soloist survit à une fermeture forcée de Lueur et garderait son dossier.
    fn stop_soloist() {
        let file = config::data_dir().join("soloist").join("soloist.pid");
        let Some(pid) = fs::read_to_string(file).ok().and_then(|t| t.trim().parse::<u32>().ok()) else {
            return;
        };
        let _ = Command::new("taskkill")
            .args(["/F", "/FI", "IMAGENAME eq soloist.exe", "/PID", &pid.to_string()])
            .creation_flags(NO_CONSOLE)
            .status();
        std::thread::sleep(Duration::from_millis(400));
    }

    /// Un programme ne peut pas effacer son propre fichier : la désinstallation
    /// se fait depuis une copie temporaire. Vrai si cette copie prend la suite.
    pub fn hand_over() -> bool {
        let (Ok(exe), Ok(dir)) = (std::env::current_exe(), dir()) else { return false };
        if exe.parent() != Some(dir.as_path()) {
            return false;
        }
        let copy = std::env::temp_dir().join("Lueur-retrait.exe");
        let args = std::env::args().skip(1);
        let started = fs::read(&exe)
            .and_then(|b| fs::write(&copy, b))
            .and_then(|()| Command::new(&copy).args(args).spawn().map(|_| ()));
        started.is_ok()
    }

    /// Efface la copie temporaire une fois ce programme terminé.
    pub fn clean_up() {
        let Ok(exe) = std::env::current_exe() else { return };
        if exe.file_name().is_some_and(|n| n == "Lueur-retrait.exe") {
            let line = format!("/C ping -n 4 127.0.0.1 >nul & del \"{}\"", exe.display());
            let _ = Command::new("cmd").raw_arg(line).creation_flags(NO_CONSOLE).spawn();
        }
    }

    pub fn launch() {
        if let Ok(d) = dir() {
            let _ = Command::new(d.join("lueur.exe")).current_dir(&d).spawn();
        }
    }
}

/// Hors de Windows, seule la démo montre ces écrans.
#[cfg(not(windows))]
mod fake {
    use super::*;
    pub fn installed() -> Option<String> {
        (std::env::var("LUEUR_SETUP").as_deref() == Ok("maj")).then(|| "0.4.3".into())
    }
    pub fn running() -> bool {
        installed().is_some()
    }
    pub fn install(_: bool, _: Lang) -> Result<()> {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if std::env::var("LUEUR_SETUP").as_deref() == Ok("echec") {
            anyhow::bail!(t!("l'ancienne version est encore ouverte"));
        }
        Ok(())
    }
    pub fn uninstall(_: bool) -> Result<()> {
        Ok(())
    }
    pub fn hand_over() -> bool {
        false
    }
    pub fn clean_up() {}
    pub fn launch() {}
}
#[cfg(not(windows))]
pub use fake::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_the_setup_from_the_app() {
        for n in ["lueur-setup", "lueur-setup (1)"] {
            assert!(is_setup(n), "{n}");
        }
        assert!(!is_setup("lueur"));
        assert!(is_app("lueur.exe") && is_app("lueur (2).exe"));
        assert!(!is_app("lueur-setup.exe") && !is_app("lueur-retrait.exe") && !is_app("spotify.exe"));
    }
}
