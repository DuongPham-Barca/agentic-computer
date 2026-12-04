use axum::http::{Uri, uri::Authority};
use url::Url;

use crate::BrowserError;

#[derive(Clone)]
pub(crate) struct FixtureOrigin {
    authority: Authority,
}

impl FixtureOrigin {
    pub(crate) fn from_url(url: &Url) -> Result<Self, BrowserError> {
        let Some(port) = url.port_or_known_default() else {
            return Err(BrowserError::InvalidFixtureOrigin);
        };
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || !url.username().is_empty()
            || url.password().is_some()
            || port == 0
        {
            return Err(BrowserError::InvalidFixtureOrigin);
        }

        let authority = format!("127.0.0.1:{port}")
            .parse()
            .expect("numeric loopback address and port form a valid authority");
        Ok(Self { authority })
    }

    pub(crate) fn allows_url(&self, url: &Url) -> bool {
        Self::from_url(url).is_ok_and(|other| other.authority == self.authority)
    }

    pub(crate) fn upstream_uri(&self, uri: &Uri) -> Option<Uri> {
        let authority = uri.authority()?;
        if uri.scheme_str() != Some("http")
            || authority.host() != "127.0.0.1"
            || authority.port_u16().unwrap_or(80) != self.authority.port_u16()?
        {
            return None;
        }

        Uri::builder()
            .scheme("http")
            .authority(self.authority.clone())
            .path_and_query(uri.path_and_query()?.clone())
            .build()
            .ok()
    }
}
