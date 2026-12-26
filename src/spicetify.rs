//! Thèmes Spicetify. Lueur n'est pas une page web : seules les couleurs
//! (`color.ini`) ont un sens ici, pas `user.css` ni `theme.js`.

use crate::{config, net};
use anyhow::{Result, bail};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    pub name: String,
    pub colors: HashMap<String, Rgb>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub schemes: Vec<Scheme>,
    /// Importé par l'utilisateur, donc supprimable.
    pub imported: bool,
}

macro_rules! bundled {
    ($($name:literal),*) => { &[$(($name, include_str!(concat!("../assets/spicetify/", $name, ".ini")))),*] };
}

/// Palettes du dépôt communautaire spicetify-themes (MIT, voir `licenses/`).
const BUNDLED: &[(&str, &str)] = bundled!(
    "Blossom",
    "BurntSienna",
    "Default",
    "Dreary",
    "Dribbblish",
    "Flow",
    "Matte",
    "Nightlight",
    "Onepunch",
    "SharkBlue",
    "Sleek",
    "StarryNight",
    "Text",
    "Ziro"
);

/// `1db954`, `#1DB954`, `#abc` ou `29,185,84`.
fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.split(';').next()?.trim().trim_matches('"').trim_start_matches('#').trim();
    if s.contains(',') {
        let v: Vec<u8> = s.split(',').map_while(|p| p.trim().parse().ok()).collect();
        return v.get(..3)?.try_into().ok();
    }
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    match s.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&s[i..=i], 16).ok().map(|v| v * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        6 | 8 => Some([byte(0)?, byte(2)?, byte(4)?]),
        _ => None,
    }
}

pub fn parse(text: &str) -> Vec<Scheme> {
    let mut out: Vec<Scheme> = vec![];
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.split(']').next()) {
            out.push(Scheme { name: name.trim().to_string(), colors: HashMap::new() });
        } else if let Some((k, v)) = line.split_once('=')
            && let Some(c) = parse_color(v)
        {
            if out.is_empty() {
                out.push(Scheme { name: "Base".into(), colors: HashMap::new() });
            }
            if let Some(s) = out.last_mut() {
                s.colors.insert(k.trim().to_lowercase(), c);
            }
        }
    }
    // Il faut au moins un fond ; le texte, lui, peut se déduire.
    out.retain(|s| s.colors.contains_key("main") || s.colors.contains_key("background"));
    out
}

fn user_dir() -> PathBuf {
    config::data_dir().join("themes")
}

/// Dossiers où Spicetify range ses propres thèmes.
fn spicetify_dirs() -> Vec<PathBuf> {
    let Some(b) = directories::BaseDirs::new() else { return vec![] };
    vec![b.config_dir().join("spicetify").join("Themes"), b.home_dir().join(".spicetify").join("Themes")]
}

fn read(path: &Path) -> Option<String> {
    let size = fs::metadata(path).ok()?.len();
    (size < 512 * 1024)
        .then(|| fs::read(path).ok())
        .flatten()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn load_all() -> Vec<Theme> {
    let mut out: Vec<Theme> = vec![];
    let mut add = |name: String, text: &str, imported: bool| {
        let schemes = parse(text);
        if schemes.is_empty() {
            return;
        }
        // Un thème importé remplace celui de même nom livré avec l'appli.
        out.retain(|t| !t.name.eq_ignore_ascii_case(&name));
        out.push(Theme { name, schemes, imported });
    };
    for (name, text) in BUNDLED {
        add(name.to_string(), text, false);
    }
    for dir in spicetify_dirs() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if let Some(t) = read(&e.path().join("color.ini")) {
                add(e.file_name().to_string_lossy().into_owned(), &t, false);
            }
        }
    }
    for e in fs::read_dir(user_dir()).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "ini")
            && let (Some(t), Some(n)) = (read(&p), p.file_stem())
        {
            add(n.to_string_lossy().into_owned(), &t, true);
        }
    }
    out.sort_by_key(|t| (!t.imported, t.name.to_lowercase()));
    out
}

fn safe_name(s: &str) -> String {
    let s: String =
        s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { t!("Thème").into() } else { s.chars().take(40).collect() }
}

fn store(name: &str, text: &str) -> Result<String> {
    if parse(text).is_empty() {
        bail!(t!("ce color.ini ne contient pas de couleurs utilisables"));
    }
    let name = safe_name(name);
    fs::create_dir_all(user_dir())?;
    fs::write(user_dir().join(format!("{name}.ini")), text)?;
    Ok(name)
}

/// Dossier de thème ou fichier `color.ini`. Renvoie le nom du thème.
pub fn import_path(path: &Path) -> Result<String> {
    let file = if path.is_dir() { path.join("color.ini") } else { path.to_path_buf() };
    let Some(text) = read(&file) else { bail!(t!("pas de fichier color.ini ici")) };
    let generic = file.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("color"));
    let named = if generic { file.parent().and_then(Path::file_name) } else { file.file_stem() };
    store(&named.unwrap_or_default().to_string_lossy(), &text)
}

