//! Bibliothèque et recherche, à travers la session librespot.

use crate::model::{PlaylistRef, Track, TrackRef};
use anyhow::{Context as _, Result, anyhow, bail};
use librespot_core::{Session, SpotifyUri, spotify_id::SpotifyId};
use librespot_protocol::{
    context::Context,
    extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery},
    extension_kind::ExtensionKind,
    metadata::{Album, Image, Track as TrackPb, image::Size},
    playlist4_external::SelectedListContent,
};
use protobuf::{EnumOrUnknown, Message};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc, time::Duration};

/// Au-delà, on s'arrête : aucune liste raisonnable n'est plus longue.
const MAX_TRACKS: usize = 10_000;
pub const BATCH: usize = 100;
const TIMEOUT: Duration = Duration::from_secs(20);

async fn timed<T, E: std::fmt::Display>(f: impl Future<Output = std::result::Result<T, E>>) -> Result<T> {
    match tokio::time::timeout(TIMEOUT, f).await {
        Ok(r) => r.map_err(|e| anyhow!("{e}")),
        Err(_) => bail!("Spotify met trop de temps à répondre"),
    }
}

pub async fn playlists(s: &Session) -> Result<Vec<PlaylistRef>> {
    let mut out: Vec<PlaylistRef> = vec![];
    let mut from = 0;
    loop {
        let bytes = timed(s.spclient().get_rootlist(from, Some(120))).await?;
        let page = SelectedListContent::parse_from_bytes(&bytes).context("liste des playlists illisible")?;
        let n = page.contents.items.len();
        out.extend(rootlist_page(&page));
        from += n;
        if n == 0 || from >= page.length() as usize || from > 5000 {
            break;
        }
    }
    Ok(out)
}

/// Les dossiers (« start-group ») sont mis à plat.
fn rootlist_page(page: &SelectedListContent) -> Vec<PlaylistRef> {
    let c = &page.contents;
    c.items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.uri().contains(":playlist:"))
        .filter_map(|(n, i)| {
            let a = &c.meta_items.get(n)?.attributes;
            let name = a.name().trim().to_string();
            let sized = a.picture_size.iter().map(|p| p.url()).find(|u| u.starts_with("https://"));
            let cover = sized.map(str::to_string).or_else(|| image_url(a.picture()));
            (!name.is_empty()).then(|| PlaylistRef { uri: i.uri().to_string(), name, cover })
        })
        .collect()
}

/// Morceaux d'une playlist, d'un album, d'un artiste, des titres likés ou d'une recherche.
pub async fn track_uris(s: &Session, uri: &str) -> Result<Vec<String>> {
    if let Some(id) = uri.strip_prefix("spotify:playlist:") {
        let id = SpotifyId::from_base62(id).map_err(|e| anyhow!("{e}"))?;
        match timed(s.spclient().get_playlist(&id)).await {
            Ok(b) => {
                let p = SelectedListContent::parse_from_bytes(&b).context("playlist illisible")?;
                let uris: Vec<_> = p.contents.items.iter().map(|i| i.uri().to_string()).collect();
                if !p.contents.truncated() || uris.is_empty() && p.length() == 0 {
                    return Ok(only_tracks(uris));
                }
            }
            Err(e) => log::warn!("playlist {uri} : {e}, essai par le contexte"),
        }
    }
    context_uris(s, uri).await
}

