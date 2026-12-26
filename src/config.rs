//! Réglages enregistrés sur le disque et identifiants de session.

use crate::{audio::BANDS, lang::Lang, model::Repeat};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EngineKind {
    #[default]
    Builtin,
    Soloist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Normal,
    #[default]
    High,
}

/// Force de la teinte que la pochette donne au fond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tint {
    None,
    #[default]
    Soft,
    Strong,
}

/// Mise en page de la vue paroles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LyricStyle {
    /// Pochette d'un côté, paroles de l'autre.
    #[default]
    Classic,
    /// Paroles seules, en grand.
    Wide,
    /// La ligne chantée et la suivante, centrées.
    Duo,
    /// Une seule ligne, géante.
    Focus,
    /// Pochette plein cadre et paroles en sous-titres.
    Cinema,
}

impl LyricStyle {
    pub const ALL: [Self; 5] = [Self::Classic, Self::Wide, Self::Duo, Self::Focus, Self::Cinema];

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Façon dont les mots s'allument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LyricAnim {
    #[default]
    Sweep,
    Bounce,
    Wave,
    Neon,
    Type,
    /// Ligne par ligne, sans mouvement.
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub lang: Lang,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub quality: Quality,
    pub normalisation: bool,
    pub eq_on: bool,
    pub eq: [f32; BANDS],
    pub engine: EngineKind,
    pub soloist_path: Option<PathBuf>,
    /// Déjà associé à l'appli Spotify au moins une fois.
    pub soloist_paired: bool,
    pub discord_on: bool,
    pub discord_app_id: String,
    pub device_id: String,
    /// « Thème/Palette » de Spicetify ; vide : couleurs de la pochette.
    pub theme: String,
    pub tint: Tint,
    /// Flou, dégradés mouvants et 60 images par seconde dans les paroles.
    pub rich_lyrics: bool,
    /// Invente un mot à mot quand la base n'a que les lignes.
    pub estimate_words: bool,
    pub lyric_style: LyricStyle,
    pub lyric_anim: LyricAnim,
    pub lyric_size: TextSize,
    pub lyric_center: bool,
    /// Style classique : pochette à droite plutôt qu'à gauche.
    pub cover_right: bool,
    /// Panneau du morceau en cours, à droite de l'appli.
    pub now_panel: bool,
    pub side_width: f32,
    /// Barre latérale réduite aux pochettes.
    pub side_compact: bool,
    /// Le logo bat au rythme du son.
    pub logo_beat: bool,
    /// Fondu entre deux morceaux, en secondes ; 0 : aucun.
    pub fade_s: u8,
    /// Agrandissement de toute l'interface ; 1 : taille normale.
    pub zoom: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            lang: Lang::system(),
            volume: 0.7,
            shuffle: false,
            repeat: Repeat::Off,
            quality: Quality::High,
            normalisation: true,
            eq_on: false,
            eq: [0.0; BANDS],
            engine: EngineKind::Builtin,
            soloist_path: None,
            soloist_paired: false,
            discord_on: false,
            discord_app_id: String::new(),
            device_id: new_device_id(),
            theme: String::new(),
            tint: Tint::Soft,
            rich_lyrics: true,
            estimate_words: false,
            lyric_style: LyricStyle::Classic,
            lyric_anim: LyricAnim::Sweep,
            lyric_size: TextSize::Medium,
            lyric_center: false,
            cover_right: false,
            now_panel: true,
            side_width: 252.0,
            side_compact: false,
            logo_beat: true,
            fade_s: 0,
            zoom: 1.0,
        }
    }
}

fn new_device_id() -> String {
    let b: [u8; 20] = rand::random();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "Lueur")
}

/// L'appli s'appelait Sourdine : ses réglages, thèmes et caches suivent le nouveau nom.
pub fn migrate() {
    let (Some(new), Some(old)) = (dirs(), ProjectDirs::from("", "", "Sourdine")) else { return };
    move_dir(old.config_dir(), new.config_dir());
    move_dir(old.data_local_dir(), new.data_local_dir());
    move_dir(old.cache_dir(), new.cache_dir());
}

