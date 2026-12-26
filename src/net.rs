//! Requêtes HTTP simples (paroles et pochettes).

use serde::de::DeserializeOwned;
use std::{sync::LazyLock, time::Duration};
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent(concat!("Lueur/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
});

/// `None` si le serveur répond 404.
pub fn get_json<T: DeserializeOwned>(url: &str, query: &[(&str, &str)]) -> anyhow::Result<Option<T>> {
    let mut resp = AGENT.get(url).query_pairs(query.iter().copied()).call()?;
    match resp.status().as_u16() {
        200 => Ok(Some(resp.body_mut().read_json()?)),
        404 => Ok(None),
        s => anyhow::bail!(t!("le serveur a répondu {}", s)),
    }
}

pub fn get_bytes(url: &str) -> anyhow::Result<Vec<u8>> {
    let mut resp = AGENT.get(url).call()?;
    anyhow::ensure!(resp.status().is_success(), t!("le serveur a répondu {}", resp.status()));
    Ok(resp.body_mut().with_config().limit(8 << 20).read_to_vec()?)
}

/// Petit fichier texte ; `None` si le serveur répond 404.
pub fn get_text(url: &str) -> anyhow::Result<Option<String>> {
    let mut resp = AGENT.get(url).call()?;
    match resp.status().as_u16() {
        200 => Ok(Some(resp.body_mut().with_config().limit(512 << 10).read_to_string()?)),
        404 => Ok(None),
        s => anyhow::bail!(t!("le serveur a répondu {}", s)),
    }
}

/// Téléchargement volumineux ; `progress` reçoit la part faite, de 0 à 1.
pub fn download(url: &str, max: u64, progress: impl Fn(f32)) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let mut resp = AGENT.get(url).config().timeout_global(Some(Duration::from_secs(600))).build().call()?;
    anyhow::ensure!(resp.status().is_success(), t!("le serveur a répondu {}", resp.status()));
    let total = resp.body().content_length().unwrap_or(0);
    let mut reader = resp.body_mut().with_config().limit(max).reader();
    let mut out = Vec::with_capacity(total.min(max) as usize);
    let mut buf = vec![0; 64 << 10];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if total > 0 {
            progress(out.len() as f32 / total as f32);
        }
    }
    anyhow::ensure!(total == 0 || out.len() as u64 == total, t!("téléchargement interrompu"));
    Ok(out)
}