async fn context_uris(s: &Session, uri: &str) -> Result<Vec<String>> {
    let artist = uri.starts_with("spotify:artist:");
    let (mut uris, mut pages) = match timed(s.spclient().get_context(uri)).await {
        Ok(c) => from_context(&c),
        Err(e) => {
            // Un champ inconnu suffit à faire échouer la lecture stricte.
            log::warn!("contexte {uri} : {e}, lecture tolérante");
            let b = timed(s.spclient().get_next_page(&format!("hm://context-resolve/v1/{uri}"))).await?;
            from_json(&serde_json::from_slice(&b).context("réponse de Spotify illisible")?)
        }
    };
    if artist {
        // La suite, ce sont tous ses albums ; les titres populaires suffisent.
        pages.clear();
    }
    let mut seen = 0;
    while let Some(url) = pages.pop() {
        seen += 1;
        if uris.len() >= MAX_TRACKS || seen > 200 {
            break;
        }
        let b = timed(s.spclient().get_next_page(&url)).await?;
        let (more, next) = from_json(&serde_json::from_slice(&b).context("page illisible")?);
        uris.extend(more);
        pages.extend(next.into_iter().rev());
    }
    Ok(only_tracks(uris))
}

fn only_tracks(uris: Vec<String>) -> Vec<String> {
    uris.into_iter().filter(|u| u.starts_with("spotify:track:")).take(MAX_TRACKS).collect()
}

fn gid_uri(kind: &str, gid: &[u8]) -> Option<String> {
    Some(format!("spotify:{kind}:{}", SpotifyId::from_raw(gid).ok()?.to_base62()))
}

/// Morceaux trouvés, puis adresses des pages restantes (la dernière à lire en premier).
fn from_context(c: &Context) -> (Vec<String>, Vec<String>) {
    let mut uris = vec![];
    let mut pages = vec![];
    for p in &c.pages {
        if p.tracks.is_empty() && !p.page_url().is_empty() {
            pages.push(p.page_url().to_string());
        }
        for t in &p.tracks {
            if !t.uri().is_empty() {
                uris.push(t.uri().to_string());
            } else if let Some(u) = gid_uri("track", t.gid()) {
                uris.push(u);
            }
        }
        if !p.next_page_url().is_empty() {
            pages.push(p.next_page_url().to_string());
        }
    }
    pages.reverse();
    (uris, pages)
}

/// Même chose depuis du JSON brut : un contexte complet ou une seule page.
fn from_json(v: &Value) -> (Vec<String>, Vec<String>) {
    let single = std::slice::from_ref(v);
    let list = v["pages"].as_array().map_or(single, Vec::as_slice);
    let mut uris = vec![];
    let mut pages = vec![];
    for p in list {
        let get =
            |a: &str, b: &str| p[a].as_str().or(p[b].as_str()).filter(|s| !s.is_empty()).map(str::to_string);
        let tracks = p["tracks"].as_array().map_or(&[][..], Vec::as_slice);
        if tracks.is_empty() {
            pages.extend(get("page_url", "pageUrl"));
        }
        uris.extend(tracks.iter().filter_map(|t| t["uri"].as_str()).map(str::to_string));
        pages.extend(get("next_page_url", "nextPageUrl"));
    }
    pages.reverse();
    (uris, pages)
}

