//! Load HTML with a pinned client and inspect it in an isolated Chromium DOM.
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

use agentic_core::{
    replay::{ApprovalField, ApprovalRequest, Receipt, ReplayBrowser, SubmitResult},
    web_form::{ConfirmationMode, WebField, WebWorkflow},
};
use chromiumoxide::{
    cdp::js_protocol::runtime::{CallArgument, CallFunctionOnParams},
    error::CdpError,
};
use reqwest::{
    Client, Response, StatusCode,
    header::{CONTENT_TYPE, LOCATION, ORIGIN},
    redirect, retry,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use thiserror::Error;
use url::{Host, Url};

use crate::{BrowserError, BrowserOptions, BrowserSession};

const MAX_HTML: usize = 1_048_576;

#[derive(Debug, Error)]
pub enum WebFormError {
    #[error("Chỉ hỗ trợ URL HTTPS công khai hoặc cổng HTTP 127.0.0.1 đã được cấu hình.")]
    InvalidUrl,
    #[error("URL HTTPS phải phân giải tới địa chỉ IPv4 công khai.")]
    Address,
    #[error("Không thể đọc trang HTML UTF-8 trong giới hạn 1 MiB.")]
    Html,
    #[error("Trang trả mã HTTP {0}.")]
    HttpStatus(StatusCode),
    #[error("Đích chuyển hướng nằm ngoài origin hoặc không được hỗ trợ.")]
    Redirect,
    #[error("Biểu mẫu hoặc đích gửi đã thay đổi. Hãy tạo workflow mới.")]
    ContractChanged,
    #[error(
        "Dấu hiệu thành công phải là một dòng dài 3–160 ký tự và chưa xuất hiện trên trang form."
    )]
    Confirmation,
    #[error("Dữ liệu gửi chứa dấu hiệu thành công. Hãy dùng dấu hiệu khác.")]
    Echo,
    #[error("Không thể kết nối tới form web: {0}")]
    Transport(#[from] reqwest::Error),
    #[error(transparent)]
    Browser(#[from] BrowserError),
}

pub fn form_url(raw: &str, local_port: Option<u16>) -> Result<Url, WebFormError> {
    let url = Url::parse(raw).map_err(|_| WebFormError::InvalidUrl)?;
    let local = url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port_or_known_default() == local_port
        && local_port.is_some_and(|port| port > 0);
    let public = url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && matches!(url.host(), Some(Host::Domain(_)) | Some(Host::Ipv4(_)));
    if (!local && !public)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || raw.len() > 2048
    {
        return Err(WebFormError::InvalidUrl);
    }
    Ok(url)
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
}

pub fn confirmation_text(value: &str) -> Result<String, WebFormError> {
    let text = normalized(value);
    if value.contains(['\r', '\n']) || !(3..=160).contains(&text.chars().count()) {
        return Err(WebFormError::Confirmation);
    }
    Ok(text)
}

fn normalized(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn client(url: &Url) -> Result<Client, WebFormError> {
    let builder = Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .cookie_store(true);
    if url.scheme() == "http" {
        return Ok(builder.build()?);
    }
    let host = url.host_str().ok_or(WebFormError::Address)?;
    let addresses =
        tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| WebFormError::Address)?
            .map_err(|_| WebFormError::Address)?;
    let mut pinned = Vec::new();
    for address in addresses {
        if let SocketAddr::V4(address) = address {
            if !public_ipv4(*address.ip()) {
                return Err(WebFormError::Address);
            }
            pinned.push(SocketAddr::V4(address));
        }
    }
    if pinned.is_empty() {
        return Err(WebFormError::Address);
    }
    Ok(builder.resolve_to_addrs(host, &pinned).build()?)
}

#[derive(Clone, Debug, Default)]
pub struct WebFormTarget {
    pub action: Option<String>,
    pub form_id: Option<String>,
    pub confirmation_mode: ConfirmationMode,
}

#[derive(Deserialize)]
pub struct InspectedForm {
    pub action: String,
    #[serde(default)]
    pub form_id: Option<String>,
    pub fields: Vec<WebField>,
    existing_confirmation: bool,
}

#[derive(Deserialize)]
struct FormResponse {
    confirmed: bool,
    reasons: Vec<String>,
}

impl FormResponse {
    fn rejection(self, status: StatusCode) -> Option<Vec<String>> {
        if self.confirmed {
            return None;
        }
        if !self.reasons.is_empty() {
            return Some(self.reasons);
        }
        (status == StatusCode::UNPROCESSABLE_ENTITY)
            .then(|| vec!["Website trả HTTP 422 và không nêu trường cần sửa.".to_owned()])
    }
}

pub struct WebFormSession {
    client: Client,
    parser: BrowserSession,
    url: Url,
    source: String,
    form: InspectedForm,
    success_text: String,
    target: WebFormTarget,
    id: String,
    values: BTreeMap<String, String>,
    pending: Option<ApprovalRequest>,
    verified: Option<Receipt>,
}

impl WebFormSession {
    pub async fn open(
        url: Url,
        success_text: String,
        id: String,
        options: BrowserOptions,
    ) -> Result<Self, WebFormError> {
        Self::open_with_target(url, success_text, WebFormTarget::default(), id, options).await
    }

    pub async fn open_with_target(
        url: Url,
        success_text: String,
        target: WebFormTarget,
        id: String,
        options: BrowserOptions,
    ) -> Result<Self, WebFormError> {
        let client = client(&url).await?;
        let response = read_get(&client, &url).await?;
        let url = response.url().clone();
        let source = read_html(response).await?;
        // The renderer is isolated from the site and all other network destinations.
        let parser = BrowserSession::launch_inner("http://127.0.0.1:1/", options, false).await?;
        let form: Result<InspectedForm, WebFormError> = inspect(
            &parser,
            "inspect",
            &source,
            &url,
            Value::Null,
            &success_text,
            &target,
        )
        .await;
        let form = match form {
            Ok(form) if !form.existing_confirmation => form,
            result => {
                let _ = parser.close().await;
                return Err(result.err().unwrap_or(WebFormError::Confirmation));
            }
        };
        let resolved_target = WebFormTarget {
            action: Some(form.action.clone()),
            form_id: form.form_id.clone(),
            confirmation_mode: target.confirmation_mode,
        };
        Ok(Self {
            client,
            parser,
            url,
            source,
            form,
            success_text,
            target: resolved_target,
            id,
            values: BTreeMap::new(),
            pending: None,
            verified: None,
        })
    }

    pub fn fields(&self) -> &[WebField] {
        &self.form.fields
    }

    pub fn action(&self) -> &str {
        &self.form.action
    }

    pub fn form_id(&self) -> Option<&str> {
        self.form.form_id.as_deref()
    }

    pub fn require_contract(&self, workflow: &WebWorkflow) -> Result<(), WebFormError> {
        if self.form.action != workflow.action
            || self.form.form_id != workflow.form_id
            || self.form.fields != workflow.fields
        {
            return Err(WebFormError::ContractChanged);
        }
        Ok(())
    }

    pub async fn close(self) -> Result<(), WebFormError> {
        self.parser.close().await?;
        Ok(())
    }
}

async fn read_get(client: &Client, start: &Url) -> Result<Response, WebFormError> {
    let mut url = start.clone();
    for _ in 0..4 {
        let response = client.get(url.clone()).send().await?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        url = redirect_target(&response, start)?;
    }
    Err(WebFormError::Redirect)
}

fn redirect_target(response: &Response, start: &Url) -> Result<Url, WebFormError> {
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(WebFormError::Redirect)?;
    let target = response
        .url()
        .join(location)
        .map_err(|_| WebFormError::Redirect)?;
    if target.origin() != start.origin()
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return Err(WebFormError::Redirect);
    }
    Ok(target)
}