/// Ne touche à rien si la destination existe déjà.
fn move_dir(from: &Path, to: &Path) {
    if from.is_dir() && !to.exists() {
        let _ = to.parent().map(fs::create_dir_all);
        let _ = fs::rename(from, to);
    }
}

pub fn config_dir() -> PathBuf {
    dirs().map_or_else(std::env::temp_dir, |d| d.config_dir().to_path_buf())
}

pub fn data_dir() -> PathBuf {
    dirs().map_or_else(std::env::temp_dir, |d| d.data_local_dir().to_path_buf())
}

pub fn cache_dir() -> PathBuf {
    dirs().map_or_else(std::env::temp_dir, |d| d.cache_dir().to_path_buf())
}

impl Config {
    pub fn load() -> Self {
        let text = fs::read_to_string(config_dir().join("config.json")).unwrap_or_default();
        let mut c: Config = serde_json::from_str(&text).unwrap_or_default();
        c.sanitize();
        c
    }

    fn sanitize(&mut self) {
        self.volume = if self.volume.is_finite() { self.volume.clamp(0.0, 1.0) } else { 0.7 };
        for g in &mut self.eq {
            *g = if g.is_finite() { g.clamp(-12.0, 12.0) } else { 0.0 };
        }
    }

    /// Écrit dans un fichier temporaire puis renomme : une coupure ne corrompt rien.
    pub fn save(&self) {
        let dir = config_dir();
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&dir)?;
            let tmp = dir.join("config.json.tmp");
            fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            fs::rename(tmp, dir.join("config.json"))
        };
        if let Err(e) = write() {
            log::warn!("réglages non enregistrés : {e}");
        }
    }
}

/// Session Spotify réutilisable. Sous Windows elle va dans le Gestionnaire
/// d'identification, ailleurs dans un fichier lisible par l'utilisateur seul.
pub mod secret {
    #[cfg(windows)]
    mod imp {
        fn entry(app: &str) -> anyhow::Result<keyring::Entry> {
            Ok(keyring::Entry::new(app, "spotify-session")?)
        }
        pub fn load() -> Option<Vec<u8>> {
            if let Some(d) = entry("Lueur").ok().and_then(|e| e.get_secret().ok()) {
                return Some(d);
            }
            // Session enregistrée sous l'ancien nom.
            let old = entry("Sourdine").ok()?;
            let data = old.get_secret().ok()?;
            if save(&data).is_ok() {
                let _ = old.delete_credential();
            }
            Some(data)
        }
        pub fn save(data: &[u8]) -> anyhow::Result<()> {
            Ok(entry("Lueur")?.set_secret(data)?)
        }
        pub fn clear() {
            for app in ["Lueur", "Sourdine"] {
                if let Ok(e) = entry(app) {
                    let _ = e.delete_credential();
                }
            }
        }
    }
    #[cfg(not(windows))]
    mod imp {
        use std::{fs, io::Write};
        fn path() -> std::path::PathBuf {
            crate::config::config_dir().join("session.json")
        }
        pub fn load() -> Option<Vec<u8>> {
            fs::read(path()).ok()
        }
        pub fn save(data: &[u8]) -> anyhow::Result<()> {
            fs::create_dir_all(crate::config::config_dir())?;
            let mut o = fs::OpenOptions::new();
            o.create(true).write(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            o.open(path())?.write_all(data)?;
            Ok(())
        }
        pub fn clear() {
            let _ = fs::remove_file(path());
        }
    }
    pub use imp::*;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let c: Config = serde_json::from_str(r#"{"volume":0.2,"inconnu":1}"#).unwrap();
        assert_eq!(c.volume, 0.2);
        assert_eq!(c.quality, Quality::High);
        assert_eq!(c.device_id.len(), 40);
    }

    #[test]
    fn old_folder_moves_once() {
        let root = std::env::temp_dir().join(format!("lueur-{}", new_device_id()));
        let (old, new) = (root.join("a/config"), root.join("b/config"));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), "1").unwrap();
        move_dir(&old, &new);
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), "1");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), "2").unwrap();
        move_dir(&old, &new);
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), "1");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let mut c = Config { volume: 9.0, ..Default::default() };
        c.eq[0] = 99.0;
        c.sanitize();
        assert_eq!((c.volume, c.eq[0]), (1.0, 12.0));
    }
}
