//! Downloads pictures from Discord's file servers.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use http_body_util::{BodyExt, Empty, Limited};
use hyper::{Request, StatusCode, Uri, body::Bytes, header};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};

use crate::{ApiError, Endpoints, crypto};

/// Nothing larger is kept in memory. Discord makes pictures small on request,
/// so this is only a limit for wrong answers.
const MAX_SIZE: usize = 16 * 1024 * 1024;

const TIMEOUT: Duration = Duration::from_secs(30);

const USER_AGENT: &str = concat!("FreePhoenix/", env!("CARGO_PKG_VERSION"));

type HttpClient = Client<HttpsConnector<HttpConnector>, Empty<Bytes>>;

/// Downloads without the token: the addresses are public to anyone who knows
/// them. Only Discord's own servers are asked, because other sites would learn
/// the network address of the user.
#[derive(Clone)]
pub struct Files {
    /// Host and port of an HTTP server without TLS that replaces all others.
    replacement: Option<String>,
    client: Arc<OnceLock<Option<HttpClient>>>,
}

impl Files {
    pub fn new(endpoints: &Endpoints) -> Self {
        Self {
            replacement: endpoints.files.clone(),
            client: Arc::default(),
        }
    }

    /// Downloads a picture that fills a box of this size in pixels. The result
    /// can still be larger. Must run inside a tokio runtime.
    pub async fn picture(&self, url: &str, width: u32, height: u32) -> Result<Bytes, ApiError> {
        let address = sized_address(url, width, height)
            .ok_or_else(|| ApiError::Refused("not a picture of Discord".to_owned()))?;
        let uri = match &self.replacement {
            Some(host) => format!("http://{host}/files/{address}"),
            None => format!("https://{address}"),
        };
        let uri: Uri = uri.parse().map_err(|_| unexpected("a wrong address"))?;
        tokio::time::timeout(TIMEOUT, self.download(uri))
            .await
            .unwrap_or(Err(ApiError::Network))
    }

    async fn download(&self, uri: Uri) -> Result<Bytes, ApiError> {
        let client = self
            .client
            .get_or_init(new_client)
            .as_ref()
            .ok_or_else(|| unexpected("no secure connections on this computer"))?;
        let request = Request::get(uri)
            .header(header::USER_AGENT, USER_AGENT)
            .body(Empty::new())
            .map_err(|_| unexpected("a wrong address"))?;
        // Redirects are not followed: they could lead to another site.
        let response = client
            .request(request)
            .await
            .map_err(|_| ApiError::Network)?;
        if response.status() != StatusCode::OK {
            return Err(ApiError::Refused(format!("status {}", response.status())));
        }
        let body = Limited::new(response.into_body(), MAX_SIZE);
        Ok(body
            .collect()
            .await
            .map_err(|_| ApiError::Network)?
            .to_bytes())
    }
}

fn unexpected(reason: &str) -> ApiError {
    ApiError::Unexpected(reason.to_owned())
}

fn new_client() -> Option<HttpClient> {
    let connector = HttpsConnectorBuilder::new()
        .with_provider_and_platform_verifier(crypto::provider())
        .inspect_err(|error| tracing::error!(%error, "cannot prepare TLS"))
        .ok()?
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build();
    Some(Client::builder(TokioExecutor::new()).build(connector))
}

/// Whether the address belongs to Discord's file servers or its proxy.
pub(crate) fn is_discord_file(url: &str) -> bool {
    split(url).is_some()
}

/// Host and the rest, for addresses that may be downloaded.
fn split(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let is_proxy = host.strip_suffix(".discordapp.net").is_some_and(|name| {
        name.bytes()
            .all(|it| it.is_ascii_alphanumeric() || it == b'-')
    });
    (host == "cdn.discordapp.com" || is_proxy).then_some((host, path))
}

/// The address without `https://` that makes Discord shrink the picture.
fn sized_address(url: &str, width: u32, height: u32) -> Option<String> {
    let (host, path) = split(url)?;
    // Attachments have a signature here already.
    let separator = if path.contains('?') { '&' } else { '?' };
    Some(if host == "cdn.discordapp.com" {
        // Avatars and icons come in powers of two.
        let size = width.max(height).clamp(16, 4096).next_power_of_two();
        format!("{host}{path}{separator}size={size}")
    } else {
        format!("{host}{path}{separator}format=webp&width={width}&height={height}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_size_that_is_needed() {
        let address = |url| sized_address(url, 100, 60);
        assert_eq!(
            address("https://cdn.discordapp.com/avatars/1/a.webp").unwrap(),
            "cdn.discordapp.com/avatars/1/a.webp?size=128"
        );
        assert_eq!(
            address("https://media.discordapp.net/attachments/1/2/a.png?ex=1&hm=2").unwrap(),
            "media.discordapp.net/attachments/1/2/a.png?ex=1&hm=2&format=webp&width=100&height=60"
        );
    }

    #[test]
    fn other_sites_are_never_asked() {
        for url in [
            "http://cdn.discordapp.com/a.png",
            "https://example.com/a.png",
            "https://cdn.discordapp.com.example.com/a.png",
            "https://example.com/.discordapp.net/a.png",
            "https://user@media.discordapp.net/a.png",
            "https://example.com#.discordapp.net/a.png",
            "https://media.discordapp.net:99/a.png",
            "https://cdn.discordapp.com",
        ] {
            assert!(!is_discord_file(url), "{url}");
        }
        assert!(is_discord_file("https://images-ext-1.discordapp.net/a.png"));
    }
}
