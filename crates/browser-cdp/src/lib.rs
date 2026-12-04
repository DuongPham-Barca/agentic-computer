mod origin;
mod proxy;
mod replay;
pub mod web_form;

use std::{io, path::PathBuf, time::Duration};

use agentic_core::DomObservation;
use chromiumoxide::{
    Page,
    browser::{Browser, BrowserConfig},
    error::CdpError,
};
use futures_util::StreamExt;
use tempfile::TempDir;
use thiserror::Error;
use tokio::{task::JoinHandle, time::timeout};
use url::Url;

use crate::{origin::FixtureOrigin, proxy::OriginProxy};

const BROWSER_TIMEOUT: Duration = Duration::from_secs(15);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default)]
pub struct BrowserOptions {
    pub chrome_executable: Option<PathBuf>,
    pub headed: bool,
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("fixture origin must be HTTP on 127.0.0.1 with no credentials")]
    InvalidFixtureOrigin,
    #[error("browser navigation is outside the allowed fixture origin")]
    OriginNotAllowed,
    #[error("invalid browser URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
    #[error("invalid browser configuration: {0}")]
    Configuration(String),
    #[error("browser I/O: {0}")]
    Io(#[from] io::Error),
    #[error("Chromium CDP: {0}")]
    Cdp(#[from] CdpError),
    #[error("Chromium did not expose a document URL")]
    MissingUrl,
    #[error("Chromium did not exit after shutdown")]
    ShutdownTimeout,
}

pub struct BrowserSession {
    browser: Browser,
    handler: JoinHandle<()>,
    page: Page,
    origin: FixtureOrigin,
    fixture_root: Url,
    profile: TempDir,
    _proxy: OriginProxy,
}

impl BrowserSession {
    pub async fn launch(fixture_url: &str, options: BrowserOptions) -> Result<Self, BrowserError> {
        Self::launch_inner(fixture_url, options, true).await
    }

    async fn launch_inner(
        fixture_url: &str,
        options: BrowserOptions,
        permit_network: bool,
    ) -> Result<Self, BrowserError> {
        let fixture_url = Url::parse(fixture_url)?;
        let origin = FixtureOrigin::from_url(&fixture_url)?;
        let fixture_root = fixture_url.join("/")?;
        let proxy = OriginProxy::start(permit_network.then(|| origin.clone())).await?;
        let profile = tempfile::Builder::new()
            .prefix("agentic-chromium-")
            .tempdir()?;
        let proxy_url = format!("http://{}", proxy.address);
        let mut config = BrowserConfig::builder()
            .user_data_dir(profile.path())
            .launch_timeout(BROWSER_TIMEOUT)
            .request_timeout(BROWSER_TIMEOUT)
            .arg(("proxy-server", proxy_url.as_str()))
            // Chromium would otherwise bypass the proxy for all loopback ports.
            .arg(("proxy-bypass-list", "<-loopback>"))
            .arg("disable-quic")
            .arg(("force-webrtc-ip-handling-policy", "disable_non_proxied_udp"))
            .arg(("host-resolver-rules", "MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"));
        if let Some(path) = options.chrome_executable {
            config = config.chrome_executable(path);
        }
        config = if options.headed {
            config.with_head()
        } else {
            config.new_headless_mode()
        };
        let config = config.build().map_err(BrowserError::Configuration)?;
        let (mut browser, mut events) = Browser::launch(config).await?;
        let handler = tokio::spawn(async move {
            while let Some(event) = events.next().await {
                if event.is_err() {
                    break;
                }
            }
        });

        let page = match initial_page(&browser).await {
            Ok(page) => page,
            Err(error) => {
                let _ = shutdown(&mut browser).await;
                handler.abort();
                return Err(error.into());
            }
        };
        Ok(Self {
            browser,
            handler,
            page,
            origin,
            fixture_root,
            profile,
            _proxy: proxy,
        })
    }

    pub async fn observe_form(&self, url: &str) -> Result<DomObservation, BrowserError> {
        self.navigate(url).await?;
        let observation: DomObservation = self
            .page
            .evaluate_expression(include_str!("form_snapshot.js"))
            .await?
            .into_value()
            .map_err(CdpError::from)?;
        self.require_allowed_url(&observation.url)?;
        Ok(observation)
    }

    async fn navigate(&self, url: &str) -> Result<(), BrowserError> {
        self.require_allowed_url(url)?;
        self.page.goto(url).await?;
        let url = self.page.url().await?.ok_or(BrowserError::MissingUrl)?;
        self.require_allowed_url(&url)
    }

    fn require_allowed_url(&self, url: &str) -> Result<(), BrowserError> {
        if self.origin.allows_url(&Url::parse(url)?) {
            Ok(())
        } else {
            Err(BrowserError::OriginNotAllowed)
        }
    }

    pub async fn close(mut self) -> Result<(), BrowserError> {
        let result = shutdown(&mut self.browser).await;
        self.handler.abort();
        result?;
        self.profile.close()?;
        Ok(())
    }
}

async fn initial_page(browser: &Browser) -> Result<Page, CdpError> {
    match browser.pages().await?.into_iter().next() {
        Some(page) => Ok(page),
        None => browser.new_page("about:blank").await,
    }
}

async fn shutdown(browser: &mut Browser) -> Result<(), BrowserError> {
    let _ = timeout(SHUTDOWN_TIMEOUT, browser.close()).await;
    if let Ok(status) = timeout(SHUTDOWN_TIMEOUT, browser.wait()).await {
        status?;
    } else {
        timeout(SHUTDOWN_TIMEOUT, browser.kill())
            .await
            .map_err(|_| BrowserError::ShutdownTimeout)?
            .transpose()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