pub fn search_uri(query: &str) -> String {
    let mut out = String::from("spotify:search:");
    for b in query.trim().bytes() {
        match b {
            b' ' => out.push('+'),
            b if b.is_ascii_alphanumeric() || b"-_.".contains(&b) => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Titre, artiste, pochette… pour un lot de morceaux, dans l'ordre demandé.
pub async fn metadata(s: &Session, uris: &[String]) -> Result<Vec<TrackRef>> {
    let request = BatchedEntityRequest {
        entity_request: uris
            .iter()
            .map(|u| EntityRequest {
                entity_uri: u.clone(),
                query: vec![ExtensionQuery {
                    extension_kind: EnumOrUnknown::new(ExtensionKind::TRACK_V4),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let resp = timed(s.spclient().get_extended_metadata(request)).await?;
    let mut found: HashMap<String, TrackRef> = HashMap::new();
    for d in resp.extended_metadata.iter().flat_map(|a| &a.extension_data) {
        if let Some(data) = d.extension_data.as_ref()
            && let Ok(pb) = TrackPb::parse_from_bytes(&data.value)
        {
            found.insert(d.entity_uri.clone(), Arc::new(convert(&d.entity_uri, &pb)));
        }
    }
    Ok(uris.iter().filter_map(|u| found.get(u).cloned()).filter(|t| !t.name.is_empty()).collect())
}

fn convert(uri: &str, t: &TrackPb) -> Track {
    let album: &Album = &t.album;
    Track {
        uri: uri.to_string(),
        name: t.name().to_string(),
        artists: t.artist.iter().map(|a| a.name()).collect::<Vec<_>>().join(", "),
        main_artist: t.artist.first().map(|a| a.name().to_string()).unwrap_or_default(),
        artist_uri: t.artist.first().and_then(|a| gid_uri("artist", a.gid())).unwrap_or_default(),
        album: album.name().to_string(),
        album_uri: gid_uri("album", album.gid()).unwrap_or_default(),
        cover_small: cover(&album.cover_group.image, Size::SMALL),
        cover_large: cover(&album.cover_group.image, Size::DEFAULT),
        cover_xl: cover(&album.cover_group.image, Size::LARGE),
        duration_ms: t.duration().max(0) as u32,
        explicit: t.explicit(),
    }
}

fn cover(images: &[Image], size: Size) -> Option<String> {
    let img = images.iter().find(|i| i.size() == size).or(images.first())?;
    image_url(img.file_id())
}

fn image_url(id: &[u8]) -> Option<String> {
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    (!hex.is_empty()).then(|| format!("https://i.scdn.co/image/{hex}"))
}

/// Pochette du premier morceau, pour une playlist sans image.
pub async fn first_cover(s: &Session, uri: &str) -> Result<Option<String>> {
    let mut uris = track_uris(s, uri).await?;
    uris.truncate(1);
    if uris.is_empty() {
        return Ok(None);
    }
    Ok(metadata(s, &uris).await?.first().and_then(|t| t.cover_large.clone()))
}

pub fn parse_uri(uri: &str) -> Option<SpotifyUri> {
    SpotifyUri::from_uri(uri).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_queries_are_encoded() {
        assert_eq!(search_uri(" daft punk "), "spotify:search:daft+punk");
        assert_eq!(search_uri("été/a+b"), "spotify:search:%C3%A9t%C3%A9%2Fa%2Bb");
    }

    #[test]
    fn json_contexts_and_pages() {
        let v = serde_json::json!({"pages":[
            {"tracks":[{"uri":"spotify:track:a"},{"uri":"spotify:episode:b"}],"next_page_url":"hm://n"},
            {"page_url":"hm://p"}]});
        let (u, p) = from_json(&v);
        assert_eq!(only_tracks(u), ["spotify:track:a"]);
        assert_eq!(p, ["hm://p", "hm://n"]);
        let (u, p) = from_json(&serde_json::json!({"tracks":[{"uri":"spotify:track:c"}]}));
        assert_eq!((u.len(), p.len()), (1, 0));
    }

    #[test]
    fn track_conversion() {
        let mut t = TrackPb::new();
        t.set_name("Nuit".into());
        t.set_duration(123_000);
        let mut a = librespot_protocol::metadata::Artist::new();
        a.set_name("Un".into());
        a.set_gid(vec![1; 16]);
        t.artist.push(a.clone());
        a.set_name("Deux".into());
        t.artist.push(a);
        let mut i = Image::new();
        i.set_file_id(vec![0xab, 0x01]);
        i.set_size(Size::SMALL);
        t.album.mut_or_insert_default().cover_group.mut_or_insert_default().image.push(i);
        let c = convert("spotify:track:x", &t);
        assert_eq!((c.artists.as_str(), c.main_artist.as_str()), ("Un, Deux", "Un"));
        assert_eq!(c.cover_small.as_deref(), Some("https://i.scdn.co/image/ab01"));
        assert!(c.artist_uri.starts_with("spotify:artist:") && c.duration_ms == 123_000);
    }
}
