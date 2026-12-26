//! Paroles synchronisées, depuis la base communautaire LRCLIB. Quand elle a
//! les temps mot à mot (format Lyricsfile), on les prend ; sinon, ligne à ligne.

use crate::{model::Track, net};
use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Word {
    /// Mot ou syllabe, avec l'espace qui le suit s'il y en a un.
    pub text: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub start: u32,
    pub end: u32,
    pub text: String,
    /// Vide si seule la ligne est calée.
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub instrumental: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    id: i64,
    duration: Option<f64>,
    instrumental: bool,
    has_word_sync: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
    lyricsfile: Option<String>,
}

const API: &str = "https://lrclib.net/api";

/// Renvoie des paroles vides si le morceau n'est pas dans la base.
pub fn fetch(t: &Track) -> anyhow::Result<Lyrics> {
    let secs = (t.duration_ms / 1000).to_string();
    let exact: Option<Entry> = net::get_json(
        &format!("{API}/get"),
        &[
            ("artist_name", &t.main_artist),
            ("track_name", &t.name),
            ("album_name", &t.album),
            ("duration", &secs),
        ],
    )?;
    if let Some(l) = exact.as_ref().and_then(word_synced) {
        return Ok(l);
    }
    let wanted = f64::from(t.duration_ms) / 1000.0;
    let near = |e: &Entry, s: f64| e.duration.is_some_and(|d| (d - wanted).abs() <= s);
    let query = [("artist_name", t.main_artist.as_str()), ("track_name", clean_title(&t.name))];
    // Une autre fiche du même enregistrement a peut-être le mot à mot. Un écart
    // de durée plus grand trahirait un montage différent, donc des temps faux.
    let found = net::get_json::<Vec<Entry>>(&format!("{API}/v2/search"), &query)
        .map_err(|e| log::debug!("recherche mot à mot : {e:#}"))
        .ok()
        .flatten()
        .unwrap_or_default();
    if let Some(best) = found.iter().find(|e| e.has_word_sync && near(e, 1.5))
        && let Ok(Some(full)) = net::get_json::<Entry>(&format!("{API}/get/{}", best.id), &[])
        && let Some(l) = word_synced(&full)
    {
        return Ok(l);
    }
    if let Some(e) = &exact
        && (e.synced_lyrics.is_some() || e.instrumental)
    {
        return Ok(convert(e, t.duration_ms));
    }
    let list: Vec<Entry> = net::get_json(&format!("{API}/search"), &query)?.unwrap_or_default();
    let best = list
        .iter()
        .find(|e| near(e, 3.0) && e.synced_lyrics.is_some())
        .or(exact.as_ref())
        .or_else(|| list.iter().find(|e| near(e, 3.0) && e.plain_lyrics.is_some()));
    Ok(best.map(|e| convert(e, t.duration_ms)).unwrap_or_default())
}

fn word_synced(e: &Entry) -> Option<Lyrics> {
    let l = parse_lyricsfile(e.lyricsfile.as_deref()?)?;
    l.lines.iter().any(|l| !l.words.is_empty()).then_some(l)
}

fn convert(e: &Entry, duration_ms: u32) -> Lyrics {
    if let Some(s) = &e.synced_lyrics {
        let lines = parse_lrc(s, duration_ms);
        if !lines.is_empty() {
            return Lyrics { lines, synced: true, instrumental: false };
        }
    }
    let lines = e.plain_lyrics.iter().flat_map(|s| s.lines());
    let lines = lines.map(|l| Line { text: l.trim().to_string(), ..Default::default() });
    Lyrics { lines: lines.collect(), synced: false, instrumental: e.instrumental }
}

/// « Titre - Remastered 2011 » et « Titre (feat. X) » deviennent « Titre ».
fn clean_title(name: &str) -> &str {
    let mut end = name.len();
    for sep in [" - ", " (feat", " (with", " [feat", " (Remaster"] {
        if let Some(i) = name.find(sep).filter(|&i| i > 0) {
            end = end.min(i);
        }
    }
    &name[..end]
}

#[derive(Deserialize)]
struct FileDoc {
    version: String,
    #[serde(default)]
    lines: Option<Vec<FileLine>>,
}
#[derive(Deserialize)]
struct FileLine {
    #[serde(default)]
    text: String,
    start_ms: u32,
    end_ms: Option<u32>,
    #[serde(default)]
    words: Option<Vec<FileWord>>,
}
#[derive(Deserialize)]
struct FileWord {
    text: String,
    start_ms: u32,
    end_ms: Option<u32>,
}

/// Format Lyricsfile 1.0 (YAML) : <https://github.com/tranxuanthang/lyricsfile>.
fn parse_lyricsfile(text: &str) -> Option<Lyrics> {
    if text.len() > 1 << 20 {
        return None;
    }
    let doc: FileDoc = serde_yaml_ng::from_str(text).map_err(|e| log::debug!("lyricsfile : {e}")).ok()?;
    if doc.version != "1.0" {
        return None;
    }
    let mut src = doc.lines?;
    src.sort_by_key(|l| l.start_ms);
    let mut lines: Vec<Line> = vec![];
    for (i, l) in src.iter().enumerate() {
        if l.text.trim().is_empty() {
            continue;
        }
        let raw = l.words.as_deref().unwrap_or_default();
        let last = raw.iter().filter_map(|w| w.end_ms).max();
        let end = l.end_ms.or(last).unwrap_or_else(|| {
            let next = src.get(i + 1).map_or(u32::MAX, |n| n.start_ms);
            guess_end(l.start_ms, &l.text, next)
        });
        let end = end.max(l.start_ms + 1);
        let mut words: Vec<Word> = vec![];
        for (k, w) in raw.iter().enumerate() {
            let stop = w.end_ms.or(raw.get(k + 1).map(|n| n.start_ms)).unwrap_or(end);
            if w.text.trim().is_empty() {
                // Une espace seule se rattache au mot précédent.
                if let Some(p) = words.last_mut() {
                    p.text.push_str(&w.text);
                }
                continue;
            }
            words.push(Word { text: w.text.clone(), start: w.start_ms, end: stop.max(w.start_ms + 1) });
        }
        lines.push(Line { start: l.start_ms, end, text: l.text.trim().to_string(), words });
    }
    (!lines.is_empty()).then_some(Lyrics { lines, synced: true, instrumental: false })
}