/// Adresses à essayer pour un lien GitHub, avec le nom à donner au thème.
fn candidates(link: &str) -> Option<(String, Vec<String>)> {
    let link = link.trim().trim_end_matches('/').split(['?', '#']).next()?;
    let rest = link.strip_prefix("https://").or(link.strip_prefix("http://")).unwrap_or(link);
    let raw = "https://raw.githubusercontent.com";
    if let Some(p) = rest.strip_prefix("raw.githubusercontent.com/") {
        let parts: Vec<&str> = p.split('/').collect();
        let name = if parts.len() > 4 { parts[parts.len() - 2] } else { parts.get(1)? };
        return p.ends_with(".ini").then(|| (name.to_string(), vec![format!("{raw}/{p}")]));
    }
    let p: Vec<&str> =
        rest.strip_prefix("github.com/").or(rest.strip_prefix("www.github.com/"))?.split('/').collect();
    if p.len() < 2 || p.iter().any(|s| s.is_empty() || *s == "..") {
        return None;
    }
    let repo = p[1].trim_end_matches(".git");
    let base = format!("{raw}/{}/{repo}", p[0]);
    match p.get(2) {
        None => {
            let dirs = ["", "Themes/", "themes/", "src/"];
            let mut urls: Vec<String> = dirs.iter().map(|d| format!("{base}/HEAD/{d}color.ini")).collect();
            urls.push(format!("{base}/HEAD/{repo}/color.ini"));
            Some((repo.to_string(), urls))
        }
        Some(&"tree" | &"blob") if p.len() >= 4 => {
            let path = p[3..].join("/");
            if path.ends_with(".ini") {
                let name = if p.len() > 5 { p[p.len() - 2] } else { repo };
                Some((name.to_string(), vec![format!("{base}/{path}")]))
            } else {
                let name = if p.len() > 4 { p[p.len() - 1] } else { repo };
                Some((name.to_string(), vec![format!("{base}/{path}/color.ini")]))
            }
        }
        _ => None,
    }
}

/// À appeler hors du fil de l'interface.
pub fn import_link(link: &str) -> Result<String> {
    let Some((name, urls)) = candidates(link) else {
        bail!(t!("colle un lien GitHub vers un thème ou un dépôt"));
    };
    let mut network = None;
    for u in &urls {
        match net::get_text(u) {
            Ok(Some(t)) if !parse(&t).is_empty() => return store(&name, &t),
            Ok(_) => {}
            Err(e) => network = Some(e),
        }
    }
    // Thèmes du Marketplace : le manifeste dit où sont les couleurs.
    if let Some(root) = urls[0].split("/HEAD/").next().filter(|_| urls[0].contains("/HEAD/"))
        && let Ok(Some(m)) = net::get_json::<serde_json::Value>(&format!("{root}/HEAD/manifest.json"), &[])
    {
        let list = m.as_array().cloned().unwrap_or_else(|| vec![m]);
        for item in list {
            let Some(path) = item["schemes"].as_str().filter(|p| !p.contains("..") && !p.contains("://"))
            else {
                continue;
            };
            let path = path.trim_start_matches("./").replace(' ', "%20");
            if let Ok(Some(t)) = net::get_text(&format!("{root}/HEAD/{path}"))
                && !parse(&t).is_empty()
            {
                return store(item["name"].as_str().unwrap_or(&name), &t);
            }
        }
    }
    match network {
        Some(e) => Err(e),
        None => bail!(t!("pas de color.ini à cette adresse. Colle le lien du dossier du thème")),
    }
}

pub fn remove(name: &str) {
    let _ = fs::remove_file(user_dir().join(format!("{}.ini", safe_name(name))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_in_every_format() {
        assert_eq!(parse_color(" 1db954 ; vert"), Some([0x1d, 0xb9, 0x54]));
        assert_eq!(parse_color("#ABC"), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(parse_color("29, 185,84"), Some([29, 185, 84]));
        assert_eq!(parse_color("${xrdb:color1}"), None);
        assert_eq!(parse_color("été"), None);
    }

    #[test]
    fn ini_sections_and_incomplete_schemes() {
        let s = parse(
            "; note\n[A]\ntext = fff\nmain=000\nbizarre = x\n[Vide]\ntext = fff\n[B]\ntext=000\nmain=fff",
        );
        assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(s[0].colors["text"], [255; 3]);
    }

    #[test]
    fn every_bundled_theme_loads() {
        let n: usize = BUNDLED.iter().map(|(_, t)| parse(t).len()).sum();
        assert!(BUNDLED.iter().all(|(_, t)| !parse(t).is_empty()) && n > 100, "{n}");
    }

    #[test]
    fn github_links() {
        let one = |l: &str| candidates(l).map(|(n, u)| (n, u[0].clone())).unwrap();
        let raw = "https://raw.githubusercontent.com/a/b";
        assert_eq!(one("https://github.com/a/b/"), ("b".into(), format!("{raw}/HEAD/color.ini")));
        assert_eq!(
            one("github.com/a/b/tree/main/Nuit"),
            ("Nuit".into(), format!("{raw}/main/Nuit/color.ini"))
        );
        assert_eq!(
            one("https://github.com/a/b/blob/main/Nuit/color.ini"),
            ("Nuit".into(), format!("{raw}/main/Nuit/color.ini"))
        );
        assert!(candidates("https://exemple.com/a/b").is_none());
        assert!(candidates("https://github.com/a").is_none());
    }

    #[test]
    fn names_are_safe_file_names() {
        assert_eq!(safe_name("../../é:vil"), "é vil");
        assert_eq!(safe_name("///"), "Thème");
    }

    #[test]
    #[ignore = "demande un accès à GitHub"]
    fn imports_from_github() {
        let link = "https://github.com/spicetify/spicetify-themes/tree/master/Sleek";
        assert_eq!(import_link(link).unwrap(), "Sleek");
        assert!(load_all().iter().any(|t| t.name == "Sleek" && t.imported && t.schemes.len() > 10));
        println!("{:?}", import_link("https://github.com/catppuccin/spicetify"));
        println!("{:?}", import_link("https://github.com/spicetify/cli"));
        remove("Sleek");
        assert!(!load_all().iter().any(|t| t.name == "Sleek" && t.imported));
    }
}