async fn read_html(response: Response) -> Result<String, WebFormError> {
    if !response.status().is_success() {
        return Err(WebFormError::HttpStatus(response.status()));
    }
    read_html_body(response).await
}

async fn read_html_body(mut response: Response) -> Result<String, WebFormError> {
    if !response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|media| media.trim().eq_ignore_ascii_case("text/html"))
        })
    {
        return Err(WebFormError::Html);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > MAX_HTML {
            return Err(WebFormError::Html);
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| WebFormError::Html)
}

async fn inspect<T: DeserializeOwned>(
    parser: &BrowserSession,
    mode: &str,
    source: &str,
    url: &Url,
    values: Value,
    success_text: &str,
    target: &WebFormTarget,
) -> Result<T, WebFormError> {
    let mut call =
        CallFunctionOnParams::builder().function_declaration(include_str!("web_form.js"));
    let options = json!({
        "match_mode": target.confirmation_mode.as_str(),
        "target_action": target.action,
        "target_form_id": target.form_id,
    });
    for value in [
        json!(mode),
        json!(source),
        json!(url.as_str()),
        values,
        json!(success_text),
        options,
    ] {
        call = call.argument(CallArgument::builder().value(value).build());
    }
    let call = call.build().map_err(BrowserError::Configuration)?;
    let result = parser
        .page
        .evaluate_function(call)
        .await
        .map_err(BrowserError::from)?;
    Ok(result
        .into_value()
        .map_err(CdpError::from)
        .map_err(BrowserError::from)?)
}