/// Fin probable d'une ligne quand la base ne la donne pas.
fn guess_end(start: u32, text: &str, next: u32) -> u32 {
    let sung = 900 + 110 * text.chars().count() as u32;
    next.min(start.saturating_add(sung)).max(start + 1)
}

pub fn parse_lrc(text: &str, duration_ms: u32) -> Vec<Line> {
    let mut raw = vec![];
    for line in text.lines() {
        let mut rest = line.trim();
        let mut stamps = vec![];
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match parse_stamp(tag) {
                Some(ms) => stamps.push(ms),
                None => break,
            }
            rest = after.trim_start();
        }
        raw.extend(stamps.into_iter().map(|ms| (ms, rest.trim().to_string())));
    }
    raw.sort_by_key(|l| l.0);
    let mut out = vec![];
    for (i, (start, text)) in raw.iter().enumerate() {
        // Une ligne vide marque la fin de la précédente.
        if text.is_empty() {
            continue;
        }
        let end = match raw.get(i + 1) {
            Some((next, t)) if t.is_empty() => *next,
            Some((next, _)) => guess_end(*start, text, *next),
            None => guess_end(*start, text, duration_ms.max(start + 1)),
        };
        out.push(Line { start: *start, end: end.max(start + 1), text: text.clone(), words: vec![] });
    }
    out
}

fn parse_stamp(s: &str) -> Option<u32> {
    let (m, s) = s.split_once(':')?;
    let secs: f64 = s.trim().replace(':', ".").parse().ok()?;
    let mins: u32 = m.trim().parse().ok()?;
    (0.0..60.0).contains(&secs).then(|| mins * 60_000 + (secs * 1000.0).round() as u32)
}

impl Line {
    /// Répartit la durée de la ligne entre ses mots, selon leur longueur.
    pub fn estimated_words(&self) -> Vec<Word> {
        let parts: Vec<&str> = self.text.split_inclusive(' ').collect();
        let weight = |s: &str| s.trim().chars().count() as f32 + 1.5;
        let total: f32 = parts.iter().map(|p| weight(p)).sum();
        // La voix finit en général un peu avant la ligne suivante.
        let span = (self.end - self.start) as f32 * 0.92;
        let mut at = 0.0;
        parts
            .iter()
            .map(|p| {
                let start = self.start + (at / total * span) as u32;
                at += weight(p);
                let end = self.start + (at / total * span) as u32;
                Word { text: p.to_string(), start, end: end.max(start + 1) }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parsing() {
        let l = parse_lrc(
            "[ar:Moi]\n[00:12.50]Un\n[01:02.345] Trois\n[00:14.00]\n[00:20.00][00:40.00]Deux\n\nrien",
            90_000,
        );
        let got: Vec<_> = l.iter().map(|l| (l.start, l.text.as_str())).collect();
        assert_eq!(got, [(12_500, "Un"), (20_000, "Deux"), (40_000, "Deux"), (62_345, "Trois")]);
        assert_eq!(l[0].end, 14_000);
        assert!(l.iter().all(|l| l.end > l.start && l.words.is_empty()));
    }

    #[test]
    fn lyricsfile_with_and_without_words() {
        let y = "version: '1.0'\nmetadata: {title: 'T', artist: 'A'}\nlines:\n  - text: 'Stay until'\n    \
                 start_ms: 4200\n    end_ms: 6800\n    words:\n      - {text: 'Stay ', start_ms: 4200, end_ms: 4800}\n      \
                 - {text: 'un', start_ms: 4900}\n      - {text: 'til', start_ms: 5200}\n  - text: 'Next'\n    start_ms: 9000\n";
        let l = parse_lyricsfile(y).unwrap();
        let w: Vec<_> = l.lines[0].words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
        assert_eq!(w, [("Stay ", 4200, 4800), ("un", 4900, 5200), ("til", 5200, 6800)]);
        assert!(l.lines[1].words.is_empty() && l.lines[1].end > 9000);
        assert!(parse_lyricsfile("version: '2.0'\nlines: []").is_none());
        assert!(parse_lyricsfile("n'importe: [quoi").is_none());
    }

    #[test]
    fn estimated_words_cover_the_line() {
        let l = Line { start: 1000, end: 3000, text: "un deux trois".into(), words: vec![] };
        let w = l.estimated_words();
        assert_eq!(w.iter().map(|w| w.text.as_str()).collect::<String>(), l.text);
        assert_eq!(w[0].start, 1000);
        assert!(w.windows(2).all(|p| p[0].end <= p[1].start + 1) && w[2].end <= 3000);
    }

    #[test]
    fn titles_are_cleaned() {
        assert_eq!(clean_title("Été - Remastered 2011"), "Été");
        assert_eq!(clean_title("Nuit (feat. X)"), "Nuit");
        assert_eq!(clean_title("Seul"), "Seul");
    }
}
