mod local;
mod openai;

use std::{
    collections::BTreeMap,
    env::{self, VarError},
    time::Duration,
};

use agentic_core::{DomObservation, web_form::WebField, workflow::Workflow};
use reqwest::{Client, Request, StatusCode, redirect, retry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use url::{Host, Url};

pub use local::{DEFAULT_LOCAL_BASE_URL, DEFAULT_LOCAL_MODEL, LocalPlanner};
pub use openai::{DEFAULT_BASE_URL, DEFAULT_MODEL, OpenAiPlanner};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug)]
pub struct PlanResponse<T> {
    pub data: T,
    pub usage: TokenUsage,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub workflow: Workflow,
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Local,
    OpenAi,
}

pub trait LlmPlanner {
    fn prepare_service_request(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest<Plan>, PlannerError>;

    fn prepare_web_form(
        &self,
        prompt: &str,
        fields: &[WebField],
    ) -> Result<PlanRequest<BTreeMap<String, String>>, PlannerError>;
}

pub enum ConfiguredPlanner {
    Local(LocalPlanner),
    OpenAi(OpenAiPlanner),
}

impl ConfiguredPlanner {
    pub fn from_env(provider: ProviderKind) -> Result<Self, PlannerError> {
        match provider {
            ProviderKind::Local => Ok(Self::Local(configured_local_from_env()?)),
            ProviderKind::OpenAi => Ok(Self::OpenAi(configured_openai_from_env()?)),
        }
    }

    pub fn provider(&self) -> ProviderKind {
        match self {
            Self::Local(_) => ProviderKind::Local,
            Self::OpenAi(_) => ProviderKind::OpenAi,
        }
    }
}

impl LlmPlanner for ConfiguredPlanner {
    fn prepare_service_request(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest<Plan>, PlannerError> {
        match self {
            Self::Local(planner) => planner.prepare(prompt, observation),
            Self::OpenAi(planner) => planner.prepare(prompt, observation),
        }
    }

    fn prepare_web_form(
        &self,
        prompt: &str,
        fields: &[WebField],
    ) -> Result<PlanRequest<BTreeMap<String, String>>, PlannerError> {
        match self {
            Self::Local(planner) => planner.prepare_web(prompt, fields),
            Self::OpenAi(planner) => planner.prepare_web(prompt, fields),
        }
    }
}

pub fn configured_local_from_env() -> Result<LocalPlanner, PlannerError> {
    LocalPlanner::new(
        &env_or_default("AGENTIC_LLAMA_BASE_URL", DEFAULT_LOCAL_BASE_URL)?,
        env_or_default("AGENTIC_LLAMA_MODEL", DEFAULT_LOCAL_MODEL)?,
    )
}

pub fn configured_openai_from_env() -> Result<OpenAiPlanner, PlannerError> {
    let api_key = env::var("OPENAI_API_KEY").map_err(|_| PlannerError::MissingApiKey)?;
    OpenAiPlanner::new(
        api_key,
        &env_or_default("OPENAI_BASE_URL", DEFAULT_BASE_URL)?,
        env_or_default("OPENAI_MODEL", DEFAULT_MODEL)?,
    )
}

fn env_or_default(name: &str, default: &str) -> Result<String, PlannerError> {
    match env::var(name) {
        Err(VarError::NotPresent) => Ok(default.to_owned()),
        Ok(value) => Ok(value),
        Err(VarError::NotUnicode(_)) => Err(PlannerError::RequestSetup),
    }
}

pub struct PlanRequest<T = Plan> {
    client: Client,
    request: Request,
    parse: fn(Value) -> Result<PlanResponse<T>, PlannerError>,
}

impl<T> PlanRequest<T> {
    /// Dispatch one request. The caller records the attempt before awaiting it.
    pub async fn send(self) -> Result<PlanResponse<T>, PlannerError> {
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

fn web_form_schema(prompt: &str, fields: &[WebField]) -> Result<(Value, Value), PlannerError> {
    if prompt.trim().is_empty() || prompt.chars().count() > 4_000 {
        return Err(PlannerError::InvalidRequest);
    }
    let properties = fields
        .iter()
        .map(|field| (&field.name, json!({ "type": "string" })))
        .collect::<BTreeMap<_, _>>();
    let required: Vec<_> = fields.iter().map(|field| &field.name).collect();
    let schema = json!({
        "type": "object",
        "properties": {
            "status": { "type": "string", "enum": ["ready", "unsupported"] },
            "values": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }
        },
        "required": ["status", "values"],
        "additionalProperties": false
    });
    let input = json!({ "request": prompt, "fields": fields });
    Ok((input, schema))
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