impl ReplayBrowser for WebFormSession {
    type Error = WebFormError;

    async fn navigate_form(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn fill(&mut self, field: &str, value: &str) -> Result<(), Self::Error> {
        self.values.insert(field.to_owned(), value.to_owned());
        Ok(())
    }

    async fn prepare_submit(&mut self) -> Result<ApprovalRequest, Self::Error> {
        let fields: Vec<ApprovalField> = inspect(
            &self.parser,
            "payload",
            &self.source,
            &self.url,
            json!(self.values),
            &self.success_text,
            &self.target,
        )
        .await?;
        if fields
            .iter()
            .any(|field| normalized(&field.value).contains(&self.success_text))
        {
            return Err(WebFormError::Echo);
        }
        let approval = ApprovalRequest {
            destination: self.form.action.clone(),
            request_id: self.id.clone(),
            name: String::new(),
            description: String::new(),
            fields,
        };
        self.pending = Some(approval.clone());
        Ok(approval)
    }

    async fn submit(&mut self, approval: &ApprovalRequest) -> Result<SubmitResult, Self::Error> {
        // Consume the exact method, destination and payload that were approved.
        let Some(snapshot) = self.pending.take().filter(|snapshot| snapshot == approval) else {
            return Ok(SubmitResult::Changed);
        };
        let payload: Vec<_> = snapshot
            .fields
            .iter()
            .map(|field| (&field.name, &field.value))
            .collect();
        let mut response = self
            .client
            .post(&snapshot.destination)
            .header(ORIGIN, self.url.origin().ascii_serialization())
            .form(&payload)
            .send()
            .await?;
        if matches!(response.status(), StatusCode::SEE_OTHER | StatusCode::FOUND) {
            let target = redirect_target(&response, &self.url)?;
            response = read_get(&self.client, &target).await?;
        }
        let url = response.url().clone();
        let status = response.status();
        if !(status.is_success()
            || matches!(
                status,
                StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
            ))
        {
            return Err(WebFormError::HttpStatus(status));
        }
        let html = read_html_body(response).await?;
        let outcome: FormResponse = inspect(
            &self.parser,
            "receipt",
            &html,
            &url,
            Value::Null,
            &self.success_text,
            &self.target,
        )
        .await?;
        if status.is_success() && outcome.confirmed && outcome.reasons.is_empty() {
            self.verified = Some(Receipt {
                receipt_id: format!("WEB-{}", self.id),
                request_id: snapshot.request_id,
                fields: snapshot.fields,
                name: String::new(),
                description: String::new(),
            });
        } else if let Some(reasons) = outcome.rejection(status) {
            return Ok(SubmitResult::ValidationRejected(reasons));
        }
        Ok(SubmitResult::Dispatched)
    }

    async fn read_receipt(&mut self) -> Result<Option<Receipt>, Self::Error> {
        Ok(self.verified.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_form_urls_only_allow_public_https_or_the_explicit_local_port() {
        assert!(form_url("https://example.com/form", None).is_ok());
        assert!(form_url("http://127.0.0.1:3000/form", Some(3000)).is_ok());
        for url in [
            "http://127.0.0.1:8080/form",
            "http://example.com/form",
            "https://user@example.com/form",
            "https://example.com:8443/form",
            "https://example.com/form#fragment",
        ] {
            assert!(form_url(url, Some(3000)).is_err(), "{url}");
        }
        for address in [
            "127.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "192.168.1.1",
            "224.0.0.1",
        ] {
            assert!(!public_ipv4(address.parse().unwrap()), "{address}");
        }
    }
}
