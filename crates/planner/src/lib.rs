mod local;
mod openai;

use std::{collections::BTreeMap, time::Duration};

use agentic_core::{DomObservation, workflow::Workflow};
use reqwest::{Client, Request, StatusCode, redirect, retry};
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use url::{Host, Url};

pub use local::{DEFAULT_LOCAL_BASE_URL, DEFAULT_LOCAL_MODEL, LocalPlanner};
pub use openai::{DEFAULT_BASE_URL, DEFAULT_MODEL, OpenAiPlanner};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub workflow: Workflow,
    pub values: BTreeMap<String, String>,
}

pub struct PlanRequest<T = Plan> {
    client: Client,
    request: Request,
    parse: fn(Value) -> Result<T, PlannerError>,
}

impl<T> PlanRequest<T> {
    /// Dispatch one request. The caller records the attempt before awaiting it.
    pub async fn send(self) -> Result<T, PlannerError> {
        let response = self
            .client
            .execute(self.request)
            .await
            .map_err(|_| PlannerError::Transport)?;
        if !response.status().is_success() {
            return Err(PlannerError::Status(response.status()));
        }
        let body = response
            .json()
            .await
            .map_err(|_| PlannerError::InvalidResponse)?;
        (self.parse)(body)
    }
}

#[derive(Debug, Error)]
pub enum PlannerError {
    #[error("OPENAI_API_KEY is required for OpenAI planning")]
    MissingApiKey,
    #[error(
        "OpenAI base URL must use HTTPS or an HTTP loopback address, with no credentials, query or fragment"
    )]
    InvalidBaseUrl,
    #[error(
        "local planner base URL must be an HTTP loopback address, with no credentials, query or fragment"
    )]
    InvalidLocalUrl,
    #[error("model must be a nonempty identifier")]
    InvalidModel,
    #[error("the request must contain 1 to 4000 characters")]
    InvalidRequest,
    #[error("the fixture must expose one enabled name field and one enabled description field")]
    InvalidForm,
    #[error("failed to create model client or request")]
    RequestSetup,
    #[error("model request failed")]
    Transport,
    #[error("model endpoint returned HTTP {0}")]
    Status(StatusCode),
    #[error("model returned an incomplete response")]
    Incomplete,
    #[error("model declined the planning request")]
    Refused,
    #[error("model did not return one valid structured plan")]
    InvalidResponse,
    #[error("provide a name and a description for the local support request form")]
    Unsupported,
}

fn planning_input(prompt: &str, observation: &DomObservation) -> Result<Value, PlannerError> {
    if prompt.trim().is_empty() || prompt.chars().count() > 4_000 {
        return Err(PlannerError::InvalidRequest);
    }
    if observation.form.id != "service-request"
        || ["name", "description"].iter().any(|id| {
            let mut fields = observation
                .form
                .fields
                .iter()
                .filter(|field| field.id == *id);
            !matches!(fields.next(), Some(field) if field.name == *id && !field.disabled)
                || fields.next().is_some()
        })
    {
        return Err(PlannerError::InvalidForm);
    }
    Ok(json!({
        "request": prompt,
        "fixture": { "title": observation.title, "form": observation.form }
    }))
}

fn validate_model(model: &str) -> Result<(), PlannerError> {
    if model.is_empty() || model.chars().any(char::is_whitespace) {
        return Err(PlannerError::InvalidModel);
    }
    Ok(())
}

fn endpoint(base: &str, suffix: &str, local: bool) -> Result<Url, PlannerError> {
    let error = || {
        if local {
            PlannerError::InvalidLocalUrl
        } else {
            PlannerError::InvalidBaseUrl
        }
    };
    let mut url = Url::parse(base).map_err(|_| error())?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    let local_http = url.scheme() == "http" && loopback;
    if !(local_http || !local && url.scheme() == "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error());
    }
    let path = url.path().trim_end_matches('/');
    let path = if local && path.is_empty() {
        "/v1"
    } else {
        path
    };
    url.set_path(&format!("{path}/{suffix}"));
    Ok(url)
}

fn client(endpoint: &Url) -> Result<Client, PlannerError> {
    let mut client = Client::builder()
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45));
    if endpoint.scheme() == "http" {
        client = client.no_proxy();
    }
    client.build().map_err(|_| PlannerError::RequestSetup)
}
