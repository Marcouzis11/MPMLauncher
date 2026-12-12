use crate::progress::{self, Meter, Progress};
use anyhow::{Context, Result, ensure};
use serde::de::DeserializeOwned;
use std::{io::Read, path::Path, time::Duration};
use tempfile::NamedTempFile;
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};

pub fn agent() -> Agent {
    Agent::config_builder()
        .user_agent("MPMLauncher/0.1")
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .into()
}

pub fn json<T: DeserializeOwned>(http: &Agent, url: &str) -> Result<T> {
    let mut reply = http
        .get(url)
        .call()
        .context("No se pudo consultar el catálogo remoto")?;
    parse_json(reply.body_mut().as_reader())
}

pub fn parse_json<T: DeserializeOwned>(reader: impl Read) -> Result<T> {
    let limit = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "El archivo JSON supera los 8 MiB"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn https(url: &str) -> Result<()> {
    let uri: ureq::http::Uri = url.parse().context("URL inválida")?;
    ensure!(
        uri.scheme_str() == Some("https")
            && uri.host().is_some()
            && !uri.authority().unwrap().as_str().contains('@'),
        "Solo se admiten descargas HTTPS"
    );
    Ok(())
}

pub fn download(http: &Agent, url: &str, folder: &Path, label: &str) -> Result<NamedTempFile> {
    download_progress(http, url, folder, label, &|_| {})
}

pub fn download_progress(
    http: &Agent,
    url: &str,
    folder: &Path,
    label: &str,
    report: &impl Fn(Progress),
) -> Result<NamedTempFile> {
    https(url)?;
    let mut reply = http
        .get(url)
        .config()
        .timeout_recv_body(Some(Duration::from_secs(3600)))
        .build()
        .call()
        .map_err(|error| match error {
            ureq::Error::StatusCode(status) => {
                anyhow::anyhow!("Error HTTP {status} al descargar {label}")
            }
            _ => anyhow::anyhow!("Error de red al descargar {label}"),
        })?;
    let total = reply
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
    let mut meter = Meter::new(total);
    let mut output = NamedTempFile::new_in(folder)?;
    report(meter.snapshot());
    progress::copy(reply.body_mut().as_reader(), &mut output, &mut |amount| {
        if let Some(progress) = meter.advance(amount) {
            report(progress);
        }
    })
    .with_context(|| format!("Descarga incompleta: {label}"))?;
    report(meter.snapshot());
    Ok(output)
}
